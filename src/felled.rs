//! Trees that have been cut: what of each still stands, and what has
//! come away from it.
//!
//! A tree is its skeleton (trees.rs), and each part of it starts on the
//! part it grows from. When the holes dug go right through a part, it is
//! in stretches, and what no longer holds to the ground through the
//! parts it grows from comes away: a *piece*, a set of stretches with
//! the foliage and the leaf cards they bear. Where a part was cut
//! through, the stretch between the two sides is no one's: what the
//! holes left of it, a sliver of bark, is not drawn.
//!
//! Each tree that has been cut has a record here, found by where it
//! stands, that is never changed once made (a change makes a new one):
//! the land asks for it on every thread, for every tree, and asking
//! takes no lock for long. A piece is lying (where it grew, until it
//! falls, then where it came to rest), on its way down (fall.rs moves
//! and draws it; the land leaves it out), or gone.
//!
//! (Karst's, `felled.rs`, told the pieces apart by which of its sticks
//! touched which: a tree here knows what each part grows from.)

use crate::edits::{Edit, Shape};
use crate::trees::{ROOT, Skeleton, Standing};
use glam::{DVec3, Quat, Vec3};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

/// Wood and foliage, kg in a cubic cm: 700 and 4 kg in a cubic metre,
/// a mass of foliage being mostly air (Karst's).
pub const WOOD: f32 = 700e-6;
pub const FOLIAGE: f32 = 4e-6;
/// What comes away weighing less than this (kg) does not fall: twigs and their leaves (Karst's).
pub const LEAST: f32 = 3.0;

/// A stretch of one of a tree's parts: from `from` to `to` of its length.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stretch {
    pub part: u32,
    pub from: f32,
    pub to: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// At rest where `pose` puts it: the land makes it there.
    Lying,
    /// On its way down: fall.rs has it, and the land leaves it out.
    Moving,
    /// No longer anywhere.
    Gone,
}

/// Where a piece is against where it grew: turned by `rot` about the
/// tree's foot, then moved by `shift` (cm).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub rot: Quat,
    pub shift: Vec3,
}

impl Pose {
    pub const GROWN: Pose = Pose { rot: Quat::IDENTITY, shift: Vec3::ZERO };
}

#[derive(Clone)]
pub struct Piece {
    pub state: State,
    pub pose: Pose,
    /// kg.
    pub mass: f32,
    /// What it is, as it grew (from the tree's foot).
    pub grown: Arc<Skeleton>,
    /// And where it lies, if it does (from the tree's foot), with the box that is in.
    /// And the number of the next change by hand when it came to lie there (`edits::next`): only those from then on are made in it. 0 where it grew.
    lying: Option<(Arc<Skeleton>, Vec3, Vec3, u64)>,
}

/// What is known of one tree that has been cut.
pub struct Record {
    pub tree: Standing,
    /// What still stands (`Skeleton::of`), and its stretches.
    pub standing: Arc<Skeleton>,
    held: Vec<Stretch>,
    pub pieces: Vec<Piece>,
}

/// A tree's record is found by where its foot is, to the cm.
type Key = (i64, i64);

fn key(tree: &Standing) -> Key {
    (tree.x.round() as i64, tree.z.round() as i64)
}

static ALL: LazyLock<RwLock<HashMap<Key, Arc<Record>>>> = LazyLock::new(Default::default);
static ANY: AtomicBool = AtomicBool::new(false);

/// Has any tree been cut? (Asked for every tree the land makes: nearly always none has.)
pub fn any() -> bool {
    ANY.load(Ordering::Relaxed)
}

/// Forgets every tree that was cut: a new game. (Its trunks lay on in the next one.)
pub fn erase() {
    ALL.write().unwrap().clear();
    ANY.store(false, Ordering::Relaxed);
}

/// The record of a tree, if it has been cut.
pub fn of(tree: &Standing) -> Option<Arc<Record>> {
    if !any() {
        return None;
    }
    ALL.read().unwrap().get(&key(tree)).cloned()
}

fn keep(record: Record) -> Arc<Record> {
    let record = Arc::new(record);
    ALL.write().unwrap().insert(key(&record.tree), record.clone());
    ANY.store(true, Ordering::Relaxed);
    record
}

/// What still stands of a tree, if it has been cut: for the land, which makes that of it.
pub fn standing(tree: &Standing) -> Option<Arc<Skeleton>> {
    of(tree).map(|record| record.standing.clone())
}

/// The pieces that lie in the box from (x0, z0) to (x1, z1) (cm), with
/// all of them they reach of it: each as it lies, from the foot of the
/// tree it came from, that foot, and from which change by hand on they are made in it.
pub fn lying((x0, z0): (f64, f64), (x1, z1): (f64, f64)) -> Vec<(Arc<Skeleton>, DVec3, u64)> {
    if !any() {
        return Vec::new();
    }
    let all = ALL.read().unwrap();
    let mut found = Vec::new();
    for record in all.values() {
        let foot = record.tree.foot();
        for (tree, lo, hi, since) in record.pieces.iter().filter(|piece| piece.state == State::Lying).filter_map(|piece| piece.lying.as_ref()) {
            let (lo, hi) = (foot + lo.as_dvec3(), foot + hi.as_dvec3());
            if hi.x >= x0 && lo.x <= x1 && hi.z >= z0 && lo.z <= z1 {
                found.push((tree.clone(), foot, *since));
            }
        }
    }
    found
}

/// Sets where a piece of a tree is, and whether it lies there: as
/// `lying`, which is the piece so posed (`Skeleton::posed`).
pub fn set(tree: &Standing, k: usize, state: State, pose: Pose, lying: Option<Arc<Skeleton>>) {
    let Some(old) = of(tree) else { return };
    let mut pieces = old.pieces.clone();
    let piece = &mut pieces[k];
    (piece.state, piece.pose) = (state, pose);
    piece.lying = (state == State::Lying).then(|| {
        let tree = lying.unwrap_or_else(|| Arc::new(piece.grown.posed(pose.rot, pose.shift)));
        let (lo, hi) = reach(&tree);
        (tree, lo, hi, crate::edits::next())
    });
    keep(Record { tree: old.tree, standing: old.standing.clone(), held: old.held.clone(), pieces });
}

/// The box all of a tree is in (cm, from its foot): its wood and its foliage.
pub fn reach(tree: &Skeleton) -> (Vec3, Vec3) {
    let wood = tree.parts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.a.min(p.b) - p.ra.max(p.rb)), hi.max(p.a.max(p.b) + p.ra.max(p.rb))));
    tree.foliage.bounds().map_or(wood, |(lo, hi)| (wood.0.min(lo), wood.1.max(hi)))
}

/// Looks at a tree after a hole was dug that reaches it: what of it no
/// longer holds to the ground comes away, as pieces that lie for now
/// where they grew; those too slight to fall are gone. Returns the
/// numbers of the pieces that are to fall, and of those that are gone.
pub fn cut(tree: &Standing) -> (Vec<usize>, Vec<usize>) {
    let whole = tree.as_it_stands();
    let old = of(tree);
    let foot = tree.foot();
    let (lo, hi) = reach(&whole);
    let edits = crate::edits::reaching((foot + lo.as_dvec3()).floor().as_ivec3(), (foot + hi.as_dvec3()).ceil().as_ivec3(), 1);
    if !edits.iter().any(|edit| edit.material.is_none()) {
        return Default::default();
    }
    // (The changes with their middles as the tree has them: from its foot.)
    let edits: Vec<(Vec3, Edit)> = edits.into_iter().map(|edit| ((edit.at.as_dvec3() - foot).as_vec3(), edit)).collect();
    // The wood there was before: what stood, or the whole tree.
    let before: Vec<Stretch> = old.as_ref().map_or_else(|| (0..whole.parts.len() as u32).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect(), |record| record.held.clone());
    let left = wood_left(&whole, &before, &edits);
    let (held, loose) = holding(&whole, &left, &edits);
    if loose.is_empty() {
        return Default::default();
    }
    let holes: Vec<(Vec3, f32)> = edits.iter().filter(|(_, edit)| edit.material.is_none() && edit.shape == Shape::Ball).map(|&(at, edit)| (at, edit.size)).collect();
    let mut pieces = old.as_ref().map_or_else(Vec::new, |record| record.pieces.clone());
    let (mut falling, mut gone) = (Vec::new(), Vec::new());
    for stretches in loose {
        let grown = Arc::new(whole.of(&stretches.iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes));
        let mass = weight(&grown);
        let state = if mass < LEAST { State::Gone } else { State::Lying };
        if state == State::Lying { falling.push(pieces.len()) } else { gone.push(pieces.len()) }
        let lying = (state == State::Lying).then(|| {
            let (lo, hi) = reach(&grown);
            (grown.clone(), lo, hi, 0)
        });
        pieces.push(Piece { state, pose: Pose::GROWN, mass, grown, lying });
    }
    let standing = Arc::new(whole.of(&held.iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes));
    keep(Record { tree: *tree, standing, held, pieces });
    (falling, gone)
}

/// What a tree weighs (kg): its wood, and its foliage.
pub fn weight(tree: &Skeleton) -> f32 {
    let wood: f32 = tree.parts.iter().enumerate().map(|(i, p)| std::f32::consts::PI * (0.5 * (p.ra + p.rb)).powi(2) * (p.b - p.a).length() * WOOD * if tree.is_cut(i) { tree.left(i).1 } else { 1.0 }).sum();
    let leaves: f32 = tree.parts.iter().filter_map(|p| p.leaves).map(|(_, r)| 4.0 / 3.0 * std::f32::consts::PI * r.x * r.y * r.z * FOLIAGE).sum();
    wood + leaves
}

/// Whether a place (cm, from the tree's foot) has been dug away: the last of the changes that has it says.
fn dug(edits: &[(Vec3, Edit)], p: Vec3) -> bool {
    edits.iter().rev().find(|(at, edit)| edit.distance(p - *at) <= 0.0).is_some_and(|(_, edit)| edit.material.is_none())
}

/// The stretches of `before` that are still wood once `edits` are made:
/// less where they are cut through, which is where nothing is left of
/// a part's section, its axis and the rings of points round it all dug
/// away (Karst's `cuts`). A root is not cut.
pub(crate) fn wood_left(tree: &Skeleton, before: &[Stretch], edits: &[(Vec3, Edit)]) -> Vec<Stretch> {
    let mut left = Vec::with_capacity(before.len());
    for stretch in before {
        let part = &tree.parts[stretch.part as usize];
        let (lo, hi) = (part.a.min(part.b) - part.ra.max(part.rb), part.a.max(part.b) + part.ra.max(part.rb));
        let near: Vec<(Vec3, Edit)> = edits.iter().copied().filter(|(at, edit)| edit.distance(at.clamp(lo, hi) - *at) <= 0.0).collect();
        if part.order == ROOT || !near.iter().any(|(_, edit)| edit.material.is_none()) {
            left.push(*stretch);
            continue;
        }
        let along = part.b - part.a;
        let length = along.length();
        let side = along.cross(if along.y.abs() < 0.9 * length { Vec3::Y } else { Vec3::X }).normalize();
        let other = along.normalize().cross(side);
        let through = |t: f32| {
            let middle = part.a + along * t;
            let radius = part.ra + (part.rb - part.ra) * t;
            let rings: &[(f32, usize)] = if radius > 10.0 { &[(0.9, 12), (0.5, 6)] } else if radius > 3.0 { &[(0.85, 8)] } else { &[] };
            dug(&near, middle) && rings.iter().all(|&(share, points)| (0..points).all(|k| {
                let a = k as f32 / points as f32 * std::f32::consts::TAU;
                dug(&near, middle + (side * a.cos() + other * a.sin()) * radius * share)
            }))
        };
        // (Every 2 cm along it, as Karst's.)
        let steps = ((length * (stretch.to - stretch.from) / 2.0).ceil() as usize).clamp(1, 400);
        let mut wood = None;
        for k in 0..steps {
            let (a, b) = (stretch.from + (stretch.to - stretch.from) * k as f32 / steps as f32, stretch.from + (stretch.to - stretch.from) * (k + 1) as f32 / steps as f32);
            match (through((a + b) / 2.0), wood) {
                (true, Some(from)) => {
                    left.push(Stretch { part: stretch.part, from, to: a });
                    wood = None;
                }
                (false, None) => wood = Some(a),
                _ => {}
            }
        }
        if let Some(from) = wood {
            left.push(Stretch { part: stretch.part, from, to: stretch.to });
        }
    }
    left
}

/// Which of the stretches `left` hold to the ground, and the others in
/// sets that hold together. A stretch holds to the one of its parent's
/// part where it starts, unless it was cut off there or that place is
/// dug away; and the foot of the trunk and the roots hold to the ground.
pub(crate) fn holding(tree: &Skeleton, left: &[Stretch], edits: &[(Vec3, Edit)]) -> (Vec<Stretch>, Vec<Vec<Stretch>>) {
    fn find(set: &mut [usize], mut i: usize) -> usize {
        while set[i] != i {
            set[i] = set[set[i]];
            i = set[i];
        }
        i
    }
    let mut of_part: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, stretch) in left.iter().enumerate() {
        of_part.entry(stretch.part).or_default().push(i);
    }
    let mut set: Vec<usize> = (0..left.len()).collect();
    let mut grounded = vec![false; left.len()];
    for (i, stretch) in left.iter().enumerate() {
        let part = &tree.parts[stretch.part as usize];
        if part.order == ROOT || (part.parent.is_none() && stretch.from == 0.0) {
            grounded[i] = true;
            continue;
        }
        let Some(parent) = part.parent.filter(|_| stretch.from == 0.0 && !dug(edits, part.a)) else { continue };
        let on = &tree.parts[parent as usize];
        let along = on.b - on.a;
        let share = ((part.a - on.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let Some(&j) = of_part.get(&parent).and_then(|stretches| stretches.iter().find(|&&j| (left[j].from..=left[j].to).contains(&share))) else { continue };
        let (a, b) = (find(&mut set, i), find(&mut set, j));
        set[a] = b;
    }
    let mut held_sets = vec![false; left.len()];
    for i in 0..left.len() {
        if grounded[i] {
            let root = find(&mut set, i);
            held_sets[root] = true;
        }
    }
    let (mut held, mut loose): (Vec<Stretch>, HashMap<usize, Vec<Stretch>>) = (Vec::new(), HashMap::new());
    for (i, stretch) in left.iter().enumerate() {
        let root = find(&mut set, i);
        if held_sets[root] { held.push(*stretch) } else { loose.entry(root).or_default().push(*stretch) }
    }
    // (In the order of their first part: the same cut gives the same pieces.)
    let mut loose: Vec<Vec<Stretch>> = loose.into_values().collect();
    loose.sort_by_key(|stretches| stretches[0].part);
    (held, loose)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trees::Species;

    fn oak() -> Standing {
        Standing { species: Species::Oak, seed: 1, stage: 3, x: 0.0, y: 0.0, z: 0.0, turn: 0, own: true }
    }

    /// A hole through the trunk a metre up takes all above it away as
    /// one piece, more than twice what stands; a notch in its side
    /// takes nothing; nothing of the wood is lost but what the hole
    /// went through.
    #[test]
    fn a_trunk_cut_through_comes_away_and_a_notch_does_not() {
        let tree = oak().as_it_stands();
        let all: Vec<Stretch> = (0..tree.parts.len() as u32).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect();
        // (The trunk's part a metre up, and its axis there.)
        let trunk = tree.parts.iter().find(|p| p.order == 0 && p.a.y <= 100.0 && p.b.y > 100.0).unwrap();
        let high = trunk.a + (trunk.b - trunk.a) * ((100.0 - trunk.a.y) / (trunk.b.y - trunk.a.y));
        let hole = |at: Vec3, size: f32| vec![(at, Edit { at: at.as_ivec3(), size, shape: Shape::Ball, material: None })];
        // (Beside the trunk, half into it.)
        let notch = hole(high + Vec3::X * trunk.ra, trunk.ra * 0.8);
        let (held, loose) = holding(&tree, &wood_left(&tree, &all, &notch), &notch);
        assert!(loose.is_empty() && held.len() == all.len(), "a notch took {} pieces away", loose.len());
        let through = hole(high, trunk.ra * 1.5);
        let (held, loose) = holding(&tree, &wood_left(&tree, &all, &through), &through);
        assert_eq!(loose.len(), 1, "{} pieces came away", loose.len());
        let holes = [(high, trunk.ra * 1.5)];
        let piece = tree.of(&loose[0].iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes);
        let standing = tree.of(&held.iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes);
        let (fell, stood, all) = (weight(&piece), weight(&standing), weight(&tree));
        // (Its roots lie on the ground by how thick the tree is: worked out from what is left of it, they moved when it was cut.)
        assert!(piece.girth == tree.girth && standing.girth == tree.girth);
        // (An old oak's stump and roots are a quarter of it: 7.4 t of 28.7.)
        assert!(fell > 2.0 * stood, "the piece is {fell} kg, what stands {stood}");
        // (The wood lost is what was in the hole, the trunk's and that of the roots and boughs that start in it, counted here a cell of a 60th of each part at a time.)
        let lost = all - fell - stood;
        let mut dug = [0.0; 2];
        for p in &tree.parts {
            const N: i32 = 60;
            let (way, r) = (p.b - p.a, 0.5 * (p.ra + p.rb));
            let side = way.normalize_or(Vec3::Y).any_orthonormal_vector();
            let other = way.normalize_or(Vec3::Y).cross(side);
            let cell = way.length() / N as f32 * (2.0 * r / N as f32).powi(2) * WOOD;
            let at = |k: i32| (k as f32 + 0.5) / N as f32;
            for (i, j, k) in (0..N).flat_map(|i| (0..N).flat_map(move |j| (0..N).map(move |k| (i, j, k)))) {
                let (x, y) = (2.0 * at(i) - 1.0, 2.0 * at(j) - 1.0);
                if x * x + y * y <= 1.0 && high.distance(p.a + way * at(k) + (side * x + other * y) * r) <= trunk.ra * 1.5 {
                    dug[(p.order != 0) as usize] += cell;
                }
            }
        }
        assert!((lost - dug[0] - dug[1]).abs() < 0.1 * (dug[0] + dug[1]), "{lost} kg lost, {} in the hole", dug[0] + dug[1]);
        // (The piece has the crown's foliage and leaf cards; what stands has none.)
        assert!(piece.foliage.bounds().is_some() && !piece.cards().is_empty() && standing.cards().is_empty());
    }
}
