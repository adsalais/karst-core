//! A chunk's surface, as the graphics card needs it to make its
//! triangles (mesher.rs: surface nets, one vertex in every cell the
//! surface passes through, joined across every cell edge it crosses,
//! then made simpler where the surface does not need them all): the
//! cells the surface passes through, from the octrees and from nothing
//! else (`cells`). And the leaf cards, which are triangles from the
//! start (`with_cards`).

use crate::world::octree::{Cell, Tree};
use crate::world::rings::CHUNK;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    /// In cells, from the chunk's corner.
    pub pos: [f32; 3],
    /// The normal, and the material in the fourth place.
    pub normal: [i8; 4],
    /// The way the wood runs there (`trees::axis_code`; 0: it is not wood), and three bytes for a leaf card's corner (`with_cards`).
    pub extra: [u8; 4],
}

#[derive(Default)]
pub struct Mesh {
    /// The leaf cards' triangles (`with_cards`): the surface's own are made on the graphics card.
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
    /// Whether any of it is a tree's foliage.
    pub leaves: bool,
    /// The cells its surface is to be made from on the graphics card (`cells`).
    pub cells: Vec<u32>,
    /// How far the surface made from `cells` may be from the whole one (`TOLERANCE`).
    pub tolerance: f32,
    /// Its surface is all the land's own ground (`terrain::LAND`), in a
    /// ring too far for trees: the light pass asks the octree which way it faces,
    /// and of the mesh only where it is. Its vertices are a place and
    /// nothing else, 12 bytes for 20, and its indices 16 bits for 32
    /// (mesher.rs, `vs_place` in mesh.wgsl). At 1920 x 1080 that is
    /// 488 MB on the graphics card for 510 from 1500 m up and 1706 for
    /// 1727 from the ground; with two rings more, tried, 556 for 601
    /// and 1854 for 1898, and a mesh pass of 1.28 to 1.29 ms for 1.36
    /// to 1.38 from 1500 m up. The triangles are the same.
    pub place_only: bool,
    /// How many times as wide as its ring's its cells are (`coarser`; 0 as 1: its own).
    pub wider: u8,
}

/// Where the surface passes in a cell, from the corner of the cell (the
/// middle of the places its edges cross the surface), and which way it faces.
pub fn vertex(cell: &Cell) -> (Vec3, Vec3) {
    let (mut sum, mut crossings, mut slope) = (Vec3::ZERO, 0.0, Vec3::ZERO);
    for c in 0..8usize {
        for axis in (0..3).filter(|axis| c >> axis & 1 == 0) {
            let (a, b) = (cell.corners[c], cell.corners[c | 1 << axis]);
            slope[axis] += b - a;
            if (a < 0.0) != (b < 0.0) {
                let mut p = Vec3::new((c & 1) as f32, (c >> 1 & 1) as f32, (c >> 2) as f32);
                p[axis] = a / (a - b);
                sum += p;
                crossings += 1.0;
            }
        }
    }
    (sum / crossings, slope.normalize_or(Vec3::Y))
}

/// How far (in cells) the simplified surface may be from the whole one.
/// The rays start further than this off the mesh (`BIAS` in rays.wgsl,
/// written from here): a mesh that dips under the octrees' surface would
/// be in its own shadow. Measured on Karst's start view, 1280 x 720, with
/// the rays starting 0.25 of a cell off: no speck at 0.1, dark specks on
/// the boulders at 0.3. (This and the next were measured on the
/// processor's mesher, which the graphics card's has replaced.)
pub const TOLERANCE: f32 = 0.1;
/// The same for every ring but the finest. A cell of those is one to two
/// pixels wide where it is seen (`trees::PIXELS`), so this is a quarter
/// to half a pixel, where a tenth of a cell was a tenth to a fifth: the
/// start view has 9.4 M triangles for 15.5 M, 505 MB on the graphics
/// card for 638, a mesh pass of 0.48 ms for 0.75, and loads in 3.45 s
/// for 3.75. Against the whole mesh, 592 pixels are more than 24 levels
/// off for 62, none of them a dark speck that could be found: the rays
/// start further off these meshes (`BIAS_COARSER` in rays.wgsl). At
/// 0.4 it is 7.7 M triangles and 1130 pixels.
pub const TOLERANCE_COARSER: f32 = 0.25;
/// From this ring out, the graphics card's meshes (mesher.rs) may be
/// `TOLERANCE_FAR` of a cell from the whole surface: a cell there is
/// seen from more than 20 m. The start view has 11.6 M triangles for 17.0 M
/// (395 MB for 514, a mesh pass of 1.00 ms for 1.40) and a wood of 100
/// trees 54.7 M for 66.6 M; 1519 pixels of the start view are more
/// than 24 levels off, none that could be told looking at the two side
/// by side. From ring 1 it is 11.5 M triangles: no fewer. The rays
/// start further off these meshes (`BIAS_FAR` in rays.wgsl).
pub const FAR_FROM: usize = 3;
pub const TOLERANCE_FAR: f32 = 1.0;
/// The same in a generated world. Its hills are a few cells wide, and
/// a whole cell of tolerance took their gullies away. Seen from
/// straight above with each ring's own cells (`coarser`), the slopes of
/// what is 130 to 180 m wide have so much of their true strength:
///
///     from 8 km up: 0.67 before, 0.89 with own cells, 0.99 with this too
///     from 16 km up: 0.46 before, 0.66 with own cells, 0.78 with this too
///
/// Over mountains, at 1280 x 720: 1.83 M triangles drawn for 0.46 M,
/// 223 MB on the graphics card for 126, a mesh pass of 0.40 ms for 0.19
/// and a light pass of 2.50 ms for 2.27.
pub const TOLERANCE_FAR_GENERATED: f32 = 0.25;

/// `TOLERANCE_FAR`, or that of a generated world if there is one.
pub fn tolerance_far() -> f32 {
    if crate::world::atlas::there().is_some() { TOLERANCE_FAR_GENERATED } else { TOLERANCE_FAR }
}

/// A direction in two bytes (the octahedron's eight faces laid flat), as mesh.wgsl reads it back.
fn towards(d: Vec3) -> [u8; 2] {
    let d = d / (d.x.abs() + d.y.abs() + d.z.abs()).max(1e-6);
    let (x, z) = if d.y >= 0.0 { (d.x, d.z) } else { ((1.0 - d.z.abs()).copysign(d.x), (1.0 - d.x.abs()).copysign(d.z)) };
    [((x * 0.5 + 0.5) * 255.0).round() as u8, ((z * 0.5 + 0.5) * 255.0).round() as u8]
}

/// A chunk's mesh with its leaf cards added (in the chunk's cells): two
/// triangles a card, drawn whichever way they are turned, for a card is
/// seen from both sides (the renderer's pipeline for them). A card's corner is told in a vertex's second spare
/// byte (1 to 4: 0 is no card) and its own number in the third.
///
/// A corner also says where the card's middle is from it, for the
/// shader draws a card smaller about its middle (mesh.wgsl): which way,
/// in the first and last spare bytes (`towards`), and how far, in the
/// five bits over the corner's number, in steps of a 32nd of
/// `trees::CARD_OUT`.
pub fn with_cards(cards: &[crate::trees::Card], cell: f32, mut mesh: Mesh) -> Mesh {
    for card in cards {
        let (first, normal) = (mesh.verts.len() as u32, (card.normal * 127.0).round());
        for corner in 0..4u8 {
            let p = card.foot + card.across * ((corner & 1) as f32 - 0.5) + card.along * (corner >> 1) as f32;
            let to_middle = card.foot + card.along * 0.5 - p;
            let (way, far) = (towards(to_middle), ((to_middle.length() * cell / crate::trees::CARD_OUT * 32.0) as u8).min(31));
            mesh.verts.push(Vertex { pos: p.to_array(), normal: [normal.x as i8, normal.y as i8, normal.z as i8, card.material as i8], extra: [way[0], 1 + corner + (far << 3), card.hash, way[1]] });
        }
        mesh.idx.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
    }
    mesh.leaves |= !cards.is_empty();
    mesh
}

/// The cells a chunk's surface is made from, for the graphics card to
/// make its triangles (mesher.rs): what `net` goes through, and for
/// each cell three numbers. The first: where it is, x, y and z in
/// seven bits each, counted from the cell before the chunk's first;
/// then whether its first corner, and the next along x, y and z, is
/// inside (bits 21 to 24), and whether it is one of the chunk's own
/// (bit 25). The second: where its vertex is in it, a byte each way,
/// and the direction of its wood. The third: the way it faces and its
/// material, as a vertex has them.
///
/// `near[0]` is the chunk, and the others the chunks before it that
/// touch it: 1 for the one before it in x, 2 in y, 4 in z, and their
/// sums. Their last cells are wanted, because a cell edge on the
/// chunk's side is shared with them.
///
/// Without `leaves`, the cells of foliage are left out: a tree's foliage
/// has nothing finer than `trees::FOLIAGE_CELL` in it, and the rings with
/// finer cells do not draw it. The ring with those cells does, as near
/// as the camera (mesh.wgsl). Their octrees hold it all the same, for
/// the rays. The second value: whether any of it is foliage.
///
/// The third value: all of it is the land's own ground, in a ring too
/// far for trees (`far`), and the mesh is to be places only
/// (`Mesh::place_only`).
///
/// The land's own ground is one material (`terrain::LAND`). The mesher
/// makes one vertex of two only where both are of one material, and
/// while the cells said rock, sand or grass every border of them kept
/// its vertices. With one material from the first ring too far for
/// trees, from 1500 m up at 1920 x 1080: 17.89 M triangles for
/// 20.79 M, 510 MB on the graphics card for 573, a mesh pass of 1.24
/// to 1.25 ms for 1.36 to 1.37. From the ground, 54.4 M for 57.3 M and
/// 2.68 to 2.69 ms for 2.74 to 2.76.
///
/// Meshes of places only were tried from nearer rings, one run each:
/// from the ring with cells of 2.56 m, 16.38 M triangles from 1500 m
/// up and 52.56 M from the ground, but 10 651 pixels from 1500 m up
/// find no cell of ground at their place, among the trees. From the
/// finest ring, 49.65 M from the ground, a mesh pass 0.09 ms shorter
/// and a light pass 0.27 ms longer than from the ring too far for
/// trees, and lines of pixels with no cell across the sand near by.
pub fn cells(near: [Option<&Tree>; 8], leaves: bool, far: bool) -> (Vec<u32>, bool, bool) {
    let last = CHUNK as usize - 1;
    let from: Vec<Taken> = (0..8)
        .filter_map(|n| {
            let before = |axis: usize| n >> axis & 1 == 1;
            near[n].map(|tree| (tree, std::array::from_fn(|axis| if before(axis) { last } else { 0 }), [last; 3], std::array::from_fn(|axis| if before(axis) { -(last as i32) } else { 1 })))
        })
        .collect();
    gather(&from, CHUNK as u32, leaves, far)
}

/// Some of a tree's cells for a mesh: those from the first of these
/// places to the second, each way, and how far each is moved to be at
/// its place in the mesh (0: the cell before the mesh's own first).
pub type Taken<'a> = (&'a Tree, [usize; 3], [usize; 3], [i32; 3]);

/// `cells`, from any cells of any trees. `last`: where the mesh's own last cells are, each way.
fn gather(from: &[Taken], last: u32, leaves: bool, far: bool) -> (Vec<u32>, bool, bool) {
    let (mut out, mut foliage, mut land) = (Vec::new(), false, far);
    for (tree, lo, hi, moved) in from {
        tree.cells(*lo, *hi, &mut |at, cell| {
            if !leaves && crate::world::terrain::foliage(cell.material) {
                return;
            }
            foliage |= crate::world::terrain::foliage(cell.material);
            let at: [u32; 3] = std::array::from_fn(|axis| (at[axis] as i32 + moved[axis]) as u32);
            let (pos, normal) = vertex(&cell);
            let (p, n8) = ((pos.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round(), (normal * 127.0).round());
            let inside = [0, 1, 2, 4].iter().enumerate().fold(0, |bits, (i, &c)| bits | ((cell.corners[c] < 0.0) as u32) << i);
            // (Its own: not one before its first. At the mesh's edge: one of those, or one of its last; the mesher leaves its vertex where it is, for the next mesh to meet it.)
            let (own, edge) = (at.iter().all(|&c| c > 0), (0..3).any(|axis| at[axis] == 0 || at[axis] == last));
            out.push(at[0] | at[1] << 7 | at[2] << 14 | inside << 21 | (own as u32) << 25 | (edge as u32) << 26);
            out.push(p.x as u32 | (p.y as u32) << 8 | (p.z as u32) << 16 | (cell.axis as u32) << 24);
            land &= cell.material == crate::world::terrain::LAND;
            out.push(bytemuck::cast([n8.x as i8, n8.y as i8, n8.z as i8, cell.material as i8]));
        });
    }
    // (The third: all of it is the far land's own ground, in few enough cells for a vertex's number to be 16 bits.)
    let land = land && out.len() / 3 < 1 << 16;
    (out, foliage, land)
}

/// How many rings coarser than its own the cells are that a ring's
/// surface is made from (`mesh`), with the ring's own normals
/// (`own_normals`): cells four times as wide as the ring's. The last
/// rings of all have no such ring and take the last (`coarser`).
///
/// It was the next ring's cells first, for the rings past the leaf
/// cards. Those held most of the triangles: of 56.2 M from the ground
/// at 1920 x 1080, 38.8 M were the surface of the five rings with
/// cells of 32 cm to 5.12 m. Made so, in the order A B B A: 34.25 M triangles for 56.19 M, 1415 MB
/// in use on the graphics card for 1908 and a mesh pass of 3.05 ms
/// for 3.83 from the ground; 18.42 M for 32.21 M, 622 MB for 926 and
/// 1.03 to 1.04 ms for 1.73 to 1.74 from 400 m up; 13.13 M for
/// 17.25 M, 391 MB for 480 and 0.96 ms for 1.22 from 1500 m up. The
/// light pass and the load are the same within what two runs differ
/// by, and so is what changes from frame to frame under a standing
/// camera (0.175 levels a pixel for 0.176 from the ground). The rays'
/// octrees are each ring's own, as before.
///
/// What it cost was what the next ring showed already, a ring
/// sooner: from 61 m, not 123 m, the masses of the crowns were
/// rounder, and thin trunks and a bare crown's thin branches were
/// thickened or left out as the next ring's are (`Skeleton::sticks`).
///
/// Then two rings coarser, and every ring: from the ground at
/// 1920 x 1080, one run each, 23.94 M triangles for 35.31 M, 1229 MB
/// on the graphics card for 1487 and a mesh pass of 2.64 ms for
/// 3.00. With that a ring hands over where the next one's cell is 1.5
/// pixels wide, not 2 (`trees::PIXELS`): what a ring shows is as
/// coarse on the screen as what the rule before showed at 3 pixels.
///
/// A ring's plants must be in the cells its surface is made from, and
/// two rings on the small ones are no longer drawn, nor, past the
/// last rings with trees, any at all. There the land is written a
/// second time for it, with its plants (`wooded`). Each ring's own
/// land, which the rays go through, has what the ring draws and no
/// more.
///
/// The rings with cells finer than the foliage's leave the masses of
/// foliage out of their meshes (`Column::draws_foliage`), and a wider
/// cell that a mass shares with the ground is the mass's, so that the
/// ground had holes round every bush and low bough, twice as wide as
/// its own cells leave. With the next ring's cells from the finest
/// ring on: from 50 m straight up, 4903 pixels with nothing drawn on
/// them for 53; from 12 m looking down at 0.9, 696 for 2; from 3 m,
/// 279 for none. So those rings take their cells from chunks written
/// without the masses (`bare`).
///
/// A column has the chunks its surface is in a cell of these further
/// out (`Column::chunks`). (Before that, with a column's range a cell
/// of its own out, no wider cell was found over a column's top chunk
/// or under its bottom one, in 17 000 to 31 000 meshes each of six
/// views: the land from the ground, from 400 m, in winter, elsewhere,
/// a wood of 400 trees and the scene of pillars and slabs.)
///
/// The far land's meshes went first. Their place is all they give
/// (`Mesh::place_only`): what the land is made of and how it slopes
/// are read from its own ring's octree, and only its outline is
/// coarser. Measured at 1920 x 1080 with 15 rings, where four rings
/// were made so: 18.30 M triangles for 20.93 M, 551 MB on the
/// graphics card for 585 and a mesh pass of 1.25 ms for 1.32 to 1.33
/// from 1500 m up; 57.25 M for 59.88 M, 1980 MB for 2014 and 3.82 ms
/// for 3.85 to 3.88 from the ground. Such a mesh is further from its
/// own ring's octree, and the light pass looks for the octree's cell
/// further from the mesh for it (`ground_under` in rays.wgsl): with
/// 15 rings, 7 pixels of a picture from 1500 m up found no cell of
/// ground, 1 from 400 m and none from the ground.
///
/// The tolerance is halved: it is in cells, and this keeps the mesh
/// as near the whole surface as before. A mesh is not made the same
/// twice, and two pictures of the same far land differed by 1.22
/// levels a pixel so (1.06 with each ring's own cells); with a whole
/// wider cell of tolerance by 1.50, for 17.94 M triangles and 547 MB.
///
/// The cells at the mesh's edge are the same in the mesh beside it,
/// and `gather` has the mesher leave their vertices where they are:
/// without that the land had holes, in bands along the levels where
/// one chunk ends and the one over it begins.
pub const COARSER: usize = 2;

/// How many rings coarser than ring `l` the cells are that its surface
/// is made from: `COARSER`, or as many as there are rings after it.
/// None in a generated world: cells four times as wide are wider than
/// its gullies, and far hills looked washed out (`TOLERANCE_FAR_GENERATED`).
/// (To be measured again when the world has trees, as most of the
/// triangles were theirs, and when it has detail finer than 41 m: the
/// nearest rings may then do with wider cells, ring by ring here.)
pub fn coarser(l: usize) -> usize {
    coarser_most().min(crate::world::rings::RINGS - 1 - l)
}

/// `COARSER`, or 0 in a generated world.
pub fn coarser_most() -> usize {
    if crate::world::atlas::there().is_some() { 0 } else { COARSER }
}

/// Whether the surface of ring `l` is made from a coarser ring's cells, not from its own.
pub fn from_wider(l: usize) -> bool {
    coarser(l) > 0
}

/// Whether the cells ring `l`'s surface is made from are those of
/// land written for it (`land::Column::new_as`), with its plants: the
/// ring they are of does not draw them all, the ferns, bushes and
/// young trees ending rings before the tall ones, and those two
/// rings before the land's last.
///
/// (Only the last two rings with trees were given such land at first.
/// The others took the ring's own, and a layer of plants was in no
/// mesh for the last two rings that drew it: at 1.5 pixels a cell and
/// 1920 x 1080 the young trees were leaf cards with nothing behind
/// them from 82 to 164 m, discs of dots seen from above, and only
/// shadows from there to 329 m; the bushes were without wood past
/// 21 m.)
pub fn wooded(l: usize) -> bool {
    !crate::trees::drawn_alike(l, l + coarser(l))
}

/// Whether the cells ring `l`'s surface is made from are to be
/// without the masses of foliage: the ring draws none (its cells are
/// finer than the foliage's), and the ring they are from holds them.
/// With them, the ground had a hole wherever a mass shared a cell
/// with it.
pub fn bare(l: usize) -> bool {
    (crate::world::rings::cell(l) as f32) < crate::trees::FOLIAGE_CELL && meshed(l) as f32 >= crate::trees::FOLIAGE_CELL
}

/// How wide the cells are that the surface of ring `l` is made from (cm): its own, or a coarser ring's.
pub fn meshed(l: usize) -> i32 {
    crate::world::rings::cell(l + coarser(l))
}

/// Gives each of `cells`, cells of the next ring (`gather`), the mean
/// of the normals of the ring's own cells in it, those of what it is
/// made of itself: `near` as `cells` takes it.
/// A cell where they cancel one another, a twig's, keeps its own.
///
/// A small thing: against the picture with each ring's own cells, the
/// one with these normals differs by 6.17 levels a pixel from 400 m
/// up and 3.33 from 1500 m, and the one with the wider cells' own by
/// 6.26 and 3.45; from the ground the two are the same (1.76 and
/// 1.81, 1.50 and 1.50, 1.03 and 1.04 on three views). Two runs of
/// one build differ by 0.6 to 2.2.
fn own_normals(cells: &mut [u32], near: [Option<&Tree>; 8], by: usize) {
    let (wide, last) = ((CHUNK as usize >> by) + 1, CHUNK as usize - 1);
    let place = |at: [u32; 3]| at[0] as usize + wide * (at[1] as usize + wide * at[2] as usize);
    let mut which = vec![0u32; wide * wide * wide];
    for (i, cell) in cells.chunks(3).enumerate() {
        which[place([cell[0] & 127, cell[0] >> 7 & 127, cell[0] >> 14 & 127])] = i as u32 + 1;
    }
    let mut sums = vec![Vec3::ZERO; cells.len() / 3];
    for (n, tree) in near.iter().enumerate() {
        let Some(tree) = tree else { continue };
        let before = |axis: usize| n >> axis & 1 == 1;
        tree.cells(std::array::from_fn(|axis| if before(axis) { last + 1 - (1 << by) } else { 0 }), [last; 3], &mut |at, cell| {
            let i = which[place(std::array::from_fn(|axis| if before(axis) { 0 } else { (at[axis] as u32 >> by) + 1 }))] as usize;
            if i > 0 && cells[i * 3 - 1] >> 24 == cell.material as u32 {
                sums[i - 1] += vertex(&cell).1;
            }
        });
    }
    for (cell, sum) in cells.chunks_mut(3).zip(&sums).filter(|(_, sum)| sum.length() > 0.2) {
        let n8 = (sum.normalize() * 127.0).round();
        cell[2] = cell[2] & 0xFF00_0000 | bytemuck::cast::<_, u32>([n8.x as i8, n8.y as i8, n8.z as i8, 0]);
    }
}

/// A chunk's mesh before the graphics card has made it: its cells, and
/// how far its surface may be from the whole one, by its ring `l`. See
/// `cells` for `near` and `leaves`. `wider`: the cells of a coarser
/// ring that are the mesh's, in the chunks of that ring they are in,
/// where the surface is made from those (`coarser`): fewer each way
/// and as much wider, with the ring's own normals.
pub fn mesh(near: [Option<&Tree>; 8], wider: Option<&[Taken]>, leaves: bool, l: usize) -> Mesh {
    let far = l >= crate::trees::woods_from();
    let tolerance = if l == 0 { TOLERANCE } else if l >= FAR_FROM { tolerance_far() } else { TOLERANCE_COARSER };
    let Some(wider) = wider else {
        let (cells, leaves, place_only) = cells(near, leaves, far);
        return Mesh { cells, leaves, tolerance, place_only, ..Default::default() };
    };
    let by = coarser(l);
    let (mut cells, leaves, place_only) = gather(wider, CHUNK as u32 >> by, leaves, far);
    // (Of a mesh of places only, no normal is read.)
    if !place_only {
        own_normals(&mut cells, near, by);
    }
    Mesh { cells, leaves, tolerance: tolerance / (1 << by) as f32, place_only, wider: 1 << by, ..Default::default() }
}
