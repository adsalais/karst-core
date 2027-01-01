//! What the waves must know of the water round the camera: how high it
//! stands, how deep it is, how long a wave still runs until the shore, and how
//! open it lies to the wind and to the swell.
//!
//! Two square maps, the finer of cells of 16 m for the surf, the wider of 128 m
//! for how far the wind has blown over the water. They are made on the
//! thread that makes the pieces of water (water.rs), and the shaders read them
//! (sea.wgsl). The time to the shore makes the breakers right by itself: waves
//! go slower where it is shallower, so lines of the same time bend round
//! capes and into bays as crests do.

use super::atlas::Atlas;
use crate::sky::sea::{FETCH, SWELL, WIND};
use glam::DVec3;

/// Cells each way of each map, and how wide they are (cm).
pub const SIDE: usize = 256;
pub const CELLS: [i64; 2] = [1600, 12_800];
/// Where there is no water, for the shaders.
pub const NONE: f32 = -1.0e9;
/// The longest time to the shore that is told (s).
const FURTHEST: f32 = 240.0;

pub struct Map {
    /// The corner of least x and z (cm).
    pub corner: [i64; 2],
    /// How high the water stands over the sea (cm), `NONE`: there is none.
    pub levels: Vec<f32>,
    /// How deep it is (m; below 0: how high the land stands over it), the time to the shore (s), how open it is to wind and
    /// swell (`openness`; the root of the share of `FETCH`, and 0 to 1).
    pub told: Vec<[f32; 4]>,
    /// How surely it is one water: 0 near where another one or none at all begins.
    pub covers: Vec<f32>,
}

/// Goes over a map from each of its corners. `visit` is given a cell and the ways to those before it.
fn sweeps(mut visit: impl FnMut(usize, usize, i64, i64)) {
    for (right, down) in [(true, true), (false, true), (false, false), (true, false)] {
        for m in 0..SIDE {
            let z = if down { m } else { SIDE - 1 - m };
            for k in 0..SIDE {
                let x = if right { k } else { SIDE - 1 - k };
                visit(x, z, if right { -1 } else { 1 }, if down { -1 } else { 1 });
            }
        }
    }
}

/// The time a wave takes to the shore from each cell. `deep`: of the water (m, the land below 0), `cell`: how wide a cell is (m).
fn times(deep: &[f32], cell: f32) -> Vec<f32> {
    let speed = |h: f32| (9.81 * h.clamp(0.3, 25.0)).sqrt();
    let at = |x: i64, z: i64| (0..SIDE as i64).contains(&x) && (0..SIDE as i64).contains(&z);
    let mut out = vec![FURTHEST; deep.len()];
    // (By the shore itself: how far off it is, as the ground goes under between two cells.)
    for z in 0..SIDE as i64 {
        for x in 0..SIDE as i64 {
            let k = z as usize * SIDE + x as usize;
            if deep[k] <= 0.0 {
                out[k] = 0.0;
                continue;
            }
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if at(x + dx, z + dz) {
                    let next = deep[(z + dz) as usize * SIDE + (x + dx) as usize];
                    if next <= 0.0 {
                        out[k] = out[k].min(cell * deep[k] / (deep[k] - next) / speed(0.5 * deep[k]));
                    }
                }
            }
        }
    }
    let first = out.clone();
    // (The fast sweeping method: each pass carries the time on along a quarter of all ways.)
    for _ in 0..2 {
        sweeps(|x, z, _, _| {
            let k = z * SIDE + x;
            if deep[k] <= 0.0 || first[k] < FURTHEST {
                return;
            }
            let (x, z) = (x as i64, z as i64);
            let of = |x: i64, z: i64| if at(x, z) { out[z as usize * SIDE + x as usize] } else { FURTHEST };
            let (a, b) = (of(x - 1, z).min(of(x + 1, z)), of(x, z - 1).min(of(x, z + 1)));
            let step = cell / speed(deep[k]);
            let t = if (a - b).abs() >= step { a.min(b) + step } else { 0.5 * (a + b + (2.0 * step * step - (a - b).powi(2)).sqrt()) };
            out[k] = out[k].min(t);
        });
    }
    out
}

/// The mean of each cell and those round it, where `counts` says that both count.
fn smoothed(of: &[f32], counts: impl Fn(usize) -> bool) -> Vec<f32> {
    (0..of.len()).map(|k| {
        let (x, z) = ((k % SIDE) as i64, (k / SIDE) as i64);
        if !counts(k) {
            return of[k];
        }
        let (mut sum, mut all) = (0.0, 0.0);
        for (dx, dz) in (0..9).map(|n| (n % 3 - 1, n / 3 - 1)) {
            let (x, z) = ((x + dx).clamp(0, SIDE as i64 - 1), (z + dz).clamp(0, SIDE as i64 - 1));
            let n = z as usize * SIDE + x as usize;
            if counts(n) {
                let w = [1.0, 2.0, 4.0][2 - (dx.abs() + dz.abs()) as usize];
                sum += w * of[n];
                all += w;
            }
        }
        sum / all
    }).collect()
}

/// How far the water goes on against `way` from each cell (m), as far as `most`; past the map's edge it is `beyond`.
fn fetch(wet: &[bool], cell: f32, way: [f32; 2], beyond: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; wet.len()];
    let [dx, dz] = way.map(|w| if w > 0.0 { -1i64 } else { 1 });
    let [wx, wz] = way.map(f32::abs);
    sweeps(|x, z, right, down| {
        if (right, down) != (dx, dz) || !wet[z * SIDE + x] {
            return;
        }
        // (From the two cells it comes from, by how much it comes from each.)
        let of = |x: i64, z: i64| if (0..SIDE as i64).contains(&x) && (0..SIDE as i64).contains(&z) { out[z as usize * SIDE + x as usize] } else { beyond };
        let (a, b) = (of(x as i64 + dx, z as i64), of(x as i64, z as i64 + dz));
        out[z * SIDE + x] = (a * wx + b * wz) / (wx + wz) + cell / (wx + wz);
    });
    out
}

/// How open each cell lies to what comes along `way`, and a little from aside: the mean of `takes` of the fetch.
fn open(wet: &[bool], cell: f32, way: [f32; 2], beyond: f32, aside: &[(f32, f32)], takes: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut out = vec![0.0f32; wet.len()];
    let all: f32 = aside.iter().map(|a| a.1).sum();
    for &(turn, weight) in aside {
        let (s, c) = turn.to_radians().sin_cos();
        let far = fetch(wet, cell, [way[0] * c - way[1] * s, way[0] * s + way[1] * c], beyond);
        out.iter_mut().zip(far).for_each(|(o, f)| *o += takes(f) * weight / all);
    }
    out
}

/// The maps round a place.
pub fn maps(atlas: &Atlas, eye: DVec3) -> [Map; 2] {
    let [near, wide] = CELLS.map(|cell| {
        let corner = [eye.x, eye.z].map(|v| (v / cell as f64).round() as i64 * cell - SIDE as i64 / 2 * cell);
        let (levels, deep, calm) = atlas.beds([corner[0] + cell / 2, corner[1] + cell / 2], cell, SIDE);
        (corner, levels, deep, calm)
    });
    let made = [near, wide].into_iter().zip(CELLS).map(|((corner, levels, deep, calm), cell)| {
        let metres = cell as f32 * 0.01;
        let wet: Vec<bool> = levels.iter().zip(&deep).map(|(l, d)| *l != NONE && *d > 0.0).collect();
        let mut time = times(&deep, metres);
        for _ in 0..2 {
            time = smoothed(&time, |k| wet[k]);
        }
        // One water: no other, nor its end, within three cells.
        let alone: Vec<f32> = (0..levels.len()).map(|k| {
            let (x, z) = ((k % SIDE) as i64, (k / SIDE) as i64);
            let same = levels[k] != NONE && (0..25).all(|n| {
                let (x, z) = (x + n % 5 - 2, z + n / 5 - 2);
                !((0..SIDE as i64).contains(&x) && (0..SIDE as i64).contains(&z)) || levels[z as usize * SIDE + x as usize] == levels[k]
            });
            same as u8 as f32
        }).collect();
        let covers = smoothed(&alone, |_| true).into_iter().zip(&alone).map(|(mean, own)| if *own == 0.0 { 0.0 } else { mean }).collect();
        (Map { corner, levels, told: deep.iter().zip(&time).map(|(&deep, &time)| [deep.clamp(-60.0, 400.0), time, 0.0, 0.0]).collect(), covers }, wet, smoothed(&calm, |_| true))
    });
    let [(mut near, _, near_calm), (mut wide, wet, wide_calm)]: [_; 2] = made.collect::<Vec<_>>().try_into().ok().expect("two maps");
    let metres = CELLS[1] as f32 * 0.01;
    // (The wind's waves come from round where it blows from. Swell bends round capes: a shore that faces away has some as well.)
    let wind = open(&wet, metres, WIND, FETCH, &[(-40.0, 0.5), (0.0, 1.0), (40.0, 0.5)], |f| (f / FETCH).min(1.0).sqrt());
    let swell = open(&wet, metres, SWELL, FETCH, &[(-80.0, 0.45), (-40.0, 0.8), (0.0, 1.0), (40.0, 0.8), (80.0, 0.45), (180.0, 0.15)], |f| (f / 40_000.0).min(1.0));
    // (Over the land by the shore too, where the surf runs up.)
    let mut both = [wind, swell];
    for of in &mut both {
        for _ in 0..3 {
            let before = of.clone();
            for k in (0..of.len()).filter(|&k| !wet[k]) {
                let (x, z) = ((k % SIDE) as i64, (k / SIDE) as i64);
                of[k] = (0..9).map(|n| (x + n % 3 - 1, z + n / 3 - 1)).filter(|p| [p.0, p.1].iter().all(|v| (0..SIDE as i64).contains(v))).map(|(x, z)| before[z as usize * SIDE + x as usize]).fold(before[k], f32::max);
            }
        }
        *of = smoothed(of, |_| true);
    }
    for (k, told) in wide.told.iter_mut().enumerate() {
        (told[2], told[3]) = (both[0][k], both[1][k]);
    }
    // The finer map has it from the wider one.
    for (k, told) in near.told.iter_mut().enumerate() {
        let at = [(k % SIDE, 0), (k / SIDE, 1)].map(|(n, a)| ((near.corner[a] - wide.corner[a]) as f32 + (n as f32 + 0.5) * CELLS[0] as f32) / CELLS[1] as f32 - 0.5);
        let (i, f) = (at.map(|v| v.floor().clamp(0.0, SIDE as f32 - 2.0)), at);
        let f = [f[0] - i[0], f[1] - i[1]];
        for (a, of) in both.iter().enumerate() {
            let get = |dx: usize, dz: usize| of[(i[1] as usize + dz) * SIDE + i[0] as usize + dx];
            told[2 + a] = (get(0, 0) * (1.0 - f[0]) + get(1, 0) * f[0]) * (1.0 - f[1]) + (get(0, 1) * (1.0 - f[0]) + get(1, 1) * f[0]) * f[1];
        }
    }
    // (No waves where a river still runs.)
    for (map, calm) in [(&mut near, near_calm), (&mut wide, wide_calm)] {
        map.told.iter_mut().zip(calm).for_each(|(told, calm)| (told[2], told[3]) = (told[2] * calm, told[3] * calm));
    }
    [near, wide]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a bed that slopes evenly the time to the shore is that of a wave as fast as the depth lets it be, and grows away from it.
    #[test]
    fn waves_take_longer_over_shallows() {
        let deep = |x: usize| 0.04 * 16.0 * (x as f32 - 20.3);
        let bed: Vec<f32> = (0..SIDE * SIDE).map(|k| deep(k % SIDE)).collect();
        let time = times(&bed, 16.0);
        // (Of `x / sqrt(g s x)`: 2 sqrt(x / (g s)).)
        for x in [40, 60] {
            let far = 16.0 * (x as f32 - 20.3);
            let right = 2.0 * (far / (9.81 * 0.04)).sqrt();
            let told = time[100 * SIDE + x];
            // (A little less: the last of it goes as fast as over 30 cm.)
            assert!((0.84..1.05).contains(&(told / right)), "{told} s for {right} at {far} m");
        }
        assert_eq!(time[100 * SIDE + 10], 0.0);
    }

    /// Behind land the wind has blown over little water.
    #[test]
    fn land_shelters_the_water_behind_it() {
        let wet: Vec<bool> = (0..SIDE * SIDE).map(|k| !(100..110).contains(&(k % SIDE))).collect();
        let far = fetch(&wet, 128.0, [1.0, 0.0], 90_000.0);
        let at = |x: usize| far[50 * SIDE + x];
        assert!(at(90) > 90_000.0 && at(105) == 0.0);
        assert!((at(119) - 1280.0).abs() < 130.0, "{}", at(119));
    }
}
