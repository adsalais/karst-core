// Draws the chunks' meshes, lit by the sun and the sky. (octree.wgsl comes
// before this file: what is drawn into, the octrees, the rays.)

// How far off the surface a ray toward the sun starts, in cells.
const BIAS: f32 = 0.25;
// A ray toward the sun stays in a ring for this many of the ring's cells,
// so that the steps a ray along a slope can take have an end. (With 160
// steps and no such rule, a slope in the shade of a low sun was lit in
// patches: its rays ran out of steps. At 128 cells, 48 pixels of that view
// differ from rays that go all the way in the finest ring; at 64, 92.)
const REACH: f32 = 128.0;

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
    var sunlight = max(dot(n, globals.sun.xyz), 0.0);
    if (sunlight > 0.0) {
        // (From a little off the surface: the triangles are not quite where the octree's surface is.)
        sunlight *= f32(trace(v.rel + n * v.ring.y * BIAS, globals.sun.xyz, u32(v.ring.x), REACH, false).t < 0.0);
    }
    return vec4<f32>(shade(albedo(v.material), n, sunlight, length(v.rel)), 1.0);
}
