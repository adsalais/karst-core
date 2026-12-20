//! The title screen: the project's name, the buttons under it, the
//! settings, and the bar that says how much of the world is there. And
//! a small bar like it in the game, while more detail comes.
//!
//! What is on it, and where, is worked out here as a list of marks
//! (`Mark`), that blit.wgsl draws one over the other. The mouse is asked
//! of the same places (`Title::at`, `detail_at`).

use crate::hud::glyph;
use crate::rings;
use bytemuck::{Pod, Zeroable};

const NAME: &str = "KARST8";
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
    /// Which of the page's buttons the mouse or the arrows are on.
    pub chosen: usize,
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
    at: [i32; 4],
    /// What (`SHADE` and on), how many pixels a dot of it is, how bright (0 to 255), and for lettering its first glyph.
    kind: u32,
    dot: u32,
    bright: u32,
    first: u32,
}

/// The picture is darker there; it is lighter there; only its edge is; and lettering. (The same numbers in blit.wgsl.)
const SHADE: u32 = 0;
const FILL: u32 = 1;
const FRAME: u32 = 2;
const LETTERS: u32 = 3;

/// The most marks and glyphs there are at once.
pub const MARKS_MOST: usize = 48;
pub const GLYPHS_MOST: usize = 1024;

/// Everything here is placed in dots, from the top of the window and
/// from its middle line: as many pixels each as a 360th of its height, or
/// a 640th of its width if that is less, and one at the least.
fn dot((w, h): (u32, u32)) -> i32 {
    (h / 360).min(w / 640).max(1) as i32
}

/// How far down the name is: the buttons and the settings go by it. (Dots.)
fn top(size: (u32, u32)) -> i32 {
    size.1 as i32 / dot(size) / 5
}

/// The settings' panel: how far each way from the middle line, and from where to where under `top`.
const PANEL: (i32, i32, i32) = (150, 40, 226);
/// The slider in it: how far each way its ends are from the middle line, and how far under `top`.
const SLIDER: (i32, i32) = (110, 94);

impl Title {
    pub fn new() -> Title {
        Title { page: Page::Start, chosen: 0, saved: false, going_in: false }
    }

    pub fn open(&mut self, page: Page) {
        (self.page, self.chosen) = (page, 0);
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

    /// Where button `k` is, in dots: how far each way from the middle line, and from where to where.
    fn place(&self, size: (u32, u32), k: usize) -> (i32, i32, i32) {
        let (half, under) = match self.page {
            Page::Start => (60, 54),
            Page::Erase => (100, 84),
            Page::Settings => (60, 196),
        };
        let y = top(size) + under + 28 * k as i32;
        (half, y, y + 22)
    }

    /// Which of the buttons is at (x, y) of a window of `size`.
    pub fn at(&self, size: (u32, u32), (x, y): (f64, f64)) -> Option<usize> {
        let (x, y) = in_dots(size, (x, y));
        (0..self.buttons().len()).find(|&k| {
            let (half, from, to) = self.place(size, k);
            x.abs() < half as f64 && (from as f64..to as f64).contains(&y)
        })
    }
}

/// A place in a window of `size` in dots, from its middle line and its top.
fn in_dots(size: (u32, u32), (x, y): (f64, f64)) -> (f64, f64) {
    let dot = dot(size) as f64;
    ((x - (size.0 / 2) as f64) / dot, y / dot)
}

/// Which of `rings::NAMED` the settings' slider says with the mouse at (x, y), if it is on it or has been `held` since it was.
pub fn detail_at(size: (u32, u32), at: (f64, f64), held: bool) -> Option<usize> {
    let ((x, y), half) = (in_dots(size, at), SLIDER.0 as f64);
    let on = x.abs() <= half + 8.0 && (y - (top(size) + SLIDER.1) as f64).abs() <= 8.0;
    let last = (rings::NAMED.len() - 1) as f64;
    (held || on).then(|| ((x + half) / (2.0 * half) * last).round().clamp(0.0, last) as usize)
}

/// What is drawn: the marks, and the lettering they have.
pub type Marks = (Vec<Mark>, Vec<u32>);

/// The marks made so far.
struct Sheet {
    /// How much of them shows (0 to 1).
    veil: f32,
    dot: i32,
    /// The middle line, in pixels.
    middle: i32,
    marks: Vec<Mark>,
    glyphs: Vec<u32>,
}

impl Sheet {
    fn new(size: (u32, u32), veil: f32) -> Sheet {
        Sheet { veil, dot: dot(size), middle: size.0 as i32 / 2, marks: Vec::new(), glyphs: Vec::new() }
    }

    /// A bar that goes so far each way from the middle line, `done` of it (0 to 1) lit.
    fn bar(&mut self, half: i32, y: i32, done: f32) {
        self.put(FILL, 0.22, (-half, y), (half, y + 2));
        self.put(FILL, 1.0, (-half, y), ((done.clamp(0.0, 1.0) * 2.0 * half as f32) as i32 - half, y + 2));
    }

    /// A rectangle: from (x, y) to (x, y), in dots.
    fn put(&mut self, kind: u32, bright: f32, from: (i32, i32), to: (i32, i32)) {
        let (d, m) = (self.dot, self.middle);
        self.marks.push(Mark { at: [m + from.0 * d, from.1 * d, m + to.0 * d, to.1 * d], kind, dot: d as u32, bright: (bright * self.veil * 255.0) as u32, first: self.glyphs.len() as u32 });
    }

    /// Lettering with its top left corner at (x, y), so many dots to the font's own.
    fn text(&mut self, size: i32, bright: f32, (x, y): (i32, i32), says: &str) {
        self.put(LETTERS, bright, (x, y), (x + wide(size, says) + size, y + 5 * size));
        self.marks.last_mut().unwrap().dot *= size as u32;
        self.glyphs.extend(says.chars().map(glyph));
    }

    fn centred(&mut self, size: i32, bright: f32, (x, y): (i32, i32), says: &str) {
        self.text(size, bright, (x - wide(size, says) / 2, y), says);
    }
}

/// How many dots wide lettering is.
fn wide(size: i32, says: &str) -> i32 {
    (says.len() as i32 * 4 - 1) * size
}

/// All that is on the title screen in a window of `size`. (Once it has been left its name alone, which fades with the rest.)
/// `detail`: which of `rings::NAMED` the settings' slider is at, and whether the rings are as that says.
pub fn marks(size: (u32, u32), title: &Title, loading: &Loading, detail: (usize, bool)) -> Marks {
    let top = top(size);
    let mut on = Sheet::new(size, loading.veil);
    on.centred(6, 1.0, (0, top), NAME);
    // (Its K a wider one: so large, the font's could be read as an H.)
    on.glyphs[0] = crate::hud::BIG_K;
    match title.page {
        Page::Start => {}
        Page::Erase => {
            on.centred(1, 1.0, (0, top + 56), "A NEW GAME TAKES THE PLACE OF THE ONE YOU HAVE:");
            on.centred(1, 1.0, (0, top + 66), "WHAT YOU DUG AND BUILT WILL BE GONE");
        }
        Page::Settings => settings(&mut on, top, detail),
    }
    for (k, button) in title.buttons().iter().enumerate() {
        let (half, from, to) = title.place(size, k);
        let chosen = k == title.chosen;
        on.put(SHADE, 0.45, (-half, from), (half, to));
        if chosen {
            on.put(FILL, 0.22, (-half, from), (half, to));
        }
        on.put(FRAME, if chosen { 1.0 } else { 0.3 }, (-half, from), (half, to));
        on.centred(2, if chosen { 1.0 } else { 0.75 }, (0, from + 6), button.says());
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
pub fn coming(size: (u32, u32), done: f32) -> Marks {
    let mut on = Sheet::new(size, 1.0);
    on.put(SHADE, 0.45, (-40, 6), (40, 24));
    on.centred(1, 0.9, (0, 10), "LOADING DETAIL");
    on.bar(32, 18, done);
    (on.marks, on.glyphs)
}

/// The settings: a panel with the slider of how far the detail goes, and the keys.
fn settings(on: &mut Sheet, top: i32, (step, named): (usize, bool)) {
    let (half, from, to) = PANEL;
    let left = 14 - half;
    on.put(SHADE, 0.6, (-half, top + from), (half, top + to));
    on.put(FRAME, 0.3, (-half, top + from), (half, top + to));
    on.text(2, 1.0, (left, top + from + 8), "SETTINGS");
    on.text(1, 1.0, (left, top + from + 28), "DETAIL DISTANCE");
    if !named {
        let says = format!("RINGS {}", rings::told(" "));
        on.text(1, 0.6, (-left - wide(1, &says), top + from + 28), &says);
    }
    on.text(1, 0.6, (left, top + from + 37), "HOW FAR AROUND YOU THINGS KEEP THEIR FINE DETAIL");
    let (reach, y) = (SLIDER.0, top + SLIDER.1);
    let at = |step: usize| 2 * reach * step as i32 / (rings::NAMED.len() as i32 - 1) - reach;
    on.put(FILL, 0.5, (-reach, y), (reach + 1, y + 1));
    for (k, named) in rings::NAMED.iter().enumerate() {
        on.put(FILL, 0.5, (at(k), y - 2), (at(k) + 1, y + 3));
        on.centred(1, if k == step { 1.0 } else { 0.5 }, (at(k), y + 9), named.0);
    }
    on.put(FILL, 1.0, (at(step) - 1, y - 5), (at(step) + 2, y + 6));
    on.centred(1, 0.6, (0, y + 21), COSTS[step]);
    on.put(FILL, 0.3, (left, y + 32), (-left, y + 33));
    for (k, keys) in KEYS.iter().enumerate() {
        on.text(1, 0.8, (left, y + 40 + 8 * k as i32), keys);
    }
}

/// What each of `rings::NAMED` asks of the machine.
const COSTS: [&str; rings::NAMED.len()] = ["THE FASTEST TO LOAD AND TO DRAW", "A GOOD BALANCE", "SLOWER TO LOAD - FOR A GOOD GRAPHICS CARD", "THE SLOWEST TO LOAD - FOR A STRONG GRAPHICS CARD"];

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(u32, u32); 7] = [(640, 360), (1280, 720), (1920, 1080), (1920, 1200), (2560, 1440), (1000, 1000), (3440, 1440)];

    fn shown(size: (u32, u32), title: &Title, step: usize) -> Marks {
        let loading = Loading { done: 0.5, says: "GROWING THE TREES: TALL OAK 3 OF 5, HALF GROWN".into(), once: true, ready: false, veil: 1.0 };
        marks(size, title, &loading, (step, false))
    }

    /// Every page there is, with a game to go on with and without.
    fn pages() -> impl Iterator<Item = Title> {
        [Page::Start, Page::Erase, Page::Settings].into_iter().flat_map(|page| [false, true].map(|saved| Title { page, chosen: 0, saved, going_in: false }))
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
        for says in KEYS.iter().chain(&COSTS).chain(&buttons).chain(&[NAME, ONCE]) {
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
                    assert_eq!(title.at(size, middle(frame)), Some(k));
                    assert_eq!(title.at(size, (frame[0] as f64 - 2.0, middle(frame).1)), None);
                }
            }
            let title = Title { page: Page::Settings, ..Title::new() };
            for step in 0..rings::NAMED.len() {
                let knob = shown(size, &title, step).0.into_iter().find(|mark| mark.kind == FILL && mark.at[2] - mark.at[0] == 3 * dot(size)).expect("a knob").at;
                assert_eq!(detail_at(size, middle(knob), false), Some(step));
                assert_eq!(title.at(size, middle(knob)), None);
                assert_eq!(detail_at(size, (middle(knob).0, 0.0), true), Some(step));
                assert_eq!(detail_at(size, (middle(knob).0, 0.0), false), None);
            }
        }
    }
}
