// A chunk's surface made into triangles here, from its cells
// (mesher.rs): surface nets, as mesh.rs makes them, then made simpler
// by the blocks of the octree. Several chunks at once, each in a slot.
// WIDE, SLOTS, MOST, BLOCKS and the rules' numbers are written before
// this by mesher.rs.
//
// Simpler: two vertices side by side along x become one of them
// where they are one smooth sheet (one material, facing nearly one
// way, nearly on one plane); then two such blocks side by side along
// y, by the same rule on what each became; then along z, and x again,
// each level's blocks twice as long as the last, up to blocks of 32
// cells each way. The vertex kept is not moved. Those on the chunk's
// edge stay, so that chunks still join exactly, and those where two
// materials meet. A triangle that would be turned over, or taken
// further than the tolerance from a corner it had, undoes the last
// joining of each of its corners.
//
// (Blocks of 2 cells each way, then 4, then 8, all three axes at once,
// left 19.5 M triangles on the start view where these leave 17.0 M.)

// A cell: three numbers (mesh::cells).
@group(0) @binding(0) var<storage, read> cells: array<u32>;
// Each slot: its first cell, and how far its surface may move (cells).
struct Slot {
    first: u32,
    tolerance: f32,
};
@group(0) @binding(1) var<storage, read> slots: array<Slot>;
// For each slot, for each place of a chunk and one cell before it each
// way: the cell that is there, counted from 1; 0 for none.
@group(0) @binding(2) var<storage, read_write> table: array<u32>;
// For each slot, how many indices it has, then how many vertices.
@group(0) @binding(3) var<storage, read_write> counts: array<atomic<u32>>;
// Each slot's indices (MOST numbers a slot), and its vertices, five numbers each, from its first cell's place.
@group(0) @binding(4) var<storage, read_write> indices: array<u32>;
@group(0) @binding(5) var<storage, read_write> vertices: array<u32>;
// Of each cell: STAYS, USED.
@group(0) @binding(6) var<storage, read_write> flags: array<atomic<u32>>;
// The cell each cell's vertex has become (itself, to begin with) with, from bit 24, the level of blocks that made it so; and which vertex of its slot's mesh a cell is.
@group(0) @binding(7) var<storage, read_write> becomes: array<u32>;
@group(0) @binding(8) var<storage, read_write> number: array<u32>;
// For each slot, level by level, what each block has become: nothing (0), one cell (counted from 1), or not one (MIXED).
@group(0) @binding(9) var<storage, read_write> blocks: array<u32>;
// For each cell, the first level whose joinings to it are undone (NOT_UNDONE: none).
@group(0) @binding(10) var<storage, read_write> undone: array<atomic<u32>>;
// Which level of blocks `cluster` is at: 1 for blocks of 2 cells.
@group(1) @binding(0) var<uniform> level: vec4<u32>;

const PLACES: u32 = WIDE * WIDE * WIDE;

// Which of a pass's threads this is: they are sent out in rows of ROW (mesher.rs).
fn nth(id: vec3<u32>) -> u32 {
    return id.x + id.y * ROW;
}
const STAYS: u32 = 1u;
const NOT_UNDONE: u32 = 99u;
const USED: u32 = 4u;
const MIXED: u32 = 0xffffffffu;
const NONE: u32 = 0xffffffffu;

fn slot_of(word: u32) -> u32 {
    return word >> 26u;
}

// Where a cell is: each of x, y, z from 0 (the cell before the chunk's first) in seven bits.
fn at_of(word: u32) -> vec3<u32> {
    return vec3<u32>(word & 127u, (word >> 7u) & 127u, (word >> 14u) & 127u);
}

fn place(slot: u32, at: vec3<u32>) -> u32 {
    return slot * PLACES + at.x + WIDE * (at.z + WIDE * at.y);
}

// Where a cell's vertex is, in cells from the chunk's corner.
fn point(cell: u32) -> vec3<f32> {
    let within = cells[cell * 3u + 1u];
    return vec3<f32>(at_of(cells[cell * 3u])) - 1.0 + vec3<f32>(vec3<u32>(within & 255u, (within >> 8u) & 255u, (within >> 16u) & 255u)) / 255.0;
}

// The way it faces, not made one long.
fn facing(cell: u32) -> vec3<f32> {
    let word = cells[cell * 3u + 2u];
    return vec3<f32>(vec3<i32>(bitcast<i32>(word << 24u) >> 24u, bitcast<i32>(word << 16u) >> 24u, bitcast<i32>(word << 8u) >> 24u));
}

// Its material and the direction of its wood: what two vertices must share to become one.
fn kind(cell: u32) -> u32 {
    return (cells[cell * 3u + 2u] >> 24u) | ((cells[cell * 3u + 1u] >> 24u) << 8u);
}

// Every cell says where it is.
@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = nth(id);
    if (cell >= arrayLength(&cells) / 3u) {
        return;
    }
    let word = cells[cell * 3u];
    if (word == NONE) {
        return;   // (past the last cell)
    }
    let at = at_of(word);
    table[place(slot_of(word), at)] = cell + 1u;
    becomes[cell] = cell;
    atomicStore(&undone[cell], NOT_UNDONE);
    // (The cells before the chunk and its last ones are the mesh's edge.)
    atomicStore(&flags[cell], select(0u, STAYS, any(at == vec3<u32>(0u)) || any(at >= vec3<u32>(WIDE - 1u))));
}

// The four cells round the edge that leaves `cell` along `axis`, if the surface crosses it and they are all there.
struct Quad {
    cells: array<u32, 4>,
    // 0: no quad; 1: its first corner is inside; 2: outside.
    way: u32,
};

fn quad_of(cell: u32, axis: u32) -> Quad {
    var q: Quad;
    q.way = 0u;
    let word = cells[cell * 3u];
    let here = ((word >> 21u) & 1u) == 1u;
    if (here == (((word >> (22u + axis)) & 1u) == 1u)) {
        return q;
    }
    let slot = slot_of(word);
    let at = at_of(word);
    var du = vec3<u32>(0u);
    var dv = vec3<u32>(0u);
    du[(axis + 1u) % 3u] = 1u;
    dv[(axis + 2u) % 3u] = 1u;
    q.cells = array<u32, 4>(table[place(slot, at - du - dv)], table[place(slot, at - dv)], table[place(slot, at)], table[place(slot, at - du)]);
    q.way = select(2u, 1u, here);
    return q;
}

// (Only the chunk's own cells have quads: bit 25.)
fn own(cell: u32) -> bool {
    if (cell >= arrayLength(&cells) / 3u) {
        return false;
    }
    let word = cells[cell * 3u];
    return word != NONE && ((word >> 25u) & 1u) == 1u;
}

// The vertices that stay as they are: those of a quad where two
// materials meet, and those of a quad that waits for a chunk beside
// this one that is not there.
@compute @workgroup_size(64)
fn mark(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    for (var axis = 0u; axis < 3u; axis++) {
        let q = quad_of(nth(id), axis);
        if (q.way == 0u) {
            continue;
        }
        var whole = true;
        var same = true;
        for (var i = 0u; i < 4u; i++) {
            whole = whole && q.cells[i] != 0u;
        }
        if (whole) {
            let first = kind(q.cells[0] - 1u) & 255u;
            for (var i = 1u; i < 4u; i++) {
                same = same && (kind(q.cells[i] - 1u) & 255u) == first;
            }
        }
        if (!whole || !same) {
            for (var i = 0u; i < 4u; i++) {
                if (q.cells[i] != 0u) {
                    atomicOr(&flags[q.cells[i] - 1u], STAYS);
                }
            }
        }
    }
}

// How many blocks a level has each way. A level's blocks are twice as
// long as those of the level before, along x, then y, then z, and x
// again: level 1 is 2 cells by 1 by 1, level 3 is 2 by 2 by 2.
fn blocks_of(l: u32) -> vec3<u32> {
    return vec3<u32>(WIDE - 1u) >> vec3<u32>((l + 2u) / 3u, (l + 1u) / 3u, l / 3u);
}

// Where a level's blocks begin in `blocks`, for one slot: level 1 first.
fn level_from(l: u32) -> u32 {
    var start = 0u;
    for (var k = 1u; k < l; k++) {
        let w = blocks_of(k);
        start += w.x * w.y * w.z;
    }
    return start;
}

// A level of blocks: each becomes one vertex if it can.
@compute @workgroup_size(64)
fn cluster(@builtin(global_invocation_id) id: vec3<u32>) {
    let l = level.x;
    let w = blocks_of(l);
    let slot = nth(id) / (w.x * w.y * w.z);
    if (slot >= level.y) {
        return;
    }
    let b = nth(id) % (w.x * w.y * w.z);
    let block = vec3<u32>(b % w.x, b / (w.x * w.z), (b / w.x) % w.z);
    let to = slot * BLOCKS + level_from(l) + b;
    // What its two halves have become.
    var parts: array<u32, 2>;
    var count = 0u;
    for (var c = 0u; c < 2u; c++) {
        var child = block;
        child[(l - 1u) % 3u] = block[(l - 1u) % 3u] * 2u + c;
        var part = 0u;
        if (l == 1u) {
            part = table[place(slot, child + 1u)];
            // (A vertex that stays is not of any block.)
            if (part != 0u && (atomicLoad(&flags[part - 1u]) & STAYS) != 0u) {
                part = 0u;
            }
        } else {
            let cw = blocks_of(l - 1u);
            part = blocks[slot * BLOCKS + level_from(l - 1u) + child.x + cw.x * (child.z + cw.z * child.y)];
        }
        if (part == MIXED) {
            blocks[to] = MIXED;
            return;
        }
        if (part != 0u) {
            parts[count] = part - 1u;
            count++;
        }
    }
    if (count == 0u) {
        blocks[to] = 0u;
        return;
    }
    if (count == 1u) {
        blocks[to] = parts[0] + 1u;
        return;
    }
    var middle = vec3<f32>(0.0);
    var way = vec3<f32>(0.0);
    for (var i = 0u; i < count; i++) {
        middle += point(parts[i]);
        way += normalize(facing(parts[i]));
    }
    middle /= f32(count);
    way = normalize(way);
    // (A far chunk: its vertices become one as far as its tolerance goes, whichever way they face.)
    let far = slots[slot].tolerance >= TOLERANCE_FAR;
    let most_off = select(slots[slot].tolerance * FLAT_WIDER, FLAT, l <= 3u && !far);
    var nearest = 0u;
    var least = 1.0e9;
    for (var i = 0u; i < count; i++) {
        let off = point(parts[i]) - middle;
        if (kind(parts[i]) != kind(parts[0]) || (!far && dot(normalize(facing(parts[i])), way) < SAME) || abs(dot(off, way)) > most_off) {
            blocks[to] = MIXED;
            return;
        }
        if (dot(off, off) < least) {
            least = dot(off, off);
            nearest = parts[i];
        }
    }
    // (They become the one of them nearest their middle, which stays where it is.)
    for (var i = 0u; i < count; i++) {
        if (parts[i] != nearest) {
            becomes[parts[i]] = nearest | (l << 24u);
        }
    }
    blocks[to] = nearest + 1u;
}

// The cell whose vertex a cell's has become, through the levels whose
// joining has not been undone; and the last level gone through (0: none).
fn became(cell: u32) -> vec2<u32> {
    var to = cell;
    var last = 0u;
    for (var i = 0u; i < LEVELS; i++) {
        let link = becomes[to];
        let next = link & 0xffffffu;
        if (next == to || (link >> 24u) >= atomicLoad(&undone[next])) {
            break;
        }
        to = next;
        last = link >> 24u;
    }
    return vec2<u32>(to, last);
}

// The two triangles of a quad, as cells.
fn corners(q: Quad, n: u32) -> vec3<u32> {
    var order = array<u32, 6>(0u, 2u, 1u, 0u, 3u, 2u);
    if (q.way == 1u) {
        order = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    }
    return vec3<u32>(q.cells[order[n * 3u]], q.cells[order[n * 3u + 1u]], q.cells[order[n * 3u + 2u]]) - 1u;
}

fn whole(q: Quad) -> bool {
    return q.way != 0u && q.cells[0] != 0u && q.cells[1] != 0u && q.cells[2] != 0u && q.cells[3] != 0u;
}

// A triangle that would be turned over (its corners gone round the
// other way, seen from where they face), or taken further than the
// tolerance from a corner it had: the joining of its corners is undone.
// (Run several times: undoing one can turn another.)
@compute @workgroup_size(64)
fn check(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    let tolerance = slots[slot_of(cells[nth(id) * 3u])].tolerance;
    for (var axis = 0u; axis < 3u; axis++) {
        let q = quad_of(nth(id), axis);
        if (!whole(q)) {
            continue;
        }
        for (var n = 0u; n < 2u; n++) {
            let was = corners(q, n);
            let through = array<vec2<u32>, 3>(became(was.x), became(was.y), became(was.z));
            let to = vec3<u32>(through[0].x, through[1].x, through[2].x);
            if (all(to == was) || to.x == to.y || to.y == to.z || to.x == to.z) {
                continue;
            }
            let a = point(to.x);
            let across = cross(point(to.y) - a, point(to.z) - a);
            let a0 = point(was.x);
            let b0 = point(was.y);
            let c0 = point(was.z);
            let toward = facing(was.x) + facing(was.y) + facing(was.z);
            let level_way = normalize(across);
            let off = max(abs(dot(a0 - a, level_way)), max(abs(dot(b0 - a, level_way)), abs(dot(c0 - a, level_way))));
            if ((dot(across, toward) <= 0.0 && dot(cross(b0 - a0, c0 - a0), toward) > 0.0) || !(off <= tolerance)) {
                // (The last joining of each corner, only: the ones before it may hold.)
                for (var i = 0u; i < 3u; i++) {
                    if (through[i].y != 0u) {
                        atomicMin(&undone[through[i].x], through[i].y);
                    }
                }
            }
        }
    }
}

// The vertices the triangles that are left use.
@compute @workgroup_size(64)
fn used(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    for (var axis = 0u; axis < 3u; axis++) {
        let q = quad_of(nth(id), axis);
        if (!whole(q)) {
            continue;
        }
        for (var n = 0u; n < 2u; n++) {
            let was = corners(q, n);
            let to = vec3<u32>(became(was.x).x, became(was.y).x, became(was.z).x);
            if (to.x != to.y && to.y != to.z && to.x != to.z) {
                atomicOr(&flags[to.x], USED);
                atomicOr(&flags[to.y], USED);
                atomicOr(&flags[to.z], USED);
            }
        }
    }
}

// Each of them is given its number in its slot's mesh, and written there.
@compute @workgroup_size(64)
fn number_them(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = nth(id);
    if (cell >= arrayLength(&cells) / 3u || cells[cell * 3u] == NONE || (atomicLoad(&flags[cell]) & USED) == 0u) {
        return;
    }
    let slot = slot_of(cells[cell * 3u]);
    let n = atomicAdd(&counts[SLOTS + slot], 1u);
    number[cell] = n;
    let to = (slots[slot].first + n) * 5u;
    let p = point(cell);
    vertices[to] = bitcast<u32>(p.x);
    vertices[to + 1u] = bitcast<u32>(p.y);
    vertices[to + 2u] = bitcast<u32>(p.z);
    vertices[to + 3u] = cells[cell * 3u + 2u];
    vertices[to + 4u] = cells[cell * 3u + 1u] >> 24u;
}

// The triangles that are left, written.
@compute @workgroup_size(64)
fn join(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    let slot = slot_of(cells[nth(id) * 3u]);
    for (var axis = 0u; axis < 3u; axis++) {
        let q = quad_of(nth(id), axis);
        if (!whole(q)) {
            continue;
        }
        for (var n = 0u; n < 2u; n++) {
            let was = corners(q, n);
            let to = vec3<u32>(became(was.x).x, became(was.y).x, became(was.z).x);
            if (to.x == to.y || to.y == to.z || to.x == to.z) {
                continue;
            }
            let at = atomicAdd(&counts[slot], 3u);
            if (at + 3u > MOST) {
                continue;
            }
            indices[slot * MOST + at] = number[to.x];
            indices[slot * MOST + at + 1u] = number[to.y];
            indices[slot * MOST + at + 2u] = number[to.z];
        }
    }
}
