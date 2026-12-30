//! The time of day (engine plan G3.54): one number, the hour, gives the sun
//! or the moon, the colours of the sky, the haze and how dark it is. It takes
//! the place of the scene's `sky` and of its directional light.
//!
//! The sun rises in the east at 6, stands highest in the south at 13 and sets
//! in the west at 20 (docs/vehicles/CONTRACT.md, "World"); north is −z.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::render::Sky;
use crate::render::math::{self, V3};
use crate::world::{SceneComponent, World};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Day {
    /// 0 to 24.
    pub hour: f32,
    /// Minutes of the day that go by in a second; 0: it stays as it is.
    pub speed: f32,
    /// 0 clear to 1 a grey sky, with the rain falling from about a half on.
    pub rain: f32,
}

impl Default for Day {
    fn default() -> Self {
        Self { hour: 10.0, speed: 0.0, rain: 0.0 }
    }
}

impl SceneComponent for Day {
    fn check(&self) -> Result<(), String> {
        if !(0.0..=24.0).contains(&self.hour) {
            return Err("day.hour goes from 0 to 24.".into());
        }
        if !self.speed.is_finite() || !(0.0..=1.0).contains(&self.rain) {
            return Err("day.speed is a number, and day.rain goes from 0 to 1.".into());
        }
        Ok(())
    }
}

/// What an hour looks like.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hour {
    /// Towards the sun, or at night the moon.
    pub light: V3,
    /// Linear, with its strength.
    pub color: [f32; 3],
    pub sky: Sky,
    /// Metres at which the haze hides nearly all.
    pub haze: f32,
    /// 0 by day to 1 at night: what lamps go by.
    pub night: f32,
    /// How many of the windows have a light behind them, 0 to 1.
    pub awake: f32,
}

/// How many people are at home and up at an hour.
fn awake(hour: f32) -> f32 {
    const ALL: [(f32, f32); 11] = [
        (0.0, 0.20),
        (1.0, 0.09),
        (4.5, 0.05),
        (6.0, 0.32),
        (8.0, 0.36),
        (12.0, 0.12),
        (17.0, 0.36),
        (19.5, 0.62),
        (21.5, 0.64),
        (23.0, 0.36),
        (24.0, 0.20),
    ];
    let i = ALL.partition_point(|a| a.0 <= hour).clamp(1, ALL.len() - 1);
    let ((a, from), (b, to)) = (ALL[i - 1], ALL[i]);
    from + (to - from) * ((hour - a) / (b - a)).clamp(0.0, 1.0)
}

/// A value for how high the sun stands (its sine), from the two around it.
fn between<const N: usize>(height: f32, all: &[(f32, [f32; N])]) -> [f32; N] {
    let i = all.partition_point(|a| a.0 <= height);
    if i == 0 {
        return all[0].1;
    }
    let (a, b) = (all[i - 1], all[i.min(all.len() - 1)]);
    let t = if b.0 > a.0 { (height - a.0) / (b.0 - a.0) } else { 0.0 };
    let t = t * t * (3.0 - 2.0 * t);
    std::array::from_fn(|k| a.1[k] + (b.1[k] - a.1[k]) * t)
}

impl Day {
    /// Moves the clock on.
    pub fn go(&mut self, seconds: f32) {
        self.hour = (self.hour + self.speed * seconds / 60.0).rem_euclid(24.0);
    }

    /// Towards the sun; below the horizon at night.
    pub fn sun(hour: f32) -> V3 {
        let hour = hour.rem_euclid(24.0);
        let round = if (6.0..=20.0).contains(&hour) {
            (hour - 13.0) / 14.0
        } else {
            0.5 + (hour - 20.0).rem_euclid(24.0) / 10.0
        };
        let (s, c) = (round * std::f32::consts::PI).sin_cos();
        // The sun of summer in the middle of Europe.
        let (up, south) = 58f32.to_radians().sin_cos();
        [-s, c * up, c * south]
    }

    pub(crate) fn light(&self) -> Hour {
        let sun = Self::sun(self.hour);
        let h = sun[1];
        let grey = self.rain.clamp(0.0, 1.0);
        let night = 1.0 - ((h + 0.12) / 0.2).clamp(0.0, 1.0);
        let night = night * night * (3.0 - 2.0 * night);
        // Linear colour of the sunlight, and its strength.
        let [r, g, b, much] = between(
            h,
            &[
                (-0.02, [1.0, 0.30, 0.08, 0.0]),
                (0.03, [1.0, 0.36, 0.11, 0.9]),
                (0.12, [1.0, 0.56, 0.27, 2.1]),
                (0.35, [1.0, 0.82, 0.62, 3.1]),
                (0.7, [1.0, 0.94, 0.85, 3.5]),
            ],
        );
        let much = much * (1.0 - 0.93 * grey);
        // sRGB: overhead, at the horizon, below it; and how much all that
        // lights the scene.
        let sky = |rows: [(f32, [f32; 3]); 7]| between(h, &rows);
        let mut top = sky([
            (-0.35, [0.040, 0.058, 0.120]),
            (-0.18, [0.052, 0.074, 0.150]),
            (-0.06, [0.085, 0.115, 0.250]),
            (0.0, [0.170, 0.220, 0.400]),
            (0.08, [0.230, 0.330, 0.560]),
            (0.25, [0.240, 0.430, 0.740]),
            (0.6, [0.200, 0.420, 0.800]),
        ]);
        let mut horizon = sky([
            (-0.35, [0.095, 0.115, 0.180]),
            (-0.18, [0.120, 0.135, 0.205]),
            (-0.06, [0.360, 0.250, 0.300]),
            (0.0, [0.780, 0.450, 0.310]),
            (0.08, [0.880, 0.640, 0.450]),
            (0.25, [0.810, 0.800, 0.780]),
            (0.6, [0.740, 0.820, 0.900]),
        ]);
        let mut ground = sky([
            (-0.35, [0.036, 0.038, 0.050]),
            (-0.18, [0.046, 0.047, 0.060]),
            (-0.06, [0.080, 0.070, 0.075]),
            (0.0, [0.150, 0.125, 0.115]),
            (0.08, [0.220, 0.190, 0.165]),
            (0.25, [0.290, 0.270, 0.240]),
            (0.6, [0.320, 0.305, 0.280]),
        ]);
        let [ambient] =
            between(h, &[(-0.2, [0.55]), (-0.05, [0.6]), (0.05, [0.62]), (0.3, [0.72])]);
        if grey > 0.0 {
            // Clouds are as bright as the sky behind them, without its colour.
            for (c, k) in [(&mut top, 0.80), (&mut horizon, 0.86), (&mut ground, 0.8)] {
                let mean = (c[0] + c[1] + c[2]) / 3.0 * k;
                let cloud = [mean * 0.97, mean, mean * 1.03];
                *c = std::array::from_fn(|i| c[i] + (cloud[i] - c[i]) * grey * 0.9);
            }
        }
        let (light, color) = if h > -0.02 {
            (sun, [r, g, b].map(|c| c * much))
        } else {
            // The moon stands where it lights streets of all directions, and
            // comes up while the last of the sun is gone.
            let up = ((-0.04 - h) / 0.14).clamp(0.0, 1.0) * (1.0 - 0.8 * grey);
            (math::normalize([-0.42, 0.80, 0.43]), [0.16, 0.21, 0.32].map(|c| c * up))
        };
        Hour {
            light: math::normalize(light),
            color,
            sky: Sky { top, horizon, ground, ambient, sun_disc: h > -0.03 && grey < 0.5 },
            haze: between(h, &[(-0.1, [2600.0]), (0.03, [2200.0]), (0.3, [5200.0])])[0]
                * (1.0 - 0.8 * grey),
            night,
            awake: awake(self.hour),
        }
    }
}

/// How much of a night it is in a world, 0 to 1.
pub(crate) fn night(world: &World) -> f32 {
    world.query::<Day>().next().map_or(0.0, |(_, day)| day.light().night)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: f32) -> Hour {
        Day { hour, ..Day::default() }.light()
    }

    #[test]
    fn the_sun_goes_from_east_over_south_to_west() {
        let near = |a: V3, b: V3| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01);
        assert!(near(Day::sun(6.0), [1.0, 0.0, 0.0]));
        let noon = Day::sun(13.0);
        assert!(noon[0].abs() < 1e-6 && noon[1] > 0.8 && noon[2] > 0.4);
        assert!(near(Day::sun(20.0), [-1.0, 0.0, 0.0]));
        assert!(Day::sun(1.0)[1] < -0.8);
        for i in 0..240 {
            let (a, b) = (Day::sun(i as f32 * 0.1), Day::sun(i as f32 * 0.1 + 0.1));
            assert!(math::dot(a, b) > 0.999, "it jumps at {}", i as f32 * 0.1);
        }
    }

    #[test]
    fn days_are_bright_and_nights_are_dark_with_lamps() {
        let (noon, evening, night) = (at(13.0), at(19.6), at(1.0));
        assert_eq!((noon.night, night.night), (0.0, 1.0));
        assert!(noon.color[1] > 3.0 && night.color[2] < 0.4 && night.light[1] > 0.5);
        assert!(at(21.0).awake > 0.5 && night.awake < 0.1, "{} {}", at(21.0).awake, night.awake);
        assert!(evening.color[0] > evening.color[2] * 3.0, "warm: {:?}", evening.color);
        assert!(at(20.8).night > 0.6);
        // Nothing jumps from one minute to the next.
        for i in 0..1440 {
            let (a, b) = (at(i as f32 / 60.0), at((i + 1) as f32 / 60.0));
            for k in 0..3 {
                assert!((a.color[k] - b.color[k]).abs() < 0.14, "minute {i}");
                assert!((a.sky.horizon[k] - b.sky.horizon[k]).abs() < 0.05, "minute {i}");
            }
        }
        let wet = Day { hour: 13.0, rain: 1.0, ..Day::default() }.light();
        assert!(wet.color[0] < 0.4 && wet.haze < noon.haze * 0.3);
    }

    #[test]
    fn the_clock_goes_round() {
        let mut d = Day { hour: 23.9, speed: 30.0, rain: 0.0 };
        d.go(1.0);
        assert!((d.hour - 0.4).abs() < 1e-3);
    }
}
