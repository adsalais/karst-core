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

const SKY: vec3<f32> = vec3<f32>(0.30, 0.50, 0.85);

// Does a ray from `start` (cm from the camera) toward `dir` get out of the
// world without meeting anything solid? It begins in ring `first`, and goes
// on in the next ring wherever it leaves one's window: the further from
// where it started, the coarser the voxels it is tested against.
//
// At each step it finds the largest empty cube it is in (a whole chunk, or a
// cube of its octree) and goes to where it leaves it.
fn reaches_the_sky(start: vec3<f32>, dir: vec3<f32>, first: u32) -> bool {
    let span = CHUNK * f32(WIDTH);   // a window's width in cells
    // (Never quite along an axis: no division by nothing.)
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    var ring = first;
    var t = 0.0;
    for (var i = 0; i < 160; i++) {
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
        if (root != EMPTY) {
            var node = root;
            for (var level = 0u; level < CHUNK_BITS; level++) {
                size *= 0.5;
                let upper = p >= corner + size;
                let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
                corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
                let word = nodes[node];
                if (((word >> child) & 1u) == 0u) {
                    break;   // an empty cube
                }
                if (((word >> (8u + child)) & 1u) == 1u) {
                    return false;
                }
                let mixed = word & ~(word >> 8u) & 0xFFu;
                node = root + (word >> 16u) + countOneBits(mixed & ((1u << child) - 1u));
            }
        }
        // Out of the empty cube, and a hundredth of a cell beyond.
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        t += (max(min(out.x, min(out.y, out.z)), 0.0) + 0.01) * cell;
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
        // (From a cell and a half off the surface: the voxels are not quite where the mesh is.)
        let cell = v.ring.y;
        sunlight *= f32(reaches_the_sky(v.rel + n * cell * 1.5, sun, u32(v.ring.x)));
    }
    let light = vec3<f32>(1.0, 0.95, 0.85) * 3.0 * sunlight + SKY * (0.5 + 0.5 * n.y);
    var c = albedo(v.material) * light;
    // The blue of distance.
    c = mix(SKY * 1.6, c, exp(-length(v.rel) / 400000.0));
    // (Half the light, then a curve that keeps the bright from burning out.)
    c *= 0.5;
    return vec4<f32>(c / (1.0 + c), 1.0);
}
