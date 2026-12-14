// Draws the chunks' meshes, lit by the sun and the sky.

struct Globals {
    view_proj: mat4x4<f32>,
    sun: vec4<f32>,          // xyz: toward the sun
    // x: how far (in cells) a ring hands over to the next, y: the share of
    // that distance at which the next begins to show, z: the last ring.
    rings: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

struct VIn {
    @location(0) pos: vec3<f32>,     // cells, from the chunk's corner
    @location(1) normal: vec4<f32>,  // w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the chunk's corner from the camera (cm), w: a cell's width (cm)
    @location(3) ring: vec4<f32>,    // x: the chunk's ring
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) ring: vec2<f32>,   // the ring, a cell's width
};

@vertex
fn vs(v: VIn) -> VOut {
    var o: VOut;
    o.rel = v.chunk.xyz + v.pos * v.chunk.w;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = v.normal.xyz;
    o.material = u32(round(v.normal.w * 127.0));
    o.ring = vec2<f32>(v.ring.x, v.chunk.w);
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
    if (v.ring.x > 0.0) {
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
    let light = vec3<f32>(1.0, 0.95, 0.85) * 3.0 * max(dot(n, sun), 0.0) + SKY * (0.5 + 0.5 * n.y);
    var c = albedo(v.material) * light;
    // The blue of distance.
    c = mix(SKY * 1.6, c, exp(-length(v.rel) / 400000.0));
    // (Half the light, then a curve that keeps the bright from burning out.)
    c *= 0.5;
    return vec4<f32>(c / (1.0 + c), 1.0);
}
