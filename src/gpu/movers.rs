//! What moves, for the rays: its triangles, in a tree of boxes.
//!
//! The rays go through the land's octrees, which stay where they are.
//! What moves is a mesh and in none of them, so the rays are sent
//! through its triangles: a ray is turned into its frame and goes
//! through it there (`through_movers` in shaders/rays.wgsl). Its solid
//! triangles stop the sun, and those that close in foliage dim the sun
//! and the sky by how far the ray goes between them; on itself and on
//! all else.
//!
//! The pieces of cut trees on their way down (falling.rs) are the first.

use crate::trees::bake;
use crate::trees::Skeleton;
use glam::Vec3;
use std::sync::Arc;

/// How many numbers a box is told in, and a triangle.
pub const BOX: usize = 8;
pub const TRIANGLE: usize = 9;
/// The most triangles in a box that is not divided further.
const FEW: usize = 4;
/// How many places a box may be divided at are weighed, each way.
const BINS: usize = 12;

/// A mesh for the rays.
pub struct RayMesh {
    /// The foliage it closes in; 0: it stops the rays.
    pub leaf: u8,
    /// How many boxes there are.
    pub boxes: u32,
    /// The boxes, each before those within it: its lowest corner, the
    /// number of the box to go to if the ray misses it, its highest
    /// corner, and 0, or its first triangle * 16 + how many it has.
    /// (So a ray goes through them in order, with nothing to remember.)
    /// Then the triangles, their three corners each.
    pub words: Vec<u32>,
}

/// A box round what it is given.
#[derive(Clone, Copy)]
struct Bounds(Vec3, Vec3);

impl Bounds {
    const NONE: Bounds = Bounds(Vec3::INFINITY, Vec3::NEG_INFINITY);

    fn with(self, other: Bounds) -> Bounds {
        Bounds(self.0.min(other.0), self.1.max(other.1))
    }

    /// Half its surface: how likely a ray is to meet it.
    fn surface(self) -> f32 {
        let d = (self.1 - self.0).max(Vec3::ZERO);
        d.x * d.y + d.y * d.z + d.z * d.x
    }
}

impl RayMesh {
    /// Of these triangles; none if there are none.
    pub fn new(leaf: u8, pos: &[Vec3], tris: &[[u32; 3]]) -> Option<RayMesh> {
        let mut all: Vec<([Vec3; 3], Bounds)> = tris.iter().map(|t| t.map(|v| pos[v as usize])).map(|t| (t, Bounds(t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2])))).collect();
        if all.is_empty() {
            return None;
        }
        let mut words = Vec::new();
        divide(&mut all, 0, &mut words);
        let boxes = (words.len() / BOX) as u32;
        words.extend(all.iter().flat_map(|(t, _)| t.iter().flat_map(|v| v.to_array())).map(f32::to_bits));
        Some(RayMesh { leaf, boxes, words })
    }
}

/// Adds the box of these triangles, the first of them the `first` of all, and the boxes within it, putting the triangles in order.
fn divide(tris: &mut [([Vec3; 3], Bounds)], first: usize, words: &mut Vec<u32>) {
    let round = tris.iter().fold(Bounds::NONE, |b, t| b.with(t.1));
    let at = words.len();
    let [lo, hi] = [round.0, round.1].map(|v| v.to_array().map(f32::to_bits));
    words.extend([lo[0], lo[1], lo[2], 0, hi[0], hi[1], hi[2], 0]);
    if tris.len() <= FEW {
        words[at + 7] = (first * 16 + tris.len()) as u32;
    } else {
        let middle = |t: &([Vec3; 3], Bounds)| (t.1.0 + t.1.1) * 0.5;
        let middles = tris.iter().fold(Bounds::NONE, |b, t| b.with(Bounds(middle(t), middle(t))));
        let span = middles.1 - middles.0;
        // Where the two halves' surfaces, each by its triangles, come to least.
        let mut best = (f32::INFINITY, 0, 0);
        for axis in (0..3).filter(|&axis| span[axis] > 0.0) {
            let mut bins = [(Bounds::NONE, 0usize); BINS];
            for t in tris.iter() {
                let bin = &mut bins[bin(middle(t)[axis], middles.0[axis], span[axis])];
                *bin = (bin.0.with(t.1), bin.1 + 1);
            }
            let sum = |bins: &[(Bounds, usize)]| {
                let (b, n) = bins.iter().fold((Bounds::NONE, 0), |sum, bin| (sum.0.with(bin.0), sum.1 + bin.1));
                if n == 0 { f32::INFINITY } else { b.surface() * n as f32 }
            };
            for cut in 1..BINS {
                let cost = sum(&bins[..cut]) + sum(&bins[cut..]);
                if cost < best.0 {
                    best = (cost, axis, cut);
                }
            }
        }
        let (cost, axis, cut) = best;
        let mut half = tris.len() / 2;
        if cost.is_finite() {
            half = 0;
            for i in 0..tris.len() {
                if bin(middle(&tris[i])[axis], middles.0[axis], span[axis]) < cut {
                    tris.swap(i, half);
                    half += 1;
                }
            }
        }
        let (one, other) = tris.split_at_mut(half);
        divide(one, first, words);
        divide(other, first + half, words);
    }
    words[at + 3] = (words.len() / BOX) as u32;
}

fn bin(at: f32, lowest: f32, span: f32) -> usize {
    (((at - lowest) / span * BINS as f32) as usize).min(BINS - 1)
}

/// A tree's, or a piece's, from its foot, as it grew: its wood, and its
/// masses of foliage.
pub fn of_tree(tree: &Arc<Skeleton>) -> Vec<RayMesh> {
    let ((wood, wood_tris), (masses, masses_tris)) = bake::for_rays(tree);
    [RayMesh::new(0, &wood, &wood_tris), RayMesh::new(tree.leaf, &masses, &masses_tris)].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trees;

    /// What a ray meets: each triangle's distance, and whether it goes in there. Through the boxes, as the shader goes, or through every triangle.
    fn met(shape: &RayMesh, from: Vec3, way: Vec3, boxed: bool) -> Vec<(f32, bool)> {
        let f = |i: usize| f32::from_bits(shape.words[i]);
        let v = |i: usize| Vec3::new(f(i), f(i + 1), f(i + 2));
        let (mut out, mut i) = (Vec::new(), 0);
        while i < shape.boxes as usize {
            let at = i * BOX;
            let (one, other) = ((v(at) - from) / way, (v(at + 4) - from) / way);
            let (comes, goes) = (one.min(other).max_element(), one.max(other).min_element());
            if boxed && comes.max(0.0) > goes {
                i = shape.words[at + 3] as usize;
                continue;
            }
            let few = shape.words[at + 7];
            for k in 0..(few & 15) {
                let t = shape.boxes as usize * BOX + ((few >> 4) + k) as usize * TRIANGLE;
                let (a, ab, ac) = (v(t), v(t + 3) - v(t), v(t + 6) - v(t));
                let p = way.cross(ac);
                let det = ab.dot(p);
                let s = from - a;
                let (q, u) = (s.cross(ab), s.dot(p) / det);
                let (w, far) = (way.dot(q) / det, ac.dot(q) / det);
                if det != 0.0 && u >= 0.0 && w >= 0.0 && u + w <= 1.0 && far > 0.0 {
                    out.push((far, det > 0.0));
                }
            }
            i += 1;
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// A ray meets the same through the boxes as without them; and goes into a tree's foliage before it comes out, as often as it comes out.
    #[test]
    fn the_boxes_leave_nothing_out_and_foliage_is_closed() {
        let shapes = of_tree(&Arc::new(trees::grow(trees::Species::Birch, 1, trees::STAGES[1])));
        assert_eq!(shapes.len(), 2);
        let (mut met_any, mut astray) = (0, 0);
        for n in 0..300 {
            let (a, b) = (n as f32 * 2.399963, n as f32 / 300.0);
            let from = Vec3::new(a.cos(), 0.0, a.sin()) * 3000.0 + Vec3::Y * 2000.0 * b;
            let to = Vec3::new((a * 3.7).sin() * 100.0, 200.0 + 500.0 * b, (a * 5.3).cos() * 100.0);
            for shape in &shapes {
                let all = met(shape, from, (to - from).normalize(), false);
                assert_eq!(met(shape, from, (to - from).normalize(), true), all);
                met_any += !all.is_empty() as u32;
                // (The wood's tubes may be open at an end.)
                let closed = shape.leaf == 0 || all.iter().filter(|m| m.1).count() * 2 == all.len();
                astray += (!closed || all.first().is_some_and(|m| !m.1)) as u32;
            }
        }
        assert!(met_any > 100, "{met_any}");
        // (A ray through the very edge of two triangles may meet both.)
        assert!(astray <= 2, "{astray}");
    }
}
