//! How a skeleton is grown, species by species.

use super::*;
use glam::Vec3;

pub(super) struct Rng(pub(super) u32);

impl Rng {
    /// From 0 to 1.
    pub(super) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub(super) fn between(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + (hi - lo) * self.next()
    }

    /// Any way, no longer than 1.
    pub(super) fn any_way(&mut self) -> Vec3 {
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
    /// For an oak's kind of crown.
    crown: Crown,
}

impl Growing {
    /// A limb of `order`, from `start` (a point of part `parent`'s axis) toward `dir`, with all it carries.
    fn limb(&mut self, order: usize, parent: Option<u32>, start: Vec3, dir: Vec3, length: f32, r0: f32) {
        let (pieces, rise, wander, sweep, tip) = {
            let h = &self.form.orders[order];
            (h.pieces, h.rise, h.wander, h.sweep, h.tip)
        };
        // (The side it sweeps to: across its way and level, the same all along it, so that it is one curve and not a wavering line. Any way across, it could be downward, and undid the rise.)
        let aside = if sweep == 0.0 { Vec3::ZERO } else { dir.cross(Vec3::Y).normalize_or(Vec3::X) * sweep * if self.rng.next() < 0.5 { 1.0 } else { -1.0 } * self.rng.between((0.5, 1.0)) };
        let (mut at, mut dir, mut last) = (start, dir, parent);
        let first = self.parts.len();
        for k in 0..pieces {
            dir = (dir + (Vec3::Y * rise + aside + self.rng.any_way() * wander) / pieces as f32).normalize();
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

/// What share of a limb's thickness each of the limbs it divides into takes, as a power of its share of the twigs: at 1 their diameters add up to the limb's, at 0.5 their sections do, which is about how wood divides; a little under, the two together are somewhat more wood than what they leave, as at a real fork, which is swollen (at 0.5, with what a limb thins along its length, a divided limb looked starved). (Karst had 0.42, and limbs that came out of a trunk nearly as thick as it; at 0.8 five limbs left a trunk each a quarter as thick as it, a pole ending in a broom.)
const SHARE: f32 = 0.44;

/// How far an oak's crown reaches sideways and how big its leaf masses are, of its height (Karst's).
const OAK_REACH: f32 = 0.64;
const OAK_PAD: f32 = 0.085;
/// The numbers of an oak's kind of crown (`Growing::oak`): a cherry's is grown the same way.
#[derive(Clone, Copy)]
struct Crown {
    /// How many places foliage is grown to on a full-grown tree, and the most great limbs.
    places: f32,
    limbs: usize,
    /// How big a leaf mass is, and how far the crown reaches sideways, of the height.
    pad: f32,
    pub(super) reach: f32,
    /// How high the first limb leaves, of the height, and at the least on a full-grown tree (cm).
    fork: (f32, f32),
    fork_least: f32,
    /// How far the trunk leans, in its own radius, and how far a limb's middle is pushed aside, of its length.
    lean: f32,
    pub(super) crook: f32,
    pub(super) roots: Roots,
}

/// (The first limb leaves over a walker's head: at 1.7 to 2.4 m the trunk was a stump under its limbs.)
const OAK: Crown = Crown { places: 30.0, limbs: 5, pad: OAK_PAD, reach: OAK_REACH, fork: (0.19, 0.26), fork_least: 380.0, lean: 0.25, crook: 0.2, roots: ROOTS_OAK };
/// A cherry, after the old ones of Japanese river banks: a dark trunk
/// that leans and divides low, at 1 to 2 m, into a few heavy limbs
/// that wind outward more than upward and fork again and again; a
/// crown wider than the tree is tall, of many small masses.
const CHERRY: Crown = Crown { places: 30.0, limbs: 5, pad: 0.062, reach: 0.82, fork: (0.13, 0.2), fork_least: 110.0, lean: 0.55, crook: 0.34, roots: ROOTS_CHERRY };
/// How far up the trunk one great limb of an oak leaves after another, of the tree's height, at the least.
const FORK_APART: f32 = 0.07;
/// How much a great limb begins the way the trunk was running (1: quite; the limbs further out: `ALONG`).
const FORK_ALONG: f32 = 0.9;
const ALONG: f32 = 0.5;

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

    /// The roots that show: each begins inside the foot as a ridge down
    /// the trunk's flank (Karst's), then runs out along the ground half
    /// buried, bending as it goes, and sinks into the soil; a long one
    /// divides on the way, in two unequal roots that part (`root`). How
    /// many, how long, how thick and how crooked is the species' own
    /// (`Roots`). No two of a tree are the same size, and they do not
    /// leave it at even angles.
    /// (They were Karst's: straight, of nearly one size, evenly round the
    /// foot, and the same for every species: a starfish.)
    fn roots(&mut self, girth: f32, habit: Roots, on: u32) {
        let count = self.rng.between(habit.count) as u32;
        let turn = self.rng.next() * std::f32::consts::TAU;
        for k in 0..count {
            let spin = turn + (k as f32 + self.rng.between((-0.42, 0.42))) * std::f32::consts::TAU / count as f32;
            let out = Vec3::new(spin.cos(), 0.0, spin.sin());
            let side = Vec3::new(-out.z, 0.0, out.x);
            let big = self.rng.between((0.5, 1.3));
            let (thick, reach) = (girth * habit.thick * (0.55 + 0.45 * big), girth * self.rng.between(habit.reach) * big);
            let start = out * girth * 0.45 + Vec3::Y * girth * habit.flare * self.rng.between((0.8, 1.3));
            // (Its middle at the ground's own height from the heel on: half of it shows. At 0.3 of its thickness over the ground, and 0.6 where it bent, a root lay on the soil.)
            let heel = out * girth * 1.15;
            let ridge = self.bent(Some(on), start, start.lerp(heel, 0.6) - out * girth * 0.1, heel, thick, thick, 2, ROOT);
            let run = (out + side * self.rng.between((-0.5, 0.5))).normalize();
            // (A small root does not divide as often as a great one.)
            let forks = if big < 0.8 { habit.forks.saturating_sub(1) } else { habit.forks };
            self.root(ridge, heel, thick, run, reach, forks, habit.crook);
        }
    }

    /// A root from `at`, the end of part `from`, along the ground toward
    /// `dir` for `len` cm, bending to one side by `crook` of its length;
    /// if it has `forks` left it divides half way, into one that goes on
    /// and a thinner, shorter one that leaves it at an angle.
    fn root(&mut self, from: u32, at: Vec3, thick: f32, dir: Vec3, len: f32, forks: u32, crook: f32) {
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        let swing = self.rng.between((-1.0, 1.0)) * crook;
        // (Where it is heading once round the bend: back across its first line.)
        let after = (dir - side * swing * self.rng.between((0.6, 1.4))).normalize();
        let over = at + dir * len * 0.25 + side * len * swing * 0.4;
        if forks == 0 {
            let end = at + dir * len * 0.5 + side * len * swing * 0.5 + after * len * 0.5 - Vec3::Y * thick * 1.5;
            self.bent(Some(from), at, over, end, thick, (thick * 0.2).max(1.5).min(thick), 4, ROOT);
            return;
        }
        // (And a little deeper at each fork.)
        let mid = at + dir * len * 0.45 + side * len * swing * 0.5 - Vec3::Y * thick * 0.15;
        let first = self.bent(Some(from), at, over, mid, thick, thick * 0.78, 3, ROOT);
        let part = self.rng.between((0.5, 0.95)) * if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
        let turned = |d: Vec3, by: f32| Vec3::new(d.x * by.cos() - d.z * by.sin(), 0.0, d.x * by.sin() + d.z * by.cos());
        // (Each nearly as long again as the root before them: at half that the ends of a root were a claw.)
        let (on, off) = (self.rng.between((0.75, 1.0)), self.rng.between((0.5, 0.85)));
        self.root(first, mid, thick * 0.78, turned(after, -part * 0.3), len * on, forks - 1, crook);
        self.root(first, mid, thick * 0.55, turned(after, part), len * off, forks - 1, crook);
    }

    /// An old field oak, as Karst grew it: a short massive trunk that
    /// divides low into a few great limbs; these fork again and again,
    /// crookedly, out to a dome wider than the tree is tall. The crown is
    /// grown backwards: first the places on the dome where foliage should
    /// be, then limbs that divide until each place has its own twig.
    fn oak(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let crown = self.crown;
        let fork_h = (height * self.rng.between(crown.fork)).max(crown.fork_least * age);
        let fork = Vec3::Y * fork_h;
        // The trunk: wider toward the soil, and not quite straight.
        let lean = self.around() * girth * crown.lean;
        // (A bell: wider and wider toward the soil.)
        let foot = self.bent(None, Vec3::ZERO - Vec3::Y * 20.0, Vec3::Y * girth * 0.7, Vec3::Y * girth * 1.6, girth * 1.4, girth * 1.02, 2, 0);
        // (To where its first limb leaves it; from there on see below.)
        let first_limb = fork * 0.68 + lean;
        // (Bent a little on its way, about a point between its two ends.
        // It was bent about a point six tenths of the way from the soil
        // to its end, which on a tree whose first limb is low is under
        // where it begins: its first piece ran 5 cm sideways, and wood
        // swells where a part turns from the one before (`blend`). That
        // made a barrel of the foot, with a shoulder round it.)
        let begins = Vec3::Y * girth * 1.6;
        let trunk = self.bent(Some(foot), begins, begins.lerp(first_limb, 0.5) - lean * 0.2, first_limb, girth * 1.02, girth * 0.9, 3, 0);
        if age > 0.45 {
            self.roots(girth, crown.roots, foot);
        }
        // The places on the dome, evenly spread (a spiral), from a little over the fork up to the top; and some more over the top, where the spiral leaves few.
        let n = ((crown.places * age.powf(1.5)) as usize).clamp(5, (crown.places * 1.27) as usize);
        let (rx, ry) = (height * crown.reach * (0.75 + 0.25 * age), height - fork_h);
        let turn = self.rng.next() * std::f32::consts::TAU;
        let squash = self.rng.between((0.85, 1.0));
        let mut ends: Vec<(f32, Vec3)> = (0..n + n / 4)
            .map(|i| {
                let top = i >= n;
                let az = turn + i as f32 * 2.399_963 + self.rng.between((-0.5, 0.5));
                let y = if top { self.rng.between((0.72, 0.98)) } else { 0.14 + 0.86 * (i as f32 + self.rng.next()) / n as f32 };
                let flat = (1.0 - y * y).max(0.0).sqrt() * if top { self.rng.between((0.25, 0.9)) } else { 1.0 };
                let k = self.rng.between((0.7, 1.0));
                (az.rem_euclid(std::f32::consts::TAU), fork + Vec3::new(az.cos() * flat * rx, y * ry * 0.96, az.sin() * flat * rx * squash) * k)
            })
            .collect();
        let n = ends.len();
        // The great limbs: each takes a sector of the dome.
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let limbs = ((n as f32 / 6.0).round() as usize).clamp(2, crown.limbs);
        let all: Vec<Vec3> = ends.iter().map(|e| e.1).collect();
        // They do not all leave the trunk at its top, which made a pole
        // ending in a broom: the lowest-reaching leave it lowest, one
        // after another, and the one that reaches highest is the trunk
        // going on. And the wood is conserved: where a limb leaves, its
        // section and that of the trunk above it add up to the trunk's
        // below (each has the share of its twigs), so the trunk steps in
        // as its limbs go and ends as thick as the limb it becomes. It
        // leans away from each limb a little, as a fork does.
        let middle = |s: &[Vec3]| s.iter().copied().sum::<Vec3>() / s.len() as f32;
        let mut sectors: Vec<Vec<Vec3>> = all.chunks(n.div_ceil(limbs)).map(|s| s.to_vec()).collect();
        sectors.sort_by(|a, b| middle(a).y.total_cmp(&middle(b).y));
        let count = sectors.len();
        let between = (fork_h * 0.95 - first_limb.y).max(girth) / (count - 1).max(1) as f32;
        let (mut on, mut at, mut r, mut left) = (trunk, first_limb, girth * 0.9, n);
        // (The way the trunk is running where the next limb leaves it.)
        let mut running = Vec3::Y;
        for (i, mut sector) in sectors.into_iter().enumerate() {
            let c = middle(&sector);
            let leader = i + 1 == count;
            let out = ((c - at) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(Vec3::X);
            let share = sector.len() as f32 / left as f32;
            let first = self.parts.len();
            // The body of the crown: one mass a limb, set back from the dome, that the masses at the twig ends stand out from as lumps.
            let body = (sector.len() >= 3).then(|| {
                let reach = sector.iter().map(|e| (*e - c).length()).fold(0.0, f32::max);
                (c.lerp(fork + Vec3::Y * ry * 0.5, 0.3), Vec3::new(reach * 0.42, (reach * 0.34).min(ry * 0.3), reach * 0.42))
            });
            if leader {
                self.oak_limb(on, at, r, &mut sector, height, running, 1, FORK_ALONG);
            } else {
                // A fork: the limb and the trunk above it both go on the
                // way the trunk was running, and bend apart from there,
                // the limb out and the trunk away from it, the more the
                // larger the limb. (The limb left at an angle and the
                // trunk went on nearly straight, all its limbs within
                // the last third of it: seen from under the tree, a
                // post with sticks set in its top.)
                self.oak_limb(on, at, r * share.powf(SHARE), &mut sector, height, running, 1, FORK_ALONG);
                let above = r * (1.0 - share).powf(SHARE);
                let rise = between.max(height * FORK_APART);
                let next = at + (Vec3::Y * 0.7 + running * 0.3 - out * 0.55 * share.sqrt()).normalize() * rise;
                let ctrl = at + running * rise * 0.5;
                // (Thinning from the one to the other over its length: no step where the limb left.)
                let last = self.bent(Some(on), at, ctrl, next, r, above, 3, 0);
                running = (next - ctrl).normalize_or(Vec3::Y);
                (on, at, r, left) = (last, next, above, left - sector.len());
            }
            self.parts[first].leaves = body;
        }
    }

    /// A bush, as Karst grew it: stems from one stub in the ground, each
    /// to its mass of leaves, in one of three habits: a rounded shrub, a
    /// low spreading one, and a taller one on bare leaning stems with two
    /// masses at the top of each.
    fn bush(&mut self, height: f32, habit: u32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 4.0, 4.0, 1, 0);
        let stems = match habit { 0 => (6.0, 10.0), 1 => (5.0, 9.0), _ => (4.0, 7.0) };
        for _ in 0..self.rng.between(stems) as u32 {
            if habit == 2 {
                let tall = height * 1.7;
                let top = self.around() * tall * self.rng.between((0.15, 0.45)) + Vec3::Y * tall * self.rng.between((0.65, 1.0));
                let elbow = top * 0.5 + self.around() * tall * 0.06;
                let stem = self.bent(Some(stub), Vec3::ZERO, elbow, top, 3.6, 2.6, 4, 2);
                for _ in 0..2 {
                    let rc = tall * self.rng.between((0.10, 0.17));
                    let c = top + self.around() * rc * 0.8 - Vec3::Y * rc * self.rng.between((0.0, 0.9));
                    let radii = Vec3::new(rc * self.rng.between((0.8, 1.3)), rc * self.rng.between((0.6, 0.9)), rc * self.rng.between((0.8, 1.3)));
                    let twig = self.bent(Some(stem), top, top.lerp(c, 0.5) + Vec3::Y * rc * 0.15, c, 2.2, 1.2, 2, 3);
                    self.parts[twig as usize].leaves = Some((c, radii));
                }
                continue;
            }
            let (rc, c, radii);
            if habit == 0 {
                rc = height * self.rng.between((0.17, 0.30));
                c = self.around() * height * self.rng.between((0.0, 0.45)) + Vec3::Y * self.rng.between((rc * 0.5, height * 0.75));
                radii = Vec3::new(rc * self.rng.between((0.8, 1.3)), rc * self.rng.between((0.6, 0.95)), rc * self.rng.between((0.8, 1.3)));
            } else {
                rc = height * self.rng.between((0.20, 0.34));
                c = self.around() * height * self.rng.between((0.1, 0.95)) + Vec3::Y * rc * self.rng.between((0.25, 0.6));
                radii = Vec3::new(rc * self.rng.between((0.9, 1.4)), rc * 0.5, rc * self.rng.between((0.9, 1.4)));
            }
            // (Out along the ground a little, then up into its mass.)
            let stem = self.bent(Some(stub), Vec3::ZERO, c * Vec3::new(0.6, 0.25, 0.6), c, 2.5, 1.2, 3, 3);
            self.parts[stem as usize].leaves = Some((c, radii));
        }
    }

    /// A fern: one to three tufts from one stub, each a short stalk
    /// into a mass that its fronds fill (`cards`).
    fn fern(&mut self, height: f32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 3.0, 3.0, 1, 0);
        for _ in 0..self.rng.between((1.0, 3.99)) as u32 {
            let c = self.around() * height * self.rng.between((0.0, 0.6)) + Vec3::Y * height * 0.5;
            let radii = Vec3::new(height * self.rng.between((0.6, 0.8)), height * 0.5, height * self.rng.between((0.6, 0.8)));
            let stalk = self.bent(Some(stub), Vec3::ZERO, c * Vec3::new(0.5, 0.1, 0.5), c - Vec3::Y * height * 0.35, 1.6, 1.2, 2, 3);
            self.parts[stalk as usize].leaves = Some((c, radii));
        }
    }

    /// A creeping juniper: stems from one stub that run out along the
    /// ground, three to five times as far as it is high, each under
    /// flat masses of needles: a mat.
    fn juniper(&mut self, height: f32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 4.0, 4.0, 1, 0);
        let stems = self.rng.between((7.0, 11.0)) as u32;
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.3, 0.3))) * std::f32::consts::TAU / stems as f32;
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            let len = height * self.rng.between((2.0, 4.0));
            let tip = out * len + Vec3::Y * height * self.rng.between((0.2, 0.45));
            let bend = self.around() * len * 0.15 + Vec3::Y * height * 0.12;
            let stem = self.bent(Some(stub), Vec3::ZERO, out * len * 0.5 + bend, tip, 3.0, 1.8, 4, 2);
            for k in 0..3 {
                let u = 0.3 + 0.7 * (k as f32 + self.rng.next()) / 3.0;
                let from = self.along(stem, 4, u);
                let rc = height * self.rng.between((0.55, 0.85));
                let c = from.1 + self.around() * rc * 0.5 + Vec3::Y * rc * 0.3;
                let radii = Vec3::new(rc * self.rng.between((1.0, 1.4)), rc * 0.45, rc * self.rng.between((1.0, 1.4)));
                self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * rc * 0.1, c, 2.0, c, radii);
            }
        }
    }

    /// The point `u` (0 to 1) of the way along the `pieces` parts that end with part `last` (`bent`): the part, the point, and how thick the wood is there.
    fn along(&self, last: u32, pieces: u32, u: f32) -> (u32, Vec3, f32) {
        let f = (u * pieces as f32).clamp(0.0, pieces as f32 - 1e-3);
        let id = last + 1 - pieces + f as u32;
        let part = &self.parts[id as usize];
        (id, part.a.lerp(part.b, f.fract()), part.ra + (part.rb - part.ra) * f.fract())
    }

    /// A twig from the point `on` of the wood, by `over`, to `to`, where it bears a mass of foliage of radii `radii` about `middle`.
    fn bearing(&mut self, on: (u32, Vec3, f32), over: Vec3, to: Vec3, thick: f32, middle: Vec3, radii: Vec3) {
        let thick = thick.min(on.2);
        let twig = self.bent(Some(on.0), on.1, over, to, thick, thick * 0.6, 2, 3);
        self.parts[twig as usize].leaves = Some((middle, radii));
    }

    /// A pine of the shore, as Karst grew it, after the red pines of
    /// Japanese gardens and coasts: a crooked trunk, bare for half its
    /// height; a few long boughs that leave nearly level and turn up at
    /// the end; and the needles in flat pads on top of them, like clouds.
    /// (A young one is straight, and clothed nearly to the ground.)
    fn pine(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let smooth = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let thick = |u: f32| (girth * (1.0 - 0.68 * u)).max(2.5);
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::ZERO, Vec3::Y * girth * 1.2, girth * 1.25, thick(0.0), 1, 0);
        // The trunk: four pieces, each off at its own slant, and bulging between.
        let (mut last, mut at, mut drift) = (foot, Vec3::Y * girth * 1.2, Vec3::ZERO);
        for k in 1..=4 {
            drift += self.around() * height * self.rng.between((0.02, 0.06)) * smooth(0.25, 0.8, age);
            let to = Vec3::Y * height * 0.86 * k as f32 / 4.0 + drift;
            let bulge = self.around() * height * 0.02;
            last = self.bent(Some(last), at, at.lerp(to, 0.5) + bulge, to, thick((k - 1) as f32 / 4.0), thick(k as f32 / 4.0), 3, 0);
            at = to;
        }
        let (trunk, top) = (last, at);
        self.roots(girth, ROOTS_PINE, foot);
        let w0 = height * 0.095;
        let pad = |g: &mut Growing, size: (f32, f32)| {
            let w = w0 * g.rng.between(size);
            Vec3::new(w * g.rng.between((1.15, 1.5)), w * g.rng.between((0.42, 0.55)), w * g.rng.between((1.15, 1.5)))
        };
        let n = ((self.rng.between((5.0, 9.0)).floor() * (0.5 + 0.5 * age)).round() as u32).max(5);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..n {
            let low = 0.48 - 0.30 * (1.0 - smooth(0.3, 0.75, age));
            let u = low + (0.95 - low) * (i as f32 + self.rng.next()) / n as f32;
            let on = self.along(trunk, 12, u);
            let az = turn + i as f32 * 2.399_963 + self.rng.between((-0.4, 0.4));
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            let len = height * self.rng.between((0.20, 0.34)) * (1.25 - u * 0.7);
            let mid = on.1 + out * len * 0.55 + Vec3::Y * len * self.rng.between((-0.08, 0.10));
            let tip = on.1 + out * len + Vec3::Y * len * self.rng.between((0.12, 0.28));
            let rb = (thick(u) * 0.5).max(3.0).min(on.2);
            let bough = self.bent(Some(on.0), on.1, mid, tip, rb, (rb * 0.6).max(2.6).min(rb), 3, 1);
            // The pad at its end, and smaller ones back along it and beside it.
            let radii = pad(self, (0.9, 1.25));
            self.parts[bough as usize].leaves = Some((tip + Vec3::Y * radii.y * 0.4, radii));
            for _ in 0..2 + (self.rng.next() * 2.0) as u32 {
                let v = self.rng.between((0.45, 0.95));
                let from = self.along(bough, 3, v);
                let side = Vec3::new(-out.z, 0.0, out.x) * self.rng.between((-1.0, 1.0)) * w0 * 1.3;
                let c = from.1 + side + Vec3::Y * w0 * self.rng.between((0.15, 0.6));
                let radii = pad(self, (0.6, 0.9));
                self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * w0 * 0.1, c, 3.2, c + Vec3::Y * radii.y * 0.4, radii);
            }
        }
        // The top: pads round the end of the trunk.
        let radii = pad(self, (1.2, 1.2));
        self.parts[trunk as usize].leaves = Some((top + Vec3::Y * (w0 * 0.3 + radii.y * 0.4), radii));
        for _ in 0..2 {
            let c = top + self.around() * w0 * self.rng.between((0.9, 1.5)) - Vec3::Y * w0 * self.rng.between((0.0, 0.5));
            let from = self.along(trunk, 12, 1.0 - (w0 * 0.6 / (height * 0.86)).min(0.25));
            let radii = pad(self, (0.65, 0.95));
            self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * w0 * 0.1, c, 3.2, c + Vec3::Y * radii.y * 0.4, radii);
        }
    }

    /// A birch, as Karst grew it: slender stems, often two or three from
    /// one foot, leaning apart and straightening as they rise, with no
    /// spreading roots; thin branches that leave the stem steeply upward
    /// and arch over, longest half way up; and light foliage hanging
    /// from them, so that the crown is a narrow, airy oval.
    fn birch(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let pick = self.rng.next();
        let stems = if age < 0.5 || pick < 0.5 { 1 } else if pick < 0.8 { 2 } else { 3 };
        // (One foot for them all, a little swollen.)
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::ZERO, Vec3::Y * girth * 1.4, girth * 1.22, girth * 1.22, 1, 0);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.2, 0.2))) * std::f32::consts::TAU / stems as f32;
            let d = Vec3::new(az.cos(), 0.0, az.sin());
            let splay = if stems == 1 { self.rng.between((0.0, 0.07)) } else { self.rng.between((0.10, 0.22)) };
            let h = height * if i == 0 { 1.0 } else { self.rng.between((0.75, 0.95)) };
            let r = girth * if stems == 1 { 1.0 } else { 0.8 } * h / height;
            let base = d * if stems == 1 { 0.0 } else { r * 0.7 };
            let top = base + d * h * splay * 0.6 + Vec3::Y * h + self.around() * h * 0.03;
            let ctrl = base + d * h * splay * 0.9 + Vec3::Y * h * 0.45;
            let thick = |u: f32| (r * (1.0 - 0.9 * u)).max(2.2);
            let stem = self.bent(Some(foot), base, ctrl, top, thick(0.0), thick(1.0), 7, 0);
            // Branches, spiralling up the stem from a third of the way.
            let nb = ((16.0 * age.powf(0.7)) as u32).max(6);
            for k in 0..nb {
                let u = 0.32 + 0.66 * (k as f32 + self.rng.next()) / nb as f32;
                let on = self.along(stem, 7, u);
                let a = k as f32 * 2.399_963 + self.rng.next();
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                // (Longest about half way up: a narrow oval crown.)
                let shape = (1.0 - ((u - 0.5) / 0.55).powi(2)).max(0.25);
                let len = height * 0.17 * shape * self.rng.between((0.7, 1.1));
                // It leaves the way the stem is running, bends out and up
                // in one arch, a little to one side, and its end hangs:
                // six parts, thinning all the way. (It was two straight
                // parts with an elbow between them, at one angle for
                // every branch.)
                let piece = self.parts[on.0 as usize];
                let up = (piece.b - piece.a).normalize_or(Vec3::Y);
                let side = Vec3::new(-out.z, 0.0, out.x) * self.rng.between((-0.3, 0.3));
                let rise = self.rng.between((0.3, 0.6));
                let crest = on.1 + (out * 0.6 + side + Vec3::Y * rise) * len;
                let end = on.1 + (out * (1.0 + self.rng.between((-0.1, 0.15))) + side * 1.6) * len + Vec3::Y * len * (rise - self.rng.between((0.15, 0.4)));
                let rb = (on.2 * 0.4).max(2.3).min(on.2);
                let mid = (rb * 0.75).max(2.2).min(rb);
                let arch = self.bent(Some(on.0), on.1, on.1 + up * len * 0.3 + out * len * 0.12, crest, rb, mid, 3, 1);
                let heading = (crest - (on.1 + up * len * 0.3 + out * len * 0.12)).normalize_or(out);
                let branch = self.bent(Some(arch), crest, crest + heading * (end - crest).length() * 0.5, end, mid, (mid * 0.6).max(1.6).min(mid), 3, 1);
                for v in [0.5, 0.78, 1.0] {
                    let w = height * 0.034 * shape.sqrt() * self.rng.between((0.8, 1.25));
                    let radii = Vec3::new(w * self.rng.between((1.0, 1.3)), w * self.rng.between((1.5, 2.1)), w * self.rng.between((1.0, 1.3)));
                    let from = self.along(branch, 6, v);
                    let c = from.1 - Vec3::Y * radii.y * 0.55 + self.around() * w * 0.3;
                    // (A twig that hangs to the middle of its mass.)
                    self.bearing(from, from.1.lerp(c, 0.5) + out * w * 0.2, c, 1.0, c, radii);
                }
            }
            // And the top of the stem.
            let w = height * 0.034;
            let from = self.along(stem, 7, 1.0);
            let aside = self.around() * w * 0.2;
            self.bearing(from, top - Vec3::Y * w * 0.3 + aside, top - Vec3::Y * w * 0.6, 1.0, top - Vec3::Y * w * 0.6, Vec3::new(w, w * 1.7, w));
        }
    }

    /// A Japanese maple: a short trunk that gives off three to five
    /// crooked stems near the ground, one after another, which spread
    /// wider than the tree is tall and end nearly level; the leaves in
    /// wide flat pads on and beside them, in layers with air between.
    ///
    /// Its wood is joined as an oak's (`oak`, `oak_limb`): the foot is a
    /// bell; a stem and the trunk above it both go on the way the trunk
    /// was running and bend apart from there, and their sections add up
    /// to the trunk's below; a stem thins evenly to its tip; and a twig
    /// leaves the way its stem is running and bends aside to its pad.
    /// (The stems all left one point at their own angles, each of one
    /// thickness to its knee, and the twigs were straight sticks set on
    /// them: elbows everywhere.)
    fn maple(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::Y * girth * 0.7, Vec3::Y * girth * 1.6, girth * 1.4, girth * 1.02, 2, 0);
        let fork_h = height * self.rng.between((0.16, 0.26));
        let lean = self.around() * girth;
        let begins = Vec3::Y * girth * 1.6;
        let first = Vec3::Y * fork_h.max(girth * 2.2) + lean;
        let trunk = self.bent(Some(foot), begins, begins.lerp(first, 0.5) - lean * 0.2, first, girth * 1.02, girth * 0.9, 2, 0);
        if age > 0.45 {
            self.roots(girth, ROOTS_MAPLE, foot);
        }
        let w0 = height * 0.15;
        let pad = |g: &mut Growing, size: (f32, f32)| {
            let w = w0 * g.rng.between(size);
            Vec3::new(w * g.rng.between((1.1, 1.5)), w * g.rng.between((0.26, 0.36)), w * g.rng.between((1.1, 1.5)))
        };
        let stems = ((self.rng.between((3.0, 6.0)).floor() * (0.6 + 0.4 * age)).round() as u32).max(3);
        let turn = self.rng.next() * std::f32::consts::TAU;
        let (mut on, mut at, mut r, mut running) = (trunk, first, girth * 0.9, (first - begins).normalize_or(Vec3::Y));
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.3, 0.3))) * std::f32::consts::TAU / stems as f32;
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            // (Each stem to its own layer: the first to leave the lowest, at 0.45 of the height, the last, which is the trunk going on, to the top.)
            let layer = fork_h + (height - fork_h) * (0.45 + 0.55 * i as f32 / (stems - 1) as f32);
            let reach = height * self.rng.between((0.5, 0.8)) * (1.25 - 0.5 * (layer - fork_h) / (height - fork_h));
            let share = 1.0 / (stems - i) as f32;
            let thick = r * share.powf(SHARE);
            let tip = Vec3::new(at.x, layer, at.z) + out * reach;
            let knee = at + out * reach * 0.4 + Vec3::Y * (layer - at.y) * 0.85 + self.around() * reach * 0.12;
            // (It leaves the way the trunk is running, and thins all the way: to 0.62 at its knee, to a twig at its tip.)
            let span = (knee - at).length();
            let mid = (thick * 0.62).max(2.6).min(thick);
            let rising = self.bent(Some(on), at, at + running * span * 0.5, knee, thick, mid, 4, 1);
            let heading = (knee - (at + running * span * 0.5)).normalize_or(out);
            let crook = self.around() * reach * 0.1 + Vec3::Y * reach * 0.06;
            let level_ctrl = (knee + heading * (tip - knee).length() * 0.4).lerp(knee.lerp(tip, 0.5) + crook, 0.5);
            let level = self.bent(Some(rising), knee, level_ctrl, tip, mid, (mid * 0.3).max(1.4).min(mid), 4, 1);
            let radii = pad(self, (0.9, 1.2));
            self.parts[level as usize].leaves = Some((tip + Vec3::Y * radii.y * 0.4, radii));
            for k in 0..4 {
                let u = (k as f32 + self.rng.next()) / 4.0 * 0.9;
                let from = self.along(level, 4, u);
                let piece = self.parts[from.0 as usize];
                let way = (piece.b - piece.a).normalize_or(out);
                let side = Vec3::new(-way.z, 0.0, way.x).normalize_or(Vec3::X) * if k % 2 == 0 { 1.0 } else { -1.0 };
                let far = w0 * self.rng.between((0.7, 1.6));
                let c = from.1 + side * far + way * far * 0.5 + Vec3::Y * w0 * self.rng.between((0.05, 0.3));
                let radii = pad(self, (0.7, 1.0));
                // (Half as thick as the stem there, at the most, thinning to its end; out along the stem first.)
                let twig = (from.2 * 0.5f32.powf(SHARE)).max(1.4).min(from.2);
                let end = self.bent(Some(from.0), from.1, from.1 + way * far * 0.6 + Vec3::Y * w0 * 0.05, c, twig, (twig * 0.4).max(1.0), 3, 3);
                self.parts[end as usize].leaves = Some((c + Vec3::Y * radii.y * 0.4, radii));
            }
            if i + 1 < stems {
                // The trunk above the stem: thinner by the stem's share, leaning away from it.
                let above = r * (1.0 - share).powf(SHARE);
                let rise = (height * 0.05).max(girth * 1.5);
                let next = at + (Vec3::Y * 0.7 + running * 0.3 - out * 0.55 * share.sqrt()).normalize() * rise;
                let ctrl = at + running * rise * 0.5;
                let last = self.bent(Some(on), at, ctrl, next, r, above, 3, 0);
                running = (next - ctrl).normalize_or(Vec3::Y);
                (on, at, r) = (last, next, above);
            }
        }
    }

    /// One limb of an oak and all it carries: it runs part of the way
    /// toward the places it must reach, with a kink, then divides in two.
    /// It leaves the way the wood it grows from was running (`heading`)
    /// and bends into its own.
    #[allow(clippy::too_many_arguments)]
    fn oak_limb(&mut self, parent: u32, from: Vec3, r: f32, ends: &mut [Vec3], height: f32, heading: Vec3, order: u8, along: f32) {
        let n = ends.len();
        let centre = ends.iter().copied().sum::<Vec3>() / n as f32;
        // Wood other than the trunk gives off one branch at a time: the
        // places it must reach are divided in two, along the way they are
        // most spread, and the limb goes on toward the larger share of
        // them while the smaller leaves it as a side branch. (It forked
        // evenly toward the middle of them all, both halves turning away
        // as hard: a bare crown of Ys, and at its tips of aerials.)
        let far = ends.iter().copied().max_by(|a, b| (*a - centre).length_squared().total_cmp(&(*b - centre).length_squared())).unwrap();
        let axis = (far - centre).normalize_or(Vec3::X);
        ends.sort_by(|a, b| a.dot(axis).total_cmp(&b.dot(axis)));
        let cut = if n <= 3 { 1 } else { ((n as f32 * self.rng.between((0.3, 0.45))) as usize).clamp(1, n - 1) };
        // (Of two or three, it is the one furthest out of the way that leaves as the side branch.)
        if n > 1 && (centre - ends[0]).length_squared() < (centre - ends[n - 1]).length_squared() && n <= 3 {
            ends.reverse();
        }
        let main = ends[cut.min(n - 1)..].iter().copied().sum::<Vec3>() / (n - cut.min(n - 1)) as f32;
        // (It divides before the nearest of the places it must reach: run past one, the limb to it turned back on itself, a hairpin.)
        let toward = (centre.lerp(main, 0.6) - from).normalize_or(heading);
        let nearest = ends.iter().map(|e| (*e - from).dot(toward)).fold(f32::MAX, f32::min);
        let part_way = ((centre - from).length() * self.rng.between((0.3, 0.45))).min(nearest * 0.75).max((centre - from).length() * 0.15);
        // (A limb to one place stops short of it, and forks there: below.)
        let to = if n == 1 { from.lerp(centre, self.rng.between((0.45, 0.6))) } else { from + toward * part_way };
        let run = to - from;
        // Crooked: its middle is pushed aside and a little upward, so that limbs arch.
        let aside = run.cross(self.rng.any_way()).normalize_or_zero();
        let bend = from.lerp(to, self.rng.between((0.4, 0.6))) + aside * run.length() * self.crown.crook + Vec3::Y * run.length() * 0.09;
        let ctrl = bend.lerp(from + heading * run.length() * 0.5, along);
        let r_end = r * 0.94;
        // (Even the thinnest is bent, in two parts: a straight stick set at an angle is what an aerial is made of.)
        let pieces = if r > 10.0 { 5 } else if r > 4.0 { 3 } else { 2 };
        let last = self.bent(Some(parent), from, ctrl, to, r, r_end, pieces, order);
        let heading = (to - ctrl).normalize_or(heading);
        if n == 1 {
            // A limb's end: it always forks once more, into two twigs
            // that thin to their tips, the one going on to the place it
            // was to reach and the other aside; and one time in two one
            // of them gives off a third. Each ends in a mass of leaves, of
            // sizes that differ, so that the dome's outline is lumpy and
            // no two ends alike. (The limb ran to the place at its full
            // thickness and stopped: a blunt end, with small twigs set
            // along its side.)
            let rp = height * self.crown.pad * self.rng.between((0.6, 1.2));
            let pad = |g: &mut Growing, k: f32| Vec3::new(rp * k * g.rng.between((0.85, 1.4)), rp * k * g.rng.between((0.5, 0.85)), rp * k * g.rng.between((0.85, 1.4)));
            let side = heading.cross(Vec3::Y).normalize_or(Vec3::X) * if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
            let reach = (centre - to).length();
            // (Two of a wood's sections make up the one they leave: `SHARE`.)
            let twig = (r_end * 0.5f32.powf(SHARE)).max(1.5).min(r_end);
            let mut twigs = [(0, Vec3::ZERO); 2];
            for (k, grown) in twigs.iter_mut().enumerate() {
                let end = if k == 0 { centre } else { to + (heading * 0.8 + side * 0.65 + Vec3::Y * self.rng.between((-0.2, 0.3))).normalize() * reach * self.rng.between((0.7, 1.1)) };
                let size = if k == 0 { 1.0 } else { self.rng.between((0.45, 0.8)) };
                let middle = to.lerp(end, 0.5) + heading * reach * 0.12 + Vec3::Y * reach * 0.06;
                let tip = self.bent(Some(last), to, middle, end, twig, (twig * 0.35).max(1.0), 2, 3);
                self.parts[tip as usize].leaves = Some((end + Vec3::Y * rp * size * 0.3, pad(self, size)));
                *grown = (tip, (end - middle).normalize_or(heading));
            }
            if self.rng.next() < 0.5 {
                // (From the middle of one of the two, to the side the other is not on.)
                let which = (self.rng.next() * 2.0) as usize;
                let (tip, way) = twigs[which];
                let (on, start, thick) = (tip - 1, self.parts[tip as usize].a, self.parts[tip as usize].ra);
                let out = side * if which == 0 { -0.65 } else { 0.65 };
                let end = start + (way * 0.8 + out + Vec3::Y * self.rng.between((-0.2, 0.3))).normalize() * reach * self.rng.between((0.45, 0.75));
                let size = self.rng.between((0.35, 0.65));
                let middle = start.lerp(end, 0.5) + way * reach * 0.08 + Vec3::Y * reach * 0.04;
                let third = (thick * 0.5f32.powf(SHARE)).max(1.2).min(thick);
                let tip = self.bent(Some(on), start, middle, end, third, (third * 0.5).max(1.0), 2, 3);
                self.parts[tip as usize].leaves = Some((end + Vec3::Y * rp * size * 0.3, pad(self, size)));
            }
            return;
        }
        let (side, on) = ends.split_at_mut(cut);
        // The side branch, then the limb going on: of the same order, since it is the same limb.
        let thick = |share: usize| (r_end * (share as f32 / n as f32).powf(SHARE)).max(3.0).min(r_end);
        let (r_side, r_on) = (thick(side.len()), thick(on.len()));
        self.oak_limb(last, to, r_side, side, height, heading, (order + 1).min(3), ALONG);
        self.oak_limb(last, to, r_on, on, height, heading, order, ALONG);
    }
}

/// The tree of this species that `seed` gives, at `age` (0 to 1, full grown).
pub fn grow(species: Species, seed: u32, age: f32) -> Skeleton {
    let mut g = Growing { form: form(species), rng: Rng(seed.wrapping_mul(0x9E37_79B9) | 1), age: age.clamp(0.05, 1.0), parts: Vec::new(), crown: if species == Species::Cherry { CHERRY } else { OAK } };
    for _ in 0..4 {
        g.rng.next();
    }
    let height = g.rng.between(g.form.height) * (0.2 + 0.8 * g.age);
    // (An old tree is stouter for its height than a young one.)
    let girth = height * g.form.girth * (0.6 + 0.4 * g.age);
    match species {
        Species::Oak | Species::Cherry => g.oak(height, girth),
        Species::Bush => g.bush(height, seed % 3),
        Species::Juniper => g.juniper(height),
        Species::Fern => g.fern(height),
        Species::Pine => g.pine(height, girth),
        Species::Birch => g.birch(height, girth),
        Species::Maple => g.maple(height, girth),
        Species::Fir | Species::TallOak | Species::Ginkgo => {
            let lean = (Vec3::Y + g.rng.any_way() * g.form.orders[0].wander * 0.3).normalize();
            g.limb(0, None, Vec3::ZERO, lean, height, girth);
            let roots = g.form.roots;
            g.roots(girth, roots, 0);
        }
    }
    let masses: Vec<(Vec3, Vec3)> = g.parts.iter().filter_map(|p| p.leaves).collect();
    let foliage = Foliage::new(masses, seed);
    let sideways = |p: Vec3| p.x.abs().max(p.z.abs());
    let wood = g.parts.iter().map(|p| sideways(p.a).max(sideways(p.b)) + p.ra.max(p.rb)).fold(0.0, f32::max);
    let spread = foliage.bounds().map_or(wood, |(lo, hi)| wood.max(sideways(lo)).max(sideways(hi)));
    Skeleton { foliage, parts: g.parts, height, spread, girth, leaf: species.leaf(), bark: species.bark(), cards: std::sync::OnceLock::new(), turns: Default::default(), cuts: Cuts::default(), grain: Vec::new() }
}
