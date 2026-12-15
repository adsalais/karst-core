// What every pass that draws the world shares: what it is told, the
// octrees, a ray through them, and the light. (The numbers shared with the
// program are put before this file by gpu.rs.)

struct Globals {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,          // xyz: toward the sun, w: not 0 for a ray toward it for every pixel
    // x: how far (in its cells) a ring hands over to the next, y: the share of
    // that distance at which the next begins to show, z: the last ring,
    // w: not 0 for the steps view.
    rings: vec4<f32>,
    // Where the eye is in each ring's window, in the ring's cells.
    eye_in_window: array<vec4<f32>, RINGS>,
    // Each ring's window: its first chunk.
    window: array<vec4<i32>, RINGS>,
    // The way the camera looks, and how far the picture reaches to its right and up at one unit ahead.
    forward: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,           // w: how wide a pixel is there
    // The main light, `sun` above: x: not 0 if it is the moon, y: the sine
    // of the sun's own height, z: the sun's strength at this time of year,
    // w: how far into winter (0 to 1).
    light: vec4<f32>,
    clock: vec4<f32>,        // x: seconds since the start, y: the month (0 to 12)
    // The night sky (sky.rs): the sky's own axes as directions in the world
    // (xyz of 0, 1, 2), toward the moon (3) and toward the sun as the sky
    // has it (4). w of 0: how much of the moon's face is lit, of 1 and 2: how
    // strong tonight's meteor shower is and which, of 3: the moon's size.
    sky: array<vec4<f32>, 5>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
// The chunks' octrees (octree.rs), and for every chunk of every ring's
// window where its octree is (`Streamer::grid`).
@group(0) @binding(1) var<storage, read> nodes: array<u32>;
@group(0) @binding(2) var<storage, read> grid: array<u32>;

// The seasons, from Karst. (Of what the month changes there, the grass's
// colour is all that is here yet: the rest is of the blades, the flowers,
// the trees and their fallen leaves, and the weather.)

// How dry the grass is: green in summer, straw by November, and green again
// from March to mid-May.
fn grass_dry(m: f32) -> f32 {
    return select(1.0 - smoothstep(2.0, 4.3, m), smoothstep(8.0, 11.5, m), m > 6.0);
}

// How new the leaves are: small, pale and yellow-green in April.
fn leaf_fresh(m: f32) -> f32 {
    return 1.0 - smoothstep(3.2, 4.8, m);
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
// `as_light`, what lights the ground. From Karst, without its weather.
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
    // Glow around the sun.
    let sd = max(dot(d, globals.sun.xyz), 0.0);
    return c + sun_color() * (0.045 * pow(sd, 8.0) + 0.22 * pow(sd, 64.0)) * (1.0 - 0.7 * up);
}

// (Half the light, then a curve that keeps the bright from burning out.)
fn shown(c: vec3<f32>) -> vec3<f32> {
    return c * 0.5 / (1.0 + c * 0.5);
}

// The colour shown of a surface of colour `colour` facing `n`, `far` cm
// away toward `toward`, that gets `sunlight` of the main light (0 to 1).
fn shade(colour: vec3<f32>, n: vec3<f32>, sunlight: f32, far: f32, toward: vec3<f32>) -> vec3<f32> {
    // The sky's light is a plain tint: the sky overhead and the sky low
    // down away from the sun, half and half, more of it on what faces up.
    let low = normalize(vec3<f32>(-globals.sun.x, 0.3, -globals.sun.z));
    let sky_light = 0.5 * (plain_sky(vec3<f32>(0.0, 1.0, 0.0), true) + plain_sky(low, true));
    let light = sun_color() * sunlight + sky_light * (0.5 + 0.5 * n.y);
    // (The distance takes the colour of the sky behind it, at the horizon or above.)
    let behind = normalize(vec3<f32>(toward.x, max(toward.y, 0.0), toward.z) + vec3<f32>(0.0, 1e-4, 0.0));
    return shown(mix(plain_sky(behind, false), colour * light, exp(-far / 400000.0)));
}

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
};
// The most steps a ray takes.
const STEPS: i32 = 512;
const NO_CELL: u32 = 0xFFFFFFFFu;

// How far the eight corners of surface cell `cell` are from the surface,
// in `UNIT`s: corners 0 to 3, then 4 to 7 (bits: 1 for x, 2 for y, 4 for z).
fn corners(cell: u32) -> array<vec4<f32>, 2> {
    let a = nodes[cell];
    let b = nodes[cell + 1u];
    let c = nodes[cell + 2u];
    return array<vec4<f32>, 2>(vec4<f32>(vec4<u32>(a, a >> 10u, a >> 20u, b) & vec4<u32>(1023u)) - 512.0, vec4<f32>(vec4<u32>(b >> 10u, b >> 20u, c, c >> 10u) & vec4<u32>(1023u)) - 512.0);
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
// shows the cells as they are.
fn trace(start: vec3<f32>, dir: vec3<f32>, first: u32, reach: f32, cone: f32, cubes: bool) -> Hit {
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
    for (var i = 0; i < STEPS; i++) {
        hit.steps = i;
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
        if (root == SOLID) {
            return hit;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;
        var solid = false;
        if (root != EMPTY) {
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
                    surface = root + 1u + nodes[root] + 3u * node;
                }
            }
        }
        // To where it leaves the cube.
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        let across = max(min(out.x, min(out.y, out.z)), 0.0);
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
            let d = corners(surface);
            if (cubes) {
                if (dot(d[0] + d[1], vec4<f32>(1.0)) < 0.0) {
                    return hit;
                }
            } else {
                // Is the ray under the surface anywhere on its way across the cell?
                for (var k = 0; k < 4; k++) {
                    let f = clamp(p + step_dir * (across * f32(k) / 3.0) - corner, vec3<f32>(0.0), vec3<f32>(1.0));
                    let along_x = mix(vec4<f32>(d[0].x, d[0].z, d[1].x, d[1].z), vec4<f32>(d[0].y, d[0].w, d[1].y, d[1].w), f.x);
                    let along_y = mix(along_x.xz, along_x.yw, f.y);
                    let above = mix(along_y.x, along_y.y, f.z);
                    let clear = above * cell / (UNIT * max(t + across * cell * f32(k) / 3.0, 1e-3));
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

// (A ray toward the sun starts BIAS cells off the surface: the triangles
// are not quite where the octree's surface is. The program writes it,
// from how far the simplified mesh may be off: mesh.rs.)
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
fn sun_ray(at: vec4<f32>, n: vec3<f32>) -> Hit {
    // (In the ring whose cells are that wide.)
    return trace(at.xyz + n * at.w * BIAS, globals.sun.xyz, u32(log2(at.w) + 0.5), REACH, SUN, false);
}

// How much of the sun that ray says gets there (0 to 1).
fn sun_reaching(ray: Hit) -> f32 {
    return f32(ray.t < 0.0) * clamp(0.5 + 0.5 * ray.clear / SUN, 0.0, 1.0);
}
