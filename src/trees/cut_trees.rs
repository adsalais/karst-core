//! What is left of the cut trees (felled.rs), stumps and pieces that
//! lie, drawn from what is baked of it, as the standing trees are
//! (forest.rs). The land makes a surface of any wood it is given, in
//! cells of 1 cm near the camera, far more triangles than a trunk
//! takes; here a thing's wood is tubes, its leaves cards, and its
//! foliage masses made simpler (bake.rs), and the land holds it for the
//! rays and for what walks on it alone (`land::Column::apart`).
//!
//! After a cut the land shows a thing first: that is there in 0.3 s,
//! and is cut again as fast. Once nothing has fallen or been dug for
//! `QUIET`, what the land shows of it is baked, on a thread, the
//! nearest thing first: 5 to 48 ms for a stump, 2.3 s for the crown of an
//! old oak, nearly all of it its masses. Those are kept in the save
//! (`store::keep_cut_mesh`), under a number that says what they were
//! made from (`felled::Thing::stamp`); the levels nearer than them,
//! most of the bytes, are quick to make and made when wanted. Then the
//! land is made again without the thing's surface, and in the frame that
//! shows that, the thing is drawn here. A piece that comes to rest is
//! drawn here at once, from the meshes it fell with.
//!
//! A hole in a thing gives it back to the land: it is drawn here until
//! the land has it, but where that shows its new chunks first
//! (`Streamer::first`), as a baked tree that is dug into (falling.rs).

use crate::trees::bake::{self, Meshes};
use crate::trees::falling::{self, Places};
use crate::trees::felled::{self, Pose, Thing};
use crate::gpu::{LyingThing, Renderer};
use crate::store;
use crate::world::stream::Streamer;
use crate::trees::{self, Skeleton};
use glam::{DVec3, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// How long nothing has been cut or fallen before anything is baked (s).
const QUIET: f32 = 2.0;
/// How far things are looked for (cm): further than the largest tree is drawn.
const FAR: f64 = 400_000.0;
/// How far the camera goes, and how long (s), between two looks round it.
const STEP: f64 = 500.0;
const EACH: f32 = 1.0;
/// How many things are baked at once.
const AT_ONCE: usize = 2;
/// How many wait together for the land to be made again without them.
const TOGETHER: usize = 16;
/// The threads that make and read the levels that are wanted.
const HANDS: usize = 3;
/// A level nearer than the one drawn is made ready from this much further off than it is drawn.
const READY: f64 = 1.25;

/// What is known of a thing once it was looked at, on a thread.
pub struct About {
    /// From the tree's foot, as it grew: the middle of the box it is in, and how far that reaches from it (cm).
    middle: Vec3,
    reach: f32,
    height: f32,
    /// The last level it is a mesh at, and how large it is (`bake::size`).
    last: usize,
    size: f32,
    /// Where the land is to be made again when that has it, or has it no more.
    places: Places,
}

impl About {
    pub fn places(&self) -> &Places {
        &self.places
    }

    pub fn new(grown: &Skeleton, lying: &Skeleton, foot: DVec3) -> About {
        let (lo, hi) = felled::reach(grown);
        let size = bake::size([lo.abs().max(hi.abs()).x.max(lo.abs().max(hi.abs()).z), hi.y - lo.y]);
        About { middle: (lo + hi) * 0.5, reach: ((hi - lo) * 0.5).length() + trees::CARD_OUT, height: grown.height, last: bake::last_of(grown), size, places: falling::places(lying, foot) }
    }
}

enum BakeStage {
    /// Baked, and the land's still, till a mesh of it is on the graphics card.
    Ready,
    /// The land is being made again without its surface.
    Swapping,
    Shown,
    /// The land is being made again with it, since it had shown what it shows first so many times (`Streamer::firsts`).
    Leaving(u64),
}

struct Item {
    thing: Thing,
    stamp: u64,
    about: Option<Arc<About>>,
    /// Its levels on the graphics card (`Renderer::add_loose`), and those asked for.
    levels: HashMap<usize, usize>,
    asked: HashSet<usize>,
    stage: BakeStage,
    /// It is no longer round the camera.
    far: bool,
    /// What is made again of the land waits for its first mesh.
    holds: bool,
}

/// What the threads are asked for: a level of a thing, or (none) what is to be known of it.
struct Ask {
    thing: Thing,
    stamp: u64,
    level: Option<usize>,
}

enum Told {
    About(u64, Option<Arc<About>>),
    /// A level: none if the thing has changed.
    Level(u64, usize, Option<Meshes>),
    /// A thing has been baked: what is known of it; none if it has changed.
    Baked(Thing, Option<(u64, Arc<About>)>),
}

pub struct CutTrees {
    items: Vec<Item>,
    ask: Sender<Ask>,
    tell: Sender<Told>,
    told: Receiver<Told>,
    /// The things being baked, by their shapes' numbers.
    baking: HashSet<u64>,
    /// How long nothing was cut or fell (s), and since things were last looked for; and where, and how many records there were (`felled::kept`).
    quiet: f32,
    looked: f32,
    at: DVec3,
    kept: u64,
    /// `felled::known` when things were last looked for.
    known: u64,
    /// The things the land shows, the nearest first.
    land: Vec<Thing>,
    /// How wide a pixel is, of how far off it is.
    pixel: f64,
}

impl Default for CutTrees {
    fn default() -> CutTrees {
        let ((ask, asked), (tell, told)) = (channel::<Ask>(), channel());
        let asked = Arc::new(Mutex::new(asked));
        for _ in 0..HANDS {
            let (asked, tell) = (asked.clone(), tell.clone());
            falling::start("cut wood", move || {
                loop {
                    let Ok(ask) = ({ asked.lock().unwrap().recv() }) else { return };
                    if tell.send(answer(ask)).is_err() {
                        return;
                    }
                }
            });
        }
        CutTrees { items: Vec::new(), ask, tell, told, baking: HashSet::new(), quiet: 0.0, looked: EACH, at: DVec3::INFINITY, kept: 0, known: 0, land: Vec::new(), pixel: 1e-3 }
    }
}

fn answer(Ask { thing, stamp, level }: Ask) -> Told {
    match level {
        None => Told::About(stamp, thing.grown().map(|grown| Arc::new(about(&thing, &grown)))),
        Some(l) => Told::Level(stamp, l, level_of(&thing, stamp, l)),
    }
}

/// A level of a thing, from the save. (Made if it is not there, or not yet, or there is no save.)
fn level_of(thing: &Thing, stamp: u64, l: usize) -> Option<Meshes> {
    let (kept, near) = (store::cut_mesh(stamp, l).and_then(|bytes| Meshes::from_bytes(&bytes)), l < bake::MASS_FROM);
    if kept.is_some() && !near {
        return kept;
    }
    let grown = thing.grown()?;
    if near {
        let wood = kept.unwrap_or_else(|| {
            let wood = bake::near_wood(&grown, l);
            store::keep_cut_mesh(stamp, l, Some(wood.to_bytes()));
            wood
        });
        return Some(bake::with_cards(wood, &grown, l));
    }
    let mut all = all_of(&grown);
    keep(stamp, &all);
    (l <= all.len()).then(|| all.swap_remove(l - 1))
}

/// All that is kept of a thing, level by level.
fn all_of(grown: &Arc<Skeleton>) -> Vec<Meshes> {
    let mut all = bake::meshes_of(grown, false);
    (1..).zip(&mut all).take_while(|(l, _)| *l < bake::MASS_FROM).for_each(|(l, meshes)| *meshes = bake::near_wood(grown, l));
    all
}

fn about(thing: &Thing, grown: &Skeleton) -> About {
    let foot = thing.tree.foot();
    if thing.pose == Pose::GROWN { About::new(grown, grown, foot) } else { About::new(grown, &grown.posed(thing.pose.rot, thing.pose.shift), foot) }
}

/// Keeps what was baked of a thing (`all_of`).
fn keep(stamp: u64, meshes: &[Meshes]) {
    for (l, level) in (1..).zip(meshes) {
        store::keep_cut_mesh(stamp, l, Some(level.to_bytes()));
    }
}

/// A piece that has come to rest is baked already, by what it fell as: it is in its record so, and `CutTrees::rests` is to be told.
pub fn settled(tree: &trees::Standing, k: usize, meshes: &[Meshes]) -> Option<Thing> {
    let mut thing = felled::things(tree.foot(), 1.0).into_iter().find(|thing| thing.which == Some(k) && (thing.tree.x, thing.tree.z) == (tree.x, tree.z))?;
    let stamp = thing.stamp()?;
    keep(stamp, meshes);
    felled::baked(&thing, stamp).then(|| {
        thing.baked = stamp;
        thing
    })
}

impl Item {
    fn new(thing: Thing, stamp: u64, stage: BakeStage) -> Item {
        Item { thing, stamp, about: None, levels: HashMap::new(), asked: HashSet::new(), stage, far: false, holds: false }
    }

    /// How far `eye` is from it, as a tree's level goes by (`falling::level_at`), and that level: none if it is too small there to be drawn.
    fn level(&self, eye: DVec3, pixel: f64) -> Option<usize> {
        let about = self.about.as_ref()?;
        let (at, top) = self.stands(about);
        let far = eye.distance(at + (self.thing.pose.rot * (about.middle)).as_dvec3());
        (about.size as f64 > far * pixel * bake::GONE_PIXELS as f64).then(|| falling::level_at(eye, at, top).min(about.last))
    }

    /// Where its tree's foot has got to, and its top from there.
    fn stands(&self, about: &About) -> (DVec3, DVec3) {
        let pose = self.thing.pose;
        (self.thing.tree.foot() + pose.shift.as_dvec3(), (pose.rot * Vec3::Y * about.height).as_dvec3())
    }

    /// Whether what a thread tells of `stamp` is for it.
    fn is(&self, stamp: u64) -> bool {
        self.stamp == stamp && !matches!(self.stage, BakeStage::Leaving(_))
    }

    /// Takes its meshes off the graphics card, all but those `keep` says.
    fn free(&mut self, r: &mut Renderer, keep: impl Fn(usize) -> bool) {
        self.levels.retain(|&l, k| {
            let stays = keep(l);
            if !stays {
                r.free_loose(*k);
            }
            stays
        });
    }
}

impl CutTrees {
    /// Nothing is left of any tree: a new game. (Called with the land's own `begin_again`.)
    pub fn begin_again(&mut self, r: &mut Renderer) {
        self.items.iter_mut().for_each(|item| item.free(r, |_| false));
        *self = CutTrees::default();
    }

    /// A piece has come to rest, and is in its record as baked under
    /// `stamp`: it is drawn here from the frame that shows the land made
    /// again with it, which waits for its first mesh.
    pub fn rests(&mut self, thing: Thing, about: Arc<About>, st: &mut Streamer) {
        st.hold();
        self.items.push(Item { about: Some(about), holds: true, ..Item::new(thing.clone(), thing.baked, BakeStage::Swapping) });
    }

    /// Something was dug: nothing is baked for a while.
    pub fn stir(&mut self) {
        self.quiet = 0.0;
    }

    /// The things that are no longer what was baked of them go back to
    /// the land, which is made again where they are. Called when a
    /// change has been made, before the land begins on it (`Streamer::all_told`), and each frame.
    pub fn follow(&mut self, st: &mut Streamer) {
        if self.kept == felled::kept() {
            return;
        }
        self.kept = felled::kept();
        for item in &mut self.items {
            if matches!(item.stage, BakeStage::Leaving(_)) {
                continue;
            }
            let ready = matches!(item.stage, BakeStage::Ready);
            let is = felled::of(&item.thing.tree).is_some_and(|record| match item.thing.which {
                None if ready => record.shape() == item.thing.shape,
                None => record.baked == item.stamp,
                // (By its stamp: a record that was forgotten and read again has other shapes' numbers.)
                Some(k) => record.pieces.get(k).is_some_and(|p| if ready { p.is(&item.thing) } else { p.state == felled::State::Lying && p.baked == item.stamp }),
            });
            if is {
                continue;
            }
            if std::mem::take(&mut item.holds) {
                st.release();
            }
            (1..=bake::LEVELS).for_each(|l| store::keep_cut_mesh(item.stamp, l, None));
            if let Some(about) = item.about.as_ref().filter(|_| !ready) {
                falling::remake(st, &about.places);
            }
            // (Not drawn yet: it goes without having been.)
            item.stage = BakeStage::Leaving(if matches!(item.stage, BakeStage::Shown) { st.firsts().0 } else { u64::MAX });
        }
    }

    /// Whether every thing near enough to be seen has a mesh: the loading screen waits for it.
    pub fn whole(&self, eye: DVec3) -> bool {
        self.known == felled::known() && self.items.iter().all(|item| item.about.is_some() && (!item.levels.is_empty() || item.level(eye, self.pixel).is_none()))
    }

    /// Moves on by `dt` seconds. `busy`: something is falling, or the
    /// world is loading; `pixel`: how wide a pixel is, of how far off it is.
    pub fn update(&mut self, dt: f32, eye: DVec3, pixel: f64, busy: bool, st: &mut Streamer, r: &mut Renderer) {
        self.pixel = pixel;
        self.follow(st);
        self.quiet = if busy { 0.0 } else { self.quiet + dt };
        self.looked += dt;
        if self.known != felled::known() || self.looked >= EACH || eye.distance(self.at) > STEP {
            self.look(eye);
        }
        while let Ok(told) = self.told.try_recv() {
            self.hear(told, r);
        }
        // (Those that are ready go together: the land is made again for them at once.)
        let still = st.remaking() == 0;
        let ask = &self.ask;
        self.items.retain_mut(|item| {
            // (All of the land made again is shown at once, and this is the frame.)
            if still && !item.holds {
                match item.stage {
                    BakeStage::Swapping => item.stage = BakeStage::Shown,
                    BakeStage::Leaving(_) => {
                        item.free(r, |_| false);
                        return false;
                    }
                    _ => {}
                }
            }
            if matches!(item.stage, BakeStage::Leaving(_)) {
                return true;
            }
            if item.far {
                item.free(r, |_| false);
                return false;
            }
            if item.about.is_none() {
                return true;
            }
            let Some(level) = item.level(eye, pixel) else {
                item.free(r, |_| false);
                if std::mem::take(&mut item.holds) {
                    st.release();
                }
                if still && matches!(item.stage, BakeStage::Ready) {
                    swap(item, st);
                }
                return true;
            };
            let nearer = item.level(at_ready(eye, item), pixel).unwrap_or(level).min(level);
            for l in [level, nearer] {
                if !item.levels.contains_key(&l) && item.asked.insert(l) {
                    let _ = ask.send(Ask { thing: item.thing.clone(), stamp: item.stamp, level: Some(l) });
                }
            }
            if item.levels.contains_key(&level) {
                item.free(r, |l| (nearer..=level + 1).contains(&l));
                if std::mem::take(&mut item.holds) {
                    st.release();
                }
                if still && matches!(item.stage, BakeStage::Ready) {
                    swap(item, st);
                }
            }
            true
        });
        if self.quiet >= QUIET && self.baking.len() < AT_ONCE && self.items.iter().filter(|item| matches!(item.stage, BakeStage::Ready)).count() < TOGETHER {
            let next = self.land.iter().position(|thing| !self.baking.contains(&thing.shape));
            if let Some(thing) = next.map(|next| self.land.remove(next)) {
                self.baking.insert(thing.shape);
                let tell = self.tell.clone();
                falling::start("a cut tree being baked", move || {
                    let _ = tell.send(bake_one(thing));
                });
            }
        }
    }

    /// Looks for the things round the camera: those that are baked are drawn here, and the others baked in their turn.
    fn look(&mut self, eye: DVec3) {
        (self.looked, self.at, self.known) = (0.0, eye, felled::known());
        let there: HashMap<u64, usize> = self.items.iter().enumerate().filter(|(_, item)| !matches!(item.stage, BakeStage::Leaving(_))).map(|(i, item)| (if matches!(item.stage, BakeStage::Ready) { item.thing.shape } else { item.stamp }, i)).collect();
        let mut near = vec![false; self.items.len()];
        let (mut new, mut land) = (Vec::new(), Vec::new());
        for thing in felled::things(eye, FAR) {
            match there.get(if thing.baked == 0 { &thing.shape } else { &thing.baked }) {
                Some(&i) => {
                    near[i] = true;
                    self.items[i].thing = thing;
                }
                None if thing.baked == 0 => land.push(thing),
                None => new.push(thing),
            }
        }
        // (Those so far off that their records are forgotten: found again if the camera comes back.)
        for (item, near) in self.items.iter_mut().zip(near) {
            item.far = !near && matches!(item.stage, BakeStage::Shown);
        }
        for thing in new {
            let stamp = thing.baked;
            let _ = self.ask.send(Ask { thing: thing.clone(), stamp, level: None });
            self.items.push(Item::new(thing, stamp, BakeStage::Shown));
        }
        land.sort_by_cached_key(|thing| eye.distance_squared(thing.tree.foot() + thing.pose.shift.as_dvec3()) as u64);
        self.land = land;
    }

    fn hear(&mut self, told: Told, r: &mut Renderer) {
        match told {
            Told::About(stamp, about) => {
                if let Some(item) = self.items.iter_mut().find(|item| item.is(stamp) && item.about.is_none()) {
                    item.about = about;
                }
            }
            Told::Level(stamp, l, meshes) => {
                let Some(item) = self.items.iter_mut().find(|item| item.is(stamp) && item.asked.contains(&l)) else { return };
                item.asked.remove(&l);
                if let Some(meshes) = meshes {
                    item.levels.insert(l, r.add_loose(&[meshes]));
                }
            }
            Told::Baked(thing, about) => {
                self.baking.remove(&thing.shape);
                // (Put there again if things were looked for while it was being baked: baked twice, the second took the
                // place of the first, and a trunk was gone for 50 frames.)
                self.land.retain(|other| other.shape != thing.shape);
                if let Some((stamp, about)) = about {
                    self.items.push(Item { about: Some(about), ..Item::new(thing, stamp, BakeStage::Ready) });
                }
            }
        }
    }

    /// What the frame draws of them, seen from `eye` along `forward`, no further than `widest` from that (radians).
    pub fn shown(&self, eye: DVec3, forward: Vec3, widest: f32, firsts: u64) -> Vec<(usize, LyingThing)> {
        let mut shown = Vec::new();
        for item in &self.items {
            let outside = match item.stage {
                BakeStage::Ready | BakeStage::Swapping | BakeStage::Leaving(u64::MAX) => continue,
                BakeStage::Shown => false,
                BakeStage::Leaving(since) => firsts > since,
            };
            let (Some(about), Some(level)) = (&item.about, item.level(eye, self.pixel)) else { continue };
            let middle = (middle_of(item, about) - eye).as_vec3();
            let far = middle.length();
            if far > about.reach && middle.angle_between(forward) > widest + (about.reach / far).asin() {
                continue;
            }
            // (While its level is being made, the next coarser that is there, or finer.)
            let Some((&l, k)) = item.levels.iter().min_by_key(|(l, _)| if **l >= level { **l - level } else { 100 + level - **l }) else { continue };
            let (at, _) = item.stands(about);
            shown.push((far, *k, LyingThing::new((at - eye).as_vec3(), l, item.thing.pose.rot, item.thing.frame, outside)));
        }
        // (The nearest first: what is behind it is then left out by its depth.)
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        shown.into_iter().map(|(_, k, drawing)| (k, drawing)).collect()
    }

    /// How many are drawn from what was baked of them, and how many the land shows.
    pub fn count(&self) -> (usize, usize) {
        (self.items.iter().filter(|item| matches!(item.stage, BakeStage::Shown)).count(), self.land.len() + self.baking.len())
    }
}

/// The eye a little nearer to a thing than it is: the level that has there is made ready.
fn at_ready(eye: DVec3, item: &Item) -> DVec3 {
    let to = item.thing.tree.foot() + item.thing.pose.shift.as_dvec3();
    to + (eye - to) / READY
}

fn middle_of(item: &Item, about: &About) -> DVec3 {
    let pose = item.thing.pose;
    item.thing.tree.foot() + (pose.rot * about.middle + pose.shift).as_dvec3()
}

/// A thing is there to be drawn: the land lets go of its surface.
fn swap(item: &mut Item, st: &mut Streamer) {
    if !felled::baked(&item.thing, item.stamp) {
        // (It has changed: `follow` takes it out.)
        return;
    }
    item.thing.baked = item.stamp;
    if let Some(about) = &item.about {
        falling::remake(st, &about.places);
    }
    item.stage = BakeStage::Swapping;
}

fn bake_one(thing: Thing) -> Told {
    let made = thing.stamp().zip(thing.grown()).map(|(stamp, grown)| {
        keep(stamp, &all_of(&grown));
        (stamp, Arc::new(about(&thing, &grown)))
    });
    Told::Baked(thing, made)
}
