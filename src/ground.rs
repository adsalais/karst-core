//! How level the land's own ground is, round the camera: the map the
//! light pass tells rock from grass by (`ground_kind` in materials.wgsl).
//!
//! The land's own ground is one material in the octrees
//! (`terrain::LAND`), and which of grass, rock, sand or snow a pixel of
//! it shows is worked out for the pixel. While each cell said it for
//! itself, from the slope across the cell, the border of rock and grass
//! came in blocks of a ring's cells and was elsewhere in the next ring:
//! flying over the mountains, it jumped wherever a ring handed over.
//! Counted on three mountains from 200 m up at 1280 x 720, with no
//! plants, as the pixels more than 24 levels off between two pictures
//! whose rings hand over 10 % apart: 2137, 1793 and 3838 by the cells
//! (read by every ring from one grid of 5.12 m), and 258, 343 and 433
//! with the slope worked out from the land's heights for every pixel
//! of every frame, in the shader.
//!
//! The slope never changes, so it is kept: `levels` maps of `N` by `N`
//! cells round the camera, the first of cells `CELL` wide and each of
//! the others of cells twice as wide as the one before, a byte a cell.
//! The light pass reads the two whose cells are next wider than what it
//! needs and goes from one to the other with the distance, so nothing
//! changes at once where a map ends. That is up to 0.2 ms of light
//! pass over the cells' own word (5.80 for 5.62 from 200 m over a
//! mountain, 6.32 for 6.13 from 60 m, 8.10 for 8.07 from 1500 m up,
//! where the formula took 9.80, 9.97 and 13.27), and the
//! count is 663, 1223 and 1085. Two pictures of one setting are 514,
//! 825 and 561 apart, where they were 126 to 219: the border is where
//! the mesh has the ground, a mesh is not made the same twice, and
//! while the cells said rock or grass the mesher kept every vertex
//! along their border, which it now makes simpler as it does elsewhere
//! (6.66 M triangles for 6.87 M over that mountain, 23.36 M for 23.55 M
//! from the ground). What is left is the border a pixel off, in lines.
//!
//! A cell keeps its place in its map as the camera moves (the map comes
//! round, as crowns.wgsl's does), and only the cells that come into a
//! map are made: here, on a thread of its own, from the land's heights
//! (`terrain::wide_height`), which are written nowhere else. The cells
//! at a map's edge count for nothing in the picture, so one that is a
//! frame late does not show.

use crate::terrain;
use glam::{DVec3, IVec2};
use std::sync::mpsc;

/// The cells each way of each map, and how wide the first map's are (cm).
/// Powers of two both: a cell of one map is four of the map before, and
/// the land's noises are nothing at its corners once they are no wider
/// than it (`terrain::height`).
pub const N: i32 = 512;
pub const CELL: i32 = 256;
/// How far from the camera, along x or z, the first map is read (cm):
/// to where the camera's own cell may leave it a cell short, less the
/// two cells and a half that are read beyond a place
/// (`ground_level_in` in materials.wgsl).
pub const REACH: i32 = (N / 2 - 4) * CELL;

/// How many maps there are: the last reaches as far as the window of the last ring ever does. (Asked before the rings are first
/// made wider or narrower: ten, unless `--rings` asks for a last ring wider than any by name.)
pub fn levels() -> u32 {
    levels_to(crate::rings::farthest())
}

/// And how many for the last to reach `far` (cm).
fn levels_to(far: i64) -> u32 {
    1 + (0..).find(|&k| (REACH as i64) << k >= far).unwrap()
}

/// Some cells of a map as the graphics card takes them: of which map,
/// from which cell and how many each way, and how level each is (255:
/// flat), row after row.
pub struct Patch {
    pub level: u32,
    pub at: [u32; 2],
    pub size: [u32; 2],
    pub cells: Vec<u8>,
}

/// What the thread sends back: cells, or that it has made all there was to make for the place it was last told.
enum Made {
    Cells(Patch),
    All(u64),
}

/// The maps as the game holds them: the thread that makes them is told where the camera is, and gives back what it made.
pub struct Map {
    to: mpsc::Sender<(u64, IVec2)>,
    from: mpsc::Receiver<Made>,
    /// The cell of the first map the camera was in when the thread was last told, how many times it was told, and how many of those it has answered in full.
    told: Option<IVec2>,
    times: u64,
    answered: u64,
}

impl Map {
    pub fn new(levels: u32) -> Map {
        let (to, asked) = mpsc::channel();
        let (made, from) = mpsc::channel();
        std::thread::Builder::new().name("ground".into()).spawn(move || make(levels, asked, made)).expect("start the ground map's thread");
        Map { to, from, told: None, times: 0, answered: 0 }
    }

    /// Tells the thread where the camera is, if it has come into another
    /// cell, and gives the cells made since the last time.
    pub fn follow(&mut self, eye: DVec3) -> Vec<Patch> {
        let at = IVec2::new(eye.x.floor() as i32, eye.z.floor() as i32);
        let cell = at.div_euclid(IVec2::splat(CELL));
        if self.told != Some(cell) {
            self.told = Some(cell);
            self.times += 1;
            self.to.send((self.times, at)).expect("the ground map's thread is there");
        }
        let mut patches = Vec::new();
        for made in self.from.try_iter() {
            match made {
                Made::Cells(patch) => patches.push(patch),
                Made::All(time) => self.answered = time,
            }
        }
        patches
    }

    /// Whether the maps are whole for where the camera is: nothing asked for is still to come.
    pub fn whole(&self) -> bool {
        self.answered == self.times
    }
}

/// The thread: for each place it is told, makes the cells that came
/// into each map, the widest map first. A place told while it was at
/// work on another is gone to straight from where it is.
fn make(levels: u32, asked: mpsc::Receiver<(u64, IVec2)>, made: mpsc::Sender<Made>) {
    let mut held: Vec<Option<IVec2>> = vec![None; levels as usize];
    while let Ok(mut told) = asked.recv() {
        while let Ok(later) = asked.try_recv() {
            told = later;
        }
        let (time, eye) = told;
        for level in (0..levels).rev() {
            let middle = eye.div_euclid(IVec2::splat(CELL << level));
            for (from, size) in come_in(held[level as usize], middle) {
                let cells = level_of(level, from, size);
                for patch in in_the_map(level, from, size, &cells) {
                    if made.send(Made::Cells(patch)).is_err() {
                        return;
                    }
                }
            }
            held[level as usize] = Some(middle);
        }
        if made.send(Made::All(time)).is_err() {
            return;
        }
    }
}

/// The cells that are in the map round `middle` and were not in the one
/// round `was`: the whole map, or the rows and the columns that came
/// into it (where a row and a column cross, in both), each as its first
/// cell and how many each way. A map holds the `N` cells each way from
/// half of `N` before its middle.
fn come_in(was: Option<IVec2>, middle: IVec2) -> Vec<(IVec2, IVec2)> {
    let first = middle - N / 2;
    let Some(by) = was.map(|was| middle - was).filter(|by| by.abs().max_element() < N) else {
        return vec![(first, IVec2::splat(N))];
    };
    let mut out = Vec::new();
    if by.x != 0 {
        out.push((IVec2::new(if by.x > 0 { first.x + N - by.x } else { first.x }, first.y), IVec2::new(by.x.abs(), N)));
    }
    if by.y != 0 {
        out.push((IVec2::new(first.x, if by.y > 0 { first.y + N - by.y } else { first.y }), IVec2::new(N, by.y.abs())));
    }
    out
}

/// How level the land is in each of `size` cells of map `level` from
/// cell `from`, row after row: the y of the normal of the plane through
/// the cell's four corners, 255 for flat.
fn level_of(level: u32, from: IVec2, size: IVec2) -> Vec<u8> {
    let cell = CELL << level;
    let wide = size.x + 1;
    let heights: Vec<f32> = (0..wide * (size.y + 1)).map(|i| terrain::wide_height((from.x + i % wide) * cell, (from.y + i / wide) * cell)).collect();
    (0..size.x * size.y)
        .map(|i| {
            let corner = |dx: i32, dz: i32| heights[(i % size.x + dx + wide * (i / size.x + dz)) as usize];
            let (a, b, c, d) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
            let (along_x, along_z) = ((b + d - a - c) * 0.5, (c + d - a - b) * 0.5);
            let cell = cell as f32;
            (cell / (along_x * along_x + along_z * along_z + cell * cell).sqrt() * 255.0).round() as u8
        })
        .collect()
}

/// `cells`, the `size` cells from `from`, as they lie in the map: a
/// cell's place there is its number in the world, less the whole maps
/// before it, so they are in up to four pieces, where the map comes round.
fn in_the_map(level: u32, from: IVec2, size: IVec2, cells: &[u8]) -> Vec<Patch> {
    // (Along one axis: where each piece begins among the cells, where in the map, and how long it is.)
    let pieces = |from: i32, size: i32| {
        let at = from & (N - 1);
        let first = size.min(N - at);
        [(0, at, first), (first, 0, size - first)].into_iter().filter(|piece| piece.2 > 0)
    };
    let mut out = Vec::new();
    for (z0, at_z, high) in pieces(from.y, size.y) {
        for (x0, at_x, wide) in pieces(from.x, size.x) {
            let rows = (z0..z0 + high).flat_map(|z| &cells[(x0 + z * size.x) as usize..(x0 + wide + z * size.x) as usize]);
            out.push(Patch { level, at: [at_x as u32, at_z as u32], size: [wide as u32, high as u32], cells: rows.copied().collect() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wherever the camera goes, by a cell or by more than a map, every
    /// cell of the map is the one of the world that belongs at its place.
    #[test]
    fn the_map_holds_the_cells_round_the_camera() {
        // (What each place of the map holds: the cell's number in the world, written where `in_the_map` puts it.)
        let mut map = vec![IVec2::MAX; (N * N) as usize];
        let mut was = None;
        for middle in [IVec2::new(3, -7), IVec2::new(4, -7), IVec2::new(1, -2), IVec2::new(-300, 250), IVec2::new(-300, 251), IVec2::new(5000, -9000), IVec2::new(5000 - N + 1, -9000 + N - 1)] {
            for (from, size) in come_in(was, middle) {
                // (A cell's low byte stands for it; the whole number is kept beside.)
                let cells: Vec<u8> = (0..size.x * size.y).map(|i| ((from.x + i % size.x) ^ (from.y + i / size.x) * 31) as u8).collect();
                let mut covered = 0;
                for patch in in_the_map(0, from, size, &cells) {
                    for (i, &cell) in patch.cells.iter().enumerate() {
                        let at = IVec2::new(patch.at[0] as i32 + i as i32 % patch.size[0] as i32, patch.at[1] as i32 + i as i32 / patch.size[0] as i32);
                        assert!(at.x < N && at.y < N, "a piece goes past the map's end");
                        // (The cell of the world that has this place, of those in the map round `middle`.)
                        let world = middle + ((at - middle + N / 2) & (N - 1)) - N / 2;
                        assert_eq!(cell, (world.x ^ world.y * 31) as u8, "the cell at {at} is not the world's {world}");
                        map[(at.x + N * at.y) as usize] = world;
                        covered += 1;
                    }
                }
                assert_eq!(covered, size.x * size.y);
            }
            was = Some(middle);
            for (i, &world) in map.iter().enumerate() {
                let at = IVec2::new(i as i32 % N, i as i32 / N);
                assert_eq!(world, middle + ((at - middle + N / 2) & (N - 1)) - N / 2, "after going to {middle}, the place {at} holds a cell that is not in the map");
            }
        }
    }

    /// The thread's maps, as the graphics card would hold them after
    /// each place the camera goes to (a step, a few cells, further than
    /// a map is wide), are the land round that place and nothing else.
    #[test]
    fn the_thread_keeps_the_maps_round_the_camera() {
        const LEVELS: u32 = 2;
        let mut map = Map::new(LEVELS);
        let mut held = vec![0u8; (LEVELS as i32 * N * N) as usize];
        for eye in [DVec3::new(-9_200.5, 0.0, 46_100.25), DVec3::new(-8_900.0, 50.0, 46_100.25), DVec3::new(-12_000.0, 0.0, 49_000.0), DVec3::new(250_000.0, 0.0, -180_000.0)] {
            let started = std::time::Instant::now();
            loop {
                for patch in map.follow(eye) {
                    for (i, &cell) in patch.cells.iter().enumerate() {
                        let (x, z) = (patch.at[0] as i32 + i as i32 % patch.size[0] as i32, patch.at[1] as i32 + i as i32 / patch.size[0] as i32);
                        held[(x + N * (z + N * patch.level as i32)) as usize] = cell;
                    }
                }
                if map.whole() {
                    break;
                }
                assert!(started.elapsed().as_secs() < 60, "the maps were never whole");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            for level in 0..LEVELS {
                let middle = IVec2::new(eye.x.floor() as i32, eye.z.floor() as i32).div_euclid(IVec2::splat(CELL << level));
                let wanted = level_of(level, middle - N / 2, IVec2::splat(N));
                for (i, &cell) in wanted.iter().enumerate() {
                    let world = middle - N / 2 + IVec2::new(i as i32 % N, i as i32 / N);
                    let at = world & (N - 1);
                    assert_eq!(held[(at.x + N * (at.y + N * level as i32)) as usize], cell, "map {level}, the world's cell {world}, with the camera at {eye}");
                }
            }
        }
    }

    /// As many maps as it takes for the last to reach where the last ring's window ends, and no more.
    #[test]
    fn a_map_is_as_many_levels_as_the_rings_reach() {
        for width in [28, 36, 44, 60] {
            let far = width / 2 * crate::rings::chunk_size(crate::rings::RINGS - 1) as i64;
            let levels = levels_to(far);
            assert!((REACH as i64) << (levels - 1) >= far && ((REACH as i64) << (levels - 2)) < far, "{levels} maps for windows {width} chunks wide");
        }
    }
}
