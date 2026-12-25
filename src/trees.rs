//! Trees, grown as a skeleton.
//!
//! A tree is first of all its skeleton: straight parts, each starting on
//! the part it grows from, from the roots and the trunk out to the twigs.
//! Everything else is said of the skeleton: how thick the wood is round
//! each part, where the foliage is round the twigs, and, for every part,
//! where all the foliage it carries lies. The voxels are written from it
//! (land.rs); what will bend in the wind, break or be cut will be told by
//! it too.
//!
//! A part's place and direction do not change once the tree is grown:
//! the direction is written in the wood's cells (`axis_code`), for the
//! bark to run along it.
//!
//! No gaps, by construction: a part starts on the axis of its parent,
//! inside the parent's wood (a test holds it to that).
//!
//! Every ring writes the same tree. Of the wood, the parts that are as
//! thick as its cells (`wood`), run into one another where they fork.
//! The foliage is one formula for the whole tree (`Foliage`): each mass
//! round a twig is a soft ball, the balls add up, and the surface is
//! where the sum passes a level. A ring with wide cells takes the same
//! balls blurred to its cells, which is the same formula with other
//! radii: nothing is sampled and averaged for it, and a tree far away
//! costs its few masses. The rings with cells of 16 cm and finer read
//! the formula from a grid of 16 cm, made when a tree first comes that
//! near, and so draw the very same surface as one another. Detail finer
//! than 16 cm is not the voxels': it is the leaf cards' (`Skeleton::cards`).
//!
//! How a skeleton divides is the species': an oak is grown backwards,
//! from the places on its dome where foliage should be to limbs that
//! divide until each has its twig (Karst's oak); a fir is a leader with
//! limbs of each order leaving the one before by a few numbers (`Habit`).
//!
//! Lengths are in centimetres, from the tree's foot.

mod cards;
mod foliage;
mod growing;
mod skeleton;
mod species;
mod standing;

pub use cards::*;
pub use foliage::*;
pub use growing::*;
pub use skeleton::*;
pub use species::*;
pub use standing::*;

pub mod bake;
pub mod cut_trees;
pub mod falling;
pub mod felled;
pub mod forest;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DVec3, Vec3};

    const ALL: [Species; 11] = Species::ALL;

    /// A crown that lies holds as much foliage as it did when it stood, in the fine cells and in the wide.
    #[test]
    fn a_lying_crown_is_no_larger() {
        let tree = grow(Species::Oak, 1, STAGES[1]);
        let laid = tree.posed(glam::Quat::from_rotation_z(1.2) * glam::Quat::from_rotation_y(0.7), Vec3::new(30.0, 200.0, -50.0));
        for cell in [16.0, 32.0, 128.0] {
            let held = |tree: &Skeleton| {
                let (lo, hi) = tree.foliage.bounds().unwrap();
                let (lo, hi, step) = (lo - Foliage::reach(cell), hi + Foliage::reach(cell), cell.min(32.0));
                let mut n = 0usize;
                tree.foliage.near(cell, lo, hi, step, &mut |_, many, d| n += if d < 0.0 { many } else { 0 });
                n as f32 * step.powi(3) / 1e6
            };
            let (stood, lies) = (held(&tree), held(&laid));
            println!("cells of {cell} cm: {stood:.1} m3 as it stood, {lies:.1} m3 as it lies");
            assert!((lies / stood - 1.0).abs() < 0.03, "{stood} {lies}");
        }
    }

    /// Every plant of the land is held as far as the cells the rays read
    /// the foliage from near the camera: or its leaves cast no shadow.
    #[test]
    fn every_layer_is_held_where_its_leaves_shade() {
        for (i, layer) in LAYERS.iter().enumerate() {
            assert!(layer.shown_to >= NEAR_LEAVES, "layer {i} is held to {} cm only, the rays read the leaves from {NEAR_LEAVES} cm", layer.shown_to);
        }
    }

    /// The wood that counts in a column of land (`Skeleton::wood_on`,
    /// `within`) is what is left of all of it once what is too far from
    /// the column is taken out, to the last number.
    #[test]
    fn the_wood_of_a_column_is_what_all_of_it_has_there() {
        let ground = |x: f32, z: f32| 100.0 + x * 0.3 - z * 0.1;
        let mut compared = 0;
        for species in [Species::Oak, Species::Fir, Species::Birch, Species::Juniper] {
            let tree = grow(species, 2, 0.8);
            for (cell, turn) in [(1.0f32, 0), (4.0, 3), (32.0, 1)] {
                let far = 65.0 * cell;
                // (Columns from the foot outward, and which of the wood.)
                for (n, which) in (0..5).flat_map(|n| [Wood::All, Wood::Roots, Wood::Trunk].map(|which| (n, which))) {
                    let foot = Vec3::new(far * 0.4 - 90.0 * n as f32, 100.0, far * 0.7 - 50.0 * n as f32);
                    let mut all = tree.wood_on(cell, foot, ground, turn, which, None);
                    let most = all.iter().map(|w| w.blend).fold(0.0, f32::max);
                    all.retain(|w| {
                        let out = w.ra + crate::world::land::FILLET * most + 3.0 * cell;
                        let (lo, hi) = (w.a.min(w.b) - out, w.a.max(w.b) + out);
                        hi.x >= 0.0 && lo.x <= far && hi.z >= 0.0 && lo.z <= far
                    });
                    let told = |wood: &[Stick]| wood.iter().map(|w| (w.a, w.b, w.ra, w.rb, w.axis, w.bark, w.blend)).collect::<Vec<_>>();
                    let there = tree.wood_on(cell, foot, ground, turn, which, Some(far));
                    assert!(told(&there) == told(&all), "{species:?} at {cell} cm, column {n}: {} sticks for {}", there.len(), all.len());
                    compared += all.len();
                }
            }
        }
        assert!(compared > 1000, "{compared} sticks compared");
    }

    /// A trunk with a hole in its side and no end sawn off has the hole in its wood as the land and `bake::carved` read it.
    #[test]
    fn a_notch_is_in_the_wood() {
        let tree = grow(Species::Oak, 1, 1.0);
        let (n, trunk) = tree.parts.iter().enumerate().find(|(_, p)| p.order == 0 && p.a.y <= 100.0 && p.b.y > 100.0).unwrap();
        let hole = (trunk.a.lerp(trunk.b, 0.5) + Vec3::X * trunk.ra, trunk.ra * 0.8);
        let all: Vec<(u32, f32, f32)> = (0..tree.parts.len() as u32).map(|part| (part, 0.0, 1.0)).collect();
        let notched = tree.of(&all, &[hole], false);
        assert!(notched.cuts.ends.is_empty() && notched.is_cut(n));
        let sticks = notched.wood_on(2.0, Vec3::ZERO, |_, _| 0.0, 0, Wood::Trunk, None);
        assert!(sticks.iter().filter_map(|stick| stick.cut.as_ref()).any(|cut| !cut.holes.is_empty()));
    }

    #[test]
    fn every_part_starts_in_the_wood_of_its_parent() {
        for species in ALL {
            for (seed, age) in [(1, 1.0), (7, 0.3), (99, 0.6), (12345, 0.1)] {
                let tree = grow(species, seed, age);
                // (A fern is a stub and one to three stalks of two parts.)
                assert!(tree.parts.len() > if species == Species::Fern { 2 } else { 8 }, "{species:?} has {} parts", tree.parts.len());
                for (i, p) in tree.parts.iter().enumerate() {
                    let Some(parent) = p.parent else { continue };
                    assert!((parent as usize) < i, "part {i} comes before its parent");
                    let on = &tree.parts[parent as usize];
                    let stick = Stick { a: on.a, b: on.b, ra: on.ra, rb: on.rb, axis: 1, bark: crate::world::terrain::BARK, blend: 0.0, cut: None };
                    assert!(stick.distance(p.a) < 0.0, "{species:?} seed {seed}: part {i} starts {} cm out of its parent's wood", stick.distance(p.a));
                    assert!(p.ra <= on.ra + 1e-3, "{species:?} seed {seed}: part {i} is thicker than its parent");
                }
            }
        }
    }

    #[test]
    fn a_rings_plants_are_in_the_land_its_surface_is_made_from() {
        // The land's own plants with their feet in a square of 100 m of wood: those ring `l` draws, and those of the
        // land that ring's surface is made from. The same ones, for every ring with plants.
        let (x0, z0, wide) = (-30_000, 30_000, 10_000);
        let feet = |l: usize, wooded: bool| -> Vec<(u64, u64)> {
            let found = standing(crate::world::rings::cell(l), held_as(l, wooded), (x0, z0), (x0 + wide, z0 + wide));
            let inside = |foot: &DVec3| foot.x >= x0 as f64 && foot.x < (x0 + wide) as f64 && foot.z >= z0 as f64 && foot.z < (z0 + wide) as f64;
            let mut feet: Vec<_> = found.iter().filter(|(_, foot)| inside(foot)).map(|(_, foot)| (foot.x.to_bits(), foot.z.to_bits())).collect();
            feet.sort_unstable();
            feet
        };
        let woods = woods_from();
        assert!(woods > 4 && woods + 1 < crate::world::rings::RINGS, "the land's trees end in ring {woods}");
        let (mut counts, mut written) = (Vec::new(), 0);
        for l in 0..woods {
            let from = l + crate::gpu::mesh::coarser(l);
            assert_eq!(feet(l, false), feet(from, crate::gpu::mesh::wooded(l)), "ring {l}, made from ring {from}");
            // (Written for it only where that ring's own land would not do.)
            assert_eq!(crate::gpu::mesh::wooded(l), feet(l, false) != feet(from, false), "ring {l}, made from ring {from}");
            counts.push(feet(l, false).len());
            written += crate::gpu::mesh::wooded(l) as usize;
        }
        // (The finest ring draws every layer and the last one only the tall trees: fewer, and some. No ring past them draws any.)
        assert!(counts[0] > 4 * counts[woods - 1] && counts[woods - 1] > 20 && written >= 2, "{counts:?}, {written} written for another");
        assert!((woods..crate::world::rings::RINGS).all(|l| feet(l, false).is_empty() && !crate::gpu::mesh::wooded(l)));
    }

    #[test]
    fn no_column_misses_a_tree_of_the_land() {
        // Every tree of the land with its foot in a square of 300 m, as cells of 1 cm show them: of all six layers.
        let (x0, z0, wide) = (-30_000, 30_000, 30_000);
        let inside = |foot: &DVec3, (x, z): (i32, i32), wide: i32| foot.x >= x as f64 && foot.x < (x + wide) as f64 && foot.z >= z as f64 && foot.z < (z + wide) as f64;
        let feet = |s: i32, (x, z): (i32, i32), wide: i32| -> Vec<(u64, u64, usize)> {
            let mut feet: Vec<_> = standing(s, s, (x, z), (x + wide, z + wide)).iter().filter(|(_, foot)| inside(foot, (x, z), wide)).map(|(tree, foot)| (foot.x.to_bits(), foot.z.to_bits(), tree.parts.len())).collect();
            feet.sort_unstable();
            feet
        };
        let all = feet(1, (x0, z0), wide);
        assert!(all.len() > 2_000, "only {} trees in 9 ha", all.len());
        // The same ones when asked again, and when asked a column of 64 cm, of 10 m or of 41 m at a time: none is left out by a column it stands in.
        assert_eq!(all, feet(1, (x0, z0), wide));
        for (s, size, step) in [(1, 64, 5_000), (16, 1024, 5_120), (64, 4096, 8_192)] {
            let shown = |tree: &(u64, u64, usize)| s == 1 || standing(s, s, (x0, z0), (x0 + wide, z0 + wide)).iter().any(|(_, foot)| (foot.x.to_bits(), foot.z.to_bits()) == (tree.0, tree.1));
            for (cx, cz) in (0..wide / step).flat_map(|i| (0..wide / step).map(move |k| (x0 + i * step, z0 + k * step))) {
                let (cx, cz) = (cx.div_euclid(size) * size, cz.div_euclid(size) * size);
                let here = feet(s, (cx, cz), size);
                let wanted: Vec<_> = all.iter().filter(|tree| inside(&DVec3::new(f64::from_bits(tree.0), 0.0, f64::from_bits(tree.1)), (cx, cz), size) && inside(&DVec3::new(f64::from_bits(tree.0), 0.0, f64::from_bits(tree.1)), (x0, z0), wide)).filter(|tree| shown(tree)).copied().collect();
                let here: Vec<_> = here.into_iter().filter(|tree| inside(&DVec3::new(f64::from_bits(tree.0), 0.0, f64::from_bits(tree.1)), (x0, z0), wide)).collect();
                assert_eq!(here, wanted, "cells of {s} cm, the column at {cx}, {cz}");
            }
        }
        // (And of several kinds: a wood is not one tree many times.)
        let kinds: std::collections::HashSet<usize> = all.iter().map(|tree| tree.2).collect();
        assert!(kinds.len() > 12, "only {} trees of their own in it", kinds.len());
        // No tree is wider than `standing` takes it to be: taller than the tallest, or than its layer's.
        for species in ALL {
            assert!(form(species).height.1 <= TALLEST, "{species:?} gets taller than the tallest");
        }
    }

    #[test]
    fn a_seed_gives_one_tree_and_another_seed_another() {
        let (a, b, c) = (grow(Species::Oak, 5, 1.0), grow(Species::Oak, 5, 1.0), grow(Species::Oak, 6, 1.0));
        assert!(a.parts.len() == b.parts.len() && a.parts.iter().zip(&b.parts).all(|(p, q)| p.a == q.a && p.b == q.b));
        assert!(a.parts.len() != c.parts.len() || a.parts.iter().zip(&c.parts).any(|(p, q)| p.b != q.b));
    }

    #[test]
    fn a_coarser_ring_keeps_the_trees_form() {
        for species in ALL {
            let tree = grow(species, 3, 1.0);
            let (lo, hi) = tree.foliage.bounds().unwrap();
            let grid = ((hi - lo) / FOLIAGE_CELL + 1.0).to_array().iter().product::<f32>() / 1e6;
            // How much of the sky the foliage hides seen from the side (m2), as a ring with these cells sees it: its outline.
            let outline = |cell: f32| {
                let step = cell.max(FOLIAGE_CELL);
                let (lo, n) = (lo - Foliage::reach(cell), ((hi - lo + 2.0 * Foliage::reach(cell)) / step).ceil());
                let mut hidden = 0;
                for i in 0..(n.x * n.y) as usize {
                    let at = |z: usize| lo + (Vec3::new((i % n.x as usize) as f32, (i / n.x as usize) as f32, z as f32) + 0.5) * step;
                    hidden += (0..n.z as usize).any(|z| tree.foliage.distance(cell, at(z)) < 0.0) as usize;
                }
                hidden as f32 * step * step / 1e4
            };
            let fine = outline(1.0);
            // (How high its masses stand, bottom to top: `bounds` is wider than they are.)
            let masses = || tree.parts.iter().filter_map(|p| p.leaves);
            let tall = masses().map(|(c, r)| c.y + r.y).fold(f32::MIN, f32::max) - masses().map(|(c, r)| c.y - r.y).fold(f32::MAX, f32::min);
            assert!(fine > if species == Species::Fern { 0.3 } else if matches!(species, Species::Bush | Species::Juniper) { 1.0 } else { 5.0 }, "{species:?} hides {fine} m2");
            assert_eq!(outline(4.0), outline(16.0), "the fine rings do not read the same foliage");
            let mut wood = tree.wood(1.0).len();
            for cell in [32.0, 64.0, 128.0, 256.0] {
                let coarse = outline(cell);
                println!("{species:?} ({} parts, {} masses, {} cards): the foliage hides {fine:.1} m2 at 16 cm and finer, {coarse:.1} m2 at {cell} cm; its grid is {grid:.1} MB", tree.parts.len(), tree.parts.iter().filter(|p| p.leaves.is_some()).count(), tree.cards().len());
                // (At 256 cm a fir is a cell and a half wide: said, not held to. Nor where the foliage is under two cells high, a juniper's mat at 128 cm: one row of cells is its least outline, and that is what it has there.)
                assert!(cell > 128.0 || cell * 2.0 > tall || coarse > fine * 0.75 && coarse < fine * 1.5, "{species:?} at {cell} cm: {coarse} m2 hidden for {fine}");
                assert!(tree.wood(cell).len() <= wood, "{species:?}: more wood at {cell} cm");
                wood = tree.wood(cell).len();
            }
        }
    }

    #[test]
    fn every_leaf_card_knows_the_part_it_grows_on() {
        for species in ALL {
            let tree = grow(species, 3, 1.0);
            assert!(!tree.cards().is_empty());
            for card in tree.cards() {
                assert!(tree.parts[card.part as usize].leaves.is_some(), "a card on a part that bears no leaves");
            }
        }
    }

    #[test]
    fn a_direction_comes_back_from_its_byte() {
        let mut rng = Rng(77);
        let mut worst = 1.0f32;
        for _ in 0..2000 {
            let d = rng.any_way().normalize();
            let code = axis_code(d);
            assert!(code != 0);
            worst = worst.min(axis_of(code).dot(d).abs());
        }
        assert!(worst > 0.985, "a direction comes back {} degrees off", worst.acos().to_degrees());
    }
}
