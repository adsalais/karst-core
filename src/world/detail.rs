//! The relief of a generated world too small for its tiles, which end at
//! cells of 41 m: gullies that run down the slopes and join, mounds on
//! what is nearly level, ledges of harder rock across bare faces and cracks
//! in them, and outcrops of rock on the steeper parts of hills.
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
/// How wide the blocks are that cracks part (m).
const BLOCKS: [f64; 2] = [4.2, 1.1];
/// How much of that is left where soil holds, in the widest band. Each narrower one has `SMOOTHED` of the share of the one before: soil creeps, and fills small gullies.
const SOIL: f32 = 0.38;
const SMOOTHED: f32 = 0.6;
/// How high mounds are for their width.
const MOUND: f32 = 0.022;

/// How a rock wears: how much it has of gullies, of ledges (1 at most), of mounds, of cracks, and of outcrops.
pub type Way = [f32; 5];

/// The way of each rock, by its number in the store (`rock.rs` of world-builder).
pub fn way(rock: i32) -> Way {
    match rock {
        // Granite and gneiss: swells, hardly a bed.
        0 | 8 => [0.65, 0.0, 1.7, 0.7, 0.9],
        // Lavas: flows one on the other.
        1 | 2 | 24 => [0.9, 0.7, 1.0, 1.0, 0.8],
        // Limestone, dolomite and marble.
        3 | 4 | 25 => [0.7, 0.9, 1.0, 1.0, 1.0],
        // Sandstones, conglomerate and quartzite.
        5 | 18 | 19 | 21 => [0.55, 1.0, 0.8, 0.8, 1.0],
        // Schist and slate: they split into sharp ribs.
        6 | 7 => [1.2, 0.2, 1.0, 0.9, 0.8],
        // Tuff, clay, ash, mudstone, shale and marl.
        9 | 10 | 14 | 16 | 17 | 23 => [1.4, 0.1, 0.8, 0.15, 0.0],
        // Chalk: smooth downs.
        22 => [0.45, 0.0, 0.7, 0.3, 0.35],
        // What ice and falling stones left.
        12 | 13 => [0.6, 0.0, 1.8, 0.0, 0.0],
        // Wind-blown sand.
        20 => [0.0, 0.0, 0.6, 0.0, 0.0],
        // River plains and soil.
        _ => [0.8, 0.1, 0.8, 0.1, 0.0],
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

pub fn ramp(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The nine points round a place in each band, kept from one place to the next: those
/// beside each other mostly have the same, and finding them took longer than all the rest.
pub struct Near {
    seed: u64,
    cells: [Option<[i64; 2]>; BANDS + BLOCKS.len()],
    points: [Points; BANDS + BLOCKS.len()],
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
    /// Bare rock is broken along cracks into blocks, each a little higher or lower than the next and leaning its own way (m, from the rock as it would be whole).
    fn blocks(&mut self, k: usize, [east, north]: [f64; 2], wide: f64) -> f32 {
        // (Longer one way than the other. No crack goes on for long: those of the Python prototype crossed the whole land, and drew a grid on it.)
        let (x, y) = ((0.8 * east + 0.6 * north) / (1.5 * wide), (0.8 * north - 0.6 * east) / wide);
        let (i, j) = (x.floor(), y.floor());
        let (x, y) = ((x - i) as f32, (y - j) as f32);
        let points = self.round(BANDS + k, [i as i64, j as i64]);
        let mut nearest = [(f32::MAX, 0, 0); 2];
        for n in 0..9 {
            let (four, l) = (n / 4, n % 4);
            let (dx, dy) = (x - points.east[four][l], y - points.north[four][l]);
            let far = dx * dx + dy * dy;
            if far < nearest[0].0 {
                nearest = [(far, four, l), nearest[0]];
            } else if far < nearest[1].0 {
                nearest[1] = (far, four, l);
            }
        }
        let [(far, a, b), (next, c, d)] = nearest;
        let (ex, ey) = (points.east[a][b] - points.east[c][d], points.north[a][b] - points.north[c][d]);
        // How far the crack is that parts it from the next block, in widths of a block.
        let edge = (next - far) / (2.0 * (ex * ex + ey * ey).sqrt().max(1e-3));
        // How high a block is here, by its own middle.
        let block = |four: usize, l: usize| {
            let (dx, dy) = (x - points.east[four][l], y - points.north[four][l]);
            0.13 * points.high[four][l] + 0.07 * dx * (points.deep[four][l] - 1.0) + 0.12 * dy * points.high[four][l]
        };
        // (At the crack both are as high as each other: with a sheer step there, a steep face was all teeth.)
        let own = 0.5 + 0.5 * ramp(edge / 0.13);
        let open = 1.0 - ramp(edge / 0.06);
        wide as f32 * (own * block(a, b) + (1.0 - own) * block(c, d) - 0.05 * open)
    }

    /// The nine points round a cell, of a band or of a size of blocks.
    fn round(&mut self, which: usize, cell: [i64; 2]) -> &Points {
        if self.cells[which] != Some(cell) {
            (self.cells[which], self.points[which]) = (Some(cell), Points::round(self.seed ^ ((which as u64) << 56), cell));
        }
        &self.points[which]
    }

    pub fn new(seed: u64) -> Near {
        Near { seed, cells: [None; BANDS + BLOCKS.len()], points: [Points::NONE; BANDS + BLOCKS.len()] }
    }

    /// What the small relief adds (m) at a place (m from the map's south-west corner), where the
    /// tiles' land rises by `rise` for each metre east and north, for a ring with cells of `step` m.
    /// `bare`: how much of the ground there is bare rock, 0 to 1, and `high`: how high the tiles' land is.
    /// `way`: how the rock there wears.
    pub fn at(&mut self, [east, north]: [f64; 2], rise: [f32; 2], bare: f32, high: f32, [gully, ledge, round_top, crack, _]: Way, step: f64) -> f32 {
        let seed = self.seed;
        let (mut up, mut rise, mut wide, mut soil) = (0.0, rise, WIDEST, SOIL);
        let bare = ramp(bare);
        let lies = length(rise);
    let steep = ramp((lies - 0.35) / 0.4) * bare * ledge;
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
            let points = self.round(band, cell);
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
        // (Less where it is steep: what is added goes up, not out of the face, and cracks came out as teeth there.)
        let cracked = ramp((bare - 0.35) / 0.4) * crack / (1.0 + lies * lies);
        if cracked > 0.0 {
            for (k, wide) in BLOCKS.into_iter().enumerate() {
                // (A quarter of them in each of four rings: they are sheer, and came up all at once.)
                let (mut much, mut cells) = (0.0f32, wide / step);
                while cells >= CELLS && much < 1.0 {
                    (much, cells) = (much + 0.25, cells * 0.5);
                }
                if much == 0.0 {
                    break;
                }
                up += cracked * much.min(1.0) * self.blocks(k, [east, north], wide);
            }
        }
        up
    }
}

/// How far from its place the rock is looked up (m), east and north: the borders of rocks are only known to 328 m, and would run straight.
pub fn astray(seed: u64, place: [f64; 2]) -> [f64; 2] {
    [0xEA57, 0x0_4074].map(|key| ASTRAY * (smooth(seed ^ key, place, 260.0) + 0.5 * smooth(seed ^ key ^ 0xFF_0000, place, 70.0)) as f64)
}

/// How high harder rock stands out of a hill (m).
pub const STANDS: f32 = 3.2;

/// How likely an outcrop is on such a slope of such rock.
fn hard(slope: f32, [.., outcrops]: Way) -> f32 {
    outcrops * (0.25 * ramp((slope - 0.05) / 0.1) + 0.75 * ramp((slope - 0.14) / 0.3))
}

/// Where harder parts of the rock wore slower than what was round them, and stand out of a hill with no soil on them: 0 to 1.
/// `high` is how high the tiles' land is there (m).
pub fn outcrop(seed: u64, place: [f64; 2], slope: f32, high: f32, way: Way) -> f32 {
    let hard = hard(slope, way);
    if hard <= 0.0 {
        return 0.0;
    }
    // A hard bed comes out all along a hill at about one height, here and there; what has no beds (granite) comes out in heaps.
    let [.., crack, _] = way;
    let beds = way[1].min(crack);
    let lie = high as f64 + 0.09 * place[0] + 0.05 * place[1];
    let bed = smooth(seed ^ 0xBA2, [lie, 0.0], 24.0);
    // (No narrower than some cells of the maps that colour it, of 20 m: narrower ones stood there green.)
    let heap = 0.7 * smooth(seed ^ 0xBA3, place, 130.0) + 0.5 * smooth(seed ^ 0xBA4, place, 58.0);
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
                let apart = (Near::new(5).at(place, [0.5, 0.3], 1.0, 900.0, [1.0; 5], step) - Near::new(5).at(place, [0.5, 0.3], 1.0, 900.0, [1.0; 5], 2.0 * step)).abs();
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
            let here = Near::new(5).at([e, n], rise, 1.0, 900.0, [1.0; 5], 20.0);
            along += (Near::new(5).at([e + 8.0, n], rise, 1.0, 900.0, [1.0; 5], 20.0) - here).abs();
            across += (Near::new(5).at([e, n + 8.0], rise, 1.0, 900.0, [1.0; 5], 20.0) - here).abs();
        }
        assert!(across > 1.8 * along, "{across} across, {along} along");
    }

    /// Chunks begin their rows at other places: what was kept on the way must not tell.
    #[test]
    fn a_place_is_the_same_whichever_way_it_is_come_to() {
        let mut near = Near::new(5);
        for k in 0..5000 {
            let place = [31_000.0 + 1.7 * (k % 70) as f64, 52_000.0 + 1.7 * (k / 70) as f64];
            let of = |near: &mut Near| near.at(place, [0.5, 0.3], 0.8, 900.0, [1.0; 5], 0.16);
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

    /// Far cells are told a share, near ones the outcrops: a hill must keep as much rock as one comes to it.
    #[test]
    fn as_many_outcrops_from_far_as_from_near() {
        for (rock, slope) in [(3, 0.1), (3, 0.2), (3, 0.6), (0, 0.2), (0, 0.4), (5, 0.25), (22, 0.6)] {
            let count = 60_000;
            let near: f32 = (0..count).map(|k| {
                let place = [31_000.0 + 23.0 * (k % 300) as f64, 52_000.0 + 23.0 * (k / 300) as f64];
                outcrop(5, place, slope, 400.0 + slope * 23.0 * (k % 300) as f32, way(rock))
            }).sum::<f32>() / count as f32;
            let far = outcrops(slope, way(rock));
            assert!((near - far).abs() < 0.015, "rock {rock}, slope {slope}: {near} near, {far} far");
        }
    }
}
