//! A chunk's voxels as an octree, for rays: which of its cells are solid.
//!
//! A node is one number: in its low byte, which of its eight children hold
//! anything; in the next, which of those are solid all through; then where
//! its first child that is neither empty nor all solid is, counted in nodes
//! from the tree's root. Such children follow one another, in the order of
//! their bits. A child's bit is 1 for the upper half in x, 2 in y, 4 in z.
//! The children of the last nodes are the cells themselves.

use crate::rings::CHUNK_BITS;

/// What a chunk holds, for the rays.
pub enum Voxels {
    Empty,
    Solid,
    /// Its octree: the root first.
    Tree(Vec<u32>),
}

#[derive(Clone, Copy, PartialEq)]
enum Fill {
    Empty,
    Solid,
    Mixed,
}

/// The octree of a chunk whose cell (x, y, z) is solid where `solid` says so.
pub fn build(solid: impl Fn(usize, usize, usize) -> bool) -> Voxels {
    // What every cube holds, level by level: the cells first, then cubes twice as wide, up to the chunk.
    let width = 1usize << CHUNK_BITS;
    let mut levels: Vec<Vec<Fill>> = vec![(0..width * width * width).map(|i| if solid(i % width, i / (width * width), i / width % width) { Fill::Solid } else { Fill::Empty }).collect()];
    for level in 1..=CHUNK_BITS as usize {
        let (w, below) = (width >> level, &levels[level - 1]);
        let fill = (0..w * w * w)
            .map(|i| {
                let first = child(below, w * 2, [i % w, i / (w * w), i / w % w], 0);
                if first != Fill::Mixed && (1..8).all(|c| child(below, w * 2, [i % w, i / (w * w), i / w % w], c) == first) { first } else { Fill::Mixed }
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
    let mut nodes = vec![0u32];
    let mut row = vec![(0usize, [0usize; 3])];   // the nodes of this level: where in `nodes`, and which cube
    for level in (1..=CHUNK_BITS as usize).rev() {
        let (w, below) = (width >> (level - 1), &levels[level - 1]);
        let mut next = Vec::new();
        for (node, cube) in row {
            let mut word = (nodes.len() as u32) << 16;
            assert!(nodes.len() < 1 << 16, "a chunk's octree has too many nodes for a node's 16 bits");
            for c in 0..8 {
                match child(below, w, cube, c) {
                    Fill::Empty => {}
                    Fill::Solid => word |= 0x101 << c,
                    Fill::Mixed => {
                        word |= 1 << c;
                        next.push((nodes.len(), [cube[0] * 2 + (c & 1), cube[1] * 2 + (c >> 1 & 1), cube[2] * 2 + (c >> 2)]));
                        nodes.push(0);
                    }
                }
            }
            nodes[node] = word;
        }
        row = next;
    }
    Voxels::Tree(nodes)
}

/// What child `c` of cube `cube` holds, in a level `w` cubes wide.
fn child(level: &[Fill], w: usize, cube: [usize; 3], c: usize) -> Fill {
    level[cube[0] * 2 + (c & 1) + w * (cube[2] * 2 + (c >> 2) + w * (cube[1] * 2 + (c >> 1 & 1)))]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Is the cell solid, by the tree? (As the shader walks it.)
    fn lookup(nodes: &[u32], x: usize, y: usize, z: usize) -> bool {
        let mut node = 0;
        for level in (0..CHUNK_BITS).rev() {
            let c = (x >> level & 1) | (y >> level & 1) << 1 | (z >> level & 1) << 2;
            let word = nodes[node];
            if word >> c & 1 == 0 {
                return false;
            }
            if word >> (8 + c) & 1 == 1 {
                return true;
            }
            let mixed = (word & !(word >> 8)) & 0xFF;
            node = (word >> 16) as usize + (mixed & ((1 << c) - 1)).count_ones() as usize;
        }
        unreachable!("a cell is empty or solid")
    }

    #[test]
    fn the_tree_says_what_the_cells_are() {
        let width = 1usize << CHUNK_BITS;
        // A slope with a hole in it.
        let solid = |x: usize, y: usize, z: usize| y * 3 < x + z + 20 && (x as i32 - 30).pow(2) + (y as i32 - 12).pow(2) + (z as i32 - 30).pow(2) > 50;
        let Voxels::Tree(nodes) = build(solid) else { panic!("neither empty nor solid") };
        for i in 0..width * width * width {
            let (x, y, z) = (i % width, i / (width * width), i / width % width);
            assert_eq!(lookup(&nodes, x, y, z), solid(x, y, z), "cell {x} {y} {z}");
        }
        assert!(matches!(build(|_, _, _| false), Voxels::Empty) && matches!(build(|_, _, _| true), Voxels::Solid));
    }
}
