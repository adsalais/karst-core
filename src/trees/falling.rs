//! Pieces of cut trees on their way down.
//!
//! When a hole cuts a tree through, felled.rs says which pieces of it no
//! longer hold to the ground. Each that is heavy enough is let fall:
//!
//! 1. It leaves the land, with the hole: the land is made again without
//!    it. Meanwhile its meshes are made on a thread, as a baked tree's
//!    are (`bake::meshes_of`), and what is made again is not shown before
//!    they are (`Streamer::hold`). Then they are drawn from the frame
//!    that shows the land without it, where it grew: it is never there
//!    twice, nor missing.
//! 2. It falls as one rigid body (Rapier): its parts as capsules, its
//!    foliage as weight. It comes down on the ground as it was made (not
//!    on what was dug or built), on the trunks and boughs round it, on
//!    what stands of its own tree and on the pieces lying there. Its
//!    meshes are drawn turned by the body's pose (`turned` in
//!    mesh.wgsl), at the level its distance asks for. While it falls it
//!    is in no octree: it casts no shadow and stops no ray.
//! 3. At rest, the land is told where it lies and makes it there, and
//!    its meshes go in the frame that shows it.
//!
//! What lies has no roots, and lies there because of what is under it. So
//! the pieces that lie near a hole or near what it cut away are in the
//! same world, asleep unless the hole was dug by them, and the land goes
//! on showing them: one that is moved by more than `MOVED`, since what
//! held it is gone or something struck it, leaves the land in its turn
//! and falls (`FallStage::Watched`). Most are not moved, and nothing is made
//! again for them. So a trunk goes down when the bough it lay on is cut,
//! and a tree that hung in another when that one is.
//!
//! (Karst's `fall.rs`, with its numbers. Two things went wrong there
//! that are made otherwise here. Its pieces' meshes were the chunks of
//! each ring that had the piece, drawn where those were: one that went
//! further than they did was not drawn there. And the ground it fell on
//! was a heightfield as wide as the piece was tall, and a little more,
//! about the tree: a piece that rolled down a slope out of it fell
//! through the world, and was lost. Here the ground is made again about
//! the pieces as they go.)
//!
//! Lengths in the physics are metres from the tree's foot; the world's are cm.

use crate::trees::bake;
use crate::world::edits::{Edit, Shape};
use crate::trees::felled::{self, Slight, Lain, Pose, State};
use crate::gpu::movers;
use crate::trees::cut_trees::{self, About, CutTrees};
use crate::gpu::{self, BODIES, Instance, Renderer};
use crate::world::rings;
use crate::world::stream::Streamer;
use crate::trees::{self, Skeleton, Standing};
use glam::{DVec3, Quat, Vec3};
use rapier3d::prelude::*;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

/// A piece no longer moves when it has been slower than this (m/s, and rad/s) for `STILL` seconds.
const SLOW: f32 = 0.08;
const STILL: f32 = 0.8;
/// Nor when no corner of the box it is in has gone this far (cm) in this
/// long (s): a sliver of 87 kg shivered on the edge of a stump, slow never for long, and went 10 cm in 11 s.
const STAYS: (f32, f32) = (6.0, 2.0);
/// A tree cut straight through stands on its stump: its weight is over
/// the cut, and a trunk is wide. What takes a real one over is the notch
/// cut in its side, and the wind. Here a piece that stands on its cut
/// end is drawn sideways, the way its weight hangs from the cut, by this
/// share of its weight, until it leans `LEANT` degrees (from there its
/// weight does the rest) or for `LEAN_FOR` seconds (it is held by its
/// neighbours, and stays hung in them).
const LEAN: f32 = 0.2;
const LEANT: f32 = 14.0;
const LEAN_FOR: f32 = 10.0;
/// However it rolls, it is put to rest after this long (s).
const LONGEST: f32 = 30.0;
/// How much it is slowed while it falls (linear, angular), and from
/// `DOWN_AFTER` seconds after it has come down on the ground: a crown
/// that strikes the ground breaks its boughs on it and digs them in.
/// With what slows it in the air (Karst's), the oak of seed 1 cut on a
/// slope of 25 degrees fell over its crown and tumbled 28 m down the
/// slope, and was still going after 20 s; slowed so from when its crown
/// struck, it took 5 s to come down the last 30 degrees. As it is, it
/// lies 1.9 m from where it grew, 8.1 s after it began to fall.
const DAMPED: (f32, f32) = (0.05, 0.35);
const DOWN: (f32, f32) = (1.0, 3.0);
const DOWN_AFTER: f32 = 0.7;
/// One that hangs in the trees round it is slowed as much, little by
/// little, from this long to that long after it came to touch them (s, of
/// touching): boughs rub, and leaves. By what slows it in the air alone, a
/// bough of 142 kg swung in the crown of an oak for more than 25 s, and one of 2 tons
/// until `LONGEST` had gone by: it was then left where it was in its swing, and
/// did not stay there when anything near it was next cut.
const HUNG: (f32, f32) = (2.5, 7.0);
/// How far round the pieces the ground and what stands on it are made
/// (cm, past what they reach), and how far a piece may go from the
/// middle of that before it is made again about them: half of that.
const ROUND: f32 = 800.0;
/// A piece is let through what it is found inside when it starts to
/// fall, or when the ground is made again round it, deeper than this
/// (m): the boughs of a tree that grew into another's crown, a bough
/// that hangs into a slope. Pushed out, it was thrown up, and hung in
/// the crown; a piece that lies on something is no deeper in it than
/// a few millimetres.
const INSIDE: f32 = 0.05;
/// A piece that lies is let go of by the land when a corner of the box it
/// is in has moved this far (cm). It falls from where it lay: what it
/// moved before is not seen.
const MOVED: f32 = 10.0;
/// The most pieces that lie that are watched for one hole: the nearest. The others hold as the ground does.
const WATCHED: usize = 8;
/// How long a piece too slight to fall takes to fade (s).
const FADES: f32 = 0.8;
/// The pieces' own bit of the collision groups. The others are of the
/// ground and what stands on it, one for each piece: whether it is thick
/// enough to stop that one (`around`).
const PIECES: Group = Group::GROUP_32;

enum FallStage {
    /// It lies, and the land shows it: does it move? (`MOVED`.)
    Watched,
    /// It is leaving the land.
    Leaving,
    Falling,
    /// At rest: where it lies is being worked out (on a thread), the
    /// tree it is posed so and the land it is in.
    Resting(Receiver<(Arc<Skeleton>, Arc<About>)>),
    /// The land is being made again with it lying. (For the rays: it is drawn from what was baked of it from then on, cut_trees.rs.)
    Settling,
    Done,
}

/// Where the land is to be made again for a tree, its foot at `foot`
/// (cm): what it holds of it there may be as it was. The box round it
/// and the chunks it is in, at each level. (Worked out on a thread:
/// for the oak of seed 1, 67 ms of the frame that cut it, and 69 ms of
/// the one where it came to rest, going through its 100 000 leaf cards.)
pub struct Places {
    edit: Edit,
    chunks: Vec<Vec<[i32; 3]>>,
}

pub fn places(tree: &Skeleton, foot: DVec3) -> Places {
    let (lo, hi) = felled::reach(tree);
    let middle = foot + ((lo + hi) * 0.5).as_dvec3();
    let edit = Edit { at: middle.round().as_ivec3(), size: ((hi - lo) * 0.5).max_element() + trees::CARD_OUT, shape: Shape::Block, material: None };
    Places { edit, chunks: (0..rings::RINGS).map(|l| if edit.shows(rings::cell(l)) { tree.chunks(foot, l) } else { Vec::new() }).collect() }
}

pub fn remake(st: &mut Streamer, places: &Places) {
    trees::handed();
    st.again(&places.edit, false, &|l| places.chunks.get(l).cloned().unwrap_or_default());
}

/// What the thread that makes a group's meshes sends, in this order.
enum PieceMade {
    /// Where the land is to be made again without the pieces.
    Places(Vec<Places>),
    /// The same of the pieces that fade.
    Slight(Vec<Vec<Vec<bake::Meshes>>>),
    /// Each falling piece's meshes, of the levels before its masses of foliage.
    Near(Vec<Vec<bake::Meshes>>),
    /// Its triangles, for the rays (movers.rs).
    Shapes(Vec<Vec<movers::RayMesh>>),
    /// All of them.
    All(Vec<Vec<bake::Meshes>>),
    /// What is kept of those before the masses, for when the piece lies (`bake::near_wood`).
    Kept(Vec<Vec<bake::Meshes>>),
}

struct Body {
    /// The tree it is of, that one's foot, and its number there.
    tree: Standing,
    foot: DVec3,
    piece: usize,
    /// Which of `Globals.frames` is its pose.
    slot: usize,
    /// Its first meshes are still being made: it stays till then.
    waits: bool,
    /// Its meshes, and whether they are all there, as they are kept once it lies (`PieceMade::Kept`).
    all: Vec<bake::Meshes>,
    kept: bool,
    /// Its meshes on the graphics card (`Renderer::add_loose`), and of how many levels.
    loose: Option<(usize, usize)>,
    /// The same for the rays (`Renderer::add_shape`): none till they are made.
    shapes: Option<Vec<usize>>,
    stage: FallStage,
    handle: Option<RigidBodyHandle>,
    pose: Pose,
    /// Where it lay, or grew, when the hole was dug.
    from: Pose,
    still: f32,
    /// Where it was when it last went on, and its age then (`STAYS`).
    was: (Pose, f32),
    age: f32,
    /// A piece that stands on its cut end: the level way its weight hangs to, which it is drawn over by (`LEAN`).
    lean: Option<Vec3>,
    /// When it came down on the ground (`DOWN`), by more than its sawn
    /// ends, `sawn` (the parts that grow from nothing of it).
    down: Option<f32>,
    /// For how long it has touched anything, but by its sawn ends (s): `HUNG`.
    touched: f32,
    sawn: Vec<ColliderHandle>,
    /// What it is, as it grew.
    grown: Arc<Skeleton>,
    /// How many times the land had shown the chunks round a hole first when it was cut (`Streamer::firsts`): from the next on, it is drawn in their box.
    since: u64,
}

/// Pieces too slight to fall, of one tree and lying one way: drawn from
/// meshes of their own once the land has let go of them, and faded.
struct Fading {
    foot: DVec3,
    pose: Pose,
    slot: usize,
    /// As they grew, till their meshes are asked for.
    grown: Vec<Arc<Skeleton>>,
    /// The box they are in (cm).
    lo: DVec3,
    hi: DVec3,
    loose: Vec<(usize, usize)>,
    /// As a body's.
    since: u64,
    /// The land has let go of all of them.
    let_go: bool,
    /// How long they have been fading (s).
    age: Option<f32>,
}

/// A baked tree that is becoming the land's own (`Game::click`): from
/// when the land shows the chunks round the hole in it until it has all
/// of it, it is drawn here, all but what is in their box.
struct Handing {
    /// Its foot, as the forest finds it by.
    at: (f64, f64),
    foot: DVec3,
    grown: Arc<Skeleton>,
    slot: Option<usize>,
    /// Its meshes, being made on a thread, then on the graphics card.
    made: Option<Receiver<Vec<bake::Meshes>>>,
    loose: Option<(usize, usize)>,
    since: u64,
    /// The forest draws it no more.
    given: bool,
}

/// The ground and what stands on it round the pieces: its colliders,
/// and the box it covers (cm from the foot).
struct FallGround {
    colliders: Vec<Collider>,
    lo: Vec3,
    hi: Vec3,
}

/// A piece that is to be in the world the pieces fall in.
struct Faller {
    tree: Standing,
    piece: usize,
    grown: Arc<Skeleton>,
    pose: Pose,
    /// It lies, and is not known to have lost what it lies on.
    asleep: bool,
}

/// The world the pieces fall in, set up on a thread (`physics`).
struct SetUp {
    world: PhysicsWorld,
    /// Each piece in it, its body's handle, its lean and its sawn ends: those asked for, then those found lying near.
    bodies: Vec<(Faller, RigidBodyHandle, Option<Vec3>, Vec<ColliderHandle>)>,
    ground: (Vec<ColliderHandle>, (Vec3, Vec3)),
    holds: Vec<f32>,
}

/// What a thread makes for some of a group's bodies (`PieceMade`), and whether the land made again is held for the first of it.
struct PieceMaking {
    made: Receiver<PieceMade>,
    bodies: Vec<usize>,
    held: bool,
}

/// What one hole sets falling, or may.
struct Falling {
    /// Where the world they fall in has its middle: the foot of the first one's tree.
    foot: DVec3,
    bodies: Vec<Body>,
    fading: Vec<Fading>,
    making: Vec<PieceMaking>,
    world: Option<PhysicsWorld>,
    set_up: Option<Receiver<SetUp>>,
    /// The ground in the world, its box, and the next, being made.
    ground: (Vec<ColliderHandle>, (Vec3, Vec3)),
    next_ground: Option<Receiver<FallGround>>,
    /// Of each piece, the least radius of what stands that stops it (cm, `around`).
    holds: Vec<f32>,
    /// Time not yet stepped (s).
    owed: f32,
    cut_at: Instant,
}

#[derive(Default)]
pub struct Falls {
    groups: Vec<Falling>,
    handing: Vec<Handing>,
    used: [bool; BODIES],
}

fn v(p: Vec3) -> Vector {
    Vector::new(p.x, p.y, p.z)
}

pub fn start(name: &str, job: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).spawn(job).expect("start a thread");
}

impl Falls {
    /// A change by hand has reached a baked tree, which is the land's own from now on.
    pub fn hand(&mut self, tree: &Standing, st: &mut Streamer) {
        let grown = tree.as_it_stands();
        let slot = (0..BODIES).find(|&b| !self.used[b]);
        // (Its meshes are those the forest draws, turned as it stands: made again, 20 ms, rather than read and turned.)
        let made = slot.map(|slot| {
            self.used[slot] = true;
            st.hold();
            let ((tx, rx), grown) = (channel(), grown.clone());
            start("a tree dug into", move || {
                let _ = tx.send(bake::meshes_of(&grown, true));
            });
            rx
        });
        self.handing.push(Handing { at: (tree.x, tree.z), foot: tree.foot(), grown, slot, made, loose: None, since: st.firsts().0, given: false });
    }

    /// Nothing is falling any more: a new game. (Called with the land's own `begin_again`, which forgets what held it back:
    /// meshes that came after it would have let go of a hold that was not there.)
    pub fn begin_again(&mut self, r: &mut Renderer) {
        let mut old = std::mem::take(self);
        old.groups.iter_mut().flat_map(|g| &mut g.bodies).filter_map(|b| b.shapes.take()).flatten().for_each(|k| r.free_shape(k));
        for (k, _) in old.handing.into_iter().filter_map(|h| h.loose).chain(old.groups.into_iter().flat_map(|g| g.fading.into_iter().flat_map(|f| f.loose).chain(g.bodies.into_iter().filter_map(|b| b.loose)).collect::<Vec<_>>())) {
            r.free_loose(k);
        }
    }

    /// The feet of the trees the forest is to draw no more from this frame on.
    pub fn handed(&mut self, st: &Streamer) -> Vec<(f64, f64)> {
        let whole = st.remaking() == 0;
        let given = self.handing.iter_mut().filter(|h| !h.given && (whole || (h.loose.is_some() && st.firsts().0 > h.since))).map(|h| { h.given = true; h.at }).collect();
        // (One whose meshes are still being made holds the land back until they are: `trees`.)
        self.handing.retain(|h| !h.given || h.made.is_some() || h.loose.is_some());
        given
    }

    /// Takes in the meshes of the trees that are becoming the land's, and lets go of those that have.
    fn trees(&mut self, st: &mut Streamer, r: &mut Renderer) {
        for h in &mut self.handing {
            match h.made.as_ref().map(|made| made.try_recv()) {
                Some(Ok(meshes)) => h.loose = Some((r.add_loose(&meshes), meshes.len())),
                None | Some(Err(TryRecvError::Empty)) => continue,
                Some(Err(TryRecvError::Disconnected)) => {}
            }
            h.made = None;
            st.release();
        }
        if st.remaking() > 0 {
            return;
        }
        for h in &mut self.handing {
            if let Some((k, _)) = h.loose.take() {
                r.free_loose(k);
            }
            if let Some(slot) = h.slot.take() {
                self.used[slot] = false;
            }
        }
    }

    /// A hole has been dug, before the land is made again for it.
    /// `came`: the pieces of each tree it cut that are to fall
    /// (`felled::cut`), which leave the land with it; `left`: what else
    /// the land has still, of which tree; `slight`: what is to fade; `by`: the pieces that lie by it (`felled::dig`).
    pub fn cut(&mut self, came: Vec<(Standing, Vec<usize>)>, left: Vec<(Arc<Skeleton>, DVec3)>, slight: Vec<Slight>, by: Vec<Lain>, st: &mut Streamer) {
        let mut bodies = Vec::new();
        for (tree, pieces) in came {
            let Some(record) = felled::of(&tree) else { continue };
            for piece in pieces {
                // (More at once than there are poses for: the rest lies where it grew, in the air.)
                let Some(slot) = (0..BODIES).find(|&b| !self.used[b]) else { break };
                self.used[slot] = true;
                let grown = record.pieces[piece].grown(&tree);
                felled::set(&tree, piece, State::Moving, Pose::GROWN, None);
                println!("a piece of {:.0} kg comes away from a {:?}", record.pieces[piece].mass, tree.species);
                bodies.push(Body { tree, foot: tree.foot(), piece, slot, waits: true, all: Vec::new(), kept: false, loose: None, shapes: None, stage: FallStage::Leaving, handle: None, pose: Pose::GROWN, from: Pose::GROWN, still: 0.0, was: (Pose::GROWN, 0.0), age: 0.0, lean: None, down: None, touched: 0.0, sawn: Vec::new(), grown, since: st.firsts().0 });
            }
        }
        let foot = bodies.first().map(|b| b.foot).or(by.first().map(|(tree, ..)| tree.foot())).or(left.first().map(|left| left.1)).or(slight.first().map(|s| s.foot));
        let Some(foot) = foot else { return };
        if !slight.is_empty() {
            println!("{} too slight to fall", slight.len());
        }
        let mut fading: Vec<Fading> = Vec::new();
        for s in slight {
            let (lo, hi) = felled::reach(&s.there);
            let (lo, hi) = (s.foot + (lo - trees::CARD_OUT).as_dvec3(), s.foot + (hi + trees::CARD_OUT).as_dvec3());
            if let Some(f) = fading.iter_mut().find(|f| f.foot == s.foot && f.pose == s.pose) {
                f.grown.push(s.grown);
                (f.lo, f.hi) = (f.lo.min(lo), f.hi.max(hi));
                continue;
            }
            // (More at once than there are poses for: the rest is gone when the land has let go of it.)
            let Some(slot) = (0..BODIES).find(|&b| !self.used[b]) else { break };
            self.used[slot] = true;
            fading.push(Fading { foot: s.foot, pose: s.pose, slot, grown: vec![s.grown], lo, hi, loose: Vec::new(), since: st.firsts().0, let_go: false, age: None });
        }
        let mut g = Falling { foot, bodies, fading, making: Vec::new(), world: None, set_up: None, ground: Default::default(), next_ground: None, holds: Vec::new(), owed: 0.0, cut_at: Instant::now() };
        g.make((0..g.bodies.len()).collect(), left, st);
        let fallers: Vec<Faller> = g.bodies.iter().map(|b| Faller { tree: b.tree, piece: b.piece, grown: b.grown.clone(), pose: b.pose, asleep: false }).chain(by.into_iter().map(|(tree, k, piece)| Faller { tree, piece: k, grown: piece.grown(&tree), pose: piece.pose, asleep: false })).collect();
        if !fallers.is_empty() {
            let (tx, set_up) = channel();
            start("falling pieces", move || {
                let _ = tx.send(physics(foot, fallers));
            });
            g.set_up = Some(set_up);
        }
        self.groups.push(g);
    }

    /// Moves on by `dt` seconds.
    pub fn update(&mut self, dt: f32, lumber: &mut CutTrees, st: &mut Streamer, r: &mut Renderer) {
        self.trees(st, r);
        for g in &mut self.groups {
            g.meshes(st, r);
            g.fade(dt, &mut self.used, st, r);
            if let Some(set_up) = g.set_up.as_ref().and_then(|rx| rx.try_recv().ok()) {
                g.begin(set_up);
            }
            for (i, lost) in g.step(dt) {
                let b = &mut g.bodies[i];
                if lost {
                    felled::set(&b.tree, b.piece, State::Gone, b.pose, None);
                    b.stage = FallStage::Settling;
                    continue;
                }
                // At rest: the land has it again, where it lies.
                let (tx, rx) = channel();
                let (grown, pose, foot) = (b.grown.clone(), b.pose, b.foot);
                start("a piece of a cut tree at rest", move || {
                    let lying = Arc::new(grown.posed(pose.rot, pose.shift));
                    let about = Arc::new(About::new(&grown, &lying, foot));
                    let _ = tx.send((lying, about));
                });
                println!("a piece of a {:?} came to rest after {:.1} s, {:.1} m from where it was", b.tree.species, b.age, (b.pose.shift - b.from.shift).length() / 100.0);
                b.stage = FallStage::Resting(rx);
            }
            g.watch(&mut self.used, st);
            for b in &mut g.bodies {
                match b.stage {
                    // (All of the land made again is shown at once: the piece's meshes are drawn from that frame.)
                    FallStage::Leaving if !b.waits && b.shapes.is_some() && st.remaking() == 0 => {
                        println!("it starts to fall {:.2} s after the cut", g.cut_at.elapsed().as_secs_f64());
                        b.stage = FallStage::Falling;
                        // (One that lay was kept where it lay till now: `watch`.)
                        if let (Some(world), Some(handle)) = (&mut g.world, b.handle) && !world.bodies[handle].is_dynamic() {
                            world.bodies[handle].set_body_type(RigidBodyType::Dynamic, true);
                        }
                    }
                    FallStage::Resting(ref rx) => {
                        if let Ok((lying, about)) = rx.try_recv() {
                            felled::set(&b.tree, b.piece, State::Lying, b.pose, Some(lying));
                            // (If they are not all made yet, the land shows it, and cut_trees.rs bakes it in its turn.)
                            let thing = b.kept.then(|| cut_trees::settled(&b.tree, b.piece, &std::mem::take(&mut b.all))).flatten();
                            remake(st, about.places());
                            if let Some(thing) = thing {
                                lumber.rests(thing, about, st);
                            }
                            b.stage = FallStage::Settling;
                        }
                    }
                    FallStage::Settling if st.remaking() == 0 => {
                        if let Some((k, _)) = b.loose.take() {
                            r.free_loose(k);
                        }
                        b.shapes.take().into_iter().flatten().for_each(|k| r.free_shape(k));
                        self.used[b.slot] = false;
                        b.stage = FallStage::Done;
                    }
                    _ => {}
                }
            }
        }
        self.groups.retain(|g| !g.making.is_empty() || g.set_up.is_some() || !g.fading.is_empty() || g.moves());
    }

    /// Whether nothing falls, or may.
    pub fn idle(&self) -> bool {
        self.groups.is_empty() && self.handing.is_empty()
    }

    /// What the frame draws of the pieces on their way down, the eye
    /// at `eye`, where they are and the pieces that lie (`gpu::PieceFrame`), what is round each (`gpu::View::loose`), and them for the rays.
    pub fn shown(&self, eye: DVec3, firsts: u64) -> (Vec<(usize, usize, Instance)>, [gpu::PieceFrame; BODIES + gpu::LYING], [[f32; 4]; BODIES], Vec<gpu::Mover>) {
        let mut frames = [gpu::PieceFrame::default(); BODIES + gpu::LYING];
        for (to, f) in frames[BODIES..].iter_mut().zip(felled::frames(eye, gpu::LYING)) {
            *to = gpu::PieceFrame::new(eye, f.foot, f.pose, f.number, (f.lo, f.hi));
        }
        let mut round = [[0.0; 4]; BODIES];
        let (mut shown, mut movers) = (Vec::new(), Vec::new());
        // The trees that are becoming the land's, outside the box round the hole.
        for h in self.handing.iter().filter(|h| h.given) {
            let (Some((k, levels)), Some(slot)) = (h.loose, h.slot) else { continue };
            frames[slot] = gpu::PieceFrame::new(eye, h.foot, Pose::GROWN, 0, (eye, eye));
            let level = level_at(eye, h.foot, DVec3::Y * h.grown.height as f64).min(levels);
            shown.push((k, level, instance((h.foot - eye).as_vec3(), level, slot + 2 * BODIES)));
        }
        for f in self.groups.iter().flat_map(|g| &g.fading).filter(|f| f.let_go || firsts > f.since) {
            frames[f.slot] = gpu::PieceFrame::new(eye, f.foot, f.pose, 0, (eye, eye)).faded(f.age.unwrap_or(0.0) / FADES);
            let level = level_at(eye, (f.lo + f.hi) * 0.5, DVec3::Y);
            let foot = (f.foot + f.pose.shift.as_dvec3() - eye).as_vec3();
            shown.extend(f.loose.iter().map(|&(k, levels)| (k, level.min(levels), instance(foot, level.min(levels), f.slot + if f.let_go { 0 } else { BODIES }))));
        }
        for g in &self.groups {
            // (One that has not left the land yet: inside that box, where the land no longer has it.)
            let here = |b: &&Body| match b.stage { FallStage::Leaving => firsts > b.since, FallStage::Done | FallStage::Watched => false, _ => true };
            for b in g.bodies.iter().filter(here) {
                let Some((k, levels)) = b.loose else { continue };
                frames[b.slot] = gpu::PieceFrame::new(eye, b.foot, b.pose, 0, (eye, eye));
                let at = b.foot + b.pose.shift.as_dvec3();
                // (Its level as a baked tree's, tree_culling.wgsl: by how far the nearest point of its axis is, from its foot to as high
                // as it is, turned as it is; a finer one while that is not made. Measured to its box, the oak was drawn a level
                // finer than as it stood, whose leaf cards are gone from 14 m: a bare tree fell from 30 m off.)
                let top = (b.pose.rot * Vec3::Y * b.grown.height).as_dvec3();
                let level = level_at(eye, at, top).min(levels);
                let foot = (at - eye).as_vec3();
                let (lo, hi) = felled::reach(&b.grown);
                if matches!(b.stage, FallStage::Leaving) {
                    shown.push((k, level, instance(foot, level, b.slot + BODIES)));
                    continue;
                }
                round[b.slot] = (foot + b.pose.rot * ((lo + hi) * 0.5)).extend(((hi - lo) * 0.5).length() + trees::CARD_OUT).to_array();
                shown.push((k, level, instance(foot, level, b.slot)));
                movers.extend(b.shapes.iter().flatten().map(|&k| (k, foot, b.pose.rot)));
            }
        }
        (shown, frames, round, movers)
    }
}

/// The level a tree with its foot at `at`, its top `top` from that, is drawn at (`shown`).
pub fn level_at(eye: DVec3, at: DVec3, top: DVec3) -> usize {
    let near = (eye - at - top * ((eye - at).dot(top) / top.length_squared().max(1.0)).clamp(0.0, 1.0)).length();
    (1..rings::RINGS).find(|&l| near <= rings::reach_cm(l)).unwrap_or(rings::RINGS - 1)
}

/// What is drawn with its foot there from the eye, turned by pose `slot`, and with `BODIES` more or twice that clipped (`turned` in mesh.wgsl).
fn instance(foot: Vec3, level: usize, slot: usize) -> Instance {
    Instance { chunk: foot.extend(rings::cell(level) as f32).to_array(), ring: [level as f32, 0.0, 1.0, 4.0 + slot as f32] }
}

impl Falling {
    /// Has the meshes of some of its bodies made on a thread, and the
    /// land made again without them, or without `left`, once it knows
    /// where that is. What is made again is not shown before the first meshes are there.
    fn make(&mut self, bodies: Vec<usize>, left: Vec<(Arc<Skeleton>, DVec3)>, st: &mut Streamer) {
        let slight: Vec<Vec<Arc<Skeleton>>> = self.fading.iter_mut().map(|f| std::mem::take(&mut f.grown)).filter(|grown| !grown.is_empty()).collect();
        if bodies.is_empty() && left.is_empty() && slight.is_empty() {
            return;
        }
        let grown: Vec<Arc<Skeleton>> = bodies.iter().map(|&i| self.bodies[i].grown.clone()).collect();
        let (falls, held) = (!bodies.is_empty(), !bodies.is_empty() || !slight.is_empty());
        if held {
            st.hold();
        }
        let (tx, made) = channel();
        start("a falling piece's meshes", move || {
            let _ = tx.send(PieceMade::Places(left.iter().map(|(tree, foot)| places(tree, *foot)).collect()));
            if !slight.is_empty() {
                let _ = tx.send(PieceMade::Slight(slight.iter().map(|all| all.iter().map(|tree| bake::meshes_of(tree, true)).collect()).collect()));
            }
            if falls {
                let _ = tx.send(PieceMade::Near(grown.iter().map(|tree| bake::meshes_of(tree, true)).collect()));
                let _ = tx.send(PieceMade::Shapes(grown.iter().map(movers::of_tree).collect()));
                let _ = tx.send(PieceMade::All(grown.iter().map(|tree| bake::meshes_of(tree, false)).collect()));
                let _ = tx.send(PieceMade::Kept(grown.iter().map(|tree| (1..=bake::last_of(tree).min(bake::MASS_FROM - 1)).map(|l| bake::near_wood(tree, l)).collect()).collect()));
            }
        });
        self.making.push(PieceMaking { made, bodies, held });
    }

    /// What has been made for the pieces since (`PieceMade`).
    fn meshes(&mut self, st: &mut Streamer, r: &mut Renderer) {
        let Falling { making, bodies, fading, .. } = self;
        making.retain_mut(|m| {
            let there = |m: &mut PieceMaking, bodies: &mut [Body], st: &mut Streamer| {
                m.bodies.iter().for_each(|&i| bodies[i].waits = false);
                if std::mem::take(&mut m.held) {
                    st.release();
                }
            };
            loop {
                match m.made.try_recv() {
                    Ok(PieceMade::Places(all)) => all.iter().for_each(|at| remake(st, at)),
                    Ok(PieceMade::Slight(all)) => {
                        for (f, all) in fading.iter_mut().filter(|f| f.loose.is_empty()).zip(all) {
                            f.loose = all.iter().map(|meshes| (r.add_loose(meshes), meshes.len())).collect();
                        }
                    }
                    Ok(PieceMade::Shapes(all)) => {
                        for (&i, shapes) in m.bodies.iter().zip(all) {
                            // (Nothing for one that is gone already: nobody would take it off the graphics card again.)
                            let there = !matches!(bodies[i].stage, FallStage::Done);
                            bodies[i].shapes = Some(shapes.into_iter().filter(|_| there).map(|shape| r.add_shape(shape)).collect());
                        }
                    }
                    Ok(PieceMade::Kept(near)) => {
                        for (&i, near) in m.bodies.iter().zip(near) {
                            near.into_iter().zip(&mut bodies[i].all).for_each(|(near, all)| *all = near);
                            bodies[i].kept = true;
                        }
                    }
                    Ok(PieceMade::Near(all) | PieceMade::All(all)) => {
                        for (&i, meshes) in m.bodies.iter().zip(all) {
                            // (It may be at rest already, and the land's again.)
                            if let Some((k, _)) = bodies[i].loose.take() {
                                r.free_loose(k);
                            }
                            if !matches!(bodies[i].stage, FallStage::Done) {
                                bodies[i].loose = Some((r.add_loose(&meshes), meshes.len()));
                                bodies[i].all = meshes;
                            }
                        }
                        there(m, bodies, st);
                    }
                    Err(TryRecvError::Empty) => return true,
                    // (All made, or the thread is gone: the land is not held for them any more.)
                    Err(TryRecvError::Disconnected) => {
                        there(m, bodies, st);
                        m.bodies.iter().for_each(|&i| { bodies[i].shapes.get_or_insert_default(); });
                        return false;
                    }
                }
            }
        });
    }

    /// The slight pieces fade for `dt` seconds, once the land no longer shows them.
    fn fade(&mut self, dt: f32, used: &mut [bool; BODIES], st: &Streamer, r: &mut Renderer) {
        let making = !self.making.is_empty();
        self.fading.retain_mut(|f| {
            if f.loose.is_empty() && making {
                return true;
            }
            f.let_go |= st.remaking() == 0;
            // (Or all they are in is shown already, before the rest: `Streamer::first`.)
            let (firsts, shown) = st.firsts();
            let first = firsts > f.since && shown.is_some_and(|(lo, hi, cell)| f.lo.cmpge(lo.as_dvec3()).all() && f.hi.cmple((hi - cell).as_dvec3()).all());
            if f.let_go || first || f.age.is_some() {
                f.age = Some(f.age.map_or(0.0, |age| age + dt));
            }
            let stays = f.age.is_none_or(|age| age < FADES) || !f.let_go;
            if !stays {
                f.loose.drain(..).for_each(|(k, _)| r.free_loose(k));
                used[f.slot] = false;
            }
            stays
        });
    }

    /// The world they fall in has been set up.
    fn begin(&mut self, set_up: SetUp) {
        let SetUp { mut world, bodies, ground, holds } = set_up;
        let asked = self.bodies.len();
        for (i, (f, handle, lean, sawn)) in bodies.into_iter().enumerate() {
            if i >= asked {
                self.bodies.push(Body { tree: f.tree, foot: f.tree.foot(), piece: f.piece, slot: 0, waits: false, all: Vec::new(), kept: false, loose: None, shapes: None, stage: FallStage::Watched, handle: None, pose: f.pose, from: f.pose, still: 0.0, was: (Pose::GROWN, 0.0), age: 0.0, lean: None, down: None, touched: 0.0, sawn: Vec::new(), grown: f.grown, since: 0 });
            }
            let b = &mut self.bodies[i];
            (b.handle, b.lean, b.sawn) = (Some(handle), lean, sawn);
            // (One that is still leaving the land stays where it is till then, whatever moves meanwhile.)
            if matches!(b.stage, FallStage::Leaving) {
                world.bodies[handle].set_body_type(RigidBodyType::Fixed, false);
            }
        }
        (self.world, self.set_up, self.ground, self.holds) = (Some(world), None, ground, holds);
    }

    /// Whether anything of it moves, or may yet.
    fn moves(&self) -> bool {
        self.bodies.iter().any(|b| match b.stage {
            FallStage::Done => false,
            FallStage::Watched => b.age < LONGEST && b.handle.zip(self.world.as_ref()).is_some_and(|(handle, world)| !world.bodies[handle].is_sleeping()),
            _ => true,
        })
    }

    /// Lets go of the pieces that lay and do not stay there: each is put
    /// back where it lay, and falls once the land shows it no more.
    ///
    /// Not before the hole itself is shown: the land made again without
    /// them would have the chunks round it made twice.
    fn watch(&mut self, used: &mut [bool; BODIES], st: &mut Streamer) {
        let Some(world) = self.world.as_mut().filter(|_| !st.first_waits()) else { return };
        let (mut leave, mut left) = (Vec::new(), Vec::new());
        for (i, b) in self.bodies.iter_mut().enumerate().filter(|(_, b)| matches!(b.stage, FallStage::Watched)) {
            let Some(handle) = b.handle else { continue };
            // (Something else has cut it or set it falling since.)
            if !felled::lies(&b.tree, b.piece, b.from) {
                world.remove_body(handle);
                (b.handle, b.stage) = (None, FallStage::Done);
                continue;
            }
            if apart(&b.grown, b.pose, b.from) < MOVED {
                continue;
            }
            let body = &mut world.bodies[handle];
            body.set_position(placed(b.from, (b.foot - self.foot).as_vec3()), false);
            body.set_linvel(Vector::ZERO, false);
            body.set_angvel(Vector::ZERO, false);
            body.set_body_type(RigidBodyType::Fixed, false);
            b.pose = b.from;
            // (No pose left to draw it by: it stays.)
            let Some(slot) = (0..BODIES).find(|&slot| !used[slot]) else {
                b.stage = FallStage::Done;
                continue;
            };
            used[slot] = true;
            println!("a piece of a {:?} no longer lies where it did", b.tree.species);
            let was = felled::of(&b.tree).map(|record| record.pieces[b.piece].lying(&b.tree, true));
            felled::set(&b.tree, b.piece, State::Moving, b.from, None);
            (b.slot, b.waits, b.stage, b.since, b.age) = (slot, true, FallStage::Leaving, st.firsts().0, 0.0);
            left.extend(was.map(|was| (was, b.foot)));
            leave.push(i);
        }
        self.make(leave, left, st);
    }

    /// The pieces fall for `dt` seconds: of each that has come to rest
    /// since, its number among the bodies, and whether it was lost
    /// (fallen through what it was let fall on). One at rest is fixed
    /// where it lies: what else falls lies on it.
    fn step(&mut self, dt: f32) -> Vec<(usize, bool)> {
        if !self.bodies.iter().any(|b| matches!(b.stage, FallStage::Falling)) && !self.moves_watched() {
            return Vec::new();
        }
        self.fall(dt);
        let Some(world) = &mut self.world else { return Vec::new() };
        let mut rested = Vec::new();
        for (i, b) in self.bodies.iter_mut().enumerate().filter(|(_, b)| matches!(b.stage, FallStage::Falling | FallStage::Watched)) {
            let Some(handle) = b.handle else { continue };
            let body = &mut world.bodies[handle];
            let (at, rot) = (body.position().translation, body.position().rotation);
            b.pose = Pose { rot: Quat::from_xyzw(rot.x, rot.y, rot.z, rot.w), shift: Vec3::new(at.x, at.y, at.z) * 100.0 - (b.foot - self.foot).as_vec3() };
            b.age += dt;
            if matches!(b.stage, FallStage::Watched) {
                continue;
            }
            let slow = body.linvel().length() < SLOW && body.angvel().length() < SLOW;
            b.still = if slow { b.still + dt } else { 0.0 };
            if apart(&b.grown, b.pose, b.was.0) > STAYS.0 {
                b.was = (b.pose, b.age);
            }
            let lost = at.y < -200.0;
            if lost || body.is_sleeping() || b.still > STILL || b.age - b.was.1 > STAYS.1 || b.age > LONGEST {
                body.set_body_type(RigidBodyType::Fixed, true);
                rested.push((i, lost));
            }
        }
        rested
    }

    /// Whether one that is watched is awake.
    fn moves_watched(&self) -> bool {
        self.world.is_some() && self.bodies.iter().any(|b| matches!(b.stage, FallStage::Watched)) && self.moves()
    }

    /// The pieces fall for `dt` seconds.
    fn fall(&mut self, dt: f32) {
        let Some(world) = &mut self.world else { return };
        // The ground made again round them, when one has gone far from the middle of it.
        if let Some(ground) = self.next_ground.as_ref().and_then(|rx| rx.try_recv().ok()) {
            for handle in self.ground.0.drain(..) {
                world.remove_collider(handle);
            }
            self.ground = (fit(world, ground.colliders), (ground.lo, ground.hi));
            self.next_ground = None;
        }
        let falling: Vec<Vec3> = self.bodies.iter().filter(|b| matches!(b.stage, FallStage::Falling)).filter_map(|b| b.handle).map(|handle| {
            let c = world.bodies[handle].center_of_mass();
            Vec3::new(c.x, c.y, c.z) * 100.0
        }).collect();
        let (lo, hi) = self.ground.1;
        let (middle, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        let far = falling.iter().any(|c| (c.x - middle.x).abs() > half.x * 0.5 || (c.z - middle.z).abs() > half.z * 0.5);
        if far && self.next_ground.is_none() {
            let (lo, hi) = falling.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
            let reach = self.bodies.iter().map(|b| { let (a, z) = felled::reach(&b.grown); (z - a).max_element() }).fold(0.0, f32::max);
            let (lo, hi) = (lo - reach - ROUND, hi + reach + ROUND);
            let (tx, rx) = channel();
            let (foot, holds) = (self.foot, self.holds.clone());
            let but: Vec<(Standing, usize)> = self.bodies.iter().map(|b| (b.tree, b.piece)).collect();
            start("the ground under falling pieces", move || {
                let _ = tx.send(around(foot, lo, hi, &holds, &but));
            });
            self.next_ground = Some(rx);
        }
        // (Come down on the ground: `DOWN`.)
        if let Some(&ground) = self.ground.0.first() {
            for b in self.bodies.iter_mut().filter(|b| matches!(b.stage, FallStage::Falling)) {
                let Some(handle) = b.handle else { continue };
                if let Some(at) = b.down {
                    if b.age >= at + DOWN_AFTER {
                        let body = &mut world.bodies[handle];
                        body.set_linear_damping(DOWN.0);
                        body.set_angular_damping(DOWN.1);
                    }
                    continue;
                }
                let touches = world.bodies[handle].colliders().iter().filter(|c| !b.sawn.contains(c)).any(|&c| world.contact_pairs_with(c).any(|pair| pair.has_any_active_contact()));
                if touches {
                    b.touched += dt;
                    let share = ((b.touched - HUNG.0) / (HUNG.1 - HUNG.0)).clamp(0.0, 1.0);
                    let body = &mut world.bodies[handle];
                    body.set_linear_damping(DAMPED.0 + (DOWN.0 - DAMPED.0) * share);
                    body.set_angular_damping(DAMPED.1 + (DOWN.1 - DAMPED.1) * share);
                }
                let on = world.contact_pairs_with(ground).any(|pair| pair.has_any_active_contact() && [pair.collider1, pair.collider2].iter().any(|&c| !b.sawn.contains(&c) && world.colliders.get(c).and_then(Collider::parent) == Some(handle)));
                if on {
                    b.down = Some(b.age);
                }
            }
        }
        for b in &self.bodies {
            let (Some(handle), Some(way)) = (b.handle, b.lean) else { continue };
            let body = &mut world.bodies[handle];
            body.reset_forces(false);
            let tilt = (b.pose.rot * Vec3::Y).y.clamp(-1.0, 1.0).acos().to_degrees();
            if matches!(b.stage, FallStage::Falling) && tilt < LEANT && b.age < LEAN_FOR {
                body.add_force(v(way * LEAN * body.mass() * 9.81), true);
            }
        }
        self.owed = (self.owed + dt).min(0.1);
        let step = world.integration_parameters.dt;
        while self.owed >= step {
            world.step();
            self.owed -= step;
        }
    }
}

/// Where a piece's body is, its tree's foot `off` (cm) from the middle of the world it falls in.
fn placed(pose: Pose, off: Vec3) -> rapier3d::math::Pose {
    rapier3d::math::Pose::from_parts(v((pose.shift + off) * 0.01), Rotation::from_xyzw(pose.rot.x, pose.rot.y, pose.rot.z, pose.rot.w))
}

/// The box a piece is in where it is (cm), its tree's foot `off` from the origin.
fn boxed(grown: &Skeleton, pose: Pose, off: Vec3) -> (Vec3, Vec3) {
    let (lo, hi) = felled::reach(grown);
    let (middle, half, turn) = ((lo + hi) * 0.5, (hi - lo) * 0.5, glam::Mat3::from_quat(pose.rot));
    let (middle, half) = (pose.rot * middle + pose.shift + off, turn.x_axis.abs() * half.x + turn.y_axis.abs() * half.y + turn.z_axis.abs() * half.z);
    (middle - half, middle + half)
}

/// How far the corners of the box a piece is in are from one pose of it to another, at the most (cm).
fn apart(grown: &Skeleton, a: Pose, b: Pose) -> f32 {
    let (lo, hi) = felled::reach(grown);
    [lo, hi].iter().map(|&p| (a.rot * p + a.shift).distance(b.rot * p + b.shift)).fold(0.0, f32::max)
}

/// The world the pieces fall in, and with them those that lie where they may come down (`WATCHED`).
fn physics(origin: DVec3, mut fallers: Vec<Faller>) -> SetUp {
    let off = |tree: &Standing| (tree.foot() - origin).as_vec3();
    let (lo, hi) = fallers.iter().map(|f| boxed(&f.grown, f.pose, off(&f.tree))).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
    // (As far as they are high, on every side.)
    let falls = Vec3::new(hi.y - lo.y, 100.0, hi.y - lo.y);
    let mut near: Vec<(f32, Lain)> = felled::lying_in(origin + (lo - falls).as_dvec3(), origin + (hi + falls).as_dvec3())
        .into_iter()
        .filter(|(tree, k, _)| !fallers.iter().any(|f| f.piece == *k && (f.tree.x, f.tree.z) == (tree.x, tree.z)))
        .map(|(tree, k, piece)| {
            let (a, b) = (piece.lo + off(&tree), piece.hi + off(&tree));
            ((a - hi).max(lo - b).max(Vec3::ZERO).length(), (tree, k, piece))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    fallers.extend(near.into_iter().take(WATCHED).map(|(_, (tree, piece, p))| Faller { tree, piece, grown: p.grown(&tree), pose: p.pose, asleep: true }));
    fallers.truncate(31);
    let mut world = PhysicsWorld::default();
    // The pieces: every part of some thickness a capsule (the thickest 500, in a big tree), and the foliage a weight that touches nothing.
    let mut bodies = Vec::new();
    let mut holds = Vec::new();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for (n, f) in fallers.into_iter().enumerate() {
        let piece = &f.grown;
        if !f.asleep {
            let (a, b) = boxed(piece, f.pose, off(&f.tree));
            (lo, hi) = (lo.min(a), hi.max(b));
        }
        holds.push((1.6 * felled::weight(piece).cbrt()).clamp(6.0, 40.0));
        let groups = InteractionGroups::new(PIECES, PIECES | Group::from_bits_truncate(1 << n), InteractionTestMode::And);
        let mut radii: Vec<f32> = piece.parts.iter().map(|p| p.ra).collect();
        radii.sort_by(|a, b| b.total_cmp(a));
        let least = radii.get(500).copied().unwrap_or(0.0).max(if radii.first().is_some_and(|&r| r >= 3.0) { 3.0 } else { 0.0 });
        let handle = world.bodies.insert(RigidBodyBuilder::dynamic().pose(placed(f.pose, off(&f.tree))).sleeping(f.asleep).linear_damping(DAMPED.0).angular_damping(DAMPED.1).ccd_enabled(true));
        let mut sawn = Vec::new();
        for (i, p) in piece.parts.iter().enumerate().filter(|(_, p)| p.ra >= least) {
            let Some(shape) = shape(piece, i, 0.5 * (p.ra + p.rb), Vec3::ZERO) else { continue };
            let c = world.colliders.insert_with_parent(shape.density(felled::WOOD * 1e6).friction(0.8).restitution(0.0).collision_groups(groups), handle, &mut world.bodies);
            if p.parent.is_none() {
                sawn.push(c);
            }
        }
        // (A log is all sawn ends: by them it comes down. It never had, and one of 142 kg rolled to and fro in a dip for 23 s and more.)
        if sawn.len() == world.bodies[handle].colliders().len() {
            sawn.clear();
        }
        for (middle, reach) in piece.parts.iter().filter_map(|p| p.leaves) {
            let ball = ColliderBuilder::ball((reach.x * reach.y * reach.z).cbrt() * 0.01).translation(v(middle * 0.01)).density(felled::FOLIAGE * 1e6).collision_groups(InteractionGroups::none());
            world.colliders.insert_with_parent(ball, handle, &mut world.bodies);
        }
        // (Only one that has just been cut from its stump stands on its cut.)
        let lean = if f.pose == Pose::GROWN { lean(&f.tree, piece) } else { None };
        bodies.push((f, handle, lean, sawn));
    }
    // How far anything can get before the ground is made again round it: as far as the pieces are high, and some.
    let far = (hi.y - lo.y) + ROUND;
    let but: Vec<(Standing, usize)> = bodies.iter().map(|(f, ..)| (f.tree, f.piece)).collect();
    let ground = around(origin, lo - far, hi + far, &holds, &but);
    let round = (ground.lo, ground.hi);
    let ground = fit(&mut world, ground.colliders);
    SetUp { world, bodies, ground: (ground, round), holds }
}

/// The ground and what stands on it about a tree's foot, from `lo` to `hi` (cm from it), but for the pieces `but`.
///
/// The ground is as it was made, a height every half metre or so. What
/// stands on it is the trunks and boughs of the trees round it, what is
/// left of this one and the pieces that lie there. Nothing that stands
/// breaks, yet: so that a tree of eleven tons is not left hanging in a
/// neighbour's crown by boughs as thick as a wrist (it was, in Karst,
/// the first time one was cut in a wood), only wood thick enough for
/// the weight coming down stops it, `holds` (cm, of each piece: one that
/// does not stop them all is met by those it stops, `PIECES`). A stick's strength
/// goes as the cube of its radius: the least radius that holds as the
/// cube root of the weight, 8 cm for 150 kg and 36 cm for 11 tons
/// (Karst's).
fn around(origin: DVec3, lo: Vec3, hi: Vec3, holds: &[f32], but: &[(Standing, usize)]) -> FallGround {
    let n = (((hi.x - lo.x).max(hi.z - lo.z) / 50.0) as usize).clamp(8, 240) + 1;
    let mut heights = Array2::repeat(n, n, 0.0f32);
    for iz in 0..n {
        for ix in 0..n {
            let (x, z) = (lo.x + (hi.x - lo.x) * ix as f32 / (n - 1) as f32, lo.z + (hi.z - lo.z) * iz as f32 / (n - 1) as f32);
            heights[(iz, ix)] = (crate::world::terrain::height((origin.x + x as f64).floor() as i32, (origin.z + z as f64).floor() as i32) as f64 - origin.y) as f32 * 0.01;
        }
    }
    let middle = (lo + hi) * 0.005;
    let mut colliders = vec![ColliderBuilder::heightfield(heights, Vector::new((hi.x - lo.x) * 0.01, 1.0, (hi.z - lo.z) * 0.01)).translation(Vector::new(middle.x, 0.0, middle.z)).friction(0.9).build()];
    let (x0, z0, x1, z1) = (origin.x + lo.x as f64, origin.z + lo.z as f64, origin.x + hi.x as f64, origin.z + hi.z as f64);
    let standing = trees::baked_plants(&|_| true, rings::cell(0), true, (x0 as i32, z0 as i32), (x1 as i32, z1 as i32)).into_iter().map(|plant| (felled::standing(&plant, false).unwrap_or_else(|| plant.as_it_stands()), plant.foot()));
    let lying = felled::lying_in(DVec3::new(x0, f64::MIN, z0), DVec3::new(x1, f64::MAX, z1)).into_iter().filter(|(tree, k, _)| !but.iter().any(|(t, n)| n == k && (t.x, t.z) == (tree.x, tree.z))).map(|(tree, _, piece)| (piece.lying(&tree, false), tree.foot()));
    let stops = |r: f32| Group::from_bits_truncate(holds.iter().enumerate().filter(|(_, least)| r >= **least).fold(0, |bits, (n, _)| bits | 1 << n));
    for (stands, foot) in standing.chain(lying) {
        let at = (foot - origin).as_vec3();
        for (i, p) in stands.parts.iter().enumerate().filter(|(_, p)| p.order != trees::ROOT && !stops(p.ra.max(p.rb)).is_empty()) {
            colliders.extend(shape(&stands, i, p.ra.max(p.rb), at).map(|shape| shape.friction(0.8).collision_groups(InteractionGroups::new(stops(p.ra.max(p.rb)), Group::ALL, InteractionTestMode::And)).build()));
        }
    }
    FallGround { colliders, lo, hi }
}

/// Puts the ground in the world, all but what a piece is inside of
/// (`INSIDE`): a part that stands where a piece is, is left out; a
/// piece's part in the ground goes through it, unless all of the piece
/// would (then it is pushed out: a slice of trunk lies in the slope it
/// was cut from). And two pieces whose boughs are in each other's go
/// through each other there: a tree that hung in another's crown.
fn fit(world: &mut PhysicsWorld, ground: Vec<Collider>) -> Vec<ColliderHandle> {
    let mut handles: Vec<ColliderHandle> = ground.into_iter().map(|c| world.colliders.insert(c)).collect();
    let asleep: Vec<RigidBodyHandle> = world.bodies.iter().filter(|(_, body)| body.is_sleeping()).map(|(handle, _)| handle).collect();
    world.detect_collisions(&(), &());
    // (That wakes what lies against something, and takes the bodies for known to the steps, which have not seen the new ones: `iter_mut` marks each for them again.)
    for (handle, body) in world.bodies.iter_mut() {
        if asleep.contains(&handle) {
            body.sleep();
        }
    }
    let (mut out, mut apart) = (Vec::new(), Vec::new());
    for pair in world.contact_pairs().filter(|pair| pair.has_any_active_contact()) {
        let depth = pair.manifolds().iter().flat_map(|m| m.points.iter()).map(|p| p.dist).fold(0.0, f32::min);
        let (fixed, piece) = if handles.contains(&pair.collider1) { (pair.collider1, pair.collider2) } else { (pair.collider2, pair.collider1) };
        if depth > -INSIDE {
            continue;
        }
        if !handles.contains(&fixed) {
            apart.push(if world.colliders[fixed].volume() < world.colliders[piece].volume() { fixed } else { piece });
            continue;
        }
        out.push(if world.colliders[fixed].shape().as_heightfield().is_some() { piece } else { fixed });
    }
    for handle in apart {
        let ground = world.colliders[handle].collision_groups().filter & !PIECES;
        world.colliders[handle].set_collision_groups(InteractionGroups::new(PIECES, ground, InteractionTestMode::And));
    }
    let touches = |c: &Collider| c.collision_groups() != InteractionGroups::none();
    for handle in out.iter().copied() {
        if handles.contains(&handle) {
            world.remove_collider(handle);
            handles.retain(|&h| h != handle);
            continue;
        }
        let Some(body) = world.colliders.get(handle).and_then(Collider::parent) else { continue };
        if world.bodies[body].colliders().iter().any(|c| !out.contains(c) && touches(&world.colliders[*c])) {
            world.colliders[handle].set_collision_groups(InteractionGroups::none());
        }
    }
    handles
}

/// Part `i` of a tree as something that is struck, moved by `at` (cm):
/// a stick `r` thick, or, where something was cut off it, the hull of
/// what is left (nothing if next to nothing is).
fn shape(tree: &Skeleton, i: usize, r: f32, at: Vec3) -> Option<ColliderBuilder> {
    let p = &tree.parts[i];
    if !tree.is_cut(i) {
        return Some(stick(p.a + at, p.b + at, r));
    }
    let left: Vec<Vector> = tree.left(i).0.into_iter().map(|p| v((p + at) * 0.01)).collect();
    if left.len() < 8 { None } else { ColliderBuilder::convex_hull(&left) }
}

/// A part, from `a` to `b` (cm, from the tree's foot), `r` thick: a
/// capsule, its round ends drawn in by its radius so that the two sides
/// of a cut do not start inside each other; or one shorter than it is
/// wide, a cylinder. (Such a capsule was a ball as wide as the part: a
/// slice of trunk 45 cm high and 1.76 m wide, between two cuts, was a
/// ball 1.76 m high, in the slope.)
fn stick(a: Vec3, b: Vec3, r: f32) -> ColliderBuilder {
    let length = (b - a).length();
    if length < 2.0 * r {
        let turn = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y)).to_scaled_axis();
        return ColliderBuilder::cylinder(0.005 * length.max(1.0), r * 0.01).translation(v((a + b) * 0.005)).rotation(v(turn));
    }
    let pull = r / length;
    ColliderBuilder::capsule_from_endpoints(v(a.lerp(b, pull) * 0.01), v(a.lerp(b, 1.0 - pull) * 0.01), r * 0.01)
}

/// Whether a piece stands on its cut end, and if it does, the level way
/// its weight hangs to: its thickest part that grows from nothing of it
/// is under its middle of mass, which is more above the cut than beside
/// it. (Weight right over the cut: any way will do, the tree's own.)
fn lean(tree: &Standing, piece: &Skeleton) -> Option<Vec3> {
    let (mut middle, mut mass) = (Vec3::ZERO, 0.0);
    for p in &piece.parts {
        let m = std::f32::consts::PI * (0.5 * (p.ra + p.rb)).powi(2) * (p.b - p.a).length() * felled::WOOD;
        (middle, mass) = (middle + (p.a + p.b) * 0.5 * m, mass + m);
        if let Some((at, r)) = p.leaves {
            let m = 4.0 / 3.0 * std::f32::consts::PI * r.x * r.y * r.z * felled::FOLIAGE;
            (middle, mass) = (middle + at * m, mass + m);
        }
    }
    let middle = middle / mass.max(1e-6);
    let cut = piece.parts.iter().filter(|p| p.parent.is_none()).max_by(|a, b| a.ra.total_cmp(&b.ra))?;
    let off = middle - cut.a;
    let level = Vec3::new(off.x, 0.0, off.z);
    (off.y > 0.0 && level.length() < off.y * 0.5).then(|| if level.length() > 2.0 { level.normalize() } else { Vec3::new((tree.seed as f32).cos(), 0.0, (tree.seed as f32).sin()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trees::felled::Stretch;
    use crate::trees::Species;

    /// The old oak of seed 1 as `cut`: its world, and the piece above the cut falling.
    fn cut_oak() -> Falling {
        let (x, z) = (-8400.0, 46100.0);
        let tree = Standing { species: Species::Oak, seed: 1, stage: 3, x, y: crate::world::terrain::height(x as i32, z as i32), z, turn: 0, own: true };
        let whole = tree.as_it_stands();
        let all: Vec<Stretch> = (0..whole.parts.len() as u32).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect();
        let trunk = whole.parts.iter().find(|p| p.order == 0 && p.a.y <= 100.0 && p.b.y > 100.0).unwrap();
        let high = trunk.a + (trunk.b - trunk.a) * ((100.0 - trunk.a.y) / (trunk.b.y - trunk.a.y));
        let hole = vec![(high, Edit { at: high.as_ivec3(), size: trunk.ra * 1.5, shape: Shape::Ball, material: None })];
        let (_, loose) = felled::holding(&whole, &felled::wood_left(&whole, &all, &hole), &hole);
        let piece = Arc::new(whole.of(&loose[0].iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &[(high, trunk.ra * 1.5)], true));
        let mut set_up = physics(tree.foot(), vec![Faller { tree, piece: 0, grown: piece.clone(), pose: Pose::GROWN, asleep: false }]);
        // (Those another test has lying about.)
        set_up.bodies.truncate(1);
        let body = Body { tree, foot: tree.foot(), since: 0, piece: 0, slot: 0, waits: false, all: Vec::new(), kept: false, loose: None, shapes: None, stage: FallStage::Falling, handle: None, pose: Pose::GROWN, from: Pose::GROWN, still: 0.0, was: (Pose::GROWN, 0.0), age: 0.0, lean: None, down: None, touched: 0.0, sawn: Vec::new(), grown: piece };
        let mut g = Falling { foot: tree.foot(), bodies: vec![body], fading: Vec::new(), making: Vec::new(), world: None, set_up: None, ground: Default::default(), next_ground: None, holds: Vec::new(), owed: 0.0, cut_at: Instant::now() };
        g.begin(set_up);
        g
    }

    /// The world these pieces fall in, each of a tree at a pose, asleep or not, as `cut` and `begin` make it. (Without what another test has lying about.)
    fn falling(pieces: Vec<(Standing, Arc<Skeleton>, Pose, bool)>) -> Falling {
        let foot = pieces[0].0.foot();
        let bodies: Vec<Body> = pieces.iter().map(|(tree, grown, pose, asleep)| Body { tree: *tree, foot: tree.foot(), since: 0, piece: 0, slot: 0, waits: false, all: Vec::new(), kept: false, loose: None, shapes: None, stage: if *asleep { FallStage::Watched } else { FallStage::Falling }, handle: None, pose: *pose, from: *pose, still: 0.0, was: (Pose::GROWN, 0.0), age: 0.0, lean: None, down: None, touched: 0.0, sawn: Vec::new(), grown: grown.clone() }).collect();
        let n = bodies.len();
        let mut set_up = physics(foot, pieces.into_iter().map(|(tree, grown, pose, asleep)| Faller { tree, piece: 0, grown, pose, asleep }).collect());
        set_up.bodies.truncate(n);
        let mut g = Falling { foot, bodies, fading: Vec::new(), making: Vec::new(), world: None, set_up: None, ground: Default::default(), next_ground: None, holds: Vec::new(), owed: 0.0, cut_at: Instant::now() };
        g.begin(set_up);
        g
    }

    fn moved(b: &Body) -> f32 {
        apart(&b.grown, b.pose, b.from)
    }

    /// Steps it for `seconds`.
    fn step(g: &mut Falling, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            while g.next_ground.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
                g.fall(0.0);
            }
            for (i, _) in g.step(1.0 / 60.0) {
                g.bodies[i].stage = FallStage::Done;
            }
        }
    }

    /// A tree that hangs in another falls when that one is cut; and
    /// stays as it is, not moved at all, while nothing near it is.
    #[test]
    fn a_tree_that_hangs_in_another_falls_with_it() {
        let oak = cut_oak();
        let (tree, holds) = (oak.bodies[0].tree, oak.bodies[0].grown.clone());
        // (A pine 5 m beside it, let fall toward it from a lean of 15 degrees.)
        let (x, z) = (tree.x + 500.0, tree.z);
        let pine = Standing { species: Species::Pine, seed: 3, stage: 3, x, y: crate::world::terrain::height(x as i32, z as i32), z, turn: 0, own: true };
        let whole = pine.as_it_stands();
        let all: Vec<(u32, f32, f32)> = (0..whole.parts.len() as u32).filter(|&i| whole.parts[i as usize].order != trees::ROOT).map(|i| (i, 0.0, 1.0)).collect();
        let leaning = Arc::new(whole.of(&all, &[], true));
        let lean = Pose { rot: Quat::from_rotation_z(15f32.to_radians()), shift: Vec3::Y * 40.0 };
        let mut g = falling(vec![(pine, leaning.clone(), lean, false), (tree, holds.clone(), Pose::GROWN, false)]);
        let fixed = g.bodies[1].handle.unwrap();
        g.world.as_mut().unwrap().bodies[fixed].set_body_type(RigidBodyType::Fixed, true);
        g.bodies[1].stage = FallStage::Done;
        step(&mut g, 31.0);
        let hung = g.bodies[0].pose;
        let tilt = |pose: Pose| (pose.rot * Vec3::Y).y.clamp(-1.0, 1.0).acos().to_degrees();
        println!("the pine hangs at {:.0} degrees after {:.1} s", tilt(hung), g.bodies[0].age);
        assert!(tilt(hung) < 60.0, "it did not hang in the oak: {:.0} degrees", tilt(hung));
        // The oak still there: the pine, asleep, stays.
        let mut g = falling(vec![(pine, leaning.clone(), hung, true), (tree, holds.clone(), Pose::GROWN, false)]);
        let fixed = g.bodies[1].handle.unwrap();
        g.world.as_mut().unwrap().bodies[fixed].set_body_type(RigidBodyType::Fixed, false);
        step(&mut g, 3.0);
        println!("with the oak there it moves by {:.1} cm", moved(&g.bodies[0]));
        assert!(moved(&g.bodies[0]) < MOVED);
        // The oak cut: the pine goes too.
        let mut g = falling(vec![(tree, holds, Pose::GROWN, false), (pine, leaning, hung, true)]);
        step(&mut g, 12.0);
        println!("with the oak cut it moves by {:.1} cm, to {:.0} degrees", moved(&g.bodies[1]), tilt(g.bodies[1].pose));
        assert!(moved(&g.bodies[1]) > 100.0, "it stayed: {:.1} cm", moved(&g.bodies[1]));
    }

    /// Steps it until it comes to rest, or `LONGEST` and a second more
    /// have gone by: whether it was lost then. (The ground made again
    /// round it waited for as it is made: here the steps go by faster
    /// than it is made.)
    fn fall(g: &mut Falling) -> Option<bool> {
        for _ in 0..(LONGEST * 60.0) as usize + 60 {
            while g.next_ground.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
                g.fall(0.0);
            }
            if let Some(&(_, lost)) = g.step(1.0 / 60.0).first() {
                return Some(lost);
            }
        }
        None
    }

    /// The oak's piece let fall 60 m from where it grew, 3 m over the
    /// slope there: past the ground made with it, which is made again
    /// round it. It comes down on that, and is not lost. (Karst's fell
    /// through the world from where its ground ended: a tree cut on a
    /// slope that rolled 41 m down it was gone.)
    #[test]
    fn a_piece_far_from_where_it_grew_has_ground_under_it() {
        let mut g = cut_oak();
        let (lo, hi) = g.ground.1;
        let far = Vec3::new(0.0, 0.0, -6000.0);
        assert!(far.z < lo.z || far.z > hi.z, "the ground made with it reaches {lo} to {hi}");
        let ground = crate::world::terrain::height((g.foot.x + far.x as f64) as i32, (g.foot.z + far.z as f64) as i32) - g.foot.y as f32;
        let handle = g.bodies[0].handle.unwrap();
        g.world.as_mut().unwrap().bodies[handle].set_translation(v((far + Vec3::Y * (ground + 300.0)) * 0.01), true);
        let lost = fall(&mut g);
        let b = &g.bodies[0];
        println!("it came to rest after {:.1} s, {:.1} m from where it was let fall", b.age, (b.pose.shift - far).length() / 100.0);
        assert_eq!(lost, Some(false));
        assert!((b.pose.shift - far).length() < 3000.0, "it lies {} m from where it was let fall", (b.pose.shift - far).length() / 100.0);
    }

    /// The old oak of seed 1, cut through a metre up where it was cut in
    /// the game, on a slope of 22 to 32 degrees (x -84 m, z 461 m), among
    /// the land's own trees: it falls, and comes to rest lying, near
    /// where it grew. (With Karst's damping it turned over its crown and
    /// tumbled down the slope, and was still going after 20 s.)
    #[test]
    fn an_oak_cut_on_a_slope_falls_and_comes_to_rest() {
        let mut g = cut_oak();
        let rested = fall(&mut g);
        let b = &g.bodies[0];
        let tilt = (b.pose.rot * Vec3::Y).y.clamp(-1.0, 1.0).acos().to_degrees();
        println!("it came to rest after {:.1} s, {:.1} m from where it grew, leaning {tilt:.0} degrees", b.age, b.pose.shift.length() / 100.0);
        assert_eq!(rested, Some(false), "it did not come to rest, or was lost");
        // (Measured: 6.0 s, 2.1 m, 68 degrees.)
        assert!(b.age < 15.0 && b.pose.shift.length() < 600.0 && tilt > 45.0, "{:.1} s, {:.1} m, {tilt:.0} degrees", b.age, b.pose.shift.length() / 100.0);
    }
}
