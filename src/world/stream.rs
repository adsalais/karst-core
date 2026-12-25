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

use crate::world::edits::Edit;
use crate::gpu::{ChunkMesh, Draw, Renderer};
use crate::world::land;
use crate::gpu::mesh::{self, Mesh};
use crate::world::octree::{Tree, Voxels};
use crate::world::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

/// In the grid the rays read (`Streamer::grids`), in place of where a
/// chunk's octree is: a chunk with nothing in it, one that is solid all
/// through, and one that has not been loaded.
pub const EMPTY: u32 = u32::MAX;
pub const SOLID: u32 = u32::MAX - 1;
pub const MISSING: u32 = u32::MAX - 2;
/// How many numbers of octrees the graphics card has room for, all
/// chunks together: for each ring as many as it needs in a thick wood,
/// by how many columns it keeps. Where they need more there is more
/// (`Streamer::fit`): this is what they begin with.
///
/// (It went by the width of the windows, the same for all the rings,
/// squared: 137 M of 2^20 at 22 chunks wide and 235 M at 32. This is
/// 136 M and 257 M, and the start takes 117 M and 220 M. Of rings not
/// all as wide the wider ones need more, those with cells of 16 to 64 cm
/// most of all.)
pub fn nodes() -> u64 {
    (0..RINGS).filter(|&l| rings::wide(l) > 0).map(|l| (rings::wide(l) as u64 + 5).pow(2) * NODES[l]).sum::<u64>().max(LEAST).max(GROWN.load(std::sync::atomic::Ordering::Relaxed))
}

/// The room there is since it was made more, with the rings as wide as they are (`Streamer::fit`).
static GROWN: AtomicU64 = AtomicU64::new(0);

/// `numbers`, and a sixteenth more.
fn with_some_left(numbers: u64) -> u64 {
    numbers + numbers / 16
}

/// As many at the least: with narrow rings there is little of the land,
/// and what is built on it can be more than all of that. (The cluttered
/// scene, `--scene clutter`, with rings 8 chunks wide: the land would
/// have 31 M of 2^20, and 527 of its chunks were left out.)
const LEAST: u64 = 56_000_000;

/// That many for each ring, for each of its columns there would be in a
/// square five chunks wider than it: a tenth more than the most found at
/// ten places, with rings 22 and 32 chunks wide. (The trees are in the
/// first nine rings, and their foliage from the fifth on.)
const NODES: [u64; RINGS] = [8900, 10_200, 11_700, 11_400, 31_700, 26_800, 20_800, 17_400, 15_100, 7700, 7600, 7600, 7300, 7200, 5500];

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
    /// The cube as it was, if all that has reached it since is a baked tree that is now the land's own (`Change::handed`).
    was: Mutex<Option<Arc<Cube>>>,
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
    /// Those of them whose land is kept (`let_go`), ring by ring.
    lands: Mutex<[HashSet<(i32, i32)>; RINGS]>,
    /// The columns being made, each held by the thread that makes it (`column`).
    making: Mutex<HashMap<Key, Arc<Mutex<()>>>>,
    /// The bytes its cubes take, and how many it may hold.
    bytes: std::sync::atomic::AtomicUsize,
    room: usize,
    /// The bytes it held when it was last trimmed.
    settled: std::sync::atomic::AtomicUsize,
    /// The rings it then forgot nothing inside of, as they were still loading (a bit each).
    left_alone: std::sync::atomic::AtomicUsize,
    /// How many cubes were asked for, and how many of them had to be made.
    asked: std::sync::atomic::AtomicUsize,
    made: std::sync::atomic::AtomicUsize,
    /// Every change made by hand since the program started, in order
    /// (`Streamer::edited`). What the cache holds is
    /// not gone through when a change is made: each thing says how
    /// many changes it was made with, and is made again by the first
    /// to want it after a later change has reached it (`changed`).
    edits: RwLock<Vec<Change>>,
    /// Its land is written with a finer ring's plants, for that ring's surface (`land::Column::new_as`).
    wooded: bool,
}

/// A change to the land since the program started.
#[derive(Clone, Copy)]
struct Change {
    edit: Edit,
    /// It is a baked tree that is now the land's own, whole
    /// (`Game::click`): the land's meshes have it from now on, and what
    /// its rays go through is as it was (`Cache::made`).
    handed: bool,
}

/// The box a chunk's octree is written from (cm): its own, and a cell
/// further out, as far as a distance is told. `before`: the box its
/// mesh is made from, which is that and the chunks before it along
/// each axis, whose mesh it joins.
fn reach((l, cx, cy, cz): Place, before: bool) -> (IVec3, IVec3) {
    let (c, size, cell) = (IVec3::new(cx, cy, cz), rings::chunk_size(l), if before { mesh::meshed(l) } else { rings::cell(l) });
    ((c - before as i32) * size - cell, (c + 1) * size + cell)
}

/// How far from the camera (cm) what the program asks for of what is
/// where is kept ready (`Streamer::distance`): all round one who walks.
/// (Where a click is aimed is asked as far as 60 m, and made if need be.)
const ASKED: f64 = 1000.0;

/// How far from the camera (cm) the cubes of ring `l` are read: where the program asks, and where a finer ring makes its surface from them.
fn read_within(l: usize) -> f64 {
    (0..l).filter(|&m| m + mesh::coarser(m) == l).map(rings::reach_cm).fold(ASKED, f64::max)
}

/// How far the camera has to go (cm) before a cube is read, if it is one
/// its ring shows: until the cubes read round the camera (`inner`,
/// `read_within`) reach it, or the ring's edge, where new ones are made
/// next to it. Three chunks are left on each side: a ring reaches by
/// pairs of chunks, and loads one further than it shows.
fn idle(&(l, cx, cy, cz): &Place, eye: DVec3, inner: f64) -> f64 {
    let size = rings::chunk_size(l) as f64;
    let far = ((DVec3::new(cx as f64, cy as f64, cz as f64) + 0.5) * size - eye).length();
    (far - inner).min(rings::reach_cm(l) - far) - 3.0 * size
}

/// Whether a chunk is of those shown first (`Streamer::first`).
fn first_shown(first: &Option<(usize, IVec3, IVec3)>, (l, cx, cy, cz): Place) -> bool {
    first.is_some_and(|(ring, lo, hi)| {
        let (c, size) = (IVec3::new(cx, cy, cz), rings::chunk_size(l));
        l <= ring && (c * size).cmpge(lo).all() && ((c + 1) * size).cmple(hi).all()
    })
}

/// The same for a whole column.
fn reach_of_column((l, cx, cz): Key) -> (IVec3, IVec3) {
    let ((lo, hi), far) = (reach((l, cx, 0, cz), false), i32::MAX / 2);
    (lo.with_y(-far), hi.with_y(far))
}

impl Cache {
    fn new(room: usize, wooded: bool) -> Cache {
        Cache { cubes: Mutex::default(), columns: Mutex::default(), lands: Mutex::default(), making: Mutex::default(), bytes: 0.into(), room, settled: 0.into(), left_alone: 0.into(), asked: 0.into(), made: 0.into(), edits: RwLock::default(), wooded }
    }

    /// Whether a change by hand has reached the box from `lo` to `hi`,
    /// of level `l`, since the thing that was made with `version`
    /// changes. If none has, the thing is as good as made now, and
    /// says so from here on.
    fn changed(&self, version: &AtomicU64, l: usize, (lo, hi): (IVec3, IVec3)) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let edits = self.edits.read().unwrap();
        let reached = edits[version.load(Relaxed) as usize..].iter().filter(|change| change.edit.shows(rings::cell(l))).any(|change| change.edit.reaches(lo, hi));
        if !reached {
            version.fetch_max(edits.len() as u64, Relaxed);
        }
        reached
    }

    /// Whether nothing has reached that box since but baked trees that are now the land's own.
    fn only_handed(&self, version: &AtomicU64, l: usize, (lo, hi): (IVec3, IVec3)) -> bool {
        let edits = self.edits.read().unwrap();
        edits[version.load(std::sync::atomic::Ordering::Relaxed) as usize..].iter().filter(|change| !change.handed && change.edit.shows(rings::cell(l))).all(|change| !change.edit.reaches(lo, hi))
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
        // (The columns let go of before its land is waited for. The thread that has the land may be waiting for `lands`, and the
        // one that has those for the columns, `let_go`: the three waited for one another for ever.)
        let column = self.columns.lock().unwrap().get(&(l, cx, cz)).cloned();
        let before = column.and_then(|column| column.land.lock().unwrap().clone());
        let land = Arc::new(before.map(|land| land.changed(self.wooded)).unwrap_or_else(|| land::Column::new_as(l, cx, cz, self.wooded)));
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
        } else {
            self.lands.lock().unwrap()[l].insert((cx, cz));
        }
        column
    }

    /// The land of a column, made again if it was let go.
    fn land(&self, column: &Column, (l, cx, cz): Key) -> Arc<land::Column> {
        let again = || {
            self.lands.lock().unwrap()[l].insert((cx, cz));
            Arc::new(land::Column::new_as(l, cx, cz, self.wooded))
        };
        column.land.lock().unwrap().get_or_insert_with(again).clone()
    }

    /// Lets go of the land of the columns of ring `l` no longer kept.
    /// That of the columns just before those kept stays: their meshes
    /// join them.
    ///
    /// (Only the columns that have their land are gone through. All those
    /// ever made were, each time the camera had moved an eighth of a
    /// chunk: 2.9 ms a frame as a flight at 30 m/s began, 23 ms after
    /// 2.5 km of it, for 1.5 and 2.1.)
    fn let_go(&self, l: usize, eye: DVec3) {
        self.lands.lock().unwrap()[l].retain(|&(cx, cz)| {
            if (0..4).any(|n| rings::kept(l, cx + (n & 1), cz + (n >> 1), eye)) {
                return true;
            }
            let column = self.columns.lock().unwrap().get(&(l, cx, cz)).cloned();
            // (Held by a thread that is making it: the next time.)
            column.is_some_and(|column| column.land.try_lock().map(|mut land| *land = None).is_err())
        });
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
            // (In the rings finer than the baked trees' grids the octrees have a tree's wood whoever draws it. For the
            // land to make the oak of seed 1, whole, for a hole in it, these were 7000 of 7300 chunks.)
            let handed = l < crate::trees::bake::GRIDS_FROM && !self.wooded && self.only_handed(&cube.made.get().unwrap().version, l, reach((l, cx, cy, cz), false));
            cube = cubes.entry((l, cx, cy, cz)).or_insert_with(|| Arc::new(Cube { was: Mutex::new(handed.then_some(cube)), ..Default::default() })).clone();
        }
        cube.made.get_or_init(|| {
            let land = self.land(column, (l, cx, cz));
            let was = cube.was.lock().unwrap().take();
            let (voxels, bare) = match was.as_ref().and_then(|was| was.made.get()) {
                Some(was) => land.written_over(cy, &was.voxels),
                None => land.written(cy),
            };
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

    /// Forgets cubes, if there are more than there is room for, down to
    /// nine tenths of the room: first those past what their level may be
    /// showing, the furthest from `eye`; then those inside it that
    /// nothing is about to read (`idle`), the longest idle first.
    ///
    /// What is shown is on the graphics card: a cube is read again only
    /// to make what is next to it, or in a finer ring over it, and is
    /// made again if it is not there. (Those inside were never forgotten:
    /// with rings 40 wide they were 4.7 GB, whatever the room, of the
    /// program's 5.7. And by how far they are alone, what was about to be
    /// read was forgotten and made again, over and over: among 25 trees
    /// with room for 1200 MB, a coarser chunk was seen in 40 frames of a
    /// 40 m walk for 9.)
    ///
    /// `asked`: the columns still to come. Inside a ring that waits for
    /// any, nothing is forgotten until they are there: those next to
    /// them read it. (A load with rings 40 wide took 34.6 s for 28.5.)
    fn trim(&self, eye: DVec3, asked: &HashSet<Key>) {
        use std::sync::atomic::Ordering::Relaxed;
        // (Not gone through again until it has grown by a twentieth of its room since it last was.)
        // (Or a ring that was left alone has all its columns.)
        let bytes = self.bytes.load(Relaxed);
        if bytes <= self.room {
            return;
        }
        let waits = asked.iter().fold(0, |rings: usize, key| rings | 1 << key.0);
        if bytes <= self.settled.load(Relaxed) + self.room / 20 && self.left_alone.load(Relaxed) & !waits == 0 {
            return;
        }
        let mut left_alone = 0;
        let mut cubes = self.cubes.lock().unwrap();
        // (How far past what its ring may be using.)
        let far = |&(l, cx, cy, cz): &Place| {
            let size = rings::chunk_size(l) as f64;
            ((glam::DVec3::new(cx as f64, cy as f64, cz as f64) + 0.5) * size - eye).length() / size - (rings::wide(l) as f64 / 2.0 + 3.0)
        };
        let mut all: Vec<(f64, Place)> = cubes.keys().map(|place| (far(place), *place)).collect();
        all.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        for (far, place) in all {
            if self.bytes.load(Relaxed) <= self.room / 10 * 9 || far < 0.0 {
                break;
            }
            self.forget(&cubes.remove(&place).unwrap());
        }
        if self.bytes.load(Relaxed) > self.room / 10 * 9 {
            let inner: [f64; RINGS] = std::array::from_fn(read_within);
            let mut all: Vec<(f64, Place)> = cubes.keys().map(|place| (idle(place, eye, inner[place.0]), *place)).filter(|(idle, _)| *idle > 0.0).collect();
            all.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
            for (_, place) in all {
                if waits >> place.0 & 1 != 0 {
                    left_alone |= 1 << place.0;
                    continue;
                }
                if self.bytes.load(Relaxed) <= self.room / 10 * 9 {
                    break;
                }
                self.forget(&cubes.remove(&place).unwrap());
            }
        }
        // (And the columns none of whose cubes are left: what they say is worked out again.)
        let left: HashSet<Key> = cubes.keys().map(|&(l, cx, _, cz)| (l, cx, cz)).collect();
        self.columns.lock().unwrap().retain(|&(l, cx, cz), _| left.contains(&(l, cx, cz)) || rings::kept(l, cx, cz, eye) || rings::kept(l, cx + 1, cz + 1, eye));
        self.settled.store(self.bytes.load(Relaxed), Relaxed);
        self.left_alone.store(left_alone, Relaxed);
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
    /// The rest is still to come (`Job::part`).
    part: bool,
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
    Loaded { part: false, version: column.version.load(Relaxed).into(), key: (l, cx, cz), first: column.first, count: column.count, chunks }
}

/// A loaded chunk: its mesh if it has one, and its voxels as the grid has
/// them, with how many nodes its octree takes.
struct Chunk {
    mesh: Option<ChunkMesh>,
    voxels: u32,
    nodes: u32,
    /// Its octree, while there is no room for it on the graphics card: no ray is stopped by it until then (`Streamer::fit`).
    late: Option<Vec<u32>>,
}

/// The columns loaded, ring by ring: a ring's are gone through
/// without the others'. (In one map, flying over a wood, going through
/// those of the rings the camera had moved in took 0.13 ms a frame;
/// `Streamer::follow`.)
#[derive(Default)]
struct Columns([HashMap<(i32, i32), Stored>; RINGS]);

impl Columns {
    fn get(&self, &(l, cx, cz): &Key) -> Option<&Stored> {
        self.0[l].get(&(cx, cz))
    }

    fn get_mut(&mut self, &(l, cx, cz): &Key) -> Option<&mut Stored> {
        self.0[l].get_mut(&(cx, cz))
    }

    fn contains_key(&self, &(l, cx, cz): &Key) -> bool {
        self.0[l].contains_key(&(cx, cz))
    }

    fn insert(&mut self, (l, cx, cz): Key, stored: Stored) -> Option<Stored> {
        self.0[l].insert((cx, cz), stored)
    }

    fn remove(&mut self, &(l, cx, cz): &Key) -> Option<Stored> {
        self.0[l].remove(&(cx, cz))
    }

    fn iter(&self) -> impl Iterator<Item = (Key, &Stored)> {
        self.0.iter().enumerate().flat_map(|(l, ring)| ring.iter().map(move |(&(cx, cz), stored)| ((l, cx, cz), stored)))
    }

    fn values(&self) -> impl Iterator<Item = &Stored> {
        self.0.iter().flat_map(|ring| ring.values())
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut Stored> {
        self.0.iter_mut().flat_map(|ring| ring.values_mut())
    }

    fn len(&self) -> usize {
        self.0.iter().map(HashMap::len).sum()
    }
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
struct Job {
    key: Key,
    /// The chunks wanted of it.
    wanted: Vec<i32>,
    /// It is made before all others: some of it is to be shown first (`Streamer::first`).
    first: bool,
    /// The rest of what is wanted of the column is another job.
    part: bool,
}

struct Queue {
    jobs: Vec<Job>,
    /// No job is begun: a change by hand is being told (`Streamer::first`, `all_told`).
    paused: bool,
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
        let Job { key, wanted, part, .. } = {
            let mut queue = shared.queue.lock().unwrap();
            while (queue.jobs.is_empty() || queue.paused) && !queue.quit {
                queue = shared.wake.wait(queue).unwrap();
            }
            if queue.quit {
                return;
            }
            let far = |&Job { key: (l, cx, cz), .. }: &Job| {
                let size = rings::chunk_size(l) as f64;
                ((cx as f64 + 0.5) * size - queue.eye.x).abs().max(((cz as f64 + 0.5) * size - queue.eye.z).abs())
            };
            let before = |a: &Job, b: &Job| b.first.cmp(&a.first).then_with(|| b.key.0.cmp(&a.key.0)).then_with(|| far(a).total_cmp(&far(b)));
            let first = (0..queue.jobs.len()).min_by(|&a, &b| before(&queue.jobs[a], &queue.jobs[b])).unwrap();
            queue.jobs.swap_remove(first)
        };
        if done.send(Loaded { part, ..load(&shared.cache, &shared.wooded, key, &wanted) }).is_err() {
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
        self.take_on(len, 1)
    }

    /// The same, from a whole number of `step` (what is left before it stays free).
    pub fn take_on(&mut self, len: u32, step: u32) -> Option<u32> {
        let i = self.free.iter().position(|&(start, run)| start.next_multiple_of(step) - start + len <= run)?;
        let (start, run) = self.free[i];
        let at = start.next_multiple_of(step);
        let (before, after) = (at - start, run - (at - start) - len);
        match (before, after) {
            (0, 0) => drop(self.free.remove(i)),
            (0, _) => self.free[i] = (at + len, after),
            (_, 0) => self.free[i] = (start, before),
            _ => {
                self.free[i] = (start, before);
                self.free.insert(i + 1, (at + len, after));
            }
        }
        Some(at)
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

/// The chunks made again take the place of those shown, which are `gone`.
fn take_places(come: impl IntoIterator<Item = (Place, Option<Chunk>)>, columns: &mut Columns, changed: &mut HashSet<Key>, gone: &mut Vec<Chunk>) {
    for ((l, cx, cy, cz), chunk) in come {
        match columns.get_mut(&(l, cx, cz)) {
            Some(stored) => {
                gone.extend(stored.chunks.insert(cy, chunk.expect("a chunk that has come")));
                changed.insert((l, cx, cz));
            }
            None => gone.extend(chunk),
        }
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
    /// Where the camera was when each ring's columns were last gone through.
    last: [DVec3; RINGS],
    eye: DVec3,
    columns: Columns,
    /// The columns asked for and not yet received.
    asked: HashSet<Key>,
    space: Space,
    /// The columns whose places in their ring's grid no longer say what is loaded, the rings whose whole grid does not (their
    /// window has moved), and the grids as they were last made.
    changed: HashSet<Key>,
    stale: [bool; RINGS],
    /// The chunks whose surface the graphics card has still to make (mesher.rs).
    meshing: Vec<Place>,
    grids: [Vec<u32>; RINGS],
    /// What is in each column of each ring's window, x first, then z, from `grids`.
    there: [Vec<There>; RINGS],
    /// Of each of those columns, which chunks are drawn, and which are drawn behind their eight (`mark`).
    marks: [Vec<(Heights, Heights)>; RINGS],
    /// What `marks` keeps from one time to the next.
    open: [Vec<Heights>; RINGS],
    /// The chunks to draw of each ring, a column after another as they are in its window (`mark`).
    pub drawn: [Vec<Draw>; RINGS],
    /// How many octrees were lost when the rings were changed to some whose octrees are more than the graphics card can have.
    lost: usize,
    /// The chunks that wait for room for their octrees (`Chunk::late`): shown, made again and not shown yet, or parked.
    late: HashSet<Place>,
    /// When the graphics card last had not the memory for more room (`fit`).
    refused: Option<Instant>,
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
    /// While above nought, the chunks made again are not shown, though
    /// all have come: what a cut tree lets fall leaves the land, and its
    /// meshes are drawn in its place from the frame that shows the land
    /// without it, once they are made (falling.rs).
    held: usize,
    /// Where what is made again is shown first, as soon as it has come
    /// and before all the rest (`first`): in the rings up to the first
    /// number, the chunks in that box (cm).
    first: Option<(usize, IVec3, IVec3)>,
    /// Whether some of that is still to be shown.
    first_waits: bool,
    /// How many times it was, and the box it was last, until all the rest is shown too; and how wide the cells of its surfaces are at the most (cm).
    firsts: (u64, Option<(IVec3, IVec3, i32)>),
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

/// Some of the chunks of a column of a ring's window: a bit each, the lowest first.
type Heights = u128;

/// How many chunks wide, and high, a ring's window can be at the most: as many as `Heights` has bits.
pub const WIDEST: i32 = Heights::BITS as i32;

/// What there is of a column in its ring's window.
#[derive(Clone, Copy, Default)]
struct There {
    /// The places that have what they are to have: a chunk, or none to come, over or under the column.
    all: Heights,
    /// Those with a chunk that has a mesh.
    mesh: Heights,
}

/// `EVENLY[k]`: the bits in runs of 2^k, every other run.
const EVENLY: [Heights; 7] = {
    let mut runs = [0; 7];
    let mut k = 0;
    while k < 7 {
        runs[k] = Heights::MAX / ((1 << (1 << k)) + 1);
        k += 1;
    }
    runs
};

/// Every other bit of `x`, from the first on, next to each other.
fn halved(x: Heights) -> Heights {
    (0..6).fold(x & EVENLY[0], |x, k| (x | x >> (1 << k)) & EVENLY[k + 1])
}

/// Each bit of `x`, of its first 64, twice.
fn doubled(x: Heights) -> Heights {
    let apart = (0..6).rev().fold(x & EVENLY[6], |x, k| (x | x << (1 << k)) & EVENLY[k]);
    apart | apart << 1
}

/// Which column of ring `l`'s window (cx, cz) is, x first, then z: none if it is not in it.
fn in_window(windows: &[IVec3; RINGS], width: i32, l: usize, cx: i32, cz: i32) -> Option<usize> {
    let (x, z) = (cx - windows[l].x, cz - windows[l].z);
    ((0..width).contains(&x) && (0..width).contains(&z)).then(|| (x + width * z) as usize)
}

/// Says of every chunk with a mesh whether it is drawn. The levels are
/// one tree, a cube of a level cut into the eight of the level before: a
/// cube is drawn whole, or all its eight are in its place once all eight
/// are there. So no place is drawn twice, and none is left out while a
/// finer cube is on its way. (Until this, each level was drawn as far as
/// it reached, and where two met both were drawn through one another,
/// pixel by pixel.)
///
/// For each column of each window: the chunks drawn, then those drawn
/// behind their eight. A cube that is cut, beside one of its level that
/// is not: its eight meet a coarser cube there, and the two meshes do
/// not end on the same points. Through the hairline between them the sky
/// showed, as bright threads across the ground and the trunks. The cube
/// itself is drawn behind its eight, to show through there (mesh.wgsl).
///
/// A column at a time, all the heights of it in one number. (A chunk at a
/// time, each place of every window looked at, it took 3.1 ms of nearly
/// every frame of a run, windows being 44 chunks wide; this takes 0.5.)
///
/// `first`: the coarsest ring gone through, those after it being as they
/// were. `open`, of each ring, kept from one time to the next: the cubes
/// whose eight are in their place, or that are not there themselves, and
/// so all the cubes those are in.
///
/// Of the rings before `first`, one is gone through only if what it is
/// worked out from has changed: its own columns or the next finer ring's
/// (`changed`: those, or the windows, `moved`), the next coarser ring's
/// window, or what that ring leaves open. The others are none: as they
/// were. (All of them, flying over a wood, 0.12 ms a frame.)
fn marks(windows: &[IVec3; RINGS], width: i32, there: &[Vec<There>; RINGS], first: usize, moved: [bool; RINGS], changed: [bool; RINGS], open: &mut [Vec<Heights>; RINGS]) -> [Option<Vec<(Heights, Heights)>>; RINGS] {
    let mut marks: [Option<Vec<_>>; RINGS] = Default::default();
    let columns = || (0..width).flat_map(|z| (0..width).map(move |x| (x, z)));
    // (Whether the ring after this one leaves other cubes open than it did.)
    let mut opened_anew = false;
    for l in (0..=first).rev() {
        if !(l == first || opened_anew || changed[l] || (l > 0 && changed[l - 1]) || (l + 1 < RINGS && moved[l + 1])) {
            opened_anew = false;
            continue;
        }
        let window = windows[l];
        // Which cubes are cut: their eight are all there.
        let split = |(x, z): (i32, i32)| {
            if l == 0 {
                return 0;
            }
            let first = windows[l - 1];
            let Some(at) = in_window(windows, width, l - 1, 2 * (window.x + x), 2 * (window.z + z)) else { return 0 };
            if 2 * (window.x + x) + 1 - first.x >= width || 2 * (window.z + z) + 1 - first.z >= width {
                return 0;
            }
            let (next, finer) = (width as usize, &there[l - 1]);
            let four = finer[at].all & finer[at + 1].all & finer[at + next].all & finer[at + next + 1].all;
            // (The finer window starts on a whole cube of this ring, and inside this one's.)
            halved(four & four >> 1) << (first.y / 2 - window.y)
        };
        let cut: Vec<Heights> = columns().map(split).collect();
        // (A cube with all those round it cut too, in its own column.)
        let within: Vec<Heights> = cut.iter().map(|cut| cut & cut << 1 & cut >> 1).collect();
        let (mut opened, mut marked) = (Vec::with_capacity(cut.len()), Vec::with_capacity(cut.len()));
        for (i, (x, z)) in columns().enumerate() {
            let reached = if l + 1 == RINGS {
                Heights::MAX
            } else {
                in_window(windows, width, l + 1, (window.x + x) >> 1, (window.z + z) >> 1).map_or(Heights::MAX, |over| doubled(open[l + 1][over] >> (window.y / 2 - windows[l + 1].y)))
            };
            opened.push(reached & (cut[i] | !there[l][i].all));
            let (drawn, mut behind) = (reached & there[l][i].mesh & !cut[i], reached & there[l][i].mesh & cut[i]);
            if behind != 0 {
                let round = (0..9).map(|n| in_window(windows, width, l, window.x + x + n % 3 - 1, window.z + z + n / 3 - 1).map_or(0, |at| within[at]));
                behind &= !round.fold(Heights::MAX, |all, one| all & one);
            }
            marked.push((drawn, behind));
        }
        opened_anew = open[l] != opened;
        open[l] = opened;
        marks[l] = Some(marked);
    }
    marks
}

impl Streamer {
    /// How many numbers of octrees are on the graphics card.
    pub fn octree_numbers(&self) -> u32 {
        nodes() as u32 - self.space.free.iter().map(|run| run.1).sum::<u32>()
    }

    /// With windows as wide as the rings need, and only the first `rings`
    /// rings loaded.
    /// The cache may hold `room` bytes, and the chunks kept on the graphics card when no ring shows them `parked_room`.
    pub fn new(rings: usize, room: usize, parked_room: u64) -> Streamer {
        let width = rings::window_width();
        let shared = Arc::new(Shared { queue: Mutex::new(Queue { jobs: Vec::new(), paused: false, eye: DVec3::ZERO, quit: false }), wake: Condvar::new(), cache: Cache::new(room, false), wooded: Cache::new(room / 8, true) });
        let (send, done) = channel();
        // (One thread is left for drawing.)
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get() - 1).max(1) {
            let (shared, send) = (shared.clone(), send.clone());
            // (Named, so that a profiler tells them from the thread that draws.)
            std::thread::Builder::new().name("land".into()).spawn(move || work(shared, send)).expect("a thread to make the land");
        }
        // (No window yet: the first `set_camera` asks for everything.)
        Streamer { shared, done, width, rings, windows: [IVec3::MAX; RINGS], last: [DVec3::INFINITY; RINGS], eye: DVec3::ZERO, columns: Columns::default(), asked: HashSet::new(), space: Space { free: vec![(0, nodes() as u32)] }, changed: HashSet::new(), stale: [true; RINGS], meshing: Vec::new(), grids: Default::default(), there: Default::default(), marks: Default::default(), open: Default::default(), drawn: Default::default(), lost: 0, late: HashSet::new(), refused: None, parked: HashMap::new(), parked_bytes: 0, parked_room, remade: HashMap::new(), ranges: HashMap::new(), held: 0, first: None, first_waits: false, firsts: (0, None), gone: Vec::new(), sent: 0, found: 0 }
    }

    /// Brings what is loaded to where the camera is: drops the columns no
    /// longer kept and asks for those now wanted.
    pub fn set_camera(&mut self, eye: DVec3) {
        self.follow(eye, 2.0);
    }

    /// The same, keeping what is within `keep` chunks past the rings: two, or the one that is wanted.
    fn follow(&mut self, eye: DVec3, keep: f32) {
        let Streamer { shared, width, windows, last, columns, asked, changed, stale, rings: loaded, parked, parked_bytes, found, remade, gone, .. } = self;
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
        self.eye = eye;
        let mut queue = shared.queue.lock().unwrap();
        queue.eye = eye;
        for l in 0..RINGS {
            let window = rings::window(l, eye, *width);
            if window != windows[l] {
                windows[l] = window;
                stale[l] = true;
            }
            // (Gone through again only when the camera has moved an eighth of a chunk: a column is asked for a whole chunk before the ring reaches it.)
            let moved = (eye - last[l]).length() >= rings::chunk_size(l) as f64 / 8.0;
            if !moved {
                continue;
            }
            last[l] = eye;
            let stays = |&(ring, cx, cz): &Key| ring != l || rings::within(l, cx, cz, eye, keep);
            // (What a ring no longer shows stays on the graphics card: `parked`.)
            columns.0[l].retain(|&(cx, cz), stored| {
                let stays = stays(&(l, cx, cz));
                if !stays {
                    for (cy, chunk) in stored.chunks.drain() {
                        park((l, cx, cy, cz), chunk, parked, parked_bytes);
                    }
                    changed.insert((l, cx, cz));
                }
                stays
            });
            // (A column may have two: `Job::part`.)
            queue.jobs.retain(|Job { key, .. }| {
                let stays = stays(key);
                if !stays {
                    asked.remove(key);
                }
                stays
            });
            // Of each column, the chunks the ring can show from here: it
            // loses those that are no longer kept and is asked for those
            // now wanted that it has not.
            for (&(cx, cz), stored) in columns.0[l].iter_mut() {
                let key = &(l, cx, cz);
                let kept = rings::band(l, key.1, key.2, eye, keep);
                for cy in stored.chunks.keys().copied().filter(|cy| !(kept.0..=kept.1).contains(cy)).collect::<Vec<_>>() {
                    let chunk = stored.chunks.remove(&cy).unwrap();
                    park((l, key.1, cy, key.2), chunk, parked, parked_bytes);
                    changed.insert(*key);
                }
                let wanted = rings::band(l, key.1, key.2, eye, 1.0);
                for cy in stored.lacks(wanted) {
                    if let Some(chunk) = parked.remove(&(l, key.1, cy, key.2)) {
                        *parked_bytes -= chunk.bytes();
                        stored.chunks.insert(cy, chunk);
                        *found += 1;
                        changed.insert(*key);
                    }
                }
                let lacks = stored.lacks(wanted);
                if !lacks.is_empty() && asked.insert(*key) {
                    queue.jobs.push(Job { key: *key, wanted: lacks, first: false, part: false });
                }
            }
            shared.cache.let_go(l, eye);
            shared.wooded.let_go(l, eye);
            for z in window.z..window.z + *width {
                for x in window.x..window.x + *width {
                    if l < *loaded && rings::wanted(l, x, z, eye) && !columns.contains_key(&(l, x, z)) && !asked.contains(&(l, x, z)) {
                        let wanted = rings::band(l, x, z, eye, 1.0);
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
                                changed.insert((l, x, z));
                                if !lacks.is_empty() && asked.insert((l, x, z)) {
                                    queue.jobs.push(Job { key: (l, x, z), wanted: lacks, first: false, part: false });
                                }
                                continue;
                            }
                        }
                        asked.insert((l, x, z));
                        queue.jobs.push(Job { key: (l, x, z), wanted: (wanted.0..=wanted.1).collect(), first: false, part: false });
                    }
                }
            }
        }
        drop(queue);
        shared.wake.notify_all();
        shared.cache.trim(eye, asked);
        shared.wooded.trim(eye, asked);
    }

    /// Takes in the columns the threads have made, for at most `budget`,
    /// and sends the graphics card what has changed.
    pub fn pump(&mut self, r: &mut Renderer, budget: Duration) {
        let until = Instant::now() + budget;
        while Instant::now() < until
            && let Ok(loaded) = self.done.try_recv()
        {
            self.take_in(r, loaded);
        }
        if !self.remade.is_empty() {
            self.still_awaited();
        }
        self.surfaces(r);
        self.show_remade();
        for chunk in self.gone.drain(..) {
            let_go(chunk, &mut self.space, r);
        }
        if self.parked_bytes > self.parked_room {
            release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, self.parked_room / 10 * 9);
        }
        self.fit(r);
        let moved = self.stale;
        let changed = self.grids(r);
        self.mark(moved, &changed);
    }

    /// Takes in what a thread has made of a column.
    fn take_in(&mut self, r: &mut Renderer, Loaded { part, version, key, first, count, chunks }: Loaded) {
        if !part {
            self.asked.remove(&key);
        }
        // (What is not sent after all goes back to its cube, for when it is wanted.)
        let shared = self.shared.clone();
        let cache = &shared.cache;
        let back = |cube: &Cube, finished: Finished| {
            cube.count(cache, finished.bytes());
            *cube.finished.lock().unwrap() = Some(finished);
        };
        // (The camera may have gone on since it was asked for.)
        if !rings::kept(key.0, key.1, key.2, self.eye) {
            chunks.into_iter().for_each(|(_, cube, finished)| back(&cube, finished));
            return;
        }
        let kept = rings::band(key.0, key.1, key.2, self.eye, 2.0);
        // (Taken out of the columns meanwhile, and put back at the end.)
        let mut stored = self.columns.remove(&key).unwrap_or(Stored { first, count, chunks: HashMap::new() });
        // (A block built over a column, or a hole dug under it: it has more chunks than it had. Said when the chunks made again are shown.)
        if self.remade.is_empty() {
            (stored.first, stored.count) = (first, count);
        } else if !cache.changed(&version, key.0, reach_of_column(key)) {
            self.ranges.insert(key, (first, count));
            // (The chunks it has now and had not, those the change does not reach too, are waited for with the others. A tree that
            // becomes the land's own makes the columns under its crown as tall as it is, with chunks of nothing but air in them. Nobody
            // asked for those: each was a place with no chunk yet, and the coarser chunk it is in was drawn instead of the fine
            // ones, over the hole and as thick roots, until the camera moved.)
            let band = rings::band(key.0, key.1, key.2, self.eye, 1.0);
            for cy in (first.max(band.0)..=(first + count - 1).min(band.1)).filter(|cy| !(stored.first..stored.first + stored.count).contains(cy)) {
                self.remade.entry((key.0, key.1, cy, key.2)).or_insert(None);
            }
        }
        let mut again = Vec::new();
        for (cy, cube, finished) in chunks {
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
            let chunk = self.on_the_card(r, place, made, finished);
            if awaited.is_some() {
                // (Shown with the others made again, once all have come: `show_remade`.)
                self.remade.insert(place, Some(chunk));
            } else {
                stored.chunks.insert(cy, chunk);
            }
        }
        // (Those to be shown first at once, though the rest of the column may be waiting its turn.)
        let soon: Vec<i32> = again.extract_if(.., |cy| first_shown(&self.first, (key.0, key.1, *cy, key.2))).collect();
        if !soon.is_empty() {
            shared.queue.lock().unwrap().jobs.push(Job { key, wanted: soon, first: true, part: true });
            shared.wake.notify_one();
        }
        // (The camera moved while it was being made: the rest is asked for.)
        let mut lacks = stored.lacks(rings::band(key.0, key.1, key.2, self.eye, 1.0));
        lacks.extend(again);
        if !lacks.is_empty() && self.asked.insert(key) {
            let first = lacks.iter().any(|&cy| first_shown(&self.first, (key.0, key.1, cy, key.2)));
            shared.queue.lock().unwrap().jobs.push(Job { key, wanted: lacks, first, part: false });
            shared.wake.notify_one();
        }
        self.columns.insert(key, stored);
        self.changed.insert(key);
    }

    /// Puts what was made of a chunk on the graphics card.
    fn on_the_card(&mut self, r: &mut Renderer, place: Place, made: &Made, mut finished: Finished) -> Chunk {
        self.sent += 1;
        // (Room for its octree, made if need be by letting go of the parked chunks furthest away.)
        let mut room = finished.rays.as_ref().map(|tree| self.space.take(tree.len() as u32));
        if room == Some(None) {
            release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, 0);
            room = finished.rays.as_ref().map(|tree| self.space.take(tree.len() as u32));
        }
        let (voxels, nodes, late) = match finished.rays.take() {
            None => (if matches!(made.voxels, Voxels::Solid) { SOLID } else { EMPTY }, 0, None),
            Some(tree) => match room.flatten() {
                Some(at) => {
                    r.write_nodes(at, &tree);
                    (at, tree.len() as u32, None)
                }
                None => {
                    self.late.insert(place);
                    (EMPTY, 0, Some(tree))
                }
            },
        };
        let mesh = r.upload(&mut finished.mesh);
        if mesh.as_ref().is_some_and(ChunkMesh::waiting) {
            self.meshing.push(place);
        }
        Chunk { mesh, voxels, nodes, late }
    }

    /// Lets go of the chunks made again that will not come, and asks for those that nobody is making.
    fn still_awaited(&mut self) {
        let Streamer { columns, remade, ranges, gone, asked, shared, eye, first, .. } = self;
        // Of the chunks made again, one that will not come is no
        // longer waited for: its column is gone, or has no such chunk
        // now, or the camera has left it behind. (One the column has
        // no more, shown: a piece of a cut tree has left the column,
        // falling.rs, which is lower now. It goes when the others are
        // shown. Waited for, as it was, it never came, and
        // nothing made again was ever shown.)
        remade.retain(|&(l, cx, cy, cz), come| {
            let key = (l, cx, cz);
            let Some(stored) = columns.get(&key) else {
                gone.extend(come.take());
                return false;
            };
            let band = rings::band(l, cx, cz, *eye, 2.0);
            let has = ranges.get(&key).is_none_or(|&(first, count)| (first..first + count).contains(&cy));
            let stays = has && (stored.chunks.contains_key(&cy) || (band.0..=band.1).contains(&cy));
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
            shared.queue.lock().unwrap().jobs.extend(wanted.into_iter().map(|(key, wanted)| Job { key, first: wanted.iter().any(|&cy| first_shown(first, (key.0, key.1, cy, key.2))), wanted, part: false }));
            shared.wake.notify_all();
        }
    }

    /// The chunks whose surface the graphics card has made since: they are there now.
    fn surfaces(&mut self, r: &mut Renderer) {
        let Streamer { meshing, columns, parked, parked_bytes, changed, remade, .. } = self;
        meshing.retain(|&(l, cx, cy, cz)| {
            if let Some(Some(chunk)) = remade.get_mut(&(l, cx, cy, cz)) {
                // (One made again after a change by hand, not shown yet.)
                let Some(mesh) = chunk.mesh.as_mut().filter(|mesh| mesh.waiting()) else { return false };
                r.surface(mesh);
                mesh.waiting()
            } else if let Some(chunk) = columns.get_mut(&(l, cx, cz)).and_then(|column| column.chunks.get_mut(&cy)) {
                let Some(mesh) = chunk.mesh.as_mut().filter(|mesh| mesh.waiting()) else { return false };
                if r.surface(mesh) {
                    changed.insert((l, cx, cz));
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
    }

    /// Shows the chunks made again after a change by hand, once they have all come.
    fn show_remade(&mut self) {
        let Streamer { columns, changed, remade, ranges, gone, held, first, first_waits, firsts, .. } = self;
        let whole = |come: &Option<Chunk>| come.as_ref().is_some_and(|chunk| !chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting));
        // Those round where the change was made are, though the others are not: they are shown (`first`).
        if *first_waits && *held == 0 && remade.iter().filter(|(place, _)| first_shown(first, **place)).all(|(_, come)| whole(come)) {
            let come: Vec<_> = remade.extract_if(|place, _| first_shown(first, *place)).collect();
            take_places(come, columns, changed, gone);
            // (What a column no longer reaches up to is air until all of it is shown.)
            for (&(l, cx, cz), &(from, count)) in ranges.iter() {
                let Some(stored) = columns.get_mut(&(l, cx, cz)) else { continue };
                for (_, chunk) in stored.chunks.iter_mut().filter(|(cy, _)| !(from..from + count).contains(cy) && first_shown(first, (l, cx, **cy, cz))) {
                    gone.push(std::mem::replace(chunk, Chunk { mesh: None, voxels: EMPTY, nodes: 0, late: None }));
                    changed.insert((l, cx, cz));
                }
            }
            *firsts = (firsts.0 + 1, first.map(|(ring, lo, hi)| (lo, hi, mesh::meshed(ring))));
            *first_waits = false;
        }
        // The chunks made again are all there, surfaces and all: each takes its place, in this one frame.
        if *held == 0 && !remade.is_empty() && remade.values().all(whole) {
            take_places(remade.drain(), columns, changed, gone);
            for (key, (first, count)) in ranges.drain() {
                if let Some(stored) = columns.get_mut(&key) {
                    (stored.first, stored.count) = (first, count);
                    let out: Vec<i32> = stored.chunks.keys().copied().filter(|cy| !(first..first + count).contains(cy)).collect();
                    gone.extend(out.into_iter().filter_map(|cy| stored.chunks.remove(&cy)));
                    changed.insert(key);
                }
            }
        }
        if remade.is_empty() && *held == 0 {
            (*first, *first_waits, firsts.1) = (None, false, None);
        }
    }

    /// A change by hand has been made (`edits::add`, before this). The
    /// chunks it reaches are asked for again, at every level, and so
    /// are those next after them along each axis, whose meshes join
    /// theirs: the threads that make the land write them, and each
    /// takes the place of the one shown when it comes. Nothing is
    /// worked out here.
    pub fn edited(&mut self, edit: &Edit) {
        self.first_waits |= self.first.is_some();
        let (lo, hi) = edit.bounds();
        self.again(edit, false, &|l| {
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
    /// as the edit, and the chunks the tree is in; `handed` if it is whole: `Change`.)
    pub fn again(&mut self, edit: &Edit, handed: bool, chunks: &dyn Fn(usize) -> Vec<[i32; 3]>) {
        for cache in [&self.shared.cache, &self.shared.wooded] {
            cache.edits.write().unwrap().push(Change { edit: *edit, handed });
        }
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
                }
                if let Some(stored) = self.columns.get(&(l, cx, cz)) {
                    // (Of a column that is shown, at the heights its ring shows, as `pump` waits for them: a chunk it has not yet may
                    // hold the bottom of a hole. All a tall tree is in was asked for, and the ring with cells of 1 cm shows 7 m
                    // of its height: of 4316 chunks for an oak 1748 were made for nothing.)
                    let band = rings::band(l, cx, cz, self.eye, 2.0);
                    reached.retain(|cy| stored.chunks.contains_key(cy) || (band.0..=band.1).contains(cy));
                    for &cy in &reached {
                        self.gone.extend(self.remade.insert((l, cx, cy, cz), None).flatten());
                    }
                    // (Asked for even if that is none of them: it may have more chunks than it had, for when the camera is higher.)
                    self.ranges.remove(&(l, cx, cz));
                    self.asked.insert((l, cx, cz));
                    let (soon, rest): (Vec<i32>, Vec<i32>) = reached.into_iter().partition(|&cy| first_shown(&self.first, (l, cx, cy, cz)));
                    if !soon.is_empty() {
                        queue.jobs.push(Job { key: (l, cx, cz), wanted: soon, first: true, part: true });
                    }
                    queue.jobs.push(Job { key: (l, cx, cz), wanted: rest, first: false, part: false });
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

    /// A change by hand is about to be made (`edited`, `again`): what
    /// is made again round it is to be shown before the rest of it.
    ///
    /// The first hole in a baked tree has all of the tree made again,
    /// and all was shown at once: 1.2 s after the click for an oak in
    /// a thick wood (x 16217 m, z -41 m, rings 22 chunks wide), 0.3 s
    /// this way. And with every hole dug before that was over, there was
    /// more to wait for: nine, three to a second, showed nothing for 3.8 to 4.7 s. What
    /// is outside the box is drawn as it was meanwhile, and what the
    /// land's old chunks had in it is drawn by falling.rs.
    ///
    /// Nothing is begun until `all_told`. (A tree is asked for after
    /// the hole in it: what was begun between the two was made without
    /// it, and made again after all the rest, 330 ms later.)
    pub fn first(&mut self, edit: &Edit) {
        self.shared.queue.lock().unwrap().paused = true;
        let far = (edit.at.as_dvec3() - self.eye).length();
        // (The ring that shows it, and the next: a coarser one stands in, or the camera goes back.)
        let ring = ((0..self.rings).find(|&l| far <= rings::reach_cm(l)).unwrap_or(self.rings - 1) + 1).min(self.rings - 1).max(self.first.map_or(0, |first| first.0));
        let (size, (lo, hi), out) = (rings::chunk_size(ring), edit.bounds(), mesh::meshed(ring));
        let (lo, hi) = self.first.map_or((lo - out, hi + out), |(_, a, b)| (a.min(lo - out), b.max(hi + out)));
        let (lo, hi) = (lo.div_euclid(IVec3::splat(size)) * size, (hi + size - 1).div_euclid(IVec3::splat(size)) * size);
        // (Holes far apart: the later one with the rest.)
        if self.first.is_none() || (hi - lo).max_element() <= 6 * size {
            self.first = Some((ring, lo, hi));
        }
    }

    /// All that the change has made again has been asked for: it is begun, each column once.
    pub fn all_told(&mut self) {
        let mut queue = self.shared.queue.lock().unwrap();
        let mut found: HashMap<(Key, bool, bool), Vec<i32>> = HashMap::new();
        for job in queue.jobs.drain(..) {
            found.entry((job.key, job.first, job.part)).or_default().extend(job.wanted);
        }
        queue.jobs.extend(found.into_iter().map(|((key, first, part), mut wanted)| {
            wanted.sort_unstable();
            wanted.dedup();
            Job { key, wanted, first, part }
        }));
        queue.paused = false;
        drop(queue);
        self.shared.wake.notify_all();
    }

    /// Whether some of what is to be shown first is still to come.
    pub fn first_waits(&self) -> bool {
        self.first_waits
    }

    /// How many times what is to be shown first was, and the box it is shown in while the rest is not.
    pub fn firsts(&self) -> (u64, Option<(IVec3, IVec3, i32)>) {
        self.firsts
    }

    /// What is made again is not shown until `release` (`held`).
    pub fn hold(&mut self) {
        self.held += 1;
    }

    pub fn release(&mut self) {
        self.held -= 1;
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
            let place = (l, chunk.x, chunk.y, chunk.z);
            let there = self.shared.cache.cubes.lock().unwrap().get(&place).cloned();
            // (One that is shown and that the cache has forgotten, `Cache::trim`: made again. A coarser ring's would put a hole some cm off where it is aimed.)
            let shown = || self.columns.get(&(l, chunk.x, chunk.z)).is_some_and(|stored| stored.chunks.contains_key(&chunk.y));
            let cube = there.or_else(|| shown().then(|| self.shared.cache.made(&column, place)).flatten())?;
            let in_chunk = ((p - chunk.as_dvec3() * size) / rings::cell(l) as f64).as_vec3();
            Some(cube.made.get()?.voxels.distance(in_chunk) * rings::cell(l) as f32)
        })
    }

    /// Begins again with nothing loaded: a new game, or another scene.
    /// What was loaded goes off the graphics card at the next `pump`.
    /// (It was dropped here alone, and the room of its meshes was never
    /// given back: 55 MB more for each new game at the start.)
    pub fn begin_again(&mut self) {
        let new = Streamer::new(self.rings, self.shared.cache.room, self.parked_room);
        let mut old = std::mem::replace(self, new);
        // (The room in the list of octrees too is as it was, until they are let go of.)
        std::mem::swap(&mut self.space, &mut old.space);
        let shown = old.columns.0.iter_mut().flat_map(|ring| ring.drain()).flat_map(|(_, stored)| stored.chunks.into_values());
        self.gone.extend(shown.chain(old.parked.drain().map(|(_, chunk)| chunk)).chain(old.remade.drain().filter_map(|(_, chunk)| chunk)).chain(old.gone.drain(..)));
    }

    /// The rings have been made wider or narrower (`rings::set`), with the world loaded: what they still show
    /// stays as it is, and what they now lack is asked for. Only the octrees' place on the graphics card
    /// changes size, and each chunk's is moved to the new one, one after the other.
    pub fn refit(&mut self, r: &mut Renderer) {
        self.width = rings::window_width();
        (self.last, self.stale) = ([DVec3::INFINITY; RINGS], [true; RINGS]);
        // (Kept the two chunks past the rings as at a walk, what 22 chunks wide left of itself was more than there is room for at 16:
        // 171 octrees were left out. And nothing is asked for if nothing has been yet: the baked trees may still be in the making.)
        if self.windows[0] != IVec3::MAX {
            self.follow(self.eye, 1.0);
        }
        for chunk in self.gone.drain(..) {
            let_go(chunk, &mut self.space, r);
        }
        // (What they had grown to was for the rings as they were.)
        GROWN.store(0, std::sync::atomic::Ordering::Relaxed);
        let takes = |chunk: &Chunk| chunk.nodes as u64;
        let shown: u64 = self.columns.values().flat_map(|column| column.chunks.values()).chain(self.remade.values().flatten()).map(takes).sum();
        if shown + self.parked.values().map(takes).sum::<u64>() > nodes() {
            release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, 0);
        }
        if shown > nodes() {
            GROWN.store(with_some_left(shown).min(r.most_nodes()), std::sync::atomic::Ordering::Relaxed);
        }
        self.pack(r);
    }

    /// Gives the chunks shown that have no room for their octrees that
    /// room: what others have given back, or else more of it on the
    /// graphics card. Before the frame is drawn: a chunk without its
    /// octree lets the sun through.
    ///
    /// (An octree that found no room was left out, for good. In a thick
    /// wood with rings 32 chunks wide, x 16216 m, z -218 m, the land
    /// takes 256.0 M numbers of the 257 M: a hole in an oak there had
    /// its 7292 chunks made again while those they were to replace still
    /// had their room, 2363 of them were left out, and the wood stood in
    /// the sun from then on.)
    ///
    /// Those made again wait until they are shown: the room of the
    /// chunks they replace is theirs then.
    fn fit(&mut self, r: &mut Renderer) {
        loop {
            let lacks = self.give_room(r);
            if lacks == 0 {
                return;
            }
            // (By their bytes: a parked chunk of nothing but air has none, and is not let go of for room.)
            if self.parked_bytes > 0 {
                release(&mut self.parked, &mut self.parked_bytes, &mut self.space, r, self.eye, 0);
                continue;
            }
            // More room: all that is free next to each other, and a sixteenth more than is needed (not again for the next chunk).
            let (free, before) = (self.space.free.iter().map(|run| run.1 as u64).sum::<u64>(), nodes());
            let room = with_some_left(before - free + lacks).clamp(before, r.most_nodes().max(before));
            // (If the graphics card can bind no more, or has not the memory: they wait for what others give back, and more is asked for again in a while.)
            if room == before && free < lacks || self.refused.is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
                return;
            }
            let grown = GROWN.swap(room, std::sync::atomic::Ordering::Relaxed);
            if !r.has_more_room() {
                GROWN.store(grown, std::sync::atomic::Ordering::Relaxed);
                self.refused = Some(Instant::now());
                return;
            }
            self.stale = [true; RINGS];
            self.pack(r);
        }
    }

    /// Gives the chunks shown that wait for it what room there is, and says how much more they need (numbers of octrees).
    fn give_room(&mut self, r: &mut Renderer) -> u64 {
        let mut lacks = 0;
        let Streamer { late, columns, remade, parked, space, changed, .. } = self;
        late.retain(|place| {
            let &(l, cx, cy, cz) = place;
            let shown = columns.get_mut(&(l, cx, cz)).and_then(|column| column.chunks.get_mut(&cy));
            let Some(chunk) = shown.filter(|chunk| chunk.late.is_some()) else {
                return remade.get(place).and_then(Option::as_ref).or(parked.get(place)).is_some_and(|chunk| chunk.late.is_some());
            };
            let len = chunk.late.as_ref().unwrap().len() as u32;
            let Some(at) = space.take(len) else {
                lacks += len as u64;
                return true;
            };
            r.write_nodes(at, &chunk.late.take().unwrap());
            (chunk.voxels, chunk.nodes) = (at, len);
            changed.insert((l, cx, cz));
            false
        });
        lacks
    }

    /// How many chunks have no octree on the graphics card for want of room there: they stop no ray.
    pub fn left_out(&self) -> usize {
        self.lost + self.late.len()
    }

    /// Room for the octrees anew, as much as `nodes` says, with all there are next to each other from its start.
    fn pack(&mut self, r: &mut Renderer) {
        let room = nodes() as u32;
        let Streamer { columns, parked, remade, .. } = self;
        let mut all: Vec<&mut Chunk> = columns.values_mut().flat_map(|column| column.chunks.values_mut()).chain(parked.values_mut()).chain(remade.values_mut().flatten()).filter(|chunk| chunk.nodes > 0).collect();
        all.sort_unstable_by_key(|chunk| chunk.voxels);
        let (mut at, mut moved) = (0, Vec::<(u32, u32, u32)>::new());
        for chunk in all {
            if at + chunk.nodes > room {
                (chunk.voxels, chunk.nodes) = (EMPTY, 0);
                self.lost += 1;
                continue;
            }
            // (Those that were next to each other go in one piece.)
            match moved.last_mut().filter(|(from, _, count)| from + count == chunk.voxels) {
                Some(piece) => piece.2 += chunk.nodes,
                None => moved.push((chunk.voxels, at, chunk.nodes)),
            }
            chunk.voxels = at;
            at += chunk.nodes;
        }
        self.space = Space { free: vec![(at, room - at)] };
        r.refit(&moved);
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
    /// more of them, and the title screen's bar, which goes by this,
    /// went back each time: 97 times in one load of a wood of 100, from
    /// as far as 0.29 of its length. Now never, in a load of a wood of 25
    /// where it had gone back 109 times.)
    pub fn outstanding(&self) -> usize {
        let meshing: HashSet<Key> = self.meshing.iter().map(|&(l, cx, _, cz)| (l, cx, cz)).collect();
        self.asked.len() + meshing.iter().filter(|key| !self.asked.contains(key)).count()
    }

    /// Brings the rings' grids up to date, and sends what has changed.
    /// A ring's grid says, for every chunk of its window, y first, then
    /// x, then z: where its octree is among the nodes, or `EMPTY`,
    /// `SOLID`, `MISSING`. With it `there` says the same of each column
    /// for `mark`.
    ///
    /// The places of a column are next to each other, and only those of
    /// the columns that have changed are written; all of a ring's, when
    /// its window has moved. (A ring was made again whole, 85 000 places
    /// in windows 44 chunks wide, for each chunk that came: 1.75 ms a
    /// frame at a run of 7.2 m/s, for 0.25 ms.)
    ///
    /// Gives the columns that have changed in windows that have not
    /// moved, in order: the ring, and which column of its window.
    fn grids(&mut self, r: &mut Renderer) -> Vec<(usize, usize)> {
        let Streamer { width, windows, columns, changed, stale, grids, there, .. } = self;
        let width = *width;
        let cells = (width * width * width) as usize;
        for l in (0..RINGS).filter(|&l| stale[l]) {
            grids[l].clear();
            grids[l].resize(cells, MISSING);
            there[l].clear();
            there[l].resize((width * width) as usize, There::default());
        }
        // Writes the places of a column, as none if it is not loaded: which column of its ring's window it is, if it is in it.
        let mut write = |(l, cx, cz): Key, column: Option<&Stored>| {
            let (at, low) = (in_window(windows, width, l, cx, cz)?, windows[l].y);
            let grid = &mut grids[l][at * width as usize..][..width as usize];
            grid.fill(MISSING);
            let mut here = There::default();
            if let Some(column) = column {
                // Under the lowest chunk the surface passes through, the column is solid; over the highest, empty.
                // (Between them, a chunk that is not loaded: not at a height the ring shows, or not yet come.)
                for y in 0..width {
                    let up = low + y - column.first;
                    if up < 0 || up >= column.count {
                        grid[y as usize] = if up < 0 { SOLID } else { EMPTY };
                        here.all |= 1 << y;
                    }
                }
                for (&cy, chunk) in &column.chunks {
                    // (One whose surface the graphics card has still to make is not there yet.)
                    if (0..width).contains(&(cy - low)) && !chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting) {
                        grid[(cy - low) as usize] = chunk.voxels;
                        here.all |= 1 << (cy - low);
                        here.mesh |= (chunk.mesh.is_some() as Heights) << (cy - low);
                    }
                }
            }
            there[l][at] = here;
            Some(at)
        };
        if stale.contains(&true) {
            for (key, column) in columns.iter().filter(|(key, _)| stale[key.0]) {
                write(key, Some(column));
            }
        }
        let mut written: Vec<(usize, usize)> = changed.drain().filter(|key| !stale[key.0]).filter_map(|key| Some((key.0, write(key, columns.get(&key))?))).collect();
        written.sort_unstable();
        for &(l, at) in &written {
            let start = at * width as usize;
            r.write_grid(l * cells + start, &grids[l][start..start + width as usize]);
        }
        for l in 0..RINGS {
            if std::mem::take(&mut stale[l]) {
                r.write_grid(l * cells, &grids[l]);
            }
        }
        written
    }

    /// Brings the chunks to draw up to date: the windows of the rings
    /// `moved` have, and the columns `changed` (`grids`).
    ///
    /// Of 8700 chunks drawn at the start a few change in a frame, and
    /// only those are looked up: a ring is gone through if it changed or
    /// the one before it did, or the chunks drawn of it have (`marks`),
    /// and a column of it that is as it was keeps what it had. (All were
    /// looked up, each frame: 1.7 ms at a run, for 0.3.)
    fn mark(&mut self, moved: [bool; RINGS], changed: &[(usize, usize)]) {
        let Streamer { windows, width, there, marks, open, drawn, columns, .. } = self;
        let width = *width;
        let Some(coarsest) = (0..RINGS).rev().find(|&l| moved[l] || changed.iter().any(|changed| changed.0 == l)) else { return };
        let first = (coarsest + 1).min(RINGS - 1);
        let of = |l: usize| changed.partition_point(|changed| changed.0 < l)..changed.partition_point(|changed| changed.0 <= l);
        let now = self::marks(windows, width, there, first, moved, std::array::from_fn(|l| moved[l] || !of(l).is_empty()), open);
        for (l, now) in now.into_iter().enumerate().take(first + 1) {
            let Some(now) = now else { continue };
            let of_ring = changed.partition_point(|changed| changed.0 < l)..changed.partition_point(|changed| changed.0 <= l);
            if !moved[l] && of_ring.is_empty() && now == marks[l] {
                continue;
            }
            let window = windows[l];
            let mut changed = changed[of_ring].iter().map(|changed| changed.1).peekable();
            let mut before = std::mem::take(&mut drawn[l]).into_iter().peekable();
            for (i, &(shown, behind)) in now.iter().enumerate() {
                let same = changed.next_if_eq(&i).is_none() && !moved[l] && marks[l][i] == (shown, behind);
                while let Some(draw) = before.next_if(|d| !moved[l] && (d.chunk.x - window.x + width * (d.chunk.z - window.z)) as usize == i) {
                    if same {
                        drawn[l].push(draw);
                    }
                }
                if same || shown | behind == 0 {
                    continue;
                }
                let chunk = window + IVec3::new(i as i32 % width, 0, i as i32 / width);
                let (chunks, mut left) = (&columns.0[l][&(chunk.x, chunk.z)].chunks, shown | behind);
                while left != 0 {
                    let y = left.trailing_zeros();
                    left &= left - 1;
                    let chunk = chunk + IVec3::Y * y as i32;
                    let mesh = chunks[&chunk.y].mesh.clone().expect("a chunk drawn has a mesh");
                    drawn[l].push(Draw { ring: l, chunk, under: behind >> y & 1 == 1, mesh });
                }
            }
            marks[l] = now;
        }
    }

    /// Of each chunk drawn where finer ones should be, which have not all
    /// arrived (`mark`): by how many rings it is too coarse for the nearest
    /// point of it.
    pub fn too_coarse(&self) -> Vec<usize> {
        let off = |d: &Draw| {
            let size = rings::chunk_size(d.ring) as f64;
            let lo = (d.chunk.as_dvec3() * size - self.eye).as_vec3();
            lo.max(-(lo + size as f32)).max(glam::Vec3::ZERO).length()
        };
        let finest = |d: &Draw| (0..d.ring).find(|&l| off(d) < rings::reach_cm(l) as f32);
        self.drawn.iter().flatten().filter(|d| !d.under).filter_map(|d| Some(d.ring - finest(d)?)).collect()
    }

    /// What is loaded of ring `l`: its chunks with a mesh, their triangles and bytes, and the numbers of its octrees.
    pub fn of_ring(&self, l: usize) -> Cost {
        let mut cost = Cost { chunks: 0, triangles: 0, bytes: 0, nodes: 0 };
        for chunk in self.columns.0[l].values().flat_map(|column| column.chunks.values()) {
            cost.nodes += chunk.nodes as u64;
            if let Some(mesh) = &chunk.mesh {
                cost.chunks += 1;
                cost.triangles += mesh.indices() as usize / 3;
                cost.bytes += mesh.bytes();
            }
        }
        cost
    }

    /// How much is loaded: columns, chunks with a mesh, their triangles,
    /// and the bytes all of it takes on the graphics card.
    pub fn loaded(&self) -> (usize, usize, usize, u64) {
        let meshes = || self.columns.values().flat_map(|s| s.chunks.values()).filter_map(|c| c.mesh.as_ref());
        let nodes: u64 = self.columns.values().flat_map(|s| s.chunks.values()).map(|c| c.nodes as u64).sum();
        (self.columns.len(), meshes().count(), meshes().map(|m| m.indices() as usize / 3).sum(), meshes().map(|m| m.bytes()).sum::<u64>() + nodes * 4)
    }
}

/// What a ring costs (`Streamer::of_ring`).
pub struct Cost {
    pub chunks: usize,
    pub triangles: usize,
    /// Of its surfaces, on the graphics card.
    pub bytes: u64,
    /// Of its octrees, there.
    pub nodes: u64,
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

    /// Inside a ring the cubes halfway out are idle; those round the
    /// camera, which finer rings are made from, and those at the ring's
    /// edge, which new ones are made next to, are not.
    #[test]
    fn what_is_about_to_be_read_is_not_idle() {
        let l = RINGS - 1;
        let (size, inner, edge) = (rings::chunk_size(l) as f64, read_within(l), rings::reach_cm(l));
        let at = |far: f64| idle(&(l, (far / size).floor() as i32, 0, 0), DVec3::ZERO, inner);
        assert!(inner < edge && at(0.5 * inner) <= 0.0 && at(inner + size) <= 0.0 && at(edge - size) <= 0.0 && at(edge + size) <= 0.0);
        assert!(edge - inner < 8.0 * size || at(0.5 * (inner + edge)) > 0.0);
    }

    /// A thread that waits for a column's land, to make the column again, holds none of the others up.
    #[test]
    fn one_who_waits_for_a_land_does_not_hold_the_columns() {
        let cache = Cache::new(usize::MAX, false);
        let key = (5, 0, 0);
        let column = cache.column(key);
        let held = column.land.lock().unwrap();
        std::thread::scope(|threads| {
            let making = threads.spawn(|| cache.make(key));
            std::thread::sleep(std::time::Duration::from_millis(200));
            let free = cache.columns.try_lock().is_ok();
            assert!(!making.is_finished(), "it did not wait for the land");
            drop(held);
            assert!(free);
        });
    }

    /// `marks`, a column at a time, says what is said of one chunk at a
    /// time by going up and down the tree: a chunk is drawn if all the
    /// cubes it is in are cut or not there, and it is not cut; and
    /// behind its eight if it is, and one of those round it is not.
    #[test]
    fn a_column_of_marks_is_what_each_chunk_s_would_be() {
        const WIDTH: i32 = 14;
        let mut seed = 1u32;
        let mut one_in = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % n == 0
        };
        let (mut drawn, mut behind) = (0, 0);
        for eye in [DVec3::new(-9200.0, 1800.0, 46100.0), DVec3::new(123456.0, -777.0, -98765.0)] {
            let windows: [IVec3; RINGS] = std::array::from_fn(|l| rings::window(l, eye, WIDTH));
            let there: [Vec<There>; RINGS] = std::array::from_fn(|_| {
                let mut some = |n| (0..WIDTH).filter(|_| !one_in(n)).fold(0, |bits, y| bits | 1 << y);
                (0..WIDTH * WIDTH).map(|_| some(40)).collect::<Vec<Heights>>().into_iter().map(|all| There { all, mesh: all & all.rotate_left(3) }).collect()
            });
            let at = |l: usize, c: IVec3| in_window(&windows, WIDTH, l, c.x, c.z).filter(|_| (0..WIDTH).contains(&(c.y - windows[l].y))).map(|i| (i, c.y - windows[l].y));
            let is_there = |l, c| at(l, c).is_some_and(|(i, y)| there[l][i].all >> y & 1 == 1);
            let is_cut = |l: usize, c: IVec3| l > 0 && at(l, c).is_some() && (0..8).all(|n| is_there(l - 1, 2 * c + IVec3::new(n & 1, n >> 1 & 1, n >> 2)));
            let marks = marks(&windows, WIDTH, &there, RINGS - 1, [true; RINGS], [true; RINGS], &mut Default::default()).map(Option::unwrap);
            for l in 0..RINGS {
                for (i, y) in (0..(WIDTH * WIDTH) as usize).flat_map(|i| (0..WIDTH).map(move |y| (i, y))).filter(|&(i, y)| there[l][i].mesh >> y & 1 == 1) {
                    let cube = windows[l] + IVec3::new(i as i32 % WIDTH, y, i as i32 / WIDTH);
                    let reached = (l + 1..RINGS).all(|over| is_cut(over, cube >> (over - l) as i32) || !is_there(over, cube >> (over - l) as i32));
                    let round = (0..27).all(|n| is_cut(l, cube + IVec3::new(n % 3, n / 3 % 3, n / 9) - 1));
                    let said = (marks[l][i].0 >> y & 1 == 1, marks[l][i].1 >> y & 1 == 1);
                    assert_eq!(said, (reached && !is_cut(l, cube), reached && is_cut(l, cube) && !round), "ring {l}, {cube}");
                    (drawn, behind) = (drawn + said.0 as u32, behind + said.1 as u32);
                }
            }
        }
        assert!(drawn > 100 && behind > 100, "{drawn} {behind}");
    }

    #[test]
    fn room_taken_on_a_step_leaves_what_is_before_it_free() {
        let mut space = Space { free: vec![(0, 100)] };
        assert_eq!(space.take(8), Some(0));
        assert_eq!(space.take_on(40, 20), Some(20));
        assert_eq!(space.free, vec![(8, 12), (60, 40)]);
        assert_eq!(space.take_on(40, 20), Some(60));
        assert_eq!(space.take_on(4, 20), None);
        assert_eq!(space.take(12), Some(8));
        space.give(20, 40);
        space.give(0, 8);
        space.give(8, 12);
        space.give(60, 40);
        assert_eq!(space.free, vec![(0, 100)]);
    }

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
