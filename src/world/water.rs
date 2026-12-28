//! The water of a generated world: the sea and the lakes, as flat pieces
//! that lie at their level round the camera.
//!
//! Nothing of the water is in the land. The land has the beds, and the
//! water's surface is drawn over them (water.wgsl): it shows wherever it
//! is higher than the ground, so a shore is where the two meet, to the
//! pixel, and moves by itself where the ground is dug.
//!
//! The store says for each cell how high its water stands, or that it has
//! none. A cell that has some gives a piece half a cell wider all round:
//! that is as far as its water may reach before the ground rises over it.
//! Near the camera the pieces are of the finest cells, further off of
//! wider ones, as the land is.
//!
//! What is dug near a shore fills by itself, as the pieces go on under
//! the land there: as far as the ground water does. Further off a hole
//! has water if it is joined to such a place by others, under the water's
//! level (`flooded`). It stands as high as where it came from, and that
//! never sinks. Nothing flows: a hole through a slope lets no water out.

use crate::world::atlas::Atlas;
use crate::world::edits::{self, Edit, Shape};
use crate::world::rivers::{Fall, Knot};
use glam::{DVec3, IVec3};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use world_store::tiles::{DRY, TOP};

/// A flat piece of water: its corner of least x and z, how wide it is along each, and how high it lies (cm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub corner: [i64; 2],
    pub wide: [i64; 2],
    pub level: f32,
}

/// A piece of a river's surface between two of its knots, as the graphics card is given it (river_seen.wgsl).
/// Of each end: its place from `Streams::origin` and half its width (cm); the way aside (x, z), how long the
/// water takes to here (s) and its speed (cm/s); how white it is, how much it falls, how much it goes down for each cm.
pub type Segment = [f32; 22];

/// A fall, for its spray: its foot from `Streams::origin`, how high it is, half its width (cm), how much water comes down (m3/s).
pub type Spray = [f32; 6];

/// The rivers round the camera.
#[derive(Default)]
pub struct Streams {
    pub origin: DVec3,
    pub segments: Vec<Segment>,
    pub sprays: Vec<Spray>,
}

/// How far the widest rivers are drawn (m), and the narrowest there is, for each m it is away.
const FURTHEST: f64 = 30_000.0;
const NARROWEST: f32 = 0.0008;

/// How many cells of each width there are from the camera on, and of the widest.
const REACH: i64 = 112;
const REACH_WIDEST: i64 = 340;
/// How many cells long a piece is at the most. (The depth of a triangle that begins under the camera and ends at the horizon is not told well enough to say where the shore is.)
const LONGEST: i64 = 16;
/// The camera may go this many of the finest cells from where the pieces were made round.
const STRAY: i64 = 12;

/// How far from the camera holes are looked at (cm).
const HOLES: i32 = 40_000;
/// How many strips the water in a hole is made of.
const STRIPS: i64 = 12;

/// Is the place `(x, z)` in the piece?
fn inside(p: &Piece, x: f64, z: f64) -> bool {
    let along = |v: f64, k: usize| v >= p.corner[k] as f64 && v < (p.corner[k] + p.wide[k]) as f64;
    along(x, 0) && along(z, 1)
}

/// How wide a hole is where the water stands `level` high, from its middle: at its widest place under that.
fn width(hole: &Edit, level: f64) -> f64 {
    let (size, over) = (hole.size as f64, level - hole.at.y as f64);
    if hole.shape == Shape::Block { return if over > -size { size } else { 0.0 } }
    if over >= 0.0 { size } else { (size * size - over * over).max(0.0).sqrt() }
}

/// The water in the holes dug, beyond where `pieces` have some.
fn flooded(holes: &[Edit], pieces: &[Piece]) -> Vec<Piece> {
    let mut levels: Vec<Option<f32>> = holes.iter().map(|hole| {
        let (at, size) = (hole.at.as_dvec3(), hole.size as f64);
        let over = pieces.iter().filter(|p| {
            // (The place of the piece nearest to the hole's middle.)
            let off = |v: f64, k: usize| (p.corner[k] as f64 - v).max(v - (p.corner[k] + p.wide[k]) as f64).max(0.0);
            p.level as f64 > at.y - size && off(at.x, 0).hypot(off(at.z, 1)) < width(hole, p.level as f64)
        });
        over.map(|p| p.level).reduce(f32::max)
    }).collect();
    // From hole to hole, where two meet under the water's level.
    let mut open: Vec<usize> = (0..holes.len()).filter(|&k| levels[k].is_some()).collect();
    while let Some(k) = open.pop() {
        let Some(level) = levels[k] else { continue };
        let a = &holes[k];
        for (n, b) in holes.iter().enumerate() {
            if levels[n].is_some_and(|l| l >= level) || b.at.y as f32 - b.size >= level {
                continue;
            }
            // (A place in both of them, on the line between their middles.)
            let (from, to) = (a.at.as_dvec3(), b.at.as_dvec3());
            let apart = from.distance(to);
            if apart >= (a.size + b.size) as f64 {
                continue;
            }
            // (How far along the line two balls cross, and how wide the ring is where they do. One within the other: all of the smaller.)
            let (wide, other) = (a.size as f64, b.size as f64);
            let (part, lens) = if apart <= (wide - other).abs() {
                ((wide > other) as u8 as f64, wide.min(other))
            } else {
                let cross = (apart * apart + wide * wide - other * other) / (2.0 * apart);
                (cross / apart, (wide * wide - cross * cross).max(0.0).sqrt())
            };
            if from.lerp(to, part).y - lens < level as f64 {
                levels[n] = Some(level);
                open.push(n);
            }
        }
    }
    let mut out = Vec::new();
    for (hole, level) in holes.iter().zip(levels) {
        let Some(level) = level else { continue };
        let wide = width(hole, level as f64).ceil() as i64;
        let (x, z) = (hole.at.x as i64, hole.at.z as i64);
        let square = |x0: i64, z0: i64, w: i64, h: i64| Piece { corner: [x0, z0], wide: [w, h], level };
        if hole.shape == Shape::Block {
            out.push(square(x - wide, z - wide, 2 * wide, 2 * wide));
            continue;
        }
        let edge = |k: i64| z - wide + 2 * wide * k / STRIPS;
        for k in 0..STRIPS {
            // (As wide as the disc is anywhere in the strip.)
            let near = if edge(k) <= z && edge(k + 1) >= z { 0 } else { (edge(k) - z).abs().min((edge(k + 1) - z).abs()) };
            let half = ((wide * wide - near * near) as f64).sqrt().ceil() as i64;
            if half > 0 && edge(k + 1) > edge(k) {
                out.push(square(x - half, edge(k), 2 * half, edge(k + 1) - edge(k)));
            }
        }
    }
    out
}

/// The holes near a place.
fn holes(eye: DVec3) -> Vec<Edit> {
    let at = eye.as_ivec3();
    let reach = IVec3::new(HOLES, 1_000_000, HOLES);
    edits::reaching(at - reach, at + reach, 1).into_iter().filter(|edit| edit.material.is_none()).collect()
}

/// The pieces round a place (cells of the finest level from the map's south-west corner).
fn pieces(atlas: &Atlas, middle: [i64; 2]) -> Vec<Piece> {
    let finest = atlas.about.finest;
    let mut out = Vec::new();
    // (What the finer cells have, in cells of this level: from where to where.)
    let mut had: Option<[[i64; 2]; 2]> = None;
    for level in finest..=TOP {
        let at = middle.map(|v| v >> (level - finest));
        let reach = if level == TOP { REACH_WIDEST } else { REACH };
        // (Of whole cells of the next level.)
        let first = at.map(|v| (v - reach).div_euclid(2) * 2);
        let side = 2 * reach as usize;
        let water = atlas.water_cells(level, first, side);
        let hole = |east: i64, north: i64| had.is_some_and(|[lo, hi]| east >= lo[0] && east < hi[0] && north >= lo[1] && north < hi[1]);
        let mut open: Vec<(i64, i64, i32, i64)> = Vec::new();
        let close = |out: &mut Vec<Piece>, (from, to, high, since): (i64, i64, i32, i64), until: i64| {
            out.push(atlas.piece_of_water(level, [from, since], [to, until], high));
        };
        for j in 0..=side as i64 {
            let north = first[1] + j;
            let mut runs: Vec<(i64, i64, i32)> = Vec::new();
            for i in 0..if j == side as i64 { 0 } else { side as i64 } {
                let east = first[0] + i;
                let high = water[(j as usize) * side + i as usize];
                if high == DRY || hole(east, north) {
                    continue;
                }
                match runs.last_mut() {
                    Some((from, to, h)) if *to == east && *h == high && east - *from < LONGEST => *to = east + 1,
                    _ => runs.push((east, east + 1, high)),
                }
            }
            // A run just as the one before it goes on; the others end there.
            let mut next = Vec::with_capacity(runs.len());
            for (from, to, high) in runs {
                let same = open.iter().position(|o| (o.0, o.1, o.2) == (from, to, high) && north - o.3 < LONGEST);
                next.push((from, to, high, same.map_or(north, |k| open.swap_remove(k).3)));
            }
            open.drain(..).for_each(|o| close(&mut out, o, north));
            open = next;
        }
        let end = first.map(|v| v + side as i64);
        had = Some([first.map(|v| v / 2), end.map(|v| v / 2)]);
    }
    out
}

/// The rivers round a place.
fn streams(atlas: &Atlas, eye: DVec3) -> Streams {
    let origin = eye.round();
    let mut out = Streams { origin, ..Streams::default() };
    let middle = atlas.on_map(eye.x as i64, eye.z as i64);
    let Some(rivers) = atlas.rivers(middle.map(|v| v - FURTHEST), middle.map(|v| v + FURTHEST)) else { return out };
    for tile in rivers.tiles() {
        let here = [0, 1].map(|a| (middle[a] - tile.corner[a]) as f32);
        let away = |at: [f32; 2]| (at[0] - here[0]).hypot(at[1] - here[1]);
        let place = |at: [f32; 2], level: f32| {
            let p = atlas.place([0, 1].map(|a| tile.corner[a] + at[a] as f64)) - origin;
            [p.x as f32, (atlas.level(level) as f64 - origin.y) as f32, p.z as f32]
        };
        for run in &tile.runs {
            let shown = |k: &Knot| 2.0 * k.half > NARROWEST * (away(k.at) - 300.0);
            // (Far off, only every so many of them.)
            let mut kept: Vec<&Knot> = Vec::new();
            for (n, k) in run.sheet.iter().enumerate() {
                if let Some(last) = kept.last() && n + 1 < run.sheet.len() {
                    let fine = 0.004 * away(k.at);
                    if (k.at[0] - last.at[0]).hypot(k.at[1] - last.at[1]) < fine && last.level - k.level < 0.4 * fine {
                        continue;
                    }
                }
                kept.push(k);
            }
            let way = |a: &Knot, b: &Knot| {
                let to = [b.at[0] - a.at[0], b.at[1] - a.at[1]];
                let long = to[0].hypot(to[1]).max(0.01);
                (to.map(|v| v / long), (b.level - a.level) / long)
            };
            let ways: Vec<_> = kept.windows(2).map(|p| way(p[0], p[1])).collect();
            // (Of a knot: between its two sides, the way aside and the slope.)
            let turned = |k: usize| {
                let (a, b) = (ways[k.saturating_sub(1)], ways[k.min(ways.len() - 1)]);
                let sum = [a.0[0] + b.0[0], a.0[1] + b.0[1]];
                let long = sum[0].hypot(sum[1]).max(0.2);
                // (x and z go the other way than east and north.)
                ([-sum[1] / long, sum[0] / long].map(|v| -v), (0.5 * (a.1 + b.1)).clamp(-8.0, 0.0))
            };
            for (n, pair) in kept.windows(2).enumerate() {
                if !pair.iter().any(|k| shown(k)) {
                    continue;
                }
                let turns = (pair[0].time / crate::world::rivers::TURN).floor() * crate::world::rivers::TURN;
                let mut segment = [0.0; 22];
                for (e, k) in pair.iter().enumerate() {
                    let ([x, y, z], (aside, down)) = (place(k.at, k.level), turned(n + e));
                    let told = [x, y, z, k.half * 100.0, aside[0], aside[1], k.time - turns, k.speed * 100.0, k.foam, k.falls, down];
                    segment[e * 11..e * 11 + 11].copy_from_slice(&told);
                }
                out.segments.push(segment);
            }
        }
        for Fall { at, level, height, half, flow } in tile.falls.iter().filter(|f| f.height > 0.004 * away(f.at)) {
            let [x, y, z] = place(*at, *level);
            out.sprays.push([x, y, z, height * 100.0, half * 100.0, *flow]);
        }
    }
    // (The furthest first: spray lies over spray.)
    out.sprays.sort_by(|a, b| (b[0].hypot(b[2])).total_cmp(&a[0].hypot(a[2])));
    out
}

/// The pieces round the camera, made again on a thread as it goes on.
#[derive(Default)]
pub struct Water {
    pub pieces: Arc<Vec<Piece>>,
    pub streams: Arc<Streams>,
    /// Round where they were made.
    middle: Option<[i64; 2]>,
    /// Something was dug since.
    dug: bool,
    coming: Option<([i64; 2], Receiver<(Vec<Piece>, Streams)>)>,
}

impl Water {
    /// How high the water stands at a place, where there is any over the ground or would be were it dug.
    pub fn level_at(&self, x: f64, z: f64) -> Option<f64> {
        let lake = self.pieces.iter().filter(|p| inside(p, x, z)).map(|p| p.level as f64).reduce(f64::max);
        let river = crate::world::atlas::there().and_then(|atlas| atlas.river_at(x, z)).map(|(level, _)| level);
        lake.into_iter().chain(river).reduce(f64::max)
    }

    /// A hole has been dug.
    pub fn dug(&mut self) {
        self.dug = true;
    }

    /// Sees to it that there are pieces round `eye`. At the first call it waits for them.
    pub fn follow(&mut self, atlas: &'static Atlas, eye: DVec3) {
        if let Some((middle, made)) = &self.coming
            && let Ok((pieces, streams)) = made.try_recv()
        {
            self.streams = Arc::new(streams);
            (self.pieces, self.middle, self.coming) = (Arc::new(pieces), Some(*middle), None);
        }
        let now = atlas.cell_of(eye);
        let near = self.middle.is_some_and(|m| (0..2).all(|a| (m[a] - now[a]).abs() <= STRAY));
        if near && !self.dug || self.coming.is_some() {
            return;
        }
        self.dug = false;
        let all = move || {
            let mut all = pieces(atlas, now);
            let more = flooded(&holes(eye), &all);
            all.extend(more);
            (all, streams(atlas, eye))
        };
        if self.middle.is_none() {
            let (pieces, streams) = all();
            self.streams = Arc::new(streams);
            (self.pieces, self.middle) = (Arc::new(pieces), Some(now));
            return;
        }
        let (tell, made) = channel();
        std::thread::spawn(move || tell.send(all()));
        self.coming = Some((now, made));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(x: i32, y: i32, size: f32) -> Edit {
        Edit { at: IVec3::new(x, y, 0), size, shape: Shape::Ball, material: None }
    }

    /// A lake 100 cm high that ends at x = 0, and holes in the land beyond.
    #[test]
    fn water_goes_from_hole_to_hole_under_its_level() {
        let lake = [Piece { corner: [-1000, -500], wide: [1000, 1000], level: 100.0 }];
        let wet = |holes: &[Edit], x: f64| flooded(holes, &lake).iter().any(|p| inside(p, x, 0.0) && p.level == 100.0);
        let row = [hole(50, 60, 100.0), hole(200, 60, 100.0), hole(350, 60, 100.0)];
        assert!(wet(&row, 350.0), "along a ditch");
        assert!(!wet(&[row[0], row[2]], 350.0), "not through the ground");
        assert!(!wet(&[row[0], hole(180, 290, 160.0)], 180.0), "not up over its level");
        // (Two that meet above the water only.)
        assert!(!wet(&[hole(50, 250, 170.0), hole(330, 250, 170.0)], 330.0));
    }
}
