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

/// A column's chunks, from chunk `first` up: those the surface may pass
/// through. Under them all is solid, over them empty.
struct Column {
    first: i32,
    chunks: Vec<Voxels>,
    /// Which of its chunks draw the foliage in them (`land::Column::draws_foliage`).
    leaves: Vec<bool>,
    /// The leaf cards of each (`land::Column::cards`).
    cards: Vec<Vec<crate::trees::Card>>,
}

impl Column {
    fn tree(&self, cy: i32) -> Option<&Tree> {
        self.chunks.get(usize::try_from(cy - self.first).ok()?)?.tree()
    }

    /// See `Voxels::distance`, in chunk `cy`.
    fn distance(&self, cy: i32, p: glam::Vec3) -> f32 {
        if cy < self.first { -1.0 } else { self.chunks.get((cy - self.first) as usize).map_or(1.0, |voxels| voxels.distance(p)) }
    }
}

/// The columns' octrees, each made once by the first thread to want it.
type Land = Mutex<HashMap<Key, Arc<OnceLock<Column>>>>;

fn column(land: &Land, (l, cx, cz): Key) -> Arc<OnceLock<Column>> {
    let slot = land.lock().unwrap().entry((l, cx, cz)).or_default().clone();
    slot.get_or_init(|| {
        let written = land::Column::new(l, cx, cz);
        let range = written.chunks();
        Column { first: *range.start(), cards: range.clone().map(|cy| written.cards(cy)).collect(), leaves: range.clone().map(|cy| written.draws_foliage(cy)).collect(), chunks: range.map(|cy| written.voxels(cy)).collect() }
    });
    slot
}

/// What a thread makes of a column: its octrees, and the mesh of each of its chunks.
struct Loaded {
    key: Key,
    column: Arc<OnceLock<Column>>,
    meshes: Vec<Mesh>,
    /// Its octrees as the rays have them (`Tree::for_rays`).
    rays: Vec<Option<Vec<u32>>>,
}

fn load(land: &Land, (l, cx, cz): Key) -> Loaded {
    // The column, and those before it along x, along z and along both: a chunk's mesh joins theirs.
    let slots: [_; 4] = std::array::from_fn(|n| column(land, (l, cx - (n & 1) as i32, cz - (n >> 1) as i32)));
    let near = slots.each_ref().map(|slot| slot.get().unwrap());
    let meshes = (0..near[0].chunks.len() as i32).map(|up| mesh::with_cards(&near[0].cards[up as usize], mesh::mesh(std::array::from_fn(|n| near[(n & 1) | (n >> 2) << 1].tree(near[0].first + up - (n >> 1 & 1) as i32)), near[0].leaves[up as usize], l == 0))).collect();
    let rays = near[0].chunks.iter().map(|voxels| voxels.tree().map(Tree::for_rays)).collect();
    Loaded { key: (l, cx, cz), column: slots[0].clone(), meshes, rays }
}

/// A loaded chunk: its mesh if it has one, and its voxels as the grid has
/// them, with how many nodes its octree takes.
struct Chunk {
    mesh: Option<ChunkMesh>,
    voxels: u32,
    nodes: u32,
}

struct Stored {
    first: i32,
    chunks: Vec<Chunk>,
}

/// The columns waiting to be made, and where the camera is.
struct Queue {
    jobs: Vec<Key>,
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
        let key = {
            let mut queue = shared.queue.lock().unwrap();
            while queue.jobs.is_empty() && !queue.quit {
                queue = shared.wake.wait(queue).unwrap();
            }
            if queue.quit {
                return;
            }
            let far = |&(l, cx, cz): &Key| {
                let size = rings::chunk_size(l) as f64;
                ((cx as f64 + 0.5) * size - queue.eye.x).abs().max(((cz as f64 + 0.5) * size - queue.eye.z).abs())
            };
            let nearest = (0..queue.jobs.len()).min_by(|&a, &b| far(&queue.jobs[a]).total_cmp(&far(&queue.jobs[b]))).unwrap();
            queue.jobs.swap_remove(nearest)
        };
        if done.send(load(&shared.land, key)).is_err() {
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
            let moved = (eye - last[l].0).with_y(0.0).length() >= rings::chunk_size(l) as f64 / 8.0;
            if !moved && last[l].1 == hand_over {
                continue;
            }
            last[l] = (eye, hand_over);
            let stays = |&(ring, cx, cz): &Key| ring != l || rings::kept(l, cx, cz, eye, hand_over);
            columns.retain(|key, stored| {
                if !stays(key) {
                    stored.chunks.iter().filter(|c| c.nodes > 0).for_each(|c| space.give(c.voxels, c.nodes));
                    stale[l] = true;
                }
                stays(key)
            });
            queue.jobs.retain(|key| stays(key) || !asked.remove(key));
            // (The octrees of the columns just before those kept stay too: their meshes join them.)
            shared.land.lock().unwrap().retain(|&(ring, cx, cz), _| ring != l || (0..4).any(|n| rings::kept(l, cx + (n & 1), cz + (n >> 1), eye, hand_over)));
            for z in window.z..window.z + *width {
                for x in window.x..window.x + *width {
                    if l < *loaded && rings::wanted(l, x, z, eye, hand_over) && !columns.contains_key(&(l, x, z)) && asked.insert((l, x, z)) {
                        queue.jobs.push((l, x, z));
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
            && let Ok(Loaded { key, column, meshes, rays }) = self.done.try_recv()
        {
            self.asked.remove(&key);
            // (The camera may have gone on since it was asked for.)
            if !rings::kept(key.0, key.1, key.2, self.eye, self.hand_over) {
                continue;
            }
            let column = column.get().unwrap();
            let chunks = column
                .chunks
                .iter()
                .zip(&meshes)
                .zip(&rays)
                .map(|((voxels, mesh), rays)| {
                    let (voxels, nodes) = match voxels {
                        Voxels::Empty => (EMPTY, 0),
                        Voxels::Solid => (SOLID, 0),
                        Voxels::Tree(_) => match (rays.as_ref().unwrap(), self.space.take(rays.as_ref().unwrap().len() as u32)) {
                            (tree, Some(at)) => {
                                r.write_nodes(at, tree);
                                (at, tree.len() as u32)
                            }
                            (_, None) => {
                                self.left_out += 1;
                                (EMPTY, 0)
                            }
                        },
                    };
                    Chunk { mesh: r.upload(mesh), voxels, nodes }
                })
                .collect();
            self.columns.insert(key, Stored { first: column.first, chunks });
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
            Some(slot.get()?.distance(chunk.y, in_chunk) * rings::cell(l) as f32)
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
                    let up = window.y + y - column.first;
                    let word = if up < 0 { SOLID } else { column.chunks.get(up as usize).map_or(EMPTY, |c| c.voxels) };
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
            for (i, chunk) in stored.chunks.iter().enumerate() {
                if let Some(mesh) = &chunk.mesh {
                    draws.push(Draw { ring: l, chunk: IVec3::new(cx, stored.first + i as i32, cz), stands_in, mesh });
                }
            }
        }
        draws
    }

    /// How much is loaded: columns, chunks with a mesh, their triangles,
    /// and the bytes all of it takes on the graphics card.
    pub fn loaded(&self) -> (usize, usize, usize, u64) {
        let meshes = || self.columns.values().flat_map(|s| &s.chunks).filter_map(|c| c.mesh.as_ref());
        let nodes: u64 = self.columns.values().flat_map(|s| &s.chunks).map(|c| c.nodes as u64).sum();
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
