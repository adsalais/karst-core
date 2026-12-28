// The surface of the sea and the lakes: what it mirrors, and what is seen
// through it. light.wgsl has lit the bed as water lets it be seen, and
// this pass draws the surface over it, on the pixels water_seen.wgsl found
// water in. (materials.wgsl, sky.wgsl and light.wgsl come before this
// file.) The ripples are Karst's, as are the reasons for their sizes.

// What the muddiest water sends back of the light: the dark green of a great river of the plains, a little browner than the Seine's. (Brown as mud is, it looked dirty.)
const MUD_COLOUR: vec3<f32> = vec3<f32>(0.078, 0.100, 0.055);
// Where the surface mirrors less than this, no ray is sent for the land in it: only the sky's is worked out.
const FAINT: f32 = 0.035;

@group(2) @binding(0) var behind: texture_2d<f32>;   // the picture without the surface

// One field of ripples: its slope (x, z) at `w` (cm). Its crests lie
// across `dir`, `size.x` cm from one to the next and `size.y` cm long, they
// run along `dir` at `run` cm/s, and change shape in `life` parts of time.
fn ripple_field(w: vec2<f32>, dir: vec2<f32>, size: vec2<i32>, run: f32, life: i32) -> vec2<f32> {
    let now = globals.clock.x;
    let q = vec3<f32>(dot(w, dir) - run * now, now * 22.0, dot(w, vec2<f32>(-dir.y, dir.x)));
    let sc = vec3<i32>(size.x, life, size.y);
    let e = vec2<f32>(size) * 0.3;
    let v0 = vnoise3(vec3<i32>(0), q, sc);
    let d = vec2<f32>(vnoise3(vec3<i32>(0), q + vec3<f32>(e.x, 0.0, 0.0), sc) - v0, vnoise3(vec3<i32>(0), q + vec3<f32>(0.0, 0.0, e.y), sc) - v0);
    return dir * d.x + vec2<f32>(-dir.y, dir.x) * d.y * f32(size.x) / f32(size.y);
}

// Which way the surface faces at a place in the world, `t` cm from the eye
// that looks at it along `rd`. Ripples smaller than the strip of water a
// pixel sees are left out, and all of them flatten with distance: drawn
// smaller than a pixel they flicker, and a far lake lies still.
fn water_faces(base: vec3<i32>, local: vec3<f32>, t: f32, rd: vec3<f32>) -> vec3<f32> {
    let flat = (1.0 - smoothstep(2500.0, 12000.0, t)) / (1.0 + (t / 4000.0) * (t / 4000.0));
    if (flat <= 0.0) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    // (By the place within 5 km: further, its cm are lost in 32 bits.)
    let w = vec2<f32>(base.xz & vec2<i32>((1 << 19u) - 1)) + local.xz;
    let strip = t * globals.up.w / max(abs(rd.y), 0.02);
    var g = vec2<f32>(0.0);
    let f0 = 1.0 - smoothstep(0.25, 1.0, strip / 26.0);
    if (f0 > 0.0) {
        g += ripple_field(w, vec2<f32>(0.999, -0.052), vec2<i32>(26, 38), 30.0, 80) * 0.8 * f0;
        g += ripple_field(w, vec2<f32>(0.139, 0.990), vec2<i32>(31, 44), 26.0, 95) * 0.7 * f0;
    }
    let f1 = 1.0 - smoothstep(0.25, 1.0, strip / 83.0);
    if (f1 > 0.0) {
        g += ripple_field(w, vec2<f32>(0.545, 0.839), vec2<i32>(83, 120), 40.0, 200) * 0.9 * f1;
    }
    let f2 = 1.0 - smoothstep(0.25, 1.0, strip / 310.0);
    if (f2 > 0.0) {
        g += ripple_field(w, vec2<f32>(0.891, 0.454), vec2<i32>(310, 420), 55.0, 400) * 0.45 * f2;
    }
    // (Gusts ruffle it in patches.)
    g *= 0.35 + 1.1 * smoothstep(0.3, 0.7, vnoise(base * vec3<i32>(1, 0, 1), vec3<f32>(local.x + 40.0 * globals.clock.x, 0.0, local.z), 2300));
    return normalize(vec3<f32>(-g.x * 0.22 * flat, 1.0, -g.y * 0.22 * flat));
}

// The ring whose cells the rays from a place `far` cm off begin in.
fn ring_at(far: f32) -> u32 {
    var ring = 0u;
    while (ring + 1u < RINGS && far > globals.eye_in_window[ring].w * 0.95) {
        ring += 1u;
    }
    return ring;
}

// The colour of the land a mirrored ray met, `far` cm on from the water.
// It is that of the picture where that place is seen in it, and is worked
// out more plainly where it is not.
fn mirrored_land(p: vec3<f32>, hit: Hit, dir: vec3<f32>, far: f32) -> vec3<f32> {
    let clip = globals.view_proj * vec4<f32>(p, 1.0);
    let cell = f32(1u << hit.ring);
    if (clip.w > 0.0) {
        let res = vec2<f32>(textureDimensions(place));
        let px = (clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5) * res;
        if (all(px >= vec2<f32>(0.0)) && all(px < res)) {
            let seen = textureLoad(place, vec2<i32>(px), 0);
            let off = seen.xyz - p;
            if (seen.w > 0.0 && dot(off, off) < pow(4.0 * cell + 0.01 * length(p), 2.0) && textureLoad(water_map, vec2<i32>(px), 0).x == 0.0) {
                return unshown(textureLoad(behind, vec2<i32>(px), 0).rgb) / exposure();
            }
        }
    }
    let ring = hit.ring;
    let base = globals.window[ring].xyz * i32(CHUNK * cell);
    let here = globals.eye_in_window[ring].xyz * cell + p;
    var n = hit.normal;
    if (hit.cell != NO_CELL) {
        n = normalize(plane(hit.cell).xyz);
    }
    let spot = biome_place(base, here);
    find_rock(spot);
    let colour = mix(rock_tone, biome_colour(0, spot), smoothstep(0.70, 0.85, n.y));
    return fogged(lit_by(colour, max(dot(n, globals.sun.xyz), 0.0) * cloud_shadow(p.xz, cam_alt() + p.y), sky_on(n, n)), dir, far);
}

// What is seen with the eye in the water, the surface `t` cm off (0: none that way).
// Above is the world in a window some 97 degrees wide, bent by the ripples; round it the surface is a mirror of the deep.
fn from_within(px: vec2<i32>, at_px: vec2<f32>, rd: vec3<f32>, t: f32) -> vec3<f32> {
    let base = globals.window[0].xyz * i32(CHUNK);
    let eye = globals.eye_in_window[0].xyz;
    let mud = mud_at(base, eye);
    let takes = water_takes(mud);
    let lit = sun_color() * max(globals.sun.y, 0.0) * 0.5 * cloud_shadow(vec2<f32>(0.0), cam_alt()) + plain_sky(vec3<f32>(0.0, 1.0, 0.0), true) * 0.8;
    // (Darker as one goes deeper and looks down.)
    let murk = mix(water_colour(base, eye), MUD_COLOUR, smoothstep(0.05, 0.75, mud)) * lit * exp(-globals.dived.x * takes * 0.6) * (1.0 + 0.6 * rd.y);
    let behind_here = unshown(textureLoad(behind, px, 0).rgb) / exposure();
    if (t <= 0.0) {
        // (Of the bed light.wgsl has taken away what the water does.)
        let bed = textureLoad(place, px, 0);
        let path = select(length(bed.xyz), 1.0e6, bed.w == 0.0);
        return shown(exposure() * (behind_here + murk * (1.0 - exp(-path * takes))));
    }
    let n = water_faces(base, eye + rd * t, t, rd);
    // (The picture itself, looked up aside by as much as the ripples tilt.)
    let res = vec2<f32>(textureDimensions(place));
    let tilt = n - vec3<f32>(0.0, 1.0, 0.0);
    let aside = vec2<f32>(dot(tilt, normalize(globals.right.xyz)), -dot(tilt, normalize(globals.up.xyz))) * 0.25 * res.y;
    let q = clamp(vec2<i32>(at_px + aside), vec2<i32>(0), vec2<i32>(res) - 1);
    var above = behind_here;
    if (textureLoad(water_map, q, 0).x > 0.0) {
        above = unshown(textureLoad(behind, q, 0).rgb) / exposure();
    }
    let c = mix(murk * 1.3, above, 0.12 + 0.86 * smoothstep(0.52, 0.80, dot(rd, n)));
    let through = exp(-t * takes);
    return shown(exposure() * (c * through + murk * (1.0 - through)));
}

@fragment
fn fs_over(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(fc.xy);
    let t = textureLoad(water_map, px, 0).x;
    if (t <= 0.0 && globals.dived.x == 0.0) {
        discard;
    }
    let across = fc.xy / vec2<f32>(textureDimensions(place)) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0) - vec2<f32>(globals.forward.w, globals.right.w);
    let rd = normalize(globals.forward.xyz + globals.right.xyz * across.x + globals.up.xyz * across.y);
    if (globals.dived.x > 0.0) {
        return vec4<f32>(from_within(px, fc.xy, rd, t), 1.0);
    }
    let at = rd * t;
    let bed = textureLoad(place, px, 0);
    let path = select(length(bed.xyz) - t, 1.0e6, bed.w == 0.0);
    let ring = ring_at(t);
    let cell = f32(1u << ring);
    let base = globals.window[ring].xyz * i32(CHUNK * cell);
    let here = globals.eye_in_window[ring].xyz * cell + at;
    let n = water_faces(base, here, t, rd);
    // What lies under it.
    let sun = sun_color();
    let sunny = cloud_shadow(at.xz, cam_alt() + at.y);
    let overhead = plain_sky(vec3<f32>(0.0, 1.0, 0.0), true);
    let mud = mud_at(base, here);
    let murk = mix(water_colour(base, here), MUD_COLOUR, smoothstep(0.05, 0.75, mud)) * (sun * max(globals.sun.y, 0.0) * 0.5 * sunny + overhead * 0.8);
    let through = exp(-path * water_takes(mud));
    let under = unshown(textureLoad(behind, px, 0).rgb) / exposure() + murk * (1.0 - through);
    // What it mirrors. (A ripple may not send the ray down into the water.)
    var dir = reflect(rd, n);
    dir = normalize(vec3<f32>(dir.x, max(dir.y, 0.004), dir.z));
    let low = pow(1.0 - max(dot(n, -rd), 0.0), 5.0);
    let mirrors = 0.02 + 0.98 * low;
    var ray: Hit;
    ray.t = -1.0;
    if (mirrors > FAINT) {
        ray = trace(at + vec3<f32>(0.0, 2.0 * cell, 0.0), dir, ring, REACH, 0.0, false, 0u, 0.0, 0.0);
    }
    var image = vec3<f32>(0.0);
    var glint = 0.0;
    if (ray.t >= 0.0) {
        image = mirrored_land(at + dir * ray.t, ray, dir, ray.t);
    } else {
        image = plain_sky(dir, false);
        let cl = clouds(at.xz, cam_alt() + at.y, dir, 1.0e9, 12, pixel_jitter(fc.xy));
        image = image * cl.a + cl.rgb;
        glint = sunny * cl.a;
    }
    // (At its very edge it thins out to nothing: a soft line where it meets the ground.)
    let shore = smoothstep(0.0, 6.0, path);
    var c = mix(under, image, mirrors * shore);
    if (glint > 0.0) {
        // (Far off the ripples are not drawn one by one: the sun's path on them is as wide as they would make it.)
        let rough = mix(0.14, 0.24, smoothstep(500.0, 12000.0, t));
        c += sun * glint * min(sun_glint(n, -rd, globals.sun.xyz, rough), 5.0) * shore;
    }
    return vec4<f32>(struck(shown(exposure() * under_clouds(fogged(c, rd, t), rd, t, fc.xy)), rd, t), 1.0);
}
