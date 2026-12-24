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

use crate::bake;
use crate::edits::{Edit, Shape};
use crate::felled::{self, Pose, State};
use crate::gpu::{self, BODIES, Instance, Renderer};
use crate::rings;
use crate::stream::Streamer;
use crate::trees::{self, Skeleton, Standing};
use glam::{DVec3, Quat, Vec3};
use rapier3d::prelude::*;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

/// A piece no longer moves when it has been slower than this (m/s, and rad/s) for `STILL` seconds.
const SLOW: f32 = 0.08;
const STILL: f32 = 0.8;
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

enum Stage {
    /// It is leaving the land.
    Leaving,
    Falling,
    /// At rest: where it lies is being worked out (on a thread), the
    /// tree it is posed so and the land it is in.
    Resting(Receiver<(Arc<Skeleton>, Places)>),
    /// The land is being made again with it lying.
    Settling,
    Done,
}

/// Where the land is to be made again for a tree, its foot at `foot`
/// (cm): what it holds of it there may be as it was. The box round it
/// and the chunks it is in, at each level. (Worked out on a thread:
/// for the oak of seed 1, 67 ms of the frame that cut it, and 69 ms of
/// the one where it came to rest, going through its 100 000 leaf cards.)
struct Places {
    edit: Edit,
    chunks: Vec<Vec<[i32; 3]>>,
}

fn places(tree: &Skeleton, foot: DVec3) -> Places {
    let (lo, hi) = felled::reach(tree);
    let middle = foot + ((lo + hi) * 0.5).as_dvec3();
    let edit = Edit { at: middle.round().as_ivec3(), size: ((hi - lo) * 0.5).max_element() + trees::CARD_OUT, shape: Shape::Block, material: None };
    Places { edit, chunks: (0..rings::RINGS).map(|l| if edit.shows(rings::cell(l)) { tree.chunks(foot, l) } else { Vec::new() }).collect() }
}

fn remake(st: &mut Streamer, places: &Places) {
    trees::handed();
    st.again(&places.edit, false, &|l| places.chunks.get(l).cloned().unwrap_or_default());
}

/// What the thread that makes a group's meshes sends, in this order.
enum Made {
    /// Where the land is to be made again without the pieces.
    Places(Vec<Places>),
    /// Each falling piece's meshes, of the levels before its masses of foliage.
    Near(Vec<Vec<bake::Meshes>>),
    /// All of them.
    All(Vec<Vec<bake::Meshes>>),
}

struct Body {
    piece: usize,
    /// Which of `Globals.bodies` is its pose.
    slot: usize,
    /// Its meshes on the graphics card (`Renderer::add_loose`), and of how many levels.
    loose: Option<(usize, usize)>,
    stage: Stage,
    handle: Option<RigidBodyHandle>,
    pose: Pose,
    still: f32,
    age: f32,
    /// A piece that stands on its cut end: the level way its weight hangs to, which it is drawn over by (`LEAN`).
    lean: Option<Vec3>,
    /// When it came down on the ground (`DOWN`), by more than its sawn
    /// ends, `sawn` (the parts that grow from nothing of it).
    down: Option<f32>,
    sawn: Vec<ColliderHandle>,
    /// What it is, as it grew.
    grown: Arc<Skeleton>,
    /// How many times the land had shown the chunks round a hole first when it was cut (`Streamer::firsts`): from the next on, it is drawn in their box.
    since: u64,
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
struct Ground {
    colliders: Vec<Collider>,
    lo: Vec3,
    hi: Vec3,
}

/// The world the pieces fall in, set up on a thread: it, each body's
/// handle, lean and sawn ends, and the ground in it with its box.
type SetUp = (PhysicsWorld, Vec<(RigidBodyHandle, Option<Vec3>, Vec<ColliderHandle>)>, Vec<ColliderHandle>, (Vec3, Vec3));

/// What came away from one tree at one cut, falling together.
struct Group {
    tree: Standing,
    foot: DVec3,
    bodies: Vec<Body>,
    /// What a thread makes for it (`Made`).
    made: Option<Receiver<Made>>,
    /// Whether the land made again is held for those first meshes.
    held: bool,
    world: Option<PhysicsWorld>,
    set_up: Option<Receiver<SetUp>>,
    /// The ground in the world, its box, and the next, being made.
    ground: (Vec<ColliderHandle>, (Vec3, Vec3)),
    next_ground: Option<Receiver<Ground>>,
    /// The least radius of what stands that stops the pieces (cm, `around`).
    holds: f32,
    /// Time not yet stepped (s).
    owed: f32,
    cut_at: Instant,
}

#[derive(Default)]
pub struct Falls {
    groups: Vec<Group>,
    handing: Vec<Handing>,
    used: [bool; BODIES],
}

fn v(p: Vec3) -> Vector {
    Vector::new(p.x, p.y, p.z)
}

fn start(name: &str, job: impl FnOnce() + Send + 'static) {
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
        let old = std::mem::take(self);
        for (k, _) in old.handing.into_iter().filter_map(|h| h.loose).chain(old.groups.into_iter().flat_map(|g| g.bodies).filter_map(|b| b.loose)) {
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

    /// Pieces of a tree have come away (`felled::cut`), before the land
    /// is made again for the hole that cut it: those that fall leave the
    /// land with it, and those that are gone. `handed`: all the land the
    /// tree is in is being made again anyway, as it has just become the
    /// land's own (`Game::click`).
    pub fn cut(&mut self, tree: Standing, pieces: &[usize], gone: &[usize], handed: bool, st: &mut Streamer) {
        let Some(record) = felled::of(&tree) else { return };
        let mut bodies = Vec::new();
        for &piece in pieces {
            // (More at once than there are poses for: the rest lies where it grew, in the air.)
            let Some(slot) = (0..BODIES).find(|&b| !self.used[b]) else { break };
            self.used[slot] = true;
            let grown = record.pieces[piece].grown.clone();
            felled::set(&tree, piece, State::Moving, Pose::GROWN, None);
            println!("a piece of {:.0} kg comes away from a {:?}", record.pieces[piece].mass, tree.species);
            bodies.push(Body { piece, slot, loose: None, stage: Stage::Leaving, handle: None, pose: Pose::GROWN, still: 0.0, age: 0.0, lean: None, down: None, sawn: Vec::new(), grown, since: st.firsts().0 });
        }
        let left: Vec<Arc<Skeleton>> = if handed { Vec::new() } else { gone.iter().chain(&pieces[..bodies.len()]).map(|&piece| record.pieces[piece].grown.clone()).collect() };
        let foot = tree.foot();
        if bodies.is_empty() {
            if !left.is_empty() {
                // (Only slight pieces, gone: the land is made again without them, from a thread.)
                let (tx, rx) = channel();
                start("pieces of a cut tree", move || {
                    let _ = tx.send(Made::Places(left.iter().map(|tree| places(tree, foot)).collect()));
                });
                self.groups.push(Group { tree, foot, bodies, made: Some(rx), held: false, world: None, set_up: None, ground: (Vec::new(), (Vec3::ZERO, Vec3::ZERO)), next_ground: None, holds: 0.0, owed: 0.0, cut_at: Instant::now() });
            }
            return;
        }
        st.hold();
        let grown: Vec<Arc<Skeleton>> = bodies.iter().map(|b| b.grown.clone()).collect();
        let (tx, made) = channel();
        let all = grown.clone();
        start("a falling piece's meshes", move || {
            let _ = tx.send(Made::Places(left.iter().map(|tree| places(tree, foot)).collect()));
            let _ = tx.send(Made::Near(all.iter().map(|tree| bake::meshes_of(tree, true)).collect()));
            let _ = tx.send(Made::All(all.iter().map(|tree| bake::meshes_of(tree, false)).collect()));
        });
        let heaviest = grown.iter().map(|piece| felled::weight(piece)).fold(0.0, f32::max);
        let holds = (1.6 * heaviest.cbrt()).clamp(6.0, 40.0);
        let (tx, set_up) = channel();
        start("falling pieces", move || {
            let _ = tx.send(physics(tree, &grown, holds));
        });
        self.groups.push(Group { tree, foot, bodies, made: Some(made), held: true, world: None, set_up: Some(set_up), ground: (Vec::new(), (Vec3::ZERO, Vec3::ZERO)), next_ground: None, holds, owed: 0.0, cut_at: Instant::now() });
    }

    /// Moves on by `dt` seconds.
    pub fn update(&mut self, dt: f32, st: &mut Streamer, r: &mut Renderer) {
        self.trees(st, r);
        for g in &mut self.groups {
            g.meshes(st, r);
            if let Some((world, bodies, ground, round)) = g.set_up.as_ref().and_then(|rx| rx.try_recv().ok()) {
                for (b, (handle, lean, sawn)) in g.bodies.iter_mut().zip(bodies) {
                    (b.handle, b.lean, b.sawn) = (Some(handle), lean, sawn);
                }
                (g.world, g.set_up, g.ground) = (Some(world), None, (ground, round));
            }
            for (i, lost) in g.step(dt) {
                let b = &mut g.bodies[i];
                if lost {
                    felled::set(&g.tree, b.piece, State::Gone, b.pose, None);
                    b.stage = Stage::Settling;
                    continue;
                }
                // At rest: the land has it again, where it lies.
                let (tx, rx) = channel();
                let (grown, pose, foot) = (b.grown.clone(), b.pose, g.foot);
                start("a piece of a cut tree at rest", move || {
                    let lying = Arc::new(grown.posed(pose.rot, pose.shift));
                    let at = places(&lying, foot);
                    let _ = tx.send((lying, at));
                });
                println!("a piece of a {:?} came to rest after {:.1} s, {:.1} m from where it grew", g.tree.species, b.age, b.pose.shift.length() / 100.0);
                b.stage = Stage::Resting(rx);
            }
            for b in &mut g.bodies {
                match b.stage {
                    // (All of the land made again is shown at once: the piece's meshes are drawn from that frame.)
                    Stage::Leaving if !g.held && st.remaking() == 0 => {
                        println!("it starts to fall {:.2} s after the cut", g.cut_at.elapsed().as_secs_f64());
                        b.stage = Stage::Falling;
                    }
                    Stage::Resting(ref rx) => {
                        if let Ok((lying, at)) = rx.try_recv() {
                            felled::set(&g.tree, b.piece, State::Lying, b.pose, Some(lying));
                            remake(st, &at);
                            b.stage = Stage::Settling;
                        }
                    }
                    Stage::Settling if st.remaking() == 0 => {
                        if let Some((k, _)) = b.loose.take() {
                            r.free_loose(k);
                        }
                        self.used[b.slot] = false;
                        b.stage = Stage::Done;
                    }
                    _ => {}
                }
            }
        }
        self.groups.retain(|g| g.made.is_some() || !g.bodies.iter().all(|b| matches!(b.stage, Stage::Done)));
    }

    /// What the frame draws of the pieces on their way down, the eye
    /// at `eye`, the bodies' poses and what is round each (`gpu::View::loose`).
    pub fn shown(&self, eye: DVec3, firsts: u64) -> (Vec<(usize, usize, Instance)>, [gpu::Pose; BODIES], [[f32; 4]; BODIES]) {
        let mut poses = [[[0.0; 4]; 3]; BODIES];
        let mut round = [[0.0; 4]; BODIES];
        let mut shown = Vec::new();
        // The trees that are becoming the land's, outside the box round the hole.
        for h in self.handing.iter().filter(|h| h.given) {
            let (Some((k, levels)), Some(slot)) = (h.loose, h.slot) else { continue };
            poses[slot] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
            let level = level_at(eye, h.foot, DVec3::Y * h.grown.height as f64).min(levels);
            shown.push((k, level, instance((h.foot - eye).as_vec3(), level, slot + 2 * BODIES)));
        }
        for g in &self.groups {
            // (One that has not left the land yet: inside that box, where the land no longer has it.)
            let here = |b: &&Body| match b.stage { Stage::Leaving => firsts > b.since, Stage::Done => false, _ => true };
            for b in g.bodies.iter().filter(here) {
                let Some((k, levels)) = b.loose else { continue };
                let turn = glam::Mat3::from_quat(b.pose.rot);
                poses[b.slot] = [turn.x_axis.extend(0.0).to_array(), turn.y_axis.extend(0.0).to_array(), turn.z_axis.extend(0.0).to_array()];
                let at = g.foot + b.pose.shift.as_dvec3();
                // (Its level as a baked tree's, choose.wgsl: by how far the nearest point of its axis is, from its foot to as high
                // as it is, turned as it is; a finer one while that is not made. Measured to its box, the oak was drawn a level
                // finer than as it stood, whose leaf cards are gone from 14 m: a bare tree fell from 30 m off.)
                let top = (b.pose.rot * Vec3::Y * b.grown.height).as_dvec3();
                let level = level_at(eye, at, top).min(levels);
                let foot = (at - eye).as_vec3();
                let (lo, hi) = felled::reach(&b.grown);
                if matches!(b.stage, Stage::Leaving) {
                    shown.push((k, level, instance(foot, level, b.slot + BODIES)));
                    continue;
                }
                round[b.slot] = (foot + b.pose.rot * ((lo + hi) * 0.5)).extend(((hi - lo) * 0.5).length() + trees::CARD_OUT).to_array();
                shown.push((k, level, instance(foot, level, b.slot)));
            }
        }
        (shown, poses, round)
    }
}

/// The level a tree with its foot at `at`, its top `top` from that, is drawn at (`shown`).
fn level_at(eye: DVec3, at: DVec3, top: DVec3) -> usize {
    let near = (eye - at - top * ((eye - at).dot(top) / top.length_squared().max(1.0)).clamp(0.0, 1.0)).length();
    (1..rings::RINGS).find(|&l| near <= rings::reach_cm(l)).unwrap_or(rings::RINGS - 1)
}

/// What is drawn with its foot there from the eye, turned by pose `slot`, and with `BODIES` more or twice that clipped (`turned` in mesh.wgsl).
fn instance(foot: Vec3, level: usize, slot: usize) -> Instance {
    Instance { chunk: foot.extend(rings::cell(level) as f32).to_array(), ring: [level as f32, 0.0, 1.0, 4.0 + slot as f32] }
}

impl Group {
    /// What has been made for the pieces since (`Made`).
    fn meshes(&mut self, st: &mut Streamer, r: &mut Renderer) {
        let Some(made) = &self.made else { return };
        loop {
            match made.try_recv() {
                Ok(Made::Places(all)) => all.iter().for_each(|at| remake(st, at)),
                Ok(Made::Near(all) | Made::All(all)) => {
                    for (b, meshes) in self.bodies.iter_mut().zip(all) {
                        if let Some((k, _)) = b.loose.take() {
                            r.free_loose(k);
                        }
                        b.loose = Some((r.add_loose(&meshes), meshes.len()));
                    }
                    if self.held {
                        println!("its meshes made in {:.3} s", self.cut_at.elapsed().as_secs_f64());
                        st.release();
                        self.held = false;
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    // (All made, or the thread is gone: the land is not held for them any more.)
                    if self.held {
                        st.release();
                        self.held = false;
                    }
                    self.made = None;
                    return;
                }
            }
        }
    }

    /// The pieces fall for `dt` seconds: of each that has come to rest
    /// since, its number among the bodies, and whether it was lost
    /// (fallen through what it was let fall on). One at rest is fixed
    /// where it lies: what else falls lies on it.
    fn step(&mut self, dt: f32) -> Vec<(usize, bool)> {
        if !self.bodies.iter().any(|b| matches!(b.stage, Stage::Falling)) {
            return Vec::new();
        }
        self.fall(dt);
        let Some(world) = &mut self.world else { return Vec::new() };
        let mut rested = Vec::new();
        for (i, b) in self.bodies.iter_mut().enumerate().filter(|(_, b)| matches!(b.stage, Stage::Falling)) {
            let Some(handle) = b.handle else { continue };
            let body = &mut world.bodies[handle];
            let (at, rot) = (body.position().translation, body.position().rotation);
            b.pose = Pose { rot: Quat::from_xyzw(rot.x, rot.y, rot.z, rot.w), shift: Vec3::new(at.x, at.y, at.z) * 100.0 };
            b.age += dt;
            let slow = body.linvel().length() < SLOW && body.angvel().length() < SLOW;
            b.still = if slow { b.still + dt } else { 0.0 };
            let lost = at.y < -200.0;
            if lost || body.is_sleeping() || b.still > STILL || b.age > LONGEST {
                body.set_body_type(RigidBodyType::Fixed, true);
                rested.push((i, lost));
            }
        }
        rested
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
        let falling: Vec<Vec3> = self.bodies.iter().filter(|b| matches!(b.stage, Stage::Falling)).filter_map(|b| b.handle).map(|handle| {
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
            let (tree, holds) = (self.tree, self.holds);
            start("the ground under falling pieces", move || {
                let _ = tx.send(around(tree, lo, hi, holds));
            });
            self.next_ground = Some(rx);
        }
        // (Come down on the ground: `DOWN`.)
        if let Some(&ground) = self.ground.0.first() {
            for b in self.bodies.iter_mut().filter(|b| matches!(b.stage, Stage::Falling)) {
                let Some(handle) = b.handle else { continue };
                if let Some(at) = b.down {
                    if b.age >= at + DOWN_AFTER {
                        let body = &mut world.bodies[handle];
                        body.set_linear_damping(DOWN.0);
                        body.set_angular_damping(DOWN.1);
                    }
                    continue;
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
            if matches!(b.stage, Stage::Falling) && tilt < LEANT && b.age < LEAN_FOR {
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

/// The world the pieces of a tree fall in (`SetUp`).
fn physics(tree: Standing, pieces: &[Arc<Skeleton>], holds: f32) -> SetUp {
    let mut world = PhysicsWorld::default();
    // The pieces: every part of some thickness a capsule (the thickest 500, in a big tree), and the foliage a weight that touches nothing.
    let mut bodies = Vec::new();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for piece in pieces {
        let (a, b) = felled::reach(piece);
        (lo, hi) = (lo.min(a), hi.max(b));
        let mut radii: Vec<f32> = piece.parts.iter().map(|p| p.ra).collect();
        radii.sort_by(|a, b| b.total_cmp(a));
        let least = radii.get(500).copied().unwrap_or(0.0).max(if radii.first().is_some_and(|&r| r >= 3.0) { 3.0 } else { 0.0 });
        let handle = world.bodies.insert(RigidBodyBuilder::dynamic().linear_damping(DAMPED.0).angular_damping(DAMPED.1).ccd_enabled(true));
        let mut sawn = Vec::new();
        for (i, p) in piece.parts.iter().enumerate().filter(|(_, p)| p.ra >= least) {
            let Some(shape) = shape(piece, i, 0.5 * (p.ra + p.rb), Vec3::ZERO) else { continue };
            let c = world.colliders.insert_with_parent(shape.density(felled::WOOD * 1e6).friction(0.8).restitution(0.0), handle, &mut world.bodies);
            if p.parent.is_none() {
                sawn.push(c);
            }
        }
        for (middle, reach) in piece.parts.iter().filter_map(|p| p.leaves) {
            let ball = ColliderBuilder::ball((reach.x * reach.y * reach.z).cbrt() * 0.01).translation(v(middle * 0.01)).density(felled::FOLIAGE * 1e6).collision_groups(InteractionGroups::none());
            world.colliders.insert_with_parent(ball, handle, &mut world.bodies);
        }
        bodies.push((handle, lean(&tree, piece), sawn));
    }
    // How far anything can get before the ground is made again round it: as far as the pieces are high, and some.
    let far = (hi.y - lo.y) + ROUND;
    let ground = around(tree, lo - far, hi + far, holds);
    let round = (ground.lo, ground.hi);
    let ground = fit(&mut world, ground.colliders);
    (world, bodies, ground, round)
}

/// The ground and what stands on it about a tree's foot, from `lo` to `hi` (cm from it).
///
/// The ground is as it was made, a height every half metre or so. What
/// stands on it is the trunks and boughs of the trees round it, what is
/// left of this one and the pieces that lie there. Nothing that stands
/// breaks, yet: so that a tree of eleven tons is not left hanging in a
/// neighbour's crown by boughs as thick as a wrist (it was, in Karst,
/// the first time one was cut in a wood), only wood thick enough for
/// the weight coming down stops it, `holds` (cm). A stick's strength
/// goes as the cube of its radius: the least radius that holds as the
/// cube root of the weight, 8 cm for 150 kg and 36 cm for 11 tons
/// (Karst's).
fn around(tree: Standing, lo: Vec3, hi: Vec3, holds: f32) -> Ground {
    let origin = tree.foot();
    let n = (((hi.x - lo.x).max(hi.z - lo.z) / 50.0) as usize).clamp(8, 240) + 1;
    let mut heights = Array2::repeat(n, n, 0.0f32);
    for iz in 0..n {
        for ix in 0..n {
            let (x, z) = (lo.x + (hi.x - lo.x) * ix as f32 / (n - 1) as f32, lo.z + (hi.z - lo.z) * iz as f32 / (n - 1) as f32);
            heights[(iz, ix)] = (crate::terrain::height((origin.x + x as f64).floor() as i32, (origin.z + z as f64).floor() as i32) as f64 - origin.y) as f32 * 0.01;
        }
    }
    let middle = (lo + hi) * 0.005;
    let mut colliders = vec![ColliderBuilder::heightfield(heights, Vector::new((hi.x - lo.x) * 0.01, 1.0, (hi.z - lo.z) * 0.01)).translation(Vector::new(middle.x, 0.0, middle.z)).friction(0.9).build()];
    let (x0, z0, x1, z1) = (origin.x + lo.x as f64, origin.z + lo.z as f64, origin.x + hi.x as f64, origin.z + hi.z as f64);
    let standing = trees::baked_plants(&|_| true, rings::cell(0), true, (x0 as i32, z0 as i32), (x1 as i32, z1 as i32)).into_iter().map(|plant| (felled::standing(&plant).unwrap_or_else(|| plant.as_it_stands()), plant.foot()));
    let lying = felled::lying((x0, z0), (x1, z1)).into_iter().map(|(tree, foot, _)| (tree, foot));
    for (stands, foot) in standing.chain(lying) {
        let at = (foot - origin).as_vec3();
        for (i, p) in stands.parts.iter().enumerate().filter(|(_, p)| p.order != trees::ROOT && p.ra.max(p.rb) >= holds) {
            colliders.extend(shape(&stands, i, p.ra.max(p.rb), at).map(|shape| shape.friction(0.8).build()));
        }
    }
    Ground { colliders, lo, hi }
}

/// Puts the ground in the world, all but what a piece is inside of
/// (`INSIDE`): a part that stands where a piece is, is left out; a
/// piece's part in the ground goes through it, unless all of the piece
/// would (then it is pushed out: a slice of trunk lies in the slope it
/// was cut from).
fn fit(world: &mut PhysicsWorld, ground: Vec<Collider>) -> Vec<ColliderHandle> {
    let mut handles: Vec<ColliderHandle> = ground.into_iter().map(|c| world.colliders.insert(c)).collect();
    world.detect_collisions(&(), &());
    let mut out = Vec::new();
    for pair in world.contact_pairs().filter(|pair| pair.has_any_active_contact()) {
        let depth = pair.manifolds().iter().flat_map(|m| m.points.iter()).map(|p| p.dist).fold(0.0, f32::min);
        let (fixed, piece) = if handles.contains(&pair.collider1) { (pair.collider1, pair.collider2) } else { (pair.collider2, pair.collider1) };
        if depth > -INSIDE || !handles.contains(&fixed) {
            continue;
        }
        out.push(if world.colliders[fixed].shape().as_heightfield().is_some() { piece } else { fixed });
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
    use crate::felled::Stretch;
    use crate::trees::Species;

    /// The old oak of seed 1 as `cut`: its world, and the piece above the cut falling.
    fn cut_oak() -> Group {
        let (x, z) = (-8400.0, 46100.0);
        let tree = Standing { species: Species::Oak, seed: 1, stage: 3, x, y: crate::terrain::height(x as i32, z as i32), z, turn: 0, own: true };
        let whole = tree.as_it_stands();
        let all: Vec<Stretch> = (0..whole.parts.len() as u32).map(|part| Stretch { part, from: 0.0, to: 1.0 }).collect();
        let trunk = whole.parts.iter().find(|p| p.order == 0 && p.a.y <= 100.0 && p.b.y > 100.0).unwrap();
        let high = trunk.a + (trunk.b - trunk.a) * ((100.0 - trunk.a.y) / (trunk.b.y - trunk.a.y));
        let hole = vec![(high, Edit { at: high.as_ivec3(), size: trunk.ra * 1.5, shape: Shape::Ball, material: None })];
        let (_, loose) = felled::holding(&whole, &felled::wood_left(&whole, &all, &hole), &hole);
        let piece = Arc::new(whole.of(&loose[0].iter().map(|s| (s.part, s.from, s.to)).collect::<Vec<_>>(), &[(high, trunk.ra * 1.5)]));
        let holds = (1.6 * felled::weight(&piece).cbrt()).clamp(6.0, 40.0);
        let (world, set, ground, round) = physics(tree, std::slice::from_ref(&piece), holds);
        let (handle, lean, sawn) = set.into_iter().next().unwrap();
        let body = Body { since: 0, piece: 0, slot: 0, loose: None, stage: Stage::Falling, handle: Some(handle), pose: Pose::GROWN, still: 0.0, age: 0.0, lean, down: None, sawn, grown: piece };
        Group { tree, foot: tree.foot(), bodies: vec![body], made: None, held: false, world: Some(world), set_up: None, ground: (ground, round), next_ground: None, holds, owed: 0.0, cut_at: Instant::now() }
    }

    /// Steps it until it comes to rest, or `LONGEST` and a second more
    /// have gone by: whether it was lost then. (The ground made again
    /// round it waited for as it is made: here the steps go by faster
    /// than it is made.)
    fn fall(g: &mut Group) -> Option<bool> {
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
        let ground = crate::terrain::height((g.foot.x + far.x as f64) as i32, (g.foot.z + far.z as f64) as i32) - g.foot.y as f32;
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
