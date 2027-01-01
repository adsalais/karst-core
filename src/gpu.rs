//! The graphics card's side: the chunks' meshes and octrees, and a frame's
//! passes. The mesh pass draws what is seen in each pixel (where,
//! facing which way, made of what) and traces nothing; the first rays find
//! the sun's light for one pixel in four (or as `SHADOWS` has it); the light pass sends a ray for
//! the others where those do not agree, and gives each pixel its colour (the voxel
//! view takes its place, and draws the octrees themselves); the display
//! pass shows the result, in the window or in a picture, with what is
//! written over it.

pub mod canvas;
pub mod cloud_noise;
mod compiled;
pub mod detail_textures;
pub mod grounds;
pub mod mesh;
pub mod mesher;
pub mod movers;
pub mod occlusion;
pub mod ocean;
pub mod torrent;
pub mod tree_culling;
mod buffers;
mod frame;
mod pieces;
mod pipelines;
mod target;
mod targets;
mod told;
mod uploads;

pub use buffers::*;
use frame::*;
pub use pieces::*;
use pipelines::Pipelines;
pub use pipelines::at_once;
pub use target::Card;
use target::*;
use targets::*;
pub use told::*;
pub use uploads::*;

use crate::ui::hud::Hud;
use crate::world::rings;
use crate::world::stream;
use glam::{DVec3, Mat4, Vec3};
use std::sync::Arc;
use std::sync::atomic::AtomicU8;
use winit::window::Window;

/// The picture before anything is written over it.
const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// What the mesh pass draws: where each pixel's surface is, from the camera
/// (cm), with a cell's width there (0: the sky); and which way it faces,
/// with its material.
const PLACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const FACING: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// How far the water's surface is that a pixel sees (cm), 0: none; and how rough the waves too small to be seen make it (sea_seen.wgsl).
const WATER: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Float;
/// Into how many cells each way a piece of a river near the eye is cut (`vs_uneven`): of 21 cm.
const GRID: u32 = 12;
const GRID_INDICES: u32 = 6 * GRID * GRID;
/// Of a river's surface: how it leans (x, z), how white it is, and how much of it there is, 0: it is none (river_seen.wgsl, `flow_told`).
const FLOW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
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

/// The exposure and when it was set: one pixel (meter.wgsl).
const METER: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

pub use crate::gpu::tree_culling::{Plants, TreeMesh};

/// What the baked trees are drawn with where the graphics card has it: draws told by the graphics card, how many and from which of the frame's trees (tree_culling.rs).
/// (The chunks are drawn with the second too: a draw says which chunk it is.) A card without them (a browser's, a phone's; or as one, `--without`)
/// draws them another way (`Renderer::lacks`): the chunks a call each, the trees' meshes as many draws as there are on the card, read by the shader.
const DRAW_FEATURES: wgpu::Features = wgpu::Features::INDIRECT_FIRST_INSTANCE.union(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);

/// The names `--without` knows the draw features by.
pub const DRAW_FEATURE_NAMES: [(&str, wgpu::Features); 2] = [("first-instance", wgpu::Features::INDIRECT_FIRST_INSTANCE), ("draw-count", wgpu::Features::MULTI_DRAW_INDIRECT_COUNT)];

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: Target,
    pipelines: Pipelines,
    maps: Maps,
    lumber_instances: wgpu::Buffer,
    /// The baked trees' far pictures, once they are given (`far_trees`).
    far_bind: Option<wgpu::BindGroup>,
    /// Which of the two pictures of the exposure the last frame wrote.
    metered: usize,
    globals: wgpu::Buffer,
    /// Of what every pass that draws the world is given (`octrees`), and that.
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    /// What the pass that shows the picture is told (`Hud`).
    hud: wgpu::Buffer,
    /// A flat picture shown in place of the world: the map (map.rs).
    instead: Option<wgpu::BindGroup>,
    /// What the pass that blends the frames is told (taa.wgsl), which
    /// of the two kept pictures the last frame wrote, and the view and the
    /// eye it was drawn from (none: there is no last picture).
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
    /// How many pixels apart the sun's rays are that the targets were made for (`SHADOWS`).
    rays_apart: [u32; 2],
    targets: Targets,
    /// Occlusion culling (occlusion.rs): the pass that reduces each frame's depth, and the last grid that came back.
    reduce: crate::gpu::occlusion::DepthReduce,
    occluders: Option<crate::gpu::occlusion::Occluders>,
    timer: Option<Timer>,
    /// The waves of a generated world's sea and lakes.
    ocean: Option<ocean::Ocean>,
    /// The water of its torrents near the eye.
    torrent: Option<torrent::Torrent>,
    frame: u32,
    nodes: wgpu::Buffer,
    /// More room for the octrees, had of the graphics card and not used yet (`has_more_room`).
    more_room: Option<wgpu::Buffer>,
    grid: wgpu::Buffer,
    /// The chunks drawn this frame, as the shader is told of them.
    instances: wgpu::Buffer,
    /// The pieces of the water's surface, as the shader is told of them.
    water_pieces: wgpu::Buffer,
    /// The rivers' segments and the falls' spray, and the `Streams` they are of.
    river_pieces: [wgpu::Buffer; 2],
    river_indices: wgpu::Buffer,
    /// The triangles of the grid that is laid over a piece of a river near the eye.
    river_grid: wgpu::Buffer,
    rivers_of: Option<Arc<crate::world::water::Streams>>,
    /// The frame's draws of chunks, as indirect draws (`render`).
    chunk_draws: wgpu::Buffer,
    /// The draws of the chunks left out at first as hidden, and of each its chunk's box: given their instance where this frame's grid
    /// does not hide them (`DepthReduce::again`), and drawn after the rest.
    late_draws: wgpu::Buffer,
    late_boxes: wgpu::Buffer,
    /// What of `DRAW_FEATURES` the graphics card lacks, or is to do as if it lacked (`--without`).
    lacks: wgpu::Features,
    /// The baked trees: where they stand, their levels as meshes, and the passes that choose the frame's (tree_culling.rs).
    choose: crate::gpu::tree_culling::Chooser,
    /// The buffers the chunks' meshes are in, and the room left in each (`upload`).
    slabs: Vec<(wgpu::Buffer, stream::Space)>,
    meshes_to_send: ToSend,
    mesher: crate::gpu::mesher::Mesher,
    /// The surfaces the graphics card has made, by the mesher's ticket (none: it has no triangle), until `surface` takes them; and the tickets of those no longer wanted.
    meshed: std::collections::HashMap<u32, Option<SlabPart>>,
    unwanted: std::collections::HashSet<u32>,
    /// The slab what `meshes_to_send` holds is for.
    slab_to_send: usize,
    nodes_to_send: ToSend,
    grid_to_send: ToSend,
    /// The pieces of cut trees on their way down, by their numbers, and where they are this frame.
    loose: Vec<Option<Loose>>,
    loose_instances: wgpu::Buffer,
    /// What moves, for the rays; and the columns of the crowns' map that it was over in the last frame (`over_columns`).
    movers: MoverShapes,
    moved_over: Vec<[i32; 4]>,
    /// Where the eye and the pieces on their way down were in the last frame (`PieceFrame::from_before`).
    frames_before: Option<(DVec3, [PieceFrame; BODIES])>,
    pub width: u32,
    pub height: u32,
}

impl Renderer {
    /// A renderer that draws into `window`, or without one into a picture
    /// of `width` by `height` (`read_image`).
    /// `without`: what of `DRAW_FEATURES` not to use, as on a card that lacks it.
    pub fn new(instance: wgpu::Instance, window: Option<Arc<Window>>, width: u32, height: u32, without: wgpu::Features) -> Renderer {
        let (card, target) = target::open(&instance, window, (width, height), without);
        Renderer::made(card, target, width, height)
    }

    /// A renderer on a card that is open already, away from its window: it draws into a picture until it is given what the menu drew in (`take`).
    /// (A window has one surface at a time, and the menu needs it while this is made, on another thread: it takes seconds.)
    pub fn on(card: Card, (width, height): (u32, u32)) -> Renderer {
        let picture = Target::Picture(texture(&card.device, "no window yet", card.format, wgpu::TextureUsages::RENDER_ATTACHMENT, width, height));
        Renderer::made(card, picture, width, height)
    }

    /// Draws in the window the menu had from now on.
    pub fn take(&mut self, canvas: canvas::Canvas) {
        let (target, size) = canvas.leave();
        self.target = target;
        if size != (self.width, self.height) {
            (self.width, self.height) = size;
            self.target_anew();
        }
    }

    fn made(Card { device, queue, format, compiled }: Card, target: Target, width: u32, height: u32) -> Renderer {
        let lacks = DRAW_FEATURES - device.features();
        if !lacks.is_empty() {
            let names: Vec<&str> = DRAW_FEATURE_NAMES.iter().filter(|(_, feature)| lacks.contains(*feature)).map(|(name, _)| *name).collect();
            println!("drawn without {}, as the graphics card has them not", names.join(" and "));
        }

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(1) },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(2) },
                wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE, ..storage(3) },
            ],
        });
        let told = pipelines::numbers(lacks);
        let choose = crate::gpu::tree_culling::Chooser::new(&device, &told, lacks);
        let compiled = compiled::Compiled::open(&device, compiled.as_deref());
        let (pipelines, mesher, detail) = std::thread::scope(|threads| {
            let mesher = threads.spawn(|| crate::gpu::mesher::Mesher::new(&device));
            let detail = threads.spawn(|| Detail::new(&device, &queue));
            let pipelines = Pipelines::new(&device, compiled.cache.as_ref(), &layout, &told, format, choose.pulled_layout());
            (pipelines, mesher.join().expect("the mesher"), detail.join().expect("the fine detail"))
        });
        compiled.keep();
        let map = |label, format, wide, high| texture(&device, label, format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, wide, high).create_view(&Default::default());
        let maps = Maps {
            crowns: map("crowns", CROWNS, CROWNS_N, CROWNS_N),
            sky: map("sky", SKY, CROWNS_N, CROWNS_N),
            cover: map("cover", COVER, 2 * COVER_N, COVER_N),
            exposure: [0, 1].map(|_| map("meter", METER, 1, 1)),
            ground: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ground"),
                size: wgpu::Extent3d { width: crate::world::ground::N as u32, height: crate::world::ground::N as u32, depth_or_array_layers: crate::world::ground::levels() },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }),
            biomes: biome_map(&device, &queue),
            sky_over: layered(&device, "sky", wgpu::TextureFormat::Rgba16Float, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, crate::sky::weather::MAP as u32, crate::sky::weather::MAP as u32, crate::sky::weather::LAYERS as u32),
            detail,
        };

        let globals = buffer(&device, "globals", size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        if !holds(&device) {
            crate::app::options::refuse(format!("--rings {}: their octrees take {} MB, and the graphics card has {} MB at the most for them", rings::told(","), stream::nodes() * 4 / 1_000_000, device.limits().max_storage_buffer_binding_size / 1_000_000));
        }
        let movers = MoverShapes::new(&device);
        let (nodes, grid, bind) = octrees(&device, &layout, &globals, room_for_octrees(&device), &movers.words);
        let instances = buffer(&device, "instances", size_of::<Instance>() as u64, wgpu::BufferUsages::VERTEX);
        let lumber_instances = buffer(&device, "what lies", 64 * size_of::<LyingThing>() as u64, wgpu::BufferUsages::VERTEX);
        let loose_instances = buffer(&device, "pieces on their way down", (BODIES * size_of::<Instance>()) as u64, wgpu::BufferUsages::VERTEX);
        let chunk_draws = buffer(&device, "chunk draws", 20, wgpu::BufferUsages::INDIRECT);
        let water_pieces = buffer(&device, "water", 20, wgpu::BufferUsages::VERTEX);
        let river_pieces = [56, 24].map(|size| buffer(&device, "rivers", size, wgpu::BufferUsages::VERTEX));
        let river_indices = buffer(&device, "river pieces", 4, wgpu::BufferUsages::INDEX);
        let grid_of: Vec<u16> = (0..GRID * GRID).flat_map(|k| [0, 1, GRID + 1, GRID + 1, 1, GRID + 2].map(|c| (k / GRID * (GRID + 1) + k % GRID + c) as u16)).collect();
        let river_grid = buffer(&device, "river grid", 2 * GRID_INDICES as u64, wgpu::BufferUsages::INDEX);
        queue.write_buffer(&river_grid, 0, bytemuck::cast_slice(&grid_of));
        let late_draws = buffer(&device, "chunk draws, late", 20, wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::STORAGE);
        let late_boxes = buffer(&device, "chunks' boxes, late", 32, wgpu::BufferUsages::STORAGE);
        let hud = buffer(&device, "hud", size_of::<Hud>() as u64, wgpu::BufferUsages::UNIFORM);
        let taa_told = buffer(&device, "taa", size_of::<Taa>() as u64, wgpu::BufferUsages::UNIFORM);
        let targets = Targets::new(&device, &pipelines, &maps, &hud, &taa_told, width, height, SHADOWS[SHADOWS_AT_FIRST].1);
        let timer = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| Timer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("pass timers"), ty: wgpu::QueryType::Timestamp, count: 2 * MEASURES as u32 }),
            resolve: buffer(&device, "timer resolve", 16 * MEASURES as u64, wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(&device, "timer read", 16 * MEASURES as u64, wgpu::BufferUsages::MAP_READ),
            state: Arc::new(AtomicU8::new(0)),
            ns_per_tick: queue.get_timestamp_period(),
            ms: [0.0; MEASURES],
        });
        let reduce = crate::gpu::occlusion::DepthReduce::new(&device, &pipelines.occlusion, &targets.place, width, height);
        let ocean = pipelines.water.as_ref().map(|_| ocean::Ocean::new(&device, &queue, &told));
        let torrent = pipelines.water.as_ref().map(|_| torrent::Torrent::new(&device, &queue, &pipelines::shared(&told), &layout, &pipelines::CORNER));
        Renderer { ocean, torrent, mesher, device, queue, target, pipelines, maps, lumber_instances, far_bind: None, globals, layout, bind, hud, instead: None, taa_told, metered: 0, kept: 0, before: None, rays_before: None, rays_layer: 0, blended: 0, targets, rays_apart: SHADOWS[SHADOWS_AT_FIRST].1, reduce, occluders: None, timer, frame: 0, nodes, more_room: None, grid, instances, water_pieces, river_pieces, river_indices, river_grid, rivers_of: None, chunk_draws, late_draws, late_boxes, lacks, choose, slabs: Vec::new(), meshed: Default::default(), unwanted: Default::default(), meshes_to_send: ToSend::default(), slab_to_send: 0, nodes_to_send: ToSend::default(), grid_to_send: ToSend::default(), loose: Vec::new(), loose_instances, movers, moved_over: Vec::new(), frames_before: None, width, height }
    }

    /// The window has changed size.
    pub fn resize(&mut self, width: u32, height: u32) {
        if !self.target.resize(&self.device, width, height) {
            return;
        }
        (self.width, self.height) = (width, height);
        self.target_anew();
    }

    /// The passes' targets made again, for the size the picture has and for how far apart the sun's rays are.
    fn target_anew(&mut self) {
        let (width, height) = (self.width, self.height);
        self.targets = Targets::new(&self.device, &self.pipelines, &self.maps, &self.hud, &self.taa_told, width, height, self.rays_apart);
        (self.reduce, self.occluders) = (crate::gpu::occlusion::DepthReduce::new(&self.device, &self.pipelines.occlusion, &self.targets.place, width, height), None);
        (self.before, self.rays_before) = (None, None);
    }

    /// Shows a picture in place of the world from now on, a pixel of it (four bytes) to each of the window's; or the world again.
    pub fn show_instead(&mut self, pixels: Option<&[u8]>) {
        self.instead = pixels.map(|pixels| {
            let picture = canvas::flat(&self.device, (self.width, self.height));
            self.queue.write_texture(picture.as_image_copy(), pixels, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.width * 4), rows_per_image: None }, picture.size());
            pipelines::blit_given(&self.device, &self.pipelines.blit, &self.hud, &picture.create_view(&Default::default()))
        });
    }

    /// How high the waves lift the water at the eye (cm). `seconds`: since the start.
    pub fn waves_over(&self, seconds: f64) -> f32 {
        self.ocean.as_ref().map_or(0.0, |ocean| ocean.over((seconds % CLOCK_TURN) as f32))
    }

    /// Waits until the card has done all it was sent.
    pub fn wait(&self) {
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    }

    /// The picture last drawn, as rows of red, green and blue bytes.
    pub fn read_image(&self) -> Vec<u8> {
        self.target.read(&self.device, &self.queue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rings::{self, RINGS};

    /// A place on a piece that has turned and moved, seen from an eye that has moved too, was where the piece had it.
    #[test]
    fn a_place_on_a_falling_piece_is_found_where_it_was() {
        use crate::trees::felled::Pose;
        let foot = DVec3::new(1_630_320.4, 5_712.7, 20_000.2);
        let (eye, eye_then) = (foot + DVec3::new(900.0, 170.0, -300.0), foot + DVec3::new(905.0, 171.0, -310.0));
        let pose = |a: f32, shift: Vec3| Pose { rot: glam::Quat::from_rotation_z(a) * glam::Quat::from_rotation_x(0.3 * a), shift };
        let (now, then) = (pose(0.8, Vec3::new(12.0, -40.0, 3.0)), pose(0.77, Vec3::new(11.0, -36.0, 3.0)));
        let frame = |eye: DVec3, pose| PieceFrame::new(eye, foot, pose, 0, (eye, eye));
        let place = |eye: DVec3, pose: Pose| (foot - eye + (pose.rot * Vec3::new(80.0, 1200.0, -200.0) + pose.shift).as_dvec3()).as_vec3();
        let came = (eye - eye_then).as_vec3();
        let was = frame(eye, now).from_before(&frame(eye_then, then), came);
        assert!((was.transform_point3(place(eye, now)) - place(eye_then, then)).length() < 0.05);
        // (None there in the frame before: as what stands.)
        let was = frame(eye, now).from_before(&PieceFrame::default(), came);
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
