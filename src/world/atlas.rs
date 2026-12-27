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
use crate::world::terrain::{GRASS, ROCK, SAND, SNOW, WATER, WATER_TOP};
use glam::DVec3;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;
use world_store::about::About;
use world_store::tiles::{ALL_BARE, ATLAS, DRY, Layer, STEP, SIDE, Store, TOP};

pub struct Atlas {
    store: Store,
    pub about: About,
    /// How far the map goes from its middle, to the east and the north (cm).
    half: [i64; 2],
}

/// The world, if it is a generated one.
static ATLAS_THERE: OnceLock<Atlas> = OnceLock::new();

/// How long the threads have been at making land, and of that how long at reading tiles (ns).
static MAKING: AtomicU64 = AtomicU64::new(0);
static READING: AtomicU64 = AtomicU64::new(0);

/// Whether the land has its small relief (detail.rs): `--flat` leaves it out, to compare.
pub static SMALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The surface at a place: how high it is (cm), and whether it is water.
#[derive(Clone, Copy)]
pub struct Surface {
    pub height: f32,
    pub water: bool,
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
    Ok(ATLAS_THERE.get_or_init(|| Atlas { store, about, half }))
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
struct Cells {
    first: [i64; 2],
    wide: usize,
    values: Vec<i32>,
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
        let (ground, ice, water) = (read(Layer::Height), read(Layer::Ice), read(Layer::Water));
        // Each row of cells at the columns' places first, then those rows at the rows' places.
        let across: Vec<Vec<f32>> = (south..=north).map(|j| {
            columns.iter().map(|&(i, f)| weights(f).iter().zip(i - 1..).map(|(w, i)| w * (ground.at(i, j) + ice.at(i, j)) as f32).sum()).collect()
        }).collect();
        // How the smooth surface leans, for the small relief (detail.rs) of rings with cells narrower than the finest tiles'.
        let small = SMALL.load(Relaxed) && (step as i64) < cell;
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let leans: Vec<Vec<f32>> = if small { (south..=north).map(|j| {
            columns.iter().map(|&(i, f)| lean(f).iter().zip(i - 1..).map(|(w, i)| w * (ground.at(i, j) + ice.at(i, j)) as f32).sum()).collect()
        }).collect() } else { Vec::new() };
        let rock = if small && self.true_heights() { self.bare((x, z), step, wide, high) } else { vec![0.5; wide * high] };
        let ways = if small { self.ways((x, z), step, wide, high) } else { Vec::new() };
        let icy = small && ice.values.iter().any(|&depth| depth > 0);
        let mut near = detail::Near::new(self.about.seed as u64);
        let mut out = Vec::with_capacity(wide * high);
        for (m, &(j, g)) in rows.iter().enumerate() {
            let down = weights(g);
            let three = [0, 1, 2].map(|k| (j - 1 - south) as usize + k);
            for (k, &(i, f)) in columns.iter().enumerate() {
                let ground: f32 = (0..3).map(|n| down[n] * across[three[n]][k]).sum();
                // (Water lies level: the highest of the four cells whose middles are round the place, and the ground says where it ends.)
                let (i, j) = (i - (f < 0.5) as i64, j - (g < 0.5) as i64);
                let water = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(di, dj)| water.at(i + di, j + dj)).into_iter().max().unwrap();
                let ground = if small {
                    let per = STEP / (cell as f32 * 0.01);
                    let rise = [(0..3).map(|n| down[n] * leans[three[n]][k]).sum::<f32>() * per, (0..3).map(|n| lean(g)[n] * across[three[n]][k]).sum::<f32>() * per];
                    let place = [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
                    // (Glaciers are smooth.)
                    let bare_of_ice = if icy {
                        let (across, down) = (weights(columns[k].1), weights(g));
                        let depth: f32 = (0..9).map(|n| across[n % 3] * down[n / 3] * ice.at(columns[k].0 - 1 + n as i64 % 3, rows[m].0 - 1 + n as i64 / 3).max(0) as f32).sum();
                        1.0 - (depth * STEP / 6.0).min(1.0)
                    } else {
                        1.0
                    };
                    // (No shore is moved.)
                    let shore = bare_of_ice * if water == DRY { 1.0 } else { ((ground - water as f32).abs() * STEP / 4.0).min(1.0) };
                    ground + shore * near.at(place, rise, rock[m * wide + k], ground * STEP, ways[m * wide + k], step as f64 * 0.01) / STEP
                } else {
                    ground
                };
                let wet = water != DRY && water as f32 >= ground;
                let up = if wet { water as f32 } else { ground } * STEP;
                out.push(Surface { height: WATER + if self.true_heights() { up } else { tall(up) } * 100.0, water: wet });
            }
        }
        out
    }

    /// Has the world mountains as high as they are to be drawn, and does it say where they are bare rock?
    pub fn true_heights(&self) -> bool {
        self.about.format > 1
    }

    /// How the rocks wear (`detail::Way`) over `wide` by `high` places, as `surface` takes them.
    fn ways(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<detail::Way> {
        let (seed, cell) = (self.about.seed as u64, (1i64 << ATLAS) as f64 * 0.01);
        let place = |k: usize, m: usize| [(self.half[0] - x as i64 - k as i64 * step as i64) as f64 * 0.01, (self.half[1] - z as i64 - m as i64 * step as i64) as f64 * 0.01];
        let ([west, south], [east, north]) = (place(wide - 1, high - 1), place(0, 0));
        let first = [west, south].map(|at| ((at - detail::ASTRAY) / cell - 0.5).floor() as i64);
        let last = [east, north].map(|at| ((at + detail::ASTRAY) / cell - 0.5).floor() as i64 + 1);
        let rocks = self.cells(Layer::Rock, ATLAS, first, [0, 1].map(|a| (last[a] - first[a] + 1) as usize));
        let one = rocks.values.iter().all(|&rock| rock == rocks.values[0]).then(|| detail::way(rocks.values[0]));
        (0..wide * high).map(|n| one.unwrap_or_else(|| {
            let place = place(n % wide, n / wide);
            let off = detail::astray(seed, place);
            let at = [0, 1].map(|a| (place[a] + off[a]) / cell - 0.5);
            let (i, f) = (at.map(|v| v.floor() as i64), at.map(|v| (v - v.floor()) as f32));
            let mut way = [0.0; 3];
            for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let much = (if di == 1 { f[0] } else { 1.0 - f[0] }) * (if dj == 1 { f[1] } else { 1.0 - f[1] });
                let its = detail::way(rocks.at(i[0] + di, i[1] + dj));
                way = [0, 1, 2].map(|a| way[a] + much * its[a]);
            }
            way
        })).collect()
    }

    /// How much of the ground is bare rock (0 to 1) over `wide` by `high` places, as `surface` takes them.
    pub fn bare(&self, (x, z): (i32, i32), step: i32, wide: usize, high: usize) -> Vec<f32> {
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

    /// The height at one place (cm).
    pub fn height(&self, x: i32, z: i32) -> f32 {
        timed(|| self.surface((x, z), 1, 1, 1))[0].height
    }

    /// `size` cells from `first` on, and past the map's end open sea.
    fn cells(&self, layer: Layer, level: u32, first: [i64; 2], size: [usize; 2]) -> Cells {
        let began = Instant::now();
        let side = SIDE as i64;
        let past = match layer {
            Layer::Water | Layer::Bare => 0,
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

    /// Each biome's colour as light (linear, 0 to 1), and the material its ground shows.
    pub fn looks(&self) -> Vec<([f32; 3], u8)> {
        let linear = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
        self.about.biomes.iter().map(|b| (b.rgb.map(linear), shows(&b.name))).collect()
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
        (Atlas { store, about, half }, folder)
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
                assert!(!s.water && (s.height as f64 - want).abs() < 30.0, "cells of {step}: {} for {want}", s.height);
            }
        }
        // The sea is level, and goes on past the map's end.
        for (x, z) in [at(40.0, 40.0), at(-900.0, 100.0), at(100.0, 2000.0)] {
            let s = atlas.surface((x, z), 1, 1, 1)[0];
            assert!(s.water && s.height == WATER);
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
}
