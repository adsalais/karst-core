// What every pass that draws the world shares: what it is told, the
// octrees, a ray through them, and the light. (The numbers shared with the
// program are put before this file by gpu.rs.)

struct Globals {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,          // xyz: toward the sun, w: not 0 for a ray toward it for every pixel
    // x: how far (in its cells) a ring hands over to the next, w: not 0 for the steps view.
    rings: vec4<f32>,
    // Where the eye is in each ring's window, in the ring's cells.
    eye_in_window: array<vec4<f32>, RINGS>,
    // Each ring's window: its first chunk.
    window: array<vec4<i32>, RINGS>,
    // The way the camera looks, and how far the picture reaches to its right and up at one unit ahead.
    forward: vec4<f32>,      // (w, and right's: how far aside this frame is drawn, in the picture's -1 to 1)
    right: vec4<f32>,
    up: vec4<f32>,           // w: how wide a pixel is there
    // The main light, `sun` above: x: not 0 if it is the moon, y: the sine
    // of the sun's own height, z: the sun's strength at this time of year,
    // w: how far into winter (0 to 1).
    light: vec4<f32>,
    clock: vec4<f32>,        // x: seconds since the start, y: the month (0 to 12), z: how high the eye is above the lake (cm), w: not 0 (the viewer): every ground is shown as this one
    // The night sky (sky.rs): the sky's own axes as directions in the world
    // (xyz of 0, 1, 2), toward the moon (3) and toward the sun as the sky
    // has it (4). w of 0: how much of the moon's face is lit, of 1 and 2: how
    // strong tonight's meteor shower is and which, of 3: the moon's size.
    sky: array<vec4<f32>, 5>,
    // The weather (weather.rs), seven rows:
    // 0: share of the sky under low cloud, rain or snow (0 to 1), fog, mist over low ground;
    // 1: temperature at the lake (C), how wet the ground is, how far the lake is frozen, lightning's brightness now;
    // 2: how far the clouds have drifted (x, z, cm), their base above the lake and the layer's depth (cm);
    // 3: their kind (0 layer, 0.5 heaps, 1 storm towers), their density, the high cirrus, the mean share of sunlight they let through;
    // 4: the lightning's foot from the camera (x, -, z; cm) with storminess in y, and its seed (-1: none) in w;
    // 5: how far rain is blown sideways per cm of fall (x, z), strength of sun rays in the haze, lightning held a few frames;
    // 6: the weather's number (0 clear to 1 storm), its word, how much of a blizzard it is here.
    wx: array<vec4<f32>, 7>,
    // The snow lying (cm) at sixteen heights above the lake, BAND_CM apart.
    snow: array<vec4<f32>, 4>,
    // The exposure (meter.wgsl): x: not 0 if it follows the picture, y: not 0 if it does so at once.
    meter: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
// The chunks' octrees (octree.rs), and for every chunk of every ring's
// window where its octree is (`Streamer::grid`).
@group(0) @binding(1) var<storage, read> nodes: array<u32>;
@group(0) @binding(2) var<storage, read> grid: array<u32>;

// The seasons, from Karst: what the month does to the grass's colour and
// to the leaves, which turn and fall. (Not here yet: the blades, the
// flowers, the leaves on the ground.)

// How dry the grass is: green in summer, straw by November, and green again
// from March to mid-May.
fn grass_dry(m: f32) -> f32 {
    return select(1.0 - smoothstep(2.0, 4.3, m), smoothstep(8.0, 11.5, m), m > 6.0);
}

// How new the leaves are: small, pale and yellow-green in April.
fn leaf_fresh(m: f32) -> f32 {
    return 1.0 - smoothstep(3.2, 4.8, m);
}

// How much of its foliage a broadleaf tree carries (pines and firs keep
// theirs): leaves fall from October to mid-December and grow back from
// mid-March to mid-May. (Karst's, as the two that follow.)
fn leaf_cover(m: f32) -> f32 {
    return select(smoothstep(2.4, 4.3, m), 1.0 - smoothstep(9.9, 11.4, m), m > 7.0);
}

// How far the leaves have turned to their autumn colour (September to mid-October).
fn leaf_turn(m: f32) -> f32 {
    return smoothstep(8.5, 10.3, m);
}

// A broadleaf's leaves through the year. `c`: their summer colour; `v`:
// a number (0 to 1) that differs from spray to spray, so that a tree
// turns spray by spray and not all in one tone. (An oak's: orange-brown
// to rust.)
fn season_leaf(c: vec3<f32>, v: f32) -> vec3<f32> {
    let m = globals.clock.y;
    // New leaves are pale and yellow-green.
    let o = c * mix(vec3<f32>(1.0), vec3<f32>(1.32, 1.28, 0.72), leaf_fresh(m));
    let turn = leaf_turn(m + (v - 0.5) * 0.9);
    if (turn <= 0.0) {
        return o;
    }
    var a = mix(vec3<f32>(0.50, 0.25, 0.045), vec3<f32>(0.34, 0.15, 0.045), v);
    // The last leaves to hang on are brown.
    a = mix(a, vec3<f32>(0.27, 0.15, 0.07), smoothstep(10.4, 11.4, m) * 0.7);
    return mix(o, a * clamp(dot(c, vec3<f32>(0.3, 0.6, 0.1)) / 0.14, 0.35, 2.2), turn);
}

// The summer colour of leaves.
const LEAF: vec3<f32> = vec3<f32>(0.075, 0.19, 0.045);

// Have the leaves gone from where `p` is (in ring `ring`'s window, in its
// cells)? In autumn a crown thins out a cube of 32 cm at a time, the
// same cubes for the mass that is drawn (mesh.wgsl) and for the rays
// (`trace`): fixed in the world, so that nothing of it changes from one
// frame to the next. `cover`: `leaf_cover` now.
fn leaf_gone(ring: u32, p: vec3<f32>, cover: f32) -> bool {
    let cell = i32(1u << ring);
    let cube = globals.window[ring].xyz * (2 * cell) + vec3<i32>(floor(p * f32(cell) / 32.0));
    var h = bitcast<u32>(cube.x) * 0x9E3779B1u ^ bitcast<u32>(cube.y) * 0x85EBCA77u ^ bitcast<u32>(cube.z) * 0xC2B2AE3Du;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    // (The mass is gone when three leaves in ten are left: the last are
    // single sprays. Its last cubes hung in a bare crown as dark flat
    // scraps, each a piece of its surface.)
    return f32((h ^ (h >> 15u)) >> 8u) / 16777216.0 >= (cover - 0.3) / 0.7;
}

// Grass through the year: straw-coloured from autumn, fresh green in spring.
fn season_grass(c: vec3<f32>) -> vec3<f32> {
    let m = globals.clock.y;
    let dry = grass_dry(m);
    let lum = dot(c, vec3<f32>(0.3, 0.6, 0.1));
    let o = mix(c, vec3<f32>(0.37, 0.30, 0.13) * (lum / 0.17), dry * 0.9);
    return o * mix(vec3<f32>(1.0), vec3<f32>(1.10, 1.18, 0.80), leaf_fresh(m) * (1.0 - dry));
}

fn albedo(material: u32) -> vec3<f32> {
    switch material {
        case 1u: { return season_grass(vec3<f32>(0.095, 0.235, 0.05)); }   // grass
        case 3u: { return vec3<f32>(0.42, 0.40, 0.37); }     // rock
        case 5u: { return vec3<f32>(0.62, 0.55, 0.40); }     // sand
        case 6u: { return vec3<f32>(0.90, 0.93, 0.98); }     // snow
        case 13u: { return vec3<f32>(0.285, 0.245, 0.20); }  // bark (Karst's)
        case 14u: { return season_leaf(LEAF, 0.5); }         // leaves
        case 15u: { return vec3<f32>(0.035, 0.10, 0.045); }  // needles (Karst's)
        default: { return vec3<f32>(1.0, 0.0, 1.0); }
    }
}

// Colour and strength of the main light: the sun by day, the moon at night.
fn sun_color() -> vec3<f32> {
    let s = globals.sun.y;
    if (globals.light.x > 0.5) {
        // (By how much of its face is lit: a thin crescent gives hardly any light.)
        return vec3<f32>(0.11, 0.15, 0.26) * 0.8 * smoothstep(-0.03, 0.15, s) * (0.04 + 0.96 * pow(globals.sky[0].w, 1.5));
    }
    // (In the cold half of the year the sun stays low and its light golden
    // for longer, and it is a little weaker.)
    let tint = mix(vec3<f32>(1.0, 0.45, 0.2), vec3<f32>(1.0, 0.91, 0.74), smoothstep(0.0, 0.45 + 0.35 * globals.light.w, s));
    return tint * 3.2 * globals.light.z * smoothstep(-0.03, 0.08, s);
}

// How much of the day it is, 0 to 1, by the sun's own height (even when the moon is the light).
fn daylight() -> f32 {
    return smoothstep(-0.15, 0.35, globals.light.y);
}

const STARLIGHT: f32 = 12.0;   // see `plain_sky`
// The plain sky in direction `d`: deep blue overhead, pale haze at the
// horizon, warm near a low sun, nearly black at night. What the sun's
// disc, the moon and the stars are drawn over (sky.wgsl), and, with
// `as_light`, what lights the ground. Under a closed deck of cloud it is
// the deck's underside. The clouds proper are drawn over this (`clouds`
// in sky.wgsl): this is what shows between them. From Karst.
fn plain_sky(d: vec3<f32>, as_light: bool) -> vec3<f32> {
    let sun_h = globals.light.y;
    let up = max(d.y, 0.0);
    // (Painted-background palette: a strong cobalt that pales to a light
    // blue, not to white, so snow stands out against it.)
    let zenith = vec3<f32>(0.035, 0.14, 0.58);
    let horizon = mix(vec3<f32>(0.95, 0.62, 0.38), vec3<f32>(0.42, 0.64, 0.95), smoothstep(0.0, 0.5, sun_h));
    var c = mix(horizon, zenith, pow(up, 0.42));
    if (d.y < 0.0) {
        c = mix(horizon, vec3<f32>(0.28, 0.27, 0.25), clamp(-d.y * 5.0, 0.0, 1.0));
    }
    // Under a closed deck the sky is its underside: grey, a little lighter
    // toward the horizon, about as bright as the blue was (a grey day is
    // not a dark one), darker under rain cloud and much darker under a storm.
    let closed = smoothstep(0.55, 0.97, globals.wx[0].x);
    let grey = mix(vec3<f32>(0.40, 0.43, 0.48), vec3<f32>(0.56, 0.58, 0.60), pow(1.0 - up, 3.0)) * mix(1.0, 0.62, globals.wx[0].y) * mix(1.0, 0.42, globals.wx[4].y);
    c = mix(c, grey, closed);
    // (The night sky is a little lighter under a full moon.)
    let moon_up = globals.sky[0].w * smoothstep(-0.05, 0.2, globals.sky[3].y);
    var dark = 0.012 * (1.0 + 0.6 * moon_up);
    if (as_light) {
        // As a light on the ground, a night sky gives twelve times what
        // it shows: the eye sees its way by starlight though the sky
        // looks black. So the land keeps its shapes on the darkest nights
        // and the sky stays dark. (Karst gives that only when no moon is
        // up, and under a moon what the sky shows: as the moon set, the
        // land went dark and then light again, lit another way. The
        // three colours of a picture added, on average, at 22 h, at
        // midnight as a half moon sets, and at 1 h: 33, 11, 31 that way;
        // 55, 39, 31 this way.)
        dark *= STARLIGHT;
    }
    c *= mix(dark, 1.0, daylight());
    // Glow around the sun (not through a closed deck).
    let sd = max(dot(d, globals.sun.xyz), 0.0);
    return c + sun_color() * (0.045 * pow(sd, 8.0) + 0.22 * pow(sd, 64.0)) * (1.0 - 0.7 * up) * (1.0 - closed);
}

// The camera's height above the lake.
fn cam_alt() -> f32 {
    return globals.clock.z;
}

// What is seen of `L`, `dist_cm` away toward `rd`, through the air: the
// blue of distance, more of it in the low air, and the haze (`hazed`).
const AIR_REACH: f32 = 260000.0;    // cm over which low air takes on most of the blue
fn fogged(L: vec3<f32>, rd: vec3<f32>, dist_cm: f32) -> vec3<f32> {
    let mid_alt = max(cam_alt() + 0.5 * rd.y * dist_cm, 0.0);
    let depth = dist_cm / AIR_REACH * (0.35 + 1.0 * exp(-mid_alt / 12000.0));
    // The air's own colour: the blue of the sky a third of the way up in
    // that direction (so it follows the hour), deepened toward violet.
    // (The sky behind it, at the horizon or above.)
    let behind = normalize(vec3<f32>(rd.x, max(rd.y, 0.0), rd.z) + vec3<f32>(0.0, 1e-4, 0.0));
    let flat = normalize(vec3<f32>(rd.x, 0.0, rd.z) + vec3<f32>(1e-5, 0.0, 0.0));
    let blue = plain_sky(normalize(flat + vec3<f32>(0.0, 0.45, 0.0)), false) * vec3<f32>(0.55, 0.66, 1.0);
    let air = mix(blue, plain_sky(behind, false), 1.0 - exp(-depth * 0.22));
    return hazed(mix(air, L, exp(-depth)), rd, dist_cm);
}

// How much of a medium that thins out with height (by e every `h` cm) a ray
// passes through: from height `a0`, climbing `dy` per cm, over `dist` cm.
fn through_layer(a0: f32, dy: f32, dist: f32, h: f32) -> f32 {
    let k = dy * dist / h;
    // (1 - exp(-k)) / k, also right for a level ray (k near 0) and bounded for a steeply falling one.
    let part = select((1.0 - exp(-k)) / k, 1.0 - 0.5 * k, abs(k) < 1e-3);
    return exp(-max(a0, 0.0) / h) * dist * min(part, 60.0);
}

// Fog, the haze of falling rain, and mist over the low ground, between the
// eye and something `dist_cm` away (the sky: a large number). All three
// lie low and thin out with height: fog and rain haze over 300 m, mist
// over 25 m. So a mountain top stands clear of the mist, a view down into
// the valley shows it as a white floor, and the sky straight up is hidden
// by thick fog only.
const FOG_TOP: f32 = 30000.0;
const MIST_TOP: f32 = 2500.0;
fn hazed(L: vec3<f32>, rd: vec3<f32>, dist_cm: f32) -> vec3<f32> {
    let fog = globals.wx[0].z;
    let mist = globals.wx[0].w;
    if (fog + mist <= 0.001) {
        return L;
    }
    let a0 = cam_alt();
    let dist = min(dist_cm, 6.0e6);
    let od = fog * fog * 5.0e-4 * through_layer(a0, rd.y, dist, FOG_TOP) + mist * 2.2e-4 * through_layer(a0, rd.y, dist, MIST_TOP);
    // Lit by the whole sky, and by the sun as far as the clouds let it
    // through; brighter toward the sun.
    let toward = max(dot(rd, globals.sun.xyz), 0.0);
    // (Half way from the zenith's colour to grey: droplets scatter all colours alike, and blue sky alone made it violet at dawn.)
    let zenith = plain_sky(vec3<f32>(0.0, 1.0, 0.0), false) * 1.15;
    let c = mix(zenith, vec3<f32>(dot(zenith, vec3<f32>(0.25, 0.6, 0.15))), 0.5) + sun_color() * globals.wx[3].w * (0.10 + 0.35 * toward * toward);
    return mix(c, L, exp(-od));
}


// (Half the light, then a curve that keeps the bright from burning out.)
fn shown(c: vec3<f32>) -> vec3<f32> {
    return c * 0.5 / (1.0 + c * 0.5);
}

// The light that is shown as `d` (not quite to white, where it has no end).
fn unshown(d: vec3<f32>) -> vec3<f32> {
    let c = min(d, vec3<f32>(0.98));
    return 2.0 * c / (1.0 - c);
}

// How much of the main light the land around sends back onto the ground
// (see `lit`). The sky's own light is less than half the plain tint the
// ground had before there was a sky (0.11, 0.23, 0.66 against 0.30, 0.50,
// 0.85 under the default sun): with it alone the unlit side of every
// grain of the ground was darker, the grain stood out more, and the
// ground shimmered more under a moving camera. Pixels changing by more
// than 24 levels for a step of 3.5 cm, in two views: 86 795 and 7 841
// with the sky's light alone; 64 876 and 5 717 with this; 62 998 and
// 5 582 before there was a sky.
const SENT_BACK: f32 = 0.2;

// The light off a surface of colour `colour` facing `n` that gets
// `sunlight` of the main light (0 to 1). `relief`: the way its finer
// relief faces there (`n` where there is none).
fn lit(colour: vec3<f32>, n: vec3<f32>, relief: vec3<f32>, sunlight: f32, open: f32) -> vec3<f32> {
    // The sky's light is a plain tint: the sky overhead and the sky low
    // down away from the sun, half and half, more of it on what faces up.
    let low = normalize(vec3<f32>(-globals.sun.x, 0.3, -globals.sun.z));
    let sky_light = 0.5 * (plain_sky(vec3<f32>(0.0, 1.0, 0.0), true) + plain_sky(low, true));
    // And the light the land around sends back, which nothing here
    // traces: a share of the main light, by how high it stands and how
    // much of it the clouds let through.
    let sent_back = sun_color() * max(globals.sun.y, 0.0) * globals.wx[3].w * SENT_BACK;
    // The relief shows in the shade too: the sky is brighter on the
    // sun's side, and so is the land that sends light back, so that
    // light comes more from half way between the zenith and the sun,
    // and falls on the relief by how it faces that way. (It fell on
    // the surface alone:
    // in a shadow every grain of the ground, every ridge of a bark, had
    // the same light, and the texture went flat.)
    let lighter = normalize(globals.sun.xyz * sign(globals.sun.y) + vec3<f32>(0.0, 1.0, 0.0));
    // (More or less by how much more the relief faces that way than
    // the surface, which leaves a surface's light what it was whichever
    // way it faces. As a share, as for the sun, a trunk's far side was
    // darker all over.)
    let grain = clamp(1.0 + dot(relief - n, lighter), 0.4, 1.6);
    // (And what faces away from there gets less of it: a trunk's far side is darker.)
    let side = mix(0.7, 1.0, smoothstep(-0.3, 0.7, dot(n, lighter)));
    return colour * (sun_color() * sunlight + (sky_light + sent_back) * open * (0.5 + 0.5 * n.y) * grain * side);
}

// The colour shown of that surface, `far` cm away toward `toward`.
fn shade(colour: vec3<f32>, n: vec3<f32>, sunlight: f32, far: f32, toward: vec3<f32>) -> vec3<f32> {
    return shown(fogged(lit(colour, n, n, sunlight, 1.0), toward, far));
}

// The size of a pixel (cm) between which leaf cards dissolve into the
// mass of foliage behind them, before their leaves are a pixel wide and
// sparkle (Karst's). mesh.wgsl drops the cards, light.wgsl's materials
// give the mass its full colour.
const LEAVES_GO: vec2<f32> = vec2<f32>(4.5, 7.5);

// What a ray met.
struct Hit {
    t: f32,              // how far along the ray (cm); negative: nothing
    ring: u32,
    at: vec3<f32>,       // where, in the ring's window, in its cells
    normal: vec3<f32>,   // of the side of the cube it came in by
    cell: u32,           // the surface cell it is in, among the nodes; NO_CELL: in a solid cube
    // The closest the ray came to a surface it did not meet, as a share of
    // how far it had gone by then: how wide a cone about it stays clear.
    clear: f32,
    steps: i32,          // how many steps it took (STEPS - 1: it ran out of them)
    leaves: f32,         // how much foliage it came through on the way (cm)
    leaf_from: f32,      // how far along it first came into foliage (cm)
    needles: f32,        // 1 if that foliage was needles
    // How far it went through solid on coming to where the rings hold
    // foliage, before any surface told it what the solid was (cm).
    unknown: f32,
};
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

// The leaves on a card, drawn as Karst draws them: mesh.wgsl draws them,
// and light.wgsl their shadows.

// A broadleaf's leaf (an oak's): half its width at `a`, from 0 at the
// stalk to 1 at the tip, in leaf lengths. Narrow at the stalk, widest
// past the middle, lobed.
fn leaf_half(a: f32) -> f32 {
    if (a <= 0.04 || a >= 1.0) {
        return 0.0;
    }
    return 0.40 * pow(a, 0.7) * sqrt(1.0 - a) * (0.78 + 0.22 * cos(a * 25.0));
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
fn leaf(d: vec2<f32>, dir: vec2<f32>, len: f32, blur: f32) -> f32 {
    let half = len * leaf_half(dot(d, dir) / len);
    return strip(half - abs(d.x * dir.y - d.y * dir.x), half, blur) * f32(half > 0.0);
}

// A card lies along a twig (the twig runs up its middle): leaves leave
// the twig alternately left and right, angled toward its tip, and one
// grows from the end. A thin line stands for the twig itself.
// How much of `uv` the spray covers, blurred over `blur` of the card's
// width: a card's own leaves with none (`shoot`), their shadow with as
// much as the sun's width makes it (`leaf_shade` in light.wgsl).
fn shoot_soft(uv: vec2<f32>, blur: f32) -> f32 {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    var covered = strip(0.010 - abs(p.x), 0.010, blur) * f32(p.y < 0.66);
    for (var k = 0; k < 5; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let foot = vec2<f32>(0.0, 0.04 + f32(k) * 0.125);
        covered = max(covered, leaf(p - foot, normalize(vec2<f32>(s * 0.80, 0.60)), 0.42, blur));
    }
    return max(covered, leaf(p - vec2<f32>(0.0, 0.62), vec2<f32>(0.0, 1.0), 0.38, blur));
}

fn shoot(uv: vec2<f32>) -> bool {
    return shoot_soft(uv, 0.0) > 0.5;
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

// The most steps a ray takes.
const STEPS: i32 = 512;
const NO_CELL: u32 = 0xFFFFFFFFu;

// How far a place in surface cell `cell` is from the surface, in `UNIT`s.
// A cell is one number here: the plane nearest to its corners
// (`Tree::for_rays` in octree.rs).
// xyz: how fast the distance changes across the cell along each axis; w: the distance at the cell's corner of least x, y and z.
fn plane(cell: u32) -> vec4<f32> {
    let word = nodes[cell];
    let f = vec2<f32>(vec2<u32>(word >> 8u, word >> 16u) & vec2<u32>(255u)) / 127.5 - 1.0;
    var n = vec3<f32>(f, 1.0 - abs(f.x) - abs(f.y));
    let fold = max(-n.z, 0.0);
    n = normalize(vec3<f32>(n.xy + select(vec2<f32>(fold), vec2<f32>(-fold), n.xy >= vec2<f32>(0.0)), n.z));
    let middle = (f32(word & 255u) / 127.5 - 1.0) * PLANE_REACH;
    return vec4<f32>(n, middle - 0.5 * (n.x + n.y + n.z)) * UNIT;
}

// Whether a material is a tree's foliage.
fn is_foliage(material: u32) -> bool {
    return material == LEAVES || material == NEEDLES;
}

// What surface cell `cell` is made of.
fn cell_material(cell: u32) -> u32 {
    return nodes[cell] >> 24u;
}

// What a ray from `start` (cm from the camera) toward `dir` meets first.
// It begins in ring `first`, and goes on in the next ring once it is
// `reach` of a ring's cells from where it started, or where the ring is
// not loaded: the further it has gone, the coarser what it is tested
// against.
//
// At each step it finds the cube of the octree it is in (octree.rs) and
// goes to where it leaves it: the largest empty cube, or a cell the surface
// passes through. There it is tested against the surface itself; or, with
// `cubes`, the cell counts as a whole cube if most of it is inside, which
// shows the cells as they are. `inside`: the foliage the ray starts in
// (14 leaves, 15 needles), or 0. `leaves_from`: how far along the ray
// the rings begin to hold foliage: what is before it is read from the
// foliage's own ring (`leaves_near`) by `sun_ray`, for the rays that
// nothing stopped. A ray that comes into that ring inside a mass does
// not know it: taken for a wall, the mass left dark stepped patches on
// the trunk and the ground. It is gone through as `unknown`. (`leaves_near` called from in
// here, only for the rays that get that far, made the light pass 11 ms
// for 3.7: the whole of it in every pixel's loop.)
fn trace(start: vec3<f32>, dir: vec3<f32>, first: u32, reach: f32, cone: f32, cubes: bool, inside: u32, leaves_from: f32) -> Hit {
    let span = CHUNK * f32(WIDTH);   // a window's width in cells
    // (Never quite along an axis: no division by nothing.)
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    var hit: Hit;
    hit.ring = first;
    hit.normal = -dir;
    hit.cell = NO_CELL;
    hit.clear = 1.0;
    var t = 0.0;
    // Where the ray left the last cell the surface passes through: how far it was from the surface there (in `UNIT`s), how fast that was changing (a cell of the way), and how far along.
    var left = vec3<f32>(0.0, 0.0, -1e9);
    // How many cells of solid it has come through since.
    var through = 0.0;
    // How much of their leaves the trees have, and the foliage the ray is in (0: none): that of the last surface it came to (what is solid behind it then is foliage too).
    let cover = leaf_cover(globals.clock.y);
    var leafy = inside;
    // (Whether the ray is still where no ring holds foliage.)
    var near_to_read = leaves_from > 0.0;
    var unsure = near_to_read;
    hit.unknown = 0.0;
    hit.leaves = 0.0;
    hit.leaf_from = 0.0;
    hit.needles = 0.0;
    for (var i = 0; i < STEPS; i++) {
        hit.steps = i;
        near_to_read = near_to_read && t < leaves_from;
        while (hit.ring + 1u < RINGS && t > reach * f32(1u << hit.ring)) {
            hit.ring += 1u;
        }
        let cell = f32(1u << hit.ring);
        let p = (start + dir * t) / cell + globals.eye_in_window[hit.ring].xyz;
        hit.t = t;
        hit.at = p;
        var root = MISSING;
        let chunk = vec3<u32>(p / CHUNK);
        if (all(p >= vec3<f32>(0.0)) && all(p < vec3<f32>(span))) {
            root = grid[(hit.ring * WIDTH + chunk.y) * WIDTH * WIDTH + chunk.z * WIDTH + chunk.x];
        }
        if (root == MISSING) {
            // Out of the ring's window, or not loaded yet: the next ring has it, coarser.
            hit.ring += 1u;
            if (hit.ring >= RINGS) {
                break;
            }
            continue;
        }
        if (root == SOLID && leafy == 0u) {
            return hit;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;
        var solid = root == SOLID;
        if (root != EMPTY && root != SOLID) {
            var node = 0u;
            for (var level = 0u; level < CHUNK_BITS; level++) {
                size *= 0.5;
                let upper = p >= corner + size;
                let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
                corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
                let word = nodes[root + 1u + node];
                if (((word >> child) & 1u) == 0u) {
                    break;   // an empty cube
                }
                if (((word >> (8u + child)) & 1u) == 1u) {
                    solid = true;
                    break;
                }
                let divided = word & ~(word >> 8u) & 0xFFu;
                node = (word >> 16u) + countOneBits(divided & ((1u << child) - 1u));
                if (size == 1.0) {
                    surface = root + 1u + (nodes[root] & 0x7FFFFFFFu) + node;
                }
            }
        }
        // To where it leaves the cube.
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        var across = max(min(out.x, min(out.y, out.z)), 0.0);
        if (near_to_read && !solid && surface == NO_CELL) {
            // (Through air, no further than where foliage begins to count:
            // an empty cube of a finer ring can reach far past it, and
            // the ray would come into the foliage's ring inside a mass.)
            across = min(across, (leaves_from - t) / cell);
        }
        var in_unknown = false;
        if (cubes || !(solid || surface != NO_CELL)) {
            leafy = 0u;
        } else {
            if (surface != NO_CELL) {
                let material = cell_material(surface);
                leafy = select(0u, material, is_foliage(material));
            }
            if (!near_to_read && unsure && leafy == 0u && surface == NO_CELL) {
                // Just come to where the rings hold foliage, and in solid:
                // a mass, or wood, or the ground? Nothing says until a
                // surface is met. It is gone through and noted, for
                // whoever knows what the ray was in to settle (`sun_ray`).
                hit.unknown += across * cell;
                solid = false;
                in_unknown = true;
            } else if (leafy != 0u) {
                // Foliage lets the ray by, and counts for nothing where it has lost its leaves.
                // (Nor before `leaves_from`, in a ring that holds some because the finer ones are not loaded: `leaves_near` counts that.)
                if (!near_to_read && !(leafy == LEAVES && cover < 1.0 && leaf_gone(hit.ring, p, cover))) {
                    if (hit.leaves == 0.0) {
                        hit.leaf_from = t;
                        hit.needles = f32(leafy == NEEDLES);
                    }
                    hit.leaves += across * cell * select(1.0, 0.5, surface != NO_CELL);
                    if (hit.leaves > LEAVES_DEEP) {
                        hit.t = -1.0;
                        return hit;
                    }
                }
                solid = false;
                surface = NO_CELL;
            }
        }
        // (Unsure only as long as it has been in such solid all the way since.)
        unsure = near_to_read || in_unknown;
        if (solid) {
            // A solid cell holds no distance. Come into straight from a
            // cell the surface passes through, with a cone about the
            // ray, the ray is taken to go on sinking as it was, and is
            // stopped when it is under the surface by the cone's radius,
            // or three cells into the solid: stopped at once, it cut a
            // shadow's soft edge where the ray was still nearly on the
            // surface, in teeth as large as the cells.
            let sunk = left.x + min(left.y, 0.0) * across;
            through += across;
            if (cone == 0.0 || through > 3.0 || abs(t - left.z) > 0.5 * cell || sunk * cell < -cone * UNIT * (t + across * cell)) {
                return hit;
            }
            hit.clear = min(hit.clear, sunk * cell / (UNIT * (t + across * cell)));
            left = vec3<f32>(sunk, left.y, t + (across + 0.01) * cell);
        }
        if (surface != NO_CELL) {
            hit.cell = surface;
            let d = plane(surface);
            if (cubes) {
                if (d.w + 0.5 * (d.x + d.y + d.z) < 0.0) {
                    return hit;
                }
            } else {
                // Is the ray under the surface anywhere on its way across the cell?
                // (Where it comes in and where it goes out: between the two the distance to a plane goes straight.)
                for (var k = 0; k < 2; k++) {
                    let f = clamp(p + step_dir * (across * f32(k)) - corner, vec3<f32>(0.0), vec3<f32>(1.0));
                    let above = dot(d.xyz, f) + d.w;
                    let clear = above * cell / (UNIT * max(t + across * cell * f32(k), 1e-3));
                    if (clear < -cone) {
                        return hit;
                    }
                    hit.clear = min(hit.clear, clear);
                    left = vec3<f32>(select(left.x, above, k == 0), above, 0.0);
                }
            }
            // (x was the distance coming in, y is the distance going out.)
            left = vec3<f32>(left.y, (left.y - left.x) / max(across, 1e-3), t + (across + 0.01) * cell);
            through = 0.0;
            hit.cell = NO_CELL;
        }
        // (And a hundredth of a cell beyond.)
        t += (across + 0.01) * cell;
        hit.normal = -sign(step_dir) * vec3<f32>(out == vec3<f32>(across));
    }
    hit.t = -1.0;
    return hit;
}

// By how many rings coarser than the foliage's own `leaves_near` goes
// through it: with cells of 32 cm it takes half the steps. A wood of
// 100, light pass: 7.5 to 7.7 ms for 8.5 to 8.8 in July, 14.8 to 15.0
// for 16.4 to 16.7 under the bare oaks of December (A B C C B A). On
// shaded ground 413 pixels are more than 24 levels off the ring's own
// cells, and two runs of one build 390 off each other. (Two rings
// coarser: 6.7 to 6.8 ms and 14.4 to 14.5; 503 pixels, and 20 843 off
// by more than 8 for 4 666.)
const NEAR_COARSER: u32 = 1u;

// The foliage a ray from `start` toward `dir` comes through in its first
// `upto` cm, read from the ring whose cells are as wide as the foliage's
// own (`FOLIAGE_CELL`): the rings with finer cells hold none of it. A
// mass has nothing finer than those cells in it, and written into the
// finer rings it was most of what a tree's octrees held (49.4 M numbers
// for 14.5 M, the oak from 7 m) and of what loading it took.
//
// `coarser`: by how many rings coarser than that it is read.
//
// x: how much foliage (cm); y: how far along it began; z: 1 if needles;
// w: the foliage the ray is in at `upto` (14, 15 or 0).
// In a cell its surface passes through, the share of the way that is
// under the surface counts, from the cell's corners: they are the
// foliage's own grid, the one the finer rings read it from.
fn leaves_near(start: vec3<f32>, dir: vec3<f32>, upto: f32, inside: u32, coarser: u32) -> vec4<f32> {
    let ring = u32(log2(FOLIAGE_CELL) + 0.5) + coarser;
    let cell = FOLIAGE_CELL * f32(1u << coarser);
    let span = CHUNK * f32(WIDTH);
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    let cover = leaf_cover(globals.clock.y);
    var found = vec3<f32>(0.0);
    var leafy = inside;
    var t = 0.0;
    for (var i = 0; i < 128 && t < upto; i++) {
        let p = (start + dir * t) / cell + globals.eye_in_window[ring].xyz;
        if (!(all(p >= vec3<f32>(0.0)) && all(p < vec3<f32>(span)))) {
            break;
        }
        let chunk = vec3<u32>(p / CHUNK);
        let root = grid[(ring * WIDTH + chunk.y) * WIDTH * WIDTH + chunk.z * WIDTH + chunk.x];
        if (root == MISSING) {
            break;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;
        var solid = root == SOLID;
        // (A chunk with no foliage in it, by the top bit of its first number, is gone by whole: all of the land where no tree stands.)
        if (root != EMPTY && root != SOLID && (nodes[root] >> 31u) == 1u) {
            var node = 0u;
            for (var level = 0u; level < CHUNK_BITS; level++) {
                size *= 0.5;
                let upper = p >= corner + size;
                let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
                corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
                let word = nodes[root + 1u + node];
                if (((word >> child) & 1u) == 0u) {
                    break;
                }
                if (((word >> (8u + child)) & 1u) == 1u) {
                    solid = true;
                    break;
                }
                let divided = word & ~(word >> 8u) & 0xFFu;
                node = (word >> 16u) + countOneBits(divided & ((1u << child) - 1u));
                if (size == 1.0) {
                    surface = root + 1u + (nodes[root] & 0x7FFFFFFFu) + node;
                }
            }
        }
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        let across = max(min(out.x, min(out.y, out.z)), 0.0);
        // (No further than `upto`.)
        let way = min(across * cell, upto - t);
        if (!(solid || surface != NO_CELL)) {
            leafy = 0u;
        } else {
            var share = 1.0;
            if (surface != NO_CELL) {
                let material = cell_material(surface);
                leafy = select(0u, material, is_foliage(material));
                if (leafy != 0u) {
                    // (The share of the way across it that is under its plane.)
                    let d = plane(surface);
                    let coming = dot(d.xyz, clamp(p - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                    let going = dot(d.xyz, clamp(p + step_dir * across - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                    share = clamp(max(-coming, 0.0) + max(-going, 0.0), 0.0, 1e9) / max(abs(coming) + abs(going), 1e-6);
                }
            }
            if (leafy != 0u && share > 0.0 && !(leafy == LEAVES && cover < 1.0 && leaf_gone(ring, p, cover))) {
                if (found.x == 0.0) {
                    found = vec3<f32>(0.0, t, f32(leafy == NEEDLES));
                }
                found.x += way * share;
            }
        }
        t += (across + 0.01) * cell;
    }
    return vec4<f32>(found, f32(leafy));
}

// Where a ray from a surface the mesh pass drew starts: `at` is where
// the surface is (cm from the camera) with a cell's width there, `n`
// the way it faces. BIAS cells off it: the triangles are not quite
// where the octree's surface is. The program writes it, from how far
// the simplified mesh may be off: mesh.rs. BIAS_COARSER is the same
// for every ring but the finest, whose meshes may be further off, and
// BIAS_FAR for the rings whose cells are FAR_CELL wide or wider,
// further still.
fn ray_start(at: vec4<f32>, n: vec3<f32>) -> vec3<f32> {
    return at.xyz + n * at.w * select(select(BIAS, BIAS_COARSER, at.w > 1.5), BIAS_FAR, at.w >= FAR_CELL - 0.5);
}

// A ray toward the sun stays in a ring for this many of the ring's cells,
// so that the steps a ray along a slope can take have an end. (With 160
// steps and no such rule, a slope in the shade of a low sun was lit in
// patches: its rays ran out of steps. At 128 cells, 48 pixels of that view
// differ from rays that go all the way in the finest ring; at 64, 92.)
const REACH: f32 = 128.0;
// How wide the sun is seen from the ground, from its middle to its edge
// (the tangent of 0.265 degrees).
const SUN: f32 = 0.004625;

// The ray toward the sun from a surface the mesh pass drew: `at` is where
// (cm from the camera) with a cell's width there, `n` the way it faces.
// `material`: what is there (a leaf's ray starts inside its foliage).
fn sun_ray(at: vec4<f32>, n: vec3<f32>, material: u32) -> Hit {
    // (In the ring whose cells are that wide.)
    let start = ray_start(at, n);
    let ring = u32(log2(at.w) + 0.5);
    let inside = select(0u, material, is_foliage(material));
    if (at.w >= FOLIAGE_CELL) {
        return trace(start, globals.sun.xyz, ring, REACH, SUN, false, inside, 0.0);
    }
    // From a ring finer than the foliage's: what foliage there is before
    // the ray has gone on to the foliage's ring is read from that ring,
    // and the ray counts it from there on.
    let coarse_from = REACH * FOLIAGE_CELL * 0.5;
    var ray = trace(start, globals.sun.xyz, ring, REACH, SUN, false, 0u, coarse_from);
    if (ray.t >= 0.0) {
        return ray;
    }
    let near = leaves_near(start, globals.sun.xyz, coarse_from, inside, NEAR_COARSER);
    if (ray.unknown > 0.0) {
        if (near.w == 0.0) {
            // (It was not foliage the ray came into the ring in: it is stopped there.)
            ray.t = coarse_from;
            return ray;
        }
        ray.leaves += ray.unknown;
        if (near.x == 0.0) {
            ray.leaf_from = coarse_from;
            ray.needles = f32(near.w == f32(NEEDLES));
        }
    }
    if (near.x > 0.0) {
        ray.leaves += near.x;
        ray.leaf_from = near.y;
        ray.needles = near.z;
    }
    return ray;
}

// How much of the sky's light gets to a surface the mesh pass drew (see
// `sun_ray`), under the foliage there is above it: the sky's light, and
// what the land sends back, were the same in a wood and in the open,
// and on a grey day, when there is no other light, nothing told one
// from the other.
//
// Three rays, straight up and leaning 45 degrees to two opposite sides,
// each for `SKY_UP` cm through the foliage of the ring whose cells are
// 1.28 m wide; each lets through what that depth of leaves does
// (`through_leaves`), and never less than `SKY_LEAST` gets there (0.3
// at first: a wood by day was not dark enough). Only
// foliage counts: not wood, nor the land. It is worked out for one
// pixel in four (first.wgsl) and changes slowly from place to place: a
// shade with no edge.
//
// What it costs, light pass, a wood of 100 from its edge in July: 5.00
// to 5.05 ms for 4.30 to 4.35 (A B B A). Five rays through cells of
// 64 cm: 6.36 to 6.46 ms, and 100 pixels more than 8 levels off this;
// worked out for every pixel: 12.1 ms.
// Standing, pixels that change by more than 4 levels from a frame to
// the next of one run (24 pairs, the middle one), in the wood in July
// and by a snowy fir: 162 and 1 510, for 142 and 1 183 without it
// (from 69 to 289 and from 454 to 4 698 among the pairs without it).
const SKY_COARSER: u32 = 3u;   // rings coarser than the foliage's own
const SKY_UP: f32 = 3000.0;
const SKY_LEAST: f32 = 0.15;
const SKY_RAYS: i32 = 3;
fn sky_open(at: vec4<f32>, n: vec3<f32>, material: u32) -> f32 {
    let start = ray_start(at, n);
    let inside = select(0u, material, is_foliage(material));
    var open = 0.0;
    for (var k = 0; k < SKY_RAYS; k++) {
        var dir = vec3<f32>(0.0, 1.0, 0.0);
        if (k > 0) {
            let a = f32(k) * 3.1415927 + 0.6;
            dir = normalize(vec3<f32>(cos(a), 1.0, sin(a)));
        }
        open += through_leaves(leaves_near(start, dir, SKY_UP, inside, SKY_COARSER).x);
    }
    return mix(SKY_LEAST, 1.0, open / f32(SKY_RAYS));
}

// How much of the sun that ray says gets there (0 to 1), but for the
// foliage it came through: that is `ray.leaves`, for `leaf_shade`.
fn sun_reaching(ray: Hit) -> f32 {
    return f32(ray.t < 0.0) * clamp(0.5 + 0.5 * ray.clear / SUN, 0.0, 1.0);
}
