//! The land written into the chunks' octrees: where terrain.rs says the
//! ground and the boulders are, as distances from their surface at the
//! corners of the cells.

use crate::octree::{self, POINTS, UNIT, Voxels, at};
use crate::rings::{self, CHUNK};
use crate::terrain::{self, Boulder};
use crate::trees::{self, Skeleton, Stick};
use std::sync::Arc;

use glam::Vec3;

/// The ground at a lattice point.
struct Ground {
    height: f32,
    /// Which way its surface faces.
    normal: Vec3,
}

/// The land in one column of chunks of ring `l`.
pub struct Column {
    l: usize,
    cx: i32,
    cz: i32,
    /// At every lattice point of a chunk seen from above, x first.
    ground: Vec<Ground>,
    boulders: Vec<Boulder>,
    /// The wood of the trees that reach into it.
    sticks: Vec<Stick>,
    /// The tree whose foliage reaches into it, and where its foot is.
    foliage: Option<(Arc<Skeleton>, Vec3)>,
    /// The leaf cards whose feet are in it, as its ring draws them.
    cards: Vec<trees::Card>,
    /// The lowest and highest the surface gets in it (cm).
    low: f32,
    high: f32,
}

impl Column {
    pub fn new(l: usize, cx: i32, cz: i32) -> Column {
        let s = rings::cell(l);
        let (x0, z0) = (cx * CHUNK * s, cz * CHUNK * s);
        // (The heights one point further out all round, for the slopes at the edge.)
        let wide = POINTS + 2;
        let heights: Vec<f32> = (0..wide * wide).map(|i| terrain::height(x0 + ((i % wide) as i32 - 1) * s, z0 + ((i / wide) as i32 - 1) * s)).collect();
        let ground: Vec<Ground> = (0..POINTS * POINTS)
            .map(|i| {
                let h = |dx: usize, dz: usize| heights[i % POINTS + dx + wide * (i / POINTS + dz)];
                Ground { height: h(1, 1), normal: Vec3::new(h(0, 1) - h(2, 1), 2.0 * s as f32, h(1, 0) - h(1, 2)).normalize() }
            })
            .collect();
        let far = POINTS as i32 * s;
        let mut boulders = terrain::boulders((x0, z0), (x0 + far, z0 + far), s as f32);
        if terrain::CLUTTER.load(std::sync::atomic::Ordering::Relaxed) {
            boulders.extend(terrain::clutter((x0, z0), (x0 + far, z0 + far), s as f32));
        }
        // The trees: the viewer's only, for now, at the world's origin on its floor. Each ring writes what its cells can show of it.
        let (mut sticks, mut foliage, mut cards) = (Vec::new(), None, Vec::new());
        if let Some(tree) = crate::trees::shown() {
            let foot = Vec3::new(0.0, terrain::FLOOR, 0.0);
            let reaches = |lo: Vec3, hi: Vec3| hi.x >= x0 as f32 && lo.x <= (x0 + far) as f32 && hi.z >= z0 as f32 && lo.z <= (z0 + far) as f32;
            sticks.extend(tree.wood(s as f32).into_iter().map(|w| Stick { a: w.a + foot, b: w.b + foot, ..w }));
            // (A stick is written as far as it swells where it joins another, `blend`, and is known two cells further
            // still: a column that left it out for being past its plain thickness tore the joint along the chunks' sides.)
            sticks.retain(|w: &Stick| {
                let out = w.ra + w.blend + 3.0 * s as f32;
                reaches(w.a.min(w.b) - out, w.a.max(w.b) + out)
            });
            let further = trees::Foliage::reach(s as f32);
            if tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot - further, hi + foot + further)) {
                let inside = |p: Vec3| p.x >= x0 as f32 && p.x < (x0 + far) as f32 && p.z >= z0 as f32 && p.z < (z0 + far) as f32;
                if (s as f32) <= trees::FOLIAGE_CELL && tree.foliage.bounds().is_some_and(|(lo, hi)| reaches(lo + foot, hi + foot)) {
                    cards.extend(tree.cards().iter().filter(|c| inside(c.foot + foot)).filter_map(|c| c.in_ring(s as f32)).map(|c| trees::Card { foot: c.foot + foot, ..c }));
                }
                foliage = Some((tree, foot));
            }
        }
        let mut low = ground.iter().map(|g| g.height).fold(f32::MAX, f32::min);
        let mut high = ground.iter().map(|g| g.height).fold(f32::MIN, f32::max);
        if terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
            // (The viewer's scene has no land: only its shapes count, and a column without any has no chunk.)
            (low, high) = (boulders.iter().map(|b| b.centre.y - b.radii.y).fold(f32::MAX, f32::min), f32::MIN);
            low = sticks.iter().map(|w| w.a.y.min(w.b.y) - w.ra).fold(low, f32::min);
        }
        let top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(high, f32::max);
        let mut top = sticks.iter().map(|w| w.a.y.max(w.b.y) + w.ra).fold(top, f32::max);
        if let Some((lo, hi)) = foliage.as_ref().and_then(|(tree, foot)| tree.foliage.bounds().map(|(lo, hi)| (lo.y + foot.y - trees::Foliage::reach(s as f32), hi.y + foot.y + trees::Foliage::reach(s as f32)))) {
            (low, top) = (low.min(lo), top.max(hi));
        }
        Column { l, cx, cz, ground, boulders, sticks, foliage, cards, low, high: top }
    }

    /// The chunks of the column that the surface may pass through, bottom
    /// to top. Those under them are solid, those over them empty.
    pub fn chunks(&self) -> std::ops::RangeInclusive<i32> {
        if self.low > self.high {
            // (Nothing in it, the viewer's only: none, from far enough down that all of it counts as over them.)
            let far_down = -(1 << 20);
            return far_down..=far_down - 1;
        }
        let size = rings::chunk_size(self.l) as f32;
        let s = rings::cell(self.l) as f32;
        ((self.low - s) / size).floor() as i32..=((self.high + s) / size).floor() as i32
    }

    /// Chunk `cy` of the column.
    /// Whether this chunk of the column draws the mass of foliage in it.
    /// Near the camera a crown is its leaf cards, and the mass only the
    /// room they fill, for the rays: mesh.wgsl draws it from where the
    /// cards dissolve, which is never nearer than the ring whose cells are
    /// as wide as the foliage's (at 1280 x 720 the mass comes in from 50 m,
    /// and that ring begins at 41 m). So the finer rings make no triangles
    /// of it (`mesh::net`). (In a picture under some 400 pixels high the
    /// cards would dissolve nearer than that ring, with nothing behind.)
    pub fn draws_foliage(&self, _cy: i32) -> bool {
        rings::cell(self.l) as f32 >= trees::FOLIAGE_CELL
    }

    /// The leaf cards of one of its chunks (that their feet are in), in the chunk's cells from its corner.
    pub fn cards(&self, cy: i32) -> Vec<trees::Card> {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new((self.cx * CHUNK) as f32, (cy * CHUNK) as f32, (self.cz * CHUNK) as f32) * s;
        let high = origin.y + CHUNK as f32 * s;
        self.cards.iter().filter(|c| c.foot.y >= origin.y && c.foot.y < high).map(|c| trees::Card { foot: (c.foot - origin) / s, along: c.along / s, across: c.across / s, ..*c }).collect()
    }

    pub fn voxels(&self, cy: i32) -> Voxels {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new((self.cx * CHUNK) as f32, (cy * CHUNK) as f32, (self.cz * CHUNK) as f32) * s;
        // How far every lattice point is from the surface, as the octree
        // keeps it. From the ground: its height above it, made shorter by
        // the slope, which is about the distance straight to it.
        let from_ground = |g: &Ground, y: usize| (origin.y + y as f32 * s - g.height) * g.normal.y;
        let kept = |d: f32| ((d / s).clamp(-1.0, 1.0) * UNIT).round() as i16;
        // The land is a height: over each point of the ground only the
        // few lattice points next to the surface are less than a cell
        // from it, and only those are worked out (with one more each way,
        // to be sure of them). Under them it is a cell inside, over them
        // a cell outside. Measured over 359 chunks round the start: 0.98 ms
        // a chunk, and 5.2 ms when every point was worked out (and
        // `octree::build` classed the cells one at a time, not by rows);
        // what is written is the same to the last number.
        let near: Vec<(i32, i32)> = self.ground.iter().map(|g| {
            let (middle, half) = ((g.height - origin.y) / s, 1.0 / g.normal.y);
            ((middle - half).floor() as i32 - 1, (middle + half).ceil() as i32 + 1)
        }).collect();
        let mut lattice = vec![0i16; POINTS * POINTS * POINTS];
        for (y, level) in lattice.chunks_exact_mut(POINTS * POINTS).enumerate() {
            for ((d, g), &(lo, hi)) in level.iter_mut().zip(&self.ground).zip(&near) {
                *d = if (y as i32) < lo { -(UNIT as i16) } else if y as i32 > hi { UNIT as i16 } else { kept(from_ground(g, y)) };
            }
        }
        // (A shape's own material, where it is nearer than the ground, and for wood its direction.)
        let mut made = vec![(0u8, 0u8); lattice.len()];
        for b in &self.boulders {
            let lo = ((b.centre - b.radii - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((b.centre + b.radii - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = b.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        if d < from_ground(&self.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                            lattice[at(x, y, z)] = kept(d);
                            made[at(x, y, z)] = (b.material, 0);
                        }
                    }
                }
            }
        }
        // A tree's foliage, from the one shape every ring reads (`trees::Field`).
        if let Some((tree, foot)) = &self.foliage {
            tree.foliage.near(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s, s, &mut |[x, y, z], d| {
                if d < s && d < from_ground(&self.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                    lattice[at(x, y, z)] = kept(d);
                    made[at(x, y, z)] = (tree.leaf, 0);
                }
            });
        }
        // The wood, after the foliage: where both are, it is wood. First
        // how far each point is from all of it, each part run into those
        // before it where they meet (`Stick::blend`): a limb leaves its
        // trunk, and a root the foot, by a rounded hollow, not a crease.
        // The wood is known this much further out than it is written, to
        // clear the foliage from round it (below).
        let sleeve = 2.0 * s;
        let mut wood: Vec<(f32, u8)> = Vec::new();
        for w in &self.sticks {
            let out = w.ra + w.blend + sleeve;
            let lo = ((w.a.min(w.b) - out - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((w.a.max(w.b) + out - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            if wood.is_empty() {
                wood = vec![(f32::MAX, 0); lattice.len()];
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let d = w.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s);
                        let (was, axis) = wood[at(x, y, z)];
                        if d >= was.min(sleeve) + w.blend {
                            continue;
                        }
                        // (Where the two are less than `blend` apart, less far than either.)
                        let near = if w.blend > 0.0 { (w.blend - (d - was).abs()).max(0.0) / w.blend } else { 0.0 };
                        wood[at(x, y, z)] = (d.min(was) - near * near * w.blend * 0.25, if d < was { w.axis } else { axis });
                    }
                }
            }
        }
        for (i, &(d, axis)) in wood.iter().enumerate().filter(|(_, w)| w.0 < sleeve) {
            // Wood inside a mass of foliage: taken together they are one
            // solid, with no surface where the wood is, and where the mass
            // is not drawn (near, where the leaf cards are; anywhere, when
            // the leaves have fallen) the limbs stopped short at each mass
            // they went into and came out of it as pieces hanging in the
            // air. So the foliage gives way: within two cells of wood it
            // is the wood's own distance that is kept, air round a limb.
            // (In every ring: a far mass has a hollow along the twig that
            // bears it, which does not show from outside it.)
            if terrain::foliage(made[i].0) {
                lattice[i] = kept(d);
                made[i] = if d < s { (terrain::BARK, axis) } else { (0, 0) };
                continue;
            }
            if d >= s {
                continue;
            }
            if d < from_ground(&self.ground[i % POINTS + POINTS * (i / POINTS % POINTS)], i / (POINTS * POINTS)) && kept(d) <= lattice[i] {
                lattice[i] = kept(d);
                made[i] = (terrain::BARK, axis);
            }
        }
        octree::build_with(&lattice, |x, y, z| {
            // (Of the shape that is deepest at one of its corners, if any is inside one.)
            let of_a_shape = (0..8).map(|c| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))).filter(|&i| made[i].0 != 0 && lattice[i] < 0).min_by_key(|&i| lattice[i]);
            of_a_shape.map_or_else(|| (terrain::ground_material(origin.y + (y as f32 + 0.5) * s, self.ground[x + POINTS * z].normal), 0), |i| made[i])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Chunk (cx, cy, cz) of ring `l`, written from the land.
    fn written(l: usize, [cx, cy, cz]: [i32; 3]) -> Voxels {
        Column::new(l, cx, cz).voxels(cy)
    }

    /// The same chunk, made from the chunks `levels` rings finer.
    fn made(l: usize, [cx, cy, cz]: [i32; 3], levels: usize) -> Voxels {
        if levels == 0 {
            return written(l, [cx, cy, cz]);
        }
        let eight: Vec<Voxels> = (0..8).map(|c| made(l - 1, [cx * 2 + (c & 1), cy * 2 + (c >> 1 & 1), cz * 2 + (c >> 2)], levels - 1)).collect();
        octree::coarser(std::array::from_fn(|c| &eight[c]))
    }

    /// How far apart two chunks say the surface is, at the lattice points both know (the corners of the cells it passes through): on average and at most, in cells.
    fn apart(a: &Voxels, b: &Voxels) -> (f32, f32) {
        let known = |voxels: &Voxels| {
            let mut known = vec![None; POINTS * POINTS * POINTS];
            voxels.tree().unwrap().cells([0; 3], [CHUNK as usize - 1; 3], &mut |[x, y, z], cell| {
                for (c, d) in cell.corners.into_iter().enumerate() {
                    known[at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))] = Some(d);
                }
            });
            known
        };
        let both: Vec<f32> = known(a).into_iter().zip(known(b)).filter_map(|(a, b)| Some((a? - b?).abs())).collect();
        assert!(both.len() > 1000);
        (both.iter().sum::<f32>() / both.len() as f32, both.iter().fold(0.0, |m: f32, &d| m.max(d)))
    }

    /// A chunk made from the eight finer ones has its surface where the land itself would put it, and still has when those were made that way too.
    #[test]
    fn a_chunk_made_from_finer_ones_is_the_land() {
        // (Round Karst's start, at three sizes of cell: 2, 8 and 64 cm.)
        for l in [1usize, 3, 6] {
            let size = rings::chunk_size(l);
            let (cx, cz) = ((-9200i32).div_euclid(size), 46100i32.div_euclid(size));
            let range = Column::new(l, cx, cz).chunks();
            let chunk = [cx, (*range.start() + *range.end()) / 2, cz];
            let land = written(l, chunk);
            let eight: Vec<Voxels> = (0..8).map(|c| written(l - 1, [chunk[0] * 2 + (c & 1), chunk[1] * 2 + (c >> 1 & 1), chunk[2] * 2 + (c >> 2)])).collect();
            let t = Instant::now();
            let once = octree::coarser(std::array::from_fn(|c| &eight[c]));
            let took = t.elapsed().as_secs_f32() * 1e3;
            let ((mean, worst), (mean_3, worst_3)) = (apart(&land, &once), apart(&land, &made(l, chunk, if l >= 3 { 3 } else { 1 })));
            println!("cells of {} cm: {mean:.4} of a cell apart on average, {worst:.4} at most, made in {took:.1} ms; from three rings finer {mean_3:.4} and {worst_3:.4}", rings::cell(l));
            assert!(mean < 0.01 && mean_3 < 0.01, "cells of {} cm: {mean} and {mean_3} of a cell apart", rings::cell(l));
        }
    }
}
