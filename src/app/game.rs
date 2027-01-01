//! The camera and the world round it: what the window and the pictures share.

use crate::trees::bake;
use crate::trees::forest::Forest;
use crate::trees::felled;
use crate::trees;
use crate::world::edits::{self, Edit, Shape};
use crate::world::atlas::{self, Atlas};
use crate::world::ground;
use crate::gpu::{self, Drawn, Renderer, View};
use crate::ui::hud::{Clock, Screen};
use crate::ui::sliders::{self, Slider};
use crate::app::map::{Asked, Overview};
use crate::app::viewer::{Entry, MENU};
use crate::world::rings;
use crate::store::{self, Player};
use crate::sky;
use crate::world::stream::Streamer;
use crate::world::terrain;
use crate::ui::title::{self, Button, Loading, Page, Title};
use crate::sky::sea::Sea;
use crate::sky::weather::Weather;
use crate::app::menu::Menu;
use crate::app::opening;
use crate::app::walk::Walker;
use glam::{DVec3, Vec3};
use std::path::PathBuf;
use std::time::Duration;
use winit::keyboard::KeyCode;

/// The angle the picture shows, top to bottom.
const FOV_Y: f32 = 70.0 * std::f32::consts::PI / 180.0;

pub struct Game {
    /// The eye (cm), and where it looks (radians).
    pub eye: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// The sun as placed by hand: which way round from north it stands, and how high (radians).
    pub sun: (f32, f32),
    /// The hour of the day (0 to 24), which then places the sun, and the
    /// moon once the sun has set; none: the sun is where it was placed by hand.
    pub hour: Option<f32>,
    /// The date: months since the new year (0 to 12, 30 days to a month).
    pub month: f32,
    /// Seconds since the start.
    seconds: f64,
    /// What the sky is doing and how warm it is.
    pub weather: Weather,
    sea: Sea,
    /// How high the waves lift the water at the eye (cm).
    waves: f64,
    /// On foot, or flying.
    pub walk: bool,
    walker: Walker,
    /// The octrees themselves are drawn, not their meshes.
    pub voxels: bool,
    /// What each ray toward the sun cost is drawn, not the picture.
    pub steps: bool,
    /// How many rays the sun's shadows are made of: which of `gpu::SHADOWS`.
    pub shadows: usize,
    /// Chunks hidden behind nearer ones are not drawn (occlusion.rs).
    pub occlusion: bool,
    /// The frames are blended into one another, each drawn a part of a pixel aside.
    pub taa: bool,
    /// The exposure follows how bright the picture is.
    pub exposure: bool,
    pub streamer: Streamer,
    /// The baked trees that the world's store lacks, while they are made: nothing is loaded until it has them all (`take_trees`).
    pub making: Option<bake::Making>,
    /// The land's trees drawn from what was baked of them (forest.rs): not in the viewer, nor with a wood planted to try things on.
    pub forest: Option<Forest>,
    /// How level the land is round the camera, for the light pass (ground.rs): none in the viewer, which has no land.
    ground: Option<ground::Map>,
    /// How large a block a click builds: half its width (cm). A hole is dug `DIG_WIDER` times as wide.
    pub brush: f32,
    /// The world is still loading for the first time.
    loading: bool,
    /// The most columns that were waiting at once while it did.
    most_waiting: usize,
    /// None of it has been shown yet. (When it loads again for a change of detail, it has.)
    bare: bool,
    /// (Pictures) the title screen held at this much done: 1 is ready.
    pub held_at: Option<f32>,
    pub title: Title,
    /// The title screen has been left: the game is on.
    pub entered: bool,
    /// How much of the title screen is still over the picture (1, then fading to 0).
    veil: f32,
    /// Which of `rings::NAMED` the mouse has dragged a slider to: the rings are made so when it lets go (`let_go`).
    wished: Option<usize>,
    /// In the game, the detail last asked for is still coming: how much of it was there at the most (0 to 1).
    coming: Option<f32>,
    /// Where a new game starts, and how: what the program was started with.
    fresh: Player,
    /// How long ago the player was last kept in the save (s).
    kept: f32,
    /// Where the eye was when the changes far from it were last taken out of the memory (`edits::forget_far`).
    forgot: DVec3,
    /// The readout is shown.
    pub readout: bool,
    /// The mark at the middle of the window is shown.
    pub crosshair: bool,
    /// The water round the camera, in a generated world.
    water: crate::world::water::Water,
    /// The picture of a generated world's map, and the map while it is open over the game.
    pub map_file: Option<PathBuf>,
    pub map: Option<Overview>,
    /// The menu one came from: it stays over the world until that is loaded, with its bar, how far that is.
    pub cover: Option<Menu>,
    /// The clock is shown, and with it the sliders.
    pub clock: bool,
    pub sliders: bool,
    /// The viewer (viewer.rs): which line of its menu is chosen, how many
    /// lines the menu is turned down, and the seed and the age of the tree it grows.
    pub viewer: Option<usize>,
    pub menu_scroll: usize,
    pub tree: (u32, f32),
    lines: Vec<String>,
    /// (A generated world) which of its natural wonders was last flown to.
    wonder: Option<usize>,
    /// How long the threads had been at making land when the readout was last written, and at reading it (`atlas::spent`).
    spent: [f64; 2],
    frames: u32,
    /// A frame's time, smoothed (ms).
    frame_ms: f32,
    drawn: Drawn,
    /// The pieces of cut trees on their way down.
    /// What is left of the cut trees, drawn from what was baked of it.
    pub cut_trees: crate::trees::cut_trees::CutTrees,
    falls: crate::trees::falling::Falls,
    /// The changes clicked while one before them is still to be shown (`click`).
    waiting: Vec<Edit>,
}

/// The readout is written again every so many frames.
const READOUT_EACH: u32 = 8;

/// How far a click reaches (cm).
const REACH: f64 = 6000.0;
/// The smallest and the largest the brush gets (cm), and how much wider than it a hole is dug.
const BRUSH: (f32, f32) = (3.0, edits::LARGEST);
const DIG_WIDER: f32 = 2.5;

/// The land's height as it is generated (cm). Only for placing the camera
/// before anything is loaded, and for saying where it is in the same
/// terms: what is in the way is asked of the octrees (walk.rs).
pub fn ground(x: f64, z: f64) -> f64 {
    terrain::height(x.floor() as i32, z.floor() as i32) as f64
}

/// Where the camera goes to see wonder `k` of a generated world, as `--cam` takes it: from the south, as far off as it is wide.
pub fn over_wonder(atlas: &Atlas, k: usize) -> [f64; 5] {
    let wonder = &atlas.about.wonders[k];
    // (The radius of a disc of that area, m.)
    let wide = (wonder.area * 1e6 / std::f64::consts::PI).sqrt().max(1500.0);
    let at = atlas.place(wonder.at) / 100.0;
    let (off, up) = (1.6 * wide, 0.6 * wide);
    // (Over the wonder's own ground, not over what it is seen from.)
    let above = |z: f64| ground(at.x * 100.0, at.z * 100.0) / 100.0 + up - ground(at.x * 100.0, z * 100.0) / 100.0;
    let z = at.z + off;
    [at.x, above(z).max(50.0), z, std::f64::consts::PI, -(up / off).atan()]
}

impl Game {
    /// With the eye at x and z (metres) and `above` metres over the
    /// ground. Only the first `loaded` rings are loaded.
    #[allow(clippy::too_many_arguments)]
    pub fn new(x: f64, above: f64, z: f64, yaw: f32, pitch: f32, sun: (f32, f32), loaded: usize, cache: (usize, u64)) -> Game {
        let (x, z) = (x * 100.0, z * 100.0);
        let eye = DVec3::new(x, ground(x, z) + above * 100.0, z);
        Game { making: None, forest: None, title: Title::new(), wished: None, coming: None, bare: true, fresh: Player { eye, yaw, pitch, walk: false, month: 5.5, hour: None }, kept: 0.0, forgot: eye, eye, yaw, pitch, sun, hour: None, month: 5.5, seconds: 0.0, weather: Weather::new(eye, 5.5, None, None, None), sea: Sea::default(), waves: 0.0, water: Default::default(), map_file: None, map: None, cover: None, clock: false, sliders: false, viewer: None, menu_scroll: 0, tree: (1, 1.0), walk: false, walker: Walker::default(), voxels: false, steps: false, shadows: gpu::SHADOWS_AT_FIRST, occlusion: true, taa: true, exposure: true, streamer: Streamer::new(loaded, cache.0, cache.1), ground: (!terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed)).then(|| ground::Map::new(ground::levels())), brush: 20.0, loading: true, most_waiting: 0, held_at: None, entered: false, veil: 1.0, readout: false, crosshair: false, lines: Vec::new(), wonder: None, spent: [0.0; 2], frames: 0, frame_ms: 0.0, drawn: Drawn::default(), falls: Default::default(), cut_trees: Default::default(), waiting: Vec::new() }
    }

    /// Takes the land's trees from what was baked of them, in the
    /// world's store. Those it lacks are made first, while the loading
    /// screen says so. Called once there is something to draw that
    /// screen with: the renderer is 5 s in the making, 14 with all the
    /// other threads at work on the trees, which were all made before
    /// the first frame.
    pub fn take_trees(&mut self) {
        if !trees::of_the_land() {
            return;
        }
        self.making = bake::Making::start();
        if self.making.is_none() {
            self.forest = Some(Forest::new(bake::open()));
        }
    }

    /// Where the middle of the window looks at the world, no further
    /// than `REACH`, and which way the surface faces there: asked of
    /// the octrees, a step at a time, each as long as the surface is
    /// far. None if nothing is within reach, or the eye is in the ground.
    fn aimed(&self) -> Option<(DVec3, Vec3)> {
        let ahead = self.basis().0.as_dvec3();
        let (mut along, mut before) = (0.0, None);
        while along < REACH {
            let d = self.streamer.distance(self.eye + ahead * along)? as f64;
            if d <= 0.0 {
                // (Between the last step outside and this one: halved until it is to a 250th of the step.)
                let (mut out, mut inside) = (before?, along);
                for _ in 0..8 {
                    let middle = (out + inside) / 2.0;
                    if self.streamer.distance(self.eye + ahead * middle)? <= 0.0 { inside = middle } else { out = middle }
                }
                let hit = self.eye + ahead * out;
                let slope = |axis: DVec3| Some(self.streamer.distance(hit + axis)? - self.streamer.distance(hit - axis)?);
                return Some((hit, Vec3::new(slope(DVec3::X)?, slope(DVec3::Y)?, slope(DVec3::Z)?).normalize_or(Vec3::Y)));
            }
            before = Some(along);
            along += d.max(0.5);
        }
        None
    }

    /// A click: digs a round hole where the middle of the window looks,
    /// or builds a block of rock that stands on the surface there, on
    /// the side it faces most. Returns whether anything was in reach.
    /// (The list of changes is added to and the streamer told: the
    /// chunks are written again by the threads that make the land.)
    ///
    /// While the hole of a click before is still to be shown, it waits
    /// for that one, and is then made with all that were clicked
    /// meanwhile. (Made at once, each had the chunks they share made
    /// anew: clicked faster than those come, none was ever shown.)
    pub fn click(&mut self, build: bool) -> bool {
        let Some((hit, facing)) = self.aimed() else { return false };
        let edit = if build {
            let half = self.brush.round();
            let side = (0..3).max_by(|&a, &b| facing[a].abs().total_cmp(&facing[b].abs())).unwrap();
            let mut at = hit.round().as_ivec3();
            at[side] += (half * facing[side].signum()) as i32;
            Edit { at, size: half, shape: Shape::Block, material: Some(terrain::ROCK) }
        } else {
            Edit { at: hit.round().as_ivec3(), size: (self.brush * DIG_WIDER).min(edits::LARGEST), shape: Shape::Ball, material: None }
        };
        self.waiting.push(edit);
        self.make_waiting();
        true
    }

    /// Makes the changes that were clicked, unless one before them is still to be shown.
    fn make_waiting(&mut self) {
        if !self.streamer.first_waits() {
            std::mem::take(&mut self.waiting).into_iter().for_each(|edit| self.change(edit));
        }
    }

    /// Makes a change by hand in the world.
    fn change(&mut self, edit: Edit) {
        // The baked trees it reaches, that nothing had reached before: the land makes each of them from now on
        // (`Standing::own`), all of it, so all the land it is in is asked for again, as if a change had reached that.
        let (lo, hi) = edit.bounds();
        let reached: Vec<trees::Standing> = if self.forest.is_some() {
            let near = trees::baked_plants(&|_| true, 1, true, (lo.x, lo.z), (hi.x, hi.z));
            near.into_iter().filter(|p| !p.own && p.reached(&edit)).collect()
        } else {
            Vec::new()
        };
        edits::add(edit);
        self.water.dug();
        self.streamer.first(&edit);
        // The trees a hole cuts through: what of them no longer holds to the ground comes away (felled.rs) and falls (falling.rs),
        // and with it what lay on that, or on what the hole took. (Before the land is made again: it makes what still stands of them.)
        if edit.material.is_none() && self.forest.is_some() {
            let (by, cut, mut slight) = felled::dig(&edit);
            if cut {
                trees::handed();
            }
            let mut left: Vec<_> = slight.iter().map(|s| (s.there.clone(), s.foot)).collect();
            let mut came = Vec::new();
            for plant in trees::baked_plants(&|_| true, 1, true, (lo.x, lo.z), (hi.x, hi.z)).into_iter().filter(|p| p.reached(&edit)) {
                let (falling, gone) = felled::cut(&plant);
                // (Of a tree that has just become the land's own, all the land it is in is made again anyway.)
                if !reached.iter().any(|p| (p.x, p.z) == (plant.x, plant.z)) && let Some(record) = felled::of(&plant) {
                    left.extend(falling.iter().chain(&gone).map(|&k| (record.pieces[k].lying(&plant, true), plant.foot())));
                }
                if let Some(record) = felled::of(&plant) {
                    slight.extend(gone.iter().map(|&k| felled::Slight::new(&plant, &record.pieces[k])));
                }
                came.push((plant, falling));
            }
            self.falls.cut(came, left, slight, by, &mut self.streamer);
            self.cut_trees.stir();
            self.cut_trees.follow(&mut self.streamer);
        }
        self.streamer.edited(&edit);
        for plant in reached {
            let (tree, foot) = (plant.as_it_stands(), plant.foot());
            let half = tree.spread.max(0.5 * tree.height) + trees::CARD_OUT;
            trees::handed();
            let all = Edit { at: (foot + glam::DVec3::Y * 0.5 * tree.height as f64).round().as_ivec3(), size: half, shape: Shape::Block, material: None };
            // (Whole, if nothing has come away from it.)
            self.streamer.again(&all, felled::of(&plant).is_none(), &|l| tree.chunks(foot, l));
            self.falls.hand(&plant, &mut self.streamer);
        }
        self.streamer.all_told();
    }

    /// The player as the save keeps them.
    fn player(&self) -> Player {
        Player { eye: self.eye, yaw: self.yaw, pitch: self.pitch, walk: self.walk, month: self.month, hour: self.hour }
    }

    fn set_player(&mut self, p: Player) {
        (self.eye, self.yaw, self.pitch, self.month, self.hour) = (p.eye, p.yaw, p.pitch, p.month, p.hour.or(self.hour));
        self.set_walk(p.walk);
    }

    /// Goes on with the game in the save, if there is one: the player
    /// where they were, at the date and the hour it was. Called once
    /// the game is set as the program was started, which is what a new
    /// game goes back to.
    pub fn resume(&mut self) {
        self.fresh = self.player();
        if let Some(mut player) = store::player() {
            // (A generated world may stand higher now than when the player left it (atlas.rs), over where that was.)
            if atlas::there().is_some() {
                player.eye.y = player.eye.y.max(ground(player.eye.x, player.eye.z) + 180.0);
            }
            self.set_player(player);
            self.title.saved = true;
        }
    }

    /// A new game, from the title screen: the save is emptied, the
    /// player is back at the start, and the world is loaded again as
    /// it was made.
    fn new_game(&mut self, r: &mut Renderer) {
        edits::erase();
        self.set_player(self.fresh);
        self.title.saved = false;
        if let Some(forest) = &mut self.forest {
            forest.begin_again(r);
        }
        felled::erase();
        self.falls.begin_again(r);
        self.cut_trees.begin_again(r);
        self.waiting.clear();
        self.rescene();
    }

    /// Makes the rings as wide as one of `rings::NAMED` says, or as the widest before it that the
    /// graphics card has room for. The game goes on with what it shows, and what is missing comes
    /// as it does when one walks; on the title screen it is waited for. The save keeps it for the next start.
    pub fn set_detail(&mut self, step: usize, r: &mut Renderer) {
        let before = rings::told(",");
        for step in (0..=step).rev() {
            rings::set(rings::NAMED[step].1).expect("a name for rings that can be");
            if r.holds_rings() {
                break;
            }
        }
        if rings::told(",") == before {
            return;
        }
        self.streamer.refit(r);
        self.most_waiting = 0;
        if self.entered { self.coming = Some(0.0) } else { self.loading = true }
        store::keep_setting(store::DETAIL, rings::NAMED[rings::named().0].0);
    }

    /// The mouse has let go of a slider.
    pub fn let_go(&mut self, r: &mut Renderer) {
        self.title.held = None;
        if let Some(step) = self.wished.take() {
            self.set_detail(step, r);
        }
    }

    /// Which of `rings::NAMED` the slider of the detail is at.
    fn detail(&self) -> usize {
        self.wished.unwrap_or_else(|| rings::named().0)
    }

    /// A button of the title screen is pressed.
    fn press(&mut self, button: Button, r: &mut Renderer) {
        match button {
            Button::New if self.title.saved => self.title.open(Page::Erase),
            Button::Settings => self.title.open(Page::Settings),
            Button::Keep | Button::Back => self.title.open(Page::Start),
            Button::Continue | Button::New | Button::Erase => {
                if button == Button::Erase {
                    self.new_game(r);
                }
                self.title.open(Page::Start);
                self.title.going_in = true;
            }
        }
    }

    /// The mouse has moved to `at` over the title screen, in a window of `size`: the slider or button it is on is the one chosen, and a slider it holds follows it.
    pub fn title_point(&mut self, size: (u32, u32), at: (f64, f64)) {
        self.title.chosen = self.title.at(size, at).unwrap_or(self.title.chosen);
        if let Some(k) = self.title.held {
            self.title_slide(size, k, at);
        }
    }

    /// And is pressed there: on a button, or on one of the settings' sliders.
    pub fn title_click(&mut self, size: (u32, u32), at: (f64, f64), r: &mut Renderer) {
        let Some(k) = self.title.at(size, at) else { return };
        match k.checked_sub(self.title.sliders().len()) {
            Some(button) => self.press(self.title.buttons()[button], r),
            None => {
                self.title.held = Some(k);
                self.title_slide(size, k, at);
            }
        }
    }

    /// Slider `k` of the title screen is put where the mouse is.
    fn title_slide(&mut self, size: (u32, u32), k: usize, at: (f64, f64)) {
        if let Some(along) = self.title.track(size, k).at(size, at, true) {
            self.slide(self.title.sliders()[k], along);
        }
    }

    /// A key on the title screen: the arrows up and down choose, those to the sides move a slider by a step, Space or Enter presses, Esc goes back.
    pub fn title_key(&mut self, key: KeyCode, r: &mut Renderer) {
        let (sliders, buttons, chosen) = (self.title.sliders(), self.title.buttons(), self.title.chosen);
        let rows = sliders.len() + buttons.len();
        match key {
            KeyCode::Escape => {
                self.title.going_in = false;
                self.title.open(Page::Start);
            }
            _ if buttons.is_empty() => {}
            KeyCode::ArrowLeft | KeyCode::ArrowRight if chosen < sliders.len() => {
                let step = 1.0 / (sliders[chosen].words(Default::default()).len() - 1) as f32;
                let along = self.along(sliders[chosen]) + if key == KeyCode::ArrowLeft { -step } else { step };
                self.slide(sliders[chosen], along.clamp(0.0, 1.0));
                self.let_go(r);
            }
            KeyCode::ArrowUp => self.title.chosen = (chosen + rows - 1) % rows,
            KeyCode::ArrowDown => self.title.chosen = (chosen + 1) % rows,
            KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter if chosen >= sliders.len() => self.press(buttons[chosen - sliders.len()], r),
            _ => {}
        }
    }

    /// Goes into the game if that has been asked for and the world is there: whether it has just now.
    pub fn goes_in(&mut self) -> bool {
        let now = !self.entered && self.title.going_in && self.ready();
        self.entered |= now;
        // (The menu gives way to the world at once: there is no title screen to fade.)
        if now && self.cover.take().is_some() {
            self.veil = 0.0;
        }
        now
    }

    /// (A generated world) flies to its next natural wonder, or to the one before.
    pub fn next_wonder(&mut self, back: bool) {
        let Some((atlas, count)) = atlas::there().map(|atlas| (atlas, atlas.about.wonders.len())).filter(|(_, count)| *count > 0) else { return };
        let next = self.wonder.map_or(0, |k| (k + if back { count - 1 } else { 1 }) % count);
        self.see_wonder(atlas, next);
    }

    /// Flies to a wonder of a generated world.
    fn see_wonder(&mut self, atlas: &Atlas, k: usize) {
        let [x, above, z, yaw, pitch] = over_wonder(atlas, k);
        self.wonder = Some(k);
        self.eye = DVec3::new(x * 100.0, ground(x * 100.0, z * 100.0) + above * 100.0, z * 100.0);
        (self.yaw, self.pitch) = (yaw as f32, pitch as f32);
        self.set_walk(false);
    }

    /// Opens the map of a generated world over the game, or shuts it.
    pub fn turn_map(&mut self) {
        if self.map.as_ref().is_some_and(|map| map.going) {
            return;
        }
        self.map = if self.map.is_some() { None } else { self.map_file.as_deref().map(|file| Overview::open(file, self.wonders())) };
    }

    /// The world's wonders, for its map: their names, and where they are.
    fn wonders(&self) -> Vec<(String, [f64; 2])> {
        let Some(atlas) = atlas::there() else { return Vec::new() };
        atlas.about.wonders.iter().map(|wonder| (wonder.name.to_uppercase(), atlas.share(atlas.place(wonder.at)))).collect()
    }

    /// The mouse, free, has moved there.
    pub fn map_point(&mut self, size: (u32, u32), at: (f64, f64)) {
        if let Some(map) = &mut self.map {
            map.point(size, at);
        }
    }

    /// Where the button that opens it is, over the sliders: from its corner to its corner, in dots.
    fn map_button(&self, size: (u32, u32)) -> Option<[(i32, i32); 2]> {
        let y = sliders::tracks(size, self.sliders().len()).last()?.y - 40;
        self.map_file.is_some().then_some([(-40, y), (40, y + title::BUTTON)])
    }

    /// The mouse, free, is pressed at `at`: whether it was on that button, or the map is open and takes it.
    /// And whether one has gone somewhere on the map.
    pub fn map_click(&mut self, size: (u32, u32), at: (f64, f64)) -> (bool, bool) {
        if let Some(map) = &self.map {
            let asked = map.click(size, at);
            match asked {
                Some(Asked::Go(share)) => self.go_to(share),
                Some(Asked::Wonder(k)) => {
                    if let Some(atlas) = atlas::there() {
                        self.see_wonder(atlas, k);
                    }
                }
                Some(Asked::Back) => self.map = None,
                None => {}
            }
            let goes = matches!(asked, Some(Asked::Go(_) | Asked::Wonder(_)));
            if goes && let Some(map) = &mut self.map {
                // (The map stays, with a bar, until the land is there.)
                map.going = true;
                (self.most_waiting, self.coming) = (0, Some(0.0));
            }
            return (true, goes);
        }
        let (x, y) = title::in_dots(size, at);
        let on = self.map_button(size).is_some_and(|[from, to]| (from.0 as f64..to.0 as f64).contains(&x) && (from.1 as f64..to.1 as f64).contains(&y));
        if on {
            self.turn_map();
        }
        (on, false)
    }

    /// Goes to a place of a generated world (shares of its map): onto the ground if on foot, or as high over it as a new game begins.
    fn go_to(&mut self, share: [f64; 2]) {
        let Some(atlas) = atlas::there() else { return };
        let extent = atlas.extent();
        let to = atlas.place([share[0] * extent[0] * 1e3, share[1] * extent[1] * 1e3]);
        let above = if self.walk { 180.0 } else { crate::app::FIRST_ABOVE * 100.0 };
        self.eye = DVec3::new(to.x, ground(to.x, to.z) + above, to.z);
        self.walker.reset();
        self.wonder = None;
    }

    /// Where one is on that map.
    fn here(&self) -> [f64; 2] {
        atlas::there().map_or([0.5; 2], |atlas| atlas.share(self.eye))
    }

    /// The wheel: a larger brush, or a smaller.
    pub fn resize_brush(&mut self, larger: bool) {
        self.brush = (self.brush * if larger { 1.25 } else { 0.8 }).clamp(BRUSH.0, BRUSH.1);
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

    /// Is one swimming?
    pub fn swims(&self) -> bool {
        self.walk && self.walker.swims
    }

    /// How high the water stands at the eye, waves and all, if there is any.
    fn water_at_eye(&self) -> Option<f64> {
        self.water.level_at(self.eye.x, self.eye.z).map(|level| level + self.waves)
    }

    /// How deep the eye is under water (cm).
    fn dived(&self) -> Option<f32> {
        let deep = (self.water_at_eye()? - self.eye.y) as f32;
        (deep > 0.0 && self.streamer.distance(self.eye).is_none_or(|d| d >= 0.0)).then_some(deep)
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
            let wish = if self.walker.swims { way } else { Vec3::new(way.x, 0.0, way.z) }.normalize_or_zero() * speed;
            let world = |p| self.streamer.distance(p).unwrap_or(1.0) as f64;
            // (A river carries off who swims in it.)
            let river = atlas::there().filter(|_| self.walker.swims).and_then(|atlas| atlas.river_at(self.eye.x, self.eye.z));
            let carried = river.map_or(DVec3::ZERO, |(_, [x, z])| DVec3::new(x as f64, 0.0, z as f64));
            self.eye = self.walker.step(&world, self.water_at_eye(), self.eye, wish.as_dvec3() + carried, jump, dt as f64);
        }
    }

    /// The sliders there are, from the bottom up: the game's six; in
    /// the viewer, with the snow's for a texture, and for a tree the
    /// time, the date, its seed and its age.
    pub fn sliders(&self) -> Vec<Slider> {
        match self.viewer.map(|line| MENU[line]) {
            None => vec![Slider::Time, Slider::Date, Slider::Weather, Slider::Temp, Slider::Detail, Slider::Shadows],
            Some(Entry::Tree(..)) => vec![Slider::Time, Slider::Date, Slider::Seed, Slider::Age],
            Some(_) => vec![Slider::Time, Slider::Date, Slider::Weather, Slider::Temp, Slider::Snow],
        }
    }

    /// How far along its knob is (0 to 1).
    fn along(&self, slider: Slider) -> f32 {
        match slider {
            // (The sun placed by hand: the knob waits where the clock would start from.)
            Slider::Time => self.hour.map_or(sky::BY_HAND, |hour| (hour * 60.0).round() / 60.0) / 24.0,
            Slider::Date => self.month.rem_euclid(12.0) / 12.0,
            // (The knob follows the sky to where it was put, it does not jump there.)
            Slider::Weather => self.weather.now,
            Slider::Temp => (self.weather.temp - sliders::TEMP_LOW) / (sliders::TEMP_HIGH - sliders::TEMP_LOW),
            Slider::Detail => self.detail() as f32 / (rings::NAMED.len() - 1) as f32,
            Slider::Shadows => self.shadows as f32 / (gpu::SHADOWS.len() - 1) as f32,
            Slider::Snow => self.weather.snow[0] / sliders::SNOW_MOST,
            Slider::Seed => self.tree.0 as f32 / sliders::SEEDS as f32,
            Slider::Age => (self.tree.1 - sliders::AGE_LEAST) / (1.0 - sliders::AGE_LEAST),
        }
    }

    /// The mouse at `cursor` in a window of `size`, on a slider or dragging
    /// `drag`: sets what the slider stands for. `press`: the button has
    /// just gone down. Whether it was on one.
    pub fn slide_at(&mut self, size: (u32, u32), cursor: Option<(f64, f64)>, drag: &mut Option<usize>, press: bool) -> bool {
        let Some((x, y)) = cursor else { return false };
        let sliders = self.sliders();
        let held = if press { None } else { *drag };
        let found = sliders::tracks(size, sliders.len()).iter().enumerate().find_map(|(k, track)| Some((k, track.at(size, (x, y), held == Some(k))?)).filter(|_| held.is_none_or(|held| held == k)));
        let Some((k, along)) = found else { return false };
        self.slide(sliders[k], along);
        *drag = Some(k);
        true
    }

    /// A slider has been put at `along` (0 to 1): the
    /// time of day, by minutes, the date, by days, the weather, which is
    /// then held there, the temperature at the lake, by degrees, how far
    /// the detail goes, once the mouse lets go of it, how many rays the
    /// shadows are made of, at once, how much snow lies, by half
    /// centimetres, the tree's seed, or its age, by twentieths.
    fn slide(&mut self, slider: Slider, along: f32) {
        let before = self.tree;
        match slider {
            Slider::Time => self.hour = Some((along * 1440.0).round().min(1439.0) / 60.0),
            Slider::Date => self.month = (along * 360.0).round().min(359.0) / 30.0,
            Slider::Weather => self.weather.manual = Some(along),
            Slider::Temp => self.weather.set_temp((sliders::TEMP_LOW + along * (sliders::TEMP_HIGH - sliders::TEMP_LOW)).round()),
            Slider::Detail => self.wished = Some((along * (rings::NAMED.len() - 1) as f32).round() as usize),
            Slider::Shadows => {
                let step = (along * (gpu::SHADOWS.len() - 1) as f32).round() as usize;
                if step != self.shadows {
                    self.shadows = step;
                    store::keep_setting(store::SHADOWS, gpu::SHADOWS[step].0);
                }
            }
            Slider::Snow => self.weather.snow_held = Some((along * sliders::SNOW_MOST * 2.0).round() / 2.0),
            Slider::Seed => self.tree.0 = (along * sliders::SEEDS as f32).round() as u32,
            Slider::Age => self.tree.1 = ((sliders::AGE_LEAST + along * (1.0 - sliders::AGE_LEAST)) * 20.0).round() / 20.0,
        }
        if self.tree != before {
            self.rescene();
        }
    }

    /// (The viewer) line `line` of the menu is chosen, if it is not a heading.
    pub fn pick(&mut self, line: usize) {
        if line >= MENU.len() || MENU[line].heading() || self.viewer == Some(line) {
            return;
        }
        // (From a texture to another the scene stays: which ground is shown is told to the shader.)
        let stays = matches!((self.viewer.map(|k| MENU[k]), MENU[line]), (Some(Entry::Texture(..)), Entry::Texture(..)));
        self.viewer = Some(line);
        if !stays {
            self.rescene();
        }
    }

    /// (The viewer) makes the scene of the line chosen: the tree it names, of the seed and age set, or the cube and the ball; and loads it in place of the one before.
    pub fn rescene(&mut self) {
        crate::trees::show(match self.viewer.map(|line| MENU[line]) {
            Some(Entry::Tree(_, species)) => Some((species, self.tree.0, self.tree.1)),
            _ => None,
        });
        self.streamer.begin_again();
        (self.loading, self.bare) = (true, true);
    }

    /// How high the eye is above the land as it is generated (cm): what `--cam` takes.
    fn above_ground(&self) -> f64 {
        self.eye.y - ground(self.eye.x, self.eye.z)
    }

    /// Is everything first asked for there? (Then the title screen can be left.)
    pub fn ready(&self) -> bool {
        !self.loading
    }

    /// The title screen, while it shows: until it has been left, which waits for everything first asked for, and has faded.
    fn title_screen(&mut self, dt: f32) -> Option<Loading> {
        let waiting = self.streamer.outstanding();
        self.most_waiting = self.most_waiting.max(waiting);
        if self.loading && self.making.is_none() && waiting == 0 && self.frames > 2 && self.ground.as_ref().is_none_or(|ground| ground.whole()) && self.forest.as_ref().is_none_or(|forest| forest.whole() && self.cut_trees.whole(self.eye)) {
            (self.loading, self.bare) = (false, false);
        }
        let there = 1.0 - waiting as f32 / self.most_waiting.max(1) as f32;
        // (All but a hundredth: one who walks meanwhile asks for more all the time.)
        self.coming = self.coming.map(|before| before.max(there)).filter(|there| *there < 0.99);
        if self.entered {
            self.veil = (self.veil - dt / 0.7).max(0.0);
        }
        if let Some(cover) = &mut self.cover {
            let there = if self.frames > 2 { there } else { 0.0 };
            cover.opening = Some(opening::land(there));
            return None;
        }
        // (The viewer has none: its scene shows as it arrives, the nearest first.)
        if self.viewer.is_some() {
            return None;
        }
        if let Some(done) = self.held_at {
            return Some(Loading { done, says: self.loads(), once: false, ready: done >= 1.0, veil: 1.0 });
        }
        let done = self.making.as_ref().map_or(there, |making| making.done());
        (self.veil > 0.0).then(|| Loading { done, says: self.loads(), once: self.making.is_some(), ready: !self.loading, veil: self.veil })
    }

    /// What the title screen's bar is of: the tree being made, or the world.
    fn loads(&mut self) -> String {
        self.making.as_mut().map_or("LOADING THE WORLD".into(), |making| making.says())
    }

    /// What the readout says.
    fn write_readout(&mut self, r: &Renderer) {
        let (_, chunks, _, bytes) = self.streamer.loaded();
        let now = atlas::spent();
        let land: [f64; 2] = std::array::from_fn(|k| (now[k] - self.spent[k]) / READOUT_EACH as f64);
        self.spent = now;
        self.lines = vec![
            format!("FPS {:.0} / {:.1} MS", 1000.0 / self.frame_ms.max(0.01), self.frame_ms),
            r.pass_ms().map_or("NO GPU PASS TIMERS".into(), |ms| format!("MESH {:.1} LIGHT {:.1}", ms[0], ms[1])),
            // The threads' time, all of them together, for a frame: making the land, and of that reading it from the disk.
            format!("LAND {:.1} READ {:.1}", land[0], land[1]),
            format!("TRIS {:.2}M IN {}", self.drawn.triangles as f64 / 1e6, self.drawn.chunks),
            format!("{chunks} CHUNKS {:.0}MB", bytes as f64 / 1e6),
            format!("WAITING {} {}", self.streamer.outstanding(), if self.walk { "WALK" } else { "FLY" }),
            // Where you stand and look, in the order --cam takes them.
            format!("{:.1} {:.1} {:.1}", self.eye.x / 100.0, self.above_ground() / 100.0, self.eye.z / 100.0),
            format!("DIR {:.2} {:.2}", self.yaw, self.pitch),
            // The sun as --sun takes it, or the hour and the month as --hour and --month do.
            self.hour.map_or(format!("SUN {:.2} {:.2}", self.sun.0, self.sun.1), |hour| format!("HOUR {hour:.2} M {:.2}", self.month)),
            // How many chunks wide the rings are, as --rings takes them.
            format!("RINGS {}", rings::told(" ")),
            // The wonder last flown to; where there is digging, the brush.
            match (atlas::there(), self.wonder) {
                (None, _) => format!("BRUSH {:.0}CM", self.brush),
                (Some(atlas), Some(k)) => atlas.about.wonders[k].name.to_uppercase(),
                _ => "N NEXT WONDER".into(),
            },
        ];
    }

    /// Brings the world to where the eye is and draws it, `dt` seconds
    /// after the frame before.
    pub fn draw(&mut self, r: &mut Renderer, dt: f32) -> Drawn {
        self.frames += 1;
        self.frame_ms += (dt * 1000.0 - self.frame_ms) * if self.frame_ms == 0.0 { 1.0 } else { 0.1 };
        if self.making.as_mut().is_some_and(|making| making.over()) {
            self.take_trees();
        }
        if self.making.is_none() {
            self.streamer.set_camera(self.eye, self.basis().0, dt);
            if self.forgot.distance(self.eye) >= edits::FORGET_EACH {
                self.forgot = self.eye;
                edits::forget_far(self.eye);
            }
            // (While it loads, nearly all of each frame goes to taking in chunks: the world is not drawn until it is all there.)
            self.streamer.pump(r, Duration::from_millis(if self.loading || self.map.as_ref().is_some_and(|map| map.going) { 40 } else { 4 }));
            if self.loading {
                r.mesh_for(Duration::from_millis(30));
            }
            self.falls.update(dt, &mut self.cut_trees, &mut self.streamer, r);
            if self.forest.is_some() {
                let busy = self.loading || !self.falls.idle() || !self.waiting.is_empty();
                self.cut_trees.update(dt, self.eye, 2.0 * (FOV_Y * 0.5).tan() as f64 / r.height as f64, busy, &mut self.streamer, r);
            }
            self.make_waiting();
            // (What was falling when the game was left, once the land there is made again.)
            if !self.loading && felled::any() {
                let again = felled::left_falling();
                self.falls.cut(Vec::new(), Vec::new(), Vec::new(), again, &mut self.streamer);
            }
        }
        if let Some(ground) = &mut self.ground {
            for patch in ground.follow(self.eye) {
                r.write_ground(&patch);
            }
        }
        let loading = self.title_screen(dt);
        if self.coming.is_none() && self.map.as_ref().is_some_and(|map| map.going) {
            self.map = None;
        }
        // The player is kept in the save every second, once in the game. (Handed to the thread that writes: store.rs.)
        self.kept += dt;
        if self.entered && self.kept >= 1.0 && store::is_open() {
            self.kept = 0.0;
            store::keep_player(self.player());
        }
        if self.readout && self.frames % READOUT_EACH == 1 {
            self.write_readout(r);
        }
        let (forward, _, up) = self.basis();
        self.seconds += dt as f64;
        let (azimuth, elevation) = self.sun;
        let by_hand = (Vec3::new(elevation.cos() * azimuth.sin(), elevation.sin(), elevation.cos() * azimuth.cos()), false, elevation.sin());
        let (sun, moon, sun_height) = self.hour.map_or(by_hand, |hour| sky::light(self.month, hour, self.weather.latitude()));
        let winter = (0.5 - 0.5 * sky::summer(self.month)) * self.weather.strength();
        // (The sun is a little weaker in winter.)
        let light = [moon as u8 as f32, sun_height, 1.0 - 0.18 * winter, winter];
        let k = sky::at(self.month, self.hour.unwrap_or(sky::BY_HAND));
        let night = [k.axes[0].extend(k.lit), k.axes[1].extend(k.shower), k.axes[2].extend(k.which), k.moon.extend(k.moon_size), k.sun.extend(0.0)].map(|v| v.to_array());
        self.weather.update(dt, self.month, self.hour, sun_height, self.eye, self.yaw);
        let (wx, snow) = self.weather.uniforms(self.eye, terrain::WATER as f64);
        r.write_sky(self.weather.map());
        self.sea.update(dt, self.weather.now, winter, self.weather.days());
        self.waves = r.waves_over(self.seconds) as f64;
        if let Some(atlas) = atlas::there() {
            self.water.follow(atlas, self.eye);
        }
        let above_lake = (self.eye.y - terrain::WATER as f64) as f32;
        // (Asked before what is drawn apart from the land is: a tree goes from the one to the other in one frame.)
        let handed = self.falls.handed(&self.streamer);
        let (loose, frames, moving, movers) = self.falls.shown(self.eye, self.streamer.firsts().0);
        let aspect = r.width as f32 / r.height as f32;
        let widest = gpu::widest(FOV_Y, aspect);
        let lumber = self.cut_trees.shown(self.eye, forward, widest, self.streamer.firsts().0);
        let first = self.streamer.firsts().1.map_or([[0.0; 4]; 2], |(lo, hi, cell)| [lo, hi].map(|p| (p.as_dvec3() - self.eye).as_vec3().extend(cell as f32).to_array()));
        let view = View { first, eye: self.eye, forward, up, fov_y: FOV_Y, sun, light, sky: night, seconds: self.seconds, month: self.month.rem_euclid(12.0), water: self.water.pieces.clone(), shores: self.water.shores.clone(), sea: self.sea, streams: self.water.streams.clone(), dived: self.dived(), above_lake, wx, snow, voxels: self.voxels, steps: self.steps, shadows: self.shadows, occlusion: self.occlusion, taa: self.taa, exposure: self.exposure, ground: self.viewer.and_then(|line| MENU[line].ground()), loose, lumber, frames, moving, movers };
        let draws: &[_] = if self.bare && self.viewer.is_none() { &[] } else { &self.streamer.drawn };
        let playing = loading.is_none() && self.held_at.is_none();
        let size = (r.width, r.height);
        let marks = if let Some(loading) = &loading {
            title::marks(size, &self.title, loading, &|slider| self.along(slider))
        } else {
            let mut on = title::Sheet::new(size, 1.0);
            if let Some(done) = self.coming {
                title::coming(&mut on, done);
            }
            if playing && self.clock && self.sliders {
                let shown: Vec<_> = self.sliders().into_iter().map(|slider| (slider, self.along(slider))).collect();
                if let Some([from, to]) = self.map_button(size) {
                    on.button(from, to, false, "MAP");
                }
                sliders::draw(&mut on, size, &shown, sliders::Now { month: self.month.rem_euclid(12.0), snowing: self.weather.snowing_at(above_lake), lat: self.weather.latitude(), seasons: self.weather.strength(), rains: self.weather.rains() });
            }
            (on.marks, on.glyphs)
        };
        let here = self.here();
        let screen = Screen { crosshair: playing && self.crosshair && !(self.sliders && self.map_file.is_some()), clock: (playing && self.clock).then_some(Clock { hour: self.hour, month: self.month, temp_here: self.weather.temp_at(above_lake), word: wx[6][1] as u32 }), menu: self.viewer.filter(|_| playing).map(|line| (line, self.menu_scroll)), marks, loading, readout: self.readout.then_some(&self.lines[..]) };
        // (The map, in place of the world and of all that is written over it.)
        let screen = match (&mut self.cover, &mut self.map) {
            (Some(cover), _) => {
                let (picture, screen) = cover.shown(size);
                if let Some(pixels) = picture {
                    r.show_instead(Some(&pixels));
                }
                screen
            }
            (_, Some(map)) => {
                if let Some(pixels) = map.anew(size) {
                    r.show_instead(Some(&pixels));
                }
                map.screen(size, here, self.coming.unwrap_or(1.0))
            }
            _ => {
                r.show_instead(None);
                screen
            }
        };
        if let Some(forest) = &mut self.forest {
            // (In the frame in which the land shows them.)
            if !handed.is_empty() {
                forest.hand(r, &handed);
            }
            let half = (FOV_Y * 0.5).tan();
            let shown = !(self.bare && self.viewer.is_none()) && !self.voxels;
            forest.frame(r, self.eye, forward, widest, r.height as f64 / (2.0 * half as f64), shown);
        }
        self.drawn = r.render(&view, &self.streamer.windows, draws, &screen);
        let (triangles, bytes) = r.lumber(&view.lumber);
        self.drawn.lumber = (view.lumber.len(), triangles, bytes);
        self.drawn.triangles += triangles as usize;
        // (The trees as the graphics card last told of them: a frame or two before.)
        if let Some(forest) = self.forest.as_ref().filter(|_| !self.voxels) {
            let (trees, far, triangles) = forest.shown();
            (self.drawn.trees, self.drawn.far, self.drawn.trees_hidden) = (trees, far, forest.hidden());
            self.drawn.triangles += triangles;
        }
        self.drawn
    }
}
