//! The clockwork of the night sky: where the stars, the moon and the
//! meteors' showers are for a date and an hour.
//!
//! The stars turn about the pole once a day and a little more, so that the
//! sky of an evening changes with the season and is the same again a year
//! on. The moon goes round in 29.5 days, a little above or below the sun's
//! path, and shows the part of itself the sun lights. All of it is worked
//! out from the calendar alone (30 days to a month, 12 months), so moving
//! the date or the hour moves the sky with it.
//!
//! The sun itself keeps a simpler course (`light`, below); the sky is set
//! so that its sun crosses the south where that one does. The shaders draw
//! all of this (`night_sky` in shaders/sky.wgsl). From Karst.

pub mod climate;
pub mod sea;
pub mod weather;

use glam::{DVec3, Vec3};
use std::f64::consts::TAU;

/// How far the pole stands above the horizon (the latitude).
const LAT: f64 = 48.0 / 360.0 * TAU;
/// The tilt of the sun's path to the sky's equator.
const TILT: f64 = 23.44 / 360.0 * TAU;
/// The hour at which the sun of `light` stands in the south.
const NOON: f64 = 12.23;
/// From one new moon to the next, days.
const MOON_DAYS: f64 = 29.53;
/// The tilt of the moon's path to the sun's.
const MOON_TILT: f64 = 5.14 / 360.0 * TAU;
/// The two points where the moon's path crosses the sun's go once round in
/// this many days. (18.6 years for ours: too slow for anyone to see the
/// moon's course change from year to year. Here, a little under three.)
const NODE_DAYS: f64 = 1000.0;

/// The hour the sky is at while the sun is placed by hand.
pub const BY_HAND: f32 = 17.2;

/// 1 at midsummer (mid-June), -1 at midwinter.
pub fn summer(month: f32) -> f32 {
    ((month - 5.5) / 12.0 * std::f32::consts::TAU).cos()
}

/// When the sun rises at that date and latitude, and how long it is up (hours). In
/// the middle latitudes it rises at midsummer at 6 and sets at 18, and at midwinter it is up from
/// 7:30 to 16:30. Further north the days of summer are longer and those of winter
/// shorter still, and in the tropics all are as long.
pub fn day(month: f32, lat: f32) -> (f32, f32) {
    let (seasons, far) = (climate::strength(lat), climate::far_north(lat));
    let summer = summer(month);
    let long = 12.0 - 1.5 * seasons * (1.0 - summer) + far * if summer > 0.0 { 5.0 * summer } else { 3.0 * summer };
    (12.0 - 0.5 * long, long)
}

/// The main light at that date and hour: the way to it, whether it is
/// the moon, and the sine of the sun's height. By day it is the sun; once
/// the sun has set the moon takes over.
pub fn light(month: f32, hour: f32, lat: f32) -> (Vec3, bool, f32) {
    let dir = |az: f32, el: f32| Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos());
    let pi = std::f32::consts::PI;
    // The sun's course follows the time of year (`day`): in the middle latitudes it
    // climbs to 60 degrees at midsummer, and at midwinter no higher than 24. In the
    // tropics to 66 all year, and in the far north to 14 at midwinter.
    let seasons = climate::strength(lat);
    let (peak, (rise, len)) = (1.15 - 0.415 * seasons + 0.315 * seasons * summer(month) - 0.17 * climate::far_north(lat), day(month, lat));
    let since = (hour - rise).rem_euclid(24.0);
    let sun_el = if since < len { peak * (since / len * pi).sin() } else { -1.05 * ((since - len) / (24.0 - len) * pi).sin() };
    let sun_az = 1.3 + (hour - 17.2) / 12.0 * pi;
    if sun_el > -0.04 {
        (dir(sun_az, sun_el), false, sun_el.sin())
    } else {
        // The moon, wherever it is tonight. Below the horizon it gives no
        // light: it is then handed on as lying just under it, which is
        // all the shaders need to know.
        let m = at(month, hour).moon;
        (Vec3::new(m.x, m.y.max(-0.05), m.z).normalize(), true, sun_el.sin())
    }
}

pub struct Sky {
    /// The sky's own axes, as directions in the world: toward its spring
    /// point, a quarter turn on along its equator, and the pole.
    pub axes: [Vec3; 3],
    /// Toward the moon, and toward the sun as the sky has it (which is what lights the moon).
    pub moon: Vec3,
    pub sun: Vec3,
    /// The share of the moon's face that is lit: 0 new, 1 full.
    pub lit: f32,
    /// Its size, about 1: it comes nearer and goes further in the month.
    pub moon_size: f32,
    /// How strong a meteor shower is tonight (0 none, 1 its best night) and which (0 or 1).
    pub shower: f32,
    pub which: f32,
}

/// The two showers of the year: (month of the best night, months of
/// build-up, months of falling off). The stream is thin at its edge and
/// dense at its core, and the core lies toward the far side: a slow rise
/// over two weeks and more, and gone in a few days.
const SHOWERS: [(f64, f64, f64); 2] = [(7.4, 0.6, 0.12), (11.45, 0.45, 0.1)];

pub fn at(month: f32, hour: f32) -> Sky {
    let (month, hour) = (month as f64, hour as f64);
    let days = month * 30.0 + hour / 24.0;
    // A direction given along the sun's path (and above it), in the sky's axes.
    let on_path = |along: f64, above: f64| {
        let (x, y, z) = (above.cos() * along.cos(), above.cos() * along.sin(), above.sin());
        DVec3::new(x, y * TILT.cos() - z * TILT.sin(), y * TILT.sin() + z * TILT.cos())
    };
    // The sun is at the spring point on the 21st of March.
    let sun_along = TAU * (days / 360.0 - 2.67 / 12.0);
    let sun = on_path(sun_along, 0.0);
    // How far the sky has turned: the sun is in the south at noon.
    let turn = sun.y.atan2(sun.x) + TAU * (hour - NOON) / 24.0;
    let pole = DVec3::new(0.0, LAT.sin(), -LAT.cos());
    let south = DVec3::new(0.0, LAT.cos(), LAT.sin()); // where the sky's equator crosses the south
    let west = DVec3::X; // the sun of `light` sets toward +x
    let a = south * turn.cos() + west * turn.sin();
    let b = south * turn.sin() - west * turn.cos();
    let world = |c: DVec3| (a * c.x + b * c.y + pole * c.z).as_vec3();

    let ahead = TAU * days / MOON_DAYS; // how far the moon is ahead of the sun: 0 new, half a turn full
    let moon_along = sun_along + ahead;
    let node = -TAU * days / NODE_DAYS;
    let moon = on_path(moon_along, MOON_TILT * (moon_along - node).sin());
    let lit = 0.5 - 0.5 * moon.dot(sun);
    let moon_size = 1.0 + 0.07 * (TAU * days / 27.55).cos();

    let m = month.rem_euclid(12.0);
    let (mut shower, mut which) = (0.0f64, 0.0);
    for (k, (best, rise, fall)) in SHOWERS.iter().enumerate() {
        // (Around the year: the December shower's build-up must not be cut at the new year.)
        let d = (m - best + 6.0).rem_euclid(12.0) - 6.0;
        let s = if d < 0.0 { (1.0 + d / rise).max(0.0).powi(3) } else { (1.0 - d / fall).max(0.0) };
        if s > shower {
            (shower, which) = (s, k as f64);
        }
    }
    Sky { axes: [a.as_vec3(), b.as_vec3(), pole.as_vec3()], moon: world(moon), sun: world(sun), lit: lit as f32, moon_size: moon_size as f32, shower: shower as f32, which: which as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_is_the_sun_by_day_and_the_moon_by_night() {
        let (sun, moon, height) = light(5.5, 12.0, 48.0);
        assert!(!moon && height > 0.7 && sun.y > 0.7);
        // (A full moon at midnight.)
        let (to, moon, height) = light(14.77 / 30.0, 0.2, 48.0);
        assert!(moon && height < -0.5 && to.y > 0.3);
        // The sun's course and the sky's sun agree on the south.
        assert!(light(5.5, NOON as f32, 48.0).0.x.abs() < 0.05);
    }

    #[test]
    fn days_are_as_long_all_year_in_the_tropics_only() {
        let long = |month, lat| day(month, lat).1;
        assert!((long(5.5, 10.0) - long(11.5, 10.0)).abs() < 0.01);
        assert_eq!(day(5.5, 48.0), (6.0, 12.0));
        assert_eq!(day(11.5, 48.0), (7.5, 9.0));
        assert!(long(5.5, 68.0) > 16.0 && long(11.5, 68.0) < 6.5);
    }

    #[test]
    fn the_sky_keeps_time_with_the_sun() {
        // The sky's sun is in the south at noon, up by day and down at midnight, all year.
        for month in [0.5f32, 3.0, 5.5, 8.7, 11.0] {
            let noon = at(month, NOON as f32).sun;
            assert!(noon.x.abs() < 1e-3 && noon.z > 0.0 && noon.y > 0.25, "noon in month {month}: {noon:?}");
            assert!(at(month, 0.2).sun.y < -0.2, "midnight in month {month}");
            // It sets toward +x, as the sun of `light` does.
            assert!(at(month, 18.0).sun.x > 0.5);
        }
        // Higher in summer than in winter.
        assert!(at(5.5, NOON as f32).sun.y > at(11.5, NOON as f32).sun.y + 0.4);
    }

    #[test]
    fn the_moon_goes_through_its_phases() {
        // New at day 0, full half a cycle on, and new again after 29.53 days.
        let day = |d: f32| at(d / 30.0, 0.0);
        assert!(day(0.0).lit < 0.01);
        assert!(day(14.77).lit > 0.98);
        assert!(day(29.53).lit < 0.01);
        // The full moon stands opposite the sun: up at midnight.
        assert!(at(14.77 / 30.0, 0.2).moon.y > 0.3);
        // And not on the same course every month: its height in the south at full moon differs.
        let south = |n: f32| {
            let d = 14.77 + 29.53 * n;
            (0..240).map(|i| at(d.floor() / 30.0, i as f32 * 0.1).moon.y).fold(-1.0f32, f32::max)
        };
        assert!((south(0.0) - south(6.0)).abs() > 0.3, "winter and summer full moons: {} {}", south(0.0), south(6.0));
    }

    #[test]
    fn two_showers_a_year() {
        let s = |m: f32| at(m, 0.0).shower;
        assert!(s(7.4) > 0.95 && s(11.45) > 0.95);
        assert!(s(7.1) > 0.05 && s(7.1) < s(7.3) && s(7.3) < s(7.4), "a slow build-up");
        assert!(s(7.6) == 0.0 && s(3.0) == 0.0 && s(0.2) == 0.0);
        assert_eq!(at(11.45, 0.0).which, 1.0);
    }
}
