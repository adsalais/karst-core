//! The camera and the world round it: what the window and the pictures share.

use crate::gpu::{Drawn, Renderer, View};
use crate::stream::Streamer;
use crate::terrain;
use glam::{DVec3, Vec3};
use std::time::Duration;

/// How high the eye is above the ground on foot (cm).
const EYE: f64 = 170.0;

pub struct Game {
    /// The eye (cm), and where it looks (radians).
    pub eye: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// The sun: which way round from north it stands, and how high (radians).
    pub sun: (f32, f32),
    /// On foot, or flying.
    pub walk: bool,
    pub streamer: Streamer,
}

fn ground(x: f64, z: f64) -> f64 {
    terrain::height(x.floor() as i32, z.floor() as i32) as f64
}

impl Game {
    /// With the eye at x and z (metres) and `above` metres over the ground.
    pub fn new(x: f64, above: f64, z: f64, yaw: f32, pitch: f32, sun: (f32, f32)) -> Game {
        let (x, z) = (x * 100.0, z * 100.0);
        Game { eye: DVec3::new(x, ground(x, z) + above * 100.0, z), yaw, pitch, sun, walk: false, streamer: Streamer::new() }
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

    /// Moves the eye by `by` (cm). On foot it stays at a walker's height
    /// over the ground.
    pub fn go(&mut self, by: Vec3) {
        self.eye += by.as_dvec3();
        if self.walk {
            self.eye.y = ground(self.eye.x, self.eye.z) + EYE;
        }
    }

    /// Brings the world to where the eye is, taking in new chunks for at
    /// most `budget`, and draws it.
    pub fn draw(&mut self, r: &mut Renderer, budget: Duration) -> Drawn {
        self.streamer.set_camera(self.eye);
        self.streamer.pump(r, budget);
        let (forward, _, up) = self.basis();
        let (azimuth, elevation) = self.sun;
        let sun = Vec3::new(elevation.cos() * azimuth.sin(), elevation.sin(), elevation.cos() * azimuth.cos());
        let view = View { eye: self.eye, forward, up, fov_y: 70f32.to_radians(), sun };
        r.render(&view, &self.streamer.windows, &self.streamer.draws())
    }
}
