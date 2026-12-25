// Where the broadleaf crowns stand, seen from above: a map of the ground
// round the camera, `CROWNS_N` columns of `CROWNS_COL` cm each way (655 m
// each side), each telling how far under crowns its ground is, 0 in the
// open to 1 well under. That is where the leaves lie thick in autumn
// (`leaf_carpet` in materials.wgsl); light.wgsl reads it. (rays.wgsl
// comes before this file.)
//
// A column keeps its place in the map as the camera moves: the map
// comes round, and a column is found in it by its number in the world.
// A band of `CROWNS_ROWS` rows is made again each frame, the whole map
// in a second or so: trees load, and are cut. (It was found by rays from
// the ground for one pixel in four, every frame: five rays each.)
//
// A column's own rays go straight down through the whole height the
// foliage's ring is loaded for, and count the crown they come through,
// leaves on it or not. Leaves drift: they lie somewhat beyond a crown's
// edge too, and four more rays go down a little way off, a quarter turn
// apart. (Karst marked its meshes with it, from the crowns' shapes:
// `mark_canopy` there, out to 1.6 times a crown's width.)
//
// The column's middle ray fills a second map as it goes, for the sky's
// light (`sky_light` in light.wgsl): how much foliage the column holds
// now (cm, the leaves the season has left), and how high it begins and
// ends (cm above the lake). From those a place knows how much foliage is
// over it at its own height: all of it on the ground, none on top of
// the crown, and in between as far up as it is.

const CROWN_FULL: f32 = 150.0;   // this much crown overhead (cm), and the ground is well under
const CROWN_DRIFT: f32 = 300.0;  // how far off the four other rays are (cm)

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// How much crown a ray straight down at `xz` from the camera comes through, as a share of `CROWN_FULL`.
// Beside it, in the map's three other numbers: what share of the crowns
// over a column are a birch's, a ginkgo's and a maple's (the rest an
// oak's kind): whose leaves lie there.
// (`crown_found`: what `leaves_near` said of that ray. `crown_top`: where the rays start, cm above the camera.)
var<private> crown_found: vec4<f32>;

fn crown_top() -> f32 {
    let ring = u32(log2(FOLIAGE_CELL) + 0.5) + SKY_COARSER;
    return (CHUNK * f32(window_wide()) - 1.0 - globals.eye_in_window[ring].y) * FOLIAGE_CELL * f32(1u << SKY_COARSER);
}

fn crown_over(xz: vec2<f32>) -> f32 {
    let reach = CHUNK * f32(window_wide()) * FOLIAGE_CELL * f32(1u << SKY_COARSER);
    crown_found = leaves_near(vec3<f32>(xz.x, crown_top(), xz.y), vec3<f32>(0.0, -1.0, 0.0), reach, 0u, SKY_COARSER);
    return min(leaves_crown / CROWN_FULL, 1.0);
}

struct Maps {
    @location(0) crowns: vec4<f32>,
    @location(1) sky: vec4<f32>,
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> Maps {
    // The column of the world that is kept at this place: the one within half the map of the camera's.
    let whole = globals.window[0].xz * i32(CHUNK);
    let part = globals.eye_in_window[0].xz;
    let mine = (whole + vec2<i32>(floor(part))) >> vec2<u32>(CROWNS_SHIFT);
    let column = mine + ((vec2<i32>(fc.xy) - mine + CROWNS_N / 2) & vec2<i32>(CROWNS_N - 1)) - CROWNS_N / 2;
    // Its middle, from the camera.
    let middle = vec2<f32>(column * CROWNS_COL - whole) + 0.5 * f32(CROWNS_COL) - part;
    var beside = 0.0;
    // (Whose crowns the five rays came through: all of it, and a birch's, a ginkgo's, a maple's.)
    var all = 0.0;
    var whose = vec3<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let a = f32(k) * 1.5707963 + 0.3;
        beside += crown_over(middle + vec2<f32>(cos(a), sin(a)) * CROWN_DRIFT);
        all += leaves_crown;
        whose += leaves_kinds;
    }
    // (The middle ray last: what it leaves behind it is read here.)
    let own = crown_over(middle);
    all += leaves_crown;
    whose = (whose + leaves_kinds) / max(all, 1e-3);
    // (And what moves over it, whose columns are made again each frame: `over_columns` in pieces.rs.)
    if (movers[0] > 0u) {
        let met = through_movers(vec3<f32>(middle.x, crown_top(), middle.y), vec3<f32>(0.0, -1.0, 0.0), true);
        if (met.leaves > 0.0) {
            crown_found.y = select(min(crown_found.y, met.leaf_from), met.leaf_from, crown_found.x == 0.0);
            leaves_end = max(leaves_end, met.leaf_end);
            crown_found.x += met.leaves;
        }
    }
    let top = cam_alt() + crown_top();
    return Maps(vec4<f32>(max(own, 0.9 * beside / 4.0), whose), vec4<f32>(crown_found.x, top - crown_found.y, top - leaves_end, 0.0));
}
