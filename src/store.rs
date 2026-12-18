//! What is kept on disk, in two sorted stores (fjall), so that only
//! what is wanted of either is read:
//!
//! - the world's: what was added by hand to the land as it is made,
//!   shapes kept as octrees and changes like the player's. It comes
//!   with the world and is only read while playing;
//! - the save: what the player has changed, and where they are. One
//!   save for now.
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
//! counts in (`Edit::class`), so land of wide cells reads the large
//! changes alone and never goes through the small ones; and the
//! squares of a class are 32 of its cells wide, 20 m at least, so that
//! a change reaches few of them and a column of land few too.
//!
//! A shape kept as octrees is in chunks, each under the shape's
//! number, then its level, then its place (`shape_key`): a chunk of
//! land reads the one chunk of its own level and place, whatever the
//! size of the whole shape, and a level that is not shown is never
//! read. The shapes themselves are few and are all listed in memory
//! (`Stored`: the box each is in and the levels it is kept at), so
//! land away from any of them asks the disk nothing.

use crate::edits::{Edit, Shape};
use fjall::{Database, Keyspace, KeyspaceCreateOptions, PersistMode};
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
    Shape([u8; 17], Vec<u8>),
    Listed(Stored),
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
    state: Keyspace,
    write: Sender<Write>,
}

static WORLD: OnceLock<Store> = OnceLock::new();
static SAVE: OnceLock<Store> = OnceLock::new();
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
fn write(db: Database, edits: Keyspace, shapes: Keyspace, list: Keyspace, state: Keyspace, waiting: std::sync::mpsc::Receiver<Write>) {
    let one = |what: Write| match what {
        Write::Edit(square, number, Some(edit)) => edits.insert(key(square, number), edit_bytes(&edit)),
        Write::Edit(square, number, None) => edits.remove(key(square, number)),
        Write::Made(count) => state.insert("edits made", count.to_le_bytes()),
        Write::Player(player) => state.insert("player", player_bytes(&player)),
        Write::Shape(key, bytes) => shapes.insert(key, bytes),
        Write::Listed(shape) => list.insert(shape.id.to_be_bytes(), stored_bytes(&shape)),
        Write::Erase(done) => edits.clear().and_then(|()| state.clear()).map(|()| {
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

/// Opens the store in folder `dir`, made if it is not there: the world's, or the save. Says so if it cannot.
pub fn open(dir: &std::path::Path, world: bool) {
    let opened = Database::builder(dir).open().and_then(|db| {
        let keyspace = |name: &str| db.keyspace(name, KeyspaceCreateOptions::default);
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
        Ok((edits, keyspace("shapes")?, keyspace("shape list")?, keyspace("state")?, db))
    });
    match opened {
        Ok((edits, shapes, list, state, db)) => {
            let listed = list.iter().filter_map(|kept| kept.into_inner().ok()).filter_map(|(id, bytes)| stored_from(&id, &bytes)).collect();
            let (write_to, waiting) = channel();
            let (e, sh, st) = (edits.clone(), shapes.clone(), state.clone());
            std::thread::Builder::new().name("store".into()).spawn(move || write(db, e, sh, list, st, waiting)).expect("a thread to write a store");
            let _ = if world { &WORLD } else { &SAVE }.set(Store { edits, shapes, listed: RwLock::new(listed), state, write: write_to });
        }
        Err(error) => eprintln!("no store in {}: {error}. {}", dir.display(), if world { "The world is the land alone." } else { "Nothing will be kept." }),
    }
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

/// Whether there is any store to read changes from.
pub fn any() -> bool {
    SAVE.get().is_some() || WORLD.get().is_some()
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

/// The changes kept under a square: the world's, then the player's,
/// each lot in the order it was made. With each, whether it is the
/// player's, and its number.
pub fn square(square: Square) -> Vec<(bool, u64, Edit)> {
    let of = |players: bool| {
        let kept = store(players).into_iter().flat_map(move |store| store.edits.prefix(&key(square, 0)[..9]));
        kept.filter_map(|kept| kept.into_inner().ok()).filter_map(move |(key, value)| Some((players, u64::from_be_bytes(key.get(9..17)?.try_into().ok()?), edit_from(&value)?)))
    };
    of(false).chain(of(true)).collect()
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

/// Everything in the save is taken out: a new game. (Waits until it is: what is read after must not be what was there.)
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

/// A chunk of a shape of the world's, as `compact::encode` wrote it.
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

/// Waits until all that was handed to the world's store is written.
pub fn world_written() {
    let (done, wait) = channel();
    send(false, Write::Done(done));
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
        assert!(key((4, -3, 5), 9) < key((4, -3, 5), 10) && key((4, -3, 5), u64::MAX) < key((4, -3, 6), 0) && key((4, -3, 0), 0) < key((4, 2, -9), 0) && key((4, 9, 9), 9) < key((5, -9, -9), 0));
        assert!(shape_key(1, 3, -2, 7, 5) < shape_key(1, 3, -2, 8, 5) && shape_key(1, 3, -2, 99, 5) < shape_key(1, 3, -2, -99, 6) && shape_key(1, 3, 9, 9, 9) < shape_key(1, 4, -9, -9, -9) && shape_key(1, 11, 9, 9, 9) < shape_key(2, 0, -9, -9, -9));
        let shape = Stored { id: 7, lo: IVec3::new(-5, 2, -900_000), hi: IVec3::new(8, 400, 3), finest: 2, coarsest: 9 };
        assert_eq!(stored_from(&7u32.to_be_bytes(), &stored_bytes(&shape)), Some(shape));
        // (A hole of 50 cm counts in cells up to 1.28 m, and is under one square of 41 m, or two.)
        let hole = Edit { at: IVec3::new(100, 0, 100), size: 50.0, shape: Shape::Ball, material: None };
        assert_eq!((hole.class(), side(hole.class()), squares_of(&hole)), (7, 4096, vec![(7, 0, 0)]));
    }
}
