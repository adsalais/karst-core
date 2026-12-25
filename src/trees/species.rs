//! The kinds of tree, and the numbers each is grown by.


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
    pub(super) fn bark(self) -> u8 {
        match self {
            Species::Birch => crate::world::terrain::BIRCH,
            Species::Pine => crate::world::terrain::PINE_BARK,
            Species::Cherry => crate::world::terrain::CHERRY_BARK,
            Species::Ginkgo => crate::world::terrain::GINKGO_BARK,
            _ => crate::world::terrain::BARK,
        }
    }

    /// What its foliage is made of.
    pub(super) fn leaf(self) -> u8 {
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
pub(super) const ORDERS: usize = 4;

/// How the limbs of one order grow.
pub(super) struct Habit {
    /// How many straight parts a limb is made of.
    pub(super) pieces: u32,
    /// Its length, of the limb it grows from (not the trunk's: `Form::height`).
    pub(super) length: (f32, f32),
    /// Its angle from the direction of the limb it grows from (radians).
    pub(super) angle: (f32, f32),
    /// How far it bends upward along its length (negative: it droops).
    pub(super) rise: f32,
    /// How far it wanders, and how far it sweeps to one side over its length, in one curve (a side of its own).
    pub(super) wander: f32,
    pub(super) sweep: f32,
    /// Its radius where it starts, of its parent's there; and at its tip, of that.
    pub(super) thick: f32,
    pub(super) tip: f32,
    /// How many limbs of the next order it carries, from this share of its length to its tip.
    pub(super) children: (u32, u32),
    pub(super) from: f32,
}

/// The numbers that make a species.
pub(super) struct Form {
    /// Full grown (cm), and the trunk's radius at the foot, of the height.
    pub(super) height: (f32, f32),
    pub(super) girth: f32,
    pub(super) orders: [Habit; ORDERS],
    /// How much shorter the limbs get toward the tip of the one they grow from (0: none, 1: nothing at the tip).
    pub(super) narrowing: f32,
    /// A clump of foliage: its radius (cm), and its height of that.
    pub(super) clump: f32,
    pub(super) flat: f32,
    /// The roots that show at the foot.
    pub(super) roots: Roots,
}

pub(super) fn form(species: Species) -> Form {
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

/// How a species' roots show at its foot (`Growing::roots`).
#[derive(Clone, Copy)]
pub(super) struct Roots {
    /// How many (the second number not reached).
    pub(super) count: (f32, f32),
    /// How far one runs, and how thick it is where it leaves the trunk, in the trunk's radius at the foot.
    pub(super) reach: (f32, f32),
    pub(super) thick: f32,
    /// How high up the trunk its ridge begins, in the same.
    pub(super) flare: f32,
    /// How many times a great one divides.
    pub(super) forks: u32,
    /// How far it bends aside, of its length.
    pub(super) crook: f32,
}

/// An oak: many and heavy, dividing twice, winding. (At 4.5 to 7.5 they went too far from the trunk.)
pub(super) const ROOTS_OAK: Roots = Roots { count: (5.0, 8.0), reach: (2.6, 4.2), thick: 0.5, flare: 1.25, forks: 2, crook: 0.45 };
/// A tall oak: as an oak's, their ridges higher up the trunk, straighter.
const ROOTS_TALL_OAK: Roots = Roots { count: (5.0, 7.0), reach: (2.4, 4.0), thick: 0.5, flare: 1.7, forks: 2, crook: 0.3 };
/// A fir: a few short stout ones that do not divide, nearly straight.
const ROOTS_FIR: Roots = Roots { count: (3.0, 5.0), reach: (2.0, 3.2), thick: 0.42, flare: 0.8, forks: 0, crook: 0.15 };
/// A pine: a few long ones, gnarled, dividing once.
pub(super) const ROOTS_PINE: Roots = Roots { count: (3.0, 5.0), reach: (3.5, 6.0), thick: 0.45, flare: 1.0, forks: 1, crook: 0.7 };
/// A ginkgo: a few plain ones, dividing once.
const ROOTS_GINKGO: Roots = Roots { count: (3.0, 5.0), reach: (2.5, 4.0), thick: 0.4, flare: 0.9, forks: 1, crook: 0.2 };
/// A maple: many thin ones that run far over the ground and wind.
pub(super) const ROOTS_MAPLE: Roots = Roots { count: (4.0, 7.0), reach: (5.0, 8.0), thick: 0.36, flare: 0.7, forks: 1, crook: 0.6 };
/// A cherry: a few that run very far, just under the ground.
pub(super) const ROOTS_CHERRY: Roots = Roots { count: (3.0, 5.0), reach: (5.0, 9.0), thick: 0.4, flare: 0.8, forks: 1, crook: 0.35 };
