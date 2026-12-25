//! A chunk as it is kept on disk: its octree in as few bytes as tell
//! it, and the same octree back, number for number.
//!
//! What the bytes leave out of the tree as the program has it
//! (octree.rs):
//!
//! - Where a node's children are. The nodes are in the order
//!   `octree::build` makes them, so that going through them in that
//!   order again finds every node's children where they were put
//!   (`replay`): a node is two bytes, which of its children hold
//!   anything and which of those are solid all through.
//! - A corner told eight times. A lattice point is a corner of up to
//!   eight cells, and each has its distance: here a point is told
//!   once, by the first cell that has it. A cell the surface passes
//!   through has two new points on average.
//!
//! Each kind of value is by itself (the nodes' first bytes, then their
//! second, the materials, the directions of the wood, the distances'
//! low bytes, their high bits), for whatever compresses them after:
//! the materials and the directions are long runs of one value.
//!
//! Measured on the trial wood (`--forest 100`), every chunk within 7 to
//! 14 chunks of the start at cells of 1 cm to 128 cm, 33.7 M surface
//! cells, each chunk compressed by itself:
//!
//! - 13.3 bytes a surface cell as the program has the tree; 5.2 here;
//!   2.6 after zstd at level 1 to 3 (11.6 to 12.4 for the program's
//!   tree after the same). Of those 2.6 the distances are 2.2.
//! - 0.06 to 0.16 ms a chunk to write, 0.09 to 0.24 ms to read (one
//!   thread), and zstd 0.02 to 0.06 ms and 0.01 to 0.03 ms more.
//!
//! Tried and dropped:
//!
//! - A distance in 8 bits, not 10: 2.1 bytes a cell after zstd for 2.6,
//!   but the tree is no longer the same one: the surface moves 0.003
//!   of a cell on average and up to 0.25 of one, where two corners are
//!   both next to nothing.
//! - A cell as a plane (which corners are inside, a byte; how far the
//!   plane is, a byte; its facing, two), as the rays have it: 6.7
//!   bytes a cell, 3.0 to 3.9 after zstd, and the surface 0.03 of a
//!   cell off on average and up to 0.47. Larger and worse.
//!
//! The shapes added to the world are kept so (shapes.rs, store.rs).

use crate::world::octree::{self, POINTS, Tree, Voxels, at};
use crate::world::rings::CHUNK_BITS;

/// Goes through a tree's nodes in the order `octree::build` made them,
/// for a tree whose cells' places are told `wide` (see octree.rs).
/// `node`: which of a node's children hold anything and which are solid
/// all through, by its place among the nodes. `first` is told, for each
/// node, its place and where the first of its other children is (among
/// the nodes, or among the surface cells if its children are cells);
/// `cell`, every surface cell, in the order they are kept: which it is
/// among the cells, and where.
fn replay(wide: u32, node: impl Fn(usize) -> (u8, u8), mut first: impl FnMut(usize, usize), mut cell: impl FnMut(usize, [usize; 3])) {
    let (mut nodes, mut cells) = (1, 0usize);
    let mut to_do = vec![(0, [0usize; 3], CHUNK_BITS)];
    while let Some((place, cube, level)) = to_do.pop() {
        let (present, solid) = node(place);
        let waiting = to_do.len();
        if level == 1 {
            cells = cells.next_multiple_of(1 << wide);
        }
        first(place, if level == 1 { cells >> wide } else { nodes });
        for c in (0..8).filter(|c| (present & !solid) >> c & 1 == 1) {
            let child = [cube[0] * 2 + (c & 1), cube[1] * 2 + (c >> 1 & 1), cube[2] * 2 + (c >> 2)];
            if level == 1 {
                cell(cells, child);
                cells += 1;
            } else {
                to_do.push((nodes, child, level - 1));
                nodes += 1;
            }
        }
        to_do[waiting..].reverse();
    }
}

/// The lattice points that are the corners of cell (x, y, z), numbered like a node's children.
fn corners([x, y, z]: [usize; 3]) -> [usize; 8] {
    std::array::from_fn(|c| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2)))
}

/// The chunk as bytes: 0 for an empty one, 1 for one solid all through;
/// else 2 (3 or 4 for one whose cells' places are told in twos or in
/// fours, see octree.rs), how many nodes, surface cells and lattice
/// points it has (four bytes each), and what is said at the top.
pub fn encode(voxels: &Voxels) -> Vec<u8> {
    let tree = match voxels {
        Voxels::Empty => return vec![0],
        Voxels::Solid => return vec![1],
        Voxels::Tree(tree) => &tree.0,
    };
    let (count, wide) = octree::head_of(tree[0]);
    let (nodes, cells) = tree[1..].split_at(count);
    // The points, each as the first cell that has it tells it.
    let mut seen = vec![false; POINTS * POINTS * POINTS];
    let (mut points, mut materials, mut axes) = (Vec::new(), Vec::new(), Vec::new());
    replay(wide, |place| (nodes[place] as u8, (nodes[place] >> 8) as u8), |_, _| {}, |which, cell| {
        let (distances, material, axis) = octree::unpacked(&cells[3 * which..]);
        materials.push(material);
        axes.push(axis);
        for (c, point) in corners(cell).into_iter().enumerate() {
            if !std::mem::replace(&mut seen[point], true) {
                points.push(distances[c]);
            }
        }
    });
    let mut out = vec![2 + wide as u8];
    for count in [count, materials.len(), points.len()] {
        out.extend((count as u32).to_le_bytes());
    }
    out.extend(nodes.iter().map(|word| *word as u8));
    out.extend(nodes.iter().map(|word| (*word >> 8) as u8));
    out.extend(materials);
    out.extend(axes);
    // (A distance is ten bits: the low eight, then the other two, four points to a byte.)
    out.extend(points.iter().map(|d| *d as u8));
    out.extend(points.chunks(4).map(|four| four.iter().enumerate().fold(0, |byte, (i, d)| byte | ((*d >> 8 & 3) as u8) << (2 * i))));
    out
}

/// The chunk `encode` made the bytes from. (Of bytes that `encode` did
/// not make it knows nothing: whatever keeps them answers for them.)
pub fn decode(bytes: &[u8]) -> Voxels {
    match bytes[0] {
        0 => return Voxels::Empty,
        1 => return Voxels::Solid,
        _ => {}
    }
    let count = |i: usize| u32::from_le_bytes(bytes[1 + 4 * i..5 + 4 * i].try_into().unwrap()) as usize;
    let (nodes, cells, points) = (count(0), count(1), count(2));
    let (present, rest) = bytes[13..].split_at(nodes);
    let (solid, rest) = rest.split_at(nodes);
    let (materials, rest) = rest.split_at(cells);
    let (axes, rest) = rest.split_at(cells);
    let (low, high) = rest.split_at(points);
    let wide = (bytes[0] - 2) as u32;
    let mut tree = vec![0; 1 + nodes];
    let mut places = Vec::with_capacity(cells);
    replay(wide, |place| (present[place], solid[place]), |place, first| tree[1 + place] = present[place] as u32 | (solid[place] as u32) << 8 | (first as u32) << 16, |which, cell| places.push((which, cell)));
    // (With the cells of nothing that are between them in a tree told wide.)
    tree.resize(1 + nodes + 3 * places.last().map_or(0, |last| last.0 + 1), 0);
    let mut lattice = vec![0; POINTS * POINTS * POINTS];
    let mut seen = vec![false; lattice.len()];
    let (mut next, mut foliage) = (0, false);
    for (which, (place, cell)) in places.into_iter().enumerate() {
        let corners = corners(cell);
        for &point in &corners {
            if !std::mem::replace(&mut seen[point], true) {
                // (Ten bits, the top one its sign.)
                lattice[point] = ((low[next] as u16 | ((high[next / 4] >> (2 * (next % 4)) & 3) as u16) << 8) as i16) << 6 >> 6;
                next += 1;
            }
        }
        foliage |= crate::world::terrain::foliage(materials[which]);
        tree[1 + nodes + 3 * place..][..3].copy_from_slice(&octree::pack(corners.map(|point| lattice[point]), materials[which], axes[which]));
    }
    tree[0] = octree::head(nodes, wide, foliage);
    Voxels::Tree(Tree(tree))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::land::Column;
    use crate::world::rings;
    use crate::world::terrain;

    /// A chunk comes back from its bytes the same, number for number:
    /// the land round Karst's start at three sizes of cell, a chunk made
    /// from finer ones, a ball of wood and of leaves with every
    /// direction of wood, and a chunk with nothing in it or full.
    #[test]
    fn a_chunk_comes_back_from_its_bytes_the_same() {
        let same = |voxels: &Voxels| match (voxels, decode(&encode(voxels))) {
            (Voxels::Empty, Voxels::Empty) | (Voxels::Solid, Voxels::Solid) => 0,
            (Voxels::Tree(a), Voxels::Tree(b)) => {
                assert!(a.0 == b.0, "not the same tree back");
                (a.0.len() - 1 - octree::head_of(a.0[0]).0) / 3
            }
            _ => panic!("not the same kind of chunk back"),
        };
        assert_eq!(same(&Voxels::Empty) + same(&Voxels::Solid), 0);
        let mut cells = 0;
        for l in [1usize, 3, 6] {
            let size = rings::chunk_size(l);
            let (cx, cz) = ((-9200i32).div_euclid(size), 46100i32.div_euclid(size));
            let column = Column::new(l, cx, cz);
            let all: Vec<Voxels> = column.chunks().map(|cy| column.voxels(cy)).collect();
            cells += all.iter().map(same).sum::<usize>();
            // (The chunk twice as wide that this column and its seven neighbours make.)
            let eight: Vec<Voxels> = (0..8).map(|c| Column::new(l, cx + (c & 1), cz + (c >> 2)).voxels(*column.chunks().start() + (c >> 1 & 1))).collect();
            cells += same(&octree::coarser(std::array::from_fn(|c| &eight[c])));
        }
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS).map(|i| (((glam::Vec3::new((i % POINTS) as f32, (i / (POINTS * POINTS)) as f32, (i / POINTS % POINTS) as f32) - 30.0).length() - 21.3).clamp(-1.0, 1.0) * octree::UNIT) as i16).collect();
        let ball = octree::build_with(&lattice, |x, y, z| (if y > 30 { terrain::LEAVES } else { terrain::BARK }, (x * 7 + y * 13 + z * 29) as u8));
        cells += same(&ball);
        // (And one with more surface cells than 16 bits number: every cell of it, their places told in fours.)
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS).map(|i| if i % POINTS % 2 == 0 { 40 + (i % 400) as i16 } else { -40 - (i % 400) as i16 }).collect();
        assert_eq!(same(&octree::build_with(&lattice, |x, y, z| (terrain::BARK, (x + y + z) as u8))), 1 << 18);
        assert!(cells > 20_000, "only {cells} surface cells were tried");
    }
}
