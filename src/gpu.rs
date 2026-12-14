//! The graphics card's side: the chunks' meshes and voxels, and the pass
//! that draws them, into the window or into a picture.

use crate::mesh::{Mesh, Vertex};
use crate::rings::{self, RINGS, WIDTH};
use crate::stream;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Mat4, Vec3};
use std::sync::Arc;
use winit::window::Window;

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

/// A chunk's mesh on the graphics card: its vertices, then its indices, in one buffer.
pub struct ChunkMesh {
    buffer: wgpu::Buffer,
    vertex_bytes: u64,
    pub indices: u32,
}

impl ChunkMesh {
    pub fn bytes(&self) -> u64 {
        self.buffer.size()
    }
}

/// A chunk to draw: its ring, which chunk of the ring it is, whether it
/// stands in for the ring before (see `Streamer::draws`), and its mesh.
pub struct Draw<'a> {
    pub ring: usize,
    pub chunk: IVec3,
    pub stands_in: bool,
    pub mesh: &'a ChunkMesh,
}

pub struct View {
    pub eye: DVec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub sun: Vec3,
}

/// What a frame was drawn of.
#[derive(Default, Clone, Copy)]
pub struct Drawn {
    pub chunks: usize,
    pub triangles: usize,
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
    globals: wgpu::Buffer,
    bind: wgpu::BindGroup,
    depth: wgpu::TextureView,
    nodes: wgpu::Buffer,
    grid: wgpu::Buffer,
    /// The chunks drawn this frame, as the shader is told of them.
    instances: wgpu::Buffer,
    pub width: u32,
    pub height: u32,
}

/// A list of numbers the fragment shader reads.
fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, width: u32, height: u32) -> wgpu::Texture {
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
}

fn depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    texture(device, "depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT, width, height).create_view(&Default::default())
}

impl Renderer {
    /// A renderer that draws into `window`, or without one into a picture
    /// of `width` by `height` (`read_image`).
    pub fn new(instance: wgpu::Instance, window: Option<Arc<Window>>, width: u32, height: u32) -> Renderer {
        let surface = window.map(|w| instance.create_surface(w).expect("create surface"));
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no suitable graphics card");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("device"), required_limits: adapter.limits(), ..Default::default() })).expect("request device");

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
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                storage(1),
                storage(2),
            ],
        });
        // (The numbers the shader shares with the program are written into it from here.)
        let source = format!(
            "const RINGS: u32 = {RINGS}u;\nconst CHUNK: f32 = {}.0;\nconst CHUNK_BITS: u32 = {}u;\nconst WIDTH: u32 = {WIDTH}u;\nconst EMPTY: u32 = {}u;\nconst SOLID: u32 = {}u;\nconst MISSING: u32 = {}u;\n{}",
            rings::CHUNK,
            rings::CHUNK_BITS,
            stream::EMPTY,
            stream::SOLID,
            stream::MISSING,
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
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            // (Depth the other way round, from 1 near to 0 at the horizon: precise from a few centimetres to any distance.)
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Greater), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let globals = buffer(&device, "globals", size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        let nodes = buffer(&device, "octrees", stream::NODES as u64 * 4, wgpu::BufferUsages::STORAGE);
        let grid = buffer(&device, "grid", (RINGS as i32 * WIDTH * WIDTH * WIDTH) as u64 * 4, wgpu::BufferUsages::STORAGE);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: nodes.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: grid.as_entire_binding() },
            ],
        });
        let instances = buffer(&device, "instances", size_of::<Instance>() as u64, wgpu::BufferUsages::VERTEX);
        let depth = depth(&device, width, height);
        Renderer { device, queue, target, pipeline, globals, bind, depth, nodes, grid, instances, width, height }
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
        self.depth = depth(&self.device, width, height);
    }

    /// Puts a mesh on the graphics card. None if it has no triangle.
    pub fn upload(&self, mesh: &Mesh) -> Option<ChunkMesh> {
        if mesh.idx.is_empty() {
            return None;
        }
        let (verts, idx): (&[u8], &[u8]) = (bytemuck::cast_slice(&mesh.verts), bytemuck::cast_slice(&mesh.idx));
        let buffer = buffer(&self.device, "chunk", (verts.len() + idx.len()) as u64, wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX);
        self.queue.write_buffer(&buffer, 0, verts);
        self.queue.write_buffer(&buffer, verts.len() as u64, idx);
        Some(ChunkMesh { buffer, vertex_bytes: verts.len() as u64, indices: mesh.idx.len() as u32 })
    }

    /// Writes a chunk's octree among the nodes, from node `at`.
    pub fn write_nodes(&self, at: u32, tree: &[u32]) {
        self.queue.write_buffer(&self.nodes, at as u64 * 4, bytemuck::cast_slice(tree));
    }

    /// Writes ring `l`'s part of the grid (`Streamer::grid`).
    pub fn write_grid(&self, l: usize, grid: &[u32]) {
        self.queue.write_buffer(&self.grid, (l * grid.len()) as u64 * 4, bytemuck::cast_slice(grid));
    }

    /// Draws those of the chunks that are in view. `windows` is each
    /// ring's window, as the grid was written for it.
    pub fn render(&mut self, view: &View, windows: &[IVec3; RINGS], draws: &[Draw]) -> Drawn {
        let aspect = self.width as f32 / self.height as f32;
        let proj = Mat4::perspective_infinite_reverse_rh(view.fov_y, aspect, 5.0);
        // (From the camera: positions are sent as distances from it, so that they stay exact far from the world's origin.)
        let view_proj = proj * Mat4::look_to_rh(Vec3::ZERO, view.forward, view.up);
        // Where the eye is in each ring's window, in the ring's cells.
        let eye_in_window = std::array::from_fn(|l| {
            let first = windows[l].as_dvec3() * rings::chunk_size(l) as f64;
            ((view.eye - first) / rings::cell(l) as f64).as_vec3().extend(0.0).to_array()
        });
        let globals = Globals { view_proj: view_proj.to_cols_array_2d(), sun: view.sun.extend(0.0).to_array(), rings: [rings::HAND_OVER, rings::BLEND_FROM, (RINGS - 1) as f32, 0.0], eye_in_window };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        // The widest angle from the way the camera looks at which anything is seen: a corner of the picture.
        let half = (view.fov_y * 0.5).tan();
        let widest = (half * (1.0 + aspect * aspect).sqrt()).atan();
        let (mut seen, mut instances, mut drawn) = (Vec::new(), Vec::new(), Drawn::default());
        for d in draws {
            let size = rings::chunk_size(d.ring) as f32;
            let corner = (d.chunk.as_dvec3() * size as f64 - view.eye).as_vec3();
            if !d.stands_in && rings::covered_by_finer(d.ring, corner, corner + size) {
                continue;
            }
            // (Round the chunk, a ball: out of view if all of it is further from the way the camera looks than the picture's corner.)
            let (centre, radius) = (corner + size * 0.5, size * 0.87);
            let far = centre.length();
            if far > radius && centre.angle_between(view.forward) > widest + (radius / far).asin() {
                continue;
            }
            instances.push(Instance { chunk: corner.extend(rings::cell(d.ring) as f32).to_array(), ring: [d.ring as f32, d.stands_in as u8 as f32, 0.0, 0.0] });
            seen.push(d.mesh);
            drawn.chunks += 1;
            drawn.triangles += d.mesh.indices as usize / 3;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if self.instances.size() < bytes.len() as u64 {
            self.instances = buffer(&self.device, "instances", bytes.len().next_power_of_two() as u64, wgpu::BufferUsages::VERTEX);
        }
        self.queue.write_buffer(&self.instances, 0, bytes);

        let frame = match &self.target {
            Target::Picture(_) => None,
            Target::Window { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Some(frame),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, config);
                    return drawn;
                }
                _ => return drawn,
            },
        };
        let colour = match (&self.target, &frame) {
            (Target::Picture(picture), _) => picture.create_view(&Default::default()),
            (_, Some(frame)) => frame.texture.create_view(&Default::default()),
            _ => unreachable!("a window's frame was taken above"),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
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
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for (i, mesh) in seen.iter().enumerate() {
                pass.set_vertex_buffer(0, mesh.buffer.slice(..mesh.vertex_bytes));
                pass.set_index_buffer(mesh.buffer.slice(mesh.vertex_bytes..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.indices, 0, i as u32..i as u32 + 1);
            }
        }
        self.queue.submit([encoder.finish()]);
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
