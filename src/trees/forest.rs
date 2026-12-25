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
//!
//! A square's plants are put on the graphics card when they are found,
//! and never sent again: where all of a square is too far for meshes it
//! is drawn from there, whole, as far pictures (`vs_far` in mesh.wgsl);
//! the squares nearer than that the graphics card goes through plant by
//! plant each frame (tree_culling.rs), and tells which levels of which trees
//! it wanted, which are then read from the store. What is left here is
//! square by square. (Plant by plant here, 0.41 ms a frame flying low
//! over a wood, 812 trees drawn as meshes; 0.4 ms standing at the start
//! and 0.7 running at 7 m/s, for 1.8 and 2.7 when every plant that was
//! drawn was gone through, and sent.)

use crate::trees::bake::{self, LEVELS};
use crate::gpu::tree_culling::{SquareJob, Report, TreeHead};
use crate::gpu::{Plant, Plants, Renderer, TreeMesh};
use crate::world::rings;
use crate::trees;
use glam::{DVec3, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How wide a square of trees is (cm): a chunk of this ring, by whose window the shader tells where the camera is from a square (`vs_far`).
pub const TILE: i32 = rings::CHUNK << SQUARE_RING;
pub const SQUARE_RING: usize = 7;
/// Where a plant is drawn no further it sinks into the ground: from
/// this share of that distance, and gone at this one (`vs_far`).
pub const GOES: (f32, f32) = (0.85, 1.0 + KEPT as f32);

/// A tree keeps its level this far past where the next would take it over, either way (of the distance): one that stands where two levels meet is not drawn as one, then the other, as the camera sways.
pub const KEPT: f64 = 0.04;
/// A level's mesh is let go when no tree round the camera, in view or not, has been near enough for it for this many frames.
const UNUSED: u64 = 600;

/// A tree where it stands.
#[derive(Clone, Copy)]
struct Placed {
    /// Its foot (cm).
    x: f64,
    y: f32,
    z: f64,
    /// Which baked tree, and how it is turned. (The level it was last drawn at is the graphics card's: tree_culling.wgsl.)
    id: u8,
    turn: u8,
}

struct Tile {
    plants: Vec<Placed>,
    /// The same on the graphics card: none if there is no plant.
    sent: Option<Plants>,
    /// How large the largest of them is (`bake::size`).
    largest: f32,
    /// The lowest and the highest foot in it.
    low: f32,
    high: f32,
}

impl Tile {
    /// Puts its plants on the graphics card, in place of those it had there: those of square `place`, drawn as far as level `kind` reaches.
    fn send(&mut self, r: &mut Renderer, kind: usize, (_, tx, tz): (usize, i32, i32)) {
        if let Some(before) = self.sent.take() {
            r.free_plants(before);
        }
        let plants: Vec<Plant> = self.plants.iter().map(|p| plant(p, kind, tx, tz)).collect();
        self.sent = (!plants.is_empty()).then(|| r.upload_plants(&plants));
    }
}

enum MeshState {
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
    meshes: Vec<Option<MeshState>>,
    meshes_asked: Sender<u32>,
    meshes_read: Receiver<(u32, fjall::Slice)>,
    /// The squares the graphics card goes through this frame, and those it draws whole as far pictures (the first plant, how many).
    jobs: Vec<SquareJob>,
    squares: Vec<(u32, u32)>,
    /// The latest of what the graphics card found that has come back (tree_culling.rs); and the last frame something changed that it would find otherwise.
    report: Option<Report>,
    changed: u64,
    frame: u64,
    /// From where, and for how wide a pixel, the squares within reach were last looked for; and how many of them are being found.
    looked: Option<(DVec3, f64)>,
    finding: usize,
    /// How many squares and meshes are still to come.
    waiting: usize,
    /// How long the processor took over the last frame's trees (ms), and how many bytes of meshes are on the graphics card.
    pub took: f32,
    pub bytes: u64,
}

/// The level that reaches as far as a plant `tall` cm high is drawn (`bake::GONE_PIXELS`), in the picture they are made for.
fn gone_level(tall: f32) -> usize {
    (1..=LEVELS).find(|&l| trees::pixel_at(l) >= tall / bake::GONE_PIXELS).unwrap_or(LEVELS)
}

/// What the shader is told of a plant of kind `kind` (the level that reaches as far as it is drawn) in square (tx, tz), for its far picture.
fn plant(p: &Placed, kind: usize, tx: i32, tz: i32) -> Plant {
    let head = &bake::heads()[p.id as usize];
    let foot = [(p.x - tx as f64 * TILE as f64) as f32, p.y, (p.z - tz as f64 * TILE as f64) as f32];
    Plant { foot, far: head.far, square: [tx, tz], which: p.id as u32 | head.bark << 8 | (p.turn as u32 % 4) << 16 | (kind as u32) << 18 }
}

impl Forest {
    /// The trees whose feet are at `feet` (cm) are the land's from now
    /// on: a change by hand has reached each (`Standing::own`), and the
    /// land has just shown them as it makes them. They are drawn from
    /// what was baked of them no more.
    pub fn hand(&mut self, r: &mut Renderer, feet: &[(f64, f64)]) {
        self.handed.extend(feet.iter().map(|&(x, z)| (x as i64, z as i64)));
        for (&place, tile) in self.tiles.iter_mut().filter_map(|(place, tile)| Some((place, tile.as_mut()?))) {
            let before = tile.plants.len();
            tile.plants.retain(|p| !self.handed.contains(&(p.x as i64, p.z as i64)));
            if tile.plants.len() < before {
                tile.send(r, self.kinds[place.0], place);
            }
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
                        Placed { x: p.x, y: p.y - trees::sunk(heads[id].girth), z: p.z, id: id as u8, turn: p.turn }
                    })
                    .collect();
                let (low, high) = plants.iter().fold((f32::MAX, f32::MIN), |(low, high), p| (low.min(p.y), high.max(p.y)));
                let largest = plants.iter().map(|p| bake::size(heads[p.id as usize].far)).fold(0.0, f32::max);
                if found.send(((kind, tx, tz), Tile { plants, sent: None, largest, low, high })).is_err() {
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
        Forest { handed: Default::default(), kinds, pictures, tiles: HashMap::new(), tiles_asked, tiles_found, meshes: (0..bake::count() * LEVELS).map(|_| None).collect(), meshes_asked, meshes_read, jobs: Vec::new(), squares: Vec::new(), report: None, changed: 0, frame: 0, looked: None, finding: 0, waiting: 0, took: 0.0, bytes: 0 }
    }

    /// Every tree is drawn from what was baked of it again: for a new
    /// game, whose land nothing has changed. The trees the old game had
    /// dug into were the land's, and left out of the squares found.
    /// (Called when nothing is being looked for: `whole`.)
    pub fn begin_again(&mut self, r: &mut Renderer) {
        self.handed.clear();
        self.tiles.drain().filter_map(|(_, tile)| tile?.sent).for_each(|plants| r.free_plants(plants));
        self.looked = None;
    }

    /// Whether all that the last frame wanted is there: and that the graphics card has said so, from a frame after the last change.
    pub fn whole(&self) -> bool {
        self.frame > 0 && self.waiting == 0
    }

    /// How many trees in view were last left out as hidden behind nearer things.
    pub fn hidden(&self) -> usize {
        self.report.as_ref().map_or(0, |report| report.hidden as usize)
    }

    /// Of the trees last drawn: how many as meshes, how many as far pictures, and their triangles.
    pub fn shown(&self) -> (usize, usize, usize) {
        let far = self.report.as_ref().map_or(0, |report| report.far as usize) + self.squares.iter().map(|&(_, count)| count as usize).sum::<usize>();
        let (trees, triangles) = self.by_level().iter().fold((0, 0), |(trees, triangles), &(t, tri)| (trees + t as usize, triangles + tri as usize));
        (trees, far, triangles + 2 * far)
    }

    /// Makes the frame's trees ready: those within reach of `eye` and in
    /// the view (`forward`; `widest`: the angle from it to the picture's
    /// corner), each at its level: each level ends where the ring with its
    /// cells does. `pixel`: how far off (cm) a pixel is 1 cm wide. None
    /// drawn where they are not `shown`.
    pub fn frame(&mut self, r: &mut Renderer, eye: DVec3, forward: Vec3, widest: f32, pixel: f64, shown: bool) {
        let started = std::time::Instant::now();
        self.frame += 1;
        self.take_in(r);
        self.hear(r);
        self.look_for_squares(r, eye, pixel);
        self.choose(eye, forward, widest, pixel, shown);
        self.tell(r, eye, forward, widest, pixel);
        self.waiting = self.finding + self.meshes.iter().filter(|mesh| matches!(mesh, Some(MeshState::Asked))).count();
        if !self.jobs.is_empty() && self.report.as_ref().is_none_or(|report| report.frame < self.changed.max(1)) {
            self.waiting += 1;
        }
        if self.frame % 64 == 0 {
            self.let_go(r);
        }
        self.took = started.elapsed().as_secs_f32() * 1e3;
    }

    /// Puts on the graphics card what the threads have found and read since the last frame.
    fn take_in(&mut self, r: &mut Renderer) {
        if !self.pictures.is_empty() {
            r.far_trees(&std::mem::take(&mut self.pictures));
            let heads: Vec<TreeHead> = bake::heads().iter().map(|head| TreeHead { far: head.far, height: head.height, size: bake::size(head.far), last: bake::mesh_last(bake::size(head.far)) as u32, pad: [0; 3] }).collect();
            r.tree_heads(&heads);
        }
        for (place, mut tile) in self.tiles_found.try_iter() {
            // (One handed to the land while the square's plants were being found.)
            tile.plants.retain(|p| !self.handed.contains(&(p.x as i64, p.z as i64)));
            tile.send(r, self.kinds[place.0], place);
            self.tiles.insert(place, Some(tile));
            self.finding -= 1;
            self.changed = self.frame;
        }
        for (which, bytes) in self.meshes_read.try_iter() {
            let (id, l) = (which as usize / LEVELS, which as usize % LEVELS + 1);
            let part: [&[u8]; 6] = bake::heads()[id].parts(l).map(|(at, size)| &bytes[at..at + size]);
            let mesh = r.upload_tree(which, [(part[0], part[1]), (part[2], part[3]), (part[4], part[5])]);
            self.bytes += mesh.bytes();
            self.meshes[which as usize] = Some(MeshState::Here(mesh, self.frame));
            self.changed = self.frame;
        }
    }

    /// The levels the graphics card wanted, read from the store when they are not there; and those it drew, kept.
    fn hear(&mut self, r: &mut Renderer) {
        if let Some(report) = r.tree_report() {
            for (which, mesh) in self.meshes.iter_mut().enumerate() {
                if report.needed[which] == 0 && report.counts[which] == 0 {
                    continue;
                }
                match mesh {
                    Some(MeshState::Here(_, used)) => *used = (*used).max(report.frame),
                    Some(MeshState::Asked) => {}
                    None => {
                        if report.needed[which] != 0 {
                            *mesh = Some(MeshState::Asked);
                            self.meshes_asked.send(which as u32).ok();
                            self.changed = self.frame;
                        }
                    }
                }
            }
            if self.report.as_ref().is_none_or(|before| before.frame < report.frame) {
                self.report = Some(report);
            }
        }
    }

    /// The squares of each kind within reach of its last level, the nearest asked for first; those two squares past it are let go.
    /// (Looked for again when the camera has moved a 64th of a square: they are asked for a good part of a square before they are within reach.)
    fn look_for_squares(&mut self, r: &mut Renderer, eye: DVec3, pixel: f64) {
        let kinds = self.kinds.clone();
        let reach = |kind: usize| trees::pixel_at(kinds[kind]) as f64 * pixel;
        let off = |(_, tx, tz): (usize, i32, i32)| ((tx as f64 + 0.5) * TILE as f64 - eye.x).hypot((tz as f64 + 0.5) * TILE as f64 - eye.z);
        if self.looked.is_some_and(|(from, then)| then == pixel && from.distance(eye) <= TILE as f64 / 64.0) {
            return;
        }
        self.looked = Some((eye, pixel));
        let tile_of = |v: f64| (v / TILE as f64).floor() as i32;
        let mut wanted = Vec::new();
        for kind in 0..kinds.len() {
            let reach = reach(kind);
            let (x0, x1, z0, z1) = (tile_of(eye.x - reach), tile_of(eye.x + reach), tile_of(eye.z - reach), tile_of(eye.z + reach));
            wanted.extend((x0..=x1).flat_map(|tx| (z0..=z1).map(move |tz| (kind, tx, tz))).filter(|&place| off(place) < reach + TILE as f64 && !self.tiles.contains_key(&place)));
        }
        wanted.sort_by(|a, b| off(*a).total_cmp(&off(*b)));
        self.finding += wanted.len();
        for place in wanted {
            self.tiles.insert(place, None);
            self.tiles_asked.send(place).ok();
        }
        self.tiles.retain(|&place, tile| {
            let stays = tile.is_none() || off(place) < reach(place.0) + 3.0 * TILE as f64;
            if !stays && let Some(plants) = tile.as_mut().and_then(|tile| tile.sent.take()) {
                r.free_plants(plants);
            }
            stays
        });
    }

    /// The squares near enough for any of their trees to be a mesh, all of them, in view or not (a tree behind the camera keeps its
    /// level, and its mesh is ready when the camera turns); and those too far for that, drawn whole as far pictures where in view.
    fn choose(&mut self, eye: DVec3, forward: Vec3, widest: f32, pixel: f64, shown: bool) {
        self.jobs.clear();
        self.squares.clear();
        let far_corner = TILE as f32 * std::f32::consts::FRAC_1_SQRT_2;
        let (sin, cos) = widest.sin_cos();
        // (Out of view: a ball all of which is further from the way the camera looks than the picture's corner.)
        let unseen = |middle: Vec3, radius: f32| {
            let along = middle.dot(forward);
            (middle.length_squared() - along * along).max(0.0).sqrt() * cos - along * sin > radius
        };
        let mut plants = 0;
        for (&(_, tx, tz), tile) in self.tiles.iter().filter(|_| shown).filter_map(|(place, tile)| Some((place, tile.as_ref()?))) {
            let Some(sent) = &tile.sent else { continue };
            // (All of it further than its largest plant is a mesh: far pictures, all of it.)
            let nearest = |from: i32, at: f64| (from as f64 * TILE as f64 - at).max(at - (from + 1) as f64 * TILE as f64).max(0.0);
            if nearest(tx, eye.x).hypot(nearest(tz, eye.z)) > tile.largest as f64 / bake::FAR_PIXELS as f64 * pixel * (1.0 + KEPT) {
                let centre = (DVec3::new((tx as f64 + 0.5) * TILE as f64, ((tile.low + tile.high) * 0.5 + trees::TALLEST * 0.5) as f64, (tz as f64 + 0.5) * TILE as f64) - eye).as_vec3();
                if !unseen(centre, far_corner.hypot((tile.high - tile.low + trees::TALLEST) * 0.5) + trees::TALLEST) {
                    self.squares.push((sent.first, sent.count));
                }
                continue;
            }
            self.jobs.push(SquareJob { first: sent.first, count: sent.count, scratch: plants, pad: 0 });
            plants += sent.count;
        }
        if self.jobs.is_empty() {
            // (Nothing for the graphics card to choose among, nor to want.)
            self.report = None;
            self.changed = 0;
        }
    }

    /// Has the graphics card choose among them.
    fn tell(&mut self, r: &mut Renderer, eye: DVec3, forward: Vec3, widest: f32, pixel: f64) {
        let (sin, cos) = widest.sin_cos();
        let tile_of = |v: f64| (v / TILE as f64).floor();
        let (ex, ez) = (tile_of(eye.x), tile_of(eye.z));
        let ends: [f32; 12] = std::array::from_fn(|l| if l <= LEVELS { rings::reach_cm(l) as f32 } else { 0.0 });
        let reaches: [f32; 12] = std::array::from_fn(|l| if l <= LEVELS { (trees::pixel_at(l) as f64 * pixel) as f32 } else { 0.0 });
        let told = crate::gpu::tree_culling::CullFrame {
            eye_square: [ex as i32, ez as i32],
            pixel: pixel as f32,
            jobs: 0,
            eye: [(eye.x - ex * TILE as f64) as f32, eye.y as f32, (eye.z - ez * TILE as f64) as f32, cos],
            forward: forward.extend(sin).to_array(),
            ends,
            reach: reaches,
        };
        r.trees(told, &self.jobs, &self.squares, self.frame);
    }

    /// The meshes that nothing has been drawn as, nor wanted, for a while are let go.
    fn let_go(&mut self, r: &mut Renderer) {
        for (which, kept) in self.meshes.iter_mut().enumerate().filter(|(_, mesh)| matches!(mesh, Some(MeshState::Here(_, used)) if used + UNUSED < self.frame)) {
            if let Some(MeshState::Here(mesh, _)) = kept.take() {
                self.bytes -= mesh.bytes();
                r.free_tree(which as u32, mesh);
            }
        }
    }

    /// Of the last frame the graphics card has told of, level by level: how many trees were drawn at it, and their triangles.
    pub fn by_level(&self) -> [(u32, u64); LEVELS] {
        let mut levels = [(0, 0); LEVELS];
        let Some(report) = &self.report else { return levels };
        for (which, &count) in report.counts.iter().enumerate().filter(|(_, count)| **count > 0) {
            if let Some(MeshState::Here(mesh, _)) = &self.meshes[which] {
                let level = &mut levels[which % LEVELS];
                *level = (level.0 + count, level.1 + mesh.indices() as u64 / 3 * count as u64);
            }
        }
        levels
    }
}
