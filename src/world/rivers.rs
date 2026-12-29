//! The rivers of a generated world: where their water runs, how high it stands and how fast it
//! goes, from the curves of the store and the ground of its tiles.
//!
//! The store tells where a river runs every 82 m, and the ground on cells of 41 m, mostly wider
//! than the river. So its bed is made here, a tile of the map (21 km) at a time:
//!
//! - its line is pulled to the bottom of the valley, which the curve may miss by some tens of metres;
//! - its water stands as low as the ground anywhere before it, so that it never runs up (the
//!   store's own levels are 4 to 20 m too high in hills: the ground was carved further after them);
//! - where it is steep, it goes down in steps: pools, and falls or cascades between them;
//! - `Rivers::shape` cuts the bed into the ground, the same in every ring.
//!
//! What happens at the border of a tile is worked out from the ground there alone, so that two
//! tiles agree. `water.rs` has the water drawn (river_seen.wgsl).
//!
//! Each knot tells how long the water takes to it (`time`): the patterns drawn on the water
//! go by that, and so move just as fast as it does, stretch where it speeds up and never start anew.

use crate::world::atlas::Atlas;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use world_store::courses::Course;
use world_store::tiles::{ATLAS, DRY, Layer, SIDE, STEP};

/// How far from the water the ground is shaped to it (m).
const REACH: f32 = 40.0;
/// The squares the segments are kept in, to find those near a place (m).
const SQUARE: f32 = 32.0;
/// The patterns on the water come again after this long (s): a course takes a whole number of them, so that the next goes on with the same. (`TURN` in river_seen.wgsl.)
pub const TURN: f32 = 64.0;
/// How far the line may be pulled aside (m).
const ASIDE: f64 = 80.0;
/// Tiles that are kept.
const KEPT: usize = 60;
/// A segment this much further than the nearest has no say in the level and the width (m): e^-10.
const ABOUT: f32 = 1.0;
const GRAVITY: f32 = 9.8;

/// A place along a river. Metres, and seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Knot {
    /// East and north of the tile's corner.
    pub at: [f32; 2],
    /// How high the water stands above the sea.
    pub level: f32,
    /// Half its width, and its depth in the middle.
    pub half: f32,
    pub deep: f32,
    /// How long the water takes to here, and its speed.
    pub time: f32,
    pub speed: f32,
    /// How white it is, 0 to 1.
    pub foam: f32,
    /// How much it falls rather than runs, 0 to 1.
    pub falls: f32,
    /// How rocky its banks are, 0 to 1.
    pub rocky: f32,
}

/// Where water comes down: the foot, on the water there.
#[derive(Clone, Copy, Debug)]
pub struct Fall {
    pub at: [f32; 2],
    pub level: f32,
    pub height: f32,
    pub half: f32,
    pub flow: f32,
}

pub struct Run {
    /// Along the ground, and along the water, which leaps off the rock where it falls.
    pub bed: Vec<Knot>,
    pub sheet: Vec<Knot>,
}

type Squares = HashMap<[i16; 2], Vec<(u16, u32)>, BuildHasherDefault<Mixed>>;

/// Mixes the two numbers of a square: every place of the ground looks one up, and the usual hash took longer than the rest.
#[derive(Default)]
struct Mixed(u64);

impl Hasher for Mixed {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0 << 8 | b as u64;
        }
    }

    fn write_usize(&mut self, _: usize) {}

    fn finish(&self) -> u64 {
        let v = self.0.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        v ^ (v >> 29)
    }
}

pub struct Tile {
    /// Its south-west corner on the map (m).
    pub corner: [f64; 2],
    pub runs: Vec<Run>,
    pub falls: Vec<Fall>,
    /// Which segments of which beds may shape the ground of a square.
    squares: Squares,
}

/// The tiles made so far, each with when it was last asked for.
#[derive(Default)]
pub struct Made(Mutex<(u64, HashMap<[i64; 2], (u64, Arc<OnceLock<Tile>>)>)>);

/// The rivers round some places.
pub struct Rivers(Vec<Arc<OnceLock<Tile>>>);

/// What a river does to a place.
#[derive(Clone, Copy, Default)]
pub struct Shaped {
    /// How high the ground is (m), and the river's water, if the place is in it.
    pub ground: f32,
    pub water: Option<f32>,
    /// How rocky it is there, and how the water runs (m/s, east and north).
    pub rocky: f32,
    pub rock: bool,
    /// Whether it is sand and gravel that the river left.
    pub bar: bool,
    pub runs: [f32; 2],
}

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A number from 0 to 1 for two whole ones.
fn lot(i: i64, j: i64, kind: u64) -> f32 {
    let mut w = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ kind.wrapping_mul(0x1656_67B1_9E37_79F9);
    w = (w ^ (w >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    w = (w ^ (w >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((w ^ (w >> 31)) >> 40) as f32 / (1u32 << 24) as f32
}

/// A smooth noise over the map, 0 to 1, with bumps `wide` m wide.
fn noise(at: [f64; 2], wide: f64, kind: u64) -> f32 {
    let [(i, f), (j, g)] = at.map(|v| ((v / wide).floor(), (v / wide - (v / wide).floor()) as f32));
    let (i, j) = (i as i64, j as i64);
    let [f, g] = [f, g].map(|t| t * t * (3.0 - 2.0 * t));
    mix(mix(lot(i, j, kind), lot(i + 1, j, kind), f), mix(lot(i, j + 1, kind), lot(i + 1, j + 1, kind), f), g)
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Half the width and the depth of a river (m) by its flow (m3/s), where it runs at its ease (as world-builder's `section`).
fn section(flow: f32) -> (f32, f32) {
    let deep = 0.08 + 0.33 * flow.powf(0.4);
    (0.5 * (0.3 + 2.6 * flow.sqrt()) + deep, deep)
}

/// The tiles' own ground round a tile of the map, without its small relief.
struct Ground {
    first: [i64; 2],
    wide: usize,
    cell: f64,
    high: Vec<f32>,
    water: Vec<i32>,
}

impl Ground {
    fn of(atlas: &Atlas, tile: [i64; 2]) -> Ground {
        const MARGIN: i64 = 24;
        let level = atlas.about.finest;
        let cells = (SIDE as i64) << (ATLAS - level);
        let first = tile.map(|t| t * cells - MARGIN);
        let wide = (cells + 2 * MARGIN) as usize;
        let read = |layer| atlas.cells(layer, level, first, [wide; 2]).values;
        let (ground, ice) = (read(Layer::Height), read(Layer::Ice));
        Ground { first, wide, cell: (1u64 << level) as f64 * 0.01, high: ground.iter().zip(ice).map(|(&g, i)| (g + i) as f32 * STEP).collect(), water: read(Layer::Water) }
    }

    fn cell(&self, at: [f64; 2]) -> [(usize, f32); 2] {
        [0, 1].map(|a| {
            let v = (at[a] / self.cell - self.first[a] as f64).clamp(1.0, self.wide as f64 - 2.001);
            (v as usize, v.fract() as f32)
        })
    }

    /// How high it is (m): as `Atlas::surface` has it.
    fn at(&self, at: [f64; 2]) -> f32 {
        let [(i, f), (j, g)] = self.cell(at);
        let weights = |f: f32| [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f];
        let (across, down) = (weights(f), weights(g));
        (0..9).map(|n| across[n % 3] * down[n / 3] * self.high[(j - 1 + n / 3) * self.wide + i - 1 + n % 3]).sum()
    }

    /// How high the lake or the sea stands there, if there is one over the ground.
    fn lake(&self, at: [f64; 2]) -> Option<f32> {
        let [(i, _), (j, _)] = self.cell(at);
        let high = self.water[j * self.wide + i];
        (high != DRY && high as f32 * STEP > self.at(at) + 0.1).then_some(high as f32 * STEP)
    }

    /// The nearest water of a lake or the sea, for a place by one: where its level is told, under the land too.
    fn shore(&self, from: [f64; 2]) -> Option<[f64; 2]> {
        let near = |way: usize, far: f64| {
            let (sin, cos) = (way as f64 * std::f64::consts::TAU / 24.0).sin_cos();
            [from[0] + far * cos, from[1] + far * sin]
        };
        let told = |at: [f64; 2]| {
            let [(i, _), (j, _)] = self.cell(at);
            self.water[j * self.wide + i] != DRY
        };
        if !told(from) && !(0..24).step_by(3).any(|way| told(near(way, 120.0))) {
            return None;
        }
        (1..=30).flat_map(|k| (0..24).map(move |way| (way, k as f64 * 20.0))).map(|(way, far)| near(way, far)).find(|&at| self.lake(at).is_some())
    }

    /// The bottom of the valley beside a place: downhill from it, by the ground alone.
    fn bottom(&self, from: [f64; 2]) -> [f64; 2] {
        let mut at = from;
        for _ in 0..16 {
            let slope = [[12.0, 0.0], [0.0, 12.0]].map(|[x, y]| (self.at([at[0] + x, at[1] + y]) - self.at([at[0] - x, at[1] - y])) as f64 / 24.0);
            let steep = slope[0].hypot(slope[1]);
            if steep < 0.02 {
                break;
            }
            let next = [0, 1].map(|a| at[a] - slope[a] / steep * 5.0);
            if self.at(next) >= self.at(at) || apart(next, from) > ASIDE {
                break;
            }
            at = next;
        }
        at
    }
}

/// A line with how far each of its places is along it.
struct Line {
    at: Vec<[f64; 2]>,
    flow: Vec<f32>,
    level: Vec<f32>,
    far: Vec<f32>,
}

impl Line {
    /// Along places from the first to the last, as low as the ground so far and no lower than where it ends: `end`, or what is there.
    fn down(ground: &Ground, at: &[[f64; 2]], flow: &[f32], end: Option<f32>) -> Line {
        let low = |at: [f64; 2]| ground.lake(at).unwrap_or(ground.at(at) - 0.25);
        let last = at.len() - 1;
        // (A little under a larger river, which is the one to be seen. And a little over a lake up to its last place: the lake's water is told under the land too, and began in the middle of the river.)
        let into_lake = end.is_none() && ground.lake(at[last]).is_some();
        let end = end.map_or_else(|| low(at[last]) + if into_lake { 0.02 } else { 0.0 }, |level| level - 0.03);
        let mut level = Vec::with_capacity(at.len());
        let mut lowest = f32::MAX;
        for &p in at {
            lowest = lowest.min(low(p));
            level.push(lowest.max(end));
        }
        level[last] = if into_lake { end - 0.1 } else { end };
        let mut far = vec![0.0; at.len()];
        for k in 1..at.len() {
            far[k] = far[k - 1] + apart(at[k - 1], at[k]).max(0.01) as f32;
        }
        Line { at: at.to_vec(), flow: flow.to_vec(), level, far }
    }

    fn end(&self) -> f32 {
        self.far[self.far.len() - 1]
    }

    /// The place, the flow and the level `far` along it.
    fn told(&self, far: f32) -> ([f64; 2], f32, f32) {
        let k = self.far.partition_point(|&f| f <= far).clamp(1, self.far.len() - 1);
        let t = ((far - self.far[k - 1]) / (self.far[k] - self.far[k - 1]).max(1e-3)).clamp(0.0, 1.0);
        let at = [0, 1].map(|a| self.at[k - 1][a] + (self.at[k][a] - self.at[k - 1][a]) * t as f64);
        (at, mix(self.flow[k - 1], self.flow[k], t), mix(self.level[k - 1], self.level[k], t))
    }

    /// How much it goes down for each metre, over some metres round.
    fn slope(&self, far: f32) -> f32 {
        let (a, b) = ((far - 15.0).max(0.0), (far + 45.0).min(self.end()));
        (self.told(a).2 - self.told(b).2) / (b - a).max(1.0)
    }
}

impl Tile {
    fn make(atlas: &Atlas, tile: [i64; 2]) -> Tile {
        let side = (SIDE as f64) * (1u64 << ATLAS) as f64 * 0.01;
        let corner = tile.map(|t| t as f64 * side);
        // (A disk that cannot be read is no world to go on with.)
        let mut courses = atlas.rivers_of(tile);
        courses.retain(|c| c.len() > 1);
        if courses.is_empty() {
            return Tile { corner, runs: Vec::new(), falls: Vec::new(), squares: Squares::default() };
        }
        Tile::of(corner, &Ground::of(atlas, tile), courses)
    }

    fn of(corner: [f64; 2], ground: &Ground, mut courses: Vec<Course>) -> Tile {
        let mut made = Tile { corner, runs: Vec::new(), falls: Vec::new(), squares: Squares::default() };
        // (The larger first: the others end in them.)
        courses.sort_by(|a, b| b[b.len() - 1].flow.total_cmp(&a[a.len() - 1].flow));
        for course in &courses {
            let raw: Vec<([f64; 2], f32)> = course.iter().map(|p| ([corner[0] + p.at[0], corner[1] + p.at[1]], p.flow)).collect();
            for line in made.lines(ground, &raw) {
                made.run(&line);
            }
        }
        made
    }

    /// The nearest place of the beds there are, within `within` m: how far off, what it is like, where, and which way it runs.
    fn nearest(&self, at: [f64; 2], within: f32) -> Option<(f32, Knot, [f64; 2], [f64; 2])> {
        let here = [0, 1].map(|a| at[a] - self.corner[a]);
        let found = self.squares.get(&square(here.map(|v| v as f32)))?.iter().map(|&(r, k)| {
            let bed = &self.runs[r as usize].bed;
            let (a, b) = (&bed[k as usize], &bed[k as usize + 1]);
            let (t, far) = beside(here, a.at, b.at);
            let long = ((b.at[0] - a.at[0]).hypot(b.at[1] - a.at[1])).max(1e-3);
            (far, Knot { half: mix(a.half, b.half, t), level: mix(a.level, b.level, t), ..*a }, [0, 1].map(|c| self.corner[c] + mix(a.at[c], b.at[c], t) as f64), [0, 1].map(|c| ((b.at[c] - a.at[c]) / long) as f64))
        });
        found.filter(|f| f.0 <= within).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Where a river runs and how high its water stands, from lake to lake.
    fn lines(&self, ground: &Ground, raw: &[([f64; 2], f32)]) -> Vec<Line> {
        let last = raw.len() - 1;
        // Its ends: in a larger river that is there already, or at the bottom of the valley.
        let joins = self.nearest(raw[last].0, 39.0).or_else(|| {
            // (The other has been pulled aside by further than that.)
            [[60.0, 0.0], [-60.0, 0.0], [0.0, 60.0], [0.0, -60.0]].iter().filter_map(|o| self.nearest([raw[last].0[0] + o[0], raw[last].0[1] + o[1]], 39.0)).min_by(|a, b| a.0.total_cmp(&b.0))
        });
        let side = (SIDE as f64) * (1u64 << ATLAS) as f64 * 0.01;
        let ends = |at: [f64; 2]| {
            // (Told on wide cells, a mouth may be some hundred metres short of the water. Not at the border of the tile: there the river goes on.)
            let inside = (0..2).all(|a| (150.0..side - 150.0).contains(&(at[a] - self.corner[a])));
            if ground.lake(at).is_some() { at } else { inside.then(|| ground.shore(at)).flatten().unwrap_or_else(|| ground.bottom(at)) }
        };
        let (first, end) = (ends(raw[0].0), joins.map_or_else(|| ends(raw[last].0), |j| j.2));
        let raw: Vec<_> = raw.iter().enumerate().map(|(k, &(at, flow))| (if k == 0 { first } else if k == last { end } else { at }, flow)).collect();
        // A smooth curve through the places.
        let step = (3.0 * section(raw[last].1).0 as f64).clamp(7.0, 20.0);
        let (mut at, mut flow) = (Vec::new(), Vec::new());
        for k in 0..last {
            let p = [k.saturating_sub(1), k, k + 1, (k + 2).min(last)].map(|k| raw[k].0);
            let count = (apart(p[1], p[2]) / step).ceil().max(1.0) as usize;
            for n in 0..count {
                let t = n as f64 / count as f64;
                at.push([0, 1].map(|a| {
                    let [p0, p1, p2, p3] = p.map(|p| p[a]);
                    p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
                }));
                flow.push(mix(raw[k].1, raw[k + 1].1, t as f32));
            }
        }
        at.push(end);
        flow.push(raw[last].1);
        // Down the sides of the valley, and evened out.
        let start = at.clone();
        for _ in 0..24 {
            let was = at.clone();
            for k in 1..at.len() - 1 {
                let (a, b) = (was[k - 1], was[k + 1]);
                let long = apart(a, b).max(1e-6);
                let aside = [(a[1] - b[1]) / long, (b[0] - a[0]) / long];
                let there = |far: f64| [0, 1].map(|c| was[k][c] + aside[c] * far);
                let slope = (ground.at(there(10.0)) - ground.at(there(-10.0))) as f64 / 20.0;
                let push = (-60.0 * slope).clamp(-5.0, 5.0);
                let next = [0, 1].map(|c| 0.5 * was[k][c] + 0.25 * (a[c] + b[c]) + aside[c] * push);
                let far = apart(next, start[k]);
                let back = if far > ASIDE { ASIDE / far } else { 1.0 };
                at[k] = [0, 1].map(|c| start[k][c] + (next[c] - start[k][c]) * back);
            }
        }
        // Up to where it comes into the larger one.
        let mut into = None;
        if joins.is_some() {
            for (k, &here) in at.iter().enumerate() {
                // (Not on beside it: as near as this, it soon cuts through to it.)
                let own = section(flow[k]).0;
                if let Some((far, main, place, way)) = self.nearest(here, 60.0).filter(|n| n.0 < n.1.half + 2.0 * own + 14.0) {
                    let on = [0, 1].map(|c| place[c] + way[c] * 1.3 * far as f64);
                    let (_, main, place, _) = self.nearest(on, 60.0).unwrap_or((far, main, place, way));
                    into = Some((k, main.level, place));
                    break;
                }
            }
            if let Some((k, _, place)) = into {
                if k == 0 {
                    return Vec::new();
                }
                (at.truncate(k + 1), flow.truncate(k + 1));
                at.push(place);
                flow.push(flow[k]);
            }
        }
        // Between a lake and the next: in them there is no river to be drawn, and no banks.
        let wet: Vec<bool> = at.iter().map(|&p| ground.lake(p).is_some()).collect();
        let mut lines = Vec::new();
        let mut from = 0;
        while from + 1 < at.len() {
            if wet[from] && wet[from + 1] {
                from += 1;
                continue;
            }
            let to = (from + 1..at.len()).find(|&k| wet[k]).unwrap_or(at.len() - 1);
            let own_end = into.filter(|_| to == at.len() - 1 && !wet[to]).map(|(_, level, _)| level);
            lines.push(Line::down(ground, &at[from..=to], &flow[from..=to], own_end));
            from = to;
        }
        lines
    }

    /// Makes the bed and the water of a line, and has them.
    fn run(&mut self, line: &Line) {
        let (mut bed, mut sheet): (Vec<Knot>, Vec<Knot>) = (Vec::new(), Vec::new());
        let end = line.end();
        // How far along the last fall ended, and how much deeper its pool is.
        let mut foot = f32::MIN;
        let mut fell = 0.0f32;
        let knot = |far: f32, level: f32, foot: f32, fell: f32| {
            let (at, flow, _) = line.told(far);
            let (half, deep) = section(flow);
            let slope = line.slope(far);
            let steep = ramp(0.03, 0.25, slope);
            let uneven = 1.0 + 0.5 * (noise(at, 30.0 + 8.0 * half as f64, 1) - 0.5) + 0.35 * (noise(at, 9.0 + 2.0 * half as f64, 2) - 0.5);
            // (A pool where water fell, wider than the river and deeper.)
            let pool = fell * (-(far - foot).max(0.0) / (5.0 * half)).exp();
            // (Where it begins, a trickle.)
            Knot {
                at: [0, 1].map(|a| (at[a] - self.corner[a]) as f32),
                level,
                half: half * uneven * (1.0 - 0.25 * steep) * (1.0 + 0.45 * pool),
                deep: deep * (1.0 - 0.35 * steep) * (1.0 + 1.4 * pool),
                rocky: ramp(0.02, 0.10, slope).max(pool),
                ..Knot::default()
            }
        };
        let mut far = 0.0f32;
        let step = |far: f32| (1.2 * section(line.told(far).1).0).clamp(3.0, 14.0);
        while far < end {
            let (at, flow, level) = line.told(far);
            let place = [(at[0] * 0.5) as i64, (at[1] * 0.5) as i64];
            let luck = |kind| lot(place[0], place[1], kind);
            let slope = line.slope(far);
            let here = knot(far, level, foot, fell);
            bed.push(here);
            sheet.push(here);
            let lip = sheet.len() - 1;
            if slope < 0.035 + 0.04 * luck(3) {
                far += step(far);
                continue;
            }
            // A step: down by `high`, then on nearly level until the ground is as low.
            let apart = mix(12.0, 60.0, luck(4) * luck(5)) * (1.0 + 0.12 * flow.sqrt());
            let high = (slope * apart).clamp(0.5, 160.0);
            let mut next = far;
            while next < end && line.told(next).2 > level - high {
                next += 1.0;
            }
            let next = next.min(end);
            let low = line.told(next).2;
            let half = section(flow).0;
            let room = next - far;
            // Half of them fall free, the others tumble down over rocks.
            let sheer = luck(6) < 0.5 || high > 40.0;
            let run = if sheer { (0.07 * high).max(0.25) } else { high * mix(0.35, 1.5, luck(7)) }.min(0.6 * room);
            let down = level - low;
            // (The pool still goes down a little.)
            let under = low + (0.008 * room).min(0.15 * down);
            let drop = level - under;
            if drop < 0.15 || room < 1.0 {
                far = next.max(far + 1.0);
                continue;
            }
            let much = ramp(0.3, 4.0, drop);
            // (How much lower the sheet is after `t` s of fall than at the lip.)
            let edge = Knot { half: 0.9 * here.half, ..here };
            if sheer {
                // (At the lip it is no wider than the sheet: its corners would hang in the air.)
                (sheet[lip].falls, sheet[lip].half) = (0.5, edge.half);
                // (And the rock goes on a little under it.)
                let ledge = 0.25f32.min(0.2 * room);
                bed.push(Knot { rocky: 1.0, ..knot(far + ledge, level, foot, fell) });
                bed.push(Knot { rocky: 1.0, ..knot(far + ledge + run, under, far + run, much) });
                let leaps = 1.0 + 0.35 * half.sqrt() + 0.02 * high;
                let takes = (2.0 * drop / GRAVITY).sqrt();
                let out = (leaps * takes).min(0.5 * room).max(run);
                let count = (2.5 * drop.sqrt()).clamp(3.0, 20.0) as usize;
                for k in 1..=count {
                    let t = k as f32 / count as f32;
                    // (Its own way on from the lip: a sheet does not turn in the air.)
                    let spread = 1.0 - 0.12 * (PI * t).sin() + 0.12 * t;
                    let place = knot(far + out * t, level - drop * t * t, foot, 0.0);
                    sheet.push(Knot { half: edge.half * spread, falls: 1.0, foam: ramp(0.0, 0.35, t), speed: ((leaps * leaps) + 2.0 * GRAVITY * drop * t * t).sqrt(), ..place });
                }
                (foot, fell) = (far + out, much);
                far += out;
            } else {
                let count = (drop / 0.9).clamp(2.0, 26.0) as usize;
                for k in 1..=count {
                    let uneven = if k < count { 0.7 * (lot(place[0] + k as i64, place[1], 8) - 0.5) } else { 0.0 };
                    let (t, down) = (k as f32 / count as f32, (k as f32 + uneven) / count as f32);
                    let here = knot(far + run * t, level - drop * down, foot, 0.0);
                    let fanned = 1.0 + 0.35 * t;
                    let here = Knot { rocky: 1.0, half: here.half * fanned, deep: (0.5 * here.deep).min(0.4), ..here };
                    bed.push(here);
                    sheet.push(Knot { falls: 0.35, foam: ramp(0.0, 0.25, t), speed: (2.0 + (GRAVITY * drop * t).sqrt()).min(9.0), ..here });
                }
                (foot, fell) = (far + run, 0.6 * much);
                far += run;
            }
            if drop > 2.0 {
                let k = knot(far, under, far, 1.0);
                self.falls.push(Fall { at: k.at, level: under, height: drop, half: k.half, flow });
            }
            // The pool, down to where the ground is as low as it.
            let begins = far;
            while far < next - 0.5 {
                let k = knot(far, mix(under, low, (far - begins) / (next - begins).max(0.1)), foot, fell);
                if far > begins {
                    bed.push(k);
                }
                sheet.push(k);
                far += (0.5 * step(far)).min((next - far).max(0.6));
            }
            far = next;
        }
        let k = knot(end, line.told(end).2, foot, fell);
        bed.push(k);
        sheet.push(k);
        timed(&mut sheet);
        // Which squares it may shape.
        let r = self.runs.len() as u16;
        for (k, pair) in bed.windows(2).enumerate() {
            let out = REACH + pair[0].half.max(pair[1].half);
            let [lo, hi] = [-1.0, 1.0].map(|way: f32| square([0, 1].map(|a| if way < 0.0 { pair[0].at[a].min(pair[1].at[a]) - out } else { pair[0].at[a].max(pair[1].at[a]) + out })));
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    self.squares.entry([i, j]).or_default().push((r, k as u32));
                }
            }
        }
        self.runs.push(Run { bed, sheet });
    }
}

use std::f32::consts::PI;

/// How fast water runs (m/s) as deep as at a knot, down such a slope.
fn section_speed(k: &Knot, slope: f32) -> f32 {
    ((0.6 * k.deep).powf(0.667) * slope.clamp(0.0006, 0.3).sqrt() / 0.05).clamp(0.25, 4.5)
}

/// How fast the water goes, how white it is, and how long it takes.
fn timed(sheet: &mut [Knot]) {
    let mut speed = 0.0;
    let mut foam = 0.0f32;
    for k in 0..sheet.len() {
        let (a, b) = (sheet[k.saturating_sub(1)], sheet[k]);
        let long = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]).max(0.05);
        let ahead = sheet[(k + 2).min(sheet.len() - 1)];
        let over = (ahead.at[0] - a.at[0]).hypot(ahead.at[1] - a.at[1]).max(1.0);
        let slope = ((a.level - ahead.level) / over).clamp(0.0006, 0.3);
        let own = section_speed(&b, slope);
        let settle = if k == 0 { 1.0 } else { (long / (3.0 + 2.0 * b.half)).min(1.0) };
        let here = &mut sheet[k];
        if here.speed > 0.0 {
            speed = here.speed;
            foam = foam.max(here.foam);
        } else {
            speed += (own - speed) * settle;
            foam = (foam * (-long / speed / 3.5).exp()).max(0.85 * ramp(0.012, 0.09, slope));
        }
        (here.speed, here.foam) = (speed, foam);
        let long = long.hypot(a.level - b.level);
        here.time = if k == 0 { 0.0 } else { a.time + long / (0.5 * (a.speed + speed)) };
    }
    let whole = sheet.last().map_or(0.0, |k| k.time);
    let turns = (whole / TURN).round();
    if turns >= 1.0 {
        sheet.iter_mut().for_each(|k| k.time *= turns * TURN / whole);
    }
}

fn square(at: [f32; 2]) -> [i16; 2] {
    at.map(|v| (v / SQUARE).floor() as i16)
}

/// How far along from `a` to `b` a place is nearest, and how far off it is there. (`at` is finer than an f32 tells so far
/// from the corner: 2 mm there are 3 cm of height on a steep wall, which drew hatches on it.)
fn beside(at: [f64; 2], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let (along, off) = ([b[0] - a[0], b[1] - a[1]], [(at[0] - a[0] as f64) as f32, (at[1] - a[1] as f64) as f32]);
    let long = along[0] * along[0] + along[1] * along[1];
    let t = if long > 0.0 { ((off[0] * along[0] + off[1] * along[1]) / long).clamp(0.0, 1.0) } else { 0.0 };
    let away = [off[0] - along[0] * t, off[1] - along[1] * t];
    (t, (away[0] * away[0] + away[1] * away[1]).sqrt())
}

impl Made {
    /// The rivers of the tiles that reach into a box of the map (m from its south-west corner).
    pub fn near(&self, atlas: &Atlas, lo: [f64; 2], hi: [f64; 2]) -> Rivers {
        // (A curve goes past the border of its tile by a cell or two.)
        const PAST: f64 = 700.0;
        let side = (SIDE as f64) * (1u64 << ATLAS) as f64 * 0.01;
        let last = atlas.about.size.map(|v| v.div_ceil(SIDE) as i64 - 1);
        let range = |a: usize| (((lo[a] - PAST) / side).floor() as i64).max(0)..=(((hi[a] + PAST) / side).floor() as i64).min(last[a]);
        let mut found = Vec::new();
        {
            let mut held = self.0.lock().unwrap();
            let (clock, tiles) = &mut *held;
            *clock += 1;
            for j in range(1) {
                for i in range(0) {
                    let entry = tiles.entry([i, j]).or_default();
                    entry.0 = *clock;
                    found.push(([i, j], entry.1.clone()));
                }
            }
            while tiles.len() > KEPT.max(found.len()) {
                let oldest = *tiles.iter().min_by_key(|(_, t)| t.0).unwrap().0;
                tiles.remove(&oldest);
            }
        }
        // (Outside the lock: others may ask for other tiles meanwhile.)
        for (tile, cell) in &found {
            cell.get_or_init(|| Tile::make(atlas, *tile));
        }
        Rivers(found.into_iter().map(|(_, cell)| cell).collect())
    }
}

/// How deep it is `off` m from the shore (less than 0), in a river that wide.
fn bed(k: &Knot, off: f32, half: f32) -> f32 {
    let into = (1.0 + off / half).clamp(0.0, 1.0);
    k.deep * (1.0 - into * into)
}

impl Rivers {
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.0.iter().filter_map(|cell| cell.get())
    }

    /// Are there any near a box of the map?
    pub fn any(&self, lo: [f64; 2], hi: [f64; 2]) -> bool {
        self.tiles().any(|tile| {
            let [lo, hi] = [lo, hi].map(|p| square([0, 1].map(|a| (p[a] - tile.corner[a]) as f32)));
            (lo[1]..=hi[1]).any(|j| (lo[0]..=hi[0]).any(|i| tile.squares.contains_key(&[i, j])))
        })
    }

    /// The ground at a place (m), `ground` high without a river, in a ring whose cells are `cell` m wide.
    pub fn shape(&self, place: [f64; 2], ground: f32, cell: f32) -> Shaped {
        // The nearest segment of each river that is near, by how far off its water is.
        let mut near: [(usize, u16, f32, Knot, [f32; 2]); 6] = [(0, 0, f32::MAX, Knot::default(), [0.0; 2]); 6];
        // (And of all its segments, the nearer the more: how much, how high the water is, how rocky. By the nearest alone the walls beside a fall and round a bend broke off along flat planes.)
        let mut round = [[0.0f32; 3]; 6];
        let mut count = 0;
        // (Those that may be as near as the nearest: which river, how far off, how high, how wide.)
        let (mut close, mut many) = ([(0u8, 0.0f32, 0.0f32, 0.0f32); 48], 0);
        for (n, tile) in self.tiles().enumerate() {
            let here = [0, 1].map(|a| place[a] - tile.corner[a]);
            for &(r, k) in tile.squares.get(&square(here.map(|v| v as f32))).into_iter().flatten() {
                let bed = &tile.runs[r as usize].bed;
                let (a, b) = (&bed[k as usize], &bed[k as usize + 1]);
                let (t, far) = beside(here, a.at, b.at);
                let half = mix(a.half, b.half, t);
                if far - half > REACH {
                    continue;
                }
                let at = near[..count].iter().position(|o| (o.0, o.1) == (n, r)).unwrap_or_else(|| { count = (count + 1).min(near.len()); count - 1 });
                let (level, rocky) = (mix(a.level, b.level, t), mix(a.rocky, b.rocky, t));
                let long = [b.at[0] - a.at[0], b.at[1] - a.at[1]];
                let much = ((long[0] * long[0] + long[1] * long[1]).sqrt() + 0.05) / ((far - half).max(0.0) + 0.2).powi(3);
                for (sum, v) in round[at].iter_mut().zip([much, much * level, much * rocky]) {
                    *sum += v;
                }
                let new = (near[at].0, near[at].1) != (n, r);
                if new || far < near[at].2 + ABOUT {
                    if many == close.len() {
                        // (Full: only those are kept that still may be.)
                        many = 0;
                        for k in 0..close.len() {
                            if close[k].1 < near[close[k].0 as usize].2 + ABOUT {
                                close[many] = close[k];
                                many += 1;
                            }
                        }
                    }
                    if many < close.len() {
                        close[many] = (at as u8, far, level, half);
                        many += 1;
                    }
                }
                if new || far < near[at].2 {
                    let along = [b.at[0] - a.at[0], b.at[1] - a.at[1]];
                    let long = along[0].hypot(along[1]).max(1e-3);
                    let knot = Knot { half, level: mix(a.level, b.level, t), deep: mix(a.deep, b.deep, t), rocky: mix(a.rocky, b.rocky, t), ..*a };
                    // (As fast as the sheet over it, near enough.)
                    let long = long / (0.4 + 0.5 * section_speed(&knot, (a.level - b.level) / long));
                    near[at] = (n, r, far, knot, along.map(|v| v / long));
                }
            }
        }
        // (How high its own water is and how wide it is there: the nearest's, but over some 20 cm where that changes. The pool under
        // a fall is wider and lower than the lip over it, and a jump of metres from one cell to the next is drawn as hatches.)
        let mut own = [[0.0f32; 3]; 6];
        for &(at, far, level, half) in &close[..many] {
            let much = (-(far - near[at as usize].2).max(0.0) / 0.1).exp();
            for (sum, v) in own[at as usize].iter_mut().zip([much, much * level, much * half]) {
                *sum += v;
            }
        }
        for ((n, [much, level, rocky]), [most, own, half]) in near.iter_mut().zip(round).zip(own).take(count) {
            (n.3.half, n.3.level) = (half / most, own / most);
            // (In the water it is its own.)
            let off = ramp(0.0, 1.5, n.2 - n.3.half);
            // (Kept for the banks: they hold its own water, not that above a fall.)
            n.3.time = n.3.level;
            (n.3.level, n.3.rocky) = (mix(n.3.level, level / much, off), rocky / much);
        }
        let mut out = Shaped { ground, ..Shaped::default() };
        // (A river narrower than the ring's cells is not in it.)
        let shown = |k: &Knot| 2.0 * k.half > cell;
        // (Banks are no straight lines: the way to the water is taken a little longer here and shorter there.)
        let uneven = |wide: f64, kind| if count == 0 { 0.0 } else { (noise(place, wide, kind) - 0.5) * (1.0 - ramp(0.25, 0.6, cell / wide as f32)) };
        let (large, small, least) = (uneven(7.0, 11), uneven(2.3, 12), uneven(0.8, 13));
        let past = |far: f32, half: f32, rocky: f32| {
            let off = far - half;
            off + (0.45 * large + 0.18 * small) * half.min(3.0) + rocky * (1.6 * large + 1.3 * small + 0.5 * least) * ramp(-0.3, 1.5, off)
        };
        let near = || near[..count].iter().filter(|n| n.2 < f32::MAX && shown(&n.3));
        // Where the ground is lower than the water, a bank holds it.
        for &(_, _, far, ref k, _) in near() {
            let half = k.half.max(cell);
            let off = past(far, half, k.rocky);
            let bank = if off < 0.0 { k.level - bed(k, off, half) } else { k.time.min(k.level) + (0.2 * off).min(0.25) - (0.1 + 0.02 * (off - 5.0).max(0.0)) * (off - 5.0).max(0.0) };
            out.ground = out.ground.max(bank);
        }
        // Where it is higher, it is cut.
        let mut wall = 0.0f32;
        for &(_, _, far, ref k, ref runs) in near() {
            let half = k.half.max(cell);
            let off = past(far, half, k.rocky);
            let rise = |off: f32| mix(0.12 * off + 0.02 * off * off, 1.4 * off * (1.0 + 0.08 * off), k.rocky);
            let most = if off < 0.0 { k.level - bed(k, off, half) } else { (k.level + rise(off)).max(k.time + (0.2 * off).min(0.25)) };
            // (Never lower than the bank that holds its own water: beside a lip the mean level is lower than that.)
            // (With the rim: what stands there is seen from below too, and was left green.)
            let cut = out.ground - k.level - rise((off - 1.3).max(0.0));
            out.ground = out.ground.min(most);
            // (What is cut deep is cut into rock.)
            let walled = ramp(0.0, 0.9, cut) * k.rocky;
            wall = wall.max(walled);
            out.rocky = out.rocky.max(0.9 * ramp(0.3, 1.8, cut).max(walled));
            out.rocky = out.rocky.max(k.rocky * (1.0 - ramp(2.5, 8.0 + 0.6 * half, off)));
            if off < 0.0 && out.water.is_none_or(|w| w < k.level) {
                (out.water, out.runs) = (Some(k.level), *runs);
            }
        }
        // (On a wall no less than so much, or there is grass in the middle of it.)
        out.rock = out.rocky + (0.7 * large + 0.6 * small + 0.4 * least).max(mix(-1.0, -0.3, wall)) * ramp(0.1, 0.4, out.rocky) > 0.45;
        // Where it runs slowly, a river leaves what it carries: bars of sand and gravel along its sides, bare when the water is low.
        for &(_, _, far, ref k, _) in near() {
            let calm = 1.0 - ramp(0.10, 0.40, k.rocky);
            let half = k.half.max(cell);
            let off = past(far, half, k.rocky);
            if calm <= 0.0 || k.half > 45.0 || !(-1.6 * half..0.8 * half + 1.0).contains(&off) {
                continue;
            }
            // (One is a few times as long as the river is wide. The noises are of fixed widths, or a bar would change as the river gets wider.)
            let long = 0.65 * noise(place, 47.0, 31) + 0.35 * noise(place, 19.0, 32) - 0.5;
            let bar = calm * ramp(0.03, 0.15, long);
            if bar <= 0.0 {
                continue;
            }
            // From under the water up to a hand or two over it, and out over the bank.
            let floor = k.level - bed(k, off.min(0.0), half);
            let top = floor + (k.level + 0.27 + 0.10 * large - floor) * ramp(-0.95, -0.15, off / half);
            // (It goes down again behind: cut off at the water's edge, it ended in a step where the land is lower.)
            out.ground = mix(out.ground, out.ground.max(top - 0.3 * off.max(0.0)), bar);
            out.bar |= bar * ramp(0.45 * half + 0.8, 0.0, off + 1.2 * small + 0.6 * least) > 0.4 && out.ground < k.level + 0.9;
        }
        out.water = out.water.filter(|&w| w > out.ground);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_store::courses::Point;

    /// A valley that goes down to the east, steeply in its middle, to a lake 20 m high. The river is told 30 m beside its bottom, and a smaller one comes in from the north.
    fn made() -> Tile {
        let (cell, wide) = (40.96, 200);
        let place = |k: usize| (k as f64 + 0.5) * cell;
        let along = |x: f64| 120.0 - 0.004 * x - 70.0 * ramp(3000.0, 3500.0, x as f32) as f64;
        let high = |c: usize| {
            let (x, y) = (place(c % wide), place(c / wide));
            (along(x) + 0.12 * (y - 4000.0).abs()) as f32
        };
        let high: Vec<f32> = (0..wide * wide).map(high).collect();
        let water = (0..wide * wide).map(|c| if place(c % wide) > 6500.0 { (20.0 / STEP) as i32 } else { DRY }).collect();
        let high = high.iter().enumerate().map(|(c, h)| if place(c % wide) > 6500.0 { h.min(5.0) } else { *h }).collect();
        let ground = Ground { first: [0; 2], wide, cell, high, water };
        let course = |from: [f64; 2], to: [f64; 2], flow: f32| -> Course {
            let count = (apart(from, to) / 82.0) as usize;
            (0..=count).map(|k| Point { at: [0, 1].map(|a| from[a] + (to[a] - from[a]) * k as f64 / count as f64), level: 500.0, flow }).collect()
        };
        Tile::of([0.0; 2], &ground, vec![course([2000.0, 5500.0], [2000.0, 4000.0], 1.0), course([500.0, 4030.0], [6480.0, 4030.0], 20.0)])
    }

    #[test]
    fn water_runs_down_to_the_lake() {
        let tile = made();
        assert_eq!(tile.runs.len(), 2);
        for run in &tile.runs {
            assert!(run.sheet.windows(2).all(|k| k[1].level <= k[0].level + 0.01 && k[1].time >= k[0].time));
        }
        let (main, side) = (&tile.runs[0].sheet, &tile.runs[1].sheet);
        assert!((main.last().unwrap().level - 20.0).abs() < 0.2 && main.last().unwrap().at[0] > 6400.0);
        // It has left the curve for the bottom of the valley, and falls where that is steep.
        assert!(main.iter().filter(|k| (1000.0..2500.0).contains(&k.at[0])).all(|k| (k.at[1] - 4000.0).abs() < 15.0));
        // (And where the land ends some metres over the lake.)
        let falls: Vec<f32> = tile.falls.iter().filter(|f| f.flow > 10.0 && f.at[0] < 6000.0).map(|f| f.at[0]).collect();
        assert!(!falls.is_empty() && falls.iter().all(|x| (2800.0..3800.0).contains(x)), "{falls:?}");
        // The smaller one ends in it.
        let (end, half) = (side.last().unwrap(), section(20.0).0);
        assert!(main.iter().any(|k| (k.at[0] - end.at[0]).hypot(k.at[1] - end.at[1]) < 2.0 * half && (k.level - end.level).abs() < 0.5));
    }

    /// (The land's threads made nothing of such a place, and the loading never ended.)
    #[test]
    fn a_narrow_part_out_of_reach_beside_a_wide_one_in_reach() {
        let knot = |east: f32, half: f32| Knot { at: [100.0 + east, 100.0], level: 10.0, half, deep: 1.0, ..Knot::default() };
        let bed = vec![knot(-10.0, 2.0), knot(40.0, 2.0), knot(41.0, 40.0), knot(80.0, 40.0)];
        let mut squares = Squares::default();
        for c in 0..64 {
            squares.insert([c % 8, c / 8], (0..3).map(|k| (0, k)).collect());
        }
        let kept = Arc::new(OnceLock::new());
        let _ = kept.set(Tile { corner: [0.0; 2], runs: vec![Run { bed, sheet: Vec::new() }], falls: Vec::new(), squares });
        let rivers = Rivers(vec![kept]);
        for c in 0..200 * 200 {
            let at = [(c % 200) as f64, (c / 200) as f64];
            assert!(rivers.shape(at, 12.0, 0.01).ground.is_finite(), "{at:?}");
        }
    }

    #[test]
    fn every_ring_has_the_same_bed_and_its_banks_hold_the_water() {
        let kept = Arc::new(OnceLock::new());
        let _ = kept.set(made());
        let rivers = Rivers(vec![kept.clone()]);
        let calm = kept.get().unwrap().runs[0].bed.iter().filter(|k| (800.0..2500.0).contains(&k.at[0]) && (k.at[0] - 2000.0).abs() > 150.0);
        for k in calm {
            let at = |off: f64| [k.at[0] as f64, k.at[1] as f64 + off];
            for ground in [k.level - 3.0, k.level + 3.0] {
                let [near, far] = [0.01, 2.56].map(|cell| rivers.shape(at(0.0), ground, cell));
                assert!(near.water.is_some_and(|w| (w - k.level).abs() < 0.1 && w - near.ground > 0.5));
                assert!((near.ground - far.ground).abs() < 0.3);
                let bank = rivers.shape(at(k.half as f64 + 3.0), ground, 0.01);
                assert!(bank.water.is_none() && bank.ground > k.level);
            }
        }
    }
}
