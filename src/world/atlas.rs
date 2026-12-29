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
//! Nothing read is kept: a tile is read again each time it is asked for.

use crate::world::detail;
use crate::world::rivers;
use crate::world::rocks::{self, Climate};
use crate::world::terrain::{GRASS, ROCK, SAND, SNOW, WATER, WATER_TOP};
use crate::world::water::Piece;
use glam::DVec3;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;
use world_store::about::About;
use world_store::streams::{self, Cell, FALLS, Fall};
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
}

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
    matches!(biome, "ocean" | "lake" | "sea ice" | "coral reef" | "salt lake" | "kelp forest" | "pink lake")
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
    Ok(ATLAS_THERE.get_or_init(|| Atlas { store, about, half, lands: OnceLock::new(), lived: OnceLock::new(), rivers: rivers::Read::default() }))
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

/// Some cells of one layer and level, whichever tiles they are in.
pub(super) struct Cells {
    first: [i64; 2],
    wide: usize,
    pub(super) values: Vec<i32>,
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
        let rivers = self.rivers_among((x, z), step, wide, high);
        let mut near = detail::Near::new(self.about.seed as u64, self.half);
        let mut out = Vec::with_capacity(wide * high);
        for (m, &(j, g)) in rows.iter().enumerate() {
            let down = weights(g);
            let three = [0, 1, 2].map(|k| (j - 1 - south) as usize + k);
            for (k, &(i, f)) in columns.iter().enumerate() {
                let ground: f32 = (0..3).map(|n| down[n] * across[three[n]][k]).sum();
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
                let ground = if small {
                    let per = STEP / (cell as f32 * 0.01);
                    let rise = [(0..3).map(|n| down[n] * leans[three[n]][k]).sum::<f32>() * per, (0..3).map(|n| lean(g)[n] * across[three[n]][k]).sum::<f32>() * per];
                    let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                    let shore = match &near_water {
                        Some(water) => {
                            let (i, j) = (columns[k].0 - 1, rows[m].0 - 1);
                            bare_of_ice * off_shore(weights(columns[k].1), weights(g), ground, |n| water.at(i + n as i64 % 3, j + n as i64 / 3))
                        }
                        None => bare_of_ice,
                    };
                    let mut way = ways[m * wide + k];
                    if let Some(rivers) = rivers.as_ref().filter(|_| way.holds_water()) {
                        way.drained = rivers.say(place);
                    }
                    let slope = (rise[0] * rise[0] + rise[1] * rise[1]).sqrt();
                    let stands = detail::outcrop(self.about.seed as u64, place, slope, ground * STEP, way);
                    let bare = rock[m * wide + k].max(stands).max(detail::sheer(slope));
                    let split = if bare_of_ice < 1.0 && way.splits > 0.0 { (1.0 - bare_of_ice) * near.split(place, rise, way, step as f64 * 0.01) } else { 0.0 };
                    ground + (shore * (detail::STANDS * stands + near.at(place, rise, bare, ground * STEP, way, step as f64 * 0.01)) - split) / STEP
                } else {
                    ground
                };
                let (mut ground, mut river, mut of) = (ground, None, 0);
                // (A river goes on under a glacier: it was a black trench round the ice.)
                if let Some(rivers) = rivers.as_ref().filter(|_| bare_of_ice > 0.0) {
                    let lie = ground;
                    let shaped = rivers.shape(self.on_map(x as i64 + k as i64 * step as i64, z as i64 + m as i64 * step as i64), ground * STEP, if water == DRY { f32::MIN } else { water as f32 * STEP }, step as f32 * 0.01);
                    (ground, river, of) = (shaped.ground / STEP, shaped.water.map(|w| self.stands(w / STEP)), if shaped.rock { ROCK } else if shaped.bar { SAND } else { 0 });
                    if bare_of_ice < 1.0 {
                        ground = lie + (ground - lie) * bare_of_ice;
                        (river, of) = (river.filter(|&w| w > self.stands(ground)), 0);
                    }
                }
                out.push(Surface { height: self.stands(ground), water: river.into_iter().chain((water != DRY && water as f32 >= ground).then(|| self.stands(water as f32))).reduce(f32::max), of });
            }
        }
        out
    }

    /// Has the world mountains as high as they are to be drawn, and does it say where they are bare rock?
    pub fn true_heights(&self) -> bool {
        self.about.format > 1
    }

    /// The ground at each of these places (x, z and how far round it counts, cm), which should be near each other: its tiles are read once for all.
    pub fn spots(&self, places: &[(i32, i32, i32)]) -> Vec<Spot> {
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
            (lie * STEP, rise, slope, bare.max(stands), stands, if covered { 0.0 } else { shore }, covered)
        };
        let mut near = detail::Near::new(seed, self.half);
        of.iter().zip(places).map(|(&[east, north], &(_, _, round))| {
            let place = [east as f64 * 0.01, north as f64 * 0.01];
            let way = self.way_at(&rocks, place);
            let (_, rise, slope, bare, _, _, covered) = land([east, north], way);
            // What may have fallen here from above.
            let foot = UPHILL.iter().map(|&(far, much)| {
                let [up_east, up_north] = rise.map(|r| (r / slope.max(1e-3) * far * 100.0) as i64);
                let (_, _, slope, bare, ..) = land([east + up_east, north + up_north], way);
                much * detail::ramp((slope - 0.5) / 0.4) * detail::ramp((bare - 0.1) / 0.5)
            }).fold(0.0, f32::max);
            // The ground as it is drawn, under its middle and on four sides.
            let round = round.max(8) as i64;
            let (mut rapid, mut in_river) = (0.0f32, false);
            let heights = [[0, 0], [round, 0], [-round, 0], [0, round], [0, -round]].map(|[de, dn]| {
                let at = [east + de, north + dn];
                let (lie, rise, _, bare, stands, shore, _) = land(at, way);
                let place = at.map(|v| v as f64 * 0.01);
                let high = lie + if shore == 0.0 { 0.0 } else { shore * (detail::STANDS * stands + near.at(place, rise, bare, lie, way, 0.01)) };
                let Some(rivers) = &rivers else { return high };
                let shaped = rivers.shape(place, high, f32::MIN, 0.01);
                rapid = rapid.max(shaped.rocky);
                in_river |= shaped.water.is_some();
                shaped.ground
            });
            let (low, top) = heights.iter().fold((f32::MAX, f32::MIN), |(low, top), &h| (low.min(h), top.max(h)));
            let off = detail::astray(seed, place);
            let rock = [0, 1].map(|a| ((place[a] + off[a]) * 100.0) as i64 >> ATLAS);
            Spot {
                height: WATER + if self.true_heights() { low } else { tall(low) } * 100.0,
                slope: slope.max((top - low) / (round as f32 * 0.02)),
                bare,
                foot,
                rock: rocks.at(rock[0], rock[1]),
                patch: detail::patch(seed, place),
                stony: rocks::stony(&self.about.biomes[self.land_at([0, 1].map(|a| (place[a] * 100.0) as i64 >> ATLAS)) as usize].name),
                covered: covered || in_river && rapid < 0.3,
                rapid,
            }
        }).collect()
    }

    /// How the rock wears at a place (m from the map's south-west corner): `rocks` are the cells round it.
    fn way_at(&self, rocks: &Cells, place: [f64; 2]) -> detail::Way {
        let off = detail::astray(self.about.seed as u64, place);
        let at = [0, 1].map(|a| (place[a] + off[a]) / ((1i64 << ATLAS) as f64 * 0.01) - 0.5);
        let (i, f) = (at.map(|v| v.floor() as i64), at.map(|v| (v - v.floor()) as f32));
        let mut way = detail::Way::NONE;
        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let much = (if di == 1 { f[0] } else { 1.0 - f[0] }) * (if dj == 1 { f[1] } else { 1.0 - f[1] });
            way = way.and(&self.way_of(rocks, [i[0] + di, i[1] + dj]), much);
        }
        way
    }

    fn way_of(&self, rocks: &Cells, cell: [i64; 2]) -> detail::Way {
        self.wears(rocks.at(cell[0], cell[1]), self.land_at(cell))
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
        let cells = || (first[1]..=last[1]).flat_map(|j| (first[0]..=last[0]).map(move |i| [i, j]));
        let biome = self.land_at(first);
        let one = (rocks.values.iter().all(|&rock| rock == rocks.values[0]) && cells().all(|cell| self.land_at(cell) == biome)).then(|| self.wears(rocks.values[0], biome));
        (0..wide * high).map(|n| one.unwrap_or_else(|| self.way_at(&rocks, place(n % wide, n / wide)))).collect()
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
    /// tiles are too wide for (`detail::outcrop`), how many stones have fallen there from a face above, how hollow it is (0.5: neither
    /// a hollow nor a crest) and how near to water, in height.
    pub fn ground(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<[f32; 4]> {
        let bare = self.told_bare((x, z), step, wide, high);
        if !SMALL.load(Relaxed) {
            return bare.into_iter().map(|bare| [bare, 0.0, 0.5, 0.0]).collect();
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
        let ways = self.ways((x, z), step, wide, high);
        let per = STEP / (cell as f32 * 0.01);
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let sum = |(i, across): (i64, [f32; 3]), (j, down): (i64, [f32; 3])| (0..9).map(|n| across[n % 3] * down[n / 3] * ground.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum::<f32>();
        let rise = |(i, f): (i64, f32), (j, g): (i64, f32)| [sum((i, lean(f)), (j, weights(g))) * per, sum((i, weights(f)), (j, lean(g))) * per];
        // A place so many cells further.
        let moved = |(i, f): (i64, f32), by: f32| {
            let at = f + by;
            (i + at.floor() as i64, at - at.floor())
        };
        let mut out: Vec<[f32; 4]> = bare.into_iter().map(|bare| [bare, 0.0, 0.5, 0.0]).collect();
        for (m, &row) in rows.iter().enumerate() {
            for (k, &column) in columns.iter().enumerate() {
                let way = ways[m * wide + k];
                let up = rise(column, row);
                let slope = (up[0] * up[0] + up[1] * up[1]).sqrt();
                let lie = sum((column.0, weights(column.1)), (row.0, weights(row.1)));
                let [bare, fallen, hollow, wet] = &mut out[m * wide + k];
                *bare = bare.max(detail::sheer(slope));
                if way.outcrop > 0.0 {
                    *bare = bare.max(if level > self.about.finest {
                        detail::outcrops(slope, way)
                    } else {
                        let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                        detail::outcrop(self.about.seed as u64, place, slope, lie * STEP, way)
                    });
                }
                // Stones come to rest where it is less steep than some 38 degrees, under what is steeper.
                let rests = detail::ramp((slope - 0.16) / 0.3) * (1.0 - detail::ramp((slope - 0.72) / 0.25));
                if rests > 0.0 {
                    let above = [1.3, 2.8].map(|far| {
                        let by = up.map(|up| up / slope * far);
                        let above = rise(moved(column, by[0]), moved(row, by[1]));
                        detail::ramp(((above[0] * above[0] + above[1] * above[1]).sqrt() - 0.62) / 0.42)
                    });
                    *fallen = rests * above[0].max(0.8 * above[1]);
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

    /// (Of worlds whose heights are drawn as they are: the water has to fit them. Until format 4 rivers were told in another way.)
    pub fn has_rivers(&self) -> bool {
        self.about.format > 3 && RIVERS.load(Relaxed)
    }

    /// The rivers near a box of the map (m from its south-west corner), if there are any, for cells `cell` m wide.
    pub fn rivers(&self, lo: [f64; 2], hi: [f64; 2], cell: f32) -> Option<rivers::Rivers> {
        self.has_rivers().then(|| self.rivers.near(self, lo, hi, cell)).filter(|rivers| rivers.any())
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

    /// How high in the game a height of the store stands (cm).
    fn stands(&self, steps: f32) -> f32 {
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

    /// The water of the cells of a level from `first` to before `end`, half a cell wider all round.
    pub fn piece_of_water(&self, level: u32, first: [i64; 2], end: [i64; 2], high: i32) -> Piece {
        let half = 1i64 << (level - 1);
        // (East and north go the other way than x and z.)
        let corner = std::array::from_fn(|a| self.half[a] - (end[a] << level) - half);
        Piece { corner, wide: std::array::from_fn(|a| ((end[a] - first[a]) << level) + 2 * half), level: self.stands(high as f32) }
    }

    /// `size` cells from `first` on, and past the map's end open sea.
    pub(super) fn cells(&self, layer: Layer, level: u32, first: [i64; 2], size: [usize; 2]) -> Cells {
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
                    for (m, look) in part_of.iter_mut().enumerate() {
                        let n = rocks.len() - 1 - (k * part + m);
                        let (i, j) = (n % wide, n / wide);
                        let climate = self.climate([i as i64, j as i64]);
                        let place = [i, j].map(|k| (k as f64 + 0.5) * cell);
                        *look = rocks::packed(rocks::look_at(seed, rocks[n], climate, place), climate);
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

    /// The still water of wet land round a place (`detail::pools`), as pieces of the mesh that rivers have, from `origin`: four corners each, with a speed of 0 and, as their share, how deep the pool is against `detail::DAMP`.
    pub fn still(&self, eye: DVec3, origin: DVec3, out: &mut Vec<rivers::Corner>) {
        // How far (cells of the finest level), and how many pieces a cell has along each side.
        const REACH: i64 = 36;
        const PARTS: i64 = 8;
        if !self.has_rivers() || !SMALL.load(Relaxed) {
            return;
        }
        let level = self.about.finest;
        let h = (1i64 << level) as f64 * 0.01;
        let middle = self.on_map(eye.x as i64, eye.z as i64).map(|v| (v / h).floor() as i64);
        let first = middle.map(|v| v - REACH - 1);
        let size = [2 * REACH as usize + 3; 2];
        let (ground, water) = (self.cells(Layer::Height, level, first, size), self.near_water(level, first, size));
        let wide = (1i64 << ATLAS) as f64 * 0.01;
        let rock_first = first.map(|v| ((v as f64 * h - detail::ASTRAY) / wide - 0.5).floor() as i64 - 1);
        let rock_size = [((size[0] as f64 * h + 2.0 * detail::ASTRAY) / wide) as usize + 5; 2];
        // (Most lands have none at all.)
        let wet = |cell: [i64; 2]| { let habit = &self.lived()[self.land_at(cell) as usize].1; habit.holds_water() };
        if !(0..rock_size[0] * rock_size[1]).any(|k| wet([rock_first[0] + (k % rock_size[0]) as i64, rock_first[1] + (k / rock_size[0]) as i64])) {
            return;
        }
        let rocks = self.cells(Layer::Rock, ATLAS, rock_first, rock_size);
        let seed = self.about.seed as u64;
        // The land at a place, so many parts into a cell: how high (m), and how much it rises for each metre.
        let lie = |[i, j]: [i64; 2], into: [f32; 2]| {
            let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
            let sum = |across: [f32; 3], down: [f32; 3]| (0..9).map(|n| across[n % 3] * down[n / 3] * ground.at(i - 1 + n as i64 % 3, j - 1 + n as i64 / 3) as f32).sum::<f32>() * STEP;
            let [f, g] = into;
            let rise = [sum(lean(f), weights(g)), sum(weights(f), lean(g))].map(|v| v / h as f32);
            (sum(weights(f), weights(g)), (rise[0] * rise[0] + rise[1] * rise[1]).sqrt())
        };
        for n in 0..(2 * REACH + 1) * (2 * REACH + 1) {
            let off = [n % (2 * REACH + 1) - REACH, n / (2 * REACH + 1) - REACH];
            let cell = [middle[0] + off[0], middle[1] + off[1]];
            if off[0] * off[0] + off[1] * off[1] > REACH * REACH || lie(cell, [0.5; 2]).1 > 0.11 {
                continue;
            }
            let place = |into: [f32; 2]| [0, 1].map(|a| (cell[a] as f64 + into[a] as f64) * h);
            let way = self.way_at(&rocks, place([0.5; 2]));
            if !way.holds_water() {
                continue;
            }
            // (Where a river runs its own water is drawn.)
            let rivers = self.rivers(place([0.0; 2]), place([1.0; 2]), 0.01);
            // At each corner how high the water stands (m), and how deep the pool is there.
            const ALONG: usize = PARTS as usize + 1;
            const FINE: usize = 2 * PARTS as usize + 1;
            // (Looked at twice as finely, and each corner has the deepest place round it: creeks are narrower than a piece, and were rows of puddles.)
            let deep: Vec<f32> = (0..FINE * FINE).map(|k| {
                let into = [k % FINE, k / FINE].map(|v| v as f32 / (2 * PARTS) as f32);
                let (high, lies) = lie(cell, into);
                // (None by a lake or a river, as `surface` has it.)
                let shore = water.as_ref().map_or(1.0, |w| off_shore(weights(into[0]), weights(into[1]), high / STEP, |n| w.at(cell[0] - 1 + n as i64 % 3, cell[1] - 1 + n as i64 / 3)));
                let way = detail::Way { drained: rivers.as_ref().map_or(0.0, |r| r.say(place(into))), ..way };
                shore * detail::pools(seed, place(into), &way, lies)
            }).collect();
            if deep.iter().all(|&deep| deep < 0.3 * detail::DAMP) {
                continue;
            }
            let mut corners = [([0.0f32; 2], 0.0f32, 0.0f32); ALONG * ALONG];
            for (k, corner) in corners.iter_mut().enumerate() {
                let into = [k % ALONG, k / ALONG].map(|v| v as f32 / PARTS as f32);
                let (x, y) = (2 * (k % ALONG), 2 * (k / ALONG));
                let round = (y.saturating_sub(1)..=(y + 1).min(FINE - 1)).flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(FINE - 1)).map(move |x| y * FINE + x));
                *corner = (into, lie(cell, into).0 - detail::DAMP, round.map(|k| deep[k]).fold(0.0, f32::max));
            }
            for k in 0..(PARTS * PARTS) as usize {
                let first = k / PARTS as usize * ALONG + k % PARTS as usize;
                let four = [first, first + 1, first + ALONG, first + ALONG + 1].map(|k| corners[k]);
                if four.iter().all(|&(_, _, deep)| deep < 0.3 * detail::DAMP) {
                    continue;
                }
                for (into, high, deep) in four {
                    let p = self.place(place(into)) - origin;
                    out.push([p.x as f32, (self.level(high) as f64 - origin.y) as f32, p.z as f32, 1000.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, deep / detail::DAMP]);
                }
            }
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
        let about = About { format: 1, seed: 1, size: [wide, wide], finest, start: [0.0; 2], biomes: vec![biome("ocean"), biome("hot desert")], wonders: Vec::new() };
        store.describe(&about).unwrap();
        let half = about.size.map(|cells| (cells as i64) << (ATLAS - 1));
        (Atlas { store, about, half, lands: OnceLock::new(), lived: OnceLock::new(), rivers: rivers::Read::default() }, folder)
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
