//! The water of torrents near the eye, that runs over the bed there really is: the square of cells it is kept in and
//! the passes that move it (torrent.wgsl), and the pictures of foam and strands it is drawn with (river_seen.wgsl).

use super::{at_once, buffer, texture};
use bytemuck::{Pod, Zeroable};
use glam::DVec3;

/// Cells each way of the square, and how wide one is (cm): as far as water has a shape (`UNEVEN` of water.rs), over the finest
/// cells a wave of half a metre needs.
pub const N: u32 = 512;
pub const CELL: f32 = 16.0;
/// How many rows the bed is looked for in each frame, of `N`.
const ROWS: u32 = 32;
/// The seconds of a step, and the most steps to a frame: what a slow frame lacks is left out.
const STEP: f64 = 1.0 / 120.0;
const STEPS: u32 = 4;
/// The pictures: texels each way, and how much their slopes are made larger to be kept in a byte (a texel).
pub const TILE: u32 = 512;
const LEVELS: u32 = 10;
pub const SLOPES: f32 = 8.0;

const RUNS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const LOOKS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// `Torrent` in torrent.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Told {
    corner: [i32; 4],
    eye: [f32; 4],
    time: [f32; 4],
}

pub struct Torrent {
    told: wgpu::Buffer,
    laid: [wgpu::TextureView; 2],
    lay: wgpu::RenderPipeline,
    /// The passes, and what each reads and writes: the bed, how fast the water goes, how deep it is, what is shown.
    passes: [(wgpu::ComputePipeline, wgpu::BindGroup, wgpu::BindGroup); 4],
    /// What the rivers are drawn with.
    pub seen: wgpu::BindGroup,
    laying: wgpu::BindGroup,
    corner: Option<[i64; 2]>,
    seconds: f64,
    band: u32,
}

/// The layout of what the rivers are drawn with (group 1 of river_seen.wgsl).
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let picture = |binding, view_dimension| wgpu::BindGroupLayoutEntry { binding, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension, multisampled: false }, count: None };
    let sampler = wgpu::BindGroupLayoutEntry { binding: 3, visibility: both, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("rivers"), entries: &[uniform(both), picture(1, wgpu::TextureViewDimension::D2), picture(2, wgpu::TextureViewDimension::D2Array), sampler] })
}

fn uniform(visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding: 0, visibility, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

impl Torrent {
    /// `shared`: what comes before every shader that draws the world, `world`: the layout of what they are given. `corners`: that of the rivers' corners.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &str, world: &wgpu::BindGroupLayout, corners: &[wgpu::VertexAttribute]) -> Torrent {
        use wgpu::{BindingResource::TextureView as View, TextureUsages as T};
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("torrent"), source: wgpu::ShaderSource::Wgsl((shared.to_string() + include_str!("../shaders/flow_patterns.wgsl") + include_str!("../shaders/torrent.wgsl")).into()) });
        let told = buffer(device, "torrent", size_of::<Told>() as u64, wgpu::BufferUsages::UNIFORM);
        let made = |label, format, usage| texture(device, label, format, usage | T::TEXTURE_BINDING, N, N).create_view(&Default::default());
        let laid = [("torrent as laid", RUNS), ("torrent's looks", LOOKS)].map(|(label, format)| made(label, format, T::RENDER_ATTACHMENT));
        let bed = made("torrent's bed", wgpu::TextureFormat::R32Float, T::STORAGE_BINDING);
        let states = [0, 1].map(|_| made("torrent's water", wgpu::TextureFormat::Rgba32Float, T::STORAGE_BINDING));
        let shown = made("torrent shown", wgpu::TextureFormat::Rgba16Float, T::STORAGE_BINDING);

        let group = |label, entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
        let read = |binding| wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::COMPUTE, ..super::read_texture(binding) };
        let written = |binding, format| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format, view_dimension: wgpu::TextureViewDimension::D2 }, count: None };
        let given = |label, groups: &[Option<&wgpu::BindGroupLayout>]| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: groups, immediate_size: 0 });
        let bind = |layout: &wgpu::BindGroupLayout, entries: &[(u32, wgpu::BindingResource)]| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("torrent"), layout, entries: &entries.iter().map(|(binding, resource)| wgpu::BindGroupEntry { binding: *binding, resource: resource.clone() }).collect::<Vec<_>>() });

        // (Each pass is given only what it reads: one may not read what it writes. By its number: the state it reads and what it writes.)
        let passes = at_once([0usize, 1, 2, 3], |k| {
            let entry = ["look_down", "run", "fill", "show"][k];
            let state = [None, Some(0), Some(1), Some(0)][k];
            let (binding, format, to) = [(0, wgpu::TextureFormat::R32Float, &bed), (1, RUNS, &states[1]), (1, RUNS, &states[0]), (2, wgpu::TextureFormat::Rgba16Float, &shown)][k];
            let mut entries = vec![uniform(wgpu::ShaderStages::COMPUTE), read(1), read(2)];
            let mut given_to = vec![(0, told.as_entire_binding()), (1, View(&laid[0])), (2, View(&laid[1]))];
            if let Some(state) = state {
                entries.extend([read(3), read(4)]);
                given_to.extend([(3, View(&bed)), (4, View(&states[state]))]);
            }
            let (reads, writes) = (group("torrent reads", &entries), group("torrent writes", &[written(binding, format)]));
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&given(entry, &[Some(world), Some(&reads), Some(&writes)])), module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None });
            (pipeline, bind(&reads, &given_to), bind(&writes, &[(binding, View(to))]))
        });

        let lays = group("torrent laid", &[uniform(wgpu::ShaderStages::VERTEX)]);
        let lay = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("torrent laid"),
            layout: Some(&given("torrent laid", &[Some(world), Some(&lays)])),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_laid"), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<crate::world::rivers::Corner>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: corners })] },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_laid"), compilation_options: Default::default(), targets: &[Some(RUNS.into()), Some(LOOKS.into())] }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let foam = layered_with(device, "foam and strands", TILE, LEVELS, 3);
        for (z, layer) in at_once([heaps, ripples, strands], |make| make()).into_iter().enumerate() {
            for (level, texels) in coarser(layer).into_iter().enumerate() {
                let wide = TILE >> level;
                queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &foam, mip_level: level as u32, origin: wgpu::Origin3d { x: 0, y: 0, z: z as u32 }, aspect: wgpu::TextureAspect::All }, bytemuck::cast_slice(&texels), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * wide), rows_per_image: None }, wgpu::Extent3d { width: wide, height: wide, depth_or_array_layers: 1 });
            }
        }
        let foam = foam.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("rivers"), address_mode_u: wgpu::AddressMode::Repeat, address_mode_v: wgpu::AddressMode::Repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, anisotropy_clamp: 8, ..Default::default() });
        let seen = bind(&layout(device), &[(0, told.as_entire_binding()), (1, View(&shown)), (2, View(&foam)), (3, wgpu::BindingResource::Sampler(&sampler))]);
        let laying = bind(&lays, &[(0, told.as_entire_binding())]);
        Torrent { told, laid, lay, passes, seen, laying, corner: None, seconds: 0.0, band: 0 }
    }

    /// Lets the water run on to this frame. `near`: which of the rivers' `pieces` it is on (from one to another), none: there is no such water near.
    #[allow(clippy::too_many_arguments)]
    pub fn make(&mut self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, world: &wgpu::BindGroup, pieces: &wgpu::Buffer, indices: &wgpu::Buffer, near: &[[u32; 2]], eye: DVec3, (seconds, clock): (f64, f32), timer: Option<wgpu::RenderPassTimestampWrites>) {
        if near.is_empty() {
            self.corner = None;
            return;
        }
        let plane = [eye.x, eye.z];
        let corner = plane.map(|v| (v / CELL as f64).floor() as i64 - N as i64 / 2);
        let then = self.corner.replace(corner);
        let steps = if then.is_none() { 0 } else { ((seconds - self.seconds) / STEP).floor().clamp(0.0, STEPS as f64) as u32 };
        self.seconds = if then.is_none() || seconds - self.seconds > (STEPS + 1) as f64 * STEP { seconds } else { self.seconds + steps as f64 * STEP };
        // (Anew: once with nothing behind it, that lays the water as the river was. The bed must be known by then, all of it.)
        let begins = then.is_none();
        let from = then.unwrap_or(corner);
        self.band = if begins { 0 } else { (self.band + ROWS) % N };
        let wide = (N as f32 * CELL) as f64;
        let told = Told {
            corner: [corner[0] as i32, corner[1] as i32, from[0] as i32, from[1] as i32],
            eye: [(plane[0] - corner[0] as f64 * CELL as f64) as f32, (plane[1] - corner[1] as f64 * CELL as f64) as f32, plane[0].rem_euclid(wide) as f32, plane[1].rem_euclid(wide) as f32],
            time: [STEP as f32, clock, self.band as f32, begins as u32 as f32],
        };
        queue.write_buffer(&self.told, 0, bytemuck::bytes_of(&told));
        {
            let attachments = self.laid.each_ref().map(|view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("torrent laid"), color_attachments: &attachments, depth_stencil_attachment: None, timestamp_writes: timer, occlusion_query_set: None, multiview_mask: None });
            pass.set_pipeline(&self.lay);
            pass.set_bind_group(0, world, &[]);
            pass.set_bind_group(1, &self.laying, &[]);
            pass.set_vertex_buffer(0, pieces.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            for [start, end] in near {
                pass.draw_indexed(6 * start..6 * end, 0, 0..1);
            }
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("torrent"), timestamp_writes: None });
        let mut go = |k: usize, rows: u32| {
            let (pipeline, reads, writes) = &self.passes[k];
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, world, &[]);
            pass.set_bind_group(1, reads, &[]);
            pass.set_bind_group(2, writes, &[]);
            pass.dispatch_workgroups(N / 8, rows / 8, 1);
        };
        go(0, if begins { N } else { ROWS });
        // (What has come into the square is laid by the first step: there must be one when it moves.)
        for _ in 0..steps.max((begins || from != corner) as u32) {
            go(1, N);
            go(2, N);
        }
        go(3, N);
    }
}

fn layered_with(device: &wgpu::Device, label: &str, wide: u32, levels: u32, layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: wide, height: wide, depth_or_array_layers: layers },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

const SIDE: usize = TILE as usize;

fn lot(i: i32, j: i32, kind: u32) -> f32 {
    let mut w = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77) ^ kind.wrapping_mul(0xC2B2_AE3D);
    w = (w ^ (w >> 15)).wrapping_mul(0x2C1B_3C6D);
    w = (w ^ (w >> 12)).wrapping_mul(0x297A_2D39);
    ((w ^ (w >> 15)) >> 8) as f32 / 16_777_216.0
}

/// A smooth noise, 0 to 1, of so many lumps each way of the picture: it goes on from one side to the other.
fn smooth(x: usize, y: usize, [across, down]: [i32; 2], kind: u32) -> f32 {
    let [(i, f), (j, g)] = [(x, across), (y, down)].map(|(v, n)| {
        let v = (v as f32 + 0.5) / SIDE as f32 * n as f32;
        let f = v.fract();
        (v as i32, f * f * f * (f * (f * 6.0 - 15.0) + 10.0))
    });
    let at = |i: i32, j: i32| lot(i % across, j % down, kind);
    let row = |j: i32| at(i, j) + (at(i + 1, j) - at(i, j)) * f;
    row(j) + (row(j + 1) - row(j)) * g
}

/// Every value by how many are lower, 0 to 1: so as much of a picture is over a limit as the limit says.
fn even(values: Vec<f32>) -> Vec<f32> {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_unstable_by(|&a, &b| values[a as usize].total_cmp(&values[b as usize]));
    let mut out = values;
    let all = out.len() as f32;
    order.into_iter().enumerate().for_each(|(k, at)| out[at as usize] = k as f32 / all);
    out
}

fn drawn(of: impl Fn(usize, usize) -> f32) -> Vec<f32> {
    even((0..SIDE * SIDE).map(|k| of(k % SIDE, k / SIDE)).collect())
}

/// A picture's texels: a height, another number, and how the height changes to the next texel along x and y.
fn told_with(high: Vec<f32>, other: Vec<f32>) -> Vec<[f32; 4]> {
    let at = |x: usize, y: usize| high[(y % SIDE) * SIDE + x % SIDE];
    (0..SIDE * SIDE).map(|k| {
        let (x, y) = (k % SIDE, k / SIDE);
        let lean = [at(x + 1, y) - at(x + SIDE - 1, y), at(x, y + 1) - at(x, y + SIDE - 1)].map(|d| 0.5 + 0.5 * d * SLOPES);
        [high[k], other[k], lean[0], lean[1]]
    }).collect()
}

/// Foam as it lies on beaten water: round heaps with creases between them, and the lace of thin foam, whose holes are bubbles.
fn heaps() -> Vec<[f32; 4]> {
    let high = drawn(|x, y| (0..5).map(|k| (2.0 * smooth(x, y, [5 << k; 2], 10 + k) - 1.0).abs().powf(0.8) * 0.56f32.powi(k as i32)).sum());
    let lace = drawn(|x, y| {
        let net = |n: i32, kind: u32| {
            // (How much further the second nearest of the points is than the nearest: 0 on the walls between two bubbles.)
            let p = [x, y].map(|v| (v as f32 + 0.5) / SIDE as f32 * n as f32);
            let (mut first, mut second) = (9.0f32, 9.0f32);
            for q in 0..9 {
                let c = [p[0] as i32 + q % 3 - 1, p[1] as i32 + q / 3 - 1];
                let own = c.map(|v| v.rem_euclid(n));
                let off = [0, 1].map(|a| c[a] as f32 + lot(own[0], own[1], kind + a as u32) - p[a]);
                let far = off[0].hypot(off[1]);
                (first, second) = if far < first { (far, first) } else { (first, second.min(far)) };
            }
            1.0 - (second - first).min(1.0)
        };
        net(14, 31) + 0.6 * net(33, 33) + 0.8 * smooth(x, y, [9; 2], 35)
    });
    told_with(high, lace)
}

/// The small waves on water that runs.
fn ripples() -> Vec<[f32; 4]> {
    let high = drawn(|x, y| (0..5).map(|k| smooth(x, y, [6 << k; 2], 50 + k) * 0.5f32.powi(k as i32)).sum());
    told_with(high, vec![0.0; SIDE * SIDE])
}

/// Lumps of falling water, so many along and across the picture: a round head, and behind it a tail that widens and thins out. 0 (none) to 1.
fn plumes(x: f32, y: f32, [along, across]: [i32; 2], kind: u32) -> f32 {
    let (x, y) = (x * along as f32, y * across as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let mut most = 0.0f32;
    for q in 0..12 {
        // (A head may be up to two cells further down than its tail.)
        let (a, b) = (i + q / 3, j + q % 3 - 1);
        let own = |n: u32| lot(a.rem_euclid(along), b.rem_euclid(across), kind + n);
        let behind = a as f32 + own(0) - x;
        let long = 1.1 + 1.1 * own(2);
        if behind < 0.0 || behind > long {
            continue;
        }
        let down = behind / long;
        let half = (0.30 + 0.35 * own(3)) * (down * 9.0).min(1.0).sqrt() * (0.75 + 0.6 * down);
        let off = (b as f32 + own(1) - y) / half.max(1e-3);
        most = most.max((1.0 - off * off).max(0.0).sqrt() * (1.0 - down).powf(0.8) * (0.55 + 0.45 * own(4)));
    }
    most
}

/// Falling water: x is down with it, y across. Lumps of it that come down one after the other, threads between them, and all of it torn and rough.
fn strands() -> Vec<[f32; 4]> {
    let high = drawn(|x, y| {
        let bent = (y as f32 + SIDE as f32 * (1.0 + 0.035 * (smooth(x, y, [5, 7], 70) - 0.5))) as usize % SIDE;
        let torn = [0, 1].map(|a| smooth(x, y, [19, 15], 74 + a) + 0.5 * smooth(x, y, [43, 37], 79 + a) - 0.75);
        let at = [x as f32 / SIDE as f32 + 0.030 * torn[0], bent as f32 / SIDE as f32 + 0.045 * torn[1]];
        let lumps = 0.95 * plumes(at[0], at[1], [4, 6], 90) + 0.60 * plumes(at[0], at[1], [8, 14], 100) + 0.30 * plumes(at[0], at[1], [17, 31], 110);
        let rough = (0..3).map(|k| (2.0 * smooth(x, y, [12 << k, 14 << k], 120 + k) - 1.0).abs() * 0.5f32.powi(k as i32)).sum::<f32>();
        lumps + 0.35 * smooth(x, bent, [3, 14], 71) + 0.30 * smooth(x, bent, [6, 37], 72) + 0.20 * smooth(x, bent, [11, 83], 73) + 0.22 * rough
    });
    let fine = drawn(|x, y| smooth(x, y, [14, 60], 76) + 0.7 * smooth(x, y, [30, 130], 77) + 0.4 * smooth(x, y, [90, 130], 78));
    told_with(high, fine)
}

/// A picture and its coarser versions, down to one texel.
fn coarser(mut layer: Vec<[f32; 4]>) -> Vec<Vec<[u8; 4]>> {
    (0..LEVELS).map(|level| {
        let wide = SIDE >> level;
        let out = layer.iter().map(|t| t.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        if wide > 1 {
            layer = (0..wide * wide / 4).map(|k| {
                let (x, y) = (2 * (k % (wide / 2)), 2 * (k / (wide / 2)));
                std::array::from_fn(|c| 0.25 * [0, 1].iter().flat_map(|j| [0, 1].map(|i| layer[(y + j) * wide + x + i][c])).sum::<f32>())
            }).collect();
        }
        out
    }).collect()
}
