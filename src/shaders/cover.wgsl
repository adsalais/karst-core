// What is overhead, seen from above: a map of the ground round the
// camera that tells, for each column, how high the topmost thing rain and
// snow cannot fall through stands (cm above the lake), and how much
// foliage is over it (0 to 1). The falling drops and flakes stop at it
// (fall.wgsl), and the ground under it is neither wet nor snowed on
// (`sheltered` in light.wgsl). (rays.wgsl comes before this file.)
//
// Two maps side by side in one picture, each `COVER_N` columns each way:
// on the left columns of `COVER_COL` cm, the 41 m round the camera; on the
// right columns four times as wide, as far as 164 m. A column keeps its
// place as the camera moves: a map comes round, and a column is found in
// it by its number in the world. A band of `COVER_ROWS` rows of both is
// made again each frame, the whole in 32 frames: trees load, things are
// built and cut. (The ground's wetness was a ray upward for one pixel in
// four, every frame, and the snow asked nothing: it lay under roofs.
// Karst kept such a map from its voxels, on the processor: shelter.rs.)
//
// One ray a column, straight down through the octrees. The wood of a
// tree is not cover, none of it: a ray goes on through it, `BOUGH` cm
// at a go, until it comes out and down to something else; a ray that
// never does (down a trunk, or through a root into the ground) has no
// top, and its column is open. (A bough as cover left the snow in blots
// of a column's width under a bare tree. And while a ray stopped at the
// third go, as at a trunk, a great limb with about that much wood in
// its way was cover or not as the camera moved, the map being made
// again from wherever it is: streaks of bare ground under the limbs,
// coming and going.)

const COVER_UP: f32 = 3000.0;
const BARK: u32 = 13u;
const BOUGH: f32 = 50.0;
const BOUGHS: i32 = 8;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    // Which of the two maps, how wide its columns are, and the ring its rays begin in (cells of 8 cm, then of 32).
    let level = u32(fc.x) / u32(COVER_N);
    let shift = COVER_SHIFT + 2u * level;
    let col = i32(1u << shift);
    let ring = 3u + 2u * level;
    let up = COVER_UP * f32(1u << (2u * level));
    // The column of the world that is kept at this place: the one within half the map of the camera's.
    let whole = globals.window[0].xz * i32(CHUNK);
    let part = globals.eye_in_window[0].xz;
    let mine = (whole + vec2<i32>(floor(part))) >> vec2<u32>(shift);
    let place_in_map = vec2<i32>(fc.xy) - vec2<i32>(i32(level) * COVER_N, 0);
    let column = mine + ((place_in_map - mine + COVER_N / 2) & vec2<i32>(COVER_N - 1)) - COVER_N / 2;
    // Its middle, from the camera. (Not quite straight down: a ray along an axis divides by nothing.)
    let middle = vec2<f32>(column * col - whole) + 0.5 * f32(col) - part;
    let start = vec3<f32>(middle.x, up, middle.y);
    let down = normalize(vec3<f32>(0.002, -1.0, 0.003));
    var gone = 0.0;        // how far down the ray has come (cm)
    var top = -1.0e6;
    var wood = false;      // whether it has come to wood
    for (var k = 0; k < BOUGHS; k++) {
        let hit = trace(start + down * gone, down, ring, 1024.0, 0.001, false, 0u, 0.0);
        if (hit.t < 0.0) {
            break;
        }
        gone += hit.t;
        // (In a solid cube after wood: still in the wood, or in the ground under it.)
        if (hit.cell == NO_CELL && wood) {
            gone += BOUGH;
            continue;
        }
        if (hit.cell == NO_CELL || cell_material(hit.cell) != BARK) {
            top = cam_alt() + start.y + down.y * gone;
            break;
        }
        wood = true;
        gone += BOUGH;
    }
    let leaves = leaves_near(start, down, select(2.0 * up, start.y - (top - cam_alt()), top > -1.0e5), 0u, SKY_COARSER).x;
    return vec4<f32>(top, 1.0 - through_leaves(leaves), 0.0, 0.0);
}
