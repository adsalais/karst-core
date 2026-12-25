//! A tree's foliage as one formula: soft balls round its twigs, added up,
//! which every ring reads for its own cells.

use super::*;
use glam::Vec3;

/// Where the mass of a crown fades in, in the ring whose cells are the
/// foliage's own (`fs`): from where a pixel is this many times as wide
/// as where the ring before it ends, to where it is whole. That ring has
/// no mass, only leaf cards; a tree is drawn by one or the other ring as
/// far as `TREE_KEPT` past where they meet, either way, and its crown
/// reaches further off than its nearest point, by which it is chosen.
/// (The mass faded in from 0.75 times as wide to 1.125, and was three
/// quarters drawn already where the ring took a tree over: a birch 56 m
/// off went at one step from its sprays alone, lit, to dark lumps with
/// the sprays on them, as the camera went back a few centimetres, and
/// back again some metres nearer. The camera going back 12 m through
/// where the rings meet for it, at 1289 x 721, at most 15 and 14 pixels
/// of it, in two runs, changed by more than 24 levels from one frame to
/// the next, for 193 and 166 so.)
pub const MASS_IN: (f32, f32) = (1.25, 1.6);

/// How wide the cells of a tree's foliage are (cm): finer than this, the
/// voxels say nothing of it. The ring with these cells is the last with
/// leaf cards and the first whose octree holds the masses: it is the one
/// in which the mass fades in, as a pixel goes from 1.25 to 1.6 times
/// as wide as where the ring before it ends (`MASS_IN`).
pub const FOLIAGE_CELL: f32 = 16.0;

/// By how many rings coarser than the foliage's own the rays read it near
/// the camera, where the rings are finer than it (`leaves_near` in
/// rays.wgsl): with cells of 32 cm it takes half the steps. A wood of
/// 100, light pass: 7.5 to 7.7 ms for 8.5 to 8.8 in July, 14.8 to 15.0
/// for 16.4 to 16.7 under the bare oaks of December (A B C C B A). On
/// shaded ground 413 pixels are more than 24 levels off the ring's own
/// cells, and two runs of one build 390 off each other. (Two rings
/// coarser: 6.7 to 6.8 ms and 14.4 to 14.5; 503 pixels, and 20 843 off
/// by more than 8 for 4 666.)
pub const NEAR_COARSER: u32 = 1;

/// Those cells (cm). Every plant of the land is held as far as them
/// (`LAYERS`), or its leaves cast no shadow near the camera.
pub const NEAR_LEAVES: i32 = (FOLIAGE_CELL as i32) << NEAR_COARSER;

/// How far out of a mass, in its radii, what it adds is still counted.
const REACH: f32 = 2.0;
/// How uneven the foliage's surface is made (cm each way), and how wide its unevenness (cm).
const UNEVEN: (f32, f32) = (22.0, 75.0);

/// A tree's foliage. Each mass is a soft ball: exp(-(q/r)^2) at `q`
/// from its middle, `r` its radii, so that alone its surface, where that
/// is 1/e, is the ellipsoid of those radii. The balls add up: two near
/// each other run into one. For cells `cell` cm wide the balls are
/// blurred by `blur(cell)`: radii sqrt(r^2 + blur^2), and less high by
/// as much as keeps a mass alone its volume. What is thin for the cells
/// rounds off and runs into what is next to it, and the crown stays.
pub struct Foliage {
    /// The middle of each mass and how far it reaches each way.
    pub(super) masses: Vec<(Vec3, Vec3)>,
    pub(super) seed: u32,
    /// By how many quarters of a turn the masses are turned from where they grew (`Skeleton::turned`): their unevenness is turned with them.
    pub(super) turn: u8,
    /// How the masses are turned and moved from where they grew, if they lie (`Skeleton::posed`): their radii are still told as they grew.
    pub(super) laid: Option<(glam::Mat3, Vec3)>,
    /// The box all of it is in.
    pub(super) bounds: Option<(Vec3, Vec3)>,
    /// The masses as the rings with wider cells than `FOLIAGE_CELL` take them (`lumps`), by the ring: made when first asked for.
    pub(super) lumps: [std::sync::OnceLock<Vec<Lump>>; crate::world::rings::RINGS],
    /// The formula on a grid of `FOLIAGE_CELL`, from `bounds.0`: for the rings with cells that wide and finer. Made when first asked for. (A byte a point, 127 for two cells out: a quarter of a centimetre a step.)
    pub(super) grid: std::sync::OnceLock<([usize; 3], Vec<i8>)>,
}

/// A mass as a ring takes it, blurred for its cells: its middle, how
/// far it reaches each way, how high the formula is at its middle,
/// and its least radius. Or several masses that the blur has made one.
pub(super) struct Lump {
    middle: Vec3,
    wide: Vec3,
    high: f32,
    least: f32,
}

/// Masses are made one where their middles are in the same cube this much of the blur wide (`Foliage::lumps`).
const MERGED: f32 = 0.5;

/// How much the masses are blurred for cells this wide (cm).
fn blur(cell: f32) -> f32 {
    if cell > FOLIAGE_CELL { cell * 0.5 } else { 0.0 }
}

/// Smooth noise from -0.5 to 0.5, with features `wide` cm wide.
fn uneven(seed: u32, p: Vec3, wide: f32) -> f32 {
    let q = p / wide;
    let (first, f) = (q.floor(), q - q.floor());
    let f = f * f * (3.0 - 2.0 * f);
    let corner = |c: usize| {
        let at = (first + Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32)).as_ivec3();
        let mut h = seed ^ (at.x as u32).wrapping_mul(0x9E37_79B1) ^ (at.y as u32).wrapping_mul(0x85EB_CA77) ^ (at.z as u32).wrapping_mul(0xC2B2_AE3D);
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
        ((h ^ h >> 15) >> 8) as f32 / (1 << 24) as f32
    };
    let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
    let x: [f32; 4] = std::array::from_fn(|i| along(corner(i * 2), corner(i * 2 + 1), f.x));
    along(along(x[0], x[1], f.y), along(x[2], x[3], f.y), f.z) - 0.5
}

/// How far something reaches along each axis of the world that reaches `radii` along its own: the box round an ellipsoid turned as `laid` says.
pub(super) fn upright(laid: &Option<(glam::Mat3, Vec3)>, radii: Vec3) -> Vec3 {
    laid.map_or(radii, |(turn, _)| {
        let squares = |v: Vec3| v * v;
        (squares(turn.x_axis * radii.x) + squares(turn.y_axis * radii.y) + squares(turn.z_axis * radii.z)).powf(0.5)
    })
}

impl Foliage {
    pub(super) fn new(masses: Vec<(Vec3, Vec3)>, seed: u32) -> Foliage {
        Foliage::laid(masses, seed, 0, None)
    }

    pub(super) fn laid(masses: Vec<(Vec3, Vec3)>, seed: u32, turn: u8, laid: Option<(glam::Mat3, Vec3)>) -> Foliage {
        let far = 2.0 * FOLIAGE_CELL;
        let bounds = (!masses.is_empty()).then(|| {
            let lo = masses.iter().map(|(c, r)| *c - upright(&laid, *r)).fold(Vec3::MAX, Vec3::min) - far - UNEVEN.0;
            let hi = masses.iter().map(|(c, r)| *c + upright(&laid, *r)).fold(Vec3::MIN, Vec3::max) + far + UNEVEN.0;
            // (Whole cells of the grid.)
            (lo, lo + ((hi - lo) / FOLIAGE_CELL).ceil() * FOLIAGE_CELL)
        });
        Foliage { masses, seed, turn, laid, bounds, lumps: Default::default(), grid: std::sync::OnceLock::new() }
    }

    /// The box all the foliage is in, if there is any, for the rings with cells of `FOLIAGE_CELL` and finer. (For wider cells it is `reach(cell)` more each way.)
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// How much further than `bounds` the foliage may go for cells `cell` cm wide.
    pub fn reach(cell: f32) -> f32 {
        blur(cell) * REACH
    }

    /// The masses as a ring with cells `cell` cm wide takes them: each
    /// blurred (`blur`), and those the blur has run together made one.
    ///
    /// Blurred, a mass is at least half a cell wide every way, and the
    /// masses of a twig's leaves are many to a cell of a far ring: a
    /// fir's 1356 were each gone through for every chunk it is in.
    /// Those whose middles are in the same cube `MERGED` of the blur
    /// wide are added up: one at the middle of them all, as high as
    /// their sum, as wide as they are on average. (For cells of
    /// `FOLIAGE_CELL` and finer nothing is blurred and none are.)
    fn lumps(&self, cell: f32) -> Vec<Lump> {
        let blur = blur(cell);
        let alone = self.masses.iter().map(|(c, r)| {
            let wide = (*r * *r + blur * blur).powf(0.5);
            // (Lower by as much as keeps a mass alone its volume: a true blur makes it lower still, and a far tree vanish.)
            let high = ((r.x * r.y * r.z / (wide.x * wide.y * wide.z)).powf(2.0 / 3.0) - 1.0).exp();
            Lump { middle: *c, wide, high, least: wide.min_element() }
        });
        if blur == 0.0 {
            return alone.collect();
        }
        // (In the order the masses come in, so that the same tree gives the same list.)
        let mut places = std::collections::HashMap::new();
        let mut lumps: Vec<Lump> = Vec::new();
        for lump in alone {
            let cube = (lump.middle / (blur * MERGED)).floor().as_ivec3();
            let at = *places.entry(cube).or_insert(lumps.len());
            if at == lumps.len() {
                lumps.push(Lump { middle: lump.middle * lump.high, wide: lump.wide * lump.high, least: lump.least * lump.high, ..lump });
            } else {
                let sum = &mut lumps[at];
                (sum.middle, sum.wide, sum.least, sum.high) = (sum.middle + lump.middle * lump.high, sum.wide + lump.wide * lump.high, sum.least + lump.least * lump.high, sum.high + lump.high);
            }
        }
        lumps.into_iter().map(|sum| Lump { middle: sum.middle / sum.high, wide: sum.wide / sum.high, least: sum.least / sum.high, high: sum.high }).collect()
    }

    /// The formula at the points from `lo`, every `step` cm, `n` of them
    /// along each axis, for cells `cell` cm wide: how far each is from the
    /// surface (cm, negative inside; `far` where it is further out than
    /// can be told). A mass is added only to the points it reaches.
    fn sampled(&self, cell: f32, lo: Vec3, step: f32, n: [usize; 3], far: f32) -> Vec<f32> {
        // (For each point: the sum, and the sum times the least radius of what made it.)
        let mut sum = vec![(0.0f32, 0.0f32); n[0] * n[1] * n[2]];
        // (The ring's own list of them, kept, if its cells are a ring's.)
        let ring = cell.log2().round() as usize;
        let made;
        let lumps = if ring < self.lumps.len() && cell == (1u32 << ring) as f32 {
            self.lumps[ring].get_or_init(|| self.lumps(cell))
        } else {
            made = self.lumps(cell);
            &made
        };
        for Lump { middle, wide, high, least } in lumps {
            let far_out = upright(&self.laid, *wide) * REACH;
            let from = ((*middle - far_out - lo) / step).ceil().max(Vec3::ZERO);
            let to = ((*middle + far_out - lo) / step).floor().min(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) - 1.0);
            if to.cmplt(from).any() {
                continue;
            }
            for y in from.y as usize..=to.y as usize {
                for z in from.z as usize..=to.z as usize {
                    for x in from.x as usize..=to.x as usize {
                        let off = lo + Vec3::new(x as f32, y as f32, z as f32) * step - *middle;
                        let q = self.laid.map_or(off, |(turn, _)| turn.transpose() * off) / *wide;
                        let u = q.length_squared();
                        if u < REACH * REACH {
                            let g = high * (-u).exp();
                            let at = &mut sum[x + n[0] * (z + n[2] * y)];
                            *at = (at.0 + g, at.1 + g * least);
                        }
                    }
                }
            }
        }
        // (The unevenness goes as the cells come to cover it.)
        let rough = UNEVEN.0 * (-(cell / UNEVEN.1).powi(2)).exp();
        sum.iter()
            .enumerate()
            .map(|(i, &(g, weighed))| {
                if g < 0.05 {
                    return far;
                }
                // (For one mass alone, how far from its ellipsoid along its least radius; inside, the same the other way.)
                let level = -g.ln();
                let d = (level.abs().sqrt() * level.signum() - 1.0) * weighed / g;
                if rough < 0.5 || d.abs() > far + rough {
                    return d.clamp(-far, far);
                }
                let p = lo + Vec3::new((i % n[0]) as f32, (i / (n[0] * n[2])) as f32, (i / n[0] % n[2]) as f32) * step;
                let p = self.laid.map_or(p, |(turn, shift)| turn.transpose() * (p - shift));
                (d + uneven(self.seed, turned(p, 4 - self.turn % 4), UNEVEN.1) * 2.0 * rough).clamp(-far, far)
            })
            .collect()
    }

    /// How far `p` is from the foliage's surface, as a ring with cells `cell` cm wide is to see it: in cm, negative inside, and no further than two cells is told.
    #[allow(dead_code)]
    pub fn distance(&self, cell: f32, p: Vec3) -> f32 {
        let mut found = 2.0 * cell.max(FOLIAGE_CELL);
        self.near(cell, p, p, cell.max(1.0), &mut |_, _, d| found = d);
        found
    }

    /// Can any point of the box from `lo` to `hi` be inside the foliage
    /// or less than `cell` cm out of it? (Never no when one is: for
    /// cells wider than `FOLIAGE_CELL` it goes by the foliage's box.)
    pub fn touches(&self, cell: f32, lo: Vec3, hi: Vec3) -> bool {
        let Some((first, last)) = self.bounds else { return false };
        let reach = Self::reach(cell);
        if lo.cmpgt(last + reach).any() || hi.cmplt(first - reach).any() {
            return false;
        }
        if cell > FOLIAGE_CELL {
            return true;
        }
        // (The grid's cells the box is in, as `near` goes through them.)
        let wide = FOLIAGE_CELL;
        let (points, grid) = self.fine();
        let from = ((lo - first) / wide).floor().as_ivec3().max(glam::IVec3::ZERO);
        let to = (((hi - first) / wide).floor().as_ivec3() + 1).min(glam::IVec3::from_array(points.map(|n| n as i32)) - 1);
        let level = (cell / (2.0 * wide) * 127.0).ceil() as i8;
        (from.y..=to.y).any(|y| (from.z..=to.z).any(|z| (from.x..=to.x).any(|x| grid[x as usize + points[0] * (z as usize + points[2] * y as usize)] < level)))
    }

    /// The formula on a grid of `FOLIAGE_CELL` from the box's first corner (see `grid`), made when first asked for.
    fn fine(&self) -> &([usize; 3], Vec<i8>) {
        let (first, last) = self.bounds.unwrap();
        let (wide, far) = (FOLIAGE_CELL, 2.0 * FOLIAGE_CELL);
        self.grid.get_or_init(|| {
            let points = ((last - first) / wide).round().to_array().map(|n| n as usize + 1);
            (points, self.sampled(wide, first, wide, points, far).into_iter().map(|d| (d / far * 127.0).round() as i8).collect())
        })
    }

    /// Calls `found` for the points from `lo`, every `step` cm along each
    /// axis, as far as `hi`, that are inside the foliage or less than
    /// `cell` cm out of it: which point (how many steps along each axis)
    /// and how far it is from the surface (see `distance`). Or which
    /// first point and how many after it along x, all that far or more.
    pub fn near(&self, cell: f32, lo: Vec3, hi: Vec3, step: f32, found: &mut dyn FnMut([usize; 3], usize, f32)) {
        let Some((first, last)) = self.bounds else { return };
        if cell > FOLIAGE_CELL {
            // The formula itself, at the points that are in the box.
            let reach = Self::reach(cell);
            let a = ((first - reach - lo) / step).ceil().max(Vec3::ZERO);
            let b = ((last + reach - lo) / step).floor().min(((hi - lo) / step + 1e-3).floor());
            if b.cmplt(a).any() {
                return;
            }
            let n = (b - a + 1.0).to_array().map(|v| v as usize);
            let d = self.sampled(cell, lo + a * step, step, n, 2.0 * cell);
            for (i, &d) in d.iter().enumerate().filter(|(_, d)| **d < cell) {
                found([a.x as usize + i % n[0], a.y as usize + i / (n[0] * n[2]), a.z as usize + i / n[0] % n[2]], 1, d);
            }
            return;
        }
        // From the grid, by its cells: those wholly outside are passed
        // over, so that what it costs follows the foliage's surface, not
        // the box.
        let wide = FOLIAGE_CELL;
        let far = 2.0 * wide;
        let (points, grid) = self.fine();
        let read = |x: i32, y: i32, z: i32| {
            if x < 0 || y < 0 || z < 0 || x >= points[0] as i32 || y >= points[1] as i32 || z >= points[2] as i32 {
                return far;
            }
            grid[x as usize + points[0] * (z as usize + points[2] * y as usize)] as f32 * (far / 127.0)
        };
        let from = ((lo - first) / wide).floor().as_ivec3().max(glam::IVec3::splat(-1));
        let to = ((hi - first) / wide).floor().as_ivec3().min(glam::IVec3::from_array(points.map(|n| n as i32)) - 1);
        for gy in from.y..=to.y {
            for gz in from.z..=to.z {
                for gx in from.x..=to.x {
                    let corners: [f32; 8] = std::array::from_fn(|c| read(gx + (c & 1) as i32, gy + (c >> 1 & 1) as i32, gz + (c >> 2) as i32));
                    if corners.iter().all(|&d| d >= cell) {
                        continue;
                    }
                    // A cell of the grid a ring's cell and more inside at every
                    // corner is as deep at every point in it: none of them is
                    // worked out, and they are given a row at a time, with the
                    // least deep corner for them all.
                    let deep = corners.iter().copied().fold(f32::MIN, f32::max);
                    // The points in this cell of the grid (its far faces are the next cell's).
                    let corner = first + Vec3::new(gx as f32, gy as f32, gz as f32) * wide;
                    let a = ((corner - lo) / step).ceil().max(Vec3::ZERO);
                    let b = ((corner + wide - lo) / step).ceil().min(((hi - lo) / step).floor() + 1.0);
                    for y in a.y as usize..b.y as usize {
                        for z in a.z as usize..b.z as usize {
                            if deep <= -cell && b.x > a.x {
                                found([a.x as usize, y, z], (b.x - a.x) as usize, deep);
                                continue;
                            }
                            for x in a.x as usize..b.x as usize {
                                let f = (lo + Vec3::new(x as f32, y as f32, z as f32) * step - corner) / wide;
                                let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
                                let along_x: [f32; 4] = std::array::from_fn(|i| along(corners[i * 2], corners[i * 2 + 1], f.x));
                                let d = along(along(along_x[0], along_x[1], f.y), along(along_x[2], along_x[3], f.y), f.z);
                                if d < cell {
                                    found([x, y, z], 1, d);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
