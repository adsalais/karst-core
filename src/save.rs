//! The save: what the player has changed in the world and where they
//! are, kept on disk in a sorted store (fjall), so that only what is
//! wanted of it is read. One save for now.
//!
//! Nothing that draws or makes the land waits for the disk to be
//! written: what is to be written is handed to a thread of its own
//! (`write`), which writes it and has it put on the disk for good when
//! it has no more waiting. What is read is read by whoever wants it,
//! which is a thread that makes the land, or the program as it starts.
//!
//! The changes are under the square of 20 m they reach (`edits::SQUARE`)
//! and then the order they were made in, so that those of a square
//! follow one another: `square` reads them in one go.

use crate::edits::{Edit, Shape};
use fjall::{Database, Keyspace, KeyspaceCreateOptions, PersistMode};
use glam::{DVec3, IVec3};
use std::sync::OnceLock;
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

enum Write {
    Edit((i32, i32), u64, Option<Edit>),
    Made(u64),
    Player(Player),
    /// (And says when it is done.)
    Erase(Sender<()>),
}

struct Save {
    edits: Keyspace,
    state: Keyspace,
    write: Sender<Write>,
}

static SAVE: OnceLock<Save> = OnceLock::new();

/// A change's key: its square, then its number, each so that the bytes sort as the numbers do.
fn key((x, z): (i32, i32), number: u64) -> [u8; 16] {
    let mut key = [0; 16];
    key[..4].copy_from_slice(&(x as u32 ^ 1 << 31).to_be_bytes());
    key[4..8].copy_from_slice(&(z as u32 ^ 1 << 31).to_be_bytes());
    key[8..].copy_from_slice(&number.to_be_bytes());
    key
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
fn write(db: Database, edits: Keyspace, state: Keyspace, waiting: std::sync::mpsc::Receiver<Write>) {
    let one = |what: Write| match what {
        Write::Edit(square, number, Some(edit)) => edits.insert(key(square, number), edit_bytes(&edit)),
        Write::Edit(square, number, None) => edits.remove(key(square, number)),
        Write::Made(count) => state.insert("edits made", count.to_le_bytes()),
        Write::Player(player) => state.insert("player", player_bytes(&player)),
        Write::Erase(done) => edits.clear().and_then(|()| state.clear()).map(|()| {
            let _ = done.send(());
        }),
    };
    while let Ok(first) = waiting.recv() {
        let done = std::iter::once(first).chain(waiting.try_iter()).try_for_each(one).and_then(|()| db.persist(PersistMode::SyncAll));
        if let Err(error) = done {
            eprintln!("the save could not be written: {error}");
        }
    }
}

/// Opens the save in folder `dir`, made if it is not there. From then on what is changed is kept. Says so if it cannot.
pub fn open(dir: &std::path::Path) {
    let opened = Database::builder(dir).open().and_then(|db| Ok((db.keyspace("edits", KeyspaceCreateOptions::default)?, db.keyspace("state", KeyspaceCreateOptions::default)?, db)));
    match opened {
        Ok((edits, state, db)) => {
            let (write_to, waiting) = channel();
            let (e, s) = (edits.clone(), state.clone());
            std::thread::Builder::new().name("save".into()).spawn(move || write(db, e, s, waiting)).expect("a thread to write the save");
            let _ = SAVE.set(Save { edits, state, write: write_to });
        }
        Err(error) => eprintln!("no save in {}: {error}. Nothing will be kept.", dir.display()),
    }
}

pub fn is_open() -> bool {
    SAVE.get().is_some()
}

fn send(what: Write) {
    if let Some(save) = SAVE.get() {
        let _ = save.write.send(what);
    }
}

/// The changes kept under a square, each with its number, in order.
pub fn square(square: (i32, i32)) -> Vec<(u64, Edit)> {
    let Some(save) = SAVE.get() else { return Vec::new() };
    save.edits.prefix(&key(square, 0)[..8]).filter_map(|kept| kept.into_inner().ok()).filter_map(|(key, value)| Some((u64::from_be_bytes(key.get(8..16)?.try_into().ok()?), edit_from(&value)?))).collect()
}

/// A change to be kept under a square with its number, or (none) no longer kept.
pub fn keep_edit(square: (i32, i32), number: u64, edit: Option<Edit>) {
    send(Write::Edit(square, number, edit));
}

/// How many changes have been made in all: the next one's number.
pub fn edits_made() -> u64 {
    let kept = SAVE.get().and_then(|save| save.state.get("edits made").ok().flatten());
    kept.and_then(|bytes| Some(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?))).unwrap_or(0)
}

pub fn keep_edits_made(count: u64) {
    send(Write::Made(count));
}

/// The player as last kept, if there is a game to go on with.
pub fn player() -> Option<Player> {
    player_from(&SAVE.get()?.state.get("player").ok()??)
}

pub fn keep_player(player: Player) {
    send(Write::Player(player));
}

/// Everything kept is taken out: a new game. (Waits until it is: what is read after must not be what was there.)
pub fn erase() {
    let (done, wait) = channel();
    send(Write::Erase(done));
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
        assert!(key((-3, 5), 9) < key((-3, 5), 10) && key((-3, 5), u64::MAX) < key((-3, 6), 0) && key((-3, 0), 0) < key((2, -9), 0));
    }
}
