//! Crags: hard rock that was left standing where all round it wore down. Plugs and needles on mountains and their crests, in groups, each a
//! heap of blocks with flat faces that lean against each other, as the cracks of that country part them.
//!
//! Joints decide where spires stand (City of Rocks, the Needles of Canyonlands): two or three ways that cracks go, at about right angles, the same over
//! a whole country. So a block is what lies under some planes: its walls look along those ways, and planes that lean cut its top. The highest
//! block at a place is the ground there. No noise makes such edges.
//!
//! A crag stands on the finest tiles' land, whatever the ring that asks: they are found for a square of the map at a time (`Read`).

use crate::world::atlas::Atlas;
use crate::world::detail::{self, luck, ramp, rank, smooth, turns};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Cells of the finest tiles in a square, and how many beyond it the land is known.
const SIDE: i64 = 32;
const BEYOND: i64 = 14;
const WIDE: usize = (SIDE + 2 * BEYOND) as usize;
/// Squares that are kept.
const KEPT: usize = 6_000;
/// The furthest any crag reaches from its middle (m).
const REACH: f32 = 430.0;
/// The two sorts of them, crags and needles: how far apart they stand at the least (m), and the least and the most they are wide, from the middle (m).
const SORTS: [(f64, [f32; 2]); 2] = [(430.0, [42.0, 125.0]), (190.0, [9.0, 34.0])];
/// How steep their rubble lies.
const RUBBLE: f32 = 0.66;

/// A plane over the land: how high it is at the crag's middle, and how much lower for each metre east and north.
type Plane = [f32; 3];

/// What lies under all of its planes.
struct Block {
    /// Its middle from the crag's (m), how far from there it may be as high as its top, that, and how much lower it is at the least for each metre further.
    off: [f32; 2],
    wide: f32,
    top: f32,
    falls: f32,
    planes: Vec<Plane>,
}

pub struct Crag {
    /// Its middle on the map (m), and how far it reaches from there.
    at: [f64; 2],
    reach: f32,
    /// How wide its needles are: rings of wider cells leave it out.
    thin: f32,
    high: f32,
    /// The sine and the cosine of the way its cracks go.
    way: [f32; 2],
    /// Where its middle stands, for its rubble, how high that lies there and how far it goes.
    foot: [f32; 2],
    /// How wide it is from its middle, and how much of it frost and wind have broken.
    wide: f32,
    ruin: f32,
    blocks: Vec<Block>,
}

#[derive(Default)]
pub struct Read(Mutex<HashMap<[i64; 2], Arc<OnceLock<Vec<Arc<Crag>>>>>>);

/// Those that reach some places, and which of them reach each square of `BIN` m there.
/// (The map of the ground asks for thousands at once: with all of them looked through for each place, a mountain took 30 s to load, not 10.)
pub struct Crags {
    all: Vec<Arc<Crag>>,
    first: [i64; 2],
    wide: usize,
    bins: Vec<Vec<u16>>,
}

const BIN: f64 = 160.0;

/// What they make of a place.
pub struct Told {
    /// How high their rock stands (m), far under the ground where there is none.
    pub top: f32,
    /// And their rubble.
    pub rubble: f32,
    /// How much of a wall that rock is, 0 to 1: nothing on a top.
    pub wall: f32,
}

/// How wide the columns are that a crag is broken into, for its own width, and how many cells wide they are where a ring has none of them.
const COLUMNS: [f32; 2] = [0.13, 0.36];
const COLUMNS_LACK: f32 = 1.7;

const NONE: f32 = -1.0e6;

impl Read {
    /// The crags that reach a box of the map (m from its south-west corner). None: there are none.
    pub fn near(&self, atlas: &Atlas, lo: [f64; 2], hi: [f64; 2]) -> Option<Crags> {
        let square = ((SIDE << atlas.about.finest) as f64) * 0.01;
        let first = lo.map(|v| ((v - REACH as f64) / square).floor() as i64);
        let last = hi.map(|v| ((v + REACH as f64) / square).floor() as i64);
        let mut out = Vec::new();
        for j in first[1]..=last[1] {
            for i in first[0]..=last[0] {
                // (Many threads ask for the same one at once: the first makes it and the others wait.)
                let square = {
                    let mut kept = self.0.lock().unwrap();
                    if kept.len() >= KEPT {
                        kept.clear();
                    }
                    kept.entry([i, j]).or_default().clone()
                };
                out.extend(square.get_or_init(|| make(atlas, [i, j])).iter().filter(|c| (0..2).all(|a| c.at[a] + c.reach as f64 > lo[a] && c.at[a] - (c.reach as f64) < hi[a])).cloned());
            }
        }
        if out.is_empty() {
            return None;
        }
        let bin = |v: f64| (v / BIN).floor() as i64;
        let (first, last) = (lo.map(bin), hi.map(bin));
        let [wide, high] = [0, 1].map(|a| (last[a] - first[a] + 1) as usize);
        let mut bins = vec![Vec::new(); wide * high];
        for (n, crag) in out.iter().enumerate() {
            let [across, up] = [0, 1].map(|a| bin(crag.at[a] - crag.reach as f64).max(first[a])..=bin(crag.at[a] + crag.reach as f64).min(last[a]));
            for j in up {
                for i in across.clone() {
                    bins[(i - first[0]) as usize + (j - first[1]) as usize * wide].push(n as u16);
                }
            }
        }
        Some(Crags { all: out, first, wide, bins })
    }
}

/// How the crags of a rock look: what of it breaks, and which way.
struct Style {
    /// How likely some of it stands, against others.
    hard: f32,
    /// How high crags are for their width, the least and the most.
    high: [f32; 2],
    /// How wide each block is for that, the same way, and how many there are.
    thin: [f32; 2],
    many: [f32; 2],
    /// How much longer than wide the whole is, and each block.
    row: [f32; 2],
    long: [f32; 2],
    /// How steep walls are, and the planes that cut the tops.
    walls: [f32; 2],
    tops: [f32; 2],
    /// How much lower the blocks are toward the rim, how even their heights are (0 to 1), and which share of their corners is broken off.
    falls_off: f32,
    even: f32,
    corners: f32,
    /// How steep its beds or leaves lie, that its backs follow, all one way. 0: they do not show.
    dips: f32,
    /// How readily it breaks into columns, some of them fallen.
    breaks: f32,
}

const NEEDLES: Style = Style { hard: 1.15, high: [2.0, 3.6], thin: [0.14, 0.32], many: [9.0, 20.0], row: [1.2, 2.6], long: [1.0, 1.6], walls: [3.6, 10.0], tops: [0.9, 2.6], falls_off: 0.72, even: 0.45, corners: 0.7, dips: 0.0, breaks: 0.8 };

/// The style of a rock, by its number in `rock.rs` of world-builder. None: too soft to stand.
fn style(rock: i32) -> Option<Style> {
    Some(match rock {
        // Granite: tall needles in rows, long smooth faces.
        0 => NEEDLES,
        // Gneiss: stouter, their beds aslant.
        8 => Style { hard: 1.0, high: [1.4, 2.4], thin: [0.22, 0.45], many: [6.0, 13.0], tops: [0.6, 1.6], dips: 0.45, ..NEEDLES },
        // Dolomite: towers with sheer walls and ragged level tops, close together.
        4 => Style { hard: 1.25, high: [1.9, 3.2], thin: [0.20, 0.42], many: [8.0, 17.0], row: [1.0, 2.2], walls: [5.0, 13.0], tops: [0.15, 0.9], falls_off: 0.6, even: 0.35, corners: 0.35, breaks: 1.3, ..NEEDLES },
        // Limestone: broad ramparts, their tops level with the beds.
        3 => Style { hard: 1.0, high: [1.1, 2.0], thin: [0.28, 0.55], many: [6.0, 13.0], row: [1.4, 3.2], long: [1.0, 2.2], walls: [4.0, 11.0], tops: [0.08, 0.6], falls_off: 0.55, even: 0.5, corners: 0.4, dips: 0.0, breaks: 1.1 },
        // Marble: few and low, rounded.
        25 => Style { hard: 0.7, high: [0.9, 1.7], thin: [0.25, 0.5], many: [4.0, 9.0], walls: [2.6, 6.0], corners: 1.0, breaks: 0.6, ..NEEDLES },
        // Sandstone: fins side by side, long and thin, all of about one height.
        5 | 18 => Style { hard: 0.75, high: [0.9, 1.7], thin: [0.10, 0.24], many: [8.0, 17.0], row: [1.0, 1.8], long: [2.4, 5.0], walls: [5.0, 13.0], tops: [0.05, 0.45], falls_off: 0.35, even: 0.75, corners: 0.3, dips: 0.0, breaks: 0.7 },
        // Conglomerate: fat thumbs without a joint, all corners off.
        19 => Style { hard: 1.0, high: [1.5, 2.6], thin: [0.26, 0.46], many: [5.0, 12.0], long: [1.0, 1.2], walls: [3.0, 8.0], tops: [0.5, 1.1], falls_off: 0.45, even: 0.5, corners: 2.0, breaks: 0.45, ..NEEDLES },
        // Quartzite: low broken stairs of sharp blocks.
        21 => Style { hard: 1.1, high: [0.9, 1.8], thin: [0.14, 0.34], many: [14.0, 24.0], tops: [0.3, 1.8], falls_off: 0.7, even: 0.2, corners: 0.9, dips: 0.3, breaks: 1.3, ..NEEDLES },
        // Schist and slate: thin blades that lean all one way, like the back of a dragon.
        6 | 7 => Style { hard: 0.95, high: [1.0, 2.0], thin: [0.09, 0.20], many: [10.0, 20.0], row: [1.8, 4.0], long: [2.0, 4.0], walls: [3.4, 8.0], tops: [0.7, 2.0], falls_off: 0.65, even: 0.3, corners: 0.4, dips: 1.25, breaks: 0.8 },
        // Basalt and andesite: the plug of an old volcano, one mass of columns with a top almost level.
        1 | 2 => Style { hard: 1.0, high: [1.5, 2.7], thin: [0.30, 0.50], many: [7.0, 14.0], row: [1.0, 1.2], long: [1.0, 1.25], walls: [4.0, 9.0], tops: [0.05, 0.5], falls_off: 0.42, even: 0.75, corners: 1.5, dips: 0.0, breaks: 0.9 },
        // Rhyolite: a wood of thin spires.
        24 => Style { hard: 1.15, high: [1.5, 2.8], thin: [0.09, 0.20], many: [15.0, 26.0], row: [1.0, 1.8], long: [1.0, 1.3], tops: [0.8, 2.6], falls_off: 0.5, even: 0.3, corners: 1.0, ..NEEDLES },
        _ => return None,
    })
}

/// The finest tiles' land round a square.
struct Land {
    seed: u64,
    cell: f64,
    /// Its corner on the map (m).
    corner: [f64; 2],
    high: Vec<f32>,
}

impl Land {
    fn at(&self, place: [f64; 2]) -> f32 {
        let at = [0, 1].map(|a| ((place[a] - self.corner[a]) / self.cell - 0.5).clamp(0.0, WIDE as f64 - 1.001));
        let (i, j) = (at[0] as usize, at[1] as usize);
        let (f, g) = ((at[0] - i as f64) as f32, (at[1] - j as f64) as f32);
        let of = |i: usize, j: usize| self.high[i + j * WIDE];
        (1.0 - g) * ((1.0 - f) * of(i, j) + f * of(i + 1, j)) + g * ((1.0 - f) * of(i, j + 1) + f * of(i + 1, j + 1))
    }

    /// How much it rises for each metre, over some hundred.
    fn slope(&self, [x, y]: [f64; 2]) -> f32 {
        let across = |a: [f64; 2], b: [f64; 2]| (self.at(a) - self.at(b)) / 180.0;
        across([x + 90.0, y], [x - 90.0, y]).hypot(across([x, y + 90.0], [x, y - 90.0]))
    }

    /// The heights on a circle round a place.
    fn round(&self, place: [f64; 2], far: f32) -> [f32; 16] {
        std::array::from_fn(|k| {
            let (s, c) = turns(k as f32 / 8.0 - 1.0);
            self.at([place[0] + (far * c) as f64, place[1] + (far * s) as f64])
        })
    }
}

fn make(atlas: &Atlas, square: [i64; 2]) -> Vec<Arc<Crag>> {
    let seed = atlas.about.seed as u64;
    let cell = (1i64 << atlas.about.finest) as f64 * 0.01;
    let first = square.map(|v| v * SIDE - BEYOND);
    let Some(high) = atlas.crag_cells(first, WIDE) else { return Vec::new() };
    let land = Land { seed, cell, corner: first.map(|v| v as f64 * cell), high };
    let ends = square.map(|v| [(v * SIDE) as f64 * cell, ((v + 1) * SIDE) as f64 * cell]);
    let mut out = Vec::new();
    let mut rivers = None;
    for (sort, &(apart, sizes)) in SORTS.iter().enumerate() {
        let own = seed ^ 0xC4A6 ^ (sort as u64) << 40;
        let of = ends.map(|e| e.map(|v| (v / apart).floor() as i64));
        for j in of[1][0]..=of[1][1] {
            for i in of[0][0]..=of[0][1] {
                let [a, b, lot] = luck(own, i, j);
                let at = [(i as f64 + a as f64) * apart, (j as f64 + b as f64) * apart];
                if (0..2).any(|k| at[k] < ends[k][0] || at[k] >= ends[k][1]) {
                    continue;
                }
                let base = land.at(at);
                // Only on mountains: not in what is lower than all round it, for valleys to stay open.
                let (near, far) = (land.round(at, 130.0), land.round(at, 330.0));
                let mean = |of: &[f32]| of.iter().sum::<f32>() / of.len() as f32;
                let relief = far.iter().chain(&near).fold(0.0f32, |most, h| most.max((h - base).abs()));
                let crest = (base - mean(&near)) / 40.0 + (base - mean(&far)) / 130.0;
                // (A country of them is some kilometres wide, and in it they stand where the rock is hardest. Needles also stand on crests elsewhere.)
                let country = ramp((rank(seed ^ 0xC4A7, at, 11_000.0) - 0.48) / 0.22);
                let harder = rank(seed ^ 0xC4A8, at, 850.0);
                let likely = [country * ramp(harder * 1.5 - 0.35), (0.25 + 0.75 * country) * ramp(crest * 0.9 - 0.1) + country * ramp(harder * 1.8 - 0.75)][sort];
                // (On level ground they were tents on a meadow.)
                let leans = land.slope(at);
                let much = likely * ramp((leans - 0.12) / 0.2 + 1.2 * crest.max(0.0)) * ramp((relief - 70.0) / 150.0) * ramp(0.75 + 0.5 * crest) * ramp((base - 25.0) / 60.0);
                if much < 0.02 || lot > much * [1.4, 0.8][sort] {
                    continue;
                }
                let Some(style) = style(atlas.rock_of(at)) else { continue };
                let size = (0.35 + 0.65 * luck(own ^ 0x51, i, j)[0]) * (0.45 + 0.55 * much) * style.hard;
                if size < 0.25 {
                    continue;
                }
                // (Wind and frost take most from what stands highest: on a crest only small and broken ones are left.)
                let open = ramp((crest - 0.05) / 0.9);
                let wide = (sizes[0] + (sizes[1] - sizes[0]) * ((size - 0.25) / 0.75).min(1.0)) * (1.0 - 0.45 * open);
                // (Water has its way through: no crag in a bed.)
                let rivers = rivers.get_or_insert_with(|| {
                    let out = REACH as f64;
                    atlas.rivers(ends.map(|e| e[0] - out), ends.map(|e| e[1] + out), 10.24)
                });
                if rivers.as_ref().is_some_and(|r| r.comes_near(at, 1.9 * wide + 12.0)) {
                    continue;
                }
                // On hills they are low, and never one alone: a small massif of some, each of its own size and shape. (A tower on a meadow looked put there.)
                let hill = 1.0 - ramp((relief - 200.0) / 220.0);
                let Some(first) = crag(own ^ 0xB10C, [i, j], at, wide, open, hill, &land, sort, &style) else { continue };
                let mut lots = Lots { seed: own ^ 0x3A551F, cell: [i, j], n: 0 };
                let more = if hill > 0.1 { 3 + (4.0 * lots.next()) as usize } else { 0 };
                out.push(Arc::new(first));
                let way = lots.next();
                for k in 0..more {
                    // (Along a row, more or less: the hard rock goes on under the land.)
                    let (s, c) = turns({ let turn = way + 0.5 * (k % 2) as f32 + 0.30 * (lots.next() - 0.5); turn - (turn + 0.5).floor() });
                    let own_wide = wide * hill.sqrt() * (0.38 + 0.55 * lots.next());
                    let far = (wide * (1.25 + 0.65 * (k / 2) as f32 + 0.6 * lots.next())).min(270.0);
                    let at = [at[0] + (far * c) as f64, at[1] + (far * s) as f64];
                    if own_wide < 4.0 || rivers.as_ref().is_some_and(|r| r.comes_near(at, 1.9 * own_wide + 12.0)) {
                        continue;
                    }
                    let one = crag(own ^ 0xB10D ^ (k as u64) << 36, [i, j], at, own_wide, open, hill, &land, sort, &style);
                    // (`Read` looks no further than that for what stands in another square.)
                    out.extend(one.filter(|c| c.reach + far < REACH).map(Arc::new));
                }
            }
        }
    }
    out
}

/// Lots for one crag, one after the other.
struct Lots {
    seed: u64,
    cell: [i64; 2],
    n: u64,
}

impl Lots {
    fn next(&mut self) -> f32 {
        self.n += 1;
        luck(self.seed ^ self.n << 20, self.cell[0], self.cell[1])[0]
    }
}

#[allow(clippy::too_many_arguments)]
fn crag(seed: u64, cell: [i64; 2], at: [f64; 2], wide: f32, open: f32, hill: f32, land: &Land, sort: usize, style: &Style) -> Option<Crag> {
    let mut lots = Lots { seed, cell, n: 0 };
    let from = |[least, most]: [f32; 2], lot: f32| least + (most - least) * lot;
    // (The ways cracks go turn slowly from one country to the next.)
    let turn = joints(land.seed, at);
    let base = land.at(at);
    let high = wide * from(style.high, lots.next()) * [1.0, 1.2][sort] * (1.0 - 0.68 * hill);
    let top = base + high;
    // (On a face as steep as they are, leaning walls would only end far below.)
    let steep = if land.slope(at) < 0.55 { 1.0 } else { 1.5 };
    // (Beds lean one way over a country, whichever way the slope goes.)
    let dip = turn + 0.25 * (luck(land.seed ^ 0xD19, (at[0] / 23_000.0) as i64, (at[1] / 23_000.0) as i64)[0] * 4.0).floor();
    let row = from(style.row, lots.next());
    // (Leaves stand on edge along the row, cracks go either way.)
    let along = if style.dips > 0.0 { dip + 0.25 } else if lots.next() < 0.5 { turn + 0.25 } else { turn };
    let round = |turn: f32| turns(turn - (turn + 0.5).floor());
    let (sin, cos) = round(along);
    // Blocks side by side, the highest in the middle. (One large block was a tent on a meadow.)
    let many = (from(style.many, lots.next()) * [1.0, 0.42][sort]).max(2.0) as usize;
    let mut blocks = Vec::with_capacity(many);
    for k in 0..many {
        let out = if k == 0 { 0.0 } else { (0.05 + 0.95 * lots.next()).sqrt() };
        let (s, c) = round(lots.next());
        let (u, v) = (wide * out * c * row.sqrt(), wide * out * s / row.sqrt());
        let off = [u * cos - v * sin, u * sin + v * cos];
        let lies = land.at([at[0] + off[0] as f64, at[1] + off[1] as f64]);
        let share = if k == 0 { 1.0 } else { (1.0 - style.falls_off * out) * (1.0 - (1.0 - style.even * (1.0 - 0.6 * open)) * 0.9 * lots.next()) };
        // (Down the slope they stand on lower ground, but not by all of it.)
        let top = (base + 0.6 * (lies - base).min(0.5 * high) + share * high).min(top);
        let own = wide * from(style.thin, lots.next()) * [1.0, 1.5][sort];
        let long = from(style.long, lots.next() * lots.next());
        let mut planes: Vec<Plane> = Vec::with_capacity(11);
        let mut plane = |turn: f32, far: f32, falls: f32| {
            let (s, c) = round(turn);
            // (`far` from the block's middle it is as high as `top`.)
            planes.push([top + falls * (far + off[0] * c + off[1] * s), falls * c, falls * s]);
        };
        // Its walls, and now and then one that leans.
        for k in 0..4 {
            let far = own * (0.62 + 0.55 * lots.next()) * if k % 2 == 0 { long } else { 1.0 };
            let lot = lots.next();
            let falls = steep * if lot < 0.12 { 0.6 * style.walls[0] } else { from(style.walls, lot * lot) };
            plane(along + 0.25 * k as f32 + 0.05 * (lots.next() - 0.5), far, falls.max(2.0));
        }
        for k in 0..4 {
            if lots.next() < 0.5 * style.corners {
                plane(along + 0.125 + 0.25 * k as f32 + 0.08 * (lots.next() - 0.5), own * (0.75 + 0.30 * lots.next()), steep * from(style.walls, 0.5 * lots.next()).max(2.0));
            }
        }
        // Its top is cut by planes that lean, or by its beds.
        for _ in 0..if style.dips > 0.0 { 1 } else { 3 } {
            plane(lots.next(), own * (0.55 * lots.next() - 0.12), (1.0 + open) * from(style.tops, lots.next()));
        }
        if style.dips > 0.0 {
            plane(dip + 0.03 * (lots.next() - 0.5), own * (0.3 * lots.next() - 0.35), style.dips * (0.85 + 0.3 * lots.next()));
        }
        blocks.push(Block { off, wide: 1.35 * own * long, top, falls: 1.4, planes });
    }
    // It ends where all of it is under the ground: cut off sooner, it would end in a wall of its own.
    let mut crag = Crag { at, reach: 1.7 * wide, thin: 0.6 * wide, high, way: [sin, cos], foot: [base + 0.20 * high, 1.1 * wide], wide, ruin: style.breaks * (0.45 + 0.55 * open), blocks };
    while crag.reach < REACH {
        let round = land.round(at, crag.reach);
        let clear = (0..16).all(|k| {
            let (s, c) = turns(k as f32 / 8.0 - 1.0);
            crag.solid([crag.reach * c, crag.reach * s], 0.0, round[k] - 12.0) - crag.ends(crag.reach) < round[k] - 12.0
        });
        if clear {
            return Some(crag);
        }
        crag.reach += 0.2 * wide;
    }
    None
}

/// Which way the cracks of a country go, in turns: along that way and across it.
pub fn joints(seed: u64, place: [f64; 2]) -> f32 {
    0.25 * smooth(seed ^ 0x101A7, place, 15_000.0)
}

impl Crag {
    /// How high its rock is at a place from its middle, its walls worn back by `worn` m. Any height under `floor` will do where it is lower than that.
    fn solid(&self, [x, y]: [f32; 2], worn: f32, floor: f32) -> f32 {
        self.blocks.iter().filter(|b| {
            let far = [x - b.off[0], y - b.off[1]];
            let room = b.wide + (b.top - floor) / b.falls;
            room > 0.0 && far[0] * far[0] + far[1] * far[1] < room * room
        }).map(|b| b.planes.iter().map(|p| {
            // (What wears a wall back hardly lowers a top.)
            let falls = p[1].abs().max(p[2].abs());
            p[0] - p[1] * x - p[2] * y - worn * falls * ramp((falls - 0.9) / 1.2)
        }).fold(f32::MAX, f32::min)).fold(NONE, f32::max)
    }

    /// How much its face falls for each metre there.
    fn falls(&self, [x, y]: [f32; 2]) -> f32 {
        let of = self.blocks.iter().filter_map(|b| b.planes.iter().map(|p| (p[0] - p[1] * x - p[2] * y, (p[1] * p[1] + p[2] * p[2]).sqrt())).min_by(|a, b| a.0.total_cmp(&b.0)));
        of.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |of| of.1)
    }

    /// Where a place takes its height from, and how much of its column has fallen (m): the rock is parted into columns along its cracks, large ones made of small ones,
    /// and each stands about as high all over as its middle does. So walls go up in steps, and no edge is straight.
    fn broken(&self, seed: u64, [x, y]: [f32; 2], step: f32) -> ([f32; 2], f32) {
        let [sin, cos] = self.way;
        let mut at = [x * cos + y * sin, y * cos - x * sin];
        let mut fallen = 0.0;
        // (One side is whole and the next in pieces: with all of it in columns, each crag was an organ.)
        let own = seed ^ 0xC02 ^ (self.at[0] as i64 as u64) << 20;
        let there = |k: u64, wide: f32| ramp(0.15 + 0.6 * self.ruin + 1.7 * smooth(own ^ k << 8, at.map(|v| v as f64), (wide * self.wide) as f64));
        let there = [there(0, 0.5), there(1, 0.9)];
        // (The small ones first: each then lies in one of the large ones.)
        for (k, share) in COLUMNS.into_iter().enumerate() {
            let wide = share * self.wide;
            let lacks = COLUMNS_LACK * step / wide;
            let shown = (1.0 - lacks * lacks).max(0.0);
            if shown == 0.0 {
                continue;
            }
            let own = seed ^ 0xC01 ^ (k as u64) << 44 ^ (self.at[0] as i64 as u64) << 20;
            let bent: [f32; 2] = std::array::from_fn(|a| at[a] / wide + 0.35 * smooth(own ^ 0x31 ^ (a as u64) << 8, at.map(|v| v as f64), 0.9 * wide as f64));
            let cell = bent.map(f32::floor);
            let mut nearest = [(f32::MAX, [0.0; 2], 0.0), (f32::MAX, [0.0; 2], 0.0)];
            for n in 0..9 {
                let (i, j) = (cell[0] + (n % 3) as f32 - 1.0, cell[1] + (n / 3) as f32 - 1.0);
                let [a, b, lot] = luck(own, i as i64, j as i64);
                let off = [i + 0.1 + 0.8 * a - bent[0], j + 0.1 + 0.8 * b - bent[1]];
                // (Far as one goes along the cracks, more or less: their sides look that way.)
                let (u, v) = (off[0].abs(), off[1].abs());
                let one = (u.max(v) + 0.3 * u.min(v), off, lot);
                if one.0 < nearest[0].0 {
                    nearest = [one, nearest[0]];
                } else if one.0 < nearest[1].0 {
                    nearest[1] = one;
                }
            }
            let [(near, off, lot), (next, ..)] = nearest;
            let shown = shown * there[k];
            let much = shown * [0.85, 0.7][k] * ramp((next - near) / 0.22);
            at = [0, 1].map(|a| at[a] + much * off[a] * wide);
            fallen += shown * self.ruin * wide * [0.55, 0.8][k] * lot * lot;
        }
        ([at[0] * cos - at[1] * sin, at[0] * sin + at[1] * cos], fallen)
    }

    /// How much lower all of it is toward its end: over a cliff its walls would go down for ever.
    fn ends(&self, far: f32) -> f32 {
        5.0 * (far - 0.7 * self.reach).max(0.0)
    }

    fn rubble(&self, far: f32) -> f32 {
        self.foot[0] - RUBBLE * (far - self.foot[1]).max(0.0)
    }
}

impl Crags {
    /// Those that may reach a place.
    fn round(&self, place: [f64; 2]) -> impl Iterator<Item = &Crag> {
        let [i, j] = [0, 1].map(|a| (place[a] / BIN).floor() as i64 - self.first[a]);
        let inside = i >= 0 && j >= 0 && (i as usize) < self.wide;
        inside.then(|| self.bins.get(i as usize + j as usize * self.wide)).flatten().into_iter().flatten().map(|&n| &*self.all[n as usize])
    }

    /// How much of what fell from them lies at a place, 0 to 1.
    pub fn foot(&self, place: [f64; 2]) -> f32 {
        self.round(place).map(|crag| {
            let far = [0, 1].map(|a| (place[a] - crag.at[a]) as f32);
            1.0 - ramp(((far[0] * far[0] + far[1] * far[1]).sqrt() / crag.foot[1] - 1.05) / 0.75)
        }).fold(0.0, f32::max)
    }

    /// How high they come within some 10 m of a place.
    pub fn beside(&self, place: [f64; 2], ground: f32) -> f32 {
        self.round(place).map(|crag| {
            let off = [0, 1].map(|a| (place[a] - crag.at[a]) as f32);
            let far = (off[0] * off[0] + off[1] * off[1]).sqrt();
            if far < crag.reach { crag.solid(off, -11.0, ground - 60.0) - crag.ends(far) } else { NONE }
        }).fold(NONE, f32::max)
    }

    /// How high they are at a place of the map, for a ring with cells of `step` m. `ground`: how high the land is without them (m).
    pub fn at(&self, seed: u64, place: [f64; 2], ground: f32, step: f32) -> Told {
        let mut told = Told { top: NONE, rubble: NONE, wall: 0.0 };
        for crag in self.round(place) {
            let off = [0, 1].map(|a| (place[a] - crag.at[a]) as f32);
            let far = off[0] * off[0] + off[1] * off[1];
            if far >= crag.reach * crag.reach {
                continue;
            }
            // (One no wider than a cell or two would be a spike in one ring and nothing in the next.)
            let lacks = step / crag.thin;
            let shown = (1.0 - lacks * lacks).max(0.0);
            if shown <= 0.0 {
                continue;
            }
            let far = far.sqrt();
            let sunk = (1.0 - shown) * crag.high + crag.ends(far);
            let plain = crag.solid(off, -4.0 - 0.17 * crag.wide, ground.max(told.top) - 2.0 + sunk) - sunk;
            if plain > ground.max(told.top) - 2.0 {
                let turned = [place[0] * crag.way[1] as f64 + place[1] * crag.way[0] as f64, place[1] * crag.way[1] as f64 - place[0] * crag.way[0] as f64];
                let small = (crag.thin / 34.0).min(1.0);
                let worn = detail::fractured(seed ^ 0xF4AC, turned, [31.0, 11.5, 4.2], step) * (0.35 + 0.65 * small);
                let (from, fallen) = crag.broken(seed, off, step);
                let whole = crag.solid(from, worn, NONE);
                // (Less has fallen lower down.)
                let top = whole - fallen * (0.25 + 0.75 * ramp((whole - crag.foot[0]) / (0.6 * crag.high))) - sunk;
                if top > told.top {
                    // (Its beds are hollowed out in walls alone: under a level top the hollow went right through, and left a roof in the air.)
                    (told.top, told.wall) = (top, if step < 1.5 { ramp((crag.falls(from) - 1.3) / 1.2) } else { 0.0 });
                }
            }
            // (More of it here than there, and it runs out into the slope: an even cone ended in a sharp ridge.)
            let heaps = crag.high * (0.16 * smooth(seed ^ 0x4EAB, place, 0.8 * crag.wide as f64) + 0.07 * smooth(seed ^ 0x4EAC, place, 0.3 * crag.wide as f64));
            let within = (1.0 - (far / (2.6 * crag.foot[1]).min(0.98 * crag.reach)).powi(2)).max(0.0);
            let over = (crag.rubble(far) + heaps - (1.0 - shown) * crag.high - ground).min(0.20 * crag.high * within);
            let soft = 0.09 * crag.high;
            if over > -soft {
                told.rubble = told.rubble.max(ground + ramp(within / 0.5) * if over < soft { (over + soft).powi(2) / (4.0 * soft) } else { over });
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Crags of every sort of rock on a slope that rises to the north, all in one square.
    fn some(rock: i32) -> Vec<Crag> {
        let cell = 40.96;
        let high = (0..WIDE * WIDE).map(|c| 900.0 + 0.55 * cell as f32 * (c / WIDE) as f32).collect();
        let land = Land { seed: 5, cell, corner: [0.0; 2], high };
        let style = style(rock).unwrap();
        (0..12).flat_map(|k| [0usize, 1].map(|sort| (k, sort))).filter_map(|(k, sort)| crag(5, [k, 3], [1100.0 + 7.0 * k as f64, 1200.0], [80.0, 22.0][sort], 0.5, 0.0, &land, sort, &style)).collect()
    }

    /// They end in the ground, and never in a wall of their own; and none stands lower for a wall worn back.
    #[test]
    fn a_crag_ends_under_the_ground() {
        for rock in [0, 3, 4, 5, 7, 1] {
            let crags = some(rock);
            assert!(crags.len() > 4, "{} of rock {rock}", crags.len());
            for crag in &crags {
                assert!(crag.reach <= REACH + 40.0);
                for k in 0..64 {
                    let (s, c) = turns(k as f32 / 32.0 - 1.0);
                    let off = [crag.reach * c, crag.reach * s];
                    let ground = 900.0 + 0.55 * (crag.at[1] as f32 + off[1]);
                    let top = crag.solid(off, 0.0, ground - 30.0) - crag.ends(crag.reach);
                    assert!(top < ground + 6.0, "rock {rock}: {} m over the ground at its end", top - ground);
                }
            }
        }
    }

    /// A ring hands over little to the next: the face moves by less than its cells, all but in a few places.
    #[test]
    fn a_ring_hands_over_little_of_a_crag() {
        for rock in [0, 3, 4, 5, 7, 1] {
            for crag in some(rock) {
                for step in [0.32f32, 0.64, 1.28, 2.56, 5.12] {
                    let mut apart: Vec<f32> = (0..2500).filter_map(|k| {
                        let off = [(k % 50) as f32, (k / 50) as f32].map(|v| (v / 24.5 - 1.0) * crag.wide);
                        // (How far up it moves, against how much the rock rises within a cell each way.)
                        let of = |off: [f32; 2], step: f32| {
                            let (from, fallen) = crag.broken(5, off, step);
                            crag.solid(from, 0.0, NONE) - fallen
                        };
                        let here = of(off, step);
                        let beside = [[step, 0.0], [-step, 0.0], [0.0, step], [0.0, -step]].map(|by| (of([off[0] + by[0], off[1] + by[1]], step) - here).abs());
                        (here > 0.0).then(|| (of(off, 2.0 * step) - here).abs() / beside.into_iter().fold(step, f32::max))
                    }).collect();
                    apart.sort_by(f32::total_cmp);
                    let most = apart[apart.len() * 95 / 100];
                    assert!(most < 1.35, "rock {rock}, {} m wide: {most} cells between those of {step} m and the next", crag.wide);
                }
            }
        }
    }

    /// Soft rock has none.
    #[test]
    fn soft_rock_has_no_crags() {
        assert!([9, 10, 14, 16, 17, 23].into_iter().all(|rock| style(rock).is_none()));
    }
}
