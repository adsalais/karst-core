//! The menu of worlds: which of those there are to play in, or a new one
//! from a seed, with a small map of it first. It comes before any world is
//! open, and draws with a canvas of its own (canvas.rs).

use super::making::{self, Job, Kept, Told};
use crate::gpu::canvas::Canvas;
use crate::ui::hud::Screen;
use crate::ui::title::{FRAME, SHADE, Sheet, dot, in_dots};
use std::path::{Path, PathBuf};
use std::time::Instant;
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    /// The worlds there are.
    Worlds,
    /// A new one: its seed and its map.
    New,
    /// It is being made.
    Making,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    /// One of the worlds there are.
    World(usize),
    New,
    Another,
    Make,
    Back,
    Stop,
}

pub struct Menu {
    pub page: Page,
    /// Where the player's worlds are.
    folder: PathBuf,
    worlds: Vec<Kept>,
    /// Which of the page's buttons the mouse or the arrows are on.
    chosen: usize,
    seed: String,
    /// The map being drawn of the seed typed, and when it was typed: it is begun a moment after the last digit.
    preview: Option<Job>,
    typed: Option<Instant>,
    /// The world being made, and since when.
    made: Option<(Job, Instant)>,
    /// What went wrong last.
    wrong: Option<String>,
    /// The map shown, if there is one, and which file and size of window the canvas has now.
    map: Option<Map>,
    drawn: Option<(PathBuf, (u32, u32))>,
}

struct Map {
    file: PathBuf,
    wide: usize,
    high: usize,
    /// Red, green and blue bytes.
    pixels: Vec<u8>,
}

/// Where things are, in dots (`title::dot`): the middle of the column of
/// buttons and half its width, the top of the first and how far apart they
/// are; and the corner of the map and its height.
const COLUMN: (i32, i32) = (-190, 105);
const FIRST: i32 = 84;
const APART: i32 = 28;
const MAP: (i32, i32, i32) = (-60, 28, 296);
/// How many worlds the list shows at once.
const LISTED: usize = 6;
/// The most digits of a seed.
const DIGITS: usize = 12;
/// How long after the last digit the map is begun (s).
const PAUSE: f32 = 0.6;

impl Menu {
    pub fn new(folder: PathBuf) -> Menu {
        let worlds = making::kept(&folder);
        let mut menu = Menu { page: Page::Worlds, folder, worlds, chosen: 0, seed: String::new(), preview: None, typed: None, made: None, wrong: None, map: None, drawn: None };
        menu.show_chosen();
        menu
    }

    fn open(&mut self, page: Page) {
        (self.page, self.chosen, self.wrong) = (page, 0, None);
        match page {
            Page::Worlds => {
                (self.preview, self.typed, self.made) = (None, None, None);
                self.worlds = making::kept(&self.folder);
                self.show_chosen();
            }
            Page::New => self.made = None,
            Page::Making => {}
        }
    }

    /// Opens the page of a new world, with that seed.
    pub fn new_world(&mut self, seed: u64) {
        self.open(Page::New);
        self.set_seed(seed.to_string());
    }

    /// The seed typed. (None where there is no digit.)
    fn seed(&self) -> Option<u64> {
        self.seed.parse().ok()
    }

    fn set_seed(&mut self, seed: String) {
        self.seed = seed;
        (self.map, self.preview, self.wrong) = (None, None, None);
        self.typed = self.seed().map(|_| Instant::now());
    }

    /// The world of the seed typed, if it has been made already.
    fn there(&self) -> Option<Kept> {
        self.seed().map(|seed| making::of_seed(&self.folder, seed)).filter(|world| world.folder.exists())
    }

    fn buttons(&self) -> Vec<Button> {
        match self.page {
            Page::Worlds => (0..self.worlds.len()).map(Button::World).chain([Button::New]).collect(),
            Page::New if self.seed().is_some() => vec![Button::Make, Button::Another, Button::Back],
            Page::New => vec![Button::Another, Button::Back],
            Page::Making => vec![Button::Stop],
        }
    }

    fn says(&self, button: Button) -> String {
        match button {
            Button::World(k) => self.worlds[k].name.clone(),
            Button::New => "NEW WORLD".into(),
            Button::Another => "ANOTHER SEED".into(),
            Button::Make if self.there().is_some() => "PLAY THIS WORLD".into(),
            Button::Make => "MAKE THIS WORLD".into(),
            Button::Back => "BACK".into(),
            Button::Stop => "STOP".into(),
        }
    }

    /// Which of the worlds is the first the list shows: the one chosen is always among them.
    fn first(&self) -> usize {
        if self.page == Page::Worlds { (self.chosen + 1).min(self.worlds.len()).saturating_sub(LISTED) } else { 0 }
    }

    /// Where button `k` is, from its top to its end, if it shows.
    fn place(&self, k: usize) -> Option<(i32, i32)> {
        let first = self.first();
        let row = match self.page {
            // (The last button stays under the list.)
            Page::Worlds if k == self.worlds.len() => k.min(LISTED),
            Page::Worlds => k.checked_sub(first).filter(|&row| row < LISTED)?,
            _ => k + 2,
        };
        let y = FIRST + APART * row as i32;
        Some((y, y + 22))
    }

    fn at(&self, size: (u32, u32), at: (f64, f64)) -> Option<usize> {
        let (x, y) = in_dots(size, at);
        let inside = |(from, to): (i32, i32)| (x - COLUMN.0 as f64).abs() < COLUMN.1 as f64 && (from as f64..to as f64).contains(&y);
        (0..self.buttons().len()).find(|&k| self.place(k).is_some_and(inside))
    }

    fn choose(&mut self, k: usize) {
        if k != self.chosen {
            self.chosen = k;
            self.show_chosen();
        }
    }

    /// Shows the map of the world chosen.
    fn show_chosen(&mut self) {
        if self.page == Page::Worlds {
            let file = self.worlds.get(self.chosen).map(|world| world.map.clone());
            if file.as_ref() != self.map.as_ref().map(|map| &map.file) {
                self.map = file.and_then(|file| Map::read(&file));
            }
        }
    }

    /// The mouse has moved there.
    pub fn point(&mut self, size: (u32, u32), at: (f64, f64)) {
        if let Some(k) = self.at(size, at) {
            self.choose(k);
        }
    }

    /// And is pressed there: the folder of a world, if one is to be played in now.
    pub fn click(&mut self, size: (u32, u32), at: (f64, f64)) -> Option<PathBuf> {
        let k = self.at(size, at)?;
        self.press(self.buttons()[k])
    }

    pub fn key(&mut self, code: KeyCode) -> Option<PathBuf> {
        let count = self.buttons().len();
        match code {
            KeyCode::ArrowDown => self.choose((self.chosen + 1) % count),
            KeyCode::ArrowUp => self.choose((self.chosen + count - 1) % count),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => return self.press(self.buttons()[self.chosen.min(count - 1)]),
            KeyCode::Escape if self.page == Page::Making => return self.press(Button::Stop),
            KeyCode::Escape if self.page == Page::New => return self.press(Button::Back),
            KeyCode::Backspace if self.page == Page::New => {
                let mut seed = self.seed.clone();
                seed.pop();
                self.set_seed(seed);
                self.chosen = 0;
            }
            _ => {}
        }
        None
    }

    /// Something was typed: the digits of it are the seed's.
    pub fn typed(&mut self, text: &str) {
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        if self.page == Page::New && !digits.is_empty() && self.seed.len() + digits.len() <= DIGITS {
            // (No seed begins with a 0 but 0 itself: "07" and "7" would be two folders.)
            let seed = self.seed.clone() + &digits;
            self.set_seed(seed.parse::<u64>().map_or(seed, |seed| seed.to_string()));
            self.chosen = 0;
        }
    }

    fn press(&mut self, button: Button) -> Option<PathBuf> {
        match button {
            Button::World(k) => return Some(self.worlds[k].folder.clone()),
            Button::New | Button::Another => self.new_world(any_seed()),
            Button::Make => {
                if let Some(world) = self.there() {
                    return Some(world.folder);
                }
                self.make();
            }
            Button::Back => self.open(Page::Worlds),
            // (Back to its seed. The map is still there.)
            Button::Stop => self.open(Page::New),
        }
        None
    }

    /// Begins to make the world of the seed typed.
    pub fn make(&mut self) {
        let Some(seed) = self.seed() else { return };
        // (One at a time: they take all the threads there are.)
        self.preview = None;
        self.open(Page::Making);
        self.made = Some((Job::world(seed, &self.folder), Instant::now()));
    }

    /// Looks at what is being made: the folder of the new world, once it is there.
    pub fn step(&mut self) -> Option<PathBuf> {
        if self.typed.is_some_and(|at| at.elapsed().as_secs_f32() > PAUSE) && let Some(seed) = self.seed() {
            self.typed = None;
            match self.there() {
                Some(world) => self.map = Map::read(&world.map),
                None => self.preview = Some(Job::preview(seed, &preview_file())),
            }
        }
        match self.preview.as_ref().and_then(|job| job.told().ended) {
            Some(Ok(())) => {
                (self.map, self.preview) = (Map::read(&preview_file()), None);
                let _ = std::fs::remove_file(preview_file());
            }
            Some(Err(said)) => (self.wrong, self.preview) = (Some(said), None),
            None => {}
        }
        match self.made.as_ref().and_then(|(job, _)| job.told().ended)? {
            Ok(()) => return self.there().map(|world| world.folder),
            Err(said) => {
                self.open(Page::New);
                self.wrong = Some(said);
            }
        }
        None
    }

    /// Is there nothing left to wait for, for a picture of it?
    fn still(&self) -> bool {
        self.typed.is_none() && self.preview.is_none()
    }

    /// Draws it. `opening`: the world chosen is being opened.
    pub fn draw(&mut self, canvas: &mut Canvas, opening: bool) {
        let file = self.map.as_ref().map_or(PathBuf::new(), |map| map.file.clone());
        if self.drawn.as_ref() != Some(&(file.clone(), canvas.size)) {
            canvas.picture(&self.picture(canvas.size));
            self.drawn = Some((file, canvas.size));
        }
        let mut on = Sheet::new(canvas.size, 1.0);
        self.sheet(&mut on, opening);
        canvas.draw(&Screen { marks: (on.marks, on.glyphs), ..Default::default() });
    }

    fn sheet(&self, on: &mut Sheet, opening: bool) {
        on.name((COLUMN.0, 28));
        let left = COLUMN.0 - COLUMN.1;
        if self.page != Page::Worlds {
            on.text(1, 0.7, (left, FIRST - 4), if self.page == Page::New { "THE SEED OF THE NEW WORLD: TYPE A NUMBER" } else { "THE WORLD OF THE SEED" });
            on.put(SHADE, 0.45, (left, FIRST + 6), (left + 2 * COLUMN.1, FIRST + 34));
            on.put(FRAME, 0.6, (left, FIRST + 6), (left + 2 * COLUMN.1, FIRST + 34));
            on.centred(3, 1.0, (COLUMN.0, FIRST + 13), if self.seed.is_empty() { "-" } else { &self.seed });
        }
        for (k, &button) in self.buttons().iter().enumerate() {
            if let Some((from, to)) = self.place(k).filter(|_| !opening) {
                on.button((left, from), (left + 2 * COLUMN.1, to), k == self.chosen, &self.says(button));
            }
        }
        let (x, y, high) = MAP;
        let under = FIRST + APART * 5 + 8;
        if self.page == Page::New {
            let says = if self.there().is_some() { ["IT IS THERE ALREADY", ""] } else { ["MAKING IT TAKES 6 MINUTES OR SO", "AND SOME 330 MB OF THE DISK"] };
            says.iter().enumerate().for_each(|(k, says)| on.text(1, 0.6, (left, under + 9 * k as i32), says));
        }
        if let Some((job, since)) = &self.made {
            let told = job.told();
            bar(on, (left, under), COLUMN.1, &told);
            on.text(1, 0.6, (left, under + 12), &left_to_wait(told.done, since.elapsed().as_secs_f32()));
        }
        if self.map.is_none() {
            on.put(FRAME, 0.3, (x, y), (x + across(high), y + high));
            let middle = (x + across(high) / 2, y + high / 2);
            match &self.preview {
                Some(job) => bar(on, (middle.0 - 80, middle.1), 80, &job.told()),
                None if self.typed.is_some() => on.centred(1, 0.6, middle, "ITS MAP COMES"),
                None if self.page == Page::Worlds => on.centred(1, 0.6, middle, if self.chosen < self.worlds.len() { "NO MAP OF IT" } else { "A WORLD FROM A SEED YOU CHOOSE" }),
                None => {}
            }
        }
        if opening {
            on.text(2, 1.0, (left, FIRST + 80), "OPENING THE WORLD");
        }
        if let Some(wrong) = &self.wrong {
            for (k, line) in lines(wrong, 52).iter().take(5).enumerate() {
                on.text(1, 1.0, (left, under + 30 + 8 * k as i32), line);
            }
        }
    }

    /// The window's picture: night, and the map if there is one.
    fn picture(&self, (wide, high): (u32, u32)) -> Vec<u8> {
        let mut out: Vec<u8> = (0..high).flat_map(|y| {
            let f = y as f32 / high as f32;
            let row = [10.0 + 12.0 * f, 20.0 + 22.0 * f, 34.0 + 26.0 * f, 255.0].map(|v| v as u8);
            std::iter::repeat_n(row, wide as usize).flatten()
        }).collect();
        let Some(map) = &self.map else { return out };
        let dot = dot((wide, high));
        let (left, top, tall) = (wide as i32 / 2 + MAP.0 * dot, MAP.1 * dot, MAP.2 * dot);
        let (w, h) = (across(MAP.2) * dot, tall);
        // (The two pictures of the relief and the biomes. Its legend is too small to be read.)
        let shown = (map.high as f32 * SHAPE) as usize;
        for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))).filter(|&(y, x)| left + x < wide as i32 && top + y < high as i32) {
            // The mean of the pixels it covers.
            let span = |k: i32, of: i32, all: usize| (k as usize * all / of as usize, ((k as usize + 1) * all / of as usize).max(k as usize * all / of as usize + 1));
            let ((x0, x1), (y0, y1)) = (span(x, w, shown.min(map.wide)), span(y, h, map.high));
            let count = ((x1 - x0) * (y1 - y0)) as u32;
            let mut sum = [0u32; 3];
            for from in (y0..y1).flat_map(|y| (x0..x1).map(move |x| 3 * (y * map.wide + x))) {
                (0..3).for_each(|k| sum[k] += map.pixels[from + k] as u32);
            }
            let to = 4 * ((top + y) as usize * wide as usize + (left + x) as usize);
            (0..3).for_each(|k| out[to + k] = (sum[k] / count) as u8);
        }
        out
    }
}

/// How wide the part of a map that is shown is for its height: two pictures of 9 by 15 chunks, and the gap between them.
const SHAPE: f32 = 1.212;
fn across(high: i32) -> i32 {
    (high as f32 * SHAPE) as i32
}

/// A bar, with what is being made over it and how much is done.
fn bar(on: &mut Sheet, (x, y): (i32, i32), half: i32, told: &Told) {
    on.text(1, 0.9, (x, y - 8), &told.what);
    on.bar_at((x, y), half, told.done);
    let percent = format!("{:.0} PERCENT", told.done * 100.0);
    on.text(1, 0.6, (x + 2 * half - crate::ui::title::wide(1, &percent), y + 12), &percent);
}

/// How long there still is to wait, as far as the time gone tells.
fn left_to_wait(done: f32, gone: f32) -> String {
    if done < 0.05 {
        return String::new();
    }
    let left = gone * (1.0 - done) / done;
    if left < 60.0 { "LESS THAN A MINUTE LEFT".into() } else { format!("ABOUT {:.0} MINUTES LEFT", (left / 60.0).ceil()) }
}

/// `text` in lines of `most` characters, broken between words where it can be.
fn lines(text: &str, most: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace().flat_map(|word| word.as_bytes().chunks(most)).map(String::from_utf8_lossy) {
        let last = out.last_mut().unwrap();
        if last.is_empty() {
            last.push_str(&word);
        } else if last.len() + 1 + word.len() <= most {
            *last += &format!(" {word}");
        } else {
            out.push(word.into_owned());
        }
    }
    out
}

fn any_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // (Four digits are enough to be surprised, and easy to tell a friend.)
    std::collections::hash_map::RandomState::new().build_hasher().finish() % 9000 + 1000
}

fn preview_file() -> PathBuf {
    std::env::temp_dir().join(format!("karst-map-{}.png", std::process::id()))
}

impl Map {
    fn read(file: &Path) -> Option<Map> {
        let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).ok()?)).read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).ok()?;
        (info.color_type == png::ColorType::Rgb && info.bit_depth == png::BitDepth::Eight).then_some(Map { file: file.into(), wide: info.width as usize, high: info.height as usize, pixels })
    }
}

/// A picture of the menu, without a window: `asked` is `worlds`, `new` or `making`, the last two with a seed after a comma.
pub fn picture(folder: PathBuf, asked: &str, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut canvas = Canvas::new(wgpu::Instance::default(), None, size);
    let mut menu = Menu::new(folder);
    let (page, seed) = asked.split_once(',').map_or((asked, None), |(page, seed)| (page, seed.trim().parse().ok()));
    match (page, seed) {
        ("worlds", None) => {}
        ("new", Some(seed)) => menu.new_world(seed),
        // (With the map, as it is when it is asked for by hand.)
        ("map" | "making", Some(seed)) => menu.new_world(seed),
        _ => return Err(format!("--menu {asked}: not worlds, map,SEED, new,SEED or making,SEED")),
    }
    let mut wait = |menu: &mut Menu, until: &dyn Fn(&Menu, f32) -> bool| {
        let began = Instant::now();
        while !until(menu, began.elapsed().as_secs_f32()) {
            menu.step();
            menu.draw(&mut canvas, false);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        menu.draw(&mut canvas, false);
    };
    // (`map`: while the map is being drawn.)
    wait(&mut menu, &|menu, gone| if page == "map" { gone > 3.0 } else { menu.still() });
    if page == "making" {
        menu.make();
        wait(&mut menu, &|_, gone| gone > 20.0);
    }
    Ok(canvas.read_image())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Menu {
        let mut menu = Menu::new(PathBuf::from("/nowhere"));
        menu.worlds = (0..9).map(|k| Kept { name: format!("WORLD {k}"), folder: k.to_string().into(), map: PathBuf::new() }).collect();
        menu
    }

    /// Where button `k` is drawn the mouse finds it, and the list turns so that the one chosen shows.
    #[test]
    fn the_mouse_finds_what_is_drawn() {
        let mut menu = menu();
        for size in [(1280, 720), (1920, 1080), (640, 360)] {
            for k in 0..10 {
                menu.choose(k);
                let (from, to) = menu.place(k).unwrap();
                let dot = dot(size);
                let at = ((size.0 as i32 / 2 + COLUMN.0 * dot) as f64, ((from + to) / 2 * dot) as f64);
                assert_eq!(menu.at(size, at), Some(k));
            }
        }
        assert_eq!(menu.key(KeyCode::Enter), None);
        assert!(menu.page == Page::New && menu.seed().is_some_and(|seed| (1000..10000).contains(&seed)));
    }

    #[test]
    fn a_seed_is_typed() {
        let mut menu = menu();
        menu.typed("5");
        assert!(menu.seed.is_empty());
        menu.new_world(0);
        ["4", "x", "2"].iter().for_each(|key| menu.typed(key));
        assert_eq!((menu.seed(), menu.seed.as_str()), (Some(42), "42"));
        (0..3).for_each(|_| _ = menu.key(KeyCode::Backspace));
        assert!(menu.seed().is_none() && !menu.buttons().contains(&Button::Make));
        (0..20).for_each(|_| menu.typed("9"));
        assert_eq!(menu.seed.len(), DIGITS);
        assert!(menu.key(KeyCode::Escape).is_none() && menu.page == Page::Worlds);
    }

    /// Nothing is written that the font has no letter for, or that is too much for a frame.
    #[test]
    fn a_page_fits_what_is_sent() {
        let mut menu = menu();
        for page in [Page::Worlds, Page::New] {
            menu.page = page;
            menu.wrong = Some("a program that is nowhere cannot be run ".repeat(20));
            let mut on = Sheet::new((1280, 720), 1.0);
            menu.sheet(&mut on, true);
            menu.sheet(&mut on, false);
            assert!(on.marks.len() <= crate::ui::title::MARKS_MOST && on.glyphs.len() <= crate::ui::title::GLYPHS_MOST);
        }
        assert_eq!(lines("one two three", 7), ["one two", "three"]);
        assert_eq!((left_to_wait(0.01, 5.0), left_to_wait(0.25, 60.0)), (String::new(), "ABOUT 3 MINUTES LEFT".into()));
    }
}
