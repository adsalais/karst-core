// What every pass that draws the world is told, and the octrees. (The
// numbers shared with the program are put before this file by pipelines.rs,
// and after it seasons.wgsl, air.wgsl, leaves.wgsl and rays.wgsl: every
// such pass has them all.)

// Where a piece of a cut tree is against where it grew (told.rs, `PieceFrame`).
struct PieceFrame {
    turn: mat3x3<f32>,   // about the foot of its tree
    at: vec4<f32>,       // xyz: where that foot (its whole cm) has got to, from the camera (cm), w: the number its cells tell it by (`told_by`), 0 on its way down
    foot: vec4<i32>,     // where the foot was in the world, in whole cm
    lo: vec4<f32>,       // the box it lies in, from the camera (cm); w: how much of one that fades is gone
    hi: vec4<f32>,
};

struct Globals {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,          // xyz: toward the sun, w: 0
    // Where the eye is in each ring's window, in the ring's cells, and how far from it (cm) the ring hands over to the next.
    eye_in_window: array<vec4<f32>, RINGS>,
    // How fast a crown changes with distance in each ring (`crown_pixel` in mesh.wgsl), and how much faster past the ring's end and before its beginning; w: where it begins (cm).
    crown: array<vec4<f32>, RINGS>,
    // Each ring's window: its first chunk; w: how many chunks wide it is each way (the same for all of them).
    window: array<vec4<i32>, RINGS>,
    // The way the camera looks, and how far the picture reaches to its right and up at one unit ahead.
    forward: vec4<f32>,      // (w, and right's: how far aside this frame is drawn, in the picture's -1 to 1)
    right: vec4<f32>,
    up: vec4<f32>,           // w: how wide a pixel is there
    // The main light, `sun` above: x: not 0 if it is the moon, y: the sine
    // of the sun's own height, z: the sun's strength at this time of year,
    // w: how far into winter (0 to 1).
    light: vec4<f32>,
    clock: vec4<f32>,        // x: seconds (starting again from 0 every `CLOCK_TURN`), y: the month (0 to 12), z: how high the eye is above the lake (cm), w: not 0 (the viewer): every ground is shown as this one
    // The night sky (sky.rs): the sky's own axes as directions in the world
    // (xyz of 0, 1, 2), toward the moon (3) and toward the sun as the sky
    // has it (4). w of 0: how much of the moon's face is lit, of 1 and 2: how
    // strong tonight's meteor shower is and which, of 3: the moon's size.
    sky: array<vec4<f32>, 5>,
    // The weather where the camera is (weather.rs; over the land round it: `sky_over` in sky.wgsl), twenty rows. Heights are above the sea, or the lake.
    // 0: share of the sky under low cloud, rain or snow (0 to 1), fog, mist over low ground;
    // 1: temperature at the sea's level (C), how wet the ground is, how far the lake is frozen, lightning's brightness now;
    // 2: the clouds' base and the layer's depth (cm); the lowest base and the highest top on the map (cm);
    // 3: their kind (0 layer, 0.5 heaps, 1 storm towers), their density, the high cirrus, the mean share of sunlight they let through;
    // 4: the lightning's foot from the camera (x, -, z; cm) with storminess in y, and its seed (-1: none) in w;
    // 5: how far rain is blown sideways per cm of fall (x, z), strength of sun rays in the haze, lightning held a few frames;
    // 6: the weather's number (0 clear to 1 storm), its word, how much of a blizzard it is here, how much higher up the snow is as deep for each cm to the north;
    // 7, and xy of 8: where the camera is in the three layings of the clouds' outlines (`OUTLINES` in weather.rs); zw of 8: and in the map of the sky (cm);
    // 9: where the camera is in the pattern of the clouds' billows (x, z) and of the cirrus (x, z);
    // 10: the temperature at the eye, dust in the air, how high the valleys lie here (cm), the most rain anywhere on the map.
    // 11: the most fog in banks anywhere on the map, between which heights they lie (cm), how milky the distance is (-1 in a desert, 1 over wet warm land);
    // 12: hard frost, northern lights, ice in the high air (halos), fireflies;
    // 13: where the camera is in the pattern of the banks (x, z), and where the wind goes (x, z);
    // 14 to 19: the nearest volcanoes, two rows each (`volcanoes` in weather.rs).
    wx: array<vec4<f32>, 20>,
    // The snow lying (cm) at sixteen heights above the lake, BAND_CM apart.
    snow: array<vec4<f32>, 4>,
    // The exposure (meter.wgsl): x: not 0 if it follows the picture, y: not 0 if it does so at once. z: not 0 for the steps view.
    meter: vec4<f32>,
    // The rays toward the sun (first.wgsl): xy: one for a pixel in so
    // many across the picture and down (`ray_pixel`), z: the layer of
    // `first` they are in. And of the frame before, whose rays light.wgsl
    // reads again: its view, how far the eye has come since (cm), and w 0
    // if it had none.
    rays: vec4<i32>,
    before: mat4x4<f32>,
    moved: vec4<f32>,
    // How each piece of a cut tree on its way down is turned about the
    // foot of the tree it grew on (falling.rs, `turned` in mesh.wgsl).
    // And after those, the pieces that lie nearest: `framed` below.
    frames: array<PieceFrame, BODIES + LYING>,
    // The box in which the land already shows what a hole left of a tree, from the camera (cm): `fs_loose` in mesh.wgsl. w of the first: how much lower along each axis the surface of its chunks may lie.
    first_lo: vec4<f32>,
    first_hi: vec4<f32>,
    // What takes a place on each piece on its way down to where it was in the frame before, both from the camera as it then was.
    was: array<mat4x4<f32>, BODIES>,
    dived: vec4<f32>,   // x: how deep the eye is under water (cm), 0: it is not; yzw: where the rivers' places are counted from, from the camera (cm)
};
@group(0) @binding(0) var<uniform> globals: Globals;

// What a cell or a vertex says it is made of (`terrain::framed`): x its
// material, y the number of the piece of a cut tree it is of, or 0.
fn told_by(said: u32) -> vec2<u32> {
    if (said < 64u) {
        return vec2<u32>(said, 0u);
    }
    let n = said - select(64u, 65u, said >= 128u);
    var grows = GROWS;
    return vec2<u32>(grows[n % GROWS_COUNT], 1u + n / GROWS_COUNT);
}

// Which of `Globals.frames` is that of a surface `at` from the camera
// that is of piece `piece`: one that lies, or past FRAMES one on its way
// down. -1 if it is of none, or its frame is not told. `cell`: a cell's
// width there: what is made of coarse cells sticks out of its box.
fn frame_of(piece: u32, at: vec3<f32>, cell: f32) -> i32 {
    if (piece == 0u) {
        return -1;
    }
    if (piece > FRAMES) {
        return i32(piece - FRAMES) - 1;
    }
    for (var i = BODIES; i < BODIES + LYING; i++) {
        let number = u32(globals.frames[i].at.w);
        if (number == 0u) {
            break;
        }
        if (number == piece && all(at >= globals.frames[i].lo.xyz - 2.0 * cell - CARD_OUT) && all(at <= globals.frames[i].hi.xyz + 2.0 * cell + CARD_OUT)) {
            return i32(i);
        }
    }
    return -1;
}

// Where a place was as the tree grew, from `PieceFrame.foot` (cm).
fn as_grown(frame: i32, at: vec3<f32>) -> vec3<f32> {
    return (at - globals.frames[frame].at.xyz) * globals.frames[frame].turn;
}

// The chunks' octrees (octree.rs), and for every chunk of every ring's
// window where its octree is (`Streamer::grids`; `in_grid`).
@group(0) @binding(1) var<storage, read> nodes: array<u32>;
@group(0) @binding(2) var<storage, read> grid: array<u32>;
// What moves (movers.rs): how many shapes, then from MOVER on each one's
// MOVER numbers (`tell_movers` in pieces.rs), then their boxes
// and triangles.
@group(0) @binding(3) var<storage, read> movers: array<u32>;

// The pixel that has the ray toward the sun, of the `square`th so many
// across and down. Not the same one in each square: with the first of
// each, the rays were on every second row and column at one in four, and
// a shadow a pixel high was seen along its whole length or not at all,
// by how it fell: the shadow of a thin stem ran together into a smudge
// that slid along the ground as the camera moved. By their squares'
// places every row and column has its share of them.
fn ray_pixel(square: vec2<i32>) -> vec2<i32> {
    let step = globals.rays.xy;
    return square * step + square.yx % step;
}

// How many chunks wide each ring's window is. (Told, not written into the
// shaders: it changes while the game runs, `Streamer::refit`.)
fn window_wide() -> u32 {
    return u32(globals.window[0].w);
}

// The place in `grid` of a chunk of a ring's window, counted from its first.
fn in_grid(ring: u32, chunk: vec3<u32>) -> u32 {
    let wide = window_wide();
    return ((ring * wide + chunk.z) * wide + chunk.x) * wide + chunk.y;
}

// A number that says nothing of the one it is made from.
fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

// A direction from two numbers, -1 to 1: the eight faces of an
// octahedron laid flat, z up.
fn unfolded(f: vec2<f32>) -> vec3<f32> {
    let up = 1.0 - abs(f.x) - abs(f.y);
    let fold = max(-up, 0.0);
    return normalize(vec3<f32>(f + select(vec2<f32>(fold), vec2<f32>(-fold), f >= vec2<f32>(0.0)), up));
}

// A pattern of numbers from 0 to 1 over the pixels, each unlike those beside it.
fn dither(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

// How much a river falls (0 to 1) at a corner of its pieces, by what that is told: how white, how much it was made to fall, how it rises for each cm (below 0).
// Which way a river runs (x, z), from the way to its left bank. (x goes west and z south. Once it was the other way round, and torrents ran uphill.)
fn downstream(aside: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(aside.y, -aside.x);
}

fn much_falls(looks: vec3<f32>) -> f32 {
    return max(looks.y, smoothstep(0.7, 1.8, -looks.z));
}

// The steepest waves too small to be seen that a river tells of (the mean of their slopes, squared, and its root).
const RUFFLED: f32 = 0.35;

// What a river tells beside how far off it is, in one number that is whole: how much air is beaten into it, how ruffled it is, how much it falls, and how far the bed or the
// wall there is under it at all, gaps in it or not (0 to 1 each, but for `ruffled`). All go over from running to falling water without a step: where one of them began at once there was a line along the lip.
fn river_packed(air: f32, ruffled: f32, falls: f32, covers: f32) -> f32 {
    let q = floor(clamp(vec4<f32>(air, ruffled / RUFFLED, falls, covers), vec4<f32>(0.0), vec4<f32>(1.0)) * vec4<f32>(63.0, 255.0, 63.0, 15.0) + 0.5);
    return q.x + 64.0 * (q.y + 256.0 * (q.z + 64.0 * q.w));
}

fn river_told(packed_: f32) -> vec4<f32> {
    let q = u32(max(packed_, 0.0));
    return vec4<f32>(f32(q & 63u) / 63.0, f32((q >> 6u) & 255u) / 255.0 * RUFFLED, f32((q >> 14u) & 63u) / 63.0, f32((q >> 20u) & 15u) / 15.0);
}
