// The water that lies still but for its waves, sea and lakes: how far its surface is in
// each pixel, which way it faces and how white it is. Round the camera it is a net of
// squares, wider and wider ones, that the waves move (`sea_moved`); beyond, and where
// two waters lie close together, the flat pieces of water.rs, that look the same but
// for having no shape. (globals.wgsl and the rest, and sea.wgsl come before this file.)

const NET: u32 = 32u;

struct SeaSeen {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,      // from the camera (cm)
    @location(1) calm: vec2<f32>,     // where it lies in calm water
    @location(2) told: vec2<f32>,     // its level over the sea in calm water (cm), 1: it is of the net
};

@vertex
fn vs_net(@builtin(vertex_index) i: u32, @location(0) tile: vec4<f32>) -> SeaSeen {
    var at = vec2<f32>(f32(i % (NET + 1u)), f32(i / (NET + 1u)));
    let cell = tile.z / f32(NET);
    // (Toward its end each width goes over into the next, twice as wide.)
    let far = length(vec3<f32>(tile.xy + at * cell, sea.eye_rest.y));
    let goes = clamp((far / tile.w - 0.72) / 0.24, 0.0, 1.0);
    at -= (at % vec2<f32>(2.0)) * goes;
    let p = tile.xy + at * cell;
    let own = level_at(p);
    let s = shore_at(p);
    var moved = vec3<f32>(0.0);
    if (s.covers > 0.0) {
        moved = sea_moved(p, s, cell * (1.0 + goes));
    }
    let rel = vec3<f32>(p.x + moved.x, max(own, NO_WATER) - sea.eye_rest.w + moved.y, p.y + moved.z);
    return SeaSeen(globals.view_proj * vec4<f32>(rel, 1.0), rel, p, vec2<f32>(own, 1.0));
}

@vertex
fn vs_flat(@builtin(vertex_index) i: u32, @location(0) corner: vec3<f32>, @location(1) wide: vec2<f32>) -> SeaSeen {
    let rel = corner + vec3<f32>(wide.x * f32(i & 1u), 0.0, wide.y * f32(i >> 1u));
    return SeaSeen(globals.view_proj * vec4<f32>(rel, 1.0), rel, rel.xz, vec2<f32>(rel.y + sea.eye_rest.w, 0.0));
}

struct SeaOut {
    @location(0) far: vec4<f32>,     // how far (cm), how rough what is finer than a pixel makes it (the spread of its slopes)
    @location(1) flow: vec4<f32>,    // how it leans (x, z), how white it is, -1 - how high on a wave it is (0 to 1)
};

// How white the foam looks (x), and how its lumps lean (yz). Thick it is whole; as it thins it opens into a net round holes that grow; and the harder it
// blows on the open sea the more it lies in streaks along the wind. (`p` is in calm water: the foam rides the waves.)
fn foam_looks(p: vec2<f32>, foam: vec2<f32>, pixel: f32, open: f32) -> vec3<f32> {
    var much = clamp(max(foam.x, 0.62 * foam.y), 0.0, 1.0);
    if (much < 0.01) {
        return vec3<f32>(0.0);
    }
    let blows = smoothstep(9.0, 24.0, sea.wind.z) * open;
    // (The eye's place within 10 km, along the wind and across it.)
    let eye = vec2<f32>(sea.eye.xz % vec2<i32>(1 << 20)) + sea.eye_rest.xz + p;
    var q = vec2<f32>(dot(eye, sea.wind.xy), dot(eye, vec2<f32>(-sea.wind.y, sea.wind.x)));
    // (It gathers in rafts, with clear water between them.)
    let rafts = 0.6 * foam_noise(q / vec2<f32>(710.0 * (1.0 + 2.0 * blows), 710.0), 94) + 0.4 * foam_noise(q / 290.0, 95);
    much = clamp(much * mix(0.35 + 1.3 * rafts, 1.0, smoothstep(0.6, 0.95, much)), 0.0, 1.0);
    q += 210.0 * (vec2<f32>(foam_noise(q / 330.0, 90), foam_noise(q / 330.0, 91)) - 0.5) + 70.0 * (vec2<f32>(foam_noise(q / 93.0, 92), foam_noise(q / 93.0, 93)) - 0.5);
    let long = vec2<f32>(1.0 + 3.0 * blows, 1.0);
    // Three nets, each in the threads of the wider one, torn by a noise: one net alone is a giraffe's coat.
    let wide = 1.0 - smoothstep(60.0, 200.0, pixel);
    let fine = 1.0 - smoothstep(14.0, 50.0, pixel);
    let least = 1.0 - smoothstep(4.0, 14.0, pixel);
    if (wide <= 0.0) {
        return vec3<f32>(0.7 * much, 0.0, 0.0);
    }
    let torn = 0.6 * foam_noise(q / (120.0 * long), 96) + 0.4 * foam_noise(q / 47.0, 97);
    var lies = 0.42 * (1.0 - foam_net(q / (250.0 * long), 1)) + 0.58 * torn;
    if (fine > 0.0) {
        lies = mix(lies, 0.68 * lies + 0.32 * (1.0 - foam_net(q / (71.0 * long), 2)), fine);
    }
    if (least > 0.0) {
        lies = mix(lies, 0.80 * lies + 0.20 * (1.0 - foam_net(q / 19.0, 3)), least);
    }
    // (Spread over 0 to 1 again, as means crowd round the middle.)
    lies = clamp((lies - 0.28) / 0.50, 0.0, 1.0);
    let edge = 0.10 + 0.25 * (1.0 - fine);
    var white = smoothstep(1.0 - much, 1.0 - much + edge, lies * 0.98);
    // (Bubbles let the water through where it is thin.)
    let grain = foam_noise(q / 9.0, 3);
    white *= mix(1.0, 0.55 + 0.45 * grain, (1.0 - much) * (1.0 - smoothstep(2.0, 7.0, pixel))) * mix(0.6, 1.0, much);
    let lumps = (vec2<f32>(foam_noise(q / 38.0, 4), foam_noise(q / 38.0, 5)) - 0.5) * fine + 0.6 * (vec2<f32>(grain, foam_noise(q / 9.0, 6)) - 0.5) * (1.0 - smoothstep(2.0, 7.0, pixel));
    return vec3<f32>(mix(0.7 * much, white, wide), 1.1 * lumps * white);
}

// Round scattered points: how much nearer the nearest is than the next (0: on the line between two).
fn foam_net(q: vec2<f32>, seed: i32) -> f32 {
    let c = floor(q);
    let f = q - c;
    var one = 8.0;
    var two = 8.0;
    for (var k = 0; k < 9; k++) {
        let d = vec2<f32>(f32(k % 3 - 1), f32(k / 3 - 1));
        let h = pcg(u32(i32(c.x + d.x)) ^ pcg(u32(i32(c.y + d.y)) ^ pcg(u32(seed + 40))));
        let v = d + vec2<f32>(f32(h & 65535u), f32(h >> 16u)) / 65535.0 - f;
        let far = dot(v, v);
        two = min(two, max(far, one));
        one = min(one, far);
    }
    return clamp(1.25 * (sqrt(two) - sqrt(one)), 0.0, 1.0);
}

fn foam_noise(q: vec2<f32>, seed: i32) -> f32 {
    let c = floor(q);
    let f = q - c;
    let u = f * f * (3.0 - 2.0 * f);
    let i = vec2<i32>(c);
    let one = mix(sea_hash(vec3<i32>(i, 77 + seed)), sea_hash(vec3<i32>(i + vec2<i32>(1, 0), 77 + seed)), u.x);
    let two = mix(sea_hash(vec3<i32>(i + vec2<i32>(0, 1), 77 + seed)), sea_hash(vec3<i32>(i + vec2<i32>(1, 1), 77 + seed)), u.x);
    return mix(one, two, u.y);
}

@fragment
fn fs_sea(v: SeaSeen) -> SeaOut {
    // (A little wider than a pixel: what a wave of two pixels mirrors flickers.)
    let dx = 1.6 * dpdx(v.calm);
    let dz = 1.6 * dpdy(v.calm);
    let turns = fwidth(v.told.x);
    let s = shore_at(v.calm);
    let of_net = v.told.y > 0.5;
    if (of_net != (s.covers > 0.0)) {
        discard;
    }
    // (Where the net goes from one water to another it is none.)
    if (of_net && (turns > 0.5 || v.told.x < NO_WATER)) {
        discard;
    }
    let far = length(v.rel);
    let pixel = max(length(dx), length(dz));
    let narrow = max(min(length(dx), length(dz)), 1e-3);
    var w = sea_weights(s);
    if (!of_net) {
        w = sea_open(s);
    }
    let surf = surf_at(v.calm, s);
    w.x *= 1.0 - 0.75 * surf.much;
    var lean = vec4<f32>(0.0);
    for (var k = 0; k < 3; k++) {
        let wide = sea.squares[k].z;
        lean += w[k] * textureSampleGrad(sea_leans, round_, (v.calm + sea.squares[k].xy) / wide, k, dx / wide, dz / wide);
    }
    var slope = lean.xy / max(vec2<f32>(1.0) + lean.zw, vec2<f32>(0.35));
    if (surf.much > 0.0) {
        let e = max(18.0, pixel);
        let x = v.calm + vec2<f32>(e, 0.0);
        let z = v.calm + vec2<f32>(0.0, e);
        let own = vec2<f32>(surf_at(x, shore_at(x)).up, surf_at(z, shore_at(z)).up) - surf.up;
        slope += clamp(own * 100.0 / e, vec2<f32>(-1.6), vec2<f32>(1.6));
    }
    // What is finer than the pixel: the spread of slopes that the spectrum has beyond it, whose waves all have as much of (`alpha` / 2 for each time they are e times shorter).
    let beyond = max(PI_ / (0.01 * sqrt(pixel * narrow)), sea.spectrum.y * sea.spectrum.y / 9.81);
    let rough = 0.5 * sea.swell.w * log(max(370.0 / beyond, 1.0)) * mix(w.z, 1.0, 0.15);
    // Foam: by the finer map near the eye, by the wider one further, and from its end on as much as there is of it on the mean.
    var foam = vec2<f32>(0.0);
    let off = max(abs(v.calm.x), abs(v.calm.y));
    let ends = vec2<f32>(sea.foam_eye[0].z, sea.foam_eye[1].z) * f32(FOAM_N) * 0.5;
    let near = 1.0 - smoothstep(0.6 * ends.x, 0.92 * ends.x, off);
    let middle = 1.0 - smoothstep(0.5 * ends.y, 0.92 * ends.y, off);
    if (near > 0.0) {
        foam += near * textureSampleLevel(foam_map, round_, (v.calm + sea.foam_eye[0].xy) / (2.0 * ends.x) + vec2<f32>(sea.foam[0].xy & vec2<i32>(FOAM_N - 1)) / f32(FOAM_N), 0, 0.0).xy;
    }
    if (near < 1.0 && middle > 0.0) {
        foam += (1.0 - near) * middle * textureSampleLevel(foam_map, round_, (v.calm + sea.foam_eye[1].xy) / (2.0 * ends.y) + vec2<f32>(sea.foam[1].xy & vec2<i32>(FOAM_N - 1)) / f32(FOAM_N), 1, 0.0).xy;
    }
    let looks = foam_looks(v.calm, foam, pixel / 1.6, smoothstep(4.0, 15.0, s.deep));
    var white = looks.x;
    slope += looks.yz;
    white += (1.0 - max(near, middle)) * sea.state.z * w.x;
    let high = clamp(0.5 + (v.rel.y + sea.eye_rest.w - v.told.x) / (100.0 * (sea.squares[0].w + sea.squares[1].w) + 10.0), 0.0, 1.0);
    return SeaOut(vec4<f32>(far, sqrt(rough), 0.0, 0.0), vec4<f32>(slope, clamp(white, 0.0, 1.0), -1.0 - high));
}
const PI_: f32 = 3.14159265;
