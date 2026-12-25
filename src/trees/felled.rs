//! Trees that have been cut: what of each still stands, and what has
//! come away from it.
//!
//! A tree is its skeleton (skeleton.rs), and each part of it starts on the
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
//! falls, then where it came to rest), on its way down (falling.rs moves
//! and draws it; the land leaves it out), or gone.
//!
//! A piece that lies holds to nothing: it has no roots, and lies on
//! what is under it. A hole that goes through it leaves two pieces or
//! more, each lying where it was (`dig`), and falling.rs says which of
//! them, and of those that lay on it, do not stay there.
//!
//! A record is kept in the save as it changes, and read again by place as
//! the land round it is made, as the changes by hand are (`edits`): the
//! stretches of wood and the holes of each piece, and where it lies. What
//! that looks like is worked out when it is asked for (`shape_of`), and
//! no more than `SHAPES` are in the memory: an oak that lies is 100 000
//! leaf cards. One that was falling when the game was left falls again
//! (`left_falling`).
//!
//! (Karst's, `felled.rs`, told the pieces apart by which of its sticks
//! touched which: a tree here knows what each part grows from.)

use crate::world::edits::{Edit, Shape};
use crate::store;
use crate::trees::{ROOT, Skeleton, Species, Standing};
use glam::{DVec3, Quat, Vec3};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock, Weak};
use std::time::Instant;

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
    /// On its way down: falling.rs has it, and the land leaves it out.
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
    /// What it is of its tree: these stretches, less these holes (the middle and the radius of each, as it grew).
    stretches: Vec<Stretch>,
    holes: Vec<(Vec3, f32)>,
    /// Where it lies, if it does: the box that is in (cm, from the
    /// tree's foot), and the number of the next change by hand when it
    /// came to lie there (`edits::next`): only those from then on are made in it. 0 where it grew.
    pub lo: Vec3,
    pub hi: Vec3,
    since: u64,
    /// Its shape's number, as it lies (`shape_of`).
    shape: u64,
    /// What was baked of it as it is (`stamp`), if that is drawn in its place: the land then has it for the rays alone (cut_trees.rs). 0: the land makes its surface.
    pub baked: u64,
    /// By which number its cells say whose they are (`terrain::framed`), from 1; 0 if it has none: it lies as it grew, or all are taken round it.
    pub frame: u8,
}

/// Where the look of a piece that lies is laid (`terrain::framed`): the
/// box that is in and where that puts it. Two pieces whose boxes meet
/// have two numbers, unless they lie as one piece did before it was cut.
#[derive(Clone)]
pub struct LyingFrame {
    pub number: u8,
    pub pose: Pose,
    pub foot: DVec3,
    pub lo: DVec3,
    pub hi: DVec3,
    of: TreeKey,
    /// When it left, if it has: the land shows it a while yet.
    left: Option<Instant>,
}

static FRAMES: Mutex<Vec<LyingFrame>> = Mutex::new(Vec::new());

/// How long the frame of a piece that has left is kept (s): longer than the land takes to be made again.
const LEFT_FOR: f32 = 30.0;

/// Gives the pieces of a record that lie their frames, those that have none, and says those there are.
fn frame(record: &mut Record) {
    let (of, foot) = (key(&record.tree), record.tree.foot());
    let mut all = FRAMES.lock().unwrap();
    all.retain(|f| f.left.is_none_or(|left| left.elapsed().as_secs_f32() < LEFT_FOR));
    // (Those it had: they stay a while, and those that lie still are said again.)
    all.iter_mut().filter(|f| f.of == of && f.left.is_none()).for_each(|f| f.left = Some(Instant::now()));
    let mut lying: Vec<&mut Piece> = record.pieces.iter_mut().filter(|p| p.state == State::Lying && p.pose != Pose::GROWN).collect();
    // (Those that have one first: said again before another looks for one that is free.)
    lying.sort_by_key(|piece| piece.frame == 0);
    for piece in lying {
        let (lo, hi) = (foot + piece.lo.as_dvec3(), foot + piece.hi.as_dvec3());
        if piece.frame == 0 {
            let same = all.iter().find(|f| f.of == of && f.pose == piece.pose).map(|f| f.number);
            piece.frame = same.or_else(|| free(&mut all, lo, hi)).unwrap_or(0);
        }
        if piece.frame > 0 {
            all.retain(|f| !(f.of == of && f.number == piece.frame && f.pose == piece.pose && f.lo == lo && f.hi == hi));
            all.push(LyingFrame { number: piece.frame, pose: piece.pose, foot, lo, hi, of, left: None });
        }
    }
}

/// A number for a piece in the box from `lo` to `hi` that no other has
/// whose box meets that; or that only pieces that have left it have,
/// those that left first, whose frames are then forgotten. (They kept
/// theirs for all of `LEFT_FOR`: a log cut again and again took a new
/// one each time it fell, and before long there was none left there.)
fn free(all: &mut Vec<LyingFrame>, lo: DVec3, hi: DVec3) -> Option<u8> {
    let meets = |f: &LyingFrame, n: u8| f.number == n && f.lo.cmple(hi).all() && f.hi.cmpge(lo).all();
    // (Of each number, when the last of those that had it left: none if there were none, and not at all if one is there still.)
    let last = |n: u8| all.iter().filter(|f| meets(f, n)).try_fold(None, |last: Option<Instant>, f| f.left.map(|left| Some(last.map_or(left, |last| last.max(left)))));
    let n = (1..=crate::world::terrain::FRAMES).filter_map(|n| last(n).map(|left| (left, n))).min()?.1;
    all.retain(|f| !meets(f, n));
    Some(n)
}

/// The frames of the pieces that lie nearest `eye`, no more than `most`; those that have left after the others.
pub fn frames(eye: DVec3, most: usize) -> Vec<LyingFrame> {
    let mut near = FRAMES.lock().unwrap().clone();
    near.sort_by_cached_key(|f| (f.left.is_some(), eye.distance_squared(eye.clamp(f.lo, f.hi)) as u64));
    near.truncate(most);
    near
}

/// What is known of one tree that has been cut.
pub struct Record {
    pub tree: Standing,
    /// What still stands: its stretches, and the holes.
    held: Vec<Stretch>,
    holes: Vec<(Vec3, f32)>,
    shape: u64,
    /// As a piece's, of what still stands.
    pub baked: u64,
    pub pieces: Vec<Piece>,
}

/// What is left of a cut tree in one place: what still stands of it (`which` is none), or a piece that lies.
#[derive(Clone)]
pub struct Thing {
    pub tree: Standing,
    pub which: Option<usize>,
    pub baked: u64,
    pub pose: Pose,
    pub frame: u8,
    /// Its shape's number: another once anything of it has changed.
    pub shape: u64,
}

impl Thing {
    /// As it grew (from its tree's foot), with its leaf cards; none if it has changed since.
    pub fn grown(&self) -> Option<Arc<Skeleton>> {
        let record = of(&self.tree)?;
        match self.which {
            None => (record.shape == self.shape).then(|| grown(&record.tree, &record.held, &record.holes, true)),
            Some(k) => record.pieces.get(k).filter(|p| p.shape == self.shape).map(|p| p.grown(&self.tree)),
        }
    }

    /// What it is, as one number: its tree, where it was cut, and by
    /// what it is baked. The same wood baked by another program, or cut
    /// once more, has another. (FNV-1a; never 0.)
    pub fn stamp(&self) -> Option<u64> {
        let record = of(&self.tree)?;
        let (stretches, holes) = match self.which {
            None => (&record.held, &record.holes),
            Some(k) => record.pieces.get(k).map(|p| (&p.stretches, &p.holes))?,
        };
        Some(stamp(&self.tree, self.which, stretches, holes))
    }
}

/// `Thing::stamp`, of these stretches of a tree with these holes.
fn stamp(t: &Standing, which: Option<usize>, stretches: &[Stretch], holes: &[(Vec3, f32)]) -> u64 {
    static VERSION: LazyLock<u64> = LazyLock::new(crate::trees::bake::version);
    let tree = [*VERSION, t.species as u64, t.seed as u64, t.stage as u64, t.turn as u64, t.x.to_bits(), t.z.to_bits(), which.map_or(0, |k| k as u64 + 1)];
    let wood = stretches.iter().flat_map(|s| [s.part as u64, s.from.to_bits() as u64, s.to.to_bits() as u64]);
    let cut = holes.iter().flat_map(|(at, r)| [at.x, at.y, at.z, *r]).map(|v| v.to_bits() as u64);
    tree.into_iter().chain(wood).chain(cut).fold(0xCBF2_9CE4_8422_2325, |sum: u64, v| (sum ^ v).wrapping_mul(0x0100_0000_01B3).rotate_left(23)).max(1)
}

/// What is left of the cut trees whose feet are within `far` (cm) of `eye`, of those that have been read.
pub fn things(eye: DVec3, far: f64) -> Vec<Thing> {
    let all = ALL.read().unwrap();
    let mut found = Vec::new();
    for record in all.values().flat_map(HashMap::values).filter(|record| (record.tree.x - eye.x).hypot(record.tree.z - eye.z) < far) {
        found.push(Thing { tree: record.tree, which: None, baked: record.baked, pose: Pose::GROWN, frame: 0, shape: record.shape });
        found.extend(record.pieces.iter().enumerate().filter(|(_, p)| p.state == State::Lying).map(|(k, p)| Thing { tree: record.tree, which: Some(k), baked: p.baked, pose: p.pose, frame: p.frame, shape: p.shape }));
    }
    found
}

/// A thing is drawn from what was baked of it from now on, under `stamp`. Gives whether it still is what it was.
pub fn baked(thing: &Thing, stamp: u64) -> bool {
    let Some(old) = of(&thing.tree) else { return false };
    let (mut pieces, mut stands) = (old.pieces.clone(), old.baked);
    match thing.which {
        None if old.shape == thing.shape => stands = stamp,
        Some(k) if pieces.get(k).is_some_and(|p| p.shape == thing.shape && p.state == State::Lying) => pieces[k].baked = stamp,
        _ => return false,
    }
    keep(Record { tree: old.tree, held: old.held.clone(), holes: old.holes.clone(), shape: old.shape, baked: stands, pieces });
    true
}

impl Record {
    pub fn shape(&self) -> u64 {
        self.shape
    }
}

/// A tree's record is found by where its foot is, to the cm.
type TreeKey = (i64, i64);

fn key(tree: &Standing) -> TreeKey {
    (tree.x.round() as i64, tree.z.round() as i64)
}

/// The records are read a square this wide at a time (cm), by where the trees' feet are.
const SIDE: f64 = 131_072.0;
/// How far from its tree's foot a piece is looked for (cm). (The furthest
/// one went was 28 m, down a slope of 25 degrees.)
const STRAYS: f64 = 25_000.0;

type Region = (i32, i32);

fn region(x: f64, z: f64) -> Region {
    ((x / SIDE).floor() as i32, (z / SIDE).floor() as i32)
}

/// The squares that have been read.
static ALL: LazyLock<RwLock<HashMap<Region, HashMap<TreeKey, Arc<Record>>>>> = LazyLock::new(Default::default);
/// Whether any tree has been cut: not known yet (it is asked of the stores), no, or yes.
static ANY: AtomicU8 = AtomicU8::new(0);
/// How many records have been made or changed.
static KEPT: AtomicU64 = AtomicU64::new(0);
/// How many times records were read from the store.
static READ: AtomicU64 = AtomicU64::new(0);
/// The pieces that were falling when the game was left, read since `left_falling` was last asked.
static FALLING: Mutex<Vec<(Standing, usize)>> = Mutex::new(Vec::new());

/// Has any tree been cut? (Asked for every tree the land makes: nearly always none has.)
pub fn any() -> bool {
    match ANY.load(Ordering::Relaxed) {
        0 => {
            let any = store::any_cut();
            // (Unless one has been cut meanwhile.)
            let _ = ANY.compare_exchange(0, 1 + any as u8, Ordering::Relaxed, Ordering::Relaxed);
            any
        }
        known => known == 2,
    }
}

/// Forgets every tree that was cut: a new game, the save being erased. (Its trunks lay on in the next one.)
pub fn erase() {
    ALL.write().unwrap().clear();
    FRAMES.lock().unwrap().clear();
    FALLING.lock().unwrap().clear();
    ANY.store(0, Ordering::Relaxed);
}

/// Asks the records whose trees' feet are in the box from `lo` to `hi` (x and z, cm), once they are read.
fn with<T>(lo: (f64, f64), hi: (f64, f64), ask: impl Fn(&mut dyn Iterator<Item = &Arc<Record>>) -> T) -> T {
    let (from, to) = (region(lo.0, lo.1), region(hi.0, hi.1));
    let regions = || (from.1..=to.1).flat_map(move |z| (from.0..=to.0).map(move |x| (x, z)));
    {
        let all = ALL.read().unwrap();
        if regions().all(|region| all.contains_key(&region)) {
            return ask(&mut regions().filter_map(|region| all.get(&region)).flat_map(HashMap::values));
        }
    }
    let mut all = ALL.write().unwrap();
    for region in regions() {
        all.entry(region).or_insert_with(|| {
            // (The save's after the world's: of a tree in both, the player's.)
            let read: HashMap<TreeKey, Record> = store::cut_trees(region).iter().filter_map(|bytes| from_bytes(bytes)).map(|record| (key(&record.tree), record)).collect();
            let mut falling = FALLING.lock().unwrap();
            // (In one order: those that find their frames taken are the same each time.)
            let mut read: Vec<(TreeKey, Record)> = read.into_iter().collect();
            READ.fetch_add(!read.is_empty() as u64, Ordering::Relaxed);
            read.sort_by_key(|read| read.0);
            read.into_iter().map(|(key, mut record)| {
                for (k, piece) in record.pieces.iter_mut().enumerate().filter(|(_, piece)| piece.state == State::Moving) {
                    // (Where it was let go of, till it falls again.)
                    piece.state = State::Lying;
                    piece.lay(&record.tree, None);
                    falling.push((record.tree, k));
                }
                frame(&mut record);
                (key, Arc::new(record))
            }).collect()
        });
    }
    ask(&mut regions().filter_map(|region| all.get(&region)).flat_map(HashMap::values))
}

/// The record of a tree, if it has been cut.
pub fn of(tree: &Standing) -> Option<Arc<Record>> {
    if !any() {
        return None;
    }
    let key = key(tree);
    let foot = (tree.x, tree.z);
    with(foot, foot, |_| ());
    ALL.read().unwrap().get(&region(tree.x, tree.z))?.get(&key).cloned()
}

fn keep(mut record: Record) -> Arc<Record> {
    let (region, key, foot) = (region(record.tree.x, record.tree.z), key(&record.tree), (record.tree.x, record.tree.z));
    with((foot.0 - STRAYS, foot.1 - STRAYS), (foot.0 + STRAYS, foot.1 + STRAYS), |_| ());
    frame(&mut record);
    let record = Arc::new(record);
    ALL.write().unwrap().entry(region).or_default().insert(key, record.clone());
    KEPT.fetch_add(1, Ordering::Relaxed);
    ANY.store(2, Ordering::Relaxed);
    store::keep_cut(region, key, to_bytes(&record));
    record
}

/// The pieces that were falling when the game was left, where they were let go of: they are to fall again.
pub fn left_falling() -> Vec<Lain> {
    std::mem::take(&mut *FALLING.lock().unwrap()).into_iter().filter_map(|(tree, k)| Some((tree, k, of(&tree)?.pieces.get(k)?.clone()))).collect()
}

/// How many records there are now: for `forget_far`, before it waits for the store.
pub fn kept() -> u64 {
    KEPT.load(Ordering::Relaxed)
}

/// Another number once records have been read, or changed.
pub fn known() -> u64 {
    READ.load(Ordering::Relaxed) + kept()
}

/// Takes out of the memory the records further than `far` (cm) from
/// `eye`: they are read again if the camera comes back. Not if one was
/// changed since there were `kept`: it may not be written yet.
pub fn forget_far(eye: DVec3, far: f64, kept: u64) {
    let mut all = ALL.write().unwrap();
    if self::kept() == kept {
        let off = |at: i32, eye: f64| (at as f64 * SIDE - eye).max(eye - (at + 1) as f64 * SIDE);
        all.retain(|&(x, z), _| off(x, eye.x).max(off(z, eye.z)) <= far + STRAYS);
        FRAMES.lock().unwrap().retain(|f| all.contains_key(&region(f.foot.x, f.foot.z)));
    }
}

/// The most shapes of cut trees in the memory at once.
const SHAPES: usize = 24;

/// A shape's number, and whether it is with its leaf cards.
type Numbered = (u64, bool);

/// The shapes there are, and the last ones asked for, the latest at the
/// end, which stay for a while though nothing has them. (The land's
/// columns keep those they are made from. By the last ones alone, one
/// asked for again was made again though a hundred columns had it, each
/// with its leaf cards: a wood of 300 cut trees took more than 10 GB.)
#[derive(Default)]
struct PieceShapes {
    there: HashMap<Numbered, Weak<Skeleton>>,
    last: Vec<(Numbered, Arc<OnceLock<Arc<Skeleton>>>)>,
}

static SHAPED: LazyLock<Mutex<PieceShapes>> = LazyLock::new(Default::default);

/// A number for a shape no other has.
fn new_shape() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Shape `number`, which `make` makes if it is not there. (Made with the list let go: another thread that wants the same one waits for it, the rest do not.)
fn shape_of(number: Numbered, make: impl FnOnce() -> Arc<Skeleton>) -> Arc<Skeleton> {
    let made = {
        let mut all = SHAPED.lock().unwrap();
        let last = all.last.iter().position(|shape| shape.0 == number).map(|i| all.last.remove(i).1);
        let made = last.unwrap_or_else(|| all.there.get(&number).and_then(Weak::upgrade).map(OnceLock::from).unwrap_or_default().into());
        all.last.push((number, made.clone()));
        if all.last.len() > SHAPES {
            all.last.remove(0);
        }
        made
    };
    let mut new = false;
    let shape = made.get_or_init(|| {
        new = true;
        make()
    }).clone();
    if new {
        let mut all = SHAPED.lock().unwrap();
        all.there.retain(|_, shape| shape.strong_count() > 0);
        all.there.insert(number, Arc::downgrade(&shape));
    }
    shape
}

/// What these stretches of a tree are, less these holes, as it grew.
fn grown(tree: &Standing, stretches: &[Stretch], holes: &[(Vec3, f32)], leafy: bool) -> Arc<Skeleton> {
    Arc::new(tree.as_it_stands().of(&stretches.iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), holes, leafy))
}

/// What still stands of a tree, if it has been cut: for the land, which makes that of it. `leafy`: with its leaf cards.
pub fn standing(tree: &Standing, leafy: bool) -> Option<Arc<Skeleton>> {
    of(tree).map(|record| shape_of((record.shape, leafy), || grown(&record.tree, &record.held, &record.holes, leafy)))
}

/// The pieces that lie in the box from (x0, z0) to (x1, z1) (cm), with
/// all of them they reach of it: each as it lies, from the foot of the
/// tree it came from, that foot, and from which change by hand on they
/// are made in it; without its leaf cards, and what gives it with them.
pub fn lying((x0, z0): (f64, f64), (x1, z1): (f64, f64)) -> Vec<(Arc<Skeleton>, DVec3, u64, Lain)> {
    if !any() {
        return Vec::new();
    }
    let found: Vec<Lain> = lying_in(DVec3::new(x0, f64::MIN, z0), DVec3::new(x1, f64::MAX, z1));
    found.into_iter().map(|(tree, k, piece)| (piece.lying(&tree, false), tree.foot(), piece.since, (tree, k, piece))).collect()
}

/// A piece that lies: of which tree, its number there, and it.
pub type Lain = (Standing, usize, Piece);

/// The pieces that lie in the box from `lo` to `hi` (cm).
pub fn lying_in(lo: DVec3, hi: DVec3) -> Vec<Lain> {
    if !any() {
        return Vec::new();
    }
    let mut found = with((lo.x - STRAYS, lo.z - STRAYS), (hi.x + STRAYS, hi.z + STRAYS), |records| {
        let mut found = Vec::new();
        for record in records {
            let foot = record.tree.foot();
            for (k, piece) in record.pieces.iter().enumerate().filter(|(_, piece)| piece.state == State::Lying) {
                if (foot + piece.hi.as_dvec3()).cmpge(lo).all() && (foot + piece.lo.as_dvec3()).cmple(hi).all() {
                    found.push((record.tree, k, piece.clone()));
                }
            }
        }
        found
    });
    // (A map gives them in any order: the same cut is to fall the same way.)
    found.sort_by_key(|(tree, k, _)| (key(tree), *k));
    found
}

/// Whether the piece of a tree still lies as it did in `pose`.
pub fn lies(tree: &Standing, k: usize, pose: Pose) -> bool {
    of(tree).is_some_and(|record| record.pieces.get(k).is_some_and(|piece| piece.state == State::Lying && piece.pose == pose))
}

/// How far from a hole a piece lies that may have rested on what was there (cm).
const BY: f64 = 30.0;

/// A piece too slight to fall or to lie, which fades where it is (falling.rs).
pub struct Slight {
    pub foot: DVec3,
    pub pose: Pose,
    /// As it grew, and as it is, from its tree's foot; with its leaf cards.
    pub grown: Arc<Skeleton>,
    pub there: Arc<Skeleton>,
}

impl Slight {
    pub fn new(tree: &Standing, piece: &Piece) -> Slight {
        Slight { foot: tree.foot(), pose: piece.pose, grown: piece.grown(tree), there: piece.lying(tree, true) }
    }
}

/// A hole has been dug (`edits::add`, before this) where pieces lie.
/// It is made in each it reaches; one it goes through is in as many
/// pieces as that leaves, which lie where it lay. Returns the pieces by
/// it, with what it left of those it was made in: what they lay on may
/// be gone. And whether any was cut through: the land then holds what is
/// no longer so; and what is gone of them, too slight to lie.
pub fn dig(hole: &Edit) -> (Vec<Lain>, bool, Vec<Slight>) {
    if hole.material.is_some() || hole.shape != Shape::Ball {
        return Default::default();
    }
    let ((lo, hi), mut cut, mut gone) = (hole.bounds(), false, Vec::new());
    let near = lying_in(lo.as_dvec3() - BY, hi.as_dvec3() + BY);
    for (tree, k, piece) in &near {
        let foot = tree.foot();
        if !piece.lying(tree, false).reached(foot, 0, hole) {
            continue;
        }
        let whole = tree.as_it_stands();
        // (The hole as the piece grew.)
        let at = piece.pose.rot.inverse() * ((hole.at.as_dvec3() - foot).as_vec3() - piece.pose.shift);
        let holes: Vec<(Vec3, f32)> = piece.holes.iter().copied().chain([(at, hole.size)]).collect();
        let edits: Vec<(Vec3, Edit)> = holes.iter().map(|&(at, size)| (at, Edit { at: at.round().as_ivec3(), size, shape: Shape::Ball, material: None })).collect();
        let (held, mut sets) = holding(&whole, &wood_left(&whole, &piece.stretches, &edits), &edits);
        // (Nothing of a piece holds to the ground.)
        sets.extend((!held.is_empty()).then_some(held));
        let old = of(tree).expect("the record of a piece that lies");
        let mut pieces = old.pieces.clone();
        if let [one] = &sets[..] && *one == piece.stretches {
            // (Not cut through: it lies as it did, and the land makes the hole in it. It has it from when it moves.)
            pieces[*k] = Piece { mass: weight(&grown(tree, one, &holes, false)), holes, baked: 0, shape: new_shape(), ..piece.clone() };
        } else {
            cut = true;
            pieces[*k].gone();
            for stretches in sets {
                let mut new = Piece::new(tree, stretches, holes.clone(), piece.pose);
                new.lay(tree, None);
                if new.state == State::Gone {
                    gone.push(Slight::new(tree, &new));
                    new.gone();
                }
                pieces.push(new);
            }
        }
        keep(Record { tree: old.tree, held: old.held.clone(), holes: old.holes.clone(), shape: old.shape, baked: old.baked, pieces });
    }
    (if near.is_empty() { near } else { lying_in(lo.as_dvec3() - BY, hi.as_dvec3() + BY) }, cut, gone)
}

impl Piece {
    /// Whether it lies there still as `thing` has it.
    pub fn is(&self, thing: &Thing) -> bool {
        self.state == State::Lying && self.shape == thing.shape
    }

    /// It, and whether it is too slight to lie, or fall.
    fn new(tree: &Standing, stretches: Vec<Stretch>, holes: Vec<(Vec3, f32)>, pose: Pose) -> Piece {
        let mass = weight(&grown(tree, &stretches, &holes, false));
        let state = if mass < LEAST { State::Gone } else { State::Lying };
        Piece { state, pose, mass, stretches, holes, lo: Vec3::ZERO, hi: Vec3::ZERO, since: 0, shape: new_shape(), baked: 0, frame: 0 }
    }

    /// What it is, as it grew (from its tree's foot), with its leaf cards.
    pub fn grown(&self, tree: &Standing) -> Arc<Skeleton> {
        grown(tree, &self.stretches, &self.holes, true)
    }

    /// It as it lies (from its tree's foot). `leafy`: with its leaf cards.
    pub fn lying(&self, tree: &Standing, leafy: bool) -> Arc<Skeleton> {
        shape_of((self.shape, leafy), || {
            let grown = grown(tree, &self.stretches, &self.holes, leafy);
            if self.pose == Pose::GROWN { grown } else { Arc::new(grown.posed(self.pose.rot, self.pose.shift)) }
        })
    }

    /// It lies where its pose puts it from now on: as `lying`, if that is made already, with its leaf cards.
    fn lay(&mut self, tree: &Standing, lying: Option<Arc<Skeleton>>) {
        (self.shape, self.frame, self.baked) = (new_shape(), 0, 0);
        if let Some(made) = lying {
            shape_of((self.shape, true), || made);
        }
        ((self.lo, self.hi), self.since) = (reach(&self.lying(tree, false)), crate::world::edits::next());
    }

    /// There is no more of it: only its number is kept, for those after it.
    fn gone(&mut self) {
        (self.state, self.stretches, self.holes) = (State::Gone, Vec::new(), Vec::new());
    }
}

/// Sets where a piece of a tree is, and whether it lies there: as
/// `lying`, which is the piece so posed (`Skeleton::posed`).
pub fn set(tree: &Standing, k: usize, state: State, pose: Pose, lying: Option<Arc<Skeleton>>) {
    let Some(old) = of(tree) else { return };
    let mut pieces = old.pieces.clone();
    let piece = &mut pieces[k];
    (piece.state, piece.pose) = (state, pose);
    match state {
        State::Lying => piece.lay(tree, lying),
        State::Moving => piece.baked = 0,
        State::Gone => piece.gone(),
    }
    keep(Record { tree: old.tree, held: old.held.clone(), holes: old.holes.clone(), shape: old.shape, baked: old.baked, pieces });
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
    let edits = crate::world::edits::reaching((foot + lo.as_dvec3()).floor().as_ivec3(), (foot + hi.as_dvec3()).ceil().as_ivec3(), 1);
    if !edits.iter().any(|edit| edit.material.is_none()) {
        return Default::default();
    }
    // (The changes with their middles as the tree has them: from its foot.)
    let edits: Vec<(Vec3, Edit)> = edits.into_iter().map(|edit| ((edit.at.as_dvec3() - foot).as_vec3(), edit)).collect();
    // The wood there was before: what stood, or the whole tree.
    let before: Vec<Stretch> = old.as_ref().map_or_else(|| (0..whole.parts.len() as u32).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect(), |record| record.held.clone());
    let left = wood_left(&whole, &before, &edits);
    let (held, loose) = holding(&whole, &left, &edits);
    let holes: Vec<(Vec3, f32)> = edits.iter().filter(|(_, edit)| edit.material.is_none() && edit.shape == Shape::Ball).map(|&(at, edit)| (at, edit.size)).collect();
    if loose.is_empty() {
        // (Of one that was cut already, a hole more in what still stands.)
        if let Some(old) = old.filter(|old| old.holes != holes) {
            keep(Record { tree: *tree, held, holes, shape: new_shape(), baked: 0, pieces: old.pieces.clone() });
        }
        return Default::default();
    }
    let mut pieces = old.as_ref().map_or_else(Vec::new, |record| record.pieces.clone());
    let (mut falling, mut gone) = (Vec::new(), Vec::new());
    for stretches in loose {
        let mut piece = Piece::new(tree, stretches, holes.clone(), Pose::GROWN);
        (piece.lo, piece.hi) = reach(&piece.lying(tree, false));
        if piece.state == State::Lying { falling.push(pieces.len()) } else { gone.push(pieces.len()) }
        pieces.push(piece);
    }
    keep(Record { tree: *tree, held, holes, shape: new_shape(), baked: 0, pieces });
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

/// A record as it is kept, its numbers one after the other. A tree is
/// 2000 stretches and more, nearly all of them whole parts next to each
/// other: those are kept as the first and how many there are.
fn to_bytes(record: &Record) -> Vec<u8> {
    let mut out = Vec::new();
    let t = &record.tree;
    out.push(Species::ALL.iter().position(|&species| species == t.species).unwrap_or(0) as u8);
    out.extend([t.stage as u8, t.turn]);
    out.extend(t.seed.to_le_bytes());
    out.extend(t.x.to_le_bytes());
    out.extend(t.z.to_le_bytes());
    out.extend(t.y.to_le_bytes());
    // (How many parts the tree has: grown otherwise since, the stretches would be of others.)
    out.extend((t.grown().parts.len() as u32).to_le_bytes());
    let wood = |out: &mut Vec<u8>, stretches: &[Stretch], holes: &[(Vec3, f32)]| {
        let mut runs: Vec<(u32, u32, f32, f32)> = Vec::new();
        for s in stretches {
            match runs.last_mut() {
                Some((first, count, from, to)) if (s.from, s.to, *from, *to) == (0.0, 1.0, 0.0, 1.0) && *first + *count == s.part => *count += 1,
                _ => runs.push((s.part, 1, s.from, s.to)),
            }
        }
        out.extend((runs.len() as u32).to_le_bytes());
        for (first, count, from, to) in runs {
            [first, count, from.to_bits(), to.to_bits()].iter().for_each(|v| out.extend(v.to_le_bytes()));
        }
        out.extend((holes.len() as u32).to_le_bytes());
        holes.iter().flat_map(|(at, r)| [at.x, at.y, at.z, *r]).for_each(|v| out.extend(v.to_le_bytes()));
    };
    wood(&mut out, &record.held, &record.holes);
    out.extend((record.pieces.len() as u32).to_le_bytes());
    for p in &record.pieces {
        out.push(match p.state { State::Lying => 0, State::Moving => 1, State::Gone => 2 });
        out.extend(p.since.to_le_bytes());
        let numbers = p.pose.rot.to_array().into_iter().chain(p.pose.shift.to_array()).chain(p.lo.to_array()).chain(p.hi.to_array()).chain([p.mass]);
        numbers.for_each(|v| out.extend(v.to_le_bytes()));
        wood(&mut out, &p.stretches, &p.holes);
    }
    // (Last, and not there in a save from before there were any.)
    out.extend(record.pieces.iter().map(|p| p.frame));
    [record.baked].into_iter().chain(record.pieces.iter().map(|p| p.baked)).for_each(|stamp| out.extend(stamp.to_le_bytes()));
    out
}

/// None if it is cut short, or its tree is not grown as it was then.
fn from_bytes(bytes: &[u8]) -> Option<Record> {
    fn take<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
        let (first, after) = rest.split_first_chunk::<N>()?;
        *rest = after;
        Some(*first)
    }
    fn whole(rest: &mut &[u8]) -> Option<u32> {
        take(rest).map(u32::from_le_bytes)
    }
    fn part(rest: &mut &[u8]) -> Option<f32> {
        take(rest).map(f32::from_le_bytes)
    }
    fn place(rest: &mut &[u8]) -> Option<Vec3> {
        Some(Vec3::new(part(rest)?, part(rest)?, part(rest)?))
    }
    fn wood(rest: &mut &[u8], parts: u32) -> Option<(Vec<Stretch>, Vec<(Vec3, f32)>)> {
        let (mut stretches, mut holes) = (Vec::new(), Vec::new());
        for _ in 0..whole(rest)? {
            let (first, count, from, to) = (whole(rest)?, whole(rest)?, part(rest)?, part(rest)?);
            if first.checked_add(count)? > parts {
                return None;
            }
            stretches.extend((first..first + count).map(|part| Stretch { part, from, to }));
        }
        for _ in 0..whole(rest)? {
            holes.push((place(rest)?, part(rest)?));
        }
        Some((stretches, holes))
    }
    let rest = &mut &bytes[..];
    let [species, stage, turn] = take(rest)?;
    let (seed, x, z, y) = (whole(rest)?, f64::from_le_bytes(take(rest)?), f64::from_le_bytes(take(rest)?), part(rest)?);
    let tree = Standing { species: *Species::ALL.get(species as usize)?, seed, stage: (stage as usize).min(crate::trees::STAGES.len() - 1), x, y, z, turn, own: true };
    let parts = whole(rest)?;
    if parts != tree.grown().parts.len() as u32 {
        return None;
    }
    let (held, holes) = wood(rest, parts)?;
    let mut pieces = Vec::new();
    for _ in 0..whole(rest)? {
        let [state] = take(rest)?;
        let since = u64::from_le_bytes(take(rest)?);
        let rot = Quat::from_xyzw(part(rest)?, part(rest)?, part(rest)?, part(rest)?);
        let (shift, lo, hi, mass) = (place(rest)?, place(rest)?, place(rest)?, part(rest)?);
        let (stretches, holes) = wood(rest, parts)?;
        pieces.push(Piece { state: [State::Lying, State::Moving, State::Gone][(state as usize).min(2)], pose: Pose { rot, shift }, mass, stretches, holes, lo, hi, since, shape: new_shape(), baked: 0, frame: 0 });
    }
    // (None at all in a save from before there were any.)
    if !rest.is_empty() {
        for p in &mut pieces {
            p.frame = take::<1>(rest)?[0].min(crate::world::terrain::FRAMES);
        }
    }
    let mut stands = 0;
    if !rest.is_empty() {
        for baked in std::iter::once(&mut stands).chain(pieces.iter_mut().map(|p| &mut p.baked)) {
            *baked = u64::from_le_bytes(take(rest)?);
        }
    }
    // (By another program: the land's, and to be baked again.)
    let right = |baked: &mut u64, now: u64| {
        if *baked != 0 && *baked != now {
            (1..=crate::trees::bake::LEVELS).for_each(|l| store::keep_cut_mesh(*baked, l, None));
            *baked = 0;
        }
    };
    right(&mut stands, stamp(&tree, None, &held, &holes));
    for (k, p) in pieces.iter_mut().enumerate() {
        right(&mut p.baked, stamp(&tree, Some(k), &p.stretches, &p.holes));
    }
    Some(Record { tree, held, holes, shape: new_shape(), baked: stands, pieces })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let piece = tree.of(&loose[0].iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes, true);
        let standing = tree.of(&held.iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &holes, true);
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

    /// A log cut again and again where others lie has a number each
    /// time: that of the piece that left first. With none to be had but
    /// those of pieces that lie there, it has none, and they keep theirs.
    #[test]
    fn numbers_of_pieces_that_left_are_used_again() {
        let (lo, hi) = (DVec3::ZERO, DVec3::splat(100.0));
        let now = Instant::now();
        let all = |left: &dyn Fn(u8) -> Option<Instant>| -> Vec<LyingFrame> {
            (1..=crate::world::terrain::FRAMES).map(|number| LyingFrame { number, pose: Pose::GROWN, foot: lo, lo, hi, of: key(&oak()), left: left(number) }).collect()
        };
        let mut full = all(&|_| None);
        assert!(free(&mut full, lo, hi).is_none() && full.len() == crate::world::terrain::FRAMES as usize);
        assert_eq!(free(&mut full, hi + 1.0, hi + 2.0), Some(1));
        let mut some = all(&|n| (n == 5 || n == 9).then(|| now - std::time::Duration::from_secs(n as u64)));
        assert_eq!(free(&mut some, lo, hi), Some(9));
        assert!(!some.iter().any(|f| f.number == 9) && some.iter().any(|f| f.number == 5));
        some.retain(|f| f.number != 2);
        assert_eq!(free(&mut some, lo, hi), Some(2));
    }

    /// A piece that lies turned over far from where it grew, and a hole
    /// right through its trunk: two pieces or more that lie as it lay,
    /// of all its wood but what was in the hole; none of it holds to
    /// the ground. A notch leaves it one, less the notch. And what is
    /// kept of the tree reads back the same.
    #[test]
    fn a_piece_that_lies_is_cut_again() {
        let tree = Standing { x: 9.0e6, z: -7.0e6, ..oak() };
        let whole = tree.as_it_stands();
        let trunk = *whole.parts.iter().find(|p| p.order == 0 && p.a.y <= 100.0 && p.b.y > 100.0).unwrap();
        let stretches: Vec<Stretch> = (0..whole.parts.len() as u32).filter(|&part| whole.parts[part as usize].order != ROOT).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect();
        let pose = Pose { rot: Quat::from_rotation_z(1.4) * Quat::from_rotation_y(0.7), shift: Vec3::new(900.0, 150.0, -300.0) };
        let mut piece = Piece::new(&tree, stretches, Vec::new(), pose);
        piece.lay(&tree, None);
        let before = piece.mass;
        keep(Record { tree, held: Vec::new(), holes: Vec::new(), shape: new_shape(), baked: 0, pieces: vec![piece] });
        // (Where the trunk's middle, a metre up it, is now.)
        let up = trunk.a + (trunk.b - trunk.a) * ((100.0 - trunk.a.y) / (trunk.b.y - trunk.a.y));
        let there = |p: Vec3| (tree.foot() + (pose.rot * p + pose.shift).as_dvec3()).round().as_ivec3();
        let hole = |at, size| Edit { at, size, shape: Shape::Ball, material: None };
        let (by, cut, gone) = dig(&hole(there(up + Vec3::X * trunk.ra), trunk.ra * 0.8));
        assert!(by.len() == 1 && !cut && gone.is_empty());
        let notched = of(&tree).unwrap().pieces[0].mass;
        assert!(notched < before && notched > 0.9 * before, "{before} kg, {notched} with a notch");
        let (by, cut, _) = dig(&hole(there(up), trunk.ra * 1.5));
        let record = of(&tree).unwrap();
        let masses: Vec<f32> = record.pieces.iter().filter(|p| p.state == State::Lying).map(|p| p.mass).collect();
        println!("{before:.0} kg lay there: {notched:.0} with a notch, then {masses:.0?}");
        assert!(cut && by.len() == masses.len() && masses.len() >= 2 && record.pieces[0].state == State::Gone);
        assert!(record.pieces.iter().filter(|p| p.state == State::Lying).all(|p| p.pose == pose));
        let left: f32 = masses.iter().sum();
        assert!(left < notched && left > 0.6 * notched);
        let kept = to_bytes(&record);
        let read = from_bytes(&kept).unwrap();
        println!("kept in {} bytes", kept.len());
        assert_eq!(to_bytes(&read), kept);
        assert!(read.pieces.iter().zip(&record.pieces).all(|(a, b)| (a.state, a.pose, a.mass, a.since, &a.stretches, &a.holes) == (b.state, b.pose, b.mass, b.since, &b.stretches, &b.holes)));
        assert!(from_bytes(&kept[..kept.len() - 1]).is_none());
        // (What was baked of one: told of what it still is alone, and kept only if it was made from what is read.)
        let thing = things(tree.foot(), 1.0).pop().unwrap();
        let (k, stamp) = (thing.which.unwrap(), thing.stamp().unwrap());
        assert!(baked(&thing, stamp) && !baked(&Thing { shape: 0, ..thing.clone() }, stamp));
        assert_eq!(from_bytes(&to_bytes(&of(&tree).unwrap())).unwrap().pieces[k].baked, stamp);
        baked(&thing, stamp ^ 1);
        assert_eq!(from_bytes(&to_bytes(&of(&tree).unwrap())).unwrap().pieces[k].baked, 0);
    }
}
