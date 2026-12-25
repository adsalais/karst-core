//! A tree as its skeleton: its parts, the wood round them, and what is
//! left of it when it is cut.

use super::*;
use glam::{DVec3, Vec3};
use std::sync::Arc;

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
    /// 0 the trunk, 1 a bough, 2 a branch, 3 a twig, `ROOT` a root.
    pub order: u8,
    /// The mass of foliage it carries, if any: its middle and how far it reaches each way.
    pub leaves: Option<(Vec3, Vec3)>,
}

impl Part {
    /// Roughly how far a place is from its wood, negative inside.
    fn away(&self, p: Vec3) -> f32 {
        let along = self.b - self.a;
        let t = ((p - self.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
        (p - self.a - along * t).length() - (self.ra + (self.rb - self.ra) * t)
    }
}

/// What a root's `order` is.
pub const ROOT: u8 = 4;

pub struct Skeleton {
    pub parts: Vec<Part>,
    pub height: f32,
    /// How far from its foot any of it gets along x or z (cm): its
    /// wood with its thickness, and its foliage. More than its height
    /// for a juniper, a bush or a maple.
    pub spread: f32,
    /// How thick its trunk is at the foot (its radius, cm).
    pub girth: f32,
    pub foliage: Foliage,
    /// What its foliage is made of: `terrain::LEAVES`, a birch's or a ginkgo's, or `terrain::NEEDLES`.
    pub leaf: u8,
    /// What its bark is (a material).
    pub bark: u8,
    /// Its leaf cards, made when first asked for (`cards`).
    pub(super) cards: std::sync::OnceLock<Vec<Card>>,
    /// By how much each part turns from the one it grows from (the sine), worked out when first asked for (`sticks`).
    pub(super) turns: std::sync::OnceLock<Vec<f32>>,
    /// Where it was cut, if it is what a cut left of a tree (`of`).
    pub(super) cuts: Cuts,
    /// The way each part's bark runs (`axis_code`), if it is what
    /// became of another tree: as that tree has it (`grain`). Worked out
    /// again from the parts that are left, or as they lie, it was another
    /// for some, and their bark changed when the tree was cut.
    pub(super) grain: Vec<u8>,
}

/// Where a tree was cut (felled.rs): what is left of it is its parts
/// less this. A part is round at its ends, for the next to join it:
/// one sawn through ended in half a ball as wide as the trunk, on the
/// stump and under the piece that fell. And the holes that cut it are
/// the piece's own, wherever it goes: they were the land's alone, and a
/// falling trunk was drawn whole where it had been dug.
#[derive(Clone, Default)]
pub(super) struct Cuts {
    /// The holes: the middle and the radius of each (cm).
    pub(super) holes: Vec<(Vec3, f32)>,
    /// The ends that are sawn flat: of which part, where, and the way out of the wood.
    pub(super) ends: Vec<(u32, Vec3, Vec3)>,
}

/// What was cut off a stick: see `Cuts`.
#[derive(Default)]
pub struct Cut {
    pub(super) holes: Vec<(Vec3, f32)>,
    pub(super) ends: Vec<(Vec3, Vec3)>,
}

/// The wood round a part, as a ring writes it.
pub struct Stick {
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// The part's direction, as the wood's cells keep it.
    pub axis: u8,
    /// What its bark is (a material).
    pub bark: u8,
    /// How far round where it meets the wood written before it the two run into each other (cm): nothing along a limb, most where one leaves another at a wide angle.
    pub blend: f32,
    pub cut: Option<Arc<Cut>>,
}

impl Stick {
    /// Roughly how far `p` is from the wood's surface, negative inside.
    // (Inline: `wood::wood` asks it for each point, from another file. As a call,
    // the two took 200 G cycles of a winter wood's load, and 97 G so: 9.6 to
    // 11.1 s to load it, not 11.6 to 13.5 s.)
    #[inline]
    pub fn distance(&self, p: Vec3) -> f32 {
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        let round = (p - self.a - ab * t).length() - (self.ra + (self.rb - self.ra) * t);
        self.cut.as_ref().map_or(round, |cut| cut.distance(p).max(round))
    }
}

impl Cut {
    /// How far `p` is into what was cut away, negative where it is wood still.
    fn distance(&self, p: Vec3) -> f32 {
        let holes = self.holes.iter().map(|&(at, r)| r - (p - at).length());
        self.ends.iter().map(|&(at, out)| (p - at).dot(out)).chain(holes).fold(f32::MIN, f32::max)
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
pub fn axis_of(code: u8) -> Vec3 {
    let (u, v) = (((code - 1) % 16) as f32 / AXIS_STEPS.0 * 2.0 - 1.0, (code / 16) as f32 / AXIS_STEPS.1 * 2.0 - 1.0);
    let (x, z) = ((u + v) * 0.5, (u - v) * 0.5);
    Vec3::new(x, (1.0 - x.abs() - z.abs()).max(0.0), z).normalize()
}

impl Skeleton {

    /// The wood a ring with cells `cell` cm wide writes. A stick thinner
    /// than three quarters of a cell does not always hold a point of the
    /// ring's lattice, and is meshed in pieces or not at all: a bare
    /// crown lost its twigs ring by ring, and what was left of them was
    /// dotted lines. So the parts down to half that are kept and written
    /// that thick, at most twice their own thickness; thinner ones are
    /// under a pixel where the ring is drawn, and are left out. (A part
    /// is never thicker than the one it grows from: what is kept holds
    /// together down to the trunk.)
    #[cfg(test)]
    pub fn wood(&self, cell: f32) -> Vec<Stick> {
        self.sticks(cell, Wood::All, None, |p, _| p)
    }

    /// Its wood where it stands, its foot at `foot`, on ground `ground`
    /// (x, z) high: as `wood`, moved there, with the roots laid on the
    /// ground as Karst laid them. A root keeps its height over the
    /// ground under it, not over the tree's foot: on a slope it ran
    /// level, into the hill on one side and through the air on the
    /// other. It takes to the ground from where it comes out of the
    /// trunk to its heel, and climbs no more than two trunks' thickness.
    ///
    /// `turn`: turned so many quarters of a turn about its foot
    /// (`turned`); `which`: all of its wood, or its roots alone, or
    /// all but its roots (`Wood`). `within`: of that only what counts
    /// in a column of land from 0 to so far along x and z.
    pub fn wood_on(&self, cell: f32, foot: Vec3, ground: impl Fn(f32, f32) -> f32, turn: u8, which: Wood, within: Option<f32>) -> Vec<Stick> {
        self.sticks(cell, which, within, |p, root| {
            let p = turned(p, turn);
            let out = ((p.x.hypot(p.z) / self.girth - 0.3) / 0.85).clamp(0.0, 1.0);
            // (`exact`: the same wood whichever column's corner `foot` is from.)
            let p = crate::world::terrain::exact(p);
            if !root || out == 0.0 {
                return p + foot;
            }
            p + foot + Vec3::Y * (ground(foot.x + p.x, foot.z + p.z) - foot.y).min(self.girth * 2.0) * out
        })
    }

    /// The sticks of `wood`, each end where `place` puts it (the end, and whether it is a root's: which moves it up or down alone).
    fn sticks(&self, cell: f32, which: Wood, within: Option<f32>, place: impl Fn(Vec3, bool) -> Vec3) -> Vec<Stick> {
        let ends = |p: &Part| (place(p.a, p.order == ROOT), place(p.b, p.order == ROOT));
        let way = |p: &Part| {
            let (a, b) = ends(p);
            (b - a).normalize_or_zero()
        };
        // (By how much a part turns from the one it grows from.)
        let turn = |p: &Part| p.parent.map_or(0.0, |parent| way(p).cross(way(&self.parts[parent as usize])).length());
        let least = cell * 0.75;
        let blend = |p: &Part, turn: f32| p.ra.max(least) * BLEND * turn;
        let mut wanted: Vec<usize> = (0..self.parts.len())
            .filter(|&i| {
                let p = &self.parts[i];
                p.ra >= least * 0.5 && match which {
                    Wood::All => true,
                    Wood::Roots => p.order == ROOT,
                    Wood::Trunk => p.order != ROOT,
                }
            })
            .collect();
        // What counts in the column alone, before any more is worked out
        // of a part. A stick is written as far as it swells where it
        // joins another, `blend`, and is known two cells further still:
        // a column that left it out for being past its plain thickness
        // tore the joint along the chunks' sides. (First as far as the
        // thickest would swell at the most, where the ground under a
        // root is not asked for.
        //
        // The bark and the swelling were worked out of every part of
        // every tree near by for each column, which holds a few twigs
        // of them: for the 841 columns made again for a hole in an oak
        // in a thick wood, 7.1 s of the threads' time, 1.0 s so.)
        if let Some(far) = within {
            let counts = |i: usize, most: f32| {
                let p = &self.parts[i];
                let (a, b, out) = (place(p.a, false), place(p.b, false), p.ra.max(least) + crate::world::land::FILLET * most + 3.0 * cell);
                let (lo, hi) = (a.min(b) - out, a.max(b) + out);
                hi.x >= 0.0 && lo.x <= far && hi.z >= 0.0 && lo.z <= far
            };
            let swells = which != Wood::Trunk;
            // (Not the trunk at its foot: a juniper's limbs are thicker.)
            let thickest = wanted.iter().map(|&i| self.parts[i].ra).fold(least, f32::max);
            wanted.retain(|&i| counts(i, if swells { thickest * BLEND } else { 0.0 }));
            if wanted.is_empty() {
                return Vec::new();
            }
            if swells {
                let turns = self.turns.get_or_init(|| {
                    let way = |p: &Part| (p.b - p.a).normalize_or_zero();
                    self.parts.iter().map(|p| p.parent.map_or(0.0, |parent| way(p).cross(way(&self.parts[parent as usize])).length())).collect()
                });
                let all = self.parts.iter().zip(turns).filter(|(p, _)| p.ra >= least * 0.5 && (p.order == ROOT || which == Wood::All));
                let most = all.map(|(p, &t)| blend(p, if p.order == ROOT { turn(p) } else { t })).fold(0.0, f32::max);
                wanted.retain(|&i| counts(i, most));
            }
        }
        // The way each part's bark runs: its parent's, while it runs
        // within SAME_BARK of that, and else its own. A limb is made of
        // short straight parts, each turned a little from the last, and
        // the bark is laid by that way (materials.wgsl): with a way to
        // each part, the pattern jumped at every one of them, along an
        // edge that each ring cuts with its own triangles, so that a
        // fork's bark changed as one walked up to it.
        //
        // (Only of the parts that are wanted, and those they grow from.
        // A far ring keeps a trunk or nothing at all of a tree, and
        // going through all its parts for that, their ends put in
        // their places, was 31 s of the threads' work in a load where
        // the cells are 2.56 m wide, 0.6 s now.)
        let mut bark = vec![0u8; self.parts.len()];
        let mut up = Vec::new();
        for &i in &wanted {
            let mut at = Some(i);
            while let Some(k) = at.filter(|&k| bark[k] == 0) {
                up.push(k);
                at = self.parts[k].parent.map(|parent| parent as usize);
            }
            while let Some(k) = up.pop() {
                let p = &self.parts[k];
                // (A root's by how it lies on the ground.)
                if p.order != ROOT && let Some(&code) = self.grain.get(k) {
                    bark[k] = code;
                    continue;
                }
                let kept = p.parent.map(|parent| bark[parent as usize]).filter(|&code| axis_of(code).dot(way(p)).abs() > SAME_BARK);
                bark[k] = kept.unwrap_or_else(|| axis_code(way(p)));
            }
        }
        wanted
            .into_iter()
            .map(|i| {
                let (p, axis) = (&self.parts[i], bark[i]);
                let (a, b) = ends(p);
                // (A birch is white where its wood is stout; its twigs are dark, as Karst's.)
                let bark = if self.bark == crate::world::terrain::BIRCH && p.ra < BIRCH_WHITE { crate::world::terrain::BARK } else { self.bark };
                // (A baked tree's trunk and limbs do not swell where they join. They are in the octrees for the rays alone, and what
                // is seen of them, the tubes of bake.rs, does not: the swelling, some cm on a trunk, held the tube inside
                // it, and the rays to the sun started in the wood. The sunlit side of every trunk near by was in the dark.)
                // (What was cut off it. Such a part does not swell: it would, over the edge of the hole.)
                let cut = self.is_cut(i).then(|| {
                    let holes = self.cuts.holes.iter().filter(|&&(at, r)| p.away(at) < r + 3.0 * cell && 2.0 * r >= cell).map(|&(at, r)| (place(at, false), r)).collect();
                    let ends = self.cuts.ends.iter().filter(|end| end.0 == i as u32).map(|&(_, at, out)| (place(at, false), place(at + out * 64.0, false) - place(at, false))).map(|(at, out)| (at, out.normalize())).collect();
                    Arc::new(Cut { holes, ends })
                });
                Stick { a, b, ra: p.ra.max(least), rb: p.rb.max(least), axis, bark, blend: if which == Wood::Trunk || cut.is_some() { 0.0 } else { blend(p, turn(p)) }, cut }
            })
            .collect()
    }
}

/// How far into the ground a tree stands (cm), `girth` thick at its foot: a little, for the slope. Its trunk's foot is level.
pub fn sunk(girth: f32) -> f32 {
    girth.min(20.0)
}

/// The thinnest wood of a birch that is white (its radius, cm).
const BIRCH_WHITE: f32 = 3.6;

/// A part's bark runs its parent's way while the cosine of the angle between them is over this (25 degrees).
const SAME_BARK: f32 = 0.906;

/// How far a part runs into the wood it leaves, of its radius, where it leaves it squarely.
const BLEND: f32 = 1.6;

impl Skeleton {
    /// The tree turned `turn` quarters of a turn about the upright
    /// through its foot (`turned`): its wood, its masses of foliage
    /// and its leaf cards, which are the same cards turned. For a
    /// baked tree that the land makes itself, once it has been dug
    /// into or built on (`Standing::own`): as it stood.
    pub(super) fn turned(&self, turn: u8) -> Skeleton {
        let mass = |(middle, reach): (Vec3, Vec3)| (turned(middle, turn), turned(reach, turn).abs());
        let parts = self.parts.iter().map(|p| Part { a: turned(p.a, turn), b: turned(p.b, turn), leaves: p.leaves.map(mass), ..*p }).collect();
        let foliage = Foliage { turn, ..Foliage::new(self.foliage.masses.iter().copied().map(mass).collect(), self.foliage.seed) };
        let cards: Vec<Card> = self.cards().iter().map(|c| Card { foot: turned(c.foot, turn), along: turned(c.along, turn), across: turned(c.across, turn), normal: turned(c.normal, turn), ..*c }).collect();
        // (As the shader turns it, `axis_turned` in mesh.wgsl.)
        let grain = self.grain().into_iter().map(|code| axis_code(turned(axis_of(code), turn))).collect();
        Skeleton { parts, foliage, cards: cards.into(), height: self.height, spread: self.spread, girth: self.girth, leaf: self.leaf, bark: self.bark, turns: Default::default(), cuts: Cuts::default(), grain }
    }

    /// The way each part's bark runs: its parent's, while it runs within `SAME_BARK` of that, and else its own (see `sticks`).
    fn grain(&self) -> Vec<u8> {
        if !self.grain.is_empty() {
            return self.grain.clone();
        }
        let mut grain: Vec<u8> = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            let way = (p.b - p.a).normalize_or_zero();
            // (A part comes after the one it grows from.)
            let kept = p.parent.map(|parent| grain[parent as usize]).filter(|&code| axis_of(code).dot(way).abs() > SAME_BARK);
            grain.push(kept.unwrap_or_else(|| axis_code(way)));
        }
        grain
    }

    /// Stretches of its parts as a tree of their own (felled.rs): each
    /// (part, from, to), from and to as shares of the part's length,
    /// the parts in the order they grew. With the masses of foliage and
    /// the leaf cards that grow on them: where along its part a mass's
    /// middle or a card's foot is says which stretch has it. A stretch
    /// grows from the one of its parent's part where it starts, if that
    /// is one of them and it was not cut off there. `holes`: those that cut it (`Cuts`).
    /// `leafy`: with its leaf cards, 5 MB of an oak; without, it has none.
    pub fn of(&self, stretches: &[(u32, f32, f32)], holes: &[(Vec3, f32)], leafy: bool) -> Skeleton {
        let share = |part: &Part, p: Vec3| {
            let along = part.b - part.a;
            ((p - part.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0)
        };
        // (Of each part of the tree: its stretches here, and their numbers in the new tree.)
        let mut made: std::collections::HashMap<u32, Vec<(f32, f32, u32)>> = std::collections::HashMap::new();
        let mut parts = Vec::with_capacity(stretches.len());
        let (all_grain, mut grain) = (self.grain(), Vec::with_capacity(stretches.len()));
        // (The parts that are here from their start; and of each part, the one that goes on from its end.)
        let started: std::collections::HashSet<u32> = stretches.iter().filter(|s| s.1 == 0.0).map(|s| s.0).collect();
        let mut goes_on = std::collections::HashMap::new();
        for (i, p) in self.parts.iter().enumerate() {
            if let Some(parent) = p.parent.filter(|&parent| self.parts[parent as usize].order == p.order && self.parts[parent as usize].b.distance(p.a) < 0.05 * p.ra.max(0.5)) {
                goes_on.entry(parent).or_insert(i as u32);
            }
        }
        let mut ends = Vec::new();
        for &(id, from, to) in stretches {
            let part = &self.parts[id as usize];
            let (at, radius) = (|t: f32| part.a + (part.b - part.a) * t, |t: f32| part.ra + (part.rb - part.ra) * t);
            let parent = part.parent.filter(|_| from == 0.0).and_then(|parent| {
                let on = share(&self.parts[parent as usize], part.a);
                made.get(&parent)?.iter().find(|(a, b, _)| (*a..=*b).contains(&on)).map(|made| made.2)
            });
            let leaves = part.leaves.filter(|(middle, _)| (from..=to).contains(&share(part, *middle)));
            let (along, new) = ((part.b - part.a).normalize_or(Vec3::Y), parts.len() as u32);
            if from > 0.0 || (parent.is_none() && part.parent.is_some() && part.order != ROOT) {
                ends.push((new, at(from), -along));
            }
            if to < 1.0 || goes_on.get(&id).is_some_and(|next| !started.contains(next)) {
                ends.push((new, at(to), along));
            }
            made.entry(id).or_default().push((from, to, parts.len() as u32));
            parts.push(Part { parent, a: at(from), b: at(to), ra: radius(from), rb: radius(to), order: part.order, leaves });
            grain.push(all_grain[id as usize]);
        }
        let all = if leafy { self.cards() } else { &[] };
        let cards: Vec<Card> = all.iter().filter_map(|c| {
            let on = share(&self.parts[c.part as usize], c.foot);
            let new = made.get(&c.part)?.iter().find(|(a, b, _)| (*a..=*b).contains(&on))?.2;
            Some(Card { part: new, ..*c })
        }).collect();
        let foliage = Foliage { turn: self.foliage.turn, ..Foliage::new(parts.iter().filter_map(|p| p.leaves).collect(), self.foliage.seed) };
        let holes = holes.iter().copied().filter(|&(at, r)| parts.iter().any(|p: &Part| p.away(at) < r)).collect();
        // (As thick at the foot as the whole tree: its roots are laid on the ground by that, `wood_on`. By the thickest part
        // left, every root of a stump moved a little when the tree was cut, and only the chunks near the cut were made
        // again: there were holes in the roots along the chunks' sides, white dots with the sky in them.)
        Skeleton { girth: self.girth, grain, ..Skeleton::from_parts(parts, foliage, cards, self.leaf, self.bark, Cuts { holes, ends }) }
    }

    /// The tree turned by `rot` about its foot, then moved by `shift`
    /// (cm): a piece that has come to lie (felled.rs). Its masses of
    /// foliage are turned with it. (Each was made an upright one, as wide
    /// as the turned one's box: an oak of 224 m3 of foliage had 692 lying,
    /// and went dark as it came to rest.)
    pub fn posed(&self, rot: glam::Quat, shift: Vec3) -> Skeleton {
        let (at, turn) = (|p: Vec3| rot * p + shift, glam::Mat3::from_quat(rot));
        let laid = Some((turn, shift));
        let mass = |(middle, radii): (Vec3, Vec3)| (at(middle), upright(&laid, radii));
        let parts = self.parts.iter().map(|p| Part { a: at(p.a), b: at(p.b), leaves: p.leaves.map(mass), ..*p }).collect();
        let cards = self.cards().iter().map(|c| Card { foot: at(c.foot), along: rot * c.along, across: rot * c.across, normal: rot * c.normal, ..*c }).collect();
        let foliage = Foliage::laid(self.foliage.masses.iter().map(|&(middle, radii)| (at(middle), radii)).collect(), self.foliage.seed, self.foliage.turn, laid);
        let cuts = Cuts { holes: self.cuts.holes.iter().map(|&(p, r)| (at(p), r)).collect(), ends: self.cuts.ends.iter().map(|&(part, p, out)| (part, at(p), rot * out)).collect() };
        // (Its bark runs the way it grew: that is where its look is laid, `terrain::framed`.)
        Skeleton { grain: self.grain(), ..Skeleton::from_parts(parts, foliage, cards, self.leaf, self.bark, cuts) }
    }

    /// Whether anything was cut off part `i`.
    pub fn is_cut(&self, i: usize) -> bool {
        self.cuts.ends.iter().any(|end| end.0 == i as u32) || self.cuts.holes.iter().any(|&(at, r)| self.parts[i].away(at) < r)
    }

    /// Its parts that something was cut off, alone and without foliage; none if there are none.
    pub fn cut_parts(&self) -> Option<Skeleton> {
        let which: Vec<usize> = (0..self.parts.len()).filter(|&i| self.parts[i].order != ROOT && self.is_cut(i)).collect();
        let new = |part: u32| which.iter().position(|&i| i == part as usize).map(|new| new as u32);
        let ends = self.cuts.ends.iter().filter_map(|&(part, at, out)| Some((new(part)?, at, out))).collect();
        let parts: Vec<Part> = which.iter().map(|&i| Part { parent: None, leaves: None, ..self.parts[i] }).collect();
        let all = self.grain();
        let grain = which.iter().map(|&i| all[i]).collect();
        (!parts.is_empty()).then(|| Skeleton { grain, ..Skeleton::from_parts(parts, Foliage::new(Vec::new(), self.foliage.seed), Vec::new(), self.leaf, self.bark, Cuts { holes: self.cuts.holes.clone(), ends }) })
    }

    /// Places in the wood of part `i`, all through it, that no hole has: what is left of it, and how much of it that is.
    pub fn left(&self, i: usize) -> (Vec<Vec3>, f32) {
        const ALONG: usize = 12;
        const ROUND: usize = 12;
        let p = &self.parts[i];
        let way = (p.b - p.a).normalize_or(Vec3::Y);
        let side = way.any_orthonormal_vector();
        let other = way.cross(side);
        let (mut left, mut much, mut all) = (Vec::new(), 0.0, 0.0);
        for k in 0..=ALONG {
            let t = k as f32 / ALONG as f32;
            let (middle, r) = (p.a.lerp(p.b, t), p.ra + (p.rb - p.ra) * t);
            // (Each ring for the wood nearer to it than to the others.)
            for (share, wood) in [(0.3, 0.25), (0.7, 0.45), (1.0, 0.3)] {
                for n in 0..ROUND {
                    let (sin, cos) = (n as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
                    let at = middle + (side * cos + other * sin) * r * share;
                    all += wood;
                    if self.cuts.holes.iter().all(|&(hole, r)| hole.distance(at) > r) {
                        left.push(at);
                        much += wood;
                    }
                }
            }
        }
        (left, much / all)
    }

    /// A tree of these parts, foliage and cards: how tall, wide and
    /// thick it is worked out from them (`grow`), from its foot.
    fn from_parts(parts: Vec<Part>, foliage: Foliage, cards: Vec<Card>, leaf: u8, bark: u8, cuts: Cuts) -> Skeleton {
        let sideways = |p: Vec3| p.x.abs().max(p.z.abs());
        let wood = parts.iter().map(|p| sideways(p.a).max(sideways(p.b)) + p.ra.max(p.rb)).fold(0.0, f32::max);
        let spread = foliage.bounds().map_or(wood, |(lo, hi)| wood.max(sideways(lo)).max(sideways(hi)));
        let top = parts.iter().map(|p| p.a.y.max(p.b.y) + p.ra.max(p.rb)).fold(0.0, f32::max);
        let height = foliage.bounds().map_or(top, |(_, hi)| top.max(hi.y));
        let girth = parts.iter().map(|p| p.ra).fold(0.0, f32::max);
        Skeleton { parts, height, spread, girth, foliage, leaf, bark, cards: cards.into(), turns: Default::default(), cuts, grain: Vec::new() }
    }

    /// The chunks of ring `l` that the tree is in, its foot at `foot`
    /// (cm): where its wood is, and in the rings that hold them its
    /// masses of foliage, with the chunks whose meshes join theirs; and
    /// those its leaf cards' feet are in (`land::Column::cards`).
    pub fn chunks(&self, foot: DVec3, l: usize) -> Vec<[i32; 3]> {
        let (cell, size, out) = (crate::world::rings::cell(l) as f32, crate::world::rings::chunk_size(l), crate::gpu::mesh::meshed(l) as f64);
        let mut found = std::collections::HashSet::new();
        let mut add = |(from, to): (glam::IVec3, glam::IVec3)| {
            for cz in from.z..=to.z {
                for cy in from.y..=to.y {
                    found.extend((from.x..=to.x).map(|cx| [cx, cy, cz]));
                }
            }
        };
        let chunk = |p: Vec3, out: f64| ((foot + p.as_dvec3() + out) / size as f64).floor().as_ivec3();
        let joined = |lo: Vec3, hi: Vec3| (chunk(lo, -out), chunk(hi, out) + 1);
        // (And as far as it swells where it leaves another: the roots too that leave the trunk, which swell by the trunk only once
        // that is the land's. They are laid on the ground, `wood_on`: up to two trunks' thickness from where they grew.)
        let way = |p: &Part| (p.b - p.a).normalize_or_zero();
        for p in self.parts.iter().filter(|p| p.ra.max(p.rb) >= cell * 0.375) {
            let from = p.parent.map(|parent| &self.parts[parent as usize]);
            if p.order == ROOT && from.is_none_or(|from| from.order == ROOT) {
                continue;
            }
            let out = Vec3::splat(p.ra + from.map_or(0.0, |from| p.ra * BLEND * way(p).cross(way(from)).length()));
            let laid = if p.order == ROOT { Vec3::Y * 2.0 * self.girth } else { Vec3::ZERO };
            add(joined(p.a.min(p.b) - out - laid, p.a.max(p.b) + out));
        }
        for (c, shown) in self.cards().iter().filter_map(|c| Some((c, c.in_ring(cell)?))) {
            // (A hair either way: the column adds these up from its own corner.)
            let at = crate::world::terrain::exact(c.foot).with_y(shown.foot.y);
            add((chunk(at, -0.02), chunk(at, 0.02)));
        }
        if cell >= FOLIAGE_CELL {
            let further = Foliage::reach(cell);
            self.foliage.masses.iter().for_each(|(middle, reach)| add({ let reach = upright(&self.foliage.laid, *reach); joined(*middle - reach - further, *middle + reach + further) }));
        }
        found.into_iter().collect()
    }

    /// Whether the change `edit` reaches the tree, its foot at `foot`
    /// (cm) and turned `turn` quarters: any of its wood above the
    /// ground, or the box of one of its masses of foliage.
    pub fn reached(&self, foot: DVec3, turn: u8, edit: &crate::world::edits::Edit) -> bool {
        // (The edit's middle as the tree has it, not turned.)
        let at = turned((edit.at.as_dvec3() - foot).as_vec3(), 4 - turn % 4);
        let wood = self.parts.iter().filter(|p| p.order != ROOT).any(|p| {
            let along = p.b - p.a;
            let t = ((at - p.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
            edit.distance(p.a + along * t - at) <= p.ra + (p.rb - p.ra) * t
        });
        wood || self.foliage.masses.iter().any(|(middle, reach)| { let reach = upright(&self.foliage.laid, *reach); edit.distance(at.clamp(*middle - reach, *middle + reach) - at) <= 0.0 })
    }
}
