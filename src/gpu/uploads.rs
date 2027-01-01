//! What is put on the graphics card and taken off it: the chunks' meshes
//! and octrees, the trees, and the maps.

use super::*;
use crate::gpu::mesh::{Mesh, Vertex};
use crate::world::stream;

/// Bytes on their way to a buffer, gathered so that what follows on in
/// the buffer goes in one write. The chunks that come in a frame are
/// mostly given places one after the other, and each write of its own
/// is a buffer made, copied from and let go by the library.
#[derive(Default)]
pub(super) struct ToSend {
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

    pub(super) fn send(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer) {
        if !self.bytes.is_empty() {
            queue.write_buffer(buffer, self.at, &self.bytes);
            self.bytes.clear();
        }
    }
}

/// How many bytes a slab of meshes holds (`Renderer::upload`).
const SLAB: u32 = 64 << 20;

/// The bytes of a vertex that is a place only (`Mesh::place_only`).
pub(super) const PLACE_BYTES: u32 = 12;

/// Vertices, then their indices, from byte `at` of one of the slabs
/// (`Renderer::upload`). The vertices start on a whole number of them
/// from the slab's start, and so do the indices: a chunk is drawn from
/// the whole slab, from its first vertex and index (`Renderer::render`).
#[derive(Clone, Copy)]
pub(super) struct SlabPart {
    pub(super) slab: usize,
    at: u32,
    vertex_bytes: u32,
    pub(super) indices: u32,
    /// Its vertices are a place only and its indices 16 bits (`Mesh::place_only`).
    pub(super) place_only: bool,
}

impl SlabPart {
    fn bytes(&self) -> u64 {
        // (The indices end on a whole number of four bytes, as they are copied.)
        self.vertex_bytes as u64 + (self.indices as u64 * self.index_bytes()).next_multiple_of(4)
    }

    fn index_bytes(&self) -> u64 {
        if self.place_only { 2 } else { 4 }
    }

    /// Where its first vertex and its first index are, counted from the slab's start.
    pub(super) fn firsts(&self) -> (i32, u32) {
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
    pub(super) parts: [Option<SlabPart>; 2],
    /// The mesher's ticket for its surface, while it has not come.
    waiting: Option<u32>,
    /// Whether any of it is a tree's foliage.
    pub(super) leaves: bool,
    /// How many times as wide as its ring's the cells are that its surface was made from (`mesh::coarser`).
    pub(super) wider: u8,
}

impl ChunkMesh {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().flatten().map(SlabPart::bytes).sum()
    }

    pub fn indices(&self) -> u32 {
        self.parts.iter().flatten().map(|part| part.indices).sum()
    }

    /// Whether its surface is still to come from the graphics card.
    pub fn waiting(&self) -> bool {
        self.waiting.is_some()
    }
}

impl Renderer {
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
            made.parts[0] = Some(SlabPart { slab, at, vertex_bytes: verts.len() as u32, indices: mesh.idx.len() as u32, place_only: false });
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

    /// Puts level `which` of a baked tree on the graphics card (tree_culling.rs).
    pub fn upload_tree(&mut self, which: u32, parts: [(&[u8], &[u8]); 3]) -> TreeMesh {
        self.choose.upload_tree(&self.device, &self.queue, which, parts)
    }

    pub fn free_tree(&mut self, which: u32, mesh: TreeMesh) {
        self.choose.free_tree(&self.queue, which, mesh);
    }

    /// Puts a square's plants on the graphics card (there is one at the least: tree_culling.rs).
    pub fn upload_plants(&mut self, plants: &[Plant]) -> Plants {
        self.choose.upload_plants(&self.device, &self.queue, plants)
    }

    pub fn free_plants(&mut self, plants: Plants) {
        self.choose.free_plants(plants);
    }

    /// The baked trees, as the shader that chooses the frame's is told of them.
    pub fn tree_heads(&mut self, heads: &[crate::gpu::tree_culling::TreeHead]) {
        self.choose.heads(&self.queue, heads);
    }

    /// How many bytes the trees' buffers take (`Chooser::bytes`).
    pub fn tree_bytes(&self) -> (u64, u64) {
        self.choose.bytes()
    }

    /// What the frames' trees came to, the latest that has come back since this was last asked (`Chooser::report`).
    pub fn tree_report(&mut self) -> Option<crate::gpu::tree_culling::Report> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.choose.report()
    }

    /// Takes the baked trees' far pictures (far.rs, `far`): each tree's, at every size, in the order of `bake::id`.
    /// (Two textures: what each texel shows, four bytes, and how near it is, one.)
    pub fn far_trees(&mut self, pictures: &[Vec<u8>]) {
        use crate::trees::bake::{FAR_MIPS, FAR_TEXELS, FAR_VIEWS};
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
        self.far_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("far trees"), layout: &self.pipelines.far_layout, entries: &entries }));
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
    pub(super) fn mesh_step(&mut self) {
        let made = self.mesher.made();
        if !made.is_empty() {
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("meshes made") });
            for made in made {
                let part = (made.indices.1 > 0).then(|| {
                    let (slab, at) = self.room((made.vertices.1 + made.indices.1) as u32, if made.place_only { PLACE_BYTES } else { size_of::<Vertex>() as u32 });
                    encoder.copy_buffer_to_buffer(&self.mesher.vertices, made.vertices.0, &self.slabs[slab].0, at as u64, made.vertices.1);
                    encoder.copy_buffer_to_buffer(&self.mesher.indices, made.indices.0, &self.slabs[slab].0, at as u64 + made.vertices.1, made.indices.1);
                    SlabPart { slab, at, vertex_bytes: made.vertices.1 as u32, indices: made.count, place_only: made.place_only }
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

    /// Has the graphics card make meshes, one batch after another, until none wait or for so long. While the world loads: with a batch for each
    /// frame that is drawn (`draw`), there were 190 of them to go through, and the land was there long before its surfaces.
    pub fn mesh_for(&mut self, long: std::time::Duration) {
        let until = std::time::Instant::now() + long;
        loop {
            self.mesh_step();
            if self.mesher.idle() || std::time::Instant::now() >= until {
                return;
            }
            self.wait();
        }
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
    pub(super) fn send(&mut self) {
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
    pub fn write_ground(&self, patch: &crate::world::ground::Patch) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.maps.ground, mip_level: 0, origin: wgpu::Origin3d { x: patch.at[0], y: patch.at[1], z: patch.level }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&patch.cells),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * patch.size[0]), rows_per_image: Some(patch.size[1]) },
            wgpu::Extent3d { width: patch.size[0], height: patch.size[1], depth_or_array_layers: 1 },
        );
    }

    /// Writes the map of the sky (`Weather::map`).
    pub fn write_sky(&self, map: &[[f32; 4]]) {
        let wide = crate::sky::weather::MAP as u32;
        let cells: Vec<[u16; 4]> = map.iter().map(|cell| cell.map(half)).collect();
        self.queue.write_texture(
            self.maps.sky_over.as_image_copy(),
            bytemuck::cast_slice(&cells),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(8 * wide), rows_per_image: Some(wide) },
            wgpu::Extent3d { width: wide, height: wide, depth_or_array_layers: crate::sky::weather::LAYERS as u32 },
        );
    }
}

/// A number from 0 to 65504 in 16 bits. (Under a sixteen-thousandth: 0.)
fn half(v: f32) -> u16 {
    let bits = v.max(0.0).to_bits();
    if bits < 0x3880_0000 { 0 } else { ((bits - 0x3800_0000 + 0x1000) >> 13).min(0x7bff) as u16 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn halves_are_what_they_were() {
        assert_eq!([0.0, 1.0, 0.5, 2.0, 65504.0, 1e9].map(super::half), [0, 0x3c00, 0x3800, 0x4000, 0x7bff, 0x7bff]);
        assert_eq!(super::half(1.0 + 1.0 / 1024.0), 0x3c01);
    }
}
