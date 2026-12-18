//! What has been changed in the world by hand: holes dug and blocks
//! built, as a list of shapes in the order they were made. The land is
//! written with them (`land::Column`), at every size of cell: a shape
//! is a distance like the ground's and the trees'.
//!
//! The list is asked "which of you reach this box?" for every column of
//! land that is made, so each shape is also listed under the squares of
//! 20 m it reaches. A shape that a later one of its kind covers whole is
//! taken out: digging in one place for a long time does not make the
//! list longer.
//!
//! With a save open (save.rs) the list is kept there, and read from
//! there a square at a time as the land round it is made.

use crate::save;
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use std::sync::RwLock;

/// A square of the index is this wide (cm).
const SQUARE: i32 = 2048;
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

/// The changes that have been asked for so far, under the squares
/// they reach: each with its number, which says the order they were
/// made in. With a save (save.rs), a square is read from it the first
/// time it is wanted, and what is added or taken out is kept there too.
#[derive(Default)]
struct Log {
    squares: HashMap<(i32, i32), Vec<(u64, Edit)>>,
    /// The next change's number, once known.
    next: Option<u64>,
}

fn squares_of(lo: IVec3, hi: IVec3) -> impl Iterator<Item = (i32, i32)> {
    (lo.z.div_euclid(SQUARE)..=hi.z.div_euclid(SQUARE)).flat_map(move |z| (lo.x.div_euclid(SQUARE)..=hi.x.div_euclid(SQUARE)).map(move |x| (x, z)))
}

impl Log {
    /// Whether nothing of the box from `lo` to `hi` has still to be read from the save.
    fn read(&self, lo: IVec3, hi: IVec3) -> bool {
        !save::is_open() || squares_of(lo, hi).all(|square| self.squares.contains_key(&square))
    }

    fn square(&mut self, square: (i32, i32)) -> &mut Vec<(u64, Edit)> {
        self.squares.entry(square).or_insert_with(|| save::square(square))
    }

    fn add(&mut self, edit: Edit) {
        let (lo, hi) = edit.bounds();
        let number = *self.next.get_or_insert_with(save::edits_made);
        self.next = Some(number + 1);
        save::keep_edits_made(number + 1);
        // (One it covers reaches no square that it does not reach itself.)
        for square in squares_of(lo, hi) {
            let kept = self.square(square);
            kept.retain(|(number, before)| {
                let covered = before.covered_by(&edit);
                if covered {
                    save::keep_edit(square, *number, None);
                }
                !covered
            });
            kept.push((number, edit));
            save::keep_edit(square, number, Some(edit));
        }
    }

    fn reaching(&self, lo: IVec3, hi: IVec3) -> Vec<Edit> {
        let mut found: Vec<(u64, Edit)> = squares_of(lo, hi).filter_map(|square| self.squares.get(&square)).flatten().copied().filter(|(_, edit)| edit.reaches(lo, hi)).collect();
        found.sort_unstable_by_key(|(number, _)| *number);
        found.dedup_by_key(|(number, _)| *number);
        found.into_iter().map(|(_, edit)| edit).collect()
    }
}

static LOG: RwLock<Option<Log>> = RwLock::new(None);

/// Makes an edit. (The streamer is told too, `Streamer::edited`: it shows the world as it was until then.)
pub fn add(edit: Edit) {
    LOG.write().unwrap().get_or_insert_default().add(edit);
}

/// The edits that reach the box from `lo` to `hi` (cm) and count in
/// cells `cell` cm wide (`Edit::shows`), in the order they were made.
pub fn reaching(lo: IVec3, hi: IVec3, cell: i32) -> Vec<Edit> {
    // (None is large enough to count: nothing is looked for, and a column of the widest cells is 4000 squares.)
    if LARGEST * 4.0 < cell as f32 {
        return Vec::new();
    }
    let shows = |edits: Vec<Edit>| edits.into_iter().filter(|edit| edit.shows(cell)).collect();
    if let Some(log) = LOG.read().unwrap().as_ref().filter(|log| log.read(lo, hi)) {
        return shows(log.reaching(lo, hi));
    }
    if !save::is_open() {
        return Vec::new();
    }
    let mut log = LOG.write().unwrap();
    let log = log.get_or_insert_default();
    for square in squares_of(lo, hi) {
        log.square(square);
    }
    shows(log.reaching(lo, hi))
}

/// Forgets every change, and the save with them: a new game.
pub fn erase() {
    *LOG.write().unwrap() = Some(Log { squares: HashMap::new(), next: Some(0) });
    save::erase();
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
        let mut log = Log { squares: HashMap::new(), next: Some(0) };
        log.add(edit(0, 20.0, Shape::Ball, None));
        log.add(edit(5000, 30.0, Shape::Block, Some(3)));
        log.add(edit(5, 10.0, Shape::Block, Some(3)));
        assert_eq!(log.reaching(IVec3::splat(-9000), IVec3::splat(9000)).len(), 3);
        // (A larger hole over the first: the first goes, the block in it stays, and still comes after the far block.)
        log.add(edit(3, 40.0, Shape::Ball, None));
        assert_eq!(log.reaching(IVec3::splat(-9000), IVec3::splat(9000)).len(), 3);
        let near = log.reaching(IVec3::splat(-50), IVec3::splat(50));
        assert_eq!(near, vec![edit(5, 10.0, Shape::Block, Some(3)), edit(3, 40.0, Shape::Ball, None)]);
        assert_eq!(log.reaching(IVec3::new(4960, -5, -5), IVec3::new(4975, 5, 5)), vec![edit(5000, 30.0, Shape::Block, Some(3))]);
        assert!(log.reaching(IVec3::new(2000, -5, -5), IVec3::new(2100, 5, 5)).is_empty());
        assert!((edit(0, 10.0, Shape::Block, None).distance(Vec3::new(13.0, 14.0, 0.0)) - 5.0).abs() < 1e-5);
    }
}
