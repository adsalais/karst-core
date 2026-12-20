//! The land's trees drawn from what was baked of them (bake.rs):
//! where each stands round the camera, which level of it is drawn
//! there, and the levels' meshes, read from the world's store when
//! first wanted and kept on the graphics card while they are drawn.
//!
//! The land is cut into squares, `TILE` wide. The trees of a square
//! (`trees::baked_plants`) are found once, by threads of its own, when
//! the square comes within reach of where its plants are drawn, and
//! kept until it is well out of it: the layers that grow tall apart
//! from those that stay small (`Forest::kinds`), each as far as its
//! tallest plant is drawn. (All of a square's plants together, as far
//! as the tall trees are drawn: 249 000 plants gone through each frame
//! for 27 000 drawn, 2.6 to 3.3 ms of it.)
//!
//! Every plant is drawn by one rule, by how large it is on the screen
//! (`bake::FAR_PIXELS`, `GONE_PIXELS`): near, the mesh of its level;
//! where it is small, its far picture (`bake::far`), which is always
//! there; and no further than where it is a few pixels high, sinking
//! into the ground over the last of the way (`GOES`). While a mesh is
//! being read the plant is drawn as the next coarser one that is
//! there, or as its picture, never left out.

use crate::bake::{self, LEVELS};
use crate::gpu::{Instance, Renderer, TreeDraw, TreeMesh};
use crate::rings;
use crate::trees;
use glam::{DVec3, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How wide a square of trees is (cm).
const TILE: i32 = 8192;
/// Where a plant is drawn no further it sinks into the ground: from
/// this share of that distance, and gone at 1 + `KEPT` of it.
const GOES: f64 = 0.85;

/// A tree keeps its level this far past where the next would take it over, either way (of the distance): one that stands where two levels meet is not drawn as one, then the other, as the camera sways.
const KEPT: f64 = 0.04;
/// A level's mesh is let go when no tree round the camera, in view or not, has been near enough for it for this many frames.
const UNUSED: u64 = 600;

/// A tree where it stands.
#[derive(Clone, Copy)]
struct Placed {
    /// Its foot (cm).
    x: f64,
    y: f32,
    z: f64,
    /// Which baked tree, and how it is turned.
    id: u16,
    turn: u8,
    /// The level it was last drawn at (0: not yet), and whether as its far picture.
    level: u8,
    far: bool,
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
    /// Where the feet are of the trees handed to the land while the program runs (`hand`).
    handed: std::collections::HashSet<(i64, i64)>,
    /// The trees' far pictures, until the first frame gives them to the graphics card.
    pictures: Vec<Vec<u8>>,
    /// The plants by how far their layer's tallest is drawn: the level that reaches that far, for each kind. Each kind has its own squares.
    kinds: Vec<usize>,
    /// By kind (its place in `kinds`) and square: none while it is being found.
    tiles: HashMap<(usize, i32, i32), Option<Tile>>,
    tiles_asked: Sender<(usize, i32, i32)>,
    tiles_found: Receiver<((usize, i32, i32), Tile)>,
    /// Each level of each tree (`bake::id` times `LEVELS`, and the level less one).
    meshes: Vec<Option<Mesh>>,
    meshes_asked: Sender<u32>,
    meshes_read: Receiver<(u32, fjall::Slice)>,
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

/// The level that reaches as far as a plant `tall` cm high is drawn (`bake::GONE_PIXELS`; a pixel is 2 cells / `rings::pixels` wide where a level ends).
fn gone_level(tall: f32) -> usize {
    (1..=LEVELS).find(|&l| 2.0 * rings::cell(l) as f32 / rings::pixels() >= tall / bake::GONE_PIXELS).unwrap_or(LEVELS)
}

impl Forest {
    /// The trees whose feet are at `feet` (cm) are the land's from now
    /// on: a change by hand has reached each (`Standing::own`), and the
    /// land has just shown them as it makes them. They are drawn from
    /// what was baked of them no more.
    pub fn hand(&mut self, feet: &[(f64, f64)]) {
        self.handed.extend(feet.iter().map(|&(x, z)| (x as i64, z as i64)));
        for tile in self.tiles.values_mut().flatten() {
            tile.plants.retain(|p| !self.handed.contains(&(p.x as i64, p.z as i64)));
        }
    }

    /// The baked trees, whose far pictures are `pictures` (`bake::open`).
    pub fn new(pictures: Vec<Vec<u8>>) -> Forest {
        let heads = bake::heads();
        // The kinds: the levels as far as which the layers' tallest plants are drawn, each once.
        let mut kinds: Vec<usize> = (0..=255u8).filter_map(trees::layer_tallest).map(gone_level).collect();
        kinds.sort();
        kinds.dedup();
        // The threads that find a square's trees: two, the nearest square asked for first.
        let (tiles_asked, asked) = channel::<(usize, i32, i32)>();
        let (found, tiles_found) = channel();
        let asked = Arc::new(std::sync::Mutex::new(asked));
        for _ in 0..2 {
            let (asked, found, kinds) = (asked.clone(), found.clone(), kinds.clone());
            // (The kind a layer's plants are of: the first whose level reaches as far as the layer's tallest is drawn.)
            let kind_of = move |layer: u8| trees::layer_tallest(layer).map(|tallest| kinds.iter().position(|&l| l >= gone_level(tallest)).unwrap_or(kinds.len() - 1));
            std::thread::Builder::new().name("forest".into()).spawn(move || loop {
                let Ok((kind, tx, tz)) = asked.lock().unwrap().recv() else { break };
                let plants: Vec<Placed> = trees::baked_plants(&|layer| kind_of(layer) == Some(kind), 1, false, (tx * TILE, tz * TILE), ((tx + 1) * TILE, (tz + 1) * TILE))
                    .into_iter()
                    // (Not one a change by hand reaches: the land makes it, `Standing::own`.)
                    .filter(|p| !p.own)
                    .map(|p| {
                        let id = bake::id(p.species, p.seed, p.stage);
                        Placed { x: p.x, y: p.y - heads[id].girth.min(20.0), z: p.z, id: id as u16, turn: p.turn, level: 0, far: false }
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
        std::thread::Builder::new().name("baked".into()).spawn(move || {
            while let Ok(which) = asked.recv() {
                if read.send((which, bake::mesh(which as usize / LEVELS, which as usize % LEVELS + 1))).is_err() {
                    break;
                }
            }
        }).expect("start a thread");
        Forest { handed: Default::default(), kinds, pictures, tiles: HashMap::new(), tiles_asked, tiles_found, meshes: (0..bake::count() * LEVELS).map(|_| None).collect(), meshes_asked, meshes_read, standing: Vec::new(), far: Vec::new(), drawn: Vec::new(), frame: 0, waiting: 0, took: 0.0, bytes: 0 }
    }

    /// Every tree is drawn from what was baked of it again: for a new
    /// game, whose land nothing has changed. The trees the old game had
    /// dug into were the land's, and left out of the squares found.
    /// (Called when nothing is being looked for: `whole`.)
    pub fn begin_again(&mut self) {
        self.handed.clear();
        self.tiles.clear();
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
        for (place, mut tile) in self.tiles_found.try_iter() {
            // (One handed to the land while the square's plants were being found.)
            tile.plants.retain(|p| !self.handed.contains(&(p.x as i64, p.z as i64)));
            self.tiles.insert(place, Some(tile));
        }
        for (which, bytes) in self.meshes_read.try_iter() {
            let (id, l) = (which as usize / LEVELS, which as usize % LEVELS + 1);
            let part: [&[u8]; 6] = bake::heads()[id].parts(l).map(|(at, size)| &bytes[at..at + size]);
            let mesh = r.upload_tree([(part[0], part[1]), (part[2], part[3]), (part[4], part[5])]);
            self.bytes += mesh.bytes();
            self.meshes[which as usize] = Some(Mesh::Here(mesh, self.frame));
        }
        // The squares of each kind within reach of its last level, the nearest asked for first; those two squares past it are let go.
        let kinds = self.kinds.clone();
        let reach = |kind: usize| (hand_over * rings::cell(kinds[kind]) as f32) as f64;
        let tile_of = |v: f64| (v / TILE as f64).floor() as i32;
        let off = |(_, tx, tz): (usize, i32, i32)| ((tx as f64 + 0.5) * TILE as f64 - eye.x).hypot((tz as f64 + 0.5) * TILE as f64 - eye.z);
        let mut wanted = Vec::new();
        for kind in 0..kinds.len() {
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
        let (heads, mut found) = (bake::heads(), Vec::<(u32, Instance)>::new());
        self.far.clear();
        let mut counts = vec![0u32; bake::count() * LEVELS];
        let far_corner = TILE as f32 * std::f32::consts::FRAC_1_SQRT_2;
        // (Out of view: a ball all of which is further from the way the camera looks than the picture's corner.)
        let (sin, cos) = widest.sin_cos();
        let unseen = |middle: Vec3, radius: f32| {
            let along = middle.dot(forward);
            (middle.length_squared() - along * along).max(0.0).sqrt() * cos - along * sin > radius
        };
        // (How far off a pixel is 1 cm wide.)
        let pixel = hand_over as f64 * rings::pixels() as f64 / 2.0;
        // (How far off a tree may be and still be a mesh: the largest there is.)
        let meshes_to = heads.iter().map(|head| bake::size(head.far)).fold(0.0, f32::max) as f64 / bake::FAR_PIXELS as f64 * pixel * (1.0 + KEPT);
        for (&(kind, tx, tz), tile) in self.tiles.iter_mut().filter_map(|(place, tile)| Some((place, tile.as_mut()?))) {
            if tile.plants.is_empty() {
                continue;
            }
            let centre = (DVec3::new((tx as f64 + 0.5) * TILE as f64, ((tile.low + tile.high) * 0.5 + trees::TALLEST * 0.5) as f64, (tz as f64 + 0.5) * TILE as f64) - eye).as_vec3();
            // Out of view, a tree near enough to be a mesh has it ready all the same. Those behind the camera were let go
            // after `UNUSED` frames, and those it had never looked at not asked for: on turning half round, 68 to 409 trees
            // were drawn as their pictures for one or two frames (25 to 56 ms), until their meshes had come.
            let behind = unseen(centre, far_corner.hypot((tile.high - tile.low + trees::TALLEST) * 0.5) + trees::TALLEST);
            if behind && off((kind, tx, tz)) > meshes_to.min(reach(kind)) + far_corner as f64 {
                continue;
            }
            for p in tile.plants.iter_mut() {
                let head = &heads[p.id as usize];
                // (How far the nearest of it is: its foot, its top, or what is level with the camera.)
                let rel = DVec3::new(p.x - eye.x, p.y as f64 - eye.y, p.z - eye.z);
                let up = (-rel.y).clamp(0.0, head.height as f64);
                let far = (rel + DVec3::Y * up).length();
                // By its size: no further than where it is a few pixels high, and its picture from where it is small.
                let size = bake::size(head.far) as f64;
                let gone_at = (size / bake::GONE_PIXELS as f64 * pixel).min(reach(kind));
                if far > gone_at * (1.0 + KEPT) {
                    p.level = 0;
                    continue;
                }
                let far_at = size / bake::FAR_PIXELS as f64 * pixel;
                p.far = far > far_at * if p.level == 0 { 1.0 } else if p.far { 1.0 - KEPT } else { 1.0 + KEPT };
                let mut level = p.level as usize;
                if level == 0 {
                    level = (1..=LEVELS).find(|&l| far <= ends[l]).unwrap_or(LEVELS);
                }
                while level < LEVELS && far > ends[level] * (1.0 + KEPT) {
                    level += 1;
                }
                while level > 1 && far < ends[level - 1] * (1.0 - KEPT) {
                    level -= 1;
                }
                p.level = level as u8;
                let behind = behind || unseen((rel + DVec3::Y * head.far[1] as f64 * 0.5).as_vec3(), head.far[1].max(head.far[0]) + trees::CARD_OUT);
                if behind && p.far {
                    continue;
                }
                // Its level's mesh, or while that is being read the next coarser one that is there; or its far picture.
                let last = bake::mesh_last(size as f32);
                let wanted = p.id as u32 * LEVELS as u32 + level.min(last) as u32 - 1;
                let mut which = None;
                for l in level.min(last)..=if p.far { 0 } else { last } {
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
                if behind {
                    continue;
                }
                let Some((mesh, l)) = which else {
                    let left = 1.0 - crate::terrain::smoothstep(GOES as f32, 1.0 + KEPT as f32, (far / gone_at) as f32);
                    self.far.push(Instance { chunk: [rel.x as f32, rel.y as f32, rel.z as f32, (p.id as u32 + 256 * head.bark) as f32], ring: [level as f32, head.far[0] * left, head.far[1] * left, p.turn as f32] });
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
