//! The map of a generated world, the picture world-builder draws beside it:
//! shown in the menu of worlds (menu.rs), and in the game, where a click on
//! it goes there.

use crate::ui::hud::Screen;
use crate::ui::title::{self, FILL, FRAME, SHADE, Sheet, dot, in_dots};
use std::path::{Path, PathBuf};

/// How wide the part of the picture that is shown is for its height: the
/// relief and the biomes, each `EACH` wide, and the gap between them. (Its
/// legend is too small to be read.)
const SHAPE: f32 = 1.2125;
const EACH: f32 = 0.6;

pub fn across(high: i32) -> i32 {
    (high as f32 * SHAPE) as i32
}

pub struct Map {
    pub file: PathBuf,
    wide: usize,
    high: usize,
    /// Red, green and blue bytes.
    pixels: Vec<u8>,
}

impl Map {
    pub fn read(file: &Path) -> Option<Map> {
        let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).ok()?)).read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).ok()?;
        (info.color_type == png::ColorType::Rgb && info.bit_depth == png::BitDepth::Eight).then_some(Map { file: file.into(), wide: info.width as usize, high: info.height as usize, pixels })
    }
}

/// A picture for a window of that size: night, and `map` if there is one, its corner and its height as given (dots).
pub fn picture((wide, high): (u32, u32), map: Option<&Map>, place: (i32, i32, i32)) -> Vec<u8> {
    let mut out: Vec<u8> = (0..high).flat_map(|y| {
        let f = y as f32 / high as f32;
        let row = [10.0 + 12.0 * f, 20.0 + 22.0 * f, 34.0 + 26.0 * f, 255.0].map(|v| v as u8);
        std::iter::repeat_n(row, wide as usize).flatten()
    }).collect();
    let Some(map) = map else { return out };
    let dot = dot((wide, high));
    let (left, top) = (wide as i32 / 2 + place.0 * dot, place.1 * dot);
    let (w, h) = (across(place.2) * dot, place.2 * dot);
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

/// The map in the game: its top and its height, in dots, and its button's top and half its width.
const TOP: i32 = 24;
const HIGH: i32 = 296;
const BACK: (i32, i32) = (328, 40);

/// What a click on it asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asked {
    /// To go there: shares of the map, from its west and from its south.
    Go([f64; 2]),
    Back,
}

/// The map over the game, while it is open.
pub struct Overview {
    map: Option<Map>,
    /// The size of window it has been drawn for.
    drawn: Option<(u32, u32)>,
    /// A place has been clicked, and the land there is being loaded.
    pub going: bool,
}

impl Overview {
    pub fn open(file: &Path) -> Overview {
        Overview { map: Map::read(file), drawn: None, going: false }
    }

    /// Its picture, if the one drawn last is not right for a window of `size`.
    pub fn anew(&mut self, size: (u32, u32)) -> Option<Vec<u8>> {
        (self.drawn.replace(size) != Some(size)).then(|| picture(size, self.map.as_ref(), (-across(HIGH) / 2, TOP, HIGH)))
    }

    /// What is written over it, for a player who is `here` (shares of the map). `there`: how much of the land is, where one goes (0 to 1).
    pub fn screen(&self, size: (u32, u32), here: [f64; 2], there: f32) -> Screen<'static> {
        let mut on = Sheet::new(size, 1.0);
        on.centred(1, 0.9, (0, TOP - 12), if self.map.is_some() { "CLICK ON A PLACE TO GO THERE" } else { "THIS WORLD HAS NO PICTURE OF ITS MAP - A CLICK STILL GOES THERE" });
        for half in [0, 1] {
            let (x, y) = spot(half, here);
            if self.map.is_none() {
                let ((left, top), (right, bottom)) = (spot(half, [0.0, 1.0]), spot(half, [1.0, 0.0]));
                on.put(FRAME, 0.3, (left, top), (right, bottom));
            }
            // (Dark round it: it is to be seen on snow as well.)
            on.put(SHADE, 0.9, (x - 3, y - 3), (x + 4, y + 4));
            on.put(FRAME, 1.0, (x - 3, y - 3), (x + 4, y + 4));
            on.put(FILL, 1.0, (x - 1, y - 1), (x + 2, y + 2));
        }
        if self.going {
            on.centred(1, 0.9, (0, BACK.0 + 4), "GOING THERE");
            on.bar_at((-108, BACK.0 + 14), 108, there);
        } else {
            on.button((-BACK.1, BACK.0), (BACK.1, BACK.0 + title::BUTTON), false, "BACK");
        }
        Screen { marks: (on.marks, on.glyphs), ..Default::default() }
    }

    /// What the mouse asks for, pressed at `at`.
    pub fn click(&self, size: (u32, u32), at: (f64, f64)) -> Option<Asked> {
        if self.going {
            return None;
        }
        let (x, y) = in_dots(size, at);
        if x.abs() < BACK.1 as f64 && (BACK.0 as f64..(BACK.0 + title::BUTTON) as f64).contains(&y) {
            return Some(Asked::Back);
        }
        let high = HIGH as f64;
        let north = 1.0 - (y - TOP as f64) / high;
        let from_left = (x + (across(HIGH) / 2) as f64) / high;
        [0.0, (SHAPE - EACH) as f64].into_iter().map(|begins| [(from_left - begins) / EACH as f64, north]).find(|share| share.iter().all(|v| (0.0..1.0).contains(v))).map(Asked::Go)
    }
}

/// Where a place is (dots), on the relief (0) or on the biomes (1).
fn spot(half: usize, [east, north]: [f64; 2]) -> (i32, i32) {
    let begins = half as f64 * (SHAPE - EACH) as f64;
    let x = (begins + east.clamp(0.0, 1.0) * EACH as f64) * HIGH as f64;
    (x as i32 - across(HIGH) / 2, TOP + ((1.0 - north.clamp(0.0, 1.0)) * HIGH as f64) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click where a place is drawn goes there, on both pictures, to within a pixel or two of them; none between them does.
    #[test]
    fn a_click_goes_where_it_is_shown() {
        let map = Overview { map: None, drawn: None, going: false };
        for size in [(640, 360), (1280, 720), (1920, 1080), (1000, 1000), (3440, 1440)] {
            let pixel = |(x, y): (i32, i32)| ((size.0 as i32 / 2 + x * dot(size)) as f64 + 0.5, (y * dot(size)) as f64 + 0.5);
            for (half, place) in [0, 1].into_iter().flat_map(|half| [[0.02, 0.03], [0.5, 0.5], [0.97, 0.2], [0.3, 0.96]].map(|place| (half, place))) {
                let Some(Asked::Go(to)) = map.click(size, pixel(spot(half, place))) else { panic!("{place:?} of picture {half} at {size:?}") };
                assert!((to[0] - place[0]).abs() < 0.013 && (to[1] - place[1]).abs() < 0.008, "{place:?}: {to:?}");
            }
            assert_eq!(map.click(size, pixel((0, TOP + 100))), None);
            assert_eq!(map.click(size, pixel((0, BACK.0 + 5))), Some(Asked::Back));
        }
    }
}
