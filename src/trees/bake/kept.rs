//! The baked trees as the world's store has them, read as they are wanted.

use super::*;
use crate::gpu::mesh::Vertex;
use crate::trees;
use bytemuck::{Pod, Zeroable};
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

/// What was baked, of every tree: its head, and its grids by level
/// (none where the tree has none). In memory from before any land is
/// made (`open`).
struct Trees {
    heads: Vec<Head>,
    pub(super) grids: Vec<Option<Grid>>,
}

static TREES: OnceLock<Trees> = OnceLock::new();

/// A tree's parts in the store, by number: its head, with its far
/// pictures after it (0), then the mesh and the grid of each level
/// (`mesh_part`, `grid_part`).
pub(super) const HEAD: u8 = 0;

pub(super) fn mesh_part(l: usize) -> u8 {
    l as u8
}

pub(super) fn grid_part(l: usize) -> u8 {
    (LEVELS + l) as u8
}

/// Reads the heads of the baked trees, all of which the store has
/// (`Making`), and takes the land's trees from what was baked of them
/// from then on (`trees::baked`): before any land is made. Gives their
/// far pictures, each tree's, in the order of `id`.
pub fn open() -> Vec<Vec<u8>> {
    let (mut heads, mut grids, mut pictures) = (Vec::new(), Vec::new(), Vec::new());
    for id in 0..count() {
        let kept = crate::store::baked(id, HEAD);
        let head: Head = bytemuck::pod_read_unaligned(&kept[..size_of::<Head>()]);
        grids.extend((1..=LEVELS).map(|l| {
            let GridHead { lo, hi, stretches, points } = head.grids[l - 1];
            (stretches > 0).then(|| Grid { lo: lo.into(), hi: hi.into(), of: (id, l), stretches: stretches as usize, points: points as usize, rows: OnceLock::new() })
        }));
        pictures.push(kept[size_of::<Head>()..].to_vec());
        heads.push(head);
    }
    assert!(TREES.set(Trees { heads, grids }).is_ok(), "the baked trees were read twice");
    trees::BAKED.store(true, Ordering::Relaxed);
    pictures
}

/// The heads of the baked trees, in the order of `id`.
pub fn heads() -> &'static [Head] {
    &TREES.get().expect("the baked trees, read").heads
}

/// The mesh of baked tree `id` at level `l`: the parts of `Head::parts`, one after the other.
pub fn mesh(id: usize, l: usize) -> fjall::Slice {
    crate::store::baked(id, mesh_part(l))
}

/// The grid of baked tree `id` at level `l`, if it has one there.
pub fn grid(id: usize, l: usize) -> Option<&'static Grid> {
    TREES.get().filter(|_| (1..=LEVELS).contains(&l)).and_then(|trees| trees.grids[id * LEVELS + l - 1].as_ref())
}

/// How many bytes the grids' rows take, those that have been read.
pub fn grids_read() -> usize {
    let read = TREES.get().into_iter().flat_map(|trees| &trees.grids).flatten().filter_map(|grid| grid.rows.get());
    read.map(|rows| rows.first.len() * 4 + rows.stretches.len() * 8 + rows.lattice.len() * 4).sum()
}

/// What there is to say of a tree: its trunk's radius at the foot, its
/// height and how far it spreads (cm), how far and how high its far
/// pictures reach (`far`), and for each level how many vertices and
/// indices its wood has, its leaf cards and its masses, and its grid.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Head {
    pub girth: f32,
    pub height: f32,
    pub spread: f32,
    pub far: [f32; 2],
    /// Its bark (a material): what its far pictures show where its leaves are down.
    pub bark: u32,
    pub counts: [[u32; 6]; LEVELS],
    pub(super) grids: [GridHead; LEVELS],
}

impl Head {
    /// Where the parts are in the mesh of level `l`: its wood's vertices and indices, its cards' and its masses', each from which byte and how many.
    pub fn parts(&self, l: usize) -> [(usize, usize); 6] {
        let mut at = 0;
        let sizes = [size_of::<WoodVertex>(), 4, size_of::<Vertex>(), 4, size_of::<Vertex>(), 4];
        std::array::from_fn(|i| {
            let size = self.counts[l - 1][i] as usize * sizes[i];
            at += size;
            (at - size, size)
        })
    }
}
