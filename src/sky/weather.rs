//! The weather: what the sky is doing, how warm it is, and what that has
//! left on the ground.
//!
//! One number says what the sky is doing at a place, from 0 (not a cloud) to
//! 1 (a thunderstorm). Everything the shaders draw follows from it through the
//! tables below: how much of the sky the clouds cover, their kind, how low
//! they hang, rain, haze, wind. It is a field over the map and over time
//! (`sky_over`): fronts some 50 to 100 km wide come and go, storms 20 km wide
//! grow in the afternoon, and how often they do is the place's own climate
//! (climate.rs). So the sky changes the way a real one does: fair-weather
//! cumulus thicken and join into a deck, the deck lowers and darkens, rain
//! sets in, and it is seen coming. The weather slider (or `--weather`) holds
//! the number, the same everywhere, where you put it.
//!
//! The shaders get the field as a small map round the camera (`map`): what
//! is over a place is the same from wherever it is looked at.
//!
//! The temperature is that of sea level: the latitude's and the season's,
//! warmer in the afternoon than before dawn (less so under cloud), cooler in
//! rain. It falls with height, in the old game ten times as fast as in truth:
//! its mountains are a tenth as high, and should still be cold on top.
//! Below freezing the rain is snow, which builds up, by height; above, it
//! melts again.
//!
//! Nothing here jumps: the field is smooth in space and time, and what is
//! turned by hand eases to where it is going, so the picture never changes
//! from one frame to the next except in a flash of lightning.

use super::climate::{self, Air, Climate, smoothstep};
use crate::world::atlas;
use glam::{DVec2, DVec3, Vec2, Vec3};
use std::sync::{Arc, OnceLock};

/// Degrees lost per cm of height: in a generated world, whose mountains are as high as real ones, the real rate.
pub fn lapse() -> f32 {
    if atlas::there().is_some() { world_store::climate::LAPSE as f32 * 0.01 } else { 0.0006 }
}
/// The snow on the ground is kept for this many heights above the lake.
pub const BANDS: usize = 16;
/// How far apart they are (cm).
pub fn band_cm() -> f32 {
    if atlas::there().is_some() { 40_000.0 } else { 3000.0 }
}
const MAX_SNOW_CM: f32 = 100.0;
/// One day of weather takes this many seconds, whether the clock runs or not.
pub const DAY_S: f64 = 480.0;

/// The clouds' outlines are read from one picture that repeats, laid three
/// times: how wide it is each time (cm), and how far turned. No two of them
/// come round together, so no cloud is seen again from however high. (Laid
/// twice and square to each other, 26 and 7 km wide, the sky from the air was
/// rows of the same clouds.)
///
/// The shader is not sent how far the clouds have drifted, to add to a
/// place in the world: a place 1000 km out is known to 8 cm, and a drift
/// can only be sent as far as some turn. It is sent where the camera is in
/// each of them, drift and all, worked out here in 64 bits.
pub const OUTLINES: [(f64, f64); 3] = [(4.13e6, 0.31), (1.57e6, 1.27), (0.613e6, 2.23)];
/// The size their billows repeat at (cm). The place in them is taken in ten of these: the smaller ones lie 3.1, 7.3 and 19 to one.
pub const CLOUD_TILE: f64 = 3.2e5;
/// And the streaks of the cirrus, which lie 0.35, 0.1 and 0.21 to one: a hundred of these.
pub const CIRRUS: f64 = 2.6e6;

/// The map of the sky round the camera: so many cells each way, and how wide one is (cm).
/// It comes round: a cell keeps its place in it as the camera goes on.
pub const MAP: usize = 64;
pub const MAP_CELL: f64 = 262_144.0;
/// So many of its rows are worked out in a frame.
const ROWS: usize = 8;

/// Rows of numbers that the shaders are told (`Globals::wx`).
pub const TOLD: usize = 20;
/// The maps of the sky (`Weather::map`): clouds, weather, the highest land, and the fog that lies in banks.
pub const LAYERS: usize = 4;
/// The pattern of these banks comes round after so many cm, and how many volcanoes are told.
const BANKS: f64 = 3.2e6;
const VOLCANOES: usize = 3;

/// The words `name` can give, in the order the display shader has them (hud.rs writes them for it).
pub const NAMES: [&str; 12] = ["CLEAR", "FAIR", "CLOUDY", "GREY", "SHOWER", "RAIN", "STORM", "SNOW", "FLURRY", "FOG", "BLIZZARD", "DUST"];

/// From what value of the weather number on it has each word, under a dry sky and then a wet one (`Weather::precip`, above 0.02).
pub const FAIR: f32 = 0.07;
pub const CLOUDY: f32 = 0.28;
pub const GREY: f32 = 0.55;
pub const RAIN: f32 = 0.607;
pub const STORM: f32 = 0.93;

/// What a value of the weather number means, as the readout and the clock show it.
pub fn name(w: f32, precip: f32, snowing: bool, fog: f32, dust: f32) -> &'static str {
    if precip > 0.02 {
        return match (snowing, w > STORM, precip > 0.55) {
            (true, true, _) => "BLIZZARD",
            (true, _, true) => "SNOW",
            (true, _, false) => "FLURRY",
            (false, true, _) => "STORM",
            (false, false, true) => "RAIN",
            (false, false, false) => "SHOWER",
        };
    }
    if dust > 0.35 {
        return "DUST";
    }
    if fog > 0.45 {
        return "FOG";
    }
    match w {
        w if w < FAIR => "CLEAR",
        w if w < CLOUDY => "FAIR",
        w if w < GREY => "CLOUDY",
        _ => "GREY",
    }
}

/// A value read off a table of (weather number, value) pairs, straight lines between them.
pub(super) fn table(w: f32, pts: &[(f32, f32)]) -> f32 {
    let mut prev = pts[0];
    for &p in pts {
        if w <= p.0 {
            let t = if p.0 > prev.0 { (w - prev.0) / (p.0 - prev.0) } else { 0.0 };
            return prev.1 + (p.1 - prev.1) * t;
        }
        prev = p;
    }
    prev.1
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How much of its fog a place has at that time of the year, about 0.25 to 1.15. In the north most in late autumn, with long nights over ground that is still warm and
/// wet, and least in early summer. In the south it comes with the rainy season. On a dry coast with cold water, in summer, when the land draws the air of the sea in.
fn fog_season(air: &Air, lat: f32, month: f32) -> f32 {
    let wave = |peak: f32| ((month - peak) / 12.0 * std::f32::consts::TAU).cos();
    let north = 0.70 + 0.45 * wave(10.5);
    let south = 0.35 + 0.75 * (air.rain_in(month) / (air.rains + air.turns.abs()).max(0.01)).clamp(0.0, 1.0);
    let coast = 0.80 + 0.25 * wave(7.3);
    mix(mix(south, north, climate::strength(lat)), coast, smoothstep(0.45, 0.15, air.humid()))
}

/// Smooth noise of one number, 0 to 1.
pub(super) fn noise1(x: f64, seed: u32) -> f32 {
    let i = x.floor();
    let f = (x - i) as f32;
    let h = |k: f64| {
        let mut v = (k as i64 as u32).wrapping_mul(747796405).wrapping_add(seed.wrapping_mul(2891336453));
        v = ((v >> ((v >> 28) + 4)) ^ v).wrapping_mul(277803737);
        ((v >> 22) ^ v) as f32 / u32::MAX as f32
    };
    let u = f * f * (3.0 - 2.0 * f);
    h(i) + (h(i + 1.0) - h(i)) * u
}

/// Smooth noise of a place and a time, 0 to 1.
fn noise3([x, y, t]: [f64; 3], seed: u32) -> f32 {
    let whole = [x, y, t].map(f64::floor);
    let [f, g, h] = [x - whole[0], y - whole[1], t - whole[2]].map(|v| v as f32).map(|v| v * v * v * (v * (v * 6.0 - 15.0) + 10.0));
    let [i, j, k] = whole.map(|v| v as i64 as u32);
    let corner = |a: u32, b: u32, c: u32| {
        let mut v = i.wrapping_add(a).wrapping_mul(0x8da6b343) ^ j.wrapping_add(b).wrapping_mul(0xd8163841) ^ k.wrapping_add(c).wrapping_mul(0xcb1ab31f) ^ seed.wrapping_mul(0x9e3779b9);
        v = (v ^ (v >> 15)).wrapping_mul(0x2c1b3c6d);
        v = (v ^ (v >> 12)).wrapping_mul(0x297a2d39);
        (v ^ (v >> 15)) as f32 / u32::MAX as f32
    };
    let row = |b, c| mix(corner(0, b, c), corner(1, b, c), f);
    mix(mix(row(0, 0), row(1, 0), g), mix(row(0, 1), row(1, 1), g), h)
}

/// A number for a place (km) and a time (days) that takes all values from 0 to 1 as often:
/// the shapes are some `size` km wide and last some `lasts` days.
fn chance([x, y]: [f64; 2], t: f64, size: f64, lasts: f64, seed: u32) -> f32 {
    let wide = noise3([x / size, y / size, t / lasts], seed);
    // (The second one turned: both square to the map, fronts lay along its sides.)
    let (c, s) = (0.788, 0.616);
    let small = noise3([(x * c - y * s) / size * 2.3, (x * s + y * c) / size * 2.3, t / lasts * 2.1 + 0.5], seed + 100);
    // (The sum of both lies round the middle as a bell does.)
    1.0 / (1.0 + (-(0.62 * wide + 0.38 * small - 0.5) * STEEP).exp())
}
const STEEP: f32 = 13.0;

/// What the sky does over a place.
#[derive(Clone, Copy, Debug)]
struct Over {
    /// Its number, 0 to 1.
    w: f32,
    air: Air,
    lat: f32,
    dust: f32,
    /// Whether what clouds there are are heaps (above 0) or lie in a sheet (below), and how much cirrus there is.
    heaps: f32,
    cirrus: f32,
}

/// The clouds there.
#[derive(Clone, Copy, Debug, Default)]
struct Clouds {
    cover: f32,
    kind: f32,
    /// How high their base is above the sea, and how thick the layer is (m).
    base: f32,
    depth: f32,
    dense: f32,
}

/// A stroke of lightning.
#[derive(Clone, Copy)]
struct Bolt {
    /// Where it meets the ground, world cm.
    pos: DVec3,
    age: f32,
    seed: u32,
    /// When its return strokes come (s after the first), and how bright.
    strokes: [(f32, f32); 3],
}

pub struct Weather {
    /// 0 clear ... 1 thunderstorm: what the sky is doing now where the camera is.
    pub now: f32,
    /// Where it has been put by hand (None: it wanders by itself).
    pub manual: Option<f32>,
    /// What it was last put to, and how much that counts against its own way: both ease.
    put: f32,
    by_hand: f32,
    /// Degrees added to the temperature by hand.
    pub temp_offset: f32,
    /// The weather's own clock, in days.
    clock: f64,
    /// The temperature there with nothing added by hand, that the season, the hour and the sky make it.
    natural: f32,
    /// Temperature at sea level now, degrees C.
    pub temp: f32,
    /// Snow lying at each height, cm (see `BANDS`).
    pub snow: [f32; BANDS],
    /// How far the lake has frozen over, 0 to 1.
    pub ice: f32,
    /// How wet the ground is, 0 to 1.
    pub wet: f32,
    /// How far the clouds have drifted, cm.
    drift: DVec2,
    bolt: Option<Bolt>,
    /// Seconds to the next stroke of lightning.
    next_bolt: f32,
    /// Brightness of the flash, held a few frames longer than the flash itself (for an anti-aliasing that blends frames).
    flash_tail: f32,
    rng: u32,
    month: f32,
    hour: Option<f32>,
    /// How far the banks of fog have drifted (cm).
    banks: DVec2,
    /// The month as the sky has it, which follows the calendar when that is turned by hand, and how much thunder the hour brews (`brewing`).
    sky_month: f32,
    brew: f32,
    /// Mist and fog now (eased), and how strongly the sun draws rays in the haze.
    mist: f32,
    fog: f32,
    rays: f32,
    /// Mist, fog and sun rays held at given strengths (for pictures: `--mist`, `--fog`, `--rays`).
    pub held: [Option<f32>; 3],
    /// (The snow slider) the snow kept at this depth (cm) at every height.
    pub snow_held: Option<f32>,
    climate: Arc<Climate>,
    /// Where the camera is on the world's map (m), and what the sky does over it.
    place: [f64; 2],
    here: Over,
    /// The map of the sky (`MAP`): cover, kind, base and depth (km) in the first half, density, rain, storm and dust in the other.
    map: Vec<[f32; 4]>,
    /// The cells it was worked out round, and the next of its rows to be worked out again.
    middle: Option<[i64; 2]>,
    row: usize,
}

/// Where a place of the world is on its map (m).
fn on_map(at: DVec3) -> [f64; 2] {
    atlas::there().map_or([0.0; 2], |atlas| atlas.on_map(at.x as i64, at.z as i64))
}

/// How much of a thunderstorm the hour builds: they belong to the afternoon, and are over by night.
fn brewing(hour: Option<f32>) -> f32 {
    hour.map_or(0.5, |h| smoothstep(11.5, 16.0, h) * (1.0 - smoothstep(19.5, 23.0, h)))
}

impl Weather {
    /// The weather as it would be at this time of year and day where the camera is, with the
    /// snow and ice that such a season leaves. `manual`, `temp`: held by hand.
    pub fn new(at: DVec3, month: f32, hour: Option<f32>, manual: Option<f32>, temp: Option<f32>) -> Weather {
        // (Worked out once for all who ask: the game makes its weather anew as it starts.)
        static MADE: OnceLock<Arc<Climate>> = OnceLock::new();
        Self::over(MADE.get_or_init(|| Arc::new(atlas::there().map_or_else(Climate::plain, Climate::of))).clone(), on_map(at), month, hour, manual, temp)
    }

    fn over(climate: Arc<Climate>, place: [f64; 2], month: f32, hour: Option<f32>, manual: Option<f32>, temp: Option<f32>) -> Weather {
        let mut w = Weather {
            now: 0.0,
            manual,
            put: manual.unwrap_or(0.0),
            by_hand: manual.is_some() as u32 as f32,
            temp_offset: 0.0,
            clock: 40.0 + month as f64 * 30.0,
            natural: 0.0,
            temp: 0.0,
            snow: [0.0; BANDS],
            ice: 0.0,
            wet: 0.0,
            drift: DVec2::ZERO,
            bolt: None,
            next_bolt: 4.0,
            flash_tail: 0.0,
            rng: 0x9E3779B9,
            month,
            sky_month: month,
            brew: brewing(hour),
            mist: 0.0,
            fog: 0.0,
            rays: 0.0,
            held: [None; 3],
            snow_held: None,
            here: Over { w: 0.0, air: climate.air(place), lat: climate.latitude(place), dust: 0.0, heaps: 0.0, cirrus: 0.0 },
            climate,
            place,
            map: vec![[0.0; 4]; LAYERS * MAP * MAP],
            hour,
            banks: DVec2::ZERO,
            middle: None,
            row: 0,
        };
        w.here = w.sky_over(place);
        w.now = w.here.w;
        w.natural = w.natural_temp(month, hour);
        w.temp = w.natural;
        if let Some(t) = temp {
            w.temp_offset = t - w.natural;
            w.temp = t;
        }
        // What the season has left: snow where the month's mean is below
        // freezing (or where it is freezing now, if the cold was asked for), ice likewise.
        let cold = w.mean_temp(month).min(w.temp);
        w.snow = std::array::from_fn(|i| w.settled_snow(cold - w.cooler(band_cm() * i as f32)));
        w.ice = Self::settled_ice(cold);
        w.wet = if w.precip() > 0.0 { 1.0 } else { 0.0 };
        (w.mist, w.fog) = w.haze_wanted(hour);
        w
    }

    /// The mean temperature of a month at sea level here. (In the old game that of its lake: -2 in January, 20 in July.)
    fn mean_temp(&self, month: f32) -> f32 {
        self.mean_at(self.here.lat, month) - self.here.air.cold
    }

    fn mean_at(&self, lat: f32, month: f32) -> f32 {
        if self.climate.is_mapped() { climate::sea_level(lat, month) } else { 9.0 + 11.0 * ((month - 6.3) / 12.0 * std::f32::consts::TAU).cos() }
    }

    /// How much colder it is at a height above the sea (cm).
    fn cooler(&self, above: f32) -> f32 {
        if self.climate.is_mapped() { climate::cooler(self.here.lat, above * 0.01) } else { lapse() * above }
    }

    /// The temperature at a height above the sea (cm).
    pub fn temp_at(&self, above: f32) -> f32 {
        self.temp - self.cooler(above)
    }

    /// How much the seasons are felt here.
    pub fn strength(&self) -> f32 {
        if self.climate.is_mapped() { climate::strength(self.here.lat) } else { 1.0 }
    }

    pub fn latitude(&self) -> f32 {
        self.here.lat
    }

    /// The share of the time in which it rains here in each month.
    pub fn rains(&self) -> [f32; 12] {
        std::array::from_fn(|k| self.here.air.rain_in(k as f32 + 0.5))
    }

    /// The snow a season with this mean temperature leaves lying, cm: little of it where little falls.
    fn settled_snow(&self, mean: f32) -> f32 {
        let falls = if self.climate.is_mapped() { 0.25 + 0.75 * self.here.air.humid() } else { 1.0 };
        ((-mean - 0.5) * 4.0 * falls).clamp(0.0, 70.0)
    }

    /// A spell of a few days, warmer or colder than the season.
    fn spell(&self) -> f32 {
        (noise1(self.clock / 3.1, 77) - 0.5) * mix(2.0, 6.0, self.strength())
    }

    /// The temperature at sea level without what was added by hand.
    fn natural_temp(&self, month: f32, hour: Option<f32>) -> f32 {
        // Clear days are warm and clear nights cold, most of all in a desert; under cloud the day is even.
        let dry = if self.climate.is_mapped() { 1.0 - self.here.air.humid() } else { 0.0 };
        let swing = hour.map_or(0.0, |h| (5.5 + 5.0 * dry - 4.0 * self.cover()) * ((h - 15.0) / 24.0 * std::f32::consts::TAU).cos());
        self.mean_temp(month) + swing + self.spell() - 2.5 * self.precip() - 2.0 * self.storm()
    }

    /// What the sky does over a place of the map (m), now.
    fn sky_over(&self, place: [f64; 2]) -> Over {
        let (air, lat) = (self.climate.air(place), self.climate.latitude(place));
        let strength = if self.climate.is_mapped() { climate::strength(lat) } else { 1.0 };
        let km = place.map(|v| v * 0.001);
        let t = self.clock;
        // 1 in late July, -1 in late January.
        let summer = ((self.sky_month - 6.8) / 12.0 * std::f32::consts::TAU).cos();
        // Fronts come through every day or two, more of them in the place's rainy
        // season. Where the air is lifted there is more cloud, in the lee of a range less.
        let rains = air.rain_in(self.sky_month);
        let front = chance(km, t, 95.0, 0.95, 1) + 0.16 * air.lift;
        let wet = (front - (1.0 - rains)) / rains.max(0.08);
        // (Up to 0.88, heavy rain or snow, and no more than a shower where it hardly ever rains.)
        let mut w = if wet > 0.0 {
            0.6 + 0.28 * smoothstep(0.0, 0.8, wet) * smoothstep(0.0, 0.12, rains)
        } else {
            // (By how far it is from the next rain, so the sky clouds over before it.)
            0.6 * (front / (1.0 - rains)).clamp(0.0, 1.0).powf(air.clear * mix(1.0, 1.25, strength * summer.max(0.0)))
        };
        // Warm wet air makes clouds of its own by day.
        let warm = air.humid() * smoothstep(10.0, 24.0, self.mean_at(lat, self.sky_month));
        w += 0.10 * warm * self.brew * (1.0 - smoothstep(0.2, 0.55, w));
        // Thunderstorms stand here and there, some 20 km wide: in the rainy season
        // of the tropics, in the summer of the north. None in the cold half of its year.
        let season = mix(rains / (air.rains + air.turns.abs() + 0.02), smoothstep(0.1, 0.8, summer), strength);
        let share = 0.16 * air.storms * season * (0.12 + 0.88 * self.brew);
        let cell = chance(km, t, 26.0, 0.30, 3);
        let thunder = if share > 0.002 { smoothstep(1.0 - 1.5 * share, 1.0 - 0.25 * share, cell) } else { 0.0 };
        // Winter has its own: the worst of the sky, which in the cold is a
        // blizzard (see `blizzard_at`). Once begun it lasts, night included.
        let raging = smoothstep(0.88, 0.93, chance(km, t, 170.0, 2.2, 12)) * smoothstep(0.2, 0.7, -summer) * strength * air.humid();
        w += (1.0 - w) * thunder.max(raging);
        // The wind of a dry front lifts the sand of a desert.
        let dust = air.dust * smoothstep(0.86, 0.96, chance(km, t, 120.0, 0.8, 21));
        let w = mix(w, self.put, self.by_hand);
        Over {
            w,
            air,
            lat,
            dust: dust * (1.0 - self.by_hand),
            heaps: chance(km, t, 210.0, 1.4, 31) - 0.5,
            cirrus: chance(km, t, 260.0, 1.1, 41),
        }
    }

    /// How much thunderheads the air makes there: warm and wet, 0 to 1.
    fn heat(&self, over: &Over) -> f32 {
        smoothstep(8.0, 25.0, self.mean_at(over.lat, self.sky_month)) * over.air.humid() * (0.4 + 0.6 * over.air.storms)
    }

    /// The clouds of such a sky.
    fn clouds(&self, over: &Over) -> Clouds {
        let w = over.w;
        // In fair weather the air has to rise far before it makes cloud where it is
        // dry, and little where it is wet. In rain they hang low everywhere.
        let fair = mix(2700.0, 850.0, over.air.humid());
        let base = mix(mix(fair, 650.0, smoothstep(0.32, 0.64, w)), 420.0, smoothstep(0.64, 0.8, w));
        let base = mix(base, 900.0, smoothstep(0.86, 1.0, w));
        let grown = mix(0.8 + 1.1 * self.heat(over), 1.0, smoothstep(0.45, 0.65, w));
        let depth = grown * table(w, &[(0.0, 500.0), (0.2, 900.0), (0.35, 1500.0), (0.5, 1200.0), (0.65, 1400.0), (0.8, 2800.0), (0.9, 4200.0), (1.0, 8500.0)]);
        // (Between fair and grey the sky of one day is all heaps, and of another a sheet with gaps.)
        let kind = table(w, &[(0.0, 0.5), (0.35, 0.55), (0.5, 0.36), (0.65, 0.12), (0.82, 0.18), (1.0, 1.0)]) + 0.5 * over.heaps * smoothstep(0.15, 0.3, w) * (1.0 - smoothstep(0.5, 0.65, w));
        // (The old game's mountains are a tenth as high as real ones, and its clouds lay a third as high.)
        let [low, thin] = if self.climate.is_mapped() { [1.0, 1.0] } else { [0.45, 0.5] };
        Clouds {
            cover: cover_of(w),
            kind: kind.clamp(0.0, 1.0),
            base: low * base + 0.92 * over.air.floor,
            depth: thin * depth,
            dense: table(w, &[(0.0, 0.8), (0.65, 1.0), (0.8, 1.4), (1.0, 1.9)]),
        }
    }

    /// (mist over the low ground, fog everywhere) that the hour and the weather call for.
    fn haze_wanted(&self, hour: Option<f32>) -> (f32, f32) {
        // Mist gathers over the low ground in the small hours of a clear, calm
        // night and burns off in the morning; more of it in the cold half of
        // the year, and after rain. Some days have none, some have fog. A coast
        // where cold water meets hot land has it nearly every morning, and a cloud forest at any hour.
        let fogs = self.here.air.fogs;
        let due = if self.climate.is_mapped() { fog_season(&self.here.air, self.here.lat, self.sky_month) * self.fog_weather(self.place, &self.here, 20.0) } else { 1.0 };
        let late = mix(if self.climate.is_mapped() { 6.3 } else { 7.5 }, 9.5, smoothstep(0.5, 1.0, fogs));
        let dawn = hour.map_or(0.0, |h| smoothstep(1.0, 5.5, h) * (1.0 - smoothstep(late, late + if self.climate.is_mapped() { 1.6 } else { 2.5 }, h)));
        let calm = 1.0 - smoothstep(0.3, 0.6, self.now);
        let cool = smoothstep(16.0, 6.0, self.temp).max(0.8 * smoothstep(0.5, 0.9, fogs));
        let today = noise1((self.clock + 0.25).floor(), 5);
        // (Where fog is no habit there is a veil on some mornings, and the whole of it once in a long while.)
        let habit = smoothstep(0.55, 0.95, fogs);
        let dry = if self.climate.is_mapped() { smoothstep(0.0, 0.3, fogs) } else { 1.0 };
        let mist = dry * dawn * calm * (0.25 + 0.75 * cool) * smoothstep(0.35, 0.95, today + 0.25 * self.wet) * if self.climate.is_mapped() { mix(0.45, 1.0, habit) } else { 1.0 };
        let from = if self.climate.is_mapped() { mix(0.96, 0.45, habit) } else { mix(0.95, 0.2, fogs) };
        let fog = dawn * calm * cool * smoothstep(from, from + 0.23, today) * 0.9;
        let hangs = 0.35 * smoothstep(0.75, 1.0, fogs) * smoothstep(0.2, 0.5, self.now) * dry;
        // (Half of it in the wrong season or weather, and hardly any when both are.)
        ((mist * due.min(1.0)).max(if self.climate.is_mapped() { 0.12 } else { 0.25 } * self.wet * cool * calm), (fog * smoothstep(0.35, 0.85, due)).max(hangs * due.min(1.0)))
    }

    /// How much what the sky does and did is such as makes fog there, about 0.3 to 1.2: most in a clear and calm night after a rainy day. `thick`: how thick it lies (m).
    fn fog_weather(&self, place: [f64; 2], over: &Over, thick: f32) -> f32 {
        // (What rained there half a day and a day before, by the same fronts.)
        let km = place.map(|v| v * 0.001);
        let rains = over.air.rain_in(self.sky_month);
        let wet = |ago: f64| smoothstep(-0.10, 0.10, chance(km, self.clock - ago, 95.0, 0.95, 1) + 0.16 * over.air.lift - (1.0 - rains));
        let damp = wet(0.35).max(0.7 * wet(0.8));
        // Low fog comes as the ground cools under an open sky. What lies high against mountains is cloud itself.
        let high = smoothstep(45.0, 110.0, thick);
        let open = mix(1.0 - 0.55 * smoothstep(0.35, 0.65, over.w), 0.75 + 0.35 * smoothstep(0.25, 0.6, over.w), high);
        // (A fog of the sea needs no rain.)
        let needs = over.air.humid() * (1.0 - 0.6 * high);
        let calm = 1.0 - 0.9 * smoothstep(0.78, 0.94, over.w);
        open * calm * mix(1.0, 0.6 + 0.65 * damp, needs)
    }

    /// The fog that lies in banks over a place: how much (0 to 1), and the ground it lies on and how thick it is (km).
    /// It gathers over wet ground as the day ends, is thickest before the sun is up and then goes, in the sun sooner than under cloud.
    fn bank_at(&self, place: [f64; 2], over: &Over) -> [f32; 4] {
        let [day, night, thick, floor] = self.climate.banks(place);
        if night <= 0.005 {
            return [0.0, floor * 0.001, 0.01, 0.0];
        }
        // How strong its habit is: a veil goes soon after the sun is up, true fog holds for the morning.
        let habit = smoothstep(0.35, 0.9, night);
        let late = mix(6.2, 8.6, habit) + 1.6 * smoothstep(0.7, 1.0, night) * smoothstep(40.0, 120.0, thick);
        let lasts = mix(1.3, 2.4, habit);
        let dark = self.hour.map_or(0.0, |h| (mix(0.25, 0.7, habit) * smoothstep(19.0, 23.0, h)).max(mix(0.25, 0.7, habit) + (1.0 - mix(0.25, 0.7, habit)) * smoothstep(1.0, 5.0, h)) * if h < 12.0 { 1.0 - smoothstep(late, late + lasts, h) } else { smoothstep(19.0, 23.0, h) });
        // Most days have a part of it, one in ten hardly any, and one in twenty all there can be: then it is thick where there is but a veil as a rule.
        let lot = chance(place.map(|v| v * 0.001), self.clock, 34.0, 0.45, 51);
        let due = fog_season(&over.air, over.lat, self.sky_month) * self.fog_weather(place, over, thick);
        let today = mix(0.30, 0.85, smoothstep(0.05, 0.75, lot));
        let rare = smoothstep(0.95, 0.99, lot) * smoothstep(0.02, 0.15, night) * smoothstep(0.4, 0.9, due);
        // (A grey sky keeps the sun off it.)
        let grey = smoothstep(0.35, 0.65, over.w);
        let much = mix(day * (1.0 + 0.5 * grey), night, dark) * (mix(today, 1.0, 0.6 * habit) * due).max(rare);
        let much = much.max(0.85 * rare * dark) * (1.0 - 0.6 * over.dust);
        let much = if self.held[0] == Some(0.0) { 0.0 } else { much };
        [much.clamp(0.0, 1.0), floor * 0.001, thick * 0.001 * mix(0.75, 1.25, today), 0.0]
    }

    /// How milky the air is in the distance: 1 over wet and warm land, -1 in a desert.
    fn milky(&self) -> f32 {
        if !self.climate.is_mapped() {
            return 0.0;
        }
        let warm = smoothstep(12.0, 24.0, self.mean_at(self.here.lat, self.sky_month));
        let humid = self.here.air.humid();
        humid * humid * warm - self.here.air.dust * (1.0 - humid)
    }

    /// The northern lights, 0 to 1: in the far north, on some nights and by the hour (the shaders know when it is dark).
    fn northern_lights(&self) -> f32 {
        if !self.climate.is_mapped() {
            return 0.0;
        }
        let tonight = smoothstep(0.30, 0.65, noise1((self.clock + 0.5).floor(), 63));
        smoothstep(53.0, 64.0, self.here.lat) * (0.25 + 0.75 * tonight) * (0.6 + 0.4 * noise1(self.clock * 40.0, 64))
    }

    /// Fireflies, 0 to 1: on warm and calm evenings, where the land is not dry.
    fn fireflies(&self) -> f32 {
        if !self.climate.is_mapped() {
            return 0.0;
        }
        let evening = self.hour.map_or(0.0, |h| smoothstep(19.8, 21.3, h).max(1.0 - smoothstep(1.0, 3.5, h)));
        evening * smoothstep(12.0, 18.0, self.temp) * smoothstep(0.25, 0.6, self.here.air.humid()) * (1.0 - smoothstep(0.45, 0.6, self.now))
    }

    /// The volcanoes that are nearest, two rows each: the floor of the crater from the eye and the radius of its rim (cm),
    /// then how high the rim is over that floor (cm) and how much it burns.
    fn volcanoes(&self, cam: DVec3) -> [[f32; 4]; 2 * VOLCANOES] {
        let mut out = [[0.0; 4]; 2 * VOLCANOES];
        let Some(atlas) = atlas::there() else { return out };
        let mut list: Vec<_> = atlas.about.volcanoes.iter().filter(|v| v.fire > 0.05).map(|v| (DVec2::from(v.at).distance(DVec2::from(self.place)), v)).filter(|(far, _)| *far < 74_000.0).collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (rows, (_, v)) in out.chunks_exact_mut(2).zip(list) {
            let [x, z] = atlas.from_map(v.at);
            let [floor, rim] = [v.floor, v.rim].map(|up| atlas.stands((up / world_store::tiles::STEP as f64) as f32) as f64);
            rows[0] = [(x - cam.x) as f32, (floor - cam.y) as f32, (z - cam.z) as f32, v.wide as f32 * 100.0];
            rows[1] = [(rim - floor) as f32, v.fire as f32, 0.0, 0.0];
        }
        out
    }

    /// The share of the sky the low clouds cover.
    pub fn cover(&self) -> f32 {
        cover_of(self.now)
    }
    /// Rain or snow, 0 to 1.
    pub fn precip(&self) -> f32 {
        precip_of(self.now)
    }
    /// How much of a blizzard it is where it is `t` degrees: the worst of
    /// the weather, in the frost. Driving snow, wind, and little to be seen.
    pub fn blizzard_at(&self, t: f32) -> f32 {
        smoothstep(0.88, 0.97, self.now) * smoothstep(0.5, -2.0, t)
    }
    fn storm(&self) -> f32 {
        smoothstep(0.86, 1.0, self.now)
    }
    /// The share of sunlight that gets through the clouds, on average.
    fn sun_mean(&self) -> f32 {
        1.0 - 0.96 * smoothstep(0.3, 0.95, self.cover())
    }
    /// Is it snow that falls at this height above the lake (cm)?
    pub fn snowing_at(&self, above_lake: f32) -> bool {
        self.temp_at(above_lake) < 0.5
    }
    pub fn fog(&self) -> f32 {
        self.fog.max(self.mist * 0.5)
    }

    fn rand(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(747796405).wrapping_add(2891336453);
        let v = ((self.rng >> ((self.rng >> 28) + 4)) ^ self.rng).wrapping_mul(277803737);
        ((v >> 22) ^ v) as f32 / u32::MAX as f32
    }

    /// Set the temperature at the lake by hand: from now on the natural one, shifted by the difference.
    /// The lake's ice follows at once, in any season, as it follows the
    /// calendar when that is turned by hand: left to itself it takes a
    /// minute at -8 degrees to close and more than three at -3, and one who
    /// had just pulled the cold down in July saw open water and no ice.
    ///
    /// (By the difference from `temp`, which is still on its way for some seconds after the date or the weather is
    /// changed, it went on by as much: 20 degrees asked for just after July was made January ended near 0.)
    pub fn set_temp(&mut self, t: f32) {
        self.temp_offset = t - self.natural;
        self.temp = t;
        self.ice = Self::settled_ice(t);
    }

    /// How far the lake is frozen once it has been this cold for long.
    fn settled_ice(cold: f32) -> f32 {
        ((-cold - 0.5) * 0.25).clamp(0.0, 1.0)
    }

    /// Move the weather on by `dt` seconds. `hour`: of the day, if the sun
    /// follows the clock; `sun_h`: the sine of the sun's height.
    pub fn update(&mut self, dt: f32, month: f32, hour: Option<f32>, sun_h: f32, cam: DVec3, yaw: f32) {
        self.update_at(on_map(cam), dt, month, hour, sun_h, cam, yaw);
    }

    #[allow(clippy::too_many_arguments)]
    fn update_at(&mut self, place: [f64; 2], dt: f32, month: f32, hour: Option<f32>, sun_h: f32, cam: DVec3, yaw: f32) {
        let dt = dt.clamp(0.0, 0.25);
        let eased = |tau: f32| 1.0 - (-dt / tau).exp();
        self.clock += dt as f64 / DAY_S;
        // What is put by hand comes in a few seconds. (From where the sky is, not from where it was last put.)
        if let Some(m) = self.manual {
            if self.by_hand < 0.01 {
                self.put = self.now;
            }
            self.put += (m - self.put) * eased(4.0);
        }
        self.by_hand += (self.manual.is_some() as u32 as f32 - self.by_hand) * eased(if self.manual.is_some() { 1.0 } else { 8.0 });
        self.hour = hour;
        self.sky_month += ((month - self.sky_month + 6.0).rem_euclid(12.0) - 6.0) * eased(4.0);
        self.brew += (brewing(hour) - self.brew) * eased(8.0);
        let went = DVec2::from(place).distance(DVec2::from(self.place));
        self.place = place;
        self.here = self.sky_over(place);
        self.now = self.here.w;
        self.natural = self.natural_temp(month, hour);
        // (Far away at once: the weather there is another.)
        let elsewhere = went > 20_000.0;
        self.temp += (self.natural + self.temp_offset - self.temp) * if elsewhere { 1.0 } else { eased(3.0) };
        let (mist, fog) = self.haze_wanted(hour);
        self.mist += (mist - self.mist) * if elsewhere { 1.0 } else { eased(8.0) };
        self.fog += (fog - self.fog) * if elsewhere { 1.0 } else { eased(8.0) };

        // The clouds go with the wind, faster in bad weather.
        let wind = 250.0 + 500.0 * self.now as f64 + 900.0 * self.storm() as f64; // cm/s
        self.drift -= DVec2::from(self.wind().map(|v| v as f64)) * wind * dt as f64;
        self.banks -= DVec2::from(self.wind().map(|v| v as f64)) * (70.0 + 0.15 * wind) * dt as f64;

        // Snow, by height: it builds up where it is freezing and something
        // falls, and melts where it is not (faster in rain).
        let precip = self.precip();
        let jump = (month - self.month + 6.0).rem_euclid(12.0) - 6.0;
        self.month = month;
        // When the calendar is turned by hand the snow follows the
        // season at once: there is no time for it to fall or melt. So it does as one goes to another country.
        let anew = (jump.abs() * 2.5 + if self.climate.is_mapped() { went as f32 / 15_000.0 } else { 0.0 }).min(1.0);
        let worst = smoothstep(0.88, 0.97, self.now);
        // (It melts by the warmth of the season and the spell. By that of the hour, on a day whose clock stands at noon, the snow line climbed for ever.)
        let melting = if self.climate.is_mapped() { self.mean_temp(month) + self.temp_offset + self.spell() } else { self.temp };
        for i in 0..BANDS {
            let up = self.cooler(band_cm() * i as f32);
            let t = self.temp - up;
            let as_snow = smoothstep(1.5, -0.5, t);
            let mut s = self.snow[i];
            // (Heavy snow lays 6 cm in a minute, a day of it half a metre; a
            // blizzard two and a half times that. It lies up to a metre deep.)
            s += precip * as_snow * 0.12 * (1.0 + 1.5 * worst * smoothstep(0.5, -2.0, t)) * dt;   // (a blizzard piles it up: `blizzard_at`)
            // It melts only above freezing: by the warmth, and faster in rain.
            // (Between 0 and -0.5 some of what falls is rain already; it
            // does not melt what lies there.)
            let thaws = melting - up;
            if thaws > 0.0 {
                s -= (thaws * 0.035 + precip * (1.0 - as_snow) * 0.2) * dt;
            }
            let settled = self.settled_snow(self.mean_temp(month) + self.temp_offset - up);
            s += (settled - s) * anew;
            self.snow[i] = s.clamp(0.0, MAX_SNOW_CM);
        }
        // The lake: a minute of hard frost closes it, a mild day opens it again.
        if self.temp < -0.5 {
            self.ice += (-self.temp - 0.5) * 0.0020 * dt;
        } else if self.temp > 0.5 {
            self.ice -= (self.temp - 0.5) * 0.0045 * dt;
        }
        self.ice += (Self::settled_ice(self.mean_temp(month) + self.temp_offset) - self.ice) * anew;
        self.ice = self.ice.clamp(0.0, 1.0);
        // The ground gets wet in rain and dries in half a minute or so, sooner in the sun.
        let rain = precip * smoothstep(-0.5, 1.5, self.temp);
        self.wet += rain * 0.22 * dt;
        self.wet -= (0.012 + 0.03 * sun_h.max(0.0) * self.sun_mean()) * dt * if rain > 0.0 { 0.0 } else { 1.0 };
        self.wet = if elsewhere { (rain > 0.0) as u32 as f32 } else { self.wet.clamp(0.0, 1.0) };

        // Rays of sun in the haze: a low sun, broken cloud, damp air. Rare.
        let broken = smoothstep(0.25, 0.42, self.cover()) * (1.0 - smoothstep(0.72, 0.9, self.cover()));
        let low = smoothstep(0.02, 0.12, sun_h) * (1.0 - smoothstep(0.45, 0.7, sun_h));
        let damp = smoothstep(0.2, 0.6, self.mist.max(self.wet * 0.8).max(noise1(self.clock * 5.0, 9) * 0.75));
        let rays = broken * low * damp;
        self.rays += (rays - self.rays) * eased(6.0);

        // Lightning.
        let storm = self.storm() * smoothstep(1.0, 4.0, self.temp);
        if let Some(b) = &mut self.bolt {
            b.age += dt;
            if b.age > 0.6 {
                self.bolt = None;
            }
        }
        if storm > 0.0 {
            self.next_bolt -= dt;
            if self.next_bolt <= 0.0 && self.bolt.is_none() {
                // Some are near and most are far; a little more often ahead of you, to be seen.
                let dist = 30000.0 + 500000.0 * (self.rand() as f64).powi(2);
                let az = if self.rand() < 0.5 { yaw as f64 + (self.rand() as f64 - 0.5) * 1.6 } else { self.rand() as f64 * std::f64::consts::TAU };
                let seed = (self.rand() * 65535.0) as u32;
                let strokes = [(0.0, 1.0), (0.07 + 0.08 * self.rand(), if self.rand() < 0.7 { 0.8 } else { 0.0 }), (0.22 + 0.1 * self.rand(), if self.rand() < 0.4 { 0.6 } else { 0.0 })];
                self.bolt = Some(Bolt { pos: cam + DVec3::new(az.sin() * dist, 0.0, az.cos() * dist), age: 0.0, seed, strokes });
                self.next_bolt = (2.0 + 22.0 * (1.0 - storm)) * (0.3 + 1.4 * self.rand());
            }
        } else {
            self.next_bolt = self.next_bolt.max(2.0);
        }
        self.flash_tail = (self.flash_tail - dt * 4.0).max(self.flash());

        self.hold();
        self.follow(cam);
    }

    /// Works out the map of the sky round the camera: some rows of it each frame, or all of it when it is far from where it was.
    /// (Whole, it takes under a millisecond; what it holds goes on so little in a second that the rows are never seen to follow each other.)
    fn follow(&mut self, cam: DVec3) {
        let middle = [cam.x, cam.z].map(|v| (v / MAP_CELL).round() as i64);
        let far = self.middle.is_none_or(|before| (0..2).any(|a| (middle[a] - before[a]).abs() > 2));
        // (Turned by hand the sky changes within seconds, everywhere at once.)
        let hurried = self.manual.is_some_and(|m| (m - self.put).abs() > 0.002) || (0.002..0.998).contains(&self.by_hand);
        let rows = if far || hurried { 0..MAP } else { self.row..(self.row + ROWS).min(MAP) };
        self.row = if rows.end == MAP { 0 } else { rows.end };
        self.middle = Some(middle);
        let half = MAP as i64 / 2;
        for (k, m) in rows.flat_map(|m| (0..MAP).map(move |k| (k, m))) {
            // The cell round the camera that has this place in the map.
            let cell = [(k as i64, middle[0]), (m as i64, middle[1])].map(|(at, middle)| middle - half + (at - middle + half).rem_euclid(MAP as i64));
            let at = cell.map(|c| (c as f64 + 0.5) * MAP_CELL);
            let over = self.sky_over(if self.climate.is_mapped() { on_map(DVec3::new(at[0], 0.0, at[1])) } else { at.map(|v| v * 0.01) });
            let clouds = self.clouds(&over);
            let c = m * MAP + k;
            self.map[c] = [clouds.cover, clouds.kind, clouds.base * 0.001, clouds.depth * 0.001];
            self.map[MAP * MAP + c] = [clouds.dense, precip_of(over.w), smoothstep(0.86, 1.0, over.w), over.dust];
            let [near, wide] = self.climate.peaks(on_map(DVec3::new(at[0], 0.0, at[1])));
            self.map[2 * MAP * MAP + c] = [near, wide, 0.0, 0.0];
            self.map[3 * MAP * MAP + c] = self.bank_at(on_map(DVec3::new(at[0], 0.0, at[1])), &over);
        }
    }

    /// The map of the sky (`MAP`), its pictures one after the other: clouds, weather, and the highest land.
    pub fn map(&self) -> &[[f32; 4]] {
        &self.map
    }

    /// Where the wind goes (x, z).
    fn wind(&self) -> [f32; 2] {
        if self.climate.is_mapped() { climate::wind(self.here.lat) } else { super::sea::WIND }
    }

    /// Mist, fog and sun rays are kept where they are held, if they are.
    pub fn hold(&mut self) {
        self.mist = self.held[0].unwrap_or(self.mist);
        self.fog = self.held[1].unwrap_or(self.fog);
        self.rays = self.held[2].unwrap_or(self.rays);
        if let Some(depth) = self.snow_held {
            self.snow = [depth; BANDS];
        }
    }

    /// The weather's own clock (days).
    pub fn days(&self) -> f64 {
        self.clock
    }

    /// How bright the lightning is this instant, 0 to 1.
    fn flash(&self) -> f32 {
        self.bolt.map_or(0.0, |b| b.strokes.iter().map(|&(at, gain)| if b.age >= at { gain * (-(b.age - at) / 0.05).exp() } else { 0.0 }).fold(0.0, f32::max))
    }

    /// For the shaders: rows of numbers (see `Globals::wx` in
    /// globals.wgsl for what each is), and the snow depth by height.
    pub fn uniforms(&self, cam: DVec3, water: f64) -> ([[f32; 4]; TOLD], [[f32; 4]; 4]) {
        // Where the camera is in the clouds' patterns: its place and their
        // drift, in each pattern's own turn (see `OUTLINES`).
        let eye = DVec2::new(cam.x, cam.z);
        let over = eye + self.drift;
        let outlines = OUTLINES.map(|(wide, turned)| {
            let (s, c) = turned.sin_cos();
            (DVec2::new(over.x * c - over.y * s, over.x * s + over.y * c) / wide).rem_euclid(DVec2::ONE).as_vec2()
        });
        let billows = over.rem_euclid(DVec2::splat(CLOUD_TILE * 10.0)).as_vec2();
        let cirrus = (eye + self.drift * 1.7).rem_euclid(DVec2::splat(CIRRUS * 100.0)).as_vec2();
        let map = eye.rem_euclid(DVec2::splat(MAP_CELL * MAP as f64)).as_vec2();
        let clouds = self.clouds(&self.here);
        let precip = self.precip();
        let bolt = self.bolt.map_or(Vec3::ZERO, |b| (b.pos - cam).as_vec3());
        let storm = self.storm();
        let blown = Vec2::from(self.wind()) * (0.08 + 0.25 * self.now + 0.5 * storm); // how far rain is blown sideways per cm of fall
        let mut snow = [[0.0; 4]; 4];
        for (i, s) in self.snow.iter().enumerate() {
            snow[i / 4][i % 4] = *s;
        }
        let above = (cam.y - water) as f32;
        let temp_here = self.temp_at(above);
        let dust = self.here.dust;
        // Over the clouds the sky is clear, whatever goes on under them.
        let under = 1.0 - smoothstep(clouds.base * 100.0, (clouds.base + 0.35 * clouds.depth) * 100.0, above);
        let precip = precip * under;
        let word = name(self.now, precip, self.snowing_at(above), self.fog(), dust);
        let blizzard = self.blizzard_at(temp_here) * under;
        let word = NAMES.iter().position(|n| *n == word).unwrap_or(0) as f32;
        // Between which heights there is any cloud, and whether it rains anywhere round.
        let (first, second) = self.map.split_at(MAP * MAP);
        let (low, high) = first.iter().fold((f32::MAX, 0.0f32), |(low, high), m| (low.min(m[2]), high.max(m[2] + m[3])));
        let raining = second[..MAP * MAP].iter().fold(0.0f32, |most, m| most.max(m[1]));
        // How much higher snow lies for each cm to the north: the sky there is colder than the one here.
        let north = if self.climate.is_mapped() { (self.mean_at(self.here.lat - 0.5, self.month) - self.mean_at(self.here.lat + 0.5, self.month)) * 80.0 / 1.258e8 / lapse() } else { 0.0 };
        let km = 1e5;
        // Between which heights there are banks of fog, and how much at the most.
        let (most, floor, top) = self.map[3 * MAP * MAP..].iter().filter(|m| m[0] > 0.004).fold((0.0f32, f32::MAX, 0.0f32), |(most, floor, top), m| (most.max(m[0]), floor.min(m[1]), top.max(m[1] + 2.2 * m[2])));
        let banks = (eye + self.banks).rem_euclid(DVec2::splat(BANKS)).as_vec2();
        let wind = Vec2::from(self.wind()).normalize_or(Vec2::X);
        let frost = smoothstep(-4.0, -14.0, temp_here);
        let v = self.volcanoes(cam);
        (
            [
                [self.cover() * under, precip, (self.fog + 0.1 * precip + 0.8 * blizzard).min(1.0), self.mist],
                [self.temp, self.wet, self.ice, self.flash()],
                [clouds.base * 100.0, clouds.depth * 100.0, low * km, high * km],
                [clouds.kind, clouds.dense, (1.4 * self.here.cirrus - 0.2).clamp(0.0, 1.0) * (1.0 - under * smoothstep(0.5, 0.7, self.now)), mix(1.0, self.sun_mean(), under)],
                // (A blizzard is white, not dark: the sky's storm gloom is taken off.)
                [bolt.x, storm * under * (1.0 - blizzard), bolt.z, self.bolt.map_or(-1.0, |b| b.seed as f32)],
                [blown.x, blown.y, self.rays, self.flash_tail],
                [self.now, word, blizzard, north],
                [outlines[0].x, outlines[0].y, outlines[1].x, outlines[1].y],
                [outlines[2].x, outlines[2].y, map.x, map.y],
                [billows.x, billows.y, cirrus.x, cirrus.y],
                [temp_here, dust, self.here.air.floor * 100.0, raining],
                [most, floor.min(1e3) * km, top * km, self.milky()],
                [frost, self.northern_lights(), frost.max(0.8 * smoothstep(0.35, 0.75, self.here.cirrus)) * (1.0 - smoothstep(0.35, 0.6, self.now)), self.fireflies()],
                [banks.x, banks.y, wind.x, wind.y],
                v[0], v[1], v[2], v[3], v[4], v[5],
            ],
            snow,
        )
    }
}

/// The share of the sky that low clouds cover in such a weather.
fn cover_of(w: f32) -> f32 {
    table(w, &[(0.0, 0.0), (0.15, 0.24), (0.35, 0.46), (0.5, 0.68), (0.65, 0.93), (0.8, 1.0), (1.0, 1.0)])
}

/// How much rain or snow falls.
fn precip_of(w: f32) -> f32 {
    table(w, &[(0.0, 0.0), (0.6, 0.0), (0.7, 0.3), (0.8, 0.6), (0.9, 0.85), (1.0, 1.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_run_between_their_ends() {
        assert_eq!(table(-1.0, &[(0.0, 2.0), (1.0, 4.0)]), 2.0);
        assert_eq!(table(0.5, &[(0.0, 2.0), (1.0, 4.0)]), 3.0);
        assert_eq!(table(2.0, &[(0.0, 2.0), (1.0, 4.0)]), 4.0);
    }

    /// A cold, wet spell lays snow and closes the lake; a warm one clears both. Nothing jumps on the way.
    #[test]
    fn the_lake_freezes_with_the_thermometer_in_any_season() {
        for month in [0.5f32, 3.5, 6.5, 9.5] {
            let mut w = Weather::new(DVec3::ZERO, month, Some(12.0), Some(0.1), None);
            w.set_temp(-8.0);
            assert!(w.ice == 1.0, "month {month}: at -8 the ice is {}", w.ice);
            // And it stays, while the cold is held.
            for _ in 0..600 {
                w.update(0.1, month, Some(12.0), 0.5, DVec3::ZERO, 0.0);
            }
            assert!(w.ice == 1.0, "month {month}: a minute later the ice is {}", w.ice);
            w.set_temp(6.0);
            assert!(w.ice == 0.0, "month {month}: at +6 the ice is {}", w.ice);
        }
    }

    /// Set just after the date is changed, while the temperature is still on its way to the new month's, it stays where it was put.
    #[test]
    fn a_temperature_set_after_the_date_stays() {
        let mut w = Weather::new(DVec3::ZERO, 6.5, Some(12.0), Some(0.1), None);
        w.update(0.1, 0.5, Some(12.0), 0.5, DVec3::ZERO, 0.0);
        w.set_temp(20.0);
        for _ in 0..300 {
            w.update(0.1, 0.5, Some(12.0), 0.5, DVec3::ZERO, 0.0);
        }
        assert!((w.temp - 20.0).abs() < 1.0, "half a minute later it is {}", w.temp);
    }

    #[test]
    fn snow_and_ice_come_and_go_gradually() {
        let mut w = Weather::new(DVec3::ZERO, 6.5, Some(12.0), Some(0.85), Some(-8.0));
        w.snow = [0.0; BANDS];
        w.ice = 0.0;
        let cam = DVec3::ZERO;
        let (mut last_snow, mut last_ice) = (0.0f32, 0.0f32);
        for _ in 0..(120 * 60) {
            w.update(1.0 / 60.0, 6.5, Some(12.0), 0.5, cam, 0.0);
            assert!(w.snow[0] - last_snow < 0.02 && w.ice - last_ice < 0.001, "a jump");
            (last_snow, last_ice) = (w.snow[0], w.ice);
        }
        assert!(w.snow[0] > 10.0 && w.ice > 0.5, "after two minutes of snow at -8: {} cm, ice {}", w.snow[0], w.ice);
        // Higher up it is colder: at least as much snow.
        assert!(w.snow[BANDS - 1] >= w.snow[0]);
        w.manual = Some(0.1);
        w.set_temp(14.0);
        for _ in 0..(180 * 60) {
            w.update(1.0 / 60.0, 6.5, Some(12.0), 0.5, cam, 0.0);
        }
        assert!(w.snow[0] == 0.0 && w.ice == 0.0, "after three mild minutes: {} cm, ice {}", w.snow[0], w.ice);
    }

    /// Lightning only in a storm, and the sky by itself stays within its range all year.
    #[test]
    fn the_sky_left_alone_stays_in_range() {
        for month in 0..12 {
            let mut w = Weather::new(DVec3::ZERO, month as f32, Some(9.0), None, None);
            for i in 0..(600 * 20) {
                let hour = (9.0 + i as f32 / 20.0 / 20.0) % 24.0;
                w.update(1.0 / 20.0, month as f32, Some(hour), 0.3, DVec3::ZERO, 0.0);
                assert!((0.0..=1.0).contains(&w.now) && w.temp > -40.0 && w.temp < 45.0);
                assert!(w.bolt.is_none() || w.now > 0.8);
            }
        }
    }

    /// A world of one biome, as wide as a real one.
    fn world_of(biome: &str) -> Climate {
        let size = [288usize, 480];
        Climate::made(size, &vec![50.0; size[0] * size[1]], &vec![0; size[0] * size[1]], &[biome])
    }

    /// Of many places and days at a share of the way north: how much of the time it rains, and the mean of the number.
    fn skies(biome: &str, north: f64, month: f32, hour: f32) -> (f32, f32) {
        let mut w = Weather::over(Arc::new(world_of(biome)), [1.0e5, north * 6.29e5], month, Some(hour), None, None);
        let (mut rain, mut sum) = (0, 0.0);
        for k in 0..6000 {
            w.clock = 40.0 + k as f64 * 0.37;
            let over = w.sky_over([(k % 7) as f64 * 5.0e4, north * 6.29e5]);
            assert!((0.0..=1.0).contains(&over.w), "{over:?}");
            rain += (precip_of(over.w) > 0.0) as i32;
            sum += over.w;
        }
        (rain as f32 / 6000.0, sum / 6000.0)
    }

    /// Mean fog of the banks before sunrise over many days.
    fn banks_of(biome: &str, north: f64, month: f32, which: impl Fn(&Over) -> bool) -> f32 {
        let mut w = Weather::over(Arc::new(world_of(biome)), [1.0e5, north * 6.29e5], month, Some(5.0), None, None);
        let (mut sum, mut count) = (0.0, 0);
        for k in 0..4000 {
            w.clock = 40.0 + k as f64 * 0.37;
            let place = [(k % 7) as f64 * 5.0e4, north * 6.29e5];
            let over = w.sky_over(place);
            if which(&over) {
                sum += w.bank_at(place, &over)[0];
                count += 1;
            }
        }
        sum / count.max(1) as f32
    }

    #[test]
    fn fog_has_its_season_and_its_weather() {
        let all = |_: &Over| true;
        let (autumn, summer) = (banks_of("wetland", 0.85, 10.5, all), banks_of("wetland", 0.85, 5.5, all));
        assert!(autumn > 1.7 * summer && summer > 0.02, "a marsh of the north: {autumn} and {summer}");
        let (warm, cold) = (banks_of("fog desert", 0.3, 7.3, all), banks_of("fog desert", 0.3, 1.3, all));
        assert!(warm > 1.2 * cold, "a fog desert: {warm} and {cold}");
        let (clear, storm) = (banks_of("wetland", 0.85, 10.5, |o| o.w < 0.3), banks_of("wetland", 0.85, 10.5, |o| o.w > 0.75));
        assert!(clear > 1.5 * storm, "clear {clear}, rain {storm}");
    }

    #[test]
    fn it_rains_as_often_as_the_climate_says() {
        for (biome, north, month, from, to) in [
            ("rainforest", 0.1, 7.0, 0.42, 0.72),
            ("savanna", 0.25, 7.0, 0.30, 0.55),
            ("savanna", 0.25, 1.0, 0.0, 0.06),
            ("hot desert", 0.4, 7.0, 0.0, 0.05),
            ("temperate forest", 0.65, 1.0, 0.22, 0.45),
            ("mediterranean", 0.5, 7.0, 0.0, 0.08),
            ("mediterranean", 0.5, 1.0, 0.2, 0.45),
        ] {
            let (rain, mean) = skies(biome, north, month, 12.0);
            println!("{biome} in month {month}: rain {rain:.3}, mean {mean:.3}");
            assert!((from..to).contains(&rain), "{biome} in month {month}: rain {rain:.3} of the time, mean {mean:.3}");
        }
        assert!(skies("hot desert", 0.4, 7.0, 12.0).1 < 0.12, "a desert's sky is blue");
    }

    /// From place to place and from second to second the sky changes little.
    #[test]
    fn no_weather_begins_at_a_line() {
        let mut w = Weather::over(Arc::new(world_of("tropical dry forest")), [1.0e5, 1.0e5], 7.0, Some(16.0), None, None);
        let (mut most, mut seen) = (0.0f32, (1.0f32, 0.0f32));
        for k in 0..40 {
            w.clock = 41.0 + k as f64 * 1.7;
            let line: Vec<f32> = (0..1200).map(|m| w.sky_over([5.0e4 + m as f64 * 250.0, 1.0e5]).w).collect();
            most = line.windows(2).map(|two| (two[0] - two[1]).abs()).fold(most, f32::max);
            seen = line.iter().fold(seen, |(lo, hi), &v| (lo.min(v), hi.max(v)));
        }
        println!("the most in 250 m: {most}");
        assert!(most < 0.13, "in 250 m the sky changes by {most}");
        assert!(seen.0 < 0.2 && seen.1 > 0.95, "all weathers are there: {seen:?}");
        let mut quickest = 0.0f32;
        for k in 0..200_000 {
            let before = w.sky_over([9.0e4, 1.0e5]).w;
            w.clock += 0.1 / DAY_S;
            quickest = quickest.max((w.sky_over([9.0e4, 1.0e5]).w - before).abs());
            if k % 500 == 0 {
                w.clock += 0.9;
            }
        }
        println!("the most in a tenth of a second: {quickest}");
        assert!(quickest < 0.012, "in a tenth of a second the sky changes by {quickest}");
    }

    /// In the north snow comes and goes with the year; in the south no month is unlike the next but for its rain.
    #[test]
    fn the_seasons_are_those_of_the_place() {
        let at = |north: f64, month: f32| Weather::over(Arc::new(world_of("temperate forest")), [1.0e5, north * 6.29e5], month, Some(12.0), Some(0.2), None);
        assert!(at(0.88, 0.5).snow[0] > 5.0 && at(0.88, 6.5).snow[0] == 0.0, "{} {}", at(0.88, 0.5).snow[0], at(0.88, 6.5).snow[0]);
        let [january, july] = [0.5, 6.5].map(|month| at(0.2, month));
        assert_eq!(january.snow[0], 0.0);
        assert_eq!(january.strength(), 0.0);
        assert!((january.mean_temp(0.5) - july.mean_temp(6.5)).abs() < 0.01);
        assert_eq!(january.snow, july.snow, "nor do the heights of the south have a winter");
    }

    /// The outlines of the clouds cover as much of the sky as the number says. (As `cloud_column` in sky.wgsl works them out.)
    #[test]
    fn clouds_cover_what_they_should() {
        const N: usize = crate::gpu::cloud_noise::SIZE;
        let noise = crate::gpu::cloud_noise::noise();
        let read = |x: f64, slice: f64, z: f64| {
            // (The nearest texel does for a count.)
            let [i, j, k] = [x, slice, z].map(|v| (v.rem_euclid(1.0) * N as f64) as usize % N);
            noise[(k * N * N + j * N + i) * 4 + 3] as f32 / 255.0
        };
        for heaped in [0.0f32, 1.0] {
            let much = [mix(0.50, 0.27, heaped), 0.35, mix(0.15, 0.38, heaped)];
            let mut all: Vec<f32> = (0..200_000).map(|c| {
                let (x, z) = ((c % 447) as f64 * 73_100.0, (c / 447) as f64 * 79_700.0);
                let sum: f32 = OUTLINES.iter().zip([0.37, 0.81, 0.13]).zip(much).map(|((&(wide, turned), slice), much)| {
                    let (s, c) = turned.sin_cos();
                    much * read((x * c - z * s) / wide, slice, (x * s + z * c) / wide)
                }).sum();
                0.5 + 1.2 * (sum - 0.5)
            }).collect();
            all.sort_by(f32::total_cmp);
            println!("{:?}", [0.76, 0.54, 0.32, 0.07, 0.01, 0.0].map(|q| all[(q * 199_999.0) as usize]));
            for cover in [0.24f32, 0.46, 0.68, 0.93] {
                let level = 0.712 - 0.443 * cover - 0.25 * cover.powi(20);
                let share = 1.0 - all.partition_point(|&v| v < level) as f32 / all.len() as f32;
                println!("heaped {heaped}, cover {cover}: {share:.3}");
                assert!((share - cover).abs() < 0.13, "heaped {heaped}, cover {cover}: {share:.3}");
            }
        }
    }
}
