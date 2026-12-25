//! The baking itself, as the game starts, of the trees the store has not
//! got.

use super::*;
use crate::trees::{self, Species};
use crate::world::rings::{self, CHUNK};
use bytemuck::Zeroable;
use glam::Vec3;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

pub(super) fn bake(species: Species, seed: u32, stage: usize) -> Vec<(u8, Vec<u8>)> {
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
        include_str!("../bake.rs"),
        include_str!("far.rs"),
        include_str!("grids.rs"),
        include_str!("kept.rs"),
        include_str!("making.rs"),
        include_str!("masses.rs"),
        include_str!("wood.rs"),
        include_str!("../species.rs"),
        include_str!("../skeleton.rs"),
        include_str!("../cards.rs"),
        include_str!("../foliage.rs"),
        include_str!("../growing.rs"),
        include_str!("../standing.rs"),
        include_str!("../../world/land.rs"),
        include_str!("../../world/land/gather.rs"),
        include_str!("../../world/land/wood.rs"),
        include_str!("../../world/land/write.rs"),
        include_str!("../../world/octree.rs"),
        include_str!("../../gpu/mesh.rs"),
        include_str!("../../world/rings.rs"),
        include_str!("../../world/terrain.rs"),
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
            crate::app::options::refuse(format!("the trees cannot be kept in the world's store: {error}. They take 720 MB of the disk"));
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
