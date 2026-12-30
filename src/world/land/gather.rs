//! What stands in a column of the land, and what lies in it: found once,
//! before any chunk of it is written.

use super::*;
use crate::trees::{bake, felled};
use crate::store::Stored;
use crate::trees::{self, Skeleton, Stick};
use crate::world::atlas::{self, Surface};
use crate::world::octree::POINTS;
use crate::world::rings;
use crate::world::terrain::{self, Boulder};
use glam::{IVec3, Vec3};
use std::sync::Arc;

/// A column's square of land, and the cells it is written in.
pub(super) struct ColumnSquare {
    pub(super) l: usize,
    /// How wide a cell is (cm).
    pub(super) s: i32,
    pub(super) x0: i32,
    pub(super) z0: i32,
    /// From its corner to past its last lattice point (cm).
    pub(super) far: i32,
    /// See `Column::new_as`.
    pub(super) wooded: bool,
}

/// What gives a tree with its leaf cards, where it is here without.
type Leafy = Option<Box<dyn Fn() -> Arc<Skeleton>>>;

/// A tree, or a piece of one, that may reach into a column.
pub(super) struct Stood {
    tree: Arc<Skeleton>,
    foot: glam::DVec3,
    /// How many quarters it is turned.
    turn: u8,
    /// Which baked tree it is; none for one the land makes itself, turned as it stood (`Standing::own`).
    id: Option<usize>,
    /// From which change by hand on those are made in it: 0 for what stands.
    since: u64,
    /// What is left of a cut tree is here without its leaf cards: only the columns near enough to draw them ask.
    leafy: Leafy,
    /// The number of its frame, and how it is turned as it lies: 0 and not at all for what stands, or lies as it grew.
    frame: u8,
    lies: glam::Quat,
    /// Drawn from what was baked of it: the land has it for the rays alone.
    apart: bool,
}

impl Stood {
    /// A tree the land makes itself, as it grew.
    fn own(tree: Arc<Skeleton>, foot: glam::DVec3) -> Stood {
        Stood { tree, foot, turn: 0, id: None, since: 0, leafy: None, frame: 0, lies: glam::Quat::IDENTITY, apart: false }
    }
}

impl ColumnSquare {
    /// The ground at every lattice point seen from above.
    pub(super) fn ground(&self) -> Vec<GroundPoint> {
        let ColumnSquare { s, x0, z0, .. } = *self;
        // (The heights one point further out all round, for the slopes at the edge.)
        let wide = POINTS + 2;
        let surface: Vec<Surface> = match atlas::there() {
            Some(atlas) => atlas.surface((x0 - s, z0 - s), s, wide, wide),
            None => (0..wide * wide).map(|i| Surface { height: terrain::height(x0 + ((i % wide) as i32 - 1) * s, z0 + ((i / wide) as i32 - 1) * s), water: None, of: 0, beds: None }).collect(),
        };
        (0..POINTS * POINTS)
            .map(|i| {
                let at = |dx: usize, dz: usize| surface[i % POINTS + dx + wide * (i / POINTS + dz)];
                let h = |dx: usize, dz: usize| at(dx, dz).height;
                let normal = Vec3::new(h(0, 1) - h(2, 1), 2.0 * s as f32, h(1, 0) - h(1, 2)).normalize();
                GroundPoint { height: h(1, 1), of: at(1, 1).of, normal, beds: at(1, 1).beds }
            })
            .collect()
    }

    pub(super) fn boulders(&self) -> Vec<Boulder> {
        let ColumnSquare { s, x0, z0, far, .. } = *self;
        let mut boulders = terrain::boulders((x0, z0), (x0 + far, z0 + far), s as f32);
        if terrain::CLUTTER.load(std::sync::atomic::Ordering::Relaxed) {
            boulders.extend(terrain::clutter((x0, z0), (x0 + far, z0 + far), s as f32));
        }
        boulders
    }

    /// The trees (`trees::standing`): the land's own, those planted by hand, or the viewer's. Each ring writes what its cells can show of them.
    pub(super) fn standing(&self) -> Vec<Stood> {
        let ColumnSquare { l, s, x0, z0, far, wooded } = *self;
        // (A generated world has no trees yet.)
        if atlas::there().is_some() {
            return Vec::new();
        }
        if !trees::baked() {
            return trees::standing(s, trees::held_as(l, wooded), (x0, z0), (x0 + far, z0 + far)).into_iter().map(|(tree, foot)| Stood::own(tree, foot)).collect();
        }
        let shown_as = trees::held_as(l, wooded) as f32;
        let found = trees::baked_plants(&|layer| layer == 255 || shown_as <= trees::layer_shown_to(layer) as f32, s, true, (x0, z0), (x0 + far, z0 + far));
        let mut standing: Vec<Stood> = found.into_iter().map(|p| if !p.own {
            Stood { turn: p.turn, id: Some(bake::id(p.species, p.seed, p.stage)), ..Stood::own(p.grown(), p.foot()) }
        } else if let Some(stump) = felled::standing(&p, false) {
            let (whole, apart) = (stump.clone(), felled::of(&p).is_some_and(|record| record.baked != 0));
            Stood { leafy: Some(Box::new(move || felled::standing(&p, true).unwrap_or(whole.clone()))), apart, ..Stood::own(stump, p.foot()) }
        } else {
            Stood::own(p.as_it_stands(), p.foot())
        }).collect();
        // (And the pieces of cut trees that lie in it, wherever they grew: felled.rs.)
        if shown_as <= trees::layer_shown_to(0) as f32 {
            let out = (4 * s) as f64 + trees::Foliage::reach(s as f32) as f64;
            let lying = felled::lying((x0 as f64 - out, z0 as f64 - out), ((x0 + far) as f64 + out, (z0 + far) as f64 + out));
            standing.extend(lying.into_iter().map(|(tree, foot, since, (of, _, piece))| {
                Stood { since, frame: piece.frame, lies: piece.pose.rot, apart: piece.baked != 0, leafy: Some(Box::new(move || piece.lying(&of, true))), ..Stood::own(tree, foot) }
            }));
        }
        standing
    }

    /// The world's shapes that are in it, and the lowest and highest with them: the chunks the world has a shape in are the column's too, whatever the land does there.
    pub(super) fn shapes(&self, mut low: f32, mut top: f32) -> (Vec<(Stored, usize, Vec<i32>)>, f32, f32) {
        let ColumnSquare { l, s, x0, z0, .. } = *self;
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
        (shapes, low, top)
    }
}

/// What a column has of the trees: see `Column` for each.
#[derive(Default)]
pub(super) struct Found {
    pub(super) sticks: Vec<Stick>,
    pub(super) trunks: Vec<Stick>,
    pub(super) fallen: Vec<(u64, Vec<Stick>, Vec<f32>)>,
    pub(super) grids: Vec<Stands>,
    pub(super) foliage: Vec<(Arc<Skeleton>, Vec3, u8)>,
    pub(super) cards: Vec<trees::Card>,
    /// The wood and the foliage of `Column::apart`.
    pub(super) wood_apart: Vec<Stick>,
    pub(super) leaves_apart: Vec<(Arc<Skeleton>, Vec3, u8)>,
}

impl Found {
    /// Takes what the column has of one tree.
    pub(super) fn take(&mut self, place: &ColumnSquare, stood: Stood) {
        let ColumnSquare { l, s, x0, z0, far, wooded } = *place;
        let Stood { tree, foot, turn, id, since, leafy, frame, lies, apart } = stood;
        // (Of baked trees, in the land that is lit and in the rings finer than their grids': their trunks and limbs for the rays, written
        // from their skeletons as the land's own trees are. A ray goes 10 m in those rings before it comes to the grids'. Where the trees
        // are drawn from what was baked of them, forest.rs, the land holds their roots alone: each turned as its tree is.)
        let whole = trees::baked() && !wooded && l < bake::GRIDS_FROM;
        let reaches = |lo: Vec3, hi: Vec3| hi.x >= 0.0 && lo.x <= far as f32 && hi.z >= 0.0 && lo.z <= far as f32;
        let foot = Vec3::new((foot.x - x0 as f64) as f32, foot.y as f32, (foot.z - z0 as f64) as f32);
        // (What was baked of it for the rays, in the land that is lit: not in the land a finer ring's surface is made from.)
        if let Some(grid) = id.filter(|_| !wooded).and_then(|id| bake::grid(id, l)) {
            let at = (foot / s as f32).round().as_ivec3();
            let (a, b) = (turned(grid.lo, turn), turned(grid.hi, turn));
            let (lo, hi) = (a.min(b) + at, a.max(b) + at);
            if hi.x >= 0 && lo.x < POINTS as i32 && hi.z >= 0 && lo.z < POINTS as i32 {
                self.grids.push(Stands { grid, foot: at, turn, lo, hi });
            }
        }
        // Not a tree that is nowhere near: none of it is further from its foot than `spread`, and its
        // wood and foliage are written a little past themselves (`out` and `further` below). By its
        // height, as this went first, a juniper 67 cm tall with limbs over a metre long had no wood,
        // leaves or cards in the columns of the finest rings past 67 cm from its foot.
        let all = Vec3::new(tree.spread, 0.0, tree.spread) + tree.girth + 4.0 * s as f32 + trees::Foliage::reach(s as f32);
        if !reaches(foot - all, foot + all) {
            return;
        }
        // (The viewer's tree stands on a floor, not on land.)
        let viewer = terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed);
        let on = |x: f32, z: f32| if viewer { foot.y } else { terrain::height((x0 as f64 + x as f64) as i32, (z0 as f64 + z as f64) as i32) };
                let mut wood = tree.wood_on(s as f32, foot, on, turn, if id.is_some() || apart { trees::Wood::Roots } else { trees::Wood::All }, Some(far as f32));
        wood.iter_mut().for_each(|w| w.bark = terrain::framed(w.bark, frame));
        // (Its bark runs as it grew, for the shaders to turn by its frame. One that has none is laid from the world, and its
        // bark is turned here.)
        if frame == 0 && lies != glam::Quat::IDENTITY {
            wood.iter_mut().filter(|w| w.axis != 0).for_each(|w| w.axis = trees::axis_code(lies * trees::axis_of(w.axis)));
        }
        if since > 0 && !wood.is_empty() {
            let known = known(&wood, s as f32);
            self.fallen.push((since, wood, known));
        } else {
            self.sticks.extend(wood);
        }
        if whole && id.is_some() {
            self.trunks.extend(tree.wood_on(s as f32, foot, on, turn, trees::Wood::Trunk, Some(far as f32)));
        }
        let further = trees::Foliage::reach(s as f32);
        let leaves_reach = tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further));
        if apart {
            if !wooded {
                self.wood_apart.extend(tree.wood_on(s as f32, foot, on, turn, trees::Wood::Trunk, Some(far as f32)));
                if s as f32 >= trees::FOLIAGE_CELL && leaves_reach {
                    let leaf = tree.leaf;
                    self.leaves_apart.push((tree, foot, leaf));
                }
            }
            return;
        }
        if id.is_none() && leaves_reach {
            let inside = |p: Vec3| p.x >= 0.0 && p.x < far as f32 && p.z >= 0.0 && p.z < far as f32;
            if (s as f32) <= trees::FOLIAGE_CELL && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot, hi + foot)) {
                // (Those nowhere near left out first: of an oak's 100 000, all but a few.)
                let near = |p: Vec3| p.x > -1.0 && p.x < far as f32 + 1.0 && p.z > -1.0 && p.z < far as f32 + 1.0;
                let with_cards = leafy.map_or_else(|| tree.clone(), |leafy| leafy());
                self.cards.extend(with_cards.cards().iter().filter(|c| near(c.foot + foot) && inside(terrain::exact(c.foot) + foot)).filter_map(|c| c.in_ring(s as f32)).map(|c| trees::Card { foot: terrain::exact(c.foot) + foot, material: terrain::framed(c.material, frame), ..c }));
            }
            let leaf = terrain::framed(tree.leaf, frame);
            self.foliage.push((tree, foot, leaf));
        }
    }

    /// The lowest and highest the surface gets, of the land and of all that stands on it.
    pub(super) fn heights(&self, place: &ColumnSquare, ground: &[GroundPoint], boulders: &[Boulder]) -> (f32, f32) {
        let s = place.s;
        let wood_top = |w: &Stick| w.a.y.max(w.b.y) + w.ra + w.blend * 0.25;
        let mut low = ground.iter().map(|g| g.height - g.hollow()).fold(f32::MAX, f32::min);
        let mut top = ground.iter().map(|g| g.height).fold(f32::MIN, f32::max);
        if terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
            // (The viewer's scene has no land: only its shapes count, and a column without any has no chunk.)
            (low, top) = (boulders.iter().map(|b| b.centre.y - b.radii.y).fold(f32::MAX, f32::min), f32::MIN);
            low = self.sticks.iter().map(|w| w.a.y.min(w.b.y) - w.ra).fold(low, f32::min);
        }
        top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(top, f32::max);
        let wood = self.sticks.iter().chain(&self.trunks).chain(self.fallen.iter().flat_map(|lot| &lot.1)).chain(&self.wood_apart);
        top = wood.map(wood_top).fold(top, f32::max);
        top = self.leaves_apart.iter().filter_map(|(tree, foot, _)| tree.foliage.bounds().map(|(_, hi)| hi.y + foot.y + trees::Foliage::reach(s as f32))).fold(top, f32::max);
        top = self.grids.iter().map(|g| (g.hi.y * s) as f32).fold(top, f32::max);
        // (As far as the foliage goes in the cells the surface is made from, which may be a coarser ring's: `chunks`. In the
        // rings too fine for its masses, as far as the leaf cards: as far as the masses there too, the columns under a crown
        // were as tall as the tree, and for a hole in an oak in a thick wood 5083 chunks were made again, 4720 so.)
        if s as f32 >= trees::FOLIAGE_CELL {
            let further = trees::Foliage::reach(crate::gpu::mesh::meshed(place.l) as f32);
            for (lo, hi) in self.foliage.iter().filter_map(|(tree, foot, _)| tree.foliage.bounds().map(|(lo, hi)| (lo.y + foot.y - further, hi.y + foot.y + further))) {
                (low, top) = (low.min(lo), top.max(hi));
            }
        } else {
            (low, top) = self.cards.iter().fold((low, top), |(low, top), c| (low.min(c.foot.y), top.max(c.foot.y)));
        }
        (low, top)
    }
}
