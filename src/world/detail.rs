//! The relief of a generated world too small for its tiles, which end at
//! cells of 41 m: gullies that run down the slopes and join, mounds on
//! what is nearly level, ledges of harder rock across bare faces and cracks
//! in them, pillars that stand out of walls, and outcrops of rock on the
//! steeper parts of hills.
//!
//! It is worked out from the place and from the lie of the land there, and
//! kept nowhere, so it is the same in every chunk and for every player. A
//! ring has the bands no narrower than `CELLS` of its cells: a ring that
//! hands over to the next loses only what is about a cell high.
//!
//! The gullies are waves across the slope, each round a point of its own.
//! Each band runs down the land with the wider bands already on it, not down
//! the land alone, and so its gullies turn into theirs and join them.

use crate::world::rocks::Climate;
use crate::world::strata::{self, Column};

/// The widest band (m). Each is half as wide as the one before.
const WIDEST: f64 = 96.0;
const BANDS: usize = 7;
/// Least cells of a ring in a band it has.
const CELLS: f64 = 4.0;
/// How high gullies are for their width, where the land is steep; and the slopes where they begin and where they are whole.
const GULLY: f32 = 0.085;
const FROM: f32 = 0.06;
const WHOLE: f32 = 0.55;
/// How much more than they lean the waves turn the next band's: more, and they fork more.
/// How much of a crest is an edge, in soil and in bare rock.
const EDGED: [f32; 2] = [0.45, 0.8];
const TURN: f32 = 1.6;
/// How much of that is left where soil holds, in the widest band. Each narrower one has `SMOOTHED` of the share of the one before: soil creeps, and fills small gullies.
const SOIL: f32 = 0.55;
const SMOOTHED: f32 = 0.66;
/// How wide the patches are where beds show more or less (m).
const PATCH: f64 = 210.0;
/// How wide the blocks are that cracks part (m).
const BLOCKS: [f64; 2] = [4.2, 1.1];
/// How high mounds are for their width.
const MOUND: f32 = 0.022;
/// How wide the pillars and hollows of a wall are (m), and how far they stand out for that.
const PILLARS: [f64; 3] = [83.0, 31.0, 11.0];
/// How wide the columns of lava are (m), those that stand together and each of them, and how much higher one ends than the next.
const COLUMNS: [f64; 2] = [5.6, 1.9];
const ENDS: f32 = 0.1;
/// How far apart the hollows of limestone are (m), at the least, and how deep for their width.
const HOLLOWS: f64 = 135.0;
const DEEP: f32 = 0.15;
/// How wide the rings are that frost sorts stones into (m).
const RINGS: f64 = 11.0;
/// How thick a shell of granite is (m), and the lobes of creeping soil.
const SHELL: f32 = 1.3;
const SHELLS: [f64; 2] = [95.0, 58.0];
const LOBES: [f32; 2] = [5.5, 1.9];
/// How wide low dunes are (m).
const WAVES: [f64; 2] = [34.0, 12.0];
/// All that has points of its own.
const POINTS: usize = BANDS + BLOCKS.len() + PILLARS.len() + COLUMNS.len() + 4;
/// How wide the cells are that ice parts frozen ground into, and those of a crust of salt (m).
const WEDGES: f64 = 19.0;
const SALT: f64 = 8.5;
/// How far apart termites build at the least (m), and crevasses open.
const HILLS: f64 = 34.0;
const SPLITS: f64 = 44.0;
const OUT: f32 = 1.6;
/// Slopes where a face begins to be a wall, and where it is one.
const WALL: [f32; 2] = [0.9, 2.0];

macro_rules! way {
    ($($(#[$about:meta])* $name:ident),* $(,)?) => {
        /// How the ground of a rock wears in a climate: how much it has of each shape.
        #[derive(Clone, Copy, Debug)]
        pub struct Way { $($(#[$about])* pub $name: f32),* }

        impl Way {
            pub const NONE: Way = Way { $($name: 0.0),* };

            /// With `much` of another way on top.
            pub fn and(self, other: &Way, much: f32) -> Way {
                Way { $($name: self.$name + much * other.$name),* }
            }
        }
    };
}

way! {
    gully,
    /// How much its beds show, of any kind. 1 at most.
    ledge,
    /// The same, by the pile they lie in (strata.rs).
    lime,
    sandy,
    folded,
    soft,
    flows,
    mound,
    crack,
    outcrop,
    /// Columns that cooling lava broke into, on walls.
    column,
    /// What rain dissolves of limestone: open cracks in bare rock, and round hollows in meadows.
    karst,
    /// Shells that come off granite, one from under the other.
    shell,
    /// Lobes of soil that frost makes creep down, and rings of stones where it is level.
    creep,
    /// Ridges that the wind leaves of soft rock.
    wind,
    /// Low dunes.
    waves,
    // What only the biome tells (`habit`):
    /// Pools of still water, in groups (pools.rs).
    ponds,
    /// Land that is filled up level with peat and mud.
    creeks,
    /// Old bends that a river left on its plain (pools.rs).
    scars,
    /// Mounds that stand out of the water of a swamp.
    isles,
    /// Tussocks, cushions of moss, and the pits and mounds of fallen trees.
    humps,
    /// The cells that wedges of ice part frozen ground into, a ditch along each edge.
    wedges,
    /// Hills of termites.
    termites,
    /// Gullies on the least slope: badlands.
    rills,
    /// Splits in the ice.
    splits,
    /// Ridges of salt.
    crust,
    /// Flows of lava that lie one over the other, and their rubble.
    heaps,
    /// Dunes as high as houses and hills: 1 all over, less in fields here and there.
    dunes,
    // What only the place tells:
    /// How near a river with water runs: its valley has no dunes.
    river,
}

impl Way {
    /// Which pile most of its beds are of, if they show at all.
    pub fn pile(&self) -> Option<Column> {
        [(Column::Limestone, self.lime), (Column::Sandstone, self.sandy), (Column::Folded, self.folded), (Column::Soft, self.soft), (Column::Lavas, self.flows)].into_iter().filter(|of| of.1 > 0.12).max_by(|a, b| a.1.total_cmp(&b.1)).map(|of| of.0)
    }

    /// Does water stand on it, where it is level? (pools.rs)
    pub fn holds_water(&self) -> bool {
        self.ponds + self.creeks + self.scars > 0.0
    }
}

/// What a biome adds to how its rock wears, by its name in the store.
pub fn habit(biome: &str) -> Way {
    let none = Way::NONE;
    match biome {
        "tundra" => Way { wedges: 1.0, ponds: 0.6, humps: 0.5, ..none },
        "alpine" => Way { humps: 0.6, ponds: 0.2, ..none },
        "moor and peat bog" => Way { ponds: 1.3, humps: 1.0, ..none },
        "tropical high moor" => Way { ponds: 0.4, humps: 1.0, ..none },
        "swamp" => Way { ponds: 0.3, creeks: 1.0, humps: 0.5, isles: 1.0, ..none },
        "wetland" => Way { ponds: 0.3, creeks: 1.0, humps: 0.4, isles: 0.7, ..none },
        "flooded grassland" => Way { ponds: 1.5, creeks: 1.0, humps: 0.3, termites: 0.6, ..none },
        "mangrove" => Way { ponds: 1.1, creeks: 1.0, humps: 0.3, isles: 0.5, ..none },
        "fertile valley" => Way { scars: 1.0, ..none },
        "taiga" => Way { ponds: 0.45, humps: 0.7, ..none },
        "temperate forest" | "giant tree forest" | "tropical dry forest" => Way { humps: 0.4, ..none },
        "temperate rainforest" | "rainforest" | "cloud forest" => Way { humps: 0.6, ..none },
        "savanna" => Way { termites: 1.0, ..none },
        "glacier" => Way { splits: 1.0, ..none },
        "ice" => Way { splits: 0.6, ..none },
        "salt flat" => Way { crust: 1.0, ..none },
        "badlands" => Way { rills: 1.0, gully: 0.25, ..none },
        "lava field" => Way { heaps: 1.0, ..none },
        "sand sea" => Way { dunes: 1.0, ..none },
        "hot desert" => Way { dunes: 0.45, rills: 0.35, ..none },
        "semi-desert" | "cold desert" => Way { rills: 0.3, ..none },
        _ => none,
    }
}

/// How much of the ground lies under dunes at a place, 0 to 1, where the land rises by `lies` for each metre.
pub fn duned(seed: u64, place: [f64; 2], lies: f32, way: Way) -> f32 {
    if way.dunes <= 0.0 {
        return 0.0;
    }
    ramp((1.5 * way.dunes - 0.88 + smooth(seed ^ 0xD50, place, 3_600.0)) / 0.4) * ramp(way.dunes * 4.0) * (1.0 - ramp((lies - 0.36) / 0.34)) * (1.0 - way.river)
}

/// Is land that rises by `lies` for each metre level enough for water to stand on it? 0 to 1.
fn level_enough(lies: f32) -> f32 {
    1.0 - ramp((lies - 0.018) / 0.035)
}

/// The way of each rock, by its number in the store (`rock.rs` of world-builder), in a climate.
pub fn way(rock: i32, climate: Climate) -> Way {
    let of = |[gully, ledge, mound, crack, outcrop]: [f32; 5]| Way { gully, ledge, mound, crack, outcrop, ..Way::NONE };
    let mut way = match rock {
        // Granite and gneiss: swells, hardly a bed.
        0 => Way { shell: 1.0, ..of([0.55, 0.0, 1.9, 0.7, 0.9]) },
        8 => Way { shell: 0.4, ..of([0.75, 0.1, 1.5, 0.8, 0.9]) },
        // Lavas: flows one on the other.
        1 => Way { column: 1.0, ..of([0.9, 0.8, 0.9, 0.8, 0.8]) },
        2 | 24 => Way { column: 0.5, ..of([1.0, 0.5, 1.0, 1.1, 0.8]) },
        // Limestone, dolomite and marble.
        3 => Way { karst: 1.0, ..of([0.65, 0.9, 1.0, 1.0, 1.0]) },
        // (Dolomite breaks into towers.)
        4 => Way { karst: 0.4, ..of([0.95, 0.75, 0.9, 1.3, 1.0]) },
        25 => Way { karst: 0.7, ..of([0.6, 0.3, 1.4, 0.8, 1.0]) },
        // Sandstones, conglomerate and quartzite.
        5 => of([0.55, 1.0, 0.8, 0.8, 1.0]),
        // (Smooth and massive.)
        18 => Way { shell: 0.6, ..of([0.45, 0.7, 1.4, 0.5, 1.0]) },
        19 => Way { shell: 0.3, ..of([0.6, 0.5, 1.5, 0.3, 0.8]) },
        21 => of([0.5, 0.8, 0.7, 1.3, 1.1]),
        // Schist and slate: they split into sharp ribs.
        6 | 7 => of([1.2, 0.2, 1.0, 0.9, 0.8]),
        // Tuff, clay, ash, mudstone, shale and marl.
        9 | 10 | 14 | 16 | 17 | 23 => of([1.25, 0.1, 0.8, 0.15, 0.0]),
        // Chalk: smooth downs.
        22 => Way { karst: 0.3, ..of([0.45, 0.0, 0.7, 0.3, 0.35]) },
        // What ice and falling stones left.
        12 | 13 => of([0.6, 0.0, 1.8, 0.0, 0.0]),
        // Wind-blown sand.
        20 => of([0.0, 0.0, 0.6, 0.0, 0.0]),
        // River plains and soil.
        _ => of([0.8, 0.1, 0.8, 0.1, 0.0]),
    };
    let soft = matches!(rock, 9 | 10 | 14 | 16 | 17 | 23);
    match climate {
        Climate::Mild => {}
        // (Whatever the rock under it.)
        Climate::Sand => way = Way { mound: 0.2, waves: 1.0, ..Way::NONE },
        // Frost breaks rock along its cracks, before shells come off.
        Climate::Cold => {
            way.crack *= 1.5;
            way.shell *= 0.4;
            way.karst *= 0.5;
            way.outcrop *= 1.1;
            way.creep = if rock == 20 { 0.0 } else { 1.0 };
        }
        Climate::Dry => {
            way.karst *= 0.5;
            way.gully *= if soft { 1.15 } else { 1.0 };
            way.outcrop *= 1.2;
        }
        // Sharp beds and hardly a soil; the rare rains cut deep, and the wind does the rest.
        Climate::Desert => {
            way.karst = 0.0;
            way.ledge = (way.ledge * 1.2).min(1.0);
            way.gully *= if soft { 1.25 } else { 0.8 };
            way.outcrop *= 1.4;
            way.wind = if soft || rock == 5 { 1.0 } else { 0.0 };
        }
        // Rain dissolves and rounds; roots hold the rest.
        Climate::Wet => {
            way.karst *= 1.4;
            way.ledge *= 0.75;
            way.mound *= 1.2;
            way.shell *= 1.2;
            way.crack *= 0.7;
        }
    }
    match rock {
        3 | 4 | 25 => way.lime = way.ledge,
        5 | 18 | 19 | 21 => way.sandy = way.ledge,
        6 | 7 | 8 => way.folded = way.ledge,
        1 | 2 | 24 => way.flows = way.ledge,
        _ => way.soft = way.ledge,
    }
    way
}

pub(super) fn luck(seed: u64, i: i64, j: i64) -> [f32; 3] {
    let mut v = seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(31);
    v = (v ^ (v >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v = (v ^ (v >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    v ^= v >> 31;
    [0, 21, 42].map(|by| ((v >> by) & 0x1F_FFFF) as f32 / 0x20_0000 as f32)
}

/// `v` rounded down. (For the processors that the game asks for, `floor` is a call, and it took 4% of the time to make the land.)
#[inline(always)]
pub(super) fn down(v: f64) -> f64 {
    let whole = v as i64 as f64;
    if whole > v { whole - 1.0 } else { whole }
}

fn length([a, b]: [f32; 2]) -> f32 {
    (a * a + b * b).sqrt()
}

pub fn ramp(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How high tongues of lava stand at a place (m), that came to rest one over the other: each `wide` m at the most, with a round and steep edge, and about `high` m thick.
/// The longer ones have a channel down their middle, between the banks that the flow built itself.
fn tongues(kept: &mut Round<Tongue>, seed: u64, place: [f64; 2], wide: f64, high: f32) -> f32 {
    // (Out of their round shape, or all of them were eggs.)
    let bent = [0, 1].map(|a| place[a] + 0.16 * wide * smooth(seed ^ 0x51 ^ (a as u64) << 40, place, 0.37 * wide) as f64 + 0.05 * wide * smooth(seed ^ 0x53 ^ (a as u64) << 40, place, 0.13 * wide) as f64);
    let (x, y) = (bent[0] / wide, bent[1] / wide);
    let (i, j) = (down(x) as i64, down(y) as i64);
    let all = kept.of([i, j], |i, j| {
        let [a, b, lot] = luck(seed ^ 0x57, i, j);
        let [turn, slim, thick] = luck(seed ^ 0x59, i, j);
        // (Those of a country went about the same way.)
        let turn = 0.9 * smooth(seed ^ 0x55, [(i as f64 + a as f64) * wide, (j as f64 + b as f64) * wide], 9.0 * wide) + 0.22 * (turn - 0.5);
        let (sin, cos) = turns(turn - (turn + 0.5).floor());
        Some(Tongue { a, b, sin, cos, over: 0.34 + 0.34 * slim, thick, hollow: lot > 0.55 })
    });
    let mut most = 0.0f32;
    for (n, tongue) in all.iter().enumerate() {
        let Some(Tongue { a, b, sin, cos, over, thick, hollow }) = *tongue else { continue };
        let (i, j) = (i + n as i64 % 3 - 1, j + n as i64 / 3 - 1);
        let (dx, dy) = ((x - i as f64) as f32 - a, (y - j as f64) as f32 - b);
        if dx * dx + dy * dy >= 1.0 {
            continue;
        }
        let (u, v) = ((dx * cos + dy * sin) / 0.98, (dy * cos - dx * sin) / over);
        let out = u * u + v * v;
        if out >= 1.0 {
            continue;
        }
        let edge = ramp((1.0 - out) / 0.36);
        let mut top = (0.45 + 0.75 * thick) * edge * (0.82 + 0.18 * (1.0 - out));
        if hollow {
            // (It ran empty toward its end.)
            top *= 1.0 - 0.55 * ramp(1.0 - v.abs() / 0.34) * ramp((0.75 - u.abs()) / 0.3) + 0.16 * ramp(1.0 - (v.abs() - 0.46).abs() / 0.20) * ramp((0.85 - u.abs()) / 0.3);
        }
        most = most.max(top);
    }
    high * (most - 0.45)
}

/// What lies in the nine cells round a place, kept from one place to the next: those beside each other mostly have the same.
#[derive(Clone, Copy)]
struct Round<T> {
    cell: Option<[i64; 2]>,
    all: [Option<T>; 9],
}

impl<T: Copy> Round<T> {
    const NONE: Self = Round { cell: None, all: [None; 9] };

    fn of(&mut self, cell: [i64; 2], make: impl Fn(i64, i64) -> Option<T>) -> &[Option<T>; 9] {
        if self.cell != Some(cell) {
            (self.cell, self.all) = (Some(cell), std::array::from_fn(|n| make(cell[0] + n as i64 % 3 - 1, cell[1] + n as i64 / 3 - 1)));
        }
        &self.all
    }
}

/// A tongue of lava: where its middle is in its cell, which way it went, how wide and how thick it is, and whether it ran empty.
#[derive(Clone, Copy)]
struct Tongue {
    a: f32,
    b: f32,
    sin: f32,
    cos: f32,
    over: f32,
    thick: f32,
    hollow: bool,
}

/// A blister of lava, or a hole: where its middle is in its cell, which way it lies, and how large it is (m).
#[derive(Clone, Copy)]
struct Blister {
    a: f32,
    b: f32,
    sin: f32,
    cos: f32,
    wide: f32,
    long: f32,
    size: f32,
    hole: bool,
}

/// Where lava that still ran pushed up its crust: blisters and ridges some metres high, split along their tops, and here and there a hole where a tunnel fell in.
fn swollen(kept: &mut Round<Blister>, seed: u64, place: [f64; 2], shown: &impl Fn(f64) -> f32) -> f32 {
    /// How far apart they may be (m).
    const APART: f64 = 52.0;
    // (As far as the widest are shown: cut off sooner, they were gone all at once.)
    if shown(1.25 * 13.0) == 0.0 {
        return 0.0;
    }
    let (x, y) = (place[0] / APART, place[1] / APART);
    let (i, j) = (down(x) as i64, down(y) as i64);
    let mut up = 0.0f32;
    let all = kept.of([i, j], |i, j| {
        let [a, b, lot] = luck(seed ^ 0x61, i, j);
        // (In fields, and few elsewhere.)
        if lot < 0.52 - 0.5 * smooth(seed ^ 0x63, [i as f64, j as f64], 6.3) {
            return None;
        }
        let [turn, size, long] = luck(seed ^ 0x65, i, j);
        let wide = 4.5 + 8.5 * size * size;
        let (sin, cos) = turns(0.5 * turn);
        Some(Blister { a, b, sin, cos, wide, long: wide * (1.0 + 1.9 * long * long), size, hole: lot > 0.965 })
    });
    for (n, blister) in all.iter().enumerate() {
        let Some(Blister { a, b, sin, cos, wide, long, size, hole }) = *blister else { continue };
        let (i, j) = (i + n as i64 % 3 - 1, j + n as i64 / 3 - 1);
        let (dx, dy) = (((x - i as f64) as f32 - a) * APART as f32, ((y - j as f64) as f32 - b) * APART as f32);
        if dx * dx + dy * dy > long * long {
            continue;
        }
        let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
        let out = ((u / long).powi(2) + (v / wide).powi(2)).sqrt() + 0.10 * smooth(seed ^ 0x67, place, 0.5 * wide as f64);
        if out >= 1.0 {
            continue;
        }
        let much = shown(1.25 * wide as f64);
        if hole {
            up -= much * 0.34 * wide * ramp((1.0 - out) / 0.42);
            continue;
        }
        let high = 0.26 * wide * (0.75 + 0.5 * size);
        // (The split wanders, and closes toward its ends.)
        let split = shown(0.45 * wide as f64) * ramp(1.0 - (v + 0.16 * wide * smooth(seed ^ 0x69, place, 0.45 * wide as f64)).abs() / (0.13 * wide)) * ramp((0.72 - out) / 0.4);
        up += much * high * (1.0 - out * out).powi(2) - split * 0.22 * high;
    }
    up
}

/// What the ground of a marsh becomes near a lake, where it lies `over` m over its water: lower, so that the water stands between its mounds, which go on as islets before
/// the shore. `isles`: how much of a swamp it is.
pub fn drowned(seed: u64, place: [f64; 2], over: f32, lies: f32, isles: f32, step: f64) -> f32 {
    let much = isles.min(1.0) * ramp((3.4 - over) / 2.4) * ramp((over + 1.5) / 1.1) * (1.0 - ramp((lies - 0.03) / 0.07));
    if much <= 0.0 {
        return over;
    }
    let shown = |wide: f64| (1.0 - (4.0 * step / wide).powi(2)).max(0.0) as f32;
    let high = shown(61.0) * smooth(seed ^ 0xDE, place, 61.0) + shown(23.0) * 0.6 * smooth(seed ^ 0xDF, place, 23.0) + shown(8.0) * 0.28 * smooth(seed ^ 0x1DE, place, 8.0);
    over + much * (1.25 * high + 0.06 - 0.78 * over.max(0.0))
}

/// The nine points round a place in each band, kept from one place to the next: those
/// beside each other mostly have the same, and finding them took longer than all the rest.
pub struct Near {
    seed: u64,
    /// Half the map's size (cm): the world's middle is at its own, and the beds lie by the world's places.
    half: [i64; 2],
    cells: [Option<[i64; 2]>; POINTS],
    points: [Points; POINTS],
    /// Lava: its tongues of four sizes, and its blisters.
    lava: [Round<Tongue>; 4],
    blisters: Round<Blister>,
}

/// East and north of the cell's corner (in cells), how high its mound is and how deep its waves. The last three are none: too far away to count.
#[derive(Clone, Copy)]
struct Points {
    east: [[f32; 4]; 3],
    north: [[f32; 4]; 3],
    high: [[f32; 4]; 3],
    deep: [[f32; 4]; 3],
}

impl Points {
    const NONE: Points = Points { east: [[9.0; 4]; 3], north: [[9.0; 4]; 3], high: [[0.0; 4]; 3], deep: [[0.0; 4]; 3] };

    fn round(seed: u64, [i, j]: [i64; 2]) -> Points {
        let mut points = Points::NONE;
        for k in 0..9 {
            let (a, b) = (k as i64 / 3 - 1, k as i64 % 3 - 1);
            let [s, t, high] = luck(seed, i + a, j + b);
            let (four, k) = (k / 4, k % 4);
            (points.east[four][k], points.north[four][k], points.high[four][k]) = (a as f32 + s, b as f32 + t, high - 0.5);
            // (Some cut deep and some hardly: all alike, they looked like a comb.)
            points.deep[four][k] = 2.2 * high * high + 0.15;
        }
        points
    }
}

/// The sine and the cosine of `u` turns, `u` from -1 to 1, within 0.0002. (Not the
/// system's: those are slower, and differ a little from one computer to the next.)
#[inline(always)]
pub(super) fn turns(u: f32) -> (f32, f32) {
    // (For `q` from minus a quarter of a turn to a quarter.).
    let quarter = |q: f32| {
        let x = std::f32::consts::TAU * q;
        let xx = x * x;
        x * (1.0 - xx * (1.0 / 6.0 - xx * (1.0 / 120.0 - xx / 5040.0)))
    };
    let half = u.abs() - 0.5;
    let sin = quarter(0.25 - (half.abs() - 0.25).abs()).copysign(-half * u);
    (sin, quarter(half.abs() - 0.25))
}

impl Near {
    /// Bare rock is broken along cracks into blocks, each a little higher or lower than the next and leaning its own way (m, from the rock as it would be whole).
    /// `gap`: how wide a crack is, in widths of a block.
    fn blocks(&mut self, k: usize, [east, north]: [f64; 2], wide: f64, gap: f32) -> (f32, f32) {
        // (Longer one way than the other. No crack goes on for long: those of the Python prototype crossed the whole land, and drew a grid on it.)
        let (x, y) = ((0.8 * east + 0.6 * north) / (1.5 * wide), (0.8 * north - 0.6 * east) / wide);
        let (i, j) = (down(x), down(y));
        let (x, y) = ((x - i) as f32, (y - j) as f32);
        let points = self.round(BANDS + k, [i as i64, j as i64]);
        // How far each block's middle is, and the two nearest.
        let mut far = [0.0f32; 9];
        let mut nearest = [f32::MAX; 2];
        for (n, far) in far.iter_mut().enumerate() {
            let (dx, dy) = (x - points.east[n / 4][n % 4], y - points.north[n / 4][n % 4]);
            *far = (dx * dx + dy * dy).sqrt();
            nearest = if *far < nearest[0] { [*far, nearest[0]] } else { [nearest[0], nearest[1].min(*far)] };
        }
        // Each block is as high as its own middle and its lean say; at a crack all that meet there are blended.
        // (With a sheer step there, a steep face was all teeth. With the nearest two alone, there was one where three meet.)
        let (mut high, mut all) = (0.0, 0.0);
        for (n, far) in far.into_iter().enumerate() {
            let (four, l) = (n / 4, n % 4);
            let much = 1.0 - ramp((far - nearest[0]) / (2.0 * (0.07 + gap)));
            if much > 0.0 {
                let (dx, dy) = (x - points.east[four][l], y - points.north[four][l]);
                high += much * (0.13 * points.high[four][l] + 0.07 * dx * (points.deep[four][l] - 1.0) + 0.12 * dy * points.high[four][l]);
                all += much;
            }
        }
        // (Half the cracks are closed: with all of them open, each block had its outline, like the skin of a giraffe. The widest of those that meet counts.)
        let mut open = 0.0f32;
        if nearest[1] - nearest[0] < 2.0 * gap {
            let close = far.map(|far| 1.0 - ramp((far - nearest[0]) / (2.0 * gap)));
            for a in 0..9 {
                for b in 0..a {
                    let both = close[a] * close[b];
                    if both > open {
                        let lot = 7.31 * (points.high[a / 4][a % 4] + points.high[b / 4][b % 4]);
                        open = open.max(both * ramp((lot - down(lot as f64) as f32 - 0.4) / 0.4));
                    }
                }
            }
        }
        (wide as f32 * high / all, open)
    }

    /// A place moved aside by a metre or so, for the cracks of the rock not to be straight.
    fn bent(&self, place: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|a| {
            let own = self.seed ^ 0xBE27 ^ (a as u64) << 32;
            place[a] + 3.0 * smooth(own, place, 6.3) as f64 + 0.9 * smooth(own ^ 0x10, place, 1.7) as f64
        })
    }

    /// The nine points round a cell, of a band or of a size of blocks.
    fn round(&mut self, which: usize, cell: [i64; 2]) -> &Points {
        if self.cells[which] != Some(cell) {
            (self.cells[which], self.points[which]) = (Some(cell), Points::round(self.seed ^ ((which as u64) << 56), cell));
        }
        &self.points[which]
    }

    pub fn new(seed: u64, half: [i64; 2]) -> Near {
        Near { seed, half, cells: [None; POINTS], points: [Points::NONE; POINTS], lava: [Round::NONE; 4], blisters: Round::NONE }
    }

    /// What the small relief adds (m) at a place (m from the map's south-west corner), where the
    /// tiles' land rises by `rise` for each metre east and north, for a ring with cells of `step` m.
    /// `bare`: how much of the ground there is bare rock, 0 to 1, and `high`: how high the tiles' land is.
    /// `way`: how the rock there wears.
    pub fn at(&mut self, [east, north]: [f64; 2], rise: [f32; 2], bare: f32, high: f32, way: Way, step: f64) -> f32 {
        let seed = self.seed;
        let place = [east, north];
        let Way { gully, ledge, mound: round_top, crack, .. } = way;
        // How much of what is `wide` m wide a ring shows.
        let shown = |wide: f64| {
            let lacks = CELLS * step / wide;
            (1.0 - lacks * lacks).max(0.0) as f32
        };
        let bare = ramp(bare);
        // (Nothing grows on badlands that would hold their clay: they are cut as finely as rock.)
        let cut = bare.max(way.rills.min(1.0));
        let (mut up, mut rise, mut wide, mut soil) = (0.0, rise, WIDEST, SOIL + (0.85 - SOIL) * way.rills.min(1.0));
        let smoothed = SMOOTHED + (0.84 - SMOOTHED) * way.rills.min(1.0);
        let lies = length(rise);
        let steep = ramp((lies - 0.22) / 0.4) * (0.25 + 0.75 * bare) * ledge;
        for band in 0..BANDS {
            if wide < CELLS * step {
                break;
            }
            let (x, y) = (east / wide, north / wide);
            let (i, j) = (down(x), down(y));
            let (x, y) = ((x - i) as f32, (y - j) as f32);
            let slope = length(rise);
            // (Across the slope, the unit of the waves.)
            let across = [-rise[1] / slope.max(1e-6), rise[0] / slope.max(1e-6)];
            // (Badlands have them whole on less of a slope. But no sooner than others: level ground leans no way in particular, and they tore it into walls.)
            let much = GULLY * gully * ramp((slope - FROM) / (WHOLE - 0.18 * way.rills - FROM)) * (1.0 - 0.75 * way.rills.min(1.0) * ramp((slope - 0.6) / 0.6)) * (bare + (1.0 - bare) * soil);
            // (The widest are wider than the land keeps one slope for: where that is gentle they ran together into cones and split mounds.)
            let much = much * if band < 2 { ramp((slope - 0.08) / 0.22) } else { 1.0 };
            let cell = [i as i64, j as i64];
            let points = self.round(band, cell);
            // (Four points at a time, which the processor does at once.)
            let mut sums = [[0.0f32; 4]; 4];
            for four in 0..3 {
                let mut far = [[0.0f32; 4]; 3];
                for k in 0..4 {
                    let (dx, dy) = (x - points.east[four][k], y - points.north[four][k]);
                    let near = (1.0 - (dx * dx + dy * dy)).max(0.0);
                    let near = near * near;
                    far[0][k] = dx;
                    far[1][k] = dy;
                    far[2][k] = near;
                    sums[2][k] += near * points.high[four][k];
                    sums[3][k] += near;
                }
                // (Level ground has no waves: a third of the time of all this.)
                if much > 0.0 {
                    for k in 0..4 {
                        let [dx, dy, near] = far.map(|of| of[k]);
                        // (Further than a turn away, it counts for nothing.)
                        let (sin, cos) = turns(dx * across[0] + dy * across[1]);
                        sums[0][k] += near * points.deep[four][k] * cos;
                        sums[1][k] -= near * points.deep[four][k] * sin;
                    }
                }
            }
            let [wave, lean, mound, all] = sums.map(|of| of[0] + of[1] + of[2] + of[3]);
            // (Where no point is near, the waves are nothing.)
            let all = all + 0.05;
            let w = wide as f32;
            // (Mounds of soil are as round as its gullies.)
            let round = bare + (1.0 - bare) * (soil / SOIL);
            // (A crest between two gullies is an edge, most of all in rock, and only their beds are round: of waves alone all hills looked like cushions.)
            let edge = EDGED[0] + (EDGED[1] - EDGED[0]) * cut;
            // (Where deep ones meet they add up to more than 1, which the root below does not take: cut off there, crests had a low wall along them,
            // as a dark line up the hill. So the last quarter goes on for ever.)
            let one = wave / all;
            let over = (one.abs() - 0.75).max(0.0) * 4.0;
            let one = one.clamp(-0.75, 0.75) + (0.25 * over / (1.0 + over)).copysign(one);
            let wave = (wave + edge * all * (1.27 - 2.0 * (0.5 - 0.5 * one).sqrt() - one)) / (1.0 + 0.27 * edge);
            up += w * (much * wave + MOUND * 2.0 * round_top * round * mound) / all;
            // How the waves lean, for the next band to run down them.
            let by = TURN * much * std::f32::consts::TAU * lean / all;
            rise = [rise[0] + by * across[0], rise[1] + by * across[1]];
            (wide, soil) = (wide * 0.5, soil * smoothed);
        }
        if steep > 0.0 {
            // (Not as much everywhere: soil and fallen stones hide them here and there.)
            let there = steep / ledge * (0.2 + 0.8 * ramp(0.5 + 1.9 * smooth(seed ^ 0x1ED6E, place, PATCH))) * lies.clamp(1.0, 1.8);
            // (What a cell takes in of height, and somewhat more: a step must be some cells wide.)
            up += self.beds(place, high + up, way, there * ledge, 1.6 * step as f32 * lies.clamp(0.35, 1.5));
        }
        // A wall is made of pillars, some out and some back. (What is added goes up: for the face to come out by a metre it takes as many as the wall is steep.)
        let wall = ramp((lies - WALL[0]) / (WALL[1] - WALL[0])) * ramp(crack * 2.0);
        // And whole faces are parted by cracks that all go the same two ways, some walls much and some hardly.
        let shattered = ramp((lies - 0.4) / 0.7) * bare * ramp(crack * 2.0);
        if shattered > 0.0 {
            let much = 0.25 + 1.15 * ramp(0.5 + 1.5 * smooth(seed ^ 0x5A77, place, 540.0) + 0.7 * smooth(seed ^ 0x5A78, place, 150.0));
            up -= shattered * much * lies.min(2.6) * fractured(seed ^ 0x5A79, [0.788 * east + 0.616 * north, 0.788 * north - 0.616 * east], [58.0, 22.0, 8.0], step as f32);
        }
        // Sandstone stands in round columns side by side, with deep clefts between them, all the way up.
        let columns = ramp((lies - 0.9) / 0.9) * bare * ramp((way.sandy - 0.55) / 0.35) * ramp((way.outcrop - 0.95) / 0.15);
        if columns > 0.0 {
            up -= columns * lies.min(4.0) * (0.55 * flutes(seed ^ 0x5A7D, place, step as f32) + 2.0);
        }
        if wall > 0.0 {
            for (k, wide) in PILLARS.into_iter().enumerate() {
                // (What a ring lacks falls fast with its cells: else all sizes changed as much from each ring to the next, and it added up.)
                let much = shown(wide);
                if much == 0.0 {
                    break;
                }
                let (high, open) = self.blocks(BLOCKS.len() + k, [east, north], wide, 0.17);
                up += 0.45 * wall * much * lies.min(2.6) * OUT * (high - 0.05 * open * wide as f32);
            }
        }
        // (Less where it is steep: what is added goes up, not out of the face, and cracks came out as teeth there.)
        // (Whole patches have few.)
        let mut cracked = ramp((bare - 0.35) / 0.4) * crack / (1.0 + lies * lies);
        if cracked > 0.0 {
            cracked *= 0.15 + 0.85 * ramp(0.4 + 2.2 * smooth(seed ^ 0xC2AC, place, 64.0));
            let bent = self.bent(place);
            for (k, wide) in BLOCKS.into_iter().enumerate() {
                // (A quarter of them in each of four rings: they are sheer, and came up all at once.)
                let (mut much, mut cells) = (0.0f32, wide / step);
                while cells >= CELLS && much < 1.0 {
                    (much, cells) = (much + 0.25, cells * 0.5);
                }
                if much == 0.0 {
                    break;
                }
                let (high, open) = self.blocks(k, bent, wide, 0.06);
                up += cracked * much.min(1.0) * (0.7 * high - 0.06 * open * wide as f32);
            }
        }
        // (Peat and mud have filled what was uneven in wet land. Its water lies level: `Atlas::still`.)
        let filled = 1.0 - 0.97 * (3.0 * (way.ponds + way.creeks + way.scars)).min(1.0) * level_enough(lies) * (1.0 - bare);
        (up + self.own(place, [lies, wall, bare, high + up], way, shown)) * filled + self.lived(place, [lies, wall, bare], way, shown)
    }

    /// What beds and small cracks add to a crag (m) that stands so high at a place.
    pub fn on_crag(&mut self, place: [f64; 2], high: f32, way: Way, step: f64) -> f32 {
        let mut up = self.beds(place, high, way, 1.7, 1.5 * step as f32);
        let bent = self.bent(place);
        for (k, wide) in BLOCKS.into_iter().enumerate() {
            let lacks = CELLS * step / wide;
            let shown = (1.0 - lacks * lacks).max(0.0) as f32;
            if shown > 0.0 {
                let (high, open) = self.blocks(k, bent, wide, 0.06);
                up += way.crack.min(1.0) * shown * (0.9 * high - 0.10 * open * wide as f32);
            }
        }
        up
    }

    /// Each bed wears as hard as it is: steps and treads, the same that its colours show (strata.rs). `wide`: how much height a cell takes in.
    fn beds(&self, place: [f64; 2], high: f32, way: Way, much: f32, wide: f32) -> f32 {
        if way.ledge <= 0.0 {
            return 0.0;
        }
        let [level, folds] = strata::lies([0, 1].map(|a| self.half[a] - (place[a] * 100.0).round() as i64).map(|v| v as i32));
        [(Column::Limestone, way.lime), (Column::Sandstone, way.sandy), (Column::Folded, way.folded), (Column::Soft, way.soft), (Column::Lavas, way.flows)].into_iter()
            .filter(|of| of.1 > 0.0)
            .map(|(column, of)| much * of / way.ledge * way.ledge.min(1.0) * strata::step(column, (high + 0.01 * (level + strata::folded(column) * folds)) as f64, wide))
            .sum()
    }

    /// The shapes that only some rocks and climates have. After the place: how steep the land is, how much of a wall, how bare and how high.
    fn own(&mut self, place: [f64; 2], [lies, wall, bare, high]: [f32; 4], way: Way, shown: impl Fn(f64) -> f32) -> f32 {
        let seed = self.seed;
        let mut up = 0.0;
        let level = 1.0 - ramp((lies - 0.1) / 0.2);
        // Lava on a wall stands in columns, most of them as high as those beside.
        if way.column * wall > 0.0 {
            let there = way.column * wall * ramp(0.5 + 3.0 * smooth(seed ^ 0xC01, place, 160.0));
            for (k, wide) in COLUMNS.into_iter().enumerate() {
                let much = there * shown(wide);
                if much > 0.0 {
                    let (high, edge) = self.prism(BLOCKS.len() + PILLARS.len() + k, place, wide, 0.55);
                    up += much * lies.min(2.6) * wide as f32 * (ENDS * high - 0.05 * (1.0 - ramp(edge / 0.2)));
                }
            }
        }
        if way.karst > 0.0 && level > 0.0 {
            // Meadows on limestone have round hollows, where the ground sank into a cave.
            let much = way.karst.min(1.0) * level * (1.0 - bare) * shown(60.0);
            if much > 0.0 {
                up -= much * self.hollow(place);
            }
            // Bare limestone is a pavement, cut by cracks as deep as one stands.
            let much = way.karst.min(1.2) * level * bare;
            let much = if much > 0.0 { much * ramp(0.5 + 2.2 * smooth(seed ^ 0xCA25, place, 90.0)) } else { 0.0 };
            let bent = if much > 0.0 { self.bent(place) } else { place };
            for (k, wide) in BLOCKS.into_iter().enumerate() {
                let shown = shown(wide);
                if much * shown > 0.0 {
                    let (_, open) = self.blocks(k, bent, wide, 0.08);
                    up -= much * shown * 0.2 * wide as f32 * open;
                }
            }
        }
        // A shell of granite ends in a low step that winds over the rock, and dies out.
        // (Each its own noise. As lines of equal height of one, they came as stripes side by side.)
        let much = way.shell * ramp((bare - 0.6) / 0.3) * ramp((lies - 0.1) / 0.2) * (1.0 - 0.7 * wall) * shown(9.0);
        if much > 0.0 {
            for (k, wide) in SHELLS.into_iter().enumerate() {
                let own = seed ^ 0x5E11 ^ (k as u64) << 32;
                let there = ramp(2.4 * smooth(own ^ 0x40, place, 1.3 * wide));
                if there > 0.0 {
                    let t = smooth(own, place, wide) + 0.3 * smooth(own ^ 0x80, place, 0.3 * wide);
                    up += much * there * SHELL * (ramp(t * wide as f32 / 5.0 + 0.5) - 0.5);
                }
            }
        }
        if way.creep > 0.0 {
            let soil = way.creep * (1.0 - bare);
            // Wet soil creeps down where it freezes and thaws, in lobes one above the other.
            let much = soil * ramp((lies - 0.1) / 0.1) * (1.0 - ramp((lies - 0.5) / 0.2)) * ramp(0.5 + 2.0 * smooth(seed ^ 0xF05, place, 190.0));
            if much > 0.0 {
                let lie = high + 5.0 * smooth(seed ^ 0xF06, place, 41.0) + 1.6 * smooth(seed ^ 0xF07, place, 13.0);
                for (k, thick) in LOBES.into_iter().enumerate() {
                    let t = lie / thick;
                    let one = t.floor();
                    let t = t - one;
                    // (Each is short, and elsewhere than the one above: whole ones were stripes round the hill.)
                    let own = seed ^ (0xF0A + k as u64) ^ ((one as i64 as u64) << 20);
                    let there = ramp(3.2 * smooth(own, place, 6.0 * thick as f64) - 0.1);
                    if there == 0.0 {
                        continue;
                    }
                    up += there * much * shown((thick / lies) as f64) * 0.22 * thick * (4.0 * t * (1.0 - t)) * (2.0 * t - 1.0);
                }
            }
            // Where it is level, frost pushes the stones into rings.
            let much = soil * (1.0 - ramp((lies - 0.05) / 0.08)) * ramp(0.5 + 2.0 * smooth(seed ^ 0xF08, place, 150.0)) * shown(RINGS * 0.5);
            if much > 0.0 {
                // (Bent, and of all sizes: even ones looked like garden beds.)
                let bent = [0, 1].map(|a| place[a] + 9.0 * smooth(seed ^ 0xF09 ^ a as u64, place, 27.0) as f64 + 3.0 * smooth(seed ^ 0xF0B ^ a as u64, place, 8.0) as f64);
                let (high, edge) = self.prism(POINTS - BANDS - 1, bent, RINGS, 0.0);
                // (Nothing of its own at its edge, or there would be a step.)
                let inside = ramp(edge / 0.45);
                up += much * (0.26 * (inside - 0.7) + 0.24 * high * inside);
            }
        }
        // The main wind blows the same way all over the world. (A way that changed from place to place, however little, drew what is made by it into endless stripes.)
        if way.wind > 0.0 && level > 0.0 || way.waves > 0.0 {
            let (sin, cos) = turns(luck(seed ^ 0x31D, 0, 0)[0]);
            let [along, over] = [place[0] * cos as f64 + place[1] * sin as f64, place[1] * cos as f64 - place[0] * sin as f64];
            let much = way.wind * level * shown(14.0) * ramp(0.35 + 2.6 * smooth(seed ^ 0x31E, place, 420.0));
            if much > 0.0 {
                // Ridges like boats turned over, each a few times as long as it is wide.
                let bend = 14.0 * smooth(seed ^ 0x322, place, 90.0) as f64;
                let ridge = smooth(seed ^ 0x31F, [along / 3.2, over + bend], 21.0) + 0.45 * smooth(seed ^ 0x320, [along / 2.2, over + bend], 8.5);
                up += much * 2.8 * ramp((ridge - 0.08) / 0.42);
            }
            if way.waves > 0.0 {
                // Low dunes across the wind, of any length, each leaning the way it blows.
                // (Not waves an even way apart: from above they were a raked garden.)
                // (Beside true dunes they were rows of pits.)
                let much = way.waves * (1.0 - 0.7 * way.dunes) * (1.0 - ramp((way.dunes - 0.5) / 0.4)) * (1.0 - ramp((lies - 0.3) / 0.25)) * ramp(0.4 + 1.8 * smooth(seed ^ 0x321, place, 260.0));
                for (k, wide) in WAVES.into_iter().enumerate() {
                    let much = much * shown(0.4 * wide);
                    if much > 0.0 {
                        let sand = |along: f64| smooth(seed ^ 0x331 ^ k as u64, [along, 0.42 * over], wide);
                        let lean = 0.5 * wide * sand(along) as f64;
                        up += much * 0.13 * wide as f32 * (ramp((sand(along - lean) + 0.12) / 0.55) - 0.4);
                    }
                }
            }
        }
        up
    }

    /// What only some biomes have (m), as `own`.
    fn lived(&mut self, place: [f64; 2], [lies, wall, bare]: [f32; 3], way: Way, shown: impl Fn(f64) -> f32) -> f32 {
        let seed = self.seed;
        let mut up = 0.0;
        let soil = 1.0 - bare;
        let level = 1.0 - ramp((lies - 0.05) / 0.1);
        if way.isles > 0.0 && level > 0.0 {
            // What stands out of a swamp: low mounds of roots and peat of any shape, some joined, with the water round them.
            let much = way.isles * soil * level * shown(7.0);
            if much > 0.0 {
                let high = smooth(seed ^ 0xDB, place, 17.0) + 0.55 * smooth(seed ^ 0xDC, place, 7.0) + 0.22 * smooth(seed ^ 0xDD, place, 2.8);
                up += much * (0.62 * ramp((high - 0.10) / 0.34) - 0.16);
            }
        }
        if way.humps > 0.0 {
            let much = way.humps * soil * (1.0 - ramp((lies - 0.35) / 0.3)) * shown(2.6) * (0.25 + 0.75 * ramp(0.5 + 2.4 * smooth(seed ^ 0xE0, place, 47.0)));
            if much > 0.0 {
                let bump = smooth(seed ^ 0xE1, place, 2.7) + 0.55 * smooth(seed ^ 0xE2, place, 1.25);
                up += much * 0.42 * (ramp((bump + 0.12) / 0.42) - 0.3) ;
            }
        }
        if way.wedges > 0.0 {
            let much = way.wedges * soil * level * shown(4.5) * ramp(0.7 + 2.4 * smooth(seed ^ 0xE3, place, 390.0));
            if much > 0.0 {
                let bent = [0, 1].map(|a| place[a] + 8.0 * smooth(seed ^ 0xE4 ^ (a as u64) << 40, place, 23.0) as f64 + 1.6 * smooth(seed ^ 0xE5 ^ (a as u64) << 40, place, 5.0) as f64);
                let (high, edge) = self.prism(POINTS - BANDS - 3, bent, WEDGES, 0.3);
                // (Some have sunk in the middle, some stand up.)
                up += much * (0.30 * ramp(1.0 - (edge - 0.17).abs() / 0.13) - 0.30 * (1.0 - ramp(edge / 0.11)) + 0.4 * (high + 0.15).max(0.0) * ramp((edge - 0.2) / 0.3));
            }
        }
        if way.termites > 0.0 && lies < 0.4 {
            let (x, y) = (place[0] / HILLS, place[1] / HILLS);
            let (i, j) = (down(x) as i64, down(y) as i64);
            for n in 0..9 {
                let (i, j) = (i + n % 3 - 1, j + n / 3 - 1);
                let [a, b, lot] = luck(seed ^ 0xE6, i, j);
                // (A few to a hectare, the tall ones rare.)
                let tall = (lot - 0.62) / 0.38;
                if tall <= 0.0 {
                    continue;
                }
                let high = way.termites * (0.7 + 2.9 * tall * tall);
                let wide = 0.55 + 0.42 * high;
                let off = length([((x - i as f64) as f32 - a) * HILLS as f32, ((y - j as f64) as f32 - b) * HILLS as f32]);
                if off < 2.6 * wide {
                    let ribbed = off + 0.35 * wide * smooth(seed ^ 0xE7, place, 0.6);
                    up += soil * shown(3.0 * wide as f64) * high * (0.86 * ramp(1.0 - ribbed / wide) + 0.14 * ramp(1.0 - off / (2.6 * wide)));
                }
            }
        }
        if way.crust > 0.0 && level > 0.0 {
            let much = way.crust * level * soil * shown(2.6);
            if much > 0.0 {
                let bent = [0, 1].map(|a| place[a] + 3.2 * smooth(seed ^ 0xE8 ^ (a as u64) << 40, place, 7.0) as f64 + 0.5 * smooth(seed ^ 0xE9 ^ (a as u64) << 40, place, 1.4) as f64);
                let (_, edge) = self.prism(POINTS - BANDS - 4, bent, SALT, 0.35);
                // (Plates that grew against each other: their edges stand up, higher here and lower there.)
                up += much * (0.03 + 0.13 * ramp(0.45 + 2.0 * smooth(seed ^ 0xEA, place, 17.0))) * (1.0 - ramp(edge / 0.10));
            }
        }
        if way.dunes > 0.0 {
            let much = duned(seed, place, lies, way);
            if much > 0.0 {
                let turn = luck(seed ^ 0x31D, 0, 0)[0];
                let blown = |turn: f32| {
                    let (sin, cos) = turns(turn - (turn + 0.5).floor());
                    [place[0] * cos as f64 + place[1] * sin as f64, place[1] * cos as f64 - place[0] * sin as f64]
                };
                // (Those they carry come from a little aside, and none lie where the sand slides down.)
                let (large, slides) = dune(seed ^ 0xD51, blown(turn), DUNES[0], shown(0.9 * DUNES[0]));
                let there = shown(0.9 * DUNES[1]);
                let small = if there > 0.0 { dune(seed ^ 0xD52, blown(turn + 0.09), DUNES[1], there).0 * (1.0 - slides) } else { 0.0 };
                up += much * (large + 0.75 * small);
            }
        }
        if way.heaps > 0.0 {
            let much = way.heaps * (1.0 - wall) * (1.0 - 0.6 * ramp((lies - 0.35) / 0.4));
            if much > 0.0 {
                if shown(28.0) == 0.0 {
                    return up;
                }
                let swell = 1.5 * smooth(seed ^ 0xEC, place, 73.0) + 0.9 * smooth(seed ^ 0xED, place, 29.0);
                // On some of it the crust broke into clinker, elsewhere it is smooth and ropy.
                let broken = ramp(0.45 + 2.6 * smooth(seed ^ 0xF1, place, 115.0) + 0.8 * smooth(seed ^ 0xF2, place, 31.0));
                // (Not worked out where a ring shows none of it.)
                let rubble = |key: u64, much: f32, wide: f64| if much > 0.0 { much * smooth(seed ^ key, place, wide) } else { 0.0 };
                let rough = 0.12 + 0.88 * broken;
                let Near { lava, blisters, .. } = self;
                let mut tongue = |k: usize, key: u64, wide: f64, high: f32, there: f32| if there > 0.0 { there * tongues(&mut lava[k], seed ^ key, place, wide, high) } else { 0.0 };
                up += much * (shown(28.0) * swell + tongue(0, 0xEE, 130.0, 3.4, shown(30.0)) + tongue(1, 0x1EE, 43.0, 1.7, shown(13.0)) + tongue(2, 0xEF, 13.0, 0.75, shown(4.6))
                    + tongue(3, 0x1EF, 3.6, 0.26, shown(1.4) * (1.0 - broken)) + swollen(blisters, seed, place, &shown)
                    + rubble(0x2EE, shown(6.5) * rough * 1.15, 5.3) + rubble(0x2EF, shown(2.7) * rough * 0.62, 2.1) + rubble(0x2F0, shown(1.1) * rough * 0.32, 0.85));
            }
        }
        up
    }

    /// How deep the ice is split at a place (m), where its surface rises by `rise` for each metre east and north. `stirred`: how much it is torn by its sides and by the water it nears. `front`: how near it is to where it breaks off into water.
    pub fn split(&mut self, place: [f64; 2], rise: [f32; 2], stirred: f32, front: f32, step: f64) -> f32 {
        self.torn(place, length(rise), stirred, front, step as f32).max(self.crevasse(place, rise, stirred, step, 1.0)).max(self.crevasse(place, rise, stirred, step, 3.7))
    }

    /// Where the ice falls down a step of its bed, and along its sides and before its front, it is torn: into low
    /// round lumps, and into tall blades only at its front (they were spikes all over).
    fn torn(&self, place: [f64; 2], lies: f32, stirred: f32, front: f32, step: f32) -> f32 {
        let shown = |wide: f32| (1.0 - (4.0 * step / wide).powi(2)).max(0.0);
        let falls = ramp((lies - 0.24) / 0.25) * ramp(0.7 + 1.6 * smooth(self.seed ^ 0xF2B, place, 120.0));
        let much = falls.max(front).max(ramp((stirred + 0.35 * smooth(self.seed ^ 0xF2F, place, 260.0) - 0.22) / 0.5) * ramp(0.72 + 1.5 * smooth(self.seed ^ 0xF2C, place, 420.0) + 0.6 * smooth(self.seed ^ 0xF2D, place, 90.0)));
        let mut down = 0.0;
        if much > 0.0 {
            let tall = front.max(0.35 * falls);
            // (Finely crumpled here, broad domes with narrow clefts there.)
            let domed = ramp(0.5 + 1.7 * smooth(self.seed ^ 0xF2E, place, 800.0));
            let lows = [0.02 + 0.12 * domed, 0.08 + 0.20 * domed, 0.28 - 0.06 * domed, 0.40 - 0.18 * domed];
            down = much * BLADES.into_iter().enumerate().zip(lows).map(|((k, wide), low)| {
                let deep = blades(self.seed ^ 0xF24 ^ (k as u64) << 44, place, wide, step, 0.45 * (1.0 - tall).max(0.0));
                let most = 0.42 * wide as f32;
                let round = 1.3 * deep * deep / most;
                // (Its teeth are a good part of the height of a front, the largest less for their width.)
                low * round + tall * ([1.3, 1.7, 1.3, 1.0][k] * (deep - 0.25 * most).max(0.0) - low * round)
            }).sum::<f32>();
        }
        // Whatever is steep is parted into columns, from its top to its foot: cut back so much, it is that much lower for each metre it falls.
        let sheer = ramp((lies - 0.75) / 0.6);
        if sheer > 0.0 {
            down += sheer * lies.min(4.0) * flutes(self.seed ^ 0xF31, place, step);
        }
        if shown(23.0) > 0.0 {
            down += (1.0 - much) * (shown(23.0) * 1.3 * (0.5 + smooth(self.seed ^ 0xF25, place, 23.0)) + shown(7.0) * 0.4 * (0.5 + smooth(self.seed ^ 0xF26, place, 7.0)));
        }
        down
    }

    /// The splits that open where ice is pulled along: short ones a few metres wide, or `size` times as large, which are seen from afar.
    fn crevasse(&mut self, place: [f64; 2], rise: [f32; 2], stirred: f32, step: f64, size: f64) -> f32 {
        let lies = length(rise);
        let (key, spread, size) = (self.seed ^ (size as u64) << 40, SPLITS * size, size as f32);
        let small = step as f32 / size;
        if small > 1.3 {
            return 0.0;
        }
        // (Few in the middle of a glacier, where it is level.)
        let much = ramp((lies - 0.025) / 0.07) * ramp(stirred / 0.6).max(ramp((lies - 0.09) / 0.12)) * (1.0 - ramp((lies - 0.75) / 0.3)) * ramp(0.42 + 2.4 * smooth(key ^ 0xF20, place, 310.0 * size as f64));
        if much <= 0.0 {
            return 0.0;
        }
        // (Ice is torn as it goes over a step: across the way it goes. Each split is short and lies about its own middle.)
        // (Each goes one way, told by where its middle is: by the slope at each place they bent into rings on the floor of a valley.)
        let mut deep = 0.0f32;
        for set in 0..4 {
            let own = key ^ 0xF21 ^ (set as u64) << 48;
            let (x, y) = (place[0] / spread, place[1] / spread);
            let (i, j) = (down(x) as i64, down(y) as i64);
            for n in 0..9 {
                let (i, j) = (i + n % 3 - 1, j + n / 3 - 1);
                let [a, b, lot] = luck(own, i, j);
                // (All in metres of the short ones.)
                let off = [((x - i as f64) as f32 - a) * SPLITS as f32, ((y - j as f64) as f32 - b) * SPLITS as f32];
                let half = 9.0 + 30.0 * lot;
                // (Most are too far off, and need no more.)
                if off[0] * off[0] + off[1] * off[1] > half * half + 81.0 {
                    continue;
                }
                let middle = [(i as f64 + a as f64) * spread, (j as f64 + b as f64) * spread];
                let way = [0xF22, 0xF23].map(|key| smooth(self.seed ^ key, middle, 620.0) + 0.02);
                let down = way.map(|v| v / length(way));
                let (along, across) = (off[1] * down[0] - off[0] * down[1], off[0] * down[0] + off[1] * down[1]);
                let left = 1.0 - (along / half) * (along / half);
                if left <= 0.0 || across.abs() > 9.0 {
                    continue;
                }
                let wide = (0.7 + 3.4 * lot * lot) * left * much * if size > 1.0 { 0.7 } else { 1.0 };
                let across = across + 0.004 * along * along * (a - 0.5) + 1.7 * smooth(own ^ 0x7, place, 9.0 * size as f64) + 0.5 * smooth(own ^ 0x8, place, 2.4 * size as f64);
                let open = ramp((1.25 - across.abs() / wide.max(0.05)) / 0.6) * left.min(0.5) * 2.0 * (1.0 - ramp((small / wide.max(0.05) - 0.35) / 0.35));
                deep = deep.max(open * (3.0 + 11.0 * lot) * if size > 1.0 { 2.0 } else { 1.0 });
            }
        }
        deep * (1.0 - ramp((small - 0.6) / 0.7))
    }

    /// The prism a place is in, of those `wide` m wide that fill the land (all alike where `even` is 1, and of any shape where it is 0): how high it is (within 0.5 of 0), and how far its edge is (in widths).
    fn prism(&mut self, k: usize, [east, north]: [f64; 2], wide: f64, even: f32) -> (f32, f32) {
        let (x, y) = ((0.8 * east + 0.6 * north) / wide, (0.8 * north - 0.6 * east) / wide);
        let (i, j) = (down(x), down(y));
        let (x, y) = ((x - i) as f32, (y - j) as f32);
        let points = self.round(BANDS + k, [i as i64, j as i64]);
        let mut nearest = [(f32::MAX, 0.0); 2];
        for n in 0..9 {
            // (The more even, the closer each is to the middle of its cell.)
            let even = |at: f32, cell: usize| at + even * (cell as f32 - 0.5 - at);
            let (dx, dy) = (x - even(points.east[n / 4][n % 4], n / 3), y - even(points.north[n / 4][n % 4], n % 3));
            let far = (dx * dx + dy * dy).sqrt();
            if far < nearest[0].0 {
                nearest = [(far, points.high[n / 4][n % 4]), nearest[0]];
            } else if far < nearest[1].0 {
                nearest[1] = (far, 0.0);
            }
        }
        (nearest[0].1, nearest[1].0 - nearest[0].0)
    }

    /// How deep the round hollows of limestone are at a place (m).
    fn hollow(&mut self, [east, north]: [f64; 2]) -> f32 {
        let (x, y) = (east / HOLLOWS, north / HOLLOWS);
        let (i, j) = (down(x), down(y));
        let (x, y) = ((x - i) as f32, (y - j) as f32);
        let points = self.round(POINTS - 2, [i as i64, j as i64]);
        (0..9).map(|n| {
            let (four, k) = (n / 4, n % 4);
            // (Fewer than half the squares have one. They come in all sizes.)
            let wide = 0.55 * (points.high[four][k] - 0.02).max(0.0) + if points.high[four][k] > 0.02 { 0.08 } else { 0.0 };
            if wide == 0.0 {
                return 0.0;
            }
            let (dx, dy) = (x - points.east[four][k], y - points.north[four][k]);
            let in_it = (1.0 - (dx * dx + 1.4 * dy * dy) / (wide * wide)).max(0.0);
            DEEP * 2.0 * wide * HOLLOWS as f32 * in_it * in_it
        }).sum()
    }
}

/// How many cells wide a block of `fractured` is where the next wider ring has none of it.
const FRACTURES_LACK: f32 = 1.7;

/// How far cracks have let a wall wear back (m, about 0 on the mean) at a place whose axes lie along them: blocks of three sizes, each out or back as a whole, with sheer steps
/// between them, and a cleft along some of those. For a ring with cells of `step` m.
pub fn fractured(seed: u64, place: [f64; 2], sizes: [f64; 3], step: f32) -> f32 {
    let mut back = 0.0;
    for (k, wide) in sizes.into_iter().enumerate() {
        // (Not before a block is a cell or two wide: what goes at once in the next ring is then less than a cell.)
        let lacks = FRACTURES_LACK * step / wide as f32;
        let shown = (1.0 - lacks * lacks).max(0.0);
        if shown == 0.0 {
            break;
        }
        let own = seed ^ (k as u64) << 44;
        // (No two cracks are as far apart as the next two, and none is straight.)
        let at = [0, 1].map(|a| place[a] / wide + 1.5 * smooth(own ^ 0x31 ^ (a as u64) << 8, [place[a], 0.22 * place[1 - a]], 2.7 * wide) as f64 + 0.22 * smooth(own ^ 0x33 ^ (a as u64) << 8, place, 0.6 * wide) as f64);
        let cell = at.map(f64::floor);
        let f = [0, 1].map(|a| (at[a] - cell[a]) as f32);
        // (A step takes a cell or two: at once, the next ring had it elsewhere.)
        let soft = (0.7 * step / wide as f32).max(0.05);
        let [u, v] = f.map(|f| ramp((f - 0.5) / soft + 0.5));
        let of = |a: i64, b: i64| luck(own, cell[0] as i64 + a, cell[1] as i64 + b);
        let [a, b, c, d] = [of(0, 0), of(1, 0), of(0, 1), of(1, 1)];
        let out = (1.0 - v) * ((1.0 - u) * a[0] + u * b[0]) + v * ((1.0 - u) * c[0] + u * d[0]) - 0.5;
        // (A cleft goes as far as the two blocks beside it do.)
        let cleft = |f: f32, lot: f32| (1.0 - (f - 0.5).abs() / (1.7 * soft)).max(0.0) * ramp((lot - 0.55) / 0.3);
        let open = cleft(f[0], (1.0 - v) * a[1] + v * c[1]).max(cleft(f[1], (1.0 - u) * a[2] + u * b[2]));
        back += shown * wide as f32 * (0.20 * out + 0.08 * open);
    }
    back
}

/// How far apart the crests of dunes are, those that carry others and those (m).
const DUNES: [f64; 2] = [540.0, 118.0];
/// How steep sand lies where it slides.
const SLIDES: f32 = 0.60;

/// How high a dune stands at a place, `along` the wind and across it (m), and how much that is its lee side or near its crest, where no other lies (0 to 1). It rises slowly with the wind to a sharp crest that winds,
/// joins others and ends, and falls behind it as steeply as sand can lie. `shown`: how much of it a ring has, else its mean.
fn dune(seed: u64, at: [f64; 2], wide: f64, shown: f32) -> (f32, f32) {
    /// Which part of the way from one to the next is the side to the wind.
    const RISES: f32 = 0.56;
    // (A crest climbs to a peak here, and sinks into the sand there.)
    let much = 0.10 + 1.75 * ramp(0.5 + 1.25 * smooth(seed ^ 0x3, at, 1.5 * wide) + 0.5 * smooth(seed ^ 0x4, at, 0.7 * wide));
    let wish = 0.115 * wide as f32 * much;
    if shown <= 0.0 {
        return (0.35 * wish, 0.0);
    }
    // (How many crests lie before that place. They wind by half of the way to the next within one such way: the noises change fast across the wind, but slowly along it,
    // or crests turned back and closed round pits.)
    let count = |at: [f64; 2]| {
        let across = |along: f64, much: f64| [at[0] / along, at[1] / much];
        at[0] / wide + 1.7 * smooth(seed ^ 0x1, across(2.6, 1.15), wide) as f64 + 0.6 * smooth(seed ^ 0x2, across(1.5, 0.5), wide) as f64
    };
    // (Over a tenth of the way: a finer one jumped where a crest turns, and folded it into a wall.)
    let e = 0.1 * wide;
    let (own, on, over) = (count(at), count([at[0] + e, at[1]]), count([at[0], at[1] + e]));
    let steep = (length([(on - own) as f32, (over - own) as f32]) / e as f32).max(0.3 / wide as f32);
    let f = (own - down(own)) as f32;
    // (No higher than its lee side has room for.)
    let high = wish.min(SLIDES * (1.0 - RISES) / (1.45 * steep));
    let (stands, slides) = if f < RISES {
        let t = f / RISES;
        (high * t * t * (2.3 - 1.3 * t), ramp((t - 0.6) / 0.4))
    } else {
        // Sand slides down the upper part, and its foot runs out into a hollow. (Plane down to a crease, all lee sides had one light, and looked like painted ribbons.)
        let left = high - SLIDES * (f - RISES) / steep;
        let foot = 0.45 * high;
        let left = if left > foot { left } else { foot * (0.5 + 0.5 * left / foot).max(0.0).powi(2) };
        (left, ramp(left / (0.5 * high).max(1e-3)))
    };
    // (A low one keeps those it carries: they came back within a few metres behind it, as a cliff.)
    let slides = slides * ramp(high / (0.05 * wide as f32));
    (shown * stands + (1.0 - shown) * 0.35 * wish, shown * slides)
}

/// How wide the columns of a steep face of ice are, and how deep the clefts between them (m).
const FLUTES: [(f64, f32); 4] = [(97.0, 36.0), (38.0, 15.0), (13.0, 6.0), (4.2, 1.8)];
/// How far a face of ice is cut back at a place (m): deep clefts here, and hardly any where a slab came off whole.
pub fn flutes(seed: u64, place: [f64; 2], step: f32) -> f32 {
    FLUTES.into_iter().enumerate().map(|(k, (wide, deep))| {
        let much = 0.15 + 1.5 * ramp(0.45 + 1.6 * smooth(seed ^ 0x5B ^ (k as u64) << 32, place, 3.4 * wide));
        much * deep * (blades(seed ^ (k as u64) << 44, place, wide, step, 0.0) / (0.42 * wide as f32) - 0.52)
    }).sum()
}

/// How wide the blades of torn ice are (m).
pub const BLADES: [f64; 4] = [67.0, 29.0, 12.0, 4.6];

/// How far under the highest tips the ice is (m), torn into points `wide` m wide with clefts between them. Cells too wide to show them have their mean.
/// `soft`: how much where two of them meet is rounded (0: a sharp edge), or its light would change along a line on calm ice.
pub fn blades(seed: u64, place: [f64; 2], wide: f64, step: f32, soft: f32) -> f32 {
    const MEAN: f32 = 0.52;
    let lacks = FRACTURES_LACK * step / wide as f32;
    let shown = (1.0 - lacks * lacks).max(0.0);
    let mut low = MEAN;
    if shown > 0.0 {
        // (Bent, and twice as long as wide, one way here and another there.)
        let at = [0, 1].map(|a| place[a] / wide + 0.9 * smooth(seed ^ 0x41 ^ (a as u64) << 8, place, 2.3 * wide) as f64);
        let (i, j) = (down(at[0]), down(at[1]));
        let turn = 1.6 * smooth(seed ^ 0x43, place, 9.0 * wide);
        low = f32::MAX;
        for n in 0..9 {
            let (a, b) = (i as i64 + n % 3 - 1, j as i64 + n / 3 - 1);
            let [e, m, lot] = luck(seed, a, b);
            let (x, y) = ((at[0] - a as f64) as f32 - e, (at[1] - b as f64) as f32 - m);
            let long = x + turn * y;
            let own = (long * long + 0.45 * y * y).sqrt() + 0.35 * lot;
            let near = (soft - (low - own).abs()).max(0.0);
            low = low.min(own) - if soft > 0.0 { near * near / (4.0 * soft) } else { 0.0 };
        }
        low = MEAN + shown * (low.min(1.1) - MEAN);
    }
    0.42 * wide as f32 * low
}

/// Ice that has broken off a glacier and floats: how high a place of it stands over the water (m), or none. `many`: how much of the water has some, 0 to 1.
pub fn floats(seed: u64, place: [f64; 2], many: f32, step: f32) -> Option<f32> {
    let mut high = 0.0f32;
    for (k, wide) in [90.0f64, 26.0, 8.0].into_iter().enumerate() {
        // (Its largest are a third as wide as that.)
        let shown = 1.0 - ramp((14.0 * step / wide as f32 - 1.0) / 1.5);
        if shown <= 0.0 {
            break;
        }
        let own = seed ^ 0xBE26 ^ (k as u64) << 44;
        let (i, j) = (down(place[0] / wide) as i64, down(place[1] / wide) as i64);
        for n in 0..9 {
            let (a, b) = (i + n % 3 - 1, j + n / 3 - 1);
            let [e, m, lot] = luck(own, a, b);
            let [there, turn, tall] = luck(own ^ 0x51, a, b);
            if there > 0.5 * many {
                continue;
            }
            let half = wide as f32 * (0.07 + 0.16 * lot * lot) * shown;
            let (x, y) = ((place[0] - (a as f64 + e as f64) * wide) as f32, (place[1] - (b as f64 + m as f64) * wide) as f32);
            let skew = 1.6 * (turn - 0.5);
            let ragged = 0.35 * smooth(own ^ 0x52, place, 0.8 * half.max(0.5) as f64);
            let off = ((x + skew * y).powi(2) + (1.0 + turn) * y * y).sqrt() / half + ragged;
            if off < 1.0 {
                // (Steep sides, and a top that leans.)
                high = high.max(half * (0.25 + 0.55 * tall) * ramp((1.0 - off) / 0.45) * (1.0 + 0.45 * x / half));
            }
        }
    }
    (high > 0.05).then_some(high)
}

/// Which part of all places have less than a place has, of a noise `wide` m wide: any number from 0 to 1 is as common as any other.
pub fn rank(seed: u64, place: [f64; 2], wide: f64) -> f32 {
    ramp((smooth(seed, place, wide) + 0.4 * smooth(seed ^ 0xFF_0000, place, 0.3 * wide)) / 0.865 + 0.5)
}

/// How far from its place the rock is looked up (m), east and north: the borders of rocks are only known to 328 m, and would run straight.
pub fn astray(seed: u64, place: [f64; 2]) -> [f64; 2] {
    [0xEA57, 0x0_4074].map(|key| ASTRAY * (smooth(seed ^ key, place, 260.0) + 0.5 * smooth(seed ^ key ^ 0xFF_0000, place, 70.0)) as f64)
}

/// How high harder rock stands out of a hill (m).
pub const STANDS: f32 = 3.2;

/// How much of such a slope is too steep for grass, whatever the tiles say of it: they tell bare rock on cells wider than a wall.
pub fn sheer(slope: f32) -> f32 {
    ramp((slope - 0.85) / 0.45)
}

/// How much of the rock shows through the sand: none in a sand sea, where it lay about as grey plates in the hollows between dunes.
pub fn bared(way: Way) -> f32 {
    1.0 - ramp((way.dunes - 0.5) / 0.4)
}

/// How likely an outcrop is on such a slope of such rock.
fn hard(slope: f32, way: Way) -> f32 {
    bared(way) * way.outcrop * (0.25 * ramp((slope - 0.05) / 0.1) + 0.75 * ramp((slope - 0.14) / 0.3))
}

/// Where harder parts of the rock wore slower than what was round them, and stand out of a hill with no soil on them: 0 to 1.
/// `high` is how high the tiles' land is there (m).
pub fn outcrop(seed: u64, place: [f64; 2], slope: f32, high: f32, way: Way) -> f32 {
    let hard = hard(slope, way);
    if hard <= 0.0 {
        return 0.0;
    }
    // A hard bed comes out all along a hill at about one height, here and there; what has no beds (granite) comes out in heaps.
    let beds = way.ledge.min(way.crack);
    let lie = high as f64 + 0.09 * place[0] + 0.05 * place[1];
    // (Every place of the land comes here, and most have none. The first noise alone tells that of many: none goes past 0.5.)
    let wide = 0.7 * smooth(seed ^ 0xBA3, place, 130.0);
    if wide + 0.251 + 0.125 * beds.abs() - 0.34 + 0.2 * hard < 0.0 {
        return 0.0;
    }
    let bed = smooth(seed ^ 0xBA2, [lie, 0.0], 24.0);
    // (No narrower than some cells of the maps that colour it, of 20 m: narrower ones stood there green.)
    let heap = wide + 0.5 * smooth(seed ^ 0xBA4, place, 58.0);
    ramp((heap + 0.25 * beds * bed - 0.34 + 0.2 * hard) / 0.13) * ramp(hard * 3.0)
}

/// Which share of such land has outcrops, where cells are too wide to tell them.
pub fn outcrops(slope: f32, way: Way) -> f32 {
    let hard = hard(slope, way);
    0.15 * hard * (0.4 + 0.6 * hard)
}

/// Where things come in patches: a noise some tens of metres wide, mostly within 0.5 of 0.
pub fn patch(seed: u64, place: [f64; 2]) -> f32 {
    0.7 * smooth(seed ^ 0x9A7C, place, 90.0) + 0.3 * smooth(seed ^ 0x9A7D, place, 24.0)
}

/// The most of `astray`, and more.
pub const ASTRAY: f64 = 260.0;

/// A smooth noise with bumps `wide` m wide, mostly within 0.5 of 0.
pub(super) fn smooth(seed: u64, [east, north]: [f64; 2], wide: f64) -> f32 {
    let (x, y) = (east / wide, north / wide);
    let (i, j) = (down(x), down(y));
    let (u, v) = (ramp((x - i) as f32), ramp((y - j) as f32));
    let [a, b, c, d] = corners(seed, i as i64, j as i64);
    (1.0 - v) * ((1.0 - u) * a + u * b) + v * ((1.0 - u) * c + u * d)
}

/// A cell of a noise, and what it is at its four corners.
type Corners = (u64, i64, i64, [f32; 4]);
/// How many cells each thread keeps.
const KEPT: usize = 256;

thread_local! {
    /// The cells of noises met last, each where its numbers put it: places beside each other are mostly in the same, of some tens of noises.
    static CORNERS: [std::cell::Cell<Corners>; KEPT] = const { [const { std::cell::Cell::new((0, i64::MIN, i64::MIN, [0.0; 4])) }; KEPT] };
}

/// `smooth` at the corners of a cell.
#[inline(always)]
fn corners(seed: u64, i: i64, j: i64) -> [f32; 4] {
    let at = (seed ^ (i as u64) << 1 ^ (j as u64) << 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56;
    CORNERS.with(|kept| {
        let kept = &kept[at as usize];
        let (s, a, b, found) = kept.get();
        if (s, a, b) == (seed, i, j) {
            return found;
        }
        let found = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| luck(seed, i + a, j + b)[0] - 0.5);
        kept.set((seed, i, j, found));
        found
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rocks::CLIMATES;

    const WAY: Way = Way { gully: 1.0, ledge: 1.0, mound: 1.0, crack: 1.0, outcrop: 1.0, ..Way::NONE };

    /// A ring's small relief is that of the next with its narrowest band more, which is under a cell of the next one high.
    #[test]
    fn a_ring_hands_over_little_to_the_next() {
        for k in 0..2000 {
            let place = [31_000.0 + 7.3 * k as f64, 52_000.0 + 3.1 * k as f64];
            for step in [0.64, 2.56, 10.24] {
                // (On a wall, what counts is how far the face moves, not how far up.)
                for rise in [[0.5f32, 0.3], [2.4, 1.5]] {
                    let of = |step: f64| Near::new(5, [0; 2]).at(place, rise, 1.0, 900.0, WAY, step);
                    let apart = (of(step) - of(2.0 * step)).abs() / length(rise).max(1.0);
                    assert!(apart < step as f32, "{apart} m between cells of {step} m and the next, where the land rises by {rise:?}");
                }
            }
        }
    }

    const LIVED: [&str; 20] = ["sand sea", "hot desert", "tundra", "alpine", "moor and peat bog", "tropical high moor", "swamp", "wetland", "flooded grassland", "mangrove", "fertile valley", "taiga", "temperate forest", "rainforest", "savanna", "glacier", "ice", "salt flat", "badlands", "lava field"];

    /// So with what only a biome has. (A few places in a thousand may change by more: the side of a termites' hill.)
    #[test]
    fn a_ring_hands_over_the_habits_of_biomes() {
        let mut bad = Vec::new();
        for biome in LIVED {
            let way = way(5, Climate::Mild).and(&habit(biome), 1.0);
            for step in [0.08, 0.16, 0.32, 0.64, 1.28, 2.56, 5.12] {
                for rise in [[0.008f32, 0.005], [0.12, 0.08], [0.4, 0.2]] {
                    let mut apart: Vec<f32> = (0..3000).map(|k| {
                        let place = [31_000.0 + 7.3 * k as f64, 52_000.0 + 3.1 * k as f64];
                        let of = |step: f64| Near::new(5, [0; 2]).at(place, rise, 0.0, 900.0, way, step);
                        (of(step) - of(2.0 * step)).abs()
                    }).collect();
                    apart.sort_by(f32::total_cmp);
                    let most = apart[apart.len() * 995 / 1000];
                    if most > step as f32 {
                        bad.push(format!("{biome}: {most:.2} m between cells of {step} m and the next, where the land rises by {rise:?}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// So with the cracks that part a wall, and with the soft beds that are hollowed out of it.
    #[test]
    fn a_ring_hands_over_cracks_and_hollows() {
        for step in [0.08f32, 0.16, 0.32, 0.64, 1.28, 2.56, 5.12] {
            let mut apart: Vec<f32> = (0..6000).map(|k| {
                let place = [31_000.0 + 7.3 * k as f64, 52_000.0 + 3.1 * k as f64];
                let of = |step: f32| fractured(5, place, [58.0, 22.0, 8.0], step);
                (of(step) - of(2.0 * step)).abs()
            }).collect();
            apart.sort_by(f32::total_cmp);
            let most = apart[apart.len() * 98 / 100];
            assert!(most < 1.35 * step, "cracks: {most} m between cells of {step} m and the next");
        }
        for step in [8.0f32, 16.0, 32.0, 64.0] {
            let mut apart: Vec<f32> = (0..6000).map(|k| {
                let of = |step: f32| 230.0 * (1.0 - (step / 140.0).powi(2)).max(0.0) * crate::world::strata::hollowed(Column::Limestone, 37.0 * k as f32, step);
                (of(step) - of(2.0 * step)).abs()
            }).collect();
            apart.sort_by(f32::total_cmp);
            let most = apart[apart.len() * 98 / 100];
            assert!(most < 1.35 * step, "hollows: {most} cm between cells of {step} cm and the next");
        }
    }

    #[test]
    fn gullies_run_down_the_slope() {
        let rise = [0.6, 0.0];
        let (mut along, mut across) = (0.0, 0.0);
        for k in 0..4000 {
            let [e, n] = [37.0 * (k % 80) as f64, 53.0 * (k / 80) as f64];
            // (The widest band alone: the others run down it.)
            let here = Near::new(5, [0; 2]).at([e, n], rise, 1.0, 900.0, WAY, 20.0);
            along += (Near::new(5, [0; 2]).at([e + 8.0, n], rise, 1.0, 900.0, WAY, 20.0) - here).abs();
            across += (Near::new(5, [0; 2]).at([e, n + 8.0], rise, 1.0, 900.0, WAY, 20.0) - here).abs();
        }
        assert!(across > 1.8 * along, "{across} across, {along} along");
    }

    /// Chunks begin their rows at other places: what was kept on the way must not tell.
    #[test]
    fn a_place_is_the_same_whichever_way_it_is_come_to() {
        let mut near = Near::new(5, [0; 2]);
        for k in 0..5000 {
            let place = [31_000.0 + 1.7 * (k % 70) as f64, 52_000.0 + 1.7 * (k / 70) as f64];
            let of = |near: &mut Near| near.at(place, [0.5, 0.3], 0.8, 900.0, WAY, 0.16);
            assert_eq!(of(&mut near), of(&mut Near::new(5, [0; 2])));
        }
    }

    #[test]
    fn turns_are_sines() {
        for k in -1000..=1000 {
            let u = k as f32 / 1000.0;
            let ((s, c), (sin, cos)) = (turns(u), (std::f32::consts::TAU * u).sin_cos());
            assert!((s - sin).abs() < 2e-4 && (c - cos).abs() < 2e-4, "{u} turns: {s} for {sin}, {c} for {cos}");
        }
    }

    /// Far cells are told a share, near ones the outcrops: a hill must keep as much rock as one comes to it.
    #[test]
    fn as_many_outcrops_from_far_as_from_near() {
        for (rock, slope) in [(3, 0.1), (3, 0.2), (3, 0.6), (0, 0.2), (0, 0.4), (5, 0.25), (22, 0.6)] {
            let count = 60_000;
            let near: f32 = (0..count).map(|k| {
                let place = [31_000.0 + 23.0 * (k % 300) as f64, 52_000.0 + 23.0 * (k / 300) as f64];
                outcrop(5, place, slope, 400.0 + slope * 23.0 * (k % 300) as f32, way(rock, Climate::Mild))
            }).sum::<f32>() / count as f32;
            let far = outcrops(slope, way(rock, Climate::Mild));
            assert!((near - far).abs() < 0.015, "rock {rock}, slope {slope}: {near} near, {far} far");
        }
    }

    /// The same, for the own shapes of each rock and climate, on walls and on level ground, bare or not.
    #[test]
    fn rocks_hand_over_little_too() {
        for rock in 0..26 {
            for climate in CLIMATES {
                let way = way(rock, climate);
                for k in 0..300 {
                    let place = [31_000.0 + 73.3 * k as f64, 52_000.0 + 31.1 * k as f64];
                    for step in [0.64, 1.28, 2.56, 5.12, 10.24] {
                        for (rise, bare) in [([0.02f32, 0.03], 0.0), ([0.02, 0.03], 1.0), ([0.2, 0.15], 0.1), ([0.5, 0.3], 1.0), ([2.4, 1.5], 1.0)] {
                            let of = |step: f64| Near::new(5, [0; 2]).at(place, rise, bare, 900.0, way, step);
                            let apart = (of(step) - of(2.0 * step)).abs() / length(rise).max(1.0);
                            assert!(apart < 1.35 * step as f32, "{apart} m between cells of {step} m and the next, rock {rock}, {climate:?}, rising by {rise:?}, bare {bare}");
                        }
                    }
                }
            }
        }
    }
}
