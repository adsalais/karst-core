//! The leaf cards: where each is on its twig, and which of them a ring draws.

use super::*;
use glam::Vec3;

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
}
