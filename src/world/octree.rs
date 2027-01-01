//! A chunk of the world: an octree, and all there is to know of the chunk.
//! The land is written into it (land.rs); the mesh is made from it
//! (mesh.rs, mesher.rs), and the rays go through it (shaders/rays.wgsl).
//!
//! A cube of the tree is empty, solid all through, or divided in eight.
//! The smallest cubes are the cells. A cell the surface passes through
//! holds how far each of its eight corners is from the surface, and what
//! the surface is made of there: the surface is where that distance,
//! taken between the corners, is nothing.
//!
//! The tree is a list of numbers. The first is how many nodes there are
//! (and its top bit, `FOLIAGE`, whether any of its cells is foliage: a ray
//! that is only counting foliage goes by a chunk that has none in one step);
//! then the nodes, the root first (in what order: `build`); then the surface cells, three numbers
//! each. A node has in its low byte which of its eight children hold
//! anything; in the next, which of those are solid all through; and in its
//! upper half where the first of its other children is: the place of a
//! node among the nodes, or for a node whose children are cells, of a
//! surface cell among those. Such children follow one another, in the
//! order of their bits. A child's bit is 1 for the upper half in x, 2 in
//! y, 4 in z.
//!
//! A place is 16 bits, enough for the nodes (37 449 at the most) but not
//! for the cells of a chunk with more than 65 536 surface cells, which
//! thick foliage does have (65 540 in a chunk of forest with cells of
//! 16 cm). Such a chunk says so in two bits of its first number (`wide`):
//! the places of its cells are told in twos or in fours, and the cells of
//! each node start at such a place, with one to three cells of nothing
//! before them where needed. In fours every chunk fits, whatever is in
//! it. Any other chunk is as it would be without this.
//!
//! A surface cell's corners are numbered like a node's children. Each has
//! ten bits, three corners to a number: the distance in cells, from -1
//! (inside) to 1, times `UNIT`, plus 512. The material is in the top byte
//! of the third number. In the eight bits left over (the top two of the
//! first number, of the second, and four of the third) is the direction
//! of the wood, for a cell of a tree (`trees::axis_code`; 0: none).
//!
//! The graphics card has the same tree with one number a cell, for the
//! rays: the plane nearest to the cell's corners (`Tree::for_rays`).

use crate::world::rings::{CHUNK, CHUNK_BITS};
use glam::{Vec3, Vec4};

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
    /// The direction of the wood it is of (`trees::axis_code`), or 0: the bark runs along it.
    pub axis: u8,
}

impl Cell {
    /// How the distance grows along each axis (cells a cell), and what it is in the middle.
    /// (A corner a cell or more away only says that much: on steep ground some are, in one cell and not in the next, and all lee sides of dunes were mottled where the
    /// sun grazes them. So those are put where the others say they are. Left out instead, one edge told alone of a sharp crest, and teeth stood along it.)
    pub fn slope(&self) -> (Vec3, f32) {
        let place = |c: usize| Vec3::new((c & 1) as f32 - 0.5, (c >> 1 & 1) as f32 - 0.5, (c >> 2) as f32 - 0.5);
        // (All four at once, as every cell of the land comes here twice: what each corner adds to the slope, and to the middle.)
        const W: f32 = 0.25;
        const ADDS: [Vec4; 8] = [
            Vec4::new(-W, -W, -W, 0.125), Vec4::new(W, -W, -W, 0.125), Vec4::new(-W, W, -W, 0.125), Vec4::new(W, W, -W, 0.125),
            Vec4::new(-W, -W, W, 0.125), Vec4::new(W, -W, W, 0.125), Vec4::new(-W, W, W, 0.125), Vec4::new(W, W, W, 0.125),
        ];
        let (mut sum, mut cut) = (Vec4::ZERO, 0u32);
        for (c, &d) in self.corners.iter().enumerate() {
            sum += d * ADDS[c];
            cut |= ((d.abs() > 0.997) as u32) << c;
        }
        let (slope, middle) = (sum.truncate(), sum.w);
        let plain = (slope, middle);
        let mut found = plain;
        if cut != 0 {
            let mut corners = self.corners;
            for _ in 0..4 {
                let (was, mut moved) = (found, false);
                for c in (0..8usize).filter(|c| cut >> c & 1 == 1) {
                    let told = self.corners[c].signum();
                    let by = told * (told * (was.1 + was.0.dot(place(c)))).clamp(1.0, 1.8) - corners[c];
                    if by.abs() > 0.004 {
                        corners[c] += by;
                        (found, moved) = ((found.0 + by * place(c) * 0.5, found.1 + by / 8.0), true);
                    }
                }
                if !moved {
                    break;
                }
            }
            // (Where the surface is bent within the cell, as a crest, no plane tells it: there it stays as it was.)
            if found != plain {
                let off = (0..8usize).filter(|c| cut >> c & 1 == 0).map(|c| (self.corners[c] - found.1 - found.0.dot(place(c))).abs()).fold(0.0, f32::max);
                let trust = ((0.14 - off) / 0.10).clamp(0.0, 1.0);
                found = (plain.0.lerp(found.0, trust), plain.1 + (found.1 - plain.1) * trust);
            }
        }
        found
    }
}

#[derive(Clone)]
pub struct Tree(pub Vec<u32>);

/// What a chunk holds.
#[derive(Clone)]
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

/// The bit of a tree's first number that says it has foliage in it.
pub(crate) const FOLIAGE: u32 = 1 << 31;

/// A tree's first number: how many nodes it has, how wide the places of
/// its cells are told (0: one by one; 1: in twos; 2: in fours), and
/// whether any of its cells is foliage.
pub(crate) fn head(nodes: usize, wide: u32, foliage: bool) -> u32 {
    nodes as u32 | wide << 29 | if foliage { FOLIAGE } else { 0 }
}

/// How many nodes a tree has and how wide the places of its cells are told, from its first number.
pub(crate) fn head_of(head: u32) -> (usize, u32) {
    ((head & 0xFFFF) as usize, head >> 29 & 3)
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
    build_with(lattice, |x, y, z| (material(x, y, z), 0))
}

/// The same, with the wood's direction in each cell beside its material.
///
/// A cube that is solid all through is one bit in its parent, however
/// large: the inside of a trunk or of the ground takes no node and no
/// cell. Only the cells the surface passes through are kept.
pub fn build_with(lattice: &[i16], material: impl Fn(usize, usize, usize) -> (u8, u8)) -> Voxels {
    let width = CHUNK as usize;
    let corners = |[x, y, z]: [usize; 3]| std::array::from_fn(|c| lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))]);
    // What every cube holds, level by level: the cells first, then cubes twice as wide, up to the chunk.
    // (A row of cells at a time, from the four rows of lattice points along it: a distance is inside if it is below nothing.)
    let mut cells = vec![Fill::Empty; width * width * width];
    // (The four rows are put together point by point first, then two
    // points make a cell: loops the compiler turns into wide ones.)
    let (mut any, mut all) = ([0i16; POINTS], [0i16; POINTS]);
    for (row, cells) in cells.chunks_exact_mut(width).enumerate() {
        let (y, z) = (row / width, row % width);
        let rows = [at(0, y, z), at(0, y, z + 1), at(0, y + 1, z), at(0, y + 1, z + 1)].map(|i| &lattice[i..i + POINTS]);
        for x in 0..POINTS {
            any[x] = rows[0][x] | rows[1][x] | rows[2][x] | rows[3][x];
            all[x] = rows[0][x] & rows[1][x] & rows[2][x] & rows[3][x];
        }
        for (x, cell) in cells.iter_mut().enumerate() {
            *cell = if all[x] & all[x + 1] < 0 { Fill::Solid } else if any[x] | any[x + 1] < 0 { Fill::Mixed } else { Fill::Empty };
        }
    }
    let mut levels: Vec<Vec<Fill>> = vec![cells];
    for level in 1..=CHUNK_BITS as usize {
        let (w, below) = (width >> level, &levels[level - 1]);
        let mut fill = Vec::with_capacity(w * w * w);
        for y in 0..w {
            for z in 0..w {
                // (A cube's eight children are two and two in four rows of the level below.)
                let rows = [(2 * y, 2 * z), (2 * y, 2 * z + 1), (2 * y + 1, 2 * z), (2 * y + 1, 2 * z + 1)].map(|(y, z)| &below[2 * w * (z + 2 * w * y)..][..2 * w]);
                for x in 0..w {
                    let first = rows[0][2 * x];
                    let same = rows.iter().all(|r| r[2 * x] == first && r[2 * x + 1] == first);
                    fill.push(if same { first } else { Fill::Mixed });
                }
            }
        }
        levels.push(fill);
    }
    match levels[CHUNK_BITS as usize][0] {
        Fill::Empty => return Voxels::Empty,
        Fill::Solid => return Voxels::Solid,
        Fill::Mixed => {}
    }
    // The nodes: a node's children follow one another, and after them
    // comes all that is under the first of them, then all that is under
    // the second, and so on, so that what is near in the chunk is near in
    // the list. Measured against a level at a time from the root, same
    // pictures, alternating runs: the light pass 1.68 ms either way under
    // the usual sun, 4.56 to 4.58 ms against 4.57 to 4.62 under a low
    // one (one run of four at 4.75), the voxel view 2.83 to 2.86 ms
    // against 2.88 to 2.89. Kept for when there are more rays.
    //
    // (Made again with the places of its cells told in twos, then in
    // fours, if they do not fit: `wide`, see the top.)
    let mut wide = 0;
    let (nodes, cells, foliage) = 'made: loop {
        let (mut nodes, mut cells, mut foliage) = (vec![0u32], Vec::new(), false);
        let mut to_do = vec![(0usize, [0usize; 3], CHUNK_BITS as usize)]; // which node, which cube, and its level
        while let Some((node, cube, level)) = to_do.pop() {
            let (w, below) = (width >> (level - 1), &levels[level - 1]);
            if level == 1 {
                cells.resize(cells.len().next_multiple_of(3 << wide), 0);
            }
            let (first, waiting) = (if level == 1 { cells.len() / 3 >> wide } else { nodes.len() }, to_do.len());
            if first >= 1 << 16 {
                wide += 1;
                continue 'made;
            }
            let mut word = (first as u32) << 16;
            for c in 0..8 {
                match child(below, w, cube, c) {
                    (Fill::Empty, _) => {}
                    (Fill::Solid, _) => word |= 0x101 << c,
                    (Fill::Mixed, [x, y, z]) => {
                        word |= 1 << c;
                        if level == 1 {
                            let (material, axis) = material(x, y, z);
                            foliage |= crate::world::terrain::foliage(material);
                            cells.extend(pack(corners([x, y, z]), material, axis));
                        } else {
                            to_do.push((nodes.len(), [x, y, z], level - 1));
                            nodes.push(0);
                        }
                    }
                }
            }
            nodes[node] = word;
            // (The first of its children is the next to be gone into.)
            to_do[waiting..].reverse();
        }
        break (nodes, cells, foliage);
    };
    let mut tree = vec![head(nodes.len(), wide, foliage)];
    tree.extend(nodes);
    tree.extend(cells);
    Voxels::Tree(Tree(tree))
}

/// The chunk with cells twice as wide that the eight chunks `finer` make
/// together (numbered like a node's children), from their octrees alone.
///
/// Its lattice points are every other one of theirs. Where theirs is a
/// corner of a cell the surface passes through, they know how far it is.
/// But that is a cell from the surface at most, half a cell of the
/// coarser chunk, and its own cells want a whole one: further out, the
/// distance is carried on in a straight line from where the surface
/// crosses the lattice (`carried`), so that the surface crosses the
/// coarser chunk's lattice at the same places. Elsewhere only the side
/// is known.
///
/// The material of one of its cells is that of a cell of theirs in it
/// that the surface passes through.
///
/// Nothing calls it yet: it is for when the world can be changed, and a
/// change made in the finest ring must reach the coarser ones. For land
/// that nobody has touched it is no shortcut: measured, 13 to 16 ms a
/// chunk against 6 to 7 ms to write the same chunk from the land.
/// Against that chunk its surface is 0.001 to 0.002 of a cell off on
/// average, and 0.002 to 0.003 when made through three rings.
#[allow(dead_code)]
pub fn coarser(finer: [&Voxels; 8]) -> Voxels {
    let (chunk, far) = (CHUNK as usize, UNIT as i16);
    // The eight chunks' lattice as one, with `far` or -`far` where only the side is known.
    let points = 2 * chunk + 1;
    let fine_at = |x: usize, y: usize, z: usize| x + points * (z + points * y);
    let mut fine = vec![0i16; points * points * points];
    let mut materials = vec![0u8; chunk * chunk * chunk];
    let from = |c: usize| [chunk * (c & 1), chunk * (c >> 1 & 1), chunk * (c >> 2)];
    for (c, voxels) in finer.iter().enumerate() {
        let from = from(c);
        let mut fill = |corner: [usize; 3], width: usize, solid: bool| {
            let lo: [usize; 3] = std::array::from_fn(|i| from[i] + corner[i]);
            for y in lo[1]..=lo[1] + width {
                for z in lo[2]..=lo[2] + width {
                    fine[fine_at(lo[0], y, z)..=fine_at(lo[0] + width, y, z)].fill(if solid { -far } else { far });
                }
            }
        };
        match voxels {
            Voxels::Empty => fill([0; 3], chunk, false),
            Voxels::Solid => fill([0; 3], chunk, true),
            Voxels::Tree(tree) => tree.leaves(0, [0; 3], chunk, &mut fill),
        }
    }
    // (After all the cubes that are empty or solid: a corner they share with a cell the surface passes through is the cell's.)
    for (c, tree) in finer.iter().enumerate().filter_map(|(c, v)| Some((c, v.tree()?))) {
        let from = from(c);
        tree.cells([0; 3], [chunk - 1; 3], &mut |cell, found| {
            let [x, y, z]: [usize; 3] = std::array::from_fn(|i| from[i] + cell[i]);
            for (c, d) in found.corners.into_iter().enumerate() {
                fine[fine_at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] = (d * UNIT).round() as i16;
            }
            materials[x / 2 + chunk * (z / 2 + chunk * (y / 2))] = found.material;
        });
    }
    // A point that is a cell or more from the surface: if the surface crosses the lattice between it and the next point of the coarser chunk along an axis, both ends of that crossing are known, and the distance is carried on from them in a straight line. The nearest of what the six ways give.
    let carried = |p: [usize; 3], d: i16| {
        let mut best = 2 * far as i32;
        for way in 0..6 {
            let step = |n: usize| {
                let mut q = p;
                q[way / 2] = if way & 1 == 0 { q[way / 2].checked_sub(n)? } else { Some(q[way / 2] + n).filter(|&x| x < points)? };
                Some(fine[fine_at(q[0], q[1], q[2])] as i32)
            };
            let (Some(one), Some(two)) = (step(1), step(2)) else { continue };
            if (one < 0) != (d < 0) {
                best = best.min(far as i32);
            } else if (two < 0) != (d < 0) {
                best = best.min((2 * one - two).abs());
            }
        }
        if d < 0 { -best } else { best }
    };
    let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS)
        .map(|i| {
            let p = [i % POINTS * 2, i / (POINTS * POINTS) * 2, i / POINTS % POINTS * 2];
            let d = fine[fine_at(p[0], p[1], p[2])];
            // (In cells twice as wide, half as far.)
            (if d.abs() < far { d as i32 } else { carried(p, d) } / 2) as i16
        })
        .collect();
    build(&lattice, |x, y, z| materials[x + chunk * (z + chunk * y)])
}

/// Child `c` of cube `cube`, in a level `w` cubes wide: what it holds, and which cube of that level it is.
fn child(level: &[Fill], w: usize, cube: [usize; 3], c: usize) -> (Fill, [usize; 3]) {
    let [x, y, z] = [cube[0] * 2 + (c & 1), cube[1] * 2 + (c >> 1 & 1), cube[2] * 2 + (c >> 2)];
    (level[x + w * (z + w * y)], [x, y, z])
}

/// A surface cell as its three numbers.
pub(crate) fn pack(corners: [i16; 8], material: u8, axis: u8) -> [u32; 3] {
    let axis = axis as u32;
    let mut words = [(axis & 3) << 30, (axis >> 2 & 3) << 30, (material as u32) << 24 | (axis >> 4) << 20];
    for (c, d) in corners.into_iter().enumerate() {
        words[c / 3] |= ((d + 512) as u32) << (10 * (c % 3));
    }
    words
}

/// A surface cell's corners as they were given to `pack`, its material and the direction of its wood.
pub(crate) fn unpacked(words: &[u32]) -> ([i16; 8], u8, u8) {
    (std::array::from_fn(|c| (words[c / 3] >> (10 * (c % 3)) & 1023) as i16 - 512), (words[2] >> 24) as u8, (words[0] >> 30 | (words[1] >> 30) << 2 | (words[2] >> 20 & 15) << 4) as u8)
}

#[inline]
fn unpack(words: &[u32]) -> Cell {
    Cell { corners: std::array::from_fn(|c| ((words[c / 3] >> (10 * (c % 3)) & 1023) as f32 - 512.0) / UNIT), material: (words[2] >> 24) as u8, axis: (words[0] >> 30 | (words[1] >> 30) << 2 | (words[2] >> 20 & 15) << 4) as u8 }
}

/// How far from the middle of a cell its plane can be told to be, in cells (sent to the shaders).
pub const PLANE_REACH: f32 = 0.9;

impl Tree {
    /// The tree as the rays have it: the same first number and nodes,
    /// and one number a cell in place of three. A cell is the plane
    /// nearest to its corners: in the low byte how far the middle of
    /// the cell is from it (from -`PLANE_REACH` to `PLANE_REACH` of a
    /// cell, negative inside); in the next two the way it faces, as a
    /// point of an octahedron folded flat; in the top one the material.
    /// (Not the direction of the wood: that is for the mesh.)
    ///
    /// A ray is tested against the surface in a cell, not against the
    /// cell's eight corners: with planes, 0 to 30 pixels of six views
    /// were more than 24 levels off, bare twigs among them. The mesh is
    /// made from the corners, which is why the program keeps them.
    pub fn for_rays(&self) -> Vec<u32> {
        let first = 1 + head_of(self.0[0]).0;
        let mut out = self.0[..first].to_vec();
        out.extend(self.0[first..].chunks_exact(3).map(|words| {
            let cell = unpack(words);
            let (slope, middle) = cell.slope();
            // (A cell with no slope: a sheet thinner than itself. Level, where its corners are on average.)
            let (n, middle) = if slope.length() < 1e-3 { (Vec3::Y, middle) } else { (slope.normalize(), middle / slope.length()) };
            let mut o = n.truncate() / (n.x.abs() + n.y.abs() + n.z.abs());
            if n.z < 0.0 {
                o = (1.0 - glam::Vec2::new(o.y.abs(), o.x.abs())) * glam::Vec2::new(if o.x < 0.0 { -1.0 } else { 1.0 }, if o.y < 0.0 { -1.0 } else { 1.0 });
            }
            // (Rounded by hand: `round` is a call.)
            let byte = |v: f32| {
                let v = (v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0;
                v as u32 + (v - v as u32 as f32 >= 0.5) as u32
            };
            byte(middle / PLANE_REACH) | byte(o.x) << 8 | byte(o.y) << 16 | (crate::world::terrain::unframed(cell.material) as u32) << 24
        }));
        out
    }

    /// How far each of the chunk's lattice points is from the surface
    /// (see `build`): what its cells say of their corners, and a whole
    /// cell inside or outside where no cell says. And beside each, the
    /// material and the direction of wood of a cell it is a corner of
    /// (0, 0 where it is of none).
    pub fn lattice(&self) -> (Vec<i16>, Vec<(u8, u8)>) {
        let far = UNIT as i16;
        let mut lattice = vec![far; POINTS * POINTS * POINTS];
        let mut made = vec![(0, 0); lattice.len()];
        self.leaves(0, [0; 3], CHUNK as usize, &mut |[x, y, z], width, solid| {
            for y in y..=y + width {
                for z in z..=z + width {
                    lattice[at(x, y, z)..=at(x + width, y, z)].fill(if solid { -far } else { far });
                }
            }
        });
        // (After the cubes that are empty or solid: a corner they share with a cell is the cell's.)
        self.cells([0; 3], [CHUNK as usize - 1; 3], &mut |[x, y, z], cell| {
            for (c, d) in cell.corners.into_iter().enumerate() {
                let i = at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2));
                (lattice[i], made[i]) = ((d * UNIT).round() as i16, (cell.material, cell.axis));
            }
        });
        (lattice, made)
    }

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
                let at = self.cell((word >> 16) as usize, which - (word >> 16) as usize);
                let (d, f) = (unpack(&self.0[at..at + 3]).corners, (p - corner.as_vec3()).clamp(Vec3::ZERO, Vec3::ONE));
                let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
                let along_x: [f32; 4] = std::array::from_fn(|i| along(d[i * 2], d[i * 2 + 1], f.x));
                return along(along(along_x[0], along_x[1], f.y), along(along_x[2], along_x[3], f.y), f.z);
            }
            (node, width) = (which, half);
        }
    }

    /// Where in the list the three numbers of a surface cell are: the
    /// one that is `nth` among the cells of a node that says its cells
    /// are at place `first`.
    fn cell(&self, first: usize, nth: usize) -> usize {
        let (nodes, wide) = head_of(self.0[0]);
        1 + nodes + 3 * ((first << wide) + nth)
    }

    /// Calls `found` for every cube of node `node` (the cube `width` cells
    /// wide at `corner`) that is empty or solid all through: where it is,
    /// how wide, and whether it is solid.
    fn leaves(&self, node: usize, corner: [usize; 3], width: usize, found: &mut dyn FnMut([usize; 3], usize, bool)) {
        let word = self.0[1 + node];
        let (half, first) = (width / 2, (word >> 16) as usize);
        let divided = word & !(word >> 8) & 0xFF;
        for c in 0..8 {
            let at: [usize; 3] = std::array::from_fn(|i| corner[i] + half * (c >> i & 1));
            if divided >> c & 1 == 0 {
                found(at, half, word >> (8 + c) & 1 == 1);
            } else if half > 1 {
                self.leaves(first + (divided & ((1 << c) - 1)).count_ones() as usize, at, half, found);
            }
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
                let cell = self.cell(first, which - first);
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
            assert_eq!((cell.material, cell.axis), (material(x, y, z), 0));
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

    /// A chunk with more surface cells than a node's 16 bits can
    /// number has them all, each where it is and as it was written: one
    /// in which every cell is cut by the surface (262 144 of them, told
    /// in fours), and one in which those of its lower 25 layers are (told in twos).
    #[test]
    fn a_chunk_of_many_cells_has_them_all() {
        for (high, wide) in [(POINTS, 2), (24, 1)] {
            // (In and out from one point to the next along x, up to a height; out above it.)
            let sign = |x: usize, y: usize| if x % 2 == 0 || y > high { 1.0 } else { -1.0 };
            let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS).map(|i| (sign(i % POINTS, i / (POINTS * POINTS)) * (40 + i % 400) as f32) as i16).collect();
            let Voxels::Tree(tree) = build_with(&lattice, |x, y, z| ((1 + (x + y + z) % 30) as u8, (x * 3 + z) as u8)) else { panic!("neither empty nor solid") };
            assert_eq!(head_of(tree.0[0]).1, wide);
            let mut found = 0;
            tree.cells([0; 3], [CHUNK as usize - 1; 3], &mut |[x, y, z], cell| {
                assert_eq!((cell.material, cell.axis), ((1 + (x + y + z) % 30) as u8, (x * 3 + z) as u8));
                for (c, d) in cell.corners.into_iter().enumerate() {
                    assert_eq!((d * UNIT).round() as i16, lattice[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))], "cell {x} {y} {z}");
                }
                found += 1;
            });
            assert_eq!(found, 64 * 64 * (high + 1).min(64), "{found} cells");
            // (The rays' form has a number for each, and those of nothing between them.)
            assert_eq!(tree.for_rays().len() - 1 - head_of(tree.0[0]).0, (tree.0.len() - 1 - head_of(tree.0[0]).0) / 3);
            // (And it tells how far a place in it is from the surface: half way between two points along x, half way between what they say.)
            let d = Voxels::Tree(tree).distance(Vec3::new(10.5, 20.0, 12.0));
            assert!((d - (lattice[at(10, 20, 12)] + lattice[at(11, 20, 12)]) as f32 * 0.5 / UNIT).abs() < 0.01, "{d}");
        }
    }

    #[test]
    fn the_inside_of_a_solid_takes_no_room() {
        // A trunk through the chunk, 24 cells thick, with its direction in its cells.
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS).map(|i| ((((i % POINTS) as f32 - 32.0).hypot((i / POINTS % POINTS) as f32 - 32.0) - 24.0).clamp(-1.0, 1.0) * UNIT).round() as i16).collect();
        let Voxels::Tree(tree) = build_with(&lattice, |_, _, _| (13, 200)) else { panic!("neither empty nor solid") };
        let (mut surface, inside) = (0, (std::f32::consts::PI * 24.0 * 24.0 * 64.0) as usize);
        tree.cells([0; 3], [CHUNK as usize - 1; 3], &mut |_, cell| {
            assert_eq!((cell.material, cell.axis), (13, 200));
            surface += 1;
        });
        // Only the cells of its surface are kept, and the nodes over them: some 115 000 cells are inside it.
        let nodes = head_of(tree.0[0]).0;
        assert!(surface > 8000 && surface < 14000 && nodes < surface && tree.0.len() == 1 + nodes + 3 * surface, "{surface} cells and {nodes} nodes for {inside} cells inside");
        println!("a trunk with {inside} cells inside: {surface} cells and {nodes} nodes kept");
    }
}
