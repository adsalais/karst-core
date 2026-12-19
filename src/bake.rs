//! The trees baked: each tree the land can grow (its species, one of
//! `trees::VARIANTS` seeds, one of `trees::STAGES` ages) made once
//! into what is drawn of it at every distance, and written to a
//! folder (`--bake`), which forest.rs reads from as the camera moves
//! (`--baked`). The land is then made without its trees, but for
//! their roots.
//!
//! A tree is baked for each of `LEVELS` levels: level `l` is what is
//! drawn where ring `l` of the land is. Of each:
//!
//! - Its wood, as tubes: one round each part of its skeleton, each
//!   vertex the place on the part's axis, the way out from it and how
//!   thick the part is there. The shader makes the tube as thick as
//!   the part, or as a pixel's width asks, and thins a part away
//!   before it is too thin to draw (`vs_wood` in mesh.wgsl): by the
//!   distance, not by the level, so that nothing of the wood changes
//!   where a level hands over to the next. A level leaves out the
//!   parts that are gone wherever it is drawn, and gives the others
//!   as many sides as their width there asks.
//! - Its leaf cards, as the ring draws them (`Card::in_ring`).
//! - The masses of its foliage, from the level whose cells are the
//!   foliage's own: the surface of that level's cells, made simpler
//!   for each level after it, no further from it than `MASS_ERROR` of
//!   the level's cell (`Simpler`). Every level's surface is the same
//!   one, more or less of it.
//!
//! And its wood's octrees with cells of 2 cm, for what is to come
//! (rays, cutting): written and measured, not read yet.

use crate::mesh::Vertex;
use crate::rings::{self, CHUNK};
use crate::trees::{self, Skeleton, Species};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};
use std::collections::{BinaryHeap, HashMap};
use std::io::Write;
use std::sync::Arc;

/// How many levels a tree is baked for: the rings 1 to this, the last with trees where a ring hands over at 1.5 pixels a cell.
pub const LEVELS: usize = 8;
/// The first level with the masses of foliage, and the last with leaf cards: the ring whose cells are the foliage's.
pub const MASS_FROM: usize = 4;
/// How far a level's masses may be from the surface they are made
/// from, of the level's cell; and how many levels finer than its own
/// the cells of that surface are, no finer than the foliage's. (All
/// from the foliage's own cells at first: the lumps of a crown are so
/// many surfaces, which joining vertices never makes one, and a full
/// grown oak 2 km off was 222 triangles. In wider cells they run into
/// one another, as `trees::Foliage` blurs them.)
pub const MASS_ERROR: f32 = 0.5;
pub const MASS_FINER: usize = 1;
/// A part of the wood is drawn no thinner than this many pixels
/// (its radius), and is gone where its radius at its start is under
/// `WOOD_GONE.0` pixels, whole from `WOOD_GONE.1`. (Sent to the shader.)
///
/// (With 1.1, and 0.55 to 0.8: the bare trees of a valley 150 to 400 m
/// off in winter were trunks alone, dark stubs. With these they keep
/// their boughs, for 4.59 M triangles drawn in that view against 3.93 M,
/// and 1.59 ms in the mesh pass against 1.47 ms, at 1280 x 720.)
pub const WOOD_LEAST: f32 = 0.75;
pub const WOOD_GONE: (f32, f32) = (0.3, 0.45);

/// A vertex of the wood's tubes (`VWood` in mesh.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct WoodVertex {
    /// On the part's axis, from the tree's foot (cm).
    pub pos: [f32; 3],
    /// The way out from the axis, and the material.
    pub normal: [i8; 4],
    /// The way the wood runs (`trees::axis_code`).
    pub extra: [u8; 4],
    /// How thick the part is there, and at its start (its radius, cm).
    pub radii: [f32; 2],
}

/// Which baked tree: its number among them all.
pub fn id(species: Species, seed: u32, stage: usize) -> usize {
    let s = Species::ALL.iter().position(|&other| other == species).unwrap();
    (s * trees::VARIANTS as usize + (seed as usize - 1)) * trees::STAGES.len() + stage
}

pub fn count() -> usize {
    Species::ALL.len() * trees::VARIANTS as usize * trees::STAGES.len()
}

/// The tree of that number: its species, seed and stage.
pub fn tree_of(id: usize) -> (Species, u32, usize) {
    let stages = trees::STAGES.len();
    (Species::ALL[id / stages / trees::VARIANTS as usize], 1 + (id / stages % trees::VARIANTS as usize) as u32, id % stages)
}

pub fn file(folder: &std::path::Path, id: usize) -> std::path::PathBuf {
    let (species, seed, stage) = tree_of(id);
    folder.join(format!("{species:?}-{seed}-{stage}.tree"))
}

/// How wide a pixel is (cm) at the nearest a level is drawn: where the
/// level before hands over, its cell `rings::pixels()` pixels wide.
/// The first level is drawn from the camera on: half a centimetre, a
/// trunk an arm's length off.
fn pixel_near(l: usize) -> f32 {
    if l <= 1 { 0.5 } else { rings::cell(l - 1) as f32 / rings::pixels() }
}

/// The wood's tubes for level `l`.
///
/// A limb is a run of short straight parts, each on from the last. A
/// level draws a run in as few tubes as stay within half a pixel of
/// it where the level is nearest: the parts between are left out, the
/// straight line from one kept end to the next standing for them
/// (Douglas and Peucker's way with a line). And a tube's far end is
/// closed only where that end is some pixels wide. (A tube for every
/// part, each closed: a full grown oak 300 m off was 3030 triangles
/// of wood, most of it in its crown.)
fn tubes(tree: &Skeleton, l: usize) -> (Vec<WoodVertex>, Vec<u32>) {
    let (mut verts, mut idx) = (Vec::new(), Vec::new());
    let px = pixel_near(l);
    // (Gone wherever this level is drawn, and a little nearer: a level is kept a little past where it hands over, forest.rs.)
    let least = if l > 1 { WOOD_GONE.0 * px * 0.85 } else { 0.0 };
    let sticks = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk);
    // (The parts the sticks are of, in their order, and which stick each part is.)
    let parts: Vec<usize> = (0..tree.parts.len()).filter(|&i| tree.parts[i].order != trees::ROOT).collect();
    let mut stick_of = vec![usize::MAX; tree.parts.len()];
    parts.iter().enumerate().for_each(|(n, &i)| stick_of[i] = n);
    // The part that goes on from each: one of its order that starts where it ends.
    let mut next = vec![usize::MAX; sticks.len()];
    let mut goes_on = vec![false; sticks.len()];
    for (n, &i) in parts.iter().enumerate() {
        let part = &tree.parts[i];
        let Some(before) = part.parent.map(|p| p as usize).filter(|&p| stick_of[p] != usize::MAX) else { continue };
        let from = &tree.parts[before];
        if from.order == part.order && next[stick_of[before]] == usize::MAX && (from.b - part.a).length() < 0.05 * part.ra.max(0.5) {
            next[stick_of[before]] = n;
            goes_on[n] = true;
        }
    }
    let mut tube = |a: Vec3, b: Vec3, ra: f32, rb: f32, w: &trees::Stick| {
        let along = (b - a).normalize_or(Vec3::Y);
        let aside = along.cross(if along.y.abs() < 0.9 { Vec3::Y } else { Vec3::X }).normalize();
        let up = along.cross(aside);
        // (A side some three pixels wide where it is nearest.)
        let sides = ((std::f32::consts::TAU * ra.max(WOOD_LEAST * px) / px / 3.0).ceil() as u32).clamp(3, 16);
        let first = verts.len() as u32;
        let vertex = |p: Vec3, out: Vec3, r: f32| {
            let n = (out * 127.0).round();
            WoodVertex { pos: p.to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, w.bark as i8], extra: [w.axis, 0, 0, 0], radii: [r, ra] }
        };
        for (p, r) in [(a, ra), (b, rb)] {
            for k in 0..sides {
                let turn = k as f32 / sides as f32 * std::f32::consts::TAU;
                verts.push(vertex(p, aside * turn.cos() + up * turn.sin(), r));
            }
        }
        // (Its far end is closed by a point: where the next part turns away from it, the two leave no gap. Its start is in the wood it grows from.)
        let closed = rb.max(WOOD_LEAST * px) > 1.5 * px;
        if closed {
            verts.push(vertex(b, along, rb));
        }
        for k in 0..sides {
            let next = (k + 1) % sides;
            idx.extend([k, next, sides + k, next, sides + next, sides + k].map(|i| first + i));
            if closed {
                idx.extend([sides + k, sides + next, 2 * sides].map(|i| first + i));
            }
        }
    };
    for start in (0..sticks.len()).filter(|&n| !goes_on[n]) {
        // The run from this part on, as far as it is thick enough to be drawn.
        let mut run = Vec::new();
        let mut n = start;
        while n != usize::MAX && sticks[n].ra >= least {
            run.push(n);
            n = next[n];
        }
        if run.is_empty() {
            continue;
        }
        // (Its ends: where each part starts, and where the last ends.)
        let ends: Vec<Vec3> = run.iter().map(|&n| sticks[n].a).chain([sticks[*run.last().unwrap()].b]).collect();
        let mut kept = vec![false; ends.len()];
        (kept[0], kept[ends.len() - 1]) = (true, true);
        let mut todo = vec![(0, ends.len() - 1)];
        while let Some((from, to)) = todo.pop() {
            let line = ends[to] - ends[from];
            let off = |k: usize| {
                let t = if line.length_squared() > 0.0 { ((ends[k] - ends[from]).dot(line) / line.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                (ends[k] - ends[from] - line * t).length()
            };
            let Some(furthest) = (from + 1..to).max_by(|&a, &b| off(a).total_cmp(&off(b))) else { continue };
            if off(furthest) > 0.5 * px {
                kept[furthest] = true;
                todo.extend([(from, furthest), (furthest, to)]);
            }
        }
        let kept: Vec<usize> = (0..ends.len()).filter(|&k| kept[k]).collect();
        for pair in kept.windows(2) {
            let (first, last) = (&sticks[run[pair[0]]], &sticks[run[pair[1] - 1]]);
            tube(ends[pair[0]], ends[pair[1]], first.ra, last.rb, first);
        }
    }
    (verts, idx)
}

/// The leaf cards of level `l`.
fn cards(tree: &Skeleton, l: usize) -> (Vec<Vertex>, Vec<u32>) {
    let s = rings::cell(l) as f32;
    let cards: Vec<trees::Card> = tree.cards().iter().filter_map(|c| c.in_ring(s)).map(|c| trees::Card { foot: c.foot / s, along: c.along / s, across: c.across / s, ..c }).collect();
    let mesh = crate::mesh::with_cards(&cards, s, Default::default());
    (mesh.verts, mesh.idx)
}

/// The columns of level `l` that a box from `lo` to `hi` about the tree's foot is in.
fn columns(l: usize, lo: Vec3, hi: Vec3) -> impl Iterator<Item = (i32, i32)> {
    let size = rings::chunk_size(l) as f32;
    let (x0, x1, z0, z1) = ((lo.x / size).floor() as i32, (hi.x / size).floor() as i32, (lo.z / size).floor() as i32, (hi.z / size).floor() as i32);
    (x0..=x1).flat_map(move |cx| (z0..=z1).map(move |cz| (cx, cz)))
}

/// A surface: its vertices (cm from the tree's foot), the way each faces, and its triangles.
#[derive(Default)]
struct Surface {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    tris: Vec<[u32; 3]>,
}

/// The surface of the tree's masses of foliage in the cells of level
/// `l`: a vertex in each cell the surface passes through, where
/// `mesh::vertex` puts it, and across each edge of the lattice that
/// goes through the surface, a square of the four cells round it.
fn masses(tree: &Arc<Skeleton>, l: usize) -> Surface {
    let Some((lo, hi)) = tree.foliage.bounds() else { return Surface::default() };
    let (s, further) = (rings::cell(l) as f32, trees::Foliage::reach(rings::cell(l) as f32) + rings::cell(l) as f32);
    let mut surface = Surface::default();
    // (Each cell: which vertex is its own, and whether its first corner and the next along x, y and z are inside.)
    let mut cells: HashMap<[i32; 3], (u32, u8)> = HashMap::new();
    for (cx, cz) in columns(l, lo - further, hi + further) {
        let column = crate::land::Column::alone(l, cx, cz, tree, true);
        for cy in column.chunks() {
            let voxels = column.voxels(cy);
            let Some(octree) = voxels.tree() else { continue };
            octree.cells([0; 3], [CHUNK as usize - 1; 3], &mut |at, cell| {
                let place = [cx * CHUNK + at[0] as i32, cy * CHUNK + at[1] as i32, cz * CHUNK + at[2] as i32];
                let (within, normal) = crate::mesh::vertex(&cell);
                let inside = [0, 1, 2, 4].iter().enumerate().fold(0, |bits, (i, &c)| bits | ((cell.corners[c] < 0.0) as u8) << i);
                cells.insert(place, (surface.pos.len() as u32, inside));
                surface.pos.push((Vec3::new(place[0] as f32, place[1] as f32, place[2] as f32) + within.clamp(Vec3::ZERO, Vec3::ONE)) * s);
                surface.normal.push(normal);
            });
        }
    }
    for (place, &(own, inside)) in &cells {
        for axis in 0..3 {
            if (inside & 1 != 0) == (inside >> (axis + 1) & 1 != 0) {
                continue;
            }
            let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
            let beside = |db: i32, dc: i32| {
                let mut other = *place;
                (other[b], other[c]) = (other[b] - db, other[c] - dc);
                cells.get(&other).map(|found| found.0)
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
struct Simpler {
    pos: Vec<DVec3>,
    /// The planes summed (ten numbers of a symmetric matrix of four), and their weights.
    planes: Vec<[f64; 10]>,
    weight: Vec<f64>,
    tris: Vec<[u32; 3]>,
    /// The triangles each vertex is a corner of (some of them gone: `tris` says).
    of: Vec<Vec<u32>>,
    /// How many times each vertex has taken another in: a joining weighed before the last is weighed again.
    version: Vec<u32>,
    gone: Vec<bool>,
    heap: BinaryHeap<std::cmp::Reverse<(u64, u32, u32, u32, u32)>>,
}

const NO_TRIANGLE: [u32; 3] = [u32::MAX; 3];

impl Simpler {
    fn new(surface: &Surface) -> Simpler {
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
        let mut simpler = Simpler { version: vec![0; pos.len()], gone: vec![false; pos.len()], pos, planes, weight, tris: surface.tris.clone(), of, heap: BinaryHeap::new() };
        for v in 0..simpler.pos.len() as u32 {
            simpler.weigh(v);
        }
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

    /// Weighs the joinings of `v` with each vertex beside it, either way.
    fn weigh(&mut self, v: u32) {
        for other in self.beside(v) {
            for (u, v) in [(v, other), (other, v)] {
                self.heap.push(std::cmp::Reverse((self.cost(u, v).to_bits(), u, v, self.version[u as usize], self.version[v as usize])));
            }
        }
    }

    /// Joins all that costs no more than `most` cm.
    fn to(&mut self, most: f64) {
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
    fn left(&self) -> (Vec<u32>, Vec<u32>) {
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

/// One tree baked: what is written of it, and what there is to say of it.
pub struct Baked {
    pub tree: Vec<u8>,
    pub octree: Vec<u8>,
    /// For each level: the wood's triangles, the leaf cards', the masses'.
    pub triangles: [[u32; 3]; LEVELS],
}

/// How a tree's file begins: its trunk's radius at the foot, its
/// height and how far it spreads (cm), then for each level how many
/// vertices and indices its wood has, its leaf cards and its masses.
/// After that the levels, each its wood's vertices and indices, its
/// cards' and its masses'.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Head {
    pub magic: u32,
    pub girth: f32,
    pub height: f32,
    pub spread: f32,
    pub counts: [[u32; 6]; LEVELS],
}

pub const MAGIC: u32 = 0x3152_544B;

pub fn bake(species: Species, seed: u32, stage: usize) -> Baked {
    let tree = Arc::new(trees::grow(species, seed, trees::STAGES[stage]));
    let mut head = Head { magic: MAGIC, girth: tree.girth, height: tree.height, spread: tree.spread, counts: [[0; 6]; LEVELS] };
    let mut body: Vec<u8> = Vec::new();
    let mut triangles = [[0; 3]; LEVELS];
    // (The masses' surface a level is made from, the level whose cells it is of, and what is left of it.)
    let mut from: Option<(usize, Surface, Simpler)> = None;
    for l in 1..=LEVELS {
        let (wood, wood_idx) = tubes(&tree, l);
        let (cards, cards_idx) = if l <= MASS_FROM { cards(&tree, l) } else { Default::default() };
        let (mut mass, mut mass_idx) = (Vec::new(), Vec::new());
        if l >= MASS_FROM {
            let s = rings::cell(l) as f32;
            let of = l.saturating_sub(MASS_FINER).max(MASS_FROM);
            if from.as_ref().is_none_or(|from| from.0 != of) {
                let surface = masses(&tree, of);
                from = Some((of, Simpler::new(&surface), surface)).map(|(of, simpler, surface)| (of, surface, simpler));
            }
            let (_, surface, simpler) = from.as_mut().unwrap();
            simpler.to((MASS_ERROR * s) as f64);
            let (kept, idx) = simpler.left();
            mass = kept.iter().map(|&v| {
                let n = (surface.normal[v as usize] * 127.0).round();
                Vertex { pos: (surface.pos[v as usize] / s).to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, tree.leaf as i8], extra: [0; 4] }
            }).collect();
            mass_idx = idx;
        }
        head.counts[l - 1] = [wood.len() as u32, wood_idx.len() as u32, cards.len() as u32, cards_idx.len() as u32, mass.len() as u32, mass_idx.len() as u32];
        triangles[l - 1] = [wood_idx.len() as u32 / 3, cards_idx.len() as u32 / 3, mass_idx.len() as u32 / 3];
        body.extend_from_slice(bytemuck::cast_slice(&wood));
        body.extend_from_slice(bytemuck::cast_slice(&wood_idx));
        body.extend_from_slice(bytemuck::cast_slice(&cards));
        body.extend_from_slice(bytemuck::cast_slice(&cards_idx));
        body.extend_from_slice(bytemuck::cast_slice(&mass));
        body.extend_from_slice(bytemuck::cast_slice(&mass_idx));
    }
    // Its wood's octrees with cells of 2 cm: each chunk's place, how many numbers it has, and they.
    let mut octree: Vec<u8> = Vec::new();
    let sticks = tree.wood_on(2.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk);
    let (lo, hi) = sticks.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), w| (lo.min(w.a.min(w.b) - w.ra), hi.max(w.a.max(w.b) + w.ra)));
    if !sticks.is_empty() {
        for (cx, cz) in columns(1, lo - 8.0, hi + 8.0) {
            let column = crate::land::Column::alone(1, cx, cz, &tree, false);
            for cy in column.chunks() {
                if let Some(chunk) = column.voxels(cy).tree() {
                    octree.extend_from_slice(bytemuck::cast_slice(&[cx, cy, cz, chunk.0.len() as i32]));
                    octree.extend_from_slice(bytemuck::cast_slice(&chunk.0));
                }
            }
        }
    }
    let mut file = bytemuck::bytes_of(&head).to_vec();
    file.extend(body);
    Baked { tree: file, octree, triangles }
}

/// Bakes every tree into `folder`, and says what it came to.
pub fn bake_all(folder: &std::path::Path) {
    std::fs::create_dir_all(folder).expect("make the folder of baked trees");
    let started = std::time::Instant::now();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: std::sync::Mutex<Vec<(usize, u64, u64, [[u32; 3]; LEVELS])>> = Default::default();
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| loop {
                let id = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if id >= count() {
                    break;
                }
                let (species, seed, stage) = tree_of(id);
                let baked = bake(species, seed, stage);
                std::fs::write(file(folder, id), &baked.tree).expect("write a baked tree");
                std::fs::write(file(folder, id).with_extension("octree"), &baked.octree).expect("write a baked tree's octrees");
                done.lock().unwrap().push((id, baked.tree.len() as u64, baked.octree.len() as u64, baked.triangles));
            });
        }
    });
    let mut said = std::fs::File::create(folder.join("baked.txt")).expect("write what was baked");
    writeln!(said, "pixels {}", rings::pixels()).unwrap();
    let done = done.into_inner().unwrap();
    println!("baked {} trees in {:.1} s: {:.1} MB of meshes and {:.1} MB of octrees with cells of 2 cm", done.len(), started.elapsed().as_secs_f64(), done.iter().map(|d| d.1).sum::<u64>() as f64 / 1e6, done.iter().map(|d| d.2).sum::<u64>() as f64 / 1e6);
    for (s, species) in Species::ALL.iter().enumerate() {
        let of: Vec<_> = done.iter().filter(|d| tree_of(d.0).0 == *species).collect();
        let grown = done.iter().find(|d| d.0 == id(*species, 1, trees::STAGES.len() - 1)).unwrap();
        let levels: Vec<String> = grown.3.iter().map(|t| format!("{}+{}+{}", t[0], t[1], t[2])).collect();
        println!("{:?}: {:.1} MB of meshes, {:.1} MB of octrees; full grown, seed 1, the triangles of its wood + cards + masses by level: {}", Species::ALL[s], of.iter().map(|d| d.1).sum::<u64>() as f64 / 1e6, of.iter().map(|d| d.2).sum::<u64>() as f64 / 1e6, levels.join(" "));
    }
}
