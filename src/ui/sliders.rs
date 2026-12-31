//! The sliders: at the bottom of the window in the game while the mouse
//! is free, and on the settings' page of the title screen. What each
//! says under its track and where its ticks are, how it is drawn (as
//! marks: title.rs), and where the mouse is on it.

use crate::ui::title::{FILL, SHADE, Sheet, dot, in_dots, wide};
use crate::gpu;
use crate::world::rings;
use crate::sky;
use crate::sky::weather;

/// What there is a slider for: the time of day, by minutes, the date, by
/// days (30 to a month), the weather from clear to storm, the temperature
/// at the lake from `TEMP_LOW` to `TEMP_HIGH` degrees, how far the detail
/// goes, by the names the rings have (`rings::NAMED`), how many rays the
/// sun's shadows are made of (`gpu::SHADOWS`); and in the viewer
/// how much snow lies, to `SNOW_MOST` cm, a tree's seed, to `SEEDS`, and
/// its age, from `AGE_LEAST` to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slider {
    Time,
    Date,
    Weather,
    Temp,
    Detail,
    Shadows,
    Snow,
    Seed,
    Age,
}
pub const TEMP_LOW: f32 = -25.0;
pub const TEMP_HIGH: f32 = 40.0;
/// (On steep ground it takes some 19 cm for all of it to be white: light.wgsl.)
pub const SNOW_MOST: f32 = 20.0;
pub const SEEDS: u32 = 99;
pub const AGE_LEAST: f32 = 0.1;

/// What some sliders' words go by: the date, in months (0 to 12), and whether what falls where the camera is falls as snow.
#[derive(Clone, Copy, Default)]
pub struct Now {
    pub month: f32,
    pub snowing: bool,
    /// The latitude, how much of the year's seasons there is, and how often it rains in each month.
    pub lat: f32,
    pub seasons: f32,
    pub rains: [f32; 12],
}

/// A stretch of a slider's track with a word under its middle, from where to where (0 to 1). One that is a place and no more has both the same.
type Word = (f32, f32, &'static str);

/// `words` one after the other along the track, each up to where it says.
fn up_to(ends: &[(f32, &'static str)]) -> Vec<Word> {
    ends.iter().scan(0.0, |from, &(to, says)| Some((std::mem::replace(from, to), to, says))).collect()
}

/// `words` at places the same way apart, from one end of the track to the other.
fn steps(words: impl ExactSizeIterator<Item = &'static str>) -> Vec<Word> {
    let last = (words.len() - 1) as f32;
    words.enumerate().map(|(k, says)| (k as f32 / last, k as f32 / last, says)).collect()
}

/// The year by its rain: the months that have more than half as much as the wettest, and the others.
fn rainy(rains: &[f32; 12]) -> Vec<Word> {
    let most = rains.iter().copied().fold(0.0, f32::max);
    let wet = |k: usize| most > 0.08 && rains[k] > 0.5 * most;
    let mut words: Vec<Word> = Vec::new();
    for k in 0..12 {
        let (says, to) = (if wet(k) { "RAINS" } else { "DRY" }, (k + 1) as f32 / 12.0);
        match words.last_mut() {
            Some(last) if last.2 == says => last.1 = to,
            _ => words.push((k as f32 / 12.0, to, says)),
        }
    }
    words
}

impl Slider {
    fn name(self) -> &'static str {
        match self {
            Slider::Time => "TIME",
            Slider::Date => "DATE",
            Slider::Weather => "WEATHER",
            Slider::Temp => "TEMP",
            Slider::Detail => "DETAIL",
            Slider::Shadows => "SHADOWS",
            Slider::Snow => "SNOW",
            Slider::Seed => "SEED",
            Slider::Age => "AGE",
        }
    }

    /// What is under its track. Its ticks are where each word's stretch
    /// begins and ends, and so are where something changes, not the same
    /// way apart: sunrise, noon and sunset of that day, the first days of
    /// the seasons (the 21st), where the sky has another word for itself
    /// (`weather::name`), where water freezes.
    pub fn words(self, now: Now) -> Vec<Word> {
        let degrees = |t: f32| (t - TEMP_LOW) / (TEMP_HIGH - TEMP_LOW);
        match self {
            Slider::Time => {
                let (rise, long) = sky::day(now.month, now.lat);
                up_to(&[(rise / 24.0, "NIGHT"), ((rise + long * 0.5) / 24.0, "MORNING"), ((rise + long) / 24.0, "AFTERNOON"), (1.0, "NIGHT")])
            }
            // Without seasons of warmth the year has a rainy one and a dry one.
            Slider::Date if now.seasons < 0.5 => rainy(&now.rains),
            // (The year begins and ends in winter: its last ten days are too short a stretch for the word.)
            Slider::Date => up_to(&[2.0, 5.0, 8.0, 11.0, 12.0].map(|month| if month < 12.0 { (month + 20.0 / 30.0) / 12.0 } else { 1.0 }).into_iter().zip(["WINTER", "SPRING", "SUMMER", "AUTUMN", ""]).collect::<Vec<_>>()),
            Slider::Weather => up_to(&[(weather::FAIR, "CLEAR"), (weather::CLOUDY, "FAIR"), (weather::GREY, "CLOUDY"), (weather::RAIN, "GREY"), (weather::STORM, if now.snowing { "SNOW" } else { "RAIN" }), (1.0, if now.snowing { "BLIZZARD" } else { "STORM" })]),
            Slider::Temp => up_to(&[(degrees(0.0), "FREEZING"), (degrees(10.0), "COLD"), (degrees(20.0), "MILD"), (degrees(30.0), "WARM"), (1.0, "HOT")]),
            Slider::Detail => steps(rings::NAMED.iter().map(|named| named.0)),
            Slider::Shadows => steps(gpu::SHADOWS.iter().map(|named| named.0)),
            Slider::Snow => steps(["NONE", "5 CM", "10 CM", "15 CM", "20 CM"].into_iter()),
            Slider::Seed => steps(["0", "33", "66", "99"].into_iter()),
            Slider::Age => vec![(0.0, 0.0, "YOUNG"), ((0.5 - AGE_LEAST) / (1.0 - AGE_LEAST), (0.5 - AGE_LEAST) / (1.0 - AGE_LEAST), "HALF GROWN"), (1.0, 1.0, "FULL GROWN")],
        }
    }
}

/// Where a slider's track is, in dots: how far each way its ends are from the window's middle line, and how far down it is.
#[derive(Clone, Copy)]
pub struct Track {
    pub half: i32,
    pub y: i32,
}

impl Track {
    /// How far along it a place is that far from the middle line (0 to 1).
    fn along(&self, x: f64) -> f32 {
        ((x / self.half as f64 + 1.0) * 0.5).clamp(0.0, 1.0) as f32
    }

    /// How far along the mouse is, at (x, y) of a window of `size`, if it is on it or has been `held` since it was.
    pub fn at(&self, size: (u32, u32), at: (f64, f64), held: bool) -> Option<f32> {
        let (x, y) = in_dots(size, at);
        (held || (x.abs() <= self.half as f64 + 8.0 && (y - self.y as f64).abs() <= 8.0)).then(|| self.along(x))
    }

    /// Draws a slider on it, its knob `along` it, and under it its words, that of where the knob is the brightest.
    pub fn draw(&self, on: &mut Sheet, slider: Slider, along: f32, now: Now) {
        let x = |along: f32| ((along.clamp(0.0, 1.0) * 2.0 - 1.0) * self.half as f32).round() as i32;
        let (y, words) = (self.y, slider.words(now));
        on.put(FILL, 0.5, (-self.half, y), (self.half + 1, y + 1));
        let mut ticks: Vec<i32> = words.iter().flat_map(|word| [x(word.0), x(word.1)]).collect();
        ticks.dedup();
        for tick in ticks {
            on.put(FILL, 0.5, (tick, y - 2), (tick + 1, y + 3));
        }
        let off = |word: &Word| (word.0 - along).max(along - word.1);
        let here = (0..words.len()).min_by(|&a, &b| off(&words[a]).total_cmp(&off(&words[b])));
        for (k, word) in words.iter().enumerate().filter(|(_, word)| !word.2.is_empty()) {
            on.centred(1, if Some(k) == here { 1.0 } else { 0.5 }, ((x(word.0) + x(word.1)) / 2, y + WORDS), word.2);
        }
        on.put(FILL, 1.0, (x(along) - 1, y - 4), (x(along) + 2, y + 5));
    }
}

/// How far under a track its words are.
pub const WORDS: i32 = 6;
/// The game's sliders: how far one is above the next (at 17 dots the
/// words of one were two dots over the knob of the one under it, and all
/// of them one block), and the lowest above the window's bottom; and how
/// much of the window's width the tracks take.
const ROW: i32 = 25;
const LOWEST: i32 = 19;
const ACROSS: (i32, i32) = (3, 5);

/// The game's `count` sliders in a window of `size`, from the bottom up.
pub fn tracks(size: (u32, u32), count: usize) -> Vec<Track> {
    let dot = dot(size);
    let half = size.0 as i32 * ACROSS.0 / ACROSS.1 / 2 / dot;
    (0..count as i32).map(|k| Track { half, y: size.1 as i32 / dot - LOWEST - ROW * k }).collect()
}

/// Draws the game's sliders, from the bottom up: each, and how far along its knob is (0 to 1).
pub fn draw(on: &mut Sheet, size: (u32, u32), sliders: &[(Slider, f32)], now: Now) {
    let tracks = tracks(size, sliders.len());
    let (Some(lowest), Some(highest)) = (tracks.first(), tracks.last()) else { return };
    on.put(SHADE, 0.7, (-lowest.half - 40, highest.y - 10), (lowest.half + 26, lowest.y + WORDS + 8));
    for (track, &(slider, along)) in tracks.iter().zip(sliders) {
        on.text(1, 1.0, (-track.half - 8 - wide(1, slider.name()), track.y - 2), slider.name());
        track.draw(on, slider, along, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::glyph;
    use crate::ui::title::{LETTERS, MARKS_MOST, GLYPHS_MOST};
    use crate::sky::weather::Weather;

    const NORTH: Now = Now { month: 0.0, snowing: false, lat: 48.0, seasons: 1.0, rains: [0.3; 12] };
    const ALL: [Slider; 9] = [Slider::Time, Slider::Date, Slider::Weather, Slider::Temp, Slider::Detail, Slider::Shadows, Slider::Snow, Slider::Seed, Slider::Age];
    const SIZES: [(u32, u32); 6] = [(640, 360), (1280, 720), (1920, 1080), (2560, 1440), (1000, 1000), (3440, 1440)];

    /// The words go along the track in order, from one end to the other, in the font's characters.
    #[test]
    fn the_year_of_the_south_goes_by_its_rains() {
        let words = |rains| Slider::Date.words(Now { month: 0.0, snowing: false, lat: 10.0, seasons: 0.0, rains }).into_iter().map(|word| word.2).collect::<Vec<_>>();
        assert_eq!(words(std::array::from_fn(|k| if (4..9).contains(&k) { 0.4 } else { 0.03 })), ["DRY", "RAINS", "DRY"]);
        assert_eq!(words([0.01; 12]), ["DRY"]);
        assert_eq!(words([0.5; 12]), ["RAINS"]);
    }

    #[test]
    fn words_go_along_the_track() {
        for slider in ALL {
            for (month, snowing) in (0..48).map(|k| (k as f32 / 4.0, k % 2 == 0)) {
                let words = slider.words(Now { month, snowing, ..NORTH });
                assert_eq!((words[0].0, words.last().unwrap().1), (0.0, 1.0), "{slider:?}");
                assert!(words.iter().all(|word| word.0 <= word.1) && words.windows(2).all(|pair| pair[0].1 <= pair[1].0), "{slider:?} in month {month}: {words:?}");
                assert!(words.iter().flat_map(|word| word.2.chars()).all(|ch| ch == ' ' || glyph(ch) != glyph(' ')), "{slider:?}");
            }
        }
    }

    /// Drawn in windows of any shape, at any date, they are all in the window, sent to the shader, and nothing is written over anything else; and the mouse finds each knob where it is.
    #[test]
    fn they_fit_the_window_and_the_mouse_finds_them() {
        for size in SIZES {
            for month in (0..12).map(|k| k as f32) {
                let shown: Vec<_> = ALL.iter().enumerate().map(|(k, &slider)| (slider, k as f32 / 8.0)).collect();
                let mut on = Sheet::new(size, 1.0);
                draw(&mut on, size, &shown, Now { month, snowing: month < 3.0, ..NORTH });
                assert!(on.marks.len() + 8 <= MARKS_MOST && on.glyphs.len() + 64 <= GLYPHS_MOST, "{} marks, {} glyphs", on.marks.len(), on.glyphs.len());
                let written: Vec<[i32; 4]> = on.marks.iter().filter(|mark| mark.kind == LETTERS).map(|mark| mark.at).collect();
                for (k, a) in written.iter().enumerate() {
                    assert!(a[0] >= 0 && a[2] <= size.0 as i32 && a[3] <= size.1 as i32, "at {size:?}: lettering {k} is at {a:?}");
                    assert!(!written[..k].iter().any(|b| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]), "at {size:?}, month {month}: lettering {k} at {a:?} is over another");
                }
                let knobs = on.marks.iter().filter(|mark| mark.kind == FILL && mark.at[2] - mark.at[0] == 3 * dot(size)).map(|mark| mark.at);
                for (k, at) in knobs.enumerate() {
                    let middle = ((at[0] + at[2]) as f64 / 2.0, (at[1] + at[3]) as f64 / 2.0);
                    let found: Vec<(usize, f32)> = tracks(size, ALL.len()).iter().enumerate().filter_map(|(k, track)| Some((k, track.at(size, middle, false)?))).collect();
                    assert!(found.len() == 1 && found[0].0 == k && (found[0].1 - shown[k].1).abs() < 0.01, "{found:?} for {:?}", shown[k]);
                }
            }
        }
    }

    /// The ticks are where the sky changes: the sun is on the horizon at sunrise and sunset, and the rain begins where the word does.
    #[test]
    fn ticks_are_where_something_changes() {
        for month in (0..24).map(|k| k as f32 / 2.0) {
            let words = Slider::Time.words(Now { month, snowing: false, ..NORTH });
            for hour in [words[0].1 * 24.0, words[2].1 * 24.0] {
                let height = sky::light(month, hour, 48.0).2;
                assert!(height.abs() < 1e-3, "month {month}, hour {hour}: the sun is {height} high");
            }
        }
        let mut sky = Weather::new(glam::DVec3::ZERO, 5.5, Some(0.0), None, None);
        for snowing in [false, true] {
            for (from, to, says) in Slider::Weather.words(Now { month: 0.0, snowing, ..NORTH }) {
                for now in [from + 0.004, to - 0.004] {
                    sky.now = now;
                    let said = weather::name(now, sky.precip(), snowing, 0.0, 0.0);
                    assert!(says == said || [("RAIN", "SHOWER"), ("SNOW", "FLURRY")].contains(&(says, said)), "{says} at {now}: the sky says {said}");
                }
            }
        }
    }
}
