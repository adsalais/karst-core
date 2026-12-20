//! The window: the keys and the mouse, and a frame after another.

use crate::Start;
use crate::game::Game;
use crate::gpu::Renderer;
use crate::hud;
use glam::Vec3;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// The game in its window, once the window is open.
struct Play {
    game: Game,
    window: Arc<Window>,
    renderer: Renderer,
    /// The keys held down.
    keys: HashSet<KeyCode>,
    /// The mouse turns the camera.
    grabbed: bool,
    /// The system sends the mouse's own movements (if not, the pointer's are used).
    raw_motion: bool,
    last_cursor: Option<(f64, f64)>,
    /// The slider the mouse is dragging.
    drag: Option<usize>,
    last_frame: Instant,
}

impl Play {
    fn set_grab(&mut self, grab: bool) {
        let w = &self.window;
        if grab {
            if w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined)).is_err() {
                // Mouse look still works, the pointer just isn't held inside the window.
                println!("note: this system did not allow capturing the pointer");
            }
        } else {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
        }
        w.set_cursor_visible(!grab);
        self.grabbed = grab;
        self.last_cursor = None;
        self.drag = None;
        // (The sliders show while the mouse is free.)
        self.game.sliders = !grab;
    }

    /// The mouse is on a slider, or dragging one: sets what the slider
    /// stands for. `press`: the button has just gone down.
    fn slide(&mut self, press: bool) -> bool {
        let size = self.window.inner_size();
        self.game.slide_at((size.width, size.height), self.last_cursor, &mut self.drag, press)
    }

    fn on_key(&mut self, code: KeyCode) {
        if !self.game.entered {
            // The loading screen, once it is ready: Space goes in. With
            // a game to go on with, N asks for a new one, N again
            // takes the save away and starts it, and Esc keeps it.
            match code {
                KeyCode::Space if self.game.ready() => {
                    self.game.entered = true;
                    self.set_grab(true);
                }
                KeyCode::KeyN if self.game.ready() && self.game.saved && !self.game.erasing => self.game.erasing = true,
                KeyCode::KeyN if self.game.erasing => self.game.new_game(),
                KeyCode::Escape => self.game.erasing = false,
                _ => {}
            }
            return;
        }
        match code {
            KeyCode::KeyV => self.game.voxels = !self.game.voxels,
            KeyCode::KeyR => self.game.steps = !self.game.steps,
            KeyCode::KeyP => self.game.every_pixel = !self.game.every_pixel,
            KeyCode::KeyT => self.game.taa = !self.game.taa,
            KeyCode::KeyX => self.game.exposure = !self.game.exposure,
            // (The weather goes its own way again, after the slider held it.)
            KeyCode::KeyY => self.game.weather.manual = None,
            KeyCode::F1 => self.game.readout = !self.game.readout,
            KeyCode::Tab => self.set_grab(!self.grabbed),
            KeyCode::Escape => self.set_grab(false),
            KeyCode::KeyF => self.game.set_walk(!self.game.walk),
            _ => {}
        }
    }

    /// Moves the camera and the sun by the keys held down, for `dt` seconds.
    fn update(&mut self, dt: f32) {
        if !self.game.entered {
            return;
        }
        let held = |code| self.keys.contains(&code);
        let axis = |plus, minus| held(plus) as i32 as f32 - held(minus) as i32 as f32;
        let (forward, right, _) = self.game.basis();
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        // (On foot, forward is along the ground; flying, it is the way the camera looks, up or down as well.)
        let ahead = if self.game.walk { flat } else { forward };
        let mut way = ahead * axis(KeyCode::KeyW, KeyCode::KeyS) + right * axis(KeyCode::KeyD, KeyCode::KeyA);
        let mut speed = 300.0;   // cm a second
        if self.game.walk {
            speed *= if held(KeyCode::ShiftLeft) { 2.4 } else { 1.0 };
        } else {
            way += Vec3::Y * axis(KeyCode::Space, KeyCode::KeyC);
            speed *= if held(KeyCode::ShiftLeft) { 10.0 } else { 1.0 } * if held(KeyCode::ControlLeft) { 100.0 } else { 1.0 };
        }
        let (turn, rise) = (axis(KeyCode::ArrowRight, KeyCode::ArrowLeft), axis(KeyCode::ArrowUp, KeyCode::ArrowDown));
        self.game.go(way, speed, held(KeyCode::Space), dt);
        if turn != 0.0 || rise != 0.0 {
            // (The arrows place the sun by hand: the clock no longer does.)
            self.game.hour = None;
            let sun = &mut self.game.sun;
            *sun = (sun.0 + turn * 0.6 * dt, (sun.1 + rise * 0.6 * dt).clamp(-0.3, 1.55));
        }
    }
}

impl Play {
    /// Opens the window. The rings are made wide enough for the whole
    /// screen it is on, so that it can be made as large as the screen.
    fn open(el: &ActiveEventLoop, start: &Start) -> Play {
        let attrs = Window::default_attributes().with_title("karst8").with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let size = window.inner_size();
        let screen = window.current_monitor().map_or(size.height, |m| m.size().height).max(size.height);
        let mut game = start.game(screen);
        (game.readout, game.crosshair, game.clock, game.sliders) = (true, true, true, true);
        // (On foot, unless the game gone on with was left flying.)
        if !game.saved {
            game.set_walk(true);
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())));
        let renderer = Renderer::new(instance, Some(window.clone()), size.width.max(1), size.height.max(1), game.streamer.width);
        game.take_trees();
        println!("{}", hud::KEYS.join("\n").to_lowercase());
        Play { game, window, renderer, keys: HashSet::new(), grabbed: false, raw_motion: false, last_cursor: None, drag: None, last_frame: Instant::now() }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => self.renderer.resize(size.width, size.height),
            WindowEvent::Focused(false) => self.keys.clear(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            // (The Space that leaves the loading screen is not also a move.)
                            let playing = self.game.entered;
                            if !event.repeat {
                                self.on_key(code);
                            }
                            if playing {
                                self.keys.insert(code);
                            }
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            // With the mouse free, a slider can be dragged; a click anywhere else takes the mouse.
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if self.game.entered && !self.grabbed => {
                if !self.slide(true) {
                    self.set_grab(true);
                }
            }
            // With the mouse taken, the left button digs and the right one builds, where the middle of the window looks.
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } if self.game.entered && self.grabbed && matches!(button, MouseButton::Left | MouseButton::Right) => {
                self.game.click(button == MouseButton::Right);
            }
            WindowEvent::MouseWheel { delta, .. } if self.game.entered => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if up != 0.0 {
                    self.game.resize_brush(up > 0.0);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, .. } => self.drag = None,
            WindowEvent::CursorMoved { position, .. } => {
                // For systems that do not send the mouse's own movements.
                if self.grabbed
                    && !self.raw_motion
                    && let Some((x, y)) = self.last_cursor
                {
                    self.game.look((position.x - x) as f32, (position.y - y) as f32);
                }
                self.last_cursor = Some((position.x, position.y));
                if self.drag.is_some() {
                    self.slide(false);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                self.update(dt.min(0.1));
                self.game.draw(&mut self.renderer, dt);
            }
            _ => {}
        }
    }

    /// The mouse itself has moved.
    fn mouse_moved(&mut self, dx: f64, dy: f64) {
        if self.grabbed {
            self.raw_motion = true;
            self.game.look(dx as f32, dy as f32);
        }
    }
}

struct App {
    start: Start,
    play: Option<Play>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.play.is_none() {
            self.play = Some(Play::open(el, &self.start));
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(play) = &mut self.play {
            play.window_event(el, event);
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let (Some(play), DeviceEvent::MouseMotion { delta }) = (&mut self.play, event) {
            play.mouse_moved(delta.0, delta.1);
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(play) = &self.play {
            play.window.request_redraw();
        }
    }
}

/// Opens the window and runs until it is closed.
pub fn run(start: Start) {
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut App { start, play: None }).expect("run");
}
