//! A frame: what is drawn in it, pass after pass, and how long each took.

use super::*;
use crate::ui::hud::{Hud, Screen};
use crate::world::rings::{self, RINGS};
use crate::world::water::{PATCH, UNEVEN};
use glam::{IVec3, Mat4, Vec2, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The shaders' clock starts again from 0 after this many seconds: it is
/// a 32-bit number there, and one that only grew would tell the frames
/// apart less and less well (after 36 hours at 144 frames a second, not
/// at all: the game's own clock, which was such a number too, stopped).
/// At most 4096, it is known to 0.5 ms. (A whole number of the
/// meteors' slots, for sky.wgsl.)
pub(super) const CLOCK_TURN: f64 = 4096.0;

/// What is measured of a frame: the mesh pass, the light pass (or the voxel view), the display pass, the passes that choose the trees
/// (tree_culling.rs), what finds the water (its waves and torrents too), and the water's surface.
pub(super) const MEASURES: usize = 6;

/// Measures how long the graphics card spends in each pass, where it can.
pub(super) struct Timer {
    pub(super) set: wgpu::QuerySet,
    pub(super) resolve: wgpu::Buffer,
    pub(super) read: wgpu::Buffer,
    /// 0: idle, 1: waiting for the times to come back, 2: they are back.
    pub(super) state: Arc<AtomicU8>,
    pub(super) ns_per_tick: f32,
    /// Milliseconds.
    pub(super) ms: [f32; MEASURES],
}

/// A chunk left out at first as hidden: what the shader is told of it, its mesh, and its box from the eye.
type Late<'a> = (Instance, &'a ChunkMesh, [[f32; 4]; 2]);

/// Draws of one pipeline from one slab, next to one another among `ChunkDraws::args`.
struct Run {
    /// 0: surfaces, 1: surfaces of places only, 2: leaf cards.
    order: usize,
    pub(super) slab: usize,
    pub(super) first: u32,
    count: u32,
}

/// The chunks' draws: of each pipeline and slab, all in one call,
/// nearest first. The surfaces first, then the places only, then
/// the leaf cards, whose pixels are dear: those behind a surface
/// are thrown out by its depth. (A call a chunk, flying over a
/// wood: 0.38 ms a frame of wgpu's encoding of the passes and 0.37
/// in the driver, for 0.20 and 0.30.)
struct ChunkDraws {
    /// `DrawIndexedIndirectArgs`; the last is the chunk's instance.
    args: Vec<[u32; 5]>,
    /// Of each, its chunk's box.
    boxes: Vec<[[f32; 4]; 2]>,
    runs: Vec<Run>,
}

impl ChunkDraws {
    /// Of each chunk: its instance, its mesh and its box. `instances`: how many of it are drawn.
    fn of<'a>(chunks: impl Iterator<Item = (usize, &'a ChunkMesh, [[f32; 4]; 2])>, instances: u32) -> ChunkDraws {
        let mut parts: Vec<(usize, usize, [u32; 5], [[f32; 4]; 2])> = Vec::new();
        for (i, mesh, bounds) in chunks {
            for (which, part) in mesh.parts.iter().enumerate().filter_map(|(which, part)| Some((which, part.as_ref()?))) {
                let (first_vertex, first_index) = part.firsts();
                let order = if which == 0 { 2 } else if part.place_only { 1 } else { 0 };
                parts.push((order, part.slab, [part.indices, instances, first_index, first_vertex as u32, i as u32], bounds));
            }
        }
        parts.sort_by_key(|&(order, slab, _, _)| (order, slab));
        let mut runs: Vec<Run> = Vec::new();
        for (k, &(order, slab, _, _)) in parts.iter().enumerate() {
            match runs.last_mut() {
                Some(run) if (run.order, run.slab) == (order, slab) => run.count += 1,
                _ => runs.push(Run { order, slab, first: k as u32, count: 1 }),
            }
        }
        ChunkDraws { args: parts.iter().map(|part| part.2).collect(), boxes: parts.iter().map(|part| part.3).collect(), runs }
    }
}

/// Where a pass writes the time it begins and the time it ends, among the timer's (two for each of `MEASURES`).
fn timestamps<'a>(timer: &'a Option<Timer>, begins: Option<u32>, ends: Option<u32>) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
    timer.as_ref().filter(|_| begins.is_some() || ends.is_some()).map(|t| wgpu::RenderPassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: begins, end_of_pass_write_index: ends })
}

/// A pass that draws over the whole of `views` (one triangle: the caller sets what it reads and draws it).
pub(super) fn over<'a>(encoder: &'a mut wgpu::CommandEncoder, label: &str, views: &[&wgpu::TextureView], timer: &Option<Timer>, begins: Option<u32>, ends: Option<u32>) -> wgpu::RenderPass<'a> {
    let attachments: Vec<_> = views.iter().map(|&view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })).collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &attachments, depth_stencil_attachment: None, timestamp_writes: timestamps(timer, begins, ends), occlusion_query_set: None, multiview_mask: None })
}

impl Renderer {
    /// The frame's squares of trees (`Chooser::frame`).
    pub fn trees(&mut self, told: crate::gpu::tree_culling::CullFrame, jobs: &[crate::gpu::tree_culling::SquareJob], squares: &[(u32, u32)], forest_frame: u64) {
        self.choose.frame(&self.device, &self.queue, told, jobs, squares, forest_frame);
    }

    /// How long the graphics card spent in the mesh pass, the light pass
    /// (or the voxel view) and the display pass of the frame last measured
    /// (ms), if it can tell.
    pub fn pass_ms(&self) -> Option<[f32; MEASURES]> {
        self.timer.as_ref().map(|t| t.ms)
    }

    /// Takes in the pass times of an earlier frame, if they have come back.
    fn collect_times(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        let Some(t) = &mut self.timer else { return };
        if t.state.load(Ordering::Acquire) != 2 {
            return;
        }
        if let Ok(data) = t.read.slice(..).get_mapped_range() {
            let ticks: &[u64] = bytemuck::cast_slice(&data);
            t.ms = std::array::from_fn(|k| ticks[k * 2 + 1].saturating_sub(ticks[k * 2]) as f32 * t.ns_per_tick / 1e6);
        }
        t.read.unmap();
        t.state.store(0, Ordering::Release);
    }

    pub fn render(&mut self, view: &View, windows: &[IVec3; RINGS], draws: &[Vec<Draw>], screen: &Screen) -> Drawn {
        if SHADOWS[view.shadows].1 != self.rays_apart {
            self.rays_apart = SHADOWS[view.shadows].1;
            self.target_anew();
        }
        let told: Vec<LyingThing> = view.lumber.iter().map(|l| l.1).collect();
        enough(&self.device, &mut self.lumber_instances, "what lies", (told.len() * size_of::<LyingThing>()) as u64, wgpu::BufferUsages::VERTEX);
        self.queue.write_buffer(&self.lumber_instances, 0, bytemuck::cast_slice(&told));
        self.send();
        self.collect_times();
        self.mesh_step();
        self.frame += 1;
        // (Before anything is said of this frame: where the window gives
        // no picture to draw in, nothing is drawn, and the next frame
        // must not be blended from a view that never was.)
        let Ok(frame) = self.target.next(&self.device) else { return Drawn::default() };
        // (Not while the world loads: the picture then changes under a
        // camera that stands, and what was kept of it stayed for seconds.)
        let blended = view.taa && !view.voxels && !view.steps && screen.loading.as_ref().is_none_or(|l| l.ready);
        self.tell(view, windows, screen, blended);
        if let Some(grid) = self.reduce.collect() {
            self.occluders = Some(grid);
        }
        let (seen, late, drawn) = self.chunks_seen(view, draws);
        let (chunks, late_chunks) = self.tell_chunks(&seen, &late);

        self.queue.write_buffer(&self.hud, 0, bytemuck::bytes_of(&Hud::new([self.width, self.height], self.target.takes_encoded(), screen)));
        let shown = self.target.shown(&frame);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if !view.voxels {
            // (The trees hidden behind what the last frame saw are left out, then tested again against this one's: `Chooser::encode_late`.)
            let hidden = self.reduce.on_the_card(view.eye).filter(|_| view.occlusion);
            self.choose.encode(&self.device, &self.queue, &mut encoder, self.timer.as_ref().map(|t| &t.set), hidden);
        }
        let late = !view.voxels && (self.choose.late() || !late_chunks.args.is_empty());
        self.draw_seen(&mut encoder, view, &chunks, !late);
        if view.occlusion && !view.voxels {
            let right = view.forward.cross(view.up).normalize();
            let half = (view.fov_y * 0.5).tan();
            self.reduce.encode(&mut encoder, &self.queue, crate::gpu::occlusion::Seen { pos: view.eye, fwd: view.forward, right, up: right.cross(view.forward), tan_x: half * self.aspect(), tan_y: half });
        }
        if late && let Some((_, hidden)) = self.reduce.on_the_card(view.eye) {
            self.draw_late(&mut encoder, view, &late_chunks, hidden);
        }
        self.draw_maps(&mut encoder, view);
        let watery = !view.voxels && self.see_water(&mut encoder, view);
        if self.sends_first(view) {
            self.send_first(&mut encoder);
        }
        self.draw_light(&mut encoder, view, watery);
        self.draw_last(&mut encoder, view, screen, blended, &shown);
        // Ask for this frame's pass times, unless an earlier request is still on its way back.
        let timed = self.timer.as_ref().filter(|t| t.state.load(Ordering::Acquire) == 0);
        if let Some(t) = timed {
            encoder.resolve_query_set(&t.set, 0..2 * MEASURES as u32, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16 * MEASURES as u64);
        }
        self.queue.submit([encoder.finish()]);
        self.reduce.submitted();
        self.choose.sent();
        if let Some(ocean) = &self.ocean {
            ocean.submitted();
        }
        if let Some(t) = timed {
            t.state.store(1, Ordering::Release);
            let state = t.state.clone();
            t.read.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release));
        }
        if let Some(frame) = frame {
            self.queue.present(frame);
        }
        drawn
    }

    /// How many times wider than high the picture is.
    fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    /// Whether the sun's rays are sent by a pass before the light pass, for some of the pixels (first.wgsl).
    fn sends_first(&self, view: &View) -> bool {
        !view.voxels && self.rays_apart != [1, 1]
    }

    /// Whether the chunks are drawn a call each: without the first of an indirect draw's instances.
    fn a_call_each(&self) -> bool {
        self.lacks.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
    }

    /// The pipelines of the trees' wood, leaf cards and masses.
    fn trees_drawn(&self) -> [&wgpu::RenderPipeline; 3] {
        match &self.pipelines.pulled {
            Some([wood, cards, masses]) => [wood, cards, masses],
            None => [&self.pipelines.wood, &self.pipelines.cards, &self.pipelines.chunks],
        }
    }

    /// Tells the shaders of this frame's view, and what they need of the last one's. `blended`: whether the frame is blended with those before.
    fn tell(&mut self, view: &View, windows: &[IVec3; RINGS], screen: &Screen, blended: bool) {
        let aspect = self.width as f32 / self.height as f32;
        let proj = Mat4::perspective_infinite_reverse_rh(view.fov_y, aspect, 5.0);
        // (From the camera: positions are sent as distances from it, so that they stay exact far from the world's origin.)
        let unshifted = proj * Mat4::look_to_rh(Vec3::ZERO, view.forward, view.up);
        // Each frame is drawn a different part of a pixel aside, by a
        // sequence that covers the pixel evenly (Halton, bases 2 and 3),
        // and the frames are blended (taa.wgsl). In the picture's own
        // measure, -1 to 1 across it.
        let halton = |mut n: u32, base: u32| {
            let (mut f, mut r) = (1.0f32, 0.0f32);
            while n > 0 {
                f /= base as f32;
                r += f * (n % base) as f32;
                n /= base;
            }
            r
        };
        let k = self.frame % 1024 + 1;
        let shift = if blended { Vec2::new((halton(k, 2) - 0.5) * 2.0 / self.width as f32, (halton(k, 3) - 0.5) * 2.0 / self.height as f32) } else { Vec2::ZERO };
        let view_proj = Mat4::from_translation(shift.extend(0.0)) * unshifted;
        // Where the eye is in each ring's window, in the ring's cells, and how far the ring reaches (cm).
        let eye_in_window = std::array::from_fn(|l| {
            let first = windows[l].as_dvec3() * rings::chunk_size(l) as f64;
            ((view.eye - first) / rings::cell(l) as f64).as_vec3().extend(rings::reach_cm(l) as f32).to_array()
        });
        // (For the passes that send a ray through each pixel.)
        let half = (view.fov_y * 0.5).tan();
        let right = view.forward.cross(view.up) * half * aspect;
        self.rays_layer = 1 - self.rays_layer;
        // Where each piece on its way down was in the frame before.
        let (eye_then, frames_then) = self.frames_before.unwrap_or((view.eye, [PieceFrame::default(); BODIES]));
        let came = (view.eye - eye_then).as_vec3();
        let was = std::array::from_fn(|b| view.frames[b].from_before(&frames_then[b], came).to_cols_array_2d());
        self.frames_before = Some((view.eye, std::array::from_fn(|b| view.frames[b])));
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            sun: view.sun.extend(0.0).to_array(),
            eye_in_window,
            crown: std::array::from_fn(|l| crown(l, &rings::reach_cm)),
            window: windows.map(|w| w.extend(rings::window_width()).to_array()),
            forward: view.forward.extend(shift.x).to_array(),
            right: right.extend(shift.y).to_array(),
            up: (view.up * half).extend(2.0 * half / self.height as f32).to_array(),
            light: view.light,
            clock: [(view.seconds % CLOCK_TURN) as f32, view.month, view.above_lake, view.ground.unwrap_or(0) as f32],
            sky: view.sky,
            wx: view.wx,
            snow: view.snow,
            // (At once while the world loads: the picture is not yet the view.)
            meter: [view.exposure as u32 as f32, screen.loading.as_ref().is_some_and(|l| !l.ready) as u32 as f32, view.steps as u32 as f32, 0.0],
            rays: [self.rays_apart[0] as i32, self.rays_apart[1] as i32, self.rays_layer as i32, 0],
            before: self.rays_before.map_or(Mat4::IDENTITY, |(then, _)| then).to_cols_array_2d(),
            moved: self.rays_before.map_or([0.0; 4], |(_, eye)| (view.eye - eye).as_vec3().extend(1.0).to_array()),
            frames: view.frames,
            first: view.first,
            was,
            dived: { let from = (view.streams.origin - view.eye).as_vec3(); [view.dived.unwrap_or(0.0), from.x, from.y, from.z] },
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        self.rays_before = self.sends_first(view).then_some((view_proj, view.eye));
        // For the blend: where this frame's picture lies against the last one's.
        let state = match self.before {
            None => 0.0,
            Some((_, eye, forward, up)) if eye == view.eye && forward == view.forward && up == view.up => 2.0,
            Some(_) => 1.0,
        };
        let (before, eye_before) = self.before.map_or((unshifted, view.eye), |(m, eye, _, _)| (m, eye));
        let told = Taa {
            now: unshifted.to_cols_array_2d(),
            before: before.to_cols_array_2d(),
            moved: (view.eye - eye_before).as_vec3().extend(state).to_array(),
            forward: view.forward.extend(self.blended as f32).to_array(),
            right: right.extend(0.0).to_array(),
            up: (view.up * half).extend(0.0).to_array(),
            moving: view.moving,
            sun: view.sun.extend(view.moving.iter().any(|m| m[3] > 0.0) as u32 as f32).to_array(),
            was,
        };
        self.blended = if blended && self.before.is_some() { self.blended + 1 } else { blended as u32 };
        self.queue.write_buffer(&self.taa_told, 0, bytemuck::bytes_of(&told));
        self.tell_movers(&view.movers);
        self.before = blended.then_some((unshifted, view.eye, view.forward, view.up));
    }

    /// The chunks in the view, each how far it is, and those that are but were hidden from an earlier frame (`draw_late`).
    fn chunks_seen<'a>(&self, view: &View, draws: &'a [Vec<Draw>]) -> (Vec<(f32, Instance, &'a ChunkMesh)>, Vec<Late<'a>>, Drawn) {
        let (sin, cos) = widest(view.fov_y, self.aspect()).sin_cos();
        let (mut seen, mut late, mut drawn) = (Vec::new(), Vec::new(), Drawn::default());
        let occluders = self.occluders.as_ref().filter(|_| view.occlusion);
        for d in draws.iter().flatten().filter(|_| !view.voxels) {
            let size = rings::chunk_size(d.ring) as f32;
            let corner = (d.chunk.as_dvec3() * size as f64 - view.eye).as_vec3();
            // (Round the chunk, a ball: out of view if all of it is further from the way the camera looks than the picture's corner.)
            // (And for foliage what its leaf cards stand out of the chunk, at most.)
            // That is, if it is all outside the cone the picture is of:
            // its centre further than its radius from the cone, or from
            // the cone's tip where that is the nearest of it. (Worked
            // out without the angles, an arc cosine and an arc sine for
            // each chunk: 0.07 ms a frame flying over a wood.)
            let (centre, radius) = (corner + size * 0.5, size * 0.87 + if d.mesh.leaves { crate::trees::CARD_OUT } else { 0.0 });
            let (far, along) = (centre.length(), centre.dot(view.forward));
            let aside = (far * far - along * along).max(0.0).sqrt();
            let from_cone = if along * cos + aside * sin <= 0.0 { far } else { aside * cos - along * sin };
            if from_cone > radius {
                continue;
            }
            // (Not what is hidden behind nearer things: its box, with what its leaf cards stand out of it. Tested
            // again against this frame's grid, and drawn after the rest where that does not hide it: `late`.)
            let (lo, out) = (d.chunk.as_dvec3() * size as f64, if d.mesh.leaves { crate::trees::CARD_OUT as f64 } else { 0.0 });
            let instance = Instance { chunk: corner.extend(rings::cell(d.ring) as f32).to_array(), ring: [d.ring as f32, d.under as u8 as f32, d.mesh.wider.max(1) as f32, 0.0] };
            if occluders.is_some_and(|o| o.hides(lo - out, lo + size as f64 + out, view.eye)) {
                drawn.hidden += 1;
                let (low, high) = ((lo - out - view.eye).as_vec3(), (lo + size as f64 + out - view.eye).as_vec3());
                late.push((instance, &d.mesh, [low.extend(0.0).to_array(), high.extend(0.0).to_array()]));
                continue;
            }
            seen.push((far, instance, &d.mesh));
            drawn.chunks += 1;
            drawn.triangles += d.mesh.indices() as usize / 3;
        }
        // The nearest first: what is drawn behind something already drawn
        // is thrown out by its depth before its pixels are worked out,
        // and a leaf card's pixels are dear (the leaves' shapes, in
        // mesh.wgsl). In no order, with 100 trees round the start, the
        // mesh pass was 6.8 ms; it is 3.85.
        seen.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        (seen, late, drawn)
    }

    /// Tells the graphics card of the chunks to draw, those seen and those left out at first, and gives the draws of each.
    fn tell_chunks(&mut self, seen: &[(f32, Instance, &ChunkMesh)], late: &[Late]) -> (ChunkDraws, ChunkDraws) {
        // (Those left out at first after the others.)
        let instances: Vec<Instance> = seen.iter().map(|s| s.1).chain(late.iter().map(|l| l.0)).collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        enough(&self.device, &mut self.instances, "instances", bytes.len() as u64, wgpu::BufferUsages::VERTEX);
        self.queue.write_buffer(&self.instances, 0, bytes);
        let chunks = ChunkDraws::of(seen.iter().enumerate().map(|(i, s)| (i, s.2, [[0.0; 4]; 2])), 1);
        if !self.a_call_each() {
            let bytes: &[u8] = bytemuck::cast_slice(&chunks.args);
            enough(&self.device, &mut self.chunk_draws, "chunk draws", bytes.len() as u64, wgpu::BufferUsages::INDIRECT);
            self.queue.write_buffer(&self.chunk_draws, 0, bytes);
        }
        // Those left out at first: their draws with no instance, given theirs on the graphics card where this frame's grid does not
        // hide them. (Without the first of an indirect draw's instances, a draw at a time, its chunk the start of the instances.)
        let late_chunks = ChunkDraws::of(late.iter().enumerate().map(|(j, &(_, mesh, bounds))| (seen.len() + j, mesh, bounds)), 0);
        if !late_chunks.args.is_empty() {
            let mut args = late_chunks.args.clone();
            if self.a_call_each() {
                args.iter_mut().for_each(|args| args[4] = 0);
            }
            let (bytes, boxes): (&[u8], &[u8]) = (bytemuck::cast_slice(&args), bytemuck::cast_slice(&late_chunks.boxes));
            // (Each by its own size: rounded up apart, one may have room where the other has not.)
            enough(&self.device, &mut self.late_draws, "chunk draws, late", bytes.len() as u64, wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::STORAGE);
            enough(&self.device, &mut self.late_boxes, "chunks' boxes, late", boxes.len() as u64, wgpu::BufferUsages::STORAGE);
            self.queue.write_buffer(&self.late_draws, 0, bytes);
            self.queue.write_buffer(&self.late_boxes, 0, boxes);
        }
        (chunks, late_chunks)
    }

    /// The pipeline and the buffers of a run of chunks' draws.
    fn set_run(&self, pass: &mut wgpu::RenderPass, run: &Run) {
        pass.set_pipeline([&self.pipelines.chunks, &self.pipelines.place, &self.pipelines.cards][run.order]);
        let slab = &self.slabs[run.slab].0;
        pass.set_vertex_buffer(0, slab.slice(..));
        pass.set_index_buffer(slab.slice(..), if run.order == 1 { wgpu::IndexFormat::Uint16 } else { wgpu::IndexFormat::Uint32 });
    }

    /// The mesh pass: what is seen in each pixel. `ends`: whether it is the last of it (`draw_late`), and the pass timer's end.
    fn draw_seen(&self, encoder: &mut wgpu::CommandEncoder, view: &View, chunks: &ChunkDraws, ends: bool) {
        // (Cleared to nothing: the sky.)
        let cleared = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh"),
            color_attachments: &[cleared(&self.targets.place), cleared(&self.targets.facing)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.targets.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: timestamps(&self.timer, Some(0), ends.then_some(1)),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for run in &chunks.runs {
            self.set_run(&mut pass, run);
            let draws = run.first as usize..(run.first + run.count) as usize;
            if self.a_call_each() {
                // (Without the first of an indirect draw's instances, an indirect draw cannot say which chunk it is.)
                for draw in &chunks.args[draws] {
                    pass.draw_indexed(draw[2]..draw[2] + draw[0], draw[3] as i32, draw[4]..draw[4] + 1);
                }
            } else {
                pass.multi_draw_indexed_indirect(&self.chunk_draws, run.first as u64 * 20, run.count);
            }
        }
        // The baked trees: as meshes, of all their levels the wood, then the leaf cards, then the masses; and those far off, each a square with its picture.
        if !view.voxels {
            // (Before the trees: a crown that lies near the camera hides most of what is behind it.)
            self.draw_lumber(&mut pass, &view.lumber);
            self.choose.draw(&mut pass, self.trees_drawn(), &self.pipelines.far, self.far_bind.as_ref(), false);
            self.draw_loose(&mut pass, &view.loose);
        }
    }

    /// The chunks and the trees left out as hidden behind what an earlier frame saw, that this one has not hidden: drawn after the rest.
    fn draw_late(&mut self, encoder: &mut wgpu::CommandEncoder, view: &View, chunks: &ChunkDraws, hidden: crate::gpu::tree_culling::Hidden) {
        self.reduce.again(&self.device, &self.queue, encoder, view.eye, &self.late_boxes, &self.late_draws, chunks.args.len() as u32);
        self.choose.encode_late(&self.device, &self.queue, encoder, hidden);
        let kept = |view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh, the trees hidden no more"),
            color_attachments: &[kept(&self.targets.place), kept(&self.targets.facing)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.targets.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: timestamps(&self.timer, None, Some(1)),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        for run in &chunks.runs {
            self.set_run(&mut pass, run);
            if self.a_call_each() {
                for d in run.first..run.first + run.count {
                    pass.set_vertex_buffer(1, self.instances.slice(chunks.args[d as usize][4] as u64 * size_of::<Instance>() as u64..));
                    pass.draw_indexed_indirect(&self.late_draws, d as u64 * 20);
                }
            } else {
                pass.multi_draw_indexed_indirect(&self.late_draws, run.first as u64 * 20, run.count);
            }
        }
        self.choose.draw(&mut pass, self.trees_drawn(), &self.pipelines.far, None, true);
    }

    /// A band of each map of the ground is made again; the rest is kept. (crowns.wgsl, cover.wgsl.)
    fn draw_maps(&mut self, encoder: &mut wgpu::CommandEncoder, view: &View) {
        let beneath: Vec<[i32; 4]> = view.moving.iter().filter(|m| m[3] > 0.0).map(|&[x, _, z, far]| {
            let column = |eye: f64, at: f32| ((eye + at as f64) / (1 << CROWNS_SHIFT) as f64).floor() as i32;
            [column(view.eye.x, x - far), column(view.eye.z, z - far), column(view.eye.x, x + far), column(view.eye.z, z + far)]
        }).collect();
        if !view.voxels {
            for (label, maps, pipeline, wide, high, rows) in [("crowns", &[&self.maps.crowns, &self.maps.sky][..], &self.pipelines.crowns, CROWNS_N, CROWNS_N, CROWNS_ROWS), ("cover", &[&self.maps.cover][..], &self.pipelines.cover, 2 * COVER_N, COVER_N, COVER_ROWS)] {
                let kept: Vec<_> = maps.iter().map(|&view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })).collect();
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some(label), color_attachments: &kept, depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
                pass.set_scissor_rect(0, self.frame * rows % high, wide, rows);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.draw(0..3, 0..1);
                // (And the columns that something moves over, or did in the last frame: all of them, or a tree that has come to
                // rest would darken what is under it over the second a round of the bands takes.)
                if label == "crowns" {
                    for (x, z, wide, high) in beneath.iter().chain(&self.moved_over).flat_map(|&columns| over_columns(columns)) {
                        pass.set_scissor_rect(x, z, wide, high);
                        pass.draw(0..3, 0..1);
                    }
                }
            }
        }
        self.moved_over = beneath;
    }

    /// Finds how far the water's surface is in each pixel (water_seen.wgsl), after all else the mesh pass drew. Is there any water?
    fn see_water(&mut self, encoder: &mut wgpu::CommandEncoder, view: &View) -> bool {
        let Some((seen, _, [river, uneven], _)) = &self.pipelines.water else { return false };
        let pieces: Vec<[f32; 5]> = view.water.iter().map(|p| {
            let [x, z] = [p.corner[0] as f64 - view.eye.x, p.corner[1] as f64 - view.eye.z].map(|v| v as f32);
            [x, (p.level as f64 - view.eye.y) as f32, z, p.wide[0] as f32, p.wide[1] as f32]
        }).collect();
        let bytes: &[u8] = bytemuck::cast_slice(&pieces);
        enough(&self.device, &mut self.water_pieces, "water", bytes.len() as u64, wgpu::BufferUsages::VERTEX);
        self.queue.write_buffer(&self.water_pieces, 0, bytes);
        let streams = &view.streams;
        if self.rivers_of.as_ref().is_none_or(|of| !std::sync::Arc::ptr_eq(of, streams)) {
            let told: [&[u8]; 2] = [bytemuck::cast_slice(&streams.corners), bytemuck::cast_slice(&streams.sprays)];
            for (buffer, bytes) in self.river_pieces.iter_mut().zip(told) {
                enough(&self.device, buffer, "rivers", bytes.len() as u64, wgpu::BufferUsages::VERTEX);
                self.queue.write_buffer(buffer, 0, bytes);
            }
            // (Two triangles to each four corners.)
            let pieces = streams.corners.len() as u32 / 4;
            if self.river_indices.size() < pieces as u64 * 24 {
                let indices: Vec<u32> = (0..pieces + pieces / 4).flat_map(|k| [0, 1, 2, 2, 1, 3].map(|c| 4 * k + c)).collect();
                enough(&self.device, &mut self.river_indices, "river pieces", indices.len() as u64 * 4, wgpu::BufferUsages::INDEX);
                self.queue.write_buffer(&self.river_indices, 0, bytemuck::cast_slice(&indices));
            }
            self.rivers_of = Some(streams.clone());
        }
        // The waves. (Timed with the pass after it: it begins the measure, that ends it.)
        let half = (view.fov_y * 0.5).tan();
        let ways = (view.forward, view.forward.cross(view.up) * half * self.aspect(), view.up * half);
        // (Only where there is open water as near as they are drawn, or the time they took was for nothing.)
        let eye = [view.eye.x, view.eye.z];
        let open = view.water.iter().any(|p| {
            let off = [0, 1].map(|a| (p.corner[a] as f64 - eye[a]).max(eye[a] - (p.corner[a] + p.wide[a]) as f64).max(0.0));
            off[0].hypot(off[1]) < ocean::FAR as f64
        });
        let timer = self.timer.as_ref().map(|t| wgpu::ComputePassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: Some(8), end_of_pass_write_index: None });
        let waves = self.ocean.as_ref().is_some_and(|ocean| open || !ocean.made());
        if let Some(ocean) = self.ocean.as_mut().filter(|_| waves) {
            ocean.make(&self.queue, encoder, &view.sea, &view.shores, view.eye, view.above_lake, ways, (view.seconds, (view.seconds % CLOCK_TURN) as f32), timer);
        }
        // The pieces near the eye are cut finer, for the waves to have a shape: those are left out of the rest, that is drawn as it is.
        let eye = [view.eye.x - streams.origin.x, view.eye.z - streams.origin.z].map(|v| v as f32);
        let near: Vec<[u32; 2]> = streams.patches.iter().filter(|(_, at)| {
            let off = [0, 1].map(|a| ((at[a] - eye[a]).abs() - 0.6 * PATCH).max(0.0));
            off[0].hypot(off[1]) < UNEVEN
        }).map(|p| p.0).collect();
        // (Timed with that pass too, unless the waves have begun it: for long it was not, and nothing told what it takes.)
        let runs = self.torrent.is_some() && !near.is_empty();
        if let Some(torrent) = &mut self.torrent {
            torrent.make(&self.queue, encoder, &self.bind, &self.river_pieces[0], &self.river_indices, &near, view.eye, (view.seconds, (view.seconds % CLOCK_TURN) as f32), timestamps(&self.timer, (!waves).then_some(8), None));
        }
        // (With none too: the picture before had some.)
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("water seen"),
            color_attachments: &[&self.targets.water, &self.targets.flow].map(|view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.targets.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard }), stencil_ops: None }),
            timestamp_writes: timestamps(&self.timer, (!waves && !runs).then_some(8), Some(9)),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if !pieces.is_empty() {
            pass.set_pipeline(seen);
            pass.set_bind_group(0, &self.bind, &[]);
            if let Some(ocean) = &self.ocean {
                pass.set_bind_group(1, ocean.given(), &[]);
            }
            pass.set_vertex_buffer(0, self.water_pieces.slice(..));
            pass.draw(0..4, 0..pieces.len() as u32);
            if let (Some(net), Some(ocean)) = (&self.pipelines.sea_net, &self.ocean) {
                pass.set_pipeline(net);
                pass.set_vertex_buffer(0, ocean.tiles.slice(..));
                pass.set_index_buffer(ocean.net.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..6 * ocean::NET * ocean::NET, 0, 0..ocean.count);
            }
        }
        if !streams.corners.is_empty() {
            pass.set_bind_group(0, &self.bind, &[]);
            if let Some(torrent) = &self.torrent {
                pass.set_bind_group(1, &torrent.seen, &[]);
            }
            pass.set_vertex_buffer(0, self.river_pieces[0].slice(..));
            pass.set_index_buffer(self.river_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_pipeline(river);
            let mut from = 0;
            for [start, end] in near.iter().copied().chain([[streams.corners.len() as u32 / 4; 2]]) {
                if start > from {
                    pass.draw_indexed(6 * from..6 * start, 0, 0..1);
                }
                from = end;
            }
            if !near.is_empty() {
                pass.set_pipeline(uneven);
                pass.set_index_buffer(self.river_grid.slice(..), wgpu::IndexFormat::Uint16);
                for [start, end] in near {
                    pass.draw_indexed(0..GRID_INDICES, 0, start..end);
                }
            }
        }
        !pieces.is_empty() || !streams.corners.is_empty() || view.dived.is_some()
    }

    /// The rays toward the sun that are sent for some of the pixels (first.wgsl).
    fn send_first(&self, encoder: &mut wgpu::CommandEncoder) {
        // (Timed with the light pass: it begins the measure, the light pass ends it.)
        let timestamp_writes = self.timer.as_ref().map(|t| wgpu::ComputePassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: Some(2), end_of_pass_write_index: None });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("first"), timestamp_writes });
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_bind_group(1, &self.targets.first_binds[self.rays_layer], &[]);
        pass.set_pipeline(&self.pipelines.first_rays);
        let [wide, high] = self.targets.first_size;
        pass.dispatch_workgroups(wide.div_ceil(16), high.div_ceil(16), 1);
    }

    /// The light pass, or the voxel view in its place, and the exposure for the next frame.
    fn draw_light(&mut self, encoder: &mut wgpu::CommandEncoder, view: &View, watery: bool) {
        {
            let mut pass = over(encoder, "light", &[&self.targets.scene], &self.timer, (!self.sends_first(view)).then_some(2), Some(3));
            pass.set_bind_group(0, &self.bind, &[]);
            if view.voxels {
                pass.set_pipeline(&self.pipelines.voxels);
            } else {
                pass.set_pipeline(&self.pipelines.light);
                pass.set_bind_group(1, &self.targets.light_bind[self.metered], &[]);
            }
            pass.draw(0..3, 0..1);
        }
        if watery && let (Some((_, over, _, spray)), Some(behind)) = (&self.pipelines.water, &self.targets.water_bind) {
            // The water's surface, over a copy of the picture without it.
            let (scene, copy) = (&self.targets.scene, &self.targets.behind);
            encoder.copy_texture_to_texture(scene.texture().as_image_copy(), copy.texture().as_image_copy(), copy.texture().size());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: scene, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: timestamps(&self.timer, Some(10), Some(11)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(over);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.light_bind[self.metered], &[]);
            pass.set_bind_group(2, behind, &[]);
            pass.draw(0..3, 0..1);
            if !view.streams.sprays.is_empty() && view.dived.is_none() {
                pass.set_pipeline(spray);
                pass.set_vertex_buffer(0, self.river_pieces[1].slice(..));
                pass.draw(0..14 * 6, 0..view.streams.sprays.len() as u32);
            }
        }
        if !view.voxels && !view.steps {
            // The exposure for the next frame, from this one's picture.
            let mut pass = over(encoder, "meter", &[&self.maps.exposure[1 - self.metered]], &self.timer, None, None);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.meter_bind[self.metered], &[]);
            pass.set_pipeline(&self.pipelines.meter);
            pass.draw(0..3, 0..1);
            drop(pass);
            self.metered = 1 - self.metered;
        }
    }

    /// The frame blended with those before, what falls over it, and the picture shown with what is written on it.
    fn draw_last(&mut self, encoder: &mut wgpu::CommandEncoder, view: &View, screen: &Screen, blended: bool, shown: &wgpu::TextureView) {
        if blended {
            // (Timed with the display pass: it begins the measure, the display pass ends it.)
            let mut pass = over(encoder, "taa", &[&self.targets.kept[1 - self.kept]], &self.timer, Some(4), None);
            pass.set_pipeline(&self.pipelines.taa);
            pass.set_bind_group(0, &self.targets.taa_bind[self.kept], &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            self.kept = 1 - self.kept;
        }
        // The rain or the snow, if any falls, or fireflies: over a copy of the finished
        // picture, which is then the one shown. (Not while the world
        // loads, nor in the views that show how the picture is made.)
        let mut showing = if blended { 1 + self.kept } else { 0 };
        if (view.wx[0][1] > 0.0 || view.wx[12][3] > 0.01) && screen.loading.is_none() && !view.voxels && !view.steps {
            let mut pass = over(encoder, "fall", &[&self.targets.wet], &self.timer, None, None);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.targets.fall_bind[showing], &[]);
            pass.set_pipeline(&self.pipelines.fall_picture);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.pipelines.fall);
            pass.draw(0..6, 0..FALL_INSTANCES);
            drop(pass);
            showing = 3;
        }
        {
            let mut pass = over(encoder, "blit", &[shown], &self.timer, (!blended).then_some(4), Some(5));
            pass.set_pipeline(&self.pipelines.blit);
            pass.set_bind_group(0, self.instead.as_ref().unwrap_or(&self.targets.blit_bind[showing]), &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
