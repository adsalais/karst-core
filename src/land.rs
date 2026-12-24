//! The land written into the chunks' octrees: where terrain.rs says the
//! ground and the boulders are, and trees.rs the trees' wood and foliage,
//! as distances from their surface at the corners of the cells. And the
//! trees' leaf cards, chunk by chunk.

use crate::store::Stored;
use crate::octree::{self, POINTS, UNIT, Voxels, at};
use crate::rings::{self, CHUNK};
use crate::terrain::{self, Boulder};
use crate::trees::{self, Skeleton, Stick};
use std::sync::Arc;

use crate::edits::Edit;
use glam::{IVec3, Vec3};

/// The ground at a lattice point.
#[derive(Clone)]
struct Ground {
    height: f32,
    /// Which way its surface faces.
    normal: Vec3,
}

/// How far out of a stick its distance counts where it joins another, in
/// the other's `blend`s: the two are run together where they are less
/// than a blend apart, and that takes a quarter of a blend off the nearer.
pub const FILLET: f32 = 1.25;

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

/// How far each lattice point of a chunk is from the surface, as the
/// octree keeps it, and of what shape it is where that is nearer than
/// the land (nothing in the second if the chunk is land alone).
type Points = (Vec<i16>, Vec<(u8, u8)>);

/// A distance, in cells, as the octree keeps it.
/// (To the nearest whole number, halves away from nothing: `round`
/// itself is a call to the system's library for every point.)
fn kept(d: f32) -> i16 {
    let d = d.clamp(-1.0, 1.0) * UNIT;
    (d + 0.5f32.copysign(d)) as i16
}

/// The octree of a chunk from its points.
fn octree_of(points: &Option<Points>) -> Voxels {
    let Some((lattice, made)) = points else { return Voxels::Empty };
    octree::build_with(lattice, |x, y, z| {
        // (Of the shape that is deepest at one of its corners, if any is inside one.)
        let of_a_shape = (0..8).filter(|_| !made.is_empty()).map(|c| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))).filter(|&i| made[i].0 != 0 && lattice[i] < 0).min_by_key(|&i| lattice[i]);
        of_a_shape.map_or_else(
            // (The land's own ground: one material, whatever it shows. See `terrain::LAND`.)
            || (terrain::LAND, 0),
            |i| made[i],
        )
    })
}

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
    /// The wood of the pieces of cut trees that have come to lie in it,
    /// with its `known`, each from which change by hand on those are
    /// made in it (`felled::lying`): the holes dug before it came are
    /// not. (They were, and a trunk that came down over the hole it was
    /// cut by had round bites in it, or was in two.)
    fallen: Arc<Vec<(u64, Vec<Stick>, Vec<f32>)>>,
    /// The wood above the ground of the baked trees (forest.rs), with
    /// its `known`, in the rings finer than those that hold their
    /// grids: for the rays, as the grids are (`lay_baked`). Their
    /// roots are in `sticks`, with all the wood of the land's own.
    trunks: Arc<(Vec<Stick>, Vec<f32>)>,
    /// How many baked trees had been handed to the land when it was made (`trees::handings`).
    handings: u64,
    /// The trees whose foliage reaches into it, where their feet are, and what it is made of (`terrain::framed`).
    foliage: Arc<Vec<(Arc<Skeleton>, Vec3, u8)>>,
    /// The wood, with its `known`, and the foliage of what is left of
    /// cut trees where that is drawn from what was baked of it
    /// (lumber.rs): for the rays, as the grids are.
    apart: Arc<Apart>,
    /// The leaf cards whose feet are in it, as its ring draws them.
    cards: Arc<Vec<trees::Card>>,
    /// The baked trees that reach into it, where they are drawn from
    /// what was baked of them (forest.rs) and the ring holds foliage:
    /// what was baked of each in the ring's cells is copied into the
    /// column's chunks, for the rays (`Stands`).
    grids: Arc<Vec<Stands>>,
    /// What was added to the land as octrees (shapes.rs): each shape
    /// of the world's that is in it, the level it is read at (the
    /// column's, or the finest the shape is kept at), and which chunks
    /// of the column of that level it is in.
    shapes: Arc<Vec<(Stored, usize, Vec<i32>)>>,
    /// The lowest and highest the surface gets in it as the land is made, before any change by hand (cm).
    made: (f32, f32),
    /// What was changed by hand in it (`edits`), in order, each with its middle from the column's corner (cm).
    edits: Vec<(Vec3, Edit)>,
    /// The number of each (`edits::numbered`).
    numbers: Vec<u64>,
    /// The lowest and highest the surface gets in it (cm).
    low: f32,
    high: f32,
}

/// See `Column::apart`.
type Apart = (Vec<Stick>, Vec<f32>, Vec<(Arc<Skeleton>, Vec3, u8)>);

/// A baked tree in a column, for the rays: the tree is drawn from its
/// own meshes (forest.rs), and a ray never goes through a mesh, so the
/// land has it in its octrees too, and no surface is made from it
/// (`Column::written`).
///
/// It is not worked out again from its skeleton: of a load of 140 s
/// on the threads with the land's own trees, 50 s were writing the
/// trees into the chunks, 43 of them the distances and 37 in the
/// rings that hold foliage. What was baked of the tree in the ring's
/// cells (`bake::Grid`) is copied point for point. For that its foot
/// is on the ring's lattice, half a cell from where it is drawn at the
/// most, and it is turned by quarters (`trees::turned`): a lattice
/// point of the tree is one of the land.
#[derive(Clone, Copy)]
struct Stands {
    grid: &'static crate::bake::Grid,
    /// Its foot in the column's cells: from the column's corner, and from the world's zero upward.
    foot: IVec3,
    turn: u8,
    /// The box it is in as it is turned, in the same cells (the last point counted in).
    lo: IVec3,
    hi: IVec3,
}

/// A lattice point turned `turn` quarters of a turn about the upright through the origin, as `trees::turned` turns.
fn turned(p: IVec3, turn: u8) -> IVec3 {
    match turn % 4 {
        0 => p,
        1 => IVec3::new(-p.z, p.y, p.x),
        2 => IVec3::new(-p.x, p.y, -p.z),
        _ => IVec3::new(p.z, p.y, -p.x),
    }
}

impl Column {
    #[cfg(test)]
    pub fn new(l: usize, cx: i32, cz: i32) -> Column {
        Column::new_as(l, cx, cz, false)
    }

    /// `wooded`: with the plants of a finer ring, which this one does
    /// not draw (`trees::held_as`). That ring makes its surface from
    /// such land (`mesh::wooded`); this one is drawn and lit from its
    /// land without them.
    pub fn new_as(l: usize, cx: i32, cz: i32, wooded: bool) -> Column {
        Column::with_ground(l, cx, cz, wooded, None)
    }

    /// The same, with the ground and the boulders of `before`, the column as it was: no change by hand moves them.
    fn with_ground(l: usize, cx: i32, cz: i32, wooded: bool, before: Option<&Column>) -> Column {
        let s = rings::cell(l);
        let (x0, z0) = (cx * CHUNK * s, cz * CHUNK * s);
        // (The heights one point further out all round, for the slopes at the edge.)
        let wide = POINTS + 2;
        let grounds = || -> Vec<Ground> {
            let heights: Vec<f32> = (0..wide * wide).map(|i| terrain::height(x0 + ((i % wide) as i32 - 1) * s, z0 + ((i / wide) as i32 - 1) * s)).collect();
            (0..POINTS * POINTS)
                .map(|i| {
                    let h = |dx: usize, dz: usize| heights[i % POINTS + dx + wide * (i / POINTS + dz)];
                    Ground { height: h(1, 1), normal: Vec3::new(h(0, 1) - h(2, 1), 2.0 * s as f32, h(1, 0) - h(1, 2)).normalize() }
                })
                .collect()
        };
        let far = POINTS as i32 * s;
        let stones = || {
            let mut boulders = terrain::boulders((x0, z0), (x0 + far, z0 + far), s as f32);
            if terrain::CLUTTER.load(std::sync::atomic::Ordering::Relaxed) {
                boulders.extend(terrain::clutter((x0, z0), (x0 + far, z0 + far), s as f32));
            }
            boulders
        };
        let (ground, boulders) = before.map_or_else(|| (Arc::new(grounds()), Arc::new(stones())), |before| (before.ground.clone(), before.boulders.clone()));
        // The trees (`trees::standing`): the land's own, those planted by hand, or the viewer's. Each ring writes what its cells can show of them.
        let (mut sticks, mut foliage, mut cards) = (Vec::new(), Vec::new(), Vec::new());
        // (Of baked trees, in the land that is lit and in the rings finer than their grids': their trunks and limbs for the rays, written
        // from their skeletons as the land's own trees are. A ray goes 10 m in those rings before it comes to the grids'.)
        let whole = trees::baked() && !wooded && l < crate::bake::GRIDS_FROM;
        let mut trunks = Vec::new();
        let reaches = |lo: Vec3, hi: Vec3| hi.x >= 0.0 && lo.x <= far as f32 && hi.z >= 0.0 && lo.z <= far as f32;
        // (Where the trees are drawn from what was baked of them, forest.rs, the land holds their roots alone: each turned as its tree is.)
        let baked = trees::baked();
        let mut grids = Vec::new();
        // (Counted before the trees are found: the land has those handings at least.)
        let handings = trees::handings();
        // (With which baked tree each is; none for one the land makes itself, turned as it stood: `Standing::own`.)
        // (And of what is left of a cut tree, which is here without its leaf cards, what gives it with them: only the columns near enough to draw them ask.)
        type Leafy = Option<Box<dyn Fn() -> Arc<Skeleton>>>;
        // (Of what stands, or lies as it grew: no number, and not turned.)
        const UPRIGHT: (u8, glam::Quat) = (0, glam::Quat::IDENTITY);
        let standing: Vec<(Arc<Skeleton>, glam::DVec3, u8, Option<usize>, u64, Leafy, (u8, glam::Quat), bool)> = if baked {
            let shown_as = trees::held_as(l, wooded) as f32;
            let found = trees::baked_plants(&|layer| layer == 255 || shown_as <= trees::layer_shown_to(layer) as f32, s, true, (x0, z0), (x0 + far, z0 + far));
            let mut standing: Vec<_> = found.into_iter().map(|p| if !p.own {
                (p.grown(), p.foot(), p.turn, Some(crate::bake::id(p.species, p.seed, p.stage)), 0, None, UPRIGHT, false)
            } else if let Some(stump) = crate::felled::standing(&p, false) {
                let (whole, apart) = (stump.clone(), crate::felled::of(&p).is_some_and(|record| record.baked != 0));
                (stump, p.foot(), 0, None, 0, Some(Box::new(move || crate::felled::standing(&p, true).unwrap_or(whole.clone())) as Box<dyn Fn() -> Arc<Skeleton>>), UPRIGHT, apart)
            } else {
                (p.as_it_stands(), p.foot(), 0, None, 0, None, UPRIGHT, false)
            }).collect();
            // (And the pieces of cut trees that lie in it, wherever they grew: felled.rs.)
            if shown_as <= trees::layer_shown_to(0) as f32 {
                let out = (4 * s) as f64 + trees::Foliage::reach(s as f32) as f64;
                standing.extend(crate::felled::lying((x0 as f64 - out, z0 as f64 - out), ((x0 + far) as f64 + out, (z0 + far) as f64 + out)).into_iter().map(|(tree, foot, since, (of, _, piece))| {
                    let (frame, apart) = ((piece.frame, piece.pose.rot), piece.baked != 0);
                    (tree, foot, 0, None, since, Some(Box::new(move || piece.lying(&of, true)) as Box<dyn Fn() -> Arc<Skeleton>>), frame, apart)
                }));
            }
            standing
        } else {
            crate::trees::standing(s, trees::held_as(l, wooded), (x0, z0), (x0 + far, z0 + far)).into_iter().map(|(tree, foot)| (tree, foot, 0, None, 0, None, UPRIGHT, false)).collect()
        };
        let (mut fallen, mut apart_wood, mut apart_leaves) = (Vec::new(), Vec::new(), Vec::new());
        for (tree, foot, turn, id, since, leafy, (frame, lies), apart) in standing {
            let foot = Vec3::new((foot.x - x0 as f64) as f32, foot.y as f32, (foot.z - z0 as f64) as f32);
            // (What was baked of it for the rays, in the land that is lit: not in the land a finer ring's surface is made from.)
            if let Some(grid) = id.filter(|_| !wooded).and_then(|id| crate::bake::grid(id, l)) {
                let at = (foot / s as f32).round().as_ivec3();
                let (a, b) = (turned(grid.lo, turn), turned(grid.hi, turn));
                let (lo, hi) = (a.min(b) + at, a.max(b) + at);
                if hi.x >= 0 && lo.x < POINTS as i32 && hi.z >= 0 && lo.z < POINTS as i32 {
                    grids.push(Stands { grid, foot: at, turn, lo, hi });
                }
            }
            // Not a tree that is nowhere near: none of it is further from its foot than `spread`, and its
            // wood and foliage are written a little past themselves (`out` and `further` below). By its
            // height, as this went first, a juniper 67 cm tall with limbs over a metre long had no wood,
            // leaves or cards in the columns of the finest rings past 67 cm from its foot.
            let all = Vec3::new(tree.spread, 0.0, tree.spread) + tree.girth + 4.0 * s as f32 + trees::Foliage::reach(s as f32);
            if !reaches(foot - all, foot + all) {
                continue;
            }
            // (The viewer's tree stands on a floor, not on land.)
            let viewer = terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed);
            let on = |x: f32, z: f32| if viewer { foot.y } else { terrain::height((x0 as f64 + x as f64) as i32, (z0 as f64 + z as f64) as i32) };
            // (A baked tree, not one the land makes itself.)
            let baked = id.is_some();
            let mut wood = tree.wood_on(s as f32, foot, on, turn, if baked || apart { trees::Wood::Roots } else { trees::Wood::All }, Some(far as f32));
            wood.iter_mut().for_each(|w| w.bark = terrain::framed(w.bark, frame));
            // (Its bark runs as it grew, for the shaders to turn by its frame. One that has none is laid from the world, and its
            // bark is turned here.)
            if frame == 0 && lies != glam::Quat::IDENTITY {
                wood.iter_mut().filter(|w| w.axis != 0).for_each(|w| w.axis = trees::axis_code(lies * trees::axis_of(w.axis)));
            }
            if since > 0 && !wood.is_empty() {
                let known = known(&wood, s as f32);
                fallen.push((since, wood, known));
            } else {
                sticks.extend(wood);
            }
            if whole && baked {
                trunks.extend(tree.wood_on(s as f32, foot, on, turn, trees::Wood::Trunk, Some(far as f32)));
            }
            let further = trees::Foliage::reach(s as f32);
            if apart {
                if !wooded {
                    apart_wood.extend(tree.wood_on(s as f32, foot, on, turn, trees::Wood::Trunk, Some(far as f32)));
                    if s as f32 >= trees::FOLIAGE_CELL && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further)) {
                        let leaf = tree.leaf;
                        apart_leaves.push((tree, foot, leaf));
                    }
                }
                continue;
            }
            if !baked && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further)) {
                let inside = |p: Vec3| p.x >= 0.0 && p.x < far as f32 && p.z >= 0.0 && p.z < far as f32;
                if (s as f32) <= trees::FOLIAGE_CELL && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot, hi + foot)) {
                    // (Those nowhere near left out first: of an oak's 100 000, all but a few.)
                    let near = |p: Vec3| p.x > -1.0 && p.x < far as f32 + 1.0 && p.z > -1.0 && p.z < far as f32 + 1.0;
                    let with_cards = leafy.map_or_else(|| tree.clone(), |leafy| leafy());
                    cards.extend(with_cards.cards().iter().filter(|c| near(c.foot + foot) && inside(terrain::exact(c.foot) + foot)).filter_map(|c| c.in_ring(s as f32)).map(|c| trees::Card { foot: terrain::exact(c.foot) + foot, material: terrain::framed(c.material, frame), ..c }));
                }
                let leaf = terrain::framed(tree.leaf, frame);
                foliage.push((tree, foot, leaf));
            }
        }
        let known = known(&sticks, s as f32);
        let trunks_known = self::known(&trunks, s as f32);
        let trunks = Arc::new((trunks, trunks_known));
        let mut low = ground.iter().map(|g| g.height).fold(f32::MAX, f32::min);
        let mut high = ground.iter().map(|g| g.height).fold(f32::MIN, f32::max);
        if terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
            // (The viewer's scene has no land: only its shapes count, and a column without any has no chunk.)
            (low, high) = (boulders.iter().map(|b| b.centre.y - b.radii.y).fold(f32::MAX, f32::min), f32::MIN);
            low = sticks.iter().map(|w| w.a.y.min(w.b.y) - w.ra).fold(low, f32::min);
        }
        let top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(high, f32::max);
        fallen.sort_by_key(|lot: &(u64, Vec<Stick>, Vec<f32>)| lot.0);
        let mut top = sticks.iter().chain(&trunks.0).chain(fallen.iter().flat_map(|lot| &lot.1)).map(|w| w.a.y.max(w.b.y) + w.ra + w.blend * 0.25).fold(top, f32::max);
        top = apart_wood.iter().map(|w: &Stick| w.a.y.max(w.b.y) + w.ra + w.blend * 0.25).fold(top, f32::max);
        top = apart_leaves.iter().filter_map(|(tree, foot, _): &(Arc<Skeleton>, Vec3, u8)| tree.foliage.bounds().map(|(_, hi)| hi.y + foot.y + trees::Foliage::reach(s as f32))).fold(top, f32::max);
        let apart = (apart_wood, apart_leaves);
        let apart = {
            let known = self::known(&apart.0, s as f32);
            Arc::new((apart.0, known, apart.1))
        };
        top = grids.iter().map(|g: &Stands| (g.hi.y * s) as f32).fold(top, f32::max);
        // (As far as the foliage goes in the cells the surface is made from, which may be a coarser ring's: `chunks`. In the
        // rings too fine for its masses, as far as the leaf cards: as far as the masses there too, the columns under a crown
        // were as tall as the tree, and for a hole in an oak in a thick wood 5083 chunks were made again, 4720 so.)
        if s as f32 >= trees::FOLIAGE_CELL {
            let further = trees::Foliage::reach(crate::mesh::meshed(l) as f32);
            for (lo, hi) in foliage.iter().filter_map(|(tree, foot, _)| tree.foliage.bounds().map(|(lo, hi)| (lo.y + foot.y - further, hi.y + foot.y + further))) {
                (low, top) = (low.min(lo), top.max(hi));
            }
        } else {
            (low, top) = cards.iter().fold((low, top), |(low, top), c: &trees::Card| (low.min(c.foot.y), top.max(c.foot.y)));
        }
        // (The chunks the world has a shape in are the column's too, whatever the land does there.)
        let mut shapes = Vec::new();
        let reach = IVec3::new(s, 0, s);
        for shape in crate::store::shapes_reaching(IVec3::new(x0, i32::MIN, z0) - reach, IVec3::new(x0 + rings::chunk_size(l), i32::MAX, z0 + rings::chunk_size(l)) + reach) {
            // (Land of wider cells than any it is kept in does not show it.)
            let read = l.max(shape.finest as usize);
            let size = rings::chunk_size(read);
            let chunks = if l > shape.coarsest as usize { Vec::new() } else { crate::store::shape_chunks(shape.id, read, x0.div_euclid(size), z0.div_euclid(size)) };
            if let (Some(&lowest), Some(&highest)) = (chunks.iter().min(), chunks.iter().max()) {
                (low, top) = (low.min((lowest * size + s) as f32), top.max(((highest + 1) * size - 2 * s) as f32));
                shapes.push((shape, read, chunks));
            }
        }
        Column { l, shapes: Arc::new(shapes), corner: (x0, z0), ground, boulders, sticks: Arc::new(sticks), known: Arc::new(known), fallen: Arc::new(fallen), trunks, handings, foliage: Arc::new(foliage), cards: Arc::new(cards), grids: Arc::new(grids), apart, made: (low, top), edits: Vec::new(), numbers: Vec::new(), low, high: top }.with_changes()
    }

    /// The column with the changes by hand as they are now: the land
    /// itself is as it was, and is not worked out again (3.2 ms a
    /// column among 100 trees, which was a fifth of what the threads
    /// did for a hole of 4 m). If a baked tree has been handed to the
    /// land since it was made, it may hold that tree as it was: its
    /// trees are found again.
    pub fn changed(&self, wooded: bool) -> Column {
        if self.handings == trees::handings() {
            return self.with_changes();
        }
        let size = rings::chunk_size(self.l);
        Column::with_ground(self.l, self.corner.0 / size, self.corner.1 / size, wooded, Some(self))
    }

    /// `written`, for a chunk that was `before` for the rays when a
    /// tree in it that is now the land's own was drawn from what was
    /// baked of it: in the rings that have no grid of it the rays go
    /// through the same wood either way, which is not written again.
    /// But the land's own wood swells where it joins (`Stick::blend`,
    /// by a quarter of that): where it does by more than half a cell,
    /// the chunk is written whole.
    pub fn written_over(&self, cy: i32, before: &Voxels) -> (Voxels, Option<Voxels>) {
        let s = rings::cell(self.l) as f32;
        let (lo, hi) = (Vec3::new(0.0, (cy * CHUNK) as f32 * s, 0.0), Vec3::new(1.0, (cy + 1) as f32, 1.0) * CHUNK as f32 * s);
        let near = |w: &Stick| {
            let out = w.ra + w.blend + 3.0 * s;
            (w.a.min(w.b) - out).cmple(hi).all() && (w.a.max(w.b) + out).cmpge(lo).all()
        };
        if self.sticks.iter().any(|w| w.blend > 2.0 * s && near(w)) {
            return self.written(cy);
        }
        // (Where another tree is still drawn from what was baked of it, a surface is made without that one.)
        (before.clone(), self.trunks.0.iter().any(near).then(|| octree_of(&self.points(cy, true))))
    }

    /// The column with the changes by hand as they are now.
    fn with_changes(&self) -> Column {
        let (s, (x0, z0)) = (rings::cell(self.l), self.corner);
        let far = POINTS as i32 * s;
        let (mut low, mut top) = self.made;
        // What was changed by hand: a hole may go under the lowest ground, and a block stand over all the rest.
        // (One cell further out than its shape: a distance is told that far.)
        let reach = IVec3::new(s, 0, s);
        let (numbers, edits): (Vec<u64>, Vec<(Vec3, Edit)>) = crate::edits::numbered(IVec3::new(x0, i32::MIN, z0) - reach, IVec3::new(x0 + far, i32::MAX, z0 + far) + reach, s).into_iter().map(|(number, edit)| (number, ((edit.at - IVec3::new(x0, 0, z0)).as_vec3(), edit))).unzip();
        for (at, edit) in &edits {
            low = low.min(at.y - edit.size);
            if edit.material.is_some() {
                top = top.max(at.y + edit.size);
            }
        }
        Column { edits, numbers, low, high: top, ..self.clone() }
    }

    /// The world's shapes in chunk `cy`, each as a lattice like the
    /// land's own: how far each point is from its surface, and of what
    /// it is there. None for one the chunk is all inside.
    ///
    /// A shape kept at the column's level is read as it is. Under the
    /// finest level it is kept at, the chunk of that level which this
    /// one is in is read, and the distances between its points worked
    /// out from those at its points: the surface is the same one, to
    /// the finer cells.
    fn stored(&self, cy: i32) -> Vec<Option<(Vec<i16>, Vec<(u8, u8)>)>> {
        let mut found = Vec::new();
        let origin = IVec3::new(self.corner.0, cy * rings::chunk_size(self.l), self.corner.1);
        for (shape, read, chunks) in self.shapes.iter() {
            let within = origin.div_euclid(IVec3::splat(rings::chunk_size(*read)));
            if !chunks.contains(&within.y) {
                continue;
            }
            let kept = |found: &mut Vec<_>| match crate::store::shape(shape.id, *read, within.x, within.y, within.z).map(|bytes| crate::compact::decode(&bytes)) {
                Some(Voxels::Tree(tree)) => Some(tree.lattice()),
                Some(Voxels::Solid) => {
                    found.push(None);
                    None
                }
                _ => None,
            };
            if *read == self.l {
                let theirs = kept(&mut found);
                found.extend(theirs.map(Some));
                continue;
            }
            // (The chunks of a column are made one after another, and
            // many are in the same chunk of theirs: the last one read
            // is kept by each thread, 1.1 MB.)
            thread_local! {
                static LAST: std::cell::RefCell<Option<((u32, usize, IVec3), std::rc::Rc<(Vec<i16>, Vec<(u8, u8)>)>)>> = const { std::cell::RefCell::new(None) };
            }
            let which = (shape.id, *read, within);
            let last = LAST.with_borrow(|last| last.as_ref().filter(|last| last.0 == which).map(|last| last.1.clone()));
            let Some(theirs) = last.or_else(|| kept(&mut found).map(std::rc::Rc::new)) else { continue };
            LAST.set(Some((which, theirs.clone())));
            let (theirs, of) = &*theirs;
            // One of their cells is `wide` of this chunk's, and the chunk
            // starts `from` cells into theirs. Their cells are gone
            // through: one further from the surface at all its corners
            // than a cell of this chunk is all out of the shape or all
            // in it, here too, and only the others have the distances
            // between their corners worked out.
            let wide = 1usize << (read - self.l);
            let near = UNIT / wide as f32;
            let from = ((origin - within * rings::chunk_size(*read)) / rings::cell(self.l)).as_usizevec3();
            let (first, last) = (from / wide, (from + POINTS - 2) / wide);
            let (mut lattice, mut made) = (vec![UNIT as i16; theirs.len()], vec![(0, 0); theirs.len()]);
            let (mut out, mut inside) = (true, true);
            for cell in (first.y..=last.y).flat_map(|y| (first.z..=last.z).flat_map(move |z| (first.x..=last.x).map(move |x| glam::USizeVec3::new(x, y, z)))) {
                let corners: [usize; 8] = std::array::from_fn(|c| at(cell.x + (c & 1), cell.y + (c >> 1 & 1), cell.z + (c >> 2)));
                let d = corners.map(|i| theirs[i] as f32);
                let (least, most) = d.iter().fold((f32::MAX, f32::MIN), |(least, most), &d| (least.min(d), most.max(d)));
                if least >= near {
                    inside = false;
                    continue;
                }
                out = false;
                // (This chunk's points that are in the cell, its sides too.)
                let lo = (cell * wide).saturating_sub(from);
                let hi = ((cell + 1) * wide - from).min(glam::USizeVec3::splat(POINTS - 1));
                if most <= -near {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            lattice[at(lo.x, y, z)..=at(hi.x, y, z)].fill(-(UNIT as i16));
                        }
                    }
                    continue;
                }
                inside = false;
                // (Of what: as a corner of the cell that is of anything.)
                let material = corners.iter().map(|&i| of[i]).find(|of| of.0 != 0).unwrap_or((0, 0));
                let part = |p: usize, axis: usize| (from[axis] + p - cell[axis] * wide) as f32 / wide as f32;
                for y in lo.y..=hi.y {
                    let ty = part(y, 1);
                    for z in lo.z..=hi.z {
                        let tz = part(z, 2);
                        let along: [f32; 2] = std::array::from_fn(|x| {
                            let across = |c: usize| d[c | x] * (1.0 - ty) + d[c | x | 2] * ty;
                            (across(0) * (1.0 - tz) + across(4) * tz) * wide as f32
                        });
                        for x in lo.x..=hi.x {
                            let tx = part(x, 0);
                            let i = at(x, y, z);
                            (lattice[i], made[i]) = ((along[0] * (1.0 - tx) + along[1] * tx).clamp(-UNIT, UNIT).round() as i16, material);
                        }
                    }
                }
            }
            if !out {
                found.push((!inside).then_some((lattice, made)));
            }
        }
        found
    }

    /// A column of a tree by itself, its foot at the world's origin
    /// and no ground under it, for what is baked of it (bake.rs): its
    /// `wood` without its roots, which are the land's to lay on its
    /// ground, its `masses` of foliage, or both.
    pub fn alone(l: usize, cx: i32, cz: i32, tree: &Arc<Skeleton>, wood: bool, masses: bool) -> Column {
        let s = rings::cell(l);
        let (x0, z0) = (cx * CHUNK * s, cz * CHUNK * s);
        let far = (POINTS as i32 * s) as f32;
        let foot = Vec3::new(-x0 as f32, 0.0, -z0 as f32);
        let reaches = |lo: Vec3, hi: Vec3| hi.x >= 0.0 && lo.x <= far && hi.z >= 0.0 && lo.z <= far;
        let (mut sticks, mut foliage) = (Vec::new(), Vec::new());
        let further = trees::Foliage::reach(s as f32);
        if masses && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further)) {
            foliage.push((tree.clone(), foot, tree.leaf));
        }
        if wood {
            let mut wood = tree.wood_on(s as f32, foot, |_, _| foot.y, 0, trees::Wood::Trunk, None);
            let most = wood.iter().map(|w: &Stick| w.blend).fold(0.0, f32::max);
            wood.retain(|w: &Stick| {
                let out = w.ra + FILLET * most + 3.0 * s as f32;
                reaches(w.a.min(w.b) - out, w.a.max(w.b) + out)
            });
            sticks = wood;
        }
        let known = known(&sticks, s as f32);
        let (mut low, mut top) = (f32::MAX, f32::MIN);
        for w in &sticks {
            (low, top) = (low.min(w.a.y.min(w.b.y) - w.ra), top.max(w.a.y.max(w.b.y) + w.ra + w.blend * 0.25));
        }
        for (lo, hi) in foliage.iter().filter_map(|(tree, foot, _)| tree.foliage.bounds().map(|(lo, hi)| (lo.y + foot.y - further, hi.y + foot.y + further))) {
            (low, top) = (low.min(lo), top.max(hi));
        }
        let ground = vec![Ground { height: -1.0e7, normal: Vec3::Y }; POINTS * POINTS];
        Column { l, shapes: Arc::new(Vec::new()), corner: (x0, z0), ground: Arc::new(ground), boulders: Arc::new(Vec::new()), sticks: Arc::new(sticks), known: Arc::new(known), fallen: Default::default(), trunks: Default::default(), handings: 0, foliage: Arc::new(foliage), cards: Arc::new(Vec::new()), grids: Arc::new(Vec::new()), apart: Default::default(), made: (low, top), edits: Vec::new(), numbers: Vec::new(), low, high: top }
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
        // (A cell further: of those the surface is made from, which may be a coarser ring's and four
        // times as wide, `mesh::coarser`. A chunk the column had not would have none of its surface drawn.)
        let s = crate::mesh::meshed(self.l) as f32;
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

    /// Chunk `cy` of the column, as a ray finds it.
    pub fn voxels(&self, cy: i32) -> Voxels {
        self.written(cy).0
    }

    /// Chunk `cy` as a ray finds it; and, if that has anything of a
    /// baked tree that no surface is made from, as a surface is made
    /// from it: the land with no more of a baked tree than its roots.
    ///
    /// Both from one writing of the land. (The second was written by
    /// itself at first: 14.8 s of a load of 130 s on the threads.)
    pub fn written(&self, cy: i32) -> (Voxels, Option<Voxels>) {
        let mut points = self.points(cy, true);
        let land = octree_of(&points);
        if self.lay_baked(cy, &mut points) | self.lay_apart(cy, &mut points) { (octree_of(&points), Some(land)) } else { (land, None) }
    }

    /// Chunk `cy` as a finer ring's surface is made from it: with no mass of foliage (`mesh::bare`), and no more of a baked tree than its roots.
    pub fn without_leaves(&self, cy: i32) -> Voxels {
        octree_of(&self.points(cy, false))
    }

    /// Whether chunk `cy` has any mass of foliage in it.
    pub fn leafy(&self, cy: i32) -> bool {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s;
        s >= trees::FOLIAGE_CELL && self.foliage.iter().any(|(tree, foot, _)| tree.foliage.touches(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s))
    }

    /// Lays over chunk `cy` (its `points`) the baked trees that are in
    /// it, each wherever it is nearer than what is there: what was
    /// baked of it in this ring's cells, point for point (`Stands`),
    /// or its trunk and limbs where the ring has no grids. Gives
    /// whether anything changed.
    ///
    /// (After the changes by hand: a baked tree that one reaches is the
    /// land's own, `trees::Standing::own`, and is not here.)
    fn lay_baked(&self, cy: i32, points: &mut Option<Points>) -> bool {
        let s = rings::cell(self.l) as f32;
        let air = || (vec![UNIT as i16; POINTS * POINTS * POINTS], Vec::new());
        let mut changed = false;
        let mut lay = |(lattice, made): &mut Points, i: usize, d: i16, of: (u8, u8)| {
            if d < lattice[i] {
                if made.is_empty() {
                    made.resize(lattice.len(), (0, 0));
                }
                (lattice[i], made[i]) = (d, of);
                changed = true;
            }
        };
        let trunks = wood(&self.trunks.0, &self.trunks.1, Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s, s);
        for (i, (d, bark)) in self::points(&trunks).filter(|(_, w)| w.0 < s) {
            lay(points.get_or_insert_with(air), i, kept(d / s), bark);
        }
        for g in self.grids.iter().filter(|g| g.hi.y >= cy * CHUNK && g.lo.y <= (cy + 1) * CHUNK) {
            // (The chunk's box as the tree has it, turned back; and a step along a row of the tree's, in the chunk's list of points.)
            let (up, back) = (IVec3::new(0, cy * CHUNK, 0), 4 - g.turn % 4);
            let (a, b) = (turned(up - g.foot, back), turned(up + POINTS as i32 - 1 - g.foot, back));
            let along = turned(IVec3::X, g.turn);
            let step = along.x as isize + POINTS as isize * along.z as isize;
            g.grid.within(a.min(b), a.max(b), &mut |begins, theirs, of| {
                let first = turned(begins, g.turn) + g.foot - up;
                let mut i = at(first.x as usize, first.y as usize, first.z as usize) as isize;
                let points = points.get_or_insert_with(air);
                for (theirs, of) in theirs.iter().zip(of) {
                    lay(points, i as usize, *theirs, (of[0], of[1]));
                    i += step;
                }
            });
        }
        changed
    }

    /// The same of what is drawn from what was baked of a cut tree: its
    /// foliage, and its wood over that (as in `points`). Gives whether there is any here.
    fn lay_apart(&self, cy: i32, points: &mut Option<Points>) -> bool {
        let (wood_there, known, leaves) = &*self.apart;
        if wood_there.is_empty() && leaves.is_empty() {
            return false;
        }
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s;
        let mut changed = false;
        let mut lay = |i: usize, d: f32, of: (u8, u8), over: bool| {
            let (lattice, made) = points.get_or_insert_with(|| (vec![UNIT as i16; POINTS * POINTS * POINTS], Vec::new()));
            if made.is_empty() {
                made.resize(lattice.len(), (0, 0));
            }
            if (over && terrain::foliage(made[i].0)) || (d < s && kept(d / s) <= lattice[i]) {
                (lattice[i], made[i]) = (kept(d / s), if d < s { of } else { (0, 0) });
                changed = true;
            }
        };
        for (tree, foot, leaf) in leaves {
            tree.foliage.near(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s, s, &mut |[x, y, z], run, d| (x..x + run).for_each(|x| lay(at(x, y, z), d, (*leaf, 0), false)));
        }
        for (i, (d, bark)) in self::points(&wood(wood_there, known, origin, s)).filter(|(_, w)| w.0 < 2.0 * s) {
            lay(i, d, bark, true);
        }
        changed
    }

    /// The land at every lattice point of chunk `cy`, all but what is
    /// baked of trees (`lay_baked`): none if it is all air. Without
    /// `leaves`, with no mass of foliage (`mesh::bare`).
    fn points(&self, cy: i32, leaves: bool) -> Option<Points> {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new(0.0, (cy * CHUNK) as f32, 0.0) * s;
        // How far every lattice point is from the surface, as the octree
        // keeps it. From the ground: its height above it, made shorter by
        // the slope, which is about the distance straight to it.
        // A chunk that is all in a hole dug by hand, and a cell further
        // in, with nothing built in it since: air, whatever was there.
        let (lo, hi) = (origin - s, origin + (POINTS as f32) * s);
        let dug = self.edits.iter().rposition(|(at, edit)| edit.material.is_none() && edit.holds(lo - *at, hi - *at));
        let fallen: Vec<(u64, Vec<WoodBlock>)> = self.fallen.iter().map(|(since, sticks, known)| (*since, self::wood(sticks, known, origin, s))).filter(|lot| !lot.1.is_empty()).collect();
        if fallen.is_empty() && dug.is_some_and(|dug| self.edits[dug + 1..].iter().all(|(at, edit)| edit.material.is_none() || edit.distance(at.clamp(lo, hi) - *at) > 0.0)) {
            return None;
        }
        let from_ground = |g: &Ground, y: usize| (origin.y + y as f32 * s - g.height) * g.normal.y;
        let kept = |d: f32| kept(d / s);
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
        let touches = |(tree, foot, _): &(Arc<Skeleton>, Vec3, u8)| tree.foliage.touches(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s);
        let leafy = leaves && s >= trees::FOLIAGE_CELL && self.foliage.iter().any(touches);
        // (The wood is known this much further out than it is written, to clear the foliage from round it: below.)
        let sleeve = 2.0 * s;
        let wood = wood(&self.sticks, &self.known, origin, s);
        let over_the_ground = near.iter().all(|&(_, hi)| hi < 0);
        let reaches = |lo: Vec3, hi: Vec3| lo.cmple(origin + (POINTS - 1) as f32 * s).all() && hi.cmpge(origin).all();
        let stored = self.stored(cy);
        let built = !stored.is_empty() || self.edits.iter().any(|(at, edit)| edit.material.is_some() && reaches(*at - edit.size - s, *at + edit.size + s));
        if over_the_ground && !leafy && !built && wood.iter().chain(fallen.iter().flat_map(|lot| &lot.1)).all(|w| w.2.iter().all(|w| w.0 >= s)) && !self.boulders.iter().any(|b| reaches(b.centre - b.radii, b.centre + b.radii)) {
            return None;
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
        let shapes = leafy || !wood.is_empty() || !fallen.is_empty() || !self.boulders.is_empty() || !self.edits.is_empty() || !stored.is_empty();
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
        for (tree, foot, leaf) in self.foliage.iter().filter(|tree| leafy && touches(tree)) {
            tree.foliage.near(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s, s, &mut |[x, y, z], run, d| {
                // (A row deep in a mass, in a chunk the ground does not reach: nothing to compare.)
                if run > 1 && over_the_ground {
                    lattice[at(x, y, z)..at(x + run, y, z)].fill(-(UNIT as i16));
                    made[at(x, y, z)..at(x + run, y, z)].fill((*leaf, 0));
                    return;
                }
                for x in x..x + run {
                    if d < s && d < from_ground(&self.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                        lattice[at(x, y, z)] = kept(d);
                        made[at(x, y, z)] = (*leaf, 0);
                    }
                }
            });
        }
        // The wood, after the foliage: where both are, it is wood.
        for (i, (d, bark)) in self::points(&wood).filter(|(_, w)| w.0 < sleeve) {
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
        // The world's shapes: each is there wherever it is nearer
        // than what the land has, like a boulder. (A chunk that is
        // all inside one is solid, with no material: what a hole lays
        // bare of it is rock.)
        for shape in &stored {
            match shape {
                None => lattice.fill(-(UNIT as i16)),
                Some((theirs, of)) => {
                    for i in 0..lattice.len() {
                        if theirs[i] < lattice[i] {
                            (lattice[i], made[i]) = (theirs[i], of[i]);
                        }
                    }
                }
            }
        }
        // What was changed by hand, last and in the order it was made:
        // a block is one more shape, and a hole takes away whatever is
        // there, the ground, a boulder or a tree's wood. What a hole
        // lays bare of the ground is rock, not the grass that was on it.
        // (A piece of a cut tree that has come to lie, after those made before it came: see `fallen`.)
        let lay = |lot: &Vec<WoodBlock>, lattice: &mut Vec<i16>, made: &mut Vec<(u8, u8)>| {
            for (i, (d, bark)) in self::points(lot).filter(|(_, w)| w.0 < sleeve) {
                if terrain::foliage(made[i].0) || (d < s && kept(d) <= lattice[i]) {
                    (lattice[i], made[i]) = (kept(d), if d < s { bark } else { (0, 0) });
                }
            }
        };
        let mut lying = fallen.iter().peekable();
        for ((middle, edit), number) in self.edits.iter().zip(&self.numbers) {
            while let Some((_, lot)) = lying.next_if(|lot| lot.0 <= *number) {
                lay(lot, &mut lattice, &mut made);
            }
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
        for (_, lot) in lying {
            lay(lot, &mut lattice, &mut made);
        }
        Some((lattice, made))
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
        // (Far from where the other tests look: the list of changes is the program's one. And without
        // the land's own trees: where the cells are 5.12 m wide, the air over the ground there is a crown.)
        trees::BARE.set(true);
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
        // (Round Karst's start, at three sizes of cell: 2, 8 and 64 cm. And without the land's own trees: a tree
        // is written by each ring as its cells can show it, and is not the same from one ring to the next.)
        trees::BARE.set(true);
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
