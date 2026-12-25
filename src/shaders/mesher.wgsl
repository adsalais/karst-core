// A chunk's surface made into triangles here, from its cells
// (mesher.rs): surface nets, then made simpler in rounds of joining.
// Several chunks at once, each in a slot. WIDE, SLOTS, ROW, ROUNDS
// and the rules' numbers are written before this by mesher.rs.
//
// Simpler, in rounds: every vertex looks for the vertex beside it
// that it could best become one with (of its material, facing its
// side, and the one kept near enough to the planes that the vertices
// of both lay in), and two that choose each other become one. The
// vertex kept is not moved. Those on the chunk's edge stay, so that
// chunks still join exactly, and those where two materials meet. A
// triangle that would be turned over undoes the last joining of each
// of its corners.
//
// (By blocks of the octree, each twice as long as the last along x,
// then y, then z: 17.0 M triangles on the start view before the far
// rings were let further off, and an oak from 3 m 3.5 M, a trunk
// wanting long narrow strips that blocks cannot be.)

// A cell: three numbers (mesh::cells).
@group(0) @binding(0) var<storage, read> cells: array<u32>;
// Each slot: its first cell, how far its surface may move (cells), and
// whether its mesh is of places only: a vertex its place and no more,
// three numbers of its five, and two indices in each number, 16 bits
// each (`Mesh::place_only` in mesh.rs).
struct Slot {
    first: u32,
    tolerance: f32,
    place_only: u32,
};
@group(0) @binding(1) var<storage, read> slots: array<Slot>;
// For each slot, for each place of a chunk and one cell before it each
// way: the cell that is there, counted from 1; 0 for none.
@group(0) @binding(2) var<storage, read_write> table: array<u32>;
// For each slot, how many indices it has, then how many vertices.
@group(0) @binding(3) var<storage, read_write> counts: array<atomic<u32>>;
// The slots' indices, one slot's after another's, and each slot's vertices, five numbers each, from its first cell's place.
@group(0) @binding(4) var<storage, read_write> indices: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> vertices: array<u32>;
// Of each cell: STAYS, UNDONE (its joining to another, the last it made), USED.
@group(0) @binding(6) var<storage, read_write> flags: array<atomic<u32>>;
// The cell each cell's vertex has become (itself, to begin with) with, from bit 24, the level of blocks that made it so; and which vertex of its slot's mesh a cell is.
@group(0) @binding(7) var<storage, read_write> becomes: array<u32>;
@group(0) @binding(8) var<storage, read_write> number: array<u32>;
// For each cell that vertices have become, the best neighbour to become one with this round: how good (the low numbers are best) above the cell's 20 bits. NONE: none.
@group(0) @binding(9) var<storage, read_write> best: array<atomic<u32>>;
// For each run of RUN cells, how many indices and how many vertices the cells before it write (`count_runs`, `add_runs`).
@group(0) @binding(10) var<storage, read_write> sums: array<u32>;
// For each cell that vertices have become, what they were: the planes
// they lay in, summed (twelve numbers: see `Planes`).
@group(0) @binding(11) var<storage, read_write> planes: array<f32>;
// Which round of joining this is, from 1; how many slots are in use; and how many cells there are.
@group(1) @binding(0) var<uniform> level: vec4<u32>;

const PLACES: u32 = WIDE * WIDE * WIDE;

// Which of a pass's threads this is: they are sent out in rows of ROW (mesher.rs).
fn nth(id: vec3<u32>) -> u32 {
    return id.x + id.y * ROW;
}
const STAYS: u32 = 1u;
const UNDONE: u32 = 2u;
const USED: u32 = 4u;
const REFUSED: u32 = 8u;
const NONE: u32 = 0xffffffffu;

// The slot a cell is of: the last whose first cell is not after it (a slot's cells follow one another).
fn slot_at(cell: u32) -> u32 {
    var lo = 0u;
    var hi = level.y;
    while (lo + 1u < hi) {
        let middle = (lo + hi) / 2u;
        if (slots[middle].first <= cell) {
            lo = middle;
        } else {
            hi = middle;
        }
    }
    return lo;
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

// The planes some vertices lay in (each through its vertex, facing as
// it faces), summed so that how far a point is from them all can be
// told: for a point `u` from `from`, the sum of the squares of its
// distances to the planes is u.A.u + 2 b.u + c. (A quadric, as mesh
// simplifying has used them since Garland and Heckbert; kept from the
// vertex itself, so that its numbers stay small.)
struct Planes {
    // A, a symmetric matrix: its xx, xy, xz, then yy, yz, zz.
    a0: vec3<f32>,
    a1: vec3<f32>,
    b: vec3<f32>,
    c: f32,
    // How many planes.
    n: f32,
};

fn planes_of(cell: u32) -> Planes {
    let i = cell * 12u;
    return Planes(vec3<f32>(planes[i], planes[i + 1u], planes[i + 2u]), vec3<f32>(planes[i + 3u], planes[i + 4u], planes[i + 5u]), vec3<f32>(planes[i + 6u], planes[i + 7u], planes[i + 8u]), planes[i + 9u], planes[i + 10u]);
}

fn write_planes(cell: u32, q: Planes) {
    let i = cell * 12u;
    planes[i] = q.a0.x;
    planes[i + 1u] = q.a0.y;
    planes[i + 2u] = q.a0.z;
    planes[i + 3u] = q.a1.x;
    planes[i + 4u] = q.a1.y;
    planes[i + 5u] = q.a1.z;
    planes[i + 6u] = q.b.x;
    planes[i + 7u] = q.b.y;
    planes[i + 8u] = q.b.z;
    planes[i + 9u] = q.c;
    planes[i + 10u] = q.n;
}

// A times t.
fn times(q: Planes, t: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(vec3<f32>(q.a0.x, q.a0.y, q.a0.z), t), dot(vec3<f32>(q.a0.y, q.a1.x, q.a1.y), t), dot(vec3<f32>(q.a0.z, q.a1.y, q.a1.z), t));
}

// The same planes, told from a point `t` further on.
fn moved(q: Planes, t: vec3<f32>) -> Planes {
    let at = times(q, t);
    return Planes(q.a0, q.a1, q.b + at, q.c + 2.0 * dot(q.b, t) + dot(t, at), q.n);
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
    table[place(slot_at(cell), at)] = cell + 1u;
    becomes[cell] = cell;
    let n = normalize(facing(cell));
    write_planes(cell, Planes(n.x * n, vec3<f32>(n.y * n.y, n.y * n.z, n.z * n.z), vec3<f32>(0.0), 0.0, 1.0));
    // (The cells before the mesh's own and its last ones are its edge: `gather` in mesh.rs says which.)
    atomicStore(&flags[cell], select(0u, STAYS, ((word >> 26u) & 1u) == 1u));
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
    let slot = slot_at(cell);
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

// What joining two vertices would cost: how far the one kept (the one
// with the lower number of the two, so that both agree on it) would be
// from the planes of both, the squares added up, over the tolerance's.
// Over 1 is too far. The sum and not the mean: the vertex kept is then
// no further than the tolerance from any of the planes, however many.
fn cost(a: u32, b: u32, tolerance: f32) -> f32 {
    let kept = min(a, b);
    let gone = max(a, b);
    let here = planes_of(kept);
    let there = moved(planes_of(gone), point(kept) - point(gone));
    return (here.c + there.c) / (tolerance * tolerance);
}

// A round of joining, in four passes. First no vertex has a best neighbour.
@compute @workgroup_size(64)
fn forget(@builtin(global_invocation_id) id: vec3<u32>) {
    if (nth(id) < arrayLength(&cells) / 3u) {
        atomicStore(&best[nth(id)], NONE);
        atomicAnd(&flags[nth(id)], ~REFUSED);
    }
}

// Then every cell looks at the six beside it: where one is of another
// vertex than its own, of the same material and facing the same side,
// the two could become one. Of all that its cells find, a vertex keeps
// the one that costs least.
@compute @workgroup_size(64)
fn propose(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = nth(id);
    if (cell >= arrayLength(&cells) / 3u || cells[cell * 3u] == NONE) {
        return;
    }
    let mine = became(cell).x;
    if ((atomicLoad(&flags[mine]) & STAYS) != 0u) {
        return;
    }
    let word = cells[cell * 3u];
    let slot = slot_at(cell);
    let at = vec3<i32>(at_of(word));
    for (var side = 0u; side < 6u; side++) {
        var beside = at;
        beside[side / 2u] += i32(side & 1u) * 2 - 1;
        if (any(beside < vec3<i32>(0)) || any(beside >= vec3<i32>(i32(WIDE)))) {
            continue;
        }
        let other = table[place(slot, vec3<u32>(beside))];
        if (other == 0u) {
            continue;
        }
        let theirs = became(other - 1u).x;
        if (theirs == mine || (atomicLoad(&flags[theirs]) & STAYS) != 0u || kind(theirs) != kind(mine) || dot(facing(theirs), facing(mine)) <= 0.0) {
            continue;
        }
        let c = cost(mine, theirs, slots[slot].tolerance);
        if (c <= 1.0) {
            // (The cost in eight steps only: a vertex whose best
            // joining is refused then tries another the round after.
            // In 62 steps an oak from 3 m had 2.53 M triangles for
            // 2.20 M, in two steps 2.24 M.)
            // (Among those that cost as much, by a number drawn for the
            // pair and the round, the same from both sides: by the
            // cells' own numbers, which run along the surface, each
            // vertex chose the one before it and only the first two
            // of a row chose each other.)
            var drawn = (min(mine, theirs) * 0x9e3779b1u) ^ (max(mine, theirs) * 0x85ebca6bu) ^ (level.x * 0xc2b2ae35u);
            drawn ^= drawn >> 15u;
            drawn *= 0x2c1b3c6du;
            drawn ^= drawn >> 12u;
            atomicMin(&best[mine], (u32(c * 7.0) << 29u) | ((drawn & 511u) << 20u) | theirs);
        }
    }
}

// Whether two vertices have chosen each other.
fn chosen(cell: u32) -> u32 {
    let found = atomicLoad(&best[cell]);
    if (found == NONE) {
        return NONE;
    }
    let other = found & 0xfffffu;
    let theirs = atomicLoad(&best[other]);
    if (theirs == NONE || (theirs & 0xfffffu) != cell) {
        return NONE;
    }
    return other;
}

// Whether a triangle spreads the way one of its corners faces over
// ground that faces another way: a side longer than SMEAR_FROM cells,
// whose two ends face ways further apart than SMEAR (a cosine), one of
// them that far from the triangle's own plane. Two vertices are joined
// by where they are, not by how they face, and a flat wall became a few
// long triangles whose corners lay on its edges and in the joints
// between two blocks, facing half away from it: lit by those, a tower
// of blocks of 8 m had dark triangles and teeth metres long hanging
// from its joints. And they were other ones each time a mesh was made:
// of two runs' pictures of that tower from 40 m, 9408 pixels were more
// than 8 levels apart and 2974 more than 24; with this rule and the
// rays let out of the solid (`BURIED` in rays.wgsl), 882 and 52. It
// costs 3.10 M triangles for 3.08 on the start view, 2.55 M for 2.52
// with the tower, and nothing in the mesh pass that could be measured.
// Foliage is left out, whose masses face every way: with it, the tower's
// view had 3.44 M. So are the meshes of places only, which have no
// direction to spread.
const SMEAR_FROM: f32 = 1.5;
const SMEAR: f32 = 0.9;
fn smeared(at: array<vec3<f32>, 3>, whose: vec3<u32>) -> bool {
    let material = kind(whose.x) & 255u;
    if (((FOLIAGE[material / 32u] >> (material % 32u)) & 1u) == 1u || slots[slot_at(whose.x)].place_only != 0u) {
        return false;
    }
    let plane = normalize(cross(at[1] - at[0], at[2] - at[0]));
    let faces = array<vec3<f32>, 3>(normalize(facing(whose.x)), normalize(facing(whose.y)), normalize(facing(whose.z)));
    for (var k = 0u; k < 3u; k++) {
        let next = (k + 1u) % 3u;
        if (distance(at[k], at[next]) > SMEAR_FROM && dot(faces[k], faces[next]) < SMEAR && min(dot(plane, faces[k]), dot(plane, faces[next])) < SMEAR) {
            return true;
        }
    }
    return false;
}

// Then every triangle looks at each of its corners that is to go to
// another vertex's place: if that turns the triangle over (seen from
// where its corners face), or smears it, the joining is refused.
@compute @workgroup_size(64)
fn refuse(@builtin(global_invocation_id) id: vec3<u32>) {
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
            let now = vec3<u32>(became(was.x).x, became(was.y).x, became(was.z).x);
            if (now.x == now.y || now.y == now.z || now.x == now.z) {
                continue;
            }
            let toward = facing(was.x) + facing(was.y) + facing(was.z);
            var at = array<vec3<f32>, 3>(point(now.x), point(now.y), point(now.z));
            if (dot(cross(at[1] - at[0], at[2] - at[0]), toward) <= 0.0) {
                continue;
            }
            for (var i = 0u; i < 3u; i++) {
                let to = chosen(now[i]);
                if (to == NONE || to > now[i] || to == now[(i + 1u) % 3u] || to == now[(i + 2u) % 3u]) {
                    continue;
                }
                var then = at;
                then[i] = point(to);
                var whose = now;
                whose[i] = to;
                if (dot(cross(then[1] - then[0], then[2] - then[0]), toward) <= 0.0 || smeared(then, whose)) {
                    atomicOr(&flags[now[i]], REFUSED);
                }
            }
        }
    }
}

// Last, two vertices that are each the other's best become one: the
// one with the lower number is kept, where it is, with the planes of both.
@compute @workgroup_size(64)
fn pair(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = nth(id);
    if (cell >= arrayLength(&cells) / 3u || cells[cell * 3u] == NONE) {
        return;
    }
    let other = chosen(cell);
    if (other == NONE || (atomicLoad(&flags[max(cell, other)]) & REFUSED) != 0u) {
        return;
    }
    if (cell > other) {
        becomes[cell] = other | (level.x << 24u);
    } else {
        let here = planes_of(cell);
        let there = moved(planes_of(other), point(cell) - point(other));
        write_planes(cell, Planes(here.a0 + there.a0, here.a1 + there.a1, here.b + there.b, here.c + there.c, here.n + there.n));
    }
}

// The cell whose vertex a cell's has become, through the joinings that
// have not been undone; and the cell whose joining was the last gone
// through (NONE: it has become no other).
fn became(cell: u32) -> vec2<u32> {
    var to = cell;
    var last = NONE;
    for (var i = 0u; i < ROUNDS; i++) {
        let next = becomes[to] & 0xffffffu;
        if (next == to || (atomicLoad(&flags[to]) & UNDONE) != 0u) {
            break;
        }
        last = to;
        to = next;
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
// other way, seen from where they face), or smeared (two corners that
// move in one round each see the other where it was): the last joining
// of each of its corners is undone. (Run several times: undoing one can turn
// another. A triangle further than the tolerance from a corner it had
// undid them too, until the vertices were joined by their planes: with
// that rule kept an oak from 3 m had 1.08 M triangles in its finest
// ring for 0.62 M, and the picture was no nearer the whole mesh's.)
@compute @workgroup_size(64)
fn check(@builtin(global_invocation_id) id: vec3<u32>) {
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
            let through = array<vec2<u32>, 3>(became(was.x), became(was.y), became(was.z));
            let to = vec3<u32>(through[0].x, through[1].x, through[2].x);
            if (all(to == was) || to.x == to.y || to.y == to.z || to.x == to.z) {
                continue;
            }
            let a = point(to.x);
            let across = cross(point(to.y) - a, point(to.z) - a);
            let a0 = point(was.x);
            let toward = facing(was.x) + facing(was.y) + facing(was.z);
            let turned = dot(across, toward) <= 0.0 && dot(cross(point(was.y) - a0, point(was.z) - a0), toward) > 0.0;
            if (turned || (smeared(array<vec3<f32>, 3>(a, point(to.y), point(to.z)), to) && !smeared(array<vec3<f32>, 3>(a0, point(was.y), point(was.z)), was))) {
                // (The last joining of each corner, only: the ones before it may hold.)
                for (var i = 0u; i < 3u; i++) {
                    if (through[i].y != NONE) {
                        atomicOr(&flags[through[i].y], UNDONE);
                    }
                }
            }
        }
    }
}

// The vertices the triangles that are left use, and how many indices each cell writes.
@compute @workgroup_size(64)
fn used(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    var writes = 0u;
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
                writes += 3u;
            }
        }
    }
    atomicStore(&best[nth(id)], writes);
}

// The meshes are written in the order of the cells, which is the
// order of their places: each cell must know how many indices and
// vertices the cells before it write. In three passes. First each run
// of RUN cells is gone through by one thread: each cell is told how
// many those before it in the run write, and the run's sums are kept.
// (The triangles and vertices were written in the order the threads
// came to them, and drawn slower for it: a mesh pass of 0.88 ms for 0.45.)
const RUN: u32 = 1024u;

@compute @workgroup_size(64)
fn count_runs(@builtin(global_invocation_id) id: vec3<u32>) {
    let run = nth(id);
    if (run * RUN >= level.z) {
        return;
    }
    var written = vec2<u32>(0u);
    for (var cell = run * RUN; cell < min((run + 1u) * RUN, level.z); cell++) {
        let mine = vec2<u32>(select(0u, atomicLoad(&best[cell]), own(cell)), select(0u, 1u, (atomicLoad(&flags[cell]) & USED) != 0u));
        atomicStore(&best[cell], written.x);
        number[cell] = written.y;
        written += mine;
    }
    sums[run * 2u] = written.x;
    sums[run * 2u + 1u] = written.y;
}

// Then one thread tells each run how many the runs before it write.
@compute @workgroup_size(64)
fn add_runs(@builtin(global_invocation_id) id: vec3<u32>) {
    if (nth(id) != 0u) {
        return;
    }
    var written = vec2<u32>(0u);
    for (var run = 0u; run * RUN < level.z; run++) {
        let mine = vec2<u32>(sums[run * 2u], sums[run * 2u + 1u]);
        sums[run * 2u] = written.x;
        sums[run * 2u + 1u] = written.y;
        written += mine;
    }
}

// How many indices and vertices the cells before this one write, in its slot's mesh.
fn before(cell: u32) -> vec2<u32> {
    let first = slots[slot_at(cell)].first;
    return vec2<u32>(atomicLoad(&best[cell]) + sums[cell / RUN * 2u], number[cell] + sums[cell / RUN * 2u + 1u])
        - vec2<u32>(atomicLoad(&best[first]) + sums[first / RUN * 2u], number[first] + sums[first / RUN * 2u + 1u]);
}

// Last, each vertex is written at its number in its slot's mesh.
@compute @workgroup_size(64)
fn number_them(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = nth(id);
    // (For a mesh of places only: the numbers its indices will be put into, half a number each, are emptied first. See `join`.)
    if (own(cell) && slots[slot_at(cell)].place_only != 0u) {
        let mine = before(cell).x;
        let start = atomicLoad(&best[cell]) + sums[cell / RUN * 2u] - mine + mine / 2u;
        for (var k = 0u; k < 10u && start + k < arrayLength(&indices); k++) {
            atomicStore(&indices[start + k], 0u);
        }
    }
    if (cell >= arrayLength(&cells) / 3u || cells[cell * 3u] == NONE || (atomicLoad(&flags[cell]) & USED) == 0u) {
        return;
    }
    let slot = slot_at(cell);
    atomicAdd(&counts[SLOTS + slot], 1u);
    let p = point(cell);
    if (slots[slot].place_only != 0u) {
        let to = slots[slot].first * 5u + before(cell).y * 3u;
        vertices[to] = bitcast<u32>(p.x);
        vertices[to + 1u] = bitcast<u32>(p.y);
        vertices[to + 2u] = bitcast<u32>(p.z);
        return;
    }
    let to = (slots[slot].first + before(cell).y) * 5u;
    vertices[to] = bitcast<u32>(p.x);
    vertices[to + 1u] = bitcast<u32>(p.y);
    vertices[to + 2u] = bitcast<u32>(p.z);
    vertices[to + 3u] = cells[cell * 3u + 2u];
    vertices[to + 4u] = cells[cell * 3u + 1u] >> 24u;
}

// And the triangles that are left.
@compute @workgroup_size(64)
fn join(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!own(nth(id))) {
        return;
    }
    let slot = slot_at(nth(id));
    // (Where its indices go: after those of all the cells before it, of whatever slot. The slots' indices follow one another with nothing between.)
    var at = atomicLoad(&best[nth(id)]) + sums[nth(id) / RUN * 2u];
    // A mesh of places only: its indices two to a number, 16 bits
    // each, from where the slot's begin. Two cells may write into one
    // number, a half each: the halves are added to a number that
    // `number_them` emptied.
    let place_only = slots[slot].place_only != 0u;
    let mine = before(nth(id)).x;
    let first = at - mine;
    var half = mine;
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
            atomicAdd(&counts[slot], 3u);
            var numbers = vec3<u32>(before(to.x).y, before(to.y).y, before(to.z).y);
            if (place_only) {
                for (var c = 0u; c < 3u; c++) {
                    let word = first + (half + c) / 2u;
                    if (word < arrayLength(&indices)) {
                        atomicOr(&indices[word], numbers[c] << (((half + c) & 1u) * 16u));
                    }
                }
                half += 3u;
                continue;
            }
            if (at + 3u <= arrayLength(&indices)) {
                atomicStore(&indices[at], numbers.x);
                atomicStore(&indices[at + 1u], numbers.y);
                atomicStore(&indices[at + 2u], numbers.z);
            }
            at += 3u;
        }
    }
}
