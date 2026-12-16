//! Trees, grown as a skeleton.
//!
//! A tree is first of all its skeleton: straight parts, each starting on
//! the part it grows from, from the roots and the trunk out to the twigs.
//! Everything else is said of the skeleton: how thick the wood is round
//! each part, where the foliage is round the twigs, and, for every part,
//! where all the foliage it carries lies. The voxels are written from it
//! (land.rs); what will bend in the wind, break or be cut will be told by
//! it too.
//!
//! A part's place and direction do not change once the tree is grown:
//! the direction is written in the wood's cells (`axis_code`), for the
//! bark to run along it.
//!
//! No gaps, by construction: a part starts on the axis of its parent,
//! inside the parent's wood (a test holds it to that).
//!
//! Every ring writes the same tree. Of the wood, the parts that are as
//! thick as its cells (`wood`). The foliage is one shape for the whole
//! tree (`Field`): how far every point of a grid of 16 cm is from the
//! leaf masses round the twigs. Rings with finer cells read it between
//! its points, and so draw the very same surface as one another; rings
//! with coarser cells read the grid averaged down to their cells, eight
//! points into one, so that what is too thin for them thins out and the
//! mass of the crown stays. Detail finer than 16 cm is not the voxels':
//! it will be the leaves' own.
//!
//! How a skeleton divides is the species': an oak is grown backwards,
//! from the places on its dome where foliage should be to limbs that
//! divide until each has its twig (Karst's oak); a fir is a leader with
//! limbs of each order leaving the one before by a few numbers (`Habit`).
//!
//! Lengths are in centimetres, from the tree's foot.

use glam::Vec3;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Species {
    /// A broad crown on a short thick trunk.
    Oak,
    /// A tall cone of level boughs round a straight trunk.
    Fir,
}

/// The orders of limb: the trunk, the boughs, the branches, the twigs.
const ORDERS: usize = 4;

/// How the limbs of one order grow.
struct Habit {
    /// How many straight parts a limb is made of.
    pieces: u32,
    /// Its length, of the limb it grows from (not the trunk's: `Form::height`).
    length: (f32, f32),
    /// Its angle from the direction of the limb it grows from (radians).
    angle: (f32, f32),
    /// How far it bends upward along its length (negative: it droops).
    rise: f32,
    /// How far it wanders.
    wander: f32,
    /// Its radius where it starts, of its parent's there; and at its tip, of that.
    thick: f32,
    tip: f32,
    /// How many limbs of the next order it carries, from this share of its length to its tip.
    children: (u32, u32),
    from: f32,
}

/// The numbers that make a species.
struct Form {
    /// Full grown (cm), and the trunk's radius at the foot, of the height.
    height: (f32, f32),
    girth: f32,
    orders: [Habit; ORDERS],
    /// How much shorter the limbs get toward the tip of the one they grow from (0: none, 1: nothing at the tip).
    narrowing: f32,
    /// A clump of foliage: its radius (cm), and its height of that.
    clump: f32,
    flat: f32,
    /// How many roots show at the foot.
    roots: u32,
}

fn form(species: Species) -> Form {
    match species {
        // (An oak takes only its height and girth from here: see `oak`.)
        Species::Oak => Form { height: (1300.0, 2100.0), girth: 0.036, ..form(Species::Fir) },
        Species::Fir => Form {
            height: (1500.0, 2100.0),
            girth: 0.016,
            orders: [
                Habit { pieces: 6, length: (1.0, 1.0), angle: (0.0, 0.0), rise: 0.0, wander: 0.05, thick: 1.0, tip: 0.12, children: (34, 42), from: 0.14 },
                Habit { pieces: 3, length: (0.22, 0.27), angle: (1.5, 1.75), rise: 0.12, wander: 0.1, thick: 0.34, tip: 0.3, children: (7, 9), from: 0.15 },
                Habit { pieces: 2, length: (0.3, 0.42), angle: (0.9, 1.3), rise: -0.05, wander: 0.15, thick: 0.6, tip: 0.5, children: (2, 3), from: 0.3 },
                Habit { pieces: 1, length: (0.4, 0.6), angle: (0.5, 0.9), rise: -0.1, wander: 0.2, thick: 0.7, tip: 0.6, children: (0, 0), from: 0.0 },
            ],
            narrowing: 0.92,
            clump: 52.0,
            flat: 0.42,
            roots: 4,
        },
    }
}

/// A straight part of the skeleton.
#[derive(Clone, Copy)]
pub struct Part {
    /// The part it starts on: none for the trunk's first. (Not read yet but by the tests: for the cut.)
    #[allow(dead_code)]
    pub parent: Option<u32>,
    /// From where to where, and how thick the wood is round each end.
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// 0 the trunk, 1 a bough (or a root), 2 a branch, 3 a twig. (Not read yet: for the wind.)
    #[allow(dead_code)]
    pub order: u8,
    /// The mass of foliage it carries, if any: its middle and how far it reaches each way.
    pub leaves: Option<(Vec3, Vec3)>,
}

pub struct Skeleton {
    pub parts: Vec<Part>,
    pub height: f32,
    pub foliage: Field,
}

/// How wide the cells of a tree's foliage are (cm): finer than this, the voxels say nothing of it.
pub const FOLIAGE_CELL: f32 = 16.0;
/// How far round each other two masses of foliage run into one (cm).
const MELT: f32 = 24.0;

/// A tree's foliage: how far (cm, negative inside) the points of a grid
/// are from its surface, and the same grid averaged down, eight points
/// into one, again and again, for the rings whose cells are wider.
pub struct Field {
    /// The first point of the finest grid.
    lo: Vec3,
    levels: Vec<Level>,
}

struct Level {
    points: [usize; 3],
    d: Vec<f32>,
}

impl Field {
    /// From the masses: the middle of each and how far it reaches each way.
    fn new(masses: &[(Vec3, Vec3)]) -> Field {
        let far = 2.0 * FOLIAGE_CELL;
        if masses.is_empty() {
            return Field { lo: Vec3::ZERO, levels: Vec::new() };
        }
        let lo = masses.iter().map(|(c, r)| *c - *r).fold(Vec3::MAX, Vec3::min) - far;
        let hi = masses.iter().map(|(c, r)| *c + *r).fold(Vec3::MIN, Vec3::max) + far;
        let points = ((hi - lo) / FOLIAGE_CELL).ceil().to_array().map(|n| n as usize + 1);
        let at = |x: usize, y: usize, z: usize| x + points[0] * (z + points[2] * y);
        let mut d = vec![far; points[0] * points[1] * points[2]];
        for (c, r) in masses {
            let from = ((*c - *r - far - lo) / FOLIAGE_CELL).floor().max(Vec3::ZERO).to_array().map(|v| v as usize);
            let to = ((*c + *r + far - lo) / FOLIAGE_CELL).ceil().to_array().map(|v| v as usize);
            for y in from[1]..=to[1].min(points[1] - 1) {
                for z in from[2]..=to[2].min(points[2] - 1) {
                    for x in from[0]..=to[0].min(points[0] - 1) {
                        // (Roughly how far from an ellipsoid; and two masses near each other run into one.)
                        let q = lo + Vec3::new(x as f32, y as f32, z as f32) * FOLIAGE_CELL - *c;
                        let (k0, k1) = ((q / *r).length(), (q / (*r * *r)).length());
                        let own = if k1 > 0.0 { k0 * (k0 - 1.0) / k1 } else { -r.min_element() };
                        let was = d[at(x, y, z)];
                        let h = (MELT - (was - own).abs()).max(0.0) / MELT;
                        d[at(x, y, z)] = was.min(own) - h * h * MELT * 0.25;
                    }
                }
            }
        }
        d.iter_mut().for_each(|d| *d = d.clamp(-far, far));
        let mut levels = vec![Level { points, d }];
        // Averaged down until there is nothing left to average. (A point with nothing under it on one side counts as far outside.)
        while levels.last().unwrap().points.iter().any(|&n| n > 2) {
            let fine = levels.last().unwrap();
            let points = fine.points.map(|n| n.div_ceil(2));
            let far = far * (1 << levels.len()) as f32;
            let read = |x: usize, y: usize, z: usize| if x < fine.points[0] && y < fine.points[1] && z < fine.points[2] { fine.d[x + fine.points[0] * (z + fine.points[2] * y)] } else { far * 0.5 };
            let d = (0..points[0] * points[1] * points[2])
                .map(|i| {
                    let (x, y, z) = (i % points[0], i / (points[0] * points[2]), i / points[0] % points[2]);
                    // (Twice as far counts for as much in cells twice as wide.)
                    (0..8).map(|c| read(2 * x + (c & 1), 2 * y + (c >> 1 & 1), 2 * z + (c >> 2))).sum::<f32>() / 8.0 * 2.0
                })
                .collect::<Vec<f32>>();
            levels.push(Level { points, d: d.into_iter().map(|d| d.clamp(-far, far)).collect() });
        }
        Field { lo, levels }
    }

    /// The box all the foliage is in, if there is any.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let finest = self.levels.first()?;
        Some((self.lo, self.lo + Vec3::from_array(finest.points.map(|n| (n - 1) as f32)) * FOLIAGE_CELL))
    }

    /// Which of the grids a ring with cells `cell` cm wide reads, how wide that grid's cells are, and where its first point is.
    fn level(&self, cell: f32) -> Option<(&Level, f32, Vec3)> {
        let k = ((cell / FOLIAGE_CELL).log2().ceil().max(0.0) as usize).min(self.levels.len().checked_sub(1)?);
        let wide = FOLIAGE_CELL * (1 << k) as f32;
        // (A point of a coarser grid is in the middle of the points it was averaged from.)
        Some((&self.levels[k], wide, self.lo + (wide - FOLIAGE_CELL) * 0.5))
    }

    /// How far `p` is from the foliage's surface, as a ring with cells `cell` cm wide is to see it: in cm, negative inside, and no further than two of the grid's cells is told.
    #[allow(dead_code)]
    pub fn distance(&self, cell: f32, p: Vec3) -> f32 {
        let mut found = f32::MAX;
        self.near(cell, p, p, cell * 1e-3, &mut |_, d| found = d);
        if found == f32::MAX { self.level(cell).map_or(found, |(_, wide, _)| 2.0 * wide) } else { found }
    }

    /// Calls `found` for the points from `lo`, every `step` cm along each
    /// axis, as far as `hi`, that are inside the foliage or less than
    /// `cell` cm out of it: which point (how many steps along each axis)
    /// and how far it is from the surface (see `distance`). It goes by
    /// the grid's cells, and passes over those that are wholly outside:
    /// what it costs follows the foliage's surface, not the box.
    pub fn near(&self, cell: f32, lo: Vec3, hi: Vec3, step: f32, found: &mut dyn FnMut([usize; 3], f32)) {
        let Some((level, wide, first)) = self.level(cell) else { return };
        let far = 2.0 * wide;
        let read = |x: i32, y: i32, z: i32| {
            if x < 0 || y < 0 || z < 0 || x >= level.points[0] as i32 || y >= level.points[1] as i32 || z >= level.points[2] as i32 {
                return far;
            }
            level.d[x as usize + level.points[0] * (z as usize + level.points[2] * y as usize)]
        };
        let from = ((lo - first) / wide).floor().as_ivec3().max(glam::IVec3::splat(-1));
        let to = ((hi - first) / wide).floor().as_ivec3().min(glam::IVec3::from_array(level.points.map(|n| n as i32)) - 1);
        for gy in from.y..=to.y {
            for gz in from.z..=to.z {
                for gx in from.x..=to.x {
                    let corners: [f32; 8] = std::array::from_fn(|c| read(gx + (c & 1) as i32, gy + (c >> 1 & 1) as i32, gz + (c >> 2) as i32));
                    if corners.iter().all(|&d| d >= cell) {
                        continue;
                    }
                    // The points in this cell of the grid (its far faces are the next cell's).
                    let corner = first + Vec3::new(gx as f32, gy as f32, gz as f32) * wide;
                    let a = ((corner - lo) / step).ceil().max(Vec3::ZERO);
                    let b = ((corner + wide - lo) / step).ceil().min(((hi - lo) / step).floor() + 1.0);
                    for y in a.y as usize..b.y as usize {
                        for z in a.z as usize..b.z as usize {
                            for x in a.x as usize..b.x as usize {
                                let f = (lo + Vec3::new(x as f32, y as f32, z as f32) * step - corner) / wide;
                                let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
                                let along_x: [f32; 4] = std::array::from_fn(|i| along(corners[i * 2], corners[i * 2 + 1], f.x));
                                let d = along(along(along_x[0], along_x[1], f.y), along(along_x[2], along_x[3], f.y), f.z);
                                if d < cell {
                                    found([x, y, z], d);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}


/// The wood round a part, as a ring writes it.
pub struct Stick {
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// The part's direction, as the wood's cells keep it.
    pub axis: u8,
}

impl Stick {
    /// Roughly how far `p` is from the wood's surface, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        (p - self.a - ab * t).length() - (self.ra + (self.rb - self.ra) * t)
    }
}

/// How many steps each of the two numbers of a direction's byte takes (sent to the shaders, which read the byte back).
pub const AXIS_STEPS: (f32, f32) = (14.0, 15.0);

/// A direction in a byte, either way round (a part's axis has no front): never 0, which is no direction. It comes back within some 8 degrees.
pub fn axis_code(d: Vec3) -> u8 {
    let d = if d.y < 0.0 { -d } else { d } / (d.x.abs() + d.y.abs() + d.z.abs());
    let to = |v: f32, steps: f32| ((v * 0.5 + 0.5) * steps).round();
    1 + to(d.x + d.z, AXIS_STEPS.0) as u8 + 16 * to(d.x - d.z, AXIS_STEPS.1) as u8
}

/// The direction `axis_code` kept.
#[allow(dead_code)]
pub fn axis_of(code: u8) -> Vec3 {
    let (u, v) = (((code - 1) % 16) as f32 / AXIS_STEPS.0 * 2.0 - 1.0, (code / 16) as f32 / AXIS_STEPS.1 * 2.0 - 1.0);
    let (x, z) = ((u + v) * 0.5, (u - v) * 0.5);
    Vec3::new(x, (1.0 - x.abs() - z.abs()).max(0.0), z).normalize()
}

struct Rng(u32);

impl Rng {
    /// From 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    fn between(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + (hi - lo) * self.next()
    }

    /// Any way, no longer than 1.
    fn any_way(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.next(), self.next(), self.next()) * 2.0 - 1.0;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

struct Growing {
    form: Form,
    rng: Rng,
    age: f32,
    parts: Vec<Part>,
}

impl Growing {
    /// A limb of `order`, from `start` (a point of part `parent`'s axis) toward `dir`, with all it carries.
    fn limb(&mut self, order: usize, parent: Option<u32>, start: Vec3, dir: Vec3, length: f32, r0: f32) {
        let (pieces, rise, wander, tip) = {
            let h = &self.form.orders[order];
            (h.pieces, h.rise, h.wander, h.tip)
        };
        let (mut at, mut dir, mut last) = (start, dir, parent);
        let first = self.parts.len();
        for k in 0..pieces {
            dir = (dir + (Vec3::Y * rise + self.rng.any_way() * wander) / pieces as f32).normalize();
            let end = at + dir * length / pieces as f32;
            let radius = |t: f32| r0 * (1.0 + (tip - 1.0) * t);
            self.parts.push(Part { parent: last, a: at, b: end, ra: radius(k as f32 / pieces as f32), rb: radius((k + 1) as f32 / pieces as f32), order: order as u8, leaves: None });
            (at, last) = (end, Some(self.parts.len() as u32 - 1));
        }
        if order + 1 == ORDERS {
            // A twig: foliage round its end.
            let r = self.form.clump * (0.8 + 0.4 * self.rng.next());
            self.parts.last_mut().unwrap().leaves = Some((at, Vec3::new(r, r * self.form.flat, r)));
            return;
        }
        // The limbs it carries: spread along it to its tip, each a turn of the golden angle round it from the one before, and one that carries on from its tip.
        let (children, from) = (self.form.orders[order].children, self.form.orders[order].from);
        let count = ((self.rng.between((children.0 as f32, children.1 as f32 + 1.0)) * (0.5 + 0.5 * self.age)) as u32).max(1);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for c in 0..=count {
            let tip_child = c == count;
            let u = if tip_child { 1.0 } else { from + (1.0 - from) * (c as f32 + self.rng.next()) / count as f32 };
            let piece = ((u * pieces as f32) as usize).min(pieces as usize - 1);
            let on = self.parts[first + piece];
            let f = u * pieces as f32 - piece as f32;
            let (here, r_here, axis) = (on.a.lerp(on.b, f), on.ra + (on.rb - on.ra) * f, (on.b - on.a).normalize());
            let next = &self.form.orders[order + 1];
            let (angle, share, thick) = (self.rng.between(next.angle) * if tip_child { 0.3 } else { 1.0 }, self.rng.between(next.length), next.thick);
            let side = axis.any_orthonormal_vector();
            let spin = turn + c as f32 * 2.399_963 + self.rng.next() * 0.6;
            let out = side * spin.cos() + axis.cross(side) * spin.sin();
            let way = axis * angle.cos() + out * angle.sin();
            let reach = length * share * (1.0 - self.form.narrowing * u).max(0.08);
            self.limb(order + 1, Some((first + piece) as u32), here, way, reach, r_here * thick);
        }
    }
}

/// How far an oak's crown reaches sideways and how big its leaf masses are, of its height (Karst's).
const OAK_REACH: f32 = 0.64;
const OAK_PAD: f32 = 0.098;

impl Growing {
    /// A way along the ground, of length 1.
    fn around(&mut self) -> Vec3 {
        let a = self.rng.next() * std::f32::consts::TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    }

    /// Straight parts from `a` to `b`, bent toward `ctrl`, tapering from `ra` to `rb`, the first on `parent`. The last of them.
    #[allow(clippy::too_many_arguments)]
    fn bent(&mut self, parent: Option<u32>, a: Vec3, ctrl: Vec3, b: Vec3, ra: f32, rb: f32, pieces: u32, order: u8) -> u32 {
        let at = |k: u32| {
            let u = k as f32 / pieces as f32;
            a.lerp(ctrl, u).lerp(ctrl.lerp(b, u), u)
        };
        let mut last = parent;
        for k in 0..pieces {
            let radius = |k: u32| ra + (rb - ra) * k as f32 / pieces as f32;
            self.parts.push(Part { parent: last, a: at(k), b: at(k + 1), ra: radius(k), rb: radius(k + 1), order, leaves: None });
            last = Some(self.parts.len() as u32 - 1);
        }
        last.unwrap()
    }

    /// The roots that show: out from inside the foot, and down.
    fn roots(&mut self, girth: f32, count: u32) {
        let turn = self.rng.next() * std::f32::consts::TAU;
        for k in 0..count {
            let spin = turn + (k as f32 + 0.6 * self.rng.next()) * std::f32::consts::TAU / count as f32;
            let way = Vec3::new(spin.cos(), -0.3, spin.sin()).normalize();
            let start = Vec3::Y * girth * 0.9;
            let reach = girth * self.rng.between((3.4, 5.2));
            self.parts.push(Part { parent: Some(0), a: start, b: start + way * reach, ra: girth * 0.6, rb: girth * 0.15, order: 1, leaves: None });
        }
    }

    /// An old field oak, as Karst grew it: a short massive trunk that
    /// divides low into a few great limbs; these fork again and again,
    /// crookedly, out to a dome wider than the tree is tall. The crown is
    /// grown backwards: first the places on the dome where foliage should
    /// be, then limbs that divide until each place has its own twig.
    fn oak(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let fork_h = (height * self.rng.between((0.17, 0.25))).max(330.0 * age);
        let fork = Vec3::Y * fork_h;
        // The trunk: wider toward the soil, and not quite straight.
        let lean = self.around() * girth * 0.25;
        let trunk = self.bent(None, Vec3::ZERO, fork * 0.5 + lean, fork, girth * 1.3, girth * 0.86, 4, 0);
        if age > 0.45 {
            let count = 6 + (self.rng.next() * 3.0) as u32;
            self.roots(girth, count);
        }
        // The places on the dome, evenly spread (a spiral), from a little over the fork up to the top; and some more over the top, where the spiral leaves few.
        let n = ((30.0 * age.powf(1.5)) as usize).clamp(5, 38);
        let (rx, ry) = (height * OAK_REACH * (0.75 + 0.25 * age), height - fork_h);
        let turn = self.rng.next() * std::f32::consts::TAU;
        let squash = self.rng.between((0.85, 1.0));
        let mut ends: Vec<(f32, Vec3)> = (0..n + n / 4)
            .map(|i| {
                let top = i >= n;
                let az = turn + i as f32 * 2.399_963 + self.rng.between((-0.25, 0.25));
                let y = if top { self.rng.between((0.72, 0.98)) } else { 0.14 + 0.86 * (i as f32 + self.rng.next()) / n as f32 };
                let flat = (1.0 - y * y).max(0.0).sqrt() * if top { self.rng.between((0.25, 0.9)) } else { 1.0 };
                let k = self.rng.between((0.84, 1.0));
                (az.rem_euclid(std::f32::consts::TAU), fork + Vec3::new(az.cos() * flat * rx, y * ry * 0.96, az.sin() * flat * rx * squash) * k)
            })
            .collect();
        let n = ends.len();
        // The great limbs: each takes a sector of the dome.
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let limbs = ((n as f32 / 6.0).round() as usize).clamp(2, 5);
        let all: Vec<Vec3> = ends.iter().map(|e| e.1).collect();
        for sector in all.chunks(n.div_ceil(limbs)) {
            let mut sector = sector.to_vec();
            let c = sector.iter().copied().sum::<Vec3>() / sector.len() as f32;
            let r = girth * 0.85 * (sector.len() as f32 / n as f32).powf(0.42);
            let heading = ((c - fork).normalize_or(Vec3::Y) * 0.45 + Vec3::Y).normalize();
            let first = self.parts.len();
            // The body of the crown: one mass a limb, set back from the dome, that the masses at the twig ends stand out from as lumps.
            let body = (sector.len() >= 3).then(|| {
                let reach = sector.iter().map(|e| (*e - c).length()).fold(0.0, f32::max);
                (c.lerp(fork + Vec3::Y * ry * 0.5, 0.22), Vec3::new(reach * 0.66, (reach * 0.55).min(ry * 0.4), reach * 0.66))
            });
            self.oak_limb(trunk, fork - Vec3::Y * girth * 0.5, r, &mut sector, height, heading, 1);
            self.parts[first].leaves = body;
        }
    }

    /// One limb of an oak and all it carries: it runs part of the way
    /// toward the places it must reach, with a kink, then divides in two.
    /// It leaves the way the wood it grows from was running (`heading`)
    /// and bends into its own.
    #[allow(clippy::too_many_arguments)]
    fn oak_limb(&mut self, parent: u32, from: Vec3, r: f32, ends: &mut [Vec3], height: f32, heading: Vec3, order: u8) {
        let n = ends.len();
        let centre = ends.iter().copied().sum::<Vec3>() / n as f32;
        let to = if n == 1 { centre } else { from.lerp(centre, self.rng.between((0.42, 0.58))) };
        let run = to - from;
        // Crooked: its middle is pushed aside and a little upward, so that limbs arch.
        let aside = run.cross(self.rng.any_way()).normalize_or_zero();
        let bend = from.lerp(to, self.rng.between((0.4, 0.6))) + aside * run.length() * 0.2 + Vec3::Y * run.length() * 0.09;
        let ctrl = bend.lerp(from + heading * run.length() * 0.5, 0.5);
        let r_end = r * 0.8;
        let pieces = if r > 10.0 { 5 } else if r > 4.0 { 3 } else { 1 };
        let last = self.bent(Some(parent), from, ctrl, to, r, r_end, pieces, order);
        let heading = (to - ctrl).normalize_or(heading);
        if n == 1 {
            // A twig's end: a mass of leaves, and two smaller ones round and behind it, each on a twig of its own, so that the dome's outline is lumpy.
            let rp = height * OAK_PAD * self.rng.between((0.85, 1.25));
            let pad = |g: &mut Growing, k: f32| Vec3::new(rp * k * g.rng.between((0.9, 1.35)), rp * k * g.rng.between((0.65, 0.9)), rp * k * g.rng.between((0.9, 1.35)));
            self.parts[last as usize].leaves = Some((to + Vec3::Y * rp * 0.3, pad(self, 1.0)));
            for _ in 0..2 {
                let at = to + self.around() * rp * self.rng.between((0.8, 1.3)) + Vec3::Y * rp * self.rng.between((-0.45, 0.5));
                let k = self.rng.between((0.55, 0.85));
                let twig = r_end.min(1.2);
                let leaves = Some((at, pad(self, k)));
                self.parts.push(Part { parent: Some(last), a: to, b: at, ra: twig, rb: twig * 0.6, order: 3, leaves });
            }
            return;
        }
        // The places divided in two, along the way they are most spread.
        let far = ends.iter().copied().max_by(|a, b| (*a - centre).length_squared().total_cmp(&(*b - centre).length_squared())).unwrap();
        let axis = (far - centre).normalize_or(Vec3::X);
        ends.sort_by(|a, b| a.dot(axis).total_cmp(&b.dot(axis)));
        let cut = if n <= 3 { 1 } else { ((n as f32 * self.rng.between((0.35, 0.65))) as usize).clamp(1, n - 1) };
        let (a, b) = ends.split_at_mut(cut);
        for half in [a, b] {
            // (Never thicker than the wood it leaves.)
            let rc = (r_end * 1.04 * (half.len() as f32 / n as f32).powf(0.42)).max(2.2).min(r_end);
            self.oak_limb(last, to, rc, half, height, heading, (order + 1).min(3));
        }
    }
}

/// The tree of this species that `seed` gives, at `age` (0 to 1, full grown).
pub fn grow(species: Species, seed: u32, age: f32) -> Skeleton {
    let mut g = Growing { form: form(species), rng: Rng(seed.wrapping_mul(0x9E37_79B9) | 1), age: age.clamp(0.05, 1.0), parts: Vec::new() };
    for _ in 0..4 {
        g.rng.next();
    }
    let height = g.rng.between(g.form.height) * (0.2 + 0.8 * g.age);
    // (An old tree is stouter for its height than a young one.)
    let girth = height * g.form.girth * (0.6 + 0.4 * g.age);
    match species {
        Species::Oak => g.oak(height, girth),
        Species::Fir => {
            let lean = (Vec3::Y + g.rng.any_way() * g.form.orders[0].wander * 0.3).normalize();
            g.limb(0, None, Vec3::ZERO, lean, height, girth);
            let roots = g.form.roots;
            g.roots(girth, roots);
        }
    }
    let masses: Vec<(Vec3, Vec3)> = g.parts.iter().filter_map(|p| p.leaves).collect();
    Skeleton { foliage: Field::new(&masses), parts: g.parts, height }
}

impl Skeleton {
    /// The wood a ring with cells `cell` cm wide writes: the parts that
    /// are as thick as a cell. (A part is never thicker than the one it
    /// grows from: what is kept holds together down to the trunk.)
    pub fn wood(&self, cell: f32) -> Vec<Stick> {
        self.parts.iter().filter(|p| p.ra >= cell * 0.5).map(|p| Stick { a: p.a, b: p.b, ra: p.ra, rb: p.rb, axis: axis_code(p.b - p.a) }).collect()
    }
}

/// The tree the viewer shows (viewer.rs), standing on its floor at the
/// world's origin: the only tree there is, until trees are placed in the world.
static SHOWN: Mutex<Option<Arc<Skeleton>>> = Mutex::new(None);

/// Shows this tree in the viewer, or none.
pub fn show(tree: Option<(Species, u32, f32)>) {
    *SHOWN.lock().unwrap() = tree.map(|(species, seed, age)| Arc::new(grow(species, seed, age)));
}

/// The tree shown, if there is one.
pub fn shown() -> Option<Arc<Skeleton>> {
    SHOWN.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Species; 2] = [Species::Oak, Species::Fir];

    #[test]
    fn every_part_starts_in_the_wood_of_its_parent() {
        for species in ALL {
            for (seed, age) in [(1, 1.0), (7, 0.3), (99, 0.6), (12345, 0.1)] {
                let tree = grow(species, seed, age);
                assert!(tree.parts.len() > 20, "{species:?} has {} parts", tree.parts.len());
                for (i, p) in tree.parts.iter().enumerate() {
                    let Some(parent) = p.parent else { continue };
                    assert!((parent as usize) < i, "part {i} comes before its parent");
                    let on = &tree.parts[parent as usize];
                    let stick = Stick { a: on.a, b: on.b, ra: on.ra, rb: on.rb, axis: 1 };
                    assert!(stick.distance(p.a) < 0.0, "{species:?} seed {seed}: part {i} starts {} cm out of its parent's wood", stick.distance(p.a));
                    assert!(p.ra <= on.ra + 1e-3, "{species:?} seed {seed}: part {i} is thicker than its parent");
                }
            }
        }
    }

    #[test]
    fn a_seed_gives_one_tree_and_another_seed_another() {
        let (a, b, c) = (grow(Species::Oak, 5, 1.0), grow(Species::Oak, 5, 1.0), grow(Species::Oak, 6, 1.0));
        assert!(a.parts.len() == b.parts.len() && a.parts.iter().zip(&b.parts).all(|(p, q)| p.a == q.a && p.b == q.b));
        assert!(a.parts.len() != c.parts.len() || a.parts.iter().zip(&c.parts).any(|(p, q)| p.b != q.b));
    }

    #[test]
    fn a_coarser_ring_keeps_the_trees_form() {
        for species in ALL {
            let tree = grow(species, 3, 1.0);
            let (lo, hi) = tree.foliage.bounds().unwrap();
            // How much of the foliage's box is inside it (m3), as a ring with these cells sees it.
            let volume = |cell: f32| {
                let step = cell.max(FOLIAGE_CELL);
                let n = ((hi - lo) / step).ceil();
                let mut inside = 0;
                for i in 0..(n.x * n.y * n.z) as usize {
                    let p = lo + (Vec3::new((i % n.x as usize) as f32, (i / (n.x * n.z) as usize) as f32, (i / n.x as usize % n.z as usize) as f32) + 0.5) * step;
                    inside += (tree.foliage.distance(cell, p) < 0.0) as usize;
                }
                inside as f32 * step.powi(3) / 1e6
            };
            let fine = volume(1.0);
            assert!(fine > 5.0, "{species:?} has {fine} m3 of foliage");
            assert_eq!(volume(4.0), volume(16.0), "the fine rings do not read the same foliage");
            let mut wood = tree.wood(1.0).len();
            for cell in [32.0, 64.0, 128.0] {
                let coarse = volume(cell);
                println!("{species:?}: {fine:.0} m3 of foliage at 16 cm and finer, {coarse:.0} m3 at {cell} cm");
                assert!(coarse > fine * 0.5 && coarse < fine * 1.6, "{species:?} at {cell} cm: {coarse} m3 of foliage for {fine}");
                assert!(tree.wood(cell).len() <= wood, "{species:?}: more wood at {cell} cm");
                wood = tree.wood(cell).len();
            }
        }
    }

    #[test]
    fn a_direction_comes_back_from_its_byte() {
        let mut rng = Rng(77);
        let mut worst = 1.0f32;
        for _ in 0..2000 {
            let d = rng.any_way().normalize();
            let code = axis_code(d);
            assert!(code != 0);
            worst = worst.min(axis_of(code).dot(d).abs());
        }
        assert!(worst > 0.985, "a direction comes back {} degrees off", worst.acos().to_degrees());
    }
}
