// The sun's light for one pixel in so many across and down (`SHADOWS`
// in gpu.rs; which of them: `ray_pixel`), in a picture as many times less
// wide and less high. light.wgsl gives the pixels between them what
// these say, and in the next frame reads them once more. (rays.wgsl comes before this file.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

struct Sent {
    // How much of the sun gets there (0 to 1) but for foliage; -1: no ray
    // was sent (the sky, or ground that faces away from the sun). Then how
    // much foliage the ray came through (cm), how far off it began, and 1
    // if it was needles.
    @location(0) light: vec4<f32>,
    // Where that is from the camera (cm), and which way it faces and
    // whether it is a leaf (`faces_of` in light.wgsl reads it).
    @location(1) at: vec4<f32>,
};

// Which way a surface faces in 22 bits, by the octahedron it is seen on,
// and a leaf or not in one more: a whole number that a float holds.
fn facing_word(n: vec3<f32>, leaf: bool) -> f32 {
    var o = n.xz / (abs(n.x) + abs(n.y) + abs(n.z));
    if (n.y < 0.0) {
        o = (1.0 - abs(o.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), o >= vec2<f32>(0.0));
    }
    let q = vec2<u32>(round((o * 0.5 + 0.5) * 2047.0));
    return f32(q.x | (q.y << 11u) | (u32(leaf) << 22u));
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> Sent {
    // (After the point of the width is the way the wood runs: see mesh.wgsl.)
    let px = ray_pixel(vec2<i32>(fc.xy), globals.rays.z);
    let drawn = textureLoad(place, px, 0);
    let at = vec4<f32>(drawn.xyz, floor(drawn.w));
    let faces = textureLoad(facing, px, 0);
    let n = faces.xyz;
    if (at.w == 0.0) {
        return Sent(vec4<f32>(-1.0), vec4<f32>(0.0));
    }
    if (dot(n, globals.sun.xyz) <= 0.0 || sun_color().b <= 0.0) {
        return Sent(vec4<f32>(-1.0), vec4<f32>(0.0));
    }
    let ray = sun_ray(at, n, u32(faces.w));
    return Sent(vec4<f32>(sun_reaching(ray), ray.leaves, ray.leaf_from, ray.needles), vec4<f32>(at.xyz, facing_word(n, is_foliage(u32(faces.w)))));
}
