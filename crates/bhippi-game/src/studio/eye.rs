//! Where each of the Model editor's four views is seen from, and how Alt
//! drags, the wheel and framing move it. Nothing else does: choosing and
//! editing never turn a view.

use bhippi_texture::view::Camera;

type V3 = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Persp,
    Front,
    Side,
}

impl Side {
    /// As they lie on screen: left to right, top to bottom.
    pub const ALL: [Self; 4] = [Self::Top, Self::Persp, Self::Front, Self::Side];

    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Persp => "persp",
            Self::Front => "front",
            Self::Side => "side",
        }
    }
}

/// The tangent of half the perspective view's height (about a 35 mm lens).
const HALF: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub side: Side,
    /// Degrees round the up axis, and above the ground.
    pub yaw: f32,
    pub pitch: f32,
    /// What it turns round.
    pub target: V3,
    /// Metres to the target; in a flat view, half the height shown.
    pub reach: f32,
}

impl Eye {
    pub fn new(side: Side) -> Self {
        let reach = if side == Side::Persp { 4.0 } else { 1.0 };
        Self { side, yaw: 40.0, pitch: 26.0, target: [0.0; 3], reach }
    }

    pub fn flat(&self) -> bool {
        self.side != Side::Persp
    }

    pub fn camera(&self, size: [f32; 2]) -> Camera {
        let (right, up, back) = match self.side {
            Side::Top => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
            Side::Front => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            Side::Side => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            Side::Persp => {
                let (s, c) = self.yaw.to_radians().sin_cos();
                let (t, d) = self.pitch.to_radians().sin_cos();
                ([c, 0.0, -s], [-s * t, d, -c * t], [s * d, t, c * d])
            }
        };
        // A flat view stands well clear of the model.
        let away = if self.flat() { 40.0 * self.reach.max(1.0) } else { self.reach };
        Camera {
            eye: [0, 1, 2].map(|k| self.target[k] + back[k] * away),
            right,
            up,
            back,
            half: if self.flat() { self.reach } else { HALF },
            flat: self.flat(),
            size,
        }
    }

    /// Alt + left drag. A flat view does not turn.
    pub fn turn(&mut self, dx: f32, dy: f32) {
        if !self.flat() {
            self.yaw = (self.yaw - dx * 0.4).rem_euclid(360.0);
            self.pitch = (self.pitch + dy * 0.4).clamp(-89.0, 89.0);
        }
    }

    /// The view follows the hand by this many pixels.
    pub fn slide(&mut self, dx: f32, dy: f32, size: [f32; 2]) {
        let c = self.camera(size);
        let k = c.pixel(self.target);
        for i in 0..3 {
            self.target[i] += (c.up[i] * dy - c.right[i] * dx) * k;
        }
    }

    /// Nearer (below 1) or farther, keeping what is at a pixel there.
    pub fn zoom(&mut self, times: f32, at: [f32; 2], size: [f32; 2]) {
        let reach = (self.reach * times).clamp(0.01, 2000.0);
        let times = reach / self.reach;
        let c = self.camera(size);
        let k = c.pixel(self.target);
        let (x, y) = (at[0] - size[0] / 2.0, size[1] / 2.0 - at[1]);
        for i in 0..3 {
            self.target[i] += (c.right[i] * x + c.up[i] * y) * k * (1.0 - times);
        }
        self.reach = reach;
    }

    /// Shows a box whole, from the same direction.
    pub fn frame(&mut self, lo: V3, hi: V3, size: [f32; 2]) {
        self.target = [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5);
        let half: f32 = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt() * 0.5;
        // In a narrow view the width decides.
        let narrow = (size[0] / size[1].max(1.0)).min(1.0);
        let room = half.max(0.02) * 1.15 / narrow;
        self.reach = if self.flat() { room } else { room / (HALF / (1.0 + HALF * HALF).sqrt()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [800.0, 500.0];

    #[test]
    fn each_view_looks_the_way_mayas_does() {
        let at = |side, p| {
            let q = Eye::new(side).camera(SIZE).project(p).unwrap();
            [q[0] > 401.0, q[1] < 249.0]
        };
        let (x, y, z) = ([0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.5]);
        // Right of the middle; above it.
        assert_eq!(at(Side::Front, x), [true, false]);
        assert_eq!(at(Side::Front, y), [false, true]);
        assert_eq!(at(Side::Top, x), [true, false]);
        assert_eq!(at(Side::Top, z), [false, false], "Z runs down the screen");
        assert_eq!(at(Side::Side, z), [false, false], "Z runs to the left");
        assert_eq!(at(Side::Side, y), [false, true]);
        assert_eq!(at(Side::Persp, y), [false, true]);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        for side in Side::ALL {
            let mut e = Eye::new(side);
            e.target = [0.3, 0.1, -0.2];
            let at = [610.0, 120.0];
            let c = e.camera(SIZE);
            let (o, d) = c.ray(at[0], at[1]);
            let on = |o: V3, d: V3| {
                let dot = |a: V3, b: V3| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
                let to = [0, 1, 2].map(|k| e.target[k] - o[k]);
                let t = dot(to, c.back) / dot(d, c.back);
                [0, 1, 2].map(|k| o[k] + d[k] * t)
            };
            let p = on(o, d);
            let mut f = e;
            f.zoom(0.6, at, SIZE);
            assert!((f.reach / e.reach - 0.6).abs() < 1e-5);
            let q = f.camera(SIZE).project(p).unwrap();
            assert!((q[0] - at[0]).abs() < 0.5 && (q[1] - at[1]).abs() < 0.5, "{side:?} {q:?}");
        }
    }

    #[test]
    fn sliding_follows_the_hand_and_flat_views_do_not_turn() {
        for side in Side::ALL {
            let mut e = Eye::new(side);
            e.slide(40.0, -25.0, SIZE);
            let q = e.camera(SIZE).project([0.0; 3]).unwrap();
            assert!((q[0] - 440.0).abs() < 0.5 && (q[1] - 225.0).abs() < 0.5, "{side:?} {q:?}");
            let before = e.camera(SIZE);
            e.turn(50.0, 10.0);
            assert_eq!(e.camera(SIZE) == before, side != Side::Persp);
        }
    }

    #[test]
    fn framing_shows_all_of_it() {
        let (lo, hi) = ([-1.0, 0.0, -0.5], [3.0, 1.0, 0.5]);
        for size in [SIZE, [300.0, 700.0]] {
            for side in Side::ALL {
                let mut e = Eye::new(side);
                e.frame(lo, hi, size);
                let c = e.camera(size);
                for i in 0..8 {
                    let p = [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
                    let q = c.project(p).unwrap();
                    assert!(q[0] > 0.0 && q[1] > 0.0 && q[0] < size[0] && q[1] < size[1]);
                }
            }
        }
    }
}
