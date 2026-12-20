//! What has been changed in the world by hand: holes dug and blocks
//! built, as a list of shapes in the order they were made. The land is
//! written with them (`land::Column`), at every size of cell: a shape
//! is a distance like the ground's and the trees'.
//!
//! The list is asked "which of you reach this box?" for every column of
//! land that is made, so each shape is listed under the squares it
//! reaches, and those by its size class: land of wide cells asks for
//! the large shapes only (`store::Square`). A shape that a later one
//! of its kind covers whole is taken out: digging in one place for a
//! long time does not make the list longer.
//!
//! With a store open (store.rs) the list is kept there, the player's
//! changes in the save and the world's own in the world's store, and
//! read from there a region at a time as the land round it is made.

use crate::store::{self, Square};
use glam::{IVec3, Vec3};
use std::collections::{BTreeMap, HashSet};
use std::sync::RwLock;

/// The largest a shape may be (cm): `Edit::size`.
pub const LARGEST: f32 = 400.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    /// A ball: `size` is its radius.
    Ball,
    /// A cube: `size` is half its width.
    Block,
}

/// A change: what is inside the shape becomes `material`, or air if there is none (a hole).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edit {
    /// Its middle (cm).
    pub at: IVec3,
    pub size: f32,
    pub shape: Shape,
    pub material: Option<u8>,
}

impl Edit {
    /// How far `p` (cm, from the shape's middle) is from the shape's surface, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        match self.shape {
            Shape::Ball => p.length() - self.size,
            Shape::Block => {
                let out = p.abs() - self.size;
                out.max(Vec3::ZERO).length() + out.max_element().min(0.0)
            }
        }
    }

    /// Whether it counts in land with cells `cell` cm wide: not when
    /// it is under a quarter of a cell, where it moves the surface by
    /// less than that and mostly not at all. Such land is written
    /// without it, and is not written again when it is made (a hole of
    /// 50 cm stops at the cells of 1.28 m: 8 of the 12 sizes).
    pub fn shows(&self, cell: i32) -> bool {
        self.size * 4.0 >= cell as f32
    }

    /// Its size class: the widest cells it counts in are 2 to the
    /// power of it cm wide (`shows`). The stores keep it by that.
    pub fn class(&self) -> u8 {
        ((self.size * 4.0).max(1.0).log2().floor() as u8).min(store::CLASSES)
    }

    /// Whether any of it is in the box from `lo` to `hi` (cm). (Its
    /// own box says so of a ball's corners too, which are nearly half
    /// of that box.)
    pub fn reaches(&self, lo: IVec3, hi: IVec3) -> bool {
        self.distance((self.at.clamp(lo, hi) - self.at).as_vec3()) <= 0.0
    }

    /// Whether all of the box from `lo` to `hi` (cm) is inside it.
    pub fn holds(&self, lo: Vec3, hi: Vec3) -> bool {
        (0..8).all(|c| self.distance(Vec3::select(glam::BVec3::new(c & 1 == 1, c & 2 == 2, c & 4 == 4), hi, lo)) <= 0.0)
    }

    /// The box it is in (cm).
    pub fn bounds(&self) -> (IVec3, IVec3) {
        let reach = IVec3::splat(self.size.ceil() as i32);
        (self.at - reach, self.at + reach)
    }

    /// Whether what it changes, `other` made after it changes too, and the same way.
    fn covered_by(&self, other: &Edit) -> bool {
        let apart = (self.at - other.at).as_vec3().abs();
        self.shape == other.shape && self.material.is_some() == other.material.is_some() && (if self.shape == Shape::Ball { apart.length() } else { apart.max_element() }) + self.size <= other.size
    }
}

/// The changes that have been asked for so far, under the squares they
/// reach (`store::Square`): each with whether it is the player's (not
/// the world's) and its number, which say the order they apply in: the
/// world's first, each lot as it was made. With a store open
/// (store.rs), a region is read from it the first time any of it is
/// wanted, and what is added or taken out is kept there too.
///
/// Only the squares with a change in them are here, in order, and only
/// those are gone through for a box. The squares of the small changes
/// are 20 m wide, and a column of land asks for those all over it, for
/// its trees (`trees::baked_plants`): looked for one at a time, and
/// each in the store the first time with the other threads waiting, a
/// world with a few holes in its save took 87 s to load and 4.7 GB,
/// for 7.8 s without.
#[derive(Default)]
struct Log {
    squares: BTreeMap<Square, Vec<(bool, u64, Edit)>>,
    /// The regions that have been read.
    read: HashSet<Square>,
    /// The classes there is any change of, a bit each.
    classes: u32,
    /// The next change's number, and what it was when the program started.
    next: u64,
    started: u64,
}

impl Log {
    fn open() -> Log {
        let made = store::edits_made();
        Log { classes: store::classes(), next: made, started: made, ..Log::default() }
    }

    /// The classes that count in cells `cell` cm wide and that there is any change of.
    fn classes(&self, cell: i32) -> impl Iterator<Item = u8> + use<> {
        let there = self.classes;
        (0..=store::CLASSES).filter(move |&class| 1 << class >= cell && there >> class & 1 == 1)
    }

    /// The regions still to be read for a box and cells `cell` wide.
    fn unread(&self, lo: IVec3, hi: IVec3, cell: i32) -> impl Iterator<Item = Square> {
        self.classes(cell).flat_map(move |class| store::regions_in(class, lo, hi)).filter(|region| !self.read.contains(region))
    }

    fn read(&mut self, lo: IVec3, hi: IVec3, cell: i32) {
        for region in self.unread(lo, hi, cell).collect::<Vec<_>>() {
            for (square, change) in store::region(region) {
                self.squares.entry(square).or_default().push(change);
            }
            self.read.insert(region);
        }
    }

    fn add(&mut self, edit: Edit) {
        let (players, class) = (store::players(), edit.class());
        let number = self.next;
        self.next += 1;
        self.classes |= 1 << class;
        store::keep_edits_made(self.next);
        let (lo, hi) = edit.bounds();
        self.read(lo, hi, 1);
        // An earlier one of the same lot that it covers is taken out, of
        // whatever class, unless that class has too many squares under
        // it to go through: it is then only kept for nothing.
        for under in self.classes(1).filter(|&under| under <= class) {
            if (hi - lo).max_element() / store::side(under) > 8 {
                continue;
            }
            for square in store::squares_in(under, lo, hi).collect::<Vec<_>>() {
                let Some(there) = self.squares.get_mut(&square) else { continue };
                there.retain(|&(theirs, number, before)| {
                    let covered = theirs == players && before.covered_by(&edit);
                    if covered {
                        store::keep_edit(players, square, number, None);
                    }
                    !covered
                });
            }
        }
        for square in store::squares_of(&edit) {
            self.squares.entry(square).or_default().push((players, number, edit));
            store::keep_edit(players, square, number, Some(edit));
        }
    }

    /// The edits that reach the box and count in cells `cell` wide, all its regions being read.
    fn reaching(&self, lo: IVec3, hi: IVec3, cell: i32) -> Vec<Edit> {
        self.numbered(lo, hi, cell).into_iter().map(|(_, _, edit)| edit).collect()
    }

    /// The same, each with whether it is the player's and its number.
    fn numbered(&self, lo: IVec3, hi: IVec3, cell: i32) -> Vec<(bool, u64, Edit)> {
        let mut found = Vec::new();
        for class in self.classes(cell) {
            let side = store::side(class);
            let (from, to) = ((lo.x.div_euclid(side), lo.z.div_euclid(side)), (hi.x.div_euclid(side), hi.z.div_euclid(side)));
            let squares = self.squares.range((class, from.0, from.1)..=(class, to.0, to.1)).filter(|((_, _, z), _)| (from.1..=to.1).contains(z));
            found.extend(squares.flat_map(|(_, changes)| changes).copied().filter(|(_, _, edit)| edit.reaches(lo, hi)));
        }
        found.sort_unstable_by_key(|&(players, number, _)| (players, number));
        found.dedup_by_key(|&mut (players, number, _)| (players, number));
        found
    }

    /// See `left_standing`.
    fn left_standing(&self, x: i32, ground: i32, z: i32) -> bool {
        let (under, over) = (IVec3::new(x, ground - FOOT, z), IVec3::new(x, ground + FOOT, z));
        // (Those made since the program started do not count: of the lot that is being added to, the later numbers.)
        let then = |&(players, number, _): &(bool, u64, Edit)| players != store::players() || number < self.started;
        let (mut ground_there, mut covered) = (true, false);
        for (_, _, edit) in self.numbered(under, over, 1).into_iter().filter(then) {
            let holds = |p: IVec3| edit.distance((p - edit.at).as_vec3()) <= 0.0;
            if holds(under) {
                ground_there = edit.material.is_some();
            }
            if holds(over) {
                covered = edit.material.is_some();
            }
        }
        ground_there && !covered
    }
}

static LOG: RwLock<Option<Log>> = RwLock::new(None);

/// Asks the log, once it has read what reaches the box from `lo` to `hi` (cm) and counts in cells `cell` cm wide.
fn with<T>(lo: IVec3, hi: IVec3, cell: i32, ask: impl Fn(&Log) -> T) -> T {
    if let Some(log) = LOG.read().unwrap().as_ref().filter(|log| log.unread(lo, hi, cell).next().is_none()) {
        return ask(log);
    }
    let mut log = LOG.write().unwrap();
    let log = log.get_or_insert_with(Log::open);
    log.read(lo, hi, cell);
    ask(log)
}

/// Makes an edit. (The streamer is told too, `Streamer::edited`: it shows the world as it was until then.)
pub fn add(edit: Edit) {
    LOG.write().unwrap().get_or_insert_with(Log::open).add(edit);
}

/// The edits that reach the box from `lo` to `hi` (cm) and count in
/// cells `cell` cm wide (`Edit::shows`), in the order they apply.
pub fn reaching(lo: IVec3, hi: IVec3, cell: i32) -> Vec<Edit> {
    with(lo, hi, cell, |log| log.reaching(lo, hi, cell))
}

/// How far under a tree's foot the ground must still be there, and how far over it nothing built, for the tree to stand (cm).
const FOOT: i32 = 5;

/// Whether a tree whose foot is at (x, z) on ground `ground` high (cm)
/// is left standing by what was changed by hand: not if the ground
/// under its foot was dug away, nor if its foot was built over.
///
/// Only what had been changed when the program started counts. A tree
/// is in many chunks, and a change by hand makes again only the
/// chunks it reaches: a tree that went when its foot was dug would
/// go from those alone. It hangs over its hole until the land is
/// loaded again, and is not there then.
pub fn left_standing(x: i32, ground: i32, z: i32) -> bool {
    let foot = IVec3::new(x, ground, z);
    with(foot - FOOT, foot + FOOT, 1, |log| log.left_standing(x, ground, z))
}

/// Forgets every change of the player's, and the save with them: a new game.
pub fn erase() {
    store::erase();
    *LOG.write().unwrap() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list gives the edits that reach a box, in order, and drops
    /// one that a later one covers: a hole in a larger hole, not a hole
    /// in a block.
    #[test]
    fn the_list_keeps_what_still_counts() {
        let edit = |x: i32, size: f32, shape, material| Edit { at: IVec3::new(x, 0, 0), size, shape, material };
        let mut log = Log::default();
        log.add(edit(0, 20.0, Shape::Ball, None));
        log.add(edit(5000, 30.0, Shape::Block, Some(3)));
        log.add(edit(5, 10.0, Shape::Block, Some(3)));
        assert_eq!(log.reaching(IVec3::splat(-9000), IVec3::splat(9000), 1).len(), 3);
        // (A larger hole over the first: the first goes, the block in it stays, and still comes after the far block.)
        log.add(edit(3, 40.0, Shape::Ball, None));
        assert_eq!(log.reaching(IVec3::splat(-9000), IVec3::splat(9000), 1).len(), 3);
        let near = log.reaching(IVec3::splat(-50), IVec3::splat(50), 1);
        assert_eq!(near, vec![edit(5, 10.0, Shape::Block, Some(3)), edit(3, 40.0, Shape::Ball, None)]);
        assert_eq!(log.reaching(IVec3::new(4960, -5, -5), IVec3::new(4975, 5, 5), 1), vec![edit(5000, 30.0, Shape::Block, Some(3))]);
        assert!(log.reaching(IVec3::new(2000, -5, -5), IVec3::new(2100, 5, 5), 1).is_empty());
        // (In cells of 1.28 m the block of 10 cm does not count; the hole of 40 cm does.)
        assert_eq!(log.reaching(IVec3::splat(-50), IVec3::splat(50), 128), vec![edit(3, 40.0, Shape::Ball, None)]);
        assert!((edit(0, 10.0, Shape::Block, None).distance(Vec3::new(13.0, 14.0, 0.0)) - 5.0).abs() < 1e-5);
    }

    /// A tree does not stand where the ground under its foot was dug
    /// away, nor where its foot was built over; it does where a hole
    /// under it was filled again, and where nothing was changed. And
    /// what was changed since the program started does not count.
    #[test]
    fn a_tree_whose_foot_is_dug_away_or_built_over_does_not_stand() {
        let mut log = Log::default();
        let edit = |x: i32, y: i32, size: f32, shape: Shape, material: Option<u8>| Edit { at: IVec3::new(x, y, 0), size, shape, material };
        // (Four trees on ground 100 cm high, at x = 0, 1000, 2000 and 3000.)
        log.add(edit(0, 100, 30.0, Shape::Ball, None));
        log.add(edit(1000, 120, 30.0, Shape::Block, Some(3)));
        log.add(edit(2000, 100, 30.0, Shape::Ball, None));
        log.add(edit(2000, 70, 28.0, Shape::Block, Some(3)));
        let standing = |log: &Log| [0, 1000, 2000, 3000].map(|x| log.left_standing(x, 100, 0));
        assert_eq!(standing(&log), [true; 4]);
        log.started = 4;
        assert_eq!(standing(&log), [false, false, true, true]);
    }
}
