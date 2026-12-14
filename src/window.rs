//! The window: the keys and the mouse, and a frame after another.

use crate::game::Game;
use crate::gpu::Renderer;
use crate::hud;
use glam::Vec3;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

struct App {
    game: Game,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    /// The keys held down.
    keys: HashSet<KeyCode>,
    /// The mouse turns the camera.
    grabbed: bool,
    /// The system sends the mouse's own movements (if not, the pointer's are used).
    raw_motion: bool,
    last_cursor: Option<(f64, f64)>,
    last_frame: Instant,
}

impl App {
    fn set_grab(&mut self, grab: bool) {
        let Some(w) = &self.window else { return };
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
    }

    fn on_key(&mut self, code: KeyCode) {
        if !self.game.entered {
            // The loading screen: only Space does anything, once it is ready.
            if code == KeyCode::Space && self.game.ready() {
                self.game.entered = true;
                self.set_grab(true);
            }
            return;
        }
        match code {
            KeyCode::KeyV => self.game.voxels = !self.game.voxels,
            KeyCode::F1 => self.game.readout = !self.game.readout,
            KeyCode::Tab => self.set_grab(!self.grabbed),
            KeyCode::Escape => self.set_grab(false),
            KeyCode::KeyF => {
                self.game.walk = !self.game.walk;
                self.game.go(Vec3::ZERO);
            }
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
        let mut way = flat * axis(KeyCode::KeyW, KeyCode::KeyS) + right * axis(KeyCode::KeyD, KeyCode::KeyA);
        let mut speed = 300.0;   // cm a second
        if self.game.walk {
            speed *= if held(KeyCode::ShiftLeft) { 2.4 } else { 1.0 };
        } else {
            way += Vec3::Y * axis(KeyCode::Space, KeyCode::KeyC);
            speed *= if held(KeyCode::ShiftLeft) { 10.0 } else { 1.0 } * if held(KeyCode::ControlLeft) { 100.0 } else { 1.0 };
        }
        let (turn, rise) = (axis(KeyCode::ArrowRight, KeyCode::ArrowLeft), axis(KeyCode::ArrowUp, KeyCode::ArrowDown));
        if way != Vec3::ZERO {
            self.game.go(way.normalize() * speed * dt);
        }
        let sun = &mut self.game.sun;
        *sun = (sun.0 + turn * 0.6 * dt, (sun.1 + rise * 0.6 * dt).clamp(-0.3, 1.55));
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("karst8").with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())));
        self.renderer = Some(Renderer::new(instance, Some(window.clone()), size.width.max(1), size.height.max(1)));
        self.window = Some(window);
        println!("{}", hud::KEYS.join("\n").to_lowercase());
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
            }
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
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if self.game.entered && !self.grabbed => self.set_grab(true),
            WindowEvent::CursorMoved { position, .. } => {
                // For systems that do not send the mouse's own movements.
                if self.grabbed
                    && !self.raw_motion
                    && let Some((x, y)) = self.last_cursor
                {
                    self.game.look((position.x - x) as f32, (position.y - y) as f32);
                }
                self.last_cursor = Some((position.x, position.y));
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                self.update(dt.min(0.1));
                if let Some(r) = &mut self.renderer {
                    self.game.draw(r, dt);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.grabbed
        {
            self.raw_motion = true;
            self.game.look(delta.0 as f32, delta.1 as f32);
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

/// Opens the window and runs until it is closed.
pub fn run(mut game: Game) {
    (game.readout, game.crosshair) = (true, true);
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App { game, window: None, renderer: None, keys: HashSet::new(), grabbed: false, raw_motion: false, last_cursor: None, last_frame: Instant::now() };
    event_loop.run_app(&mut app).expect("run");
}
