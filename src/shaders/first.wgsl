// The sun's light for one pixel in four: the first of each two by two
// (the pixel at twice this one's place), in a picture half as wide and
// half as high. light.wgsl sends its own ray only where these do not
// agree. (rays.wgsl comes before this file.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// How much of the sun gets there (0 to 1) but for foliage; -1: no ray was
// sent (the sky, or ground that faces away from the sun). Then how much
// foliage the ray came through (cm), how far off it began, and 1 if it
// was needles.
struct Sent {
    @location(0) sun: vec4<f32>,
    // How much of the sky's light gets there, whether rain does, and how far under broadleaf crowns it is: `sky_open`.
    @location(1) open: vec4<f32>,
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> Sent {
    // (After the point of the width is the way the wood runs: see mesh.wgsl.)
    let drawn = textureLoad(place, vec2<i32>(fc.xy) * 2, 0);
    let at = vec4<f32>(drawn.xyz, floor(drawn.w));
    let faces = textureLoad(facing, vec2<i32>(fc.xy) * 2, 0);
    let n = faces.xyz;
    if (at.w == 0.0) {
        return Sent(vec4<f32>(-1.0), vec4<f32>(1.0, 1.0, 0.0, 0.0));
    }
    let open = vec4<f32>(sky_open(at, n, u32(faces.w)), 0.0);
    if (dot(n, globals.sun.xyz) <= 0.0 || sun_color().b <= 0.0) {
        return Sent(vec4<f32>(-1.0), open);
    }
    let ray = sun_ray(at, n, u32(faces.w));
    return Sent(vec4<f32>(sun_reaching(ray), ray.leaves, ray.leaf_from, ray.needles), open);
}
