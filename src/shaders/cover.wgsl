// What is overhead, for the falling rain and snow (fall.wgsl): for each
// column of `COVER_COL` cm within some 10 m of the camera, how high the
// topmost thing a drop cannot fall through stands (cm above the lake), and
// how much foliage is over it (0 to 1). One ray a column, straight down
// through the octrees from `COVER_UP` over the camera, every frame the
// rain falls. A column keeps its place in the picture as the camera moves:
// the picture is `COVER_N` columns each way and comes round, and a
// column is found in it by its number in the world. (Karst kept such a
// map from its voxels, on the processor: shelter.rs. rays.wgsl comes
// before this file.)

const COVER_UP: f32 = 3000.0;
// The ring the rays go through: 8 cm cells, loaded 40 m each way.
const COVER_RING: u32 = 3u;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
    // The column of the world that is kept at this place: the one within half the picture of the camera's.
    let whole = globals.window[0].xz * i32(CHUNK) / COVER_COL;
    let part = globals.eye_in_window[0].xz;
    let mine = whole + vec2<i32>(floor(part / f32(COVER_COL)));
    let column = mine + ((vec2<i32>(fc.xy) - mine + COVER_N / 2) & vec2<i32>(COVER_N - 1)) - COVER_N / 2;
    // Its middle, from the camera. (Not quite straight down: a ray along an axis divides by nothing.)
    let middle = (vec2<f32>(column - whole) + 0.5) * f32(COVER_COL) - part;
    let start = vec3<f32>(middle.x, COVER_UP, middle.y);
    let down = normalize(vec3<f32>(0.002, -1.0, 0.003));
    let hit = trace(start, down, COVER_RING, 1024.0, 0.001, false, 0u, 0.0);
    let top = select(-1.0e6, cam_alt() + start.y + down.y * hit.t, hit.t >= 0.0);
    let leaves = leaves_near(start, down, select(2.0 * COVER_UP, hit.t, hit.t >= 0.0), 0u, SKY_COARSER).x;
    return vec4<f32>(top, 1.0 - through_leaves(leaves), 0.0, 0.0);
}
