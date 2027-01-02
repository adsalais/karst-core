// The light: the sun or the moon, the sky, the air between, and what
// they give a surface. (seasons.wgsl comes before this file.)

// Colour and strength of the main light: the sun by day, the moon at night.
fn sun_color() -> vec3<f32> {
    let s = globals.sun.y;
    if (globals.light.x > 0.5) {
        // (By how much of its face is lit: a thin crescent gives hardly any light.)
        return vec3<f32>(0.11, 0.15, 0.26) * 0.8 * smoothstep(-0.03, 0.15, s) * (0.04 + 0.96 * pow(globals.sky[0].w, 1.5));
    }
    // (In the cold half of the year the sun stays low and its light golden
    // for longer, and it is a little weaker.)
    let tint = mix(vec3<f32>(1.0, 0.45, 0.2), vec3<f32>(1.0, 0.91, 0.74), smoothstep(0.0, 0.45 + 0.35 * globals.light.w, s));
    return tint * 3.2 * globals.light.z * smoothstep(-0.03, 0.08, s);
}

// How much of the day it is, 0 to 1, by the sun's own height (even when the moon is the light).
fn daylight() -> f32 {
    return smoothstep(-0.15, 0.35, globals.light.y);
}

const STARLIGHT: f32 = 12.0;   // see `plain_sky`
// The plain sky in direction `d`: deep blue overhead, pale haze at the
// horizon, warm near a low sun, nearly black at night. What the sun's
// disc, the moon and the stars are drawn over (sky.wgsl), and, with
// `as_light`, what lights the ground. Under a closed deck of cloud it is
// the deck's underside. The clouds proper are drawn over this (`clouds`
// in sky.wgsl): this is what shows between them. From Karst.
fn plain_sky(d: vec3<f32>, as_light: bool) -> vec3<f32> {
    let sun_h = globals.light.y;
    let up = max(d.y, 0.0);
    // (Painted-background palette: a strong cobalt that pales to a light
    // blue, not to white, so snow stands out against it.)
    let zenith = vec3<f32>(0.035, 0.14, 0.58);
    let horizon = mix(vec3<f32>(0.95, 0.62, 0.38), vec3<f32>(0.42, 0.64, 0.95), smoothstep(0.0, 0.5, sun_h));
    // (Over wet warm land the blue is pale and milky, in a desert deep overhead and the colour of sand low down.)
    let wet_air = max(globals.wx[11].w, 0.0);
    let dry_air = max(-globals.wx[11].w, 0.0);
    let day_part = smoothstep(0.0, 0.5, sun_h);
    let top = mix(mix(zenith, vec3<f32>(0.065, 0.21, 0.62), 0.7 * wet_air), vec3<f32>(0.030, 0.115, 0.50), 0.7 * dry_air);
    let rim = mix(mix(horizon, vec3<f32>(0.60, 0.79, 0.95), 0.6 * wet_air * day_part), vec3<f32>(0.66, 0.72, 0.84), 0.5 * dry_air * day_part);
    var c = mix(rim, top, pow(up, 0.42));
    if (d.y < 0.0) {
        c = mix(rim, vec3<f32>(0.28, 0.27, 0.25), clamp(-d.y * 5.0, 0.0, 1.0));
    }
    // Under a closed deck the sky is its underside: grey, a little lighter
    // toward the horizon, about as bright as the blue was (a grey day is
    // not a dark one), darker under rain cloud and much darker under a storm.
    let closed = smoothstep(0.55, 0.97, globals.wx[0].x);
    let grey = mix(vec3<f32>(0.40, 0.43, 0.48), vec3<f32>(0.56, 0.58, 0.60), pow(1.0 - up, 3.0)) * mix(1.0, 0.62, globals.wx[0].y) * mix(1.0, 0.42, globals.wx[4].y);
    c = mix(c, grey, closed);
    // (The night sky is a little lighter under a full moon.)
    let moon_up = globals.sky[0].w * smoothstep(-0.05, 0.2, globals.sky[3].y);
    var dark = 0.012 * (1.0 + 0.6 * moon_up);
    if (as_light) {
        // As a light on the ground, a night sky gives twelve times what
        // it shows: the eye sees its way by starlight though the sky
        // looks black. So the land keeps its shapes on the darkest nights
        // and the sky stays dark. (Karst gives that only when no moon is
        // up, and under a moon what the sky shows: as the moon set, the
        // land went dark and then light again, lit another way. The
        // three colours of a picture added, on average, at 22 h, at
        // midnight as a half moon sets, and at 1 h: 33, 11, 31 that way;
        // 55, 39, 31 this way.)
        dark *= STARLIGHT;
    }
    c *= mix(dark, 1.0, daylight());
    // Glow around the sun (not through a closed deck).
    let sd = max(dot(d, globals.sun.xyz), 0.0);
    return c + sun_color() * (0.045 * pow(sd, 8.0) + 0.22 * pow(sd, 64.0)) * (1.0 - 0.7 * up) * (1.0 - closed);
}

// The camera's height above the lake.
fn cam_alt() -> f32 {
    return globals.clock.z;
}

// What is seen of `L`, `dist_cm` away toward `rd`, through the air: the
// blue of distance, more of it in the low air, and the haze (`hazed`).
// (`AIR_REACH`: the cm over which low air takes on most of the blue; `AIR_TOP`: how high it is, thinning out by e.)
fn fogged(L: vec3<f32>, rd: vec3<f32>, dist_cm: f32) -> vec3<f32> {
    let mid_alt = max(cam_alt() + 0.5 * rd.y * dist_cm, 0.0);
    // (The air of a frost is clear, that of a rainforest is not.)
    let thick = 1.0 + 0.45 * max(globals.wx[11].w, 0.0) - 0.30 * globals.wx[12].x;
    let depth = thick * dist_cm / AIR_REACH * (0.35 + 1.0 * exp(-mid_alt / AIR_TOP));
    // The air's own colour: the blue of the sky a third of the way up in
    // that direction (so it follows the hour), deepened toward violet.
    // (The sky behind it, at the horizon or above.)
    let behind = normalize(vec3<f32>(rd.x, max(rd.y, 0.0), rd.z) + vec3<f32>(0.0, 1e-4, 0.0));
    let flat = normalize(vec3<f32>(rd.x, 0.0, rd.z) + vec3<f32>(1e-5, 0.0, 0.0));
    let blue = plain_sky(normalize(flat + vec3<f32>(0.0, 0.45, 0.0)), false) * mix(mix(vec3<f32>(0.55, 0.66, 1.0), vec3<f32>(0.74, 0.86, 0.96), max(globals.wx[11].w, 0.0)), vec3<f32>(0.86, 0.74, 0.84), max(-globals.wx[11].w, 0.0));
    let air = mix(blue, plain_sky(behind, false), 1.0 - exp(-depth * 0.22));
    return hazed(mix(air, L, exp(-depth)), rd, dist_cm);
}

// How much of a medium that thins out with height (by e every `h` cm) a ray
// passes through: from height `a0`, climbing `dy` per cm, over `dist` cm.
fn through_layer(a0: f32, dy: f32, dist: f32, h: f32) -> f32 {
    let k = dy * dist / h;
    // (1 - exp(-k)) / k, also right for a level ray (k near 0) and bounded for a steeply falling one.
    let part = select((1.0 - exp(-k)) / k, 1.0 - 0.5 * k, abs(k) < 1e-3);
    return exp(-max(a0, 0.0) / h) * dist * min(part, 60.0);
}

// Fog, the haze of falling rain, and mist over the low ground, between the
// eye and something `dist_cm` away (the sky: a large number). All three
// lie low and thin out with height: fog and rain haze over 300 m, mist
// over 25 m. So a mountain top stands clear of the mist, a view down into
// the valley shows it as a white floor, and the sky straight up is hidden
// by thick fog only.
const FOG_TOP: f32 = 30000.0;
const MIST_TOP: f32 = 2500.0;
const DUST_TOP: f32 = 90000.0;
fn hazed(L: vec3<f32>, rd: vec3<f32>, dist_cm: f32) -> vec3<f32> {
    let fog = globals.wx[0].z;
    let mist = globals.wx[0].w;
    if (fog + mist + globals.wx[10].y <= 0.001) {
        return L;
    }
    // (Over the valleys here, not over the sea: in the mountains there was never any.)
    let a0 = cam_alt() - globals.wx[10].z;
    let dist = min(dist_cm, 6.0e6);
    // The dust that the wind lifts from a desert stands higher than fog.
    let dusty = globals.wx[10].y * globals.wx[10].y * 5.0e-6 * through_layer(a0, rd.y, dist, DUST_TOP);
    let od = dusty + fog * fog * 5.0e-4 * through_layer(a0, rd.y, dist, FOG_TOP) + mist * select(1.0, mist, GENERATED) * 2.2e-4 * through_layer(a0, rd.y, dist, MIST_TOP);
    let c = haze_light(rd);
    return mix(c * mix(vec3<f32>(1.0), vec3<f32>(1.02, 0.74, 0.46), dusty / max(od, 1e-6)), L, exp(-od));
}

// The light that fog and haze send toward the eye from `rd`.
fn haze_light(rd: vec3<f32>) -> vec3<f32> {
    // Lit by the whole sky, and by the sun as far as the clouds let it
    // through; brighter toward the sun.
    let toward = max(dot(rd, globals.sun.xyz), 0.0);
    // (Half way from the zenith's colour to grey: droplets scatter all colours alike, and blue sky alone made it violet at dawn.)
    let zenith = plain_sky(vec3<f32>(0.0, 1.0, 0.0), false) * 1.15;
    return mix(zenith, vec3<f32>(dot(zenith, vec3<f32>(0.25, 0.6, 0.15))), 0.5) + sun_color() * globals.wx[3].w * (0.10 + 0.35 * toward * toward);
}


// (Half the light, then a curve that keeps the bright from burning out.)
const CONTRAST: f32 = 1.22;
fn shown(c: vec3<f32>) -> vec3<f32> {
    if (GENERATED) {
        // (With more between light and dark, as a film has: the plain curve made a sunny land look hazy.)
        let x = pow(max(c * 0.5, vec3<f32>(0.0)) * 4.0, vec3<f32>(CONTRAST)) * 0.30;
        return x / (1.0 + x);
    }
    return c * 0.5 / (1.0 + c * 0.5);
}

// The light that is shown as `d` (not quite to white, where it has no end).
fn unshown(d: vec3<f32>) -> vec3<f32> {
    let c = min(d, vec3<f32>(0.98));
    if (GENERATED) {
        return pow(c / (1.0 - c) / 0.30, vec3<f32>(1.0 / CONTRAST)) * 0.5;
    }
    return 2.0 * c / (1.0 - c);
}

// How much of the main light the land around sends back onto the ground
// (see `lit`). The sky's own light is less than half the plain tint the
// ground had before there was a sky (0.11, 0.23, 0.66 against 0.30, 0.50,
// 0.85 under the default sun): with it alone the unlit side of every
// grain of the ground was darker, the grain stood out more, and the
// ground shimmered more under a moving camera. Pixels changing by more
// than 24 levels for a step of 3.5 cm, in two views: 86 795 and 7 841
// with the sky's light alone; 64 876 and 5 717 with this; 62 998 and
// 5 582 before there was a sky.
const SENT_BACK: f32 = 0.2;

// How rough the ground is, dry (chalky: it has no shine of its own
// here) and soaked. 1 would be chalk, 0 a mirror.
const DRY_ROUGH: f32 = 0.85;
const WET_ROUGH: f32 = 0.32;

// The sun's glint on a surface facing `n`, seen from `v`, the sun toward
// `l` (GGX, not a metal; with the share of the sun's light that falls on
// it). From Karst.
fn sun_glint(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32) -> f32 {
    let ndl = dot(n, l);
    let ndv = max(dot(n, v), 1e-3);
    if (ndl <= 0.0) {
        return 0.0;
    }
    let h = normalize(v + l);
    let ndh = max(dot(n, h), 0.0);
    let a = rough * rough;
    let a2 = a * a;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    let spread = a2 / (3.14159265 * d * d);
    let seen = 0.5 / (ndl * sqrt(ndv * ndv * (1.0 - a2) + a2) + ndv * sqrt(ndl * ndl * (1.0 - a2) + a2));
    return spread * seen * (0.04 + 0.96 * pow(1.0 - max(dot(v, h), 0.0), 5.0)) * ndl * 3.14159265;
}

// The light off a surface of colour `colour` facing `n` that gets
// `sunlight` of the main light (0 to 1). `relief`: the way its finer
// relief faces there (`n` where there is none).
fn lit(colour: vec3<f32>, n: vec3<f32>, relief: vec3<f32>, sunlight: f32, open: f32) -> vec3<f32> {
    return lit_by(colour, sunlight, open * sky_on(n, relief));
}

// The light off a surface of colour `colour` that gets `sunlight` of the
// main light and `sky` of the sky's (`sky_on`, and how open it is).
fn lit_by(colour: vec3<f32>, sunlight: f32, sky: f32) -> vec3<f32> {
    // The sky's light is a plain tint: the sky overhead and the sky low
    // down away from the sun, half and half, more of it on what faces up.
    let low = normalize(vec3<f32>(-globals.sun.x, 0.3, -globals.sun.z));
    let sky_light = 0.5 * (plain_sky(vec3<f32>(0.0, 1.0, 0.0), true) + plain_sky(low, true));
    // And the light the land around sends back, which nothing here
    // traces: a share of the main light, by how high it stands and how
    // much of it the clouds let through.
    let sent_back = sun_color() * max(globals.sun.y, 0.0) * globals.wx[3].w * SENT_BACK;
    return colour * (sun_color() * sunlight + (sky_light + sent_back) * sky);
}

// How much of the sky's light falls on a surface facing `n`, its finer
// relief facing `relief` (0 to 1.6): more on what faces up.
fn sky_on(n: vec3<f32>, relief: vec3<f32>) -> f32 {
    // The relief shows in the shade too: the sky is brighter on the
    // sun's side, and so is the land that sends light back, so that
    // light comes more from half way between the zenith and the sun,
    // and falls on the relief by how it faces that way. (It fell on
    // the surface alone:
    // in a shadow every grain of the ground, every ridge of a bark, had
    // the same light, and the texture went flat.)
    let lighter = normalize(globals.sun.xyz * sign(globals.sun.y) + vec3<f32>(0.0, 1.0, 0.0));
    // (More or less by how much more the relief faces that way than
    // the surface, which leaves a surface's light what it was whichever
    // way it faces. As a share, as for the sun, a trunk's far side was
    // darker all over.)
    let grain = clamp(1.0 + dot(relief - n, lighter), 0.4, 1.6);
    // (And what faces away from there gets less of it: a trunk's far side is darker.)
    let side = mix(0.7, 1.0, smoothstep(-0.3, 0.7, dot(n, lighter)));
    // (Under a roof there is what the ground sends back: with none, the roofs of cliffs were holes of black.)
    return (0.5 + 0.5 * n.y + 0.24 * max(-n.y, 0.0)) * grain * side;
}

// The colour shown of that surface, `far` cm away toward `toward`.
fn shade(colour: vec3<f32>, n: vec3<f32>, sunlight: f32, far: f32, toward: vec3<f32>) -> vec3<f32> {
    return shown(fogged(lit(colour, n, n, sunlight, 1.0), toward, far));
}
