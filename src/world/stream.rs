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

mod arriving;
mod cache;
mod remaking;
mod room;
mod shown;
mod threads;

use cache::*;
pub use room::*;
pub use shown::*;
use threads::*;

use crate::gpu::{Draw, mesh};
use crate::world::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

/// In the grid the rays read (`Streamer::grids`), in place of where a
/// chunk's octree is: a chunk with nothing in it, one that is solid all
/// through, and one that has not been loaded.
pub const EMPTY: u32 = u32::MAX;
pub const SOLID: u32 = u32::MAX - 1;
pub const MISSING: u32 = u32::MAX - 2;

/// A column of chunks: its ring, and which it is along x and z.
type Key = (usize, i32, i32);

/// A cube: its level, and which it is along x, y and z.
type Place = (usize, i32, i32, i32);

/// What is loaded of the world, on the graphics card and in the cache, and what has been asked for.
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
    /// Columns of the start that finer rings cover, seen from above: made last, and not waited for where that hides all of them (`outstanding`).
    /// (A sixth of all the columns, and nobody sees them before one walks away.)
    /// Each is one of these until it is there, surfaces and all: kept after that, going through them took a sixth of the frames of a run.
    behind: HashSet<Key>,
    /// Chunks to be taken off the graphics card at the next `pump`.
    gone: Vec<Chunk>,
    /// How many chunks were sent to the graphics card, and how many were found still on it.
    pub sent: usize,
    pub found: usize,
}

impl Streamer {
    /// With windows as wide as the rings need, and only the first `rings`
    /// rings loaded.
    /// The cache may hold `room` bytes, and the chunks kept on the graphics card when no ring shows them `parked_room`.
    pub fn new(rings: usize, room: usize, parked_room: u64) -> Streamer {
        let width = rings::window_width();
        let shared = Arc::new(Shared { queue: Mutex::new(Queue { jobs: Vec::new(), paused: false, eye: DVec3::ZERO, looks: glam::Vec3::Z, goes: DVec3::ZERO, quit: false }), wake: Condvar::new(), cache: Cache::new(room, false), wooded: Cache::new(room / 8, true) });
        let (send, done) = channel();
        // (One thread is left for drawing.)
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get() - 1).max(1) {
            let (shared, send) = (shared.clone(), send.clone());
            // (Named, so that a profiler tells them from the thread that draws.)
            std::thread::Builder::new().name("land".into()).spawn(move || work(shared, send)).expect("a thread to make the land");
        }
        // (No window yet: the first `set_camera` asks for everything.)
        Streamer { shared, done, width, rings, windows: [IVec3::MAX; RINGS], last: [DVec3::INFINITY; RINGS], eye: DVec3::ZERO, columns: Columns::default(), asked: HashSet::new(), space: Space { free: vec![(0, nodes() as u32)] }, changed: HashSet::new(), stale: [true; RINGS], meshing: Vec::new(), grids: Default::default(), there: Default::default(), marks: Default::default(), open: Default::default(), drawn: Default::default(), lost: 0, late: HashSet::new(), refused: None, parked: HashMap::new(), parked_bytes: 0, parked_room, remade: HashMap::new(), ranges: HashMap::new(), held: 0, first: None, first_waits: false, firsts: (0, None), behind: HashSet::new(), gone: Vec::new(), sent: 0, found: 0 }
    }

    /// Brings what is loaded to where the camera is: drops the columns no
    /// longer kept and asks for those now wanted.
    pub fn set_camera(&mut self, eye: DVec3, looks: glam::Vec3, dt: f32) {
        {
            let mut queue = self.shared.queue.lock().unwrap();
            queue.looks = looks;
            // (One who is put elsewhere at once goes nowhere.)
            let goes = (eye - self.eye) / dt.max(1e-3) as f64;
            let goes = if goes.length() > 100_000.0 { DVec3::ZERO } else { goes };
            queue.goes = queue.goes.lerp(goes, 0.3);
        }
        self.follow(eye, 2.0);
    }

    /// The same, keeping what is within `keep` chunks past the rings: two, or the one that is wanted.
    fn follow(&mut self, eye: DVec3, keep: f32) {
        let Streamer { shared, width, windows, last, columns, asked, changed, stale, rings: loaded, parked, parked_bytes, found, remade, gone, behind, .. } = self;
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
            let begins = last[l] == DVec3::INFINITY;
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
            // (One that waited behind finer rings and no longer lies behind them waits no more.)
            let covered = |x: i32, z: i32| l > 0 && (0..4).all(|n| rings::wanted(l - 1, 2 * x + (n & 1), 2 * z + (n >> 1), eye));
            behind.retain(|&(ring, x, z)| {
                let waits = ring != l || covered(x, z);
                if !waits {
                    changed.insert((ring, x, z));
                }
                waits
            });
            for job in queue.jobs.iter_mut().filter(|job| job.last && !behind.contains(&job.key)) {
                job.last = false;
            }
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
                    queue.jobs.push(Job { key: *key, wanted: lacks, first: false, last: false, part: false });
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
                            let mut stored = LoadedColumn { first, count, chunks: HashMap::new() };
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
                                    queue.jobs.push(Job { key: (l, x, z), wanted: lacks, first: false, last: false, part: false });
                                }
                                continue;
                            }
                        }
                        asked.insert((l, x, z));
                        // (At the start. Not where the surface of a ring is made from the land of a coarser one.)
                        let last = begins && mesh::coarser_most() == 0 && covered(x, z);
                        if last {
                            behind.insert((l, x, z));
                        }
                        queue.jobs.push(Job { key: (l, x, z), wanted: (wanted.0..=wanted.1).collect(), first: false, last, part: false });
                    }
                }
            }
        }
        drop(queue);
        shared.wake.notify_all();
        shared.cache.trim(eye, asked);
        shared.wooded.trim(eye, asked);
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
        let hidden = self.hidden(&meshing);
        self.asked.iter().chain(meshing.iter().filter(|key| !self.asked.contains(key))).filter(|key| !hidden.contains(key)).count()
    }

    /// The columns that wait (`behind`) under finer chunks that are all there already, or are such columns themselves.
    fn hidden(&self, meshing: &HashSet<Key>) -> HashSet<Key> {
        let mut behind: Vec<Key> = self.behind.iter().copied().collect();
        // (The finest rings first: each goes by those before it.)
        behind.sort_unstable();
        let mut hidden = HashSet::new();
        for (l, cx, cz) in behind {
            let all = (0..4).all(|n| {
                let finer = (l - 1, 2 * cx + (n & 1), 2 * cz + (n >> 1));
                // (All that the column has, high and low: what the finer ring does not reach is this one's to show.)
                hidden.contains(&finer) || !meshing.contains(&finer) && self.columns.get(&finer).is_some_and(|finer| finer.lacks((i32::MIN, i32::MAX)).is_empty())
            });
            if all {
                hidden.insert((l, cx, cz));
            }
        }
        hidden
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
