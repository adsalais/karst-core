//! The pictures the passes draw into and read, made for the window's size,
//! and the maps and small textures that are not.

use super::*;
use pipelines::Pipelines;

/// The pictures the passes read that are of no window's size: what they hold is the world's, and outlasts `Targets`.
pub(super) struct Maps {
    /// Where the broadleaf crowns stand, and the foliage over the ground for the sky's light (crowns.wgsl).
    pub(super) crowns: wgpu::TextureView,
    pub(super) sky: wgpu::TextureView,
    /// What is overhead, two maps in one picture (cover.wgsl).
    pub(super) cover: wgpu::TextureView,
    /// The exposure, the frame before's and this one's (`metered`). Not of the `Targets`: made again with those, it began anew, and
    /// the picture was at an exposure of 1 for a frame each time the window changed size or the shadows' slider was moved.
    pub(super) exposure: [wgpu::TextureView; 2],
    /// How level the land is round the camera, written by the program (ground.rs): a map to a layer.
    pub(super) ground: wgpu::Texture,
    /// A generated world's biomes (`Atlas::biomes`): one texel, for any other.
    pub(super) biomes: wgpu::Texture,
    pub(super) detail: Detail,
}

/// What a frame's passes draw into, and their bindings to one another's results.
pub(super) struct Targets {
    pub(super) place: wgpu::TextureView,
    pub(super) facing: wgpu::TextureView,
    pub(super) depth: wgpu::TextureView,
    pub(super) scene: wgpu::TextureView,
    /// How far the water's surface is, and the scene without it with the bindings of the pass that draws it over that (water.wgsl).
    pub(super) water: wgpu::TextureView,
    pub(super) flow: wgpu::TextureView,
    pub(super) behind: wgpu::TextureView,
    pub(super) water_bind: Option<wgpu::BindGroup>,
    /// The first rays', by `Renderer.rays_layer`: to what the mesh pass drew, and the light and where it is that they write; and how many they are across and down.
    pub(super) first_binds: [wgpu::BindGroup; 2],
    pub(super) first_size: [u32; 2],
    /// The exposure, in two pictures of one pixel: each frame reads one and writes the other.
    /// light_bind[k] and meter_bind[k] read exposure[k].
    pub(super) meter_bind: [wgpu::BindGroup; 2],
    /// The light pass's, to what the mesh pass drew and the first rays found.
    pub(super) light_bind: [wgpu::BindGroup; 2],
    /// The two pictures the frames are blended in, each read while the
    /// other is written, and the blend's bindings: [k] reads kept[k].
    pub(super) kept: [wgpu::TextureView; 2],
    pub(super) taa_bind: [wgpu::BindGroup; 2],
    /// The display pass's, to the finished picture: the frame as it was
    /// drawn, or either of the kept pictures.
    pub(super) blit_bind: [wgpu::BindGroup; 4],
    /// The finished picture with the rain or the snow falling in it, and
    /// the bindings of the pass that draws it (fall.wgsl): [k] reads the
    /// picture blit_bind[k] shows.
    pub(super) wet: wgpu::TextureView,
    pub(super) fall_bind: [wgpu::BindGroup; 3],
}

impl Targets {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(device: &wgpu::Device, pipelines: &Pipelines, maps: &Maps, hud: &wgpu::Buffer, taa_told: &wgpu::Buffer, width: u32, height: u32, rays_apart: [u32; 2]) -> Targets {
        let detail = &maps.detail;
        let drawn_and_read = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let target = |label, format, usage| texture(device, label, format, usage, width, height).create_view(&Default::default());
        let (place, facing, scene) = (target("place", PLACE, drawn_and_read), target("facing", FACING, drawn_and_read), target("scene", SCENE, drawn_and_read | wgpu::TextureUsages::COPY_SRC));
        // (Only a generated world has any water.)
        let (across, down) = if pipelines.water.is_some() { (width, height) } else { (1, 1) };
        let water = texture(device, "water", WATER, drawn_and_read, across, down).create_view(&Default::default());
        let flow = texture(device, "flow", FLOW, drawn_and_read, across, down).create_view(&Default::default());
        let behind = texture(device, "behind the water", SCENE, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, across, down).create_view(&Default::default());
        let water_bind = pipelines.water.as_ref().map(|(_, over, ..)| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("water"), layout: &over.get_bind_group_layout(2), entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&behind) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&flow) }] }));
        // (As many times less wide and high as its rays are pixels apart, rounded up; with a ray for every pixel it is not used.)
        let (wide, high) = if rays_apart == [1, 1] { (1, 1) } else { (width.div_ceil(rays_apart[0]), height.div_ceil(rays_apart[1])) };
        let [(first_read, first), (first_at_read, first_at)] = [("first", FIRST), ("first at", FIRST_AT)].map(|(label, format)| {
            let both = layered(device, label, format, wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING, wide, high, 2);
            let layer = |k| both.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: k, array_layer_count: Some(1), ..Default::default() });
            (both.create_view(&Default::default()), [layer(0), layer(1)])
        });
        let first_binds = [0, 1].map(|k| {
            let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("first"), layout: &pipelines.first_rays.get_bind_group_layout(1), entries: &[view(0, &place), view(1, &facing), view(2, &first[k]), view(3, &first_at[k])] })
        });
        let meter_bind = [0, 1].map(|k| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meter"),
            layout: &pipelines.meter.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&scene) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&maps.exposure[k]) }],
        }));
        let light_bind = [0, 1].map(|k| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light"),
            layout: &pipelines.light.get_bind_group_layout(1),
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
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&maps.sky) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&maps.exposure[k]) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&maps.crowns) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&maps.cover) },
                wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&layers(&maps.ground)) },
                wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::TextureView(&layers(&maps.biomes)) },
                wgpu::BindGroupEntry { binding: 15, resource: wgpu::BindingResource::TextureView(&water) },
                wgpu::BindGroupEntry { binding: 16, resource: wgpu::BindingResource::TextureView(&flow) },
            ],
        }));
        let kept = [target("kept", KEPT, drawn_and_read), target("kept", KEPT, drawn_and_read)];
        let taa_bind = [0, 1].map(|k: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("taa"),
                layout: &pipelines.taa.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: taa_told.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&scene) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&place) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&kept[k]) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&facing) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&water) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&flow) },
                ],
            })
        });
        let wet = target("wet", KEPT, drawn_and_read);
        let fall_bind = [&scene, &kept[0], &kept[1]].map(|picture| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fall"),
                layout: &pipelines.fall.get_bind_group_layout(1),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&maps.cover) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&place) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(picture) },
                ],
            })
        });
        let blit_bind = [&scene, &kept[0], &kept[1], &wet].map(|shown| pipelines::blit_given(device, &pipelines.blit, hud, shown));
        Targets { place, facing, depth: target("depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT), scene, water, flow, behind, water_bind, first_binds, first_size: [wide, high], meter_bind, light_bind, kept, taa_bind, blit_bind, wet, fall_bind }
    }
}

/// The fine-detail textures on the graphics card, with all their coarser versions, and how they are read: repeating, and smoothly.
pub(super) struct Detail {
    rock: wgpu::TextureView,
    grain: wgpu::TextureView,
    fibre: wgpu::TextureView,
    /// The noise of cloud_noise.rs, read the same way.
    clouds: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

impl Detail {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Detail {
        let detail = crate::gpu::detail_textures::SIZE as u32;
        let made: [(&str, u32, fn() -> Vec<Vec<u8>>); 4] = [("rock detail", detail, crate::gpu::detail_textures::rock), ("grain detail", detail, crate::gpu::detail_textures::grain), ("fibre detail", detail, crate::gpu::detail_textures::fibre), ("cloud noise", crate::gpu::cloud_noise::SIZE as u32, crate::gpu::cloud_noise::levels)];
        let [rock, grain, fibre, clouds] = pipelines::at_once(made, |(label, n, levels)| {
            let levels = levels();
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

    /// What of it the ground's look reads, for a pass that has nothing else (a test).
    #[cfg(test)]
    pub(super) fn given(&self) -> [wgpu::BindGroupEntry<'_>; 4] {
        let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        [view(2, &self.rock), view(3, &self.grain), wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler) }, view(7, &self.fibre)]
    }
}
