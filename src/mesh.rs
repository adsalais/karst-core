//! A chunk's surface as triangles, made from the octrees and from nothing
//! else (surface nets: one vertex in every cell the surface passes
//! through, joined across every cell edge it crosses).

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
}

#[derive(Default)]
pub struct Mesh {
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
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

/// The surface in a chunk. `near[0]` is the chunk, and the others the
/// chunks before it that touch it: 1 for the one before it in x, 2 in y,
/// 4 in z, and their sums. Their last cells are wanted, because a cell
/// edge on the chunk's side is shared with them.
pub fn mesh(near: [Option<&Tree>; 8]) -> Mesh {
    let (mut mesh, last) = (Mesh::default(), CHUNK as usize - 1);
    // The vertex of each cell, from the one before the chunk's first, along each axis.
    let wide = CHUNK as usize + 1;
    let place = |[x, y, z]: [i32; 3]| (x + 1) as usize + wide * ((z + 1) as usize + wide * (y + 1) as usize);
    let mut vertex_of = vec![u32::MAX; wide * wide * wide];
    // The chunk's own cells, with what is wanted of them to join them: whether their first corner, and the next along each axis, is inside.
    let mut own = Vec::new();
    for (n, tree) in near.iter().enumerate() {
        let Some(tree) = tree else { continue };
        let before = |axis: usize| n >> axis & 1 == 1;
        let (lo, hi) = (std::array::from_fn(|axis| if before(axis) { last } else { 0 }), [last; 3]);
        tree.cells(lo, hi, &mut |at, cell| {
            let at: [i32; 3] = std::array::from_fn(|axis| at[axis] as i32 - if before(axis) { CHUNK } else { 0 });
            let (pos, normal) = vertex(&cell);
            let n8 = (normal * 127.0).round();
            vertex_of[place(at)] = mesh.verts.len() as u32;
            mesh.verts.push(Vertex { pos: (Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32) + pos).to_array(), normal: [n8.x as i8, n8.y as i8, n8.z as i8, cell.material as i8] });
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
                continue;
            }
            // (Facing the air.)
            let order: [usize; 6] = if here { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            mesh.idx.extend(order.map(|i| quad[i]));
        }
    }
    // Only the vertices that are used: most of the neighbours' are not.
    let mut new_place = vec![u32::MAX; mesh.verts.len()];
    let mut kept = Vec::new();
    for i in &mut mesh.idx {
        if new_place[*i as usize] == u32::MAX {
            new_place[*i as usize] = kept.len() as u32;
            kept.push(mesh.verts[*i as usize]);
        }
        *i = new_place[*i as usize];
    }
    mesh.verts = kept;
    mesh
}
