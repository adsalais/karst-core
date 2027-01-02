//! What weather each place of a generated world is made for: how often it
//! rains there in July and in January, how clear its sky is otherwise,
//! whether it has storms, fog or dust, and how its mountains change that.
//!
//! All of it comes from what the world has: the latitude, the biomes (which
//! world-builder found from the rain and the warmth of the place) and the
//! heights. The map of it is made once, as the world is opened, and evened
//! out over some kilometres: no weather begins at the border of a biome.
//!
//! The seasons go by the latitude alone (`strength`). In the north they are
//! those of the year: warmth, snow, the length of the day, the colours of
//! plants. They fade towards the south, where a rainy season and a dry one
//! are left, which only the sky knows of.

use crate::world::atlas::Atlas;
use world_store::climate;
use world_store::tiles::{Layer, STEP, TOP};

/// How many cells of the store's widest tiles a cell of the map is across, and how wide that is (m).
const BY: usize = 2;
const CELL: f64 = (1u64 << TOP) as f64 * 0.01 * BY as f64;
/// Over how many cells each way what the biomes say is evened out, twice.
const EVENED: usize = 3;
/// Up the wind and down it so far (cells) the land is looked at for what it does to the air.
const RISES: f32 = 4.0;
const SHADOWS: [f32; 3] = [5.0, 9.0, 14.0];

/// The air of a place.
#[derive(Clone, Copy, Debug, Default)]
pub struct Air {
    /// Of the time, the share in which it rains, on average over the year, and how much more in July (less, below 0).
    pub rains: f32,
    pub turns: f32,
    /// How clear the sky is when it does not rain: 1 anything from blue to grey, 5 nearly always blue.
    pub clear: f32,
    /// How many thunderstorms, fogs and storms of dust it has, 0 to 1.
    pub storms: f32,
    pub fogs: f32,
    pub dust: f32,
    /// Colder than its latitude says (degrees): ice cools the air over it.
    pub cold: f32,
    /// How high the valleys lie there (m).
    pub floor: f32,
    /// What the relief does to the air: above 0 it is lifted and clouds form, below 0 it comes down dry behind a range.
    pub lift: f32,
}

const FIELDS: usize = 9;

impl Air {
    fn row(self) -> [f32; FIELDS] {
        [self.rains, self.turns, self.clear, self.storms, self.fogs, self.dust, self.cold, self.floor, self.lift]
    }

    fn of([rains, turns, clear, storms, fogs, dust, cold, floor, lift]: [f32; FIELDS]) -> Air {
        Air { rains, turns, clear, storms, fogs, dust, cold, floor, lift }
    }

    /// The share of the time in which it rains at that date.
    pub fn rain_in(&self, month: f32) -> f32 {
        (self.rains + self.turns * ((month - 6.9) / 12.0 * std::f32::consts::TAU).cos()).clamp(0.003, 0.85)
    }

    /// 0 in a desert, 1 where it rains a lot.
    pub fn humid(&self) -> f32 {
        (self.rains / 0.22).clamp(0.0, 1.0)
    }
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// From which latitude the year has seasons, and from which on in full.
pub const SEASONS: [f32; 2] = [24.0, 47.0];

/// How much the year's seasons are felt at a latitude: 0 in the tropics, 1 in the north.
pub fn strength(lat: f32) -> f32 {
    smoothstep(SEASONS[0], SEASONS[1], lat)
}

/// How much further the days of the far north go than those of the middle.
pub fn far_north(lat: f32) -> f32 {
    smoothstep(48.0, 68.0, lat)
}

/// 1 in mid-July, -1 in mid-January: the warmth comes some weeks after the sun.
fn warmest(month: f32) -> f32 {
    ((month - 6.4) / 12.0 * std::f32::consts::TAU).cos()
}

/// The mean temperature at sea level at that date.
pub fn sea_level(lat: f32, month: f32) -> f32 {
    // (More than what the biomes were found from, and in winter above all: the seasons are to be seen, and there is to be snow on the plains of the north.)
    let warm = warmest(month);
    let swing = if warm > 0.0 { 1.15 } else { 1.85 } * climate::swing(lat as f64) as f32 * strength(lat);
    climate::sea_level(lat as f64, 0.0) as f32 + swing * warm
}

/// How much colder it is `above` the sea (m).
pub fn cooler(lat: f32, above: f32) -> f32 {
    (climate::LAPSE * above as f64 + climate::relief_cooling(above as f64, lat as f64)) as f32
}

/// Toward where the wind goes at a latitude, in the world (x, z), 1 or less: the trades blow west,
/// the winds of the middle latitudes east, and between them there is hardly any.
/// (Those that world-builder let the rain fall by: the wet side of a range is the one it comes to.)
pub fn wind(lat: f32) -> [f32; 2] {
    let trades = 1.0 - smoothstep(24.0, 35.0, lat);
    let [x, z] = super::sea::WIND;
    // (x goes west and z south.)
    [x * trades - 0.96 * (1.0 - trades), z * trades - 0.28 * (1.0 - trades)]
}

/// The latitude of a place that is `north` of the southern edge (m), of a map that is `high` (m).
pub fn latitude(north: f64, high: f64) -> f32 {
    let lat = climate::latitude(north / high);
    // (The equator is no crease.)
    (lat * lat + 1.0).sqrt() as f32
}

/// The air over a biome: share of rain in July and in January, how clear, storms, fogs, dust, cold.
/// None: that of the land beside it, and of its latitude if there is none.
fn over(biome: &str) -> Option<[f32; 7]> {
    Some(match biome {
        //                                        July  Jan.  clear storm fog   dust  cold
        "ice" => [0.24, 0.30, 1.0, 0.0, 0.35, 0.0, 7.0],
        "glacier" => [0.28, 0.32, 1.0, 0.1, 0.35, 0.0, 3.0],
        "tundra" => [0.22, 0.24, 1.0, 0.05, 0.40, 0.0, 1.5],
        "taiga" => [0.26, 0.28, 1.0, 0.35, 0.35, 0.0, 0.0],
        "alpine" => [0.30, 0.32, 1.0, 0.55, 0.30, 0.0, 0.0],
        "temperate forest" => [0.22, 0.30, 1.1, 0.50, 0.40, 0.0, 0.0],
        "temperate rainforest" => [0.36, 0.50, 0.8, 0.20, 0.60, 0.0, 0.0],
        "giant tree forest" => [0.22, 0.42, 0.9, 0.10, 0.95, 0.0, 0.0],
        "moor and peat bog" => [0.34, 0.42, 0.8, 0.15, 0.80, 0.0, 0.0],
        "steppe" => [0.13, 0.09, 1.6, 0.55, 0.10, 0.15, 0.0],
        "cold desert" => [0.04, 0.03, 3.2, 0.15, 0.05, 0.45, 0.0],
        "mediterranean" => [0.02, 0.30, 1.6, 0.25, 0.15, 0.0, 0.0],
        "mediterranean scrub" => [0.01, 0.17, 2.0, 0.20, 0.10, 0.10, 0.0],
        "hot desert" => [0.012, 0.004, 5.0, 0.06, 0.0, 0.75, 0.0],
        "sand sea" => [0.008, 0.003, 5.5, 0.04, 0.0, 1.0, 0.0],
        "fog desert" => [0.004, 0.010, 1.8, 0.0, 1.0, 0.15, 0.0],
        "semi-desert" => [0.08, 0.008, 3.4, 0.40, 0.0, 0.50, 0.0],
        "salt flat" | "salt lake" | "pink lake" | "badlands" => [0.06, 0.02, 2.4, 0.30, 0.0, 0.40, 0.0],
        "savanna" => [0.38, 0.02, 1.5, 0.90, 0.05, 0.10, 0.0],
        "flooded grassland" => [0.30, 0.02, 1.5, 0.80, 0.20, 0.05, 0.0],
        "tropical dry forest" => [0.46, 0.05, 1.3, 0.85, 0.15, 0.0, 0.0],
        "lagoon dunes" => [0.46, 0.02, 1.6, 0.50, 0.10, 0.0, 0.0],
        "rainforest" => [0.52, 0.36, 0.8, 1.00, 0.45, 0.0, 0.0],
        "mangrove" => [0.46, 0.20, 1.0, 0.90, 0.30, 0.0, 0.0],
        "swamp" => [0.42, 0.24, 0.9, 0.80, 0.60, 0.0, 0.0],
        "cloud forest" => [0.50, 0.38, 0.6, 0.45, 1.00, 0.0, 0.0],
        "tropical high moor" => [0.40, 0.28, 0.7, 0.30, 0.85, 0.0, 0.0],
        "wetland" => [0.30, 0.32, 1.0, 0.45, 0.65, 0.0, 0.0],
        _ => return None,
    })
}

/// The fog that lies in banks over a biome: how much by day, how much before the sun is up, how thick it lies (m).
/// (0.2 is a veil that one sees kilometres through, 0.5 mist, and from 0.8 on one is in the thick of it. Most land has a veil at the most, and
/// only some countries have true fog as a habit: with more, it was everywhere.)
/// (`over` tells of the air for kilometres round. These stay with the land they belong to.)
fn banks(biome: &str) -> [f32; 3] {
    match biome {
        "wetland" => [0.05, 0.52, 16.0],
        "swamp" => [0.12, 0.60, 14.0],
        "moor and peat bog" => [0.20, 0.66, 26.0],
        "mangrove" => [0.03, 0.38, 12.0],
        "flooded grassland" => [0.00, 0.45, 11.0],
        "cloud forest" => [0.60, 0.80, 190.0],
        "tropical high moor" => [0.34, 0.60, 110.0],
        "fog desert" => [0.05, 0.95, 170.0],
        "giant tree forest" => [0.30, 0.78, 120.0],
        "temperate rainforest" => [0.10, 0.36, 60.0],
        "rainforest" => [0.04, 0.32, 40.0],
        "fertile valley" | "meltwater lake" => [0.0, 0.20, 12.0],
        "taiga" => [0.0, 0.17, 18.0],
        "temperate forest" => [0.0, 0.15, 16.0],
        "tundra" => [0.0, 0.14, 18.0],
        _ => [0.0; 3],
    }
}

/// The biomes of the sea.
const AT_SEA: [&str; 4] = ["ocean", "sea ice", "coral reef", "kelp forest"];

/// The air over open water, by the latitude: rain at the equator and in the middle of the north, hardly any between.
fn over_water(lat: f32) -> [f32; 7] {
    let near = |centre: f32, wide: f32| (-((lat - centre) / wide).powi(2)).exp();
    let (equator, north) = (near(0.0, 12.0), near(56.0, 18.0));
    let rains = 0.05 + 0.32 * equator + 0.24 * north;
    [rains + 0.12 * near(12.0, 8.0) - 0.05 * north, rains - 0.04 * near(12.0, 8.0) + 0.06 * north, 1.9 - 0.8 * equator - 0.9 * north, 0.85 * near(4.0, 16.0) + 0.1 * north, 0.15 + 0.5 * north, 0.0, 0.0]
}

/// The climates of a world.
pub struct Climate {
    /// None: one place, the lake of the land that is worked out.
    map: Option<Map>,
}

struct Map {
    wide: usize,
    /// How far the map goes to the north (m).
    north: f64,
    cells: Vec<[f32; FIELDS]>,
    /// The fog of each cell's own land (`banks`), and how high the ground lies that it gathers on (m).
    banks: Vec<[f32; 4]>,
    /// The highest land there may be round each cell, up to `NEAR` and `WIDE` cells away (km above the sea).
    peaks: Vec<[f32; 2]>,
}

/// How far round each cell the highest land is told, in cells (`Climate::peaks`).
const NEAR: usize = 2;
const WIDE: usize = 6;
/// How high peaks may be where the highest mean of 328 m is `top` (km): they stand over it, more among mountains, and nothing does over water.
/// (With 300 m more everywhere, the sea too was as good as land.)
fn peak(top: f32) -> f32 {
    if top <= 0.0 { 0.0 } else { top + (0.03 + 0.4 * top).min(0.3) }
}

/// The largest of the cells up to `reach` away, each way.
fn largest(cells: &[f32], wide: usize, reach: usize) -> Vec<f32> {
    let along = |from: &[f32], wide: usize| {
        let high = from.len() / wide;
        let mut out = vec![0.0; from.len()];
        for (y, row) in from.chunks_exact(wide).enumerate() {
            for x in 0..wide {
                out[x * high + y] = row[x.saturating_sub(reach)..(x + reach + 1).min(wide)].iter().copied().fold(f32::MIN, f32::max);
            }
        }
        out
    };
    along(&along(cells, wide), cells.len() / wide)
}

/// `cells`, each the mean of those round it up to `reach` away.
fn evened<const N: usize>(cells: &[[f32; N]], wide: usize, reach: usize) -> Vec<[f32; N]> {
    let along = |from: &[[f32; N]], wide: usize| {
        // (Row by row, and what comes out lies on its side: twice, and it is as it was.)
        let high = from.len() / wide;
        let mut out = vec![[0.0; N]; from.len()];
        for (y, row) in from.chunks_exact(wide).enumerate() {
            let at = |x: isize| &row[x.clamp(0, wide as isize - 1) as usize];
            let reach = reach as isize;
            let mut sum = [0.0f32; N];
            (-reach..=reach).for_each(|x| sum.iter_mut().zip(at(x)).for_each(|(s, v)| *s += v));
            for x in 0..wide as isize {
                out[x as usize * high + y] = sum.map(|s| s / (2 * reach + 1) as f32);
                sum.iter_mut().zip(at(x + reach + 1).iter().zip(at(x - reach))).for_each(|(s, (new, old))| *s += new - old);
            }
        }
        out
    };
    along(&along(cells, wide), cells.len() / wide)
}

/// The value at a place given in cells, straight between the four round it.
fn between<const N: usize>(cells: &[[f32; N]], wide: usize, [x, y]: [f32; 2]) -> [f32; N] {
    let high = cells.len() / wide;
    let (x, y) = ((x - 0.5).clamp(0.0, wide as f32 - 1.001), (y - 0.5).clamp(0.0, high as f32 - 1.001));
    let (i, j) = (x as usize, y as usize);
    let (f, g) = (x - i as f32, y - j as f32);
    let [a, b, c, d] = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(p, q)| &cells[(j + q).min(high - 1) * wide + (i + p).min(wide - 1)]);
    std::array::from_fn(|k| (a[k] + (b[k] - a[k]) * f) * (1.0 - g) + (c[k] + (d[k] - c[k]) * f) * g)
}

impl Climate {
    /// That of the old game's lake, the same everywhere.
    pub fn plain() -> Climate {
        Climate { map: None }
    }

    pub fn of(atlas: &Atlas) -> Climate {
        let size = atlas.about.size.map(|cells| cells >> (TOP - world_store::tiles::ATLAS));
        let [heights, biomes] = [Layer::Height, Layer::Biome].map(|layer| atlas.cells(layer, TOP, [0, 0], size).values);
        let names: Vec<&str> = atlas.about.biomes.iter().map(|b| b.name.as_str()).collect();
        let mut map = Map::new(size, &heights.iter().map(|&h| h as f32 * STEP).collect::<Vec<_>>(), &biomes, &names);
        // (The means of cells this wide know nothing of peaks: from those of 328 m.)
        let [ground, ice] = [Layer::Height, Layer::Ice].map(|layer| atlas.cells(layer, world_store::tiles::ATLAS, [0, 0], atlas.about.size).values);
        let by = BY << (TOP - world_store::tiles::ATLAS);
        let mut top = vec![0.0f32; map.cells.len()];
        for (row, (ground, ice)) in ground.chunks_exact(atlas.about.size[0]).zip(ice.chunks_exact(atlas.about.size[0])).enumerate() {
            for (x, (&ground, &ice)) in ground.iter().zip(ice).enumerate() {
                if let (true, Some(top)) = (x / by < map.wide, top.get_mut(row / by * map.wide + x / by)) {
                    *top = top.max((atlas.stands((ground + ice.max(0)) as f32) - crate::world::terrain::WATER) * 1e-5);
                }
            }
        }
        top.iter_mut().for_each(|top| *top = peak(*top));
        map.peaks = largest(&top, map.wide, NEAR).into_iter().zip(largest(&top, map.wide, WIDE)).map(|(near, wide)| [near, wide]).collect();
        Climate { map: Some(map) }
    }

    /// The latitude of a place of the map (m to the east and the north).
    pub fn latitude(&self, place: [f64; 2]) -> f32 {
        self.map.as_ref().map_or(48.0, |map| latitude(place[1], map.north))
    }

    /// The air there.
    pub fn air(&self, place: [f64; 2]) -> Air {
        match &self.map {
            None => Air { rains: 0.27, turns: -0.05, clear: 1.0, storms: 0.5, fogs: 0.4, ..Air::default() },
            Some(map) => Air::of(between(&map.cells, map.wide, place.map(|v| (v / CELL) as f32))),
        }
    }

    /// The fog that lies there by day and by night (0 to 1), how thick, and on what ground (m): `banks`.
    pub fn banks(&self, place: [f64; 2]) -> [f32; 4] {
        self.map.as_ref().map_or([0.0; 4], |map| between(&map.banks, map.wide, place.map(|v| (v / CELL) as f32)))
    }

    /// The highest that land can stand round a place, near it and further round (km above the sea): what is over that is in the open.
    pub fn peaks(&self, place: [f64; 2]) -> [f32; 2] {
        let Some(map) = &self.map else { return [100.0; 2] };
        let [x, y] = place.map(|v| (v / CELL).floor().max(0.0) as usize);
        map.peaks.get(y.min(map.cells.len() / map.wide - 1) * map.wide + x.min(map.wide - 1)).copied().unwrap_or([100.0; 2])
    }

    /// Whether the year goes by the climates of a map: not in the old game.
    pub fn is_mapped(&self) -> bool {
        self.map.is_some()
    }

    #[cfg(test)]
    pub fn made(size: [usize; 2], heights: &[f32], biomes: &[i32], names: &[&str]) -> Climate {
        Climate { map: Some(Map::new(size, heights, biomes, names)) }
    }
}

impl Map {
    /// `size`: cells of `TOP`, whose heights (m) and biomes these are.
    fn new(size: [usize; 2], heights: &[f32], biomes: &[i32], names: &[&str]) -> Map {
        let [wide, high] = size.map(|n| n / BY);
        let north = high as f64 * CELL;
        let lat = |y: usize| latitude((y as f64 + 0.5) * CELL, north);
        let known: Vec<Option<[f32; 7]>> = names.iter().map(|name| over(name)).collect();
        // What each cell's own land says, and how high it stands.
        let mut airs = Vec::with_capacity(wide * high);
        let mut ground = Vec::with_capacity(wide * high);
        for (x, y) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
            let of = |k: usize| (y * BY + k / BY) * size[0] + x * BY + k % BY;
            let count = (BY * BY) as f32;
            // (The last number: how much the cell counts. A lake, a beach or the green banks of a river in a desert have the air of the land round them.)
            let mut sum = [0.0f32; 8];
            for k in 0..BY * BY {
                let biome = biomes[of(k)].max(0) as usize;
                let (said, counts) = match known.get(biome).copied().flatten() {
                    Some(said) => (said, 1.0),
                    None => (over_water(lat(y)), if names.get(biome).is_none_or(|name| AT_SEA.contains(name)) { 0.6 } else { 0.004 }),
                };
                sum.iter_mut().zip(said).for_each(|(s, v)| *s += v * counts);
                sum[7] += counts;
            }
            airs.push(sum);
            ground.push([(0..BY * BY).map(|k| heights[of(k)].max(0.0)).sum::<f32>() / count]);
        }
        let airs = evened(&evened(&airs, wide, EVENED), wide, EVENED);
        let broad = evened(&evened(&ground, wide, 1), wide, 1);
        let fogs: Vec<[f32; 3]> = names.iter().map(|name| banks(name)).collect();
        let own: Vec<[f32; 5]> = (0..wide * high).map(|c| {
            let of = |k: usize| (c / wide * BY + k / BY) * size[0] + c % wide * BY + k % BY;
            let mut sum = [0.0f32; 5];
            let mut low = f32::MAX;
            for k in 0..BY * BY {
                let [day, night, thick] = fogs.get(biomes[of(k)].max(0) as usize).copied().unwrap_or_default();
                // (How thick it is counts by how much there is.)
                sum.iter_mut().zip([day, night, thick * night, night, 0.0]).for_each(|(s, v)| *s += v / (BY * BY) as f32);
                low = low.min(heights[of(k)].max(0.0));
            }
            // (Where it is thin it lies on the lowest ground. Thick, it drifts along the slopes.)
            let thin = 1.0 - smoothstep(30.0, 90.0, sum[2] / sum[3].max(1e-3));
            sum[4] = ground[c][0] + (low - ground[c][0]) * thin;
            sum
        }).collect();
        let banks = evened(&own, wide, 1).into_iter().zip(&own)
            // (Small marshes have as much of it as large ones.)
            .map(|([day, night, thick, all, _], own)| [(1.3 * day).min(0.75), (1.3 * night).min(0.95), (thick / all.max(1e-3)).max(10.0), own[4]]).collect();
        // The valleys: the lowest ground round each cell.
        let low: Vec<[f32; 1]> = (0..wide * high).map(|c| {
            let (x, y) = (c % wide, c / wide);
            let round = (y.saturating_sub(2)..(y + 3).min(high)).flat_map(|j| (x.saturating_sub(2)..(x + 3).min(wide)).map(move |i| j * wide + i));
            [round.map(|k| ground[k][0]).fold(f32::MAX, f32::min)]
        }).collect();
        let low = evened(&evened(&low, wide, EVENED), wide, EVENED);
        let lifts: Vec<[f32; 1]> = (0..wide * high).map(|c| {
            let at = [(c % wide) as f32 + 0.5, (c / wide) as f32 + 0.5];
            let to = wind(lat(c / wide));
            // (The world's x and z go west and south, the map east and north.)
            let down = |far: f32| between(&broad, wide, [at[0] - to[0] * far, at[1] - to[1] * far])[0];
            let here = broad[c][0];
            let rises = (0.5 * (down(RISES) + here) - down(-RISES)) / 700.0;
            let behind = SHADOWS.iter().map(|&far| down(-far)).fold(0.0, f32::max) - here;
            // (And whatever way the wind blows, a massif gathers clouds.)
            let stands = (here - low[c][0]) / 1800.0;
            [(rises.clamp(0.0, 1.0) + 0.35 * stands.clamp(0.0, 1.0) - 0.8 * ((behind - 150.0) / 1100.0).clamp(0.0, 1.0)).clamp(-1.0, 1.0)]
        }).collect();
        let lifts = evened(&evened(&lifts, wide, 1), wide, 1);
        let cells = (0..wide * high).map(|c| {
            let counts = airs[c][7];
            let [july, january, clear, storms, fogs, dust, cold, _] = airs[c].map(|v| v / counts);
            Air { rains: 0.5 * (july + january), turns: 0.5 * (july - january), clear, storms, fogs, dust, cold, floor: low[c][0], lift: lifts[c][0] }.row()
        }).collect();
        Map { wide, north, cells, banks, peaks: Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seasons_fade_out_towards_the_south() {
        let year = |lat: f32| (0..24).map(|k| sea_level(lat, k as f32 * 0.5)).fold((f32::MAX, f32::MIN), |(lo, hi), t| (lo.min(t), hi.max(t)));
        let (lo, hi) = year(10.0);
        assert!(hi - lo < 0.01, "in the tropics a month is as warm as the next: {lo} to {hi}");
        let (lo, hi) = year(60.0);
        assert!(lo < -4.0 && hi > 14.0, "in the north {lo} to {hi}");
        // Little by little: no two places a kilometre apart differ much, in any month.
        for k in 0..1258 {
            let [a, b] = [k, k + 1].map(|km| latitude(km as f64 * 1000.0, 1.258e6));
            for month in 0..12 {
                assert!((sea_level(a, month as f32) - sea_level(b, month as f32)).abs() < 0.12, "at {a}");
            }
        }
    }

    #[test]
    fn a_range_is_wet_on_one_side_and_dry_on_the_other() {
        let size = [128usize, 256];
        // A range from south to north in the middle of the map, at the trades' latitude and further north.
        let heights: Vec<f32> = (0..size[0] * size[1]).map(|c| 2500.0 * (1.0 - ((c % size[0]) as f32 - 64.0).abs() / 10.0).max(0.0)).collect();
        let climate = Climate::made(size, &heights, &vec![0; heights.len()], &["steppe"]);
        let map = climate.map.as_ref().unwrap();
        assert_eq!([map.wide, map.cells.len() / map.wide], [64, 128]);
        let lift = |east: f64, share: f64| climate.air([east * CELL, share * 128.0 * CELL]).lift;
        // (The trades come from the east, the winds of the north from the west.)
        assert!(lift(35.0, 0.25) > 0.3 && lift(24.0, 0.25) < -0.2, "{} {}", lift(35.0, 0.25), lift(24.0, 0.25));
        assert!(lift(29.0, 0.75) > 0.3 && lift(40.0, 0.75) < -0.2, "{} {}", lift(29.0, 0.75), lift(40.0, 0.75));
    }

    #[test]
    fn one_climate_goes_over_into_the_next() {
        let size = [128usize, 256];
        let biomes: Vec<i32> = (0..size[0] * size[1]).map(|c| (c % size[0] >= 64) as i32).collect();
        let climate = Climate::made(size, &vec![10.0; biomes.len()], &biomes, &["rainforest", "sand sea"]);
        let rains: Vec<f32> = (0..160).map(|km| climate.air([km as f64 * 1000.0, 3.0e5]).rains).collect();
        assert!(rains[10] > 0.4 && rains[150] < 0.02);
        assert!(rains.windows(2).all(|two| (two[0] - two[1]).abs() < 0.035), "{rains:?}");
    }

    #[test]
    fn dry_lands_have_dry_skies() {
        let rain = |name: &str, month: f32| {
            let [july, january, ..] = over(name).unwrap();
            Air { rains: 0.5 * (july + january), turns: 0.5 * (july - january), ..Air::default() }.rain_in(month)
        };
        assert!(rain("hot desert", 7.0) < 0.03 && rain("rainforest", 1.0) > 0.3);
        assert!(rain("savanna", 7.0) > 0.3 && rain("savanna", 1.0) < 0.05);
        assert!(rain("mediterranean", 7.0) < 0.05 && rain("mediterranean", 1.0) > 0.25);
        assert!(over("ocean").is_none() && over("lake").is_none());
    }

    #[test]
    fn a_marsh_has_its_own_fog() {
        let size = [64usize, 64];
        let biomes: Vec<i32> = (0..size[0] * size[1]).map(|c| (c % 64 >= 32) as i32).collect();
        let climate = Climate::made(size, &vec![30.0; biomes.len()], &biomes, &["steppe", "wetland"]);
        let [_, dry, ..] = climate.banks([6.0 * CELL, 16.0 * CELL]);
        let [day, night, thick, floor] = climate.banks([26.0 * CELL, 16.0 * CELL]);
        assert!(dry == 0.0 && night > 0.6 && day < night && floor == 30.0 && thick > 15.0, "{dry} {day} {night} {thick} {floor}");
    }

    #[test]
    fn the_highest_land_is_told_all_round() {
        let mut cells = vec![0.0; 20 * 9];
        cells[4 * 20 + 10] = 3.0;
        let round = largest(&cells, 20, 2);
        let told: Vec<usize> = (0..180).filter(|&c| round[c] == 3.0).collect();
        assert_eq!(told.len(), 25);
        assert_eq!((told[0], told[24]), (2 * 20 + 8, 6 * 20 + 12));
    }
}
