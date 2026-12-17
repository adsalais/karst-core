// A chunk's surface made into triangles here, from its cells
// (mesher.rs): surface nets, as mesh.rs makes them. Several chunks at
// once, each in a slot. WIDE, SLOTS and MOST are written before this
// by mesher.rs.

// A cell: three numbers (mesh::cells).
@group(0) @binding(0) var<storage, read> cells: array<u32>;
// The first cell of each slot.
@group(0) @binding(1) var<storage, read> firsts: array<u32>;
// For each slot, for each place of a chunk and one cell before it each
// way: the cell that is there, counted from 1; 0 for none.
@group(0) @binding(2) var<storage, read_write> table: array<u32>;
// For each slot, how many indices it has.
@group(0) @binding(3) var<storage, read_write> counts: array<atomic<u32>>;
// Each slot's indices (MOST numbers a slot), and all the vertices, five numbers each, in the order of the cells.
@group(0) @binding(4) var<storage, read_write> indices: array<u32>;
@group(0) @binding(5) var<storage, read_write> vertices: array<u32>;

const PLACES: u32 = WIDE * WIDE * WIDE;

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

// Every cell says where it is, and becomes a vertex.
@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = id.x;
    if (cell >= arrayLength(&cells) / 3u) {
        return;
    }
    let word = cells[cell * 3u];
    if (word == 0xffffffffu) {
        return;   // (past the last cell)
    }
    let at = at_of(word);
    table[place(slot_of(word), at)] = cell + 1u;
    let within = cells[cell * 3u + 1u];
    let p = vec3<f32>(at) - 1.0 + vec3<f32>(vec3<u32>(within & 255u, (within >> 8u) & 255u, (within >> 16u) & 255u)) / 255.0;
    vertices[cell * 5u] = bitcast<u32>(p.x);
    vertices[cell * 5u + 1u] = bitcast<u32>(p.y);
    vertices[cell * 5u + 2u] = bitcast<u32>(p.z);
    vertices[cell * 5u + 3u] = cells[cell * 3u + 2u];
    vertices[cell * 5u + 4u] = within >> 24u;
}

// Two triangles across each edge of a chunk's own cells that the
// surface crosses, between the four cells round the edge.
@compute @workgroup_size(64)
fn join(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = id.x;
    if (cell >= arrayLength(&cells) / 3u) {
        return;
    }
    let word = cells[cell * 3u];
    // (Only the chunk's own cells: bit 25.)
    if (word == 0xffffffffu || ((word >> 25u) & 1u) == 0u) {
        return;
    }
    let slot = slot_of(word);
    let at = at_of(word);
    let here = ((word >> 21u) & 1u) == 1u;
    for (var axis = 0u; axis < 3u; axis++) {
        let next = ((word >> (22u + axis)) & 1u) == 1u;
        if (here == next) {
            continue;
        }
        var du = vec3<u32>(0u);
        var dv = vec3<u32>(0u);
        du[(axis + 1u) % 3u] = 1u;
        dv[(axis + 2u) % 3u] = 1u;
        let quad = array<u32, 4>(table[place(slot, at - du - dv)], table[place(slot, at - dv)], table[place(slot, at)], table[place(slot, at - du)]);
        // (A chunk beside this one that is not there: its part of the surface waits for it.)
        if (quad[0] == 0u || quad[1] == 0u || quad[2] == 0u || quad[3] == 0u) {
            continue;
        }
        let to = atomicAdd(&counts[slot], 6u);
        if (to + 6u > MOST) {
            continue;
        }
        let first = firsts[slot] + 1u;
        // (Facing the air.)
        var order = array<u32, 6>(0u, 2u, 1u, 0u, 3u, 2u);
        if (here) {
            order = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
        }
        for (var i = 0u; i < 6u; i++) {
            indices[slot * MOST + to + i] = quad[order[i]] - first;
        }
    }
}
