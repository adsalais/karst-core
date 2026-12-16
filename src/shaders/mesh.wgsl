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

// A broadleaf's leaf (Karst's oak): half its width at `a`, from 0 at the
// stalk to 1 at the tip, in leaf lengths. Narrow at the stalk, widest
// past the middle, lobed.
fn leaf_half(a: f32) -> f32 {
    if (a <= 0.04 || a >= 1.0) {
        return 0.0;
    }
    return 0.40 * pow(a, 0.7) * sqrt(1.0 - a) * (0.78 + 0.22 * cos(a * 25.0));
}

// Is this point of a leaf card part of the sprig drawn on it (Karst's)?
// A short twig ending in a rosette of six lobed leaves, as on an oak; for
// a conifer, a twig with a spray of needles.
fn sprig(uv: vec2<f32>, needles: bool) -> bool {
    let p = vec2<f32>(uv.x - 0.5, uv.y);
    if (needles) {
        if (abs(p.x) < 0.012 && p.y < 0.80) {
            return true;
        }
        for (var k = 0; k < 13; k++) {
            let t = (f32(k) + 0.5) / 13.0;
            var dir = normalize(vec2<f32>(select(-0.85, 0.85, (k & 1) == 1), 0.55));
            var foot = vec2<f32>(0.0, 0.05 + t * 0.72);
            if (k == 12) {
                dir = vec2<f32>(0.0, 1.0);
                foot = vec2<f32>(0.0, 0.60);
            }
            let d = p - (foot + dir * 0.20);
            let along = dot(d, dir) / 0.20;
            if (abs(along) < 1.0 && abs(d.x * dir.y - d.y * dir.x) < 0.013 * (1.0 - along * along)) {
                return true;
            }
        }
        return false;
    }
    if (abs(p.x) < 0.012 && p.y < 0.42) {
        return true;
    }
    let d = p - vec2<f32>(0.0, 0.40);
    for (var k = 0; k < 6; k++) {
        let a = (f32(k) - 2.5) * 0.82 + 1.5708;
        let dir = vec2<f32>(cos(a), sin(a));
        let len = select(0.46, 0.38, k == 0 || k == 5);   // the two that hang back are shorter
        if (abs(d.x * dir.y - d.y * dir.x) < len * leaf_half(dot(d, dir) / len)) {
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
    // (Nor a tree's foliage in the ring whose cells are as wide as its
    // own: the rings before do not draw it, there is nothing finer in it.)
    // (Its leaf cards are handed over like the rest: every ring to that one has its own.)
    let foliage = v.material == 14u || v.material == 15u;
    if (v.ring.x > 0.0 && v.ring.z == 0.0 && !(foliage && v.card == 0u && v.ring.y == FOLIAGE_CELL)) {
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
        } else if (leaf_gone(u32(v.ring.x), v.rel / v.ring.y + globals.eye_in_window[u32(v.ring.x)].xyz, cover)) {
            discard;
        }
    }
    if (v.card != 0u) {
        // A leaf card: it dissolves before its leaves are pixel-sized
        // (they would sparkle), a larger card of a coarser ring later;
        // then only the sprig drawn on it is kept. (The card's number
        // goes where wood has its way: light.wgsl tints it by it.)
        if (pattern < smoothstep(LEAVES_GO.x, LEAVES_GO.y, far * globals.up.w / sqrt(clamp(v.ring.y / 4.0, 1.0, 4.0))) || !sprig(v.uv, v.material == 15u)) {
            discard;
        }
        return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.card) / AXIS_IN_PLACE), vec4<f32>(normalize(v.normal), f32(v.material)));
    }
    return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.axis) / AXIS_IN_PLACE), vec4<f32>(normalize(v.normal), f32(v.material)));
}
