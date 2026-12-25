//! Shapes added to the world as octrees: whatever cannot be said as a
//! few holes and blocks, a statue for one. A shape is kept in the
//! world's store (store.rs) as chunks, at every level it shows in
//! from the finest it is wanted at, each chunk as `compact` writes it,
//! and the land reads the one chunk it is making
//! (`land::Column::stored`). So what is read of a shape goes by how
//! near it is seen, not by how large it is; and what it takes on the
//! disk by how fine it is kept, each level finer four times the last.
//!
//! There is no tool yet to make one by hand: `arch` is here to try the
//! store on.

use crate::world::octree::{self, POINTS, UNIT, Voxels};
use crate::world::rings::{self, RINGS};
use crate::store::chunk_bytes;
use crate::store;
use glam::{DVec3, IVec3};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Keeps a shape in the world's store: `distance` says how far a place
/// (cm) is from its surface, negative inside, and is right at least to
/// its sign anywhere and to the cm within a chunk's width of the
/// surface; all of it is in the box from `lo` to `hi`; it is of
/// `material`, its thinnest part is `thin` cm through, and it is kept
/// from level `finest` up (land of finer cells makes it from that
/// one). Returns how many chunks were kept and how many bytes they
/// are.
///
/// Every level is made from the shape itself, not from the level
/// before: a level is right by itself, and two that meet agree.
pub fn keep(distance: impl Fn(DVec3) -> f32 + Sync, lo: IVec3, hi: IVec3, material: u8, thin: f32, finest: usize) -> (usize, usize) {
    let (chunks, bytes) = (AtomicUsize::new(0), AtomicUsize::new(0));
    // (Not in cells it is under a quarter of: as a change by hand.)
    let coarsest = (finest..RINGS).take_while(|&l| l == finest || thin * 4.0 >= rings::cell(l) as f32).last().unwrap_or(finest);
    let Some(id) = store::list_shape(lo, hi, finest, coarsest) else { return (0, 0) };
    for l in finest..=coarsest {
        let (cell, size) = (rings::cell(l), rings::chunk_size(l));
        let (from, to) = ((lo - cell).div_euclid(IVec3::splat(size)), (hi + cell).div_euclid(IVec3::splat(size)));
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|scope| {
            for thread in 0..threads {
                let (distance, chunks, bytes) = (&distance, &chunks, &bytes);
                scope.spawn(move || {
                    for cx in (from.x..=to.x).filter(|cx| cx.rem_euclid(threads as i32) == thread as i32) {
                        for cz in from.z..=to.z {
                            for cy in from.y..=to.y {
                                let origin = (IVec3::new(cx, cy, cz) * size).as_dvec3();
                                // (A chunk the surface is nowhere near is all out of it, or all in.)
                                let middle = distance(origin + size as f64 / 2.0);
                                let across = size as f32 * 0.867 + cell as f32;
                                let voxels = if middle > across {
                                    continue;
                                } else if middle < -across {
                                    Voxels::Solid
                                } else {
                                    let lattice: Vec<i16> = (0..POINTS * POINTS * POINTS)
                                        .map(|i| {
                                            let p = DVec3::new((i % POINTS) as f64, (i / (POINTS * POINTS)) as f64, (i / POINTS % POINTS) as f64);
                                            let d = (distance(origin + p * cell as f64) / cell as f32).clamp(-1.0, 1.0) * UNIT;
                                            (d + 0.5f32.copysign(d)) as i16
                                        })
                                        .collect();
                                    octree::build(&lattice, |_, _, _| material)
                                };
                                if matches!(voxels, Voxels::Empty) {
                                    continue;
                                }
                                let kept = chunk_bytes::encode(&voxels);
                                chunks.fetch_add(1, Ordering::Relaxed);
                                bytes.fetch_add(kept.len(), Ordering::Relaxed);
                                store::keep_shape(id, l, cx, cy, cz, kept);
                            }
                        }
                    }
                });
            }
        });
    }
    store::written(false);
    (chunks.into_inner(), bytes.into_inner())
}

/// Whether the place `p` (cm) is inside a shape of the world's. (Read from the finest level the shape is kept at.)
pub fn holds(p: IVec3) -> bool {
    store::shapes_reaching(p, p).into_iter().any(|shape| {
        let (l, size) = (shape.finest as usize, rings::chunk_size(shape.finest as usize));
        let chunk = p.div_euclid(IVec3::splat(size));
        let kept = store::shape(shape.id, l, chunk.x, chunk.y, chunk.z).map(|bytes| chunk_bytes::decode(&bytes));
        kept.is_some_and(|voxels| voxels.distance((p - chunk * size).as_vec3() / rings::cell(l) as f32) < 0.0)
    })
}

/// How far `p` is from a ring standing across x, its middle at
/// `middle`: `span` cm wide between its feet, a fifth of that thick.
fn ring(p: DVec3, middle: DVec3, span: f32) -> f32 {
    let p = (p - middle).as_vec3();
    glam::Vec2::new(p.truncate().length() - span / 2.0, p.z).length() - span / 10.0
}

/// An arch of rock `span` cm wide between its feet, standing across x
/// at (`x`, `z`) with its middle at height `y`: half a ring out of the
/// ground, a fifth of its span thick. Kept in the world's store, from level `finest` up.
pub fn arch(x: f64, y: f64, z: f64, span: f32, finest: usize) -> (usize, usize) {
    let (middle, thick) = (DVec3::new(x, y, z), span / 10.0);
    let reach = IVec3::new((span / 2.0 + thick) as i32 + 1, (span / 2.0 + thick) as i32 + 1, thick as i32 + 1);
    keep(|p| ring(p, middle, span), middle.as_ivec3() - reach, middle.as_ivec3() + reach, crate::world::terrain::ROCK, 2.0 * thick, finest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::land::Column;
    use crate::world::terrain;

    /// A shape kept in the world's store is in the land that is made
    /// after: at the level it is kept from, at a coarser one, and at
    /// finer ones, which have it from the finest kept. Tried on a
    /// ring 20 m wide in the air, kept from cells of 4 cm up, in the
    /// chunk at its top and the one at its side: the surface is where
    /// the ring's is to 0.15 of a cell of the land's (0.013 of one was
    /// measured in cells of 1 cm, 0.13 in cells of 1.28 m).
    #[test]
    fn a_shape_kept_is_in_the_land_at_every_level() {
        let folder = std::env::temp_dir().join(format!("karst-core-a-shape-kept-{}", std::process::id()));
        store::open(&folder, true).unwrap();
        // (Far from the land the other tests make, and over it.)
        let (x, z) = (7_000_000.0, -3_000_000.0);
        let middle = DVec3::new(x, terrain::height(x as i32, z as i32) as f64 + 30_000.0, z);
        let (chunks, bytes) = arch(middle.x, middle.y, middle.z, 2000.0, 2);
        assert!(chunks > 100 && bytes > 100_000, "{chunks} chunks, {bytes} bytes");
        let mut tried = 0;
        for l in [0usize, 1, 2, 4, 7] {
            let (cell, size) = (rings::cell(l), rings::chunk_size(l));
            for on in [middle + DVec3::new(0.0, 1200.0, 0.0), middle + DVec3::new(-1000.0, 3.0, 200.0)] {
                let chunk = on.as_ivec3().div_euclid(IVec3::splat(size));
                let column = Column::new(l, chunk.x, chunk.z);
                assert!(column.chunks().contains(&chunk.y), "level {l}: the column has no chunk there");
                let voxels = column.voxels(chunk.y);
                let mut worst = 0f32;
                // (At the middles of cells: one with the surface that near its middle is cut by it, and tells how far.)
                for i in (0..64 * 64 * 64).step_by(7) {
                    let p = glam::Vec3::new((i % 64) as f32, (i / 4096) as f32, (i / 64 % 64) as f32) + 0.5;
                    let (found, wanted) = (voxels.distance(p), ring((chunk * size).as_dvec3() + p.as_dvec3() * cell as f64, middle, 2000.0) / cell as f32);
                    if wanted.abs() < 0.45 {
                        (worst, tried) = (worst.max((found - wanted).abs()), tried + 1);
                    }
                }
                assert!(worst <= 0.15, "level {l}: the surface is {worst} cells off");
            }
        }
        assert!(tried > 3_000, "only {tried} points near the surface were tried");
        // (And a place is told to be in it or not: in the wood of the ring at its top and its side, not in its middle nor beside it.)
        let at = |x: f64, y: f64, z: f64| holds((middle + DVec3::new(x, y, z)).as_ivec3());
        assert!(at(0.0, 1000.0, 0.0) && at(-1000.0, 3.0, 150.0) && !at(0.0, 3.0, 0.0) && !at(-1000.0, 3.0, 260.0) && !at(0.0, 1300.0, 0.0));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
