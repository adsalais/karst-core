// The water of a torrent near the eye, as it really runs: shallow water on a square of cells round the camera, over
// the bed and the stones that the octrees have there. So it parts before a stone, heaps up against it, leaves a hollow and a
// wake behind, and does the same with what is built or dug in it. (After Chentanez and Müller, 2010: "Real-time
// simulation of large bodies of water with small scale details". globals.wgsl and the rest come before this file.)
//
// The river as world-builder has laid it (`base`, drawn from above) is what the water is drawn back to, slowly: it brings the
// water in and takes it out at the rim, and keeps the level near the one that is drawn further off.
//
// A cell keeps its place in the pictures as the camera moves: they come round. Only `base` begins at the square's corner.

struct Torrent {
    corner: vec4<i32>,   // the first cell of the square in the world, now and in the frame before (x, z)
    eye: vec4<f32>,      // xy: the eye from that corner (cm), zw: and from where the pictures come round
    time: vec4<f32>,     // x: seconds of a step, y: the clock, z: the first row to look for the bed in, w: not 0 to begin anew
};
@group(1) @binding(0) var<uniform> torrent: Torrent;
@group(1) @binding(1) var base_runs: texture_2d<f32>;   // how high the river lies above the lake (cm), how it runs (x, z, cm/s), 1: there is one
@group(1) @binding(2) var base_looks: texture_2d<f32>;  // how white, how much it falls, how far it has become a lake, how far aside (1: its shore)
@group(1) @binding(3) var bed: texture_2d<f32>;         // how high the ground is, or what stands on it (cm above the lake)
@group(1) @binding(4) var state: texture_2d<f32>;       // how deep the water is (cm), how fast it goes through the side to the next x and z (cm/s), foam
@group(2) @binding(0) var bed_out: texture_storage_2d<r32float, write>;
@group(2) @binding(1) var state_out: texture_storage_2d<rgba32float, write>;
@group(2) @binding(2) var shown_out: texture_storage_2d<rgba16float, write>;

const G: f32 = 981.0;
// Water as fast as this leaves no cell more than empty in a step.
fn fastest() -> f32 {
    return 0.45 * TORRENT_CELL / torrent.time.x;
}

// The river from above.
struct Laid {
    @builtin(position) clip: vec4<f32>,
    @location(0) runs: vec4<f32>,
    @location(1) looks: vec4<f32>,
    @location(2) across: vec2<f32>,
    @location(3) goes: vec2<f32>,     // when the water here set out (s), its speed (cm/s)
};

@vertex
fn vs_laid(@location(0) at: vec4<f32>, @location(1) going: vec4<f32>, @location(2) looks: vec3<f32>, @location(3) across: vec3<f32>) -> Laid {
    let rel = at.xyz + globals.dived.yzw;
    let p = (rel.xz + torrent.eye.xy) / (TORRENT_CELL * f32(TORRENT_N));
    // (A torrent's own speed is told for the eye: here no faster than the cells can follow.)
    let speed = going.w * 620.0 / max(going.w, 620.0);
    let runs = downstream(going.xy) * speed;
    return Laid(vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.5, 1.0), vec4<f32>(cam_alt() + rel.y, runs, 1.0), vec4<f32>(looks.x, much_falls(looks), across.z, 0.0), vec2<f32>(across.x, at.w), going.zw);
}

struct LaidOut {
    @location(0) runs: vec4<f32>,
    @location(1) looks: vec4<f32>,
};

@fragment
fn fs_laid(v: Laid) -> LaidOut {
    // (As white in the same places as it is from afar.)
    return LaidOut(v.runs, vec4<f32>(mix(ragged(v.looks.x, v.goes.x, v.across.x, max(v.goes.y, 20.0)), v.looks.x, smoothstep(0.35, 0.8, v.looks.y)), v.looks.yz, abs(v.across.x) / v.across.y));
}

fn round_(c: vec2<i32>) -> vec2<i32> {
    return (torrent.corner.xy + c) & vec2<i32>(TORRENT_N - 1);
}

fn within(c: vec2<i32>) -> bool {
    return all(c >= vec2<i32>(0)) && all(c < vec2<i32>(TORRENT_N));
}

const WALL: f32 = 1.0e7;

// How high the ground stands under each cell, a band of rows each frame: a ray down through the octrees.
@compute @workgroup_size(8, 8)
fn look_down(@builtin(global_invocation_id) id: vec3<u32>) {
    let kept = vec2<i32>(id.xy) + vec2<i32>(0, i32(torrent.time.z));
    let c = (kept - torrent.corner.xy) & vec2<i32>(TORRENT_N - 1);
    let laid = textureLoad(base_runs, c, 0);
    var high = WALL;
    if (laid.w > 0.0) {
        let over = laid.x + 350.0;
        let p = (vec2<f32>(c) + 0.5) * TORRENT_CELL - torrent.eye.xy;
        let hit = trace(vec3<f32>(p.x, over - cam_alt(), p.y), normalize(vec3<f32>(0.002, -1.0, 0.003)), 3u, 1024.0, 0.001, false, 0u, 0.0, 0.0);
        high = select(laid.x - 300.0, over - hit.t, hit.t >= 0.0);
        // (None deeper than that under the water: a fall goes past its rock.)
        high = max(high, laid.x - 300.0);
    }
    textureStore(bed_out, kept, vec4<f32>(high, 0.0, 0.0, 0.0));
}

fn state_at(c: vec2<i32>) -> vec4<f32> {
    return textureLoad(state, round_(clamp(c, vec2<i32>(0), vec2<i32>(TORRENT_N - 1))), 0);
}

fn bed_at(c: vec2<i32>) -> f32 {
    return textureLoad(bed, round_(clamp(c, vec2<i32>(0), vec2<i32>(TORRENT_N - 1))), 0).x;
}

// What the water holds at a place between the cells' middles.
fn between(p: vec2<f32>) -> vec4<f32> {
    let i = floor(p);
    let f = p - i;
    let c = vec2<i32>(i);
    return mix(mix(state_at(c), state_at(c + vec2<i32>(1, 0)), f.x), mix(state_at(c + vec2<i32>(0, 1)), state_at(c + vec2<i32>(1, 1)), f.x), f.y);
}

// How the surface's height drives the water through the side between two cells: no way up a bank that is higher than it.
fn driven(speed: f32, here: vec2<f32>, there: vec2<f32>) -> f32 {
    let a = here.x + here.y;
    let b = there.x + there.y;
    if (here.y < 0.5 && here.x > b || there.y < 0.5 && there.x > a) {
        return 0.0;
    }
    // (Down a fall no more than down a steep slope: it is drawn back to the speed it was given anyway. And a stone's side stops it, but does not throw it back.)
    let steep = G * torrent.time.x * (b - a) / TORRENT_CELL;
    let most = 1.5 * G * torrent.time.x;
    return speed - clamp(steep, min(speed, 0.0) - most, max(speed, 0.0) + most);
}

// How fast the water goes, and its foam.
@compute @workgroup_size(8, 8)
fn run(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = vec2<i32>(id.xy);
    let laid = textureLoad(base_runs, c, 0);
    let kept = round_(c);
    if (laid.w == 0.0) {
        textureStore(state_out, kept, vec4<f32>(0.0));
        return;
    }
    let looks = textureLoad(base_looks, c, 0);
    let ground = bed_at(c);
    let then = torrent.corner.xy + c - torrent.corner.zw;
    if (torrent.time.w > 0.0 || any(then < vec2<i32>(0)) || any(then >= vec2<i32>(TORRENT_N))) {
        textureStore(state_out, kept, vec4<f32>(max(laid.x - ground, 0.0), laid.yz, 0.4 * looks.x));
        return;
    }
    let dt = torrent.time.x;
    let per = dt / TORRENT_CELL;
    let s = state_at(c);
    let west = state_at(c - vec2<i32>(1, 0));
    let north = state_at(c - vec2<i32>(0, 1));
    let east = state_at(c + vec2<i32>(1, 0));
    let south = state_at(c + vec2<i32>(0, 1));
    let p = vec2<f32>(c);
    // Each goes on with what comes to its place.
    let at_x = vec2<f32>(s.y, 0.25 * (s.z + north.z + east.z + state_at(c + vec2<i32>(1, -1)).z));
    let at_z = vec2<f32>(0.25 * (s.y + west.y + south.y + state_at(c + vec2<i32>(-1, 1)).y), s.z);
    let middle = 0.5 * vec2<f32>(s.y + west.y, s.z + north.z);
    var v = vec2<f32>(between(p - at_x * per).y, between(p - at_z * per).z);
    var foam = between(p - middle * per).w;
    v.x = driven(v.x, vec2<f32>(ground, s.x), vec2<f32>(bed_at(c + vec2<i32>(1, 0)), east.x));
    v.y = driven(v.y, vec2<f32>(ground, s.x), vec2<f32>(bed_at(c + vec2<i32>(0, 1)), south.x));
    let wet = smoothstep(1.0, 8.0, s.x);
    let falls = smoothstep(0.1, 0.5, looks.y);
    // The bed holds it back, the more the shallower it is.
    v /= 1.0 + dt * 0.012 * length(middle) / max(s.x, 4.0);
    // Back to the river as it was laid, and never quite the same: lumps of water that come down with it.
    let world = vec2<f32>((torrent.corner.xy + c) & vec2<i32>(8191)) * TORRENT_CELL;
    let gusts = vec2<f32>(lumps(vec3<f32>(world / 170.0, 1.3 * torrent.time.y), 1u), lumps(vec3<f32>(world / 170.0, 1.3 * torrent.time.y), 2u)) - 0.5;
    v += dt * wet * (mix(0.9, 9.0, falls) * (laid.yz - v) + 5.0 * looks.x * length(laid.yz) * gusts);
    v = clamp(v, vec2<f32>(-fastest()), vec2<f32>(fastest()));
    // It turns white where it is pressed together (before a stone, and where fast water runs into slow), where it is sheared and where it stands steep.
    let pressed = -(s.y - west.y + s.z - north.z) / TORRENT_CELL;
    let sheared = abs((south.y - s.y) - (east.z - s.z)) / TORRENT_CELL;
    let steep = length(vec2<f32>(bed_at(c + vec2<i32>(1, 0)) + east.x - ground - s.x, bed_at(c + vec2<i32>(0, 1)) + south.x - ground - s.x) * vec2<f32>(f32(min(east.x, s.x) > 8.0), f32(min(south.x, s.x) > 8.0))) / TORRENT_CELL;
    let beaten = wet * (6.0 * smoothstep(2.0, 9.0, pressed) + 2.5 * smoothstep(6.0, 22.0, sheared) + 2.0 * smoothstep(0.35, 1.1, steep)) + 8.0 * falls;
    foam += dt * beaten * (1.0 - foam);
    let fades = mix(0.7, 1.7, looks.x);
    foam *= exp(-dt / fades);
    // At the least what the river has there, seen from afar (`foam_of` in river_seen.wgsl): with only what it makes itself, rapids lost their foam as one came near.
    foam += max(0.8 * looks.x * (1.0 - 0.5 * looks.w * looks.w) - foam, 0.0) * (1.0 - exp(-3.0 * dt));
    textureStore(state_out, kept, vec4<f32>(s.x, v, foam));
}

// A smooth noise in space, 0 to 1.
fn lumps(p: vec3<f32>, kind: u32) -> f32 {
    let i = vec3<i32>(floor(p));
    let f0 = fract(p);
    let f = f0 * f0 * (3.0 - 2.0 * f0);
    var sum = 0.0;
    for (var k = 0; k < 8; k++) {
        let by = vec3<i32>(k & 1, (k >> 1u) & 1, k >> 2u);
        let q = vec3<u32>(i + by);
        let lot = f32(pcg(q.x + pcg(q.y + pcg(q.z + kind * 7919u))) >> 8u) / 16777216.0;
        let w = mix(1.0 - f, f, vec3<f32>(by));
        sum += lot * w.x * w.y * w.z;
    }
    return sum;
}

// How deep it is after that: each side takes from the cell the water comes from.
@compute @workgroup_size(8, 8)
fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = vec2<i32>(id.xy);
    let laid = textureLoad(base_runs, c, 0);
    let kept = round_(c);
    if (laid.w == 0.0) {
        textureStore(state_out, kept, vec4<f32>(0.0));
        return;
    }
    let s = state_at(c);
    let west = state_at(c - vec2<i32>(1, 0));
    let north = state_at(c - vec2<i32>(0, 1));
    let east = state_at(c + vec2<i32>(1, 0));
    let south = state_at(c + vec2<i32>(0, 1));
    let out = s.y * select(east.x, s.x, s.y > 0.0) + s.z * select(south.x, s.x, s.z > 0.0);
    let into = west.y * select(s.x, west.x, west.y > 0.0) + north.z * select(s.x, north.x, north.z > 0.0);
    var deep = max(s.x + torrent.time.x / TORRENT_CELL * (into - out), 0.0);
    let ground = bed_at(c);
    let falls = smoothstep(0.1, 0.5, textureLoad(base_looks, c, 0).y);
    let own = max(laid.x - ground, 0.0);
    deep += (own - deep) * (1.0 - exp(-torrent.time.x * mix(1.1, 20.0, falls)));
    deep = clamp(deep, 0.0, max(laid.x + 55.0 - ground, 0.0));
    textureStore(state_out, kept, vec4<f32>(deep, s.yzw));
}

// What the water's surface is drawn with: how much higher it stands than the river was laid (cm), foam, how it runs (cm/s).
// (The mean of the nine cells round each, those with water: it goes on into the stones that stand in it, as far as the ground hides it.)
@compute @workgroup_size(8, 8)
fn show(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = vec2<i32>(id.xy);
    let laid = textureLoad(base_runs, c, 0);
    var sum = vec4<f32>(0.0);
    var all_ = 0.0;
    if (laid.w > 0.0) {
        for (var k = 0; k < 9; k++) {
            let by = vec2<i32>(k % 3, k / 3) - 1;
            let q = c + by;
            if (!within(q)) {
                continue;
            }
            let there = textureLoad(base_runs, q, 0);
            let s = state_at(q);
            let weight = f32((2 - abs(by.x)) * (2 - abs(by.y))) * smoothstep(1.5, 12.0, s.x) * there.w;
            if (weight > 0.0) {
                sum += weight * vec4<f32>(bed_at(q) + s.x - there.x, s.w, s.yz);
                all_ += weight;
            }
        }
    }
    textureStore(shown_out, round_(c), select(vec4<f32>(-40.0, 0.0, laid.yz), sum / max(all_, 1.0e-3), all_ > 0.0));
}
