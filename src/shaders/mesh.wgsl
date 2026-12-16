// Draws the chunks' meshes: for each pixel, where the surface seen in it
// is, which way it faces and what it is made of. Nothing is traced here:
// light.wgsl gives the pixel its light. (octree.wgsl comes before this
// file, for what the passes are told.)

struct Drawn {
    // xyz: from the camera (cm), w: a cell's width there (never 0: that is
    // the sky) and, after the point, the way the wood runs if it is wood
    // (its byte / AXIS_IN_PLACE: a width is a whole number, and both are
    // exact in the 24 bits there are).
    @location(0) place: vec4<f32>,
    @location(1) facing: vec4<f32>,   // xyz: the normal, w: the material
};

struct VIn {
    @location(0) pos: vec3<f32>,     // cells, from the chunk's corner
    @location(1) normal: vec4<f32>,  // w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the chunk's corner from the camera (cm), w: a cell's width (cm)
    @location(3) ring: vec4<f32>,    // x: the chunk's ring, y: 1 if it stands in for the ring before
    @location(4) extra: vec4<u32>,   // x: the way the wood runs (trees.rs, `axis_code`), 0 if it is not wood
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) ring: vec3<f32>,   // the ring, a cell's width, 1 if it stands in for the ring before
    @location(4) @interpolate(flat) axis: u32,
};

@vertex
fn vs(v: VIn) -> VOut {
    var o: VOut;
    o.rel = v.chunk.xyz + v.pos * v.chunk.w;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = v.normal.xyz;
    o.material = select(u32(round(v.normal.w * 127.0)), u32(globals.clock.w), globals.clock.w > 0.0);
    o.ring = vec3<f32>(v.ring.x, v.chunk.w, v.ring.y);
    o.axis = v.extra.x;
    return o;
}

@fragment
fn fs(v: VOut) -> Drawn {
    // The hand-over between rings: round the distance both are drawn, and
    // each pixel takes one of them by a fixed fine pattern whose mix shifts
    // with distance.
    let far = length(v.rel);
    let pattern = fract(52.9829189 * fract(dot(v.clip.xy, vec2<f32>(0.06711056, 0.00583715))));
    let out_at = globals.rings.x * v.ring.y;
    if (v.ring.x < globals.rings.z && pattern < smoothstep(out_at * globals.rings.y, out_at, far)) {
        discard;   // this far out, the next ring is drawn
    }
    // (Not where the ring before has not all arrived yet: there this one is drawn in its place.)
    // (Nor a tree's foliage in the ring whose cells are as wide as its
    // own: the rings before do not draw it, there is nothing finer in it.)
    if (v.ring.x > 0.0 && v.ring.z == 0.0 && !(v.material == 14u && v.ring.y == FOLIAGE_CELL)) {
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
    return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.axis) / AXIS_IN_PLACE), vec4<f32>(normalize(v.normal), f32(v.material)));
}
