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
//! It is in memory only, until there is a save to keep it in.

use glam::{IVec3, Vec3};
use std::collections::HashMap;
use std::sync::RwLock;

/// A square of the index is this wide (cm).
const SQUARE: i32 = 2048;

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

#[derive(Default)]
struct Log {
    edits: Vec<Edit>,
    /// For each square, the edits that reach it: their places in `edits`, first to last.
    squares: HashMap<(i32, i32), Vec<u32>>,
}

impl Log {
    fn squares_of(edit: &Edit) -> impl Iterator<Item = (i32, i32)> {
        let (lo, hi) = edit.bounds();
        (lo.z.div_euclid(SQUARE)..=hi.z.div_euclid(SQUARE)).flat_map(move |z| (lo.x.div_euclid(SQUARE)..=hi.x.div_euclid(SQUARE)).map(move |x| (x, z)))
    }

    fn add(&mut self, edit: Edit) {
        let covered: Vec<u32> = Log::squares_of(&edit).filter_map(|square| self.squares.get(&square)).flatten().copied().filter(|&i| self.edits[i as usize].covered_by(&edit)).collect();
        if !covered.is_empty() {
            let mut i = 0;
            self.edits.retain(|_| {
                i += 1;
                !covered.contains(&(i - 1))
            });
            self.squares.clear();
            for i in 0..self.edits.len() {
                Log::squares_of(&self.edits[i]).for_each(|square| self.squares.entry(square).or_default().push(i as u32));
            }
        }
        Log::squares_of(&edit).for_each(|square| self.squares.entry(square).or_default().push(self.edits.len() as u32));
        self.edits.push(edit);
    }

    fn reaching(&self, lo: IVec3, hi: IVec3) -> Vec<Edit> {
        let mut found: Vec<u32> = (lo.z.div_euclid(SQUARE)..=hi.z.div_euclid(SQUARE)).flat_map(|z| (lo.x.div_euclid(SQUARE)..=hi.x.div_euclid(SQUARE)).map(move |x| (x, z))).filter_map(|square| self.squares.get(&square)).flatten().copied().collect();
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|i| self.edits[i as usize]).filter(|edit| {
            let (from, to) = edit.bounds();
            from.cmple(hi).all() && to.cmpge(lo).all()
        }).collect()
    }
}

static LOG: RwLock<Option<Log>> = RwLock::new(None);

/// Makes an edit. (The streamer is told too, `Streamer::edited`: it shows the world as it was until then.)
pub fn add(edit: Edit) {
    LOG.write().unwrap().get_or_insert_default().add(edit);
}

/// The edits that reach the box from `lo` to `hi` (cm), in the order they were made.
pub fn reaching(lo: IVec3, hi: IVec3) -> Vec<Edit> {
    LOG.read().unwrap().as_ref().map_or(Vec::new(), |log| log.reaching(lo, hi))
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
        assert_eq!(log.edits.len(), 3);
        // (A larger hole over the first: the first goes, the block in it stays, and still comes after the far block.)
        log.add(edit(3, 40.0, Shape::Ball, None));
        assert_eq!(log.edits.len(), 3);
        let near = log.reaching(IVec3::splat(-50), IVec3::splat(50));
        assert_eq!(near, vec![edit(5, 10.0, Shape::Block, Some(3)), edit(3, 40.0, Shape::Ball, None)]);
        assert_eq!(log.reaching(IVec3::new(4960, -5, -5), IVec3::new(4975, 5, 5)), vec![edit(5000, 30.0, Shape::Block, Some(3))]);
        assert!(log.reaching(IVec3::new(2000, -5, -5), IVec3::new(2100, 5, 5)).is_empty());
        assert!((edit(0, 10.0, Shape::Block, None).distance(Vec3::new(13.0, 14.0, 0.0)) - 5.0).abs() < 1e-5);
    }
}
