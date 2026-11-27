//! The launch splash's artwork, drawn live with GPUI paths: construction
//! geometry (golden-ratio circles, a protractor, a pen-tool curve with its
//! handles, live measurements, a faint dot grid) around the Branch B mark,
//! half-built, and a small grid of "AI pixels" flickering like a git
//! contribution graph in the accent green.
//!
//! The finale ([`super::timeline::Phases`]): the construction folds away,
//! the pixels fly into the mark, the mark completes and glides to the
//! card's centre while the card grows to the app window's place, then the
//! camera pushes through the mark's lower counter: its strokes part into
//! ribbons and the counter (cut out of the window, see [`Art::hole`]) opens
//! onto the app.
//!
//! Everything is laid out on a "stage": the app window's place, with the
//! card inside it (before the finale the stage is just the card). The view
//! says where the window currently is on the stage.

use std::f32::consts::{PI, TAU};

use bhippi_ui::theme::FONT_MONO;
use gpui::{
    App, Bounds, BoxShadow, Hsla, PathBuilder, Pixels, Point, Rgba, TextRun, Window, fill, font,
    point, px, quad, size,
};

use super::timeline::{
    Phases, clamp01, ease_in_out, ease_in_out_sine, ease_out, ease_out_back, lerp, smooth, span,
};

// ── palette ─────────────────────────────────────────────────────────────────────────────────────

/// The card's info column, the mark's tile colour.
pub const BG_LEFT: Rgba = rgb(0x13, 0x13, 0x15);
/// The artboard.
pub const BG_ART: Rgba = rgb(0x18, 0x18, 0x1b);
/// The mark's light strokes and the construction's ink.
const INK: (u8, u8, u8) = (0xe8, 0xe8, 0xea);
/// Bhippi's toxic green.
const GREEN: (u8, u8, u8) = (0x3b, 0xe4, 0x7a);
const GREEN_LIGHT: (u8, u8, u8) = (0xa6, 0xf5, 0xc4);

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. }
}

fn tone((r, g, b): (u8, u8, u8), a: f32) -> Rgba {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: clamp01(a) }
}

pub fn ink(a: f32) -> Rgba {
    tone(INK, a)
}

pub fn green(a: f32) -> Rgba {
    tone(GREEN, a)
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba { r: lerp(a.r, b.r, t), g: lerp(a.g, b.g, t), b: lerp(a.b, b.b, t), a: lerp(a.a, b.a, t) }
}

// ── seeded composition ──────────────────────────────────────────────────────────────────────────

/// A small seeded generator (mulberry32), so a composition can be replayed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// 0 ≤ x < 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64 / 4_294_967_296.) as f32
    }

    pub fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[((self.next() * from.len() as f32) as usize).min(from.len() - 1)]
    }
}

/// A seed that differs every launch.
pub fn launch_seed() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    (nanos ^ (nanos >> 32) ^ u64::from(std::process::id()).wrapping_mul(0x9e37_79b9)) as u32
}

pub const ROWS: usize = 6;
pub const COLS: usize = 22;
const CELL: f32 = 4.;
const PITCH: f32 = 6.;
const RIBBONS: usize = 9;

/// One of the "AI pixels".
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub row: usize,
    pub col: usize,
    /// Its first brightness, 0–4 like a contribution graph's levels.
    pub level: f32,
    /// Where it lands in the finale: a share of the way along the mark's strokes.
    pub along: f32,
    pub delay: f32,
    /// How much its flight curves.
    pub bend: f32,
}

/// One strand of a stroke in the push through the mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Ribbon {
    pub spread: f32,
    pub lag: f32,
    pub alpha: f32,
    /// 0 deep green … 4 near white.
    pub shade: u8,
}

/// This launch's composition: angles, drift and the pixels' first state.
#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    pub orbit_start: f32,
    pub dot_start: f32,
    pub drift: [f32; 4],
    /// The pen curve runs bottom-left to top-right (1) or top-left to bottom-right (-1).
    pub curve_flip: f32,
    /// A slight turn of the protractor's zero.
    pub turn0: f32,
    pub cells: Vec<Cell>,
    pub ribbons: Vec<Ribbon>,
}

impl Composition {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let orbit_start = rng.between(-2.4, -0.9);
        let dot_start = orbit_start + rng.between(1.9, 2.6);
        let drift = [
            rng.between(0., TAU),
            rng.between(0., TAU),
            rng.between(0., TAU),
            rng.between(0., TAU),
        ];
        let curve_flip = if rng.next() < 0.5 { 1. } else { -1. };
        let turn0 = rng.between(-0.2, 0.2);
        let cells = (0..ROWS * COLS)
            .map(|i| Cell {
                row: i % ROWS,
                col: i / ROWS,
                level: rng.pick(&[0., 0., 0., 1., 1., 2., 2., 3., 4.]),
                along: rng.next(),
                delay: rng.between(0., 0.1),
                bend: rng.between(-0.35, 0.35),
            })
            .collect();
        let ribbons = (0..RIBBONS * 3)
            .map(|_| {
                let roll = rng.next();
                Ribbon {
                    spread: rng.between(-1., 1.),
                    lag: rng.between(0., 0.12),
                    alpha: rng.between(0.55, 1.),
                    shade: if roll < 0.1 { 4 } else { rng.pick(&[0, 1, 1, 2, 2, 3]) },
                }
            })
            .collect();
        Self { orbit_start, dot_start, drift, curve_flip, turn0, cells, ribbons }
    }
}

// ── the Branch B mark, in its SVG's units (bhippi-mark.svg) ──────────────────────────────────────

type P = (f32, f32);

/// The mark's middle, which sits on the group centre.
const MARK_CENTRE: P = (61., 58.);
/// From the top of the start node to the bottom of the lower bowl.
const MARK_HEIGHT: f32 = 76.;
const STROKE: f32 = 8.;
/// The mark's height while the app loads, in units of the construction's radius.
const IDLE_MARK: f32 = 1.15;
const START_NODE: P = (42., 28.);
const MID_NODE: P = (42., 60.);
const END_NODE: P = (42., 92.);
/// The centre and radius of the largest circle inside the lower counter:
/// the camera pushes through here.
const COUNTER_CENTRE: P = (58., 76.);
const COUNTER_R: f32 = 12.;

/// A polyline with its running length.
#[derive(Debug, Clone)]
pub struct Polyline {
    points: Vec<P>,
    lengths: Vec<f32>,
}

impl Polyline {
    fn new(points: Vec<P>) -> Self {
        let mut lengths = vec![0.];
        for pair in points.windows(2) {
            let last = *lengths.last().unwrap_or(&0.);
            lengths.push(last + dist(pair[0], pair[1]));
        }
        Self { points, lengths }
    }

    fn length(&self) -> f32 {
        *self.lengths.last().unwrap_or(&0.)
    }

    fn point_at(&self, d: f32) -> P {
        let d = d.clamp(0., self.length());
        let i = self.lengths.partition_point(|&l| l < d).clamp(1, self.points.len() - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let seg = (self.lengths[i] - self.lengths[i - 1]).max(1e-6);
        let t = (d - self.lengths[i - 1]) / seg;
        (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
    }

    /// The first `share` of the line.
    fn partial(&self, share: f32) -> Vec<P> {
        let d = self.length() * clamp01(share);
        let mut out = vec![self.points[0]];
        for (i, &l) in self.lengths.iter().enumerate().skip(1) {
            if l < d {
                out.push(self.points[i]);
            } else {
                break;
            }
        }
        out.push(self.point_at(d));
        out
    }

    /// The line moved `d` to its left (negative: right), vertex by vertex.
    fn offset(&self, d: f32) -> Vec<P> {
        let n = self.points.len();
        (0..n)
            .map(|i| {
                let a = self.points[i.saturating_sub(1)];
                let b = self.points[(i + 1).min(n - 1)];
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                (self.points[i].0 - dy / len * d, self.points[i].1 + dx / len * d)
            })
            .collect()
    }

    fn direction_at(&self, d: f32) -> P {
        let a = self.point_at(d - 0.5);
        let b = self.point_at(d + 0.5);
        let len = dist(a, b).max(1e-6);
        ((b.0 - a.0) / len, (b.1 - a.1) / len)
    }
}

fn dist(a: P, b: P) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn quad_to(points: &mut Vec<P>, ctrl: P, to: P) {
    let from = *points.last().unwrap_or(&ctrl);
    for i in 1..=32 {
        let t = i as f32 / 32.;
        let u = 1. - t;
        points.push((
            u * u * from.0 + 2. * u * t * ctrl.0 + t * t * to.0,
            u * u * from.1 + 2. * u * t * ctrl.1 + t * t * to.1,
        ));
    }
}

/// The mark's three strokes: the rail, the upper bowl, the lower bowl.
#[derive(Debug, Clone)]
pub struct Mark {
    rail: Polyline,
    upper: Polyline,
    lower: Polyline,
    /// The lower counter's outline (the inside edge of the lower bowl).
    counter: Vec<P>,
}

impl Mark {
    pub fn new() -> Self {
        let rail = Polyline::new(vec![(42., 28.), (42., 92.)]);
        let mut upper = vec![(42., 30.), (62., 30.)];
        quad_to(&mut upper, (78., 30.), (78., 45.));
        quad_to(&mut upper, (78., 60.), (62., 60.));
        upper.push((42., 60.));
        let mut lower = vec![(42., 60.), (66., 60.)];
        quad_to(&mut lower, (84., 60.), (84., 76.));
        quad_to(&mut lower, (84., 92.), (66., 92.));
        lower.push((42., 92.));
        let mut counter = vec![(46., 64.), (66., 64.)];
        quad_to(&mut counter, (80., 64.), (80., 76.));
        quad_to(&mut counter, (80., 88.), (66., 88.));
        counter.push((46., 88.));
        Self {
            rail: Polyline::new(rail.points),
            upper: Polyline::new(upper),
            lower: Polyline::new(lower),
            counter,
        }
    }

    fn strokes(&self) -> [&Polyline; 3] {
        [&self.rail, &self.upper, &self.lower]
    }

    /// A point `share` of the way along all three strokes.
    fn along(&self, share: f32) -> P {
        let total: f32 = self.strokes().iter().map(|s| s.length()).sum();
        let mut d = clamp01(share) * total;
        for stroke in self.strokes() {
            if d <= stroke.length() {
                return stroke.point_at(d);
            }
            d -= stroke.length();
        }
        END_NODE
    }
}

impl Default for Mark {
    fn default() -> Self {
        Self::new()
    }
}

/// Mark units to stage pixels: `p` lands at `origin + p * scale`.
#[derive(Debug, Clone, Copy)]
struct Xf {
    origin: P,
    scale: f32,
}

impl Xf {
    fn at(&self, p: P) -> P {
        (self.origin.0 + p.0 * self.scale, self.origin.1 + p.1 * self.scale)
    }

    fn all(&self, points: &[P]) -> Vec<P> {
        points.iter().map(|&p| self.at(p)).collect()
    }
}

// ── the frame ───────────────────────────────────────────────────────────────────────────────────

/// A rectangle on the stage, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn lerp(self, to: Self, t: f32) -> Self {
        Self {
            x: lerp(self.x, to.x, t),
            y: lerp(self.y, to.y, t),
            w: lerp(self.w, to.w, t),
            h: lerp(self.h, to.h, t),
        }
    }
}

/// What one frame needs to know.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// The artwork's clock.
    pub t: f32,
    /// Seconds since the last frame (capped).
    pub dt: f32,
    pub phases: Phases,
    /// The card where it rests, on the stage.
    pub card: Rect,
    /// The stage: the app window's place (the card itself before the finale).
    pub stage: Rect,
    /// Where the window is on the stage now.
    pub window: Rect,
    /// The app's background, which the card turns into as it grows.
    pub app_bg: Rgba,
    /// The plain fade (animations off): 1 shown … 0 gone.
    pub fade: f32,
}

/// Where the info column ends, as a share of the card's width.
pub const SPLIT: f32 = 0.46;

/// The artwork's state between frames.
pub struct Art {
    pub comp: Composition,
    mark: Mark,
    levels: Vec<f32>,
    targets: Vec<f32>,
    rng: Rng,
    /// The upper bowl's progress when the finale started.
    upper_at_finish: Option<f32>,
}

/// The upper bowl draws itself to 80 % while the app loads.
fn upper_idle(t: f32) -> f32 {
    0.8 * ease_out(span(t, 0.7, 2.6))
}

impl Art {
    pub fn new(seed: u32) -> Self {
        let comp = Composition::new(seed);
        let levels = vec![0.; comp.cells.len()];
        let targets = comp.cells.iter().map(|c| c.level).collect();
        Self {
            comp,
            mark: Mark::new(),
            levels,
            targets,
            rng: Rng::new(seed ^ 0x5bd1_e995),
            upper_at_finish: None,
        }
    }

    /// The group centre and the mark's scale on the stage.
    fn group(&self, frame: &Frame) -> (P, f32, f32) {
        let card = frame.card;
        let split = card.x + card.w * SPLIT;
        let art_w = card.x + card.w - split;
        let r = art_w.min(card.h) * 0.34;
        let idle_scale = r * IDLE_MARK / MARK_HEIGHT;
        let final_scale = frame.stage.w.min(frame.stage.h) * 0.3 / MARK_HEIGHT;
        let glide = frame.phases.glide;
        let centre = (
            lerp(split + art_w / 2., frame.stage.x + frame.stage.w / 2., glide),
            lerp(card.y + card.h / 2., frame.stage.y + frame.stage.h / 2., glide),
        );
        let k = lerp(1., final_scale / idle_scale, glide);
        (centre, r, idle_scale * k)
    }

    /// The camera's push: the zoom about the lower counter, and where that pivot is.
    fn push(&self, frame: &Frame, centre: P, scale: f32) -> (f32, P) {
        let open = frame.phases.open;
        let s = frame.stage;
        let half_diag = (s.w * s.w + s.h * s.h).sqrt() / 2.;
        let zoom_max = (half_diag / (COUNTER_R * scale)).max(1.) * 1.3;
        let zoom = zoom_max.powf(ease_in_out_sine(open));
        let start = (
            centre.0 + (COUNTER_CENTRE.0 - MARK_CENTRE.0) * scale,
            centre.1 + (COUNTER_CENTRE.1 - MARK_CENTRE.1) * scale,
        );
        let end = (s.x + s.w / 2., s.y + s.h / 2.);
        let e = ease_in_out(open);
        (zoom, (lerp(start.0, end.0, e), lerp(start.1, end.1, e)))
    }

    fn mark_xf(&self, frame: &Frame) -> Xf {
        let (centre, _, scale) = self.group(frame);
        if frame.phases.open <= 0. {
            return Xf {
                origin: (centre.0 - MARK_CENTRE.0 * scale, centre.1 - MARK_CENTRE.1 * scale),
                scale,
            };
        }
        let (zoom, pivot) = self.push(frame, centre, scale);
        let s = scale * zoom;
        Xf { origin: (pivot.0 - COUNTER_CENTRE.0 * s, pivot.1 - COUNTER_CENTRE.1 * s), scale: s }
    }

    /// The hole the app shows through during the push, on the stage: the
    /// lower counter, opening from its middle in the push's first quarter.
    pub fn hole(&self, frame: &Frame) -> Option<Vec<P>> {
        let open = frame.phases.open;
        if open <= 0. {
            return None;
        }
        let grow = ease_out(clamp01(open / 0.28)) * 0.97;
        let xf = self.mark_xf(frame);
        Some(
            self.mark
                .counter
                .iter()
                .map(|&(x, y)| {
                    xf.at((
                        COUNTER_CENTRE.0 + (x - COUNTER_CENTRE.0) * grow,
                        COUNTER_CENTRE.1 + (y - COUNTER_CENTRE.1) * grow,
                    ))
                })
                .collect(),
        )
    }

    /// Draws the frame. Stage coordinates are moved to the window's.
    pub fn paint(&mut self, frame: &Frame, window: &mut Window, cx: &mut App) {
        let ph = frame.phases;
        let finale = ph != Phases::IDLE;
        if finale && self.upper_at_finish.is_none() {
            self.upper_at_finish = Some(upper_idle(frame.t));
        }
        let mut pen =
            Pen { window, cx, dx: -frame.window.x, dy: -frame.window.y, alpha: frame.fade };

        let card = frame.card;
        let split = card.x + card.w * SPLIT;
        let art_w = card.x + card.w - split;
        let (centre, r, scale) = self.group(frame);
        let k = scale / (r * IDLE_MARK / MARK_HEIGHT);
        let (gx, gy) = centre;

        // ── ground: the card, turning into the app's background as it grows ──
        let now = frame.card.lerp(frame.stage, ph.grow);
        let merge = if finale { ease_in_out(ph.gather / 0.75) } else { 0. };
        let ground = mix(BG_ART, frame.app_bg, ph.grow.max(ph.settle));
        pen.rect(now, ground);
        if merge < 1. {
            let column = Rect { x: card.x, y: card.y, w: split - card.x, h: card.h };
            pen.rect(column, with_alpha(mix(BG_LEFT, frame.app_bg, ph.grow), 1. - merge));
            pen.rect(
                Rect { x: split.round(), y: card.y, w: 1., h: card.h },
                ink(0.06 * (1. - merge)),
            );
        }
        // A soft green light behind the mark.
        let halo = r * 1.25 * k;
        pen.glow((gx, gy), halo * 0.5, green(0.035 + 0.06 * ph.settle), halo);

        // The artboard's dot grid, uncovered from the centre outwards.
        if ph.construction > 0. {
            let reveal = ease_out(span(frame.t, 0.1, 1.8)) * art_w.hypot(card.h);
            let step = 18.;
            let a = 0.07 * ph.construction;
            let (cx0, cy0) = (split + art_w / 2., card.y + card.h / 2.);
            let mut x = split + step / 2.;
            while x < card.x + card.w {
                let mut y = card.y + step / 2.;
                while y < card.y + card.h {
                    if (x - cx0).hypot(y - cy0) < reveal {
                        pen.rect(Rect { x: x.round(), y: y.round(), w: 1., h: 1. }, ink(a));
                    }
                    y += step;
                }
                x += step;
            }
        }

        self.paint_construction(&mut pen, frame, (gx, gy), r, k, art_w, card);
        self.paint_mark(&mut pen, frame);
        self.paint_pixels(&mut pen, frame, split, card);
        if ph.open > 0. {
            self.paint_ribbons(&mut pen, frame);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_construction(
        &self,
        pen: &mut Pen,
        frame: &Frame,
        g: P,
        r: f32,
        k: f32,
        art_w: f32,
        card: Rect,
    ) {
        let ph = frame.phases;
        let c = ph.construction;
        if c <= 0. {
            return;
        }
        let t = frame.t;
        let comp = &self.comp;
        let spin = ease_in_out(ph.gather) * 0.5;
        let rr = r * k;
        let at = |radius: f32, angle: f32| (g.0 + angle.cos() * radius, g.1 + angle.sin() * radius);
        pen.alpha_scale(c, |pen| {
            // Guides through the centre.
            let guides = ease_out(span(t, 0.1, 1.3));
            let gw = (art_w / 2. - 18.) * guides;
            let gh = (card.h / 2. - 18.) * guides;
            pen.line(&[(g.0 - gw, g.1), (g.0 + gw, g.1)], 1., ink(0.075));
            pen.line(&[(g.0, g.1 - gh), (g.0, g.1 + gh)], 1., ink(0.075));

            // The unit circle and its protractor ticks.
            let circle = ease_in_out(span(t, 0.15, 1.6));
            let turn = comp.turn0 + t * 0.012 + spin;
            let start = -PI / 2. + turn;
            pen.line(&arc(g, rr, start, start + TAU * circle, 96), 1., ink(0.2));
            for i in 0..72 {
                if i as f32 / 72. > circle {
                    break;
                }
                let angle = start + i as f32 / 72. * TAU;
                let inner = rr - if i % 6 == 0 { 9. } else { 4. };
                pen.line(&[at(inner, angle), at(rr, angle)], 1., ink(0.18));
            }

            // Golden guides: the circles at 0.618 and 0.382.
            let golden = ease_in_out(span(t, 0.35, 1.6));
            for (radius, from) in [(rr * 0.618, -0.4), (rr * 0.382, 2.2)] {
                let a0 = from - turn * 2.;
                pen.dashed(&arc(g, radius, a0, a0 + TAU * golden, 80), 1., ink(0.16), 3., 5.);
            }
            // A far arc, turning slowly the other way.
            let far = -t * 0.03 - spin;
            let far_sweep = 2.3 * ease_in_out(span(t, 0.6, 1.8));
            pen.dashed(
                &arc(g, rr * 1.3, far + 0.6, far + 0.6 + far_sweep, 60),
                1.,
                ink(0.1),
                3.,
                5.,
            );

            // The orbit: a radius to a point on the circle, its tangent, and the angle it makes.
            let orbit = ease_out(span(t, 0.9, 1.2));
            let phi = comp.orbit_start + t * 0.05 + spin;
            let (ox, oy) = at(rr, phi);
            let theta = phi.rem_euclid(TAU);
            pen.alpha_scale(orbit, |pen| {
                pen.line(&[g, (ox, oy)], 1., ink(0.14));
                let (tx, ty) = (-phi.sin() * rr * 0.75, phi.cos() * rr * 0.75);
                pen.line(&[(ox - tx, oy - ty), (ox + tx, oy + ty)], 1., ink(0.14));
                pen.ring((ox, oy), rr * 0.1, 1., ink(0.24), None);
                pen.line(&arc(g, rr * 0.2, 0., theta, 40), 1.2, green(0.55));
                // A solid green disc riding the circle the other way.
                let psi = comp.dot_start - t * 0.035 - spin;
                let d = at(rr, psi);
                pen.disc(d, rr * 0.032, green(0.95));
                pen.ring(d, rr * 0.065, 1., green(0.35), None);
            });

            // The pen-tool curve, its handles, and a few bits travelling along it.
            let flip = comp.curve_flip;
            let dr = comp.drift;
            let p0 = (g.0 - rr * 1.2, g.1 + rr * 0.98 * flip);
            let p3 = (g.0 + rr * 1.08, g.1 - rr * 0.92 * flip);
            let c1 = (
                p0.0 + rr * 1.15 + (t * 0.31 + dr[0]).sin() * rr * 0.12,
                p0.1 - rr * 0.08 * flip + (t * 0.23 + dr[1]).cos() * rr * 0.1,
            );
            let c2 = (
                p3.0 - rr * 1.35 + (t * 0.27 + dr[2]).sin() * rr * 0.12,
                p3.1 + rr * 0.2 * flip + (t * 0.19 + dr[3]).cos() * rr * 0.1,
            );
            let drawn = ease_in_out(span(t, 0.6, 1.7));
            if drawn > 0. {
                // A gradient along the curve: faint, bright green, then pale.
                let steps = 90;
                let last = (steps as f32 * drawn) as usize;
                let chunk = 9;
                let mut i = 0;
                while i < last {
                    let j = (i + chunk).min(last);
                    let pts: Vec<P> =
                        (i..=j).map(|n| cubic(p0, c1, c2, p3, n as f32 / steps as f32)).collect();
                    let u = (i as f32 + chunk as f32 / 2.) / steps as f32;
                    let colour = if u < 0.5 {
                        green(lerp(0.15, 0.9, u * 2.))
                    } else {
                        mix(green(0.9), tone(GREEN_LIGHT, 0.5), (u - 0.5) * 2.)
                    };
                    pen.line(&pts, 1.4, colour);
                    i = j;
                }
            }
            let handles = ease_out(span(t, 1.2, 0.8));
            if handles > 0. {
                pen.alpha_scale(handles, |pen| {
                    pen.line(&[p0, c1], 1., ink(0.32));
                    pen.line(&[p3, c2], 1., ink(0.32));
                    for h in [c1, c2] {
                        pen.ring(h, 2.6, 1., ink(0.6), Some(BG_ART));
                    }
                    pen.rect(Rect { x: p0.0 - 3., y: p0.1 - 3., w: 6., h: 6. }, green(1.));
                    pen.square_outline(p3, 6., ink(0.7), BG_ART);
                    for i in 0..3 {
                        let u = (t * (0.045 + i as f32 * 0.012) + i as f32 * 0.33).fract();
                        let bit = cubic(p0, c1, c2, p3, u);
                        let a = (u * PI).sin();
                        let b = if i == 1 { 3. } else { 2.2 };
                        let colour = if i == 1 { tone(GREEN_LIGHT, a) } else { green(a) };
                        pen.rect(Rect { x: bit.0 - b / 2., y: bit.1 - b / 2., w: b, h: b }, colour);
                    }
                });
            }

            // Measurements, live.
            let labels = ease_out(span(t, 1.3, 0.9));
            if labels > 0. {
                pen.alpha_scale(labels, |pen| {
                    let right_edge = card.x + card.w - 12.;
                    let put = |pen: &mut Pen, x: f32, y: f32, text: &str, dx: f32, colour: Rgba| {
                        let w = pen.text_width(text, 9.);
                        let flip = x + dx + w > right_edge;
                        let x = if flip { x - dx - w } else { x + dx };
                        pen.text(text, (x, y), 9., colour);
                    };
                    let (lx, ly) = at(rr, -0.72 + turn);
                    put(pen, lx, ly, "r 1.000", 8., ink(0.38));
                    let (lx, ly) = at(rr * 0.618, -0.4 - turn * 2.);
                    put(pen, lx, ly, "r 0.618", 6., ink(0.38));
                    let (lx, ly) = at(rr * 1.3, far + 0.6);
                    put(pen, lx, ly, "φ 1.618", 6., ink(0.38));
                    let (lx, ly) = at(rr * 0.2, theta / 2.);
                    pen.text(
                        &format!("θ {:.1}°", theta.to_degrees()),
                        (lx + 6., ly),
                        9.,
                        green(0.75),
                    );
                    let label = format!("x {}  y {}", p3.0.round(), p3.1.round());
                    put(pen, p3.0, p3.1 - 12. * flip, &label, 10., ink(0.38));
                    let handle = dist(p0, c1) / rr;
                    pen.text(
                        &format!("{handle:.3}"),
                        ((p0.0 + c1.0) / 2., (p0.1 + c1.1) / 2. + 12. * flip),
                        9.,
                        ink(0.38),
                    );
                });
            }
        });
    }

    fn paint_mark(&self, pen: &mut Pen, frame: &Frame) {
        let ph = frame.phases;
        let t = frame.t;
        let finale = ph != Phases::IDLE;
        let xf = self.mark_xf(frame);
        let s = xf.scale;
        let width = STROKE * s;
        let solid = 1. - clamp01(ph.open / 0.14);
        if solid <= 0. {
            return;
        }

        // How far each stroke has drawn itself in.
        let rail = ease_in_out(span(t, 0.35, 1.1));
        let upper = match self.upper_at_finish {
            Some(from) if finale => lerp(from, 1., ease_in_out(ph.gather / 0.75)),
            _ => upper_idle(t),
        };
        let lower = if finale { ease_in_out(span(ph.gather * 0.8, 0.12, 0.85 * 0.8)) } else { 0. };
        let outline = ease_in_out(span(t, 0.4, 1.9)) * (1. - ease_in_out(ph.settle));

        pen.alpha_scale(solid, |pen| {
            // The drawing it is built on: each stroke's outline, dashed.
            if outline > 0.01 {
                for stroke in self.mark.strokes() {
                    let half = STROKE / 2.;
                    for side in [half, -half] {
                        let edge = Polyline::new(stroke.offset(side));
                        pen.dashed(&xf.all(&edge.partial(outline)), 1., ink(0.4 * outline), 2., 4.);
                    }
                }
                for (node, radius) in [(MID_NODE, 6.), (END_NODE, 6.)] {
                    pen.dashed(
                        &arc(xf.at(node), radius * s, 0., TAU * outline, 40),
                        1.,
                        ink(0.4 * outline),
                        2.,
                        4.,
                    );
                }
            }

            for (stroke, progress) in
                [(&self.mark.rail, rail), (&self.mark.upper, upper), (&self.mark.lower, lower)]
            {
                if progress <= 0. {
                    continue;
                }
                let points = xf.all(&stroke.partial(progress));
                pen.line(&points, width, ink(0.94));
                // Round ends, like the logo's.
                pen.disc(points[0], width / 2., ink(0.94));
                let head = *points.last().unwrap_or(&points[0]);
                pen.disc(head, width / 2., ink(0.94));
                // The drawing head, while it is still drawing.
                if progress < 1. {
                    let d = stroke.length() * progress;
                    let (ux, uy) = stroke.direction_at(d);
                    let reach = width * 0.9;
                    pen.line(
                        &[
                            (head.0 + uy * reach, head.1 - ux * reach),
                            (head.0 - uy * reach, head.1 + ux * reach),
                        ],
                        1.,
                        green(0.8 * (1. - progress)),
                    );
                }
            }

            // A sheen across the finished mark as it settles.
            if ph.settle > 0. && ph.settle < 1. {
                let (x0, x1) = (xf.at((30., 0.)).0, xf.at((92., 0.)).0);
                let band = lerp(x0 - 20. * s, x1 + 20. * s, ease_in_out(ph.settle));
                let half = 9. * s;
                let a = 0.55 * (ph.settle * PI).sin();
                for stroke in self.mark.strokes() {
                    for piece in clip_x(&xf.all(&stroke.partial(1.)), band - half, band + half) {
                        pen.line(&piece, width * 0.5, tone((0xff, 0xff, 0xff), a));
                    }
                }
            }

            // The nodes: the middle and end dots, and the green start node.
            let mid = if rail > 0.5 { ease_out_back(span(t, 0.75, 0.4)) } else { 0. };
            if mid > 0. {
                pen.disc(xf.at(MID_NODE), 6. * s * mid, ink(0.94));
            }
            let end = if finale { ease_out_back(span(ph.gather, 0.7, 0.3)) } else { 0. };
            if end > 0. {
                pen.disc(xf.at(END_NODE), 6. * s * end, ink(0.94));
            }
            let start = ease_out_back(span(t, 0.2, 0.55));
            if start > 0. {
                let c = xf.at(START_NODE);
                let pulse = 0.8 + 0.2 * (t * 2.6).sin();
                let glow = if finale { lerp(pulse, 1.4, ph.settle) } else { pulse };
                pen.glow(c, 8. * s * start, green(0.32 * glow), 14. * s * start);
                pen.ring(c, 8. * s * start, 5. * s * start, green(1.), Some(rgb(0x14, 0x14, 0x16)));
            }
        });
    }

    fn paint_pixels(&mut self, pen: &mut Pen, frame: &Frame, split: f32, card: Rect) {
        let ph = frame.phases;
        let t = frame.t;
        let dt = frame.dt;
        let finale = ph != Phases::IDLE;
        let f = ph.gather * super::timeline::GATHER;
        let art_w = card.x + card.w - split;
        let pad = (art_w * 0.06).max(24.);
        let grid_h = ROWS as f32 * PITCH - (PITCH - CELL);
        let x0 = split + pad;
        let y0 = card.y + card.h - pad - grid_h;

        // A few cells change their mind every second; a slow column of attention sweeps across.
        if !finale && self.rng.next() < dt * 7. {
            let i = (self.rng.next() * self.targets.len() as f32) as usize % self.targets.len();
            self.targets[i] = self.rng.pick(&[0., 0., 1., 1., 2., 3., 4.]);
        }
        let sweep = (t * 2.2) % (COLS as f32 + 10.);

        let caption = ease_out(span(t, 1.1, 0.8)) * ph.construction;
        if caption > 0. {
            let text = format!("fig. 2 — commits · {ROWS} × {COLS}");
            pen.text(&text, (x0, y0 - 14.), 9., ink(0.3 * caption));
        }
        let xf = self.mark_xf(frame);
        for (i, cell) in self.comp.cells.iter().enumerate() {
            let level = &mut self.levels[i];
            *level += (self.targets[i] - *level) * (dt * 3.5).min(1.);
            let appear =
                ease_out(span(t, 0.8 + cell.col as f32 * 0.028 + cell.row as f32 * 0.035, 0.35));
            if appear <= 0. {
                continue;
            }
            let cx = x0 + cell.col as f32 * PITCH;
            let cy = y0 + cell.row as f32 * PITCH;
            let near = (1. - (cell.col as f32 - sweep).abs() / 2.5).max(0.);
            let lit = clamp01(*level / 4. + near * 0.25);

            if !finale || *level < 1.2 {
                let away = if finale { 1. - clamp01(f / 0.4) } else { 1. };
                if away <= 0. {
                    continue;
                }
                let colour = if *level < 0.5 && near < 0.2 {
                    ink(0.07)
                } else if lit > 0.85 {
                    tone(GREEN_LIGHT, 0.25 + lit * 0.7)
                } else {
                    green(0.12 + lit * 0.8)
                };
                pen.rect(
                    Rect { x: cx, y: cy, w: CELL, h: CELL },
                    with_alpha(colour, colour.a * appear * away),
                );
                continue;
            }

            // The finale: lit cells fly into the mark along a bent path, trailing light.
            let u = clamp01((f - cell.col as f32 * 0.012 - cell.delay) / 0.55);
            if u >= 1. {
                continue;
            }
            let target = xf.at(self.mark.along(cell.along));
            let from = (cx + CELL / 2., cy + CELL / 2.);
            let mid = (
                (from.0 + target.0) / 2. + (target.1 - from.1) * cell.bend,
                (from.1 + target.1) / 2. - (target.0 - from.0) * cell.bend,
            );
            for trail in (0..5).rev() {
                let e = ease_in_out(u - trail as f32 * 0.035);
                let p = (
                    (1. - e) * (1. - e) * from.0 + 2. * (1. - e) * e * mid.0 + e * e * target.0,
                    (1. - e) * (1. - e) * from.1 + 2. * (1. - e) * e * mid.1 + e * e * target.1,
                );
                let size = lerp(CELL, 2., e) * (1. - trail as f32 * 0.15);
                let a = (1. - trail as f32 / 5.) * (1. - smooth(0.8, 1., u)) * 0.9;
                let colour = if trail == 0 { tone(GREEN_LIGHT, a) } else { green(a) };
                pen.rect(Rect { x: p.0 - size / 2., y: p.1 - size / 2., w: size, h: size }, colour);
            }
        }
    }

    /// The push: each stroke as strands that part as the camera rushes through.
    fn paint_ribbons(&self, pen: &mut Pen, frame: &Frame) {
        let open = frame.phases.open;
        let xf = self.mark_xf(frame);
        let part = open * open;
        let fade = clamp01(open / 0.08) * (1. - smooth(0.62, 1., open));
        if fade <= 0. {
            return;
        }
        let shades = [
            rgb(0x13, 0x7a, 0x3f),
            rgb(0x22, 0xb0, 0x5c),
            green(1.),
            tone(GREEN_LIGHT, 1.),
            ink(1.),
        ];
        let thin = lerp(1., 0.14, clamp01(open * 1.4));
        for (n, stroke) in self.mark.strokes().into_iter().enumerate() {
            for i in 0..RIBBONS {
                let ribbon = &self.comp.ribbons[n * RIBBONS + i];
                let base = -STROKE / 2. + STROKE * (i as f32 + 0.5) / RIBBONS as f32;
                let offset = base * (1. + ribbon.spread.abs() * 2.2 * clamp01(part - ribbon.lag))
                    + ribbon.spread * 5. * clamp01(part - ribbon.lag);
                let width = STROKE / RIBBONS as f32 * 1.15 * thin * xf.scale;
                let colour = shades[ribbon.shade as usize];
                pen.line(
                    &xf.all(&stroke.offset(offset)),
                    width,
                    with_alpha(colour, fade * ribbon.alpha),
                );
            }
        }
    }
}

fn with_alpha(colour: Rgba, a: f32) -> Rgba {
    Rgba { a: clamp01(a), ..colour }
}

fn cubic(p0: P, p1: P, p2: P, p3: P, t: f32) -> P {
    let u = 1. - t;
    (
        u * u * u * p0.0 + 3. * u * u * t * p1.0 + 3. * u * t * t * p2.0 + t * t * t * p3.0,
        u * u * u * p0.1 + 3. * u * u * t * p1.1 + 3. * u * t * t * p2.1 + t * t * t * p3.1,
    )
}

/// Points on a circle from `a0` to `a1` (radians, clockwise on screen).
fn arc(c: P, r: f32, a0: f32, a1: f32, steps: usize) -> Vec<P> {
    if (a1 - a0).abs() < 1e-4 {
        return Vec::new();
    }
    (0..=steps)
        .map(|i| {
            let a = lerp(a0, a1, i as f32 / steps as f32);
            (c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect()
}

/// The pieces of a polyline between two x positions.
fn clip_x(points: &[P], lo: f32, hi: f32) -> Vec<Vec<P>> {
    let mut pieces = Vec::new();
    let mut current: Vec<P> = Vec::new();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (t0, t1) = if (b.0 - a.0).abs() < 1e-6 {
            if a.0 >= lo && a.0 <= hi { (0., 1.) } else { (1., 0.) }
        } else {
            let ta = (lo - a.0) / (b.0 - a.0);
            let tb = (hi - a.0) / (b.0 - a.0);
            (ta.min(tb).max(0.), ta.max(tb).min(1.))
        };
        if t0 < t1 {
            let p = |t: f32| (lerp(a.0, b.0, t), lerp(a.1, b.1, t));
            if current.is_empty() {
                current.push(p(t0));
            }
            current.push(p(t1));
            if t1 < 1. {
                pieces.push(std::mem::take(&mut current));
            }
        } else if !current.is_empty() {
            pieces.push(std::mem::take(&mut current));
        }
    }
    if current.len() > 1 {
        pieces.push(current);
    }
    pieces.retain(|p| p.len() > 1);
    pieces
}

// ── drawing ─────────────────────────────────────────────────────────────────────────────────────

/// Paints on the window in stage coordinates, with a global opacity.
struct Pen<'a> {
    window: &'a mut Window,
    cx: &'a mut App,
    dx: f32,
    dy: f32,
    alpha: f32,
}

impl Pen<'_> {
    fn pt(&self, p: P) -> Point<Pixels> {
        point(px(p.0 + self.dx), px(p.1 + self.dy))
    }

    fn colour(&self, c: Rgba) -> Rgba {
        with_alpha(c, c.a * self.alpha)
    }

    fn alpha_scale(&mut self, by: f32, f: impl FnOnce(&mut Self)) {
        if by <= 0. {
            return;
        }
        let old = self.alpha;
        self.alpha *= by;
        f(self);
        self.alpha = old;
    }

    fn bounds(&self, r: Rect) -> Bounds<Pixels> {
        Bounds { origin: self.pt((r.x, r.y)), size: size(px(r.w), px(r.h)) }
    }

    fn rect(&mut self, r: Rect, c: Rgba) {
        let c = self.colour(c);
        if c.a <= 0.003 || r.w <= 0. || r.h <= 0. {
            return;
        }
        let b = self.bounds(r);
        self.window.paint_quad(fill(b, c));
    }

    fn disc(&mut self, c: P, r: f32, colour: Rgba) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let b = self.bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        self.window.paint_quad(fill(b, colour).corner_radii(px(r)));
    }

    fn ring(&mut self, c: P, r: f32, width: f32, colour: Rgba, inside: Option<Rgba>) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let r = r + width / 2.;
        let b = self.bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        let bg = inside.map_or(Rgba { a: 0., ..colour }, |i| self.colour(i));
        self.window.paint_quad(quad(
            b,
            px(r),
            bg,
            px(width),
            Hsla::from(colour),
            Default::default(),
        ));
    }

    fn square_outline(&mut self, c: P, side: f32, colour: Rgba, inside: Rgba) {
        let colour = self.colour(colour);
        let bg = self.colour(inside);
        let b = self.bounds(Rect { x: c.0 - side / 2., y: c.1 - side / 2., w: side, h: side });
        self.window.paint_quad(quad(b, px(0.), bg, px(1.), Hsla::from(colour), Default::default()));
    }

    /// A soft light: a disc of radius `r` blurred by `blur`.
    fn glow(&mut self, c: P, r: f32, colour: Rgba, blur: f32) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let b = self.bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        let shadow = BoxShadow {
            color: Hsla::from(colour),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        };
        self.window.paint_shadows(b, px(r).into(), &[shadow]);
    }

    fn line(&mut self, points: &[P], width: f32, colour: Rgba) {
        self.stroke(points, width, colour, None);
    }

    fn dashed(&mut self, points: &[P], width: f32, colour: Rgba, on: f32, off: f32) {
        self.stroke(points, width, colour, Some([on, off]));
    }

    fn stroke(&mut self, points: &[P], width: f32, colour: Rgba, dash: Option<[f32; 2]>) {
        let colour = self.colour(colour);
        if points.len() < 2 || colour.a <= 0.003 || width <= 0. {
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        if let Some([on, off]) = dash {
            path = path.dash_array(&[px(on), px(off)]);
        }
        path.move_to(self.pt(points[0]));
        for &p in &points[1..] {
            path.line_to(self.pt(p));
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn run(text: &str, colour: Rgba) -> TextRun {
        TextRun {
            len: text.len(),
            font: font(FONT_MONO),
            color: Hsla::from(colour),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    fn text_width(&mut self, text: &str, size: f32) -> f32 {
        let run = Self::run(text, ink(1.));
        let line =
            self.window.text_system().shape_line(text.to_string().into(), px(size), &[run], None);
        f32::from(line.width)
    }

    /// Text whose left end sits at `at`, centred on it vertically.
    fn text(&mut self, text: &str, at: P, size: f32, colour: Rgba) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 {
            return;
        }
        let run = Self::run(text, colour);
        let line =
            self.window.text_system().shape_line(text.to_string().into(), px(size), &[run], None);
        let height = size * 1.3;
        let origin = self.pt((at.0, at.1 - height / 2.));
        let _ = line.paint(origin, px(height), self.window, self.cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_always_draws_the_same_composition() {
        assert_eq!(Composition::new(42), Composition::new(42));
        assert_ne!(Composition::new(1), Composition::new(2));
        let c = Composition::new(7);
        assert!((-2.4..=-0.9).contains(&c.orbit_start));
        assert!(c.dot_start > c.orbit_start + 1.8);
        assert!(c.curve_flip == 1. || c.curve_flip == -1.);
        assert_eq!(c.cells.len(), ROWS * COLS);
        assert!(
            c.cells
                .iter()
                .all(|cell| (0. ..=4.).contains(&cell.level) && (0. ..1.).contains(&cell.along))
        );
        assert_eq!(c.ribbons.len(), RIBBONS * 3);
        // Launches differ.
        assert_ne!(Composition::new(launch_seed()), Composition::new(launch_seed() ^ 1));
    }

    #[test]
    fn the_generator_stays_in_range() {
        let mut rng = Rng::new(0);
        for _ in 0..10_000 {
            let x = rng.next();
            assert!((0. ..1.).contains(&x));
        }
    }

    #[test]
    fn polylines_measure_and_cut() {
        let line = Polyline::new(vec![(0., 0.), (10., 0.), (10., 10.)]);
        assert_eq!(line.length(), 20.);
        assert_eq!(line.point_at(15.), (10., 5.));
        assert_eq!(line.partial(0.25), vec![(0., 0.), (5., 0.)]);
        assert_eq!(*line.partial(1.).last().unwrap(), (10., 10.));
        // Moved to its left (up, on screen, for a line going right).
        assert_eq!(line.offset(2.)[0], (0., 2.));
    }

    #[test]
    fn the_mark_matches_its_svg() {
        let mark = Mark::new();
        assert_eq!(mark.rail.length(), 64.);
        assert_eq!(mark.along(0.), (42., 28.));
        let end = mark.along(1.);
        assert!(dist(end, (42., 92.)) < 1e-3);
        // The push's circle fits inside the lower counter.
        for &p in &mark.counter {
            assert!(dist(p, COUNTER_CENTRE) >= COUNTER_R - 0.01, "{p:?}");
        }
    }

    #[test]
    fn clipping_keeps_only_the_band() {
        let pieces = clip_x(&[(0., 0.), (10., 0.)], 2., 4.);
        assert_eq!(pieces, vec![vec![(2., 0.), (4., 0.)]]);
        assert!(clip_x(&[(0., 0.), (1., 0.)], 2., 4.).is_empty());
    }

    fn frame(phases: Phases) -> Frame {
        let card = Rect { x: 210., y: 150., w: 940., h: 560. };
        let stage = Rect { x: 0., y: 0., w: 1360., h: 860. };
        Frame {
            t: 3.,
            dt: 0.016,
            phases,
            card,
            stage,
            window: card,
            app_bg: rgb(0x1f, 0x1f, 0x1f),
            fade: 1.,
        }
    }

    #[test]
    fn the_push_ends_with_the_counter_over_the_whole_window() {
        let art = Art::new(3);
        assert!(art.hole(&frame(Phases::at(1.0))).is_none());
        let end = frame(Phases::at(super::super::timeline::FINALE));
        let hole = art.hole(&end).unwrap();
        // The circle inside the counter covers every corner of the stage.
        let xf = art.mark_xf(&end);
        let centre = xf.at(COUNTER_CENTRE);
        let radius = COUNTER_R * xf.scale * 0.97;
        for corner in [(0., 0.), (1360., 0.), (0., 860.), (1360., 860.)] {
            assert!(dist(centre, corner) < radius, "{corner:?}");
        }
        assert_eq!(hole.len(), art.mark.counter.len());
    }
}
