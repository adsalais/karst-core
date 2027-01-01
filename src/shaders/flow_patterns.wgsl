// The patterns that lie in the time of a river's water: what it is drawn with (river_seen.wgsl) and what torrent.wgsl brings its foam back to.
// (globals.wgsl comes before this file.)

const TURN: f32 = 64.0;
// The shortest of the patterns' cells (s): the others are 2, 4, 8 ... times as long, so that TURN is a whole number of all.
const SHORTEST: f32 = 0.0625;
const LONGEST: f32 = 7.0;

// A smooth noise, 0 to 1, whose cells come again after `turn` along x. y and z: how fast it changes along x and y.
fn lumps_and_leans(x: f32, y: f32, turn: i32, kind: u32) -> vec3<f32> {
    let i = vec2<f32>(floor(x), floor(y));
    let p = vec2<f32>(x, y) - i;
    let f = p * p * p * (p * (p * 6.0 - 15.0) + 10.0);
    let d = 30.0 * p * p * (p - 1.0) * (p - 1.0);
    let a = ((i32(i.x) % turn) + turn) % turn;
    let b = (a + 1) % turn;
    let j = i32(i.y);
    // (A number from 0 to 1 for each of the four corners.)
    let low_ = pcg(bitcast<u32>(j) + kind * 7919u);
    let high_ = pcg(bitcast<u32>(j + 1) + kind * 7919u);
    let four = vec4<f32>(vec4<u32>(pcg(bitcast<u32>(a) + low_), pcg(bitcast<u32>(b) + low_), pcg(bitcast<u32>(a) + high_), pcg(bitcast<u32>(b) + high_)) >> vec4<u32>(8u)) / 16777216.0;
    let low = mix(four.x, four.y, f.x);
    let high = mix(four.z, four.w, f.x);
    return vec3<f32>(mix(low, high, f.y), d.x * mix(four.y - four.x, four.w - four.z, f.y), d.y * (high - low));
}

fn lumps_of(x: f32, y: f32, turn: i32, kind: u32) -> f32 {
    return lumps_and_leans(x, y, turn, kind).x;
}

// A pattern with lumps some `long` cm long and `wide` cm wide where the water goes at `speed`. `time`: when
// the water there now set out. Lumps are only ever 2, 4, 8 ... times as long as the shortest, in time:
// between two of those lengths both are drawn, one over the other.
fn pattern(time: f32, aside: f32, speed: f32, long: f32, wide: f32, kind: u32) -> f32 {
    return pattern_and_leans(time, aside, speed, long, wide, kind).x;
}

// y and z: how fast it changes with `time` and `aside`.
fn pattern_and_leans(time: f32, aside: f32, speed: f32, long: f32, wide: f32, kind: u32) -> vec3<f32> {
    let length = clamp(log2(long / max(speed, 1.0) / SHORTEST), 0.0, LONGEST);
    let k = floor(length);
    let cell = SHORTEST * exp2(k);
    let turn = i32(TURN / cell + 0.5);
    let much = smoothstep(0.2, 0.8, length - k);
    var v = vec3<f32>(0.0);
    if (much < 1.0) {
        v += (1.0 - much) * lumps_and_leans(time / cell, aside / wide + 0.37 * f32(kind), turn, kind) * vec3<f32>(1.0, 1.0 / cell, 1.0 / wide);
    }
    if (much > 0.0) {
        v += much * lumps_and_leans(0.5 * time / cell, aside / wide + 0.37 * f32(kind), turn / 2, kind) * vec3<f32>(1.0, 0.5 / cell, 1.0 / wide);
    }
    return v;
}

// How white the water is here. (A riffle does not begin along a line across the river, but here sooner and there later.)
fn ragged(foam: f32, time: f32, aside: f32, speed: f32) -> f32 {
    let more = pattern(time, aside, speed, 1700.0, 330.0, 32u) + 0.6 * pattern(time, aside, speed, 600.0, 150.0, 33u) - 0.8;
    let torn = clamp(foam + 0.75 * more * smoothstep(0.0, 0.35, foam) * (1.0 - smoothstep(0.55, 0.9, foam)), 0.0, 1.0);
    // Between its white places the water is clear, at the same places all the time: where it slides over a stone or runs deep. (White all over, a torrent was paint that is stirred.)
    // (Bent, and one of the two aslant: along the river and across it they were tiles.)
    let sway = pattern(time, aside, speed, 800.0, 420.0, 36u) - 0.5;
    let way = aside + 330.0 * sway;
    let when = time + 0.9 * (aside - 260.0 * sway) / speed;
    let opens = smoothstep(0.34, 0.74, 0.5 * pattern(when, way, speed, 620.0, 230.0, 34u) + 0.5 * pattern(time - 1.1 * way / speed, way, speed, 300.0, 140.0, 35u));
    return torn * mix(0.22, 1.0, opens);
}
