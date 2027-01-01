//! The programs the graphics card runs for the renderer (gpu.rs): what
//! the shaders are told of the program's numbers, and the pipelines made
//! from the shaders. (The trees' choosing, the mesher and the occlusion
//! have their own, in tree_culling.rs, mesher.rs and occlusion.rs.)
//!
//! They are made all at once, each on a thread, and the fine detail's
//! textures and the mesher beside them: the viewer starts, draws a frame
//! and ends in 0.85 to 0.86 s for 1.08 to 1.12 one after the other. The
//! first start of a program whose shaders have changed, for which the
//! driver has them all to compile, is 6.0 to 7.3 s for 8.0: 4.9 s of it
//! is the light pass alone, one shader and so one thread, where all the
//! others are there after 0.8 s.

use crate::gpu::mesh::Vertex;
use crate::sky::{climate, weather};
use crate::ui::hud;
use crate::world::rings::RINGS;
use crate::world::rocks::{CLIMATES, LOOKS, skin};
use crate::world::strata;
use super::*;
use wgpu::{BindGroupLayout, PipelineLayout, RenderPipeline, ShaderModule, TextureFormat, VertexBufferLayout};

pub struct Pipelines {
    /// The land's chunks; and their leaf cards, which are seen from both sides.
    pub chunks: RenderPipeline,
    pub cards: RenderPipeline,
    /// The chunks whose vertices are a place and no more (`Mesh::place_only`).
    pub place: RenderPipeline,
    /// A baked tree's wood.
    pub wood: RenderPipeline,
    /// The wood, the leaf cards and the masses of what is drawn apart from the land (`draw_loose`).
    pub loose: [RenderPipeline; 3],
    /// The same of what lies (`draw_lumber`).
    pub lumber: [RenderPipeline; 3],
    /// A baked tree far off, a picture of it on a square: and the pictures' layout.
    pub far: RenderPipeline,
    pub far_layout: BindGroupLayout,
    /// Without the first of an indirect draw's instances, the trees' pipelines: their wood, leaf cards and masses, read by the shader.
    pub pulled: Option<[RenderPipeline; 3]>,
    pub first_rays: wgpu::ComputePipeline,
    pub light: RenderPipeline,
    /// (A generated world) how far the water's surface is, where it is flat, and that surface over the picture: sea_seen.wgsl, water.wgsl.
    /// Then the rivers, as the first, and the spray of their falls: river_seen.wgsl, water.wgsl.
    pub water: Option<(RenderPipeline, RenderPipeline, [RenderPipeline; 2], RenderPipeline)>,
    /// The net of the sea round the camera, that the waves move (sea_seen.wgsl).
    pub sea_net: Option<RenderPipeline>,
    /// The voxel view's, in the light pass's place.
    pub voxels: RenderPipeline,
    /// The exposure (meter.wgsl).
    pub meter: RenderPipeline,
    /// Where the broadleaf crowns stand (crowns.wgsl), and what is overhead (cover.wgsl).
    pub crowns: RenderPipeline,
    pub cover: RenderPipeline,
    /// The falling rain and snow: the finished picture again, and the drops and flakes over it (fall.wgsl).
    pub fall_picture: RenderPipeline,
    pub fall: RenderPipeline,
    /// The pass that blends the frames (taa.wgsl), and the one that shows the picture (blit.wgsl).
    pub taa: RenderPipeline,
    pub blit: RenderPipeline,
    /// The occlusion's (occlusion.rs).
    pub occlusion: [wgpu::ComputePipeline; 2],
}

/// What `make` makes of each of these, each on a thread of its own.
pub fn at_once<I: Send, T: Send, const N: usize>(of: [I; N], make: impl Fn(I) -> T + Sync) -> [T; N] {
    let make = &make;
    std::thread::scope(|threads| of.map(|one| threads.spawn(move || make(one))).map(|made| made.join().expect("a thread that makes something for the graphics card")))
}

/// The numbers the shaders share with the program, written before every shader: each is in one place.
/// `lacks`: what of `DRAW_FEATURES` the graphics card has not.
pub fn numbers(lacks: wgpu::Features) -> String {
    let atlas = crate::world::atlas::there();
    let looks = atlas.map_or(vec![([0.0; 3], crate::world::terrain::GRASS)], |atlas| atlas.looks());
    // (Of the land that is worked out, 420 m high at the most, the air hides what is some km off; a generated world has mountains to be seen from 100 km.)
    let air: (f32, f32) = if atlas.is_some() { (4.0e6, 1.5e5) } else { (2.6e5, 1.2e4) };
    let turned = |k: usize| { let (s, c) = weather::OUTLINES[k].1.sin_cos(); format!("vec2<f32>({s:?}, {c:?})") };
    let numbers = [
        ("RINGS: u32", format!("{RINGS}u")),
        ("MESH_WIDER: f32", format!("{:?}", (1 << crate::gpu::mesh::coarser_most()) as f32)),
        ("FAR_VIEWS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::bake::FAR_VIEWS.0 as f32, crate::trees::bake::FAR_VIEWS.1 as f32)),
        ("FAR_TEXELS: f32", format!("{:?}", crate::trees::bake::FAR_TEXELS as f32)),
        ("FAR_MIPS: f32", format!("{:?}", crate::trees::bake::FAR_MIPS as f32)),
        ("GONE_PIXELS: f32", format!("{:?}", crate::trees::bake::GONE_PIXELS)),
        ("GOES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::forest::GOES.0, crate::trees::forest::GOES.1)),
        ("LEVELS: u32", format!("{}u", crate::trees::bake::LEVELS)),
        ("SQUARE_RING: u32", format!("{}u", crate::trees::forest::SQUARE_RING)),
        ("WOOD_LEAST: f32", format!("{:?}", crate::trees::bake::WOOD_LEAST)),
        ("WOOD_GONE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::bake::WOOD_GONE.0, crate::trees::bake::WOOD_GONE.1)),
        ("CROWNS_N: i32", format!("{CROWNS_N}")),
        ("CROWNS_SHIFT: u32", format!("{CROWNS_SHIFT}u")),
        ("CROWNS_COL: i32", format!("{}", 1 << CROWNS_SHIFT)),
        ("COVER_N: i32", format!("{COVER_N}")),
        ("COVER_SHIFT: u32", format!("{COVER_SHIFT}u")),
        ("COVER_COL: i32", format!("{}", 1 << COVER_SHIFT)),
        ("CLOUD_TILE: f32", format!("{:?}", weather::CLOUD_TILE)),
        ("CIRRUS: f32", format!("{:?}", weather::CIRRUS)),
        ("MAP_WIDE: f32", format!("{:?}", weather::MAP_CELL * weather::MAP as f64)),
        ("OUTLINE_WIDE: vec3<f32>", format!("vec3<f32>({})", weather::OUTLINES.map(|(wide, _)| format!("{wide:?}")).join(", "))),
        // (Sine and cosine of how far each is turned.)
        ("OUTLINE_A: vec2<f32>", turned(0)),
        ("OUTLINE_B: vec2<f32>", turned(1)),
        ("OUTLINE_C: vec2<f32>", turned(2)),
        ("CLOCK_TURN: f32", format!("{CLOCK_TURN:?}")),
        ("WAVES_PACE: f32", format!("{:?}", crate::sky::sea::PACE)),
        ("CHUNK: f32", format!("{}.0", rings::CHUNK)),
        ("CHUNK_BITS: u32", format!("{}u", rings::CHUNK_BITS)),
        ("EMPTY: u32", format!("{}u", stream::EMPTY)),
        ("SOLID: u32", format!("{}u", stream::SOLID)),
        ("MISSING: u32", format!("{}u", stream::MISSING)),
        // (How far off the mesh a ray starts, in cells: further than the mesh may be from the octrees' surface.)
        ("BIAS: f32", format!("{:?}", crate::gpu::mesh::TOLERANCE + 0.15)),
        ("BIAS_COARSER: f32", format!("{:?}", 2.0 * crate::gpu::mesh::TOLERANCE_COARSER + 0.05)),
        ("FAR_CELL: f32", format!("{:?}", (1u64 << crate::gpu::mesh::FAR_FROM) as f32)),
        ("BIAS_FAR: f32", format!("{:?}", 2.0 * crate::gpu::mesh::tolerance_far() + 0.05)),
        ("UNIT: f32", format!("{}.0", crate::world::octree::UNIT)),
        ("PLANE_REACH: f32", format!("{:?}", crate::world::octree::PLANE_REACH)),
        ("LAPSE: f32", format!("{:?}", weather::lapse())),
        ("BAND_CM: f32", format!("{:?}", weather::band_cm())),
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
        ("BOX: u32", format!("{}u", crate::gpu::movers::BOX)),
        ("TRIANGLE: u32", format!("{}u", crate::gpu::movers::TRIANGLE)),
        ("LYING: u32", format!("{LYING}u")),
        ("FRAMES: u32", format!("{}u", crate::world::terrain::FRAMES)),
        ("GROWS_COUNT: u32", format!("{}u", crate::world::terrain::GROWS.len())),
        ("GROWS: array<u32, GROWS_COUNT>", format!("array<u32, GROWS_COUNT>({})", crate::world::terrain::GROWS.map(|m| format!("{m}u")).join(", "))),
        ("PIXELS: f32", format!("{:?}", crate::trees::PIXELS)),
        ("LEAF_CARD: f32", format!("{:?}", crate::trees::CARD)),
        ("CARD_OUT: f32", format!("{:?}", crate::trees::CARD_OUT)),
        ("LEAVES_GO: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::LEAVES_GO.0, crate::trees::LEAVES_GO.1)),
        ("MASS_IN: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::MASS_IN.0, crate::trees::MASS_IN.1)),
        ("RING_OUT: f32", format!("{:?}", crate::trees::RING_OUT)),
        ("RING_IN: f32", format!("{:?}", crate::trees::RING_IN)),
        ("GRASS: u32", format!("{}u", crate::world::terrain::GRASS)),
        ("ROCK: u32", format!("{}u", crate::world::terrain::ROCK)),
        ("SAND: u32", format!("{}u", crate::world::terrain::SAND)),
        ("SNOW: u32", format!("{}u", crate::world::terrain::SNOW)),
        ("FALL_SIDE: u32", format!("{FALL_SIDE}u")),
        ("TORRENT_N: i32", format!("{}", crate::gpu::torrent::N)),
        ("TORRENT_CELL: f32", format!("{:?}", crate::gpu::torrent::CELL)),
        ("FOAM_TILE: f32", format!("{:?}", crate::gpu::torrent::TILE as f32)),
        ("FOAM_SLOPES: f32", format!("{:?}", crate::gpu::torrent::SLOPES)),
        ("RIVER_GRID: u32", format!("{GRID}u")),
        ("LIVELY: f32", format!("{:?}", crate::world::water::LIVELY)),
        ("WAVES_TO: f32", format!("{:?}", crate::world::water::UNEVEN)),
        ("FALL_GRIDS: u32", format!("{FALL_GRIDS}u")),
        ("LAND: u32", format!("{}u", crate::world::terrain::LAND)),
        ("FAR_LAND: u32", format!("{}u", crate::world::terrain::FAR_LAND)),
        ("WATER_TOP: u32", format!("{}u", crate::world::terrain::WATER_TOP)),
        // (A generated world: its biomes' colours, each with the material its ground shows, and air as clear as its size asks.)
        ("GENERATED: bool", format!("{}", atlas.is_some())),
        ("BIOME_COUNT: u32", format!("{}u", looks.len())),
        ("BIOME_LOOKS: array<vec4<f32>, BIOME_COUNT>", format!("array<vec4<f32>, BIOME_COUNT>({})", looks.iter().map(|([r, g, b], m)| format!("vec4<f32>({r:?}, {g:?}, {b:?}, {m}.0)")).collect::<Vec<_>>().join(", "))),
        // (The varieties of rock.)
        ("LOOK_COUNT: u32", format!("{}u", LOOKS.len())),
        ("ROCK_TONES: array<vec4<f32>, LOOK_COUNT>", fours("LOOK_COUNT", LOOKS.iter().map(|l| [l.tone[0], l.tone[1], l.tone[2], l.pattern as u32 as f32]))),
        ("ROCK_OTHERS: array<vec4<f32>, LOOK_COUNT>", fours("LOOK_COUNT", LOOKS.iter().map(|l| [l.other[0], l.other[1], l.other[2], 0.0]))),
        // (The seasons by the latitude: climate.rs. How far north the middle of the map lies, and how far a cm goes, in shares of the map.)
        ("NORTH: vec2<f32>", { let high = atlas.map_or(1.0, |atlas| atlas.extent()[1] * 1e5); format!("vec2<f32>(0.5, {:?})", (1.0 / high) as f32) }),
        ("LATITUDES: vec2<f32>", { let (south, north) = world_store::climate::LATITUDES; format!("vec2<f32>({:?}, {:?})", south as f32, north as f32) }),
        ("SEASONS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", climate::SEASONS[0], climate::SEASONS[1])),
        ("CLIMATE_COUNT: u32", format!("{}u", CLIMATES.len())),
        ("ROCK_SKINS: array<vec4<f32>, CLIMATE_COUNT>", fours("CLIMATE_COUNT", CLIMATES.into_iter().map(skin))),
        // (The grounds of a generated world: grounds.wgsl.)
        ("GROUND_STEEPEST: f32", format!("{:?}", crate::gpu::grounds::STEEPEST)),
        ("STRATA_HIGH: i32", format!("{}", strata::HIGH)),
        ("STRATA_SLICE: f32", format!("{:?}", strata::SLICE as f32)),
        ("LIES: array<vec4<f32>, 4>", fours("4", strata::LEVEL.into_iter().chain(strata::FOLDS).map(|(period, high, seed)| [period as f32, high, seed as f32, 0.0]))),
        ("FAULTS: array<vec4<f32>, 2>", fours("2", strata::FAULTS.into_iter().map(|(period, throw, seed)| [period as f32, throw, seed as f32, strata::FAULT]))),
        ("COLUMN_FOLDED: array<f32, 6>", format!("array<f32, 6>({})", strata::COLUMNS.map(|column| format!("{:?}", strata::folded(column))).join(", "))),
        ("AIR_REACH: f32", format!("{:?}", air.0)),
        ("AIR_TOP: f32", format!("{:?}", air.1)),
        // (What the land's own ground shows, and the maps of where it is rock: `ground_kind` in materials.wgsl, ground.rs.)
        ("GROUND_SPAN: i32", format!("{}", crate::world::ground::N * crate::world::ground::CELL)),
        ("GROUND_N: f32", format!("{:?}", crate::world::ground::N as f32)),
        ("GROUND_CELL: f32", format!("{:?}", crate::world::ground::CELL as f32)),
        ("GROUND_REACH: f32", format!("{:?}", crate::world::ground::REACH as f32)),
        ("GROUND_LEVELS: u32", format!("{}u", crate::world::ground::levels())),
        ("SNOW_LINE: f32", format!("{:?}", crate::world::terrain::SNOW_LINE)),
        ("WATER: f32", format!("{:?}", crate::world::terrain::WATER)),
        ("SAND_UNDER: f32", format!("{:?}", crate::world::terrain::WATER + crate::world::terrain::SAND_OVER)),
        // (The trees' rule, for the woods drawn on the grass from too far for trees: `far_wood` in materials.wgsl.)
        ("WOODS_FROM: u32", format!("{}u", crate::trees::woods_from())),
        ("FOREST_PERIODS: vec2<i32>", format!("vec2<i32>({}, {})", crate::world::terrain::FOREST_NOISES[0].0, crate::world::terrain::FOREST_NOISES[1].0)),
        ("FOREST_SEEDS: vec2<u32>", format!("vec2<u32>({}u, {}u)", crate::world::terrain::FOREST_NOISES[0].1, crate::world::terrain::FOREST_NOISES[1].1)),
        ("FOREST_FINE: f32", format!("{:?}", crate::world::terrain::FOREST_FINE)),
        ("FOREST_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::world::terrain::FOREST_EDGES.0, crate::world::terrain::FOREST_EDGES.1)),
        ("TREELINE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::world::terrain::TREELINE.0, crate::world::terrain::TREELINE.1)),
        ("TREELINE_PERIOD: i32", format!("{}", crate::world::terrain::TREELINE_NOISE.0)),
        ("TREELINE_SEED: u32", format!("{}u", crate::world::terrain::TREELINE_NOISE.1)),
        ("GROVE_WIDE: i32", format!("{}", crate::trees::GROVE_WIDE)),
        ("GROVE_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::GROVE_EDGES.0, crate::trees::GROVE_EDGES.1)),
        ("GROVE_SEEDS: vec3<u32>", format!("vec3<u32>({}u, {}u, {}u)", crate::world::terrain::SEED ^ crate::trees::BIRCH_GROVES, crate::world::terrain::SEED ^ crate::trees::CHERRIES, crate::world::terrain::SEED ^ crate::trees::GINKGOS)),
        ("BIRCH_EDGES: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::BIRCH_EDGES.0, crate::trees::BIRCH_EDGES.1)),
        ("GROVE_SHARE: f32", format!("{:?}", crate::trees::GROVE_SHARE)),
        ("UNEVEN: f32", format!("{:?}", crate::trees::BANDS_UNEVEN)),
        ("UNEVEN_PERIOD: i32", format!("{}", crate::trees::UNEVEN_NOISE.0)),
        ("UNEVEN_SEED: u32", format!("{}u", crate::trees::UNEVEN_NOISE.1)),
        ("TREES_FROM: f32", format!("{:?}", crate::world::terrain::WATER + crate::trees::SHORE)),
        ("STEEPEST: f32", format!("{:?}", crate::trees::STEEPEST)),
        ("CANOPY_CHANCE: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::chances().0.0, crate::trees::chances().0.1)),
        ("BIRCH_CHANCE: f32", format!("{:?}", crate::trees::chances().1)),
        ("FAR_CROWNS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::FAR_CROWNS.0, crate::trees::FAR_CROWNS.1)),
        ("FIRS: vec2<f32>", format!("vec2<f32>({:?}, {:?})", crate::trees::FIRS.0, crate::trees::FIRS.1)),
        ("PINES: vec4<f32>", format!("vec4<f32>({:?}, {:?}, {:?}, {:?})", crate::world::terrain::WATER + crate::trees::PINES.0, crate::world::terrain::WATER + crate::trees::PINES.1, crate::trees::PINES.2, crate::trees::PINES.3)),
        ("LEAVES: u32", format!("{}u", crate::world::terrain::LEAVES)),
        ("NEEDLES: u32", format!("{}u", crate::world::terrain::NEEDLES)),
        ("JUNIPER: u32", format!("{}u", crate::world::terrain::JUNIPER)),
        // (The trees chosen on the graphics card: tree_culling.wgsl.)
        ("TREES_BAKED: u32", format!("{}u", crate::trees::bake::count())),
        ("TREE_MESHES: u32", format!("{}u", crate::gpu::tree_culling::meshes())),
        ("TREE_SQUARE: f32", format!("{:?}", crate::trees::forest::TILE as f32)),
        ("TREE_KEPT: f32", format!("{:?}", crate::trees::forest::KEPT as f32)),
        ("FAR_PIXELS: f32", format!("{:?}", crate::trees::bake::FAR_PIXELS)),
        // (Without the first of an indirect draw's instances: `Chooser::draw`.)
        ("TREES_PULLED: bool", format!("{}", lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE))),
        ("MESH_BITS: u32", format!("{}u", crate::gpu::tree_culling::MESH_BITS)),
        ("BIRCH_LEAVES: u32", format!("{}u", crate::world::terrain::BIRCH_LEAVES)),
        ("GINKGO_LEAVES: u32", format!("{}u", crate::world::terrain::GINKGO_LEAVES)),
        ("MAPLE_LEAVES: u32", format!("{}u", crate::world::terrain::MAPLE_LEAVES)),
        ("CHERRY_LEAVES: u32", format!("{}u", crate::world::terrain::CHERRY_LEAVES)),
        ("FERN_LEAVES: u32", format!("{}u", crate::world::terrain::FERN_LEAVES)),
        ("CHERRY_BARK: u32", format!("{}u", crate::world::terrain::CHERRY_BARK)),
        ("BARK: u32", format!("{}u", crate::world::terrain::BARK)),
        ("BIRCH: u32", format!("{}u", crate::world::terrain::BIRCH)),
        ("PINE_BARK: u32", format!("{}u", crate::world::terrain::PINE_BARK)),
        ("GINKGO_BARK: u32", format!("{}u", crate::world::terrain::GINKGO_BARK)),
    ];
    numbers.iter().map(|(name, value)| format!("const {name} = {value};\n")).collect()
}

/// Numbers by four, as an array of the shaders'.
fn fours(count: &str, all: impl Iterator<Item = [f32; 4]>) -> String {
    let all: Vec<String> = all.map(|[x, y, z, w]| format!("vec4<f32>({x:?}, {y:?}, {z:?}, {w:?})")).collect();
    format!("array<vec4<f32>, {count}>({})", all.join(", "))
}

/// A pipeline that draws over the whole of `targets`, or over them what its vertices say.
fn over(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>, label: &str, module: &ShaderModule, (vs, fs): (&str, &str), layout: Option<&PipelineLayout>, targets: &[wgpu::ColorTargetState]) -> RenderPipeline {
    let targets: Vec<_> = targets.iter().cloned().map(Some).collect();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout,
        vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &targets }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache,
    })
}

/// A pipeline of the mesh pass: what is seen in each pixel, and how far it is.
fn seen(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>, module: &ShaderModule, layout: &PipelineLayout, (label, vs, fs, buffers, primitive): PipelineParts) -> RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(PLACE.into()), Some(FACING.into())] }),
        primitive,
        // (Depth the other way round, from 1 near to 0 at the horizon: precise from a few centimetres to any distance.)
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
        multisample: Default::default(),
        multiview_mask: None,
        cache,
    })
}

/// Its label, its vertex shader and its fragment shader, the buffers it draws from, and its triangles.
type PipelineParts<'a> = (&'a str, &'a str, &'a str, &'a [Option<VertexBufferLayout<'a>>], wgpu::PrimitiveState);

/// A buffer of vertices, or of what is drawn of each, one `size` bytes long.
fn each_of(size: usize, step_mode: wgpu::VertexStepMode, attributes: &[wgpu::VertexAttribute]) -> Option<VertexBufferLayout<'_>> {
    Some(VertexBufferLayout { array_stride: size as u64, step_mode, attributes })
}

/// The one that shows a picture with what is written over it.
pub fn blit(device: &wgpu::Device, format: TextureFormat) -> RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("blit"), source: wgpu::ShaderSource::Wgsl((hud::wgsl() + include_str!("../shaders/blit.wgsl")).into()) });
    over(device, None, "blit", &module, ("vs", "fs"), None, &[format.into()])
}

/// What it is given: `hud`, and the picture.
pub fn blit_given(device: &wgpu::Device, blit: &RenderPipeline, hud: &wgpu::Buffer, shown: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("blit"),
        layout: &blit.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: hud.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shown) }],
    })
}

/// What comes before every shader that draws the world. `told`: `numbers`.
pub fn shared(told: &str) -> String {
    told.to_string() + concat!(include_str!("../shaders/globals.wgsl"), include_str!("../shaders/seasons.wgsl"), include_str!("../shaders/air.wgsl"), include_str!("../shaders/leaves.wgsl"), include_str!("../shaders/rays.wgsl"))
}

/// A corner of the rivers' pieces (`rivers::Corner`), as the shaders read it.
pub const CORNER: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x3, 3 => Float32x3];

impl Pipelines {
    /// `layout`: of what every pass that draws the world is given (`octrees`). `told`: `numbers`. `format`: the window's or the picture's.
    /// `cache`: the shaders compiled before (compiled.rs). `pulled`: the layout the trees are read by where the card lacks the first of an indirect draw's instances.
    pub fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>, layout: &BindGroupLayout, told: &str, format: TextureFormat, pulled: Option<&BindGroupLayout>) -> Pipelines {
        let shared = shared(told);
        let shader = |label: &str, source: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl((shared.clone() + source).into()) });
        let group = |label, entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
        let given = |label, groups: &[Option<&BindGroupLayout>]| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: groups, immediate_size: 0 });

        let world = given("world", &[Some(layout)]);
        let flat = |binding, view_dimension| wgpu::BindGroupLayoutEntry { ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension, multisampled: false }, ..read_texture(binding) };
        let sampler = wgpu::BindGroupLayoutEntry { ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), ..read_texture(4) };
        let light_reads = group("light", &[read_texture(0), read_texture(1), detail_texture(2), detail_texture(3), sampler, read_layers(5), read_layers(13), detail_texture(6), detail_texture(7), read_texture(8), read_texture(9), flat(10, wgpu::TextureViewDimension::D2), read_texture(11), flat(12, wgpu::TextureViewDimension::D2Array), whole_numbers(14), read_texture(15), read_texture(16), flat(17, wgpu::TextureViewDimension::D2Array), wgpu::BindGroupLayoutEntry { binding: 18, ..sampler }, flat(19, wgpu::TextureViewDimension::D2Array), read_texture(20), flat(21, wgpu::TextureViewDimension::D2Array)]);
        let light_given = given("light", &[Some(layout), Some(&light_reads)]);
        let water_given = given("water", &[Some(layout), Some(&light_reads), Some(&group("water", &[read_texture(0), read_texture(1)]))]);
        let meter_given = given("meter", &[Some(layout), Some(&group("meter", &[read_texture(0), read_texture(1)]))]);
        // (What the first rays read, and write: first.wgsl.)
        let in_compute = |entry: wgpu::BindGroupLayoutEntry| wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::COMPUTE, ..entry };
        let written = |binding, format| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension: wgpu::TextureViewDimension::D2 }, count: None };
        let first_given = given("first rays", &[Some(layout), Some(&group("first rays", &[in_compute(read_texture(0)), in_compute(read_texture(1)), written(2, FIRST), written(3, FIRST_AT)]))]);
        let in_both = wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT, ..read_texture(0) };
        let fall_given = given("fall", &[Some(layout), Some(&group("fall", &[in_both, read_texture(1), read_texture(2)]))]);
        let far_layout = group("far trees", &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }));
        let far_given = given("far trees", &[Some(layout), Some(&far_layout)]);
        let pulled_given = pulled.map(|pulled| given("trees, read by the shader", &[Some(layout), Some(pulled)]));

        std::thread::scope(|threads| {
            let screens = threads.spawn(|| at_once([
                ("light", concat!(include_str!("../shaders/materials.wgsl"), include_str!("../shaders/grounds.wgsl"), include_str!("../shaders/sky.wgsl"), include_str!("../shaders/light.wgsl")), Some(&light_given), &[SCENE][..]),
                ("voxels", include_str!("../shaders/voxels.wgsl"), Some(&world), &[SCENE]),
                ("meter", include_str!("../shaders/meter.wgsl"), Some(&meter_given), &[METER]),
                ("crowns", include_str!("../shaders/crowns.wgsl"), Some(&world), &[CROWNS, SKY]),
                ("cover", include_str!("../shaders/cover.wgsl"), Some(&world), &[COVER]),
                ("taa", include_str!("../shaders/taa.wgsl"), None, &[KEPT]),
            ], |(label, source, given, formats)| over(device, cache, label, &shader(label, source), ("vs", "fs"), given, &formats.iter().map(|&f| f.into()).collect::<Vec<_>>())));
            let first_rays = threads.spawn(|| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("first"), layout: Some(&first_given), module: &shader("first", include_str!("../shaders/first.wgsl")), entry_point: Some("rays"), compilation_options: Default::default(), cache }));
            const PIECE: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
            const FALL: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
            let water = crate::world::atlas::there().map(|_| threads.spawn(|| {
                let river_given = given("rivers", &[Some(layout), Some(&crate::gpu::torrent::layout(device))]);
                let sea_given = given("sea", &[Some(layout), Some(&crate::gpu::ocean::layout(device))]);
                let seen = |label, source, given: &PipelineLayout, (vs, fs), piece, topology| {
                    let (module, piece) = (shader(label, source), [piece]);
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(given),
                        vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &piece },
                        fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(WATER.into()), Some(FLOW.into())] }),
                        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
                        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
                        multisample: Default::default(),
                        multiview_mask: None,
                        cache,
                    })
                };
                let still = concat!(include_str!("../shaders/sea.wgsl"), include_str!("../shaders/sea_seen.wgsl"));
                const TILE: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x4];
                let net = seen("sea seen", still, &sea_given, ("vs_net", "fs_sea"), each_of(16, wgpu::VertexStepMode::Instance, &TILE), wgpu::PrimitiveTopology::TriangleList);
                let far = seen("water seen", still, &sea_given, ("vs_flat", "fs_sea"), each_of(20, wgpu::VertexStepMode::Instance, &PIECE), wgpu::PrimitiveTopology::TriangleStrip);
                let river = seen("river seen", concat!(include_str!("../shaders/flow_patterns.wgsl"), include_str!("../shaders/river_seen.wgsl")), &river_given, ("vs_river", "fs_river"), each_of(56, wgpu::VertexStepMode::Vertex, &CORNER), wgpu::PrimitiveTopology::TriangleList);
                // (A piece of four corners at a time, that the shader lays a grid over.)
                let four: [wgpu::VertexAttribute; 16] = std::array::from_fn(|k| wgpu::VertexAttribute { format: CORNER[k % 4].format, offset: CORNER[k % 4].offset + 56 * (k as u64 / 4), shader_location: k as u32 });
                let uneven = seen("river seen near", concat!(include_str!("../shaders/flow_patterns.wgsl"), include_str!("../shaders/river_seen.wgsl")), &river_given, ("vs_uneven", "fs_river"), each_of(224, wgpu::VertexStepMode::Instance, &four), wgpu::PrimitiveTopology::TriangleList);
                let module = shader("water", concat!(include_str!("../shaders/materials.wgsl"), include_str!("../shaders/grounds.wgsl"), include_str!("../shaders/sky.wgsl"), include_str!("../shaders/light.wgsl"), include_str!("../shaders/water.wgsl")));
                let spray = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("spray"),
                    layout: Some(&water_given),
                    vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_spray"), compilation_options: Default::default(), buffers: &[each_of(24, wgpu::VertexStepMode::Instance, &FALL)] },
                    fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_spray"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: SCENE, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })] }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache,
                });
                ((far, over(device, cache, "water", &module, ("vs", "fs_over"), Some(&water_given), &[SCENE.into()]), [river, uneven], spray), net)
            }));
            let falling = threads.spawn(|| {
                let module = shader("fall", include_str!("../shaders/fall.wgsl"));
                at_once([("fall: the picture", ("vs_picture", "fs_picture"), None), ("fall", ("vs", "fs"), Some(wgpu::BlendState::ALPHA_BLENDING))], |(label, entries, blend)| over(device, cache, label, &module, entries, Some(&fall_given), &[wgpu::ColorTargetState { format: KEPT, blend, write_mask: wgpu::ColorWrites::ALL }]))
            });
            let blit = threads.spawn(|| blit(device, format));
            let occlusion = threads.spawn(|| crate::gpu::occlusion::pipelines(device));

            use wgpu::VertexStepMode::{Instance as AnInstance, Vertex as AVertex};
            const VERTEX: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 4 => Uint8x4];
            const WOOD: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 4 => Uint8x4, 5 => Float32];
            const INSTANCE: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 8 => Float32x4];
            let vertex = each_of(size_of::<Vertex>(), AVertex, &VERTEX);
            let wood = each_of(size_of::<crate::trees::bake::WoodVertex>(), AVertex, &WOOD);
            let instance = each_of(size_of::<Instance>(), AnInstance, &INSTANCE[..2]);
            let lumber = each_of(size_of::<LyingThing>(), AnInstance, &INSTANCE);
            let place = [each_of(PLACE_BYTES as usize, AVertex, &VERTEX[..1]), instance.clone()];
            let (whole, whole_lumber) = ([vertex.clone(), instance.clone()], [vertex, lumber.clone()]);
            let (wooden, wooden_lumber) = ([wood.clone(), instance], [wood, lumber]);
            let square = wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32, 4 => Float32, 5 => Sint32x2, 6 => Uint32];
            let far = [each_of(size_of::<Plant>(), AnInstance, &square)];
            let closed = wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() };
            // A leaf card is seen from both its sides: drawn whichever way it is turned. (Each was two triangles more, turned over.)
            let card = wgpu::PrimitiveState::default();
            let strip = wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() };
            let module = shader("mesh", include_str!("../shaders/mesh.wgsl"));
            let (seen_ones, far, pulled) = std::thread::scope(|threads| {
                let far = threads.spawn(|| seen(device, cache, &module, &far_given, ("mesh: far trees", "vs_far", "fs_far", &far, strip)));
                let pulled = pulled_given.as_ref().map(|given| at_once([("vs_pulled_wood", closed), ("vs_pulled_cards", card), ("vs_pulled_masses", closed)], |(entry, triangles)| seen(device, cache, &module, given, (entry, entry, "fs", &[], triangles))));
                let ones: [PipelineParts; 10] = [
                    ("mesh", "vs", "fs", &whole, closed),
                    ("mesh: leaf cards", "vs", "fs", &whole, card),
                    ("mesh: places only", "vs_place", "fs_place", &place, closed),
                    ("mesh: baked wood", "vs_wood", "fs", &wooden, closed),
                    ("mesh: loose wood", "vs_wood", "fs_loose", &wooden, closed),
                    ("mesh: loose leaf cards", "vs", "fs_loose", &whole, card),
                    ("mesh: loose masses", "vs", "fs_loose", &whole, closed),
                    ("mesh: cut wood", "vs_wood_lumber", "fs_loose", &wooden_lumber, closed),
                    ("mesh: cut leaf cards", "vs_lumber", "fs_loose", &whole_lumber, card),
                    ("mesh: cut masses", "vs_lumber", "fs_loose", &whole_lumber, closed),
                ];
                (at_once(ones, |one| seen(device, cache, &module, &world, one)), far.join().expect("the far trees' pipeline"), pulled)
            });
            let [chunks, cards, place, wood, loose_wood, loose_cards, loose_masses, cut_wood, cut_cards, cut_masses] = seen_ones;
            let [light, voxels, meter, crowns, cover, taa] = screens.join().expect("the pipelines over the screen");
            let [fall_picture, fall] = falling.join().expect("the falling rain's pipelines");
            let (first_rays, blit, occlusion) = (first_rays.join().expect("the first rays' pipeline"), blit.join().expect("the last pass's pipeline"), occlusion.join().expect("the occlusion's pipelines"));
            let (water, sea_net) = water.map(|made| made.join().expect("the water's pipelines")).unzip();
            Pipelines { water, sea_net, chunks, cards, place, wood, loose: [loose_wood, loose_cards, loose_masses], lumber: [cut_wood, cut_cards, cut_masses], far, far_layout, pulled, first_rays, light, voxels, meter, crowns, cover, fall_picture, fall, taa, blit, occlusion }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws each ground of a generated world and each pattern of rock at some places, as two rings do.
    /// Rings count places from corners of their own, and lack what small relief is finer than their
    /// cells, so that they have level ground at other heights: neither may be seen.
    const SEEN_BY_TWO: &str = "
fn drawn(kind: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, far: f32) -> Look {
    var shown = Shown(vec3<f32>(0.0), 0.0, 0.0);
    var colour = vec3<f32>(0.5);
    if (kind < 10u) {
        let rock = rock_ground(base, local, n, foot, pile_lies(base, local), far * 0.001);
        shown = rock.shown;
        colour = skinned(rock.colour, base, local, n, foot, shown);
    } else if (kind == 10u) {
        shown = sand_ground(base, local, n, foot, 0.0);
    } else {
        shown = lying_ground(i32(kind) - 11 + G_PEBBLES, base, local, foot, 190, 1500);
    }
    return Look(colour * (1.0 + 0.5 * shown.tone + 0.3 * shown.high), normalize(n - 0.7 * (shown.lean - n * dot(shown.lean, n))), 1.0);
}
struct Seen { by_one: vec4<f32>, by_other: vec4<f32>, higher: vec4<f32>, normals: vec4<f32> }
@group(2) @binding(0) var<storage, read_write> seen: array<Seen>;
@compute @workgroup_size(64)
fn look_twice(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    let kind = k % 20u;
    let slope = (k / 20u) % 3u;
    let far = array<f32, 5>(150.0, 900.0, 5000.0, 30000.0, 200000.0)[(k / 60u) % 5u];
    let lot = pcg(k / 300u);
    rock_kind = min(kind, 9u);
    rock_tone = vec3<f32>(0.4, 0.3, 0.2);
    rock_other = vec3<f32>(0.2, 0.3, 0.4);
    rock_skin = vec4<f32>(0.7);
    let n = normalize(array<vec3<f32>, 3>(vec3<f32>(0.05, 1.0, 0.03), vec3<f32>(0.5, 0.8, -0.3), vec3<f32>(-0.9, 0.2, 0.4))[slope]);
    // (Whole chunks: of 41 cm cells for the one, 5 km further on for the other.)
    let base = (vec3<i32>(vec3<u32>(lot, pcg(lot), pcg(pcg(lot))) % vec3<u32>(2000u, 60u, 4000u)) - vec3<i32>(1000, 20, 2000)) * 2624 * 10;
    let whole = base / 64 * 64;
    let local = vec3<f32>(vec3<u32>(pcg(lot + 1u), pcg(lot + 2u), pcg(lot + 3u)) % vec3<u32>(2600u)) + 0.37;
    let on = vec3<i32>(64 * 129, -64 * 65, 64 * 257);
    let foot = foot_of(normalize(vec3<f32>(-0.3, -0.8, -0.2)), far, n);
    let one = drawn(kind, whole, local, n, foot, far);
    let other = drawn(kind, whole + on, local - vec3<f32>(on), n, foot, far);
    let higher = drawn(kind, whole, local + vec3<f32>(0.0, 70.0, 0.0), n, foot, far);
    seen[k] = Seen(vec4<f32>(one.colour, 0.0), vec4<f32>(other.colour, 0.0), vec4<f32>(higher.colour, 0.0), vec4<f32>(dot(one.normal, other.normal), dot(one.normal, higher.normal), 0.0, 0.0));
}
";

    #[test]
    fn a_ground_looks_the_same_in_every_ring() {
        const COUNT: usize = 300 * 64;
        let (Card { device, queue, .. }, _) = target::open(&wgpu::Instance::default(), None, (1, 1), wgpu::Features::empty());
        let told = numbers(DRAW_FEATURES - device.features()).replace("const GENERATED: bool = false;", "const GENERATED: bool = true;");
        assert!(told.contains("const GENERATED: bool = true;"));
        let source = told + concat!(include_str!("../shaders/globals.wgsl"), include_str!("../shaders/seasons.wgsl"), include_str!("../shaders/air.wgsl"), include_str!("../shaders/leaves.wgsl"), include_str!("../shaders/rays.wgsl"), include_str!("../shaders/materials.wgsl"), include_str!("../shaders/grounds.wgsl"), include_str!("../shaders/sky.wgsl"), include_str!("../shaders/light.wgsl")) + SEEN_BY_TWO;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("two rings"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("two rings"), layout: None, module: &module, entry_point: Some("look_twice"), compilation_options: Default::default(), cache: None });
        let globals = buffer(&device, "globals", size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        let bytes = (COUNT * 64) as u64;
        let (out, read) = (buffer(&device, "seen", bytes, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC), buffer(&device, "read", bytes, wgpu::BufferUsages::MAP_READ));
        let detail = Detail::new(&device, &queue);
        let bind = |k: u32, entries: &[wgpu::BindGroupEntry]| device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipeline.get_bind_group_layout(k), entries });
        let groups = [bind(0, &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }]), bind(1, &detail.given()), bind(2, &[wgpu::BindGroupEntry { binding: 0, resource: out.as_entire_binding() }])];
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            groups.iter().enumerate().for_each(|(k, group)| pass.set_bind_group(k as u32, group, &[]));
            pass.dispatch_workgroups(COUNT as u32 / 64 , 1, 1);
        }
        encoder.copy_buffer_to_buffer(&out, 0, &read, 0, bytes);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let seen: Vec<f32> = bytemuck::pod_collect_to_vec(&read.slice(..).get_mapped_range().expect("mapped"));
        // For each ground: how many places look otherwise to another ring, and how many to one that has them 70 cm higher.
        let mut wrong = [[0; 2]; 20];
        for (k, one) in seen.chunks_exact(16).enumerate() {
            let off = |from: usize| (0..3).map(|c| (one[c] - one[from + c]).abs()).fold(0.0, f32::max);
            assert!(one[..3].iter().sum::<f32>() > 0.01, "nothing was drawn");
            // (The turned normals are only near by.)
            wrong[k % 20][0] += (off(4) > 0.02 || one[12] < 0.995) as i32;
            wrong[k % 20][1] += ((k / 20) % 3 == 0 && (off(8) > 0.02 || one[13] < 0.995)) as i32;
        }
        println!("{wrong:?}");
        assert!(wrong.iter().all(|w| w[0] <= 5 && w[1] == 0), "rock by its pattern, sand, and what lies, from pebbles on: {wrong:?}");
    }
}
