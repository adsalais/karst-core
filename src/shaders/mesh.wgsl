// Draws the chunks' meshes: for each pixel, where the surface seen in it
// is, which way it faces and what it is made of. Nothing is traced here:
// light.wgsl gives the pixel its light. (octree.wgsl comes before this
// file, for what the passes are told.)

struct Drawn {
    // xyz: from the camera (cm), w: a cell's width there (never 0: that is
    // the sky) and, after the point, the way the wood runs if it is wood
    // (its byte / AXIS_IN_PLACE: a width is a whole number, and both are
    // exact in the 24 bits there are).
    @location(0) place: vec4<f32>,
    @location(1) facing: vec4<f32>,   // xyz: the normal, w: the material
};

struct VIn {
    @location(0) pos: vec3<f32>,     // cells, from the chunk's corner
    @location(1) normal: vec4<f32>,  // w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the chunk's corner from the camera (cm), w: a cell's width (cm)
    @location(3) ring: vec4<f32>,    // x: the chunk's ring, y: 1 if it stands in for the ring before
    // x: the way the wood runs (trees.rs, `axis_code`), 0 if it is not wood;
    // y: for a leaf card, which of its corners (1 to 4), else 0; z: the card's own number
    @location(4) extra: vec4<u32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) ring: vec3<f32>,   // the ring, a cell's width, 1 if it stands in for the ring before
    @location(4) @interpolate(flat) axis: u32,
    @location(5) @interpolate(flat) card: u32,       // a leaf card's own number, or 0
    @location(6) uv: vec2<f32>,                      // across a leaf card: (0.5, 0) is the foot of its twig
};

@vertex
fn vs(v: VIn) -> VOut {
    var o: VOut;
    o.rel = v.chunk.xyz + v.pos * v.chunk.w;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = v.normal.xyz;
    o.material = select(u32(round(v.normal.w * 127.0)), u32(globals.clock.w), globals.clock.w > 0.0);
    o.ring = vec3<f32>(v.ring.x, v.chunk.w, v.ring.y);
    o.axis = v.extra.x;
    o.card = select(0u, v.extra.z, v.extra.y > 0u);
    o.uv = vec2<f32>(f32((v.extra.y - 1u) & 1u), f32((v.extra.y - 1u) >> 1u));
    return o;
}

// What follows draws the leaves on a card as Karst does.

// A broadleaf's leaf (an oak's): half its width at `a`, from 0 at the
// stalk to 1 at the tip, in leaf lengths. Narrow at the stalk, widest
// past the middle, lobed.
fn leaf_half(a: f32) -> f32 {
    if (a <= 0.04 || a >= 1.0) {
        return 0.0;
    }
    return 0.40 * pow(a, 0.7) * sqrt(1.0 - a) * (0.78 + 0.22 * cos(a * 25.0));
}

// Is `d` (measured from a leaf's stalk) on a leaf `len` long that points along `dir`?
fn leaf(d: vec2<f32>, dir: vec2<f32>, len: f32) -> bool {
    return abs(d.x * dir.y - d.y * dir.x) < len * leaf_half(dot(d, dir) / len);
}

// A card lies along a twig (the twig runs up its middle): leaves leave
// the twig alternately left and right, angled toward its tip, and one
// grows from the end. A thin line stands for the twig itself.
fn shoot(uv: vec2<f32>) -> bool {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    if (abs(p.x) < 0.010 && p.y < 0.66) {
        return true;
    }
    for (var k = 0; k < 5; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let foot = vec2<f32>(0.0, 0.04 + f32(k) * 0.125);
        if (leaf(p - foot, normalize(vec2<f32>(s * 0.80, 0.60)), 0.42)) {
            return true;
        }
    }
    return leaf(p - vec2<f32>(0.0, 0.62), vec2<f32>(0.0, 1.0), 0.38);
}

// A conifer twig `len` long up the middle of `p`, with needles `needle`
// long from `y_from` up, both sides, slanting toward its tip (`slope` =
// rise per unit sideways), one every `gap`.
fn frond(p: vec2<f32>, len: f32, y_from: f32, needle: f32, slope: f32, gap: f32) -> bool {
    if (abs(p.x) < 0.009 && p.y > 0.0 && p.y < len) {
        return true;
    }
    let y0 = p.y - abs(p.x) * slope;   // where on the twig this needle starts
    if (y0 < y_from || y0 > len) {
        return false;
    }
    // No two needles alike: each has its own length, and a few are missing.
    let n = floor(y0 / gap + 0.5 * step(0.0, p.x));
    let own = fract(sin(n * 12.9898 + 4.1 * step(0.0, p.x)) * 43758.5453);
    if (own < 0.12) {
        return false;
    }
    let reach = needle * (0.62 + 0.38 * own) * (1.0 - 0.45 * (y0 - y_from) / (len - y_from)) / sqrt(1.0 + slope * slope);
    return abs(p.x) < reach && fract(y0 / gap + 0.5 * step(0.0, p.x)) < 0.46;
}

// A fir spray: a flat frond of short needles, with four side fronds of unequal length.
fn fir_spray(uv: vec2<f32>) -> bool {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    if (frond(p, 0.92, 0.04, 0.085, 1.1, 0.021)) {
        return true;
    }
    for (var k = 0; k < 4; k++) {
        let s = select(-1.0, 1.0, (k & 1) == 1);
        let q = p - vec2<f32>(0.0, 0.12 + 0.17 * f32(k));
        let dir = normalize(vec2<f32>(s * (0.80 - 0.08 * f32(k)), 0.62));
        if (frond(vec2<f32>(q.x * dir.y - q.y * dir.x, dot(q, dir)), 0.46 - 0.07 * f32(k), 0.03, 0.07, 1.1, 0.021)) {
            return true;
        }
    }
    return false;
}

@fragment
fn fs(v: VOut) -> Drawn {
    // The hand-over between rings: round the distance both are drawn, and
    // each pixel takes one of them by a fixed fine pattern whose mix shifts
    // with distance.
    let far = length(v.rel);
    let pattern = fract(52.9829189 * fract(dot(v.clip.xy, vec2<f32>(0.06711056, 0.00583715))));
    let out_at = globals.rings.x * v.ring.y;
    if (v.ring.x < globals.rings.z && pattern < smoothstep(out_at * globals.rings.y, out_at, far)) {
        discard;   // this far out, the next ring is drawn
    }
    // (Not where the ring before has not all arrived yet: there this one is drawn in its place.)
    let foliage = v.material == 14u || v.material == 15u;
    if (v.ring.x > 0.0 && v.ring.z == 0.0) {
        // (The ring before this one: cells half as wide.)
        let in_at = out_at * 0.5;
        // The two rings' surfaces are not at exactly the same distance, so
        // their tests can disagree by a hair: the small margin makes both
        // draw such a pixel rather than neither.
        let share = smoothstep(in_at * globals.rings.y, in_at, far);
        if (pattern >= share + select(0.0, 0.04, share > 0.0)) {
            discard;   // this close in, the ring before is drawn
        }
    }
    // A broadleaf's leaves through the year: its sprays fall one at a
    // time (each at its own share of the leaves left: not by the number
    // that says which rings draw it, or a far crown would keep its leaves
    // longer than a near one), and the mass behind them goes a cube of
    // 32 cm at a time, as for the rays (`leaf_gone`).
    let cover = leaf_cover(globals.clock.y);
    if (v.material == 14u && cover < 1.0) {
        if (v.card != 0u) {
            if (fract(f32(v.card) * 0.754877) >= cover) {
                discard;
            }
        } else if (leaf_gone(u32(v.ring.x), v.rel / v.ring.y + globals.eye_in_window[u32(v.ring.x)].xyz, cover)) {  // (see `in_ring` below)
            discard;
        }
    }
    let px_cm = far * globals.up.w;
    let in_ring = v.rel / v.ring.y + globals.eye_in_window[u32(v.ring.x)].xyz;
    if (v.card != 0u) {
        // A leaf card: it dissolves before its leaves are pixel-sized
        // (they would sparkle), a larger card of a coarser ring later;
        // then only the leaves drawn on it are kept. (The card's number
        // goes where wood has its way: light.wgsl tints it by it.)
        if (pattern < smoothstep(LEAVES_GO.x, LEAVES_GO.y, px_cm / sqrt(clamp(v.ring.y / 4.0, 1.0, 4.0)))) {
            discard;
        }
        var drawn = false;
        if (v.material == 15u) {
            drawn = fir_spray(v.uv);
        } else {
            drawn = shoot(v.uv);
        }
        if (!drawn) {
            discard;
        }
        return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.card) / AXIS_IN_PLACE), vec4<f32>(normalize(v.normal), f32(v.material)));
    }
    if (foliage) {
        // The mass of foliage is not drawn up close, where its leaves are
        // drawn instead: it is only the room they fill. It fades in over
        // the distance at which they fade out, a little before, and is
        // whole from there on (Karst's). (By the cards of the ring of
        // 16 cm, twice life size, the last to go.)
        if (pattern >= smoothstep(LEAVES_GO.x - 0.5, LEAVES_GO.y - 1.5, px_cm / 2.0)) {
            discard;
        }
        // And it keeps a ragged outline from far away too (Karst's):
        // toward its silhouette most of it is cut away, in pieces the
        // size of a spray of leaves (bigger ones further off, so that
        // they never shrink to sparkling pixels), and a few holes are
        // left in its face. The pieces are fixed in the world.
        let fade = 1.0 - smoothstep(25.0, 50.0, px_cm);
        if (fade > 0.0) {
            let facing = abs(dot(normalize(v.normal), v.rel)) / far;
            let big = world_noise(u32(v.ring.x), in_ring, 128.0);
            var k = big;
            if (px_cm < 16.0) {
                k = mix(0.55 * world_noise(u32(v.ring.x), in_ring, 32.0) + 0.45 * big, big, smoothstep(6.0, 16.0, px_cm));
            }
            if (k < (0.27 + 0.55 * (1.0 - facing) * (1.0 - facing)) * fade) {
                discard;
            }
        }
    }
    return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.axis) / AXIS_IN_PLACE), vec4<f32>(normalize(v.normal), f32(v.material)));
}
