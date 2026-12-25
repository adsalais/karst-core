//! The wood of a chunk's trees: how far each of its points is from it, by
//! blocks of points, only near wood.

use super::*;
use crate::trees::Stick;
use crate::world::octree::{POINTS, at};
use glam::Vec3;

/// How far out of its surface each stick's distance counts, in a ring
/// with cells `s` cm wide. Where two sticks join, the wood swells out of
/// both by up to a quarter of the later one's `blend`, where they are
/// less than `blend` apart: so it counts as far as `FILLET` times the
/// largest blend of the sticks near it, itself included. (Each was
/// dropped two cells out of its own surface, and the hollow of a join
/// was cut off there: a cliff in the wood where a root leaves the trunk,
/// in terraces as large as the cells close up, and not in the same place
/// from ring to ring, which the hand-over showed as a stipple of the two.)
pub(super) fn known(sticks: &[Stick], s: f32) -> Vec<f32> {
    let bounds = |w: &Stick, out: f32| (w.a.min(w.b) - (w.ra + 2.0 * s + out), w.a.max(w.b) + (w.ra + 2.0 * s + out));
    sticks
        .iter()
        .map(|w| {
            sticks.iter().fold(FILLET * w.blend, |known, other| {
                let out = FILLET * other.blend;
                let ((lo, hi), (other_lo, other_hi)) = (bounds(w, out), bounds(other, out));
                if out > known && lo.cmple(other_hi).all() && other_lo.cmple(hi).all() { out } else { known }
            })
        })
        .collect()
}

/// How far each lattice point of the chunk at `origin` is from the wood
/// (cm, negative inside) and which way the wood runs there; `f32::MAX`
/// where it is further than counts (two cells, or anything more), and
/// nothing if no stick comes near.
/// Each stick is run into those before it where they meet
/// (`Stick::blend`): a limb leaves its trunk, and a root the foot, by a
/// rounded hollow, not a crease.
///
/// What comes back is kept by blocks of `BLOCK` points each way, and
/// only for the blocks near wood: each with its first and last point,
/// and for its points (x first, then z, then y, `BLOCK` to a row
/// whatever the block holds) how far the wood is and which way it runs.
/// (As one array for the whole chunk it was 2.2 MB to fill and to read
/// again for a twig, and the threads of a load wait for memory more
/// than for arithmetic.)
pub(super) fn wood(sticks: &[Stick], known: &[f32], origin: Vec3, s: f32) -> Vec<WoodBlock> {
    let sleeve = 2.0 * s;
    // The sticks whose boxes come into the chunk.
    let boxed: Vec<(&Stick, f32, Vec3, Vec3)> = sticks
        .iter()
        .zip(known)
        .filter_map(|(w, &known)| {
            let out = w.ra + known + sleeve;
            let lo = ((w.a.min(w.b) - out - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((w.a.max(w.b) + out - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            (!hi.cmplt(lo).any()).then_some((w, known, lo, hi))
        })
        .collect();
    if boxed.is_empty() {
        return Vec::new();
    }
    // Most of a stick's box is air that nothing is written in: a point
    // counts only if it ends up less than `sleeve` from the wood, and
    // each stick that joins takes at most a quarter of its blend off the
    // nearest (a fir's whorl is many at one place). So the chunk is gone
    // over in blocks of `BLOCK` points first, by their middles, with the
    // block's half width and the sticks' taper allowed for (`reach`):
    // - a block further from every stick than that is left out;
    // - a block deep in one stick, three cells and more at every point,
    //   is wood through and through: no cell there has a surface, and it
    //   is filled without being measured;
    // - in the others, a stick further off than the nearest by more than
    //   the largest blend there neither is the wood there nor joins it,
    //   and is left out of that block.
    // What is written is the same wherever it is less than `sleeve`.
    // (Every point of every box was worked out for every stick: 19.3 s
    // of the threads' time for the oak's foot from 1.6 m, 10.0 s so.)
    let blocks = POINTS.div_ceil(BLOCK);
    let reach = BLOCK as f32 * 0.5 * s * 3.0f32.sqrt() * 1.5;
    let mut wood: Vec<WoodBlock> = Vec::new();
    let within = |[x, y, z]: [usize; 3], first: [usize; 3]| x - first[0] + BLOCK * (z - first[2] + BLOCK * (y - first[1]));
    let mut here: Vec<(usize, f32)> = Vec::new();
    for i in 0..blocks * blocks * blocks {
        let first = [i % blocks, i / (blocks * blocks), i / blocks % blocks].map(|b| b * BLOCK);
        let last = first.map(|f| (f + BLOCK - 1).min(POINTS - 1));
        let (from, to) = (Vec3::from_array(first.map(|f| f as f32)), Vec3::from_array(last.map(|f| f as f32)));
        let middle = origin + (from + BLOCK as f32 * 0.5) * s;
        let (mut nearest, mut most, mut joins, mut bark) = (f32::MAX, 0.0f32, 0.0f32, (0, 0));
        here.clear();
        for (k, &(w, _, lo, hi)) in boxed.iter().enumerate() {
            if from.cmple(hi).all() && to.cmpge(lo).all() {
                let d = w.distance(middle);
                if d < nearest {
                    (nearest, bark) = (d, (w.bark, w.axis));
                }
                most = most.max(w.blend);
                joins += 0.25 * w.blend;
                here.push((k, d));
            }
        }
        let deep = nearest + reach < -3.0 * s;
        if !deep && nearest - reach - joins >= sleeve {
            continue;
        }
        if deep {
            wood.push((first, last, vec![(-3.0 * s, bark); BLOCK * BLOCK * BLOCK]));
            continue;
        }
        let mut block = vec![(f32::MAX, (0, 0)); BLOCK * BLOCK * BLOCK];
        for &(k, d) in here.iter().filter(|(_, d)| d - reach <= nearest + reach + most) {
            let (w, known, lo, hi) = boxed[k];
            if d - reach >= sleeve + known {
                continue;
            }
            let (lo, hi) = (lo.max(from), hi.min(to));
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = w.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        let (was, bark) = block[within([x, y, z], first)];
                        if d < sleeve + known && d < was + w.blend {
                            // (Where the two are less than `blend` apart, less far than either.)
                            let near = if w.blend > 0.0 { (w.blend - (d - was).abs()).max(0.0) / w.blend } else { 0.0 };
                            block[within([x, y, z], first)] = (d.min(was) - near * near * w.blend * 0.25, if d < was { (w.bark, w.axis) } else { bark });
                        }
                    }
                }
            }
        }
        wood.push((first, last, block));
    }
    wood
}

/// A block of a chunk's points near wood: see `wood`.
pub(super) type WoodBlock = ([usize; 3], [usize; 3], Vec<(f32, (u8, u8))>);
const BLOCK: usize = 8;

/// The points of the blocks, each with its place in the chunk's lattice.
pub(super) fn points(wood: &[WoodBlock]) -> impl Iterator<Item = (usize, (f32, (u8, u8)))> + '_ {
    wood.iter().flat_map(|(first, last, block)| {
        (first[1]..=last[1]).flat_map(move |y| (first[2]..=last[2]).flat_map(move |z| (first[0]..=last[0]).map(move |x| (at(x, y, z), block[x - first[0] + BLOCK * (z - first[2] + BLOCK * (y - first[1]))]))))
    })
}
