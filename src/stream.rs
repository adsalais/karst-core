//! What is loaded of the world, and keeping it so as the camera moves: of
//! every ring, the columns of chunks it reaches into (`rings::wanted`), as
//! meshes to draw and as octrees for the rays.
//!
//! A chunk is its octree (octree.rs): the land is written into it, and its
//! mesh is made from it and from the octrees beside it. A copy of the
//! octree is sent to the graphics card for the rays.
//!
//! All that is worked out of a chunk is kept in a cache (`Cache`), and
//! taken from there when it is wanted again: leaving a chunk behind only
//! takes it off the graphics card.
//!
//! The work is done a column of chunks at a time, on threads of its own,
//! nearest the camera first. As the camera moves, the columns a ring no
//! longer keeps are dropped and those it has come to want are asked for.
//!
//! Of a column, a ring loads the chunks it can show: those no further
//! from the camera than it reaches, over and under as well as across
//! (`rings::band`). As the camera moves, each column is given the chunks
//! that have come within reach and loses those that have left it. (A column was
//! loaded whole. Beside a tree it is as high as the tree, at every
//! ring: walking 40 m among 25 trees, the finest ring made 25 675
//! chunks, 4 708 of them with anything in them, in 63 s of the
//! threads' time, for 3 601 chunks and 10 s on bare land.)

use crate::edits::Edit;
use crate::gpu::{ChunkMesh, Draw, Renderer};
use crate::land;
use crate::mesh::{self, Mesh};
use crate::octree::{Tree, Voxels};
use crate::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

/// In the grid the rays read (`Streamer::grid`), in place of where a
/// chunk's octree is: a chunk with nothing in it, one that is solid all
/// through, and one that has not been loaded.
pub const EMPTY: u32 = u32::MAX;
pub const SOLID: u32 = u32::MAX - 1;
pub const MISSING: u32 = u32::MAX - 2;
/// How many numbers of octrees the graphics card has room for, all
/// chunks together, where the rings' windows are `width` chunks wide.
///
/// By the windows' width, squared: a ring has that many columns. It
/// was 96 M (of 2^20) whatever the width, from when a window was 28
/// chunks wide (1280 x 720), where the octrees of a view from the
/// ground are 58 M and those of the thickest forest found 70 M. At
/// 1920 x 1080 the windows are 36 wide, and the same two are 115 M
/// and 133 M: 1829 chunks of 12 088 were left out of the first, and
/// a chunk that is left out stops no ray, and casts no shadow. This
/// is 173 M there (726 MB), and 104 M at 28 wide.
pub fn nodes(width: i32) -> u32 {
    (width * width) as u32 * NODES_A_COLUMN
}

/// (That forest, the trees all round, is 108 000 numbers for each column of a ring.)
const NODES_A_COLUMN: u32 = 140_000;

/// A column of chunks: its ring, and which it is along x and z.
type Key = (usize, i32, i32);

/// A chunk as the land wrote it: its octree, whether it draws the
/// foliage in it (`land::Column::draws_foliage`), and its leaf cards
/// (`land::Column::cards`).
struct Made {
    /// How many changes by hand it was written with (`Cache::changed`).
    version: AtomicU64,
    voxels: Voxels,
    /// The same as a surface is made from it, if it has anything of a
    /// baked tree: the land holds those for the rays alone
    /// (`land::Column::written`).
    bare: Option<Voxels>,
    leaves: bool,
    cards: Vec<crate::trees::Card>,
}

/// What is made of a chunk for the graphics card: its mesh, and its
/// octree as the rays have it (`Tree::for_rays`), if it has one.
struct Finished {
    /// How many changes by hand the chunks it is made from were written with.
    version: AtomicU64,
    mesh: Mesh,
    rays: Option<Vec<u32>>,
}

/// A cube of the world at one level, a chunk: all that has been worked
/// out of it, each part made once by the first thread to want it. The
/// octree comes first: a neighbour's mesh joins it.
#[derive(Default)]
struct Cube {
    made: OnceLock<Made>,
    /// Its octree with no mass of foliage in it, for the meshes of finer rings (`mesh::bare`): none if it has none.
    bare: OnceLock<Option<Voxels>>,
    /// Its mesh and its octree for the rays, while they are not on the
    /// graphics card: made and not yet sent, or come too late to be
    /// wanted. What is sent is not kept here too (`Streamer::pump`).
    finished: Mutex<Option<Finished>>,
    /// The bytes of it the cache counts, and whether the cache has
    /// forgotten it: a thread may still hold a forgotten cube, and what
    /// it then adds to it is not the cache's. (The count went by what
    /// was added and taken alone: after a run of 300 m and back with
    /// room for 300 MB it stood 13.8 MB over what the cache held;
    /// now, at the end of the same run, it is what the cache holds.)
    counted: Mutex<(usize, bool)>,
}

impl Cube {
    /// Counts `bytes` more of it in the cache, if the cache still has it.
    fn count(&self, cache: &Cache, bytes: usize) {
        let mut counted = self.counted.lock().unwrap();
        if !counted.1 {
            counted.0 += bytes;
            cache.bytes.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Counts `bytes` fewer.
    fn discount(&self, cache: &Cache, bytes: usize) {
        let mut counted = self.counted.lock().unwrap();
        if !counted.1 {
            counted.0 -= bytes;
            cache.bytes.fetch_sub(bytes, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// A column of chunks: its first chunk and how many it has, those the
/// surface may pass through. Under them all is solid, over them empty.
/// And the land its chunks are written from, while it is kept: it is
/// 68 KB a column, and can be made again.
struct Column {
    /// How many changes by hand its land was made with.
    version: AtomicU64,
    first: i32,
    count: i32,
    land: Mutex<Option<Arc<land::Column>>>,
}

/// How many chunks a column may have and be written at once, its land not kept.
const AT_ONCE: i32 = 3;

/// A cube: its level, and which it is along x, y and z.
type Place = (usize, i32, i32, i32);

/// Every cube worked out and still kept, wherever the camera has been:
/// what the streamer asks for is taken from here if it is here, and made
/// and put here if not. Walking back the way one came, nothing is made
/// again. When it holds more than `room` bytes, the cubes furthest from
/// the camera, counted in cubes of their own level, are forgotten
/// (`Cache::trim`); they are made again if they are wanted again.
struct Cache {
    cubes: Mutex<HashMap<Place, Arc<Cube>>>,
    columns: Mutex<HashMap<Key, Arc<Column>>>,
    /// The columns being made, each held by the thread that makes it (`column`).
    making: Mutex<HashMap<Key, Arc<Mutex<()>>>>,
    /// The bytes its cubes take, and how many it may hold.
    bytes: std::sync::atomic::AtomicUsize,
    room: usize,
    /// The bytes it held when it was last trimmed.
    settled: std::sync::atomic::AtomicUsize,
    /// How many cubes were asked for, and how many of them had to be made.
    asked: std::sync::atomic::AtomicUsize,
    made: std::sync::atomic::AtomicUsize,
    /// Every change made by hand since the program started, in order
    /// (`Streamer::edited`). What the cache holds is
    /// not gone through when a change is made: each thing says how
    /// many changes it was made with, and is made again by the first
    /// to want it after a later change has reached it (`changed`).
    edits: RwLock<Vec<Edit>>,
    /// Its land is written with a finer ring's plants, for that ring's surface (`land::Column::new_as`).
    wooded: bool,
}

/// The box a chunk's octree is written from (cm): its own, and a cell
/// further out, as far as a distance is told. `before`: the box its
/// mesh is made from, which is that and the chunks before it along
/// each axis, whose mesh it joins.
fn reach((l, cx, cy, cz): Place, before: bool) -> (IVec3, IVec3) {
    let (c, size, cell) = (IVec3::new(cx, cy, cz), rings::chunk_size(l), if before { mesh::meshed(l) } else { rings::cell(l) });
    ((c - before as i32) * size - cell, (c + 1) * size + cell)
}

/// The same for a whole column.
fn reach_of_column((l, cx, cz): Key) -> (IVec3, IVec3) {
    let ((lo, hi), far) = (reach((l, cx, 0, cz), false), i32::MAX / 2);
    (lo.with_y(-far), hi.with_y(far))
}

impl Cache {
    fn new(room: usize, wooded: bool) -> Cache {
        Cache { cubes: Mutex::default(), columns: Mutex::default(), making: Mutex::default(), bytes: 0.into(), room, settled: 0.into(), asked: 0.into(), made: 0.into(), edits: RwLock::default(), wooded }
    }

    /// Whether a change by hand has reached the box from `lo` to `hi`,
    /// of level `l`, since the thing that was made with `version`
    /// changes. If none has, the thing is as good as made now, and
    /// says so from here on.
    fn changed(&self, version: &AtomicU64, l: usize, (lo, hi): (IVec3, IVec3)) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let edits = self.edits.read().unwrap();
        let reached = edits[version.load(Relaxed) as usize..].iter().filter(|edit| edit.shows(rings::cell(l))).any(|edit| edit.reaches(lo, hi));
        if !reached {
            version.fetch_max(edits.len() as u64, Relaxed);
        }
        reached
    }

    /// A column the cache has that no change by hand has reached since.
    fn kept(&self, key: Key) -> Option<Arc<Column>> {
        let column = self.columns.lock().unwrap().get(&key).cloned()?;
        (!self.changed(&column.version, key.0, reach_of_column(key))).then_some(column)
    }

    /// The column, made the first time it is asked for. By one thread:
    /// any other that wants it meanwhile waits for that one's.
    ///
    /// (Each made its own, and all but the first were thrown away. The
    /// meshes of many chunks are made from the cells of one column of a
    /// coarser ring, and their threads all want it as the load begins.
    /// From 200 m over a mountain at 1920 x 1080 and 2 pixels a cell,
    /// of the land written with trees for the last two rings with
    /// trees, 201 columns of the ring of 20.48 m cells were made, in
    /// 48.4 s of the threads' time, and 188 of the ring before in
    /// 11.3 s; made once each they are 56 in 9.6 s and 54 in 2.6 s.
    /// The load at 1.5 pixels a cell, four runs each, alternating:
    /// 11.92 to 12.13 s for 12.46 to 12.96 there, 23.78 to 25.17 s for
    /// 24.21 to 26.47 from the ground, 16.94 to 17.37 s for 17.79 to
    /// 18.68 from 120 m over a wood.)
    fn column(&self, key: Key) -> Arc<Column> {
        if let Some(column) = self.kept(key) {
            return column;
        }
        let mine = self.making.lock().unwrap().entry(key).or_default().clone();
        let column = {
            let _held = mine.lock().unwrap();
            self.kept(key).unwrap_or_else(|| self.make(key))
        };
        // (No longer being made. Unless another thread has begun it again since, for a change by hand.)
        let mut making = self.making.lock().unwrap();
        if making.get(&key).is_some_and(|theirs| Arc::ptr_eq(theirs, &mine)) {
            making.remove(&key);
        }
        column
    }

    /// Makes a column, its chunks counted.
    fn make(&self, (l, cx, cz): Key) -> Arc<Column> {
        // (Counted before the land reads the changes: it has those at least.)
        let version = self.edits.read().unwrap().len() as u64;
        // (One that a change by hand has reached, its land still kept: the same land with the changes as they are now.)
        let before = self.columns.lock().unwrap().get(&(l, cx, cz)).and_then(|column| column.land.lock().unwrap().clone());
        let land = Arc::new(before.and_then(|land| land.changed()).unwrap_or_else(|| land::Column::new_as(l, cx, cz, self.wooded)));
        let range = land.chunks();
        let (first, count) = (*range.start(), range.clone().count() as i32);
        // (Two threads may have made it: the first one's is kept, unless it was made with fewer changes.)
        let column = {
            let mut columns = self.columns.lock().unwrap();
            match columns.get(&(l, cx, cz)) {
                Some(column) if column.version.load(std::sync::atomic::Ordering::Relaxed) >= version => column.clone(),
                _ => {
                    let column = Arc::new(Column { version: version.into(), first, count, land: Mutex::new(Some(land.clone())) });
                    columns.insert((l, cx, cz), column.clone());
                    column
                }
            }
        };
        if count <= AT_ONCE {
            // (Most columns are land two chunks high: written at once, and the land let go.)
            for cy in range {
                self.made(&column, (l, cx, cy, cz));
            }
            *column.land.lock().unwrap() = None;
        }
        column
    }

    /// The land of a column, made again if it was let go.
    fn land(&self, column: &Column, (l, cx, cz): Key) -> Arc<land::Column> {
        column.land.lock().unwrap().get_or_insert_with(|| Arc::new(land::Column::new_as(l, cx, cz, self.wooded))).clone()
    }

    fn cube(&self, place: Place) -> Arc<Cube> {
        self.cubes.lock().unwrap().entry(place).or_default().clone()
    }

    /// A chunk of `column`, written now if it was not: none if the column has no such chunk.
    fn made(&self, column: &Column, (l, cx, cy, cz): Place) -> Option<Arc<Cube>> {
        if !(column.first..column.first + column.count).contains(&cy) {
            return None;
        }
        let mut cube = self.cube((l, cx, cy, cz));
        // (One written before a change by hand that reaches it: forgotten, and written again.)
        if cube.made.get().is_some_and(|made| self.changed(&made.version, l, reach((l, cx, cy, cz), false))) {
            let mut cubes = self.cubes.lock().unwrap();
            if cubes.get(&(l, cx, cy, cz)).is_some_and(|kept| Arc::ptr_eq(kept, &cube)) {
                cubes.remove(&(l, cx, cy, cz));
                self.forget(&cube);
            }
            cube = cubes.entry((l, cx, cy, cz)).or_default().clone();
        }
        cube.made.get_or_init(|| {
            let land = self.land(column, (l, cx, cz));
            let (voxels, bare) = land.written(cy);
            let made = Made { version: column.version.load(std::sync::atomic::Ordering::Relaxed).into(), voxels, bare, leaves: land.draws_foliage(), cards: land.cards(cy) };
            cube.count(self, made.bytes());
            made
        });
        Some(cube)
    }

    /// Writes a chunk of `column` without its masses of foliage too, if it was not (`Cube::bare`).
    fn bare(&self, column: &Column, cube: &Cube, (l, cx, cy, cz): Place) {
        cube.bare.get_or_init(|| {
            let land = self.land(column, (l, cx, cz));
            let voxels = land.leafy(cy).then(|| land.without_leaves(cy));
            cube.count(self, voxels.as_ref().and_then(Voxels::tree).map_or(0, |tree| tree.0.len() * 4));
            voxels
        });
    }

    /// No longer counts a cube that has been taken out of the cache.
    fn forget(&self, cube: &Cube) {
        let mut counted = cube.counted.lock().unwrap();
        self.bytes.fetch_sub(counted.0, std::sync::atomic::Ordering::Relaxed);
        *counted = (0, true);
    }

    /// Forgets the cubes furthest from `eye`, if there are more than
    /// there is room for, down to nine tenths of the room. But none
    /// that its level may be showing or meshing from (rings that hand
    /// over at `hand_over` cells): with room for less than the view
    /// takes, what was in view was forgotten and made again, over and
    /// over (among 25 trees with room for 1200 MB, a coarser chunk was
    /// seen in 40 frames of a 40 m walk for 9). The cache then holds
    /// more than its room.
    fn trim(&self, eye: DVec3, hand_over: f32) {
        use std::sync::atomic::Ordering::Relaxed;
        // (Not gone through again until it has grown by a twentieth of its room since it last was.)
        if self.bytes.load(Relaxed) <= self.room.max(self.settled.load(Relaxed) + self.room / 20) {
            return;
        }
        let near = (hand_over / rings::CHUNK as f32 + 3.0) as f64;
        let mut cubes = self.cubes.lock().unwrap();
        let far = |&(l, cx, cy, cz): &Place| {
            let size = rings::chunk_size(l) as f64;
            ((glam::DVec3::new(cx as f64, cy as f64, cz as f64) + 0.5) * size - eye).length() / size
        };
        let mut all: Vec<(f64, Place)> = cubes.keys().map(|place| (far(place), *place)).collect();
        all.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        for (far, place) in all {
            if self.bytes.load(Relaxed) <= self.room / 10 * 9 || far < near {
                break;
            }
            self.forget(&cubes.remove(&place).unwrap());
        }
        self.settled.store(self.bytes.load(Relaxed), Relaxed);
    }
}

impl Made {
    fn bytes(&self) -> usize {
        [Some(&self.voxels), self.bare.as_ref()].into_iter().flatten().filter_map(Voxels::tree).map(|tree| tree.0.len() * 4).sum::<usize>() + std::mem::size_of_val(&self.cards[..])
    }
}

impl Finished {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(&self.mesh.verts[..]) + (self.mesh.idx.len() + self.mesh.cells.len()) * 4 + self.rays.as_ref().map_or(0, |rays| rays.len() * 4)
    }
}

/// What a thread hands back of a column: its first chunk and how many
/// it has, and each chunk it was asked for, with its mesh and its octree
/// for the rays: made now, or taken from the cube if they were there.
struct Loaded {
    /// How many changes by hand the column was made with.
    version: AtomicU64,
    key: Key,
    first: i32,
    count: i32,
    chunks: Vec<(i32, Arc<Cube>, Finished)>,
}

/// The chunks `wanted` of the column, those of them that it has.
fn load(cache: &Cache, wooded: &Cache, (l, cx, cz): Key, wanted: &[i32]) -> Loaded {
    use std::sync::atomic::Ordering::Relaxed;
    let column = cache.column((l, cx, cz));
    // (The columns before it along x, along z and along both: a chunk's mesh joins theirs. Not asked for unless a mesh is to be made.)
    let before: [OnceLock<Arc<Column>>; 3] = Default::default();
    let chunks = wanted
        .iter()
        .filter(|cy| (column.first..column.first + column.count).contains(cy))
        .map(|&cy| {
            let cube = cache.made(&column, (l, cx, cy, cz)).unwrap();
            cache.asked.fetch_add(1, Relaxed);
            let kept = cube.finished.lock().unwrap().take();
            // (Not one made before a change by hand that reaches it.)
            let finished = kept.inspect(|finished| cube.discount(cache, finished.bytes())).filter(|finished| !cache.changed(&finished.version, l, reach((l, cx, cy, cz), true))).unwrap_or_else(|| {
                cache.made.fetch_add(1, Relaxed);
                let made = cube.made.get().unwrap();
                // (The eight chunks a mesh is made from: this one and those before it along x, y and z.)
                let near: [Option<Arc<Cube>>; 8] = std::array::from_fn(|n| {
                    let (dx, dy, dz) = ((n & 1) as i32, (n >> 1 & 1) as i32, (n >> 2) as i32);
                    let beside = (l, cx - dx, cz - dz);
                    let other = if dx + dz == 0 { &column } else { before[(dx + 2 * dz - 1) as usize].get_or_init(|| cache.column(beside)) };
                    cache.made(other, (l, cx - dx, cy - dy, cz - dz))
                });
                // Where the surface is made from the cells of a coarser ring (`mesh::coarser`): the chunks of that
                // ring this one's cells are in, and of each, which are the mesh's and where in it.
                let mut wider = Vec::new();
                let by = mesh::coarser(l);
                if by > 0 {
                    let (whole, part) = (rings::CHUNK, rings::CHUNK >> by);
                    // (In cells of that ring from the world's corner: the one before the mesh's first, and its last.)
                    let (lo, hi) = ([cx, cy, cz].map(|c| c * part - 1), [cx, cy, cz].map(|c| c * part + part - 1));
                    for (px, pz) in (lo[0].div_euclid(whole)..=hi[0].div_euclid(whole)).flat_map(|px| (lo[2].div_euclid(whole)..=hi[2].div_euclid(whole)).map(move |pz| (px, pz))) {
                        let from = if mesh::wooded(l) { wooded } else { cache };
                        let beside = from.column((l + by, px, pz));
                        for py in lo[1].div_euclid(whole)..=hi[1].div_euclid(whole) {
                            let Some(cube) = from.made(&beside, (l + by, px, py, pz)) else { continue };
                            if mesh::bare(l) {
                                from.bare(&beside, &cube, (l + by, px, py, pz));
                            }
                            let corner = [px, py, pz].map(|p| p * whole);
                            let first: [usize; 3] = std::array::from_fn(|axis| (lo[axis].max(corner[axis]) - corner[axis]) as usize);
                            let last: [usize; 3] = std::array::from_fn(|axis| (hi[axis].min(corner[axis] + whole - 1) - corner[axis]) as usize);
                            wider.push((cube, first, last, std::array::from_fn(|axis| corner[axis] - lo[axis])));
                        }
                    }
                }
                // (What a surface is made from of a cube, with its masses of foliage or without: `Cube::bare`, `Made::bare`.)
                fn voxels_of(cube: &Cube, leaves: bool) -> &Voxels {
                    let made = cube.made.get().unwrap();
                    cube.bare.get().and_then(Option::as_ref).filter(|_| !leaves).or(made.bare.as_ref()).unwrap_or(&made.voxels)
                }
                let taken: Vec<mesh::Taken> = wider.iter().filter_map(|(cube, first, last, moved)| voxels_of(cube, !mesh::bare(l)).tree().map(|tree| (tree, *first, *last, *moved))).collect();
                let own = std::array::from_fn(|n| near[n].as_ref().and_then(|cube| voxels_of(cube, true).tree()));
                let surface = mesh::mesh(own, mesh::from_wider(l).then_some(&taken[..]), made.leaves, l);
                let mesh = mesh::with_cards(&made.cards, rings::cell(l) as f32, surface);
                let version = near.iter().flatten().chain(wider.iter().map(|(cube, ..)| cube)).map(|cube| cube.made.get().unwrap().version.load(Relaxed)).min().unwrap();
                Finished { version: version.into(), mesh, rays: made.voxels.tree().map(Tree::for_rays) }
            });
            (cy, cube, finished)
        })
        .collect();
    Loaded { version: column.version.load(Relaxed).into(), key: (l, cx, cz), first: column.first, count: column.count, chunks }
}

/// A loaded chunk: its mesh if it has one, and its voxels as the grid has
/// them, with how many nodes its octree takes.
struct Chunk {
    mesh: Option<ChunkMesh>,
    voxels: u32,
    nodes: u32,
}

/// What is loaded of a column: its first chunk and how many it has, and those of them that are loaded.
struct Stored {
    first: i32,
    count: i32,
    chunks: HashMap<i32, Chunk>,
}

impl Stored {
    /// The chunks of the column from `band.0` to `band.1` that it has not.
    fn lacks(&self, band: (i32, i32)) -> Vec<i32> {
        (band.0.max(self.first)..=band.1.min(self.first + self.count - 1)).filter(|cy| !self.chunks.contains_key(cy)).collect()
    }
}

/// The columns waiting to be made, and where the camera is.
struct Queue {
    /// Each with the chunks wanted of it.
    jobs: Vec<(Key, Vec<i32>)>,
    eye: DVec3,
    quit: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    cache: Cache,
    /// Land with the plants of the ring that makes its surface from it, where its own ring does not draw them all (`mesh::wooded`).
    wooded: Cache,
}

/// A thread's work: of the waiting columns, one of the coarsest ring
/// there is one of, the nearest the camera of those, again and again.
///
/// The coarsest first, for a camera that goes faster than the land can
/// be made: a coarse column covers four times the ground of one of the
/// ring before for the same work, and is still in sight when it comes.
/// Before, it was the nearest of all, which is of the finest rings, and
/// in a flight those are left behind before they are made: at 300 m/s
/// (1920 x 1080, 12 s, twice each), 2083 and 2246 chunks were sent to
/// the graphics card of 16 973 and 15 325 made, the land round the
/// camera was drawn 7.6 rings too coarse at the worst of a frame, 9 at
/// the most, and the longest frame was 85 to 89 ms. Now 9414 and 9558
/// of 9435 and 9581, 5.4 rings and 6, and 54 ms. At 30 m/s, 102 to 112
/// chunks a frame standing in for finer ones for 354 to 364, the
/// coarsest 1.3 rings too coarse for 3.4.
///
/// Where the land keeps up it changes nothing that was measured: on
/// foot at 12 m/s 261 to 272 chunks a frame standing in for 251 to
/// 285, at 3 m/s none either way, a hole dug shown in 183 ms for 186,
/// a load of 15.7 and 15.8 s for 14.7 and 16.3.
///
/// (A waiting column that the camera has left is taken out of the list
/// before any of this, as the camera moves: `Streamer::set_camera`.)
fn work(shared: Arc<Shared>, done: Sender<Loaded>) {
    loop {
        let (key, wanted) = {
            let mut queue = shared.queue.lock().unwrap();
            while queue.jobs.is_empty() && !queue.quit {
                queue = shared.wake.wait(queue).unwrap();
            }
            if queue.quit {
                return;
            }
            let far = |&((l, cx, cz), _): &(Key, Vec<i32>)| {
                let size = rings::chunk_size(l) as f64;
                ((cx as f64 + 0.5) * size - queue.eye.x).abs().max(((cz as f64 + 0.5) * size - queue.eye.z).abs())
            };
            let before = |a: &(Key, Vec<i32>), b: &(Key, Vec<i32>)| b.0.0.cmp(&a.0.0).then_with(|| far(a).total_cmp(&far(b)));
            let first = (0..queue.jobs.len()).min_by(|&a, &b| before(&queue.jobs[a], &queue.jobs[b])).unwrap();
            queue.jobs.swap_remove(first)
        };
        if done.send(load(&shared.cache, &shared.wooded, key, &wanted)).is_err() {
            return;
        }
    }
}

/// The free room in something on the graphics card (its list of octree
/// nodes; a slab of meshes, `gpu::Renderer::upload`): runs of (start,
/// length), in order.
pub struct Space {
    pub free: Vec<(u32, u32)>,
}

impl Space {
    /// Room for `len`, if there is a run that long.
    pub fn take(&mut self, len: u32) -> Option<u32> {
        let i = self.free.iter().position(|run| run.1 >= len)?;
        let start = self.free[i].0;
        self.free[i] = (start + len, self.free[i].1 - len);
        if self.free[i].1 == 0 {
            self.free.remove(i);
        }
        Some(start)
    }

    /// Gives back what `take` gave, joining it to the free runs it touches.
    pub fn give(&mut self, start: u32, len: u32) {
        let i = self.free.partition_point(|run| run.0 < start);
        self.free.insert(i, (start, len));
        if i + 1 < self.free.len() && start + len == self.free[i + 1].0 {
            self.free[i].1 += self.free.remove(i + 1).1;
        }
        if i > 0 && self.free[i - 1].0 + self.free[i - 1].1 == start {
            self.free[i - 1].1 += self.free.remove(i).1;
        }
    }
}

/// Lets go of the parked chunks furthest from `eye`, counted in chunks of their own level, until they take no more than `room` bytes.
fn release(parked: &mut HashMap<Place, Chunk>, bytes: &mut u64, space: &mut Space, r: &mut Renderer, eye: DVec3, room: u64) {
    let far = |&(l, cx, cy, cz): &Place| {
        let size = rings::chunk_size(l) as f64;
        ((DVec3::new(cx as f64, cy as f64, cz as f64) + 0.5) * size - eye).length() / size
    };
    let mut all: Vec<(f64, Place)> = parked.keys().map(|place| (far(place), *place)).collect();
    all.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    for (_, place) in all {
        if *bytes <= room {
            break;
        }
        let chunk = parked.remove(&place).unwrap();
        *bytes -= chunk.bytes();
        let_go(chunk, space, r);
    }
}

/// Takes a chunk off the graphics card.
fn let_go(chunk: Chunk, space: &mut Space, r: &mut Renderer) {
    if chunk.nodes > 0 {
        space.give(chunk.voxels, chunk.nodes);
    }
    if let Some(mesh) = chunk.mesh {
        r.free(mesh);
    }
}

pub struct Streamer {
    shared: Arc<Shared>,
    done: Receiver<Loaded>,
    /// How wide a ring's window is (chunks), and each ring's window: its
    /// first chunk. The grid the rays read is laid out by them.
    pub width: i32,
    /// How many rings are loaded: all of them (the viewer: the first few).
    pub rings: usize,
    pub windows: [IVec3; RINGS],
    /// Where the camera was when each ring's columns were last gone through, and the hand-over then.
    last: [(DVec3, f32); RINGS],
    eye: DVec3,
    hand_over: f32,
    columns: HashMap<Key, Stored>,
    /// The columns asked for and not yet received.
    asked: HashSet<Key>,
    space: Space,
    /// The rings whose grid no longer says what is loaded, and the grids as they were last made.
    stale: [bool; RINGS],
    /// The chunks whose surface the graphics card has still to make (mesher.rs).
    meshing: Vec<Place>,
    grids: [Vec<u32>; RINGS],
    /// What is at each place of each ring's window (`NOTHING`, `NO_CHUNK`, `CHUNK`, `MESH`), from `grids`.
    there: [Vec<u8>; RINGS],
    /// What `mark` says of the chunk at each place (`SHOWN`, `UNDER`, `LAGGING`).
    marks: [Vec<u8>; RINGS],
    /// Octrees that found no room on the graphics card: their chunks cast no shadow.
    pub left_out: usize,
    /// The chunks no ring shows any more that are still on the graphics
    /// card, mesh and octree: one that is wanted again is taken from
    /// here, and nothing is sent. They may take `parked_room` bytes; over
    /// that, and when the octrees' room runs out, the furthest from the
    /// camera are let go. (What is in the cache in main memory can be
    /// sent again; this saves the sending.)
    parked: HashMap<Place, Chunk>,
    parked_bytes: u64,
    parked_room: u64,
    /// The chunks a change by hand has reached, asked for again
    /// (`edited`): each is kept here when it has come, and what is
    /// shown stays as it was until all of them have, their surfaces
    /// made. Then they are all shown at once. (Each took the place of
    /// the one before it as it came: for some frames a hole of 4 m was
    /// part dug and part not, with the sky showing through where the
    /// ground on top was gone and the bowl under it not yet come.)
    remade: HashMap<Place, Option<Chunk>>,
    /// Which chunks a column has now, for those that have come since and until all of `remade` is shown.
    ranges: HashMap<Key, (i32, i32)>,
    /// Chunks to be taken off the graphics card at the next `pump`.
    gone: Vec<Chunk>,
    /// How many chunks were sent to the graphics card, and how many were found still on it.
    pub sent: usize,
    pub found: usize,
}

impl Chunk {
    /// The bytes it takes on the graphics card.
    fn bytes(&self) -> u64 {
        self.mesh.as_ref().map_or(0, |m| m.bytes()) + self.nodes as u64 * 4
    }
}

/// What is at a place of a ring's window: no chunk yet; none to come (over or under its column); a chunk; a chunk with a mesh.
const NOTHING: u8 = 0;
const NO_CHUNK: u8 = 1;
const CHUNK: u8 = 2;
const MESH: u8 = 3;
/// What `Streamer::mark` says of a chunk: drawn; drawn behind its eight; drawn where the level before should be.
const SHOWN: u8 = 1;
const UNDER: u8 = 2;
const LAGGING: u8 = 4;

/// Where cube `c` of ring `l` is in its ring's grid: nowhere if it is not in its window.
fn place(windows: &[IVec3; RINGS], width: i32, l: usize, c: IVec3) -> Option<usize> {
    let at = c - windows[l];
    (at.cmpge(IVec3::ZERO).all() && at.cmplt(IVec3::splat(width)).all()).then(|| (at.x + width * (at.z + width * at.y)) as usize)
}

impl Streamer {
    /// How many numbers of octrees are on the graphics card.
    pub fn octree_numbers(&self) -> u32 {
        nodes(self.width) - self.space.free.iter().map(|run| run.1).sum::<u32>()
    }

    /// With windows `width` chunks wide (`rings::width_for`), and only
    /// the first `rings` rings loaded.
    /// The cache may hold `room` bytes, and the chunks kept on the graphics card when no ring shows them `parked_room`.
    pub fn new(width: i32, rings: usize, room: usize, parked_room: u64) -> Streamer {
        let shared = Arc::new(Shared { queue: Mutex::new(Queue { jobs: Vec::new(), eye: DVec3::ZERO, quit: false }), wake: Condvar::new(), cache: Cache::new(room, false), wooded: Cache::new(room / 8, true) });
        let (send, done) = channel();
        // (One thread is left for drawing.)
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get() - 1).max(1) {
            let (shared, send) = (shared.clone(), send.clone());
            // (Named, so that a profiler tells them from the thread that draws.)
            std::thread::Builder::new().name("land".into()).spawn(move || work(shared, send)).expect("a thread to make the land");
        }
        // (No window yet: the first `set_camera` asks for everything.)
        Streamer { shared, done, width, rings, windows: [IVec3::MAX; RINGS], last: [(DVec3::INFINITY, 0.0); RINGS], eye: DVec3::ZERO, hand_over: 0.0, columns: HashMap::new(), asked: HashSet::new(), space: Space { free: vec![(0, nodes(width))] }, stale: [true; RINGS], meshing: Vec::new(), grids: Default::default(), there: Default::default(), marks: Default::default(), left_out: 0, parked: HashMap::new(), parked_bytes: 0, parked_room, remade: HashMap::new(), ranges: HashMap::new(), gone: Vec::new(), sent: 0, found: 0 }
    }

    /// Brings what is loaded to where the camera is, for rings that hand
    /// over at `hand_over` of their cells: drops the columns no longer
    /// kept and asks for those now wanted.
    pub fn set_camera(&mut self, eye: DVec3, hand_over: f32) {
        let Streamer { shared, width, windows, last, columns, asked, stale, rings: loaded, parked, parked_bytes, found, remade, gone, .. } = self;
        // (A chunk no longer shown is kept on the graphics card, but not one a change by hand has reached.)
        let mut park = |place: Place, chunk: Chunk, parked: &mut HashMap<Place, Chunk>, parked_bytes: &mut u64| {
            if let Some(come) = remade.remove(&place) {
                gone.extend(come);
                gone.push(chunk);
            } else {
                *parked_bytes += chunk.bytes();
                parked.insert(place, chunk);
            }
        };
        let hand_over = hand_over.min(rings::most_in(*width));
        (self.eye, self.hand_over) = (eye, hand_over);
        let mut queue = shared.queue.lock().unwrap();
        queue.eye = eye;
        for l in 0..RINGS {
            let window = rings::window(l, eye, *width);
            if window != windows[l] {
                windows[l] = window;
                stale[l] = true;
            }
            // (Gone through again only when the camera has moved an eighth of a chunk: a column is asked for a whole chunk before the ring reaches it.)
            let moved = (eye - last[l].0).length() >= rings::chunk_size(l) as f64 / 8.0;
            if !moved && last[l].1 == hand_over {
                continue;
            }
            last[l] = (eye, hand_over);
            let stays = |&(ring, cx, cz): &Key| ring != l || rings::kept(l, cx, cz, eye, hand_over);
            // (What a ring no longer shows stays on the graphics card: `parked`.)
            columns.retain(|key, stored| {
                if !stays(key) {
                    for (cy, chunk) in stored.chunks.drain() {
                        park((l, key.1, cy, key.2), chunk, parked, parked_bytes);
                    }
                    stale[l] = true;
                }
                stays(key)
            });
            queue.jobs.retain(|(key, _)| stays(key) || !asked.remove(key));
            // Of each column, the chunks the ring can show from here: it
            // loses those that are no longer kept and is asked for those
            // now wanted that it has not.
            for (key, stored) in columns.iter_mut().filter(|(key, _)| key.0 == l) {
                let kept = rings::band(l, key.1, key.2, eye, hand_over, 2.0);
                for cy in stored.chunks.keys().copied().filter(|cy| !(kept.0..=kept.1).contains(cy)).collect::<Vec<_>>() {
                    let chunk = stored.chunks.remove(&cy).unwrap();
                    park((l, key.1, cy, key.2), chunk, parked, parked_bytes);
                    stale[l] = true;
                }
                let wanted = rings::band(l, key.1, key.2, eye, hand_over, 1.0);
                for cy in stored.lacks(wanted) {
                    if let Some(chunk) = parked.remove(&(l, key.1, cy, key.2)) {
                        *parked_bytes -= chunk.bytes();
                        stored.chunks.insert(cy, chunk);
                        (*found, stale[l]) = (*found + 1, true);
                    }
                }
                let lacks = stored.lacks(wanted);
                if !lacks.is_empty() && asked.insert(*key) {
                    queue.jobs.push((*key, lacks));
                }
            }
            // (The land of a column no longer kept is let go. That of the columns just before those kept stays: their meshes join them.)
            for (&(_, cx, cz), column) in shared.cache.columns.lock().unwrap().iter().filter(|(key, _)| key.0 == l) {
                if !(0..4).any(|n| rings::kept(l, cx + (n & 1), cz + (n >> 1), eye, hand_over)) {
                    *column.land.lock().unwrap() = None;
                }
            }
            for z in window.z..window.z + *width {
                for x in window.x..window.x + *width {
                    if l < *loaded && rings::wanted(l, x, z, eye, hand_over) && !columns.contains_key(&(l, x, z)) && !asked.contains(&(l, x, z)) {
                        let wanted = rings::band(l, x, z, eye, hand_over, 1.0);
                        // (A column that was here before: what is still on the graphics card of it is taken back, and it is asked for only if that is not all.)
                        if let Some((first, count)) = shared.cache.kept((l, x, z)).map(|c| (c.first, c.count)) {
                            let mut stored = Stored { first, count, chunks: HashMap::new() };
                            for cy in stored.lacks(wanted) {
                                if let Some(chunk) = parked.remove(&(l, x, cy, z)) {
                                    *parked_bytes -= chunk.bytes();
                                    stored.chunks.insert(cy, chunk);
                                    *found += 1;
                                }
                            }
                            // (Only what is not there is asked for: what is on the graphics card is nowhere else.)
                            let lacks = stored.lacks(wanted);
                            if !stored.chunks.is_empty() || lacks.is_empty() {
                                columns.insert((l, x, z), stored);
                                stale[l] = true;
                                if !lacks.is_empty() && asked.insert((l, x, z)) {
                                    queue.jobs.push(((l, x, z), lacks));
                                }
                                continue;
                            }
                        }
                        asked.insert((l, x, z));
                        queue.jobs.push(((l, x, z), (wanted.0..=wanted.1).collect()));
                    }
                }
            }
        }
        drop(queue);
        shared.wake.notify_all();
        shared.cache.trim(eye, hand_over);
        shared.wooded.trim(eye, hand_over);
    }

    /// Takes in the columns the threads have made, for at most `budget`,
    /// and sends the graphics card what has changed.
    pub fn pump(&mut self, r: &mut Renderer, budget: Duration) {
        let until = Instant::now() + budget;
        while Instant::now() < until
            && let Ok(Loaded { version, key, first, count, chunks }) = self.done.try_recv()
        {
            self.asked.remove(&key);
            // (What is not sent after all goes back to its cube, for when it is wanted.)
            let cache = &self.shared.cache;
            let back = |cube: &Cube, finished: Finished| {
                cube.count(cache, finished.bytes());
                *cube.finished.lock().unwrap() = Some(finished);
            };
            // (The camera may have gone on since it was asked for.)
            if !rings::kept(key.0, key.1, key.2, self.eye, self.hand_over) {
                chunks.into_iter().for_each(|(_, cube, finished)| back(&cube, finished));
                continue;
            }
            let kept = rings::band(key.0, key.1, key.2, self.eye, self.hand_over, 2.0);
            let stored = self.columns.entry(key).or_insert(Stored { first, count, chunks: HashMap::new() });
            // (A block built over a column, or a hole dug under it: it has more chunks than it had. Said when the chunks made again are shown.)
            if self.remade.is_empty() {
                (stored.first, stored.count) = (first, count);
            } else if !cache.changed(&version, key.0, reach_of_column(key)) {
                self.ranges.insert(key, (first, count));
                // (The chunks it has now and had not, those the change does not reach too, are waited for with the others. A tree that
                // becomes the land's own makes the columns under its crown as tall as it is, with chunks of nothing but air in them. Nobody
                // asked for those: each was a place with no chunk yet, and the coarser chunk it is in was drawn instead of the fine
                // ones, over the hole and as thick roots, until the camera moved.)
                let band = rings::band(key.0, key.1, key.2, self.eye, self.hand_over, 1.0);
                for cy in (first.max(band.0)..=(first + count - 1).min(band.1)).filter(|cy| !(stored.first..stored.first + stored.count).contains(cy)) {
                    self.remade.entry((key.0, key.1, cy, key.2)).or_insert(None);
                }
            }
            let mut again = Vec::new();
            for (cy, cube, mut finished) in chunks {
                let made = cube.made.get().unwrap();
                let place = (key.0, key.1, cy, key.2);
                // (One made before a change by hand that reaches it: asked for again.)
                if cache.changed(&finished.version, key.0, reach(place, true)) {
                    again.push(cy);
                    continue;
                }
                // (One that came twice. `awaited`: it is one of those made again after a change by hand, and has not come yet.)
                let awaited = self.remade.get(&place).map(Option::is_none);
                if awaited == Some(false) || (awaited.is_none() && stored.chunks.contains_key(&cy)) {
                    continue;
                }
                // (A chunk the camera has left behind since.)
                if !(kept.0..=kept.1).contains(&cy) {
                    back(&cube, finished);
                    continue;
                }
                // (Still on the graphics card from before.)
                if let Some(chunk) = self.parked.remove(&(key.0, key.1, cy, key.2)).filter(|_| awaited.is_none()) {
                    self.parked_bytes -= chunk.bytes();
                    stored.chunks.insert(cy, chunk);
                    self.found += 1;
                    continue;
                }
                self.sent += 1;
                // (Room for its octree, made if need be by letting go of the parked chunks furthest away.)
                let mut room = finished.rays.as_ref().map(|tree| self.space.take(tree.len() as u32));
                if room == Some(None) {
                    release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, 0);
                    room = finished.rays.as_ref().map(|tree| self.space.take(tree.len() as u32));
                }
                let (voxels, nodes) = match &finished.rays {
                    None => (if matches!(made.voxels, Voxels::Solid) { SOLID } else { EMPTY }, 0),
                    Some(tree) => match room.flatten() {
                        Some(at) => {
                            r.write_nodes(at, tree);
                            (at, tree.len() as u32)
                        }
                        None => {
                            self.left_out += 1;
                            (EMPTY, 0)
                        }
                    },
                };
                let mesh = r.upload(&mut finished.mesh);
                if mesh.as_ref().is_some_and(ChunkMesh::waiting) {
                    self.meshing.push((key.0, key.1, cy, key.2));
                }
                let chunk = Chunk { mesh, voxels, nodes };
                if awaited.is_some() {
                    // (Shown with the others made again, once all have come: below.)
                    self.remade.insert(place, Some(chunk));
                } else {
                    stored.chunks.insert(cy, chunk);
                }
            }
            // (The camera moved while it was being made: the rest is asked for.)
            let mut lacks = stored.lacks(rings::band(key.0, key.1, key.2, self.eye, self.hand_over, 1.0));
            lacks.extend(again);
            if !lacks.is_empty() && self.asked.insert(key) {
                self.shared.queue.lock().unwrap().jobs.push((key, lacks));
                self.shared.wake.notify_one();
            }
            self.stale[key.0] = true;
        }
        // The chunks whose surface the graphics card has made since: they are there now.
        let Streamer { meshing, columns, parked, parked_bytes, stale, remade, ranges, gone, space, asked, shared, eye, hand_over, .. } = self;
        if !remade.is_empty() {
            // Of the chunks made again, one that was not shown and will
            // not come is no longer waited for: its column is gone, or
            // has no such chunk, or the camera has left it behind.
            remade.retain(|&(l, cx, cy, cz), come| {
                let key = (l, cx, cz);
                let Some(stored) = columns.get(&key) else {
                    gone.extend(come.take());
                    return false;
                };
                let band = rings::band(l, cx, cz, *eye, *hand_over, 2.0);
                let has = ranges.get(&key).is_none_or(|&(first, count)| (first..first + count).contains(&cy));
                let stays = stored.chunks.contains_key(&cy) || (has && (band.0..=band.1).contains(&cy));
                if !stays {
                    gone.extend(come.take());
                }
                stays
            });
            // (And one that is waited for is asked for, if its column is not being made: it came made before a later change, or not at all.)
            let mut wanted: HashMap<Key, Vec<i32>> = HashMap::new();
            for (&(l, cx, cy, cz), _) in remade.iter().filter(|(_, come)| come.is_none()) {
                wanted.entry((l, cx, cz)).or_default().push(cy);
            }
            wanted.retain(|key, _| asked.insert(*key));
            if !wanted.is_empty() {
                shared.queue.lock().unwrap().jobs.extend(wanted);
                shared.wake.notify_all();
            }
        }
        meshing.retain(|&(l, cx, cy, cz)| {
            if let Some(Some(chunk)) = remade.get_mut(&(l, cx, cy, cz)) {
                // (One made again after a change by hand, not shown yet.)
                let Some(mesh) = chunk.mesh.as_mut().filter(|mesh| mesh.waiting()) else { return false };
                r.surface(mesh);
                mesh.waiting()
            } else if let Some(chunk) = columns.get_mut(&(l, cx, cz)).and_then(|column| column.chunks.get_mut(&cy)) {
                let Some(mesh) = chunk.mesh.as_mut().filter(|mesh| mesh.waiting()) else { return false };
                if r.surface(mesh) {
                    stale[l] = true;
                }
                mesh.waiting()
            } else if let Some(chunk) = parked.get_mut(&(l, cx, cy, cz)) {
                let before = chunk.bytes();
                let Some(mesh) = chunk.mesh.as_mut().filter(|mesh| mesh.waiting()) else { return false };
                r.surface(mesh);
                let waiting = mesh.waiting();
                *parked_bytes += chunk.bytes() - before;
                waiting
            } else {
                false
            }
        });
        // The chunks made again are all there, surfaces and all: each takes its place, in this one frame.
        if !remade.is_empty() && remade.values().all(|come| come.as_ref().is_some_and(|chunk| !chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting))) {
            for ((l, cx, cy, cz), chunk) in remade.drain() {
                match columns.get_mut(&(l, cx, cz)) {
                    Some(stored) => {
                        gone.extend(stored.chunks.insert(cy, chunk.unwrap()));
                        stale[l] = true;
                    }
                    None => gone.extend(chunk),
                }
            }
            for (key, (first, count)) in ranges.drain() {
                if let Some(stored) = columns.get_mut(&key) {
                    (stored.first, stored.count, stale[key.0]) = (first, count, true);
                }
            }
        }
        for chunk in gone.drain(..) {
            let_go(chunk, space, r);
        }
        if self.parked_bytes > self.parked_room {
            release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, self.parked_room / 10 * 9);
        }
        let changed = self.stale.contains(&true);
        self.grids(r);
        if changed {
            self.mark();
        }
    }

    /// A change by hand has been made (`edits::add`, before this). The
    /// chunks it reaches are asked for again, at every level, and so
    /// are those next after them along each axis, whose meshes join
    /// theirs: the threads that make the land write them, and each
    /// takes the place of the one shown when it comes. Nothing is
    /// worked out here.
    pub fn edited(&mut self, edit: &Edit) {
        let (lo, hi) = edit.bounds();
        self.again(edit, &|l| {
            let (size, cell) = (rings::chunk_size(l), mesh::meshed(l));
            let (from, to) = ((lo - cell).div_euclid(IVec3::splat(size)), (hi + cell).div_euclid(IVec3::splat(size)) + 1);
            // (Only the chunks the shape itself reaches: of the box a ball of 4 m is in, at cells of 1 cm, it reaches half.)
            let reached = |&[cx, cy, cz]: &[i32; 3]| {
                let (lo, hi) = reach((l, cx, cy, cz), true);
                edit.reaches(lo, hi)
            };
            (from.z..=to.z).flat_map(|cz| (from.x..=to.x).flat_map(move |cx| (from.y..=to.y).map(move |cy| [cx, cy, cz]))).filter(reached).collect()
        });
    }

    /// The land is to be made again as if `edit` had been made: all of
    /// it that `edit` reaches is known to be out of date, and of each
    /// level that shows it the chunks `chunks` gives are asked for
    /// again now. (For a change by hand, those it reaches. For a baked
    /// tree that becomes the land's own, `Game::click`: the tree's box
    /// as the edit, and the chunks the tree is in.)
    pub fn again(&mut self, edit: &Edit, chunks: &dyn Fn(usize) -> Vec<[i32; 3]>) {
        self.shared.cache.edits.write().unwrap().push(*edit);
        self.shared.wooded.edits.write().unwrap().push(*edit);
        let mut queue = self.shared.queue.lock().unwrap();
        for l in (0..self.rings).filter(|&l| edit.shows(rings::cell(l))) {
            let mut columns: HashMap<(i32, i32), Vec<i32>> = HashMap::new();
            for [cx, cy, cz] in chunks(l) {
                columns.entry((cx, cz)).or_default().push(cy);
            }
            for ((cx, cz), mut reached) in columns {
                reached.sort_unstable();
                reached.dedup();
                for &cy in &reached {
                    let place = (l, cx, cy, cz);
                    // (What is on the graphics card of it and not shown is as it was: let go.)
                    if let Some(chunk) = self.parked.remove(&place) {
                        self.parked_bytes -= chunk.bytes();
                        self.gone.push(chunk);
                    }
                    // (All of a column that is shown: a chunk it has not yet may hold the bottom of a hole.)
                    if self.columns.contains_key(&(l, cx, cz)) {
                        self.gone.extend(self.remade.insert(place, None).flatten());
                    }
                }
                if self.columns.contains_key(&(l, cx, cz)) {
                    self.ranges.remove(&(l, cx, cz));
                    self.asked.insert((l, cx, cz));
                    queue.jobs.push(((l, cx, cz), reached));
                }
            }
        }
        drop(queue);
        self.shared.wake.notify_all();
    }

    /// How many chunks shown are still as they were before a change by hand that reached them.
    pub fn remaking(&self) -> usize {
        self.remade.len()
    }

    /// How far `p` (cm) is from the surface (cm), negative inside, by the
    /// finest ring that has that place: no further than a cell of it is
    /// told. None where no ring has it yet. This is how the program asks
    /// the octrees what is where.
    pub fn distance(&self, p: DVec3) -> Option<f32> {
        (0..RINGS).find_map(|l| {
            let size = rings::chunk_size(l) as f64;
            let chunk = (p / size).floor().as_ivec3();
            let column = self.shared.cache.columns.lock().unwrap().get(&(l, chunk.x, chunk.z)).cloned()?;
            if chunk.y < column.first {
                return Some(-(rings::cell(l) as f32));
            }
            if chunk.y >= column.first + column.count {
                return Some(rings::cell(l) as f32);
            }
            let cube = self.shared.cache.cubes.lock().unwrap().get(&(l, chunk.x, chunk.y, chunk.z)).cloned()?;
            let in_chunk = ((p - chunk.as_dvec3() * size) / rings::cell(l) as f64).as_vec3();
            Some(cube.made.get()?.voxels.distance(in_chunk) * rings::cell(l) as f32)
        })
    }

    /// Begins again with nothing loaded: a new game, or another scene.
    /// What was loaded goes off the graphics card at the next `pump`.
    /// (It was dropped here alone, and the room of its meshes was never
    /// given back: 55 MB more for each new game at the start.)
    pub fn begin_again(&mut self) {
        let new = Streamer::new(self.width, self.rings, self.shared.cache.room, self.parked_room);
        let mut old = std::mem::replace(self, new);
        // (The room in the list of octrees too is as it was, until they are let go of.)
        std::mem::swap(&mut self.space, &mut old.space);
        let shown = old.columns.drain().flat_map(|(_, stored)| stored.chunks.into_values());
        self.gone.extend(shown.chain(old.parked.drain().map(|(_, chunk)| chunk)).chain(old.remade.drain().filter_map(|(_, chunk)| chunk)).chain(old.gone.drain(..)));
    }

    /// The bytes the parked chunks take on the graphics card.
    pub fn parked(&self) -> u64 {
        self.parked_bytes
    }

    /// The cache: the bytes it holds, how many chunks were asked of it, and how many of those it had to make.
    pub fn cache(&self) -> (usize, usize, usize) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.shared.cache.bytes.load(Relaxed), self.shared.cache.asked.load(Relaxed), self.shared.cache.made.load(Relaxed))
    }

    /// The columns asked for and not yet there: not made yet, or with a
    /// chunk whose mesh the graphics card has not made yet. (It was the
    /// columns not made and the chunks not meshed, added: a column that
    /// came in went out of the one count and its chunks into the other,
    /// more of them, and the loading screen's bar, which goes by this,
    /// went back each time: 97 times in one load of a wood of 100, from
    /// as far as 0.29 of its length. Now never, in a load of a wood of 25
    /// where it had gone back 109 times.)
    pub fn outstanding(&self) -> usize {
        let meshing: HashSet<Key> = self.meshing.iter().map(|&(l, cx, _, cz)| (l, cx, cz)).collect();
        self.asked.len() + meshing.iter().filter(|key| !self.asked.contains(key)).count()
    }

    /// Makes again the grids of the rings that have changed, and sends
    /// them. A ring's grid says, for every chunk of its window, x first,
    /// then z, then y: where its octree is among the nodes, or `EMPTY`,
    /// `SOLID`, `MISSING`. With it `there` says what is at each place
    /// (`NOTHING`, `NO_CHUNK`, `CHUNK`, `MESH`), a byte each, for `mark`.
    ///
    /// The columns are gone through once and each puts itself in its
    /// place. (Each place of each window used to ask for its column
    /// and its chunk: 22 000 searches a ring.)
    fn grids(&mut self, r: &Renderer) {
        let Streamer { width, windows, columns, stale, grids, there, .. } = self;
        let width = *width;
        let cells = (width * width * width) as usize;
        for l in (0..RINGS).filter(|&l| stale[l]) {
            grids[l].clear();
            grids[l].resize(cells, MISSING);
            there[l].clear();
            there[l].resize(cells, NOTHING);
        }
        for (&(l, cx, cz), column) in columns.iter().filter(|(key, _)| stale[key.0]) {
            let window = windows[l];
            let (x, z) = (cx - window.x, cz - window.z);
            if !(0..width).contains(&x) || !(0..width).contains(&z) {
                continue;
            }
            let at = |y: i32| (x + width * (z + width * y)) as usize;
            // Under the lowest chunk the surface passes through, the column is solid; over the highest, empty.
            // (Between them, a chunk that is not loaded: not at a height the ring shows, or not yet come.)
            for y in 0..width {
                let up = window.y + y - column.first;
                if up < 0 || up >= column.count {
                    (grids[l][at(y)], there[l][at(y)]) = (if up < 0 { SOLID } else { EMPTY }, NO_CHUNK);
                }
            }
            for (&cy, chunk) in &column.chunks {
                if (0..width).contains(&(cy - window.y)) {
                    // (One whose surface the graphics card has still to make is not there yet.)
                    if chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting) {
                        continue;
                    }
                    (grids[l][at(cy - window.y)], there[l][at(cy - window.y)]) = (chunk.voxels, if chunk.mesh.is_some() { MESH } else { CHUNK });
                }
            }
        }
        for l in 0..RINGS {
            if std::mem::take(&mut stale[l]) {
                r.write_grid(l, &grids[l]);
            }
        }
    }

    /// Says of every loaded chunk whether it is drawn. The levels are
    /// one tree, a cube of a level cut into the eight of the level
    /// before: a cube is drawn whole, or all its eight are in its place
    /// once all eight are there. So no place is drawn twice, and none is
    /// left out while a finer cube is on its way. (Until this, each
    /// level was drawn as far as it reached, and where two met both
    /// were drawn through one another, pixel by pixel.)
    ///
    /// It reads and writes a byte a place of a window (`there`,
    /// `marks`) and nothing else, 22 000 bytes a level: all of it stays
    /// in the processor's own cache. When it went through the columns
    /// and their chunks, it took 1.0 ms alone and 3 to 7 ms while the
    /// other threads were making chunks, nearly every frame of a run.
    fn mark(&mut self) {
        let Streamer { width, windows, there, marks, eye, hand_over, .. } = self;
        let (width, windows, there, eye, hand_over) = (*width, &*windows, &*there, *eye, *hand_over);
        let cells = (width * width * width) as usize;
        let is_there = |l: usize, c: IVec3| place(windows, width, l, c).is_some_and(|i| there[l][i] != NOTHING);
        // Are a cube's eight all there? Worked out once for each cube (0: not yet; 1: no; 2: yes).
        let mut cut: [Vec<u8>; RINGS] = std::array::from_fn(|_| vec![0; cells]);
        let mut is_cut = |l: usize, c: IVec3| {
            let Some(i) = place(windows, width, l, c) else { return false };
            if cut[l][i] == 0 {
                cut[l][i] = 1 + (l > 0 && (0..8).all(|n| is_there(l - 1, c * 2 + IVec3::new(n & 1, n >> 1 & 1, n >> 2)))) as u8;
            }
            cut[l][i] == 2
        };
        // Is every cube a cube lies in cut, or not there to be drawn in its place? The same way.
        let mut open: [Vec<u8>; RINGS] = std::array::from_fn(|_| vec![0; cells]);
        for l in 0..RINGS {
            marks[l].clear();
            marks[l].resize(cells, 0);
            for i in (0..cells).filter(|&i| there[l][i] >= CHUNK) {
                let cube = windows[l] + IVec3::new(i as i32 % width, i as i32 / (width * width), i as i32 / width % width);
                // (Up the tree to the first cube whose answer is known, then back down filling them in.)
                let mut chain = [(0usize, IVec3::ZERO); RINGS];
                let (mut n, mut reached, mut over) = (0, true, (l, cube));
                while over.0 + 1 < RINGS {
                    over = (over.0 + 1, over.1 >> 1);
                    match place(windows, width, over.0, over.1).map(|i| open[over.0][i]) {
                        Some(0) => {
                            chain[n] = over;
                            n += 1;
                        }
                        Some(known) => {
                            reached = known == 2;
                            break;
                        }
                        None => break,
                    }
                }
                // (`open` of a cube: all above it are, and it is cut itself or is not there.)
                for &(level, c) in chain[..n].iter().rev() {
                    reached = reached && (is_cut(level, c) || !is_there(level, c));
                    open[level][place(windows, width, level, c).unwrap()] = 1 + reached as u8;
                }
                let split = is_cut(l, cube);
                let (shown, mesh) = (reached && !split, there[l][i] == MESH);
                // A cube that is cut, beside one of its level that is
                // not: its eight meet a coarser cube there, and the two
                // meshes do not end on the same points. Through the
                // hairline between them the sky showed, as bright
                // threads across the ground and the trunks. The cube
                // itself is drawn behind its eight, to show through
                // there (mesh.wgsl).
                let under = reached && split && mesh && (0..27).any(|n| !is_cut(l, cube + IVec3::new(n % 3, n / 3 % 3, n / 9) - 1));
                let size = rings::chunk_size(l) as f64;
                let corner = (cube.as_dvec3() * size - eye).as_vec3();
                let lagging = shown && mesh && rings::finer_reaches(l, corner, corner + size as f32, hand_over);
                marks[l][i] = shown as u8 * SHOWN | under as u8 * UNDER | lagging as u8 * LAGGING;
            }
        }
    }

    /// The meshes to draw (`mark`). `stands_in`: it is drawn where the level before should be, which has not all arrived.
    pub fn draws(&self) -> Vec<Draw<'_>> {
        let mut draws = Vec::new();
        for (&(l, cx, cz), stored) in &self.columns {
            for (&cy, chunk) in &stored.chunks {
                let Some(mesh) = &chunk.mesh else { continue };
                let chunk = IVec3::new(cx, cy, cz);
                let mark = place(&self.windows, self.width, l, chunk).and_then(|i| self.marks[l].get(i)).copied().unwrap_or(0);
                if mark & (SHOWN | UNDER) != 0 {
                    draws.push(Draw { ring: l, chunk, stands_in: mark & LAGGING != 0, under: mark & UNDER != 0, mesh });
                }
            }
        }
        draws
    }

    /// Of each chunk drawn where finer ones should be, which have not all
    /// arrived (`mark`): by how many rings it is too coarse for the nearest
    /// point of it.
    pub fn too_coarse(&self) -> Vec<usize> {
        let stands_in = self.draws().into_iter().filter(|d| d.stands_in);
        stands_in
            .map(|d| {
                let size = rings::chunk_size(d.ring) as f64;
                let lo = (d.chunk.as_dvec3() * size - self.eye).as_vec3();
                let off = lo.max(-(lo + size as f32)).max(glam::Vec3::ZERO).length();
                d.ring - (0..d.ring).find(|&l| off < self.hand_over * rings::cell(l) as f32).unwrap_or(d.ring)
            })
            .collect()
    }

    /// How much is loaded: columns, chunks with a mesh, their triangles,
    /// and the bytes all of it takes on the graphics card.
    pub fn loaded(&self) -> (usize, usize, usize, u64) {
        let meshes = || self.columns.values().flat_map(|s| s.chunks.values()).filter_map(|c| c.mesh.as_ref());
        let nodes: u64 = self.columns.values().flat_map(|s| s.chunks.values()).map(|c| c.nodes as u64).sum();
        (self.columns.len(), meshes().count(), meshes().map(|m| m.indices() as usize / 3).sum(), meshes().map(|m| m.bytes()).sum::<u64>() + nodes * 4)
    }
}

impl Drop for Streamer {
    fn drop(&mut self) {
        self.shared.queue.lock().unwrap().quit = true;
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_given_back_can_be_taken_again() {
        let mut space = Space { free: vec![(0, 100)] };
        let (a, b, c) = (space.take(30).unwrap(), space.take(30).unwrap(), space.take(40).unwrap());
        assert_eq!((a, b, c), (0, 30, 60));
        assert!(space.take(1).is_none());
        space.give(a, 30);
        space.give(c, 40);
        assert!(space.take(50).is_none(), "the two free runs do not touch");
        space.give(b, 30);
        assert_eq!(space.free, vec![(0, 100)]);
        assert_eq!(space.take(100), Some(0));
    }
}
