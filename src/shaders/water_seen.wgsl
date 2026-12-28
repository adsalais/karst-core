// How far the surface of the water is, for each pixel that sees some in
// front of the ground: its flat pieces (water.rs), against the depth the
// mesh pass left. (globals.wgsl and the rest come before this file.)

struct Seen {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
};

@vertex
fn vs_water(@builtin(vertex_index) i: u32, @location(0) corner: vec3<f32>, @location(1) wide: vec2<f32>) -> Seen {
    let rel = corner + vec3<f32>(wide.x * f32(i & 1u), 0.0, wide.y * f32(i >> 1u));
    return Seen(globals.view_proj * vec4<f32>(rel, 1.0), rel);
}

// (The second is for rivers: river_seen.wgsl.)
struct Still {
    @location(0) far: vec4<f32>,
    @location(1) flow: vec4<f32>,
};

@fragment
fn fs_water(v: Seen) -> Still {
    return Still(vec4<f32>(length(v.rel), 0.0, 0.0, 0.0), vec4<f32>(0.0));
}
