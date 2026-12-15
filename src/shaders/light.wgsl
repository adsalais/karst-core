// Gives each pixel its colour: the surface the mesh pass drew there, lit
// by the sun, whose ray is traced through the octrees, and by the sky.
// (octree.wgsl comes before this file.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;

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

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let at = textureLoad(place, vec2<i32>(fc.xy), 0);
    if (at.w == 0.0) {
        return vec4<f32>(shown(SKY * 1.6), 1.0);
    }
    let surface = textureLoad(facing, vec2<i32>(fc.xy), 0);
    let n = surface.xyz;
    var sunlight = max(dot(n, globals.sun.xyz), 0.0);
    if (sunlight > 0.0) {
        // (In the ring whose cells are that wide.)
        let ray = trace(at.xyz + n * at.w * BIAS, globals.sun.xyz, u32(log2(at.w) + 0.5), REACH, SUN, false);
        sunlight *= f32(ray.t < 0.0) * clamp(0.5 + 0.5 * ray.clear / SUN, 0.0, 1.0);
    }
    return vec4<f32>(shade(albedo(u32(surface.w)), n, sunlight, length(at.xyz)), 1.0);
}
