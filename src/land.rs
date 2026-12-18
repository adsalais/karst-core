//! The land written into the chunks' octrees: where terrain.rs says the
//! ground and the boulders are, and trees.rs the trees' wood and foliage,
//! as distances from their surface at the corners of the cells. And the
//! trees' leaf cards, chunk by chunk.

use crate::octree::{self, POINTS, UNIT, Voxels, at};
use crate::rings::{self, CHUNK};
use crate::terrain::{self, Boulder};
use crate::trees::{self, Skeleton, Stick};
use std::sync::Arc;

use crate::edits::Edit;
use glam::{IVec3, Vec3};

/// The ground at a lattice point.
struct Ground {
    height: f32,
    /// Which way its surface faces.
    normal: Vec3,
}

/// How far out of a stick its distance counts where it joins another, in
/// the other's `blend`s: the two are run together where they are less
/// than a blend apart, and that takes a quarter of a blend off the nearer.
const FILLET: f32 = 1.25;

/// How far out of its surface each stick's distance counts, in a ring
/// with cells `s` cm wide. Where two sticks join, the wood swells out of
/// both by up to a quarter of the later one's `blend`, where they are
/// less than `blend` apart: so it counts as far as `FILLET` times the
/// largest blend of the sticks near it, itself included. (Each was
/// dropped two cells out of its own surface, and the hollow of a join
/// was cut off there: a cliff in the wood where a root leaves the trunk,
/// in terraces as large as the cells close up, and not in the same place
/// from ring to ring, which the hand-over showed as a stipple of the two.)
fn known(sticks: &[Stick], s: f32) -> Vec<f32> {
    let bounds = |w: &Stick, out: f32| (w.a.min(w.b) - (w.ra + 2.0 * s + out), w.a.max(w.b) + (w.ra + 2.0 * s + out));
    sticks
        .iter()
        .map(|w| {
            sticks.iter().fold(FILLET * w.blend, |known, other| {
                let out = FILLET * other.blend;
                let ((lo, hi), (other_lo, other_hi)) = (bounds(w, out), bounds(other, out));
                if out > known && lo.cmple(other_hi).all() && other_lo.cmple(hi).all() { out } else { known }
            })
        })
        .collect()
}

/// How far each lattice point of the chunk at `origin` is from the wood
/// (cm, negative inside) and which way the wood runs there; `f32::MAX`
/// where it is further than counts (two cells, or anything more), and
/// nothing if no stick comes near.
/// Each stick is run into those before it where they meet
/// (`Stick::blend`): a limb leaves its trunk, and a root the foot, by a
/// rounded hollow, not a crease.
///
/// What comes back is kept by blocks of `BLOCK` points each way, and
/// only for the blocks near wood: each with its first and last point,
/// and for its points (x first, then z, then y, `BLOCK` to a row
/// whatever the block holds) how far the wood is and which way it runs.
/// (As one array for the whole chunk it was 2.2 MB to fill and to read
/// again for a twig: see AGENTS.md.)
fn wood(sticks: &[Stick], known: &[f32], origin: Vec3, s: f32) -> Vec<WoodBlock> {
    let sleeve = 2.0 * s;
    // The sticks whose boxes come into the chunk.
    let boxed: Vec<(&Stick, f32, Vec3, Vec3)> = sticks
        .iter()
        .zip(known)
        .filter_map(|(w, &known)| {
            let out = w.ra + known + sleeve;
            let lo = ((w.a.min(w.b) - out - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((w.a.max(w.b) + out - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            (!hi.cmplt(lo).any()).then_some((w, known, lo, hi))
        })
        .collect();
    if boxed.is_empty() {
        return Vec::new();
    }
    // Most of a stick's box is air that nothing is written in: a point
    // counts only if it ends up less than `sleeve` from the wood, and
    // each stick that joins takes at most a quarter of its blend off the
    // nearest (a fir's whorl is many at one place). So the chunk is gone
    // over in blocks of `BLOCK` points first, by their middles, with the
    // block's half width and the sticks' taper allowed for (`reach`):
    // - a block further from every stick than that is left out;
    // - a block deep in one stick, three cells and more at every point,
    //   is wood through and through: no cell there has a surface, and it
    //   is filled without being measured;
    // - in the others, a stick further off than the nearest by more than
    //   the largest blend there neither is the wood there nor joins it,
    //   and is left out of that block.
    // What is written is the same wherever it is less than `sleeve`.
    // (Every point of every box was worked out for every stick: 19.3 s
    // of the threads' time for the oak's foot from 1.6 m, 10.0 s so.)
    let blocks = POINTS.div_ceil(BLOCK);
    let reach = BLOCK as f32 * 0.5 * s * 3.0f32.sqrt() * 1.5;
    let mut wood: Vec<WoodBlock> = Vec::new();
    let within = |[x, y, z]: [usize; 3], first: [usize; 3]| x - first[0] + BLOCK * (z - first[2] + BLOCK * (y - first[1]));
    let mut here: Vec<(usize, f32)> = Vec::new();
    for i in 0..blocks * blocks * blocks {
        let first = [i % blocks, i / (blocks * blocks), i / blocks % blocks].map(|b| b * BLOCK);
        let last = first.map(|f| (f + BLOCK - 1).min(POINTS - 1));
        let (from, to) = (Vec3::from_array(first.map(|f| f as f32)), Vec3::from_array(last.map(|f| f as f32)));
        let middle = origin + (from + BLOCK as f32 * 0.5) * s;
        let (mut nearest, mut most, mut joins, mut bark) = (f32::MAX, 0.0f32, 0.0f32, (0, 0));
        here.clear();
        for (k, &(w, _, lo, hi)) in boxed.iter().enumerate() {
            if from.cmple(hi).all() && to.cmpge(lo).all() {
                let d = w.distance(middle);
                if d < nearest {
                    (nearest, bark) = (d, (w.bark, w.axis));
                }
                most = most.max(w.blend);
                joins += 0.25 * w.blend;
                here.push((k, d));
            }
        }
        let deep = nearest + reach < -3.0 * s;
        if !deep && nearest - reach - joins >= sleeve {
            continue;
        }
        if deep {
            wood.push((first, last, vec![(-3.0 * s, bark); BLOCK * BLOCK * BLOCK]));
            continue;
        }
        let mut block = vec![(f32::MAX, (0, 0)); BLOCK * BLOCK * BLOCK];
        for &(k, d) in here.iter().filter(|(_, d)| d - reach <= nearest + reach + most) {
            let (w, known, lo, hi) = boxed[k];
            if d - reach >= sleeve + known {
                continue;
            }
            let (lo, hi) = (lo.max(from), hi.min(to));
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = w.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        let (was, bark) = block[within([x, y, z], first)];
                        if d < sleeve + known && d < was + w.blend {
                            // (Where the two are less than `blend` apart, less far than either.)
                            let near = if w.blend > 0.0 { (w.blend - (d - was).abs()).max(0.0) / w.blend } else { 0.0 };
                            block[within([x, y, z], first)] = (d.min(was) - near * near * w.blend * 0.25, if d < was { (w.bark, w.axis) } else { bark });
                        }
                    }
                }
            }
        }
        wood.push((first, last, block));
    }
    wood
}

/// A block of a chunk's points near wood: see `wood`.
type WoodBlock = ([usize; 3], [usize; 3], Vec<(f32, (u8, u8))>);
const BLOCK: usize = 8;

/// The points of the blocks, each with its place in the chunk's lattice.
fn points(wood: &[WoodBlock]) -> impl Iterator<Item = (usize, (f32, (u8, u8)))> + '_ {
    wood.iter().flat_map(|(first, last, block)| {
        (first[1]..=last[1]).flat_map(move |y| (first[2]..=last[2]).flat_map(move |z| (first[0]..=last[0]).map(move |x| (at(x, y, z), block[x - first[0] + BLOCK * (z - first[2] + BLOCK * (y - first[1]))]))))
    })
}

/// The land in one column of chunks of ring `l`.
///
/// Every place in it is from its own corner, the least x and z of the
/// column, and not from the world's origin: 32-bit numbers tell whole
/// centimetres apart up to 168 km only, and past that the trunks, the
/// limbs and the boulders would come out in steps of 2 cm, then 4 and 8.
/// The corner is taken off in whole numbers (a boulder's place) or in 64
/// bits (a tree's foot), and what is added to them is at a 64th of a cm
/// (`terrain::exact`), so that a stick's ends are the very same places
/// whichever column works them out: two columns that both write a limb
/// must agree where it is, to the last bit, along the side they share.
///
/// What is long to work out is shared with the column made of it when
/// a change by hand reaches it (`changed`), which has all but the
/// changes as it was.
#[derive(Clone)]
pub struct Column {
    l: usize,
    /// Its corner (cm).
    corner: (i32, i32),
    /// At every lattice point of a chunk seen from above, x first.
    ground: Arc<Vec<Ground>>,
    boulders: Arc<Vec<Boulder>>,
    /// The wood of the trees that reach into it.
    sticks: Arc<Vec<Stick>>,
    /// How far out of each one's surface its distance counts (cm): see `Column::known`.
    known: Arc<Vec<f32>>,
    /// The trees whose foliage reaches into it, and where their feet are.
    foliage: Arc<Vec<(Arc<Skeleton>, Vec3)>>,
    /// The leaf cards whose feet are in it, as its ring draws them.
    cards: Arc<Vec<trees::Card>>,
    /// The lowest and highest the surface gets in it as the land is made, before any change by hand (cm).
    made: (f32, f32),
    /// What was changed by hand in it (`edits`), in order, each with its middle from the column's corner (cm).
    edits: Vec<(Vec3, Edit)>,
    /// The lowest and highest the surface gets in it (cm).
    low: f32,
    high: f32,
}

impl Column {
    pub fn new(l: usize, cx: i32, cz: i32) -> Column {
        let s = rings::cell(l);
        let (x0, z0) = (cx * CHUNK * s, cz * CHUNK * s);
        // (The heights one point further out all round, for the slopes at the edge.)
        let wide = POINTS + 2;
        let heights: Vec<f32> = (0..wide * wide).map(|i| terrain::height(x0 + ((i % wide) as i32 - 1) * s, z0 + ((i / wide) as i32 - 1) * s)).collect();
        let ground: Vec<Ground> = (0..POINTS * POINTS)
            .map(|i| {
                let h = |dx: usize, dz: usize| heights[i % POINTS + dx + wide * (i / POINTS + dz)];
                Ground { height: h(1, 1), normal: Vec3::new(h(0, 1) - h(2, 1), 2.0 * s as f32, h(1, 0) - h(1, 2)).normalize() }
            })
            .collect();
        let far = POINTS as i32 * s;
        let mut boulders = terrain::boulders((x0, z0), (x0 + far, z0 + far), s as f32);
        if terrain::CLUTTER.load(std::sync::atomic::Ordering::Relaxed) {
            boulders.extend(terrain::clutter((x0, z0), (x0 + far, z0 + far), s as f32));
        }
        // The trees: the viewer's, at the world's origin on its floor, and those planted (`trees::standing`). Each ring writes what its cells can show of them.
        let (mut sticks, mut foliage, mut cards) = (Vec::new(), Vec::new(), Vec::new());
        let reaches = |lo: Vec3, hi: Vec3| hi.x >= 0.0 && lo.x <= far as f32 && hi.z >= 0.0 && lo.z <= far as f32;
        for (tree, foot) in crate::trees::standing() {
            let foot = Vec3::new((foot.x - x0 as f64) as f32, foot.y as f32, (foot.z - z0 as f64) as f32);
            // (Not a tree that is nowhere near: none is wider than it is tall, either way from its foot.)
            let all = Vec3::new(tree.height, 0.0, tree.height) + 4.0 * s as f32;
            if !reaches(foot - all, foot + all) {
                continue;
            }
            // (The viewer's tree stands on a floor, not on land.)
            let viewer = terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed);
            let mut wood = tree.wood_on(s as f32, foot, |x, z| if viewer { foot.y } else { terrain::height((x0 as f64 + x as f64) as i32, (z0 as f64 + z as f64) as i32) });
            // (A stick is written as far as it swells where it joins another, `blend`, and is known two cells further
            // still: a column that left it out for being past its plain thickness tore the joint along the chunks' sides.)
            let most = wood.iter().map(|w: &Stick| w.blend).fold(0.0, f32::max);
            wood.retain(|w: &Stick| {
                let out = w.ra + FILLET * most + 3.0 * s as f32;
                reaches(w.a.min(w.b) - out, w.a.max(w.b) + out)
            });
            sticks.extend(wood);
            let further = trees::Foliage::reach(s as f32);
            if tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further)) {
                let inside = |p: Vec3| p.x >= 0.0 && p.x < far as f32 && p.z >= 0.0 && p.z < far as f32;
                if (s as f32) <= trees::FOLIAGE_CELL && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot, hi + foot)) {
                    cards.extend(tree.cards().iter().filter(|c| inside(terrain::exact(c.foot) + foot)).filter_map(|c| c.in_ring(s as f32)).map(|c| trees::Card { foot: terrain::exact(c.foot) + foot, ..c }));
                }
                foliage.push((tree, foot));
            }
        }
        let known = known(&sticks, s as f32);
        let mut low = ground.iter().map(|g| g.height).fold(f32::MAX, f32::min);
        let mut high = ground.iter().map(|g| g.height).fold(f32::MIN, f32::max);
        if terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
            // (The viewer's scene has no land: only its shapes count, and a column without any has no chunk.)
            (low, high) = (boulders.iter().map(|b| b.centre.y - b.radii.y).fold(f32::MAX, f32::min), f32::MIN);
            low = sticks.iter().map(|w| w.a.y.min(w.b.y) - w.ra).fold(low, f32::min);
        }
        let top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(high, f32::max);
        let mut top = sticks.iter().map(|w| w.a.y.max(w.b.y) + w.ra + w.blend * 0.25).fold(top, f32::max);
        for (lo, hi) in foliage.iter().filter_map(|(tree, foot)| tree.foliage.bounds().map(|(lo, hi)| (lo.y + foot.y - trees::Foliage::reach(s as f32), hi.y + foot.y + trees::Foliage::reach(s as f32)))) {
            (low, top) = (low.min(lo), top.max(hi));
        }
        Column { l, corner: (x0, z0), ground: Arc::new(ground), boulders: Arc::new(boulders), sticks: Arc::new(sticks), known: Arc::new(known), foliage: Arc::new(foliage), cards: Arc::new(cards), made: (low, top), edits: Vec::new(), low, high: top }.changed()
    }

    /// The column with the changes by hand as they are now: the land
    /// itself is as it was, and is not worked out again (3.2 ms a
    /// column among 100 trees, which was a fifth of what the threads
    /// did for a hole of 4 m).
    pub fn changed(&self) -> Column {
        let (s, (x0, z0)) = (rings::cell(self.l), self.corner);
        let far = POINTS as i32 * s;
        let (mut low, mut top) = self.made;
        // What was changed by hand: a hole may go under the lowest ground, and a block stand over all the rest.
        // (One cell further out than its shape: a distance is told that far.)
        let reach = IVec3::new(s, 0, s);
        let edits: Vec<(Vec3, Edit)> = crate::edits::reaching(IVec3::new(x0, i32::MIN, z0) - reach, IVec3::new(x0 + far, i32::MAX, z0 + far) + reach, s).into_iter().map(|edit| ((edit.at - IVec3::new(x0, 0, z0)).as_vec3(), edit)).collect();
        for (at, edit) in &edits {
            low = low.min(at.y - edit.size);
            if edit.material.is_some() {
                top = top.max(at.y + edit.size);
            }
        }
        Column { edits, low, high: top, ..self.clone() }
    }

    /// The chunks of the column that the surface may pass through, bottom
    /// to top. Those under them are solid, those over them empty.
    pub fn chunks(&self) -> std::ops::RangeInclusive<i32> {
        if self.low > self.high {
            // (Nothing in it, the viewer's only: none, from far enough down that all of it counts as over them.)
            let far_down = -(1 << 20);
            return far_down..=far_down - 1;
        }
        let size = rings::chunk_size(self.l) as f32;
        let s = rings::cell(self.l) as f32;
        ((self.low - s) / size).floor() as i32..=((self.high + s) / size).floor() as i32
    }

    /// Whether this chunk of the column draws the mass of foliage in it.
    /// Near the camera a crown is its leaf cards, and the mass only the
    /// room they fill, for the rays: mesh.wgsl draws it from where the
    /// cards dissolve, which is never nearer than the ring whose cells are
    /// as wide as the foliage's (at 1280 x 720 the mass comes in from 50 m,
    /// and that ring begins at 41 m). So the finer rings make no triangles
    /// of it (`mesh::cells`). (In a picture under some 400 pixels high the
    /// cards would dissolve nearer than that ring, with nothing behind.)
    pub fn draws_foliage(&self) -> bool {
        rings::cell(self.l) as f32 >= trees::FOLIAGE_CELL
    }

    /// The leaf cards of one of its chunks (that their feet are in), in the chunk's cells from its corner.
    pub fn cards(&self, cy: i32) -> Vec<trees::Card> {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s;
        let high = origin.y + CHUNK as f32 * s;
        self.cards.iter().filter(|c| c.foot.y >= origin.y && c.foot.y < high).map(|c| trees::Card { foot: (c.foot - origin) / s, along: c.along / s, across: c.across / s, ..*c }).collect()
    }

    /// Chunk `cy` of the column.
    pub fn voxels(&self, cy: i32) -> Voxels {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s;
        // How far every lattice point is from the surface, as the octree
        // keeps it. From the ground: its height above it, made shorter by
        // the slope, which is about the distance straight to it.
        // A chunk that is all in a hole dug by hand, and a cell further
        // in, with nothing built in it since: air, whatever was there.
        let (lo, hi) = (origin - s, origin + (POINTS as f32) * s);
        let dug = self.edits.iter().rposition(|(at, edit)| edit.material.is_none() && edit.holds(lo - *at, hi - *at));
        if dug.is_some_and(|dug| self.edits[dug + 1..].iter().all(|(at, edit)| edit.material.is_none() || edit.distance(at.clamp(lo, hi) - *at) > 0.0)) {
            return Voxels::Empty;
        }
        let from_ground = |g: &Ground, y: usize| (origin.y + y as f32 * s - g.height) * g.normal.y;
        // (To the nearest whole number, halves away from nothing: `round`
        // itself is a call to the system's library for every point.)
        let kept = |d: f32| {
            let d = (d / s).clamp(-1.0, 1.0) * UNIT;
            (d + 0.5f32.copysign(d)) as i16
        };
        // The land is a height: over each point of the ground only the
        // few lattice points next to the surface are less than a cell
        // from it, and only those are worked out (with one more each way,
        // to be sure of them). Under them it is a cell inside, over them
        // a cell outside. Measured over 359 chunks round the start: 0.98 ms
        // a chunk, and 5.2 ms when every point was worked out (and
        // `octree::build` classed the cells one at a time, not by rows);
        // what is written is the same to the last number.
        let near: Vec<(i32, i32)> = self.ground.iter().map(|g| {
            let (middle, half) = ((g.height - origin.y) / s, 1.0 / g.normal.y);
            ((middle - half).floor() as i32 - 1, (middle + half).ceil() as i32 + 1)
        }).collect();
        // A tree's foliage, from the one shape every ring reads
        // (`trees::Foliage`), and its wood: first, since most chunks of the
        // box a tree stands in hold neither, only air, and are done here.
        // (Each was written in full all the same, the lattice, the
        // materials and the octree: see AGENTS.md for what that cost.)
        // (And only in the rings whose cells are as wide as the foliage's own
        // or wider: the rays read it from there, `leaves_near` in rays.wgsl.)
        let touches = |(tree, foot): &(Arc<Skeleton>, Vec3)| tree.foliage.touches(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s);
        let leafy = s >= trees::FOLIAGE_CELL && self.foliage.iter().any(touches);
        // (The wood is known this much further out than it is written, to clear the foliage from round it: below.)
        let sleeve = 2.0 * s;
        let wood = wood(&self.sticks, &self.known, origin, s);
        let over_the_ground = near.iter().all(|&(_, hi)| hi < 0);
        let reaches = |lo: Vec3, hi: Vec3| lo.cmple(origin + (POINTS - 1) as f32 * s).all() && hi.cmpge(origin).all();
        let built = self.edits.iter().any(|(at, edit)| edit.material.is_some() && reaches(*at - edit.size - s, *at + edit.size + s));
        if over_the_ground && !leafy && !built && wood.iter().all(|w| w.2.iter().all(|w| w.0 >= s)) && !self.boulders.iter().any(|b| reaches(b.centre - b.radii, b.centre + b.radii)) {
            return Voxels::Empty;
        }
        // (Each array is written once, and only if the chunk needs it:
        // what a chunk waits for is the memory it goes through.)
        let mut lattice = if over_the_ground {
            vec![UNIT as i16; POINTS * POINTS * POINTS]
        } else {
            let mut lattice = Vec::with_capacity(POINTS * POINTS * POINTS);
            for y in 0..POINTS {
                lattice.extend(self.ground.iter().zip(&near).map(|(g, &(lo, hi))| if (y as i32) < lo { -(UNIT as i16) } else if y as i32 > hi { UNIT as i16 } else { kept(from_ground(g, y)) }));
            }
            lattice
        };
        // A shape's own material, where it is nearer than the ground, and
        // for wood its direction: none where the chunk is land alone.
        let shapes = leafy || !wood.is_empty() || !self.boulders.is_empty() || !self.edits.is_empty();
        let mut made = vec![(0u8, 0u8); if shapes { lattice.len() } else { 0 }];
        for b in self.boulders.iter() {
            let lo = ((b.centre - b.radii - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((b.centre + b.radii - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = b.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        if d < from_ground(&self.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                            lattice[at(x, y, z)] = kept(d);
                            made[at(x, y, z)] = (b.material, 0);
                        }
                    }
                }
            }
        }
        for (tree, foot) in self.foliage.iter().filter(|tree| leafy && touches(tree)) {
            tree.foliage.near(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s, s, &mut |[x, y, z], run, d| {
                // (A row deep in a mass, in a chunk the ground does not reach: nothing to compare.)
                if run > 1 && over_the_ground {
                    lattice[at(x, y, z)..at(x + run, y, z)].fill(-(UNIT as i16));
                    made[at(x, y, z)..at(x + run, y, z)].fill((tree.leaf, 0));
                    return;
                }
                for x in x..x + run {
                    if d < s && d < from_ground(&self.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                        lattice[at(x, y, z)] = kept(d);
                        made[at(x, y, z)] = (tree.leaf, 0);
                    }
                }
            });
        }
        // The wood, after the foliage: where both are, it is wood.
        for (i, (d, bark)) in points(&wood).filter(|(_, w)| w.0 < sleeve) {
            // Wood inside a mass of foliage: taken together they are one
            // solid, with no surface where the wood is, and where the mass
            // is not drawn (near, where the leaf cards are; anywhere, when
            // the leaves have fallen) the limbs stopped short at each mass
            // they went into and came out of it as pieces hanging in the
            // air. So the foliage gives way: within two cells of wood it
            // is the wood's own distance that is kept, air round a limb.
            // (In every ring: a far mass has a hollow along the twig that
            // bears it, which does not show from outside it.)
            if terrain::foliage(made[i].0) {
                lattice[i] = kept(d);
                made[i] = if d < s { bark } else { (0, 0) };
                continue;
            }
            if d >= s {
                continue;
            }
            if d < from_ground(&self.ground[i % POINTS + POINTS * (i / POINTS % POINTS)], i / (POINTS * POINTS)) && kept(d) <= lattice[i] {
                lattice[i] = kept(d);
                made[i] = bark;
            }
        }
        // What was changed by hand, last and in the order it was made:
        // a block is one more shape, and a hole takes away whatever is
        // there, the ground, a boulder or a tree's wood. What a hole
        // lays bare of the ground is rock, not the grass that was on it.
        for (middle, edit) in &self.edits {
            let lo = ((*middle - edit.size - origin) / s - 1.0).floor().max(Vec3::ZERO);
            let hi = ((*middle + edit.size - origin) / s + 1.0).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let (i, d) = (at(x, y, z), edit.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s - *middle));
                        match edit.material {
                            Some(material) if kept(d) < lattice[i] => (lattice[i], made[i]) = (kept(d), (material, 0)),
                            None if kept(-d) > lattice[i] => {
                                lattice[i] = kept(-d);
                                if made[i].0 == 0 {
                                    made[i] = (terrain::ROCK, 0);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        octree::build_with(&lattice, |x, y, z| {
            // (Of the shape that is deepest at one of its corners, if any is inside one.)
            let of_a_shape = (0..8).filter(|_| shapes).map(|c| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))).filter(|&i| made[i].0 != 0 && lattice[i] < 0).min_by_key(|&i| lattice[i]);
            of_a_shape.map_or_else(|| (terrain::ground_material(origin.y + (y as f32 + 0.5) * s, self.ground[x + POINTS * z].normal), 0), |i| made[i])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wood at every point of a chunk, far where no block says.
    fn whole(wood: &[WoodBlock]) -> Vec<(f32, (u8, u8))> {
        let mut whole = vec![(f32::MAX, (0, 0)); POINTS * POINTS * POINTS];
        points(wood).for_each(|(i, w)| whole[i] = w);
        whole
    }
    use std::time::Instant;

    /// Where a root or a limb joins, the wood is one rounded shape: a
    /// lattice point well inside what is written has no neighbour that
    /// is out of it altogether.
    #[test]
    fn a_join_of_wood_has_no_cliff() {
        let s = 1.0;
        let sticks = trees::grow(trees::Species::Oak, 1, 1.0).wood(s);
        let known = known(&sticks, s);
        let mut seen = 0;
        for origin in [Vec3::new(0.0, 64.0, -128.0), Vec3::new(0.0, 0.0, 64.0), Vec3::new(-64.0, 64.0, -64.0)] {
            let wood = whole(&wood(&sticks, &known, origin, s));
            for y in 1..POINTS - 1 {
                for z in 1..POINTS - 1 {
                    for x in 1..POINTS - 1 {
                        let d = wood[at(x, y, z)].0;
                        // (The distance grows by little more than a cell from a point to the next.)
                        if d.abs() < 0.5 * s {
                            seen += 1;
                            for next in [at(x - 1, y, z), at(x + 1, y, z), at(x, y - 1, z), at(x, y + 1, z), at(x, y, z - 1), at(x, y, z + 1)] {
                                assert!((wood[next].0 - d).abs() < 1.5 * s, "at {x} {y} {z} of {origin}: {d} next to {}", wood[next].0);
                            }
                        }
                    }
                }
            }
        }
        assert!(seen > 1000, "{seen} points on the wood");
    }

    /// The wood's distances, worked out block by block with the sticks
    /// that count in each, are what every stick at every point gives,
    /// wherever they are less than two cells: for every species, in
    /// the rings of 1, 4 and 16 cm, in the chunks about the trunk.
    #[test]
    fn the_blocks_of_wood_leave_nothing_out() {
        let mut compared = 0;
        for species in trees::Species::ALL {
            let tree = trees::grow(species, 1, 1.0);
            for s in [1.0f32, 4.0, 16.0] {
                let sticks = tree.wood(s);
                let known = known(&sticks, s);
                let size = CHUNK as f32 * s;
                for chunk in [[0, 0, 0], [-1, 0, 0], [0, 1, -1], [1, 2, 0], [-1, 4, 1], [0, 6, 0], [2, 5, -2]] {
                    let origin = Vec3::new(chunk[0] as f32, chunk[1] as f32, chunk[2] as f32) * size;
                    let wood = whole(&wood(&sticks, &known, origin, s));
                    for i in (0..POINTS * POINTS * POINTS).step_by(7) {
                        let p = origin + Vec3::new((i % POINTS) as f32, (i / (POINTS * POINTS)) as f32, (i / POINTS % POINTS) as f32) * s;
                        let mut plain = f32::MAX;
                        for (w, known) in sticks.iter().zip(&known) {
                            let d = w.distance(p);
                            if d < 2.0 * s + known && d < plain + w.blend {
                                let near = if w.blend > 0.0 { (w.blend - (d - plain).abs()).max(0.0) / w.blend } else { 0.0 };
                                plain = d.min(plain) - near * near * w.blend * 0.25;
                            }
                        }
                        let found = wood.get(i).map_or(f32::MAX, |w| w.0);
                        if plain < 2.0 * s && plain >= -3.0 * s {
                            compared += 1;
                            assert!((found - plain).abs() < 1e-3 * s, "{species:?}, cells of {s} cm, chunk {chunk:?}, point {i}: {found} for {plain}");
                        } else {
                            // (Deep in the wood it is only said to be deep, and far out only to be far.)
                            assert!(if plain < 0.0 { found <= -3.0 * s } else { found >= 2.0 * s }, "{species:?}, cells of {s} cm, chunk {chunk:?}, point {i}: {found} for {plain}");
                        }
                    }
                }
            }
        }
        assert!(compared > 10000, "{compared} points near the wood");
    }

    /// Chunk (cx, cy, cz) of ring `l`, written from the land.
    fn written(l: usize, [cx, cy, cz]: [i32; 3]) -> Voxels {
        Column::new(l, cx, cz).voxels(cy)
    }

    /// The same chunk, made from the chunks `levels` rings finer.
    fn made(l: usize, [cx, cy, cz]: [i32; 3], levels: usize) -> Voxels {
        if levels == 0 {
            return written(l, [cx, cy, cz]);
        }
        let eight: Vec<Voxels> = (0..8).map(|c| made(l - 1, [cx * 2 + (c & 1), cy * 2 + (c >> 1 & 1), cz * 2 + (c >> 2)], levels - 1)).collect();
        octree::coarser(std::array::from_fn(|c| &eight[c]))
    }

    /// How far apart two chunks say the surface is, at the lattice points both know (the corners of the cells it passes through): on average and at most, in cells.
    fn apart(a: &Voxels, b: &Voxels) -> (f32, f32) {
        let known = |voxels: &Voxels| {
            let mut known = vec![None; POINTS * POINTS * POINTS];
            voxels.tree().unwrap().cells([0; 3], [CHUNK as usize - 1; 3], &mut |[x, y, z], cell| {
                for (c, d) in cell.corners.into_iter().enumerate() {
                    known[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] = Some(d);
                }
            });
            known
        };
        let both: Vec<f32> = known(a).into_iter().zip(known(b)).filter_map(|(a, b)| Some((a? - b?).abs())).collect();
        assert!(both.len() > 1000);
        (both.iter().sum::<f32>() / both.len() as f32, both.iter().fold(0.0, |m: f32, &d| m.max(d)))
    }

    /// A hole dug and a block built are in the land that is written
    /// after: air where the ground was, rock where the air was, and
    /// the column has the chunks the block stands in. In cells too
    /// wide for them to count, the land is as it was.
    #[test]
    fn a_hole_and_a_block_are_written_into_the_land() {
        use crate::edits::{self, Shape};
        // (Far from where the other tests look: the list of changes is the program's one.)
        let (x, z) = (7_300_040, -2_100_040);
        let ground = terrain::height(x, z) as i32;
        let at = |l: usize, y: i32| {
            let size = rings::chunk_size(l);
            let column = Column::new(l, x.div_euclid(size), z.div_euclid(size));
            let cy = y.div_euclid(size);
            if cy < *column.chunks().start() {
                return -1.0;
            }
            if cy > *column.chunks().end() {
                return 1.0;
            }
            column.voxels(cy).distance(Vec3::new(x.rem_euclid(size) as f32, y.rem_euclid(size) as f32, z.rem_euclid(size) as f32) / rings::cell(l) as f32)
        };
        assert!(at(0, ground - 30) < 0.0 && at(0, ground + 300) > 0.0 && at(2, ground - 30) < 0.0);
        edits::add(Edit { at: IVec3::new(x, ground, z), size: 50.0, shape: Shape::Ball, material: None });
        edits::add(Edit { at: IVec3::new(x, ground + 300, z), size: 20.0, shape: Shape::Block, material: Some(terrain::ROCK) });
        for l in [0, 2] {
            assert!(at(l, ground - 30) > 0.0, "cells of {} cm: no hole", rings::cell(l));
            assert!(at(l, ground + 300) < 0.0, "cells of {} cm: no block", rings::cell(l));
            assert!(at(l, ground - 70) < 0.0 && at(l, ground + 200) > 0.0);
        }
        // (Cells of 5.12 m: neither counts.)
        assert!(at(9, ground - 30) < 0.0 && at(9, ground + 300) > 0.0);
    }

    /// A chunk made from the eight finer ones has its surface where the land itself would put it, and still has when those were made that way too.
    #[test]
    fn a_chunk_made_from_finer_ones_is_the_land() {
        // (Round Karst's start, at three sizes of cell: 2, 8 and 64 cm.)
        for l in [1usize, 3, 6] {
            let size = rings::chunk_size(l);
            let (cx, cz) = ((-9200i32).div_euclid(size), 46100i32.div_euclid(size));
            let range = Column::new(l, cx, cz).chunks();
            let chunk = [cx, (*range.start() + *range.end()) / 2, cz];
            let land = written(l, chunk);
            let eight: Vec<Voxels> = (0..8).map(|c| written(l - 1, [chunk[0] * 2 + (c & 1), chunk[1] * 2 + (c >> 1 & 1), chunk[2] * 2 + (c >> 2)])).collect();
            let t = Instant::now();
            let once = octree::coarser(std::array::from_fn(|c| &eight[c]));
            let took = t.elapsed().as_secs_f32() * 1e3;
            let ((mean, worst), (mean_3, worst_3)) = (apart(&land, &once), apart(&land, &made(l, chunk, if l >= 3 { 3 } else { 1 })));
            println!("cells of {} cm: {mean:.4} of a cell apart on average, {worst:.4} at most, made in {took:.1} ms; from three rings finer {mean_3:.4} and {worst_3:.4}", rings::cell(l));
            assert!(mean < 0.01 && mean_3 < 0.01, "cells of {} cm: {mean} and {mean_3} of a cell apart", rings::cell(l));
        }
    }
}
