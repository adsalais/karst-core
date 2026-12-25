// Occlusion culling, GPU side (see occlusion.rs): for each tile of TILE x TILE
// pixels, how far along the view the farthest thing in it is. Sky is
// infinitely far.

struct View {
    fwd: vec4<f32>,
    dims: vec4<u32>,   // tiles across, tiles down, picture width, picture height
};

@group(0) @binding(0) var place: texture_2d<f32>;   // what mesh.wgsl drew: from the camera (cm), and in w the cell's width, 0 for the sky
@group(0) @binding(1) var<uniform> view: View;
@group(0) @binding(2) var<storage, read_write> tiles: array<f32>;
// (The chunks left out at first, `again`; and `hidden_box`: hidden.wgsl, after this file.)
@group(0) @binding(3) var<uniform> hidden: Hidden;
// Of each of their draws, its chunk's box from the eye (cm): its low corner, its high one.
@group(0) @binding(4) var<storage, read> boxes: array<vec4<f32>>;
// The draws (`DrawIndexedIndirectArgs`, five numbers each), as many as there are boxes.
@group(0) @binding(5) var<storage, read_write> late: array<u32>;

var<workgroup> farthest: array<f32, TILE * TILE>;

// A group a tile, a thread a pixel; then the farthest of them, by halves.
// (A thread a tile, its 256 pixels one after the other, took 0.42 ms at
// 1920 x 1080 from 300 m up; this, 0.10 ms.)
@compute @workgroup_size(TILE, TILE)
fn reduce(@builtin(workgroup_id) tile: vec3<u32>, @builtin(local_invocation_id) at: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    let p = min(tile.xy * TILE + at.xy, view.dims.zw - vec2<u32>(1u));
    let g = textureLoad(place, vec2<i32>(p), 0);
    farthest[t] = select(dot(g.xyz, view.fwd.xyz), 1e30, g.w < 0.5);
    workgroupBarrier();
    for (var apart = TILE * TILE / 2u; apart > 0u; apart = apart / 2u) {
        if (t < apart) {
            farthest[t] = max(farthest[t], farthest[t + apart]);
        }
        workgroupBarrier();
    }
    if (t == 0u) {
        tiles[tile.y * view.dims.x + tile.x] = farthest[0];
    }
}

// The chunks the processor left out as hidden behind what an earlier
// frame saw (occlusion.rs), tested again against this frame's grid once
// it is made: a draw is given its instance if its box is not hidden.
@compute @workgroup_size(64)
fn again(@builtin(global_invocation_id) id: vec3<u32>) {
    let d = id.x;
    if (d >= arrayLength(&boxes) / 2u) {
        return;
    }
    late[d * 5u + 1u] = select(1u, 0u, hidden_box(boxes[2u * d].xyz, boxes[2u * d + 1u].xyz));
}
