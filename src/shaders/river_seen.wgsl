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
    @location(6) struck: vec2<f32>,    // near what stands in it: how much it rises for each cm downstream, how much whiter it is
};

@vertex
fn vs_river(@location(0) at: vec4<f32>, @location(1) going: vec4<f32>, @location(2) looks: vec3<f32>, @location(3) across: vec3<f32>) -> Flowing {
    return corner(at, going, looks, across);
}

fn corner(at: vec4<f32>, going: vec4<f32>, looks: vec3<f32>, across: vec3<f32>) -> Flowing {
    var rel = at.xyz + globals.dived.yzw;
    // (Drawn a little nearer and higher than it is: the ground of far rings is up to a cell off, or two pixels, and has no beds
    // narrower than that. So it covered rivers here and there, and they were rows of dashes.)
    let away = length(rel);
    // (Wide ones have their beds there, and the ground says where they end.)
    let afar = smoothstep(8000.0, 40000.0, away) * (1.0 - told_by_ground(at.w, away));
    let clip = globals.view_proj * vec4<f32>((rel + vec3<f32>(0.0, 0.0016 * away * afar, 0.0)) * (1.0 - 0.004 * afar), 1.0);
    return Flowing(clip, rel, vec2<f32>(across.x, at.w), vec3<f32>(going.zw, looks.z), looks.xy, going.xy, across.yz, vec2<f32>(0.0));
}

fn lot2(i: i32, j: i32, kind: u32) -> f32 {
    return f32(pcg(bitcast<u32>(i) + pcg(bitcast<u32>(j) + kind * 7919u)) >> 8u) / 16777216.0;
}

// A smooth noise, 0 to 1, whose cells come again after `turn` along x. y and z: how fast it changes along x and y.
fn lumps_and_leans(x: f32, y: f32, turn: i32, kind: u32) -> vec3<f32> {
    let i = vec2<f32>(floor(x), floor(y));
    let p = vec2<f32>(x, y) - i;
    let f = p * p * p * (p * (p * 6.0 - 15.0) + 10.0);
    let d = 30.0 * p * p * (p - 1.0) * (p - 1.0);
    let a = ((i32(i.x) % turn) + turn) % turn;
    let b = (a + 1) % turn;
    let j = i32(i.y);
    let four = vec4<f32>(lot2(a, j, kind), lot2(b, j, kind), lot2(a, j + 1, kind), lot2(b, j + 1, kind));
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

// How much of a pattern so wide is drawn where a pixel is `pixel` cm wide: smaller than it they would flicker.
fn drawn(wide: f32, pixel: f32) -> f32 {
    return 1.0 - smoothstep(0.3, 0.9, pixel / wide);
}

// How high the waves are that stand over the stones of a rapid (cm).
const STANDS: f32 = 38.0;

// What `waves` are in the mean, of those as wide as the grid of `vs_uneven` can hold.
fn waves_mean(half: f32, rough: f32) -> f32 {
    let wide = clamp(0.6 * half, 120.0, 500.0);
    return 0.5 * (1.8 * (3.0 + 11.0 * rough) + STANDS * rough + 0.02 * wide + 0.12 * wide * rough);
}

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

// How white the water is here. (A riffle does not begin along a line across the river, but here sooner and there later.)
fn ragged(foam: f32, time: f32, aside: f32, speed: f32) -> f32 {
    let more = pattern(time, aside, speed, 1700.0, 330.0, 32u) + 0.6 * pattern(time, aside, speed, 600.0, 150.0, 33u) - 0.8;
    return clamp(foam + 0.75 * more * smoothstep(0.0, 0.35, foam) * (1.0 - smoothstep(0.55, 0.9, foam)), 0.0, 1.0);
}

// Near the eye the waves have a shape, not only a light: the water heaps up before what lies in its bed, dips behind it and stands
// uneven all through a rapid. Each piece of four corners is cut into a grid (`GRID` of gpu.rs), and that is raised by the same `waves` that the pixels
// take their light from. Nothing of it is kept or worked out before.
// How much of a cell of a ring about a place (cm from the camera) the ground, a stone or anything built fills (0 to 1), by its octree.
fn filled(ring: u32, at: vec3<f32>) -> f32 {
    let p = at / f32(1u << ring) + globals.eye_in_window[ring].xyz;
    if (any(p < vec3<f32>(0.0)) || any(p >= vec3<f32>(CHUNK * f32(window_wide())))) {
        return 0.0;
    }
    let chunk = vec3<u32>(p / CHUNK);
    let root = grid[in_grid(ring, chunk)];
    if (root == MISSING || root == EMPTY || root == SOLID) {
        return f32(root == SOLID);
    }
    var corner = vec3<f32>(chunk) * CHUNK;
    var size = CHUNK;
    var node = 0u;
    for (var level = 0u; level < CHUNK_BITS; level++) {
        size *= 0.5;
        let upper = p >= corner + size;
        let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
        corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
        let word = nodes[root + 1u + node];
        if (((word >> child) & 1u) == 0u) {
            return 0.0;
        }
        if (((word >> (8u + child)) & 1u) == 1u) {
            return 1.0;
        }
        node = (word >> 16u) + countOneBits(word & ~(word >> 8u) & 0xFFu & ((1u << child) - 1u));
    }
    // (A cell its surface passes through: how far under that the place is.)
    let cell = cell_at(ring, p);
    if (cell == NO_CELL) {
        return 1.0;
    }
    let d = plane(cell);
    return clamp(0.5 - (dot(d.xyz, p - floor(p)) + d.w) / UNIT, 0.0, 1.0);
}

// How water that runs `speed` cm/s along `along` meets what stands in it at a place: how much higher it is there (cm), how much it rises downstream (for
// each cm), and how white it gets. It climbs before a stone as high as its speed carries it, and leaves a hollow behind it.
fn met(at: vec3<f32>, along: vec2<f32>, speed: f32, away: f32) -> vec3<f32> {
    let carries = min(speed * speed / 1962.0, 45.0);
    if (carries < 1.5) {
        return vec3<f32>(0.0);
    }
    // (By cells of 16 cm or the next ones, that are about as wide as the steps between the places looked at: less, and the heap has a jagged edge.)
    let ring = u32(clamp(ceil(log2(max(away, 1.0) / 110.0)), 4.0, 6.0));
    let low = at + vec3<f32>(0.0, 6.0, 0.0);
    let way = vec3<f32>(along.x, 0.0, along.y);
    let side = vec3<f32>(-along.y, 0.0, along.x);
    // (The mean of all that is looked at, the nearest most, and to both sides: the heap goes over into the water beside.)
    var before = 0.0;
    var behind = 0.0;
    for (var k = 0; k < 4; k++) {
        let s = (f32(k) + 0.5) / 4.0;
        let aside = side * select(-22.0, 22.0, (k & 1) == 1) * (1.0 + s);
        let part = 2.0 * (1.0 - s) / 4.0;
        before += part * filled(ring, low + way * s * BEFORE + aside);
        behind += part * filled(ring, low - way * s * BEHIND + aside);
    }
    before = min(before, 1.0);
    behind = min(behind, 1.0);
    let rises = carries * (0.85 * before * before - 0.45 * behind);
    let slope = carries * (1.7 * before / BEFORE + 0.9 * behind * (1.0 - behind) / BEHIND);
    return vec3<f32>(rises, slope, smoothstep(3.0, 18.0, carries) * max(before * before, 0.75 * behind));
}
// How far before and behind a stone that is felt (cm).
const BEFORE: f32 = 150.0;
const BEHIND: f32 = 240.0;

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
    let away = length(out.rel);
    // (Nothing of it where the pieces that are not cut begin, nor where it falls, is calm or becomes a lake.)
    let much = (1.0 - smoothstep(0.5 * WAVES_TO, 0.95 * WAVES_TO, away)) * (1.0 - smoothstep(0.2, 0.6, out.looks.y)) * (1.0 - smoothstep(0.0, 0.3, out.share.y)) * smoothstep(LIVELY, 0.2, out.looks.x);
    // (Nor out of the picture.)
    let shown = out.clip.w > -200.0 && all(abs(out.clip.xy) < vec2<f32>(1.1 * abs(out.clip.w) + 300.0));
    if (much > 0.0 && out.going.y > 0.5 && shown) {
        let speed = max(out.going.y, 20.0);
        let edge = min(abs(out.across.x) / out.across.y, 1.2);
        // (Only waves that the grid can hold: as seen by a pixel of 14 cm.)
        let aside = strand(out.across.x, out.going.x, speed, out.looks.x, 14.0);
        let foam = ragged(out.looks.x, out.going.x, aside, speed);
        let rough = min(foam * 1.15, 1.0) * (1.0 - 0.5 * edge * edge);
        // (The bank is no stone: the water runs along it.)
        let stones = (1.0 - smoothstep(0.7, 1.0, edge)) * met(out.rel, vec2<f32>(-out.aside.y, out.aside.x), speed, away);
        out.struck = much * stones.yz;
        out.rel.y += much * stones.x;
        out.rel.y += much * (waves(out.going.x, aside, speed, out.across.y, rough, 14.0).x - waves_mean(out.across.y, rough));
        out.clip = globals.view_proj * vec4<f32>(out.rel, 1.0);
    }
    return out;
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
    let aside = strand(v.across.x, time, speed, v.looks.x, far * globals.up.w);
    let edge = min(abs(v.across.x) / v.across.y, 1.2);
    // Which way is downstream (x, z), and how the surface leans without its waves.
    let along = vec2<f32>(-v.aside.y, v.aside.x);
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
    let now = globals.clock.x;
    let falls = smoothstep(0.55, 1.0, v.looks.y);
    var foam = v.looks.x;
    foam = ragged(foam, time, aside, speed);
    foam = min(foam + 0.3 * v.struck.y, 1.0);
    // Slower and calmer by the banks.
    let rough = min(foam * 1.15, 1.0) * (1.0 - 0.5 * edge * edge);
    var lean = vec2<f32>(0.0);
    var white = 0.0;
    if (falls < 1.0) {
        let h = waves(time, aside, speed, v.across.y, rough, pixel);
        lean = along * (h.y / speed + v.struck.x) + v.aside * h.z;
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
        let from_ = 1.05 - 0.84 * foam;
        white = smoothstep(from_ - soft * 0.5, from_ + soft, p) * smoothstep(0.05, 0.25, foam);
        // (White water is not one white: it lies in heaps, darker between them.)
        white *= 1.0 - 0.72 * large * smoothstep(0.78, 0.36, p + 0.10 * foam);
        // (And it is all bubbles and strands, never a sheet.)
        white *= 1.0 - 0.6 * fine * smoothstep(0.66, 0.3, pattern(time - now, aside, speed, 60.0, 17.0, 18u));
        // (Bubbles, close by.)
        let bubbles = drawn(6.0, pixel);
        if (bubbles > 0.0 && white > 0.0) {
            let grain = 0.6 * pattern(time - now, aside, speed, 14.0, 7.0, 19u) + 0.4 * pattern(time - now, aside, speed, 8.0, 4.0, 20u);
            white *= 1.0 - bubbles * mix(0.85, 0.42, white) * smoothstep(0.62, 0.3, grain);
        }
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
        // (Hardly a hole in the middle: with more, the water was lost in the rock.)
        let torn = foam * (0.14 + 0.60 * pow(min(frayed, 1.2), 4.0));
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
    // (So does how rough it runs, into those of the third: water.wgsl.)
    // (How far it is a lake goes into the whole numbers of the last: `flow_told` of materials.wgsl.)
    let sea = smoothstep(0.0, 0.97, v.share.y + 0.10 * (pattern(time - now, aside, speed, 1500.0, 500.0, 31u) - 0.5) * smoothstep(0.0, 0.2, v.share.y));
    return Flows(vec4<f32>(far, 0.0, 0.0, 0.0), vec4<f32>(whole * (1.0 - sea), 0.98 * white * (1.0 - sea) + 2.0 * floor(7.0 * clamp(foam, 0.0, 1.0) * (1.0 - sea) * (1.0 - falls) + 0.5), min(there, 0.98) + 2.0 * floor(sea * 62.0 + 0.5)));
}
