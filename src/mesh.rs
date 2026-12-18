//! A chunk's surface, as the graphics card needs it to make its
//! triangles (mesher.rs: surface nets, one vertex in every cell the
//! surface passes through, joined across every cell edge it crosses,
//! then made simpler where the surface does not need them all): the
//! cells the surface passes through, from the octrees and from nothing
//! else (`cells`). And the leaf cards, which are triangles from the
//! start (`with_cards`).

use crate::octree::{Cell, Tree};
use crate::rings::CHUNK;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    /// In cells, from the chunk's corner.
    pub pos: [f32; 3],
    /// The normal, and the material in the fourth place.
    pub normal: [i8; 4],
    /// The way the wood runs there (`trees::axis_code`; 0: it is not wood), and three bytes for a leaf card's corner (`with_cards`).
    pub extra: [u8; 4],
}

#[derive(Default)]
pub struct Mesh {
    /// The leaf cards' triangles (`with_cards`): the surface's own are made on the graphics card.
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
    /// Whether any of it is a tree's foliage.
    pub leaves: bool,
    /// The cells its surface is to be made from on the graphics card (`cells`).
    pub cells: Vec<u32>,
    /// How far the surface made from `cells` may be from the whole one (`TOLERANCE`).
    pub tolerance: f32,
    /// Its surface is all the far land's one material (`terrain::LAND`):
    /// the light pass asks the octree what it is and which way it faces,
    /// and of the mesh only where it is. Its vertices are a place and
    /// nothing else, 12 bytes for 20, and its indices 16 bits for 32
    /// (mesher.rs, `vs_place` in mesh.wgsl). At 1920 x 1080 that is
    /// 488 MB on the graphics card for 510 from 1500 m up and 1706 for
    /// 1727 from the ground; with two rings more, tried, 556 for 601
    /// and 1854 for 1898, and a mesh pass of 1.28 to 1.29 ms for 1.36
    /// to 1.38 from 1500 m up. The triangles are the same.
    pub place_only: bool,
}

/// Where the surface passes in a cell, from the corner of the cell (the
/// middle of the places its edges cross the surface), and which way it faces.
fn vertex(cell: &Cell) -> (Vec3, Vec3) {
    let (mut sum, mut crossings, mut slope) = (Vec3::ZERO, 0.0, Vec3::ZERO);
    for c in 0..8usize {
        for axis in (0..3).filter(|axis| c >> axis & 1 == 0) {
            let (a, b) = (cell.corners[c], cell.corners[c | 1 << axis]);
            slope[axis] += b - a;
            if (a < 0.0) != (b < 0.0) {
                let mut p = Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32);
                p[axis] = a / (a - b);
                sum += p;
                crossings += 1.0;
            }
        }
    }
    (sum / crossings, slope.normalize_or(Vec3::Y))
}

/// How far (in cells) the simplified surface may be from the whole one.
/// The rays start further than this off the mesh (`BIAS` in rays.wgsl,
/// written from here): a mesh that dips under the octrees' surface would
/// be in its own shadow. Measured on Karst's start view, 1280 x 720, with
/// the rays starting 0.25 of a cell off: no speck at 0.1, dark specks on
/// the boulders at 0.3. (This and the next were measured on the
/// processor's mesher, which the graphics card's has replaced.)
pub const TOLERANCE: f32 = 0.1;
/// The same for every ring but the finest. A cell of those is one to two
/// pixels wide where it is seen (`rings::PIXELS`), so this is a quarter
/// to half a pixel, where a tenth of a cell was a tenth to a fifth: the
/// start view has 9.4 M triangles for 15.5 M, 505 MB on the graphics
/// card for 638, a mesh pass of 0.48 ms for 0.75, and loads in 3.45 s
/// for 3.75. Against the whole mesh, 592 pixels are more than 24 levels
/// off for 62, none of them a dark speck that could be found: the rays
/// start further off these meshes (`BIAS_COARSER` in rays.wgsl). At
/// 0.4 it is 7.7 M triangles and 1130 pixels.
pub const TOLERANCE_COARSER: f32 = 0.25;
/// From this ring out, the graphics card's meshes (mesher.rs) may be
/// `TOLERANCE_FAR` of a cell from the whole surface: a cell there is
/// seen from more than 20 m. The start view has 11.6 M triangles for 17.0 M
/// (395 MB for 514, a mesh pass of 1.00 ms for 1.40) and a wood of 100
/// trees 54.7 M for 66.6 M; 1519 pixels of the start view are more
/// than 24 levels off, none that could be told looking at the two side
/// by side. From ring 1 it is 11.5 M triangles: no fewer. The rays
/// start further off these meshes (`BIAS_FAR` in rays.wgsl).
pub const FAR_FROM: usize = 3;
pub const TOLERANCE_FAR: f32 = 1.0;
/// A direction in two bytes (the octahedron's eight faces laid flat), as mesh.wgsl reads it back.
fn towards(d: Vec3) -> [u8; 2] {
    let d = d / (d.x.abs() + d.y.abs() + d.z.abs()).max(1e-6);
    let (x, z) = if d.y >= 0.0 { (d.x, d.z) } else { ((1.0 - d.z.abs()).copysign(d.x), (1.0 - d.x.abs()).copysign(d.z)) };
    [((x * 0.5 + 0.5) * 255.0).round() as u8, ((z * 0.5 + 0.5) * 255.0).round() as u8]
}

/// A chunk's mesh with its leaf cards added (in the chunk's cells): two
/// triangles a card, drawn whichever way they are turned, for a card is
/// seen from both sides (the renderer's pipeline for them). A card's corner is told in a vertex's second spare
/// byte (1 to 4: 0 is no card) and its own number in the third.
///
/// A corner also says where the card's middle is from it, for the
/// shader draws a card smaller about its middle (mesh.wgsl): which way,
/// in the first and last spare bytes (`towards`), and how far, in the
/// five bits over the corner's number, in steps of a 32nd of
/// `trees::CARD_OUT`.
pub fn with_cards(cards: &[crate::trees::Card], cell: f32, mut mesh: Mesh) -> Mesh {
    for card in cards {
        let (first, normal) = (mesh.verts.len() as u32, (card.normal * 127.0).round());
        for corner in 0..4u8 {
            let p = card.foot + card.across * ((corner & 1) as f32 - 0.5) + card.along * (corner >> 1) as f32;
            let to_middle = card.foot + card.along * 0.5 - p;
            let (way, far) = (towards(to_middle), ((to_middle.length() * cell / crate::trees::CARD_OUT * 32.0) as u8).min(31));
            mesh.verts.push(Vertex { pos: p.to_array(), normal: [normal.x as i8, normal.y as i8, normal.z as i8, card.material as i8], extra: [way[0], 1 + corner + (far << 3), card.hash, way[1]] });
        }
        mesh.idx.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
    }
    mesh.leaves |= !cards.is_empty();
    mesh
}

/// The cells a chunk's surface is made from, for the graphics card to
/// make its triangles (mesher.rs): what `net` goes through, and for
/// each cell three numbers. The first: where it is, x, y and z in
/// seven bits each, counted from the cell before the chunk's first;
/// then whether its first corner, and the next along x, y and z, is
/// inside (bits 21 to 24), and whether it is one of the chunk's own
/// (bit 25). The second: where its vertex is in it, a byte each way,
/// and the direction of its wood. The third: the way it faces and its
/// material, as a vertex has them.
///
/// `near[0]` is the chunk, and the others the chunks before it that
/// touch it: 1 for the one before it in x, 2 in y, 4 in z, and their
/// sums. Their last cells are wanted, because a cell edge on the
/// chunk's side is shared with them.
///
/// Without `leaves`, the cells of foliage are left out: a tree's foliage
/// has nothing finer than `trees::FOLIAGE_CELL` in it, and the rings with
/// finer cells do not draw it. The ring with those cells does, as near
/// as the camera (mesh.wgsl). Their octrees hold it all the same, for
/// the rays. The second value: whether any of it is foliage.
///
/// `far`: the land's grounds are all told as one, `terrain::LAND`.
/// The mesher makes one vertex of two only where both are of one
/// material, and every border of rock, sand or grass kept its
/// vertices. From 1500 m up at 1920 x 1080, with this from the first
/// ring too far for trees: 17.89 M triangles for 20.79 M, 510 MB on
/// the graphics card for 573, a mesh pass of 1.24 to 1.25 ms for
/// 1.36 to 1.37. From the ground, 54.4 M for 57.3 M and 2.68 to
/// 2.69 ms for 2.74 to 2.76.
///
/// Tried from nearer rings, one run each: from the ring with cells of
/// 2.56 m, 16.38 M triangles from 1500 m up and 52.56 M from the
/// ground, but 10 651 pixels from 1500 m up find no cell of ground
/// at their place, among the trees. From the finest ring, 49.65 M
/// from the ground, a mesh pass 0.09 ms shorter and a light pass
/// 0.27 ms longer than from the ring too far for trees, and lines of
/// pixels with no cell across the sand near by.
pub fn cells(near: [Option<&Tree>; 8], leaves: bool, far: bool) -> (Vec<u32>, bool, bool) {
    let last = CHUNK as usize - 1;
    let (mut out, mut foliage, mut land) = (Vec::new(), false, far);
    for (n, tree) in near.iter().enumerate() {
        let Some(tree) = tree else { continue };
        let before = |axis: usize| n >> axis & 1 == 1;
        let (lo, hi) = (std::array::from_fn(|axis| if before(axis) { last } else { 0 }), [last; 3]);
        tree.cells(lo, hi, &mut |at, cell| {
            if !leaves && crate::terrain::foliage(cell.material) {
                return;
            }
            foliage |= crate::terrain::foliage(cell.material);
            let at: [u32; 3] = std::array::from_fn(|axis| (at[axis] as i32 + 1 - if before(axis) { CHUNK } else { 0 }) as u32);
            let (pos, normal) = vertex(&cell);
            let (p, n8) = ((pos.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round(), (normal * 127.0).round());
            let inside = [0, 1, 2, 4].iter().enumerate().fold(0, |bits, (i, &c)| bits | ((cell.corners[c] < 0.0) as u32) << i);
            out.push(at[0] | at[1] << 7 | at[2] << 14 | inside << 21 | ((n == 0) as u32) << 25);
            out.push(p.x as u32 | (p.y as u32) << 8 | (p.z as u32) << 16 | (cell.axis as u32) << 24);
            let material = if far && crate::terrain::ground(cell.material) { crate::terrain::LAND } else { cell.material };
            land &= material == crate::terrain::LAND;
            out.push(bytemuck::cast([n8.x as i8, n8.y as i8, n8.z as i8, material as i8]));
        });
    }
    // (The third: all of it is the far land's one material, in few enough cells for a vertex's number to be 16 bits.)
    let land = land && out.len() / 3 < 1 << 16;
    (out, foliage, land)
}

/// A chunk's mesh before the graphics card has made it: its cells, and
/// how far its surface may be from the whole one, by its ring `l`. See
/// `cells` for `near` and `leaves`.
pub fn mesh(near: [Option<&Tree>; 8], leaves: bool, l: usize) -> Mesh {
    let (cells, leaves, place_only) = cells(near, leaves, l >= crate::trees::woods_from());
    let tolerance = if l == 0 { TOLERANCE } else if l >= FAR_FROM { TOLERANCE_FAR } else { TOLERANCE_COARSER };
    Mesh { cells, leaves, tolerance, place_only, ..Default::default() }
}
