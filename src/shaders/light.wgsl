// Gives each pixel its colour: the surface the mesh pass drew there, lit
// by the sun, whose ray is traced through the octrees, and by the sky.
// (octree.wgsl comes before this file.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;

@group(1) @binding(5) var first: texture_2d<f32>;    // the sun's light for one pixel in four: first.wgsl

// How far apart (of the sun's whole light) the pixels around may be for
// one between them to take their light and send no ray.
const AGREE: f32 = 0.02;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let at = textureLoad(place, vec2<i32>(fc.xy), 0);
    if (at.w == 0.0) {
        // The sky, the way this pixel looks.
        let across = fc.xy / vec2<f32>(textureDimensions(place)) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
        return vec4<f32>(shown(sky_seen(normalize(globals.forward.xyz + globals.right.xyz * across.x + globals.up.xyz * across.y))), 1.0);
    }
    let surface = textureLoad(facing, vec2<i32>(fc.xy), 0);
    let n = surface.xyz;
    // (No ray where no light would come: the moon under the horizon, a new moon.)
    var sunlight = max(dot(n, globals.sun.xyz), 0.0) * f32(sun_color().b > 0.0);
    if (sunlight > 0.0) {
        // The sun's light is known for one pixel in four (first.wgsl).
        // Where the nine of them around this one are of its surface and
        // agree, it has their light; where they do not (a shadow's edge,
        // an outline), it sends its own ray. Nothing is kept from frame
        // to frame. What it can miss is a shadow narrower than the two
        // pixels between them. (With the four nearest in place of nine,
        // 4, 1 and 5 pixels of three views were off by more than 24
        // levels from a ray for every pixel; with nine, 2, 0 and 1.)
        let px = vec2<i32>(fc.xy);
        let last = vec2<i32>(textureDimensions(first)) - 1;
        var low = 1.0;
        var high = -1.0;
        var alike = true;
        for (var k = 0; k < 9; k++) {
            let other = clamp((px + 1) / 2 + vec2<i32>(k % 3, k / 3) - 1, vec2<i32>(0), last);
            let light = textureLoad(first, other, 0).x;
            low = min(low, light);
            high = max(high, light);
            let there = textureLoad(place, other * 2, 0);
            alike = alike && dot(textureLoad(facing, other * 2, 0).xyz, n) > 0.95 && abs(dot(there.xyz - at.xyz, n)) < at.w;
        }
        if (globals.sun.w == 0.0 && alike && low >= 0.0 && high - low < AGREE) {
            sunlight *= 0.5 * (low + high);
            if (globals.rings.w > 0.0) {
                // (The steps view: no ray of its own.)
                return vec4<f32>(0.0, 0.0, 0.25 + 0.25 * low, 1.0);
            }
        } else {
        let ray = sun_ray(at, n);
        sunlight *= sun_reaching(ray);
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
    return vec4<f32>(shade(look.colour, n, sunlight, far, at.xyz / far), 1.0);
}
