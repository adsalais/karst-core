//! What covers the soil of a generated world, by biome: how much of it is turf, dry tufts, heath, fallen
//! leaves, bare soil, small stones, sand, snow or dried mud, and of which colours.
//!
//! Colours are of light (linear). They come from what such lands look like in photographs, not from the map,
//! whose colours only tell biomes apart. The shaders get this table as a picture (`cover_table` in
//! grounds.wgsl), and pass from one biome to the next through all of these numbers.

/// How much there is of each cover, against each other.
pub const COVERS: usize = 9;

#[derive(Clone, Copy, Debug)]
pub struct Cover {
    /// Turf, tussock, heath, litter, soil, gravel, sand, snow, mud.
    pub much: [f32; COVERS],
    /// Of the grass where it is lush, and where it is dry.
    pub green: [f32; 3],
    pub dry: [f32; 3],
    /// Of heath, moss and low leaves.
    pub low: [f32; 3],
    /// Of the soil, the sand and the mud.
    pub earth: [f32; 3],
    /// How much of the rock's own colour its soil and sand have.
    pub of_rock: f32,
}

/// The flowers of a biome: their colour, and how thick they stand where most of them are.
pub fn bloom(biome: &str) -> [f32; 4] {
    match biome {
        "tundra" => [0.700, 0.700, 0.620, 0.25],
        "alpine" => [0.300, 0.230, 0.620, 0.45],
        "steppe" => [0.580, 0.090, 0.035, 0.45],
        "mediterranean" => [0.640, 0.420, 0.040, 0.45],
        "mediterranean scrub" => [0.290, 0.170, 0.480, 0.45],
        "moor and peat bog" => [0.370, 0.110, 0.290, 0.70],
        "wetland" => [0.620, 0.560, 0.080, 0.30],
        "flooded grassland" => [0.600, 0.580, 0.620, 0.25],
        "fertile valley" => [0.680, 0.520, 0.050, 0.40],
        "temperate forest" => [0.680, 0.640, 0.660, 0.30],
        "tropical high moor" => [0.600, 0.470, 0.080, 0.35],
        "cloud forest" => [0.560, 0.200, 0.330, 0.20],
        "taiga" => [0.420, 0.120, 0.330, 0.20],
        "semi-desert" => [0.660, 0.440, 0.070, 0.20],
        _ => [0.0; 4],
    }
}

const LUSH: [f32; 3] = [0.085, 0.150, 0.030];
const DEEP: [f32; 3] = [0.045, 0.105, 0.024];
const OLIVE: [f32; 3] = [0.135, 0.150, 0.045];
const STRAW: [f32; 3] = [0.330, 0.255, 0.110];
const GOLD: [f32; 3] = [0.400, 0.275, 0.090];
const FADED: [f32; 3] = [0.215, 0.190, 0.085];
const MOSS: [f32; 3] = [0.095, 0.120, 0.028];
const LING: [f32; 3] = [0.140, 0.085, 0.070];
const LEAF: [f32; 3] = [0.050, 0.095, 0.026];
const LICHEN: [f32; 3] = [0.265, 0.270, 0.190];
const LOAM: [f32; 3] = [0.115, 0.074, 0.044];
const PEAT: [f32; 3] = [0.052, 0.036, 0.025];
const CLAY: [f32; 3] = [0.240, 0.155, 0.090];
const DUST: [f32; 3] = [0.400, 0.300, 0.190];
const LATERITE: [f32; 3] = [0.300, 0.125, 0.055];
const SAND: [f32; 3] = [0.560, 0.315, 0.140];
const DUNE: [f32; 3] = [0.610, 0.262, 0.080];
const PALE: [f32; 3] = [0.660, 0.580, 0.440];

const fn cover(much: [f32; COVERS], green: [f32; 3], dry: [f32; 3], low: [f32; 3], earth: [f32; 3], of_rock: f32) -> Cover {
    Cover { much, green, dry, low, earth, of_rock }
}

/// What covers a biome, by its name in the store.
pub fn of(biome: &str) -> Cover {
    //                                       turf  tuft  heath leaf  soil  grav  sand  snow  mud
    match biome {
        "ice" | "sea ice" => cover(         [0.0,  0.0,  0.0,  0.0,  0.0,  0.03, 0.0,  1.0,  0.0], LUSH, STRAW, MOSS, LOAM, 0.5),
        "glacier" => cover(                 [0.0,  0.0,  0.0,  0.0,  0.0,  0.10, 0.0,  1.0,  0.0], LUSH, STRAW, MOSS, LOAM, 0.5),
        "tundra" => cover(                  [0.25, 0.30, 0.60, 0.0,  0.18, 0.30, 0.0,  0.06, 0.0], OLIVE, FADED, LICHEN, PEAT, 0.4),
        "alpine" => cover(                  [0.55, 0.35, 0.25, 0.0,  0.12, 0.45, 0.0,  0.10, 0.0], OLIVE, FADED, MOSS, LOAM, 0.5),
        "taiga" => cover(                   [0.18, 0.12, 0.60, 0.60, 0.10, 0.06, 0.0,  0.0,  0.0], DEEP, FADED, MOSS, PEAT, 0.2),
        "temperate forest" => cover(        [0.75, 0.10, 0.22, 0.40, 0.12, 0.03, 0.0,  0.0,  0.0], LUSH, FADED, LEAF, LOAM, 0.2),
        "temperate rainforest" => cover(    [0.45, 0.05, 0.75, 0.35, 0.10, 0.03, 0.0,  0.0,  0.0], DEEP, OLIVE, MOSS, PEAT, 0.2),
        "giant tree forest" => cover(       [0.25, 0.05, 0.55, 0.80, 0.10, 0.02, 0.0,  0.0,  0.0], DEEP, OLIVE, LEAF, LOAM, 0.2),
        "steppe" => cover(                  [0.38, 0.85, 0.26, 0.0,  0.18, 0.12, 0.0,  0.0,  0.0], OLIVE, [0.375, 0.310, 0.165], [0.165, 0.180, 0.120], CLAY, 0.35),
        "mediterranean" => cover(           [0.35, 0.60, 0.40, 0.12, 0.22, 0.20, 0.0,  0.0,  0.0], OLIVE, STRAW, [0.080, 0.095, 0.042], CLAY, 0.45),
        "mediterranean scrub" => cover(     [0.10, 0.50, 0.80, 0.06, 0.35, 0.42, 0.0,  0.0,  0.0], OLIVE, STRAW, [0.090, 0.100, 0.058], CLAY, 0.55),
        "savanna" => cover(                 [0.22, 0.95, 0.05, 0.0,  0.30, 0.06, 0.0,  0.0,  0.0], OLIVE, GOLD, FADED, LATERITE, 0.25),
        "tropical dry forest" => cover(     [0.45, 0.45, 0.22, 0.45, 0.28, 0.05, 0.0,  0.0,  0.0], [0.110, 0.155, 0.032], GOLD, LEAF, LATERITE, 0.25),
        "rainforest" => cover(              [0.35, 0.05, 0.75, 0.55, 0.22, 0.02, 0.0,  0.0,  0.0], DEEP, OLIVE, [0.036, 0.090, 0.022], LATERITE, 0.15),
        "cloud forest" => cover(            [0.40, 0.05, 0.85, 0.35, 0.14, 0.02, 0.0,  0.0,  0.0], DEEP, OLIVE, [0.070, 0.115, 0.030], PEAT, 0.15),
        "tropical high moor" => cover(      [0.30, 0.75, 0.45, 0.0,  0.16, 0.10, 0.0,  0.0,  0.0], OLIVE, [0.270, 0.215, 0.085], MOSS, PEAT, 0.3),
        "moor and peat bog" => cover(       [0.22, 0.42, 0.85, 0.0,  0.20, 0.02, 0.0,  0.0,  0.11], OLIVE, [0.245, 0.170, 0.070], LING, PEAT, 0.05),
        // (Sedges and reeds, and black mud between them: as turf a marsh was a lawn.)
        "wetland" => cover(                 [0.28, 1.00, 0.25, 0.0,  0.38, 0.0,  0.0,  0.0,  0.20], [0.095, 0.135, 0.035], [0.290, 0.225, 0.095], MOSS, PEAT, 0.05),
        "flooded grassland" => cover(       [0.55, 0.90, 0.05, 0.0,  0.26, 0.0,  0.0,  0.0,  0.19], [0.105, 0.185, 0.035], [0.280, 0.235, 0.085], MOSS, PEAT, 0.05),
        "swamp" => cover(                   [0.10, 0.55, 0.50, 0.42, 0.70, 0.0,  0.0,  0.0,  0.24], [0.070, 0.095, 0.030], [0.150, 0.130, 0.060], MOSS, PEAT, 0.0),
        "mangrove" => cover(                [0.10, 0.25, 0.45, 0.20, 1.05, 0.0,  0.05, 0.0,  0.26], [0.060, 0.115, 0.030], OLIVE, [0.048, 0.090, 0.030], [0.125, 0.112, 0.090], 0.0),
        "fertile valley" => cover(          [1.0,  0.10, 0.08, 0.0,  0.12, 0.02, 0.0,  0.0,  0.0], [0.090, 0.180, 0.030], STRAW, LEAF, LOAM, 0.1),
        "semi-desert" => cover(             [0.0,  0.36, 0.10, 0.0,  0.34, 0.60, 0.22, 0.0,  0.08], OLIVE, [0.330, 0.250, 0.125], [0.150, 0.140, 0.085], [0.420, 0.225, 0.115], 0.6),
        "hot desert" => cover(              [0.0,  0.03, 0.0,  0.0,  0.10, 0.55, 0.65, 0.0,  0.06], OLIVE, STRAW, FADED, SAND, 0.6),
        "cold desert" => cover(             [0.0,  0.16, 0.05, 0.0,  0.28, 0.85, 0.12, 0.0,  0.06], OLIVE, [0.290, 0.240, 0.140], LICHEN, [0.330, 0.270, 0.200], 0.55),
        "fog desert" => cover(              [0.0,  0.0,  0.48, 0.0,  0.20, 0.65, 0.35, 0.0,  0.05], OLIVE, STRAW, [0.300, 0.225, 0.095], [0.470, 0.400, 0.300], 0.45),
        "sand sea" => cover(                [0.0,  0.0,  0.0,  0.0,  0.0,  0.03, 1.0,  0.0,  0.0], OLIVE, STRAW, FADED, DUNE, 0.18),
        "lagoon dunes" => cover(            [0.0,  0.0,  0.0,  0.0,  0.0,  0.0,  1.0,  0.0,  0.0], LUSH, STRAW, LEAF, [0.760, 0.725, 0.640], 0.0),
        "sand beach" => cover(              [0.0,  0.02, 0.0,  0.0,  0.0,  0.04, 1.0,  0.0,  0.0], LUSH, STRAW, LEAF, PALE, 0.35),
        "salt flat" => cover(               [0.0,  0.0,  0.0,  0.0,  0.05, 0.02, 0.0,  0.0,  1.0], OLIVE, STRAW, FADED, [0.740, 0.715, 0.670], 0.0),
        "badlands" => cover(                [0.0,  0.10, 0.03, 0.0,  0.55, 0.22, 0.0,  0.0,  0.45], OLIVE, STRAW, FADED, [0.330, 0.200, 0.130], 0.8),
        "lava field" => cover(              [0.0,  0.0,  0.02, 0.0,  0.80, 0.75, 0.0,  0.0,  0.0], OLIVE, FADED, [0.105, 0.108, 0.080], [0.034, 0.031, 0.031], 0.0),
        // (The shores of open water have the look of the land beside: these are for its bed.)
        _ => cover(                         [0.4,  0.1,  0.1,  0.0,  0.25, 0.15, 0.2,  0.0,  0.0], LUSH, STRAW, MOSS, DUST, 0.4),
    }
}

/// A row of the shaders' table: its 28 numbers, seven texels of four.
pub fn row(biome: &str) -> [[f32; 4]; 7] {
    let Cover { much: m, green, dry, low, earth, of_rock } = of(biome);
    let four = |c: [f32; 3], w: f32| [c[0], c[1], c[2], w];
    [[m[0], m[1], m[2], m[3]], [m[4], m[5], m[6], m[7]], four(green, m[8]), four(dry, of_rock), four(low, 0.0), four(earth, 0.0), bloom(biome)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_those_of_things() {
        for biome in ["ice", "tundra", "steppe", "rainforest", "sand sea", "lagoon dunes", "salt flat", "no such biome"] {
            let cover = of(biome);
            assert!(cover.much.iter().sum::<f32>() > 0.8, "{biome} is bare of all");
            for colour in [cover.green, cover.dry, cover.low, cover.earth] {
                assert!(colour.iter().all(|&c| (0.02..0.85).contains(&c)), "{biome}: {colour:?}");
            }
        }
    }
}
