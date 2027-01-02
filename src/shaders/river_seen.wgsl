// The rivers' water (water.rs, `Streams`), drawn like the lakes' (water_seen.wgsl): how far it is, and
// how it moves: which way its surface faces and where it is white. (globals.wgsl and the rest come
// before this file; TURN is that of rivers.rs.)
//
// The patterns lie in the time the water takes to a place (`time`), less the clock: so each lump of
// foam goes at the speed of the water it is in, and is drawn out where that speeds up. That
// alone makes the tongues before a rapid and the strands of a fall. Three kinds of pattern:
// what goes with the water, waves that go on it at half its speed, and those that
// stand still over the stones of the bed while the water runs through them.

// Near the eye the water runs over the bed there really is (torrent.wgsl): how it stands and goes, and the pictures of foam (0), small waves (1)
// and strands (2) that are drawn on it: a height, another number, and how the height changes along both ways (torrent.rs).
struct Torrent {
    corner: vec4<i32>,
    eye: vec4<f32>,
    time: vec4<f32>,
};
@group(1) @binding(0) var<uniform> torrent: Torrent;
@group(1) @binding(1) var torrent_shown: texture_2d<f32>;
@group(1) @binding(2) var foams: texture_2d_array<f32>;
@group(1) @binding(3) var again: sampler;
const TORRENT_WIDE: f32 = TORRENT_CELL * f32(TORRENT_N);

// How much a river so wide (half of it, cm), so far off, is told by the ground: its beds and banks are many of the cells there.
fn told_by_ground(half: f32, away: f32) -> f32 {
    return smoothstep(3.0, 7.0, half / (0.003 * away));
}

struct Flowing {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,       // from the camera (cm)
    @location(1) across: vec2<f32>,    // how far aside from the middle (cm), and half the width
    @location(2) going: vec3<f32>,     // time (s), speed (cm/s), how much it goes down for each cm
    @location(3) looks: vec2<f32>,     // how white, how much it falls
    @location(4) aside: vec2<f32>,
    @location(5) share: vec2<f32>,     // how much of it is water, how far it has become the lake that it runs into
};

@vertex
fn vs_river(@location(0) at: vec4<f32>, @location(1) going: vec4<f32>, @location(2) looks: vec3<f32>, @location(3) across: vec3<f32>) -> Flowing {
    return corner(at, going, looks, across);
}

// How thick a fall is in its middle (cm).
fn thick(half: f32, falls: f32) -> f32 {
    return clamp(0.13 * half, 25.0, 130.0) * smoothstep(0.10, 0.75, falls);
}

// It is round: full in its middle, and at its sides it bends back to the rock and goes into it. (As thick up to its sides it was a board that stood off the wall, and from beside it a thin line in the air.)
// How far it stands out (cm) so far from its middle (1: its side), and how fast that changes with it.
const TUCKS: f32 = 70.0;
fn round_of(edge: f32, full: f32, falls: f32) -> vec2<f32> {
    let e = min(edge, 1.25);
    let e2 = e * e;
    let back = TUCKS * smoothstep(0.1, 0.6, falls);
    return vec2<f32>(full * (1.0 - e2 * e2) - back * e2 * e2 * e2, -4.0 * full * e2 * e - 6.0 * back * e2 * e2 * e);
}

// How much the water is as torrent.wgsl has it: near the eye, and not where it falls, is calm or becomes a lake.
fn runs_freely(away: f32, looks: vec2<f32>, sea: f32) -> f32 {
    return (1.0 - smoothstep(0.45 * WAVES_TO, 0.9 * WAVES_TO, away)) * (1.0 - smoothstep(0.2, 0.6, looks.y)) * (1.0 - smoothstep(0.0, 0.3, sea)) * smoothstep(LIVELY, 0.2, looks.x);
}

// What torrent.wgsl has at a place (cm from the eye): how much higher the water stands than it was laid, its foam, how it runs.
fn torrent_at(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(torrent_shown, again, (torrent.eye.zw + p) / TORRENT_WIDE, 0.0);
}

fn corner(at: vec4<f32>, going: vec4<f32>, looks: vec3<f32>, across: vec3<f32>) -> Flowing {
    var rel = at.xyz + globals.dived.yzw;
    // (Falling water has a thickness: this is its outer side, and the pixels look for its strands behind that.)
    let falls = much_falls(looks);
    if (falls > 0.1) {
        let off = round_of(abs(across.x) / at.w, thick(at.w, falls), falls).x;
        let way = downstream(going.xy) * looks.z;
        rel += off * normalize(vec3<f32>(-way.x, 1.0, -way.y));
    }
    // (Past its shore it goes down into the ground. Where that is lower than the water it ended along the sides of its cells, as steps of blue in the air.)
    let away_ = length(rel);
    rel.y -= 90.0 * smoothstep(-10.0, 35.0, abs(across.x) - at.w) * (1.0 - falls) * (1.0 - smoothstep(4000.0, 8000.0, away_));
    // (Drawn a little nearer and higher than it is: the ground of far rings is up to a cell off, or two pixels, and has no beds
    // narrower than that. So it covered rivers here and there, and they were rows of dashes.)
    let away = length(rel);
    // (Wide ones have their beds there, and the ground says where they end.)
    let afar = smoothstep(8000.0, 40000.0, away) * (1.0 - told_by_ground(at.w, away));
    let clip = globals.view_proj * vec4<f32>((rel + vec3<f32>(0.0, 0.0016 * away * afar, 0.0)) * (1.0 - 0.004 * afar), 1.0);
    return Flowing(clip, rel, vec2<f32>(across.x, at.w), vec3<f32>(going.zw, looks.z), vec2<f32>(looks.x, falls), going.xy, across.yz);
}

// How much of a pattern so wide is drawn where a pixel is `pixel` cm wide: smaller than it they would flicker.
fn drawn(wide: f32, pixel: f32) -> f32 {
    return 1.0 - smoothstep(0.3, 0.9, pixel / wide);
}

// How high the waves are that stand over the stones of a rapid (cm).
const STANDS: f32 = 38.0;

// How high the surface stands (cm) for its waves: `rough` 0 calm to 1 a rapid.
// (y and z: how fast that changes with `time` and `aside`: worked out in one, it is a third of the work of three heights.)
fn waves(time: f32, aside: f32, speed: f32, half: f32, rough: f32, pixel: f32) -> vec3<f32> {
    let now = globals.clock.x;
    let small = drawn(16.0, pixel);
    let middle = drawn(60.0, pixel);
    let large = drawn(200.0, pixel);
    var h = vec3<f32>(0.0);
    if (small > 0.0) {
        h += small * (1.1 + 2.5 * rough) * (pattern_and_leans(time - now, aside, speed, 24.0, 16.0, 1u) + pattern_and_leans(time - 0.5 * now, aside, speed, 20.0, 19.0, 2u));
    }
    if (middle > 0.0) {
        h += middle * (3.0 + 11.0 * rough) * (pattern_and_leans(time - now, aside, speed, 90.0, 60.0, 3u) + 0.8 * pattern_and_leans(time - 0.5 * now, aside, speed, 75.0, 66.0, 4u));
        // (Those that stand over the stones.)
        h += middle * STANDS * rough * pattern_and_leans(time, aside, speed, 110.0, 80.0, 5u);
    }
    if (large > 0.0) {
        let wide = clamp(0.6 * half, 120.0, 500.0);
        h += large * (0.02 * wide + 0.12 * wide * rough) * pattern_and_leans(time, aside, speed, 1.3 * wide, wide, 6u);
    }
    return h;
}

// (No strand of it is straight.)
fn strand(aside: f32, time: f32, speed: f32, foam: f32, pixel: f32) -> f32 {
    return aside + 26.0 * smoothstep(0.1, 0.5, foam) * (pattern(time - 0.7 * globals.clock.x, 0.6 * aside, speed, 150.0, 70.0, 41u) - 0.5) * drawn(60.0, pixel);
}

// Near the eye the waves have a shape, not only a light. Each piece of four corners is cut into a grid (`GRID` of gpu.rs), and that is
// raised to where torrent.wgsl has the water.
struct Four {
    @location(0) a0: vec4<f32>, @location(1) a1: vec4<f32>, @location(2) a2: vec3<f32>, @location(3) a3: vec3<f32>,
    @location(4) b0: vec4<f32>, @location(5) b1: vec4<f32>, @location(6) b2: vec3<f32>, @location(7) b3: vec3<f32>,
    @location(8) c0: vec4<f32>, @location(9) c1: vec4<f32>, @location(10) c2: vec3<f32>, @location(11) c3: vec3<f32>,
    @location(12) d0: vec4<f32>, @location(13) d1: vec4<f32>, @location(14) d2: vec3<f32>, @location(15) d3: vec3<f32>,
}

@vertex
fn vs_uneven(@builtin(vertex_index) i: u32, q: Four) -> Flowing {
    let f = vec2<f32>(f32(i % (RIVER_GRID + 1u)), f32(i / (RIVER_GRID + 1u))) / f32(RIVER_GRID);
    var out = corner(mix(mix(q.a0, q.b0, f.x), mix(q.c0, q.d0, f.x), f.y), mix(mix(q.a1, q.b1, f.x), mix(q.c1, q.d1, f.x), f.y),
        mix(mix(q.a2, q.b2, f.x), mix(q.c2, q.d2, f.x), f.y), mix(mix(q.a3, q.b3, f.x), mix(q.c3, q.d3, f.x), f.y));
    let much = runs_freely(length(out.rel), out.looks, out.share.y);
    if (much > 0.0 && out.going.y > 0.5) {
        out.rel.y += much * torrent_at(out.rel.xz).x;
        out.clip = globals.view_proj * vec4<f32>(out.rel, 1.0);
    }
    return out;
}

// A picture (a layer of `foams`), `size` cm wide, laid on water that runs `runs` cm/s, and carried by it: twice, each for a while and from where it lies
// again, the one strongest as the other starts anew (Vlachos, 2010: "Water flow in Portal 2"). Not all over at once, or the river has a pulse.
// (`size` is a whole part of `TORRENT_WIDE`, as the places come round there.)
fn carried(layer: i32, p: vec2<f32>, runs: vec2<f32>, size: f32, turn: f32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    const LASTS: f32 = 0.42;
    var sum = vec4<f32>(0.0);
    var norm = 0.0;
    for (var k = 0; k < 2; k++) {
        let at = globals.clock.x / LASTS + turn + 0.5 * f32(k);
        let round_ = floor(at);
        let age = at - round_;
        let weight = 1.0 - abs(2.0 * age - 1.0);
        let place = (p - runs * (age - 0.5) * LASTS) / size + fract(vec2<f32>(0.37, 0.61) * round_ + 0.29 * f32(k));
        sum += weight * (textureSampleGrad(foams, again, place, layer, dx / size, dy / size) - 0.5);
        norm += weight * weight;
    }
    // (Two that are mixed are paler than one.)
    return 0.5 + sum / sqrt(norm);
}

// How the height of such a picture, `high` cm from its lowest to its highest, changes for each cm.
fn leans_of(told: vec4<f32>, high: f32, size: f32) -> vec2<f32> {
    return (told.zw - 0.5) / FOAM_SLOPES * FOAM_TILE / size * high;
}

struct Fallen {
    high: f32,          // how far the strands stand out here, 0 (none) to 1
    lit: f32,           // how thick and white
    lean: vec2<f32>,    // how that changes down the fall and across it (for each cm)
};

// What is so broad that the whole depth of a fall has the same of it. Some of it always comes down at the same places, as the lip has its notches;
// and it comes in surges: those are what is left of it from far off, where its threads are too thin to be seen.
fn slow_of(run: f32, aside: f32, wide: f32, level: f32) -> vec2<f32> {
    return vec2<f32>(textureSampleLevel(foams, again, vec2<f32>(0.23, aside / (2.3 * wide)), 1, 2.0).x,
        textureSampleLevel(foams, again, vec2<f32>(0.21 * run + 0.13, aside / (3.1 * wide) + 0.27), 1, max(level - 2.0, 0.0)).x);
}

// The strands of a fall: `run` the time of the water there, less the clock, `aside` and `half` in cm, `level` of the pictures. `ledge`: how much the rock
// behind throws it out there, 0 to 1.
fn strands_at(run: f32, aside: f32, half: f32, speed: f32, wide: f32, level: f32, ledge: f32, slow: vec3<f32>) -> Fallen {
    let a = textureSampleLevel(foams, again, vec2<f32>(run, aside / wide), 2, level);
    let b = textureSampleLevel(foams, again, vec2<f32>(2.0 * run + 0.31, aside / (0.43 * wide) + 0.5), 2, level + 1.0);
    let notch = slow.x;
    let surge = slow.y;
    let afar = smoothstep(1.0, 4.0, level);
    // (Near the eye the broad pictures are a blur: threads and drops of a hand's width lie on them.)
    var grain = vec3<f32>(0.5);
    let near = 1.0 - smoothstep(0.0, 1.6, level);
    if (near > 0.0) {
        grain = mix(grain, textureSampleLevel(foams, again, vec2<f32>(5.0 * run + 0.17, aside / (0.19 * wide) + 0.23 * a.x), 2, max(level + 2.3 - 1.5 * near, 0.0)).xzw, near);
    }
    let high = 0.42 * (grain.x - 0.5) + mix(0.60 * a.x + 0.40 * b.x, clamp(0.5 + 1.1 * (0.60 * a.x + 0.40 * b.x - 0.5) + 0.8 * (surge - 0.5), 0.0, 1.0), 0.35 + 0.65 * afar);
    // It tears into threads toward its edges.
    // (And into no more than that: single ones beside it hung in the air.)
    let side = abs(aside) / half + slow.z;
    let there = (1.0 - smoothstep(0.55, 1.0, side + mix(0.42, 0.75, afar) * (0.5 - high) + 0.30 * (0.5 - notch))) * (1.0 - smoothstep(0.82, 1.02, side));
    let lean = (0.60 * vec2<f32>(a.z - 0.5, a.w - 0.5) + 0.40 * vec2<f32>(2.0, 1.0 / 0.43) * (b.zw - 0.5) + 0.16 * vec2<f32>(5.0, 1.0 / 0.19) * (grain.yz - 0.5)) / FOAM_SLOPES * FOAM_TILE * vec2<f32>(1.0 / speed, 1.0 / wide);
    return Fallen(there * (0.12 + 0.50 * high + 0.20 * notch + 0.18 * ledge), 0.72 * high + 0.20 * a.y + 0.25 * ledge - 0.02, there * 0.50 * lean);
}

struct Flows {
    @location(0) far: vec4<f32>,
    @location(1) flow: vec4<f32>,
};

// Foam, carried by the water in the same pictures near the eye and far off: how much air is in it (`foam`) makes it a closed heap, a lace or nothing.
struct Foamy {
    white: f32,
    lean: vec2<f32>,
    bulk: f32,
};

fn foam_of(place: vec2<f32>, runs: vec2<f32>, foam: f32, turn: f32, pixel: f32, dx: vec2<f32>, dy: vec2<f32>) -> Foamy {
    let large = TORRENT_WIDE / 30.0;
    let small = TORRENT_WIDE / 85.0;
    let heaps = carried(0, place, runs, large, turn, dx, dy);
    let lumps_ = carried(0, place, runs, small, turn + 0.3, dx, dy);
    let high = 0.62 * heaps.x + 0.38 * lumps_.x;
    let fine = drawn(45.0, pixel);
    var white = smoothstep(0.93 - foam, 1.33 - foam, high) * smoothstep(0.03, 0.2, foam);
    // Where it is thin it is a lace of bubbles.
    white *= mix(smoothstep(0.38, 0.86, 0.6 * lumps_.y + 0.4 * heaps.y), 1.0, smoothstep(0.70, 1.30, foam + 0.5 * high));
    white = mix(foam * foam, white, fine);
    let bulk = smoothstep(0.1, 0.8, white);
    // (Darker in the creases between its heaps.)
    return Foamy(white * (1.0 - 0.35 * fine * smoothstep(0.55, 0.15, lumps_.x)), bulk * (leans_of(heaps, 11.0, large) + leans_of(lumps_, 4.0, small)), bulk);
}

// How the small waves lean that go on the water, and slower than it.
fn small_waves(place: vec2<f32>, runs: vec2<f32>, rough: f32, turn: f32, dx: vec2<f32>, dy: vec2<f32>) -> vec2<f32> {
    let wave = carried(1, place, 0.55 * runs, TORRENT_WIDE / 37.0, turn + 0.7, dx, dy);
    let wavelet = carried(1, place, 0.8 * runs, TORRENT_WIDE / 121.0, turn + 0.1, dx, dy);
    return leans_of(wave, 3.0 + 7.0 * rough, TORRENT_WIDE / 37.0) + leans_of(wavelet, 0.8 + 1.4 * rough, TORRENT_WIDE / 121.0);
}

// Not all of it starts anew at once.
fn turn_at(place: vec2<f32>) -> f32 {
    return 2.0 * textureSampleLevel(foams, again, place / (0.25 * TORRENT_WIDE), 1, 4.0).x;
}

// How the surface leans (x, z) and how white it is near the eye, where the water runs as torrent.wgsl has it. `dx`, `dy`: how far on the place of the next pixels is.
fn foam_near(p: vec2<f32>, rough: f32, pixel: f32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let here = torrent_at(p);
    let e = TORRENT_CELL;
    let slope = vec2<f32>(torrent_at(p + vec2<f32>(e, 0.0)).x - torrent_at(p - vec2<f32>(e, 0.0)).x, torrent_at(p + vec2<f32>(0.0, e)).x - torrent_at(p - vec2<f32>(0.0, e)).x) / (2.0 * e);
    let place = torrent.eye.zw + p;
    let turn = turn_at(place);
    let foam = clamp(here.y, 0.0, 1.0);
    // (Carried by the water of a metre or two round it: by each eddy of a hand's width its pictures were drawn out into strands, like paint that is stirred.)
    const ROUND: f32 = 110.0;
    let runs = 0.2 * (here.zw + torrent_at(p + vec2<f32>(ROUND, 0.0)).zw + torrent_at(p - vec2<f32>(ROUND, 0.0)).zw + torrent_at(p + vec2<f32>(0.0, ROUND)).zw + torrent_at(p - vec2<f32>(0.0, ROUND)).zw);
    let looks = foam_of(place, runs, foam, turn, pixel, dx, dy);
    return vec4<f32>(slope + looks.lean + (1.0 - 0.7 * looks.bulk) * small_waves(place, runs, rough, turn, dx, dy), looks.white, foam);
}

@fragment
fn fs_river(v: Flowing) -> Flows {
    let far = length(v.rel);
    let rd = v.rel / far;
    let dx = dpdx(v.rel.xz);
    let dy = dpdy(v.rel.xz);
    if (v.going.y < 0.5) {
        // Still water. Thinned out where it is hardly wider than a pixel: it neither shrinks nor ends at once.
        // `share` is how far in from the shore it is (m, pools.rs), which is the same line from anywhere. (Near, a little is
        // left for the ground to cut off, whose cells are a hand wide.)
        let pixel = far * globals.up.w * 0.01;
        let shore = smoothstep(-0.5, 0.5, v.share.x / max(pixel, 0.02) + 0.5);
        let there = shore * smoothstep(1.5, 5.0, v.across.y / (far * globals.up.w)) * (1.0 - smoothstep(330000.0, 415000.0, far));
        if (v.share.x < -0.12 && far < 3000.0 || far >= 3000.0 && there <= 0.02) {
            discard;
        }
        return Flows(vec4<f32>(far, 0.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, -1.0, select(there, 1.0, far < 3000.0)));
    }
    let time = v.going.x;
    let speed = max(v.going.y, 20.0);
    var aside = v.across.x;
    if (v.looks.x > 0.1) {
        aside = strand(aside, time, speed, v.looks.x, far * globals.up.w);
    }
    let edge = min(abs(v.across.x) / v.across.y, 1.2);
    // Which way is downstream (x, z), and how the surface leans without its waves.
    let along = downstream(v.aside);
    let facing = normalize(vec3<f32>(-along.x * v.going.z, 1.0, -along.y * v.going.z));
    let across = far * globals.up.w;
    // (A pixel sees more of water that lies flat, though only one way.)
    let pixel = across / sqrt(max(abs(dot(rd, facing)), 0.02));
    // (Wide cells are only partly water. A little more of it than there is, or the eye loses the line of a brook.)
    var there = pow(clamp(v.share.x, 0.0, 1.0), 0.7);
    if (v.share.x > 0.999) {
        // (Far off the ground does not end it, as it is drawn above it: there it ends at its own shore. `past` of rivers.rs.)
        let half = select(v.across.y - 540.0, (v.across.y - 40.0) / 1.32, v.across.y < 2100.0);
        there *= mix(1.0, 1.0 - smoothstep(half - 0.7 * pixel, half + 0.5 * pixel, abs(aside)), smoothstep(8000.0, 20000.0, far) * (1.0 - told_by_ground(v.across.y, far)));
    }
    // (Where it is all lake, the lake's own surface is seen.)
    if (there <= 0.01 || v.share.y > 0.985) {
        discard;
    }
    // (Toward there more and more pixels are the lake's, each picture others: taa.wgsl makes one of them. Along a line one saw where it began.)
    if (v.share.y > 0.90) {
        let lot = fract(52.9829189 * fract(dot(v.clip.xy + 5.588238 * floor(60.0 * fract(globals.clock.x)), vec2<f32>(0.06711056, 0.00583715))));
        if (lot < smoothstep(0.90, 0.985, v.share.y)) {
            discard;
        }
    }
    let now = globals.clock.x;
    let falls = smoothstep(0.25, 0.9, v.looks.y);
    // How far the fall covers what is behind it, gaps or not.
    var covers = 1.0;
    // (Neither where there is none of it nor where it is all white: that changes nothing there.)
    var foam = clamp(v.looks.x, 0.0, 1.0);
    if (foam > 0.0 && falls < 1.0) {
        foam = mix(ragged(foam, time, aside, speed), foam, falls);
    }
    // Slower and calmer by the banks.
    let rough = min(foam * 1.15, 1.0) * (1.0 - 0.5 * edge * edge);
    var lean = vec2<f32>(0.0);
    var white = 0.0;
    var deeper = 0.0;
    var air = 0.8 * foam;
    let free = runs_freely(far, v.looks, v.share.y);
    // (What would be a twentieth of it or less is not seen.)
    if ((1.0 - falls) * (1.0 - free) > 0.05) {
        let h = waves(time, aside, speed, v.across.y, rough, pixel);
        lean = along * h.y / speed + v.aside * h.z;
        // (What is a torrent near the eye is one from afar too. The speed is the one that torrent.wgsl has at the most.)
        let place = torrent.eye.zw + v.rel.xz;
        let runs = along * min(speed, 620.0);
        let turn = turn_at(place);
        let looks = foam_of(place, runs, foam, turn, pixel, dx, dy);
        white = looks.white;
        lean += looks.lean;
        if (rough > 0.05 && pixel < 120.0) {
            lean += (1.0 - 0.7 * looks.bulk) * smoothstep(0.05, 0.3, rough) * small_waves(place, runs, rough, turn, dx, dy);
        }
    }
    if (free > 0.0) {
        let near = foam_near(v.rel.xz, rough, pixel, dx, dy);
        lean = mix(lean, near.xy, free);
        white = mix(white, near.z, free);
        air = mix(air, near.w, free);
    }
    if (falls > 0.0) {
        // A fall is a slab with strands in it: the look goes in through its outer side, until it meets one.
        let full = thick(v.across.y, v.looks.y);
        let bulges = round_of(edge, full, v.looks.y);
        let slab = max(full * (1.0 - edge * edge), 0.3 * full);
        let down = normalize(vec3<f32>(along.x, v.going.z, along.y));
        let side = vec3<f32>(v.aside.x, 0.0, v.aside.y);
        // (Which way its outer side faces: to the left on its left.)
        let outer = normalize(facing - side * sign(v.across.x) * clamp(bulges.y / v.across.y, -1.6, 0.0));
        let into = max(-dot(rd, outer), 0.5);
        // (How far on down the fall, in time, and across it for each cm into the slab.)
        let slips = vec2<f32>(dot(rd, down) / speed, dot(rd, side)) / into;
        let wide = 400.0 * clamp(v.across.y / 500.0, 0.6, 3.0);
        let level = log2(max(across * FOAM_TILE / wide, 1.0));
        let run = time - now;
        // What the rock behind does to it stands still while the water runs: ledges that throw it out, and what turns it aside. No strand comes down straight.
        let ledge = pattern_and_leans(time, v.across.x, speed, 170.0, 120.0, 51u);
        let turned = v.across.x + 44.0 * (pattern(time, v.across.x, speed, 480.0, 150.0, 52u) - 0.5);
        let thrown = smoothstep(0.50, 0.90, ledge.x);
        // (Nor are its sides: they follow the rock, out here and in there, and lumps of the water leap over that.)
        let ragged_ = 0.34 * (pattern(time, 0.15 * v.across.x, speed, 620.0, 300.0, 53u) - 0.35) + 0.20 * (pattern(time, 0.3 * v.across.x, speed, 190.0, 130.0, 54u) - 0.5)
            + 0.16 * (pattern(run, 0.3 * v.across.x, speed, 240.0, 110.0, 55u) - 0.5);
        let slow = vec3<f32>(slow_of(run, turned, wide, level), ragged_);
        var met = Fallen(0.0, 0.0, vec2<f32>(0.0));
        var whole = 0.0;
        if (slab > 1.5 * across) {
            // (Water full of air is no solid: each step takes some of the sight that is left. With the first strand that was met and nothing else, steps were seen as rows of scales.)
            const STEPS: i32 = 9;
            var left = 1.0;
            // (What slides down a slope and does not fall hides the rock under it: seen along, it was a milk of dots.)
            let lies = 1.0 - smoothstep(0.55, 0.95, v.looks.y);
            var before = 0.0;
            // (Each pixel its own, and another each frame: taa.wgsl makes one picture of them.)
            // (Close by, and where it is seen along, each place is many pixels wide: there the dots stayed.)
            let begins = mix(0.5, fract(52.9829189 * fract(dot(v.clip.xy + 5.588238 * floor(60.0 * fract(now)), vec2<f32>(0.06711056, 0.00583715)))), (1.0 - 0.9 * lies) * smoothstep(0.3, 2.5, across));
            for (var k = 0; k < STEPS && left > 0.04; k++) {
                let deep = (f32(k) + begins) / f32(STEPS);
                let here = strands_at(run + slips.x * slab * deep, turned + slips.y * slab * deep, v.across.y, speed, wide, level, thrown, slow);
                let takes = left * smoothstep(-0.24, 0.20, here.high + deep - 1.0 + 0.25 * lies) * smoothstep(0.04, 0.16, here.high);
                met = Fallen(met.high + takes * here.high, met.lit + takes * here.lit, met.lean + takes * here.lean);
                before += takes * deep;
                left -= takes;
            }
            whole = 1.0 - left;
            met = Fallen(met.high / max(whole, 1.0e-3), met.lit / max(whole, 1.0e-3), met.lean / max(whole, 1.0e-3));
            deeper = slab * before / max(whole, 1.0e-3);
        } else {
            met = strands_at(run, turned, v.across.y, speed, wide, level, thrown, slow);
            whole = smoothstep(0.02, 0.26, met.high);
            deeper = slab * (1.0 - met.high);
        }
        // (Its thin edges are a veil: cut off at once they had teeth.)
        // (Over the lip it is still whole, a clear sheet that bends down: torn from there on, a strip of bare rock parted it from the river.)
        // (As sharp as one sees there: near the eye lace, torn by its own strands, and no blur.)
        let soft = mix(0.045, 0.125, smoothstep(0.5, 6.0, across));
        covers = mix(1.0, 1.0 - smoothstep(0.875 - soft, 0.875 + soft, edge + ragged_ + 0.30 * (0.45 - met.lit) * (1.0 - smoothstep(2.0, 10.0, across))), falls);
        there *= mix(1.0, whole * smoothstep(0.0, 0.6, whole), smoothstep(0.75, 1.0, falls)) * covers;
        // (Only past its sides is there none at all. Where its gaps were left out, each had a dark line round it: what runs and what stands still are kept apart from one picture to the next.)
        if (there < 0.02 && edge > 1.1) {
            discard;
        }
        there = max(there, 0.004);
        let bent = 0.25 * vec2<f32>(ledge.y / speed, ledge.z);
        let n = normalize(outer - slab * (down * (0.9 * met.lean.x + bent.x) + side * (0.9 * met.lean.y + bent.y)));
        // (Clear and green where it goes over the lip, white where it stands out, darker between the strands and in their creases.)
        let body = smoothstep(0.16, 0.78, met.lit) * smoothstep(0.10, 0.42, met.high);
        // (A veil is spray, and pale.)
        var bright = mix(0.72, 0.12 + 0.86 * body, smoothstep(0.35, 0.95, whole));
        // (Close by it is ropes and drops with shade between them: what is but white has no shape.)
        let close = drawn(50.0, pixel);
        if (close > 0.0) {
            let ropes = pattern(run, turned, speed, 260.0, 46.0, 58u) - 0.5;
            let drops = pattern(run, turned + 30.0 * ropes, speed, 70.0, 17.0, 59u) - 0.5;
            bright *= 1.0 - close * (0.62 * smoothstep(0.12, -0.34, ropes + 0.35 * drops) + 0.25 * smoothstep(0.10, -0.35, drops) * drawn(17.0, pixel));
        }
        white = mix(white, bright, falls);
        lean = mix(lean, vec2<f32>(-n.x, -n.z) / max(n.y, 0.12) - along * v.going.z, falls);
        deeper *= falls / into;
    }
    // (Where a fall runs out there is no foam on the bank beside it.)
    // (It ends torn, in flecks and tongues that the water carries. Faded out it was a white blur on the rock; and where all is foam, its heaps have shade between them.)
    let slides = smoothstep(0.0, 0.1, v.looks.y) * (1.0 - falls);
    if (slides > 0.0) {
        let fine = drawn(60.0, pixel);
        let tongues = pattern(time - now, v.across.x, speed, 420.0, 90.0, 56u) - 0.5;
        let flecks = (pattern(time - now, v.across.x, speed, 95.0, 34.0, 57u) - 0.5) * fine;
        let ends = mix(0.17, 0.05, fine);
        white *= 1.0 - slides * smoothstep(0.79 - ends, 0.79 + ends, edge + 0.45 * tongues + 0.40 * flecks);
        white *= 1.0 - slides * fine * 0.55 * smoothstep(0.15, -0.35, tongues + 0.9 * flecks);
    }
    // (The slope of the water itself, and that of its waves.)
    // (Neither far off: wide cells of steep ground sent the sun to the eye from anywhere.)
    let leans = (along * v.going.z + lean) * (1.0 - smoothstep(20000.0, 60000.0, far));
    // (So does how rough it runs, into those of the third: water.wgsl.)
    // (How far it is a lake goes into the whole numbers of the last: `flow_told` of materials.wgsl.)
    var sea = 0.0;
    if (v.share.y > 0.0) {
        sea = smoothstep(0.0, 0.97, v.share.y + 0.10 * (pattern(time - now, aside, speed, 1500.0, 500.0, 31u) - 0.5) * smoothstep(0.0, 0.2, v.share.y));
    }
    // How steep the waves are that are too small to be drawn: more where it runs fast, and where it is wide, with boils and wind on it.
    // (The slopes of a river's surface grow with its speed: Legleiter and others, 2017.)
    // (On wide water in patches: smooth where a boil comes up, ruffled between them and where a gust goes.)
    let broad = smoothstep(600.0, 6000.0, v.across.y);
    var patches = 0.0;
    if (broad > 0.0) {
        // (Aslant to the water, one to the left and one to the right, and bent: along it and across it they were a wall of bricks.)
        let run = time - now;
        let bent = pattern(run, aside, speed, 4700.0, 2300.0, 43u) - 0.5;
        let way = aside + 1700.0 * bent;
        let broadly = pattern(run + 1.1 * aside / speed, way, speed, 5200.0, 2100.0, 41u);
        let finely = pattern(run - 1.4 * way / speed, aside + 600.0 * broadly, speed, 1700.0, 850.0, 42u);
        patches = smoothstep(0.12, 0.88, 0.6 * broadly + 0.4 * finely);
    }
    let ruffled = 0.030 + 0.0005 * min(speed, 300.0) * (0.3 + 0.7 * foam) + 0.065 * broad * mix(0.55, 0.15 + 0.8 * patches, drawn(700.0, pixel)) + 0.05 * rough;
    return Flows(vec4<f32>(far + deeper, river_packed(air * (1.0 - sea), ruffled, falls, covers), 0.0, 0.0), vec4<f32>(leans * (1.0 - sea), 0.98 * white * (1.0 - sea) + 2.0 * floor(7.0 * clamp(foam, 0.0, 1.0) * (1.0 - sea) * (1.0 - falls) + 0.5), min(there, 0.98) + 2.0 * floor(sea * 62.0 + 0.5)));
}
