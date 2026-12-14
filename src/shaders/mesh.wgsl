// Draws the chunks' meshes, lit by the sun and the sky.

struct Globals {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,          // xyz: toward the sun
    // x: how far (in cells) a ring hands over to the next, y: the share of
    // that distance at which the next begins to show, z: the last ring.
    rings: vec4<f32>,
    // Where the eye is in each ring's window, in the ring's cells.
    eye_in_window: array<vec4<f32>, RINGS>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
// The chunks' octrees, and for every chunk of every ring's window where its
// octree is (world.rs, octree.rs).
@group(0) @binding(1) var<storage, read> nodes: array<u32>;
@group(0) @binding(2) var<storage, read> grid: array<u32>;

struct VIn {
    @location(0) pos: vec3<f32>,     // cells, from the chunk's corner
    @location(1) normal: vec4<f32>,  // w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the chunk's corner from the camera (cm), w: a cell's width (cm)
    @location(3) ring: vec4<f32>,    // x: the chunk's ring, y: 1 if it stands in for the ring before
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) ring: vec3<f32>,   // the ring, a cell's width, 1 if it stands in for the ring before
};

@vertex
fn vs(v: VIn) -> VOut {
    var o: VOut;
    o.rel = v.chunk.xyz + v.pos * v.chunk.w;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = v.normal.xyz;
    o.material = u32(round(v.normal.w * 127.0));
    o.ring = vec3<f32>(v.ring.x, v.chunk.w, v.ring.y);
    return o;
}

fn albedo(material: u32) -> vec3<f32> {
    switch material {
        case 1u: { return vec3<f32>(0.095, 0.235, 0.05); }   // grass
        case 3u: { return vec3<f32>(0.42, 0.40, 0.37); }     // rock
        case 5u: { return vec3<f32>(0.62, 0.55, 0.40); }     // sand
        case 6u: { return vec3<f32>(0.90, 0.93, 0.98); }     // snow
        default: { return vec3<f32>(1.0, 0.0, 1.0); }
    }
}

// How far off the surface a ray starts, in cells.
const BIAS: f32 = 0.25;
const SKY: vec3<f32> = vec3<f32>(0.30, 0.50, 0.85);

// Does a ray from `start` (cm from the camera) toward `dir` get out of the
// world without meeting anything solid? It begins in ring `first`, and goes
// on in the next ring wherever it leaves one's window: the further from
// where it started, the coarser the voxels it is tested against.
//
// At each step it finds the cube of the octree it is in (octree.rs) and
// goes to where it leaves it: the largest empty cube, or a cell the surface
// passes through, where it is tested against the surface itself.
const NO_CELL: u32 = 0xFFFFFFFFu;
const REACH: f32 = 128.0;
fn reaches_the_sky(start: vec3<f32>, dir: vec3<f32>, first: u32) -> bool {
    let span = CHUNK * f32(WIDTH);   // a window's width in cells
    // (Never quite along an axis: no division by nothing.)
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    var ring = first;
    var t = 0.0;
    for (var i = 0; i < 512; i++) {
        // The further it has gone, the coarser the ring it is tested in:
        // it stays in a ring for `REACH` of the ring's cells, so that the
        // steps a ray along a slope can take have an end. (With 160 steps
        // and no such rule, a slope in the shade of a low sun was lit in
        // patches: its rays ran out of steps. At 128 cells, 48 pixels of
        // that view differ from rays that go all the way in the finest
        // ring; at 64, 92.)
        while (ring + 1u < RINGS && t > REACH * f32(1u << ring)) {
            ring += 1u;
        }
        let cell = f32(1u << ring);
        let p = (start + dir * t) / cell + globals.eye_in_window[ring].xyz;
        if (any(p < vec3<f32>(0.0)) || any(p >= vec3<f32>(span))) {
            ring += 1u;
            if (ring >= RINGS) {
                return true;
            }
            continue;
        }
        let chunk = vec3<u32>(p / CHUNK);
        let root = grid[(ring * WIDTH + chunk.y) * WIDTH * WIDTH + chunk.z * WIDTH + chunk.x];
        if (root == MISSING) {
            // Not loaded yet: the next ring has it, coarser.
            ring += 1u;
            if (ring >= RINGS) {
                return true;
            }
            continue;
        }
        if (root == SOLID) {
            return false;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;   // the surface cell it is in, if it is in one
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
                    return false;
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
        if (surface != NO_CELL) {
            // In a cell the surface passes through: is the ray under the surface anywhere on its way across?
            let a = nodes[surface];
            let b = nodes[surface + 1u];
            let c = nodes[surface + 2u];
            let low = vec4<f32>(vec4<u32>(a, a >> 10u, a >> 20u, b) & vec4<u32>(1023u)) - 512.0;         // corners 0 to 3: y low
            let high = vec4<f32>(vec4<u32>(b >> 10u, b >> 20u, c, c >> 10u) & vec4<u32>(1023u)) - 512.0;   // corners 4 to 7
            for (var k = 0; k < 4; k++) {
                let f = clamp(p + step_dir * (across * f32(k) / 3.0) - corner, vec3<f32>(0.0), vec3<f32>(1.0));
                // (Corner bits: 1 for x, 2 for y, 4 for z.)
                let along_x = mix(vec4<f32>(low.x, low.z, high.x, high.z), vec4<f32>(low.y, low.w, high.y, high.w), f.x);
                let along_y = mix(along_x.xz, along_x.yw, f.y);
                if (mix(along_y.x, along_y.y, f.z) < 0.0) {
                    return false;
                }
            }
        }
        // (And a hundredth of a cell beyond.)
        t += (across + 0.01) * cell;
    }
    return true;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    // The hand-over between rings: round the distance both are drawn, and
    // each pixel takes one of them by a fixed fine pattern whose mix shifts
    // with distance.
    let far = max(abs(v.rel.x), max(abs(v.rel.y), abs(v.rel.z)));
    let pattern = fract(52.9829189 * fract(dot(v.clip.xy, vec2<f32>(0.06711056, 0.00583715))));
    let out_at = globals.rings.x * v.ring.y;
    if (v.ring.x < globals.rings.z && pattern < smoothstep(out_at * globals.rings.y, out_at, far)) {
        discard;   // this far out, the next ring is drawn
    }
    // (Not where the ring before has not all arrived yet: there this one is drawn in its place.)
    if (v.ring.x > 0.0 && v.ring.z == 0.0) {
        // (The ring before this one: cells half as wide.)
        let in_at = out_at * 0.5;
        // The two rings' surfaces are not at exactly the same distance, so
        // their tests can disagree by a hair: the small margin makes both
        // draw such a pixel rather than neither.
        let share = smoothstep(in_at * globals.rings.y, in_at, far);
        if (pattern >= share + select(0.0, 0.04, share > 0.0)) {
            discard;   // this close in, the ring before is drawn
        }
    }
    let n = normalize(v.normal);
    let sun = globals.sun.xyz;
    var sunlight = max(dot(n, sun), 0.0);
    if (sunlight > 0.0) {
        // (From a little off the surface: the triangles are not quite where the octree's surface is.)
        sunlight *= f32(reaches_the_sky(v.rel + n * v.ring.y * BIAS, sun, u32(v.ring.x)));
    }
    let light = vec3<f32>(1.0, 0.95, 0.85) * 3.0 * sunlight + SKY * (0.5 + 0.5 * n.y);
    var c = albedo(v.material) * light;
    // The blue of distance.
    c = mix(SKY * 1.6, c, exp(-length(v.rel) / 400000.0));
    // (Half the light, then a curve that keeps the bright from burning out.)
    c *= 0.5;
    return vec4<f32>(c / (1.0 + c), 1.0);
}
