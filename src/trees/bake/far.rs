//! The pictures of a tree from all sides, for where it is too small to be a
//! mesh.

use super::*;
use crate::trees::{self, Skeleton};
use glam::Vec3;

/// The pictures of a tree: from how many sides round it and from how
/// many heights (level, then every 30 degrees up), how many texels
/// each is across, and at how many sizes, each half the one before.
/// (Sent to the shader.)
pub const FAR_VIEWS: (usize, usize) = (8, 3);
pub const FAR_TEXELS: usize = 32;
pub const FAR_MIPS: usize = 4;
/// How much of a texel of a picture the wood, or the leaf cards, have to fill to be seen in it.
const FAR_FILL: f32 = 0.5;
/// How many bytes the pictures of one tree are: at each size, four a
/// texel (`far_texel`), then one a texel for how near it is (`far`).
pub const FAR_BYTES: usize = FAR_VIEWS.0 * FAR_VIEWS.1 * 5 * (FAR_TEXELS * FAR_TEXELS + FAR_TEXELS * FAR_TEXELS / 4 + FAR_TEXELS * FAR_TEXELS / 16 + FAR_TEXELS * FAR_TEXELS / 64);

/// How far a tree reaches from its axis and how high (cm): its wood, its masses of foliage and its leaf cards.
pub(super) fn reach(tree: &Skeleton) -> [f32; 2] {
    let mut reach = [1.0f32, 1.0];
    let mut add = |p: Vec3, r: f32| reach = [reach[0].max(p.x.hypot(p.z) + r), reach[1].max(p.y + r)];
    for w in tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None) {
        add(w.a, w.ra);
        add(w.b, w.rb);
    }
    if let Some((lo, hi)) = tree.foliage.bounds() {
        add(Vec3::new(lo.x.abs().max(hi.x.abs()), hi.y, lo.z.abs().max(hi.z.abs())), 0.0);
    }
    for c in tree.cards() {
        for p in [c.foot - c.across * 0.5, c.foot + c.across * 0.5, c.foot + c.along - c.across * 0.5, c.foot + c.along + c.across * 0.5] {
            add(p, 0.0);
        }
    }
    reach
}

/// One of a picture's sides, as it is drawn: the way it is seen from.
struct Side {
    /// How many texels it is each way.
    n: usize,
    /// The way to the eye, and the picture's two ways.
    to_eye: Vec3,
    right: Vec3,
    up: Vec3,
    /// How far it reaches from its middle, across and up, and that middle (cm).
    half: [f32; 2],
    centre: Vec3,
    /// The most anything of it can be in front of the square or behind it (cm): as `vs_far` has it.
    deep: f32,
}

/// The nearest thing in a texel: how near the eye it is, what it is of, the way it faces, and its card's number.
#[derive(Clone, Copy)]
struct Nearest {
    depth: f32,
    material: u8,
    faces: Vec3,
    card: u8,
}

const NOTHING: Nearest = Nearest { depth: f32::MIN, material: 0, faces: Vec3::ZERO, card: 0 };

/// What of a tree is in each texel of a side: how much of it is filled, and the nearest there.
struct TexelLayer {
    filled: Vec<f32>,
    nearest: Vec<Nearest>,
}

impl TexelLayer {
    fn new(side: &Side) -> TexelLayer {
        TexelLayer { filled: vec![0.0; side.n * side.n], nearest: vec![NOTHING; side.n * side.n] }
    }
}

impl Side {
    /// Side `a` round and `e` up, `n` texels wide. (The way to the eye and the picture's two ways are the same as `vs_far` has them.)
    fn new(a: usize, e: usize, n: usize, reach: [f32; 2]) -> Side {
        let (el, az) = ((e as f32 * 30.0).to_radians(), (a as f32 * 360.0 / FAR_VIEWS.0 as f32).to_radians());
        let to_eye = Vec3::new(el.cos() * az.cos(), el.sin(), el.cos() * az.sin());
        let right = Vec3::new(az.sin(), 0.0, -az.cos());
        let up = to_eye.cross(right);
        let half = [reach[0], reach[1] * 0.5 * el.cos() + reach[0] * el.sin()];
        let deep = reach[0] * el.cos() + reach[1] * 0.5 * el.sin();
        Side { n, to_eye, right, up, half, centre: Vec3::new(0.0, reach[1] * 0.5, 0.0), deep }
    }

    /// Where a place is in the picture, in texels, and how near the eye.
    fn seen(&self, p: Vec3) -> Vec3 {
        let (q, n) = (p - self.centre, self.n as f32);
        Vec3::new((q.dot(self.right) / self.half[0] * 0.5 + 0.5) * n, (0.5 - q.dot(self.up) / self.half[1] * 0.5) * n, q.dot(self.to_eye))
    }
}

/// The leaf cards. `pixel`: how wide one is where the picture takes over from the meshes.
fn draw_cards(side: &Side, cards: &[trees::Card], pixel: f32) -> TexelLayer {
    let n = side.n;
    let mut drawn = TexelLayer::new(side);
    for c in cards {
        let corners = [c.foot - c.across * 0.5, c.foot + c.across * 0.5, c.foot + c.along + c.across * 0.5, c.foot + c.along - c.across * 0.5].map(|p| side.seen(p));
        let (lo, hi) = (corners[0].min(corners[1]).min(corners[2]).min(corners[3]), corners[0].max(corners[1]).max(corners[2]).max(corners[3]));
        let (wide, long) = ((corners[1] - corners[0]).truncate(), (corners[3] - corners[0]).truncate());
        let area = wide.perp_dot(long);
        if area.abs() < 1e-6 {
            continue;
        }
        let of_card = pixel / c.across.length();
        let within = |x: f32, y: f32| {
            // (Where on the card: across it, and from its foot up.)
            let p = glam::Vec2::new(x, y) - corners[0].truncate();
            let (u, v) = (p.perp_dot(long) / area, wide.perp_dot(p) / area);
            (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) && on_spray(c.material, u, v, of_card)
        };
        let depth = (corners[0].z + corners[2].z) * 0.5;
        for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().clamp(0.0, n as f32) as usize) {
            for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().clamp(0.0, n as f32) as usize) {
                // (Nine places in the texel.)
                let inside = (0..9).filter(|k| within(i as f32 + (k % 3) as f32 / 3.0 + 1.0 / 6.0, j as f32 + (k / 3) as f32 / 3.0 + 1.0 / 6.0)).count();
                if inside == 0 {
                    continue;
                }
                drawn.filled[j * n + i] += inside as f32 / 9.0;
                if depth > drawn.nearest[j * n + i].depth {
                    drawn.nearest[j * n + i] = Nearest { depth, material: c.material, faces: c.normal, card: c.hash };
                }
            }
        }
    }
    drawn
}

/// The masses of foliage: a mesh, each texel the triangle at its middle.
fn draw_masses(side: &Side, leaf: u8, pos: &[Vec3], normal: &[Vec3], idx: &[u32]) -> Vec<Nearest> {
    let n = side.n;
    let mut top = vec![NOTHING; n * n];
    for t in idx.chunks_exact(3) {
        let [p0, p1, p2] = [side.seen(pos[t[0] as usize]), side.seen(pos[t[1] as usize]), side.seen(pos[t[2] as usize])];
        let area = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
        if area.abs() < 1e-9 {
            continue;
        }
        let (lo, hi) = (p0.min(p1).min(p2), p0.max(p1).max(p2));
        for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().min(n as f32) as usize) {
            for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().min(n as f32) as usize) {
                let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
                let w0 = ((p1.x - x) * (p2.y - y) - (p1.y - y) * (p2.x - x)) / area;
                let w1 = ((p2.x - x) * (p0.y - y) - (p2.y - y) * (p0.x - x)) / area;
                let w2 = 1.0 - w0 - w1;
                let depth = w0 * p0.z + w1 * p1.z + w2 * p2.z;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 || depth <= top[j * n + i].depth {
                    continue;
                }
                let faces = normal[t[0] as usize] * w0 + normal[t[1] as usize] * w1 + normal[t[2] as usize] * w2;
                top[j * n + i] = Nearest { depth, material: leaf, faces, card: 0 };
            }
        }
    }
    top
}

/// The wood. The nearest is of what fills half a texel by itself.
fn draw_limbs(side: &Side, sticks: &[trees::Stick]) -> TexelLayer {
    let Side { n, to_eye, right, up, half, .. } = *side;
    let texel = 2.0 * half[0] / n as f32;
    let mut drawn = TexelLayer::new(side);
    for w in sticks {
        let (a, b) = (side.seen(w.a), side.seen(w.b));
        // (A texel is not as high as it is wide: distances are taken in cm, and a texel's size across the part and along it.)
        let tall = 2.0 * half[1] / n as f32;
        let widest = (w.ra.max(w.rb) / texel.min(tall)).ceil() + 1.0;
        let (lo, hi) = (a.min(b) - widest, a.max(b) + widest);
        let cm = |x: f32, y: f32| glam::Vec2::new(x * texel, y * tall);
        let (a2, b2) = (cm(a.x, a.y), cm(b.x, b.y));
        let runs = (b2 - a2).normalize_or(glam::Vec2::X);
        let (wide, long) = (runs.y.abs() * texel + runs.x.abs() * tall, runs.x.abs() * texel + runs.y.abs() * tall);
        for j in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().clamp(0.0, n as f32) as usize) {
            for i in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().clamp(0.0, n as f32) as usize) {
                let p = cm(i as f32 + 0.5, j as f32 + 0.5);
                let along = if (b2 - a2).length_squared() > 0.0 { ((p - a2).dot(b2 - a2) / (b2 - a2).length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                let off = p - a2.lerp(b2, along);
                let thick = w.ra + (w.rb - w.ra) * along;
                // (Across the part, how much of the texel it covers; along it, how much of the texel it is long.)
                let across = (thick + 0.5 * wide - off.length()).clamp(0.0, (2.0 * thick).min(wide)) / wide;
                if across <= 0.0 {
                    continue;
                }
                drawn.filled[j * n + i] += across * (((b2 - a2).length() + 2.0 * thick) / long).min(1.0);
                let depth = a.z + (b.z - a.z) * along + thick;
                if across >= 0.5 && depth > drawn.nearest[j * n + i].depth {
                    let aside = (right * off.x - up * off.y) / thick.max(off.length());
                    drawn.nearest[j * n + i] = Nearest { depth, material: w.bark, faces: aside + to_eye * (1.0 - aside.length_squared()).max(0.0).sqrt(), card: 0 };
                }
            }
        }
    }
    drawn
}

/// What a texel shows of the three, and whether there is wood in it, behind or not: `bark` where only much thin wood fills it.
fn topmost(side: &Side, at: usize, cards: &TexelLayer, masses: &[Nearest], limbs: &TexelLayer, bark: u8) -> (Nearest, bool) {
    let mut top = masses[at];
    if cards.filled[at] >= FAR_FILL && cards.nearest[at].depth > top.depth {
        top = cards.nearest[at];
    }
    let behind = limbs.filled[at] >= FAR_FILL;
    if behind && limbs.nearest[at].depth > top.depth {
        top = limbs.nearest[at];
    } else if behind && top.material == 0 {
        top = Nearest { depth: 0.0, material: bark, faces: Vec3::new(side.to_eye.x, 0.0, side.to_eye.z), card: top.card };
    }
    (top, behind)
}

/// The pictures of a tree that stand for it far off: what its last
/// level of meshes shows, seen from `FAR_VIEWS` sides, each
/// `FAR_TEXELS` texels across and again at each smaller size, one
/// after the other as the graphics card keeps them. They are fitted
/// to `reach`.
///
/// A texel says what is nearest the eye there (`far_texel`): its material
/// (0: nothing), the number of the leaf card it is of if it is of
/// one, which way it faces, and whether there is wood behind it, which
/// is what shows when the leaves are down. And, apart, how near the eye
/// it is, from the picture's square through the tree's middle: from the
/// most it can be behind it (0) to the most in front (255), which
/// `fs_far` puts it back to, so that it is lit from where the mesh's
/// surface was. A leaf card is there where
/// the leaves of the cards through a texel fill `FAR_FILL` of it
/// together (`on_spray`); and so is the wood, all its parts through
/// the texel together, each as thick as the mesh is drawn where the
/// picture takes over, or not there. (Each as thick as it is, all
/// were counted: under the snow a bush had dark specks and a stump as
/// a picture, and nothing nearer, as a mesh.)
///
/// Nothing may be larger here than the mesh shows it, or a plant grows
/// at one step as one walks away. From three places over a wood in
/// July, 1272 x 720, against the same with meshes three times as far:
/// 5694, 5119 and 3627 pixels more than 24 levels off with cards as
/// filled squares, all the wood, and masses the mesh did not show;
/// 2570, 2377 and 1784 now. It flickers about as it did: from two of them,
/// pixels that change by more than 4 levels from a frame to the next,
/// standing, 76 and 74 before, 55 and 58 now; by more than 24, the
/// camera going 1 cm aside a frame, 44 and 65, now 47 and 52.
pub(super) fn far(tree: &Skeleton, reach: [f32; 2], cards: &[trees::Card], pos: &[Vec3], normal: &[Vec3], idx: &[u32]) -> Vec<u8> {
    // (A pixel where the picture takes over from the meshes: at every size it is drawn as they are there.)
    let pixel = size(reach) / FAR_PIXELS;
    // (The wood as `wood_out` in mesh.wgsl draws it there: how thick, or not at all. A bush's thin stems, each as thick as it is,
    // filled the texels at its foot together, and it stood on a dark trunk that its mesh had nothing of.)
    let seen_as = |r: f32| r.max(WOOD_LEAST * pixel) * crate::world::terrain::smoothstep(WOOD_GONE.0, WOOD_GONE.1, r / pixel);
    let mut sticks = tree.wood_on(0.0, Vec3::ZERO, |_, _| 0.0, 0, trees::Wood::Trunk, None);
    let bark = sticks.first().map_or(0, |w| w.bark);
    for w in &mut sticks {
        (w.ra, w.rb) = (seen_as(w.ra), seen_as(w.rb));
    }
    sticks.retain(|w| w.ra.max(w.rb) > 0.0);
    let mut bytes = Vec::with_capacity(FAR_BYTES);
    for mip in 0..FAR_MIPS {
        let n = FAR_TEXELS >> mip;
        let (wide, high) = (FAR_VIEWS.0 * n, FAR_VIEWS.1 * n);
        let mut picture = vec![0u8; wide * high * 4];
        let mut nearness = vec![128u8; wide * high];
        for (e, a) in (0..FAR_VIEWS.1).flat_map(|e| (0..FAR_VIEWS.0).map(move |a| (e, a))) {
            let side = Side::new(a, e, n, reach);
            let (leaves, masses, wood) = (draw_cards(&side, cards, pixel), draw_masses(&side, tree.leaf, pos, normal, idx), draw_limbs(&side, &sticks));
            for (j, i) in (0..n).flat_map(|j| (0..n).map(move |i| (j, i))) {
                let (top, wood_behind) = topmost(&side, j * n + i, &leaves, &masses, &wood, bark);
                let to = (e * n + j) * wide + a * n + i;
                picture[to * 4..to * 4 + 4].copy_from_slice(&far_texel(top.material, top.card, top.faces.normalize_or(side.to_eye), wood_behind));
                if top.material != 0 {
                    nearness[to] = ((top.depth / side.deep * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
        bytes.extend(picture);
        bytes.extend(nearness);
    }
    bytes
}

/// Whether there is a leaf at (`u`, `v`) of a leaf card, in a picture:
/// the spray the mesh pass draws there (`shoot_soft` and
/// `fir_spray_seen` in leaves.wgsl, written here a second time: what
/// changes there changes here). `pixel`: of the card's width. A twig
/// is left out, and the fine edge of a leaf: under a texel, both.
///
/// (Each card was taken to be half leaves all over, and a texel to be
/// leaves from a half on: one card filled its whole square, where an
/// oak's spray covers 0.22 of it. Bushes and young trees went from
/// sprays to slabs as they became their pictures.)
pub(super) fn on_spray(material: u8, u: f32, v: f32, pixel: f32) -> bool {
    use crate::world::terrain as t;
    let p = glam::Vec2::new(u - 0.5, v);
    // (A leaf `len` long from its stalk's foot, its half width `half` of the way along it.)
    let leaf = |foot: glam::Vec2, way: glam::Vec2, len: f32, half: fn(f32) -> f32| {
        let (d, way) = (p - foot, way.normalize());
        let a = d.dot(way) / len;
        a > 0.0 && a < 1.0 && d.perp_dot(way).abs() < len * half(a)
    };
    let at = glam::Vec2::new;
    let side = |k: u32| if k & 1 == 1 { 1.0 } else { -1.0 };
    let up = glam::Vec2::Y;
    match material {
        // A fern's frond: its outline, half as wide and whole, for its leaflets and the gaps between them.
        t::FERN_LEAVES => p.x.abs() <= 0.21 * (v * 5.0).min(1.0) * (1.0 - v).max(0.0).powf(0.8),
        t::NEEDLES | t::JUNIPER => {
            // (`frond_seen`, its needles closed into a strip.)
            let frond = |q: glam::Vec2, len: f32, from: f32, needle: f32| {
                let along = q.y - q.x.abs() * 1.1;
                let shorter = (1.0 - 0.45 * (along - from) / (len - from)) / (1.0f32 + 1.1 * 1.1).sqrt();
                (q.x.abs() < 0.75 * pixel && q.y > 0.0 && q.y < len) || (along >= from && along <= len && q.x.abs() < (needle * 0.405 * shorter).max(0.75 * pixel))
            };
            frond(p, 0.92, 0.04, 0.085) || (0..4).any(|k| {
                let (q, way) = (p - at(0.0, 0.12 + 0.17 * k as f32), at(side(k) * (0.80 - 0.08 * k as f32), 0.62).normalize());
                frond(at(q.perp_dot(way), q.dot(way)), 0.46 - 0.07 * k as f32, 0.03, 0.07)
            })
        }
        t::BIRCH_LEAVES => {
            let half = |a: f32| 0.44 * (a * 5.0).min(1.0) * (1.0 - a).powf(0.75) * 0.9;
            leaf(at(0.0, 0.84), up, 0.15, half) || (0..6).any(|k| {
                let way = at(side(k) * 0.90, 0.25 + 0.06 * (k % 3) as f32).normalize();
                leaf(at(0.0, 0.06 + k as f32 * 0.13) + way * 0.09, way, 0.27, half)
            })
        }
        t::MAPLE_LEAVES => {
            let half = |a: f32| 0.56 * ((a - 0.12).max(0.0) / 0.15).min(1.0) * (1.0 - a).sqrt() * (0.4 + 0.6 * ((a - 0.3) * 11.0).cos().abs().powf(1.5));
            leaf(at(0.0, 0.62), up, 0.36, half) || (0..6).any(|k| leaf(at(0.0, 0.06 + (k / 2) as f32 * 0.22), at(side(k) * 0.86, 0.5), 0.40, half))
        }
        t::GINKGO_LEAVES => {
            let half = |a: f32| 0.60 * ((a - 0.3).max(0.0) / 0.7).powf(0.8) * ((1.0 - a) / 0.08).min(1.0).sqrt();
            leaf(at(0.0, 0.62), up, 0.30, half) || (0..5).any(|k| leaf(at(0.0, 0.05 + k as f32 * 0.125), at(side(k) * 0.74, 0.67), 0.33, half))
        }
        _ => {
            // An oak's, a bush's, and a cherry's in leaf.
            let half: fn(f32) -> f32 = if material == t::CHERRY_LEAVES { |a| 0.30 * a.powf(0.55) * (1.0 - a).powf(0.8) } else { |a| 0.40 * a.powf(0.7) * (1.0 - a).sqrt() * (0.78 + 0.22 * (a * 25.0).cos()) };
            leaf(at(0.0, 0.62), up, 0.38, half) || (0..5).any(|k| leaf(at(0.0, 0.04 + k as f32 * 0.125), at(side(k) * 0.80, 0.60), 0.42, half))
        }
    }
}

/// A texel of a far picture, as `fs_far` reads it: the material, the
/// leaf card's number (0: not of a card), and the way it faces in two
/// numbers (as an octahedron unfolds), the first in seven bits with
/// whether there is wood behind in the eighth.
fn far_texel(material: u8, card: u8, faces: Vec3, wood_behind: bool) -> [u8; 4] {
    let f = faces / (faces.x.abs() + faces.y.abs() + faces.z.abs());
    let mut flat = glam::Vec2::new(f.x, f.y);
    if f.z < 0.0 {
        flat = glam::Vec2::new((1.0 - f.y.abs()) * f.x.signum(), (1.0 - f.x.abs()) * f.y.signum());
    }
    [material, card, ((flat.x * 0.5 + 0.5) * 127.0).round() as u8 | (wood_behind as u8) << 7, ((flat.y * 0.5 + 0.5) * 255.0).round() as u8]
}
