//! The frame's baked trees chosen on the graphics card (choose.wgsl),
//! and what it draws them from: each plant's place, the levels of the
//! trees as meshes, and the lists the mesh pass is drawn by.
//!
//! The program sends the squares of plants once, as they are found
//! (`upload_plants`), and the levels of the trees as they are read from
//! the store (`upload_tree`). Each frame it says which squares are near
//! enough for any of their trees to be a mesh (`Job`), and which are
//! all far pictures; the graphics card then goes through the plants of
//! the near ones: how far each is, its level, whether it is in view,
//! and what it is drawn as. All the trees drawn as meshes are three
//! draws (wood, leaf cards, masses), whatever their number, and the far
//! pictures two. What it found the program reads back a frame or two
//! later (`Report`): which meshes the trees wanted, to be read from the
//! store, and how many trees stood as each.
//!
//! (Done plant by plant on the processor each frame, the trees in view
//! sorted by mesh and sent: 0.48 ms a frame flying low over a wood, 869
//! trees drawn as meshes, at 1280 x 720; and 2.54 ms with every tree a
//! mesh down to 4 pixels high, 28 815 of them. Here, what is left on the
//! processor is 0.12 and 0.10 ms, and the three passes take the
//! graphics card 0.03 to 0.05 ms at 1920 x 1080 in the views tried, the
//! mesh pass the same within 0.02 ms.)

use crate::bake::LEVELS;
use crate::stream::Space;
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Without the first of an indirect draw's instances (`Chooser::draw`):
/// how many bits of a draw's base vertex are the vertex in its mesh,
/// those over them its mesh.
pub const MESH_BITS: u32 = 19;

/// How many levels of baked trees there are, each a mesh (`bake::count` times `LEVELS`; the shader's TREE_MESHES).
pub fn meshes() -> usize {
    crate::bake::count() * LEVELS
}

/// A baked tree as the shader is told of it (`Head` in choose.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TreeHead {
    pub far: [f32; 2],
    pub height: f32,
    pub size: f32,
    pub last: u32,
    pub pad: [u32; 3],
}

/// What the passes are told of the frame (`Frame` in choose.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Frame {
    pub eye_square: [i32; 2],
    pub pixel: f32,
    pub jobs: u32,
    pub eye: [f32; 4],
    pub forward: [f32; 4],
    pub ends: [f32; 12],
    pub reach: [f32; 12],
}

/// The grid of the farthest things seen, a frame or more before, and the camera it was seen with (`Hidden` in choose.wgsl; occlusion.rs).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Hidden {
    /// That camera from this one (cm); w: how far it has moved, and a little more.
    pub eye: [f32; 4],
    /// Which way it looked; w: the tangent of half the angle across.
    pub fwd: [f32; 4],
    /// w: the tangent of half the angle down.
    pub right: [f32; 4],
    /// w: 1 if there is a grid.
    pub up: [f32; 4],
    /// Tiles across and down, pixels across and down.
    pub dims: [u32; 4],
}

/// A square's plants to go through (`Job` in choose.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Job {
    pub first: u32,
    pub count: u32,
    pub scratch: u32,
    pub pad: u32,
}

/// What a frame found, read back: how many trees stood as each mesh,
/// which meshes were wanted, and how many were drawn as their pictures
/// (of the near squares). `frame`: the forest's frame it was found in.
pub struct Report {
    pub frame: u64,
    pub counts: Vec<u32>,
    pub needed: Vec<u32>,
    pub far: u32,
    /// How many trees in view were left out as hidden behind nearer things (in the first round, and not drawn in the second either).
    pub hidden: u32,
}

/// What a round of the trees drawn as meshes has of its own: the grid
/// it tests them against (`Hidden`), what it counted (`Tally` in
/// choose.wgsl), the trees and the draws; and the bind groups over them.
/// The first round is drawn first in the mesh pass; the second
/// (`Chooser::encode_late`) is the trees the first left out as hidden
/// behind what the last frame saw, that this one has not hidden after all.
struct Round {
    hidden: wgpu::Buffer,
    tally: wgpu::Buffer,
    instances: wgpu::Buffer,
    args: wgpu::Buffer,
    draws: wgpu::Buffer,
    firsts_of: wgpu::Buffer,
    bind: Option<wgpu::BindGroup>,
    pulled_bind: Option<[wgpu::BindGroup; 3]>,
}

/// A buffer that things are given runs of bytes in, made a quarter
/// larger, with what it holds, when there is no room. Each thing in it
/// is a whole number of `unit` bytes (a vertex, or an index): so is the
/// buffer, and every run starts on one.
struct Pool {
    buffer: wgpu::Buffer,
    space: Space,
    unit: u32,
    label: &'static str,
    usage: wgpu::BufferUsages,
}

impl Pool {
    /// A pool of `units` things of `unit` bytes at first.
    fn new(device: &wgpu::Device, label: &'static str, unit: u32, units: u32, usage: wgpu::BufferUsages) -> Pool {
        let (usage, size) = (usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, unit * units);
        Pool { buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage, mapped_at_creation: false }), space: Space { free: vec![(0, size)] }, unit, label, usage }
    }

    /// Room for `bytes`: from which byte, and whether the buffer had to be made larger for it.
    /// (A quarter larger, not twice: the leaf cards of the trees round the start took 71 MB of a pool of 84 MB doubled, 117 MB of 141 in all.)
    fn take(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: u32) -> (u32, bool) {
        if let Some(at) = self.space.take(bytes) {
            return (at, false);
        }
        let old = self.buffer.size() as u32;
        let size = old + (old / 4).max(bytes).next_multiple_of(self.unit);
        self.buffer = grown(device, queue, &self.buffer, self.label, size as u64, self.usage);
        self.space.give(old, size - old);
        (self.space.take(bytes).expect("room in the pool just grown"), true)
    }
}

/// A buffer made `size` bytes, with what `from` holds at its start.
fn grown(device: &wgpu::Device, queue: &wgpu::Queue, from: &wgpu::Buffer, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(from, 0, &buffer, 0, from.size());
    queue.submit([encoder.finish()]);
    buffer
}

/// A buffer for one frame's things: made again, larger, when the frame has more of them.
fn enough(device: &wgpu::Device, buffer: &mut wgpu::Buffer, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> bool {
    if buffer.size() >= bytes {
        return false;
    }
    *buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.next_power_of_two(), usage, mapped_at_creation: false });
    true
}

/// A level of a baked tree on the graphics card: of each of its parts (wood, leaf cards, masses), where its vertices are in their pool and its indices in theirs (bytes), and how many indices.
#[derive(Clone, Copy, Default)]
pub struct TreeMesh {
    parts: [Option<(u32, u32, u32, u32)>; 3],
}

impl TreeMesh {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().flatten().map(|&(_, vertex_bytes, _, indices)| vertex_bytes as u64 + indices as u64 * 4).sum()
    }

    pub fn indices(&self) -> u32 {
        self.parts.iter().flatten().map(|part| part.3).sum()
    }
}

/// A square's plants on the graphics card (`upload_plants`): the first of them, and how many.
pub struct Plants {
    pub first: u32,
    pub count: u32,
}

/// A copy of what a frame counted, on its way back to the program.
struct Back {
    buffer: wgpu::Buffer,
    /// 0: free, 1: copied to, to be mapped once sent, 2: being mapped, 3: mapped.
    state: Arc<AtomicU8>,
    frame: u64,
}

pub struct Chooser {
    choose: wgpu::ComputePipeline,
    retest: wgpu::ComputePipeline,
    firsts: wgpu::ComputePipeline,
    place: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    /// The squares' plants (`Plant`, 32 bytes each), and of each the level it was last drawn at (choose.wgsl, `state`).
    plants: Pool,
    state: wgpu::Buffer,
    /// The trees' levels as meshes: the vertices of each part (wood, leaf cards, masses), and the indices of all.
    vertices: [Pool; 3],
    indices: Pool,
    heads: wgpu::Buffer,
    /// Of each level of each tree, what the shader is told (`MeshInfo`): 16 numbers.
    table: wgpu::Buffer,
    frame: wgpu::Buffer,
    /// The buffer of the grid the trees are tested against (occlusion.rs), or one of nothing.
    tiles: wgpu::Buffer,
    jobs: wgpu::Buffer,
    choice: wgpu::Buffer,
    far_out: wgpu::Buffer,
    rounds: [Round; 2],
    /// Whether this frame's first round left trees out as hidden, to be tested again (`encode_late`).
    late: bool,
    /// The squares drawn whole as far pictures, a draw each (`DrawIndirectArgs`); and the first of their plants and how many, for a card without the first of an indirect draw's instances.
    squares: wgpu::Buffer,
    square_list: Vec<(u32, u32)>,
    /// What of `gpu::DRAW_FEATURES` the graphics card lacks.
    lacks: wgpu::Features,
    /// Of each part (wood, leaf cards, masses), how many levels of trees with it are on the graphics card: the draws there may be.
    resident: [u32; 3],
    /// Without the first of an indirect draw's instances: what the shader reads the trees' meshes from (a bind group of each part in each round).
    pulled: Option<wgpu::BindGroupLayout>,
    backs: Vec<Back>,
    /// The frame's: how many squares to go through and how many plants they have, how many drawn whole, and the forest's frame.
    job_count: u32,
    square_count: u32,
    forest_frame: u64,
}

const PLANT: u32 = 32;

fn tally_bytes() -> u64 {
    (2 * meshes() as u64 + 8) * 4
}

/// Where in the tally the far pictures' draw is.
fn tally_far() -> u64 {
    2 * meshes() as u64 * 4
}

impl Chooser {
    /// `lacks`: what of `gpu::DRAW_FEATURES` the graphics card lacks.
    pub fn new(device: &wgpu::Device, numbers: &str, lacks: wgpu::Features) -> Chooser {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("choose"), source: wgpu::ShaderSource::Wgsl((numbers.to_string() + include_str!("shaders/choose.wgsl") + include_str!("shaders/hidden.wgsl")).into()) });
        let entry = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let write = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("choose"),
            entries: &[entry(0, wgpu::BufferBindingType::Uniform), entry(1, read), entry(2, read), entry(3, write), entry(4, read), entry(5, read), entry(6, write), entry(7, write), entry(8, write), entry(9, write), entry(10, write), entry(11, write), entry(12, write), entry(13, wgpu::BufferBindingType::Uniform), entry(14, read)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("choose"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = |entry: &str| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&pipeline_layout), module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None });
        use wgpu::BufferUsages as U;
        let buffer = |label: &str, size: u64, usage: U| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | U::COPY_DST, mapped_at_creation: false });
        let n = meshes() as u64;
        let pulls = lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
        assert!(!pulls || n << MESH_BITS <= i32::MAX as u64, "the trees' meshes, MESH_BITS up, are past a base vertex");
        let vertex = U::VERTEX | if pulls { U::STORAGE } else { U::empty() };
        let pulled = pulls.then(|| {
            let entries = [4, 5, 6, 7].map(|binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: read, has_dynamic_offset: false, min_binding_size: None }, count: None });
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("trees, read by the shader"), entries: &entries })
        });
        let round = |late: &str| Round {
            hidden: buffer(&format!("trees hidden{late}"), size_of::<Hidden>() as u64, U::UNIFORM),
            tally: buffer(&format!("trees counted{late}"), tally_bytes(), U::STORAGE | U::INDIRECT | U::COPY_SRC),
            instances: buffer(&format!("trees{late}"), 1 << 12, U::STORAGE | U::VERTEX),
            args: buffer(&format!("trees' draws{late}"), 3 * n * 20, U::STORAGE | U::INDIRECT),
            draws: buffer(&format!("how many draws{late}"), 16, U::STORAGE | U::INDIRECT),
            firsts_of: buffer(&format!("first trees{late}"), n * 4, U::STORAGE),
            bind: None,
            pulled_bind: None,
        };
        Chooser {
            choose: pipeline("choose"),
            retest: pipeline("retest"),
            firsts: pipeline("firsts_of"),
            place: pipeline("place"),
            layout,
            plants: Pool::new(device, "plants", PLANT, 1 << 15, U::STORAGE | U::VERTEX),
            state: buffer("plants' levels", (1 << 20) / PLANT as u64 * 4, U::STORAGE | U::COPY_SRC),
            vertices: [
                Pool::new(device, "trees' wood", size_of::<crate::bake::WoodVertex>() as u32, 1 << 14, vertex),
                Pool::new(device, "trees' leaf cards", size_of::<crate::mesh::Vertex>() as u32, 1 << 14, vertex),
                Pool::new(device, "trees' masses", size_of::<crate::mesh::Vertex>() as u32, 1 << 14, vertex),
            ],
            indices: Pool::new(device, "trees' indices", 4, 1 << 16, U::INDEX),
            heads: buffer("trees", crate::bake::count() as u64 * size_of::<TreeHead>() as u64, U::STORAGE),
            table: buffer("trees' levels", n * 64, U::STORAGE),
            frame: buffer("trees' frame", size_of::<Frame>() as u64, U::UNIFORM),
            tiles: buffer("no grid", 16, U::STORAGE),
            jobs: buffer("squares of trees", 1 << 12, U::STORAGE),
            choice: buffer("trees chosen", 1 << 12, U::STORAGE),
            far_out: buffer("far trees", 1 << 12, U::STORAGE | U::VERTEX),
            rounds: [round(""), round(", late")],
            late: false,
            squares: buffer("squares of far trees", 1 << 12, U::INDIRECT),
            square_list: Vec::new(),
            lacks,
            resident: [0; 3],
            pulled,
            backs: (0..3).map(|_| Back { buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("trees counted, read back"), size: tally_bytes(), usage: U::MAP_READ | U::COPY_DST, mapped_at_creation: false }), state: Arc::new(AtomicU8::new(0)), frame: 0 }).collect(),
            job_count: 0,
            square_count: 0,
            forest_frame: 0,
        }
    }

    /// How many bytes the buffers of the trees take on the graphics card: those the trees are kept in (their places, their levels as meshes), and those of a frame.
    pub fn bytes(&self) -> (u64, u64) {
        let kept = [&self.plants, &self.indices].into_iter().chain(&self.vertices).map(|pool| pool.buffer.size()).sum::<u64>() + self.state.size() + self.heads.size() + self.table.size();
        let rounds = self.rounds.iter().flat_map(|round| [&round.instances, &round.tally, &round.args, &round.draws, &round.firsts_of]);
        let frame = [&self.jobs, &self.choice, &self.far_out, &self.squares].into_iter().chain(rounds).map(|buffer| buffer.size()).sum::<u64>() + self.backs.iter().map(|back| back.buffer.size()).sum::<u64>();
        (kept, frame)
    }

    /// Without the first of an indirect draw's instances: what the trees' pipelines read their meshes from.
    pub fn pulled_layout(&self) -> Option<&wgpu::BindGroupLayout> {
        self.pulled.as_ref()
    }

    /// The baked trees, as the shader is told of them, in the order of `bake::id`.
    pub fn heads(&mut self, queue: &wgpu::Queue, heads: &[TreeHead]) {
        queue.write_buffer(&self.heads, 0, bytemuck::cast_slice(heads));
    }

    /// Puts a square's plants on the graphics card. Each is drawn as it was never drawn before (its level 0).
    pub fn upload_plants(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, plants: &[crate::gpu::Plant]) -> Plants {
        let bytes: &[u8] = bytemuck::cast_slice(plants);
        let (at, grew) = self.plants.take(device, queue, bytes.len() as u32);
        if grew {
            self.state = grown(device, queue, &self.state, "plants' levels", self.plants.buffer.size() / PLANT as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST);
            self.unbind();
        }
        queue.write_buffer(&self.plants.buffer, at as u64, bytes);
        queue.write_buffer(&self.state, (at / PLANT * 4) as u64, &vec![0u8; plants.len() * 4]);
        Plants { first: at / PLANT, count: plants.len() as u32 }
    }

    pub fn free_plants(&mut self, plants: Plants) {
        self.plants.space.give(plants.first * PLANT, plants.count * PLANT);
    }

    /// Puts level `which` of a baked tree on the graphics card (`bake::id` times `LEVELS`, and the level less one): its wood, its leaf cards and its masses, each its vertices and its indices as bake.rs wrote them.
    pub fn upload_tree(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, which: u32, parts: [(&[u8], &[u8]); 3]) -> TreeMesh {
        let mut made = TreeMesh::default();
        let mut told = [0u32; 16];
        told[0] = 1;
        for (k, (verts, idx)) in parts.into_iter().enumerate() {
            if idx.is_empty() {
                continue;
            }
            let stride = if k == 0 { size_of::<crate::bake::WoodVertex>() } else { size_of::<crate::mesh::Vertex>() } as u32;
            assert!((verts.len() as u32 / stride) < 1 << MESH_BITS, "a tree's mesh of more vertices than MESH_BITS hold");
            let (vertices_at, grew) = self.vertices[k].take(device, queue, verts.len() as u32);
            let (indices_at, _) = self.indices.take(device, queue, idx.len() as u32);
            if grew {
                self.unbind();
            }
            self.resident[k] += 1;
            queue.write_buffer(&self.vertices[k].buffer, vertices_at as u64, verts);
            queue.write_buffer(&self.indices.buffer, indices_at as u64, idx);
            made.parts[k] = Some((vertices_at, verts.len() as u32, indices_at, idx.len() as u32 / 4));
            told[4 + 4 * k..4 + 4 * k + 3].copy_from_slice(&[idx.len() as u32 / 4, indices_at / 4, vertices_at / stride]);
        }
        queue.write_buffer(&self.table, which as u64 * 64, bytemuck::cast_slice(&told));
        made
    }

    pub fn free_tree(&mut self, queue: &wgpu::Queue, which: u32, mesh: TreeMesh) {
        for (k, part) in mesh.parts.iter().enumerate() {
            if let Some(&(vertices_at, vertex_bytes, indices_at, indices)) = part.as_ref() {
                self.vertices[k].space.give(vertices_at, vertex_bytes);
                self.indices.space.give(indices_at, indices * 4);
                self.resident[k] -= 1;
            }
        }
        queue.write_buffer(&self.table, which as u64 * 64, bytemuck::cast_slice(&[0u32; 16]));
    }

    /// The frame's squares: those to go through plant by plant, and those drawn whole as far pictures (the first of their plants, and how many).
    pub fn frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mut told: Frame, jobs: &[Job], squares: &[(u32, u32)], forest_frame: u64) {
        use wgpu::BufferUsages as U;
        let plants = jobs.last().map_or(0, |job| job.scratch + job.count) as u64;
        told.jobs = jobs.len() as u32;
        let mut anew = enough(device, &mut self.jobs, "squares of trees", (jobs.len() * size_of::<Job>()) as u64, U::STORAGE | U::COPY_DST);
        anew |= enough(device, &mut self.choice, "trees chosen", plants * 4, U::STORAGE | U::COPY_DST);
        anew |= enough(device, &mut self.far_out, "far trees", plants * PLANT as u64, U::STORAGE | U::VERTEX | U::COPY_DST);
        for (round, label) in self.rounds.iter_mut().zip(["trees", "trees, late"]) {
            anew |= enough(device, &mut round.instances, label, plants * size_of::<crate::gpu::Instance>() as u64, U::STORAGE | U::VERTEX | U::COPY_DST);
        }
        if anew {
            self.unbind();
        }
        enough(device, &mut self.squares, "squares of far trees", (squares.len() * 16) as u64, U::INDIRECT | U::COPY_DST);
        queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&told));
        if !jobs.is_empty() {
            queue.write_buffer(&self.jobs, 0, bytemuck::cast_slice(jobs));
        }
        if !squares.is_empty() {
            let args: Vec<[u32; 4]> = squares.iter().map(|&(first, count)| [4, count, 0, first]).collect();
            queue.write_buffer(&self.squares, 0, bytemuck::cast_slice(&args));
        }
        if self.lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) {
            self.square_list = squares.to_vec();
        }
        (self.job_count, self.square_count, self.forest_frame) = (jobs.len() as u32, squares.len() as u32, forest_frame);
    }

    /// The bind groups over buffers some of which were made again.
    fn unbind(&mut self) {
        for round in &mut self.rounds {
            (round.bind, round.pulled_bind) = (None, None);
        }
    }

    /// Round `r`'s bind groups, made if they are not.
    fn bound(&mut self, device: &wgpu::Device, r: usize) {
        let round = &self.rounds[r];
        let bind = round.bind.is_none().then(|| {
            let buffers = [&self.frame, &self.jobs, &self.plants.buffer, &self.state, &self.heads, &self.table, &round.tally, &self.choice, &self.far_out, &round.instances, &round.args, &round.draws, &round.firsts_of, &round.hidden, &self.tiles];
            let entries: Vec<_> = buffers.iter().enumerate().map(|(binding, buffer)| wgpu::BindGroupEntry { binding: binding as u32, resource: buffer.as_entire_binding() }).collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("choose"), layout: &self.layout, entries: &entries })
        });
        let pulled = self.pulled.as_ref().filter(|_| round.pulled_bind.is_none()).map(|layout| {
            [0, 1, 2].map(|k| {
                let buffers = [&self.vertices[k].buffer, &round.instances, &self.table, &round.firsts_of];
                let entries: Vec<_> = buffers.iter().enumerate().map(|(b, buffer)| wgpu::BindGroupEntry { binding: 4 + b as u32, resource: buffer.as_entire_binding() }).collect();
                device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("trees, read by the shader"), layout, entries: &entries })
            })
        });
        let round = &mut self.rounds[r];
        round.bind = bind.or(round.bind.take());
        round.pulled_bind = pulled.or(round.pulled_bind.take());
    }

    /// Round `r`'s passes, after `pick` (`choose` or `retest`).
    fn passes(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, r: usize, pick: bool, timestamp_writes: Option<wgpu::ComputePassTimestampWrites>) {
        self.bound(device, r);
        let round = &self.rounds[r];
        encoder.clear_buffer(&round.tally, 0, None);
        if self.lacks.contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT) {
            // (The draws after the frame's are drawn too, and draw nothing: `draw`.)
            encoder.clear_buffer(&round.args, 0, None);
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(if pick { "choose" } else { "trees hidden, again" }), timestamp_writes });
        pass.set_bind_group(0, round.bind.as_ref(), &[]);
        let (x, y) = (self.job_count.min(65535), self.job_count.div_ceil(65535));
        pass.set_pipeline(if pick { &self.choose } else { &self.retest });
        pass.dispatch_workgroups(x, y, 1);
        pass.set_pipeline(&self.firsts);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.place);
        pass.dispatch_workgroups(x, y, 1);
    }

    /// The passes that choose the frame's trees, before the mesh pass.
    /// (Timed by the last two of `timer`'s, there or not.)
    /// `hidden`: the grid of what the last frame saw, on the graphics card, and what the shader is told of it: the trees it hides are left
    /// out, to be tested again against what this frame has drawn (`encode_late`).
    pub fn encode(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, timer: Option<&wgpu::QuerySet>, hidden: Option<(&wgpu::Buffer, Hidden)>) {
        queue.write_buffer(&self.rounds[0].hidden, 0, bytemuck::bytes_of(&hidden.map_or(Hidden::default(), |(_, told)| told)));
        if let Some((tiles, _)) = hidden.filter(|(tiles, _)| **tiles != self.tiles) {
            self.tiles = tiles.clone();
            self.unbind();
        }
        let timestamp_writes = timer.map(|query_set| wgpu::ComputePassTimestampWrites { query_set, beginning_of_pass_write_index: Some(6), end_of_pass_write_index: Some(7) });
        self.late = self.job_count > 0 && hidden.is_some();
        if self.job_count == 0 {
            encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("choose"), timestamp_writes });
            return;
        }
        self.passes(device, encoder, 0, true, timestamp_writes);
        if !self.late {
            self.send_back(encoder);
        }
    }

    /// Whether `encode` left trees out, to be tested again by `encode_late` and drawn after the rest.
    pub fn late(&self) -> bool {
        self.late
    }

    /// Once the mesh pass has drawn all else, and the grid has been made of
    /// that (occlusion.rs, the same buffer `encode` was given): the trees
    /// `encode` left out as hidden behind what the last frame saw, tested
    /// again against what this one has drawn, told by `hidden`. Those it
    /// does not hide are drawn by `draw`, late. (What is drawn in a frame
    /// is then never left out for what was in the last: a leaf card the
    /// camera has flown through, a nearer tree gone.)
    pub fn encode_late(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, hidden: Hidden) {
        if !self.late {
            return;
        }
        queue.write_buffer(&self.rounds[1].hidden, 0, bytemuck::bytes_of(&hidden));
        self.passes(device, encoder, 1, false, None);
        // (How many of them were drawn after all, with the rest of what the frame counted: `Report::hidden`.)
        let at = (2 * meshes() as u64 + 5) * 4;
        encoder.copy_buffer_to_buffer(&self.rounds[1].tally, at, &self.rounds[0].tally, at, 4);
        self.send_back(encoder);
    }

    /// A copy of what the frame counted, to read back, if a buffer for it is free.
    fn send_back(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(back) = self.backs.iter_mut().find(|back| back.state.load(Ordering::Acquire) == 0) {
            encoder.copy_buffer_to_buffer(&self.rounds[0].tally, 0, &back.buffer, 0, tally_bytes());
            back.frame = self.forest_frame;
            back.state.store(1, Ordering::Release);
        }
    }

    /// Once the frame is sent: the copy it made is mapped, to be read.
    pub fn sent(&mut self) {
        for back in self.backs.iter().filter(|back| back.state.load(Ordering::Acquire) == 1) {
            back.state.store(2, Ordering::Release);
            let state = back.state.clone();
            back.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 3 } else { 0 }, Ordering::Release));
        }
    }

    /// The latest of what the frames counted that has come back, if one has since this was last asked.
    pub fn report(&mut self) -> Option<Report> {
        let mut latest: Option<Report> = None;
        for back in self.backs.iter_mut().filter(|back| back.state.load(Ordering::Acquire) == 3) {
            if latest.as_ref().is_none_or(|l| l.frame < back.frame) && let Ok(data) = back.buffer.slice(..).get_mapped_range() {
                let numbers: &[u32] = bytemuck::cast_slice(&data);
                let n = meshes();
                latest = Some(Report { frame: back.frame, counts: numbers[..n].to_vec(), needed: numbers[n..2 * n].to_vec(), far: numbers[2 * n + 1], hidden: numbers[2 * n + 4].saturating_sub(numbers[2 * n + 5]) });
            }
            back.buffer.unmap();
            back.state.store(0, Ordering::Release);
        }
        latest
    }

    /// Draws the frame's trees in the mesh pass: as meshes, their wood, leaf cards and masses, each by its pipeline; and as their far pictures.
    /// `late`: only the trees `encode_late` found were not hidden after all, as meshes.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipelines: [&'a wgpu::RenderPipeline; 3], far: &'a wgpu::RenderPipeline, pictures: Option<&'a wgpu::BindGroup>, late: bool) {
        let n = meshes() as u64;
        let round = &self.rounds[late as usize];
        if self.job_count > 0 {
            pass.set_index_buffer(self.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
            if round.pulled_bind.is_none() {
                pass.set_vertex_buffer(1, round.instances.slice(..));
            }
            for (k, pipeline) in pipelines.into_iter().enumerate() {
                pass.set_pipeline(pipeline);
                // Without the first of an indirect draw's instances, a draw's base vertex is its mesh, over the vertex in it
                // (choose.wgsl, `firsts_of`), and the shader reads the vertex and where the tree stands (`vs_pulled_cards` in mesh.wgsl).
                match &round.pulled_bind {
                    Some(binds) => pass.set_bind_group(1, &binds[k], &[]),
                    None => pass.set_vertex_buffer(0, self.vertices[k].buffer.slice(..)),
                }
                if self.lacks.contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT) {
                    // Without the number of draws told by the graphics card: as many as there are levels of trees on it with that part.
                    pass.multi_draw_indexed_indirect(&round.args, k as u64 * n * 20, self.resident[k]);
                } else {
                    pass.multi_draw_indexed_indirect_count(&round.args, k as u64 * n * 20, &round.draws, k as u64 * 4, n as u32);
                }
            }
        }
        let Some(pictures) = pictures.filter(|_| !late && (self.job_count > 0 || self.square_count > 0)) else { return };
        pass.set_pipeline(far);
        pass.set_bind_group(1, pictures, &[]);
        if self.job_count > 0 {
            pass.set_vertex_buffer(0, self.far_out.slice(..));
            pass.draw_indirect(&self.rounds[0].tally, tally_far());
        }
        if self.square_count > 0 {
            pass.set_vertex_buffer(0, self.plants.buffer.slice(..));
            if self.lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) {
                // (A call a square: an indirect draw could not say from which plant.)
                for &(first, count) in &self.square_list {
                    pass.draw(0..4, first..first + count);
                }
            } else {
                pass.multi_draw_indirect(&self.squares, 0, self.square_count);
            }
        }
    }
}
