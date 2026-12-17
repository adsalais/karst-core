//! Chunks' surfaces made into triangles on the graphics card
//! (shaders/mesher.wgsl), from their cells (`mesh::cells`): several
//! chunks at a time, each in a slot. A batch is sent, the card makes
//! its triangles in buffers of its own, and says how many each chunk
//! has; when that has come back (a frame or two later) room is found
//! for each mesh among the slabs and it is copied there, on the card.
//! No triangle is made by the processor or sent by it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// How many chunks are made at once.
const SLOTS: usize = 64;
/// How many cells a batch may have, all its chunks together.
const CELLS: usize = 1 << 20;
/// How many indices a chunk's mesh may have.
const MOST: usize = 3 << 18;
/// The blocks of a slot, all levels together: 32 each way of 2 cells, 16 of 4, down to 2 of 32.
const BLOCKS: usize = { let (mut sum, mut l) = (0, 1); while l <= LEVELS { let w = blocks_of(l as usize); sum += w[0] * w[1] * w[2]; l += 1; } sum };
/// How many levels of blocks there are: each twice as long as the one before along one axis, to blocks of 32 cells each way.
const LEVELS: u32 = 15;

/// How many blocks a level has each way (`blocks_of` in the shader).
const fn blocks_of(l: usize) -> [usize; 3] {
    [(WIDE - 1) >> ((l + 2) / 3), (WIDE - 1) >> ((l + 1) / 3), (WIDE - 1) >> (l / 3)]
}
/// The vertices of a block become one if they face within this of one
/// another (the cosine), and are no further than `FLAT` of a cell from
/// one plane: for blocks of 2 cells. For the wider ones, no further
/// than this much of the tolerance.
const SAME: f32 = 0.97;
const FLAT: f32 = 0.05;
const FLAT_WIDER: f32 = 1.0;
/// How many times the triangles are gone through for those that joining turned over (`check`).
const CHECKS: usize = 8;
/// The places of a slot's table: a chunk's cells and one more before them, each way.
const WIDE: usize = crate::rings::CHUNK as usize + 1;

/// A mesh the card has made, still in the mesher's own buffers.
pub struct Made {
    pub ticket: u32,
    /// Where its vertices and its indices are (bytes), and how many bytes of each.
    pub vertices: (u64, u64),
    pub indices: (u64, u64),
}

/// How many threads of a pass are sent out in a row: a pass may not be sent out more than 65 535 groups wide.
const ROW: usize = 64 << 15;

/// Sends out a pass of `threads` threads, 64 to a group.
fn dispatch(pass: &mut wgpu::ComputePass, threads: usize) {
    let groups = threads.div_ceil(64);
    pass.dispatch_workgroups(groups.min(ROW / 64) as u32, groups.div_ceil(ROW / 64) as u32, 1);
}

pub struct Mesher {
    /// The passes, in the order they are run, and whether each goes by the cells (or by the blocks of a level).
    passes: Vec<wgpu::ComputePipeline>,
    cluster: wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    /// For each level of blocks, what tells `cluster` which it is at.
    levels: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    cells: wgpu::Buffer,
    slots: wgpu::Buffer,
    table: wgpu::Buffer,
    counts: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub vertices: wgpu::Buffer,
    read: wgpu::Buffer,
    /// The chunks asked for and not yet sent: each its ticket, its cells and how far its surface may move.
    waiting: VecDeque<(u32, Vec<u32>, f32)>,
    /// The batch on the card: each chunk's ticket, its first cell and how many it has.
    flying: Vec<(u32, u32, u32)>,
    /// 0: no batch on the card; 1: one is; 2: its counts have come back.
    state: Arc<AtomicU8>,
    next: u32,
}

impl Mesher {
    pub fn new(device: &wgpu::Device) -> Mesher {
        let source = format!("const WIDE: u32 = {WIDE}u;\nconst SLOTS: u32 = {SLOTS}u;\nconst MOST: u32 = {MOST}u;\nconst BLOCKS: u32 = {BLOCKS}u;\nconst ROW: u32 = {ROW}u;\nconst LEVELS: u32 = {LEVELS}u;\nconst SAME: f32 = {SAME:?};\nconst FLAT: f32 = {FLAT:?};\nconst FLAT_WIDER: f32 = {FLAT_WIDER:?};\nconst TOLERANCE_FAR: f32 = {:?};\n{}", crate::mesh::TOLERANCE_FAR, include_str!("shaders/mesher.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mesher"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("mesher"), entries: &[storage(0, true), storage(1, true), storage(2, false), storage(3, false), storage(4, false), storage(5, false), storage(6, false), storage(7, false), storage(8, false), storage(9, false), storage(10, false)] });
        let level_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("mesher level"), entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }] });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mesher"), bind_group_layouts: &[Some(&layout), Some(&level_layout)], immediate_size: 0 });
        let pipeline = |entry| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&pipeline_layout), module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None });
        let buffer = |label, size: usize, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage, mapped_at_creation: false });
        use wgpu::BufferUsages as U;
        let cells = buffer("mesher cells", CELLS * 12, U::STORAGE | U::COPY_DST);
        let slots = buffer("mesher slots", SLOTS * 8, U::STORAGE | U::COPY_DST);
        let flags = buffer("mesher flags", CELLS * 4, U::STORAGE);
        let becomes = buffer("mesher becomes", CELLS * 4, U::STORAGE);
        let number = buffer("mesher number", CELLS * 4, U::STORAGE);
        let blocks = buffer("mesher blocks", SLOTS * BLOCKS * 4, U::STORAGE);
        let undone = buffer("mesher undone", CELLS * 4, U::STORAGE);
        let table = buffer("mesher table", SLOTS * WIDE * WIDE * WIDE * 4, U::STORAGE | U::COPY_DST);
        let counts = buffer("mesher counts", SLOTS * 8, U::STORAGE | U::COPY_SRC | U::COPY_DST);
        let indices = buffer("mesher indices", SLOTS * MOST * 4, U::STORAGE | U::COPY_SRC);
        let vertices = buffer("mesher vertices", CELLS * 20, U::STORAGE | U::COPY_SRC);
        let read = buffer("mesher read", SLOTS * 8, U::MAP_READ | U::COPY_DST);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesher"),
            layout: &layout,
            entries: &[&cells, &slots, &table, &counts, &indices, &vertices, &flags, &becomes, &number, &blocks, &undone].iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect::<Vec<_>>(),
        });
        let levels = (1..=LEVELS)
            .map(|_| {
                let told = buffer("mesher level", 16, U::UNIFORM | U::COPY_DST);
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("mesher level"), layout: &level_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: told.as_entire_binding() }] });
                (told, bind)
            })
            .collect();
        let mut passes = vec![pipeline("scatter"), pipeline("mark")];
        passes.extend((0..CHECKS).map(|_| pipeline("check")));
        passes.extend(["used", "number_them", "join"].map(pipeline));
        Mesher { passes, cluster: pipeline("cluster"), levels, bind, cells, slots, table, counts, indices, vertices, read, waiting: VecDeque::new(), flying: Vec::new(), state: Arc::new(AtomicU8::new(0)), next: 0 }
    }

    /// Asks for the mesh of the chunk that has these cells. The ticket is what `made` will call it.
    pub fn ask(&mut self, cells: Vec<u32>, tolerance: f32) -> u32 {
        self.next += 1;
        self.waiting.push_back((self.next, cells, tolerance));
        self.next
    }

    /// The meshes of the batch that was on the card, once the card has
    /// said how many indices each has. They are to be copied from
    /// `vertices` and `indices` before `send` is called again.
    pub fn made(&mut self) -> Vec<Made> {
        if self.state.load(Ordering::Acquire) != 2 {
            return Vec::new();
        }
        let made = {
            let Ok(data) = self.read.slice(..).get_mapped_range() else { return Vec::new() };
            let counts: &[u32] = bytemuck::cast_slice(&data);
            // (A mesh with more indices than a slot has room for is cut short: said, for it shows as holes.)
            for slot in (0..self.flying.len()).filter(|&slot| counts[slot] > MOST as u32) {
                eprintln!("a chunk's mesh has {} indices, and the mesher has room for {MOST}: part of it is missing", counts[slot]);
            }
            self.flying.drain(..).enumerate().map(|(slot, (ticket, first, _))| Made { ticket, vertices: (first as u64 * 20, counts[SLOTS + slot] as u64 * 20), indices: ((slot * MOST) as u64 * 4, (counts[slot].min(MOST as u32) / 3 * 3) as u64 * 4) }).collect()
        };
        self.read.unmap();
        self.state.store(0, Ordering::Release);
        made
    }

    /// Sends the card a batch of the chunks that wait, if it has none.
    pub fn send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.state.load(Ordering::Acquire) != 0 || self.waiting.is_empty() {
            return;
        }
        let mut all: Vec<u32> = Vec::new();
        let mut slots: Vec<[u32; 2]> = Vec::new();
        while let Some((_, cells, _)) = self.waiting.front() {
            if self.flying.len() == SLOTS || (all.len() + cells.len()) / 3 > CELLS - 64 {
                break;
            }
            let (ticket, cells, tolerance) = self.waiting.pop_front().unwrap();
            let slot = self.flying.len() as u32;
            self.flying.push((ticket, all.len() as u32 / 3, cells.len() as u32 / 3));
            slots.push([all.len() as u32 / 3, tolerance.to_bits()]);
            // (Each cell says which slot it is of, in the top bits of its first number.)
            all.extend(cells.chunks_exact(3).flat_map(|c| [c[0] | slot << 26, c[1], c[2]]));
        }
        let count = all.len() / 3;
        // (The cells are gone through 64 at a time: those past the last say that they are none.)
        all.resize(count.next_multiple_of(64) * 3, u32::MAX);
        queue.write_buffer(&self.cells, 0, bytemuck::cast_slice(&all));
        queue.write_buffer(&self.slots, 0, bytemuck::cast_slice(&slots));
        for (l, (told, _)) in self.levels.iter().enumerate() {
            queue.write_buffer(told, 0, bytemuck::cast_slice(&[l as u32 + 1, self.flying.len() as u32, 0, 0]));
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mesher") });
        encoder.clear_buffer(&self.table, 0, Some((self.flying.len() * WIDE * WIDE * WIDE * 4) as u64));
        encoder.clear_buffer(&self.counts, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("mesher"), timestamp_writes: None });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.levels[0].1, &[]);
            for (n, pipeline) in self.passes.iter().enumerate() {
                pass.set_pipeline(pipeline);
                dispatch(&mut pass, count);
                // (The blocks, level by level, once the vertices that stay are known.)
                if n == 1 {
                    pass.set_pipeline(&self.cluster);
                    for (l, (_, bind)) in self.levels.iter().enumerate() {
                        let wide = blocks_of(l + 1);
                        pass.set_bind_group(1, bind, &[]);
                        dispatch(&mut pass, self.flying.len() * wide[0] * wide[1] * wide[2]);
                    }
                }
            }
        }
        encoder.copy_buffer_to_buffer(&self.counts, 0, &self.read, 0, self.counts.size());
        queue.submit([encoder.finish()]);
        self.state.store(1, Ordering::Release);
        let state = self.state.clone();
        self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release));
    }

    /// How many chunks wait for their mesh.
    pub fn waiting(&self) -> usize {
        self.waiting.len() + self.flying.len()
    }
}
