//! The rings: round the camera, one inside the other, each with cells twice
//! as wide as the one inside it. Everything that says how wide a cell is,
//! how far a ring reaches or where it hands over to the next is here.
//!
//! How far each ring reaches is asked for, ring by ring: so many of its
//! chunks from one side to the other (`set`, `--rings`). There it hands
//! over to the next. It is a distance in a straight line, so a ring is a
//! ball round the camera, and of each ring only the columns of chunks
//! under that ball are loaded (`wanted`).
//!
//! The rings are the levels of one tree: a chunk of a ring is a cube, cut
//! into eight chunks of the ring inside it, and a cube is drawn whole or
//! as all its eight (`Streamer::mark`). So a ring loads all eight of each
//! cube of the next ring that it reaches into (`cube_off`).
//!
//! The rays find a ring's chunks through a grid, a cube of chunks round
//! the camera (`window`) wide enough to hold the ball.

use glam::{DVec3, IVec3};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// How many rings there are. The last has cells of 2^(RINGS - 1) cm.
///
/// Fifteen: at 1920 x 1080 the last ends 126 km off. With twelve the
/// land ended at 15.8 km, in a line that could be seen from 1500 m
/// up. The rings past those with trees are cheap (`mesh::wider`), and
/// the three cost, there: 18.30 M triangles for 17.25 M, 551 MB in
/// use on the graphics card for 480, a mesh pass of 1.24 ms for 1.18
/// to 1.20, a light pass of 3.40 ms for 2.98 to 3.05 and a load of
/// 9.0 to 9.5 s for 7.3 to 7.9. From the ground, 57.26 M triangles
/// for 56.21 M, 1980 MB for 1908, a mesh pass of 3.79 to 3.84 ms for
/// 3.78 to 3.82, a light pass of 4.82 to 4.83 ms for 4.68 to 4.76, a
/// load of 13.7 to 14.1 s for 11.8 to 12.5, and 128.9 M numbers in
/// the rays' octrees for 115.2 M, of the 173 M there is room for.
pub const RINGS: usize = 15;
/// A chunk's width in cells: 2^CHUNK_BITS.
pub const CHUNK_BITS: u32 = 6;
pub const CHUNK: i32 = 1 << CHUNK_BITS;
/// How many chunks wide the rings are by the names `--rings` knows: the
/// finest first, and the last number for all the rings after it.
///
/// At 1280 x 720 from the start, one run each: 16, 22, 32 and 40 wide
/// are a load of 5.3, 8.5, 15.6 and 23.4 s, 1.84, 3.06, 5.88 and 8.82 M
/// triangles, 329, 549, 1031 and 1536 MB on the graphics card and a mesh
/// pass of 1.7, 2.2, 3.2 and 3.8 ms; the light pass is 6.1 to 6.3 ms with
/// all of them. Until the rings were each as wide as asked they went by
/// the picture's height, all the same: 21.5 wide there and 32.2 at 1080.
/// (48 wide, the octrees are more than the graphics card binds at once.)
pub const NAMED: [(&str, &[i32]); 4] = [("low", &[16]), ("medium", &[22]), ("high", &[32]), ("ultra", &[40])];

/// How many chunks wide each ring is, from one side of the ball to the
/// other. (Changed while the game runs, `Streamer::refit` comes after.)
static WIDE: [AtomicI32; RINGS] = [const { AtomicI32::new(NAMED[1].1[0]) }; RINGS];

/// Makes the rings as wide as `asked` says (chunks), the finest first:
/// the last number is for all the rings after it. A finest ring that is
/// 0 wide is not there, and the next is the finest. Says what is wrong
/// if they cannot be so.
pub fn set(asked: &[i32]) -> Result<(), String> {
    let wide: [i32; RINGS] = std::array::from_fn(|l| asked.get(l).or(asked.last()).copied().unwrap_or(0));
    if asked.len() > RINGS {
        return Err(format!("there are {RINGS} rings, not {}", asked.len()));
    }
    let most = 2 * (crate::world::stream::WIDEST / 2 - ROUND);
    if let Some(l) = (0..RINGS).find(|&l| !(0..=most).contains(&wide[l])) {
        return Err(format!("the ring with cells of {} cm cannot be {} chunks wide, only 0 to {most}", cell(l), wide[l]));
    }
    // (What a ring does not show the next one does, so it has to reach as far: half as many of its chunks, twice as wide.)
    if let Some(l) = (1..RINGS).find(|&l| 2 * wide[l] < wide[l - 1] || wide[l] == 0 && l + 1 == RINGS) {
        return Err(format!("the ring with cells of {} cm, {} chunks wide, ends before the one inside it: {} at least", cell(l), wide[l], (wide[l - 1] + 1) / 2));
    }
    (0..RINGS).for_each(|l| WIDE[l].store(wide[l], Relaxed));
    Ok(())
}

/// How wide the rings are, as `set` takes it: the last number once for all the rings it is for.
pub fn told(between: &str) -> String {
    let last = (1..RINGS).rev().find(|&l| wide(l) != wide(l - 1)).unwrap_or(0);
    (0..=last).map(|l| wide(l).to_string()).collect::<Vec<_>>().join(between)
}

/// Which of `NAMED` the rings are as wide as, or come nearest to; and whether they are just that.
pub fn named() -> (usize, bool) {
    let off = |step: usize| (0..RINGS).map(|l| (wide(l) - NAMED[step].1.get(l).or(NAMED[step].1.last()).unwrap()).abs()).sum::<i32>();
    let nearest = (0..NAMED.len()).min_by_key(|&step| off(step)).unwrap();
    (nearest, off(nearest) == 0)
}

/// How many chunks wide ring `l` is.
pub fn wide(l: usize) -> i32 {
    WIDE[l].load(Relaxed)
}

/// How far from the camera ring `l` hands over to the next, in its own cells.
pub fn reach(l: usize) -> f32 {
    (wide(l) * CHUNK / 2) as f32
}

/// The same in cm.
pub fn reach_cm(l: usize) -> f64 {
    reach(l) as f64 * cell(l) as f64
}

/// How far (cm) from the camera the last ring's window ends, at the most: with the rings as wide as they are, or as any of `NAMED`.
pub fn farthest() -> i64 {
    let widest = NAMED.iter().map(|named| named.1[named.1.len() - 1]).fold(wide(RINGS - 1), i32::max);
    (window_wide(widest) / 2) as i64 * chunk_size(RINGS - 1) as i64
}

/// How many chunks a ring's window has on each side past those the ring
/// reaches into: one that is loaded before it is wanted and one that is
/// kept a while after (`wanted`, `kept`), two for the rest of the cube
/// of the next level those lie in (`cube_off`), and one because the
/// window follows the camera two chunks at a time.
const ROUND: i32 = 5;

/// How wide (in chunks) the window has to be that holds ring `l`.
pub fn window_for(l: usize) -> i32 {
    window_wide(wide(l))
}

/// The same for a ring `wide` chunks wide.
fn window_wide(wide: i32) -> i32 {
    if wide == 0 { 0 } else { 2 * ((wide + 1) / 2 + ROUND) }
}

/// How wide the rings' windows are: all as wide as the widest ring needs.
pub fn window_width() -> i32 {
    (0..RINGS).map(window_for).max().unwrap()
}

/// The width (cm) of a cell of ring `l`.
pub fn cell(l: usize) -> i32 {
    1 << l
}

/// The width (cm) of a chunk of ring `l`.
pub fn chunk_size(l: usize) -> i32 {
    CHUNK * cell(l)
}

/// The first chunk of ring `l`'s window, `width` chunks wide each way,
/// when the camera is at `cam`.
pub fn window(l: usize, cam: DVec3, width: i32) -> IVec3 {
    let at = (cam / chunk_size(l) as f64).floor().as_ivec3();
    // (On even chunks: whole chunks of the next ring.)
    (at - IVec3::splat(width / 2) + 1).div_euclid(IVec3::splat(2)) * 2
}

/// How far (in cells of ring `l`) the column of chunks (cx, cz) is from
/// the camera, seen from above: nothing if the camera is over it.
fn column_off(l: usize, cx: i32, cz: i32, cam: DVec3) -> f32 {
    let size = chunk_size(l) as f64;
    let off = |c: i32, at: f64| (c as f64 * size - at).max(at - (c + 1) as f64 * size).max(0.0);
    (off(cx, cam.x).hypot(off(cz, cam.z)) / cell(l) as f64) as f32
}

/// The same for the column of the next level that this one lies in, in
/// this one's cells: the levels are one tree, each cube of a level cut
/// into the eight of the level before, and a cube is shown whole or as
/// all its eight. So what a level loads is counted by the cubes of the
/// next: all eight of each one it reaches into. (The last level has no
/// next: it goes by its own.)
fn cube_off(l: usize, cx: i32, cz: i32, cam: DVec3) -> f32 {
    if l + 1 < RINGS { 2.0 * column_off(l + 1, cx >> 1, cz >> 1, cam) } else { column_off(l, cx, cz, cam) }
}

/// The chunks of column (cx, cz) that ring `l` shows from `cam`: from
/// which to which, both counted in (none: the first after the second).
/// Those no further from the camera than the ring reaches and `margin`
/// chunks more: one for what is loaded before it is wanted, two for what
/// is kept a while after (as `wanted` and `kept`).
pub fn band(l: usize, cx: i32, cz: i32, cam: DVec3, margin: f32) -> (i32, i32) {
    let (reach, off) = (reach(l) + margin * CHUNK as f32, cube_off(l, cx, cz, cam));
    if wide(l) == 0 || off >= reach {
        return (1, 0);
    }
    let (at, up) = (cam.y / cell(l) as f64, (reach * reach - off * off).sqrt() as f64);
    // (By whole cubes of the next level, two chunks high.)
    let high = if l + 1 < RINGS { 2 * CHUNK } else { CHUNK } as f64;
    let (lo, hi) = (((at - up) / high).floor() as i32, ((at + up) / high).floor() as i32);
    if l + 1 < RINGS { (2 * lo, 2 * hi + 1) } else { (lo, hi) }
}

/// Is the column of ring `l` to be loaded? If the ring reaches into it, or
/// will within a chunk's walk.
pub fn wanted(l: usize, cx: i32, cz: i32, cam: DVec3) -> bool {
    within(l, cx, cz, cam, 1.0)
}

/// Is the column of ring `l` no more than `margin` chunks past where the ring reaches?
pub fn within(l: usize, cx: i32, cz: i32, cam: DVec3, margin: f32) -> bool {
    wide(l) > 0 && cube_off(l, cx, cz, cam) < reach(l) + margin * CHUNK as f32
}

/// Is the column of ring `l` to be kept, once loaded? A chunk further than
/// it is wanted from, so that a step back and forth does not load it again.
pub fn kept(l: usize, cx: i32, cz: i32, cam: DVec3) -> bool {
    within(l, cx, cz, cam, 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Is the column of chunks (cx, cz) in the window whose first chunk is `first`?
    fn in_window(first: IVec3, width: i32, cx: i32, cz: i32) -> bool {
        (first.x..first.x + width).contains(&cx) && (first.z..first.z + width).contains(&cz)
    }

    /// (The only test that says how wide the rings are, and no other goes by it.)
    #[test]
    fn a_window_holds_all_that_is_kept_of_its_ring_and_lies_on_the_next_rings_chunks() {
        for asked in NAMED.iter().map(|named| named.1).chain([&[0, 24, 12, 31][..], &[8, 24, 40, 20, 33]]) {
            set(asked).unwrap();
            let width = window_width();
            for cam in [DVec3::ZERO, DVec3::new(-9234.5, 7001.2, 46123.9), DVec3::new(127.99, -64.0, 1e6), DVec3::new(-0.01, 0.0, 63.99)] {
                for l in 0..RINGS {
                    let first = window(l, cam, width);
                    assert!(first.rem_euclid(IVec3::splat(2)) == IVec3::ZERO, "ring {l} is not on whole chunks of the next");
                    // Every column round the window, a chunk further out than it is wide, is in it or not kept.
                    for cz in first.z - 2..first.z + width + 2 {
                        for cx in first.x - 2..first.x + width + 2 {
                            assert!(in_window(first, width, cx, cz) || !kept(l, cx, cz, cam), "{asked:?}, ring {l}: column {cx} {cz} is kept outside the window");
                            assert!(kept(l, cx, cz, cam) || !wanted(l, cx, cz, cam));
                            // What a ring loads, the next has loaded too: it stands in for it until it has come.
                            assert!(l + 1 == RINGS || !wanted(l, cx, cz, cam) || wanted(l + 1, cx >> 1, cz >> 1, cam), "{asked:?}, ring {l}: column {cx} {cz} is not in the next");
                        }
                    }
                }
            }
        }
        for wrong in [&[40, 19][..], &[0], &[200], &[-1], &[22, 0, 22], &[22; RINGS + 1]] {
            assert!(set(wrong).is_err(), "{wrong:?}");
        }
        set(NAMED[1].1).unwrap();
    }
}
