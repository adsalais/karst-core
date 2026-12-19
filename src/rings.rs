//! The rings: round the camera, one inside the other, each with cells twice
//! as wide as the one inside it. Everything that says how wide a cell is,
//! how far a ring reaches or where it hands over to the next is here.
//!
//! A ring hands over to the next where the next one's cells have become
//! too small on the screen to be told from its own: that distance follows
//! from the picture's height and the angle it shows (`hand_over`), and is
//! the same number of cells for every ring. It is a distance in a straight
//! line, so a ring is a ball round the camera, and of each ring only the
//! columns of chunks under that ball are loaded (`wanted`).
//!
//! The rings are the levels of one tree: a chunk of a ring is a cube, cut
//! into eight chunks of the ring inside it, and a cube is drawn whole or
//! as all its eight (`Streamer::mark`). So a ring loads all eight of each
//! cube of the next ring that it reaches into (`cube_off`).
//!
//! The rays find a ring's chunks through a grid, a cube of chunks round
//! the camera (`window`) wide enough to hold the ball.

use glam::{DVec3, IVec3, Vec3};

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
/// How wide on the screen (pixels) a cell of the next ring is where a ring
/// hands over to it, if nothing else is asked.
///
/// It was 2, with each ring's surface made from its own cells or the
/// next ring's. With cells two rings coarser (`mesh::COARSER`), 1.5:
/// from the ground at 1920 x 1080, one run each, 23.17 M triangles,
/// 1646 MB on the graphics card, a mesh pass of 2.93 ms and a load of
/// 18.2 s, where 2 gives 14.13 M, 1015 MB, 2.41 ms and 13.4 s, and 1
/// gives 48.67 M, 3459 MB, 4.63 ms and 40.2 s.
pub const PIXELS: f32 = 1.5;

/// How wide that is in the program as it runs (`--pixels-per-cell`),
/// said once at its start, before anything is made: the land's plants
/// and their leaf cards are drawn as far as it says
/// (`trees::woods_from`, `trees::leaf_cell`).
static ASKED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_pixels(pixels: f32) {
    ASKED.store(pixels.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn pixels() -> f32 {
    match ASKED.load(std::sync::atomic::Ordering::Relaxed) {
        0 => PIXELS,
        bits => f32::from_bits(bits),
    }
}

/// How far from the camera (in its cells) a ring hands over to the next,
/// in a picture `height` pixels high that shows an angle of `fov_y`: where
/// a cell of the next ring, twice as wide, is `pixels` wide on the screen.
pub fn hand_over(fov_y: f32, height: u32, pixels: f32) -> f32 {
    let pixel = 2.0 * (fov_y * 0.5).tan() / height as f32; // how wide a pixel is, at a distance of one
    2.0 / (pixels * pixel)
}

/// How wide (in chunks) a ring's window must be to hold a hand-over of
/// `hand_over` cells: on each side the chunks it reaches into, one more
/// that is loaded before it is wanted and one that is kept a while after
/// (`wanted`, `kept`), two for the rest of the cube of the next level
/// those lie in (`cube_off`), and one because the window follows the
/// camera two chunks at a time.
pub fn width_for(hand_over: f32) -> i32 {
    2 * ((hand_over / CHUNK as f32).ceil() as i32 + 5)
}

/// The longest hand-over (in cells) a window `width` chunks wide can hold.
pub fn most_in(width: i32) -> f32 {
    ((width / 2 - 5) * CHUNK) as f32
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
pub fn band(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32, margin: f32) -> (i32, i32) {
    let (reach, off) = (hand_over + margin * CHUNK as f32, cube_off(l, cx, cz, cam));
    if off >= reach {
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
pub fn wanted(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32) -> bool {
    cube_off(l, cx, cz, cam) < hand_over + CHUNK as f32
}

/// Is the column of ring `l` to be kept, once loaded? A chunk further than
/// it is wanted from, so that a step back and forth does not load it again.
pub fn kept(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32) -> bool {
    cube_off(l, cx, cz, cam) < hand_over + 2.0 * CHUNK as f32
}

/// Does the level before `l` reach into the box from `lo` to `hi` (cm,
/// from the camera)? Then it is that level's cubes that should be shown
/// there, not this one's.
pub fn finer_reaches(l: usize, lo: Vec3, hi: Vec3, hand_over: f32) -> bool {
    l > 0 && lo.max(-hi).max(Vec3::ZERO).length() < hand_over * cell(l - 1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Is the column of chunks (cx, cz) in the window whose first chunk is `first`?
    fn in_window(first: IVec3, width: i32, cx: i32, cz: i32) -> bool {
        (first.x..first.x + width).contains(&cx) && (first.z..first.z + width).contains(&cz)
    }

    #[test]
    fn a_window_holds_all_that_is_kept_of_its_ring_and_lies_on_the_next_rings_chunks() {
        // (720 and 1080 pixels high, at 70 degrees, and a hand-over that is a whole number of chunks.)
        for hand_over in [hand_over(1.22, 720, PIXELS), hand_over(1.22, 1080, 1.0), 512.0] {
            let width = width_for(hand_over);
            assert!(most_in(width) >= hand_over && most_in(width - 2) < hand_over, "the window is not the smallest that holds {hand_over}");
            for cam in [DVec3::ZERO, DVec3::new(-9234.5, 7001.2, 46123.9), DVec3::new(127.99, -64.0, 1e6), DVec3::new(-0.01, 0.0, 63.99)] {
                for l in 0..RINGS {
                    let first = window(l, cam, width);
                    assert!(first.rem_euclid(IVec3::splat(2)) == IVec3::ZERO, "ring {l} is not on whole chunks of the next");
                    // Every column round the window, a chunk further out than it is wide, is in it or not kept.
                    for cz in first.z - 2..first.z + width + 2 {
                        for cx in first.x - 2..first.x + width + 2 {
                            assert!(in_window(first, width, cx, cz) || !kept(l, cx, cz, cam, hand_over), "ring {l}: column {cx} {cz} is kept outside the window");
                            assert!(kept(l, cx, cz, cam, hand_over) || !wanted(l, cx, cz, cam, hand_over));
                        }
                    }
                }
            }
        }
    }
}
