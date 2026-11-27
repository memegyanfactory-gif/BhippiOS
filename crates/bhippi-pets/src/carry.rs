//! Picking a pet up: it hangs from the point the pointer pressed and swings
//! like a pendulum as the pointer moves (it lags behind, overshoots and
//! settles); letting go throws it with the pointer's speed plus the swing's,
//! it turns in the air (heroes flip, animals right themselves), and the
//! landing fits how hard it came down.

use std::f32::consts::{PI, TAU};

use crate::physics::Vec2;

/// A rigid pendulum: the pet's centre of mass hanging from the pivot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pendulum {
    /// The centre of mass's angle from straight below the pivot (radians,
    /// positive when it is to the right of the pivot).
    pub theta: f32,
    /// Radians per second.
    pub omega: f32,
    /// Pivot to centre of mass (screen pixels).
    pub r: f32,
    /// The centre of mass's angle when the sprite is upright: the sprite
    /// is drawn turned by `alpha0 - theta`.
    pub alpha0: f32,
}

impl Pendulum {
    /// A pendulum for a sprite picked up upright, the centre of mass at
    /// `pivot_to_com` from the pivot.
    pub fn new(pivot_to_com: Vec2) -> Self {
        let r = pivot_to_com.len().max(1.);
        let a = pivot_to_com.x.atan2(pivot_to_com.y);
        Self { theta: a, omega: 0., r, alpha0: a }
    }

    /// How far the sprite is turned (radians, clockwise on screen).
    pub fn rotation(&self) -> f32 {
        self.alpha0 - self.theta
    }

    /// One step: the pivot accelerates by `acc` (screen pixels/s²), gravity
    /// `g` pulls down, `damping` (per second) slows the swing.
    pub fn step(&mut self, dt: f32, acc: Vec2, g: f32, damping: f32) {
        if dt <= 0. {
            return;
        }
        let n = ((dt / 0.004).ceil() as u32).clamp(1, 32);
        let h = dt / n as f32;
        for _ in 0..n {
            let (s, c) = self.theta.sin_cos();
            // Tangential part of the effective gravity in the pivot's frame.
            let alpha = (-acc.x * c - (g - acc.y) * s) / self.r - damping * self.omega;
            self.omega = (self.omega + alpha * h).clamp(-40., 40.);
            self.theta += self.omega * h;
        }
        // Keep the angle in -π..π (the sprite looks the same a turn later).
        if self.theta > PI {
            self.theta -= TAU;
            self.alpha0 -= TAU;
        } else if self.theta < -PI {
            self.theta += TAU;
            self.alpha0 += TAU;
        }
    }

    /// Where the centre of mass is, from the pivot.
    pub fn com_offset(&self) -> Vec2 {
        Vec2::new(self.r * self.theta.sin(), self.r * self.theta.cos())
    }

    /// How fast the centre of mass moves round the pivot.
    pub fn com_velocity(&self) -> Vec2 {
        let (s, c) = self.theta.sin_cos();
        Vec2::new(self.r * self.omega * c, -self.r * self.omega * s)
    }
}

/// The speed a pet is thrown with: the pointer's plus the swing's, at most `max`.
pub fn throw_velocity(pointer: Vec2, pendulum: &Pendulum, max: f32) -> Vec2 {
    let sw = pendulum.com_velocity();
    let v = Vec2::new(pointer.x + sw.x, pointer.y + sw.y);
    let len = v.len();
    if len > max && len > 0. { Vec2::new(v.x / len * max, v.y / len * max) } else { v }
}

/// How a held pet swings: the share of gravity it feels and the damping
/// (per second). Fliers flap to stay up (lighter, slower); heavy pets swing
/// slowly and barely overshoot, light ones are livelier.
pub fn swing_params(hovers: bool, weight: f32) -> (f32, f32) {
    let w = weight.clamp(0.3, 4.).sqrt();
    let (g, damping) = if hovers { (0.35, 2.6) } else { (1., 1.3) };
    (g / w, damping * w)
}

/// The fastest a pet of `weight` can be thrown, from the fastest at weight 1.
pub fn throw_max(max: f32, weight: f32) -> f32 {
    max / weight.clamp(1., 4.).sqrt()
}

/// The turn a spinning body should end at: upright (the nearest whole turn),
/// or for a flip, at least one more whole turn in the way it spins.
pub fn spin_target(angle: f32, omega: f32, flip: bool) -> f32 {
    let turns = (angle / TAU).round();
    if !flip {
        return turns * TAU;
    }
    let dir = if omega.abs() > 0.5 { omega.signum() } else { 1. };
    let base = if dir > 0. { (angle / TAU).floor() + 1. } else { (angle / TAU).ceil() - 1. };
    let mut target = base * TAU;
    // Less than half a turn to go is no flip: one more.
    if (target - angle).abs() < PI {
        target += dir * TAU;
    }
    target
}

/// Turns a spinning body towards `target` (a stiff, critically damped spring).
pub fn spin_step(angle: f32, omega: f32, target: f32, dt: f32, stiffness: f32) -> (f32, f32) {
    let k = stiffness.max(1.);
    let c = 2. * k.sqrt();
    let n = ((dt / 0.004).ceil() as u32).clamp(1, 32);
    let h = dt / n as f32;
    let (mut a, mut w) = (angle, omega);
    for _ in 0..n {
        w += (k * (target - a) - c * w) * h;
        a += w * h;
    }
    (a, w)
}

/// How a pet comes down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    /// A little hop down: its normal landing.
    Soft,
    /// A hard landing on its feet: a bigger squash and dust.
    Hard,
    /// A superhero landing (one knee and a fist down, dust, a small shake).
    Hero,
    /// A smash: a shockwave, a crack in the "glass" and a shake.
    Smash,
}

/// Picks the landing from the downward speed (sprite pixels per second at
/// scale 1), whether it was thrown, and what the pet can do.
pub fn landing(speed: f32, thrown: bool, hero: bool, smash: bool) -> Landing {
    if smash && (speed > 330. || thrown && speed > 230.) {
        Landing::Smash
    } else if hero && (speed > 230. || thrown && speed > 120.) {
        Landing::Hero
    } else if speed > 160. {
        Landing::Hard
    } else {
        Landing::Soft
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangs_still_under_the_pivot_after_swinging() {
        // Picked up by the left ear: the body hangs off to the right, then settles below.
        let mut p = Pendulum::new(Vec2::new(20., 10.));
        assert!(p.theta > 1.);
        assert_eq!(p.rotation(), 0.);
        let mut crossed = false;
        for _ in 0..600 {
            p.step(1. / 60., Vec2::default(), 520., 1.2);
            crossed |= p.theta < -0.05;
        }
        assert!(crossed, "it swings through and overshoots");
        assert!(p.theta.abs() < 0.03, "{}", p.theta);
        // Upright sprite turned so its centre of mass is below the pivot.
        assert!((p.rotation() - p.alpha0).abs() < 0.03);
        assert!(p.com_offset().y > 0.);
    }

    #[test]
    fn swings_back_against_the_pointer_and_with_a_period() {
        let mut p = Pendulum::new(Vec2::new(0., 40.));
        // The pointer speeds up to the right: the body lags to the left.
        for _ in 0..10 {
            p.step(1. / 60., Vec2::new(3000., 0.), 520., 1.5);
        }
        assert!(p.theta < -0.1 && p.omega < 0., "{p:?}");
        // Small swings take 2π√(r/g).
        let mut p = Pendulum::new(Vec2::new(0., 40.));
        p.theta = 0.1;
        let (mut t, mut last, mut zeros) = (0., p.theta, vec![]);
        while zeros.len() < 3 && t < 10. {
            p.step(1. / 240., Vec2::default(), 520., 0.);
            t += 1. / 240.;
            if last > 0. && p.theta <= 0. {
                zeros.push(t);
            }
            last = p.theta;
        }
        let period = zeros[2] - zeros[1];
        let want = TAU * (40f32 / 520.).sqrt();
        assert!((period - want).abs() < 0.03, "{period} vs {want}");
        // An upward jerk swings nothing when hanging straight down.
        let mut p = Pendulum::new(Vec2::new(0., 40.));
        p.step(0.1, Vec2::new(0., -5000.), 520., 1.);
        assert!(p.theta.abs() < 1e-4);
    }

    #[test]
    fn throws_carry_the_swing() {
        let mut p = Pendulum::new(Vec2::new(0., 40.));
        // Swinging right through the bottom.
        p.omega = 5.;
        let v = throw_velocity(Vec2::new(100., 0.), &p, 10_000.);
        assert!((v.x - 300.).abs() < 1e-3 && v.y.abs() < 1e-3, "{v:?}");
        // Capped.
        let v = throw_velocity(Vec2::new(5000., -5000.), &p, 900.);
        assert!((v.len() - 900.).abs() < 0.5);
    }

    #[test]
    fn spins_upright_or_flips_a_whole_turn() {
        // Animals right themselves: the nearest upright.
        assert_eq!(spin_target(0.8, 3., false), 0.);
        assert_eq!(spin_target(5.9, 0., false), TAU);
        // Heroes flip at least once more in the way they spin.
        let t = spin_target(0.8, 3., true);
        assert!((t - TAU).abs() < 1e-5, "{t}");
        let t = spin_target(-0.3, -2., true);
        assert!((t + TAU).abs() < 1e-5, "{t}");
        let t = spin_target(5.9, 4., true);
        assert!((t - 2. * TAU).abs() < 1e-5, "{t}");
        // The spring gets there without overshooting much.
        let (mut a, mut w) = (0.8, 3.);
        let mut peak = 0f32;
        for _ in 0..60 {
            (a, w) = spin_step(a, w, TAU, 1. / 60., 60.);
            peak = peak.max(a);
        }
        assert!((a - TAU).abs() < 0.05 && peak < TAU + 0.3, "{a} {peak}");
    }

    #[test]
    fn heavy_pets_swing_slower_and_settle_sooner() {
        let swing = |hovers, weight| {
            let (g, d) = swing_params(hovers, weight);
            let mut p = Pendulum::new(Vec2::new(0., 40.));
            p.theta = 0.8;
            // Time to the first pass under the pivot, and the swing left after 2 s.
            let mut t = 0.;
            while p.theta > 0. && t < 5. {
                p.step(1. / 120., Vec2::default(), 2000. * g, d);
                t += 1. / 120.;
            }
            for _ in 0..240 {
                p.step(1. / 120., Vec2::default(), 2000. * g, d);
            }
            (t, p.theta.abs() + p.omega.abs() * 0.1)
        };
        let (cat_t, cat_left) = swing(false, 1.);
        let (elephant_t, elephant_left) = swing(false, 3.);
        let (owl_t, _) = swing(true, 0.6);
        assert!(elephant_t > cat_t * 1.2, "{elephant_t} vs {cat_t}");
        assert!(elephant_left < cat_left, "{elephant_left} vs {cat_left}");
        assert!(owl_t > cat_t, "fliers float: {owl_t} vs {cat_t}");
        assert!(throw_max(900., 3.) < throw_max(900., 1.));
        assert_eq!(throw_max(900., 0.5), 900.);
    }

    #[test]
    fn landings_fit_the_fall_and_the_pet() {
        assert_eq!(landing(80., false, true, true), Landing::Soft);
        assert_eq!(landing(200., false, false, false), Landing::Hard);
        assert_eq!(landing(260., false, true, false), Landing::Hero);
        assert_eq!(landing(140., true, true, false), Landing::Hero);
        assert_eq!(landing(140., false, true, false), Landing::Soft);
        assert_eq!(landing(400., false, true, true), Landing::Smash);
        assert_eq!(landing(250., true, false, true), Landing::Smash);
        assert_eq!(landing(250., false, false, true), Landing::Hard);
        assert_eq!(landing(900., true, false, false), Landing::Hard);
    }
}
