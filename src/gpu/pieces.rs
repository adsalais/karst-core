//! The pieces of cut trees, on their way down or lying, and what moves as
//! the rays have it.

use super::*;
use crate::world::rings;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// The most shapes that move at once (movers.rs), and how many numbers each is told in, after as many that say how many there are.
pub const MOVERS: usize = 32;
pub(super) const MOVER: usize = 16;

/// Where a shape is, of those `Renderer::add_shape` gave numbers to: where the middle of its own frame is from the eye (cm), and how that is turned.
pub type Mover = (usize, Vec3, glam::Quat);

/// The shapes that move, on the graphics card: `MOVERS` of them told of, then their numbers.
pub(super) struct MoverShapes {
    pub(super) words: wgpu::Buffer,
    room: crate::world::stream::Space,
    /// Each one: where its numbers are, how many, and the rest of it.
    there: Vec<Option<(u32, u32, crate::gpu::movers::RayMesh)>>,
}

/// How many numbers there is room for at first: an old oak's are 747 000.
const SHAPES_ROOM: u32 = 1 << 20;
const SHAPES_FROM: u32 = ((MOVERS + 1) * MOVER) as u32;

impl MoverShapes {
    pub(super) fn new(device: &wgpu::Device) -> MoverShapes {
        MoverShapes { words: MoverShapes::of(device, SHAPES_ROOM), room: crate::world::stream::Space { free: vec![(SHAPES_FROM, SHAPES_ROOM - SHAPES_FROM)] }, there: Vec::new() }
    }

    fn of(device: &wgpu::Device, room: u32) -> wgpu::Buffer {
        buffer(device, "what moves", room as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC)
    }
}

/// What is left of a cut tree, drawn from what was baked of it (cut_trees.rs): an `Instance`, and how it is turned.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LyingThing {
    at: Instance,
    /// A quaternion.
    turn: [f32; 4],
}

/// `ring.w` of one: this, and the number its look goes by (`terrain::framed`), and `LUMBER_OUTSIDE` if only what is outside the box of `Globals.first` is drawn (`turned` in mesh.wgsl).
pub(super) const LUMBER: u32 = 64;
pub(super) const LUMBER_OUTSIDE: u32 = 32;

impl LyingThing {
    pub fn new(foot: Vec3, level: usize, turn: glam::Quat, frame: u8, outside: bool) -> LyingThing {
        let told = LUMBER + frame as u32 + if outside { LUMBER_OUTSIDE } else { 0 };
        LyingThing { at: Instance { chunk: foot.extend(rings::cell(level) as f32).to_array(), ring: [level as f32, 0.0, 1.0, told as f32] }, turn: turn.to_array() }
    }
}

/// A piece of a cut tree on its way down (falling.rs), on the graphics
/// card: of each level as far as it is a mesh (`bake::meshes_of`), its
/// wood's, its leaf cards' and its masses' vertices and indices, with
/// how many indices.
pub(super) struct Loose {
    levels: Vec<[Option<(wgpu::Buffer, wgpu::Buffer, u32)>; 3]>,
}

/// Where the columns of the world from (x0, z0) to (x1, z1) are in the
/// crowns' map, which comes round (crowns.wgsl): rectangles of it, each
/// where it begins, how wide it is and how high.
pub(super) fn over_columns([x0, z0, x1, z1]: [i32; 4]) -> Vec<(u32, u32, u32, u32)> {
    let runs = |from: i32, to: i32| -> Vec<(u32, u32)> {
        let (at, len) = (from.rem_euclid(CROWNS_N as i32) as u32, ((to - from + 1).max(0) as u32).min(CROWNS_N));
        let first = len.min(CROWNS_N - at);
        [(at, first), (0, len - first)].into_iter().filter(|run| run.1 > 0).collect()
    };
    let down = runs(z0, z1);
    runs(x0, x1).into_iter().flat_map(|(x, wide)| down.iter().map(move |&(z, high)| (x, z, wide, high)).collect::<Vec<_>>()).collect()
}

impl Renderer {
    /// Draws those of the chunks that are in view, and `screen` over them.
    /// `windows` is each ring's window, as the grid was written for it.
    ///
    /// And the trees drawn from what was baked of them, as the forest last told of them (`trees`).
    /// Puts the meshes of a piece of a cut tree on the graphics card (falling.rs): its number.
    pub fn add_loose(&mut self, meshes: &[crate::trees::bake::Meshes]) -> usize {
        let made = |label: &str, vertices: &[u8], indices: &[u32]| {
            (!indices.is_empty()).then(|| {
                let (v, i) = (buffer(&self.device, label, vertices.len() as u64, wgpu::BufferUsages::VERTEX), buffer(&self.device, label, (indices.len() * 4) as u64, wgpu::BufferUsages::INDEX));
                self.queue.write_buffer(&v, 0, vertices);
                self.queue.write_buffer(&i, 0, bytemuck::cast_slice(indices));
                (v, i, indices.len() as u32)
            })
        };
        let levels = meshes.iter().map(|m| [made("a falling piece's wood", bytemuck::cast_slice(&m.wood.0), &m.wood.1), made("a falling piece's leaf cards", bytemuck::cast_slice(&m.cards.0), &m.cards.1), made("a falling piece's masses", bytemuck::cast_slice(&m.mass.0), &m.mass.1)]).collect();
        let k = self.loose.iter().position(Option::is_none).unwrap_or(self.loose.len());
        if k == self.loose.len() {
            self.loose.push(None);
        }
        self.loose[k] = Some(Loose { levels });
        k
    }

    /// Puts the triangles of something that moves on the graphics card (movers.rs): its number, for `View::movers`.
    pub fn add_shape(&mut self, mut shape: crate::gpu::movers::RayMesh) -> usize {
        let len = shape.words.len() as u32;
        let at = loop {
            if let Some(at) = self.movers.room.take(len) {
                break at;
            }
            // (Twice the room, and what is there brought over.)
            let was = self.movers.words.size();
            let words = MoverShapes::of(&self.device, (was / 2) as u32);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&self.movers.words, 0, &words, 0, was);
            self.queue.submit([encoder.finish()]);
            self.movers.room.give((was / 4) as u32, (was / 4) as u32);
            self.movers.words = words;
            self.bind = world(&self.device, &self.layout, &self.globals, &self.nodes, &self.grid, &self.movers.words);
        };
        self.queue.write_buffer(&self.movers.words, at as u64 * 4, bytemuck::cast_slice(&shape.words));
        shape.words = Vec::new();
        let there = &mut self.movers.there;
        let k = there.iter().position(Option::is_none).unwrap_or(there.len());
        if k == there.len() {
            there.push(None);
        }
        there[k] = Some((at, len, shape));
        k
    }

    /// Takes them off again.
    pub fn free_shape(&mut self, k: usize) {
        if let Some((at, len, _)) = self.movers.there[k].take() {
            self.movers.room.give(at, len);
        }
    }

    /// Tells the rays where what moves is.
    pub(super) fn tell_movers(&self, shown: &[Mover]) {
        let mut told = vec![0u32; MOVER];
        for (shape, at, turn) in shown.iter().filter_map(|&(k, at, turn)| Some((self.movers.there.get(k)?.as_ref()?, at, turn))).take(MOVERS) {
            let ((from, _, shape), m) = (shape, glam::Mat3::from_quat(turn));
            for (row, last) in [(m.x_axis, shape.leaf as u32), (m.y_axis, *from), (m.z_axis, shape.boxes), (at, 0)] {
                told.extend(row.to_array().map(f32::to_bits));
                told.push(last);
            }
        }
        told[0] = (told.len() / MOVER - 1) as u32;
        self.queue.write_buffer(&self.movers.words, 0, bytemuck::cast_slice(&told));
    }

    /// Takes them off again.
    pub fn free_loose(&mut self, k: usize) {
        self.loose[k] = None;
    }

    /// Draws what is left of the cut trees: the wood of all of them, then their leaf cards, then their masses.
    pub(super) fn draw_lumber<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, shown: &[(usize, LyingThing)]) {
        if shown.is_empty() {
            return;
        }
        pass.set_vertex_buffer(1, self.lumber_instances.slice(..));
        for (part, pipeline) in self.pipelines.lumber.iter().enumerate() {
            pass.set_pipeline(pipeline);
            for (i, (k, _)) in (0..).zip(shown) {
                let Some((vertices, indices, count)) = self.loose.get(*k).and_then(|loose| loose.as_ref()?.levels.first()?[part].as_ref()) else { continue };
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, i..i + 1);
            }
        }
    }

    /// How many triangles they are, and how many bytes of meshes there are of cut trees on the graphics card.
    pub fn lumber(&self, shown: &[(usize, LyingThing)]) -> (u64, u64) {
        let parts = |loose: &Loose| loose.levels.iter().flatten().flatten().fold((0, 0), |(n, bytes), (v, i, count)| (n + *count as u64 / 3, bytes + v.size() + i.size()));
        let drawn = shown.iter().filter_map(|(k, _)| self.loose.get(*k)?.as_ref()).map(|loose| parts(loose).0).sum();
        (drawn, self.loose.iter().flatten().map(|loose| parts(loose).1).sum())
    }

    /// Draws the pieces on their way down, as the baked trees are drawn (`choose`), each turned by its pose.
    pub(super) fn draw_loose<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, shown: &[(usize, usize, Instance)]) {
        let instances: Vec<Instance> = shown.iter().take(BODIES).map(|&(_, _, instance)| instance).collect();
        self.queue.write_buffer(&self.loose_instances, 0, bytemuck::cast_slice(&instances));
        for (i, &(k, level, _)) in shown.iter().take(BODIES).enumerate() {
            let Some(Some(loose)) = self.loose.get(k) else { continue };
            let Some(meshes) = loose.levels.get(level.saturating_sub(1)).or(loose.levels.last()) else { continue };
            pass.set_vertex_buffer(1, self.loose_instances.slice((i * size_of::<Instance>()) as u64..((i + 1) * size_of::<Instance>()) as u64));
            for (mesh, pipeline) in meshes.iter().zip(&self.pipelines.loose) {
                if let Some((vertices, indices, count)) = mesh {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, 0..1);
                }
            }
        }
    }
}
