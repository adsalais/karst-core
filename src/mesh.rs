//! A chunk's surface as triangles, from the density of the land at the
//! corners of its cells (surface nets: one vertex in every cell the surface
//! crosses, joined across every cell edge it crosses).

use crate::rings::{self, CHUNK};
use crate::terrain::{self, Boulder};
use bytemuck::{Pod, Zeroable};
use glam::{IVec3, Vec3};

/// Lattice points along a chunk's edge: one before its first cell, so that
/// the cells just outside have their vertices here too and the surface
/// joins the neighbouring chunk's without a gap.
const POINTS: usize = CHUNK as usize + 2;
/// Cells along the same edge.
const CELLS: usize = POINTS - 1;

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

/// The ground under one column of chunks of ring `l`: its height at every
/// lattice point, and the boulders on it.
pub struct Column {
    l: usize,
    cx: i32,
    cz: i32,
    heights: Vec<f32>,
    boulders: Vec<Boulder>,
    /// The lowest and highest the surface gets in it (cm).
    pub low: f32,
    pub high: f32,
}

impl Column {
    pub fn new(l: usize, cx: i32, cz: i32) -> Column {
        let s = rings::cell(l);
        let (x0, z0) = ((cx * CHUNK - 1) * s, (cz * CHUNK - 1) * s);
        let heights: Vec<f32> = (0..POINTS * POINTS).map(|i| terrain::height(x0 + (i % POINTS) as i32 * s, z0 + (i / POINTS) as i32 * s)).collect();
        let far = x0 + POINTS as i32 * s;
        let boulders = terrain::boulders((x0, z0), (far, z0 + POINTS as i32 * s), s as f32);
        let low = heights.iter().copied().fold(f32::MAX, f32::min);
        let high = heights.iter().copied().fold(f32::MIN, f32::max);
        let top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(high, f32::max);
        Column { l, cx, cz, heights, boulders, low, high: top }
    }

    /// The chunks of the column that the surface passes through, bottom to top.
    pub fn chunks(&self) -> std::ops::RangeInclusive<i32> {
        let size = rings::chunk_size(self.l) as f32;
        let s = rings::cell(self.l) as f32;
        ((self.low - s) / size).floor() as i32..=((self.high + s) / size).floor() as i32
    }

    /// The land's density in chunk `cy` of the column.
    pub fn density(&self, cy: i32) -> Density {
        let s = rings::cell(self.l) as f32;
        let origin = (IVec3::new(self.cx, cy, self.cz) * CHUNK - 1).as_vec3() * s;
        let mut density = vec![0f32; POINTS * POINTS * POINTS];
        for y in 0..POINTS {
            let height = origin.y + y as f32 * s;
            for (i, h) in self.heights.iter().enumerate() {
                density[i + POINTS * POINTS * y] = height - h;
            }
        }
        // (A boulder's own material, where it is nearer than the ground.)
        let mut stone = vec![false; density.len()];
        for b in &self.boulders {
            let lo = ((b.centre - b.radii - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((b.centre + b.radii - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = b.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        if d < density[at(x, y, z)] {
                            density[at(x, y, z)] = d;
                            stone[at(x, y, z)] = true;
                        }
                    }
                }
            }
        }
        Density { origin, s, density, stone }
    }
}

/// How far above the land's surface (cm; negative: below it) each lattice
/// point of a chunk is, and whether the nearest surface there is a boulder's.
pub struct Density {
    /// Where the first lattice point is (cm), and a cell's width.
    origin: Vec3,
    s: f32,
    density: Vec<f32>,
    stone: Vec<bool>,
}

/// The place of a lattice point in `Density`'s lists.
fn at(x: usize, y: usize, z: usize) -> usize {
    x + POINTS * (z + POINTS * y)
}

impl Density {
    /// Is the chunk's cell (x, y, z) solid? Only if all its corners are: a
    /// cell the surface passes through counts as air, so that the voxels of
    /// every ring lie inside the surface. (Solid from half its corners, a
    /// cell of a coarse ring stood out of the ground it is part of by up to
    /// its own width, and a low sun's rays along a slope met those further
    /// on: the slope was in shadow in ragged squares.)
    pub fn solid(&self, x: usize, y: usize, z: usize) -> bool {
        (0..8).all(|c| self.density[at(x + 1 + (c & 1), y + 1 + (c >> 1 & 1), z + 1 + (c >> 2))] <= 0.0)
    }

    /// The surface in the chunk.
    pub fn mesh(&self) -> Mesh {
        let Density { origin, s, density, stone } = self;
        let (origin, s) = (*origin, *s);
        if density.iter().all(|&d| d > 0.0) || density.iter().all(|&d| d <= 0.0) {
            return Mesh::default();
        }

        // A vertex in each cell the surface crosses.
        let mut mesh = Mesh::default();
        let mut vertex_of = vec![u32::MAX; CELLS * CELLS * CELLS];
        let cell_at = |x: usize, y: usize, z: usize| x + CELLS * (z + CELLS * y);
        for y in 0..CELLS {
            for z in 0..CELLS {
                for x in 0..CELLS {
                    let corner = |c: usize| density[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))];
                    let solid = (0..8).filter(|&c| corner(c) <= 0.0).count();
                    if solid == 0 || solid == 8 {
                        continue;
                    }
                    // Where: the middle of the places its edges cross the surface.
                    let (mut sum, mut crossings, mut slope) = (Vec3::ZERO, 0.0, Vec3::ZERO);
                    for c in 0..8usize {
                        for axis in 0..3 {
                            if c >> axis & 1 == 1 {
                                continue;
                            }
                            let (a, b) = (corner(c), corner(c | 1 << axis));
                            slope[axis] += b - a;
                            if (a <= 0.0) != (b <= 0.0) {
                                let mut p = Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32);
                                p[axis] = a / (a - b);
                                sum += p;
                                crossings += 1.0;
                            }
                        }
                    }
                    let normal = slope.normalize_or(Vec3::Y);
                    // (In cells from the chunk's corner: the lattice starts one cell before it.)
                    let pos = Vec3::new(x as f32, y as f32, z as f32) + sum / crossings - 1.0;
                    let is_stone = (0..8).any(|c| stone[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] && corner(c) <= 0.0);
                    let material = if is_stone { terrain::ROCK } else { terrain::ground_material(origin.y + (pos.y + 1.0) * s, normal) };
                    let n = (normal * 127.0).round();
                    vertex_of[cell_at(x, y, z)] = mesh.verts.len() as u32;
                    mesh.verts.push(Vertex { pos: pos.to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, material as i8] });
                }
            }
        }

        // Two triangles across each of the chunk's own cell edges that the
        // surface crosses, between the four cells round the edge.
        for y in 1..POINTS - 1 {
            for z in 1..POINTS - 1 {
                for x in 1..POINTS - 1 {
                    let here = density[at(x, y, z)] <= 0.0;
                    for axis in 0..3 {
                        let mut next = [x, y, z];
                        next[axis] += 1;
                        if here == (density[at(next[0], next[1], next[2])] <= 0.0) {
                            continue;
                        }
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        let cell = |du: usize, dv: usize| {
                            let mut c = [x, y, z];
                            c[u] -= du;
                            c[v] -= dv;
                            vertex_of[cell_at(c[0], c[1], c[2])]
                        };
                        let quad = [cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)];
                        // (Facing the air.)
                        let order: [usize; 6] = if here { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                        mesh.idx.extend(order.map(|i| quad[i]));
                    }
                }
            }
        }
        mesh
    }
}
