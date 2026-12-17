//! A chunk's surface as triangles, made from the octrees and from nothing
//! else (surface nets: one vertex in every cell the surface passes
//! through, joined across every cell edge it crosses), then made simpler
//! where the surface does not need them all (`simplify`).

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
    /// The way the wood runs there (`trees::axis_code`; 0: it is not wood), and three bytes that say nothing yet.
    pub extra: [u8; 4],
}

#[derive(Default)]
pub struct Mesh {
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
    /// Whether any of it is a tree's foliage.
    pub leaves: bool,
    /// The cells its surface is to be made from on the graphics card (`cells`), if it is not in `verts` and `idx`.
    pub cells: Vec<u32>,
    /// How far the surface made from `cells` may be from the whole one (`TOLERANCE`).
    pub tolerance: f32,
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
/// The rays start further than this off the mesh (`BIAS` in light.wgsl,
/// written from here): a mesh that dips under the octrees' surface would
/// be in its own shadow. Measured on Karst's start view, 1280 x 720, with
/// the rays starting 0.25 of a cell off: no speck at 0.1, dark specks on
/// the boulders at 0.3.
pub const TOLERANCE: f32 = 0.1;
/// The same for every ring but the finest. A cell of those is one to two
/// pixels wide where it is seen (`rings::PIXELS`), so this is a quarter
/// to half a pixel, where a tenth of a cell was a tenth to a fifth: the
/// start view has 9.4 M triangles for 15.5 M, 505 MB on the graphics
/// card for 638, a mesh pass of 0.48 ms for 0.75, and loads in 3.45 s
/// for 3.75. Against the whole mesh, 592 pixels are more than 24 levels
/// off for 62, none of them a dark speck that could be found: the rays
/// start further off these meshes (`BIAS_COARSER` in octree.wgsl). At
/// 0.4 it is 7.7 M triangles and 1130 pixels.
pub const TOLERANCE_COARSER: f32 = 0.25;
/// From this ring out, the graphics card's meshes (mesher.rs) may be
/// `TOLERANCE_FAR` of a cell from the whole surface: a cell there is
/// seen from more than 20 m. The start view has 11.6 M triangles for 17.0 M
/// (395 MB for 514, a mesh pass of 1.00 ms for 1.40) and a wood of 100
/// trees 54.7 M for 66.6 M; 1519 pixels of the start view are more
/// than 24 levels off, none that could be told looking at the two side
/// by side. From ring 1 it is 11.5 M triangles: no fewer. The rays
/// start further off these meshes (`BIAS_FAR` in octree.wgsl).
pub const FAR_FROM: usize = 3;
pub const TOLERANCE_FAR: f32 = 1.0;
/// How much the way the surface faces counts against joining two
/// vertices, beside how far it moves: without it (0) half as many
/// triangles are left, and the light on gentle ground changes in 8 times
/// as many pixels (89 967 against 11 257 that differ by more than 2
/// levels from the whole mesh, same view).
const FACING: f32 = 0.5;

impl meshopt::DecodePosition for Vertex {
    fn decode_position(&self) -> [f32; 3] {
        self.pos
    }
}

/// Takes away the triangles the surface does not need: where it is flat or
/// bends gently, vertices are joined to a neighbour for as long as the
/// surface stays within `TOLERANCE` of where it was and faces the same way
/// (the meshoptimizer library's edge collapse). The vertices that stay
/// are not moved. Those on the mesh's edge stay, so that chunks still join
/// exactly, and so do those of the triangles where two materials meet.
///
/// It is most of the time a mesh takes: measured over a load of 4467
/// chunks, 1.1 ms a chunk for the whole surface and 6.8 ms to make it
/// simpler (3.2 ms with `FACING` at 0). Karst's way, the vertices of a
/// block of 4 x 4 x 4 cells made one where they lie on a plane, was tried
/// in its place: 0.56 ms a chunk, but its vertices are moved off the
/// surface, and at the same tolerance it left dark specks on the boulders
/// and 1920 pixels more than 24 levels off (84 here). What needs a mesh
/// at once, a tree just cut, can show `net`'s first and this one after.
fn simplify(mesh: &mut Mesh, tolerance: f32) {
    let mut stays = vec![false; mesh.verts.len()];
    for t in mesh.idx.chunks_exact(3) {
        let material = |i: u32| mesh.verts[i as usize].normal[3];
        if material(t[0]) != material(t[1]) || material(t[1]) != material(t[2]) {
            t.iter().for_each(|&i| stays[i as usize] = true);
        }
    }
    let options = meshopt::SimplifyOptions::LockBorder | meshopt::SimplifyOptions::ErrorAbsolute;
    // A mesh that is mostly bark goes without the facing: on a trunk
    // under its bark's own relief the light does not show the
    // difference (33 654 pixels more than 8 levels off at the oak's
    // foot from 1.6 m, looked at side by side), and it is a third fewer
    // triangles in less time: 2.07 M for 3.13 M there, loaded in 3.03 s
    // for 3.30; 1.64 M for 2.29 M from 7 m, in 2.06 s for 2.21.
    let bark = mesh.verts.iter().filter(|v| v.normal[3] as u8 == crate::terrain::BARK).count() * 2 > mesh.verts.len();
    mesh.idx = if bark {
        meshopt::simplify_with_locks_decoder(&mesh.idx, &mesh.verts, &stays, 0, tolerance, options, None)
    } else {
        let normals: Vec<f32> = mesh.verts.iter().flat_map(|v| [v.normal[0], v.normal[1], v.normal[2]].map(|n| n as f32 / 127.0)).collect();
        meshopt::simplify_with_attributes_and_locks_decoder(&mesh.idx, &mesh.verts, &normals, &[FACING; 3], 12, &stays, 0, tolerance, options, None)
    };
}

/// The mesh with only the vertices that are used.
fn used_only(mut mesh: Mesh) -> Mesh {
    let mut new_place = vec![u32::MAX; mesh.verts.len()];
    let mut kept = Vec::new();
    for i in &mut mesh.idx {
        if new_place[*i as usize] == u32::MAX {
            new_place[*i as usize] = kept.len() as u32;
            kept.push(mesh.verts[*i as usize]);
        }
        *i = new_place[*i as usize];
    }
    mesh.leaves = kept.iter().any(|v| crate::terrain::foliage(v.normal[3] as u8));
    mesh.verts = kept;
    mesh
}

/// A direction in two bytes (the octahedron's eight faces laid flat), as mesh.wgsl reads it back.
fn towards(d: Vec3) -> [u8; 2] {
    let d = d / (d.x.abs() + d.y.abs() + d.z.abs()).max(1e-6);
    let (x, z) = if d.y >= 0.0 { (d.x, d.z) } else { ((1.0 - d.z.abs()).copysign(d.x), (1.0 - d.x.abs()).copysign(d.z)) };
    [((x * 0.5 + 0.5) * 255.0).round() as u8, ((z * 0.5 + 0.5) * 255.0).round() as u8]
}

/// A chunk's mesh with its leaf cards added (in the chunk's cells): two
/// triangles a card, and the same two turned over, for a card is seen
/// from both sides. A card's corner is told in a vertex's second spare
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
        mesh.idx.extend([0, 1, 2, 2, 1, 3, 0, 2, 1, 2, 3, 1].map(|i| first + i));
    }
    mesh.leaves |= !cards.is_empty();
    mesh
}

/// Whether the surfaces are made into triangles by the graphics card (mesher.rs) and not here (`--cpu-mesh`: here).
pub static ON_THE_CARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(!cfg!(test));

/// The cells a chunk's surface is made from, for the graphics card to
/// make its triangles (mesher.rs): what `net` goes through, and for
/// each cell three numbers. The first: where it is, x, y and z in
/// seven bits each, counted from the cell before the chunk's first;
/// then whether its first corner, and the next along x, y and z, is
/// inside (bits 21 to 24), and whether it is one of the chunk's own
/// (bit 25). The second: where its vertex is in it, a byte each way,
/// and the direction of its wood. The third: the way it faces and its
/// material, as a vertex has them. See `net` for `near` and `leaves`.
pub fn cells(near: [Option<&Tree>; 8], leaves: bool) -> (Vec<u32>, bool) {
    let last = CHUNK as usize - 1;
    let (mut out, mut foliage) = (Vec::new(), false);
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
            out.push(bytemuck::cast([n8.x as i8, n8.y as i8, n8.z as i8, cell.material as i8]));
        });
    }
    (out, foliage)
}

/// The surface in a chunk, made simpler. See `net` for `near`, and for
/// `leaves`; `finest`: whether it is a chunk of the finest ring.
pub fn mesh(near: [Option<&Tree>; 8], leaves: bool, l: usize) -> Mesh {
    let finest = l == 0;
    if ON_THE_CARD.load(std::sync::atomic::Ordering::Relaxed) {
        let (cells, leaves) = cells(near, leaves);
        return Mesh { cells, leaves, tolerance: if finest { TOLERANCE } else if l >= FAR_FROM { TOLERANCE_FAR } else { TOLERANCE_COARSER }, ..Default::default() };
    }
    let (mut mesh, open) = net(near, leaves);
    let tolerance = if finest { TOLERANCE } else { TOLERANCE_COARSER };
    joined(&mut mesh, &open, 2, tolerance);
    simplify(&mut mesh, tolerance);
    used_only(mesh)
}

thread_local!(static TABLE: std::cell::Cell<Vec<u32>> = const { std::cell::Cell::new(Vec::new()) });

/// The surface in a chunk, whole. `near[0]` is the chunk, and the others the
/// chunks before it that touch it: 1 for the one before it in x, 2 in y,
/// 4 in z, and their sums. Their last cells are wanted, because a cell
/// edge on the chunk's side is shared with them. (Their other vertices
/// are in the mesh too, unused.)
///
/// Without `leaves`, the cells of foliage are left out: a tree's foliage
/// has nothing finer than `trees::FOLIAGE_CELL` in it, and the rings with
/// finer cells do not draw it. The ring with those cells does, as near
/// as the camera (mesh.wgsl). Their octrees hold it all the same, for
/// the rays.
fn net(near: [Option<&Tree>; 8], leaves: bool) -> (Mesh, Vec<u32>) {
    let mut open = Vec::new();
    let (mut mesh, last) = (Mesh::default(), CHUNK as usize - 1);
    // The vertex of each cell, from the one before the chunk's first, along each axis.
    let wide = CHUNK as usize + 1;
    let place = |[x, y, z]: [i32; 3]| (x + 1) as usize + wide * ((z + 1) as usize + wide * (y + 1) as usize);
    // The table is the thread's, kept from one chunk to the next, and
    // only the places written are wiped after. What costs is writing
    // its megabyte, not asking for it: wiped whole before each chunk
    // (`fill`) it takes as long as made anew. Measured over loads, the
    // whole surface of a chunk: 1.36 to 1.38 ms made anew, 1.37 ms wiped
    // whole, 0.94 to 0.96 ms so. (On one thread alone it is 0.480
    // against 0.466 ms: it is with all the threads writing at once that
    // it weighs.)
    //
    // Nothing of a chunk can be left in it for the next: the one line
    // that writes a place notes it in `written`, and every place noted
    // is wiped before the table is put back. If the mesher stops on the
    // way (a panic), the table is not put back at all, and the next
    // chunk makes a new one. A test holds it to that.
    let mut vertex_of = TABLE.take();
    vertex_of.resize(wide * wide * wide, u32::MAX);
    let mut written = Vec::new();
    // The chunk's own cells, with what is wanted of them to join them: whether their first corner, and the next along each axis, is inside.
    let mut own = Vec::new();
    for (n, tree) in near.iter().enumerate() {
        let Some(tree) = tree else { continue };
        let before = |axis: usize| n >> axis & 1 == 1;
        let (lo, hi) = (std::array::from_fn(|axis| if before(axis) { last } else { 0 }), [last; 3]);
        tree.cells(lo, hi, &mut |at, cell| {
            if !leaves && crate::terrain::foliage(cell.material) {
                return;
            }
            let at: [i32; 3] = std::array::from_fn(|axis| at[axis] as i32 - if before(axis) { CHUNK } else { 0 });
            let (pos, normal) = vertex(&cell);
            let n8 = (normal * 127.0).round();
            vertex_of[place(at)] = mesh.verts.len() as u32;
            written.push(place(at));
            mesh.verts.push(Vertex { pos: (Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32) + pos).to_array(), normal: [n8.x as i8, n8.y as i8, n8.z as i8, cell.material as i8], extra: [cell.axis, 0, 0, 0] });
            if n == 0 {
                own.push((at, [0, 1, 2, 4].map(|c| cell.corners[c] < 0.0)));
            }
        });
    }
    // Two triangles across each cell edge that the surface crosses, between the four cells round the edge.
    for (at, [here, along_x, along_y, along_z]) in own {
        for (axis, next) in [along_x, along_y, along_z].into_iter().enumerate() {
            if here == next {
                continue;
            }
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let cell = |du: i32, dv: i32| {
                let mut c = at;
                c[u] -= du;
                c[v] -= dv;
                vertex_of[place(c)]
            };
            let quad = [cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)];
            // (A chunk beside this one that is not there: its part of the surface waits for it.)
            if quad.contains(&u32::MAX) {
                open.extend(quad.into_iter().filter(|&v| v != u32::MAX));
                continue;
            }
            // (Facing the air.)
            let order: [usize; 6] = if here { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            mesh.idx.extend(order.map(|i| quad[i]));
        }
    }
    written.into_iter().for_each(|place| vertex_of[place] = u32::MAX);
    TABLE.set(vertex_of);
    (mesh, open)
}

/// The vertices of each block of `wide` cells each way made one, where
/// they are one smooth sheet: all of one material, facing within `SAME`
/// of one another and within `FLAT` of a cell of one plane. They become
/// the one of them nearest their middle, which is not moved. Those on
/// the mesh's edge stay (the cells before the chunk and its last ones,
/// and `open`: where a quad was left out), and those where two materials
/// meet. A block is left as it was if joining it would turn a triangle
/// over, or take one further than `tolerance` from a corner it had.
///
/// It is done before `simplify`, which then has a quarter of the
/// triangles to go through where the surface is smooth: the library's
/// time is by the triangles it is given, not by those it leaves. The
/// start view loads in 3.86 s for 4.7, with 15.5 M triangles for 16.3 M;
/// the oak in 2.72 s for 3.01 from 1.6 m, 1.83 for 2.04 from 7 m, 0.48
/// for 0.52 from 16 m; the fir in 0.78 for 0.96 from 7 m.
///
/// Without the last rule it was faster still (3.3 s, 12.9 M triangles)
/// and left dark specks on the far mountains: 206 pixels more than 24
/// levels off the whole mesh at the start view, for 52 with `simplify`
/// alone; 64 with the rule. Moving the vertex to the block's middle,
/// as Karst did, or not, made no difference to them (206 and 217). A
/// second pass with blocks of 4, and a third of 8, gave 0.02 s more.
fn joined(mesh: &mut Mesh, open: &[u32], wide: u32, tolerance: f32) {
    const SAME: f32 = 0.97;
    const FLAT: f32 = 0.05;
    let last = CHUNK as f32 - 1.0;
    let mut stays: Vec<bool> = mesh.verts.iter().map(|v| v.pos.iter().any(|&p| p < 0.0 || p >= last)).collect();
    open.iter().for_each(|&v| stays[v as usize] = true);
    for t in mesh.idx.chunks_exact(3) {
        let material = |i: u32| mesh.verts[i as usize].normal[3];
        if material(t[0]) != material(t[1]) || material(t[1]) != material(t[2]) {
            t.iter().for_each(|&i| stays[i as usize] = true);
        }
    }
    // The vertices by block, in the order of the blocks.
    let block = |v: &Vertex| v.pos.map(|p| p as u32 / wide).iter().fold(0u32, |k, &b| k << 6 | b);
    let mut by_block: Vec<(u32, u32)> = mesh.verts.iter().enumerate().filter(|(i, _)| !stays[*i]).map(|(i, v)| (block(v), i as u32)).collect();
    by_block.sort_unstable();
    let mut becomes: Vec<u32> = (0..mesh.verts.len() as u32).collect();
    for group in by_block.chunk_by(|a, b| a.0 == b.0).filter(|g| g.len() > 1) {
        let of = |n: usize| &mesh.verts[group[n].1 as usize];
        let facing = |v: &Vertex| Vec3::new(v.normal[0] as f32, v.normal[1] as f32, v.normal[2] as f32).normalize_or_zero();
        let (mut middle, mut way) = (Vec3::ZERO, Vec3::ZERO);
        for n in 0..group.len() {
            middle += Vec3::from_array(of(n).pos);
            way += facing(of(n));
        }
        let (middle, way) = (middle / group.len() as f32, way.normalize_or_zero());
        let smooth = (0..group.len()).all(|n| of(n).normal[3] == of(0).normal[3] && of(n).extra[0] == of(0).extra[0] && facing(of(n)).dot(way) >= SAME && (Vec3::from_array(of(n).pos) - middle).dot(way).abs() <= FLAT);
        if !smooth {
            continue;
        }
        // (They become the one of them nearest their middle, which stays where it is.)
        let nearest = (0..group.len()).min_by(|&a, &b| (Vec3::from_array(of(a).pos) - middle).length_squared().total_cmp(&(Vec3::from_array(of(b).pos) - middle).length_squared())).unwrap();
        let first = group[nearest].1;
        group.iter().for_each(|&(_, v)| becomes[v as usize] = first);
    }
    // A triangle that would be turned over (its corners gone round the
    // other way, seen from where they face): the blocks of its corners
    // are left as they were. Until there is none, for leaving one block
    // can turn another's triangle.
    let place = |v: u32| Vec3::from_array(mesh.verts[v as usize].pos);
    let facing = |v: u32| { let n = mesh.verts[v as usize].normal; Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) };
    let mut left = vec![false; mesh.verts.len()];
    loop {
        let mut any = false;
        for t in mesh.idx.chunks_exact(3) {
            let to = [becomes[t[0] as usize], becomes[t[1] as usize], becomes[t[2] as usize]];
            if to == [t[0], t[1], t[2]] || to[0] == to[1] || to[1] == to[2] || to[0] == to[2] {
                continue;
            }
            let ([a, b, c], [a0, b0, c0]) = (to.map(place), [t[0], t[1], t[2]].map(place));
            let toward = facing(t[0]) + facing(t[1]) + facing(t[2]);
            let across = (b - a).cross(c - a);
            // (Nor may it leave the corners it had: they are on the surface, and it would pass over or under it there.)
            let off = [a0, b0, c0].iter().map(|&p| (p - a).dot(across.normalize_or_zero()).abs()).fold(0.0, f32::max);
            if across.dot(toward) <= 0.0 && (b0 - a0).cross(c0 - a0).dot(toward) > 0.0 || off > tolerance {
                to.iter().for_each(|&v| left[v as usize] = true);
                any = true;
            }
        }
        if !any {
            break;
        }
        becomes.iter_mut().enumerate().filter(|(_, to)| left[**to as usize]).for_each(|(v, to)| *to = v as u32);
    }
    let mut idx = Vec::with_capacity(mesh.idx.len());
    for t in mesh.idx.chunks_exact(3) {
        let t = [becomes[t[0] as usize], becomes[t[1] as usize], becomes[t[2] as usize]];
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            idx.extend(t);
        }
    }
    mesh.idx = idx;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::octree::{self, POINTS, UNIT, Voxels};
    use std::collections::HashMap;

    /// The edges that belong to one triangle only, and the triangles of more than one material.
    fn edge_and_seams(mesh: &Mesh) -> (Vec<[u32; 2]>, Vec<[u32; 3]>) {
        let mut edges: HashMap<[u32; 2], usize> = HashMap::new();
        let mut seams = Vec::new();
        for t in mesh.idx.chunks_exact(3) {
            for n in 0..3 {
                let (a, b) = (t[n], t[(n + 1) % 3]);
                *edges.entry([a.min(b), a.max(b)]).or_default() += 1;
            }
            let material = |i: u32| mesh.verts[i as usize].normal[3];
            if material(t[0]) != material(t[1]) || material(t[1]) != material(t[2]) {
                let mut t = [t[0], t[1], t[2]];
                t.sort_unstable();
                seams.push(t);
            }
        }
        let mut edge: Vec<[u32; 2]> = edges.into_iter().filter(|&(_, n)| n == 1).map(|(e, _)| e).collect();
        edge.sort_unstable();
        seams.sort_unstable();
        (edge, seams)
    }

    /// A chunk's octree from how far each lattice point is from its surface.
    fn tree(distance: impl Fn(f32, f32, f32) -> f32) -> Tree {
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS).map(|i| (distance((i % POINTS) as f32, (i / (POINTS * POINTS)) as f32, (i / POINTS % POINTS) as f32).clamp(-1.0, 1.0) * UNIT).round() as i16).collect();
        let Voxels::Tree(tree) = octree::build(&lattice, |_, _, _| 1) else { panic!("neither empty nor solid") };
        tree
    }

    /// Joining the vertices of a block leaves the mesh's edge where it
    /// was, turns no triangle over, and moves the surface little.
    #[test]
    fn joined_vertices_keep_the_edge_and_turn_nothing_over() {
        let waves = |x: f32, y: f32, z: f32| (y - 32.0 - 12.0 * (x * 0.1).sin() * (z * 0.08).cos()) * 0.5;
        let ball = |x: f32, y: f32, z: f32| ((x - 32.0).powi(2) + (y - 32.0).powi(2) + (z - 32.0).powi(2)).sqrt() - 25.3;
        let twigs = |x: f32, y: f32, z: f32| (((x % 16.0 - 8.0).powi(2) + (z % 13.0 - 6.5).powi(2)).sqrt() - 1.2).min(y - 3.3 - x * 0.1);
        let slope = |x: f32, y: f32, z: f32| (y - (x + z) / 3.0 - 6.3) * 0.9;
        for (name, shape) in [("waves", tree(waves)), ("ball", tree(ball)), ("twigs", tree(twigs)), ("slope", tree(slope))] {
            for near in [[Some(&shape), None, None, None, None, None, None, None], [Some(&shape); 8]] {
                let (whole, open) = net(near, true);
                let mut fewer = Mesh { verts: whole.verts.clone(), idx: whole.idx.clone(), ..Default::default() };
                joined(&mut fewer, &open, 2, TOLERANCE);
                assert!(edge_and_seams(&whole).0 == edge_and_seams(&fewer).0, "{name}: the mesh's edge has changed");
                let mut turned = 0;
                for t in fewer.idx.chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|n| Vec3::from_array(fewer.verts[t[n] as usize].pos));
                    let facing: Vec3 = t.iter().map(|&i| { let n = fewer.verts[i as usize].normal; Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) }).sum();
                    turned += ((b - a).cross(c - a).dot(facing) <= 0.0) as usize;
                }
                let before = whole.idx.chunks_exact(3).filter(|t| { let [a, b, c] = [0, 1, 2].map(|n| Vec3::from_array(whole.verts[t[n] as usize].pos)); let f: Vec3 = t.iter().map(|&i| { let n = whole.verts[i as usize].normal; Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) }).sum(); (b - a).cross(c - a).dot(f) <= 0.0 }).count();
                println!("{name}: {} triangles of {} left, {turned} turned over ({before} before)", fewer.idx.len() / 3, whole.idx.len() / 3);
                assert!(turned <= before, "{name}: {turned} triangles turned over, {before} before");
            }
        }
    }

    #[test]
    fn nothing_of_a_chunk_is_left_in_the_table_for_the_next() {
        // Shapes with much surface, in other places from one to the next: waves, balls in rows, a slope with a hole through it.
        let waves = |x: f32, y: f32, z: f32| (y - 32.0 - 12.0 * (x * 0.5).sin() * (z * 0.4).cos()) * 0.3;
        let balls = |x: f32, y: f32, z: f32| ((x % 16.0 - 8.0).powi(2) + (y % 21.0 - 10.5).powi(2) + (z % 13.0 - 6.5).powi(2)).sqrt() - 5.2;
        let holed = |x: f32, y: f32, z: f32| (y - x * 0.8 - 3.0).max(9.0 - ((y - 30.0).powi(2) + (z - 30.0).powi(2)).sqrt());
        let trees = [tree(waves), tree(balls), tree(holed)];
        let alone = |tree: &Tree| net([Some(tree), None, None, None, None, None, None, None], true).0;
        let same = |a: &Mesh, b: &Mesh| a.idx == b.idx && bytemuck::cast_slice::<Vertex, u8>(&a.verts) == bytemuck::cast_slice::<Vertex, u8>(&b.verts);
        // Each on a thread of its own, whose table is new.
        let fresh: Vec<Mesh> = trees.iter().map(|tree| std::thread::scope(|s| s.spawn(|| alone(tree)).join().unwrap())).collect();
        // Then one after the other on this thread, each also with the others beside it as its neighbours, in every order.
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [0, 2, 1], [1, 0, 2], [2, 0, 1]] {
            for n in order {
                assert!(same(&alone(&trees[n]), &fresh[n]), "chunk {n} is not the same after another");
                let near = std::array::from_fn(|i| Some(&trees[(n + i) % 3]));
                net(near, true).0;
                let table = TABLE.take();
                assert!(table.iter().all(|&v| v == u32::MAX), "the table is not clean after a chunk");
                TABLE.set(table);
            }
        }
        assert!(fresh.iter().all(|m| m.idx.len() > 30_000), "the shapes have little surface");
    }

    #[test]
    fn a_simpler_mesh_keeps_its_edge_and_where_materials_meet() {
        // A slope with a ball on it, of another material.
        let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS)
            .map(|i| {
                let (x, y, z) = ((i % POINTS) as f32, (i / (POINTS * POINTS)) as f32, (i / POINTS % POINTS) as f32);
                let slope = (y - (x + z) / 3.0 - 6.3) * 0.9;
                let ball = ((x - 30.0).powi(2) + (y - 40.0).powi(2) + (z - 30.0).powi(2)).sqrt() - 9.5;
                (slope.min(ball).clamp(-1.0, 1.0) * UNIT).round() as i16
            })
            .collect();
        let Voxels::Tree(tree) = octree::build(&lattice, |x, y, z| if (x as f32 - 30.0).abs() < 11.0 && (z as f32 - 30.0).abs() < 11.0 && y > 27 { 3 } else { 1 }) else { panic!("neither empty nor solid") };
        let whole = net([Some(&tree), None, None, None, None, None, None, None], true).0;
        let mut simpler = Mesh { verts: whole.verts.clone(), idx: whole.idx.clone(), ..Default::default() };
        simplify(&mut simpler, TOLERANCE);
        assert!(simpler.idx.len() * 2 < whole.idx.len(), "{} triangles of {} are left", simpler.idx.len() / 3, whole.idx.len() / 3);
        let ((edge, seams), (edge_after, seams_after)) = (edge_and_seams(&whole), edge_and_seams(&simpler));
        assert!(!edge.is_empty() && !seams.is_empty());
        assert!(edge == edge_after, "the mesh's edge has changed: chunks would not join");
        assert!(seams == seams_after, "the triangles where two materials meet have changed");
    }
}
