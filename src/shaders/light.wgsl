// Gives each pixel its colour: the surface the mesh pass drew there, lit
// by the sun, whose ray is traced through the octrees, and by the sky.
// (rays.wgsl comes before this file.)

@group(1) @binding(0) var place: texture_2d<f32>;    // what mesh.wgsl drew: see `Drawn` there
@group(1) @binding(1) var facing: texture_2d<f32>;

@group(1) @binding(5) var first: texture_2d_array<f32>; // the sun's light for the pixels that have a ray of their own, this frame's and the last one's: first.wgsl
@group(1) @binding(13) var first_at: texture_2d_array<f32>;  // and where those are
@group(1) @binding(8) var sky_map: texture_2d<f32>;     // the foliage over the ground, for the sky's light: crowns.wgsl
@group(1) @binding(9) var metered: texture_2d<f32>;     // the exposure: meter.wgsl
@group(1) @binding(11) var cover: texture_2d<f32>;      // what is overhead, from above: cover.wgsl
@group(1) @binding(10) var crowns: texture_2d<f32>;     // how far under broadleaf crowns the ground is: crowns.wgsl
@group(1) @binding(12) var ground_map: texture_2d_array<f32>;  // how far the land is from rock, a map to a layer: ground.rs
@group(1) @binding(14) var biome_map: texture_2d_array<u32>;  // a generated world's biomes, those of the land and those of the water: atlas.rs

@group(1) @binding(16) var flow_seen: texture_2d<f32>;  // (a generated world) w: not 0 where that is a river's. river_seen.wgsl
@group(1) @binding(15) var water_map: texture_2d<f32>;  // (a generated world) how far the surface of the water in front of the ground is (cm), 0: none. water_seen.wgsl

// Light that ripples gather on a bed: thin bright lines that move.
fn caustics(base: vec3<i32>, local: vec3<f32>) -> f32 {
    let t = globals.clock.x * 0.35;
    let flat = base * vec3<i32>(1, 0, 1);
    let a = vnoise(flat, vec3<f32>(local.x + 34.0 * t, 0.0, local.z + 20.0 * t), 34);
    let b = vnoise(flat, vec3<f32>(local.x - 21.0 * t, 0.0, local.z - 27.0 * t), 27);
    return pow(1.0 - min(abs(a - b) * 3.2, 1.0), 5.0);
}

// A pixel of `first_at` is a leaf if its word is as much as this; and which way it faces (`facing_word` in first.wgsl).
const LEAF_WORD: u32 = 1u << 22u;
fn faces_of(word: u32) -> vec3<f32> {
    return unfolded(vec2<f32>(vec2<u32>(word & 2047u, (word >> 11u) & 2047u)) / 2047.0 * 2.0 - 1.0).xzy;
}

// How far apart (of the sun's whole light) the pixels around may be for
// one between them to take their light and send no ray.
const AGREE: f32 = 0.02;
// How near in the world (cm) a ray's leaf must be to a leaf to tell it
// its light; or as near as the rays are apart there, where that is more.
const LEAF_NEAR: f32 = 10.0;
// How many of the nine must be of a pixel's surface for it to take their light.
const MOST_OF_NINE: f32 = 3.0;
// How far apart in the world (cm, and a hundredth of how far off they are) two pixels share the sky's light by half.

// `c`, which is `seen_to` cm away toward `rd` (the sky: a large number),
// with the clouds over it, as far as it: a peak in the cloud fades into
// it and is not cut off. They take on the blue of distance like anything
// else. And the sun's rays in the haze, when there are any.
fn under_clouds(c_in: vec3<f32>, rd: vec3<f32>, seen_to: f32, px: vec2<f32>) -> vec3<f32> {
    var c = c_in;
    let jitter = pixel_jitter(px);
    // Rain that falls further off hangs under the clouds, before them: it is seen from below only.
    let below = smoothstep(globals.wx[2].x + 0.35 * globals.wx[2].y, globals.wx[2].x, cam_alt());
    var veil = 1.0;
    if (below > 0.0) {
        veil = mix(1.0, rain_between(rd, seen_to), below);
    }
    c = through_smoke(c, rd, seen_to, jitter);
    let cl = clouds(vec2<f32>(0.0), cam_alt(), rd, seen_to, 68, jitter);
    if (cl.a < 1.0) {
        c = c * cl.a + fogged(cl.rgb / (1.0 - cl.a), rd, cloud_dist) * (1.0 - cl.a);
    }
    if (veil < 1.0) {
        let wet_air = mix(plain_sky(normalize(vec3<f32>(rd.x, 0.35, rd.z)), false), vec3<f32>(dot(plain_sky(vec3<f32>(0.0, 1.0, 0.0), false), vec3<f32>(0.33))), 0.6) * 0.62;
        c = mix(wet_air, c, veil) + rainbow(rd, smoothstep(0.0, 0.5, 1.0 - veil) * smoothstep(0.03, 0.45, globals.wx[3].w) * (1.0 - smoothstep(0.25, 0.7, globals.wx[0].y)) * below);
    }
    c = through_banks(c, rd, seen_to, jitter);
    // (Whatever goes wrong in a cloud or a bank may not fill a part of the sky with white. Of all comparisons with what is no number, none holds.)
    let sum = dot(abs(c), vec3<f32>(1.0));
    if (!(sum < 400.0)) {
        c = select(vec3<f32>(0.0), c_in, dot(abs(c_in), vec3<f32>(1.0)) < 1.0e6);
    }
    if (globals.wx[5].z > 0.01) {
        c += sun_rays(rd, seen_to, jitter);
    }
    return c;
}

// What the lava in the crater of a volcano that burns gives a surface `at` from the camera: the cracks of its own crust, and its light on the walls round it.
fn lava_light(at: vec3<f32>, n: vec3<f32>, colour: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 3; k++) {
        let foot = globals.wx[14 + 2 * k];
        let fire = smoothstep(0.8, 1.0, globals.wx[15 + 2 * k].y);
        let d = at - foot.xyz;
        let off = length(d.xz) / max(foot.w, 1.0);
        if (fire <= 0.0 || off > 1.5) {
            continue;
        }
        let t = globals.clock.x / CLOCK_TURN;
        let wide = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(d.x / 21000.0, 6.0 * t, d.z / 21000.0), 0.0);
        let fine = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(d.z / 5300.0, 0.4 + 9.0 * t, d.x / 5300.0), 0.0);
        // Plates of crust, and the glow between them: most of it where the lake is open.
        let open = smoothstep(0.34, 0.12, off + 0.25 * (wide.r - 0.5)) * smoothstep(2500.0, 900.0, abs(d.y)) * smoothstep(0.6, 0.9, n.y);
        let crack = 1.0 - smoothstep(0.0, 0.055, abs(wide.a - 0.5)) + 0.6 * (1.0 - smoothstep(0.0, 0.05, abs(fine.a - 0.5)));
        let hot = smoothstep(0.58, 0.72, wide.g);
        sum += fire * open * (vec3<f32>(5.5, 1.35, 0.16) * crack + vec3<f32>(7.5, 2.3, 0.35) * hot + vec3<f32>(0.25, 0.03, 0.005));
        let to = normalize(vec3<f32>(-d.x, 0.10 * foot.w - d.y, -d.z));
        sum += fire * colour * vec3<f32>(3.4, 0.75, 0.10) * (0.35 + 0.65 * max(dot(n, to), 0.0)) * smoothstep(1.3, 0.2, off) / (1.0 + 3.0 * off * off);
    }
    return sum;
}

// Snow lying at a height above the lake, cm.
// What is over a place, from one of the two maps of cover.wgsl (`level`
// 0: the near one): x, how far it is under something rain and snow do not
// fall through (0 to 1); y, how much foliage is over it (0 to 1).
// `where_cm` + `part`: the place in the world, on the ground plane;
// `h`: its height above the lake; `n`: which way it faces; `drawn_to`:
// how far the surface drawn there may be from the land's own (cm).
//
// Each of the four columns round the place says whether its top is over
// the place, and they are weighed by how near they are: the edge of a
// roof's dry ground is true to half a column and round at its corners.
// (The heights weighed first, a trunk's column made a dry square two
// columns wide.) A column's top is compared with where the ground would
// be at that column if it went on as it faces here: on a slope the
// ground of the next column uphill is not a roof. And what stands
// upright asks the columns in front of it, not its own: a wall is under
// the roof of the room it faces, and a cliff is not under itself. A
// steep face is not taken to go on down as it faces, though: a ledge of
// rock on a hillside has the hill at its foot, not a drop. (Taken to go
// on, the ledges 100 m off read as under the ground before them: less
// wet and less snowed on than the grass between.)
//
// A top counts as over the place from `drawn_to` above it, a wide cell
// of the mesh (`mesh::COARSER`): the map is traced through the octrees,
// and the mesh the place is on is made from cells four times as wide
// as its ring's, up to one of them off the octree's surface. With the
// map's own 0.3 of a column alone, open slopes under snow read as
// roofed in rings along the levels and in dashes along the chunks'
// edges, bare of snow there: 60 m off, looking down a slope of 45
// degrees, 33 256 pixels of 1280 x 720 for 216 with this; over a
// valley 426 for 180, from 60 m over a mountain 85 for 13. Under the
// slabs of the scene of pillars and slabs, 551 895 and 551 759: what
// is under a roof stays so.
//
// And a top is a roof only if the place is under its underside too
// (z, cover.wgsl): the ground of a slope has no underside, however
// much higher than expected the next column's is. By the top alone,
// a steeper stretch of a mountain's side was a roof to the ground
// just below it, in blots and dashes bare of snow that moved as the
// camera did: 50 m over such a side 6 531 pixels of 1280 x 720, none
// with this, and the 216, 180 and 13 above none either. Under the
// slabs 520 661: what is no longer under a roof is the ground at the
// foot of a pillar, and the edges of the slabs' own tops.
fn cover_from(level: i32, where_cm: vec2<i32>, part: vec2<f32>, h: f32, n: vec3<f32>, drawn_to: f32) -> vec2<f32> {
    let shift = COVER_SHIFT + 2u * u32(level);
    let col = f32(1u << shift);
    let ahead = n.xz * col;
    let asked = part + ahead;
    let whole = where_cm + vec2<i32>(floor(asked));
    let pos = (vec2<f32>(whole & vec2<i32>((COVER_N << shift) - 1)) + fract(asked)) / col - 0.5;
    let first = vec2<i32>(floor(pos));
    let f = pos - floor(pos);
    var found = vec2<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let d = vec2<i32>(k % 2, k / 2);
        let over = textureLoad(cover, ((first + d) & vec2<i32>(COVER_N - 1)) + vec2<i32>(level * COVER_N, 0), 0).xyz;
        // Where the ground would be at that column's middle.
        let off = (vec2<f32>(d) - f) * col + ahead;
        let ground = h - dot(n.xz, off) * min(1.0 / max(n.y, 0.7), 1.0 / max(length(n.xz), 1e-3)) * smoothstep(0.3, 0.7, n.y);
        let w = mix(1.0 - f.x, f.x, f32(d.x)) * mix(1.0 - f.y, f.y, f32(d.y));
        let least = max(0.3 * col, drawn_to);
        found += vec2<f32>(smoothstep(least, least + 0.3 * col, over.x - ground) * smoothstep(0.0, 0.3 * col, over.z - ground), over.y) * w;
    }
    return vec2<f32>(smoothstep(0.15, 0.85, found.x), found.y);
}

// The same from both maps: the near one as far as it goes, then the far
// one, then nothing; each less and less toward its edge, so that none
// ends on a line. `at`: the place from the camera.
fn sheltered(at: vec3<f32>, where_cm: vec2<i32>, part: vec2<f32>, h: f32, n: vec3<f32>, drawn_to: f32) -> vec2<f32> {
    let out = max(abs(at.x), abs(at.z)) / f32((COVER_N / 2) << COVER_SHIFT);
    let near = 1.0 - smoothstep(0.7, 0.9, out);
    let further = 1.0 - smoothstep(0.7, 0.9, out * 0.25);
    var found = vec2<f32>(0.0);
    if (near < 1.0 && further > 0.0) {
        found = cover_from(1, where_cm, part, h, n, drawn_to) * further;
    }
    if (near > 0.0) {
        found = mix(found, cover_from(0, where_cm, part, h, n, drawn_to), near);
    }
    return found;
}

// How much of the sky's light gets to a place, under the foliage there
// is over it: the sky's light, and what the land sends back, were the
// same in a wood and in the open, and on a grey day, when there is no
// other light, nothing told one from the other. Only foliage counts:
// not wood, nor the land. Never less than `SKY_LEAST` gets there (0.3 at
// first: a wood by day was not dark enough).
//
// From the map of the foliage over the ground (crowns.wgsl): each of
// the four columns round the place says how much of its foliage is
// above the place's height, each lets through what that depth of leaves
// does (`through_leaves`), and they are weighed by how near they are.
// Toward the map's edge it counts for less and less. `where_cm` +
// `part`: the place in the world, on the ground plane; `h`: its height
// above the lake; `at`: the place from the camera.
//
// (It was three rays upward through the foliage's ring at cells of
// 1.28 m, for one pixel in four. What a ray finds jumps from one cell to
// the next, and that drew the cells on the ground: squares a little
// darker or lighter, plain on smooth snow and under a crown losing its
// leaves.)
const SKY_LEAST: f32 = 0.15;
fn sky_light(at: vec3<f32>, where_cm: vec2<i32>, part: vec2<f32>, h: f32) -> f32 {
    let out = max(abs(at.x), abs(at.z)) / (0.5 * f32(CROWNS_N * CROWNS_COL));
    let counts = 1.0 - smoothstep(0.7, 0.92, out);
    if (counts <= 0.0) {
        return 1.0;
    }
    let pos = (vec2<f32>(where_cm & vec2<i32>(CROWNS_N * CROWNS_COL - 1)) + part) / f32(CROWNS_COL) - 0.5;
    let first = vec2<i32>(floor(pos));
    let f = pos - floor(pos);
    var through = 0.0;
    for (var k = 0; k < 4; k++) {
        let d = vec2<i32>(k % 2, k / 2);
        let column = textureLoad(sky_map, (first + d) & vec2<i32>(CROWNS_N - 1), 0).xyz;
        let above = column.x * clamp((column.y - h) / max(column.y - column.z, 1.0), 0.0, 1.0);
        through += through_leaves(above) * mix(1.0 - f.x, f.x, f32(d.x)) * mix(1.0 - f.y, f.y, f32(d.y));
    }
    return mix(SKY_LEAST, 1.0, mix(1.0, through, counts));
}

// The snow that lies at a place, `at` from the camera (cm): the sky further north is colder.
fn snow_at(at: vec3<f32>) -> f32 {
    return snow_depth(cam_alt() + at.y - globals.wx[6].w * clamp(at.z, -8.0e6, 8.0e6));
}

fn snow_depth(alt: f32) -> f32 {
    let f = clamp(alt / BAND_CM, 0.0, 14.999);
    let i = u32(f);
    return mix(globals.snow[i / 4u][i % 4u], globals.snow[(i + 1u) / 4u][(i + 1u) % 4u], f - f32(i));
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the screen.
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// The share of the sun's light that `cm` of foliage lets through to the
// point `at` (cm from the camera), the foliage beginning `begins` cm
// toward the sun (`needles`: a fir's). Not the same everywhere: the foliage is layers of
// leaves (`LEAF_LAYER`), and each layer is the leaf cards' own sprays
// (`shoot_soft`, or `fir_spray_soft`), set out over the plane that faces the sun, turned each its
// own way. A point is in the shadow of the sprays over it, in the light
// between them: under a thin edge of the crown single sprays show, under
// its depth what is left is flecks of sun. And the foliage is thicker and
// thinner in clumps half a metre wide. (It was one grey, the same under
// the whole crown, beside the black of a bough's shadow.)
// Far off, where a leaf is under a pixel, the leaves go and the even
// share is left. And the sun is 0.53 degrees wide: a leaf's shadow is
// blurred over a hundredth of how far the leaf is, each side (`strip`
// in leaves.wgsl). (The leaves were drawn sharp from any distance, only
// paler from 2 m to 10 m: under a bough 4 m up the ground had every
// leaf's outline, as if cut out.)
const LEAF_LAYERS: i32 = 10;    // the layers whose leaves are drawn; deeper ones are taken evenly
// The share of its square that a fir spray covers (measured: 0.076; an
// oak's 0.20, which is `LEAF_COVER`). A layer of needles is that many
// thinner layers, so that the sprays drawn leave the light the even
// share says. (It was one spray a layer: under a fir the drawn shade
// let 0.95 through a layer where the even one lets 0.87, and where a
// fir's shade met an oak's there was an edge.)
const NEEDLE_COVER: f32 = 0.076;
// The squares the leaves' shadows are placed in (cm, 2 to the `SHADE_SHIFT`th), and how far from an edge the next one's come in: see `leaf_shade`.
const SHADE_SHIFT: u32 = 20u;
const SHADE_GRID: i32 = 1 << SHADE_SHIFT;
const SHADE_SEAM: f32 = 2000.0;

// How much a place `far` cm from the camera is drawn as the woods on
// the grass of the land past the trees are (`far_wood` in
// materials.wgsl), 0 to 1: none of it where the last ring with trees
// begins, all of it where that ring ends, which is where the woods take
// over from it; and the trees' shade on the sun's light (`leaf_shade`)
// goes as much. That ring's crowns, in cells of 2.56 m, are blurred
// into one another, and the shade of a wood was in blots, darker than
// the woods on the grass past it: from 1200 m up a dark ring round the
// camera, ending on a line. (There, at 1280 x 720, the green of that
// ring was 85.0 on average, and 88.6 drawn as the woods are; now 89.3.
// The shade alone gone, with no woods for it, 94.1. Both looks are
// worked out for the grass that has some of each: a light pass of 7.06
// to 7.18 ms for 6.51 to 6.55 from 1200 m up, 5.34 to 5.40 for 5.06 to
// 5.16 from 300 m, at 1920 x 1080; from the ground the same.)
fn woods_share(far: f32) -> f32 {
    let last = max(WOODS_FROM, 2u) - 1u;
    let starts = globals.eye_in_window[last - 1u].w;
    return smoothstep(starts, max(globals.eye_in_window[last].w, starts + 1.0), far);
}

// The leaves' shadows at a point `at` from the camera.
//
// Of a piece of a cut tree (`frame`) they are laid where the place was as
// the tree grew, falling and at rest: the same as before the cut, and they
// go with it. (Laid where it is, a falling crown went through a pattern
// that stood still, and patches of light and dark slid over it.) What
// shade it casts on the rest is laid in the world, as any.
//
// Their pattern is not worked out from the world's origin, where a point
// 1000 km out is known to 8 cm only and the shadows would swim as the
// camera moves: the world is in squares of `SHADE_GRID` cm, and a point's
// place is taken from the middle of its own square, in whole numbers:
// exact to 0.03 cm anywhere. Each square has the pattern over again, so
// that it would break along their edges: within `SHADE_SEAM` of an edge
// the pattern of the square beside goes over into it, half of each on
// the edge itself. That is fixed on the ground: nothing changes as the
// camera goes over an edge. (Taken from the camera's own square it
// changed all at once there.) Within 5 km of the origin, less the seam,
// it is what it was. (Seen with squares of 10 m and a seam of 1.5 m:
// no edge in the picture, and the picture differs from the one without
// a seam in bands along the edges only.)
fn leaf_shade(foliage: f32, begins: f32, needles: bool, at: vec3<f32>, frame: i32) -> f32 {
    // (Where the woods drawn on the grass take over, less and less of it: see `woods_share`.)
    let cm = foliage * (1.0 - woods_share(length(at)));
    if (cm <= 0.0) {
        return 1.0;
    }
    var loose = globals.eye_in_window[0].xyz + at;
    var first = globals.window[0].xz * i32(CHUNK);
    var high = cam_alt() + at.y;
    if (frame >= 0) {
        loose = as_grown(frame, at);
        first = globals.frames[frame].foot.xz;
        high = f32(globals.frames[frame].foot.y) - WATER + loose.y;
    }
    let whole = first + vec2<i32>(floor(loose.xz));
    let square = (whole + SHADE_GRID / 2) >> vec2<u32>(SHADE_SHIFT);
    let within = vec2<f32>(whole - square * SHADE_GRID) + loose.xz - floor(loose.xz);
    let side = select(vec2<f32>(-1.0), vec2<f32>(1.0), within >= vec2<f32>(0.0));
    // How much of the square beside, along x and along z.
    let beside = 0.5 * clamp(1.0 - (0.5 * f32(SHADE_GRID) - abs(within)) / SHADE_SEAM, vec2<f32>(0.0), vec2<f32>(1.0));
    var light = 0.0;
    for (var n = 0; n < 4; n++) {
        let over = vec2<f32>(f32(n & 1), f32(n >> 1));
        let share = mix(1.0 - beside, beside, over);
        if (share.x * share.y > 0.0) {
            let place = within - over * side * f32(SHADE_GRID);
            light += share.x * share.y * leaf_shade_in(cm, begins, needles, at, vec3<f32>(place.x, high, place.y));
        }
    }
    return light;
}

// What the leaves between a point and the sun leave of its light, as a
// pattern of shadows: `at` from the camera, at `world` in its square.
fn leaf_shade_in(cm: f32, begins: f32, needles: bool, at: vec3<f32>, world: vec3<f32>) -> f32 {
    // Where the point is on the plane that faces the sun (cm).
    let sun = globals.sun.xyz;
    let level = normalize(cross(sun, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sun.y) > 0.99)));
    let uv = vec2<f32>(dot(world, level), dot(world, cross(sun, level)));
    // The clumps: smooth noise, 55 cm across.
    let c = uv / 55.0;
    let ci = vec2<i32>(floor(c));
    let cf = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), c - floor(c));
    let corner = vec4<f32>(spot(ci, 0), spot(ci + vec2<i32>(1, 0), 0), spot(ci + vec2<i32>(0, 1), 0), spot(ci + vec2<i32>(1, 1), 0));
    let clump = mix(mix(corner.x, corner.y, cf.x), mix(corner.z, corner.w, cf.x), cf.y);
    let layers = cm / LEAF_LAYER * (0.4 + 1.2 * clump);
    let even = max(pow(1.0 - LEAF_COVER * (1.0 - LEAF_LETS), layers), LEAF_LEAST);
    let sharp = 1.0 - smoothstep(1.5, 4.0, length(at) * globals.up.w);
    if (sharp <= 0.0) {
        return even;
    }
    let cover = select(LEAF_COVER, NEEDLE_COVER, needles);
    let thin = LEAF_COVER / cover;       // drawn layers in a layer
    let drawn = layers * thin;
    var light = pow(1.0 - LEAF_COVER * (1.0 - LEAF_LETS), max(layers - f32(LEAF_LAYERS) / thin, 0.0));
    for (var k = 0; k < LEAF_LAYERS && f32(k) < drawn; k++) {
        // A layer: its sprays in squares a card wide, the squares of each layer lying another way.
        let turn = vec2<f32>(cos(f32(k) * 2.4), sin(f32(k) * 2.4));
        let q = vec2<f32>(uv.x * turn.x - uv.y * turn.y, uv.x * turn.y + uv.y * turn.x) / LEAF_CARD + f32(k) * vec2<f32>(0.37, 0.71);
        let square = vec2<i32>(floor(q));
        let way = spot(square, k + 1) * 6.2832;
        let p = (q - floor(q) - 0.5) * 1.05;
        let on = vec2<f32>(p.x * cos(way) - p.y * sin(way), p.x * sin(way) + p.y * cos(way)) + 0.5;
        // (As blurred as the sun's width makes it from that far: a
        // layer is `LEAF_LAYER` further than the one before it.)
        let blur = SUN * (begins + f32(k) * LEAF_LAYER / thin) / LEAF_CARD * 1.05;
        // (From 0.3 on that share is all that counts: the spray is not worked out.)
        var covered = cover;
        if (blur < 0.3) {
            if (needles) {
                covered = fir_spray_soft(on, blur);
            } else {
                covered = shoot_soft(0u, on, blur);
            }
        }
        // (Blurred wider than a leaf, a spray is its square's even
        // share: the blurred forms lose some, an oak's 0.173 of 0.20
        // at a blur of 0.12, and know nothing of the square beside.)
        covered = mix(covered, cover, smoothstep(0.06, 0.3, blur));
        light *= 1.0 - (1.0 - LEAF_LETS) * min(drawn - f32(k), 1.0) * covered;
    }
    return mix(even, max(light, LEAF_LEAST), sharp);
}

// A number from 0 to 1 for square `c` of layer `k`.
fn spot(c: vec2<i32>, k: i32) -> f32 {
    return f32(hash_cell(vec3<i32>(c, k)) & 0xFFFFu) / 65535.0;
}

// What the light is multiplied by before it is shown (1 before the first frame has been measured).
fn exposure() -> f32 {
    let e = textureLoad(metered, vec2<i32>(0), 0).x;
    return select(1.0, e, e > 0.0);
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    // (After the point of the width is the way the wood runs: see mesh.wgsl.)
    let drawn = textureLoad(place, vec2<i32>(fc.xy), 0);
    var at = vec4<f32>(drawn.xyz, floor(drawn.w));
    let axis = u32(fract(drawn.w) * AXIS_IN_PLACE + 0.5);
    // How far off the water is that this is seen through, if it is.
    var surface_at = 0.0;
    if (GENERATED) {
        let water = textureLoad(water_map, vec2<i32>(fc.xy), 0);
        // (Less and less of it where it falls: what is behind that is wet, but lies at the bottom of nothing, and where the water has gaps it was dark along each of them.)
        surface_at = water.x;
        let flow = textureLoad(flow_seen, vec2<i32>(fc.xy), 0);
        if (water.x > 0.0 && globals.dived.x == 0.0 && flow.w > 0.0 && flow.z >= 0.0) {
            let falls = river_told(water.y).z;
            surface_at = select(mix(water.x, max(length(drawn.xyz) - 3.0, 1.0), smoothstep(0.1, 0.7, falls)), select(water.x, 0.0, falls >= 0.5), at.w == 0.0);
        }
    }
    if (at.w == 0.0) {
        if ((surface_at > 0.0) != (globals.dived.x > 0.0)) {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
        // The sky, the way this pixel looks, through the haze there is.
        // (Less the part of a pixel this frame is drawn aside: see taa.wgsl.)
        let across = fc.xy / vec2<f32>(textureDimensions(place)) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0) - vec2<f32>(globals.forward.w, globals.right.w);
        let rd = normalize(globals.forward.xyz + globals.right.xyz * across.x + globals.up.xyz * across.y);
        return vec4<f32>(struck(shown(exposure() * under_clouds(hazed(sky_seen(rd), rd, 1.0e9), rd, 1.0e9, fc.xy)), rd, -1.0), 1.0);
    }
    var surface = textureLoad(facing, vec2<i32>(fc.xy), 0);
    let piece = u32(surface.w) / FACING_PIECE;
    surface.w = f32(u32(surface.w) % FACING_PIECE);
    // (The far land's place and the way it faces are its octree's.)
    var n = surface.xyz;
    if (u32(surface.w) == FAR_LAND) {
        let found = ground_under(at, n);
        at = found.at;
        n = found.faces;
    }
    // The piece of a cut tree it is of, if it is of one.
    let frame = frame_of(piece, at.xyz, at.w);
    // (No ray where no light would come: the moon under the horizon, a new moon.)
    // (A mass of foliage is lit as the leaves it stands for, facing every way: `MASS_SUN`.)
    let mass = is_mass(drawn.w, u32(surface.w));
    var sunlight = select(max(dot(n, globals.sun.xyz), 0.0), MASS_SUN, mass) * f32(sun_color().b > 0.0);
    if (sunlight > 0.0) {
        // The sun's light is known for one pixel in four, or in as many
        // as the shadows' quality says (first.wgsl).
        // Where the nine of them around this one are of its surface and
        // agree, it has their light; where they do not (a shadow's edge,
        // an outline), what lies between those right beside it. And the
        // same nine of the frame before, round where this place was in
        // its picture: what sun a place gets is the same from one frame
        // to the next, so that they are as good as this frame's, and as
        // the camera moves they are of other places. Older ones are not kept:
        // nothing can trail. (With the four nearest in place of nine,
        // 4, 1 and 5 pixels of three views were off by more than 24
        // levels from a ray for every pixel; with nine, 2, 0 and 1.)
        let px = vec2<i32>(fc.xy);
        let step = globals.rays.xy;
        let every = all(step == vec2<i32>(1));
        let last = vec2<i32>(textureDimensions(first).xy) - 1;
        var low = 1.0;
        var high = -1.0;
        // Those that count: the ones of its surface that sent
        // a ray; for a leaf, the leaves that did (no two leaves are one
        // surface). What their rays say together, and how many they are.
        // (All of the nine had to count: in a wood, where every other pixel is
        // an outline or a leaf, nearly every pixel sent its own ray, and
        // the pass was 17.8 ms for 2.9 without trees.)
        let leaf = is_foliage(u32(surface.w));
        var theirs = vec4<f32>(0.0);
        var count = 0.0;
        // All that sent a ray, of its surface or not, each by how near it is.
        var whatever = vec4<f32>(0.0);
        var whatever_count = 0.0;
        // Those of its surface, each by how near it is: a smooth curve,
        // three of them wide (a quadratic B-spline). By straight lines
        // between the two or four it lies between, the edge of a shadow
        // that slants across the picture had teeth, a step for each ray,
        // with one pixel in four already and plainly with one in nine.
        var beside = vec4<f32>(0.0);
        var near = 0.0;
        // (This frame's alone were not enough: a trunk whose lit side is
        // a pixel wide had none of its own surface near it for stretches,
        // took the light of the dark ground behind, and those stretches
        // came and went as the camera moved. On a birch, at one ray in
        // four, 13 pixels a frame came or went so, and 7 with the frame
        // before; with a ray of their own for such pixels 11, for 1 to 3
        // ms more.)
        let res = vec2<f32>(textureDimensions(place));
        let leaf_near = max(LEAF_NEAR, length(at.xyz) * globals.up.w * f32(step.x));
        for (var ago = select(0, 2, every); ago < 2; ago++) {
            var seen = vec2<f32>(px);
            var then_at = at.xyz;
            if (ago == 1) {
                // (Not where all of this frame's nine count and agree, most of
                // the open ground: as little came and went, and the pass was
                // 8.01 ms for 8.49 at the start.)
                if (!leaf && count == 9.0 && high - low < AGREE) {
                    break;
                }
                then_at = at.xyz + globals.moved.xyz;
                if (piece > FRAMES) {
                    then_at = (globals.was[piece - FRAMES - 1u] * vec4<f32>(at.xyz, 1.0)).xyz;
                }
                let then = globals.before * vec4<f32>(then_at, 1.0);
                seen = (then.xy / then.w * vec2<f32>(0.5, -0.5) + 0.5) * res - 0.5;
                if (globals.moved.w == 0.0 || then.w <= 0.0 || seen.x < 0.0 || seen.y < 0.0 || seen.x > res.x - 1.0 || seen.y > res.y - 1.0) {
                    break;
                }
            }
            let layer = globals.rays.z ^ ago;
            let middle = vec2<i32>(seen + 0.5) / step;
            for (var k = 0; k < 9; k++) {
                let other = clamp(middle + vec2<i32>(k % 3, k / 3) - 1, vec2<i32>(0), last);
                let sent = textureLoad(first, other, layer, 0);
                if (sent.x < 0.0) {
                    continue;
                }
                let there = textureLoad(first_at, other, layer, 0);
                let word = u32(there.w);
                let away = there.xyz - then_at;
                let w = 1.0 / (1.0 + dot(away, away) / (at.w * at.w * 64.0));
                whatever += sent * w;
                whatever_count += w;
                if (select(dot(faces_of(word), n) > 0.95 && abs(dot(away, n)) < at.w, word >= LEAF_WORD, leaf)) {
                    // (They agree if the light they get does, the foliage's share taken evenly.)
                    let light = sent.x * through_leaves(sent.y);
                    low = min(low, light);
                    high = max(high, light);
                    // (Leaves by how near they are in the world. All alike,
                    // a ray from the crown's outer leaves and one from a leaf
                    // deep in it, seen through a gap, counted as much for
                    // both, and each frame's shift of a part of a pixel sent
                    // other rays through the gaps: patches of leaves and
                    // ferns went brighter and darker under a standing camera,
                    // more the fewer the rays. Under an oak at one in nine,
                    // squares of 8 pixels went up and down by 0.23 levels,
                    // the worst by 5.3, for 0.17 and 1.9 now; with a ray for
                    // every pixel it is 0.17 and 1.8.)
                    let share = 1.0 / (1.0 + dot(away, away) / (leaf_near * leaf_near));
                    let one = select(1.0, share * share, leaf);
                    theirs += sent * one;
                    count += one;
                    let off = abs(vec2<f32>(ray_pixel(other)) - seen) / vec2<f32>(step);
                    let edge = max(1.5 - off, vec2<f32>(0.0));
                    let apart = select(0.5 * edge * edge, 0.75 - off * off, off < vec2<f32>(0.5));
                    beside += sent * apart.x * apart.y;
                    near += apart.x * apart.y;
                }
            }
        }
        theirs /= max(count, 1e-30);
        // They agree if their light is the same, or all of it is no more
        // than the least that foliage leaves (a ray stopped by a bough
        // behind deep foliage, beside one that got through: 0 and 0.04).
        // Leaves take what the leaves near them get whatever it is.
        if (!every && select(count >= MOST_OF_NINE, count > 0.0, leaf) && (leaf || high - low < AGREE || high <= LEAF_LEAST * 1.01)) {
            sunlight *= select(0.5 * (low + high) / through_leaves(theirs.y), theirs.x, leaf) * leaf_shade(theirs.y, theirs.z, theirs.w > 0.5, at.xyz, frame);
            if (globals.meter.z > 0.0) {
                // (The steps view: no ray of its own.)
                return vec4<f32>(0.0, 0.0, 0.25 + 0.25 * low, 1.0);
            }
        } else if (!every && whatever_count > 0.0) {
            // They do not agree: a shadow's edge, an outline, a twig,
            // or the soft edge of a shadow cast from far off (under
            // bare trees and a low sun that is most of the ground).
            // It takes the light of those beside it that are of its
            // surface, each by how near; with none, of any of them
            // that are; with none, of whatever is nearest in the world. (It sent its
            // own ray: 0.9 % of the pixels of a wood in July, 5.6 % in
            // December, 1.8 and 3.3 ms of the light pass. A group of
            // pixels waits for the one of them that has a ray to send,
            // and these lie along lines, one in most groups.)
            var from_them = whatever / whatever_count;
            if (near > 0.0) {
                from_them = beside / near;
            } else if (count > 0.0) {
                from_them = theirs;
            }
            sunlight *= from_them.x;
            if (sunlight > 0.0) {
                sunlight *= leaf_shade(from_them.y, from_them.z, from_them.w > 0.5, at.xyz, frame);
            }
            if (globals.meter.z > 0.0) {
                return vec4<f32>(0.25, 0.0, 0.25, 1.0);
            }
        } else {
            // (None of them sent a ray, or every pixel is to send its own.)
            let ray = sun_ray(at, n, u32(surface.w));
            sunlight *= sun_reaching(ray) * leaf_shade(ray.leaves, ray.leaf_from, ray.needles > 0.5, at.xyz, frame);
            if (globals.meter.z > 0.0) {
                // The steps view: what the ray cost, in place of the picture.
                // The darker half of each colour is where the ray was stopped.
                var colour = vec3<f32>(1.0, 0.0, 0.0);
                if (ray.steps < 64) {
                    colour = vec3<f32>(0.0, 0.4, 1.0);
                } else if (ray.steps < 128) {
                    colour = vec3<f32>(0.0, 1.0, 0.0);
                } else if (ray.steps < 256) {
                    colour = vec3<f32>(1.0, 1.0, 0.0);
                } else if (ray.steps < STEPS - 1) {
                    colour = vec3<f32>(1.0, 0.5, 0.0);
                }
                return vec4<f32>(colour * (0.5 + 0.5 * sunlight / max(dot(n, globals.sun.xyz), 1e-3)), 1.0);
            }
        }
    } else if (globals.meter.z > 0.0) {
        // (No ray: the ground faces away from the sun.)
        return vec4<f32>(0.1, 0.1, 0.1, 1.0);
    }
    // How the ground looks there (materials.wgsl), from where it is in the world: the ring's first chunk, and from there.
    let ring = u32(log2(at.w) + 0.5);
    let far = length(at.xyz);
    let base = globals.window[ring].xyz * i32(CHUNK * at.w);
    // What it is made of: the mesh's word, but for the land's own
    // ground, which is grass, rock, sand or snow by where it is.
    var material = u32(surface.w);
    let here = globals.eye_in_window[ring].xyz * at.w + at.xyz;
    // (With the eye in the water, all is that has no surface before it.)
    let sunk = GENERATED && (surface_at > 0.0) != (globals.dived.x > 0.0);
    if (material == LAND || material == FAR_LAND) {
        if (!GENERATED) {
            material = ground_kind(base, here, at.xz, far * globals.up.w);
        }
    }
    // (Of a piece of a cut tree, from where it was as the tree grew, and turned as it then was: its bark and its leaves go with it.)
    var look: Look;
    if (GENERATED && (material == LAND || material == FAR_LAND || material == ROCK || material == SAND)) {
        // (grounds.wgsl. A stone is of the rock round it.)
        let told = ground_told(base, here, at.xz, far * globals.up.w);
        // (4: of a pool.)
        // (Whatever the map says between its cells of 20 m, no soil holds on what is as steep as a wall.)
        var bare = max(told.x, smoothstep(0.52, 0.36, n.y) * (1.0 - smoothstep(0.55, 0.75, told.w)));
        if (bare > told.x) {
            // (But a fold in a sand sea is sand.)
            let c = covers_at(biome_place(base, here));
            bare = mix(bare, told.x, smoothstep(0.85, 0.98, c.b.z) * (1.0 - smoothstep(0.20, 0.30, c.of_rock)));
        }
        let flows = textureLoad(flow_seen, vec2<i32>(fc.xy), 0);
        let bed = select(select(0, 3, material == SAND), select(1 + i32(flows.w > 0.0 && flow_told(flows.w).y < 0.25 + 0.5 * vnoise(base * vec3<i32>(1, 0, 1), vec3<f32>(here.x, 0.0, here.z), 260)), 4, flows.z < 0.0), sunk);
        let found = ground_look(base, here, n, foot_of(at.xyz / far, far, n), far, told, rock_share(base, here, bare, far * globals.up.w), bed, material == ROCK, snow_at(at.xyz));
        material = found.material;
        look = Look(found.colour, found.normal, found.sun);
    } else if (frame >= 0) {
        let turn = globals.frames[frame].turn;
        look = look_of(material, globals.frames[frame].foot.xyz, as_grown(frame, at.xyz), n * turn, far, -at.xyz / far * turn, far * globals.up.w, axis, 0.0);
        look.normal = turn * look.normal;
    } else {
        look = look_of(material, base, here, n, far, -at.xyz / far, far * globals.up.w, axis, select(woods_share(far), 1.0, ring >= WOODS_FROM) * f32(!GENERATED));
    }
    // The sky's light: by the foliage over it.
    let here_whole = vec3<i32>(floor(here));
    let open = sky_light(at.xyz, base.xz + here_whole.xz, here.xz - vec2<f32>(here_whole.xz), cam_alt() + at.y);
    // What the weather has left on it (not on the land's own snow): the
    // snow that lies, hoar frost, rain. From Karst. The snow is a look
    // only: it whitens the ground and has no depth of its own.
    var colour = look.colour;
    var relief = look.normal;
    var wet = 0.0;
    if (material != SNOW && !sunk) {
        let local = globals.eye_in_window[ring].xyz * at.w + at.xyz;
        let above = cam_alt() + at.y;
        // (Where the patches of snow and frost are laid: on a piece of a cut tree, from where it grew.)
        var laid_base = base;
        var laid = local;
        if (frame >= 0) {
            laid_base = globals.frames[frame].foot.xyz;
            laid = as_grown(frame, at.xyz);
        }
        // What is over it (cover.wgsl): asked only where snow lies or
        // the ground is wet. Foliage is its own cover.
        var over = vec2<f32>(0.0);
        // (In a generated world it is one of the grounds: `ground_look`.)
        let fallen = select(snow_depth(above), 0.0, GENERATED);   // cm at this height, in the open
        if ((fallen > 0.0 || globals.wx[1].y > 0.0) && !is_foliage(material)) {
            let whole = vec3<i32>(floor(local));
            over = sheltered(at.xyz, base.xz + whole.xz, local.xz - vec2<f32>(whole.xz), above, n, at.w * MESH_WIDER);
        }
        var snowy = 0.0;
        // Under foliage as little as a fifth of it.
        let depth = fallen * (1.0 - 0.8 * over.y);
        if (depth > 0.0) {
            // Snow settles on what faces up. How much has to fall before
            // a spot is white differs from spot to spot: first a dusting
            // in patches, then all of it; last on steep faces. The edge
            // of a patch is crisp.
            let need = 0.4 + 2.6 * vnoise(laid_base, laid, 43) + 1.4 * vnoise(laid_base, laid, 9) + (1.0 - n.y) * 14.0;
            // None under a roof: thinning out over the width the map
            // tells its edge by. (As less depth, the edge was as crisp as
            // a patch's, and followed the map's columns.)
            snowy = smoothstep(need, need + 0.8, depth) * smoothstep(0.30, 0.75, n.y) * (1.0 - over.x);
        }
        // Autumn: the fallen leaves. From Karst, whole (it has more to say
        // of each choice here). Thick under the broadleaf crowns, a
        // scattering in the open; on the grass, the rock and the sand,
        // where they are not too steep.
        let fall = leaf_fall(globals.clock.y);
        // (A generated world has no trees yet: leaves lay on its dunes.)
        // (Not where the snow hides them all: on snow they were 1.1 ms of the light pass for nothing.)
        if (!GENERATED && fall > 0.0 && snowy < 1.0 && n.y > 0.45 && (material == GRASS || material == ROCK || material == SAND)) {
            // They do not lie evenly: the wind heaps them in drifts and
            // clumps, they slide off what slopes, and blow off stone.
            // (Evenly, a boulder under a crown was dotted all over with
            // leaves of one size at one spacing.)
            let heap = clamp(0.5 + 1.1 * (vnoise(base, local, 55) - 0.5) + 0.7 * (vnoise(base, local, 17) - 0.5), 0.0, 1.0);
            let lie = mix(0.25, 1.0, heap) * smoothstep(0.45, 0.85, n.y) * select(1.0, 0.85, material == ROCK);
            // How far under the crowns: from the map of them (crowns.wgsl),
            // read between its columns, which come round (the place in
            // it is taken in whole numbers first). Toward the map's edge
            // it counts for less and less: no line where it ends.
            let where_cm = base.xz + vec2<i32>(floor(local.xz));
            let in_map = (vec2<f32>(where_cm & vec2<i32>(CROWNS_N * CROWNS_COL - 1)) + fract(local.xz)) / f32(CROWNS_N * CROWNS_COL);
            let out = max(abs(at.x), abs(at.z)) / (0.5 * f32(CROWNS_N * CROWNS_COL));
            let over = textureSampleLevel(crowns, detail_sampler, in_map, 0.0);
            let under = over.r * (1.0 - smoothstep(0.7, 0.92, out));
            let density = fall * mix(0.08, 0.95, under) * lie;
            // How much of the ground two layers of leaves that thick hide.
            let hidden = 1.0 - (1.0 - density * 0.62) * (1.0 - density * 0.62);
            let pixel = far * globals.up.w;
            let near = 1.0 - smoothstep(1.2, 3.5, pixel);
            // Far off, where single leaves are not drawn, the layer is a
            // colour of its own as far as it hides the ground. Up close,
            // between the leaves drawn, it is the ground as it is. (With
            // that colour there too, it painted over the ground's grain
            // where they lay thick and not where they lay thin: smooth
            // patches and grainy ones.)
            colour = mix(colour, leaf_carpet_mean(over.gba), hidden * (1.0 - near));
            if (near > 0.0) {
                let whole = vec3<i32>(floor(local));
                let leaf = leaf_carpet(base.xz + whole.xz, local.xz - vec2<f32>(whole.xz), density, pixel, over.gba);
                let on_leaf = leaf.w * near;
                colour = mix(colour, leaf.rgb, on_leaf);
                // A leaf lying on the ground has not the ground's relief
                // nor its grain; between the leaves the ground keeps its
                // own, untouched. And it has its own lean and curl (see
                // `leaf_tilt`).
                relief = normalize(mix(relief, n, 0.9 * on_leaf));
                relief = normalize(relief + vec3<f32>(leaf_tilt.x, 0.0, leaf_tilt.y) * on_leaf);
            }
        }
        let cold = globals.wx[1].x - LAPSE * above;
        // Hoar frost in the cold, where no snow lies: a pale bloom on what faces up.
        if (cold < -0.5 && snowy < 1.0 && !GENERATED) {
            let frost = (1.0 - smoothstep(-5.0, -0.5, cold)) * (1.0 - snowy) * smoothstep(0.1, 0.7, n.y) * (0.35 + 0.65 * vnoise(laid_base, laid, 21));
            colour = mix(colour, vec3<f32>(0.78, 0.84, 0.90), frost * 0.42);
        }
        // (A little blue in the hollows of the snow's surface, so that it is not one flat white.)
        if (snowy > 0.0) {
            colour = mix(colour, vec3<f32>(0.90, 0.93, 0.98) * (0.93 + 0.07 * vnoise(laid_base, laid, 60)), snowy);
        }
        relief = normalize(mix(relief, n, snowy * 0.8));
        // Rain: wet things are darker, and shine (below). Where the rain
        // gets to: not under a roof, and under foliage by how much of it
        // is overhead. (Foliage itself is wet all through.)
        let rained = (1.0 - over.x) * (1.0 - over.y);
        wet = globals.wx[1].y * smoothstep(-1.0, 1.0, cold) * (1.0 - snowy) * rained;
        colour *= 1.0 - 0.38 * wet;
    }
    // (The ray was sent, or not, by the way the mesh faces; the light it brings falls on the finer relief. A mass's
    // leaves face every way, and it was sent for it whichever way it faces.)
    sunlight *= select(max(dot(relief, globals.sun.xyz), 0.0) / max(dot(n, globals.sun.xyz), 1e-3), 1.0, mass) * look.sun;
    // (The clouds' shadows move over the ground.)
    if (sunlight > 0.0) {
        sunlight *= cloud_shadow(at.xz, cam_alt() + at.y);
    }
    let rd = at.xyz / far;
    if (sunk) {
        // Seen through water, and lit through it: the surface itself is drawn over it (water.wgsl).
        let mud = mud_at(base, here);
        let deep = max(select(rd.y * surface_at, globals.dived.x, globals.dived.x > 0.0) - at.y, 0.0);
        sunlight *= mix(1.0, 0.85 + 0.65 * caustics(base, here), exp(-deep / 250.0) * (1.0 - smoothstep(0.1, 0.5, mud)) * (1.0 - smoothstep(1500.0, 5000.0, far)));
        let bed = lit_by(colour, sunlight, open * sky_on(n, relief)) * exp(-(far - surface_at + 0.6 * deep) * takes_at(base, here, mud, textureLoad(flow_seen, vec2<i32>(fc.xy), 0)));
        return vec4<f32>(shown(exposure() * bed), 1.0);
    }
    // (And the sky lights a leaf card from either side as well: the side that faces up.)
    let turned = select(1.0, sign(n.y), axis != 0u && is_foliage(material));
    // Wet ground shines: the sky in it where it is seen at a low angle,
    // and the sun's glint. From Karst, less its traced mirror image. (Not
    // a mass of leaves, which looked like plastic there.) Grass a third
    // as much as rock, sand or bark: blades do not make a mirror, and
    // with the whole of it a soaked meadow was a pale grey film. The
    // sky is mirrored in the surface with a quarter of its relief, the
    // sun's glint with half: with all of it the film was streaked along
    // every ridge of the ground's grain, and every grain glinted alone.
    var shine = vec3<f32>(0.0);
    if (GENERATED && film > 0.004) {
        // Water that stands on a marsh mirrors the sky, more the lower one looks over it.
        let low = pow(1.0 - clamp(-rd.y, 0.0, 1.0), 5.0);
        let up = normalize(vec3<f32>(rd.x, max(-rd.y, 0.02), rd.z) + 0.03 * vec3<f32>(relief.x, 0.0, relief.z));
        shine = film * (0.03 + 0.97 * low) * (plain_sky(up, false) + sun_color() * sunlight * 2.5 * pow(max(dot(up, globals.sun.xyz), 0.0), 500.0));
    } else if (GENERATED && glassy > 0.01 && wet == 0.0) {
        // The skin of lava glistens a little: no mirror, and nothing far off, where its ropes are not seen one by one.
        shine = sun_color() * sunlight * 0.35 * glassy * min(sun_glint(normalize(n + relief), -rd, globals.sun.xyz, 0.42), 1.0) * (1.0 - smoothstep(4000.0, 20000.0, far));
    } else if (wet > 0.0 && !is_foliage(material)) {
        let much = select(1.0, 0.35, material == GRASS);
        let rough = mix(DRY_ROUGH, WET_ROUGH, 0.75 * wet * much);
        let level = normalize(3.0 * n + relief);
        let low = pow(1.0 - max(dot(level, -rd), 0.0), 5.0);
        var mirrored = reflect(rd, level);
        mirrored = normalize(vec3<f32>(mirrored.x, max(mirrored.y, 0.02), mirrored.z));
        shine = plain_sky(mirrored, false) * (0.04 + 0.96 * low) * ((1.0 - rough) * (1.0 - rough) - (1.0 - DRY_ROUGH) * (1.0 - DRY_ROUGH)) * open;
        let facing = normalize(n + relief);
        let reaching = sunlight / max(dot(relief, globals.sun.xyz), 1e-3);
        shine += sun_color() * reaching * max(sun_glint(facing, -rd, globals.sun.xyz, rough) - sun_glint(facing, -rd, globals.sun.xyz, DRY_ROUGH), 0.0);
    }
    return vec4<f32>(struck(shown(exposure() * under_clouds(fogged(lit_by(colour, sunlight, open * select(sky_on(n * turned, relief * turned), MASS_SKY, mass)) + shine + lava_light(at.xyz, relief, colour), rd, far), rd, far, fc.xy)), rd, far), 1.0);
}
