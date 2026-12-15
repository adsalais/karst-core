//! What is written over the picture: the loading screen and the readout.
//! The lettering is drawn by shaders/blit.wgsl; the texts are here.

use bytemuck::{Pod, Zeroable};

/// The readout in the window's top left corner: lines of characters.
pub const READOUT_COLS: usize = 20;
pub const READOUT_ROWS: usize = 11;

/// The project's name, on the loading screen.
const NAME: &str = "KARST8";
/// The keys, listed on the loading screen (and at the top of main.rs).
pub const KEYS: [&str; 12] = [
    "CLICK OR TAB   MOUSE LOOK",
    "ESC OR TAB     FREE THE MOUSE",
    "WASD           MOVE     SHIFT  FASTER",
    "F              WALK / FLY",
    "WALKING        SPACE  JUMP",
    "FLYING         SPACE / C  UP / DOWN    CTRL  100 TIMES FASTER",
    "ARROWS         MOVE THE SUN",
    "V              VOXEL VIEW: THE OCTREES, EACH CHUNK IN ITS COLOUR",
    "R              STEPS VIEW: THE STEPS OF EACH RAY TOWARD THE SUN",
    "               BLUE TO 64  GREEN TO 128  YELLOW TO 256  ORANGE MORE  RED ALL 512",
    "P              A SUN RAY FOR EVERY PIXEL / FOR ONE IN FOUR",
    "F1             READOUT",
];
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
    format!(
        "const READOUT_COLS: u32 = {READOUT_COLS}u;\nconst READOUT_ROWS: u32 = {READOUT_ROWS}u;\nconst NAME_LEN: i32 = {};\nconst ENTER_LEN: i32 = {};\nconst KEYS_COLS: i32 = {cols};\nconst KEYS_LINES: i32 = {};\n{}{}{}",
        NAME.len(),
        ENTER.len(),
        KEYS.len(),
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
}

/// `Screen` as blit.wgsl is given it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Hud {
    size: [u32; 2],
    /// 1: the readout, 2: the loading screen, 4: it is ready, 8: the
    /// crosshair, 16: the colours are to be made ready for the screen here.
    flags: u32,
    frame: u32,
    done: f32,
    veil: f32,
    pad: [f32; 2],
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
        let flags = screen.readout.is_some() as u32 | (screen.loading.is_some() as u32) << 1 | (ready as u32) << 2 | (screen.crosshair as u32) << 3 | (encode as u32) << 4;
        Hud { size, flags, frame, done, veil, pad: [0.0; 2], readout }
    }
}
