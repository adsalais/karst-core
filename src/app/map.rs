//! The map of a generated world, the picture world-builder draws beside it:
//! shown in the menu of worlds (menu.rs), and in the game, where a click on
//! it goes there.

use crate::ui::hud::Screen;
use crate::ui::title::{self, FILL, FRAME, SHADE, Sheet, dot, in_dots};
use std::path::{Path, PathBuf};

/// Where the biomes begin in the picture and how wide they are, for its
/// height: the relief is left of them, and a legend too small to be read
/// is right. The biomes alone are shown: they have the relief's shades too.
const BEGINS: f32 = 0.6125;
const EACH: f32 = 0.6;

pub fn across(high: i32) -> i32 {
    (high as f32 * EACH) as i32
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
    let from = ((map.high as f32 * BEGINS) as usize).min(map.wide - 1);
    let shown = ((map.high as f32 * EACH) as usize).min(map.wide - from);
    for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))).filter(|&(y, x)| left + x < wide as i32 && top + y < high as i32) {
        // The mean of the pixels it covers.
        let span = |k: i32, of: i32, all: usize| (k as usize * all / of as usize, ((k as usize + 1) * all / of as usize).max(k as usize * all / of as usize + 1));
        let ((x0, x1), (y0, y1)) = (span(x, w, shown), span(y, h, map.high));
        let count = ((x1 - x0) * (y1 - y0)) as u32;
        let mut sum = [0u32; 3];
        for at in (y0..y1).flat_map(|y| (x0..x1).map(move |x| 3 * (y * map.wide + from + x))) {
            (0..3).for_each(|k| sum[k] += map.pixels[at + k] as u32);
        }
        let to = 4 * ((top + y) as usize * wide as usize + (left + x) as usize);
        (0..3).for_each(|k| out[to + k] = (sum[k] / count) as u8);
    }
    out
}

/// The map in the game: its corner and its height, in dots; the list of
/// wonders beside it, from where to where, its top, and how high a line of
/// it is at the most; and the button's top and half its width.
const PLACE: (i32, i32, i32) = (-215, 24, 296);
const LIST: (i32, i32, i32, i32) = (-15, 215, 44, 20);
const BACK: (i32, i32) = (328, 40);

/// What a click on it asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asked {
    /// To go there: shares of the map, from its west and from its south.
    Go([f64; 2]),
    /// To go to that wonder of the world.
    Wonder(usize),
    Back,
}

/// The map over the game, while it is open.
pub struct Overview {
    map: Option<Map>,
    /// The world's wonders, what they are called and where they are (shares of the map), and which the mouse is on.
    wonders: Vec<(String, [f64; 2])>,
    on: Option<usize>,
    /// The size of window it has been drawn for.
    drawn: Option<(u32, u32)>,
    /// A place has been clicked, and the land there is being loaded.
    pub going: bool,
}

impl Overview {
    pub fn open(file: &Path, wonders: Vec<(String, [f64; 2])>) -> Overview {
        Overview { map: Map::read(file), wonders, on: None, drawn: None, going: false }
    }

    /// Its picture, if the one drawn last is not right for a window of `size`.
    pub fn anew(&mut self, size: (u32, u32)) -> Option<Vec<u8>> {
        (self.drawn.replace(size) != Some(size)).then(|| picture(size, self.map.as_ref(), PLACE))
    }

    /// How high a line of the list is: less where there are many.
    fn line(&self) -> i32 {
        LIST.3.min((PLACE.1 + PLACE.2 - LIST.2) / self.wonders.len().max(1) as i32)
    }

    /// What is written over it, for a player who is `here` (shares of the map). `there`: how much of the land is, where one goes (0 to 1).
    pub fn screen(&self, size: (u32, u32), here: [f64; 2], there: f32) -> Screen<'static> {
        let mut on = Sheet::new(size, 1.0);
        let (left, top, high) = PLACE;
        on.centred(1, 0.9, (left + across(high) / 2, top - 12), if self.map.is_some() { "CLICK ON A PLACE TO GO THERE" } else { "NO PICTURE OF IT - A CLICK STILL GOES THERE" });
        if self.map.is_none() {
            on.put(FRAME, 0.3, (left, top), (left + across(high), top + high));
        }
        let mark = |on: &mut Sheet, place: [f64; 2], half: i32, bright: f32| {
            let (x, y) = spot(place);
            // (Dark round it: it is to be seen on snow as well.)
            on.put(SHADE, 0.9, (x - half, y - half), (x + half + 1, y + half + 1));
            on.put(FILL, bright, (x - half + 1, y - half + 1), (x + half, y + half));
        };
        for (_, (_, place)) in self.wonders.iter().enumerate().filter(|(k, _)| self.on != Some(*k)) {
            mark(&mut on, *place, 2, 0.75);
        }
        if let Some((_, place)) = self.on.and_then(|k| self.wonders.get(k)) {
            mark(&mut on, *place, 4, 1.0);
        }
        // Where the player is: a ring about a dot.
        let (x, y) = spot(here);
        on.put(SHADE, 0.9, (x - 4, y - 4), (x + 5, y + 5));
        on.put(FRAME, 1.0, (x - 4, y - 4), (x + 5, y + 5));
        on.put(FILL, 1.0, (x - 1, y - 1), (x + 2, y + 2));
        if !self.wonders.is_empty() {
            on.text(1, 0.9, (LIST.0 + 6, LIST.2 - 10), "OR ON A WONDER TO SEE IT");
        }
        for (k, (name, _)) in self.wonders.iter().enumerate() {
            let (y, chosen) = (LIST.2 + self.line() * k as i32, self.on == Some(k));
            if chosen {
                on.put(FILL, 0.22, (LIST.0, y), (LIST.1, y + self.line()));
            }
            on.text(2, if chosen { 1.0 } else { 0.75 }, (LIST.0 + 6, y + (self.line() - 10) / 2), name);
        }
        if self.going {
            on.centred(1, 0.9, (0, BACK.0 + 4), "GOING THERE");
            on.bar_at((-108, BACK.0 + 14), 108, there);
        } else {
            on.button((-BACK.1, BACK.0), (BACK.1, BACK.0 + title::BUTTON), false, "BACK");
        }
        Screen { marks: (on.marks, on.glyphs), ..Default::default() }
    }

    /// Which wonder's name is at (x, y), in dots.
    fn named(&self, (x, y): (f64, f64)) -> Option<usize> {
        let line = ((y - LIST.2 as f64) / self.line() as f64).floor();
        ((LIST.0 as f64..LIST.1 as f64).contains(&x) && line >= 0.0).then_some(line as usize).filter(|&k| k < self.wonders.len())
    }

    /// The mouse has moved there.
    pub fn point(&mut self, size: (u32, u32), at: (f64, f64)) {
        if !self.going {
            self.on = self.named(in_dots(size, at));
        }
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
        if let Some(k) = self.named((x, y)) {
            return Some(Asked::Wonder(k));
        }
        let high = PLACE.2 as f64;
        let share = [(x - PLACE.0 as f64) / (high * EACH as f64), 1.0 - (y - PLACE.1 as f64) / high];
        share.iter().all(|v| (0.0..1.0).contains(v)).then_some(Asked::Go(share))
    }
}

/// Where a place is (dots).
fn spot([east, north]: [f64; 2]) -> (i32, i32) {
    let high = PLACE.2 as f64;
    (PLACE.0 + (east.clamp(0.0, 1.0) * EACH as f64 * high) as i32, PLACE.1 + ((1.0 - north.clamp(0.0, 1.0)) * high) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click where a place is drawn goes there, to within a pixel or two, and one on a wonder's name to that wonder.
    #[test]
    fn a_click_goes_where_it_is_shown() {
        let wonders = (0..15).map(|k| (format!("WONDER {k}"), [0.5; 2])).collect();
        let mut map = Overview { map: None, wonders, on: None, drawn: None, going: false };
        for size in [(640, 360), (1280, 720), (1920, 1080), (1000, 1000), (3440, 1440)] {
            let pixel = |(x, y): (i32, i32)| ((size.0 as i32 / 2 + x * dot(size)) as f64 + 0.5, (y * dot(size)) as f64 + 0.5);
            for place in [[0.02, 0.03], [0.5, 0.5], [0.97, 0.2], [0.3, 0.96]] {
                let Some(Asked::Go(to)) = map.click(size, pixel(spot(place))) else { panic!("{place:?} at {size:?}") };
                assert!((to[0] - place[0]).abs() < 0.013 && (to[1] - place[1]).abs() < 0.008, "{place:?}: {to:?}");
            }
            for k in 0..15 {
                let at = pixel((LIST.0 + 30, LIST.2 + map.line() * k as i32 + map.line() / 2));
                map.point(size, at);
                assert_eq!((map.on, map.click(size, at)), (Some(k), Some(Asked::Wonder(k))));
            }
            // (Between the two, nothing.)
            assert_eq!(map.click(size, pixel((LIST.0 - 10, PLACE.1 + 100))), None);
            assert_eq!(map.click(size, pixel((0, BACK.0 + 5))), Some(Asked::Back));
            let on = map.screen(size, [0.5; 2], 0.5).marks;
            assert!(on.0.len() <= title::MARKS_MOST && on.1.len() <= title::GLYPHS_MOST);
        }
        assert!(LIST.2 + map.line() * 15 <= BACK.0);
    }
}
