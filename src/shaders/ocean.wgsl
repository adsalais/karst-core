// The waves of the open sea, made anew each frame from their spectrum (sea.rs) by
// Fourier's transform: Tessendorf's "Simulating Ocean Water" (2001), with the spectra
// of Horvath (2015). Three squares of 256 by 256 places, each for waves of its own
// lengths, that repeat (`SQUARES`). Which waves there are, and how each stands at the start, is
// chance, the same at all times; how high they are follows the weather, so the sea
// rises and falls without a jump. (sea.wgsl and globals' `pcg` come before this.)

const N: u32 = 256u;
const G: f32 = 9.81;
const PI: f32 = 3.14159265;

// Each place two times four numbers: four waves of complex numbers, eight real ones once they are transformed.
@group(2) @binding(0) var<storage, read_write> waves: array<vec4<f32>>;
@group(2) @binding(1) var moves_out: texture_storage_2d_array<rgba16float, write>;
@group(2) @binding(2) var leans_out: texture_storage_2d_array<rgba16float, write>;

var<workgroup> line: array<array<vec4<f32>, 2>, 256>;

fn times(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

// Two numbers as chance has them round 0, for the nth wave.
fn chance(at: vec2<i32>, square: u32) -> vec2<f32> {
    let a = pcg(u32(at.x + 512) + 1024u * u32(at.y + 512) + 1048576u * (square + 1u));
    let b = pcg(a);
    let far = sqrt(-2.0 * log((f32(a >> 8u) + 1.0) / 16777217.0));
    let turn = 2.0 * PI * f32(b >> 8u) / 16777216.0;
    return far * vec2<f32>(cos(turn), sin(turn));
}

// The energy at a frequency (rad/s): JONSWAP.
fn jonswap(w: f32, strong: f32, peak: f32, sharp: f32) -> f32 {
    let s = select(0.09, 0.07, w <= peak);
    let off = (w - peak) / (s * peak);
    let p = peak / w;
    return strong / (w * w * w * w * w) * exp(-1.25 * p * p * p * p) * pow(sharp, exp(-0.5 * off * off));
}

// What makes `|cos(a / 2)|^2s` one over the whole circle. (An approximation, from GodotOceanWaves.)
fn evens(s: f32) -> f32 {
    if (s <= 0.4) {
        return ((0.09 * s - 0.1086) * s + 0.2206) * s + 0.15915;
    }
    return sqrt(s) * 0.28209 + 0.035262 / sqrt(s);
}

fn spread(way: f32, s: f32) -> f32 {
    // (`way`: the cosine of the angle.)
    return evens(s) * pow(max(0.5 + 0.5 * way, 1e-6), s);
}

// How high the wave `k` (rad/m) is as chance has it, `at` its place in the square.
fn wave(at: vec2<i32>, k: vec2<f32>, len: f32, step: f32, square: u32) -> vec2<f32> {
    let w = sqrt(G * len);
    let way = k / len;
    let peak = sea.spectrum.y;
    let r = w / peak;
    // (Hasselmann: the waves at the peak all go with the wind, the longer and the shorter ones every way.)
    let s = select(9.77 * pow(r, -2.33 - 1.45 * (sea.wind.z * peak / G - 1.17)), 6.97 * pow(r, 4.06), r <= 1.0);
    // (A little of `swell`, 0.25, as Horvath has it: longer crests.)
    let own = jonswap(w, sea.spectrum.x, peak, 3.3) * spread(dot(way, sea.wind.xy), clamp(s, 0.05, 40.0) + 1.0 * tanh(1.0 / r));
    let far = jonswap(w, sea.spectrum.z, sea.spectrum.w, 6.0) * spread(dot(way, sea.swell.xy), 26.0);
    // S(k) = S(w, a) dw/dk / k.
    let energy = (own + far) * 0.5 * G / w / len;
    return chance(at, square) * 0.5 * sqrt(max(energy, 0.0)) * step;
}

// Transforms the line, four of its places to a thread, in four rounds of four. (Stockham's order: nothing has to be sorted.)
fn transform(j: u32) {
    var run = 1u;
    for (var stage = 0; stage < 4; stage++) {
        let part = j % run;
        let turn = 2.0 * PI * f32(part) / f32(run * 4u);
        var v: array<array<vec4<f32>, 2>, 4>;
        for (var r = 0u; r < 4u; r++) {
            let c = vec2<f32>(cos(turn * f32(r)), sin(turn * f32(r)));
            let x = line[j + r * 64u];
            v[r] = array<vec4<f32>, 2>(vec4<f32>(times(x[0].xy, c), times(x[0].zw, c)), vec4<f32>(times(x[1].xy, c), times(x[1].zw, c)));
        }
        workgroupBarrier();
        let to = (j / run) * run * 4u + part;
        for (var h = 0; h < 2; h++) {
            let a = v[0][h] + v[2][h];
            let b = v[0][h] - v[2][h];
            let c = v[1][h] + v[3][h];
            let d = v[1][h] - v[3][h];
            let id = vec4<f32>(-d.y, d.x, -d.w, d.z);
            line[to][h] = a + c;
            line[to + run][h] = b + id;
            line[to + 2u * run][h] = a - c;
            line[to + 3u * run][h] = b - id;
        }
        workgroupBarrier();
        run *= 4u;
    }
}

@compute @workgroup_size(64)
fn rows(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) j: u32) {
    let square = group.y;
    let step = 2.0 * PI / sea.lengths[square].x;
    let m = i32(group.x) - select(0, 256, group.x >= 128u);
    for (var r = 0u; r < 4u; r++) {
        let i = j + r * 64u;
        let at = vec2<i32>(i32(i) - select(0, 256, i >= 128u), m);
        let k = vec2<f32>(at) * step;
        let len = length(k);
        var out = array<vec4<f32>, 2>(vec4<f32>(0.0), vec4<f32>(0.0));
        if (len >= sea.lengths[square].y && len < sea.lengths[square].z) {
            // (Of turns that come round when the clock does.)
            let w = round(WAVES_PACE * sqrt(G * len) * CLOCK_TURN / (2.0 * PI));
            let turn = 2.0 * PI * fract(w * fract(sea.clock.x / CLOCK_TURN));
            let c = vec2<f32>(cos(turn), -sin(turn));
            let one = times(wave(at, k, len, step, square), c);
            let other = times(wave(-at, -k, len, step, square), c);
            let h = one + vec2<f32>(other.x, -other.y);
            let ih = vec2<f32>(-h.y, h.x);
            let way = k / len;
            // (Two real waves to each complex one: the second a quarter turn on.)
            let aside_x = ih * way.x;
            let aside_z = ih * way.y;
            let crossed = -h * k.x * way.y;
            let lean_x = ih * k.x;
            let lean_z = ih * k.y;
            let along_x = -h * k.x * way.x;
            let along_z = -h * k.y * way.y;
            out[0] = vec4<f32>(h.x - aside_x.y, h.y + aside_x.x, aside_z.x - crossed.y, aside_z.y + crossed.x);
            out[1] = vec4<f32>(lean_x.x - lean_z.y, lean_x.y + lean_z.x, along_x.x - along_z.y, along_x.y + along_z.x);
        }
        line[i] = out;
    }
    workgroupBarrier();
    transform(j);
    for (var r = 0u; r < 4u; r++) {
        let i = j + r * 64u;
        let to = 2u * ((square * N + group.x) * N + i);
        waves[to] = line[i][0];
        waves[to + 1u] = line[i][1];
    }
}

@compute @workgroup_size(64)
fn columns(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) j: u32) {
    let square = group.y;
    for (var r = 0u; r < 4u; r++) {
        let i = j + r * 64u;
        let from_ = 2u * ((square * N + i) * N + group.x);
        line[i] = array<vec4<f32>, 2>(waves[from_], waves[from_ + 1u]);
    }
    workgroupBarrier();
    transform(j);
    for (var r = 0u; r < 4u; r++) {
        let i = j + r * 64u;
        let a = line[i][0];
        let b = line[i][1];
        textureStore(moves_out, vec2<u32>(group.x, i), square, vec4<f32>(a.y, a.x, a.z, a.w));
        textureStore(leans_out, vec2<u32>(group.x, i), square, b);
    }
}

// The coarser versions, for what is far: each the mean of four.
@group(2) @binding(3) var finer: texture_2d_array<f32>;
@group(2) @binding(4) var coarser: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8, 3)
fn halve(@builtin(global_invocation_id) at: vec3<u32>) {
    let p = vec2<i32>(at.xy) * 2;
    let k = i32(at.z);
    let sum = textureLoad(finer, p, k, 0) + textureLoad(finer, p + vec2<i32>(1, 0), k, 0) + textureLoad(finer, p + vec2<i32>(0, 1), k, 0) + textureLoad(finer, p + vec2<i32>(1, 1), k, 0);
    textureStore(coarser, at.xy, k, 0.25 * sum);
}

// ------------------------------------------------------------- foam ---
@group(2) @binding(5) var foam_out: texture_storage_2d_array<rgba16float, write>;
@group(2) @binding(6) var<storage, read_write> felt: array<vec4<f32>, 1>;

// Where the waves press the surface together it breaks and is white, and what is white fades (as in Tessendorf, and the oceans made after him). Kept by
// the place that a bit of the surface has in calm water: so foam rides the waves by itself.
@compute @workgroup_size(8, 8, 2)
fn whiten(@builtin(global_invocation_id) at: vec3<u32>) {
    let k = i32(at.z);
    let corner = sea.foam[k];
    let cell = corner.xy + (((vec2<i32>(at.xy) - corner.xy) % FOAM_N) + FOAM_N) % FOAM_N;
    let wide = sea.foam_eye[k].z;
    let p = (vec2<f32>(cell - corner.xy) + 0.5) * wide - sea.foam_eye[k].xy;
    var had = vec2<f32>(0.0);
    if (sea.eye.w == 0 && all(cell >= corner.zw) && all(cell < corner.zw + FOAM_N)) {
        had = textureLoad(foam_map, at.xy, k, 0).xy;
        // (It spreads a little.)
        var round = vec2<f32>(0.0);
        for (var n = 0; n < 4; n++) {
            let d = array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1))[n];
            round += 0.25 * textureLoad(foam_map, (vec2<i32>(at.xy) + d + FOAM_N) % FOAM_N, k, 0).xy;
        }
        had = mix(had, round, min(sea.state.x * 40.0 / wide, 0.2));
    }
    let s = shore_at(p);
    var made = 0.0;
    if (s.covers > 0.0 && s.deep > -2.0) {
        let w = sea_weights(s);
        let surf = surf_at(p, s);
        var pressed = vec2<f32>(0.0);
        for (var n = 0; n < 3; n++) {
            let lod = log2(max(wide / (sea.squares[n].z / 256.0), 1.0));
            if (lod < 6.0) {
                pressed += w[n] * textureSampleLevel(sea_leans, round_, (p + sea.squares[n].xy) / sea.squares[n].z, n, lod).zw;
            }
        }
        made = smoothstep(0.0, 0.10, sea.state.y - (1.0 + pressed.x) * (1.0 + pressed.y)) * (1.0 - surf.much);
        made = max(made, surf.foam);
    }
    let dt = sea.state.x;
    let thick = min(max(had.x * exp(-dt / 1.3), min(had.x + made * dt * 7.0, made)), 1.0);
    let left = min(max(had.y * exp(-dt / mix(6.0, 14.0, smoothstep(6.0, 20.0, s.deep) * smoothstep(12.0, 26.0, sea.wind.z))), min(had.y + made * dt * 2.0, 0.8 * made)), 1.0);
    textureStore(foam_out, at.xy, k, vec4<f32>(thick, left, 0.0, 0.0));
}

// How high the waves lift the surface at the eye (cm), for the program: who swims goes up and down with them.
@compute @workgroup_size(1)
fn feel() {
    var p = vec2<f32>(0.0);
    var moved = vec3<f32>(0.0);
    for (var n = 0; n < 5; n++) {
        moved = sea_moved(p, shore_at(p), 40.0);
        p = -moved.xz;
    }
    felt[0] = vec4<f32>(moved.y, sea.clock.x, shore_at(p).covers, 0.0);
}
