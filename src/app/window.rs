//! The window: the keys and the mouse, and a frame after another.

use crate::app::Start;
use crate::app::game::Game;
use crate::app::menu::Menu;
use crate::app::opening::{self, Opening};
use crate::gpu::Renderer;
use crate::gpu::canvas::Canvas;
use glam::Vec3;
use std::collections::HashSet;
use std::path::PathBuf;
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
        self.game.slide_at(self.size(), self.last_cursor, &mut self.drag, press)
    }

    fn size(&self) -> (u32, u32) {
        let size = self.window.inner_size();
        (size.width, size.height)
    }

    fn on_key(&mut self, code: KeyCode) {
        // (While the menu still covers the world there is nothing to press.)
        if self.game.cover.is_some() {
            return;
        }
        if !self.game.entered {
            return self.game.title_key(code, &mut self.renderer);
        }
        if self.game.map.is_some() {
            if matches!(code, KeyCode::Escape | KeyCode::Tab | KeyCode::KeyM) {
                self.game.turn_map();
            }
            return;
        }
        match code {
            KeyCode::KeyM => {
                self.set_grab(false);
                self.game.turn_map();
            }
            KeyCode::KeyV => self.game.voxels = !self.game.voxels,
            KeyCode::KeyR => self.game.steps = !self.game.steps,
            KeyCode::KeyT => self.game.taa = !self.game.taa,
            KeyCode::KeyX => self.game.exposure = !self.game.exposure,
            // (The weather goes its own way again, after the slider held it.)
            KeyCode::KeyY => self.game.weather.manual = None,
            KeyCode::F1 => self.game.readout = !self.game.readout,
            KeyCode::Tab | KeyCode::Escape => self.set_grab(false),
            KeyCode::KeyN => self.game.next_wonder(self.keys.contains(&KeyCode::ShiftLeft)),
            KeyCode::KeyF => self.game.set_walk(!self.game.walk),
            _ => {}
        }
    }

    /// Moves the camera and the sun by the keys held down, for `dt` seconds.
    fn update(&mut self, dt: f32) {
        if !self.game.entered || self.game.map.is_some() {
            return;
        }
        let held = |code| self.keys.contains(&code);
        let axis = |plus, minus| held(plus) as i32 as f32 - held(minus) as i32 as f32;
        let (forward, right, _) = self.game.basis();
        let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        // (On foot, forward is along the ground; flying, it is the way the camera looks, up or down as well.)
        let ahead = if self.game.walk && !self.game.swims() { flat } else { forward };
        let mut way = ahead * axis(KeyCode::KeyW, KeyCode::KeyS) + right * axis(KeyCode::KeyD, KeyCode::KeyA);
        let mut speed = 300.0;   // cm a second
        if self.game.walk {
            // (Up and down count for who swims alone.)
            way += Vec3::Y * axis(KeyCode::Space, KeyCode::KeyC);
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
    /// Begins the game in `window`.
    fn open(el: &ActiveEventLoop, window: Arc<Window>, start: &Start) -> Play {
        let size = window.inner_size();
        let mut game = start.game();
        let mut renderer = Renderer::new(instance(el), Some(window.clone()), size.width.max(1), size.height.max(1), start.without);
        opening::ready(start, &mut game, &mut renderer);
        Play::with(game, renderer, window)
    }

    fn with(game: Game, renderer: Renderer, window: Arc<Window>) -> Play {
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
                            // (The key that leaves the title screen is not also a move.)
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
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if !self.game.entered => {
                if let Some(at) = self.last_cursor.filter(|_| self.game.cover.is_none()) {
                    self.game.title_click(self.size(), at, &mut self.renderer);
                }
            }
            // With the mouse free, a slider can be dragged; a click anywhere else takes the mouse.
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if self.game.entered && !self.grabbed => {
                let (taken, gone) = self.last_cursor.map_or((false, false), |at| self.game.map_click(self.size(), at));
                if gone || (!taken && !self.slide(true)) {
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
            WindowEvent::MouseInput { state: ElementState::Released, .. } => {
                self.drag = None;
                self.game.let_go(&mut self.renderer);
            }
            WindowEvent::CursorMoved { position, .. } => {
                // For systems that do not send the mouse's own movements.
                if self.grabbed
                    && !self.raw_motion
                    && let Some((x, y)) = self.last_cursor
                {
                    self.game.look((position.x - x) as f32, (position.y - y) as f32);
                }
                self.last_cursor = Some((position.x, position.y));
                if !self.game.entered {
                    self.game.title_point(self.size(), (position.x, position.y));
                } else if self.drag.is_some() {
                    self.slide(false);
                } else if !self.grabbed {
                    self.game.map_point(self.size(), (position.x, position.y));
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                if self.game.goes_in() {
                    self.set_grab(true);
                }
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

/// The menu of worlds in the window, before there is a game (menu.rs).
struct Choosing {
    menu: Menu,
    /// (Before the window: it draws in it.)
    canvas: Canvas,
    window: Arc<Window>,
    cursor: (f64, f64),
    /// The world that was chosen, while it is opened.
    opening: Option<Opening>,
}

impl Choosing {
    /// The folder of a world, once one is to be played in.
    fn event(&mut self, el: &ActiveEventLoop, event: WindowEvent) -> Option<PathBuf> {
        let size = self.canvas.size;
        match event {
            WindowEvent::CloseRequested => {
                // (A world half opened is waited for: not with a window that answers nothing any more.)
                self.window.set_visible(false);
                el.exit();
            }
            WindowEvent::Resized(size) => self.canvas.resize((size.width, size.height)),
            // (One world is opened: nothing else can be asked for.)
            WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } if self.opening.is_some() => {}
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(text) = &event.text {
                    self.menu.typed(text);
                }
                if let PhysicalKey::Code(code) = event.physical_key {
                    return self.menu.key(code);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                self.menu.point(size, self.cursor);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => return self.menu.click(size, self.cursor),
            WindowEvent::RedrawRequested => {
                let made = if self.opening.is_none() { self.menu.step() } else { None };
                self.menu.draw(&mut self.canvas);
                return made;
            }
            _ => {}
        }
        None
    }
}

/// What the window shows.
enum Stage {
    /// Nothing yet: it is not open.
    Shut,
    Choosing(Box<Choosing>),
    Playing(Box<Play>),
}

/// How the game starts in the world of a folder.
pub type Starting = Arc<dyn Fn(PathBuf) -> Start + Send + Sync>;

/// The menu that comes first.
pub struct Asking {
    pub menu: Menu,
    pub starting: Starting,
    /// The world the command line names, that is opened at once.
    pub world: Option<PathBuf>,
    /// What of the graphics card's draw features not to use (`--without`).
    pub without: wgpu::Features,
}

struct App {
    /// How the game starts, or the menu that asks in which world and what it then starts as.
    first: Option<Result<Start, Asking>>,
    starting: Option<Starting>,
    stage: Stage,
}

impl App {
    /// Opens the world of `folder`, while the menu stays.
    fn play(&mut self, folder: PathBuf) {
        let Stage::Choosing(choosing) = &mut self.stage else { return };
        choosing.menu.show_world(&folder);
        let starting = self.starting.clone().expect("said with the menu");
        choosing.opening = Some(Opening::begin(folder, starting, choosing.canvas.card(), choosing.canvas.size));
    }

    /// From the menu into the game, once its world is open. The menu goes on over the game until the land is there.
    fn opened(&mut self) {
        let Stage::Choosing(choosing) = &mut self.stage else { return };
        let Some(opening) = &mut choosing.opening else { return };
        choosing.menu.opening = Some(opening.told());
        let Some((mut game, mut renderer)) = opening.over() else { return };
        let Stage::Choosing(choosing) = std::mem::replace(&mut self.stage, Stage::Shut) else { return };
        renderer.take(choosing.canvas);
        game.cover = Some(choosing.menu.covers());
        self.stage = Stage::Playing(Box::new(Play::with(game, renderer, choosing.window)));
    }
}

fn instance(el: &ActiveEventLoop) -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())))
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let Some(first) = self.first.take() else { return };
        let attrs = Window::default_attributes().with_title("karst-core").with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let mut named = None;
        self.stage = match first {
            Ok(start) => Stage::Playing(Box::new(Play::open(el, window, &start))),
            Err(Asking { menu, starting, world, without }) => {
                named = world;
                self.starting = Some(starting);
                let size = window.inner_size();
                let canvas = Canvas::new(instance(el), Some(window.clone()), (size.width, size.height), without);
                Stage::Choosing(Box::new(Choosing { menu, canvas, window, cursor: (-1.0, -1.0), opening: None }))
            }
        };
        if let Some(world) = named {
            self.play(world);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match &mut self.stage {
            Stage::Shut => {}
            Stage::Playing(play) => play.window_event(el, event),
            Stage::Choosing(choosing) => {
                if let Some(folder) = choosing.event(el, event) {
                    self.play(folder);
                }
                self.opened();
            }
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let (Stage::Playing(play), DeviceEvent::MouseMotion { delta }) = (&mut self.stage, event) {
            play.mouse_moved(delta.0, delta.1);
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        match &self.stage {
            Stage::Shut => {}
            Stage::Playing(play) => play.window.request_redraw(),
            Stage::Choosing(choosing) => choosing.window.request_redraw(),
        }
    }
}

/// Opens the window and runs until it is closed.
pub fn run(start: Start) {
    begin(Ok(start));
}

/// The same, with the menu of worlds first.
pub fn run_menu(asking: Asking) {
    begin(Err(asking));
}

fn begin(first: Result<Start, Asking>) {
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut App { first: Some(first), starting: None, stage: Stage::Shut }).expect("run");
}
