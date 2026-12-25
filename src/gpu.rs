//! The graphics card's side: the chunks' meshes and octrees, and a frame's
//! passes. The mesh pass draws what is seen in each pixel (where,
//! facing which way, made of what) and traces nothing; the first rays find
//! the sun's light for one pixel in four (or as `SHADOWS` has it); the light pass sends a ray for
//! the others where those do not agree, and gives each pixel its colour (the voxel
//! view takes its place, and draws the octrees themselves); the display
//! pass shows the result, in the window or in a picture, with what is
//! written over it.

use crate::hud::{self, Hud, Screen};
use crate::mesh::{Mesh, Vertex};
use crate::rings::{self, RINGS};
use crate::stream;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Mat4, Vec2, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use winit::window::Window;

/// The picture before anything is written over it.
const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// What the mesh pass draws: where each pixel's surface is, from the camera
/// (cm), with a cell's width there (0: the sky); and which way it faces,
/// with its material.
const PLACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const FACING: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The picture as the frames so far have made it (taa.wgsl): finer than
/// the screen's 256 levels, or a blend of a few thousandths a frame would
/// never get anywhere.
const KEPT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// How many rays the sun's shadows may be made of, by name: one for a
/// pixel in so many across the picture and so many down (first.wgsl),
/// and for those between the smooth mean of the nine round each, and of
/// the frame before's nine (light.wgsl). The light pass at 1920 x 1080
/// with the rings 22 wide (ms), two runs of each:
///
/// | one pixel in | 9         | 6           | 4           | 2           | 1           |
/// |--------------|-----------|-------------|-------------|-------------|-------------|
/// | the start    | 6.12 5.95 | 6.92 6.88   | 7.86 7.82   | 10.86 10.91 | 16.82 16.95 |
/// | in a wood    | 6.17 6.27 | 7.15 7.04   | 8.10 8.12   | 11.96 11.97 | 19.47 19.21 |
/// | autumn, 40 m | 8.92 8.96 | 10.35 10.27 | 12.86 13.31 | 18.95 18.75 | 30.76 30.46 |
/// | winter       | 7.79 7.71 | 8.23 8.93   | 9.90 9.82   | 13.88 13.34 | 18.83 18.98 |
/// | 300 m up     | 4.13 4.12 | 4.65 4.61   | 5.42 5.36   | 7.16 7.10   | 10.04 10.02 |
///
/// The shade is no paler with fewer: what is dark in the exact picture
/// is 0.09 to 0.27 levels of 255 lighter with one in 9 than with one in
/// 4. Nor does much more of it crawl as the camera moves (`--creep`):
/// what a square of 4 pixels is off by changes from one frame to the next
/// by 0.08 levels for 0.06 on a tower of blocks, 0.21 for 0.20 at the
/// start, 0.35 for 0.26 in a wood and 0.09 for 0.08 in winter.
///
/// Further apart across than down: the ground is seen aslant, and a
/// shadow on it is wider than high. One in 6 the other way round cost
/// as much and was further from the exact picture in five views of six.
/// One in 16 (3.2 to 8.2 ms) is not offered: a shadow a few pixels wide,
/// as under the edge of a built block at 40 m, came apart into dashes.
pub const SHADOWS: [(&str, [u32; 2]); 5] = [("lowest", [3, 3]), ("low", [3, 2]), ("medium", [2, 2]), ("high", [2, 1]), ("ultra", [1, 1])];
/// Which of them it is until one is asked for.
pub const SHADOWS_AT_FIRST: usize = 2;

/// The sun's light for the pixels that have a ray of their own
/// (first.wgsl), and where those are: this frame's and the last one's, 48
/// bytes for a ray, 25 MB at 1920 x 1080 with one in four.
const FIRST: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const FIRST_AT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// What is overhead, seen from above (cover.wgsl): how high the cover stands, and how much foliage is over it.
const COVER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// The columns each way of each of its two maps, how wide one of the
/// near map's is (cm, 2 to the `COVER_SHIFT`th), and how many rows of
/// both are made again each frame.
const COVER_N: u32 = 256;
const COVER_SHIFT: u32 = 5;
const COVER_ROWS: u32 = 8;
/// The squares fall.wgsl draws: 2 kinds (rain, snow) x 3 grids x 16 x 16 x 16 cells x 2 to a cell.
const FALL_INSTANCES: u32 = 2 * FALL_GRIDS * FALL_SIDE.pow(3) * 2;
const FALL_SIDE: u32 = 16;
const FALL_GRIDS: u32 = 3;

/// Where the broadleaf crowns stand, seen from above (crowns.wgsl): how far under them the ground is.
const CROWNS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The foliage over the ground, for the sky's light, column for column with it (crowns.wgsl):
/// how much there is (cm), and how high it begins and ends (cm above the lake).
const SKY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// Its columns each way, how wide one is (cm, 2 to the `CROWNS_SHIFT`th),
/// and how many of its rows are made again each frame.
const CROWNS_N: u32 = 1024;
const CROWNS_SHIFT: u32 = 7;
const CROWNS_ROWS: u32 = 16;

/// The maps of the ground (ground.rs) as the light pass reads them: layers, were there only one.
fn layers(ground: &wgpu::Texture) -> wgpu::TextureView {
    ground.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

/// The exposure and when it was set: one pixel (meter.wgsl).
const METER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    sun: [f32; 4],
    eye_in_window: [[f32; 4]; RINGS],
    crown: [[f32; 4]; RINGS],
    window: [[i32; 4]; RINGS],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    light: [f32; 4],
    clock: [f32; 4],
    sky: [[f32; 4]; 5],
    wx: [[f32; 4]; 8],
    snow: [[f32; 4]; 4],
    meter: [f32; 4],
    rays: [i32; 4],
    before: [[f32; 4]; 4],
    moved: [f32; 4],
    frames: [Frame; BODIES + LYING],
    first: [[f32; 4]; 2],
    was: [[[f32; 4]; 4]; BODIES],
}

/// How many pieces of cut trees can be on their way down at once (fall.rs): each has its pose in `Globals.frames`.
pub const BODIES: usize = 8;

/// How many of the pieces that lie have their frame told (`felled::frames`): the nearest. The look of one further off is laid from the world.
pub const LYING: usize = 128;

/// Where a piece of a cut tree is against where it grew
/// (`Globals.frames`), which its look is laid by (`terrain::framed`):
/// first those on their way down, each at its slot, then those that lie.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct Frame {
    /// How it is turned about the foot of the tree it grew on: a `mat3x3` in the shaders.
    turn: [[f32; 4]; 3],
    /// Where that foot's whole cm has got to, from the eye (cm); then the number its cells tell it by, 0 for one on its way down, or none.
    at: [f32; 4],
    /// Where the foot was, in whole cm.
    foot: [i32; 4],
    /// The box a piece that lies is in, from the eye (cm); `lo`'s last is how much of one that fades is gone.
    lo: [f32; 4],
    hi: [f32; 4],
}

impl Frame {
    pub fn new(eye: DVec3, foot: DVec3, pose: crate::felled::Pose, number: u8, (lo, hi): (DVec3, DVec3)) -> Frame {
        let (whole, turn) = (foot.floor(), glam::Mat3::from_quat(pose.rot));
        let at = (foot - eye + pose.shift.as_dvec3()).as_vec3() - turn * (foot - whole).as_vec3();
        let whole = whole.as_ivec3();
        let from_eye = |p: DVec3| (p - eye).as_vec3().extend(0.0).to_array();
        Frame { turn: [turn.x_axis, turn.y_axis, turn.z_axis].map(|a| a.extend(0.0).to_array()), at: at.extend(number as f32).to_array(), foot: [whole.x, whole.y, whole.z, 0], lo: from_eye(lo), hi: from_eye(hi) }
    }
}

impl Frame {
    /// With this much of it gone (`fs_loose` in mesh.wgsl).
    pub fn faded(mut self, gone: f32) -> Frame {
        self.lo[3] = gone;
        self
    }

    /// What takes a place on this piece, from the eye, to where it was
    /// in the frame before, from where the eye was then; `moved`: how
    /// far the eye has come since. `then`: the same piece's frame then.
    /// As a place that stands, if it was not there or was another's.
    fn from_before(&self, then: &Frame, moved: Vec3) -> Mat4 {
        let turn = |f: &Frame| glam::Mat3::from_cols_array_2d(&f.turn.map(|a| [a[0], a[1], a[2]]));
        let at = |f: &Frame| Vec3::new(f.at[0], f.at[1], f.at[2]);
        if self.foot != then.foot || turn(self) == glam::Mat3::ZERO || turn(then) == glam::Mat3::ZERO {
            return Mat4::from_translation(moved);
        }
        let turned = turn(then) * turn(self).transpose();
        Mat4::from_translation(at(then)) * Mat4::from_mat3(turned) * Mat4::from_translation(-at(self))
    }
}

/// The most shapes that move at once (movers.rs), and how many numbers each is told in, after as many that say how many there are.
pub const MOVERS: usize = 32;
const MOVER: usize = 16;

/// Where a shape is, of those `Renderer::add_shape` gave numbers to: where the middle of its own frame is from the eye (cm), and how that is turned.
pub type Mover = (usize, Vec3, glam::Quat);

/// The shapes that move, on the graphics card: `MOVERS` of them told of, then their numbers.
struct Shapes {
    words: wgpu::Buffer,
    room: crate::stream::Space,
    /// Each one: where its numbers are, how many, and the rest of it.
    there: Vec<Option<(u32, u32, crate::movers::Shape)>>,
}

/// How many numbers there is room for at first: an old oak's are 747 000.
const SHAPES_ROOM: u32 = 1 << 20;
const SHAPES_FROM: u32 = ((MOVERS + 1) * MOVER) as u32;

impl Shapes {
    fn new(device: &wgpu::Device) -> Shapes {
        Shapes { words: Shapes::of(device, SHAPES_ROOM), room: crate::stream::Space { free: vec![(SHAPES_FROM, SHAPES_ROOM - SHAPES_FROM)] }, there: Vec::new() }
    }

    fn of(device: &wgpu::Device, room: u32) -> wgpu::Buffer {
        buffer(device, "what moves", room as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC)
    }
}

/// What is left of a cut tree, drawn from what was baked of it (lumber.rs): an `Instance`, and how it is turned.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Lumber {
    at: Instance,
    /// A quaternion.
    turn: [f32; 4],
}

/// `ring.w` of one: this, and the number its look goes by (`terrain::framed`), and `LUMBER_OUTSIDE` if only what is outside the box of `Globals.first` is drawn (`turned` in mesh.wgsl).
const LUMBER: u32 = 64;
const LUMBER_OUTSIDE: u32 = 32;

impl Lumber {
    pub fn new(foot: Vec3, level: usize, turn: glam::Quat, frame: u8, outside: bool) -> Lumber {
        let told = LUMBER + frame as u32 + if outside { LUMBER_OUTSIDE } else { 0 };
        Lumber { at: Instance { chunk: foot.extend(rings::cell(level) as f32).to_array(), ring: [level as f32, 0.0, 1.0, told as f32] }, turn: turn.to_array() }
    }
}

/// A piece of a cut tree on its way down (fall.rs), on the graphics
/// card: of each level as far as it is a mesh (`bake::meshes_of`), its
/// wood's, its leaf cards' and its masses' vertices and indices, with
/// how many indices.
struct Loose {
    levels: Vec<[Option<(wgpu::Buffer, wgpu::Buffer, u32)>; 3]>,
}

/// `Globals.crown` of ring `l`. A pixel is taken to widen evenly from
/// where a ring begins to where it ends (`trees::pixel_at`): by how much
/// a cm; by how much more past its end, where it goes as the next ring
/// has it, and before its beginning, as the one before; and where it
/// begins. `ends`: how far from the camera each ring ends (cm).
fn crown(l: usize, ends: &dyn Fn(usize) -> f64) -> [f32; 4] {
    let begins = |l: usize| if l == 0 { 0.0 } else { ends(l - 1) };
    let widens = |l: usize| {
        let from = if l == 0 { 0.0 } else { crate::trees::pixel_at(l - 1) };
        (crate::trees::pixel_at(l) - from) as f64 / (ends(l) - begins(l)).max(1.0)
    };
    let own = widens(l);
    let (after, before) = (widens((l + 1).min(RINGS - 1)), if l == 0 { own } else { widens(l - 1) });
    [own, after - own, own - before, begins(l)].map(|v| v as f32)
}

/// What taa.wgsl is told (`Taa` there).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Taa {
    now: [[f32; 4]; 4],
    before: [[f32; 4]; 4],
    moved: [f32; 4],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    moving: [[f32; 4]; BODIES],
    sun: [f32; 4],
    was: [[[f32; 4]; 4]; BODIES],
}

/// What the shader is told of a chunk, or of a baked tree where it stands (`VIn` and `VWood` in mesh.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    pub chunk: [f32; 4],
    pub ring: [f32; 4],
}

/// What the shaders are told of a plant, where it stands (`VPlant` in mesh.wgsl, `PlantIn` in choose.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Plant {
    pub foot: [f32; 3],
    pub far: [f32; 2],
    pub square: [i32; 2],
    pub which: u32,
}

pub use crate::choose::{Plants, TreeMesh};

/// Bytes on their way to a buffer, gathered so that what follows on in
/// the buffer goes in one write. The chunks that come in a frame are
/// mostly given places one after the other, and each write of its own
/// is a buffer made, copied from and let go by the library.
#[derive(Default)]
struct ToSend {
    /// The byte of the buffer the first of `bytes` goes to.
    at: u64,
    bytes: Vec<u8>,
}

impl ToSend {
    /// Adds `parts`, to be written one after the other from byte `at` of `buffer`.
    fn add(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer, at: u64, parts: &[&[u8]]) {
        if self.at + self.bytes.len() as u64 != at {
            self.send(queue, buffer);
        }
        if self.bytes.is_empty() {
            self.at = at;
        }
        parts.iter().for_each(|part| self.bytes.extend_from_slice(part));
    }

    fn send(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer) {
        if !self.bytes.is_empty() {
            queue.write_buffer(buffer, self.at, &self.bytes);
            self.bytes.clear();
        }
    }
}

/// How many bytes a slab of meshes holds (`Renderer::upload`).
const SLAB: u32 = 64 << 20;

/// What the baked trees are drawn with where the graphics card has it: draws told by the graphics card, how many and from which of the frame's trees (choose.rs).
/// (The chunks are drawn with the second too: a draw says which chunk it is.) A card without them (a browser's, a phone's; or as one, `--without`)
/// draws them another way (`Renderer::lacks`): the chunks a call each, the trees' meshes as many draws as there are on the card, read by the shader.
const DRAW_FEATURES: wgpu::Features = wgpu::Features::INDIRECT_FIRST_INSTANCE.union(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);

/// The names `--without` knows the draw features by.
pub const DRAW_FEATURE_NAMES: [(&str, wgpu::Features); 2] = [("first-instance", wgpu::Features::INDIRECT_FIRST_INSTANCE), ("draw-count", wgpu::Features::MULTI_DRAW_INDIRECT_COUNT)];

/// The bytes of a vertex that is a place only (`Mesh::place_only`).
const PLACE_BYTES: u32 = 12;

/// Vertices, then their indices, from byte `at` of one of the slabs
/// (`Renderer::upload`). The vertices start on a whole number of them
/// from the slab's start, and so do the indices: a chunk is drawn from
/// the whole slab, from its first vertex and index (`Renderer::render`).
#[derive(Clone, Copy)]
struct Part {
    slab: usize,
    at: u32,
    vertex_bytes: u32,
    indices: u32,
    /// Its vertices are a place only and its indices 16 bits (`Mesh::place_only`).
    place_only: bool,
}

impl Part {
    fn bytes(&self) -> u64 {
        // (The indices end on a whole number of four bytes, as they are copied.)
        self.vertex_bytes as u64 + (self.indices as u64 * self.index_bytes()).next_multiple_of(4)
    }

    fn index_bytes(&self) -> u64 {
        if self.place_only { 2 } else { 4 }
    }

    /// Where its first vertex and its first index are, counted from the slab's start.
    fn firsts(&self) -> (i32, u32) {
        let stride = if self.place_only { PLACE_BYTES } else { size_of::<Vertex>() as u32 };
        ((self.at / stride) as i32, ((self.at + self.vertex_bytes) as u64 / self.index_bytes()) as u32)
    }
}

/// A chunk's mesh on the graphics card: its surface, and its leaf
/// cards if it has any. It is given back with `Renderer::free`.
///
/// The surface made by the graphics card (mesher.rs) comes a frame or
/// two after it is asked for: `waiting` until then
/// (`Renderer::surface`).
#[derive(Clone)]
pub struct ChunkMesh {
    parts: [Option<Part>; 2],
    /// The mesher's ticket for its surface, while it has not come.
    waiting: Option<u32>,
    /// Whether any of it is a tree's foliage.
    leaves: bool,
    /// How many times as wide as its ring's the cells are that its surface was made from (`mesh::coarser`).
    wider: u8,
}

impl ChunkMesh {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().flatten().map(Part::bytes).sum()
    }

    pub fn indices(&self) -> u32 {
        self.parts.iter().flatten().map(|part| part.indices).sum()
    }

    /// Whether its surface is still to come from the graphics card.
    pub fn waiting(&self) -> bool {
        self.waiting.is_some()
    }
}

/// A chunk to draw: its ring, which chunk of the ring it is, and its mesh.
pub struct Draw {
    pub ring: usize,
    pub chunk: IVec3,
    /// Drawn behind the finer cubes that are in its place, to show through where they do not quite meet their neighbours.
    pub under: bool,
    pub mesh: ChunkMesh,
}

pub struct View {
    pub eye: DVec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    /// Toward the main light: the sun, or the moon once the sun has set.
    pub sun: Vec3,
    /// Of it: 1 if it is the moon, the sine of the sun's own height, the sun's strength at this time of year, how far into winter (0 to 1).
    pub light: [f32; 4],
    /// The night sky, as globals.wgsl's `Globals` says.
    pub sky: [[f32; 4]; 5],
    /// Seconds since the start, and the month (0 to 12).
    pub seconds: f64,
    pub month: f32,
    /// How high the eye is above the lake (cm).
    pub above_lake: f32,
    /// The weather, as globals.wgsl's `Globals` says (`Weather::uniforms`).
    pub wx: [[f32; 4]; 8],
    /// The snow lying (cm) at `weather::BANDS` heights above the lake.
    pub snow: [[f32; 4]; 4],
    /// The exposure follows how bright the picture is (meter.wgsl).
    pub exposure: bool,
    /// Draw the octrees themselves, not their meshes.
    pub voxels: bool,
    /// Draw what each ray toward the sun cost, not the picture.
    pub steps: bool,
    /// How many rays the sun's shadows are made of: which of `SHADOWS`.
    pub shadows: usize,
    /// Leave out the chunks hidden behind nearer ones (occlusion.rs).
    pub occlusion: bool,
    /// Each frame is drawn a part of a pixel aside and blended into the frames before (taa.wgsl).
    pub taa: bool,
    /// (The viewer) every ground is shown as this one.
    pub ground: Option<u8>,
    /// The pieces of cut trees on their way down: of each its number
    /// (`Renderer::add_loose`), the level drawn, and where it is (its
    /// `ring.w` 4 and up: which of `frames` turns it).
    pub loose: Vec<(usize, usize, Instance)>,
    /// What lies, and the stumps, drawn from what was baked of them (lumber.rs): the number of a mesh (`Renderer::add_loose`, of one level), and where it is.
    pub lumber: Vec<(usize, Lumber)>,
    pub frames: [Frame; BODIES + LYING],
    /// The box in which the land already shows what a hole left, from the eye (cm): `fs_loose` in mesh.wgsl.
    pub first: [[f32; 4]; 2],
    /// Round each of them: its middle from the eye (cm), and how far it reaches from it (0: none). taa.wgsl.
    pub moving: [[f32; 4]; BODIES],
    /// What moves and stops the rays.
    pub movers: Vec<Mover>,
}

/// The shaders' clock starts again from 0 after this many seconds: it is
/// a 32-bit number there, and one that only grew would tell the frames
/// apart less and less well (after 36 hours at 144 frames a second, not
/// at all: the game's own clock, which was such a number too, stopped).
/// At most 4096, it is known to 0.5 ms. (A whole number of the
/// meteors' slots, for sky.wgsl.)
const CLOCK_TURN: f64 = 4096.0;

/// What a frame was drawn of.
#[derive(Default, Clone, Copy)]
pub struct Drawn {
    /// What is left of cut trees that is drawn from what was baked of it (lumber.rs): how many things, their triangles, and the bytes of all such meshes.
    pub lumber: (usize, u64, u64),
    pub chunks: usize,
    pub triangles: usize,
    /// Chunks left out at first for being hidden behind nearer ones (occlusion.rs): those of them this frame's grid
    /// does not hide are drawn after the rest (`DepthReduce::again`), and are not in `chunks` either.
    pub hidden: usize,
    /// Baked trees drawn as meshes, and as their far pictures (with those of the squares that are partly out of view, or too far to be drawn).
    pub trees: usize,
    pub far: usize,
    /// Trees in view left out for being hidden behind nearer things (choose.rs, `Chooser::encode_late`). (`trees` is
    /// of those drawn first: not the few drawn late, which the last frame hid and this one does not.)
    pub trees_hidden: usize,
}

/// Measures how long the graphics card spends in each pass, where it can.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// 0: idle, 1: waiting for the times to come back, 2: they are back.
    state: Arc<AtomicU8>,
    ns_per_tick: f32,
    /// Milliseconds: the mesh pass, the light pass (or the voxel view), the display pass, and the passes that choose the trees (choose.rs).
    ms: [f32; 4],
}

/// Where the frames go.
enum Target {
    Window { surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration },
    Picture(wgpu::Texture),
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: Target,
    pipeline: wgpu::RenderPipeline,
    /// The same for the leaf cards, which are seen from both sides.
    cards_pipeline: wgpu::RenderPipeline,
    place_pipeline: wgpu::RenderPipeline,
    wood_pipeline: wgpu::RenderPipeline,
    /// The wood, the leaf cards and the masses of what is drawn apart from the land (`draw_loose`).
    loose_pipelines: [wgpu::RenderPipeline; 3],
    /// The same of what lies (`draw_lumber`).
    lumber_pipelines: [wgpu::RenderPipeline; 3],
    lumber_instances: wgpu::Buffer,
    far_pipeline: wgpu::RenderPipeline,
    far_bind_layout: wgpu::BindGroupLayout,
    /// The baked trees' far pictures, once they are given (`far_trees`).
    far_bind: Option<wgpu::BindGroup>,
    first_rays: wgpu::ComputePipeline,
    meter: wgpu::RenderPipeline,
    /// The exposure, the frame before's and this one's (`metered`). Not of the `targets`: made again with those, it began anew, and
    /// the picture was at an exposure of 1 for a frame each time the window changed size or the shadows' slider was moved.
    exposure: [wgpu::TextureView; 2],
    /// What is overhead (cover.wgsl, and the picture its two maps are
    /// kept in); and the falling rain and snow: the finished picture
    /// again, and the drops and flakes over it (fall.wgsl).
    cover_pipeline: wgpu::RenderPipeline,
    cover: wgpu::TextureView,
    fall_picture: wgpu::RenderPipeline,
    fall: wgpu::RenderPipeline,
    /// Where the broadleaf crowns stand (crowns.wgsl), and the map it is kept in.
    crowns_pipeline: wgpu::RenderPipeline,
    crowns: wgpu::TextureView,
    sky: wgpu::TextureView,
    /// How level the land is round the camera (ground.rs): a map to a layer.
    ground: wgpu::Texture,
    /// Which of the two pictures of the exposure the last frame wrote.
    metered: usize,
    light: wgpu::RenderPipeline,
    /// The voxel view's, in the light pass's place.
    voxels: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    /// Of what every pass that draws the world is given (`octrees`), and that.
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    /// The pass that shows the picture: its pipeline and what it is told (`Hud`). (Its bindings: `Targets`.)
    blit: wgpu::RenderPipeline,
    hud: wgpu::Buffer,
    /// The pass that blends the frames (taa.wgsl), what it is told, which
    /// of the two kept pictures the last frame wrote, and the view and the
    /// eye it was drawn from (none: there is no last picture).
    taa: wgpu::RenderPipeline,
    taa_told: wgpu::Buffer,
    kept: usize,
    before: Option<(Mat4, DVec3, Vec3, Vec3)>,
    /// The last frame's view and eye, if it sent rays toward the sun for
    /// some pixels: they are read again. And the layer of `Targets.first`
    /// they are in.
    rays_before: Option<(Mat4, DVec3)>,
    rays_layer: usize,
    /// How many frames the kept picture is made of.
    blended: u32,
    detail: Detail,
    /// How many pixels apart the sun's rays are that the targets were made for (`SHADOWS`).
    rays_apart: [u32; 2],
    targets: Targets,
    /// Occlusion culling (occlusion.rs): the pass that reduces each frame's depth, and the last grid that came back.
    reduce: crate::occlusion::DepthReduce,
    occluders: Option<crate::occlusion::Occluders>,
    timer: Option<Timer>,
    frame: u32,
    nodes: wgpu::Buffer,
    /// More room for the octrees, had of the graphics card and not used yet (`has_more_room`).
    more_room: Option<wgpu::Buffer>,
    grid: wgpu::Buffer,
    /// The chunks drawn this frame, as the shader is told of them.
    instances: wgpu::Buffer,
    /// The frame's draws of chunks, as indirect draws (`render`).
    chunk_draws: wgpu::Buffer,
    /// The draws of the chunks left out at first as hidden, and of each its chunk's box: given their instance where this frame's grid
    /// does not hide them (`DepthReduce::again`), and drawn after the rest.
    late_draws: wgpu::Buffer,
    late_boxes: wgpu::Buffer,
    /// What of `DRAW_FEATURES` the graphics card lacks, or is to do as if it lacked (`--without`).
    lacks: wgpu::Features,
    /// Without the first of an indirect draw's instances, the trees' pipelines: their wood, leaf cards and masses, read by the shader.
    pulled_pipelines: Option<[wgpu::RenderPipeline; 3]>,
    /// The baked trees: where they stand, their levels as meshes, and the passes that choose the frame's (choose.rs).
    choose: crate::choose::Chooser,
    /// The buffers the chunks' meshes are in, and the room left in each (`upload`).
    slabs: Vec<(wgpu::Buffer, stream::Space)>,
    meshes_to_send: ToSend,
    mesher: crate::mesher::Mesher,
    /// The surfaces the graphics card has made, by the mesher's ticket (none: it has no triangle), until `surface` takes them; and the tickets of those no longer wanted.
    meshed: std::collections::HashMap<u32, Option<Part>>,
    unwanted: std::collections::HashSet<u32>,
    /// The slab what `meshes_to_send` holds is for.
    slab_to_send: usize,
    nodes_to_send: ToSend,
    grid_to_send: ToSend,
    /// The pieces of cut trees on their way down, by their numbers, and where they are this frame.
    loose: Vec<Option<Loose>>,
    loose_instances: wgpu::Buffer,
    /// What moves, for the rays; and the columns of the crowns' map that it was over in the last frame (`over_columns`).
    movers: Shapes,
    moved_over: Vec<[i32; 4]>,
    /// Where the eye and the pieces on their way down were in the last frame (`Frame::from_before`).
    frames_before: Option<(DVec3, [Frame; BODIES])>,
    pub width: u32,
    pub height: u32,
}

/// A list of numbers the fragment shader reads.
fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

/// The widest angle from the way the camera looks at which anything is seen: a corner of the picture. `fov_y`: how much is seen up and down, `aspect`: how many times wider than high the picture is.
pub fn widest(fov_y: f32, aspect: f32) -> f32 {
    ((fov_y * 0.5).tan() * (1.0 + aspect * aspect).sqrt()).atan()
}

fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// A buffer for one frame's things: made again, larger, when the frame has more of them. Whether it was.
pub fn enough(device: &wgpu::Device, had: &mut wgpu::Buffer, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> bool {
    let more = had.size() < bytes;
    if more {
        *had = buffer(device, label, bytes.next_power_of_two(), usage);
    }
    more
}

fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, width: u32, height: u32) -> wgpu::Texture {
    layered(device, label, format, usage, width, height, 1)
}

/// The same, of so many layers.
fn layered(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, width: u32, height: u32, depth_or_array_layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Can the graphics card bind the octrees of rings as wide as they are now?
fn holds(device: &wgpu::Device) -> bool {
    stream::nodes() * 4 <= device.limits().max_storage_buffer_binding_size
}

/// Room for the chunks' octrees on the graphics card (`stream::nodes`), with nothing in it yet.
fn room_for_octrees(device: &wgpu::Device) -> wgpu::Buffer {
    buffer(device, "octrees", stream::nodes() * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC)
}

/// Where the columns of the world from (x0, z0) to (x1, z1) are in the
/// crowns' map, which comes round (crowns.wgsl): rectangles of it, each
/// where it begins, how wide it is and how high.
fn over_columns([x0, z0, x1, z1]: [i32; 4]) -> Vec<(u32, u32, u32, u32)> {
    let runs = |from: i32, to: i32| -> Vec<(u32, u32)> {
        let (at, len) = (from.rem_euclid(CROWNS_N as i32) as u32, ((to - from + 1).max(0) as u32).min(CROWNS_N));
        let first = len.min(CROWNS_N - at);
        [(at, first), (0, len - first)].into_iter().filter(|run| run.1 > 0).collect()
    };
    let down = runs(z0, z1);
    runs(x0, x1).into_iter().flat_map(|(x, wide)| down.iter().map(move |&(z, high)| (x, z, wide, high)).collect::<Vec<_>>()).collect()
}

/// The rings' grids on the graphics card, with nothing in them yet, for rings as wide as they are now; and with the room for the chunks' octrees, `nodes`, what every pass that draws the world is given.
fn octrees(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, nodes: wgpu::Buffer, movers: &wgpu::Buffer) -> (wgpu::Buffer, wgpu::Buffer, wgpu::BindGroup) {
    let grid = buffer(device, "grid", RINGS as u64 * (rings::window_width() as u64).pow(3) * 4, wgpu::BufferUsages::STORAGE);
    let bind = world(device, layout, globals, &nodes, &grid, movers);
    (nodes, grid, bind)
}

/// What every pass that draws the world is given.
fn world(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, nodes: &wgpu::Buffer, grid: &wgpu::Buffer, movers: &wgpu::Buffer) -> wgpu::BindGroup {
    let entries: Vec<_> = (0..).zip([globals, nodes, grid, movers]).map(|(binding, buffer)| wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("globals"), layout, entries: &entries })
}

/// What a frame's passes draw into, and their bindings to one another's results.
struct Targets {
    place: wgpu::TextureView,
    facing: wgpu::TextureView,
    depth: wgpu::TextureView,
    scene: wgpu::TextureView,
    /// The first rays', by `Renderer.rays_layer`: to what the mesh pass drew, and the light and where it is that they write; and how many they are across and down.
    first_binds: [wgpu::BindGroup; 2],
    first_size: [u32; 2],
    /// The exposure, in two pictures of one pixel: each frame reads one and writes the other.
    /// light_bind[k] and meter_bind[k] read exposure[k].
    meter_bind: [wgpu::BindGroup; 2],
    /// The light pass's, to what the mesh pass drew and the first rays found.
    light_bind: [wgpu::BindGroup; 2],
    /// The two pictures the frames are blended in, each read while the
    /// other is written, and the blend's bindings: [k] reads kept[k].
    kept: [wgpu::TextureView; 2],
    taa_bind: [wgpu::BindGroup; 2],
    /// The display pass's, to the finished picture: the frame as it was
    /// drawn, or either of the kept pictures.
    blit_bind: [wgpu::BindGroup; 4],
    /// The finished picture with the rain or the snow falling in it, and
    /// the bindings of the pass that draws it (fall.wgsl): [k] reads the
    /// picture blit_bind[k] shows.
    wet: wgpu::TextureView,
    fall_bind: [wgpu::BindGroup; 3],
}

impl Targets {
    #[allow(clippy::too_many_arguments)]
    fn new(device: &wgpu::Device, first_rays: &wgpu::ComputePipeline, light: &wgpu::RenderPipeline, blit: &wgpu::RenderPipeline, hud: &wgpu::Buffer, taa: &wgpu::RenderPipeline, taa_told: &wgpu::Buffer, meter_pipeline: &wgpu::RenderPipeline, meter: &[wgpu::TextureView; 2], fall: &wgpu::RenderPipeline, cover: &wgpu::TextureView, crowns: &wgpu::TextureView, sky: &wgpu::TextureView, ground: &wgpu::TextureView, detail: &Detail, width: u32, height: u32, rays_apart: [u32; 2]) -> Targets {
        let drawn_and_read = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let target = |label, format, usage| texture(device, label, format, usage, width, height).create_view(&Default::default());
        let (place, facing, scene) = (target("place", PLACE, drawn_and_read), target("facing", FACING, drawn_and_read), target("scene", SCENE, drawn_and_read));
        // (As many times less wide and high as its rays are pixels apart, rounded up; with a ray for every pixel it is not used.)
        let (wide, high) = if rays_apart == [1, 1] { (1, 1) } else { (width.div_ceil(rays_apart[0]), height.div_ceil(rays_apart[1])) };
        let [(first_read, first), (first_at_read, first_at)] = [("first", FIRST), ("first at", FIRST_AT)].map(|(label, format)| {
            let both = layered(device, label, format, wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING, wide, high, 2);
            let layer = |k| both.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: k, array_layer_count: Some(1), ..Default::default() });
            (both.create_view(&Default::default()), [layer(0), layer(1)])
        });
        let first_binds = [0, 1].map(|k| {
            let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("first"), layout: &first_rays.get_bind_group_layout(1), entries: &[view(0, &place), view(1, &facing), view(2, &first[k]), view(3, &first_at[k])] })
        });
        let meter_bind = [0, 1].map(|k| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meter"),
            layout: &meter_pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&scene) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&meter[k]) }],
        }));
        let light_bind = [0, 1].map(|k| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light"),
            layout: &light.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&place) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&facing) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&detail.rock) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&detail.grain) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&detail.sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&first_read) },
                wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(&first_at_read) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&detail.clouds) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&detail.fibre) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(sky) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&meter[k]) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(crowns) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(cover) },
                wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(ground) },
            ],
        }));
        let kept = [target("kept", KEPT, drawn_and_read), target("kept", KEPT, drawn_and_read)];
        let taa_bind = [0, 1].map(|k: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("taa"),
                layout: &taa.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: taa_told.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&scene) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&place) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&kept[k]) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&facing) },
                ],
            })
        });
        let wet = target("wet", KEPT, drawn_and_read);
        let fall_bind = [&scene, &kept[0], &kept[1]].map(|picture| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fall"),
                layout: &fall.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(cover) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&place) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(picture) },
                ],
            })
        });
        let blit_bind = [&scene, &kept[0], &kept[1], &wet].map(|shown| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blit"),
                layout: &blit.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: hud.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shown) }],
            })
        });
        Targets { place, facing, depth: target("depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT), scene, first_binds, first_size: [wide, high], meter_bind, light_bind, kept, taa_bind, blit_bind, wet, fall_bind }
    }
}

/// A texture a fragment shader reads pixel by pixel.
fn read_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }
}

/// The same, of several layers.
fn read_layers(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }
}

/// One of the fine-detail textures (`detail.rs`), read between its numbers.
fn detail_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None }
}

/// The fine-detail textures on the graphics card, with all their coarser versions, and how they are read: repeating, and smoothly.
struct Detail {
    rock: wgpu::TextureView,
    grain: wgpu::TextureView,
    fibre: wgpu::TextureView,
    /// The noise of clouds.rs, read the same way.
    clouds: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

impl Detail {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Detail {
        let detail = crate::detail::SIZE as u32;
        let [rock, grain, fibre, clouds] = [("rock detail", detail, crate::detail::rock()), ("grain detail", detail, crate::detail::grain()), ("fibre detail", detail, crate::detail::fibre()), ("cloud noise", crate::clouds::SIZE as u32, crate::clouds::levels())].map(|(label, n, levels)| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
                mip_level_count: levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            for (level, data) in levels.iter().enumerate() {
                let m = n >> level;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    data,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m * 4), rows_per_image: Some(m) },
                    wgpu::Extent3d { width: m, height: m, depth_or_array_layers: m },
                );
            }
            texture.create_view(&Default::default())
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("detail"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Detail { rock, grain, fibre, clouds, sampler }
    }
}

/// Where a pass writes the time it begins and the time it ends, among the timer's eight (two a measure: the mesh pass, the light, the display, the trees chosen).
fn timestamps<'a>(timer: &'a Option<Timer>, begins: Option<u32>, ends: Option<u32>) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
    timer.as_ref().filter(|_| begins.is_some() || ends.is_some()).map(|t| wgpu::RenderPassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: begins, end_of_pass_write_index: ends })
}

/// A pass that draws over the whole of `views` (one triangle: the caller sets what it reads and draws it).
fn over<'a>(encoder: &'a mut wgpu::CommandEncoder, label: &str, views: &[&wgpu::TextureView], timer: &Option<Timer>, begins: Option<u32>, ends: Option<u32>) -> wgpu::RenderPass<'a> {
    let attachments: Vec<_> = views.iter().map(|&view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })).collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &attachments, depth_stencil_attachment: None, timestamp_writes: timestamps(timer, begins, ends), occlusion_query_set: None, multiview_mask: None })
}

impl Renderer {
    /// A renderer that draws into `window`, or without one into a picture
    /// of `width` by `height` (`read_image`).
    /// `without`: what of `DRAW_FEATURES` not to use, as on a card that lacks it.
    pub fn new(instance: wgpu::Instance, window: Option<Arc<Window>>, width: u32, height: u32, without: wgpu::Features) -> Renderer {
        let surface = window.map(|w| instance.create_surface(w).expect("create surface"));
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no suitable graphics card");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("device"), required_limits: adapter.limits(), required_features: adapter.features() & ((wgpu::Features::TIMESTAMP_QUERY | DRAW_FEATURES) - without), ..Default::default() })).expect("request device");
        let lacks = DRAW_FEATURES - device.features();
        if !lacks.is_empty() {
            let names: Vec<&str> = DRAW_FEATURE_NAMES.iter().filter(|(_, feature)| lacks.contains(*feature)).map(|(name, _)| *name).collect();
            println!("drawn without {}, as the graphics card has them not", names.join(" and "));
        }

        let target = match surface {
            Some(surface) => {
                let caps = surface.get_capabilities(&adapter);
                // (One that takes colours as the shader works them out, and stores them as the screen wants them.)
                let format = caps.formats.iter().copied().find(|f| f.remove_srgb_suffix() != *f).unwrap_or(caps.formats[0]);
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width,
                    height,
                    present_mode: wgpu::PresentMode::AutoVsync,
                    alpha_mode: caps.alpha_modes[0],
                    view_formats: vec![],
                    desired_maximum_frame_latency: 2,
                    color_space: wgpu::SurfaceColorSpace::Auto,
                };
                surface.configure(&device, &config);
                Target::Window { surface, config }
            }
            None => Target::Picture(texture(&device, "picture", wgpu::TextureFormat::Rgba8UnormSrgb, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, width, height)),
        };
        let format = match &target {
            Target::Window { config, .. } => config.format,
            Target::Picture(picture) => picture.format(),
        };

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(1) },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(2) },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(3) },
            ],
        });
        // The numbers the shaders share with the program, written before every shader: each is in one place.
        let numbers = [
            ("RINGS: u32", format!("{RINGS}u")),
            ("MESH_WIDER: f32", format!("{:?}", (1 << crate::mesh::COARSER) as f32)),
            ("FAR_VIEWS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::bake::FAR_VIEWS.0 as f32, crate::bake::FAR_VIEWS.1 as f32)),
            ("FAR_TEXELS: f32", format!("{:?}", crate::bake::FAR_TEXELS as f32)),
            ("FAR_MIPS: f32", format!("{:?}", crate::bake::FAR_MIPS as f32)),
            ("GONE_PIXELS: f32", format!("{:?}", crate::bake::GONE_PIXELS)),
            ("GOES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::forest::GOES.0, crate::forest::GOES.1)),
            ("LEVELS: u32", format!("{}u", crate::bake::LEVELS)),
            ("SQUARE_RING: u32", format!("{}u", crate::forest::SQUARE_RING)),
            ("WOOD_LEAST: f32", format!("{:?}", crate::bake::WOOD_LEAST)),
            ("WOOD_GONE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::bake::WOOD_GONE.0, crate::bake::WOOD_GONE.1)),
            ("CROWNS_N: i32", format!("{CROWNS_N}")),
            ("CROWNS_SHIFT: u32", format!("{CROWNS_SHIFT}u")),
            ("CROWNS_COL: i32", format!("{}", 1 << CROWNS_SHIFT)),
            ("COVER_N: i32", format!("{COVER_N}")),
            ("COVER_SHIFT: u32", format!("{COVER_SHIFT}u")),
            ("COVER_COL: i32", format!("{}", 1 << COVER_SHIFT)),
            ("CLOUD_LARGE: f32", format!("{:?}", crate::weather::CLOUD_LARGE)),
            ("CLOUD_SMALL: f32", format!("{:?}", crate::weather::CLOUD_SMALL)),
            ("CLOUD_TILE: f32", format!("{:?}", crate::weather::CLOUD_TILE)),
            ("CLOCK_TURN: f32", format!("{CLOCK_TURN:?}")),
            ("CHUNK: f32", format!("{}.0", rings::CHUNK)),
            ("CHUNK_BITS: u32", format!("{}u", rings::CHUNK_BITS)),
            ("EMPTY: u32", format!("{}u", stream::EMPTY)),
            ("SOLID: u32", format!("{}u", stream::SOLID)),
            ("MISSING: u32", format!("{}u", stream::MISSING)),
            // (How far off the mesh a ray starts, in cells: further than the mesh may be from the octrees' surface.)
            ("BIAS: f32", format!("{:?}", crate::mesh::TOLERANCE + 0.15)),
            ("BIAS_COARSER: f32", format!("{:?}", 2.0 * crate::mesh::TOLERANCE_COARSER + 0.05)),
            ("FAR_CELL: f32", format!("{:?}", (1u64 << crate::mesh::FAR_FROM) as f32)),
            ("BIAS_FAR: f32", format!("{:?}", 2.0 * crate::mesh::TOLERANCE_FAR + 0.05)),
            ("UNIT: f32", format!("{}.0", crate::octree::UNIT)),
            ("PLANE_REACH: f32", format!("{:?}", crate::octree::PLANE_REACH)),
            ("LAPSE: f32", format!("{:?}", crate::weather::LAPSE)),
            ("BAND_CM: f32", format!("{:?}", crate::weather::BAND_CM)),
            ("AXIS_STEPS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::AXIS_STEPS.0, crate::trees::AXIS_STEPS.1)),
            ("AXIS_IN_PLACE: f32", "512.0".to_string()),
            ("FOLIAGE_CELL: f32", format!("{:?}", crate::trees::FOLIAGE_CELL)),
            ("NEAR_COARSER: u32", format!("{}u", crate::trees::NEAR_COARSER)),
            ("BODIES: u32", format!("{BODIES}u")),
            // (What a pixel says it is made of: the material, and over it the piece it is of. Whole numbers to 2048 are exact there.)
            ("FACING_PIECE: u32", "64u".to_string()),
            ("LUMBER: u32", format!("{LUMBER}u")),
            ("LUMBER_OUTSIDE: u32", format!("{LUMBER_OUTSIDE}u")),
            ("MOVER: u32", format!("{MOVER}u")),
            ("BOX: u32", format!("{}u", crate::movers::BOX)),
            ("TRIANGLE: u32", format!("{}u", crate::movers::TRIANGLE)),
            ("LYING: u32", format!("{LYING}u")),
            ("FRAMES: u32", format!("{}u", crate::terrain::FRAMES)),
            ("GROWS_COUNT: u32", format!("{}u", crate::terrain::GROWS.len())),
            ("GROWS: array<u32, GROWS_COUNT>", format!("array<u32, GROWS_COUNT>({})", crate::terrain::GROWS.map(|m| format!("{m}u")).join(", "))),
            ("PIXELS: f32", format!("{:?}", crate::trees::PIXELS)),
            ("LEAF_CARD: f32", format!("{:?}", crate::trees::CARD)),
            ("CARD_OUT: f32", format!("{:?}", crate::trees::CARD_OUT)),
            ("LEAVES_GO: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::LEAVES_GO.0, crate::trees::LEAVES_GO.1)),
            ("MASS_IN: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::MASS_IN.0, crate::trees::MASS_IN.1)),
            ("RING_OUT: f32", format!("{:?}", crate::trees::RING_OUT)),
            ("RING_IN: f32", format!("{:?}", crate::trees::RING_IN)),
            ("GRASS: u32", format!("{}u", crate::terrain::GRASS)),
            ("ROCK: u32", format!("{}u", crate::terrain::ROCK)),
            ("SAND: u32", format!("{}u", crate::terrain::SAND)),
            ("SNOW: u32", format!("{}u", crate::terrain::SNOW)),
            ("FALL_SIDE: u32", format!("{FALL_SIDE}u")),
            ("FALL_GRIDS: u32", format!("{FALL_GRIDS}u")),
            ("LAND: u32", format!("{}u", crate::terrain::LAND)),
            ("FAR_LAND: u32", format!("{}u", crate::terrain::FAR_LAND)),
            // (What the land's own ground shows, and the maps of where it is rock: `ground_kind` in materials.wgsl, ground.rs.)
            ("GROUND_SPAN: i32", format!("{}", crate::ground::N * crate::ground::CELL)),
            ("GROUND_N: f32", format!("{:?}", crate::ground::N as f32)),
            ("GROUND_CELL: f32", format!("{:?}", crate::ground::CELL as f32)),
            ("GROUND_REACH: f32", format!("{:?}", crate::ground::REACH as f32)),
            ("GROUND_LEVELS: u32", format!("{}u", crate::ground::levels())),
            ("SNOW_LINE: f32", format!("{:?}", crate::terrain::SNOW_LINE)),
            ("WATER: f32", format!("{:?}", crate::terrain::WATER)),
            ("SAND_UNDER: f32", format!("{:?}", crate::terrain::WATER + crate::terrain::SAND_OVER)),
            // (The trees' rule, for the woods drawn on the grass from too far for trees: `far_wood` in materials.wgsl.)
            ("WOODS_FROM: u32", format!("{}u", crate::trees::woods_from())),
            ("FOREST_PERIODS: vec2<i32>", format!("vec2<i32>({}, {})", crate::terrain::FOREST_NOISES[0].0, crate::terrain::FOREST_NOISES[1].0)),
            ("FOREST_SEEDS: vec2<u32>", format!("vec2<u32>({}u, {}u)", crate::terrain::FOREST_NOISES[0].1, crate::terrain::FOREST_NOISES[1].1)),
            ("FOREST_FINE: f32", format!("{:?}", crate::terrain::FOREST_FINE)),
            ("FOREST_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::terrain::FOREST_EDGES.0, crate::terrain::FOREST_EDGES.1)),
            ("TREELINE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::terrain::TREELINE.0, crate::terrain::TREELINE.1)),
            ("TREELINE_PERIOD: i32", format!("{}", crate::terrain::TREELINE_NOISE.0)),
            ("TREELINE_SEED: u32", format!("{}u", crate::terrain::TREELINE_NOISE.1)),
            ("GROVE_WIDE: i32", format!("{}", crate::trees::GROVE_WIDE)),
            ("GROVE_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::GROVE_EDGES.0, crate::trees::GROVE_EDGES.1)),
            ("GROVE_SEEDS: vec3<u32>", format!("vec3<u32>({}u, {}u, {}u)", crate::terrain::SEED ^ crate::trees::BIRCH_GROVES, crate::terrain::SEED ^ crate::trees::CHERRIES, crate::terrain::SEED ^ crate::trees::GINKGOS)),
            ("BIRCH_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::BIRCH_EDGES.0, crate::trees::BIRCH_EDGES.1)),
            ("GROVE_SHARE: f32", format!("{:?}", crate::trees::GROVE_SHARE)),
            ("UNEVEN: f32", format!("{:?}", crate::trees::BANDS_UNEVEN)),
            ("UNEVEN_PERIOD: i32", format!("{}", crate::trees::UNEVEN_NOISE.0)),
            ("UNEVEN_SEED: u32", format!("{}u", crate::trees::UNEVEN_NOISE.1)),
            ("TREES_FROM: f32", format!("{:?}", crate::terrain::WATER + crate::trees::SHORE)),
            ("STEEPEST: f32", format!("{:?}", crate::trees::STEEPEST)),
            ("CANOPY_CHANCE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::chances().0.0, crate::trees::chances().0.1)),
            ("BIRCH_CHANCE: f32", format!("{:?}", crate::trees::chances().1)),
            ("FAR_CROWNS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::FAR_CROWNS.0, crate::trees::FAR_CROWNS.1)),
            ("FIRS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::FIRS.0, crate::trees::FIRS.1)),
            ("PINES: vec4<f32>", format!("vec4<f32>({:?}, {:?}, {:?}, {:?})", crate::terrain::WATER + crate::trees::PINES.0, crate::terrain::WATER + crate::trees::PINES.1, crate::trees::PINES.2, crate::trees::PINES.3)),
            ("LEAVES: u32", format!("{}u", crate::terrain::LEAVES)),
            ("NEEDLES: u32", format!("{}u", crate::terrain::NEEDLES)),
            ("JUNIPER: u32", format!("{}u", crate::terrain::JUNIPER)),
            // (The trees chosen on the graphics card: choose.wgsl.)
            ("TREES_BAKED: u32", format!("{}u", crate::bake::count())),
            ("TREE_MESHES: u32", format!("{}u", crate::choose::meshes())),
            ("TREE_SQUARE: f32", format!("{:?}", crate::forest::TILE as f32)),
            ("TREE_KEPT: f32", format!("{:?}", crate::forest::KEPT as f32)),
            ("FAR_PIXELS: f32", format!("{:?}", crate::bake::FAR_PIXELS)),
            // (Without the first of an indirect draw's instances: `Chooser::draw`.)
            ("TREES_PULLED: bool", format!("{}", lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE))),
            ("MESH_BITS: u32", format!("{}u", crate::choose::MESH_BITS)),
            ("BIRCH_LEAVES: u32", format!("{}u", crate::terrain::BIRCH_LEAVES)),
            ("GINKGO_LEAVES: u32", format!("{}u", crate::terrain::GINKGO_LEAVES)),
            ("MAPLE_LEAVES: u32", format!("{}u", crate::terrain::MAPLE_LEAVES)),
            ("CHERRY_LEAVES: u32", format!("{}u", crate::terrain::CHERRY_LEAVES)),
            ("FERN_LEAVES: u32", format!("{}u", crate::terrain::FERN_LEAVES)),
            ("CHERRY_BARK: u32", format!("{}u", crate::terrain::CHERRY_BARK)),
            ("BARK: u32", format!("{}u", crate::terrain::BARK)),
            ("BIRCH: u32", format!("{}u", crate::terrain::BIRCH)),
            ("PINE_BARK: u32", format!("{}u", crate::terrain::PINE_BARK)),
            ("GINKGO_BARK: u32", format!("{}u", crate::terrain::GINKGO_BARK)),
        ];
        let told = numbers.iter().map(|(name, value)| format!("const {name} = {value};\n")).collect::<String>();
        let choose = crate::choose::Chooser::new(&device, &told, lacks);
        let shared = told + concat!(include_str!("shaders/globals.wgsl"), include_str!("shaders/seasons.wgsl"), include_str!("shaders/air.wgsl"), include_str!("shaders/leaves.wgsl"), include_str!("shaders/rays.wgsl"));
        let shader = |label, source: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl((shared.clone() + source).into()) });
        let module = shader("mesh", include_str!("shaders/mesh.wgsl"));
        let voxels_module = shader("voxels", include_str!("shaders/voxels.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("world"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        // The two that draw the picture, a ray a pixel: the same but for their shader and what they read.
        let drawn = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("drawn"), entries: &[read_texture(0), read_texture(1), detail_texture(2), detail_texture(3), wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }, read_layers(5), read_layers(13), detail_texture(6), detail_texture(7), read_texture(8), read_texture(9), wgpu::BindGroupLayoutEntry { binding: 10, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }, read_texture(11), wgpu::BindGroupLayoutEntry { binding: 12, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }] });
        let seen = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("seen"), entries: &[read_texture(0), read_texture(1)] });
        let first_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("first"), bind_group_layouts: &[Some(&layout), Some(&seen)], immediate_size: 0 });
        let light_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("light"), bind_group_layouts: &[Some(&layout), Some(&drawn)], immediate_size: 0 });
        let over_the_screen = |label, module: &wgpu::ShaderModule, layout: &wgpu::PipelineLayout, formats: &[wgpu::TextureFormat]| {
            let targets: Vec<Option<wgpu::ColorTargetState>> = formats.iter().map(|&f| Some(f.into())).collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &targets }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let light = over_the_screen("light", &shader("light", concat!(include_str!("shaders/materials.wgsl"), include_str!("shaders/sky.wgsl"), include_str!("shaders/light.wgsl"))), &light_layout, &[SCENE]);
        // (What the first rays read, and write: first.wgsl.)
        let in_compute = |entry: wgpu::BindGroupLayoutEntry| wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::COMPUTE, ..entry };
        let written = |binding, format| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension: wgpu::TextureViewDimension::D2 }, count: None };
        let rays_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("first rays"), entries: &[in_compute(read_texture(0)), in_compute(read_texture(1)), written(2, FIRST), written(3, FIRST_AT)] });
        let rays_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("first rays"), bind_group_layouts: &[Some(&layout), Some(&rays_layout)], immediate_size: 0 });
        let first_rays = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("first"), layout: Some(&rays_pipeline_layout), module: &shader("first", include_str!("shaders/first.wgsl")), entry_point: Some("rays"), compilation_options: Default::default(), cache: None });
        let meter = over_the_screen("meter", &shader("meter", include_str!("shaders/meter.wgsl")), &first_layout, &[METER]);
        let voxels = over_the_screen("voxels", &voxels_module, &pipeline_layout, &[SCENE]);
        // Where the broadleaf crowns stand, for the fallen leaves.
        let crowns_pipeline = over_the_screen("crowns", &shader("crowns", include_str!("shaders/crowns.wgsl")), &pipeline_layout, &[CROWNS, SKY]);
        let crowns = texture(&device, "crowns", CROWNS, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, CROWNS_N, CROWNS_N).create_view(&Default::default());
        let sky = texture(&device, "sky", SKY, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, CROWNS_N, CROWNS_N).create_view(&Default::default());
        // The falling rain and snow: what is overhead, then the picture again with the drops and flakes over it.
        let cover_pipeline = over_the_screen("cover", &shader("cover", include_str!("shaders/cover.wgsl")), &pipeline_layout, &[COVER]);
        let cover = texture(&device, "cover", COVER, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, 2 * COVER_N, COVER_N).create_view(&Default::default());
        let in_both = |binding| wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT, ..read_texture(binding) };
        let falling = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("fall"), entries: &[in_both(0), read_texture(1), read_texture(2)] });
        let fall_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("fall"), bind_group_layouts: &[Some(&layout), Some(&falling)], immediate_size: 0 });
        let fall_module = shader("fall", include_str!("shaders/fall.wgsl"));
        let fall_pipeline = |label, vs, fs, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&fall_layout),
                vertex: wgpu::VertexState { module: &fall_module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState { module: &fall_module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: KEPT, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let fall_picture = fall_pipeline("fall: the picture", "vs_picture", "fs_picture", None);
        let fall = fall_pipeline("fall", "vs", "fs", Some(wgpu::BlendState::ALPHA_BLENDING));
        // (`place_only`: for the meshes whose vertices are a place and no more, `Mesh::place_only`.)
        const WHOLE: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 4 => Uint8x4];
        const PLACE_ONLY: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x3];
        const INSTANCE: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 8 => Float32x4];
        let placed = |lumber: bool| Some(if lumber {
            wgpu::VertexBufferLayout { array_stride: size_of::<Lumber>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &INSTANCE }
        } else {
            wgpu::VertexBufferLayout { array_stride: size_of::<Instance>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &INSTANCE[..2] }
        });
        let mesh_pipeline = |label, cull_mode, place_only: bool, seen: &str, lumber: bool| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(if place_only { "vs_place" } else if lumber { "vs_lumber" } else { "vs" }),
                compilation_options: Default::default(),
                buffers: &[
                    Some(if place_only {
                        wgpu::VertexBufferLayout { array_stride: PLACE_BYTES as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &PLACE_ONLY }
                    } else {
                        wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &WHOLE }
                    }),
                    placed(lumber),
                ],
            },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(seen), compilation_options: Default::default(), targets: &[Some(PLACE.into()), Some(FACING.into())] }),
            primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
            // (Depth the other way round, from 1 near to 0 at the horizon: precise from a few centimetres to any distance.)
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // (A baked tree's wood: bake.rs, `vs_wood`.)
        let wooden = |seen: &str, lumber: bool| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh: baked wood"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(if lumber { "vs_wood_lumber" } else { "vs_wood" }),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: size_of::<crate::bake::WoodVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 4 => Uint8x4, 5 => Float32] }),
                    placed(lumber),
                ],
            },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(seen), compilation_options: Default::default(), targets: &[Some(PLACE.into()), Some(FACING.into())] }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // (A baked tree far off, a picture of it on a square: `vs_far`. The squares are made of the trees' places alone.)
        let far_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far trees"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }),
        });
        let far_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("far trees"), bind_group_layouts: &[Some(&layout), Some(&far_bind_layout)], immediate_size: 0 });
        let far_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh: far trees"),
            layout: Some(&far_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_far"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Plant>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32, 4 => Float32, 5 => Sint32x2, 6 => Uint32] })],
            },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_far"), compilation_options: Default::default(), targets: &[Some(PLACE.into()), Some(FACING.into())] }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let pipeline = mesh_pipeline("mesh", Some(wgpu::Face::Back), false, "fs", false);
        let place_pipeline = mesh_pipeline("mesh: places only", Some(wgpu::Face::Back), true, "fs_place", false);
        // A leaf card is seen from both its sides: drawn whichever way it is turned. (Each was two triangles more, turned over.)
        let cards_pipeline = mesh_pipeline("mesh: leaf cards", None, false, "fs", false);
        let wood_pipeline = wooden("fs", false);
        let loose_pipelines = [wooden("fs_loose", false), mesh_pipeline("mesh: loose leaf cards", None, false, "fs_loose", false), mesh_pipeline("mesh: loose masses", Some(wgpu::Face::Back), false, "fs_loose", false)];
        let lumber_pipelines = [wooden("fs_loose", true), mesh_pipeline("mesh: cut leaf cards", None, false, "fs_loose", true), mesh_pipeline("mesh: cut masses", Some(wgpu::Face::Back), false, "fs_loose", true)];
        // The trees' without the first of an indirect draw's instances: each vertex, and where its tree stands, read by the shader (`vs_pulled_wood` and the others).
        let pulled_pipelines = choose.pulled_layout().map(|pulled| {
            let pulled_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("trees, read by the shader"), bind_group_layouts: &[Some(&layout), Some(pulled)], immediate_size: 0 });
            [("vs_pulled_wood", Some(wgpu::Face::Back)), ("vs_pulled_cards", None), ("vs_pulled_masses", Some(wgpu::Face::Back))].map(|(entry, cull_mode)| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pulled_layout),
                    vertex: wgpu::VertexState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), buffers: &[] },
                    fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(PLACE.into()), Some(FACING.into())] }),
                    primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                    depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            })
        });

        let globals = buffer(&device, "globals", size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        if !holds(&device) {
            crate::refuse(format!("--rings {}: their octrees take {} MB, and the graphics card has {} MB at the most for them", rings::told(","), stream::nodes() * 4 / 1_000_000, device.limits().max_storage_buffer_binding_size / 1_000_000));
        }
        let movers = Shapes::new(&device);
        let (nodes, grid, bind) = octrees(&device, &layout, &globals, room_for_octrees(&device), &movers.words);
        let instances = buffer(&device, "instances", size_of::<Instance>() as u64, wgpu::BufferUsages::VERTEX);
        let lumber_instances = buffer(&device, "what lies", 64 * size_of::<Lumber>() as u64, wgpu::BufferUsages::VERTEX);
        let loose_instances = buffer(&device, "pieces on their way down", (BODIES * size_of::<Instance>()) as u64, wgpu::BufferUsages::VERTEX);
        let chunk_draws = buffer(&device, "chunk draws", 20, wgpu::BufferUsages::INDIRECT);
        let late_draws = buffer(&device, "chunk draws, late", 20, wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::STORAGE);
        let late_boxes = buffer(&device, "chunks' boxes, late", 32, wgpu::BufferUsages::STORAGE);

        let blit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blit"), source: wgpu::ShaderSource::Wgsl((hud::wgsl() + include_str!("shaders/blit.wgsl")).into()) });
        let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit"),
            layout: None,
            vertex: wgpu::VertexState { module: &blit_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState { module: &blit_module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let hud = buffer(&device, "hud", size_of::<Hud>() as u64, wgpu::BufferUsages::UNIFORM);
        let taa_module = shader("taa", include_str!("shaders/taa.wgsl"));
        let taa = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("taa"),
            layout: None,
            vertex: wgpu::VertexState { module: &taa_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState { module: &taa_module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(KEPT.into())] }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let taa_told = buffer(&device, "taa", size_of::<Taa>() as u64, wgpu::BufferUsages::UNIFORM);
        let detail = Detail::new(&device, &queue);
        // How level the land is round the camera: a map to a layer, written by the program (ground.rs).
        let ground = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ground"),
            size: wgpu::Extent3d { width: crate::ground::N as u32, height: crate::ground::N as u32, depth_or_array_layers: crate::ground::levels() },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let exposure = [0, 1].map(|_| texture(&device, "meter", METER, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, 1, 1).create_view(&Default::default()));
        let targets = Targets::new(&device, &first_rays, &light, &blit, &hud, &taa, &taa_told, &meter, &exposure, &fall, &cover, &crowns, &sky, &layers(&ground), &detail, width, height, SHADOWS[SHADOWS_AT_FIRST].1);
        let timer = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| Timer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("pass timers"), ty: wgpu::QueryType::Timestamp, count: 8 }),
            resolve: buffer(&device, "timer resolve", 64, wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(&device, "timer read", 64, wgpu::BufferUsages::MAP_READ),
            state: Arc::new(AtomicU8::new(0)),
            ns_per_tick: queue.get_timestamp_period(),
            ms: [0.0; 4],
        });
        let reduce = crate::occlusion::DepthReduce::new(&device, &targets.place, width, height);
        Renderer { mesher: crate::mesher::Mesher::new(&device), device, queue, target, pipeline, cards_pipeline, place_pipeline, wood_pipeline, loose_pipelines, lumber_pipelines, lumber_instances, far_pipeline, far_bind_layout, far_bind: None, first_rays, light, voxels, globals, layout, bind, blit, hud, taa, taa_told, meter, exposure, cover_pipeline, cover, fall_picture, fall, crowns_pipeline, crowns, sky, ground, metered: 0, kept: 0, before: None, rays_before: None, rays_layer: 0, blended: 0, detail, targets, rays_apart: SHADOWS[SHADOWS_AT_FIRST].1, reduce, occluders: None, timer, frame: 0, nodes, more_room: None, grid, instances, chunk_draws, late_draws, late_boxes, lacks, pulled_pipelines, choose, slabs: Vec::new(), meshed: Default::default(), unwanted: Default::default(), meshes_to_send: ToSend::default(), slab_to_send: 0, nodes_to_send: ToSend::default(), grid_to_send: ToSend::default(), loose: Vec::new(), loose_instances, movers, moved_over: Vec::new(), frames_before: None, width, height }
    }

    /// The window has changed size.
    pub fn resize(&mut self, width: u32, height: u32) {
        let Target::Window { surface, config } = &mut self.target else { return };
        if width == 0 || height == 0 {
            return;
        }
        (config.width, config.height) = (width, height);
        surface.configure(&self.device, config);
        (self.width, self.height) = (width, height);
        self.target_anew();
    }

    /// The passes' targets made again, for the size the picture has and for how far apart the sun's rays are.
    fn target_anew(&mut self) {
        let (width, height) = (self.width, self.height);
        self.targets = Targets::new(&self.device, &self.first_rays, &self.light, &self.blit, &self.hud, &self.taa, &self.taa_told, &self.meter, &self.exposure, &self.fall, &self.cover, &self.crowns, &self.sky, &layers(&self.ground), &self.detail, width, height, self.rays_apart);
        (self.reduce, self.occluders) = (crate::occlusion::DepthReduce::new(&self.device, &self.targets.place, width, height), None);
        (self.before, self.rays_before) = (None, None);
    }

    /// Puts a mesh on the graphics card. None if it has no triangle.
    ///
    /// The meshes are in a few large buffers, the slabs, each mesh in a
    /// run of bytes of one of them. They had a buffer each, and to let
    /// one go took 0.14 ms (the library goes through all its buffers,
    /// some 20 000, each time one is dropped): the frame in which the
    /// parked chunks were over their room let go of a tenth of them at
    /// once and took 19 to 39 ms for it with 200 MB of room, a stutter
    /// every few seconds of a run.
    pub fn upload(&mut self, mesh: &mut Mesh) -> Option<ChunkMesh> {
        if mesh.idx.is_empty() && mesh.cells.is_empty() {
            return None;
        }
        let mut made = ChunkMesh { parts: [None; 2], waiting: None, leaves: mesh.leaves, wider: mesh.wider };
        if !mesh.idx.is_empty() {
            let (verts, idx): (&[u8], &[u8]) = (bytemuck::cast_slice(&mesh.verts), bytemuck::cast_slice(&mesh.idx));
            let (slab, at) = self.room((verts.len() + idx.len()) as u32, size_of::<Vertex>() as u32);
            self.gather(slab, at, &[verts, idx]);
            made.parts[0] = Some(Part { slab, at, vertex_bytes: verts.len() as u32, indices: mesh.idx.len() as u32, place_only: false });
        }
        // (Its surface is the graphics card's to make.)
        if !mesh.cells.is_empty() {
            made.waiting = Some(self.mesher.ask(std::mem::take(&mut mesh.cells), mesh.tolerance, mesh.place_only));
        }
        Some(made)
    }

    /// Has `parts` sent to a slab, one after the other from byte `at` of it. (What is gathered is for one slab at a time.)
    fn gather(&mut self, slab: usize, at: u32, parts: &[&[u8]]) {
        if slab != self.slab_to_send {
            self.meshes_to_send.send(&self.queue, &self.slabs[self.slab_to_send].0);
            self.slab_to_send = slab;
        }
        self.meshes_to_send.add(&self.queue, &self.slabs[slab].0, at as u64, parts);
    }

    /// Puts level `which` of a baked tree on the graphics card (choose.rs).
    pub fn upload_tree(&mut self, which: u32, parts: [(&[u8], &[u8]); 3]) -> TreeMesh {
        self.choose.upload_tree(&self.device, &self.queue, which, parts)
    }

    pub fn free_tree(&mut self, which: u32, mesh: TreeMesh) {
        self.choose.free_tree(&self.queue, which, mesh);
    }

    /// Puts a square's plants on the graphics card (there is one at the least: choose.rs).
    pub fn upload_plants(&mut self, plants: &[Plant]) -> Plants {
        self.choose.upload_plants(&self.device, &self.queue, plants)
    }

    pub fn free_plants(&mut self, plants: Plants) {
        self.choose.free_plants(plants);
    }

    /// The baked trees, as the shader that chooses the frame's is told of them.
    pub fn tree_heads(&mut self, heads: &[crate::choose::TreeHead]) {
        self.choose.heads(&self.queue, heads);
    }

    /// The frame's squares of trees (`Chooser::frame`).
    pub fn trees(&mut self, told: crate::choose::Frame, jobs: &[crate::choose::Job], squares: &[(u32, u32)], forest_frame: u64) {
        self.choose.frame(&self.device, &self.queue, told, jobs, squares, forest_frame);
    }

    /// How many bytes the trees' buffers take (`Chooser::bytes`).
    pub fn tree_bytes(&self) -> (u64, u64) {
        self.choose.bytes()
    }

    /// What the frames' trees came to, the latest that has come back since this was last asked (`Chooser::report`).
    pub fn tree_report(&mut self) -> Option<crate::choose::Report> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.choose.report()
    }

    /// Takes the baked trees' far pictures (bake.rs, `far`): each tree's, at every size, in the order of `bake::id`.
    /// (Two textures: what each texel shows, four bytes, and how near it is, one.)
    pub fn far_trees(&mut self, pictures: &[Vec<u8>]) {
        use crate::bake::{FAR_MIPS, FAR_TEXELS, FAR_VIEWS};
        let (wide, high) = ((FAR_VIEWS.0 * FAR_TEXELS) as u32, (FAR_VIEWS.1 * FAR_TEXELS) as u32);
        let views = [(wgpu::TextureFormat::Rgba8Uint, 4), (wgpu::TextureFormat::R8Uint, 1)].map(|(format, bytes)| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("far trees"),
                size: wgpu::Extent3d { width: wide, height: high, depth_or_array_layers: pictures.len() as u32 },
                mip_level_count: FAR_MIPS as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            for (tree, picture) in pictures.iter().enumerate() {
                let mut from = 0;
                for size in 0..FAR_MIPS as u32 {
                    let (w, h) = (wide >> size, high >> size);
                    // (At each size the four bytes a texel, then the one.)
                    let at = from + if bytes == 1 { (w * h * 4) as usize } else { 0 };
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: size, origin: wgpu::Origin3d { x: 0, y: 0, z: tree as u32 }, aspect: wgpu::TextureAspect::All },
                        &picture[at..at + (w * h * bytes) as usize],
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bytes), rows_per_image: Some(h) },
                        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    );
                    from += (w * h * 5) as usize;
                }
            }
            texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
        });
        let entries = [0, 1].map(|i| wgpu::BindGroupEntry { binding: i as u32, resource: wgpu::BindingResource::TextureView(&views[i]) });
        self.far_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("far trees"), layout: &self.far_bind_layout, entries: &entries }));
    }

    /// Room for `bytes` in a slab, from a whole number of `stride` bytes (a vertex): which, and from which byte.
    fn room(&mut self, bytes: u32, stride: u32) -> (usize, u32) {
        let found = self.slabs.iter_mut().enumerate().find_map(|(i, (_, space))| space.take_on(bytes, stride).map(|at| (i, at)));
        found.unwrap_or_else(|| {
            let size = SLAB.max(bytes);
            self.slabs.push((buffer(&self.device, "meshes", size as u64, wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX), stream::Space { free: vec![(bytes, size - bytes)] }));
            (self.slabs.len() - 1, 0)
        })
    }

    /// Gives back the room a mesh took.
    pub fn free(&mut self, mesh: ChunkMesh) {
        for part in mesh.parts.iter().flatten() {
            self.slabs[part.slab].1.give(part.at, part.bytes() as u32);
        }
        // (Its surface is given back too: now if it has come and was not taken yet, else when it comes.)
        if let Some(ticket) = mesh.waiting {
            match self.meshed.remove(&ticket) {
                Some(made) => made.iter().for_each(|part| self.slabs[part.slab].1.give(part.at, part.bytes() as u32)),
                None => _ = self.unwanted.insert(ticket),
            }
        }
    }

    /// Gives `mesh` its surface if the graphics card has made it. Whether it has.
    pub fn surface(&mut self, mesh: &mut ChunkMesh) -> bool {
        let Some(part) = mesh.waiting.and_then(|ticket| self.meshed.remove(&ticket)) else { return false };
        (mesh.parts[1], mesh.waiting) = (part, None);
        true
    }

    /// Takes the meshes the graphics card has made into the slabs, and sends it more chunks to make (mesher.rs).
    fn mesh_step(&mut self) {
        let made = self.mesher.made();
        if !made.is_empty() {
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("meshes made") });
            for made in made {
                let part = (made.indices.1 > 0).then(|| {
                    let (slab, at) = self.room((made.vertices.1 + made.indices.1) as u32, if made.place_only { PLACE_BYTES } else { size_of::<Vertex>() as u32 });
                    encoder.copy_buffer_to_buffer(&self.mesher.vertices, made.vertices.0, &self.slabs[slab].0, at as u64, made.vertices.1);
                    encoder.copy_buffer_to_buffer(&self.mesher.indices, made.indices.0, &self.slabs[slab].0, at as u64 + made.vertices.1, made.indices.1);
                    Part { slab, at, vertex_bytes: made.vertices.1 as u32, indices: made.count, place_only: made.place_only }
                });
                if self.unwanted.remove(&made.ticket) {
                    if let Some(part) = part {
                        self.slabs[part.slab].1.give(part.at, part.bytes() as u32);
                    }
                } else {
                    self.meshed.insert(made.ticket, part);
                }
            }
            self.queue.submit([encoder.finish()]);
        }
        self.mesher.send(&self.device, &self.queue);
    }

    /// Waits until the card has done all it was sent.
    pub fn wait(&self) {
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    }

    /// The bytes of the meshes on the graphics card, and of the slabs they are in.
    pub fn slabs_hold(&self) -> (u64, u64) {
        let (free, all) = self.slabs.iter().fold((0, 0), |sum, (buffer, space)| (sum.0 + space.free.iter().map(|run| run.1 as u64).sum::<u64>(), sum.1 + buffer.size()));
        (all - free, all)
    }

    /// Can the graphics card have rings as wide as they are now? (It binds only so much at once.)
    pub fn holds_rings(&self) -> bool {
        holds(&self.device)
    }

    /// How many numbers of octrees it can have at the most (it binds only so much at once).
    pub fn most_nodes(&self) -> u64 {
        self.device.limits().max_storage_buffer_binding_size / 4
    }

    /// Whether the graphics card has the memory for as much room for
    /// the octrees as `stream::nodes` now says, with the room there is
    /// as long as they are moved: that of the next `refit`, if so.
    ///
    /// (Asked first, as nobody asked for this memory: with a second
    /// game on the same 6 GB there was not 1.1 GB more, and the program
    /// stopped there.)
    pub fn has_more_room(&mut self) -> bool {
        let asked = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let room = room_for_octrees(&self.device);
        self.more_room = pollster::block_on(asked.pop()).is_none().then_some(room);
        self.more_room.is_some()
    }

    /// Room for the octrees, as `stream::nodes` now says, and for the rings' grids anew: the rings have been made
    /// wider or narrower, or the octrees need more. Of the octrees those in `moved` go with it: from which number, to
    /// which, and how many. (The grids are written whole after this.)
    pub fn refit(&mut self, moved: &[(u32, u32, u32)]) {
        self.send();
        let room = self.more_room.take().unwrap_or_else(|| room_for_octrees(&self.device));
        let (nodes, grid, bind) = octrees(&self.device, &self.layout, &self.globals, room, &self.movers.words);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("octrees moved") });
        for &(from, to, count) in moved {
            encoder.copy_buffer_to_buffer(&self.nodes, from as u64 * 4, &nodes, to as u64 * 4, count as u64 * 4);
        }
        self.queue.submit([encoder.finish()]);
        // (At once, not when the last thing that has it is gone: 0.5 to 1.6 GB.)
        self.nodes.destroy();
        (self.nodes, self.grid, self.bind) = (nodes, grid, bind);
    }

    /// Writes a chunk's octree among the nodes, from node `at`.
    pub fn write_nodes(&mut self, at: u32, tree: &[u32]) {
        self.nodes_to_send.add(&self.queue, &self.nodes, at as u64 * 4, &[bytemuck::cast_slice(tree)]);
    }

    /// Sends what `upload` and `write_nodes` have gathered (`ToSend`).
    fn send(&mut self) {
        if let Some((slab, _)) = self.slabs.get(self.slab_to_send) {
            self.meshes_to_send.send(&self.queue, slab);
        }
        self.nodes_to_send.send(&self.queue, &self.nodes);
        self.grid_to_send.send(&self.queue, &self.grid);
    }

    /// Writes places of the rings' grids, one ring's after another's, from place `start` on (`Streamer::grids`).
    pub fn write_grid(&mut self, start: usize, places: &[u32]) {
        self.grid_to_send.add(&self.queue, &self.grid, start as u64 * 4, &[bytemuck::cast_slice(places)]);
    }

    /// Writes some cells of a map of the ground (ground.rs).
    pub fn write_ground(&self, patch: &crate::ground::Patch) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.ground, mip_level: 0, origin: wgpu::Origin3d { x: patch.at[0], y: patch.at[1], z: patch.level }, aspect: wgpu::TextureAspect::All },
            &patch.cells,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(patch.size[0]), rows_per_image: Some(patch.size[1]) },
            wgpu::Extent3d { width: patch.size[0], height: patch.size[1], depth_or_array_layers: 1 },
        );
    }

    /// How long the graphics card spent in the mesh pass, the light pass
    /// (or the voxel view) and the display pass of the frame last measured
    /// (ms), if it can tell.
    pub fn pass_ms(&self) -> Option<[f32; 4]> {
        self.timer.as_ref().map(|t| t.ms)
    }

    /// Takes in the pass times of an earlier frame, if they have come back.
    fn collect_times(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        let Some(t) = &mut self.timer else { return };
        if t.state.load(Ordering::Acquire) != 2 {
            return;
        }
        if let Ok(data) = t.read.slice(..).get_mapped_range() {
            let ticks: &[u64] = bytemuck::cast_slice(&data);
            t.ms = std::array::from_fn(|k| ticks[k * 2 + 1].saturating_sub(ticks[k * 2]) as f32 * t.ns_per_tick / 1e6);
        }
        t.read.unmap();
        t.state.store(0, Ordering::Release);
    }

    /// Draws those of the chunks that are in view, and `screen` over them.
    /// `windows` is each ring's window, as the grid was written for it.
    ///
    /// And the trees drawn from what was baked of them, as the forest last told of them (`trees`).
    /// Puts the meshes of a piece of a cut tree on the graphics card (fall.rs): its number.
    pub fn add_loose(&mut self, meshes: &[crate::bake::Meshes]) -> usize {
        let made = |label: &str, vertices: &[u8], indices: &[u32]| {
            (!indices.is_empty()).then(|| {
                let (v, i) = (buffer(&self.device, label, vertices.len() as u64, wgpu::BufferUsages::VERTEX), buffer(&self.device, label, (indices.len() * 4) as u64, wgpu::BufferUsages::INDEX));
                self.queue.write_buffer(&v, 0, vertices);
                self.queue.write_buffer(&i, 0, bytemuck::cast_slice(indices));
                (v, i, indices.len() as u32)
            })
        };
        let levels = meshes.iter().map(|m| [made("a falling piece's wood", bytemuck::cast_slice(&m.wood.0), &m.wood.1), made("a falling piece's leaf cards", bytemuck::cast_slice(&m.cards.0), &m.cards.1), made("a falling piece's masses", bytemuck::cast_slice(&m.mass.0), &m.mass.1)]).collect();
        let k = self.loose.iter().position(Option::is_none).unwrap_or(self.loose.len());
        if k == self.loose.len() {
            self.loose.push(None);
        }
        self.loose[k] = Some(Loose { levels });
        k
    }

    /// Puts the triangles of something that moves on the graphics card (movers.rs): its number, for `View::movers`.
    pub fn add_shape(&mut self, mut shape: crate::movers::Shape) -> usize {
        let len = shape.words.len() as u32;
        let at = loop {
            if let Some(at) = self.movers.room.take(len) {
                break at;
            }
            // (Twice the room, and what is there brought over.)
            let was = self.movers.words.size();
            let words = Shapes::of(&self.device, (was / 2) as u32);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&self.movers.words, 0, &words, 0, was);
            self.queue.submit([encoder.finish()]);
            self.movers.room.give((was / 4) as u32, (was / 4) as u32);
            self.movers.words = words;
            self.bind = world(&self.device, &self.layout, &self.globals, &self.nodes, &self.grid, &self.movers.words);
        };
        self.queue.write_buffer(&self.movers.words, at as u64 * 4, bytemuck::cast_slice(&shape.words));
        shape.words = Vec::new();
        let there = &mut self.movers.there;
        let k = there.iter().position(Option::is_none).unwrap_or(there.len());
        if k == there.len() {
            there.push(None);
        }
        there[k] = Some((at, len, shape));
        k
    }

    /// Takes them off again.
    pub fn free_shape(&mut self, k: usize) {
        if let Some((at, len, _)) = self.movers.there[k].take() {
            self.movers.room.give(at, len);
        }
    }

    /// Tells the rays where what moves is.
    fn tell_movers(&self, shown: &[Mover]) {
        let mut told = vec![0u32; MOVER];
        for (shape, at, turn) in shown.iter().filter_map(|&(k, at, turn)| Some((self.movers.there.get(k)?.as_ref()?, at, turn))).take(MOVERS) {
            let ((from, _, shape), m) = (shape, glam::Mat3::from_quat(turn));
            for (row, last) in [(m.x_axis, shape.leaf as u32), (m.y_axis, *from), (m.z_axis, shape.boxes), (at, 0)] {
                told.extend(row.to_array().map(f32::to_bits));
                told.push(last);
            }
        }
        told[0] = (told.len() / MOVER - 1) as u32;
        self.queue.write_buffer(&self.movers.words, 0, bytemuck::cast_slice(&told));
    }

    /// Takes them off again.
    pub fn free_loose(&mut self, k: usize) {
        self.loose[k] = None;
    }

    /// Draws what is left of the cut trees: the wood of all of them, then their leaf cards, then their masses.
    fn draw_lumber<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, shown: &[(usize, Lumber)]) {
        if shown.is_empty() {
            return;
        }
        pass.set_vertex_buffer(1, self.lumber_instances.slice(..));
        for (part, pipeline) in self.lumber_pipelines.iter().enumerate() {
            pass.set_pipeline(pipeline);
            for (i, (k, _)) in (0..).zip(shown) {
                let Some((vertices, indices, count)) = self.loose.get(*k).and_then(|loose| loose.as_ref()?.levels.first()?[part].as_ref()) else { continue };
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, i..i + 1);
            }
        }
    }

    /// How many triangles they are, and how many bytes of meshes there are of cut trees on the graphics card.
    pub fn lumber(&self, shown: &[(usize, Lumber)]) -> (u64, u64) {
        let parts = |loose: &Loose| loose.levels.iter().flatten().flatten().fold((0, 0), |(n, bytes), (v, i, count)| (n + *count as u64 / 3, bytes + v.size() + i.size()));
        let drawn = shown.iter().filter_map(|(k, _)| self.loose.get(*k)?.as_ref()).map(|loose| parts(loose).0).sum();
        (drawn, self.loose.iter().flatten().map(|loose| parts(loose).1).sum())
    }

    /// Draws the pieces on their way down, as the baked trees are drawn (`choose`), each turned by its pose.
    fn draw_loose<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, shown: &[(usize, usize, Instance)]) {
        let instances: Vec<Instance> = shown.iter().take(BODIES).map(|&(_, _, instance)| instance).collect();
        self.queue.write_buffer(&self.loose_instances, 0, bytemuck::cast_slice(&instances));
        for (i, &(k, level, _)) in shown.iter().take(BODIES).enumerate() {
            let Some(Some(loose)) = self.loose.get(k) else { continue };
            let Some(meshes) = loose.levels.get(level.saturating_sub(1)).or(loose.levels.last()) else { continue };
            pass.set_vertex_buffer(1, self.loose_instances.slice((i * size_of::<Instance>()) as u64..((i + 1) * size_of::<Instance>()) as u64));
            for (mesh, pipeline) in meshes.iter().zip(&self.loose_pipelines) {
                if let Some((vertices, indices, count)) = mesh {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, 0..1);
                }
            }
        }
    }

    pub fn render(&mut self, view: &View, windows: &[IVec3; RINGS], draws: &[Vec<Draw>], screen: &Screen) -> Drawn {
        let rays_apart = SHADOWS[view.shadows].1;
        if rays_apart != self.rays_apart {
            self.rays_apart = rays_apart;
            self.target_anew();
        }
        let told: Vec<Lumber> = view.lumber.iter().map(|l| l.1).collect();
        enough(&self.device, &mut self.lumber_instances, "what lies", (told.len() * size_of::<Lumber>()) as u64, wgpu::BufferUsages::VERTEX);
        self.queue.write_buffer(&self.lumber_instances, 0, bytemuck::cast_slice(&told));
        self.send();
        self.collect_times();
        self.mesh_step();
        self.frame += 1;
        // (Before anything is said of this frame: where the window gives
        // no picture to draw in, nothing is drawn, and the next frame
        // must not be blended from a view that never was.)
        let frame = match &self.target {
            Target::Picture(_) => None,
            Target::Window { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Some(frame),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, config);
                    return Drawn::default();
                }
                _ => return Drawn::default(),
            },
        };
        let aspect = self.width as f32 / self.height as f32;
        let proj = Mat4::perspective_infinite_reverse_rh(view.fov_y, aspect, 5.0);
        // (From the camera: positions are sent as distances from it, so that they stay exact far from the world's origin.)
        let unshifted = proj * Mat4::look_to_rh(Vec3::ZERO, view.forward, view.up);
        // Each frame is drawn a different part of a pixel aside, by a
        // sequence that covers the pixel evenly (Halton, bases 2 and 3),
        // and the frames are blended (taa.wgsl). In the picture's own
        // measure, -1 to 1 across it.
        let halton = |mut n: u32, base: u32| {
            let (mut f, mut r) = (1.0f32, 0.0f32);
            while n > 0 {
                f /= base as f32;
                r += f * (n % base) as f32;
                n /= base;
            }
            r
        };
        // (Not while the world loads: the picture then changes under a
        // camera that stands, and what was kept of it stayed for seconds.)
        let blended = view.taa && !view.voxels && !view.steps && screen.loading.as_ref().is_none_or(|l| l.ready);
        let k = self.frame % 1024 + 1;
        let shift = if blended { Vec2::new((halton(k, 2) - 0.5) * 2.0 / self.width as f32, (halton(k, 3) - 0.5) * 2.0 / self.height as f32) } else { Vec2::ZERO };
        let view_proj = Mat4::from_translation(shift.extend(0.0)) * unshifted;
        // Where the eye is in each ring's window, in the ring's cells, and how far the ring reaches (cm).
        let eye_in_window = std::array::from_fn(|l| {
            let first = windows[l].as_dvec3() * rings::chunk_size(l) as f64;
            ((view.eye - first) / rings::cell(l) as f64).as_vec3().extend(rings::reach_cm(l) as f32).to_array()
        });
        // (For the passes that send a ray through each pixel.)
        let half = (view.fov_y * 0.5).tan();
        let right = view.forward.cross(view.up) * half * aspect;
        let first_rays = !view.voxels && rays_apart != [1, 1];
        self.rays_layer = 1 - self.rays_layer;
        // Where each piece on its way down was in the frame before.
        let (eye_then, frames_then) = self.frames_before.unwrap_or((view.eye, [Frame::default(); BODIES]));
        let came = (view.eye - eye_then).as_vec3();
        let was = std::array::from_fn(|b| view.frames[b].from_before(&frames_then[b], came).to_cols_array_2d());
        self.frames_before = Some((view.eye, std::array::from_fn(|b| view.frames[b])));
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            sun: view.sun.extend(0.0).to_array(),
            eye_in_window,
            crown: std::array::from_fn(|l| crown(l, &rings::reach_cm)),
            window: windows.map(|w| w.extend(rings::window_width()).to_array()),
            forward: view.forward.extend(shift.x).to_array(),
            right: right.extend(shift.y).to_array(),
            up: (view.up * half).extend(2.0 * half / self.height as f32).to_array(),
            light: view.light,
            clock: [(view.seconds % CLOCK_TURN) as f32, view.month, view.above_lake, view.ground.unwrap_or(0) as f32],
            sky: view.sky,
            wx: view.wx,
            snow: view.snow,
            // (At once while the world loads: the picture is not yet the view.)
            meter: [view.exposure as u32 as f32, screen.loading.as_ref().is_some_and(|l| !l.ready) as u32 as f32, view.steps as u32 as f32, 0.0],
            rays: [rays_apart[0] as i32, rays_apart[1] as i32, self.rays_layer as i32, 0],
            before: self.rays_before.map_or(Mat4::IDENTITY, |(then, _)| then).to_cols_array_2d(),
            moved: self.rays_before.map_or([0.0; 4], |(_, eye)| (view.eye - eye).as_vec3().extend(1.0).to_array()),
            frames: view.frames,
            first: view.first,
            was,
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.rays_before = first_rays.then_some((view_proj, view.eye));
        // For the blend: where this frame's picture lies against the last one's.
        let state = match self.before {
            None => 0.0,
            Some((_, eye, forward, up)) if eye == view.eye && forward == view.forward && up == view.up => 2.0,
            Some(_) => 1.0,
        };
        let (before, eye_before) = self.before.map_or((unshifted, view.eye), |(m, eye, _, _)| (m, eye));
        let told = Taa {
            now: unshifted.to_cols_array_2d(),
            before: before.to_cols_array_2d(),
            moved: (view.eye - eye_before).as_vec3().extend(state).to_array(),
            forward: view.forward.extend(self.blended as f32).to_array(),
            right: right.extend(0.0).to_array(),
            up: (view.up * half).extend(0.0).to_array(),
            moving: view.moving,
            sun: view.sun.extend(view.moving.iter().any(|m| m[3] > 0.0) as u32 as f32).to_array(),
            was,
        };
        self.blended = if blended && self.before.is_some() { self.blended + 1 } else { blended as u32 };
        self.queue.write_buffer(&self.taa_told, 0, bytemuck::bytes_of(&told));
        self.tell_movers(&view.movers);
        self.before = blended.then_some((unshifted, view.eye, view.forward, view.up));

        let (sin, cos) = widest(view.fov_y, aspect).sin_cos();
        let (mut seen, mut late, mut drawn) = (Vec::new(), Vec::new(), Drawn::default());
        if let Some(grid) = self.reduce.collect() {
            self.occluders = Some(grid);
        }
        let occluders = self.occluders.as_ref().filter(|_| view.occlusion);
        for d in draws.iter().flatten().filter(|_| !view.voxels) {
            let size = rings::chunk_size(d.ring) as f32;
            let corner = (d.chunk.as_dvec3() * size as f64 - view.eye).as_vec3();
            // (Round the chunk, a ball: out of view if all of it is further from the way the camera looks than the picture's corner.)
            // (And for foliage what its leaf cards stand out of the chunk, at most.)
            // That is, if it is all outside the cone the picture is of:
            // its centre further than its radius from the cone, or from
            // the cone's tip where that is the nearest of it. (Worked
            // out without the angles, an arc cosine and an arc sine for
            // each chunk: 0.07 ms a frame flying over a wood.)
            let (centre, radius) = (corner + size * 0.5, size * 0.87 + if d.mesh.leaves { crate::trees::CARD_OUT } else { 0.0 });
            let (far, along) = (centre.length(), centre.dot(view.forward));
            let aside = (far * far - along * along).max(0.0).sqrt();
            let from_cone = if along * cos + aside * sin <= 0.0 { far } else { aside * cos - along * sin };
            if from_cone > radius {
                continue;
            }
            // (Not what is hidden behind nearer things: its box, with what its leaf cards stand out of it. Tested
            // again against this frame's grid, and drawn after the rest where that does not hide it: `late`.)
            let (lo, out) = (d.chunk.as_dvec3() * size as f64, if d.mesh.leaves { crate::trees::CARD_OUT as f64 } else { 0.0 });
            let instance = Instance { chunk: corner.extend(rings::cell(d.ring) as f32).to_array(), ring: [d.ring as f32, d.under as u8 as f32, d.mesh.wider.max(1) as f32, 0.0] };
            if occluders.is_some_and(|o| o.hides(lo - out, lo + size as f64 + out, view.eye)) {
                drawn.hidden += 1;
                let (low, high) = ((lo - out - view.eye).as_vec3(), (lo + size as f64 + out - view.eye).as_vec3());
                late.push((instance, &d.mesh, [low.extend(0.0).to_array(), high.extend(0.0).to_array()]));
                continue;
            }
            seen.push((far, instance, &d.mesh));
            drawn.chunks += 1;
            drawn.triangles += d.mesh.indices() as usize / 3;
        }
        // The nearest first: what is drawn behind something already drawn
        // is thrown out by its depth before its pixels are worked out,
        // and a leaf card's pixels are dear (the leaves' shapes, in
        // mesh.wgsl). In no order, with 100 trees round the start, the
        // mesh pass was 6.8 ms; it is 3.85.
        seen.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (mut instances, seen): (Vec<Instance>, Vec<&ChunkMesh>) = seen.into_iter().map(|(_, instance, mesh)| (instance, mesh)).unzip();
        // (Those left out at first after them.)
        let late_first = instances.len();
        instances.extend(late.iter().map(|&(instance, _, _)| instance));
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        enough(&self.device, &mut self.instances, "instances", bytes.len() as u64, wgpu::BufferUsages::VERTEX);
        self.queue.write_buffer(&self.instances, 0, bytes);
        // The chunks' draws: of each pipeline and slab, all in one call,
        // nearest first. The surfaces first, then the places only, then
        // the leaf cards, whose pixels are dear: those behind a surface
        // are thrown out by its depth. (A call a chunk, flying over a
        // wood: 0.38 ms a frame of wgpu's encoding of the passes and 0.37
        // in the driver, for 0.20 and 0.30.)
        let a_call_each = self.lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
        // Of each chunk (its instance, its mesh and its box): its parts' draws, `instances` of them, and the runs they make.
        let draws_of = |chunks: &mut dyn Iterator<Item = (usize, &ChunkMesh, [[f32; 4]; 2])>, instances: u32| {
            let mut parts: Vec<(usize, usize, [u32; 5], [[f32; 4]; 2])> = Vec::new();
            for (i, mesh, bounds) in chunks {
                for (which, part) in mesh.parts.iter().enumerate().filter_map(|(which, part)| Some((which, part.as_ref()?))) {
                    let (first_vertex, first_index) = part.firsts();
                    let order = if which == 0 { 2 } else if part.place_only { 1 } else { 0 };
                    parts.push((order, part.slab, [part.indices, instances, first_index, first_vertex as u32, i as u32], bounds));
                }
            }
            parts.sort_by_key(|&(order, slab, _, _)| (order, slab));
            let mut runs: Vec<(usize, usize, u32, u32)> = Vec::new();
            for (k, &(order, slab, _, _)) in parts.iter().enumerate() {
                match runs.last_mut() {
                    Some(run) if (run.0, run.1) == (order, slab) => run.3 += 1,
                    _ => runs.push((order, slab, k as u32, 1)),
                }
            }
            (parts, runs)
        };
        let (parts, runs) = draws_of(&mut seen.iter().enumerate().map(|(i, &mesh)| (i, mesh, [[0.0; 4]; 2])), 1);
        let args: Vec<[u32; 5]> = parts.iter().map(|part| part.2).collect();
        if !a_call_each {
            let bytes: &[u8] = bytemuck::cast_slice(&args);
            enough(&self.device, &mut self.chunk_draws, "chunk draws", bytes.len() as u64, wgpu::BufferUsages::INDIRECT);
            self.queue.write_buffer(&self.chunk_draws, 0, bytes);
        }
        // Those left out at first: their draws with no instance, given theirs on the graphics card where this frame's grid does not
        // hide them. (Without the first of an indirect draw's instances, a draw at a time, its chunk the start of the instances.)
        let (late_parts, late_runs) = draws_of(&mut late.iter().enumerate().map(|(j, &(_, mesh, bounds))| (late_first + j, mesh, bounds)), 0);
        let late_chunk: Vec<u32> = late_parts.iter().map(|part| part.2[4]).collect();
        if !late_parts.is_empty() {
            let late_args: Vec<[u32; 5]> = late_parts.iter().map(|part| { let mut args = part.2; if a_call_each { args[4] = 0; } args }).collect();
            let bounds: Vec<[[f32; 4]; 2]> = late_parts.iter().map(|part| part.3).collect();
            let (bytes, boxes): (&[u8], &[u8]) = (bytemuck::cast_slice(&late_args), bytemuck::cast_slice(&bounds));
            // (Each by its own size: rounded up apart, one may have room where the other has not.)
            enough(&self.device, &mut self.late_draws, "chunk draws, late", bytes.len() as u64, wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::STORAGE);
            enough(&self.device, &mut self.late_boxes, "chunks' boxes, late", boxes.len() as u64, wgpu::BufferUsages::STORAGE);
            self.queue.write_buffer(&self.late_draws, 0, bytes);
            self.queue.write_buffer(&self.late_boxes, 0, boxes);
        }

        let encode = match &self.target {
            Target::Window { config, .. } => config.format.remove_srgb_suffix() == config.format,
            Target::Picture(_) => false,
        };
        self.queue.write_buffer(&self.hud, 0, bytemuck::bytes_of(&Hud::new([self.width, self.height], encode, screen)));
        let shown = match (&self.target, &frame) {
            (Target::Picture(picture), _) => picture.create_view(&Default::default()),
            (_, Some(frame)) => frame.texture.create_view(&Default::default()),
            _ => unreachable!("a window's frame was taken above"),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if !view.voxels {
            // (The trees hidden behind what the last frame saw are left out, then tested again against this one's: `Chooser::encode_late`.)
            let hidden = self.reduce.on_the_card(view.eye).filter(|_| view.occlusion);
            self.choose.encode(&self.device, &self.queue, &mut encoder, self.timer.as_ref().map(|t| &t.set), hidden);
        }
        let late = !view.voxels && (self.choose.late() || !late_parts.is_empty());
        let trees = match &self.pulled_pipelines {
            Some([wood, cards, masses]) => [wood, cards, masses],
            None => [&self.wood_pipeline, &self.cards_pipeline, &self.pipeline],
        };
        {
            // (Cleared to nothing: the sky.)
            let cleared = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mesh"),
                color_attachments: &[cleared(&self.targets.place), cleared(&self.targets.facing)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.targets.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: timestamps(&self.timer, Some(0), (!late).then_some(1)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for &(order, slab, first, count) in &runs {
                pass.set_pipeline([&self.pipeline, &self.place_pipeline, &self.cards_pipeline][order]);
                let slab = &self.slabs[slab].0;
                pass.set_vertex_buffer(0, slab.slice(..));
                pass.set_index_buffer(slab.slice(..), if order == 1 { wgpu::IndexFormat::Uint16 } else { wgpu::IndexFormat::Uint32 });
                if a_call_each {
                    // (Without the first of an indirect draw's instances, an indirect draw cannot say which chunk it is.)
                    for draw in &args[first as usize..(first + count) as usize] {
                        pass.draw_indexed(draw[2]..draw[2] + draw[0], draw[3] as i32, draw[4]..draw[4] + 1);
                    }
                } else {
                    pass.multi_draw_indexed_indirect(&self.chunk_draws, first as u64 * 20, count);
                }
            }
            // The baked trees: as meshes, of all their levels the wood, then the leaf cards, then the masses; and those far off, each a square with its picture.
            if !view.voxels {
                // (Before the trees: a crown that lies near the camera hides most of what is behind it.)
                self.draw_lumber(&mut pass, &view.lumber);
                self.choose.draw(&mut pass, trees, &self.far_pipeline, self.far_bind.as_ref(), false);
                self.draw_loose(&mut pass, &view.loose);
            }
        }
        if view.occlusion && !view.voxels {
            let right = view.forward.cross(view.up).normalize();
            self.reduce.encode(&mut encoder, &self.queue, crate::occlusion::Seen { pos: view.eye, fwd: view.forward, right, up: right.cross(view.forward), tan_x: half * aspect, tan_y: half });
        }
        if late && let Some((_, hidden)) = self.reduce.on_the_card(view.eye) {
            // The chunks and the trees left out as hidden behind what an earlier frame saw, that this one has not hidden: drawn after the rest.
            self.reduce.again(&self.device, &self.queue, &mut encoder, view.eye, &self.late_boxes, &self.late_draws, late_parts.len() as u32);
            self.choose.encode_late(&self.device, &self.queue, &mut encoder, hidden);
            let kept = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mesh, the trees hidden no more"),
                color_attachments: &[kept(&self.targets.place), kept(&self.targets.facing)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.targets.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: timestamps(&self.timer, None, Some(1)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for &(order, slab, first, count) in &late_runs {
                pass.set_pipeline([&self.pipeline, &self.place_pipeline, &self.cards_pipeline][order]);
                let slab = &self.slabs[slab].0;
                pass.set_vertex_buffer(0, slab.slice(..));
                pass.set_index_buffer(slab.slice(..), if order == 1 { wgpu::IndexFormat::Uint16 } else { wgpu::IndexFormat::Uint32 });
                if a_call_each {
                    for d in first..first + count {
                        pass.set_vertex_buffer(1, self.instances.slice(late_chunk[d as usize] as u64 * size_of::<Instance>() as u64..));
                        pass.draw_indexed_indirect(&self.late_draws, d as u64 * 20);
                    }
                } else {
                    pass.multi_draw_indexed_indirect(&self.late_draws, first as u64 * 20, count);
                }
            }
            self.choose.draw(&mut pass, trees, &self.far_pipeline, None, true);
        }
        let beneath: Vec<[i32; 4]> = view.moving.iter().filter(|m| m[3] > 0.0).map(|&[x, _, z, far]| {
            let column = |eye: f64, at: f32| ((eye + at as f64) / (1 << CROWNS_SHIFT) as f64).floor() as i32;
            [column(view.eye.x, x - far), column(view.eye.z, z - far), column(view.eye.x, x + far), column(view.eye.z, z + far)]
        }).collect();
        if !view.voxels {
            // A band of each map of the ground is made again; the rest is kept. (crowns.wgsl, cover.wgsl.)
            for (label, maps, pipeline, wide, high, rows) in [("crowns", &[&self.crowns, &self.sky][..], &self.crowns_pipeline, CROWNS_N, CROWNS_N, CROWNS_ROWS), ("cover", &[&self.cover][..], &self.cover_pipeline, 2 * COVER_N, COVER_N, COVER_ROWS)] {
                let kept: Vec<_> = maps.iter().map(|&view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })).collect();
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &kept, depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
                pass.set_scissor_rect(0, self.frame * rows % high, wide, rows);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.draw(0..3, 0..1);
                // (And the columns that something moves over, or did in the last frame: all of them, or a tree that has come to
                // rest would darken what is under it over the second a round of the bands takes.)
                if label == "crowns" {
                    for (x, z, wide, high) in beneath.iter().chain(&self.moved_over).flat_map(|&columns| over_columns(columns)) {
                        pass.set_scissor_rect(x, z, wide, high);
                        pass.draw(0..3, 0..1);
                    }
                }
            }
        }
        self.moved_over = beneath;
        if first_rays {
            // (Timed with the light pass: it begins the measure, the light pass ends it.)
            let timestamp_writes = self.timer.as_ref().map(|t| wgpu::ComputePassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: Some(2), end_of_pass_write_index: None });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("first"), timestamp_writes });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.first_binds[self.rays_layer], &[]);
            pass.set_pipeline(&self.first_rays);
            let [wide, high] = self.targets.first_size;
            pass.dispatch_workgroups(wide.div_ceil(16), high.div_ceil(16), 1);
        }
        {
            let mut pass = over(&mut encoder, "light", &[&self.targets.scene], &self.timer, (!first_rays).then_some(2), Some(3));
            pass.set_bind_group(0, &self.bind, &[]);
            if view.voxels {
                pass.set_pipeline(&self.voxels);
            } else {
                pass.set_pipeline(&self.light);
                pass.set_bind_group(1, &self.targets.light_bind[self.metered], &[]);
            }
            pass.draw(0..3, 0..1);
        }
        if !view.voxels && !view.steps {
            // The exposure for the next frame, from this one's picture.
            let mut pass = over(&mut encoder, "meter", &[&self.exposure[1 - self.metered]], &self.timer, None, None);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.meter_bind[self.metered], &[]);
            pass.set_pipeline(&self.meter);
            pass.draw(0..3, 0..1);
            drop(pass);
            self.metered = 1 - self.metered;
        }
        if blended {
            // (Timed with the display pass: it begins the measure, the display pass ends it.)
            let mut pass = over(&mut encoder, "taa", &[&self.targets.kept[1 - self.kept]], &self.timer, Some(4), None);
            pass.set_pipeline(&self.taa);
            pass.set_bind_group(0, &self.targets.taa_bind[self.kept], &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            self.kept = 1 - self.kept;
        }
        // The rain or the snow, if any falls: over a copy of the finished
        // picture, which is then the one shown. (Not while the world
        // loads, nor in the views that show how the picture is made.)
        let mut showing = if blended { 1 + self.kept } else { 0 };
        if view.wx[0][1] > 0.0 && screen.loading.is_none() && !view.voxels && !view.steps {
            let mut pass = over(&mut encoder, "fall", &[&self.targets.wet], &self.timer, None, None);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.fall_bind[showing], &[]);
            pass.set_pipeline(&self.fall_picture);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.fall);
            pass.draw(0..6, 0..FALL_INSTANCES);
            drop(pass);
            showing = 3;
        }
        {
            let mut pass = over(&mut encoder, "blit", &[&shown], &self.timer, (!blended).then_some(4), Some(5));
            pass.set_pipeline(&self.blit);
            pass.set_bind_group(0, &self.targets.blit_bind[showing], &[]);
            pass.draw(0..3, 0..1);
        }
        // Ask for this frame's pass times, unless an earlier request is still on its way back.
        let timed = self.timer.as_ref().filter(|t| t.state.load(Ordering::Acquire) == 0);
        if let Some(t) = timed {
            encoder.resolve_query_set(&t.set, 0..8, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 64);
        }
        self.queue.submit([encoder.finish()]);
        self.reduce.submitted();
        self.choose.sent();
        if let Some(t) = timed {
            t.state.store(1, Ordering::Release);
            let state = t.state.clone();
            t.read.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release));
        }
        if let Some(frame) = frame {
            self.queue.present(frame);
        }
        drawn
    }

    /// The picture last drawn, as rows of red, green and blue bytes.
    pub fn read_image(&self) -> Vec<u8> {
        let Target::Picture(picture) = &self.target else { panic!("only a picture can be read back") };
        let (w, h) = (self.width, self.height);
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = buffer(&self.device, "readback", row as u64 * h as u64, wgpu::BufferUsages::MAP_READ);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: picture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &staging, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = staging.slice(..).get_mapped_range().expect("mapped range");
        let mut out = Vec::with_capacity((w * h * 3) as usize);
        for line in data.chunks_exact(row as usize) {
            for px in line[..w as usize * 4].chunks_exact(4) {
                out.extend_from_slice(&px[..3]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place on a piece that has turned and moved, seen from an eye that has moved too, was where the piece had it.
    #[test]
    fn a_place_on_a_falling_piece_is_found_where_it_was() {
        use crate::felled::Pose;
        let foot = DVec3::new(1_630_320.4, 5_712.7, 20_000.2);
        let (eye, eye_then) = (foot + DVec3::new(900.0, 170.0, -300.0), foot + DVec3::new(905.0, 171.0, -310.0));
        let pose = |a: f32, shift: Vec3| Pose { rot: glam::Quat::from_rotation_z(a) * glam::Quat::from_rotation_x(0.3 * a), shift };
        let (now, then) = (pose(0.8, Vec3::new(12.0, -40.0, 3.0)), pose(0.77, Vec3::new(11.0, -36.0, 3.0)));
        let frame = |eye: DVec3, pose| Frame::new(eye, foot, pose, 0, (eye, eye));
        let place = |eye: DVec3, pose: Pose| (foot - eye + (pose.rot * Vec3::new(80.0, 1200.0, -200.0) + pose.shift).as_dvec3()).as_vec3();
        let came = (eye - eye_then).as_vec3();
        let was = frame(eye, now).from_before(&frame(eye_then, then), came);
        assert!((was.transform_point3(place(eye, now)) - place(eye_then, then)).length() < 0.05);
        // (None there in the frame before: as what stands.)
        let was = frame(eye, now).from_before(&Frame::default(), came);
        assert_eq!(was.transform_point3(Vec3::ZERO), came);
    }

    /// Columns that go over the map's edges come back at its other side, each once.
    #[test]
    fn columns_come_round_in_the_map() {
        let n = CROWNS_N as i32;
        let runs = over_columns([-3, n - 2, 4, n + 1]);
        assert_eq!(runs.iter().map(|run| run.2 * run.3).sum::<u32>(), 8 * 4);
        for (x, z) in (-3..=4i32).flat_map(|x| (n - 2..=n + 1).map(move |z| (x.rem_euclid(n) as u32, z.rem_euclid(n) as u32))) {
            assert_eq!(runs.iter().filter(|&&(at, down, wide, high)| (at..at + wide).contains(&x) && (down..down + high).contains(&z)).count(), 1);
        }
        assert_eq!(over_columns([5, 5, 5 + 3 * n, 5]).iter().map(|run| run.2).sum::<u32>(), CROWNS_N);
    }

    /// Where one ring takes over from the next, a while before its end
    /// and a while past it, both draw a crown for a pixel as wide:
    /// however wide each ring is asked to be.
    #[test]
    fn two_rings_draw_the_same_crown_where_one_takes_over() {
        for wide in [vec![22; RINGS], vec![8, 24, 40, 22, 60, 31, 16, 24, 40, 22, 60, 31, 16, 24, 40]] {
            let ends = |l: usize| (wide[l] * rings::CHUNK / 2) as f64 * rings::cell(l) as f64;
            // (`crown_pixel` in mesh.wgsl.)
            let pixel = |l: usize, far: f32| {
                let ([own, after, before, begins], past, end) = (crown(l, &ends), far - ends(l) as f32, crate::trees::pixel_at(l));
                (end + own * past + after * past.max(0.0) + before * (begins - far).max(0.0)).clamp(0.25 * end, 2.0 * end)
            };
            for l in 0..RINGS - 1 {
                assert!((pixel(l, ends(l) as f32) / crate::trees::pixel_at(l) - 1.0).abs() < 1e-3, "ring {l} ends at another width");
                // (Between where the first begins and where the second ends: a ring may be so thin that this is little.)
                let within = if l == 0 { 0.0 } else { ends(l - 1) as f32 }..=ends(l + 1) as f32;
                for (part, far) in [0.9, 0.95, 1.0, 1.05, 1.1].map(|part| (part, ends(l) as f32 * part)).into_iter().filter(|(_, far)| within.contains(far)) {
                    assert!((pixel(l, far) / pixel(l + 1, far) - 1.0).abs() < 1e-3, "{wide:?}, rings {l} and {}, at {part} of the first's end", l + 1);
                }
            }
        }
    }
}
