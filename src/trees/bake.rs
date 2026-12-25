//! The trees baked: each tree the land can grow (its species, one of
//! `trees::VARIANTS` seeds, one of `trees::STAGES` ages) made once
//! into what is drawn of it at every distance, and kept in the world's
//! store (store.rs), which forest.rs reads from as the camera moves.
//! The land is made without its trees, but for their roots. What the
//! store lacks, or has from another version of the program, is made as
//! the game starts (`Making`).
//!
//! A tree is baked one way round. It stands any of four
//! (`trees::turned`), which its meshes are turned to by the shader and
//! its grids as they are copied.
//!
//! A tree is baked for each of its nearer levels: level `l` is what is
//! drawn where ring `l` of the land is. Of each:
//!
//! - Its wood, as tubes round the parts of its skeleton, those of a
//!   limb joined into one skin (`tubes`): each
//!   vertex the place on the part's axis, the way out from it and how
//!   thick the part is there. The shader makes the tube as thick as
//!   the part, or as a pixel's width asks, and thins a part away
//!   before it is too thin to draw (`vs_wood` in mesh.wgsl): by the
//!   distance, not by the level, so that nothing of the wood changes
//!   where a level hands over to the next. A level leaves out the
//!   parts that are gone wherever it is drawn, and gives the others
//!   as many sides as their width there asks.
//! - Its leaf cards, as the ring draws them (`Card::in_ring`).
//! - The masses of its foliage, from the level whose cells are the
//!   foliage's own: the surface of that level's cells, made simpler
//!   for each level after it, no further from it than `MASS_ERROR` of
//!   the level's cell (`Simpler`). Every level's surface is the same
//!   one, more or less of it.
//!
//! Where a plant is small on the screen (`FAR_PIXELS`) it is drawn as
//! a picture of itself on a square that faces the camera (`far`): what
//! its last level of meshes shows, and how near the eye, from
//! `FAR_VIEWS` sides, at four sizes. The levels past that one are not
//! baked.
//!
//! And for the rays, which go through the land's octrees and never
//! through a mesh: the tree as the land would write it, its wood and
//! its masses of foliage, in the cells of each ring that holds
//! foliage (`GRIDS_FROM`). The land copies it into its own chunks
//! where the tree stands (`Column::grids`, `Grids`), and works out no
//! distance to it.

mod far;
mod grids;
mod kept;
mod making;
mod masses;
mod wood;

pub use far::*;
pub use grids::*;
pub use kept::*;
pub use making::*;
use masses::*;
pub use wood::*;

use crate::gpu::mesh::Vertex;
use crate::trees::{self, Skeleton, Species};
use crate::world::rings;
use bytemuck::Pod;
use glam::Vec3;
use std::sync::Arc;

/// How many levels a tree is baked for: the rings 1 to this, the last with trees.
pub const LEVELS: usize = 8;
/// The first level with the masses of foliage, and the last with leaf cards: the ring whose cells are the foliage's.
pub const MASS_FROM: usize = 4;
/// How far a level's masses may be from the surface they are made
/// from, of the level's cell; and how many levels finer than its own
/// the cells of that surface are, no finer than the foliage's. (All
/// from the foliage's own cells at first: the lumps of a crown are so
/// many surfaces, which joining vertices never makes one, and a full
/// grown oak 2 km off was 222 triangles. In wider cells they run into
/// one another, as `trees::Foliage` blurs them.)
pub const MASS_ERROR: f32 = 0.5;
pub const MASS_FINER: usize = 1;
/// A part of the wood is drawn no thinner than this many pixels
/// (its radius), and is gone where its radius at its start is under
/// `WOOD_GONE.0` pixels, whole from `WOOD_GONE.1`. (Sent to the shader.)
///
/// (With 1.1, and 0.55 to 0.8: the bare trees of a valley 150 to 400 m
/// off in winter were trunks alone, dark stubs. With these they keep
/// their boughs, for 4.59 M triangles drawn in that view against 3.93 M,
/// and 1.59 ms in the mesh pass against 1.47 ms, at 1280 x 720.)
pub const WOOD_LEAST: f32 = 0.75;
pub const WOOD_GONE: (f32, f32) = (0.3, 0.45);
/// How far from a limb's own line the tubes drawn for it may be, in pixels where their level is nearest.
const WOOD_OFF: f32 = 0.35;

/// One rule for every plant, by how large it is on the screen (its
/// `size`): where it is under `FAR_PIXELS` high it is drawn as a
/// picture of itself that faces the camera (`far`, `vs_far` in
/// mesh.wgsl), and where it is under `GONE_PIXELS` it is not drawn. So
/// an oak is meshes to some 400 m and a fern to some 20 m, and no
/// plant has meshes baked for levels past where it becomes its picture
/// (`mesh_last`). (By the layer it grows in, with a table of levels
/// for each: a fern's picture was made as a tree's is, of a mass of
/// foliage it hardly has, and showed its stems alone.)
pub const FAR_PIXELS: f32 = 24.0;
pub const GONE_PIXELS: f32 = 4.0;

/// How large a plant is taken to be (cm), from how far it reaches from its axis and how high (`Head::far`): its height, or its reach if that is more.
pub fn size(far: [f32; 2]) -> f32 {
    far[0].max(far[1])
}

/// The last level a plant of that size is a mesh at: the one in which it becomes its picture.
pub fn mesh_last(size: f32) -> usize {
    (1..=LEVELS).find(|&l| trees::pixel_at(l) >= size / FAR_PIXELS).unwrap_or(LEVELS)
}

/// Which baked tree: its number among them all.
pub fn id(species: Species, seed: u32, stage: usize) -> usize {
    let s = Species::ALL.iter().position(|&other| other == species).unwrap();
    (s * trees::VARIANTS as usize + (seed as usize - 1)) * trees::STAGES.len() + stage
}

pub fn count() -> usize {
    Species::ALL.len() * trees::VARIANTS as usize * trees::STAGES.len()
}

/// The tree of that number: its species, seed and stage.
pub fn tree_of(id: usize) -> (Species, u32, usize) {
    let stages = trees::STAGES.len();
    (Species::ALL[id / stages / trees::VARIANTS as usize], 1 + (id / stages % trees::VARIANTS as usize) as u32, id % stages)
}

/// How wide a pixel is taken to be (cm) at the nearest a level is drawn:
/// half as wide as where the level before ends.
/// The first level is drawn from the camera on: half a centimetre, a
/// trunk an arm's length off.
fn pixel_near(l: usize) -> f32 {
    if l <= 1 { 0.5 } else { trees::pixel_at(l - 1) / 2.0 }
}

/// One tree baked: each part of it there is to keep, by its number, its head the last.
/// What is drawn of a tree at one level: the tubes of its wood, its
/// leaf cards and its masses of foliage, each vertices and indices.
#[derive(Default)]
pub struct Meshes {
    pub wood: (Vec<WoodVertex>, Vec<u32>),
    pub cards: (Vec<Vertex>, Vec<u32>),
    pub mass: (Vec<Vertex>, Vec<u32>),
}

/// A tree's meshes for the levels 1 to `last`, and the places and the
/// ways out of the vertices of the last one's masses (cm).
pub fn meshes(tree: &Arc<Skeleton>, last: usize) -> (Vec<Meshes>, (Vec<Vec3>, Vec<Vec3>)) {
    let mut far_mass: (Vec<Vec3>, Vec<Vec3>) = Default::default();
    let mut levels = Vec::with_capacity(last);
    // (The masses' surface a level is made from, the level whose cells it is of, and what is left of it.)
    let mut from: Option<(usize, Surface, Simpler)> = None;
    for l in 1..=last {
        let wood = wood_of(tree, l, false);
        let cards = if l <= MASS_FROM { cards(tree, l) } else { Default::default() };
        let mut mass = (Vec::new(), Vec::new());
        if l >= MASS_FROM {
            let s = rings::cell(l) as f32;
            let of = l.saturating_sub(MASS_FINER).max(MASS_FROM);
            if from.as_ref().is_none_or(|from| from.0 != of) {
                let surface = masses(tree, of);
                from = Some((of, Simpler::new(&surface), surface)).map(|(of, simpler, surface)| (of, surface, simpler));
            }
            let (_, surface, simpler) = from.as_mut().unwrap();
            simpler.to((MASS_ERROR * s) as f64);
            let (kept, idx) = simpler.left();
            mass.0 = kept.iter().map(|&v| {
                let n = (surface.normal[v as usize] * 127.0).round();
                Vertex { pos: (surface.pos[v as usize] / s).to_array(), normal: [n.x as i8, n.y as i8, n.z as i8, tree.leaf as i8], extra: [0; 4] }
            }).collect();
            mass.1 = idx;
            if l == last {
                far_mass = kept.iter().map(|&v| (surface.pos[v as usize], surface.normal[v as usize])).unzip();
            }
        }
        levels.push(Meshes { wood, cards, mass });
    }
    (levels, far_mass)
}

/// The meshes of a tree that is not one of those baked (a piece of a
/// cut one, falling.rs), for as far as it is a mesh: the levels 1 to
/// `mesh_last`, or only those before its masses of foliage (`near`).
/// Those are quickly made: 19 ms for the whole of an old oak, where
/// its masses made simpler take 2.4 s more (measured on the oak of
/// seed 1, stage 3).
pub fn meshes_of(tree: &Arc<Skeleton>, near: bool) -> Vec<Meshes> {
    let last = mesh_last(size(reach(tree)));
    meshes(tree, if near { last.min(MASS_FROM - 1) } else { last }).0
}

/// The levels a tree's wood and its masses of foliage are told to the
/// rays in while it moves (movers.rs): the masses in the cells the rays
/// read the land's in near the camera.
const RAYS_WOOD: usize = 2;
const RAYS_MASSES: usize = (trees::NEAR_LEAVES as u32).ilog2() as usize;

/// The triangles of a tree's wood, and those of its masses of foliage, from its foot (cm).
pub fn for_rays(tree: &Arc<Skeleton>) -> ((Vec<Vec3>, Vec<[u32; 3]>), (Vec<Vec3>, Vec<[u32; 3]>)) {
    let (verts, idx) = wood_of(tree, RAYS_WOOD, false);
    let out = |v: &WoodVertex| Vec3::from(v.pos) + Vec3::new(v.normal[0] as f32, v.normal[1] as f32, v.normal[2] as f32).normalize_or_zero() * v.radius;
    let masses = masses(tree, RAYS_MASSES);
    ((verts.iter().map(out).collect(), idx.as_chunks().0.to_vec()), (masses.pos, masses.tris))
}

/// The last level a tree is a mesh at.
pub fn last_of(tree: &Skeleton) -> usize {
    mesh_last(size(reach(tree)))
}

/// That, with its leaf cards, as it is drawn.
pub fn with_cards(meshes: Meshes, tree: &Skeleton, l: usize) -> Meshes {
    Meshes { cards: cards(tree, l), ..meshes }
}

impl Meshes {
    /// As it is kept: how many there are of each, then all of them.
    pub fn to_bytes(&self) -> Vec<u8> {
        let counts = [self.wood.0.len(), self.wood.1.len(), self.cards.0.len(), self.cards.1.len(), self.mass.0.len(), self.mass.1.len()].map(|count| count as u32);
        let parts: [&[u8]; 7] = [bytemuck::bytes_of(&counts), bytemuck::cast_slice(&self.wood.0), bytemuck::cast_slice(&self.wood.1), bytemuck::cast_slice(&self.cards.0), bytemuck::cast_slice(&self.cards.1), bytemuck::cast_slice(&self.mass.0), bytemuck::cast_slice(&self.mass.1)];
        parts.concat()
    }

    /// None if it is not as long as it says.
    pub fn from_bytes(bytes: &[u8]) -> Option<Meshes> {
        fn part<T: Pod>(rest: &mut &[u8], count: u32) -> Option<Vec<T>> {
            let (first, after) = rest.split_at_checked(count as usize * size_of::<T>())?;
            *rest = after;
            Some(bytemuck::pod_collect_to_vec(first))
        }
        let rest = &mut &bytes[..];
        let n: Vec<u32> = part(rest, 6)?;
        let meshes = Meshes { wood: (part(rest, n[0])?, part(rest, n[1])?), cards: (part(rest, n[2])?, part(rest, n[3])?), mass: (part(rest, n[4])?, part(rest, n[5])?) };
        rest.is_empty().then_some(meshes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rings::{self, CHUNK};
    use std::collections::HashMap;

    /// A tree is baked the same each time: its foliage's surface, made and made simpler twice, is the same vertices and triangles in the same order.
    #[test]
    fn a_tree_is_baked_the_same_twice() {
        let tree = Arc::new(crate::trees::grow(Species::Oak, 1, 0.3));
        let (lo, hi) = tree.foliage.bounds().unwrap();
        let once = || {
            let mut simpler = Simpler::new(&surface(&tree, 4, lo - 32.0, hi + 32.0, false));
            simpler.to(8.0);
            simpler.left()
        };
        let first = once();
        assert!(first.1.len() > 300 && first == once());
    }

    /// A fern's picture is of fronds with room between them, and not one filled lump.
    #[test]
    fn a_ferns_picture_has_fronds() {
        for (seed, stage) in [(1, 3), (2, 3), (3, 2)] {
            let kept = bake(Species::Fern, seed, stage);
            let pictures = &kept.iter().find(|(part, _)| *part == HEAD).unwrap().1[size_of::<Head>()..];
            // (The first size, from the side: how much of each picture's width is something, row by row, between the first of it and the last.)
            let (wide, mut filled, mut across) = (FAR_VIEWS.0 * FAR_TEXELS, 0, 0);
            for view in 0..FAR_VIEWS.0 {
                for row in 0..FAR_TEXELS {
                    let there: Vec<usize> = (0..FAR_TEXELS).filter(|i| pictures[(row * wide + view * FAR_TEXELS + i) * 4] != 0).collect();
                    let (Some(first), Some(last)) = (there.first(), there.last()) else { continue };
                    (filled, across) = (filled + there.len(), across + last - first + 1);
                }
            }
            let share = filled as f32 / across.max(1) as f32;
            println!("fern {seed}, stage {stage}: {filled} texels, {share:.2} of their rows");
            assert!(filled > 300 && share < 0.9, "fern {seed}, stage {stage}: {filled} texels, {share:.2} of their rows");
        }
    }

    /// A leaf card is not full in a picture: an oak's spray covers 0.22 of it as the mesh pass draws it, and no species' half of it.
    #[test]
    fn a_card_in_a_picture_is_its_spray() {
        use crate::world::terrain as t;
        let covers = |material: u8| (0..40_000).filter(|i| on_spray(material, ((i % 200) as f32 + 0.5) / 200.0, ((i / 200) as f32 + 0.5) / 200.0, 0.02)).count() as f32 / 40_000.0;
        let oak = covers(t::LEAVES);
        assert!((oak - 0.22).abs() < 0.02, "an oak's spray covers {oak:.3} of its card");
        for material in [t::BIRCH_LEAVES, t::GINKGO_LEAVES, t::MAPLE_LEAVES, t::CHERRY_LEAVES, t::NEEDLES, t::FERN_LEAVES] {
            let share = covers(material);
            println!("material {material}: {share:.3}");
            assert!(share > 0.05 && share < 0.45, "material {material}: {share:.3} of its card");
        }
    }

    /// A level's meshes come back from what is kept of them as they were, and not from a part of it.
    #[test]
    fn meshes_come_back_as_they_were() {
        let tree = Arc::new(trees::grow(Species::Oak, 1, trees::STAGES[1]));
        let meshes = meshes_of(&tree, false).swap_remove(MASS_FROM - 1);
        assert!(!meshes.wood.0.is_empty() && !meshes.mass.0.is_empty());
        let bytes = meshes.to_bytes();
        assert_eq!(Meshes::from_bytes(&bytes).unwrap().to_bytes(), bytes);
        assert!(Meshes::from_bytes(&bytes[..bytes.len() - 4]).is_none() && Meshes::from_bytes(&bytes[..10]).is_none());
    }

    /// A grid's rows come back from what is kept of them as they were: of a trunk with wood well inside it, and of foliage.
    #[test]
    fn a_grids_rows_come_back_as_they_were() {
        let tree = Arc::new(trees::grow(Species::Oak, 1, trees::STAGES[1]));
        let s = rings::cell(GRIDS_FROM) as f32;
        let (cx, cz) = (0, 0);
        let column = crate::world::land::Column::alone(GRIDS_FROM, cx, cz, &tree, true, true);
        let chunks: Vec<_> = column.chunks().map(|cy| ([cx, cy, cz], column.voxels(cy))).filter(|(_, voxels)| voxels.tree().is_some()).collect();
        let (lo, hi) = (glam::IVec3::new(0, -8, 0), glam::IVec3::new(CHUNK, (tree.height / s) as i32, CHUNK));
        let rows = rows_of(lo, hi, &chunks);
        let wide = hi - lo + 1;
        assert!(rows.lattice.len() > 10_000 && rows.stretches.iter().any(|stretch| stretch.at == SOLID) && rows.stretches.iter().any(|stretch| stretch.at != SOLID));
        assert_eq!(Rows::from_kept(&rows.kept(), (wide.y * wide.z) as usize, rows.stretches.len(), rows.lattice.len()), rows);
    }

    /// A limb has no slit: it is one skin, all of it joined by its
    /// triangles, and that skin is open round the limb's start (in the
    /// wood it grows from) and round an end too thin to be closed, and
    /// nowhere else.
    #[test]
    fn a_limb_is_one_skin_open_at_its_ends_alone() {
        for species in Species::ALL {
            let tree = trees::grow(species, 1, 1.0);
            let whole = limbs(&tree, 0.0).1.len();
            let (verts, idx) = tubes(&tree, 1);
            // (Which skin each vertex is of: those joined by a triangle are of one.)
            let mut skin: Vec<usize> = (0..verts.len()).collect();
            fn of(skin: &mut [usize], mut v: usize) -> usize {
                while skin[v] != v {
                    skin[v] = skin[skin[v]];
                    v = skin[v];
                }
                v
            }
            let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
            for t in idx.chunks(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let (p, q) = (of(&mut skin, a as usize), of(&mut skin, b as usize));
                    skin[p] = q;
                    // (Two triangles that meet go along their edge opposite ways.)
                    *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
            assert_eq!((0..verts.len()).filter(|&v| skin[v] == v).count(), whole, "{species:?}: a limb is in more pieces than one");
            for (&(a, b), _) in edges.iter().filter(|(_, n)| **n != 0) {
                assert_eq!(verts[a as usize].pos, verts[b as usize].pos, "{species:?}: a limb is open along its length");
                // (An end's ring goes on to one other ring alone.)
                let on: std::collections::HashSet<_> = idx.chunks(3).filter(|t| t.contains(&a)).flatten().map(|&v| verts[v as usize].pos.map(f32::to_bits)).collect();
                assert_eq!(on.len(), 2, "{species:?}: a limb is open between its ends");
            }
        }
    }
}
