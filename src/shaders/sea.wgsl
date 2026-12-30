// The shape of the water of the sea and the lakes, for all that draw it or ask
// where it is: the waves that ocean.wgsl has made in its three squares, held
// back by the land and the shallows (shore.rs), and the breakers on the shore.
// Places are from the camera (cm, x and z), before the waves move them aside.

struct Sea {
    squares: array<vec4<f32>, 3>,   // of each square of waves: where the eye is in it (cm), how wide it is (cm), how high its waves are (m, the highest third)
    lengths: array<vec4<f32>, 3>,   // how wide (m), its least and greatest wave number (rad/m)
    spectrum: vec4<f32>,            // of the wind's waves and of the swell: how strong and where highest (`Sea` in sea.rs)
    wind: vec4<f32>,                // xy: where it blows to, z: m/s, w: the way over the open sea after which its waves grow no more (m)
    swell: vec4<f32>,               // xy: where it runs to, z: its share of the energy in the first square, w: `alpha` of the wind's waves
    surf: vec4<f32>,                // how many waves have broken (whole, and the part of the next), the seconds from one to the next, how high they come (m)
    state: vec4<f32>,               // x: seconds since the last frame, y: where the surface is pressed together this much it breaks, z: how much of the open sea is white, w: how far waves have a shape (cm)
    shore: array<vec4<f32>, 2>,     // of each map of the shores: the eye from its corner (cm), its cells (cm)
    foam: array<vec4<i32>, 2>,      // of each map of the foam: its corner in cells, now and in the frame before
    foam_eye: array<vec4<f32>, 2>,  // the eye from that corner (cm), its cells (cm)
    eye: vec4<i32>,                 // where the eye is in the world, whole cm; w: not 0 in the first frame
    eye_rest: vec4<f32>,            // xz: and the rest of it; y: how high it is over the water nearest to it, w: over the sea (cm)
    clock: vec4<f32>,               // x: seconds (`Globals.clock`)
};
@group(1) @binding(0) var<uniform> sea: Sea;
@group(1) @binding(1) var sea_moves: texture_2d_array<f32>;    // of each square: how far the surface is moved aside, up, aside (m)
@group(1) @binding(2) var sea_leans: texture_2d_array<f32>;    // how it leans along x and z, and how it is stretched along each
@group(1) @binding(3) var round_: sampler;                     // the squares repeat
@group(1) @binding(4) var shore_levels: texture_2d_array<f32>; // `shore::Map::levels`
@group(1) @binding(5) var shore_told: texture_2d_array<f32>;   // `told`
@group(1) @binding(6) var shore_covers: texture_2d_array<f32>; // `covers`
@group(1) @binding(7) var smooth_: sampler;
@group(1) @binding(8) var foam_map: texture_2d_array<f32>;     // x: foam, y: what is left of it for long

const SHORE_N: f32 = 256.0;
const FOAM_N: i32 = 512;
const NO_WATER: f32 = -1.0e8;

struct Shore {
    deep: f32,      // m, below 0: land, so much higher than the water
    time: f32,      // a wave's time to the shore (s)
    wind: f32,      // how open to the wind and to the swell
    swell: f32,
    covers: f32,    // 0: the surface lies flat here and other pieces draw it
    near: f32,      // how much of this is by the finer map
};

fn shore_at(p: vec2<f32>) -> Shore {
    let a = (p + sea.shore[0].xy) / (sea.shore[0].z * SHORE_N);
    let b = (p + sea.shore[1].xy) / (sea.shore[1].z * SHORE_N);
    let off = max(abs(a.x - 0.5), abs(a.y - 0.5));
    let near = 1.0 - smoothstep(0.40, 0.48, off);
    var told = vec4<f32>(0.0);
    var covers = 0.0;
    if (near > 0.0) {
        told = near * textureSampleLevel(shore_told, smooth_, a, 0, 0.0);
        covers = near * textureSampleLevel(shore_covers, smooth_, a, 0, 0.0).x;
    }
    if (near < 1.0) {
        told += (1.0 - near) * textureSampleLevel(shore_told, smooth_, b, 1, 0.0);
        covers += (1.0 - near) * textureSampleLevel(shore_covers, smooth_, b, 1, 0.0).x;
    }
    let far = length(p) / sea.state.w;
    if (far >= 1.0) {
        covers = 0.0;
    }
    return Shore(told.x, told.y, told.z, told.w, covers, near);
}

// How high the water stands over the sea at a place (cm).
fn level_at(p: vec2<f32>) -> f32 {
    let k = select(1, 0, all(abs((p + sea.shore[0].xy) / (sea.shore[0].z * SHORE_N) - 0.5) < vec2<f32>(0.48)));
    let cell = clamp(vec2<i32>(floor((p + sea.shore[k].xy) / sea.shore[k].z)), vec2<i32>(0), vec2<i32>(i32(SHORE_N) - 1));
    return textureLoad(shore_levels, cell, k, 0).x;
}

fn sea_hash(v: vec3<i32>) -> f32 {
    return f32(pcg(u32(v.x) ^ pcg(u32(v.y) ^ pcg(u32(v.z)))) & 65535u) / 65535.0;
}

// Smooth lumps some `size` cm wide, 0 to 1, that lie in the world. `turn`: along x is measured this way (1, 0: as the world's).
fn sea_lumps(p: vec2<f32>, size: f32, seed: i32) -> f32 {
    let whole = floor(vec2<f32>(sea.eye.xz) / size);
    let q = (vec2<f32>(sea.eye.xz) - whole * size + sea.eye_rest.xz + p) / size;
    let cell = floor(q);
    let f = q - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let c = vec2<i32>(whole) + vec2<i32>(cell);
    let a = mix(sea_hash(vec3<i32>(c, seed)), sea_hash(vec3<i32>(c + vec2<i32>(1, 0), seed)), u.x);
    let b = mix(sea_hash(vec3<i32>(c + vec2<i32>(0, 1), seed)), sea_hash(vec3<i32>(c + vec2<i32>(1, 1), seed)), u.x);
    return mix(a, b, u.y);
}

// How much there is of the waves of each square, 0 to 1, by how far the wind has blown to here.
fn sea_open(s: Shore) -> vec3<f32> {
    let blown = max(s.wind * s.wind * 3.0e5, 60.0);
    let own = sea.spectrum.y;
    let here = max(own, 22.0 * pow(96.2 / (max(sea.wind.z, 0.5) * blown), 1.0 / 3.0));
    // (Their height goes with the root of that way; and none are longer than those at the peak there.)
    let r = pow(vec3<f32>(here) / vec3<f32>(2.0, 3.2, 7.0), vec3<f32>(4.0)) - pow(vec3<f32>(own) / vec3<f32>(2.0, 3.2, 7.0), vec3<f32>(4.0));
    var w = exp(-0.625 * r) * vec3<f32>(sqrt(min(blown / sea.wind.w, 1.0)), 1.0, 1.0);
    w.x = sqrt(mix(w.x * w.x, s.swell * s.swell, sea.swell.z));
    return w;
}

// The same with what the shallows leave of them: no wave is higher than a share of the depth.
fn sea_weights(s: Shore) -> vec3<f32> {
    let w = sea_open(s) * smoothstep(0.0, 0.6, s.covers);
    let high = vec3<f32>(sea.squares[0].w, sea.squares[1].w, sea.squares[2].w);
    let over = w * high / (0.42 * max(s.deep, 0.0) + 0.004);
    return w / sqrt(1.0 + over * over);
}

struct Surf {
    up: f32,      // m
    aside: f32,   // toward the shore (m)
    foam: f32,    // white water made there, 0 to 1
    much: f32,    // how much of the waves here are breakers
};

// The breakers. A wave comes to a place at a time that its way to the shore tells, so their crests bend as those do; it rises as it
// comes into the shallows, leans over where it is 0.78 times as high as the water is deep, falls, and goes on as a roll of foam.
fn surf_at(p: vec2<f32>, s: Shore) -> Surf {
    let comes = sea.surf.w * sea_open(s).x * smoothstep(0.0, 0.6, s.covers);
    if (s.near < 0.05 || comes < 0.03 || s.deep > 6.0 * comes + 1.0) {
        return Surf(0.0, 0.0, 0.0, 0.0);
    }
    // (Nothing in the sea is as regular as that: crests bend by themselves, and no two come at the same time after each other. Even ones were like the lines of a map.)
    let turns = sea.surf.y + s.time / sea.surf.z + 1.5 * (sea_lumps(p, 23000.0, 3000) - 0.5) + 0.7 * (sea_lumps(p, 7100.0, 3001) - 0.5);
    let nth = floor(turns);
    let f = turns - nth;
    let which = i32(sea.surf.x + nth) % 1024;
    // (High ones come some together and then low ones, and none is as high all along: it ends, and another begins aside.)
    let some = 0.60 + 0.55 * sea_hash(vec3<i32>(which, 7, 7)) * (0.5 + sea_hash(vec3<i32>(which / 5, 8, 8)));
    let own = some * (0.12 + 1.25 * smoothstep(0.12, 0.85, sea_lumps(p, 9700.0, which))) * (0.72 + 0.5 * sea_lumps(p, 2600.0, which + 1024));
    let h = max(s.deep, 0.01);
    let full = comes * own * clamp(pow(2.0 * comes / h, 0.25), 1.0, 1.45);
    let ratio = full / (0.78 * h);
    let much = smoothstep(0.18, 0.50, ratio) * s.near;
    let high = min(full, h * mix(0.78, 0.50, smoothstep(1.0, 1.9, ratio)));
    let breaks = smoothstep(0.72, 1.05, ratio);
    let curls = breaks * (1.0 - smoothstep(1.15, 1.8, ratio));
    let u = f - 0.5 - 0.36 * (sea_lumps(p, 12500.0, which + 2048) - 0.5);
    let wide = select(mix(0.17, 0.21, breaks), mix(0.17, 0.045, breaks), u < 0.0);
    let crest = exp(-(u / wide) * (u / wide)) * smoothstep(0.0, 0.10, f) * (1.0 - smoothstep(0.90, 1.0, f));
    var up = much * high * (crest - 0.22);
    let aside = much * high * crest * (0.30 * breaks + 0.85 * curls);
    // (White where the lip falls while it curls, its front still clear water; then all down the front, a roll of foam.)
    let rolled = smoothstep(1.10, 1.6, ratio);
    let lip = smoothstep(0.80, 0.97, crest) * (1.0 - smoothstep(0.02, 0.07, u));
    let roll = smoothstep(0.12, 0.5, crest) * (1.0 - smoothstep(0.02, 0.10, u));
    var foam = much * breaks * mix(lip, roll, rolled);
    // What is left of them runs up the beach and back.
    let reach = clamp(0.40 * comes, 0.03, 1.4) * (0.35 + 0.7 * sea_lumps(p, 2100.0, 2048) + 0.5 * sea_lumps(p, 640.0, 2050) + 0.25 * sea_lumps(p, 210.0, 2051));
    let since = fract(sea.surf.y + 0.5 + 0.55 * sea_lumps(p, 4300.0, 2049) + 0.12 * sea_lumps(p, 900.0, 2052));
    let by = (1.0 - smoothstep(0.5 * reach, 3.0 * reach, s.deep)) * s.near;
    let runs = smoothstep(0.0, 0.28, since) * (1.0 - smoothstep(0.28, 1.0, since));
    up += by * reach * (runs - 0.25);
    foam = max(foam, 0.75 * by * smoothstep(0.02, 0.2, since) * (1.0 - smoothstep(0.2, 0.42, since)));
    return Surf(up, aside, foam, max(much, by));
}

// Toward the shore.
fn ashore(p: vec2<f32>) -> vec2<f32> {
    let e = vec2<f32>(1200.0, 0.0);
    let g = vec2<f32>(shore_at(p + e.xy).time - shore_at(p - e.xy).time, shore_at(p + e.yx).time - shore_at(p - e.yx).time);
    return -g / max(length(g), 1e-4);
}

// How far the waves move the surface that lies at `p` in calm water: aside, up, aside (cm). `cell`: how fine it is asked for (cm).
fn sea_moved(p: vec2<f32>, s: Shore, cell: f32) -> vec3<f32> {
    var w = sea_weights(s);
    let surf = surf_at(p, s);
    w.x *= 1.0 - 0.75 * surf.much;
    var moved = vec3<f32>(0.0);
    for (var k = 0; k < 3; k++) {
        let texel = sea.squares[k].z / 256.0;
        let lod = log2(max(cell / texel, 1.0));
        if (w[k] > 0.002 && lod < 6.0) {
            moved += w[k] * textureSampleLevel(sea_moves, round_, (p + sea.squares[k].xy) / sea.squares[k].z, k, lod).xyz;
        }
    }
    moved.y += surf.up;
    if (surf.aside > 0.01) {
        let way = ashore(p);
        moved += vec3<f32>(way.x, 0.0, way.y) * surf.aside;
    }
    return moved * 100.0 * (1.0 - smoothstep(0.55, 0.98, length(p) / sea.state.w));
}
