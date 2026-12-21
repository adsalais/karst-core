// The frame's baked trees, chosen on the graphics card (forest.rs): of
// each plant of the squares near enough for any of their trees to be a
// mesh, how far it is, the level it is drawn at, whether it is in
// view, and whether it is a mesh (which) or its far picture; and from
// that the lists the mesh pass draws them by, three draws for all the
// meshes. The program sends the squares (`Job`), and reads back which
// meshes were wanted (`Tally.needed`), which it then reads from the
// store. (Only the numbers shared with the program are put before this
// file, not globals.wgsl and the rest.)
//
// Three passes, one after the other: `choose` (each plant), `firsts`
// (where each mesh's trees begin among the frame's, and the draws),
// `place` (each plant drawn as a mesh, where it stands from the eye).

struct Frame {
    // The eye's square (`forest::TILE` wide, TREE_SQUARE), how far off (cm) a pixel is 1 cm wide, and how many squares are sent.
    eye_square: vec2<i32>,
    pixel: f32,
    jobs: u32,
    // xz: the eye from its square's corner (cm), y: its height (cm), w: the cosine of the widest angle seen from the way the camera looks.
    eye: vec4<f32>,
    // xyz: the way the camera looks, w: the sine of that angle.
    forward: vec4<f32>,
    // How far each ring reaches (cm, `rings::reach_cm`), 0 to LEVELS; and the level a kind's plants are drawn as far as, as far as it reaches (cm: `trees::pixel_at` of it, by `pixel`), 0 to LEVELS.
    ends: array<vec4<f32>, 3>,
    reach: array<vec4<f32>, 3>,
};

// A square's plants: from which of them, how many, and from where in `choice`.
struct Job {
    first: u32,
    count: u32,
    scratch: u32,
    _pad: u32,
};

// A plant where it stands (`Plant` in gpu.rs, `VPlant` in mesh.wgsl).
struct PlantIn {
    foot_x: f32,
    foot_y: f32,
    foot_z: f32,
    wide: f32,
    high: f32,
    square_x: i32,
    square_z: i32,
    // Which baked tree, 8 bits; its bark, 8; how it is turned, 2; the level its kind is drawn as far as, 4.
    which: u32,
};

// A baked tree (`TreeHead` in gpu.rs): how far and how high its pictures reach, its height, its size (`bake::size`), and the last level it is a mesh at (`bake::mesh_last`).
struct Head {
    far: vec2<f32>,
    height: f32,
    size: f32,
    last: u32,
    _a: u32,
    _b: u32,
    _c: u32,
};

// A level of a baked tree: x of `here` 1 if it is on the graphics card; each of its parts (its wood, its leaf cards, its masses): how many indices, the first of them, and its first vertex.
struct MeshInfo {
    here: vec4<u32>,
    parts: array<vec4<u32>, 3>,
};

// What a round counted (`Round` in choose.rs), the first's read back by the program: how many trees stand as each mesh, which meshes were wanted,
// the draw of the far pictures (four corners, how many), how many trees the first round left out as hidden, and how many of them the second drew.
struct Tally {
    counts: array<atomic<u32>, TREE_MESHES>,
    needed: array<atomic<u32>, TREE_MESHES>,
    far: array<atomic<u32>, 4>,
    hidden: array<atomic<u32>, 4>,
};

// The grid of the farthest things seen in each tile of 16 x 16 pixels
// (occlusion.wgsl), and the camera it was seen with (`Hidden` in
// choose.rs): in the first round the last frame's, in the second this
// one's, of all it has drawn but the trees left out.
struct Hidden {
    // That camera from this one (cm); w: how far it has moved, and a little more.
    eye: vec4<f32>,
    // Which way it looked; w: the tangent of half the angle across.
    fwd: vec4<f32>,
    // w: the tangent of half the angle down.
    right: vec4<f32>,
    // w: 1 if there is a grid.
    up: vec4<f32>,
    // Tiles across and down, pixels across and down.
    dims: vec4<u32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> jobs: array<Job>;
@group(0) @binding(2) var<storage, read> plants: array<PlantIn>;
// Of each plant, the level it was last drawn at (4 bits, 0: not yet) and 16 if as its picture.
@group(0) @binding(3) var<storage, read_write> state: array<u32>;
@group(0) @binding(4) var<storage, read> heads: array<Head>;
@group(0) @binding(5) var<storage, read> meshes: array<MeshInfo>;
@group(0) @binding(6) var<storage, read_write> tally: Tally;
// Of each plant of the jobs, the mesh it is drawn as and which of its trees it is there, or NONE.
@group(0) @binding(7) var<storage, read_write> choice: array<u32>;
@group(0) @binding(8) var<storage, read_write> far_out: array<PlantIn>;
// The trees drawn as meshes, by mesh (`Instance` in gpu.rs: two vec4 each).
@group(0) @binding(9) var<storage, read_write> instances: array<vec4<f32>>;
// The draws, of each part TREE_MESHES at the most (`DrawIndexedIndirectArgs`, five numbers each), and how many there are of each part.
@group(0) @binding(10) var<storage, read_write> args: array<u32>;
@group(0) @binding(11) var<storage, read_write> draws: array<u32, 4>;
@group(0) @binding(12) var<storage, read_write> firsts: array<u32, TREE_MESHES>;
@group(0) @binding(13) var<uniform> hidden: Hidden;
@group(0) @binding(14) var<storage, read> tiles: array<f32>;

const NONE: u32 = 0xFFFFFFFFu;
// In `choice`, under a mesh: the tree left out as hidden, for `retest`.
const LATER: u32 = 0x1FFFFFu;
const WIDE: u32 = 64u;

fn end(l: u32) -> f32 {
    return frame.ends[l / 4u][l % 4u];
}

// The plant's foot from the eye (cm): by whole squares, then the places in them, so that it is exact however far the world goes.
fn from_eye(p: PlantIn) -> vec3<f32> {
    let squares = vec2<f32>(vec2<i32>(p.square_x, p.square_z) - frame.eye_square) * TREE_SQUARE;
    return vec3<f32>(squares.x + (p.foot_x - frame.eye.x), p.foot_y - frame.eye.y, squares.y + (p.foot_z - frame.eye.z));
}

// Out of view: a ball all of which is further from the way the camera looks than the picture's corner.
fn unseen(middle: vec3<f32>, radius: f32) -> bool {
    let along = dot(middle, frame.forward.xyz);
    return sqrt(max(dot(middle, middle) - along * along, 0.0)) * frame.eye.w - along * frame.forward.w > radius;
}

// Whether the box `lo` to `hi` (cm from the eye) is hidden behind what
// the grid saw: on every tile it covers, the farthest thing seen nearer
// than the nearest of it (`Occluders::hides` in occlusion.rs, the same
// rule). The box is made larger by how far the camera has moved since.
// A box partly outside what was seen, or near the camera, or over more
// than HIDDEN_TILES tiles, is not.
const HIDDEN_TILES: u32 = 256u;

// A tree, its foot at `rel` from the eye: the box its leaf cards may reach.
fn tree_hidden(rel: vec3<f32>, head: Head) -> bool {
    let reach = vec3<f32>(head.far.x + CARD_OUT, 0.0, head.far.x + CARD_OUT);
    return hidden_box(rel - reach - vec3<f32>(0.0, CARD_OUT, 0.0), rel + reach + vec3<f32>(0.0, head.far.y + CARD_OUT, 0.0));
}

fn hidden_box(lo: vec3<f32>, hi: vec3<f32>) -> bool {
    if (hidden.up.w == 0.0) {
        return false;
    }
    let a = lo - hidden.eye.w - hidden.eye.xyz;
    let b = hi + hidden.eye.w - hidden.eye.xyz;
    var low = vec2<f32>(1e9);
    var high = vec2<f32>(-1e9);
    var near = 1e30;
    for (var k = 0u; k < 8u; k++) {
        let c = select(a, b, vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u));
        let z = dot(c, hidden.fwd.xyz);
        if (z < 20.0) {
            return false;
        }
        let xy = vec2<f32>(dot(c, hidden.right.xyz) / (z * hidden.fwd.w), dot(c, hidden.up.xyz) / (z * hidden.right.w));
        low = min(low, xy);
        high = max(high, xy);
        near = min(near, z);
    }
    if (any(low < vec2<f32>(-1.0)) || any(high > vec2<f32>(1.0))) {
        return false;
    }
    let size = vec2<f32>(hidden.dims.zw);
    let last = hidden.dims.xy - 1u;
    let t0 = min(vec2<u32>(vec2<f32>(low.x * 0.5 + 0.5, 0.5 - high.y * 0.5) * size / 16.0), last);
    let t1 = min(vec2<u32>(vec2<f32>(high.x * 0.5 + 0.5, 0.5 - low.y * 0.5) * size / 16.0), last);
    if ((t1.x - t0.x + 1u) * (t1.y - t0.y + 1u) > HIDDEN_TILES) {
        return false;
    }
    for (var y = t0.y; y <= t1.y; y++) {
        for (var x = t0.x; x <= t1.x; x++) {
            if (tiles[y * hidden.dims.x + x] >= near - 1.0) {
                return false;
            }
        }
    }
    return true;
}

fn job_of(wg: vec3<u32>) -> u32 {
    return wg.x + wg.y * 65535u;
}

// Each plant: as `Forest::frame` had it on the processor, plant by plant.
@compute @workgroup_size(64)
fn choose(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) first: u32) {
    let j = job_of(wg);
    if (j >= frame.jobs) {
        return;
    }
    let job = jobs[j];
    for (var k = first; k < job.count; k += WIDE) {
        let i = job.first + k;
        let p = plants[i];
        let id = p.which & 255u;
        let head = heads[id];
        let rel = from_eye(p);
        // (How far the nearest of it is: its foot, its top, or what is level with the camera.)
        let far = length(rel + vec3<f32>(0.0, clamp(-rel.y, 0.0, head.height), 0.0));
        // By its size: no further than where it is a few pixels high, and its picture from where it is small.
        let kind = p.which >> 18u;
        let gone_at = min(head.size / GONE_PIXELS * frame.pixel, frame.reach[kind / 4u][kind % 4u]);
        var made = NONE;
        if (far > gone_at * (1.0 + TREE_KEPT)) {
            state[i] = 0u;
        } else {
            let was = state[i];
            var level = was & 15u;
            let far_at = head.size / FAR_PIXELS * frame.pixel;
            let pictured = far > far_at * select(select(1.0 + TREE_KEPT, 1.0 - TREE_KEPT, (was & 16u) != 0u), 1.0, level == 0u);
            if (level == 0u) {
                level = LEVELS;
                for (var l = 1u; l <= LEVELS; l++) {
                    if (far <= end(l)) {
                        level = l;
                        break;
                    }
                }
            }
            while (level < LEVELS && far > end(level) * (1.0 + TREE_KEPT)) {
                level += 1u;
            }
            while (level > 1u && far < end(level - 1u) * (1.0 - TREE_KEPT)) {
                level -= 1u;
            }
            state[i] = level | select(0u, 16u, pictured);
            // Its level's mesh, or while that is being read the next coarser one that is there; or its far picture.
            var mesh = NONE;
            if (!pictured) {
                let finest = min(level, head.last);
                atomicStore(&tally.needed[id * LEVELS + finest - 1u], 1u);
                for (var l = finest; l <= head.last; l++) {
                    if (meshes[id * LEVELS + l - 1u].here.x != 0u) {
                        mesh = id * LEVELS + l - 1u;
                        break;
                    }
                }
            }
            if (!unseen(rel + vec3<f32>(0.0, head.far.y * 0.5, 0.0), max(head.far.y, head.far.x) + CARD_OUT)) {
                // (A tree drawn as a mesh is left out where what the last frame saw hides all of it: `retest`.)
                if (mesh != NONE && tree_hidden(rel, head)) {
                    made = mesh << 21u | LATER;
                    atomicAdd(&tally.hidden[0], 1u);
                } else if (mesh != NONE) {
                    made = mesh << 21u | atomicAdd(&tally.counts[mesh], 1u);
                } else {
                    far_out[atomicAdd(&tally.far[1], 1u)] = p;
                }
            }
        }
        choice[job.scratch + k] = made;
    }
}

// The second round (`Chooser::encode_late`): each tree `choose` left out
// as hidden behind what the last frame saw, tested again against what
// this one has drawn (the grid is now this frame's). Those it does not
// hide are counted, by mesh, to be drawn after the rest; nothing else is
// left in `choice` for `place`.
@compute @workgroup_size(64)
fn retest(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) first: u32) {
    let j = job_of(wg);
    if (j >= frame.jobs) {
        return;
    }
    let job = jobs[j];
    for (var k = first; k < job.count; k += WIDE) {
        let made = choice[job.scratch + k];
        var again = NONE;
        if (made != NONE && (made & LATER) == LATER) {
            let p = plants[job.first + k];
            let m = made >> 21u;
            if (!tree_hidden(from_eye(p), heads[p.which & 255u])) {
                again = m << 21u | atomicAdd(&tally.counts[m], 1u);
                atomicAdd(&tally.hidden[1], 1u);
            }
        }
        choice[job.scratch + k] = again;
    }
}

// The meshes in the order they are drawn: the nearest levels first
// (what is behind something drawn already is thrown out by its depth
// before its pixels are worked out, and a leaf card's are dear), each
// level's trees one after the other.
fn mesh_of(e: u32) -> u32 {
    return (e % TREES_BAKED) * LEVELS + e / TREES_BAKED;
}

// Of a mesh: how many trees stand as it, and which of its parts are drawn.
fn entry(m: u32) -> vec4<u32> {
    let count = atomicLoad(&tally.counts[m]);
    if (count == 0u) {
        return vec4<u32>(0u);
    }
    let parts = meshes[m].parts;
    return vec4<u32>(count, u32(parts[0].x > 0u), u32(parts[1].x > 0u), u32(parts[2].x > 0u));
}

var<workgroup> sums: array<vec4<u32>, 256>;

// Where each mesh's trees begin among the frame's, and the draws: of
// each part, one for each mesh that has trees, one after the other.
@compute @workgroup_size(256)
fn firsts_of(@builtin(local_invocation_index) t: u32) {
    let per = (TREE_MESHES + 255u) / 256u;
    let own_first = min(t * per, TREE_MESHES);
    let own_end = min(own_first + per, TREE_MESHES);
    var own = vec4<u32>(0u);
    for (var e = own_first; e < own_end; e++) {
        own += entry(mesh_of(e));
    }
    sums[t] = own;
    workgroupBarrier();
    for (var d = 1u; d < 256u; d *= 2u) {
        var add = vec4<u32>(0u);
        if (t >= d) {
            add = sums[t - d];
        }
        workgroupBarrier();
        sums[t] += add;
        workgroupBarrier();
    }
    var at = sums[t] - own;
    for (var e = own_first; e < own_end; e++) {
        let m = mesh_of(e);
        let count = atomicLoad(&tally.counts[m]);
        firsts[m] = at.x;
        if (count > 0u) {
            for (var part = 0u; part < 3u; part++) {
                let drawn = meshes[m].parts[part];
                if (drawn.x > 0u) {
                    let a = (part * TREE_MESHES + at[part + 1u]) * 5u;
                    args[a] = drawn.x;
                    args[a + 1u] = count;
                    args[a + 2u] = drawn.y;
                    // (Without the first of an indirect draw's instances, `TREES_PULLED`: the mesh in the base
                    // vertex, over the vertex in it, and the shader finds its trees, `vs_pulled_cards` in mesh.wgsl.)
                    args[a + 3u] = select(drawn.z, m << MESH_BITS, TREES_PULLED);
                    args[a + 4u] = select(at.x, 0u, TREES_PULLED);
                    at[part + 1u] += 1u;
                }
            }
        }
        at.x += count;
    }
    if (t == 255u) {
        draws[0] = sums[255].y;
        draws[1] = sums[255].z;
        draws[2] = sums[255].w;
        atomicStore(&tally.far[0], 4u);
    }
}

// Each plant drawn as a mesh: where it stands from the eye, among its mesh's trees.
@compute @workgroup_size(64)
fn place(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) first: u32) {
    let j = job_of(wg);
    if (j >= frame.jobs) {
        return;
    }
    let job = jobs[j];
    for (var k = first; k < job.count; k += WIDE) {
        let made = choice[job.scratch + k];
        if (made == NONE || (made & LATER) == LATER) {
            continue;
        }
        let m = made >> 21u;
        let p = plants[job.first + k];
        let l = m % LEVELS + 1u;
        let at = (firsts[m] + (made & 0x1FFFFFu)) * 2u;
        instances[at] = vec4<f32>(from_eye(p), f32(1u << l));
        instances[at + 1u] = vec4<f32>(f32(l), 0.0, 1.0, f32(p.which >> 16u & 3u));
    }
}
