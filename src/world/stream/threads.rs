//! The threads that make the columns the streamer asks for, the nearest
//! first.

use super::*;
use crate::gpu::mesh;
use crate::world::octree::{Tree, Voxels};
use crate::world::{atlas, rings};
use glam::DVec3;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// What a thread hands back of a column: its first chunk and how many
/// it has, and each chunk it was asked for, with its mesh and its octree
/// for the rays: made now, or taken from the cube if they were there.
pub(super) struct Loaded {
    /// The rest is still to come (`Job::part`).
    pub(super) part: bool,
    /// How many changes by hand the column was made with.
    pub(super) version: AtomicU64,
    pub(super) key: Key,
    pub(super) first: i32,
    pub(super) count: i32,
    pub(super) chunks: Vec<(i32, Arc<Cube>, Finished)>,
}

/// The chunks `wanted` of the column, those of them that it has.
fn load(cache: &Cache, wooded: &Cache, (l, cx, cz): Key, wanted: &[i32]) -> Loaded {
    use std::sync::atomic::Ordering::Relaxed;
    let column = cache.column((l, cx, cz));
    // (The columns before it along x, along z and along both: a chunk's mesh joins theirs. Not asked for unless a mesh is to be made.)
    let before: [OnceLock<Arc<CachedColumn>>; 3] = Default::default();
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
                // (What a surface is made from of a cube, with its masses of foliage or without: `Cube::bare`, `MadeChunk::bare`.)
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

/// The columns waiting to be made, and where the camera is.
pub(super) struct Job {
    pub(super) key: Key,
    /// The chunks wanted of it.
    pub(super) wanted: Vec<i32>,
    /// It is made before all others: some of it is to be shown first (`Streamer::first`).
    pub(super) first: bool,
    /// It is made after all others: finer rings hide it (`Streamer::behind`).
    pub(super) last: bool,
    /// The rest of what is wanted of the column is another job.
    pub(super) part: bool,
}

pub(super) struct Queue {
    pub(super) jobs: Vec<Job>,
    /// No job is begun: a change by hand is being told (`Streamer::first`, `all_told`).
    pub(super) paused: bool,
    pub(super) eye: DVec3,
    /// Where it looks.
    pub(super) looks: glam::Vec3,
    /// How fast it goes (cm/s).
    pub(super) goes: DVec3,
    pub(super) quit: bool,
}

pub(super) struct Shared {
    pub(super) queue: Mutex<Queue>,
    pub(super) wake: Condvar,
    pub(super) cache: Cache,
    /// Land with the plants of the ring that makes its surface from it, where its own ring does not draw them all (`mesh::wooded`).
    pub(super) wooded: Cache,
}

/// Of what is out of sight, the coarser rings' turn comes with that of rings so much finer in sight.
const UNSEEN: i32 = 2;
/// The same of what the camera will have left behind so soon that it would hardly be seen (s).
const LEFT: i32 = 4;
const SOON: f64 = 0.5;

/// Whether some of a column may be seen: it is before the camera, or round it. (By east and north alone: one who looks far up or down sees to all sides.)
pub(super) fn in_sight((l, cx, cz): Key, eye: DVec3, looks: glam::Vec3) -> bool {
    let size = rings::chunk_size(l) as f64;
    let (x, z) = ((cx as f64 + 0.5) * size - eye.x, (cz as f64 + 0.5) * size - eye.z);
    let level = (looks.x * looks.x + looks.z * looks.z).sqrt() as f64;
    // (The picture is some 100 degrees wide, and the corner of a column may be in it when its middle is not.)
    level < 0.6 || (x * looks.x as f64 + z * looks.z as f64) / level > 0.55 * (x * x + z * z).sqrt() - 1.1 * size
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
/// What is in sight comes before what is not, and the nearest is that of where the camera will be in half a second. Flights at 300 and 100 m/s (order A B B A): the
/// coarsest chunk in sight 1.75 rings too coarse for 2.07 and 0.34 for 0.40.
///
/// (A waiting column that the camera has left is taken out of the list
/// before any of this, as the camera moves: `Streamer::set_camera`.)
pub(super) fn work(shared: Arc<Shared>, done: Sender<Loaded>) {
    loop {
        let Job { key, wanted, part, .. } = {
            let mut queue = shared.queue.lock().unwrap();
            while (queue.jobs.is_empty() || queue.paused) && !queue.quit {
                queue = shared.wake.wait(queue).unwrap();
            }
            if queue.quit {
                return;
            }
            let soon = queue.eye + queue.goes * SOON;
            let far = |&Job { key: (l, cx, cz), .. }: &Job| {
                let size = rings::chunk_size(l) as f64;
                ((cx as f64 + 0.5) * size - soon.x).abs().max(((cz as f64 + 0.5) * size - soon.z).abs())
            };
            let turn = |job: &Job| {
                let (l, x, z) = job.key;
                l as i32 - if !rings::wanted(l, x, z, soon) { LEFT } else if in_sight(job.key, queue.eye, queue.looks) { 0 } else { UNSEEN }
            };
            let before = |a: &(i32, &Job), b: &(i32, &Job)| b.1.first.cmp(&a.1.first).then_with(|| a.1.last.cmp(&b.1.last)).then_with(|| b.0.cmp(&a.0)).then_with(|| far(a.1).total_cmp(&far(b.1)));
            let first = queue.jobs.iter().map(|job| (turn(job), job)).enumerate().min_by(|a, b| before(&a.1, &b.1)).unwrap().0;
            queue.jobs.swap_remove(first)
        };
        if done.send(Loaded { part, ..atlas::timed(|| load(&shared.cache, &shared.wooded, key, &wanted)) }).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod speed {
    use super::*;
    /// How long one thread takes to make the same chunks of some countries, and a number that changes with any bit of them: for changes that are to make it
    /// faster and nothing else. `LAND=folder/tiles cargo test --release --lib land_speed -- --ignored --nocapture` (the places are of world 42).
    #[test]
    #[ignore]
    fn land_speed() {
        atlas::open(std::path::Path::new(&std::env::var("LAND").expect("LAND: the tiles of a world"))).unwrap();
        for round in 0..3 {
            let (mut told, mut all) = (String::new(), 0.0);
            for (name, x, z) in [("mountain", -110547.0, -107400.0), ("torrent", -36224.0, 152715.0), ("dry", -32147.0, -66586.0), ("plain", 186439.0, -49195.0), ("lava", -101615.0, 561880.0)] {
                let cache = Cache::new(4 << 30, false);
                let (mut sum, mut count) = (0xcbf29ce484222325u64, 0);
                let began = std::time::Instant::now();
                for l in 0..13 {
                    let size = rings::chunk_size(l) as f64;
                    for n in 0..9 {
                        let (cx, cz) = ((x * 100.0 / size) as i32 + n % 3, (z * 100.0 / size) as i32 + n / 3);
                        let c = cache.column((l, cx, cz));
                        let wanted: Vec<i32> = (c.first..c.first + c.count).collect();
                        for (_, _, f) in load(&cache, &cache, (l, cx, cz), &wanted).chunks {
                            count += 1;
                            for &w in f.mesh.cells.iter().chain(f.rays.iter().flatten()) {
                                sum = (sum ^ w as u64).wrapping_mul(0x100000001b3);
                            }
                        }
                    }
                }
                let took = began.elapsed().as_secs_f64() * 1e3;
                all += took;
                told += &format!("{name} {took:.0} ms {count} chunks {sum:016x}; ");
            }
            println!("{round}: {all:.0} ms: {told}");
        }
    }
}
