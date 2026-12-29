// The rivers' water (water.rs, `Streams`), drawn like the lakes' (water_seen.wgsl): how far it is, and
// how it moves: which way its surface faces and where it is white. (globals.wgsl and the rest come
// before this file; TURN is that of rivers.rs.)
//
// The patterns lie in the time the water takes to a place (`time`), less the clock: so each lump of
// foam goes at the speed of the water it is in, and is drawn out where that speeds up. That
// alone makes the tongues before a rapid and the strands of a fall. Three kinds of pattern:
// what goes with the water, waves that go on it at half its speed, and those that
// stand still over the stones of the bed while the water runs through them.

const TURN: f32 = 64.0;
// The shortest of the patterns' cells (s): the others are 2, 4, 8 ... times as long, so that TURN is a whole number of all.
const SHORTEST: f32 = 0.0625;
const LONGEST: f32 = 7.0;

struct Flowing {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,       // from the camera (cm)
    @location(1) across: vec2<f32>,    // how far aside from the middle (cm), and half the width
    @location(2) going: vec3<f32>,     // time (s), speed (cm/s), how much it goes down for each cm
    @location(3) looks: vec2<f32>,     // how white, how much it falls
    @location(4) aside: vec2<f32>,
    @location(5) share: f32,           // how much of it is water
};

@vertex
fn vs_river(@location(0) at: vec4<f32>, @location(1) going: vec4<f32>, @location(2) looks: vec3<f32>, @location(3) across: vec2<f32>) -> Flowing {
    var rel = at.xyz + globals.dived.yzw;
    // (Drawn a little nearer and higher than it is: the ground of far rings is up to a cell off, or two pixels, and has no beds
    // narrower than that. So it covered rivers here and there, and they were rows of dashes.)
    let away = length(rel);
    let afar = smoothstep(8000.0, 40000.0, away);
    let clip = globals.view_proj * vec4<f32>((rel + vec3<f32>(0.0, 0.0016 * away * afar, 0.0)) * (1.0 - 0.004 * afar), 1.0);
    return Flowing(clip, rel, vec2<f32>(across.x, at.w), vec3<f32>(going.zw, looks.z), looks.xy, going.xy, across.y);
}

fn lot2(i: i32, j: i32, kind: u32) -> f32 {
    return f32(pcg(bitcast<u32>(i) + pcg(bitcast<u32>(j) + kind * 7919u)) >> 8u) / 16777216.0;
}

// A smooth noise, 0 to 1, whose cells come again after `turn` along x.
fn lumps_of(x: f32, y: f32, turn: i32, kind: u32) -> f32 {
    let i = vec2<f32>(floor(x), floor(y));
    var f = vec2<f32>(x, y) - i;
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = ((i32(i.x) % turn) + turn) % turn;
    let b = (a + 1) % turn;
    let j = i32(i.y);
    return mix(mix(lot2(a, j, kind), lot2(b, j, kind), f.x), mix(lot2(a, j + 1, kind), lot2(b, j + 1, kind), f.x), f.y);
}

// A pattern with lumps some `long` cm long and `wide` cm wide where the water goes at `speed`. `time`: when
// the water there now set out. Lumps are only ever 2, 4, 8 ... times as long as the shortest, in time:
// between two of those lengths both are drawn, one over the other.
fn pattern(time: f32, aside: f32, speed: f32, long: f32, wide: f32, kind: u32) -> f32 {
    let length = clamp(log2(long / max(speed, 1.0) / SHORTEST), 0.0, LONGEST);
    let k = floor(length);
    let cell = SHORTEST * exp2(k);
    let turn = i32(TURN / cell + 0.5);
    let much = smoothstep(0.2, 0.8, length - k);
    var v = 0.0;
    if (much < 1.0) {
        v += (1.0 - much) * lumps_of(time / cell, aside / wide + 0.37 * f32(kind), turn, kind);
    }
    if (much > 0.0) {
        v += much * lumps_of(0.5 * time / cell, aside / wide + 0.37 * f32(kind), turn / 2, kind);
    }
    return v;
}

// How much of a pattern so wide is drawn where a pixel is `pixel` cm wide: smaller than it they would flicker.
fn drawn(wide: f32, pixel: f32) -> f32 {
    return 1.0 - smoothstep(0.3, 0.9, pixel / wide);
}

// How high the surface stands (cm) for its waves: `rough` 0 calm to 1 a rapid.
fn waves(time: f32, aside: f32, speed: f32, half: f32, rough: f32, pixel: f32) -> f32 {
    let now = globals.clock.x;
    let small = drawn(16.0, pixel);
    let middle = drawn(60.0, pixel);
    let large = drawn(200.0, pixel);
    var h = 0.0;
    if (small > 0.0) {
        h += small * (1.1 + 2.5 * rough) * (pattern(time - now, aside, speed, 24.0, 16.0, 1u) + pattern(time - 0.5 * now, aside, speed, 20.0, 19.0, 2u));
    }
    if (middle > 0.0) {
        h += middle * (3.0 + 11.0 * rough) * (pattern(time - now, aside, speed, 90.0, 60.0, 3u) + 0.8 * pattern(time - 0.5 * now, aside, speed, 75.0, 66.0, 4u));
        // (Those that stand over the stones.)
        h += middle * 26.0 * rough * pattern(time, aside, speed, 110.0, 80.0, 5u);
    }
    if (large > 0.0) {
        let wide = clamp(0.6 * half, 120.0, 500.0);
        h += large * (0.02 * wide + 0.12 * wide * rough) * pattern(time, aside, speed, 1.3 * wide, wide, 6u);
    }
    return h;
}

struct Flows {
    @location(0) far: vec4<f32>,
    @location(1) flow: vec4<f32>,
};

@fragment
fn fs_river(v: Flowing) -> Flows {
    let far = length(v.rel);
    let rd = v.rel / far;
    if (v.going.y < 0.5) {
        // Still water, in pools and creeks (`Atlas::still`). `share` is how deep they are: near, the ground ends it, further off
        // its own shore does, as rings of wide cells may lie lower than it. And far off the pools shrink, until there are none.
        if (v.share < 0.95 * smoothstep(3000.0, 9000.0, far) + 2.5 * smoothstep(80000.0, 140000.0, far)) {
            discard;
        }
        return Flows(vec4<f32>(far, 0.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, -1.0, 1.0));
    }
    let time = v.going.x;
    let speed = max(v.going.y, 20.0);
    let aside = v.across.x;
    let edge = min(abs(aside) / v.across.y, 1.2);
    // Which way is downstream (x, z), and how the surface leans without its waves.
    let along = vec2<f32>(-v.aside.y, v.aside.x);
    let facing = normalize(vec3<f32>(-along.x * v.going.z, 1.0, -along.y * v.going.z));
    let across = far * globals.up.w;
    // (A pixel sees more of water that lies flat, though only one way.)
    let pixel = across / sqrt(max(abs(dot(rd, facing)), 0.02));
    // (Wide cells are only partly water. A little more of it than there is, or the eye loses the line of a brook.)
    var there = pow(clamp(v.share, 0.0, 1.0), 0.7);
    if (v.share > 0.999) {
        // (Far off the ground does not end it, as it is drawn above it: there it ends at its own shore. `past` of rivers.rs.)
        let half = select(v.across.y - 200.0, (v.across.y - 40.0) / 1.32, v.across.y < 700.0);
        there *= mix(1.0, 1.0 - smoothstep(half - 0.7 * pixel, half + 0.5 * pixel, abs(aside)), smoothstep(8000.0, 20000.0, far));
    }
    if (there <= 0.01) {
        discard;
    }
    let now = globals.clock.x;
    let falls = smoothstep(0.55, 1.0, v.looks.y);
    var foam = v.looks.x;
    // Slower and calmer by the banks.
    let rough = min(foam * 1.15, 1.0) * (1.0 - 0.5 * edge * edge);
    var lean = vec2<f32>(0.0);
    var white = 0.0;
    if (falls < 1.0) {
        let e = 7.0 + 0.5 * pixel;
        let h = waves(time, aside, speed, v.across.y, rough, pixel);
        let ahead = waves(time + e / speed, aside, speed, v.across.y, rough, pixel);
        let beside = waves(time, aside + e, speed, v.across.y, rough, pixel);
        lean = (along * (ahead - h) + v.aside * (beside - h)) / e;
        // Foam: thick where the water breaks, in flecks and streaks as it is carried off. More of it behind the stones that stand in the way.
        let large = drawn(130.0, pixel);
        let fine = drawn(40.0, pixel);
        let finest = drawn(11.0, pixel);
        var p = 0.5 + 0.55 * large * (pattern(time - now, aside, speed, 260.0, 110.0, 11u) - 0.5);
        let widest = drawn(420.0, pixel) * smoothstep(250.0, 700.0, v.across.y);
        if (widest > 0.0) {
            p += 0.50 * widest * (pattern(time - now, aside, speed, 1000.0, 420.0, 16u) - 0.5) + 0.35 * widest * (pattern(time, aside, speed, 800.0, 500.0, 17u) - 0.5);
        }
        p += 0.55 * fine * (pattern(time - now, aside, speed, 95.0, 34.0, 12u) - 0.5);
        p += 0.32 * finest * (pattern(time - now, aside, speed, 30.0, 10.0, 13u) - 0.5);
        p += 0.55 * fine * rough * (pattern(time, aside, speed, 170.0, 90.0, 14u) - 0.5);
        // (With the patterns too small to be drawn, their mean.)
        let soft = mix(0.75, 0.16, fine);
        let from_ = 1.02 - 0.95 * foam;
        white = smoothstep(from_ - soft * 0.5, from_ + soft, p) * smoothstep(0.05, 0.25, foam);
        // (White water is not one white: it lies in heaps, darker between them.)
        white *= 1.0 - 0.5 * large * smoothstep(0.62, 0.36, p + 0.12 * foam);
        // (Lace: thin foam has holes.)
        white *= mix(1.0, smoothstep(0.25, 0.6, pattern(time - now, aside, speed, 34.0, 17.0, 15u)), finest * (1.0 - foam) * 0.7);
    }
    if (falls > 0.0) {
        // A sheet that tears into strands as it falls, the more the further down and toward its edges.
        // (The wider the fall, the wider its strands: they are parts of its width.)
        let k = clamp(v.across.y / 130.0, 0.7, 9.0);
        let wide = drawn(60.0 * k, pixel);
        let fine = drawn(20.0 * k, pixel);
        let finest = drawn(7.0 * k, pixel);
        let run = time - now;
        // (Its edges are no straight lines: some of that stays, some comes down with the water.)
        let frayed = edge + 0.30 * (pattern(time, aside * 0.02 + 40.0 * sign(aside), speed, 300.0 * k, 40.0, 25u) - 0.5) + 0.30 * wide * (pattern(run, aside * 0.02 + 40.0 * sign(aside), speed, 160.0 * k, 40.0, 26u) - 0.5);
        var p = 0.5 + 0.50 * wide * (pattern(run, aside, speed, 420.0 * k, 55.0 * k, 21u) - 0.5);
        p += 0.50 * fine * (pattern(run, aside, speed, 260.0 * k, 19.0 * k, 22u) - 0.5);
        p += 0.34 * finest * (pattern(run, aside, speed, 120.0 * k, 6.5 * k, 23u) - 0.5);
        // (Some of it always comes down at the same places, as the lip has its notches.)
        p += 0.55 * wide * (lumps_of(0.0, aside / (70.0 * k), 1, 24u) - 0.5);
        let torn = foam * (0.32 + 0.55 * pow(min(frayed, 1.2), 4.0));
        if (p < torn * mix(0.4, 1.0, fine) + 0.75 * smoothstep(0.78, 0.95, frayed)) {
            discard;
        }
        // (Clear and green at the lip, white below.)
        let milky = smoothstep(0.62 - 0.5 * foam, 1.0 - 0.45 * foam, p + 0.25 * (1.0 - fine));
        // (And in the white, thick strands before thin ones.)
        white = mix(white, 0.95 * milky * mix(1.0, mix(0.42, 1.0, smoothstep(0.34, 0.68, p)), fine), falls);
        let e = 5.0 + 0.5 * pixel;
        let ridge = fine * (pattern(run, aside + e * k, speed, 260.0 * k, 19.0 * k, 22u) - pattern(run, aside - e * k, speed, 260.0 * k, 19.0 * k, 22u));
        lean = mix(lean, v.aside * ridge * 1.6, falls);
    }
    // (The slope of the water itself, and that of its waves.)
    // (Neither far off: wide cells of steep ground sent the sun to the eye from anywhere.)
    let whole = (along * v.going.z + lean) * (1.0 - smoothstep(20000.0, 60000.0, far));
    return Flows(vec4<f32>(far, 0.0, 0.0, 0.0), vec4<f32>(whole, white, there));
}
