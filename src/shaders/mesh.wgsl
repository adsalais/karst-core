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

// What follows draws the leaves on a card as Karst does (the leaves
// and their sprays, `shoot` and `fir_spray`, are in octree.wgsl: the light pass draws
// their shadows with them).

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
        } else if (leaf_gone(u32(v.ring.x), v.rel / v.ring.y + globals.eye_in_window[u32(v.ring.x)].xyz, cover)) {
            discard;
        }
    }
    let px_cm = far * globals.up.w;
    var lit_as = normalize(v.normal);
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
        // It is lit as the leaves it stands for, which face out of the
        // crown and up (`Card::normal` in trees.rs, the same lean): a
        // softer falling-off of the light round each lump than a solid
        // has, and the crown as light from far as with its leaves.
        lit_as = normalize(lit_as + vec3<f32>(0.0, 0.6, 0.0));
        // (Not Karst's ragged outline, cut out of the mass in pieces
        // the size of a spray: there a gap shows the inside of the
        // crown's far side. Here back faces are not drawn, and the gaps
        // showed the sky, as holes in the crown and as a light line
        // round each lump of it, from 80 to 140 m.)
    }
    return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.axis) / AXIS_IN_PLACE), vec4<f32>(lit_as, f32(v.material)));
}
