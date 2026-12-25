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

pub mod bake;
pub mod cut_trees;
pub mod falling;
pub mod felled;
pub mod forest;

use glam::{DVec3, Vec3};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Species {
    /// A broad crown on a short thick trunk.
    Oak,
    /// A tall cone of level boughs round a straight trunk.
    Fir,
    /// An oak grown the other way: a trunk that goes on to the top, with
    /// boughs all the way up it, each with its branches and twigs. A
    /// taller, narrower crown of many small masses.
    TallOak,
    /// A straight leader with a few long boughs that go up at a slant, and short spurs along them that bear the leaves close to the wood: an open, gaunt crown. Fan-shaped leaves, all yellow in autumn.
    Ginkgo,
    /// A Japanese maple: low and wider than it is tall, a short trunk that forks near the ground into a few crooked stems, and the leaves in flat layers on them.
    Maple,
    /// A cherry: a dark leaning trunk that divides low into heavy winding limbs, and a crown wider than it is tall (`CHERRY`); in flower before its leaves come.
    Cherry,
    /// Slender white stems, often two or three from one foot; thin branches that go up steeply and arch over, and light foliage hanging from them.
    Birch,
    /// A crooked trunk, bare for half its height; a few long boughs nearly level that turn up at the end, and the needles in flat pads on them, like clouds.
    Pine,
    /// No trunk to speak of: a few stems from the ground, each to its mass of leaves.
    Bush,
    /// A creeping juniper: a blue-grey evergreen mat, knee high and some metres across.
    Juniper,
    /// A fern: one to three tufts of arching fronds, knee high; rust in autumn, gone in winter.
    Fern,
}

impl Species {
    pub const ALL: [Species; 11] = [Species::Oak, Species::Fir, Species::TallOak, Species::Ginkgo, Species::Maple, Species::Cherry, Species::Birch, Species::Pine, Species::Bush, Species::Juniper, Species::Fern];

    /// What its bark is.
    fn bark(self) -> u8 {
        match self {
            Species::Birch => crate::world::terrain::BIRCH,
            Species::Pine => crate::world::terrain::PINE_BARK,
            Species::Cherry => crate::world::terrain::CHERRY_BARK,
            Species::Ginkgo => crate::world::terrain::GINKGO_BARK,
            _ => crate::world::terrain::BARK,
        }
    }

    /// What its foliage is made of.
    fn leaf(self) -> u8 {
        match self {
            Species::Fir | Species::Pine => crate::world::terrain::NEEDLES,
            Species::Juniper => crate::world::terrain::JUNIPER,
            Species::Fern => crate::world::terrain::FERN_LEAVES,
            Species::Birch => crate::world::terrain::BIRCH_LEAVES,
            Species::Ginkgo => crate::world::terrain::GINKGO_LEAVES,
            Species::Maple => crate::world::terrain::MAPLE_LEAVES,
            Species::Cherry => crate::world::terrain::CHERRY_LEAVES,
            _ => crate::world::terrain::LEAVES,
        }
    }
}

/// The orders of limb: the trunk, the boughs, the branches, the twigs.
const ORDERS: usize = 4;

/// How the limbs of one order grow.
struct Habit {
    /// How many straight parts a limb is made of.
    pieces: u32,
    /// Its length, of the limb it grows from (not the trunk's: `Form::height`).
    length: (f32, f32),
    /// Its angle from the direction of the limb it grows from (radians).
    angle: (f32, f32),
    /// How far it bends upward along its length (negative: it droops).
    rise: f32,
    /// How far it wanders, and how far it sweeps to one side over its length, in one curve (a side of its own).
    wander: f32,
    sweep: f32,
    /// Its radius where it starts, of its parent's there; and at its tip, of that.
    thick: f32,
    tip: f32,
    /// How many limbs of the next order it carries, from this share of its length to its tip.
    children: (u32, u32),
    from: f32,
}

/// The numbers that make a species.
struct Form {
    /// Full grown (cm), and the trunk's radius at the foot, of the height.
    height: (f32, f32),
    girth: f32,
    orders: [Habit; ORDERS],
    /// How much shorter the limbs get toward the tip of the one they grow from (0: none, 1: nothing at the tip).
    narrowing: f32,
    /// A clump of foliage: its radius (cm), and its height of that.
    clump: f32,
    flat: f32,
    /// The roots that show at the foot.
    roots: Roots,
}

fn form(species: Species) -> Form {
    match species {
        // (An oak takes only its height and girth from here: see `oak`. A birch (`birch`), a pine (`pine`), a maple (`maple`) and a cherry (`oak`, with its own crown) too; a bush only its height: `bush`.)
        Species::Oak => Form { height: (1300.0, 2100.0), girth: 0.036, ..form(Species::Fir) },
        Species::Ginkgo => Form {
            height: (1600.0, 2500.0),
            girth: 0.02,
            orders: [
                Habit { pieces: 6, length: (1.0, 1.0), angle: (0.0, 0.0), rise: 0.0, wander: 0.1, sweep: 0.0, thick: 1.0, tip: 0.2, children: (9, 12), from: 0.25 },
                Habit { pieces: 7, length: (0.3, 0.45), angle: (1.15, 1.45), rise: 1.7, wander: 0.25, sweep: 1.3, thick: 0.4, tip: 0.35, children: (4, 6), from: 0.2 },
                Habit { pieces: 4, length: (0.16, 0.28), angle: (0.7, 1.2), rise: 0.9, wander: 0.2, sweep: 1.2, thick: 0.5, tip: 0.5, children: (1, 2), from: 0.4 },
                Habit { pieces: 2, length: (0.5, 0.8), angle: (0.5, 1.0), rise: 0.2, wander: 0.2, sweep: 0.5, thick: 0.6, tip: 0.6, children: (0, 0), from: 0.0 },
            ],
            narrowing: 0.55,
            clump: 52.0,
            flat: 0.9,
            roots: ROOTS_GINKGO,
        },
        Species::Bush => Form { height: (110.0, 260.0), girth: 0.03, ..form(Species::Fir) },
        Species::Juniper => Form { height: (45.0, 80.0), girth: 0.06, ..form(Species::Fir) },
        Species::Fern => Form { height: (45.0, 85.0), girth: 0.06, ..form(Species::Fir) },
        Species::Maple => Form { height: (380.0, 650.0), girth: 0.032, ..form(Species::Fir) },
        Species::Cherry => Form { height: (650.0, 1000.0), girth: 0.04, ..form(Species::Fir) },
        Species::Birch => Form { height: (1100.0, 1800.0), girth: 0.0105, ..form(Species::Fir) },
        Species::Pine => Form { height: (800.0, 1500.0), girth: 0.02, ..form(Species::Fir) },
        Species::TallOak => Form {
            height: (1000.0, 1400.0),
            girth: 0.034,
            orders: [
                Habit { pieces: 5, length: (1.0, 1.0), angle: (0.0, 0.0), rise: 0.0, wander: 0.3, sweep: 0.0, thick: 1.0, tip: 0.4, children: (7, 9), from: 0.26 },
                Habit { pieces: 5, length: (0.5, 0.7), angle: (0.9, 1.35), rise: 0.35, wander: 0.5, sweep: 0.0, thick: 0.6, tip: 0.3, children: (6, 8), from: 0.3 },
                Habit { pieces: 3, length: (0.4, 0.6), angle: (0.6, 1.1), rise: 0.3, wander: 0.5, sweep: 0.0, thick: 0.6, tip: 0.35, children: (5, 7), from: 0.2 },
                Habit { pieces: 2, length: (0.35, 0.55), angle: (0.5, 1.0), rise: 0.2, wander: 0.4, sweep: 0.0, thick: 0.6, tip: 0.5, children: (0, 0), from: 0.0 },
            ],
            narrowing: 0.35,
            clump: 62.0,
            flat: 0.8,
            roots: ROOTS_TALL_OAK,
        },
        Species::Fir => Form {
            height: (1500.0, 2100.0),
            girth: 0.016,
            orders: [
                Habit { pieces: 6, length: (1.0, 1.0), angle: (0.0, 0.0), rise: 0.0, wander: 0.05, sweep: 0.0, thick: 1.0, tip: 0.12, children: (34, 42), from: 0.14 },
                Habit { pieces: 3, length: (0.22, 0.27), angle: (1.5, 1.75), rise: 0.12, wander: 0.1, sweep: 0.0, thick: 0.34, tip: 0.3, children: (7, 9), from: 0.15 },
                Habit { pieces: 2, length: (0.3, 0.42), angle: (0.9, 1.3), rise: -0.05, wander: 0.15, sweep: 0.0, thick: 0.6, tip: 0.5, children: (2, 3), from: 0.3 },
                Habit { pieces: 1, length: (0.4, 0.6), angle: (0.5, 0.9), rise: -0.1, wander: 0.2, sweep: 0.0, thick: 0.7, tip: 0.6, children: (0, 0), from: 0.0 },
            ],
            narrowing: 0.92,
            clump: 52.0,
            flat: 0.42,
            roots: ROOTS_FIR,
        },
    }
}

/// A straight part of the skeleton.
#[derive(Clone, Copy)]
pub struct Part {
    /// The part it starts on: none for the trunk's first.
    pub parent: Option<u32>,
    /// From where to where, and how thick the wood is round each end.
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// 0 the trunk, 1 a bough, 2 a branch, 3 a twig, `ROOT` a root.
    pub order: u8,
    /// The mass of foliage it carries, if any: its middle and how far it reaches each way.
    pub leaves: Option<(Vec3, Vec3)>,
}

impl Part {
    /// Roughly how far a place is from its wood, negative inside.
    fn away(&self, p: Vec3) -> f32 {
        let along = self.b - self.a;
        let t = ((p - self.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
        (p - self.a - along * t).length() - (self.ra + (self.rb - self.ra) * t)
    }
}

/// What a root's `order` is.
pub const ROOT: u8 = 4;

/// How a species' roots show at its foot (`Growing::roots`).
#[derive(Clone, Copy)]
struct Roots {
    /// How many (the second number not reached).
    count: (f32, f32),
    /// How far one runs, and how thick it is where it leaves the trunk, in the trunk's radius at the foot.
    reach: (f32, f32),
    thick: f32,
    /// How high up the trunk its ridge begins, in the same.
    flare: f32,
    /// How many times a great one divides.
    forks: u32,
    /// How far it bends aside, of its length.
    crook: f32,
}

/// An oak: many and heavy, dividing twice, winding. (At 4.5 to 7.5 they went too far from the trunk.)
const ROOTS_OAK: Roots = Roots { count: (5.0, 8.0), reach: (2.6, 4.2), thick: 0.5, flare: 1.25, forks: 2, crook: 0.45 };
/// A tall oak: as an oak's, their ridges higher up the trunk, straighter.
const ROOTS_TALL_OAK: Roots = Roots { count: (5.0, 7.0), reach: (2.4, 4.0), thick: 0.5, flare: 1.7, forks: 2, crook: 0.3 };
/// A fir: a few short stout ones that do not divide, nearly straight.
const ROOTS_FIR: Roots = Roots { count: (3.0, 5.0), reach: (2.0, 3.2), thick: 0.42, flare: 0.8, forks: 0, crook: 0.15 };
/// A pine: a few long ones, gnarled, dividing once.
const ROOTS_PINE: Roots = Roots { count: (3.0, 5.0), reach: (3.5, 6.0), thick: 0.45, flare: 1.0, forks: 1, crook: 0.7 };
/// A ginkgo: a few plain ones, dividing once.
const ROOTS_GINKGO: Roots = Roots { count: (3.0, 5.0), reach: (2.5, 4.0), thick: 0.4, flare: 0.9, forks: 1, crook: 0.2 };
/// A maple: many thin ones that run far over the ground and wind.
const ROOTS_MAPLE: Roots = Roots { count: (4.0, 7.0), reach: (5.0, 8.0), thick: 0.36, flare: 0.7, forks: 1, crook: 0.6 };
/// A cherry: a few that run very far, just under the ground.
const ROOTS_CHERRY: Roots = Roots { count: (3.0, 5.0), reach: (5.0, 9.0), thick: 0.4, flare: 0.8, forks: 1, crook: 0.35 };

pub struct Skeleton {
    pub parts: Vec<Part>,
    pub height: f32,
    /// How far from its foot any of it gets along x or z (cm): its
    /// wood with its thickness, and its foliage. More than its height
    /// for a juniper, a bush or a maple.
    pub spread: f32,
    /// How thick its trunk is at the foot (its radius, cm).
    pub girth: f32,
    pub foliage: Foliage,
    /// What its foliage is made of: `terrain::LEAVES`, a birch's or a ginkgo's, or `terrain::NEEDLES`.
    pub leaf: u8,
    /// What its bark is (a material).
    pub bark: u8,
    /// Its leaf cards, made when first asked for (`cards`).
    cards: std::sync::OnceLock<Vec<Card>>,
    /// By how much each part turns from the one it grows from (the sine), worked out when first asked for (`sticks`).
    turns: std::sync::OnceLock<Vec<f32>>,
    /// Where it was cut, if it is what a cut left of a tree (`of`).
    cuts: Cuts,
    /// The way each part's bark runs (`axis_code`), if it is what
    /// became of another tree: as that tree has it (`grain`). Worked out
    /// again from the parts that are left, or as they lie, it was another
    /// for some, and their bark changed when the tree was cut.
    grain: Vec<u8>,
}

/// Where a tree was cut (felled.rs): what is left of it is its parts
/// less this. A part is round at its ends, for the next to join it:
/// one sawn through ended in half a ball as wide as the trunk, on the
/// stump and under the piece that fell. And the holes that cut it are
/// the piece's own, wherever it goes: they were the land's alone, and a
/// falling trunk was drawn whole where it had been dug.
#[derive(Clone, Default)]
struct Cuts {
    /// The holes: the middle and the radius of each (cm).
    holes: Vec<(Vec3, f32)>,
    /// The ends that are sawn flat: of which part, where, and the way out of the wood.
    ends: Vec<(u32, Vec3, Vec3)>,
}

/// What was cut off a stick: see `Cuts`.
#[derive(Default)]
pub struct Cut {
    holes: Vec<(Vec3, f32)>,
    ends: Vec<(Vec3, Vec3)>,
}

/// A leaf card: a flat square that mesh.wgsl draws a sprig of leaves on.
/// What is finer than the foliage's cells is the cards', not the voxels'.
#[derive(Clone, Copy)]
pub struct Card {
    /// The foot of its twig: the middle of its lower side.
    pub foot: Vec3,
    /// From its foot to the middle of its upper side.
    pub along: Vec3,
    /// From its left side to its right.
    pub across: Vec3,
    /// The way it is lit from: out of the crown and up, not the way the
    /// card itself faces (leaves mostly face the sky).
    pub normal: Vec3,
    /// A number of its own, never 0: which rings draw it, and its tint.
    pub hash: u8,
    /// Leaves or needles.
    pub material: u8,
    /// The part of the skeleton it grows on (the twig, or the one that
    /// bears its mass): what will move it in the wind, and take it away
    /// with a cut limb. (Nothing reads it yet but a test.)
    #[allow(dead_code)]
    pub part: u32,
}

/// How long and wide a leaf card is (cm), as Karst's.
pub const CARD: f32 = 46.0;
/// The thickest wood a row of leaf cards is laid along (cm): a twig.
const TWIG: f32 = 6.0;
/// How far a card may reach from its foot (cm): the largest, in the ring that draws them twice the size.
pub const CARD_OUT: f32 = CARD * 1.25 * 1.2 * 2.0 * 1.2;

/// How much further than where it hands over a ring's chunks are still
/// drawn: a chunk is kept two chunks past the hand-over, by the nearest
/// point of the cube of the next ring it is in, and that cube is two
/// chunks across (514 cells to the hand-over, 128 more, and 222 from a
/// cube's corner to the one opposite: 1.68 times). A ring's cards are
/// made as large as they are drawn there, not at the hand-over: made
/// for the hand-over, a crown 25 m off was still drawn by the ring of
/// 4 cm with half its sprays left out, and by the ring of 8 cm, as it
/// took over, with three in five left out and the rest larger: a
/// smaller step than there was, and still seen.
pub const RING_OUT: f32 = 1.7;
/// And how near, of where the ring before it hands over, a ring's chunks
/// are first drawn: where that ring's are no longer wanted, a chunk past
/// its hand-over (578 cells for 514).
pub const RING_IN: f32 = 1.125;

impl Card {
    /// The card as a ring with cells `cell` cm wide holds it, if it does.
    /// With distance fewer cards are drawn, each as much larger about
    /// its middle as covers what is left out: the same sprays, fewer and
    /// larger, so that a crown keeps its look. Beyond, the crown is its
    /// mass alone.
    ///
    /// How many and how large goes by the distance, not by the ring
    /// (`Card::fewer`, and the same in mesh.wgsl): a ring holds the
    /// cards that are drawn at its near side, each as large as it is
    /// drawn at its far side, and the shader draws them smaller nearer.
    /// (By the ring, a crown 20 m off went at one step from all its
    /// sprays to half of them, each twice the area, as the ring of 4 cm
    /// took it over from that of 8 cm, and back only some steps further
    /// off, when the window let it go.)
    pub fn in_ring(&self, cell: f32) -> Option<Card> {
        // (How wide a pixel is at this ring's near side and at its far side.)
        let (near, far) = (RING_IN * cell / PIXELS, RING_OUT * 2.0 * cell / PIXELS);
        if cell > FOLIAGE_CELL || self.hash as f32 > 255.0 / Self::fewer(near) {
            return None;
        }
        let larger = Self::fewer(far).sqrt();
        Some(Card { foot: self.foot - self.along * (larger - 1.0) * 0.5, along: self.along * larger, across: self.across * larger, ..*self })
    }

    /// The card as it is drawn where a pixel is `pixel` cm wide, if it
    /// is: what the shader makes there of what the ring holds.
    pub fn seen_at(&self, pixel: f32) -> Option<Card> {
        let fewer = Self::fewer(pixel);
        if self.hash as f32 > 255.0 / fewer {
            return None;
        }
        let larger = fewer.sqrt();
        Some(Card { foot: self.foot - self.along * (larger - 1.0) * 0.5, along: self.along * larger, across: self.across * larger, ..*self })
    }

    /// One card in how many is drawn where a pixel is `pixel` cm wide
    /// (as `pixel_at` has it): all of them to 2.8 cm (14.5 m, at 1280 x
    /// 720), at life size, then fewer as the square of the distance: one
    /// in two at 4 cm, one in eight at 8 cm, where they dissolve into the
    /// mass.
    /// (First one in two from 10 m on: a tree walked up to changed its
    /// sprays from 40 m to 10 m. Then all of them to 20.56 m and one in
    /// four at twice that. This is to draw fewer: the wood of 100 has
    /// 5.89 M triangles in view for 7.43 M, 1144 MB on the graphics
    /// card for 1486, and a mesh pass of 2.18 ms for 2.72.)
    pub fn fewer(pixel: f32) -> f32 {
        (pixel * pixel / 8.0).clamp(1.0, 8.0)
    }
}

/// How wide on the screen (pixels) a cell of the next ring is where a
/// ring hands over to it, in the picture that the trees are made for:
/// what is baked of a tree for a ring, how thick its tubes are cut and
/// which leaf cards it keeps, is right for a pixel as wide as it is
/// there (`pixel_at`).
///
/// It is not how far the rings reach, which is asked for ring by ring
/// (`rings::set`). Where one ends nearer than that or further off, a
/// tree goes from each level to the next there all the same, each level
/// looks as it was baked, and nothing is baked again. (It was one
/// number for both, and another number was other trees: all of them
/// made again for it, and again for the one before.)
///
/// It was 2, with each ring's surface made from its own cells or the
/// next ring's. With cells two rings coarser (`mesh::COARSER`), 1.5:
/// from the ground at 1920 x 1080, one run each, 23.17 M triangles,
/// 1646 MB on the graphics card, a mesh pass of 2.93 ms and a load of
/// 18.2 s, where 2 gives 14.13 M, 1015 MB, 2.41 ms and 13.4 s, and 1
/// gives 48.67 M, 3459 MB, 4.63 ms and 40.2 s.
pub const PIXELS: f32 = 1.5;

/// How wide a pixel is (cm) where ring `l` ends, in that picture.
pub fn pixel_at(l: usize) -> f32 {
    2.0 * crate::world::rings::cell(l) as f32 / PIXELS
}

/// The size of a pixel (cm) between which leaf cards dissolve into the
/// mass of foliage behind them, before their leaves are a pixel wide and
/// sparkle (Karst's). mesh.wgsl drops the cards, light.wgsl's materials
/// give the mass its full colour.
pub const LEAVES_GO: (f32, f32) = (4.5, 7.5);

/// Where the mass of a crown fades in, in the ring whose cells are the
/// foliage's own (`fs`): from where a pixel is this many times as wide
/// as where the ring before it ends, to where it is whole. That ring has
/// no mass, only leaf cards; a tree is drawn by one or the other ring as
/// far as `TREE_KEPT` past where they meet, either way, and its crown
/// reaches further off than its nearest point, by which it is chosen.
/// (The mass faded in from 0.75 times as wide to 1.125, and was three
/// quarters drawn already where the ring took a tree over: a birch 56 m
/// off went at one step from its sprays alone, lit, to dark lumps with
/// the sprays on them, as the camera went back a few centimetres, and
/// back again some metres nearer. The camera going back 12 m through
/// where the rings meet for it, at 1289 x 721, at most 15 and 14 pixels
/// of it, in two runs, changed by more than 24 levels from one frame to
/// the next, for 193 and 166 so.)
pub const MASS_IN: (f32, f32) = (1.25, 1.6);

/// How wide the cells of a tree's foliage are (cm): finer than this, the
/// voxels say nothing of it. The ring with these cells is the last with
/// leaf cards and the first whose octree holds the masses: it is the one
/// in which the mass fades in, as a pixel goes from 1.25 to 1.6 times
/// as wide as where the ring before it ends (`MASS_IN`).
pub const FOLIAGE_CELL: f32 = 16.0;

/// By how many rings coarser than the foliage's own the rays read it near
/// the camera, where the rings are finer than it (`leaves_near` in
/// rays.wgsl): with cells of 32 cm it takes half the steps. A wood of
/// 100, light pass: 7.5 to 7.7 ms for 8.5 to 8.8 in July, 14.8 to 15.0
/// for 16.4 to 16.7 under the bare oaks of December (A B C C B A). On
/// shaded ground 413 pixels are more than 24 levels off the ring's own
/// cells, and two runs of one build 390 off each other. (Two rings
/// coarser: 6.7 to 6.8 ms and 14.4 to 14.5; 503 pixels, and 20 843 off
/// by more than 8 for 4 666.)
pub const NEAR_COARSER: u32 = 1;

/// Those cells (cm). Every plant of the land is held as far as them
/// (`LAYERS`), or its leaves cast no shadow near the camera.
pub const NEAR_LEAVES: i32 = (FOLIAGE_CELL as i32) << NEAR_COARSER;

/// How far out of a mass, in its radii, what it adds is still counted.
const REACH: f32 = 2.0;
/// How uneven the foliage's surface is made (cm each way), and how wide its unevenness (cm).
const UNEVEN: (f32, f32) = (22.0, 75.0);

/// A tree's foliage. Each mass is a soft ball: exp(-(q/r)^2) at `q`
/// from its middle, `r` its radii, so that alone its surface, where that
/// is 1/e, is the ellipsoid of those radii. The balls add up: two near
/// each other run into one. For cells `cell` cm wide the balls are
/// blurred by `blur(cell)`: radii sqrt(r^2 + blur^2), and less high by
/// as much as keeps a mass alone its volume. What is thin for the cells
/// rounds off and runs into what is next to it, and the crown stays.
pub struct Foliage {
    /// The middle of each mass and how far it reaches each way.
    masses: Vec<(Vec3, Vec3)>,
    seed: u32,
    /// By how many quarters of a turn the masses are turned from where they grew (`Skeleton::turned`): their unevenness is turned with them.
    turn: u8,
    /// How the masses are turned and moved from where they grew, if they lie (`Skeleton::posed`): their radii are still told as they grew.
    laid: Option<(glam::Mat3, Vec3)>,
    /// The box all of it is in.
    bounds: Option<(Vec3, Vec3)>,
    /// The masses as the rings with wider cells than `FOLIAGE_CELL` take them (`lumps`), by the ring: made when first asked for.
    lumps: [std::sync::OnceLock<Vec<Lump>>; crate::world::rings::RINGS],
    /// The formula on a grid of `FOLIAGE_CELL`, from `bounds.0`: for the rings with cells that wide and finer. Made when first asked for. (A byte a point, 127 for two cells out: a quarter of a centimetre a step.)
    grid: std::sync::OnceLock<([usize; 3], Vec<i8>)>,
}

/// A mass as a ring takes it, blurred for its cells: its middle, how
/// far it reaches each way, how high the formula is at its middle,
/// and its least radius. Or several masses that the blur has made one.
struct Lump {
    middle: Vec3,
    wide: Vec3,
    high: f32,
    least: f32,
}

/// Masses are made one where their middles are in the same cube this much of the blur wide (`Foliage::lumps`).
const MERGED: f32 = 0.5;

/// How much the masses are blurred for cells this wide (cm).
fn blur(cell: f32) -> f32 {
    if cell > FOLIAGE_CELL { cell * 0.5 } else { 0.0 }
}

/// Smooth noise from -0.5 to 0.5, with features `wide` cm wide.
fn uneven(seed: u32, p: Vec3, wide: f32) -> f32 {
    let q = p / wide;
    let (first, f) = (q.floor(), q - q.floor());
    let f = f * f * (3.0 - 2.0 * f);
    let corner = |c: usize| {
        let at = (first + Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32)).as_ivec3();
        let mut h = seed ^ (at.x as u32).wrapping_mul(0x9E37_79B1) ^ (at.y as u32).wrapping_mul(0x85EB_CA77) ^ (at.z as u32).wrapping_mul(0xC2B2_AE3D);
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
        ((h ^ h >> 15) >> 8) as f32 / (1 << 24) as f32
    };
    let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
    let x: [f32; 4] = std::array::from_fn(|i| along(corner(i * 2), corner(i * 2 + 1), f.x));
    along(along(x[0], x[1], f.y), along(x[2], x[3], f.y), f.z) - 0.5
}

/// How far something reaches along each axis of the world that reaches `radii` along its own: the box round an ellipsoid turned as `laid` says.
fn upright(laid: &Option<(glam::Mat3, Vec3)>, radii: Vec3) -> Vec3 {
    laid.map_or(radii, |(turn, _)| {
        let squares = |v: Vec3| v * v;
        (squares(turn.x_axis * radii.x) + squares(turn.y_axis * radii.y) + squares(turn.z_axis * radii.z)).powf(0.5)
    })
}

impl Foliage {
    fn new(masses: Vec<(Vec3, Vec3)>, seed: u32) -> Foliage {
        Foliage::laid(masses, seed, 0, None)
    }

    fn laid(masses: Vec<(Vec3, Vec3)>, seed: u32, turn: u8, laid: Option<(glam::Mat3, Vec3)>) -> Foliage {
        let far = 2.0 * FOLIAGE_CELL;
        let bounds = (!masses.is_empty()).then(|| {
            let lo = masses.iter().map(|(c, r)| *c - upright(&laid, *r)).fold(Vec3::MAX, Vec3::min) - far - UNEVEN.0;
            let hi = masses.iter().map(|(c, r)| *c + upright(&laid, *r)).fold(Vec3::MIN, Vec3::max) + far + UNEVEN.0;
            // (Whole cells of the grid.)
            (lo, lo + ((hi - lo) / FOLIAGE_CELL).ceil() * FOLIAGE_CELL)
        });
        Foliage { masses, seed, turn, laid, bounds, lumps: Default::default(), grid: std::sync::OnceLock::new() }
    }

    /// The box all the foliage is in, if there is any, for the rings with cells of `FOLIAGE_CELL` and finer. (For wider cells it is `reach(cell)` more each way.)
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// How much further than `bounds` the foliage may go for cells `cell` cm wide.
    pub fn reach(cell: f32) -> f32 {
        blur(cell) * REACH
    }

    /// The masses as a ring with cells `cell` cm wide takes them: each
    /// blurred (`blur`), and those the blur has run together made one.
    ///
    /// Blurred, a mass is at least half a cell wide every way, and the
    /// masses of a twig's leaves are many to a cell of a far ring: a
    /// fir's 1356 were each gone through for every chunk it is in.
    /// Those whose middles are in the same cube `MERGED` of the blur
    /// wide are added up: one at the middle of them all, as high as
    /// their sum, as wide as they are on average. (For cells of
    /// `FOLIAGE_CELL` and finer nothing is blurred and none are.)
    fn lumps(&self, cell: f32) -> Vec<Lump> {
        let blur = blur(cell);
        let alone = self.masses.iter().map(|(c, r)| {
            let wide = (*r * *r + blur * blur).powf(0.5);
            // (Lower by as much as keeps a mass alone its volume: a true blur makes it lower still, and a far tree vanish.)
            let high = ((r.x * r.y * r.z / (wide.x * wide.y * wide.z)).powf(2.0 / 3.0) - 1.0).exp();
            Lump { middle: *c, wide, high, least: wide.min_element() }
        });
        if blur == 0.0 {
            return alone.collect();
        }
        // (In the order the masses come in, so that the same tree gives the same list.)
        let mut places = std::collections::HashMap::new();
        let mut lumps: Vec<Lump> = Vec::new();
        for lump in alone {
            let cube = (lump.middle / (blur * MERGED)).floor().as_ivec3();
            let at = *places.entry(cube).or_insert(lumps.len());
            if at == lumps.len() {
                lumps.push(Lump { middle: lump.middle * lump.high, wide: lump.wide * lump.high, least: lump.least * lump.high, ..lump });
            } else {
                let sum = &mut lumps[at];
                (sum.middle, sum.wide, sum.least, sum.high) = (sum.middle + lump.middle * lump.high, sum.wide + lump.wide * lump.high, sum.least + lump.least * lump.high, sum.high + lump.high);
            }
        }
        lumps.into_iter().map(|sum| Lump { middle: sum.middle / sum.high, wide: sum.wide / sum.high, least: sum.least / sum.high, high: sum.high }).collect()
    }

    /// The formula at the points from `lo`, every `step` cm, `n` of them
    /// along each axis, for cells `cell` cm wide: how far each is from the
    /// surface (cm, negative inside; `far` where it is further out than
    /// can be told). A mass is added only to the points it reaches.
    fn sampled(&self, cell: f32, lo: Vec3, step: f32, n: [usize; 3], far: f32) -> Vec<f32> {
        // (For each point: the sum, and the sum times the least radius of what made it.)
        let mut sum = vec![(0.0f32, 0.0f32); n[0] * n[1] * n[2]];
        // (The ring's own list of them, kept, if its cells are a ring's.)
        let ring = cell.log2().round() as usize;
        let made;
        let lumps = if ring < self.lumps.len() && cell == (1u32 << ring) as f32 {
            self.lumps[ring].get_or_init(|| self.lumps(cell))
        } else {
            made = self.lumps(cell);
            &made
        };
        for Lump { middle, wide, high, least } in lumps {
            let far_out = upright(&self.laid, *wide) * REACH;
            let from = ((*middle - far_out - lo) / step).ceil().max(Vec3::ZERO);
            let to = ((*middle + far_out - lo) / step).floor().min(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) - 1.0);
            if to.cmplt(from).any() {
                continue;
            }
            for y in from.y as usize..=to.y as usize {
                for z in from.z as usize..=to.z as usize {
                    for x in from.x as usize..=to.x as usize {
                        let off = lo + Vec3::new(x as f32, y as f32, z as f32) * step - *middle;
                        let q = self.laid.map_or(off, |(turn, _)| turn.transpose() * off) / *wide;
                        let u = q.length_squared();
                        if u < REACH * REACH {
                            let g = high * (-u).exp();
                            let at = &mut sum[x + n[0] * (z + n[2] * y)];
                            *at = (at.0 + g, at.1 + g * least);
                        }
                    }
                }
            }
        }
        // (The unevenness goes as the cells come to cover it.)
        let rough = UNEVEN.0 * (-(cell / UNEVEN.1).powi(2)).exp();
        sum.iter()
            .enumerate()
            .map(|(i, &(g, weighed))| {
                if g < 0.05 {
                    return far;
                }
                // (For one mass alone, how far from its ellipsoid along its least radius; inside, the same the other way.)
                let level = -g.ln();
                let d = (level.abs().sqrt() * level.signum() - 1.0) * weighed / g;
                if rough < 0.5 || d.abs() > far + rough {
                    return d.clamp(-far, far);
                }
                let p = lo + Vec3::new((i % n[0]) as f32, (i / (n[0] * n[2])) as f32, (i / n[0] % n[2]) as f32) * step;
                let p = self.laid.map_or(p, |(turn, shift)| turn.transpose() * (p - shift));
                (d + uneven(self.seed, turned(p, 4 - self.turn % 4), UNEVEN.1) * 2.0 * rough).clamp(-far, far)
            })
            .collect()
    }

    /// How far `p` is from the foliage's surface, as a ring with cells `cell` cm wide is to see it: in cm, negative inside, and no further than two cells is told.
    #[allow(dead_code)]
    pub fn distance(&self, cell: f32, p: Vec3) -> f32 {
        let mut found = 2.0 * cell.max(FOLIAGE_CELL);
        self.near(cell, p, p, cell.max(1.0), &mut |_, _, d| found = d);
        found
    }

    /// Can any point of the box from `lo` to `hi` be inside the foliage
    /// or less than `cell` cm out of it? (Never no when one is: for
    /// cells wider than `FOLIAGE_CELL` it goes by the foliage's box.)
    pub fn touches(&self, cell: f32, lo: Vec3, hi: Vec3) -> bool {
        let Some((first, last)) = self.bounds else { return false };
        let reach = Self::reach(cell);
        if lo.cmpgt(last + reach).any() || hi.cmplt(first - reach).any() {
            return false;
        }
        if cell > FOLIAGE_CELL {
            return true;
        }
        // (The grid's cells the box is in, as `near` goes through them.)
        let wide = FOLIAGE_CELL;
        let (points, grid) = self.fine();
        let from = ((lo - first) / wide).floor().as_ivec3().max(glam::IVec3::ZERO);
        let to = (((hi - first) / wide).floor().as_ivec3() + 1).min(glam::IVec3::from_array(points.map(|n| n as i32)) - 1);
        let level = (cell / (2.0 * wide) * 127.0).ceil() as i8;
        (from.y..=to.y).any(|y| (from.z..=to.z).any(|z| (from.x..=to.x).any(|x| grid[x as usize + points[0] * (z as usize + points[2] * y as usize)] < level)))
    }

    /// The formula on a grid of `FOLIAGE_CELL` from the box's first corner (see `grid`), made when first asked for.
    fn fine(&self) -> &([usize; 3], Vec<i8>) {
        let (first, last) = self.bounds.unwrap();
        let (wide, far) = (FOLIAGE_CELL, 2.0 * FOLIAGE_CELL);
        self.grid.get_or_init(|| {
            let points = ((last - first) / wide).round().to_array().map(|n| n as usize + 1);
            (points, self.sampled(wide, first, wide, points, far).into_iter().map(|d| (d / far * 127.0).round() as i8).collect())
        })
    }

    /// Calls `found` for the points from `lo`, every `step` cm along each
    /// axis, as far as `hi`, that are inside the foliage or less than
    /// `cell` cm out of it: which point (how many steps along each axis)
    /// and how far it is from the surface (see `distance`). Or which
    /// first point and how many after it along x, all that far or more.
    pub fn near(&self, cell: f32, lo: Vec3, hi: Vec3, step: f32, found: &mut dyn FnMut([usize; 3], usize, f32)) {
        let Some((first, last)) = self.bounds else { return };
        if cell > FOLIAGE_CELL {
            // The formula itself, at the points that are in the box.
            let reach = Self::reach(cell);
            let a = ((first - reach - lo) / step).ceil().max(Vec3::ZERO);
            let b = ((last + reach - lo) / step).floor().min(((hi - lo) / step + 1e-3).floor());
            if b.cmplt(a).any() {
                return;
            }
            let n = (b - a + 1.0).to_array().map(|v| v as usize);
            let d = self.sampled(cell, lo + a * step, step, n, 2.0 * cell);
            for (i, &d) in d.iter().enumerate().filter(|(_, d)| **d < cell) {
                found([a.x as usize + i % n[0], a.y as usize + i / (n[0] * n[2]), a.z as usize + i / n[0] % n[2]], 1, d);
            }
            return;
        }
        // From the grid, by its cells: those wholly outside are passed
        // over, so that what it costs follows the foliage's surface, not
        // the box.
        let wide = FOLIAGE_CELL;
        let far = 2.0 * wide;
        let (points, grid) = self.fine();
        let read = |x: i32, y: i32, z: i32| {
            if x < 0 || y < 0 || z < 0 || x >= points[0] as i32 || y >= points[1] as i32 || z >= points[2] as i32 {
                return far;
            }
            grid[x as usize + points[0] * (z as usize + points[2] * y as usize)] as f32 * (far / 127.0)
        };
        let from = ((lo - first) / wide).floor().as_ivec3().max(glam::IVec3::splat(-1));
        let to = ((hi - first) / wide).floor().as_ivec3().min(glam::IVec3::from_array(points.map(|n| n as i32)) - 1);
        for gy in from.y..=to.y {
            for gz in from.z..=to.z {
                for gx in from.x..=to.x {
                    let corners: [f32; 8] = std::array::from_fn(|c| read(gx + (c & 1) as i32, gy + (c >> 1 & 1) as i32, gz + (c >> 2) as i32));
                    if corners.iter().all(|&d| d >= cell) {
                        continue;
                    }
                    // A cell of the grid a ring's cell and more inside at every
                    // corner is as deep at every point in it: none of them is
                    // worked out, and they are given a row at a time, with the
                    // least deep corner for them all.
                    let deep = corners.iter().copied().fold(f32::MIN, f32::max);
                    // The points in this cell of the grid (its far faces are the next cell's).
                    let corner = first + Vec3::new(gx as f32, gy as f32, gz as f32) * wide;
                    let a = ((corner - lo) / step).ceil().max(Vec3::ZERO);
                    let b = ((corner + wide - lo) / step).ceil().min(((hi - lo) / step).floor() + 1.0);
                    for y in a.y as usize..b.y as usize {
                        for z in a.z as usize..b.z as usize {
                            if deep <= -cell && b.x > a.x {
                                found([a.x as usize, y, z], (b.x - a.x) as usize, deep);
                                continue;
                            }
                            for x in a.x as usize..b.x as usize {
                                let f = (lo + Vec3::new(x as f32, y as f32, z as f32) * step - corner) / wide;
                                let along = |a: f32, b: f32, f: f32| a + (b - a) * f;
                                let along_x: [f32; 4] = std::array::from_fn(|i| along(corners[i * 2], corners[i * 2 + 1], f.x));
                                let d = along(along(along_x[0], along_x[1], f.y), along(along_x[2], along_x[3], f.y), f.z);
                                if d < cell {
                                    found([x, y, z], 1, d);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The wood round a part, as a ring writes it.
pub struct Stick {
    pub a: Vec3,
    pub b: Vec3,
    pub ra: f32,
    pub rb: f32,
    /// The part's direction, as the wood's cells keep it.
    pub axis: u8,
    /// What its bark is (a material).
    pub bark: u8,
    /// How far round where it meets the wood written before it the two run into each other (cm): nothing along a limb, most where one leaves another at a wide angle.
    pub blend: f32,
    pub cut: Option<Arc<Cut>>,
}

impl Stick {
    /// Roughly how far `p` is from the wood's surface, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        let round = (p - self.a - ab * t).length() - (self.ra + (self.rb - self.ra) * t);
        self.cut.as_ref().map_or(round, |cut| cut.distance(p).max(round))
    }
}

impl Cut {
    /// How far `p` is into what was cut away, negative where it is wood still.
    fn distance(&self, p: Vec3) -> f32 {
        let holes = self.holes.iter().map(|&(at, r)| r - (p - at).length());
        self.ends.iter().map(|&(at, out)| (p - at).dot(out)).chain(holes).fold(f32::MIN, f32::max)
    }
}

/// How many steps each of the two numbers of a direction's byte takes (sent to the shaders, which read the byte back).
pub const AXIS_STEPS: (f32, f32) = (14.0, 15.0);

/// A direction in a byte, either way round (a part's axis has no front): never 0, which is no direction. It comes back within some 8 degrees.
pub fn axis_code(d: Vec3) -> u8 {
    let d = if d.y < 0.0 { -d } else { d } / (d.x.abs() + d.y.abs() + d.z.abs());
    let to = |v: f32, steps: f32| ((v * 0.5 + 0.5) * steps).round();
    1 + to(d.x + d.z, AXIS_STEPS.0) as u8 + 16 * to(d.x - d.z, AXIS_STEPS.1) as u8
}

/// The direction `axis_code` kept.
pub fn axis_of(code: u8) -> Vec3 {
    let (u, v) = (((code - 1) % 16) as f32 / AXIS_STEPS.0 * 2.0 - 1.0, (code / 16) as f32 / AXIS_STEPS.1 * 2.0 - 1.0);
    let (x, z) = ((u + v) * 0.5, (u - v) * 0.5);
    Vec3::new(x, (1.0 - x.abs() - z.abs()).max(0.0), z).normalize()
}

struct Rng(u32);

impl Rng {
    /// From 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    fn between(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + (hi - lo) * self.next()
    }

    /// Any way, no longer than 1.
    fn any_way(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.next(), self.next(), self.next()) * 2.0 - 1.0;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

struct Growing {
    form: Form,
    rng: Rng,
    age: f32,
    parts: Vec<Part>,
    /// For an oak's kind of crown.
    crown: Crown,
}

impl Growing {
    /// A limb of `order`, from `start` (a point of part `parent`'s axis) toward `dir`, with all it carries.
    fn limb(&mut self, order: usize, parent: Option<u32>, start: Vec3, dir: Vec3, length: f32, r0: f32) {
        let (pieces, rise, wander, sweep, tip) = {
            let h = &self.form.orders[order];
            (h.pieces, h.rise, h.wander, h.sweep, h.tip)
        };
        // (The side it sweeps to: across its way and level, the same all along it, so that it is one curve and not a wavering line. Any way across, it could be downward, and undid the rise.)
        let aside = if sweep == 0.0 { Vec3::ZERO } else { dir.cross(Vec3::Y).normalize_or(Vec3::X) * sweep * if self.rng.next() < 0.5 { 1.0 } else { -1.0 } * self.rng.between((0.5, 1.0)) };
        let (mut at, mut dir, mut last) = (start, dir, parent);
        let first = self.parts.len();
        for k in 0..pieces {
            dir = (dir + (Vec3::Y * rise + aside + self.rng.any_way() * wander) / pieces as f32).normalize();
            let end = at + dir * length / pieces as f32;
            let radius = |t: f32| r0 * (1.0 + (tip - 1.0) * t);
            self.parts.push(Part { parent: last, a: at, b: end, ra: radius(k as f32 / pieces as f32), rb: radius((k + 1) as f32 / pieces as f32), order: order as u8, leaves: None });
            (at, last) = (end, Some(self.parts.len() as u32 - 1));
        }
        if order + 1 == ORDERS {
            // A twig: foliage round its end.
            let r = self.form.clump * (0.8 + 0.4 * self.rng.next());
            self.parts.last_mut().unwrap().leaves = Some((at, Vec3::new(r, r * self.form.flat, r)));
            return;
        }
        // The limbs it carries: spread along it to its tip, each a turn of the golden angle round it from the one before, and one that carries on from its tip.
        let (children, from) = (self.form.orders[order].children, self.form.orders[order].from);
        let count = ((self.rng.between((children.0 as f32, children.1 as f32 + 1.0)) * (0.5 + 0.5 * self.age)) as u32).max(1);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for c in 0..=count {
            let tip_child = c == count;
            let u = if tip_child { 1.0 } else { from + (1.0 - from) * (c as f32 + self.rng.next()) / count as f32 };
            let piece = ((u * pieces as f32) as usize).min(pieces as usize - 1);
            let on = self.parts[first + piece];
            let f = u * pieces as f32 - piece as f32;
            let (here, r_here, axis) = (on.a.lerp(on.b, f), on.ra + (on.rb - on.ra) * f, (on.b - on.a).normalize());
            let next = &self.form.orders[order + 1];
            let (angle, share, thick) = (self.rng.between(next.angle) * if tip_child { 0.3 } else { 1.0 }, self.rng.between(next.length), next.thick);
            let side = axis.any_orthonormal_vector();
            let spin = turn + c as f32 * 2.399_963 + self.rng.next() * 0.6;
            let out = side * spin.cos() + axis.cross(side) * spin.sin();
            let way = axis * angle.cos() + out * angle.sin();
            let reach = length * share * (1.0 - self.form.narrowing * u).max(0.08);
            self.limb(order + 1, Some((first + piece) as u32), here, way, reach, r_here * thick);
        }
    }
}

/// What share of a limb's thickness each of the limbs it divides into takes, as a power of its share of the twigs: at 1 their diameters add up to the limb's, at 0.5 their sections do, which is about how wood divides; a little under, the two together are somewhat more wood than what they leave, as at a real fork, which is swollen (at 0.5, with what a limb thins along its length, a divided limb looked starved). (Karst had 0.42, and limbs that came out of a trunk nearly as thick as it; at 0.8 five limbs left a trunk each a quarter as thick as it, a pole ending in a broom.)
const SHARE: f32 = 0.44;

/// How far an oak's crown reaches sideways and how big its leaf masses are, of its height (Karst's).
const OAK_REACH: f32 = 0.64;
const OAK_PAD: f32 = 0.085;
/// The numbers of an oak's kind of crown (`Growing::oak`): a cherry's is grown the same way.
#[derive(Clone, Copy)]
struct Crown {
    /// How many places foliage is grown to on a full-grown tree, and the most great limbs.
    places: f32,
    limbs: usize,
    /// How big a leaf mass is, and how far the crown reaches sideways, of the height.
    pad: f32,
    reach: f32,
    /// How high the first limb leaves, of the height, and at the least on a full-grown tree (cm).
    fork: (f32, f32),
    fork_least: f32,
    /// How far the trunk leans, in its own radius, and how far a limb's middle is pushed aside, of its length.
    lean: f32,
    crook: f32,
    roots: Roots,
}

/// (The first limb leaves over a walker's head: at 1.7 to 2.4 m the trunk was a stump under its limbs.)
const OAK: Crown = Crown { places: 30.0, limbs: 5, pad: OAK_PAD, reach: OAK_REACH, fork: (0.19, 0.26), fork_least: 380.0, lean: 0.25, crook: 0.2, roots: ROOTS_OAK };
/// A cherry, after the old ones of Japanese river banks: a dark trunk
/// that leans and divides low, at 1 to 2 m, into a few heavy limbs
/// that wind outward more than upward and fork again and again; a
/// crown wider than the tree is tall, of many small masses.
const CHERRY: Crown = Crown { places: 30.0, limbs: 5, pad: 0.062, reach: 0.82, fork: (0.13, 0.2), fork_least: 110.0, lean: 0.55, crook: 0.34, roots: ROOTS_CHERRY };
/// How far up the trunk one great limb of an oak leaves after another, of the tree's height, at the least.
const FORK_APART: f32 = 0.07;
/// How much a great limb begins the way the trunk was running (1: quite; the limbs further out: `ALONG`).
const FORK_ALONG: f32 = 0.9;
const ALONG: f32 = 0.5;

impl Growing {
    /// A way along the ground, of length 1.
    fn around(&mut self) -> Vec3 {
        let a = self.rng.next() * std::f32::consts::TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    }

    /// Straight parts from `a` to `b`, bent toward `ctrl`, tapering from `ra` to `rb`, the first on `parent`. The last of them.
    #[allow(clippy::too_many_arguments)]
    fn bent(&mut self, parent: Option<u32>, a: Vec3, ctrl: Vec3, b: Vec3, ra: f32, rb: f32, pieces: u32, order: u8) -> u32 {
        let at = |k: u32| {
            let u = k as f32 / pieces as f32;
            a.lerp(ctrl, u).lerp(ctrl.lerp(b, u), u)
        };
        let mut last = parent;
        for k in 0..pieces {
            let radius = |k: u32| ra + (rb - ra) * k as f32 / pieces as f32;
            self.parts.push(Part { parent: last, a: at(k), b: at(k + 1), ra: radius(k), rb: radius(k + 1), order, leaves: None });
            last = Some(self.parts.len() as u32 - 1);
        }
        last.unwrap()
    }

    /// The roots that show: each begins inside the foot as a ridge down
    /// the trunk's flank (Karst's), then runs out along the ground half
    /// buried, bending as it goes, and sinks into the soil; a long one
    /// divides on the way, in two unequal roots that part (`root`). How
    /// many, how long, how thick and how crooked is the species' own
    /// (`Roots`). No two of a tree are the same size, and they do not
    /// leave it at even angles.
    /// (They were Karst's: straight, of nearly one size, evenly round the
    /// foot, and the same for every species: a starfish.)
    fn roots(&mut self, girth: f32, habit: Roots, on: u32) {
        let count = self.rng.between(habit.count) as u32;
        let turn = self.rng.next() * std::f32::consts::TAU;
        for k in 0..count {
            let spin = turn + (k as f32 + self.rng.between((-0.42, 0.42))) * std::f32::consts::TAU / count as f32;
            let out = Vec3::new(spin.cos(), 0.0, spin.sin());
            let side = Vec3::new(-out.z, 0.0, out.x);
            let big = self.rng.between((0.5, 1.3));
            let (thick, reach) = (girth * habit.thick * (0.55 + 0.45 * big), girth * self.rng.between(habit.reach) * big);
            let start = out * girth * 0.45 + Vec3::Y * girth * habit.flare * self.rng.between((0.8, 1.3));
            // (Its middle at the ground's own height from the heel on: half of it shows. At 0.3 of its thickness over the ground, and 0.6 where it bent, a root lay on the soil.)
            let heel = out * girth * 1.15;
            let ridge = self.bent(Some(on), start, start.lerp(heel, 0.6) - out * girth * 0.1, heel, thick, thick, 2, ROOT);
            let run = (out + side * self.rng.between((-0.5, 0.5))).normalize();
            // (A small root does not divide as often as a great one.)
            let forks = if big < 0.8 { habit.forks.saturating_sub(1) } else { habit.forks };
            self.root(ridge, heel, thick, run, reach, forks, habit.crook);
        }
    }

    /// A root from `at`, the end of part `from`, along the ground toward
    /// `dir` for `len` cm, bending to one side by `crook` of its length;
    /// if it has `forks` left it divides half way, into one that goes on
    /// and a thinner, shorter one that leaves it at an angle.
    fn root(&mut self, from: u32, at: Vec3, thick: f32, dir: Vec3, len: f32, forks: u32, crook: f32) {
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        let swing = self.rng.between((-1.0, 1.0)) * crook;
        // (Where it is heading once round the bend: back across its first line.)
        let after = (dir - side * swing * self.rng.between((0.6, 1.4))).normalize();
        let over = at + dir * len * 0.25 + side * len * swing * 0.4;
        if forks == 0 {
            let end = at + dir * len * 0.5 + side * len * swing * 0.5 + after * len * 0.5 - Vec3::Y * thick * 1.5;
            self.bent(Some(from), at, over, end, thick, (thick * 0.2).max(1.5).min(thick), 4, ROOT);
            return;
        }
        // (And a little deeper at each fork.)
        let mid = at + dir * len * 0.45 + side * len * swing * 0.5 - Vec3::Y * thick * 0.15;
        let first = self.bent(Some(from), at, over, mid, thick, thick * 0.78, 3, ROOT);
        let part = self.rng.between((0.5, 0.95)) * if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
        let turned = |d: Vec3, by: f32| Vec3::new(d.x * by.cos() - d.z * by.sin(), 0.0, d.x * by.sin() + d.z * by.cos());
        // (Each nearly as long again as the root before them: at half that the ends of a root were a claw.)
        let (on, off) = (self.rng.between((0.75, 1.0)), self.rng.between((0.5, 0.85)));
        self.root(first, mid, thick * 0.78, turned(after, -part * 0.3), len * on, forks - 1, crook);
        self.root(first, mid, thick * 0.55, turned(after, part), len * off, forks - 1, crook);
    }

    /// An old field oak, as Karst grew it: a short massive trunk that
    /// divides low into a few great limbs; these fork again and again,
    /// crookedly, out to a dome wider than the tree is tall. The crown is
    /// grown backwards: first the places on the dome where foliage should
    /// be, then limbs that divide until each place has its own twig.
    fn oak(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let crown = self.crown;
        let fork_h = (height * self.rng.between(crown.fork)).max(crown.fork_least * age);
        let fork = Vec3::Y * fork_h;
        // The trunk: wider toward the soil, and not quite straight.
        let lean = self.around() * girth * crown.lean;
        // (A bell: wider and wider toward the soil.)
        let foot = self.bent(None, Vec3::ZERO - Vec3::Y * 20.0, Vec3::Y * girth * 0.7, Vec3::Y * girth * 1.6, girth * 1.4, girth * 1.02, 2, 0);
        // (To where its first limb leaves it; from there on see below.)
        let first_limb = fork * 0.68 + lean;
        // (Bent a little on its way, about a point between its two ends.
        // It was bent about a point six tenths of the way from the soil
        // to its end, which on a tree whose first limb is low is under
        // where it begins: its first piece ran 5 cm sideways, and wood
        // swells where a part turns from the one before (`blend`). That
        // made a barrel of the foot, with a shoulder round it.)
        let begins = Vec3::Y * girth * 1.6;
        let trunk = self.bent(Some(foot), begins, begins.lerp(first_limb, 0.5) - lean * 0.2, first_limb, girth * 1.02, girth * 0.9, 3, 0);
        if age > 0.45 {
            self.roots(girth, crown.roots, foot);
        }
        // The places on the dome, evenly spread (a spiral), from a little over the fork up to the top; and some more over the top, where the spiral leaves few.
        let n = ((crown.places * age.powf(1.5)) as usize).clamp(5, (crown.places * 1.27) as usize);
        let (rx, ry) = (height * crown.reach * (0.75 + 0.25 * age), height - fork_h);
        let turn = self.rng.next() * std::f32::consts::TAU;
        let squash = self.rng.between((0.85, 1.0));
        let mut ends: Vec<(f32, Vec3)> = (0..n + n / 4)
            .map(|i| {
                let top = i >= n;
                let az = turn + i as f32 * 2.399_963 + self.rng.between((-0.5, 0.5));
                let y = if top { self.rng.between((0.72, 0.98)) } else { 0.14 + 0.86 * (i as f32 + self.rng.next()) / n as f32 };
                let flat = (1.0 - y * y).max(0.0).sqrt() * if top { self.rng.between((0.25, 0.9)) } else { 1.0 };
                let k = self.rng.between((0.7, 1.0));
                (az.rem_euclid(std::f32::consts::TAU), fork + Vec3::new(az.cos() * flat * rx, y * ry * 0.96, az.sin() * flat * rx * squash) * k)
            })
            .collect();
        let n = ends.len();
        // The great limbs: each takes a sector of the dome.
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let limbs = ((n as f32 / 6.0).round() as usize).clamp(2, crown.limbs);
        let all: Vec<Vec3> = ends.iter().map(|e| e.1).collect();
        // They do not all leave the trunk at its top, which made a pole
        // ending in a broom: the lowest-reaching leave it lowest, one
        // after another, and the one that reaches highest is the trunk
        // going on. And the wood is conserved: where a limb leaves, its
        // section and that of the trunk above it add up to the trunk's
        // below (each has the share of its twigs), so the trunk steps in
        // as its limbs go and ends as thick as the limb it becomes. It
        // leans away from each limb a little, as a fork does.
        let middle = |s: &[Vec3]| s.iter().copied().sum::<Vec3>() / s.len() as f32;
        let mut sectors: Vec<Vec<Vec3>> = all.chunks(n.div_ceil(limbs)).map(|s| s.to_vec()).collect();
        sectors.sort_by(|a, b| middle(a).y.total_cmp(&middle(b).y));
        let count = sectors.len();
        let between = (fork_h * 0.95 - first_limb.y).max(girth) / (count - 1).max(1) as f32;
        let (mut on, mut at, mut r, mut left) = (trunk, first_limb, girth * 0.9, n);
        // (The way the trunk is running where the next limb leaves it.)
        let mut running = Vec3::Y;
        for (i, mut sector) in sectors.into_iter().enumerate() {
            let c = middle(&sector);
            let leader = i + 1 == count;
            let out = ((c - at) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(Vec3::X);
            let share = sector.len() as f32 / left as f32;
            let first = self.parts.len();
            // The body of the crown: one mass a limb, set back from the dome, that the masses at the twig ends stand out from as lumps.
            let body = (sector.len() >= 3).then(|| {
                let reach = sector.iter().map(|e| (*e - c).length()).fold(0.0, f32::max);
                (c.lerp(fork + Vec3::Y * ry * 0.5, 0.3), Vec3::new(reach * 0.42, (reach * 0.34).min(ry * 0.3), reach * 0.42))
            });
            if leader {
                self.oak_limb(on, at, r, &mut sector, height, running, 1, FORK_ALONG);
            } else {
                // A fork: the limb and the trunk above it both go on the
                // way the trunk was running, and bend apart from there,
                // the limb out and the trunk away from it, the more the
                // larger the limb. (The limb left at an angle and the
                // trunk went on nearly straight, all its limbs within
                // the last third of it: seen from under the tree, a
                // post with sticks set in its top.)
                self.oak_limb(on, at, r * share.powf(SHARE), &mut sector, height, running, 1, FORK_ALONG);
                let above = r * (1.0 - share).powf(SHARE);
                let rise = between.max(height * FORK_APART);
                let next = at + (Vec3::Y * 0.7 + running * 0.3 - out * 0.55 * share.sqrt()).normalize() * rise;
                let ctrl = at + running * rise * 0.5;
                // (Thinning from the one to the other over its length: no step where the limb left.)
                let last = self.bent(Some(on), at, ctrl, next, r, above, 3, 0);
                running = (next - ctrl).normalize_or(Vec3::Y);
                (on, at, r, left) = (last, next, above, left - sector.len());
            }
            self.parts[first].leaves = body;
        }
    }

    /// A bush, as Karst grew it: stems from one stub in the ground, each
    /// to its mass of leaves, in one of three habits: a rounded shrub, a
    /// low spreading one, and a taller one on bare leaning stems with two
    /// masses at the top of each.
    fn bush(&mut self, height: f32, habit: u32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 4.0, 4.0, 1, 0);
        let stems = match habit { 0 => (6.0, 10.0), 1 => (5.0, 9.0), _ => (4.0, 7.0) };
        for _ in 0..self.rng.between(stems) as u32 {
            if habit == 2 {
                let tall = height * 1.7;
                let top = self.around() * tall * self.rng.between((0.15, 0.45)) + Vec3::Y * tall * self.rng.between((0.65, 1.0));
                let elbow = top * 0.5 + self.around() * tall * 0.06;
                let stem = self.bent(Some(stub), Vec3::ZERO, elbow, top, 3.6, 2.6, 4, 2);
                for _ in 0..2 {
                    let rc = tall * self.rng.between((0.10, 0.17));
                    let c = top + self.around() * rc * 0.8 - Vec3::Y * rc * self.rng.between((0.0, 0.9));
                    let radii = Vec3::new(rc * self.rng.between((0.8, 1.3)), rc * self.rng.between((0.6, 0.9)), rc * self.rng.between((0.8, 1.3)));
                    let twig = self.bent(Some(stem), top, top.lerp(c, 0.5) + Vec3::Y * rc * 0.15, c, 2.2, 1.2, 2, 3);
                    self.parts[twig as usize].leaves = Some((c, radii));
                }
                continue;
            }
            let (rc, c, radii);
            if habit == 0 {
                rc = height * self.rng.between((0.17, 0.30));
                c = self.around() * height * self.rng.between((0.0, 0.45)) + Vec3::Y * self.rng.between((rc * 0.5, height * 0.75));
                radii = Vec3::new(rc * self.rng.between((0.8, 1.3)), rc * self.rng.between((0.6, 0.95)), rc * self.rng.between((0.8, 1.3)));
            } else {
                rc = height * self.rng.between((0.20, 0.34));
                c = self.around() * height * self.rng.between((0.1, 0.95)) + Vec3::Y * rc * self.rng.between((0.25, 0.6));
                radii = Vec3::new(rc * self.rng.between((0.9, 1.4)), rc * 0.5, rc * self.rng.between((0.9, 1.4)));
            }
            // (Out along the ground a little, then up into its mass.)
            let stem = self.bent(Some(stub), Vec3::ZERO, c * Vec3::new(0.6, 0.25, 0.6), c, 2.5, 1.2, 3, 3);
            self.parts[stem as usize].leaves = Some((c, radii));
        }
    }

    /// A fern: one to three tufts from one stub, each a short stalk
    /// into a mass that its fronds fill (`cards`).
    fn fern(&mut self, height: f32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 3.0, 3.0, 1, 0);
        for _ in 0..self.rng.between((1.0, 3.99)) as u32 {
            let c = self.around() * height * self.rng.between((0.0, 0.6)) + Vec3::Y * height * 0.5;
            let radii = Vec3::new(height * self.rng.between((0.6, 0.8)), height * 0.5, height * self.rng.between((0.6, 0.8)));
            let stalk = self.bent(Some(stub), Vec3::ZERO, c * Vec3::new(0.5, 0.1, 0.5), c - Vec3::Y * height * 0.35, 1.6, 1.2, 2, 3);
            self.parts[stalk as usize].leaves = Some((c, radii));
        }
    }

    /// A creeping juniper: stems from one stub that run out along the
    /// ground, three to five times as far as it is high, each under
    /// flat masses of needles: a mat.
    fn juniper(&mut self, height: f32) {
        let stub = self.bent(None, -Vec3::Y * 8.0, -Vec3::Y * 2.0, Vec3::Y * 4.0, 4.0, 4.0, 1, 0);
        let stems = self.rng.between((7.0, 11.0)) as u32;
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.3, 0.3))) * std::f32::consts::TAU / stems as f32;
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            let len = height * self.rng.between((2.0, 4.0));
            let tip = out * len + Vec3::Y * height * self.rng.between((0.2, 0.45));
            let bend = self.around() * len * 0.15 + Vec3::Y * height * 0.12;
            let stem = self.bent(Some(stub), Vec3::ZERO, out * len * 0.5 + bend, tip, 3.0, 1.8, 4, 2);
            for k in 0..3 {
                let u = 0.3 + 0.7 * (k as f32 + self.rng.next()) / 3.0;
                let from = self.along(stem, 4, u);
                let rc = height * self.rng.between((0.55, 0.85));
                let c = from.1 + self.around() * rc * 0.5 + Vec3::Y * rc * 0.3;
                let radii = Vec3::new(rc * self.rng.between((1.0, 1.4)), rc * 0.45, rc * self.rng.between((1.0, 1.4)));
                self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * rc * 0.1, c, 2.0, c, radii);
            }
        }
    }

    /// The point `u` (0 to 1) of the way along the `pieces` parts that end with part `last` (`bent`): the part, the point, and how thick the wood is there.
    fn along(&self, last: u32, pieces: u32, u: f32) -> (u32, Vec3, f32) {
        let f = (u * pieces as f32).clamp(0.0, pieces as f32 - 1e-3);
        let id = last + 1 - pieces + f as u32;
        let part = &self.parts[id as usize];
        (id, part.a.lerp(part.b, f.fract()), part.ra + (part.rb - part.ra) * f.fract())
    }

    /// A twig from the point `on` of the wood, by `over`, to `to`, where it bears a mass of foliage of radii `radii` about `middle`.
    fn bearing(&mut self, on: (u32, Vec3, f32), over: Vec3, to: Vec3, thick: f32, middle: Vec3, radii: Vec3) {
        let thick = thick.min(on.2);
        let twig = self.bent(Some(on.0), on.1, over, to, thick, thick * 0.6, 2, 3);
        self.parts[twig as usize].leaves = Some((middle, radii));
    }

    /// A pine of the shore, as Karst grew it, after the red pines of
    /// Japanese gardens and coasts: a crooked trunk, bare for half its
    /// height; a few long boughs that leave nearly level and turn up at
    /// the end; and the needles in flat pads on top of them, like clouds.
    /// (A young one is straight, and clothed nearly to the ground.)
    fn pine(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let smooth = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let thick = |u: f32| (girth * (1.0 - 0.68 * u)).max(2.5);
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::ZERO, Vec3::Y * girth * 1.2, girth * 1.25, thick(0.0), 1, 0);
        // The trunk: four pieces, each off at its own slant, and bulging between.
        let (mut last, mut at, mut drift) = (foot, Vec3::Y * girth * 1.2, Vec3::ZERO);
        for k in 1..=4 {
            drift += self.around() * height * self.rng.between((0.02, 0.06)) * smooth(0.25, 0.8, age);
            let to = Vec3::Y * height * 0.86 * k as f32 / 4.0 + drift;
            let bulge = self.around() * height * 0.02;
            last = self.bent(Some(last), at, at.lerp(to, 0.5) + bulge, to, thick((k - 1) as f32 / 4.0), thick(k as f32 / 4.0), 3, 0);
            at = to;
        }
        let (trunk, top) = (last, at);
        self.roots(girth, ROOTS_PINE, foot);
        let w0 = height * 0.095;
        let pad = |g: &mut Growing, size: (f32, f32)| {
            let w = w0 * g.rng.between(size);
            Vec3::new(w * g.rng.between((1.15, 1.5)), w * g.rng.between((0.42, 0.55)), w * g.rng.between((1.15, 1.5)))
        };
        let n = ((self.rng.between((5.0, 9.0)).floor() * (0.5 + 0.5 * age)).round() as u32).max(5);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..n {
            let low = 0.48 - 0.30 * (1.0 - smooth(0.3, 0.75, age));
            let u = low + (0.95 - low) * (i as f32 + self.rng.next()) / n as f32;
            let on = self.along(trunk, 12, u);
            let az = turn + i as f32 * 2.399_963 + self.rng.between((-0.4, 0.4));
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            let len = height * self.rng.between((0.20, 0.34)) * (1.25 - u * 0.7);
            let mid = on.1 + out * len * 0.55 + Vec3::Y * len * self.rng.between((-0.08, 0.10));
            let tip = on.1 + out * len + Vec3::Y * len * self.rng.between((0.12, 0.28));
            let rb = (thick(u) * 0.5).max(3.0).min(on.2);
            let bough = self.bent(Some(on.0), on.1, mid, tip, rb, (rb * 0.6).max(2.6).min(rb), 3, 1);
            // The pad at its end, and smaller ones back along it and beside it.
            let radii = pad(self, (0.9, 1.25));
            self.parts[bough as usize].leaves = Some((tip + Vec3::Y * radii.y * 0.4, radii));
            for _ in 0..2 + (self.rng.next() * 2.0) as u32 {
                let v = self.rng.between((0.45, 0.95));
                let from = self.along(bough, 3, v);
                let side = Vec3::new(-out.z, 0.0, out.x) * self.rng.between((-1.0, 1.0)) * w0 * 1.3;
                let c = from.1 + side + Vec3::Y * w0 * self.rng.between((0.15, 0.6));
                let radii = pad(self, (0.6, 0.9));
                self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * w0 * 0.1, c, 3.2, c + Vec3::Y * radii.y * 0.4, radii);
            }
        }
        // The top: pads round the end of the trunk.
        let radii = pad(self, (1.2, 1.2));
        self.parts[trunk as usize].leaves = Some((top + Vec3::Y * (w0 * 0.3 + radii.y * 0.4), radii));
        for _ in 0..2 {
            let c = top + self.around() * w0 * self.rng.between((0.9, 1.5)) - Vec3::Y * w0 * self.rng.between((0.0, 0.5));
            let from = self.along(trunk, 12, 1.0 - (w0 * 0.6 / (height * 0.86)).min(0.25));
            let radii = pad(self, (0.65, 0.95));
            self.bearing(from, from.1.lerp(c, 0.5) + Vec3::Y * w0 * 0.1, c, 3.2, c + Vec3::Y * radii.y * 0.4, radii);
        }
    }

    /// A birch, as Karst grew it: slender stems, often two or three from
    /// one foot, leaning apart and straightening as they rise, with no
    /// spreading roots; thin branches that leave the stem steeply upward
    /// and arch over, longest half way up; and light foliage hanging
    /// from them, so that the crown is a narrow, airy oval.
    fn birch(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let pick = self.rng.next();
        let stems = if age < 0.5 || pick < 0.5 { 1 } else if pick < 0.8 { 2 } else { 3 };
        // (One foot for them all, a little swollen.)
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::ZERO, Vec3::Y * girth * 1.4, girth * 1.22, girth * 1.22, 1, 0);
        let turn = self.rng.next() * std::f32::consts::TAU;
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.2, 0.2))) * std::f32::consts::TAU / stems as f32;
            let d = Vec3::new(az.cos(), 0.0, az.sin());
            let splay = if stems == 1 { self.rng.between((0.0, 0.07)) } else { self.rng.between((0.10, 0.22)) };
            let h = height * if i == 0 { 1.0 } else { self.rng.between((0.75, 0.95)) };
            let r = girth * if stems == 1 { 1.0 } else { 0.8 } * h / height;
            let base = d * if stems == 1 { 0.0 } else { r * 0.7 };
            let top = base + d * h * splay * 0.6 + Vec3::Y * h + self.around() * h * 0.03;
            let ctrl = base + d * h * splay * 0.9 + Vec3::Y * h * 0.45;
            let thick = |u: f32| (r * (1.0 - 0.9 * u)).max(2.2);
            let stem = self.bent(Some(foot), base, ctrl, top, thick(0.0), thick(1.0), 7, 0);
            // Branches, spiralling up the stem from a third of the way.
            let nb = ((16.0 * age.powf(0.7)) as u32).max(6);
            for k in 0..nb {
                let u = 0.32 + 0.66 * (k as f32 + self.rng.next()) / nb as f32;
                let on = self.along(stem, 7, u);
                let a = k as f32 * 2.399_963 + self.rng.next();
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                // (Longest about half way up: a narrow oval crown.)
                let shape = (1.0 - ((u - 0.5) / 0.55).powi(2)).max(0.25);
                let len = height * 0.17 * shape * self.rng.between((0.7, 1.1));
                // It leaves the way the stem is running, bends out and up
                // in one arch, a little to one side, and its end hangs:
                // six parts, thinning all the way. (It was two straight
                // parts with an elbow between them, at one angle for
                // every branch.)
                let piece = self.parts[on.0 as usize];
                let up = (piece.b - piece.a).normalize_or(Vec3::Y);
                let side = Vec3::new(-out.z, 0.0, out.x) * self.rng.between((-0.3, 0.3));
                let rise = self.rng.between((0.3, 0.6));
                let crest = on.1 + (out * 0.6 + side + Vec3::Y * rise) * len;
                let end = on.1 + (out * (1.0 + self.rng.between((-0.1, 0.15))) + side * 1.6) * len + Vec3::Y * len * (rise - self.rng.between((0.15, 0.4)));
                let rb = (on.2 * 0.4).max(2.3).min(on.2);
                let mid = (rb * 0.75).max(2.2).min(rb);
                let arch = self.bent(Some(on.0), on.1, on.1 + up * len * 0.3 + out * len * 0.12, crest, rb, mid, 3, 1);
                let heading = (crest - (on.1 + up * len * 0.3 + out * len * 0.12)).normalize_or(out);
                let branch = self.bent(Some(arch), crest, crest + heading * (end - crest).length() * 0.5, end, mid, (mid * 0.6).max(1.6).min(mid), 3, 1);
                for v in [0.5, 0.78, 1.0] {
                    let w = height * 0.034 * shape.sqrt() * self.rng.between((0.8, 1.25));
                    let radii = Vec3::new(w * self.rng.between((1.0, 1.3)), w * self.rng.between((1.5, 2.1)), w * self.rng.between((1.0, 1.3)));
                    let from = self.along(branch, 6, v);
                    let c = from.1 - Vec3::Y * radii.y * 0.55 + self.around() * w * 0.3;
                    // (A twig that hangs to the middle of its mass.)
                    self.bearing(from, from.1.lerp(c, 0.5) + out * w * 0.2, c, 1.0, c, radii);
                }
            }
            // And the top of the stem.
            let w = height * 0.034;
            let from = self.along(stem, 7, 1.0);
            let aside = self.around() * w * 0.2;
            self.bearing(from, top - Vec3::Y * w * 0.3 + aside, top - Vec3::Y * w * 0.6, 1.0, top - Vec3::Y * w * 0.6, Vec3::new(w, w * 1.7, w));
        }
    }

    /// A Japanese maple: a short trunk that gives off three to five
    /// crooked stems near the ground, one after another, which spread
    /// wider than the tree is tall and end nearly level; the leaves in
    /// wide flat pads on and beside them, in layers with air between.
    ///
    /// Its wood is joined as an oak's (`oak`, `oak_limb`): the foot is a
    /// bell; a stem and the trunk above it both go on the way the trunk
    /// was running and bend apart from there, and their sections add up
    /// to the trunk's below; a stem thins evenly to its tip; and a twig
    /// leaves the way its stem is running and bends aside to its pad.
    /// (The stems all left one point at their own angles, each of one
    /// thickness to its knee, and the twigs were straight sticks set on
    /// them: elbows everywhere.)
    fn maple(&mut self, height: f32, girth: f32) {
        let age = self.age;
        let foot = self.bent(None, -Vec3::Y * 20.0, Vec3::Y * girth * 0.7, Vec3::Y * girth * 1.6, girth * 1.4, girth * 1.02, 2, 0);
        let fork_h = height * self.rng.between((0.16, 0.26));
        let lean = self.around() * girth;
        let begins = Vec3::Y * girth * 1.6;
        let first = Vec3::Y * fork_h.max(girth * 2.2) + lean;
        let trunk = self.bent(Some(foot), begins, begins.lerp(first, 0.5) - lean * 0.2, first, girth * 1.02, girth * 0.9, 2, 0);
        if age > 0.45 {
            self.roots(girth, ROOTS_MAPLE, foot);
        }
        let w0 = height * 0.15;
        let pad = |g: &mut Growing, size: (f32, f32)| {
            let w = w0 * g.rng.between(size);
            Vec3::new(w * g.rng.between((1.1, 1.5)), w * g.rng.between((0.26, 0.36)), w * g.rng.between((1.1, 1.5)))
        };
        let stems = ((self.rng.between((3.0, 6.0)).floor() * (0.6 + 0.4 * age)).round() as u32).max(3);
        let turn = self.rng.next() * std::f32::consts::TAU;
        let (mut on, mut at, mut r, mut running) = (trunk, first, girth * 0.9, (first - begins).normalize_or(Vec3::Y));
        for i in 0..stems {
            let az = turn + (i as f32 + self.rng.between((-0.3, 0.3))) * std::f32::consts::TAU / stems as f32;
            let out = Vec3::new(az.cos(), 0.0, az.sin());
            // (Each stem to its own layer: the first to leave the lowest, at 0.45 of the height, the last, which is the trunk going on, to the top.)
            let layer = fork_h + (height - fork_h) * (0.45 + 0.55 * i as f32 / (stems - 1) as f32);
            let reach = height * self.rng.between((0.5, 0.8)) * (1.25 - 0.5 * (layer - fork_h) / (height - fork_h));
            let share = 1.0 / (stems - i) as f32;
            let thick = r * share.powf(SHARE);
            let tip = Vec3::new(at.x, layer, at.z) + out * reach;
            let knee = at + out * reach * 0.4 + Vec3::Y * (layer - at.y) * 0.85 + self.around() * reach * 0.12;
            // (It leaves the way the trunk is running, and thins all the way: to 0.62 at its knee, to a twig at its tip.)
            let span = (knee - at).length();
            let mid = (thick * 0.62).max(2.6).min(thick);
            let rising = self.bent(Some(on), at, at + running * span * 0.5, knee, thick, mid, 4, 1);
            let heading = (knee - (at + running * span * 0.5)).normalize_or(out);
            let crook = self.around() * reach * 0.1 + Vec3::Y * reach * 0.06;
            let level_ctrl = (knee + heading * (tip - knee).length() * 0.4).lerp(knee.lerp(tip, 0.5) + crook, 0.5);
            let level = self.bent(Some(rising), knee, level_ctrl, tip, mid, (mid * 0.3).max(1.4).min(mid), 4, 1);
            let radii = pad(self, (0.9, 1.2));
            self.parts[level as usize].leaves = Some((tip + Vec3::Y * radii.y * 0.4, radii));
            for k in 0..4 {
                let u = (k as f32 + self.rng.next()) / 4.0 * 0.9;
                let from = self.along(level, 4, u);
                let piece = self.parts[from.0 as usize];
                let way = (piece.b - piece.a).normalize_or(out);
                let side = Vec3::new(-way.z, 0.0, way.x).normalize_or(Vec3::X) * if k % 2 == 0 { 1.0 } else { -1.0 };
                let far = w0 * self.rng.between((0.7, 1.6));
                let c = from.1 + side * far + way * far * 0.5 + Vec3::Y * w0 * self.rng.between((0.05, 0.3));
                let radii = pad(self, (0.7, 1.0));
                // (Half as thick as the stem there, at the most, thinning to its end; out along the stem first.)
                let twig = (from.2 * 0.5f32.powf(SHARE)).max(1.4).min(from.2);
                let end = self.bent(Some(from.0), from.1, from.1 + way * far * 0.6 + Vec3::Y * w0 * 0.05, c, twig, (twig * 0.4).max(1.0), 3, 3);
                self.parts[end as usize].leaves = Some((c + Vec3::Y * radii.y * 0.4, radii));
            }
            if i + 1 < stems {
                // The trunk above the stem: thinner by the stem's share, leaning away from it.
                let above = r * (1.0 - share).powf(SHARE);
                let rise = (height * 0.05).max(girth * 1.5);
                let next = at + (Vec3::Y * 0.7 + running * 0.3 - out * 0.55 * share.sqrt()).normalize() * rise;
                let ctrl = at + running * rise * 0.5;
                let last = self.bent(Some(on), at, ctrl, next, r, above, 3, 0);
                running = (next - ctrl).normalize_or(Vec3::Y);
                (on, at, r) = (last, next, above);
            }
        }
    }

    /// One limb of an oak and all it carries: it runs part of the way
    /// toward the places it must reach, with a kink, then divides in two.
    /// It leaves the way the wood it grows from was running (`heading`)
    /// and bends into its own.
    #[allow(clippy::too_many_arguments)]
    fn oak_limb(&mut self, parent: u32, from: Vec3, r: f32, ends: &mut [Vec3], height: f32, heading: Vec3, order: u8, along: f32) {
        let n = ends.len();
        let centre = ends.iter().copied().sum::<Vec3>() / n as f32;
        // Wood other than the trunk gives off one branch at a time: the
        // places it must reach are divided in two, along the way they are
        // most spread, and the limb goes on toward the larger share of
        // them while the smaller leaves it as a side branch. (It forked
        // evenly toward the middle of them all, both halves turning away
        // as hard: a bare crown of Ys, and at its tips of aerials.)
        let far = ends.iter().copied().max_by(|a, b| (*a - centre).length_squared().total_cmp(&(*b - centre).length_squared())).unwrap();
        let axis = (far - centre).normalize_or(Vec3::X);
        ends.sort_by(|a, b| a.dot(axis).total_cmp(&b.dot(axis)));
        let cut = if n <= 3 { 1 } else { ((n as f32 * self.rng.between((0.3, 0.45))) as usize).clamp(1, n - 1) };
        // (Of two or three, it is the one furthest out of the way that leaves as the side branch.)
        if n > 1 && (centre - ends[0]).length_squared() < (centre - ends[n - 1]).length_squared() && n <= 3 {
            ends.reverse();
        }
        let main = ends[cut.min(n - 1)..].iter().copied().sum::<Vec3>() / (n - cut.min(n - 1)) as f32;
        // (It divides before the nearest of the places it must reach: run past one, the limb to it turned back on itself, a hairpin.)
        let toward = (centre.lerp(main, 0.6) - from).normalize_or(heading);
        let nearest = ends.iter().map(|e| (*e - from).dot(toward)).fold(f32::MAX, f32::min);
        let part_way = ((centre - from).length() * self.rng.between((0.3, 0.45))).min(nearest * 0.75).max((centre - from).length() * 0.15);
        // (A limb to one place stops short of it, and forks there: below.)
        let to = if n == 1 { from.lerp(centre, self.rng.between((0.45, 0.6))) } else { from + toward * part_way };
        let run = to - from;
        // Crooked: its middle is pushed aside and a little upward, so that limbs arch.
        let aside = run.cross(self.rng.any_way()).normalize_or_zero();
        let bend = from.lerp(to, self.rng.between((0.4, 0.6))) + aside * run.length() * self.crown.crook + Vec3::Y * run.length() * 0.09;
        let ctrl = bend.lerp(from + heading * run.length() * 0.5, along);
        let r_end = r * 0.94;
        // (Even the thinnest is bent, in two parts: a straight stick set at an angle is what an aerial is made of.)
        let pieces = if r > 10.0 { 5 } else if r > 4.0 { 3 } else { 2 };
        let last = self.bent(Some(parent), from, ctrl, to, r, r_end, pieces, order);
        let heading = (to - ctrl).normalize_or(heading);
        if n == 1 {
            // A limb's end: it always forks once more, into two twigs
            // that thin to their tips, the one going on to the place it
            // was to reach and the other aside; and one time in two one
            // of them gives off a third. Each ends in a mass of leaves, of
            // sizes that differ, so that the dome's outline is lumpy and
            // no two ends alike. (The limb ran to the place at its full
            // thickness and stopped: a blunt end, with small twigs set
            // along its side.)
            let rp = height * self.crown.pad * self.rng.between((0.6, 1.2));
            let pad = |g: &mut Growing, k: f32| Vec3::new(rp * k * g.rng.between((0.85, 1.4)), rp * k * g.rng.between((0.5, 0.85)), rp * k * g.rng.between((0.85, 1.4)));
            let side = heading.cross(Vec3::Y).normalize_or(Vec3::X) * if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
            let reach = (centre - to).length();
            // (Two of a wood's sections make up the one they leave: `SHARE`.)
            let twig = (r_end * 0.5f32.powf(SHARE)).max(1.5).min(r_end);
            let mut twigs = [(0, Vec3::ZERO); 2];
            for (k, grown) in twigs.iter_mut().enumerate() {
                let end = if k == 0 { centre } else { to + (heading * 0.8 + side * 0.65 + Vec3::Y * self.rng.between((-0.2, 0.3))).normalize() * reach * self.rng.between((0.7, 1.1)) };
                let size = if k == 0 { 1.0 } else { self.rng.between((0.45, 0.8)) };
                let middle = to.lerp(end, 0.5) + heading * reach * 0.12 + Vec3::Y * reach * 0.06;
                let tip = self.bent(Some(last), to, middle, end, twig, (twig * 0.35).max(1.0), 2, 3);
                self.parts[tip as usize].leaves = Some((end + Vec3::Y * rp * size * 0.3, pad(self, size)));
                *grown = (tip, (end - middle).normalize_or(heading));
            }
            if self.rng.next() < 0.5 {
                // (From the middle of one of the two, to the side the other is not on.)
                let which = (self.rng.next() * 2.0) as usize;
                let (tip, way) = twigs[which];
                let (on, start, thick) = (tip - 1, self.parts[tip as usize].a, self.parts[tip as usize].ra);
                let out = side * if which == 0 { -0.65 } else { 0.65 };
                let end = start + (way * 0.8 + out + Vec3::Y * self.rng.between((-0.2, 0.3))).normalize() * reach * self.rng.between((0.45, 0.75));
                let size = self.rng.between((0.35, 0.65));
                let middle = start.lerp(end, 0.5) + way * reach * 0.08 + Vec3::Y * reach * 0.04;
                let third = (thick * 0.5f32.powf(SHARE)).max(1.2).min(thick);
                let tip = self.bent(Some(on), start, middle, end, third, (third * 0.5).max(1.0), 2, 3);
                self.parts[tip as usize].leaves = Some((end + Vec3::Y * rp * size * 0.3, pad(self, size)));
            }
            return;
        }
        let (side, on) = ends.split_at_mut(cut);
        // The side branch, then the limb going on: of the same order, since it is the same limb.
        let thick = |share: usize| (r_end * (share as f32 / n as f32).powf(SHARE)).max(3.0).min(r_end);
        let (r_side, r_on) = (thick(side.len()), thick(on.len()));
        self.oak_limb(last, to, r_side, side, height, heading, (order + 1).min(3), ALONG);
        self.oak_limb(last, to, r_on, on, height, heading, order, ALONG);
    }
}

/// The tree of this species that `seed` gives, at `age` (0 to 1, full grown).
pub fn grow(species: Species, seed: u32, age: f32) -> Skeleton {
    let mut g = Growing { form: form(species), rng: Rng(seed.wrapping_mul(0x9E37_79B9) | 1), age: age.clamp(0.05, 1.0), parts: Vec::new(), crown: if species == Species::Cherry { CHERRY } else { OAK } };
    for _ in 0..4 {
        g.rng.next();
    }
    let height = g.rng.between(g.form.height) * (0.2 + 0.8 * g.age);
    // (An old tree is stouter for its height than a young one.)
    let girth = height * g.form.girth * (0.6 + 0.4 * g.age);
    match species {
        Species::Oak | Species::Cherry => g.oak(height, girth),
        Species::Bush => g.bush(height, seed % 3),
        Species::Juniper => g.juniper(height),
        Species::Fern => g.fern(height),
        Species::Pine => g.pine(height, girth),
        Species::Birch => g.birch(height, girth),
        Species::Maple => g.maple(height, girth),
        Species::Fir | Species::TallOak | Species::Ginkgo => {
            let lean = (Vec3::Y + g.rng.any_way() * g.form.orders[0].wander * 0.3).normalize();
            g.limb(0, None, Vec3::ZERO, lean, height, girth);
            let roots = g.form.roots;
            g.roots(girth, roots, 0);
        }
    }
    let masses: Vec<(Vec3, Vec3)> = g.parts.iter().filter_map(|p| p.leaves).collect();
    let foliage = Foliage::new(masses, seed);
    let sideways = |p: Vec3| p.x.abs().max(p.z.abs());
    let wood = g.parts.iter().map(|p| sideways(p.a).max(sideways(p.b)) + p.ra.max(p.rb)).fold(0.0, f32::max);
    let spread = foliage.bounds().map_or(wood, |(lo, hi)| wood.max(sideways(lo)).max(sideways(hi)));
    Skeleton { foliage, parts: g.parts, height, spread, girth, leaf: species.leaf(), bark: species.bark(), cards: std::sync::OnceLock::new(), turns: Default::default(), cuts: Cuts::default(), grain: Vec::new() }
}

impl Skeleton {
    /// The tree's leaf cards, set out as Karst sets them. Each twig that
    /// bears leaves carries a row of cards along it, the twig up their
    /// middle, with a side shoot at each. And each mass of foliage is
    /// filled: twigs too fine to be wood fan out from a hub in it, in
    /// three tiers, to a little outside it, each with cards along it, a
    /// side shoot at every step and, every third step, a longer one with
    /// two more sets of leaves: layers of leaves that follow twigs. Three
    /// cards close the hub from below. The
    /// mass is only the room they fill (mesh.wgsl does not draw it near).
    /// They are the tree's, made once, and every ring draws some of the
    /// same ones (`Card::in_ring`).
    pub fn cards(&self) -> &[Card] {
        /// Between two cards along a twig (cm), as Karst's.
        const STEP: f32 = 15.0;
        // Where in a mass its twigs start (-1 its bottom, 1 its top), the
        // three elevations they leave at, and the size of its cards. An
        // oak's rise; a fir's sprays lie flat along the branch. (Karst's `shade_kind`.)
        let (hub_at, tiers, card_scale) = if crate::world::terrain::needles(self.leaf) { (0.0, [-0.20, 0.0, 0.22], 0.8) } else if self.leaf == crate::world::terrain::FERN_LEAVES {
            // (A fern's fronds leave from the foot of the tuft, steeply, and arch out.)
            (-0.9, [0.35, 0.6, 0.9], 1.0)
        } else { (-0.35, [0.05, 0.45, 0.95], 1.0) };
        self.cards.get_or_init(|| {
            let mut cards = Vec::new();
            let mut rng = Rng(self.foliage.seed.wrapping_mul(0x85EB_CA77) | 1);
            let material = self.leaf;
            // (`kept`: not a card that is left out, whose number is drawn all the same: the cards after it are the ones they were.)
            let mut card = |part: u32, rng: &mut Rng, from: Vec3, axis: Vec3, across: Vec3, len: f32, normal: Vec3, kept: bool| {
                let hash = 1 + (rng.next() * 254.9) as u8;
                if kept {
                    cards.push(Card { foot: from, along: axis * len, across: across * len, normal, hash, material, part });
                }
            };
            for (id, part) in self.parts.iter().enumerate().filter(|(_, p)| p.leaves.is_some()) {
                let id = id as u32;
                // A row of leaves grows along a twig, not along a limb. An
                // oak's great limbs each carry a mass too, the body of the
                // crown, on their first part, 20 to 33 cm thick: they had
                // a row of sprays along it, by the trunk.
                let twig = part.ra <= TWIG;
                let len = (part.b - part.a).length();
                let axis = (part.b - part.a) / len.max(1.0);
                let level = axis.cross(Vec3::Y).normalize_or(Vec3::X);
                let n = ((len - CARD * 0.35) / STEP).ceil().max(1.0) as u32;
                for k in 0..n {
                    // The last card overhangs the tip, for the leaves at the end.
                    let foot = part.a + axis * (len - CARD * 0.65).max(0.0) * (k as f32 + 0.5) / n as f32;
                    // Rolled about the twig, alternately one way and the other, so the leaves do not all lie in one plane.
                    let roll = (rng.next() - 0.5) * std::f32::consts::PI + if k % 2 == 0 { 0.8 } else { -0.8 };
                    let across = (level * roll.cos() + axis.cross(level) * roll.sin()).normalize_or(level);
                    let mut up = across.cross(axis);
                    if up.y < 0.0 {
                        up = -up;
                    }
                    let normal = (up + Vec3::Y * 0.6).normalize_or(Vec3::Y);
                    // (Of the size of the mass's own: a fir's were full size here, the 3 in 100 of its cards at its twigs' ends larger than the rest.)
                    let scale = rng.between((0.8, 1.2)) * card_scale;
                    card(id, &mut rng, foot, axis, across, CARD * scale, normal, twig);
                    // A side shoot leaves the twig here, to one side and then the other, forward and a little up or down.
                    let to_side = if k % 2 == 0 { 1.0 } else { -1.0 };
                    let shoot = (axis * 0.55 + level * to_side * rng.between((0.7, 1.0)) + Vec3::Y * rng.between((-0.25, 0.45))).normalize_or(axis);
                    let flat = shoot.cross(Vec3::Y + axis * rng.between((-0.4, 0.4))).normalize_or(axis);
                    card(id, &mut rng, foot, shoot, flat, CARD * 1.25 * scale, normal, twig);
                }
            }
            for (id, c, r) in self.parts.iter().enumerate().filter_map(|(id, p)| p.leaves.map(|(c, r)| (id as u32, c, r))) {
                let part = id;
                // How far out of the mass a point is (cm), along the line from its middle.
                let out_of = |p: Vec3| {
                    let q = p - c;
                    q.length() * (1.0 - 1.0 / (q / r).length().max(1e-3))
                };
                let hub = c + Vec3::Y * r.y * hub_at;
                // Three cards close the hub from below, splayed a third of a
                // turn apart and rising a little, each crossing the hub's
                // own upright where its leaves are (0.1 of it aside of its
                // bare middle). The twigs below leave the hub level or
                // rising, each from 10 cm out, by the narrow foot of its
                // first card: round the hub nothing was in the way, and
                // from under it, where the wood that bears the mass ends,
                // the sky showed in a hole.
                // (With draws of their own: the other cards are the ones they were.)
                let mut own = Rng((self.foliage.seed ^ id.wrapping_mul(0x9E37_79B9)).wrapping_mul(0xC2B2_AE35) | 1);
                let turn = own.next() * std::f32::consts::TAU;
                for third in 0..3 {
                    let roll = turn + third as f32 * std::f32::consts::TAU / 3.0;
                    let aside = Vec3::new(roll.cos(), 0.0, roll.sin());
                    let len = CARD * card_scale * own.between((0.8, 1.0));
                    let foot = hub - (Vec3::Y * 0.1 + aside * 0.3) * len + Vec3::Y.cross(aside) * len * if third == 1 { -0.1 } else { 0.1 };
                    card(id, &mut own, foot, (Vec3::Y * 0.3 + aside).normalize(), Vec3::Y.cross(aside), len, Vec3::Y, true);
                }
                // (About 23 for a mass 3 m across.)
                let twigs = ((r.x + r.z) / 13.0) as u32;
                for ti in 0..twigs {
                    // Evenly round the hub, in three tiers: nearly level, rising, steep.
                    let az = (ti as f32 + rng.next()) * 2.399_963;
                    let el = tiers[(ti % 3) as usize] + rng.between((-0.15, 0.15));
                    let dir = Vec3::new(az.cos() * el.cos(), el.sin(), az.sin() * el.cos());
                    let level = dir.cross(Vec3::Y).normalize_or(Vec3::X);
                    for k in 0..18u32 {
                        let foot = hub + dir * (10.0 + k as f32 * STEP * 1.25);
                        // The twig ends a little outside the mass.
                        if out_of(foot) > 22.0 {
                            break;
                        }
                        let normal = ((foot - c).normalize_or(Vec3::Y) + Vec3::Y * 0.6).normalize_or(Vec3::Y);
                        // Along the twig, rolled a little one way or the other.
                        let roll = rng.between((-0.9, 0.9));
                        let across = (level * roll.cos() + dir.cross(level) * roll.sin()).normalize_or(level);
                        let scale = rng.between((0.8, 1.2)) * card_scale;
                        card(part, &mut rng, foot, dir, across, CARD * scale, normal, true);
                        // And a side shoot, left then right, tilted up or down.
                        let to_side = if k % 2 == 0 { 1.0 } else { -1.0 };
                        let shoot = (dir * 0.5 + level * to_side * rng.between((0.6, 1.0)) + Vec3::Y * rng.between((-0.4, 0.7))).normalize_or(dir);
                        let flat = shoot.cross(Vec3::Y + dir * rng.between((-0.5, 0.5)) + level * rng.between((-0.7, 0.7))).normalize_or(dir);
                        card(part, &mut rng, foot, shoot, flat, CARD * 1.15 * scale, normal, true);
                        // Every third step the side shoot is a longer twig of its own, with two more sets of leaves
                        // further along it: in a big mass the foliage branches, it does not just radiate.
                        if k % 3 == 1 {
                            let turn = rng.between((-0.8, 0.8));
                            for step in 1..3u32 {
                                let at = foot + shoot * (CARD * 0.75 * step as f32);
                                if out_of(at) > 22.0 {
                                    break;
                                }
                                let twist = turn + step as f32;
                                let across2 = (flat * twist.cos() + shoot.cross(flat) * twist.sin()).normalize_or(flat);
                                card(part, &mut rng, at, shoot, across2, CARD * scale, normal, true);
                            }
                        }
                    }
                }
            }
            cards
        })
    }

    /// The wood a ring with cells `cell` cm wide writes. A stick thinner
    /// than three quarters of a cell does not always hold a point of the
    /// ring's lattice, and is meshed in pieces or not at all: a bare
    /// crown lost its twigs ring by ring, and what was left of them was
    /// dotted lines. So the parts down to half that are kept and written
    /// that thick, at most twice their own thickness; thinner ones are
    /// under a pixel where the ring is drawn, and are left out. (A part
    /// is never thicker than the one it grows from: what is kept holds
    /// together down to the trunk.)
    #[cfg(test)]
    pub fn wood(&self, cell: f32) -> Vec<Stick> {
        self.sticks(cell, Wood::All, None, |p, _| p)
    }

    /// Its wood where it stands, its foot at `foot`, on ground `ground`
    /// (x, z) high: as `wood`, moved there, with the roots laid on the
    /// ground as Karst laid them. A root keeps its height over the
    /// ground under it, not over the tree's foot: on a slope it ran
    /// level, into the hill on one side and through the air on the
    /// other. It takes to the ground from where it comes out of the
    /// trunk to its heel, and climbs no more than two trunks' thickness.
    ///
    /// `turn`: turned so many quarters of a turn about its foot
    /// (`turned`); `which`: all of its wood, or its roots alone, or
    /// all but its roots (`Wood`). `within`: of that only what counts
    /// in a column of land from 0 to so far along x and z.
    pub fn wood_on(&self, cell: f32, foot: Vec3, ground: impl Fn(f32, f32) -> f32, turn: u8, which: Wood, within: Option<f32>) -> Vec<Stick> {
        self.sticks(cell, which, within, |p, root| {
            let p = turned(p, turn);
            let out = ((p.x.hypot(p.z) / self.girth - 0.3) / 0.85).clamp(0.0, 1.0);
            // (`exact`: the same wood whichever column's corner `foot` is from.)
            let p = crate::world::terrain::exact(p);
            if !root || out == 0.0 {
                return p + foot;
            }
            p + foot + Vec3::Y * (ground(foot.x + p.x, foot.z + p.z) - foot.y).min(self.girth * 2.0) * out
        })
    }

    /// The sticks of `wood`, each end where `place` puts it (the end, and whether it is a root's: which moves it up or down alone).
    fn sticks(&self, cell: f32, which: Wood, within: Option<f32>, place: impl Fn(Vec3, bool) -> Vec3) -> Vec<Stick> {
        let ends = |p: &Part| (place(p.a, p.order == ROOT), place(p.b, p.order == ROOT));
        let way = |p: &Part| {
            let (a, b) = ends(p);
            (b - a).normalize_or_zero()
        };
        // (By how much a part turns from the one it grows from.)
        let turn = |p: &Part| p.parent.map_or(0.0, |parent| way(p).cross(way(&self.parts[parent as usize])).length());
        let least = cell * 0.75;
        let blend = |p: &Part, turn: f32| p.ra.max(least) * BLEND * turn;
        let mut wanted: Vec<usize> = (0..self.parts.len())
            .filter(|&i| {
                let p = &self.parts[i];
                p.ra >= least * 0.5 && match which {
                    Wood::All => true,
                    Wood::Roots => p.order == ROOT,
                    Wood::Trunk => p.order != ROOT,
                }
            })
            .collect();
        // What counts in the column alone, before any more is worked out
        // of a part. A stick is written as far as it swells where it
        // joins another, `blend`, and is known two cells further still:
        // a column that left it out for being past its plain thickness
        // tore the joint along the chunks' sides. (First as far as the
        // thickest would swell at the most, where the ground under a
        // root is not asked for.
        //
        // The bark and the swelling were worked out of every part of
        // every tree near by for each column, which holds a few twigs
        // of them: for the 841 columns made again for a hole in an oak
        // in a thick wood, 7.1 s of the threads' time, 1.0 s so.)
        if let Some(far) = within {
            let counts = |i: usize, most: f32| {
                let p = &self.parts[i];
                let (a, b, out) = (place(p.a, false), place(p.b, false), p.ra.max(least) + crate::world::land::FILLET * most + 3.0 * cell);
                let (lo, hi) = (a.min(b) - out, a.max(b) + out);
                hi.x >= 0.0 && lo.x <= far && hi.z >= 0.0 && lo.z <= far
            };
            let swells = which != Wood::Trunk;
            // (Not the trunk at its foot: a juniper's limbs are thicker.)
            let thickest = wanted.iter().map(|&i| self.parts[i].ra).fold(least, f32::max);
            wanted.retain(|&i| counts(i, if swells { thickest * BLEND } else { 0.0 }));
            if wanted.is_empty() {
                return Vec::new();
            }
            if swells {
                let turns = self.turns.get_or_init(|| {
                    let way = |p: &Part| (p.b - p.a).normalize_or_zero();
                    self.parts.iter().map(|p| p.parent.map_or(0.0, |parent| way(p).cross(way(&self.parts[parent as usize])).length())).collect()
                });
                let all = self.parts.iter().zip(turns).filter(|(p, _)| p.ra >= least * 0.5 && (p.order == ROOT || which == Wood::All));
                let most = all.map(|(p, &t)| blend(p, if p.order == ROOT { turn(p) } else { t })).fold(0.0, f32::max);
                wanted.retain(|&i| counts(i, most));
            }
        }
        // The way each part's bark runs: its parent's, while it runs
        // within SAME_BARK of that, and else its own. A limb is made of
        // short straight parts, each turned a little from the last, and
        // the bark is laid by that way (materials.wgsl): with a way to
        // each part, the pattern jumped at every one of them, along an
        // edge that each ring cuts with its own triangles, so that a
        // fork's bark changed as one walked up to it.
        //
        // (Only of the parts that are wanted, and those they grow from.
        // A far ring keeps a trunk or nothing at all of a tree, and
        // going through all its parts for that, their ends put in
        // their places, was 31 s of the threads' work in a load where
        // the cells are 2.56 m wide, 0.6 s now.)
        let mut bark = vec![0u8; self.parts.len()];
        let mut up = Vec::new();
        for &i in &wanted {
            let mut at = Some(i);
            while let Some(k) = at.filter(|&k| bark[k] == 0) {
                up.push(k);
                at = self.parts[k].parent.map(|parent| parent as usize);
            }
            while let Some(k) = up.pop() {
                let p = &self.parts[k];
                // (A root's by how it lies on the ground.)
                if p.order != ROOT && let Some(&code) = self.grain.get(k) {
                    bark[k] = code;
                    continue;
                }
                let kept = p.parent.map(|parent| bark[parent as usize]).filter(|&code| axis_of(code).dot(way(p)).abs() > SAME_BARK);
                bark[k] = kept.unwrap_or_else(|| axis_code(way(p)));
            }
        }
        wanted
            .into_iter()
            .map(|i| {
                let (p, axis) = (&self.parts[i], bark[i]);
                let (a, b) = ends(p);
                // (A birch is white where its wood is stout; its twigs are dark, as Karst's.)
                let bark = if self.bark == crate::world::terrain::BIRCH && p.ra < BIRCH_WHITE { crate::world::terrain::BARK } else { self.bark };
                // (A baked tree's trunk and limbs do not swell where they join. They are in the octrees for the rays alone, and what
                // is seen of them, the tubes of bake.rs, does not: the swelling, some cm on a trunk, held the tube inside
                // it, and the rays to the sun started in the wood. The sunlit side of every trunk near by was in the dark.)
                // (What was cut off it. Such a part does not swell: it would, over the edge of the hole.)
                let cut = self.is_cut(i).then(|| {
                    let holes = self.cuts.holes.iter().filter(|&&(at, r)| p.away(at) < r + 3.0 * cell && 2.0 * r >= cell).map(|&(at, r)| (place(at, false), r)).collect();
                    let ends = self.cuts.ends.iter().filter(|end| end.0 == i as u32).map(|&(_, at, out)| (place(at, false), place(at + out * 64.0, false) - place(at, false))).map(|(at, out)| (at, out.normalize())).collect();
                    Arc::new(Cut { holes, ends })
                });
                Stick { a, b, ra: p.ra.max(least), rb: p.rb.max(least), axis, bark, blend: if which == Wood::Trunk || cut.is_some() { 0.0 } else { blend(p, turn(p)) }, cut }
            })
            .collect()
    }
}

/// How far into the ground a tree stands (cm), `girth` thick at its foot: a little, for the slope. Its trunk's foot is level.
pub fn sunk(girth: f32) -> f32 {
    girth.min(20.0)
}

/// The thinnest wood of a birch that is white (its radius, cm).
const BIRCH_WHITE: f32 = 3.6;

/// A part's bark runs its parent's way while the cosine of the angle between them is over this (25 degrees).
const SAME_BARK: f32 = 0.906;

/// How far a part runs into the wood it leaves, of its radius, where it leaves it squarely.
const BLEND: f32 = 1.6;

/// The tree the viewer shows (viewer.rs), standing on its floor at the
/// world's origin.
static SHOWN: Mutex<Option<Arc<Skeleton>>> = Mutex::new(None);

/// Shows this tree in the viewer, or none.
pub fn show(tree: Option<(Species, u32, f32)>) {
    *SHOWN.lock().unwrap() = tree.map(|(species, seed, age)| Arc::new(grow(species, seed, age)));
}

/// The tree shown, if there is one.
pub fn shown() -> Option<Arc<Skeleton>> {
    SHOWN.lock().unwrap().clone()
}

/// Trees planted in the land, each with its foot (cm): a wood to try
/// loading on (`--forest`), in place of the land's own trees.
static PLANTED: Mutex<Option<Arc<Vec<(Arc<Skeleton>, DVec3)>>>> = Mutex::new(None);

/// Plants `count` trees round (`x`, `z`) (cm), one to a square `spacing`
/// cm wide, each somewhere in its square, of 23 trees grown once:
/// two of each species, and a bush in its three habits. None within 3 m
/// of the middle.
///
/// And round the wood, 15 m out of it, one tree of each species alone,
/// each at another age, from a third grown to full grown.
pub fn plant(count: usize, x: f64, z: f64, spacing: f32) {
    let grow_one = |species, seed, age| Arc::new(grow(species, seed, age));
    // (Seeds 3, 5 and, for the bush, 4: its three habits.)
    let grown: Vec<Arc<Skeleton>> = Species::ALL.iter().flat_map(|&species| [3, 5].map(|seed| grow_one(species, seed, 1.0))).chain([grow_one(Species::Bush, 4, 1.0)]).collect();
    let side = (count as f32).sqrt().ceil() as usize;
    let mut rng = Rng(0x5EED);
    let mut planted = Vec::new();
    // (A foot is at a 64th of a cm, in 64 bits: the same tree 1000 km out as here. See `land::Column`.
    // A little into the ground, for the slope: its trunk's foot is level, and a bush's stub is not buried. Its roots follow the ground, `wood_on`.)
    let stand = |tree: Arc<Skeleton>, aside: Vec3| {
        let at = DVec3::new(((x + aside.x as f64) * 64.0).round() / 64.0, 0.0, ((z + aside.z as f64) * 64.0).round() / 64.0);
        let sunk = sunk(tree.girth) as f64;
        (tree, at.with_y(crate::world::terrain::height(at.x as i32, at.z as i32) as f64 - sunk))
    };
    for i in 0..side * side {
        let aside = Vec3::new(((i % side) as f32 - side as f32 * 0.5 + 0.15 + 0.7 * rng.next()) * spacing, 0.0, ((i / side) as f32 - side as f32 * 0.5 + 0.15 + 0.7 * rng.next()) * spacing);
        let which = (rng.next() * grown.len() as f32) as usize;
        if planted.len() < count && aside.x.hypot(aside.z) > 300.0 {
            planted.push(stand(grown[which.min(grown.len() - 1)].clone(), aside));
        }
    }
    let round = side as f32 * spacing * 0.5 * std::f32::consts::SQRT_2 + 1500.0;
    for (k, species) in Species::ALL.into_iter().enumerate() {
        let (turn, age) = (k as f32 / Species::ALL.len() as f32 * std::f32::consts::TAU, 0.35 + 0.65 * (k * 3 % 7) as f32 / 6.0);
        planted.push(stand(grow_one(species, 11 + k as u32, age), Vec3::new(turn.cos(), 0.0, turn.sin()) * round));
    }
    *PLANTED.lock().unwrap() = Some(Arc::new(planted));
}

/// The trees grown so far, by species, seed and age: a tree that
/// stands in many places, or in many columns of the land, is grown
/// once. (The land's own are of few seeds and ages each, `tree_at`.)
static GROWN: Mutex<Option<std::collections::HashMap<(Species, u32, u32), Arc<Skeleton>>>> = Mutex::new(None);

impl Skeleton {
    /// The tree turned `turn` quarters of a turn about the upright
    /// through its foot (`turned`): its wood, its masses of foliage
    /// and its leaf cards, which are the same cards turned. For a
    /// baked tree that the land makes itself, once it has been dug
    /// into or built on (`Standing::own`): as it stood.
    fn turned(&self, turn: u8) -> Skeleton {
        let mass = |(middle, reach): (Vec3, Vec3)| (turned(middle, turn), turned(reach, turn).abs());
        let parts = self.parts.iter().map(|p| Part { a: turned(p.a, turn), b: turned(p.b, turn), leaves: p.leaves.map(mass), ..*p }).collect();
        let foliage = Foliage { turn, ..Foliage::new(self.foliage.masses.iter().copied().map(mass).collect(), self.foliage.seed) };
        let cards: Vec<Card> = self.cards().iter().map(|c| Card { foot: turned(c.foot, turn), along: turned(c.along, turn), across: turned(c.across, turn), normal: turned(c.normal, turn), ..*c }).collect();
        // (As the shader turns it, `axis_turned` in mesh.wgsl.)
        let grain = self.grain().into_iter().map(|code| axis_code(turned(axis_of(code), turn))).collect();
        Skeleton { parts, foliage, cards: cards.into(), height: self.height, spread: self.spread, girth: self.girth, leaf: self.leaf, bark: self.bark, turns: Default::default(), cuts: Cuts::default(), grain }
    }

    /// The way each part's bark runs: its parent's, while it runs within `SAME_BARK` of that, and else its own (see `sticks`).
    fn grain(&self) -> Vec<u8> {
        if !self.grain.is_empty() {
            return self.grain.clone();
        }
        let mut grain: Vec<u8> = Vec::with_capacity(self.parts.len());
        for p in &self.parts {
            let way = (p.b - p.a).normalize_or_zero();
            // (A part comes after the one it grows from.)
            let kept = p.parent.map(|parent| grain[parent as usize]).filter(|&code| axis_of(code).dot(way).abs() > SAME_BARK);
            grain.push(kept.unwrap_or_else(|| axis_code(way)));
        }
        grain
    }

    /// Stretches of its parts as a tree of their own (felled.rs): each
    /// (part, from, to), from and to as shares of the part's length,
    /// the parts in the order they grew. With the masses of foliage and
    /// the leaf cards that grow on them: where along its part a mass's
    /// middle or a card's foot is says which stretch has it. A stretch
    /// grows from the one of its parent's part where it starts, if that
    /// is one of them and it was not cut off there. `holes`: those that cut it (`Cuts`).
    /// `leafy`: with its leaf cards, 5 MB of an oak; without, it has none.
    pub fn of(&self, stretches: &[(u32, f32, f32)], holes: &[(Vec3, f32)], leafy: bool) -> Skeleton {
        let share = |part: &Part, p: Vec3| {
            let along = part.b - part.a;
            ((p - part.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0)
        };
        // (Of each part of the tree: its stretches here, and their numbers in the new tree.)
        let mut made: std::collections::HashMap<u32, Vec<(f32, f32, u32)>> = std::collections::HashMap::new();
        let mut parts = Vec::with_capacity(stretches.len());
        let (all_grain, mut grain) = (self.grain(), Vec::with_capacity(stretches.len()));
        // (The parts that are here from their start; and of each part, the one that goes on from its end.)
        let started: std::collections::HashSet<u32> = stretches.iter().filter(|s| s.1 == 0.0).map(|s| s.0).collect();
        let mut goes_on = std::collections::HashMap::new();
        for (i, p) in self.parts.iter().enumerate() {
            if let Some(parent) = p.parent.filter(|&parent| self.parts[parent as usize].order == p.order && self.parts[parent as usize].b.distance(p.a) < 0.05 * p.ra.max(0.5)) {
                goes_on.entry(parent).or_insert(i as u32);
            }
        }
        let mut ends = Vec::new();
        for &(id, from, to) in stretches {
            let part = &self.parts[id as usize];
            let (at, radius) = (|t: f32| part.a + (part.b - part.a) * t, |t: f32| part.ra + (part.rb - part.ra) * t);
            let parent = part.parent.filter(|_| from == 0.0).and_then(|parent| {
                let on = share(&self.parts[parent as usize], part.a);
                made.get(&parent)?.iter().find(|(a, b, _)| (*a..=*b).contains(&on)).map(|made| made.2)
            });
            let leaves = part.leaves.filter(|(middle, _)| (from..=to).contains(&share(part, *middle)));
            let (along, new) = ((part.b - part.a).normalize_or(Vec3::Y), parts.len() as u32);
            if from > 0.0 || (parent.is_none() && part.parent.is_some() && part.order != ROOT) {
                ends.push((new, at(from), -along));
            }
            if to < 1.0 || goes_on.get(&id).is_some_and(|next| !started.contains(next)) {
                ends.push((new, at(to), along));
            }
            made.entry(id).or_default().push((from, to, parts.len() as u32));
            parts.push(Part { parent, a: at(from), b: at(to), ra: radius(from), rb: radius(to), order: part.order, leaves });
            grain.push(all_grain[id as usize]);
        }
        let all = if leafy { self.cards() } else { &[] };
        let cards: Vec<Card> = all.iter().filter_map(|c| {
            let on = share(&self.parts[c.part as usize], c.foot);
            let new = made.get(&c.part)?.iter().find(|(a, b, _)| (*a..=*b).contains(&on))?.2;
            Some(Card { part: new, ..*c })
        }).collect();
        let foliage = Foliage { turn: self.foliage.turn, ..Foliage::new(parts.iter().filter_map(|p| p.leaves).collect(), self.foliage.seed) };
        let holes = holes.iter().copied().filter(|&(at, r)| parts.iter().any(|p: &Part| p.away(at) < r)).collect();
        // (As thick at the foot as the whole tree: its roots are laid on the ground by that, `wood_on`. By the thickest part
        // left, every root of a stump moved a little when the tree was cut, and only the chunks near the cut were made
        // again: there were holes in the roots along the chunks' sides, white dots with the sky in them.)
        Skeleton { girth: self.girth, grain, ..Skeleton::from_parts(parts, foliage, cards, self.leaf, self.bark, Cuts { holes, ends }) }
    }

    /// The tree turned by `rot` about its foot, then moved by `shift`
    /// (cm): a piece that has come to lie (felled.rs). Its masses of
    /// foliage are turned with it. (Each was made an upright one, as wide
    /// as the turned one's box: an oak of 224 m3 of foliage had 692 lying,
    /// and went dark as it came to rest.)
    pub fn posed(&self, rot: glam::Quat, shift: Vec3) -> Skeleton {
        let (at, turn) = (|p: Vec3| rot * p + shift, glam::Mat3::from_quat(rot));
        let laid = Some((turn, shift));
        let mass = |(middle, radii): (Vec3, Vec3)| (at(middle), upright(&laid, radii));
        let parts = self.parts.iter().map(|p| Part { a: at(p.a), b: at(p.b), leaves: p.leaves.map(mass), ..*p }).collect();
        let cards = self.cards().iter().map(|c| Card { foot: at(c.foot), along: rot * c.along, across: rot * c.across, normal: rot * c.normal, ..*c }).collect();
        let foliage = Foliage::laid(self.foliage.masses.iter().map(|&(middle, radii)| (at(middle), radii)).collect(), self.foliage.seed, self.foliage.turn, laid);
        let cuts = Cuts { holes: self.cuts.holes.iter().map(|&(p, r)| (at(p), r)).collect(), ends: self.cuts.ends.iter().map(|&(part, p, out)| (part, at(p), rot * out)).collect() };
        // (Its bark runs the way it grew: that is where its look is laid, `terrain::framed`.)
        Skeleton { grain: self.grain(), ..Skeleton::from_parts(parts, foliage, cards, self.leaf, self.bark, cuts) }
    }

    /// Whether anything was cut off part `i`.
    pub fn is_cut(&self, i: usize) -> bool {
        self.cuts.ends.iter().any(|end| end.0 == i as u32) || self.cuts.holes.iter().any(|&(at, r)| self.parts[i].away(at) < r)
    }

    /// Its parts that something was cut off, alone and without foliage; none if there are none.
    pub fn cut_parts(&self) -> Option<Skeleton> {
        let which: Vec<usize> = (0..self.parts.len()).filter(|&i| self.parts[i].order != ROOT && self.is_cut(i)).collect();
        let new = |part: u32| which.iter().position(|&i| i == part as usize).map(|new| new as u32);
        let ends = self.cuts.ends.iter().filter_map(|&(part, at, out)| Some((new(part)?, at, out))).collect();
        let parts: Vec<Part> = which.iter().map(|&i| Part { parent: None, leaves: None, ..self.parts[i] }).collect();
        let all = self.grain();
        let grain = which.iter().map(|&i| all[i]).collect();
        (!parts.is_empty()).then(|| Skeleton { grain, ..Skeleton::from_parts(parts, Foliage::new(Vec::new(), self.foliage.seed), Vec::new(), self.leaf, self.bark, Cuts { holes: self.cuts.holes.clone(), ends }) })
    }

    /// Places in the wood of part `i`, all through it, that no hole has: what is left of it, and how much of it that is.
    pub fn left(&self, i: usize) -> (Vec<Vec3>, f32) {
        const ALONG: usize = 12;
        const ROUND: usize = 12;
        let p = &self.parts[i];
        let way = (p.b - p.a).normalize_or(Vec3::Y);
        let side = way.any_orthonormal_vector();
        let other = way.cross(side);
        let (mut left, mut much, mut all) = (Vec::new(), 0.0, 0.0);
        for k in 0..=ALONG {
            let t = k as f32 / ALONG as f32;
            let (middle, r) = (p.a.lerp(p.b, t), p.ra + (p.rb - p.ra) * t);
            // (Each ring for the wood nearer to it than to the others.)
            for (share, wood) in [(0.3, 0.25), (0.7, 0.45), (1.0, 0.3)] {
                for n in 0..ROUND {
                    let (sin, cos) = (n as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
                    let at = middle + (side * cos + other * sin) * r * share;
                    all += wood;
                    if self.cuts.holes.iter().all(|&(hole, r)| hole.distance(at) > r) {
                        left.push(at);
                        much += wood;
                    }
                }
            }
        }
        (left, much / all)
    }

    /// A tree of these parts, foliage and cards: how tall, wide and
    /// thick it is worked out from them (`grow`), from its foot.
    fn from_parts(parts: Vec<Part>, foliage: Foliage, cards: Vec<Card>, leaf: u8, bark: u8, cuts: Cuts) -> Skeleton {
        let sideways = |p: Vec3| p.x.abs().max(p.z.abs());
        let wood = parts.iter().map(|p| sideways(p.a).max(sideways(p.b)) + p.ra.max(p.rb)).fold(0.0, f32::max);
        let spread = foliage.bounds().map_or(wood, |(lo, hi)| wood.max(sideways(lo)).max(sideways(hi)));
        let top = parts.iter().map(|p| p.a.y.max(p.b.y) + p.ra.max(p.rb)).fold(0.0, f32::max);
        let height = foliage.bounds().map_or(top, |(_, hi)| top.max(hi.y));
        let girth = parts.iter().map(|p| p.ra).fold(0.0, f32::max);
        Skeleton { parts, height, spread, girth, foliage, leaf, bark, cards: cards.into(), turns: Default::default(), cuts, grain: Vec::new() }
    }

    /// The chunks of ring `l` that the tree is in, its foot at `foot`
    /// (cm): where its wood is, and in the rings that hold them its
    /// masses of foliage, with the chunks whose meshes join theirs; and
    /// those its leaf cards' feet are in (`land::Column::cards`).
    pub fn chunks(&self, foot: DVec3, l: usize) -> Vec<[i32; 3]> {
        let (cell, size, out) = (crate::world::rings::cell(l) as f32, crate::world::rings::chunk_size(l), crate::gpu::mesh::meshed(l) as f64);
        let mut found = std::collections::HashSet::new();
        let mut add = |(from, to): (glam::IVec3, glam::IVec3)| {
            for cz in from.z..=to.z {
                for cy in from.y..=to.y {
                    found.extend((from.x..=to.x).map(|cx| [cx, cy, cz]));
                }
            }
        };
        let chunk = |p: Vec3, out: f64| ((foot + p.as_dvec3() + out) / size as f64).floor().as_ivec3();
        let joined = |lo: Vec3, hi: Vec3| (chunk(lo, -out), chunk(hi, out) + 1);
        // (And as far as it swells where it leaves another: the roots too that leave the trunk, which swell by the trunk only once
        // that is the land's. They are laid on the ground, `wood_on`: up to two trunks' thickness from where they grew.)
        let way = |p: &Part| (p.b - p.a).normalize_or_zero();
        for p in self.parts.iter().filter(|p| p.ra.max(p.rb) >= cell * 0.375) {
            let from = p.parent.map(|parent| &self.parts[parent as usize]);
            if p.order == ROOT && from.is_none_or(|from| from.order == ROOT) {
                continue;
            }
            let out = Vec3::splat(p.ra + from.map_or(0.0, |from| p.ra * BLEND * way(p).cross(way(from)).length()));
            let laid = if p.order == ROOT { Vec3::Y * 2.0 * self.girth } else { Vec3::ZERO };
            add(joined(p.a.min(p.b) - out - laid, p.a.max(p.b) + out));
        }
        for (c, shown) in self.cards().iter().filter_map(|c| Some((c, c.in_ring(cell)?))) {
            // (A hair either way: the column adds these up from its own corner.)
            let at = crate::world::terrain::exact(c.foot).with_y(shown.foot.y);
            add((chunk(at, -0.02), chunk(at, 0.02)));
        }
        if cell >= FOLIAGE_CELL {
            let further = Foliage::reach(cell);
            self.foliage.masses.iter().for_each(|(middle, reach)| add({ let reach = upright(&self.foliage.laid, *reach); joined(*middle - reach - further, *middle + reach + further) }));
        }
        found.into_iter().collect()
    }

    /// Whether the change `edit` reaches the tree, its foot at `foot`
    /// (cm) and turned `turn` quarters: any of its wood above the
    /// ground, or the box of one of its masses of foliage.
    pub fn reached(&self, foot: DVec3, turn: u8, edit: &crate::world::edits::Edit) -> bool {
        // (The edit's middle as the tree has it, not turned.)
        let at = turned((edit.at.as_dvec3() - foot).as_vec3(), 4 - turn % 4);
        let wood = self.parts.iter().filter(|p| p.order != ROOT).any(|p| {
            let along = p.b - p.a;
            let t = ((at - p.a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
            edit.distance(p.a + along * t - at) <= p.ra + (p.rb - p.ra) * t
        });
        wood || self.foliage.masses.iter().any(|(middle, reach)| { let reach = upright(&self.foliage.laid, *reach); edit.distance(at.clamp(*middle - reach, *middle + reach) - at) <= 0.0 })
    }
}

/// The baked trees the land has made itself so far, while the program runs (`handed`).
static HANDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A baked tree has just been reached by a change by hand, and is the land's to make from now on (`Standing::own`).
pub fn handed() {
    HANDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// How many times that has been: land made before the last of them may hold a tree as it was.
pub fn handings() -> u64 {
    HANDED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The baked trees turned (`Standing::as_it_stands`), each made once for all who have it at a time, and let go with the last of them.
/// (They were kept for good, with their leaf cards: 423 MB for all of them each of three ways round. To turn one again takes 0.13 ms.)
static TURNED: Mutex<Option<std::collections::HashMap<(Species, u32, u32, u8), std::sync::Weak<Skeleton>>>> = Mutex::new(None);

fn grown(species: Species, seed: u32, age: f32) -> Arc<Skeleton> {
    let key = (species, seed, age.to_bits());
    if let Some(tree) = GROWN.lock().unwrap().get_or_insert_default().get(&key) {
        return tree.clone();
    }
    // (Grown with the lock let go: two threads may grow the same one, and the first to finish is kept.)
    let tree = Arc::new(grow(species, seed, age));
    GROWN.lock().unwrap().get_or_insert_default().entry(key).or_insert(tree).clone()
}

/// A tree planted by hand, kept in the world's store (store.rs): of
/// what species, which one of it (`grow`'s seed) and how old (0 to 1),
/// where its foot is (cm; it stands on the land there), and how far
/// round it the land's own trees keep out (cm).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Planted {
    pub species: Species,
    pub seed: u32,
    pub age: f32,
    pub x: f64,
    pub z: f64,
    pub clear: f32,
}

/// The tallest any tree gets (cm), and so the furthest one reaches from its foot: a ginkgo's.
pub const TALLEST: f32 = 2500.0;

/// One layer of the land's own trees: a grid with at most one plant to a cell.
struct Layer {
    /// How wide its cells are (cm).
    cell: i32,
    salt: u32,
    /// The chance of a plant in a cell, from how thick the forest is there (0 to 1).
    chance: fn(f32) -> f32,
    /// The widest cells of the land (cm) that still hold it: its roots
    /// in the ground, and its wood and leaves for the rays.
    shown_to: i32,
    /// The tallest a plant of it gets (cm): none reaches further than that from its foot.
    tallest: f32,
}

/// The land's own trees (Karst's layers, with species of our own).
///
/// The land holds the tall ones as far as the ring with cells of 2.56 m,
/// and the small ones as far as the cells the rays read the foliage
/// from near the camera (`NEAR_LEAVES`). (Bushes and junipers were held
/// to the ring of 8 cm, ferns to the ring of 4 cm, and none of their
/// leaves was in an octree: only their stems cast a shadow. Held to
/// 32 cm, a load of the start is 7.84 to 8.16 s for 7.75 to 8.12 with
/// the bushes alone, 8.16 to 8.36 s for 8.01 to 8.39 with the ferns as
/// well, three each, and its octrees 118.9 M numbers for 117.5 M. By a
/// bush at the forest's edge at 1920 x 1080, A B B A four times, a
/// light pass of 11.52 to 11.94 ms for 11.28 to 11.75, the mesh pass the
/// same. Where
/// plants are drawn goes by how tall they are, not by this
/// (`forest::gone_level`): a bush to the ring of 64 cm, a fern to the
/// ring of 16 cm. Past that a fern's leaves still shade the ground,
/// under thick forest, to the ring of 32 cm.)
/// That was the one of 5.12 m while a ring ended where the next one's
/// cells are two pixels wide, not 1.5, as far off: a
/// ring further than Karst's, past which the land was plain green
/// seen from a height. It was 0.9 to 1.0 s more of a load (5.0 to 5.5 s
/// without, 5.9 to 6.5 s with), 4 M triangles and 97 MB on the
/// graphics card. A ring further still, 8.5 to 9.2 s.
const LAYERS: [Layer; 6] = [
    // Old trees, far apart, where the forest is thickest.
    Layer { cell: 2560, salt: 0xA1, chance: |d| (d - 0.55) * 0.9, shown_to: 256, tallest: 2100.0 },
    // The canopy, and lone trees out on the meadows.
    Layer { cell: 640, salt: 0xA2, chance: |d| d * 0.80 + 0.012, shown_to: 256, tallest: 2500.0 },
    // Young trees under and between them, and the maples.
    Layer { cell: 320, salt: 0xA3, chance: |d| d * 0.22, shown_to: 32, tallest: 1300.0 },
    // Bushes, thickest at the forest's edge; junipers on the heights.
    Layer { cell: 200, salt: 0xA4, chance: |d| 0.02 + 0.22 * (1.0 - (d - 0.35).abs() * 3.0).max(0.0), shown_to: NEAR_LEAVES, tallest: 260.0 },
    // Birch groves: close together, only inside a grove (`grove`).
    Layer { cell: 270, salt: 0xA5, chance: |_| 0.62, shown_to: 256, tallest: 1800.0 },
    // Ferns, under thick forest.
    Layer { cell: 120, salt: 0xA6, chance: |d| 0.45 * crate::world::terrain::smoothstep(0.45, 0.75, d), shown_to: NEAR_LEAVES, tallest: 85.0 },
];
const BUSHES: usize = 3;
const BIRCHES: usize = 4;
const FERNS: usize = 5;

/// How much (x, z) belongs to a grove of one species (0: not at all).
/// A birch, a cherry, a ginkgo, a maple do not stand alone among the
/// oaks: each comes in groves some tens of metres across, and each
/// species has its own places (`salt`).
fn grove(x: i32, z: i32, salt: u32) -> f32 {
    use crate::terrain as t;
    t::smoothstep(GROVE_EDGES.0, GROVE_EDGES.1, t::noise(x, z, GROVE_WIDE, t::SEED ^ salt) + 0.25 * t::noise(x, z, 900, t::SEED ^ salt ^ 0x100))
}

/// A grove's numbers: how wide its noise is (cm; a second, of 9 m, makes its edge uneven), and between which sums a place goes from out of it to in it.
pub const GROVE_WIDE: i32 = 4200;
pub const GROVE_EDGES: (f32, f32) = (0.24, 0.30);
/// Where the forest is this thick the birches' groves begin to give way, and where this thick there are none.
pub const BIRCH_EDGES: (f32, f32) = (0.55, 0.85);
/// How many of the oaks a grove of cherries or of ginkgos takes the place of.
pub const GROVE_SHARE: f32 = 0.9;

/// Birch groves are on open ground and at the edge of the woods.
fn birch_grove(x: i32, z: i32) -> f32 {
    let grove = grove(x, z, BIRCH_GROVES);
    // (Most of the land is in no grove: the forest is not asked there.)
    if grove == 0.0 { 0.0 } else { grove * (1.0 - crate::world::terrain::smoothstep(BIRCH_EDGES.0, BIRCH_EDGES.1, crate::world::terrain::forest(x, z))) }
}

/// Between which heights (cm) the trees go from none a fir to all firs (`species_at`). The shaders have it for the woods seen from afar.
pub const FIRS: (f32, f32) = (9500.0, 14000.0);
/// The pines: from how high above the water (cm) there are fewer, to where they are rare; and their share of the trees by the water, and where rare.
pub const PINES: (f32, f32, f32, f32) = (250.0, 650.0, 0.65, 0.03);
/// The groves of birches, of cherries and of ginkgos: their places (`grove`).
pub const BIRCH_GROVES: u32 = 0x7B1;
pub const CHERRIES: u32 = 0x7C1;
pub const GINKGOS: u32 = 0x7C2;
/// How far the heights the firs' and the pines' bands go by wander (cm), and the noise they wander by.
pub const BANDS_UNEVEN: f32 = 1500.0;
pub const UNEVEN_NOISE: (i32, u32) = (2600, crate::world::terrain::SEED ^ 0x7B2);
/// A tree stands this high above the water at least (cm), and on no slope steeper than this.
pub const SHORE: f32 = 190.0;
pub const STEEPEST: f32 = 0.55;

/// Which species grows at a place where the ground is `ground` high:
/// firs on the heights, pines near the shore, and lower down oak woods
/// with tall oaks among them, and groves of cherries and of ginkgos.
/// The bands run into each other: between about 95 m and 140 m a tree
/// is more and more likely to be a fir, and where a band ends is
/// itself uneven from place to place.
fn species_at(x: i32, z: i32, ground: f32, h: u32) -> Species {
    use crate::terrain as t;
    let part = |shift: u32| (h >> shift & 1023) as f32 / 1023.0;
    let uneven = t::noise(x, z, UNEVEN_NOISE.0, UNEVEN_NOISE.1) * BANDS_UNEVEN;
    if part(4) < t::smoothstep(FIRS.0, FIRS.1, ground + uneven) {
        return Species::Fir;
    }
    // Pines keep to a strip along the water, and are rare elsewhere.
    let shore = 1.0 - t::smoothstep(t::WATER + PINES.0, t::WATER + PINES.1, ground + uneven * 0.1);
    if part(14) < shore * PINES.2 + PINES.3 {
        return Species::Pine;
    }
    let among = (h >> 24) as f32 / 255.0;
    if among < GROVE_SHARE * grove(x, z, CHERRIES) {
        Species::Cherry
    } else if among < GROVE_SHARE * grove(x, z, GINKGOS) {
        Species::Ginkgo
    } else if among > 0.8 {
        Species::TallOak
    } else {
        Species::Oak
    }
}

/// The first ring too far for any of the land's own trees to be drawn:
/// from it on the shaders draw the woods on the grass (`far_wood` in
/// materials.wgsl), by the rule the trees stand by, whose numbers
/// they are sent. No ring, where the land's trees are not asked for.
pub fn woods_from() -> usize {
    if !of_the_land() {
        return crate::world::rings::RINGS;
    }
    (0..crate::world::rings::RINGS).find(|&l| LAYERS.iter().all(|layer| crate::world::rings::cell(l) > layer.shown_to)).unwrap_or(crate::world::rings::RINGS)
}

/// Whether the land has its own plants: not the viewer's scene, nor the land with a trial wood planted on it.
pub fn of_the_land() -> bool {
    !crate::world::terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) && PLANTED.lock().unwrap().is_none()
}

/// Whether ring `l` draws all of the land's own plants that ring
/// `finer` draws: the cells of the one can then be the surface of the
/// other as they are (`mesh::wooded`).
pub fn drawn_alike(finer: usize, l: usize) -> bool {
    !of_the_land() || LAYERS.iter().all(|layer| crate::world::rings::cell(finer) > layer.shown_to || crate::world::rings::cell(l) <= layer.shown_to)
}

/// The cells (cm) whose plants the land of ring `l` is written with
/// (`standing`): its own, or if it is `wooded`, written for the
/// surface of the ring `mesh::COARSER` rings finer, that ring's.
pub fn held_as(l: usize, wooded: bool) -> i32 {
    crate::world::rings::cell(if wooded { l.saturating_sub(crate::gpu::mesh::COARSER) } else { l })
}

/// For the woods drawn on the grass: the chance of a tree in a cell of
/// the canopy's, where there is no forest and where it is thickest,
/// and in a cell of the birches' in a grove.
pub fn chances() -> ((f32, f32), f32) {
    (((LAYERS[1].chance)(0.0), (LAYERS[1].chance)(1.0)), (LAYERS[BIRCHES].chance)(0.0))
}

/// And how many cells of its layer's a crown covers, a canopy tree's
/// and a birch's: the ground of a wood where each cell has a tree with
/// the chance `p` is covered by 1 - exp(-p times this). (The first set
/// against the same view with the trees drawn there, from 1500 m up
/// at 9 h and at 13 h: the woods between 4 and 6 km are within 3 % of
/// the trees' colour on average, and beyond within 1 %. The birches'
/// was not set against a picture.)
pub const FAR_CROWNS: (f32, f32) = (3.5, 4.0);

/// The ground's height where a tree can stand: out of the water and
/// its shore, under the treeline, and not on a steep slope.
fn ground_for_tree(x: i32, z: i32) -> Option<f32> {
    use crate::terrain as t;
    let ground = t::height(x, z);
    if !(t::WATER + SHORE..t::treeline(x, z)).contains(&ground) {
        return None;
    }
    let slope = (t::height(x + 80, z) - t::height(x - 80, z)).abs().max((t::height(x, z + 80) - t::height(x, z - 80)).abs()) / 160.0;
    (slope <= STEEPEST).then_some(ground)
}

/// The plant of cell (gx, gz) of a layer, if one grows there: its
/// species, seed and age, and where it stands (cm) on ground how high.
///
/// Nothing of it is kept anywhere: it follows from the cell's number,
/// the same every time it is asked. And the trees of a species are of
/// three seeds and, in a layer, three ages (fewer steps of age than
/// 16 in all, with those the treeline stunts): a forest is grown from
/// a few tens of trees, each standing in many places.
fn tree_at(li: usize, gx: i32, gz: i32) -> Option<Plant> {
    use crate::terrain as t;
    let layer = &LAYERS[li];
    let g = layer.cell;
    let h = t::hash3(gx, 91, gz, t::SEED ^ 0x7EE ^ layer.salt);
    let h2 = t::hash3(gx, 92, gz, t::SEED ^ 0x7EF ^ layer.salt);
    let (x, z) = (gx * g + (h % (g as u32 * 3 / 4)) as i32, gz * g + ((h >> 10) % (g as u32 * 3 / 4)) as i32);
    let roll = (h2 & 1023) as f32 / 1023.0;
    // A birch grove is all birch, with its bushes and ferns: the other trees keep out.
    // (First the most the chance can be, whatever the groves are: most cells are passed over on that, the groves not asked.)
    let most = if li == BIRCHES { (layer.chance)(0.0) } else { (layer.chance)(t::forest(x, z)) };
    if roll >= most {
        return None;
    }
    let chance = match li {
        BIRCHES => most * birch_grove(x, z),
        BUSHES | FERNS => most,
        _ => most * (1.0 - birch_grove(x, z)),
    };
    if roll >= chance {
        return None;
    }
    // (The rest takes the ground's height at nine places, and every
    // column that the plant may reach asks for it: what was found is
    // kept. 7.0 s of the threads' work in a load without that, for
    // 480 000 answers in 5 100 columns; 3.0 s with it.)
    let key = (li as u8, gx, gz);
    if let Some(found) = FOUND.read().unwrap().as_ref().and_then(|found| found.get(&key)) {
        return *found;
    }
    let found = (|| {
        let ground = ground_for_tree(x, z)?;
        // Toward the treeline the forest thins out and the trees are
        // stunted. Crests and summits that stand well above the land
        // round them stay bare too.
        let line = t::treeline(x, z);
        let thin = t::smoothstep(line - 4500.0, line, ground);
        let around = (t::height(x + 5000, z) + t::height(x - 5000, z) + t::height(x, z + 5000) + t::height(x, z - 5000)) * 0.25;
        let exposed = t::smoothstep(500.0, 1700.0, ground - around);
        // (And not where a shape of the world's stands on its place. That is asked of the disk: once, like the rest.)
        (roll < chance * (1.0 - thin) * (1.0 - exposed) && !crate::world::shapes::holds(glam::IVec3::new(x, ground as i32 + 5, z))).then_some((ground, line))
    })();
    let found = found.map(|(ground, line)| plant_of(li, x, z, ground, line, h, h2));
    let mut all = FOUND.write().unwrap();
    let all = all.get_or_insert_default();
    // (Not without end, as the camera travels: begun again at half a million.)
    if all.len() >= 1 << 19 {
        all.clear();
    }
    all.insert(key, found);
    found
}

/// The cells `tree_at` has gone to the ground for, and what it found there.
static FOUND: std::sync::RwLock<Option<std::collections::HashMap<(u8, i32, i32), Option<Plant>>>> = std::sync::RwLock::new(None);

/// A plant of the land's own: its species, seed and age, and where it stands (x, z, cm) on ground how high.
/// And by how many quarters of a turn it is turned (`turned`): none, but for a baked tree.
type Plant = (Species, u32, f32, i32, i32, f32, u8);

/// What grows in a cell of layer `li` at (x, z), where the ground is `ground` high and the treeline at `line`.
fn plant_of(li: usize, x: i32, z: i32, ground: f32, line: f32, h: u32, h2: u32) -> Plant {
    use crate::terrain as t;
    // (Three sizes.)
    let size = (h2 >> 10) % 3;
    let between = |young: f32, old: f32| young + (old - young) * size as f32 * 0.5;
    let (species, age) = match li {
        0 => (if ground > 10500.0 { Species::Fir } else { Species::Oak }, between(0.9, 1.0)),
        1 => (species_at(x, z, ground, h2), between(0.62, 1.0)),
        2 if (h2 >> 24) as f32 / 255.0 < grove(x, z, 0x7C3) => (Species::Maple, between(0.6, 1.0)),
        2 => (species_at(x, z, ground, h2), between(0.22, 0.48)),
        BUSHES => (if ground + t::noise(x, z, 2600, t::SEED ^ 0x7B2) * 1500.0 > 11500.0 { Species::Juniper } else { Species::Bush }, between(0.6, 1.0)),
        BIRCHES => (Species::Birch, between(0.6, 1.0)),
        _ => (Species::Fern, between(0.6, 1.0)),
    };
    let age = age * (1.0 - 0.45 * t::smoothstep(line - 3500.0, line, ground));
    if baked() {
        // (One of the trees that were baked: bake.rs.)
        return (species, 1 + (h >> 20) % VARIANTS, STAGES[stage(age)], x, z, ground, (h2 >> 13 & 3) as u8);
    }
    (species, 1 + (h >> 20) % 3, (age * 16.0).round() / 16.0, x, z, ground, 0)
}

/// Whether the land's trees are drawn from what was baked of them
/// (bake.rs, forest.rs), and the land itself holds their roots and no
/// more: in the game, from before any land is made (`bake::open`). Not
/// in the viewer, nor of a wood planted to try things on (`plant`),
/// whose trees are the land's.
pub static BAKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn baked() -> bool {
    BAKED.load(std::sync::atomic::Ordering::Relaxed) && of_the_land()
}

/// How many trees of each species are baked at each age, and the ages
/// (of full grown): a tree of the land's is the nearest of them.
pub const VARIANTS: u32 = 5;
pub const STAGES: [f32; 4] = [0.3, 0.55, 0.8, 1.0];
/// What each of them is called, on the title screen.
pub const STAGE_NAMES: [&str; STAGES.len()] = ["YOUNG", "HALF GROWN", "GROWN", "OLD"];

/// Which of `STAGES` is nearest to `age`.
pub fn stage(age: f32) -> usize {
    (0..STAGES.len()).min_by(|&a, &b| (STAGES[a] - age).abs().total_cmp(&(STAGES[b] - age).abs())).unwrap()
}

/// `p` turned `turn` quarters of a turn about the upright through the
/// origin: a baked tree stands any of four ways (the same in
/// mesh.wgsl). Quarters, and no less: a point of a ring's lattice
/// turned so is a point of it again, and what is baked of a tree in
/// a ring's cells goes into the land's as it is (`Column::grids`).
pub fn turned(p: Vec3, turn: u8) -> Vec3 {
    let (sin, cos) = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][turn as usize % 4];
    Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos)
}

/// Which of a tree's wood: see `Skeleton::wood_on`.
#[derive(Clone, Copy, PartialEq)]
pub enum Wood {
    All,
    Roots,
    Trunk,
}

/// A baked tree where it stands: which tree (its species, its seed
/// and which of `STAGES`), its foot (cm; `y` the ground there), and how
/// it is turned.
#[derive(Clone, Copy)]
pub struct Standing {
    pub species: Species,
    pub seed: u32,
    pub stage: usize,
    pub x: f64,
    pub y: f32,
    pub z: f64,
    pub turn: u8,
    /// A change by hand reaches it (`Skeleton::reached`): the land
    /// makes all of it, as it does where no tree is baked, and it is
    /// not drawn from what was baked of it. A hole or a block is in
    /// the land's octrees, and what is baked of a tree is whole.
    pub own: bool,
}

impl Standing {
    pub fn grown(&self) -> Arc<Skeleton> {
        grown(self.species, self.seed, STAGES[self.stage])
    }

    /// The tree turned as it stands.
    pub fn as_it_stands(&self) -> Arc<Skeleton> {
        let (tree, key) = (self.grown(), (self.species, self.seed, STAGES[self.stage].to_bits(), self.turn % 4));
        if key.3 == 0 {
            return tree;
        }
        let had = || TURNED.lock().unwrap().get_or_insert_default().get(&key).and_then(std::sync::Weak::upgrade);
        had().unwrap_or_else(|| {
            let turned = Arc::new(tree.turned(key.3));
            // (Another thread may have turned it meanwhile: the first one's is kept.)
            let mut all = TURNED.lock().unwrap();
            let kept = all.get_or_insert_default().entry(key).or_default();
            kept.upgrade().unwrap_or_else(|| {
                *kept = Arc::downgrade(&turned);
                turned
            })
        })
    }

    /// Whether the change `edit` reaches it (`Skeleton::reached`).
    ///
    /// The one test of it, for the program, which stops drawing a tree
    /// when a change reaches it (`Game::click`), and for the land,
    /// which makes it from then on. The land used to leave out the
    /// changes wholly under the foot, which can reach the trunk all the
    /// same, rounded under it: an oak dug there had no trunk, and only
    /// its roots, until the next start.
    pub fn reached(&self, edit: &crate::world::edits::Edit) -> bool {
        let (lo, hi) = self.bounds();
        edit.reaches(lo, hi) && self.grown().reached(self.foot(), self.turn, edit)
    }

    /// The box it is in (cm): no part of the tree is further from its foot than its spread, and its height up.
    fn bounds(&self) -> (glam::IVec3, glam::IVec3) {
        let (tree, foot) = (self.grown(), self.foot());
        let (spread, up) = (DVec3::splat(tree.spread as f64), DVec3::Y * tree.height as f64);
        ((foot - spread).floor().as_ivec3(), (foot + spread + up).ceil().as_ivec3())
    }

    /// Its foot (cm): sunk a little into the ground it stands on, as it is drawn.
    pub fn foot(&self) -> glam::DVec3 {
        glam::DVec3::new(self.x, (self.y - sunk(self.grown().girth)) as f64, self.z)
    }
}

/// How tall the plants of `layer` grow at the most (cm); one planted by hand, as any tree. None: there is no such layer.
pub fn layer_tallest(layer: u8) -> Option<f32> {
    if layer == 255 { Some(TALLEST) } else { LAYERS.get(layer as usize).map(|layer| layer.tallest) }
}

/// The widest cells (cm) that show a plant of `layer`.
pub fn layer_shown_to(layer: u8) -> i32 {
    LAYERS.get(layer as usize).map_or(LAYERS[0].shown_to, |layer| layer.shown_to)
}

/// The widest cells (cm) that show any tree.
pub fn shown_to_widest() -> i32 {
    LAYERS.iter().map(|layer| layer.shown_to).max().unwrap()
}

/// The baked trees of the box from (x0, z0) to (x1, z1) (cm), of
/// the layers `wanted` (their places in `LAYERS`; 255: planted by hand): those whose feet are in it
/// or, with `reach`, any that can reach into it in land with cells
/// `s` cm wide. As `standing` finds them, each the baked tree nearest
/// to what would stand there.
pub fn baked_plants(wanted: &dyn Fn(u8) -> bool, s: i32, reach: bool, (x0, z0): (i32, i32), (x1, z1): (i32, i32)) -> Vec<Standing> {
    let left = |x: f64, z: f64, ground: f32| crate::world::edits::left_standing(x.floor() as i32, ground as i32, z.floor() as i32);
    let within = |x: f64, z: f64| reach || (x >= x0 as f64 && x < x1 as f64 && z >= z0 as f64 && z < z1 as f64);
    let out = if reach { TALLEST as f64 + 4.0 * s as f64 } else { 0.0 };
    let by_hand = crate::store::planted((x0 as f64 - out, z0 as f64 - out), (x1 as f64 + out, z1 as f64 + out));
    let by_hand = by_hand.into_iter().filter(|_| wanted(255)).map(|p| (p, crate::world::terrain::height(p.x as i32, p.z as i32))).filter(|(p, ground)| within(p.x, p.z) && left(p.x, p.z, *ground));
    // (Of one planted by hand its seed says which tree it is, and after the last of them, the same ones turned a quarter more.)
    let mut all: Vec<Standing> = by_hand.map(|(p, ground)| Standing { species: p.species, seed: 1 + p.seed.wrapping_sub(1) % VARIANTS, stage: stage(p.age), x: p.x, y: ground, z: p.z, turn: (p.seed.wrapping_sub(1) / VARIANTS % 4) as u8, own: false }).collect();
    for (li, layer) in LAYERS.iter().enumerate().filter(|(li, _)| wanted(*li as u8)) {
        let (g, out) = (layer.cell, if reach { layer.tallest.ceil() as i32 + 4 * s } else { 0 });
        for gz in (z0 - out - g).div_euclid(g)..=(z1 + out).div_euclid(g) {
            for gx in (x0 - out - g).div_euclid(g)..=(x1 + out).div_euclid(g) {
                let found = tree_at(li, gx, gz).filter(|plant| within(plant.3 as f64, plant.4 as f64) && crate::store::clear_of_planted(plant.3 as f64, plant.4 as f64) && left(plant.3 as f64, plant.4 as f64, plant.5));
                if let Some((species, seed, age, x, z, ground, turn)) = found {
                    all.push(Standing { species, seed, stage: stage(age), x: x as f64, y: ground, z: z as f64, turn, own: false });
                }
            }
        }
    }
    // Those a change by hand reaches. (None, nearly everywhere: the changes anywhere near are asked for once. Not at all where the
    // cells are too wide for any tree: such a column is up to 10 km wide, and would have every small change there read from the store.)
    if all.is_empty() {
        return all;
    }
    let far = glam::IVec3::new(TALLEST as i32, 0, TALLEST as i32);
    let any = !crate::world::edits::reaching(glam::IVec3::new(x0, i32::MIN / 2, z0) - far - out as i32, glam::IVec3::new(x1, i32::MAX / 2, z1) + far + out as i32, 1).is_empty();
    // (Then for each plant those near it. Each plant was tried with every change of the whole box: with a million
    // changes in the 9 km round the start the world had not loaded after 500 s, for 8 s.)
    for plant in all.iter_mut().filter(|_| any) {
        let (lo, hi) = plant.bounds();
        plant.own = crate::world::edits::reaching(lo, hi, 1).iter().any(|edit| plant.reached(edit));
    }
    all
}

#[cfg(test)]
thread_local! {
    /// A test that is about the ground asks for the land without its own trees: on its own thread.
    pub static BARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Every tree that can reach the box from (x0, z0) to (x1, z1) (cm)
/// in land with cells `s` cm wide, each with its foot: the viewer's on
/// its floor; or the trial wood, if one was planted; or the land's own
/// (`tree_at`), the small ones left out where the cells are wide. And
/// with either, those planted by hand in the world (`Planted`). Not
/// one whose foot is in a hole or under something built
/// (`edits::left_standing`), nor one of the land's own where a shape of
/// the world's stands. `shown_as`: the land's own as cells that
/// wide show them, which is `s` but for `land::Column::new_as`
/// (`held_as`).
pub fn standing(s: i32, shown_as: i32, (x0, z0): (i32, i32), (x1, z1): (i32, i32)) -> Vec<(Arc<Skeleton>, DVec3)> {
    if crate::world::terrain::VIEWER.load(std::sync::atomic::Ordering::Relaxed) {
        return shown().into_iter().map(|tree| (tree, DVec3::new(0.0, crate::world::terrain::FLOOR as f64, 0.0))).collect();
    }
    // (A little into the ground, for the slope: its trunk's foot is level, and a bush's stub is not buried. Its roots follow the ground, `wood_on`.)
    let stand = |tree: Arc<Skeleton>, x: f64, z: f64, ground: f32| {
        let sunk = sunk(tree.girth);
        (tree, DVec3::new(x, (ground - sunk) as f64, z))
    };
    // (None whose foot was dug away or built over before the program started: `edits::left_standing`.)
    let left = |x: f64, z: f64, ground: f32| crate::world::edits::left_standing(x.floor() as i32, ground as i32, z.floor() as i32);
    let out = TALLEST as f64 + 4.0 * s as f64;
    let by_hand = crate::store::planted((x0 as f64 - out, z0 as f64 - out), (x1 as f64 + out, z1 as f64 + out));
    let by_hand = by_hand.into_iter().map(|p| (p, crate::world::terrain::height(p.x as i32, p.z as i32))).filter(|(p, ground)| left(p.x, p.z, *ground));
    let mut all: Vec<_> = by_hand.map(|(p, ground)| stand(grown(p.species, p.seed, p.age), p.x, p.z, ground)).collect();
    if let Some(planted) = PLANTED.lock().unwrap().as_ref() {
        all.extend(planted.iter().cloned());
        return all;
    }
    #[cfg(test)]
    if BARE.get() {
        return all;
    }
    for (li, layer) in LAYERS.iter().enumerate().filter(|(_, layer)| shown_as <= layer.shown_to) {
        let (g, out) = (layer.cell, layer.tallest.ceil() as i32 + 4 * s);
        // (A plant is up to three quarters of a cell from its cell's corner.)
        for gz in (z0 - out - g).div_euclid(g)..=(z1 + out).div_euclid(g) {
            for gx in (x0 - out - g).div_euclid(g)..=(x1 + out).div_euclid(g) {
                // (Not within what a tree planted by hand keeps clear.)
                let found = tree_at(li, gx, gz).filter(|plant| crate::store::clear_of_planted(plant.3 as f64, plant.4 as f64) && left(plant.3 as f64, plant.4 as f64, plant.5));
                if let Some((species, seed, age, x, z, ground, _)) = found {
                    all.push(stand(grown(species, seed, age), x as f64, z as f64, ground));
                }
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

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
