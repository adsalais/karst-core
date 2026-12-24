// Draws the chunks' meshes: for each pixel, where the surface seen in it
// is, which way it faces and what it is made of. Nothing is traced here:
// light.wgsl gives the pixel its light. (rays.wgsl comes before this
// file, for what the passes are told.)

struct Drawn {
    // xyz: from the camera (cm), w: a cell's width there (never 0: that is
    // the sky) and, after the point, the way the wood runs if it is wood
    // (its byte / AXIS_IN_PLACE: a width is a whole number, and both are
    // exact in the 24 bits there are).
    @location(0) place: vec4<f32>,
    @location(1) facing: vec4<f32>,   // xyz: the normal, w: the material, and FACING_PIECE times the piece of a cut tree it is of (`frame_of`)
};

struct VIn {
    @location(0) pos: vec3<f32>,     // cells, from the chunk's corner
    @location(1) normal: vec4<f32>,  // w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the chunk's corner from the camera (cm), w: a cell's width (cm)
    @location(3) ring: vec4<f32>,    // x: the chunk's ring, y: 1 if it stands in for the ring before, z: how many of the ring's cells wide the surface's own are
    // x: the way the wood runs (trees.rs, `axis_code`), 0 if it is not wood;
    // y: for a leaf card, which of its corners (1 to 4, in three bits), else 0; z: the card's own number.
    // A card's corner also says where the card's middle is from it: which way in x and w, and how far
    // in the bits of y over the corner's (mesh.rs, `with_cards`).
    @location(4) extra: vec4<u32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,     // from the camera (cm)
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    @location(3) @interpolate(flat) ring: vec3<f32>,   // the ring, a cell's width, 0 if all of it is drawn (`clipped`)
    @location(4) @interpolate(flat) axis: u32,
    @location(5) @interpolate(flat) card: u32,       // a leaf card's own number, or 0
    @location(6) uv: vec2<f32>,                      // across a leaf card: (0.5, 0) is the foot of its twig
    @location(7) @interpolate(flat) piece: u32,      // the piece of a cut tree it is of (`frame_of`), or 0
};

// How wide a pixel is (cm) where ring `l` ends, in the picture the trees are made for (`pixel_at` in trees.rs).
fn pixel_at(l: u32) -> f32 {
    return 2.0 * f32(1u << l) / PIXELS;
}

// How wide a pixel is taken to be (cm) `far` cm from the camera, for how
// a crown is drawn there: how many of its leaf cards, and where they
// dissolve into its mass. By how far that is of the way from the end of
// one ring to the end of the next: at each end it is what the crown was
// made for, however near or far off that ring is asked to end. (The true
// width of a pixel is that only where the rings end where the picture
// the trees are made for has them.)
//
// `ring`: the one that draws it. A ring is drawn a while longer than to
// its end, and the next one a while nearer than from it: each goes by
// the other's line there, so that both draw the same crown where one
// takes over from the other (`Globals.crown`, from gpu.rs). (The ring the
// place is in was looked for here at first, for each corner and each
// pixel of a card: a mesh pass of 2.46 to
// 2.48 ms at 1280 x 720, for 2.22 to 2.27 so.)
fn crown_pixel(ring: u32, far: f32) -> f32 {
    let line = globals.crown[ring];
    let past = far - globals.eye_in_window[ring].w;
    let end = pixel_at(ring);
    return clamp(end + line.x * past + line.y * max(past, 0.0) + line.z * max(line.w - far, 0.0), 0.25 * end, 2.0 * end);
}

// Where the mass of a crown fades in, in the ring whose cells are the
// foliage's own (`fs`): from where a pixel is this many times as wide
// as where the ring before it ends, to where it is whole. That ring has
// no mass, only leaf cards; a tree is drawn by one or the other ring as
// far as `TREE_KEPT` past where they meet, either way, and its crown
// reaches further off than its nearest point, by which it is chosen.
// (The mass faded in from 0.75 times as wide to 1.125, and was three
// quarters drawn already where the ring took a tree over: a birch 56 m
// off went at one step from its sprays alone, lit, to dark lumps with
// the sprays on them, as the camera went back a few centimetres, and
// back again some metres nearer. The camera going back 12 m through
// where the rings meet for it, at 1289 x 721, at most 15 and 14 pixels
// of it, in two runs, changed by more than 24 levels from one frame to
// the next, for 193 and 166 so.)
const MASS_IN: vec2<f32> = vec2<f32>(1.25, 1.6);

// One leaf card in how many is drawn where a pixel is that wide (`Card::fewer` in trees.rs, the same).
fn fewer_at(pixel: f32) -> f32 {
    return clamp(pixel * pixel / 8.0, 1.0, 8.0);
}

// And in ring `ring`: no further either way than what it holds (`Card::in_ring`).
fn fewer_in(ring: u32, pixel: f32) -> f32 {
    let end = pixel_at(ring);
    return clamp(fewer_at(pixel), fewer_at(RING_IN * 0.5 * end), fewer_at(RING_OUT * end));
}

var<private> lumber_turn: vec4<f32>;

// A baked tree stands any of four ways (`trees::turned`, the same):
// `turn` quarters of a turn about the upright through its foot. (A
// chunk of the land is not turned: 0.) A piece of a cut tree on its way
// down (fall.rs) is turned by its pose: `turn` 4 and up, the pose of
// `Globals.frames` 4 under it, and BODIES more for one drawn only
// inside the box `first_lo` to `first_hi`, twice that outside it (`fs_loose`).
// What is left of a cut tree and lies (lumber.rs) has LUMBER there and
// more, and its own turn beside it: `lumber_turn`, for as long as one vertex is worked out.
fn turned(p: vec3<f32>, turn: f32) -> vec3<f32> {
    if (turn == 0.0) {
        return p;
    }
    if (turn >= f32(LUMBER)) {
        return p + 2.0 * cross(lumber_turn.xyz, cross(lumber_turn.xyz, p) + lumber_turn.w * p);
    }
    if (turn >= 4.0) {
        return globals.frames[(u32(turn) - 4u) % BODIES].turn * p;
    }
    let c = cos(turn * 1.5707963);
    let s = sin(turn * 1.5707963);
    return vec3<f32>(p.x * c - p.z * s, p.y, p.x * s + p.z * c);
}

// The piece of a cut tree that a mesh turned so is, as `frame_of` takes it: 0 if it is none.
fn piece_of(turn: f32) -> u32 {
    if (turn >= f32(LUMBER)) {
        return (u32(turn) - LUMBER) % LUMBER_OUTSIDE;
    }
    return select(0u, 1u + FRAMES + (u32(max(turn, 4.0)) - 4u) % BODIES, turn >= 4.0);
}

// Of a loose mesh: 1 if only what is inside the box is drawn, 2 if only what is outside.
fn clipped(turn: f32) -> f32 {
    if (turn >= f32(LUMBER)) {
        return select(0.0, 2.0, turn >= f32(LUMBER + LUMBER_OUTSIDE));
    }
    return floor(max(turn - 4.0, 0.0) / f32(BODIES));
}

// The way a tree's wood runs (`trees::axis_code`), turned with the tree.
fn axis_turned(code: u32, turn: f32) -> u32 {
    // (Of a piece on its way down, or one that lies, it is said as it grew: its look is laid there, `as_grown`. But not of
    // one that lies and has no number: that is laid from the world, and its bark ran up and down whichever way it lay.)
    if (turn == 0.0 || code == 0u || (turn >= 4.0 && (piece_of(turn) != 0u || all(lumber_turn.xyz == vec3<f32>(0.0))))) {
        return code;
    }
    let uv = vec2<f32>(f32((code - 1u) % 16u), f32(code / 16u)) / AXIS_STEPS * 2.0 - 1.0;
    let xz = vec2<f32>(uv.x + uv.y, uv.x - uv.y) * 0.5;
    var d = turned(vec3<f32>(xz.x, max(1.0 - abs(xz.x) - abs(xz.y), 0.0), xz.y), turn);
    d = select(d, -d, d.y < 0.0) / (abs(d.x) + abs(d.y) + abs(d.z));
    let to = round((vec2<f32>(d.x + d.z, d.x - d.z) * 0.5 + 0.5) * AXIS_STEPS);
    return 1u + u32(to.x) + 16u * u32(to.y);
}

// The wood of a baked tree (bake.rs): a vertex of the tube round a
// part of its skeleton, told as the place on the part's axis, the way
// out from it, and how thick the part is there. The tube is as thick
// as the part, and no thinner than WOOD_LEAST pixels; where the part
// is under WOOD_GONE.y pixels it thins away, to nothing at
// WOOD_GONE.x: by how far it is, whatever level of the tree is
// drawn, so that the wood is the same on both sides of where one level
// hands over to the next, and a limb goes from its tip inward. (What the rings' own wood does by the cell,
// `Skeleton::sticks`: a part under three eighths of a cell left out,
// the others no thinner than three quarters of one, in steps.)
struct VWood {
    @location(0) pos: vec3<f32>,     // on the part's axis, from the tree's foot (cm)
    @location(1) normal: vec4<f32>,  // the way out from the axis; w: the material / 127
    @location(2) chunk: vec4<f32>,   // xyz: the tree's foot from the camera (cm), w: a cell's width in its level (cm)
    @location(3) ring: vec4<f32>,    // x: the level's ring, w: how the tree is turned
    @location(4) extra: vec4<u32>,   // x: the way the wood runs
    @location(5) radius: f32,        // the part's radius there (cm)
};

@vertex
fn vs_wood(v: VWood) -> VOut {
    return wood_out(v);
}

// What is left of a cut tree (`Lumber` in gpu.rs).
@vertex
fn vs_wood_lumber(v: VWood, @location(8) turn: vec4<f32>) -> VOut {
    lumber_turn = turn;
    return wood_out(v);
}

@vertex
fn vs_lumber(v: VIn, @location(8) turn: vec4<f32>) -> VOut {
    lumber_turn = turn;
    return vertex_out(v);
}

fn wood_out(v: VWood) -> VOut {
    var o: VOut;
    let on_axis = v.chunk.xyz + turned(v.pos, v.ring.w);
    let out = normalize(turned(v.normal.xyz, v.ring.w));
    let pixel = length(on_axis) * globals.up.w;
    let thick = max(v.radius, WOOD_LEAST * pixel) * smoothstep(WOOD_GONE.x, WOOD_GONE.y, v.radius / pixel);
    o.rel = on_axis + out * thick;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = out;
    o.material = select(u32(round(v.normal.w * 127.0)), u32(globals.clock.w), globals.clock.w > 0.0);
    o.ring = vec3<f32>(v.ring.x, v.chunk.w, clipped(v.ring.w));
    o.axis = axis_turned(v.extra.x, v.ring.w);
    o.piece = piece_of(v.ring.w);
    o.card = 0u;
    o.uv = vec2<f32>(0.0);
    return o;
}

// A baked plant far off (bake.rs, `far`): a picture of it on a square
// that faces the camera, the one taken from nearest the side and the
// height the camera sees it from. Its texels are those of the size
// that makes one about a pixel: nothing of it is smaller than a pixel
// to come and go. Each says what is there, of which leaf card if of
// one, which way it faces, and whether there is wood behind; and in a
// texture of its own how near the eye it is. It is drawn as that would
// be by `fs`: a card lit as a card and gone with its leaves as a card
// goes, a mass as a mass; and where the leaves are down the wood
// behind shows, or nothing. And where it was: its place is put back
// along the line of sight from the square to the surface of the mesh
// it was taken from. (Given as on the square, which goes through the
// tree's middle, its sun rays went through half its crown, and a tree
// in the sun was dark as far as it was a picture, lit nearer as a
// mesh: a wood seen from the air turned from dark to light in patches
// as one flew. Flying over one at 1 m a frame, low rings, the pixels
// in the middle of the picture with nothing like them within a pixel
// in the frame before were 22.6 a frame, 164 at most; with this 1.3,
// 15 at most. For 7 MB more on the graphics card, 29 MB of pictures
// to 36, and 0.02 ms more of mesh pass, 1920 x 1080.)
@group(1) @binding(0) var far_trees: texture_2d_array<u32>;
@group(1) @binding(1) var far_nearness: texture_2d_array<u32>;

struct VFar {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // Which tree's pictures, the one from which side and from which height, and the tree's level.
    @location(2) @interpolate(flat) which: vec4<u32>,
    // How the tree is turned, how far it reaches from its axis (cm), its bark, and the most anything of it is in front of the square or behind it (cm).
    @location(3) @interpolate(flat) stands: vec4<f32>,
};

// A plant where it stands (`Plant` in gpu.rs), told once and for all:
// nothing of it changes as the camera moves.
struct VPlant {
    @location(2) foot: vec3<f32>,    // its foot: x and z in its square, y in the world (cm)
    @location(3) wide: f32,          // how far it reaches from its axis
    @location(4) high: f32,          // and how high (cm)
    @location(5) square: vec2<i32>,  // its square, a chunk of ring SQUARE_RING wide
    @location(6) which: u32,         // which baked tree, 8 bits; its bark, 8; how it is turned, 2; the level that reaches as far as its kind is drawn, 4
};

@vertex
fn vs_far(@builtin(vertex_index) i: u32, p: VPlant) -> VFar {
    var o: VFar;
    let turn = f32(p.which >> 16u & 3u);
    // Its foot from the camera: the square's corner, by whole squares, then the place in it.
    let wide = CHUNK * f32(1u << SQUARE_RING);
    let eye = globals.eye_in_window[SQUARE_RING].xyz * f32(1u << SQUARE_RING);
    let squares = vec3<i32>(p.square.x, 0, p.square.y) - globals.window[SQUARE_RING].xyz;
    let foot = vec3<f32>(squares) * wide + (p.foot - eye);
    // How far the nearest of it is: its foot, its top, or what is level with the camera. Past where it is
    // GONE_PIXELS high it is not drawn, and over the last of the way there it sinks into the ground.
    let far = length(foot + vec3<f32>(0.0, clamp(-foot.y, 0.0, p.high), 0.0));
    let gone_at = min(max(p.wide, p.high) / (GONE_PIXELS * globals.up.w), pixel_at(p.which >> 18u) / globals.up.w);
    let size = vec2<f32>(p.wide, p.high) * (1.0 - smoothstep(GOES.x, GOES.y, far / gone_at));
    var level = 1u;
    while (level < LEVELS && far > globals.eye_in_window[level].w) {
        level += 1u;
    }
    let middle = foot + vec3<f32>(0.0, 0.5 * size.y, 0.0);
    let to_eye = -normalize(middle);
    let height = clamp(round(asin(clamp(to_eye.y, 0.0, 1.0)) / 0.5235988), 0.0, FAR_VIEWS.y - 1.0);
    let own = turned(to_eye, -turn);
    let side = (i32(round(atan2(own.z, own.x) / 6.2831853 * FAR_VIEWS.x)) + i32(FAR_VIEWS.x)) % i32(FAR_VIEWS.x);
    let half = vec2<f32>(size.x, 0.5 * size.y * cos(height * 0.5235988) + size.x * sin(height * 0.5235988));
    let right = normalize(vec3<f32>(to_eye.z, 0.0, -to_eye.x) + vec3<f32>(1e-6, 0.0, 0.0));
    let up = cross(to_eye, right);
    let at = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    o.rel = middle + right * (at.x * 2.0 - 1.0) * half.x + up * (at.y * 2.0 - 1.0) * half.y;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.uv = vec2<f32>(at.x, 1.0 - at.y);
    o.which = vec4<u32>(p.which & 255u, u32(side), u32(height), level);
    // (As `far` in bake.rs has it, for the picture's height.)
    let deep = size.x * cos(height * 0.5235988) + 0.5 * size.y * sin(height * 0.5235988);
    o.stands = vec4<f32>(turn, size.x, f32(p.which >> 8u & 255u), deep);
    return o;
}

// The way a texel faces, from its two numbers (an octahedron unfolded).
fn far_facing(told: vec2<f32>) -> vec3<f32> {
    let f = told * 2.0 - 1.0;
    var n = vec3<f32>(f, 1.0 - abs(f.x) - abs(f.y));
    let under = max(-n.z, 0.0);
    n.x += select(under, -under, n.x >= 0.0);
    n.y += select(under, -under, n.y >= 0.0);
    return normalize(n);
}

@fragment
fn fs_far(v: VFar) -> Drawn {
    let level = v.which.w;
    let cell = f32(1u << level);
    let size = u32(clamp(round(log2(length(v.rel) * globals.up.w * FAR_TEXELS / (2.0 * v.stands.y))), 0.0, FAR_MIPS - 1.0));
    let n = i32(u32(FAR_TEXELS) >> size);
    let at = clamp(vec2<i32>(v.uv * f32(n)), vec2<i32>(0), vec2<i32>(n - 1)) + vec2<i32>(v.which.yz) * n;
    let texel = textureLoad(far_trees, at, i32(v.which.x), i32(size));
    var material = texel.r;
    if (material == 0u) {
        discard;
    }
    var card = texel.g;
    var faces = turned(far_facing(vec2<f32>(f32(texel.b & 127u) / 127.0, f32(texel.a) / 255.0)), v.stands.x);
    var nearer = (f32(textureLoad(far_nearness, at, i32(v.which.x), i32(size)).r) / 255.0 * 2.0 - 1.0) * v.stands.w;
    let cover = leaf_cover_of(leaf_kind(material));
    if (is_broadleaf(material) && cover < 1.0) {
        var bare = false;
        if (card != 0u) {
            bare = fract(f32(card) * 0.754877) >= cover;
        } else {
            bare = leaf_gone(level, v.rel / cell + globals.eye_in_window[level].xyz, cover);
        }
        if (bare) {
            if ((texel.b & 128u) == 0u) {
                discard;
            }
            material = u32(v.stands.z);
            card = 0u;
            faces = normalize(vec3<f32>(-v.rel.x, 0.0, -v.rel.z));
            // (The wood behind: how near is not kept. Its trunk is on the square.)
            nearer = 0.0;
        }
    }
    let place = v.rel - normalize(v.rel) * nearer;
    if (card != 0u) {
        // (A leaf card: given as facing the sun, and its number for its colour and its dates, in another order. See `fs`.)
        let lit = faces * select(-1.0, 1.0, dot(faces, globals.sun.xyz) >= 0.0);
        return Drawn(vec4<f32>(place, cell + f32(1u + (card * 97u) % 255u) / AXIS_IN_PLACE), vec4<f32>(lit, f32(material)));
    }
    // (A mass of foliage: it faces as the leaves it stands for. See `fs`.)
    if (is_foliage(material)) {
        faces = normalize(faces + vec3<f32>(0.0, 0.6, 0.0));
    }
    return Drawn(vec4<f32>(place, cell), vec4<f32>(faces, f32(material)));
}

@vertex
fn vs(v: VIn) -> VOut {
    return vertex_out(v);
}

fn vertex_out(v: VIn) -> VOut {
    var o: VOut;
    let corner = v.extra.y & 7u;
    // (The surface's cells may be a coarser ring's, up to four times as wide: `mesh::coarser`. A leaf card is always of its own ring's.)
    // (And a baked tree's masses and leaf cards are turned as the tree is: `turned`.)
    o.rel = v.chunk.xyz + turned(v.pos, v.ring.w) * v.chunk.w * select(v.ring.z, 1.0, corner > 0u);
    if (corner > 0u) {
        // A leaf card. With distance fewer are drawn, each larger
        // (`Card::in_ring` and `Card::fewer` in trees.rs): one in
        // `fewer`, no further either way than what the card's own ring
        // holds. The card is made as large as its ring ever draws it,
        // and its corners are brought in toward its middle here; one
        // that is to be left out a little further off is drawn smaller
        // still, to nothing where it is left out.
        // (The corners, and not the pixels of the card at its largest:
        // that was 2.64 ms of mesh pass for 2.00, a tree 20 m off.)
        let told = vec2<f32>(f32(v.extra.x), f32(v.extra.w)) / 255.0 * 2.0 - 1.0;
        var way = vec3<f32>(told.x, 1.0 - abs(told.x) - abs(told.y), told.y);
        let under = max(-way.y, 0.0);
        way.x += select(under, -under, way.x >= 0.0);
        way.z += select(under, -under, way.z >= 0.0);
        way = turned(normalize(way), v.ring.w);
        let reach = (f32(v.extra.y >> 3u) + 0.5) / 32.0 * CARD_OUT;
        let middle = o.rel + way * reach;
        let ring = u32(v.ring.x);
        let most = fewer_at(RING_OUT * pixel_at(ring));
        let fewer = fewer_in(ring, crown_pixel(ring, length(middle)));
        let left = 1.0 - smoothstep(0.93, 1.0, f32(v.extra.z) * fewer / 255.0);
        o.rel = middle - way * reach * sqrt(fewer / most) * left;
    }
    // (A cube drawn behind the eight in its place, `Streamer::mark`: two of its cells further along the line of sight, so that it shows only where they leave a gap.)
    o.rel += normalize(o.rel) * v.chunk.w * 2.0 * v.ring.y;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.normal = turned(v.normal.xyz, v.ring.w);
    // (A signed byte: from 128 up the byte is below zero.)
    let signed = i32(round(v.normal.w * 127.0));
    let said = told_by(u32(select(signed, signed + 256, signed < 0)));
    o.material = select(said.x, u32(globals.clock.w), globals.clock.w > 0.0);
    o.piece = max(said.y, piece_of(v.ring.w));
    o.ring = vec3<f32>(v.ring.x, v.chunk.w, clipped(v.ring.w));
    o.axis = select(v.extra.x, 0u, corner > 0u);
    o.card = select(0u, v.extra.z, corner > 0u);
    o.uv = vec2<f32>(f32((corner - 1u) & 1u), f32((corner - 1u) >> 1u));
    // A broadleaf's spray that has fallen (`fs` leaves out the same ones,
    // by the same number): its corners are all put at one place outside
    // the view, and nothing of it is drawn. (Not the masses that have
    // gone: a mass's corners are also those of the triangles beside it,
    // wood and needles, which were drawn out across the picture.)
    if (is_broadleaf(o.material) && o.card != 0u && fract(f32(o.card) * 0.754877) >= leaf_cover_of(leaf_kind(o.material))) {
        o.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    return o;
}

// The baked trees' meshes where the graphics card cannot start an
// indirect draw at any but the first instance (`TREES_PULLED`; choose.rs,
// `Chooser::draw`): a draw's base vertex is its mesh, MESH_BITS up, over
// the vertex in it, and the shader reads the vertex, and where the tree
// stands, itself. `pulled_meshes`: of each mesh four, whether it is
// there, then of each part how many indices, the first, and the first
// vertex (`MeshInfo` in choose.wgsl); `pulled_firsts`: where each mesh's
// trees begin among the frame's.
@group(1) @binding(4) var<storage, read> pulled_vertices: array<u32>;
@group(1) @binding(5) var<storage, read> pulled_trees: array<vec4<f32>>;
@group(1) @binding(6) var<storage, read> pulled_meshes: array<vec4<u32>>;
@group(1) @binding(7) var<storage, read> pulled_firsts: array<u32>;

// Of vertex `i` of a draw of `part`, the first of its `words` numbers.
fn pulled_word(i: u32, part: u32, words: u32) -> u32 {
    return (pulled_meshes[(i >> MESH_BITS) * 4u + 1u + part].z + (i & ((1u << MESH_BITS) - 1u))) * words;
}

// Of tree `k` of the draw vertex `i` is of, the first of its two numbers (`Instance` in gpu.rs).
fn pulled_tree(i: u32, k: u32) -> u32 {
    return (pulled_firsts[i >> MESH_BITS] + k) * 2u;
}

// The bytes of a `Uint8x4`, as the vertex buffer gives them.
fn pulled_bytes(word: u32) -> vec4<u32> {
    return (vec4<u32>(word) >> vec4<u32>(0u, 8u, 16u, 24u)) & vec4<u32>(255u);
}

// A leaf card's or a mass's vertex (`Vertex` in mesh.rs: five numbers).
fn pulled_in(i: u32, k: u32, part: u32) -> VIn {
    let w = pulled_word(i, part, 5u);
    let t = pulled_tree(i, k);
    let pos = bitcast<vec3<f32>>(vec3<u32>(pulled_vertices[w], pulled_vertices[w + 1u], pulled_vertices[w + 2u]));
    return VIn(pos, unpack4x8snorm(pulled_vertices[w + 3u]), pulled_trees[t], pulled_trees[t + 1u], pulled_bytes(pulled_vertices[w + 4u]));
}

@vertex
fn vs_pulled_cards(@builtin(vertex_index) i: u32, @builtin(instance_index) k: u32) -> VOut {
    return vertex_out(pulled_in(i, k, 1u));
}

@vertex
fn vs_pulled_masses(@builtin(vertex_index) i: u32, @builtin(instance_index) k: u32) -> VOut {
    return vertex_out(pulled_in(i, k, 2u));
}

// The wood's (`WoodVertex` in bake.rs: six numbers).
@vertex
fn vs_pulled_wood(@builtin(vertex_index) i: u32, @builtin(instance_index) k: u32) -> VOut {
    let w = pulled_word(i, 0u, 6u);
    let t = pulled_tree(i, k);
    let pos = bitcast<vec3<f32>>(vec3<u32>(pulled_vertices[w], pulled_vertices[w + 1u], pulled_vertices[w + 2u]));
    return wood_out(VWood(pos, unpack4x8snorm(pulled_vertices[w + 3u]), pulled_trees[t], pulled_trees[t + 1u], pulled_bytes(pulled_vertices[w + 4u]), bitcast<f32>(pulled_vertices[w + 5u])));
}

// A mesh of places only, the far land's (`Mesh::place_only` in
// mesh.rs): a vertex is where it is and no more. Its material is the
// land's one, and the way it faces the triangle's own, from how the
// place changes across the picture: light.wgsl asks the octree for
// what it is made of and for the land's own slope.
struct VPlace {
    @location(0) pos: vec3<f32>,
    @location(2) chunk: vec4<f32>,
    @location(3) ring: vec4<f32>,
};

struct VPlaced {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) @interpolate(flat) cell: f32,
};

@vertex
fn vs_place(v: VPlace) -> VPlaced {
    var o: VPlaced;
    // (Its cells may be a coarser ring's: `mesh::coarser`.)
    o.rel = v.chunk.xyz + v.pos * v.chunk.w * v.ring.z;
    // (A cube drawn behind the eight in its place: as in `vs`.)
    o.rel += normalize(o.rel) * v.chunk.w * 2.0 * v.ring.y;
    o.clip = globals.view_proj * vec4<f32>(o.rel, 1.0);
    o.cell = v.chunk.w;
    return o;
}

@fragment
fn fs_place(v: VPlaced) -> Drawn {
    let across = cross(dpdx(v.rel), dpdy(v.rel));
    let faces = normalize(across) * -sign(dot(across, v.rel));
    return Drawn(vec4<f32>(v.rel, v.cell), vec4<f32>(faces, f32(FAR_LAND)));
}

// (The leaves and their sprays, `shoot` and `fir_spray_seen`, are in
// leaves.wgsl: the light pass draws their shadows with them.)

// How far a leaf's colour is from its spray's, of the whole range between sprays, at the most; and the pixel's width, of a card, from which that goes and where it is gone.
const LEAF_OWN: f32 = 0.3;
const LEAF_OWN_FROM: f32 = 0.02;
const LEAF_OWN_GONE: f32 = 0.05;
const FLOWER_RELIEF_FROM: f32 = 0.01;
const FLOWER_RELIEF_GONE: f32 = 0.03;

@fragment
fn fs(v: VOut) -> Drawn {
    return seen(v);
}

// A tree, or a piece of one, that is drawn apart from the land (fall.rs):
// while the land has only the chunks round a hole as the hole left them,
// a piece that came away is drawn in their box alone, and a tree that is
// becoming the land's own everywhere else.
@fragment
fn fs_loose(v: VOut) -> Drawn {
    let drawn = seen(v);
    // (A chunk's surface joins those of the chunks before it: it begins up to a cell before the chunk, and ends as much before its
    // end, by the ring. Both are drawn there: with one box for both, the sky was seen through the trunk along its upper side.)
    let lower = globals.first_lo.w;
    let within = all(v.rel >= globals.first_lo.xyz - lower) && all(v.rel < globals.first_hi.xyz);
    let well_within = all(v.rel >= globals.first_lo.xyz) && all(v.rel < globals.first_hi.xyz - lower);
    if ((v.ring.z == 1.0 && !within) || (v.ring.z == 2.0 && well_within)) {
        discard;
    }
    // (A bit of a cut tree too slight to fall fades: its pixels go one after the other, in the pattern the leaf cards go in.)
    if (v.piece > FRAMES && dither(v.clip.xy) < globals.frames[v.piece - FRAMES - 1u].lo.w) {
        discard;
    }
    return drawn;
}

fn dither(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn seen(v: VOut) -> Drawn {
    // (No hand-over between levels here: of a cube and the eight it is
    // cut into, the streamer draws the one or the others, never both.)
    let far = length(v.rel);
    // (How much of a card a pixel is across, for a fir's needles below: asked here, before anything is left out.)
    let pixel = length(fwidth(v.uv)) * 0.7;
    let pattern = dither(v.clip.xy);
    let foliage = is_foliage(v.material);
    // A broadleaf's leaves through the year: its sprays fall one at a
    // time (each at its own share of the leaves left: not by the number
    // that says which rings draw it, or a far crown would keep its leaves
    // longer than a near one), and the mass behind them goes a cube of
    // 32 cm at a time (`leaf_gone`).
    let cover = leaf_cover_of(leaf_kind(v.material));
    if (is_broadleaf(v.material) && cover < 1.0) {
        if (v.card != 0u) {
            if (fract(f32(v.card) * 0.754877) >= cover) {
                discard;
            }
        } else {
            let frame = frame_of(v.piece, v.rel, v.ring.y);
            var gone = false;
            if (frame >= 0) {
                gone = leaf_gone_at((globals.frames[frame].foot.xyz + vec3<i32>(floor(as_grown(frame, v.rel)))) >> vec3<u32>(5u), cover);
            } else {
                gone = leaf_gone(u32(v.ring.x), v.rel / v.ring.y + globals.eye_in_window[u32(v.ring.x)].xyz, cover);
            }
            if (gone) {
                discard;
            }
        }
    }
    var lit_as = normalize(v.normal);
    if (v.card != 0u) {
        // A leaf card: it dissolves before its leaves are pixel-sized
        // (they would sparkle), a larger card of a coarser ring later;
        // then only the leaves drawn on it are kept. (The card's number
        // goes where wood has its way: light.wgsl tints it by it.)
        // (As many times later as it is larger: see `vs`.)
        let pixel_there = crown_pixel(u32(v.ring.x), far);
        if (pattern < smoothstep(LEAVES_GO.x, LEAVES_GO.y, pixel_there / sqrt(fewer_in(u32(v.ring.x), pixel_there)))) {
            discard;
        }
        // (A cherry's spray that is its flowers still: by the card's own number, as the light pass colours it.)
        // The card's number for its colour and its dates (`look_of`
        // makes its green, its turn in autumn and a cherry's going to
        // leaf of it): the card's own, in another order. By its own
        // number as it is, the sprays drawn far off, which are those of
        // the lowest numbers (`Card::in_ring`), were all of one end of
        // the range: a cherry in flower was green from 20 m, its first
        // sprays to go to leaf being the only ones drawn there, and
        // every far crown was darker and turned later than a near one.
        // (97 and 255 share no factor: each number goes to another.)
        let shuffled = 1u + (v.card * 97u) % 255u;
        let in_flower = v.material == CHERRY_LEAVES && cherry_flowers(f32(shuffled) / 255.0);
        var drawn = false;
        if (is_needles(v.material)) {
            drawn = fir_spray_seen(v.uv, pixel);
        } else {
            drawn = shoot(select(leaf_kind(v.material), CHERRY_IN_FLOWER, in_flower), v.uv);
        }
        if (!drawn) {
            discard;
        }
        // A leaf is thin, and the sun lights it from either side: the
        // card is given as facing the sun, whichever of its sides does.
        // (As it was made, a spray with its back to the sun had none of
        // its light, and facing down next to none of the sky's: at the
        // end of a twig, where sprays lie every way, some were black
        // among the lit ones.)
        let facing = normalize(v.normal);
        var lit = facing * select(-1.0, 1.0, dot(facing, globals.sun.xyz) >= 0.0);
        if (in_flower && pixel < FLOWER_RELIEF_GONE) {
            // A cherry's flowers from close: their petals' relief
            // (`cherry_flower_tilt`), along the card's own two ways. It
            // goes as a pixel comes to cover a petal: from 0.01 of the
            // card to 0.03 (a flower is 0.2 of it across).
            let tilt = cherry_flower_tilt(v.uv) * (1.0 - smoothstep(FLOWER_RELIEF_FROM, FLOWER_RELIEF_GONE, pixel));
            let across = normalize(dpdx(v.rel) * dpdy(v.uv).y - dpdy(v.rel) * dpdx(v.uv).y);
            let up = normalize(dpdy(v.rel) * dpdx(v.uv).x - dpdx(v.rel) * dpdy(v.uv).x);
            lit = normalize(lit + across * tilt.x + up * tilt.y);
        }
        // Each leaf of a spray a little of its own colour: the card's
        // number, which the light pass makes its green and its turn in
        // autumn of (`look_of`), is moved by up to LEAF_OWN either way
        // for each leaf. Not where a leaf is smaller than a few pixels:
        // there the leaf a pixel falls on changes as the camera moves,
        // and the card has its one number.
        var own = f32(shuffled);
        // (Nor a cherry's while any of its sprays are in flower: the number says which are, here and to the light pass.)
        if (shoot_leaf != 0u && pixel < LEAF_OWN_GONE && !(v.material == CHERRY_LEAVES && globals.clock.y > 2.0 && globals.clock.y < CHERRY_LEAFS.y)) {
            var h = (v.card * 31u + shoot_leaf) * 0x9E3779B1u;
            h = (h ^ (h >> 15u)) * 0x85EBCA77u;
            let aside = (f32((h >> 8u) & 0xFFFFu) / 65535.0 - 0.5) * 2.0 * LEAF_OWN * (1.0 - smoothstep(LEAF_OWN_FROM, LEAF_OWN_GONE, pixel));
            own = clamp(round(own + aside * 255.0), 1.0, 255.0);
        }
        return Drawn(vec4<f32>(v.rel, v.ring.y + own / AXIS_IN_PLACE), vec4<f32>(lit, f32(v.material + FACING_PIECE * v.piece)));
    }
    if (foliage) {
        // The mass of foliage is not drawn up close, where its leaves are
        // drawn instead: it is only the room they fill. It fades in over
        // the distance at which they fade out, and is whole from there
        // on (Karst's): see `MASS_IN`.
        //
        // Only in the rings that have leaves to draw, those with cells
        // no wider than the foliage's. A coarser ring's chunk is up
        // close only while it stands in for finer ones that have not
        // come, flying faster than the land is made: with its mass
        // left out too, every crown near the camera was a bare trunk
        // and boughs over the shadow of its leaves (Karst keeps it
        // there as well). Where such a ring is in its own place the
        // mass is whole already: it begins where a pixel is 21 cm
        // (`pixel_at`), and the mass is whole from 17.
        let ring = u32(v.ring.x);
        if (v.ring.y <= FOLIAGE_CELL && pattern >= smoothstep(MASS_IN.x, MASS_IN.y, crown_pixel(ring, far) / pixel_at(max(ring, 1u) - 1u))) {
            discard;
        }
        // It faces out of the crown and up, as the leaves it stands for
        // (`Card::normal` in trees.rs, the same lean): snow and frost lie
        // on it by how much it faces up. Its light is not by the way it
        // faces: it is lit as those leaves are, which face every way
        // (`MASS_SUN` in leaves.wgsl).
        lit_as = normalize(lit_as + vec3<f32>(0.0, 0.6, 0.0));
        // (Not Karst's ragged outline, cut out of the mass in pieces
        // the size of a spray: there a gap shows the inside of the
        // crown's far side. Here back faces are not drawn, and the gaps
        // showed the sky, as holes in the crown and as a light line
        // round each lump of it, from 80 to 140 m.)
    }
    return Drawn(vec4<f32>(v.rel, v.ring.y + f32(v.axis) / AXIS_IN_PLACE), vec4<f32>(lit_as, f32(v.material + FACING_PIECE * v.piece)));
}
