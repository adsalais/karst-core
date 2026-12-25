// What is hidden behind nearer things, on the graphics card: put after
// tree_culling.wgsl and occlusion.wgsl, each of which has the grid as
// `tiles` and what it is told of it as `hidden`.

// The grid of the farthest things seen in each tile of 16 x 16 pixels
// (occlusion.wgsl), and the camera it was seen with (`Hidden` in
// tree_culling.rs): for the trees' first round the last frame's; for their
// second and the chunks' this one's, of all it has drawn but what the
// first round left out.
struct Hidden {
    // That camera from this one (cm); w: how far it has moved, and a little more.
    eye: vec4<f32>,
    // Which way it looked; w: the tangent of half the angle across.
    fwd: vec4<f32>,
    // w: the tangent of half the angle down.
    right: vec4<f32>,
    // w: 1 if there is a grid.
    up: vec4<f32>,
    // Tiles across and down, pixels across and down.
    dims: vec4<u32>,
};

// Whether the box `lo` to `hi` (cm from the eye) is hidden behind what
// the grid saw: on every tile it covers, the farthest thing seen nearer
// than the nearest of it (`Occluders::hides` in occlusion.rs, the same
// rule). The box is made larger by how far the camera has moved since.
// A box partly outside what was seen, or near the camera, or over more
// than HIDDEN_TILES tiles, is not.
const HIDDEN_TILES: u32 = 256u;

fn hidden_box(lo: vec3<f32>, hi: vec3<f32>) -> bool {
    if (hidden.up.w == 0.0) {
        return false;
    }
    let a = lo - hidden.eye.w - hidden.eye.xyz;
    let b = hi + hidden.eye.w - hidden.eye.xyz;
    var low = vec2<f32>(1e9);
    var high = vec2<f32>(-1e9);
    var near = 1e30;
    for (var k = 0u; k < 8u; k++) {
        let c = select(a, b, vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u));
        let z = dot(c, hidden.fwd.xyz);
        if (z < 20.0) {
            return false;
        }
        let xy = vec2<f32>(dot(c, hidden.right.xyz) / (z * hidden.fwd.w), dot(c, hidden.up.xyz) / (z * hidden.right.w));
        low = min(low, xy);
        high = max(high, xy);
        near = min(near, z);
    }
    if (any(low < vec2<f32>(-1.0)) || any(high > vec2<f32>(1.0))) {
        return false;
    }
    let size = vec2<f32>(hidden.dims.zw);
    let last = hidden.dims.xy - 1u;
    let t0 = min(vec2<u32>(vec2<f32>(low.x * 0.5 + 0.5, 0.5 - high.y * 0.5) * size / 16.0), last);
    let t1 = min(vec2<u32>(vec2<f32>(high.x * 0.5 + 0.5, 0.5 - low.y * 0.5) * size / 16.0), last);
    if ((t1.x - t0.x + 1u) * (t1.y - t0.y + 1u) > HIDDEN_TILES) {
        return false;
    }
    for (var y = t0.y; y <= t1.y; y++) {
        for (var x = t0.x; x <= t1.x; x++) {
            if (tiles[y * hidden.dims.x + x] >= near - 1.0) {
                return false;
            }
        }
    }
    return true;
}
