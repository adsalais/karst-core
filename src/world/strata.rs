//! The beds of a generated world's rocks: from the top of a column down, how hard each is and what colour,
//! and how the whole pile lies, level or folded.
//!
//! The relief (detail.rs) and the colours (`shaders/grounds.wgsl`) go by the same beds: a hard one stands out
//! as a step, and is the pale band one sees. A column repeats every `HIGH`; how it lies hides that.

use crate::world::detail::down;
use crate::world::terrain::noise;
use std::sync::OnceLock;

/// The piles there are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    /// Thick hard beds with thin soft ones between: steps with level tops.
    Limestone,
    /// Beds of all kinds, red and pale.
    Sandstone,
    /// Schist, slate and gneiss: thin bands, folded.
    Folded,
    /// Marl, clay and mudstone: soft, with a few hard beds.
    Soft,
    /// Flows of lava one on the other, with ash between.
    Lavas,
    /// Granite and all that has no beds: broad stains.
    Massive,
}

pub const COLUMNS: [Column; 6] = [Column::Limestone, Column::Sandstone, Column::Folded, Column::Soft, Column::Lavas, Column::Massive];
/// How many numbers a column has, each of a slice `SLICE` cm thick.
pub const SLICES: usize = 2048;
pub const SLICE: i32 = 10;
pub const HIGH: i32 = SLICES as i32 * SLICE;

/// What lies `k` slices up: how pale or dark (0.5: neither), how much of the rock's other colour, how hard, and how much it shows its layers (0: it is one mass).
pub type Slice = [f32; 4];

/// A lot from 0 to 1.
fn lot(column: usize, k: usize, which: u32) -> f32 {
    (crate::world::terrain::hash3(k as i32, column as i32, which as i32, 0x57_12A7A) & 0xFFFF) as f32 / 65536.0
}

/// The slices of all columns, from the lowest up.
pub fn slices(column: Column) -> Vec<Slice> {
    let c = column as usize;
    // The least and the most a bed is thick (m), which part of the beds are hard, and how thick those are for a soft one.
    let (thin, thick, hard, more) = match column {
        Column::Limestone => (1.2, 7.0, 0.62, 2.6),
        Column::Sandstone => (0.8, 9.0, 0.5, 2.0),
        Column::Folded => (0.4, 5.0, 0.5, 1.0),
        Column::Soft => (0.5, 6.0, 0.24, 0.4),
        Column::Lavas => (2.0, 9.0, 0.6, 2.2),
        Column::Massive => (6.0, 30.0, 0.5, 1.0),
    };
    // (How far tones go from the middle, and how often a bed is of the other colour.)
    let (pale, other) = match column {
        Column::Limestone => (0.55, 0.3),
        Column::Sandstone => (0.6, 0.42),
        Column::Folded => (0.7, 0.4),
        Column::Soft => (0.6, 0.45),
        Column::Lavas => (0.5, 0.3),
        Column::Massive => (0.35, 0.25),
    };
    let mut out = Vec::with_capacity(SLICES);
    // Beds come in packets: massive ones that make smooth sheer walls, and thinly bedded ones that wear into ledges. (All alike, a wall was a pile of paper.)
    let (massive, least, most) = match column {
        Column::Limestone => (0.5, 14.0, 42.0),
        Column::Sandstone => (0.5, 12.0, 38.0),
        Column::Folded => (0.35, 8.0, 25.0),
        Column::Lavas => (0.35, 8.0, 22.0),
        Column::Soft => (0.2, 5.0, 14.0),
        Column::Massive => (0.6, 20.0, 50.0),
    };
    let (mut packet, mut whole, mut ends) = (0, false, 0);
    let mut bed = 0;
    while out.len() < SLICES {
        if out.len() >= ends {
            whole = if packet % 2 == 0 { lot(c, packet, 20) < 2.0 * massive } else { lot(c, packet, 20) < 2.0 * massive - 1.0 };
            ends = out.len() + ((least + (most - least) * lot(c, packet, 21)) * 100.0 / SLICE as f32) as usize;
            packet += 1;
        }
        let is_hard = whole || lot(c, bed, 0) < hard;
        let by = lot(c, bed, 1);
        let high = if whole { (ends - out.len()) as f32 * SLICE as f32 * 0.01 * if by < 0.4 { 0.45 } else { 1.0 } } else { (thin + (thick - thin) * by * by) * if is_hard { more } else { 1.0 } };
        let many = ((high * 100.0 / SLICE as f32) as usize).max(2);
        // (The last one ends with the column, and is no sliver.)
        let many = if SLICES - out.len() < many + 12 { SLICES - out.len() } else { many };
        let tone = 0.5 + pale * (lot(c, bed, 2) - 0.5) + if is_hard { 0.08 } else { -0.10 };
        let of_other = if lot(c, bed, 3) < other { 0.45 + 0.55 * lot(c, bed, 4) } else { 0.0 };
        let hardness = if is_hard { 0.75 + 0.25 * lot(c, bed, 5) } else { 0.3 * lot(c, bed, 5) };
        // Thinner layers in each, some more than others.
        let (layered, own) = (lot(c, bed, 6) * if whole { 0.25 } else { 1.0 }, if whole { 0.0 } else { 0.75 + 0.25 * lot(c, bed, 7) });
        let layer = 2 + (lot(c, bed, 8) * 9.0) as usize;
        for k in 0..many {
            let one = lot(c, bed * 977 + k / layer, 9) - 0.5;
            // (A thin dark line where one bed ends.)
            let parting = if k == 0 && lot(c, bed, 10) < 0.6 { 0.14 } else { 0.0 };
            out.push([(tone + 0.26 * layered * one - parting).clamp(0.0, 1.0), (of_other + 0.25 * layered * (one + 0.1).max(0.0)).clamp(0.0, 1.0), (hardness + 0.25 * layered * one).clamp(0.0, 1.0), own]);
        }
        bed += 1;
    }
    // (The rock's own colour on the whole.)
    let mean = out.iter().map(|s: &Slice| s[0]).sum::<f32>() / SLICES as f32;
    out.iter_mut().for_each(|s| s[0] = (s[0] + 0.5 - mean).clamp(0.0, 1.0));
    out
}

/// How far piles are from level at a place of the world (cm): what is to be added to a height there to find it in a column,
/// and what folds add to that, of which each column has its share (`folded`). (`pile_lies` in grounds.wgsl is the same.)
pub fn lies([x, z]: [i32; 2]) -> [f32; 2] {
    let [level, folds] = [LEVEL, FOLDS].map(|noises| noises.iter().map(|&(period, high, seed)| high * noise(x, z, period, seed)).sum());
    // (And at each fault all beds are a step higher or lower: no line goes on from one end of a wall to the other.)
    [level + FAULTS.iter().map(|&(period, throw, seed)| {
        let at = 3.4 * noise(x, z, period, seed);
        let down = |v| down(v as f64) as f32;
        throw * (down(at) + ((at - down(at) - 0.5) / FAULT + 0.5).clamp(0.0, 1.0))
    }).sum::<f32>(), folds]
}

/// How folded a pile is, 0 (level) to 1.
pub const fn folded(column: Column) -> f32 {
    match column {
        Column::Folded | Column::Massive => 1.0,
        Column::Limestone => 0.4,
        Column::Soft => 0.3,
        Column::Sandstone | Column::Lavas => 0.0,
    }
}

/// How wide (cm), how high (cm) and the seed of each noise that piles lie by.
pub const LEVEL: [(i32, f32, u32); 2] = [(310_000, 1500.0, 611), (17_000, 220.0, 612)];
pub const FOLDS: [(i32, f32, u32); 2] = [(530_000, 110_000.0, 613), (140_000, 14_000.0, 614)];

/// The same of the noises whose steps are faults, with how far beds are thrown at each (cm); and how wide a fault is, in steps.
pub const FAULTS: [(i32, f32, u32); 2] = [(14_000, 410.0, 615), (4_300, 130.0, 616)];
pub const FAULT: f32 = 0.05;

/// How far each height is moved as its beds wear, some faster than others (m): `[column][how blurred][slice]`.
type Moved = [Vec<Vec<f32>>; COLUMNS.len()];
const BLURS: usize = 7;

fn moved() -> &'static Moved {
    static MOVED: OnceLock<Moved> = OnceLock::new();
    MOVED.get_or_init(|| {
        COLUMNS.map(|column| {
            let hard: Vec<f32> = slices(column).iter().map(|s| s[2]).collect();
            // The mean of those `wide` slices round each.
            let blurred = |of: &[f32], wide: usize| -> Vec<f32> {
                let mut sum = vec![0.0f64; SLICES + 1];
                (0..SLICES).for_each(|k| sum[k + 1] = sum[k] + of[k] as f64);
                // (The column comes round.)
                let upto = |k: i64| sum[k.rem_euclid(SLICES as i64) as usize] + sum[SLICES] * k.div_euclid(SLICES as i64) as f64;
                (0..SLICES as i64).map(|k| ((upto(k + 1 + (wide / 2) as i64) - upto(k - (wide / 2) as i64)) / (1 + 2 * (wide / 2)) as f64) as f32).collect()
            };
            // Hard beds stand as steps and soft ones wear back to treads: against the beds within some 10 m, for the land to stay where it is.
            let around = blurred(&hard, 200);
            let mut at = 0.0;
            let mut up: Vec<f32> = hard.iter().zip(&around).map(|(hard, around)| {
                at += (hard - around) * STEPS * SLICE as f32 * 0.01;
                at
            }).collect();
            let around = blurred(&up, 200);
            up.iter_mut().zip(around).for_each(|(up, around)| *up -= around);
            (0..BLURS).map(|k| blurred(&up, (6 << k) as usize)).collect()
        })
    })
}

/// How far soft beds have been hollowed out from under the hard ones over them, 0 to 1, `lie` cm up the column, where a cell is `cell` cm wide.
pub fn hollowed(column: Column, lie: f32, cell: f32) -> f32 {
    static SOFT: OnceLock<[[Vec<f32>; 4]; COLUMNS.len()]> = OnceLock::new();
    let soft = SOFT.get_or_init(|| COLUMNS.map(|column| {
        let hard: Vec<f32> = slices(column).iter().map(|s| s[2]).collect();
        let mean = |k: usize, round: usize| (0..=2 * round).map(|n| hard[(k + SLICES + n - round) % SLICES]).sum::<f32>() / (2 * round + 1) as f32;
        // (Against the rock within some 3 m: what is soft all through is worn back as a whole.)
        let own: Vec<f32> = (0..SLICES).map(|k| ((mean(k, 30) - hard[k]) * 2.2).clamp(0.0, 1.0)).collect();
        [1, 3, 6, 12].map(|round: usize| (0..SLICES).map(|k| (0..=2 * round).map(|n| own[(k + SLICES + n - round) % SLICES]).sum::<f32>() / (2 * round + 1) as f32).collect())
    }));
    let which = (cell / 16.0).max(1.0).log2().round().min(3.0) as usize;
    let at = lie / SLICE as f32 - 0.5;
    let down = |v| down(v as f64) as f32;
    let (i, f) = (down(at), at - down(at));
    let [a, b] = [i as i32, i as i32 + 1].map(|i| soft[column as usize][which][i.rem_euclid(SLICES as i32) as usize]);
    a + f * (b - a)
}

/// How much steeper than the land its hard beds are, and how much more level its soft ones.
const STEPS: f32 = 1.05;

/// How much higher the ground is (m) for its beds, `lie` m up their column, where a cell of a ring takes in `wide` m of height.
pub fn step(column: Column, lie: f64, wide: f32) -> f32 {
    let blurs = &moved()[column as usize];
    let which = (wide / (6 * SLICE) as f32 * 100.0).max(1.0).log2().min((BLURS - 1) as f32);
    let (k, more) = (which as usize, which.fract());
    let at = lie * 100.0 / SLICE as f64;
    let (i, f) = (down(at) as i64, (at - at as i64 as f64).abs() as f32);
    let f = if at < 0.0 && f > 0.0 { 1.0 - f } else { f };
    let read = |blur: &Vec<f32>| {
        let [a, b] = [i, i + 1].map(|i| blur[i.rem_euclid(SLICES as i64) as usize]);
        a + f * (b - a)
    };
    let near = read(&blurs[k]);
    if more > 0.0 { near + more * (read(&blurs[k + 1]) - near) } else { near }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No bed leans back, and none moves the land by more than some metres: it goes on climbing where its beds do.
    #[test]
    fn beds_make_steps_and_no_overhang() {
        for column in COLUMNS {
            let (mut most, mut least) = (0.0f32, f32::MAX);
            for k in 0..SLICES * 2 {
                let at = |k: usize| k as f64 * 0.1 + step(column, k as f64 * 0.1, 0.1) as f64;
                most = most.max(step(column, k as f64 * 0.1, 0.1).abs());
                least = least.min((at(k + 1) - at(k)) as f32 / 0.1);
            }
            println!("{column:?}: {most} m, {least}");
            assert!((0.5..5.0).contains(&most) && least > 0.0, "{column:?}: moved by {most} m, rises by {least} at the least");
        }
    }

    #[test]
    fn a_column_is_whole() {
        for column in COLUMNS {
            let slices = slices(column);
            assert_eq!(slices.len(), SLICES);
            let mean = slices.iter().map(|s| s[0]).sum::<f32>() / SLICES as f32;
            assert!((mean - 0.5).abs() < 0.1, "{column:?}: a mean tone of {mean}");
        }
    }
}
