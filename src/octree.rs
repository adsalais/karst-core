//! A chunk of the world: an octree, and all there is to know of the chunk.
//! The land is written into it (land.rs); the mesh is made from it
//! (mesh.rs), and the rays go through it (shaders/mesh.wgsl).
//!
//! A cube of the tree is empty, solid all through, or divided in eight.
//! The smallest cubes are the cells. A cell the surface passes through
//! holds how far each of its eight corners is from the surface, and what
//! the surface is made of there: the surface is where that distance,
//! taken between the corners, is nothing.
//!
//! The tree is a list of numbers. The first is how many nodes there are;
//! then the nodes, the root first; then the surface cells, three numbers
//! each. A node has in its low byte which of its eight children hold
//! anything; in the next, which of those are solid all through; and in its
//! upper half where the first of its other children is: the place of a
//! node among the nodes, or for a node whose children are cells, of a
//! surface cell among those. Such children follow one another, in the
//! order of their bits. A child's bit is 1 for the upper half in x, 2 in
//! y, 4 in z.
//!
//! A surface cell's corners are numbered like a node's children. Each has
//! ten bits, three corners to a number: the distance in cells, from -1
//! (inside) to 1, times `UNIT`, plus 512. The material is in the top byte
//! of the third number.

use crate::rings::{CHUNK, CHUNK_BITS};
use glam::Vec3;

/// Lattice points along a chunk's edge: the corners of its cells.
pub const POINTS: usize = CHUNK as usize + 1;
/// A cell's width, as corner distances are kept.
pub const UNIT: f32 = 511.0;

/// The place of lattice point (x, y, z) in a chunk's list of them.
pub fn at(x: usize, y: usize, z: usize) -> usize {
    x + POINTS * (z + POINTS * y)
}

/// A cell the surface passes through.
pub struct Cell {
    /// How far each corner is from the surface, in cells: negative inside.
    pub corners: [f32; 8],
    pub material: u8,
}

pub struct Tree(pub Vec<u32>);

/// What a chunk holds.
pub enum Voxels {
    Empty,
    Solid,
    Tree(Tree),
}

impl Voxels {
    pub fn tree(&self) -> Option<&Tree> {
        match self {
            Voxels::Tree(tree) => Some(tree),
            _ => None,
        }
    }

    /// How far `p` (in cells, from the chunk's corner) is from the surface,
    /// in cells, negative inside. No further than a cell is told: 1 or -1.
    pub fn distance(&self, p: Vec3) -> f32 {
        match self {
            Voxels::Empty => 1.0,
            Voxels::Solid => -1.0,
            Voxels::Tree(tree) => tree.distance(p),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fill {
    Empty,
    Solid,
    Mixed,
}

/// The chunk whose lattice points are `lattice` from the surface (in
/// `UNIT`s to the cell, negative inside, see `at`), and whose surface in
/// cell (x, y, z) is made of `material(x, y, z)`.
pub fn build(lattice: &[i16], material: impl Fn(usize, usize, usize) -> u8) -> Voxels {
    let width = CHUNK as usize;
    let place = |i: usize, w: usize| [i % w, i / (w * w), i / w % w];
    let corners = |[x, y, z]: [usize; 3]| std::array::from_fn(|c| lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))]);
    // What every cube holds, level by level: the cells first, then cubes twice as wide, up to the chunk.
    let cells = (0..width * width * width)
        .map(|i| {
            let corners: [i16; 8] = corners(place(i, width));
            match corners.iter().filter(|&&d| d < 0).count() {
                0 => Fill::Empty,
                8 => Fill::Solid,
                _ => Fill::Mixed,
            }
        })
        .collect();
    let mut levels: Vec<Vec<Fill>> = vec![cells];
    for level in 1..=CHUNK_BITS as usize {
        let (w, below) = (width >> level, &levels[level - 1]);
        let fill = (0..w * w * w)
            .map(|i| {
                let first = child(below, w * 2, place(i, w), 0).0;
                if first != Fill::Mixed && (1..8).all(|c| child(below, w * 2, place(i, w), c).0 == first) { first } else { Fill::Mixed }
            })
            .collect();
        levels.push(fill);
    }
    match levels[CHUNK_BITS as usize][0] {
        Fill::Empty => return Voxels::Empty,
        Fill::Solid => return Voxels::Solid,
        Fill::Mixed => {}
    }
    // The nodes, a level at a time from the root, so that a node's children follow one another.
    let (mut nodes, mut cells) = (vec![0u32], Vec::new());
    let mut row = vec![(0usize, [0usize; 3])]; // the nodes of this level: which node, and which cube
    for level in (1..=CHUNK_BITS as usize).rev() {
        let (w, below) = (width >> (level - 1), &levels[level - 1]);
        let mut next = Vec::new();
        for (node, cube) in row {
            let first = if level == 1 { cells.len() / 3 } else { nodes.len() };
            assert!(first < 1 << 16, "a chunk's octree has too much in it for a node's 16 bits");
            let mut word = (first as u32) << 16;
            for c in 0..8 {
                match child(below, w, cube, c) {
                    (Fill::Empty, _) => {}
                    (Fill::Solid, _) => word |= 0x101 << c,
                    (Fill::Mixed, [x, y, z]) => {
                        word |= 1 << c;
                        if level == 1 {
                            cells.extend(pack(corners([x, y, z]), material(x, y, z)));
                        } else {
                            next.push((nodes.len(), [x, y, z]));
                            nodes.push(0);
                        }
                    }
                }
            }
            nodes[node] = word;
        }
        row = next;
    }
    let mut tree = vec![nodes.len() as u32];
    tree.extend(nodes);
    tree.extend(cells);
    Voxels::Tree(Tree(tree))
}

/// Child `c` of cube `cube`, in a level `w` cubes wide: what it holds, and which cube of that level it is.
fn child(level: &[Fill], w: usize, cube: [usize; 3], c: usize) -> (Fill, [usize; 3]) {
    let [x, y, z] = [cube[0] * 2 + (c & 1), cube[1] * 2 + (c >> 1 & 1), cube[2] * 2 + (c >> 2)];
    (level[x + w * (z + w * y)], [x, y, z])
}

/// A surface cell as its three numbers.
fn pack(corners: [i16; 8], material: u8) -> [u32; 3] {
    let mut words = [0, 0, (material as u32) << 24];
    for (c, d) in corners.into_iter().enumerate() {
        words[c / 3] |= ((d + 512) as u32) << (10 * (c % 3));
    }
    words
}

fn unpack(words: &[u32]) -> Cell {
    Cell { corners: std::array::from_fn(|c| ((words[c / 3] >> (10 * (c % 3)) & 1023) as f32 - 512.0) / UNIT), material: (words[2] >> 24) as u8 }
}

impl Tree {
    /// See `Voxels::distance`.
    fn distance(&self, p: Vec3) -> f32 {
        let last = Vec3::splat(CHUNK as f32 - 1.0);
        let cell = p.floor().clamp(Vec3::ZERO, last).as_uvec3();
        let (mut node, mut corner, mut width) = (0, glam::UVec3::ZERO, CHUNK as u32);
        loop {
            let (word, half) = (self.0[1 + node], width / 2);
            let upper = cell.cmpge(corner + half);
            let c = upper.bitmask();
            if word >> c & 1 == 0 {
                return 1.0;
            }
            if word >> (8 + c) & 1 == 1 {
                return -1.0;
            }
            corner += glam::UVec3::select(upper, glam::UVec3::splat(half), glam::UVec3::ZERO);
            let divided = word & !(word >> 8) & 0xFF;
            let which = (word >> 16) as usize + (divided & ((1 << c) - 1)).count_ones() as usize;
            if half == 1 {
                // In a cell the surface passes through: between its corners.
                let at = 1 + self.0[0] as usize + 3 * which;
                let (d, f) = (unpack(&self.0[at..at + 3]).corners, (p - corner.as_vec3()).clamp(Vec3::ZERO, Vec3::ONE));
                let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
                let along_x: [f32; 4] = std::array::from_fn(|i| along(d[i * 2], d[i * 2 + 1], f.x));
                return along(along(along_x[0], along_x[1], f.y), along(along_x[2], along_x[3], f.y), f.z);
            }
            (node, width) = (which, half);
        }
    }

    /// Calls `found` for every cell the surface passes through among the
    /// cells from `lo` to `hi` (both counted in).
    pub fn cells(&self, lo: [usize; 3], hi: [usize; 3], found: &mut dyn FnMut([usize; 3], Cell)) {
        self.walk(0, [0; 3], CHUNK as usize, lo, hi, found);
    }

    /// The same, in node `node`: the cube `width` cells wide at `corner`.
    fn walk(&self, node: usize, corner: [usize; 3], width: usize, lo: [usize; 3], hi: [usize; 3], found: &mut dyn FnMut([usize; 3], Cell)) {
        let word = self.0[1 + node];
        let (half, first) = (width / 2, (word >> 16) as usize);
        // (Its children that are neither empty nor solid.)
        let divided = word & !(word >> 8) & 0xFF;
        for c in (0..8).filter(|c| divided >> c & 1 == 1) {
            let at: [usize; 3] = std::array::from_fn(|i| corner[i] + half * (c >> i & 1));
            if (0..3).any(|i| at[i] > hi[i] || at[i] + half <= lo[i]) {
                continue;
            }
            let which = first + (divided & ((1 << c) - 1)).count_ones() as usize;
            if half == 1 {
                let cell = 1 + self.0[0] as usize + 3 * which;
                found(at, unpack(&self.0[cell..cell + 3]));
            } else {
                self.walk(which, at, half, lo, hi, found);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_gives_back_what_was_written_into_it() {
        // A slope with a ball on it, and a material that says which cell it was asked for.
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS)
            .map(|i| {
                let (x, y, z) = ((i % POINTS) as f32, (i / (POINTS * POINTS)) as f32, (i / POINTS % POINTS) as f32);
                let slope = y - (x + z) / 3.0 - 6.3;
                let ball = ((x - 30.0).powi(2) + (y - 40.0).powi(2) + (z - 30.0).powi(2)).sqrt() - 9.5;
                (slope.min(ball).clamp(-1.0, 1.0) * UNIT).round() as i16
            })
            .collect();
        let material = |x: usize, y: usize, z: usize| ((x * 7 + y * 3 + z) % 200) as u8;
        let Voxels::Tree(tree) = build(&lattice, material) else { panic!("neither empty nor solid") };
        let width = CHUNK as usize;
        let mut seen = vec![false; width * width * width];
        tree.cells([0; 3], [width - 1; 3], &mut |[x, y, z], cell| {
            seen[x + width * (z + width * y)] = true;
            assert_eq!(cell.material, material(x, y, z));
            for c in 0..8 {
                assert_eq!((cell.corners[c] * UNIT).round() as i16, lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))], "cell {x} {y} {z}, corner {c}");
            }
        });
        // Every cell with corners on both sides of the surface was given, and no other.
        for (i, &seen) in seen.iter().enumerate() {
            let (x, y, z) = (i % width, i / (width * width), i / width % width);
            let inside = (0..8).filter(|c| lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] < 0).count();
            assert_eq!(seen, inside != 0 && inside != 8, "cell {x} {y} {z}");
        }
        // Between the corners of a cell the surface passes through, the distance is between theirs.
        let voxels = Voxels::Tree(Tree(tree.0.clone()));
        for i in (0..seen.len()).filter(|&i| seen[i]).step_by(97) {
            let (x, y, z) = (i % width, i / (width * width), i / width % width);
            let corner = |c: usize| lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] as f32 / UNIT;
            for c in 0..8 {
                let p = Vec3::new((x + (c & 1)) as f32, (y + (c >> 1 & 1)) as f32, (z + (c >> 2)) as f32);
                // (A hair inside the cell, to be in it and not in the next.)
                let inside = p + (Vec3::new(x as f32, y as f32, z as f32) + 0.5 - p) * 1e-3;
                assert!((voxels.distance(inside) - corner(c)).abs() < 0.01, "cell {x} {y} {z}, corner {c}: {} for {}", voxels.distance(inside), corner(c));
            }
        }
        assert_eq!((voxels.distance(Vec3::new(5.5, 60.5, 5.5)), voxels.distance(Vec3::new(5.5, 1.5, 5.5))), (1.0, -1.0));
        // And only those asked for.
        let mut count = 0;
        tree.cells([10, 0, 10], [11, width - 1, 11], &mut |at, _| {
            assert!((10..=11).contains(&at[0]) && (10..=11).contains(&at[2]));
            count += 1;
        });
        assert!(count >= 4);
        assert!(matches!(build(&vec![5; lattice.len()], material), Voxels::Empty) && matches!(build(&vec![-5; lattice.len()], material), Voxels::Solid));
    }
}
