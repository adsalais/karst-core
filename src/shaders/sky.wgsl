// The sky as it is seen: the plain sky (octree.wgsl) with the sun's disc,
// the moon, the stars, the Milky Way and the shooting stars over it. From
// Karst, without its weather. (materials.wgsl comes before this file.)

// The noise Karst's clouds are carved from (clouds.rs): here the Milky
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

// The sky toward `d`, as a pixel shows it.
fn sky_seen(d: vec3<f32>) -> vec3<f32> {
    var c = plain_sky(d, false) + night_sky(d, daylight(), 1.0).rgb;
    // The sun's disc.
    if (dot(d, globals.sun.xyz) > 0.99965 && globals.light.x < 0.5) {
        c += sun_color() * 30.0;
    }
    return c;
}
