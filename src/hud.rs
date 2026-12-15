//! What is written over the picture: the loading screen, the readout, the
//! clock and the sliders.
//! The lettering is drawn by shaders/blit.wgsl; the texts are here.

use bytemuck::{Pod, Zeroable};

/// The readout in the window's top left corner: lines of characters.
pub const READOUT_COLS: usize = 20;
pub const READOUT_ROWS: usize = 11;

/// The project's name, on the loading screen.
const NAME: &str = "KARST8";
/// The keys, listed on the loading screen (and at the top of main.rs).
pub const KEYS: [&str; 13] = [
    "CLICK OR TAB   MOUSE LOOK",
    "ESC OR TAB     FREE THE MOUSE",
    "WASD           MOVE     SHIFT  FASTER",
    "F              WALK / FLY",
    "WALKING        SPACE  JUMP",
    "FLYING         SPACE / C  UP / DOWN    CTRL  100 TIMES FASTER",
    "ARROWS         MOVE THE SUN BY HAND",
    "MOUSE FREE     THE SLIDERS SET THE TIME OF DAY AND THE DATE",
    "V              VOXEL VIEW: THE OCTREES, EACH CHUNK IN ITS COLOUR",
    "R              STEPS VIEW: THE STEPS OF EACH RAY TOWARD THE SUN",
    "               BLUE TO 64  GREEN TO 128  YELLOW TO 256  ORANGE MORE  RED ALL 512",
    "P              A SUN RAY FOR EVERY PIXEL / FOR ONE IN FOUR",
    "F1             READOUT",
];
/// The sliders at the bottom of the window while the mouse is free, from
/// the bottom up: the time of day, by minutes, and the date, by days (30
/// to a month).
const SLIDERS: [&str; 2] = ["TIME", "DATE"];
/// Where they are, in dots (a 360th of the window's height, a pixel at
/// the least): each this far above the one before, the first this far
/// above the bottom; and from this share of the window's width to that
/// one. (blit.wgsl, which draws them, is given the same numbers.)
const SLIDER_ROW: i32 = 14;
const SLIDER_SPAN: (i32, i32, i32) = (1, 4, 5);
const MONTHS: &str = "JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC";

/// Which slider is at (x, y) of a window `w` by `h`, if `only` allows it,
/// and how far along it (0 to 1). (While one is dragged, `only` is that
/// one, and the mouse may leave it.)
pub fn slider_at(w: u32, h: u32, x: f64, y: f64, only: Option<usize>) -> Option<(usize, f32)> {
    let dot = (h / 360).max(1) as f64;
    let (x0, x1) = ((w as i32 * SLIDER_SPAN.0 / SLIDER_SPAN.2) as f64, (w as i32 * SLIDER_SPAN.1 / SLIDER_SPAN.2) as f64);
    let along = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f32;
    if let Some(k) = only {
        return Some((k, along));
    }
    if x < x0 - 4.0 * dot || x > x1 + 4.0 * dot {
        return None;
    }
    (0..SLIDERS.len()).position(|k| (y - (h as f64 - (SLIDER_ROW * (k as i32 + 1)) as f64 * dot)).abs() <= 6.0 * dot).map(|k| (k, along))
}

/// Shown in place of the progress bar once the world is ready.
const ENTER: &str = "PRESS SPACE TO ENTER";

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
    let cols = KEYS.iter().map(|l| l.len()).max().unwrap();
    let keys: String = KEYS.iter().map(|l| format!("{l:cols$}")).collect();
    let names: String = SLIDERS.iter().map(|l| format!("{l:4}")).collect();
    format!(
        "const READOUT_COLS: u32 = {READOUT_COLS}u;\nconst READOUT_ROWS: u32 = {READOUT_ROWS}u;\nconst NAME_LEN: i32 = {};\nconst ENTER_LEN: i32 = {};\nconst KEYS_COLS: i32 = {cols};\nconst KEYS_LINES: i32 = {};\nconst SLIDERS: i32 = {};\nconst SLIDER_ROW: i32 = {SLIDER_ROW};\nconst SLIDER_SPAN: vec3<i32> = vec3<i32>({}, {}, {});\nconst BY_HAND: f32 = {:?};\n{}{}{}{}{}",
        NAME.len(),
        ENTER.len(),
        KEYS.len(),
        SLIDERS.len(),
        SLIDER_SPAN.0,
        SLIDER_SPAN.1,
        SLIDER_SPAN.2,
        crate::sky::BY_HAND,
        lettering("SLIDER_NAMES", &names),
        lettering("MONTHS", MONTHS),
        lettering("NAME", NAME),
        lettering("ENTER", ENTER),
        lettering("KEYS", &keys)
    )
}

/// The loading screen: how much is done (0 to 1), whether all of it is and
/// a key is waited for, and how much of the screen's veil is left (1, then
/// fading to 0 once the key is pressed).
pub struct Loading {
    pub done: f32,
    pub ready: bool,
    pub veil: f32,
}

/// What a frame has over the picture.
#[derive(Default)]
pub struct Screen<'a> {
    pub loading: Option<Loading>,
    pub readout: Option<&'a [String]>,
    /// The mark at the middle of the window.
    pub crosshair: bool,
    /// The clock and the calendar, in the top right corner: the hour (none
    /// while the sun is placed by hand) and the month (0 to 12).
    pub clock: Option<(Option<f32>, f32)>,
    /// With the sliders at the bottom.
    pub sliders: bool,
}

/// `Screen` as blit.wgsl is given it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Hud {
    size: [u32; 2],
    /// 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    /// crosshair, 16: the colours are to be made ready for the screen here,
    /// 32: the clock, 64: the sliders.
    flags: u32,
    frame: u32,
    done: f32,
    veil: f32,
    /// The hour (negative: the sun is placed by hand) and the month.
    hour: f32,
    month: f32,
    readout: [[u32; 4]; READOUT_COLS * READOUT_ROWS / 4],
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
        let (done, ready, veil) = screen.loading.as_ref().map_or((0.0, false, 0.0), |l| (l.done, l.ready, l.veil));
        let flags = screen.readout.is_some() as u32 | (screen.loading.is_some() as u32) << 1 | (ready as u32) << 2 | (screen.crosshair as u32) << 3 | (encode as u32) << 4 | (screen.clock.is_some() as u32) << 5 | ((screen.clock.is_some() && screen.sliders) as u32) << 6;
        let (hour, month) = screen.clock.map_or((-1.0, 0.0), |(hour, month)| (hour.unwrap_or(-1.0), month.rem_euclid(12.0)));
        Hud { size, flags, frame, done, veil, hour, month, readout }
    }
}
