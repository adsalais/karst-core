//! The camera and the world round it: what the window and the pictures share.

use crate::gpu::{Drawn, Renderer, View};
use crate::hud::{Loading, Screen};
use crate::rings;
use crate::stream::Streamer;
use crate::terrain;
use crate::walk::Walker;
use glam::{DVec3, Vec3};
use std::time::Duration;

/// The angle the picture shows, top to bottom.
const FOV_Y: f32 = 70.0 * std::f32::consts::PI / 180.0;

/// How wide a ring's window must be (chunks) for pictures up to `height`
/// pixels high, with a cell of the next ring `pixels` wide where a ring
/// hands over.
pub fn ring_width(height: u32, pixels: f32) -> i32 {
    rings::width_for(rings::hand_over(FOV_Y, height, pixels))
}

pub struct Game {
    /// The eye (cm), and where it looks (radians).
    pub eye: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// The sun: which way round from north it stands, and how high (radians).
    pub sun: (f32, f32),
    /// On foot, or flying.
    pub walk: bool,
    /// How wide on the screen (pixels) a cell of the next ring is where a ring hands over to it.
    pixels: f32,
    /// How far (in its cells) a ring hands over to the next, in the picture last drawn.
    pub hand_over: f32,
    walker: Walker,
    /// The octrees themselves are drawn, not their meshes.
    pub voxels: bool,
    /// What each ray toward the sun cost is drawn, not the picture.
    pub steps: bool,
    /// A ray toward the sun for every pixel, not for one in four and where those disagree.
    pub every_pixel: bool,
    pub streamer: Streamer,
    /// The world is still loading for the first time.
    loading: bool,
    /// The most columns that were waiting at once while it did.
    most_waiting: usize,
    /// (Pictures) the loading screen held at this much done: 1 is ready.
    pub held_at: Option<f32>,
    /// The loading screen has been left: the game is on.
    pub entered: bool,
    /// How much of the loading screen is still over the picture (1, then fading to 0).
    veil: f32,
    /// The readout is shown, and what it says (written again every few frames).
    pub readout: bool,
    /// The mark at the middle of the window is shown.
    pub crosshair: bool,
    lines: Vec<String>,
    frames: u32,
    /// A frame's time, smoothed (ms).
    frame_ms: f32,
    drawn: Drawn,
}

/// The land's height as it is generated (cm). Only for placing the camera
/// before anything is loaded, and for saying where it is in the same
/// terms: what is in the way is asked of the octrees (walk.rs).
fn ground(x: f64, z: f64) -> f64 {
    terrain::height(x.floor() as i32, z.floor() as i32) as f64
}

impl Game {
    /// With the eye at x and z (metres) and `above` metres over the
    /// ground, for pictures up to `height` pixels high (see `ring_width`).
    pub fn new(x: f64, above: f64, z: f64, yaw: f32, pitch: f32, sun: (f32, f32), height: u32, pixels: f32) -> Game {
        let (x, z) = (x * 100.0, z * 100.0);
        Game { eye: DVec3::new(x, ground(x, z) + above * 100.0, z), yaw, pitch, sun, walk: false, pixels, hand_over: 0.0, walker: Walker::default(), voxels: false, steps: false, every_pixel: false, streamer: Streamer::new(ring_width(height, pixels)), loading: true, most_waiting: 0, held_at: None, entered: false, veil: 1.0, readout: false, crosshair: false, lines: Vec::new(), frames: 0, frame_ms: 0.0, drawn: Drawn::default() }
    }

    /// The ways the camera looks, to its right and up.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = Vec3::new(self.pitch.cos() * self.yaw.sin(), self.pitch.sin(), self.pitch.cos() * self.yaw.cos());
        let right = forward.cross(Vec3::Y).normalize();
        (forward, right, right.cross(forward))
    }

    /// The mouse has moved by this many dots.
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.0025;
        self.pitch = (self.pitch - dy * 0.0025).clamp(-1.55, 1.55);
    }

    /// Goes on foot, or flies.
    pub fn set_walk(&mut self, walk: bool) {
        self.walk = walk;
        self.walker.reset();
    }

    /// Moves for `dt` seconds toward `way` at `speed` (cm/s). On foot the
    /// walker goes level, falls, is stopped by what is in the octrees, and
    /// jumps if `jump`; flying, the eye goes straight where it is sent.
    pub fn go(&mut self, way: Vec3, speed: f32, jump: bool, dt: f32) {
        if !self.walk {
            self.eye += (way.normalize_or_zero() * speed * dt).as_dvec3();
            return;
        }
        // (Not where the world has not arrived yet: one waits for it.)
        if self.streamer.distance(self.eye).is_some() {
            let wish = Vec3::new(way.x, 0.0, way.z).normalize_or_zero() * speed;
            let world = |p| self.streamer.distance(p).unwrap_or(1.0) as f64;
            self.eye = self.walker.step(&world, self.eye, wish.as_dvec3(), jump, dt as f64);
        }
    }

    /// How high the eye is above the land as it is generated (cm): what `--cam` takes.
    fn above_ground(&self) -> f64 {
        self.eye.y - ground(self.eye.x, self.eye.z)
    }

    /// Is everything first asked for there? (Then the loading screen can be left.)
    pub fn ready(&self) -> bool {
        !self.loading
    }

    /// The loading screen, while it shows: from the start until everything
    /// first asked for has arrived, then until it has been left and has faded.
    fn loading_screen(&mut self, dt: f32) -> Option<Loading> {
        let waiting = self.streamer.outstanding();
        self.most_waiting = self.most_waiting.max(waiting);
        if self.loading && waiting == 0 && self.frames > 2 {
            self.loading = false;
        }
        if self.entered {
            self.veil = (self.veil - dt / 0.7).max(0.0);
        }
        if let Some(done) = self.held_at {
            return Some(Loading { done, ready: done >= 1.0, veil: 1.0 });
        }
        (self.veil > 0.0).then(|| Loading { done: 1.0 - waiting as f32 / self.most_waiting.max(1) as f32, ready: !self.loading, veil: self.veil })
    }

    /// What the readout says.
    fn write_readout(&mut self, r: &Renderer) {
        let (_, chunks, _, bytes) = self.streamer.loaded();
        self.lines = vec![
            format!("FPS {:.0} / {:.1} MS", 1000.0 / self.frame_ms.max(0.01), self.frame_ms),
            r.pass_ms().map_or("NO GPU PASS TIMERS".into(), |ms| format!("MESH {:.1} LIGHT {:.1}", ms[0], ms[1])),
            format!("TRIS {:.2}M IN {}", self.drawn.triangles as f64 / 1e6, self.drawn.chunks),
            format!("{chunks} CHUNKS {:.0}MB", bytes as f64 / 1e6),
            format!("WAITING {} {}", self.streamer.outstanding(), if self.walk { "WALK" } else { "FLY" }),
            // Where you stand and look, in the order --cam takes them.
            format!("{:.1} {:.1} {:.1}", self.eye.x / 100.0, self.above_ground() / 100.0, self.eye.z / 100.0),
            format!("DIR {:.2} {:.2}", self.yaw, self.pitch),
            format!("SUN {:.2} {:.2}", self.sun.0, self.sun.1),
            // How far the finest ring reaches (m), and how many chunks wide a ring's window is.
            format!("RING {:.2}M / {}", self.hand_over / 100.0, self.streamer.width),
        ];
    }

    /// Brings the world to where the eye is and draws it, `dt` seconds
    /// after the frame before.
    pub fn draw(&mut self, r: &mut Renderer, dt: f32) -> Drawn {
        self.frames += 1;
        self.frame_ms += (dt * 1000.0 - self.frame_ms) * if self.frame_ms == 0.0 { 1.0 } else { 0.1 };
        // (Never further than the rings' windows have room for: a window made larger than the screen it was opened on.)
        self.hand_over = rings::hand_over(FOV_Y, r.height, self.pixels).min(rings::most_in(self.streamer.width));
        self.streamer.set_camera(self.eye, self.hand_over);
        // (While it loads, nearly all of each frame goes to taking in chunks: the world is not drawn until it is all there.)
        self.streamer.pump(r, Duration::from_millis(if self.loading { 40 } else { 4 }));
        let loading = self.loading_screen(dt);
        if self.readout && self.frames % 8 == 1 {
            self.write_readout(r);
        }
        let (forward, _, up) = self.basis();
        let (azimuth, elevation) = self.sun;
        let sun = Vec3::new(elevation.cos() * azimuth.sin(), elevation.sin(), elevation.cos() * azimuth.cos());
        let view = View { eye: self.eye, forward, up, fov_y: FOV_Y, hand_over: self.hand_over, sun, voxels: self.voxels, steps: self.steps, every_pixel: self.every_pixel };
        let draws = if self.loading { Vec::new() } else { self.streamer.draws() };
        let screen = Screen { crosshair: loading.is_none() && self.held_at.is_none() && self.crosshair, loading, readout: self.readout.then_some(&self.lines[..]) };
        self.drawn = r.render(&view, &self.streamer.windows, &draws, &screen);
        self.drawn
    }
}
