//! Walking: gravity and collision against the octrees, so that the ground,
//! the boulders and whatever comes to be in the world block or carry the
//! walker as they are.
//!
//! The walker is a column of sample points 1.75 m tall and 36 cm wide. It
//! asks one thing of the world: how far a place is from the surface.

use glam::DVec3;

/// How high the eye is above the feet (cm).
pub const EYE: f64 = 165.0;
/// The slowest the view goes to its place above the feet, cm/s: it follows
/// them smoothly, so that a step up does not jolt it, but never so slowly
/// that it does not arrive.
const EYE_LEAST: f64 = 20.0;
const RADIUS: f64 = 18.0;
/// The highest step taken without jumping.
const STEP_UP: f64 = 44.0;
/// The longest move made in one go, cm. Faster movement is split into
/// several such moves, so nothing thinner than the body can be skipped over
/// when falling fast or when a frame takes long.
const MAX_MOVE: f64 = 8.0;
/// Who swims has the feet this deep when left alone (the eye is 37 cm over the water), and stands or walks where it is less deep than the other.
const FLOATS: f64 = 128.0;
const WADES: f64 = 125.0;
/// How fast one swims, as a share of how fast one walks, and comes up (cm/s).
const SWIMS: f64 = 0.55;
const RISES: f64 = 60.0;

/// How far a place is from the surface (cm), negative inside. It need not
/// be told further than a little way: only whether it is that far.
pub type World<'a> = &'a dyn Fn(DVec3) -> f64;

#[derive(Default)]
pub struct Walker {
    /// Vertical speed, cm/s.
    vy: f64,
    on_ground: bool,
    /// The true height of the feet. The view follows it smoothly.
    feet_y: Option<f64>,
    /// In water too deep to stand in with the head out.
    pub swims: bool,
}

/// Is there room for the body with its feet at `feet`? (From above what it can step over.)
fn fits(world: World, feet: DVec3) -> bool {
    [STEP_UP + 4.0, 80.0, 120.0, 160.0, 174.0].iter().all(|&h| [(0.0, 0.0), (RADIUS, 0.0), (-RADIUS, 0.0), (0.0, RADIUS), (0.0, -RADIUS)].iter().all(|&(x, z)| world(feet + DVec3::new(x, h, z)) >= 0.0))
}

/// The height of the ground under the feet, if there is any between what
/// can be stepped up onto and just below them: the highest under the soles.
fn ground(world: World, feet: DVec3) -> Option<f64> {
    let mut best: Option<f64> = None;
    for (x, z) in [(0.0, 0.0), (RADIUS * 0.6, 0.0), (-RADIUS * 0.6, 0.0), (0.0, RADIUS * 0.6), (0.0, -RADIUS * 0.6)] {
        // Down from as high as can be stepped, by as much as the surface is far each time.
        let (mut y, mut above) = (feet.y + STEP_UP, None);
        while y > feet.y - 6.0 {
            let d = world(DVec3::new(feet.x + x, y, feet.z + z));
            if d < 0.0 {
                // (The surface is between this place and the one before: where the distance is nothing.)
                let top = above.map_or(y, |(y_above, d_above): (f64, f64)| y + (y_above - y) * -d / (d_above - d));
                best = Some(best.map_or(top, |b| b.max(top)));
                break;
            }
            above = Some((y, d));
            y -= d.max(0.5);
        }
    }
    best
}

impl Walker {
    /// Forgets the height of the feet and the fall (after flying).
    pub fn reset(&mut self) {
        *self = Walker::default();
    }

    /// Moves the walker whose eye is at `eye` for `dt` seconds: it wishes
    /// to go at `wish` (cm/s; up and down count in water alone) and to jump if `jump`. `water` is how high the water stands there, if there is any. Returns the eye.
    pub fn step(&mut self, world: World, water: Option<f64>, eye: DVec3, wish: DVec3, jump: bool, dt: f64) -> DVec3 {
        let mut feet = DVec3::new(eye.x, self.feet_y.unwrap_or(eye.y - EYE), eye.z);
        let fastest = wish.length().max(self.vy.abs() + 1500.0 * dt);
        let n = ((fastest * dt / MAX_MOVE).ceil() as usize).clamp(1, 64);
        for _ in 0..n {
            feet = self.substep(world, water.unwrap_or(f64::MIN), feet, wish, jump, dt / n as f64);
        }
        let first = self.feet_y.is_none();
        self.feet_y = Some(feet.y);
        let gap = feet.y + EYE - eye.y;
        let view = if first { feet.y + EYE } else { eye.y + gap.signum() * (gap.abs() * (dt * 14.0).min(1.0)).max(EYE_LEAST * dt).min(gap.abs()) };
        DVec3::new(feet.x, view, feet.z)
    }

    fn substep(&mut self, world: World, water: f64, mut feet: DVec3, wish: DVec3, jump: bool, dt: f64) -> DVec3 {
        self.swims = feet.y + WADES < water;
        let wish = if self.swims { wish * SWIMS } else { wish };
        // Level: each axis on its own, so that one slides along a wall.
        for d in [DVec3::new(wish.x * dt, 0.0, 0.0), DVec3::new(0.0, 0.0, wish.z * dt)] {
            if d != DVec3::ZERO && fits(world, feet + d) {
                feet += d;
            }
        }
        // Up and down.
        if self.swims {
            // (Left alone one comes up and floats. A fall into the water is slowed down within half a second.)
            let float = (water - FLOATS - feet.y) * 3.0;
            let to = if wish.y != 0.0 { wish.y.min(float.max(0.0)) } else { float.min(RISES) };
            self.vy += (to - self.vy) * (dt * 6.0).min(1.0);
            // (By a bank, out of the water with a jump.)
            if jump && self.on_ground {
                self.vy = 300.0;
            }
        } else {
            self.vy = (self.vy - 1500.0 * dt).max(-3000.0);
            if jump && self.on_ground {
                self.vy = 430.0;
            }
        }
        if self.vy > 0.0 && world(feet + DVec3::Y * (178.0 + self.vy * dt)) < 0.0 {
            self.vy = 0.0; // bumped the head
        }
        feet.y += self.vy * dt;
        self.on_ground = false;
        if self.vy <= 0.0
            && let Some(g) = ground(world, feet)
            && g >= feet.y - 0.5
        {
            feet.y = g;
            self.vy = 0.0;
            self.on_ground = true;
        }
        feet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level ground at height 0, with a step 30 cm high from x = 200 and a wall 150 cm high from x = 400.
    fn world(p: DVec3) -> f64 {
        let top = if p.x >= 400.0 { 150.0 } else if p.x >= 200.0 { 30.0 } else { 0.0 };
        (p.y - top).clamp(-1.0, 1.0)
    }

    fn walk(w: &mut Walker, mut eye: DVec3, wish: DVec3, seconds: f64) -> DVec3 {
        for _ in 0..(seconds * 60.0) as usize {
            eye = w.step(&world, None, eye, wish, false, 1.0 / 60.0);
        }
        eye
    }

    /// Water 5 m deep: one comes up and floats with the head out, dives, and comes up again.
    #[test]
    fn floats_and_dives() {
        let mut w = Walker::default();
        let mut eye = DVec3::new(0.0, 900.0, 0.0);
        let mut swim = |wish: DVec3, seconds: f64| {
            for _ in 0..(seconds * 60.0) as usize {
                eye = w.step(&world, Some(500.0), eye, wish, false, 1.0 / 60.0);
            }
            (eye.y, w.swims)
        };
        let (floats, swims) = swim(DVec3::ZERO, 10.0);
        assert!(swims && (floats - (500.0 - FLOATS + EYE)).abs() < 2.0, "floats with the eye at {floats}");
        let (dived, _) = swim(DVec3::new(0.0, -300.0, 0.0), 1.5);
        assert!(dived < 400.0, "dived to {dived}");
        let (up, _) = swim(DVec3::ZERO, 8.0);
        assert!((up - floats).abs() < 3.0, "came up to {up}");
    }

    #[test]
    fn falls_to_the_ground_steps_up_and_stops_at_a_wall() {
        let mut w = Walker::default();
        let eye = walk(&mut w, DVec3::new(0.0, 600.0, 0.0), DVec3::ZERO, 3.0);
        assert!(w.on_ground && (eye.y - EYE).abs() < 0.01, "stands at {}", eye.y - EYE);
        // Forward at a walk for 4 s: 12 m, were nothing in the way.
        let eye = walk(&mut w, eye, DVec3::new(300.0, 0.0, 0.0), 4.0);
        assert!((eye.y - EYE - 30.0).abs() < 0.01, "on the step: {}", eye.y - EYE);
        assert!(eye.x > 370.0 && eye.x < 400.0 - RADIUS + 0.01, "at the wall: {}", eye.x);
    }
}
