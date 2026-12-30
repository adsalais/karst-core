//! What the sea is doing: how hard the wind blows over it, the waves that
//! raises, and the swell that comes in from storms far away.
//!
//! All of it follows from the weather's number and the season, and eases as they
//! do, so the sea goes from a mirror to a tempest and back without a jump.
//! The waves themselves are made on the graphics card (gpu/ocean.rs,
//! ocean.wgsl) from the spectrum described here: JONSWAP for the wind's own
//! waves, with the directions of Hasselmann, both as given in "Empirical
//! Directional Wave Spectra for Computer Graphics" (Horvath, 2015), and a
//! narrow one of the same kind for the swell.

use super::weather::table;

const G: f32 = 9.81;
/// Toward where the wind blows, as the rain and the clouds go (x, z).
pub const WIND: [f32; 2] = [0.940, 0.341];
/// Toward where the swell runs: from another quarter, so that the two cross.
pub const SWELL: [f32; 2] = [0.574, 0.819];
/// How far the wind has blown over the open sea (m).
pub const FETCH: f32 = 300_000.0;
/// The waves are made in three squares that repeat, each for waves of its own lengths: how wide each is, and its longest and shortest waves (m).
pub const SQUARES: [[f32; 3]; 3] = [[1109.0, 1109.0, 26.0], [151.0, 26.0, 3.1], [17.3, 3.1, 0.16]];

#[derive(Clone, Copy, Debug)]
pub struct Sea {
    /// The wind 10 m over the water (m/s).
    pub wind: f32,
    /// The swell: the height of its waves (m, as sailors tell it: the mean of the highest third) and the time from one to the next (s).
    pub swell: [f32; 2],
    /// How many waves have broken on the shore since the start.
    pub broken: f64,
    settled: bool,
}

impl Default for Sea {
    fn default() -> Sea {
        Sea { wind: 3.0, swell: [0.5, 8.0], broken: 0.0, settled: false }
    }
}

/// The wind that a weather has (m/s): from hardly any to a violent storm.
fn wind_of(weather: f32) -> f32 {
    table(weather, &[(0.0, 2.2), (0.15, 4.5), (0.30, 6.5), (0.50, 9.0), (0.65, 12.0), (0.80, 16.0), (0.93, 22.0), (1.0, 29.0)])
}

/// The fetch that still makes a difference to waves of this wind (m): past it they grow no more.
pub fn grown(wind: f32, fetch: f32) -> f32 {
    fetch.min(2.2e4 * wind * wind / G)
}

/// Where the wind's waves are highest (rad/s).
pub fn peak(wind: f32, fetch: f32) -> f32 {
    22.0 * (G * G / (wind * grown(wind, fetch))).cbrt()
}

/// How much energy the short waves have (`alpha` of JONSWAP).
pub fn alpha(wind: f32, fetch: f32) -> f32 {
    0.076 * (wind * wind / (grown(wind, fetch) * G)).powf(0.22)
}

fn jonswap(w: f32, peak: f32, sharp: f32) -> f32 {
    let s = if w <= peak { 0.07 } else { 0.09 };
    let r = (-(w - peak).powi(2) / (2.0 * s * s * peak * peak)).exp();
    (-1.25 * (peak / w).powi(4)).exp() * sharp.powf(r) / w.powi(5)
}

/// How fast all waves go, for how fast they would: at 1 the surf looked hurried.
pub const PACE: f32 = 0.7;

impl Sea {
    /// Goes on by `dt` seconds. `weather`: its number, `winter`: how far into it (0 to 1), `days`: the weather's own clock.
    pub fn update(&mut self, dt: f32, weather: f32, winter: f32, days: f64) {
        let gusts = super::weather::noise1(days * 14.0, 41);
        let wind = wind_of(weather) * (0.88 + 0.24 * gusts) * (1.0 + 0.12 * winter);
        // (Winter storms far off send long swell.)
        let far_off = super::weather::noise1(days * 1.7, 42);
        let high = (0.35 + 1.5 * winter) * (0.6 + 0.8 * far_off) + 0.0035 * wind * wind;
        let swell = [high, 7.5 + 3.5 * winter + 1.5 * far_off + 0.05 * wind];
        let part = if self.settled { 1.0 - (-dt / 12.0).exp() } else { 1.0 };
        self.settled = true;
        self.wind += (wind - self.wind) * part;
        for k in 0..2 {
            self.swell[k] += (swell[k] - self.swell[k]) * part * if part < 1.0 { 0.3 } else { 1.0 };
        }
        self.broken += (PACE * dt / self.surf_period()) as f64;
    }

    /// The time from one wave that breaks on the shore to the next (s).
    pub fn surf_period(&self) -> f32 {
        let own = std::f32::consts::TAU / peak(self.wind, FETCH);
        let [mine, theirs] = [self.wind_height(), self.swell[0]].map(|h| h * h);
        ((own * mine + self.swell[1] * theirs) / (mine + theirs).max(1e-6)).clamp(5.0, 14.0)
    }

    /// The height of the wind's waves on the open sea (m).
    fn wind_height(&self) -> f32 {
        1.6e-3 * self.wind * (grown(self.wind, FETCH) / G).sqrt()
    }

    /// The factor of the swell's spectrum, for its height.
    pub fn swell_alpha(&self) -> f32 {
        let w = std::f32::consts::TAU / self.swell[1];
        5.0 / 16.0 * self.swell[0].powi(2) * w.powi(4) * (1.0 - 0.287 * SWELL_SHARP.ln())
    }

    /// Of the waves of each square: the variance of the height that the wind gives them and the swell (m2), and that of their slope.
    pub fn energies(&self) -> [[f32; 3]; 3] {
        let (peak, alpha) = (peak(self.wind, FETCH), alpha(self.wind, FETCH) * G * G);
        let (swell_peak, swell_alpha) = (std::f32::consts::TAU / self.swell[1], self.swell_alpha());
        SQUARES.map(|[_, longest, shortest]| {
            let [from, to] = [longest, shortest].map(|l| (std::f32::consts::TAU * G / l).sqrt());
            const STEPS: usize = 96;
            let mut sum = [0.0; 3];
            for k in 0..STEPS {
                let (a, b) = ((k as f32) / STEPS as f32, (k as f32 + 1.0) / STEPS as f32);
                let [a, b] = [a, b].map(|t| from * (to / from).powf(t));
                let w = (a * b).sqrt();
                let (own, swell) = (alpha * jonswap(w, peak, 3.3) * (b - a), swell_alpha * jonswap(w, swell_peak, SWELL_SHARP) * (b - a));
                sum[0] += own;
                sum[1] += swell;
                sum[2] += (own + swell) * (w * w / G).powi(2);
            }
            sum
        })
    }
}

/// How much sharper than a sea that is not grown the swell's peak is (`gamma` of JONSWAP).
pub const SWELL_SHARP: f32 = 6.0;

/// How much of the sea is white under a wind (Monahan and O'Muircheartaigh, 1980).
pub fn white(wind: f32) -> f32 {
    (2.95e-6 * wind.powf(3.52)).min(0.5)
}

/// Below how many times its spread under its mean a thing that varies as chance has it is for this share of the time.
pub fn rarely(share: f32) -> f32 {
    let t = (-2.0 * share.clamp(1e-9, 0.5).ln()).sqrt();
    t - (2.515517 + 0.802853 * t + 0.010328 * t * t) / (1.0 + 1.432788 * t + 0.189269 * t * t + 0.001308 * t * t * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The higher the wind the higher the sea, from ripples to the waves of a storm.
    #[test]
    fn the_sea_rises_with_the_wind() {
        let high = |weather: f32| {
            let mut sea = Sea::default();
            sea.update(0.0, weather, 0.0, 3.3);
            let energy: f32 = sea.energies().iter().map(|e| e[0] + e[1]).sum();
            4.0 * energy.sqrt()
        };
        let all = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(high);
        assert!(all.windows(2).all(|two| two[0] < two[1]), "{all:?}");
        assert!(all[0] < 0.8 && (6.0..12.0).contains(&all[5]), "{all:?}");
    }

    #[test]
    fn what_is_rare_lies_far_from_the_mean() {
        for (share, off) in [(0.5, 0.0), (0.1587, 1.0), (0.02275, 2.0), (0.00135, 3.0)] {
            assert!((rarely(share) - off).abs() < 0.01);
        }
    }
}
