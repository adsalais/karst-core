// What the month does to colours, and the grounds' plain colours.
// (globals.wgsl comes before this file.)

// The seasons, from Karst: what the month does to the grass's colour and
// to the leaves, which turn and fall. (Not here yet: the blades, the
// flowers, the leaves on the ground.)

// How dry the grass is: green in summer, straw by November, and green again
// from March to mid-May.
fn grass_dry(m: f32) -> f32 {
    return select(1.0 - smoothstep(2.0, 4.3, m), smoothstep(8.0, 11.5, m), m > 6.0);
}

// (A generated world.) How much of the year's seasons a place has, by how far
// north it is: `strength` in climate.rs. `z`: its place in the world (cm).
fn seasons_at(z: f32) -> f32 {
    let lat = mix(LATITUDES.x, LATITUDES.y, NORTH.x - z * NORTH.y);
    // (The middle latitudes lie further south than on an even scale: world-store's climate.rs.)
    return smoothstep(SEASONS.x, SEASONS.y, lat + 4.0 * exp(-pow((lat - 38.0) / 14.0, 2.0)));
}

// What the month does to the plants of the north, 0 to 1: x, how new they
// are; y, how far they have turned; z, how dead they are; w, how much in
// flower. `up`: how high above the sea (cm): in the mountains, and far north, summer is shorter.
fn season_of(z: f32, up: f32) -> vec4<f32> {
    let m = globals.clock.y;
    let late = 0.5 * clamp(up / 150000.0, 0.0, 1.5) + 0.7 * smoothstep(0.72, 0.95, NORTH.x - z * NORTH.y);
    let turned = smoothstep(8.2 - late, 9.6 - late, m) * (1.0 - smoothstep(10.4 - late, 11.6 - late, m));
    let dead = select(1.0 - smoothstep(2.6 + late, 4.1 + late, m), smoothstep(10.0 - late, 11.5 - late, m), m > 6.0);
    let fresh = smoothstep(2.8 + late, 4.0 + late, m) * (1.0 - smoothstep(4.6 + late, 5.9 + late, m));
    let flowers = smoothstep(3.3 + late, 4.4 + late, m) * (1.0 - smoothstep(7.4, 8.6 - 0.5 * late, m));
    return vec4<f32>(fresh, turned, dead, flowers);
}

// How new the leaves are: small, pale and yellow-green in April.
fn leaf_fresh(m: f32) -> f32 {
    return 1.0 - smoothstep(3.2, 4.8, m);
}

// How much of its foliage a broadleaf tree carries (pines and firs keep
// theirs): leaves fall from October to mid-December and grow back from
// mid-March to mid-May. (Karst's, as the two that follow.)
// Newly fallen leaves on the ground: from late September, thickest in
// November and December, rotting away by mid-March. (Karst's.)
fn leaf_fall(m: f32) -> f32 {
    return select(1.0 - smoothstep(0.0, 2.5, m), smoothstep(9.2, 10.8, m), m > 6.0);
}

fn leaf_cover(m: f32) -> f32 {
    return select(smoothstep(2.4, 4.3, m), 1.0 - smoothstep(9.9, 11.4, m), m > 7.0);
}

// The same for each kind of tree (`leaf_kind`), now: its own calendar
// where it has one, the common one (`leaf_cover`) for the rest. A
// ginkgo keeps its leaves till they are all yellow, then drops them in
// two weeks. A cherry is covered from late March: by its flowers first
// (`cherry_flowers`), which its leaves take the place of. A fern comes
// up late and is down before the trees are bare.
fn leaf_cover_of(kind: u32) -> f32 {
    let m = globals.clock.y;
    if (kind == 2u && m > 7.0) {
        return 1.0 - smoothstep(10.35, 10.75, m);
    }
    if (kind == 4u && m <= 7.0) {
        return smoothstep(2.2, 2.9, m);
    }
    if (kind == 5u) {
        // (A fern: up from April to mid-May, down in the second half of November.)
        return select(smoothstep(3.0, 4.6, m), 1.0 - smoothstep(10.5, 11.0, m), m > 7.0);
    }
    return leaf_cover(m);
}

// Is a cherry's spray its flowers now, or its leaves? In flower from
// late March; each spray goes to leaf at its own date, by its number
// (`own`, 0 to 1), the first on the 10th of April and the last on the
// 20th of May, more of them late than early: the crown is pink, then
// pink and green for five weeks, then green.
// (They all went on one day: a pink tree one morning, a green one the
// next. Then evenly over three weeks, to the 1st of May: the tree was
// green by the 20th of April, a spray of leaves hiding more than a
// spray of flowers does.)
const CHERRY_LEAFS: vec2<f32> = vec2<f32>(3.3, 4.65);
// (The power of a spray's number its date goes by: under 1, later.)
const CHERRY_LATE: f32 = 0.55;

fn cherry_flowers(own: f32) -> bool {
    return globals.clock.y > 2.0 && globals.clock.y < mix(CHERRY_LEAFS.x, CHERRY_LEAFS.y, pow(own, CHERRY_LATE));
}

// (A little pinker than at first, which was 0.85, 0.62, 0.68: nearly white in the sun.)
const CHERRY_PINK: vec3<f32> = vec3<f32>(0.86, 0.54, 0.64);

// How far the leaves have turned to their autumn colour (September to mid-October).
fn leaf_turn(m: f32) -> f32 {
    return smoothstep(8.5, 10.3, m);
}

// A broadleaf's leaves through the year. `c`: their summer colour; `v`:
// a number (0 to 1) that differs from spray to spray, so that a tree
// turns spray by spray and not all in one tone. (An oak's: orange-brown
// to rust.)
// The same for a crown seen whole, where single sprays are not: the
// middle spray's, but for a cherry going from flower to leaf, which is
// the two colours by the share of its sprays in each.
fn season_leaf_mean(kind: u32) -> vec3<f32> {
    let m = globals.clock.y;
    let leaves = season_leaf(leaf_summer(kind), kind, -1.0);
    if (kind == 4u && m > 2.0 && m < CHERRY_LEAFS.y) {
        return mix(CHERRY_PINK, leaves, pow(clamp((m - CHERRY_LEAFS.x) / (CHERRY_LEAFS.y - CHERRY_LEAFS.x), 0.0, 1.0), 1.0 / CHERRY_LATE));
    }
    return leaves;
}

// (`v` below 0: the middle spray's, and a cherry's as in leaf.)
fn season_leaf(c: vec3<f32>, kind: u32, v_in: f32) -> vec3<f32> {
    let v = select(v_in, 0.5, v_in < 0.0);
    let m = globals.clock.y;
    // New leaves are pale and yellow-green.
    var o = c * mix(vec3<f32>(1.0), vec3<f32>(1.32, 1.28, 0.72), leaf_fresh(m));
    if (kind == 4u && v_in >= 0.0 && cherry_flowers(v)) {
        return CHERRY_PINK;
    }
    let turn = leaf_turn(m + (v - 0.5) * 0.9);
    if (turn <= 0.0) {
        return o;
    }
    // (An oak orange-brown to rust and a birch yellow to gold, Karst's; a ginkgo one clear yellow.)
    var a = mix(vec3<f32>(0.50, 0.25, 0.045), vec3<f32>(0.34, 0.15, 0.045), v);
    if (kind == 1u) {
        a = mix(vec3<f32>(0.66, 0.50, 0.05), vec3<f32>(0.62, 0.36, 0.04), v);
    } else if (kind == 2u) {
        a = mix(vec3<f32>(0.86, 0.66, 0.04), vec3<f32>(0.80, 0.57, 0.03), v);
    } else if (kind == 3u) {
        // (A maple: scarlet.)
        a = mix(vec3<f32>(0.74, 0.06, 0.035), vec3<f32>(0.80, 0.20, 0.03), v);
    } else if (kind == 4u) {
        // (A cherry: orange to red.)
        a = mix(vec3<f32>(0.80, 0.36, 0.05), vec3<f32>(0.66, 0.14, 0.05), v);
    } else if (kind == 5u) {
        // (A fern: rust.)
        a = mix(vec3<f32>(0.46, 0.23, 0.06), vec3<f32>(0.36, 0.15, 0.05), v);
    }
    // The last leaves to hang on are brown.
    a = mix(a, vec3<f32>(0.27, 0.15, 0.07), smoothstep(10.4, 11.4, m) * 0.7);
    return mix(o, a * clamp(dot(c, vec3<f32>(0.3, 0.6, 0.1)) / 0.14, 0.35, 2.2), turn);
}

// The summer colour of leaves (an oak's).
const LEAF: vec3<f32> = vec3<f32>(0.075, 0.19, 0.045);

// Is it a broadleaf's foliage: what falls in autumn?
fn is_broadleaf(material: u32) -> bool {
    return material == LEAVES || material == BIRCH_LEAVES || material == GINKGO_LEAVES || material == MAPLE_LEAVES || material == CHERRY_LEAVES || material == FERN_LEAVES;
}

// Needles: a fir's kind of foliage, kept all year, in a fir's sprays (a fir's and a pine's, and a juniper's).
fn is_needles(material: u32) -> bool {
    return material == NEEDLES || material == JUNIPER;
}

// Whose leaves: 0 an oak's, 1 a birch's, 2 a ginkgo's, 3 a maple's, 4 a cherry's, 5 a fern's fronds.
fn leaf_kind(material: u32) -> u32 {
    return select(select(select(select(select(0u, 1u, material == BIRCH_LEAVES), 2u, material == GINKGO_LEAVES), 3u, material == MAPLE_LEAVES), 4u, material == CHERRY_LEAVES), 5u, material == FERN_LEAVES);
}

// Their summer colour (a birch's a light, fresh yellow-green, Karst's; a ginkgo's lighter and yellower than an oak's).
fn leaf_summer(kind: u32) -> vec3<f32> {
    switch kind {
        case 1u: { return LEAF * vec3<f32>(1.42, 1.40, 0.95); }
        case 2u: { return LEAF * vec3<f32>(1.30, 1.34, 0.78); }
        // (A maple's: a fresh light green.)
        case 3u: { return LEAF * vec3<f32>(1.15, 1.32, 0.70); }
        // (A cherry's: a little darker and bluer than an oak's.)
        case 4u: { return LEAF * vec3<f32>(0.92, 1.0, 0.85); }
        // (A fern's: a clear mid green.)
        case 5u: { return LEAF * vec3<f32>(0.95, 1.22, 0.62); }
        default: { return LEAF; }
    }
}

// Have the leaves gone from where `p` is (in ring `ring`'s window, in its
// cells)? In autumn the mass that is drawn (mesh.wgsl) thins out a cube
// of 32 cm at a time: fixed in the world, so that nothing of it changes
// from one frame to the next. (The rays take it as thinner all over:
// `leaf_left`.) `cover`: `leaf_cover` now.
fn leaf_gone(ring: u32, p: vec3<f32>, cover: f32) -> bool {
    let cell = i32(1u << ring);
    return leaf_gone_at(globals.window[ring].xyz * (2 * cell) + vec3<i32>(floor(p * f32(cell) / 32.0)), cover);
}

// The same of cube `cube`. (Of a piece of a cut tree, the one it was in as it grew.)
fn leaf_gone_at(cube: vec3<i32>, cover: f32) -> bool {
    var h = bitcast<u32>(cube.x) * 0x9E3779B1u ^ bitcast<u32>(cube.y) * 0x85EBCA77u ^ bitcast<u32>(cube.z) * 0xC2B2AE3Du;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    // (The mass is gone when three leaves in ten are left: the last are
    // single sprays. Its last cubes hung in a bare crown as dark flat
    // scraps, each a piece of its surface.)
    return f32((h ^ (h >> 15u)) >> 8u) / 16777216.0 >= leaf_left(cover);
}

// The share of a crown's cubes that still have their mass (`leaf_gone`).
// A ray toward the sun, past its first 10 m, takes a broadleaf's mass as
// that much thinner all over, not cube by cube: far along it a cube
// that is left casts its own shape, a cube of 32 cm with crisp edges.
fn leaf_left(cover: f32) -> f32 {
    return clamp((cover - 0.3) / 0.7, 0.0, 1.0);
}

// Grass through the year: straw-coloured from autumn, fresh green in spring.
fn season_grass(c: vec3<f32>) -> vec3<f32> {
    let m = globals.clock.y;
    let dry = grass_dry(m);
    let lum = dot(c, vec3<f32>(0.3, 0.6, 0.1));
    let o = mix(c, vec3<f32>(0.37, 0.30, 0.13) * (lum / 0.17), dry * 0.9);
    return o * mix(vec3<f32>(1.0), vec3<f32>(1.10, 1.18, 0.80), leaf_fresh(m) * (1.0 - dry));
}

// A birch's bark: chalk white, its dark marks, and how much of it they are taken to cover seen from far.
const BIRCH_CHALK: vec3<f32> = vec3<f32>(0.80, 0.79, 0.74);
const BIRCH_MARK: vec3<f32> = vec3<f32>(0.06, 0.055, 0.05);
const BIRCH_MARKED: f32 = 0.07;
// A cherry's bark, the pale lines across it, and the share of the bark they are taken to cover.
const CHERRY_DARK: vec3<f32> = vec3<f32>(0.26, 0.13, 0.105);
const CHERRY_LINE: vec3<f32> = vec3<f32>(0.50, 0.37, 0.28);
const CHERRY_LINED: f32 = 0.06;
// (And the share of it taken to be old and rough.)
const CHERRY_OLD: f32 = 0.2;

fn albedo(material: u32) -> vec3<f32> {
    switch material {
        // (The land's own ground too, where which it is of the four is not worked out: the voxel view.)
        case GRASS, LAND: { return season_grass(vec3<f32>(0.095, 0.235, 0.05)); }
        case ROCK: { return vec3<f32>(0.42, 0.40, 0.37); }
        case WATER_TOP: { return vec3<f32>(0.03, 0.12, 0.22); }
        case SAND: { return vec3<f32>(0.62, 0.55, 0.40); }
        case SNOW: { return vec3<f32>(0.90, 0.93, 0.98); }
        case BARK: { return vec3<f32>(0.285, 0.245, 0.20); }  // bark (Karst's)
        // (A birch's white with its dark marks in it: what it is from too far to tell them. See `bark`.)
        case BIRCH: { return mix(BIRCH_CHALK, BIRCH_MARK, BIRCH_MARKED); }
        case PINE_BARK: { return vec3<f32>(0.30, 0.185, 0.125); }  // (Karst's)
        case GINKGO_BARK: { return vec3<f32>(0.33, 0.30, 0.255); }
        case LEAVES: { return season_leaf_mean(0u); }
        case BIRCH_LEAVES: { return season_leaf_mean(1u); }
        case GINKGO_LEAVES: { return season_leaf_mean(2u); }
        case MAPLE_LEAVES: { return season_leaf_mean(3u); }
        case CHERRY_LEAVES: { return season_leaf_mean(4u); }
        case FERN_LEAVES: { return season_leaf_mean(5u); }
        case CHERRY_BARK: { return mix(mix(CHERRY_DARK, CHERRY_LINE, CHERRY_LINED), CHERRY_DARK * 0.62, CHERRY_OLD); }
        case NEEDLES: { return vec3<f32>(0.035, 0.10, 0.045); }  // (Karst's)
        case JUNIPER: { return vec3<f32>(0.075, 0.125, 0.115); }
        default: { return vec3<f32>(1.0, 0.0, 1.0); }
    }
}
