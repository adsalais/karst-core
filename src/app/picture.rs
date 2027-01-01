//! Drawing without a window: what `--screenshot` does, stage by stage.

use super::Start;
use super::game::{self, Game};
use super::options::{arg, flag, numbers, refuse};
use crate::gpu::{self, Drawn};
use crate::trees::bake;
use crate::ui::title;
use crate::world::{rings, stream};
use glam::Vec3;
use std::time::{Duration, Instant};

/// Loads, does what is asked for before the picture (rings changed, holes dug, a way gone), writes it and says what it cost.
pub fn picture(start: Start, args: &[String], file: &str) {
    let mut shot = Shot::new(start, args, file);
    let Some(loading) = shot.load() else { return };
    shot.set_up();
    shot.change_rings();
    shot.dig();
    shot.dig_more();
    shot.look_elsewhere();
    shot.draw_frames();
    shot.say_loaded(loading);
    shot.go_forward();
    shot.open_page();
    shot.say_drawn();
    shot.write("");
}

/// A picture of the menu of worlds.
pub fn of_the_menu(args: &[String], folder: std::path::PathBuf, page: &str, file: &str) {
    let size = (arg(args, "--width").unwrap_or(1280), arg(args, "--height").unwrap_or(720));
    let image = super::menu::picture(folder, page, size).unwrap_or_else(|said| refuse(said));
    write_png(file, size.0, size.1, &image);
    println!("wrote {file}");
}

/// A picture being made.
struct Shot<'a> {
    args: &'a [String],
    file: &'a str,
    width: u32,
    height: u32,
    game: Game,
    r: gpu::Renderer,
    /// What the last frame drew.
    drawn: Drawn,
    /// The first click whose changes are not all shown yet.
    clicked: Option<Instant>,
    /// When the chunks round each hole were shown: each click not shown yet, and how many times the land had shown such before it.
    holes: Vec<(Instant, u64)>,
}

impl<'a> Shot<'a> {
    fn new(start: Start, args: &'a [String], file: &'a str) -> Shot<'a> {
        let (width, height) = (arg(args, "--width").unwrap_or(1280), arg(args, "--height").unwrap_or(720));
        let mut game = start.game();
        let mut r = gpu::Renderer::new(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env()), None, width, height, start.without);
        start.settings(&mut game, &mut r);
        game.take_trees();
        Shot { args, file, width, height, game, r, drawn: Default::default(), clicked: None, holes: Vec::new() }
    }

    /// Draws until all is loaded: how long that took (s). None: the picture asked for was one of the loading, and is written.
    fn load(&mut self) -> Option<f64> {
        let mut started = Instant::now();
        while !self.game.ready() {
            self.game.draw(&mut self.r, 0.0);
            // (Making the trees is no part of the load: it says by itself how long it took.)
            if let Some(making) = &self.game.making {
                started = Instant::now();
                if arg(self.args, "--loading").is_some_and(|asked: f32| making.done() >= asked) {
                    let done = making.done() * 100.0;
                    self.write(&format!(", with {done:.0} in 100 of the trees there"));
                    return None;
                }
            }
            // (Waits for the frame to be drawn, as a window waits for the
            // screen. Without it frames were sent faster than the card
            // drew them once a frame took it longer than this loop, and
            // each batch of meshes waited behind them all: a wood of 25
            // trees seen from 50 m off loaded in 14 to 100 s, for 5 s.)
            self.r.wait();
            std::thread::sleep(Duration::from_millis(2));
        }
        // (Read here: the frames drawn after it for the picture are no part of the load.)
        Some(started.elapsed().as_secs_f64())
    }

    /// Shows the world as the options say.
    fn set_up(&mut self) {
        self.game.entered = true;
        self.game.readout = flag(self.args, "--overlay");
        self.game.voxels = flag(self.args, "--voxels");
        (self.game.clock, self.game.sliders) = (flag(self.args, "--ui"), true);
        self.game.steps = flag(self.args, "--steps");
        self.game.occlusion = !flag(self.args, "--no-occlusion");
        self.game.taa = !flag(self.args, "--no-taa");
        self.game.exposure = !flag(self.args, "--fixed-exposure");
        if let Some(brush) = arg(self.args, "--brush") {
            self.game.brush = brush;
        }
    }

    /// The rings made wider or narrower with the game on, as its slider does: how long until all is there, and the longest frame on the way.
    fn change_rings(&mut self) {
        for name in arg::<String>(self.args, "--change-rings").iter().flat_map(|names| names.split(',')) {
            let step = rings::NAMED.iter().position(|named| named.0 == name.trim()).unwrap_or_else(|| refuse(format!("--change-rings {name}: not one of {}", rings::NAMED.map(|named| named.0).join(", "))));
            for _ in 0..60 {
                self.game.draw(&mut self.r, 1.0 / 60.0);
            }
            let (began, sent) = (Instant::now(), self.game.streamer.sent);
            self.game.set_detail(step, &mut self.r);
            let (changed, mut longest, mut coarse) = (began.elapsed(), 0f64, 0);
            while longest == 0.0 || self.game.streamer.outstanding() > 0 {
                let frame = Instant::now();
                self.game.draw(&mut self.r, 1.0 / 60.0);
                self.r.wait();
                longest = longest.max(frame.elapsed().as_secs_f64());
                coarse += !self.game.streamer.too_coarse(None).is_empty() as usize;
            }
            println!("rings changed to {name} in {:.0} ms: all there after {:.2} s, {} chunks sent, the longest frame {:.0} ms; a coarser chunk stood in for finer ones in {coarse} frames; {} MB of meshes in buffers of {} MB; {} octrees left out", changed.as_secs_f64() * 1e3, began.elapsed().as_secs_f64(), self.game.streamer.sent - sent, longest * 1e3, self.r.slabs_hold().0 >> 20, self.r.slabs_hold().1 >> 20, self.game.streamer.left_out());
        }
    }

    /// The first click, a hole or a block. It is made once the title screen has faded: the frames kept after it show what it does.
    fn dig(&mut self) {
        if flag(self.args, "--dig") || flag(self.args, "--build") {
            for _ in 0..50 {
                self.game.draw(&mut self.r, 1.0 / 60.0);
            }
            // (Those frames done: the first after the click was timed with all of them, 1.5 s.)
            self.r.wait();
        }
        for build in [false, true] {
            if flag(self.args, if build { "--build" } else { "--dig" }) {
                let t = Instant::now();
                let reached = self.click(t, build);
                println!("{}: {} in {:.2} ms, {} chunks to make again", if build { "a block" } else { "a hole" }, if reached { "made" } else { "nothing in reach" }, t.elapsed().as_secs_f64() * 1e3, self.game.streamer.remaking());
                self.clicked = Some(t);
            }
        }
    }

    /// Digs or builds, and remembers when, for `say_holes`: whether anything was in reach.
    fn click(&mut self, t: Instant, build: bool) -> bool {
        self.holes.push((t, self.game.streamer.firsts().0));
        self.game.click(build)
    }

    /// Says of each hole that has come to be shown how long it took.
    fn say_holes(&mut self) {
        let (shown, _) = self.game.streamer.firsts();
        for (t, _) in self.holes.extract_if(.., |(_, before)| shown > *before) {
            println!("the hole itself shown {:.0} ms after its click", t.elapsed().as_secs_f64() * 1e3);
        }
    }

    /// More holes, each aimed aside of where the camera looks, so many frames after the one before.
    fn dig_more(&mut self) {
        for click in arg::<String>(self.args, "--clicks").iter().flat_map(|all| all.split(';')) {
            let told: Vec<f64> = click.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            let &[yaw, pitch, wait] = &told[..] else { refuse(format!("--clicks {click}: it takes three numbers with commas between for each")) };
            let mut gone = 0;
            while if wait > 0.0 { gone < wait as u32 } else { self.game.streamer.remaking() > 0 } {
                self.game.draw(&mut self.r, 1.0 / 60.0);
                self.r.wait();
                gone += 1;
                self.say_holes();
                if self.game.streamer.remaking() == 0 && let Some(t) = self.clicked.take() {
                    println!("all of them shown {:.0} ms after the click, in frame {gone}", t.elapsed().as_secs_f64() * 1e3);
                }
            }
            let was = (self.game.yaw, self.game.pitch);
            (self.game.yaw, self.game.pitch) = (was.0 + yaw as f32, was.1 + pitch as f32);
            let t = Instant::now();
            let reached = self.click(t, false);
            println!("a hole: {} in {:.2} ms, {} chunks to make again", if reached { "made" } else { "nothing in reach" }, t.elapsed().as_secs_f64() * 1e3, self.game.streamer.remaking());
            self.clicked = self.clicked.or(Some(t));
            (self.game.yaw, self.game.pitch) = was;
        }
    }

    /// The camera goes elsewhere after the clicks: to watch a tree fall.
    fn look_elsewhere(&mut self) {
        if let Some(cam) = numbers(self.args, "--then", 5) {
            let (x, z) = (cam[0] * 100.0, cam[2] * 100.0);
            (self.game.eye, self.game.yaw, self.game.pitch) = (glam::DVec3::new(x, game::ground(x, z) + cam[1] * 100.0, z), cam[3] as f32, cam[4] as f32);
        }
    }

    /// The frames the picture is made of. (A second and more of them: the title screen fades, and the pass times come back for the readout.)
    fn draw_frames(&mut self) {
        // (The last of them are kept, if asked for: what changes from one
        // frame to the next under a camera that stands is counted between
        // frames of one run. Two runs differ by themselves.)
        let (frames, kept) = (arg(self.args, "--frames").unwrap_or(90u32), arg(self.args, "--kept").unwrap_or(0u32));
        let every = arg(self.args, "--every").unwrap_or(1u32).max(1);
        let mut longest = 0f64;
        for frame in 0..frames {
            let began = Instant::now();
            if let Some(cm) = numbers(self.args, "--creep", 2) {
                // (By as much whatever the time a frame takes.)
                let (forward, right, _) = self.game.basis();
                self.game.eye += right.as_dvec3() * cm[0] + forward.as_dvec3() * cm[1];
            }
            self.drawn = self.game.draw(&mut self.r, 1.0 / 60.0);
            if self.clicked.is_some() {
                self.r.wait();
                longest = longest.max(began.elapsed().as_secs_f64() * 1e3);
            }
            self.say_holes();
            // (How long until every chunk shown is the changed one: the frames are drawn as fast as they come.)
            if self.game.streamer.remaking() == 0 && let Some(t) = self.clicked.take() {
                println!("all of them shown {:.0} ms after the click, in frame {}; the longest frame {longest:.1} ms", t.elapsed().as_secs_f64() * 1e3, frame + 1);
            }
            let image = self.r.read_image();
            let back = frames - 1 - frame;
            if back < kept * every && back % every == 0 {
                write_png(&format!("{}.{}.png", self.file, back / every), self.width, self.height, &image);
            }
        }
    }

    /// Says what is loaded and what each ring costs: how wide to make it is weighed by that.
    fn say_loaded(&self, loading: f64) {
        let (columns, chunks, triangles, bytes) = self.game.streamer.loaded();
        println!("the rings are {} chunks wide, the finest first, in windows of {}", rings::told(","), self.game.streamer.width);
        for l in (0..rings::RINGS).filter(|&l| rings::wide(l) > 0) {
            let cost = self.game.streamer.of_ring(l);
            println!("  cells of {:>5} cm, {:>3} wide, to {:>8.0} m: {:>5} chunks, {:>5.2} M triangles in {:>4.0} MB, octrees {:>4.0} MB", rings::cell(l), rings::wide(l), rings::reach_cm(l) / 100.0, cost.chunks, cost.triangles as f64 / 1e6, cost.bytes as f64 / 1e6, cost.nodes as f64 * 4e-6);
        }
        println!("octrees: {:.1} M numbers of the {} M there is room for, {} left out", self.game.streamer.octree_numbers() as f64 / (1 << 20) as f64, stream::nodes() >> 20, self.game.streamer.left_out());
        println!("loaded in {:.2} s: {columns} columns, {chunks} chunks, {:.2} M triangles, {:.0} MB on the graphics card", loading, triangles as f64 / 1e6, bytes as f64 / 1e6);
        let [land, read] = crate::world::atlas::spent();
        println!("the threads' time, all together: {:.2} s making the land, of which {:.2} s reading it from the disk", land / 1e3, read / 1e3);
    }

    /// Goes forward, if asked to, and says how the loading kept up.
    fn go_forward(&mut self) {
        if let (Some(speed), Some(metres)) = (arg::<f32>(self.args, "--run"), arg::<f32>(self.args, "--metres")) {
            // (On foot, or with `--fly` level through the air at the camera's height, as fast as is asked and waiting for nothing.)
            self.game.set_walk(!flag(self.args, "--fly"));
            let (forward, _, _) = self.game.basis();
            let flat = Vec3::new(forward.x, 0.0, forward.z).normalize();
            // (There, and with `--back` back again the same way: what was left behind is asked for once more.)
            for (way, name) in [(flat, "went"), (-flat, "came back")].into_iter().take(if flag(self.args, "--back") { 2 } else { 1 }) {
                self.go(way, name, speed, metres);
            }
        }
    }

    /// Goes `metres` one way.
    fn go(&mut self, way: Vec3, name: &str, speed: f32, metres: f32) {
        let (mut gone, mut frames, mut most_waiting, mut lagging, mut worst) = (0.0, 0, 0, 0, 0f32);
        // (The chunks standing in for finer ones: how many in all the frames, and by how many rings the coarsest of each frame was too coarse, summed and at the most.)
        let (mut stood, mut too_coarse, mut coarsest) = (0, 0, 0);
        let mut in_sight = (0, 0);
        let (start, mut last) = (Instant::now(), Instant::now());
        let (_, asked, made) = self.game.streamer.cache();
        let (sent, found) = (self.game.streamer.sent, self.game.streamer.found);
        while gone < metres * 100.0 {
            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            let from = self.game.eye;
            self.game.go(way, speed * 100.0, false, dt);
            gone += (self.game.eye - from).with_y(0.0).length() as f32;
            // (Something in the way that cannot be stepped over.)
            if start.elapsed().as_secs_f32() > 2.0 * metres / speed {
                println!("stopped after {:.1} m: something is in the way", gone / 100.0);
                break;
            }
            self.drawn = self.game.draw(&mut self.r, dt);
            self.r.read_image();   // (waits for the frame to be drawn, as a window waits for the screen)
            frames += 1;
            most_waiting = most_waiting.max(self.game.streamer.outstanding());
            let by = self.game.streamer.too_coarse(None);
            let seen = self.game.streamer.too_coarse(Some(self.game.basis().0));
            in_sight = (in_sight.0 + seen.len(), in_sight.1 + seen.iter().copied().max().unwrap_or(0));
            lagging += !by.is_empty() as usize;
            stood += by.len();
            too_coarse += by.iter().copied().max().unwrap_or(0);
            coarsest = coarsest.max(by.iter().copied().max().unwrap_or(0));
            worst = worst.max(last.elapsed().as_secs_f32());
        }
        let took = start.elapsed().as_secs_f32();
        let (bytes, asked, made) = (self.game.streamer.cache().0, self.game.streamer.cache().1 - asked, self.game.streamer.cache().2 - made);
        println!("{name} {:.1} m at {speed} m/s: {frames} frames in {took:.1} s, the longest {:.0} ms; at most {most_waiting} columns waiting; a coarser chunk was seen in place of finer ones in {lagging} frames, {:.1} of them a frame, the coarsest {:.2} rings too coarse (at most {coarsest}), {:.1} of them in sight and {:.2} rings; {made} chunks made of {asked} asked for, {} MB kept; {} chunks sent to the graphics card and {} found still on it, where {} MB are parked", gone / 100.0, worst * 1000.0, stood as f32 / frames as f32, too_coarse as f32 / frames as f32, in_sight.0 as f32 / frames as f32, in_sight.1 as f32 / frames as f32, bytes >> 20, self.game.streamer.sent - sent, self.game.streamer.found - found, self.game.streamer.parked() >> 20);
    }

    /// Opens a page of the title screen over the world, if asked to.
    fn open_page(&mut self) {
        if arg::<String>(self.args, "--page").as_deref() == Some("map") {
            self.game.turn_map();
            self.drawn = self.game.draw(&mut self.r, 1.0 / 60.0);
            return;
        }
        let page = arg::<String>(self.args, "--page").map(|page| match page.as_str() {
            "start" => title::Page::Start,
            "erase" => title::Page::Erase,
            "settings" => title::Page::Settings,
            _ => refuse(format!("--page {page}: not start, erase, settings or map")),
        });
        if page.is_some() || flag(self.args, "--loading") {
            self.game.held_at = arg(self.args, "--loading").or(Some(1.0));
            self.game.title.open(page.unwrap_or(title::Page::Start));
            self.drawn = self.game.draw(&mut self.r, 1.0 / 60.0);
        }
    }

    /// Says what the last frame drew, and what it took.
    fn say_drawn(&mut self) {
        println!("drew {} chunks, {:.2} M triangles; {} chunks hidden behind nearer ones, and {} trees", self.drawn.chunks, self.drawn.triangles as f64 / 1e6, self.drawn.hidden, self.drawn.trees_hidden);
        if let Some(forest) = &self.game.forest {
            let ((things, triangles, bytes), (baked, land)) = (self.drawn.lumber, self.game.cut_trees.count());
            println!("cut trees: {baked} stumps and pieces baked and {land} the land's, {things} drawn, {:.2} M triangles; {:.0} MB of their meshes on the graphics card", triangles as f64 / 1e6, bytes as f64 / 1e6);
            println!("baked trees: {} drawn as meshes and {} as far pictures, {:.0} MB of their meshes on the graphics card and {:.0} MB of pictures, {:.2} ms a frame of the processor's for them; {:.0} MB of their grids read for the land's octrees", self.drawn.trees, self.drawn.far, forest.bytes as f64 / 1e6, (bake::count() * bake::FAR_BYTES) as f64 / 1e6, forest.took, bake::grids_read() as f64 / 1e6);
            let (kept, frame) = self.r.tree_bytes();
            println!("the trees' buffers on the graphics card: {:.0} MB kept, {:.0} MB for a frame's", kept as f64 / 1e6, frame as f64 / 1e6);
            println!("by level, trees and thousands of triangles: {}", forest.by_level().iter().map(|(trees, triangles)| format!("{trees}/{}", triangles / 1000)).collect::<Vec<_>>().join(" "));
        }
        if let Some([mesh, light, display, trees, water, surface]) = self.r.pass_ms() {
            println!("the graphics card's time: mesh pass {mesh:.2} ms, light pass {light:.2} ms, display pass {display:.2} ms, the trees chosen {trees:.2} ms, the water seen {water:.2} ms, its surface {surface:.2} ms");
        }
    }

    /// Writes the picture as it is now, and says so.
    fn write(&mut self, how: &str) {
        write_png(self.file, self.width, self.height, &self.r.read_image());
        println!("wrote {}{how}", self.file);
    }
}

/// A picture, three bytes a pixel, written to `file`.
fn write_png(file: &str, width: u32, height: u32, image: &[u8]) {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(file).expect("create the picture's file")), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(image).unwrap();
}
