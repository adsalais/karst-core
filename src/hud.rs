//! What is written over the picture: the loading screen, the readout, the
//! clock and the sliders, and the viewer's menu.
//! The lettering is drawn by shaders/blit.wgsl; the texts are here.

use bytemuck::{Pod, Zeroable};

/// The readout in the window's top left corner: lines of characters.
pub const READOUT_COLS: usize = 20;
pub const READOUT_ROWS: usize = 11;

/// How many characters the line over the loading screen's bar may have.
const SAYS_MOST: usize = 72;

/// The project's name, on the loading screen.
const NAME: &str = "KARST8";
/// The keys, listed on the loading screen (and at the top of lib.rs).
pub const KEYS: [&str; 17] = [
    "CLICK OR TAB   MOUSE LOOK",
    "ESC OR TAB     FREE THE MOUSE",
    "WASD           MOVE     SHIFT  FASTER",
    "F              WALK / FLY",
    "WALKING        SPACE  JUMP",
    "MOUSE TAKEN    LEFT  DIG    RIGHT  BUILD    WHEEL  THE SIZE OF BOTH",
    "FLYING         SPACE / C  UP / DOWN    CTRL  100 TIMES FASTER",
    "ARROWS         MOVE THE SUN BY HAND",
    "MOUSE FREE     SLIDERS: THE TIME OF DAY, THE DATE, THE WEATHER, THE TEMPERATURE",
    "Y              THE WEATHER GOES ITS OWN WAY AGAIN",
    "V              VOXEL VIEW: THE OCTREES, EACH CHUNK IN ITS COLOUR",
    "R              STEPS VIEW: THE STEPS OF EACH RAY TOWARD THE SUN",
    "               BLUE TO 64  GREEN TO 128  YELLOW TO 256  ORANGE MORE  RED ALL 512",
    "P              A SUN RAY FOR EVERY PIXEL / FOR ONE IN FOUR",
    "T              FRAMES BLENDED (STEADIER) / EACH AS IT IS DRAWN",
    "X              THE EXPOSURE FOLLOWS THE PICTURE / STAYS AS IT IS",
    "F1             READOUT",
];
/// The sliders at the bottom of the window while the mouse is free, from
/// the bottom up, are some of these: the time of day, by minutes, the
/// date, by days (30 to a month), the weather from clear to storm, the
/// temperature at the lake from `TEMP_LOW` to `TEMP_HIGH` degrees; and in
/// the viewer how much snow lies, to `SNOW_MOST` cm, a tree's seed, to
/// `SEEDS`, and its age, from `AGE_LEAST` to 1.
#[derive(Clone, Copy, PartialEq)]
pub enum Slider {
    Time,
    Date,
    Weather,
    Temp,
    Snow,
    Seed,
    Age,
}
/// Their names, and how many parts the ticks of each cut it into.
const SLIDER_NAMES: [&str; 7] = ["TIME", "DATE", "WEATHER", "TEMP", "SNOW", "SEED", "AGE"];
const SLIDER_PARTS: [i32; 7] = [8, 12, 10, 13, 10, 11, 9];
/// The most sliders there are at once.
pub const SLIDERS_MOST: usize = 8;
pub const TEMP_LOW: f32 = -25.0;
pub const TEMP_HIGH: f32 = 40.0;
/// (On steep ground it takes some 19 cm for all of it to be white: light.wgsl.)
pub const SNOW_MOST: f32 = 20.0;
pub const SEEDS: u32 = 99;
pub const AGE_LEAST: f32 = 0.1;
/// Where they are, in dots (a 360th of the window's height, a pixel at
/// the least): each this far above the one before, the first this far
/// above the bottom; and from this share of the window's width to that
/// one. (blit.wgsl, which draws them, is given the same numbers.)
const SLIDER_ROW: i32 = 14;
const SLIDER_SPAN: (i32, i32, i32) = (1, 4, 5);
const MONTHS: &str = "JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC";
/// The viewer's menu, down the left of the window: its top, in dots,
/// under the readout, and how many of its lines show at once: the wheel
/// brings the others. (Lettering of 2 dots, as the clock's.)
const MENU_TOP: i32 = 96;
pub const MENU_SHOWN: usize = 12;

/// How many characters wide the viewer's menu is.
fn menu_cols() -> usize {
    crate::viewer::MENU.iter().map(|e| e.name().len()).max().unwrap()
}

/// How far down the menu can be turned: the most lines that can be above the first one shown.
pub fn menu_scroll_most() -> usize {
    crate::viewer::MENU.len().saturating_sub(MENU_SHOWN)
}

/// Which line of the viewer's menu, turned `scroll` lines down, is at (x, y) of a window `h` high.
pub fn menu_at(h: u32, x: f64, y: f64, scroll: usize) -> Option<usize> {
    let dot = (h / 360).max(1) as f64;
    let line = ((y - MENU_TOP as f64 * dot) / (14.0 * dot)).floor();
    (x >= 6.0 * dot && x < (10 + (menu_cols() * 4 + 1) * 2) as f64 * dot && line >= 0.0 && (line as usize) < MENU_SHOWN.min(crate::viewer::MENU.len())).then_some(line as usize + scroll)
}

/// Which of the first `count` sliders is at (x, y) of a window `w` by
/// `h`, if `only` allows it, and how far along it (0 to 1). (While one is
/// dragged, `only` is that one, and the mouse may leave it.)
pub fn slider_at(w: u32, h: u32, x: f64, y: f64, only: Option<usize>, count: usize) -> Option<(usize, f32)> {
    let dot = (h / 360).max(1) as f64;
    let (x0, x1) = ((w as i32 * SLIDER_SPAN.0 / SLIDER_SPAN.2) as f64, (w as i32 * SLIDER_SPAN.1 / SLIDER_SPAN.2) as f64);
    let along = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f32;
    if let Some(k) = only {
        return Some((k, along));
    }
    if x < x0 - 4.0 * dot || x > x1 + 4.0 * dot {
        return None;
    }
    (0..count).position(|k| (y - (h as f64 - (SLIDER_ROW * (k as i32 + 1)) as f64 * dot)).abs() <= 6.0 * dot).map(|k| (k, along))
}

/// Shown in place of the progress bar once the world is ready: with no
/// game to go on with; with one; and when a new game has been asked
/// for, which takes the save away (`Loading::line`).
const ENTER: [&str; 3] = ["PRESS SPACE TO ENTER", "SPACE  CONTINUE    N  NEW GAME", "N  ERASE THE SAVE    ESC  KEEP IT"];

/// A character's place in the font of blit.wgsl: the digits, the letters,
/// then ". : space / -". Anything else is a space.
fn glyph(ch: char) -> u32 {
    match ch.to_ascii_uppercase() {
        c @ '0'..='9' => c as u32 - '0' as u32,
        c @ 'A'..='Z' => c as u32 - 'A' as u32 + 10,
        '.' => 36,
        ':' => 37,
        '/' => 39,
        '-' => 40,
        _ => 38,
    }
}

/// A WGSL constant holding `text` as glyphs.
fn lettering(name: &str, text: &str) -> String {
    let glyphs: Vec<String> = text.chars().map(|c| format!("{}u", glyph(c))).collect();
    format!("const {name}: array<u32, {}> = array<u32, {}>({});\n", glyphs.len(), glyphs.len(), glyphs.join(", "))
}

/// The constants blit.wgsl takes from here: the texts and their measures.
pub fn wgsl() -> String {
    // (Each in the middle of a line as long as the longest.)
    let enter_len = ENTER.iter().map(|l| l.len()).max().unwrap();
    let enter: String = ENTER.iter().map(|l| format!("{l:^enter_len$}")).collect();
    let cols = KEYS.iter().map(|l| l.len()).max().unwrap();
    let keys: String = KEYS.iter().map(|l| format!("{l:cols$}")).collect();
    let names: String = SLIDER_NAMES.iter().map(|l| format!("{l:7}")).collect();
    let words: String = crate::weather::NAMES.iter().map(|l| format!("{l:>8}")).collect();
    let list = |v: Vec<String>| v.join(", ");
    let menu = crate::viewer::MENU;
    let lines: String = menu.iter().map(|e| format!("{:1$}", e.name(), menu_cols())).collect();
    let mut out = String::new();
    for (name, value) in [("SAYS_MOST: u32", format!("{SAYS_MOST}u")), ("READOUT_COLS: u32", format!("{READOUT_COLS}u")), ("READOUT_ROWS: u32", format!("{READOUT_ROWS}u")), ("NAME_LEN: i32", NAME.len().to_string()), ("ENTER_LEN: i32", enter_len.to_string()), ("KEYS_COLS: i32", cols.to_string()), ("KEYS_LINES: i32", KEYS.len().to_string()), ("SLIDER_ROW: i32", SLIDER_ROW.to_string()), ("SLIDER_SPAN: vec3<i32>", format!("vec3<i32>({}, {}, {})", SLIDER_SPAN.0, SLIDER_SPAN.1, SLIDER_SPAN.2)), ("SLIDER_PARTS: array<i32, 7>", format!("array<i32, 7>({})", list(SLIDER_PARTS.iter().map(|p| p.to_string()).collect()))), ("MENU_TOP: i32", MENU_TOP.to_string()), ("MENU_SHOWN: i32", MENU_SHOWN.to_string()), ("MENU_LINES: i32", menu.len().to_string()), ("MENU_COLS: i32", menu_cols().to_string()), (&format!("MENU_HEADINGS: array<u32, {}>", menu.len()), format!("array<u32, {}>({})", menu.len(), list(menu.iter().map(|e| format!("{}u", e.heading() as u32)).collect())))] {
        out += &format!("const {name} = {value};\n");
    }
    out + &lettering("WEATHER_WORDS", &words) + &lettering("SLIDER_NAMES", &names) + &lettering("MONTHS", MONTHS) + &lettering("NAME", NAME) + &lettering("ENTER", &enter) + &lettering("KEYS", &keys) + &lettering("MENU_NAMES", &lines)
}

/// The loading screen: how much is done (0 to 1), whether all of it is and
/// a key is waited for, and how much of the screen's veil is left (1, then
/// fading to 0 once the key is pressed).
pub struct Loading {
    pub done: f32,
    /// What it is that is done, over the bar: `SAYS_MOST` characters at the most.
    pub says: String,
    pub ready: bool,
    /// Which line invites in, once ready (`ENTER`).
    pub line: u32,
    pub veil: f32,
}

/// What a frame has over the picture.
#[derive(Default)]
pub struct Screen<'a> {
    pub loading: Option<Loading>,
    pub readout: Option<&'a [String]>,
    /// The mark at the middle of the window.
    pub crosshair: bool,
    /// The clock and the calendar, in the top right corner, with the
    /// temperature and the weather in a word.
    pub clock: Option<Clock>,
    /// The sliders at the bottom, from the bottom up: which, and how far along each knob is (0 to 1).
    pub sliders: Vec<(Slider, f32)>,
    /// The viewer's menu: which line of it is chosen, and how many lines it is turned down.
    pub menu: Option<(usize, usize)>,
}

/// What the clock shows.
#[derive(Clone, Copy)]
pub struct Clock {
    /// The hour (none while the sun is placed by hand) and the month (0 to 12).
    pub hour: Option<f32>,
    pub month: f32,
    /// The temperature where the camera stands (C).
    pub temp_here: f32,
    /// The weather's word: which of `weather::NAMES`.
    pub word: u32,
}

/// `Screen` as blit.wgsl is given it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Hud {
    size: [u32; 2],
    /// 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    /// crosshair, 16: the colours are to be made ready for the screen here,
    /// 32: the clock, 128: the viewer's menu.
    flags: u32,
    frame: u32,
    done: f32,
    veil: f32,
    /// The hour (negative: the sun is placed by hand) and the month.
    hour: f32,
    month: f32,
    temp_here: f32,
    word: u32,
    /// Which line of the viewer's menu is chosen, and how many lines it is turned down.
    picked: u32,
    scroll: u32,
    /// How many sliders there are, and how many characters `says` has;
    /// then which each slider is, and how far along its knob.
    sliders: [u32; 4],
    kinds: [[u32; 4]; SLIDERS_MOST / 4],
    along: [[f32; 4]; SLIDERS_MOST / 4],
    readout: [[u32; 4]; READOUT_COLS * READOUT_ROWS / 4],
    /// The line over the loading screen's bar.
    says: [[u32; 4]; SAYS_MOST / 4],
}

impl Hud {
    pub fn new(size: [u32; 2], frame: u32, encode: bool, screen: &Screen) -> Hud {
        let mut readout = [[glyph(' '); 4]; READOUT_COLS * READOUT_ROWS / 4];
        for (row, line) in screen.readout.unwrap_or(&[]).iter().take(READOUT_ROWS).enumerate() {
            for (col, ch) in line.chars().take(READOUT_COLS).enumerate() {
                let k = row * READOUT_COLS + col;
                readout[k / 4][k % 4] = glyph(ch);
            }
        }
        let mut says = [[glyph(' '); 4]; SAYS_MOST / 4];
        let said = screen.loading.as_ref().filter(|l| !l.ready).map_or("", |l| &l.says);
        said.chars().take(SAYS_MOST).enumerate().for_each(|(k, ch)| says[k / 4][k % 4] = glyph(ch));
        let (done, ready, veil, line) = screen.loading.as_ref().map_or((0.0, false, 0.0, 0), |l| (l.done, l.ready, l.veil, l.line));
        let flags = screen.readout.is_some() as u32 | (screen.loading.is_some() as u32) << 1 | (ready as u32) << 2 | (screen.crosshair as u32) << 3 | (encode as u32) << 4 | (screen.clock.is_some() as u32) << 5 | (screen.menu.is_some() as u32) << 7 | line << 8;
        let c = screen.clock.unwrap_or(Clock { hour: None, month: 0.0, temp_here: 0.0, word: 0 });
        let (mut kinds, mut along) = ([[0; 4]; SLIDERS_MOST / 4], [[0.0; 4]; SLIDERS_MOST / 4]);
        for (k, (slider, at)) in screen.sliders.iter().take(SLIDERS_MOST).enumerate() {
            (kinds[k / 4][k % 4], along[k / 4][k % 4]) = (*slider as u32, at.clamp(0.0, 1.0));
        }
        let (picked, scroll) = screen.menu.unwrap_or((0, 0));
        Hud { size, flags, frame, done, veil, hour: c.hour.unwrap_or(-1.0), month: c.month.rem_euclid(12.0), temp_here: c.temp_here, word: c.word, picked: picked as u32, scroll: scroll as u32, sliders: [screen.sliders.len().min(SLIDERS_MOST) as u32, said.chars().count().min(SAYS_MOST) as u32, 0, 0], kinds, along, readout, says }
    }
}
