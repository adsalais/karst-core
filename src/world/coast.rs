//! The sand of flat coasts: a beach that rises from the water, the ridge of dunes that wind and grass build behind it, with gaps where the wind
//! broke through, and lower mounds that die out inland. The tiles know none of it, as it is as narrow as three of their cells.
//!
//! All of it goes by how far a place is from the sea. That is worked out from the finest tiles alone, whatever the ring that asks, for a square of
//! the map at a time (`Read`), so that a dune stands in the same place in all of them.

use crate::world::atlas::Atlas;
use crate::world::detail::{ramp, smooth};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Cells of the finest tiles in a square, and how many beyond it the sea is looked for.
const SIDE: i64 = 16;
const BEYOND: i64 = 7;
const NODES: usize = SIDE as usize + 2;
/// Squares that are kept.
const KEPT: usize = 20_000;
/// Where the dunes begin and where the last ones end (m from the water).
const FOOT: f32 = 34.0;
const END: f32 = 190.0;
/// How high the beach is where the dunes begin, and the least and the most of the ridge over that (m).
const BEACH: f32 = 1.3;
const RIDGE: [f32; 2] = [3.2, 9.5];

/// Of each cell of a square and of those round it: how far it is from the sea (m, less than 0 in it), and how much its coast is one of sand.
type Square = [[f32; 2]; NODES * NODES];

#[derive(Default)]
pub struct Read(Mutex<HashMap<[i64; 2], Option<Arc<Square>>>>);

/// The squares over some places.
pub struct Coast {
    cell: f64,
    first: [i64; 2],
    wide: usize,
    squares: Vec<Option<Arc<Square>>>,
}

impl Read {
    /// The coast in a box of the map (m from its south-west corner). None: there is no sand there.
    pub fn near(&self, atlas: &Atlas, lo: [f64; 2], hi: [f64; 2]) -> Option<Coast> {
        let cell = (1i64 << atlas.about.finest) as f64 * 0.01;
        let of = |v: f64| (v / cell).floor() as i64;
        let (first, last) = (lo.map(|v| of(v).div_euclid(SIDE)), hi.map(|v| of(v).div_euclid(SIDE)));
        let mut squares = Vec::new();
        for j in first[1]..=last[1] {
            for i in first[0]..=last[0] {
                let had = self.0.lock().unwrap().get(&[i, j]).cloned();
                squares.push(had.unwrap_or_else(|| {
                    let made = make(atlas, [i, j], cell as f32).map(Arc::new);
                    let mut kept = self.0.lock().unwrap();
                    if kept.len() >= KEPT {
                        kept.clear();
                    }
                    kept.insert([i, j], made.clone());
                    made
                }));
            }
        }
        squares.iter().any(Option::is_some).then_some(Coast { cell, first, wide: (last[0] - first[0] + 1) as usize, squares })
    }
}

fn make(atlas: &Atlas, square: [i64; 2], cell: f32) -> Option<Square> {
    let out = BEYOND + 1;
    let first = square.map(|v| v * SIDE - out);
    let side = (SIDE + 2 * out) as usize;
    let land = atlas.coast_cells(first, side)?;
    let high = |i: usize, j: usize| land[i + j * side];
    // The shore, cut into pieces: each square between four middles of cells has one where the ground goes through the sea's surface.
    let mut shore: Vec<[[f32; 2]; 2]> = Vec::new();
    for j in 0..side - 1 {
        for i in 0..side - 1 {
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| ([i as f32, j as f32], high(i, j)));
            let mut through = [[0.0f32; 2]; 4];
            let mut count = 0;
            for n in 0..4 {
                let ((a, u), (b, v)) = (corners[n], corners[(n + 1) % 4]);
                if (u < 0.0) != (v < 0.0) {
                    let t = u / (u - v);
                    through[count] = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                    count += 1;
                }
            }
            shore.extend(through[..count].chunks_exact(2).map(|ends| [ends[0], ends[1]]));
        }
    }
    if shore.is_empty() {
        return None;
    }
    // (The arms of fjords and creeks lie out of the waves, which bring the sand.)
    // (Told at the corners of the squares round it and evened out between: told once for each square, its sand ended along straight lines, as walls a metre high.)
    let corners: [f32; 9] = std::array::from_fn(|n| ramp((atlas.open_sea([0, 1].map(|a| (square[a] + [n % 3, n / 3][a] as i64 - 1) * SIDE)) - 0.20) / 0.16));
    if corners.iter().all(|&open| open <= 0.0) {
        return None;
    }
    let open_sea = |n: usize| {
        let [(i, f), (j, g)] = [n % NODES, n / NODES].map(|k| ((k + SIDE as usize - 1) / SIDE as usize, ((k + SIDE as usize - 1) % SIDE as usize) as f32 / SIDE as f32));
        let of = |a: usize, b: usize| corners[a.min(2) + 3 * b.min(2)];
        (1.0 - g) * ((1.0 - f) * of(i, j) + f * of(i + 1, j)) + g * ((1.0 - f) * of(i, j + 1) + f * of(i + 1, j + 1))
    };
    let mut out_ = [[0.0; 2]; NODES * NODES];
    for (n, told) in out_.iter_mut().enumerate() {
        let (i, j) = (n % NODES + BEYOND as usize, n / NODES + BEYOND as usize);
        let at = [i as f32, j as f32];
        let near = shore.iter().map(|[a, b]| {
            let (along, from) = ([b[0] - a[0], b[1] - a[1]], [at[0] - a[0], at[1] - a[1]]);
            let t = ((from[0] * along[0] + from[1] * along[1]) / (along[0] * along[0] + along[1] * along[1]).max(1e-9)).clamp(0.0, 1.0);
            let off = [from[0] - t * along[0], from[1] - t * along[1]];
            off[0] * off[0] + off[1] * off[1]
        }).fold(f32::MAX, f32::min).sqrt().min(BEYOND as f32);
        // Sand stays where the land behind is flat and the water before it wide: not in creeks, nor under cliffs.
        let reach = BEYOND as usize;
        let (mut wet, mut deep, mut top) = (0, 0.0f32, 0.0f32);
        for b in j - reach..=j + reach {
            for a in i - reach..=i + reach {
                wet += (high(a, b) < 0.0) as i32;
                deep += (-high(a, b)).max(0.0);
                if a.abs_diff(i) <= 2 && b.abs_diff(j) <= 2 {
                    top = top.max(high(a, b));
                }
            }
        }
        let open = ramp((wet as f32 / ((2 * reach + 1) * (2 * reach + 1)) as f32 - 0.10) / 0.16);
        // (Where it drops off at once, the sand is lost to the deep.)
        let shallow = 1.0 - ramp((deep / wet.max(1) as f32 - 14.0) / 22.0);
        // (82 m further round, that is.)
        let flat = 1.0 - ramp((top - 7.0) / 9.0);
        *told = [if high(i, j) < 0.0 { -near } else { near } * cell, open_sea(n) * shallow * open * flat * atlas.sandy([0, 1].map(|a| first[a] + [i, j][a] as i64))];
    }
    out_.iter().any(|told| told[1] > 0.0).then_some(out_)
}

/// How far the shore is moved from where the tiles have it (m, toward the land above 0): small bays and points, down to those one steps across.
/// Between cells of 41 m it ran as if drawn with a ruler.
pub fn bends(seed: u64, place: [f64; 2], step: f64) -> f32 {
    const BENDS: [(f64, f32); 5] = [(74.0, 30.0), (27.0, 12.0), (10.5, 5.0), (4.1, 2.0), (1.7, 0.7)];
    BENDS.iter().enumerate().map(|(k, &(wide, far))| {
        let lacks = (4.0 * step / wide) as f32;
        let shown = (1.0 - lacks * lacks).max(0.0);
        if shown > 0.0 { shown * far * smooth(seed ^ 0xBE4D ^ (k as u64) << 40, place, wide) } else { 0.0 }
    }).sum()
}

impl Coast {
    /// How far a place is from the sea (m), and how sandy its coast is.
    fn told(&self, place: [f64; 2]) -> [f32; 2] {
        let at = place.map(|v| v / self.cell);
        let (i, f) = (at.map(|v| v.floor() as i64), at.map(|v| (v - v.floor()) as f32));
        let square = [0, 1].map(|a| i[a].div_euclid(SIDE) - self.first[a]);
        if square[0] < 0 || square[1] < 0 || square[0] as usize >= self.wide {
            return [END, 0.0];
        }
        let Some(Some(square)) = self.squares.get(square[0] as usize + square[1] as usize * self.wide) else { return [END, 0.0] };
        let of = i.map(|v| v.rem_euclid(SIDE) as usize);
        let weights = |f: f32| [0.5 * (1.0 - f) * (1.0 - f), 0.5 + f * (1.0 - f), 0.5 * f * f];
        let (across, down) = (weights(f[0]), weights(f[1]));
        let mut sum = [0.0; 2];
        for n in 0..9 {
            let told = square[of[0] + n % 3 + (of[1] + n / 3) * NODES];
            let much = across[n % 3] * down[n / 3];
            sum = [sum[0] + much * told[0], sum[1] + much * told[1]];
        }
        sum
    }

    /// What it adds to the ground at a place (m), for a ring with cells of `step` m.
    pub fn shape(&self, seed: u64, place: [f64; 2], step: f64) -> f32 {
        let [far, sand] = self.told(place);
        if sand <= 0.0 || far <= 0.0 || far >= END {
            return 0.0;
        }
        let ends = 1.0 - ramp((far - 0.62 * END) / (0.38 * END));
        let mut up = BEACH * ramp(far / FOOT) * ends;
        let shown = |wide: f64| (1.0 - (4.0 * step / wide) * (4.0 * step / wide)).max(0.0) as f32;
        // (Not at an even distance: the ridge winds.)
        let far = far - FOOT - 26.0 * smooth(seed ^ 0xC0A1, place, 130.0) - 5.0 * smooth(seed ^ 0xC0A2, place, 31.0);
        if far > 0.0 {
            let tall = RIDGE[0] + (RIDGE[1] - RIDGE[0]) * ramp(0.5 + 1.3 * smooth(seed ^ 0xC0A3, place, 410.0));
            // (Where the wind broke through, the sand lies further back.)
            let whole = ramp((0.36 + smooth(seed ^ 0xC0A4, place, 74.0) + 0.4 * smooth(seed ^ 0xC0A5, place, 27.0)) / 0.30);
            // (Sand lies no steeper than some 33 degrees: the taller, the wider.)
            let wide = (3.4 * tall).max(15.0);
            let ridge = ramp(far / wide) * (1.0 - 0.80 * ramp((far - wide - 2.0) / 34.0));
            let mounds = ramp((smooth(seed ^ 0xC0A6, place, 29.0) + 0.6 * smooth(seed ^ 0xC0A7, place, 13.0) + 0.10) / 0.45);
            // (All of it must end at END: the ridge did not, and stopped there as a wall a metre high along the whole coast.)
            up += shown(48.0) * tall * ridge * (0.22 + 0.78 * whole) * ends;
            up += shown(26.0) * 0.28 * tall * mounds * ramp((far - 22.0) / 26.0) * ends;
            // Grass holds the sand in humps.
            up += shown(7.0) * 0.6 * smooth(seed ^ 0xC0A8, place, 5.5) * ramp(far / 9.0) * ends;
        }
        ramp(4.0 * sand) * up
    }

    /// What its ground shows: 1 on the bare beach, a half where the grass of the dunes begins, 0 where the sand ends.
    pub fn shows(&self, seed: u64, place: [f64; 2]) -> f32 {
        let [far, sand] = self.told(place);
        if sand <= 0.0 || far >= END {
            return 0.0;
        }
        // (Bent, it would still be there at END: a straight line along the coast.)
        let ends = ramp((END as f32 - far) / 40.0);
        let far = far - 26.0 * smooth(seed ^ 0xC0A1, place, 130.0) - 5.0 * smooth(seed ^ 0xC0A2, place, 31.0);
        let by = if far < FOOT { 1.0 - 0.5 * ramp(far / FOOT) } else { 0.5 * (1.0 - (far - FOOT) / (END - FOOT)).clamp(0.0, 1.0) };
        by * ramp(3.0 * sand) * ends
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight coast to the east of the sea: the land begins at 0 m.
    fn straight(sand: f32) -> Coast {
        let cell = 40.96;
        let square = |i: i64| Some(Arc::new(std::array::from_fn(|n| [(((n % NODES) as i64 - 1 + i * SIDE) as f64 + 0.5) as f32 * cell as f32, sand])));
        Coast { cell, first: [0, 0], wide: 2, squares: vec![square(0), square(1), square(0), square(1)] }
    }

    #[test]
    fn dunes_stand_behind_the_beach_and_nowhere_else() {
        let coast = straight(1.0);
        let row = |far: f64| (0..200).map(move |k| [far, 5.0 + 5.0 * k as f64]);
        let top = |far: f64| row(far).map(|p| coast.shape(7, p, 0.01)).fold(0.0, f32::max);
        assert!(top(3.0) < 0.3, "the beach begins {} m high", top(3.0));
        assert!(top(65.0) > 3.0, "the dunes are {} m high", top(65.0));
        assert!(row(END as f64 + 1.0).all(|p| coast.shape(7, p, 0.01) == 0.0 && coast.shows(7, p) == 0.0));
        // (Nor does any step stand in them: nothing is steeper than sand lies.)
        for p in row(5.0).flat_map(|p| (0..2 * END as i32).map(move |k| [p[0] + 0.5 * k as f64, p[1]])) {
            let rises = coast.shape(7, [p[0] + 0.5, p[1]], 0.01) - coast.shape(7, p, 0.01);
            assert!(rises.abs() < 0.5 * 0.80, "{rises} m within half a metre at {p:?}");
        }
        assert!(row(65.0).all(|p| straight(0.0).shape(7, p, 0.01) == 0.0));
    }
}
