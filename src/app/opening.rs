//! A generated world being opened, away from the window: its store, the
//! save, the shaders (13 s when the card has them not yet: compiled.rs) and all that goes to the graphics card at first take
//! seconds. Done by the thread that answers the system, the system took the
//! program for dead. The menu goes on being drawn meanwhile, with how
//! far it is (menu.rs).

use crate::app::Start;
use crate::app::game::Game;
use crate::gpu::{Card, Renderer};
use crate::ui::title;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

/// How much of the bar opening the world is. The rest is its land, once there is a game to load it.
const SHARE: f32 = 0.5;

/// The bar while the land is loaded, so much of it (0 to 1).
pub fn land(there: f32) -> (f32, &'static str) {
    (SHARE + (1.0 - SHARE) * there, LOADING)
}

/// What is said over the bar, and once shaders are to be compiled.
pub const LOADING: &str = "LOADING THE WORLD";
const COMPILING: &str = "COMPILING SHADERS - THE NEXT STARTS WILL SKIP IT";
/// How long that takes or so, and all that comes before a game is there without it (s).
const LONG: (f32, f32) = (13.0, 1.5);

pub struct Opening {
    since: Instant,
    /// The renderer is being made, by a card none of our shaders has been compiled for.
    compiling: Arc<AtomicBool>,
    thread: Option<JoinHandle<(Game, Renderer)>>,
}

impl Opening {
    /// Opens the world in `folder`, for a window of `size` and on the graphics card the menu has.
    pub fn begin(folder: PathBuf, starting: Arc<dyn Fn(PathBuf) -> Start + Send + Sync>, card: Card, size: (u32, u32)) -> Opening {
        let compiling = Arc::new(AtomicBool::new(false));
        let told = compiling.clone();
        let thread = std::thread::spawn(move || {
            let start = starting(folder);
            let mut game = start.game();
            told.store(!card.has_shaders(), Ordering::Relaxed);
            let mut renderer = Renderer::on(card, size);
            ready(&start, &mut game, &mut renderer);
            (game, renderer)
        });
        Opening { since: Instant::now(), compiling, thread: Some(thread) }
    }

    /// How far the bar is (0 to 1), and what is said over it. (Nothing in it tells how far it is: the bar comes nearer and nearer to its end.)
    pub fn told(&self) -> (f32, &'static str) {
        let gone = self.since.elapsed().as_secs_f32();
        // (Shaders kept from an older game do not all serve this one: that takes too long is all there is to tell it by.)
        let compiling = self.compiling.load(Ordering::Relaxed) || gone > 2.0 * LONG.1;
        let near = |long: f32| 1.0 - (-2.0 * gone / long).exp();
        (SHARE * (0.3 * near(LONG.1) + 0.7 * near(LONG.0 + LONG.1)), if compiling { COMPILING } else { LOADING })
    }

    /// The game and its renderer, once they are there.
    pub fn over(&mut self) -> Option<(Game, Renderer)> {
        let thread = self.thread.take_if(|thread| thread.is_finished())?;
        Some(thread.join().unwrap_or_else(|why| std::panic::resume_unwind(why)))
    }
}

impl Drop for Opening {
    /// (The window was shut meanwhile: the program does not end in the middle of it.)
    fn drop(&mut self) {
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

/// Makes the game ready to be played in a window.
pub fn ready(start: &Start, game: &mut Game, renderer: &mut Renderer) {
    let generated = crate::world::atlas::there().is_some();
    (game.readout, game.crosshair, game.clock, game.sliders) = (true, true, true, true);
    // (On foot, unless the game gone on with was left flying. A generated world is first seen from the air.)
    if !game.title.saved && !generated {
        game.set_walk(true);
    }
    // (Which world and whether to go on with it has been asked already: menu.rs.)
    game.title.going_in = generated;
    start.settings(game, renderer);
    game.take_trees();
    println!("{}", title::keys().join("\n").to_lowercase());
}
