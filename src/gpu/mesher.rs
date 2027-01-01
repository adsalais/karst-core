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

/// How many chunks are made at once. (With 64, one batch a frame, a thousand chunks waited for their surface in a flight at 300 m/s, as soon as the land was made faster.)
const SLOTS: usize = 256;
/// How many cells a batch may have, all its chunks together.
const CELLS: usize = 1 << 20;
/// How many indices a cell may write: three squares, two triangles each
/// (`join` in the shader). A batch's indices follow one another, mesh
/// after mesh, in room for the most its cells can write: 72 MB. (Each
/// chunk had room of its own for 786 432 indices, 201 MB for the 64,
/// and a mesh with more was cut short.)
const INDICES_A_CELL: usize = 18;
/// How many rounds of joining there are (`pair` in the shader).
const ROUNDS: u32 = 16;
/// How many times the triangles are gone through for those that joining turned over (`check`).
const CHECKS: usize = 8;
/// The places of a slot's table: a chunk's cells and one more before them, each way.
const WIDE: usize = crate::world::rings::CHUNK as usize + 1;

/// A mesh the card has made, still in the mesher's own buffers.
pub struct MadeMesh {
    pub ticket: u32,
    /// Where its vertices and its indices are (bytes), and how many bytes of each.
    pub vertices: (u64, u64),
    pub indices: (u64, u64),
    /// Its vertices are a place only, 12 bytes each, and its indices 16 bits (`Mesh::place_only`).
    pub place_only: bool,
    /// How many indices it has.
    pub count: u32,
}

/// How many threads of a pass are sent out in a row: a pass may not be sent out more than 65 535 groups wide.
const ROW: usize = 64 << 15;

/// Sends out a pass of `threads` threads, 64 to a group.
fn dispatch(pass: &mut wgpu::ComputePass, threads: usize) {
    let groups = threads.div_ceil(64);
    pass.dispatch_workgroups(groups.min(ROW / 64) as u32, groups.div_ceil(ROW / 64) as u32, 1);
}

pub struct Mesher {
    /// The passes, in the order they are run.
    passes: Vec<wgpu::ComputePipeline>,
    /// A round of joining: its four passes.
    round: [wgpu::ComputePipeline; 4],
    bind: wgpu::BindGroup,
    /// For each round of joining, what tells its passes which it is.
    levels: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    cells: wgpu::Buffer,
    slots: wgpu::Buffer,
    table: wgpu::Buffer,
    counts: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub vertices: wgpu::Buffer,
    read: wgpu::Buffer,
    /// The chunks asked for and not yet sent: each its ticket, its cells, how far its surface may move, and whether its mesh is of places only.
    waiting: VecDeque<(u32, Vec<u32>, f32, bool)>,
    /// The batch on the card: each chunk's ticket, its first cell, and whether its mesh is of places only.
    flying: Vec<(u32, u32, bool)>,
    /// 0: no batch on the card; 1: one is; 2: its counts have come back.
    state: Arc<AtomicU8>,
    next: u32,
}

impl Mesher {
    pub fn new(device: &wgpu::Device) -> Mesher {
        // (A bit for each material: is it foliage?)
        let foliage: Vec<String> = (0..8).map(|n| format!("{}u", (0..32).fold(0u32, |bits, k| bits | (crate::world::terrain::foliage(n * 32 + k) as u32) << k))).collect();
        let source = format!("const WIDE: u32 = {WIDE}u;\nconst SLOTS: u32 = {SLOTS}u;\nconst ROW: u32 = {ROW}u;\nconst ROUNDS: u32 = {ROUNDS}u;\nconst FOLIAGE: array<u32, 8> = array<u32, 8>({});\n{}", foliage.join(", "), include_str!("../shaders/mesher.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mesher"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("mesher"), entries: &[storage(0, true), storage(1, true), storage(2, false), storage(3, false), storage(4, false), storage(5, false), storage(6, false), storage(7, false), storage(8, false), storage(9, false), storage(10, false), storage(11, false)] });
        let level_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("mesher level"), entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }] });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("mesher"), bind_group_layouts: &[Some(&layout), Some(&level_layout)], immediate_size: 0 });
        let pipeline = |entry| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&pipeline_layout), module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None });
        let buffer = |label, size: usize, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage, mapped_at_creation: false });
        use wgpu::BufferUsages as U;
        let cells = buffer("mesher cells", CELLS * 12, U::STORAGE | U::COPY_DST);
        let slots = buffer("mesher slots", SLOTS * 12, U::STORAGE | U::COPY_DST);
        let flags = buffer("mesher flags", CELLS * 4, U::STORAGE);
        let becomes = buffer("mesher becomes", CELLS * 4, U::STORAGE);
        let number = buffer("mesher number", CELLS * 4, U::STORAGE);
        let blocks = buffer("mesher best", CELLS * 4, U::STORAGE);
        let planes = buffer("mesher planes", CELLS * 48, U::STORAGE);
        // (For each run of 1024 cells, `RUN` in the shader, two numbers.)
        let sums = buffer("mesher sums", CELLS / 1024 * 8, U::STORAGE);
        let table = buffer("mesher table", SLOTS * WIDE * WIDE * WIDE * 4, U::STORAGE | U::COPY_DST);
        let counts = buffer("mesher counts", SLOTS * 8, U::STORAGE | U::COPY_SRC | U::COPY_DST);
        let indices = buffer("mesher indices", CELLS * INDICES_A_CELL * 4, U::STORAGE | U::COPY_SRC);
        let vertices = buffer("mesher vertices", CELLS * 20, U::STORAGE | U::COPY_SRC);
        let read = buffer("mesher read", SLOTS * 8, U::MAP_READ | U::COPY_DST);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesher"),
            layout: &layout,
            entries: &[&cells, &slots, &table, &counts, &indices, &vertices, &flags, &becomes, &number, &blocks, &sums, &planes].iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect::<Vec<_>>(),
        });
        let levels = (1..=ROUNDS)
            .map(|_| {
                let told = buffer("mesher level", 16, U::UNIFORM | U::COPY_DST);
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("mesher level"), layout: &level_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: told.as_entire_binding() }] });
                (told, bind)
            })
            .collect();
        let [scatter, mark, check, used, count_runs, add_runs, number_them, join, forget, propose, refuse, pair] = crate::gpu::at_once(["scatter", "mark", "check", "used", "count_runs", "add_runs", "number_them", "join", "forget", "propose", "refuse", "pair"], pipeline);
        let mut passes = vec![scatter, mark];
        passes.extend((0..CHECKS).map(|_| check.clone()));
        passes.extend([used, count_runs, add_runs, number_them, join]);
        Mesher { passes, round: [forget, propose, refuse, pair], levels, bind, cells, slots, table, counts, indices, vertices, read, waiting: VecDeque::new(), flying: Vec::new(), state: Arc::new(AtomicU8::new(0)), next: 0 }
    }

    /// Asks for the mesh of the chunk that has these cells. The ticket is what `made` will call it.
    pub fn ask(&mut self, cells: Vec<u32>, tolerance: f32, place_only: bool) -> u32 {
        self.next += 1;
        self.waiting.push_back((self.next, cells, tolerance, place_only));
        self.next
    }

    /// The meshes of the batch that was on the card, once the card has
    /// said how many indices each has. They are to be copied from
    /// `vertices` and `indices` before `send` is called again.
    pub fn made(&mut self) -> Vec<MadeMesh> {
        if self.state.load(Ordering::Acquire) != 2 {
            return Vec::new();
        }
        let made = {
            let Ok(data) = self.read.slice(..).get_mapped_range() else { return Vec::new() };
            let counts: &[u32] = bytemuck::cast_slice(&data);
            // (Each mesh's indices come after those of the slots before it.)
            let mut before = 0u64;
            self.flying.drain(..).enumerate().map(|(slot, (ticket, first, place_only))| {
                let at = before;
                before += counts[slot] as u64;
                // (A mesh of places only: three numbers a vertex of the five there is room for, and two indices in each number, the last number whole.)
                let (vertex, index) = if place_only { (12, 2) } else { (20, 4) };
                MadeMesh { ticket, vertices: (first as u64 * 20, counts[SLOTS + slot] as u64 * vertex), indices: (at * 4, (counts[slot] as u64 * index).next_multiple_of(4)), place_only, count: counts[slot] }
            }).collect()
        };
        self.read.unmap();
        self.state.store(0, Ordering::Release);
        made
    }

    /// Whether there is nothing on the card, and nothing waits.
    pub fn idle(&self) -> bool {
        self.flying.is_empty() && self.waiting.is_empty()
    }

    /// Sends the card a batch of the chunks that wait, if it has none.
    pub fn send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.state.load(Ordering::Acquire) != 0 || self.waiting.is_empty() {
            return;
        }
        let (mut all, mut count): (Vec<Vec<u32>>, usize) = (Vec::new(), 0);
        let mut slots: Vec<[u32; 3]> = Vec::new();
        while let Some((_, cells, _, _)) = self.waiting.front() {
            if self.flying.len() == SLOTS || count + cells.len() / 3 > CELLS - 64 {
                break;
            }
            let (ticket, cells, tolerance, place_only) = self.waiting.pop_front().unwrap();
            self.flying.push((ticket, count as u32, place_only));
            slots.push([count as u32, tolerance.to_bits(), place_only as u32]);
            count += cells.len() / 3;
            all.push(cells);
        }
        // (The cells are gone through 64 at a time: those past the last say that they are none.)
        all.push(vec![u32::MAX; (count.next_multiple_of(64) - count) * 3]);
        // (Each chunk's straight to where the card takes them from: put in a row first, it took 5 to 10 ms of a frame in a fast flight.)
        let bytes = count.next_multiple_of(64) as u64 * 12;
        if let Some(mut view) = std::num::NonZeroU64::new(bytes).and_then(|bytes| queue.write_buffer_with(&self.cells, 0, bytes)) {
            let mut at = 0;
            for cells in &all {
                let cells: &[u8] = bytemuck::cast_slice(cells);
                view.slice(at..at + cells.len()).copy_from_slice(cells);
                at += cells.len();
            }
        }
        queue.write_buffer(&self.slots, 0, bytemuck::cast_slice(&slots));
        for (l, (told, _)) in self.levels.iter().enumerate() {
            queue.write_buffer(told, 0, bytemuck::cast_slice(&[l as u32 + 1, self.flying.len() as u32, count as u32, 0]));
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
                // (The rounds of joining, once the vertices that stay are known.)
                if n == 1 {
                    for (_, bind) in &self.levels {
                        pass.set_bind_group(1, bind, &[]);
                        for pipeline in &self.round {
                            pass.set_pipeline(pipeline);
                            dispatch(&mut pass, count);
                        }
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
}
