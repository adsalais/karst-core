// The sky as it is seen: the plain sky (air.wgsl) with the sun's disc,
// the moon, the stars, the Milky Way and the shooting stars over it, and
// the weather's clouds, their shadows and the sun's rays in the haze.
// From Karst. (materials.wgsl comes before this file.)

// The noise Karst's clouds are carved from (cloud_noise.rs): here the Milky
// Way's mottling and the moon's face are made of it.
@group(1) @binding(6) var cloud_tex: texture_3d<f32>;

const PI: f32 = 3.14159265;

// Stars, the Milky Way, the moon and shooting stars. Where they are is
// worked out in sky.rs (see there); `globals.sky[0]..2` are the sky's own axes
// as world directions, so `to_sky` turns a view direction into a place
// among the stars, which goes round with the hour and the season.

fn to_sky(d: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(d, globals.sky[0].xyz), dot(d, globals.sky[1].xyz), dot(d, globals.sky[2].xyz));
}

// The angle one pixel covers.
fn pixel_angle() -> f32 {
    return globals.up.w;
}

// How much Milky Way there is toward `c` (a place among the stars): a band
// right round the sky, widest and brightest toward its heart, with dark
// rifts of dust along its middle. x: its light, y: how near its heart (for
// the colour), z: the band without the mottling (for the stars' numbers).
const GALAXY_POLE: vec3<f32> = vec3<f32>(-0.42, 0.52, 0.744);
const GALAXY_HEART: vec3<f32> = vec3<f32>(0.33, -0.676, 0.659);
fn milky_way(c: vec3<f32>) -> vec3<f32> {
    let off = dot(c, GALAXY_POLE);                 // sine of the height above the band
    let heart = dot(c, GALAXY_HEART);
    let near = smoothstep(-0.2, 1.0, heart);
    let wide = 0.10 + 0.10 * near * near;
    let band = exp(-off * off / (wide * wide)) * (0.30 + 0.70 * near) + 0.9 * exp(-(1.0 - heart) * 9.0) * exp(-off * off / 0.06);
    if (band < 0.004) {
        return vec3<f32>(0.0, near, 0.0);
    }
    // Mottled like cloud, in two sizes, and riven by dust near the middle.
    let n1 = textureSampleLevel(cloud_tex, detail_sampler, c * 0.9 + vec3<f32>(0.37, 0.11, 0.73), 0.0);
    let n2 = textureSampleLevel(cloud_tex, detail_sampler, c.zxy * 2.9 + vec3<f32>(0.5, 0.2, 0.9), 0.0);
    let mottle = 0.35 + 0.95 * n1.a + 0.5 * (n2.a - 0.5);
    let lane = smoothstep(0.45, 0.75, 0.6 * n1.g + 0.4 * n2.g + 0.25 * near) * exp(-off * off / (0.45 * wide * wide));
    return vec3<f32>(band * max(mottle, 0.0) * (1.0 - 0.8 * lane), near, band);
}

// The stars of one layer round `c`: the sky is cut into squares (the six
// faces of a cube, `n` squares along each edge, evened out so that they
// are much of a size), and a square holds one star or none, at a place of
// its own. A star is a round spot with a soft edge, a pixel or two
// across: the brighter, the bigger. `many`: the share of squares with a
// star; `bright`: how bright the layer's brightest are.
// A star is never less than 1.7 pixels across, and soft: a point smaller
// than a pixel would come and go as the anti-aliasing shifts the picture.
// Measured on a moonless night, camera still: the picture changes from
// frame to frame by 2.9 of 255 with the stars and 3.0 without (that much is
// the grain of any dark picture); the largest change is 12.5, where the
// square stars this replaces had 53.
fn star_layer(c: vec3<f32>, n: f32, seed: u32, many: f32, bright: f32, px: f32) -> vec3<f32> {
    let a = abs(c);
    var face = 0u;
    var uv = c.yz / a.x;
    var sgn = sign(c.x);
    if (a.y >= a.x && a.y >= a.z) {
        face = 1u;
        uv = c.zx / a.y;
        sgn = sign(c.y);
    } else if (a.z >= a.x && a.z >= a.y) {
        face = 2u;
        uv = c.xy / a.z;
        sgn = sign(c.z);
    }
    let g = (atan(uv) * (2.0 / PI) + 0.5) * n;
    let cell = floor(g);
    let h = pcg(u32(cell.x) + u32(n) * u32(cell.y) + (face * 2u + u32(sgn > 0.0)) * 65537u + seed * 7919u);
    if (f32(h & 1023u) / 1023.0 >= many) {
        return vec3<f32>(0.0);
    }
    let h2 = pcg(h);
    let at = cell + 0.2 + 0.6 * vec2<f32>(f32(h2 & 1023u), f32((h2 >> 10u) & 1023u)) / 1023.0;
    let st = tan((at / n - 0.5) * (PI / 2.0));
    var dir = vec3<f32>(sgn, st.x * 1.0, st.y);
    if (face == 1u) {
        dir = vec3<f32>(st.y, sgn, st.x);
    } else if (face == 2u) {
        dir = vec3<f32>(st.x, st.y, sgn);
    }
    dir = normalize(dir);
    // Few are bright, most are faint.
    let m = f32((h2 >> 20u) & 1023u) / 1023.0;
    let mag = m * m * m * m * m * m;
    let r = px * (0.85 + 0.9 * mag);
    let off = c - dir;
    let spot = exp(-dot(off, off) / (r * r) * 1.6);
    if (spot < 0.01) {
        return vec3<f32>(0.0);
    }
    // Their colours: most white, the hot ones blue-white, a few yellow, orange or red.
    let t = f32((h >> 12u) & 1023u) / 1023.0;
    var tint = mix(vec3<f32>(0.70, 0.80, 1.0), vec3<f32>(1.0, 0.97, 0.92), smoothstep(0.0, 0.45, t));
    tint = mix(tint, vec3<f32>(1.0, 0.82, 0.55), smoothstep(0.6, 0.85, t));
    tint = mix(tint, vec3<f32>(1.0, 0.55, 0.38), smoothstep(0.9, 1.0, t));
    return tint * spot * bright * (0.10 + 0.90 * mag);
}

// A shooting star, or none: light toward `c` (a place among the stars).
// Time is cut into two-second slots; a slot has a meteor or, nearly
// always, none. One in the open is about one in three minutes over the
// whole sky; on the best night of a shower, one in eight seconds, all
// streaming away from the same point of the sky (the shower's radiant).
// Each has its size: most are faint and short, one in some dozens is
// long, broad and bright, with a flare at its end.
const METEOR_SLOT: f32 = 2.0;
fn meteors(c: vec3<f32>, px: f32) -> vec3<f32> {
    let time = globals.clock.x;
    let shower = globals.sky[1].w;
    let chance = METEOR_SLOT / 180.0 + shower * METEOR_SLOT / 8.0;
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 2; k++) {
        let slot = floor(time / METEOR_SLOT) - f32(k);
        if (slot < 0.0) {
            continue;
        }
        let h = pcg(u32(slot) * 2654435761u + 77u);
        let u = f32(h >> 8u) / 16777216.0;
        if (u >= chance) {
            continue;
        }
        let h2 = pcg(h);
        let h3 = pcg(h2);
        let r = vec3<f32>(f32(h2 & 1023u), f32((h2 >> 10u) & 1023u), f32((h2 >> 20u) & 1023u)) / 1023.0;
        let q = vec3<f32>(f32(h3 & 1023u), f32((h3 >> 10u) & 1023u), f32((h3 >> 20u) & 1023u)) / 1023.0;
        // Where it begins: anywhere.
        let z = r.x * 2.0 - 1.0;
        let s0 = vec3<f32>(sqrt(max(1.0 - z * z, 0.0)) * vec2<f32>(cos(r.y * 2.0 * PI), sin(r.y * 2.0 * PI)), z);
        // Which way it goes: a shower's away from the radiant, the others' any way.
        var axis = normalize(cross(s0, vec3<f32>(q.x - 0.5, q.y - 0.5, q.z - 0.5) + vec3<f32>(0.01)));
        if (u < chance - METEOR_SLOT / 180.0) {
            let radiant = select(vec3<f32>(0.368, 0.381, 0.848), vec3<f32>(-0.314, 0.778, 0.545), globals.sky[2].w > 0.5);
            let ax = cross(radiant, s0);
            if (dot(ax, ax) > 1e-4) {
                axis = normalize(ax);
            }
        }
        let fwd = cross(axis, s0);
        // Its size: the bigger the rarer.
        let size = pow(r.z, 7.0);
        let length = 0.10 + 0.22 * q.z + 0.35 * size;          // radians of sky crossed
        let lasts = 0.35 + 0.5 * q.z + 0.6 * size;            // seconds
        let begins = slot * METEOR_SLOT + q.x * (METEOR_SLOT - 0.1);
        let prog = (time - begins) / lasts;
        if (prog <= 0.0 || prog >= 1.25) {
            continue;
        }
        let along = atan2(dot(c, fwd), dot(c, s0));
        let off = dot(c, axis);
        let head = length * min(prog, 1.0);
        let tail = (0.035 + 0.12 * size) * (1.0 + prog);
        let behind = head - along;
        if (behind < -3.0 * px || behind > tail || along < 0.0) {
            continue;
        }
        let wide = px * (0.9 + 2.2 * size);
        // Brightens as it comes in, burns out at the end (the big ones with a flare), and the trail fades after it.
        let burn = smoothstep(0.0, 0.25, prog) * (1.0 - smoothstep(0.85, 1.0, prog)) + size * 2.5 * exp(-(prog - 0.9) * (prog - 0.9) * 180.0);
        let trail = (1.0 - behind / tail) * (1.0 - behind / tail) * (1.0 - smoothstep(1.0, 1.25, prog));
        let core = exp(-off * off / (wide * wide)) * select(trail, 1.0, behind < 0.0) * exp(-max(-behind, 0.0) * max(-behind, 0.0) / (wide * wide));
        let headglow = exp(-(off * off + behind * behind) / (wide * wide * 4.0)) * burn;
        // White at the head; the trail greenish or orange, by what the stone is made of.
        let tint = mix(vec3<f32>(0.55, 1.0, 0.75), vec3<f32>(1.0, 0.72, 0.45), step(0.5, q.y));
        sum += (mix(tint, vec3<f32>(1.0), 0.55) * core * (0.25 + 0.5 * burn) + vec3<f32>(1.0, 0.98, 0.95) * headglow) * (0.5 + 5.0 * size);
    }
    return sum;
}

// The moon's face at `q` (a point of its near side: x to the right, y
// toward the sky's pole, z toward us): how light the ground is there.
// Dark seas of old lava on pale highlands, some large craters, and two
// young ones with bright rays thrown out over everything. Like ours in
// kind; the map is its own.
fn moon_face(q: vec3<f32>) -> f32 {
    // (From the clouds' noise, which is smooth at every size: three sizes
    // of it. Noise made here on a grid of points showed the grid, as blocks.)
    let w = textureSampleLevel(cloud_tex, detail_sampler, q * 0.21 + vec3<f32>(0.31, 0.77, 0.13), 0.0);
    let m = textureSampleLevel(cloud_tex, detail_sampler, q.yzx * 0.47 + vec3<f32>(0.6, 0.1, 0.4), 0.0);
    let f = textureSampleLevel(cloud_tex, detail_sampler, q.zxy * 1.6 + vec3<f32>(0.2, 0.5, 0.8), 0.0);
    // The seas: wide, with ragged shores and bays. (More of them to the
    // upper left and across the middle; the lower right is highland.)
    let n = 0.60 * w.a + 0.28 * m.a + 0.12 * f.a;
    let sea = smoothstep(0.56, 0.61, n + 0.10 * q.y - 0.10 * q.x + 0.05 * q.z);
    // Highlands are rough and pale, the seas smooth and dark, with paler streaks and a few wrinkles.
    let rough = 0.74 + 0.22 * (m.g - 0.5) + 0.20 * (f.a - 0.5) + 0.10 * (f.b - 0.5);
    let smooth_dark = 0.27 + 0.10 * (m.a - 0.5) + 0.05 * (f.a - 0.5);
    var a = mix(rough, smooth_dark, sea);
    // Craters of three sizes, one to a cell or none: a pale rim, a darker
    // floor, the small ones many and the large ones few; fewer on the seas,
    // which are younger.
    for (var k = 0; k < 3; k++) {
        let scale = array<f32, 3>(2.3, 4.6, 9.0)[k];
        let g = q * scale + f32(k) * 3.7;
        let cell = vec3<i32>(floor(g));
        let h = hash_cell(cell + vec3<i32>(17 + 31 * k));
        if (f32(h & 255u) / 255.0 < 0.55 - 0.3 * sea) {
            let jit = vec3<f32>(f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32((h >> 24u) & 255u)) / 255.0;
            let centre = normalize((vec3<f32>(cell) + 0.3 + 0.4 * jit - f32(k) * 3.7) / scale);
            let t = length(q - centre) * scale / (0.16 + 0.14 * jit.x);
            a += (0.16 * exp(-(t - 1.0) * (t - 1.0) * 10.0) - 0.14 * (1.0 - smoothstep(0.4, 0.95, t))) * (1.0 - 0.4 * sea);
        }
    }
    // The two young craters and their rays.
    for (var k = 0; k < 2; k++) {
        let at = select(normalize(vec3<f32>(0.18, -0.68, 0.71)), normalize(vec3<f32>(-0.52, 0.22, 0.83)), k == 1);
        let v = q - at;
        let dist = length(v);
        let dir = v / max(dist, 1e-4);
        let streak = textureSampleLevel(cloud_tex, detail_sampler, dir * select(0.9, 0.7, k == 1) + f32(k) * 0.37, 0.0).g;
        a += select(0.30, 0.18, k == 1) * exp(-dist * select(2.4, 4.5, k == 1)) * smoothstep(0.42, 0.7, streak) + 0.28 * exp(-dist * dist / 0.0012);
    }
    return clamp(a, 0.14, 1.0);
}

// The moon as seen toward `d` (a world direction): its light (rgb) and how
// much of what is behind it it hides (a). Always the same face, lit from
// wherever the sun is: so it waxes and wanes, and the dark part shows
// faintly by the light the earth throws back at it.
fn moon(d: vec3<f32>, day: f32, px: f32) -> vec4<f32> {
    let m = globals.sky[3].xyz;
    let rho = 0.035 * globals.sky[3].w;                // its radius: 2 degrees, four times ours, as a painter would have it (and so that its face can be read)
    let cosang = dot(d, m);
    if (cosang < cos(rho * 1.1)) {
        return vec4<f32>(0.0);
    }
    let up0 = globals.sky[2].xyz - m * dot(globals.sky[2].xyz, m);
    let up = normalize(up0);
    let right = cross(up, m);
    let xy = vec2<f32>(dot(d, right), dot(d, up)) / sin(rho);
    let r2 = dot(xy, xy);
    let edge = 1.0 - smoothstep(1.0 - 2.0 * px / rho, 1.0, sqrt(r2));
    if (edge <= 0.0) {
        return vec4<f32>(0.0);
    }
    let z = sqrt(max(1.0 - r2, 0.0));
    let q = vec3<f32>(xy, z);
    let n = right * xy.x + up * xy.y - m * z;
    let ndl = dot(n, globals.sky[4].xyz);
    // (Dust, not chalk: the full moon is nearly as bright at its rim as in the middle.)
    let lit = smoothstep(-0.02, 0.10, ndl) * pow(max(ndl, 0.0), 0.35);
    let face = moon_face(q);
    let earthshine = vec3<f32>(0.010, 0.014, 0.022) * (1.0 - globals.sky[0].w) * (1.0 - day);
    // By day it is a pale shape in the blue: only its lit part shows, thinly.
    // (No brighter than this: at three times the light the exposure and the
    // glow round bright things left a plain white disc, seas and all.)
    let col = vec3<f32>(0.34, 0.335, 0.315) * face * lit * mix(1.0, 0.6, day) + earthshine * face;
    return vec4<f32>(col * edge, edge * mix(1.0, lit * 0.5, smoothstep(0.0, 0.5, day)));
}

// Everything of the night sky toward `d`, to add to the sky's own colour.
// `clear`: 1 under an open sky, 0 under a closed deck.
fn night_sky(d: vec3<f32>, day: f32, clear: f32) -> vec4<f32> {
    let px = pixel_angle();
    let disc = moon(d, day, px);
    var c = vec3<f32>(0.0);
    let night = (1.0 - smoothstep(0.0, 0.6, day)) * clear;
    if (night > 0.0 && d.y > 0.0 && disc.a < 1.0) {
        let s = to_sky(d);
        // Low down the air is thick: stars thin out toward the horizon. A
        // bright moon in the sky drowns the faint ones and the Milky Way.
        let low = smoothstep(0.0, 0.3, d.y);
        let moonlight = globals.sky[0].w * smoothstep(-0.05, 0.2, globals.sky[3].y);
        let mw = milky_way(s);
        let glow = mix(vec3<f32>(0.50, 0.62, 1.0), vec3<f32>(1.0, 0.86, 0.66), mw.y * mw.y) * mw.x * 0.040;
        var stars = star_layer(s, 26.0, 1u, 0.16, 1.5, px);
        stars += star_layer(s, 70.0, 2u, 0.10 + 0.3 * min(mw.z, 1.0), 0.40, px) * (1.0 - 0.6 * moonlight);
        stars += star_layer(s, 150.0, 3u, 0.06 + 0.55 * min(mw.z, 1.0), 0.16, px) * (1.0 - 0.8 * moonlight);
        c = (stars * (0.25 + 0.75 * low) + glow * low * (1.0 - 0.75 * moonlight) + meteors(s, px)) * night * (1.0 - disc.a);
    }
    return vec4<f32>(c + disc.rgb, disc.a);
}

// The northern lights toward `d`: curtains some 100 km up, which hang in folds, green at their foot and red or violet far up.
// (Read along the ray at a few heights. They move slowly: a fold takes minutes to go by.)
fn northern_lights(d: vec3<f32>) -> vec3<f32> {
    if (globals.wx[12].y <= 0.01 || d.y < 0.03) {
        return vec3<f32>(0.0);
    }
    let t = globals.clock.x / CLOCK_TURN;
    var c = vec3<f32>(0.0);
    for (var k = 0; k < 10; k++) {
        let h = f32(k) / 9.0;
        let p = d.xz / (d.y + 0.10) * (1.0 + 0.55 * h);
        // (Most of them stand across the north: z goes south.)
        let q = vec2<f32>(p.x * 0.05, p.y * 0.11);
        let bent = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x * 1.3 + 3.0 * t, 0.21 + 2.0 * t, q.y * 0.7), 1.0).a;
        let n = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x - 2.0 * t, 0.67 + 3.0 * t, q.y + 0.35 * bent), 2.0).a;
        let fold = exp(-abs(n - 0.5) * mix(42.0, 22.0, h));
        // Rays stand up in it.
        let ray = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x * 7.0 + bent * 2.0, 0.4 + 6.0 * t, q.y * 1.5), 1.0).g;
        let tint = mix(mix(vec3<f32>(0.10, 1.0, 0.42), vec3<f32>(0.16, 0.62, 0.72), smoothstep(0.15, 0.55, h)), vec3<f32>(0.72, 0.20, 0.62), smoothstep(0.45, 1.0, h));
        c += tint * fold * mix(0.35, 1.3, ray) * exp(-2.0 * h) * smoothstep(0.0, 0.12, h + 0.06);
    }
    // (Strongest over the north, and none where the air is thick.)
    return c * 0.055 * globals.wx[12].y * smoothstep(0.03, 0.22, d.y) * mix(0.35, 1.0, smoothstep(0.5, -0.6, d.z));
}

// A rainbow, where rain falls opposite the sun and the sun shines here: `rain` is how much of it there is toward `d`.
fn rainbow(d: vec3<f32>, rain: f32) -> vec3<f32> {
    if (rain < 0.01 || globals.light.x > 0.5) {
        return vec3<f32>(0.0);
    }
    let away = acos(clamp(-dot(d, globals.sun.xyz), -1.0, 1.0)) * 57.29578;
    // Red outside and violet inside at 42 and 40 degrees; fainter and the other way round at 51 and 54.
    let bow = exp(-pow((vec3<f32>(away) - vec3<f32>(42.1, 41.3, 40.3)) / vec3<f32>(0.55, 0.6, 0.65), vec3<f32>(2.0)));
    let second = exp(-pow((vec3<f32>(away) - vec3<f32>(50.9, 52.2, 53.8)) / vec3<f32>(0.9, 1.0, 1.1), vec3<f32>(2.0)));
    // (And the sky inside it is lighter.)
    let inside = 0.05 * (1.0 - smoothstep(38.0, 42.0, away));
    return sun_color() * (0.22 * bow + 0.055 * second + inside * 0.3) * rain;
}

// A ring of light 22 degrees round the sun, with a bright spot on either side of it: ice in the high air.
fn halo(d: vec3<f32>) -> vec3<f32> {
    if (globals.wx[12].z <= 0.01 || globals.light.x > 0.5) {
        return vec3<f32>(0.0);
    }
    let sun = globals.sun.xyz;
    let away = acos(clamp(dot(d, sun), -1.0, 1.0)) * 57.29578;
    if (away > 32.0) {
        return vec3<f32>(0.0);
    }
    // (Its inner edge is sharp and reddish, the outer one fades.)
    let w = vec3<f32>(away) - vec3<f32>(21.7, 22.0, 22.4);
    let ring = select(exp(-w * 0.38), exp(w * 2.6), w < vec3<f32>(0.0));
    let level = exp(-pow((d.y - sun.y) * 30.0, 2.0)) * smoothstep(19.0, 22.0, away);
    return sun_color() * globals.wx[12].z * (0.045 * ring + 0.30 * ring * level) * smoothstep(-0.02, 0.05, d.y);
}

// ------------------------------------------------------------- weather ---
// The sky's weather. weather.rs decides what it is (see there); here it is
// drawn: clouds with depth to them, their shadows, haze, and the plain sky
// behind. Heights are in cm above the lake.

// (`CLOUD_TILE`: the billows repeat every 3.2 km. Never seen: what lies where is set by the outlines, and these push the billows aside, `Column.aside`.)
const CLOUD_FAR: f32 = 7.6e6;         // no cloud is drawn beyond 76 km: there the map of the sky ends
const CLOUD_THICK: f32 = 1.0 / 8000.0;   // how fast full cloud dims what is behind it, per cm

// The map of the sky round the camera (weather.rs, `MAP`). First: the share of
// the sky under cloud, their kind, their base above the sea and how thick
// they are (km). Second: their density, rain, storm, dust.
@group(1) @binding(21) var sky_over: texture_2d_array<f32>;

fn sky_at(xz: vec2<f32>, layer: i32) -> vec4<f32> {
    // (The map comes round again: beyond its rim the sky is that of the rim.)
    let on = xz * min(1.0, 0.485 * MAP_WIDE / max(length(xz), 1.0));
    return textureSampleLevel(sky_over, detail_sampler, (on + globals.wx[8].zw) / MAP_WIDE, layer, 0.0);
}

// The clouds over one place, from their base to their tops.
struct Column {
    inside: f32,    // how far inside a cloud's outline, seen from above; 0 or less: outside
    base: f32,      // cm above the sea
    top: f32,       // how high they stand over that here (cm)
    heaped: f32,    // 0 a sheet, 1 heaps
    tower: f32,     // 1 a thunderhead
    dense: f32,
    cover: f32,
    aside: vec3<f32>,   // how far the billows are pushed aside there, in their tiles
};

// One of the three layings of the outlines (`OUTLINES` in weather.rs).
fn outline(xz: vec2<f32>, wide: f32, turned: vec2<f32>, start: vec2<f32>, slice: f32) -> vec4<f32> {
    let q = vec2<f32>(xz.x * turned.y - xz.y * turned.x, xz.x * turned.x + xz.y * turned.y) / wide + start;
    return textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x, slice, q.y), 0.0);
}

// `xz`: from the camera, as every place is in what follows.
fn cloud_column(xz: vec2<f32>) -> Column {
    var c: Column;
    let sky = sky_at(xz, 0);
    c.cover = sky.x;
    c.base = sky.z * 1.0e5;
    c.top = sky.w * 1.0e5;
    c.inside = -1.0;
    if (sky.x <= 0.002) {
        return c;
    }
    c.heaped = smoothstep(0.2, 0.5, sky.y);
    c.tower = smoothstep(0.7, 1.0, sky.y);
    let broad = outline(xz, OUTLINE_WIDE.x, OUTLINE_A, globals.wx[7].xy, 0.37);
    let middle = outline(xz, OUTLINE_WIDE.y, OUTLINE_B, globals.wx[7].zw, 0.81);
    let small = outline(xz, OUTLINE_WIDE.z, OUTLINE_C, globals.wx[8].xy, 0.13);
    // (Heaps are a field of separate clouds: more of the small shapes. A layer is one sheet: more of the large.)
    let much = mix(vec3<f32>(0.50, 0.35, 0.15), vec3<f32>(0.27, 0.35, 0.38), c.heaped);
    let there = 0.5 + 1.2 * (dot(much, vec3<f32>(broad.a, middle.a, small.a)) - 0.5);
    // The level that must be passed for there to be cloud: lower the more of the sky is covered.
    // (By how the three readings are spread, measured: `clouds_cover_what_they_should` in weather.rs.)
    c.inside = there - (0.712 - 0.443 * sky.x - 0.25 * pow(sky.x, 20.0)) + 0.10 * c.tower;
    if (c.inside <= 0.0) {
        return c;
    }
    c.dense = sky_at(xz, 1).x;
    // (Gently: pushed by finer noise they were drawn out into threads.)
    c.aside = vec3<f32>(broad.a, 0.0, 1.0 - broad.a) * 0.4;
    // How tall this cloud is among its neighbours: a dome over its middle, some
    // stunted and some far over the rest. (All filled the layer to its lid: from above the sky was a floor.)
    let own = smoothstep(0.25, 0.85, 0.6 * middle.r + 0.4 * broad.r);
    let dome = 1.0 - exp(-c.inside * 7.0);
    let heap = (0.16 + 0.84 * dome) * (0.30 + 0.70 * own);
    // (And a sheet has swells and troughs, wide ones and narrow.)
    let sheet = 0.42 + 0.34 * own + 0.24 * small.r;
    c.top *= mix(mix(sheet, heap, c.heaped), mix(0.22, 1.0, smoothstep(0.16, 0.34, c.inside)), c.tower);
    // Its base hangs lower here and there: only that of fair-weather heaps is level.
    c.base += (small.g - 0.5) * mix(26000.0, 5000.0, c.heaped);
    return c;
}

// How dense the cloud is at a height above the sea, 0 = clear air, in the
// column of its place. `p`: the place from the camera (x, z) and that height (y). `fine`: with the small wisps at its edges (near
// clouds only: far ones are smaller than a step of the march). `coarse`:
// which level of the noise the billows are read at, 0 the finest (see
// `clouds`).
fn cloud_density(p: vec3<f32>, c: Column, fine: bool, coarse: f32) -> f32 {
    let h = (p.y - c.base) / c.top;
    if (c.inside <= 0.0 || h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    // (A thunderhead spreads out again at its very top, the anvil: elsewhere its outline is that much narrower.)
    let inside = c.inside - 0.10 * c.tower * (1.0 - smoothstep(0.74, 0.84, h));
    if (inside <= 0.0) {
        return 0.0;
    }
    // Heaps have flat bases and round tops, a layer is even.
    let shape = smoothstep(0.0, mix(0.12, 0.05, c.heaped), h) * (1.0 - smoothstep(mix(0.55, 0.30, c.heaped), 1.0, h));
    // How much cloud there may be here, 0 to 1; the billows decide what is
    // left of it. Where it is 1 all of the noise shows, cloud with thin
    // places; where it is small only the noise's peaks do, as separate
    // puffs: so an outline is made of billows, not of a smooth curve.
    // (No cloud at all where there is room for a shred only: at the rim of
    // an outline, and for outlines too small to hold a billow. Those came
    // out as lone smooth lumps.)
    let room = max(smoothstep(0.0, mix(0.10, 0.22, c.heaped), inside) * shape * mix(1.0, 0.84, c.heaped) - 0.14 * c.heaped, 0.0) / (1.0 - 0.14 * c.heaped);
    if (room <= 0.0) {
        return 0.0;
    }
    let q = vec3<f32>(p.x + globals.wx[9].x, p.y, p.z + globals.wx[9].y) / CLOUD_TILE + c.aside;
    // (Two sizes of billow. The texture has 64 cells to its 3.2 km, 50 m
    // each: with the large size alone a small fair-weather cloud was four
    // or five cells across and showed them, as a smooth lump with corners.)
    let small = mix(0.55, 0.36, room);   // (a small cloud is made of the small billows more)
    let billow = (1.0 - small) * textureSampleLevel(cloud_tex, detail_sampler, q, coarse).r
        + small * textureSampleLevel(cloud_tex, detail_sampler, q.zxy * 3.1 + vec3<f32>(0.37, 0.11, 0.73), coarse + log2(3.1)).r;
    var d = (billow - (1.0 - room)) / max(room, 1e-3);
    if (d <= 0.0) {
        return 0.0;
    }
    if (fine) {
        // Wisps: finer noise eats into the edges, hardly into the body.
        let wisp = 1.0 - 0.6 * textureSampleLevel(cloud_tex, detail_sampler, q * 7.3, 0.0).g - 0.4 * textureSampleLevel(cloud_tex, detail_sampler, q.yzx * 19.0, 0.0).b;
        // (Less of them as the billows are read coarser: they are finer still.)
        d = (d - wisp * 0.5 * (1.0 - 0.75 * smoothstep(0.0, 0.7, d)) * (1.0 - min(coarse, 1.0))) / (1.0 - 0.1);
    }
    return clamp(d * mix(1.6, 2.1, c.heaped), 0.0, 1.0) * c.dense;
}

// How much sun gets through the clouds to a point (world x and z, height
// above the lake). Taken from the clouds' outlines seen from above, where
// the sun's ray passes through the layer: smooth, and it moves with them.
// A low sun under a closed sky reaches neither the clouds here nor the
// ground: its light would have to come level through tens of kilometres
// of the same layer, far more than one look at the cloud overhead (the
// ground's shadow) or three toward the sun (the clouds' own shading)
// cover. Left out, a storm at sunrise had orange streaks in its clouds
// and orange patches on the slopes. The share of sunlight let in, under such a cover.
fn low_sun_let_in(cover: f32) -> f32 {
    return 1.0 - 0.94 * smoothstep(0.6, 0.95, cover) * (1.0 - smoothstep(0.1, 0.45, globals.sun.y));
}

fn cloud_shadow(xz: vec2<f32>, alt: f32) -> f32 {
    let sky = sky_at(xz, 0) * vec4<f32>(1.0, 1.0, 1.0e5, 1.0e5);
    if (sky.x <= 0.002) {
        return 1.0;
    }
    let s = globals.sun.xyz;
    let up = sky.z + 0.2 * sky.w - alt;
    if (up < -0.8 * sky.w) {
        return 1.0;   // above the clouds
    }
    let c = cloud_column(xz + s.xz / max(s.y, 0.15) * max(up, 0.0));
    if (c.inside <= 0.0) {
        return low_sun_let_in(sky.x);
    }
    // (Heaps let sun through between them and at their thin edges; a layer is thin everywhere but has no gaps.)
    let inside = c.inside - 0.10 * c.tower;
    let thick = smoothstep(0.0, mix(0.10, 0.20, c.heaped), inside - mix(0.0, 0.04, c.heaped)) * max(c.top - max(alt - c.base, 0.0), 0.0) / 45000.0 * c.dense;
    return max(exp(-2.6 * thick), 0.02) * low_sun_let_in(sky.x);
}

// Where the last call of `clouds` found its cloud, on average (cm along the ray).
var<private> cloud_dist: f32;

// The part of a ray between two heights (from where, to where), and where it leaves it.
fn between_heights(alt: f32, up: f32, low: f32, high: f32, t_max: f32) -> vec3<f32> {
    if (abs(up) < 1e-4) {
        return select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, t_max, 1.0e9), alt > low && alt < high);
    }
    let a = (low - alt) / up;
    let b = (high - alt) / up;
    return vec3<f32>(max(min(a, b), 0.0), min(max(a, b), t_max), max(a, b));
}

// The clouds as a rough sea mirrors them: their outlines alone, and soft. (`blur`: over how much of an outline's edge.)
fn clouds_mirrored(at: vec2<f32>, alt: f32, rd: vec3<f32>, blur: f32) -> vec4<f32> {
    let over = sky_at(at + rd.xz * 0.6 * CLOUD_FAR, 0);
    let near = sky_at(at, 0);
    let t = max(near.z * 1.0e5 + 0.25e5 - alt, 0.0) / max(rd.y, 0.02);
    let c = cloud_column(at + rd.xz * min(t, CLOUD_FAR));
    let edge = max(blur, 0.04);
    let a = smoothstep(-edge, edge, c.inside) * (1.0 - smoothstep(0.5 * CLOUD_FAR, CLOUD_FAR, t)) + smoothstep(0.5 * CLOUD_FAR, CLOUD_FAR, t) * over.x;
    let grey = plain_sky(vec3<f32>(0.0, 1.0, 0.0), false) * 0.75 + sun_color() * mix(0.16, 0.05, near.x);
    return vec4<f32>(grey * a, 1.0 - a);
}

// The clouds along a ray from a point `alt` above the lake at world (x, z)
// `at`, toward `rd`, as far as `t_max` (cm; the ground, if the ray ends on
// it: a mountain can stand in the clouds). Returns the light they send
// (rgb) and the share of what lies behind that still shows (a).
// `steps`: how finely the ray is walked. `jitter` (0 to 1) shifts the
// steps along the ray; it is fixed for a pixel, never changed from frame
// to frame (a changing one makes the clouds boil, and the anti-aliasing
// does not average that away).
fn clouds(at: vec2<f32>, alt: f32, rd: vec3<f32>, t_max: f32, steps: i32, jitter: f32) -> vec4<f32> {
    cloud_dist = 0.0;
    // The part of the ray between the lowest base and the highest top there is on the map.
    let far = min(t_max, CLOUD_FAR);
    var span = between_heights(alt, rd.y, globals.wx[2].z - 13000.0, globals.wx[2].w, far);
    if (span.y <= span.x) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // And of that the part between those of the clouds it comes by: with a
    // thunderhead anywhere on the map, 9 km high, the steps through the thin
    // clouds overhead were as long as those are thick.
    var low = 1.0e9;
    var high = 0.0;
    var most = 0.0;
    for (var k = 0; k < 7; k++) {
        let s = f32(k) / 6.0;
        let m = sky_at(at + rd.xz * mix(span.x, span.y, s * s), 0);
        low = min(low, m.z * 1.0e5 - 13000.0);
        high = max(high, (m.z + m.w) * 1.0e5);
        most = max(most, m.x);
    }
    if (most <= 0.002) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    span = between_heights(alt, rd.y, low, high, far);
    if (span.y <= span.x) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let sun = globals.sun.xyz;
    let sun_c = sun_color();
    let sky_up = plain_sky(vec3<f32>(0.0, 1.0, 0.0), false);
    // Toward the sun the edges of a cloud shine (light scattered forward).
    let toward = max(dot(rd, sun), 0.0);
    let shine = 0.62 + 1.5 * pow(toward, 6.0) + 6.0 * pow(toward, 48.0);
    let level = max(length(rd.xz), 0.05);
    var through = 1.0;
    var light = vec3<f32>(0.0);
    var seen = 0.0;
    var start = span.x;
    for (var i = 0; i < steps && start < span.y; i++) {
        // Steps as long as what is seen there is wide, but no shorter than
        // lets the ray come to its end with those that are left
        // (some of it is leapt over), and never by leaps: those drew stripes along the outlines.
        let round = start + 20000.0;
        var dt = max(max(4000.0, 0.003 * round), round * min(pow((span.y + 20000.0) / round, 0.55 / f32(steps - i)) - 1.0, 0.07));
        // (And longer the less shows through what is before them: that is where nearly all of them went.)
        dt = min(dt * (1.0 + 2.5 * (1.0 - through)), span.y - start);
        let t = start + jitter * dt;
        let p = vec3<f32>(at.x + rd.x * t, alt + rd.y * t, at.y + rd.z * t);
        let c = cloud_column(p.xz);
        if (c.inside <= 0.0) {
            // (Clear air is leapt over: an outline is as far off as this at the least.)
            start += max(1.3 * dt, -c.inside * 450000.0 / level);
            continue;
        }
        // (And so is what lies over the tops, which are no steeper than this, and under the bases, which are nearly level.)
        let over = max(0.8 * (p.y - c.base - c.top), min(c.base - p.y, 1.0e5) / max(rd.y, 0.2));
        if (over >= 0.0) {
            start += max(dt, over);
            continue;
        }
        start += dt;
        // The billows are read no finer than the steps are long (a texel
        // of the noise is CLOUD_TILE / 64 across): see `cloud_noise.rs`.
        let coarse = max(log2(dt * 64.0 / CLOUD_TILE) - 0.8, 0.0);
        let d = cloud_density(p, c, coarse < 1.0, coarse);
        if (d <= 0.0) {
            continue;
        }
        // How much cloud the sunlight has come through to get here: two
        // looks toward the sun, both over the same place, nearly. (A third,
        // far on into the next cloud, made large dark blots in them.)
        var shade = cloud_density(p + sun * 5000.0, c, false, coarse) * 5000.0;
        shade += cloud_density(p + sun * 18000.0, c, false, coarse) * 13000.0;
        shade *= CLOUD_THICK * 2.3;
        // (Light also arrives round about, scattered many times: it fades
        // more slowly than the direct beam, and keeps thick cloud from going black.)
        let lit = 0.72 * exp(-shade) + 0.28 * exp(-0.22 * shade);
        // From the open sky above and around, less of it low inside the cloud
        // and in the folds between its billows; a little from the ground.
        // (By how far under its own top it is. By how high in the layer, all tops
        // had the same light, and the clouds were flat from above.)
        let h = clamp((p.y - c.base) / c.top, 0.0, 1.0);
        let under = exp(-(c.base + c.top - p.y) / mix(26000.0, 60000.0, c.tower));
        let fold = mix(0.62, 1.0, smoothstep(0.05, 0.75, d / max(c.dense, 0.1)));
        let ambient = sky_up * (0.20 + 0.42 * h + 0.55 * under) * fold * mix(1.0, 0.45, c.cover * (1.0 - h)) + vec3<f32>(0.02, 0.022, 0.018) * dot(sun_c, vec3<f32>(0.3, 0.6, 0.1));
        var colour = sun_c * low_sun_let_in(c.cover) * lit * shine + ambient;
        if (globals.wx[1].w > 0.0) {
            // Lightning: the cloud round the stroke lights up from inside.
            let off = (p.xz - at - globals.wx[4].xz) / 90000.0;
            colour += vec3<f32>(3.2, 3.6, 5.5) * globals.wx[1].w / (1.0 + dot(off, off)) * (1.0 - 0.6 * h);
        }
        let a = 1.0 - exp(-d * dt * CLOUD_THICK);
        light += through * a * colour;
        seen += through * a * t;
        through *= 1.0 - a;
        if (through < 0.015) {
            through = 0.0;
            break;
        }
    }
    if (through > 0.0 && t_max > CLOUD_FAR && span.z > CLOUD_FAR) {
        // The ray is still in the layer where the marching stops. What lies
        // beyond is taken as one even cloud, as much of it as the sky is
        // covered there: without it an overcast ended at a line above the
        // horizon, with a strip of clear sky under it.
        // (No call of `plain_sky` here: one more in this function, and the card had too few registers for the whole pass, which took a third longer.)
        // (Only as high as the clouds are there, and in the colour of the air before them: it was a blue patch over the horizon.)
        let last = sky_at(at + rd.xz * 1.4 * CLOUD_FAR, 0);
        let there = last.x * smoothstep(last.z + 0.8 * last.w, last.z + 0.1 * last.w, (alt + rd.y * CLOUD_FAR) * 1.0e-5);
        let beyond = min(span.z, 4.0 * CLOUD_FAR) - CLOUD_FAR;
        let a = pow(there, 1.5) * (1.0 - exp(-beyond / (0.35 * CLOUD_FAR)));
        let c = sun_c * (1.0 - 0.96 * smoothstep(0.3, 0.95, there)) * 0.3 * shine + mix(sky_up, vec3<f32>(dot(sky_up, vec3<f32>(0.33))), 0.45) * 1.35;
        light += through * a * c;
        seen += through * a * CLOUD_FAR;
        through *= 1.0 - a;
    }
    cloud_dist = seen / max(1.0 - through, 1e-4);
    return vec4<f32>(light, through);
}

// The rain and the snow that fall further off, as a grey veil from the clouds down: how much of what is `far` cm away shows through it.
fn rain_between(rd: vec3<f32>, far: f32) -> f32 {
    if (globals.wx[10].w <= 0.02) {
        return 1.0;
    }
    let reach = min(far, 5.0e6);
    var sum = 0.0;
    var begun = 0.0;
    for (var k = 0; k < 12; k++) {
        let s = f32(k + 1) / 12.0;
        let to = reach * s * s;
        let t = 0.5 * (begun + to);
        let y = cam_alt() + rd.y * t;
        let falls = sky_at(rd.xz * t, 1).y;
        if (falls > 0.0) {
            let base = sky_at(rd.xz * t, 0).z * 1.0e5;
            sum += falls * (to - begun) * smoothstep(base + 40000.0, base - 40000.0, y);
        }
        begun = to;
    }
    return exp(-sum * 2.2e-6);
}

// Where along its steps a ray through cloud takes its samples (0 to 1):
// an even-looking number for each pixel, the same every frame. Without it
// the steps show as bands across the clouds. (A number that moved from
// frame to frame makes the clouds boil, and blending the frames,
// taa.wgsl, does not average that away.)
// ----------------------------------------------------------- lightning ---
// A number of the stroke's own, 0 to 1.
fn bolt_rand(i: f32, seed: f32) -> f32 {
    return f32(pcg(pcg(u32(i + 64.0)) ^ u32(seed)) >> 8u) / 16777216.0;
}

// A point of the lightning's path, from the camera: `f` = 0 at the cloud,
// 1 at the ground. It wanders more and more from the straight line on its
// way down. (The ground is taken 3 m under the lake: what is under the
// land is hidden by the land.)
fn bolt_at(f: f32, seed: f32) -> vec3<f32> {
    let top = globals.wx[2].z - cam_alt();
    let foot = vec3<f32>(globals.wx[4].x, -cam_alt() - 300.0, globals.wx[4].z);
    let i = floor(f * 12.0 + 0.5);
    let jag = vec2<f32>(bolt_rand(i, seed), bolt_rand(i, seed + 9.0)) - 0.5;
    let wander = vec2<f32>(bolt_rand(floor(i / 4.0), seed + 21.0), bolt_rand(floor(i / 4.0), seed + 33.0)) - 0.5;
    let side = (jag * 0.07 + wander * 0.16) * (top - foot.y) * sin(min(f, 1.0) * 3.14159);
    return vec3<f32>(foot.x + side.x, mix(top, foot.y, f), foot.z + side.y);
}

// The stroke: how bright it makes what is seen toward `rd` (a thin white
// core and a glow round it). Hidden by whatever stands in front of it:
// `scene` is how far the pixel's surface is, or less than 0 for the sky.
// From Karst, where it was found on the screen; here by how near the ray
// passes to each piece.
fn bolt(rd: vec3<f32>, scene: f32) -> f32 {
    let seed = globals.wx[4].w;
    if (globals.wx[1].w <= 0.0 || seed < 0.0) {
        return 0.0;
    }
    var sum = 0.0;
    // The main channel in 12 pieces, then a side branch that leaves it a third of the way down.
    for (var k = 0; k < 17; k++) {
        var a: vec3<f32>;
        var b: vec3<f32>;
        var gain = 1.0;
        if (k < 12) {
            a = bolt_at(f32(k) / 12.0, seed);
            b = bolt_at(f32(k + 1) / 12.0, seed);
        } else {
            let leaves = 4.0 / 12.0;
            let f0 = leaves + f32(k - 12) / 12.0;
            let f1 = f0 + 1.0 / 12.0;
            let lean = 0.35 * (bolt_rand(3.0, seed + 5.0) - 0.5) * vec3<f32>(1.0, 0.0, -1.0) * (globals.wx[2].z + 300.0);
            a = bolt_at(f0, seed + f32(min(k - 12, 1)) * 57.0) + lean * (f0 - leaves);
            b = bolt_at(f1, seed + 57.0) + lean * (f1 - leaves);
            gain = 0.45 * (1.0 - f32(k - 12) / 5.0);
        }
        // Where the piece is nearest the ray, and how far along the ray that is.
        let u = b - a;
        let along = dot(u, rd);
        let h = clamp((along * dot(rd, a) - dot(u, a)) / max(dot(u, u) - along * along, 1e-3), 0.0, 1.0);
        let nearest = a + u * h;
        let far = dot(nearest, rd);
        if (far < 100.0 || (scene > 0.0 && scene < far)) {
            continue;
        }
        // In pixels. (The channel is some 30 cm across: a pixel at least, more when near.)
        let d = length(nearest - rd * far) / (far * globals.up.w);
        let core = max(30.0 / (far * globals.up.w), 0.9);
        sum += gain * (exp(-d * d / (core * core)) + 0.10 / (1.0 + d * d / (core * core * 60.0)));
    }
    return sum * globals.wx[1].w;
}

// A colour as it is shown, with the stroke over it.
fn struck(c: vec3<f32>, rd: vec3<f32>, scene: f32) -> vec3<f32> {
    return c + (vec3<f32>(1.0) - c) * min(vec3<f32>(0.85, 0.9, 1.0) * bolt(rd, scene), vec3<f32>(1.0));
}

fn pixel_jitter(px: vec2<f32>) -> f32 {
    return dither(floor(px));
}

// How many places along a view ray the sun's rays are looked at.
const SUN_RAY_STEPS: i32 = 14;

// Shafts of sunlight in damp air under broken cloud ("god rays"): the haze
// along the ray is bright where the sun reaches it between the clouds and
// dull in their shadows. Only when weather.rs says so (a low sun, broken
// cloud, damp air: `globals.wx[5].z`), and no further than 2.5 km or the ground.
fn sun_rays(rd: vec3<f32>, dist: f32, jitter: f32) -> vec3<f32> {
    let reach = min(dist, 250000.0);
    let at = vec2<f32>(0.0);
    let alt = cam_alt();
    var sum = 0.0;
    for (var i = 0; i < SUN_RAY_STEPS; i++) {
        let t = reach * (f32(i) + jitter) / f32(SUN_RAY_STEPS);
        // The haze is in the low air: thinner with height.
        let w = exp(-max(alt + rd.y * t, 0.0) / 22000.0) * exp(-t / 160000.0);
        sum += w * cloud_shadow(at + rd.xz * t, alt + rd.y * t);
    }
    let toward = max(dot(rd, globals.sun.xyz), 0.0);
    return sun_color() * globals.wx[5].z * (sum / f32(SUN_RAY_STEPS)) * (reach / 250000.0) * (0.07 + 1.3 * pow(toward, 5.0));
}

// The sky toward `d`, as a pixel shows it: without the clouds, which go
// over everything (`clouds`).
fn sky_seen(d: vec3<f32>) -> vec3<f32> {
    let closed = smoothstep(0.55, 0.97, globals.wx[0].x);
    let day = daylight();
    // The moon hides the stars behind it, not the sky's own glow: that is air, in front of it.
    var c = plain_sky(d, false) + night_sky(d, day, 1.0 - closed).rgb;
    c += northern_lights(d) * (1.0 - smoothstep(0.0, 0.35, day)) * (1.0 - closed) + halo(d) * (1.0 - closed);
    let sun_c = sun_color();
    let sd = max(dot(d, globals.sun.xyz), 0.0);
    if (globals.wx[3].z > 0.01 && d.y > 0.02) {
        // Cirrus: ice cloud far above everything else, in long combed
        // streaks. Flat (at 6 km nothing passes in front of or through
        // it), thin, and the first sign of a change in the weather.
        let q = (d.xz / (d.y + 0.06) * 600000.0 + globals.wx[9].zw) / CIRRUS;
        let streak = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x * 0.35 + q.y * 0.1, 0.13, q.y), 0.0);
        let spot = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.y * 0.21, 0.61, q.x * 0.21), 0.0).a;
        let a = smoothstep(0.50, 0.85, 0.55 * streak.a + 0.45 * streak.g + (spot - 0.5) * 0.9 + (globals.wx[3].z - 1.0) * 0.35) * smoothstep(0.02, 0.2, d.y);
        c = mix(c, (vec3<f32>(0.85, 0.88, 0.95) * mix(0.03, 1.0, day) + sun_c * (0.12 + 0.5 * pow(sd, 6.0))), a * 0.42 * globals.wx[3].z);
    }
    // The sun's disc.
    if (sd > 0.99965 && globals.light.x < 0.5) {
        c += sun_c * 30.0;
    }
    return c;
}

// How many places along a view ray the banks of fog are looked at.
const BANK_STEPS: i32 = 14;
// Fog that lies in banks (`bank_at` in weather.rs): over marshes, in the hollows of moors, along the slopes of a cloud forest. `c`
// is seen `dist` cm away toward `rd` through it. It thins out upward, its top has swells, and it drifts.
fn through_banks(c: vec3<f32>, rd: vec3<f32>, dist: f32, jitter: f32) -> vec3<f32> {
    if (globals.wx[11].x <= 0.005) {
        return c;
    }
    let alt = cam_alt();
    let far = min(dist, 2.4e6);
    var span = between_heights(alt, rd.y, globals.wx[11].y - 30000.0, globals.wx[11].z, far);
    if (span.y <= span.x) {
        return c;
    }
    // (And of that what the ray comes by: with a high moor anywhere on the map its steps were too long for a marsh.)
    var low = 1.0e9;
    var high_at = 0.0;
    for (var k = 0; k < 6; k++) {
        let s = f32(k) / 5.0;
        let m = sky_at(rd.xz * mix(span.x, span.y, s * s), 3);
        if (m.x > 0.004) {
            low = min(low, (m.y - 1.0 * m.z) * 1.0e5);
            high_at = max(high_at, (m.y + 2.0 * m.z) * 1.0e5);
        }
    }
    if (high_at <= 0.0) {
        return c;
    }
    // (What lies lower is under the ground, or in its own valley.)
    span = between_heights(alt, rd.y, low - 40000.0, high_at, far);
    if (span.y <= span.x) {
        return c;
    }
    var od = 0.0;
    var at = 0.0;
    var begun = span.x;
    for (var k = 0; k < BANK_STEPS; k++) {
        let s = f32(k + 1) / f32(BANK_STEPS);
        // (Short steps near the eye, where its shapes are seen.)
        let to = mix(span.x, span.y, pow(s, 2.4));
        let dt = to - begun;
        let t = begun + dt * (0.2 + 0.6 * jitter);
        begun = to;
        let xz = rd.xz * t;
        let bank = sky_at(xz, 3);
        if (bank.x <= 0.004) {
            continue;
        }
        let y = alt + rd.y * t;
        let high = (y - bank.y * 1.0e5) / (bank.z * 1.0e5);
        if (high > 2.0) {
            continue;
        }
        let q = (xz + globals.wx[13].xy) / 3.2e6;
        // (Read no finer than the steps are long: a texel is 31 and 10 m.)
        let wide = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x * 16.0, y / 90000.0 + 0.2, q.y * 16.0), max(log2(dt / 3100.0), 0.0)).a;
        let small = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.y * 50.0, y / 30000.0 + 0.7, -q.x * 50.0), max(log2(dt / 1000.0), 0.0)).a;
        let n = 0.58 * wide + 0.42 * small;
        let there = smoothstep(0.64 - 0.34 * bank.x, 0.76 - 0.34 * bank.x, n);
        let under = 1.0 - smoothstep(0.35, 1.5, high + 1.6 * (0.5 - n));
        // (Thick fog is thinner than what lies low over a marsh, or nothing was left of a cloud forest.)
        // (By the square: a little of it is a veil that one sees far through, and all of it hides what is a hundred metres off.)
        let d = bank.x * bank.x * mix(0.35, 1.0, there) * under * dt * mix(2.0e-4, 1.7e-4, smoothstep(0.03, 0.12, bank.z));
        // (By what this step hides, not by how much lies in it: from high above, all of a thick bank counted at every step, and it was drawn as if thousands of km away.)
        at += (1.0 - exp(-d)) * t * exp(-od);
        od += d;
        if (od > 5.0) {
            break;
        }
    }
    if (od <= 0.002) {
        return c;
    }
    return mix(fogged(mix(haze_light(rd), vec3<f32>(dot(haze_light(rd), vec3<f32>(0.3, 0.5, 0.2))), 0.45) * 1.3, rd, at / max(1.0 - exp(-od), 1e-3)), c, max(exp(-od), 0.02));
}

// What rises from the volcanoes that are near: smoke from one that burns, steam from the others. `c` is seen `dist` cm away toward `rd`.
const SMOKE_STEPS: i32 = 20;
fn through_smoke(c_in: vec3<f32>, rd: vec3<f32>, dist: f32, jitter: f32) -> vec3<f32> {
    var c = c_in;
    for (var k = 2; k >= 0; k--) {
        let foot = globals.wx[14 + 2 * k];
        let fire = globals.wx[15 + 2 * k].y;
        if (fire <= 0.0) {
            continue;
        }
        let wind = globals.wx[13].zw;
        // How far up it goes (cm). It leaves the crater as wide as its floor, and leans over as it rises.
        let size = mix(0.9e5, 3.4e5, smoothstep(0.1, 1.0, fire));
        let middle = foot.xyz + vec3<f32>(wind.x * 0.95 * size, 0.75 * size, wind.y * 0.95 * size);
        let along = dot(middle, rd);
        let off2 = dot(middle, middle) - along * along;
        let reach = 1.55 * size;
        if (off2 > reach * reach) {
            continue;
        }
        let half = sqrt(reach * reach - off2);
        let from_t = max(along - half, 0.0);
        let to_t = min(along + half, dist);
        if (to_t <= from_t) {
            continue;
        }
        let dt = (to_t - from_t) / f32(SMOKE_STEPS);
        let rise = globals.clock.x / CLOCK_TURN;
        var through = 1.0;
        var light = vec3<f32>(0.0);
        let sky_up = plain_sky(vec3<f32>(0.0, 1.0, 0.0), false);
        let sun_c = sun_color() * globals.wx[3].w;
        let ash = mix(vec3<f32>(0.82, 0.84, 0.86), vec3<f32>(0.34, 0.31, 0.30), smoothstep(0.4, 0.9, fire));
        for (var i = 0; i < SMOKE_STEPS; i++) {
            let t = from_t + (f32(i) + jitter) * dt;
            let p = rd * t - foot.xyz;
            let y = p.y / size;
            if (y < 0.0 || y > 1.9) {
                continue;
            }
            let axis = wind * size * 0.62 * pow(y, 1.5);
            let r = min(foot.w * 0.45, 0.2 * size) + size * 0.30 * y;
            let aside = (p.xz - axis) / r;
            let away = length(aside);
            if (away > 1.5) {
                continue;
            }
            let q = vec3<f32>(p.x, p.y, p.z) / (0.62 * size);
            let wide = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x - wind.x * 10.0 * rise, q.y - 28.0 * rise, q.z - wind.y * 10.0 * rise), 0.0).r;
            let small = textureSampleLevel(cloud_tex, detail_sampler, vec3<f32>(q.x * 3.1, q.y * 3.1 - 110.0 * rise, q.z * 3.1), 0.0).r;
            let n = 0.6 * wide + 0.4 * small;
            let much = smoothstep(0.10, 0.55, 1.0 - away + 1.5 * (n - 0.62)) * (1.0 - smoothstep(0.8, 1.7, y + 0.5 * (0.5 - n)));
            if (much <= 0.0) {
                continue;
            }
            let a = 1.0 - exp(-much * dt / size * mix(5.0, 22.0, fire));
            // (Lit on the sun's side, and in the folds darker.)
            let side = clamp(0.5 + 0.5 * dot(normalize(vec3<f32>(aside.x, 0.35, aside.y)), globals.sun.xyz) * min(away * 1.6, 1.0), 0.0, 1.0);
            var l = ash * (sun_c * (0.10 + 0.52 * side * side) + sky_up * (0.55 + 0.45 * y)) * mix(0.62, 1.1, n);
            // The lava in the crater lights it from below.
            l += vec3<f32>(2.2, 0.55, 0.10) * smoothstep(0.85, 1.0, fire) * exp(-y * 9.0) * mix(1.0, 0.25, daylight());
            light += through * a * l;
            through *= 1.0 - a;
            if (through < 0.02) {
                break;
            }
        }
        if (through < 1.0) {
            c = c * through + fogged(light / (1.0 - through), rd, max(along, 0.0)) * (1.0 - through);
        }
    }
    return c;
}
