// What every pass that draws the world is told, and the octrees. (The
// numbers shared with the program are put before this file by gpu.rs,
// and after it seasons.wgsl, air.wgsl, leaves.wgsl and rays.wgsl: every
// such pass has them all.)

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
    // The weather (weather.rs), eight rows:
    // 0: share of the sky under low cloud, rain or snow (0 to 1), fog, mist over low ground;
    // 1: temperature at the lake (C), how wet the ground is, how far the lake is frozen, lightning's brightness now;
    // 2: where the camera is in the pattern of the clouds' outlines (x, z, cm: see `CLOUD_LARGE` in weather.rs), their base above the lake and the layer's depth (cm);
    // 3: their kind (0 layer, 0.5 heaps, 1 storm towers), their density, the high cirrus, the mean share of sunlight they let through;
    // 4: the lightning's foot from the camera (x, -, z; cm) with storminess in y, and its seed (-1: none) in w;
    // 5: how far rain is blown sideways per cm of fall (x, z), strength of sun rays in the haze, lightning held a few frames;
    // 6: the weather's number (0 clear to 1 storm), its word, how much of a blizzard it is here;
    // 7: where the camera is in the pattern of the clouds' billows (x, z) and of the cirrus (x, z).
    wx: array<vec4<f32>, 8>,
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
    // foot of the tree it grew on (fall.rs, `turned` in mesh.wgsl).
    bodies: array<mat3x3<f32>, BODIES>,
    // The box in which the land already shows what a hole left of a tree, from the camera (cm): `fs_loose` in mesh.wgsl. w of the first: how much lower along each axis the surface of its chunks may lie.
    first_lo: vec4<f32>,
    first_hi: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
// The chunks' octrees (octree.rs), and for every chunk of every ring's
// window where its octree is (`Streamer::grids`; `in_grid`).
@group(0) @binding(1) var<storage, read> nodes: array<u32>;
@group(0) @binding(2) var<storage, read> grid: array<u32>;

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
