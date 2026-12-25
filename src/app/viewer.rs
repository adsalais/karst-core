//! The viewer (the program `karst-core-viewer`): a texture or a tree at a
//! time, drawn by the game's own renderer, to look at one and change it
//! without loading the world.
//!
//! The scene is terrain.rs's (`VIEWER`): there is no land, only a floor
//! some metres wide, with a cube and a ball on it for a texture, or the
//! tree. Which ground a texture's scene is shown as is told to the shader
//! (mesh.wgsl), not written in the voxels: choosing another loads
//! nothing. A tree is written in the voxels, and another tree, seed or
//! age loads the scene again.
//!
//! Mouse
//!   Left           choose a line of the menu; drag a slider: the time of
//!                  day and the date, then for a texture the weather, the
//!                  temperature and how much snow lies (cm), for a tree
//!                  its seed and its age
//!   Right, held    turn round the scene
//!   Middle, held   look higher or lower (at a tree's foot, at its top)
//!   Wheel          nearer / further; over the menu, turns the menu
//! Keys
//!   W A S D        fly: forward, left, back, right, the way the camera
//!                  looks; the faster the further it is from what it
//!                  looks at (the wheel). With the right button held
//!                  the mouse steers: it flies where the mouse turns it
//!   E, Q           up, down
//!   R              back to where it started looking
//!   Up, Down       the line before, the next
//!   T              the frames blended into one another / each as it is drawn
//!   F1             readout
//!   Esc            leave
//!
//! Options (and --hour, --month, --weather, --temp, --rings, --screenshot,
//! --width, --height, --frames, --no-taa, --ui, --overlay as in the game)
//!   --texture NAME             grass, rock, sand, snow, bark or leaves
//!   --tree NAME                oak, fir, "tall oak", ginkgo, maple, cherry, birch, pine, bush, juniper or fern
//!   --seed N --age A           the tree's seed (0 to 99) and its age (0.1 to 1)
//!   --orbit " yaw,pitch,m"     where from: the angles in radians, and how far (metres)
//!   --look M                   how high over the floor the camera looks (metres)
//!   --moved " x,y,z"           how far what it looks at has been flown from there (metres)
//!   --snow CM                  how much snow lies
//!   --scroll N                 the menu turned N lines down

use crate::app::Start;
use crate::app::game::Game;
use crate::gpu::Renderer;
use crate::ui::hud;
use crate::world::terrain::{BARK, FLOOR, GRASS, LEAVES, ROCK, SAND, SNOW};
use crate::trees::{self, Species};
use glam::{DVec3, Vec3};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// A line of the menu.
#[derive(Clone, Copy)]
pub enum Entry {
    Heading(&'static str),
    /// A ground, shown on the floor, the cube and the ball.
    Texture(&'static str, u8),
    Tree(&'static str, Species),
}

impl Entry {
    /// As the menu writes it.
    pub fn name(&self) -> &'static str {
        match self {
            Entry::Heading(name) | Entry::Texture(name, _) | Entry::Tree(name, _) => name,
        }
    }

    pub fn heading(&self) -> bool {
        matches!(self, Entry::Heading(_))
    }

    /// The ground every surface is shown as, for a texture.
    pub fn ground(&self) -> Option<u8> {
        match self {
            Entry::Texture(_, ground) => Some(*ground),
            _ => None,
        }
    }
}

/// What a species is called, as the menu writes it.
pub fn name_of(species: Species) -> &'static str {
    MENU.iter().find_map(|entry| matches!(entry, Entry::Tree(_, of) if *of == species).then(|| entry.name().trim())).unwrap_or("")
}

/// The menu: a new texture or tree is a line here, and nothing else.
pub const MENU: [Entry; 19] = [
    Entry::Heading("TEXTURES"),
    Entry::Texture(" GRASS", GRASS),
    Entry::Texture(" ROCK", ROCK),
    Entry::Texture(" SAND", SAND),
    Entry::Texture(" SNOW", SNOW),
    Entry::Texture(" BARK", BARK),
    Entry::Texture(" LEAVES", LEAVES),
    Entry::Heading("TREES"),
    Entry::Tree(" OAK", Species::Oak),
    Entry::Tree(" FIR", Species::Fir),
    Entry::Tree(" TALL OAK", Species::TallOak),
    Entry::Tree(" GINKGO", Species::Ginkgo),
    Entry::Tree(" MAPLE", Species::Maple),
    Entry::Tree(" CHERRY", Species::Cherry),
    Entry::Tree(" BIRCH", Species::Birch),
    Entry::Tree(" PINE", Species::Pine),
    Entry::Tree(" BUSH", Species::Bush),
    Entry::Tree(" JUNIPER", Species::Juniper),
    Entry::Tree(" FERN", Species::Fern),
];

/// The line of the menu called `name` (a texture's, or a tree's if `tree`).
fn line_called(name: &str, tree: bool) -> usize {
    MENU.iter().position(|e| matches!(e, Entry::Tree(..)) == tree && !e.heading() && e.name().trim().eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("the menu has no {name}"))
}

/// How many rings the viewer loads: to cells of 5 m, which reach
/// further than the camera goes.
pub const RINGS: usize = 10;
/// The nearest and the furthest the camera goes from what it looks at (cm).
const NEAREST: f32 = 40.0;
const FURTHEST: f32 = 200_000.0;

/// The camera: round the middle of the scene, this far from it.
#[derive(Clone, Copy)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub far: f32,
    /// How high over the floor it looks (cm), if that was said: if not, at the middle of the scene.
    pub high: Option<f32>,
    /// How far what it looks at has been flown from there (cm): the keys.
    pub moved: Vec3,
}

impl Orbit {
    /// How high the scene is (cm): the cube and the ball, or the tree.
    fn height() -> f32 {
        trees::shown().map_or(100.0, |tree| tree.height)
    }

    /// Looks higher by this many dots of the mouse: a dot is as much of the scene whatever the distance.
    fn raise(&mut self, dy: f32) {
        let high = self.high.unwrap_or(Self::height() * 0.5) + dy * self.far * 0.0015;
        self.high = Some(high.clamp(10.0, Self::height()));
    }

    /// The way it looks.
    fn forward(&self) -> Vec3 {
        Vec3::new(self.pitch.cos() * self.yaw.sin(), self.pitch.sin(), self.pitch.cos() * self.yaw.cos())
    }

    /// Turns by this many dots of the mouse: round what it looks at, or,
    /// with `where_it_is`, the camera staying where it is (what it looks
    /// at is then moved round it).
    fn turn(&mut self, dx: f32, dy: f32, where_it_is: bool) {
        let was = self.forward();
        self.yaw -= dx * 0.005;
        self.pitch = (self.pitch - dy * 0.005).clamp(-1.5, 1.5);
        if where_it_is {
            self.moved += (self.forward() - was) * self.far;
        }
    }

    /// Puts the game's camera there. (Never under the floor: the camera
    /// looks up from just over it at the lowest.)
    pub fn place(&mut self, game: &mut Game) {
        let middle = self.high.unwrap_or(Self::height() * 0.5).min(Self::height());
        self.far = self.far.clamp(NEAREST, FURTHEST);
        // (As high as it has been flown, it may look up by as much more.)
        self.pitch = self.pitch.clamp(-1.5, ((middle + self.moved.y - 8.0) / self.far).clamp(-0.9, 1.0).asin());
        (game.yaw, game.pitch) = (self.yaw, self.pitch);
        let (forward, _, _) = game.basis();
        game.eye = DVec3::new(0.0, (FLOOR + middle) as f64, 0.0) + self.moved.as_dvec3() - forward.as_dvec3() * self.far as f64;
        // (Flown, it may be anywhere: over the floor all the same.)
        game.eye.y = game.eye.y.max((FLOOR + 8.0) as f64);
    }

    /// Flies what it looks at, and the camera with it, for `dt` seconds:
    /// `keys` are forward, back, left, right, up, down. A second takes it
    /// as far as it is from what it looks at.
    fn fly(&mut self, game: &Game, keys: [bool; 6], dt: f32) {
        let (forward, right, _) = game.basis();
        let way = |plus: bool, minus: bool| plus as i32 as f32 - minus as i32 as f32;
        let step = forward * way(keys[0], keys[1]) + right * way(keys[3], keys[2]) + Vec3::Y * way(keys[4], keys[5]);
        self.moved = (self.moved + step * self.far * dt).clamp(Vec3::splat(-FURTHEST), Vec3::splat(FURTHEST));
    }
}

/// What the viewer starts with, as the command line says.
pub struct Viewer {
    pub orbit: Orbit,
    /// Which line of `MENU`.
    pub picked: usize,
    /// The tree's seed and age.
    pub tree: (u32, f32),
    /// How much snow lies (cm).
    pub snow: f32,
    pub scroll: usize,
}

impl Viewer {
    pub fn new(args: &[String]) -> Viewer {
        let (texture, tree): (Option<String>, Option<String>) = (crate::app::options::arg(args, "--texture"), crate::app::options::arg(args, "--tree"));
        let picked = tree.as_ref().map_or_else(|| line_called(texture.as_deref().unwrap_or("grass"), false), |name| line_called(name, true));
        // (A tree is looked at from further.)
        let orbit = crate::app::options::numbers(args, "--orbit", 3).unwrap_or(if tree.is_some() { vec![0.5, -0.1, 22.0] } else { vec![0.5, -0.35, 4.5] });
        Viewer { orbit: Orbit { yaw: orbit[0] as f32, pitch: orbit[1] as f32, far: orbit[2] as f32 * 100.0, high: crate::app::options::arg::<f32>(args, "--look").map(|m| m * 100.0), moved: crate::app::options::numbers(args, "--moved", 3).map_or(Vec3::ZERO, |m| Vec3::new(m[0] as f32, m[1] as f32, m[2] as f32) * 100.0) }, picked, tree: (crate::app::options::arg(args, "--seed").unwrap_or(1), crate::app::options::arg(args, "--age").unwrap_or(1.0)), snow: crate::app::options::arg(args, "--snow").unwrap_or(0.0), scroll: crate::app::options::arg(args, "--scroll").unwrap_or(0) }
    }

    /// Makes `game` the viewer's: its scene is terrain.rs's (set before the game was made).
    pub fn set(&self, game: &mut Game) {
        (game.viewer, game.tree, game.menu_scroll) = (Some(self.picked), self.tree, self.scroll.min(hud::menu_scroll_most()));
        game.weather.snow_held = Some(self.snow);
        game.rescene();
        let mut orbit = self.orbit;
        orbit.place(game);
    }
}

/// The keys that fly the camera, in the order of `Show::flying`.
const FLY: [KeyCode; 6] = [KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyQ];

/// The viewer in its window.
struct Show {
    game: Game,
    orbit: Orbit,
    window: Arc<Window>,
    renderer: Renderer,
    cursor: Option<(f64, f64)>,
    /// The right button is held: the mouse turns the camera.
    turning: bool,
    raising: bool,
    /// The keys held that fly the camera: forward, back, left, right, up, down.
    flying: [bool; 6],
    /// The slider the mouse is dragging.
    drag: Option<usize>,
    last_frame: Instant,
}

impl Show {
    fn open(el: &ActiveEventLoop, start: &Start) -> Show {
        let attrs = Window::default_attributes().with_title("karst-core viewer").with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attrs).expect("create window"));
        let size = window.inner_size();
        let mut game = start.game();
        (game.clock, game.sliders) = (true, true);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(el.owned_display_handle())));
        let renderer = Renderer::new(instance, Some(window.clone()), size.width.max(1), size.height.max(1), start.without);
        let orbit = start.viewer.as_ref().expect("the viewer's start").orbit;
        Show { game, orbit, window, renderer, cursor: None, turning: false, raising: false, flying: [false; 6], drag: None, last_frame: Instant::now() }
    }

    /// The left button on a slider, or dragging one. `press`: it has just gone down.
    fn slide(&mut self, press: bool) -> bool {
        let size = self.window.inner_size();
        self.game.slide_at((size.width, size.height), self.cursor, &mut self.drag, press)
    }

    fn window_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => self.renderer.resize(size.width, size.height),
            WindowEvent::KeyboardInput { event, .. } if FLY.iter().any(|k| PhysicalKey::Code(*k) == event.physical_key) => {
                let key = FLY.iter().position(|k| PhysicalKey::Code(*k) == event.physical_key).expect("one of them");
                self.flying[key] = event.state == ElementState::Pressed;
            }
            // (The window no longer has the keyboard: no key is held.)
            WindowEvent::Focused(false) => self.flying = [false; 6],
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => match event.physical_key {
                PhysicalKey::Code(KeyCode::KeyR) => self.orbit.moved = Vec3::ZERO,
                PhysicalKey::Code(KeyCode::Escape) => el.exit(),
                PhysicalKey::Code(KeyCode::KeyT) => self.game.taa = !self.game.taa,
                PhysicalKey::Code(KeyCode::F1) => self.game.readout = !self.game.readout,
                PhysicalKey::Code(code @ (KeyCode::ArrowUp | KeyCode::ArrowDown)) => {
                    // (The line before or the next that is not a heading, and the menu turned to show it.)
                    let mut lines = (0..MENU.len()).filter(|&k| !MENU[k].heading());
                    let now = self.game.viewer.unwrap_or(0);
                    let to = if code == KeyCode::ArrowUp { lines.rev().find(|&k| k < now) } else { lines.find(|&k| k > now) };
                    if let Some(line) = to {
                        self.game.pick(line);
                        self.game.menu_scroll = self.game.menu_scroll.clamp((line + 1).saturating_sub(hud::MENU_SHOWN), line);
                    }
                }
                _ => {}
            },
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } => self.turning = state == ElementState::Pressed,
            WindowEvent::MouseInput { state, button: MouseButton::Middle, .. } => self.raising = state == ElementState::Pressed,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let size = self.window.inner_size();
                if let Some(line) = self.cursor.and_then(|(x, y)| hud::menu_at(size.height, x, y, self.game.menu_scroll)) {
                    self.game.pick(line);
                } else {
                    self.slide(true);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.drag = None,
            WindowEvent::CursorMoved { position, .. } => {
                if let (true, Some((x, y))) = (self.turning, self.cursor) {
                    // (While a key flies it, the mouse steers: the camera turns where it is, and flies on the way it now looks. Standing still, it turns round what it looks at.)
                    self.orbit.turn((position.x - x) as f32, (position.y - y) as f32, self.flying.contains(&true));
                }
                if let (true, Some((_, y))) = (self.raising, self.cursor) {
                    self.orbit.raise((position.y - y) as f32);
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
                let size = self.window.inner_size();
                if self.cursor.is_some_and(|(x, y)| hud::menu_at(size.height, x, y, 0).is_some()) {
                    // (Over the menu: a line a notch.)
                    self.game.menu_scroll = (self.game.menu_scroll as f32 - notches).round().clamp(0.0, hud::menu_scroll_most() as f32) as usize;
                } else {
                    self.orbit.far *= 0.9f32.powf(notches);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                // (No key is waited for: the scene shows as it arrives.)
                self.game.entered = true;
                self.orbit.fly(&self.game, self.flying, dt.min(0.1));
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
