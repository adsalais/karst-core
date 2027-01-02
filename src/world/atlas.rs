//! The land of a generated world (world-builder), read from its store on
//! the disk: how high the ground stands and where water covers it, at any
//! place and for any width of cells.
//!
//! The store holds tiles of 64 by 64 cells, a level to each width of
//! cell, and a cell is the mean of the four under it. Between its cells
//! the ground is a smooth surface (a quadratic B-spline): it has no edge
//! along them, and at the corner of four cells it is their mean. A ring
//! with cells narrower than the finest tiles' reads that same surface.
//!
//! In the world the sun is in the south toward +z and sets in the west
//! toward +x: east is -x and north is -z. The middle of the map is at the
//! origin. Its sea stands as high as the lakes of the land that is worked
//! out (`terrain::WATER`): the weather counts its heights from there.
//!
//! Where the ground is bare rock is in the store too (`Layer::Bare`), as
//! the share of each cell: worked out here from slopes, a mountain had
//! the less rock the further it was, as wider cells have gentler slopes.
//!
//! Worlds of the first format have low mountains and nothing about bare
//! rock: they are drawn higher than they are (`tall`).
//!
//! The store keeps the tiles it read last at hand, unpacked (`Store::area`): nothing more is kept here.

use crate::world::coast;
use crate::world::crags;
use crate::world::detail;
use crate::world::rivers;
use crate::world::pools;
use crate::world::rocks::{self, Climate};
use crate::world::strata;
use crate::world::terrain::{GRASS, ROCK, SAND, SNOW, WATER, WATER_TOP};
use crate::world::water::Piece;
use glam::DVec3;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;
use world_store::about::About;
use world_store::streams::{self, BANK, Cell, FALLS, Fall};
use world_store::tiles::{ALL_BARE, ATLAS, DRY, Layer, STEP, SIDE, Store, TOP};

pub struct Atlas {
    store: Store,
    pub about: About,
    /// How far the map goes from its middle, to the east and the north (cm).
    half: [i64; 2],
    /// The biome of the land in each cell of 328 m, from the south-west.
    lands: OnceLock<Vec<u8>>,
    /// What rocks know of each biome: its climate, and its habit (`detail::habit`).
    lived: OnceLock<Vec<(Climate, detail::Way)>>,
    rivers: rivers::Read,
    pools: pools::Read,
    coast: coast::Read,
    crags: crags::Read,
}

/// The world, if it is a generated one.
static ATLAS_THERE: OnceLock<Atlas> = OnceLock::new();

/// How long the threads have been at making land, and of that how long at reading tiles (ns).
static MAKING: AtomicU64 = AtomicU64::new(0);
static READING: AtomicU64 = AtomicU64::new(0);

/// Whether the land has its small relief (detail.rs): `--flat` leaves it out, to compare.
pub static SMALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether the rivers are there: `--dry` leaves them out, to compare.
pub static RIVERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The ground at a place, that of a lake or of the sea if there is one: how high it is (cm), and how high the water over it stands, if any does.
#[derive(Clone, Copy)]
pub struct Surface {
    pub height: f32,
    pub water: Option<f32>,
    /// What a river has made of it: rock laid bare, sand and gravel left there (`ROCK`, `SAND`), or 0: nothing.
    pub of: u8,
    /// Its beds, where it is a wall of rock that they are to be seen in.
    pub beds: Option<Beds>,
}

/// How far from its crater the rock of a young volcano may go (m).
const YOUNG: f64 = 15_000.0;
/// Beds that a wall shows, for the soft ones to be hollowed out (`strata::hollowed`).
#[derive(Clone, Copy)]
pub struct Beds {
    pub pile: strata::Column,
    /// What is to be added to a height in the world to find it in that pile (cm).
    pub lie: f32,
    /// How far under the ground's height the hollows reach (cm). (By the slope of the whole wall: by that of each column they were full of flutes a cell wide.)
    pub deep: f32,
}

/// How far in, at the most (cm), and from which cells on none are seen (cm).
const HOLLOW: f32 = 230.0;
const HOLLOWS_TO: f32 = 140.0;

/// How much of what the drawing takes off a crest of bare rock is given back to it.
const CRESTS: f32 = 0.45;

/// How far uphill a face is looked for that stones fell from (m), and how much of them roll as far.
const UPHILL: [(f32, f32); 3] = [(18.0, 1.0), (45.0, 0.85), (85.0, 0.5)];

/// What there is to know of the ground at one place (`Atlas::spots`).
pub struct Spot {
    /// How near it is to a river that runs over rocks, 0 to 1.
    pub rapid: f32,
    /// How high it is where it is lowest round there (cm), with all of its small relief.
    pub height: f32,
    /// How much it rises there for each metre, by the tiles or with its small relief: the steeper.
    pub slope: f32,
    pub bare: f32,
    /// How much a steep face of bare rock stands over it, that stones fall from: 0 to 1.
    pub foot: f32,
    /// Number of its rock.
    pub rock: i32,
    /// A noise some tens of metres wide (`detail::patch`).
    pub patch: f32,
    /// How many stones the biome leaves lying about, against others.
    pub stony: f32,
    /// By water or ice.
    pub covered: bool,
}

/// What the ground of a biome shows where it is level. (Its colour is that of the store's sheet.)
fn shows(biome: &str) -> u8 {
    match biome {
        _ if is_water(biome) => WATER_TOP,
        "ice" | "glacier" => SNOW,
        "alpine" | "lava field" | "badlands" => ROCK,
        "hot desert" | "cold desert" | "semi-desert" | "fog desert" | "sand sea" | "lagoon dunes" | "sand beach" | "salt flat" => SAND,
        _ => GRASS,
    }
}

/// Is it a biome of open water?
fn is_water(biome: &str) -> bool {
    matches!(biome, "ocean" | "lake" | "sea ice" | "coral reef" | "salt lake" | "kelp forest" | "pink lake" | "meltwater lake")
}

/// Opens the world in `folder`, for as long as the program runs.
pub fn open(folder: &Path) -> Result<&'static Atlas, String> {
    let said = |what: String| format!("{}: {what}", folder.display());
    // (A store is made where there is none: not here.)
    if !folder.join("version").exists() {
        return Err(said("there is no generated world here (world-builder's `bake` makes one)".into()));
    }
    let store = Store::open(folder).map_err(|e| said(e.to_string()))?;
    let about = store.about().map_err(said)?;
    let half = about.size.map(|cells| (cells as i64) << (ATLAS - 1));
    Ok(ATLAS_THERE.get_or_init(|| Atlas { store, about, half, lands: OnceLock::new(), lived: OnceLock::new(), rivers: rivers::Read::default(), pools: pools::Read::default(), coast: coast::Read::default(), crags: crags::Read::default() }))
}

pub fn there() -> Option<&'static Atlas> {
    ATLAS_THERE.get()
}

/// Counts the time `work` takes as time spent making land.
pub fn timed<T>(work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let made = work();
    MAKING.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    made
}

/// How long the threads have been at making land, all together, and of that how long at reading tiles (ms).
pub fn spent() -> [f64; 2] {
    [&MAKING, &READING].map(|ns| ns.load(Relaxed) as f64 / 1e6)
}

/// How much steeper the highest land is made: this much more than it is, when it is far above `HILLS`.
const STEEPER: f32 = 0.73;
/// Where land begins to be mountains (m): there it gains half as much as the highest.
const HILLS: f32 = 1500.0;

/// How high land `z` metres above the sea stands in the game: the higher it
/// is, the more it gains, and the sea and the shore stay where they are. A
/// peak of 3300 m comes to 5000 and a plain at 100 m to 105. (It goes by the
/// height alone and never turns back: lakes stay level, rivers still go down.)
fn tall(z: f32) -> f32 {
    let up = z.max(0.0);
    z + STEEPER * up * up / (up + HILLS)
}

/// How much each of three cells in a row counts for a place `f` of a cell into the middle one.
fn weights(f: f32) -> [f32; 3] {
    [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f]
}

/// A layer at a place that lies in these cells, evened out as the ground is.
fn sum_of(of: &Cells, (i, f): (i64, f32), (j, g): (i64, f32)) -> f32 {
    let (across, down) = (weights(f), weights(g));
    (0..9).map(|n| across[n % 3] * down[n / 3] * of.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum()
}

/// How far from a glacier ice floats (cells of 328 m).
const AFLOAT: i64 = 4;

/// The ice of some places: how it looks there.
struct Frozen {
    ice: Cells,
    /// How much of a glacier's tongue it is on the widest cells: from which on, how many to a row.
    tongues: Vec<f32>,
    first: [i64; 2],
    wide: usize,
    /// The ice on cells of 328 m, some way round too: what has broken off floats before it.
    round: Cells,
    level: u32,
    /// How stirred the ice is on those cells, 0 to 1: it slides along whole in the middle of a glacier, and is torn along its sides and towards the water it ends in.
    stirred: Vec<f32>,
}

impl Frozen {
    /// `first`, `size`: the cells of `level` that the places lie in. None: there is no ice.
    fn new(atlas: &Atlas, level: u32, first: [i64; 2], size: [usize; 2]) -> Option<Frozen> {
        let by = ATLAS.saturating_sub(level);
        let from = first.map(|v| (v >> by) - AFLOAT - 1);
        let round = atlas.cells(Layer::Ice, level.max(ATLAS), from, [0, 1].map(|a| (((first[a] + size[a] as i64) >> by) + AFLOAT + 2 - from[a]) as usize));
        if round.values.iter().all(|&depth| depth <= 0) {
            return None;
        }
        let high = round.values.len() / round.wide;
        let water = atlas.cells(Layer::Water, level.max(ATLAS), from, [round.wide, high]);
        let stirred = (0..round.values.len()).map(|c| {
            let (i, j) = ((c % round.wide) as i64, (c / round.wide) as i64);
            if round.values[c] <= 0 {
                return 1.0;
            }
            let mut most = 0.0f32;
            for (a, b) in (-AFLOAT..=AFLOAT).flat_map(|b| (-AFLOAT..=AFLOAT).map(move |a| (a, b))) {
                let (k, m) = (i + a, j + b);
                if !(0..round.wide as i64).contains(&k) || !(0..high as i64).contains(&m) {
                    continue;
                }
                let n = k as usize + m as usize * round.wide;
                if round.values[n] <= 0 {
                    let far = ((a * a + b * b) as f32).sqrt();
                    let reach = if water.values[n] != DRY { 4.5 } else { 2.6 };
                    most = most.max(1.0 - (far - 1.0) / (reach - 1.0));
                }
            }
            most
        }).collect();
        let ice = atlas.cells(Layer::Ice, level, first, size);
        let of = |wide: u32, out: i64| {
            let by = wide - level;
            let from = first.map(|v| (v >> by) - out);
            (from, [0, 1].map(|a| (((first[a] + size[a] as i64) >> by) + out + 1 - from[a]) as usize))
        };
        // A tongue is ice that lies low among land without any. (High up, and in the middle of an ice cap, snow never melts away from it.)
        const ROUND: i64 = 3;
        let (from, long) = of(TOP, 1);
        let [ground, wide_ice] = [Layer::Height, Layer::Ice].map(|layer| atlas.cells(layer, TOP, from.map(|v| v - ROUND), long.map(|v| v + 2 * ROUND as usize)));
        let tongues = (0..long[0] * long[1]).map(|k| {
            let (i, j) = (from[0] + (k % long[0]) as i64, from[1] + (k / long[0]) as i64);
            let (mut open, mut low) = (0, i32::MAX);
            for (a, b) in (j - ROUND..=j + ROUND).flat_map(|b| (i - ROUND..=i + ROUND).map(move |a| (a, b))) {
                open += (wide_ice.at(a, b) as f32 * STEP < 12.0) as i32;
                low = low.min(ground.at(a, b).max(0));
            }
            let over = (ground.at(i, j) + wide_ice.at(i, j) - low) as f32 * STEP;
            detail::ramp((open as f32 / 49.0 - 0.08) / 0.25) * (1.0 - detail::ramp((over - 450.0) / 800.0))
        }).collect();
        Some(Frozen { ice, tongues, first: from, wide: long[0], round, level, stirred })
    }

    /// Where it ends in water it breaks off: a sheer front, that the cells of 41 m would make a slope. `ground`: the surface they give. And how near that is, 0 to 1.
    #[allow(clippy::too_many_arguments)]
    fn fronts(&self, seed: u64, (land, water): (&Cells, &Cells), (i, f): (i64, f32), (j, g): (i64, f32), ground: f32, step: f32, place: [f64; 2]) -> (f32, f32) {
        let (across, down) = (weights(f), weights(g));
        let (mut iced, mut solid, mut top, mut bed) = (0.0, 0.0, 0.0, 0.0);
        for n in 0..9 {
            let (a, b) = (i - 1 + n as i64 % 3, j - 1 + n as i64 / 3);
            let w = across[n % 3] * down[n / 3];
            let (ice, high) = (self.ice.at(a, b).max(0), land.at(a, b));
            if ice > 0 {
                iced += w;
            }
            if ice > 0 || water.at(a, b) == DRY || high > water.at(a, b) {
                (solid, top) = (solid + w, top + w * (high + ice) as f32);
            } else {
                bed += w * high as f32;
            }
        }
        if iced <= 0.0 || solid >= 0.999 || solid <= 0.0 {
            return (ground, 0.0);
        }
        // Fins stand out of it, and clefts cut into it. (Not those of its surface: a front that went round each tip of that had a level crest. A cell of 41 m is about one of `solid`.)
        let shown = |wide: f32| (1.0 - (4.0 * step / wide).powi(2)).max(0.0);
        let bent = 0.45 * shown(60.0) * detail::smooth(seed ^ 0x61B4, place, 60.0)
            + detail::BLADES.iter().enumerate().zip([0.70, 0.45, 0.26, 0.10]).map(|((k, &wide), much)| much * (0.52 - detail::blades(seed ^ 0x61B5 ^ (k as u64) << 44, place, wide, step, 0.0) / (0.42 * wide as f32))).sum::<f32>();
        // (And its columns: a cell of 41 m is about one of `solid`.)
        let bent = bent - detail::flutes(seed ^ 0x61B9, place, step) / 41.0;
        let into = solid + bent - 0.5;
        let soft = (step / 41.0).max(0.03);
        // Its bed up to the water, then what has crumbled off it, a sheer face, and a rim that is a little lower than what is behind.
        let (bed, top) = (bed / (1.0 - solid), top / solid);
        let level = (0..9).map(|n| water.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3)).filter(|&w| w != DRY).max().map_or(bed, |w| w as f32).clamp(bed, top.max(bed));
        let lumps = 1.0 + 0.9 * shown(19.0) * detail::smooth(seed ^ 0x61B6, place, 19.0) + 0.8 * shown(7.0) * detail::smooth(seed ^ 0x61B7, place, 7.0);
        let stands = 0.24 * lumps * detail::ramp((into + 0.26) / 0.30) * (1.0 - detail::ramp(into / soft + 0.5)) + 0.88 * detail::ramp(into / soft + 0.5) + 0.12 * detail::ramp(into / 0.16);
        // Slabs have come away from it and stand before it, or broke off at half its height: each its own, and in places none.
        let slab = |k: u64, far: f32| {
            let much = shown(24.0) * detail::ramp(0.35 + 2.2 * detail::smooth(seed ^ 0x61BA ^ k << 40, place, 75.0));
            let high = (0.50 + 1.1 * detail::smooth(seed ^ 0x61BB ^ k << 40, place, 26.0) + 0.25 * detail::smooth(seed ^ 0x61BC ^ k << 40, place, 8.0)).clamp(0.12, 0.92);
            high * much * detail::ramp((into + far * much) / soft + 0.5)
        };
        let stands = stands.max(slab(0, 0.13)).max(slab(1, 0.27));
        let sheer = bed + (level - bed) * detail::ramp((into + 0.46) / 0.24) + stands * (top - level);
        let near = detail::ramp(iced / 0.2);
        (ground + (sheer - ground) * near, near * detail::ramp((1.0 - solid) / 0.10))
    }

    /// How high ice that floats there stands over the water (m).
    fn floats(&self, seed: u64, place: [f64; 2], step: f32) -> Option<f32> {
        if step > 6.0 {
            return None;
        }
        let many = self.afloat(seed, place);
        if many <= 0.0 { None } else { detail::floats(seed, place, many, step) }
    }

    /// How much ice floats round a place, 0 to 1.
    fn afloat(&self, seed: u64, place: [f64; 2]) -> f32 {
        // (Maps with cells wider than that are of the far distance.)
        if self.level > ATLAS {
            return 0.0;
        }
        let side = (1u64 << ATLAS) as f64 * 0.01;
        let [(i, f), (j, g)] = place.map(|v| (detail::down(v / side) as i64, (v / side - detail::down(v / side)) as f32));
        let mut near = 0.0;
        for (a, b) in (-AFLOAT..=AFLOAT).flat_map(|b| (-AFLOAT..=AFLOAT).map(move |a| (a, b))) {
            if self.round.at(i + a, j + b) > 0 {
                let off = ((a as f32 + 0.5 - f).powi(2) + (b as f32 + 0.5 - g).powi(2)).sqrt();
                near = f32::max(near, 1.0 - off / AFLOAT as f32);
            }
        }
        near.max(0.0) * detail::ramp(0.6 + 1.5 * detail::smooth(seed ^ 0x61B8, place, 210.0))
    }

    /// How stirred the ice is at a place, 0 to 1.
    fn stirs(&self, place: [f64; 2]) -> f32 {
        let side = (1u64 << ATLAS) as f64 * 0.01;
        let high = self.stirred.len() / self.round.wide;
        let [(i, f), (j, g)] = [0, 1].map(|a| {
            let at = place[a] / side - 0.5 - self.round.first[a] as f64;
            let whole = at.floor().clamp(0.0, ([self.round.wide, high][a] - 2) as f64);
            (whole as usize, detail::ramp((at - whole) as f32))
        });
        let of = |i: usize, j: usize| self.stirred[i + j * self.round.wide];
        (1.0 - g) * ((1.0 - f) * of(i, j) + f * of(i + 1, j)) + g * ((1.0 - f) * of(i, j + 1) + f * of(i + 1, j + 1))
    }

    /// How much of a tongue a place is, 0 to 1.
    fn tongue(&self, seed: u64, place: [f64; 2]) -> f32 {
        let side = (1u64 << TOP) as f64 * 0.01;
        let [(i, f), (j, g)] = [0, 1].map(|a| {
            let at = place[a] / side - 0.5 - self.first[a] as f64;
            let whole = at.floor().clamp(0.0, ([self.wide, self.tongues.len() / self.wide][a] - 2) as f64);
            (whole as usize, (at - whole).clamp(0.0, 1.0) as f32)
        });
        let of = |i: usize, j: usize| self.tongues[i + j * self.wide];
        let tongue = (1.0 - g) * ((1.0 - f) * of(i, j) + f * of(i + 1, j)) + g * ((1.0 - f) * of(i, j + 1) + f * of(i + 1, j + 1));
        detail::ramp((tongue + 0.35 * detail::smooth(seed ^ 0x61AC, place, 900.0) + 0.2 * detail::smooth(seed ^ 0x61AD, place, 260.0) - 0.25) / 0.35)
    }

    /// The same, and how much rubble lies on it. `deep`: how deep the ice is (m).
    fn told(&self, seed: u64, place: [f64; 2], deep: f32) -> (f32, f32) {
        let tongue = self.tongue(seed, place);
        if tongue <= 0.0 {
            return (0.0, 0.0);
        }
        // Along its sides lies what fell on it, here a wide belt and there none. (Bands down the middle, along lines of equal depth, came out as rings.)
        let much = detail::ramp(0.45 + 1.6 * detail::smooth(seed ^ 0x61AF, place, 520.0) + 0.7 * detail::smooth(seed ^ 0x61B0, place, 140.0));
        let side = 1.0 - detail::ramp((deep + 16.0 * detail::smooth(seed ^ 0x61AE, place, 60.0) - 4.0) / (8.0 + 42.0 * much));
        (tongue, tongue * side * much)
    }
}

/// Some cells of one layer and level, whichever tiles they are in.
pub(crate) struct Cells {
    first: [i64; 2],
    wide: usize,
    pub(crate) values: Vec<i32>,
}

/// The lakes and the sea, as they are without the rivers.
pub(super) struct Still {
    level: u32,
    water: Cells,
}

impl Still {
    /// How much there is of a lake or the sea at a place, from 0 to 1, that stands as high as `level`. (It goes on under the land by the shore: where a river
    /// has dug that away, this is its water.)
    pub(super) fn much(&self, place: [f64; 2], level: f32) -> f32 {
        let cell = (1i64 << self.level) as f64 * 0.01;
        let [(i, f), (j, g)] = place.map(|v| ((v / cell).floor() as i64, (v / cell - (v / cell).floor()) as f32));
        let (across, down) = (weights(f), weights(g));
        (0..9).map(|n| {
            let high = self.water.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3);
            let there = high != DRY && (high as f32 * STEP - level).abs() < 0.8;
            across[n % 3] * down[n / 3] * there as u8 as f32
        }).sum()
    }
}

impl Cells {
    fn at(&self, east: i64, north: i64) -> i32 {
        self.values[(east - self.first[0]) as usize + self.wide * (north - self.first[1]) as usize]
    }
}

/// Places along an axis of the map, each as the cell it is in and how far into it.
fn along(first: i64, step: i64, count: usize, cell: i64) -> Vec<(i64, f32)> {
    (0..count as i64).map(|k| first + k * step).map(|at| (at.div_euclid(cell), at.rem_euclid(cell) as f32 / cell as f32)).collect()
}

/// How much of the small relief there is by the water, 0 to 1: none where the ground meets it, as
/// no shore is to be moved, and all of it from 4 m higher or lower. `ground`: how high the tiles' land
/// is, `water`: `Atlas::near_water` in the nine cells round the place, that count by `across` and `down`.
/// (They count less and less: asked of the nearest cells alone, the relief came back at once where
/// the water ends that goes on under the land, as a wall along the cells' edges.)
fn off_shore(across: [f32; 3], down: [f32; 3], ground: f32, water: impl Fn(usize) -> i32) -> f32 {
    let (mut wet, mut level) = (0.0, 0.0);
    for n in 0..9 {
        let high = water(n);
        if high != DRY {
            let much = across[n % 3] * down[n / 3];
            (wet, level) = (wet + much, level + much * high as f32);
        }
    }
    if wet <= 0.0 {
        return 1.0;
    }
    // (Where water is drawn, one of the four nearest cells has some: then the cells beside it add up to this at the least.)
    let near = (wet / 0.76).min(1.0);
    1.0 - near * (1.0 - ((ground - level / wet).abs() * STEP / 4.0).min(1.0))
}

/// The ground where still water ends, which is higher than it: where the store tells of no more water it just stopped, along the straight edges of the cells, if the land behind lay
/// lower or the nine cells round a place had a deep bed or a hole among them. `ground`: of the place, in steps. `water`: in the nine cells, that count by `across` and `down`.
/// `wild`: how wild the land is there (0 to 1), as its shore then bends more.
fn held(across: [f32; 3], down: [f32; 3], ground: f32, wild: impl Fn() -> f32, water: impl Fn(usize) -> i32) -> f32 {
    let (mut wet, mut level) = (0.0, f32::MIN);
    for n in 0..9 {
        let high = water(n);
        if high != DRY {
            (wet, level) = (wet + across[n % 3] * down[n / 3], level.max(high as f32));
        }
    }
    // (No water, or nothing but water, or land that is high enough.)
    if wet <= 0.0 || wet > 0.9999 || (ground - level) * STEP > 0.5 {
        return ground;
    }
    // How much of the four cells that water is drawn from have some: it goes to nothing just where the water ends.
    // (From the weights back to the place in its cell.)
    let [f, g] = [across, down].map(|w| 0.5 + w[2] - w[0]);
    let part = |f: f32| if f < 0.5 { [0.5 - f, 0.5 + f, 0.0] } else { [0.0, 1.5 - f, f - 0.5] };
    let (a, b) = (part(f), part(g));
    let near: f32 = (0..9).filter(|&n| water(n) != DRY).map(|n| a[n % 3] * b[n / 3]).sum();
    let deep = 4.0 * near + 10.0 * near.powi(3) + 4.0 * near.powi(4) / (1.0001 - near).max(1e-4);
    let least = level + (1.0 + wild() - deep) / STEP;
    // (Behind it goes down to the land again: the water ends where the nearest cell with some is one cell off, and the nine tell of those within one and a half.)
    let off = |n: usize, f: f32| (n as f32 - 0.5 - f).abs();
    let far = (0..9).filter(|&n| water(n) != DRY).map(|n| off(n % 3, f).max(off(n / 3, g))).fold(f32::MAX, f32::min);
    let much = detail::ramp((1.5 - far) / 0.5) * detail::ramp((level - ground) * STEP / 0.5 + 1.0);
    ground + much * (least - ground).max(0.0)
}

/// See `Atlas::wet_land`.
pub(super) struct WetLand<'a> {
    atlas: &'a Atlas,
    h: f64,
    ground: Cells,
    water: Option<Cells>,
    rivers: Option<rivers::Rivers>,
}

impl WetLand<'_> {
    fn split(&self, place: [f64; 2]) -> [(i64, f32); 2] {
        place.map(|v| (detail::down(v / self.h) as i64, (v / self.h - detail::down(v / self.h)) as f32))
    }

    /// What the biome there adds to its land (`detail::habit`).
    pub fn habit(&self, place: [f64; 2]) -> &detail::Way {
        let off = detail::astray(self.atlas.about.seed as u64, place);
        let cell = [0, 1].map(|a| ((place[a] + off[a]) * 100.0) as i64 >> ATLAS);
        &self.atlas.lived()[self.atlas.land_at(cell) as usize].1
    }

    /// How high the tiles' land is (m), and how much it rises for each metre.
    pub fn lie(&self, place: [f64; 2]) -> (f32, f32) {
        let [(i, f), (j, g)] = self.split(place);
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let sum = |across: [f32; 3], down: [f32; 3]| (0..9).map(|n| across[n % 3] * down[n / 3] * self.ground.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum::<f32>() * STEP;
        (sum(weights(f), weights(g)), sum(lean(f), weights(g)).hypot(sum(weights(f), lean(g))) / self.h as f32)
    }

    /// Is a lake there, or beside?
    pub fn by_water(&self, place: [f64; 2]) -> bool {
        let [(i, _), (j, _)] = self.split(place);
        self.water.as_ref().is_some_and(|w| w.at(i, j) != DRY)
    }

    /// Does a river come within `reach` m of it?
    pub fn by_river(&self, place: [f64; 2], reach: f32) -> bool {
        self.rivers.as_ref().is_some_and(|r| r.comes_near(place, reach))
    }
}

impl Atlas {
    /// Where a place of the map (metres from its south-west corner) is in the world (cm).
    pub fn place(&self, [east, north]: [f64; 2]) -> DVec3 {
        DVec3::new(self.half[0] as f64 - east * 100.0, 0.0, self.half[1] as f64 - north * 100.0)
    }

    /// Which share of the way across the map a place of the world is, from its west and from its south.
    pub fn share(&self, at: DVec3) -> [f64; 2] {
        [0.5 - 0.5 * at.x / self.half[0] as f64, 0.5 - 0.5 * at.z / self.half[1] as f64]
    }

    /// How far the map goes from west to east and from south to north (km).
    pub fn extent(&self) -> [f64; 2] {
        self.half.map(|half| half as f64 * 2e-5)
    }

    /// The surface over `wide` by `high` places `step` cm apart, x first, from (x, z) on.
    pub fn surface(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<Surface> {
        // (Tiles as coarse as what is asked for: finer ones would only be read to be passed over.)
        let level = (step.max(1) as u32).ilog2().clamp(self.about.finest, TOP);
        let cell = 1i64 << level;
        // (East and north go the other way than x and z.)
        let columns = along(self.half[0] - x as i64, -(step as i64), wide, cell);
        let rows = along(self.half[1] - z as i64, -(step as i64), high, cell);
        let ends = |places: &[(i64, f32)]| (places[places.len() - 1].0 - 1, places[0].0 + 1);
        let ((west, east), (south, north)) = (ends(&columns), ends(&rows));
        let size = [(east - west + 1) as usize, (north - south + 1) as usize];
        let read = |layer| self.cells(layer, level, [west, south], size);
        let small = SMALL.load(Relaxed) && (step as i64) < cell;
        let (ground, ice, water) = (if small { self.crested(level, [west, south], size) } else { read(Layer::Height) }, read(Layer::Ice), read(Layer::Water));
        let (tiles, wet_tiles) = (&ground, &water);
        // (Is there water that ends among these cells?)
        let ends = water.values.iter().any(|&v| v == DRY) && water.values.iter().any(|&v| v != DRY);
        // Each row of cells at the columns' places first, then those rows at the rows' places.
        let across: Vec<Vec<f32>> = (south..=north).map(|j| {
            columns.iter().map(|&(i, f)| weights(f).iter().zip(i - 1..).map(|(w, i)| w * (ground.at(i, j) + ice.at(i, j)) as f32).sum()).collect()
        }).collect();
        // How the smooth surface leans, for the small relief (detail.rs) of rings with cells narrower than the finest tiles'.
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let leans: Vec<Vec<f32>> = if small { (south..=north).map(|j| {
            columns.iter().map(|&(i, f)| lean(f).iter().zip(i - 1..).map(|(w, i)| w * (ground.at(i, j) + ice.at(i, j)) as f32).sum()).collect()
        }).collect() } else { Vec::new() };
        let rock = if small && self.true_heights() { self.told_bare((x, z), step, wide, high) } else { vec![0.5; wide * high] };
        let ways = if small { self.ways((x, z), step, wide, high) } else { Vec::new() };
        let near_water = if small { self.near_water(level, [west, south], size) } else { None };
        let icy = ice.values.iter().any(|&depth| depth > 0);
        let frozen = if small { Frozen::new(self, level, [west, south], size) } else { None };
        let rivers = self.rivers_among((x, z), step, wide, high);
        let pools = if small { self.pools_near(self.on_map(x as i64 + (wide as i64 - 1) * step as i64, z as i64 + (high as i64 - 1) * step as i64), self.on_map(x as i64, z as i64), step as f32 * 0.01) } else { None };
        let coast = if small { self.coast_near(self.on_map(x as i64 + (wide as i64 - 1) * step as i64, z as i64 + (high as i64 - 1) * step as i64), self.on_map(x as i64, z as i64)) } else { None };
        // (They are seen from further than all that is smaller.)
        let crags = self.crags_among((x, z), step, wide, high);
        let mut near = detail::Near::new(self.about.seed as u64, self.half);
        let mut out = Vec::with_capacity(wide * high);
        for (m, &(j, g)) in rows.iter().enumerate() {
            let down = weights(g);
            let three = [0, 1, 2].map(|k| (j - 1 - south) as usize + k);
            for (k, &(i, f)) in columns.iter().enumerate() {
                let ground: f32 = (0..3).map(|n| down[n] * across[three[n]][k]).sum();
                let (ground, front) = match &frozen {
                    Some(frozen) => frozen.fronts(self.about.seed as u64, (tiles, wet_tiles), columns[k], rows[m], ground, step as f32 * 0.01, [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01]),
                    None => (ground, 0.0),
                };
                // (Water lies level: the highest of the four cells whose middles are round the place, and the ground says where it ends.)
                let (i, j) = (i - (f < 0.5) as i64, j - (g < 0.5) as i64);
                let water = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(di, dj)| water.at(i + di, j + dj)).into_iter().max().unwrap();
                // (Glaciers are smooth.)
                let bare_of_ice = if icy {
                    let (across, down) = (weights(columns[k].1), weights(g));
                    let depth: f32 = (0..9).map(|n| across[n % 3] * down[n / 3] * ice.at(columns[k].0 - 1 + n as i64 % 3, rows[m].0 - 1 + n as i64 / 3).max(0) as f32).sum();
                    1.0 - (depth * STEP / 6.0).min(1.0)
                } else {
                    1.0
                };
                let mut beds = None;
                let ground = if small {
                    let per = STEP / (cell as f32 * 0.01);
                    let rise = [(0..3).map(|n| down[n] * leans[three[n]][k]).sum::<f32>() * per, (0..3).map(|n| lean(g)[n] * across[three[n]][k]).sum::<f32>() * per];
                    let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                    let off = near_water.as_ref().map_or(1.0, |water| {
                        let (i, j) = (columns[k].0 - 1, rows[m].0 - 1);
                        off_shore(weights(columns[k].1), weights(g), ground, |n| water.at(i + n as i64 % 3, j + n as i64 / 3))
                    });
                    let shore = bare_of_ice * off;
                    let way = ways[m * wide + k];
                    let slope = (rise[0] * rise[0] + rise[1] * rise[1]).sqrt();
                    let ground = ground + bare_of_ice * self.shore_bent(place, slope, off, step as f64 * 0.01);
                    let stands = detail::outcrop(self.about.seed as u64, place, slope, ground * STEP, way);
                    let bare = (rock[m * wide + k].max(detail::sheer(slope)) * detail::bared(way)).max(stands);
                    let split = match &frozen {
                        // (Not on the bed of the sea before it.)
                        Some(frozen) if bare_of_ice < 1.0 && (water == DRY || ground > water as f32) => (1.0 - bare_of_ice) * near.split(place, rise, frozen.stirs(place) * frozen.tongue(self.about.seed as u64, place).max(0.3), front, step as f64 * 0.01),
                        _ => 0.0,
                    };
                    let (ground, rock, sheer) = match &crags {
                        Some(crags) => {
                            let told = crags.at(self.about.seed as u64, place, ground * STEP, step as f32 * 0.01);
                            (ground.max(told.rubble / STEP), told.top, told.wall)
                        }
                        None => (ground, f32::MIN, 0.0),
                    };
                    let shaped = ground + (if shore > 0.0 { shore * (detail::STANDS * stands + near.at(place, rise, bare, ground * STEP, way, step as f64 * 0.01)) } else { 0.0 } - split + coast.as_ref().map_or(0.0, |c| c.shape(self.about.seed as u64, place, step as f64 * 0.01))) / STEP;
                    if (step as f32) < HOLLOWS_TO {
                        // (All of this goes to nothing slowly: a column that had none beside one that had was left as a post under the roof.)
                        let on = detail::ramp((rock - shaped * STEP) / 6.0);
                        let crag = sheer * on;
                        let wall = (1.0 - on) * detail::ramp((bare - 0.4) / 0.4) * detail::ramp((slope - 0.6) / 0.5);
                        if crag.max(wall) > 0.0 {
                            beds = self.beds_shown(place, way, slope.max(2.2 * crag), step as f32, crag.max(wall));
                        }
                    }
                    if rock > shaped * STEP - 12.0 { shaped.max((rock + near.on_crag(place, rock, way, step as f64 * 0.01)) / STEP) } else { shaped }
                } else if let Some(crags) = &crags {
                    let place = self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64);
                    ground.max(crags.at(self.about.seed as u64, place, ground * STEP, step as f32 * 0.01).top / STEP)
                } else {
                    ground
                };
                // (A marsh comes down to its lake by mounds and pools.)
                let ground = if small && water != DRY && ways[m * wide + k].isles > 0.0 {
                    let per = STEP / (cell as f32 * 0.01);
                    let rise = [(0..3).map(|n| down[n] * leans[three[n]][k]).sum::<f32>() * per, (0..3).map(|n| lean(g)[n] * across[three[n]][k]).sum::<f32>() * per];
                    let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                    water as f32 + detail::drowned(self.about.seed as u64, place, (ground - water as f32) * STEP, (rise[0] * rise[0] + rise[1] * rise[1]).sqrt(), ways[m * wide + k].isles, step as f64 * 0.01) / STEP
                } else {
                    ground
                };
                let ground = if ends {
                    let (i, j) = (columns[k].0 - 1, rows[m].0 - 1);
                    let wild = || self.shore_wild(self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64), step as f32 * 0.01);
                    held(weights(columns[k].1), weights(g), ground, wild, |n| wet_tiles.at(i + n as i64 % 3, j + n as i64 / 3))
                } else {
                    ground
                };
                let (mut ground, mut river, mut of) = (ground, None, 0);
                if let Some(frozen) = frozen.as_ref().filter(|_| water != DRY && ground < water as f32) {
                    let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                    if let Some(high) = frozen.floats(self.about.seed as u64, place, step as f32 * 0.01) {
                        ground = ground.max(water as f32 + high / STEP);
                    }
                }
                let mut pool = None;
                if let Some(pools) = &pools {
                    let (shaped, water) = pools.shape(self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64), ground * STEP, step as f32 * 0.01);
                    (ground, pool) = (shaped / STEP, water.map(|w| self.stands(w / STEP)));
                }
                // (A river goes on under a glacier: it was a black trench round the ice.)
                if let Some(rivers) = rivers.as_ref().filter(|_| bare_of_ice > 0.0) {
                    let lie = ground;
                    let shaped = rivers.shape(self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64), ground * STEP, if water == DRY { f32::MIN } else { water as f32 * STEP }, step as f32 * 0.01).buried(lie * STEP, ways.get(m * wide + k).map_or(0.0, |way| way.dunes));
                    (ground, river, of) = (shaped.ground / STEP, shaped.water.map(|w| self.stands(w / STEP)), if shaped.rock { ROCK } else if shaped.bar { SAND } else { 0 });
                    if bare_of_ice < 1.0 {
                        ground = lie + (ground - lie) * bare_of_ice;
                        (river, of) = (river.filter(|&w| w > self.stands(ground)), 0);
                    }
                }
                out.push(Surface { height: self.stands(ground), water: river.into_iter().chain(pool).chain((water != DRY && water as f32 >= ground).then(|| self.stands(water as f32))).reduce(f32::max), of, beds: beds.filter(|_| of == 0) });
            }
        }
        out
    }

    /// Has the world mountains as high as they are to be drawn, and does it say where they are bare rock?
    pub fn true_heights(&self) -> bool {
        self.about.format > 1
    }

    /// The ground at each of these places (x, z and how far round it counts, cm), which should be near each other: its tiles are read once for all.
    /// `may`: whether a place is wanted at all, by what the tiles alone tell of it (with a rapid near where there may be one, and no small relief): the small relief takes ten times as
    /// long, and most places are not.
    pub fn spots(&self, places: &[(i32, i32, i32)], may: impl Fn(usize, &Spot) -> bool) -> Vec<Option<Spot>> {
        let level = self.about.finest;
        let cell = 1i64 << level;
        let seed = self.about.seed as u64;
        let of: Vec<[i64; 2]> = places.iter().map(|&(x, z, _)| [self.half[0] - x as i64, self.half[1] - z as i64]).collect();
        let window = |cell: i64, out: i64| {
            let first = [0, 1].map(|a| (of.iter().map(|p| p[a]).min().unwrap() - out).div_euclid(cell) - 1);
            let last = [0, 1].map(|a| (of.iter().map(|p| p[a]).max().unwrap() + out).div_euclid(cell) + 1);
            (first, [0, 1].map(|a| (last[a] - first[a] + 1) as usize))
        };
        let furthest = UPHILL[UPHILL.len() - 1].0 as i64 * 100;
        let (first, size) = window(cell, furthest);
        let read = |layer| self.cells(layer, level, first, size);
        let (ground, ice, water, bare) = (self.crested(level, first, size), read(Layer::Ice), read(Layer::Water), read(Layer::Bare));
        let near_water = self.near_water(level, first, size);
        let ends = |end: fn(i64, i64) -> i64| [0, 1].map(|a| of.iter().map(|p| p[a]).reduce(end).unwrap() as f64 * 0.01);
        let rivers = self.rivers(ends(i64::min).map(|v| v - 3.0), ends(i64::max).map(|v| v + 3.0), 0.01);
        let pools = self.pools_near(ends(i64::min).map(|v| v - 3.0), ends(i64::max).map(|v| v + 3.0), 0.01);
        let (first, size) = window(1 << ATLAS, furthest + detail::ASTRAY as i64 * 100);
        let rocks = self.cells(Layer::Rock, ATLAS, first, size);
        // The tiles' land at a place: how high (m), how it rises, how much of it is bare rock, how much an outcrop, and by water or ice or not.
        let land = |[east, north]: [i64; 2], way: detail::Way| {
            let [(i, f), (j, g)] = [east, north].map(|v| (v.div_euclid(cell), v.rem_euclid(cell) as f32 / cell as f32));
            let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
            let sum = |across: [f32; 3], down: [f32; 3], of: &dyn Fn(i64, i64) -> i32| (0..9).map(|n| across[n % 3] * down[n / 3] * of(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum::<f32>();
            let high = |i, j| ground.at(i, j) + ice.at(i, j);
            let per = STEP / (cell as f32 * 0.01);
            let lie = sum(weights(f), weights(g), &high);
            let rise = [sum(lean(f), weights(g), &high) * per, sum(weights(f), lean(g), &high) * per];
            let slope = (rise[0] * rise[0] + rise[1] * rise[1]).sqrt();
            let bare = if self.true_heights() { (sum(weights(f), weights(g), &|i, j| bare.at(i, j)) / ALL_BARE as f32).clamp(0.0, 1.0) } else { 0.5 };
            let stands = detail::outcrop(seed, [east as f64 * 0.01, north as f64 * 0.01], slope, lie * STEP, way);
            let covered = (0..9).any(|n| {
                let (i, j) = (i - 1 + n % 3, j - 1 + n / 3);
                ice.at(i, j) > 0 || (water.at(i, j) != DRY && water.at(i, j) as f32 >= lie - 0.5 / STEP)
            });
            let shore = near_water.as_ref().map_or(1.0, |water| off_shore(weights(f), weights(g), lie, |n| water.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3)));
            let lie = lie + if covered { 0.0 } else { self.shore_bent([east as f64 * 0.01, north as f64 * 0.01], slope, shore, 0.01) };
            (lie * STEP, rise, slope, bare.max(stands), stands, if covered { 0.0 } else { shore }, covered)
        };
        let coast = self.coast_near(ends(i64::min).map(|v| v - 3.0), ends(i64::max).map(|v| v + 3.0));
        let crags = if self.has_rivers() { self.crags.near(self, ends(i64::min).map(|v| v - 9.0), ends(i64::max).map(|v| v + 9.0)) } else { None };
        let valleys = self.valleys(ends(i64::min), ends(i64::max));
        let mut near = detail::Near::new(seed, self.half);
        of.iter().zip(places).enumerate().map(|(n, (&[east, north], &(_, _, round)))| {
            let place = [east as f64 * 0.01, north as f64 * 0.01];
            let mut way = self.way_at(place, |cell| self.wears(rocks.at(cell[0], cell[1]), self.land_at(cell)));
            if way.dunes > 0.0 {
                way.river = valleys.as_ref().map_or(0.0, |rivers| rivers.valley(place));
            }
            let (_, rise, slope, bare, _, _, covered) = land([east, north], way);
            // What may have fallen here from above.
            let foot = UPHILL.iter().map(|&(far, much)| {
                let [up_east, up_north] = rise.map(|r| (r / slope.max(1e-3) * far * 100.0) as i64);
                let (_, _, slope, bare, ..) = land([east + up_east, north + up_north], way);
                much * detail::ramp((slope - 0.5) / 0.4) * detail::ramp((bare - 0.1) / 0.5)
            }).fold(0.0, f32::max);
            let foot = crags.as_ref().map_or(foot, |c| foot.max(c.foot(place)));
            let off = detail::astray(seed, place);
            let rock = [0, 1].map(|a| ((place[a] + off[a]) * 100.0) as i64 >> ATLAS);
            let mut spot = Spot {
                height: 0.0,
                slope,
                bare,
                foot,
                rock: rocks.at(rock[0], rock[1]),
                patch: detail::patch(seed, place),
                // (Dunes have buried what lay there.)
                stony: rocks::stony(&self.about.biomes[self.land_at([0, 1].map(|a| (place[a] * 100.0) as i64 >> ATLAS)) as usize].name) * (1.0 - detail::ramp(detail::duned(seed, place, slope, way) / 0.25)),
                covered,
                rapid: rivers.as_ref().and_then(|r| r.off(place)).is_some_and(|(off, _)| off < BANK) as i32 as f32,
            };
            if !may(n, &spot) {
                return None;
            }
            // The ground as it is drawn, under its middle and on four sides.
            let round = round.max(8) as i64;
            let (mut rapid, mut in_river, mut in_pool) = (0.0f32, false, false);
            let heights = [[0, 0], [round, 0], [-round, 0], [0, round], [0, -round]].map(|[de, dn]| {
                let at = [east + de, north + dn];
                let (lie, rise, _, bare, stands, shore, _) = land(at, way);
                let place = at.map(|v| v as f64 * 0.01);
                let told = crags.as_ref().map(|c| c.at(seed, place, lie, 0.01));
                let lie = told.as_ref().map_or(lie, |t| lie.max(t.rubble));
                let high = lie + if shore == 0.0 { 0.0 } else { shore * (detail::STANDS * stands + near.at(place, rise, bare, lie, way, 0.01)) };
                let high = high + coast.as_ref().map_or(0.0, |c| c.shape(seed, place, 0.01));
                let high = told.map_or(high, |t| if t.top > high - 12.0 { high.max(t.top + near.on_crag(place, t.top, way, 0.01)) } else { high });
                let high = if near_water.is_some() {
                    let [(i, f), (j, g)] = at.map(|v| (v.div_euclid(cell), v.rem_euclid(cell) as f32 / cell as f32));
                    held(weights(f), weights(g), high / STEP, || self.shore_wild(place, 0.01), |n| water.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3)) * STEP
                } else {
                    high
                };
                let high = pools.as_ref().map_or(high, |pools| {
                    let (high, water) = pools.shape(place, high, 0.01);
                    in_pool |= water.is_some();
                    high
                });
                let Some(rivers) = &rivers else { return high };
                let shaped = rivers.shape(place, high, f32::MIN, 0.01).buried(high, way.dunes);
                rapid = rapid.max(shaped.rocky);
                in_river |= shaped.water.is_some();
                shaped.ground
            });
            let (low, top) = heights.iter().fold((f32::MAX, f32::MIN), |(low, top), &h| (low.min(h), top.max(h)));
            spot.height = WATER + if self.true_heights() { low } else { tall(low) } * 100.0;
            spot.slope = slope.max((top - low) / (round as f32 * 0.02));
            spot.covered |= in_pool || in_river && rapid < 0.3;
            spot.rapid = rapid;
            Some(spot)
        }).collect()
    }

    /// What bends the shore (`coast::bends`), in steps of the store: the ground is higher or lower there by as much as it takes to move the water's edge so far.
    /// `off`: `off_shore` there.
    fn shore_bent(&self, place: [f64; 2], slope: f32, off: f32, step: f64) -> f32 {
        if off >= 1.0 { 0.0 } else { -(1.0 - off) * slope.min(0.3) * coast::bends(self.about.seed as u64, place, step) / STEP }
    }

    /// How wild the land by still water is, from 0 to 1 (`held`).
    fn shore_wild(&self, place: [f64; 2], step: f32) -> f32 {
        let shown = |wide: f32| (1.0 - (4.0 * step / wide).powi(2)).max(0.0);
        let seed = self.about.seed as u64;
        (1.4 * shown(61.0) * detail::smooth(seed ^ 0x5E1, place, 61.0) + 0.7 * shown(19.0) * detail::smooth(seed ^ 0x5E2, place, 19.0)).clamp(-1.0, 1.0).powi(2)
    }

    /// The beds that a wall there shows. (Not everywhere: here a roof stands out, and there the whole wall is even.)
    fn beds_shown(&self, place: [f64; 2], way: detail::Way, slope: f32, step: f32, much: f32) -> Option<Beds> {
        let pile = way.pile()?;
        let seed = self.about.seed as u64;
        let there = detail::ramp(0.45 + 2.0 * detail::smooth(seed ^ 0x4011, place, 37.0) + 1.0 * detail::smooth(seed ^ 0x4012, place, 11.0));
        let deep = HOLLOW * much * there * (1.0 - (step / HOLLOWS_TO).powi(2)) * way.ledge.min(1.0);
        if deep < 0.05 * step {
            return None;
        }
        let [level, folds] = strata::lies([0, 1].map(|a| (self.half[a] - (place[a] * 100.0).round() as i64) as i32));
        Some(Beds { pile, lie: level + strata::folded(pile) * folds - WATER, deep: deep * (1.0 + (1.7 * slope).powi(2)).sqrt() })
    }

    /// The crags among `surface`'s places.
    fn crags_among(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Option<crags::Crags> {
        if step > 4_200 || !self.has_rivers() || !SMALL.load(Relaxed) {
            return None;
        }
        self.crags.near(self, self.on_map(x as i64 + (wide as i64 - 1) * step as i64, z as i64 + (high as i64 - 1) * step as i64), self.on_map(x as i64, z as i64))
    }

    /// How high `side` by `side` of the finest cells are (m), row by row to the north. None: no crag can stand there, all is low, or water or ice comes near.
    pub(super) fn crag_cells(&self, first: [i64; 2], side: usize) -> Option<Vec<f32>> {
        let level = self.about.finest;
        let ground = self.cells(Layer::Height, level, first, [side; 2]);
        let (low, top) = ground.values.iter().fold((i32::MAX, i32::MIN), |(low, top), &h| (low.min(h), top.max(h)));
        if (top - low) as f32 * STEP < 90.0 {
            return None;
        }
        // (A crag must not stand in water or ice: as if the land were low there.)
        let (ice, water) = (self.cells(Layer::Ice, level, first, [side; 2]), self.cells(Layer::Water, level, first, [side; 2]));
        Some((0..side * side).map(|k| if ice.values[k] > 0 || water.values[k] != DRY && water.values[k] > ground.values[k] { -30.0 } else { ground.values[k] as f32 * STEP }).collect())
    }

    /// Number of the rock at a place (m).
    pub(super) fn rock_of(&self, place: [f64; 2]) -> i32 {
        let off = detail::astray(self.about.seed as u64, place);
        self.cells(Layer::Rock, ATLAS, [0, 1].map(|a| ((place[a] + off[a]) * 100.0) as i64 >> ATLAS), [1, 1]).values[0]
    }

    /// How the rock wears at a place (m from the map's south-west corner): `of`: how that of a cell does.
    fn way_at(&self, place: [f64; 2], of: impl Fn([i64; 2]) -> detail::Way) -> detail::Way {
        let off = detail::astray(self.about.seed as u64, place);
        let at = [0, 1].map(|a| (place[a] + off[a]) / ((1i64 << ATLAS) as f64 * 0.01) - 0.5);
        let (i, f) = (at.map(|v| detail::down(v) as i64), at.map(|v| (v - detail::down(v)) as f32));
        let mut way = detail::Way::NONE;
        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let much = (if di == 1 { f[0] } else { 1.0 - f[0] }) * (if dj == 1 { f[1] } else { 1.0 - f[1] });
            way = way.and(&of([i[0] + di, i[1] + dj]), much);
        }
        way
    }

    /// How a rock wears in a biome.
    fn wears(&self, rock: i32, biome: u8) -> detail::Way {
        let (climate, habit) = self.lived()[biome as usize];
        detail::way(rock, climate).and(&habit, 1.0)
    }

    /// The climate and the habit of each biome.
    fn lived(&self) -> &[(Climate, detail::Way)] {
        self.lived.get_or_init(|| self.about.biomes.iter().map(|b| (rocks::climate(&b.name), detail::habit(&b.name))).collect())
    }

    /// How the rocks wear (`detail::Way`) over `wide` by `high` places, as `surface` takes them.
    fn ways(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<detail::Way> {
        let cell = (1i64 << ATLAS) as f64 * 0.01;
        let place = |k: usize, m: usize| [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
        let ([west, south], [east, north]) = (place(wide - 1, high - 1), place(0, 0));
        let first = [west, south].map(|at| ((at - detail::ASTRAY) / cell - 0.5).floor() as i64);
        let last = [east, north].map(|at| ((at + detail::ASTRAY) / cell - 0.5).floor() as i64 + 1);
        let rocks = self.cells(Layer::Rock, ATLAS, first, [0, 1].map(|a| (last[a] - first[a] + 1) as usize));
        // (Each cell's once: they are few, and the places many.)
        let sorts: Vec<(i32, u8)> = (first[1]..=last[1]).flat_map(|j| (first[0]..=last[0]).map(move |i| [i, j])).map(|cell| (rocks.at(cell[0], cell[1]), self.land_at(cell))).collect();
        let each: Vec<detail::Way> = sorts.iter().map(|&(rock, biome)| self.wears(rock, biome)).collect();
        let one = sorts.iter().all(|sort| *sort == sorts[0]).then_some(each[0]);
        let of = |cell: [i64; 2]| each[(cell[1] - first[1]) as usize * rocks.wide + (cell[0] - first[0]) as usize];
        let mut ways: Vec<detail::Way> = (0..wide * high).map(|n| one.unwrap_or_else(|| self.way_at(place(n % wide, n / wide), of))).collect();
        if ways.iter().any(|way| way.dunes > 0.0) && let Some(rivers) = self.valleys([west, south], [east, north]) {
            ways.iter_mut().enumerate().for_each(|(n, way)| way.river = rivers.valley(place(n % wide, n / wide)));
        }
        ways
    }

    /// The rivers whose valleys may reach into such a box, on wide cells.
    fn valleys(&self, lo: [f64; 2], hi: [f64; 2]) -> Option<rivers::Rivers> {
        self.rivers(lo, hi, (1u32 << world_store::streams::WIDEST) as f32 * 0.01)
    }

    /// The heights of some cells, with sharper crests where they are bare rock: a crest is one cell wide, and what is drawn through the cells is round.
    fn crested(&self, level: u32, first: [i64; 2], size: [usize; 2]) -> Cells {
        let wider = self.cells(Layer::Height, level, first.map(|v| v - 1), size.map(|v| v + 2));
        if !self.true_heights() {
            return self.cells(Layer::Height, level, first, size);
        }
        let bare = self.cells(Layer::Bare, level, first, size);
        let place = |k: usize| (first[0] + (k % size[0]) as i64, first[1] + (k / size[0]) as i64);
        // (Not a bump on open ground: from some metres over the land beside.)
        let least = 2.0 / STEP;
        let values = (0..size[0] * size[1]).map(|k| {
            let (i, j) = place(k);
            let own = wider.at(i, j);
            let over = own as f32 - 0.25 * (wider.at(i - 1, j) + wider.at(i + 1, j) + wider.at(i, j - 1) + wider.at(i, j + 1)) as f32;
            own + (CRESTS * (over - least).max(0.0) * bare.values[k] as f32 / ALL_BARE as f32) as i32
        });
        Cells { first, wide: size[0], values: values.collect() }
    }

    /// The water of the cells of a level, and that beside it in those that have none, but have some in
    /// one of the eight round them. None: there is no water there at all.
    fn near_water(&self, level: u32, first: [i64; 2], size: [usize; 2]) -> Option<Cells> {
        let water = self.cells(Layer::Water, level, first.map(|v| v - 1), size.map(|v| v + 2));
        if water.values.iter().all(|&high| high == DRY) {
            return None;
        }
        let place = |k: usize| (first[0] + (k % size[0]) as i64, first[1] + (k / size[0]) as i64);
        let values = (0..size[0] * size[1]).map(place).map(|(i, j)| {
            let own = water.at(i, j);
            if own != DRY { own } else { (0..9).map(|n| water.at(i - 1 + n % 3, j - 1 + n / 3)).max().unwrap() }
        });
        Some(Cells { first, wide: size[0], values: values.collect() })
    }

    /// What the ground is over `wide` by `high` places, as `surface` takes them, each from 0 to 1: how much of it is bare rock, with the outcrops the
    /// tiles are too wide for (`detail::outcrop`), how many stones have fallen there from a face above (0.5: none; below that how much of a sandy coast it is, `Coast::shows`, or of dunes), how hollow it is (0.5: neither
    /// a hollow nor a crest) and how near to water, in height.
    pub fn ground(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<[f32; 4]> {
        let bare = self.told_bare((x, z), step, wide, high);
        if !SMALL.load(Relaxed) {
            return bare.into_iter().map(|bare| [bare, 0.5, 0.5, 0.0]).collect();
        }
        let level = (step.max(1) as u32).ilog2().clamp(self.about.finest, TOP);
        let cell = 1i64 << level;
        let columns = along(self.half[0] - x as i64, -(step as i64), wide, cell);
        let rows = along(self.half[1] - z as i64, -(step as i64), high, cell);
        // (And the cells up to four beyond: what lies above a place, and round it.)
        const BEYOND: i64 = 4;
        let first = [columns[wide - 1].0 - 1 - BEYOND, rows[high - 1].0 - 1 - BEYOND];
        let size = [(columns[0].0 + 2 + BEYOND - first[0]) as usize, (rows[0].0 + 2 + BEYOND - first[1]) as usize];
        let ground = self.cells(Layer::Height, level, first, size);
        let near_water = self.near_water(level, first, size);
        // (Of wide cells, that reach as far as the floors of valleys do.)
        let ends = [(wide as i64 - 1, high as i64 - 1), (0, 0)].map(|(k, m)| self.on_map(x as i64 + k * step as i64, z as i64 + m * step as i64));
        let rivers = if step <= 33_000 { self.rivers(ends[0], ends[1], 81.92) } else { None };
        let ways = self.ways((x, z), step, wide, high);
        // (Wider cells than its beaches would only have some of them.)
        let coast = if step <= 8_400 { self.coast_near(ends[0], ends[1]) } else { None };
        let frozen = Frozen::new(self, level, first, size);
        let water = frozen.as_ref().map(|_| self.cells(Layer::Water, level, first, size));
        let crags = self.crags_among((x, z), step, wide, high);
        let per = STEP / (cell as f32 * 0.01);
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let sum = |(i, across): (i64, [f32; 3]), (j, down): (i64, [f32; 3])| (0..9).map(|n| across[n % 3] * down[n / 3] * ground.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum::<f32>();
        let rise = |(i, f): (i64, f32), (j, g): (i64, f32)| [sum((i, lean(f)), (j, weights(g))) * per, sum((i, weights(f)), (j, lean(g))) * per];
        // A place so many cells further.
        let moved = |(i, f): (i64, f32), by: f32| {
            let at = f + by;
            (i + at.floor() as i64, at - at.floor())
        };
        let mut out: Vec<[f32; 4]> = bare.into_iter().map(|bare| [bare, 0.5, 0.5, 0.0]).collect();
        for (m, &row) in rows.iter().enumerate() {
            for (k, &column) in columns.iter().enumerate() {
                let way = ways[m * wide + k];
                let up = rise(column, row);
                let slope = (up[0] * up[0] + up[1] * up[1]).sqrt();
                let lie = sum((column.0, weights(column.1)), (row.0, weights(row.1)));
                let [bare, fallen, hollow, wet] = &mut out[m * wide + k];
                *bare = bare.max(detail::sheer(slope)) * detail::bared(way);
                if way.outcrop > 0.0 {
                    *bare = bare.max(if level > self.about.finest {
                        detail::outcrops(slope, way)
                    } else {
                        let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                        detail::outcrop(self.about.seed as u64, place, slope, lie * STEP, way)
                    });
                }
                // Stones come to rest where it is less steep than some 38 degrees, under what is steeper.
                let rests = detail::bared(way) * detail::ramp((slope - 0.16) / 0.3) * (1.0 - detail::ramp((slope - 0.72) / 0.25));
                if rests > 0.0 {
                    let above = [1.3, 2.8].map(|far| {
                        let by = up.map(|up| up / slope * far);
                        let above = rise(moved(column, by[0]), moved(row, by[1]));
                        detail::ramp(((above[0] * above[0] + above[1] * above[1]).sqrt() - 0.62) / 0.42)
                    });
                    *fallen = 0.5 + 0.5 * rests * above[0].max(0.8 * above[1]);
                }
                if let Some(crags) = &crags {
                    // (What stands is rock, and what is seen of a cell of the map is more its walls than its ground: somewhat past the foot.)
                    let place = self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64);
                    let stands = detail::ramp((crags.beside(place, lie * STEP) - lie * STEP) / 16.0 + 0.6);
                    *bare = bare.max(stands);
                    *fallen = fallen.max(0.5 + 0.5 * crags.foot(place)) * (1.0 - stands) + 0.5 * stands;
                }
                if let Some(coast) = &coast {
                    *fallen -= 0.5 * coast.shows(self.about.seed as u64, self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64));
                }
                if way.dunes > 0.0 {
                    // (Told like a sandy coast: bare sand, without the gravel of the desert round it.)
                    let place = self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64);
                    *fallen -= fallen.min(0.5) * detail::ramp(detail::duned(self.about.seed as u64, place, slope, way) / 0.35);
                }
                // How much higher the land is two cells round than here, against how wide that is.
                let round = [(2.0, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0)].map(|(east, north)| {
                    let ((i, f), (j, g)) = (moved(column, east), moved(row, north));
                    sum((i, weights(f)), (j, weights(g)))
                }).iter().sum::<f32>() * 0.25;
                *hollow = 0.5 + 0.5 * ((round - lie) * per * 1.4).clamp(-1.0, 1.0);
                if let Some(water) = &near_water {
                    let shore = 1.0 - off_shore(weights(column.1), weights(row.1), lie, |n| water.at(column.0 - 1 + n as i64 % 3, row.0 - 1 + n as i64 / 3));
                    *wet = shore;
                }
                if let Some((off, half)) = rivers.as_ref().and_then(|r| r.off(self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64))) {
                    *wet = wet.max(1.0 - detail::ramp(off / (14.0 + 2.6 * half).min(120.0)));
                }
                // (One number tells both: how near water is up to a half, and from there on how much is ice. So its rim is wet.)
                *wet *= 0.5;
                if let Some(frozen) = &frozen {
                    let deep = sum_of(&frozen.ice, column, row) * STEP;
                    let place = self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64);
                    // (None on cliffs under thin ice: a blue curtain hung there.)
                    let mut icy = detail::ramp(deep / 4.0) * (1.0 - detail::ramp((slope - 0.8) / 0.4) * (1.0 - detail::ramp((deep - 40.0) / 50.0)));
                    let mut afloat = false;
                    if icy < 1.0 && water.as_ref().is_some_and(|w| w.at(column.0, row.0) != DRY && lie < w.at(column.0, row.0) as f32) && frozen.afloat(self.about.seed as u64, place) > 0.0 {
                        // (All the water there: most pieces are smaller than the cells of these maps, and were brown.)
                        (icy, afloat) = (1.0, true);
                    }
                    if icy > 0.0 {
                        let (tongue, rubble) = if afloat { (1.0, 0.0) } else { frozen.told(self.about.seed as u64, place, deep) };
                        // (Snow stays longest where nothing stirs it.)
                        let tongue = tongue * if afloat || level > ATLAS { 1.0 } else { 0.35 + 0.65 * frozen.stirs(place) };
                        *bare *= 1.0 - icy;
                        *fallen += (0.5 + 0.5 * rubble - *fallen) * icy;
                        *hollow += (tongue - *hollow) * icy;
                        *wet += (1.0 - *wet) * icy;
                    }
                }
            }
        }
        out
    }

    /// The same as the store tells it.
    fn told_bare(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<f32> {
        let level = (step.max(1) as u32).ilog2().clamp(self.about.finest, TOP);
        let cell = 1i64 << level;
        let columns = along(self.half[0] - x as i64, -(step as i64), wide, cell);
        let rows = along(self.half[1] - z as i64, -(step as i64), high, cell);
        let ends = |places: &[(i64, f32)]| (places[places.len() - 1].0 - 1, places[0].0 + 1);
        let ((west, east), (south, north)) = (ends(&columns), ends(&rows));
        let bare = self.cells(Layer::Bare, level, [west, south], [(east - west + 1) as usize, (north - south + 1) as usize]);
        let at = |&(j, g): &(i64, f32), &(i, f): &(i64, f32)| {
            let (across, down) = (weights(f), weights(g));
            let sum: f32 = (0..9).map(|k| across[k % 3] * down[k / 3] * bare.at(i - 1 + k as i64 % 3, j - 1 + k as i64 / 3) as f32).sum();
            (sum / ALL_BARE as f32).clamp(0.0, 1.0)
        };
        rows.iter().flat_map(|row| columns.iter().map(move |column| at(row, column))).collect()
    }

    /// The height at one place, of the ground or of the water over it (cm).
    pub fn height(&self, x: i32, z: i32) -> f32 {
        let surface = timed(|| self.surface((x, z), 1, 1, 1))[0];
        surface.water.unwrap_or(surface.height)
    }

    /// The river cells of a tile, if a river comes near. `lines`: what was read for the ones before.
    pub(super) fn streams_of(&self, level: u32, [east, north]: [i64; 2], lines: &mut rivers::Lines) -> Option<Vec<Cell>> {
        let at = (level, usize::try_from(east).ok()?, usize::try_from(north).ok()?);
        let kept = streams::holds(at);
        let lines = lines.entry(kept).or_insert_with(|| self.store.streams(kept).expect("read the rivers of the world"));
        streams::cells(lines, at)
    }

    /// The falls round a place of the map (m from its south-west corner): where their foot is on the map, and what they are.
    pub fn falls(&self, [east, north]: [f64; 2], reach: f64) -> Vec<([f64; 2], Fall)> {
        let wide = SIDE as f64 * (1u64 << FALLS) as f64 * 0.01;
        let range = |v: f64| ((v - reach) / wide).floor().max(0.0) as usize..=((v + reach) / wide).max(0.0) as usize;
        if !self.has_rivers() {
            return Vec::new();
        }
        let tiles = range(north).flat_map(|y| range(east).map(move |x| [x, y]));
        tiles.flat_map(|[x, y]| {
            let falls = self.store.falls((x, y)).expect("read the falls of the world");
            falls.into_iter().map(move |f| ([x as f64 * wide + f.at[0] as f64, y as f64 * wide + f.at[1] as f64], f))
        }).collect()
    }

    /// (Of worlds whose heights are drawn as they are: the water has to fit them. Until format 6 rivers were told in another way.)
    pub fn has_rivers(&self) -> bool {
        self.about.format > 5 && RIVERS.load(Relaxed)
    }

    /// The rivers near a box of the map (m from its south-west corner), if there are any, for cells `cell` m wide.
    pub fn rivers(&self, lo: [f64; 2], hi: [f64; 2], cell: f32) -> Option<rivers::Rivers> {
        self.has_rivers().then(|| self.rivers.near(self, lo, hi, cell)).filter(|rivers| rivers.any())
    }

    /// The sandy coast in such a box, if there is any.
    pub(super) fn coast_near(&self, lo: [f64; 2], hi: [f64; 2]) -> Option<coast::Coast> {
        if self.has_rivers() { self.coast.near(self, lo, hi) } else { None }
    }

    /// How high `side` by `side` of the finest cells are over the sea (m), row by row to the north: below 0 only where the sea is. None: there is none.
    pub(super) fn coast_cells(&self, first: [i64; 2], side: usize) -> Option<Vec<f32>> {
        let level = self.about.finest;
        let water = self.cells(Layer::Water, level, first, [side; 2]);
        if !water.values.contains(&0) {
            return None;
        }
        let (ground, ice) = (self.cells(Layer::Height, level, first, [side; 2]), self.cells(Layer::Ice, level, first, [side; 2]));
        Some((0..side * side).map(|k| {
            let high = (ground.values[k] + ice.values[k]) as f32 * STEP;
            if water.values[k] == 0 { high } else { high.max(0.01) }
        }).collect())
    }

    /// How much of the land round one of the finest cells is sea (0 to 1), within some 6 km. (Of the widest cells: narrow arms of the sea are none there.)
    pub(super) fn open_sea(&self, cell: [i64; 2]) -> f32 {
        const ROUND: i64 = 5;
        let first = cell.map(|v| (v >> (TOP - self.about.finest)) - ROUND);
        let side = 2 * ROUND as usize + 1;
        let water = self.cells(Layer::Water, TOP, first, [side; 2]);
        let ground = self.cells(Layer::Height, TOP, first, [side; 2]);
        water.values.iter().zip(&ground.values).filter(|&(&water, &ground)| water == 0 && ground < 0).count() as f32 / (side * side) as f32
    }

    /// How much of the coast at one of the finest cells may be sand, by what lives there.
    pub(super) fn sandy(&self, cell: [i64; 2]) -> f32 {
        let place = cell.map(|v| (v as f64 + 0.5) * (1i64 << self.about.finest) as f64 * 0.01);
        let of = self.land_at(place.map(|v| (v * 100.0) as i64 >> ATLAS));
        let kind = match self.about.biomes[of as usize].name.as_str() {
            "ice" | "glacier" | "sea ice" | "mangrove" | "swamp" | "salt flat" | "lava field" => 0.0,
            "tundra" | "wetland" | "moor and peat bog" => 0.35,
            _ => 1.0,
        };
        // (Some flat coasts have none.)
        kind * detail::ramp(0.85 + 2.2 * detail::smooth(self.about.seed as u64 ^ 0xC0A0, place, 1900.0))
    }

    /// The pools near such a box, if there are any. (The land of older worlds is not level enough for them.)
    fn pools_near(&self, lo: [f64; 2], hi: [f64; 2], cell: f32) -> Option<pools::Pools> {
        if self.has_rivers() { self.pools.near(self, lo, hi, cell) } else { None }
    }

    /// The land of a square of the map (m), and so far beyond it, for finding its pools. None: none are there.
    pub(super) fn wet_land(&self, corner: [f64; 2], wide: f64, beyond: f64) -> Option<WetLand<'_>> {
        let big = (1i64 << ATLAS) as f64 * 0.01;
        let first = corner.map(|v| ((v - detail::ASTRAY) / big - 0.5).floor() as i64);
        let last = corner.map(|v| ((v + wide + detail::ASTRAY) / big - 0.5).floor() as i64 + 1);
        if !(first[1]..=last[1]).any(|j| (first[0]..=last[0]).any(|i| self.lived()[self.land_at([i, j]) as usize].1.holds_water())) {
            return None;
        }
        let level = self.about.finest;
        let h = (1i64 << level) as f64 * 0.01;
        let first = corner.map(|v| ((v - beyond) / h).floor() as i64 - 1);
        let size = corner.map(|v| ((v + wide + beyond) / h).floor() as i64 + 2).into_iter().zip(first).map(|(l, f)| (l - f + 1) as usize).collect::<Vec<_>>();
        let size = [size[0], size[1]];
        let ice = self.cells(Layer::Ice, level, first, size);
        if ice.values.iter().any(|&depth| depth > 0) {
            return None;
        }
        let rivers = self.rivers(corner.map(|v| v - beyond), corner.map(|v| v + wide + beyond), 10.24);
        Some(WetLand { atlas: self, h, ground: self.cells(Layer::Height, level, first, size), water: self.near_water(level, first, size), rivers })
    }

    /// The rivers of some whole tiles.
    pub fn river_tiles(&self, level: u32, first: [i64; 2], size: [usize; 2]) -> Option<rivers::Rivers> {
        self.has_rivers().then(|| self.rivers.tiles(self, level, first, size)).filter(|rivers| rivers.any())
    }

    /// How high the river at a place stands (cm), if there is one, and how it runs (cm/s, x and z).
    pub fn river_at(&self, x: f64, z: f64) -> Option<(f64, [f32; 2])> {
        let place = self.on_map(x as i64, z as i64);
        let rivers = self.rivers(place, place, 0.01)?;
        let water = rivers.shape(place, f32::MIN / 2.0, f32::MIN, 0.01).water?;
        Some((self.level(water) as f64, rivers.runs(place).map(|v| -v * 100.0)))
    }

    /// How high in the game a height above the sea (m) stands (cm).
    pub fn level(&self, high: f32) -> f32 {
        self.stands(high / STEP)
    }

    /// The rivers of `surface`'s places.
    fn rivers_among(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Option<rivers::Rivers> {
        // (No river is as wide as two such cells.)
        if step > 6000 {
            return None;
        }
        self.rivers(self.on_map(x as i64 + (wide as i64 - 1) * step as i64, z as i64 + (high as i64 - 1) * step as i64), self.on_map(x as i64, z as i64), step as f32 * 0.01)
    }

    /// Where a place of the world is on the map (m from its south-west corner).
    pub fn on_map(&self, x: i64, z: i64) -> [f64; 2] {
        [(self.half[0] - x) as f64 * 0.01, (self.half[1] - z) as f64 * 0.01]
    }

    /// Where in the world a place of the map is (x and z, cm).
    pub(crate) fn from_map(&self, place: [f64; 2]) -> [f64; 2] {
        [self.half[0] as f64 - place[0] * 100.0, self.half[1] as f64 - place[1] * 100.0]
    }

    /// How high in the game a height of the store stands (cm).
    pub(crate) fn stands(&self, steps: f32) -> f32 {
        let up = steps * STEP;
        WATER + if self.true_heights() { up } else { tall(up) } * 100.0
    }

    /// Which of the finest cells a place of the world is in.
    pub fn cell_of(&self, at: DVec3) -> [i64; 2] {
        [self.half[0] - at.x.floor() as i64, self.half[1] - at.z.floor() as i64].map(|v| v >> self.about.finest)
    }

    /// How high the water of `side` by `side` cells stands, row by row to the north (`DRY`: there is none).
    pub fn water_cells(&self, level: u32, first: [i64; 2], side: usize) -> Vec<i32> {
        self.cells(Layer::Water, level, first, [side; 2]).values
    }

    /// Of `side` by `side` places `step` cm apart from `(x, z)` on, x first: how high the water stands over the sea (cm; `shore::NONE`: there is
    /// none), and how deep it is (m; below 0: how high the land is over it).
    pub(super) fn beds(&self, [x, z]: [i64; 2], step: i64, side: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let level = (step as u32).ilog2().clamp(self.about.finest, TOP);
        let cell = 1i64 << level;
        let [columns, rows] = [(self.half[0] - x), (self.half[1] - z)].map(|from| along(from, -step, side, cell));
        let ends = |places: &[(i64, f32)]| (places[places.len() - 1].0 - 1, places[0].0 + 1);
        let ((west, east), (south, north)) = (ends(&columns), ends(&rows));
        let size = [(east - west + 1) as usize, (north - south + 1) as usize];
        let [ground, water] = [Layer::Height, Layer::Water].map(|layer| self.cells(layer, level, [west, south], size));
        let (mut levels, mut deep) = (Vec::with_capacity(side * side), Vec::with_capacity(side * side));
        for &(j, g) in &rows {
            for &(i, f) in &columns {
                let (across, down) = (weights(f), weights(g));
                let lie: f32 = (0..9).map(|n| across[n % 3] * down[n / 3] * ground.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum();
                // (Its own cell's, or that of one beside, as the pieces reach half a cell further.)
                let own = water.at(i, j);
                let high = if own != DRY { own } else { (0..9).map(|n| water.at(i - 1 + n % 3, j - 1 + n / 3)).max().unwrap() };
                levels.push(if high == DRY { super::shore::NONE } else { self.stands(high as f32) - WATER });
                deep.push(if high == DRY { -60.0 } else { (high as f32 - lie) * STEP });
            }
        }
        // (How much the waves of the open water come in: where a river still runs its own surface lies over it, and they came up through that.)
        let mut open = vec![1.0f32; side * side];
        // (The rivers have dug their mouths into it. Without them waves broke in the middle of the water, where the shore of the tiles was.)
        let corner = |k: i64| [self.half[0] - x - k * step, self.half[1] - z - k * step].map(|v| v as f64 * 0.01);
        if let Some(rivers) = self.rivers(corner(side as i64), corner(0), step as f32 * 0.01) {
            for (k, deep) in deep.iter_mut().enumerate().filter(|(k, _)| levels[*k] != super::shore::NONE) {
                let place = self.on_map(x + (k % side) as i64 * step, z + (k / side) as i64 * step);
                if let Some((off, half)) = rivers.off(place).filter(|(off, _)| *off < 0.0) {
                    let into = (1.0 + off / half).clamp(0.0, 1.0);
                    open[k] = rivers.ends(place);
                    *deep = deep.max(world_store::streams::deep(half) * (1.0 - into * into));
                }
            }
        }
        (levels, deep, open)
    }

    /// The lakes and the sea in a box of the map (m).
    pub(super) fn still(&self, lo: [f64; 2], hi: [f64; 2], cell: f64) -> Still {
        let level = ((cell * 100.0) as u32).ilog2().clamp(self.about.finest, TOP);
        let first = lo.map(|v| ((v * 100.0) as i64 >> level) - 2);
        let size = [0, 1].map(|a| (((hi[a] * 100.0) as i64 >> level) + 3 - first[a]) as usize);
        Still { level, water: self.cells(Layer::Water, level, first, size) }
    }

    /// The water of the cells of a level from `first` to before `end`, half a cell wider all round.
    pub fn piece_of_water(&self, level: u32, first: [i64; 2], end: [i64; 2], high: i32) -> Piece {
        let half = 1i64 << (level - 1);
        // (East and north go the other way than x and z.)
        let corner = std::array::from_fn(|a| self.half[a] - (end[a] << level) - half);
        Piece { corner, wide: std::array::from_fn(|a| ((end[a] - first[a]) << level) + 2 * half), level: self.stands(high as f32) }
    }

    /// `size` cells from `first` on, and past the map's end open sea.
    pub(crate) fn cells(&self, layer: Layer, level: u32, first: [i64; 2], size: [usize; 2]) -> Cells {
        let began = Instant::now();
        let side = SIDE as i64;
        let past = match layer {
            Layer::Water | Layer::Bare | Layer::Mud => 0,
            _ => -1600,
        };
        let mut values = vec![past; size[0] * size[1]];
        let tiles = |axis: usize| first[axis].div_euclid(side)..=(first[axis] + size[axis] as i64 - 1).div_euclid(side);
        // (A disk that cannot be read is no land to go on with.)
        let read = self.store.area(layer, level, [tiles(0), tiles(1)]).expect("read the tiles of the world");
        for ((tx, ty), tile) in tiles(1).flat_map(|ty| tiles(0).map(move |tx| (tx, ty))).zip(read) {
            let Some(tile) = tile else { continue };
            // (The cells of it that are asked for.)
            let part = |axis: usize, t: i64| (t * side).max(first[axis])..((t + 1) * side).min(first[axis] + size[axis] as i64);
            let (columns, rows) = (part(0, tx), part(1, ty));
            for north in rows {
                let from = (north - ty * side) as usize * SIDE + (columns.start - tx * side) as usize;
                let to = (north - first[1]) as usize * size[0] + (columns.start - first[0]) as usize;
                let count = (columns.end - columns.start) as usize;
                values[to..to + count].copy_from_slice(&tile[from..from + count]);
            }
        }
        READING.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        Cells { first, wide: size[0], values }
    }

    /// The biomes for the shaders, a cell of 327.68 m to a texel, x first,
    /// then z as the world has them. Two pictures: that of the land, which goes on
    /// under the water, and that of the water, which goes on over the land.
    /// Each a little past the shore, for a border told finer than its cells.
    pub fn biomes(&self) -> [Vec<u8>; 2] {
        let [wide, high] = self.about.size;
        let cells = self.cells(Layer::Biome, ATLAS, [0, 0], [wide, high]);
        // (East and north the other way round: the last first.)
        let all: Vec<u8> = cells.values.iter().rev().map(|&b| b as u8).collect();
        let water: Vec<bool> = self.about.biomes.iter().map(|b| is_water(&b.name)).collect();
        [false, true].map(|wet| spread(&all, wide, |b| water[b as usize] == wet))
    }

    /// How muddy the water is in each cell of the biomes' pictures, 0 to 255. (Worlds from before that was told are all a little so.)
    pub fn mud(&self) -> Vec<u8> {
        let [wide, high] = self.about.size;
        if self.about.format < 3 {
            return vec![50; wide * high];
        }
        self.cells(Layer::Mud, ATLAS, [0, 0], [wide, high]).values.iter().rev().map(|&v| v.clamp(0, 255) as u8).collect()
    }

    /// What the rock looks like in each cell of the biomes' pictures: one of `rocks::LOOKS`, and its climate.
    pub fn faces(&self) -> Vec<u8> {
        let [wide, high] = self.about.size;
        let rocks = self.cells(Layer::Rock, ATLAS, [0, 0], [wide, high]).values;
        let seed = self.about.seed as u64;
        let cell = (1i64 << ATLAS) as f64 * 0.01;
        let mut looks = vec![0; rocks.len()];
        // (East and north the other way round: the last first.)
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let part = looks.len().div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (k, part_of) in looks.chunks_mut(part).enumerate() {
                let rocks = &rocks;
                scope.spawn(move || {
                    for (m, look_of) in part_of.iter_mut().enumerate() {
                        let n = rocks.len() - 1 - (k * part + m);
                        let (i, j) = (n % wide, n / wide);
                        let climate = self.climate([i as i64, j as i64]);
                        let place = [i, j].map(|k| (k as f64 + 0.5) * cell);
                        // (A young volcano is of one dark lava, whatever colour the old ones of its country have rusted to.)
                        let lava = matches!(rocks[n], 1 | 2 | 24) && self.about.volcanoes.iter().any(|v| (v.at[0] - place[0]).hypot(v.at[1] - place[1]) < YOUNG);
                        let look = if lava { rocks::FRESH } else { rocks::look_at(seed, rocks[n], climate, place) };
                        *look_of = rocks::packed(look, climate);
                    }
                });
            }
        });
        looks
    }

    /// The biome of a cell of 328 m. (That of water is that of the land beside.)
    fn land_at(&self, [i, j]: [i64; 2]) -> u8 {
        let [wide, high] = self.about.size;
        let lands = self.lands.get_or_init(|| {
            let [land, _] = self.biomes();
            land.into_iter().rev().collect()
        });
        lands[j.clamp(0, high as i64 - 1) as usize * wide + i.clamp(0, wide as i64 - 1) as usize]
    }

    /// The climate of a cell of 328 m.
    fn climate(&self, cell: [i64; 2]) -> Climate {
        self.lived()[self.land_at(cell) as usize].0
    }

    /// The pools round a place, as pieces of the mesh that rivers have (`pools::Read::mesh`).
    pub fn pools(&self, eye: DVec3, origin: DVec3, out: &mut Vec<rivers::Corner>) {
        if self.has_rivers() && SMALL.load(Relaxed) {
            self.pools.mesh(self, eye, origin, out);
        }
    }

    /// Each biome's colour as light (linear, 0 to 1), and the material its ground shows.
    pub fn looks(&self) -> Vec<([f32; 3], u8)> {
        let linear = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
        // (The map tells reefs and kelp by the colour of what grows there: the water over them has its own.)
        let own = |b: &world_store::about::Biome| match b.name.as_str() {
            "coral reef" => [40, 140, 160],
            "kelp forest" => [25, 85, 95],
            _ => b.rgb,
        };
        self.about.biomes.iter().map(|b| (own(b).map(linear), shows(&b.name))).collect()
    }
}

/// How many cells past a shore a picture of biomes goes on (`Atlas::biomes`).
const PAST_SHORE: usize = 6;

/// `all`, rows `wide` long, with only the sorts `wanted`: where another is, that of a cell beside it, `PAST_SHORE` times over.
fn spread(all: &[u8], wide: usize, wanted: impl Fn(u8) -> bool) -> Vec<u8> {
    let mut out = all.to_vec();
    let mut have: Vec<bool> = all.iter().map(|&b| wanted(b)).collect();
    let mut edge: Vec<usize> = (0..out.len()).filter(|&c| have[c]).collect();
    for _ in 0..PAST_SHORE {
        let mut next = Vec::new();
        for &c in &edge {
            let (x, z) = (c % wide, c / wide);
            let beside = [(x > 0).then(|| c - 1), (x + 1 < wide).then(|| c + 1), (z > 0).then(|| c - wide), ((z + 1) * wide < out.len()).then(|| c + wide)];
            for d in beside.into_iter().flatten().filter(|&d| !have[d]).collect::<Vec<_>>() {
                (out[d], have[d]) = (out[c], true);
                next.push(d);
            }
        }
        edge = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_store::about::Biome;
    use world_store::tiles::{Region, Wide, to_steps};

    /// A map of a chunk of 256 atlas cells: ground that rises to the east and the north, under a sea to the west.
    fn made() -> (Atlas, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("atlas-{}", std::process::id()));
        let store = Store::open(&folder).unwrap();
        let (finest, wide, n) = (ATLAS - 1, 256, 512);
        let ground = |c: usize| to_steps((c % n) as f32 - 100.0 + 0.25 * (c / n) as f32);
        for (layer, value) in [(Layer::Height, &ground as &dyn Fn(usize) -> i32), (Layer::Water, &|c| if ground(c) < 0 { 0 } else { DRY }), (Layer::Ice, &|_| 0), (Layer::Biome, &|c| (ground(c) >= 0) as i32)] {
            let mut all = Wide::new(layer, wide, vec![0; wide * wide]);
            store.add(Region::new((0, 0), finest, n, (0..n * n).map(value).collect()), &mut all).unwrap();
            store.close(&all).unwrap();
        }
        let biome = |name: &str| Biome { name: name.into(), rgb: [255, 0, 0] };
        let about = About { format: 1, seed: 1, size: [wide, wide], finest, start: [0.0; 2], biomes: vec![biome("ocean"), biome("hot desert")], wonders: Vec::new(), volcanoes: Vec::new() };
        store.describe(&about).unwrap();
        let half = about.size.map(|cells| (cells as i64) << (ATLAS - 1));
        (Atlas { store, about, half, lands: OnceLock::new(), lived: OnceLock::new(), rivers: rivers::Read::default(), pools: pools::Read::default(), coast: coast::Read::default(), crags: crags::Read::default() }, folder)
    }

    /// Wherever water is drawn, the ground is over it before it ends: also where the cells beside are deep holes, or the last that have water are deep.
    #[test]
    fn still_water_ends_on_land() {
        let level = (40.0 / STEP) as i32;
        // (Water in a corner of the cells, with a cell of it alone on the other side.)
        let wet = |i: i64, j: i64| if i < 4 && j < 5 || (i, j) == (7, 6) { level } else { DRY };
        for (bed, land) in [(-150.0, 0.0), (36.0, 39.9), (39.0, 40.1), (-20.0, 90.0)] {
            let high = |i: i64, j: i64| if wet(i, j) != DRY { bed } else { land } / STEP;
            let at = |x: f32, y: f32| {
                let [(i, f), (j, g)] = [x, y].map(|v| (v.floor() as i64, v - v.floor()));
                let (across, down) = (weights(f), weights(g));
                let ground = (0..9).map(|n| across[n % 3] * down[n / 3] * high(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3)).sum();
                let ground = held(across, down, ground, || 0.3, |n| wet(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3));
                let (i, j) = (i - (f < 0.5) as i64, j - (g < 0.5) as i64);
                let water = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(di, dj)| wet(i + di, j + dj)).into_iter().max().unwrap();
                (ground * STEP, water != DRY && water as f32 > ground)
            };
            let fine = 0.02;
            for (x, y) in (0..550).flat_map(|x| (0..550).map(move |y| (x as f32 * fine, y as f32 * fine))) {
                let (here, water) = at(x, y);
                for (next, other) in [at(x + fine, y), at(x, y + fine)] {
                    if water != other {
                        // (The step from one place to the next is 0.8 m, on a slope of 70 degrees at the worst.)
                        assert!(here.min(next) > 37.0 && here.max(next) >= 39.99, "at {x} {y} the water ends over ground at {here} and {next} (bed {bed}, land {land})");
                    }
                    // (Of cells 41 m wide. Deep in the water it may be a wall.)
                    assert!(here.max(next) < 25.0 || (here - next).abs() < 24.0 * (bed - land).abs().max(40.0) / 40.0 * fine * 4.0, "a step at {x} {y}: {here} {next}");
                }
            }
        }
    }

    #[test]
    fn the_ground_is_the_store_s_the_right_way_round() {
        let (atlas, folder) = made();
        let cell = 1i32 << atlas.about.finest;
        // The height the land was given at a place, `k` finest cells east and north of the corner.
        let given = |east: f64, north: f64| WATER as f64 + 100.0 * tall((east - 0.5 - 100.0 + 0.25 * (north - 0.5)) as f32) as f64;
        let at = |east: f64, north: f64| {
            let p = atlas.place([east, north].map(|v| v * cell as f64 / 100.0));
            (p.x as i32, p.z as i32)
        };
        // East is -x, north is -z.
        assert!(at(300.0, 100.0).0 < at(200.0, 100.0).0 && at(200.0, 300.0).1 < at(200.0, 100.0).1);
        for step in [1, 64, cell, 2 * cell] {
            // (On a slope that is the same everywhere every level says the same, but for what is rounded.)
            for (k, s) in atlas.surface(at(300.0, 200.0), step, 5, 7).iter().enumerate() {
                let gone = [k % 5, k / 5].map(|n| n as f64 * step as f64 / cell as f64);
                let want = given(300.0 - gone[0], 200.0 - gone[1]);
                assert!(s.water.is_none() && (s.height as f64 - want).abs() < 30.0, "cells of {step}: {} for {want}", s.height);
            }
        }
        // The sea is level, and goes on past the map's end.
        for (x, z) in [at(40.0, 40.0), at(-900.0, 100.0), at(100.0, 2000.0)] {
            let s = atlas.surface((x, z), 1, 1, 1)[0];
            assert!(s.water == Some(WATER) && s.height < WATER);
        }
        // Its biomes: the last column of the map first, and the last row. (The sea is in the west of the first, 50 cells wide.) Each picture goes past the shore.
        let [land, water] = atlas.biomes().map(|all| all[255 * 256..].to_vec());
        assert_eq!((land[0], water[0], water[255], land[255]), (1, 1, 0, 0));
        assert_eq!((land.iter().filter(|&&b| b == 1).count(), water.iter().filter(|&&b| b == 0).count()), (206 + PAST_SHORE, 50 + PAST_SHORE));
        drop(atlas);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn mountains_are_taller_and_the_shore_stays() {
        assert_eq!([-900.0, 0.0].map(tall), [-900.0, 0.0]);
        assert!((4900.0..5100.0).contains(&tall(3320.0)) && tall(100.0) < 106.0);
        assert!((-10..4000).all(|z| tall(z as f32 + 1.0) >= tall(z as f32) + 0.99));
    }

    /// Two columns beside each other have the same ground along the side they share, or the land has a crack there.
    #[test]
    fn a_place_has_one_height_wherever_it_is_asked_from() {
        let mut seed = 7u32;
        let mut some = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 12) as i64
        };
        for cell in [4096i64, 16384] {
            for step in [1i64, 32, 4096] {
                let first = some() - 500_000;
                let (a, b) = (along(first, -step, 67, cell), along(first - 64 * step, -step, 67, cell));
                assert_eq!(a[64..], b[..3]);
            }
        }
        for f in [0.0, 0.25, 0.7] {
            assert!((weights(f).iter().sum::<f32>() - 1.0).abs() < 1e-6);
        }
    }

    /// By the water there is no small relief, and it comes back slowly from there on: at once, it was a wall.
    #[test]
    fn small_relief_comes_back_slowly_from_the_shore() {
        // The water of a row of cells ends in the third: from the middle of the first to that of the sixth, on low ground.
        let water = [Some(100), Some(100), Some(100), None, None, None, None].map(|high| high.unwrap_or(DRY));
        let near: Vec<i32> = (0..7usize).map(|i| (i.saturating_sub(1)..=(i + 1).min(6)).map(|i| water[i]).max().unwrap()).collect();
        let shore = |at: f32, ground: f32| off_shore(weights(at.fract()), weights(0.5), ground, |n| near[(at as usize + n % 3).saturating_sub(1).min(6)]);
        let mut before = shore(1.0, 104.0);
        for k in 0..=450 {
            let at = 1.0 + k as f32 * 0.01;
            let here = shore(at, 104.0);
            assert!((here - before).abs() < 0.02, "{before} then {here} at {at}");
            // (Water is drawn up to half a cell past the last that has some.)
            assert!(at > 3.5 || here < 0.07, "{here} at {at}");
            before = here;
        }
        assert!(before > 0.99 && shore(1.5, 100.0) == 0.0 && shore(1.5, 200.0) == 1.0);
    }
}
