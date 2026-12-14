//! The rings: nested cubes of chunks round the camera, each with cells twice
//! as wide as the one inside it. Everything that says how wide a cell is,
//! where a ring lies or where it hands over to the next is here.

use glam::{DVec3, IVec3, Vec3};

/// How many rings there are. The last has cells of 2^(RINGS - 1) cm.
pub const RINGS: usize = 12;
/// A chunk's width in cells: 2^CHUNK_BITS.
pub const CHUNK_BITS: u32 = 6;
pub const CHUNK: i32 = 1 << CHUNK_BITS;
/// A ring's width in chunks. Even, so that a ring's window lies on whole
/// chunks of the next ring.
pub const WIDTH: i32 = 16;
/// How far from the camera (in cells, along the axes) a ring hands over to
/// the next. A window moves by two chunks at a time, so the camera is at
/// least `WIDTH / 2 - 1` chunks from each of its sides; one more chunk is
/// left for the camera to move before the window follows.
pub const HAND_OVER: f32 = ((WIDTH / 2 - 2) * CHUNK) as f32;
/// The hand-over is gradual: the next ring begins to show at this share of
/// the distance, and has taken over at all of it.
pub const BLEND_FROM: f32 = 0.8;

/// How far from the camera (cm, along the axes) ring `l` hands over to the next.
pub fn hand_over(l: usize) -> f32 {
    HAND_OVER * cell(l) as f32
}

/// Is the box from `lo` to `hi` (cm, from the camera) wholly nearer than
/// where ring `l` begins to show? Then the ring before it is drawn there
/// and none of this one.
pub fn covered_by_finer(l: usize, lo: Vec3, hi: Vec3) -> bool {
    l > 0 && lo.abs().max(hi.abs()).max_element() < BLEND_FROM * hand_over(l - 1)
}

/// The width (cm) of a cell of ring `l`.
pub fn cell(l: usize) -> i32 {
    1 << l
}

/// The width (cm) of a chunk of ring `l`.
pub fn chunk_size(l: usize) -> i32 {
    CHUNK * cell(l)
}

/// The first chunk of ring `l`'s window when the camera is at `cam`: the
/// window is `WIDTH` chunks each way from there.
pub fn window(l: usize, cam: DVec3) -> IVec3 {
    let at = (cam / chunk_size(l) as f64).floor().as_ivec3();
    // (On even chunks: whole chunks of the next ring.)
    (at - IVec3::splat(WIDTH / 2) + 1).div_euclid(IVec3::splat(2)) * 2
}

/// Does chunk `chunk` of ring `l` come nearer the camera than where the
/// ring before hands over to this one? If that ring is not loaded there,
/// this one is seen in its place.
pub fn shows_in_place_of_finer(l: usize, chunk: IVec3, cam: DVec3) -> bool {
    let size = chunk_size(l) as f64;
    let lo = chunk.as_dvec3() * size - cam;
    // (How far the box is from the camera along each axis: nothing if the camera is between its sides.)
    let off = lo.max(-(lo + size)).max(DVec3::ZERO);
    l > 0 && (off.max_element() as f32) < hand_over(l - 1)
}

/// Is the column of chunks (cx, cz) in the window whose first chunk is `first`?
pub fn in_window(first: IVec3, cx: i32, cz: i32) -> bool {
    (first.x..first.x + WIDTH).contains(&cx) && (first.z..first.z + WIDTH).contains(&cz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_lies_inside_the_next_and_reaches_its_hand_over() {
        for cam in [DVec3::ZERO, DVec3::new(-9234.5, 7001.2, 46123.9), DVec3::new(127.99, -64.0, 1e6)] {
            for l in 0..RINGS {
                let (lo, size) = (window(l, cam), chunk_size(l) as f64);
                let (lo_cm, hi_cm) = (lo.as_dvec3() * size, (lo + WIDTH).as_dvec3() * size);
                let reach = HAND_OVER as f64 * cell(l) as f64;
                assert!((cam - lo_cm).min_element() >= reach && (hi_cm - cam).min_element() >= reach, "ring {l} does not reach its hand-over");
                if l + 1 < RINGS {
                    let next = window(l + 1, cam);
                    assert!(lo.rem_euclid(IVec3::splat(2)) == IVec3::ZERO, "ring {l} is not on whole chunks of the next");
                    // (In chunks of the next ring: half as many.)
                    let (first, last) = (lo.div_euclid(IVec3::splat(2)), (lo + WIDTH).div_euclid(IVec3::splat(2)));
                    assert!(first.cmpge(next).all() && last.cmple(next + WIDTH).all(), "ring {l} sticks out of ring {}", l + 1);
                }
            }
        }
    }
}
