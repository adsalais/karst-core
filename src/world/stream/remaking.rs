//! Chunks made again for a change by hand, and shown all at once.

use super::*;
use crate::gpu::mesh;
use crate::world::edits::Edit;
use crate::world::rings;
use glam::IVec3;
use std::collections::HashMap;

impl Streamer {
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
                        queue.jobs.push(Job { key: (l, cx, cz), wanted: soon, first: true, last: false, part: true });
                    }
                    queue.jobs.push(Job { key: (l, cx, cz), wanted: rest, first: false, last: false, part: false });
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
            Job { key, wanted, first, last: false, part }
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
}
