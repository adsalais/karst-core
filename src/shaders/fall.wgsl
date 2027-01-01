// The falling rain and snow, over the finished picture. From Karst, whole
// but for where it reads what is overhead (cover.wgsl) and what stands in
// front (what mesh.wgsl drew). (globals.wgsl and what follows it come
// before this file.)
//
// Every drop and flake is a point in the world, drawn as a small square
// turned to the camera.
//
// Nothing is stored for them. The air is divided into grids of cells fixed
// in the world: three sizes, 30 cm cells for what falls within arm's reach,
// 1 m cells out to 7 m, 3.7 m cells out to 26 m (beyond that it is the
// haze). Each cell holds up to two particles, at places of their own, and
// each grid falls and drifts as a whole at its own speed, so that not
// everything moves alike. One square is drawn for every particle of the
// 16 x 16 x 16 cells round the camera in each grid: its number says which
// cell it is, a hash of the cell says whether it is there and where.
//
// So rain passes by as you walk, falls the right way wherever you look
// (feet and zenith included), and is hidden by what stands in front.
//
// It is drawn after the frames are blended (taa.wgsl), on a copy of the
// picture: blended with the frames before, a drop would be a tenth of
// itself with nine ghosts behind it, and left in the kept picture it
// would be blended into the next.

@group(1) @binding(0) var cover: texture_2d<f32>;     // cover.wgsl (its near map is read)
@group(1) @binding(1) var place: texture_2d<f32>;     // what mesh.wgsl drew
@group(1) @binding(2) var picture: texture_2d<f32>;   // the finished picture

// (gpu.rs draws 2 kinds x FALL_GRIDS x FALL_SIDE^3 cells x 2 to a cell, FALL_SIDE along each side of the block round the camera: `FALL_INSTANCES`.)

// (One round of mixing for a cell.)
fn hash_cell3(c: vec3<i32>, seed: u32) -> u32 {
    return pcg((u32(c.x) * 73856093u) ^ (u32(c.y) * 19349663u) ^ (u32(c.z) * 83492791u) ^ (seed * 2654435761u));
}

// The picture as it is, before anything falls in it.
@vertex
fn vs_picture(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs_picture(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(picture, vec2<i32>(fc.xy), 0).rgb, 1.0);
}

// How much of a drop or flake at this point (cm, from the camera) is to be
// seen: 0 under a roof, and under a tree fewer of them. By the map of
// cover.wgsl. `own` is the particle's own number, 0 to 1: under a tree each
// one is left out or not by it, so they thin out and none is cut by a
// line. Further off than the map nothing is known and all are seen (what
// stands in front still hides them).
fn unsheltered(rel: vec3<f32>, own: f32) -> f32 {
    if (max(abs(rel.x), abs(rel.z)) > (f32(COVER_N / 2) - 1.5) * f32(COVER_COL)) {
        return 1.0;
    }
    let column = (globals.window[0].xz * i32(CHUNK) + vec2<i32>(floor(globals.eye_in_window[0].xz + rel.xz))) >> vec2<u32>(COVER_SHIFT);
    let over = textureLoad(cover, column & vec2<i32>(COVER_N - 1), 0);
    if (cam_alt() + rel.y < over.x) {
        return 0.0;
    }
    // (A tree keeps off up to four flakes in five.)
    let tree = over.y * 0.8;
    return 1.0 - smoothstep(own - 0.08, own + 0.08, tree - 0.08);
}

// One snowflake seen `d` (x, y: cm in the plane facing the camera) from its
// middle, `r` cm across the arms, a pixel being `px` cm there. Close by it
// is a six-armed star with side branches, turning slowly and seen at a
// tilt; small on screen, a soft dot. `h`: its own random number.
fn flake(d: vec2<f32>, r: f32, px: f32, h: u32, time: f32) -> f32 {
    let dist = length(d);
    let soft = max(r, 1.0 * px);
    let dot_a = (1.0 - smoothstep(0.45 * soft, soft, dist)) * clamp(r / soft, 0.45, 1.0);
    // (In a blizzard no flake shows its shape: they are gone past too fast.)
    let big = smoothstep(2.5, 5.0, r / px) * (1.0 - globals.wx[6].z);
    if (big <= 0.0 || dist > r) {
        return dot_a * (1.0 - big);
    }
    let turn = f32(h & 1023u) * 0.00614 + time * (f32((h >> 10u) & 255u) / 255.0 - 0.5) * 1.6;
    let tilt = 0.45 + 0.55 * abs(cos(time * (0.5 + f32((h >> 18u) & 63u) / 63.0) + f32(h >> 24u)));
    let q = vec2<f32>(d.x * cos(turn) - d.y * sin(turn), (d.x * sin(turn) + d.y * cos(turn)) / tilt) / r;
    let rad = length(q);
    if (rad > 1.0) {
        return 0.0;
    }
    // Folded into one arm: `along` it and `off` to its side.
    let sector = 1.0471976;
    let a = (fract(atan2(q.y, q.x) / sector + 0.5) - 0.5) * sector;
    let along = rad * cos(a);
    let off = rad * abs(sin(a));
    let edge = px / r;                       // a pixel, in the flake's own measure
    var line = off - 0.045;                  // the arm
    // Two pairs of side branches, at 60 degrees.
    for (var k = 0; k < 2; k++) {
        let at = 0.42 + 0.26 * f32(k);
        let len = 0.24 - 0.08 * f32(k);
        let p = vec2<f32>(along - at, off);
        let t = clamp(dot(p, vec2<f32>(0.5, 0.8660254)), 0.0, len);
        line = min(line, length(p - vec2<f32>(0.5, 0.8660254) * t) - 0.035);
    }
    line = min(line, rad - 0.17);            // the plate in the middle
    let star = (1.0 - smoothstep(-0.5 * edge, edge, line)) * (1.0 - smoothstep(0.9, 1.0, rad));
    return mix(dot_a, star, big);
}

struct FallOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) d: vec2<f32>,                          // from the particle's middle, cm, in the square's own axes
    @location(1) @interpolate(flat) shape: vec4<f32>,   // snow: radius, cm to a pixel, streak length, strength. Rain: half length on screen, width, -, strength
    @location(2) @interpolate(flat) more: vec4<f32>,    // snow: the way it is blown, in the square's axes (x, y); how far off; 1 for snow
    @location(3) @interpolate(flat) h: u32,
};

// Fireflies, in the place of the drops of a dry evening: each keeps to some metres of the world, goes round there a hand or a man's height over the
// ground, and glows for a second or two, then not for some.
fn firefly(vi: u32, k: u32, twin: u32, idx: vec3<f32>) -> FallOut {
    var out: FallOut;
    out.clip = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    let cell = array<f32, 3>(30.0, 105.0, 367.0)[k];
    let period = i32(cell) * 256;
    let whole = globals.window[0].xyz * i32(CHUNK);
    let wrapped = ((whole % vec3<i32>(period)) + vec3<i32>(period)) % vec3<i32>(period);
    let o = vec3<f32>(wrapped) + globals.eye_in_window[0].xyz;
    let c = floor(o / cell) + idx;
    var h = hash_cell3(vec3<i32>(c) & vec3<i32>(255), 71u + k + 7u * twin);
    h = h * 747796405u + 2891336453u;
    if (f32(h >> 22u) / 1023.0 >= array<f32, 3>(0.0, 0.10, 0.90)[k] * globals.wx[12].w) {
        return out;
    }
    let h2 = (h ^ (h >> 15u)) * 2654435761u;
    let r3 = vec3<f32>(f32(h2 & 1023u), f32((h2 >> 10u) & 1023u), f32((h2 >> 20u) & 1023u)) / 1023.0;
    let turns = 2.0 * 3.14159265 * globals.clock.x / CLOCK_TURN;
    // (Whole rounds in a turn of the clock.)
    let w = floor(vec3<f32>(500.0, 700.0, 400.0) + 400.0 * r3);
    let rel = (c + r3) * cell - o + vec3<f32>(sin(w.x * turns + 9.0 * r3.y), 0.5 * sin(w.y * turns + 7.0 * r3.z), cos(w.z * turns + 8.0 * r3.x)) * 0.3 * cell;
    let dist = length(rel);
    let far = 7.0 * cell;
    let fwd = globals.forward.xyz;
    if (dot(rel, fwd) < 60.0 || dist > far) {
        return out;
    }
    let column = (globals.window[0].xz * i32(CHUNK) + vec2<i32>(floor(globals.eye_in_window[0].xz + rel.xz))) >> vec2<u32>(COVER_SHIFT);
    let over = cam_alt() + rel.y - textureLoad(cover, column & vec2<i32>(COVER_N - 1), 0).x;
    let low = smoothstep(5.0, 40.0, over) * (1.0 - smoothstep(160.0, 330.0, over));
    let beat = sin(floor(1100.0 + 700.0 * r3.z) * turns + 40.0 * r3.x);
    let glow = smoothstep(0.1, 0.8, beat) * low * (1.0 - smoothstep(0.7 * far, far, dist)) * smoothstep(60.0, 160.0, dist);
    if (glow <= 0.01) {
        return out;
    }
    let px = dist * globals.up.w;
    let r = max(7.0, 2.6 * px);
    let d = (vec2<f32>(f32(vi & 1u), f32(((vi + 1u) / 3u) & 1u)) * 2.0 - 1.0) * r;
    let ax = normalize(cross(rel, globals.up.xyz));
    let ay = normalize(cross(ax, rel));
    let p = rel + ax * d.x + ay * d.y;
    let ahead = dot(p, fwd);
    out.clip = vec4<f32>(dot(p, globals.right.xyz) / (dot(globals.right.xyz, globals.right.xyz) * ahead), dot(p, globals.up.xyz) / (dot(globals.up.xyz, globals.up.xyz) * ahead), 0.5, 1.0);
    out.d = d;
    out.shape = vec4<f32>(r, max(0.6, 0.8 * px), 0.0, glow);
    out.more = vec4<f32>(0.0, 0.0, dist, 2.0);
    return out;
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> FallOut {
    var out: FallOut;
    out.clip = vec4<f32>(2.0, 2.0, 0.0, 1.0);   // nothing, until found otherwise
    let per_grid = FALL_SIDE * FALL_SIDE * FALL_SIDE * 2u;
    let snow = ii >= per_grid * FALL_GRIDS;
    let j = ii % (per_grid * FALL_GRIDS);
    let k = j / per_grid;
    let twin = j & 1u;
    let n = (j % per_grid) >> 1u;
    let idx = vec3<f32>(f32(n % FALL_SIDE), f32((n / FALL_SIDE) % FALL_SIDE), f32(n / (FALL_SIDE * FALL_SIDE))) - f32(FALL_SIDE / 2u);

    let amount = globals.wx[0].y;
    if (amount <= 0.0 && !snow && k > 0u && globals.wx[12].w > 0.01) {
        return firefly(vi, k, twin, idx);
    }
    // Snow instead of rain at the camera's height, by the temperature there (both, near freezing).
    let snow_share = smoothstep(1.5, -0.5, globals.wx[10].x);
    let share = select(1.0 - snow_share, snow_share, snow);
    if (amount <= 0.0 || share <= 0.0) {
        return out;
    }
    let time = globals.clock.x;
    let bl = globals.wx[6].z;                    // how much of a blizzard it is
    let fk = f32(k) * 1.5;
    let cell = array<f32, 3>(30.0, 105.0, 367.0)[k];
    let near = select(2.0 * cell, 9.0, k == 0u);
    let far = 7.0 * cell;
    let wind = vec3<f32>(globals.wx[5].x, 0.0, globals.wx[5].y);
    var vel: vec3<f32>;
    var chance: f32;
    if (snow) {
        // Snow sinks at half a metre a second or so, and wanders: each grid
        // its own way. In a blizzard it is driven by the wind, some 1.5 to
        // 2 m/s sideways while it sinks 3 m/s: about 30 degrees off the
        // plumb line. (Nearly level, and then at 45 degrees, it looked as if
        // little of it ever reached the ground.)
        vel = vec3<f32>(sin(fk * 2.4 + 0.5), 0.0, cos(fk * 1.9 + 1.0)) * (22.0 + 40.0 * bl) + wind * (160.0 + bl * (200.0 + 40.0 * fk))
            + vec3<f32>(0.0, -(48.0 + 9.0 * fk + 260.0 * bl), 0.0);
        chance = 0.18 + 0.52 * amount + 0.3 * bl;
    } else {
        vel = (wind + vec3<f32>(0.03 * sin(fk * 2.1), -1.0, 0.03 * cos(fk * 1.7))) * (820.0 + 70.0 * fk);
        chance = 0.18 + 0.52 * amount;
    }
    let seed = select(11u, 31u, snow) + k;

    // The camera in the grid's own space. (Kept small: whole cm wrapped at
    // 256 cells, where the grid repeats, before anything is a float.)
    let period = i32(cell) * 256;
    let whole = globals.window[0].xyz * i32(CHUNK);
    let wrapped = ((whole % vec3<i32>(period)) + vec3<i32>(period)) % vec3<i32>(period);
    let fseed = f32(seed);
    var moved = vel * time;
    // (A slow swirl of the whole grid. In a blizzard it is a gust: wider and quicker.)
    moved += vec3<f32>(sin(time * (0.41 + 0.5 * bl) + fseed), 0.3 * bl * sin(time * 0.9 + fseed), cos(time * (0.33 + 0.4 * bl) + 2.0 * fseed)) * select(4.0, 14.0 + 50.0 * bl, snow);
    moved -= floor(moved / f32(period)) * f32(period);
    let o = vec3<f32>(wrapped) + globals.eye_in_window[0].xyz - moved;

    let c = floor(o / cell) + idx;
    var h = hash_cell3(vec3<i32>(c) & vec3<i32>(255), seed);
    h = h * 747796405u + 2891336453u;
    if (twin == 1u) {
        h = h * 747796405u + 2891336453u;
    }
    if (f32(h >> 22u) / 1023.0 >= chance) {
        return out;
    }
    let h2 = (h ^ (h >> 15u)) * 2654435761u;
    let r3 = vec3<f32>(f32(h2 & 1023u), f32((h2 >> 10u) & 1023u), f32((h2 >> 20u) & 1023u)) / 1023.0;
    var rel = (c + 0.5 + (r3 - 0.5) * 0.5) * cell - o;
    if (snow) {
        // A flake swings from side to side as it sinks.
        let ph = f32(h2 >> 24u);
        rel += vec3<f32>(sin(time * (1.1 + r3.x) + ph), 0.25 * sin(time * (1.7 + r3.z) + ph * 2.0), cos(time * (0.9 + r3.y) + ph * 1.3)) * min(0.16 * cell, 7.0);
    }
    let dist = length(rel);
    let fwd = globals.forward.xyz;
    if (dot(rel, fwd) < 6.0 || dist > far) {
        return out;
    }
    // (The grid's first and last cells fade in and out: no shell where it ends.)
    let strength = smoothstep(near * 0.5, near, dist) * (1.0 - smoothstep(0.7 * far, far, dist))
        * unsheltered(rel, f32((h2 >> 3u) & 255u) / 255.0) * share;
    if (strength <= 0.0) {
        return out;
    }
    let rd = rel / dist;
    let px = dist * globals.up.w;                // cm to a pixel, there
    let upward = normalize(globals.up.xyz);
    let dir = normalize(vel);
    let across = dir - rd * dot(dir, rd);        // the way it moves, as seen from here
    let corner = vec2<f32>(f32(vi & 1u), f32(((vi + 1u) / 3u) & 1u)) * 2.0 - 1.0;   // two triangles: 00 10 01, 01 10 11
    var ax: vec3<f32>;
    var ay: vec3<f32>;
    var half: vec2<f32>;
    if (snow) {
        ax = normalize(cross(rd, upward));
        ay = cross(ax, rd);
        let r = (0.4 + 0.6 * r3.x * r3.x) * max(1.0, cell / 60.0);
        // (Snow driven by the wind is a short streak, as rain is: what a flake covers in a hundredth of a second.)
        let blown = min(max(length(vel) - 150.0, 0.0) / 260.0, 0.12 * cell);
        half = vec2<f32>(max(r, px) + 0.5 * blown + px);
        out.shape = vec4<f32>(r, px, blown, strength * 0.9 * (1.0 - 0.3 * bl));
        out.more = vec4<f32>(dot(across, ax), dot(across, ay), dist, 1.0);
    } else {
        // A drop is a streak: as far as it falls while the eye holds one picture.
        let len = min(0.45 * cell, 12.0 + 0.1 * cell);
        let la = length(across);
        ay = select(cross(normalize(cross(rd, upward)), rd), across / max(la, 1e-5), la > 1e-3);
        ax = cross(rd, ay);
        let wide = max(0.07, 0.75 * px);
        half = vec2<f32>(wide + px, 0.5 * len * la + wide + px);
        out.shape = vec4<f32>(0.5 * len * la, wide, 0.0, strength * 0.5 * clamp(0.07 / wide, 0.3, 1.0));
        out.more = vec4<f32>(0.0, 0.0, dist, 0.0);
    }
    // Not one whose streak reaches back to the lens. A drop 6 to 9 cm ahead
    // has a streak 13 cm long, and seen nearly end-on (looking up into the
    // rain) one end of it is beside or behind the eye: projected, that
    // corner went off to anywhere, and for one frame the streak was a pale
    // sheet over a third of the picture. A white flash, a few times a
    // second. (Measured in Karst with a still camera in a shower, 900
    // frames: the picture's mean brightness jumped by up to 38 of 255 from
    // one frame to the next before, 0.4 after.) So a drop is left out if
    // any corner is within 4 cm of the eye's plane, and fades in over the
    // next 8 cm so that none appears at a stroke. Clamping the corner
    // instead would bend the streak.
    let nearest = dot(rel, fwd) - abs(half.x * dot(ax, fwd)) - abs(half.y * dot(ay, fwd));
    if (nearest < 4.0) {
        return out;
    }
    out.shape.w *= smoothstep(4.0, 12.0, nearest);
    let d = corner * half;
    // Where that corner is in the picture. (`right` and `up` are as long as the picture reaches at one unit ahead.)
    let p = rel + ax * d.x + ay * d.y;
    let ahead = dot(p, fwd);
    out.clip = vec4<f32>(dot(p, globals.right.xyz) / (dot(globals.right.xyz, globals.right.xyz) * ahead), dot(p, globals.up.xyz) / (dot(globals.up.xyz, globals.up.xyz) * ahead), 0.5, 1.0);
    out.d = d;
    out.h = h2;
    return out;
}

@fragment
fn fs(v: FallOut) -> @location(0) vec4<f32> {
    // Hidden by whatever stands nearer than it.
    let drawn = textureLoad(place, vec2<i32>(v.clip.xy), 0);
    if (floor(drawn.w) != 0.0 && v.more.z >= length(drawn.xyz)) {
        discard;
    }
    if (v.more.w > 1.5) {
        // A firefly: a bright point in a soft light.
        let off = length(v.d);
        let light = 0.9 * exp(-pow(off / v.shape.y, 2.0)) + 0.16 * pow(max(1.0 - off / v.shape.x, 0.0), 2.0);
        return vec4<f32>(0.78, 1.0, 0.30, light * v.shape.w);
    }
    var hit: f32;
    var tone: vec3<f32>;
    if (v.more.w > 0.5) {
        let a2 = v.more.xy;
        let blown = v.shape.z;
        let bb = v.d - a2 * clamp(dot(a2, v.d) / max(dot(a2, a2), 1e-6), -0.5 * blown, 0.5 * blown);
        hit = flake(bb, v.shape.x, v.shape.y, v.h, globals.clock.x);
        tone = vec3<f32>(0.92, 0.94, 0.97);
    } else {
        let sy = clamp(v.d.y, -v.shape.x, v.shape.x);
        let dist = length(vec2<f32>(v.d.x, v.d.y - sy));
        let taper = 0.35 + 0.65 * (0.5 + 0.5 * sy / max(v.shape.x, 1e-3));      // brighter at its head
        hit = (1.0 - smoothstep(0.4 * v.shape.y, v.shape.y, dist)) * taper;
        tone = vec3<f32>(0.62, 0.66, 0.72);
    }
    // Lit by the sky, like everything else: pale by day, dim at night,
    // bright for the instant of a flash.
    let glare = mix(0.06, 1.0, daylight()) * mix(0.6, 1.0, globals.wx[3].w) + globals.wx[1].w * 1.5;
    return vec4<f32>(min(tone * glare, vec3<f32>(1.0)), hit * v.shape.w);
}
