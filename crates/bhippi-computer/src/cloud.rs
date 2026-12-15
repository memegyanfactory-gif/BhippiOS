//! The cloud under the pointer while the agent is in control: a round ring
//! of soft puffs centred on the pointer, white and lit from the top, with a
//! shadow at 6 % so it does not look flat. It is alive: every puff breathes,
//! the ring turns slowly, it trails the pointer and stretches the way it
//! travels, leaves small puffs behind, squeezes and bursts on a click, and
//! shows what the agent is doing (a band sweeping across while it reads,
//! arrows while it scrolls, an arc while it waits, amber while it needs an
//! approval). It takes a darker underside and a clearer edge on light
//! screens so it always shows.
//!
//! Pure: [`Motion`] is the cloud's state, stepped once a frame, and
//! [`paint`] turns a [`Frame`] into pixels. The overlay shows them in a
//! click-through window under the real pointer. Lengths here are in pixels
//! at 100 % scale ("units"); [`paint`] takes the monitor's scale.

use crate::draw::{Tone, over};

/// The cloud's window: a square this many units wide, centred on the cloud's
/// resting place.
pub const SIZE: f32 = 176.;
/// The cloud's resting centre from the pointer's tip (the middle of the arrow).
pub const CENTRE: (f32, f32) = (6., 8.);
/// The shadow's strength (the owner's 6 %).
pub const SHADOW: f32 = 0.06;
/// Puffs in the ring (one more sits in the middle).
pub const PUFFS: usize = 9;
/// How long a small puff left behind lasts, in seconds.
pub const WISP_S: f32 = 0.75;
const AMBER: [u8; 3] = [0xF5, 0xB8, 0x3D];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// What the agent is doing, as the cloud shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mood {
    /// Moving, clicking, dragging: nothing extra.
    #[default]
    Plain,
    /// Looking at the screen: a soft blue band sweeps across.
    Read,
    /// Typing, pressing keys or scrolling: the ring turns faster and beats.
    Busy,
    /// Waiting: a thin arc circles the cloud.
    Wait,
    /// Waiting for the user's approval: amber, pulsing.
    Ask,
}

/// A small puff left behind or thrown out by a click.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wisp {
    /// Where it started, from the window's centre (units).
    pub at: (f32, f32),
    /// How far it drifts over its life.
    pub drift: (f32, f32),
    /// Seconds since it appeared.
    pub age: f32,
}

/// Everything [`paint`] needs for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Seconds since the cloud appeared.
    pub t: f32,
    /// The ring's turn, in radians.
    pub spin: f32,
    /// A beat (1 just after a key, fading to 0): the puffs swell.
    pub bump: f32,
    /// A burst (1 just after a click, fading to 0): the puffs fly out.
    pub pop: f32,
    /// How hard it is squeezed (1 while a click lands, fading to 0).
    pub press: f32,
    pub tone: Tone,
    pub mood: Mood,
    /// Scrolling: `Some(true)` up, `Some(false)` down.
    pub scroll: Option<bool>,
    /// The cloud's place from the window's centre (it trails the pointer).
    pub offset: (f32, f32),
    /// The stretch's direction (radians) and amount (0 to 1).
    pub stretch: (f32, f32),
    pub wisps: Vec<Wisp>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            t: 0.,
            spin: 0.,
            bump: 0.,
            pop: 0.,
            press: 0.,
            tone: Tone::Dark,
            mood: Mood::Plain,
            scroll: None,
            offset: (0., 0.),
            stretch: (0., 0.),
            wisps: Vec::new(),
        }
    }
}

/// The puffs' centres and radii this frame: the ring, then the middle one.
pub fn puffs(f: &Frame) -> [(f32, f32, f32); PUFFS + 1] {
    std::array::from_fn(|i| {
        if i == PUFFS {
            return (0., 0., 17. + f.bump * 1.5 + f.pop * 3.);
        }
        let k = i as f32;
        let a = f.spin + k * std::f32::consts::TAU / PUFFS as f32;
        let ring = 14.5 + f.pop * 6. + 1.3 * (f.t * 1.3 + k * 1.7).sin();
        let r = 9. + 1.2 * (f.t * 1.9 + k * 2.3).sin() + f.bump * 1.8;
        (a.cos() * ring, a.sin() * ring, r)
    })
}

/// The cloud's state between frames.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Motion {
    t: f32,
    spin: f32,
    bump: f32,
    pop: f32,
    press: f32,
    /// Where the cloud is (it follows the pointer a little behind), in units.
    at: Option<(f32, f32)>,
    pointer: (f32, f32),
    travelled: f32,
    beat: f32,
    /// Small puffs, in screen units.
    wisps: Vec<Wisp>,
}

impl Motion {
    /// One frame: `dt` seconds on, with the pointer at `pointer` (units).
    pub fn step(&mut self, dt: f32, pointer: (f32, f32), mood: Mood) {
        let dt = dt.clamp(0., 0.1);
        self.t += dt;
        self.spin += dt
            * match mood {
                Mood::Busy => 1.5,
                Mood::Wait | Mood::Ask => 0.7,
                _ => 0.28,
            };
        self.bump *= (-dt * 9.).exp();
        self.pop *= (-dt * 6.).exp();
        self.press *= (-dt * 12.).exp();
        if mood == Mood::Busy {
            // A beat for the keys going in.
            self.beat += dt;
            if self.beat >= 0.14 {
                self.beat = 0.;
                self.bump = 1.;
            }
        }
        self.pointer = pointer;
        let at = self.at.get_or_insert(pointer);
        let before = *at;
        // A pointer that jumped far (a new place, not a glide): go with it.
        if (pointer.0 - at.0).hypot(pointer.1 - at.1) > 400. {
            *at = pointer;
        }
        let k = 1. - (-dt * 13.).exp();
        at.0 += (pointer.0 - at.0) * k;
        at.1 += (pointer.1 - at.1) * k;
        self.travelled += (at.0 - before.0).hypot(at.1 - before.1);
        if self.travelled > 30. {
            self.travelled = 0.;
            let lag = (at.0 - pointer.0, at.1 - pointer.1);
            let place = (at.0 + CENTRE.0 + lag.0 * 0.9, at.1 + CENTRE.1 + lag.1 * 0.9);
            self.wisps.push(Wisp { at: place, drift: (0., 0.), age: 0. });
        }
        for wisp in &mut self.wisps {
            wisp.age += dt;
        }
        self.wisps.retain(|w| w.age < WISP_S);
    }

    /// A click landed: squeeze, and throw small puffs outwards.
    pub fn click(&mut self) {
        self.pop = 1.;
        self.press = 1.;
        let centre = (self.pointer.0 + CENTRE.0, self.pointer.1 + CENTRE.1);
        for i in 0..7 {
            let a = i as f32 / 7. * std::f32::consts::TAU + 0.4;
            let (c, s) = (a.cos(), a.sin());
            self.wisps.push(Wisp {
                at: (centre.0 + c * 20., centre.1 + s * 20.),
                drift: (c * 22., s * 22.),
                age: 0.,
            });
        }
    }

    /// A key went in: the puffs swell once.
    pub fn beat(&mut self) {
        self.bump = 1.;
    }

    /// The frame to paint, for a window centred on the pointer's resting centre.
    pub fn frame(&self, tone: Tone, mood: Mood, scroll: Option<bool>) -> Frame {
        let at = self.at.unwrap_or(self.pointer);
        let lag = (at.0 - self.pointer.0, at.1 - self.pointer.1);
        let far = lag.0.hypot(lag.1);
        // The cloud never leaves its window, however fast the pointer goes.
        let reach = (far * 0.6).min(40.) / far.max(1e-3);
        let home = (self.pointer.0 + CENTRE.0, self.pointer.1 + CENTRE.1);
        Frame {
            t: self.t,
            spin: self.spin,
            bump: self.bump,
            pop: self.pop,
            press: self.press,
            tone,
            mood,
            scroll,
            offset: (lag.0 * reach, lag.1 * reach),
            stretch: (lag.1.atan2(lag.0), (far / 42.).min(1.)),
            wisps: self
                .wisps
                .iter()
                .map(|w| Wisp { at: (w.at.0 - home.0, w.at.1 - home.1), ..*w })
                .collect(),
        }
    }
}

fn mix(a: [u8; 3], b: [u8; 3], k: f32) -> [u8; 3] {
    let k = k.clamp(0., 1.);
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * k) as u8)
}

/// The underside's colour, the edge's strength and the body's opacity.
fn palette(f: &Frame) -> ([u8; 3], f32, f32) {
    let (under, rim, body) = match f.tone {
        Tone::Dark => ([0xC9, 0xD3, 0xE6], 0.10, 0.90),
        Tone::Light => ([0x8F, 0xA0, 0xC4], 0.60, 0.96),
    };
    (if f.mood == Mood::Ask { [0xF2, 0xCF, 0x8A] } else { under }, rim, body)
}

/// Paints the frame into `size` × `size` premultiplied BGRA pixels (cleared
/// first), at the monitor's `scale`.
pub fn paint(pixels: &mut [u8], size: u32, scale: f32, f: &Frame) {
    pixels.fill(0);
    let n = size as i32;
    let half = size as f32 / 2.;
    let unit = |v: i32| (v as f32 + 0.5 - half) / scale;
    let cell = |u: f32| (u * scale + half) as i32;
    let ink = f.tone.ink();
    let mut region =
        |c: (f32, f32), r: f32, cover: &mut dyn FnMut((f32, f32)) -> ([u8; 3], f32)| {
            let (x0, x1) = (cell(c.0 - r).clamp(0, n), (cell(c.0 + r) + 1).clamp(0, n));
            let (y0, y1) = (cell(c.1 - r).clamp(0, n), (cell(c.1 + r) + 1).clamp(0, n));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (colour, alpha) = cover((unit(x), unit(y)));
                    if alpha > 0. {
                        let i = ((y * n + x) * 4) as usize;
                        over(&mut pixels[i..i + 4], colour, alpha);
                    }
                }
            }
        };
    let (under, rim, body) = palette(f);
    // Waiting for an approval: an amber pulse spreading from behind the cloud.
    if f.mood == Mood::Ask {
        let k = (f.t / 1.3).fract();
        let r = 29. * (0.8 + 0.75 * k);
        region(f.offset, r + 1., &mut |p| {
            let d = (p.0 - f.offset.0).hypot(p.1 - f.offset.1);
            (AMBER, ((r - d) * scale + 0.5).clamp(0., 1.) * 0.3 * (1. - k))
        });
    }
    // The small puffs left behind.
    for wisp in &f.wisps {
        let k = (wisp.age / WISP_S).clamp(0., 1.);
        let c = (wisp.at.0 + wisp.drift.0 * k, wisp.at.1 + wisp.drift.1 * k);
        let (r, a) = (6.5 * (1. - 0.7 * k), 0.85 * (1. - k));
        region(c, r + 1.5, &mut |p| {
            let d = (p.0 - c.0).hypot(p.1 - c.1);
            let inside = ((r - d) * scale + 0.5).clamp(0., 1.);
            if inside >= 1. {
                (mix(WHITE, [0xD3, 0xDB, 0xEA], (p.1 - c.1 + r) / (2. * r)), a)
            } else {
                // A thin edge so it shows on white.
                let edge = ((r + 0.7 - d) * scale + 0.5).clamp(0., 1.);
                (mix([0x14, 0x1A, 0x30], WHITE, inside), a * (inside + (edge - inside) * 0.25))
            }
        });
    }
    // The cloud: its shadow, its edge and its lit body.
    let list = puffs(f);
    let (sin, cos) = f.stretch.0.sin_cos();
    let squeeze = 1. - 0.16 * f.press.clamp(0., 1.);
    let (long, short) = ((1. + f.stretch.1 * 0.16) * squeeze, (1. - f.stretch.1 * 0.10) * squeeze);
    // A window point in the cloud's own space (before its stretch and squeeze).
    let local = |p: (f32, f32)| {
        let q = (p.0 - f.offset.0, p.1 - f.offset.1);
        let (a, b) = ((q.0 * cos + q.1 * sin) / long, (-q.0 * sin + q.1 * cos) / short);
        (a * cos - b * sin, a * sin + b * cos)
    };
    let distance = |q: (f32, f32)| {
        list.iter().map(|(x, y, r)| (q.0 - x).hypot(q.1 - y) - r).fold(f32::MAX, f32::min)
    };
    let scan = {
        let k = (f.t / 1.5).fract();
        let eased = if k < 0.5 { 2. * k * k } else { 1. - (-2. * k + 2.).powi(2) / 2. };
        -46. + 92. * eased
    };
    region(f.offset, 54., &mut |p| {
        let q = local(p);
        let d = distance(q);
        let cover = (0.5 - d * scale).clamp(0., 1.);
        // Behind the body: the thin edge over the shadow falling below.
        let (behind, behind_a) = if cover < 1. {
            let edge = (0.5 - (d - 0.8) * scale).clamp(0., 1.) * rim;
            let below = distance((q.0, q.1 - 6.));
            let shade = (0.5 - below / 10.).clamp(0., 1.) * SHADOW;
            let a = edge + shade * (1. - edge);
            (mix([0, 0, 0], [0x14, 0x1A, 0x30], edge / a.max(0.001)), a)
        } else {
            ([0, 0, 0], 0.)
        };
        if cover <= 0. {
            return (behind, behind_a);
        }
        // White at the top to the underside's colour at the bottom.
        let mut colour = mix(WHITE, under, ((q.1 + 33.) / 66. - 0.12) / 0.88);
        // Each puff is lit from the upper left.
        for (x, y, r) in list {
            if (q.0 - x).hypot(q.1 - y) < r {
                let h = (q.0 - (x - 0.28 * r)).hypot(q.1 - (y - 0.44 * r)) / (1.6 * r);
                let light =
                    if h < 0.55 { 1. - h / 0.55 * 0.5 } else { 0.5 * (1. - (h - 0.55) / 0.45) };
                colour = mix(colour, WHITE, light);
            }
        }
        if f.mood == Mood::Ask {
            colour = mix(colour, [0xFF, 0xD9, 0x8A], 0.45);
        }
        if f.mood == Mood::Read {
            colour = mix(colour, [0x7A, 0xA2, 0xFF], 0.5 * (1. - (q.0 - scan).abs() / 9.));
        }
        // The body's soft border blends into the edge instead of cutting it.
        let top = cover * body;
        let a = top + behind_a * (1. - cover);
        (mix(behind, colour, top / a.max(0.001)), a)
    });
    // Waiting: a thin arc going round.
    if matches!(f.mood, Mood::Wait | Mood::Ask) {
        let turn = (f.t / 1.1).fract() * std::f32::consts::TAU;
        let colour = if f.mood == Mood::Ask { AMBER } else { ink };
        region(f.offset, 34., &mut |p| {
            let q = (p.0 - f.offset.0, p.1 - f.offset.1);
            let line = ((1. - (q.0.hypot(q.1) - 31.).abs()) * scale + 0.5).clamp(0., 1.);
            let along = (q.1.atan2(q.0) - turn).rem_euclid(std::f32::consts::TAU);
            (colour, line * ((1.1 - along) * 12.).clamp(0., 1.) * (along * 12.).clamp(0., 1.))
        });
    }
    // Scrolling: a small arrow above or below, moving the way the page goes.
    if let Some(up) = f.scroll {
        let k = (f.t / 0.55).fract();
        let (way, y) = if up { (-1., -43. + 6. - 12. * k) } else { (1., 47. - 6. + 12. * k) };
        let tip = (f.offset.0, f.offset.1 + y + way * 3.);
        let arms = [(tip.0 - 6., tip.1 - way * 6.), (tip.0 + 6., tip.1 - way * 6.)];
        region((tip.0, tip.1 - way * 3.), 9., &mut |p| {
            let d = arms
                .iter()
                .map(|a| {
                    let (dx, dy) = (tip.0 - a.0, tip.1 - a.1);
                    let t =
                        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
                })
                .fold(f32::MAX, f32::min);
            (ink, ((1.1 - d) * scale + 0.5).clamp(0., 1.) * 0.9 * (1. - k))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(f: &Frame, scale: f32) -> (Vec<u8>, i32) {
        let size = (SIZE * scale) as u32;
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        paint(&mut pixels, size, scale, f);
        (pixels, size as i32)
    }

    /// The pixel `(x, y)` units from the window's centre.
    fn at(pixels: &[u8], size: i32, scale: f32, x: f32, y: f32) -> [u8; 4] {
        let c = |v: f32| (v * scale + size as f32 / 2.) as i32;
        let i = ((c(y) * size + c(x)) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn the_cloud_is_round_white_and_centred_on_the_pointer() {
        for scale in [1., 1.5, 2.] {
            for tone in [Tone::Dark, Tone::Light] {
                let frame = Frame { tone, ..Frame::default() };
                let (pixels, size) = painted(&frame, scale);
                let middle = at(&pixels, size, scale, 0., 0.);
                assert!(middle[3] > 220 && middle[0] > 200, "a white body: {middle:?}");
                for i in 0..16 {
                    let a = i as f32 / 16. * std::f32::consts::TAU;
                    // Covered all the way round near the middle, clear well outside.
                    let near = at(&pixels, size, scale, a.cos() * 16., a.sin() * 16.);
                    assert!(near[3] > 220, "{tone:?} {i}: {near:?}");
                    let far = at(&pixels, size, scale, a.cos() * 44., a.sin() * 44. - 6.);
                    assert_eq!(far[3], 0, "{tone:?} {i}");
                }
                // Lit from the top: the underside is darker than the top.
                let (top, bottom) =
                    (at(&pixels, size, scale, 0., -14.), at(&pixels, size, scale, 0., 21.));
                assert!(bottom[2] + 10 < top[2], "{top:?} {bottom:?}");
                assert!(
                    pixels.as_chunks::<4>().0.iter().all(|p| p.iter().take(3).all(|c| *c <= p[3]))
                );
            }
        }
        // On a light screen the underside is darker, so the cloud still shows.
        let low = |tone| {
            let (pixels, _) = painted(&Frame { tone, ..Frame::default() }, 1.);
            let body = pixels.as_chunks::<4>().0.iter().filter(|p| p[3] > 200);
            body.map(|p| u32::from(p[2]) * 255 / u32::from(p[3])).min().unwrap()
        };
        assert!(low(Tone::Light) < low(Tone::Dark));
    }

    #[test]
    fn the_shadow_is_six_percent_and_falls_below() {
        let (pixels, size) = painted(&Frame::default(), 2.);
        let list = puffs(&Frame::default());
        let outside =
            |x: f32, y: f32| list.iter().all(|(cx, cy, r)| (x - cx).hypot(y - cy) > r + 2.);
        let (mut most, mut below, mut above) = (0u8, 0u32, 0u32);
        for yi in -40..=40 {
            for xi in -40..=40 {
                let (x, y) = (xi as f32, yi as f32);
                if !outside(x, y) {
                    continue;
                }
                let p = at(&pixels, size, 2., x, y);
                assert_eq!(&p[..3], &[0, 0, 0], "only shadow outside the cloud: {p:?}");
                most = most.max(p[3]);
                if yi > 0 {
                    below += u32::from(p[3]);
                } else {
                    above += u32::from(p[3]);
                }
            }
        }
        assert!((12..=16).contains(&most), "6 % of 255 is 15: {most}");
        assert!(below > above * 3, "it falls below: {below} vs {above}");
    }

    #[test]
    fn every_puff_breathes_and_the_ring_turns() {
        let mut motion = Motion::default();
        motion.step(0.033, (500., 400.), Mood::Plain);
        let first = puffs(&motion.frame(Tone::Dark, Mood::Plain, None));
        for _ in 0..30 {
            motion.step(0.033, (500., 400.), Mood::Plain);
        }
        let later = puffs(&motion.frame(Tone::Dark, Mood::Plain, None));
        assert!(first.iter().zip(&later).take(PUFFS).all(|(a, b)| a != b), "nothing stands still");
        for (x, y, r) in later {
            assert!((7. ..12.).contains(&r) || (x == 0. && y == 0.), "{r}");
            assert!(x.hypot(y) < 17., "the ring stays round the pointer");
        }
        // Busy turns faster than resting.
        let turned = |mood| {
            let mut m = Motion::default();
            for _ in 0..30 {
                m.step(0.033, (0., 0.), mood);
            }
            m.frame(Tone::Dark, mood, None).spin
        };
        assert!(turned(Mood::Busy) > turned(Mood::Plain) * 3.);
        // And beats while keys go in.
        let mut m = Motion::default();
        let mut beats = 0;
        for _ in 0..30 {
            m.step(0.033, (0., 0.), Mood::Busy);
            beats += usize::from(m.frame(Tone::Dark, Mood::Busy, None).bump > 0.99);
        }
        assert!(beats >= 4, "{beats}");
    }

    #[test]
    fn it_trails_the_pointer_stretches_and_leaves_puffs_behind() {
        let mut motion = Motion::default();
        motion.step(0.033, (100., 100.), Mood::Plain);
        assert_eq!(motion.frame(Tone::Dark, Mood::Plain, None).offset, (0., 0.));
        // The pointer glides right: the cloud is behind it, stretched along the way.
        let mut x = 100.;
        let mut most = 0f32;
        for _ in 0..12 {
            x += 25.;
            motion.step(0.033, (x, 100.), Mood::Plain);
            let f = motion.frame(Tone::Dark, Mood::Plain, None);
            assert!(f.offset.0 <= 0. && f.offset.0 >= -40., "behind, inside its window: {f:?}");
            most = most.max(f.stretch.1);
        }
        assert!(most > 0.5, "{most}");
        let f = motion.frame(Tone::Dark, Mood::Plain, None);
        assert!(!f.wisps.is_empty() && f.wisps.iter().all(|w| w.at.0 < 0.), "puffs behind: {f:?}");
        // It comes to rest on the pointer, and the small puffs fade away.
        for _ in 0..40 {
            motion.step(0.033, (x, 100.), Mood::Plain);
        }
        let f = motion.frame(Tone::Dark, Mood::Plain, None);
        assert!(f.offset.0.abs() < 0.5 && f.stretch.1 < 0.02 && f.wisps.is_empty(), "{f:?}");
    }

    #[test]
    fn a_click_squeezes_it_and_bursts() {
        let mut motion = Motion::default();
        motion.step(0.033, (300., 300.), Mood::Plain);
        motion.click();
        let f = motion.frame(Tone::Light, Mood::Plain, None);
        assert_eq!((f.pop, f.press, f.wisps.len()), (1., 1., 7));
        let rest = puffs(&Frame { t: f.t, spin: f.spin, ..Frame::default() });
        assert!(puffs(&f)[0].0.hypot(puffs(&f)[0].1) > rest[0].0.hypot(rest[0].1) + 5.);
        // Squeezed: the body is smaller while the click lands.
        let width = |frame: &Frame| {
            let (pixels, size) = painted(frame, 1.);
            (0..size).filter(|x| pixels[((size / 2 * size + x) * 4 + 3) as usize] > 200).count()
        };
        let plain = Frame { t: f.t, spin: f.spin, ..Frame::default() };
        assert!(width(&Frame { press: 1., ..plain.clone() }) < width(&plain));
        for _ in 0..40 {
            motion.step(0.033, (300., 300.), Mood::Plain);
        }
        let f = motion.frame(Tone::Light, Mood::Plain, None);
        assert!(f.pop < 0.01 && f.press < 0.01 && f.wisps.is_empty());
    }

    #[test]
    fn moods_show_what_it_is_doing() {
        let count = |f: &Frame, test: &dyn Fn(&[u8; 4]) -> bool| {
            painted(f, 1.).0.as_chunks::<4>().0.iter().filter(|p| test(p)).count()
        };
        let amber = |p: &[u8; 4]| p[3] > 40 && p[2] > p[0].saturating_add(40) && p[1] > p[0];
        let blue = |p: &[u8; 4]| p[3] > 200 && p[0] > p[2].saturating_add(30);
        let plain = Frame { t: 0.4, ..Frame::default() };
        assert_eq!(count(&plain, &amber), 0);
        assert_eq!(count(&plain, &blue), 0);
        assert!(count(&Frame { mood: Mood::Ask, ..plain.clone() }, &amber) > 300);
        assert!(count(&Frame { mood: Mood::Read, t: 0.75, ..plain.clone() }, &blue) > 100);
        // The arc and the arrows are in the ink that suits the screen, outside the body.
        let ring = |f: &Frame, x: f32, y: f32| {
            let (pixels, size) = painted(f, 1.);
            at(&pixels, size, 1., x, y)
        };
        let wait = Frame { mood: Mood::Wait, t: 0., tone: Tone::Light, ..Frame::default() };
        let arc = ring(&wait, 31. * 0.5f32.cos(), 31. * 0.5f32.sin());
        assert!(arc[3] > 200 && arc[0] < 40, "a dark arc on a light screen: {arc:?}");
        assert!(ring(&plain, 31. * 0.5f32.cos(), 31. * 0.5f32.sin())[3] < 16, "only shadow");
        let up = Frame { scroll: Some(true), t: 0., ..Frame::default() };
        let down = Frame { scroll: Some(false), t: 0., ..Frame::default() };
        let lit = |f: &Frame, above: bool| {
            let (pixels, size) = painted(f, 1.);
            (-8..=8)
                .flat_map(|x| (34..52).map(move |y| (x as f32, y as f32)))
                .filter(|(x, y)| {
                    let p = at(&pixels, size, 1., *x, if above { -*y } else { *y });
                    p[3] > 150 && p[0] > 200
                })
                .count()
        };
        assert!(lit(&up, true) > 10 && lit(&up, false) == 0);
        assert!(lit(&down, false) > 10 && lit(&down, true) == 0);
    }
}
