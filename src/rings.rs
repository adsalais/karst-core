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
//! The rays find a ring's chunks through a grid, a cube of chunks round
//! the camera (`window`) wide enough to hold the ball.

use glam::{DVec3, IVec3, Vec3};

/// How many rings there are. The last has cells of 2^(RINGS - 1) cm.
pub const RINGS: usize = 12;
/// A chunk's width in cells: 2^CHUNK_BITS.
pub const CHUNK_BITS: u32 = 6;
pub const CHUNK: i32 = 1 << CHUNK_BITS;
/// The hand-over is gradual: the next ring begins to show at this share of
/// the distance, and has taken over at all of it.
pub const BLEND_FROM: f32 = 0.8;
/// How wide on the screen (pixels) a cell of the next ring is where a ring
/// hands over to it, if nothing else is asked.
pub const PIXELS: f32 = 2.0;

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
/// (`wanted`, `kept`), and one because the window follows the camera two
/// chunks at a time.
pub fn width_for(hand_over: f32) -> i32 {
    2 * ((hand_over / CHUNK as f32).ceil() as i32 + 3)
}

/// The longest hand-over (in cells) a window `width` chunks wide can hold.
pub fn most_in(width: i32) -> f32 {
    ((width / 2 - 3) * CHUNK) as f32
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

/// The chunks of column (cx, cz) that ring `l` shows from `cam`: from
/// which to which, both counted in (none: the first after the second).
/// Those no further from the camera than the ring reaches and `margin`
/// chunks more: one for what is loaded before it is wanted, two for what
/// is kept a while after (as `wanted` and `kept`).
pub fn band(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32, margin: f32) -> (i32, i32) {
    let (reach, off) = (hand_over + margin * CHUNK as f32, column_off(l, cx, cz, cam));
    if off >= reach {
        return (1, 0);
    }
    let (at, up) = (cam.y / cell(l) as f64, (reach * reach - off * off).sqrt() as f64);
    (((at - up) / CHUNK as f64).floor() as i32, ((at + up) / CHUNK as f64).floor() as i32)
}

/// Does ring `l` reach into the column? Then it is drawn there, if it is loaded.
pub fn reached(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32) -> bool {
    column_off(l, cx, cz, cam) < hand_over
}

/// Is the column of ring `l` to be loaded? If the ring reaches into it, or
/// will within a chunk's walk.
pub fn wanted(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32) -> bool {
    column_off(l, cx, cz, cam) < hand_over + CHUNK as f32
}

/// Is the column of ring `l` to be kept, once loaded? A chunk further than
/// it is wanted from, so that a step back and forth does not load it again.
pub fn kept(l: usize, cx: i32, cz: i32, cam: DVec3, hand_over: f32) -> bool {
    column_off(l, cx, cz, cam) < hand_over + 2.0 * CHUNK as f32
}

/// Is the box from `lo` to `hi` (cm, from the camera) wholly nearer than
/// where ring `l` begins to show? Then the ring before it is drawn there
/// and none of this one.
pub fn covered_by_finer(l: usize, lo: Vec3, hi: Vec3, hand_over: f32) -> bool {
    l > 0 && lo.abs().max(hi.abs()).length() < BLEND_FROM * hand_over * cell(l - 1) as f32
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
