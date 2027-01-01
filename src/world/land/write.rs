//! A chunk's lattice as it is written: the ground, then all that stands on
//! it, lies in it or was changed of it, one over the other.

use super::*;
use crate::world::strata;

/// How much further out than a cell wood is known (cells), to clear the foliage from round it.
const SLEEVE: f32 = 2.0;

/// How high a point is over the ground, made shorter by the slope: about the distance straight to it (cm).
pub(super) fn height_over(origin: Vec3, s: f32, g: &GroundPoint, y: usize) -> f32 {
    let y = origin.y + y as f32 * s;
    let over = (y - g.height) * g.normal.y;
    match g.beds {
        Some(beds) if over < 0.0 && over > -beds.deep * g.normal.y - s => over + g.normal.y * beds.deep * strata::hollowed(beds.pile, y + beds.lie, s),
        _ => over,
    }
}

/// A chunk being written.
pub(super) struct Writing<'a> {
    column: &'a Column,
    /// Its corner, and how wide its cells are (cm).
    origin: Vec3,
    s: f32,
    /// How far every lattice point is from the surface, as the octree keeps it.
    pub(super) lattice: Vec<i16>,
    /// What each is of, and which way wood runs there; empty where the chunk is land alone.
    pub(super) made: Vec<(u8, u8)>,
}

impl<'a> Writing<'a> {
    /// The ground: `near` says over each of its points from which lattice point to which it is worked out; none where all of the chunk is over it.
    /// (Each array is written once, and only if the chunk needs it: what a chunk waits for is the memory it goes through.)
    pub(super) fn ground(column: &'a Column, origin: Vec3, s: f32, near: Option<&Vec<(i32, i32)>>, shapes: bool) -> Writing<'a> {
        // (Most rows are all in the ground or all over it: from which point up each has some of its surface, and to which.)
        let rows: Vec<(i32, i32)> = near.map_or(Vec::new(), |near| near.chunks_exact(POINTS).map(|row| row.iter().fold((i32::MAX, i32::MIN), |(a, b), &(lo, hi)| (a.min(lo), b.max(hi)))).collect());
        let lattice = if let Some(near) = near {
            let mut lattice = Vec::with_capacity(POINTS * POINTS * POINTS);
            for y in 0..POINTS {
                for (z, &(least, most)) in rows.iter().enumerate() {
                    let of_row = z * POINTS..(z + 1) * POINTS;
                    if (y as i32) < least || y as i32 > most {
                        lattice.resize(lattice.len() + POINTS, if (y as i32) < least { -(UNIT as i16) } else { UNIT as i16 });
                    } else {
                        lattice.extend(column.ground[of_row.clone()].iter().zip(&near[of_row]).map(|(g, &(lo, hi))| if (y as i32) < lo { -(UNIT as i16) } else if y as i32 > hi { UNIT as i16 } else { kept(height_over(origin, s, g, y) / s) }));
                    }
                }
            }
            lattice
        } else {
            vec![UNIT as i16; POINTS * POINTS * POINTS]
        };
        let rocky = near.is_some() && column.ground.iter().any(|g| g.of != 0);
        let mut made = vec![(0u8, 0u8); if shapes || rocky { lattice.len() } else { 0 }];
        if rocky {
            // (The face of a wall belongs to the column behind it, which may be grass on top: beside rock, all is rock but the uppermost cell.)
            let beside: Vec<bool> = (0..POINTS * POINTS)
                .map(|c| {
                    let (x, z) = (c % POINTS, c / POINTS);
                    let near = |v: usize| v.saturating_sub(1)..=(v + 1).min(POINTS - 1);
                    near(z).any(|z| near(x).any(|x| column.ground[x + POINTS * z].of == terrain::ROCK))
                })
                .collect();
            for (row, (made, lattice)) in made.chunks_exact_mut(POINTS).zip(lattice.chunks_exact(POINTS)).enumerate() {
                let (y, z) = (row / POINTS, row % POINTS);
                // (All of it in the air.)
                if y as i32 > rows[z].1 {
                    continue;
                }
                let above = origin.y + (y as f32 + 1.0) * s;
                for (x, (made, _)) in made.iter_mut().zip(lattice).enumerate().filter(|(_, (_, d))| **d < 0) {
                    let c = x + POINTS * z;
                    let g = &column.ground[c];
                    *made = (if g.of == terrain::ROCK || beside[c] && above < g.height { terrain::ROCK } else { g.of }, 0);
                }
            }
        }
        Writing { column, origin, s, lattice, made }
    }

    pub(super) fn boulders(&mut self) {
        let Writing { column, origin, s, ref mut lattice, ref mut made } = *self;
        let from_ground = |g: &GroundPoint, y: usize| height_over(origin, s, g, y);
        let kept = |d: f32| kept(d / s);
        for b in column.boulders.iter() {
            let lo = ((b.centre - b.radii - origin) / s).floor().max(Vec3::ZERO);
            let hi = ((b.centre + b.radii - origin) / s).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    // (Only what is within a cell of a stone's surface is worked out: of what is further, how far it is tells that the next few points of the row are as clear
                    // of it, or as deep in it. With every point of a block's box worked out, a torrent among blocks took 13 s to load.)
                    let (mut clear, mut deep) = (0, 0);
                    for x in lo.x as usize..=hi.x as usize {
                        if x < clear {
                            continue;
                        }
                        // (A point a cell or more under the ground is in it, stone or not.)
                        let ground = from_ground(&column.ground[x + POINTS * z], y);
                        if ground <= -s {
                            continue;
                        }
                        if x < deep {
                            lattice[at(x, y, z)] = -(UNIT as i16);
                            made[at(x, y, z)] = (b.material, 0);
                            continue;
                        }
                        let p = origin + Vec3::new(x as f32, y as f32, z as f32) * s;
                        let d = if let terrain::Shape::Stone(stone) = &b.shape {
                            let (d, sure) = stone.told(p - b.centre);
                            if d >= s {
                                clear = x + (sure / s).max(1.0) as usize;
                                continue;
                            }
                            deep = x + 1 + sure.min(-d - s).max(0.0).div_euclid(s) as usize;
                            d
                        } else {
                            b.distance(p)
                        };
                        if d < ground && kept(d) <= lattice[at(x, y, z)] {
                            lattice[at(x, y, z)] = kept(d);
                            made[at(x, y, z)] = (b.material, 0);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn foliage(&mut self, over_the_ground: bool) {
        let Writing { column, origin, s, ref mut lattice, ref mut made } = *self;
        let from_ground = |g: &GroundPoint, y: usize| height_over(origin, s, g, y);
        let kept = |d: f32| kept(d / s);
        for (tree, foot, leaf) in column.foliage.iter().filter(|(tree, foot, _)| tree.foliage.touches(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s)) {
            tree.foliage.near(s, origin - *foot, origin - *foot + (POINTS - 1) as f32 * s, s, &mut |[x, y, z], run, d| {
                // (A row deep in a mass, in a chunk the ground does not reach: nothing to compare.)
                if run > 1 && over_the_ground {
                    lattice[at(x, y, z)..at(x + run, y, z)].fill(-(UNIT as i16));
                    made[at(x, y, z)..at(x + run, y, z)].fill((*leaf, 0));
                    return;
                }
                for x in x..x + run {
                    if d < s && d < from_ground(&column.ground[x + POINTS * z], y) && kept(d) <= lattice[at(x, y, z)] {
                        lattice[at(x, y, z)] = kept(d);
                        made[at(x, y, z)] = (*leaf, 0);
                    }
                }
            });
        }
    }

    /// The wood, after the foliage: where both are, it is wood.
    pub(super) fn wood(&mut self, wood: &[WoodBlock]) {
        let Writing { column, origin, s, ref mut lattice, ref mut made } = *self;
        let from_ground = |g: &GroundPoint, y: usize| height_over(origin, s, g, y);
        let kept = |d: f32| kept(d / s);
        let sleeve = SLEEVE * s;
        for (i, (d, bark)) in points(wood).filter(|(_, w)| w.0 < sleeve) {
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
                made[i] = if d < s { bark } else { (0, 0) };
                continue;
            }
            if d >= s {
                continue;
            }
            if d < from_ground(&column.ground[i % POINTS + POINTS * (i / POINTS % POINTS)], i / (POINTS * POINTS)) && kept(d) <= lattice[i] {
                lattice[i] = kept(d);
                made[i] = bark;
            }
        }
    }

    /// The world's shapes: each is there wherever it is nearer
    /// than what the land has, like a boulder. (A chunk that is
    /// all inside one is solid, with no material: what a hole lays
    /// bare of it is rock.)
    pub(super) fn stored(&mut self, stored: &[Option<Points>]) {
        let Writing { lattice, made, .. } = self;
        for shape in stored {
            match shape {
                None => lattice.fill(-(UNIT as i16)),
                Some((theirs, of)) => {
                    for i in 0..lattice.len() {
                        if theirs[i] < lattice[i] {
                            (lattice[i], made[i]) = (theirs[i], of[i]);
                        }
                    }
                }
            }
        }
    }

    /// What was changed by hand, last and in the order it was made:
    /// a block is one more shape, and a hole takes away whatever is
    /// there, the ground, a boulder or a tree's wood. What a hole
    /// lays bare of the ground is rock, not the grass that was on it.
    pub(super) fn changes(&mut self, fallen: &[(u64, Vec<WoodBlock>)]) {
        let Writing { column, origin, s, ref mut lattice, ref mut made } = *self;
        let kept = |d: f32| kept(d / s);
        let sleeve = SLEEVE * s;
        // (A piece of a cut tree that has come to lie, after those made before it came: see `fallen`.)
        let lay = |lot: &Vec<WoodBlock>, lattice: &mut Vec<i16>, made: &mut Vec<(u8, u8)>| {
            for (i, (d, bark)) in points(lot).filter(|(_, w)| w.0 < sleeve) {
                if terrain::foliage(made[i].0) || (d < s && kept(d) <= lattice[i]) {
                    (lattice[i], made[i]) = (kept(d), if d < s { bark } else { (0, 0) });
                }
            }
        };
        let mut lying = fallen.iter().peekable();
        for ((middle, edit), number) in column.edits.iter().zip(&column.numbers) {
            while let Some((_, lot)) = lying.next_if(|lot| lot.0 <= *number) {
                lay(lot, lattice, made);
            }
            let lo = ((*middle - edit.size - origin) / s - 1.0).floor().max(Vec3::ZERO);
            let hi = ((*middle + edit.size - origin) / s + 1.0).ceil().min(Vec3::splat(POINTS as f32 - 1.0));
            if hi.cmplt(lo).any() {
                continue;
            }
            for y in lo.y as usize..=hi.y as usize {
                for z in lo.z as usize..=hi.z as usize {
                    for x in lo.x as usize..=hi.x as usize {
                        let (i, d) = (at(x, y, z), edit.distance(origin + Vec3::new(x as f32, y as f32, z as f32) * s - *middle));
                        match edit.material {
                            Some(material) if kept(d) < lattice[i] => (lattice[i], made[i]) = (kept(d), (material, 0)),
                            None if kept(-d) > lattice[i] => {
                                lattice[i] = kept(-d);
                                if made[i].0 == 0 {
                                    made[i] = (terrain::ROCK, 0);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        for (_, lot) in lying {
            lay(lot, lattice, made);
        }
    }
}
