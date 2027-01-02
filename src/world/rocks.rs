//! What the rocks of a generated world look like: some thirty varieties of
//! its 26 kinds of rock. A variety holds over a country some tens of
//! kilometres wide, as real ones do: here the granite is grey, there pink.
//! Air and water then give each its skin, which goes by the climate.
//!
//! The shaders get these tables as they are built (pipelines.rs).

use crate::world::detail;

/// The climates that rock tells apart, by what they do to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Climate {
    Mild,
    /// Frost splits the rock, and creeps in the soil.
    Cold,
    /// Little soil: grass and scrub.
    Dry,
    Desert,
    /// Warm or mild, and wet all year.
    Wet,
    /// Sand seas and dunes: deserts where the sand covers the rock.
    Sand,
}

pub const CLIMATES: [Climate; 6] = [Climate::Mild, Climate::Cold, Climate::Dry, Climate::Desert, Climate::Wet, Climate::Sand];

/// The climate of a biome, by its name in the store.
pub fn climate(biome: &str) -> Climate {
    match biome {
        "ice" | "glacier" | "tundra" | "alpine" | "taiga" => Climate::Cold,
        "steppe" | "semi-desert" | "mediterranean" | "mediterranean scrub" | "savanna" | "badlands" => Climate::Dry,
        "hot desert" | "cold desert" | "fog desert" | "salt flat" | "salt lake" => Climate::Desert,
        "sand sea" | "lagoon dunes" => Climate::Sand,
        "rainforest" | "cloud forest" | "temperate rainforest" | "giant tree forest" | "mangrove" | "swamp" | "tropical high moor" => Climate::Wet,
        _ => Climate::Mild,
    }
}

/// How many stones lie about in a biome that did not fall there from a face, against others: none sink into mud or lie on salt.
pub fn stony(biome: &str) -> f32 {
    match biome {
        "salt flat" | "mangrove" | "swamp" | "wetland" | "flooded grassland" | "sand sea" | "lagoon dunes" | "glacier" | "moor and peat bog" => 0.0,
        "fertile valley" | "sand beach" => 0.1,
        "savanna" | "rainforest" | "ice" => 0.4,
        "taiga" | "tundra" | "alpine" => 1.6,
        _ => 1.0,
    }
}

/// What each climate leaves on rock, from 0 to 1: the dark varnish of deserts, black streaks where
/// water runs, lichens, and moss.
pub fn skin(climate: Climate) -> [f32; 4] {
    match climate {
        Climate::Mild => [0.0, 0.75, 0.45, 0.8],
        Climate::Cold => [0.0, 0.6, 1.0, 0.25],
        Climate::Dry => [0.35, 0.35, 0.35, 0.05],
        Climate::Desert | Climate::Sand => [1.0, 0.15, 0.0, 0.0],
        Climate::Wet => [0.0, 1.0, 0.25, 1.0],
    }
}

/// How the shaders draw a rock (`rock_face` in materials.wgsl).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pattern {
    /// Grains of pale and dark mineral.
    Grains = 0,
    /// Small holes and rust.
    Lava,
    /// Beds with joints across them.
    Beds,
    /// Thin layers that lean another way in each bed.
    Layers,
    /// Leaves that stand on edge.
    Leaves,
    /// Soft beds.
    Soft,
    /// Bands that wind.
    Bands,
    /// Pebbles held in sand.
    Pebbles,
    /// Veins.
    Veins,
    /// Hardly anything: dense stone.
    Dense,
}

pub struct Look {
    #[cfg_attr(not(test), expect(dead_code, reason = "for the reader, and for tests"))]
    pub name: &'static str,
    pub pattern: Pattern,
    /// Its colour as light, and that of its beds, bands, grains or veins.
    pub tone: [f32; 3],
    pub other: [f32; 3],
}

const fn look(name: &'static str, pattern: Pattern, tone: [f32; 3], other: [f32; 3]) -> Look {
    Look { name, pattern, tone, other }
}

use Pattern::*;

/// At most 32: a number of them shares a byte with a climate.
pub const LOOKS: [Look; 31] = [
    look("grey granite", Grains, [0.330, 0.315, 0.300], [0.120, 0.116, 0.112]),
    look("pink granite", Grains, [0.50, 0.345, 0.285], [0.20, 0.17, 0.16]),
    look("pale granite", Grains, [0.440, 0.415, 0.375], [0.215, 0.200, 0.180]),
    look("dark diorite", Grains, [0.225, 0.23, 0.225], [0.47, 0.46, 0.44]),
    look("grey gneiss", Bands, [0.290, 0.280, 0.270], [0.105, 0.105, 0.110]),
    look("rusty gneiss", Bands, [0.40, 0.31, 0.235], [0.19, 0.145, 0.12]),
    look("black basalt", Lava, [0.135, 0.13, 0.13], [0.25, 0.165, 0.12]),
    look("old red basalt", Lava, [0.215, 0.145, 0.115], [0.36, 0.17, 0.10]),
    look("grey andesite", Lava, [0.215, 0.203, 0.200], [0.250, 0.165, 0.135]),
    look("pale limestone", Beds, [0.350, 0.340, 0.315], [0.235, 0.232, 0.222]),
    look("golden limestone", Beds, [0.420, 0.335, 0.215], [0.500, 0.430, 0.315]),
    look("blue limestone", Beds, [0.170, 0.182, 0.196], [0.300, 0.295, 0.275]),
    look("grey dolomite", Beds, [0.375, 0.340, 0.300], [0.440, 0.315, 0.225]),
    look("white marble", Veins, [0.560, 0.550, 0.525], [0.250, 0.265, 0.280]),
    look("rosy marble", Veins, [0.460, 0.325, 0.275], [0.600, 0.555, 0.495]),
    look("buff sandstone", Layers, [0.52, 0.40, 0.265], [0.60, 0.51, 0.38]),
    look("red sandstone", Layers, [0.45, 0.185, 0.095], [0.56, 0.30, 0.17]),
    look("green sandstone", Layers, [0.29, 0.275, 0.225], [0.36, 0.33, 0.26]),
    look("orange sandstone", Layers, [0.56, 0.27, 0.125], [0.66, 0.44, 0.26]),
    look("white sandstone", Layers, [0.510, 0.440, 0.330], [0.480, 0.300, 0.160]),
    look("conglomerate", Pebbles, [0.36, 0.295, 0.225], [0.50, 0.46, 0.40]),
    look("silver schist", Leaves, [0.250, 0.238, 0.215], [0.330, 0.240, 0.150]),
    look("green schist", Leaves, [0.225, 0.265, 0.215], [0.33, 0.35, 0.29]),
    look("blue slate", Leaves, [0.16, 0.175, 0.20], [0.25, 0.225, 0.20]),
    look("purple slate", Leaves, [0.20, 0.145, 0.165], [0.18, 0.21, 0.19]),
    look("white quartzite", Dense, [0.480, 0.445, 0.410], [0.370, 0.235, 0.180]),
    look("rosy rhyolite", Dense, [0.50, 0.375, 0.32], [0.60, 0.50, 0.40]),
    look("chalk", Soft, [0.600, 0.585, 0.530], [0.480, 0.465, 0.415]),
    look("pale tuff", Pebbles, [0.420, 0.355, 0.255], [0.250, 0.205, 0.160]),
    look("grey marl", Soft, [0.40, 0.385, 0.345], [0.29, 0.29, 0.28]),
    look("red clay", Soft, [0.44, 0.225, 0.135], [0.52, 0.41, 0.31]),
];

/// The looks a kind of rock may have (its number in `rock.rs` of world-builder), by their place in `LOOKS`, and how common each is.
fn sorts(rock: i32, climate: Climate) -> &'static [(u8, f32)] {
    let dry = matches!(climate, Climate::Dry | Climate::Desert | Climate::Sand);
    match rock {
        0 => &[(0, 0.42), (2, 0.18), (1, 0.28), (3, 0.12)],
        8 => &[(4, 0.6), (5, 0.4)],
        1 => &[(6, 0.65), (7, 0.35)],
        2 => &[(8, 0.75), (7, 0.25)],
        3 => &[(9, 0.42), (10, 0.33), (11, 0.25)],
        4 => &[(12, 0.75), (9, 0.25)],
        25 => &[(13, 0.65), (14, 0.35)],
        // (Rust has time to redden what no soil covers.)
        5 if dry => &[(16, 0.62), (18, 0.26), (15, 0.12)],
        5 => &[(15, 0.42), (17, 0.33), (16, 0.25)],
        18 if dry => &[(16, 0.7), (18, 0.3)],
        18 => &[(19, 0.35), (15, 0.35), (18, 0.3)],
        19 if dry => &[(16, 0.5), (18, 0.5)],
        19 => &[(20, 1.0)],
        6 => &[(21, 0.6), (22, 0.4)],
        7 => &[(23, 0.65), (24, 0.35)],
        21 => &[(25, 1.0)],
        24 => &[(26, 1.0)],
        22 => &[(27, 1.0)],
        9 | 14 => &[(28, 1.0)],
        _ if dry => &[(30, 0.78), (29, 0.22)],
        _ => &[(29, 0.75), (30, 0.25)],
    }
}

/// The look of lava that is young: black basalt.
pub const FRESH: u8 = 6;

/// How wide the countries of one variety are (m).
const COUNTRY: f64 = 42_000.0;

/// Which of `LOOKS` a rock has at a place (m from the map's south-west corner).
pub fn look_at(seed: u64, rock: i32, climate: Climate, place: [f64; 2]) -> u8 {
    let sorts = sorts(rock, climate);
    if let [(one, _)] = sorts {
        return *one;
    }
    let lot = detail::rank(seed ^ 0x100C ^ (sorts[0].0 as u64) << 40, place, COUNTRY);
    let mut left = lot;
    for &(look, much) in sorts {
        left -= much;
        if left < 0.0 {
            return look;
        }
    }
    sorts[sorts.len() - 1].0
}

/// A look and a climate in one byte, as the shaders read them.
pub fn packed(look: u8, climate: Climate) -> u8 {
    look | (climate as u8) << 5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_rock_has_all_its_looks_somewhere() {
        for climate in CLIMATES {
            for rock in 0..26 {
                let sorts = sorts(rock, climate);
                assert!((sorts.iter().map(|s| s.1).sum::<f32>() - 1.0).abs() < 1e-4);
                let mut seen = vec![0; LOOKS.len()];
                for k in 0..10_000 {
                    let place = [(k % 100) as f64 * 7_000.0, (k / 100) as f64 * 12_000.0];
                    seen[look_at(42, rock, climate, place) as usize] += 1;
                }
                for &(look, much) in sorts {
                    let there = seen[look as usize] as f32 / 10_000.0;
                    assert!((there - much).abs() < 0.12, "{} on {there} of the rock {rock}, not on {much}", LOOKS[look as usize].name);
                }
            }
        }
    }

    #[test]
    fn a_look_and_a_climate_fit_in_a_byte() {
        for (k, climate) in CLIMATES.into_iter().enumerate() {
            let byte = packed(LOOKS.len() as u8 - 1, climate);
            assert_eq!((byte & 31, byte >> 5), (LOOKS.len() as u8 - 1, k as u8));
        }
    }
}
