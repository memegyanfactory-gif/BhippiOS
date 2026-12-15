//! The look of the "in control" overlay, as pure functions shared by the
//! native overlay (painted pixel by pixel into layered windows) and the
//! app's in-window preview: a soft toxic-green glow along the screen's
//! edges with two bright comets travelling round it, and a ripple where
//! each click lands.

/// Bhippi's toxic green, #3BE47A.
pub const GREEN: (u8, u8, u8) = (0x3B, 0xE4, 0x7A);
/// Only these local labels may reach the overlay. No arguments or window text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Action {
    Read,
    Move,
    Click,
    Double,
    Type,
    Key,
    Up,
    Down,
    Left,
    Right,
    Approval,
    Wait,
    Drag,
}

impl Action {
    pub const ALL: [Self; 13] = [
        Self::Read,
        Self::Move,
        Self::Click,
        Self::Double,
        Self::Type,
        Self::Key,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Approval,
        Self::Wait,
        Self::Drag,
    ];
    pub fn phrase(self) -> &'static str {
        match self {
            Self::Read => "Reading screen",
            Self::Move => "Moving pointer",
            Self::Click => "Clicking",
            Self::Double => "Double-clicking",
            Self::Type => "Typing text",
            Self::Key => "Pressing keys",
            Self::Up => "Scrolling up",
            Self::Down => "Scrolling down",
            Self::Left => "Scrolling left",
            Self::Right => "Scrolling right",
            Self::Approval => "Needs approval",
            Self::Wait => "Waiting",
            Self::Drag => "Dragging",
        }
    }
    pub fn scroll(dx: i32, dy: i32) -> Self {
        if dy > 0 {
            Self::Down
        } else if dy < 0 {
            Self::Up
        } else if dx > 0 {
            Self::Right
        } else if dx < 0 {
            Self::Left
        } else {
            Self::Move
        }
    }
}

/// Use the other side at screen edges. Never cover the top Stop pill.
pub fn badge_origin(
    pointer: (i32, i32),
    size: (i32, i32),
    screen: (i32, i32),
    gap: i32,
    stop_bottom: i32,
) -> (i32, i32) {
    let (x, y) = pointer;
    let (w, h) = size;
    let left = if x + gap + w <= screen.0 { x + gap } else { x - gap - w };
    let top = if y + gap + h <= screen.1 { y + gap } else { y - gap - h };
    (
        left.clamp(0, (screen.0 - w).max(0)),
        top.clamp(stop_bottom.min((screen.1 - h).max(0)), (screen.1 - h).max(0)),
    )
}

#[test]
fn badge_stays_inside_screen_and_uses_only_known_phrases() {
    for action in Action::ALL {
        assert_eq!(Action::ALL[action as usize], action);
        assert!(action.phrase().len() <= 16);
    }
    assert_eq!(Action::scroll(0, 1), Action::Down);
    assert_eq!(Action::scroll(-1, 0), Action::Left);
    for (x, y) in [(0, 0), (799, 0), (799, 599), (0, 599), (400, 300)] {
        let (l, t) = badge_origin((x, y), (132, 24), (800, 600), 20, 60);
        assert!(l >= 0 && t >= 60 && l + 132 <= 800 && t + 24 <= 600);
        assert!(x < l || x >= l + 132);
    }
}

/// One lap of the travelling comets, in seconds.
pub const LAP_S: f32 = 6.;
/// How far the glow reaches in from the edge, in pixels.
pub const GLOW_PX: u32 = 26;
/// A click's ripple, in seconds.
pub const RIPPLE_S: f32 = 0.6;
/// The ripple's largest radius, in pixels.
pub const RIPPLE_MAX_PX: f32 = 44.;

/// The point `u` (0–1, clockwise from the top-left corner) along the edge
/// of a `w` × `h` rectangle.
pub fn perimeter_point(u: f32, w: f32, h: f32) -> (f32, f32) {
    let p = 2. * (w + h);
    let mut s = u.rem_euclid(1.) * p;
    if s < w {
        return (s, 0.);
    }
    s -= w;
    if s < h {
        return (w, s);
    }
    s -= h;
    if s < w {
        return (w - s, h);
    }
    s -= w;
    (0., h - s)
}

/// Where along the edge (0–1, clockwise from the top-left) the point
/// `(x, y)` is closest to, and its distance from that edge.
pub fn perimeter_position(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let p = 2. * (w + h);
    let (top, right, bottom, left) = (y, w - x, h - y, x);
    let nearest = top.min(right).min(bottom).min(left);
    let s = if nearest == top {
        x
    } else if nearest == right {
        w + y
    } else if nearest == bottom {
        w + h + (w - x)
    } else {
        2. * w + h + (h - y)
    };
    ((s / p).rem_euclid(1.), nearest.max(0.))
}

/// The comets' positions (0–1 along the edge) at `t` seconds: two, on
/// opposite sides.
pub fn comets(t: f32) -> [f32; 2] {
    let u = (t / LAP_S).rem_euclid(1.);
    [u, (u + 0.5).rem_euclid(1.)]
}

/// The glow's opacity (0–1) at a point `distance` pixels in from the edge,
/// at `along` (0–1) round it, at `t` seconds: a thin bright line at the
/// edge fading inwards, lit up where a comet passes.
pub fn glow_alpha(distance: f32, along: f32, t: f32) -> f32 {
    if distance > GLOW_PX as f32 {
        return 0.;
    }
    let falloff = (-distance / 7.).exp();
    let line = if distance < 2. { 0.85 } else { 0. };
    let boost = comets(t)
        .iter()
        .map(|c| {
            let d = (along - c).rem_euclid(1.);
            let d = d.min(1. - d);
            // A head and a longer tail behind it (clockwise travel).
            let behind = (c - along).rem_euclid(1.) < 0.5;
            let width = if behind { 0.07 } else { 0.025 };
            (-(d / width).powi(2)).exp()
        })
        .fold(0f32, f32::max);
    let base = 0.3 * falloff + line * 0.35;
    (base + boost * (0.55 * falloff + line * 0.4)).clamp(0., 1.)
}

/// A click's ripple `t` seconds after it landed: its radius and opacity,
/// `None` once it is gone.
pub fn ripple(t: f32) -> Option<(f32, f32)> {
    if !(0. ..RIPPLE_S).contains(&t) {
        return None;
    }
    let k = t / RIPPLE_S;
    let eased = 1. - (1. - k).powi(3);
    Some((6. + (RIPPLE_MAX_PX - 6.) * eased, (1. - k).powi(2)))
}

/// The ripple's opacity at `r` pixels from its centre, `t` seconds in: a
/// ring with a fading dot in the middle.
pub fn ripple_alpha(r: f32, t: f32) -> f32 {
    let Some((radius, alpha)) = ripple(t) else { return 0. };
    let ring = (1. - ((r - radius).abs() / 2.5)).clamp(0., 1.);
    let dot = if t < RIPPLE_S * 0.5 {
        (1. - (r / 6.)).clamp(0., 1.) * (1. - t / (RIPPLE_S * 0.5))
    } else {
        0.
    };
    (ring * alpha + dot * 0.9).clamp(0., 1.)
}

/// Premultiplied BGRA for the green at `alpha`.
pub fn green_bgra(alpha: f32) -> [u8; 4] {
    let (r, g, b) = GREEN;
    bgra([r, g, b], alpha)
}

/// Premultiplied BGRA for an RGB colour at `alpha`.
pub fn bgra(colour: [u8; 3], alpha: f32) -> [u8; 4] {
    let a = alpha.clamp(0., 1.);
    let m = |c: u8| (f32::from(c) * a).round() as u8;
    [m(colour[2]), m(colour[1]), m(colour[0]), (a * 255.).round() as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_perimeter_goes_round_clockwise() {
        let (w, h) = (100., 50.);
        assert_eq!(perimeter_point(0., w, h), (0., 0.));
        assert_eq!(perimeter_point(100. / 300., w, h), (100., 0.));
        assert_eq!(perimeter_point(150. / 300., w, h), (100., 50.));
        assert_eq!(perimeter_point(250. / 300., w, h), (0., 50.));
        assert_eq!(perimeter_point(1.25, w, h), perimeter_point(0.25, w, h));
        // And back: a point's position along the edge.
        for u in [0.1, 0.4, 0.6, 0.9] {
            let (x, y) = perimeter_point(u, w, h);
            let (back, d) = perimeter_position(x, y, w, h);
            assert!((back - u).abs() < 1e-4, "{u} → {back}");
            assert_eq!(d, 0.);
        }
        assert_eq!(perimeter_position(50., 10., w, h).1, 10.);
    }

    #[test]
    fn the_glow_hugs_the_edge_and_brightens_under_a_comet() {
        let t = 0.;
        let [comet, other] = comets(t);
        assert_eq!((comet, other), (0., 0.5));
        let at_comet = glow_alpha(0., comet, t);
        let away = glow_alpha(0., 0.25, t);
        assert!(at_comet > away + 0.2, "{at_comet} vs {away}");
        assert!(glow_alpha(0., 0.25, t) > glow_alpha(12., 0.25, t));
        assert_eq!(glow_alpha(GLOW_PX as f32 + 1., comet, t), 0.);
        // The comets travel: a quarter lap later they are a quarter round.
        assert!((comets(LAP_S / 4.)[0] - 0.25).abs() < 1e-5);
        for d in [0., 1., 5., 20.] {
            for u in [0., 0.3, 0.7] {
                assert!((0. ..=1.).contains(&glow_alpha(d, u, 1.3)));
            }
        }
    }

    #[test]
    fn a_ripple_grows_and_fades() {
        let (r0, a0) = ripple(0.).unwrap();
        let (r1, a1) = ripple(RIPPLE_S * 0.8).unwrap();
        assert!(r1 > r0 && a1 < a0);
        assert_eq!(ripple(RIPPLE_S), None);
        assert_eq!(ripple(-0.1), None);
        assert!(ripple_alpha(0., 0.) > 0.8, "the dot where it landed");
        assert_eq!(ripple_alpha(30., RIPPLE_S + 0.1), 0.);
    }

    #[test]
    fn green_is_premultiplied() {
        assert_eq!(green_bgra(1.), [0x7A, 0xE4, 0x3B, 255]);
        assert_eq!(green_bgra(0.), [0, 0, 0, 0]);
        let half = green_bgra(0.5);
        assert_eq!(half[3], 128);
        assert!(half[1] <= half[3]);
    }
}
