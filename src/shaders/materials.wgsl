// What the land looks like finer than its cells: the colour of each ground
// from where it is in the world, small relief that tilts the normal, and
// detail read from three small textures (detail.rs). From Karst's
// materials.wgsl and composite.wgsl. Nothing here is traced or stored: it
// is worked out for the pixel from the place the mesh pass drew.
// (octree.wgsl comes before this file, light.wgsl after.)
//
// A place is given as `base`, whole cm in the world, and `local`, cm from
// there: the two together are exact however far from the world's origin.
//
// Not yet of Karst's: the seasons, the blades of grass, the flowers, the
// wet shore, the sun's highlight (and with it how polished a ground is).

@group(1) @binding(2) var rock_detail: texture_3d<f32>;
@group(1) @binding(3) var grain_detail: texture_3d<f32>;
@group(1) @binding(4) var detail_sampler: sampler;
@group(1) @binding(7) var fibre_detail: texture_3d<f32>;

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn pmod(a: i32, m: i32) -> i32 {
    return ((a % m) + m) % m;
}

fn hash_cell(c: vec3<i32>) -> u32 {
    return pcg(bitcast<u32>(c.x) ^ pcg(bitcast<u32>(c.y) ^ pcg(bitcast<u32>(c.z))));
}

// Smooth noise, 0 to 1, with features `scale` cm wide along each axis:
// stretched where they differ (beds of rock, streaks down a cliff).
fn vnoise3(base: vec3<i32>, local: vec3<f32>, scale: vec3<i32>) -> f32 {
    // The whole features in `base` and what is left over, 0 to scale - 1.
    // (The division rounds toward zero; below zero that is one feature too many.)
    let toward_zero = base / scale;
    let below = base - toward_zero * scale < vec3<i32>(0);
    let whole = toward_zero - vec3<i32>(below);
    let rest = base - whole * scale;
    let q = (vec3<f32>(rest) + local) / vec3<f32>(scale);
    let fl = floor(q);
    let f = q - fl;
    let u = f * f * (3.0 - 2.0 * f);
    let c = whole + vec3<i32>(fl);
    var acc = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let d = vec3<i32>(i32(k & 1u), i32((k >> 1u) & 1u), i32((k >> 2u) & 1u));
        let w = mix(vec3<f32>(1.0) - u, u, vec3<f32>(d));
        acc += w.x * w.y * w.z * f32(hash_cell(c + d) & 1023u) / 1023.0;
    }
    return acc;
}

fn vnoise(base: vec3<i32>, local: vec3<f32>, scale: i32) -> f32 {
    return vnoise3(base, local, vec3<i32>(scale));
}

const BED_CM: i32 = 14;
const LIMESTONE: vec3<f32> = vec3<f32>(0.47, 0.455, 0.42);

// The fine look of a limestone face. `n`: the face's normal; `fade`: 1
// close up, 0 far.
fn limestone(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, fade: f32) -> vec3<f32> {
    // Height through the beds, cm: they dip, and they are not quite flat.
    let lf = local.y + local.x / 8.0 + local.z / 16.0 + (vnoise(base, local, 180) - 0.5) * 9.0 + 64.0;
    let ti = base.y + (base.x >> 3u) + (base.z >> 4u) + 1000000 - 64 + i32(floor(lf));
    let bed = ti / BED_CM;
    let h = pcg(bitcast<u32>(bed));
    let up = (f32(ti - bed * BED_CM) + fract(lf)) / f32(BED_CM);         // 0 at the bed's foot, 1 at its top
    var c = LIMESTONE * (0.80 + 0.28 * f32(h & 255u) / 255.0);
    // Some beds are of a warmer, creamier stone, some of a bluer grey.
    c *= mix(vec3<f32>(0.96, 0.98, 1.04), vec3<f32>(1.06, 1.0, 0.90), f32((h >> 8u) & 255u) / 255.0);
    // Within a bed the stone is a touch darker toward its foot.
    c *= 0.93 + 0.10 * up;
    let steep = 1.0 - smoothstep(0.55, 0.9, abs(n.y));
    // The parting between two beds: a thin dark line, stronger between
    // some beds than others, and only where the face cuts across the beds.
    let hn = pcg(bitcast<u32>(bed + 1));
    let part = max((1.0 - smoothstep(0.0, 0.07, up)) * f32((h >> 16u) & 255u), (1.0 - smoothstep(0.0, 0.05, 1.0 - up)) * f32((hn >> 16u) & 255u)) / 255.0;
    c *= 1.0 - 0.55 * part * part * steep * fade;
    // Joints: here and there a bed is split by a crack straight across it
    // (not every bed, and none of them ruler-straight).
    let run = f32(pmod(base.x, 4096)) + local.x + 0.6 * (f32(pmod(base.z, 4096)) + local.z) + (vnoise(base, local, 45) - 0.5) * 22.0;
    let jw = 160.0 + 300.0 * f32((h >> 4u) & 255u) / 255.0;
    let ju = fract(run / jw + f32((h >> 12u) & 255u) / 255.0);
    c *= 1.0 - 0.5 * (1.0 - smoothstep(0.0, 0.9 / jw, min(ju, 1.0 - ju))) * steep * fade * f32(((h >> 20u) & 3u) == 0u);
    // Rain runs down a cliff and leaves grey streaks.
    let streak = vnoise3(base, local, vec3<i32>(22, 320, 22));
    c *= 1.0 - 0.22 * smoothstep(0.5, 0.8, streak) * steep;
    return c;
}

// The colour of ground `m` at a place `far` cm from the eye, facing `n`.
fn ground_colour(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32) -> vec3<f32> {
    var c = albedo(m);
    // Fine grain fades out with distance so far land doesn't shimmer.
    let fade = clamp(1.0 - far / 3000.0, 0.0, 1.0);
    let fine = vnoise(base, local, 8) - 0.5;
    let mid = vnoise(base, local, 64) - 0.5;
    let big = vnoise(base, local, 512) - 0.5;
    if (m == 1u) {
        // Grass: drift between a lush and a dry green.
        c = mix(c, season_grass(vec3<f32>(0.27, 0.32, 0.07)), clamp(0.15 + big * 2.2 + mid * 0.8, 0.0, 1.0) * 0.55);
    } else if (m == 3u) {
        // Limestone: beds, partings and joints.
        c = limestone(base, local, n, clamp(1.5 - far / 4000.0, 0.0, 1.0));
        // Lichen in broad patches.
        c = mix(c, c * vec3<f32>(0.84, 0.90, 0.70), smoothstep(0.1, 0.5, big * 2.0 + mid));
        // Moss on the tops and ledges, in patches: soft green cushions.
        // (Cushions have an edge: a narrow step, broken up by a fine noise
        // up close. As a wide, smooth fade the moss was a green haze on the
        // stone, out of focus beside the stone's own sharp detail.)
        let near = clamp(1.5 - far / 1500.0, 0.0, 1.0);
        let cushion = big + 0.6 * mid + ((vnoise(base, local, 6) - 0.5) * 0.10 + (vnoise(base, local, 2) - 0.5) * 0.05) * near;
        let moss = smoothstep(0.45, 0.85, n.y) * smoothstep(mix(0.08, 0.17, near), mix(0.30, 0.21, near), cushion) * clamp(1.5 - far / 20000.0, 0.0, 1.0);
        // (Tufted: lighter and darker by the same fine noise.)
        c = mix(c, vec3<f32>(0.17, 0.25, 0.06) * (0.8 + 0.4 * vnoise(base, local, 3)), moss * 0.8);
        // (Its beds carry the tone: little of the general mottling on top.)
        return c * (1.0 + fine * 0.18 * fade + mid * 0.10 + big * 0.10);
    }
    return c * (1.0 + fine * 0.45 * fade + mid * 0.30 + big * 0.20);
}

// The relief goes as a pixel comes to cover its lumps: from where a
// pixel is RELIEF_FROM of a lump wide (along the surface) to where it is
// RELIEF_GONE of it, each size of lump by itself. A pixel that covers a
// lump takes its slope at one point of it, another at the camera's least
// move, and the sun makes that a light pixel or a dark one: the grass
// some metres off shimmered while one walked. How far the picture is, on
// average, from one made with four times the pixels, in the three bands
// of the start view where it was worst: 1.6, 1.3, 1.6 levels against
// 6.0, 6.4, 5.1; with no relief at all 1.3, 1.1, 0.8. (Fading from 0.5
// to 1.5: 1.8, 2.5, 3.1. From 0.25 to 0.75: 1.5, 1.2, 1.0, and more of
// the relief gone.)
// How strong the grass's finest relief is, against its fine one (1). It
// shows within a couple of metres only, and fades like the others. Under
// a turn of half a pixel the ground at one's feet is 0.4 to 0.7 levels
// from steady with it, against 0.3 to 0.5 without. (At 1.2 it was grit.)
const FINEST: f32 = 0.7;
const RELIEF_FROM: f32 = 0.35;
const RELIEF_GONE: f32 = 1.0;

// Small relief for the light: tilts the normal by the slope of a noise, so
// that flat triangles catch the light like rough ground.
// `wide`: how much of the surface a pixel covers there, cm.
fn bumped(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, wide: f32) -> vec3<f32> {
    var k = 0.0;
    var scale = 16;
    switch m {
        case 1u: { k = 0.65; scale = 4; }    // grass
        case 5u: { k = 0.5; }                // sand
        case 3u: { k = 0.5; }                // rock
        case 6u: { k = 0.25; scale = 8; }    // snow
        default: {}
    }
    k *= clamp(1.0 - far / 4000.0, 0.0, 1.0);
    var g = vec3<f32>(0.0);
    // Rock gets creased relief (sharp ridges and cracks); everything else
    // rounded. (Limestone's relief runs along its beds: wide and low.)
    let creased = m == 3u;
    let stretch = select(vec3<f32>(1.0), vec3<f32>(3.0, 0.625, 3.0), creased);
    if (k > 0.0) {
        // Two sizes of relief: fine grain and broader lumps. And on grass
        // a third, a quarter of the fine one's size (1 cm): the ground
        // at one's feet, where a pixel is a few millimetres wide.
        let first = select(0, -1, m == 1u);
        for (var o = first; o < 2; o++) {
            let size = f32(scale << u32((o - first) * 2) >> u32(-first * 2));
            let keep = 1.0 - smoothstep(RELIEF_FROM * size, RELIEF_GONE * size, wide);
            if (keep <= 0.0) {
                continue;
            }
            let sc3 = vec3<i32>(vec3<f32>(size) * stretch);
            let e3 = vec3<f32>(sc3) * 0.35;
            var v = vec4<f32>(
                vnoise3(base, local, sc3),
                vnoise3(base, local + vec3<f32>(e3.x, 0.0, 0.0), sc3),
                vnoise3(base, local + vec3<f32>(0.0, e3.y, 0.0), sc3),
                vnoise3(base, local + vec3<f32>(0.0, 0.0, e3.z), sc3));
            if (creased) {
                v = vec4<f32>(1.0) - abs(v * 2.0 - 1.0);
            }
            // Each size of relief goes as a pixel comes to cover one of
            // its lumps (`keep`): see RELIEF_FROM.
            var strength = select(1.0, 0.7, o == 1);
            if (o < 0) {
                strength = FINEST;
            }
            g += (v.yzw - vec3<f32>(v.x)) / stretch * (3.0 * k * strength) * keep;
        }
    }
    // Only the part of the slope that lies in the surface tilts the normal.
    return normalize(n - (g - n * dot(g, n)));
}

// Detail finer than the cells: which of the two textures a ground reads
// (rock: lumps, creases and pits; grain: crumbs and grit), how often it
// repeats along each axis, and what the height it gives does to the
// surface. A surface far away reads a version blurred beforehand, chosen
// from the size of a pixel there, so that detail melts away with distance
// instead of shimmering.
struct Recipe {
    tex: u32,              // 0 none, 1 rock, 2 grain
    tiles: vec3<i32>,      // cm per repeat along x, y, z
    wide: i32,             // a second, larger reading of the same texture: hides the repetition
    relief: f32,           // how strongly the slope tilts the normal
    tone: f32,             // how much the height lightens and darkens the colour
    pit: f32,              // extra darkening of the lowest spots (cracks, gaps)
}

fn recipe(m: u32) -> Recipe {
    switch m {
        // Limestone: the lumps and creases are read four times as wide as
        // tall, so that the relief runs along the beds.
        case 3u: { return Recipe(1u, vec3<i32>(72, 18, 72), 224, 1.7, 0.55, 0.40); }
        case 5u: { return Recipe(2u, vec3<i32>(14), 126, 0.7, 0.22, 0.10); }    // sand
        case 6u: { return Recipe(2u, vec3<i32>(20), 160, 0.5, 0.08, 0.0); }     // snow
        default: { return Recipe(0u, vec3<i32>(32), 0, 0.0, 0.0, 0.0); }
    }
}

fn detail_read(tex: u32, uvw: vec3<f32>, level: f32) -> vec4<f32> {
    if (tex == 1u) {
        return textureSampleLevel(rock_detail, detail_sampler, uvw, level);
    }
    return textureSampleLevel(grain_detail, detail_sampler, uvw, level);
}

// The slope (xyz) and the height (w: 0 to 1, 0.5 on average) of a ground's
// detail at a place where a pixel is `pixel` cm wide.
fn surface_detail(r: Recipe, base: vec3<i32>, local: vec3<f32>, pixel: f32) -> vec4<f32> {
    // Whole repeats are dropped from the exact part, so that the texture
    // stays sharp however far the place is from the world's origin.
    let tiles = vec3<f32>(r.tiles);
    let finest = min(tiles.x, min(tiles.y, tiles.z));
    let level = log2(max(pixel * 128.0 / finest, 1e-3));
    let fine = detail_read(r.tex, (vec3<f32>(base % r.tiles) + local) / tiles, max(level, 0.0));
    let wuv = (vec3<f32>(base % r.wide) + local) / f32(r.wide) + vec3<f32>(0.37, 0.11, 0.73);
    let wide = detail_read(r.tex, wuv.zxy, max(level - log2(f32(r.wide) / finest), 0.0));
    return vec4<f32>((fine.rgb - 0.5) * (finest / tiles) + (wide.rgb - 0.5).yzx * 0.8, 0.5 + (fine.a - 0.47) * 0.6 + (wide.a - 0.47) * 0.6);
}

// A tree's bark: Karst's oak (streaks of colour, and ridges and furrows
// from the fibre texture, 34 cm a repeat across and 272 along), and a
// second, finer reading of the same texture for the cracks a cell of
// 1 cm leaves room for. Karst's furrows ran up, whatever the limb: here
// they run the way the part of the tree does, which its wood keeps in
// each cell (trees.rs). `axis`: that byte, 0 where there is none (then
// they run up).
//
// The pattern is laid from the place in the world, turned to the part's
// way. A turned place is not exact far from the world's origin, so the
// world is taken in cubes of BARK_WRAP cm: where a tree crosses a side of
// one, its bark has a seam, as it has where one part ends and the next
// begins.
const BARK_WRAP: i32 = 4096;
const BARK_TILES: vec3<f32> = vec3<f32>(34.0, 272.0, 34.0);
const BARK_FINE: vec3<f32> = vec3<f32>(9.0, 54.0, 9.0);
// The finer reading is there only from close: whole where a pixel is
// CRACKS_FROM cm wide on the bark, gone where it is CRACKS_GONE (at
// 1280 x 720, some 1.5 m and 3 m off). Its ridges are half a centimetre
// across: left to the texture's coarser levels they went out between
// 3 m and 5 m, where a pixel comes to cover one, and took the bark's
// dark dashes with them. A trunk walked up to changed its bark on the
// way. It now keeps the coarse reading's furrows alone from far to 3 m,
// and the cracks come in over them from there.
const CRACKS_FROM: f32 = 0.15;
const CRACKS_GONE: f32 = 0.3;

fn bark(axis: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, wide: f32, look: Look) -> Look {
    // The way the part runs (the byte back to a direction), and two ways across it.
    var along = vec3<f32>(0.0, 1.0, 0.0);
    if (axis != 0u) {
        let uv = vec2<f32>(f32((axis - 1u) % 16u), f32(axis / 16u)) / AXIS_STEPS * 2.0 - 1.0;
        let xz = vec2<f32>(uv.x + uv.y, uv.x - uv.y) * 0.5;
        along = normalize(vec3<f32>(xz.x, max(1.0 - abs(xz.x) - abs(xz.y), 0.0), xz.y));
    }
    let side = normalize(cross(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(along.y) < 0.9), along));
    let turned = mat3x3<f32>(side, along, cross(along, side));
    // (The place in its cube of the world, whatever `base` is: each ring
    // gives its own, and by `base` alone two rings whose windows began in
    // two cubes laid the pattern at two places. The bark changed where a
    // trunk passed from one ring to the next, and all at once on a whole
    // ring when its window moved into another cube as one walked.)
    let whole = vec3<f32>(base % vec3<i32>(BARK_WRAP)) + local;
    let at = (whole - floor(whole / f32(BARK_WRAP)) * f32(BARK_WRAP)) * turned;
    var out = look;
    // Streaks of colour, 4 cm across and 33 along. (Gone where a pixel covers one: see RELIEF_FROM.)
    let streak = vnoise3(vec3<i32>(0), at, vec3<i32>(4, 33, 4)) - 0.5;
    out.colour *= 1.0 + 0.5 * streak * (1.0 - smoothstep(RELIEF_FROM * 4.0, RELIEF_GONE * 4.0, wide));
    // Ridges and furrows, and the finer cracks.
    let coarse = textureSampleLevel(fibre_detail, detail_sampler, at / BARK_TILES, max(log2(max(wide * 128.0 / BARK_TILES.x, 1e-3)), 0.0));
    let fine = textureSampleLevel(fibre_detail, detail_sampler, at.zyx / BARK_FINE + vec3<f32>(0.37, 0.11, 0.73), max(log2(max(wide * 128.0 / BARK_FINE.x, 1e-3)), 0.0));
    let cracks = 1.0 - smoothstep(CRACKS_FROM, CRACKS_GONE, wide);
    let slope = turned * ((coarse.rgb - 0.5) * (BARK_TILES.x / BARK_TILES) + (fine.rgb - 0.5).zyx * (BARK_FINE.x / BARK_FINE) * 0.6 * cracks);
    // (The furrows of the coarse reading go as low as Karst's did, and dark: the fine one only roughens them.)
    let height = 0.5 + (coarse.a - 0.47) + (fine.a - 0.47) * 0.35 * cracks;
    out.normal = normalize(out.normal - (slope - n * dot(slope, n)) * 3.6);
    out.colour *= (0.6 + 0.8 * height) * mix(0.4, 1.0, smoothstep(0.12, 0.38, height));
    return out;
}

// What ground `m` shows at a place: its colour, and the normal the light
// is to take it by.
struct Look {
    colour: vec3<f32>,
    normal: vec3<f32>,
};

// `eye`: toward the eye; `pixel`: a pixel's width there, cm.
// `axis`: the way the wood runs, if it is a tree's (see `bark`).
fn look_of(m: u32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, far: f32, eye: vec3<f32>, pixel: f32, axis: u32) -> Look {
    // (A surface seen at a slant: its pixels are longer.)
    let wide = pixel / sqrt(max(dot(n, eye), 0.08));
    var look = Look(ground_colour(m, base, local, n, far), bumped(m, base, local, n, far, wide));
    if (m == 13u && far < 6000.0) {
        return bark(axis, base, local, n, wide, look);
    }
    if (m == 14u || m == 15u) {
        if (axis != 0u) {
            // A leaf card (mesh.wgsl: its own number is where wood has its way): no two sprays the same green, and in autumn each turns in its own time.
            let own = f32(axis) / 255.0;
            look.colour *= 0.85 + 0.45 * own;
            if (m == 14u) {
                look.colour *= season_leaf(LEAF, own) / max(season_leaf(LEAF, 0.5), vec3<f32>(1e-4));
            }
            look.normal = n;
        } else {
            // The mass that stands for them from far: no finer relief than its own lean, and the sprays' mean tint.
            look.colour *= 1.07;
            look.normal = n;
        }
    }
    let r = recipe(m);
    if (r.tex != 0u && far < 6000.0) {
        // The low spots are darker, the high spots lighter, and the slope
        // of the detail tilts the normal so that the sun picks out every
        // grain. (A surface seen at a slant: its pixels are longer.)
        let d = surface_detail(r, base, local, pixel / sqrt(max(dot(n, eye), 0.08)));
        look.normal = normalize(look.normal - (d.xyz - n * dot(d.xyz, n)) * r.relief);
        look.colour *= (1.0 - r.tone * 0.5 + r.tone * d.w) * mix(1.0 - r.pit, 1.0, smoothstep(0.12, 0.38, d.w));
    }
    return look;
}

