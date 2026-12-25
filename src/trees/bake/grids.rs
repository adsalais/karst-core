//! A baked tree's cells for the land's octrees, on each ring's lattice.

use super::*;
use crate::world::rings::CHUNK;
use bytemuck::{Pod, Zeroable};
use std::sync::OnceLock;

/// The first level a tree's grid is baked for, and the first ring that
/// holds a baked tree by its grid. In the rings before it, with cells
/// of 1 and 2 cm, the land writes its wood from its skeleton
/// (`land::Column::trunks`).
///
/// (Loads of the start, two to three each: 9.5 to 9.9 s with the grids
/// from 16 cm, 9.2 to 9.4 s from 8, 9.1 to 9.2 s from 4, 8.9 to 9.4 s
/// from 2. On disk, the rows as the program has them: 36, 54, 137 and
/// 480 MB.)
pub const GRIDS_FROM: usize = 2;

/// What was baked of a tree for the land's octrees at one level: the
/// box its surface is in (lattice points, the last counted in; the
/// tree's foot at the corner of chunk (0, 0, 0)), and its rows, read
/// the first time a chunk of land wants them and kept from then on
/// (`Grid::rows`).
pub struct Grid {
    pub lo: glam::IVec3,
    pub hi: glam::IVec3,
    /// Which tree's it is, and at which level; how many stretches and how many points its rows are.
    pub(super) of: (usize, usize),
    pub(super) stretches: usize,
    pub(super) points: usize,
    pub(super) rows: OnceLock<Rows>,
}

/// The rows of a grid: of each row of its box along x, the stretches
/// of lattice points that are not plain air, a cell or more from the
/// tree. Of each point, how far it is from the tree's surface and
/// what the tree is made of there (`Tree::lattice`); but of a stretch
/// well inside the wood, nothing: every point of it is solid.
///
/// (First the chunks of the tree were kept, as the land keeps its own
/// on disk, chunk_bytes.rs, and a grid's rows made from them the first time
/// a chunk of land wanted it: of 58 s that the threads spent writing
/// the land's voxels in a load, 20 were spent on that, 6 making rows
/// and 14 waiting for another thread to have made them. And before,
/// each chunk of a grid unpacked whole when a chunk of land wanted
/// it, the last few kept by each thread: the start loaded in 262 s
/// for 6.5. A chunk of land with cells of 2.56 m has hundreds of trees
/// in it, each a few cells of a chunk of 275 000 points.)
#[derive(Default, PartialEq, Debug)]
pub(super) struct Rows {
    /// For each row, y by y and z by z in each: where its stretches begin in `stretches`, and after the last row where they end.
    pub(super) first: Vec<u32>,
    pub(super) stretches: Vec<RowStretch>,
    pub(super) lattice: Vec<i16>,
    made: Vec<[u8; 2]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct RowStretch {
    /// Where it begins along x, from the box's side.
    x: u16,
    /// How many points.
    len: u16,
    /// Where its points begin in `lattice` and `made`, or `SOLID`.
    pub(super) at: u32,
}

/// (In `RowStretch::at`: every point of the stretch is inside the tree, a cell or more from its surface, and of no cell that has a material.)
pub(super) const SOLID: u32 = u32::MAX;

impl Rows {
    /// The rows as they are kept: how many stretches each row has, a
    /// byte; where each stretch begins, and how long it is with whether
    /// it is solid in the highest bit; then the points' distances, their
    /// low bytes and their high, and the two bytes of what they are made
    /// of, each by themselves. Where a stretch's points begin is not
    /// said: they come one stretch after another.
    ///
    /// That is for whatever compresses them after, the store: 35 MB of
    /// lz4 for all the trees, for 61 of the rows as the program has
    /// them, and no longer to read: 65 ms for 64, on one thread. (Packed as
    /// an octree first they are 29 MB, and 305 ms.)
    pub(super) fn kept(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.first.len() + self.stretches.len() * 4 + self.lattice.len() * 4);
        out.extend(self.first.windows(2).map(|row| u8::try_from(row[1] - row[0]).expect("a row of a tree in 255 stretches at the most")));
        out.extend(self.stretches.iter().flat_map(|stretch| stretch.x.to_le_bytes()));
        out.extend(self.stretches.iter().flat_map(|stretch| {
            assert!(stretch.len < 1 << 15, "a stretch of a tree's row of {} points", stretch.len);
            (stretch.len | ((stretch.at == SOLID) as u16) << 15).to_le_bytes()
        }));
        out.extend(self.lattice.iter().map(|d| *d as u8));
        out.extend(self.lattice.iter().map(|d| (*d >> 8) as u8));
        out.extend(self.made.iter().map(|of| of[0]));
        out.extend(self.made.iter().map(|of| of[1]));
        out
    }

    /// And back: `rows` of them, of so many stretches and points.
    pub(super) fn from_kept(bytes: &[u8], rows: usize, stretches: usize, points: usize) -> Rows {
        let (counts, bytes) = bytes.split_at(rows);
        let (begin, bytes) = bytes.split_at(stretches * 2);
        let (long, bytes) = bytes.split_at(stretches * 2);
        let (low, bytes) = bytes.split_at(points);
        let (high, bytes) = bytes.split_at(points);
        let (material, way) = bytes.split_at(points);
        let mut sum = 0;
        let first = std::iter::once(0).chain(counts.iter().map(|&count| {
            sum += count as u32;
            sum
        }));
        let first = first.collect();
        let mut next = 0;
        let stretches = begin.chunks_exact(2).zip(long.chunks_exact(2)).map(|(x, long)| {
            let (x, long) = (u16::from_le_bytes([x[0], x[1]]), u16::from_le_bytes([long[0], long[1]]));
            let (solid, len) = (long >> 15 == 1, long & 0x7FFF);
            let at = if solid { SOLID } else { next };
            next += if solid { 0 } else { len as u32 };
            RowStretch { x, len, at }
        });
        Rows { first, stretches: stretches.collect(), lattice: low.iter().zip(high).map(|(&low, &high)| i16::from_le_bytes([low, high])).collect(), made: material.iter().zip(way).map(|(&material, &way)| [material, way]).collect() }
    }
}

/// The rows of a tree at one level, from the chunks the tree was
/// written in, and the box of its surface (`lo`, `hi`: lattice points,
/// the last counted in).
pub(super) fn rows_of(lo: glam::IVec3, hi: glam::IVec3, chunks: &[([i32; 3], crate::world::octree::Voxels)]) -> Rows {
    use crate::world::octree::{POINTS, UNIT, at};
    // Every point of every chunk that is not plain air, with its row and its place along it; then in order.
    // (A point on the side of two chunks is in both, or in the one that has anything: the nearer to the tree is kept.)
    let wide = hi - lo + 1;
    let mut points: Vec<(u64, i16, [u8; 2])> = Vec::new();
    for (chunk, voxels) in chunks {
        let Some(tree) = voxels.tree() else { continue };
        let (theirs, of) = tree.lattice();
        let corner = glam::IVec3::from(*chunk) * CHUNK - lo;
        let (from, to) = ((-corner).max(glam::IVec3::ZERO), (wide - 1 - corner).min(glam::IVec3::splat(POINTS as i32 - 1)));
        for y in from.y..=to.y {
            for z in from.z..=to.z {
                let row = ((z + corner.z) + wide.z * (y + corner.y)) as u64;
                for x in from.x..=to.x {
                    let j = at(x as usize, y as usize, z as usize);
                    if theirs[j] < UNIT as i16 {
                        points.push((row << 20 | (x + corner.x) as u64, theirs[j], [of[j].0, of[j].1]));
                    }
                }
            }
        }
    }
    points.sort_unstable();
    points.dedup_by_key(|point| point.0);
    let mut rows = Rows { first: Vec::with_capacity((wide.y * wide.z) as usize + 1), ..Rows::default() };
    let mut last = None;
    for (key, d, of) in points {
        let (row, x) = ((key >> 20) as usize, (key & 0xF_FFFF) as u16);
        while rows.first.len() <= row {
            rows.first.push(rows.stretches.len() as u32);
            last = None;
        }
        let solid = d == -(UNIT as i16) && of == [0, 0];
        match rows.stretches.last_mut().filter(|stretch| last == Some(x.wrapping_sub(1)) && (stretch.at == SOLID) == solid) {
            Some(stretch) => stretch.len += 1,
            None => rows.stretches.push(RowStretch { x, len: 1, at: if solid { SOLID } else { rows.lattice.len() as u32 } }),
        }
        if !solid {
            rows.lattice.push(d);
            rows.made.push(of);
        }
        last = Some(x);
    }
    rows.first.resize((wide.y * wide.z) as usize + 1, rows.stretches.len() as u32);
    rows
}

impl Grid {
    fn rows(&self) -> &Rows {
        self.rows.get_or_init(|| {
            let wide = self.hi - self.lo + 1;
            Rows::from_kept(&crate::store::baked(self.of.0, grid_part(self.of.1)), (wide.y * wide.z) as usize, self.stretches, self.points)
        })
    }

    /// What the grid has in the box from `lo` to `hi` (its own lattice
    /// points, the last counted in): `found` is given each stretch of
    /// points that are not plain air, where it begins, and of each
    /// point along x from there how far it is from the tree's surface
    /// and what the tree is made of there.
    #[inline]
    pub fn within(&self, lo: glam::IVec3, hi: glam::IVec3, found: &mut impl FnMut(glam::IVec3, &[i16], &[[u8; 2]])) {
        // (What is given of a stretch that is all solid: as many points at a time as a chunk is wide.)
        const INSIDE: ([i16; crate::world::octree::POINTS], [[u8; 2]; crate::world::octree::POINTS]) = ([-(crate::world::octree::UNIT as i16); crate::world::octree::POINTS], [[0; 2]; crate::world::octree::POINTS]);
        let (lo, hi) = (lo.max(self.lo), hi.min(self.hi));
        if lo.cmpgt(hi).any() {
            return;
        }
        let (rows, wide) = (self.rows(), self.hi - self.lo + 1);
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let row = ((z - self.lo.z) + wide.z * (y - self.lo.y)) as usize;
                for &RowStretch { x, len, at } in &rows.stretches[rows.first[row] as usize..rows.first[row + 1] as usize] {
                    let begins = self.lo.x + x as i32;
                    let (from, to) = (begins.max(lo.x), (begins + len as i32 - 1).min(hi.x));
                    if from > to {
                        continue;
                    }
                    if at == SOLID {
                        for from in (from..=to).step_by(INSIDE.0.len()) {
                            let count = (to - from + 1).min(INSIDE.0.len() as i32) as usize;
                            found(glam::IVec3::new(from, y, z), &INSIDE.0[..count], &INSIDE.1[..count]);
                        }
                    } else {
                        let range = at as usize + (from - begins) as usize..=at as usize + (to - begins) as usize;
                        found(glam::IVec3::new(from, y, z), &rows.lattice[range.clone()], &rows.made[range]);
                    }
                }
            }
        }
    }
}

/// The box of a grid, and how many stretches and points its rows are: none, the tree has no grid there.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct GridHead {
    pub(super) lo: [i32; 3],
    pub(super) hi: [i32; 3],
    pub(super) stretches: u32,
    pub(super) points: u32,
}
