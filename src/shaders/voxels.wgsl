// The voxel view: the octrees themselves, a ray a pixel, every cell a cube
// and every chunk in a colour of its own, with a line round it.
// (rays.wgsl comes before this file.)

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) across: vec2<f32>,   // -1 to 1 across the picture, y up
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    // One triangle that covers the screen.
    var o: VOut;
    o.across = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    o.clip = vec4<f32>(o.across, 0.0, 1.0);
    return o;
}

// A colour for a chunk, from which chunk it is.
fn chunk_colour(chunk: vec3<i32>, ring: u32) -> vec3<f32> {
    var h = u32(chunk.x) * 0x9E3779B1u ^ u32(chunk.y) * 0x85EBCA77u ^ u32(chunk.z) * 0xC2B2AE3Du ^ ring * 0x27D4EB2Fu;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h ^= h >> 13u;
    return vec3<f32>(vec3<u32>(h, h >> 8u, h >> 16u) & vec3<u32>(255u)) / 255.0;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let dir = normalize(globals.forward.xyz + globals.right.xyz * v.across.x + globals.up.xyz * v.across.y);
    // (Each ring as far as it is loaded: a little further than where its meshes hand over.)
    let hit = trace(vec3<f32>(0.0), dir, 0u, 1e6, 0.0, true, 0u, 0.0, 0.0);
    if (hit.t < 0.0) {
        return vec4<f32>(shown(plain_sky(dir, false)), 1.0);
    }
    var colour = albedo(3u);
    if (hit.cell != NO_CELL) {
        colour = albedo(cell_material(hit.cell));
    }
    let chunk = vec3<i32>(hit.at / CHUNK);
    colour = mix(colour, chunk_colour(chunk + globals.window[hit.ring].xyz, hit.ring), 0.4);
    // A dark line round the chunk: where the place met is at the chunk's side, along the face it is on.
    let in_chunk = hit.at - vec3<f32>(chunk) * CHUNK;
    let from_side = min(in_chunk, CHUNK - in_chunk);
    // (A pixel and a half wide.)
    let line = 1.5 * hit.t * globals.up.w / f32(1u << hit.ring);
    if (any((from_side < vec3<f32>(line)) & (abs(hit.normal) < vec3<f32>(0.5)))) {
        colour *= 0.3;
    }
    return vec4<f32>(shade(colour, hit.normal, max(dot(hit.normal, globals.sun.xyz), 0.0), hit.t, dir), 1.0);
}
