//! The land written into the chunks' octrees: where terrain.rs says the
//! ground and the boulders are, as distances from their surface at the
//! corners of the cells.

use crate::octree::{self, POINTS, UNIT, Voxels, at};
use crate::rings::{self, CHUNK};
use crate::terrain::{self, Boulder};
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
        let boulders = terrain::boulders((x0, z0), (x0 + far, z0 + far), s as f32);
        let low = ground.iter().map(|g| g.height).fold(f32::MAX, f32::min);
        let high = ground.iter().map(|g| g.height).fold(f32::MIN, f32::max);
        let top = boulders.iter().map(|b| b.centre.y + b.radii.y).fold(high, f32::max);
        Column { l, cx, cz, ground, boulders, low, high: top }
    }

    /// The chunks of the column that the surface may pass through, bottom
    /// to top. Those under them are solid, those over them empty.
    pub fn chunks(&self) -> std::ops::RangeInclusive<i32> {
        let size = rings::chunk_size(self.l) as f32;
        let s = rings::cell(self.l) as f32;
        ((self.low - s) / size).floor() as i32..=((self.high + s) / size).floor() as i32
    }

    /// Chunk `cy` of the column.
    pub fn voxels(&self, cy: i32) -> Voxels {
        let s = rings::cell(self.l) as f32;
        let origin = Vec3::new((self.cx * CHUNK) as f32, (cy * CHUNK) as f32, (self.cz * CHUNK) as f32) * s;
        // How far every lattice point is from the surface (cm). From the
        // ground: its height above it, made shorter by the slope, which is
        // about the distance straight to it.
        let mut distance = vec![0f32; POINTS * POINTS * POINTS];
        for y in 0..POINTS {
            let height = origin.y + y as f32 * s;
            for (i, g) in self.ground.iter().enumerate() {
                distance[i + POINTS * POINTS * y] = (height - g.height) * g.normal.y;
            }
        }
        // (A boulder's own material, where it is nearer than the ground.)
        let mut stone = vec![false; distance.len()];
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
                        if d < distance[at(x, y, z)] {
                            distance[at(x, y, z)] = d;
                            stone[at(x, y, z)] = true;
                        }
                    }
                }
            }
        }
        let lattice: Vec<i16> = distance.iter().map(|d| ((d / s).clamp(-1.0, 1.0) * UNIT).round() as i16).collect();
        octree::build(&lattice, |x, y, z| {
            let of_a_boulder = (0..8).map(|c| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2))).any(|i| stone[i] && lattice[i] < 0);
            if of_a_boulder { terrain::ROCK } else { terrain::ground_material(origin.y + (y as f32 + 0.5) * s, self.ground[x + POINTS * z].normal) }
        })
    }
}
