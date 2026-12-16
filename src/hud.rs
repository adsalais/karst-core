//! What is written over the picture: the loading screen, the readout, the
//! clock and the sliders, and the texture viewer's list.
//! The lettering is drawn by shaders/blit.wgsl; the texts are here.

use bytemuck::{Pod, Zeroable};

/// The readout in the window's top left corner: lines of characters.
pub const READOUT_COLS: usize = 20;
pub const READOUT_ROWS: usize = 11;

/// The project's name, on the loading screen.
const NAME: &str = "KARST8";
/// The keys, listed on the loading screen (and at the top of main.rs).
pub const KEYS: [&str; 15] = [
    "CLICK OR TAB   MOUSE LOOK",
    "ESC OR TAB     FREE THE MOUSE",
    "WASD           MOVE     SHIFT  FASTER",
    "F              WALK / FLY",
    "WALKING        SPACE  JUMP",
    "FLYING         SPACE / C  UP / DOWN    CTRL  100 TIMES FASTER",
    "ARROWS         MOVE THE SUN BY HAND",
    "MOUSE FREE     SLIDERS: THE TIME OF DAY, THE DATE, THE WEATHER, THE TEMPERATURE",
    "Y              THE WEATHER GOES ITS OWN WAY AGAIN",
    "V              VOXEL VIEW: THE OCTREES, EACH CHUNK IN ITS COLOUR",
    "R              STEPS VIEW: THE STEPS OF EACH RAY TOWARD THE SUN",
    "               BLUE TO 64  GREEN TO 128  YELLOW TO 256  ORANGE MORE  RED ALL 512",
    "P              A SUN RAY FOR EVERY PIXEL / FOR ONE IN FOUR",
    "T              FRAMES BLENDED (STEADIER) / EACH AS IT IS DRAWN",
    "F1             READOUT",
];
/// The sliders at the bottom of the window while the mouse is free, from
/// the bottom up: the time of day, by minutes, the date, by days (30 to a
/// month), the weather from clear to storm, and the temperature at the
/// lake from `TEMP_LOW` to `TEMP_HIGH` degrees; and, in the texture
/// viewer only, how much snow lies, to `SNOW_MOST` cm. With how many parts
/// the ticks of each cut it into.
pub const SLIDERS: [&str; 5] = ["TIME", "DATE", "WEATHER", "TEMP", "SNOW"];
const SLIDER_PARTS: [i32; 5] = [8, 12, 10, 13, 10];
/// (On steep ground it takes some 19 cm for all of it to be white: light.wgsl.)
pub const SNOW_MOST: f32 = 20.0;
/// The texture viewer's list, down the left of the window: its top, in
/// dots, under the readout. (Lettering of 2 dots, as the clock's.)
const TEXTURES_TOP: i32 = 96;
pub const TEMP_LOW: f32 = -25.0;
pub const TEMP_HIGH: f32 = 40.0;
/// Where they are, in dots (a 360th of the window's height, a pixel at
/// the least): each this far above the one before, the first this far
/// above the bottom; and from this share of the window's width to that
/// one. (blit.wgsl, which draws them, is given the same numbers.)
const SLIDER_ROW: i32 = 14;
const SLIDER_SPAN: (i32, i32, i32) = (1, 4, 5);
const MONTHS: &str = "JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC";

/// How many characters wide the viewer's list is.
fn texture_cols() -> usize {
    crate::viewer::TEXTURES.iter().map(|t| t.0.len()).max().unwrap()
}

/// Which line of the viewer's list is at (x, y) of a window `h` high.
pub fn texture_at(h: u32, x: f64, y: f64) -> Option<usize> {
    let dot = (h / 360).max(1) as f64;
    let line = ((y - TEXTURES_TOP as f64 * dot) / (14.0 * dot)).floor();
    (x >= 6.0 * dot && x < (10 + texture_cols() * 8) as f64 * dot && line >= 0.0 && (line as usize) < crate::viewer::TEXTURES.len()).then_some(line as usize)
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
    let names: String = SLIDERS.iter().map(|l| format!("{l:7}")).collect();
    let words: String = crate::weather::NAMES.iter().map(|l| format!("{l:>8}")).collect();
    let parts: Vec<String> = SLIDER_PARTS.iter().map(|p| p.to_string()).collect();
    let listed: String = crate::viewer::TEXTURES.iter().map(|t| format!("{:1$}", t.0, texture_cols())).collect();
    let viewer = format!("const SNOW_MOST: f32 = {SNOW_MOST:?};\nconst TEXTURES: i32 = {};\nconst TEXTURE_COLS: i32 = {};\nconst TEXTURES_TOP: i32 = {TEXTURES_TOP};\n{}", crate::viewer::TEXTURES.len(), texture_cols(), lettering("TEXTURE_NAMES", &listed));
    viewer + &format!(
        "const READOUT_COLS: u32 = {READOUT_COLS}u;\nconst READOUT_ROWS: u32 = {READOUT_ROWS}u;\nconst NAME_LEN: i32 = {};\nconst ENTER_LEN: i32 = {};\nconst KEYS_COLS: i32 = {cols};\nconst KEYS_LINES: i32 = {};\nconst SLIDERS: i32 = {};\nconst SLIDER_ROW: i32 = {SLIDER_ROW};\nconst SLIDER_SPAN: vec3<i32> = vec3<i32>({}, {}, {});\nconst BY_HAND: f32 = {:?};\nconst TEMP_LOW: f32 = {TEMP_LOW:?};\nconst TEMP_HIGH: f32 = {TEMP_HIGH:?};\nconst SLIDER_PARTS: array<i32, {}> = array<i32, {}>({});\n{}{}{}{}{}{}",
        NAME.len(),
        ENTER.len(),
        KEYS.len(),
        SLIDERS.len(),
        SLIDER_SPAN.0,
        SLIDER_SPAN.1,
        SLIDER_SPAN.2,
        crate::sky::BY_HAND,
        SLIDERS.len(),
        SLIDERS.len(),
        parts.join(", "),
        lettering("WEATHER_WORDS", &words),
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
    /// The clock and the calendar, in the top right corner, with the
    /// temperature and the weather in a word.
    pub clock: Option<Clock>,
    /// With the sliders at the bottom.
    pub sliders: bool,
    /// The texture viewer's list, and which line of it is chosen; with
    /// it, the sliders have the snow's too.
    pub textures: Option<usize>,
}

/// What the clock and the sliders show.
#[derive(Clone, Copy)]
pub struct Clock {
    /// The hour (none while the sun is placed by hand) and the month (0 to 12).
    pub hour: Option<f32>,
    pub month: f32,
    /// The temperature where the camera stands and at the lake (C).
    pub temp_here: f32,
    pub temp_lake: f32,
    /// The weather's number now (0 clear to 1 storm: the slider's knob
    /// follows the sky to where it was put, it does not jump there), and
    /// its word: which of `weather::NAMES`.
    pub weather: f32,
    pub word: u32,
    /// How much snow lies (cm): the viewer's slider.
    pub snow: f32,
}

/// `Screen` as blit.wgsl is given it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Hud {
    size: [u32; 2],
    /// 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    /// crosshair, 16: the colours are to be made ready for the screen here,
    /// 32: the clock, 64: the sliders, 128: the texture viewer's list,
    /// and the snow's slider.
    flags: u32,
    frame: u32,
    done: f32,
    veil: f32,
    /// The hour (negative: the sun is placed by hand) and the month.
    hour: f32,
    month: f32,
    temp_here: f32,
    temp_lake: f32,
    weather: f32,
    word: u32,
    snow: f32,
    /// Which line of the viewer's list is chosen.
    picked: u32,
    unused: [u32; 2],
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
        let flags = screen.readout.is_some() as u32 | (screen.loading.is_some() as u32) << 1 | (ready as u32) << 2 | (screen.crosshair as u32) << 3 | (encode as u32) << 4 | (screen.clock.is_some() as u32) << 5 | ((screen.clock.is_some() && screen.sliders) as u32) << 6 | (screen.textures.is_some() as u32) << 7;
        let c = screen.clock.unwrap_or(Clock { hour: None, month: 0.0, temp_here: 0.0, temp_lake: 0.0, weather: 0.0, word: 0, snow: 0.0 });
        Hud { size, flags, frame, done, veil, hour: c.hour.unwrap_or(-1.0), month: c.month.rem_euclid(12.0), temp_here: c.temp_here, temp_lake: c.temp_lake, weather: c.weather, word: c.word, snow: c.snow, picked: screen.textures.unwrap_or(0) as u32, unused: [0; 2], readout }
    }
}
