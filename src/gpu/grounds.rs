//! What the grounds of a generated world are made of, up close: rocks, stones,
//! soils, turf, sand and snow, each a square picture that repeats, made here as
//! the program starts (`shaders/grounds.wgsl` lays them on the land).
//!
//! A texel holds how the surface leans along the picture's two sides, how high
//! it is and a tone of its own (each stone, blade or bed another). The coarser
//! versions are plain means, so a ground read from far is its mean colour and
//! level, and nothing of it glitters. Read at several sizes at once, one picture
//! gives the cracks in a block and those of a whole cliff.

/// Texels along each side.
pub const SIZE: usize = 1024;
const N: f32 = SIZE as f32;

/// The pictures, in this order (`GROUND_*` in the shaders).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    /// Rock worn smooth, with pits and few cracks: granite, thick sandstone.
    Massive,
    /// Rock broken along its joints into blocks.
    Broken,
    /// The face of beds, cut by joints. Its second side is up.
    Bedded,
    /// Thin leaves of slate and schist, that run along its second side.
    Leaves,
    /// Limestone that rain has cut runnels into.
    Karren,
    Lava,
    /// Sharp stones, one over the other.
    Scree,
    /// Stones that water has rolled.
    Pebbles,
    /// Small stones on fine ground.
    Gravel,
    Soil,
    /// Mud that dried and cracked.
    Mud,
    Turf,
    /// Tufts of dry grass, with bare ground between them.
    Tussock,
    /// Cushions and small leaves: heath, moss, low shrubs.
    Heath,
    /// Fallen needles, leaves and twigs.
    Litter,
    /// Sand the wind has rippled, along its second side.
    Ripples,
    Snow,
    /// Old ice that the sun has polished: smooth swells, with long thin cracks.
    Ice,
    /// The face of ice that has broken off: columns side by side, along its second side, with sharp clefts between them.
    Flutes,
    /// The skin of lava that flowed on under it: pushed into ropes that bend down the flow, between smooth swells and plates that broke.
    Ropes,
}

use Ground::*;
pub const GROUNDS: [Ground; 20] = [Massive, Broken, Bedded, Leaves, Karren, Lava, Scree, Pebbles, Gravel, Soil, Mud, Turf, Tussock, Heath, Litter, Ripples, Snow, Ice, Flutes, Ropes];

impl Ground {
    /// How high it is, from its lowest to its highest, for how wide the picture is.
    fn deep(self) -> f32 {
        match self {
            Massive => 0.035,
            Broken => 0.095,
            Bedded => 0.09,
            Leaves => 0.05,
            Karren => 0.045,
            Lava => 0.07,
            Scree => 0.11,
            Pebbles => 0.075,
            Gravel => 0.028,
            Soil => 0.03,
            Mud => 0.022,
            Turf => 0.055,
            Tussock => 0.075,
            Heath => 0.07,
            Litter => 0.03,
            Ripples => 0.012,
            Snow => 0.018,
            Ice => 0.012,
            Flutes => 0.075,
            Ropes => 0.055,
        }
    }
}

/// The steepest slope a texel can hold.
pub const STEEPEST: f32 = 2.0;

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Some numbers from 0 to 1 out of one hash.
fn lots(h: u32) -> [f32; 4] {
    let g = h.wrapping_mul(0x9E37_79B1) ^ (h >> 13);
    [h & 0xFFFF, h >> 16, g & 0xFFFF, g >> 16].map(|v| v as f32 / 65536.0)
}

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A smooth noise with `p` bumps to a side, within 1 of 0 and mostly within 0.5. `u` and `v`: a place in the picture, whose sides are 1 long. `p` by `q` where it is stretched.
fn noise2(u: f32, v: f32, [p, q]: [i32; 2], seed: u32) -> f32 {
    let (x, y) = (u * p as f32, v * q as f32);
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (x - i, y - j);
    let at = |a: i32, b: i32| {
        let h = hash((i as i32 + a).rem_euclid(p), (j as i32 + b).rem_euclid(q), seed);
        let (dx, dy) = (f - a as f32, g - b as f32);
        match h & 7 {
            0 => dx + dy,
            1 => dy - dx,
            2 => dx - dy,
            3 => -dx - dy,
            4 => 1.414 * dx,
            5 => -1.414 * dx,
            6 => 1.414 * dy,
            _ => -1.414 * dy,
        }
    };
    let [s, t] = [f, g].map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
    let low = at(0, 0) + s * (at(1, 0) - at(0, 0));
    let up = at(0, 1) + s * (at(1, 1) - at(0, 1));
    low + t * (up - low)
}

fn noise(u: f32, v: f32, p: i32, seed: u32) -> f32 {
    noise2(u, v, [p, p], seed)
}

/// Noises each half as wide as the one before and `gain` as high.
fn rough(u: f32, v: f32, p: i32, many: u32, gain: f32, seed: u32) -> f32 {
    let (mut sum, mut high) = (0.0, 1.0);
    for k in 0..many {
        sum += high * noise(u, v, p << k, seed + k);
        high *= gain;
    }
    sum
}

/// The blocks that joints part, `p` to a side: how high and which way each leans (in widths of a block), how far its edge is, and its number.
/// Joints run two ways, about square to each other, as they do in rock.
fn blocks(u: f32, v: f32, [p, q]: [i32; 2], seed: u32) -> (f32, f32, u32) {
    let (x, y) = (u * p as f32, v * q as f32);
    let (i, j) = (x.floor(), y.floor());
    let mut nearest = [(f32::MAX, 0u32, 0.0, 0.0), (f32::MAX, 0, 0.0, 0.0)];
    for b in -1..=1 {
        for a in -1..=1 {
            let h = hash((i as i32 + a).rem_euclid(p), (j as i32 + b).rem_euclid(q), seed);
            let [s, t, ..] = lots(h);
            let (dx, dy) = (x - i - a as f32 - 0.1 - 0.8 * s, y - j - b as f32 - 0.1 - 0.8 * t);
            let (r, s) = (0.92 * dx + 0.39 * dy, 0.92 * dy - 0.39 * dx);
            let far = 0.65 * r.abs().max(s.abs()) + 0.35 * (r * r + s * s).sqrt();
            if far < nearest[0].0 {
                nearest = [(far, h, dx, dy), nearest[0]];
            } else if far < nearest[1].0 {
                nearest[1] = (far, h, dx, dy);
            }
        }
    }
    let (far, h, dx, dy) = nearest[0];
    let [_, high, a, b] = lots(hash(h as i32, 7, seed));
    (high - 0.5 + 0.9 * (a - 0.5) * dx + 0.9 * (b - 0.5) * dy, nearest[1].0 - far, h)
}

/// Cracks, one to a square of `p` to a side at the most: nearly straight, thin to nothing at both ends, and more or less all one way. 1 in the middle of one, `wide` (of the picture) across.
fn splits(u: f32, v: f32, p: i32, wide: f32, seed: u32) -> f32 {
    let (x, y) = (u * p as f32, v * p as f32);
    let (i, j) = (x.floor(), y.floor());
    let mut most = 0.0f32;
    for b in -1..=1 {
        for a in -1..=1 {
            let h = hash((i as i32 + a).rem_euclid(p), (j as i32 + b).rem_euclid(p), seed);
            let [s, t, turn, lot] = lots(h);
            if lot < 0.35 {
                continue;
            }
            let (sin, cos) = (0.5 + 1.1 * (turn - 0.5) + if h & 7 == 0 { 1.4 } else { 0.0 }).sin_cos();
            let (dx, dy) = (x - i - a as f32 - s, y - j - b as f32 - t);
            let (along, over) = ((cos * dx + sin * dy) / (0.35 + 0.6 * lot), cos * dy - sin * dx);
            if along.abs() < 1.0 {
                let bent = 0.05 * noise(u, v, 3 * p, seed + 1) + 0.02 * noise(u, v, 9 * p, seed + 2);
                let half = wide * p as f32 * (1.0 - along * along);
                most = most.max(ramp(half, 0.0, (over + bent).abs()) * (1.0 - along * along).sqrt());
            }
        }
    }
    most
}

/// Stones, one to a square of `p` to a side where `full` of the squares have one: how high the highest is (in squares; 0 is the ground, less where there is none) and its number.
/// `sharp`: with flat faces and edges, or rolled.
fn stones(u: f32, v: f32, p: i32, full: f32, sharp: bool, seed: u32) -> (f32, u32) {
    let (x, y) = (u * p as f32, v * p as f32);
    let (i, j) = (x.floor(), y.floor());
    let mut top = (-1.0f32, 0);
    for b in -1..=1 {
        for a in -1..=1 {
            let h = hash((i as i32 + a).rem_euclid(p), (j as i32 + b).rem_euclid(p), seed);
            let [s, t, lot, large] = lots(h);
            if lot > full {
                continue;
            }
            let (dx, dy) = (x - i - a as f32 - s, y - j - b as f32 - t);
            let [turn, flat, lie, lean] = lots(hash(h as i32, 1, seed));
            let half = 0.30 + 0.42 * large * large;
            if dx * dx + dy * dy > 1.7 * half * half {
                continue;
            }
            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
            let (r, s) = ((cos * dx + sin * dy) / half, (cos * dy - sin * dx) / (half * (0.6 + 0.4 * flat)));
            let high = if sharp {
                // A top that leans, and sides cut by planes.
                let mut high = 0.55 + 0.5 * (lie - 0.5) + 0.5 * (lean - 0.5) * r + 0.45 * (flat - 0.5) * s;
                for k in 0..6 {
                    let [way, cut, steep, _] = lots(hash(h as i32, 2 + k, seed));
                    let (sin, cos) = ((k as f32 + 0.8 * way) / 6.0 * std::f32::consts::TAU).sin_cos();
                    high = high.min((0.72 + 0.28 * cut - cos * r - sin * s) * (1.1 + 1.9 * steep));
                }
                high
            } else {
                let out = (r * r + s * s) * 1.02;
                if out >= 1.0 { continue } else { (1.0 - out).sqrt() * (0.55 + 0.25 * lie) + 0.12 * (lean - 0.5) }
            };
            let high = high * half * 1.3;
            if high > top.0 {
                top = (high, h);
            }
        }
    }
    top
}

/// Stripes that run along the first side, `p` of them, each pair of neighbouring patches (`q` to a side) with stripes of its own way, that join or part where they meet:
/// the cosine and the sine of where in a stripe a place is.
fn stripes(u: f32, v: f32, p: f32, q: i32, turn: f32, seed: u32) -> (f32, f32) {
    let (x, y) = (u * q as f32, v * q as f32);
    let (i, j) = (x.floor(), y.floor());
    let (mut cos, mut sin) = (0.0, 0.0);
    for b in -1..=2 {
        for a in -1..=2 {
            let [s, t, way, phase] = lots(hash((i as i32 + a).rem_euclid(q), (j as i32 + b).rem_euclid(q), seed));
            let (dx, dy) = (x - i - a as f32 - 0.5 * s, y - j - b as f32 - 0.5 * t);
            let near = (-(dx * dx + dy * dy) * 1.6).exp();
            let (along, over) = (turn * (way - 0.5)).sin_cos();
            // (Each patch's own phase is that of straight stripes through its middle, and a little off.)
            let middle = (j + b as f32 + 0.5 * t) / q as f32 * p;
            let at = std::f32::consts::TAU * (middle + 0.45 * (phase - 0.5) + (dx * along + dy * over) / q as f32 * p);
            cos += near * at.cos();
            sin += near * at.sin();
        }
    }
    let long = (cos * cos + sin * sin).sqrt().max(1e-4);
    (cos / long, sin / long)
}

/// How high a ground is at a place (any numbers: they are brought to 0 and 1 after), and its tone there (0 to 1).
fn worked_out(ground: Ground, u: f32, v: f32) -> (f32, f32) {
    // A place moved aside, for no line to be straight.
    let bent = |by: f32, p: i32, seed: u32| (u + by * noise(u, v, p, seed) + 0.4 * by * noise(u, v, 3 * p, seed + 1), v + by * noise(u, v, p, seed + 2) + 0.4 * by * noise(u, v, 3 * p, seed + 3));
    match ground {
        Massive => {
            let (a, b) = bent(0.05, 4, 10);
            let swell = rough(u, v, 3, 7, 0.55, 20);
            // Shells that came off, their edges worn, and sharp only here and there: all round, they were drawn as loops.
            let worn = ramp(0.05, 0.45, noise(u, v, 6, 31));
            let shell = |at: f32, much: f32| much * (ramp(-0.16, 0.16, at) * (1.0 - worn) + ramp(-0.05, 0.05, at) * worn);
            let shell = shell(noise(a, b, 4, 30) + 0.25 * rough(u, v, 14, 3, 0.6, 40), 0.20) + shell(noise(a, b, 7, 32) + 0.25 * rough(u, v, 22, 3, 0.6, 45) + 0.1, 0.11);
            // Pits, in patches.
            let (pit, far) = (noise(u, v, 40, 33), ramp(0.0, 0.4, noise(u, v, 5, 34)));
            let pits = far * ramp(0.30, 0.95, pit) * 0.07;
            // (Cracks run nearly straight.)
            let (a, b) = bent(0.012, 5, 39);
            let (_, edge, h) = blocks(a, b, [3, 2], 35);
            let crack = if h & 3 != 0 { 1.0 - ramp(0.0, 0.016, edge) } else { 0.0 };
            let grain = noise(u, v, 256, 36);
            (0.45 * swell + shell - pits - 0.35 * crack + 0.025 * grain, 0.5 + 0.35 * noise(u, v, 128, 37) + 0.3 * rough(u, v, 6, 4, 0.7, 38) + 0.25 * grain)
        }
        Broken => {
            let (mut high, mut tone) = (0.10 * rough(u, v, 3, 4, 0.5, 41), 0.5);
            for (k, (p, much)) in [([3, 2], 0.62), ([5, 7], 0.42), ([12, 10], 0.21), ([27, 31], 0.085)].into_iter().enumerate() {
                // (Hardly bent: joints are straight.)
                let (a, b) = bent(0.007, 4 << k, 50 + 10 * k as u32);
                let (own, edge, h) = blocks(a, b, p, 90 + k as u32);
                let crack = if (h >> 5) % 3 == 0 { 1.0 - ramp(0.0, 0.05, edge) } else { 0.0 };
                // (Whole parts of a face have few of the narrower joints.)
                let there = if k < 2 { 1.0 } else { ramp(-0.25, 0.25, noise(u, v, 3 + 2 * k as i32, 95 + k as u32)) };
                high += much * there * (own - 0.3 * crack);
                tone += there * [0.22, 0.22, 0.16, 0.1][k] * (lots(h)[2] - 0.5);
            }
            (high + 0.022 * rough(u, v, 48, 4, 0.7, 100), tone + 0.10 * rough(u, v, 60, 3, 0.8, 104))
        }
        Bedded => {
            let b = v + 0.010 * noise(u, v, 2, 110) + 0.004 * noise(u, v, 9, 111);
            // Beds of all thicknesses, some thick ones of thinner ones.
            let (mut high, mut tone) = (0.0, 0.5);
            for (k, (beds, much)) in [(5i32, 0.6), (13, 0.30)].into_iter().enumerate() {
                let seed = 120 + 10 * k as u32;
                let t = b.rem_euclid(1.0) * beds as f32;
                // (The partings, each moved up or down by its lot: one bed is thick and the next thin.)
                let parting = |i: i32| i as f32 + 0.8 * (lots(hash(i.rem_euclid(beds), 0, seed))[0] - 0.5);
                let mut bed = t.floor() as i32;
                if t < parting(bed) {
                    bed -= 1;
                } else if t >= parting(bed + 1) {
                    bed += 1;
                }
                let (low, up) = (parting(bed), parting(bed + 1));
                let edge = (t - low).min(up - t);
                let [out, joints, shift, own] = lots(hash(bed.rem_euclid(beds), 1, seed));
                // Joints straight across a bed, that stop at the next: each block as long as its lot says, and a little further out or in.
                let many = 2 + (joints * 3.0 * (k + 1) as f32) as i32;
                let w = (u + shift + 0.005 * noise(u, v, 13, seed + 2)).rem_euclid(1.0) * many as f32;
                let joint = |i: i32| i as f32 + 0.8 * (lots(hash(i.rem_euclid(many), bed.rem_euclid(beds), seed + 3))[0] - 0.5);
                let mut one = w.floor() as i32;
                if w < joint(one) {
                    one -= 1;
                } else if w >= joint(one + 1) {
                    one += 1;
                }
                let block = lots(hash(one.rem_euclid(many), bed.rem_euclid(beds), seed + 3));
                let across = (w - joint(one)).min(joint(one + 1) - w) / many as f32 * beds as f32;
                // (Few joints are open.)
                let closed = if block[3] < 0.35 { 0.35 } else { 0.9 };
                let body = ramp(0.0, 0.13, edge) * (closed + (1.0 - closed) * ramp(0.0, 0.07, across));
                high += much * (body * (0.30 + 0.70 * out) + 0.42 * (block[1] - 0.5) + 0.2 * (block[2] - 0.5) * (t - low - 0.5));
                tone += [0.30, 0.22][k] * (own - 0.5) + 0.12 * (block[2] - 0.5);
            }
            // (Thin layers, here and there.)
            let layers = noise2(u, b, [2, 64], 150) * ramp(-0.1, 0.3, noise2(u, b, [2, 9], 151));
            let (own, _, h) = blocks(u, v, [9, 21], 152);
            (high + 0.09 * layers + 0.13 * own + 0.05 * rough(u, v, 24, 5, 0.65, 160), tone + 0.16 * layers + 0.1 * (lots(h)[1] - 0.5) + 0.12 * rough(u, v, 60, 3, 0.8, 170))
        }
        Leaves => {
            // Leaves that begin and end: thin wedges, each with one sharp side, broken off here and there.
            let (mut high, mut tone) = (0.12 * rough(u, v, 3, 6, 0.55, 180), 0.5);
            for (k, (p, much)) in [(7, 0.5), (19, 0.26), (52, 0.10)].into_iter().enumerate() {
                let seed = 190 + 10 * k as u32;
                let w = u * p as f32 + 1.1 * noise2(u, v, [p / 3, 2 + k as i32], seed) + 0.35 * noise2(u, v, [p, 6], seed + 1);
                let (i, f) = (w.floor(), w - w.floor());
                let [own, start, tint, long] = lots(hash((i as i32).rem_euclid(p), 0, seed + 2));
                let many = 1 + (3.0 * long) as i32;
                let along = (v + start + 0.05 * f + 0.012 * noise(u, v, 24, seed + 3)).rem_euclid(1.0) * many as f32;
                let piece = lots(hash((i as i32).rem_euclid(p), along as i32, seed + 4));
                high += much * ((0.3 + 0.7 * own) * (1.0 - f) * ramp(0.0, 0.07, f) + 0.7 * (piece[0] - 0.5));
                tone += [0.25, 0.24, 0.18][k] * (tint - 0.5) + 0.14 * (piece[1] - 0.5);
            }
            (high + 0.045 * rough(u, v, 40, 4, 0.7, 230), tone + 0.12 * rough(u, v, 60, 3, 0.8, 231))
        }
        Karren => {
            // Runnels side by side with sharp edges between them, that join on the way down; round pits; deep cracks here and there.
            let (a, b) = bent(0.04, 3, 240);
            let (mut high, mut deepest) = (0.0, 1.0f32);
            for (k, (p, much)) in [(10, 0.6), (23, 0.3)].into_iter().enumerate() {
                let w = noise2(a, b, [p, 2 + 2 * k as i32], 250 + k as u32) + 0.4 * noise2(a, b, [2 * p, 5], 252 + k as u32);
                high += much * (1.0 - (1.6 * w).abs().min(1.0)).powi(2) * -1.0 + much;
            }
            let (_, edge, h) = blocks(a, b, [4, 3], 260);
            if h & 1 == 0 {
                deepest = ramp(0.0, 0.07, edge);
            }
            // (Few and shallow: many looked like cheese.)
            let pits = ramp(0.25, 0.9, noise(u, v, 17, 261) + 0.3 * noise(u, v, 40, 263)) * ramp(0.0, 0.4, noise(u, v, 4, 264)) * 0.25;
            (high * (0.3 + 0.7 * deepest) - 0.5 * (1.0 - deepest) - pits + 0.26 * rough(u, v, 14, 6, 0.62, 262), 0.5 + 0.35 * rough(u, v, 6, 6, 0.75, 270))
        }
        Ropes => {
            let (a, b) = bent(0.03, 4, 420);
            // Ropes, in sheaves that each bend their own way.
            let (cos, _) = stripes(a, b, 21.0, 4, 1.9, 421);
            let (thin, _) = stripes(a, b, 47.0, 7, 1.6, 422);
            let there = ramp(-0.22, 0.16, rough(u, v, 3, 3, 0.5, 423));
            let fine = ramp(-0.1, 0.3, noise(u, v, 5, 424));
            let rope = |c: f32| (0.5 + 0.5 * c).sqrt();
            // Plates of crust, and the gaps where they parted.
            let (c, d) = bent(0.02, 5, 425);
            let (own, edge, h) = blocks(c, d, [4, 3], 426);
            let crack = if h & 1 == 0 { 1.0 - ramp(0.0, 0.035, edge) } else { 0.0 };
            let holes = ramp(0.35, 0.8, noise(u, v, 110, 427)) * 0.05;
            let high = 0.50 * rough(u, v, 3, 5, 0.5, 428) + there * (0.34 * rope(cos) + 0.13 * fine * rope(thin)) + 0.30 * own - 0.55 * crack - holes + 0.02 * rough(u, v, 80, 3, 0.7, 429);
            (high, 0.5 + 0.30 * (lots(h)[1] - 0.5) + 0.35 * rough(u, v, 5, 5, 0.7, 430) + 0.12 * there * cos)
        }
        Lava => {
            // Clinker: lumps on lumps, full of holes.
            let (a, b) = bent(0.05, 6, 280);
            let mut high = 0.0;
            for k in 0..5 {
                high += 0.5f32.powi(k) * (1.0 - 2.0 * noise(a, b, 5 << k, 290 + k as u32).abs()).max(0.0);
            }
            // (Holes no wider than a finger, and in patches: large ones made cheese of a whole cliff.)
            let holes = ramp(0.3, 0.7, noise(u, v, 130, 301)) * ramp(0.0, 0.4, noise(u, v, 6, 300)) * 0.12;
            let (a, b) = bent(0.012, 6, 285);
            let (own, edge, h) = blocks(a, b, [5, 4], 302);
            (0.55 * high + 0.4 * own - 0.4 * (1.0 - ramp(0.0, 0.03, edge)) - holes + 0.10 * rough(u, v, 40, 4, 0.7, 304), 0.5 + 0.3 * (lots(h)[1] - 0.5) + 0.35 * rough(u, v, 8, 5, 0.7, 303))
        }
        Scree | Pebbles | Gravel => {
            let sharp = ground != Pebbles;
            let mut top = (-0.05 + 0.012 * rough(u, v, 32, 4, 0.7, 310), 0u32);
            let sizes: &[(i32, f32, f32)] = match ground {
                Scree => &[(5, 0.32, 0.0), (9, 0.6, -0.02), (17, 0.85, -0.03), (33, 1.0, -0.025), (66, 1.0, -0.03)],
                Pebbles => &[(8, 0.35, -0.02), (14, 0.7, -0.02), (25, 0.95, -0.02), (50, 1.0, -0.02), (100, 1.0, -0.025)],
                _ => &[(12, 0.10, -0.03), (24, 0.22, -0.018), (48, 0.4, -0.012), (100, 0.45, -0.008)],
            };
            for (k, &(p, full, sunk)) in sizes.iter().enumerate() {
                let (high, h) = stones(u, v, p, full, sharp, 320 + k as u32);
                let high = high / p as f32 + sunk;
                if high > top.0 {
                    top = (high, h | 1);
                }
            }
            // (The ground between them has a middle tone.)
            let tone = if top.1 == 0 { 0.5 } else { 0.06 + 0.88 * lots(top.1)[3] };
            let worn = if sharp { 0.004 } else { 0.0012 };
            (top.0 + worn * rough(u, v, 60, 3, 0.7, 340), tone + 0.12 * noise(u, v, 150, 345))
        }
        Soil => {
            let mut high = 0.55 * rough(u, v, 5, 7, 0.62, 350);
            let mut tone = 0.5 + 0.4 * rough(u, v, 7, 5, 0.75, 360);
            for (k, (p, full)) in [(22, 0.10), (45, 0.3), (90, 0.6)].into_iter().enumerate() {
                let (stone, h) = stones(u, v, p, full, k == 0, 370 + k as u32);
                if stone > 0.12 {
                    high += 5.0 * (stone - 0.12) / p as f32;
                    tone += 0.5 * (lots(h)[3] - 0.5);
                }
            }
            (high, tone)
        }
        Mud => {
            let (a, b) = bent(0.035, 5, 380);
            let (own, edge, h) = blocks(a, b, [7, 6], 390);
            let (_, thin, g) = blocks(a, b, [19, 17], 391);
            let plate = ramp(0.0, 0.09, edge);
            // (The rims of a plate curl up.)
            let curl = 0.35 * (1.0 - ramp(0.06, 0.4, edge)) * plate;
            let fine = if g & 1 == 0 { ramp(0.0, 0.10, thin) } else { 1.0 };
            (0.7 * plate + curl + 0.2 * own + 0.18 * fine + 0.10 * rough(u, v, 12, 5, 0.6, 392), 0.5 + 0.4 * (lots(h)[2] - 0.5) + 0.3 * rough(u, v, 9, 5, 0.7, 393))
        }
        Ripples => {
            let (cos, sin) = stripes(u, v, 22.0, 9, 0.55, 400);
            // (Steeper down the wind: the sine of a place that is itself pushed on.)
            let lean = cos + 0.32 * (cos * cos - sin * sin) * 0.5 - 0.30 * sin * cos;
            let much = 0.55 + 0.75 * noise(u, v, 4, 410).clamp(-0.6, 0.6);
            let (small, _) = stripes(u, v, 61.0, 16, 0.9, 420);
            (much * 0.5 * lean + 0.10 * small * (1.0 - much) + 0.35 * noise(u, v, 3, 430) + 0.05 * noise(u, v, 256, 431), 0.5 + 0.25 * lean * much + 0.3 * noise(u, v, 256, 432) + 0.2 * rough(u, v, 5, 4, 0.7, 433))
        }
        Snow => {
            let (cos, sin) = stripes(u, v, 7.0, 5, 1.1, 440);
            let crest = (cos - 0.4 * sin * cos) * ramp(-0.2, 0.4, noise(u, v, 4, 450));
            (0.4 * rough(u, v, 3, 4, 0.45, 451) + 0.22 * crest + 0.05 * rough(u, v, 40, 3, 0.7, 452) + 0.03 * noise(u, v, 256, 453), 0.5 + 0.3 * rough(u, v, 6, 5, 0.6, 454) + 0.25 * noise(u, v, 256, 455))
        }
        Ice => {
            let cracks = splits(u, v, 3, 0.0022, 461).max(0.6 * splits(u, v, 7, 0.0016, 462));
            let film = rough(u, v, 5, 4, 0.55, 464);
            (0.5 * noise(u, v, 4, 465) + 0.22 * noise(u, v, 11, 466) + 0.02 * noise(u, v, 60, 467) - 0.25 * cracks, 0.5 + 0.35 * film + 0.10 * noise(u, v, 90, 468) - 0.30 * cracks)
        }
        Flutes => {
            let aside = u + 0.012 * noise2(u, v, [5, 3], 480) + 0.003 * noise2(u, v, [20, 14], 481);
            // (Round columns with sharp clefts: how far a noise is from nothing. Some go up all the way and others end, and between them faces are smooth where a slab came off.)
            let columns = |p: [i32; 2], seed: u32| noise2(aside, v, p, seed).abs().sqrt();
            let slab = ramp(-0.25, 0.30, noise2(u, v, [4, 3], 488));
            let large = 0.55 + (columns([6, 1], 482) - 0.55) * (0.45 + 0.55 * slab);
            let small = 0.55 + (columns([19, 3], 483) - 0.55) * slab;
            let steps = ramp(-0.05, 0.05, noise2(u, v + 0.04 * noise(u, v, 6, 489), [5, 4], 490));
            let layers = noise2(u, v + 0.02 * noise(u, v, 4, 484), [2, 38], 485);
            let streaks = noise2(aside, v, [60, 4], 486);
            let cleft = ramp(0.30, 0.05, large) + 0.4 * ramp(0.25, 0.05, small);
            (0.75 * large + 0.20 * small + 0.10 * steps + 0.02 * layers + 0.10 * rough(u, v, 9, 4, 0.5, 487), 0.55 + 0.16 * streaks + 0.12 * layers - 0.25 * cleft)
        }
        Turf | Tussock | Heath | Litter => unreachable!("these are laid, not worked out"),
    }
}

/// What lies or grows on a picture, put there piece by piece: how high, and its tone.
struct Laid {
    high: Vec<f32>,
    tone: Vec<f32>,
}

impl Laid {
    fn new(seed: u32, deep: f32) -> Laid {
        let place = |c: usize| ((c % SIZE) as f32 / N, (c / SIZE) as f32 / N);
        let high = (0..SIZE * SIZE).map(|c| deep * (rough(place(c).0, place(c).1, 24, 4, 0.7, seed) - 0.8)).collect();
        Laid { high, tone: vec![0.0; SIZE * SIZE] }
    }

    /// A blade, a needle or a leaf from a foot (texels), `long` and `wide`, that way (a unit vector), bent aside by `bend` of its length: its height from its foot to its tip, and its tone.
    fn blade(&mut self, [x, y]: [f32; 2], [dx, dy]: [f32; 2], long: f32, wide: f32, bend: f32, high: [f32; 2], tone: f32) {
        let steps = long.ceil() as i32;
        let half = 0.5 * wide;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            // (Widest a third of the way, and pointed.)
            let half = half * (0.55 + 1.35 * t).min(1.0) * (1.0 - t * t * t).max(0.05).sqrt();
            let aside = bend * long * t * t;
            let (px, py) = (x + dx * long * t - dy * aside, y + dy * long * t + dx * aside);
            let out = half.ceil() as i32;
            for w in -out..=out {
                let off = w as f32;
                if off.abs() > half + 0.5 {
                    continue;
                }
                let c = ((px - dy * off).round() as i32).rem_euclid(SIZE as i32) as usize + SIZE * ((py + dx * off).round() as i32).rem_euclid(SIZE as i32) as usize;
                // (A fold along its middle.)
                let up = high[0] + (high[1] - high[0]) * t * (1.6 - 0.6 * t) - 0.10 * (off / half.max(0.5)).abs() * (high[1] - high[0]).abs().max(0.12);
                if up > self.high[c] {
                    (self.high[c], self.tone[c]) = (up, tone);
                }
            }
        }
    }
}

fn laid(ground: Ground) -> Laid {
    let tau = std::f32::consts::TAU;
    match ground {
        Turf => {
            let mut out = Laid::new(500, 0.1);
            for k in 0..46_000 {
                let ([x, y, way, long], [high, tone, bend, wide]) = (lots(hash(k, 0, 501)), lots(hash(k, 1, 501)));
                // (They lie much the same way as those round them.)
                let turn = 1.6 * noise(x, y, 7, 502) + 0.30 * (way - 0.5);
                let lush = 0.5 + 0.8 * noise(x, y, 9, 503);
                let (sin, cos) = (turn * tau).sin_cos();
                out.blade([x * N, y * N], [cos, sin], 26.0 + 50.0 * long * lush.clamp(0.4, 1.2), 2.2 + 2.2 * wide, 0.5 * (bend - 0.5), [0.0, 0.25 + 0.45 * high + 0.4 * lush], 0.12 + 0.76 * tone);
            }
            out
        }
        Tussock => {
            let mut out = Laid::new(510, 0.12);
            for tuft in 0..420 {
                let [x, y, large, tone] = lots(hash(tuft, 0, 511));
                // (In patches, with bare ground between.)
                if noise(x, y, 4, 512) < -0.16 {
                    continue;
                }
                let size = 0.35 + 0.65 * large;
                for k in 0..(150.0 * size) as i32 {
                    let ([a, r, long, own], [way, bend, high, _]) = (lots(hash(k, tuft, 513)), lots(hash(k, tuft, 514)));
                    let (sin, cos) = (a * tau).sin_cos();
                    let from = 13.0 * size * r.sqrt();
                    let (s, c) = ((a + 0.12 * (way - 0.5)) * tau).sin_cos();
                    out.blade([x * N + cos * from, y * N + sin * from], [c, s], size * (18.0 + 52.0 * long), 2.0, 0.5 * (bend - 0.5), [0.5 * size + 0.35 * size * high, 0.25 * size * high], 0.15 + 0.35 * tone + 0.4 * own);
                }
            }
            out
        }
        Heath => {
            let mut out = Laid::new(520, 0.1);
            for k in 0..60_000 {
                let ([x, y, way, long], [high, tone, bend, _]) = (lots(hash(k, 0, 521)), lots(hash(k, 1, 521)));
                // Cushions of small leaves, high in their middle.
                let (_, edge, h) = blocks(x + 0.02 * noise(x, y, 9, 523), y, [8, 7], 522);
                let cushion = ramp(0.0, 0.55, edge) * (0.4 + 0.6 * lots(h)[1]);
                let (sin, cos) = (way * tau).sin_cos();
                out.blade([x * N, y * N], [cos, sin], 5.0 + 6.0 * long, 4.0 + 3.0 * tone, 0.3 * (bend - 0.5), [0.75 * cushion + 0.08 * high, 0.75 * cushion + 0.22 * high], (0.25 + 0.35 * lots(h)[2] + 0.4 * (tone - 0.5) + 0.2).clamp(0.02, 0.98));
            }
            out
        }
        Litter => {
            let mut out = Laid::new(530, 0.15);
            for k in 0..15_000 {
                let ([x, y, way, long], [high, tone, bend, sort]) = (lots(hash(k, 0, 531)), lots(hash(k, 1, 531)));
                let (sin, cos) = (way * tau).sin_cos();
                let heap = 0.3 * noise(x, y, 5, 532);
                let at = [x * N, y * N];
                let lie = heap + 0.35 * high;
                match () {
                    // Twigs, leaves and needles.
                    _ if sort < 0.012 => out.blade(at, [cos, sin], 70.0 + 120.0 * long, 5.0, 0.2 * (bend - 0.5), [lie + 0.35, lie + 0.42], 0.04 + 0.2 * tone),
                    _ if sort < 0.3 => out.blade(at, [cos, sin], 20.0 + 16.0 * long, 13.0, 0.5 * (bend - 0.5), [lie, lie + 0.25 * bend], 0.2 + 0.78 * tone),
                    _ => out.blade(at, [cos, sin], 24.0 + 20.0 * long, 1.9, 0.25 * (bend - 0.5), [lie + 0.05, lie + 0.1], 0.3 + 0.5 * tone),
                }
            }
            out
        }
        _ => unreachable!("this one is worked out"),
    }
}

/// Take out of a picture what is wider than an eighth of it, but for a share.
fn even_out(values: &mut [f32], kept: f32) {
    const ACROSS: usize = 16;
    const WIDE: usize = SIZE / ACROSS;
    let mut sums = [0.0f32; ACROSS * ACROSS];
    for (c, v) in values.iter().enumerate() {
        sums[c % SIZE / WIDE + ACROSS * (c / SIZE / WIDE)] += v / (WIDE * WIDE) as f32;
    }
    let all = sums.iter().sum::<f32>() / sums.len() as f32;
    let split = |k: usize| {
        let v = (k as f32 + 0.5) / WIDE as f32 + ACROSS as f32 - 0.5;
        (v as usize, v.fract())
    };
    for (c, v) in values.iter_mut().enumerate() {
        let ((i, f), (j, g)) = (split(c % SIZE), split(c / SIZE));
        let at = |i: usize, j: usize| sums[i % ACROSS + ACROSS * (j % ACROSS)];
        let wide = (1.0 - g) * ((1.0 - f) * at(i, j) + f * at(i + 1, j)) + g * ((1.0 - f) * at(i, j + 1) + f * at(i + 1, j + 1));
        *v -= (1.0 - kept) * (wide - all);
    }
}

/// A ground as RGBA bytes: how it leans along the first and the second side (0.5: level), how high it is, its tone.
fn finest(ground: Ground) -> Vec<u8> {
    let (mut high, mut tone) = if matches!(ground, Turf | Tussock | Heath | Litter) {
        let Laid { high, tone } = laid(ground);
        // (What nothing lies on has the middle tone.)
        (high, tone.into_iter().map(|t| if t == 0.0 { 0.5 } else { t }).collect())
    } else {
        let mut both = vec![(0.0f32, 0.0f32); SIZE * SIZE];
        let rows = SIZE / 4;
        std::thread::scope(|threads| {
            for (k, part) in both.chunks_mut(rows * SIZE).enumerate() {
                threads.spawn(move || {
                    for (i, out) in part.iter_mut().enumerate() {
                        *out = worked_out(ground, (i % SIZE) as f32 / N, (k * rows + i / SIZE) as f32 / N);
                    }
                });
            }
        });
        both.into_iter().unzip::<_, _, Vec<f32>, Vec<f32>>()
    };
    // From its lowest to its highest, less the few at both ends.
    let mut some: Vec<f32> = high.iter().step_by(37).copied().collect();
    some.sort_by(f32::total_cmp);
    let (low, up) = (some[some.len() / 200], some[some.len() - 1 - some.len() / 200]);
    high.iter_mut().for_each(|h| *h = (*h - low) / (up - low));
    // Nothing in it wider than a small part of it: such stains came back with every repeat, and the land looked woven from the air.
    let kept = if matches!(ground, Massive | Broken | Bedded | Leaves | Lava) { 0.6 } else { 0.1 };
    even_out(&mut high, kept);
    even_out(&mut tone, kept);
    // (A tone of 0.5 on the whole: the colour a ground is given is its mean.)
    let mean = tone.iter().sum::<f32>() / tone.len() as f32;
    tone.iter_mut().for_each(|t| *t += 0.5 - mean);
    // (A step from one texel to the next was a stair where a picture is read large: each takes some of those beside it.)
    let sharp = high.clone();
    const BY: [f32; 3] = [0.27, 0.46, 0.27];
    let soft = |c: usize| {
        let (x, y) = (c % SIZE + SIZE, c / SIZE + SIZE);
        let row = |y: usize| (0..3).map(|k| BY[k] * sharp[(x + k - 1) % SIZE + SIZE * (y % SIZE)]).sum::<f32>();
        BY[0] * row(y - 1) + BY[1] * row(y) + BY[2] * row(y + 1)
    };
    high.iter_mut().enumerate().for_each(|(c, h)| *h = soft(c));
    let steep = ground.deep() * N * 0.5;
    let at = |x: usize, y: usize| high[x % SIZE + SIZE * (y % SIZE)];
    let level: Vec<[f32; 4]> = (0..SIZE * SIZE)
        .map(|c| {
            let (x, y) = (c % SIZE, c / SIZE);
            let lean = |by: f32| (by * steep).clamp(-STEEPEST, STEEPEST) / STEEPEST * 0.5 + 0.5;
            [lean(at(x + 1, y) - at(x + SIZE - 1, y)), lean(at(x, y + 1) - at(x, y + SIZE - 1)), high[c].clamp(0.0, 1.0), tone[c].clamp(0.0, 1.0)]
        })
        .collect();
    level.iter().flat_map(|texel| texel.map(|v| (v * 255.0 + 0.5) as u8)).collect()
}

/// The coarser versions of a picture, each the means of the one before (in 16 bits, or rounding would add up).
fn coarser(finest: Vec<u8>) -> Vec<Vec<u8>> {
    let mut level: Vec<u16> = finest.iter().map(|&v| v as u16 * 256).collect();
    let mut out = vec![finest];
    let mut n = SIZE;
    while n > 1 {
        let half = n / 2;
        level = (0..half * half)
            .flat_map(|c| {
                let first = 2 * (c % half) + 2 * n * (c / half);
                let level = &level;
                (0..4).map(move |k| ([0, 1, n, n + 1].map(|by| level[4 * (first + by) + k] as u32).iter().sum::<u32>() / 4) as u16)
            })
            .collect();
        out.push(level.iter().map(|&v| ((v as u32 + 128) / 256).min(255) as u8).collect());
        n = half;
    }
    out
}

/// A ground and its coarser versions. Made once: that takes a second or two of all the processor, and it is kept beside the compiled shaders
/// (4 MB each), under a name that changes with this file.
pub fn kept(ground: Ground) -> Vec<Vec<u8>> {
    let made_by = include_bytes!("grounds.rs").iter().fold(0xCBF2_9CE4_8422_2325u64, |all, &byte| (all ^ byte as u64).wrapping_mul(0x100_0000_01B3));
    let folder = crate::gpu::compiled::folder().filter(|_| !cfg!(test));
    let name = format!("ground-{ground:?}-");
    let file = folder.as_ref().map(|folder| folder.join(format!("{name}{made_by:016x}")));
    if let Some(had) = file.as_ref().and_then(|file| std::fs::read(file).ok()).filter(|had| had.len() == 4 * SIZE * SIZE) {
        return coarser(had);
    }
    let finest = finest(ground);
    if let (Some(folder), Some(file)) = (folder, file) {
        let _ = std::fs::create_dir_all(&folder);
        // (Those of other versions of the game.)
        for old in std::fs::read_dir(&folder).into_iter().flatten().flatten().filter(|old| old.file_name().to_string_lossy().starts_with(&name)) {
            let _ = std::fs::remove_file(old.path());
        }
        let part = folder.join(format!("part-{ground:?}-{}", std::process::id()));
        if std::fs::write(&part, &finest).and_then(|_| std::fs::rename(&part, &file)).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
    coarser(finest)
}
