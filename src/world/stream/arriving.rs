//! What the threads have made, as it comes: put on the graphics card, given
//! its surface, and shown.

use super::*;
use crate::gpu::mesh;
use crate::gpu::{ChunkMesh, Renderer};
use crate::world::octree::Voxels;
use crate::world::rings;
use std::collections::HashMap;
use std::time::{Duration, Instant};

impl Streamer {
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
        let mut stored = self.columns.remove(&key).unwrap_or(LoadedColumn { first, count, chunks: HashMap::new() });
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
            shared.queue.lock().unwrap().jobs.push(Job { key, wanted: soon, first: true, last: false, part: true });
            shared.wake.notify_one();
        }
        // (The camera moved while it was being made: the rest is asked for.)
        let mut lacks = stored.lacks(rings::band(key.0, key.1, key.2, self.eye, 1.0));
        lacks.extend(again);
        if !lacks.is_empty() && self.asked.insert(key) {
            let first = lacks.iter().any(|&cy| first_shown(&self.first, (key.0, key.1, cy, key.2)));
            shared.queue.lock().unwrap().jobs.push(Job { key, wanted: lacks, first, last: false, part: false });
            shared.wake.notify_one();
        }
        // (Steep land, that this ring does not reach all of: the coarser column over it does not wait behind it, as it is to be seen.)
        let over = (key.0 + 1, key.1 >> 1, key.2 >> 1);
        if !self.behind.is_empty() && !stored.lacks((i32::MIN, i32::MAX)).is_empty() && self.behind.remove(&over) {
            shared.queue.lock().unwrap().jobs.iter_mut().filter(|job| job.key == over).for_each(|job| job.last = false);
            self.changed.insert(over);
        }
        self.columns.insert(key, stored);
        self.changed.insert(key);
    }

    /// Puts what was made of a chunk on the graphics card.
    fn on_the_card(&mut self, r: &mut Renderer, place: Place, made: &MadeChunk, mut finished: Finished) -> Chunk {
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
            shared.queue.lock().unwrap().jobs.extend(wanted.into_iter().map(|(key, wanted)| Job { key, first: wanted.iter().any(|&cy| first_shown(first, (key.0, key.1, cy, key.2))), wanted, last: false, part: false }));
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
}
