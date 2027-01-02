// The grounds of a generated world: what a pixel of its land looks like, from a grain
// of sand to the far side of a valley. (materials.wgsl comes before this file.)
//
// All of it is laid out of one set of pictures (grounds.rs): each ground reads its
// picture at two or three sizes at once, so there is something to see at any distance, and
// no distance at which a new detail begins: the coarser versions of a picture are its
// means, and it fades into them by the width of a pixel alone. A pixel is read as long
// as it lies on the ground (`Foot`): level ground seen at a slant stays sharp.
//
// Where two grounds meet, the higher one of the place is seen: soil fills the cracks of a
// rock and stones come out of the grass. From far, where a picture has one height, that
// goes over into their shares by itself.

@group(1) @binding(17) var ground_set: texture_2d_array<f32>;   // grounds.rs: how it leans (xy), how high it is, its tone
@group(1) @binding(18) var ground_sampler: sampler;
@group(1) @binding(19) var strata: texture_2d_array<f32>;       // strata.rs: a column to a layer
@group(1) @binding(20) var cover_table: texture_2d<f32>;        // covers.rs: a biome to a row

// In the order of `Ground` in grounds.rs.
const G_MASSIVE: i32 = 0;
const G_BROKEN: i32 = 1;
const G_BEDDED: i32 = 2;
const G_LEAVES: i32 = 3;
const G_KARREN: i32 = 4;
const G_LAVA: i32 = 5;
const G_SCREE: i32 = 6;
const G_PEBBLES: i32 = 7;
const G_GRAVEL: i32 = 8;
const G_SOIL: i32 = 9;
const G_MUD: i32 = 10;
const G_TURF: i32 = 11;
const G_TUSSOCK: i32 = 12;
const G_HEATH: i32 = 13;
const G_LITTER: i32 = 14;
const G_RIPPLES: i32 = 15;
const G_SNOW: i32 = 16;
const G_ICE: i32 = 17;
const G_FLUTES: i32 = 18;
const G_ROPES: i32 = 19;

// How far a place goes on the ground from one pixel to the next, across the picture and up it (cm).
struct Foot {
    x: vec3<f32>,
    y: vec3<f32>,
}

// `rd`: from the eye to the place, `far` cm away; `n`: the way the ground faces there.
fn foot_of(rd: vec3<f32>, far: f32, n: vec3<f32>) -> Foot {
    let pixel = far * globals.up.w;
    let right = normalize(globals.right.xyz);
    let up = normalize(globals.up.xyz);
    // (At a grazing angle it would have no end.)
    let slant = min(dot(rd, n), -0.05);
    return Foot(pixel * (right - rd * dot(right, n) / slant), pixel * (up - rd * dot(up, n) / slant));
}

// What a ground shows at a place: how it leans, in the world (how much it rises for each cm along x, y and z), how high it is and its tone, both from the middle (within 0.5 of 0).
struct Shown {
    lean: vec3<f32>,
    high: f32,
    tone: f32,
}

// One reading of a picture that is `tile` cm wide: `at` + `part`, a place on a plane (whole cm and from there), and how far it goes with a pixel.
// `turned`: laid at another angle (that of a triangle of 3, 4 and 5: whole numbers stay whole, and the picture comes round exactly).
fn read_ground(layer: i32, at: vec2<i32>, part: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, tile: i32, turned: bool) -> vec4<f32> {
    var a = at;
    var p = part;
    var gx = dx;
    var gy = dy;
    var t = tile;
    if (turned) {
        a = vec2<i32>(3 * at.x + 4 * at.y, 3 * at.y - 4 * at.x);
        p = vec2<f32>(3.0 * part.x + 4.0 * part.y, 3.0 * part.y - 4.0 * part.x);
        gx = vec2<f32>(3.0 * dx.x + 4.0 * dx.y, 3.0 * dx.y - 4.0 * dx.x);
        gy = vec2<f32>(3.0 * dy.x + 4.0 * dy.y, 3.0 * dy.y - 4.0 * dy.x);
        t = 5 * tile;
    }
    let size = f32(t);
    let texel = textureSampleGrad(ground_set, ground_sampler, (vec2<f32>(vec2<i32>(pmod(a.x, t), pmod(a.y, t))) + p) / size, layer, gx / size, gy / size);
    var lean = (texel.xy - 0.5) * (2.0 * GROUND_STEEPEST);
    if (turned) {
        lean = vec2<f32>(3.0 * lean.x - 4.0 * lean.y, 4.0 * lean.x + 3.0 * lean.y) / 5.0;
    }
    // (A picture seen larger than it is drawn is soft: its cracks were like worms. It has gone by then, and the finer readings are there.)
    let drawn = mix(0.04, 1.0, smoothstep(0.09, 0.8, 1024.0 / size * sqrt(max(dot(gx, gx), dot(gy, gy)))));
    // (And seen so small that a dozen of it lie side by side, it is only its mean: it would be seen to repeat.)
    let few = 1.0 - smoothstep(0.02, 0.11, sqrt(sqrt(dot(gx, gx) * dot(gy, gy))) / size);
    return few * vec4<f32>(lean * drawn, (texel.z - 0.5) * drawn, texel.w - 0.5);
}

// A ground read at two sizes, on a plane.
// `much`: how much of the relief of the wider one (what grows has none of its leaves that large).
fn read_twice(layer: i32, at: vec2<i32>, part: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, tile: i32, wider: i32, much: f32) -> vec4<f32> {
    let one = read_ground(layer, at, part, dx, dy, tile, false);
    let two = read_ground(layer, at + vec2<i32>(tile / 3, tile / 5), part, dx, dy, wider, true);
    return vec4<f32>(one.xy + much * two.xy, 0.72 * one.z + (0.1 + 0.5 * much) * two.z, 0.72 * one.w + 0.5 * two.w);
}

// A ground that lies: read from above.
fn lying_ground(layer: i32, base: vec3<i32>, local: vec3<f32>, foot: Foot, tile: i32, wider: i32) -> Shown {
    let grows = layer >= G_TURF && layer <= G_LITTER;
    let read = read_twice(layer, base.xz, local.xz, foot.x.xz, foot.y.xz, tile, wider, select(select(0.8, 0.25, grows), 0.12, layer == G_MUD || layer == G_SOIL));
    return Shown(vec3<f32>(read.x, 0.0, read.y), read.z, read.w);
}

// ------------------------------------------------------- relief up close ---
//
// The pictures know how high they are: from each place the way to the sun is looked along, so stones, tufts and the edges of beds throw
// shadows on what lies beside them, that turn with the sun. Such a shadow lies where it lies, whoever looks and from where.
// (The place seen was once shifted with the eye too, as if one saw into the relief. It slid over the ground at each step, drew stones out into
// teeth, was wavy where two grounds meet, and ended in a line that walked along with the player.)

// Which relief is followed: a picture, how wide it is (cm), how deep (cm, from its highest to its lowest), and the plane it lies on (the axis it is seen along).
struct Relief {
    layer: i32,
    tile: i32,
    deep: f32,
    axis: i32,
}

// How deep each picture is for its width: `deep` in grounds.rs.
const DEEP: array<f32, 20> = array<f32, 20>(0.035, 0.095, 0.09, 0.05, 0.045, 0.07, 0.11, 0.075, 0.028, 0.03, 0.022, 0.055, 0.075, 0.07, 0.03, 0.012, 0.018, 0.012, 0.075, 0.055);
const TO_SUN: i32 = 10;

// How far under its highest the relief is (cm), `by` cm from a place. `lod`: how coarse the picture is read.
fn relief_under(r: Relief, base: vec3<i32>, local: vec3<f32>, up: vec2<f32>, by: vec3<f32>, lod: f32) -> f32 {
    let p = local + by;
    var at = base.xz;
    var part = p.xz;
    if (r.axis != 1) {
        at = vec2<i32>(select(base.x, base.z, r.axis == 0), base.y + i32(up.x));
        part = vec2<f32>(select(p.x, p.z, r.axis == 0), p.y + up.y);
        if (r.layer == G_LEAVES) {
            at = at.yx;
            part = part.yx;
        }
    }
    let size = f32(r.tile);
    let high = textureSampleLevel(ground_set, ground_sampler, (vec2<f32>(vec2<i32>(pmod(at.x, r.tile), pmod(at.y, r.tile))) + part) / size, r.layer, lod).z;
    return (1.0 - high) * r.deep;
}

// How much of the sun comes to a place on a face, past the relief round it.
fn relief_lit(r: Relief, base: vec3<i32>, local: vec3<f32>, up: vec2<f32>, n: vec3<f32>, pixel: f32) -> f32 {
    let lod = max(log2(pixel * 1024.0 / f32(r.tile)), 0.0);
    let down = relief_under(r, base, local, up, vec3<f32>(0.0), lod);
    var lit = 1.0;
    let rises = dot(globals.sun.xyz, n);
    if (rises > 0.02 && down > 0.03 * r.deep) {
        let along = globals.sun.xyz - n * rises;
        let far = min(down / rises, 3.0 * r.deep);
        var hidden = 0.0;
        // (Fewer steps where they are small.)
        let steps = select(TO_SUN, TO_SUN / 2, pixel > 0.008 * f32(r.tile));
        for (var k = 1; k <= steps; k++) {
            // (Closer together near the place: small stones throw short shadows.)
            let s = f32(k) / f32(steps);
            let go = far * s * (0.4 + 0.6 * s);
            let there = down - relief_under(r, base, local, up, along * go, lod) - go * rises;
            // (Softer the further off what throws it is.)
            hidden = max(hidden, there / (0.035 * r.deep + 0.10 * go));
        }
        lit = 1.0 - clamp(hidden, 0.0, 1.0);
    }
    return lit;
}

// ---------------------------------------------------------- the rock ---

// `vnoise3`, gone to its mean where it is no more than a few pixels wide: under one it would flicker. (And it is not worked out there.)
fn wide_noise(base: vec3<i32>, local: vec3<f32>, scale: vec3<i32>, foot: Foot) -> f32 {
    let pixel = max(length(foot.x), length(foot.y));
    let shown = 1.0 - smoothstep(0.12, 0.45, pixel / f32(min(scale.x, scale.y)));
    if (shown <= 0.0) {
        return 0.5;
    }
    return mix(0.5, vnoise3(base, local, scale), shown);
}

// How far a pile of rock is from level at a place (cm): `lies` in strata.rs. x: of the piles that are level, y: what folds add.
fn pile_lies(base: vec3<i32>, local: vec3<f32>) -> vec2<f32> {
    var level = LIES[0].y * land_noise(base.xz, local.xz, i32(LIES[0].x), u32(LIES[0].z)) + LIES[1].y * land_noise(base.xz, local.xz, i32(LIES[1].x), u32(LIES[1].z));
    let folds = LIES[2].y * land_noise(base.xz, local.xz, i32(LIES[2].x), u32(LIES[2].z)) + LIES[3].y * land_noise(base.xz, local.xz, i32(LIES[3].x), u32(LIES[3].z));
    for (var k = 0; k < 2; k++) {
        let at = 3.4 * land_noise(base.xz, local.xz, i32(FAULTS[k].x), u32(FAULTS[k].z));
        level += FAULTS[k].y * (floor(at) + clamp((fract(at) - 0.5) / FAULTS[k].w + 0.5, 0.0, 1.0));
    }
    return vec2<f32>(level, folds);
}

// How each kind of rock is drawn: the picture of its faces, that of its level parts, how wide those are (cm) and how rough it is.
struct Sort {
    side: i32,
    top: i32,
    tile: i32,
    rough: f32,
    // Its column in strata.rs, and how much its beds show in its colour.
    column: i32,
    banded: f32,
}

fn sort_of(kind: u32) -> Sort {
    switch kind {
        case GRAINS: { return Sort(G_BROKEN, G_MASSIVE, 520, 0.85, 5, 0.15); }
        case LAVA: { return Sort(G_LAVA, G_LAVA, 430, 1.0, 4, 0.8); }
        case BEDS: { return Sort(G_BEDDED, G_KARREN, 640, 1.0, 0, 0.9); }
        case LAYERS: { return Sort(G_BEDDED, G_MASSIVE, 560, 0.8, 1, 1.0); }
        case LEAFY: { return Sort(G_LEAVES, G_BROKEN, 380, 1.0, 2, 0.9); }
        case SOFT: { return Sort(G_MASSIVE, G_SOIL, 420, 1.1, 3, 1.0); }
        case BANDS: { return Sort(G_BROKEN, G_BROKEN, 560, 0.95, 2, 0.8); }
        case PEBBLES: { return Sort(G_MASSIVE, G_MASSIVE, 480, 0.9, 1, 0.5); }
        case VEINS: { return Sort(G_MASSIVE, G_KARREN, 600, 0.8, 5, 0.35); }
        default: { return Sort(G_BROKEN, G_BROKEN, 460, 1.0, 5, 0.35); }
    }
}

struct Rock {
    shown: Shown,
    colour: vec3<f32>,
}

// `lie`: how far the pile lies from level there.
fn rock_ground(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, lie: vec2<f32>, pixel: f32) -> Rock {
    let sort = sort_of(rock_kind);
    // The three planes a place is read on, the more a face looks along one's normal the more.
    var on = pow(abs(n), vec3<f32>(5.0));
    on /= on.x + on.y + on.z;
    let bed = lie.x + COLUMN_FOLDED[sort.column] * lie.y;
    // (Up a face, by where one is in the pile: its beds lean as it does. In whole cm, and what is left of them.)
    let whole = i32(floor(bed));
    let up = base.y - i32(WATER) + whole;
    let up_part = local.y + bed - f32(whole);
    var shown = Shown(vec3<f32>(0.0), 0.0, 0.0);
    let tile = sort.tile;
    // How much its layers show here: a massive bed is a broken face without a line, and even a layered one is here and there. (The same lines from end to end were a pile of paper.)
    let thick = textureSampleLevel(strata, detail_sampler, vec2<f32>((f32(pmod(up, STRATA_HIGH)) + up_part) / f32(STRATA_HIGH), 0.5), sort.column, max(log2(max(max(abs(foot.x.y), abs(foot.y.y)) / STRATA_SLICE, 1.0)), 3.0)).w;
    let patchy = 0.6 * wide_noise(base, local, vec3<i32>(3700, 2300, 3700), foot) + 0.4 * wide_noise(base, local, vec3<i32>(1100, 700, 1100), foot);
    let lines = select(1.0, smoothstep(0.30, 0.62, 0.72 * thick + 1.5 * (patchy - 0.5) + 0.06), sort.side == G_BEDDED);
    for (var k = 0; k < 3; k++) {
        if (on[k] < 0.06) {
            continue;
        }
        var read = vec4<f32>(0.0);
        if (k == 1) {
            read = read_twice(sort.top, base.xz, local.xz, foot.x.xz, foot.y.xz, tile, tile * 9, select(0.5, 0.1, sort.top == G_SOIL)) + 0.6 * read_ground(G_BROKEN, base.xz, local.xz, foot.x.xz, foot.y.xz, 21000, false);
        } else {
            let across = select(base.x, base.z, k == 0);
            let across_part = select(local.x, local.z, k == 0);
            let dx = vec2<f32>(select(foot.x.x, foot.x.z, k == 0), foot.x.y);
            let dy = vec2<f32>(select(foot.y.x, foot.y.z, k == 0), foot.y.y);
            if (sort.side == G_BEDDED || sort.side == G_LEAVES) {
                // (Its lines run along the beds. Slate's picture has them up its second side.)
                let leafy = sort.side == G_LEAVES;
                let at = select(vec2<i32>(across, up), vec2<i32>(up, across), leafy);
                let part = select(vec2<f32>(across_part, up_part), vec2<f32>(up_part, across_part), leafy);
                let ax = select(dx, dx.yx, leafy);
                let ay = select(dy, dy.yx, leafy);
                var one = vec4<f32>(0.0);
                var two = vec4<f32>(0.0);
                if (lines > 0.02) {
                    one = lines * read_ground(sort.side, at, part, ax, ay, tile, false);
                    two = lines * read_ground(sort.side, at + 217, part, ax, ay, tile * 7, false);
                }
                if (lines < 0.98) {
                    // (Of limestone broken faces, of sandstone smooth ones.)
                    let other = select(G_MASSIVE, G_BROKEN, sort.column == 0);
                    let own = vec2<i32>(across, base.y);
                    let own_part = vec2<f32>(across_part, local.y);
                    one += (1.0 - lines) * read_ground(other, own, own_part, dx, dy, 730, false);
                    two += (1.0 - lines) * read_ground(other, own + 91, own_part, dx, dy, 5300, true);
                }
                let wide = read_ground(G_BROKEN, vec2<i32>(across, base.y), vec2<f32>(across_part, local.y), dx, dy, 13000, false);
                read = vec4<f32>(one.xy + 0.85 * two.xy, 0.65 * one.z + 0.5 * two.z, 0.6 * one.w + 0.5 * two.w);
                if (leafy) {
                    read = vec4<f32>(read.yx, read.zw);
                }
                read += vec4<f32>(0.55 * wide.xy, 0.25 * wide.z, 0.4 * wide.w);
            } else {
                read = read_twice(sort.side, vec2<i32>(across, base.y), vec2<f32>(across_part, local.y), dx, dy, tile, tile * 9, 0.6) + vec4<f32>(0.6, 0.6, 0.3, 0.5) * read_ground(G_BROKEN, vec2<i32>(across, base.y), vec2<f32>(across_part, local.y), dx, dy, 23000, false);
            }
        }
        var lean = vec3<f32>(read.x, 0.0, read.y);
        if (k == 0) {
            lean = vec3<f32>(0.0, read.y, read.x);
        } else if (k == 2) {
            lean = vec3<f32>(read.xy, 0.0);
        }
        shown.lean += on[k] * lean * sort.rough;
        shown.high += on[k] * read.z;
        shown.tone += on[k] * read.w;
    }
    // (Three readings of steep cracks one on the other were steeper than any light reaches.)
    shown.lean /= sqrt(1.0 + dot(shown.lean, shown.lean) / 4.0);
    // Its beds: those of the relief (detail.rs), and wider ones to be seen from far.
    let steep = 1.0 - smoothstep(0.90, 0.985, n.y);
    let tall = max(max(abs(foot.x.y), abs(foot.y.y)), 0.35 * pixel);
    let level = smoothstep(0.93, 0.985, n.y);
    // (No bed ends along a line: each is thicker here and thinner there, as the face is.)
    let uneven = clamp(shown.high + 0.6 * shown.tone, -0.6, 0.6);
    let at = (f32(pmod(up, STRATA_HIGH)) + up_part + 22.0 * uneven) / f32(STRATA_HIGH);
    let near = textureSampleLevel(strata, detail_sampler, vec2<f32>(at, 0.5), sort.column, log2(max(tall / STRATA_SLICE, 1.0)));
    let at_wide = (f32(pmod(up, STRATA_HIGH * 11)) + up_part + 260.0 * uneven) / f32(STRATA_HIGH * 11);
    let wide = textureSampleLevel(strata, detail_sampler, vec2<f32>(at_wide, 0.5), sort.column, max(log2(max(tall / STRATA_SLICE / 11.0, 1.0)), 6.0 * level));
    // (On level ground a ring may have another bed than the next: the finer go there, and the wider ones are blurred.)
    // (Whole parts of a mountain hide their beds: from afar it was striped like a tent.)
    let bands = sort.banded * mix(0.18, 1.0, smoothstep(0.34, 0.66, wide_noise(base, local, vec3<i32>(37000, 23000, 37000), foot)));
    let fine = steep * bands * mix(0.35, 1.0, lines);
    let other = clamp(near.y * fine + wide.y * bands * 0.7 + 0.9 * (patchy - 0.5), 0.0, 1.0);
    var colour = mix(rock_tone, rock_other, 0.75 * other);
    colour *= 1.0 + 1.0 * (near.x - 0.5) * fine + 0.8 * (wide.x - 0.5) * bands;
    // Its own grain, stones and stains.
    if (rock_kind == PEBBLES) {
        // Conglomerate: rolled stones held in sand, some of the other colour.
        let stones = on_the_face(G_PEBBLES, base, local, n, foot, 330);
        let out = smoothstep(-0.12, 0.06, stones.z);
        colour = mix(colour * 0.85, rock_other * (1.0 + 1.1 * stones.w), 0.75 * out);
        shown.high += 0.35 * stones.z;
    } else if (rock_kind == GRAINS || rock_kind == VEINS || rock_kind == DENSE) {
        colour = mix(colour, rock_other, clamp(0.12 + 1.3 * shown.tone, 0.0, 0.6) * 0.6);
    } else if (rock_kind == LAVA) {
        colour = mix(colour, rock_other, clamp(1.8 * wide.w - 1.0 + 1.6 * shown.tone, 0.0, 0.8));
    }
    colour *= 1.0 + 1.05 * shown.tone;
    return Rock(shown, colour);
}

// The height and the tone (zw) of a picture laid on a face, from above where it is level and from its side where it is steep.
fn on_the_face(layer: i32, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, tile: i32) -> vec4<f32> {
    let above = smoothstep(0.55, 0.75, n.y);
    var read = vec4<f32>(0.0);
    if (above > 0.0) {
        read = above * read_ground(layer, base.xz, local.xz, foot.x.xz, foot.y.xz, tile, true);
    }
    if (above < 1.0) {
        let k0 = abs(n.x) > abs(n.z);
        let at = vec2<i32>(select(base.x, base.z, k0), base.y);
        let part = vec2<f32>(select(local.x, local.z, k0), local.y);
        read += (1.0 - above) * read_ground(layer, at, part, vec2<f32>(select(foot.x.x, foot.x.z, k0), foot.x.y), vec2<f32>(select(foot.y.x, foot.y.z, k0), foot.y.y), tile, true);
    }
    return read;
}

// What air and water leave on rock, by the climate (`rock_skin`): the varnish of deserts, streaks where water runs, lichens. Read off the same pictures.
fn skinned(colour: vec3<f32>, base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, shown: Shown) -> vec3<f32> {
    let wall = 1.0 - smoothstep(0.35, 0.70, abs(n.y));
    let k0 = abs(n.x) > abs(n.z);
    let across = select(base.x, base.z, k0);
    let part = select(local.x, local.z, k0);
    let dx = vec2<f32>(select(foot.x.x, foot.x.z, k0), foot.x.y);
    let dy = vec2<f32>(select(foot.y.x, foot.y.z, k0), foot.y.y);
    var c = colour;
    // No two parts of a wall are alike: some are older and darker, some have lost a slab of late and are pale or rusty where it was, with a sharp edge.
    let broad = wide_noise(base, local, vec3<i32>(9100, 6700, 9100), foot);
    let blot = wide_noise(base, local, vec3<i32>(2900, 3700, 2900), foot);
    let spot = wide_noise(base, local, vec3<i32>(830, 1300, 830), foot);
    c *= 0.84 + 0.60 * (0.5 * broad + 0.35 * blot + 0.15 * spot);
    let fallen = smoothstep(0.60, 0.66, 0.62 * blot + 0.28 * spot + 0.10 * broad + 0.22 * shown.tone) * wall;
    let rust = smoothstep(0.35, 0.65, broad);
    c = mix(c, colour * mix(vec3<f32>(1.32, 1.27, 1.18), vec3<f32>(1.36, 1.13, 0.85), rust), 0.7 * fallen);
    // (Long dark and pale runs below the ledges that water comes over.)
    let runs = wide_noise(base, local, vec3<i32>(270, 5900, 270), foot);
    c *= 1.0 - 0.28 * wall * smoothstep(0.56, 0.70, runs) * smoothstep(0.42, 0.60, blot) * (1.0 - 0.8 * fallen) * (0.3 + 0.7 * rock_skin.y);
    let patches = on_the_face(G_SOIL, base, local, n, foot, 4300);
    if (wall > 0.0) {
        // Streaks: the leaves of slate drawn long, on faces that water runs down.
        let run = read_ground(G_LEAVES, vec2<i32>(across, base.y / 6), vec2<f32>(part, (f32(base.y % 6) + local.y) / 6.0), dx * vec2<f32>(1.0, 0.17), dy * vec2<f32>(1.0, 0.17), 2600, false);
        let wet = smoothstep(-0.02, 0.22, run.w + 0.6 * patches.w);
        c *= 1.0 - 0.55 * wet * wall * rock_skin.y;
        // (Where a piece fell not long ago the rock is fresh.)
        c = mix(c, c * vec3<f32>(1.25, 1.10, 0.90), smoothstep(0.10, 0.25, -patches.w) * wall * 0.7);
    }
    if (rock_skin.x > 0.0) {
        let old = smoothstep(-0.10, 0.20, patches.w + 0.4 * shown.high) * (0.45 + 0.55 * wall);
        c *= mix(vec3<f32>(1.0), vec3<f32>(0.60, 0.46, 0.39), old * rock_skin.x * 0.75);
    }
    if (rock_skin.z > 0.0) {
        let crust = on_the_face(G_HEATH, base, local, n, foot, 260);
        let grown = smoothstep(0.0, 0.25, patches.w + 0.5 * crust.w) * rock_skin.z;
        c = mix(c, c * vec3<f32>(0.62, 0.63, 0.58), 0.6 * grown);
        // (Here and there the yellow-green ones.)
        c = mix(c, vec3<f32>(0.28, 0.30, 0.10), 0.5 * rock_skin.z * smoothstep(0.16, 0.26, patches.w) * smoothstep(0.05, 0.2, crust.w));
    }
    return c;
}

// -------------------------------------------------- what covers the soil ---

struct Covers {
    // Turf, tussock, heath, litter; soil, gravel, sand, snow; mud.
    a: vec4<f32>,
    b: vec4<f32>,
    mud: f32,
    of_rock: f32,
    green: vec3<f32>,
    dry: vec3<f32>,
    low: vec3<f32>,
    earth: vec3<f32>,
    // The flowers, and how many there are.
    bloom: vec4<f32>,
}

// The same as the year has them: in the north grass is fresh in spring, turns in autumn
// and is dead in winter, heath and low leaves go red, and there are flowers in summer only. Further south less
// and less of it, and in the tropics nothing: there the rains come and go, and the land stays as it is.
fn in_season(whole: Covers, z: f32, up: f32) -> Covers {
    var c = whole;
    let much = seasons_at(z);
    if (much <= 0.004) {
        return c;
    }
    let season = season_of(z, up) * vec4<f32>(much, much, much, 1.0);
    c.green *= mix(vec3<f32>(1.0), vec3<f32>(1.22, 1.28, 0.72), season.x);
    c.green = mix(c.green, vec3<f32>(0.360, 0.255, 0.070), 0.62 * season.y);
    c.low = mix(c.low, vec3<f32>(0.300, 0.110, 0.040), 0.58 * season.y);
    c.dry = mix(c.dry, vec3<f32>(0.330, 0.200, 0.075), 0.45 * season.y);
    c.green = mix(c.green, vec3<f32>(0.300, 0.255, 0.140), 0.78 * season.z);
    c.low = mix(c.low, vec3<f32>(0.190, 0.145, 0.100), 0.60 * season.z);
    c.dry = mix(c.dry, vec3<f32>(0.320, 0.265, 0.165), 0.55 * season.z);
    c.a.w *= 1.0 + 0.3 * max(season.y, 0.7 * season.z);
    c.bloom.a *= mix(1.0, season.w, much);
    return c;
}

// Of the biomes round a place, the three cells each way counted as a quadratic B-spline does.
fn covers_at(place: BiomePlace) -> Covers {
    let last = vec2<i32>(textureDimensions(biome_map).xy) - 1;
    let f = place.into;
    let across = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    var row = array<vec4<f32>, 7>();
    var before = -1;
    var much = 0.0;
    // (Most places have one biome all round: a row is read once for as many cells beside each other as have it.)
    for (var k = 0; k <= 9; k++) {
        var biome = -2;
        var w = 0.0;
        if (k < 9) {
            let step = vec2<i32>(k % 3, k / 3);
            biome = i32(textureLoad(biome_map, clamp(place.cell + step - 1, vec2<i32>(0), last), 0, 0).r);
            w = across[step.x].x * across[step.y].y;
        }
        if (biome != before) {
            if (before >= 0) {
                for (var t = 0; t < 7; t++) {
                    row[t] += much * textureLoad(cover_table, vec2<i32>(t, before), 0);
                }
            }
            before = biome;
            much = 0.0;
        }
        much += w;
    }
    return Covers(row[0], row[1], row[2].w, row[3].w, row[2].rgb, row[3].rgb, row[4].rgb, row[5].rgb, row[6]);
}

// The colour of all that covers a place, on the whole.
fn cover_mean(place: BiomePlace) -> vec3<f32> {
    let c = covers_at(place);
    let grown = c.a.x * mix(c.green, c.dry, 0.3) + c.a.y * mix(c.green, c.dry, 0.65) + c.a.z * c.low + c.a.w * vec3<f32>(0.19, 0.115, 0.055);
    let bare = (c.b.x + c.b.y + c.b.z + c.mud) * c.earth + c.b.w * vec3<f32>(0.85);
    return (grown + bare) / max(dot(c.a, vec4<f32>(1.0)) + dot(c.b, vec4<f32>(1.0)) + c.mud, 1e-3);
}

// How much of the ground last looked at stands under a film of water, in the land of marshes.
var<private> film: f32;
// And how much of that green lies on.
var<private> rafts: f32;
var<private> small_rafts: f32;
// How much of it is the skin of fresh lava, which is half glass.
var<private> glassy: f32;

struct GroundLook {
    colour: vec3<f32>,
    normal: vec3<f32>,
    material: u32,
    // How much of the sun its own relief lets through.
    sun: f32,
}

// What is laid over one another at a place, the higher the more it is seen.
struct Pile {
    colour: vec3<f32>,
    lean: vec3<f32>,
    all: f32,
}

// How much the height of a ground counts against its share.
const RISES: f32 = 11.0;

fn lay(pile: ptr<function, Pile>, share: f32, shown: Shown, colour: vec3<f32>) {
    let w = share * exp(RISES * shown.high);
    (*pile).colour += w * colour;
    (*pile).lean += w * shown.lean;
    (*pile).all += w;
}

// How dark the low parts of a ground are: the sky does not get there.
fn hollows(high: f32, much: f32) -> f32 {
    return 1.0 - much * smoothstep(0.02, -0.42, high);
}

// A noise that goes, as a pixel comes to cover its bumps.
fn spread_noise(base: vec3<i32>, local: vec3<f32>, period: i32, seed: u32, pixel: f32) -> f32 {
    let seen = 1.0 - smoothstep(0.15, 0.45, pixel / f32(period));
    if (seen <= 0.0) {
        return 0.0;
    }
    return seen * land_noise(base.xz, local.xz, period, seed);
}

// How much the crust of a place on fresh lava broke into clinker; elsewhere it is smooth or ropy.
fn clinker(field: f32, blot: f32, spot: f32) -> f32 {
    return smoothstep(-0.10, 0.10, 0.9 * field + 0.7 * blot + 0.35 * spot - 0.02);
}

// `there`: what the maps tell (`ground_told`): bare rock, fallen stones (0.5: none, and below that a sandy coast: 0 its beach, from 0.25 on its dunes), how hollow (0.5: neither), and the shore up to a half, ice from there on.
// (On ice: rubble for stones, and for hollows how much of a glacier's tongue it is, without its snow.)
// `lies`: how much snow lies there (cm).
// `under`: 0 dry land, 1 the bed of a lake or the sea, 2 of a river, 3 a bar that a river left, 4 the bed of a pool. `whole`: it is rock and nothing else (a stone, or what a hole laid bare).
fn ground_look(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, far: f32, told: vec4<f32>, rock_in: f32, under: i32, whole: bool, lies: f32) -> GroundLook {
    film = 0.0;
    glassy = 0.0;
    rafts = 0.0;
    small_rafts = 0.0;
    // (A pool in wet land has the soil of the land for its bed, black and soaked.)
    let pool = under == 4;
    let icy = smoothstep(0.35, 0.75, 2.0 * told.w - 1.0) * f32(!whole && under == 0);
    let there = vec4<f32>(told.xy, mix(told.z, 0.5, icy), min(2.0 * told.w, 1.0) * (1.0 - icy));
    let stones = clamp(2.0 * there.y - 1.01, 0.0, 1.0);
    let coast = clamp(0.99 - 2.0 * there.y, 0.0, 1.0);
    let bed = select(under, 0, pool);
    let pixel = far * globals.up.w;
    let lie = pile_lies(base, local);
    var place = biome_place(base, local);
    let blot = spread_noise(base, local, 7300, 83u, pixel);
    let spot = spread_noise(base, local, 1300, 84u, pixel);
    // Where two rocks meet, each goes on into the other in some of its beds.
    var beside = place;
    let turn = textureSampleLevel(strata, detail_sampler, vec2<f32>((f32(pmod(base.y - i32(WATER) + i32(lie.x + 0.4 * lie.y), STRATA_HIGH * 5)) + local.y + 420.0 * blot + 230.0 * spot) / f32(STRATA_HIGH * 5), 0.5), 1, max(log2(max(pixel / STRATA_SLICE / 5.0, 1e-3)), 5.0)).w - 0.5;
    beside.into += turn * vec2<f32>(1.5, -1.1);
    let over = vec2<i32>(floor(beside.into));
    beside.cell += over;
    beside.into -= vec2<f32>(over);
    find_rock(beside);
    // Broad stains, for no country of one rock or one grass to be of one colour.
    let broad = spread_noise(base, local, 310000, 81u, pixel);
    let field = spread_noise(base, local, 41000, 82u, pixel);
    // (Finer than those, one picture laid very wide.)
    let mottle = read_ground(G_SNOW, base.xz, local.xz, foot.x.xz, foot.y.xz, 16700, true).w + 0.8 * read_ground(G_HEATH, base.xz, local.xz, foot.x.xz, foot.y.xz, 71000, false).w;
    let warm = clamp(0.9 * broad + 0.7 * field, -0.6, 0.6);
    let stain = vec3<f32>(1.0 + 0.22 * warm, 1.0 + 0.02 * warm, 1.0 - 0.24 * warm) * (1.0 + 0.25 * field + 0.12 * blot);
    var pile = Pile(vec3<f32>(0.0), vec3<f32>(0.0), 0.0);
    let hollow = (there.z - 0.5) * 2.0;
    // Fallen stones, in tongues down the slope; grass comes over them where it rains.
    var fallen = 0.0;
    if (!whole && bed == 0) {
        fallen = smoothstep(0.28, 0.62, stones + 0.35 * blot + 0.25 * spot) * mix(1.0, 0.72, rock_skin.w);
    }
    fallen *= 1.0 - icy;
    let rock = select(select(rock_in * (1.0 - 0.9 * fallen) * (1.0 - icy), 0.0, bed == 3), 1.0, whole);
    // Near, the relief of what there is most of.
    var sun = 1.0;
    if (pixel < 30.0) {
        var r = Relief(-1, 190, 0.0, 1);
        var up = vec2<f32>(0.0);
        if (rock > 0.5) {
            let sort = sort_of(rock_kind);
            var on = pow(abs(n), vec3<f32>(5.0));
            on /= on.x + on.y + on.z;
            let most = max(on.x, max(on.y, on.z));
            r.axis = select(select(2, 0, on.x == most), 1, on.y == most);
            r.layer = select(sort.side, sort.top, r.axis == 1);
            r.tile = sort.tile;
            // (Where it is read on two planes it has neither's relief.)
            r.deep = smoothstep(0.50, 0.85, most) * sort.rough * smoothstep(0.5, 0.7, rock);
            if (r.layer == G_BEDDED || r.layer == G_LEAVES) {
                let beds = lie.x + COLUMN_FOLDED[sort.column] * lie.y;
                up = vec2<f32>(floor(beds) - WATER, beds - floor(beds));
            }
        } else if (n.y > 0.5 && icy < 0.5) {
            r.deep = smoothstep(0.5, 0.7, n.y) * smoothstep(0.5, 0.3, rock);
            if (fallen > 0.5) {
                r.layer = G_SCREE;
                r.tile = 260;
                r.deep *= smoothstep(0.5, 0.7, fallen);
            } else if (bed >= 2) {
                r.layer = G_PEBBLES;
            } else if (bed == 0) {
                let c = covers_at(place);
                // (Grass bends out of the way of no line of sight: what grows has less of it.)
                let grown = max(max(c.a.x, c.a.y), max(c.a.z, c.a.w));
                if (c.earth.x < 0.042 && c.b.x > 0.5 * c.b.y && grown < 0.3) {
                    r.layer = select(G_ROPES, G_LAVA, clinker(field, blot, spot) > 0.5);
                    r.tile = 310;
                    r.deep *= abs(2.0 * clinker(field, blot, spot) - 1.0);
                } else if (c.b.y > max(grown, max(c.b.x, c.b.z))) {
                    r.layer = G_GRAVEL;
                    r.tile = 210;
                } else if (c.b.x + c.mud > max(grown, c.b.z)) {
                    r.layer = select(G_SOIL, G_MUD, c.mud > c.b.x);
                    r.tile = select(230, 420, c.mud > c.b.x);
                } else if (grown > max(c.b.z, c.b.w)) {
                    r.layer = select(select(select(G_LITTER, G_HEATH, c.a.z == grown), G_TUSSOCK, c.a.y == grown), G_TURF, c.a.x == grown);
                    r.tile = select(select(select(140, 210, c.a.z == grown), 330, c.a.y == grown), 150, c.a.x == grown);
                    r.deep *= 0.6;
                }
            }
        }
        if (r.layer >= 0) {
            var deeps = DEEP;
            r.deep *= min(deeps[r.layer] * f32(r.tile), 24.0);
            // (It goes as the pixels get as wide as the stones in the picture.)
            let kept = 1.0 - smoothstep(0.008, 0.045, pixel / f32(r.tile));
            if (r.deep > 0.15 && kept > 0.0) {
                sun = mix(1.0, relief_lit(r, base, local, up, n, pixel), kept);
            }
        }
    }
    if (rock > 0.004) {
        let made = rock_ground(base, local, n, foot, lie, pixel);
        var colour = made.colour * stain;
        if (bed == 0) {
            colour = skinned(colour, base, local, n, foot, made.shown);
        } else {
            colour *= 0.7;
        }
        if (bed == 0) {
            // (On fresh lava its blocks and walls are as dark as the ground that they came from: red ones had nothing to do with it.)
            // (Whatever lies under it: what comes out of the flows is theirs.)
            let fresh = smoothstep(0.050, 0.038, covers_at(place).earth.x);
            colour = mix(colour, vec3<f32>(0.050, 0.047, 0.047) * (0.55 + min(3.0 * dot(made.colour, vec3<f32>(0.333)), 0.75)) * (1.0 + 0.3 * blot + 0.2 * spot), 0.96 * fresh);
        }
        colour *= hollows(made.shown.high, 0.6);
        lay(&pile, rock, Shown(made.shown.lean, made.shown.high + 0.03, 0.0), colour);
        // Moss on what is level, in the wet.
        let mossy = rock_skin.w * smoothstep(0.62, 0.9, n.y) * smoothstep(0.0, 0.35, blot + 0.6 * spot + 0.15 * hollow) * f32(bed == 0);
        if (mossy > 0.01) {
            let moss = lying_ground(G_HEATH, base, local, foot, 90, 700);
            lay(&pile, rock * mossy * 0.8, Shown(moss.lean * 0.8, moss.high * 0.4 - 0.5 * made.shown.high, 0.0), vec3<f32>(0.085, 0.115, 0.024) * (1.0 + 1.3 * moss.tone) * hollows(moss.high, 0.6));
        }
    }
    if (icy > 0.004) {
        let made = glacier(base, local, n, foot, pixel, told.z, clamp(2.0 * told.y - 1.0, 0.0, 1.0), stain * mix(rock_tone, rock_other, 0.25), blot, spot, field);
        lay(&pile, icy, made.shown, made.colour);
    }
    let left = (1.0 - rock) * (1.0 - icy);
    var stone = mix(rock_tone, rock_other, 0.25) * stain;
    var reeds = 0.0;
    var mosses = 0.0;
    var material = select(select(GRASS, ROCK, rock > 0.5), SNOW, icy > 0.5);
    if (left > 0.004) {
        var c = in_season(covers_at(place), f32(base.z) + local.z, f32(base.y - i32(WATER)) + local.y);
        // (On fresh lava all that lies loose is lava, whatever the rock under it is: there were pale stones on it.)
        stone = mix(stone, vec3<f32>(0.050, 0.045, 0.044) * stain, smoothstep(0.050, 0.038, c.earth.x) * f32(bed == 0));
        var earth = mix(c.earth, c.earth * rock_tone / max(dot(rock_tone, vec3<f32>(0.3333)), 0.02), c.of_rock) * stain;
        if (bed > 0) {
            // (Washed: grains of its rocks, not the red or black soil beside.)
            earth = mix(earth, mix(vec3<f32>(0.33, 0.275, 0.20), stone, 0.45), 0.8);
        }
        if (fallen > 0.01) {
            // (The larger ones lie further down: a wider reading counts for more.)
            let fine = read_twice(G_SCREE, base.xz, local.xz, foot.x.xz, foot.y.xz, 260, 1900, 0.8);
            let shown = Shown(vec3<f32>(fine.x, 0.0, fine.y), fine.z, fine.w);
            lay(&pile, left * fallen * 1.4, shown, stone * (1.0 + 1.0 * shown.tone) * hollows(shown.high, 0.72));
            material = select(material, ROCK, fallen > 0.5);
        }
        // Marshes are soaked: water stands between their tufts, in sheets and puddles of any shape. (Salt and the clay of deserts are pale.)
        if (bed == 0 && !pool && c.mud > 0.04) {
            let soaked = smoothstep(0.05, 0.20, c.mud) * smoothstep(0.19, 0.15, c.earth.x) * smoothstep(0.982, 0.997, n.y) * (1.0 - smoothstep(0.1, 0.5, there.x));
            if (soaked > 0.0) {
                let small = spread_noise(base, local, 410, 87u, pixel);
                let high = read_ground(G_TUSSOCK, base.xz, local.xz, foot.x.xz, foot.y.xz, 330, false).z;
                // (From afar as much of it as there is on the whole.)
                let sharp = mix(0.30, 0.035, 1.0 - smoothstep(40.0, 900.0, pixel));
                // In a swamp it joins into open water, as broad as a room or a field, round the mounds that stand out of it (`isles` in detail.rs).
                let drowned = smoothstep(0.155, 0.225, c.mud);
                // (In some parts, a few hundred metres wide, and hardly any between them: evenly over all of it, from above a marsh was a leopard's skin.)
                let open = select(0.0, spread_noise(base, local, 11300, 88u, pixel) + 0.5 * spread_noise(base, local, 4300, 89u, pixel), drowned > 0.0);
                let parts = 0.9 * field + 0.35 * broad;
                let stands = 0.40 * spot + 0.40 * blot + 0.45 * small + (0.35 + 0.35 * drowned) * hollow - 0.30 * high - 0.135 + 0.55 * parts + drowned * 0.75 * open;
                film = left * soaked * smoothstep(-sharp, sharp, stands) * mix(1.0, 0.6, smoothstep(250.0, 1500.0, pixel));
                // What grows there goes by how wet it is: reeds round the water, then sedge, and on the driest moss and low bushes.
                // (Reeds in beds here and there: all round each patch of water they were its outline.)
                reeds = soaked * smoothstep(-0.34, -0.06, stands) * (1.0 - smoothstep(0.02, 0.16, stands)) * smoothstep(-0.10, 0.22, 0.8 * field - 0.5 * blot + 0.35 * small);
                mosses = soaked * smoothstep(-0.16, -0.42, stands + 0.25 * mottle);
                // Duckweed and moss float where it is still, in rafts.
                rafts = film * drowned * smoothstep(0.02, 0.10, 0.6 * blot + 0.5 * spot + 0.5 * small - 0.5 * open - 0.13);
                small_rafts = small;
            }
        }
        if (reeds + mosses > 0.0) {
            // (Of reeds the dead stems of last year stand among the green ones. Peat moss is green, gold and wine-red.)
            let red = clamp(0.5 + 1.6 * blot + 0.9 * field, 0.0, 1.0);
            c.a = mix(c.a, vec4<f32>(0.10, 1.9, 0.10, 0.05), 0.85 * reeds);
            c.green = mix(c.green, vec3<f32>(0.120, 0.165, 0.045), 0.8 * reeds);
            c.dry = mix(c.dry, vec3<f32>(0.330, 0.265, 0.125), 0.8 * reeds);
            c.a = mix(c.a, c.a * vec4<f32>(0.7, 0.55, 1.0, 1.0) + vec4<f32>(0.0, 0.0, 0.75, 0.0), mosses);
            c.low = mix(c.low, mix(vec3<f32>(0.115, 0.135, 0.035), vec3<f32>(0.160, 0.080, 0.042), 0.7 * red), 0.7 * mosses);
            c.b *= 1.0 - 0.6 * max(reeds, mosses);
            c.mud *= 1.0 - 0.7 * max(reeds, mosses);
        }
        let fresh = smoothstep(0.050, 0.038, c.earth.x) * f32(bed == 0);
        let broke = select(0.0, clinker(field, blot, spot), fresh > 0.0);
        var a = c.a;
        var b = c.b;
        var mud = c.mud;
        var pebbles = 0.0;
        if (bed > 0) {
            a = vec4<f32>(0.0);
            b = vec4<f32>(0.25, 0.25, 0.9, 0.0);
            mud = 0.0;
            // A river's bed: stones that it rolled, sand where it slows.
            pebbles = select(0.35 * smoothstep(-0.1, 0.25, field + 0.5 * blot) * smoothstep(0.0, 0.35, stones + there.x), 1.6, bed >= 2);
            b.z *= select(1.0, clamp(0.55 + 2.2 * blot + 1.6 * field, 0.05, 2.2), bed >= 2);
        } else {
            // Grass is lush in the hollows and thin on what stands out; steep ground is stony.
            let dry = 0.55 * hollow + 0.55 * field + 0.5 * blot - 0.8 * mottle;
            // (Not in a sand sea, which is sand however steep: the last of its gravel was all that stood on the folds of dunes, blue and grey.)
            let loose = smoothstep(0.85, 0.98, c.b.z) * (1.0 - smoothstep(0.20, 0.30, c.of_rock));
            let steep = smoothstep(0.90, 0.72, n.y) * (1.0 - loose);
            a *= max(vec4<f32>(1.0 + 0.9 * dry, 1.0 - 1.0 * dry + 0.5 * steep, 1.0 + 1.5 * (field - 0.6 * blot + 0.4 * spot), 1.0 + 1.0 * (hollow - field)), vec4<f32>(0.0));
            b *= max(vec4<f32>(1.0 - 0.8 * dry + 1.4 * steep + 0.9 * spot, 1.0 - 1.2 * hollow + 1.2 * blot + 0.8 * steep, 1.0 + 1.6 * hollow + 1.0 * field - 1.2 * steep, 1.0 + 1.5 * hollow + 0.8 * blot), vec4<f32>(0.0));
            b.z = max(b.z, 0.7 * loose * c.b.z);
            // (In a country of snow it lies on round tops too: with none there, the few stones of it were all there was.)
            b.w = max(b.w, 0.45 * c.b.w * step(0.5, c.b.w));
            // Near bare rock the ground is thin and full of its stones.
            let thin = smoothstep(0.05, 0.6, there.x);
            b.y += 0.55 * thin * (1.0 - min(b.w, 1.0));
            b.x += 0.25 * thin * (1.0 - min(b.w, 1.0));
            // Snow that is left lies in drifts: in hollows and on the sides that the sun does not reach. (Thin everywhere, it was milk poured over the land.)
            if (c.b.w > 0.0 && c.b.w < 0.5) {
                let kept = 0.55 * blot + 0.45 * spot + 0.55 * hollow - 0.45 * n.z + 0.25 * mottle;
                // (From afar, where the noises have gone, as much of it as there is.)
                let sharp = mix(0.5, 0.05, 1.0 - smoothstep(200.0, 2500.0, pixel));
                b.w = 3.0 * smoothstep(-sharp, sharp, kept - 0.52 + 1.7 * c.b.w);
            }
            if (pool) {
                a *= 0.1;
                b = vec4<f32>(1.0, 0.05, 0.0, 0.0);
            }
            mud *= max(1.0 + 1.8 * hollow - 2.0 * steep + 0.8 * blot, 0.0);
            // Beaches of rolled stones, on some coasts.
            // (The sand gives way to them: laid under both, its ripples showed through and there was no such beach.)
            let rolled = smoothstep(0.03, 0.11, spread_noise(base, local, 520000, 85u, pixel) + 0.12 * field + 0.08 * blot) * smoothstep(0.05, 0.5, there.w);
            pebbles = 1.6 * b.z * rolled;
            b.z *= 1.0 - 0.97 * rolled;
            // By water: mud, stones and no heath, and grass where the land beyond is bare.
            b.x += 0.35 * there.w;
            a.x += 0.9 * there.w * smoothstep(0.02, 0.2, c.a.x + c.a.y + c.a.z) * clamp(0.7 + 1.2 * blot, 0.0, 1.0);
        }
        if (pool) {
            earth *= 0.45;
        }
        // A sandy coast (coast.rs): bare sand, then dunes that marram grass holds, thick on their tops and thin between.
        var marram = 0.0;
        if (coast > 0.0 && bed == 0) {
            // (From nothing on: what the noises add began at once where the coast does, along a line.)
            let sandy = smoothstep(0.0, 0.22, coast + 0.10 * blot + 0.08 * spot + 0.10 * field) * smoothstep(0.0, 0.10, coast);
            // (In a desert, whose own sand is red, these are its dunes: nothing holds them, and they are of that sand. `Atlas::ground`)
            let desert = smoothstep(2.0, 3.2, c.earth.x / max(c.earth.z, 0.01)) * smoothstep(0.15, 0.5, c.b.z);
            marram = (1.0 - desert) * sandy * smoothstep(0.62, 0.42, coast + 0.10 * spot) * smoothstep(-0.10, 0.28, 0.12 + 0.55 * blot + 0.6 * spot - 0.35 * hollow + 0.5 * (0.42 - coast));
            a *= 1.0 - sandy;
            b *= 1.0 - sandy;
            mud *= 1.0 - sandy;
            pebbles *= 1.0 - sandy;
            b.z += sandy * (1.0 - 0.72 * marram);
            a.y += 0.95 * marram;
            earth = mix(earth, mix(mix(vec3<f32>(0.50, 0.43, 0.32), stone, 0.22) * (1.0 + 0.10 * field), c.earth * stain, desert), sandy);
        }
        // Where the waves of the sea run up nothing grows: sand where the coast has any, and rolled stones. What the last ones reached is dark and wet.
        if (there.w > 0.02 && bed == 0) {
            let over = f32(base.y - i32(WATER)) + local.y + 45.0 * blot + 20.0 * spot;
            let washed = smoothstep(0.02, 0.15, there.w) * (1.0 - smoothstep(110.0, 210.0, over)) * smoothstep(-400.0, -300.0, over) * (1.0 - 0.85 * smoothstep(0.08, 0.35, c.mud));
            if (washed > 0.0) {
                a *= 1.0 - washed;
                b *= vec4<f32>(1.0 - washed, 1.0 - washed, 1.0, 1.0);
                mud *= 1.0 - washed;
                let sandy = smoothstep(0.0, 0.3, coast);
                b.z += washed * mix(0.30, 1.6 * clamp(0.95 - 1.8 * field, 0.15, 1.0), sandy);
                b.y += 0.5 * washed * (1.0 - sandy);
                pebbles += 1.4 * washed * mix(1.0, smoothstep(0.05, 0.35, field + 0.3 * blot), sandy);
                earth = mix(earth, mix(vec3<f32>(0.46, 0.39, 0.285), stone, mix(0.7, 0.25, sandy)), washed) * mix(1.0, 0.55, washed * (1.0 - smoothstep(25.0, 60.0, over)));
            }
        }
        let sum = left * (1.0 - 0.9 * fallen) / max(dot(a, vec4<f32>(1.0)) + dot(b, vec4<f32>(1.0)) + mud + pebbles, 1e-3);
        a *= sum;
        b *= sum;
        mud *= sum;
        pebbles *= sum;
        let least = 0.012;
        // (Grass goes from its lush colour to its dry one in fields, patches and tufts.)
        // (By rivers and lakes it is green when all else is dry.)
        let parched = clamp(0.40 - 0.75 * there.w + 0.75 * broad - 0.5 * hollow - 0.9 * field - 0.6 * blot - 0.4 * spot + 0.9 * mottle, 0.0, 1.0);
        let bloom = flowers(c.bloom, base, local, foot, blot, spot, field, f32(bed == 0 && !pool));
        if (a.x > least) {
            let g = lying_ground(G_TURF, base, local, foot, 150, 1300);
            let colour = mix(c.green, c.dry, clamp(0.55 * parched + 0.45 * g.tone, 0.0, 1.0)) * (1.0 + 0.55 * g.tone) * hollows(g.high, 0.75);
            lay(&pile, a.x, Shown(g.lean * 0.7, g.high * 0.55 + 0.02, 0.0), mix(colour, bloom.rgb * (1.0 + 0.5 * g.tone), bloom.a));
        }
        if (a.y > least) {
            let g = lying_ground(G_TUSSOCK, base, local, foot, 330, 2100);
            let grown = smoothstep(-0.30, 0.02, g.high);
            let blades = mix(mix(c.green, c.dry, clamp(0.35 + 0.75 * parched + 0.5 * g.tone, 0.0, 1.0)), mix(vec3<f32>(0.115, 0.150, 0.062), vec3<f32>(0.34, 0.31, 0.16), clamp(0.40 + 0.9 * g.tone + 0.5 * field, 0.0, 1.0)), min(marram / max(a.y / sum, 1e-3), 1.0));
            let colour = mix(earth, blades, grown) * (1.0 + 0.6 * g.tone) * hollows(g.high, 0.55);
            lay(&pile, a.y, Shown(g.lean * 0.8, g.high * 0.7 + 0.03, 0.0), mix(colour, bloom.rgb * (1.0 + 0.5 * g.tone), 0.8 * bloom.a));
        }
        if (a.z > least) {
            let g = lying_ground(G_HEATH, base, local, foot, 210, 1500);
            lay(&pile, a.z, Shown(g.lean, g.high * 0.8 + 0.04, 0.0), mix(mix(c.low, c.green, 0.35 * parched) * (1.0 + 1.1 * g.tone) * hollows(g.high, 0.75), bloom.rgb * (1.0 + 0.5 * g.tone), 0.9 * bloom.a));
        }
        if (a.w > least) {
            let g = lying_ground(G_LITTER, base, local, foot, 140, 1100);
            lay(&pile, a.w, Shown(g.lean, g.high * 0.5, 0.0), mix(vec3<f32>(0.135, 0.075, 0.036), vec3<f32>(0.25, 0.155, 0.075), clamp(0.4 + 1.6 * g.tone, 0.0, 1.0)) * hollows(g.high, 0.65));
        }
        if (fresh > 0.01 && b.x + b.y > least) {
            // Lava: a skin with ropes and plates, grey and a little blue where it is smooth, and elsewhere clinker, brown with rust. Pale lichen on the oldest of it.
            let all = (b.x + b.y) * fresh;
            b.x *= 1.0 - fresh;
            b.y *= 1.0 - fresh;
            let rust = smoothstep(0.05, 0.55, 0.8 * broad + 0.7 * blot + 0.5 * mottle);
            let lichen = smoothstep(0.10, 0.50, 0.6 * spot - 0.6 * blot + 0.7 * mottle + 0.4 * hollow);
            if (broke < 0.99) {
                let g = lying_ground(G_ROPES, base, local, foot, 310, 2300);
                let skin = mix(mix(vec3<f32>(0.060, 0.060, 0.065), vec3<f32>(0.090, 0.066, 0.053), 0.7 * rust), vec3<f32>(0.120, 0.124, 0.104), 0.55 * lichen);
                lay(&pile, all * (1.0 - broke), Shown(g.lean, g.high * 0.8, 0.0), skin * stain * (1.0 + 0.9 * g.tone) * hollows(g.high, 0.72));
                glassy = all * (1.0 - broke) * (1.0 - lichen) * (1.0 - 0.6 * rust);
            }
            if (broke > 0.01) {
                let g = lying_ground(G_LAVA, base, local, foot, 260, 2700);
                let crust = mix(vec3<f32>(0.046, 0.042, 0.041), vec3<f32>(0.100, 0.052, 0.034), 0.75 * rust);
                lay(&pile, all * broke, Shown(g.lean * 1.2, g.high, 0.0), mix(crust, vec3<f32>(0.115, 0.118, 0.095), 0.35 * lichen) * stain * (1.0 + 1.0 * g.tone) * hollows(g.high, 0.75));
            }
        }
        if (b.x > least) {
            let g = lying_ground(G_SOIL, base, local, foot, 230, 1700);
            lay(&pile, b.x, Shown(g.lean, g.high * 0.8 - 0.03, 0.0), earth * (1.0 + 0.9 * g.tone) * hollows(g.high, 0.45));
        }
        if (b.y > least) {
            let g = lying_ground(G_GRAVEL, base, local, foot, 210, 1900);
            let out = smoothstep(-0.16, 0.05, g.high);
            lay(&pile, b.y, Shown(g.lean, g.high * 0.9, 0.0), mix(earth * 0.92, stone * (1.0 + 0.9 * g.tone), 0.8 * out) * hollows(g.high, 0.4));
        }
        if (b.z > least) {
            let sand = sand_ground(base, local, n, foot, max(f32(bed > 0), 0.85 * smoothstep(0.0, 0.2, coast)));
            let grain = mix(earth, earth * vec3<f32>(1.10, 0.97, 0.82), clamp(0.5 + sand.tone, 0.0, 1.0)) * (1.0 + 0.45 * sand.tone);
            lay(&pile, b.z, Shown(sand.lean, sand.high * 0.4, 0.0), grain * hollows(sand.high, 0.18) * mix(1.0, 0.62, 0.6 * there.w * f32(bed == 0)));
        }
        if (b.w > least) {
            let g = lying_ground(G_SNOW, base, local, foot, 420, 3700);
            let white = mix(vec3<f32>(0.80, 0.84, 0.90), vec3<f32>(0.90, 0.905, 0.91), clamp(0.5 + g.high + g.tone, 0.0, 1.0));
            // (Where it is steep the wind has swept it off, and old ice is blue.)
            let old = c.b.w * smoothstep(0.80, 0.45, n.y) * clamp(0.75 + 1.5 * g.tone, 0.0, 1.0);
            let ice = mix(vec3<f32>(0.30, 0.55, 0.68), vec3<f32>(0.10, 0.32, 0.47), smoothstep(0.55, 0.15, n.y));
            // (It fills what is low, and leaves what stands out.)
            lay(&pile, b.w * 1.6, Shown(g.lean, g.high * 0.25 + 0.10, 0.0), mix(white, ice, 0.85 * old));
            material = select(material, SNOW, b.w > 0.5);
        }
        if (mud > least) {
            let g = lying_ground(G_MUD, base, local, foot, 240, 2300);
            // (A crust of salt is mud the other way round: its plates grow and push each other up, and their edges are the whitest.)
            let salt = smoothstep(0.55, 0.68, c.earth.y);
            let up = mix(1.0, -0.55, salt);
            lay(&pile, mud, Shown(g.lean * up, g.high * 0.6 * up, 0.0), earth * mix((1.0 + 0.6 * g.tone) * hollows(g.high, 0.6), 0.90 + 0.35 * smoothstep(-0.02, -0.30, g.high) + 0.25 * g.tone + 0.14 * blot, salt));
        }
        if (pebbles > least) {
            let g = lying_ground(G_PEBBLES, base, local, foot, 190, 1500);
            let sort = clamp(0.5 + 1.2 * g.tone, 0.0, 1.0);
            lay(&pile, pebbles, Shown(g.lean, g.high * 0.9, 0.0), mix(stone, mix(vec3<f32>(0.17, 0.17, 0.175), vec3<f32>(0.56, 0.54, 0.50), sort), 0.55) * (1.0 + 0.5 * g.tone) * hollows(g.high, 0.75));
        }
        if (material == GRASS && b.z + b.y + b.x + mud + pebbles > 0.6) {
            material = SAND;
        }
    }
    film *= 1.0 - smoothstep(0.5, 3.0, lies);
    var lean = pile.lean / pile.all * (1.0 - 0.95 * film);
    var colour = max(pile.colour / pile.all, vec3<f32>(0.004));
    // (Its bed is black and shows little.)
    // (But black as it was, seen from above a marsh was burnt ground: there is light in brown water, and plants stand in it.)
    colour = mix(colour, mix(colour * vec3<f32>(0.36, 0.34, 0.26), vec3<f32>(0.030, 0.027, 0.014), 0.55), film);
    colour = mix(colour, vec3<f32>(0.062, 0.078, 0.022) * (1.0 + 0.9 * mottle + 0.5 * spot + 0.4 * small_rafts), 0.85 * rafts);
    film *= 1.0 - 0.92 * rafts;
    // The winter's snow: first a dusting in hollows and drifts, then all of
    // it, and last what is steep. None where waves and rivers reach.
    if (lies > 0.3 && under == 0) {
        let need = 0.6 + 6.0 * clamp(0.5 + 0.8 * blot + 0.6 * spot + 0.5 * field - 0.45 * hollow, 0.0, 1.2) + 34.0 * (1.0 - n.y);
        let dry = smoothstep(120.0, 320.0, f32(base.y - i32(WATER)) + local.y);
        let snowed = smoothstep(need, 1.25 * need + 1.5, lies) * smoothstep(0.48, 0.72, n.y) * dry * (1.0 - icy);
        if (snowed > 0.004) {
            let g = lying_ground(G_SNOW, base, local, foot, 420, 3700);
            let white = mix(vec3<f32>(0.78, 0.82, 0.89), vec3<f32>(0.89, 0.90, 0.915), clamp(0.5 + g.high + g.tone, 0.0, 1.0));
            // (Deep snow has a surface of its own, thin snow that of what it lies on.)
            colour = mix(colour, white, snowed);
            lean = mix(lean, g.lean * 0.8, snowed * smoothstep(1.0, 9.0, lies));
            sun = mix(sun, 1.0, snowed);
            material = select(material, SNOW, snowed > 0.5);
        }
    }
    return GroundLook(colour, normalize(n - (lean - n * dot(lean, n))), material, sun);
}

// The face of ice that has broken off: columns of three sizes that go up all of it. (Laid as broken rock, it was rock.)
fn broken_ice(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot) -> Shown {
    var on = pow(abs(n.xz), vec2<f32>(4.0));
    on /= max(on.x + on.y, 1e-6);
    var shown = Shown(vec3<f32>(0.0), 0.0, 0.0);
    for (var k = 0; k < 2; k++) {
        if (on[k] < 0.03) {
            continue;
        }
        let x = k == 0;
        let at = vec2<i32>(select(base.x, base.z, x), base.y);
        let part = vec2<f32>(select(local.x, local.z, x), local.y);
        let dx = vec2<f32>(select(foot.x.x, foot.x.z, x), foot.x.y);
        let dy = vec2<f32>(select(foot.y.x, foot.y.z, x), foot.y.y);
        // Upright here and aslant there, and where a slab came off hardly any: a smooth face, with the shells it broke along.
        let own = land_noise(at, part, 2900, 341u) + 0.4 * land_noise(at, part, 900, 342u);
        let leans = smoothstep(-0.06, 0.06, land_noise(at, part, 4300, 343u));
        let columns = smoothstep(-0.20, 0.16, own);
        let aslant = vec2<i32>(at.x + at.y / 3, at.y);
        let over = f32(at.y - 3 * (at.y / 3)) / 3.0;
        let p2 = vec2<f32>(part.x + over + part.y / 3.0, part.y);
        let dx2 = vec2<f32>(dx.x + dx.y / 3.0, dx.y);
        let dy2 = vec2<f32>(dy.x + dy.y / 3.0, dy.y);
        var large = read_ground(G_FLUTES, aslant + 977, p2, dx2, dy2, 11300, false);
        large.y += large.x / 3.0;
        var small = read_ground(G_FLUTES, at, part, dx, dy, 2700, false);
        var slanted = read_ground(G_FLUTES, aslant, p2, dx2, dy2, 3100, false);
        slanted.y += slanted.x / 3.0;
        let shells = read_twice(G_MASSIVE, at, part, dx, dy, 700, 3700, 0.9);
        let read = (0.15 + 0.6 * columns) * (0.75 * large + 0.6 * mix(small, slanted, leans)) + (1.0 - 0.75 * columns) * 0.9 * shells;
        shown.lean += on[k] * select(vec3<f32>(read.xy, 0.0), vec3<f32>(0.0, read.y, read.x), x);
        shown.high += on[k] * 0.6 * read.z;
        shown.tone += on[k] * 0.6 * read.w;
    }
    shown.lean /= sqrt(1.0 + dot(shown.lean, shown.lean) / 4.0);
    return shown;
}

// The years of ice in a face: each layer as it lay on the ground it came from, a little bent. How dark its dirt is (0 to 1), how much paler or bluer it is than others, and how it stands out (the lean).
fn ice_years(base: vec3<i32>, local: vec3<f32>, pixel: f32) -> vec3<f32> {
    let bend = 420.0 * land_noise(base.xz, local.xz, 9000, 351u) + 110.0 * land_noise(base.xz, local.xz, 2300, 352u) + 9.0 * land_noise(base.xz, local.xz, 310, 353u);
    let whole = floor(local.y + bend);
    let at = base.y + i32(whole);
    let into = local.y + bend - whole;
    var told = vec3<f32>(0.0);
    var sizes = array<i32, 3>(1300, 370, 95);
    for (var k = 0; k < 3; k++) {
        let size = sizes[k];
        let seen = 1.0 - smoothstep(0.08, 0.35, pixel / f32(size));
        if (seen <= 0.0) {
            continue;
        }
        let own = land_noise(vec2<i32>(at, 17), vec2<f32>(into, 0.0), size, 354u + u32(k));
        let next = land_noise(vec2<i32>(at + size / 12, 17), vec2<f32>(into, 0.0), size, 354u + u32(k));
        // (A line of dirt where one summer ended: not all along, and not each year.)
        let there = smoothstep(-0.12, 0.22, land_noise(base.xz + at, local.xz, 5 * size, 361u + u32(k)));
        told.x = max(told.x, seen * there * (1.0 - smoothstep(0.015, 0.09, abs(own))));
        told.y += seen * own * 0.8;
        told.z += seen * (next - own) * 1.6;
    }
    return told;
}

// Ice that flows: under snow high up; bare on a glacier's tongue, grey and blue, wet and dirty, with the rubble it carries.
fn glacier(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, pixel: f32, tongue_in: f32, rubble: f32, stone: vec3<f32>, blot: f32, spot: f32, field: f32) -> Rock {
    let snow = lying_ground(G_SNOW, base, local, foot, 420, 3700);
    // (Snow is left in patches where the two meet, the last of it in the hollows.)
    let bare = max(smoothstep(0.30, 0.62, tongue_in + 0.35 * field + 0.10 * blot + 0.08 * spot), smoothstep(0.86, 0.66, n.y));
    let white = mix(vec3<f32>(0.80, 0.84, 0.90), vec3<f32>(0.90, 0.905, 0.91), clamp(0.5 + snow.high + snow.tone, 0.0, 1.0));
    var colour = white;
    var lean = snow.lean * 0.5;
    var high = snow.high * 0.15;
    if (bare > 0.004) {
        // Smooth, with thin cracks and dust along them. (Gravel laid under it made it grainy.)
        let crust = lying_ground(G_ICE, base, local, foot, 900, 6100);
        // Blue where it is fresh and steep, white where air is left in it, grey with dust where it is old.
        let steep = smoothstep(0.80, 0.50, n.y);
        var face_ = Shown(vec3<f32>(0.0), 0.0, 0.0);
        if (steep > 0.01) {
            face_ = broken_ice(base, local, n, foot);
        }
        let old = mix(vec3<f32>(0.70, 0.77, 0.80), vec3<f32>(0.87, 0.88, 0.87), clamp(0.5 + 1.1 * field + 0.7 * crust.tone, 0.0, 1.0));
        // Columns are white on their backs and turquoise on their sides.
        let face = mix(vec3<f32>(0.30, 0.62, 0.73), vec3<f32>(0.76, 0.87, 0.91), smoothstep(-0.30, 0.30, face_.high + 0.45 * blot + 0.40 * field));
        let fresh = face * (1.0 + 0.7 * face_.tone);
        var ice = mix(old, fresh, clamp(0.97 * steep + 0.16 * smoothstep(-0.2, 0.4, field) * (1.0 - steep), 0.0, 1.0));
        // Its blades from afar, where the ground has none any more: light tips, and blue between them.
        let afar = smoothstep(100.0, 260.0, pixel) * tongue_in * (1.0 - steep);
        if (afar > 0.01) {
            let torn = land_noise(base.xz, local.xz, 3100, 333u) + 0.7 * (1.0 - smoothstep(0.15, 0.5, pixel / 1200.0)) * land_noise(base.xz, local.xz, 1200, 334u);
            ice = mix(ice, mix(vec3<f32>(0.86, 0.89, 0.91), vec3<f32>(0.34, 0.55, 0.68), smoothstep(-0.22, 0.32, torn)), 0.28 * afar * (1.0 - smoothstep(0.25, 0.7, pixel / 3100.0)));
        }
        let dust = smoothstep(-0.25, 0.6, 0.30 * blot + 0.35 * spot + 0.5 * field + 0.5 * crust.tone) * (1.0 - steep);
        ice *= 1.0 - 0.20 * dust;
        ice *= 1.0 + 0.5 * crust.tone * (1.0 - steep);
        var broken = Shown(crust.lean, crust.high * 0.5, 0.0);
        if (steep > 0.01) {
            broken = Shown(mix(broken.lean, face_.lean, steep), mix(broken.high, face_.high, steep), 0.0);
            // Its years, one over the other.
            let years = ice_years(base, local, pixel);
            broken.lean.y += steep * years.z;
            ice *= 1.0 + 0.45 * steep * years.y;
            ice = mix(ice, mix(vec3<f32>(0.22, 0.42, 0.50), vec3<f32>(0.30, 0.28, 0.25), smoothstep(-0.1, 0.2, blot)), 0.62 * steep * years.x);
            // Deep in the clefts it is a dark blue, and in some the dirt of its top has run down.
            let cleft = steep * smoothstep(-0.10, -0.34, face_.high);
            ice = mix(ice, mix(vec3<f32>(0.07, 0.33, 0.48), vec3<f32>(0.16, 0.13, 0.10), 0.6 * smoothstep(0.15, 0.45, field - 0.4 * blot)), 0.7 * cleft);
        }
        colour = mix(colour, ice, bare);
        lean = mix(lean, broken.lean, bare);
        high = mix(high, broken.high, bare);
    }
    let there = smoothstep(0.30, 0.62, rubble + 0.35 * blot + 0.35 * spot) * (1.0 - 0.6 * smoothstep(0.8, 0.5, n.y));
    if (there > 0.004) {
        let fine = read_twice(G_SCREE, base.xz, local.xz, foot.x.xz, foot.y.xz, 260, 1900, 0.8);
        colour = mix(colour, mix(stone, vec3<f32>(0.24, 0.235, 0.225), 0.4) * (1.0 + 1.0 * fine.w) * hollows(fine.z, 0.72), there);
        lean = mix(lean, vec3<f32>(fine.x, 0.0, fine.y), there);
    }
    return Rock(Shown(lean, high, 0.0), colour);
}

// The flowers at a place: their colour, and whether there is one. In drifts of many, and none for a while.
fn flowers(kind: vec4<f32>, base: vec3<i32>, local: vec3<f32>, foot: Foot, blot: f32, spot: f32, field: f32, open: f32) -> vec4<f32> {
    let many = kind.a * open * smoothstep(-0.05, 0.40, 0.55 * field + 0.6 * blot + 0.5 * spot);
    if (many <= 0.01) {
        return vec4<f32>(0.0);
    }
    // (Each is a rolled stone of another picture, laid small: they are as round and as far apart.)
    let g = read_ground(G_PEBBLES, base.xz, local.xz, foot.x.xz, foot.y.xz, 170, true);
    let far = smoothstep(0.08, 0.40, max(length(foot.x.xz), length(foot.y.xz)) * 0.45);
    let one = smoothstep(0.06, 0.20, g.w) * smoothstep(-0.10, 0.12, g.z);
    // (Too small to be seen one by one, they tint the grass.)
    return vec4<f32>(kind.rgb, many * mix(one, 0.16, far));
}

// Sand: ripples across the wind, which blows one way all over the world, small ones on larger ones; smooth where it slides.
// (Dunes are shapes of the land: detail.rs.)
fn sand_ground(base: vec3<i32>, local: vec3<f32>, n: vec3<f32>, foot: Foot, calm: f32) -> Shown {
    // (`calm`: 1 where no wind lays it in long ripples: under water. Along and across the wind, whole numbers in both: the way of a triangle of 3, 4 and 5.)
    let fine = read_ground(G_RIPPLES, base.xz, local.xz, foot.x.xz, foot.y.xz, 260, true);
    let wide = read_ground(G_RIPPLES, base.xz + 71, local.xz, foot.x.xz, foot.y.xz, 3100, true);
    let slides = smoothstep(0.96, 0.89, n.y);
    let much = (1.0 - slides) * mix(1.0, 0.4, calm);
    let lean = fine.xy * much + mix(0.7, 0.1, calm) * wide.xy * (1.0 - slides);
    return Shown(vec3<f32>(lean.x, 0.0, lean.y), 0.6 * fine.z * much + mix(0.6, 0.1, calm) * wide.z * (1.0 - slides), (0.45 * fine.w + 0.7 * wide.w) * (1.0 - 0.8 * slides));
}
