//! Room for the octrees on the graphics card: how much there is, what of it
//! is taken, and who gives it back.

use super::*;
use crate::gpu::Renderer;
use crate::world::rings::{self, RINGS};
use glam::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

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
pub(super) fn release(parked: &mut HashMap<Place, Chunk>, bytes: &mut u64, space: &mut Space, r: &mut Renderer, eye: DVec3, room: u64) {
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
pub(super) fn let_go(chunk: Chunk, space: &mut Space, r: &mut Renderer) {
    if chunk.nodes > 0 {
        space.give(chunk.voxels, chunk.nodes);
    }
    if let Some(mesh) = chunk.mesh {
        r.free(mesh);
    }
}

impl Streamer {
    /// How many numbers of octrees are on the graphics card.
    pub fn octree_numbers(&self) -> u32 {
        nodes() as u32 - self.space.free.iter().map(|run| run.1).sum::<u32>()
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
    pub(super) fn fit(&mut self, r: &mut Renderer) {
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
}
