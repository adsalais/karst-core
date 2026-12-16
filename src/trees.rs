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
//! Every ring grows the same tree, with only what its cells can show
//! (`shapes`): the parts as thick as a cell, and for what is left out the
//! foliage it carried, as one mass on the part that is kept. So a tree far
//! off has the form of the tree close by, and none of its twigs.
//!
//! A species is a few numbers for each order of limb (`Habit`): how a
//! limb of that order leaves the one it grows from, how it bends, how
//! many of the next it carries.
//!
//! The foliage is simple for now: a solid green clump at the end of each
//! twig. Lengths are in centimetres, from the tree's foot.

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
        Species::Oak => Form {
            height: (1000.0, 1400.0),
            girth: 0.034,
            orders: [
                Habit { pieces: 5, length: (1.0, 1.0), angle: (0.0, 0.0), rise: 0.0, wander: 0.3, thick: 1.0, tip: 0.4, children: (7, 9), from: 0.26 },
                Habit { pieces: 5, length: (0.5, 0.7), angle: (0.9, 1.35), rise: 0.35, wander: 0.5, thick: 0.6, tip: 0.3, children: (6, 8), from: 0.3 },
                Habit { pieces: 3, length: (0.4, 0.6), angle: (0.6, 1.1), rise: 0.3, wander: 0.5, thick: 0.6, tip: 0.35, children: (5, 7), from: 0.2 },
                Habit { pieces: 2, length: (0.35, 0.55), angle: (0.5, 1.0), rise: 0.2, wander: 0.4, thick: 0.6, tip: 0.5, children: (0, 0), from: 0.0 },
            ],
            narrowing: 0.35,
            clump: 62.0,
            flat: 0.8,
            roots: 5,
        },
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
    /// The part it starts on: none for the trunk's first.
    pub parent: Option<u32>,
    /// From where to where, and how thick the wood is round each end.
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// 0 the trunk, 1 a bough (or a root), 2 a branch, 3 a twig. (Not read yet: for the wind.)
    #[allow(dead_code)]
    pub order: u8,
    /// The foliage at its end, if it has any: its middle and how far it reaches each way.
    pub leaves: Option<(Vec3, Vec3)>,
    /// The box that holds all the foliage it carries, its own and that of every part that grows from it.
    pub carried: Option<(Vec3, Vec3)>,
}

pub struct Skeleton {
    pub parts: Vec<Part>,
    pub height: f32,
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

/// A direction in a byte, either way round (a part's axis has no front): never 0, which is no direction. It comes back within some 8 degrees.
pub fn axis_code(d: Vec3) -> u8 {
    let d = if d.y < 0.0 { -d } else { d } / (d.x.abs() + d.y.abs() + d.z.abs());
    let to = |v: f32, steps: f32| ((v * 0.5 + 0.5) * steps).round();
    1 + to(d.x + d.z, 14.0) as u8 + 16 * to(d.x - d.z, 15.0) as u8
}

/// The direction `axis_code` kept.
#[allow(dead_code)]
pub fn axis_of(code: u8) -> Vec3 {
    let (u, v) = (((code - 1) % 16) as f32 / 14.0 * 2.0 - 1.0, (code / 16) as f32 / 15.0 * 2.0 - 1.0);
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
            self.parts.push(Part { parent: last, a: at, b: end, ra: radius(k as f32 / pieces as f32), rb: radius((k + 1) as f32 / pieces as f32), order: order as u8, leaves: None, carried: None });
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

/// The tree of this species that `seed` gives, at `age` (0 to 1, full grown).
pub fn grow(species: Species, seed: u32, age: f32) -> Skeleton {
    let mut g = Growing { form: form(species), rng: Rng(seed.wrapping_mul(0x9E37_79B9) | 1), age: age.clamp(0.05, 1.0), parts: Vec::new() };
    for _ in 0..4 {
        g.rng.next();
    }
    let height = g.rng.between(g.form.height) * (0.2 + 0.8 * g.age);
    // (An old tree is stouter for its height than a young one.)
    let girth = height * g.form.girth * (0.6 + 0.4 * g.age);
    let lean = (Vec3::Y + g.rng.any_way() * g.form.orders[0].wander * 0.3).normalize();
    g.limb(0, None, Vec3::ZERO, lean, height, girth);
    // The roots that show: out from inside the foot, and down.
    let turn = g.rng.next() * std::f32::consts::TAU;
    for k in 0..g.form.roots {
        let spin = turn + (k as f32 + 0.6 * g.rng.next()) * std::f32::consts::TAU / g.form.roots as f32;
        let way = Vec3::new(spin.cos(), -0.3, spin.sin()).normalize();
        let start = Vec3::Y * girth * 0.9;
        let reach = girth * g.rng.between((3.0, 4.5));
        g.parts.push(Part { parent: Some(0), a: start, b: start + way * reach, ra: girth * 0.55, rb: girth * 0.15, order: 1, leaves: None, carried: None });
    }
    // What each part carries: its own foliage, and what its children carry. (A child is always after its parent.)
    let mut parts = g.parts;
    for i in (0..parts.len()).rev() {
        let own = parts[i].leaves.map(|(c, r)| (c - r, c + r));
        let all = match (own, parts[i].carried) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
        parts[i].carried = all;
        if let (Some(all), Some(parent)) = (all, parts[i].parent) {
            let p = &mut parts[parent as usize];
            p.carried = Some(p.carried.map_or(all, |c| (c.0.min(all.0), c.1.max(all.1))));
        }
    }
    Skeleton { parts, height }
}

impl Skeleton {
    /// What a ring with cells `cell` cm wide writes of the tree: the wood
    /// of the parts that are as thick as a cell, and the foliage: a
    /// twig's own where the twig is kept, and for every part left out
    /// under a part that is kept, all it carried as one mass. (A part is
    /// never thicker than the one it grows from: what is kept holds
    /// together down to the trunk.)
    pub fn shapes(&self, cell: f32) -> (Vec<Stick>, Vec<(Vec3, Vec3)>) {
        let kept = |p: &Part| p.ra >= cell * 0.5;
        let (mut sticks, mut foliage) = (Vec::new(), Vec::new());
        for p in &self.parts {
            if kept(p) {
                sticks.push(Stick { a: p.a, b: p.b, ra: p.ra, rb: p.rb, axis: axis_code(p.b - p.a) });
                foliage.extend(p.leaves);
            } else if p.parent.is_none_or(|parent| kept(&self.parts[parent as usize])) {
                foliage.extend(p.carried.map(|(lo, hi)| ((lo + hi) * 0.5, (hi - lo) * 0.5)));
            }
        }
        (sticks, foliage)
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
                assert!(tree.parts.len() > 50, "{species:?} has {} parts", tree.parts.len());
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
            let bounds = |cell: f32| {
                let (sticks, foliage) = tree.shapes(cell);
                let lo = foliage.iter().map(|(c, r)| *c - *r).fold(Vec3::MAX, Vec3::min);
                let hi = foliage.iter().map(|(c, r)| *c + *r).fold(Vec3::MIN, Vec3::max);
                (sticks.len(), foliage.len(), lo, hi)
            };
            let fine = bounds(1.0);
            let mut before = fine.0;
            for cell in [2.0, 4.0, 8.0, 16.0, 32.0] {
                let coarse = bounds(cell);
                assert!(coarse.0 <= before, "{species:?}: more wood at {cell} cm");
                before = coarse.0;
                // (All the foliage is still there, in fewer masses.)
                assert!(coarse.1 <= fine.1 && coarse.1 > 0 && (coarse.2 - fine.2).abs().max_element() < 1.0 && (coarse.3 - fine.3).abs().max_element() < 1.0, "{species:?} at {cell} cm: its foliage is not where it was");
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
