//! The stones of a generated world: boulders and rubble that lie on its
//! ground, most of them at the foot of the steep faces they fell from, some on
//! level rock and a few alone in the grass. None on what is steep.
//!
//! A stone is what some planes leave of a block, as rock breaks: flat faces,
//! edges sharp or worn by the kind of rock. (Balls pressed flat did not look
//! like stone.) Which stones there are depends on the place alone, as in
//! detail.rs, and with nothing of the system's own there either.

use crate::world::atlas::{Atlas, Spot};
use crate::world::terrain::{Boulder, ROCK, Shape};
use glam::Vec3;

/// The squares that hold one stone at the most, by the size of stones (cm).
const SQUARES: [i32; 4] = [4096, 1024, 256, 64];
/// Half a stone's length, the least and the most, for its square: the largest are blocks of 5 to 25 m, few of them over 15.
const HALF: [[f32; 2]; 4] = [[0.06, 0.30], [0.10, 0.44], [0.10, 0.44], [0.10, 0.44]];
/// How thick stones lie where most have fallen, by their size: which share of the squares.
const MOST: [f32; 4] = [0.6, 0.8, 0.8, 0.8];
/// How far its corners may come out past half its size, for that.
const OUT: f32 = 1.35;
/// Cells of a ring in half the least width of a stone it shows.
const CELLS: f32 = 1.1;

/// How the stones of a rock are: how many, how round their edges (of their size), and how high for their width.
fn sort(rock: i32) -> [f32; 3] {
    match rock {
        // Granite and gneiss: large and worn round.
        0 | 8 => [1.0, 0.34, 0.85],
        // Lavas.
        1 | 2 | 24 => [0.9, 0.08, 0.8],
        // Limestone, dolomite and marble.
        3 | 4 | 25 => [0.8, 0.12, 0.7],
        // Sandstones, conglomerate and quartzite.
        5 | 18 | 19 | 21 => [0.8, 0.16, 0.6],
        // Schist and slate: slabs.
        6 | 7 => [0.9, 0.05, 0.36],
        // What ice left: of all kinds, rolled.
        12 => [1.0, 0.3, 0.8],
        13 => [1.0, 0.08, 0.7],
        22 => [0.3, 0.25, 0.7],
        // Soft rock makes none that last, but some lie there from elsewhere.
        9 | 14 | 15 | 16 | 17 | 23 => [0.2, 0.2, 0.6],
        _ => [0.0, 0.2, 0.6],
    }
}

/// Planes that cut a stone out: which way each faces, and how far it is from the middle (cm).
pub const FACES: usize = 14;

#[derive(Clone, Copy)]
pub struct Stone {
    faces: [(Vec3, f32); FACES],
    /// How far its edges are worn off (cm).
    round: f32,
    /// Half the box it is in: a corner that would come out of it is worn off.
    within: Vec3,
}

impl Stone {
    /// About how far `p`, from its middle, is from its surface (cm), negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        self.told(p).0
    }

    /// The same, and how far from `p` all is sure to be out of the stone, or as deep in it as that is less than `p` (cm).
    pub fn told(&self, p: Vec3) -> (f32, f32) {
        let (mut most, mut out) = (f32::MIN, 0.0);
        for (way, far) in &self.faces {
            let d = way.dot(p) - far + self.round;
            most = most.max(d);
            out += d.max(0.0) * d.max(0.0);
        }
        let cut = (if most > 0.0 { out.sqrt() } else { most }) - self.round;
        let past = ((p / self.within).length() - 1.0) * self.within.min_element();
        let d = cut.max(past);
        // (Outside of several faces `cut` grows faster than one moves: not told by it.)
        (d, if d > 0.0 { (most - self.round).max(past) } else { (-most).min(-d) })
    }

    /// `half`: half its size each way, as it would be uncut, turned by `turn` (a unit vector) about the upright.
    fn new(luck: &mut impl FnMut() -> f32, half: Vec3, turn: [f32; 2], round: f32) -> Stone {
        // (The six sides and the eight corners of a block, each leaning its own way.)
        let faces = std::array::from_fn(|k| {
            let way = match k {
                0..6 => Vec3::from_array(std::array::from_fn(|axis| if k / 2 == axis { 1.0 - 2.0 * (k % 2) as f32 } else { 0.0 })),
                _ => Vec3::from_array(std::array::from_fn(|axis| if (k - 6) >> axis & 1 == 1 { 0.577 } else { -0.577 })),
            };
            let way = way + Vec3::new(luck() - 0.5, luck() - 0.5, luck() - 0.5) * 0.75;
            let way = way / way.length();
            // (As far as an ellipsoid of that size goes that way, and less: some cut deep.)
            let far = (half * way).length() * (0.66 + 0.34 * luck());
            (Vec3::new(way.x * turn[0] - way.z * turn[1], way.y, way.x * turn[1] + way.z * turn[0]), far)
        });
        Stone { faces, round, within: Vec3::new(half.x, half.y, half.x) * OUT }
    }
}

/// Numbers from 0 to 1 that depend on a square and a size alone.
fn lots(seed: u64, size: usize, i: i32, j: i32) -> impl FnMut() -> f32 {
    let mut v = seed ^ 0x570_4E5 ^ (size as u64) << 58 ^ (i as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(29);
    move || {
        v = v.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut w = v;
        w = (w ^ (w >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        w = (w ^ (w >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((w ^ (w >> 31)) >> 40) as f32 / (1u32 << 24) as f32
    }
}

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Which share of the squares have a stone, against `MOST`, on such ground.
fn share(spot: &Spot, many: f32, size: usize) -> f32 {
    // (None under water or ice. A stone rolls on where it is steeper than some 30 degrees, a large block than some 20.)
    let steepest = [0.38, 0.48, 0.6, 0.65][size];
    let lies = 1.0 - ramp(steepest - 0.2, steepest, spot.slope);
    if spot.covered || lies <= 0.0 {
        return 0.0;
    }
    // Most lie where they came to rest, at the foot of a steep face: heaps of them, the large ones too.
    let fallen = spot.foot * (0.55 + 0.45 * ramp(-0.25, 0.2, spot.patch));
    // Some broke off where they are, on rock that is nearly level.
    let broken = ramp(0.2, 0.7, spot.bare) * ramp(-0.1, 0.3, spot.patch) * [0.18, 0.12, 0.22, 0.4][size];
    // And a few are alone in the grass.
    let alone = [0.02, 0.06, 0.08, 0.09][size] * ramp(0.05, 0.35, spot.patch);
    // Where a river runs over rocks, those it could not carry off lie in it and beside it.
    let left = ramp(0.1, 0.8, spot.rapid) * [0.55, 0.85, 0.75, 0.55][size];
    many * lies * fallen.max(broken * spot.stony.min(1.0)).max(alone * spot.stony).max(left)
}

/// The stones that can reach into the box from (x0, z0) to (x1, z1) and that cells `cell` cm wide can show, their places from (x0, z0).
pub fn lying(atlas: &Atlas, (x0, z0): (i32, i32), (x1, z1): (i32, i32), cell: f32) -> Vec<Boulder> {
    let seed = atlas.about.seed as u64;
    let mut found = Vec::new();
    for (size, square) in SQUARES.into_iter().enumerate() {
        // (Even the largest of them are too small for the ring.)
        if HALF[size][1] * (square as f32) < CELLS * cell {
            continue;
        }
        for j in (z0 - square).div_euclid(square)..=(z1 + square).div_euclid(square) {
            for i in (x0 - square).div_euclid(square)..=(x1 + square).div_euclid(square) {
                let mut luck = lots(seed, size, i, j);
                let (lot, large, x, z) = (luck(), luck(), luck(), luck());
                // (Most are small.)
                let half = square as f32 * (HALF[size][0] + (HALF[size][1] - HALF[size][0]) * large * large * large);
                let (x, z) = (i * square + (x * square as f32) as i32, j * square + (z * square as f32) as i32);
                let near = (half * OUT) as i32 + 1;
                if lot < MOST[size] && half >= CELLS * cell && x + near >= x0 && x - near <= x1 && z + near >= z0 && z - near <= z1 {
                    found.push((size, lot, half, (x, z), luck));
                }
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    let spots = atlas.spots(&found.iter().map(|&(_, _, half, (x, z), _)| (x, z, (half * 0.7) as i32)).collect::<Vec<_>>(), |n, spot| {
        let (size, lot, ..) = found[n];
        lot < MOST[size] * share(spot, sort(spot.rock)[0], size)
    });
    found.into_iter().zip(spots).filter_map(|((size, lot, half, (x, z), mut luck), spot)| {
        let spot = spot?;
        let [many, round, flat] = sort(spot.rock);
        if lot >= MOST[size] * share(&spot, many, size) {
            return None;
        }
        let halves = Vec3::new(half, half * flat * (0.7 + 0.5 * luck()), half * (0.55 + 0.4 * luck()));
        if halves.min_element() < 0.7 * CELLS * cell {
            return None;
        }
        // (A unit vector without a sine: within the circle first.)
        let turn = [luck() - 0.5, luck() - 0.5 + 1e-3];
        let long = (turn[0] * turn[0] + turn[1] * turn[1]).sqrt();
        let stone = Stone::new(&mut luck, halves, turn.map(|t| t / long), round * halves.min_element());
        // On the lowest ground under it, and sunk by a tenth to a half of its height: none hangs in the air on its lower side.
        let centre = Vec3::new((x - x0) as f32, spot.height + halves.y * (0.8 - 0.8 * luck()), (z - z0) as f32);
        Some(Boulder { centre, radii: stone.within, shape: Shape::Stone(stone), material: ROCK })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Vec<Stone> {
        (0..200).map(|k| {
            let mut luck = lots(7, 0, k, 3);
            let half = Vec3::new(100.0, 60.0, 80.0);
            Stone::new(&mut luck, half, [0.6, 0.8], 12.0)
        }).collect()
    }

    /// What is written of a stone is what is in its box: one that came out of it would be cut off flat.
    #[test]
    fn a_stone_stays_in_its_box() {
        for stone in some() {
            assert!(stone.distance(Vec3::ZERO) < 0.0);
            for a in -6..=6 {
                for b in -6..=6 {
                    let [a, b] = [a, b].map(|v| v as f32 / 6.0);
                    for side in [Vec3::new(1.0, a, b), Vec3::new(a, 1.0, b), Vec3::new(a, b, 1.0)] {
                        assert!(stone.distance(side * stone.within * 1.001) > 0.0 && stone.distance(-side * stone.within * 1.001) > 0.0);
                    }
                }
            }
        }
    }

    /// The points of a row that are not worked out are what they would have been.
    #[test]
    fn what_a_stone_is_sure_of_is_so() {
        let mut luck = lots(9, 1, 5, 8);
        for stone in some() {
            for _ in 0..400 {
                let mut any = |far: f32| Vec3::new(luck() - 0.5, luck() - 0.5, luck() - 0.5) * far;
                let (p, way) = (any(300.0), any(2.0));
                let (d, sure) = stone.told(p);
                let (there, by) = (stone.distance(p + way.normalize() * sure.max(0.0) * 0.8), sure.max(0.0) * 0.8);
                assert!(sure <= 0.0 || if d > 0.0 { there >= sure - by - 1e-2 } else { there <= d + by + 1e-2 }, "{d} {sure} {there}");
            }
        }
    }

    /// None on a steep face, bare as it is, and most at the foot of one.
    #[test]
    fn stones_come_to_rest_at_the_foot_of_a_face() {
        let spot = |slope, bare, foot| Spot { height: 0.0, slope, bare, foot, rock: 0, patch: 0.1, stony: 1.0, covered: false, rapid: 0.0 };
        for size in 0..4 {
            assert_eq!(share(&spot(0.8, 1.0, 1.0), 1.0, size), 0.0);
            assert!(share(&spot(0.2, 0.0, 1.0), 1.0, size) > 2.0 * share(&spot(0.2, 1.0, 0.0), 1.0, size));
        }
    }
}
