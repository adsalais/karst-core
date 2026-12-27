//! The relief of a generated world too small for its tiles, which end at
//! cells of 41 m: gullies that run down the slopes and join, mounds on
//! what is nearly level, and ledges of harder rock across bare faces.
//!
//! It is worked out from the place and from the lie of the land there, and
//! kept nowhere, so it is the same in every chunk and for every player. A
//! ring has the bands no narrower than `CELLS` of its cells: a ring that
//! hands over to the next loses only what is about a cell high.
//!
//! The gullies are waves across the slope, each round a point of its own.
//! Each band runs down the land with the wider bands already on it, not down
//! the land alone, and so its gullies turn into theirs and join them.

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
const TURN: f32 = 1.6;
/// How far apart ledges are (m of height), how high for that, and how wide the patches are that have them (m).
const LEDGES: [f32; 2] = [23.0, 7.0];
/// (Above a quarter, the treads would lean back into the face.)
const LEDGE: f32 = 0.23;
const PATCH: f64 = 210.0;
/// How much of that is left where soil holds, in the widest band. Each narrower one has `SMOOTHED` of the share of the one before: soil creeps, and fills small gullies.
const SOIL: f32 = 0.38;
const SMOOTHED: f32 = 0.6;
/// How high mounds are for their width.
const MOUND: f32 = 0.022;

/// How a rock wears: how much it has of gullies, of ledges (1 at most) and of mounds.
pub type Way = [f32; 3];

/// The way of each rock, by its number in the store (`rock.rs` of world-builder).
pub fn way(rock: i32) -> Way {
    match rock {
        // Granite and gneiss: swells, hardly a bed.
        0 | 8 => [0.65, 0.0, 1.7],
        // Lavas: flows one on the other.
        1 | 2 | 24 => [0.9, 0.7, 1.0],
        // Limestone, dolomite and marble.
        3 | 4 | 25 => [0.7, 0.9, 1.0],
        // Sandstones, conglomerate and quartzite.
        5 | 18 | 19 | 21 => [0.55, 1.0, 0.8],
        // Schist and slate: they split into sharp ribs.
        6 | 7 => [1.2, 0.2, 1.0],
        // Tuff, clay, ash, mudstone, shale and marl.
        9 | 10 | 14 | 16 | 17 | 23 => [1.4, 0.1, 0.8],
        // Chalk: smooth downs.
        22 => [0.45, 0.0, 0.7],
        // What ice and falling stones left.
        12 | 13 => [0.6, 0.0, 1.8],
        // Wind-blown sand.
        20 => [0.0, 0.0, 0.6],
        // River plains and soil.
        _ => [0.8, 0.1, 0.8],
    }
}

fn luck(seed: u64, i: i64, j: i64) -> [f32; 3] {
    let mut v = seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(31);
    v = (v ^ (v >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v = (v ^ (v >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    v ^= v >> 31;
    [0, 21, 42].map(|by| ((v >> by) & 0x1F_FFFF) as f32 / 0x20_0000 as f32)
}

fn length([a, b]: [f32; 2]) -> f32 {
    (a * a + b * b).sqrt()
}

fn ramp(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The nine points round a place in each band, kept from one place to the next: those
/// beside each other mostly have the same, and finding them took longer than all the rest.
pub struct Near {
    seed: u64,
    cells: [Option<[i64; 2]>; BANDS],
    points: [Points; BANDS],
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
fn turns(u: f32) -> (f32, f32) {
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
    pub fn new(seed: u64) -> Near {
        Near { seed, cells: [None; BANDS], points: [Points::NONE; BANDS] }
    }

    /// What the small relief adds (m) at a place (m from the map's south-west corner), where the
    /// tiles' land rises by `rise` for each metre east and north, for a ring with cells of `step` m.
    /// `bare`: how much of the ground there is bare rock, 0 to 1, and `high`: how high the tiles' land is.
    /// `way`: how the rock there wears.
    pub fn at(&mut self, [east, north]: [f64; 2], rise: [f32; 2], bare: f32, high: f32, [gully, ledge, round_top]: Way, step: f64) -> f32 {
        let seed = self.seed;
        let (mut up, mut rise, mut wide, mut soil) = (0.0, rise, WIDEST, SOIL);
        let bare = ramp(bare);
        let steep = ramp((length(rise) - 0.35) / 0.4) * bare * ledge;
        for band in 0..BANDS {
            if wide < CELLS * step {
                break;
            }
            let (x, y) = (east / wide, north / wide);
            let (i, j) = (x.floor(), y.floor());
            let (x, y) = ((x - i) as f32, (y - j) as f32);
            let slope = length(rise);
            // (Across the slope, the unit of the waves.)
            let across = [-rise[1] / slope.max(1e-6), rise[0] / slope.max(1e-6)];
            let cell = [i as i64, j as i64];
            if self.cells[band] != Some(cell) {
                (self.cells[band], self.points[band]) = (Some(cell), Points::round(seed ^ ((band as u64) << 56), cell));
            }
            let points = &self.points[band];
            // (Four points at a time, which the processor does at once.)
            let mut sums = [[0.0f32; 4]; 4];
            for four in 0..3 {
                for k in 0..4 {
                    let (dx, dy) = (x - points.east[four][k], y - points.north[four][k]);
                    let near = (1.0 - (dx * dx + dy * dy)).max(0.0);
                    let near = near * near;
                    // (Further than a turn away, it counts for nothing.)
                    let (sin, cos) = turns(dx * across[0] + dy * across[1]);
                    sums[0][k] += near * points.deep[four][k] * cos;
                    sums[1][k] -= near * points.deep[four][k] * sin;
                    sums[2][k] += near * points.high[four][k];
                    sums[3][k] += near;
                }
            }
            let [wave, lean, mound, all] = sums.map(|of| of[0] + of[1] + of[2] + of[3]);
            // (Where no point is near, the waves are nothing.)
            let all = all + 0.05;
            let much = GULLY * gully * ramp((slope - FROM) / (WHOLE - FROM)) * (bare + (1.0 - bare) * soil);
            let w = wide as f32;
            // (Mounds of soil are as round as its gullies.)
            let round = bare + (1.0 - bare) * (soil / SOIL);
            up += w * (much * wave + MOUND * 2.0 * round_top * round * mound) / all;
            // How the waves lean, for the next band to run down them.
            let by = TURN * much * std::f32::consts::TAU * lean / all;
            rise = [rise[0] + by * across[0], rise[1] + by * across[1]];
            (wide, soil) = (wide * 0.5, soil * SMOOTHED);
        }
        if steep > 0.0 {
            // (Beds that dip a little, and wander.)
            let lie = high + (0.09 * east + 0.05 * north) as f32 + 26.0 * smooth(seed ^ 0xBED, [east, north], 340.0);
            for (k, thick) in LEDGES.into_iter().enumerate() {
                // (A face is some 1.4 times as wide as it is high: the step must be a few cells wide.)
                if (thick as f64) < 0.7 * CELLS * step {
                    break;
                }
                let t = (lie + up) / thick;
                let bed = t.floor();
                let t = t - bed;
                // Each bed is hard or soft of its own, and only shows here and there: all alike, they looked woven with the gullies.
                let own = seed ^ (0x1ED6E + k as u64) ^ ((bed as i64 as u64) << 20);
                let hard = ramp((luck(own, 0, 0)[0] - 0.45) / 0.4);
                if hard == 0.0 {
                    continue;
                }
                let there = hard * ramp(0.4 + 2.4 * smooth(own, [east, north], PATCH / (1 << k) as f64));
                // A level tread and a steep riser: 0 at both ends.
                up += steep * there * LEDGE * thick * (4.0 * t * (1.0 - t)) * (2.0 * t - 1.0);
            }
        }
        up
    }
}

/// How far from its place the rock is looked up (m), east and north: the borders of rocks are only known to 328 m, and would run straight.
pub fn astray(seed: u64, place: [f64; 2]) -> [f64; 2] {
    [0xEA57, 0x0_4074].map(|key| ASTRAY * (smooth(seed ^ key, place, 260.0) + 0.5 * smooth(seed ^ key ^ 0xFF_0000, place, 70.0)) as f64)
}

/// The most of `astray`, and more.
pub const ASTRAY: f64 = 260.0;

/// A smooth noise with bumps `wide` m wide, mostly within 0.5 of 0.
fn smooth(seed: u64, [east, north]: [f64; 2], wide: f64) -> f32 {
    let (x, y) = (east / wide, north / wide);
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (ramp((x - i) as f32), ramp((y - j) as f32));
    let at = |a: i64, b: i64| luck(seed, i as i64 + a, j as i64 + b)[0] - 0.5;
    (1.0 - v) * ((1.0 - u) * at(0, 0) + u * at(1, 0)) + v * ((1.0 - u) * at(0, 1) + u * at(1, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring's small relief is that of the next with its narrowest band more, which is under a cell of the next one high.
    #[test]
    fn a_ring_hands_over_little_to_the_next() {
        for k in 0..2000 {
            let place = [31_000.0 + 7.3 * k as f64, 52_000.0 + 3.1 * k as f64];
            for step in [0.64, 2.56, 10.24] {
                let apart = (Near::new(5).at(place, [0.5, 0.3], 1.0, 900.0, [1.0; 3], step) - Near::new(5).at(place, [0.5, 0.3], 1.0, 900.0, [1.0; 3], 2.0 * step)).abs();
                assert!(apart < step as f32, "{apart} m between cells of {step} m and the next");
            }
        }
    }

    #[test]
    fn gullies_run_down_the_slope() {
        let rise = [0.6, 0.0];
        let (mut along, mut across) = (0.0, 0.0);
        for k in 0..4000 {
            let [e, n] = [37.0 * (k % 80) as f64, 53.0 * (k / 80) as f64];
            // (The widest band alone: the others run down it.)
            let here = Near::new(5).at([e, n], rise, 1.0, 900.0, [1.0; 3], 20.0);
            along += (Near::new(5).at([e + 8.0, n], rise, 1.0, 900.0, [1.0; 3], 20.0) - here).abs();
            across += (Near::new(5).at([e, n + 8.0], rise, 1.0, 900.0, [1.0; 3], 20.0) - here).abs();
        }
        assert!(across > 1.8 * along, "{across} across, {along} along");
    }

    /// Chunks begin their rows at other places: what was kept on the way must not tell.
    #[test]
    fn a_place_is_the_same_whichever_way_it_is_come_to() {
        let mut near = Near::new(5);
        for k in 0..5000 {
            let place = [31_000.0 + 1.7 * (k % 70) as f64, 52_000.0 + 1.7 * (k / 70) as f64];
            let of = |near: &mut Near| near.at(place, [0.5, 0.3], 0.8, 900.0, [1.0; 3], 0.16);
            assert_eq!(of(&mut near), of(&mut Near::new(5)));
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
}
