//! What the shaders are told of a frame, and what the program tells the
//! renderer to draw it.

use super::*;
use crate::world::rings::RINGS;
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Globals {
    pub(super) view_proj: [[f32; 4]; 4],
    pub(super) sun: [f32; 4],
    pub(super) eye_in_window: [[f32; 4]; RINGS],
    pub(super) crown: [[f32; 4]; RINGS],
    pub(super) window: [[i32; 4]; RINGS],
    pub(super) forward: [f32; 4],
    pub(super) right: [f32; 4],
    pub(super) up: [f32; 4],
    pub(super) light: [f32; 4],
    pub(super) clock: [f32; 4],
    pub(super) sky: [[f32; 4]; 5],
    pub(super) wx: [[f32; 4]; crate::sky::weather::TOLD],
    pub(super) snow: [[f32; 4]; 4],
    pub(super) meter: [f32; 4],
    pub(super) rays: [i32; 4],
    pub(super) before: [[f32; 4]; 4],
    pub(super) moved: [f32; 4],
    pub(super) frames: [PieceFrame; BODIES + LYING],
    pub(super) first: [[f32; 4]; 2],
    pub(super) was: [[[f32; 4]; 4]; BODIES],
    /// How deep the eye is under water (cm), 0: it is not.
    /// (And after it where the rivers' places are counted from, from the camera.)
    pub(super) dived: [f32; 4],
}

/// How many pieces of cut trees can be on their way down at once (falling.rs): each has its pose in `Globals.frames`.
pub const BODIES: usize = 8;

/// How many of the pieces that lie have their frame told (`felled::frames`): the nearest. The look of one further off is laid from the world.
pub const LYING: usize = 128;

/// Where a piece of a cut tree is against where it grew
/// (`Globals.frames`), which its look is laid by (`terrain::framed`):
/// first those on their way down, each at its slot, then those that lie.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct PieceFrame {
    /// How it is turned about the foot of the tree it grew on: a `mat3x3` in the shaders.
    turn: [[f32; 4]; 3],
    /// Where that foot's whole cm has got to, from the eye (cm); then the number its cells tell it by, 0 for one on its way down, or none.
    at: [f32; 4],
    /// Where the foot was, in whole cm.
    foot: [i32; 4],
    /// The box a piece that lies is in, from the eye (cm); `lo`'s last is how much of one that fades is gone.
    lo: [f32; 4],
    hi: [f32; 4],
}

impl PieceFrame {
    pub fn new(eye: DVec3, foot: DVec3, pose: crate::trees::felled::Pose, number: u8, (lo, hi): (DVec3, DVec3)) -> PieceFrame {
        let (whole, turn) = (foot.floor(), glam::Mat3::from_quat(pose.rot));
        let at = (foot - eye + pose.shift.as_dvec3()).as_vec3() - turn * (foot - whole).as_vec3();
        let whole = whole.as_ivec3();
        let from_eye = |p: DVec3| (p - eye).as_vec3().extend(0.0).to_array();
        PieceFrame { turn: [turn.x_axis, turn.y_axis, turn.z_axis].map(|a| a.extend(0.0).to_array()), at: at.extend(number as f32).to_array(), foot: [whole.x, whole.y, whole.z, 0], lo: from_eye(lo), hi: from_eye(hi) }
    }
}

impl PieceFrame {
    /// With this much of it gone (`fs_loose` in mesh.wgsl).
    pub fn faded(mut self, gone: f32) -> PieceFrame {
        self.lo[3] = gone;
        self
    }

    /// What takes a place on this piece, from the eye, to where it was
    /// in the frame before, from where the eye was then; `moved`: how
    /// far the eye has come since. `then`: the same piece's frame then.
    /// As a place that stands, if it was not there or was another's.
    pub(super) fn from_before(&self, then: &PieceFrame, moved: Vec3) -> Mat4 {
        let turn = |f: &PieceFrame| glam::Mat3::from_cols_array_2d(&f.turn.map(|a| [a[0], a[1], a[2]]));
        let at = |f: &PieceFrame| Vec3::new(f.at[0], f.at[1], f.at[2]);
        if self.foot != then.foot || turn(self) == glam::Mat3::ZERO || turn(then) == glam::Mat3::ZERO {
            return Mat4::from_translation(moved);
        }
        let turned = turn(then) * turn(self).transpose();
        Mat4::from_translation(at(then)) * Mat4::from_mat3(turned) * Mat4::from_translation(-at(self))
    }
}

/// `Globals.crown` of ring `l`. A pixel is taken to widen evenly from
/// where a ring begins to where it ends (`trees::pixel_at`): by how much
/// a cm; by how much more past its end, where it goes as the next ring
/// has it, and before its beginning, as the one before; and where it
/// begins. `ends`: how far from the camera each ring ends (cm).
pub(super) fn crown(l: usize, ends: &dyn Fn(usize) -> f64) -> [f32; 4] {
    let begins = |l: usize| if l == 0 { 0.0 } else { ends(l - 1) };
    let widens = |l: usize| {
        let from = if l == 0 { 0.0 } else { crate::trees::pixel_at(l - 1) };
        (crate::trees::pixel_at(l) - from) as f64 / (ends(l) - begins(l)).max(1.0)
    };
    let own = widens(l);
    let (after, before) = (widens((l + 1).min(RINGS - 1)), if l == 0 { own } else { widens(l - 1) });
    [own, after - own, own - before, begins(l)].map(|v| v as f32)
}

/// What taa.wgsl is told (`Taa` there).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Taa {
    pub(super) now: [[f32; 4]; 4],
    pub(super) before: [[f32; 4]; 4],
    pub(super) moved: [f32; 4],
    pub(super) forward: [f32; 4],
    pub(super) right: [f32; 4],
    pub(super) up: [f32; 4],
    pub(super) moving: [[f32; 4]; BODIES],
    pub(super) sun: [f32; 4],
    pub(super) was: [[[f32; 4]; 4]; BODIES],
}

/// What the shader is told of a chunk, or of a baked tree where it stands (`VIn` and `VWood` in mesh.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    pub chunk: [f32; 4],
    pub ring: [f32; 4],
}

/// What the shaders are told of a plant, where it stands (`VPlant` in mesh.wgsl, `PlantIn` in tree_culling.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Plant {
    pub foot: [f32; 3],
    pub far: [f32; 2],
    pub square: [i32; 2],
    pub which: u32,
}

/// A chunk to draw: its ring, which chunk of the ring it is, and its mesh.
pub struct Draw {
    pub ring: usize,
    pub chunk: IVec3,
    /// Drawn behind the finer cubes that are in its place, to show through where they do not quite meet their neighbours.
    pub under: bool,
    pub mesh: ChunkMesh,
}

pub struct View {
    pub eye: DVec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    /// Toward the main light: the sun, or the moon once the sun has set.
    pub sun: Vec3,
    /// Of it: 1 if it is the moon, the sine of the sun's own height, the sun's strength at this time of year, how far into winter (0 to 1).
    pub light: [f32; 4],
    /// The night sky, as globals.wgsl's `Globals` says.
    pub sky: [[f32; 4]; 5],
    /// Seconds since the start, and the month (0 to 12).
    pub seconds: f64,
    pub month: f32,
    /// The pieces of the water's surface (water.rs).
    pub water: std::sync::Arc<Vec<crate::world::water::Piece>>,
    /// What the waves must know of the water round the eye, and the sea they are of.
    pub shores: std::sync::Arc<Vec<crate::world::shore::Map>>,
    pub sea: crate::sky::sea::Sea,
    /// The rivers.
    pub streams: std::sync::Arc<crate::world::water::Streams>,
    /// How deep the eye is under water (cm), if it is.
    pub dived: Option<f32>,
    /// How high the eye is above the lake (cm).
    pub above_lake: f32,
    /// The weather, as globals.wgsl's `Globals` says (`Weather::uniforms`).
    pub wx: [[f32; 4]; crate::sky::weather::TOLD],
    /// The snow lying (cm) at `weather::BANDS` heights above the lake.
    pub snow: [[f32; 4]; 4],
    /// The exposure follows how bright the picture is (meter.wgsl).
    pub exposure: bool,
    /// Draw the octrees themselves, not their meshes.
    pub voxels: bool,
    /// Draw what each ray toward the sun cost, not the picture.
    pub steps: bool,
    /// How many rays the sun's shadows are made of: which of `SHADOWS`.
    pub shadows: usize,
    /// Leave out the chunks hidden behind nearer ones (occlusion.rs).
    pub occlusion: bool,
    /// Each frame is drawn a part of a pixel aside and blended into the frames before (taa.wgsl).
    pub taa: bool,
    /// (The viewer) every ground is shown as this one.
    pub ground: Option<u8>,
    /// The pieces of cut trees on their way down: of each its number
    /// (`Renderer::add_loose`), the level drawn, and where it is (its
    /// `ring.w` 4 and up: which of `frames` turns it).
    pub loose: Vec<(usize, usize, Instance)>,
    /// What lies, and the stumps, drawn from what was baked of them (cut_trees.rs): the number of a mesh (`Renderer::add_loose`, of one level), and where it is.
    pub lumber: Vec<(usize, LyingThing)>,
    pub frames: [PieceFrame; BODIES + LYING],
    /// The box in which the land already shows what a hole left, from the eye (cm): `fs_loose` in mesh.wgsl.
    pub first: [[f32; 4]; 2],
    /// Round each of them: its middle from the eye (cm), and how far it reaches from it (0: none). taa.wgsl.
    pub moving: [[f32; 4]; BODIES],
    /// What moves and stops the rays.
    pub movers: Vec<Mover>,
}

/// What a frame was drawn of.
#[derive(Default, Clone, Copy)]
pub struct Drawn {
    /// What is left of cut trees that is drawn from what was baked of it (cut_trees.rs): how many things, their triangles, and the bytes of all such meshes.
    pub lumber: (usize, u64, u64),
    pub chunks: usize,
    pub triangles: usize,
    /// Chunks left out at first for being hidden behind nearer ones (occlusion.rs): those of them this frame's grid
    /// does not hide are drawn after the rest (`DepthReduce::again`), and are not in `chunks` either.
    pub hidden: usize,
    /// Baked trees drawn as meshes, and as their far pictures (with those of the squares that are partly out of view, or too far to be drawn).
    pub trees: usize,
    pub far: usize,
    /// Trees in view left out for being hidden behind nearer things (tree_culling.rs, `Chooser::encode_late`). (`trees` is
    /// of those drawn first: not the few drawn late, which the last frame hid and this one does not.)
    pub trees_hidden: usize,
}

/// The widest angle from the way the camera looks at which anything is seen: a corner of the picture. `fov_y`: how much is seen up and down, `aspect`: how many times wider than high the picture is.
pub fn widest(fov_y: f32, aspect: f32) -> f32 {
    ((fov_y * 0.5).tan() * (1.0 + aspect * aspect).sqrt()).atan()
}
