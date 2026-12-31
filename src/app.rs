//! The programs: the game and the viewer, in a window or for a picture.

pub mod game;
mod making;
mod map;
mod menu;
mod opening;
pub mod options;
mod picture;
pub mod viewer;
pub mod walk;
pub mod window;

use crate::gpu;
use crate::sky::weather;
use crate::store;
use crate::trees;
use crate::world::{atlas, rings, shapes, terrain};
use game::Game;
use options::{arg, flag, known, numbers, refuse, without};
use std::path::PathBuf;
use std::time::Instant;

/// How much the streamer's cache may hold if nothing else is asked, MB.
const CACHE_MB: usize = 1000;
/// And how much the chunks it keeps on the graphics card when no ring shows them may take, MB.
const PARKED_MB: u64 = 1000;

/// How much either may be in a generated world, MB: there the land is read from the disk again, and next to nothing is kept.
const KEPT_MB: usize = 100;

/// How high over the start the camera is in a generated world (m).
pub(crate) const FIRST_ABOVE: f64 = 300.0;

/// The programs there are.
#[derive(Clone, Copy, PartialEq)]
pub enum Program {
    Game,
    /// The viewer of textures and trees (viewer.rs).
    Viewer,
    /// The game in a generated world (atlas.rs).
    World,
}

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
    /// The picture of a generated world's map (map.rs).
    map: Option<PathBuf>,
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
        game.weather = weather::Weather::new(game.eye, self.month, self.hour, self.weather, self.temp);
        game.map_file = self.map.clone();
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

/// Makes the rings as wide as `--rings` says: how many chunks each is, the finest first and the last for all after it, or a name for such a list.
fn set_rings(args: &[String]) {
    if let Some(asked) = arg::<String>(args, "--rings") {
        let named = rings::NAMED.iter().find(|named| named.0 == asked).map(|named| named.1.to_vec());
        let names = rings::NAMED.map(|named| named.0).join(", ");
        let wide = named.or_else(|| asked.split(',').map(|v| v.trim().parse().ok()).collect::<Option<Vec<i32>>>());
        let wide = wide.unwrap_or_else(|| refuse(format!("--rings {asked}: it takes whole numbers with commas between, or {names}")));
        rings::set(&wide).unwrap_or_else(|said| refuse(format!("--rings {asked}: {said}")));
    }
}

/// Opens the world's own store, and adds to it what is asked for.
fn open_world(args: &[String]) {
    let world = arg::<String>(args, "--world").map(PathBuf::from).or_else(|| data_folder().map(|data| data.join("world")));
    store::open(&world.unwrap_or_else(|| refuse("--world: where the world is kept has to be said, there is no home folder".into())), true).unwrap_or_else(|said| refuse(said));
    if flag(args, "--edit-world") {
        store::edit_world();
    }
    if let Some(arch) = numbers(args, "--arch", 4) {
        let (x, z) = (arch[0] * 100.0, arch[1] * 100.0);
        let t = Instant::now();
        let finest = (arch[3].max(1.0).log2().round() as usize).min(rings::RINGS - 1);
        let (chunks, bytes) = shapes::arch(x, terrain::height(x as i32, z as i32) as f64, z, arch[2] as f32 * 100.0, finest);
        println!("an arch of {} m kept in the world: {chunks} chunks, {:.1} MB, in {:.1} s", arch[2], bytes as f64 / 1e6, t.elapsed().as_secs_f64());
    }
}

/// Plants the tree `--plant` tells of, in the world.
fn plant_tree(args: &[String]) {
    if let Some(tree) = arg::<String>(args, "--plant") {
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
}

/// Where the player's generated worlds are.
fn worlds_folder(args: &[String]) -> PathBuf {
    let folder = arg::<String>(args, "--worlds").map(PathBuf::from).or_else(|| data_folder().map(|data| data.join("worlds")));
    folder.unwrap_or_else(|| refuse("--worlds: where the worlds are kept has to be said, there is no home folder".into()))
}

/// The generated world the command line names, made first if it is a new one: none if it names none.
fn asked_world(args: &[String]) -> Option<PathBuf> {
    let Some(seed) = arg::<u64>(args, "--new-world") else { return arg::<String>(args, "--world").map(PathBuf::from) };
    let folder = worlds_folder(args);
    let world = making::of_seed(&folder, seed).folder;
    if !world.exists() {
        let job = making::Job::world(seed, &folder);
        let mut said = String::new();
        loop {
            let told = job.told();
            if told.what != said {
                println!("{:>3.0}% {}", told.done * 100.0, told.what);
                said = told.what;
            }
            match told.ended {
                Some(Ok(())) => break,
                Some(Err(wrong)) => refuse(wrong),
                None => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
    }
    Some(world)
}

/// Opens the generated world in `folder`, and says what it has: where the camera starts in it.
fn open_atlas(args: &[String], folder: &std::path::Path) -> Vec<f64> {
    // (Those made here have their store in a folder of theirs: making.rs.)
    atlas::SMALL.store(!flag(args, "--flat"), std::sync::atomic::Ordering::Relaxed);
    atlas::RIVERS.store(!flag(args, "--dry"), std::sync::atomic::Ordering::Relaxed);
    let tiles = Some(folder.join("tiles")).filter(|tiles| tiles.exists());
    let atlas = atlas::open(tiles.as_deref().unwrap_or(folder)).unwrap_or_else(|said| refuse(said));
    println!("the world of seed {}, {:.0} km by {:.0} km; its natural wonders:", atlas.about.seed, atlas.extent()[0], atlas.extent()[1]);
    for (k, wonder) in atlas.about.wonders.iter().enumerate() {
        println!("  {:>2} {}, {:.0} km east, {:.0} km north", k + 1, wonder.name, wonder.at[0] / 1e3, wonder.at[1] / 1e3);
    }
    let count = atlas.about.wonders.len();
    if let Some(asked) = arg::<usize>(args, "--wonder") {
        let k = asked.checked_sub(1).filter(|&k| k < count).unwrap_or_else(|| refuse(format!("--wonder {asked}: this world has {count}")));
        return game::over_wonder(atlas, k).to_vec();
    }
    let start = atlas.place(atlas.about.start) / 100.0;
    vec![start.x, FIRST_ABOVE, start.z, -0.62, -0.12]
}

/// One of the programs, as the command line says.
pub fn run(program: Program) {
    let args: Vec<String> = std::env::args().collect();
    known(&args);
    let (viewer, screenshot) = (program == Program::Viewer, arg::<String>(&args, "--screenshot"));
    if program == Program::World {
        if let (Some(page), Some(file)) = (arg::<String>(&args, "--menu"), &screenshot) {
            return picture::of_the_menu(&args, worlds_folder(&args), &page, file);
        }
        // (In a window, the menu asks which world. A picture without one, or a place said, is of the world to try things on.)
        let world = asked_world(&args).or_else(|| (screenshot.is_some() || flag(&args, "--cam") || flag(&args, "--wonder")).then(|| making::TRIAL_WORLD.into()));
        return match (screenshot, world) {
            (Some(file), world) => picture::picture(starting(&args, false, world), &args, &file),
            (None, world) => {
                let (menu, without) = (menu::Menu::new(worlds_folder(&args)), without(&args));
                window::run_menu(window::Asking { menu, world, without, starting: std::sync::Arc::new(move |world| starting(&args, false, Some(world))) })
            }
        };
    }
    let start = starting(&args, viewer, None);
    match (screenshot, viewer) {
        (Some(file), _) => picture::picture(start, &args, &file),
        (None, true) => viewer::run(start),
        (None, false) => window::run(start),
    }
}

/// Where and how a program starts: the viewer, or the game, in the generated world of that folder if one is given. Opens the world, and the save.
fn starting(args: &[String], viewer: bool, world: Option<PathBuf>) -> Start {
    let generated = world.is_some();
    let map = world.as_deref().map(making::map_of);
    // (Karst's start: on the slope above the lake.)
    let begin = world.map_or(vec![-92.0, 1.8, 461.0, -0.62, 0.03], |world| open_atlas(args, &world));
    let cam = numbers(args, "--cam", 5).unwrap_or(begin);
    let sun = numbers(args, "--sun", 2).unwrap_or(vec![-2.2, 0.45]);
    match arg::<String>(args, "--scene").as_deref() {
        None => {}
        Some("clutter") => terrain::CLUTTER.store(true, std::sync::atomic::Ordering::Relaxed),
        Some(other) => panic!("no scene is called {other}"),
    }
    // (A wood to try loading on: so many trees round the start, one to a square of so many metres.)
    if let Some(count) = arg::<usize>(args, "--forest") {
        trees::plant(count, cam[0] * 100.0, cam[2] * 100.0, arg::<f32>(args, "--spacing").unwrap_or(8.0) * 100.0);
    }
    set_rings(args);
    let shadows = arg::<String>(args, "--shadows").map(|asked| gpu::SHADOWS.iter().position(|named| named.0 == asked).unwrap_or_else(|| refuse(format!("--shadows {asked}: not one of {}", gpu::SHADOWS.map(|named| named.0).join(", ")))));
    let kept = if generated { (KEPT_MB, KEPT_MB as u64) } else { (CACHE_MB, PARKED_MB) };
    let mut start = Start { cam, sun, hour: arg(args, "--hour"), month: arg(args, "--month").unwrap_or(5.5), weather: arg(args, "--weather"), temp: arg(args, "--temp"), haze: [arg(args, "--mist"), arg(args, "--fog"), arg(args, "--rays")], cache: (arg::<usize>(args, "--cache").unwrap_or(kept.0) << 20, arg::<u64>(args, "--parked").unwrap_or(kept.1) << 20), map, viewer: None, resume: false, detail: false, shadows, without: without(args) };
    if viewer {
        // (Its scene in place of the land; a clock that runs, at ten in
        // the morning, and a clear sky, if nothing else is asked.)
        terrain::VIEWER.store(true, std::sync::atomic::Ordering::Relaxed);
        start.cam = vec![0.0, 1.0, 0.0, 0.0, 0.0];
        start.hour = start.hour.or(Some(10.0));
        start.weather = start.weather.or(Some(0.0));
        start.viewer = Some(viewer::Viewer::new(args));
    }
    if generated {
        // (Its weather is that of the place and the hour: mid-morning, unless the sun is placed by hand.)
        start.hour = start.hour.or(if flag(args, "--sun") { None } else { Some(10.0) });
    }
    // The save: the game's own in a window, and none without one, unless a folder is named.
    let picture_asked = flag(args, "--screenshot");
    // (The data folder is not asked for where nothing is kept in it: asking moves the one of before.)
    let folder = arg::<String>(args, "--save").map(PathBuf::from).or_else(|| if picture_asked || viewer { None } else { data_folder().map(|data| data.join(atlas::there().map_or("save".into(), |atlas| format!("save-{}", atlas.about.seed)))) });
    // The world's own store, before any land is made: what is in it is part of the land.
    if !viewer && !generated {
        open_world(args);
    }
    plant_tree(args);
    if let Some(folder) = folder.filter(|_| !viewer) {
        if let Err(said) = store::open(&folder, false) {
            eprintln!("{said}. Nothing will be kept.");
        }
        // (Where it says, not where the save does, if a place is asked for.)
        start.resume = !flag(args, "--cam") && !flag(args, "--wonder");
        start.detail = !flag(args, "--rings");
    }
    start
}
