//! A tree's wood as tubes round its limbs, and what a saw has cut of it as
//! a surface.

use super::*;
use crate::trees::{self, Skeleton};
use crate::world::rings;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::sync::Arc;

/// A vertex of the wood's tubes (`VWood` in mesh.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct WoodVertex {
    /// On the part's axis, from the tree's foot (cm).
    pub pos: [f32; 3],
    /// The way out from the axis, and the material.
    pub normal: [i8; 4],
    /// The way the wood runs (`trees::axis_code`).
    pub extra: [u8; 4],
    /// How thick the part is there (its radius, cm).
    pub radius: f32,
}

/// The wood above the ground, and its limbs: each the run of parts
/// that go on one from another, as far as they are `least` thick (the
/// radius, cm).
pub(super) fn limbs(tree: &Skeleton, least: f32) -> (Vec<trees::Stick>, Vec<Vec<usize>>) {
    let sticks = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None);
    // (The parts the sticks are of, in their order, and which stick each part is.)
    let parts: Vec<usize> = (0..tree.parts.len()).filter(|&i| tree.parts[i].order != trees::ROOT).collect();
    let mut stick_of = vec![usize::MAX; tree.parts.len()];
    parts.iter().enumerate().for_each(|(n, &i)| stick_of[i] = n);
    // The part that goes on from each: one of its order that starts where it ends.
    let mut next = vec![usize::MAX; sticks.len()];
    let mut goes_on = vec![false; sticks.len()];
    for (n, &i) in parts.iter().enumerate() {
        let part = &tree.parts[i];
        let Some(before) = part.parent.map(|p| p as usize).filter(|&p| stick_of[p] != usize::MAX) else { continue };
        let from = &tree.parts[before];
        if from.order == part.order && next[stick_of[before]] == usize::MAX && (from.b - part.a).length() < 0.05 * part.ra.max(0.5) {
            next[stick_of[before]] = n;
            goes_on[n] = true;
        }
    }
    let runs = (0..sticks.len()).filter(|&n| !goes_on[n]).map(|start| std::iter::successors(Some(start), |&n| Some(next[n]).filter(|&n| n != usize::MAX)).take_while(|&n| sticks[n].ra >= least).collect::<Vec<_>>());
    let runs = runs.filter(|run| !run.is_empty()).collect();
    (sticks, runs)
}

/// The wood's tubes for level `l`.
///
/// A limb is a run of short straight parts, each on from the last. A
/// level draws a run in as few tubes as stay within `WOOD_OFF` pixels
/// of it where the level is nearest: the parts between are left out, the
/// straight line from one kept end to the next standing for them
/// (Douglas and Peucker's way with a line). And the limb's far end is
/// closed only where that end is some pixels wide. (A tube for every
/// part, each closed: a full grown oak 300 m off was 3030 triangles
/// of wood, most of it in its crown.)
///
/// The tubes of a run are one skin: where one goes on from another
/// the two have one ring of vertices between them, square to the
/// middle of their two ways. Each had its own two rings at first, and
/// where a limb bent the two stood open on the outside of the bend, a
/// slit with the sky in it, for all that each tube's end was closed
/// by a point. (A ring so placed is a little nearer the limb's line
/// than the limb is thick, by the bend's outside: 99 bends in 100 are
/// under 43 degrees, 7 % there.)
pub(super) fn tubes(tree: &Skeleton, l: usize) -> (Vec<WoodVertex>, Vec<u32>) {
    let (mut verts, mut idx) = (Vec::new(), Vec::new());
    let px = pixel_near(l);
    // (Gone wherever this level is drawn, and a little nearer: a level is kept a little past where it hands over, forest.rs.)
    let least = if l > 1 { WOOD_GONE.0 * px * 0.85 } else { 0.0 };
    let (sticks, mut limbs) = limbs(tree, least);
    if l <= CARVED_TO && sticks.iter().any(|w| w.cut.is_some()) {
        // (Without the parts something was cut off, `carved`: a limb is what is left of it on either side.)
        limbs = limbs.iter().flat_map(|run| run.split(|&n| sticks[n].cut.is_some())).filter(|run| !run.is_empty()).map(|run| run.to_vec()).collect();
    }
    // A run's skin: a ring round each of its ends, `(where, which way the limb goes there, how thick it is, the stick that starts there)`,
    // and the triangles from each ring to the next.
    let mut skin = |ends: &[(Vec3, Vec3, f32, &trees::Stick)]| {
        // Each end thins away by its own radius: a limb goes from its
        // tip inward as it gets further, the same whichever level draws
        // it. By the radius at the tube's start for both, a level that
        // drew three parts as one tube kept the last two where the level
        // before it had let them go: a bough's end came and went where
        // one level handed over to the next.
        let vertex = |p: Vec3, out: Vec3, r: f32, w: &trees::Stick| {
            let n = (out * 127.0).round();
            WoodVertex { pos: p.to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, w.bark as i8], extra: [w.axis, 0, 0, 0], radius: r }
        };
        let way = ends[0].1;
        let mut aside = way.cross(if way.y.abs() < 0.9 { Vec3::Y } else { Vec3::X }).normalize();
        // (The ring before: its first vertex, and how many it has.)
        let mut before: Option<(u32, u32)> = None;
        for &(p, way, r, w) in ends {
            // (Each ring begins on the side the one before it does, the limb not twisted between them.)
            aside = (aside - way * aside.dot(way)).normalize_or(way.any_orthonormal_vector());
            let up = way.cross(aside);
            // (A side some three pixels wide where it is nearest; and the middle of none further inside the wood than 0.4
            // of a cell. The ray to the sun starts 0.55 of a cell off the side, `ray_start`, and goes through the octrees,
            // where the limb is round: it must not start in the limb's own wood.)
            let round = std::f32::consts::PI / (0.8 * rings::cell(l) as f32 / r).sqrt();
            let sides = ((std::f32::consts::TAU * r.max(WOOD_LEAST * px) / px / 3.0).ceil() as u32).clamp(3, 16).max(round.ceil() as u32);
            let first = verts.len() as u32;
            for k in 0..sides {
                let turn = k as f32 / sides as f32 * std::f32::consts::TAU;
                verts.push(vertex(p, aside * turn.cos() + up * turn.sin(), r, w));
            }
            if let Some((from, count)) = before {
                // Round the two rings together, whichever has its next vertex sooner. (Each triangle's first vertex is
                // of the ring before: the way its bark runs is that vertex's, and so the tube's own.)
                let (mut i, mut j) = (0, 0);
                while i < count || j < sides {
                    if j == sides || i < count && (i + 1) * sides <= (j + 1) * count {
                        idx.extend([from + i, from + (i + 1) % count, first + j % sides]);
                        i += 1;
                    } else {
                        idx.extend([from + i % count, first + (j + 1) % sides, first + j]);
                        j += 1;
                    }
                }
            }
            before = Some((first, sides));
        }
        // (The far end is closed by a point. The start is in the wood it grows from.)
        let (&(p, way, r, w), (from, count)) = (ends.last().unwrap(), before.unwrap());
        if r.max(WOOD_LEAST * px) > 1.5 * px {
            let point = verts.len() as u32;
            verts.push(vertex(p, way, r, w));
            idx.extend((0..count).flat_map(|k| [from + k, from + (k + 1) % count, point]));
        }
    };
    for run in limbs {
        // (Its ends: where each part starts, and where the last ends.)
        let ends: Vec<Vec3> = run.iter().map(|&n| sticks[n].a).chain([sticks[*run.last().unwrap()].b]).collect();
        let mut kept = vec![false; ends.len()];
        (kept[0], kept[ends.len() - 1]) = (true, true);
        let mut todo = vec![(0, ends.len() - 1)];
        while let Some((from, to)) = todo.pop() {
            let line = ends[to] - ends[from];
            let off = |k: usize| {
                let t = if line.length_squared() > 0.0 { ((ends[k] - ends[from]).dot(line) / line.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                (ends[k] - ends[from] - line * t).length()
            };
            let Some(furthest) = (from + 1..to).max_by(|&a, &b| off(a).total_cmp(&off(b))) else { continue };
            if off(furthest) > WOOD_OFF * px {
                kept[furthest] = true;
                todo.extend([(from, furthest), (furthest, to)]);
            }
        }
        let kept: Vec<usize> = (0..ends.len()).filter(|&k| kept[k]).collect();
        // (Where two parts meet that are not as thick, as the thicker: what grows from there starts in the wood.)
        let way = |k: usize| (ends[kept[k + 1]] - ends[kept[k]]).normalize_or(Vec3::Y);
        let last = kept.len() - 1;
        let rings: Vec<_> = (0..=last)
            .map(|k| {
                let (before, after) = (run.get(kept[k].wrapping_sub(1)).map(|&n| &sticks[n]), run.get(kept[k]).map(|&n| &sticks[n]));
                let along = if k == 0 { way(0) } else if k == last { way(k - 1) } else { (way(k - 1) + way(k)).normalize_or(way(k)) };
                (ends[kept[k]], along, before.map_or(0.0, |w| w.rb).max(after.map_or(0.0, |w| w.ra)), after.or(before).unwrap())
            })
            .collect();
        skin(&rings);
    }
    (verts, idx)
}

/// The levels in which a cut is drawn as it is (cells of 2 to 8 cm); further off the wood is whole tubes.
const CARVED_TO: usize = 3;
/// See `carved`.
const CARVED_ERROR: f32 = 0.1;

/// The wood of the parts of a tree that something was cut off
/// (`Skeleton::cut_parts`), as it is left: a tube has no holes. Told
/// as the tubes are, each vertex as a place `UNDER` it and how far out
/// of that it is. `simpler`: with fewer triangles, no further from
/// that than `CARVED_ERROR` of a cell.
fn carved(tree: &Skeleton, l: usize, simpler: bool) -> (Vec<WoodVertex>, Vec<u32>) {
    const UNDER: f32 = 20.0;
    let Some(cut) = tree.cut_parts().map(Arc::new) else { return Default::default() };
    let ((lo, hi), out) = (crate::trees::felled::reach(&cut), 2.0 * rings::cell(l) as f32);
    let surface = surface(&cut, l, lo - out, hi + out, true);
    let (kept, idx) = if simpler {
        let mut simpler = Simpler::new(&surface);
        simpler.to((CARVED_ERROR * rings::cell(l) as f32) as f64);
        simpler.left()
    } else {
        ((0..surface.pos.len() as u32).collect(), surface.tris.iter().flatten().copied().collect())
    };
    let verts = kept.iter().map(|&v| (surface.pos[v as usize], surface.normal[v as usize], surface.of[v as usize])).map(|(p, n, (bark, axis))| {
        let n = (n * 127.0).round();
        WoodVertex { pos: (p - n.normalize_or(Vec3::Y) * UNDER).to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, bark as i8], extra: [axis, 0, 0, 0], radius: UNDER }
    }).collect();
    (verts, idx)
}

/// Of one of the levels before the masses of foliage, what is kept of a
/// tree that was cut: its wood, with what was cut made simpler
/// (`carved`). (Its leaf cards are quick to make: `with_cards`.)
pub fn near_wood(tree: &Skeleton, l: usize) -> Meshes {
    Meshes { wood: wood_of(tree, l, true), cards: Default::default(), mass: Default::default() }
}

/// A level's wood: its tubes, and what a cut left of the parts it went into.
pub(super) fn wood_of(tree: &Skeleton, l: usize, simpler: bool) -> (Vec<WoodVertex>, Vec<u32>) {
    let mut wood = tubes(tree, l);
    if l <= CARVED_TO {
        let (verts, idx) = carved(tree, l, simpler);
        let first = wood.0.len() as u32;
        wood.0.extend(verts);
        wood.1.extend(idx.into_iter().map(|i| first + i));
    }
    wood
}
