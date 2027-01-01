// The rays through the octrees: toward the sun, and the foliage a ray
// comes through, which the maps of the ground read too (crowns.wgsl,
// cover.wgsl).
// (leaves.wgsl comes before this file.)

// What a ray met.
struct Hit {
    t: f32,              // how far along the ray (cm); negative: nothing
    ring: u32,
    at: vec3<f32>,       // where, in the ring's window, in its cells
    normal: vec3<f32>,   // of the side of the cube it came in by
    cell: u32,           // the surface cell it is in, among the nodes; NO_CELL: in a solid cube
    // The closest the ray came to a surface it did not meet, as a share of
    // how far it had gone by then: how wide a cone about it stays clear.
    clear: f32,
    steps: i32,          // how many steps it took (STEPS - 1: it ran out of them)
    leaves: f32,         // how much foliage it came through on the way (cm)
    leaf_from: f32,      // how far along it first came into foliage (cm)
    needles: f32,        // 1 if that foliage was needles
    // How far it went through solid on coming to where the rings hold
    // foliage, before any surface told it what the solid was (cm).
    unknown: f32,
    // How much of the cone about it what it came through far off fills
    // (0 to 1): see `FAR_SOFT`.
    covered: f32,
};

// The most steps a ray takes.
const STEPS: i32 = 512;
const NO_CELL: u32 = 0xFFFFFFFFu;

// How far a place in surface cell `cell` is from the surface, in `UNIT`s.
// A cell is one number here: the plane nearest to its corners
// (`Tree::for_rays` in octree.rs).
// xyz: how fast the distance changes across the cell along each axis; w: the distance at the cell's corner of least x, y and z.
fn plane(cell: u32) -> vec4<f32> {
    let word = nodes[cell];
    let n = unfolded(vec2<f32>(vec2<u32>(word >> 8u, word >> 16u) & vec2<u32>(255u)) / 127.5 - 1.0);
    let middle = (f32(word & 255u) / 127.5 - 1.0) * PLANE_REACH;
    return vec4<f32>(n, middle - 0.5 * (n.x + n.y + n.z)) * UNIT;
}

// Whether a material is a tree's foliage.
// Is it a tree's wood (its bark)?
fn is_wood(material: u32) -> bool {
    return material == BARK || material == BIRCH || material == PINE_BARK || material == GINKGO_BARK || material == CHERRY_BARK;
}

fn is_foliage(material: u32) -> bool {
    return is_broadleaf(material) || is_needles(material);
}

// What surface cell `cell` is made of.
fn cell_material(cell: u32) -> u32 {
    return nodes[cell] >> 24u;
}

// The surface cell of ring `ring` that place `p` is in (in the ring's
// window, in its cells), among the nodes: NO_CELL where it is in the
// air, in a solid cube, or in a chunk that is not there. The way down
// a chunk's octree is `trace`'s.
fn cell_at(ring: u32, p: vec3<f32>) -> u32 {
    if (any(p < vec3<f32>(0.0)) || any(p >= vec3<f32>(CHUNK * f32(window_wide())))) {
        return NO_CELL;
    }
    let chunk = vec3<u32>(p / CHUNK);
    let root = grid[in_grid(ring, chunk)];
    if (root == MISSING || root == EMPTY || root == SOLID) {
        return NO_CELL;
    }
    var corner = vec3<f32>(chunk) * CHUNK;
    var size = CHUNK;
    var node = 0u;
    for (var level = 0u; level < CHUNK_BITS; level++) {
        size *= 0.5;
        let upper = p >= corner + size;
        let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
        corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
        let word = nodes[root + 1u + node];
        if ((((word >> child) & 1u) == 0u) || (((word >> (8u + child)) & 1u) == 1u)) {
            return NO_CELL;
        }
        let nth = countOneBits(word & ~(word >> 8u) & 0xFFu & ((1u << child) - 1u));
        node = (word >> 16u) + nth;
        if (size == 1.0) {
            let head = nodes[root];
            return root + 1u + (head & 0xFFFFu) + ((word >> 16u) << ((head >> 29u) & 3u)) + nth;
        }
    }
    return NO_CELL;
}

// The land's own ground at a place the mesh pass drew as `FAR_LAND`
// (mesh.rs): the octree's own cell there says which way it faces.
// `at`: where (cm from the camera) with a cell's width, `n` the way
// the mesh faces. The mesh is not quite where the octree's surface
// is, and less so where it was made from wider cells
// (`mesh::coarser`): the cell is looked for at the place, then a little
// under it and over it, further each time.
//
// (A mesh is not made the same twice, and by the mesh's normals two
// pictures from one place, from two runs, were 2.23 levels apart from 4
// to 16 km; by the cells' 1.76. No cell of ground is found for 6 pixels
// of the picture from 1500 m up at 1920 x 1080, 10 from 400 m, none from
// the ground. The reading is 3.13 to 3.15 ms of light pass for 2.95 to
// 3.00 from 1500 m up, where the far land is most of the picture, and
// nothing that could be measured from the ground. A ray back into the
// ground in its place: 3.24 to 3.29 ms, and 108 pixels with no cell.)
struct Ground {
    // The way the land faces there, by the cell's own plane: the mesh's way where none of the places is in a cell of ground.
    faces: vec3<f32>,
    // Where, as `at`, but in the cell: the sun's ray starts from the land, not from a mesh that may be cells off it.
    at: vec4<f32>,
};

fn ground_under(at: vec4<f32>, n: vec3<f32>) -> Ground {
    let ring = u32(log2(at.w) + 0.5);
    let p = at.xyz / at.w + globals.eye_in_window[ring].xyz;
    for (var i = 0; i < LAND_PROBES; i++) {
        let off = f32((i + 1) / 2) * select(LAND_PROBE, -LAND_PROBE, (i & 1) == 1);
        let cell = cell_at(ring, p + n * off);
        if (cell != NO_CELL && cell_material(cell) == LAND) {
            let faces = normalize(plane(cell).xyz);
            return Ground(faces * sign(dot(faces, n)), vec4<f32>(at.xyz + n * off * at.w, at.w));
        }
    }
    return Ground(n, at);
}
const LAND_PROBES: i32 = 11;
const LAND_PROBE: f32 = 0.7;

// What a ray from `start` (cm from the camera) toward `dir` meets first.
// It begins in ring `first`, and goes on in the next ring once it is
// `reach` of a ring's cells from where it started, or where the ring is
// not loaded: the further it has gone, the coarser what it is tested
// against.
//
// At each step it finds the cube of the octree it is in (octree.rs) and
// goes to where it leaves it: the largest empty cube, or a cell the surface
// passes through. There it is tested against the surface itself; or, with
// `cubes`, the cell counts as a whole cube if most of it is inside, which
// shows the cells as they are. `inside`: the foliage the ray starts in
// (14 leaves, 15 needles), or 0. `leaves_from`: how far along the ray
// the rings begin to hold foliage: what is before it is read from the
// foliage's own ring (`leaves_near`) by `sun_ray`, for the rays that
// nothing stopped. A ray that comes into that ring inside a mass does
// not know it: taken for a wall, the mass left dark stepped patches on
// the trunk and the ground. It is gone through as `unknown`. (`leaves_near` called from in
// here, only for the rays that get that far, made the light pass 11 ms
// for 3.7: the whole of it in every pixel's loop.)
// `buried`: how far the ray may go to come out of the solid it starts in
// (cm): see `BURIED`.
//
// `FAR_SOFT`: past where a ray leaves the ring it began in, the cone
// about it widens to so many times more than was asked, over as far
// again, and what it meets is no longer a surface that stops it or not:
// the ray goes on through, and what it came through under a surface
// counts by how much of the cone's width it is (`covered`); it is
// stopped when that is all of it. A ray to the sun goes on into rings
// with coarser and coarser cells, and a bough 10 to 40 m along it is a
// few of those cells: with the sun's own narrow cone it cast its cells
// on the ground, dark rhombuses with crisp edges, plain on snow under a
// low sun. And with a wide cone that a cell stopped or not, by how far
// under its surface the ray was, a cell deep in the wood stopped all of
// it and the ones beside it a part: pale shade with dark shapes of
// straight sides in it, a metre across. How far a ray goes through
// something changes little by little from one ray to the next, whatever
// the cells: a bough thinner than the cone casts a pale shade with a
// soft edge, wider than the sun would make it, and a trunk a dark one.
const FAR_SOFT: f32 = 2.0;
// Past where `leaves_near` reads them, a fir's needles count along a ray
// only in the cells the crown's surface passes through, by the share of
// the way across each that is under it, this many times over; the whole
// cubes inside the crown count for nothing. Inside a crown the octree
// has whole cubes of many cells, and a sun near the horizon runs along
// their faces: all of a cube's length through needles on one side of a
// face and none on the other, and on snow at sunrise the firs' shade
// was in blocks a metre across. (Without the far needles the blocks
// were gone; with the stretch from where a ray came into needles to
// where it left them, they were not.) A ray through a crown crosses its
// surface coming in, going out, and at each tier between. In summer a
// fir's shade in a wood is a little paler for it.
const FIR_SHELL: f32 = 7.0;
// That is for a low sun only. Under a higher one a ray does not run
// along the cubes' faces, and the crown's surface alone cast a shade of
// rings, the outline of each tier dark and the middle pale, paler than a
// fir's is. How much a fir's whole cubes count (0 to 1) for a ray that
// rises `up` of its way: nothing below 7 degrees, all from 20 on, and
// the cells of its surface as many times less.
fn fir_whole(up: f32) -> f32 {
    return smoothstep(0.12, 0.35, up);
}
fn trace(start: vec3<f32>, dir: vec3<f32>, first: u32, reach: f32, cone: f32, cubes: bool, inside: u32, leaves_from: f32, buried: f32) -> Hit {
    let span = CHUNK * f32(window_wide());   // a window's width in cells
    // (Never quite along an axis: no division by nothing.)
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    var hit: Hit;
    hit.ring = first;
    hit.normal = -dir;
    hit.cell = NO_CELL;
    hit.clear = 1.0;
    hit.covered = 0.0;
    var t = 0.0;
    let soft_from = reach * f32(1u << first);
    // Where the ray left the last cell the surface passes through: how far it was from the surface there (in `UNIT`s), how fast that was changing (a cell of the way), and how far along.
    // (For the ring it began in only: far off nothing reads it.)
    var left = vec3<f32>(0.0, 0.0, -1e9);
    // How many cells of solid it has come through since.
    var through = 0.0;
    // (The ray has not come out of what it starts in yet.)
    var under = buried > 0.0;
    // The foliage the ray is in (0: none): that of the last surface it came to (what is solid behind it then is foliage too).
    var leafy = inside;
    // (Whether the ray is still where no ring holds foliage.)
    var near_to_read = leaves_from > 0.0;
    var unsure = near_to_read;
    // Far off: whether the ray knows what the solid it is in is made of
    // (it came into it by a surface), and the solid it has come through
    // without knowing, as cells of the cone's width and in cm, until a
    // surface says. A coarser ring's trees are fatter than a finer
    // one's: a ray that goes on to the next ring in the air beside a
    // crown is inside the crown's whole cubes there, with no surface
    // crossed to say they are foliage. Taken for wood, they cast their
    // own shapes in a crown's shade: dark blocks a metre across, with
    // straight sides.
    var known = false;
    var pending = vec2<f32>(0.0);
    hit.unknown = 0.0;
    hit.leaves = 0.0;
    hit.leaf_from = 0.0;
    hit.needles = 0.0;
    for (var i = 0; i < STEPS; i++) {
        hit.steps = i;
        near_to_read = near_to_read && t < leaves_from;
        while (hit.ring + 1u < RINGS && t > reach * f32(1u << hit.ring)) {
            hit.ring += 1u;
        }
        var cell = f32(1u << hit.ring);
        // Far off, the cone about the ray is wider than the sun is, and so many cells across here: see `FAR_SOFT`.
        let far = cone > 0.0 && !cubes && t > soft_from;
        var p = (start + dir * t) / cell + globals.eye_in_window[hit.ring].xyz;
        hit.t = t;
        var root = MISSING;
        var chunk = vec3<u32>(p / CHUNK);
        if (all(p >= vec3<f32>(0.0)) && all(p < vec3<f32>(span))) {
            root = grid[in_grid(hit.ring, chunk)];
        }
        if (root == MISSING) {
            // Just after the land is entered a ring may not have its middle yet, which finer rings hide (`behind` in stream.rs): the next finer one that has the place.
            // (Without it the ray went on to the coarser rings, which did not have it either, and there were no shadows at first.)
            for (var k = hit.ring; k > 0u; k--) {
                let finer = (start + dir * t) / f32(1u << (k - 1u)) + globals.eye_in_window[k - 1u].xyz;
                if (!(all(finer >= vec3<f32>(0.0)) && all(finer < vec3<f32>(span)))) {
                    break;
                }
                let held = grid[in_grid(k - 1u, vec3<u32>(finer / CHUNK))];
                if (held != MISSING) {
                    hit.ring = k - 1u;
                    cell = f32(1u << hit.ring);
                    p = finer;
                    chunk = vec3<u32>(p / CHUNK);
                    root = held;
                    break;
                }
            }
        }
        hit.at = p;
        let cone_cells = 2.0 * cone * (1.0 + FAR_SOFT * smoothstep(soft_from, 2.0 * soft_from, t)) * t / cell;
        if (root == MISSING) {
            // Out of the ring's window, or not loaded yet: the next ring has it, coarser.
            hit.ring += 1u;
            if (hit.ring >= RINGS) {
                break;
            }
            continue;
        }
        under = under && t < buried;
        if (root == SOLID && leafy == 0u && !under) {
            return hit;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;
        var solid = root == SOLID;
        if (root != EMPTY && root != SOLID) {
            var node = 0u;
            for (var level = 0u; level < CHUNK_BITS; level++) {
                size *= 0.5;
                let upper = p >= corner + size;
                let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
                corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
                let word = nodes[root + 1u + node];
                if (((word >> child) & 1u) == 0u) {
                    break;   // an empty cube
                }
                if (((word >> (8u + child)) & 1u) == 1u) {
                    solid = true;
                    break;
                }
                let divided = word & ~(word >> 8u) & 0xFFu;
                let nth = countOneBits(divided & ((1u << child) - 1u));
                node = (word >> 16u) + nth;
                if (size == 1.0) {
                    // (The first number of the chunk: how many nodes, and how wide the places of its cells are told. octree.rs.)
                    let head = nodes[root];
                    surface = root + 1u + (head & 0xFFFFu) + ((word >> 16u) << ((head >> 29u) & 3u)) + nth;
                }
            }
        }
        // To where it leaves the cube.
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        var across = max(min(out.x, min(out.y, out.z)), 0.0);
        if (near_to_read && !solid && surface == NO_CELL) {
            // (Through air, no further than where foliage begins to count:
            // an empty cube of a finer ring can reach far past it, and
            // the ray would come into the foliage's ring inside a mass.)
            across = min(across, (leaves_from - t) / cell);
        }
        var in_unknown = false;
        if (cubes || !(solid || surface != NO_CELL)) {
            leafy = 0u;
            known = false;
            // (Out into the air with no surface crossed: nothing says what it was, and it counts for nothing.)
            pending = vec2<f32>(0.0);
        } else {
            if (surface != NO_CELL) {
                let material = cell_material(surface);
                leafy = select(0u, material, is_foliage(material));
                // What the solid behind was: this surface's. Wood or
                // ground by its width in the cone, a broadleaf's mass
                // as foliage, a fir's whole cubes as `fir_whole` says.
                if (leafy == 0u) {
                    hit.covered += pending.x;
                } else {
                    hit.leaves += pending.y * select(fir_whole(dir.y), leaf_left(leaf_cover_of(leaf_kind(leafy))), is_broadleaf(leafy));
                }
                pending = vec2<f32>(0.0);
                known = true;
            }
            if (!near_to_read && unsure && leafy == 0u && surface == NO_CELL) {
                // Just come to where the rings hold foliage, and in solid:
                // a mass, or wood, or the ground? Nothing says until a
                // surface is met. It is gone through and noted, for
                // whoever knows what the ray was in to settle (`sun_ray`).
                hit.unknown += across * cell;
                solid = false;
                in_unknown = true;
            } else if (leafy != 0u) {
                // Foliage lets the ray by, and counts for nothing where it has lost its leaves.
                // (A broadleaf's, far off, by the share of its mass that is left, evenly: see `leaf_left`.)
                let thin = select(1.0, leaf_left(leaf_cover_of(leaf_kind(leafy))), is_broadleaf(leafy));
                // (Nor before `leaves_from`, in a ring that holds some because the finer ones are not loaded: `leaves_near` counts that.)
                if (!near_to_read && thin > 0.0) {
                    if (hit.leaves == 0.0) {
                        hit.leaf_from = t;
                        hit.needles = f32(is_needles(leafy));
                    }
                    // In a cell its surface passes through, the share of the way across that is under it (as `leaves_near` has it).
                    var share = 1.0;
                    if (surface != NO_CELL) {
                        let d = plane(surface);
                        let coming = dot(d.xyz, clamp(p - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                        let going = dot(d.xyz, clamp(p + step_dir * across - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                        share = (max(-coming, 0.0) + max(-going, 0.0)) / max(abs(coming) + abs(going), 1e-6);
                    }
                    // (A fir's whole cubes count for nothing under a low sun: see `FIR_SHELL`.)
                    let whole = fir_whole(dir.y);
                    hit.leaves += across * cell * share * select(thin, select(whole, mix(FIR_SHELL, 1.0, whole), surface != NO_CELL), is_needles(leafy));
                    if (hit.leaves > LEAVES_DEEP) {
                        hit.t = -1.0;
                        return hit;
                    }
                }
                solid = false;
                surface = NO_CELL;
            }
        }
        if (under) {
            // Is it under the surface where it comes into the cube, and still where it leaves it?
            var still = vec2<bool>(solid);
            if (surface != NO_CELL) {
                let d = plane(surface);
                still.x = dot(d.xyz, clamp(p - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w < 0.0;
                still.y = dot(d.xyz, clamp(p + step_dir * across - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w < 0.0;
            }
            under = still.x && still.y;
            if (still.x) {
                t += (across + 0.01) * cell;
                continue;
            }
        }
        // (Unsure only as long as it has been in such solid all the way since.)
        unsure = near_to_read || in_unknown;
        if (solid && far && !known) {
            pending += vec2<f32>(across / cone_cells, across * cell);
        } else if (solid && far) {
            hit.covered += across / cone_cells;
            if (hit.covered >= 1.0) {
                return hit;
            }
        } else if (solid) {
            // A solid cell holds no distance. Come into straight from a
            // cell the surface passes through, with a cone about the
            // ray, the ray is taken to go on sinking as it was, and is
            // stopped when it is under the surface by the cone's radius,
            // or three cells into the solid: stopped at once, it cut a
            // shadow's soft edge where the ray was still nearly on the
            // surface, in teeth as large as the cells.
            let sunk = left.x + min(left.y, 0.0) * across;
            through += across;
            if (cone == 0.0 || through > 3.0 || abs(t - left.z) > 0.5 * cell || sunk * cell < -cone * UNIT * (t + across * cell)) {
                return hit;
            }
            hit.clear = min(hit.clear, sunk * cell / (UNIT * (t + across * cell)));
            left = vec3<f32>(sunk, left.y, t + (across + 0.01) * cell);
        }
        if (surface != NO_CELL) {
            hit.cell = surface;
            let d = plane(surface);
            if (cubes) {
                if (d.w + 0.5 * (d.x + d.y + d.z) < 0.0) {
                    return hit;
                }
            } else if (far) {
                // How much of its way across the cell the ray is under the surface.
                let coming = dot(d.xyz, clamp(p - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                let going = dot(d.xyz, clamp(p + step_dir * across - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                let low = min(coming, going);
                hit.covered += across * clamp(-low / max(max(coming, going) - low, 1e-6), 0.0, 1.0) / cone_cells;
                if (hit.covered >= 1.0) {
                    return hit;
                }
            } else {
                // Is the ray under the surface anywhere on its way across the cell?
                // (Where it comes in and where it goes out: between the two the distance to a plane goes straight.)
                for (var k = 0; k < 2; k++) {
                    let f = clamp(p + step_dir * (across * f32(k)) - corner, vec3<f32>(0.0), vec3<f32>(1.0));
                    let above = dot(d.xyz, f) + d.w;
                    let clear = above * cell / (UNIT * max(t + across * cell * f32(k), 1e-3));
                    if (clear < -cone) {
                        return hit;
                    }
                    hit.clear = min(hit.clear, clear);
                    left = vec3<f32>(select(left.x, above, k == 0), above, 0.0);
                }
            }
            // (x was the distance coming in, y is the distance going out.)
            left = vec3<f32>(left.y, (left.y - left.x) / max(across, 1e-3), t + (across + 0.01) * cell);
            through = 0.0;
            hit.cell = NO_CELL;
        }
        // (And a hundredth of a cell beyond.)
        t += (across + 0.01) * cell;
        hit.normal = -sign(step_dir) * vec3<f32>(out == vec3<f32>(across));
    }
    hit.t = -1.0;
    return hit;
}

// (By how many rings coarser than the foliage's own `leaves_near` goes
// through it: `NEAR_COARSER`, from foliage.rs.)

// The foliage a ray from `start` toward `dir` comes through in its first
// `upto` cm, read from the ring whose cells are as wide as the foliage's
// own (`FOLIAGE_CELL`): the rings with finer cells hold none of it. A
// mass has nothing finer than those cells in it, and written into the
// finer rings it was most of what a tree's octrees held (49.4 M numbers
// for 14.5 M, the oak from 7 m) and of what loading it took.
//
// `coarser`: by how many rings coarser than that it is read.
//
// x: how much foliage (cm); y: how far along it began; z: 1 if needles;
// w: the foliage the ray is in at `upto` (14, 15 or 0).
// In a cell its surface passes through, the share of the way that is
// under the surface counts, from the cell's corners: they are the
// foliage's own grid, the one the finer rings read it from.
//
// `leaves_crown`: how much broadleaf crown the last ray came through
// (cm), leaves on it or not: where its leaves fall in autumn (crowns.wgsl).
// `leaves_end`: how far along the last ray was when it left the last
// foliage it counted.
var<private> leaves_crown: f32;
// (And how much of that was a birch's crown or a cherry's, whose fallen leaves are drawn as a birch's, a ginkgo's and a maple's.)
var<private> leaves_kinds: vec3<f32>;
var<private> leaves_end: f32;

fn leaves_near(start: vec3<f32>, dir: vec3<f32>, upto: f32, inside: u32, coarser: u32) -> vec4<f32> {
    leaves_crown = 0.0;
    leaves_kinds = vec3<f32>(0.0);
    leaves_end = 0.0;
    let ring = u32(log2(FOLIAGE_CELL) + 0.5) + coarser;
    let cell = FOLIAGE_CELL * f32(1u << coarser);
    let span = CHUNK * f32(window_wide());
    let step_dir = dir + select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    var found = vec3<f32>(0.0);
    var leafy = inside;
    var t = 0.0;
    for (var i = 0; i < 128 && t < upto; i++) {
        let p = (start + dir * t) / cell + globals.eye_in_window[ring].xyz;
        if (!(all(p >= vec3<f32>(0.0)) && all(p < vec3<f32>(span)))) {
            break;
        }
        let chunk = vec3<u32>(p / CHUNK);
        let root = grid[in_grid(ring, chunk)];
        if (root == MISSING) {
            break;
        }
        var corner = vec3<f32>(chunk) * CHUNK;
        var size = CHUNK;
        var surface = NO_CELL;
        var solid = root == SOLID;
        // (A chunk with no foliage in it, by the top bit of its first number, is gone by whole: all of the land where no tree stands.)
        if (root != EMPTY && root != SOLID && (nodes[root] >> 31u) == 1u) {
            var node = 0u;
            for (var level = 0u; level < CHUNK_BITS; level++) {
                size *= 0.5;
                let upper = p >= corner + size;
                let child = u32(upper.x) | (u32(upper.y) << 1u) | (u32(upper.z) << 2u);
                corner += select(vec3<f32>(0.0), vec3<f32>(size), upper);
                let word = nodes[root + 1u + node];
                if (((word >> child) & 1u) == 0u) {
                    break;
                }
                if (((word >> (8u + child)) & 1u) == 1u) {
                    solid = true;
                    break;
                }
                let divided = word & ~(word >> 8u) & 0xFFu;
                let nth = countOneBits(divided & ((1u << child) - 1u));
                node = (word >> 16u) + nth;
                if (size == 1.0) {
                    // (The first number of the chunk: how many nodes, and how wide the places of its cells are told. octree.rs.)
                    let head = nodes[root];
                    surface = root + 1u + (head & 0xFFFFu) + ((word >> 16u) << ((head >> 29u) & 3u)) + nth;
                }
            }
        }
        let far_side = corner + select(vec3<f32>(0.0), vec3<f32>(size), step_dir > vec3<f32>(0.0));
        let out = (far_side - p) / step_dir;
        let across = max(min(out.x, min(out.y, out.z)), 0.0);
        // (No further than `upto`.)
        let way = min(across * cell, upto - t);
        if (!(solid || surface != NO_CELL)) {
            leafy = 0u;
        } else {
            var share = 1.0;
            if (surface != NO_CELL) {
                let material = cell_material(surface);
                leafy = select(0u, material, is_foliage(material));
                if (leafy != 0u) {
                    // (The share of the way across it that is under its plane.)
                    let d = plane(surface);
                    let coming = dot(d.xyz, clamp(p - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                    let going = dot(d.xyz, clamp(p + step_dir * across - corner, vec3<f32>(0.0), vec3<f32>(1.0))) + d.w;
                    share = clamp(max(-coming, 0.0) + max(-going, 0.0), 0.0, 1e9) / max(abs(coming) + abs(going), 1e-6);
                }
            }
            // (Not a fern's fronds: they drop no leaves.)
            if (is_broadleaf(leafy) && leafy != FERN_LEAVES) {
                leaves_crown += way * share;
                leaves_kinds += way * share * vec3<f32>(f32(leafy == BIRCH_LEAVES || leafy == CHERRY_LEAVES), f32(leafy == GINKGO_LEAVES), f32(leafy == MAPLE_LEAVES));
            }
            // (A broadleaf's mass by the share of it that is left, evenly: see `leaf_left`.)
            let thin = select(1.0, leaf_left(leaf_cover_of(leaf_kind(leafy))), is_broadleaf(leafy));
            if (leafy != 0u && share > 0.0 && thin > 0.0) {
                if (found.x == 0.0) {
                    found = vec3<f32>(0.0, t, f32(is_needles(leafy)));
                }
                found.x += thin * way * share;
                leaves_end = t + way;
            }
        }
        t += (across + 0.01) * cell;
    }
    return vec4<f32>(found, f32(leafy));
}

// Where a ray from a surface the mesh pass drew starts: `at` is where
// the surface is (cm from the camera) with a cell's width there, `n`
// the way it faces. BIAS cells off it: the triangles are not quite
// where the octree's surface is. The program writes it, from how far
// the simplified mesh may be off: mesh.rs. BIAS_COARSER is the same
// for every ring but the finest, whose meshes may be further off, and
// BIAS_FAR for the rings whose cells are FAR_CELL wide or wider,
// further still.
fn ray_start(at: vec4<f32>, n: vec3<f32>) -> vec3<f32> {
    return at.xyz + n * at.w * select(select(BIAS, BIAS_COARSER, at.w > 1.5), BIAS_FAR, at.w >= FAR_CELL - 0.5);
}

// A ray toward the sun stays in a ring for this many of the ring's cells,
// so that the steps a ray along a slope can take have an end. (With 160
// steps and no such rule, a slope in the shade of a low sun was lit in
// patches: its rays ran out of steps. At 128 cells, 48 pixels of that view
// differ from rays that go all the way in the finest ring; at 64, 92.)
const REACH: f32 = 128.0;
// How wide the sun is seen from the ground, from its middle to its edge
// (the tangent of 0.265 degrees).
const SUN: f32 = 0.004625;

// How deep in the octree's solid a place the mesh pass drew may be, in
// cells of its ring. A mesh is made from cells four times as wide as the
// ring's (`mesh::COARSER`), and cuts the sharp edges and corners of what
// was built by that much: a ray that began in there was stopped where it
// began, and a built block had dark ragged strips along its edges and
// dark triangles at its corners, different ones in each ring. Such a ray
// is let out: nothing stops it until it has come to the air, or has
// risen this far from the mesh without. The light pass at 1920 x 1080,
// each twice: 7.35 and 7.36 ms for 7.34 and 7.17 at the start, 12.35
// and 11.75 for 12.24 and 11.66 in autumn from 40 m up, and 10.65 and
// 10.47 for 9.87 and 9.88 under the bare trees of winter.
const BURIED: f32 = 3.0;

// What a ray comes to of what moves (movers.rs).
struct Met {
    stopped: bool,
    leaves: f32,         // as `Hit`'s
    leaf_from: f32,
    leaf_end: f32,       // how far along it left the last foliage
    needles: f32,
};

fn mover_place(i: u32) -> vec3<f32> {
    return bitcast<vec3<f32>>(vec3<u32>(movers[i], movers[i + 1u], movers[i + 2u]));
}

// A ray from `start` toward `dir` through all that moves: the ray is
// turned into each one's frame, and goes through its boxes and their
// triangles there. A solid is met only where the ray goes in: the
// surface it starts from may be the thing's own, and a little inside it.
// `foliage`: only what foliage it comes through is asked.
fn through_movers(start: vec3<f32>, dir: vec3<f32>, foliage: bool) -> Met {
    var met = Met(false, 0.0, 0.0, 0.0, 0.0);
    for (var m = 1u; m <= movers[0]; m++) {
        let told = m * MOVER;
        let leaf = movers[told + 3u];
        if (foliage && leaf == 0u) {
            continue;
        }
        let turn = mat3x3<f32>(mover_place(told), mover_place(told + 4u), mover_place(told + 8u));
        let boxes = movers[told + 7u];
        let count = movers[told + 11u];
        let triangles = boxes + count * BOX;
        let begin = (start - mover_place(told + 12u)) * turn;
        var way = dir * turn;
        way += select(vec3<f32>(0.0), vec3<f32>(1e-6), abs(way) < vec3<f32>(1e-6));
        // Of foliage, how far it goes between going in and coming out:
        // the ways out less the ways in, in whatever order they are met
        // (one more way out than in: it starts inside).
        var between = 0.0;
        var inside = 0;
        var first = 1e9;
        var last = 0.0;
        var i = 0u;
        while (i < count) {
            let b = boxes + i * BOX;
            let one = (mover_place(b) - begin) / way;
            let other = (mover_place(b + 4u) - begin) / way;
            let comes = min(one, other);
            let goes = max(one, other);
            if (max(max(comes.x, max(comes.y, comes.z)), 0.0) > min(goes.x, min(goes.y, goes.z))) {
                i = movers[b + 3u];
                continue;
            }
            let few = movers[b + 7u];
            for (var k = 0u; k < (few & 15u); k++) {
                let t = triangles + ((few >> 4u) + k) * TRIANGLE;
                let a = mover_place(t);
                let ab = mover_place(t + 3u) - a;
                let ac = mover_place(t + 6u) - a;
                let p = cross(way, ac);
                let det = dot(ab, p);
                if (det == 0.0 || (leaf == 0u && det < 0.0)) {
                    continue;
                }
                let s = begin - a;
                let q = cross(s, ab);
                let u = dot(s, p) / det;
                let v = dot(way, q) / det;
                let far = dot(ac, q) / det;
                if (u < 0.0 || v < 0.0 || u + v > 1.0 || far <= 0.0) {
                    continue;
                }
                if (leaf == 0u) {
                    met.stopped = true;
                    return met;
                }
                if (det > 0.0) {
                    between -= far;
                    inside -= 1;
                    first = min(first, far);
                } else {
                    between += far;
                    inside += 1;
                    last = max(last, far);
                }
            }
            i++;
        }
        if (last > 0.0) {
            let begins = select(first, 0.0, inside > 0);
            if (met.leaves == 0.0 || begins < met.leaf_from) {
                met.leaf_from = begins;
                met.needles = f32(is_needles(leaf));
            }
            met.leaf_end = max(met.leaf_end, last);
            met.leaves += max(between, 0.0) * select(1.0, leaf_left(leaf_cover_of(leaf_kind(leaf))), is_broadleaf(leaf));
        }
    }
    return met;
}

// The ray toward the sun from a surface the mesh pass drew: `at` is where
// (cm from the camera) with a cell's width there, `n` the way it faces.
// `material`: what is there (a leaf's ray starts inside its foliage).
fn sun_ray(at: vec4<f32>, n: vec3<f32>, material: u32) -> Hit {
    var ray = land_ray(at, n, material);
    if (movers[0] == 0u || ray.t >= 0.0) {
        return ray;
    }
    let met = through_movers(ray_start(at, n), globals.sun.xyz, false);
    if (met.stopped) {
        ray.t = 0.0;
        return ray;
    }
    if (met.leaves > 0.0) {
        if (ray.leaves == 0.0 || met.leaf_from < ray.leaf_from) {
            ray.leaf_from = met.leaf_from;
            ray.needles = met.needles;
        }
        ray.leaves += met.leaves;
    }
    return ray;
}

// The same, through the land alone.
fn land_ray(at: vec4<f32>, n: vec3<f32>, material: u32) -> Hit {
    // (In the ring whose cells are that wide.)
    let start = ray_start(at, n);
    let ring = u32(log2(at.w) + 0.5);
    let inside = select(0u, material, is_foliage(material));
    let buried = select(BURIED * at.w / max(dot(n, globals.sun.xyz), 0.1), 0.0, inside != 0u);
    if (at.w >= FOLIAGE_CELL) {
        return trace(start, globals.sun.xyz, ring, REACH, SUN, false, inside, 0.0, buried);
    }
    // From a ring finer than the foliage's: what foliage there is before
    // the ray has gone on to the foliage's ring is read from that ring,
    // and the ray counts it from there on.
    let coarse_from = REACH * FOLIAGE_CELL * 0.5;
    var ray = trace(start, globals.sun.xyz, ring, REACH, SUN, false, 0u, coarse_from, buried);
    if (ray.t >= 0.0) {
        return ray;
    }
    let near = leaves_near(start, globals.sun.xyz, coarse_from, inside, NEAR_COARSER);
    if (ray.unknown > 0.0) {
        if (near.w == 0.0) {
            // (It was not foliage the ray came into the ring in: it is stopped there.)
            ray.t = coarse_from;
            return ray;
        }
        // (As the ray itself would have counted it: a broadleaf's by the share of its mass that is left, a fir's whole cubes as `fir_whole` says.)
        ray.leaves += ray.unknown * select(leaf_left(leaf_cover_of(leaf_kind(u32(near.w)))), fir_whole(globals.sun.y), is_needles(u32(near.w)));
        if (near.x == 0.0) {
            ray.leaf_from = coarse_from;
            ray.needles = f32(is_needles(u32(near.w)));
        }
    }
    if (near.x > 0.0) {
        ray.leaves += near.x;
        ray.leaf_from = near.y;
        ray.needles = near.z;
    }
    return ray;
}

// The foliage's ring as the maps of the ground read it (crowns.wgsl,
// cover.wgsl): this many rings coarser than its own, cells of 1.28 m.
const SKY_COARSER: u32 = 3u;

// How much of the sun that ray says gets there (0 to 1), but for the
// foliage it came through: that is `ray.leaves`, for `leaf_shade`.
fn sun_reaching(ray: Hit) -> f32 {
    return f32(ray.t < 0.0) * clamp(0.5 + 0.5 * ray.clear / SUN, 0.0, 1.0) * (1.0 - min(ray.covered, 1.0));
}
