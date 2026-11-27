//! Movement: sub-pixel positions, gravity with a little bounce, friction,
//! eased walking and jump arcs. Units are screen pixels and seconds; the
//! numbers scale with the pet's pixel size `s`, so a bigger pet moves the
//! same way, only bigger.

use crate::surface::{self, Surface};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

/// Gravity per sprite pixel of scale.
pub const GRAVITY: f32 = 520.;
/// Fastest fall, per scale.
const TERMINAL: f32 = 900.;
/// A landing faster than this (per scale) bounces once.
const BOUNCE_MIN: f32 = 260.;
const RESTITUTION: f32 = 0.28;
/// Ground friction when sliding without walking (per second).
const FRICTION: f32 = 6.;

/// What a step of the air physics ended in.
#[derive(Debug, Clone, PartialEq)]
pub enum AirResult {
    Flying,
    /// Hit the ground and bounced up a little.
    Bounced {
        surface: String,
        speed: f32,
    },
    /// Landed on this surface, with this downward speed.
    Landed {
        surface: String,
        speed: f32,
    },
}

/// The pet's body: where its feet are and how fast it goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Body {
    pub pos: Vec2,
    pub vel: Vec2,
    /// The surface it stands on.
    pub ground: Option<String>,
    /// Where that surface started last step (to ride along when it moves).
    pub ground_x0: f32,
}

impl Body {
    /// One step in the air: gravity, walls of the bounds, landing on the
    /// first surface crossed from above.
    pub fn step_air(
        &mut self,
        dt: f32,
        s: f32,
        surfaces: &[Surface],
        walls: (f32, f32),
        gravity: bool,
    ) -> AirResult {
        if gravity {
            self.vel.y = (self.vel.y + GRAVITY * s * dt).min(TERMINAL * s);
        }
        let y0 = self.pos.y;
        self.pos.x += self.vel.x * dt;
        self.pos.y += self.vel.y * dt;
        if self.pos.x < walls.0 {
            self.pos.x = walls.0;
            self.vel.x = -self.vel.x * 0.4;
        } else if self.pos.x > walls.1 {
            self.pos.x = walls.1;
            self.vel.x = -self.vel.x * 0.4;
        }
        if !gravity {
            return AirResult::Flying;
        }
        let hit = surface::crossed(surfaces, self.pos.x, y0, self.pos.y)
            .or_else(|| {
                // Below every surface (it moved): back onto the lowest one under it.
                let lowest = surfaces
                    .iter()
                    .filter(|s| s.spans(self.pos.x))
                    .max_by(|a, b| a.y.total_cmp(&b.y))?;
                (self.pos.y > lowest.y).then_some(lowest)
            })
            .cloned();
        let Some(hit) = hit else { return AirResult::Flying };
        self.pos.y = hit.y;
        let speed = self.vel.y;
        if speed > BOUNCE_MIN * s {
            self.vel.y = -speed * RESTITUTION;
            self.vel.x *= 0.7;
            return AirResult::Bounced { surface: hit.key, speed };
        }
        self.land_on(&hit);
        AirResult::Landed { surface: hit.key, speed }
    }

    pub fn land_on(&mut self, surface: &Surface) {
        self.pos.y = surface.y;
        self.vel = Vec2::default();
        self.ground = Some(surface.key.clone());
        self.ground_x0 = surface.x0;
    }

    /// Keeps a standing pet on its surface as panels move and resize.
    /// Returns false when the surface is gone or no longer under it (it
    /// should fall).
    pub fn ride(&mut self, surfaces: &[Surface]) -> bool {
        let Some(key) = &self.ground else { return false };
        let Some(s) = surface::find(surfaces, key) else {
            self.ground = None;
            return false;
        };
        // The window moved: move with it.
        let dx = s.x0 - self.ground_x0;
        if dx.abs() > 0.01 && dx.abs() < 4000. {
            self.pos.x += dx;
        }
        self.ground_x0 = s.x0;
        self.pos.y = s.y;
        if !s.spans(self.pos.x) {
            self.ground = None;
            return false;
        }
        true
    }

    /// Slides to a stop (after a dash or a throw that landed).
    pub fn friction(&mut self, dt: f32) {
        self.vel.x *= (1. - FRICTION * dt).max(0.);
        if self.vel.x.abs() < 1. {
            self.vel.x = 0.;
        }
    }
}

/// Walking with ease-in and ease-out: speeds up to `max` with `accel`, and
/// slows so it stops exactly on the target.
pub fn walk_step(x: f32, vx: f32, target: f32, max: f32, accel: f32, dt: f32) -> (f32, f32, bool) {
    let dist = target - x;
    if dist.abs() < 0.5 && vx.abs() < accel * dt * 1.5 {
        return (target, 0., true);
    }
    let dir = dist.signum();
    // The speed it can still brake from in the distance left.
    let brake = (2. * accel * dist.abs()).sqrt();
    let want = dir * max.min(brake);
    let dv = (want - vx).clamp(-accel * dt, accel * dt);
    let nvx = vx + dv;
    let mut nx = x + nvx * dt;
    // Never overshoot.
    if (target - nx).signum() != dir {
        nx = target;
        return (nx, 0., true);
    }
    (nx, nvx, false)
}

/// The launch speed for a jump from `from` to `to` that rises `apex` above
/// the higher of the two (gravity `g`).
pub fn jump_velocity(from: Vec2, to: Vec2, apex: f32, g: f32) -> Vec2 {
    let top = from.y.min(to.y) - apex.max(1.);
    let up = from.y - top;
    let down = to.y - top;
    let vy = -(2. * g * up).sqrt();
    let t = (2. * up / g).sqrt() + (2. * down / g).sqrt();
    Vec2::new((to.x - from.x) / t.max(0.05), vy)
}

/// Smooth 0..1 ease in and out.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::SurfaceKind;

    fn floor(y: f32) -> Surface {
        Surface { key: "floor".into(), kind: SurfaceKind::Floor, x0: 0., x1: 1000., y }
    }
    fn panel(y: f32) -> Surface {
        Surface { key: "panel".into(), kind: SurfaceKind::Panel, x0: 100., x1: 300., y }
    }

    /// Runs the air physics until it lands, returning where.
    fn drop(body: &mut Body, surfaces: &[Surface]) -> (String, u32) {
        let mut bounces = 0;
        for _ in 0..2000 {
            match body.step_air(1. / 60., 2., surfaces, (0., 1000.), true) {
                AirResult::Landed { surface, .. } => return (surface, bounces),
                AirResult::Bounced { .. } => bounces += 1,
                AirResult::Flying => {}
            }
        }
        panic!("never landed: {body:?}");
    }

    #[test]
    fn falls_onto_the_first_surface_below() {
        let s = [panel(300.), floor(800.)];
        let mut body = Body { pos: Vec2::new(200., 0.), ..Default::default() };
        let (on, _) = drop(&mut body, &s);
        assert_eq!(on, "panel");
        assert_eq!(body.pos.y, 300.);
        assert_eq!(body.ground.as_deref(), Some("panel"));
        // Beside the panel it goes all the way to the floor.
        let mut body = Body { pos: Vec2::new(500., 0.), ..Default::default() };
        let (on, bounces) = drop(&mut body, &s);
        assert_eq!((on.as_str(), body.pos.y), ("floor", 800.));
        assert!(bounces >= 1, "a long fall bounces");
    }

    #[test]
    fn surfaces_are_one_way() {
        // Starting below the panel, it passes up through it and lands back on it.
        let s = [panel(300.), floor(800.)];
        let mut body =
            Body { pos: Vec2::new(200., 400.), vel: Vec2::new(0., -900.), ..Default::default() };
        let (on, _) = drop(&mut body, &s);
        assert_eq!(on, "panel");
    }

    #[test]
    fn walls_keep_it_inside() {
        let s = [floor(800.)];
        let mut body =
            Body { pos: Vec2::new(990., 700.), vel: Vec2::new(800., 0.), ..Default::default() };
        drop(&mut body, &s);
        assert!(body.pos.x <= 1000. && body.pos.x >= 0.);
    }

    #[test]
    fn rides_moving_surfaces_and_falls_off_gone_ones() {
        let mut body = Body { pos: Vec2::new(150., 300.), ..Default::default() };
        body.land_on(&panel(300.));
        let moved = Surface { x0: 150., x1: 350., y: 320., ..panel(0.) };
        assert!(body.ride(std::slice::from_ref(&moved)));
        assert_eq!(body.pos, Vec2::new(200., 320.));
        assert!(!body.ride(&[floor(800.)]));
        assert_eq!(body.ground, None);
    }

    #[test]
    fn walking_eases_in_and_stops_on_target() {
        let (mut x, mut vx) = (0., 0.);
        let mut speeds = vec![];
        for _ in 0..600 {
            let (nx, nvx, done) = walk_step(x, vx, 300., 120., 400., 1. / 60.);
            x = nx;
            vx = nvx;
            speeds.push(vx);
            if done {
                break;
            }
        }
        assert_eq!(x, 300.);
        assert!(speeds[0] < 10., "starts slowly");
        assert!(speeds.iter().cloned().fold(0., f32::max) <= 120.);
        assert!(speeds[speeds.len() - 2] < 40., "slows before stopping");
    }

    #[test]
    fn jump_arcs_reach_the_target() {
        let g = GRAVITY * 2.;
        let s = [Surface { x0: 380., x1: 520., ..panel(200.) }, floor(800.)];
        let from = Vec2::new(100., 800.);
        let to = Vec2::new(450., 200.);
        let mut body =
            Body { pos: from, vel: jump_velocity(from, to, 40., g), ..Default::default() };
        let (on, _) = drop(&mut body, &s);
        assert_eq!(on, "panel");
        assert!((body.pos.x - 450.).abs() < 12., "{}", body.pos.x);
    }

    #[test]
    fn easing() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        assert!((ease(0.5) - 0.5).abs() < 1e-6);
        assert!(ease(0.1) < 0.1);
    }
}
