//! The small still waters of a generated world: pools of bogs and marshes, tarns of the mountains. The tiles know none, as most are
//! smaller than their cells.
//!
//! Each is a thing of its own (`Pool`), found once from the land round it, for a square of the map at a time (`Read`). Its water lies level, under
//! the lowest place of its rim, and its outline is a function of the place alone (`Pool::off`). The ground of every ring is
//! shaped to that, and the water drawn to that same line: so it is as large from anywhere. (When they were a noise in the ground, their shore was where
//! the ground of a ring happened to cut the water, and moved as one came nearer. And their water leaned with the slope.)

use crate::world::atlas::Atlas;
use crate::world::detail::{luck, ramp, smooth};
use crate::world::rivers::Corner;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Side of the squares that pools are found for (m), and how far one may reach out of its own.
pub const SQUARE: f64 = 327.68;
pub const OUT: f64 = 84.0;
/// Squares that are kept.
const KEPT: usize = 12_000;
/// The grids that their middles are lots of: how wide a cell is (m), the least and the most of half their width, and how likely one is.
const GRIDS: [(f64, f32, f32, f32); 2] = [(116.0, 11.0, 34.0, 0.62), (47.0, 3.5, 11.0, 0.50)];
/// The same for old bends of rivers: rings that are open on one side. Only as near to a river that runs as this (m), and few. (All over a plain they
/// were horseshoes that somebody had stamped there.)
const BENDS: (f64, f32, f32, f32) = (178.0, 3.0, 9.0, 0.30);
const BESIDE: f32 = 95.0;
/// How far the land round one may rise from one side to the other (m).
const LEANS: f32 = 1.1;
/// How far from its shore it shapes the ground (m).
const BANK: f32 = 5.0;
/// How far off they are drawn (m).
const SEEN: f64 = 4200.0;

#[derive(Clone, Copy, Debug)]
pub struct Pool {
    /// Its middle (m from the map's south-west corner).
    pub at: [f64; 2],
    /// Half its width, more or less (m).
    pub half: f32,
    /// How high its water stands above the sea (m).
    pub level: f32,
    /// Two rounds beside its middle, for its shape: where (m), and half as wide as they are.
    beside: [[f32; 3]; 2],
    /// It is part of a ring round `at`.
    bend: Option<Bend>,
    seed: u64,
}

#[derive(Clone, Copy, Debug)]
struct Bend {
    /// From the middle of the ring to that of the water (m).
    far: f32,
    /// Which way its middle lies, and the cosine of how far it goes on to either side of that.
    way: [f32; 2],
    open: f32,
    ends: [[f32; 2]; 2],
}

impl Bend {
    fn new(half: f32, lots: [f32; 3]) -> Bend {
        let way = turn(lots[0], lots[1]);
        let (far, open) = (half * (2.8 + 3.0 * lots[2]), 0.75 - 1.45 * lots[1]);
        let side = (1.0 - open * open).sqrt();
        let end = |s: f32| [far * (way[0] * open - s * way[1] * side), far * (way[1] * open + s * way[0] * side)];
        Bend { far, way, open, ends: [end(1.0), end(-1.0)] }
    }

    fn off(&self, [x, y]: [f32; 2], half: f32) -> f32 {
        let far = (x * x + y * y).sqrt().max(1e-3);
        let along = (x * self.way[0] + y * self.way[1]) / far;
        // (Narrower toward its ends.)
        if along > self.open {
            (far - self.far).abs() - half * (0.55 + 0.45 * ramp((along - self.open) / (1.0 - self.open) * 2.0))
        } else {
            self.ends.iter().map(|e| ((x - e[0]) * (x - e[0]) + (y - e[1]) * (y - e[1])).sqrt()).fold(f32::MAX, f32::min) - 0.55 * half
        }
    }
}

/// A way for two lots, without a sine.
fn turn(a: f32, b: f32) -> [f32; 2] {
    let (x, y) = (a - 0.5, b - 0.5 + 1e-3);
    let long = (x * x + y * y).sqrt();
    [x / long, y / long]
}

impl Pool {
    fn new(seed: u64, at: [f64; 2], half: f32, lots: [f32; 3]) -> Pool {
        let [a, b] = [turn(lots[0], lots[1]), turn(lots[1], lots[2])];
        Pool {
            at,
            half,
            level: 0.0,
            beside: [[0.62 * half * a[0], 0.62 * half * a[1], half * (0.35 + 0.35 * lots[2])], [0.7 * half * b[0], 0.7 * half * b[1], half * (0.25 + 0.4 * lots[0])]],
            bend: None,
            seed,
        }
    }

    /// How far a place is from its shore (m): less than 0 in the water.
    pub fn off(&self, place: [f64; 2]) -> f32 {
        // (Bent by noises, the widest as wide as the pool: bays and spits.)
        let by = |a: usize| {
            let kind = self.seed ^ 0xF0 ^ (a as u64) << 40;
            0.75 * self.half * smooth(kind, place, 1.1 * self.half as f64 + 3.0) + (0.5 * self.half).min(5.0) * smooth(kind ^ 1, place, 0.35 * self.half as f64 + 2.0) + 0.7 * smooth(kind ^ 2, place, 2.1)
        };
        let [x, y] = [0, 1].map(|a| (place[a] - self.at[a]) as f32 + by(a));
        if let Some(bend) = &self.bend {
            return bend.off([x, y], self.half);
        }
        let round = |[u, v, half]: [f32; 3]| ((x - u) * (x - u) + (y - v) * (y - v)).sqrt() - half;
        self.beside.iter().map(|&b| round(b)).fold(round([0.0, 0.0, 0.62 * self.half]), |a, b| {
            // (Two that meet have no notch between them.)
            let k = 0.25 * self.half;
            let near = (k - (a - b).abs()).max(0.0) / k;
            a.min(b) - 0.25 * k * near * near
        })
    }

    /// How far from its middle its water goes at the most (m).
    fn wide(&self) -> f64 {
        self.bend.map_or(1.95 * self.half, |b| b.far + 2.1 * self.half) as f64 + 6.0
    }

    /// How far from its middle a place may be to matter (m).
    fn reach(&self) -> f64 {
        self.wide() + BANK as f64
    }

    /// The ground at a place, `ground` high without it (m), if the pool has a say there: the bed under its water, a low bank round it.
    fn shape(&self, place: [f64; 2], ground: f32) -> Option<(f32, bool)> {
        if (0..2).any(|a| (place[a] - self.at[a]).abs() > self.reach()) {
            return None;
        }
        let off = self.off(place);
        if off > BANK {
            return None;
        }
        if off < 0.0 {
            let deep = 0.12 + (0.32 * -off).min(0.25 + 0.05 * self.half);
            return Some((ground.min(self.level - deep), true));
        }
        // (It lets go of what is higher a little further out than of what is lower.)
        let low = self.level + 0.10 - 0.25 * (off - 2.0).max(0.0) * (off - 2.0).max(0.0);
        let high = self.level + 0.10 + 0.22 * off + 0.10 * off * off;
        let hold = 1.0 - ramp((off / BANK - 0.5) / 0.5);
        Some((ground + (ground.min(high).max(low) - ground) * hold, false))
    }
}

/// The pools near some places.
pub struct Pools(Vec<Pool>);

impl Pools {
    /// The ground at a place and the water over it, if there is any (m), `ground` high without them, in a ring whose cells are `cell` m wide.
    pub fn shape(&self, place: [f64; 2], ground: f32, cell: f32) -> (f32, Option<f32>) {
        let (mut high, mut water) = (ground, None);
        for pool in self.0.iter().filter(|p| p.half > cell) {
            if let Some((shaped, wet)) = pool.shape(place, high) {
                high = shaped;
                water = if wet { Some(pool.level) } else { water };
            }
        }
        (high, water.filter(|&w| w > high))
    }
}

type Square = Arc<[Pool]>;

/// The squares looked at so far, each with when it was last asked for.
#[derive(Default)]
pub struct Read(Mutex<(u64, HashMap<[i64; 2], (u64, Square)>)>);

impl Read {
    fn square(&self, atlas: &Atlas, at: [i64; 2]) -> Square {
        {
            let mut held = self.0.lock().unwrap();
            held.0 += 1;
            let now = held.0;
            if let Some(had) = held.1.get_mut(&at) {
                had.0 = now;
                return had.1.clone();
            }
        }
        // (Outside the lock.)
        let new: Square = found(atlas, at).into();
        let mut held = self.0.lock().unwrap();
        let now = held.0;
        held.1.insert(at, (now, new.clone()));
        if held.1.len() > KEPT {
            let mut ages: Vec<u64> = held.1.values().map(|t| t.0).collect();
            let middle = ages.len() / 2;
            let old = *ages.select_nth_unstable(middle).1;
            held.1.retain(|_, t| t.0 > old);
        }
        new
    }

    /// Those that a box of the map (m) needs, for a ring whose cells are `cell` m wide.
    pub fn near(&self, atlas: &Atlas, lo: [f64; 2], hi: [f64; 2], cell: f32) -> Option<Pools> {
        // (No pool is as wide as two such cells.)
        if cell > GRIDS[0].2 {
            return None;
        }
        let range = |a: usize| ((lo[a] - OUT - 10.0) / SQUARE).floor() as i64..=((hi[a] + OUT + 10.0) / SQUARE).floor() as i64;
        let mut out = Vec::new();
        for j in range(1) {
            for i in range(0) {
                out.extend(self.square(atlas, [i, j]).iter().filter(|p| (0..2).all(|a| p.at[a] + p.reach() > lo[a] && p.at[a] - p.reach() < hi[a])));
            }
        }
        (!out.is_empty()).then_some(Pools(out))
    }

    /// The water of those round the camera, as pieces of the mesh that rivers have, from `origin`: four corners each, with a speed of 0, and as their share how far in from the shore they are (m).
    pub fn mesh(&self, atlas: &Atlas, eye: DVec3, origin: DVec3, out: &mut Vec<Corner>) {
        let middle = atlas.on_map(eye.x as i64, eye.z as i64);
        let range = |a: usize| ((middle[a] - SEEN) / SQUARE).floor() as i64..=((middle[a] + SEEN) / SQUARE).floor() as i64;
        for j in range(1) {
            for i in range(0) {
                for pool in self.square(atlas, [i, j]).iter() {
                    let far = (pool.at[0] - middle[0]).hypot(pool.at[1] - middle[1]);
                    // (Under two pixels wide there is nothing to see: river_seen.wgsl thins them out before.)
                    if far > SEEN || (pool.half as f64) < 0.0025 * far {
                        continue;
                    }
                    let reach = pool.wide();
                    // (As fine as its outline, further off as fine as it is seen.)
                    let parts = (2.0 * reach / (0.05 * pool.half as f64 + 0.35).max(0.006 * far)).ceil().clamp(6.0, 72.0) as usize;
                    let place = |k: usize| [k % (parts + 1), k / (parts + 1)].map(|v| (2.0 * v as f64 / parts as f64 - 1.0) * reach);
                    let corners: Vec<([f64; 2], f32)> = (0..(parts + 1) * (parts + 1)).map(|k| {
                        let [x, y] = place(k);
                        let at = [pool.at[0] + x, pool.at[1] + y];
                        (at, -pool.off(at))
                    }).collect();
                    let high = (atlas.level(pool.level) as f64 - origin.y) as f32;
                    for k in (0..parts * parts).map(|k| k / parts * (parts + 1) + k % parts) {
                        let four = [k, k + 1, k + parts + 1, k + parts + 2].map(|k| corners[k]);
                        if four.iter().all(|c| c.1 < 0.0) {
                            continue;
                        }
                        for (at, inside) in four {
                            let p = atlas.place(at) - origin;
                            out.push([p.x as f32, high, p.z as f32, pool.half * 100.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, inside, 0.0]);
                        }
                    }
                }
            }
        }
    }
}

/// The pools whose middle is in a square of the map.
fn found(atlas: &Atlas, square: [i64; 2]) -> Vec<Pool> {
    let corner = square.map(|v| v as f64 * SQUARE);
    let seed = atlas.about.seed as u64;
    let mut out: Vec<Pool> = Vec::new();
    // (Most land has none.)
    let Some(land) = atlas.wet_land(corner, SQUARE, OUT + 20.0) else { return out };
    for (n, (wide, least, most, many)) in [BENDS].into_iter().chain(GRIDS).enumerate() {
        let range = |a: usize| (corner[a] / wide).floor() as i64..=((corner[a] + SQUARE) / wide).floor() as i64;
        for (i, j) in range(1).flat_map(|j| range(0).map(move |i| (i, j))) {
            let own = seed ^ 0xF8 ^ (n as u64) << 32;
            let ([a, b, lot], lots) = (luck(own, i, j), luck(own ^ 0x55, i, j));
            let at = [(i as f64 + 0.15 + 0.7 * a as f64) * wide, (j as f64 + 0.15 + 0.7 * b as f64) * wide];
            if (0..2).any(|a| at[a] < corner[a] || at[a] >= corner[a] + SQUARE) {
                continue;
            }
            // (Many here and none there.)
            let habit = land.habit(at);
            let much = if n == 0 { habit.scars } else { habit.ponds };
            // (And nearly everywhere in the wettest land.)
            let some = ramp(0.5 + 0.55 * (much - 1.0).max(0.0) + 2.2 * smooth(seed ^ 0xD0, at, 620.0) + 0.9 * smooth(seed ^ 0xD1, at, 170.0));
            if lot > (many * much.min(1.5)).min(0.95) * some {
                continue;
            }
            if n == 0 && !land.by_river(at, BESIDE) {
                continue;
            }
            // As large as the land is level: its water would stand high on one side, or cut deep into the other.
            let (_, lies) = land.lie(at);
            let half = (least + (most - least) * lots[0] * lots[0]).min(if n == 0 { 0.1 } else { 0.42 } * LEANS / lies.max(1e-3));
            if half < 0.8 * least {
                continue;
            }
            let mut pool = Pool::new(seed ^ (i as u64) << 20 ^ j as u64, at, half, lots);
            if n == 0 {
                pool.bend = Some(Bend::new(half, luck(own ^ 0x56, i, j)));
            }
            let far = |q: &Pool| (q.at[0] - at[0]).hypot(q.at[1] - at[1]) < 0.8 * (q.wide() + pool.wide());
            if out.iter().any(far) {
                continue;
            }
            // The land in it and along its shore. None where a lake or a river is.
            const ACROSS: usize = 11;
            let places = (0..ACROSS * ACROSS).map(|k| [0, 1].map(|a| at[a] + ([k % ACROSS, k / ACROSS][a] as f64 / 5.0 - 1.0) * pool.wide()));
            let (mut low, mut high, mut fits) = (land.lie(at).0, f32::MIN, true);
            if pool.bend.is_some() {
                low = f32::MAX;
            }
            for place in places.filter(|&p| pool.off(p) < 7.0) {
                let lie = land.lie(place).0;
                (low, high) = (low.min(lie), high.max(lie));
                if high - low > 2.0 * LEANS || land.by_water(place) || land.by_river(place, 11.0) {
                    fits = false;
                    break;
                }
            }
            if !fits || high == f32::MIN {
                continue;
            }
            // (Sand holds no water.)
            let ends = [-1.0, 1.0].map(|s| at.map(|v| v + s * pool.wide()));
            if atlas.coast_near(ends[0], ends[1]).is_some_and(|coast| [at, ends[0], ends[1], [ends[0][0], ends[1][1]], [ends[1][0], ends[0][1]]].iter().any(|&p| coast.shows(seed, p) > 0.0)) {
                continue;
            }
            pool.level = low - 0.22;
            out.push(pool);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> impl Iterator<Item = Pool> {
        (0..40).map(|k| {
            let half = 4.0 + 0.7 * k as f32;
            let bend = (k % 2 == 1).then(|| Bend::new(0.3 * half, luck(4, k as i64, 1)));
            Pool { level: 100.0, bend, half: if bend.is_some() { 0.3 * half } else { half }, ..Pool::new(k, [5000.0, 7000.0], half, luck(3, k as i64, 1)) }
        })
    }

    /// Whatever the land is, water stands in it to its line and nowhere past it.
    #[test]
    fn its_water_ends_at_its_line() {
        for pool in some() {
            let wide = pool.reach();
            let mut wet = 0;
            for k in 0..80 * 80 {
                let place = [0, 1].map(|a| pool.at[a] + ([k % 80, k / 80][a] as f64 / 40.0 - 1.0) * wide);
                for ground in [99.8, 100.3, 101.5] {
                    let (high, water) = Pools(vec![pool]).shape(place, ground, 0.01);
                    let off = pool.off(place);
                    assert_eq!(water.is_some(), off < 0.0, "{off} m off");
                    assert!(if off < 0.0 { high < 99.9 } else { off > 2.0 || high >= 100.0 });
                    wet += water.is_some() as i32;
                }
            }
            // (There is some, all of it within reach. The smallest take a fiftieth of the box.)
            assert!(wet > 150, "{wet}: {pool:?}");
            for k in 0..=80 {
                let along = (k as f64 / 40.0 - 1.0) * wide;
                assert!([[along, wide], [along, -wide], [wide, along], [-wide, along]].iter().all(|p| pool.off([pool.at[0] + p[0], pool.at[1] + p[1]]) > 0.0), "{pool:?}");
            }
        }
    }

    #[test]
    fn the_ground_has_no_step_round_it() {
        for pool in some() {
            for k in 0..4000 {
                let at = |k: i32| [pool.at[0] + k as f64 * 0.02, pool.at[1] + 1.0];
                let [a, b] = [k, k + 1].map(|k| (Pools(vec![pool]).shape(at(k), 100.9, 0.01).0, pool.off(at(k))));
                // (But at the water's line, where the bed begins under it.)
                assert!((a.0 - b.0).abs() < if a.1 * b.1 <= 0.0 { 0.35 } else { 0.12 }, "{a:?} {b:?}");
            }
        }
    }
}
