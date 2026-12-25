//! What has been made of the world and is kept in main memory: a cube for
//! each chunk, with its octree and what is made from it.

use super::*;
use crate::gpu::mesh::{self, Mesh};
use crate::world::edits::Edit;
use crate::world::land;
use crate::world::octree::Voxels;
use crate::world::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// A chunk as the land wrote it: its octree, whether it draws the
/// foliage in it (`land::Column::draws_foliage`), and its leaf cards
/// (`land::Column::cards`).
pub(super) struct MadeChunk {
    /// How many changes by hand it was written with (`Cache::changed`).
    pub(super) version: AtomicU64,
    pub(super) voxels: Voxels,
    /// The same as a surface is made from it, if it has anything of a
    /// baked tree: the land holds those for the rays alone
    /// (`land::Column::written`).
    pub(super) bare: Option<Voxels>,
    pub(super) leaves: bool,
    pub(super) cards: Vec<crate::trees::Card>,
}

/// What is made of a chunk for the graphics card: its mesh, and its
/// octree as the rays have it (`Tree::for_rays`), if it has one.
pub(super) struct Finished {
    /// How many changes by hand the chunks it is made from were written with.
    pub(super) version: AtomicU64,
    pub(super) mesh: Mesh,
    pub(super) rays: Option<Vec<u32>>,
}

/// A cube of the world at one level, a chunk: all that has been worked
/// out of it, each part made once by the first thread to want it. The
/// octree comes first: a neighbour's mesh joins it.
#[derive(Default)]
pub(super) struct Cube {
    pub(super) made: OnceLock<MadeChunk>,
    /// The cube as it was, if all that has reached it since is a baked tree that is now the land's own (`Change::handed`).
    was: Mutex<Option<Arc<Cube>>>,
    /// Its octree with no mass of foliage in it, for the meshes of finer rings (`mesh::bare`): none if it has none.
    pub(super) bare: OnceLock<Option<Voxels>>,
    /// Its mesh and its octree for the rays, while they are not on the
    /// graphics card: made and not yet sent, or come too late to be
    /// wanted. What is sent is not kept here too (`Streamer::pump`).
    pub(super) finished: Mutex<Option<Finished>>,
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
    pub(super) fn count(&self, cache: &Cache, bytes: usize) {
        let mut counted = self.counted.lock().unwrap();
        if !counted.1 {
            counted.0 += bytes;
            cache.bytes.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Counts `bytes` fewer.
    pub(super) fn discount(&self, cache: &Cache, bytes: usize) {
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
pub(super) struct CachedColumn {
    /// How many changes by hand its land was made with.
    pub(super) version: AtomicU64,
    pub(super) first: i32,
    pub(super) count: i32,
    pub(super) land: Mutex<Option<Arc<land::Column>>>,
}

/// How many chunks a column may have and be written at once, its land not kept.
const AT_ONCE: i32 = 3;

/// Every cube worked out and still kept, wherever the camera has been:
/// what the streamer asks for is taken from here if it is here, and made
/// and put here if not. Walking back the way one came, nothing is made
/// again. When it holds more than `room` bytes, the cubes furthest from
/// the camera, counted in cubes of their own level, are forgotten
/// (`Cache::trim`); they are made again if they are wanted again.
pub(super) struct Cache {
    pub(super) cubes: Mutex<HashMap<Place, Arc<Cube>>>,
    pub(super) columns: Mutex<HashMap<Key, Arc<CachedColumn>>>,
    /// Those of them whose land is kept (`let_go`), ring by ring.
    lands: Mutex<[HashSet<(i32, i32)>; RINGS]>,
    /// The columns being made, each held by the thread that makes it (`column`).
    making: Mutex<HashMap<Key, Arc<Mutex<()>>>>,
    /// The bytes its cubes take, and how many it may hold.
    pub(super) bytes: std::sync::atomic::AtomicUsize,
    pub(super) room: usize,
    /// The bytes it held when it was last trimmed.
    settled: std::sync::atomic::AtomicUsize,
    /// The rings it then forgot nothing inside of, as they were still loading (a bit each).
    left_alone: std::sync::atomic::AtomicUsize,
    /// How many cubes were asked for, and how many of them had to be made.
    pub(super) asked: std::sync::atomic::AtomicUsize,
    pub(super) made: std::sync::atomic::AtomicUsize,
    /// Every change made by hand since the program started, in order
    /// (`Streamer::edited`). What the cache holds is
    /// not gone through when a change is made: each thing says how
    /// many changes it was made with, and is made again by the first
    /// to want it after a later change has reached it (`changed`).
    pub(super) edits: RwLock<Vec<Change>>,
    /// Its land is written with a finer ring's plants, for that ring's surface (`land::Column::new_as`).
    pub(super) wooded: bool,
}

/// A change to the land since the program started.
#[derive(Clone, Copy)]
pub(super) struct Change {
    pub(super) edit: Edit,
    /// It is a baked tree that is now the land's own, whole
    /// (`Game::click`): the land's meshes have it from now on, and what
    /// its rays go through is as it was (`Cache::made`).
    pub(super) handed: bool,
}

/// The box a chunk's octree is written from (cm): its own, and a cell
/// further out, as far as a distance is told. `before`: the box its
/// mesh is made from, which is that and the chunks before it along
/// each axis, whose mesh it joins.
pub(super) fn reach((l, cx, cy, cz): Place, before: bool) -> (IVec3, IVec3) {
    let (c, size, cell) = (IVec3::new(cx, cy, cz), rings::chunk_size(l), if before { mesh::meshed(l) } else { rings::cell(l) });
    ((c - before as i32) * size - cell, (c + 1) * size + cell)
}

/// How far from the camera (cm) what the program asks for of what is
/// where is kept ready (`Streamer::distance`): all round one who walks.
/// (Where a click is aimed is asked as far as 60 m, and made if need be.)
const ASKED: f64 = 1000.0;

/// How far from the camera (cm) the cubes of ring `l` are read: where the program asks, and where a finer ring makes its surface from them.
pub(super) fn read_within(l: usize) -> f64 {
    (0..l).filter(|&m| m + mesh::coarser(m) == l).map(rings::reach_cm).fold(ASKED, f64::max)
}

/// How far the camera has to go (cm) before a cube is read, if it is one
/// its ring shows: until the cubes read round the camera (`inner`,
/// `read_within`) reach it, or the ring's edge, where new ones are made
/// next to it. Three chunks are left on each side: a ring reaches by
/// pairs of chunks, and loads one further than it shows.
pub(super) fn idle(&(l, cx, cy, cz): &Place, eye: DVec3, inner: f64) -> f64 {
    let size = rings::chunk_size(l) as f64;
    let far = ((DVec3::new(cx as f64, cy as f64, cz as f64) + 0.5) * size - eye).length();
    (far - inner).min(rings::reach_cm(l) - far) - 3.0 * size
}

/// Whether a chunk is of those shown first (`Streamer::first`).
pub(super) fn first_shown(first: &Option<(usize, IVec3, IVec3)>, (l, cx, cy, cz): Place) -> bool {
    first.is_some_and(|(ring, lo, hi)| {
        let (c, size) = (IVec3::new(cx, cy, cz), rings::chunk_size(l));
        l <= ring && (c * size).cmpge(lo).all() && ((c + 1) * size).cmple(hi).all()
    })
}

/// The same for a whole column.
pub(super) fn reach_of_column((l, cx, cz): Key) -> (IVec3, IVec3) {
    let ((lo, hi), far) = (reach((l, cx, 0, cz), false), i32::MAX / 2);
    (lo.with_y(-far), hi.with_y(far))
}

impl Cache {
    pub(super) fn new(room: usize, wooded: bool) -> Cache {
        Cache { cubes: Mutex::default(), columns: Mutex::default(), lands: Mutex::default(), making: Mutex::default(), bytes: 0.into(), room, settled: 0.into(), left_alone: 0.into(), asked: 0.into(), made: 0.into(), edits: RwLock::default(), wooded }
    }

    /// Whether a change by hand has reached the box from `lo` to `hi`,
    /// of level `l`, since the thing that was made with `version`
    /// changes. If none has, the thing is as good as made now, and
    /// says so from here on.
    pub(super) fn changed(&self, version: &AtomicU64, l: usize, (lo, hi): (IVec3, IVec3)) -> bool {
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
    pub(super) fn kept(&self, key: Key) -> Option<Arc<CachedColumn>> {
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
    pub(super) fn column(&self, key: Key) -> Arc<CachedColumn> {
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
    pub(super) fn make(&self, (l, cx, cz): Key) -> Arc<CachedColumn> {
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
                    let column = Arc::new(CachedColumn { version: version.into(), first, count, land: Mutex::new(Some(land.clone())) });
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
    fn land(&self, column: &CachedColumn, (l, cx, cz): Key) -> Arc<land::Column> {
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
    pub(super) fn let_go(&self, l: usize, eye: DVec3) {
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
    pub(super) fn made(&self, column: &CachedColumn, (l, cx, cy, cz): Place) -> Option<Arc<Cube>> {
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
            let made = MadeChunk { version: column.version.load(std::sync::atomic::Ordering::Relaxed).into(), voxels, bare, leaves: land.draws_foliage(), cards: land.cards(cy) };
            cube.count(self, made.bytes());
            made
        });
        Some(cube)
    }

    /// Writes a chunk of `column` without its masses of foliage too, if it was not (`Cube::bare`).
    pub(super) fn bare(&self, column: &CachedColumn, cube: &Cube, (l, cx, cy, cz): Place) {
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
    pub(super) fn trim(&self, eye: DVec3, asked: &HashSet<Key>) {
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

impl MadeChunk {
    pub(super) fn bytes(&self) -> usize {
        [Some(&self.voxels), self.bare.as_ref()].into_iter().flatten().filter_map(Voxels::tree).map(|tree| tree.0.len() * 4).sum::<usize>() + std::mem::size_of_val(&self.cards[..])
    }
}

impl Finished {
    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of_val(&self.mesh.verts[..]) + (self.mesh.idx.len() + self.mesh.cells.len()) * 4 + self.rays.as_ref().map_or(0, |rays| rays.len() * 4)
    }
}
