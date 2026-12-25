//! The trees baked: each tree the land can grow (its species, one of
//! `trees::VARIANTS` seeds, one of `trees::STAGES` ages) made once
//! into what is drawn of it at every distance, and kept in the world's
//! store (store.rs), which forest.rs reads from as the camera moves.
//! The land is made without its trees, but for their roots. What the
//! store lacks, or has from another version of the program, is made as
//! the game starts (`Making`).
//!
//! A tree is baked one way round. It stands any of four
//! (`trees::turned`), which its meshes are turned to by the shader and
//! its grids as they are copied.
//!
//! A tree is baked for each of its nearer levels: level `l` is what is
//! drawn where ring `l` of the land is. Of each:
//!
//! - Its wood, as tubes round the parts of its skeleton, those of a
//!   limb joined into one skin (`tubes`): each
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
//! Where a plant is small on the screen (`FAR_PIXELS`) it is drawn as
//! a picture of itself on a square that faces the camera (`far`): what
//! its last level of meshes shows, and how near the eye, from
//! `FAR_VIEWS` sides, at four sizes. The levels past that one are not
//! baked.
//!
//! And for the rays, which go through the land's octrees and never
//! through a mesh: the tree as the land would write it, its wood and
//! its masses of foliage, in the cells of each ring that holds
//! foliage (`GRIDS_FROM`). The land copies it into its own chunks
//! where the tree stands (`Column::grids`, `Grids`), and works out no
//! distance to it.

use crate::gpu::mesh::Vertex;
use crate::world::rings::{self, CHUNK};
use crate::trees::{self, Skeleton, Species};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// How many levels a tree is baked for: the rings 1 to this, the last with trees.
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
/// How far from a limb's own line the tubes drawn for it may be, in pixels where their level is nearest.
const WOOD_OFF: f32 = 0.35;

/// One rule for every plant, by how large it is on the screen (its
/// `size`): where it is under `FAR_PIXELS` high it is drawn as a
/// picture of itself that faces the camera (`far`, `vs_far` in
/// mesh.wgsl), and where it is under `GONE_PIXELS` it is not drawn. So
/// an oak is meshes to some 400 m and a fern to some 20 m, and no
/// plant has meshes baked for levels past where it becomes its picture
/// (`mesh_last`). (By the layer it grows in, with a table of levels
/// for each: a fern's picture was made as a tree's is, of a mass of
/// foliage it hardly has, and showed its stems alone.)
pub const FAR_PIXELS: f32 = 24.0;
pub const GONE_PIXELS: f32 = 4.0;

/// How large a plant is taken to be (cm), from how far it reaches from its axis and how high (`Head::far`): its height, or its reach if that is more.
pub fn size(far: [f32; 2]) -> f32 {
    far[0].max(far[1])
}

/// The last level a plant of that size is a mesh at: the one in which it becomes its picture.
pub fn mesh_last(size: f32) -> usize {
    (1..=LEVELS).find(|&l| trees::pixel_at(l) >= size / FAR_PIXELS).unwrap_or(LEVELS)
}

/// The pictures of a tree: from how many sides round it and from how
/// many heights (level, then every 30 degrees up), how many texels
/// each is across, and at how many sizes, each half the one before.
/// (Sent to the shader.)
pub const FAR_VIEWS: (usize, usize) = (8, 3);
pub const FAR_TEXELS: usize = 32;
pub const FAR_MIPS: usize = 4;
/// How much of a texel of a picture the wood, or the leaf cards, have to fill to be seen in it.
const FAR_FILL: f32 = 0.5;
/// How many bytes the pictures of one tree are: at each size, four a
/// texel (`far_texel`), then one a texel for how near it is (`far`).
pub const FAR_BYTES: usize = FAR_VIEWS.0 * FAR_VIEWS.1 * 5 * (FAR_TEXELS * FAR_TEXELS + FAR_TEXELS * FAR_TEXELS / 4 + FAR_TEXELS * FAR_TEXELS / 16 + FAR_TEXELS * FAR_TEXELS / 64);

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
    /// How thick the part is there (its radius, cm).
    pub radius: f32,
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

/// The first level a tree's grid is baked for, and the first ring that
/// holds a baked tree by its grid. In the rings before it, with cells
/// of 1 and 2 cm, the land writes its wood from its skeleton
/// (`land::Column::trunks`).
///
/// (Loads of the start, two to three each: 9.5 to 9.9 s with the grids
/// from 16 cm, 9.2 to 9.4 s from 8, 9.1 to 9.2 s from 4, 8.9 to 9.4 s
/// from 2. On disk, the rows as the program has them: 36, 54, 137 and
/// 480 MB.)
pub const GRIDS_FROM: usize = 2;

/// What was baked of a tree for the land's octrees at one level: the
/// box its surface is in (lattice points, the last counted in; the
/// tree's foot at the corner of chunk (0, 0, 0)), and its rows, read
/// the first time a chunk of land wants them and kept from then on
/// (`Grid::rows`).
pub struct Grid {
    pub lo: glam::IVec3,
    pub hi: glam::IVec3,
    /// Which tree's it is, and at which level; how many stretches and how many points its rows are.
    of: (usize, usize),
    stretches: usize,
    points: usize,
    rows: OnceLock<Rows>,
}

/// The rows of a grid: of each row of its box along x, the stretches
/// of lattice points that are not plain air, a cell or more from the
/// tree. Of each point, how far it is from the tree's surface and
/// what the tree is made of there (`Tree::lattice`); but of a stretch
/// well inside the wood, nothing: every point of it is solid.
///
/// (First the chunks of the tree were kept, as the land keeps its own
/// on disk, chunk_bytes.rs, and a grid's rows made from them the first time
/// a chunk of land wanted it: of 58 s that the threads spent writing
/// the land's voxels in a load, 20 were spent on that, 6 making rows
/// and 14 waiting for another thread to have made them. And before,
/// each chunk of a grid unpacked whole when a chunk of land wanted
/// it, the last few kept by each thread: the start loaded in 262 s
/// for 6.5. A chunk of land with cells of 2.56 m has hundreds of trees
/// in it, each a few cells of a chunk of 275 000 points.)
#[derive(Default, PartialEq, Debug)]
struct Rows {
    /// For each row, y by y and z by z in each: where its stretches begin in `stretches`, and after the last row where they end.
    first: Vec<u32>,
    stretches: Vec<Stretch>,
    lattice: Vec<i16>,
    made: Vec<[u8; 2]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Stretch {
    /// Where it begins along x, from the box's side.
    x: u16,
    /// How many points.
    len: u16,
    /// Where its points begin in `lattice` and `made`, or `SOLID`.
    at: u32,
}

/// (In `Stretch::at`: every point of the stretch is inside the tree, a cell or more from its surface, and of no cell that has a material.)
const SOLID: u32 = u32::MAX;

impl Rows {
    /// The rows as they are kept: how many stretches each row has, a
    /// byte; where each stretch begins, and how long it is with whether
    /// it is solid in the highest bit; then the points' distances, their
    /// low bytes and their high, and the two bytes of what they are made
    /// of, each by themselves. Where a stretch's points begin is not
    /// said: they come one stretch after another.
    ///
    /// That is for whatever compresses them after, the store: 35 MB of
    /// lz4 for all the trees, for 61 of the rows as the program has
    /// them, and no longer to read: 65 ms for 64, on one thread. (Packed as
    /// an octree first they are 29 MB, and 305 ms.)
    fn kept(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.first.len() + self.stretches.len() * 4 + self.lattice.len() * 4);
        out.extend(self.first.windows(2).map(|row| u8::try_from(row[1] - row[0]).expect("a row of a tree in 255 stretches at the most")));
        out.extend(self.stretches.iter().flat_map(|stretch| stretch.x.to_le_bytes()));
        out.extend(self.stretches.iter().flat_map(|stretch| {
            assert!(stretch.len < 1 << 15, "a stretch of a tree's row of {} points", stretch.len);
            (stretch.len | ((stretch.at == SOLID) as u16) << 15).to_le_bytes()
        }));
        out.extend(self.lattice.iter().map(|d| *d as u8));
        out.extend(self.lattice.iter().map(|d| (*d >> 8) as u8));
        out.extend(self.made.iter().map(|of| of[0]));
        out.extend(self.made.iter().map(|of| of[1]));
        out
    }

    /// And back: `rows` of them, of so many stretches and points.
    fn from_kept(bytes: &[u8], rows: usize, stretches: usize, points: usize) -> Rows {
        let (counts, bytes) = bytes.split_at(rows);
        let (begin, bytes) = bytes.split_at(stretches * 2);
        let (long, bytes) = bytes.split_at(stretches * 2);
        let (low, bytes) = bytes.split_at(points);
        let (high, bytes) = bytes.split_at(points);
        let (material, way) = bytes.split_at(points);
        let mut sum = 0;
        let first = std::iter::once(0).chain(counts.iter().map(|&count| {
            sum += count as u32;
            sum
        }));
        let first = first.collect();
        let mut next = 0;
        let stretches = begin.chunks_exact(2).zip(long.chunks_exact(2)).map(|(x, long)| {
            let (x, long) = (u16::from_le_bytes([x[0], x[1]]), u16::from_le_bytes([long[0], long[1]]));
            let (solid, len) = (long >> 15 == 1, long & 0x7FFF);
            let at = if solid { SOLID } else { next };
            next += if solid { 0 } else { len as u32 };
            Stretch { x, len, at }
        });
        Rows { first, stretches: stretches.collect(), lattice: low.iter().zip(high).map(|(&low, &high)| i16::from_le_bytes([low, high])).collect(), made: material.iter().zip(way).map(|(&material, &way)| [material, way]).collect() }
    }
}

/// The rows of a tree at one level, from the chunks the tree was
/// written in, and the box of its surface (`lo`, `hi`: lattice points,
/// the last counted in).
fn rows_of(lo: glam::IVec3, hi: glam::IVec3, chunks: &[([i32; 3], crate::world::octree::Voxels)]) -> Rows {
    use crate::world::octree::{POINTS, UNIT, at};
    // Every point of every chunk that is not plain air, with its row and its place along it; then in order.
    // (A point on the side of two chunks is in both, or in the one that has anything: the nearer to the tree is kept.)
    let wide = hi - lo + 1;
    let mut points: Vec<(u64, i16, [u8; 2])> = Vec::new();
    for (chunk, voxels) in chunks {
        let Some(tree) = voxels.tree() else { continue };
        let (theirs, of) = tree.lattice();
        let corner = glam::IVec3::from(*chunk) * CHUNK - lo;
        let (from, to) = ((-corner).max(glam::IVec3::ZERO), (wide - 1 - corner).min(glam::IVec3::splat(POINTS as i32 - 1)));
        for y in from.y..=to.y {
            for z in from.z..=to.z {
                let row = ((z + corner.z) + wide.z * (y + corner.y)) as u64;
                for x in from.x..=to.x {
                    let j = at(x as usize, y as usize, z as usize);
                    if theirs[j] < UNIT as i16 {
                        points.push((row << 20 | (x + corner.x) as u64, theirs[j], [of[j].0, of[j].1]));
                    }
                }
            }
        }
    }
    points.sort_unstable();
    points.dedup_by_key(|point| point.0);
    let mut rows = Rows { first: Vec::with_capacity((wide.y * wide.z) as usize + 1), ..Rows::default() };
    let mut last = None;
    for (key, d, of) in points {
        let (row, x) = ((key >> 20) as usize, (key & 0xF_FFFF) as u16);
        while rows.first.len() <= row {
            rows.first.push(rows.stretches.len() as u32);
            last = None;
        }
        let solid = d == -(UNIT as i16) && of == [0, 0];
        match rows.stretches.last_mut().filter(|stretch| last == Some(x.wrapping_sub(1)) && (stretch.at == SOLID) == solid) {
            Some(stretch) => stretch.len += 1,
            None => rows.stretches.push(Stretch { x, len: 1, at: if solid { SOLID } else { rows.lattice.len() as u32 } }),
        }
        if !solid {
            rows.lattice.push(d);
            rows.made.push(of);
        }
        last = Some(x);
    }
    rows.first.resize((wide.y * wide.z) as usize + 1, rows.stretches.len() as u32);
    rows
}

/// What was baked, of every tree: its head, and its grids by level
/// (none where the tree has none). In memory from before any land is
/// made (`open`).
struct Trees {
    heads: Vec<Head>,
    grids: Vec<Option<Grid>>,
}

static TREES: OnceLock<Trees> = OnceLock::new();

/// A tree's parts in the store, by number: its head, with its far
/// pictures after it (0), then the mesh and the grid of each level
/// (`mesh_part`, `grid_part`).
const HEAD: u8 = 0;

fn mesh_part(l: usize) -> u8 {
    l as u8
}

fn grid_part(l: usize) -> u8 {
    (LEVELS + l) as u8
}

/// Reads the heads of the baked trees, all of which the store has
/// (`Making`), and takes the land's trees from what was baked of them
/// from then on (`trees::baked`): before any land is made. Gives their
/// far pictures, each tree's, in the order of `id`.
pub fn open() -> Vec<Vec<u8>> {
    let (mut heads, mut grids, mut pictures) = (Vec::new(), Vec::new(), Vec::new());
    for id in 0..count() {
        let kept = crate::store::baked(id, HEAD);
        let head: Head = bytemuck::pod_read_unaligned(&kept[..size_of::<Head>()]);
        grids.extend((1..=LEVELS).map(|l| {
            let GridHead { lo, hi, stretches, points } = head.grids[l - 1];
            (stretches > 0).then(|| Grid { lo: lo.into(), hi: hi.into(), of: (id, l), stretches: stretches as usize, points: points as usize, rows: OnceLock::new() })
        }));
        pictures.push(kept[size_of::<Head>()..].to_vec());
        heads.push(head);
    }
    assert!(TREES.set(Trees { heads, grids }).is_ok(), "the baked trees were read twice");
    trees::BAKED.store(true, Ordering::Relaxed);
    pictures
}

/// The heads of the baked trees, in the order of `id`.
pub fn heads() -> &'static [Head] {
    &TREES.get().expect("the baked trees, read").heads
}

/// The mesh of baked tree `id` at level `l`: the parts of `Head::parts`, one after the other.
pub fn mesh(id: usize, l: usize) -> fjall::Slice {
    crate::store::baked(id, mesh_part(l))
}

/// The grid of baked tree `id` at level `l`, if it has one there.
pub fn grid(id: usize, l: usize) -> Option<&'static Grid> {
    TREES.get().filter(|_| (1..=LEVELS).contains(&l)).and_then(|trees| trees.grids[id * LEVELS + l - 1].as_ref())
}

/// How many bytes the grids' rows take, those that have been read.
pub fn grids_read() -> usize {
    let read = TREES.get().into_iter().flat_map(|trees| &trees.grids).flatten().filter_map(|grid| grid.rows.get());
    read.map(|rows| rows.first.len() * 4 + rows.stretches.len() * 8 + rows.lattice.len() * 4).sum()
}

impl Grid {
    fn rows(&self) -> &Rows {
        self.rows.get_or_init(|| {
            let wide = self.hi - self.lo + 1;
            Rows::from_kept(&crate::store::baked(self.of.0, grid_part(self.of.1)), (wide.y * wide.z) as usize, self.stretches, self.points)
        })
    }

    /// What the grid has in the box from `lo` to `hi` (its own lattice
    /// points, the last counted in): `found` is given each stretch of
    /// points that are not plain air, where it begins, and of each
    /// point along x from there how far it is from the tree's surface
    /// and what the tree is made of there.
    pub fn within(&self, lo: glam::IVec3, hi: glam::IVec3, found: &mut impl FnMut(glam::IVec3, &[i16], &[[u8; 2]])) {
        // (What is given of a stretch that is all solid: as many points at a time as a chunk is wide.)
        const INSIDE: ([i16; crate::world::octree::POINTS], [[u8; 2]; crate::world::octree::POINTS]) = ([-(crate::world::octree::UNIT as i16); crate::world::octree::POINTS], [[0; 2]; crate::world::octree::POINTS]);
        let (lo, hi) = (lo.max(self.lo), hi.min(self.hi));
        if lo.cmpgt(hi).any() {
            return;
        }
        let (rows, wide) = (self.rows(), self.hi - self.lo + 1);
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let row = ((z - self.lo.z) + wide.z * (y - self.lo.y)) as usize;
                for &Stretch { x, len, at } in &rows.stretches[rows.first[row] as usize..rows.first[row + 1] as usize] {
                    let begins = self.lo.x + x as i32;
                    let (from, to) = (begins.max(lo.x), (begins + len as i32 - 1).min(hi.x));
                    if from > to {
                        continue;
                    }
                    if at == SOLID {
                        for from in (from..=to).step_by(INSIDE.0.len()) {
                            let count = (to - from + 1).min(INSIDE.0.len() as i32) as usize;
                            found(glam::IVec3::new(from, y, z), &INSIDE.0[..count], &INSIDE.1[..count]);
                        }
                    } else {
                        let range = at as usize + (from - begins) as usize..=at as usize + (to - begins) as usize;
                        found(glam::IVec3::new(from, y, z), &rows.lattice[range.clone()], &rows.made[range]);
                    }
                }
            }
        }
    }
}

/// How wide a pixel is taken to be (cm) at the nearest a level is drawn:
/// half as wide as where the level before ends.
/// The first level is drawn from the camera on: half a centimetre, a
/// trunk an arm's length off.
fn pixel_near(l: usize) -> f32 {
    if l <= 1 { 0.5 } else { trees::pixel_at(l - 1) / 2.0 }
}

/// The wood above the ground, and its limbs: each the run of parts
/// that go on one from another, as far as they are `least` thick (the
/// radius, cm).
fn limbs(tree: &Skeleton, least: f32) -> (Vec<trees::Stick>, Vec<Vec<usize>>) {
    let sticks = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None);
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
    let runs = (0..sticks.len()).filter(|&n| !goes_on[n]).map(|start| std::iter::successors(Some(start), |&n| Some(next[n]).filter(|&n| n != usize::MAX)).take_while(|&n| sticks[n].ra >= least).collect::<Vec<_>>());
    let runs = runs.filter(|run| !run.is_empty()).collect();
    (sticks, runs)
}

/// The wood's tubes for level `l`.
///
/// A limb is a run of short straight parts, each on from the last. A
/// level draws a run in as few tubes as stay within `WOOD_OFF` pixels
/// of it where the level is nearest: the parts between are left out, the
/// straight line from one kept end to the next standing for them
/// (Douglas and Peucker's way with a line). And the limb's far end is
/// closed only where that end is some pixels wide. (A tube for every
/// part, each closed: a full grown oak 300 m off was 3030 triangles
/// of wood, most of it in its crown.)
///
/// The tubes of a run are one skin: where one goes on from another
/// the two have one ring of vertices between them, square to the
/// middle of their two ways. Each had its own two rings at first, and
/// where a limb bent the two stood open on the outside of the bend, a
/// slit with the sky in it, for all that each tube's end was closed
/// by a point. (A ring so placed is a little nearer the limb's line
/// than the limb is thick, by the bend's outside: 99 bends in 100 are
/// under 43 degrees, 7 % there.)
fn tubes(tree: &Skeleton, l: usize) -> (Vec<WoodVertex>, Vec<u32>) {
    let (mut verts, mut idx) = (Vec::new(), Vec::new());
    let px = pixel_near(l);
    // (Gone wherever this level is drawn, and a little nearer: a level is kept a little past where it hands over, forest.rs.)
    let least = if l > 1 { WOOD_GONE.0 * px * 0.85 } else { 0.0 };
    let (sticks, mut limbs) = limbs(tree, least);
    if l <= CARVED_TO && sticks.iter().any(|w| w.cut.is_some()) {
        // (Without the parts something was cut off, `carved`: a limb is what is left of it on either side.)
        limbs = limbs.iter().flat_map(|run| run.split(|&n| sticks[n].cut.is_some())).filter(|run| !run.is_empty()).map(|run| run.to_vec()).collect();
    }
    // A run's skin: a ring round each of its ends, `(where, which way the limb goes there, how thick it is, the stick that starts there)`,
    // and the triangles from each ring to the next.
    let mut skin = |ends: &[(Vec3, Vec3, f32, &trees::Stick)]| {
        // Each end thins away by its own radius: a limb goes from its
        // tip inward as it gets further, the same whichever level draws
        // it. By the radius at the tube's start for both, a level that
        // drew three parts as one tube kept the last two where the level
        // before it had let them go: a bough's end came and went where
        // one level handed over to the next.
        let vertex = |p: Vec3, out: Vec3, r: f32, w: &trees::Stick| {
            let n = (out * 127.0).round();
            WoodVertex { pos: p.to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, w.bark as i8], extra: [w.axis, 0, 0, 0], radius: r }
        };
        let way = ends[0].1;
        let mut aside = way.cross(if way.y.abs() < 0.9 { Vec3::Y } else { Vec3::X }).normalize();
        // (The ring before: its first vertex, and how many it has.)
        let mut before: Option<(u32, u32)> = None;
        for &(p, way, r, w) in ends {
            // (Each ring begins on the side the one before it does, the limb not twisted between them.)
            aside = (aside - way * aside.dot(way)).normalize_or(way.any_orthonormal_vector());
            let up = way.cross(aside);
            // (A side some three pixels wide where it is nearest; and the middle of none further inside the wood than 0.4
            // of a cell. The ray to the sun starts 0.55 of a cell off the side, `ray_start`, and goes through the octrees,
            // where the limb is round: it must not start in the limb's own wood.)
            let round = std::f32::consts::PI / (0.8 * rings::cell(l) as f32 / r).sqrt();
            let sides = ((std::f32::consts::TAU * r.max(WOOD_LEAST * px) / px / 3.0).ceil() as u32).clamp(3, 16).max(round.ceil() as u32);
            let first = verts.len() as u32;
            for k in 0..sides {
                let turn = k as f32 / sides as f32 * std::f32::consts::TAU;
                verts.push(vertex(p, aside * turn.cos() + up * turn.sin(), r, w));
            }
            if let Some((from, count)) = before {
                // Round the two rings together, whichever has its next vertex sooner. (Each triangle's first vertex is
                // of the ring before: the way its bark runs is that vertex's, and so the tube's own.)
                let (mut i, mut j) = (0, 0);
                while i < count || j < sides {
                    if j == sides || i < count && (i + 1) * sides <= (j + 1) * count {
                        idx.extend([from + i, from + (i + 1) % count, first + j % sides]);
                        i += 1;
                    } else {
                        idx.extend([from + i % count, first + (j + 1) % sides, first + j]);
                        j += 1;
                    }
                }
            }
            before = Some((first, sides));
        }
        // (The far end is closed by a point. The start is in the wood it grows from.)
        let (&(p, way, r, w), (from, count)) = (ends.last().unwrap(), before.unwrap());
        if r.max(WOOD_LEAST * px) > 1.5 * px {
            let point = verts.len() as u32;
            verts.push(vertex(p, way, r, w));
            idx.extend((0..count).flat_map(|k| [from + k, from + (k + 1) % count, point]));
        }
    };
    for run in limbs {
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
            if off(furthest) > WOOD_OFF * px {
                kept[furthest] = true;
                todo.extend([(from, furthest), (furthest, to)]);
            }
        }
        let kept: Vec<usize> = (0..ends.len()).filter(|&k| kept[k]).collect();
        // (Where two parts meet that are not as thick, as the thicker: what grows from there starts in the wood.)
        let way = |k: usize| (ends[kept[k + 1]] - ends[kept[k]]).normalize_or(Vec3::Y);
        let last = kept.len() - 1;
        let rings: Vec<_> = (0..=last)
            .map(|k| {
                let (before, after) = (run.get(kept[k].wrapping_sub(1)).map(|&n| &sticks[n]), run.get(kept[k]).map(|&n| &sticks[n]));
                let along = if k == 0 { way(0) } else if k == last { way(k - 1) } else { (way(k - 1) + way(k)).normalize_or(way(k)) };
                (ends[kept[k]], along, before.map_or(0.0, |w| w.rb).max(after.map_or(0.0, |w| w.ra)), after.or(before).unwrap())
            })
            .collect();
        skin(&rings);
    }
    (verts, idx)
}

/// The leaf cards of level `l`.
fn cards(tree: &Skeleton, l: usize) -> (Vec<Vertex>, Vec<u32>) {
    let s = rings::cell(l) as f32;
    let cards: Vec<trees::Card> = tree.cards().iter().filter_map(|c| c.in_ring(s)).map(|c| trees::Card { foot: c.foot / s, along: c.along / s, across: c.across / s, ..c }).collect();
    let mesh = crate::gpu::mesh::with_cards(&cards, s, Default::default());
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
    /// Of what each is, and which way it runs if it is wood.
    of: Vec<(u8, u8)>,
    tris: Vec<[u32; 3]>,
}

/// The surface of the tree's masses of foliage in the cells of level
/// `l`: a vertex in each cell the surface passes through, where
/// `mesh::vertex` puts it, and across each edge of the lattice that
/// goes through the surface, a square of the four cells round it.
fn masses(tree: &Arc<Skeleton>, l: usize) -> Surface {
    let Some((lo, hi)) = tree.foliage.bounds() else { return Surface::default() };
    let further = trees::Foliage::reach(rings::cell(l) as f32) + rings::cell(l) as f32;
    surface(tree, l, lo - further, hi + further, false)
}

/// The levels in which a cut is drawn as it is (cells of 2 to 8 cm); further off the wood is whole tubes.
const CARVED_TO: usize = 3;
/// See `carved`.
const CARVED_ERROR: f32 = 0.1;

/// The wood of the parts of a tree that something was cut off
/// (`Skeleton::cut_parts`), as it is left: a tube has no holes. Told
/// as the tubes are, each vertex as a place `UNDER` it and how far out
/// of that it is. `simpler`: with fewer triangles, no further from
/// that than `CARVED_ERROR` of a cell.
fn carved(tree: &Skeleton, l: usize, simpler: bool) -> (Vec<WoodVertex>, Vec<u32>) {
    const UNDER: f32 = 20.0;
    let Some(cut) = tree.cut_parts().map(Arc::new) else { return Default::default() };
    let ((lo, hi), out) = (crate::trees::felled::reach(&cut), 2.0 * rings::cell(l) as f32);
    let surface = surface(&cut, l, lo - out, hi + out, true);
    let (kept, idx) = if simpler {
        let mut simpler = Simpler::new(&surface);
        simpler.to((CARVED_ERROR * rings::cell(l) as f32) as f64);
        simpler.left()
    } else {
        ((0..surface.pos.len() as u32).collect(), surface.tris.iter().flatten().copied().collect())
    };
    let verts = kept.iter().map(|&v| (surface.pos[v as usize], surface.normal[v as usize], surface.of[v as usize])).map(|(p, n, (bark, axis))| {
        let n = (n * 127.0).round();
        WoodVertex { pos: (p - n.normalize_or(Vec3::Y) * UNDER).to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, bark as i8], extra: [axis, 0, 0, 0], radius: UNDER }
    }).collect();
    (verts, idx)
}

/// The surface of a tree's wood, or of its masses of foliage, in the cells of level `l`, in the box from `lo` to `hi`: see `masses`.
fn surface(tree: &Arc<Skeleton>, l: usize, lo: Vec3, hi: Vec3, wood: bool) -> Surface {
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
struct Simpler {
    pos: Vec<DVec3>,
    /// The planes summed (ten numbers of a symmetric matrix of four), and their weights.
    planes: Vec<[f64; 10]>,
    weight: Vec<f64>,
    /// What each is of: one becomes no other's of something else.
    made: Vec<u8>,
    tris: Vec<[u32; 3]>,
    /// The triangles each vertex is a corner of (some of them gone: `tris` says).
    of: Vec<Vec<u32>>,
    /// How many times each vertex has taken another in: a joining weighed before the last is weighed again.
    version: Vec<u32>,
    gone: Vec<bool>,
    heap: BinaryHeap<Joining>,
}

/// One vertex becoming another: what it costs (the bits of it), the two, and the `version` each had when it was weighed. The cheapest comes first.
type Joining = std::cmp::Reverse<(u64, u32, u32, u32, u32)>;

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

/// How far a tree reaches from its axis and how high (cm): its wood, its masses of foliage and its leaf cards.
fn reach(tree: &Skeleton) -> [f32; 2] {
    let mut reach = [1.0f32, 1.0];
    let mut add = |p: Vec3, r: f32| reach = [reach[0].max(p.x.hypot(p.z) + r), reach[1].max(p.y + r)];
    for w in tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None) {
        add(w.a, w.ra);
        add(w.b, w.rb);
    }
    if let Some((lo, hi)) = tree.foliage.bounds() {
        add(Vec3::new(lo.x.abs().max(hi.x.abs()), hi.y, lo.z.abs().max(hi.z.abs())), 0.0);
    }
    for c in tree.cards() {
        for p in [c.foot - c.across * 0.5, c.foot + c.across * 0.5, c.foot + c.along - c.across * 0.5, c.foot + c.along + c.across * 0.5] {
            add(p, 0.0);
        }
    }
    reach
}

/// The pictures of a tree that stand for it far off: what its last
/// level of meshes shows, seen from `FAR_VIEWS` sides, each
/// `FAR_TEXELS` texels across and again at each smaller size, one
/// after the other as the graphics card keeps them. They are fitted
/// to `reach`.
///
/// A texel says what is nearest the eye there (`far_texel`): its material
/// (0: nothing), the number of the leaf card it is of if it is of
/// one, which way it faces, and whether there is wood behind it, which
/// is what shows when the leaves are down. And, apart, how near the eye
/// it is, from the picture's square through the tree's middle: from the
/// most it can be behind it (0) to the most in front (255), which
/// `fs_far` puts it back to, so that it is lit from where the mesh's
/// surface was. A leaf card is there where
/// the leaves of the cards through a texel fill `FAR_FILL` of it
/// together (`on_spray`); and so is the wood, all its parts through
/// the texel together, each as thick as the mesh is drawn where the
/// picture takes over, or not there. (Each as thick as it is, all
/// were counted: under the snow a bush had dark specks and a stump as
/// a picture, and nothing nearer, as a mesh.)
///
/// Nothing may be larger here than the mesh shows it, or a plant grows
/// at one step as one walks away. From three places over a wood in
/// July, 1272 x 720, against the same with meshes three times as far:
/// 5694, 5119 and 3627 pixels more than 24 levels off with cards as
/// filled squares, all the wood, and masses the mesh did not show;
/// 2570, 2377 and 1784 now. It flickers about as it did: from two of them,
/// pixels that change by more than 4 levels from a frame to the next,
/// standing, 76 and 74 before, 55 and 58 now; by more than 24, the
/// camera going 1 cm aside a frame, 44 and 65, now 47 and 52.
fn far(tree: &Skeleton, reach: [f32; 2], cards: &[trees::Card], pos: &[Vec3], normal: &[Vec3], idx: &[u32]) -> Vec<u8> {
    // (A pixel where the picture takes over from the meshes: at every size it is drawn as they are there.)
    let pixel = size(reach) / FAR_PIXELS;
    // (The wood as `wood_out` in mesh.wgsl draws it there: how thick, or not at all. A bush's thin stems, each as thick as it is,
    // filled the texels at its foot together, and it stood on a dark trunk that its mesh had nothing of.)
    let seen_as = |r: f32| r.max(WOOD_LEAST * pixel) * crate::world::terrain::smoothstep(WOOD_GONE.0, WOOD_GONE.1, r / pixel);
    let mut sticks = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None);
    let bark = sticks.first().map_or(0, |w| w.bark);
    for w in &mut sticks {
        (w.ra, w.rb) = (seen_as(w.ra), seen_as(w.rb));
    }
    sticks.retain(|w| w.ra.max(w.rb) > 0.0);
    let centre = Vec3::new(0.0, reach[1] * 0.5, 0.0);
    let mut bytes = Vec::with_capacity(FAR_BYTES);
    for mip in 0..FAR_MIPS {
        let n = FAR_TEXELS >> mip;
        let (wide, high) = (FAR_VIEWS.0 * n, FAR_VIEWS.1 * n);
        let mut picture = vec![0u8; wide * high * 4];
        let mut nearness = vec![128u8; wide * high];
        for e in 0..FAR_VIEWS.1 {
            for a in 0..FAR_VIEWS.0 {
                // (The way to the eye, and the picture's two ways: the same as `vs_far` has them.)
                let (el, az) = ((e as f32 * 30.0).to_radians(), (a as f32 * 360.0 / FAR_VIEWS.0 as f32).to_radians());
                let to_eye = Vec3::new(el.cos() * az.cos(), el.sin(), el.cos() * az.sin());
                let right = Vec3::new(az.sin(), 0.0, -az.cos());
                let up = to_eye.cross(right);
                let half = [reach[0], reach[1] * 0.5 * el.cos() + reach[0] * el.sin()];
                let texel = 2.0 * half[0] / n as f32;
                // (The most anything of it can be in front of the square or behind it: as `vs_far` has it.)
                let deep = reach[0] * el.cos() + reach[1] * 0.5 * el.sin();
                // (In the picture, in texels, and how near the eye.)
                let seen = |p: Vec3| {
                    let q = p - centre;
                    Vec3::new((q.dot(right) / half[0] * 0.5 + 0.5) * n as f32, (0.5 - q.dot(up) / half[1] * 0.5) * n as f32, q.dot(to_eye))
                };
                let mut near = vec![f32::MIN; n * n];
                // (What is nearest: its material, the way it faces, and its card's number.)
                let mut top = vec![(0u8, Vec3::ZERO, 0u8); n * n];
                // (How much of each texel the leaf cards fill, and the nearest of them there.)
                let mut leaves = vec![0.0f32; n * n];
                let mut card = vec![(f32::MIN, 0u8, Vec3::ZERO, 0u8); n * n];
                for c in cards {
                    let corners = [c.foot - c.across * 0.5, c.foot + c.across * 0.5, c.foot + c.along + c.across * 0.5, c.foot + c.along - c.across * 0.5].map(seen);
                    let (lo, hi) = (corners[0].min(corners[1]).min(corners[2]).min(corners[3]), corners[0].max(corners[1]).max(corners[2]).max(corners[3]));
                    let (wide, long) = ((corners[1] - corners[0]).truncate(), (corners[3] - corners[0]).truncate());
                    let area = wide.perp_dot(long);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let of_card = pixel / c.across.length();
                    let within = |x: f32, y: f32| {
                        // (Where on the card: across it, and from its foot up.)
                        let p = glam::Vec2::new(x, y) - corners[0].truncate();
                        let (u, v) = (p.perp_dot(long) / area, wide.perp_dot(p) / area);
                        (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) && on_spray(c.material, u, v, of_card)
                    };
                    let depth = (corners[0].z + corners[2].z) * 0.5;
                    for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().clamp(0.0, n as f32) as usize) {
                        for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().clamp(0.0, n as f32) as usize) {
                            // (Nine places in the texel.)
                            let inside = (0..9).filter(|k| within(i as f32 + (k % 3) as f32 / 3.0 + 1.0 / 6.0, j as f32 + (k / 3) as f32 / 3.0 + 1.0 / 6.0)).count();
                            if inside == 0 {
                                continue;
                            }
                            leaves[j * n + i] += inside as f32 / 9.0;
                            if depth > card[j * n + i].0 {
                                card[j * n + i] = (depth, c.material, c.normal, c.hash);
                            }
                        }
                    }
                }
                // (How much of each texel the wood fills, and the nearest of it that fills half a texel by itself.)
                let mut wood = vec![0.0f32; n * n];
                let mut limb = vec![(f32::MIN, Vec3::ZERO, 0u8); n * n];
                for t in idx.chunks_exact(3) {
                    let [p0, p1, p2] = [seen(pos[t[0] as usize]), seen(pos[t[1] as usize]), seen(pos[t[2] as usize])];
                    let area = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
                    if area.abs() < 1e-9 {
                        continue;
                    }
                    let (lo, hi) = (p0.min(p1).min(p2), p0.max(p1).max(p2));
                    for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().min(n as f32) as usize) {
                        for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().min(n as f32) as usize) {
                            let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
                            let w0 = ((p1.x - x) * (p2.y - y) - (p1.y - y) * (p2.x - x)) / area;
                            let w1 = ((p2.x - x) * (p0.y - y) - (p2.y - y) * (p0.x - x)) / area;
                            let w2 = 1.0 - w0 - w1;
                            let depth = w0 * p0.z + w1 * p1.z + w2 * p2.z;
                            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 || depth <= near[j * n + i] {
                                continue;
                            }
                            near[j * n + i] = depth;
                            let faces = normal[t[0] as usize] * w0 + normal[t[1] as usize] * w1 + normal[t[2] as usize] * w2;
                            top[j * n + i] = (tree.leaf, faces, 0);
                        }
                    }
                }
                for w in &sticks {
                    let (a, b) = (seen(w.a), seen(w.b));
                    // (A texel is not as high as it is wide: distances are taken in cm, and a texel's size across the part and along it.)
                    let tall = 2.0 * half[1] / n as f32;
                    let widest = (w.ra.max(w.rb) / texel.min(tall)).ceil() + 1.0;
                    let (lo, hi) = (a.min(b) - widest, a.max(b) + widest);
                    let cm = |x: f32, y: f32| glam::Vec2::new(x * texel, y * tall);
                    let (a2, b2) = (cm(a.x, a.y), cm(b.x, b.y));
                    let runs = (b2 - a2).normalize_or(glam::Vec2::X);
                    let (wide, long) = (runs.y.abs() * texel + runs.x.abs() * tall, runs.x.abs() * texel + runs.y.abs() * tall);
                    for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().clamp(0.0, n as f32) as usize) {
                        for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().clamp(0.0, n as f32) as usize) {
                            let p = cm(i as f32 + 0.5, j as f32 + 0.5);
                            let along = if (b2 - a2).length_squared() > 0.0 { ((p - a2).dot(b2 - a2) / (b2 - a2).length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                            let off = p - a2.lerp(b2, along);
                            let thick = w.ra + (w.rb - w.ra) * along;
                            // (Across the part, how much of the texel it covers; along it, how much of the texel it is long.)
                            let across = (thick + 0.5 * wide - off.length()).clamp(0.0, (2.0 * thick).min(wide)) / wide;
                            if across <= 0.0 {
                                continue;
                            }
                            wood[j * n + i] += across * (((b2 - a2).length() + 2.0 * thick) / long).min(1.0);
                            let depth = a.z + (b.z - a.z) * along + thick;
                            if across >= 0.5 && depth > limb[j * n + i].0 {
                                let aside = (right * off.x - up * off.y) / thick.max(off.length());
                                limb[j * n + i] = (depth, aside + to_eye * (1.0 - aside.length_squared()).max(0.0).sqrt(), w.bark);
                            }
                        }
                    }
                }
                for j in 0..n {
                    for i in 0..n {
                        let at = j * n + i;
                        let (mut material, mut faces, mut number) = top[at];
                        let mut nearest = near[at];
                        if leaves[at] >= FAR_FILL && card[at].0 > nearest {
                            (nearest, material, faces, number) = (card[at].0, card[at].1, card[at].2, card[at].3);
                        }
                        let behind = wood[at] >= FAR_FILL;
                        if behind && limb[at].0 > nearest {
                            (material, faces, number) = (limb[at].2, limb[at].1, 0);
                            nearest = limb[at].0;
                        } else if behind && material == 0 {
                            (material, faces, nearest) = (bark, Vec3::new(to_eye.x, 0.0, to_eye.z), 0.0);
                        }
                        let to = (e * n + j) * wide + a * n + i;
                        picture[to * 4..to * 4 + 4].copy_from_slice(&far_texel(material, number, faces.normalize_or(to_eye), behind));
                        if material != 0 {
                            nearness[to] = ((nearest / deep * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                    }
                }
            }
        }
        bytes.extend(picture);
        bytes.extend(nearness);
    }
    bytes
}

/// Whether there is a leaf at (`u`, `v`) of a leaf card, in a picture:
/// the spray the mesh pass draws there (`shoot_soft` and
/// `fir_spray_seen` in leaves.wgsl, written here a second time: what
/// changes there changes here). `pixel`: of the card's width. A twig
/// is left out, and the fine edge of a leaf: under a texel, both.
///
/// (Each card was taken to be half leaves all over, and a texel to be
/// leaves from a half on: one card filled its whole square, where an
/// oak's spray covers 0.22 of it. Bushes and young trees went from
/// sprays to slabs as they became their pictures.)
fn on_spray(material: u8, u: f32, v: f32, pixel: f32) -> bool {
    use crate::terrain as t;
    let p = glam::Vec2::new(u - 0.5, v);
    // (A leaf `len` long from its stalk's foot, its half width `half` of the way along it.)
    let leaf = |foot: glam::Vec2, way: glam::Vec2, len: f32, half: fn(f32) -> f32| {
        let (d, way) = (p - foot, way.normalize());
        let a = d.dot(way) / len;
        a > 0.0 && a < 1.0 && d.perp_dot(way).abs() < len * half(a)
    };
    let at = glam::Vec2::new;
    let side = |k: u32| if k & 1 == 1 { 1.0 } else { -1.0 };
    let up = glam::Vec2::Y;
    match material {
        // A fern's frond: its outline, half as wide and whole, for its leaflets and the gaps between them.
        t::FERN_LEAVES => p.x.abs() <= 0.21 * (v * 5.0).min(1.0) * (1.0 - v).max(0.0).powf(0.8),
        t::NEEDLES | t::JUNIPER => {
            // (`frond_seen`, its needles closed into a strip.)
            let frond = |q: glam::Vec2, len: f32, from: f32, needle: f32| {
                let along = q.y - q.x.abs() * 1.1;
                let shorter = (1.0 - 0.45 * (along - from) / (len - from)) / (1.0f32 + 1.1 * 1.1).sqrt();
                (q.x.abs() < 0.75 * pixel && q.y > 0.0 && q.y < len) || (along >= from && along <= len && q.x.abs() < (needle * 0.405 * shorter).max(0.75 * pixel))
            };
            frond(p, 0.92, 0.04, 0.085) || (0..4).any(|k| {
                let (q, way) = (p - at(0.0, 0.12 + 0.17 * k as f32), at(side(k) * (0.80 - 0.08 * k as f32), 0.62).normalize());
                frond(at(q.perp_dot(way), q.dot(way)), 0.46 - 0.07 * k as f32, 0.03, 0.07)
            })
        }
        t::BIRCH_LEAVES => {
            let half = |a: f32| 0.44 * (a * 5.0).min(1.0) * (1.0 - a).powf(0.75) * 0.9;
            leaf(at(0.0, 0.84), up, 0.15, half) || (0..6).any(|k| {
                let way = at(side(k) * 0.90, 0.25 + 0.06 * (k % 3) as f32).normalize();
                leaf(at(0.0, 0.06 + k as f32 * 0.13) + way * 0.09, way, 0.27, half)
            })
        }
        t::MAPLE_LEAVES => {
            let half = |a: f32| 0.56 * ((a - 0.12).max(0.0) / 0.15).min(1.0) * (1.0 - a).sqrt() * (0.4 + 0.6 * ((a - 0.3) * 11.0).cos().abs().powf(1.5));
            leaf(at(0.0, 0.62), up, 0.36, half) || (0..6).any(|k| leaf(at(0.0, 0.06 + (k / 2) as f32 * 0.22), at(side(k) * 0.86, 0.5), 0.40, half))
        }
        t::GINKGO_LEAVES => {
            let half = |a: f32| 0.60 * ((a - 0.3).max(0.0) / 0.7).powf(0.8) * ((1.0 - a) / 0.08).min(1.0).sqrt();
            leaf(at(0.0, 0.62), up, 0.30, half) || (0..5).any(|k| leaf(at(0.0, 0.05 + k as f32 * 0.125), at(side(k) * 0.74, 0.67), 0.33, half))
        }
        _ => {
            // An oak's, a bush's, and a cherry's in leaf.
            let half: fn(f32) -> f32 = if material == t::CHERRY_LEAVES { |a| 0.30 * a.powf(0.55) * (1.0 - a).powf(0.8) } else { |a| 0.40 * a.powf(0.7) * (1.0 - a).sqrt() * (0.78 + 0.22 * (a * 25.0).cos()) };
            leaf(at(0.0, 0.62), up, 0.38, half) || (0..5).any(|k| leaf(at(0.0, 0.04 + k as f32 * 0.125), at(side(k) * 0.80, 0.60), 0.42, half))
        }
    }
}

/// A texel of a far picture, as `fs_far` reads it: the material, the
/// leaf card's number (0: not of a card), and the way it faces in two
/// numbers (as an octahedron unfolds), the first in seven bits with
/// whether there is wood behind in the eighth.
fn far_texel(material: u8, card: u8, faces: Vec3, wood_behind: bool) -> [u8; 4] {
    let f = faces / (faces.x.abs() + faces.y.abs() + faces.z.abs());
    let mut flat = glam::Vec2::new(f.x, f.y);
    if f.z < 0.0 {
        flat = glam::Vec2::new((1.0 - f.y.abs()) * f.x.signum(), (1.0 - f.x.abs()) * f.y.signum());
    }
    [material, card, ((flat.x * 0.5 + 0.5) * 127.0).round() as u8 | (wood_behind as u8) << 7, ((flat.y * 0.5 + 0.5) * 255.0).round() as u8]
}

/// What there is to say of a tree: its trunk's radius at the foot, its
/// height and how far it spreads (cm), how far and how high its far
/// pictures reach (`far`), and for each level how many vertices and
/// indices its wood has, its leaf cards and its masses, and its grid.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Head {
    pub girth: f32,
    pub height: f32,
    pub spread: f32,
    pub far: [f32; 2],
    /// Its bark (a material): what its far pictures show where its leaves are down.
    pub bark: u32,
    pub counts: [[u32; 6]; LEVELS],
    grids: [GridHead; LEVELS],
}

/// The box of a grid, and how many stretches and points its rows are: none, the tree has no grid there.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GridHead {
    lo: [i32; 3],
    hi: [i32; 3],
    stretches: u32,
    points: u32,
}

impl Head {
    /// Where the parts are in the mesh of level `l`: its wood's vertices and indices, its cards' and its masses', each from which byte and how many.
    pub fn parts(&self, l: usize) -> [(usize, usize); 6] {
        let mut at = 0;
        let sizes = [size_of::<WoodVertex>(), 4, size_of::<Vertex>(), 4, size_of::<Vertex>(), 4];
        std::array::from_fn(|i| {
            let size = self.counts[l - 1][i] as usize * sizes[i];
            at += size;
            (at - size, size)
        })
    }
}

/// One tree baked: each part of it there is to keep, by its number, its head the last.
/// What is drawn of a tree at one level: the tubes of its wood, its
/// leaf cards and its masses of foliage, each vertices and indices.
#[derive(Default)]
pub struct Meshes {
    pub wood: (Vec<WoodVertex>, Vec<u32>),
    pub cards: (Vec<Vertex>, Vec<u32>),
    pub mass: (Vec<Vertex>, Vec<u32>),
}

/// A tree's meshes for the levels 1 to `last`, and the places and the
/// ways out of the vertices of the last one's masses (cm).
pub fn meshes(tree: &Arc<Skeleton>, last: usize) -> (Vec<Meshes>, (Vec<Vec3>, Vec<Vec3>)) {
    let mut far_mass: (Vec<Vec3>, Vec<Vec3>) = Default::default();
    let mut levels = Vec::with_capacity(last);
    // (The masses' surface a level is made from, the level whose cells it is of, and what is left of it.)
    let mut from: Option<(usize, Surface, Simpler)> = None;
    for l in 1..=last {
        let wood = wood_of(tree, l, false);
        let cards = if l <= MASS_FROM { cards(tree, l) } else { Default::default() };
        let mut mass = (Vec::new(), Vec::new());
        if l >= MASS_FROM {
            let s = rings::cell(l) as f32;
            let of = l.saturating_sub(MASS_FINER).max(MASS_FROM);
            if from.as_ref().is_none_or(|from| from.0 != of) {
                let surface = masses(tree, of);
                from = Some((of, Simpler::new(&surface), surface)).map(|(of, simpler, surface)| (of, surface, simpler));
            }
            let (_, surface, simpler) = from.as_mut().unwrap();
            simpler.to((MASS_ERROR * s) as f64);
            let (kept, idx) = simpler.left();
            mass.0 = kept.iter().map(|&v| {
                let n = (surface.normal[v as usize] * 127.0).round();
                Vertex { pos: (surface.pos[v as usize] / s).to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, tree.leaf as i8], extra: [0; 4] }
            }).collect();
            mass.1 = idx;
            if l == last {
                far_mass = kept.iter().map(|&v| (surface.pos[v as usize], surface.normal[v as usize])).unzip();
            }
        }
        levels.push(Meshes { wood, cards, mass });
    }
    (levels, far_mass)
}

/// The meshes of a tree that is not one of those baked (a piece of a
/// cut one, falling.rs), for as far as it is a mesh: the levels 1 to
/// `mesh_last`, or only those before its masses of foliage (`near`).
/// Those are quickly made: 19 ms for the whole of an old oak, where
/// its masses made simpler take 2.4 s more (measured on the oak of
/// seed 1, stage 3).
pub fn meshes_of(tree: &Arc<Skeleton>, near: bool) -> Vec<Meshes> {
    let last = mesh_last(size(reach(tree)));
    meshes(tree, if near { last.min(MASS_FROM - 1) } else { last }).0
}

/// The levels a tree's wood and its masses of foliage are told to the
/// rays in while it moves (movers.rs): the masses in the cells the rays
/// read the land's in near the camera.
const RAYS_WOOD: usize = 2;
const RAYS_MASSES: usize = (trees::NEAR_LEAVES as u32).ilog2() as usize;

/// The triangles of a tree's wood, and those of its masses of foliage, from its foot (cm).
pub fn for_rays(tree: &Arc<Skeleton>) -> ((Vec<Vec3>, Vec<[u32; 3]>), (Vec<Vec3>, Vec<[u32; 3]>)) {
    let (verts, idx) = wood_of(tree, RAYS_WOOD, false);
    let out = |v: &WoodVertex| Vec3::from(v.pos) + Vec3::new(v.normal[0] as f32, v.normal[1] as f32, v.normal[2] as f32).normalize_or_zero() * v.radius;
    let masses = masses(tree, RAYS_MASSES);
    ((verts.iter().map(out).collect(), idx.as_chunks().0.to_vec()), (masses.pos, masses.tris))
}

/// The last level a tree is a mesh at.
pub fn last_of(tree: &Skeleton) -> usize {
    mesh_last(size(reach(tree)))
}

/// Of one of the levels before the masses of foliage, what is kept of a
/// tree that was cut: its wood, with what was cut made simpler
/// (`carved`). (Its leaf cards are quick to make: `with_cards`.)
pub fn near_wood(tree: &Skeleton, l: usize) -> Meshes {
    Meshes { wood: wood_of(tree, l, true), cards: Default::default(), mass: Default::default() }
}

/// That, with its leaf cards, as it is drawn.
pub fn with_cards(meshes: Meshes, tree: &Skeleton, l: usize) -> Meshes {
    Meshes { cards: cards(tree, l), ..meshes }
}

/// A level's wood: its tubes, and what a cut left of the parts it went into.
fn wood_of(tree: &Skeleton, l: usize, simpler: bool) -> (Vec<WoodVertex>, Vec<u32>) {
    let mut wood = tubes(tree, l);
    if l <= CARVED_TO {
        let (verts, idx) = carved(tree, l, simpler);
        let first = wood.0.len() as u32;
        wood.0.extend(verts);
        wood.1.extend(idx.into_iter().map(|i| first + i));
    }
    wood
}

impl Meshes {
    /// As it is kept: how many there are of each, then all of them.
    pub fn to_bytes(&self) -> Vec<u8> {
        let counts = [self.wood.0.len(), self.wood.1.len(), self.cards.0.len(), self.cards.1.len(), self.mass.0.len(), self.mass.1.len()].map(|count| count as u32);
        let parts: [&[u8]; 7] = [bytemuck::bytes_of(&counts), bytemuck::cast_slice(&self.wood.0), bytemuck::cast_slice(&self.wood.1), bytemuck::cast_slice(&self.cards.0), bytemuck::cast_slice(&self.cards.1), bytemuck::cast_slice(&self.mass.0), bytemuck::cast_slice(&self.mass.1)];
        parts.concat()
    }

    /// None if it is not as long as it says.
    pub fn from_bytes(bytes: &[u8]) -> Option<Meshes> {
        fn part<T: Pod>(rest: &mut &[u8], count: u32) -> Option<Vec<T>> {
            let (first, after) = rest.split_at_checked(count as usize * size_of::<T>())?;
            *rest = after;
            Some(bytemuck::pod_collect_to_vec(first))
        }
        let rest = &mut &bytes[..];
        let n: Vec<u32> = part(rest, 6)?;
        let meshes = Meshes { wood: (part(rest, n[0])?, part(rest, n[1])?), cards: (part(rest, n[2])?, part(rest, n[3])?), mass: (part(rest, n[4])?, part(rest, n[5])?) };
        rest.is_empty().then_some(meshes)
    }
}

fn bake(species: Species, seed: u32, stage: usize) -> Vec<(u8, Vec<u8>)> {
    let tree = Arc::new(trees::grow(species, seed, trees::STAGES[stage]));
    let bark = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None).first().map_or(0, |w| w.bark as u32);
    let mut head = Head { girth: tree.girth, height: tree.height, spread: tree.spread, far: reach(&tree), bark, ..Head::zeroed() };
    let last = mesh_last(size(head.far));
    let (levels, far_mass) = meshes(&tree, last);
    let mut kept: Vec<(u8, Vec<u8>)> = Vec::new();
    // Its pictures: of what the last level draws, its leaf cards, its masses and its wood.
    // (The cards as they are drawn where the picture takes over. As the level holds them they are as large as at its far
    // side, 2.8 times life size, all but a few of them: a fern's picture was a heap of green slabs.)
    // (And of the cards and the masses, those the shader draws there: each from the middle of where it comes or goes. A plant
    // 2.6 to 3.6 m high had its masses in its picture, and its mesh none of them where the picture took over.)
    let pixel = size(head.far) / FAR_PIXELS;
    let middle = |(from, to): (f32, f32)| (from + to) * 0.5;
    let with_cards = last <= MASS_FROM && pixel / trees::Card::fewer(pixel).sqrt() < middle(trees::LEAVES_GO);
    let with_mass = last > MASS_FROM || pixel >= middle(trees::MASS_IN) * trees::pixel_at(MASS_FROM - 1);
    let shown: Vec<trees::Card> = if with_cards { tree.cards().iter().filter_map(|c| c.seen_at(pixel)).collect() } else { Vec::new() };
    let pictures = far(&tree, head.far, &shown, &far_mass.0, &far_mass.1, if with_mass { &levels[last - 1].mass.1 } else { &[] });
    for (l, Meshes { wood, cards, mass }) in (1..=last).zip(&levels) {
        head.counts[l - 1] = [wood.0.len(), wood.1.len(), cards.0.len(), cards.1.len(), mass.0.len(), mass.1.len()].map(|count| count as u32);
        let parts: [&[u8]; 6] = [bytemuck::cast_slice(&wood.0), bytemuck::cast_slice(&wood.1), bytemuck::cast_slice(&cards.0), bytemuck::cast_slice(&cards.1), bytemuck::cast_slice(&mass.0), bytemuck::cast_slice(&mass.1)];
        kept.push((mesh_part(l), parts.concat()));
    }
    // Its grids, for the land's octrees.
    for l in GRIDS_FROM..=LEVELS {
        let (s, sticks) = (rings::cell(l) as f32, tree.wood_on(rings::cell(l) as f32, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None));
        let (mut lo, mut hi) = sticks.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), w| (lo.min(w.a.min(w.b) - w.ra), hi.max(w.a.max(w.b) + w.ra)));
        if let Some((first, last)) = tree.foliage.bounds() {
            let further = trees::Foliage::reach(s);
            (lo, hi) = (lo.min(first - further), hi.max(last + further));
        }
        if lo.x > hi.x {
            continue;
        }
        let (mut chunks, mut within) = (Vec::new(), (glam::IVec3::MAX, glam::IVec3::MIN));
        for (cx, cz) in columns(l, lo - 4.0 * s, hi + 4.0 * s) {
            let column = crate::world::land::Column::alone(l, cx, cz, &tree, true, true);
            for cy in column.chunks() {
                let voxels = column.voxels(cy);
                if let Some(octree) = voxels.tree() {
                    octree.cells([0; 3], [CHUNK as usize - 1; 3], &mut |at, _| {
                        let cell = glam::IVec3::new(cx, cy, cz) * CHUNK + glam::IVec3::new(at[0] as i32, at[1] as i32, at[2] as i32);
                        within = (within.0.min(cell), within.1.max(cell + 1));
                    });
                    chunks.push(([cx, cy, cz], voxels));
                }
            }
        }
        if !chunks.is_empty() {
            let rows = rows_of(within.0, within.1, &chunks);
            head.grids[l - 1] = GridHead { lo: within.0.to_array(), hi: within.1.to_array(), stretches: rows.stretches.len() as u32, points: rows.lattice.len() as u32 };
            kept.push((grid_part(l), rows.kept()));
        }
    }
    kept.push((HEAD, [bytemuck::bytes_of(&head), &pictures].concat()));
    kept
}

/// What the trees are baked by, as one number: the sources of this
/// program that they come from. The store keeps it with the trees, and another
/// program's trees are made again: 11 s of all the processor's
/// threads, after any change to these files, a comment as well. (A
/// number to be changed by hand with the trees would be forgotten, and
/// the trees drawn as they no longer are.)
pub fn version() -> u64 {
    let sources = [
        include_str!("bake.rs"),
        include_str!("species.rs"),
        include_str!("skeleton.rs"),
        include_str!("cards.rs"),
        include_str!("foliage.rs"),
        include_str!("growing.rs"),
        include_str!("standing.rs"),
        include_str!("../world/land.rs"),
        include_str!("../world/octree.rs"),
        include_str!("../gpu/mesh.rs"),
        include_str!("../world/rings.rs"),
        include_str!("../world/terrain.rs"),
    ];
    // (FNV-1a.)
    let bytes = sources.iter().flat_map(|source| source.bytes());
    bytes.fold(0xCBF2_9CE4_8422_2325, |sum, byte| (sum ^ byte as u64).wrapping_mul(0x0100_0000_01B3))
}

/// The trees that the world's store lacks, as they are made and kept
/// there, on threads of their own: as the game starts, before any land
/// is made.
pub struct Making {
    /// Of each tree, in the order of `id`: still to be made (0), being made (1), or in the store (2).
    trees: Arc<Vec<AtomicU8>>,
    threads: Vec<std::thread::JoinHandle<fjall::Result<()>>>,
    /// The tree the title screen names, and since when (`says`).
    named: Option<(usize, std::time::Instant)>,
}

impl Making {
    /// Begins to make the trees the store lacks. None: it has them all.
    pub fn start() -> Option<Making> {
        crate::store::baked_by(version());
        let trees: Arc<Vec<AtomicU8>> = Arc::new((0..count()).map(|id| AtomicU8::new(if crate::store::has_baked(id, HEAD) { 2 } else { 0 })).collect());
        let lacks = trees.iter().filter(|state| state.load(Ordering::Relaxed) == 0).count();
        if lacks == 0 {
            return None;
        }
        println!("{lacks} of the {} baked trees are to be made", count());
        let began = std::time::Instant::now();
        // (One thread is left for drawing how far they are.)
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get() - 1).max(1);
        let (next, at_work) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(threads)));
        let thread = |_| {
            let (trees, next, at_work) = (trees.clone(), next.clone(), at_work.clone());
            std::thread::Builder::new().name("bake".into()).spawn(move || {
                loop {
                    let id = next.fetch_add(1, Ordering::Relaxed);
                    let Some(state) = trees.get(id) else { break };
                    if state.compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                        let (species, seed, stage) = tree_of(id);
                        crate::store::keep_baked(id, bake(species, seed, stage))?;
                        state.store(2, Ordering::Relaxed);
                    }
                }
                // (The last of them to end sees to it that all is on the disk.)
                if at_work.fetch_sub(1, Ordering::Relaxed) == 1 {
                    crate::store::baked_whole()?;
                    println!("made in {:.1} s", began.elapsed().as_secs_f64());
                }
                Ok(())
            }).expect("a thread to make the trees")
        };
        let threads = (0..threads).map(thread).collect();
        Some(Making { trees, threads, named: None })
    }

    /// Whether all of them are in the store. There is no game without
    /// them: if they cannot be kept (the disk is full), that is said
    /// and the program ends. (Here, by the thread that draws: ended by
    /// several of those that make them at once, it fell over.)
    pub fn over(&mut self) -> bool {
        if self.threads.iter().any(|thread| !thread.is_finished()) {
            return false;
        }
        // (Once one write has failed, all after it are refused: `Poisoned`. The one that failed says why.)
        let failed = self.threads.drain(..).filter_map(|thread| thread.join().expect("the trees, made").err());
        if let Some(error) = failed.min_by_key(|error| matches!(error, fjall::Error::Poisoned)) {
            crate::refuse(format!("the trees cannot be kept in the world's store: {error}. They take 720 MB of the disk"));
        }
        true
    }

    /// How much is done, 0 to 1.
    pub fn done(&self) -> f32 {
        self.trees.iter().filter(|state| state.load(Ordering::Relaxed) == 2).count() as f32 / self.trees.len() as f32
    }

    /// Which tree is being made, for the title screen: of those at
    /// work on, the one begun last, and another no sooner than
    /// `NAMED_FOR` later. (220 are made in 11 to 12 s, too many to
    /// read. Each named until it was done, a fir or a tall oak stood
    /// there for 3 to 4 s and a fern for a 100th.) The line is as long
    /// whatever it names: it is drawn about its middle, and what comes
    /// before the tree would move with each.
    pub fn says(&mut self) -> String {
        const NAMED_FOR: std::time::Duration = std::time::Duration::from_millis(500);
        if self.named.is_none_or(|(_, since)| since.elapsed() >= NAMED_FOR) && let Some(id) = self.trees.iter().rposition(|state| state.load(Ordering::Relaxed) == 1) {
            self.named = Some((id, std::time::Instant::now()));
        }
        let tree = |(species, seed, stage): (Species, u32, usize)| format!("{} - VERSION {seed} - {}", crate::app::viewer::name_of(species), trees::STAGE_NAMES[stage]);
        let longest = (0..count()).map(|id| tree(tree_of(id)).len()).max().unwrap();
        format!("BUILDING THE WORLD: GENERATING {:longest$}", self.named.map_or(String::new(), |(id, _)| tree(tree_of(id))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree is baked the same each time: its foliage's surface, made and made simpler twice, is the same vertices and triangles in the same order.
    #[test]
    fn a_tree_is_baked_the_same_twice() {
        let tree = Arc::new(crate::trees::grow(Species::Oak, 1, 0.3));
        let (lo, hi) = tree.foliage.bounds().unwrap();
        let once = || {
            let mut simpler = Simpler::new(&surface(&tree, 4, lo - 32.0, hi + 32.0, false));
            simpler.to(8.0);
            simpler.left()
        };
        let first = once();
        assert!(first.1.len() > 300 && first == once());
    }

    /// A fern's picture is of fronds with room between them, and not one filled lump.
    #[test]
    fn a_ferns_picture_has_fronds() {
        for (seed, stage) in [(1, 3), (2, 3), (3, 2)] {
            let kept = bake(Species::Fern, seed, stage);
            let pictures = &kept.iter().find(|(part, _)| *part == HEAD).unwrap().1[size_of::<Head>()..];
            // (The first size, from the side: how much of each picture's width is something, row by row, between the first of it and the last.)
            let (wide, mut filled, mut across) = (FAR_VIEWS.0 * FAR_TEXELS, 0, 0);
            for view in 0..FAR_VIEWS.0 {
                for row in 0..FAR_TEXELS {
                    let there: Vec<usize> = (0..FAR_TEXELS).filter(|i| pictures[(row * wide + view * FAR_TEXELS + i) * 4] != 0).collect();
                    let (Some(first), Some(last)) = (there.first(), there.last()) else { continue };
                    (filled, across) = (filled + there.len(), across + last - first + 1);
                }
            }
            let share = filled as f32 / across.max(1) as f32;
            println!("fern {seed}, stage {stage}: {filled} texels, {share:.2} of their rows");
            assert!(filled > 300 && share < 0.9, "fern {seed}, stage {stage}: {filled} texels, {share:.2} of their rows");
        }
    }

    /// A leaf card is not full in a picture: an oak's spray covers 0.22 of it as the mesh pass draws it, and no species' half of it.
    #[test]
    fn a_card_in_a_picture_is_its_spray() {
        use crate::terrain as t;
        let covers = |material: u8| (0..40_000).filter(|i| on_spray(material, ((i % 200) as f32 + 0.5) / 200.0, ((i / 200) as f32 + 0.5) / 200.0, 0.02)).count() as f32 / 40_000.0;
        let oak = covers(t::LEAVES);
        assert!((oak - 0.22).abs() < 0.02, "an oak's spray covers {oak:.3} of its card");
        for material in [t::BIRCH_LEAVES, t::GINKGO_LEAVES, t::MAPLE_LEAVES, t::CHERRY_LEAVES, t::NEEDLES, t::FERN_LEAVES] {
            let share = covers(material);
            println!("material {material}: {share:.3}");
            assert!(share > 0.05 && share < 0.45, "material {material}: {share:.3} of its card");
        }
    }

    /// A level's meshes come back from what is kept of them as they were, and not from a part of it.
    #[test]
    fn meshes_come_back_as_they_were() {
        let tree = Arc::new(trees::grow(Species::Oak, 1, trees::STAGES[1]));
        let meshes = meshes_of(&tree, false).swap_remove(MASS_FROM - 1);
        assert!(!meshes.wood.0.is_empty() && !meshes.mass.0.is_empty());
        let bytes = meshes.to_bytes();
        assert_eq!(Meshes::from_bytes(&bytes).unwrap().to_bytes(), bytes);
        assert!(Meshes::from_bytes(&bytes[..bytes.len() - 4]).is_none() && Meshes::from_bytes(&bytes[..10]).is_none());
    }

    /// A grid's rows come back from what is kept of them as they were: of a trunk with wood well inside it, and of foliage.
    #[test]
    fn a_grids_rows_come_back_as_they_were() {
        let tree = Arc::new(trees::grow(Species::Oak, 1, trees::STAGES[1]));
        let s = rings::cell(GRIDS_FROM) as f32;
        let (cx, cz) = (0, 0);
        let column = crate::world::land::Column::alone(GRIDS_FROM, cx, cz, &tree, true, true);
        let chunks: Vec<_> = column.chunks().map(|cy| ([cx, cy, cz], column.voxels(cy))).filter(|(_, voxels)| voxels.tree().is_some()).collect();
        let (lo, hi) = (glam::IVec3::new(0, -8, 0), glam::IVec3::new(CHUNK, (tree.height / s) as i32, CHUNK));
        let rows = rows_of(lo, hi, &chunks);
        let wide = hi - lo + 1;
        assert!(rows.lattice.len() > 10_000 && rows.stretches.iter().any(|stretch| stretch.at == SOLID) && rows.stretches.iter().any(|stretch| stretch.at != SOLID));
        assert_eq!(Rows::from_kept(&rows.kept(), (wide.y * wide.z) as usize, rows.stretches.len(), rows.lattice.len()), rows);
    }

    /// A limb has no slit: it is one skin, all of it joined by its
    /// triangles, and that skin is open round the limb's start (in the
    /// wood it grows from) and round an end too thin to be closed, and
    /// nowhere else.
    #[test]
    fn a_limb_is_one_skin_open_at_its_ends_alone() {
        for species in Species::ALL {
            let tree = trees::grow(species, 1, 1.0);
            let whole = limbs(&tree, 0.0).1.len();
            let (verts, idx) = tubes(&tree, 1);
            // (Which skin each vertex is of: those joined by a triangle are of one.)
            let mut skin: Vec<usize> = (0..verts.len()).collect();
            fn of(skin: &mut [usize], mut v: usize) -> usize {
                while skin[v] != v {
                    skin[v] = skin[skin[v]];
                    v = skin[v];
                }
                v
            }
            let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
            for t in idx.chunks(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let (p, q) = (of(&mut skin, a as usize), of(&mut skin, b as usize));
                    skin[p] = q;
                    // (Two triangles that meet go along their edge opposite ways.)
                    *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
            assert_eq!((0..verts.len()).filter(|&v| skin[v] == v).count(), whole, "{species:?}: a limb is in more pieces than one");
            for (&(a, b), _) in edges.iter().filter(|(_, n)| **n != 0) {
                assert_eq!(verts[a as usize].pos, verts[b as usize].pos, "{species:?}: a limb is open along its length");
                // (An end's ring goes on to one other ring alone.)
                let on: std::collections::HashSet<_> = idx.chunks(3).filter(|t| t.contains(&a)).flatten().map(|&v| verts[v as usize].pos.map(f32::to_bits)).collect();
                assert_eq!(on.len(), 2, "{species:?}: a limb is open between its ends");
            }
        }
    }
}
