// What the land looks like finer than its cells: the colour of each ground
// from where it is in the world, small relief that tilts the normal, and
// detail read from three small textures (detail_textures.rs). From Karst's
// materials.wgsl and composite.wgsl. Nothing here is traced or stored: it
// is worked out for the pixel from the place the mesh pass drew.
// (rays.wgsl comes before this file, light.wgsl after.)
//
// A place is given as `base`, whole cm in the world, and `local`, cm from
// there: the two together are exact however far from the world's origin.
//
// Not yet of Karst's: the blades of grass, the flowers, the
// wet shore, the sun's highlight (and with it how polished a ground is).

@group(1) @binding(2) var rock_detail: texture_3d<f32>;
@group(1) @binding(3) var grain_detail: texture_3d<f32>;
@group(1) @binding(4) var detail_sampler: sampler;
@group(1) @binding(7) var fibre_detail: texture_3d<f32>;

fn pmod(a: i32, m: i32) -> i32 {
    return ((a % m) + m) % m;
}

fn hash_cell(c: vec3<i32>) -> u32 {
    return pcg(bitcast<u32>(c.x) ^ pcg(bitcast<u32>(c.y) ^ pcg(bitcast<u32>(c.z))));
}

// ------------------------------------------------- the fallen leaves ---
// This year's fallen leaves, one by one: each lying flat at its own
// angle, with a midrib and a darker rim, over and under its neighbours,
// and in the shadow of those above it. From Karst, whole, but for two
// things: a leaf is of the trees overhead (`carpet_spot`), a ginkgo's
// yellow, and a leaf's edge is as soft as a
// pixel is wide there (it was cut: in or out).
//
// The tilt of the leaf `leaf_carpet` found, if it found one: how much its
// normal leans toward world x and z. Each leaf leans its own way and its
// sides curl up, so that the sun lights each a little differently.
var<private> leaf_tilt: vec2<f32>;

// One leaf of the carpet: where it lies, how it is turned, how high it
// lies above what is under it (1 to 5 cm: some flat, some curled up on
// others), and which is on top.
struct CarpetLeaf {
    centre: vec2<f32>,
    a: f32,
    len: f32,      // half its length (from the stalk to the tip, halved)
    wid: f32,      // scale across (the outline itself is the tree's)
    lift: f32,
    rank: f32,
    h: u32,
    h2: u32,
    lot: f32,
    kind: u32,     // whose leaf: 0 an oak's, 1 a birch's, 2 a ginkgo's, 3 a maple's (`leaf_kind`)
}

// What is asked of every leaf of the squares round a place before any
// is looked at closely: whether it lies there at all, which is on top,
// and whether it could reach the place.
struct CarpetSpot {
    centre: vec2<f32>,
    lot: f32,
    len: f32,
    rank: f32,
    h: u32,
    h2: u32,
    kind: u32,
}

// (The part of a leaf's hash that is the same for the nine squares: which of a square's three leaves it is.)
fn carpet_layer(k: i32) -> u32 {
    return pcg(u32(k / 9) + 0x1eafu);
}

fn carpet_spot(cell: vec2<i32>, k: i32, layer: u32, kinds: vec3<f32>) -> CarpetSpot {
    let d = vec2<i32>(k % 3, (k / 3) % 3) - 1;
    let c = cell + d;
    let h = pcg(bitcast<u32>(c.x) ^ pcg(bitcast<u32>(c.y) ^ layer));
    // (The second hash only for a leaf that lies there.)
    let h2 = pcg(h);
    var s: CarpetSpot;
    s.h = h;
    s.h2 = h2;
    s.lot = f32(h & 1023u) / 1023.0;
    s.centre = vec2<f32>(d) + vec2<f32>(f32((h >> 10u) & 255u), f32((h >> 18u) & 255u)) / 255.0;
    // Whose leaf (Karst's rule): seven in ten are of the trees overhead,
    // by the share of each kind in the crowns there (`kinds`: a birch's
    // and a ginkgo's, from the map of the crowns; the rest an oak's),
    // and the others of any of the three, blown in. (Two more numbers
    // out of `h2`, by a multiplication each: not another hash for
    // every leaf asked.)
    let lot = f32((h2 * 0x9E3779B1u) >> 24u) / 256.0;
    s.kind = select(select(select(0u, 3u, lot < kinds.x + kinds.y + kinds.z), 2u, lot < kinds.x + kinds.y), 1u, lot < kinds.x);
    if (((h2 * 0x85EBCA77u) >> 24u) >= 179u) {
        s.kind = u32(lot * LEAF_KINDS);
    }
    // The size the trees draw them (`shoot_soft` in leaves.wgsl, on
    // cards of 46 cm; Karst's): an oak's 15 to 23 cm long, a birch's 10
    // to 15, a ginkgo's 9 to 13, a maple's 7 to 11 (`LEAF_LONG`). In 16 cm
    // squares, halved.
    let size = 0.8 + 0.4 * f32((h2 >> 8u) & 255u) / 255.0;
    s.len = LEAF_LONG[s.kind] * size / 32.0;
    s.rank = f32(h2 >> 20u);
    return s;
}

fn carpet_leaf(s: CarpetSpot) -> CarpetLeaf {
    let h3 = pcg(s.h2);
    var l: CarpetLeaf;
    l.h = s.h;
    l.h2 = s.h2;
    l.lot = s.lot;
    l.kind = s.kind;
    l.centre = s.centre;
    l.a = f32(s.h2 & 255u) / 255.0 * 6.2832;
    l.len = s.len;
    l.wid = l.len * (0.85 + 0.30 * f32((s.h2 >> 16u) & 15u) / 15.0);
    l.rank = s.rank;
    l.lift = (1.0 + 4.0 * f32(h3 & 255u) / 255.0) / 16.0;         // in 16 cm squares
    return l;
}

// Can a leaf's outline (`leaf_rim`) be under `rim` at `r` from its
// middle? Not further than this: along it the outline is the square of
// the way, and across it never more than 0.354 of a half-length a side
// (`leaf_half` at its widest, twice; a birch's 0.739, a ginkgo's 1.09, a
// maple's 0.939), the widest leaf 1.15 times that: squared, `LEAF_ACROSS`.
// Most of the 27 leaves asked are further, and their outline, a power,
// a root and a cosine each, was worked out to find them outside it.
// How many kinds of leaf lie on the ground (`leaf_kind`: the oak's, the
// birch's, the ginkgo's, the maple's), how long each is (cm) and how
// far across it can reach (see `leaf_reaches`).
const LEAF_KINDS: f32 = 4.0;
const LEAF_LONG: array<f32, 4> = array<f32, 4>(19.3, 12.4, 11.0, 9.0);
const LEAF_ACROSS: array<f32, 4> = array<f32, 4>(0.166, 0.722, 1.57, 1.17);

fn leaf_reaches(s: CarpetSpot, r: vec2<f32>, rim: f32) -> bool {
    return dot(r, r) < s.len * s.len * (rim + LEAF_ACROSS[s.kind] * rim * rim);
}

// Where `p` lies in the leaf: its own frame, scaled to the leaf's size.
fn in_leaf(l: CarpetLeaf, p: vec2<f32>) -> vec2<f32> {
    let r = p - l.centre;
    return vec2<f32>(r.x * cos(l.a) + r.y * sin(l.a), r.y * cos(l.a) - r.x * sin(l.a)) / vec2<f32>(l.len, l.wid);
}

// Its outline, the trees' own (`leaf_half` in leaves.wgsl): below 1 inside,
// growing outward. `q.x` from -1 at the stalk to 1 at the tip; `q.y` across,
// in half-lengths.
fn leaf_rim(q: vec2<f32>, kind: u32) -> f32 {
    return max(q.x * q.x, abs(q.y) / max(2.0 * leaf_half(kind, q.x * 0.5 + 0.5), 1e-3));
}

// `w` + `fr`: world position on the ground plane, cm (whole part and
// rest); `density`: how thickly they lie (0 to 1); `pixel`: how wide a
// pixel is there (cm). Returns the leaf's colour and how much of the
// pixel it covers; nothing between leaves.
fn leaf_carpet(w: vec2<i32>, fr: vec2<f32>, density_in: f32, pixel: f32, kinds: vec3<f32>) -> vec4<f32> {
    // (More than the cover says: at that, the ground showed through too much.)
    let density = min(density_in * 1.8, 1.0);
    let m = globals.clock.y;
    let age = select(0.0, smoothstep(0.0, 2.0, m), m < 6.0);
    // 16 cm squares, up to three leaves in each: the largest leaves reach no
    // further than the squares round this one, all of which are looked at.
    // (With 8 cm squares, leaves the size of the trees' were cut off at the
    // edge of the third.)
    let cell = w >> vec2<u32>(4u);
    let p = (vec2<f32>(w & vec2<i32>(15)) + fr) / 16.0;              // place in the square
    leaf_tilt = vec2<f32>(0.0);
    // (A pixel, in the measure of the outline: of a leaf's half width, some 4 cm.)
    let soft = clamp(pixel / 8.0, 0.01, 0.45);
    // The leaf on top here, if any.
    var best = -1.0;
    var top: CarpetLeaf;
    var top_q = vec2<f32>(0.0);
    var top_rim = 0.0;
    var layer = 0u;
    for (var k = 0; k < 27; k++) {
        if (k % 9 == 0) {
            layer = carpet_layer(k);
        }
        let spot = carpet_spot(cell, k, layer, kinds);
        if (spot.lot >= density || spot.rank <= best || !leaf_reaches(spot, p - spot.centre, 1.0 + soft)) {
            continue;
        }
        let l = carpet_leaf(spot);
        let q = in_leaf(l, p);
        let rim = leaf_rim(q, l.kind);
        if (rim < 1.0 + soft && l.rank > best) {
            best = l.rank;
            top = l;
            top_q = q;
            top_rim = rim;
        }
    }
    // On a leaf, the shadows of the leaves above it: a leaf lying higher
    // casts it further from itself, away from the sun, and further the lower
    // the sun. (Before, one shadow of one size beside each leaf, the same way
    // round whatever the sun: the leaves looked painted on.) None on the
    // ground: grey on the stone round each leaf, it looked like a stain.
    if (best < 0.0) {
        return vec4<f32>(1.0, 1.0, 1.0, 0.0);
    }
    let sun = globals.sun.xyz;
    let toward = sun.xz / max(sun.y, 0.25);                          // shadow offset per unit of height
    let base_lift = top.lift;
    var shade = 1.0;
    for (var k = 0; k < 27; k++) {
        if (k % 9 == 0) {
            layer = carpet_layer(k);
        }
        let spot = carpet_spot(cell, k, layer, kinds);
        if (spot.lot >= density || spot.rank <= best) {
            continue;
        }
        let l = carpet_leaf(spot);
        let from_it = p + toward * (l.lift - base_lift + 0.01);
        // (Its shade ends where its outline is at 1.15.)
        if (!leaf_reaches(spot, from_it - l.centre, 1.15)) {
            continue;
        }
        let q = in_leaf(l, from_it);
        shade = min(shade, mix(0.48, 1.0, smoothstep(0.8, 1.15, leaf_rim(q, l.kind))));
    }
    let l = top;
    let q = top_q;
    let h = l.h;
    let h2 = l.h2;
    let h4 = pcg(h2 ^ 0x5eedu);
    var leaf = vec3<f32>(0.72, 0.52, 0.06);
    let pick = (h >> 26u) & 7u;
    if (pick == 1u || pick == 2u) { leaf = vec3<f32>(0.68, 0.33, 0.05); } else if (pick == 3u) { leaf = vec3<f32>(0.55, 0.13, 0.05); } else if (pick >= 4u && pick <= 5u) { leaf = vec3<f32>(0.46, 0.25, 0.07); } else if (pick == 6u) { leaf = vec3<f32>(0.62, 0.44, 0.10); }
    // And some of other colours: deep orange, wine red.
    let more = (h4 >> 24u) & 15u;
    if (more == 1u) { leaf = vec3<f32>(0.75, 0.30, 0.03); } else if (more == 2u) { leaf = vec3<f32>(0.42, 0.08, 0.07); }
    if (l.kind == 2u) {
        // (A ginkgo's are all of one clear yellow: the ground under one is a yellow disc.)
        leaf = mix(vec3<f32>(0.86, 0.68, 0.05), vec3<f32>(0.78, 0.56, 0.04), f32((h >> 26u) & 7u) / 7.0);
    } else if (l.kind == 3u) {
        // (A maple's: scarlet to orange-red.)
        leaf = mix(vec3<f32>(0.70, 0.07, 0.04), vec3<f32>(0.78, 0.22, 0.03), f32((h >> 26u) & 7u) / 7.0);
    }
    leaf = mix(leaf, vec3<f32>(0.24, 0.135, 0.065), min(age * (0.75 + 0.25 * f32((h2 >> 4u) & 15u) / 15.0), 1.0));
    // Its detail (`leaf_relief` in leaves.wgsl).
    // (Before, three vein lines to a leaf whatever its size: the leaves
    // looked drawn in less detail once they were the trees' size.)
    let a = q.x * 0.5 + 0.5;
    let cup = 0.30 + 0.70 * f32((h4 >> 16u) & 255u) / 255.0;
    let lr = leaf_relief(l.kind, q, cup);
    let s = lr.s;
    let rib = lr.rib;
    let vein = lr.vein;
    // Darker and browner toward its edge, which dries first; lighter at the
    // stalk; and blotched, each leaf its own way.
    let edge = smoothstep(0.55, 1.0, s) * (0.5 + 0.5 * f32((h4 >> 20u) & 15u) / 15.0);
    let blot = 0.5 + 0.5 * sin(q.x * (5.0 + f32(h & 7u)) + f32((h2 >> 24u) & 255u)) * sin(q.y * (7.0 + f32((h >> 3u) & 7u)) + f32(h4 & 255u));
    var col = leaf * (0.80 + 0.30 * f32((h2 >> 12u) & 15u) / 15.0);
    col *= 1.0 + 0.12 * (1.0 - a) - 0.14 * blot * f32((h4 >> 12u) & 3u) / 3.0;
    col = mix(col, col * vec3<f32>(0.55, 0.42, 0.30), edge * 0.6);
    col *= (1.0 + 0.25 * rib + 0.13 * vein * (1.0 - rib)) * (1.0 - 0.30 * smoothstep(0.85, 1.0, max(s, q.x * q.x)));
    // Its tilt: the relief, and the whole leaf leaning its own way (up to
    // 0.35) and bending along its length, ends up or ends down; in the
    // leaf's frame, turned to the world's.
    let lean = (vec2<f32>(f32(h4 & 255u), f32((h4 >> 8u) & 255u)) / 255.0 - 0.5) * 0.7;
    let bend = (f32((pcg(l.h2) >> 24u) & 255u) / 255.0 - 0.5) * 0.9;
    let tl = lr.tilt + vec2<f32>(-q.x * bend, 0.0);
    leaf_tilt = lean + vec2<f32>(tl.x * cos(l.a) - tl.y * sin(l.a), tl.x * sin(l.a) + tl.y * cos(l.a));
    return vec4<f32>(col * shade, 1.0 - smoothstep(1.0 - soft, 1.0 + soft, top_rim));
}

// The carpet's colour where single leaves are not seen.
// (`kinds`: as `leaf_carpet`'s. Yellow by as much as the leaves there are a ginkgo's, red a maple's: seven in ten of the share of each.)
fn leaf_carpet_mean(kinds: vec3<f32>) -> vec3<f32> {
    let m = globals.clock.y;
    return mix(mix(mix(vec3<f32>(0.60, 0.34, 0.06), vec3<f32>(0.80, 0.61, 0.045), 0.7 * kinds.y), vec3<f32>(0.73, 0.14, 0.035), 0.7 * kinds.z), vec3<f32>(0.24, 0.135, 0.065), select(0.0, smoothstep(0.0, 2.0, m), m < 6.0) * 0.85);
}

// Smooth noise, 0 to 1, with features `scale` cm wide along each axis:
// stretched where they differ (beds of rock, streaks down a cliff).
fn vnoise3(base: vec3<i32>, local: vec3<f32>, scale: vec3<i32>) -> f32 {
    // The whole features in `base` and what is left over, 0 to scale - 1.
    // (The division rounds toward zero; below zero that is one feature too many.)
    let toward_zero = base / scale;
    let below = base - toward_zero * scale < vec3<i32>(0);
    let whole = toward_zero - vec3<i32>(below);
    let rest = base - whole * scale;
    let q = (vec3<f32>(rest) + local) / vec3<f32>(scale);
    let fl = floor(q);
    let f = q - fl;
    let u = f * f * (3.0 - 2.0 * f);
    let c = whole + vec3<i32>(fl);
    var acc = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let d = vec3<i32>(i32(k & 1u), i32((k >> 1u) & 1u), i32((k >> 2u) & 1u));
        let w = mix(vec3<f32>(1.0) - u, u, vec3<f32>(d));
        acc += w.x * w.y * w.z * f32(hash_cell(c + d) & 1023u) / 1023.0;
    }
    return acc;
}

fn vnoise(base: vec3<i32>, local: vec3<f32>, scale: i32) -> f32 {
    return vnoise3(base, local, vec3<i32>(scale));
}

// ---------------------------------------- a generated world's rocks ---
// The varieties of rock and what climates leave on them: rocks.rs, whose numbers these are.
// (`ROCK_TONES`, whose w is the pattern; `ROCK_OTHERS`; and `ROCK_SKINS`: varnish, streaks, lichens and moss.)
const GRAINS: u32 = 0u;
const LAVA: u32 = 1u;
const BEDS: u32 = 2u;
const LAYERS: u32 = 3u;
const LEAFY: u32 = 4u;
const SOFT: u32 = 5u;
const BANDS: u32 = 6u;
const PEBBLES: u32 = 7u;
const VEINS: u32 = 8u;
const DENSE: u32 = 9u;
// Of the rock at the place that is being drawn: its pattern, its colour, that of its beds or veins, and its skin (those of the kinds round it, one passing into the next).
var<private> rock_kind: u32 = 2u;
var<private> rock_tone: vec3<f32> = LIMESTONE;
var<private> rock_other: vec3<f32> = LIMESTONE;
var<private> rock_skin: vec4<f32> = vec4<f32>(0.0);

fn find_rock(place: BiomePlace) {
    let last = vec2<i32>(textureDimensions(biome_map).xy) - 1;
    let f = place.into;
    let across = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    rock_tone = vec3<f32>(0.0);
    rock_other = vec3<f32>(0.0);
    rock_skin = vec4<f32>(0.0);
    for (var k = 0; k < 9; k++) {
        let step = vec2<i32>(k % 3, k / 3);
        let byte = textureLoad(biome_map, clamp(place.cell + step - 1, vec2<i32>(0), last), 2, 0).r;
        let look = min(byte & 31u, LOOK_COUNT - 1u);
        let much = across[step.x].x * across[step.y].y;
        rock_tone += much * ROCK_TONES[look].rgb;
        rock_other += much * ROCK_OTHERS[look].rgb;
        rock_skin += much * ROCK_SKINS[min(byte >> 5u, CLIMATE_COUNT - 1u)];
        if (k == 4) {
            rock_kind = u32(ROCK_TONES[look].w);
        }
    }
}

// Does it lie in beds?
fn bedded(kind: u32) -> bool {
    return kind == BEDS || kind == LAYERS || kind == SOFT;
}

// What air and water leave on rock, by the climate: streaks down a wall, patches where pieces fell, the dark varnish of deserts, lichens.
fn weathered(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32) -> vec3<f32> {
    let wall = 1.0 - smoothstep(0.3, 0.62, abs(n.y));
    // (The narrower ones go before they are as narrow as a pixel.)
    let wide = clamp(1.6 - far / 300000.0, 0.0, 1.0);
    if (wide <= 0.0) {
        return vec3<f32>(1.0);
    }
    let narrow = clamp(1.6 - far / 60000.0, 0.0, 1.0);
    var c = vec3<f32>(1.0);
    var broad = 0.0;
    var patches = 0.0;
    var fine = 0.0;
    if (wall > 0.0 || rock_skin.x > 0.0) {
        broad = vnoise3(base, local, vec3<i32>(7300, 9100, 7300));
        patches = 0.6 * broad + 0.4 * vnoise3(base, local, vec3<i32>(2100, 3300, 2100));
        if (narrow > 0.0) {
            fine = (vnoise3(base, local, vec3<i32>(500, 700, 500)) - 0.5) * narrow;
        }
    }
    let fallen = smoothstep(0.50, 0.80, patches + 0.18 * fine) * wall;
    if (wall > 0.0) {
        // (Fresh rock is brighter, and a little rusty.)
        c = mix(c, vec3<f32>(1.22, 1.08, 0.86), fallen * wide);
        // (Where least has fallen.)
        let where_wet = smoothstep(0.55, 0.30, broad);
        var run = smoothstep(0.50, 0.78, vnoise3(base, local, vec3<i32>(1100, 21000, 1100)));
        if (narrow > 0.0) {
            run += narrow * smoothstep(0.52, 0.80, vnoise3(base, local, vec3<i32>(240, 9000, 240)));
        }
        let streak = rock_skin.y * wide * wall * (0.18 + 0.44 * where_wet) * min(run, 1.3) * (1.0 - 0.7 * fallen);
        c *= 1.0 - streak * vec3<f32>(1.0, 0.97, 0.95);
    }
    // Varnish: a skin of iron and manganese, on what has not fallen for thousands of years.
    if (rock_skin.x > 0.0) {
        let old = smoothstep(0.62, 0.36, patches + 0.25 * fine) * (0.4 + 0.6 * wall);
        c *= mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.49, 0.42), old * rock_skin.x * wide * 0.8);
    }
    // Lichens: grey-black crusts, and here and there yellow-green ones.
    let near = clamp(1.6 - far / 20000.0, 0.0, 1.0);
    if (rock_skin.z > 0.0 && near > 0.0) {
        // (Two widths: one alone left round spots an even way apart.)
        let crust = smoothstep(0.42, 0.85, 0.55 * vnoise(base, local, 330) + 0.45 * vnoise(base, local, 77));
        c *= 1.0 - 0.30 * crust * rock_skin.z * near;
        let close = clamp(1.6 - far / 4000.0, 0.0, 1.0);
        if (close > 0.0) {
            let there = smoothstep(0.45, 0.6, vnoise(base, local, 700));
            if (there > 0.0) {
                let map = there * smoothstep(0.66, 0.72, vnoise(base, local, 23) * 0.7 + vnoise(base, local, 7) * 0.3);
                c = mix(c, vec3<f32>(1.05, 1.12, 0.50), 0.75 * map * rock_skin.z * close);
            }
        }
    }
    return c;
}

// The look of a face of the rock `find_rock` found. `far`: from the eye (cm).
fn rock_face(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32) -> vec3<f32> {
    // (What is some cm wide goes before a pixel covers a third of it: it crawled as one walked.)
    let near = clamp(1.5 - far / 700.0, 0.0, 1.0);
    let nearest = clamp(1.5 - far / 300.0, 0.0, 1.0);
    let middle = clamp(1.5 - far / 6000.0, 0.0, 1.0);
    let steep = 1.0 - smoothstep(0.6, 0.95, abs(n.y));
    let skin = weathered(base, local, n, far);
    var c = rock_tone;
    if (bedded(rock_kind)) {
        // Beds some metres thick, to be seen from the other side of a valley: some are of the other colour.
        let wide = clamp(1.6 - far / 150000.0, 0.0, 1.0);
        if (wide > 0.0) {
            let shown = smoothstep(0.25, 0.7, vnoise3(base, local, vec3<i32>(7000, 2600, 7000)));
            let thick = vnoise3(base, local, vec3<i32>(26000, 1500, 26000));
            c = mix(c, rock_other, wide * (0.35 + 0.5 * shown) * smoothstep(0.54, 0.62, thick));
            let band = (vnoise3(base, local, vec3<i32>(9000, 420, 9000)) - 0.5) * shown + 0.6 * (vnoise3(base, local, vec3<i32>(4000, 130, 4000)) - 0.5) * clamp(1.6 - far / 45000.0, 0.0, 1.0);
            c *= 1.0 + 0.7 * band * wide * (0.35 + 0.65 * steep) * select(1.0, 0.6, rock_kind == SOFT);
        }
        if (middle > 0.0) {
            if (rock_kind == BEDS) {
                c *= mix(vec3<f32>(1.0), limestone(base, local, n, middle) / LIMESTONE, middle);
            } else if (rock_kind == LAYERS) {
                // Sandstone: thin layers, in each bed leaning another way.
                let bed = vnoise3(base, local, vec3<i32>(700, 60, 700));
                // (Whole layers in what is left out of `base`, or each ring had its own.)
                let lie = f32(pmod(base.y, 4000)) + local.y + (bed - 0.5) * 70.0 + 0.25 * f32(pmod(base.x, 4000)) + 0.25 * local.x;
                let layer = abs(fract(lie / 5.0) - 0.5) * 2.0;
                c *= 1.0 + (0.20 * (layer - 0.5) * near + 0.25 * (bed - 0.5) * middle) * (0.3 + 0.7 * steep);
                c = mix(c, 0.7 * rock_other + 0.3 * c, smoothstep(0.55, 0.8, bed) * 0.55 * middle);
            }
        }
        return c * skin;
    }
    let wide = clamp(1.6 - far / 150000.0, 0.0, 1.0);
    if (rock_kind == BANDS && wide > 0.0) {
        // Gneiss: bands that wind, wide ones to be seen from far and thin ones between them.
        // (They lean, by the whole of the place: `base` is each ring's own, and by it alone each ring had other bands.)
        let lie = base + vec3<i32>(0, base.x / 5 + base.z / 7, 0);
        let leant = local + vec3<f32>(0.0, (f32(base.x % 5) + local.x) / 5.0 + (f32(base.z % 7) + local.z) / 7.0, 0.0);
        // (Mixed as much as the bands are wide: thin and even, they were a zebra's.)
        let bend = vec3<f32>(0.0, 700.0 * (vnoise(base, local, 2900) - 0.5), 0.0);
        let band = 0.6 * vnoise3(lie, leant + bend, vec3<i32>(5200, 700, 5200)) + 0.4 * vnoise3(lie, leant + bend, vec3<i32>(1900, 170, 1900));
        c = mix(c, rock_other, 0.42 * smoothstep(0.42, 0.72, band) * wide);
        if (near > 0.0) {
            let fold = vec3<f32>(0.0, 50.0 * (vnoise(base, local, 240) - 0.5), 0.0);
            let thin = vnoise3(lie, leant + fold, vec3<i32>(120, 9, 120));
            c = mix(c, rock_other, 0.75 * smoothstep(0.52, 0.66, thin) * near);
        }
        c *= 1.0 + 0.5 * (vnoise(base, local, 2) - 0.5) * nearest;
    } else if (rock_kind == VEINS && wide > 0.0) {
        // Marble: veins that wander, and clouds of grey.
        let cloud = vnoise(base, local, 1900) - 0.5;
        c = mix(c, rock_other, 0.22 * wide * smoothstep(0.0, 0.35, cloud));
        let bend = 170.0 * (vnoise(base, local, 260) - 0.5);
        let vein = abs(vnoise3(base, local + vec3<f32>(bend, 0.0, -bend), vec3<i32>(430, 160, 430)) - 0.5);
        c = mix(c, rock_other, 0.8 * (1.0 - smoothstep(0.0, 0.05, vein)) * middle);
    } else if (rock_kind == DENSE && wide > 0.0) {
        // Quartzite and pale lava: clouds of the other colour, and hardly a grain.
        c = mix(c, rock_other, 0.8 * wide * smoothstep(0.50, 0.72, 0.65 * vnoise3(base, local, vec3<i32>(3100, 900, 3100)) + 0.35 * vnoise(base, local, 420)));
        c *= 1.0 + 0.3 * (vnoise(base, local, 2) - 0.5) * nearest;
    }
    if (middle > 0.0) {
        if (rock_kind == GRAINS) {
            // Granite: grains of pale and dark mineral, a centimetre wide, and the dark skin that rain leaves.
            let grain = vnoise(base, local, 1) + 0.7 * vnoise(base, local, 3) - 0.85;
            c = mix(c, rock_other, 0.75 * smoothstep(0.12, 0.38, grain) * nearest);
            c *= 1.0 + 0.45 * grain * nearest;
            c *= 1.0 - 0.22 * smoothstep(0.5, 0.75, vnoise3(base, local, vec3<i32>(70, 420, 70))) * middle * rock_skin.y;
        } else if (rock_kind == LAVA) {
            // Lava: small round holes, and rust in patches.
            let hole = smoothstep(0.70, 0.80, vnoise(base, local, 3));
            c *= 1.0 - 0.45 * hole * nearest;
            c = mix(c, rock_other, smoothstep(0.48, 0.72, vnoise(base, local, 190)) * 0.55 * middle);
        } else if (rock_kind == LEAFY) {
            // Slate: thin leaves that stand on edge, some of the other tone.
            // (In eighths of a cm, 28 to a leaf: `base` in whole numbers, for the leaves to be the same in all rings.)
            let whole = 5 * base.x + 4 * base.y + 5 * base.z;
            let lie = f32(pmod(whole, 28)) + 5.0 * local.x + 4.0 * local.y + 5.0 * local.z + 112.0 * (vnoise(base, local, 120) - 0.5);
            let leaf = pcg(bitcast<u32>((whole - pmod(whole, 28)) / 28 + i32(floor(lie / 28.0))));
            c *= 1.0 + 0.42 * (f32(leaf & 255u) / 255.0 - 0.5) * near;
            c = mix(c, rock_other, 0.6 * f32((leaf >> 8u) & 255u) / 255.0 * near);
        } else if (rock_kind == PEBBLES) {
            let p = pebble(base, local, 9);
            let q = pebble(base, local, 31);
            c *= 1.0 - 0.35 * near * (1.0 - p.w) * (1.0 - q.w * middle);
            c = mix(c, rock_other * (0.55 + 0.9 * p.x), 0.8 * p.w * near);
            c = mix(c, rock_other * (0.55 + 0.9 * q.x), 0.85 * q.w * middle);
        }
    }
    return c * skin;
}

// A round stone in the rock, of those about `size` cm apart: x a number of its own (0 to 1), w how much of the place is in it.
fn pebble(base: vec3<i32>, local: vec3<f32>, size: i32) -> vec4<f32> {
    let toward_zero = base / size;
    let whole = toward_zero - vec3<i32>(base - toward_zero * size < vec3<i32>(0));
    let q = (vec3<f32>(base - whole * size) + local) / f32(size);
    let at = floor(q);
    let h = hash_cell(whole + vec3<i32>(at));
    // (It stays in its own cell, so that no other has to be looked at.)
    let radius = 0.24 + 0.24 * f32(h & 63u) / 63.0;
    let centre = radius + (1.0 - 2.0 * radius) * vec3<f32>(vec3<u32>(h >> 6u, h >> 12u, h >> 18u) & vec3<u32>(63u)) / 63.0;
    let out = length(q - at - centre) / radius;
    return vec4<f32>(f32((h >> 24u) & 255u) / 255.0, 0.0, 0.0, 1.0 - smoothstep(0.82, 1.0, out));
}

const BED_CM: i32 = 14;
const LIMESTONE: vec3<f32> = vec3<f32>(0.47, 0.455, 0.42);

// The fine look of a limestone face. `n`: the face's normal; `fade`: 1
// close up, 0 far.
fn limestone(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, fade: f32) -> vec3<f32> {
    // Height through the beds, cm: they dip, and they are not quite flat.
    let lf = local.y + local.x / 8.0 + local.z / 16.0 + (vnoise(base, local, 180) - 0.5) * 9.0 + 64.0;
    let ti = base.y + (base.x >> 3u) + (base.z >> 4u) + 1000000 - 64 + i32(floor(lf));
    let bed = ti / BED_CM;
    let h = pcg(bitcast<u32>(bed));
    let up = (f32(ti - bed * BED_CM) + fract(lf)) / f32(BED_CM);         // 0 at the bed's foot, 1 at its top
    var c = LIMESTONE * (0.80 + 0.28 * f32(h & 255u) / 255.0);
    // Some beds are of a warmer, creamier stone, some of a bluer grey.
    c *= mix(vec3<f32>(0.96, 0.98, 1.04), vec3<f32>(1.06, 1.0, 0.90), f32((h >> 8u) & 255u) / 255.0);
    // Within a bed the stone is a touch darker toward its foot.
    c *= 0.93 + 0.10 * up;
    let steep = 1.0 - smoothstep(0.55, 0.9, abs(n.y));
    // The parting between two beds: a thin dark line, stronger between
    // some beds than others, and only where the face cuts across the beds.
    let hn = pcg(bitcast<u32>(bed + 1));
    let part = max((1.0 - smoothstep(0.0, 0.07, up)) * f32((h >> 16u) & 255u), (1.0 - smoothstep(0.0, 0.05, 1.0 - up)) * f32((hn >> 16u) & 255u)) / 255.0;
    c *= 1.0 - 0.55 * part * part * steep * fade;
    // Joints: here and there a bed is split by a crack straight across it
    // (not every bed, and none of them ruler-straight).
    // (A whole number of them in 4096 cm, so that `base`, each ring's own, does not move them.)
    let run = f32(pmod(base.x, 4096)) + local.x + 0.5 * (f32(pmod(base.z, 8192)) + local.z) + (vnoise(base, local, 45) - 0.5) * 22.0;
    let jw = 4096.0 / f32(9u + ((h >> 4u) & 15u));
    let ju = fract(run / jw + f32((h >> 12u) & 255u) / 255.0);
    c *= 1.0 - 0.5 * (1.0 - smoothstep(0.0, 0.9 / jw, min(ju, 1.0 - ju))) * steep * fade * f32(((h >> 20u) & 3u) == 0u);
    // Rain runs down a cliff and leaves grey streaks.
    let streak = vnoise3(base, local, vec3<i32>(22, 320, 22));
    c *= 1.0 - 0.22 * smoothstep(0.5, 0.8, streak) * steep;
    return c;
}

// The colour of ground `m` at a place `far` cm from the eye, facing `n`.
fn ground_colour(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32) -> vec3<f32> {
    var c = albedo(m);
    // Fine grain fades out with distance so far land doesn't shimmer.
    let fade = clamp(1.0 - far / 3000.0, 0.0, 1.0);
    var fine = 0.0;
    if (fade > 0.0) {
        fine = vnoise(base, local, 8) - 0.5;
    }
    let mid = vnoise(base, local, 64) - 0.5;
    var big = vnoise(base, local, 512) - 0.5;
    // (A generated world is seen from far: patches of 5 m as strong there as at one's feet made it look like a model of itself.)
    if (GENERATED) {
        big *= 1.0 - 0.8 * smoothstep(5000.0, 40000.0, far);
    }
    if (m == GRASS) {
        // Grass: drift between a lush and a dry green.
        c = mix(c, season_grass(vec3<f32>(0.27, 0.32, 0.07)), clamp(0.15 + big * 2.2 + mid * 0.8, 0.0, 1.0) * 0.55);
    } else if (m == ROCK) {
        // Limestone: beds, partings and joints.
        if (GENERATED) {
            c = rock_face(base, local, n, far);
        } else {
            c = limestone(base, local, n, clamp(1.5 - far / 4000.0, 0.0, 1.0));
        }
        // Lichen in broad patches.
        var mossy = 1.0;
        if (GENERATED) {
            mossy = rock_skin.w;
        } else {
            c = mix(c, c * vec3<f32>(0.84, 0.90, 0.70), smoothstep(0.1, 0.5, big * 2.0 + mid));
        }
        // Moss on the tops and ledges, in patches: soft green cushions.
        // (Cushions have an edge: a narrow step, broken up by a fine noise
        // up close. As a wide, smooth fade the moss was a green haze on the
        // stone, out of focus beside the stone's own sharp detail.)
        let near = clamp(1.5 - far / 1500.0, 0.0, 1.0);
        var cushion = big + 0.6 * mid;
        if (near > 0.0) {
            cushion += ((vnoise(base, local, 6) - 0.5) * 0.10 + (vnoise(base, local, 2) - 0.5) * 0.05) * near;
        }
        let moss = smoothstep(0.45, 0.85, n.y) * smoothstep(mix(0.08, 0.17, near), mix(0.30, 0.21, near), cushion) * clamp(1.5 - far / 20000.0, 0.0, 1.0) * mossy;
        // (Tufted: lighter and darker by the same fine noise.)
        if (moss > 0.0) {
            c = mix(c, vec3<f32>(0.17, 0.25, 0.06) * (0.8 + 0.4 * vnoise(base, local, 3)), moss * 0.8);
        }
        // (Its beds carry the tone: little of the general mottling on top.)
        return c * (1.0 + fine * 0.18 * fade + mid * 0.10 + big * 0.10);
    }
    return c * (1.0 + fine * 0.45 * fade + mid * 0.30 + big * 0.20);
}

// The relief goes as a pixel comes to cover its lumps: from where a
// pixel is RELIEF_FROM of a lump wide (along the surface) to where it is
// RELIEF_GONE of it, each size of lump by itself. A pixel that covers a
// lump takes its slope at one point of it, another at the camera's least
// move, and the sun makes that a light pixel or a dark one: the grass
// some metres off shimmered while one walked. How far the picture is, on
// average, from one made with four times the pixels, in the three bands
// of the start view where it was worst: 1.6, 1.3, 1.6 levels against
// 6.0, 6.4, 5.1; with no relief at all 1.3, 1.1, 0.8. (Fading from 0.5
// to 1.5: 1.8, 2.5, 3.1. From 0.25 to 0.75: 1.5, 1.2, 1.0, and more of
// the relief gone.)
// How strong the grass's finest relief is, against its fine one (1). It
// shows within a couple of metres only, and fades like the others. Under
// a turn of half a pixel the ground at one's feet is 0.4 to 0.7 levels
// from steady with it, against 0.3 to 0.5 without. (At 1.2 it was grit.)
const FINEST: f32 = 0.7;
const RELIEF_FROM: f32 = 0.35;
const RELIEF_GONE: f32 = 1.0;

// Small relief for the light: tilts the normal by the slope of a noise, so
// that flat triangles catch the light like rough ground.
// `wide`: how much of the surface a pixel covers there, cm.
fn bumped(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, wide: f32) -> vec3<f32> {
    var k = 0.0;
    var scale = 16;
    switch m {
        case GRASS: { k = 0.65; scale = 4; }
        case SAND: { k = 0.5; }
        case ROCK: { k = 0.5; }
        case SNOW: { k = 0.25; scale = 8; }
        default: {}
    }
    k *= clamp(1.0 - far / 4000.0, 0.0, 1.0);
    var g = vec3<f32>(0.0);
    // Rock gets creased relief (sharp ridges and cracks); everything else
    // rounded. (Limestone's relief runs along its beds: wide and low.)
    let creased = m == ROCK && (bedded(rock_kind) || rock_kind == LEAFY || rock_kind == BANDS);
    let stretch = select(vec3<f32>(1.0), vec3<f32>(3.0, 0.625, 3.0), creased);
    if (k > 0.0) {
        // Two sizes of relief: fine grain and broader lumps. And on grass
        // a third, a quarter of the fine one's size (1 cm): the ground
        // at one's feet, where a pixel is a few millimetres wide.
        let first = select(0, -1, m == GRASS);
        for (var o = first; o < 2; o++) {
            let size = f32(scale << u32((o - first) * 2) >> u32(-first * 2));
            let keep = 1.0 - smoothstep(RELIEF_FROM * size, RELIEF_GONE * size, wide);
            if (keep <= 0.0) {
                continue;
            }
            let sc3 = vec3<i32>(vec3<f32>(size) * stretch);
            let e3 = vec3<f32>(sc3) * 0.35;
            var v = vec4<f32>(
                vnoise3(base, local, sc3),
                vnoise3(base, local + vec3<f32>(e3.x, 0.0, 0.0), sc3),
                vnoise3(base, local + vec3<f32>(0.0, e3.y, 0.0), sc3),
                vnoise3(base, local + vec3<f32>(0.0, 0.0, e3.z), sc3));
            if (creased) {
                v = vec4<f32>(1.0) - abs(v * 2.0 - 1.0);
            }
            // Each size of relief goes as a pixel comes to cover one of
            // its lumps (`keep`): see RELIEF_FROM.
            var strength = select(1.0, 0.7, o == 1);
            if (o < 0) {
                strength = FINEST;
            }
            g += (v.yzw - vec3<f32>(v.x)) / stretch * (3.0 * k * strength) * keep;
        }
    }
    // Only the part of the slope that lies in the surface tilts the normal.
    return normalize(n - (g - n * dot(g, n)));
}

// Detail finer than the cells: which of the two textures a ground reads
// (rock: lumps, creases and pits; grain: crumbs and grit), how often it
// repeats along each axis, and what the height it gives does to the
// surface. A surface far away reads a version blurred beforehand, chosen
// from the size of a pixel there, so that detail melts away with distance
// instead of shimmering.
struct Recipe {
    tex: u32,              // 0 none, 1 rock, 2 grain
    tiles: vec3<i32>,      // cm per repeat along x, y, z
    wide: i32,             // a second, larger reading of the same texture: hides the repetition
    relief: f32,           // how strongly the slope tilts the normal
    tone: f32,             // how much the height lightens and darkens the colour
    pit: f32,              // extra darkening of the lowest spots (cracks, gaps)
}

fn recipe(m: u32) -> Recipe {
    switch m {
        // Limestone: the lumps and creases are read four times as wide as
        // tall, so that the relief runs along the beds.
        case ROCK: {
            if (!bedded(rock_kind)) {
                // (Not the creased texture: unstretched, its creases are worms.)
                return Recipe(2u, vec3<i32>(26), 230, 0.45, 0.30, 0.10);
            }
            return Recipe(1u, vec3<i32>(72, 18, 72), 224, 1.7, 0.55, 0.40);
        }
        case SAND: { return Recipe(2u, vec3<i32>(14), 126, 0.7, 0.22, 0.10); }
        case SNOW: { return Recipe(2u, vec3<i32>(20), 160, 0.5, 0.08, 0.0); }
        default: { return Recipe(0u, vec3<i32>(32), 0, 0.0, 0.0, 0.0); }
    }
}

fn detail_read(tex: u32, uvw: vec3<f32>, level: f32) -> vec4<f32> {
    if (tex == 1u) {
        return textureSampleLevel(rock_detail, detail_sampler, uvw, level);
    }
    return textureSampleLevel(grain_detail, detail_sampler, uvw, level);
}

// The slope (xyz) and the height (w: 0 to 1, 0.5 on average) of a ground's
// detail at a place where a pixel is `pixel` cm wide.
fn surface_detail(r: Recipe, base: vec3<i32>, local: vec3<f32>, pixel: f32) -> vec4<f32> {
    // Whole repeats are dropped from the exact part, so that the texture
    // stays sharp however far the place is from the world's origin.
    let tiles = vec3<f32>(r.tiles);
    let finest = min(tiles.x, min(tiles.y, tiles.z));
    let level = log2(max(pixel * 128.0 / finest, 1e-3));
    let fine = detail_read(r.tex, (vec3<f32>(base % r.tiles) + local) / tiles, max(level, 0.0));
    let wuv = (vec3<f32>(base % r.wide) + local) / f32(r.wide) + vec3<f32>(0.37, 0.11, 0.73);
    let wide = detail_read(r.tex, wuv.zxy, max(level - log2(f32(r.wide) / finest), 0.0));
    return vec4<f32>((fine.rgb - 0.5) * (finest / tiles) + (wide.rgb - 0.5).yzx * 0.8, 0.5 + (fine.a - 0.47) * 0.6 + (wide.a - 0.47) * 0.6);
}

// A tree's bark: Karst's oak (streaks of colour, and ridges and furrows
// from the fibre texture, 34 cm a repeat across and 272 along), and a
// second, finer reading of the same texture for the cracks a cell of
// 1 cm leaves room for. Karst's furrows ran up, whatever the limb: here
// they run the way the part of the tree does, which its wood keeps in
// each cell (skeleton.rs). `axis`: that byte, 0 where there is none (then
// they run up).
//
// The pattern is laid from the place in the world, turned to the part's
// way. A turned place is not exact far from the world's origin, so the
// world is taken in cubes of BARK_WRAP cm: where a tree crosses a side of
// one, its bark has a seam, as it has where one part ends and the next
// begins. (Of a piece of a cut tree, from the place it had as the tree
// grew: `as_grown`. By where it was, the pattern slid over a trunk that fell.)
const BARK_WRAP: i32 = 4096;
const BARK_TILES: vec3<f32> = vec3<f32>(34.0, 272.0, 34.0);
const BARK_FINE: vec3<f32> = vec3<f32>(9.0, 54.0, 9.0);
// The finer reading is there only from close: whole where a pixel is
// CRACKS_FROM cm wide on the bark, gone where it is CRACKS_GONE (at
// 1280 x 720, some 1.5 m and 3 m off). Its ridges are half a centimetre
// across: left to the texture's coarser levels they went out between
// 3 m and 5 m, where a pixel comes to cover one, and took the bark's
// dark dashes with them. A trunk walked up to changed its bark on the
// way. It now keeps the coarse reading's furrows alone from far to 3 m,
// and the cracks come in over them from there.
const CRACKS_FROM: f32 = 0.15;
const CRACKS_GONE: f32 = 0.3;

fn bark(m: u32, axis: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, wide: f32, look: Look) -> Look {
    // The way the part runs (the byte back to a direction), and two ways across it.
    var along = vec3<f32>(0.0, 1.0, 0.0);
    if (axis != 0u) {
        let uv = vec2<f32>(f32((axis - 1u) % 16u), f32(axis / 16u)) / AXIS_STEPS * 2.0 - 1.0;
        let xz = vec2<f32>(uv.x + uv.y, uv.x - uv.y) * 0.5;
        along = normalize(vec3<f32>(xz.x, max(1.0 - abs(xz.x) - abs(xz.y), 0.0), xz.y));
    }
    let side = normalize(cross(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(along.y) < 0.9), along));
    let turned = mat3x3<f32>(side, along, cross(along, side));
    // (The place in its cube of the world, whatever `base` is: each ring
    // gives its own, and by `base` alone two rings whose windows began in
    // two cubes laid the pattern at two places. The bark changed where a
    // trunk passed from one ring to the next, and all at once on a whole
    // ring when its window moved into another cube as one walked.)
    let whole = vec3<f32>(base % vec3<i32>(BARK_WRAP)) + local;
    let at = (whole - floor(whole / f32(BARK_WRAP)) * f32(BARK_WRAP)) * turned;
    var out = look;
    // Streaks of colour, 4 cm across and 33 along. (Gone where a pixel covers one: see RELIEF_FROM.)
    let streak = vnoise3(vec3<i32>(0), at, vec3<i32>(4, 33, 4)) - 0.5;
    out.colour *= 1.0 + 0.5 * streak * (1.0 - smoothstep(RELIEF_FROM * 4.0, RELIEF_GONE * 4.0, wide));
    // Ridges and furrows, and the finer cracks.
    let coarse = textureSampleLevel(fibre_detail, detail_sampler, at / BARK_TILES, max(log2(max(wide * 128.0 / BARK_TILES.x, 1e-3)), 0.0));
    let fine = textureSampleLevel(fibre_detail, detail_sampler, at.zyx / BARK_FINE + vec3<f32>(0.37, 0.11, 0.73), max(log2(max(wide * 128.0 / BARK_FINE.x, 1e-3)), 0.0));
    let cracks = 1.0 - smoothstep(CRACKS_FROM, CRACKS_GONE, wide);
    let slope = turned * ((coarse.rgb - 0.5) * (BARK_TILES.x / BARK_TILES) + (fine.rgb - 0.5).zyx * (BARK_FINE.x / BARK_FINE) * 0.6 * cracks);
    // (The furrows of the coarse reading go as low as Karst's did, and dark: the fine one only roughens them.)
    let height = 0.5 + (coarse.a - 0.47) + (fine.a - 0.47) * 0.35 * cracks;
    let furrowed = (0.6 + 0.8 * height) * mix(0.4, 1.0, smoothstep(0.12, 0.38, height));
    if (m == BIRCH) {
        // A birch (Karst's): chalk white in faint bands, short dark
        // dashes across the trunk, and rough black patches; smooth, with
        // little of the furrows. The dashes are 3 cm along the trunk and
        // the patches some 40 cm: each goes to what it comes to on the
        // whole (`BIRCH_MARKED`, which is in the colour from far) where
        // a pixel comes to cover it, as the relief does, and not to
        // specks that come and go.
        let band = 0.90 + 0.20 * vnoise3(vec3<i32>(0), at, vec3<i32>(107, 20, 107));
        let dash = smoothstep(0.70, 0.74, vnoise3(vec3<i32>(0), at, vec3<i32>(14, 3, 14))) * 0.85;
        let scab = smoothstep(0.70, 0.75, 0.7 * vnoise3(vec3<i32>(0), at, vec3<i32>(40, 100, 40)) + 0.3 * vnoise3(vec3<i32>(0), at, vec3<i32>(9)));
        let dashes = mix(BIRCH_MARKED, dash, 1.0 - smoothstep(RELIEF_FROM * 3.0, RELIEF_GONE * 3.0, wide));
        let patches = mix(BIRCH_MARKED, scab, 1.0 - smoothstep(RELIEF_FROM * 6.0, RELIEF_GONE * 6.0, wide));
        out.colour = look.colour / albedo(BIRCH) * mix(BIRCH_CHALK * band, BIRCH_MARK, max(dashes, patches)) * mix(1.0, furrowed, 0.3);
        out.normal = normalize(out.normal - (slope - n * dot(slope, n)) * 1.1);
        return out;
    }
    if (m == CHERRY_BARK) {
        // A cherry: dark red-brown and smooth, with pale lines across the
        // trunk, 2 cm along it and some 20 cm round it. They go to what
        // they come to on the whole where a pixel comes to cover them, as
        // a birch's dashes.
        // From close: the lines stand proud of the bark (lit on one edge,
        // dark on the other); the smooth bark between them has a fine
        // grain round the trunk, a centimetre apart; and in patches some
        // 30 cm across the bark is old: rough, furrowed and darker.
        let near = 1.0 - smoothstep(RELIEF_FROM * 2.0, RELIEF_GONE * 2.0, wide);
        let band = 0.88 + 0.24 * vnoise3(vec3<i32>(0), at, vec3<i32>(90, 16, 90));
        let line = smoothstep(0.66, 0.70, vnoise3(vec3<i32>(0), at, vec3<i32>(20, 2, 20)));
        let lines = mix(CHERRY_LINED, line, near);
        // (How the line's height changes up the trunk, over 0.6 cm.)
        let above = smoothstep(0.62, 0.70, vnoise3(vec3<i32>(0), at + vec3<f32>(0.0, 0.3, 0.0), vec3<i32>(20, 2, 20)));
        let below = smoothstep(0.62, 0.70, vnoise3(vec3<i32>(0), at - vec3<f32>(0.0, 0.3, 0.0), vec3<i32>(20, 2, 20)));
        let grain = vnoise3(vec3<i32>(0), at, vec3<i32>(7, 1, 7)) - 0.5;
        let fine_near = 1.0 - smoothstep(RELIEF_FROM, RELIEF_GONE, wide);
        let old = mix(CHERRY_OLD, smoothstep(0.58, 0.68, 0.7 * vnoise3(vec3<i32>(0), at, vec3<i32>(30, 70, 30)) + 0.3 * vnoise3(vec3<i32>(0), at, vec3<i32>(8))), 1.0 - smoothstep(RELIEF_FROM * 6.0, RELIEF_GONE * 6.0, wide));
        let smooth_bark = CHERRY_DARK * band * (1.0 + 0.30 * grain * fine_near);
        let bark_here = mix(mix(smooth_bark, CHERRY_LINE, lines * (1.0 - old)), CHERRY_DARK * 0.62 * furrowed, old);
        out.colour = look.colour / albedo(CHERRY_BARK) * bark_here * mix(1.0, furrowed, 0.2);
        let rough = slope - n * dot(slope, n);
        let raised = along * (below - above) * 0.9 * near * (1.0 - old);
        out.normal = normalize(out.normal - rough * mix(0.5, 1.6, old) + (raised - n * dot(raised, n)));
        return out;
    }
    if (m == PINE_BARK) {
        // A pine (Karst's): plates taller than wide, each of its own
        // tone from grey-brown to orange, and dark cracks between them,
        // where two noises pass their middle. The cracks go as a pixel
        // comes to cover a plate's width.
        let tone = vnoise3(vec3<i32>(0), at, vec3<i32>(11, 37, 11));
        let ca = abs(vnoise3(vec3<i32>(0), at, vec3<i32>(14, 50, 14)) - 0.5);
        let cb = abs(vnoise3(vec3<i32>(37, 24, 5), at, vec3<i32>(9, 20, 9)) - 0.5);
        let crack = (1.0 - smoothstep(0.0, 0.07, min(ca, cb * 1.6))) * (1.0 - smoothstep(RELIEF_FROM * 9.0, RELIEF_GONE * 9.0, wide));
        out.colour *= mix(vec3<f32>(0.80, 0.82, 0.86), vec3<f32>(1.35, 1.05, 0.80), tone) * (1.0 - 0.78 * crack);
    }
    if (m == GINKGO_BARK) {
        // A ginkgo: paler and greyer than an oak, in long straight
        // ridges with deep dark furrows between them, broken across
        // here and there into blocks. (The breaks go as a pixel comes
        // to cover one.)
        let ridge = vnoise3(vec3<i32>(0), at, vec3<i32>(7, 160, 7));
        let broken = (1.0 - smoothstep(0.0, 0.06, abs(vnoise3(vec3<i32>(11, 3, 7), at, vec3<i32>(30, 12, 30)) - 0.5))) * (1.0 - smoothstep(RELIEF_FROM * 6.0, RELIEF_GONE * 6.0, wide));
        out.colour *= mix(vec3<f32>(0.86, 0.88, 0.92), vec3<f32>(1.14, 1.10, 1.02), ridge) * (1.0 - 0.3 * broken);
        out.normal = normalize(out.normal - (slope - n * dot(slope, n)) * 4.6);
        out.colour *= (0.6 + 0.8 * height) * mix(0.28, 1.0, smoothstep(0.14, 0.42, height));
        return out;
    }
    out.normal = normalize(out.normal - (slope - n * dot(slope, n)) * 3.6);
    out.colour *= furrowed;
    return out;
}

// What ground `m` shows at a place: its colour, and the normal the light
// is to take it by.
struct Look {
    colour: vec3<f32>,
    normal: vec3<f32>,
    // How much of the main light gets to it past what is drawn on it and is not there to stop a ray: the crowns of a wood seen from afar (`far_wood`). 1 for the rest.
    sun: f32,
};

// `eye`: toward the eye; `pixel`: a pixel's width there, cm.
// `axis`: the way the wood runs, if it is a tree's (see `bark`).
// The land's own noise (`noise` in terrain.rs, with its `hash3` and
// its gradients), as the program makes it: the trees stand by it, and
// the woods drawn on the grass from afar (`far_wood`) are where the
// trees are. `base` and `local`: a place, in whole cm and from there.
fn land_hash(x: i32, z: i32, seed: u32) -> u32 {
    var h = seed ^ (bitcast<u32>(x) * 0x8da6b343u) ^ (bitcast<u32>(z) * 0xd8163841u);
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    return h ^ (h >> 16u);
}

fn land_gradient(h: u32, p: vec2<f32>) -> f32 {
    switch h & 7u {
        case 0u: { return p.x + p.y; }
        case 1u: { return p.y - p.x; }
        case 2u: { return p.x - p.y; }
        case 3u: { return -p.x - p.y; }
        case 4u: { return 1.4142 * p.x; }
        case 5u: { return -1.4142 * p.x; }
        case 6u: { return 1.4142 * p.y; }
        default: { return -1.4142 * p.y; }
    }
}

fn land_noise(base: vec2<i32>, local: vec2<f32>, period: i32, seed: u32) -> f32 {
    let whole = floor(local);
    let at = base + vec2<i32>(whole);
    // (The division rounds toward zero; below zero that is one too many.)
    let toward_zero = at / period;
    let c = toward_zero - vec2<i32>(at - toward_zero * period < vec2<i32>(0));
    let f = (vec2<f32>(at - c * period) + local - whole) / f32(period);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let low = mix(land_gradient(land_hash(c.x, c.y, seed), f), land_gradient(land_hash(c.x + 1, c.y, seed), f - vec2<f32>(1.0, 0.0)), u.x);
    let up = mix(land_gradient(land_hash(c.x, c.y + 1, seed), f - vec2<f32>(0.0, 1.0)), land_gradient(land_hash(c.x + 1, c.y + 1, seed), f - vec2<f32>(1.0)), u.x);
    return mix(low, up, u.y) * 0.7;
}

// How far a place is into the rock, from one of the maps of it
// (ground.rs: a map to a layer of `ground_map`, each of cells twice as
// wide as the one before): 0.5 on the rock's border, more in the rock,
// less out of it, and that by as much as the place is from the border
// (to two cells of the map). `whole` and `part`: the place, in whole cm
// and from there. A cell is at its own place in the world, less the
// whole maps before it, and the map comes round.
//
// Read as a smooth surface through the sixteen cells round the place
// (a cubic B-spline, by four readings between cells): read between
// the four nearest alone, the border of rock and grass had a corner
// wherever it left a cell, and a map's cells are 10 to 20 pixels wide
// from 200 m straight up.
fn into_rock(layer: u32, whole: vec2<i32>, part: vec2<f32>) -> vec4<f32> {
    let span = GROUND_SPAN << layer;
    let at = (vec2<f32>(whole & vec2<i32>(span - 1)) + part) / f32(span) * GROUND_N - 0.5;
    let cell = floor(at);
    let f = at - cell;
    // (How much the first two cells of the four count along each axis, and the last two; and where between the two of each pair to read.)
    let first = (f * f * (3.0 * f - 6.0) + 4.0) / 6.0;
    let last = f * f * f / 6.0;
    let low = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0 + first;
    let high = 1.0 - low;
    let a = (cell - 0.5 + first / low) / GROUND_N;
    let b = (cell + 1.5 + last / high) / GROUND_N;
    return low.x * low.y * textureSampleLevel(ground_map, detail_sampler, a, layer, 0.0)
        + high.x * low.y * textureSampleLevel(ground_map, detail_sampler, vec2<f32>(b.x, a.y), layer, 0.0)
        + low.x * high.y * textureSampleLevel(ground_map, detail_sampler, vec2<f32>(a.x, b.y), layer, 0.0)
        + high.x * high.y * textureSampleLevel(ground_map, detail_sampler, b, layer, 0.0);
}

// What the land's own ground shows at a place: rock where it is steep,
// snow high up, sand by the water, grass elsewhere. `base` and
// `local`: the place, in whole cm and from there; `off`: from the
// camera, along x and z (cm); `pixel`: a pixel's width there, cm.
//
// Where the rock is is read from the maps, between two of them: a map
// is read to `GROUND_REACH` from the camera and counts for less and
// less to there, the next for more and more. Each says where the
// border is in the world, the same in all of them, so the one read
// changes nothing but how finely its turns are drawn (ground.rs). And
// no map with cells finer than two pixels: a border finer than the
// pixels would glitter.
//
// The border is where the mesh has the ground, and a mesh is not made
// the same twice: between two runs it is a pixel off here and there,
// and so it is where a ring hands over (ground.rs has the count).
// Tried, a border three pixels wide, the rock going over into the
// grass across it: 155, 375 and 241 pixels more than 24 levels off
// for 210, 532 and 404, and 0.25 to 0.6 ms more of light pass at
// 1920 x 1080 (6.09 for 5.84 from 200 m over a mountain, 8.50 for
// 7.89 from 1500 m), the second look of each pixel of the border.
fn ground_told(base: vec3<i32>, local: vec3<f32>, off: vec2<f32>, pixel: f32) -> vec4<f32> {
    let out = max(abs(off.x), abs(off.y));
    let which = clamp(max(log2(out / GROUND_REACH) + 1.0, log2(2.0 * pixel / GROUND_CELL)), 0.0, f32(GROUND_LEVELS - 1u));
    let whole = base.xz + vec2<i32>(floor(local.xz));
    let part = fract(local.xz);
    // (`floor` must stay: `u32(which)` alone rounds down too, but that rounding was lost on the way to the number of the
    // texture's layer (seen on an RTX 3060), which the card rounds to the nearest. So for each half of the way from one
    // map to the next, the first was read from the wrong layer: bands of wrong rock, that moved with the camera.)
    let first = floor(which);
    return mix(into_rock(u32(first), whole, part), into_rock(min(u32(first) + 1u, GROUND_LEVELS - 1u), whole, part), which - first);
}

fn rock_there(base: vec3<i32>, local: vec3<f32>, off: vec2<f32>, pixel: f32) -> f32 {
    return ground_told(base, local, off, pixel).x;
}

// How much of what a pixel shows of a generated world is rock, 0 to 1.
// The maps say how much of the ground round a place is (ground.rs), and
// noises of four widths say which part of it. A noise narrower than some
// pixels is not drawn, and what it would have done is in the mean.
//
// That mean is the point of it: the noises added up are as good as normal,
// each with its part of their variance, so the share is told as the place
// `level` on the normal's curve under which that much of it lies. The noises that are
// drawn move the level, and those that are not are the width of what is left.
// However many are drawn, as much rock is seen. (Taking the share less the noises
// as it was, 65 % of rock was 83 near by and 65 far off, and 30 was 10: a
// mountain changed as one flew to it.)
fn rock_share(base: vec3<i32>, local: vec3<f32>, told: f32, pixel: f32) -> f32 {
    // (Rock but for a hair is whole: its rare holes were green stains, drawn long on steep faces.)
    let share = 1.05 * told;
    if (share <= 0.004 || share >= 0.996) {
        return round(share);
    }
    // (The normal's curve and its inverse, by the logistic one: at most a hundredth off.)
    var level = log(share / (1.0 - share)) / 1.702;
    var left = 0.012;
    // (How much of the variance each has, and how far it goes from 0: 0.2133 is that of `land_noise`.)
    var parts = array<f32, 4>(0.35, 0.3, 0.2, 0.15);
    for (var k = 0u; k < 4u; k++) {
        let period = 25600 >> (2u * k);
        let seen = 1.0 - smoothstep(0.12, 0.4, pixel / f32(period));
        if (seen > 0.0) {
            level -= seen * sqrt(parts[k]) / 0.2133 * land_noise(base.xz, local.xz, period, 271u + k);
        }
        left += parts[k] * (1.0 - seen * seen);
    }
    return 1.0 / (1.0 + exp(-1.702 * level / sqrt(left)));
}

fn ground_kind(base: vec3<i32>, local: vec3<f32>, off: vec2<f32>, pixel: f32) -> u32 {
    if (rock_there(base, local, off, pixel) > 0.5) {
        return ROCK;
    }
    let y = f32(base.y) + local.y;
    if (y > SNOW_LINE) {
        return SNOW;
    }
    if (y < SAND_UNDER) {
        return SAND;
    }
    return GRASS;
}

// ------------------------------------------- a generated world's biomes ---
// The world's biomes are known a cell of 327.68 m at a time (atlas.rs). A
// place is moved aside by noises of three widths, so that borders are
// frayed, the same from near and far; and its colour is that of the cells
// round it, the nearer the more, so that one passes into the next.
const BIOME_CELL: i32 = 32768;
// How much of its own colour a biome has: the rest is that of what its ground is made of.
const BIOME_SHARE: f32 = 0.5;

// Where a place is on the map of biomes, in its cells: which, and how far into it.
struct BiomePlace {
    cell: vec2<i32>,
    into: vec2<f32>,
}

fn biome_place(base: vec3<i32>, local: vec3<f32>) -> BiomePlace {
    var aside = vec2<f32>(0.0);
    for (var k = 0u; k < 3u; k++) {
        let period = BIOME_CELL * 2 >> (2u * k);
        aside += vec2<f32>(land_noise(base.xz, local.xz, period, 71u + k), land_noise(base.xz, local.xz, period, 171u + k)) * f32(period) * 0.4;
    }
    // (The first cell is that at the least x and z: the map's middle is at the world's origin.)
    let size = vec2<i32>(textureDimensions(biome_map).xy);
    let at = base.xz + vec2<i32>(floor(local.xz + aside)) + size * (BIOME_CELL / 2);
    let cell = at >> vec2<u32>(15u);
    return BiomePlace(cell, vec2<f32>(at - cell * BIOME_CELL) / f32(BIOME_CELL));
}

fn biome_look(layer: i32, cell: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(biome_map).xy) - 1;
    return BIOME_LOOKS[textureLoad(biome_map, clamp(cell, vec2<i32>(0), last), layer, 0).r];
}

// The colour a material's ground has on average, to tint it by.
fn plain_ground(material: u32) -> vec3<f32> {
    return select(albedo(material), vec3<f32>(0.095, 0.235, 0.05), material == GRASS);
}

// The biomes' colours round a place, the three cells each way counted as a quadratic B-spline does.
fn biome_colour(layer: i32, place: BiomePlace) -> vec3<f32> {
    let f = place.into;
    let across = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    var colour = vec3<f32>(0.0);
    for (var k = 0; k < 9; k++) {
        let step = vec2<i32>(k % 3, k / 3);
        let look = biome_look(layer, place.cell + step - 1);
        colour += across[step.x].x * across[step.y].y * mix(plain_ground(u32(look.w)), look.rgb, BIOME_SHARE);
    }
    return colour;
}

fn water_colour(base: vec3<i32>, local: vec3<f32>) -> vec3<f32> {
    return biome_colour(1, biome_place(base, local)) * 0.45;
}

// How muddy the water is at a place, 0 (clear) to 1: `Atlas::mud`.
fn mud_at(base: vec3<i32>, local: vec3<f32>) -> f32 {
    return mud_in(biome_place(base, local));
}

fn mud_in(place: BiomePlace) -> f32 {
    let last = vec2<i32>(textureDimensions(biome_map).xy) - 1;
    let f = place.into;
    let across = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    var mud = 0.0;
    for (var k = 0; k < 9; k++) {
        let step = vec2<i32>(k % 3, k / 3);
        mud += across[step.x].x * across[step.y].y * f32(textureLoad(biome_map, clamp(place.cell + step - 1, vec2<i32>(0), last), 3, 0).r);
    }
    return mud / 255.0;
}

// How much of the water at a place is the milk of glaciers, rock that they have ground: told by the colour of the lakes before them, as no other water has as much red for its blue.
fn milk_in(place: BiomePlace) -> f32 {
    let f = place.into;
    let across = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    var milk = 0.0;
    for (var k = 0; k < 9; k++) {
        let step = vec2<i32>(k % 3, k / 3);
        let own = biome_look(1, place.cell + step - 1).rgb;
        let red = own.r / max(own.b, 1e-4);
        milk += across[step.x].x * across[step.y].y * f32(red > 0.2 && red < 0.34 && own.g > 0.3);
    }
    return milk;
}

// What a cm of it takes away of the light that goes through: clear water
// the red within some metres and the rest within tens, mud all of it
// within one, and the green last.
fn water_takes(mud: f32) -> vec3<f32> {
    return vec3<f32>(0.0035, 0.0009, 0.0006) + vec3<f32>(0.018, 0.013, 0.019) * mud * sqrt(mud);
}

// What the brown water of pools takes away.
const PEATY = vec3<f32>(0.013, 0.021, 0.040);

// How much of a river there is in a pixel, and how far it is already the lake that it runs into, both from 0 to 1, by the last number of what river_seen.wgsl says.
fn flow_told(w: f32) -> vec2<f32> {
    let whole = floor(w * 0.5);
    let there = w - 2.0 * whole;
    return vec2<f32>(select(there, 1.0, there > 0.92), whole / 62.0);
}

// The same at a place, `flow` being what river_seen.wgsl says of it: a lake that brine has made pink takes the green and the blue away, or the red it lets through would be gone within a metre.
fn takes_at(base: vec3<i32>, local: vec3<f32>, mud: f32, flow: vec4<f32>) -> vec3<f32> {
    // (Rivers and pools have not the colour of the lake nearby.)
    if (flow.w > 0.0 && flow.z < 0.0) {
        return PEATY;
    }
    let lakes = select(1.0, flow_told(flow.w).y, flow.w > 0.0);
    if (lakes == 0.0) {
        return water_takes(mud);
    }
    let place = biome_place(base, local);
    return takes_of(biome_colour(1, place) * 0.45, milk_in(place), mud, lakes);
}

// `own`: its `water_colour`, `milk`: `milk_in` there, `lakes`: how far it is a lake.
fn takes_of(own: vec3<f32>, milk: f32, mud: f32, lakes: f32) -> vec3<f32> {
    return mix(water_takes(mud) + 0.012 * milk * lakes, vec3<f32>(0.0025, 0.0190, 0.0110), lakes * smoothstep(1.05, 1.5, own.r / max(own.b, 1e-4)));
}

// The crowns' lumps (`far_wood`): a smooth noise over the ground, 0 to
// 1, with lumps `size` cm wide, and how it slopes along x and z (for a
// cm). (As `vnoise`, flat: a wood stands on no cliff. And with its
// slope: by three more of `vnoise` a little way off, the woods seen
// from 1500 m up were 0.8 ms of the light pass.)
fn lumps(base: vec2<i32>, local: vec2<f32>, size: i32) -> vec3<f32> {
    let toward_zero = base / size;
    let whole = toward_zero - vec2<i32>(base - toward_zero * size < vec2<i32>(0));
    let q = (vec2<f32>(base - whole * size) + local) / f32(size);
    let fl = floor(q);
    let f = q - fl;
    let u = f * f * (3.0 - 2.0 * f);
    let c = whole + vec2<i32>(fl);
    let a = f32(hash_cell(vec3<i32>(c.x, 0, c.y)) & 1023u) / 1023.0;
    let b = f32(hash_cell(vec3<i32>(c.x + 1, 0, c.y)) & 1023u) / 1023.0;
    let d = f32(hash_cell(vec3<i32>(c.x, 0, c.y + 1)) & 1023u) / 1023.0;
    let e = f32(hash_cell(vec3<i32>(c.x + 1, 0, c.y + 1)) & 1023u) / 1023.0;
    let slope = 6.0 * f * (1.0 - f) / f32(size);
    return vec3<f32>(mix(mix(a, b, u.x), mix(d, e, u.x), u.y), mix(b - a, e - d, u.y) * slope.x, mix(d - a, e - b, u.x) * slope.y);
}

// How much a place is in a grove (`grove` in standing.rs, without what makes its edge uneven over 9 m: less than two pixels there).
fn far_grove(base: vec2<i32>, local: vec2<f32>, seed: u32) -> f32 {
    return smoothstep(GROVE_EDGES.x, GROVE_EDGES.y, land_noise(base, local, GROVE_WIDE, seed));
}

// The grass of the land too far for any of its trees to be drawn
// (`trees::woods_from`), with its woods drawn on it: there are no
// trees there, and seen from a height the land past the last ring of
// them was plain grass. (A ring of trees further is 2.6 s more of a
// load and 3.6 M triangles at 1280 x 720; this is none of either, and
// of the light pass, at 1920 x 1080: 4.27 to 4.29 ms for 3.83 to 3.87
// from 1500 m up, where it is most of the picture, 3.79 to 3.90 for
// 3.69 to 3.78 from 400 m, and nothing that shows from the ground.)
//
// Where the woods are, how thick and of what, is the rule the trees
// themselves stand by (`tree_at`, `species_at`, `ground_for_tree` in
// standing.rs), from the numbers the program sends: where a ring of
// trees hands over to this, a wood stays where it was. And the last
// ring of trees has them more and more, out to where it ends
// (`woods_share` in light.wgsl): there it looks as this does.
//
// The crowns are the high places of a noise, lumps `CROWN` cm wide in
// groups four times as wide, as many of them as cover the ground as
// the trees would; between them the grass, in their shade. (16 m: a
// few trees' crowns. At 10 m a pixel covered one where the last ring
// of trees hands over, at 1920 x 1080, and the woods began smooth
// where the trees stopped.) The lumps
// tilt the normal, so that the sun, the moon or the sky alone lights
// one side of a crown, and a crown that is higher toward the light
// than the light comes down shades the place (`Look.sun`): there is
// no relief there to light, and nothing for a ray to meet. Each crown
// is of one species, told at its middle. A broadleaf's turn in autumn,
// and go as the far trees' masses do (`leaf_left`).
//
// Each size of lump goes as a pixel comes to cover one (RELIEF_FROM),
// to what it is on average, and so do the crowns one by one: past
// that the wood is its species' colours by their shares, flat. Many
// crowns to a pixel, each its own colour, would be another colour at
// the camera's least move. (Measured from 1500 m up, no frames
// blended: between two pictures 20 cm apart the land from 4 to 6 km
// is 2.42 levels apart on average with the woods and 2.68 without,
// where two of one place are 2.18 and 2.24 apart.)
//
// What it cannot do: a wood drawn on the ground hides nothing. Where
// the trees stop, a lake's shore that they hid is seen again.
const CROWN: i32 = 1600;
// How dark a crown is at its edge, against its top (1), and the grass between the crowns of a closed wood, against open grass.
const CROWN_EDGE: f32 = 0.55;
const UNDER_CROWNS: f32 = 0.5;
// How much the lumps tilt the normal.
const CROWN_RELIEF: f32 = 5.0;
// The shade of one crown on the next: how much higher (cm) the highest
// lumps are than the lowest; how far toward the light (cm) a place
// looks for a higher one; and over how much of height (cm) it goes
// from shaded to lit.
const CROWN_HIGH: f32 = 2500.0;
const CROWN_SHADE: vec2<f32> = vec2<f32>(900.0, 150.0);
fn far_wood(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, wide: f32) -> Look {
    var grass = ground_colour(GRASS, base, local, n, far);
    let high = f32(base.y) + local.y;
    if (high < TREES_FROM || max(abs(n.x), abs(n.z)) > STEEPEST * n.y) {
        return Look(grass, n, 1.0);
    }
    // Where the rule is asked: at the middle of the crown the place is in, while crowns are told apart.
    let apart = 1.0 - smoothstep(RELIEF_FROM * f32(CROWN), RELIEF_GONE * f32(CROWN), wide);
    let rest = vec3<f32>(base % CROWN);
    let middle = round((rest + local) / f32(CROWN));
    let at = mix(local.xz, middle.xz * f32(CROWN) - rest.xz, apart);
    if (high >= TREELINE.x + land_noise(base.xz, at, TREELINE_PERIOD, TREELINE_SEED) * TREELINE.y) {
        return Look(grass, n, 1.0);
    }
    // (The forest's finer noise goes as a pixel comes to cover it.)
    let fine = FOREST_FINE * (1.0 - smoothstep(RELIEF_FROM * f32(FOREST_PERIODS.y), RELIEF_GONE * f32(FOREST_PERIODS.y), wide));
    let forest = smoothstep(FOREST_EDGES.x, FOREST_EDGES.y, land_noise(base.xz, at, FOREST_PERIODS.x, FOREST_SEEDS.x) + fine * land_noise(base.xz, at, FOREST_PERIODS.y, FOREST_SEEDS.y));
    let birch_grove = far_grove(base.xz, at, GROVE_SEEDS.x) * (1.0 - smoothstep(BIRCH_EDGES.x, BIRCH_EDGES.y, forest));
    // How much of the ground the birches' crowns cover, and the other trees'.
    let birches = 1.0 - exp(-FAR_CROWNS.y * BIRCH_CHANCE * birch_grove);
    let others = 1.0 - exp(-FAR_CROWNS.x * mix(CANOPY_CHANCE.x, CANOPY_CHANCE.y, forest) * (1.0 - birch_grove));
    let covered = 1.0 - (1.0 - birches) * (1.0 - others);
    if (covered < 0.02) {
        return Look(grass, n, 1.0);
    }
    // Of what the crowns are: the shares of an oak's kind, a birch, a ginkgo, a cherry, and of firs and pines.
    // (The noises of the rule are all asked everywhere: asked only where their answer counts, the light pass took as long, 4.33 to 4.37 ms from 1500 m up for 4.27 to 4.29.)
    let uneven = land_noise(base.xz, at, UNEVEN_PERIOD, UNEVEN_SEED) * UNEVEN;
    let firs = smoothstep(FIRS.x, FIRS.y, high + uneven);
    let pines = (1.0 - smoothstep(PINES.x, PINES.y, high + uneven * 0.1)) * PINES.z + PINES.w;
    let birch = birches / (birches + others * (1.0 - birches));
    let needles = (1.0 - birch) * (firs + (1.0 - firs) * pines);
    let cherry = (1.0 - birch - needles) * GROVE_SHARE * far_grove(base.xz, at, GROVE_SEEDS.y);
    let ginkgo = (1.0 - birch - needles - cherry) * GROVE_SHARE * far_grove(base.xz, at, GROVE_SEEDS.z);
    var shares = array<f32, 5>(1.0 - birch - needles - cherry - ginkgo, birch, ginkgo, cherry, needles);
    // (This crown's: one of them, by its number.)
    let whose = f32(hash_cell((base / CROWN + vec3<i32>(middle)) * vec3<i32>(1, 0, 1)) & 1023u) / 1023.0;
    var before = 0.0;
    // How much of its foliage a crown of each has now, and the colour of all the foliage here.
    var left = 0.0;
    var foliage = vec3<f32>(0.0);
    for (var k = 0u; k < 5u; k++) {
        let share = mix(shares[k], f32(whose >= before && whose < before + shares[k]), apart);
        before += shares[k];
        var has = 1.0;
        var colour = albedo(NEEDLES);
        if (k < 4u) {
            // (A cherry's number among the kinds of leaf is 4.)
            let kind = select(k, 4u, k == 3u);
            has = leaf_left(leaf_cover_of(kind));
            colour = season_leaf_mean(kind);
        }
        left += share * has;
        foliage += share * has * colour;
    }
    let here = covered * left;
    grass *= mix(1.0, UNDER_CROWNS, here);
    if (here <= 0.0) {
        return Look(grass, n, 1.0);
    }
    // (How high the lumps are here, about their middle height, and how they slope; `shown`: how much of them a pixel still tells apart.)
    var lump = 0.0;
    var g = vec2<f32>(0.0);
    // (And how high they are a little way toward the light.)
    var lightward = 0.0;
    var shown = 0.0;
    let flat = length(globals.sun.xz);
    let toward = globals.sun.xz * (CROWN_SHADE.x / max(flat, 1e-3));
    for (var o = 0u; o < 2u; o++) {
        let size = CROWN << (2u * o);
        let keep = 1.0 - smoothstep(RELIEF_FROM * f32(size), RELIEF_GONE * f32(size), wide);
        if (keep <= 0.0) {
            continue;
        }
        let v = lumps(base.xz, local.xz, size);
        let weight = select(0.6, 0.4, o == 1u) * keep;
        lump += (v.x - 0.5) * weight;
        // (As much as the lumps rise over a third of their width.)
        g += v.yz * (0.35 * f32(size) * weight);
        lightward += (lumps(base.xz, local.xz + toward, size).x - 0.5) * weight;
        shown += weight;
    }
    // (A crown where the lumps are higher than what leaves `here` of the ground above it.)
    let over = lump / max(shown, 1e-3) - (0.5 - here) * 0.7;
    let crown = mix(here, clamp(over / 0.1 + 0.5, 0.0, 1.0), shown);
    let top = mix(0.5, clamp(over / 0.3, 0.0, 1.0), shown);
    let tilt = vec3<f32>(g.x, 0.0, g.y) * (CROWN_RELIEF * crown);
    // The crowns' shade: where the lumps toward the light are higher than the light comes down over that way. (Past telling them apart: as much as that is on average, the lumps being some `CROWN_HIGH` / 4 higher or lower.)
    let down = globals.sun.y / max(flat, 1e-3) * CROWN_SHADE.x;
    let reached = mix(smoothstep(-CROWN_SHADE.y - 0.25 * CROWN_HIGH, CROWN_SHADE.y + 0.25 * CROWN_HIGH, down), smoothstep(-CROWN_SHADE.y, CROWN_SHADE.y, down - (lightward - lump) / max(shown, 1e-3) * CROWN_HIGH), shown);
    return Look(mix(grass, foliage / left * mix(CROWN_EDGE, 1.0, top), crown), normalize(n - (tilt - n * dot(tilt, n))), mix(1.0, reached, here));
}

// (`woods`: how much its grass has the woods on it, 1 where the place is too far for the land's trees to be drawn: `woods_share` in light.wgsl.)
fn look_of(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, eye: vec3<f32>, pixel: f32, axis: u32, woods: f32) -> Look {
    // (A surface seen at a slant: its pixels are longer.)
    let wide = pixel / sqrt(max(dot(n, eye), 0.08));
    if (m == GRASS && woods >= 1.0) {
        return far_wood(base, local, n, far, wide);
    }
    let own = own_look(m, base, local, n, far, eye, pixel, axis, wide);
    if (m == GRASS && woods > 0.0) {
        let wood = far_wood(base, local, n, far, wide);
        return Look(mix(own.colour, wood.colour, woods), normalize(mix(own.normal, wood.normal, woods)), mix(own.sun, wood.sun, woods));
    }
    return own;
}

// The look of what is there, but for the woods on the grass.
//
// All its patterns are cut out of noises in space. On level ground that
// is one height of them, and rings do not have the ground at quite the
// same: each lacks the small relief that is finer than its cells. A few
// decimetres are enough to come to another bed of rock or another patch,
// and squares of other colours went along with the camera. So level
// ground of a generated world goes by where it is on the map alone.
const LEVEL_FROM: f32 = 0.955;
const LEVEL: f32 = 0.98;
// (Any height will do, but one where no noise has its corners.)
const LEVEL_AT: i32 = 77777;
fn own_look(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, eye: vec3<f32>, pixel: f32, axis: u32, wide: f32) -> Look {
    let level = select(0.0, smoothstep(LEVEL_FROM, LEVEL, n.y), GENERATED && (m == GRASS || m == ROCK || m == SAND || m == SNOW));
    // (Both only on slopes between the two. One call, gone through twice: written out for each, the light pass was half a ms longer.)
    var look = Look(vec3<f32>(0.0), vec3<f32>(0.0), 1.0);
    for (var k = select(0, 1, level <= 0.0); k < select(2, 1, level >= 1.0); k++) {
        let flat = k == 0;
        let one = look_in_space(m, vec3<i32>(base.x, select(base.y, LEVEL_AT, flat), base.z), vec3<f32>(local.x, select(local.y, 0.0, flat), local.z), n, far, eye, pixel, axis, wide);
        let much = select(1.0 - level, level, flat);
        look = Look(look.colour + much * one.colour, look.normal + much * one.normal, 1.0);
    }
    look.normal = normalize(look.normal);
    return look;
}

fn look_in_space(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, eye: vec3<f32>, pixel: f32, axis: u32, wide: f32) -> Look {
    var look = Look(ground_colour(m, base, local, n, far), bumped(m, base, local, n, far, wide), 1.0);
    if (is_wood(m) && far < 6000.0) {
        return bark(m, axis, base, local, n, wide, look);
    }
    if (is_foliage(m)) {
        if (axis != 0u) {
            // A leaf card (mesh.wgsl: its own number is where wood has its way): no two sprays the same green, and in autumn each turns in its own time.
            let own = f32(axis) / 255.0;
            look.colour *= 0.85 + 0.45 * own;
            if (is_broadleaf(m)) {
                let kind = leaf_kind(m);
                look.colour *= season_leaf(leaf_summer(kind), kind, own) / max(season_leaf_mean(kind), vec3<f32>(1e-4));
            }
            look.normal = n;
        } else {
            // The mass that stands for them from far: no finer relief than its own lean, and the sprays' mean tint.
            look.colour *= 1.07;
            look.normal = n;
        }
    }
    let r = recipe(m);
    if (r.tex != 0u && far < 6000.0) {
        // The low spots are darker, the high spots lighter, and the slope
        // of the detail tilts the normal so that the sun picks out every
        // grain. (A surface seen at a slant: its pixels are longer.)
        let d = surface_detail(r, base, local, pixel / sqrt(max(dot(n, eye), 0.08)));
        look.normal = normalize(look.normal - (d.xyz - n * dot(d.xyz, n)) * r.relief);
        look.colour *= (1.0 - r.tone * 0.5 + r.tone * d.w) * mix(1.0 - r.pit, 1.0, smoothstep(0.12, 0.38, d.w));
    }
    return look;
}

