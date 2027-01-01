//! What is on the graphics card, and what of it is drawn: a cube, or its
//! eight once all eight are there.

use super::*;
use crate::gpu::{ChunkMesh, Draw, Renderer};
use crate::world::rings::{self, RINGS};
use glam::IVec3;
use std::collections::{HashMap, HashSet};

/// A loaded chunk: its mesh if it has one, and its voxels as the grid has
/// them, with how many nodes its octree takes.
pub(super) struct Chunk {
    pub(super) mesh: Option<ChunkMesh>,
    pub(super) voxels: u32,
    pub(super) nodes: u32,
    /// Its octree, while there is no room for it on the graphics card: no ray is stopped by it until then (`Streamer::fit`).
    pub(super) late: Option<Vec<u32>>,
}

/// The columns loaded, ring by ring: a ring's are gone through
/// without the others'. (In one map, flying over a wood, going through
/// those of the rings the camera had moved in took 0.13 ms a frame;
/// `Streamer::follow`.)
#[derive(Default)]
pub(super) struct Columns(pub(super) [HashMap<(i32, i32), LoadedColumn>; RINGS]);

impl Columns {
    pub(super) fn get(&self, &(l, cx, cz): &Key) -> Option<&LoadedColumn> {
        self.0[l].get(&(cx, cz))
    }

    pub(super) fn get_mut(&mut self, &(l, cx, cz): &Key) -> Option<&mut LoadedColumn> {
        self.0[l].get_mut(&(cx, cz))
    }

    pub(super) fn contains_key(&self, &(l, cx, cz): &Key) -> bool {
        self.0[l].contains_key(&(cx, cz))
    }

    pub(super) fn insert(&mut self, (l, cx, cz): Key, stored: LoadedColumn) -> Option<LoadedColumn> {
        self.0[l].insert((cx, cz), stored)
    }

    pub(super) fn remove(&mut self, &(l, cx, cz): &Key) -> Option<LoadedColumn> {
        self.0[l].remove(&(cx, cz))
    }

    fn iter(&self) -> impl Iterator<Item = (Key, &LoadedColumn)> {
        self.0.iter().enumerate().flat_map(|(l, ring)| ring.iter().map(move |(&(cx, cz), stored)| ((l, cx, cz), stored)))
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &LoadedColumn> {
        self.0.iter().flat_map(|ring| ring.values())
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut LoadedColumn> {
        self.0.iter_mut().flat_map(|ring| ring.values_mut())
    }

    fn len(&self) -> usize {
        self.0.iter().map(HashMap::len).sum()
    }
}

/// What is loaded of a column: its first chunk and how many it has, and those of them that are loaded.
pub(super) struct LoadedColumn {
    pub(super) first: i32,
    pub(super) count: i32,
    pub(super) chunks: HashMap<i32, Chunk>,
}

impl LoadedColumn {
    /// The chunks of the column from `band.0` to `band.1` that it has not.
    pub(super) fn lacks(&self, band: (i32, i32)) -> Vec<i32> {
        (band.0.max(self.first)..=band.1.min(self.first + self.count - 1)).filter(|cy| !self.chunks.contains_key(cy)).collect()
    }
}

/// The chunks made again take the place of those shown, which are `gone`.
pub(super) fn take_places(come: impl IntoIterator<Item = (Place, Option<Chunk>)>, columns: &mut Columns, changed: &mut HashSet<Key>, gone: &mut Vec<Chunk>) {
    for ((l, cx, cy, cz), chunk) in come {
        match columns.get_mut(&(l, cx, cz)) {
            Some(stored) => {
                gone.extend(stored.chunks.insert(cy, chunk.expect("a chunk that has come")));
                changed.insert((l, cx, cz));
            }
            None => gone.extend(chunk),
        }
    }
}

impl Chunk {
    /// The bytes it takes on the graphics card.
    pub(super) fn bytes(&self) -> u64 {
        self.mesh.as_ref().map_or(0, |m| m.bytes()) + self.nodes as u64 * 4
    }
}

/// Some of the chunks of a column of a ring's window: a bit each, the lowest first.
pub(super) type Heights = u128;

/// How many chunks wide, and high, a ring's window can be at the most: as many as `Heights` has bits.
pub const WIDEST: i32 = Heights::BITS as i32;

/// What there is of a column in its ring's window.
#[derive(Clone, Copy, Default)]
pub(super) struct There {
    /// The places that have what they are to have: a chunk, or none to come, over or under the column.
    pub(super) all: Heights,
    /// Those with a chunk that has a mesh.
    pub(super) mesh: Heights,
}

/// `EVENLY[k]`: the bits in runs of 2^k, every other run.
const EVENLY: [Heights; 7] = {
    let mut runs = [0; 7];
    let mut k = 0;
    while k < 7 {
        runs[k] = Heights::MAX / ((1 << (1 << k)) + 1);
        k += 1;
    }
    runs
};

/// Every other bit of `x`, from the first on, next to each other.
fn halved(x: Heights) -> Heights {
    (0..6).fold(x & EVENLY[0], |x, k| (x | x >> (1 << k)) & EVENLY[k + 1])
}

/// Each bit of `x`, of its first 64, twice.
fn doubled(x: Heights) -> Heights {
    let apart = (0..6).rev().fold(x & EVENLY[6], |x, k| (x | x << (1 << k)) & EVENLY[k]);
    apart | apart << 1
}

/// Which column of ring `l`'s window (cx, cz) is, x first, then z: none if it is not in it.
pub(super) fn in_window(windows: &[IVec3; RINGS], width: i32, l: usize, cx: i32, cz: i32) -> Option<usize> {
    let (x, z) = (cx - windows[l].x, cz - windows[l].z);
    ((0..width).contains(&x) && (0..width).contains(&z)).then(|| (x + width * z) as usize)
}

/// Says of every chunk with a mesh whether it is drawn. The levels are
/// one tree, a cube of a level cut into the eight of the level before: a
/// cube is drawn whole, or all its eight are in its place once all eight
/// are there. So no place is drawn twice, and none is left out while a
/// finer cube is on its way. (Until this, each level was drawn as far as
/// it reached, and where two met both were drawn through one another,
/// pixel by pixel.)
///
/// For each column of each window: the chunks drawn, then those drawn
/// behind their eight. A cube that is cut, beside one of its level that
/// is not: its eight meet a coarser cube there, and the two meshes do
/// not end on the same points. Through the hairline between them the sky
/// showed, as bright threads across the ground and the trunks. The cube
/// itself is drawn behind its eight, to show through there (mesh.wgsl).
///
/// A column at a time, all the heights of it in one number. (A chunk at a
/// time, each place of every window looked at, it took 3.1 ms of nearly
/// every frame of a run, windows being 44 chunks wide; this takes 0.5.)
///
/// `first`: the coarsest ring gone through, those after it being as they
/// were. `open`, of each ring, kept from one time to the next: the cubes
/// whose eight are in their place, or that are not there themselves, and
/// so all the cubes those are in.
///
/// Of the rings before `first`, one is gone through only if what it is
/// worked out from has changed: its own columns or the next finer ring's
/// (`changed`: those, or the windows, `moved`), the next coarser ring's
/// window, or what that ring leaves open. The others are none: as they
/// were. (All of them, flying over a wood, 0.12 ms a frame.)
pub(super) fn marks(windows: &[IVec3; RINGS], width: i32, there: &[Vec<There>; RINGS], first: usize, moved: [bool; RINGS], changed: [bool; RINGS], open: &mut [Vec<Heights>; RINGS]) -> [Option<Vec<(Heights, Heights)>>; RINGS] {
    let mut marks: [Option<Vec<_>>; RINGS] = Default::default();
    let columns = || (0..width).flat_map(|z| (0..width).map(move |x| (x, z)));
    // (Whether the ring after this one leaves other cubes open than it did.)
    let mut opened_anew = false;
    for l in (0..=first).rev() {
        if !(l == first || opened_anew || changed[l] || (l > 0 && changed[l - 1]) || (l + 1 < RINGS && moved[l + 1])) {
            opened_anew = false;
            continue;
        }
        let window = windows[l];
        // Which cubes are cut: their eight are all there.
        let split = |(x, z): (i32, i32)| {
            if l == 0 {
                return 0;
            }
            let first = windows[l - 1];
            let Some(at) = in_window(windows, width, l - 1, 2 * (window.x + x), 2 * (window.z + z)) else { return 0 };
            if 2 * (window.x + x) + 1 - first.x >= width || 2 * (window.z + z) + 1 - first.z >= width {
                return 0;
            }
            let (next, finer) = (width as usize, &there[l - 1]);
            let four = finer[at].all & finer[at + 1].all & finer[at + next].all & finer[at + next + 1].all;
            // (The finer window starts on a whole cube of this ring, and inside this one's.)
            halved(four & four >> 1) << (first.y / 2 - window.y)
        };
        let cut: Vec<Heights> = columns().map(split).collect();
        // (A cube with all those round it cut too, in its own column.)
        let within: Vec<Heights> = cut.iter().map(|cut| cut & cut << 1 & cut >> 1).collect();
        let (mut opened, mut marked) = (Vec::with_capacity(cut.len()), Vec::with_capacity(cut.len()));
        for (i, (x, z)) in columns().enumerate() {
            let reached = if l + 1 == RINGS {
                Heights::MAX
            } else {
                in_window(windows, width, l + 1, (window.x + x) >> 1, (window.z + z) >> 1).map_or(Heights::MAX, |over| doubled(open[l + 1][over] >> (window.y / 2 - windows[l + 1].y)))
            };
            opened.push(reached & (cut[i] | !there[l][i].all));
            let (drawn, mut behind) = (reached & there[l][i].mesh & !cut[i], reached & there[l][i].mesh & cut[i]);
            if behind != 0 {
                let round = (0..9).map(|n| in_window(windows, width, l, window.x + x + n % 3 - 1, window.z + z + n / 3 - 1).map_or(0, |at| within[at]));
                behind &= !round.fold(Heights::MAX, |all, one| all & one);
            }
            marked.push((drawn, behind));
        }
        opened_anew = open[l] != opened;
        open[l] = opened;
        marks[l] = Some(marked);
    }
    marks
}

impl Streamer {
    /// Brings the rings' grids up to date, and sends what has changed.
    /// A ring's grid says, for every chunk of its window, y first, then
    /// x, then z: where its octree is among the nodes, or `EMPTY`,
    /// `SOLID`, `MISSING`. With it `there` says the same of each column
    /// for `mark`.
    ///
    /// The places of a column are next to each other, and only those of
    /// the columns that have changed are written; all of a ring's, when
    /// its window has moved. (A ring was made again whole, 85 000 places
    /// in windows 44 chunks wide, for each chunk that came: 1.75 ms a
    /// frame at a run of 7.2 m/s, for 0.25 ms.)
    ///
    /// Gives the columns that have changed in windows that have not
    /// moved, in order: the ring, and which column of its window.
    pub(super) fn grids(&mut self, r: &mut Renderer) -> Vec<(usize, usize)> {
        let Streamer { width, windows, columns, changed, stale, grids, there, behind, .. } = self;
        let width = *width;
        let cells = (width * width * width) as usize;
        for l in (0..RINGS).filter(|&l| stale[l]) {
            grids[l].clear();
            grids[l].resize(cells, MISSING);
            there[l].clear();
            there[l].resize((width * width) as usize, There::default());
        }
        let waiting: Vec<Key> = behind.iter().copied().filter(|key| stale[key.0] && !columns.contains_key(key)).collect();
        // Writes the places of a column, as none if it is not loaded: which column of its ring's window it is, if it is in it.
        let mut write = |(l, cx, cz): Key, column: Option<&LoadedColumn>| {
            let (at, low) = (in_window(windows, width, l, cx, cz)?, windows[l].y);
            let grid = &mut grids[l][at * width as usize..][..width as usize];
            grid.fill(MISSING);
            let mut here = There::default();
            if let Some(column) = column {
                // Under the lowest chunk the surface passes through, the column is solid; over the highest, empty.
                // (Between them, a chunk that is not loaded: not at a height the ring shows, or not yet come.)
                for y in 0..width {
                    let up = low + y - column.first;
                    if up < 0 || up >= column.count {
                        grid[y as usize] = if up < 0 { SOLID } else { EMPTY };
                        here.all |= 1 << y;
                    }
                }
                for (&cy, chunk) in &column.chunks {
                    // (One whose surface the graphics card has still to make is not there yet.)
                    if (0..width).contains(&(cy - low)) && !chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting) {
                        grid[(cy - low) as usize] = chunk.voxels;
                        here.all |= 1 << (cy - low);
                        here.mesh |= (chunk.mesh.is_some() as Heights) << (cy - low);
                    }
                }
            }
            // (One that waits behind finer rings counts as there: a coarser cube over it, once come, was drawn whole in place of all the finer ones.)
            let to_come = |column: &LoadedColumn| column.chunks.values().any(|chunk| chunk.mesh.as_ref().is_some_and(ChunkMesh::waiting));
            if behind.contains(&(l, cx, cz)) {
                if column.is_none_or(to_come) {
                    here.all = Heights::MAX;
                } else {
                    behind.remove(&(l, cx, cz));
                }
            }
            there[l][at] = here;
            Some(at)
        };
        if stale.contains(&true) {
            for (key, column) in columns.iter().filter(|(key, _)| stale[key.0]) {
                write(key, Some(column));
            }
            for key in waiting {
                write(key, None);
            }
        }
        let mut written: Vec<(usize, usize)> = changed.drain().filter(|key| !stale[key.0]).filter_map(|key| Some((key.0, write(key, columns.get(&key))?))).collect();
        written.sort_unstable();
        for &(l, at) in &written {
            let start = at * width as usize;
            r.write_grid(l * cells + start, &grids[l][start..start + width as usize]);
        }
        for l in 0..RINGS {
            if std::mem::take(&mut stale[l]) {
                r.write_grid(l * cells, &grids[l]);
            }
        }
        written
    }

    /// Brings the chunks to draw up to date: the windows of the rings
    /// `moved` have, and the columns `changed` (`grids`).
    ///
    /// Of 8700 chunks drawn at the start a few change in a frame, and
    /// only those are looked up: a ring is gone through if it changed or
    /// the one before it did, or the chunks drawn of it have (`marks`),
    /// and a column of it that is as it was keeps what it had. (All were
    /// looked up, each frame: 1.7 ms at a run, for 0.3.)
    pub(super) fn mark(&mut self, moved: [bool; RINGS], changed: &[(usize, usize)]) {
        let Streamer { windows, width, there, marks, open, drawn, columns, .. } = self;
        let width = *width;
        let Some(coarsest) = (0..RINGS).rev().find(|&l| moved[l] || changed.iter().any(|changed| changed.0 == l)) else { return };
        let first = (coarsest + 1).min(RINGS - 1);
        let of = |l: usize| changed.partition_point(|changed| changed.0 < l)..changed.partition_point(|changed| changed.0 <= l);
        let now = self::marks(windows, width, there, first, moved, std::array::from_fn(|l| moved[l] || !of(l).is_empty()), open);
        for (l, now) in now.into_iter().enumerate().take(first + 1) {
            let Some(now) = now else { continue };
            let of_ring = changed.partition_point(|changed| changed.0 < l)..changed.partition_point(|changed| changed.0 <= l);
            if !moved[l] && of_ring.is_empty() && now == marks[l] {
                continue;
            }
            let window = windows[l];
            let mut changed = changed[of_ring].iter().map(|changed| changed.1).peekable();
            let mut before = std::mem::take(&mut drawn[l]).into_iter().peekable();
            for (i, &(shown, behind)) in now.iter().enumerate() {
                let same = changed.next_if_eq(&i).is_none() && !moved[l] && marks[l][i] == (shown, behind);
                while let Some(draw) = before.next_if(|d| !moved[l] && (d.chunk.x - window.x + width * (d.chunk.z - window.z)) as usize == i) {
                    if same {
                        drawn[l].push(draw);
                    }
                }
                if same || shown | behind == 0 {
                    continue;
                }
                let chunk = window + IVec3::new(i as i32 % width, 0, i as i32 / width);
                let (chunks, mut left) = (&columns.0[l][&(chunk.x, chunk.z)].chunks, shown | behind);
                while left != 0 {
                    let y = left.trailing_zeros();
                    left &= left - 1;
                    let chunk = chunk + IVec3::Y * y as i32;
                    let mesh = chunks[&chunk.y].mesh.clone().expect("a chunk drawn has a mesh");
                    drawn[l].push(Draw { ring: l, chunk, under: behind >> y & 1 == 1, mesh });
                }
            }
            marks[l] = now;
        }
    }

    /// Of each chunk drawn where finer ones should be, which have not all
    /// arrived (`mark`): by how many rings it is too coarse for the nearest
    /// point of it.
    /// `looks`: of those in sight alone, if it says where the camera looks.
    pub fn too_coarse(&self, looks: Option<glam::Vec3>) -> Vec<usize> {
        let off = |d: &Draw| {
            let size = rings::chunk_size(d.ring) as f64;
            let lo = (d.chunk.as_dvec3() * size - self.eye).as_vec3();
            lo.max(-(lo + size as f32)).max(glam::Vec3::ZERO).length()
        };
        let finest = |d: &Draw| (0..d.ring).find(|&l| off(d) < rings::reach_cm(l) as f32);
        self.drawn.iter().flatten().filter(|d| !d.under && looks.is_none_or(|looks| threads::in_sight((d.ring, d.chunk.x, d.chunk.z), self.eye, looks))).filter_map(|d| Some(d.ring - finest(d)?)).collect()
    }

    /// What is loaded of ring `l`: its chunks with a mesh, their triangles and bytes, and the numbers of its octrees.
    pub fn of_ring(&self, l: usize) -> Cost {
        let mut cost = Cost { chunks: 0, triangles: 0, bytes: 0, nodes: 0 };
        for chunk in self.columns.0[l].values().flat_map(|column| column.chunks.values()) {
            cost.nodes += chunk.nodes as u64;
            if let Some(mesh) = &chunk.mesh {
                cost.chunks += 1;
                cost.triangles += mesh.indices() as usize / 3;
                cost.bytes += mesh.bytes();
            }
        }
        cost
    }

    /// How much is loaded: columns, chunks with a mesh, their triangles,
    /// and the bytes all of it takes on the graphics card.
    pub fn loaded(&self) -> (usize, usize, usize, u64) {
        let meshes = || self.columns.values().flat_map(|s| s.chunks.values()).filter_map(|c| c.mesh.as_ref());
        let nodes: u64 = self.columns.values().flat_map(|s| s.chunks.values()).map(|c| c.nodes as u64).sum();
        (self.columns.len(), meshes().count(), meshes().map(|m| m.indices() as usize / 3).sum(), meshes().map(|m| m.bytes()).sum::<u64>() + nodes * 4)
    }
}

/// What a ring costs (`Streamer::of_ring`).
pub struct Cost {
    pub chunks: usize,
    pub triangles: usize,
    /// Of its surfaces, on the graphics card.
    pub bytes: u64,
    /// Of its octrees, there.
    pub nodes: u64,
}
