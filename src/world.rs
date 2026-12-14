//! The part of the world that is loaded: every ring's chunks round one
//! place, as meshes to draw and as voxels for the rays.

use crate::mesh::{Column, Mesh};
use crate::octree::{self, Voxels};
use crate::rings::{self, RINGS, WIDTH};
use glam::{DVec3, IVec3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// In `World::grid`: a chunk with nothing in it, and one that is solid all through.
pub const EMPTY: u32 = u32::MAX;
pub const SOLID: u32 = u32::MAX - 1;

pub struct World {
    /// Where the rings are loaded round.
    pub centre: DVec3,
    /// Each chunk's mesh, with its ring and its corner in the world (cm).
    pub meshes: Vec<(usize, DVec3, Mesh)>,
    /// For every chunk of every ring's window (see `grid_index`): `EMPTY`,
    /// `SOLID`, or where its octree's root is in `nodes`.
    pub grid: Vec<u32>,
    /// The chunks' octrees (see octree.rs), one after the other.
    pub nodes: Vec<u32>,
}

/// Where the chunk `at` (counted from its window's first chunk) of ring `l` is in the grid.
pub fn grid_index(l: usize, at: IVec3) -> usize {
    let w = WIDTH as usize;
    l * w * w * w + at.x as usize + w * (at.z as usize + w * at.y as usize)
}

/// What one column of chunks gives: its ring, its place, and for each of
/// its chunks that the surface passes through, its mesh and its voxels.
struct Loaded {
    l: usize,
    cx: i32,
    cz: i32,
    first: i32,
    chunks: Vec<(Mesh, Voxels)>,
}

impl World {
    /// Loads every ring round `centre`, on all the processor's threads, a
    /// column of chunks at a time.
    pub fn load(centre: DVec3) -> World {
        let mut columns = Vec::new();
        for l in 0..RINGS {
            let first = rings::window(l, centre);
            for z in 0..WIDTH {
                for x in 0..WIDTH {
                    columns.push((l, first.x + x, first.z + z));
                }
            }
        }
        let (next, loaded) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
                scope.spawn(|| {
                    while let Some(&(l, cx, cz)) = columns.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let one = load_column(l, cx, cz, centre);
                        loaded.lock().unwrap().push(one);
                    }
                });
            }
        });

        let mut world = World { centre, meshes: Vec::new(), grid: vec![EMPTY; RINGS * (WIDTH * WIDTH * WIDTH) as usize], nodes: Vec::new() };
        for Loaded { l, cx, cz, first, chunks } in loaded.into_inner().unwrap() {
            let window = rings::window(l, centre);
            let mut chunks = chunks.into_iter();
            for y in 0..WIDTH {
                let cy = window.y + y;
                // Under the lowest chunk the surface passes through, the column is solid; over the highest, empty.
                let word = if cy < first {
                    SOLID
                } else {
                    match chunks.next() {
                        None => EMPTY,
                        Some((mesh, voxels)) => {
                            if !mesh.idx.is_empty() {
                                world.meshes.push((l, IVec3::new(cx, cy, cz).as_dvec3() * rings::chunk_size(l) as f64, mesh));
                            }
                            match voxels {
                                Voxels::Empty => EMPTY,
                                Voxels::Solid => SOLID,
                                Voxels::Tree(nodes) => {
                                    world.nodes.extend_from_slice(&nodes);
                                    (world.nodes.len() - nodes.len()) as u32
                                }
                            }
                        }
                    }
                };
                world.grid[grid_index(l, IVec3::new(cx - window.x, y, cz - window.z))] = word;
            }
        }
        world
    }
}

fn load_column(l: usize, cx: i32, cz: i32, centre: DVec3) -> Loaded {
    let column = Column::new(l, cx, cz);
    let window = rings::window(l, centre);
    let size = rings::chunk_size(l) as f64;
    // (Those of its chunks that are in the window.)
    let range = column.chunks();
    let first = (*range.start()).max(window.y);
    let chunks = (first..=(*range.end()).min(window.y + WIDTH - 1))
        .map(|cy| {
            let density = column.density(cy);
            let from_centre = (IVec3::new(cx, cy, cz).as_dvec3() * size - centre).as_vec3();
            // (No mesh where the ring before this one is drawn in its place; the rays want its voxels all the same.)
            let mesh = if rings::covered_by_finer(l, from_centre, from_centre + size as f32) { Mesh::default() } else { density.mesh() };
            (mesh, octree::build(|x, y, z| density.solid(x, y, z)))
        })
        .collect();
    Loaded { l, cx, cz, first, chunks }
}
