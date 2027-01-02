//! The rivers of a generated world, from the cells of the store (`world_store::streams`): the ground shaped to
//! their water, and the mesh of the water itself.
//!
//! world-builder has laid each river on the floor of its valley, carved the ground to it, and written down its
//! water on cells of 2.56 m and on wider ones. A cell tells how far it is from the middle of the river and how wide
//! that is. Both change evenly, so the shore is found between the cells, wherever a ring asks (`Rivers::shape`).
//!
//! The water is drawn as the cells are, each a piece of its surface (`mesh`), on wider cells the further
//! off, none much wider than a pixel. Those tell how much of them is water, and as much of it is drawn: a river thins
//! out with distance, and never ends or begins at once.
//!
//! Each cell tells how long the water takes to it (`time`): the patterns drawn on the water (river_seen.wgsl)
//! go by that, and so move just as fast as it does and stretch where it speeds up.

use crate::world::detail::down;
use crate::world::atlas::Atlas;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use world_store::streams::{BANK, Cell, FINEST, INLAND, Spot, WIDEST, deep};
use world_store::tiles::SIDE;

/// The patterns on the water come again after this long (s). (`TURN` in river_seen.wgsl.)
const TURN: f32 = 64.0;
/// Tiles that are kept: of 100 KB each, but most have no river and take nothing.
const KEPT: usize = 6000;
const KEPT_WET: usize = 700;

type Tile = Option<Arc<[Cell]>>;
/// What the store holds of some rivers, by the tile it is kept in.
pub type Lines = HashMap<(u32, usize, usize), Vec<Vec<Spot>>>;

/// The tiles read so far, each with when it was last asked for.
#[derive(Default)]
pub struct Read(Mutex<(u64, HashMap<(u32, [i64; 2]), (u64, Tile)>)>);

/// The rivers of some tiles.
pub struct Rivers {
    level: u32,
    /// The first tile, and how many there are to a row.
    first: [i64; 2],
    wide: usize,
    tiles: Vec<Tile>,
}

/// What a river does to a place.
#[derive(Clone, Copy, Default)]
pub struct Shaped {
    /// How high the ground is (m), and the river's water, if the place is in it.
    pub ground: f32,
    pub water: Option<f32>,
    /// How rocky it is there.
    pub rocky: f32,
    pub rock: bool,
    /// Whether it is sand and gravel that the river left.
    pub bar: bool,
    /// How dry the bed is.
    pub dry: f32,
}

impl Shaped {
    /// The same where the wind has blown dunes over it, `lie` high without the river: they lie over dry beds.
    pub fn buried(mut self, lie: f32, dunes: f32) -> Shaped {
        let under = self.dry * ramp(0.4, 0.9, dunes);
        if under > 0.0 {
            self.ground = mix(self.ground, lie, under);
            (self.rock, self.bar) = (self.rock && under < 0.5, self.bar && under < 0.5);
        }
        self
    }
}

/// How far the water of a river lies under what its cells tell, where it dries up (m): it sinks into its bed, and is gone at a dryness of 1.
fn sunk(dry: f32, half: f32) -> f32 {
    dry * (1.3 * deep(half) + 0.4)
}

/// The corner of a piece of water, as the graphics card is given it (river_seen.wgsl): its place from
/// `Streams::origin` and half the river's width (cm); the way aside (x, z), how long the water takes to here (s) and its speed
/// (cm/s); how white it is, how much it falls, how much it goes down for each cm; how far aside it is (cm), and how much of it is water; how far it has
/// become the lake it runs into.
pub type Corner = [f32; 14];

fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A number from 0 to 1 for two whole ones.
fn lot(i: i64, j: i64, kind: u64) -> f32 {
    let mut w = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ kind.wrapping_mul(0x1656_67B1_9E37_79F9);
    w = (w ^ (w >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    w = (w ^ (w >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((w ^ (w >> 31)) >> 40) as f32 / (1u32 << 24) as f32
}

/// A smooth noise over the map, 0 to 1, with bumps `wide` m wide.
fn noise(at: [f64; 2], wide: f64, kind: u64) -> f32 {
    let [(i, f), (j, g)] = at.map(|v| (down(v / wide), (v / wide - down(v / wide)) as f32));
    let (i, j) = (i as i64, j as i64);
    let [f, g] = [f, g].map(|t| t * t * (3.0 - 2.0 * t));
    mix(mix(lot(i, j, kind), lot(i + 1, j, kind), f), mix(lot(i, j + 1, kind), lot(i + 1, j + 1, kind), f), g)
}


/// How deep it is `off` m from the shore (less than 0), in a river that wide. `inside`: how much that side is the inner one of a bend, -1 to 1: the
/// water digs along the outer one.
fn bed(off: f32, half: f32, inside: f32, rocky: f32) -> f32 {
    let into = (1.0 + off / half).clamp(0.0, 1.0);
    let slopes = 1.0 - into * into;
    // (Along the outer side the deep begins at the bank, along the inner one it is far out.)
    let slopes = if inside < 0.0 { mix(slopes, 1.0 - into * into * into * into, -inside) } else { mix(slopes, slopes * slopes, inside) };
    deep(half) * slopes * (1.0 - 0.45 * inside) * (1.0 - 0.35 * rocky)
}

/// From which share of the lake on a river is drawn as that (`Cell::sea`), to which it is all that.
const BECOMES: [f32; 2] = [0.25, 0.85];

/// How far past its shore the water of a river is drawn (m), by half its width. (river_seen.wgsl reckons back from it.)
fn past(half: f32) -> f32 {
    (0.32 * half).min(5.0) + 0.4
}

/// Where a river parts into threads: how deep the water is at a place in its bed (m, less than 0 on the banks between), and whether that is gravel.
fn threads(place: [f64; 2], [aside, half, braid]: [f32; 3], [large, small]: [f32; 2]) -> (f32, bool) {
    // (Each winds from one side to the other by a noise, so they part and meet again. A thread is where it is about 0.)
    let mut deep = -0.32f32;
    for (k, (long, wide)) in [(9.0, 0.17), (7.0, 0.12), (5.6, 0.085), (4.4, 0.06)].into_iter().enumerate() {
        let long = long * 24.0f64;
        // (By wide noises alone: with narrower ones it came round on itself, in rings.)
        let winds = 2.3 * (0.88 * noise(place, long, 81 + k as u64) + 0.12 * noise(place, 0.4 * long, 91 + k as u64) - 0.5);
        let from = (aside - winds * half).abs();
        let wide = (wide * half + 0.9) * (1.0 + 0.7 * large);
        // (As shallow as it is narrow: with steep sides they were ditches.)
        deep = deep.max((0.16 + 0.085 * wide.min(13.0)) * (1.15 - 0.95 * from / wide - 0.2 * (from / wide) * (from / wide)));
    }
    let deep = deep.max(-0.24 - 0.10 * braid) + 0.30 * (noise(place, 19.0, 97) - 0.5) + 0.12 * large + 0.08 * small;
    // (Its outermost banks go over into the shore.)
    (deep, deep < 0.25)
}

fn side(level: u32) -> f64 {
    (1u64 << level) as f64 * 0.01
}

impl Read {
    /// The rivers in the tiles of a level from `first` on.
    pub fn tiles(&self, atlas: &Atlas, level: u32, first: [i64; 2], size: [usize; 2]) -> Rivers {
        let places = || (0..size[0] * size[1]).map(|k| (level, [first[0] + (k % size[0]) as i64, first[1] + (k / size[0]) as i64]));
        let mut tiles: Vec<Option<Tile>> = {
            let mut held = self.0.lock().unwrap();
            let (clock, had) = &mut *held;
            *clock += 1;
            places().map(|at| had.get_mut(&at).map(|tile| { tile.0 = *clock; tile.1.clone() })).collect()
        };
        // (Outside the lock: others may ask for other tiles meanwhile.)
        let (mut read, mut lines) = (Vec::new(), Lines::new());
        for (tile, at) in tiles.iter_mut().zip(places()) {
            if tile.is_none() {
                let new: Tile = atlas.streams_of(at.0, at.1, &mut lines).map(Into::into);
                read.push((at, new.clone()));
                *tile = Some(new);
            }
        }
        if !read.is_empty() {
            let mut held = self.0.lock().unwrap();
            let (clock, had) = &mut *held;
            let now = *clock;
            read.into_iter().for_each(|(at, tile)| { had.insert(at, (now, tile)); });
            let wet = had.values().filter(|t| t.1.is_some()).count();
            if had.len() > KEPT || wet > KEPT_WET {
                // (Half of them at once, the longest unused first: to look for the oldest each time takes longer than to read it.)
                let mut ages: Vec<u64> = had.values().filter(|t| wet <= KEPT_WET || t.1.is_some()).map(|t| t.0).collect();
                let middle = ages.len() / 2;
                let old = *ages.select_nth_unstable(middle).1;
                had.retain(|_, t| t.0 > old || t.0 == now || wet > KEPT_WET && had_dry(&t.1));
            }
        }
        Rivers { level, first, wide: size[0], tiles: tiles.into_iter().map(Option::unwrap).collect() }
    }

    /// Those that a box of the map (m from its south-west corner) needs, for a ring whose cells are `cell` m wide.
    pub fn near(&self, atlas: &Atlas, lo: [f64; 2], hi: [f64; 2], cell: f32) -> Rivers {
        let level = ((cell * 100.0).max(1.0) as u32).ilog2().clamp(FINEST, WIDEST);
        let h = side(level);
        let tile = |v: f64, cells: f64| down((v / h + cells) / SIDE as f64) as i64;
        let first = lo.map(|v| tile(v, -2.0));
        let last = hi.map(|v| tile(v, 2.0));
        self.tiles(atlas, level, first, [0, 1].map(|a| (last[a] - first[a] + 1) as usize))
    }
}

fn had_dry(tile: &Tile) -> bool {
    tile.is_none()
}

/// Is a cell of the same river as another, some cells off? (Of another one the time is quite another.)
fn same(a: &Cell, b: &Cell, level: u32) -> bool {
    let near = side(level) as f32;
    b.is_there() && (a.aside - b.aside).abs() <= 3.0 * near && (a.time - b.time).abs() <= 14.0 * near + 8.0
}

impl Rivers {
    /// Are there any?
    pub fn any(&self) -> bool {
        self.tiles.iter().any(Option::is_some)
    }

    /// The tile that lies so many tiles east and north of the map's south-west corner.
    fn tile(&self, east: i64, north: i64) -> Option<&Arc<[Cell]>> {
        let (i, j) = (east - self.first[0], north - self.first[1]);
        if i < 0 || j < 0 || i as usize >= self.wide {
            return None;
        }
        self.tiles.get(j as usize * self.wide + i as usize)?.as_ref()
    }

    /// The cell at a place of the level, counted from the map's south-west corner.
    fn cell(&self, [east, north]: [i64; 2]) -> Option<&Cell> {
        let of = [east, north].map(|v| v.div_euclid(SIDE as i64));
        let tile = self.tile(of[0], of[1])?;
        let at = [east, north].map(|v| v.rem_euclid(SIDE as i64) as usize);
        Some(&tile[at[1] * SIDE + at[0]]).filter(|cell| cell.is_there())
    }

    /// The ground at a place (m), `ground` high without a river, in a ring whose cells are `cell` m wide.
    /// `lake`: how high a lake or the sea stands there, less than `ground` where there is none.
    pub fn shape(&self, place: [f64; 2], ground: f32, lake: f32, cell: f32) -> Shaped {
        let mut out = Shaped { ground, ..Shaped::default() };
        let h = side(self.level);
        let [(i, f), (j, g)] = place.map(|v| (down(v / h) as i64, (v / h - down(v / h)) as f32));
        let weights = |f: f32| [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f];
        // (Most of the land has no river in its tile, nor in one beside.)
        let of = |v: i64| (v - 1).div_euclid(SIDE as i64)..=(v + 1).div_euclid(SIDE as i64);
        if of(j).all(|j| of(i).all(|i| self.tile(i, j).is_none())) {
            return out;
        }
        let (across, down) = (weights(f), weights(g));
        // The cells round the place: how far off the water is, how high it stands, how wide it is, how rocky beside, whether that is the inside of a bend, and how far it is a lake.
        let cells: [Option<&Cell>; 9] = std::array::from_fn(|n| self.cell([i - 1 + n as i64 % 3, j - 1 + n as i64 / 3]));
        let weight = |n: usize| across[n % 3] * down[n / 3];
        let there = || cells.iter().enumerate().filter_map(|(n, c)| c.map(|c| (weight(n), c)));
        // (Most places with cells are so far off that the river has no say there, `hold`: those need no more than that.)
        let [all, far, half] = there().fold([0.0f32; 3], |[all, far, half], (weight, c)| [all + weight, far + weight * c.off(), half + weight * c.half]);
        if all < 1e-3 || 2.0 * (half / all) <= cell || far / all >= 0.92 * BANK {
            return out;
        }
        let (mut all, mut sum) = (0.0f32, [0.0f32; 11]);
        for (weight, c) in there() {
            all += weight;
            let told = [c.off(), c.level, c.half, c.rocky, c.bend * (c.aside / (0.4 * c.half)).clamp(-1.0, 1.0), c.sea, c.braid, c.aside, c.falls, c.dry, c.isle().max(-INLAND)];
            sum.iter_mut().zip(told).for_each(|(s, v)| *s += weight * v);
        }
        // (A river narrower than the ring's cells is not in its ground: its water lies over it.)
        let [far, level, half, rocky, inside, sea, braid, aside, falls, dry, isle] = sum.map(|s| s / all);
        // Its islands stand over the water, the larger ones as high as land that is flooded now and then. (The ground of 41 m hardly tells of them.)
        let ground = if isle > 0.0 {
            ground.max(level + ramp(0.5, INLAND, isle) * (0.5 + 1.9 * noise(place, 64.0, 111) + 0.5 * noise(place, 17.0, 112)))
        } else {
            ground
        };
        // How much the river has a say: nothing at the end of its cells, and where it has become a lake.
        let hold = (1.0 - ramp(0.5 * BANK, 0.92 * BANK, far)) * ramp(0.0, 0.3, all) * (1.0 - ramp(0.6, 0.97, sea));
        // (Banks are no straight lines: the way to the water is taken a little longer here and shorter there.)
        let uneven = |wide: f64, kind| (noise(place, wide, kind) - 0.5) * (1.0 - ramp(0.25, 0.6, cell / wide as f32));
        let (broad, large, small, least) = (uneven(26.0, 14), uneven(7.0, 11), uneven(2.3, 12), uneven(0.8, 13));
        // (Down a wall it keeps together: with edges as torn as those of a brook it was lost among the rocks.)
        let tame = 1.0 - 0.75 * ramp(0.1, 0.5, falls);
        // (No more than the water is drawn past its shore.)
        // (And small bays and points along the calm ones, or their edge was one drawn line. The middle stays as deep as it was.)
        let bays = broad * (0.62 * half).min(9.0) + (1.25 * large + 0.55 * small) * half.min(3.0) + 0.18 * least;
        let off = far + tame * bays.max(-0.9 * past(half)) * ramp(-0.9 * half, -0.35 * half, far) + tame * rocky * (1.6 * large + 1.3 * small + 0.5 * least) * ramp(-0.3, 1.5, far);
        // In rapids stones stand in the bed, some of them out of the water. (In heaps, with clear water between.)
        let stones = if rocky > 0.25 && falls < 0.5 && off < 0.5 && cell < 1.0 {
            let there = ramp(0.25, 0.7, rocky) * ramp(0.32, 0.6, 0.6 * noise(place, 9.0, 61) + 0.4 * noise(place, 21.0, 62));
            let (block, stone) = (noise(place, 1.9, 63), noise(place, 0.85, 64));
            (1.0 - ramp(0.1, 0.5, falls)) * there * ((deep(half) * 0.65 + 0.45) * ramp(0.60, 0.80, block + 0.12 * (stone - 0.5)) + 0.22 * ramp(0.55, 0.8, stone)) * (1.0 - ramp(0.3, 1.0, cell))
        } else {
            0.0
        };
        // (Where it falls the rock lies well behind it: cells that are wider than the water is deep came through it.)
        // (By how steep the water itself is, too: between two falls down one wall it slid on under a skin of rock.)
        let lean = |f: f32| [f - 1.0, 1.0 - 2.0 * f, f];
        let steep = {
            let (east, north) = (lean(f), lean(g));
            let (mut e, mut n) = (0.0f32, 0.0f32);
            for q in 0..9usize {
                let Some(c) = cells[q] else { continue };
                e += east[q % 3] * down[q / 3] * (c.level - level);
                n += across[q % 3] * north[q / 3] * (c.level - level);
            }
            (e * e + n * n).sqrt() / h as f32
        };
        let behind = (ramp(0.1, 0.6, falls) * (0.9 + 1.6 * cell.min(3.0))).max(ramp(0.2, 0.7, steep) * (0.5 + (0.4 + 0.9 * steep.min(3.0)) * cell.min(3.0))) * ramp(0.4, -1.2, off);
        let mut floor = level - bed(off, half, inside, rocky) + stones - behind;
        // A dry bed is shallow and uneven, sand and gravel in long banks.
        if dry > 0.0 {
            let banks = 0.55 * (noise(place, 23.0, 101) - 0.5) + 0.30 * (noise(place, 8.0, 102) - 0.5);
            floor += dry * (1.0 - ramp(0.1, 0.5, falls)) * (0.30 * bed(off, half, inside, rocky) + banks * deep(half).min(1.2)) * ramp(0.0, -1.5, off);
        }
        // Banks of gravel between its threads, or marsh that the tide floods, where it nears the sea.
        let mut left = None;
        if braid > 0.05 && off < 0.0 {
            let (deep, bank) = threads(place, [aside, half, braid], [large, small]);
            floor = mix(floor, level - deep, ramp(0.05, 0.35, braid));
            left = (bank && braid > 0.2).then_some(true);
        }
        let marsh = ramp(0.02, 0.12, sea) * (1.0 - ramp(0.5, 0.75, sea)) * (1.0 - ramp(0.05, 0.3, rocky)) * ramp(9.0, 16.0, half);
        if marsh > 0.0 && off < 0.0 {
            // (On the inside of its bends, and where the noise says, as far as half way out.)
            // (From its banks alone: an island would bring it half way over.)
            // (And no further than so many metres: in the widest mouths it ran out into the water as a long strip.)
            let out = (half - aside.abs()) / half.min(55.0) - 0.55 * ramp(-0.15, 0.5, inside + 1.3 * (noise(place, 190.0, 71) - 0.5)) + 0.12 * broad;
            let there = marsh * (1.0 - ramp(-0.10, 0.02, out));
            if there > 0.0 {
                // Creeks part it into islands, that are as high as the tide.
                let bent = [0, 1].map(|a| place[a] + 13.0 * (noise(place, 24.0, 72 + a as u64) - 0.5) as f64);
                let creek = ((noise(bent, 27.0, 74) - 0.5).abs() * 27.0).min((noise(bent, 12.0, 75) - 0.5).abs() * 18.0 + 0.8);
                let island = ramp(1.1, 2.3, creek + 1.5 * small) * (1.0 - ramp(-0.30, -0.12, out));
                let mud = level + mix(0.05, -0.35, ramp(-0.2, 0.0, out)) - 0.5 * (1.0 - ramp(0.2, 1.1, creek));
                floor = mix(floor, mix(mud, level + 0.42 + 0.12 * large, island), there);
                left = if there > 0.5 { Some(island < 0.4) } else { left };
            }
        }
        let mut shaped = ground;
        // Where the ground is lower than the water, a bank holds it.
        let bank = if off < 0.0 { floor } else { level + (0.2 * off).min(0.25) };
        // (But none in the lake that it runs into.)
        let drowned = lake > ground;
        if !drowned {
            shaped = shaped.max(bank);
        }
        // How steep the bank is: undercut on the outside of a bend, hardly one on the inside, and between them now this, now that.
        let steep = (0.62 * noise(place, 47.0, 43) + 0.38 * noise(place, 17.0, 44) - 0.65 * inside + 1.2 * rocky).clamp(0.0, 1.0);
        let steep = ramp(0.34, 0.66, steep);
        // Where it is higher, it is cut. (Not along one line: here the slope comes down to the water, there it stands back behind level ground, and small gullies and slumps
        // part it. A crest as far from the water all along looked like the edge of a road.)
        let back = (1.0 - rocky) * (9.0 * ramp(0.42, 0.78, 0.7 * noise(place, 74.0, 47) + 0.3 * noise(place, 27.0, 48)) + 2.6 * noise(place, 9.0, 49) * (1.0 - ramp(1.5, 5.0, cell)));
        let rise = |off: f32| {
            let off = off.max(0.0) - back * ramp(0.4, 1.0 + 1.8 * back, off);
            let calm = mix(0.055 * off + 0.010 * off * off, 0.12 * off + mix(0.55, 1.5, ramp(0.35, 0.7, noise(place, 13.0, 50))) * (off - 0.6).max(0.0), steep);
            mix(calm, off * mix(0.30, 1.25, ramp(0.35, 0.7, 0.6 * noise(place, 29.0, 45) + 0.4 * noise(place, 11.0, 46))) * (1.0 + 0.05 * off), rocky)
        };
        let cut = shaped - level - rise((off - 1.3).max(0.0));
        shaped = if off < 0.0 {
            shaped.min(floor)
        } else {
            // (Its edge is worn round, the more the higher it is.)
            let (a, b) = (shaped, level + rise(off));
            let soft = (0.35 * (shaped - level).max(0.0)).min(1.6) * (1.0 - rocky) * ramp(0.0, 1.5, off);
            let t = (0.5 + 0.5 * (a - b) / soft.max(1e-3)).clamp(0.0, 1.0);
            mix(a, b, t) - soft * t * (1.0 - t)
        };
        // (What is cut deep is cut into rock.)
        let wall = ramp(0.5, 2.0, cut) * rocky;
        // (Calm rivers have grass down to the water, and a bare bank only where they cut into a slope. And rocks do not line a river evenly.)
        let lined = 0.5 * noise(place, 23.0, 41) + 0.5 * noise(place, 9.0, 42);
        let bare = 0.9 * ramp(mix(1.6, 0.6, rocky), mix(3.5, 2.4, rocky), cut) * mix(ramp(0.35, 0.6, lined), 1.0, rocky);
        out.rocky = bare.max(wall).max(rocky * (1.0 - ramp(mix(-1.5, 4.5, lined), mix(0.8, 10.0, lined), off))) * hold;
        // (On a wall no less than so much, or there is grass in the middle of it.)
        // (Between bare and grown there are few islands: they looked like the leaves of water lilies.)
        out.rocky = mix(ramp(0.2, 0.7, out.rocky), out.rocky, rocky);
        out.rock = out.rocky + (0.7 * large + 0.6 * small + 0.4 * least).max(mix(-1.0, -0.3, wall)) * ramp(0.1, 0.4, out.rocky) > 0.45;
        // (No grass on the stones in the water, nor where it falls or has undercut the bank.)
        out.rock |= hold > 0.3 && (stones > 0.05 || rocky > 0.25 && off < 0.2 || falls > 0.15 && off < 3.5 || rocky > 0.35 && off < 0.4 + 1.6 * (lined + 0.6 * small));
        // Where it runs slowly, a river leaves what it carries: bars of sand and gravel along its sides, bare when the water is low. The most inside its bends,
        // and in the valleys of the mountains, where it carries more than it can.
        let calm = 1.0 - ramp(0.35, 0.75, rocky);
        let wide = (0.60 * half + 1.0 + 2.5 * rocky).min(15.0) * (1.0 + 0.6 * inside);
        if let Some(bank) = left {
            // (Not where the river ends: there the edges of its cells showed.)
            (out.bar, out.rock) = (bank && hold > 0.5, false);
        } else if calm > 0.0 && !drowned && (-1.6 * half..BANK).contains(&off) {
            // (Longer ones in wide rivers. The noises are of fixed widths, or a bar would change as the river gets wider.)
            let long = 0.65 * noise(place, 83.0, 31) + 0.35 * noise(place, 31.0, 32) - 0.5 + 0.40 * inside + 0.25 * ramp(0.05, 0.35, rocky);
            // (They thin out toward their ends.)
            // (None in its mouth: there the lake makes the shore.)
            let bar = calm * ramp(0.03, 0.15, long) * (1.0 - ramp(0.05, 0.35, sea));
            let wide = wide * ramp(0.02, 0.34, long);
            if bar > 0.0 {
                // From under the water up to a hand or two over it, and out over the bank.
                let floor = level - bed(off.min(0.0), half, inside, rocky);
                // (By no more than so many metres: in the widest rivers they filled a third of the bed.)
                let top = floor + (level + 0.27 + 0.10 * large - floor) * ramp(-0.95, -0.15, off / half.min(34.0));
                // (It goes down again behind: cut off at the water's edge, it ended in a step where the land is lower.)
                shaped = mix(shaped, shaped.max(top - 0.3 * off.max(0.0)), bar);
                out.bar = bar * hold * ramp(wide, 0.0, off + 2.0 * large + 1.2 * small + 0.6 * least) > 0.4 && shaped < level + 0.9;
                out.rock &= !out.bar;
            }
        }
        if dry > 0.5 && off < 0.3 + 0.8 * large && !out.rock {
            out.bar = hold > 0.5;
        }
        out.dry = dry;
        out.ground = mix(ground, shaped, hold);
        let water = level - sunk(dry, half);
        out.water = (off < 0.0 && dry < 0.99 && water > out.ground).then_some(water);
        out
    }

    /// How far from its shore a place is, and half the width of the river (m), if one is near.
    pub fn off(&self, place: [f64; 2]) -> Option<(f32, f32)> {
        let h = side(self.level);
        let [(i, f), (j, g)] = place.map(|v| (down(v / h) as i64, (v / h - down(v / h)) as f32));
        let weights = |f: f32| [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f];
        let (across, down) = (weights(f), weights(g));
        // (Where there are no cells it is further than they reach.)
        let (mut off, mut half, mut all) = (0.0f32, 0.0f32, 0.0f32);
        for n in 0..9 {
            let weight = across[n as usize % 3] * down[n as usize / 3];
            match self.cell([i - 1 + n % 3, j - 1 + n / 3]) {
                Some(c) => (off, half, all) = (off + weight * c.off(), half + weight * c.half, all + weight),
                None => off += weight * (BANK + 1.9 * h as f32),
            }
        }
        (all > 0.0).then(|| (off, half / all))
    }

    /// How far the river at a place has become the lake or the sea that it runs into, from 0 to 1; 1 without a river.
    pub fn ends(&self, place: [f64; 2]) -> f32 {
        self.cell(place.map(|v| (v / side(self.level)).floor() as i64)).map_or(1.0, |c| ramp(mix(BECOMES[0], BECOMES[1], 0.6), BECOMES[1], c.sea))
    }

    /// How much a place is in the valley of a river that has water, from 0 to 1, from the widest cells. (As far as those reach.)
    pub fn valley(&self, place: [f64; 2]) -> f32 {
        let h = side(self.level);
        let [(i, f), (j, g)] = place.map(|v| (down(v / h) as i64, (v / h - down(v / h)) as f32));
        let weights = |f: f32| [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f];
        let (across, down) = (weights(f), weights(g));
        const FAR: f32 = 300.0;
        let off: f32 = (0..9).map(|n| {
            let cell = self.cell([i - 1 + n % 3, j - 1 + n / 3]);
            across[n as usize % 3] * down[n as usize / 3] * cell.map_or(FAR, |c| mix(c.off().clamp(0.0, FAR), FAR, c.dry))
        }).sum();
        1.0 - ramp(70.0, 260.0, off)
    }

    /// Does the water of any come within `reach` m of a place?
    pub fn comes_near(&self, place: [f64; 2], reach: f32) -> bool {
        let h = side(self.level);
        let range = |a: usize| down((place[a] - reach as f64) / h) as i64..=down((place[a] + reach as f64) / h) as i64;
        range(1).any(|j| range(0).any(|i| {
            let far = ((i as f64 + 0.5) * h - place[0]).hypot((j as f64 + 0.5) * h - place[1]) as f32;
            self.cell([i, j]).is_some_and(|c| c.off() + far < reach || far < reach && c.off() < 0.7 * h as f32)
        }))
    }

    /// How the water runs at a place (m/s, east and north).
    pub fn runs(&self, place: [f64; 2]) -> [f32; 2] {
        let at = place.map(|v| (v / side(self.level)).floor() as i64);
        let Some(cell) = self.cell(at) else { return [0.0; 2] };
        let [x, y] = self.leans(at, cell).aside;
        // (The way aside is to the left of where it goes.)
        [y, -x].map(|v| v * cell.speed)
    }

    /// How what a cell tells changes from there to the east and the north.
    fn leans(&self, at: [i64; 2], cell: &Cell) -> Leans {
        let mut out = Leans { aside: [0.0; 2], per: [[0.0; 2]; 3] };
        for a in 0..2 {
            let beside = |by: i64| {
                let mut at = at;
                at[a] += by;
                self.cell(at).filter(|c| same(cell, c, self.level))
            };
            let (low, high) = (beside(-1), beside(1));
            let cells = low.is_some() as i32 + high.is_some() as i32;
            if cells == 0 {
                continue;
            }
            let (low, high) = (low.unwrap_or(cell), high.unwrap_or(cell));
            let change = [high.aside - low.aside, high.time - low.time, high.level - low.level];
            out.per.iter_mut().zip(change).for_each(|(per, v)| per[a] = v / cells as f32);
        }
        let [x, y] = out.per[0];
        let long = x.hypot(y);
        out.aside = if long > 0.0 { [x / long, y / long] } else { [1.0, 0.0] };
        out
    }

    /// The surface of the water, a square of four corners for each cell of the tiles inside (all but the ones round the rim) that `shown` wants. `origin`: where places are counted from.
    pub fn mesh(&self, atlas: &Atlas, origin: glam::DVec3, shown: impl Fn([i64; 2]) -> bool, out: &mut Vec<Corner>) {
        let h = side(self.level) as f32;
        let finest = self.level == FINEST;
        let rows = self.tiles.len() / self.wide;
        for (k, tile) in self.tiles.iter().enumerate() {
            let (i, j) = (k % self.wide, k / self.wide);
            let Some(tile) = tile.as_ref().filter(|_| i > 0 && j > 0 && i + 1 < self.wide && j + 1 < rows) else { continue };
            let of = [self.first[0] + i as i64, self.first[1] + j as i64];
            if !shown(of) {
                continue;
            }
            let first = of.map(|v| v * SIDE as i64);
            // (Where it comes to a lake or the sea: that water is there already, and has waves of its own.)
            let still = tile.iter().any(|c| c.is_there() && c.sea > 0.02).then(|| atlas.still(of.map(|v| v as f64 * SIDE as f64 * h as f64), of.map(|v| (v + 1) as f64 * SIDE as f64 * h as f64), h as f64));
            // (What the cells round each corner tell is asked for four times: once for all of them.)
            let leans: Vec<Option<Leans>> = (0..(SIDE + 2) * (SIDE + 2)).map(|n| {
                let at = [first[0] - 1 + (n % (SIDE + 2)) as i64, first[1] - 1 + (n / (SIDE + 2)) as i64];
                self.cell(at).map(|cell| self.leans(at, cell))
            }).collect();
            for (n, cell) in tile.iter().enumerate().filter(|(_, c)| c.is_there()) {
                let half = cell.half;
                // (A little past the shore: the ground says where it ends.)
                let off = cell.off();
                if cell.dry > 0.99 || if finest { off > past(half) + 0.75 * h } else { cell.share == 0.0 } {
                    continue;
                }
                let at = [n % SIDE, n / SIDE];
                let whole = [first[0] + at[0] as i64, first[1] + at[1] as i64];
                let turns = (cell.time / TURN).floor() * TURN;
                // The corner so far into the cell, from the cells round it that are of this river, each by how it changes toward there.
                // They have the same say as in `shape`, so that the ground lies under the water everywhere.
                let corner = |into: [f32; 2]| -> Corner {
                    let weights = into.map(|f| [0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f]);
                    let (mut count, mut sum, mut wet) = (0.0f32, [0.0f32; 11], 0.0f32);
                    for q in 0..9 {
                        let by = [q % 3, q / 3];
                        let weight = weights[0][by[0]] * weights[1][by[1]];
                        if weight == 0.0 {
                            continue;
                        }
                        let Some(other) = self.cell([whole[0] + by[0] as i64 - 1, whole[1] + by[1] as i64 - 1]) else { continue };
                        wet += weight * other.share;
                        if !same(cell, other, self.level) {
                            continue;
                        }
                        let Some(lean) = &leans[(at[1] + by[1]) * (SIDE + 2) + at[0] + by[0]] else { continue };
                        // (From the middle of that cell to the corner, in cells.)
                        let way = [0, 1].map(|a| into[a] + 0.5 - by[a] as f32);
                        let there = |per: [f32; 2]| per[0] * way[0] + per[1] * way[1];
                        let along = [lean.aside[1], -lean.aside[0]];
                        let falls = (lean.per[2][0] * along[0] + lean.per[2][1] * along[1]) / h;
                        count += weight;
                        let told = [
                            other.aside + there(lean.per[0]),
                            other.time - turns + there(lean.per[1]),
                            // (No fall comes down into a dry bed.)
                            other.level - sunk(other.dry, other.half) - 8.0 * other.falls * ramp(0.35, 0.75, other.dry),
                            other.half,
                            other.speed,
                            other.foam,
                            other.falls,
                            falls.clamp(-8.0, 0.0),
                            lean.aside[0],
                            lean.aside[1],
                            other.sea,
                        ];
                        sum.iter_mut().zip(told).for_each(|(s, v)| *s += weight * v);
                    }
                    let [aside, time, level, half, speed, foam, falls, down, x, y, sea] = sum.map(|s| s / count.max(1e-3));
                    let place = [0, 1].map(|a| (whole[a] as f64 + into[a] as f64) * side(self.level));
                    let p = atlas.place(place) - origin;
                    // Over such water it becomes that, and then goes down under it: with both as high, one showed in the hollows of the other's waves. Where there is none it stays a river.
                    let much = still.as_ref().filter(|_| sea > 0.02).map_or(0.0, |still| still.much(place, level));
                    let drowns = ramp(0.5, 1.0, much) * ramp(BECOMES[0], BECOMES[1], sea);
                    let sea = mix(sea.min(0.88), 1.0, drowns);
                    // (Until then a hand over it: a river is told to 3 cm, and its last stretch lay under the sea here and there.)
                    let over = mix(0.16 * ramp(0.0, 0.5, much), -1.2, ramp(0.93, 1.0, drowns));
                    let high = (atlas.level(level + over) as f64 - origin.y) as f32;
                    let long = x.hypot(y).max(1e-3);
                    // (None where it goes over a lip: there is no bank there that would end it.)
                    let past = past(half) * (1.0 - ramp(0.02, 0.3, falls).max(ramp(0.4, 1.0, -down)));
                    // (x and z go the other way than east and north.)
                    [
                        p.x as f32, high, p.z as f32, (half + past) * 100.0,
                        -x / long, -y / long, time, speed * 100.0,
                        foam, falls, down,
                        aside * 100.0, if finest { 1.0 } else { wet.min(1.0) }, sea,
                    ]
                };
                // (Where it falls, the water bends within a cell.)
                let steep = finest && (0..9).any(|q| self.cell([whole[0] + q % 3 - 1, whole[1] + q / 3 - 1]).is_some_and(|c| c.falls > 0.1 || (c.level - cell.level).abs() > 0.4 * h));
                let parts = if steep { 5 } else { 1 };
                for q in 0..parts * parts {
                    let four = [0, 1, 2, 3].map(|c| corner([q % parts + c % 2, q / parts + c / 2].map(|v| v as f32 / parts as f32)));
                    if parts == 1 || four.iter().any(|c| c[11].abs() < c[3] + 30.0) {
                        out.extend(four);
                    }
                }
            }
        }
    }
}

/// How a cell differs from those beside it, for each cell to the east and the north: `per` is of `aside`, `time` and `level`, and `aside` the way aside.
struct Leans {
    aside: [f32; 2],
    per: [[f32; 2]; 3],
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A river 9 m wide that runs west and a little north, 3 m down for each 100 m, on cells of 2.56 m.
    fn made() -> Rivers {
        let tile = |east: i64| -> Tile {
            let cells: Vec<Cell> = (0..SIDE * SIDE).map(|c| {
                let [x, y] = [(east * SIDE as i64 + (c % SIDE) as i64) as f32 * 2.56 + 1.28, (c / SIDE) as f32 * 2.56 + 1.28];
                let (aside, along) = (-(0.98 * (y - 80.0) + 0.199 * (x - 160.0)), -0.98 * (x - 160.0) + 0.199 * (y - 80.0));
                if aside.abs() > 4.5 + BANK {
                    return Cell::default();
                }
                let share = (0.5 - (aside.abs() - 4.5) / 2.56).clamp(0.0, 1.0);
                Cell { level: 50.0 - 0.03 * along, aside, half: 4.5, time: 300.0 + along, speed: 1.0, share, ..Cell::default() }
            }).collect();
            Some(cells.into())
        };
        Rivers { level: FINEST, first: [0, 0], wide: 2, tiles: vec![tile(0), tile(1)] }
    }

    fn at(along: f64, aside: f64) -> [f64; 2] {
        [160.0 - 0.98 * along - 0.199 * aside, 80.0 + 0.199 * along - 0.98 * aside]
    }

    #[test]
    fn its_banks_hold_the_water_and_its_bed_lies_under_it() {
        let rivers = made();
        for k in 0..200 {
            let along = k as f64 * 0.7 - 70.0;
            let level = 50.0 - 0.03 * along as f32;
            for ground in [level - 2.0, level + 0.6, level + 4.0] {
                let middle = rivers.shape(at(along, 0.0), ground, f32::MIN, 0.01);
                assert!(middle.water.is_some_and(|w| (w - level).abs() < 0.1 && w - middle.ground > 0.4), "{along}");
                for bank in [-6.2, 6.2] {
                    let bank = rivers.shape(at(along, bank), ground, f32::MIN, 0.01);
                    assert!(bank.water.is_none() && bank.ground > level - 0.1, "{along}: {} by water at {level}", bank.ground);
                }
                // Out of its reach the ground is as it was.
                assert_eq!(rivers.shape(at(along, 4.5 + BANK as f64 + 6.0), ground, f32::MIN, 0.01).ground, ground);
            }
        }
    }

    #[test]
    fn the_ground_has_no_step() {
        let rivers = made();
        for k in 0..6000 {
            // (Past where its cells end too.)
            let aside = k as f64 * 0.01 - 30.0;
            let [a, b] = [aside, aside + 0.01].map(|aside| rivers.shape(at(12.3, aside), 53.0, f32::MIN, 0.01).ground);
            assert!((a - b).abs() < 0.08, "{a} and {b}, {aside} m aside");
        }
    }

    #[test]
    fn it_runs_the_way_it_goes_down() {
        let [east, north] = made().runs(at(5.0, 1.0));
        assert!((east + 0.98).abs() < 0.1 && (north - 0.2).abs() < 0.12, "{east} {north}");
    }
}
