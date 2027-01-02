// The surface of the sea and the lakes: what it mirrors, and what is seen
// through it. light.wgsl has lit the bed as water lets it be seen, and
// this pass draws the surface over it, on the pixels water_seen.wgsl found
// water in. (materials.wgsl, sky.wgsl and light.wgsl come before this
// file.) The ripples are Karst's, as are the reasons for their sizes.

// What the muddiest water sends back of the light: the dark green of a great river of the plains, a little browner than the Seine's. (Brown as mud is, it looked dirty.)
const MUD_COLOUR: vec3<f32> = vec3<f32>(0.078, 0.100, 0.055);
// Where the surface mirrors less than this, no ray is sent for the land in it: only the sky's is worked out.
const FAINT: f32 = 0.035;
// How much the water must mirror for a ray through the octrees: from the first on it fades in.
const PLAIN: vec2<f32> = vec2<f32>(0.08, 0.14);

@group(2) @binding(0) var behind: texture_2d<f32>;   // the picture without the surface

@group(2) @binding(1) var flow_map: texture_2d<f32>;   // how a river's surface leans (x, z), how white it is, how much of it there is (river_seen.wgsl)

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

// From where on a ray from the water may meet land (cm along it), by the highest there is round each place; -1: it goes to the sky.
// (On the open sea nearly all do, and to find that out through the octrees took three quarters of all that mirroring cost.)
fn land_from(at: vec3<f32>, dir: vec3<f32>) -> f32 {
    if (!GENERATED) {
        return 0.0;
    }
    let up = cam_alt() + at.y;
    let level = max(length(dir.xz), 1e-3);
    // Eight looks a cell of the map apart, then five as far apart as the wider of its two heights is told.
    for (var k = 0; k < 13; k++) {
        let wide = k >= 8;
        let apart = select(262144.0, 5.0 * 262144.0, wide) / level;
        let begins = select(f32(k) * apart, 8.0 * 262144.0 / level + f32(k - 8) * apart, wide);
        let high = sky_at(at.xz + dir.xz * (begins + 0.5 * apart), 2);
        let top = select(high.x, high.y, wide) * 1.0e5;
        // (None over open water: the hollows of the waves are under the sea's level.)
        if (top > 0.0 && up + dir.y * begins < top) {
            return begins;
        }
    }
    return -1.0;
}

// What a ray from the water meets, as far as the picture tells: x: how far on (cm), y: 1 it is what the pixel `zw` shows, 0 the sky, -1 unknown, from `x` on.
// (Rays through the octrees for all that water mirrors took up to 7 ms a frame. Most of it stands in the picture already.)
fn seen_mirrored(at: vec3<f32>, dir: vec3<f32>, looks: i32) -> vec4<f32> {
    let c0 = globals.view_proj * vec4<f32>(at, 1.0);
    let c1 = globals.view_proj * vec4<f32>(dir, 0.0);
    // (Toward the eye the picture has the wrong side of things.)
    if (c1.w <= 0.02 || c0.w <= 0.0) {
        return vec4<f32>(0.0, -1.0, 0.0, 0.0);
    }
    let res = vec2<f32>(textureDimensions(place));
    let a = c0.xy / c0.w;
    let b = c1.xy / c1.w;
    // (It ends where it leaves the picture.)
    let way = b - a;
    let room = (sign(way) * 0.995 - a) / select(way, vec2<f32>(1e-6), abs(way) < vec2<f32>(1e-6));
    let ends = clamp(min(room.x, room.y), 0.0, 1.0);
    var before = 0.0;
    for (var k = 0; k <= looks; k++) {
        // (Even steps in the picture, as many for each pixel or there are dots, the last to its end. `u` 1 is endlessly far.)
        var u = min(ends * min((f32(k) + 0.5) / f32(looks), 1.0), 0.9999);
        var s = u * c0.w / ((1.0 - u) * c1.w);
        var px = vec2<i32>(((a + way * u) * vec2<f32>(0.5, -0.5) + 0.5) * res);
        var seen = textureLoad(place, px, 0);
        let far = length(at + dir * s);
        if (seen.w > 0.0 && length(seen.xyz) < far - 0.004 * far - 4.0 && s > 25.0 && textureLoad(water_map, px, 0).x == 0.0) {
            // Behind something: where did it go in, and is that it, or does it pass far behind?
            var lo = before;
            var hi = u;
            for (var j = 0; j < 8; j++) {
                u = 0.5 * (lo + hi);
                s = u * c0.w / ((1.0 - u) * c1.w);
                px = vec2<i32>(((a + way * u) * vec2<f32>(0.5, -0.5) + 0.5) * res);
                seen = textureLoad(place, px, 0);
                if (seen.w > 0.0 && length(seen.xyz) < length(at + dir * s)) {
                    hi = u;
                } else {
                    lo = u;
                }
            }
            u = hi;
            s = u * c0.w / ((1.0 - u) * c1.w);
            px = vec2<i32>(((a + way * u) * vec2<f32>(0.5, -0.5) + 0.5) * res);
            seen = textureLoad(place, px, 0);
            let off = length(at + dir * s) - length(seen.xyz);
            if (seen.w > 0.0 && off < 20.0 + 0.06 * length(seen.xyz) && textureLoad(water_map, px, 0).x == 0.0) {
                return vec4<f32>(s, 1.0, vec2<f32>(px));
            }
            return vec4<f32>(before * c0.w / ((1.0 - before) * c1.w), -1.0, 0.0, 0.0);
        }
        before = u;
    }
    if (ends < 1.0 && way.y > 0.0 && room.y <= room.x) {
        // It leaves by the top of the picture: where that shows the sky there is no land over it.
        let px = vec2<i32>(((a + way * ends) * vec2<f32>(0.5, -0.5) + 0.5) * res);
        if (textureLoad(place, px, 0).w == 0.0 && textureLoad(water_map, px, 0).x == 0.0) {
            return vec4<f32>(1.0e9, 0.0, 0.0, 0.0);
        }
    }
    if (ends < 1.0) {
        return vec4<f32>(before * c0.w / ((1.0 - before) * c1.w), -1.0, 0.0, 0.0);
    }
    return vec4<f32>(1.0e9, 0.0, 0.0, 0.0);
}
// (On water that is a clear mirror, and on rough water, whose image is `smeared` anyway.)
const LOOKS: vec2<f32> = vec2<f32>(18.0, 7.0);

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
    let bare = hit.cell != NO_CELL && cell_material(hit.cell) == ROCK;
    let colour = mix(rock_tone, cover_mean(spot), select(smoothstep(0.70, 0.85, n.y), 0.0, bare));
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
    let flow = textureLoad(flow_map, px, 0);
    var n = water_faces(base, eye + rd * t, t, rd);
    if (flow.w < 0.0) {
        n = normalize(vec3<f32>(-flow.x, 1.0, -flow.y));
    }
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

// The picture round the pixel that a mirrored ray met, over as much of it as waves of such slopes stretch it: up and down, as they do.
// (With the one pixel alone, rough water was a mirror as clear as glass.)
fn smeared(at: vec2<f32>, ruffled: f32, fc: vec2<f32>) -> vec3<f32> {
    let res = vec2<f32>(textureDimensions(place));
    let far = length(textureLoad(place, vec2<i32>(at), 0).xyz);
    let apart = min(1.2 * ruffled / globals.up.w, 0.07 * res.y) / 3.0;
    var sum = vec3<f32>(0.0);
    var all_ = 0.0;
    let by = fract(52.9829189 * fract(dot(fc, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    for (var k = -3; k <= 3; k++) {
        let q = vec2<i32>(at + vec2<f32>(0.35 * apart * by * f32(k), apart * (f32(k) + by)));
        if (q.y < 0 || q.x < 0 || q.x >= i32(res.x) || q.y >= i32(res.y)) {
            continue;
        }
        let there = textureLoad(place, q, 0);
        // (Not what stands before it, and not the water.)
        if (k != 0 && (textureLoad(water_map, q, 0).x != 0.0 || there.w > 0.0 && length(there.xyz) < 0.6 * far)) {
            continue;
        }
        let weight = f32(4 - abs(k));
        sum += weight * unshown(textureLoad(behind, q, 0).rgb);
        all_ += weight;
    }
    return sum / max(all_, 1.0) / exposure();
}

// From how much white on there is nothing else.
const WHITE: f32 = 0.93;

// White water, `at` from the camera: it takes in light all through, so it is bright on the side away from the sun too.
fn foam_lit(base: vec3<i32>, here: vec3<f32>, at: vec3<f32>, n: vec3<f32>, ring: u32, cell: f32, sunny: f32, river: bool, much: f32) -> vec3<f32> {
    // (What falls stands off its wall and throws spray into the sun: with none in the shadow of the wall, sheer parts were flat grey ribbons between white ones.)
    // (`much`: how much it falls there. By its slope alone, each lump of it that leaned back was black.)
    let falls = max(select(0.0, 1.0 - smoothstep(0.35, 0.80, n.y), river), much);
    // (Shadows in it are soft: through cells four times as wide the ray takes half the time.)
    // (Light goes from one drop to another in it: seen against the sun, or in the shade, it is never dark.)
    let toward = dot(n, globals.sun.xyz);
    var light = mix(0.35 + 0.65 * max(toward, 0.0), 0.50 + 0.50 * clamp((toward + 0.4) / 1.4, 0.0, 1.0), falls);
    if (globals.sun.y <= 0.0) {
        light = 0.0;
    } else if (trace(at + (3.0 * cell + 90.0 * much) * n + vec3<f32>(0.0, 6.0 * cell, 0.0), globals.sun.xyz, min(ring + 2u, RINGS - 1u), REACH, 0.0, false, 0u, 0.0, 0.0).t >= 0.0) {
        light *= 0.88 * falls;
    }
    let up = normalize(n + vec3<f32>(0.0, 1.0, 0.0));
    return lit_by(vec3<f32>(0.92, 0.90, 0.88), light * sunny, sky_on(up, up));
}

@fragment
fn fs_over(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    let px = vec2<i32>(fc.xy);
    var t = textureLoad(water_map, px, 0).x;
    if (t <= 0.0 && globals.dived.x == 0.0) {
        discard;
    }
    let across = fc.xy / vec2<f32>(textureDimensions(place)) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0) - vec2<f32>(globals.forward.w, globals.right.w);
    let rd = normalize(globals.forward.xyz + globals.right.xyz * across.x + globals.up.xyz * across.y);
    if (globals.dived.x > 0.0) {
        return vec4<f32>(from_within(px, fc.xy, rd, t), 1.0);
    }
    let bed = textureLoad(place, px, 0);
    var ruffled = textureLoad(water_map, px, 0).y;
    var flow = textureLoad(flow_map, px, 0);
    // (Of a river several numbers in one.)
    let river = select(vec4<f32>(0.0), river_told(ruffled), flow.w > 0.0 && flow.z >= 0.0);
    let falls = river.z;
    // (The strands of a fall that would lie in its wall lie on it.)
    if (falls > 0.0 && bed.w != 0.0) {
        t = min(t, length(bed.xyz) - 2.0);
    }
    let at = rd * t;
    // (A river may be drawn a little before ground that is nearer: river_seen.wgsl.)
    var path = max(select(max(length(bed.xyz) - t, 0.0), 1.0e6, bed.w == 0.0), 30.0 * falls);
    let ring = ring_at(t);
    let cell = f32(1u << ring);
    let base = globals.window[ring].xyz * i32(CHUNK * cell);
    let here = globals.eye_in_window[ring].xyz * cell + at;
    // (Of a river, river_seen.wgsl has drawn the waves.)
    // (Toward its mouth a river becomes the lake: `lake` of it is, and what differs between the two is mixed by that.)
    let told = flow_told(flow.w);
    let lake = told.y;
    // (How rough it runs is in the whole numbers of the third.)
    var rough = 0.0;
    if (flow.w > 0.0 && flow.z >= 0.0) {
        rough = floor(flow.z * 0.5) / 7.0;
        flow.z = clamp((flow.z - 14.0 * rough) / 0.98, 0.0, 1.0);
        // Fast water breaks on what stands in it: foam round the stones, along rocky shores and over shoals.
        // (Procedural Riverscapes, Peytavie and others, 2019: foam gathers at obstacles.)
        let deep = path * max(-rd.y, 0.05);
        // (Nearer torrent.wgsl knows where it does.)
        let near = smoothstep(0.45 * WAVES_TO, 0.9 * WAVES_TO, t) * (1.0 - smoothstep(4500.0, 9000.0, t));
        if (rough > 0.12 && near > 0.0) {
            let torn = 0.65 * vnoise3(base, here + vec3<f32>(0.0, 60.0 * globals.clock.x, 0.0), vec3<i32>(37, 60, 37)) + 0.35 * vnoise3(base, here + vec3<f32>(0.0, 80.0 * globals.clock.x, 0.0), vec3<i32>(13, 40, 13));
            let reach = 4.0 + 11.0 * rough;
            flow.z = max(flow.z, 0.75 * near * smoothstep(0.10, 0.45, rough) * smoothstep(0.0, 0.35, 1.0 - deep / reach + 1.1 * (torn - 0.62)));
        }
    }
    var n: vec3<f32>;
    let still = flow.z < 0.0;
    // (The sea and the lakes: sea_seen.wgsl has their waves.)
    let sea = flow.w < 0.0;
    if (sea) {
        n = normalize(vec3<f32>(-flow.x, 1.0, -flow.y));
        // (Of a slope that turns away from the eye nothing would be seen.)
        n = normalize(n - rd * max(dot(n, rd) + 0.02, 0.0));
    } else if (still) {
        // (Pools and creeks lie out of the wind.)
        n = normalize(water_faces(base, here, t, rd) + vec3<f32>(0.0, 3.0, 0.0));
    } else if (flow.w > 0.0) {
        // (Far off it lies on ground without a bed: as if it had one.)
        path = max(path, 120.0 * smoothstep(8000.0, 40000.0, t) * (1.0 - lake));
        n = vec3<f32>(-flow.x, 1.0, -flow.y);
        if (lake > 0.0) {
            let open = water_faces(base, here, t, rd);
            n += lake * vec3<f32>(open.x / open.y, 0.0, open.z / open.y);
        }
        n = normalize(n);
    } else {
        n = water_faces(base, here, t, rd);
    }
    // What lies under it.
    let sun = sun_color();
    let sunny = cloud_shadow(at.xz, cam_alt() + at.y);
    // (Nothing does that could be seen where it is all white, nor is anything mirrored there.)
    if (!sea && !still && flow.z > WHITE && lake == 0.0 && told.x > WHITE && path > 6.0) {
        let white = foam_lit(base, here, at, n, ring, cell, sunny, true, falls);
        return vec4<f32>(struck(shown(exposure() * under_clouds(fogged(white, rd, t), rd, t, fc.xy)), rd, t), 1.0);
    }
    let overhead = plain_sky(vec3<f32>(0.0, 1.0, 0.0), true);
    // (All that the maps of the biomes tell, asked for once: it took a quarter of this pass.)
    let lies = biome_place(base, here);
    let own = biome_colour(1, lies) * 0.45;
    let mud = mud_in(lies);
    let milk = select(milk_in(lies), 0.0, still);
    // (Of a river two numbers in one: `Flows` of river_seen.wgsl.)
    var air = 0.0;
    if (!sea) {
        if (flow.w > 0.0 && !still) {
            air = river.x;
            ruffled = river.y;
        } else {
            // On a lake the wind goes in gusts, and between them it lies still.
            let gusts = vnoise(base * vec3<i32>(1, 0, 1), vec3<f32>(here.x + 60.0 * globals.clock.x, 0.0, here.z), 4100);
            ruffled = select(0.030 + 0.085 * smoothstep(0.30, 0.75, gusts), 0.02, still);
        }
        // (The mud of a great river comes with boils and eddies, that leave no clear image.)
        ruffled *= 1.0 + 0.55 * smoothstep(0.08, 0.7, mud);
    }
    // (A river is that already where it runs into it: with two ways to reckon the light in it, one could see where each began.)
    let as_sea = select(select(0.0, lake, flow.w > 0.0 && !still), 1.0, sea);
    if (as_sea > 0.0 && !sea) {
        // (About what the sea has of waves that are too small to be drawn from there: sea_seen.wgsl.)
        ruffled = mix(ruffled, 0.07 + 0.10 * smoothstep(5000.0, 60000.0, t), as_sea);
    }
    // (Pools are brown with peat and what rots in them.)
    var tint = select(mix(own, MUD_COLOUR, smoothstep(0.05, 0.75, mud)), vec3<f32>(0.030, 0.022, 0.011), still);
    if (!still) {
        tint = mix(tint, vec3<f32>(0.10, 0.50, 0.42), milk);
    }
    var murk = tint * (sun * max(globals.sun.y, 0.0) * 0.5 * sunny + overhead * 0.8);
    if (as_sea > 0.0) {
        let of_river = murk;
        // (Light goes far under the water: what comes up in a cloud's shadow fell beside it. And air beaten into a rough sea makes it pale.)
        let rides = smoothstep(0.62, 1.0, globals.wx[6].x);
        murk = mix(tint, vec3<f32>(0.055, 0.082, 0.080), 0.75 * rides) * (sun * max(globals.sun.y, 0.0) * 0.6 * mix(0.45, 1.0, sunny) + overhead * 1.5);
        // The crests let the sun through where it stands behind them, and all of the sea lets some come back (as in Atlas, and those who took it from there).
        let high = select(0.5, clamp(-flow.w - 1.0, 0.0, 1.0), sea);
        let behind_ = pow(max(dot(rd, normalize(globals.sun.xyz + vec3<f32>(0.0, 0.15, 0.0))), 0.0), 4.0) * pow(0.5 - 0.5 * dot(globals.sun.xyz, n), 3.0);
        let clear = tint * vec3<f32>(1.0, 1.9, 1.6);
        murk += clear * sun * sunny * smoothstep(-0.02, 0.10, globals.sun.y) * (2.6 * smoothstep(0.45, 1.0, high) * behind_ + 0.25 * smoothstep(0.5, 1.0, high) * max(dot(n, -rd), 0.0));
        murk += clear * (overhead * 2.0 + 0.10 * sun * sunny) * smoothstep(0.55, 1.0, high);
        murk = mix(of_river, murk, as_sea);
    }
    var through = exp(-path * select(takes_of(own, milk, mud, select(1.0, lake, flow.w > 0.0)), PEATY, still));
    // (Air beaten into running water makes it pale and hides the bed.)
    if (air > 0.0) {
        let thick = 1.0 - exp(-path * 0.022 * air * air);
        murk = mix(murk, vec3<f32>(0.36, 0.52, 0.50) * (sun * max(globals.sun.y, 0.0) * 0.55 * sunny + overhead * 1.4), 0.85 * thick);
        through *= 1.0 - thick;
    }
    flow.w = told.x;
    // (Behind a fall all is wet, in its gaps too: dry there, they were brown panes.)
    let runs = max(flow.w, falls * river.w) * (1.0 - lake);
    if (flow.w > 0.0) {
        through = mix(vec3<f32>(1.0), through, flow.w);
    }
    // (Wet, and stirred.)
    let under = unshown(textureLoad(behind, px, 0).rgb) / exposure() * mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.61, 0.58), runs * max(smoothstep(0.0, 25.0, path), falls)) + murk * (1.0 - through);
    // What it mirrors. (A ripple may not send the ray down into the water.)
    var dir = reflect(rd, n);
    dir = normalize(vec3<f32>(dir.x, max(dir.y, 0.004), dir.z));
    // (Waves too small to be seen turn some of the surface to the eye: seen low it mirrors less, and higher up in the sky. Bruneton and others, 2010.)
    let low = pow(1.0 - max(dot(n, -rd), 0.0), 5.0 * exp(-2.69 * ruffled)) / (1.0 + 22.7 * pow(ruffled, 1.5));
    dir = normalize(dir + vec3<f32>(0.0, mix(0.8, 2.4, as_sea) * ruffled * (1.0 - max(dot(n, -rd), 0.0)), 0.0));
    // (What falls is torn, and no mirror.)
    var mirrors = (0.02 + 0.98 * low) * select(1.0, smoothstep(0.55, 0.9, n.y), flow.w > 0.0 && lake < 0.5);
    if (flow.w > 0.0) {
        // (Running water has all slopes in a pixel far off, and some of them mirror the sky: as black lines, rivers looked like roads.)
        // (Nor less of it as it becomes the sea, that has as much: between them it was a dark patch.)
        mirrors = max(mirrors, 0.33 * smoothstep(8000.0, 60000.0, t));
    }
    var ray: Hit;
    ray.t = -1.0;
    var told_by = vec4<f32>(0.0);
    // (How little the image is one that the eye would make out.)
    let dull = smoothstep(0.03, 0.09, ruffled) * (1.0 - as_sea);
    let plain = PLAIN + vec2<f32>(0.14 * dull);
    // (White and rough water mirrors nothing that one could make out.)
    if (mirrors * (1.0 - 0.8 * max(flow.z, 0.0)) > FAINT + max(0.20 * rough, 0.08 * dull)) {
        let land = land_from(at, dir);
        if (land >= 0.0) {
            told_by = seen_mirrored(at, dir, i32(mix(LOOKS.x, LOOKS.y, dull)));
        }
        // (Not where the mirror is so faint that the sky does as well.)
        if (told_by.y < 0.0 && mirrors > plain.x) {
            // (Through wider cells than the ground has here: a ripple bends it more than they are off.)
            told_by.x = max(told_by.x, land);
            let from_ = at + dir * told_by.x + vec3<f32>(0.0, 4.0 * cell, 0.0);
            ray = trace(from_, dir, min(ring_at(length(from_)) + 2u, RINGS - 1u), 0.5 * REACH, 0.0, false, 0u, 0.0, 0.0);
            ray.t = select(ray.t, ray.t + told_by.x, ray.t >= 0.0);
        }
    }
    var image = vec3<f32>(0.0);
    var glint = 0.0;
    if (told_by.y > 0.0) {
        image = smeared(told_by.zw, ruffled, fc.xy);
    } else if (ray.t >= 0.0) {
        image = mirrored_land(at + dir * ray.t, ray, dir, ray.t);
        if (mirrors < plain.y) {
            image = mix(plain_sky(dir, false), image, smoothstep(plain.x, plain.y, mirrors));
        }
    } else {
        image = plain_sky(dir, false);
        // (Each pixel its own steps, as in the sky, left combs on water that lies still.)
        // (And a rough or a far water shows no more than that there are clouds.)
        let near = (1.0 - smoothstep(60000.0, 160000.0, t)) * (1.0 - smoothstep(0.05, 0.08, ruffled));
        var cl = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        if (near < 1.0 || as_sea > 0.0) {
            cl = clouds_mirrored(at.xz, cam_alt() + at.y, dir, mix(0.08 + 0.5 * ruffled, 0.16, as_sea));
        }
        if (near > 0.0 && !sea) {
            cl = mix(cl, clouds(at.xz, cam_alt() + at.y, dir, 1.0e9, 16, 0.5), near * (1.0 - as_sea));
        }
        image = image * cl.a + cl.rgb;
        // (Torn water sparkled all over: points of white that came and went.)
        glint = sunny * cl.a * (1.0 - falls);
    }
    // (At its very edge it thins out to nothing: a soft line where it meets the ground.)
    var shore = smoothstep(0.0, 6.0, path);
    if (flow.w > 0.0) {
        shore = max(shore, smoothstep(3000.0, 20000.0, t)) * flow.w;
    }
    if (sea) {
        // (Seen low, even a film of water is long: by how deep it is.)
        shore = smoothstep(0.0, 4.0, path * max(-rd.y, 0.0) + 0.02 * max(path - 200.0, 0.0));
    }
    var c = mix(under, image, mirrors * shore);
    if (glint > 0.0) {
        // (Far off the ripples are not drawn one by one: the sun's path on them is as wide as they would make it.)
        let rough = clamp(sqrt(1.41 * ruffled), mix(mix(0.14, 0.24, smoothstep(500.0, 12000.0, t)), 0.12, as_sea), 0.62);
        c += sun * glint * min(sun_glint(n, -rd, globals.sun.xyz, rough), 5.0) * shore;
    }
    if (flow.z > 0.0) {
        if (sea) {
            let up = normalize(n + vec3<f32>(0.0, 1.0, 0.0));
            c = mix(c, lit_by(vec3<f32>(0.90, 0.91, 0.90), (0.35 + 0.65 * max(dot(n, globals.sun.xyz), 0.0)) * smoothstep(-0.02, 0.05, globals.sun.y) * sunny, sky_on(up, up)), flow.z * shore);
        } else {
            c = mix(c, foam_lit(base, here, at, n, ring, cell, sunny, flow.w > 0.0, falls), min(flow.z / WHITE, 1.0) * max(shore, 0.6 * flow.w));
        }
    }
    // Beside a marsh the lake has plants in its shallows: reeds by the shore, then leaves that float, in rafts of any shape, and open water further out.
    if ((flow.w == 0.0 || sea) && !still && path < 900.0 && t < 250000.0) {
        let lives = covers_at(lies);
        let marshy = smoothstep(0.08, 0.20, lives.mud) * smoothstep(0.19, 0.15, lives.earth.x) * smoothstep(-0.2, 0.3, f32(base.y - i32(WATER)) + here.y);
        let deep = path * max(-rd.y, 0.02);
        if (marshy > 0.02 && deep < 260.0) {
            let pixel = t * globals.up.w;
            let wide = spread_noise(base, here, 5300, 93u, pixel) + 0.6 * spread_noise(base, here, 1700, 94u, pixel);
            let small = spread_noise(base, here, 420, 95u, pixel);
            let sharp = mix(0.25, 0.03, 1.0 - smoothstep(40.0, 700.0, pixel));
            let grows = smoothstep(-sharp, sharp, 1.1 * wide + 0.35 * small + 0.30 - 0.62 * smoothstep(20.0, 230.0, deep)) * (1.0 - smoothstep(180.0, 255.0, deep));
            if (grows > 0.0) {
                // (Each leaf a disc, as wide as a hand, while it can be made out: the picture of stones is round enough.)
                let foot = foot_of(rd, t, vec3<f32>(0.0, 1.0, 0.0));
                let leaves = lying_ground(G_PEBBLES, base, here, foot, 410, 2900);
                let covered = mix(0.62, smoothstep(-0.14, -0.06, leaves.high), 1.0 - smoothstep(2.0, 14.0, pixel));
                let green = mix(vec3<f32>(0.062, 0.112, 0.026), vec3<f32>(0.150, 0.150, 0.052), clamp(0.35 + 1.3 * leaves.tone + 0.8 * small, 0.0, 1.0));
                c = mix(c, lit_by(green * (1.0 + 0.5 * leaves.tone), max(globals.sun.y, 0.0) * sunny, sky_on(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 1.0, 0.0))), marshy * grows * covered * 0.94);
            }
        }
    }
    // A lake freezes over where the winter's snow lies, from its shores in. (The sea and what runs stay open.)
    if (flow.w == 0.0 || sea || still) {
        let up = cam_alt() + at.y;
        let cold = snow_at(at);
        if (cold > 0.5 && up > 250.0) {
            let pixel = t * globals.up.w;
            let patchy = spread_noise(base, here, 23000, 91u, pixel) + 0.5 * spread_noise(base, here, 5100, 92u, pixel);
            let ice = smoothstep(0.0, 0.10, smoothstep(1.0, 16.0, cold) * 1.6 - 0.45 + 0.6 * patchy - 0.4 * smoothstep(0.0, 1200.0, path));
            if (ice > 0.0) {
                let foot = foot_of(rd, t, vec3<f32>(0.0, 1.0, 0.0));
                let drifts = lying_ground(G_SNOW, base, here, foot, 530, 4700);
                let snowed = smoothstep(-0.12, 0.10, patchy + 0.8 * drifts.high + 0.02 * cold - 0.15);
                let colour = mix(vec3<f32>(0.33, 0.43, 0.50) * (1.0 + 0.5 * drifts.tone), vec3<f32>(0.84, 0.87, 0.91), snowed);
                let level = normalize(vec3<f32>(0.0, 1.0, 0.0) - 0.5 * drifts.lean * vec3<f32>(1.0, 0.0, 1.0));
                c = mix(c, lit_by(colour, max(dot(level, globals.sun.xyz), 0.0) * sunny, sky_on(level, level)), ice);
            }
        }
    }
    return vec4<f32>(struck(shown(exposure() * under_clouds(fogged(c, rd, t), rd, t, fc.xy)), rd, t), 1.0);
}

// The spray of the falls (`Streams::sprays`): puffs that rise from the foot, spread and thin out.
struct Puff {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,       // in the puff, -1 to 1
    @location(1) rel: vec3<f32>,      // from the camera (cm)
    @location(2) told: vec3<f32>,     // how thick, its radius (cm), its number
};
const PUFFS: u32 = 14u;

@vertex
fn vs_spray(@builtin(vertex_index) i: u32, @builtin(instance_index) which: u32, @location(0) foot: vec3<f32>, @location(1) fall: vec3<f32>) -> Puff {
    let k = i / 6u;
    let corner = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0))[i % 6u];
    let life = 3.0 + 0.15 * sqrt(fall.x);
    let turns = globals.clock.x / life + f32(k) / f32(PUFFS);
    let age = fract(turns);
    let lots = pcg(k + 97u * (u32(turns) % 512u) + 7919u * which);
    let a = f32(lots & 1023u) / 1023.0 - 0.5;
    let b = f32((lots >> 10u) & 1023u) / 1023.0 - 0.5;
    let c = f32((lots >> 20u) & 1023u) / 1023.0;
    // (As high as the water throws it: a quarter of what it fell, and less of a trickle.)
    // (But never far up: from a high wall it hung in the air, over the place where the water comes down.)
    let throws = min(fall.x * (0.12 + 0.22 * c), 1300.0 + 2600.0 * c * c) * clamp(0.4 + 0.25 * sqrt(fall.z), 0.4, 1.0);
    let radius = (0.6 * throws + 0.5 * fall.y + 60.0) * (0.45 + 1.1 * age);
    let up = throws * (1.0 - (1.0 - age) * (1.0 - age));
    let rel = foot + globals.dived.yzw + vec3<f32>(2.0 * a * fall.y + 1.7 * a * throws * age, up - 0.15 * radius, 2.0 * b * fall.y + 1.7 * b * throws * age);
    let at = rel + (normalize(globals.right.xyz) * corner.x + normalize(globals.up.xyz) * corner.y) * radius;
    let thick = clamp(0.13 + 0.05 * sqrt(fall.x * 0.01) + 0.04 * sqrt(fall.z), 0.0, 0.7) * smoothstep(0.0, 0.15, age) * (1.0 - age) * (1.0 - age * 0.3);
    return Puff(globals.view_proj * vec4<f32>(at, 1.0), corner, at, vec3<f32>(thick, radius, f32(lots & 255u)));
}

@fragment
fn fs_spray(v: Puff) -> @location(0) vec4<f32> {
    let px = vec2<i32>(v.clip.xy);
    let far = length(v.rel);
    let bed = textureLoad(place, px, 0);
    var before = select(length(bed.xyz), 1.0e9, bed.w == 0.0);
    let water = textureLoad(water_map, px, 0).x;
    if (water > 0.0) {
        before = min(before, water);
    }
    let round_ = 1.0 - dot(v.at, v.at);
    if (round_ <= 0.0 || before < far - v.told.y) {
        discard;
    }
    let torn = vnoise3(vec3<i32>(0), vec3<f32>(v.at * 100.0 + 300.0 * v.told.z, 25.0 * globals.clock.x), vec3<i32>(60));
    // (Fading out before what stands in it, and before the eye.)
    let soft = clamp((before - far + 0.6 * v.told.y) / (1.2 * v.told.y), 0.0, 1.0) * smoothstep(30.0, 300.0, far);
    let much = v.told.x * round_ * round_ * smoothstep(0.1, 0.8, torn) * 1.5 * soft;
    let rd = v.rel / far;
    let sun = sun_color() * max(globals.sun.y, 0.0) * cloud_shadow(v.rel.xz, cam_alt() + v.rel.y);
    let c = vec3<f32>(0.85) * (sun * 0.6 + plain_sky(vec3<f32>(0.0, 1.0, 0.0), true) * 0.9);
    return vec4<f32>(shown(exposure() * fogged(c, rd, far)), clamp(much, 0.0, 0.9));
}
