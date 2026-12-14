//! The graphics card's side: the chunks' meshes in two shared buffers, and
//! the pass that draws them into a picture.

use crate::mesh::Vertex;
use crate::rings::{self, RINGS};
use crate::world::{self, World};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3};

const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    sun: [f32; 4],
    rings: [f32; 4],
    eye_in_window: [[f32; 4]; RINGS],
}

/// What the shader is told of a chunk (`VIn` in mesh.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    chunk: [f32; 4],
    ring: [f32; 4],
}

/// A chunk's mesh in the shared buffers.
pub struct Draw {
    pub ring: usize,
    /// The chunk's corner in the world (cm).
    pub corner: DVec3,
    first_index: u32,
    indices: u32,
    base_vertex: i32,
}

/// A list of numbers the fragment shader reads.
fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

pub struct View {
    pub eye: DVec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub sun: Vec3,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind: wgpu::BindGroup,
    colour: wgpu::Texture,
    depth: wgpu::TextureView,
    verts: wgpu::Buffer,
    idx: wgpu::Buffer,
    /// Where the world's rings were loaded round.
    loaded_round: DVec3,
    width: u32,
    height: u32,
}

impl Renderer {
    /// A renderer that draws `world` into a picture of `width` by `height`.
    /// Returns it with a `Draw` for each of the world's meshes, in their order.
    pub fn new(width: u32, height: u32, world: &World) -> (Renderer, Vec<Draw>) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no suitable graphics card");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("device"), required_limits: adapter.limits(), ..Default::default() })).expect("request device");

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                storage(1),
                storage(2),
            ],
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor { label: Some("globals"), size: size_of::<Globals>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // (The numbers the shader shares with the program are written into it from here.)
        let source = format!(
            "const RINGS: u32 = {RINGS}u;\nconst CHUNK: f32 = {}.0;\nconst CHUNK_BITS: u32 = {}u;\nconst WIDTH: u32 = {}u;\nconst EMPTY: u32 = {}u;\nconst SOLID: u32 = {}u;\n{}",
            rings::CHUNK,
            rings::CHUNK_BITS,
            rings::WIDTH,
            world::EMPTY,
            world::SOLID,
            include_str!("shaders/mesh.wgsl")
        );
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mesh"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mesh"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 })),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4] }),
                    Some(wgpu::VertexBufferLayout { array_stride: size_of::<Instance>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4] }),
                ],
            },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(COLOUR.into())] }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            // (Depth the other way round, from 1 near to 0 at the horizon: precise from a few centimetres to any distance.)
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let target = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let colour = target("colour", COLOUR, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = target("depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());

        // All the meshes, one after the other, in one buffer of vertices and one of indices.
        let (mut all_verts, mut all_idx, mut draws) = (Vec::<Vertex>::new(), Vec::<u32>::new(), Vec::new());
        for (ring, corner, mesh) in &world.meshes {
            draws.push(Draw { ring: *ring, corner: *corner, first_index: all_idx.len() as u32, indices: mesh.idx.len() as u32, base_vertex: all_verts.len() as i32 });
            all_verts.extend_from_slice(&mesh.verts);
            all_idx.extend_from_slice(&mesh.idx);
        }
        let filled = |label, bytes: &[u8], usage| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&buffer, 0, bytes);
            buffer
        };
        let verts = filled("vertices", bytemuck::cast_slice(&all_verts), wgpu::BufferUsages::VERTEX);
        let idx = filled("indices", bytemuck::cast_slice(&all_idx), wgpu::BufferUsages::INDEX);
        let nodes = filled("octrees", bytemuck::cast_slice(&world.nodes), wgpu::BufferUsages::STORAGE);
        let grid = filled("grid", bytemuck::cast_slice(&world.grid), wgpu::BufferUsages::STORAGE);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: nodes.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: grid.as_entire_binding() },
            ],
        });
        let loaded_round = world.centre;
        (Renderer { device, queue, pipeline, globals, bind, colour, depth, verts, idx, loaded_round, width, height }, draws)
    }

    /// Draws the chunks in view, and returns how many those were.
    pub fn render(&self, view: &View, draws: &[Draw]) -> usize {
        let aspect = self.width as f32 / self.height as f32;
        let proj = Mat4::perspective_infinite_reverse_rh(view.fov_y, aspect, 5.0);
        // (From the camera: positions are sent as distances from it, so that they stay exact far from the world's origin.)
        let view_proj = proj * Mat4::look_to_rh(Vec3::ZERO, view.forward, view.up);
        // Where the eye is in each ring's window, in the ring's cells.
        let eye_in_window = std::array::from_fn(|l| {
            let first = rings::window(l, self.loaded_round).as_dvec3() * rings::chunk_size(l) as f64;
            ((view.eye - first) / rings::cell(l) as f64).as_vec3().extend(0.0).to_array()
        });
        let globals = Globals { view_proj: view_proj.to_cols_array_2d(), sun: view.sun.extend(0.0).to_array(), rings: [rings::HAND_OVER, rings::BLEND_FROM, (RINGS - 1) as f32, 0.0], eye_in_window };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        // The widest angle from the way the camera looks at which anything is seen: a corner of the picture.
        let half = (view.fov_y * 0.5).tan();
        let widest = (half * (1.0 + aspect * aspect).sqrt()).atan();
        let (mut seen, mut instances) = (Vec::new(), Vec::new());
        for d in draws {
            let size = rings::chunk_size(d.ring) as f32;
            let corner = (d.corner - view.eye).as_vec3();
            if d.indices == 0 || rings::covered_by_finer(d.ring, corner, corner + size) {
                continue;
            }
            // (Round the chunk, a ball: out of view if all of it is further from the way the camera looks than the picture's corner.)
            let (centre, radius) = (corner + size * 0.5, size * 0.87);
            let far = centre.length();
            if far > radius && centre.angle_between(view.forward) > widest + (radius / far).asin() {
                continue;
            }
            instances.push(Instance { chunk: corner.extend(rings::cell(d.ring) as f32).to_array(), ring: [d.ring as f32, 0.0, 0.0, 0.0] });
            seen.push(d);
        }
        let instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("instances"), size: (instances.len().max(1) * size_of::<Instance>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&instance_buffer, 0, bytemuck::cast_slice(&instances));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let colour = self.colour.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mesh"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &colour,
                    depth_slice: None,
                    resolve_target: None,
                    // (The sky, as the shader has it after its tone curve.)
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.194, g: 0.286, b: 0.405, a: 1.0 }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.verts.slice(..));
            pass.set_vertex_buffer(1, instance_buffer.slice(..));
            pass.set_index_buffer(self.idx.slice(..), wgpu::IndexFormat::Uint32);
            for (i, d) in seen.iter().enumerate() {
                pass.draw_indexed(d.first_index..d.first_index + d.indices, d.base_vertex, i as u32..i as u32 + 1);
            }
        }
        self.queue.submit([encoder.finish()]);
        seen.len()
    }

    /// The picture last drawn, as rows of red, green and blue bytes.
    pub fn read_image(&self) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: row as u64 * h as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.colour, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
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
