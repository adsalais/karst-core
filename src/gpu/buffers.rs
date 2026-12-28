//! Making the graphics card's buffers and textures, and saying what a pass
//! is given of them.

use crate::world::rings::{self, RINGS};
use crate::world::stream;

/// The maps of the ground (ground.rs) as the light pass reads them: layers, were there only one.
pub(super) fn layers(ground: &wgpu::Texture) -> wgpu::TextureView {
    ground.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

/// A list of numbers the fragment shader reads.
pub(super) fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

pub(super) fn buffer(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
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

pub(super) fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, width: u32, height: u32) -> wgpu::Texture {
    layered(device, label, format, usage, width, height, 1)
}

/// The same, of so many layers.
pub(super) fn layered(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages, width: u32, height: u32, depth_or_array_layers: u32) -> wgpu::Texture {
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
pub(super) fn holds(device: &wgpu::Device) -> bool {
    stream::nodes() * 4 <= device.limits().max_storage_buffer_binding_size
}

/// Room for the chunks' octrees on the graphics card (`stream::nodes`), with nothing in it yet.
pub(super) fn room_for_octrees(device: &wgpu::Device) -> wgpu::Buffer {
    buffer(device, "octrees", stream::nodes() * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC)
}

/// The rings' grids on the graphics card, with nothing in them yet, for rings as wide as they are now; and with the room for the chunks' octrees, `nodes`, what every pass that draws the world is given.
pub(super) fn octrees(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, nodes: wgpu::Buffer, movers: &wgpu::Buffer) -> (wgpu::Buffer, wgpu::Buffer, wgpu::BindGroup) {
    let grid = buffer(device, "grid", RINGS as u64 * (rings::window_width() as u64).pow(3) * 4, wgpu::BufferUsages::STORAGE);
    let bind = world(device, layout, globals, &nodes, &grid, movers);
    (nodes, grid, bind)
}

/// What every pass that draws the world is given.
pub(super) fn world(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, nodes: &wgpu::Buffer, grid: &wgpu::Buffer, movers: &wgpu::Buffer) -> wgpu::BindGroup {
    let entries: Vec<_> = (0..).zip([globals, nodes, grid, movers]).map(|(binding, buffer)| wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("globals"), layout, entries: &entries })
}

/// Two pictures of whole numbers, one over the other.
pub(super) fn whole_numbers(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }
}

/// A texture a fragment shader reads pixel by pixel.
pub(super) fn read_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }
}

/// The same, of several layers.
pub(super) fn read_layers(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }, count: None }
}

/// One of the fine-detail textures (`detail_textures.rs`), read between its numbers.
pub(super) fn detail_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None }
}

/// A generated world's biomes on the graphics card, whole, its kinds of rock (`Atlas::faces`) and how muddy its water is (`Atlas::mud`): 35 MB for a map of 755 by 1258 km. One texel where there is no such world.
pub(super) fn biome_map(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let atlas = crate::world::atlas::there();
    let (wide, high) = atlas.map_or((1, 1), |atlas| (atlas.about.size[0] as u32, atlas.about.size[1] as u32));
    let map = layered(device, "biomes", wgpu::TextureFormat::R8Uint, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, wide, high, 4);
    for (layer, cells) in (0..).zip(atlas.iter().flat_map(|atlas| atlas.biomes().into_iter().chain([atlas.faces(), atlas.mud()]))) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &map, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
            &cells,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(wide), rows_per_image: Some(high) },
            wgpu::Extent3d { width: wide, height: high, depth_or_array_layers: 1 },
        );
    }
    map
}
