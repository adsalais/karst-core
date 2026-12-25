// The sun's light for one pixel in so many across and down (`SHADOWS`
// in gpu.rs; which of them: `ray_pixel`), in a picture as many times less
// wide and less high. light.wgsl gives the pixels between them what
// these say, and in the next frame reads them once more. (rays.wgsl comes before this file.)
//
// A group of 256 takes 16 x 16 of them, and puts those that send a ray
// before those that do not (the sky, ground that faces away from the
// sun): only those trace, side by side, and no 32 of them wait on one
// ray while most have none. (Drawn as a picture, a pixel each, the light
// pass with these was, at 1920 x 1080, four runs each, A B B A: tower
// 5.31 to 5.56 ms, now 4.93 to 5.02; start 7.88 to 8.19, 7.61 to 7.96;
// wood 8.25 to 8.43, 7.39 to 7.72; autumn 12.98 to 13.59, 11.24 to
// 11.77; winter 9.91 to 10.20, 8.29 to 8.53; from 300 m up 5.37 to 5.54,
// 5.20 to 5.30. The pictures as far apart as two runs of either.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;
// How much of the sun gets there (0 to 1) but for foliage; -1: no ray
// was sent (the sky, or ground that faces away from the sun). Then how
// much foliage the ray came through (cm), how far off it began, and 1
// if it was needles.
@group(1) @binding(2) var light_out: texture_storage_2d<rgba16float, write>;
// Where that is from the camera (cm), and which way it faces and
// whether it is a leaf (`faces_of` in light.wgsl reads it).
@group(1) @binding(3) var at_out: texture_storage_2d<rgba32float, write>;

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

var<workgroup> sending: array<u32, 256>;
var<workgroup> sending_count: atomic<u32>;

@compute @workgroup_size(16, 16)
fn rays(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    if (t == 0u) {
        atomicStore(&sending_count, 0u);
    }
    workgroupBarrier();
    let size = vec2<i32>(textureDimensions(light_out));
    let corner = vec2<i32>(group.xy * 16u);
    let mine = corner + vec2<i32>(i32(t % 16u), i32(t / 16u));
    if (all(mine < size)) {
        // (After the point of the width is the way the wood runs: see mesh.wgsl.)
        let px = ray_pixel(mine);
        let faces = textureLoad(facing, px, 0);
        let drawn = textureLoad(place, px, 0).w;
        // (A mass of foliage gets the sun whichever way it faces, as its leaves do: `MASS_SUN`.)
        if (floor(drawn) == 0.0 || (dot(faces.xyz, globals.sun.xyz) <= 0.0 && !is_mass(drawn, (u32(faces.w) % FACING_PIECE))) || sun_color().b <= 0.0) {
            textureStore(light_out, mine, vec4<f32>(-1.0));
            textureStore(at_out, mine, vec4<f32>(0.0));
        } else {
            sending[atomicAdd(&sending_count, 1u)] = t;
        }
    }
    workgroupBarrier();
    if (t < atomicLoad(&sending_count)) {
        let s = sending[t];
        let square = corner + vec2<i32>(i32(s % 16u), i32(s / 16u));
        let px = ray_pixel(square);
        let drawn = textureLoad(place, px, 0);
        var at = vec4<f32>(drawn.xyz, floor(drawn.w));
        var faces = textureLoad(facing, px, 0);
        // (As light.wgsl has it, that asks whether this is of the same surface as its own pixel.)
        if ((u32(faces.w) % FACING_PIECE) == FAR_LAND) {
            let found = ground_under(at, faces.xyz);
            at = found.at;
            faces = vec4<f32>(found.faces, faces.w);
        }
        let ray = sun_ray(at, faces.xyz, (u32(faces.w) % FACING_PIECE));
        textureStore(light_out, square, vec4<f32>(sun_reaching(ray), ray.leaves, ray.leaf_from, ray.needles));
        textureStore(at_out, square, vec4<f32>(at.xyz, facing_word(faces.xyz, is_foliage((u32(faces.w) % FACING_PIECE)))));
    }
}
