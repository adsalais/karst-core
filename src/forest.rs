//! The land's trees drawn from what was baked of them (bake.rs,
//! `--baked`): where each stands round the camera, which level of it
//! is drawn there, and the levels' meshes, read from the folder when
//! first wanted and kept on the graphics card while they are drawn.
//!
//! The land is cut into squares, `TILE` wide. The trees of a square
//! (`trees::baked_plants`) are found once, by threads of its own, when
//! the square comes within reach of the last level that draws them,
//! and kept until it is well out of it: the tall trees, the young ones
//! and bushes, and the ferns apart (`KINDS`), each as far as it is
//! drawn. (All of a square's plants together, as far as the tall
//! trees are drawn: 249 000 plants gone through each frame for 27 000
//! drawn, 2.6 to 3.3 ms of it.)
//!
//! Near, a plant is the mesh of its level; further, its far picture
//! (`bake::far`), which is always there: while a mesh is being read
//! the plant is drawn as the next coarser one that is, or as its
//! picture, never left out. Where it is drawn no further it does not
//! go at once: it sinks into the ground over the last of the way
//! (`GOES`). (A bush was there or not, at 55 m.) Every frame each tree in view is given its
//! level by how far it is, and the trees are sent to the graphics
//! card sorted by mesh: one draw for all that stand as one mesh.

use crate::bake::{self, Head, LEVELS};
use crate::gpu::{Instance, Renderer, TreeDraw, TreeMesh};
use crate::rings;
use crate::trees;
use glam::{DVec3, Vec3};
use std::collections::HashMap;
use std::io::{Read, Seek};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How wide a square of trees is (cm).
const TILE: i32 = 8192;
/// The last level each of the land's layers is drawn at
/// (`trees::LAYERS`: the old trees, the canopy, the young trees, the
/// bushes, the birches, the ferns), about where its tallest is four
/// pixels high; a tree planted by hand, as the tall ones. Up to the
/// level whose cells show the layer in the land
/// (`trees::layer_shown_to`), and no further than `bake::FAR_FROM`,
/// its plants are meshes; from there to this, their far pictures.
const LAST: [usize; 6] = [LEVELS, LEVELS, 6, 6, LEVELS, 4];
/// The plants by the last level that draws them: each kind has its
/// own squares, as far as that level reaches.
const KINDS: [usize; 3] = [LEVELS, 6, 4];
/// Where a plant is drawn no further it sinks into the ground: from
/// this share of that distance, and gone at 1 + `KEPT` of it.
const GOES: f64 = 0.85;

/// A tree keeps its level this far past where the next would take it over, either way (of the distance): one that stands where two levels meet is not drawn as one, then the other, as the camera sways.
const KEPT: f64 = 0.04;
/// A level's mesh is let go when no tree has been drawn as it for this many frames.
const UNUSED: u64 = 600;

/// A tree where it stands.
#[derive(Clone, Copy)]
struct Placed {
    /// Its foot (cm).
    x: f64,
    y: f32,
    z: f64,
    /// Which baked tree, how it is turned, the coarsest level it is drawn as a mesh at, and the coarsest at all.
    id: u16,
    turn: u8,
    mesh_last: u8,
    last: u8,
    /// The level it was last drawn at (0: not yet).
    level: u8,
}

struct Tile {
    plants: Vec<Placed>,
    /// The lowest and the highest foot in it.
    low: f32,
    high: f32,
}

enum Mesh {
    Asked,
    Here(TreeMesh, u64),
}

pub struct Forest {
    heads: Arc<Vec<Head>>,
    /// The trees' far pictures, until the first frame gives them to the graphics card.
    pictures: Vec<Vec<u8>>,
    /// By kind (`KINDS`) and square: none while it is being found.
    tiles: HashMap<(usize, i32, i32), Option<Tile>>,
    tiles_asked: Sender<(usize, i32, i32)>,
    tiles_found: Receiver<((usize, i32, i32), Tile)>,
    /// Each level of each tree (`bake::id` times `LEVELS`, and the level less one).
    meshes: Vec<Option<Mesh>>,
    meshes_asked: Sender<u32>,
    meshes_read: Receiver<(u32, Vec<u8>)>,
    /// The frame's trees, sorted by mesh, and for each mesh drawn which of them are its; after them, those drawn as their far pictures (`far`, before they are put there).
    standing: Vec<Instance>,
    far: Vec<Instance>,
    drawn: Vec<(u32, std::ops::Range<u32>)>,
    frame: u64,
    /// How many squares and meshes are still to come.
    waiting: usize,
    /// How long the last frame's sorting took (ms), and how many bytes of meshes are on the graphics card.
    pub took: f32,
    pub bytes: u64,
}

/// Where a level's parts are in a tree's file: its wood's vertices and indices, its cards' and its masses', each from which byte and how many.
fn parts(head: &Head, l: usize) -> [(u64, u64); 6] {
    let sizes = |counts: &[u32; 6]| [counts[0] as u64 * size_of::<bake::WoodVertex>() as u64, counts[1] as u64 * 4, counts[2] as u64 * size_of::<crate::mesh::Vertex>() as u64, counts[3] as u64 * 4, counts[4] as u64 * size_of::<crate::mesh::Vertex>() as u64, counts[5] as u64 * 4];
    let mut at = size_of::<Head>() as u64 + head.counts[..l - 1].iter().map(|counts| sizes(counts).iter().sum::<u64>()).sum::<u64>();
    sizes(&head.counts[l - 1]).map(|size| {
        at += size;
        (at - size, size)
    })
}

impl Forest {
    /// The baked trees of `folder`. An error says what is wrong with it.
    pub fn new(folder: &std::path::Path) -> Result<Forest, String> {
        let said = std::fs::read_to_string(folder.join("baked.txt")).map_err(|e| format!("{}: {e}", folder.join("baked.txt").display()))?;
        if said.trim() != format!("pixels {}", rings::pixels()) {
            return Err(format!("the trees of {} were baked for `{}`, and a ring hands over at {} pixels a cell", folder.display(), said.trim(), rings::pixels()));
        }
        let (mut heads, mut pictures) = (Vec::new(), Vec::new());
        for id in 0..bake::count() {
            let mut head = Head { magic: 0, girth: 0.0, height: 0.0, spread: 0.0, far: [0.0; 2], counts: [[0; 6]; LEVELS] };
            let file = bake::file(folder, id);
            let mut from = std::fs::File::open(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            from.read_exact(bytemuck::bytes_of_mut(&mut head)).map_err(|e| format!("{}: {e}", file.display()))?;
            if head.magic != bake::MAGIC {
                return Err(format!("{} is not a baked tree, or one baked by another version: bake them again (--bake)", file.display()));
            }
            // (Its far pictures: after the last level.)
            let last = parts(&head, LEVELS)[5];
            let mut picture = vec![0; bake::FAR_BYTES];
            from.seek(std::io::SeekFrom::Start(last.0 + last.1)).and_then(|_| from.read_exact(&mut picture)).map_err(|e| format!("{}: {e}", file.display()))?;
            pictures.push(picture);
            heads.push(head);
        }
        let heads = Arc::new(heads);
        // The threads that find a square's trees: two, the nearest square asked for first.
        let (tiles_asked, asked) = channel::<(usize, i32, i32)>();
        let (found, tiles_found) = channel();
        let asked = Arc::new(std::sync::Mutex::new(asked));
        for _ in 0..2 {
            let (asked, found, heads) = (asked.clone(), found.clone(), heads.clone());
            std::thread::Builder::new().name("forest".into()).spawn(move || loop {
                let Ok((kind, tx, tz)) = asked.lock().unwrap().recv() else { break };
                let last = |layer: u8| LAST.get(layer as usize).copied().unwrap_or(LEVELS);
                let plants: Vec<Placed> = trees::baked_plants(&|layer| last(layer) == KINDS[kind], 1, false, (tx * TILE, tz * TILE), ((tx + 1) * TILE, (tz + 1) * TILE))
                    .into_iter()
                    .map(|p| {
                        let id = bake::id(p.species, p.seed, p.stage);
                        let shown = (1..=LEVELS).rev().find(|&l| rings::cell(l) as f32 <= trees::layer_shown_to(p.layer)).unwrap_or(1);
                        Placed { x: p.x, y: p.y - heads[id].girth.min(20.0), z: p.z, id: id as u16, turn: p.turn, mesh_last: shown.min(bake::FAR_FROM - 1).min(last(p.layer)) as u8, last: last(p.layer) as u8, level: 0 }
                    })
                    .collect();
                let (low, high) = plants.iter().fold((f32::MAX, f32::MIN), |(low, high), p| (low.min(p.y), high.max(p.y)));
                if found.send(((kind, tx, tz), Tile { plants, low, high })).is_err() {
                    break;
                }
            }).expect("start a thread");
        }
        // The thread that reads the meshes: a level of a tree, whole.
        let (meshes_asked, asked) = channel::<u32>();
        let (read, meshes_read) = channel();
        let (folder, of) = (folder.to_path_buf(), heads.clone());
        std::thread::Builder::new().name("baked".into()).spawn(move || {
            while let Ok(which) = asked.recv() {
                let (id, l) = (which as usize / LEVELS, which as usize % LEVELS + 1);
                let parts = parts(&of[id], l);
                let mut bytes = vec![0; parts.iter().map(|part| part.1).sum::<u64>() as usize];
                let done = std::fs::File::open(bake::file(&folder, id)).and_then(|mut f| f.seek(std::io::SeekFrom::Start(parts[0].0)).and_then(|_| f.read_exact(&mut bytes)));
                done.unwrap_or_else(|e| panic!("{}: {e}", bake::file(&folder, id).display()));
                if read.send((which, bytes)).is_err() {
                    break;
                }
            }
        }).expect("start a thread");
        Ok(Forest { pictures, heads, tiles: HashMap::new(), tiles_asked, tiles_found, meshes: (0..bake::count() * LEVELS).map(|_| None).collect(), meshes_asked, meshes_read, standing: Vec::new(), far: Vec::new(), drawn: Vec::new(), frame: 0, waiting: 0, took: 0.0, bytes: 0 })
    }

    /// Whether all that the last frame wanted is there.
    pub fn whole(&self) -> bool {
        self.frame > 0 && self.waiting == 0
    }

    /// Makes the frame's trees ready: those within reach of `eye` and in
    /// the view (`forward`; `widest`: the angle from it to the picture's
    /// corner), each at its level, where a level hands over at `hand_over`
    /// of its cells.
    pub fn frame(&mut self, r: &mut Renderer, eye: DVec3, forward: Vec3, widest: f32, hand_over: f32) {
        let started = std::time::Instant::now();
        self.frame += 1;
        if !self.pictures.is_empty() {
            r.far_trees(&std::mem::take(&mut self.pictures));
        }
        for (place, tile) in self.tiles_found.try_iter() {
            self.tiles.insert(place, Some(tile));
        }
        for (which, bytes) in self.meshes_read.try_iter() {
            let (id, l) = (which as usize / LEVELS, which as usize % LEVELS + 1);
            let first = parts(&self.heads[id], l)[0].0;
            let part: [&[u8]; 6] = parts(&self.heads[id], l).map(|(at, size)| &bytes[(at - first) as usize..(at - first + size) as usize]);
            let mesh = r.upload_tree([(part[0], part[1]), (part[2], part[3]), (part[4], part[5])]);
            self.bytes += mesh.bytes();
            self.meshes[which as usize] = Some(Mesh::Here(mesh, self.frame));
        }
        // The squares of each kind within reach of its last level, the nearest asked for first; those two squares past it are let go.
        let reach = |kind: usize| (hand_over * rings::cell(KINDS[kind]) as f32) as f64;
        let tile_of = |v: f64| (v / TILE as f64).floor() as i32;
        let off = |(_, tx, tz): (usize, i32, i32)| ((tx as f64 + 0.5) * TILE as f64 - eye.x).hypot((tz as f64 + 0.5) * TILE as f64 - eye.z);
        let mut wanted = Vec::new();
        for kind in 0..KINDS.len() {
            let reach = reach(kind);
            let (x0, x1, z0, z1) = (tile_of(eye.x - reach), tile_of(eye.x + reach), tile_of(eye.z - reach), tile_of(eye.z + reach));
            wanted.extend((x0..=x1).flat_map(|tx| (z0..=z1).map(move |tz| (kind, tx, tz))).filter(|&place| off(place) < reach + TILE as f64 && !self.tiles.contains_key(&place)));
        }
        wanted.sort_by(|a, b| off(*a).total_cmp(&off(*b)));
        for place in wanted {
            self.tiles.insert(place, None);
            self.tiles_asked.send(place).ok();
        }
        self.tiles.retain(|&place, tile| tile.is_none() || off(place) < reach(place.0) + 3.0 * TILE as f64);
        self.waiting = self.tiles.values().filter(|tile| tile.is_none()).count();
        // Each tree in view: its level, and which mesh that is.
        let ends: [f64; LEVELS + 1] = std::array::from_fn(|l| hand_over as f64 * rings::cell(l) as f64);
        let mut found: Vec<(u32, Instance)> = Vec::new();
        self.far.clear();
        let mut counts = vec![0u32; bake::count() * LEVELS];
        let far_corner = TILE as f32 * std::f32::consts::FRAC_1_SQRT_2;
        // (Out of view: a ball all of which is further from the way the camera looks than the picture's corner.)
        let (sin, cos) = widest.sin_cos();
        let unseen = |middle: Vec3, radius: f32| {
            let along = middle.dot(forward);
            (middle.length_squared() - along * along).max(0.0).sqrt() * cos - along * sin > radius
        };
        for (&(_, tx, tz), tile) in self.tiles.iter_mut().filter_map(|(place, tile)| Some((place, tile.as_mut()?))) {
            if tile.plants.is_empty() {
                continue;
            }
            let centre = (DVec3::new((tx as f64 + 0.5) * TILE as f64, ((tile.low + tile.high) * 0.5 + trees::TALLEST * 0.5) as f64, (tz as f64 + 0.5) * TILE as f64) - eye).as_vec3();
            if unseen(centre, far_corner.hypot((tile.high - tile.low + trees::TALLEST) * 0.5) + trees::TALLEST) {
                continue;
            }
            for p in tile.plants.iter_mut() {
                let head = &self.heads[p.id as usize];
                // (How far the nearest of it is: its foot, its top, or what is level with the camera.)
                let rel = DVec3::new(p.x - eye.x, p.y as f64 - eye.y, p.z - eye.z);
                let up = (-rel.y).clamp(0.0, head.height as f64);
                let far = (rel + DVec3::Y * up).length();
                let mut level = p.level as usize;
                if level == 0 {
                    level = (1..=LEVELS).find(|&l| far <= ends[l]).unwrap_or(LEVELS + 1);
                }
                while level <= LEVELS && far > ends[level] * (1.0 + KEPT) {
                    level += 1;
                }
                while level > 1 && far < ends[level - 1] * (1.0 - KEPT) {
                    level -= 1;
                }
                p.level = level.min(LEVELS + 1) as u8;
                if level > p.last as usize {
                    continue;
                }
                if unseen((rel + DVec3::Y * head.height as f64 * 0.5).as_vec3(), head.height.max(head.spread) + trees::CARD_OUT) {
                    continue;
                }
                // (Its level, or while that is being read the next coarser one that is there; or its far picture.)
                let wanted = p.id as u32 * LEVELS as u32 + level as u32 - 1;
                let mut which = None;
                for l in level..=p.mesh_last as usize {
                    let mesh = p.id as u32 * LEVELS as u32 + l as u32 - 1;
                    match &mut self.meshes[mesh as usize] {
                        Some(Mesh::Here(_, used)) => {
                            *used = self.frame;
                            which = Some((mesh, l));
                            break;
                        }
                        Some(Mesh::Asked) => {}
                        none if mesh == wanted => {
                            *none = Some(Mesh::Asked);
                            self.meshes_asked.send(mesh).ok();
                        }
                        None => {}
                    }
                }
                let Some((mesh, l)) = which else {
                    let left = 1.0 - crate::terrain::smoothstep(GOES as f32, 1.0 + KEPT as f32, (far / ends[p.last as usize]) as f32);
                    // (And whether its leaves go as cards do: `VFar` in mesh.wgsl.)
                    let as_cards = if (p.mesh_last as usize) < bake::MASS_FROM { 256.0 } else { 0.0 };
                    self.far.push(Instance { chunk: [rel.x as f32, rel.y as f32, rel.z as f32, p.id as f32 + as_cards], ring: [level as f32, head.far[0] * left, head.far[1] * left, p.turn as f32] });
                    continue;
                };
                counts[mesh as usize] += 1;
                found.push((mesh, Instance { chunk: [rel.x as f32, rel.y as f32, rel.z as f32, rings::cell(l) as f32], ring: [l as f32, 0.0, 1.0, p.turn as f32] }));
            }
        }
        self.waiting += self.meshes.iter().filter(|mesh| matches!(mesh, Some(Mesh::Asked))).count();
        // Sorted by mesh: each mesh's trees one after the other.
        let mut first = vec![0u32; counts.len()];
        let mut sum = 0;
        self.drawn.clear();
        for (mesh, &count) in counts.iter().enumerate() {
            first[mesh] = sum;
            if count > 0 {
                self.drawn.push((mesh as u32, sum..sum + count));
            }
            sum += count;
        }
        self.standing.clear();
        self.standing.resize(found.len(), Instance { chunk: [0.0; 4], ring: [0.0; 4] });
        for (mesh, instance) in found {
            self.standing[first[mesh as usize] as usize] = instance;
            first[mesh as usize] += 1;
        }
        self.standing.extend_from_slice(&self.far);
        // The meshes that nothing has been drawn as for a while are let go.
        if self.frame % 64 == 0 {
            for kept in self.meshes.iter_mut().filter(|mesh| matches!(mesh, Some(Mesh::Here(_, used)) if used + UNUSED < self.frame)) {
                if let Some(Mesh::Here(mesh, _)) = kept.take() {
                    self.bytes -= mesh.bytes();
                    r.free_tree(mesh);
                }
            }
        }
        self.took = started.elapsed().as_secs_f32() * 1e3;
    }

    /// How many of the last frame's trees were drawn as their far pictures.
    pub fn far(&self) -> usize {
        self.far.len()
    }

    /// Of the last frame, level by level: how many trees were drawn at it, and their triangles.
    pub fn by_level(&self) -> [(u32, u64); LEVELS] {
        let mut levels = [(0, 0); LEVELS];
        for (which, standing) in &self.drawn {
            if let Some(Mesh::Here(mesh, _)) = &self.meshes[*which as usize] {
                let level = &mut levels[*which as usize % LEVELS];
                *level = (level.0 + standing.len() as u32, level.1 + mesh.indices() as u64 / 3 * standing.len() as u64);
            }
        }
        levels
    }

    /// The frame's trees, as `Renderer::render` takes them: all of them, which each mesh is drawn for, and which are far pictures.
    pub fn draws(&self) -> (&[Instance], Vec<TreeDraw<'_>>, std::ops::Range<u32>) {
        let draws = self.drawn.iter().filter_map(|(which, standing)| match &self.meshes[*which as usize] {
            Some(Mesh::Here(mesh, _)) => Some(TreeDraw { mesh, standing: standing.clone() }),
            _ => None,
        });
        // (The nearest levels first: what is behind something drawn already is thrown out by its depth before its pixels are worked out, and a leaf card's are dear.)
        let mut draws: Vec<_> = draws.collect();
        draws.sort_by_key(|draw| self.standing[draw.standing.start as usize].ring[0] as u32);
        (&self.standing, draws, (self.standing.len() - self.far.len()) as u32..self.standing.len() as u32)
    }
}
