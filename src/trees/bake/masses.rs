//! A tree's foliage as surfaces, made from the octrees as the land's are and
//! then made simpler.

use crate::gpu::mesh::Vertex;
use crate::trees::{self, Skeleton};
use crate::world::rings::{self, CHUNK};
use glam::{DVec3, Vec3};
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

/// The leaf cards of level `l`.
pub(super) fn cards(tree: &Skeleton, l: usize) -> (Vec<Vertex>, Vec<u32>) {
    let s = rings::cell(l) as f32;
    let cards: Vec<trees::Card> = tree.cards().iter().filter_map(|c| c.in_ring(s)).map(|c| trees::Card { foot: c.foot / s, along: c.along / s, across: c.across / s, ..c }).collect();
    let mesh = crate::gpu::mesh::with_cards(&cards, s, Default::default());
    (mesh.verts, mesh.idx)
}

/// The columns of level `l` that a box from `lo` to `hi` about the tree's foot is in.
pub(super) fn columns(l: usize, lo: Vec3, hi: Vec3) -> impl Iterator<Item = (i32, i32)> {
    let size = rings::chunk_size(l) as f32;
    let (x0, x1, z0, z1) = ((lo.x / size).floor() as i32, (hi.x / size).floor() as i32, (lo.z / size).floor() as i32, (hi.z / size).floor() as i32);
    (x0..=x1).flat_map(move |cx| (z0..=z1).map(move |cz| (cx, cz)))
}

/// A surface: its vertices (cm from the tree's foot), the way each faces, and its triangles.
#[derive(Default)]
pub(super) struct Surface {
    pub(super) pos: Vec<Vec3>,
    pub(super) normal: Vec<Vec3>,
    /// Of what each is, and which way it runs if it is wood.
    pub(super) of: Vec<(u8, u8)>,
    pub(super) tris: Vec<[u32; 3]>,
}

/// The surface of the tree's masses of foliage in the cells of level
/// `l`: a vertex in each cell the surface passes through, where
/// `mesh::vertex` puts it, and across each edge of the lattice that
/// goes through the surface, a square of the four cells round it.
pub(super) fn masses(tree: &Arc<Skeleton>, l: usize) -> Surface {
    let Some((lo, hi)) = tree.foliage.bounds() else { return Surface::default() };
    let further = trees::Foliage::reach(rings::cell(l) as f32) + rings::cell(l) as f32;
    surface(tree, l, lo - further, hi + further, false)
}

/// The surface of a tree's wood, or of its masses of foliage, in the cells of level `l`, in the box from `lo` to `hi`: see `masses`.
pub(super) fn surface(tree: &Arc<Skeleton>, l: usize, lo: Vec3, hi: Vec3, wood: bool) -> Surface {
    let s = rings::cell(l) as f32;
    let mut surface = Surface::default();
    // (Each cell, one for each vertex: whether its first corner and the next along x, y and z are inside. And which vertex is a cell's.
    // The triangles are made in the order of the vertices: gone through as the map has the cells, a tree was not baked the same twice.)
    let mut cells: Vec<([i32; 3], u8)> = Vec::new();
    let mut vertex: HashMap<[i32; 3], u32> = HashMap::new();
    for (cx, cz) in columns(l, lo, hi) {
        let column = crate::world::land::Column::alone(l, cx, cz, tree, wood, !wood);
        for cy in column.chunks() {
            let voxels = column.voxels(cy);
            let Some(octree) = voxels.tree() else { continue };
            octree.cells([0; 3], [CHUNK as usize - 1; 3], &mut |at, cell| {
                let place = [cx * CHUNK + at[0] as i32, cy * CHUNK + at[1] as i32, cz * CHUNK + at[2] as i32];
                let (within, normal) = crate::gpu::mesh::vertex(&cell);
                let inside = [0, 1, 2, 4].iter().enumerate().fold(0, |bits, (i, &c)| bits | ((cell.corners[c] < 0.0) as u8) << i);
                vertex.insert(place, cells.len() as u32);
                cells.push((place, inside));
                surface.pos.push((Vec3::new(place[0] as f32, place[1] as f32, place[2] as f32) + within.clamp(Vec3::ZERO, Vec3::ONE)) * s);
                surface.normal.push(normal);
                surface.of.push((cell.material, cell.axis));
            });
        }
    }
    for (own, &(place, inside)) in (0u32..).zip(&cells) {
        for axis in 0..3 {
            if (inside & 1 != 0) == (inside >> (axis + 1) & 1 != 0) {
                continue;
            }
            let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
            let beside = |db: i32, dc: i32| {
                let mut other = place;
                (other[b], other[c]) = (other[b] - db, other[c] - dc);
                vertex.get(&other).copied()
            };
            let (Some(q1), Some(q2), Some(q3)) = (beside(1, 0), beside(1, 1), beside(0, 1)) else { continue };
            // (Facing out of what is inside: along the edge, if its start is inside.)
            if inside & 1 != 0 {
                surface.tris.extend([[own, q1, q2], [own, q2, q3]]);
            } else {
                surface.tris.extend([[own, q2, q1], [own, q3, q2]]);
            }
        }
    }
    surface
}

/// A surface made simpler: vertices joined two by two, the cheapest
/// first, the one kept not moved. What a joining costs is how far the
/// vertex kept is from the planes of the triangles that all the
/// vertices it stands for lay in (the root of the mean of the squares,
/// weighed by the triangles' sizes: quadrics, as Garland and Heckbert
/// have them, and the graphics card's mesher). `to` joins all that
/// costs no more than a distance, and what is left can be read and
/// made simpler again: each level's surface is the one before it,
/// with fewer vertices.
pub(super) struct Simpler {
    pub(super) pos: Vec<DVec3>,
    /// The planes summed (ten numbers of a symmetric matrix of four), and their weights.
    planes: Vec<[f64; 10]>,
    weight: Vec<f64>,
    /// What each is of: one becomes no other's of something else.
    made: Vec<u8>,
    pub(super) tris: Vec<[u32; 3]>,
    /// The triangles each vertex is a corner of (some of them gone: `tris` says).
    pub(super) of: Vec<Vec<u32>>,
    /// How many times each vertex has taken another in: a joining weighed before the last is weighed again.
    version: Vec<u32>,
    gone: Vec<bool>,
    heap: BinaryHeap<Joining>,
}

/// One vertex becoming another: what it costs (the bits of it), the two, and the `version` each had when it was weighed. The cheapest comes first.
type Joining = std::cmp::Reverse<(u64, u32, u32, u32, u32)>;

const NO_TRIANGLE: [u32; 3] = [u32::MAX; 3];

impl Simpler {
    pub(super) fn new(surface: &Surface) -> Simpler {
        let pos: Vec<DVec3> = surface.pos.iter().map(|p| p.as_dvec3()).collect();
        let (mut planes, mut weight, mut of) = (vec![[0.0; 10]; pos.len()], vec![0.0; pos.len()], vec![Vec::new(); pos.len()]);
        for (t, tri) in surface.tris.iter().enumerate() {
            let [a, b, c] = tri.map(|v| pos[v as usize]);
            let across = (b - a).cross(c - a);
            let (area, n) = (across.length() * 0.5, across.normalize_or_zero());
            let d = -n.dot(a);
            let plane = [n.x * n.x, n.x * n.y, n.x * n.z, n.y * n.y, n.y * n.z, n.z * n.z, n.x * d, n.y * d, n.z * d, d * d];
            for &v in tri {
                (0..10).for_each(|i| planes[v as usize][i] += plane[i] * area);
                weight[v as usize] += area;
                of[v as usize].push(t as u32);
            }
        }
        let mut simpler = Simpler { version: vec![0; pos.len()], gone: vec![false; pos.len()], pos, planes, weight, made: surface.of.iter().map(|of| of.0).collect(), tris: surface.tris.clone(), of, heap: BinaryHeap::new() };
        // (Each two vertices once, and all of them put in order together.)
        let mut all = Vec::with_capacity(surface.tris.len() * 3);
        for v in 0..simpler.pos.len() as u32 {
            for other in simpler.beside(v).into_iter().filter(|&other| other > v) {
                all.extend(simpler.joinings(v, other));
            }
        }
        simpler.heap = BinaryHeap::from(all);
        simpler
    }

    /// The vertices `v` shares a triangle with.
    fn beside(&self, v: u32) -> Vec<u32> {
        let mut found: Vec<u32> = self.of[v as usize].iter().filter(|&&t| self.tris[t as usize] != NO_TRIANGLE).flat_map(|&t| self.tris[t as usize]).filter(|&other| other != v).collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// What it costs for `u` to become `v` (cm).
    fn cost(&self, u: u32, v: u32) -> f64 {
        let (p, q, r) = (self.pos[v as usize], self.planes[u as usize], self.planes[v as usize]);
        let m: [f64; 10] = std::array::from_fn(|i| q[i] + r[i]);
        let squares = p.x * (m[0] * p.x + 2.0 * m[1] * p.y + 2.0 * m[2] * p.z + 2.0 * m[6]) + p.y * (m[3] * p.y + 2.0 * m[4] * p.z + 2.0 * m[7]) + p.z * (m[5] * p.z + 2.0 * m[8]) + m[9];
        (squares.max(0.0) / (self.weight[u as usize] + self.weight[v as usize]).max(1e-9)).sqrt()
    }

    /// The joinings of two vertices, either way, weighed; none if they are of different things.
    fn joinings(&self, v: u32, other: u32) -> impl Iterator<Item = Joining> {
        let alike = self.made[v as usize] == self.made[other as usize];
        [(v, other), (other, v)].into_iter().filter(move |_| alike).map(|(u, v)| std::cmp::Reverse((self.cost(u, v).to_bits(), u, v, self.version[u as usize], self.version[v as usize])))
    }

    /// Weighs the joinings of `v` with each vertex beside it.
    fn weigh(&mut self, v: u32) {
        for other in self.beside(v) {
            let joinings: Vec<Joining> = self.joinings(v, other).collect();
            self.heap.extend(joinings);
        }
    }

    /// Joins all that costs no more than `most` cm.
    pub(super) fn to(&mut self, most: f64) {
        while let Some(&std::cmp::Reverse((cost, u, v, version_u, version_v))) = self.heap.peek() {
            if f64::from_bits(cost) > most {
                break;
            }
            self.heap.pop();
            if self.gone[u as usize] || self.gone[v as usize] || self.version[u as usize] != version_u || self.version[v as usize] != version_v {
                continue;
            }
            // Not where the two have more than two neighbours in common: the surface would fold onto itself there.
            let (round_u, round_v) = (self.beside(u), self.beside(v));
            if round_u.iter().filter(|n| round_v.contains(n)).count() != 2 {
                continue;
            }
            // Nor where a triangle would be turned over, or come to nothing.
            let turned = self.of[u as usize].iter().map(|&t| self.tris[t as usize]).filter(|tri| *tri != NO_TRIANGLE && !tri.contains(&v)).any(|tri| {
                let before = tri.map(|c| self.pos[c as usize]);
                let after = tri.map(|c| self.pos[if c == u { v } else { c } as usize]);
                let (was, is) = ((before[1] - before[0]).cross(before[2] - before[0]), (after[1] - after[0]).cross(after[2] - after[0]));
                was.dot(is) <= 0.05 * was.length() * is.length() || is.length() < 1e-6
            });
            if turned {
                continue;
            }
            let moved = std::mem::take(&mut self.of[u as usize]);
            for t in moved {
                let tri = &mut self.tris[t as usize];
                if *tri == NO_TRIANGLE {
                    continue;
                }
                if tri.contains(&v) {
                    *tri = NO_TRIANGLE;
                } else {
                    tri.iter_mut().filter(|c| **c == u).for_each(|c| *c = v);
                    self.of[v as usize].push(t);
                }
            }
            let planes = self.planes[u as usize];
            (0..10).for_each(|i| self.planes[v as usize][i] += planes[i]);
            self.weight[v as usize] += self.weight[u as usize];
            self.gone[u as usize] = true;
            self.version[v as usize] += 1;
            self.of[v as usize].retain(|&t| self.tris[t as usize] != NO_TRIANGLE);
            self.weigh(v);
        }
    }

    /// What is left: its vertices, each the number it had, and its triangles of those.
    pub(super) fn left(&self) -> (Vec<u32>, Vec<u32>) {
        let mut number = vec![u32::MAX; self.pos.len()];
        let (mut kept, mut idx) = (Vec::new(), Vec::new());
        for tri in self.tris.iter().filter(|tri| **tri != NO_TRIANGLE) {
            for &v in tri {
                if number[v as usize] == u32::MAX {
                    number[v as usize] = kept.len() as u32;
                    kept.push(v);
                }
                idx.push(number[v as usize]);
            }
        }
        (kept, idx)
    }
}
