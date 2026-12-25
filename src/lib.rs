//! karst-core: Karst's world on rings of octree steps.
//!
//! Keys
//!   Click          turn mouse look on      Esc or Tab  free the mouse and show the world's sliders
//!   WASD           move (Shift: faster)    F  walk / fly
//!   Walking:       Space jumps
//!   Flying:        W / S go the way the camera looks (the mouse steers,
//!                  up and down too), Space / C straight up / down,
//!                  Ctrl 100 times faster
//!   Mouse taken    left button digs a hole where the middle of the window looks, right button
//!                  builds a block there; the wheel makes both larger or smaller
//!   Arrows         move the sun by hand
//!   Mouse free     the sliders at the bottom set the time of day, the date, the weather, the temperature
//!                  how far the detail goes and how many rays the sun's shadows are made of
//!   Title screen   the mouse, or the arrows with Space or Enter, and Esc to go back
//!   Y              the weather goes its own way again
//!   V              voxel view: the octrees themselves, each chunk in a colour of its own
//!   R              steps view: how many steps each ray toward the sun took
//!   T              the frames blended into one another (steadier) / each as it is drawn
//!   X              the exposure follows how bright the picture is / stays as it is
//!   F1             readout (frame time, the mesh and light passes' time, triangles, memory)
//!   (The settings list those one plays with: `title::KEYS`.)
//!
//! Options
//!   --cam " x,y,z,yaw,pitch"   where from: x and z in metres, y metres above
//!                              the ground, the angles in radians
//!   --sun " azimuth,elevation" where the sun stands, in radians
//!   --hour H                   the hour of the day (22 for night): it places the sun, and the moon, not --sun
//!   --month M                  the date, in months since the new year (5.5, mid-June, if not said)
//!   --weather W                the weather, held there: 0 not a cloud, to 1 a thunderstorm
//!   --temp T                   the temperature at the lake (C)
//!   --mist M --fog F --rays R  mist over the low ground, fog, the sun's rays in the haze, held at that strength (0 to 1)
//!   --scene clutter            a scene to test on: the land with pillars, lumps in the air and slabs all over it
//!   --rings N,N,N              how far each ring of the land reaches: how many of its chunks (64 cells)
//!                              it is wide, from one side to the other. The first number is for the ring
//!                              with cells of 1 cm, the next for 2 cm, then 4 cm and so on, and the last
//!                              for all the rings after it. The first may be 0: that ring is left out.
//!                              Each is half the one before it at the least. Or low, medium, high or ultra:
//!                              16, 22, 32 or 40 for all, which is what the settings' slider does (as that was
//!                              left, if not said, and medium at first). What each ring then costs is printed
//!                              with --screenshot
//!   --shadows NAME             how many rays the sun's shadows are made of (lowest, low, medium, high or
//!                              ultra, a ray for every pixel), in place of what the save has
//!   --change-rings NAME,NAME   with --screenshot: once loaded, the rings are made that wide with the game on,
//!                              one after the other, as the slider does it, and how it went is printed
//!   --plant "kind,x,z,seed,age,clear"  first plants a tree in the world (--world), kept there: of
//!                              that kind (oak, fir, tall-oak, ginkgo, maple, cherry, birch, pine,
//!                              bush, juniper, fern), its foot at x, z (metres), the one of its
//!                              kind that seed gives (1 to 5, then the same ones turned a quarter, 1 if not said), that old (0
//!                              to 1, full grown if not said), and the land's own trees kept that
//!                              many metres from it (4 if not said)
//!   --forest N --spacing M     a wood to try things on, in place of the land's own trees: N trees round the start, one to a square
//!                              of M metres (8 if not said)
//!   --save DIR                 the folder the game is kept in: what was dug and built, and where
//!                              the player is. In a window it is karst-core/save in the user's data
//!                              folder if not said; without a window nothing is kept if not said
//!   --world DIR                the folder of the world's own store: the baked trees, which are made there
//!                              as the game starts if it has not got them (11 s), and what was added to the
//!                              world by hand, shapes kept as octrees and changes. karst-core/world in the
//!                              user's data folder if not said. One game at a time has it open
//!   --edit-world               what is dug and built now is the world's, kept there, not the player's
//!   --arch " x,z,span,cell"    first adds an arch of rock that wide (metres) to the world, standing
//!                              at x, z, kept in cells of that many cm at the finest (a power of
//!                              two): a shape to try the world's octrees on
//!   --cache MB --parked MB     how much the streamer's cache may hold (1000), and the chunks kept on
//!                              the graphics card when no ring shows them (1000)
//!   --without FEATURES         drawn as on a graphics card without them (a browser's, a phone's):
//!                              first-instance, draw-count, or both with a comma between
//!
//! Without a window
//!   --screenshot FILE          load, write a picture and leave
//!   --width W --height H       the picture's size
//!   --frames N                 after this many frames, a 60th of a second each (90 if not said)
//!   --kept K                   the last K of those frames written too, FILE.0.png the last, FILE.1.png
//!                              the one before: what changes from frame to frame is counted between
//!                              these, of one run, not between two runs, which differ by themselves
//!   --creep ASIDE,AHEAD        the camera goes so far (cm) with each of those frames: for what crawls
//!                              as it moves, with --kept
//!   --voxels                   the voxel view
//!   --steps                    the steps view
//!   --no-taa                   each frame as it is drawn, not blended into the frames before
//!   --no-occlusion             every chunk in view drawn, hidden behind a nearer one or not
//!   --fixed-exposure           the light shown as it is, whatever the picture's brightness
//!   --overlay                  with the readout
//!   --ui                       with the clock and the sliders
//!   --page PAGE                with the title screen, once loaded: start, erase or settings
//!   --loading F                with the title screen at F done (0 to 1; 1: ready). Where trees are
//!                              still to be made: as it is once F of them are there, and no further
//!   --dig / --build            a click first, where the middle of the picture looks: a hole, or a block
//!   --brush CM                 with the brush that size (20 if not said)
//!   --clicks " yaw,pitch,frames;..."  after that click, more holes, each aimed so far aside (radians) of where the
//!                              camera looks, so many frames after the one before (0: once that one is shown):
//!                              to cut a trunk through with a small brush
//!   --then " x,y,z,yaw,pitch"  after the click the camera goes there (as --cam): to watch a tree fall
//!   --every N                  with --kept: of the frames, one in N kept (FILE.0.png the last)
//!   --run M_PER_S --metres M   first go forward that far at that speed, on
//!                              foot, in real time, and say how the loading kept up
//!   --back                     with --run: and back again the same way

mod bake;
mod choose;
mod clouds;
mod compact;
mod detail;
mod edits;
mod fall;
mod felled;
mod forest;
mod game;
mod gpu;
mod ground;
mod hud;
mod land;
mod lumber;
mod mesh;
mod mesher;
mod movers;
mod occlusion;
mod octree;
mod rings;
mod shapes;
mod sky;
mod sliders;
mod store;
mod stream;
mod walk;
mod weather;
mod terrain;
mod title;
mod trees;
mod viewer;
mod window;

use game::Game;
use glam::Vec3;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The value after `name` among the arguments.
/// The options there are: those that are followed by a value, and those that are not.
const VALUED: [&str; 45] = [
    "--cam", "--sun", "--hour", "--month", "--weather", "--temp", "--mist", "--fog", "--rays", "--scene", "--rings", "--change-rings", "--forest", "--spacing", "--cache", "--parked",
    "--screenshot", "--width", "--height", "--frames", "--kept", "--every", "--then", "--clicks", "--loading", "--page", "--run", "--metres", "--brush", "--save", "--world", "--arch", "--plant",
    "--texture", "--tree", "--orbit", "--look", "--moved", "--age", "--seed", "--snow", "--scroll", "--creep", "--shadows", "--without",
];
const PLAIN: [&str; 12] = ["--voxels", "--steps", "--no-taa", "--fixed-exposure", "--no-occlusion", "--overlay", "--ui", "--back", "--fly", "--dig", "--build", "--edit-world"];

/// Says what is wrong with the command line and leaves.
fn refuse(what: String) -> ! {
    eprintln!("{what}");
    std::process::exit(2)
}

/// An option that is not one is said, not passed over: `--pixel 4`, for what was then `--pixels 4`, did nothing, and nothing said so.
fn known(args: &[String]) {
        let mut k = 1;
    while k < args.len() {
        let a = &args[k];
        if VALUED.contains(&a.as_str()) {
            k += 1;
        } else if !PLAIN.contains(&a.as_str()) {
            let near: Vec<&str> = VALUED.iter().chain(&PLAIN).copied().filter(|o| o.starts_with(a.as_str()) || a.starts_with(o)).collect();
            refuse(format!("{a}: no such option{}", if near.is_empty() { String::new() } else { format!(" (there is {})", near.join(", ")) }));
        }
        k += 1;
    }
}

/// Whether the option is there.
fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// The value given for an option, if the option is there.
fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    let value = args.get(args.iter().position(|a| a == name)? + 1).unwrap_or_else(|| refuse(format!("{name}: its value is missing")));
    Some(value.trim().parse().unwrap_or_else(|_| refuse(format!("{name} {value}: not a value it can have"))))
}

/// The `count` numbers after `name`, separated by commas.
fn numbers(args: &[String], name: &str, count: usize) -> Option<Vec<f64>> {
    let text: String = arg(args, name)?;
    let values = text.split(',').map(|v| v.trim().parse().ok()).collect::<Option<Vec<f64>>>().filter(|v| v.len() == count);
    Some(values.unwrap_or_else(|| refuse(format!("{name} {text}: it takes {count} numbers with commas between"))))
}

/// What `--without` names of the graphics card's draw features.
fn without(args: &[String]) -> wgpu::Features {
    let Some(names) = arg::<String>(args, "--without") else { return wgpu::Features::empty() };
    let named = |name: &str| gpu::DRAW_FEATURE_NAMES.iter().find(|(known, _)| *known == name.trim()).map(|(_, feature)| *feature);
    names.split(',').map(|name| named(name).unwrap_or_else(|| refuse(format!("--without {name}: it is first-instance or draw-count")))).fold(wgpu::Features::empty(), |all, one| all | one)
}

/// How much the streamer's cache may hold if nothing else is asked, MB.
const CACHE_MB: usize = 1000;
/// And how much the chunks it keeps on the graphics card when no ring shows them may take, MB.
const PARKED_MB: u64 = 1000;

/// Where and how the game starts, as the command line says.
pub struct Start {
    cam: Vec<f64>,
    sun: Vec<f64>,
    hour: Option<f32>,
    month: f32,
    /// The weather and the temperature at the lake, if held; mist, fog and sun rays, if held.
    weather: Option<f32>,
    temp: Option<f32>,
    haze: [Option<f32>; 3],
    /// How many bytes the streamer's cache may hold (`--cache`, MB), and the chunks it keeps on the graphics card when no ring shows them (`--parked`, MB).
    cache: (usize, u64),
    /// The viewer, not the game (viewer.rs).
    viewer: Option<viewer::Viewer>,
    /// The game in the save is gone on with, if there is one.
    resume: bool,
    /// How wide the rings are is as it was set before (`Start::settings`).
    detail: bool,
    /// How many rays the sun's shadows are made of (which of `gpu::SHADOWS`), if it is asked for.
    shadows: Option<usize>,
    /// What of the graphics card's draw features not to use, as on a card without them (`--without`).
    pub without: wgpu::Features,
}

impl Start {
    /// The game, for pictures up to `height` pixels high.
    pub fn game(&self) -> Game {
        let (cam, sun) = (&self.cam, &self.sun);
        let mut game = Game::new(cam[0], cam[1], cam[2], cam[3] as f32, cam[4] as f32, (sun[0] as f32, sun[1] as f32), if self.viewer.is_some() { viewer::RINGS } else { rings::RINGS }, self.cache);
        (game.hour, game.month) = (self.hour, self.month);
        game.weather = weather::Weather::new(self.month, self.hour, self.weather, self.temp);
        game.weather.held = self.haze;
        game.weather.hold();
        if let Some(viewer) = &self.viewer {
            viewer.set(&mut game);
        }
        if self.resume {
            game.resume();
        }
        game
    }

    /// Sets the settings as the save has them, where nothing else is asked for, before anything is loaded. (With the renderer there, that says whether the graphics card has room for the rings.)
    pub fn settings(&self, game: &mut Game, r: &mut gpu::Renderer) {
        if let Some(step) = store::setting(store::DETAIL).filter(|_| self.detail).and_then(|kept| rings::NAMED.iter().position(|named| named.0 == kept)) {
            game.set_detail(step, r);
        }
        let kept = || store::setting(store::SHADOWS).and_then(|kept| gpu::SHADOWS.iter().position(|named| named.0 == kept));
        game.shadows = self.shadows.or_else(kept).unwrap_or(game.shadows);
    }
}

/// Draws without a window: loads, goes forward if asked to, writes the picture.
fn picture(start: Start, args: &[String], file: &str) {
    let (width, height) = (arg(args, "--width").unwrap_or(1280), arg(args, "--height").unwrap_or(720));
    let mut game = start.game();
    let mut r = gpu::Renderer::new(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env()), None, width, height, start.without);
    start.settings(&mut game, &mut r);
    game.take_trees();
    let mut started = Instant::now();
    while !game.ready() {
        game.draw(&mut r, 0.0);
        // (Making the trees is no part of the load: it says by itself how long it took.)
        if let Some(making) = &game.making {
            started = Instant::now();
            if arg(args, "--loading").is_some_and(|asked: f32| making.done() >= asked) {
                write_png(file, width, height, &r.read_image());
                println!("wrote {file}, with {:.0} in 100 of the trees there", making.done() * 100.0);
                return;
            }
        }
        // (Waits for the frame to be drawn, as a window waits for the
        // screen. Without it frames were sent faster than the card
        // drew them once a frame took it longer than this loop, and
        // each batch of meshes waited behind them all: a wood of 25
        // trees seen from 50 m off loaded in 14 to 100 s, for 5 s.)
        r.wait();
        std::thread::sleep(Duration::from_millis(2));
    }
    // (Read here: the frames drawn after it for the picture are no part of the load.)
    let loading = started.elapsed().as_secs_f64();
    game.entered = true;
    game.readout = flag(args, "--overlay");
    game.voxels = flag(args, "--voxels");
    (game.clock, game.sliders) = (flag(args, "--ui"), true);
    game.steps = flag(args, "--steps");
    game.occlusion = !flag(args, "--no-occlusion");
    game.taa = !flag(args, "--no-taa");
    game.exposure = !flag(args, "--fixed-exposure");
    // (A second and more of frames: the title screen fades, and the pass times come back for the readout.)
    let mut drawn = Default::default();
    // (The last of them are kept, if asked for: what changes from one
    // frame to the next under a camera that stands is counted between
    // frames of one run. Two runs differ by themselves.)
    let (frames, kept) = (arg(args, "--frames").unwrap_or(90u32), arg(args, "--kept").unwrap_or(0u32));
    if let Some(brush) = arg(args, "--brush") {
        game.brush = brush;
    }
    // (The rings made wider or narrower with the game on, as its slider does: how long until all is there, and the longest frame on the way.)
    for name in arg::<String>(args, "--change-rings").iter().flat_map(|names| names.split(',')) {
        let step = rings::NAMED.iter().position(|named| named.0 == name.trim()).unwrap_or_else(|| refuse(format!("--change-rings {name}: not one of {}", rings::NAMED.map(|named| named.0).join(", "))));
        for _ in 0..60 {
            game.draw(&mut r, 1.0 / 60.0);
        }
        let (began, sent) = (Instant::now(), game.streamer.sent);
        game.set_detail(step, &mut r);
        let (changed, mut longest, mut coarse) = (began.elapsed(), 0f64, 0);
        while longest == 0.0 || game.streamer.outstanding() > 0 {
            let frame = Instant::now();
            game.draw(&mut r, 1.0 / 60.0);
            r.wait();
            longest = longest.max(frame.elapsed().as_secs_f64());
            coarse += !game.streamer.too_coarse().is_empty() as usize;
        }
        println!("rings changed to {name} in {:.0} ms: all there after {:.2} s, {} chunks sent, the longest frame {:.0} ms; a coarser chunk stood in for finer ones in {coarse} frames; {} MB of meshes in buffers of {} MB; {} octrees left out", changed.as_secs_f64() * 1e3, began.elapsed().as_secs_f64(), game.streamer.sent - sent, longest * 1e3, r.slabs_hold().0 >> 20, r.slabs_hold().1 >> 20, game.streamer.left_out());
    }
    let mut clicked = None;
    // (When the chunks round each hole were shown: each click not shown yet, and how many times the land had shown such before it.)
    let mut holes: Vec<(Instant, u64)> = Vec::new();
    let tell = |holes: &mut Vec<(Instant, u64)>, game: &Game| {
        let (shown, _) = game.streamer.firsts();
        for (t, _) in holes.extract_if(.., |(_, before)| shown > *before) {
            println!("the hole itself shown {:.0} ms after its click", t.elapsed().as_secs_f64() * 1e3);
        }
    };
    // (A click is made once the title screen has faded: the frames kept after it show what it does.)
    if flag(args, "--dig") || flag(args, "--build") {
        for _ in 0..50 {
            game.draw(&mut r, 1.0 / 60.0);
        }
        // (Those frames done: the first after the click was timed with all of them, 1.5 s.)
        r.wait();
    }
    for build in [false, true] {
        if flag(args, if build { "--build" } else { "--dig" }) {
            let t = Instant::now();
            holes.push((t, game.streamer.firsts().0));
            let reached = game.click(build);
            println!("{}: {} in {:.2} ms, {} chunks to make again", if build { "a block" } else { "a hole" }, if reached { "made" } else { "nothing in reach" }, t.elapsed().as_secs_f64() * 1e3, game.streamer.remaking());
            clicked = Some(t);
        }
    }
    for click in arg::<String>(args, "--clicks").iter().flat_map(|all| all.split(';')) {
        let told: Vec<f64> = click.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        let &[yaw, pitch, wait] = &told[..] else { refuse(format!("--clicks {click}: it takes three numbers with commas between for each")) };
        let mut gone = 0;
        while if wait > 0.0 { gone < wait as u32 } else { game.streamer.remaking() > 0 } {
            game.draw(&mut r, 1.0 / 60.0);
            r.wait();
            gone += 1;
            tell(&mut holes, &game);
            if game.streamer.remaking() == 0 && let Some(t) = clicked.take() {
                println!("all of them shown {:.0} ms after the click, in frame {gone}", t.elapsed().as_secs_f64() * 1e3);
            }
        }
        let was = (game.yaw, game.pitch);
        (game.yaw, game.pitch) = (was.0 + yaw as f32, was.1 + pitch as f32);
        let t = Instant::now();
        holes.push((t, game.streamer.firsts().0));
        let reached = game.click(false);
        println!("a hole: {} in {:.2} ms, {} chunks to make again", if reached { "made" } else { "nothing in reach" }, t.elapsed().as_secs_f64() * 1e3, game.streamer.remaking());
        clicked = clicked.or(Some(t));
        (game.yaw, game.pitch) = was;
    }
    if let Some(cam) = numbers(args, "--then", 5) {
        let (x, z) = (cam[0] * 100.0, cam[2] * 100.0);
        (game.eye, game.yaw, game.pitch) = (glam::DVec3::new(x, game::ground(x, z) + cam[1] * 100.0, z), cam[3] as f32, cam[4] as f32);
    }
    let every = arg(args, "--every").unwrap_or(1u32).max(1);
    let mut longest = 0f64;
    for frame in 0..frames {
        let began = Instant::now();
        if let Some(cm) = numbers(args, "--creep", 2) {
            // (By as much whatever the time a frame takes.)
            let (forward, right, _) = game.basis();
            game.eye += right.as_dvec3() * cm[0] + forward.as_dvec3() * cm[1];
        }
        drawn = game.draw(&mut r, 1.0 / 60.0);
        if clicked.is_some() {
            r.wait();
            longest = longest.max(began.elapsed().as_secs_f64() * 1e3);
        }
        tell(&mut holes, &game);
        // (How long until every chunk shown is the changed one: the frames are drawn as fast as they come.)
        if game.streamer.remaking() == 0 && let Some(t) = clicked.take() {
            println!("all of them shown {:.0} ms after the click, in frame {}; the longest frame {longest:.1} ms", t.elapsed().as_secs_f64() * 1e3, frame + 1);
        }
        let image = r.read_image();
        let back = frames - 1 - frame;
        if back < kept * every && back % every == 0 {
            write_png(&format!("{file}.{}.png", back / every), width, height, &image);
        }
    }
    let (columns, chunks, triangles, bytes) = game.streamer.loaded();
    println!("the rings are {} chunks wide, the finest first, in windows of {}", rings::told(","), game.streamer.width);
    // (What each costs: how wide to make it is weighed by that.)
    for l in (0..rings::RINGS).filter(|&l| rings::wide(l) > 0) {
        let cost = game.streamer.of_ring(l);
        println!("  cells of {:>5} cm, {:>3} wide, to {:>8.0} m: {:>5} chunks, {:>5.2} M triangles in {:>4.0} MB, octrees {:>4.0} MB", rings::cell(l), rings::wide(l), rings::reach_cm(l) / 100.0, cost.chunks, cost.triangles as f64 / 1e6, cost.bytes as f64 / 1e6, cost.nodes as f64 * 4e-6);
    }
    println!("octrees: {:.1} M numbers of the {} M there is room for, {} left out", game.streamer.octree_numbers() as f64 / (1 << 20) as f64, stream::nodes() >> 20, game.streamer.left_out());
    println!("loaded in {:.2} s: {columns} columns, {chunks} chunks, {:.2} M triangles, {:.0} MB on the graphics card", loading, triangles as f64 / 1e6, bytes as f64 / 1e6);

    if let (Some(speed), Some(metres)) = (arg::<f32>(args, "--run"), arg::<f32>(args, "--metres")) {
        // (On foot, or with `--fly` level through the air at the camera's height, as fast as is asked and waiting for nothing.)
        game.set_walk(!flag(args, "--fly"));
        let (forward, _, _) = game.basis();
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize();
        // (There, and with `--back` back again the same way: what was left behind is asked for once more.)
        for (way, name) in [(flat, "went"), (-flat, "came back")].into_iter().take(if flag(args, "--back") { 2 } else { 1 }) {
            let (mut gone, mut frames, mut most_waiting, mut lagging, mut worst) = (0.0, 0, 0, 0, 0f32);
            // (The chunks standing in for finer ones: how many in all the frames, and by how many rings the coarsest of each frame was too coarse, summed and at the most.)
            let (mut stood, mut too_coarse, mut coarsest) = (0, 0, 0);
            let (start, mut last) = (Instant::now(), Instant::now());
            let (_, asked, made) = game.streamer.cache();
            let (sent, found) = (game.streamer.sent, game.streamer.found);
            while gone < metres * 100.0 {
                let dt = last.elapsed().as_secs_f32();
                last = Instant::now();
                let from = game.eye;
                game.go(way, speed * 100.0, false, dt);
                gone += (game.eye - from).with_y(0.0).length() as f32;
                // (Something in the way that cannot be stepped over.)
                if start.elapsed().as_secs_f32() > 2.0 * metres / speed {
                    println!("stopped after {:.1} m: something is in the way", gone / 100.0);
                    break;
                }
                drawn = game.draw(&mut r, dt);
                r.read_image();   // (waits for the frame to be drawn, as a window waits for the screen)
                frames += 1;
                most_waiting = most_waiting.max(game.streamer.outstanding());
                let by = game.streamer.too_coarse();
                lagging += !by.is_empty() as usize;
                stood += by.len();
                too_coarse += by.iter().copied().max().unwrap_or(0);
                coarsest = coarsest.max(by.iter().copied().max().unwrap_or(0));
                worst = worst.max(last.elapsed().as_secs_f32());
            }
            let took = start.elapsed().as_secs_f32();
            let (bytes, asked, made) = (game.streamer.cache().0, game.streamer.cache().1 - asked, game.streamer.cache().2 - made);
            println!("{name} {:.1} m at {speed} m/s: {frames} frames in {took:.1} s, the longest {:.0} ms; at most {most_waiting} columns waiting; a coarser chunk was seen in place of finer ones in {lagging} frames, {:.1} of them a frame, the coarsest {:.2} rings too coarse (at most {coarsest}); {made} chunks made of {asked} asked for, {} MB kept; {} chunks sent to the graphics card and {} found still on it, where {} MB are parked", gone / 100.0, worst * 1000.0, stood as f32 / frames as f32, too_coarse as f32 / frames as f32, bytes >> 20, game.streamer.sent - sent, game.streamer.found - found, game.streamer.parked() >> 20);
        }
    }
    let page = arg::<String>(args, "--page").map(|page| match page.as_str() {
        "start" => title::Page::Start,
        "erase" => title::Page::Erase,
        "settings" => title::Page::Settings,
        _ => refuse(format!("--page {page}: not start, erase or settings")),
    });
    if page.is_some() || flag(args, "--loading") {
        game.held_at = arg(args, "--loading").or(Some(1.0));
        game.title.open(page.unwrap_or(title::Page::Start));
        drawn = game.draw(&mut r, 1.0 / 60.0);
    }
    println!("drew {} chunks, {:.2} M triangles; {} chunks hidden behind nearer ones, and {} trees", drawn.chunks, drawn.triangles as f64 / 1e6, drawn.hidden, drawn.trees_hidden);
    if let Some(forest) = &game.forest {
        let ((things, triangles, bytes), (baked, land)) = (drawn.lumber, game.lumber.count());
        println!("cut trees: {baked} stumps and pieces baked and {land} the land's, {things} drawn, {:.2} M triangles; {:.0} MB of their meshes on the graphics card", triangles as f64 / 1e6, bytes as f64 / 1e6);
        println!("baked trees: {} drawn as meshes and {} as far pictures, {:.0} MB of their meshes on the graphics card and {:.0} MB of pictures, {:.2} ms a frame of the processor's for them; {:.0} MB of their grids read for the land's octrees", drawn.trees, drawn.far, forest.bytes as f64 / 1e6, (bake::count() * bake::FAR_BYTES) as f64 / 1e6, forest.took, bake::grids_read() as f64 / 1e6);
        let (kept, frame) = r.tree_bytes();
        println!("the trees' buffers on the graphics card: {:.0} MB kept, {:.0} MB for a frame's", kept as f64 / 1e6, frame as f64 / 1e6);
        println!("by level, trees and thousands of triangles: {}", forest.by_level().iter().map(|(trees, triangles)| format!("{trees}/{}", triangles / 1000)).collect::<Vec<_>>().join(" "));
    }
    if let Some([mesh, light, display, trees]) = r.pass_ms() {
        println!("the graphics card's time: mesh pass {mesh:.2} ms, light pass {light:.2} ms, display pass {display:.2} ms, the trees chosen {trees:.2} ms");
    }
    write_png(file, width, height, &r.read_image());
    println!("wrote {file}");
}

/// A picture, three bytes a pixel, written to `file`.
fn write_png(file: &str, width: u32, height: u32, image: &[u8]) {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(file).expect("create the picture's file")), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(image).unwrap();
}

/// The game's own folder in the user's data folder: the save and the world.
fn data_folder() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    let (folder, before) = (data.join("karst-core"), data.join("karst8"));
    // (The program was called karst8: what was played then is gone on with.)
    if !folder.exists() && before.exists() && let Err(said) = std::fs::rename(&before, &folder) {
        refuse(format!("{} could not be moved to {}: {said}", before.display(), folder.display()));
    }
    Some(folder)
}

/// The game, or the viewer (viewer.rs), as the command line says.
pub fn run(viewer: bool) {
    let args: Vec<String> = std::env::args().collect();
    known(&args);
    // (Karst's start: on the slope above the lake.)
    let cam = numbers(&args, "--cam", 5).unwrap_or(vec![-92.0, 1.8, 461.0, -0.62, 0.03]);
    let sun = numbers(&args, "--sun", 2).unwrap_or(vec![-2.2, 0.45]);
    match arg::<String>(&args, "--scene").as_deref() {
        None => {}
        Some("clutter") => terrain::CLUTTER.store(true, std::sync::atomic::Ordering::Relaxed),
        Some(other) => panic!("no scene is called {other}"),
    }
    // (A wood to try loading on: so many trees round the start, one to a square of so many metres.)
    if let Some(count) = arg::<usize>(&args, "--forest") {
        trees::plant(count, cam[0] * 100.0, cam[2] * 100.0, arg::<f32>(&args, "--spacing").unwrap_or(8.0) * 100.0);
    }
    // (How many chunks wide the rings are, the finest first and the last for all after it; or a name for such a list.)
    if let Some(asked) = arg::<String>(&args, "--rings") {
        let named = rings::NAMED.iter().find(|named| named.0 == asked).map(|named| named.1.to_vec());
        let names = rings::NAMED.map(|named| named.0).join(", ");
        let wide = named.or_else(|| asked.split(',').map(|v| v.trim().parse().ok()).collect::<Option<Vec<i32>>>());
        let wide = wide.unwrap_or_else(|| refuse(format!("--rings {asked}: it takes whole numbers with commas between, or {names}")));
        rings::set(&wide).unwrap_or_else(|said| refuse(format!("--rings {asked}: {said}")));
    }
    let shadows = arg::<String>(&args, "--shadows").map(|asked| gpu::SHADOWS.iter().position(|named| named.0 == asked).unwrap_or_else(|| refuse(format!("--shadows {asked}: not one of {}", gpu::SHADOWS.map(|named| named.0).join(", ")))));
    let mut start = Start { cam, sun, hour: arg(&args, "--hour"), month: arg(&args, "--month").unwrap_or(5.5), weather: arg(&args, "--weather"), temp: arg(&args, "--temp"), haze: [arg(&args, "--mist"), arg(&args, "--fog"), arg(&args, "--rays")], cache: (arg::<usize>(&args, "--cache").unwrap_or(CACHE_MB) << 20, arg::<u64>(&args, "--parked").unwrap_or(PARKED_MB) << 20), viewer: None, resume: false, detail: false, shadows, without: without(&args) };
    if viewer {
        // (Its scene in place of the land; a clock that runs, at ten in
        // the morning, and a clear sky, if nothing else is asked.)
        terrain::VIEWER.store(true, std::sync::atomic::Ordering::Relaxed);
        start.cam = vec![0.0, 1.0, 0.0, 0.0, 0.0];
        start.hour = start.hour.or(Some(10.0));
        start.weather = start.weather.or(Some(0.0));
        start.viewer = Some(viewer::Viewer::new(&args));
    }
    // The save: the game's own in a window, and none without one, unless a folder is named.
    let picture_asked = flag(&args, "--screenshot");
    let folder = arg::<String>(&args, "--save").map(PathBuf::from).or_else(|| data_folder().filter(|_| !picture_asked).map(|data| data.join("save")));
    // The world's own store, before any land is made: what is in it is part of the land.
    if !viewer {
        let world = arg::<String>(&args, "--world").map(PathBuf::from).or_else(|| data_folder().map(|data| data.join("world")));
        store::open(&world.unwrap_or_else(|| refuse("--world: where the world is kept has to be said, there is no home folder".into())), true).unwrap_or_else(|said| refuse(said));
        if flag(&args, "--edit-world") {
            store::edit_world();
        }
        if let Some(arch) = numbers(&args, "--arch", 4) {
            let (x, z) = (arch[0] * 100.0, arch[1] * 100.0);
            let t = Instant::now();
            let finest = (arch[3].max(1.0).log2().round() as usize).min(rings::RINGS - 1);
            let (chunks, bytes) = shapes::arch(x, terrain::height(x as i32, z as i32) as f64, z, arch[2] as f32 * 100.0, finest);
            println!("an arch of {} m kept in the world: {chunks} chunks, {:.1} MB, in {:.1} s", arch[2], bytes as f64 / 1e6, t.elapsed().as_secs_f64());
        }
    }
    if let Some(tree) = arg::<String>(&args, "--plant") {
        let said: Vec<&str> = tree.split(',').map(str::trim).collect();
        let kind = trees::Species::ALL.into_iter().find(|kind| said[0].eq_ignore_ascii_case(&format!("{kind:?}")) || said[0].replace('-', "").eq_ignore_ascii_case(&format!("{kind:?}")));
        let number = |i: usize, or: f64| said.get(i).map_or(Some(or), |v| v.parse().ok());
        match (kind, number(1, f64::NAN), number(2, f64::NAN), number(3, 1.0), number(4, 1.0), number(5, 4.0)) {
            (Some(species), Some(x), Some(z), Some(seed), Some(age), Some(clear)) if x.is_finite() && z.is_finite() => {
                let planted = store::plant(trees::Planted { species, seed: seed as u32, age: age as f32, x: x * 100.0, z: z * 100.0, clear: clear as f32 * 100.0 });
                assert!(planted, "--plant is for the game: the tree is kept in its world");
                store::written(false);
            }
            _ => panic!("--plant wants kind,x,z and may have seed,age,clear: not {tree}"),
        }
    }
    if let Some(folder) = folder.filter(|_| !viewer) {
        if let Err(said) = store::open(&folder, false) {
            eprintln!("{said}. Nothing will be kept.");
        }
        // (Where it says, not where the save does, if a place is asked for.)
        start.resume = !flag(&args, "--cam");
        start.detail = !flag(&args, "--rings");
    }
    match (arg::<String>(&args, "--screenshot"), viewer) {
        (Some(file), _) => picture(start, &args, &file),
        (None, true) => viewer::run(start),
        (None, false) => window::run(start),
    }
}
