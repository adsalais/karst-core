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
        if (globals.rings.w > 0.0) {
            // The steps view: what the ray cost, in place of the picture.
            // The darker half of each colour is where the ray was stopped.
            var colour = vec3<f32>(1.0, 0.0, 0.0);
            if (ray.steps < 64) {
                colour = vec3<f32>(0.0, 0.4, 1.0);
            } else if (ray.steps < 128) {
                colour = vec3<f32>(0.0, 1.0, 0.0);
            } else if (ray.steps < 256) {
                colour = vec3<f32>(1.0, 1.0, 0.0);
            } else if (ray.steps < STEPS - 1) {
                colour = vec3<f32>(1.0, 0.5, 0.0);
            }
            return vec4<f32>(colour * (0.5 + 0.5 * sunlight / max(dot(n, globals.sun.xyz), 1e-3)), 1.0);
        }
    } else if (globals.rings.w > 0.0) {
        // (No ray: the ground faces away from the sun.)
        return vec4<f32>(0.1, 0.1, 0.1, 1.0);
    }
    // How the ground looks there (materials.wgsl), from where it is in the world: the ring's first chunk, and from there.
    let ring = u32(log2(at.w) + 0.5);
    let far = length(at.xyz);
    let base = globals.window[ring].xyz * i32(CHUNK * at.w);
    let look = look_of(u32(surface.w), base, globals.eye_in_window[ring].xyz * at.w + at.xyz, n, far, -at.xyz / far, far * globals.up.w);
    // (The ray was sent, or not, by the way the mesh faces; the light it brings falls on the finer relief.)
    sunlight *= max(dot(look.normal, globals.sun.xyz), 0.0) / max(dot(n, globals.sun.xyz), 1e-3);
    return vec4<f32>(shade(look.colour, n, sunlight, far), 1.0);
}
