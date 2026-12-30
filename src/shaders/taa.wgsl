// The picture steadied: each frame is drawn a different part of a pixel
// aside (gpu.rs), and here it is blended into what the frames before it
// made of the same spot of the world. A pixel then shows the mean of what
// lies under it, not the one point its middle falls on: an edge, a far
// triangle no wider than a pixel, the pattern where two rings hand over.
// From Karst, with what it had learned (the sharp reading of the last
// picture, the range that follows whether the camera moves).

@group(0) @binding(6) var flow_map: texture_2d<f32>;   // (a generated world) w: not 0 where a river is seen (river_seen.wgsl)
@group(0) @binding(5) var water_map: texture_2d<f32>;  // (a generated world) how far the water's surface is (water_seen.wgsl)

struct Taa {
    now: mat4x4<f32>,        // this frame's view, without the shift: from the camera (cm) to the picture
    before: mat4x4<f32>,     // last frame's, from where the camera was then
    moved: vec4<f32>,        // xyz: how far the camera has come since (cm); w: 0 there is no last picture, 1 the camera moves, 2 it stands
    forward: vec4<f32>,      // the way a pixel looks: forward + right * x + up * y, x and y from -1 to 1 across the picture; w: how many frames the last picture is made of
    right: vec4<f32>,
    up: vec4<f32>,
    moving: array<vec4<f32>, BODIES>,   // round each piece of a cut tree on its way down (falling.rs): xyz its middle from the camera (cm), w how far it reaches (0: none)
    sun: vec4<f32>,          // xyz: toward the sun; w: 0 if nothing moves
    was: array<mat4x4<f32>, BODIES>,    // what takes a place on each of those pieces to where it was in the last picture, both from the camera as it then was
};
@group(0) @binding(0) var<uniform> taa: Taa;
@group(0) @binding(1) var scene: texture_2d<f32>;   // this frame
@group(0) @binding(2) var place: texture_2d<f32>;   // where each pixel's surface is, from the camera (w 0: the sky)
@group(0) @binding(3) var last: texture_2d<f32>;    // what the frames before made; w: which piece of a cut tree on its way down the pixel showed last (0: none)
@group(0) @binding(4) var facing: texture_2d<f32>;  // w: what each pixel's surface is made of, and of which piece of a cut tree it is

// How much of each new frame goes into the picture while the camera
// moves (Karst's number), and while it stands: standing, what differs
// from frame to frame is mostly the shift itself. Karst has 0.002 there;
// here the clouds' shadows cross the ground under a standing camera, and
// at 0.002 the picture is 500 frames behind them. At 0.03, standing, 198
// pixels of the picture change by more than 2 levels from one frame to
// the next under a clear sky and 45 under broken cloud, none by more
// than 8; at 0.002, none by more than 2.
const NEW: f32 = 0.075;
const FLOWS: f32 = 0.35;   // of running water, how much the frame now counts
const NEW_STILL: f32 = 0.03;
// The last picture is kept within this many standard deviations of what
// the pixel and its eight neighbours show now, while the camera moves.
const RANGE: f32 = 1.25;
// Standing, the last picture is pulled only this far into the neighbours'
// range each frame: one odd frame changes little.
const PULL_STILL: f32 = 0.05;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

fn now_px(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(scene, clamp(p, vec2<i32>(0), vec2<i32>(textureDimensions(scene)) - 1), 0).rgb;
}

fn last_px(p: vec2<i32>) -> vec3<f32> {
    return textureLoad(last, clamp(p, vec2<i32>(0), vec2<i32>(textureDimensions(last)) - 1), 0).rgb;
}

// The last picture at a place between its pixels, with a sharp
// (Catmull-Rom) filter: plain blending between the four nearest, repeated
// every frame while the camera moves, would blur the picture.
fn last_at(fp: vec2<f32>) -> vec3<f32> {
    let b = floor(fp);
    let f = fp - b;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let wx = array<f32, 4>(w0.x, w1.x, w2.x, w3.x);
    let wy = array<f32, 4>(w0.y, w1.y, w2.y, w3.y);
    var sum = vec3<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        for (var k = 0; k < 4; k++) {
            sum += last_px(vec2<i32>(b) + vec2<i32>(k - 1, j - 1)) * wx[k] * wy[j];
        }
    }
    return max(sum, vec3<f32>(0.0));
}

// Which piece of a cut tree on its way down the pixel shows, from 1; 0: none.
fn falling(p: vec2<i32>) -> f32 {
    let at = clamp(p, vec2<i32>(0), vec2<i32>(textureDimensions(facing)) - 1);
    let piece = u32(textureLoad(facing, at, 0).w) / FACING_PIECE;
    return f32(max(piece, FRAMES) - FRAMES);
}

// Whether a pixel may show a piece of a cut tree on its way down, or
// have shown one in the frames before: the way it looks, as far as the
// surface it shows (`at`, w 1; w 0, the sky: all the way), passes near one. There
// the frames are blended as when the camera moves, whether it does or not.
// (Blended as under a standing camera, a falling crown left a trail of
// itself on what was behind it, for as long as it fell. And by whether
// the surface is near one, what is far behind it was left out: a falling
// bough left a row of itself on the wood behind.)
fn by_moving(at: vec4<f32>) -> bool {
    for (var b = 0u; b < BODIES; b++) {
        let m = taa.moving[b];
        if (m.w <= 0.0) {
            continue;
        }
        let way = normalize(at.xyz);
        let nearest = way * clamp(dot(m.xyz, way), 0.0, select(1e9, length(at.xyz), at.w != 0.0)) - m.xyz;
        if (dot(nearest, nearest) < m.w * m.w) {
            return true;
        }
        // (Or it is where its shadow falls: left to the frames before, that trailed behind it.)
        if (at.w != 0.0) {
            let off = at.xyz - m.xyz;
            let aside = off + taa.sun.xyz * max(-dot(off, taa.sun.xyz), 0.0);
            if (dot(aside, aside) < m.w * m.w) {
                return true;
            }
        }
    }
    return false;
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(fc.xy);
    let now = now_px(p);
    var mine = 0.0;
    if (taa.sun.w > 0.0) {
        mine = falling(p);
    }
    if (taa.moved.w == 0.0) {
        return vec4<f32>(now, mine);
    }
    // Where was this spot of the world in the last picture? The ground
    // by where it is, the sky by the way it lies. Measured from the
    // pixel's middle in both pictures, not from the shifted point this
    // frame happened to draw.
    let res = vec2<f32>(textureDimensions(scene));
    var here = textureLoad(place, p, 0);
    if (GENERATED) {
        // (Of water it is the surface that is seen, not the bed.)
        let far = textureLoad(water_map, p, 0).x;
        if (far > 0.0) {
            let across = fc.xy / res * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
            here = vec4<f32>(normalize(taa.forward.xyz + taa.right.xyz * across.x + taa.up.xyz * across.y) * far, 1.0);
        }
    }
    var at = vec4<f32>(here.xyz, 1.0);
    var then = vec4<f32>(here.xyz + taa.moved.xyz, 1.0);
    if (here.w == 0.0) {
        let across = fc.xy / res * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
        at = vec4<f32>(taa.forward.xyz + taa.right.xyz * across.x + taa.up.xyz * across.y, 0.0);
        then = at;
    }
    // (What is on a piece of a cut tree on its way down was where the
    // piece then had it. Taken as a place that stands, a falling crown was
    // blended with whatever it had come in front of, and was a smear.)
    if (mine > 0.0) {
        then = taa.was[u32(mine) - 1u] * at;
    }
    // (A river moves with the camera still: the pictures before count for little, or its foam is a blur.)
    var flows = false;
    if (GENERATED) {
        flows = textureLoad(flow_map, p, 0).w != 0.0;
    }
    let still = !flows && taa.moved.w > 1.5 && (taa.sun.w == 0.0 || !by_moving(at));
    var kept = vec3<f32>(0.0);
    var theirs = mine;
    if (still) {
        // (Nothing has moved: the same pixel.)
        kept = last_px(p);
    } else {
        let a = taa.now * at;
        let b = taa.before * then;
        if (a.w <= 0.0 || b.w <= 0.0) {
            return vec4<f32>(now, mine);
        }
        let fp = fc.xy - 0.5 + (b.xy / b.w - a.xy / a.w) * vec2<f32>(0.5, -0.5) * res;
        if (any(fp < vec2<f32>(-0.5)) || any(fp > res - 0.5)) {
            return vec4<f32>(now, mine);   // it was out of the picture: nothing to blend with
        }
        kept = last_at(fp);
        theirs = textureLoad(last, clamp(vec2<i32>(fp + 0.5), vec2<i32>(0), vec2<i32>(res) - 1), 0).w;
    }
    // What this pixel and its eight neighbours show now bounds what it can
    // show: a last picture outside that range belongs to something else,
    // and is pulled back in.
    var mean = vec3<f32>(0.0);
    var sq = vec3<f32>(0.0);
    var lo = vec3<f32>(1e9);
    var hi = vec3<f32>(-1e9);
    // (Not once that piece has come to rest: it is there still, as the land's.)
    var gone = taa.sun.w > 0.0 && theirs != mine && (theirs == 0.0 || taa.moving[u32(max(theirs, 1.0)) - 1u].w > 0.0);
    for (var k = 0; k < 9; k++) {
        let q = p + vec2<i32>(k % 3, k / 3) - 1;
        let v = now_px(q);
        gone = gone && falling(q) != theirs;
        mean += v;
        sq += v * v;
        lo = min(lo, v);
        hi = max(hi, v);
    }
    mean /= 9.0;
    var old = clamp(kept, lo, hi);
    // (A picture just begun is the plain mean of its frames, until each
    // counts for as little as a frame does anyway.)
    var share = max(NEW_STILL, 1.0 / (taa.forward.w + 1.0));
    if (still) {
        // Standing, anything between the darkest and the brightest
        // neighbour is taken, and what is outside comes in slowly: a far
        // thing a pixel wide is caught differently by each frame's shift,
        // and a tight range would jump about with it for ever.
        old = mix(kept, old, PULL_STILL);
    } else {
        // Moving, the range is tight: that is what stops trails.
        let dev = sqrt(max(sq / 9.0 - mean * mean, vec3<f32>(0.0))) * RANGE;
        old = clamp(kept, max(lo, mean - dev), min(hi, mean + dev));
        share = max(NEW, share);
        // (What was seen there was a piece on its way down, or was in
        // front of this one, and nothing of it is left round the pixel:
        // the last picture says nothing of what is there now. The mean of
        // the nine stands in for it, less rough than the one frame.
        // Before leaves and grass the range is wide, and lets the colour
        // of a bough through: it left a row of itself behind it.)
        if (gone) {
            old = mean;
        }
    }
    if (flows) {
        share = max(share, FLOWS);
    }
    // (Beside a piece the picture has some of it: told as its own, until it has gone from there.)
    return vec4<f32>(mix(old, now, share), select(mine, theirs, mine == 0.0 && taa.sun.w > 0.0 && !still && !gone));
}
