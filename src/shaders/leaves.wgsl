// Foliage: how much light it lets through, and the leaves on a card.
// (air.wgsl comes before this file.)

// The size of a pixel (cm) between which leaf cards dissolve into the
// mass of foliage behind them, before their leaves are a pixel wide and
// sparkle (Karst's). mesh.wgsl drops the cards, light.wgsl's materials
// give the mass its full colour.
const LEAVES_GO: vec2<f32> = vec2<f32>(4.5, 7.5);

// Foliage is not a wall to a ray toward the sun (as in Karst): the mass
// is the room the leaf cards fill, and the sun gets through it, losing
// part of its light with depth (`through_leaves`), so that the leaves
// drawn inside a mass are lit and the shade under a tree is soft. A ray
// that has come through this much of it (cm) goes no further, and counts
// as one that got through: the light left is the least there is by then
// (`LEAF_LEAST`, even where the foliage is thinnest: `leaf_shade`),
// whatever is behind. (It went on to 30 m and was then stopped: in a
// wood of 100 trees the light pass was 10.6 ms, and is 10.0.)
const LEAVES_DEEP: f32 = 1700.0;
// Foliage is taken as layers of leaves, one every `LEAF_LAYER` cm of it:
// a spray of leaves covers `LEAF_COVER` of a layer and lets through
// `LEAF_LETS` of the light. The share of the sun's light left after `cm`
// of foliage, taken evenly: 0.87 of it every 30 cm, and never less than
// `LEAF_LEAST`. (The light pass draws the layers' leaves: `leaf_shade`
// in light.wgsl.)
const LEAF_LAYER: f32 = 30.0;
const LEAF_COVER: f32 = 0.19;
const LEAF_LETS: f32 = 0.3;
const LEAF_LEAST: f32 = 0.04;
fn through_leaves(cm: f32) -> f32 {
    return max(pow(1.0 - LEAF_COVER * (1.0 - LEAF_LETS), cm / LEAF_LAYER), LEAF_LEAST);
}

// A mass of foliage is lit as the leaves it stands for (`fs` in
// mesh.wgsl), and they face every way, each lit from whichever side
// the light comes from: of the sun's light, what a leaf gets on
// average, and as much of the sky's as they get. Over each species'
// leaf cards, at every height of the sun, 0.45 to 0.54 of the sun and
// 0.67 to 0.73 of the sky (as `sky_on` in air.wgsl has it). (Lit by
// the way it faced, a mass got no sun where it faced away from it, and
// with the sun behind them the crowns past 70 m were dark lumps where
// nearer ones were lit sprays. Of the crowns 56 to 113 m off, drawn by
// the ring of 16 cm as their cards alone or as their mass alone, the
// mean level at 1289 x 721 was 60.6 and 56.1 with the sun behind them,
// and is 64.3 and 66.2; with the sun behind the camera 87.8 and 88.4,
// now 86.1 and 86.4. From above at noon, 82.7 and 84.9, now 82.4 and
// 83.7: there a far crown has lost its lit top and shaded sides, and
// is flatter than its cards, which show the gaps between them. With a
// share of the way it faces kept, 1 + 0.25 or 0.5 times its cosine to
// the sun, it was as far from its cards with the sun behind it, lighter
// than them from the front and from above, and no less flat. The light
// pass at 1920 x 1080, A B B A four times: 6.94 to 7.19 ms for 6.95 to
// 7.38 with the sun ahead, 7.68 to 7.90 for 7.66 to 7.94 from 40 m
// higher, 6.00 to 6.17 for 5.96 to 6.07 with the sun behind. And the
// crowns crawl less: the camera going 1 cm aside a frame, 8.2 and 8.8
// pixels changed by more than 24 levels from one frame to the next from
// 300 m up, for 13.2 and 13.5, and 62.0 and 62.7 from the ground, for
// 74.9 and 79.8.)
const MASS_SUN: f32 = 0.5;
const MASS_SKY: f32 = 0.7;

// Whether what the mesh pass drew at a pixel is a mass of foliage: foliage
// that is not a leaf card. `place`: the place's fourth number (after
// its point, a leaf card's own number: see `Drawn` in mesh.wgsl).
fn is_mass(place: f32, material: u32) -> bool {
    return is_foliage(material) && u32(fract(place) * AXIS_IN_PLACE + 0.5) == 0u;
}

// The leaves on a card, drawn as Karst draws them: mesh.wgsl draws them,
// and light.wgsl their shadows.

// A broadleaf's leaf: half its width at `a`, from 0 at the stalk to 1
// at the tip, in leaf lengths. `kind` (`leaf_kind`): an oak's, narrow at
// the stalk, widest past the middle, lobed; a birch's, a rounded
// triangle with a drawn-out point and a toothed edge (Karst's); a
// ginkgo's, a fan on a long stalk, widest near its end; a
// maple's, in points like a hand; a cherry's, an oval
// with a point.
fn leaf_half(kind: u32, a: f32) -> f32 {
    if (a <= 0.0 || a >= 1.0) {
        return 0.0;
    }
    if (kind == 1u) {
        return 0.44 * min(a * 5.0, 1.0) * pow(1.0 - a, 0.75) * (0.90 + 0.10 * cos(a * 60.0));
    }
    if (kind == 2u) {
        return max(0.012, 0.60 * pow(max(a - 0.3, 0.0) / 0.7, 0.8)) * sqrt(clamp((1.0 - a) / 0.08, 0.0, 1.0));
    }
    if (kind == 3u) {
        // (A maple's: a stalk, then three points a side and one at the end.)
        return max(0.012, 0.56 * min(max(a - 0.12, 0.0) / 0.15, 1.0) * sqrt(1.0 - a) * (0.4 + 0.6 * pow(abs(cos((a - 0.3) * 11.0)), 1.5)));
    }
    if (kind == 4u) {
        // (A cherry's: an oval drawn out to a point, finely toothed.)
        return 0.30 * pow(a, 0.55) * pow(1.0 - a, 0.8) * (0.95 + 0.05 * cos(a * 90.0));
    }
    if (a <= 0.04) {
        return 0.0;
    }
    return 0.40 * pow(a, 0.7) * sqrt(1.0 - a) * (0.78 + 0.22 * cos(a * 25.0));
}

// The relief of a broadleaf's leaf, for the fallen ones (`leaf_carpet` in
// materials.wgsl). From Karst. `q`: the point in the leaf, `q.x` from -1
// at the stalk to 1 at the tip, `q.y` across, in half-lengths (signed).
// `cup`: how much its sides curl up. Gives the midrib and veins (0 to 1,
// for their colour), where across it is (`s`, 0 on the midrib, 1 at the
// edge), and how its normal leans, in its own frame (x along, y across):
// the sides rising from the midrib, and the midrib and the veins standing
// a little proud of the leaf, so that the light catches one flank of each
// and not the other. Veins: as many pairs as the tree's leaf has (an oak's
// six, a birch's eight, a ginkgo's ten), slanting toward the tip, fading
// before the edge. `kind`: whose leaf (`leaf_kind`).
struct LeafRelief {
    tilt: vec2<f32>,
    rib: f32,
    vein: f32,
    s: f32,
}

fn leaf_relief(kind: u32, q: vec2<f32>, cup: f32) -> LeafRelief {
    var o: LeafRelief;
    let a = q.x * 0.5 + 0.5;
    let half = 2.0 * leaf_half(kind, a);
    o.s = clamp(abs(q.y) / max(half, 1e-3), 0.0, 1.0);
    o.rib = 1.0 - smoothstep(0.012, 0.03, abs(q.y) / mix(1.0, 0.3, a));
    let vpos = (a - 0.55 * o.s * half) * select(select(6.0, 8.0, kind == 1u), 10.0, kind == 2u);
    o.vein = smoothstep(0.84, 0.94, abs(fract(vpos) - 0.5) * 2.0) * (1.0 - smoothstep(0.5, 0.95, o.s)) * step(0.06, a);
    var tl = vec2<f32>(0.0, -q.y * cup);                              // a side rises: its normal leans in
    tl.y += sign(q.y) * o.rib * (1.0 - o.rib) * 4.0 * 0.45;
    let vdir = normalize(vec2<f32>(1.0, -1.1 * sign(q.y) * half));    // across a vein, toward the next one
    tl += vdir * select(-1.0, 1.0, fract(vpos) < 0.5) * o.vein * (1.0 - o.vein) * 4.0 * 0.30;
    o.tilt = tl;
    return o;
}

// How much of a strip `half` wide each side covers a place `inside` of
// its edge (negative: outside), seen blurred over `blur` each side: 0 to
// 1. With no blur, 1 inside and 0 outside. (All in the same unit.)
fn strip(inside: f32, half: f32, blur: f32) -> f32 {
    let r = max(blur, 1e-5);
    return clamp((inside + r) / (2.0 * r), 0.0, min(1.0, half / r));
}

// How much a leaf `len` long that points along `dir` covers `d`
// (measured from its stalk), blurred over `blur`.
fn leaf(kind: u32, d: vec2<f32>, dir: vec2<f32>, len: f32, blur: f32) -> f32 {
    let half = len * leaf_half(kind, dot(d, dir) / len);
    return strip(half - abs(d.x * dir.y - d.y * dir.x), half, blur) * f32(half > 0.0);
}

// Which of a spray's leaves `shoot_soft` last found at the place it was
// asked of (0: the twig, or none), for a colour of its own
// (`leaf_own` in mesh.wgsl), and the taking of a leaf into what is
// covered: the one that covers most is the one seen.
var<private> shoot_leaf: u32;

// The kind `shoot_soft` is asked for a cherry's spray that is its flowers still (mesh.wgsl, by the card: `cherry_flowers`).
const CHERRY_IN_FLOWER: u32 = 6u;

fn leaf_over(covered: f32, more: f32, which: u32) -> f32 {
    if (more > covered) {
        shoot_leaf = which;
    }
    return max(covered, more);
}

// A card lies along a twig (the twig runs up its middle): leaves leave
// the twig alternately left and right, angled toward its tip, and one
// grows from the end. A thin line stands for the twig itself.
// How much of `uv` the spray covers, blurred over `blur` of the card's
// width: a card's own leaves with none (`shoot`), their shadow with as
// much as the sun's width makes it (`leaf_shade` in light.wgsl, which
// takes every broadleaf's for an oak's). `kind`: whose (`leaf_kind`).
fn shoot_soft(kind: u32, uv: vec2<f32>, blur: f32) -> f32 {
    shoot_leaf = 0u;
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    if (kind == 1u) {
        // A birch's (Karst's): a thread, with small leaves hanging off it on stalks, left and right, and one at its end.
        var covered = strip(0.007 - abs(p.x), 0.007, blur) * f32(p.y < 0.86);
        for (var k = 0; k < 6; k++) {
            let s = select(-1.0, 1.0, (k & 1) == 1);
            let dir = normalize(vec2<f32>(s * 0.90, 0.25 + 0.06 * f32(k % 3)));
            let stalk = vec2<f32>(0.0, 0.06 + f32(k) * 0.13);
            let d = p - stalk;
            let along = dot(d, dir);
            covered = max(covered, strip(0.006 - abs(d.x * dir.y - d.y * dir.x), 0.006, blur) * f32(along > 0.0 && along < 0.09));
            covered = leaf_over(covered, leaf(1u, d - dir * 0.09, dir, 0.27, blur), u32(k) + 2u);
        }
        return leaf_over(covered, leaf(1u, p - vec2<f32>(0.0, 0.84), vec2<f32>(0.0, 1.0), 0.15, blur), 1u);
    }
    if (kind == 5u) {
        // A fern's frond: a rib the card's length, and leaflets close
        // along both its sides, slanting toward the tip, longest a fifth
        // of the way up and shorter to nothing at the end.
        let reach = 0.42 * min(uv.y * 5.0, 1.0) * pow(max(1.0 - uv.y, 0.0), 0.8);
        let side = abs(p.x);
        let row = abs(fract((uv.y - side * 0.6) * 14.0) - 0.5);
        let half = 0.32 * (1.0 - side / max(reach, 1e-3)) / 14.0;
        // (Which leaflet: its row up the rib, and its side.)
        shoot_leaf = 2u + u32(floor((uv.y - side * 0.6) * 14.0) + 8.0) * 2u + u32(p.x > 0.0);
        let leaflets = strip(min(reach - side, half - row / 14.0), max(half, 1e-4), blur);
        return max(leaflets, strip(0.008 - side, 0.008, blur)) * f32(uv.y > 0.0 && uv.y < 1.0);
    }
    if (kind == CHERRY_IN_FLOWER) {
        // A cherry in flower: flowers of five petals in twos and threes along the bare twig.
        var covered = strip(0.008 - abs(p.x), 0.008, blur) * f32(p.y < 0.9);
        for (var k = 0; k < 9; k++) {
            let middle = vec2<f32>(0.20 * sin(f32(k) * 2.4), 0.08 + f32(k) * 0.1);
            let d = p - middle;
            let reach = 0.105 * (0.62 + 0.38 * abs(cos(2.5 * atan2(d.y, d.x) + f32(k))));
            covered = leaf_over(covered, strip(reach - length(d), reach, blur), u32(k) + 2u);
        }
        return covered;
    }
    if (kind == 3u) {
        // A maple's: small leaves in pairs, face to face along a thin twig, and one at its end.
        var covered = strip(0.006 - abs(p.x), 0.006, blur) * f32(p.y < 0.7);
        for (var k = 0; k < 6; k++) {
            let s = select(-1.0, 1.0, (k & 1) == 1);
            covered = leaf_over(covered, leaf(3u, p - vec2<f32>(0.0, 0.06 + f32(k / 2) * 0.22), normalize(vec2<f32>(s * 0.86, 0.5)), 0.40, blur), u32(k) + 2u);
        }
        return leaf_over(covered, leaf(3u, p - vec2<f32>(0.0, 0.62), vec2<f32>(0.0, 1.0), 0.36, blur), 1u);
    }
    // An oak's (Karst's) and, as an oak's, a cherry's in leaf; and a ginkgo's of its own leaves: fans that stand out from the twig on their stalks.
    let ginkgo = kind == 2u;
    var covered = strip(0.010 - abs(p.x), 0.010, blur) * f32(p.y < 0.66);
    for (var k = 0; k < 5; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let foot = vec2<f32>(0.0, select(0.04, 0.05, ginkgo) + f32(k) * 0.125);
        covered = leaf_over(covered, leaf(kind, p - foot, normalize(select(vec2<f32>(s * 0.80, 0.60), vec2<f32>(s * 0.74, 0.67), ginkgo)), select(0.42, 0.33, ginkgo), blur), u32(k) + 2u);
    }
    return leaf_over(covered, leaf(kind, p - vec2<f32>(0.0, 0.62), vec2<f32>(0.0, 1.0), select(0.38, 0.30, ginkgo), blur), 1u);
}

// The relief of a cherry's flowers on their card (`shoot_soft`'s, the
// same nine): how the surface leans at `uv`, along the card's width and
// its length. Each petal is cupped, rising from the flower's middle to
// its rim and from its own middle line to its two edges, and the
// middle of the flower is a pit: lit, a flower has a bright side and a
// dull one, creases between its petals and a dark eye.
fn cherry_flower_tilt(uv: vec2<f32>) -> vec2<f32> {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    var best = -1.0;
    var tilt = vec2<f32>(0.0);
    for (var k = 0; k < 9; k++) {
        let d = p - vec2<f32>(0.20 * sin(f32(k) * 2.4), 0.08 + f32(k) * 0.1);
        let turn = 2.5 * atan2(d.y, d.x) + f32(k);
        let reach = 0.105 * (0.62 + 0.38 * abs(cos(turn)));
        let far = length(d);
        if (reach - far > best) {
            best = reach - far;
            let out = d / max(far, 1e-4);
            let r = far / 0.105;
            // (Inward as it rises to the rim; inward hard round the pit; and across the petal, toward its middle line.)
            tilt = -out * (0.7 * r - 1.6 * (1.0 - smoothstep(0.08, 0.26, r))) + vec2<f32>(-out.y, out.x) * sin(2.0 * turn) * 0.55 * smoothstep(0.15, 0.5, r);
        }
    }
    return tilt * f32(best > 0.0);
}

fn shoot(kind: u32, uv: vec2<f32>) -> bool {
    return shoot_soft(kind, uv, 0.0) > 0.5;
}

// The share of a needle's reach that needles cover, seen blurred: 0.46
// of each gap, 0.88 of the needles there, and what the blur of the band's
// own edge takes (with 0.405 a fir spray covered 0.054 of its square at
// a blur of 0.02, for 0.076 sharp).
const BAND: f32 = 0.57;
// A conifer twig `len` long up the middle of `p`, with needles `needle`
// long from `y_from` up, both sides, slanting toward its tip (`slope` =
// rise per unit sideways), one every `gap`. Blurred over `blur`: past
// the gap between two needles they are one band, as dark as the share
// of it they cover.
fn frond(p: vec2<f32>, len: f32, y_from: f32, needle: f32, slope: f32, gap: f32, blur: f32) -> f32 {
    let twig = strip(0.009 - abs(p.x), 0.009, blur) * f32(p.y > 0.0 && p.y < len);
    let y0 = p.y - abs(p.x) * slope;   // where on the twig this needle starts
    if (y0 < y_from || y0 > len) {
        return twig;
    }
    // No two needles alike: each has its own length, and a few are missing.
    let n = floor(y0 / gap + 0.5 * step(0.0, p.x));
    let own = fract(sin(n * 12.9898 + 4.1 * step(0.0, p.x)) * 43758.5453);
    let shorter = (1.0 - 0.45 * (y0 - y_from) / (len - y_from)) / sqrt(1.0 + slope * slope);
    let reach = needle * (0.62 + 0.38 * own) * shorter;
    let each = f32(own >= 0.12 && abs(p.x) < reach && fract(y0 / gap + 0.5 * step(0.0, p.x)) < 0.46);
    let band = BAND * strip(needle * 0.81 * shorter - abs(p.x), needle * 0.81 * shorter, blur);
    return max(twig, mix(each, band, smoothstep(0.3 * gap, gap, blur)));
}

// A fir spray: a flat frond of short needles, with four side fronds of unequal length.
fn fir_spray_soft(uv: vec2<f32>, blur: f32) -> f32 {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    var covered = frond(p, 0.92, 0.04, 0.085, 1.1, 0.021, blur);
    for (var k = 0; k < 4; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let q = p - vec2<f32>(0.0, 0.12 + 0.17 * f32(k));
        let dir = normalize(vec2<f32>(s * (0.80 - 0.08 * f32(k)), 0.62));
        covered = max(covered, frond(vec2<f32>(q.x * dir.y - q.y * dir.x, dot(q, dir)), 0.46 - 0.07 * f32(k), 0.03, 0.07, 1.1, 0.021, blur));
    }
    return covered;
}

// A frond as it is drawn, where a pixel is `pixel` of the card across:
// nothing of it thinner than a pixel and a half (as a ring's wood is
// never thinner than its cells: `Skeleton::wood`). Its needles are
// drawn one by one only where each is two pixels wide and more, within
// a metre of the eye; from there to 2 m they widen until they close,
// and the frond is the strip they fill, narrower, so that it covers
// what they did; further off the strip is kept as wide as that.
// (A needle is 0.36 cm wide and 0.8 cm from the next: from 2 m on a
// pixel was on one or between two as it fell, and each frame falls a
// part of a pixel aside of the last: a fir flickered, standing or
// walking, most under snow, white on dark.)
// By a snowy fir 5 m off, standing, pixels that change by more than 4
// levels from one frame to the next of one run (three pairs): 479 to
// 3 517 for 3 804 to 7 900; by more than 8: 54 to 599 for 391 to
// 1 432. Closed from 2.3 m to 7 m, as it first was: 1 964 to 2 908 and
// 279 to 307; and with the camera 2 mm on, one frame each, 30 526
// pixels off by more than 24 for 17 235 closed by 2 m.
// A fir is fuller for it from 13 m on, and its fronds are strips from
// 2 m. With the strip a pixel wide at the least it flickered more and
// was as full; with no least width it was as it had been to look at,
// and flickered as much standing. Needles 1.3 cm apart for 0.8: no
// better.
// (Half a strip's least width, in pixels.)
const THIN: f32 = 0.75;
fn frond_seen(p: vec2<f32>, len: f32, y_from: f32, needle: f32, slope: f32, gap: f32, pixel: f32) -> bool {
    if (abs(p.x) < max(0.009, THIN * pixel) && p.y > 0.0 && p.y < len) {
        return true;
    }
    let y0 = p.y - abs(p.x) * slope;
    if (y0 < y_from || y0 > len) {
        return false;
    }
    let closed = smoothstep(0.1 * gap, 0.25 * gap, pixel);
    let n = floor(y0 / gap + 0.5 * step(0.0, p.x));
    let own = fract(sin(n * 12.9898 + 4.1 * step(0.0, p.x)) * 43758.5453);
    let shorter = (1.0 - 0.45 * (y0 - y_from) / (len - y_from)) / sqrt(1.0 + slope * slope);
    // (Each needle its own length, to the mean of them; all there, the strip half as wide.)
    let reach = needle * mix(0.62 + 0.38 * own, 0.81, closed) * shorter * mix(1.0, 0.5, closed);
    return own >= 0.12 * (1.0 - closed) && abs(p.x) < max(reach, THIN * pixel) && fract(y0 / gap + 0.5 * step(0.0, p.x)) < mix(0.46, 1.0, closed);
}

// A fir spray as the mesh pass draws it (`frond_seen`).
fn fir_spray_seen(uv: vec2<f32>, pixel: f32) -> bool {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    if (frond_seen(p, 0.92, 0.04, 0.085, 1.1, 0.021, pixel)) {
        return true;
    }
    for (var k = 0; k < 4; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let q = p - vec2<f32>(0.0, 0.12 + 0.17 * f32(k));
        let dir = normalize(vec2<f32>(s * (0.80 - 0.08 * f32(k)), 0.62));
        if (frond_seen(vec2<f32>(q.x * dir.y - q.y * dir.x, dot(q, dir)), 0.46 - 0.07 * f32(k), 0.03, 0.07, 1.1, 0.021, pixel)) {
            return true;
        }
    }
    return false;
}
