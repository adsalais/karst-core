//! The title screen: the project's name, the buttons under it, the
//! settings, and the bar that says how much of the world is there. And
//! a small bar like it in the game, while more detail comes.
//!
//! What is on it, and where, is worked out here as a list of marks
//! (`Mark`), that blit.wgsl draws one over the other. The mouse is asked
//! of the same places (`Title::at`, `Title::track`). The game's sliders
//! are such marks too (sliders.rs).

use crate::ui::hud::glyph;
use crate::world::rings;
use crate::ui::sliders::{self, Slider, Track};
use bytemuck::{Pod, Zeroable};

const NAME: &str = "KARST-CORE";
/// Over the bar while the world is built (`Loading::once`): the wait is for this start alone.
const ONCE: &str = "THIS IS DONE ONCE - THE NEXT STARTS WILL SKIP IT";
/// The keys one plays with, listed in the settings. (Those for looking
/// into how the picture is made are at the top of lib.rs alone.)
pub const KEYS: [&str; 7] = [
    "CLICK          MOUSE LOOK",
    "ESC OR TAB     FREE THE MOUSE AND SHOW THE WORLD SLIDERS",
    "WASD           MOVE     SHIFT  FASTER",
    "F              WALK / FLY",
    "WALKING        SPACE  JUMP",
    "MOUSE TAKEN    LEFT  DIG    RIGHT  BUILD    WHEEL  THE SIZE OF BOTH",
    "FLYING         SPACE / C  UP / DOWN    CTRL  100 TIMES FASTER",
];

/// That line of them in a generated world, where nothing is dug or built yet (atlas.rs).
const WONDERS: &str = "N  SHIFT N     NEXT WONDER OR LAST    M  MAP: CLICK TO GO THERE";

pub fn keys() -> [&'static str; 7] {
    let generated = crate::world::atlas::there().is_some();
    KEYS.map(|keys| if generated && keys.starts_with("MOUSE TAKEN") { WONDERS } else { keys })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Start,
    /// A new game has been asked for and there is one already: is it to go?
    Erase,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button {
    Continue,
    New,
    Settings,
    Keep,
    Erase,
    Back,
}

impl Button {
    fn says(self) -> &'static str {
        match self {
            Button::Continue => "CONTINUE",
            Button::New => "NEW GAME",
            Button::Settings => "SETTINGS",
            Button::Keep => "KEEP MY GAME",
            Button::Erase => "ERASE AND START AGAIN",
            Button::Back => "BACK",
        }
    }
}

/// Where one is on the title screen.
pub struct Title {
    pub page: Page,
    /// Which of the page's sliders and buttons, from the top down, the mouse or the arrows are on.
    pub chosen: usize,
    /// Which of the page's sliders the mouse holds.
    pub held: Option<usize>,
    /// There is a game to go on with: a save with the player in it.
    pub saved: bool,
    /// A button that goes into the game has been pressed: as soon as the world is there.
    pub going_in: bool,
}

/// How much is loaded, and how much of the title screen is left.
pub struct Loading {
    /// 0 to 1.
    pub done: f32,
    /// What it is that is done, over the bar.
    pub says: String,
    /// It is the world being built, which only the first start waits for (`ONCE`).
    pub once: bool,
    pub ready: bool,
    /// How much of the title screen is over the picture: 1, then fading to 0 once it has been left.
    pub veil: f32,
}

/// One thing drawn, a rectangle of pixels: from (x, y) to before (x, y), then what it is.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Mark {
    pub at: [i32; 4],
    /// What (`SHADE` and on), how many pixels a dot of it is, how bright (0 to 255), and for lettering its first glyph.
    pub kind: u32,
    dot: u32,
    bright: u32,
    first: u32,
}

/// The picture is darker there; it is lighter there; only its edge is; and lettering.
pub const SHADE: u32 = 0;
pub const FILL: u32 = 1;
pub const FRAME: u32 = 2;
pub const LETTERS: u32 = 3;

/// The most marks and glyphs there are at once.
pub const MARKS_MOST: usize = 128;
pub const GLYPHS_MOST: usize = 1024;

/// Everything here is placed in dots, from the top of the window and
/// from its middle line: as many pixels each as a 360th of its height, or
/// a 640th of its width if that is less, and one at the least.
pub fn dot((w, h): (u32, u32)) -> i32 {
    (h / 360).min(w / 640).max(1) as i32
}

/// How high a button is.
pub const BUTTON: i32 = 22;

/// How far down the name is: the buttons and the settings go by it. (Dots.)
fn top(size: (u32, u32)) -> i32 {
    size.1 as i32 / dot(size) / 5
}

/// The settings' panel: how far each way from the middle line, and how far under `top` it begins.
const PANEL: (i32, i32) = (150, 36);
/// The sliders in it: how far under its top the first is, how far apart
/// they are, and in each how far each way its track goes and how far
/// under its title that is.
const FIRST: i32 = 10;
const APART: i32 = 42;
const TRACK: (i32, i32) = (110, 13);
/// And how far under the last of them the keys begin, the button, and the panel's end.
const UNDER: (i32, i32, i32) = (6, 66, 96);

impl Title {
    pub fn new() -> Title {
        Title { page: Page::Start, chosen: 0, held: None, saved: false, going_in: false }
    }

    pub fn open(&mut self, page: Page) {
        (self.page, self.chosen, self.held) = (page, 0, None);
    }

    /// The page's buttons, from the top down: none once one that goes into the game has been pressed.
    pub fn buttons(&self) -> &'static [Button] {
        match self.page {
            _ if self.going_in => &[],
            Page::Start if self.saved => &[Button::Continue, Button::New, Button::Settings],
            Page::Start => &[Button::New, Button::Settings],
            Page::Erase => &[Button::Keep, Button::Erase],
            Page::Settings => &[Button::Back],
        }
    }

    /// And its sliders, over the buttons.
    pub fn sliders(&self) -> &'static [Slider] {
        if self.page == Page::Settings { &[Slider::Detail, Slider::Shadows] } else { &[] }
    }

    /// Where the title of slider `k` is, under `top`: the one after the last is where what is under them begins.
    fn title_of(k: usize) -> i32 {
        PANEL.1 + FIRST + APART * k as i32
    }

    /// Where the track of slider `k` is.
    pub fn track(&self, size: (u32, u32), k: usize) -> Track {
        Track { half: TRACK.0, y: top(size) + Title::title_of(k) + TRACK.1 }
    }

    /// Where button `k` is, in dots: how far each way from the middle line, and from where to where.
    fn place(&self, size: (u32, u32), k: usize) -> (i32, i32, i32) {
        let (half, under) = match self.page {
            Page::Start => (60, 54),
            Page::Erase => (100, 84),
            Page::Settings => (60, Title::title_of(self.sliders().len()) + UNDER.1),
        };
        let y = top(size) + under + 28 * k as i32;
        (half, y, y + BUTTON)
    }

    /// Which of the sliders and buttons (counted after them) is at `at` in a window of `size`.
    pub fn at(&self, size: (u32, u32), at: (f64, f64)) -> Option<usize> {
        let (x, y) = in_dots(size, at);
        let sliders = self.sliders().len();
        (0..sliders).find(|&k| self.track(size, k).at(size, at, false).is_some()).or_else(|| {
            (0..self.buttons().len()).find(|&k| {
                let (half, from, to) = self.place(size, k);
                x.abs() < half as f64 && (from as f64..to as f64).contains(&y)
            }).map(|k| sliders + k)
        })
    }
}

/// A place in a window of `size` in dots, from its middle line and its top.
pub fn in_dots(size: (u32, u32), (x, y): (f64, f64)) -> (f64, f64) {
    let dot = dot(size) as f64;
    ((x - (size.0 / 2) as f64) / dot, y / dot)
}

/// What is drawn: the marks, and the lettering they have.
pub type Marks = (Vec<Mark>, Vec<u32>);

/// The marks made so far.
pub struct Sheet {
    /// How much of them shows (0 to 1).
    veil: f32,
    dot: i32,
    /// The middle line, in pixels.
    middle: i32,
    pub marks: Vec<Mark>,
    pub glyphs: Vec<u32>,
}

impl Sheet {
    pub fn new(size: (u32, u32), veil: f32) -> Sheet {
        Sheet { veil, dot: dot(size), middle: size.0 as i32 / 2, marks: Vec::new(), glyphs: Vec::new() }
    }

    /// A bar that goes so far each way from the middle line, `done` of it (0 to 1) lit.
    fn bar(&mut self, half: i32, y: i32, done: f32) {
        self.bar_at((-half, y), half, done);
    }

    /// The same, from (x, y) on.
    pub fn bar_at(&mut self, (x, y): (i32, i32), half: i32, done: f32) {
        self.put(FILL, 0.22, (x, y), (x + 2 * half, y + 2));
        self.put(FILL, 1.0, (x, y), (x + (done.clamp(0.0, 1.0) * 2.0 * half as f32) as i32, y + 2));
    }

    /// A button from (x, y) to (x, y).
    pub fn button(&mut self, from: (i32, i32), to: (i32, i32), chosen: bool, says: &str) {
        self.put(SHADE, 0.45, from, to);
        if chosen {
            self.put(FILL, 0.22, from, to);
        }
        self.put(FRAME, if chosen { 1.0 } else { 0.3 }, from, to);
        self.centred(2, if chosen { 1.0 } else { 0.75 }, ((from.0 + to.0) / 2, from.1 + 6), says);
    }

    /// The program's name, its middle and its top at (x, y).
    pub fn name(&mut self, at: (i32, i32)) {
        let first = self.glyphs.len();
        self.centred(6, 1.0, at, NAME);
        // (Its K a wider one: so large, the font's could be read as an H.)
        self.glyphs[first] = crate::ui::hud::BIG_K;
    }

    /// A rectangle: from (x, y) to (x, y), in dots.
    pub fn put(&mut self, kind: u32, bright: f32, from: (i32, i32), to: (i32, i32)) {
        let (d, m) = (self.dot, self.middle);
        self.marks.push(Mark { at: [m + from.0 * d, from.1 * d, m + to.0 * d, to.1 * d], kind, dot: d as u32, bright: (bright * self.veil * 255.0) as u32, first: self.glyphs.len() as u32 });
    }

    /// Lettering with its top left corner at (x, y), so many dots to the font's own.
    pub fn text(&mut self, size: i32, bright: f32, (x, y): (i32, i32), says: &str) {
        self.put(LETTERS, bright, (x, y), (x + wide(size, says) + size, y + 5 * size));
        self.marks.last_mut().unwrap().dot *= size as u32;
        self.glyphs.extend(says.chars().map(glyph));
    }

    pub fn centred(&mut self, size: i32, bright: f32, (x, y): (i32, i32), says: &str) {
        self.text(size, bright, (x - wide(size, says) / 2, y), says);
    }
}

/// How many dots wide lettering is.
pub fn wide(size: i32, says: &str) -> i32 {
    (says.len() as i32 * 4 - 1) * size
}

/// All that is on the title screen in a window of `size`. (Once it has been left its name alone, which fades with the rest.)
/// `along`: how far along the knob of each of its sliders is.
pub fn marks(size: (u32, u32), title: &Title, loading: &Loading, along: &dyn Fn(Slider) -> f32) -> Marks {
    let top = top(size);
    let mut on = Sheet::new(size, loading.veil);
    on.name((0, top));
    match title.page {
        Page::Start => {}
        Page::Erase => {
            on.centred(1, 1.0, (0, top + 56), "A NEW GAME TAKES THE PLACE OF THE ONE YOU HAVE:");
            on.centred(1, 1.0, (0, top + 66), "WHAT YOU DUG AND BUILT WILL BE GONE");
        }
        Page::Settings => settings(&mut on, size, title, along),
    }
    for (k, button) in title.buttons().iter().enumerate() {
        let (half, from, to) = title.place(size, k);
        let chosen = title.sliders().len() + k == title.chosen;
        on.button((-half, from), (half, to), chosen, button.says());
    }
    if !loading.ready {
        let y = size.1 as i32 / on.dot * 8 / 9;
        on.bar(108, y, loading.done);
        on.centred(1, 0.9, (0, y - 8), &loading.says);
        if loading.once {
            on.centred(1, 0.6, (0, y - 16), ONCE);
        }
    }
    (on.marks, on.glyphs)
}

/// In the game, while more detail comes that has been asked for (`Game::set_detail`): that it does, and how much of it is there.
pub fn coming(on: &mut Sheet, done: f32) {
    on.put(SHADE, 0.45, (-40, 6), (40, 24));
    on.centred(1, 0.9, (0, 10), "LOADING DETAIL");
    on.bar(32, 18, done);
}

/// The settings: a panel with the sliders, what each is, and what it costs where it is, and the keys.
fn settings(on: &mut Sheet, size: (u32, u32), title: &Title, along: &dyn Fn(Slider) -> f32) {
    let (top, (half, from)) = (top(size), PANEL);
    let left = 14 - half;
    let under = top + Title::title_of(title.sliders().len());
    on.put(SHADE, 0.6, (-half, top + from), (half, under + UNDER.2));
    on.put(FRAME, 0.3, (-half, top + from), (half, under + UNDER.2));
    for (k, &slider) in title.sliders().iter().enumerate() {
        let (y, at) = (top + Title::title_of(k), along(slider));
        if k == title.chosen {
            on.put(FILL, 0.03, (left - 6, y - 5), (6 - left, y + APART - 6));
        }
        let (name, what, cost) = about(slider, at);
        on.text(1, 1.0, (left, y), name);
        on.text(1, 0.6, (left + wide(1, name) + 9, y), &what);
        title.track(size, k).draw(on, slider, at, Default::default());
        on.centred(1, 0.6, (0, y + TRACK.1 + sliders::WORDS + 10), cost);
    }
    on.put(FILL, 0.3, (left, under - 1), (-left, under));
    for (k, keys) in keys().iter().enumerate() {
        on.text(1, 0.8, (left, under + UNDER.0 + 8 * k as i32), keys);
    }
}

/// What a slider of the settings is called there, what that means, and what it asks of the machine `along` its track.
fn about(slider: Slider, along: f32) -> (&'static str, String, &'static str) {
    let step = |most: usize| (along * (most - 1) as f32).round() as usize;
    match slider {
        Slider::Detail => {
            let (nearest, named) = rings::named();
            let at = step(COSTS.len());
            // (Rings that `--rings` has made, and the knob still there: they are told as they are.)
            let what = if named || at != nearest { "HOW FAR AROUND YOU THINGS KEEP THEIR FINE DETAIL".into() } else { format!("RINGS {}", rings::told(" ")) };
            ("DETAIL DISTANCE", what, COSTS[at])
        }
        Slider::Shadows => ("SHADOW QUALITY", "HOW SHARP THE EDGES OF THE SUN SHADOWS ARE".into(), SHADOW_COSTS[step(SHADOW_COSTS.len())]),
        _ => unreachable!("not in the settings"),
    }
}

/// What each of `rings::NAMED` asks of the machine.
const COSTS: [&str; rings::NAMED.len()] = ["THE FASTEST TO LOAD AND TO DRAW", "A GOOD BALANCE", "SLOWER TO LOAD - FOR A GOOD GRAPHICS CARD", "THE SLOWEST TO LOAD - FOR A STRONG GRAPHICS CARD"];

/// And each of `gpu::SHADOWS`.
const SHADOW_COSTS: [&str; crate::gpu::SHADOWS.len()] = ["SOFT EDGES - FOR A SMALL GRAPHICS CARD", "FASTER TO DRAW", "A GOOD BALANCE", "SLOWER TO DRAW - FOR A GOOD GRAPHICS CARD", "A RAY FOR EVERY PIXEL - FOR A STRONG GRAPHICS CARD"];

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(u32, u32); 7] = [(640, 360), (1280, 720), (1920, 1080), (1920, 1200), (2560, 1440), (1000, 1000), (3440, 1440)];

    fn shown(size: (u32, u32), title: &Title, step: usize) -> Marks {
        let loading = Loading { done: 0.5, says: "GROWING THE TREES: TALL OAK 3 OF 5, HALF GROWN".into(), once: true, ready: false, veil: 1.0 };
        marks(size, title, &loading, &|_| step as f32 / (rings::NAMED.len() - 1) as f32)
    }

    /// Every page there is, with a game to go on with and without.
    fn pages() -> impl Iterator<Item = Title> {
        [Page::Start, Page::Erase, Page::Settings].into_iter().flat_map(|page| [false, true].map(|saved| Title { page, saved, ..Title::new() }))
    }

    /// All of a page is sent to the shader, and all of it is in the window, nothing written over anything else.
    #[test]
    fn a_page_fits_the_window_and_what_the_shader_is_given() {
        for size in SIZES {
            for title in pages() {
                for step in 0..rings::NAMED.len() {
                    let (marks, glyphs) = shown(size, &title, step);
                    assert!(marks.len() <= MARKS_MOST && glyphs.len() <= GLYPHS_MOST, "{:?}: {} marks, {} glyphs", title.page, marks.len(), glyphs.len());
                    let written: Vec<[i32; 4]> = marks.iter().filter(|mark| mark.kind == LETTERS).map(|mark| mark.at).collect();
                    for (k, a) in written.iter().enumerate() {
                        assert!(a[0] >= 0 && a[1] >= 0 && a[2] <= size.0 as i32 && a[3] <= size.1 as i32, "{:?} at {size:?}: lettering {k} is at {a:?}", title.page);
                        let over = |b: &[i32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
                        assert!(!written[..k].iter().any(over), "{:?} at {size:?}: lettering {k} at {a:?} is over another", title.page);
                    }
                }
            }
        }
    }

    /// The font has every character that is written. (It has no comma: one was a gap of two spaces.)
    #[test]
    fn all_that_is_written_is_in_the_font() {
        let buttons = [Button::Continue, Button::New, Button::Settings, Button::Keep, Button::Erase, Button::Back].map(Button::says);
        for says in KEYS.iter().chain(&COSTS).chain(&SHADOW_COSTS).chain(&buttons).chain(&[NAME, ONCE, WONDERS]) {
            assert!(says.chars().all(|ch| ch == ' ' || glyph(ch) != glyph(' ')), "{says}");
        }
    }

    /// The mouse finds each button where it is drawn, and the slider's knob where it is.
    #[test]
    fn the_mouse_finds_what_is_drawn() {
        let middle = |at: [i32; 4]| ((at[0] + at[2]) as f64 / 2.0, (at[1] + at[3]) as f64 / 2.0);
        for size in SIZES {
            for title in pages() {
                let (marks, _) = shown(size, &title, 0);
                let frames: Vec<[i32; 4]> = marks.iter().filter(|mark| mark.kind == FRAME).map(|mark| mark.at).skip((title.page == Page::Settings) as usize).collect();
                assert_eq!(frames.len(), title.buttons().len());
                for (k, frame) in frames.into_iter().enumerate() {
                    assert_eq!(title.at(size, middle(frame)), Some(title.sliders().len() + k));
                    assert_eq!(title.at(size, (frame[0] as f64 - 2.0, middle(frame).1)), None);
                }
            }
            let title = Title { page: Page::Settings, ..Title::new() };
            for step in 0..rings::NAMED.len() {
                let knobs: Vec<[i32; 4]> = shown(size, &title, step).0.into_iter().filter(|mark| mark.kind == FILL && mark.at[2] - mark.at[0] == 3 * dot(size)).map(|mark| mark.at).collect();
                assert_eq!(knobs.len(), title.sliders().len());
                for (k, knob) in knobs.into_iter().enumerate() {
                    let track = title.track(size, k);
                    let says = |at, held| track.at(size, at, held).map(|along| (along * (rings::NAMED.len() - 1) as f32).round() as usize);
                    assert_eq!(title.at(size, middle(knob)), Some(k));
                    assert_eq!(says(middle(knob), false), Some(step));
                    assert_eq!(says((middle(knob).0, 0.0), true), Some(step));
                    assert_eq!(says((middle(knob).0, 0.0), false), None);
                }
            }
        }
    }
}
