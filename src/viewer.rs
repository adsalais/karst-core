//! The texture viewer (the program `karst8_textures`): one ground at a
//! time on a flat floor, a cube and a ball, drawn by the game's own
//! renderer, to look at a texture and change it without loading the world.
//!
//! The scene is terrain.rs's (`VIEWER`): there is no land, only a floor
//! some metres wide with the cube and the ball on it, so that only the
//! few chunks they are in are made. Which ground is shown is told to the shader (mesh.wgsl), not
//! written in the voxels: choosing another loads nothing.
//!
//! Mouse
//!   Left           choose a texture in the list; drag a slider: the time
//!                  of day, the date, the weather, the temperature, and how
//!                  much snow lies (cm)
//!   Right, held    turn round the scene
//!   Wheel          nearer / further
//! Keys
//!   1 to 4         choose a texture
//!   T              the frames blended into one another / each as it is drawn
//!   F1             readout
//!   Esc            leave
//!
//! Options (and --hour, --month, --weather, --temp, --pixels, --screenshot,
//! --width, --height, --frames, --no-taa, --ui, --overlay as in the game)
//!   --texture NAME             grass, rock, sand or snow
//!   --orbit " yaw,pitch,m"     where from: the angles in radians, and how far (metres)
//!   --snow CM                  how much snow lies

use crate::Start;
use crate::game::Game;
use crate::gpu::Renderer;
use crate::hud;
use crate::terrain::{FLOOR, GRASS, ROCK, SAND, SNOW};
use glam::DVec3;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// The textures, as the list names them, and the ground each is.
pub const TEXTURES: [(&str, u8); 4] = [("GRASS", GRASS), ("ROCK", ROCK), ("SAND", SAND), ("SNOW", SNOW)];

/// How many rings the viewer loads: to cells of 32 cm, which reach
/// further than the camera goes.
pub const RINGS: usize = 6;
/// The nearest and the furthest the camera goes from what it looks at (cm).
const NEAREST: f32 = 40.0;
const FURTHEST: f32 = 15000.0;

/// The camera: round the middle of the scene, this far from it.
#[derive(Clone, Copy)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub far: f32,
}

impl Orbit {
    /// What the camera looks at: between the cube and the ball, at half their height.
    fn middle() -> DVec3 {
        DVec3::new(0.0, FLOOR as f64 + 50.0, 0.0)
    }

    /// Turns by this many dots of the mouse.
    fn turn(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.005;
        self.pitch -= dy * 0.005;
    }

    /// Puts the game's camera there. (Never under the floor: the camera
    /// looks up from just over it at the lowest.)
    pub fn place(&mut self, game: &mut Game) {
        self.far = self.far.clamp(NEAREST, FURTHEST);
        self.pitch = self.pitch.clamp(-1.5, ((50.0 - 8.0) / self.far).min(1.0).asin());
        (game.yaw, game.pitch) = (self.yaw, self.pitch);
        let (forward, _, _) = game.basis();
        game.eye = Self::middle() - forward.as_dvec3() * self.far as f64;
    }
}

/// What the viewer starts with, as the command line says.
pub struct Viewer {
    pub orbit: Orbit,
    /// Which of `TEXTURES`.
    pub picked: usize,
    /// How much snow lies (cm).
    pub snow: f32,
}

impl Viewer {
    pub fn new(args: &[String]) -> Viewer {
        let name: Option<String> = crate::arg(args, "--texture");
        let picked = name.map_or(0, |n| TEXTURES.iter().position(|t| t.0.eq_ignore_ascii_case(&n)).unwrap_or_else(|| panic!("no texture is called {n}")));
        let orbit = crate::numbers(args, "--orbit", 3).unwrap_or(vec![0.5, -0.35, 4.5]);
        Viewer { orbit: Orbit { yaw: orbit[0] as f32, pitch: orbit[1] as f32, far: orbit[2] as f32 * 100.0 }, picked, snow: crate::arg(args, "--snow").unwrap_or(0.0) }
    }

    /// Makes `game` the viewer's: its scene is terrain.rs's (set before the game was made).
    pub fn set(&self, game: &mut Game) {
        game.viewer = Some(self.picked);
        game.weather.snow_held = Some(self.snow);
        let mut orbit = self.orbit;
        orbit.place(game);
    }
}

/// The viewer in its window.
struct Show {
    game: Game,
    orbit: Orbit,
    window: Arc<Window>,
    renderer: Renderer,
    cursor: Option<(f64, f64)>,
    /// The right button is held: the mouse turns the camera.
    turning: bool,
    /// The slider the mouse is dragging.
    drag: Option<usize>,
    last_frame: Instant,
}

impl Show {
    fn open(el: &ActiveEventLoop, start: &Start) -> Show {
        let attrs = Window::default_attributes().with_title("karst8 textures").with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let size = window.inner_size();
        let screen = window.current_monitor().map_or(size.height, |m| m.size().height).max(size.height);
        let mut game = start.game(screen);
        (game.clock, game.sliders) = (true, true);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())));
        let renderer = Renderer::new(instance, Some(window.clone()), size.width.max(1), size.height.max(1), game.streamer.width);
        let orbit = start.viewer.as_ref().expect("the viewer's start").orbit;
        Show { game, orbit, window, renderer, cursor: None, turning: false, drag: None, last_frame: Instant::now() }
    }

    /// The left button on a slider, or dragging one. `press`: it has just gone down.
    fn slide(&mut self, press: bool) -> bool {
        let (Some((x, y)), size) = (self.cursor, self.window.inner_size()) else { return false };
        let Some((slider, along)) = hud::slider_at(size.width, size.height, x, y, if press { None } else { self.drag }, hud::SLIDERS.len()) else { return false };
        self.game.slide(slider, along);
        self.drag = Some(slider);
        true
    }

    fn window_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => self.renderer.resize(size.width, size.height),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => match event.physical_key {
                PhysicalKey::Code(KeyCode::Escape) => el.exit(),
                PhysicalKey::Code(KeyCode::KeyT) => self.game.taa = !self.game.taa,
                PhysicalKey::Code(KeyCode::F1) => self.game.readout = !self.game.readout,
                PhysicalKey::Code(code) => {
                    if let Some(k) = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4].iter().position(|c| *c == code) {
                        self.game.viewer = Some(k);
                    }
                }
                _ => {}
            },
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } => self.turning = state == ElementState::Pressed,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let size = self.window.inner_size();
                if let Some(k) = self.cursor.and_then(|(x, y)| hud::texture_at(size.height, x, y)) {
                    self.game.viewer = Some(k);
                } else {
                    self.slide(true);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.drag = None,
            WindowEvent::CursorMoved { position, .. } => {
                if let (true, Some((x, y))) = (self.turning, self.cursor) {
                    self.orbit.turn((position.x - x) as f32, (position.y - y) as f32);
                }
                self.cursor = Some((position.x, position.y));
                if self.drag.is_some() {
                    self.slide(false);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // (A notch of the wheel: a tenth nearer or further.)
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.orbit.far *= 0.9f32.powf(notches);
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                // (No key is waited for: the scene shows as it arrives.)
                self.game.entered = true;
                self.orbit.place(&mut self.game);
                self.game.draw(&mut self.renderer, dt);
            }
            _ => {}
        }
    }
}

struct App {
    start: Start,
    show: Option<Show>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.show.is_none() {
            self.show = Some(Show::open(el, &self.start));
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(show) = &mut self.show {
            show.window_event(el, event);
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(show) = &self.show {
            show.window.request_redraw();
        }
    }
}

/// Opens the viewer's window and runs until it is closed.
pub fn run(start: Start) {
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut App { start, show: None }).expect("run");
}
