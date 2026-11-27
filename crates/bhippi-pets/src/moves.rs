//! The shapes of the scripted moves: flight paths that stay inside the
//! screen (fliers turn or dip before an edge instead of leaving), swing
//! anchors, and the cracked-glass decal a smash leaves.

use std::f32::consts::{PI, TAU};

use crate::behaviour::Rng;
use crate::physics::Vec2;
use crate::surface::Rect;

/// What happens on reaching a waypoint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Pass,
    /// From here to the next `LoopEnd` it turns with its heading.
    Loop,
    LoopEnd,
    /// Stays here this many seconds.
    Hover(f32),
    /// Breathes fire here (in the air).
    Fire,
    /// Fires its beam from here.
    Beam,
    /// Lands here (on a surface).
    Land,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Waypoint {
    /// Where the feet go.
    pub p: Vec2,
    pub act: Act,
}

const fn wp(p: Vec2, act: Act) -> Waypoint {
    Waypoint { p, act }
}

/// How a flier flies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightKind {
    /// Boot jets: a climb, a loop, a banked pass, a hover and a beam.
    Jet,
    /// Wings: a climbing arc, fire at the top, down to a surface.
    Wings,
    /// A climb then a long silent descending S (owl, a caped glider).
    Glide,
}

/// Where the feet of a pet `w`×`h` may be while flying in `area`: its
/// whole sprite stays inside, with a margin at the top so it turns before
/// it reaches the edge.
pub fn room(area: Rect, w: f32, h: f32) -> Rect {
    let x0 = area.x + w * 0.6;
    let x1 = (area.right() - w * 0.6).max(x0);
    let y0 = area.y + h * 1.15;
    let y1 = (area.bottom() - 2.).max(y0);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

pub fn clamp_to(room: &Rect, p: Vec2) -> Vec2 {
    Vec2::new(p.x.clamp(room.x, room.right()), p.y.clamp(room.y, room.bottom()))
}

/// A flight from `start` that ends landing at `land`, heading `dir` (±1)
/// first.
pub fn flight_path(
    kind: FlightKind,
    start: Vec2,
    dir: f32,
    area: Rect,
    (w, h): (f32, f32),
    land: Vec2,
    rng: &mut Rng,
) -> Vec<Waypoint> {
    let r = room(area, w, h);
    let c = |p: Vec2| clamp_to(&r, p);
    let mut out = Vec::new();
    let dir = if dir < 0. { -1. } else { 1. };
    // Turn before the side it heads for if it is close.
    let dir = if (dir > 0. && r.right() - start.x < w * 3.) || (dir < 0. && start.x - r.x < w * 3.)
    {
        -dir
    } else {
        dir
    };
    match kind {
        FlightKind::Jet => {
            let up = c(Vec2::new(start.x + dir * w * 1.5, start.y - h * 3.));
            out.push(wp(up, Act::Pass));
            // A loop, if there is room for one.
            let rad = (h * 1.6).min(r.h / 2.2).min(r.w / 2.6);
            if rad > h * 0.9 {
                let cx = (up.x + dir * w * 2.).clamp(r.x + rad, r.right() - rad);
                let cy = (up.y - rad * 0.4).clamp(r.y + rad, r.bottom() - rad - h * 0.5);
                for i in 0..=8 {
                    // Bottom, ahead, top, behind, bottom: forward and over.
                    let a = i as f32 / 8. * TAU;
                    let p = Vec2::new(cx + dir * rad * a.sin(), cy + rad * a.cos());
                    let act = match i {
                        0 => Act::Loop,
                        8 => Act::LoopEnd,
                        _ => Act::Pass,
                    };
                    out.push(wp(c(p), act));
                }
            }
            // A banked pass to the far side and back round.
            let cruise = (r.y + r.h * rng.range((0.12, 0.3))).min(start.y - h);
            let far = if dir > 0. { r.right() - w } else { r.x + w };
            out.push(wp(c(Vec2::new((start.x + far) / 2., cruise + h * 0.6)), Act::Pass));
            out.push(wp(c(Vec2::new(far, cruise)), Act::Pass));
            out.push(wp(c(Vec2::new(far - dir * w * 1.5, cruise - h * 0.8)), Act::Pass));
            // Hover, fire the beam, then down.
            let hover = c(Vec2::new(far - dir * w * 4., cruise + h * 0.4));
            out.push(wp(hover, Act::Hover(0.6)));
            out.push(wp(hover, Act::Beam));
        }
        FlightKind::Wings => {
            let top = r.y + h * rng.range((0.05, 0.4));
            let mid = c(Vec2::new(start.x + dir * w * 2., (start.y + top) / 2. + h * 0.3));
            out.push(wp(mid, Act::Pass));
            let apex = c(Vec2::new(start.x + dir * w * 4.5, top));
            out.push(wp(apex, Act::Pass));
            out.push(wp(apex, Act::Fire));
            out.push(wp(c(Vec2::new(apex.x + dir * w * 2., apex.y + h * 0.4)), Act::Pass));
        }
        FlightKind::Glide => {
            let top = r.y + h * rng.range((0.2, 0.8));
            // Already high (a perch): glide off from here, else climb first.
            let first = if start.y <= top + h * 1.5 {
                Vec2::new(start.x + dir * w * 2., start.y + h * 0.3)
            } else {
                Vec2::new(start.x + dir * w * 1.5, top)
            };
            out.push(wp(c(first), Act::Pass));
            // A long S down towards the landing spot.
            let from = out[0].p;
            for i in 1..=4 {
                let t = i as f32 / 5.;
                let x = from.x + (land.x - from.x) * t + (t * PI * 2.).sin() * w * 1.5;
                let y = from.y + (land.y - h * 1.2 - from.y) * t;
                out.push(wp(c(Vec2::new(x, y)), Act::Pass));
            }
        }
    }
    // The approach: above the landing spot, then down onto it.
    let last = out.last().map_or(start, |w| w.p);
    let side = if land.x >= last.x { -1. } else { 1. };
    out.push(wp(c(Vec2::new(land.x + side * w * 1.2, land.y - h * 1.3)), Act::Pass));
    out.push(wp(land, Act::Land));
    out
}

/// A crack in the "glass": line segments round the impact point (relative
/// to it), each with a weight (1 near the middle, thinner further out).
pub fn crack(rng: &mut Rng, radius: f32) -> Vec<(Vec2, Vec2, f32)> {
    let mut segs = Vec::new();
    let rays = 7 + (rng.next_u64() % 4) as usize;
    let mut ring_pts: Vec<[Vec2; 2]> = Vec::new();
    let start = rng.f() * TAU;
    for i in 0..rays {
        let mut a = start + i as f32 / rays as f32 * TAU + rng.range((-0.25, 0.25));
        let len = radius * rng.range((0.5, 0.9));
        let n = 4;
        let mut p = Vec2::new(a.cos() * radius * 0.06, a.sin() * radius * 0.06);
        let mut at = [p; 2];
        for k in 0..n {
            a += rng.range((-0.28, 0.28));
            let step = len / n as f32;
            let q = Vec2::new(p.x + a.cos() * step, p.y + a.sin() * step);
            let weight = 1. - k as f32 / n as f32;
            segs.push((p, q, weight));
            // A fork off the middle of some rays.
            if (k == 1 || k == 2) && rng.chance(0.45) {
                let b = a + if rng.chance(0.5) { 0.55 } else { -0.55 };
                let f1 = Vec2::new(q.x + b.cos() * step * 0.6, q.y + b.sin() * step * 0.6);
                let f2 = Vec2::new(
                    f1.x + (b + 0.2).cos() * step * 0.35,
                    f1.y + (b + 0.2).sin() * step * 0.35,
                );
                segs.push((q, f1, weight * 0.6));
                segs.push((f1, f2, weight * 0.4));
            }
            if k == 0 {
                at[0] = q;
            } else if k == 2 {
                at[1] = q;
            }
            p = q;
        }
        ring_pts.push(at);
    }
    // Rings joining neighbouring rays, with gaps.
    for ring in 0..2 {
        for i in 0..rays {
            let (a, b) = (ring_pts[i][ring], ring_pts[(i + 1) % rays][ring]);
            if rng.chance(if ring == 0 { 0.8 } else { 0.55 }) {
                // Bowed slightly inwards, as glass rings are.
                let mid = Vec2::new((a.x + b.x) * 0.46, (a.y + b.y) * 0.46);
                let w = if ring == 0 { 0.7 } else { 0.45 };
                segs.push((a, mid, w));
                segs.push((mid, b, w));
            }
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(r: &Rect, p: Vec2) -> bool {
        p.x >= r.x - 0.01
            && p.x <= r.right() + 0.01
            && p.y >= r.y - 0.01
            && p.y <= r.bottom() + 0.01
    }

    #[test]
    fn flight_paths_stay_inside_the_room() {
        let area = Rect::new(0., 0., 1600., 900.);
        let (w, h) = (64., 64.);
        let room = room(area, w, h);
        assert_eq!(room.y, 64. * 1.15);
        for seed in 1..40 {
            let mut rng = Rng::new(seed);
            for kind in [FlightKind::Jet, FlightKind::Wings, FlightKind::Glide] {
                for start in [Vec2::new(40., 900.), Vec2::new(1590., 300.), Vec2::new(800., 120.)] {
                    let land = Vec2::new(rng.range((100., 1500.)), 900.);
                    let path = flight_path(kind, start, 1., area, (w, h), land, &mut rng);
                    assert_eq!(path.last().unwrap().act, Act::Land);
                    assert_eq!(path.last().unwrap().p, land);
                    for p in &path[..path.len() - 1] {
                        assert!(inside(&room, p.p), "{kind:?} {p:?}");
                    }
                }
            }
        }
        // The jet loops when there is room, and fires its beam.
        let mut rng = Rng::new(3);
        let path = flight_path(
            FlightKind::Jet,
            Vec2::new(300., 900.),
            1.,
            area,
            (w, h),
            Vec2::new(900., 900.),
            &mut rng,
        );
        assert!(path.iter().any(|p| p.act == Act::Loop));
        assert!(path.iter().any(|p| p.act == Act::Beam));
        let wings = flight_path(
            FlightKind::Wings,
            Vec2::new(300., 900.),
            1.,
            area,
            (w, h),
            Vec2::new(900., 900.),
            &mut rng,
        );
        let fire = wings.iter().find(|p| p.act == Act::Fire).unwrap();
        assert!(fire.p.y < 400., "fire near the top: {fire:?}");
        // In a short window there is no room for a loop.
        let low = Rect::new(0., 0., 600., 200.);
        let path = flight_path(
            FlightKind::Jet,
            Vec2::new(300., 200.),
            1.,
            low,
            (w, h),
            Vec2::new(200., 200.),
            &mut rng,
        );
        assert!(!path.iter().any(|p| p.act == Act::Loop));
    }

    #[test]
    fn cracks_radiate_within_their_radius() {
        let mut rng = Rng::new(9);
        for _ in 0..20 {
            let segs = crack(&mut rng, 50.);
            assert!(segs.len() >= 7 * 4);
            for (a, b, w) in &segs {
                assert!(a.len() <= 52. && b.len() <= 52., "{a:?} {b:?}");
                assert!((0. ..=1.).contains(w));
            }
        }
    }
}
