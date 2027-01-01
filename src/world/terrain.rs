//! The land: how high it stands, what lies on it, and what it is made of.
//!
//! The heights are made as Karst's are (`natural_height` in its
//! terrain.rs), noise for noise, but with noises of other widths
//! (`height`): the land is not Karst's, place for place. All lengths are
//! in centimetres.

use crate::world::atlas;
use glam::Vec3;

pub const SEED: u32 = 0x5EED_1234;

/// The height the lakes stand at: land lower than this is lake bed.
pub const WATER: f32 = 5600.0;
/// Snow lies above this height.
pub const SNOW_LINE: f32 = 27000.0;

// Materials (the numbers are Karst's).
pub const GRASS: u8 = 1;
pub const ROCK: u8 = 3;
pub const SAND: u8 = 5;
pub const SNOW: u8 = 6;
/// The land's own ground, in the octrees and in the meshes: one
/// material for its grass, rock, sand and snow. Which of them a pixel
/// of it shows is worked out for the pixel, from where it is
/// (`ground_kind` in materials.wgsl, and ground.rs): the four above are
/// what is built, and what a hole lays bare. (Not one of Karst's.)
pub const LAND: u8 = 40;
/// The same, as the far land's meshes tell it, which give a place and
/// nothing else (`Mesh::place_only`): the light pass asks the octree
/// which way the ground faces there. Never in an octree.
pub const FAR_LAND: u8 = 41;
/// The surface of the sea and the lakes of a generated world (atlas.rs), which is solid. (Not one of Karst's.)
pub const WATER_TOP: u8 = 42;
pub const BARK: u8 = 13;
/// A birch's white bark, and a pine's plates.
pub const BIRCH: u8 = 24;
pub const PINE_BARK: u8 = 30;
/// A ginkgo's: grey-brown, in deep straight furrows. (Not one of Karst's.)
pub const GINKGO_BARK: u8 = 31;
pub const LEAVES: u8 = 14;
/// A birch's leaves and a ginkgo's: as `LEAVES`, of another shape and colour.
pub const BIRCH_LEAVES: u8 = 26;
pub const GINKGO_LEAVES: u8 = 27;
/// A Japanese maple's: small, in pointed lobes like a hand.
pub const MAPLE_LEAVES: u8 = 33;
/// A cherry's: oval and pointed; in spring, its flowers.
pub const CHERRY_LEAVES: u8 = 34;
/// A fern's fronds.
pub const FERN_LEAVES: u8 = 37;
/// A cherry's bark: dark red-brown and smooth, with pale lines across it.
pub const CHERRY_BARK: u8 = 35;
/// A conifer's foliage: kept all year.
pub const NEEDLES: u8 = 15;
/// A juniper's: as `NEEDLES`, blue-grey.
pub const JUNIPER: u8 = 36;

/// What grows: a tree's bark and its foliage, of each kind.
pub const GROWS: [u8; 13] = [BARK, BIRCH, PINE_BARK, GINKGO_BARK, CHERRY_BARK, LEAVES, BIRCH_LEAVES, GINKGO_LEAVES, MAPLE_LEAVES, CHERRY_LEAVES, FERN_LEAVES, NEEDLES, JUNIPER];

/// How many frames a piece of a cut tree that lies can be told by (`framed`).
pub const FRAMES: u8 = 14;

/// `material`, of a piece of a cut tree that lies, whose frame is
/// `frame` (from 1; 0: none, as it is). The look of bark and leaves is
/// laid from the place in the world, and that of a piece from where the
/// place was as the tree grew: laid from the world, it slid over a trunk
/// that fell, and changed as it came to rest. A cell and a vertex have
/// room for no more than their material, whose byte says both: from 64
/// on, but for 128, which a vertex's signed byte does not tell from 129.
pub fn framed(material: u8, frame: u8) -> u8 {
    match GROWS.iter().position(|&m| m == material) {
        Some(i) if frame > 0 => {
            let n = (frame as usize - 1) * GROWS.len() + i;
            (if n < 64 { 64 + n } else { 65 + n }) as u8
        }
        _ => material,
    }
}

/// The material alone, of one that may be `framed`.
pub fn unframed(material: u8) -> u8 {
    match material {
        0..64 => material,
        _ => GROWS[(material as usize - if material < 128 { 64 } else { 65 }) % GROWS.len()],
    }
}

/// Is it a tree's foliage?
pub fn foliage(material: u8) -> bool {
    matches!(unframed(material), LEAVES | BIRCH_LEAVES | GINKGO_LEAVES | MAPLE_LEAVES | CHERRY_LEAVES | FERN_LEAVES | NEEDLES | JUNIPER)
}

pub fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One of the eight gradients of the 2D noise, by the hash, times (x, y).
fn grad2(h: u32, x: f32, y: f32) -> f32 {
    const AXIS: f32 = 1.4142;
    match h & 7 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => AXIS * x,
        5 => -AXIS * x,
        6 => AXIS * y,
        _ => -AXIS * y,
    }
}

/// 2D gradient noise with a whole period (cm). Roughly in [-1, 1].
pub fn noise(x: i32, z: i32, period: i32, seed: u32) -> f32 {
    let (xi, zi) = (x.div_euclid(period), z.div_euclid(period));
    let inv = 1.0 / period as f32;
    // (What is left over, without dividing again.)
    let (fx, fz) = ((x - xi * period) as f32 * inv, (z - zi * period) as f32 * inv);
    let (u, v) = (fade(fx), fade(fz));
    let g = |dx: i32, dz: i32| grad2(hash3(xi + dx, zi + dz, 0, seed), fx - dx as f32, fz - dz as f32);
    lerp(lerp(g(0, 0), g(1, 0), u), lerp(g(0, 1), g(1, 1), u), v) * 0.7
}

/// Rolling noise: `n` noises added up, each half as wide and half as strong as the one before.
fn fbm(x: i32, z: i32, period: i32, n: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 1.0, 0.0, period);
    for i in 0..n {
        sum += noise(x, z, p, seed.wrapping_add(i * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        p /= 2;
    }
    sum / norm
}

/// Noise in ridges, for the mountains and the outcrops: `n` noises, each
/// highest along the lines where it changes sign, half as wide as the
/// one before and `RIDGE_GAIN` as strong.
///
/// A ridge's top is round (`RIDGE_ROUND`), and the finer noises count
/// for little. With a crease along each ridge ((1 - |v|) squared) and
/// each noise half as strong as the one before, a ring's cells did not
/// have the ground where the next ring's had it, and flying over the
/// mountains the land changed shape where a ring handed over. Counted
/// on three mountains from 200 m up at 1280 x 720, with no plants: the
/// pixels more than 24 levels off between two pictures whose rings hand
/// over 10 % apart. Creased, 3982, 6317 and 7221 (two pictures of one
/// setting: 753 to 1600). The creases rounded over 0.1 and nothing
/// else, 1653, 3277 and 4445 (290 to 340). These, 599, 1033 and 1817
/// (157 to 198): with rock or grass told from one grid of 5.12 m by
/// every ring, and the boulders the land then had.
fn ridged(x: i32, z: i32, period: i32, n: u32, seed: u32) -> f32 {
    const RIDGE_ROUND: f32 = 0.3;
    const RIDGE_GAIN: f32 = 0.25;
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 1.0, 0.0, period);
    for i in 0..n {
        let v = noise(x, z, p, seed.wrapping_add(i * 977));
        // (|v|, with its corner at nothing rounded.)
        let a = (v * v + RIDGE_ROUND * RIDGE_ROUND).sqrt() - RIDGE_ROUND;
        sum += (1.0 - a) * (1.0 - a) * amp;
        norm += amp;
        amp *= RIDGE_GAIN;
        p /= 2;
    }
    sum / norm
}

/// The height of the ground at (x, z).
///
/// Every noise here is a power of two wide (cm), as the rings' cells
/// are, and one that is shifted is shifted by whole widths. A noise is
/// nothing at the corners of its own grid, so a ring whose cells are as
/// wide as a noise, or wider, reads nothing of it; with Karst's widths
/// (256 m for the mountains' ridges, where there is 327.68 m, and so on)
/// it read the noise wherever its points fell. On the formula alone, in
/// the mountains, 1 cell in 100 of 5.12 m has the ground at its middle
/// 0.38 of a cell from where its corners have it, for 0.63 with Karst's
/// widths, and the worst is 1.19 for 1.89 (of 1.28 m: 0.26 for 0.39,
/// and 0.80 for 1.86). In the picture it has not shown: see the commit.
pub fn height(x: i32, z: i32) -> f32 {
    if VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
        // (No land: far under the viewer's floor, which is a slab. land.rs leaves it out.)
        return FLOOR - 1.0e5;
    }
    if let Some(atlas) = atlas::there() {
        return atlas.height(x, z);
    }
    // Rocky outcrops: sharp ridges a few metres high, in patches, stepped
    // into ledges about 1.3 m high, like layered rock.
    let patch = smoothstep(0.05, 0.40, fbm(x.wrapping_add(16_384), z.wrapping_sub(16_384), 16384, 2, SEED ^ 0x0C));
    // (No noise worked out where it then counts for nothing: nor the mountains' below.)
    let step = if patch > 0.0 { (ridged(x, z, 4096, 3, SEED ^ 0x0D) - 0.45).max(0.0) * 900.0 * patch / 130.0 } else { 0.0 };
    let outcrop = (step.floor() + smoothstep(0.30, 0.70, step - step.floor())) * 130.0;
    let bumps = noise(x, z, 1024, SEED ^ 0x801) * 60.0 + noise(x, z, 512, SEED ^ 0x802) * 24.0;
    wide_height(x, z) + outcrop + bumps
}

/// The height without its outcrops and its bumps of 5 and 10 m: the
/// lie of the land, which says where it is rock (ground.rs).
pub fn wide_height(x: i32, z: i32) -> f32 {
    let hills = 7000.0 + fbm(x, z, 32768, 5, SEED) * 7500.0 + fbm(x, z, 8192, 3, SEED ^ 77) * 650.0;
    let mountains = smoothstep(-0.12, 0.28, fbm(x.wrapping_add(131_072), z.wrapping_sub(65_536), 65536, 3, SEED ^ 0xAB));
    // Above 125 m the land climbs faster and faster: the hills round the
    // lakes stay hills, and the ranges behind them are mountains.
    let low = if mountains > 0.0 { hills + mountains * ridged(x, z, 32768, 5, SEED ^ 0x77) * 13000.0 } else { hills };
    let high = (low - 12500.0).max(0.0);
    (low + high * high / 9000.0).clamp(400.0, 42000.0)
}

/// The forest's numbers (`forest`): its two noises, each how wide (cm)
/// and from which seed; how much the second counts; and between which
/// sums of them the forest goes from none to thick. And the treeline's
/// (`treeline`): its height (cm) and how far it wanders, and its noise.
/// The shaders have them too, for the woods seen from too far for
/// trees (`far_wood` in materials.wgsl).
pub const FOREST_NOISES: [(i32, u32); 2] = [(9000, SEED ^ 0xF0), (2200, SEED ^ 0xF1)];
pub const FOREST_FINE: f32 = 0.4;
pub const FOREST_EDGES: (f32, f32) = (-0.10, 0.40);
pub const TREELINE: (f32, f32) = (18500.0, 1500.0);
pub const TREELINE_NOISE: (i32, u32) = (3000, SEED ^ 0x7E1);

/// How thick the forest is at (x, z), 0 to 1: where the land's own trees stand (`trees::standing`).
pub fn forest(x: i32, z: i32) -> f32 {
    let [wide, fine] = FOREST_NOISES;
    smoothstep(FOREST_EDGES.0, FOREST_EDGES.1, noise(x, z, wide.0, wide.1) + FOREST_FINE * noise(x, z, fine.0, fine.1))
}

/// The height (cm) above which no tree grows. It wanders by some 15 m.
pub fn treeline(x: i32, z: i32) -> f32 {
    TREELINE.0 + noise(x, z, TREELINE_NOISE.0, TREELINE_NOISE.1) * TREELINE.1
}

/// What the land's own ground shows (`ground_kind` in materials.wgsl,
/// which these are sent to, and ground.rs): rock where it is less level
/// than this (a normal's y) across a square `ground::SLOPE` wide, snow
/// above `SNOW_LINE`, sand less than this far over the lake, and grass
/// elsewhere.
///
/// 0.80 across 82 m is as much rock as 0.72 across 2.56 m was, before
/// the slope was taken across one width everywhere (ground.rs): 11.5 %
/// of 20 km by 20 km round the start. At 0.72 it was 4.6 %, on the
/// mountains alone.
pub const ROCK_LEVEL: f32 = 0.80;
pub const SAND_OVER: f32 = 40.0;

/// `p` with its x and z brought to the nearest 64th of a cm. Added to a
/// place that is one too, and no further than 2.6 km, the sum is exact:
/// the same place whatever it is counted from (see `land::Column`).
pub fn exact(p: Vec3) -> Vec3 {
    Vec3::new((p.x * 64.0).round() / 64.0, p.y, (p.z * 64.0).round() / 64.0)
}

/// What a boulder is like: `radii` is half its width each way, and of a stone the box it is in.
// (A chunk has a few hundred at the most, and they are read in a row: no box for each.)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy)]
pub enum Shape {
    Ball,
    Box,
    /// Of a generated world (stones.rs).
    Stone(crate::world::stones::Stone),
}

/// A boulder lying on the ground.
#[derive(Clone, Copy)]
pub struct Boulder {
    pub centre: Vec3,
    pub radii: Vec3,
    pub shape: Shape,
    /// What it is made of.
    pub material: u8,
}

impl Boulder {
    /// Roughly how far `p` is from its surface (cm), negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        match &self.shape {
            Shape::Stone(stone) => stone.distance(p - self.centre),
            Shape::Box => {
                let q = (p - self.centre).abs() - self.radii;
                q.max(Vec3::ZERO).length() + q.max_element().min(0.0)
            }
            Shape::Ball => {
                let q = (p - self.centre) / self.radii;
                (q.length() - 1.0) * self.radii.min_element()
            }
        }
    }
}

/// The boulders that can reach into the box from (x0, z0) to (x1, z1), and
/// are no smaller than `least` (a shape smaller than a cell is left out):
/// the viewer's scene, or the stones of a generated world (stones.rs). The land that is worked out has none of its own.
///
/// Their places are from `(x0, z0)`, not from the world's origin: see `land::Column`.
pub fn boulders((x0, z0): (i32, i32), (x1, z1): (i32, i32), least: f32) -> Vec<Boulder> {
    if VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
        let from = |b: Boulder| Boulder { centre: b.centre - Vec3::new(x0 as f32, 0.0, z0 as f32), ..b };
        let reaches = |b: &Boulder| b.radii.min_element() >= least && b.centre.x + b.radii.x >= x0 as f32 && b.centre.x - b.radii.x <= x1 as f32 && b.centre.z + b.radii.z >= z0 as f32 && b.centre.z - b.radii.z <= z1 as f32;
        return viewer_scene().into_iter().filter(reaches).map(from).collect();
    }
    match atlas::there().filter(|_| atlas::SMALL.load(std::sync::atomic::Ordering::Relaxed)) {
        Some(atlas) => crate::world::stones::lying(atlas, (x0, z0), (x1, z1), least),
        None => Vec::new(),
    }
}

/// Whether the world is the viewer's scene (viewer.rs): no land,
/// and a slab some metres wide, its top `FLOOR` high, with a ball and a
/// cube on it, or a tree (`trees::show`). A floor as far as seven rings reach was 2 109 chunks to
/// make, 1.7 to 1.8 s; the slab is 322, 0.3 s.
pub static VIEWER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// (Five metres over the lake: the temperature there is the lake's.)
pub const FLOOR: f32 = WATER + 500.0;

/// The floor of the viewer's scene, and the ball and the cube, each a
/// little into it, either side of the world's origin. (The faces of the
/// cube and of the floor lie between the lattice points of the finest
/// ring, not on them. The floor is 64 cm thick: the rings up to cells of
/// 32 cm have it, and from further off, where the viewer goes to see a
/// tree far away, it breaks up and goes.)
/// Under a tree there is the floor alone, twice as wide, and the tree's foliage.
fn viewer_scene() -> Vec<Boulder> {
    let floor = |half: f32| Boulder { centre: Vec3::new(0.0, FLOOR - 31.5, 0.0), radii: Vec3::new(half, 32.0, half), shape: Shape::Box, material: GRASS };
    if crate::trees::shown().is_some() {
        return vec![floor(640.5)];
    }
    vec![
        floor(320.5),
        Boulder { centre: Vec3::new(-105.0, FLOOR + 70.0, 0.0), radii: Vec3::splat(75.0), shape: Shape::Ball, material: ROCK },
        Boulder { centre: Vec3::new(105.5, FLOOR + 55.5, 0.5), radii: Vec3::splat(60.0), shape: Shape::Box, material: ROCK },
    ]
}

/// Whether the land carries the test scene (`--scene clutter`).
pub static CLUTTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A scene to test rays and meshes on, which bare land does not: things
/// that stand, hang over and are thin, as trees will. In most squares of
/// 4 m a pillar 4 to 9 m high with three lumps round its top, and in some
/// a slab held 1.5 to 2.5 m over the ground. All are ellipsoids, like the
/// boulders, and are listed like them (see `boulders`).
pub fn clutter((x0, z0): (i32, i32), (x1, z1): (i32, i32), least: f32) -> Vec<Boulder> {
    const SQUARE: i32 = 400;
    const REACH: i32 = 400;
    let mut out = Vec::new();
    for gz in (z0 - REACH).div_euclid(SQUARE)..=(z1 + REACH).div_euclid(SQUARE) {
        for gx in (x0 - REACH).div_euclid(SQUARE)..=(x1 + REACH).div_euclid(SQUARE) {
            let part = |n: u32| (hash3(gx, n as i32, gz, SEED ^ 0xC1) & 0xFFFF) as f32 / 65535.0;
            if part(0) > 0.7 {
                continue;
            }
            let x = gx * SQUARE + (part(1) * SQUARE as f32) as i32;
            let z = gz * SQUARE + (part(2) * SQUARE as f32) as i32;
            let foot = Vec3::new((x - x0) as f32, height(x, z), (z - z0) as f32);
            let mut add = |centre: Vec3, radii: Vec3| {
                if radii.min_element() >= least {
                    out.push(Boulder { centre: foot + exact(centre - foot), radii, shape: Shape::Ball, material: ROCK });
                }
            };
            let (tall, thick) = (400.0 + 500.0 * part(3), 12.0 + 23.0 * part(4));
            add(foot + Vec3::Y * tall * 0.45, Vec3::new(thick, tall * 0.5, thick));
            for n in 0..3 {
                let p = |k: u32| part(5 + n * 4 + k);
                let r = 60.0 + 120.0 * p(0);
                add(foot + Vec3::new((p(1) - 0.5) * 300.0, tall * (0.6 + 0.4 * p(2)), (p(3) - 0.5) * 300.0), Vec3::new(r, r * 0.7, r));
            }
            if part(17) < 0.3 {
                add(foot + Vec3::new(120.0, 150.0 + 100.0 * part(18), 0.0), Vec3::new(150.0, 12.0, 90.0));
            }
        }
    }
    out
}

/// Is it needles, a fir's kind of foliage (kept all year, in a fir's sprays)?
pub fn needles(material: u8) -> bool {
    matches!(material, NEEDLES | JUNIPER)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell's byte gives back its material, whichever piece it is of, and is one a vertex's signed byte can hold.
    #[test]
    fn a_framed_material_is_told_back() {
        let mut said = std::collections::HashSet::new();
        for material in GROWS {
            for frame in 0..=FRAMES {
                let byte = framed(material, frame);
                assert_eq!(unframed(byte), material);
                assert!(byte != 128 && said.insert(byte));
            }
        }
        assert_eq!(framed(ROCK, 3), ROCK);
    }
}
