//! What is kept on disk, in two sorted stores (fjall), so that only
//! what is wanted of either is read:
//!
//! - the world's: what was added by hand to the land as it is made,
//!   shapes kept as octrees and changes like the player's, and the
//!   baked trees (bake.rs), which the game makes there as it starts if
//!   they are not. It comes with the world and is only read while
//!   playing;
//! - the save: what the player has changed, the trees they have cut
//!   (felled.rs), and where they are. One
//!   save for now. And how they set the game, which a new game keeps.
//!
//! Nothing that draws or makes the land waits for the disk to be
//! written: what is to be written is handed to a thread of the store's
//! own (`write`), which writes it and has it put on the disk for good
//! when it has no more waiting. What is read is read by whoever wants
//! it, which is a thread that makes the land, or the program as it
//! starts.
//!
//! A change is under its size class, then the square it reaches, then
//! the order it was made in (`key`). Its class is the widest cells it
//! counts in (`Edit::class`), so land of wide cells goes through the
//! large changes alone; and the squares of a class are 32 of its cells
//! wide, 20 m at least, so that a change reaches few of them and a
//! column of land few too. They are read a region of 64 by 64 squares
//! at a time (`region`), as the land round it is made, and leave the
//! memory again when the camera is far from it (`edits::forget_far`).
//!
//! A shape kept as octrees is in chunks, each under the shape's
//! number, then its level, then its place (`shape_key`): a chunk of
//! land reads the one chunk of its own level and place, whatever the
//! size of the whole shape, and a level that is not shown is never
//! read. A tree planted by hand is a few numbers (`trees::Planted`),
//! and all of them are read when the store is opened, under squares of
//! 41 m. The shapes themselves are few and are all listed in memory
//! (`Stored`: the box each is in and the levels it is kept at), so
//! land away from any of them asks the disk nothing.
//!
//! All of it is compressed (lz4), each block or each large value by
//! itself.

pub mod chunk_bytes;

use crate::world::edits::{Edit, Shape};
use crate::trees::{Planted, Species};
use std::collections::HashMap;
use fjall::{CompressionType, Database, Keyspace, KeyspaceCreateOptions, KvSeparationOptions, PersistMode, Slice, config::CompressionPolicy};
use glam::{DVec3, IVec3};
use std::sync::{OnceLock, RwLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};

/// Where the player is and how they look, and the date and the hour (none: the sun is held by hand).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Player {
    pub eye: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub walk: bool,
    pub month: f32,
    pub hour: Option<f32>,
}

/// A shape kept as octrees: its number, the box all of it is in (cm),
/// and the finest and the coarsest level it is kept at. Finer land
/// makes it from the finest kept, and coarser land leaves it out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stored {
    pub id: u32,
    pub lo: IVec3,
    pub hi: IVec3,
    pub finest: u8,
    pub coarsest: u8,
}

/// A class of changes, and a square of that class: which along x and z (`side`).
pub type Square = (u8, i32, i32);
/// The largest class there is: changes of 2.6 km and more.
pub const CLASSES: u8 = 20;

/// How wide the squares of a class are (cm).
pub fn side(class: u8) -> i32 {
    (1 << (class + 5)).max(2048)
}

enum Write {
    Edit(Square, u64, Option<Edit>),
    Made(u64),
    Player(Player),
    /// How one of the settings is set: which, and the name of what it is at.
    Setting(&'static str, &'static str),
    Shape([u8; 17], Vec<u8>),
    Listed(Stored),
    Planted(u64, Planted),
    /// A tree that was cut (felled.rs): under its square and its foot, as that one writes it.
    Cut([u8; 24], Vec<u8>),
    /// What was baked of what is left of a cut tree (cut_trees.rs), of one level, or (none) no longer kept.
    CutMesh([u8; 9], Option<Vec<u8>>),
    /// (And says when it is done.)
    Erase(Sender<()>),
    /// Says when all before it is written.
    Done(Sender<()>),
}

struct Store {
    edits: Keyspace,
    shapes: Keyspace,
    /// The shapes there are.
    listed: RwLock<Vec<Stored>>,
    /// The trees planted by hand, under the squares their feet are in (`PLOT` wide), and how many there are.
    planted: RwLock<(HashMap<(i32, i32), Vec<Planted>>, u64)>,
    /// The trees that were cut, and what was baked of them.
    cut: Keyspace,
    cut_meshes: Keyspace,
    state: Keyspace,
    write: Sender<Write>,
}

static WORLD: OnceLock<Store> = OnceLock::new();
static SAVE: OnceLock<Store> = OnceLock::new();
/// The world's store as it is on the disk, and the baked trees in it (`baked_by`).
static WORLD_DISK: OnceLock<Database> = OnceLock::new();
static BAKED: OnceLock<Keyspace> = OnceLock::new();
/// The changes made now are the world's, not the player's (`--edit-world`).
static EDITING_WORLD: AtomicBool = AtomicBool::new(false);

/// A number so that its bytes sort as the numbers do.
fn sorted(v: i32) -> [u8; 4] {
    (v as u32 ^ 1 << 31).to_be_bytes()
}

/// A change's key: its class, its square, then its number.
fn key((class, x, z): Square, number: u64) -> [u8; 17] {
    let mut key = [class; 17];
    key[1..5].copy_from_slice(&sorted(x));
    key[5..9].copy_from_slice(&sorted(z));
    key[9..].copy_from_slice(&number.to_be_bytes());
    key
}

/// The square and the number of a key.
fn kept_under(key: &[u8]) -> Option<(Square, u64)> {
    let place = |at: usize| Some((u32::from_be_bytes(key.get(at..at + 4)?.try_into().ok()?) ^ 1 << 31) as i32);
    Some(((*key.first()?, place(1)?, place(5)?), u64::from_be_bytes(key.get(9..17)?.try_into().ok()?)))
}

/// The key of a chunk of a shape: the shape's number, the level, the column, then which chunk of the column.
fn shape_key(id: u32, l: usize, cx: i32, cy: i32, cz: i32) -> [u8; 17] {
    let mut key = [l as u8; 17];
    key[..4].copy_from_slice(&id.to_be_bytes());
    key[5..9].copy_from_slice(&sorted(cx));
    key[9..13].copy_from_slice(&sorted(cz));
    key[13..].copy_from_slice(&sorted(cy));
    key
}

fn stored_bytes(shape: &Stored) -> [u8; 26] {
    let mut bytes = [0; 26];
    for (i, v) in shape.lo.to_array().into_iter().chain(shape.hi.to_array()).enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    (bytes[24], bytes[25]) = (shape.finest, shape.coarsest);
    bytes
}

fn stored_from(id: &[u8], bytes: &[u8]) -> Option<Stored> {
    let v = |i: usize| Some(i32::from_le_bytes(bytes.get(i * 4..i * 4 + 4)?.try_into().ok()?));
    Some(Stored { id: u32::from_be_bytes(id.try_into().ok()?), lo: IVec3::new(v(0)?, v(1)?, v(2)?), hi: IVec3::new(v(3)?, v(4)?, v(5)?), finest: *bytes.get(24)?, coarsest: *bytes.get(25)? })
}

/// How wide the squares are that the trees planted by hand are under (cm).
const PLOT: f64 = 4096.0;

fn plot(x: f64, z: f64) -> (i32, i32) {
    ((x / PLOT).floor() as i32, (z / PLOT).floor() as i32)
}

fn planted_bytes(tree: &Planted) -> [u8; 29] {
    let mut bytes = [0; 29];
    bytes[0] = Species::ALL.iter().position(|&species| species == tree.species).unwrap_or(0) as u8;
    bytes[1..5].copy_from_slice(&tree.seed.to_le_bytes());
    bytes[5..9].copy_from_slice(&tree.age.to_le_bytes());
    bytes[9..17].copy_from_slice(&tree.x.to_le_bytes());
    bytes[17..25].copy_from_slice(&tree.z.to_le_bytes());
    bytes[25..].copy_from_slice(&tree.clear.to_le_bytes());
    bytes
}

fn planted_from(bytes: &[u8]) -> Option<Planted> {
    let four = |at: usize| Some(<[u8; 4]>::try_from(bytes.get(at..at + 4)?).ok()?);
    let eight = |at: usize| Some(f64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    Some(Planted { species: *Species::ALL.get(*bytes.first()? as usize)?, seed: u32::from_le_bytes(four(1)?), age: f32::from_le_bytes(four(5)?), x: eight(9)?, z: eight(17)?, clear: f32::from_le_bytes(four(25)?) })
}

fn edit_bytes(edit: &Edit) -> Vec<u8> {
    let mut out: Vec<u8> = edit.at.to_array().iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend(edit.size.to_le_bytes());
    out.extend([(edit.shape == Shape::Block) as u8, edit.material.unwrap_or(0)]);
    out
}

fn edit_from(bytes: &[u8]) -> Option<Edit> {
    let number = |i: usize| Some(i32::from_le_bytes(bytes.get(4 * i..4 * i + 4)?.try_into().ok()?));
    let (shape, material) = (*bytes.get(16)?, *bytes.get(17)?);
    Some(Edit { at: IVec3::new(number(0)?, number(1)?, number(2)?), size: f32::from_bits(number(3)? as u32), shape: if shape == 1 { Shape::Block } else { Shape::Ball }, material: (material != 0).then_some(material) })
}

fn player_bytes(p: &Player) -> Vec<u8> {
    let mut out: Vec<u8> = p.eye.to_array().iter().flat_map(|v| v.to_le_bytes()).collect();
    for v in [p.yaw, p.pitch, p.month, p.hour.unwrap_or(f32::NAN)] {
        out.extend(v.to_le_bytes());
    }
    out.push(p.walk as u8);
    out
}

fn player_from(bytes: &[u8]) -> Option<Player> {
    let long = |i: usize| Some(f64::from_le_bytes(bytes.get(8 * i..8 * i + 8)?.try_into().ok()?));
    let short = |i: usize| Some(f32::from_le_bytes(bytes.get(24 + 4 * i..28 + 4 * i)?.try_into().ok()?));
    Some(Player { eye: DVec3::new(long(0)?, long(1)?, long(2)?), yaw: short(0)?, pitch: short(1)?, month: short(2)?, hour: Some(short(3)?).filter(|h| h.is_finite()), walk: *bytes.get(40)? == 1 })
}

/// The thread that writes: each thing as it comes, and all of it put on the disk for good when nothing more is waiting.
fn write(db: Database, edits: Keyspace, shapes: Keyspace, list: Keyspace, trees: Keyspace, cut: Keyspace, cut_meshes: Keyspace, state: Keyspace, waiting: std::sync::mpsc::Receiver<Write>) {
    let one = |what: Write| match what {
        Write::Edit(square, number, Some(edit)) => edits.insert(key(square, number), edit_bytes(&edit)),
        Write::Edit(square, number, None) => edits.remove(key(square, number)),
        Write::Made(count) => state.insert("edits made", count.to_le_bytes()),
        Write::Player(player) => state.insert("player", player_bytes(&player)),
        Write::Setting(which, name) => state.insert(which, name),
        Write::Shape(key, bytes) => shapes.insert(key, bytes),
        Write::Listed(shape) => list.insert(shape.id.to_be_bytes(), stored_bytes(&shape)),
        Write::Planted(number, tree) => trees.insert(number.to_be_bytes(), planted_bytes(&tree)),
        Write::Cut(key, bytes) => cut.insert(key, bytes),
        Write::CutMesh(key, Some(bytes)) => cut_meshes.insert(key, bytes),
        Write::CutMesh(key, None) => cut_meshes.remove(key),
        Write::Erase(done) => edits.clear().and_then(|()| cut.clear()).and_then(|()| cut_meshes.clear()).and_then(|()| state.remove("edits made")).and_then(|()| state.remove("player")).map(|()| {
            let _ = done.send(());
        }),
        Write::Done(done) => {
            let _ = done.send(());
            Ok(())
        }
    };
    while let Ok(first) = waiting.recv() {
        let done = std::iter::once(first).chain(waiting.try_iter()).try_for_each(one).and_then(|()| db.persist(PersistMode::SyncAll));
        if let Err(error) = done {
            eprintln!("a store could not be written: {error}");
        }
    }
}

/// How all that is kept is kept: compressed from the first. (The
/// library leaves what was written last as it is, until enough has been
/// written after it to move it on twice: nearly all of a store as small
/// as a save. A store made before keeps to what it was made with.)
fn small() -> KeyspaceCreateOptions {
    KeyspaceCreateOptions::default().data_block_compression_policy(CompressionPolicy::all(CompressionType::Lz4))
}

/// Opens the store in folder `dir`, made if it is not there: the world's, or the save. An error says what is wrong with it.
pub fn open(dir: &std::path::Path, world: bool) -> Result<(), String> {
    let opened = Database::builder(dir).open().and_then(|db| {
        let keyspace = |name: &str| db.keyspace(name, small);
        // (The changes were first kept by square alone, in "edits": those are brought over, each to its class.)
        let (edits, old) = (keyspace("edits by size")?, keyspace("edits")?);
        for (key, value) in old.iter().filter_map(|kept| kept.into_inner().ok()) {
            let Some(edit) = edit_from(&value) else { continue };
            let number = u64::from_be_bytes(key.get(8..16).and_then(|b| b.try_into().ok()).unwrap_or([0; 8]));
            for square in squares_of(&edit) {
                edits.insert(self::key(square, number), &*value)?;
            }
        }
        old.clear()?;
        if world {
            let _ = WORLD_DISK.set(db.clone());
        }
        Ok((edits, keyspace("shapes")?, keyspace("shape list")?, keyspace("trees")?, keyspace("cut trees")?, keyspace("cut meshes")?, keyspace("state")?, db))
    });
    let (edits, shapes, list, trees, cut, cut_meshes, state, db) = opened.map_err(|error| match error {
        fjall::Error::Locked => format!("{} is open in another karst-core", dir.display()),
        error => format!("{} cannot be opened: {error}", dir.display()),
    })?;
    let listed = list.iter().filter_map(|kept| kept.into_inner().ok()).filter_map(|(id, bytes)| stored_from(&id, &bytes)).collect();
    let mut planted = (HashMap::<_, Vec<Planted>>::new(), 0);
    for tree in trees.iter().filter_map(|kept| kept.value().ok()).filter_map(|bytes| planted_from(&bytes)) {
        planted.0.entry(plot(tree.x, tree.z)).or_default().push(tree);
        planted.1 += 1;
    }
    let (write_to, waiting) = channel();
    let (e, sh, c, cm, st) = (edits.clone(), shapes.clone(), cut.clone(), cut_meshes.clone(), state.clone());
    std::thread::Builder::new().name("store".into()).spawn(move || write(db, e, sh, list, trees, c, cm, st, waiting)).expect("a thread to write a store");
    let _ = if world { &WORLD } else { &SAVE }.set(Store { edits, shapes, listed: RwLock::new(listed), planted: RwLock::new(planted), cut, cut_meshes, state, write: write_to });
    Ok(())
}

/// A part of a baked tree: which tree, then which part of it (bake.rs).
fn baked_key(tree: usize, part: u8) -> [u8; 3] {
    let [high, low] = (tree as u16).to_be_bytes();
    [high, low, part]
}

fn trees_baked() -> &'static Keyspace {
    BAKED.get().expect("the baked trees' part of the world's store, open")
}

/// Opens the baked trees' part of the world's store. They are by
/// `version`: those it has from another are taken off the disk first.
///
/// (With their folder, which goes as soon as nothing has it open, or
/// the next time the store is opened. Emptied, the folder kept the old
/// files until then: 1240 to 1400 MB from each making to the next
/// start, for 660 to 750.)
pub fn baked_by(version: u64) {
    let open = || {
        let db = WORLD_DISK.get().expect("the world's store, open");
        // (Each part of a tree in files of its own kind, 64 MB of them to a file, not among the keys: what
        // is there is moved no more as more is written.)
        let trees = || db.keyspace("baked trees", || small().with_kv_separation(Some(KvSeparationOptions::default().compression(CompressionType::Lz4))));
        let old = trees()?;
        if old.get("version")?.is_some_and(|by| *by == version.to_le_bytes()) {
            return Ok(old);
        }
        db.delete_keyspace(old)?;
        let new = trees()?;
        new.insert("version", version.to_le_bytes())?;
        Ok::<_, fjall::Error>(new)
    };
    BAKED.get_or_init(|| open().expect("write to the world's store"));
}

pub fn has_baked(tree: usize, part: u8) -> bool {
    trees_baked().contains_key(baked_key(tree, part)).expect("read the world's store")
}

/// A part of a baked tree, which the store has.
pub fn baked(tree: usize, part: u8) -> Slice {
    trees_baked().get(baked_key(tree, part)).expect("read the world's store").unwrap_or_else(|| panic!("the world's store lacks part {part} of baked tree {tree}"))
}

/// Keeps the parts of a baked tree, in that order: the store has the
/// last only if it has the others. (Written by whoever baked it, not by
/// the thread that writes: that one's list has no end, and trees are
/// made faster than a slow disk takes them.)
pub fn keep_baked(tree: usize, parts: Vec<(u8, Vec<u8>)>) -> fjall::Result<()> {
    parts.into_iter().try_for_each(|(part, bytes)| trees_baked().insert(baked_key(tree, part), bytes))
}

/// Sees to it that the trees baked are on the disk for good, and in
/// their own files: what is only in the store's journal is read again
/// whole each time it is opened.
pub fn baked_whole() -> fjall::Result<()> {
    trees_baked().rotate_memtable_and_wait()?;
    WORLD_DISK.get().expect("the world's store, open").persist(PersistMode::SyncAll)
}

/// The squares a change is kept under: those of its class that its box reaches.
pub fn squares_of(edit: &Edit) -> Vec<Square> {
    let ((lo, hi), class) = (edit.bounds(), edit.class());
    squares_in(class, lo, hi).collect()
}

/// The squares of a class that the box from `lo` to `hi` (cm) reaches.
pub fn squares_in(class: u8, lo: IVec3, hi: IVec3) -> impl Iterator<Item = Square> {
    let side = side(class);
    (lo.z.div_euclid(side)..=hi.z.div_euclid(side)).flat_map(move |z| (lo.x.div_euclid(side)..=hi.x.div_euclid(side)).map(move |x| (class, x, z)))
}

/// From now on the changes made are the world's.
pub fn edit_world() {
    EDITING_WORLD.store(true, Ordering::Relaxed);
}

/// Whether a change made now is the player's (not the world's).
pub fn players() -> bool {
    !EDITING_WORLD.load(Ordering::Relaxed)
}

fn store(players: bool) -> Option<&'static Store> {
    if players { SAVE.get() } else { WORLD.get() }
}

/// Whether there is a save.
pub fn is_open() -> bool {
    SAVE.get().is_some()
}

fn send(players: bool, what: Write) {
    if let Some(store) = store(players) {
        let _ = store.write.send(what);
    }
}

/// The classes either store has any change of: a bit each.
pub fn classes() -> u32 {
    let has = |class: u8| [false, true].into_iter().filter_map(store).any(|store| store.edits.prefix([class]).next().is_some());
    (0..=CLASSES).filter(|&class| has(class)).fold(0, |bits, class| bits | 1 << class)
}

/// How many squares of its class a region is wide: 1.3 km at least.
const REGION: i32 = 64;

/// How wide the regions of a class are (cm).
pub fn region_side(class: u8) -> i64 {
    side(class) as i64 * REGION as i64
}

/// The region a square is in.
pub fn region_of((class, x, z): Square) -> Square {
    (class, x.div_euclid(REGION), z.div_euclid(REGION))
}

/// The regions of a class that the box from `lo` to `hi` (cm) reaches.
pub fn regions_in(class: u8, lo: IVec3, hi: IVec3) -> impl Iterator<Item = Square> {
    let side = region_side(class);
    let (lo, hi) = (lo.as_i64vec3(), hi.as_i64vec3());
    (lo.z.div_euclid(side)..=hi.z.div_euclid(side)).flat_map(move |z| (lo.x.div_euclid(side)..=hi.x.div_euclid(side)).map(move |x| (class, x as i32, z as i32)))
}

/// All the changes kept in a region, each under its square: with each,
/// whether it is the player's (not the world's), and its number. (One
/// look into the store for each row of its squares, which are next to
/// each other there, and not one for each square.)
pub fn region((class, x, z): Square) -> impl Iterator<Item = (Square, (bool, u64, Edit))> {
    let stores = [false, true].into_iter().filter_map(|players| Some((players, store(players)?)));
    stores.flat_map(move |(players, store)| {
        let rows = (x * REGION..(x + 1) * REGION).flat_map(move |x| store.edits.range(key((class, x, z * REGION), 0)..key((class, x, (z + 1) * REGION), 0)));
        rows.filter_map(|kept| kept.into_inner().ok()).filter_map(move |(key, value)| {
            let (square, number) = kept_under(&key)?;
            Some((square, (players, number, edit_from(&value)?)))
        })
    })
}

/// A change to be kept under a square with its number, or (none) no longer kept: in the save, or in the world's store.
pub fn keep_edit(players: bool, square: Square, number: u64, edit: Option<Edit>) {
    send(players, Write::Edit(square, number, edit));
}

/// How many changes have been made in all in the store that is written to: the next one's number.
pub fn edits_made() -> u64 {
    let kept = store(players()).and_then(|store| store.state.get("edits made").ok().flatten());
    kept.and_then(|bytes| Some(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?))).unwrap_or(0)
}

pub fn keep_edits_made(count: u64) {
    send(players(), Write::Made(count));
}

/// The player as last kept, if there is a game to go on with.
pub fn player() -> Option<Player> {
    player_from(&SAVE.get()?.state.get("player").ok()??)
}

pub fn keep_player(player: Player) {
    send(true, Write::Player(player));
}

/// How a setting was last set: one of the names there are for it. `DETAIL`, how far the detail goes (`rings::NAMED`); `SHADOWS`, how many rays the sun's shadows are made of (`gpu::SHADOWS`).
pub fn setting(which: &str) -> Option<String> {
    String::from_utf8(SAVE.get()?.state.get(which).ok()??.to_vec()).ok()
}
pub const DETAIL: &str = "detail";
pub const SHADOWS: &str = "shadows";

pub fn keep_setting(which: &'static str, name: &'static str) {
    send(true, Write::Setting(which, name));
}

/// The game in the save is taken out, for a new one. (Waits until it is: what is read after must not be what was there.)
pub fn erase() {
    let (done, wait) = channel();
    send(true, Write::Erase(done));
    let _ = wait.recv();
}

/// The world's shapes whose boxes reach the box from `lo` to `hi` (cm).
pub fn shapes_reaching(lo: IVec3, hi: IVec3) -> Vec<Stored> {
    let Some(world) = WORLD.get() else { return Vec::new() };
    world.listed.read().unwrap().iter().copied().filter(|shape| shape.lo.cmple(hi).all() && shape.hi.cmpge(lo).all()).collect()
}

/// Which chunks of a column of level `l` a shape of the world's is kept in.
pub fn shape_chunks(id: u32, l: usize, cx: i32, cz: i32) -> Vec<i32> {
    let Some(world) = WORLD.get() else { return Vec::new() };
    world.shapes.prefix(&shape_key(id, l, cx, 0, cz)[..13]).filter_map(|kept| kept.key().ok()).filter_map(|key| Some((u32::from_be_bytes(key.get(13..17)?.try_into().ok()?) ^ 1 << 31) as i32)).collect()
}

/// A chunk of a shape of the world's, as `chunk_bytes::encode` wrote it.
pub fn shape(id: u32, l: usize, cx: i32, cy: i32, cz: i32) -> Option<Vec<u8>> {
    Some(WORLD.get()?.shapes.get(shape_key(id, l, cx, cy, cz)).ok()??.to_vec())
}

/// A new shape for the world's store, in that box and kept at those levels: its number, if there is a store for it.
pub fn list_shape(lo: IVec3, hi: IVec3, finest: usize, coarsest: usize) -> Option<u32> {
    let mut listed = WORLD.get()?.listed.write().unwrap();
    let shape = Stored { id: listed.iter().map(|shape| shape.id + 1).max().unwrap_or(0), lo, hi, finest: finest as u8, coarsest: coarsest as u8 };
    listed.push(shape);
    send(false, Write::Listed(shape));
    Some(shape.id)
}

/// A chunk of a shape to be kept in the world's store.
pub fn keep_shape(id: u32, l: usize, cx: i32, cy: i32, cz: i32, bytes: Vec<u8>) {
    send(false, Write::Shape(shape_key(id, l, cx, cy, cz), bytes));
}

/// Plants a tree in the world: kept in its store. Whether there is one to keep it.
pub fn plant(tree: Planted) -> bool {
    let Some(world) = WORLD.get() else { return false };
    let mut planted = world.planted.write().unwrap();
    planted.0.entry(plot(tree.x, tree.z)).or_default().push(tree);
    send(false, Write::Planted(planted.1, tree));
    planted.1 += 1;
    true
}

/// The trees planted by hand whose feet are in the box from `lo` to `hi` (x and z, cm).
pub fn planted(lo: (f64, f64), hi: (f64, f64)) -> Vec<Planted> {
    let Some(world) = WORLD.get() else { return Vec::new() };
    let planted = world.planted.read().unwrap();
    if planted.0.is_empty() {
        return Vec::new();
    }
    let (from, to) = (plot(lo.0, lo.1), plot(hi.0, hi.1));
    let plots = (from.1..=to.1).flat_map(|z| (from.0..=to.0).map(move |x| (x, z)));
    plots.filter_map(|plot| planted.0.get(&plot)).flatten().copied().filter(|tree| tree.x >= lo.0 && tree.x <= hi.0 && tree.z >= lo.1 && tree.z <= hi.1).collect()
}

/// Whether no tree planted by hand keeps the land's own out of (x, z) (`Planted::clear`, a plot's width at the most).
pub fn clear_of_planted(x: f64, z: f64) -> bool {
    planted((x - PLOT, z - PLOT), (x + PLOT, z + PLOT)).iter().all(|tree| (tree.x - x).hypot(tree.z - z) > tree.clear as f64)
}

/// Whether either store has a tree that was cut.
pub fn any_cut() -> bool {
    [false, true].into_iter().filter_map(store).any(|store| store.cut.iter().next().is_some())
}

/// The trees that were cut whose feet are in a square (`felled::region`), each as it was kept: the world's, then the save's.
pub fn cut_trees((x, z): (i32, i32)) -> Vec<Vec<u8>> {
    let mut square = [0; 8];
    square[..4].copy_from_slice(&sorted(x));
    square[4..].copy_from_slice(&sorted(z));
    [false, true].into_iter().filter_map(store).flat_map(|store| store.cut.prefix(square)).filter_map(|kept| kept.value().ok()).map(|bytes| bytes.to_vec()).collect()
}

/// A tree that was cut, to be kept under its square and its foot.
pub fn keep_cut((x, z): (i32, i32), foot: (i64, i64), bytes: Vec<u8>) {
    let mut key = [0; 24];
    key[..4].copy_from_slice(&sorted(x));
    key[4..8].copy_from_slice(&sorted(z));
    key[8..16].copy_from_slice(&foot.0.to_be_bytes());
    key[16..].copy_from_slice(&foot.1.to_be_bytes());
    send(players(), Write::Cut(key, bytes));
}

/// What was baked of what is left of a cut tree, of one level: under its stamp (`felled::stamp`).
pub fn cut_mesh(stamp: u64, level: usize) -> Option<Vec<u8>> {
    let key = mesh_key(stamp, level);
    [true, false].into_iter().filter_map(store).find_map(|store| store.cut_meshes.get(key).ok().flatten()).map(|bytes| bytes.to_vec())
}

pub fn keep_cut_mesh(stamp: u64, level: usize, bytes: Option<Vec<u8>>) {
    send(players(), Write::CutMesh(mesh_key(stamp, level), bytes));
}

fn mesh_key(stamp: u64, level: usize) -> [u8; 9] {
    let mut key = [level as u8; 9];
    key[..8].copy_from_slice(&stamp.to_be_bytes());
    key
}

/// Whether the changes made now are kept in a store: it can be asked for them again.
pub fn keeps_edits() -> bool {
    store(players()).is_some()
}

/// Waits until all that was handed to the save, or to the world's store, is written.
pub fn written(players: bool) {
    let (done, wait) = channel();
    send(players, Write::Done(done));
    let _ = wait.recv();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is written for a change and for the player reads back the same, and the keys of a square sort together, in order.
    #[test]
    fn what_is_kept_reads_back_the_same() {
        let edit = Edit { at: IVec3::new(-7_000_123, 4321, 99), size: 37.5, shape: Shape::Block, material: Some(3) };
        assert_eq!(edit_from(&edit_bytes(&edit)), Some(edit));
        let hole = Edit { shape: Shape::Ball, material: None, ..edit };
        assert_eq!(edit_from(&edit_bytes(&hole)), Some(hole));
        for hour in [None, Some(13.25)] {
            let player = Player { eye: DVec3::new(-1e8 + 0.25, 1234.5, 9e7), yaw: -0.62, pitch: 0.03, walk: true, month: 5.5, hour };
            assert_eq!(player_from(&player_bytes(&player)), Some(player));
        }
        assert_eq!(kept_under(&key((4, -3, 5), 9)), Some(((4, -3, 5), 9)));
        assert!(key((4, -3, 5), 9) < key((4, -3, 5), 10) && key((4, -3, 5), u64::MAX) < key((4, -3, 6), 0) && key((4, -3, 0), 0) < key((4, 2, -9), 0) && key((4, 9, 9), 9) < key((5, -9, -9), 0));
        assert!(shape_key(1, 3, -2, 7, 5) < shape_key(1, 3, -2, 8, 5) && shape_key(1, 3, -2, 99, 5) < shape_key(1, 3, -2, -99, 6) && shape_key(1, 3, 9, 9, 9) < shape_key(1, 4, -9, -9, -9) && shape_key(1, 11, 9, 9, 9) < shape_key(2, 0, -9, -9, -9));
        let tree = Planted { species: Species::Cherry, seed: 77, age: 0.8125, x: -1.25e8, z: 3.0e7 + 0.5, clear: 350.0 };
        assert_eq!(planted_from(&planted_bytes(&tree)), Some(tree));
        let shape = Stored { id: 7, lo: IVec3::new(-5, 2, -900_000), hi: IVec3::new(8, 400, 3), finest: 2, coarsest: 9 };
        assert_eq!(stored_from(&7u32.to_be_bytes(), &stored_bytes(&shape)), Some(shape));
        // (A hole of 50 cm counts in cells up to 1.28 m, and is under one square of 41 m, or two.)
        let hole = Edit { at: IVec3::new(100, 0, 100), size: 50.0, shape: Shape::Ball, material: None };
        assert_eq!((hole.class(), side(hole.class()), squares_of(&hole)), (7, 4096, vec![(7, 0, 0)]));
    }
}
