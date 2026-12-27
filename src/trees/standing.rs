//! Where the land's trees stand, and which: the layers of plants, the
//! groves, and the trees grown so far, each kept once.

use super::*;
use glam::{DVec3, Vec3};
use std::sync::{Arc, Mutex};

/// The tree the viewer shows (viewer.rs), standing on its floor at the
/// world's origin.
static SHOWN: Mutex<Option<Arc<Skeleton>>> = Mutex::new(None);

/// Shows this tree in the viewer, or none.
pub fn show(tree: Option<(Species, u32, f32)>) {
    *SHOWN.lock().unwrap() = tree.map(|(species, seed, age)| Arc::new(grow(species, seed, age)));
}

/// The tree shown, if there is one.
pub fn shown() -> Option<Arc<Skeleton>> {
    SHOWN.lock().unwrap().clone()
}

/// Trees planted in the land, each with its foot (cm): a wood to try
/// loading on (`--forest`), in place of the land's own trees.
static PLANTED: Mutex<Option<Arc<Vec<(Arc<Skeleton>, DVec3)>>>> = Mutex::new(None);

/// Plants `count` trees round (`x`, `z`) (cm), one to a square `spacing`
/// cm wide, each somewhere in its square, of 23 trees grown once:
/// two of each species, and a bush in its three habits. None within 3 m
/// of the middle.
///
/// And round the wood, 15 m out of it, one tree of each species alone,
/// each at another age, from a third grown to full grown.
pub fn plant(count: usize, x: f64, z: f64, spacing: f32) {
    let grow_one = |species, seed, age| Arc::new(grow(species, seed, age));
    // (Seeds 3, 5 and, for the bush, 4: its three habits.)
    let grown: Vec<Arc<Skeleton>> = Species::ALL.iter().flat_map(|&species| [3, 5].map(|seed| grow_one(species, seed, 1.0))).chain([grow_one(Species::Bush, 4, 1.0)]).collect();
    let side = (count as f32).sqrt().ceil() as usize;
    let mut rng = Rng(0x5EED);
    let mut planted = Vec::new();
    // (A foot is at a 64th of a cm, in 64 bits: the same tree 1000 km out as here. See `land::Column`.
    // A little into the ground, for the slope: its trunk's foot is level, and a bush's stub is not buried. Its roots follow the ground, `wood_on`.)
    let stand = |tree: Arc<Skeleton>, aside: Vec3| {
        let at = DVec3::new(((x + aside.x as f64) * 64.0).round() / 64.0, 0.0, ((z + aside.z as f64) * 64.0).round() / 64.0);
        let sunk = sunk(tree.girth) as f64;
        (tree, at.with_y(crate::world::terrain::height(at.x as i32, at.z as i32) as f64 - sunk))
    };
    for i in 0..side * side {
        let aside = Vec3::new(((i % side) as f32 - side as f32 * 0.5 + 0.15 + 0.7 * rng.next()) * spacing, 0.0, ((i / side) as f32 - side as f32 * 0.5 + 0.15 + 0.7 * rng.next()) * spacing);
        let which = (rng.next() * grown.len() as f32) as usize;
        if planted.len() < count && aside.x.hypot(aside.z) > 300.0 {
            planted.push(stand(grown[which.min(grown.len() - 1)].clone(), aside));
        }
    }
    let round = side as f32 * spacing * 0.5 * std::f32::consts::SQRT_2 + 1500.0;
    for (k, species) in Species::ALL.into_iter().enumerate() {
        let (turn, age) = (k as f32 / Species::ALL.len() as f32 * std::f32::consts::TAU, 0.35 + 0.65 * (k * 3 % 7) as f32 / 6.0);
        planted.push(stand(grow_one(species, 11 + k as u32, age), Vec3::new(turn.cos(), 0.0, turn.sin()) * round));
    }
    *PLANTED.lock().unwrap() = Some(Arc::new(planted));
}

/// The trees grown so far, by species, seed and age: a tree that
/// stands in many places, or in many columns of the land, is grown
/// once. (The land's own are of few seeds and ages each, `tree_at`.)
static GROWN: Mutex<Option<std::collections::HashMap<(Species, u32, u32), Arc<Skeleton>>>> = Mutex::new(None);

/// The baked trees the land has made itself so far, while the program runs (`handed`).
static HANDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A baked tree has just been reached by a change by hand, and is the land's to make from now on (`Standing::own`).
pub fn handed() {
    HANDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// How many times that has been: land made before the last of them may hold a tree as it was.
pub fn handings() -> u64 {
    HANDED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The baked trees turned (`Standing::as_it_stands`), each made once for all who have it at a time, and let go with the last of them.
/// (They were kept for good, with their leaf cards: 423 MB for all of them each of three ways round. To turn one again takes 0.13 ms.)
static TURNED: Mutex<Option<std::collections::HashMap<(Species, u32, u32, u8), std::sync::Weak<Skeleton>>>> = Mutex::new(None);

fn grown(species: Species, seed: u32, age: f32) -> Arc<Skeleton> {
    let key = (species, seed, age.to_bits());
    if let Some(tree) = GROWN.lock().unwrap().get_or_insert_default().get(&key) {
        return tree.clone();
    }
    // (Grown with the lock let go: two threads may grow the same one, and the first to finish is kept.)
    let tree = Arc::new(grow(species, seed, age));
    GROWN.lock().unwrap().get_or_insert_default().entry(key).or_insert(tree).clone()
}

/// A tree planted by hand, kept in the world's store (store.rs): of
/// what species, which one of it (`grow`'s seed) and how old (0 to 1),
/// where its foot is (cm; it stands on the land there), and how far
/// round it the land's own trees keep out (cm).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Planted {
    pub species: Species,
    pub seed: u32,
    pub age: f32,
    pub x: f64,
    pub z: f64,
    pub clear: f32,
}

/// The tallest any tree gets (cm), and so the furthest one reaches from its foot: a ginkgo's.
pub const TALLEST: f32 = 2500.0;

/// One layer of the land's own trees: a grid with at most one plant to a cell.
pub(super) struct Layer {
    /// How wide its cells are (cm).
    cell: i32,
    salt: u32,
    /// The chance of a plant in a cell, from how thick the forest is there (0 to 1).
    chance: fn(f32) -> f32,
    /// The widest cells of the land (cm) that still hold it: its roots
    /// in the ground, and its wood and leaves for the rays.
    pub(super) shown_to: i32,
    /// The tallest a plant of it gets (cm): none reaches further than that from its foot.
    tallest: f32,
}

/// The land's own trees (Karst's layers, with species of our own).
///
/// The land holds the tall ones as far as the ring with cells of 2.56 m,
/// and the small ones as far as the cells the rays read the foliage
/// from near the camera (`NEAR_LEAVES`). (Bushes and junipers were held
/// to the ring of 8 cm, ferns to the ring of 4 cm, and none of their
/// leaves was in an octree: only their stems cast a shadow. Held to
/// 32 cm, a load of the start is 7.84 to 8.16 s for 7.75 to 8.12 with
/// the bushes alone, 8.16 to 8.36 s for 8.01 to 8.39 with the ferns as
/// well, three each, and its octrees 118.9 M numbers for 117.5 M. By a
/// bush at the forest's edge at 1920 x 1080, A B B A four times, a
/// light pass of 11.52 to 11.94 ms for 11.28 to 11.75, the mesh pass the
/// same. Where
/// plants are drawn goes by how tall they are, not by this
/// (`forest::gone_level`): a bush to the ring of 64 cm, a fern to the
/// ring of 16 cm. Past that a fern's leaves still shade the ground,
/// under thick forest, to the ring of 32 cm.)
/// That was the one of 5.12 m while a ring ended where the next one's
/// cells are two pixels wide, not 1.5, as far off: a
/// ring further than Karst's, past which the land was plain green
/// seen from a height. It was 0.9 to 1.0 s more of a load (5.0 to 5.5 s
/// without, 5.9 to 6.5 s with), 4 M triangles and 97 MB on the
/// graphics card. A ring further still, 8.5 to 9.2 s.
pub(super) const LAYERS: [Layer; 6] = [
    // Old trees, far apart, where the forest is thickest.
    Layer { cell: 2560, salt: 0xA1, chance: |d| (d - 0.55) * 0.9, shown_to: 256, tallest: 2100.0 },
    // The canopy, and lone trees out on the meadows.
    Layer { cell: 640, salt: 0xA2, chance: |d| d * 0.80 + 0.012, shown_to: 256, tallest: 2500.0 },
    // Young trees under and between them, and the maples.
    Layer { cell: 320, salt: 0xA3, chance: |d| d * 0.22, shown_to: 32, tallest: 1300.0 },
    // Bushes, thickest at the forest's edge; junipers on the heights.
    Layer { cell: 200, salt: 0xA4, chance: |d| 0.02 + 0.22 * (1.0 - (d - 0.35).abs() * 3.0).max(0.0), shown_to: NEAR_LEAVES, tallest: 260.0 },
    // Birch groves: close together, only inside a grove (`grove`).
    Layer { cell: 270, salt: 0xA5, chance: |_| 0.62, shown_to: 256, tallest: 1800.0 },
    // Ferns, under thick forest.
    Layer { cell: 120, salt: 0xA6, chance: |d| 0.45 * crate::world::terrain::smoothstep(0.45, 0.75, d), shown_to: NEAR_LEAVES, tallest: 85.0 },
];
const BUSHES: usize = 3;
const BIRCHES: usize = 4;
const FERNS: usize = 5;

/// How much (x, z) belongs to a grove of one species (0: not at all).
/// A birch, a cherry, a ginkgo, a maple do not stand alone among the
/// oaks: each comes in groves some tens of metres across, and each
/// species has its own places (`salt`).
fn grove(x: i32, z: i32, salt: u32) -> f32 {
    use crate::world::terrain as t;
    t::smoothstep(GROVE_EDGES.0, GROVE_EDGES.1, t::noise(x, z, GROVE_WIDE, t::SEED ^ salt) + 0.25 * t::noise(x, z, 900, t::SEED ^ salt ^ 0x100))
}

/// A grove's numbers: how wide its noise is (cm; a second, of 9 m, makes its edge uneven), and between which sums a place goes from out of it to in it.
pub const GROVE_WIDE: i32 = 4200;
pub const GROVE_EDGES: (f32, f32) = (0.24, 0.30);
/// Where the forest is this thick the birches' groves begin to give way, and where this thick there are none.
pub const BIRCH_EDGES: (f32, f32) = (0.55, 0.85);
/// How many of the oaks a grove of cherries or of ginkgos takes the place of.
pub const GROVE_SHARE: f32 = 0.9;

/// Birch groves are on open ground and at the edge of the woods.
fn birch_grove(x: i32, z: i32) -> f32 {
    let grove = grove(x, z, BIRCH_GROVES);
    // (Most of the land is in no grove: the forest is not asked there.)
    if grove == 0.0 { 0.0 } else { grove * (1.0 - crate::world::terrain::smoothstep(BIRCH_EDGES.0, BIRCH_EDGES.1, crate::world::terrain::forest(x, z))) }
}

/// Between which heights (cm) the trees go from none a fir to all firs (`species_at`). The shaders have it for the woods seen from afar.
pub const FIRS: (f32, f32) = (9500.0, 14000.0);
/// The pines: from how high above the water (cm) there are fewer, to where they are rare; and their share of the trees by the water, and where rare.
pub const PINES: (f32, f32, f32, f32) = (250.0, 650.0, 0.65, 0.03);
/// The groves of birches, of cherries and of ginkgos: their places (`grove`).
pub const BIRCH_GROVES: u32 = 0x7B1;
pub const CHERRIES: u32 = 0x7C1;
pub const GINKGOS: u32 = 0x7C2;
/// How far the heights the firs' and the pines' bands go by wander (cm), and the noise they wander by.
pub const BANDS_UNEVEN: f32 = 1500.0;
pub const UNEVEN_NOISE: (i32, u32) = (2600, crate::world::terrain::SEED ^ 0x7B2);
/// A tree stands this high above the water at least (cm), and on no slope steeper than this.
pub const SHORE: f32 = 190.0;
pub const STEEPEST: f32 = 0.55;

/// Which species grows at a place where the ground is `ground` high:
/// firs on the heights, pines near the shore, and lower down oak woods
/// with tall oaks among them, and groves of cherries and of ginkgos.
/// The bands run into each other: between about 95 m and 140 m a tree
/// is more and more likely to be a fir, and where a band ends is
/// itself uneven from place to place.
fn species_at(x: i32, z: i32, ground: f32, h: u32) -> Species {
    use crate::world::terrain as t;
    let part = |shift: u32| (h >> shift & 1023) as f32 / 1023.0;
    let uneven = t::noise(x, z, UNEVEN_NOISE.0, UNEVEN_NOISE.1) * BANDS_UNEVEN;
    if part(4) < t::smoothstep(FIRS.0, FIRS.1, ground + uneven) {
        return Species::Fir;
    }
    // Pines keep to a strip along the water, and are rare elsewhere.
    let shore = 1.0 - t::smoothstep(t::WATER + PINES.0, t::WATER + PINES.1, ground + uneven * 0.1);
    if part(14) < shore * PINES.2 + PINES.3 {
        return Species::Pine;
    }
    let among = (h >> 24) as f32 / 255.0;
    if among < GROVE_SHARE * grove(x, z, CHERRIES) {
        Species::Cherry
    } else if among < GROVE_SHARE * grove(x, z, GINKGOS) {
        Species::Ginkgo
    } else if among > 0.8 {
        Species::TallOak
    } else {
        Species::Oak
    }
}

/// The first ring too far for any of the land's own trees to be drawn:
/// from it on the shaders draw the woods on the grass (`far_wood` in
/// materials.wgsl), by the rule the trees stand by, whose numbers
/// they are sent. No ring, where the land's trees are not asked for.
pub fn woods_from() -> usize {
    if !of_the_land() {
        return crate::world::rings::RINGS;
    }
    (0..crate::world::rings::RINGS).find(|&l| LAYERS.iter().all(|layer| crate::world::rings::cell(l) > layer.shown_to)).unwrap_or(crate::world::rings::RINGS)
}

/// Whether the land has its own plants: not the viewer's scene, a generated world, nor the land with a trial wood planted on it.
pub fn of_the_land() -> bool {
    !crate::world::terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) && crate::world::atlas::there().is_none() && PLANTED.lock().unwrap().is_none()
}

/// Whether ring `l` draws all of the land's own plants that ring
/// `finer` draws: the cells of the one can then be the surface of the
/// other as they are (`mesh::wooded`).
pub fn drawn_alike(finer: usize, l: usize) -> bool {
    !of_the_land() || LAYERS.iter().all(|layer| crate::world::rings::cell(finer) > layer.shown_to || crate::world::rings::cell(l) <= layer.shown_to)
}

/// The cells (cm) whose plants the land of ring `l` is written with
/// (`standing`): its own, or if it is `wooded`, written for the
/// surface of the ring `mesh::COARSER` rings finer, that ring's.
pub fn held_as(l: usize, wooded: bool) -> i32 {
    crate::world::rings::cell(if wooded { l.saturating_sub(crate::gpu::mesh::COARSER) } else { l })
}

/// For the woods drawn on the grass: the chance of a tree in a cell of
/// the canopy's, where there is no forest and where it is thickest,
/// and in a cell of the birches' in a grove.
pub fn chances() -> ((f32, f32), f32) {
    (((LAYERS[1].chance)(0.0), (LAYERS[1].chance)(1.0)), (LAYERS[BIRCHES].chance)(0.0))
}

/// And how many cells of its layer's a crown covers, a canopy tree's
/// and a birch's: the ground of a wood where each cell has a tree with
/// the chance `p` is covered by 1 - exp(-p times this). (The first set
/// against the same view with the trees drawn there, from 1500 m up
/// at 9 h and at 13 h: the woods between 4 and 6 km are within 3 % of
/// the trees' colour on average, and beyond within 1 %. The birches'
/// was not set against a picture.)
pub const FAR_CROWNS: (f32, f32) = (3.5, 4.0);

/// The ground's height where a tree can stand: out of the water and
/// its shore, under the treeline, and not on a steep slope.
fn ground_for_tree(x: i32, z: i32) -> Option<f32> {
    use crate::world::terrain as t;
    let ground = t::height(x, z);
    if !(t::WATER + SHORE..t::treeline(x, z)).contains(&ground) {
        return None;
    }
    let slope = (t::height(x + 80, z) - t::height(x - 80, z)).abs().max((t::height(x, z + 80) - t::height(x, z - 80)).abs()) / 160.0;
    (slope <= STEEPEST).then_some(ground)
}

/// The plant of cell (gx, gz) of a layer, if one grows there: its
/// species, seed and age, and where it stands (cm) on ground how high.
///
/// Nothing of it is kept anywhere: it follows from the cell's number,
/// the same every time it is asked. And the trees of a species are of
/// three seeds and, in a layer, three ages (fewer steps of age than
/// 16 in all, with those the treeline stunts): a forest is grown from
/// a few tens of trees, each standing in many places.
fn tree_at(li: usize, gx: i32, gz: i32) -> Option<PlantAt> {
    use crate::world::terrain as t;
    let layer = &LAYERS[li];
    let g = layer.cell;
    let h = t::hash3(gx, 91, gz, t::SEED ^ 0x7EE ^ layer.salt);
    let h2 = t::hash3(gx, 92, gz, t::SEED ^ 0x7EF ^ layer.salt);
    let (x, z) = (gx * g + (h % (g as u32 * 3 / 4)) as i32, gz * g + ((h >> 10) % (g as u32 * 3 / 4)) as i32);
    let roll = (h2 & 1023) as f32 / 1023.0;
    // A birch grove is all birch, with its bushes and ferns: the other trees keep out.
    // (First the most the chance can be, whatever the groves are: most cells are passed over on that, the groves not asked.)
    let most = if li == BIRCHES { (layer.chance)(0.0) } else { (layer.chance)(t::forest(x, z)) };
    if roll >= most {
        return None;
    }
    let chance = match li {
        BIRCHES => most * birch_grove(x, z),
        BUSHES | FERNS => most,
        _ => most * (1.0 - birch_grove(x, z)),
    };
    if roll >= chance {
        return None;
    }
    // (The rest takes the ground's height at nine places, and every
    // column that the plant may reach asks for it: what was found is
    // kept. 7.0 s of the threads' work in a load without that, for
    // 480 000 answers in 5 100 columns; 3.0 s with it.)
    let key = (li as u8, gx, gz);
    if let Some(found) = FOUND.read().unwrap().as_ref().and_then(|found| found.get(&key)) {
        return *found;
    }
    let found = (|| {
        let ground = ground_for_tree(x, z)?;
        // Toward the treeline the forest thins out and the trees are
        // stunted. Crests and summits that stand well above the land
        // round them stay bare too.
        let line = t::treeline(x, z);
        let thin = t::smoothstep(line - 4500.0, line, ground);
        let around = (t::height(x + 5000, z) + t::height(x - 5000, z) + t::height(x, z + 5000) + t::height(x, z - 5000)) * 0.25;
        let exposed = t::smoothstep(500.0, 1700.0, ground - around);
        // (And not where a shape of the world's stands on its place. That is asked of the disk: once, like the rest.)
        (roll < chance * (1.0 - thin) * (1.0 - exposed) && !crate::world::shapes::holds(glam::IVec3::new(x, ground as i32 + 5, z))).then_some((ground, line))
    })();
    let found = found.map(|(ground, line)| plant_of(li, x, z, ground, line, h, h2));
    let mut all = FOUND.write().unwrap();
    let all = all.get_or_insert_default();
    // (Not without end, as the camera travels: begun again at half a million.)
    if all.len() >= 1 << 19 {
        all.clear();
    }
    all.insert(key, found);
    found
}

/// The cells `tree_at` has gone to the ground for, and what it found there.
static FOUND: std::sync::RwLock<Option<std::collections::HashMap<(u8, i32, i32), Option<PlantAt>>>> = std::sync::RwLock::new(None);

/// A plant of the land's own: its species, seed and age, and where it stands (x, z, cm) on ground how high.
/// And by how many quarters of a turn it is turned (`turned`): none, but for a baked tree.
type PlantAt = (Species, u32, f32, i32, i32, f32, u8);

/// What grows in a cell of layer `li` at (x, z), where the ground is `ground` high and the treeline at `line`.
fn plant_of(li: usize, x: i32, z: i32, ground: f32, line: f32, h: u32, h2: u32) -> PlantAt {
    use crate::world::terrain as t;
    // (Three sizes.)
    let size = (h2 >> 10) % 3;
    let between = |young: f32, old: f32| young + (old - young) * size as f32 * 0.5;
    let (species, age) = match li {
        0 => (if ground > 10500.0 { Species::Fir } else { Species::Oak }, between(0.9, 1.0)),
        1 => (species_at(x, z, ground, h2), between(0.62, 1.0)),
        2 if (h2 >> 24) as f32 / 255.0 < grove(x, z, 0x7C3) => (Species::Maple, between(0.6, 1.0)),
        2 => (species_at(x, z, ground, h2), between(0.22, 0.48)),
        BUSHES => (if ground + t::noise(x, z, 2600, t::SEED ^ 0x7B2) * 1500.0 > 11500.0 { Species::Juniper } else { Species::Bush }, between(0.6, 1.0)),
        BIRCHES => (Species::Birch, between(0.6, 1.0)),
        _ => (Species::Fern, between(0.6, 1.0)),
    };
    let age = age * (1.0 - 0.45 * t::smoothstep(line - 3500.0, line, ground));
    if baked() {
        // (One of the trees that were baked: bake.rs.)
        return (species, 1 + (h >> 20) % VARIANTS, STAGES[stage(age)], x, z, ground, (h2 >> 13 & 3) as u8);
    }
    (species, 1 + (h >> 20) % 3, (age * 16.0).round() / 16.0, x, z, ground, 0)
}

/// Whether the land's trees are drawn from what was baked of them
/// (bake.rs, forest.rs), and the land itself holds their roots and no
/// more: in the game, from before any land is made (`bake::open`). Not
/// in the viewer, nor of a wood planted to try things on (`plant`),
/// whose trees are the land's.
pub static BAKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn baked() -> bool {
    BAKED.load(std::sync::atomic::Ordering::Relaxed) && of_the_land()
}

/// How many trees of each species are baked at each age, and the ages
/// (of full grown): a tree of the land's is the nearest of them.
pub const VARIANTS: u32 = 5;
pub const STAGES: [f32; 4] = [0.3, 0.55, 0.8, 1.0];
/// What each of them is called, on the title screen.
pub const STAGE_NAMES: [&str; STAGES.len()] = ["YOUNG", "HALF GROWN", "GROWN", "OLD"];

/// Which of `STAGES` is nearest to `age`.
pub fn stage(age: f32) -> usize {
    (0..STAGES.len()).min_by(|&a, &b| (STAGES[a] - age).abs().total_cmp(&(STAGES[b] - age).abs())).unwrap()
}

/// `p` turned `turn` quarters of a turn about the upright through the
/// origin: a baked tree stands any of four ways (the same in
/// mesh.wgsl). Quarters, and no less: a point of a ring's lattice
/// turned so is a point of it again, and what is baked of a tree in
/// a ring's cells goes into the land's as it is (`Column::grids`).
pub fn turned(p: Vec3, turn: u8) -> Vec3 {
    let (sin, cos) = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][turn as usize % 4];
    Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos)
}

/// Which of a tree's wood: see `Skeleton::wood_on`.
#[derive(Clone, Copy, PartialEq)]
pub enum Wood {
    All,
    Roots,
    Trunk,
}

/// A baked tree where it stands: which tree (its species, its seed
/// and which of `STAGES`), its foot (cm; `y` the ground there), and how
/// it is turned.
#[derive(Clone, Copy)]
pub struct Standing {
    pub species: Species,
    pub seed: u32,
    pub stage: usize,
    pub x: f64,
    pub y: f32,
    pub z: f64,
    pub turn: u8,
    /// A change by hand reaches it (`Skeleton::reached`): the land
    /// makes all of it, as it does where no tree is baked, and it is
    /// not drawn from what was baked of it. A hole or a block is in
    /// the land's octrees, and what is baked of a tree is whole.
    pub own: bool,
}

impl Standing {
    pub fn grown(&self) -> Arc<Skeleton> {
        grown(self.species, self.seed, STAGES[self.stage])
    }

    /// The tree turned as it stands.
    pub fn as_it_stands(&self) -> Arc<Skeleton> {
        let (tree, key) = (self.grown(), (self.species, self.seed, STAGES[self.stage].to_bits(), self.turn % 4));
        if key.3 == 0 {
            return tree;
        }
        let had = || TURNED.lock().unwrap().get_or_insert_default().get(&key).and_then(std::sync::Weak::upgrade);
        had().unwrap_or_else(|| {
            let turned = Arc::new(tree.turned(key.3));
            // (Another thread may have turned it meanwhile: the first one's is kept.)
            let mut all = TURNED.lock().unwrap();
            let kept = all.get_or_insert_default().entry(key).or_default();
            kept.upgrade().unwrap_or_else(|| {
                *kept = Arc::downgrade(&turned);
                turned
            })
        })
    }

    /// Whether the change `edit` reaches it (`Skeleton::reached`).
    ///
    /// The one test of it, for the program, which stops drawing a tree
    /// when a change reaches it (`Game::click`), and for the land,
    /// which makes it from then on. The land used to leave out the
    /// changes wholly under the foot, which can reach the trunk all the
    /// same, rounded under it: an oak dug there had no trunk, and only
    /// its roots, until the next start.
    pub fn reached(&self, edit: &crate::world::edits::Edit) -> bool {
        let (lo, hi) = self.bounds();
        edit.reaches(lo, hi) && self.grown().reached(self.foot(), self.turn, edit)
    }

    /// The box it is in (cm): no part of the tree is further from its foot than its spread, and its height up.
    fn bounds(&self) -> (glam::IVec3, glam::IVec3) {
        let (tree, foot) = (self.grown(), self.foot());
        let (spread, up) = (DVec3::splat(tree.spread as f64), DVec3::Y * tree.height as f64);
        ((foot - spread).floor().as_ivec3(), (foot + spread + up).ceil().as_ivec3())
    }

    /// Its foot (cm): sunk a little into the ground it stands on, as it is drawn.
    pub fn foot(&self) -> glam::DVec3 {
        glam::DVec3::new(self.x, (self.y - sunk(self.grown().girth)) as f64, self.z)
    }
}

/// How tall the plants of `layer` grow at the most (cm); one planted by hand, as any tree. None: there is no such layer.
pub fn layer_tallest(layer: u8) -> Option<f32> {
    if layer == 255 { Some(TALLEST) } else { LAYERS.get(layer as usize).map(|layer| layer.tallest) }
}

/// The widest cells (cm) that show a plant of `layer`.
pub fn layer_shown_to(layer: u8) -> i32 {
    LAYERS.get(layer as usize).map_or(LAYERS[0].shown_to, |layer| layer.shown_to)
}

/// The widest cells (cm) that show any tree.
pub fn shown_to_widest() -> i32 {
    LAYERS.iter().map(|layer| layer.shown_to).max().unwrap()
}

/// The baked trees of the box from (x0, z0) to (x1, z1) (cm), of
/// the layers `wanted` (their places in `LAYERS`; 255: planted by hand): those whose feet are in it
/// or, with `reach`, any that can reach into it in land with cells
/// `s` cm wide. As `standing` finds them, each the baked tree nearest
/// to what would stand there.
pub fn baked_plants(wanted: &dyn Fn(u8) -> bool, s: i32, reach: bool, (x0, z0): (i32, i32), (x1, z1): (i32, i32)) -> Vec<Standing> {
    let left = |x: f64, z: f64, ground: f32| crate::world::edits::left_standing(x.floor() as i32, ground as i32, z.floor() as i32);
    let within = |x: f64, z: f64| reach || (x >= x0 as f64 && x < x1 as f64 && z >= z0 as f64 && z < z1 as f64);
    let out = if reach { TALLEST as f64 + 4.0 * s as f64 } else { 0.0 };
    let by_hand = crate::store::planted((x0 as f64 - out, z0 as f64 - out), (x1 as f64 + out, z1 as f64 + out));
    let by_hand = by_hand.into_iter().filter(|_| wanted(255)).map(|p| (p, crate::world::terrain::height(p.x as i32, p.z as i32))).filter(|(p, ground)| within(p.x, p.z) && left(p.x, p.z, *ground));
    // (Of one planted by hand its seed says which tree it is, and after the last of them, the same ones turned a quarter more.)
    let mut all: Vec<Standing> = by_hand.map(|(p, ground)| Standing { species: p.species, seed: 1 + p.seed.wrapping_sub(1) % VARIANTS, stage: stage(p.age), x: p.x, y: ground, z: p.z, turn: (p.seed.wrapping_sub(1) / VARIANTS % 4) as u8, own: false }).collect();
    for (li, layer) in LAYERS.iter().enumerate().filter(|(li, _)| wanted(*li as u8)) {
        let (g, out) = (layer.cell, if reach { layer.tallest.ceil() as i32 + 4 * s } else { 0 });
        for gz in (z0 - out - g).div_euclid(g)..=(z1 + out).div_euclid(g) {
            for gx in (x0 - out - g).div_euclid(g)..=(x1 + out).div_euclid(g) {
                let found = tree_at(li, gx, gz).filter(|plant| within(plant.3 as f64, plant.4 as f64) && crate::store::clear_of_planted(plant.3 as f64, plant.4 as f64) && left(plant.3 as f64, plant.4 as f64, plant.5));
                if let Some((species, seed, age, x, z, ground, turn)) = found {
                    all.push(Standing { species, seed, stage: stage(age), x: x as f64, y: ground, z: z as f64, turn, own: false });
                }
            }
        }
    }
    // Those a change by hand reaches. (None, nearly everywhere: the changes anywhere near are asked for once. Not at all where the
    // cells are too wide for any tree: such a column is up to 10 km wide, and would have every small change there read from the store.)
    if all.is_empty() {
        return all;
    }
    let far = glam::IVec3::new(TALLEST as i32, 0, TALLEST as i32);
    let any = !crate::world::edits::reaching(glam::IVec3::new(x0, i32::MIN / 2, z0) - far - out as i32, glam::IVec3::new(x1, i32::MAX / 2, z1) + far + out as i32, 1).is_empty();
    // (Then for each plant those near it. Each plant was tried with every change of the whole box: with a million
    // changes in the 9 km round the start the world had not loaded after 500 s, for 8 s.)
    for plant in all.iter_mut().filter(|_| any) {
        let (lo, hi) = plant.bounds();
        plant.own = crate::world::edits::reaching(lo, hi, 1).iter().any(|edit| plant.reached(edit));
    }
    all
}

#[cfg(test)]
thread_local! {
    /// A test that is about the ground asks for the land without its own trees: on its own thread.
    pub static BARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Every tree that can reach the box from (x0, z0) to (x1, z1) (cm)
/// in land with cells `s` cm wide, each with its foot: the viewer's on
/// its floor; or the trial wood, if one was planted; or the land's own
/// (`tree_at`), the small ones left out where the cells are wide. And
/// with either, those planted by hand in the world (`Planted`). Not
/// one whose foot is in a hole or under something built
/// (`edits::left_standing`), nor one of the land's own where a shape of
/// the world's stands. `shown_as`: the land's own as cells that
/// wide show them, which is `s` but for `land::Column::new_as`
/// (`held_as`).
pub fn standing(s: i32, shown_as: i32, (x0, z0): (i32, i32), (x1, z1): (i32, i32)) -> Vec<(Arc<Skeleton>, DVec3)> {
    if crate::world::terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
        return shown().into_iter().map(|tree| (tree, DVec3::new(0.0, crate::world::terrain::FLOOR as f64, 0.0))).collect();
    }
    // (A little into the ground, for the slope: its trunk's foot is level, and a bush's stub is not buried. Its roots follow the ground, `wood_on`.)
    let stand = |tree: Arc<Skeleton>, x: f64, z: f64, ground: f32| {
        let sunk = sunk(tree.girth);
        (tree, DVec3::new(x, (ground - sunk) as f64, z))
    };
    // (None whose foot was dug away or built over before the program started: `edits::left_standing`.)
    let left = |x: f64, z: f64, ground: f32| crate::world::edits::left_standing(x.floor() as i32, ground as i32, z.floor() as i32);
    let out = TALLEST as f64 + 4.0 * s as f64;
    let by_hand = crate::store::planted((x0 as f64 - out, z0 as f64 - out), (x1 as f64 + out, z1 as f64 + out));
    let by_hand = by_hand.into_iter().map(|p| (p, crate::world::terrain::height(p.x as i32, p.z as i32))).filter(|(p, ground)| left(p.x, p.z, *ground));
    let mut all: Vec<_> = by_hand.map(|(p, ground)| stand(grown(p.species, p.seed, p.age), p.x, p.z, ground)).collect();
    if let Some(planted) = PLANTED.lock().unwrap().as_ref() {
        all.extend(planted.iter().cloned());
        return all;
    }
    #[cfg(test)]
    if BARE.get() {
        return all;
    }
    for (li, layer) in LAYERS.iter().enumerate().filter(|(_, layer)| shown_as <= layer.shown_to) {
        let (g, out) = (layer.cell, layer.tallest.ceil() as i32 + 4 * s);
        // (A plant is up to three quarters of a cell from its cell's corner.)
        for gz in (z0 - out - g).div_euclid(g)..=(z1 + out).div_euclid(g) {
            for gx in (x0 - out - g).div_euclid(g)..=(x1 + out).div_euclid(g) {
                // (Not within what a tree planted by hand keeps clear.)
                let found = tree_at(li, gx, gz).filter(|plant| crate::store::clear_of_planted(plant.3 as f64, plant.4 as f64) && left(plant.3 as f64, plant.4 as f64, plant.5));
                if let Some((species, seed, age, x, z, ground, _)) = found {
                    all.push(stand(grown(species, seed, age), x as f64, z as f64, ground));
                }
            }
        }
    }
    all
}
