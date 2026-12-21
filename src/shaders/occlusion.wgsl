// Occlusion culling, GPU side (see occlusion.rs): for each tile of 16x16
// pixels, how far along the view the farthest thing in it is. Sky is
// infinitely far.

struct View {
    fwd: vec4<f32>,
    dims: vec4<u32>,   // tiles across, tiles down, picture width, picture height
};

@group(0) @binding(0) var place: texture_2d<f32>;   // what mesh.wgsl drew: from the camera (cm), and in w the cell's width, 0 for the sky
@group(0) @binding(1) var<uniform> view: View;
@group(0) @binding(2) var<storage, read_write> tiles: array<f32>;

var<workgroup> farthest: array<f32, 256>;

// A group a tile, a thread a pixel; then the farthest of them, by halves.
// (A thread a tile, its 256 pixels one after the other, took 0.42 ms at
// 1920 x 1080 from 300 m up; this, 0.10 ms.)
@compute @workgroup_size(16, 16)
fn reduce(@builtin(workgroup_id) tile: vec3<u32>, @builtin(local_invocation_id) at: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let p = min(tile.xy * 16u + at.xy, view.dims.zw - vec2<u32>(1u));
    let g = textureLoad(place, vec2<i32>(p), 0);
    farthest[t] = select(dot(g.xyz, view.fwd.xyz), 1e30, g.w < 0.5);
    workgroupBarrier();
    for (var apart = 128u; apart > 0u; apart = apart / 2u) {
        if (t < apart) {
            farthest[t] = max(farthest[t], farthest[t + apart]);
        }
        workgroupBarrier();
    }
    if (t == 0u) {
        tiles[tile.y * view.dims.x + tile.x] = farthest[0];
    }
}
