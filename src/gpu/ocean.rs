//! The waves on the graphics card: what the shaders are told of the sea
//! (`SeaTold`), the pictures its waves and its foam are kept in, the
//! passes that make them each frame (ocean.wgsl), and the net of squares they
//! move (`tiles`, drawn by sea_seen.wgsl).

use crate::sky::sea::{self, SQUARES, Sea};
use crate::world::shore;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Places each way of a square of waves, and how many coarser versions of it there are with it.
const N: u32 = 256;
const LEVELS: u32 = 7;
/// Texels each way of the two maps of the foam, and how wide they are (cm).
const FOAM_N: i64 = 512;
const FOAM_CELLS: [i64; 2] = [40, 320];
/// How far waves have a shape (cm).
pub const FAR: f32 = 1.0e6;
/// Squares each way of a tile of the net, how wide the smallest tile is (cm), how many times wider the widest, and up to how many times its width each is used.
pub const NET: u32 = 32;
const TILE: f64 = 800.0;
const WIDTHS: i32 = 10;
const USED_TO: f32 = 3.0;

/// `Sea` in sea.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SeaTold {
    squares: [[f32; 4]; 3],
    lengths: [[f32; 4]; 3],
    spectrum: [f32; 4],
    wind: [f32; 4],
    swell: [f32; 4],
    surf: [f32; 4],
    state: [f32; 4],
    shore: [[f32; 4]; 2],
    foam: [[i32; 4]; 2],
    foam_eye: [[f32; 4]; 2],
    eye: [i32; 4],
    eye_rest: [f32; 4],
    clock: [f32; 4],
}

type Layers = [wgpu::Texture; 3];

pub struct Ocean {
    told: wgpu::Buffer,
    #[cfg(test)]
    moves: wgpu::Texture,
    /// `shore::Map`s: levels, what is told, covers; and which they are of.
    shores: Layers,
    shores_of: Option<Arc<Vec<shore::Map>>>,
    corners: [[i64; 2]; 2],
    /// How high the water nearest to their middle stands over the sea (cm).
    level: f32,
    /// The passes: rows and columns, the coarser versions, the foam, the eye. And what each is given; the last two by which foam map was last made.
    transform: [(wgpu::ComputePipeline, (Option<wgpu::BindGroup>, wgpu::BindGroup)); 2],
    halve: wgpu::ComputePipeline,
    halves: Vec<wgpu::BindGroup>,
    whiten: wgpu::ComputePipeline,
    feel: wgpu::ComputePipeline,
    whitens: [[wgpu::BindGroup; 2]; 2],
    feels: [[wgpu::BindGroup; 2]; 2],
    /// What the pass that draws the surface is given, by which foam map was last made.
    seen: [wgpu::BindGroup; 2],
    foam: usize,
    foam_corners: Option<[[i64; 2]; 2]>,
    seconds: Option<f64>,
    /// The net's triangles, and its tiles this frame.
    pub net: wgpu::Buffer,
    pub tiles: wgpu::Buffer,
    pub count: u32,
    felt: wgpu::Buffer,
    read: wgpu::Buffer,
    state: Arc<AtomicU8>,
    /// How high the waves lifted the surface at the eye, and when, the last two times that was heard of.
    heard: [Option<(f32, f32)>; 2],
}

/// The layout of what the surface is drawn with (group 1 of sea_seen.wgsl).
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let layers = |binding, filterable| wgpu::BindGroupLayoutEntry { binding, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None };
    let sampler = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: both, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
    let told = wgpu::BindGroupLayoutEntry { binding: 0, visibility: both, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("sea"), entries: &[told, layers(1, true), layers(2, true), sampler(3), layers(4, false), layers(5, true), layers(6, true), sampler(7), layers(8, true)] })
}

impl Ocean {
    /// `shared`: what comes before every shader (`Pipelines::new`).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, told_first: &str) -> Ocean {
        use wgpu::{BindingResource, BufferUsages as B, TextureFormat as F, TextureUsages as T};
        let source = told_first.to_string() + concat!(include_str!("../shaders/globals.wgsl"), include_str!("../shaders/sea.wgsl"), include_str!("../shaders/ocean.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ocean"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let pipeline = |entry| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: None, module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None });
        let [rows, columns, halve, whiten, feel] = super::at_once(["rows", "columns", "halve", "whiten", "feel"], pipeline);
        let buffer = |label, size, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
        let texture = |label, format, wide: u32, layers, levels, usage| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: wide, height: wide, depth_or_array_layers: layers }, mip_level_count: levels, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[], texture_binding_view_dimension: None });
        let told = buffer("sea", size_of::<SeaTold>() as u64, B::UNIFORM | B::COPY_DST);
        let waves = buffer("waves", (3 * N * N) as u64 * 32, B::STORAGE);
        let [moves, leans] = ["waves: moves", "waves: leans"].map(|label| texture(label, F::Rgba16Float, N, 3, LEVELS, T::STORAGE_BINDING | T::TEXTURE_BINDING | T::COPY_SRC));
        let foams = [0, 1].map(|_| texture("foam", F::Rgba16Float, FOAM_N as u32, 2, 1, T::STORAGE_BINDING | T::TEXTURE_BINDING));
        let shores = [("shore levels", F::R32Float), ("shores", F::Rgba16Float), ("shore covers", F::R8Unorm)].map(|(label, format)| texture(label, format, shore::SIDE as u32, 2, 1, T::TEXTURE_BINDING | T::COPY_DST));
        let whole = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let level = |t: &wgpu::Texture, level| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), base_mip_level: level, mip_level_count: Some(1), ..Default::default() });
        let sampler = |mode, anisotropy_clamp| device.create_sampler(&wgpu::SamplerDescriptor { label: Some("sea"), address_mode_u: mode, address_mode_v: mode, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, anisotropy_clamp, ..Default::default() });
        let (round, smooth) = (sampler(wgpu::AddressMode::Repeat, 8), sampler(wgpu::AddressMode::ClampToEdge, 1));
        let felt = buffer("the eye on the waves", 16, B::STORAGE | B::COPY_SRC);
        let read = buffer("the eye on the waves, read", 16, B::MAP_READ | B::COPY_DST);
        fn bind_to(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, entries: &[(u32, wgpu::BindingResource)]) -> wgpu::BindGroup {
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("ocean"), layout, entries: &entries.iter().map(|(binding, resource)| wgpu::BindGroupEntry { binding: *binding, resource: resource.clone() }).collect::<Vec<_>>() })
        }
        fn view(v: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
            wgpu::BindingResource::TextureView(v)
        }
        let (rows_given, columns_given) = (
            (Some(bind_to(device, &rows.get_bind_group_layout(1), &[(0, told.as_entire_binding())])), bind_to(device, &rows.get_bind_group_layout(2), &[(0, waves.as_entire_binding())])),
            (None, bind_to(device, &columns.get_bind_group_layout(2), &[(0, waves.as_entire_binding()), (1, view(&level(&moves, 0))), (2, view(&level(&leans, 0)))])),
        );
        let transform = [(rows, rows_given), (columns, columns_given)];
        let halves = [&moves, &leans].into_iter().flat_map(|t| (1..LEVELS).map(move |l| (t, l))).map(|(t, l)| bind_to(device, &halve.get_bind_group_layout(2), &[(3, view(&level(t, l - 1))), (4, view(&level(t, l)))])).collect();
        let given = |layout: &wgpu::BindGroupLayout, foam: usize, only: &[u32]| {
            let views = [whole(&moves), whole(&leans), whole(&shores[0]), whole(&shores[1]), whole(&shores[2]), whole(&foams[foam])];
            let all = [(0, told.as_entire_binding()), (1, view(&views[0])), (2, view(&views[1])), (3, BindingResource::Sampler(&round)), (4, view(&views[2])), (5, view(&views[3])), (6, view(&views[4])), (7, BindingResource::Sampler(&smooth)), (8, view(&views[5]))];
            bind_to(device, layout, &all.into_iter().filter(|(k, _)| only.contains(k)).collect::<Vec<_>>())
        };
        let whitens = [0, 1].map(|had| [given(&whiten.get_bind_group_layout(1), had, &[0, 2, 3, 5, 6, 7, 8]), bind_to(device, &whiten.get_bind_group_layout(2), &[(5, view(&whole(&foams[1 - had])))])]);
        let feels = [0, 1].map(|had| [given(&feel.get_bind_group_layout(1), had, &[0, 1, 3, 5, 6, 7]), bind_to(device, &feel.get_bind_group_layout(2), &[(6, felt.as_entire_binding())])]);
        let layout = layout(device);
        let seen = [0, 1].map(|foam| given(&layout, foam, &[0, 1, 2, 3, 4, 5, 6, 7, 8]));
        let across = NET + 1;
        let triangles: Vec<u16> = (0..NET * NET).flat_map(|k| [0, 1, across, across, 1, across + 1].map(|c| (k / NET * across + k % NET + c) as u16)).collect();
        let net = buffer("sea net", triangles.len() as u64 * 2, B::INDEX | B::COPY_DST);
        queue.write_buffer(&net, 0, bytemuck::cast_slice(&triangles));
        Ocean { told, #[cfg(test)] moves, shores, shores_of: None, corners: [[0; 2]; 2], level: 0.0, transform, halve, halves, whiten, feel, whitens, feels, seen, foam: 0, foam_corners: None, seconds: None, net, tiles: buffer("sea tiles", 16 * 1024, B::VERTEX | B::COPY_DST), count: 0, felt, read, state: Default::default(), heard: [None; 2] }
    }

    /// Whether there have been waves at all: water further off than they are drawn still has their mean.
    pub fn made(&self) -> bool {
        self.seconds.is_some()
    }

    /// What the pass that draws the surface is given this frame.
    pub fn given(&self) -> &wgpu::BindGroup {
        &self.seen[self.foam]
    }

    /// How high the waves lift the surface at the eye now (cm), as far as is known: what was heard is some frames old, and goes on as it went.
    pub fn over(&self, clock: f32) -> f32 {
        match self.heard {
            [Some((high, then)), Some((before, first))] if then - first > 1e-3 && (0.0..0.4).contains(&(clock - then)) => high + ((high - before) / (then - first)).clamp(-600.0, 600.0) * (clock - then).min(0.12),
            [Some((high, _)), _] => high,
            _ => 0.0,
        }
    }

    fn send_shores(&mut self, queue: &wgpu::Queue, maps: &Arc<Vec<shore::Map>>) {
        if self.shores_of.as_ref().is_some_and(|of| Arc::ptr_eq(of, maps)) {
            return;
        }
        for (z, map) in maps.iter().enumerate() {
            self.corners[z] = map.corner;
            let told: Vec<u16> = map.told.iter().flatten().map(|v| halved(*v)).collect();
            let covers: Vec<u8> = map.covers.iter().map(|v| (v * 255.0) as u8).collect();
            for (texture, bytes, each) in [(&self.shores[0], bytemuck::cast_slice::<f32, u8>(&map.levels), 4), (&self.shores[1], bytemuck::cast_slice(&told), 8), (&self.shores[2], &covers[..], 1)] {
                queue.write_texture(wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: z as u32 }, aspect: wgpu::TextureAspect::All }, bytes, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(shore::SIDE as u32 * each), rows_per_image: None }, wgpu::Extent3d { width: shore::SIDE as u32, height: shore::SIDE as u32, depth_or_array_layers: 1 });
            }
        }
        if let Some(map) = maps.first() {
            let off = |k: usize| [k % shore::SIDE, k / shore::SIDE].map(|v| (v as i64 - shore::SIDE as i64 / 2).pow(2)).iter().sum::<i64>();
            self.level = (0..map.levels.len()).filter(|&k| map.levels[k] != shore::NONE).min_by_key(|&k| off(k)).map_or(0.0, |k| map.levels[k]);
        }
        self.shores_of = Some(maps.clone());
    }

    /// Makes this frame's waves and foam. `seconds`: since the start, `clock`: as the shaders are told it, `above`: how high the eye is over the sea (cm).
    #[allow(clippy::too_many_arguments)]
    pub fn make(&mut self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, sea: &Sea, maps: &Arc<Vec<shore::Map>>, eye: DVec3, above: f32, (forward, right, up): (Vec3, Vec3, Vec3), (seconds, clock): (f64, f32), timer: Option<wgpu::ComputePassTimestampWrites>) {
        self.send_shores(queue, maps);
        self.hear();
        let dt = self.seconds.map_or(0.0, |then| (seconds - then).clamp(0.0, 0.1)) as f32;
        self.seconds = Some(seconds);
        let plane = [eye.x, eye.z];
        let foam_now = FOAM_CELLS.map(|cell| plane.map(|v| (v / cell as f64).floor() as i64 - FOAM_N / 2));
        let foam_then = self.foam_corners.replace(foam_now);
        let energies = sea.energies();
        let heights = energies.map(|e| 4.0 * (e[0] + e[1]).sqrt());
        let tau = std::f32::consts::TAU;
        // (Of the waves that the map of the foam is fine enough for.)
        let bent = (energies[0][2] + energies[1][2]).sqrt();
        let alpha = sea::alpha(sea.wind, sea::FETCH);
        let told = SeaTold {
            squares: std::array::from_fn(|k| {
                let wide = SQUARES[k][0] as f64 * 100.0;
                [plane[0].rem_euclid(wide) as f32, plane[1].rem_euclid(wide) as f32, wide as f32, heights[k]]
            }),
            lengths: SQUARES.map(|[wide, longest, shortest]| [wide, tau / longest, tau / shortest, 0.0]),
            spectrum: [alpha * 9.81 * 9.81, sea::peak(sea.wind, sea::FETCH), sea.swell_alpha(), tau / sea.swell[1]],
            wind: [sea::WIND[0], sea::WIND[1], sea.wind, sea::grown(sea.wind, sea::FETCH)],
            swell: [sea::SWELL[0], sea::SWELL[1], energies[0][1] / (energies[0][0] + energies[0][1]).max(1e-9), alpha],
            surf: [(sea.broken.floor() % 1024.0) as f32, sea.broken.fract() as f32, sea.surf_period(), heights[0].min(5.0)],
            // (It breaks where the slopes press it together as they rarely do: as rarely as the sea is white in such a wind, and white stays for some time.)
            state: [dt, 1.0 - sea::rarely(0.45 * sea::white(sea.wind) + 0.002 * (sea.wind / 9.0).min(1.0).powi(3)) * bent, sea::white(sea.wind), FAR],
            shore: std::array::from_fn(|k| [(plane[0] - self.corners[k][0] as f64) as f32, (plane[1] - self.corners[k][1] as f64) as f32, shore::CELLS[k] as f32, 0.0]),
            foam: std::array::from_fn(|k| [foam_now[k][0] as i32, foam_now[k][1] as i32, foam_then.map_or(0, |f| f[k][0] as i32), foam_then.map_or(0, |f| f[k][1] as i32)]),
            foam_eye: std::array::from_fn(|k| {
                let from = |a: usize| (plane[a] - (foam_now[k][a] * FOAM_CELLS[k]) as f64) as f32;
                [from(0), from(1), FOAM_CELLS[k] as f32, 0.0]
            }),
            eye: [eye.x.floor() as i32, eye.y.floor() as i32, eye.z.floor() as i32, foam_then.is_none() as i32],
            eye_rest: [eye.x.rem_euclid(1.0) as f32, above - self.level, eye.z.rem_euclid(1.0) as f32, above],
            clock: [clock, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.told, 0, bytemuck::bytes_of(&told));
        let tiles = tiles(eye, above - self.level, forward, right, up);
        self.count = tiles.len() as u32;
        queue.write_buffer(&self.tiles, 0, bytemuck::cast_slice(&tiles));

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("waves"), timestamp_writes: timer });
        for (pipeline, (told, own)) in &self.transform {
            pass.set_pipeline(pipeline);
            if let Some(told) = told {
                pass.set_bind_group(1, told, &[]);
            }
            pass.set_bind_group(2, own, &[]);
            pass.dispatch_workgroups(N, 3, 1);
        }
        pass.set_pipeline(&self.halve);
        for (k, given) in self.halves.iter().enumerate() {
            let wide = N >> (k as u32 % (LEVELS - 1) + 1);
            pass.set_bind_group(2, given, &[]);
            pass.dispatch_workgroups(wide.div_ceil(8), wide.div_ceil(8), 1);
        }
        for (pipeline, given, wide) in [(&self.whiten, &self.whitens[self.foam], FOAM_N as u32 / 8), (&self.feel, &self.feels[self.foam], 1)] {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &given[0], &[]);
            pass.set_bind_group(2, &given[1], &[]);
            pass.dispatch_workgroups(wide, wide, 1);
        }
        drop(pass);
        self.foam = 1 - self.foam;
        if self.state.load(Ordering::Acquire) == 0 {
            encoder.copy_buffer_to_buffer(&self.felt, 0, &self.read, 0, 16);
            self.state.store(1, Ordering::Release);
        }
    }

    /// The frame has been sent: asks for what the eye felt.
    pub fn submitted(&self) {
        if self.state.load(Ordering::Acquire) == 1 {
            self.state.store(2, Ordering::Release);
            let state = self.state.clone();
            self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 3 } else { 0 }, Ordering::Release));
        }
    }

    fn hear(&mut self) {
        if self.state.load(Ordering::Acquire) != 3 {
            return;
        }
        if let Ok(data) = self.read.slice(..).get_mapped_range() {
            let said: [f32; 4] = *bytemuck::from_bytes(&data[..16]);
            self.heard = [Some((said[0], said[1])), self.heard[0]];
        }
        self.read.unmap();
        self.state.store(0, Ordering::Release);
    }
}

/// A number on 16 bits, as the pictures have them. (None here is so small or so large that it would not fit.)
fn halved(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    match (bits >> 23 & 255) as i32 - 112 {
        power if power <= 0 => sign,
        power if power >= 31 => sign | 0x7bff,
        power => sign | (power as u16) << 10 | (bits >> 13 & 1023) as u16,
    }
}

/// The net's tiles in the view: each its corner from the eye (cm), its width, and how far that width is used. They lie at places of the world, so
/// their corners do not swim under a camera that moves; each is half as wide as those that begin where its width ends. `above`: how high the eye is over
/// the water nearest to it: over that of others the net is a little finer or wider than it would be, and as whole.
fn tiles(eye: DVec3, above: f32, forward: Vec3, right: Vec3, up: Vec3) -> Vec<[f32; 4]> {
    // (The four sides of the view, each as the way at right angles to it, inward. And of a tile the ball round it: the waves move it up to 20 m.)
    let sides = [right, -right, up, -up].map(|half| (forward * half.length() - half.normalize()).normalize());
    let mut out = Vec::new();
    let widest = TILE * (1 << (WIDTHS - 1)) as f64;
    let reach = (FAR as f64 / widest).ceil() as i64;
    let first = [eye.x, eye.z].map(|v| (v / widest).floor() as i64);
    let mut open: Vec<(i32, [i64; 2])> = (-reach..=reach).flat_map(|z| (-reach..=reach).map(move |x| (WIDTHS - 1, [first[0] + x, first[1] + z]))).collect();
    while let Some((width, at)) = open.pop() {
        let wide = TILE * (1 << width) as f64;
        let corner = [at[0] as f64 * wide - eye.x, at[1] as f64 * wide - eye.z];
        let middle = Vec3::new((corner[0] + 0.5 * wide) as f32, -above, (corner[1] + 0.5 * wide) as f32);
        let ball = 0.71 * wide as f32 + 2500.0;
        let away = [0, 1].map(|a| corner[a].max(-corner[a] - wide).max(0.0));
        // (`far` in `vs_net`.)
        let flat = away[0].hypot(away[1]) as f32;
        let off = flat.hypot(above);
        // (Left out by how far they lie on the map, as `shore_at` has it: by how far they are from an eye high up, neither this net nor the flat
        // water drew what lay between the two, and a lake had a piece missing.)
        if flat > FAR || sides.iter().any(|side| side.dot(middle) < -ball) {
            continue;
        }
        if width > 0 && off < USED_TO * 0.5 * wide as f32 {
            open.extend((0..4).map(|n| (width - 1, [2 * at[0] + n % 2, 2 * at[1] + n / 2])));
        } else {
            out.push([corner[0] as f32, corner[1] as f32, wide as f32, USED_TO * wide as f32]);
        }
    }
    out.truncate(1024);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From any height the net goes as far over the map as the flat water leaves to it.
    #[test]
    fn the_net_leaves_no_gap_seen_from_high_up() {
        let eye = DVec3::new(1.234e7, 0.0, -5.678e6);
        for above in [200.0f32, 5.0e5, 9.0e5, 2.0e6] {
            let all = tiles(eye, above, -Vec3::Y, Vec3::X * 30.0, Vec3::Z * 30.0);
            for k in 0..360 {
                let (sin, cos) = (k as f32).to_radians().sin_cos();
                for far in [0.1f32, 0.5, 0.9, 0.999] {
                    let p = [cos * far * FAR, sin * far * FAR];
                    assert!(all.iter().any(|t| (0..2).all(|a| p[a] >= t[a] - 1.0 && p[a] <= t[a] + t[2] + 1.0)), "{above} {k} {far}");
                }
            }
        }
    }

    /// The waves made on the graphics card are as high as the spectrum says, in each square, and move the surface aside as much as up.
    #[test]
    fn the_waves_are_as_high_as_their_spectrum() {
        let (crate::gpu::target::Card { device, queue, .. }, _) = crate::gpu::target::open(&wgpu::Instance::default(), None, (1, 1), wgpu::Features::empty());
        let mut ocean = Ocean::new(&device, &queue, &crate::gpu::pipelines::numbers(wgpu::Features::empty()));
        for weather in [0.2, 1.0] {
            let mut sea = Sea::default();
            sea.update(0.0, weather, 0.0, 3.3);
            let mut sums = [[0.0f64; 3]; 3];
            for time in [0.0f32, 100.0, 200.0, 300.0] {
                let mut encoder = device.create_command_encoder(&Default::default());
                ocean.make(&queue, &mut encoder, &sea, &Default::default(), DVec3::ZERO, 200.0, (Vec3::Z, -Vec3::X, Vec3::Y), (time as f64, time), None);
                let bytes = (N * N * 3 * 8) as u64;
                let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                encoder.copy_texture_to_buffer(ocean.moves.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(N * 8), rows_per_image: Some(N) } }, wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 3 });
                queue.submit([encoder.finish()]);
                ocean.submitted();
                read.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
                device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
                let all: Vec<u16> = bytemuck::pod_collect_to_vec(&read.slice(..).get_mapped_range().expect("mapped"));
                let whole = |v: u16| (if v >> 15 == 1 { -1.0 } else { 1.0 }) * match v >> 10 & 31 { 0 => (v & 1023) as f64 / 16_777_216.0, power => (1.0 + (v & 1023) as f64 / 1024.0) * 2f64.powi(power as i32 - 15) };
                for (k, square) in all.chunks_exact((N * N * 4) as usize).enumerate() {
                    for place in square.chunks_exact(4) {
                        for a in 0..3 {
                            sums[k][a] += whole(place[a]).powi(2) / (4 * N * N) as f64;
                        }
                    }
                }
            }
            for (k, (sum, told)) in sums.iter().zip(sea.energies()).enumerate() {
                let told = (told[0] + told[1]) as f64;
                println!("weather {weather}, square {k}: {:.4} m high, {:.4} by the spectrum; aside {:.4}", 4.0 * sum[1].sqrt(), 4.0 * told.sqrt(), 4.0 * (sum[0] + sum[2]).sqrt());
                // (A few long waves hold most of the first one: chance has more to say there.)
                let within = [1.6, 1.25, 1.25][k];
                assert!(sum[1] < told * within && sum[1] * within > told, "square {k} at weather {weather}: {} for {told}", sum[1]);
                assert!(((sum[0] + sum[2]) / sum[1] - 1.0).abs() < 0.05);
            }
        }
    }

    /// The tiles before the eye leave no hole and lie nowhere twice.
    #[test]
    fn the_net_covers_each_place_once() {
        let eye = DVec3::new(123_456.7, 5800.0, -98_765.4);
        let (forward, right, up) = (Vec3::Z, Vec3::X, Vec3::Y * 0.56);
        let all = tiles(eye, 200.0, forward, -right, up);
        assert!(all.len() < 500, "{} tiles", all.len());
        for (x, z) in [(0.0f32, 300.0f32), (100.0, 900.0), (-4000.0, 9000.0), (20_000.0, 90_000.0), (-300_000.0, 700_000.0)] {
            let over = all.iter().filter(|t| (t[0]..t[0] + t[2]).contains(&x) && (t[1]..t[1] + t[2]).contains(&z)).count();
            assert_eq!(over, 1, "at {x}, {z}");
        }
    }
}
