//! What is loaded of the world, and keeping it so as the camera moves: of
//! every ring, the columns of chunks it reaches into (`rings::wanted`), as
//! meshes to draw and as octrees for the rays.
//!
//! A chunk is its octree (octree.rs): the land is written into it, and its
//! mesh is made from it and from the octrees beside it. The octrees are
//! kept here, shared between the threads, and a copy is sent to the
//! graphics card for the rays.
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

use crate::gpu::{ChunkMesh, Draw, Renderer};
use crate::land;
use crate::mesh::{self, Mesh};
use crate::octree::{Tree, Voxels};
use crate::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// In the grid the rays read (`Streamer::grid`), in place of where a
/// chunk's octree is: a chunk with nothing in it, one that is solid all
/// through, and one that has not been loaded.
pub const EMPTY: u32 = u32::MAX;
pub const SOLID: u32 = u32::MAX - 1;
pub const MISSING: u32 = u32::MAX - 2;
/// How many numbers of octrees the graphics card has room for, all chunks together.
pub const NODES: u32 = 96 << 20;

/// A column of chunks: its ring, and which it is along x and z.
type Key = (usize, i32, i32);

/// A chunk as the land wrote it: its octree, whether it draws the
/// foliage in it (`land::Column::draws_foliage`), and its leaf cards
/// (`land::Column::cards`).
struct Made {
    voxels: Voxels,
    leaves: bool,
    cards: Vec<crate::trees::Card>,
}

/// A column's chunks, from chunk `first` up: those the surface may pass
/// through. Under them all is solid, over them empty. Each is written
/// when it is first wanted, by the land kept here for that; a column of
/// a few chunks is written at once and its land not kept (it is 68 KB
/// a column, and most columns are land two chunks high: kept for all,
/// walking among 25 trees took 1.65 GB of memory at most for 1.19).
struct Column {
    first: i32,
    chunks: Vec<OnceLock<Made>>,
    written: Option<land::Column>,
}

/// How many chunks a column may have and be written at once.
const AT_ONCE: usize = 3;

impl Column {
    /// Chunk `cy`, written now if it was not: none if the column has no such chunk.
    fn made(&self, cy: i32) -> Option<&Made> {
        let chunk = self.chunks.get(usize::try_from(cy - self.first).ok()?)?;
        Some(chunk.get_or_init(|| written(self.written.as_ref().expect("a column whose land is not kept is written whole"), cy)))
    }

    fn tree(&self, cy: i32) -> Option<&Tree> {
        self.made(cy)?.voxels.tree()
    }

    /// See `Voxels::distance`, in chunk `cy`. None if that chunk has not been written.
    fn distance(&self, cy: i32, p: glam::Vec3) -> Option<f32> {
        if cy < self.first {
            return Some(-1.0);
        }
        match self.chunks.get((cy - self.first) as usize) {
            None => Some(1.0),
            Some(chunk) => Some(chunk.get()?.voxels.distance(p)),
        }
    }
}

/// Chunk `cy` of a column, as the land writes it.
fn written(land: &land::Column, cy: i32) -> Made {
    Made { voxels: land.voxels(cy), leaves: land.draws_foliage(cy), cards: land.cards(cy) }
}

/// The columns, each begun once by the first thread to want it.
type Land = Mutex<HashMap<Key, Arc<OnceLock<Column>>>>;

fn column(land: &Land, (l, cx, cz): Key) -> Arc<OnceLock<Column>> {
    let slot = land.lock().unwrap().entry((l, cx, cz)).or_default().clone();
    slot.get_or_init(|| {
        let land = land::Column::new(l, cx, cz);
        let range = land.chunks();
        if range.clone().count() <= AT_ONCE {
            return Column { first: *range.start(), chunks: range.map(|cy| OnceLock::from(written(&land, cy))).collect(), written: None };
        }
        Column { first: *range.start(), chunks: range.map(|_| OnceLock::new()).collect(), written: Some(land) }
    });
    slot
}

/// What a thread makes of a column: of each chunk it was asked for, which
/// it is, its mesh, what the grid has for it if it has no octree (`EMPTY`
/// or `SOLID`), and its octree as the rays have it (`Tree::for_rays`).
struct Loaded {
    key: Key,
    /// The column's first chunk and how many it has.
    first: i32,
    count: i32,
    chunks: Vec<(i32, Mesh, u32, Option<Vec<u32>>)>,
}

/// The chunks of the column from `band.0` to `band.1` (`rings::band`), but for those from `have.0` to `have.1`, which are there already.
fn load(land: &Land, (l, cx, cz): Key, band: (i32, i32), have: (i32, i32)) -> Loaded {
    // The column, and those before it along x, along z and along both: a chunk's mesh joins theirs.
    let slots: [_; 4] = std::array::from_fn(|n| column(land, (l, cx - (n & 1) as i32, cz - (n >> 1) as i32)));
    let near = slots.each_ref().map(|slot| slot.get().unwrap());
    let (first, count) = (near[0].first, near[0].chunks.len() as i32);
    let chunks = (band.0.max(first)..=band.1.min(first + count - 1))
        .filter(|cy| !(have.0..=have.1).contains(cy))
        .map(|cy| {
            let made = near[0].made(cy).unwrap();
            let mesh = mesh::with_cards(&made.cards, mesh::mesh(std::array::from_fn(|n| near[(n & 1) | (n >> 2) << 1].tree(cy - (n >> 1 & 1) as i32)), made.leaves, l == 0));
            let (voxels, rays) = match &made.voxels {
                Voxels::Empty => (EMPTY, None),
                Voxels::Solid => (SOLID, None),
                Voxels::Tree(tree) => (0, Some(tree.for_rays())),
            };
            (cy, mesh, voxels, rays)
        })
        .collect();
    Loaded { key: (l, cx, cz), first, count, chunks }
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
    /// The chunks it has, from the lowest to the highest (they are next to one another): none, (1, 0).
    fn have(&self) -> (i32, i32) {
        (self.chunks.keys().copied().min().unwrap_or(1), self.chunks.keys().copied().max().unwrap_or(0))
    }

    /// Has it every chunk of the column from `band.0` to `band.1`?
    fn whole(&self, band: (i32, i32)) -> bool {
        (band.0.max(self.first)..=band.1.min(self.first + self.count - 1)).all(|cy| self.chunks.contains_key(&cy))
    }
}

/// The columns waiting to be made, and where the camera is.
struct Queue {
    /// Each with the chunks wanted of it (`rings::band`), and those that are there already (`Stored::have`).
    jobs: Vec<(Key, (i32, i32), (i32, i32))>,
    eye: DVec3,
    quit: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    land: Land,
}

/// A thread's work: the waiting column nearest the camera, again and again.
fn work(shared: Arc<Shared>, done: Sender<Loaded>) {
    loop {
        let (key, band, have) = {
            let mut queue = shared.queue.lock().unwrap();
            while queue.jobs.is_empty() && !queue.quit {
                queue = shared.wake.wait(queue).unwrap();
            }
            if queue.quit {
                return;
            }
            let far = |&((l, cx, cz), _, _): &(Key, (i32, i32), (i32, i32))| {
                let size = rings::chunk_size(l) as f64;
                ((cx as f64 + 0.5) * size - queue.eye.x).abs().max(((cz as f64 + 0.5) * size - queue.eye.z).abs())
            };
            let nearest = (0..queue.jobs.len()).min_by(|&a, &b| far(&queue.jobs[a]).total_cmp(&far(&queue.jobs[b]))).unwrap();
            queue.jobs.swap_remove(nearest)
        };
        if done.send(load(&shared.land, key, band, have)).is_err() {
            return;
        }
    }
}

/// The free room in the graphics card's list of octree nodes: runs of
/// (start, length), in order.
struct Space {
    free: Vec<(u32, u32)>,
}

impl Space {
    /// Room for `len` nodes, if there is a run that long.
    fn take(&mut self, len: u32) -> Option<u32> {
        let i = self.free.iter().position(|run| run.1 >= len)?;
        let start = self.free[i].0;
        self.free[i] = (start + len, self.free[i].1 - len);
        if self.free[i].1 == 0 {
            self.free.remove(i);
        }
        Some(start)
    }

    /// Gives back what `take` gave, joining it to the free runs it touches.
    fn give(&mut self, start: u32, len: u32) {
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
    /// The rings whose grid no longer says what is loaded.
    stale: [bool; RINGS],
    /// Octrees that found no room on the graphics card: their chunks cast no shadow.
    pub left_out: usize,
}

impl Streamer {
    /// How many numbers of octrees are on the graphics card.
    pub fn octree_numbers(&self) -> u32 {
        NODES - self.space.free.iter().map(|run| run.1).sum::<u32>()
    }

    /// With windows `width` chunks wide (`rings::width_for`), and only
    /// the first `rings` rings loaded.
    pub fn new(width: i32, rings: usize) -> Streamer {
        let shared = Arc::new(Shared { queue: Mutex::new(Queue { jobs: Vec::new(), eye: DVec3::ZERO, quit: false }), wake: Condvar::new(), land: Mutex::new(HashMap::new()) });
        let (send, done) = channel();
        // (One thread is left for drawing.)
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get() - 1).max(1) {
            let (shared, send) = (shared.clone(), send.clone());
            std::thread::spawn(move || work(shared, send));
        }
        // (No window yet: the first `set_camera` asks for everything.)
        Streamer { shared, done, width, rings, windows: [IVec3::MAX; RINGS], last: [(DVec3::INFINITY, 0.0); RINGS], eye: DVec3::ZERO, hand_over: 0.0, columns: HashMap::new(), asked: HashSet::new(), space: Space { free: vec![(0, NODES)] }, stale: [true; RINGS], left_out: 0 }
    }

    /// Brings what is loaded to where the camera is, for rings that hand
    /// over at `hand_over` of their cells: drops the columns no longer
    /// kept and asks for those now wanted.
    pub fn set_camera(&mut self, eye: DVec3, hand_over: f32) {
        let Streamer { shared, width, windows, last, columns, asked, space, stale, rings: loaded, .. } = self;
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
            columns.retain(|key, stored| {
                if !stays(key) {
                    stored.chunks.values().filter(|c| c.nodes > 0).for_each(|c| space.give(c.voxels, c.nodes));
                    stale[l] = true;
                }
                stays(key)
            });
            queue.jobs.retain(|(key, _, _)| stays(key) || !asked.remove(key));
            // Of each column, the chunks the ring can show from here: it
            // loses those that are no longer kept and is asked for those
            // now wanted that it has not.
            for (key, stored) in columns.iter_mut().filter(|(key, _)| key.0 == l) {
                let kept = rings::band(l, key.1, key.2, eye, hand_over, 2.0);
                stored.chunks.retain(|cy, chunk| {
                    let stays = (kept.0..=kept.1).contains(cy);
                    if !stays {
                        if chunk.nodes > 0 {
                            space.give(chunk.voxels, chunk.nodes);
                        }
                        stale[l] = true;
                    }
                    stays
                });
                let wanted = rings::band(l, key.1, key.2, eye, hand_over, 1.0);
                if !stored.whole(wanted) && asked.insert(*key) {
                    queue.jobs.push((*key, wanted, stored.have()));
                }
            }
            // (The octrees of the columns just before those kept stay too: their meshes join them.)
            shared.land.lock().unwrap().retain(|&(ring, cx, cz), _| ring != l || (0..4).any(|n| rings::kept(l, cx + (n & 1), cz + (n >> 1), eye, hand_over)));
            for z in window.z..window.z + *width {
                for x in window.x..window.x + *width {
                    if l < *loaded && rings::wanted(l, x, z, eye, hand_over) && !columns.contains_key(&(l, x, z)) && asked.insert((l, x, z)) {
                        queue.jobs.push(((l, x, z), rings::band(l, x, z, eye, hand_over, 1.0), (1, 0)));
                    }
                }
            }
        }
        drop(queue);
        shared.wake.notify_all();
    }

    /// Takes in the columns the threads have made, for at most `budget`,
    /// and sends the graphics card what has changed.
    pub fn pump(&mut self, r: &Renderer, budget: Duration) {
        let until = Instant::now() + budget;
        while Instant::now() < until
            && let Ok(Loaded { key, first, count, chunks }) = self.done.try_recv()
        {
            self.asked.remove(&key);
            // (The camera may have gone on since it was asked for.)
            if !rings::kept(key.0, key.1, key.2, self.eye, self.hand_over) {
                continue;
            }
            let kept = rings::band(key.0, key.1, key.2, self.eye, self.hand_over, 2.0);
            let stored = self.columns.entry(key).or_insert(Stored { first, count, chunks: HashMap::new() });
            for (cy, mesh, voxels, rays) in chunks {
                // (A chunk the camera has left behind since, or one that came twice.)
                if !(kept.0..=kept.1).contains(&cy) || stored.chunks.contains_key(&cy) {
                    continue;
                }
                let (voxels, nodes) = match rays {
                    None => (voxels, 0),
                    Some(tree) => match self.space.take(tree.len() as u32) {
                        Some(at) => {
                            r.write_nodes(at, &tree);
                            (at, tree.len() as u32)
                        }
                        None => {
                            self.left_out += 1;
                            (EMPTY, 0)
                        }
                    },
                };
                stored.chunks.insert(cy, Chunk { mesh: r.upload(&mesh), voxels, nodes });
            }
            // (The camera moved while it was being made: the rest is asked for.)
            let wanted = rings::band(key.0, key.1, key.2, self.eye, self.hand_over, 1.0);
            if !stored.whole(wanted) && self.asked.insert(key) {
                self.shared.queue.lock().unwrap().jobs.push((key, wanted, stored.have()));
                self.shared.wake.notify_one();
            }
            self.stale[key.0] = true;
        }
        for l in 0..RINGS {
            if std::mem::take(&mut self.stale[l]) {
                r.write_grid(l, &self.grid(l));
            }
        }
    }

    /// How far `p` (cm) is from the surface (cm), negative inside, by the
    /// finest ring that has that place: no further than a cell of it is
    /// told. None where no ring has it yet. This is how the program asks
    /// the octrees what is where.
    pub fn distance(&self, p: DVec3) -> Option<f32> {
        (0..RINGS).find_map(|l| {
            let size = rings::chunk_size(l) as f64;
            let chunk = (p / size).floor().as_ivec3();
            let slot = self.shared.land.lock().unwrap().get(&(l, chunk.x, chunk.z)).cloned()?;
            let in_chunk = ((p - chunk.as_dvec3() * size) / rings::cell(l) as f64).as_vec3();
            Some(slot.get()?.distance(chunk.y, in_chunk)? * rings::cell(l) as f32)
        })
    }

    /// The columns asked for and not yet there.
    pub fn outstanding(&self) -> usize {
        self.asked.len()
    }

    /// For every chunk of ring `l`'s window, x first, then z, then y:
    /// where its octree is among the nodes, or `EMPTY`, `SOLID`, `MISSING`.
    fn grid(&self, l: usize) -> Vec<u32> {
        let window = self.windows[l];
        let width = self.width;
        let mut grid = vec![MISSING; (width * width * width) as usize];
        for z in 0..width {
            for x in 0..width {
                let Some(column) = self.columns.get(&(l, window.x + x, window.z + z)) else { continue };
                for y in 0..width {
                    // Under the lowest chunk the surface passes through, the column is solid; over the highest, empty.
                    // (Between them, a chunk that is not loaded: not at a height the ring shows, or not yet come.)
                    let up = window.y + y - column.first;
                    let word = if up < 0 { SOLID } else if up >= column.count { EMPTY } else { column.chunks.get(&(window.y + y)).map_or(MISSING, |c| c.voxels) };
                    grid[(x + width * (z + width * y)) as usize] = word;
                }
            }
        }
        grid
    }

    /// Of a column that is not of the finest ring: are the four columns of
    /// the ring before that lie in it all there? (Those that ring does not
    /// reach do not count: it hands over before them.)
    fn covered(&self, (l, cx, cz): Key) -> bool {
        (0..4).all(|c| {
            let (x, z) = (cx * 2 + (c & 1), cz * 2 + (c >> 1));
            !rings::reached(l - 1, x, z, self.eye, self.hand_over) || self.columns.contains_key(&(l - 1, x, z))
        })
    }

    /// The meshes to draw. Where a ring has not all arrived, the next one
    /// is drawn in its place: a column whose four finer columns are not all
    /// there stands in for them, and those of them that are there wait.
    pub fn draws(&self) -> Vec<Draw<'_>> {
        let mut draws = Vec::new();
        for (&(l, cx, cz), stored) in &self.columns {
            let over = (l + 1, cx >> 1, cz >> 1);
            if l + 1 < RINGS && self.columns.contains_key(&over) && !self.covered(over) {
                continue;
            }
            let stands_in = l > 0 && !self.covered((l, cx, cz));
            for (&cy, chunk) in &stored.chunks {
                if let Some(mesh) = &chunk.mesh {
                    draws.push(Draw { ring: l, chunk: IVec3::new(cx, cy, cz), stands_in, mesh });
                }
            }
        }
        draws
    }

    /// How much is loaded: columns, chunks with a mesh, their triangles,
    /// and the bytes all of it takes on the graphics card.
    pub fn loaded(&self) -> (usize, usize, usize, u64) {
        let meshes = || self.columns.values().flat_map(|s| s.chunks.values()).filter_map(|c| c.mesh.as_ref());
        let nodes: u64 = self.columns.values().flat_map(|s| s.chunks.values()).map(|c| c.nodes as u64).sum();
        (self.columns.len(), meshes().count(), meshes().map(|m| m.indices as usize / 3).sum(), meshes().map(|m| m.bytes()).sum::<u64>() + nodes * 4)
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
