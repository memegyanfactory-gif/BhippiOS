//! The launch splash's artwork, drawn live: construction geometry
//! (golden-ratio circles, a protractor, a pen-tool curve with its handles,
//! live measurements, a faint dot grid) around the Branch B mark,
//! half-built, and a small grid of "AI pixels" flickering like a git
//! contribution graph in the accent green. It draws through a [`Backend`]:
//! GPUI paths on the card, tiny-skia on the finale's stage
//! ([`super::overlay`]).
//!
//! The finale ([`super::timeline::Phases`]): the construction folds away,
//! the pixels fly into the mark, the mark completes and glides to the
//! card's centre while the card grows to the app window's place; it pops
//! as it settles and a light sweeps across it; the camera eases back, then
//! rushes through the mark's lower counter. The strokes split into
//! coloured strands that fan out with depth (near ones faster) trailing
//! fading copies, commit pixels streak past, and the counter
//! ([`Art::hole`], see-through on the stage) opens onto the app with a
//! rim of light and a short bloom.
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
    self, Phases, clamp01, ease_in_out, ease_out, ease_out_back, lerp, smooth, span,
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
/// A touch of teal for the push's strands and sparks.
const TEAL: (u8, u8, u8) = (0x2d, 0xd4, 0xbf);
/// The push's strand colours: deep green … pale green, white, teal.
const SHADES: [(u8, u8, u8); 6] =
    [(0x13, 0x7a, 0x3f), (0x22, 0xb0, 0x5c), GREEN, GREEN_LIGHT, (0xf4, 0xfa, 0xf6), TEAL];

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
const SPARKS: usize = 70;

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
    /// An index into the strand colours: 0 deep green … 3 pale green,
    /// 4 white, 5 teal.
    pub shade: u8,
    /// 0 far … 1 near the camera (inner strands are nearer, and rush past faster).
    pub depth: f32,
}

/// A "commit pixel" streaking towards the camera in the push.
#[derive(Debug, Clone, PartialEq)]
pub struct Spark {
    /// Its direction from the counter's centre.
    pub angle: f32,
    /// How far out it starts, in the mark's units.
    pub reach: f32,
    pub depth: f32,
    /// When it lights up, as a share of the push.
    pub delay: f32,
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
    pub sparks: Vec<Spark>,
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
            .map(|i| {
                let roll = rng.next();
                // Inner strands (the middle of a stroke) are nearer the camera.
                let across = ((i % RIBBONS) as f32 + 0.5) / RIBBONS as f32 * 2. - 1.;
                Ribbon {
                    spread: rng.between(-1., 1.),
                    lag: rng.between(0., 0.12),
                    alpha: rng.between(0.6, 1.),
                    shade: if roll < 0.12 {
                        4
                    } else if roll < 0.2 {
                        5
                    } else {
                        rng.pick(&[0, 1, 1, 2, 2, 3])
                    },
                    depth: clamp01(1. - across.abs() + rng.between(-0.15, 0.15)),
                }
            })
            .collect();
        let sparks = (0..SPARKS)
            .map(|_| {
                let roll = rng.next();
                Spark {
                    angle: rng.between(0., TAU),
                    reach: rng.between(3., 26.),
                    depth: rng.next(),
                    delay: rng.between(0., 0.3),
                    shade: if roll < 0.25 {
                        4
                    } else if roll < 0.37 {
                        5
                    } else {
                        rng.pick(&[1, 2, 2, 3, 3])
                    },
                }
            })
            .collect();
        Self { orbit_start, dot_start, drift, curve_flip, turn0, cells, ribbons, sparks }
    }
}

// ── the Branch B mark, in its SVG's units (bhippi-mark.svg) ──────────────────────────────────────

pub type P = (f32, f32);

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
/// How far the hole opens across the counter.
const HOLE: f32 = 0.97;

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
    /// The card's own corners and border, when the artwork draws them
    /// (the finale's stage); `None` where the window has them.
    pub edges: Option<Edges>,
}

/// The card's corners and border, drawn by the artwork.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    /// The card's corner radius, and the app window's it grows into.
    pub from: f32,
    pub to: f32,
    /// The card's border, gone once it has grown.
    pub border: Rgba,
}

/// Where the mark stands across the art panel: at the end of the ascent.
const MARK_AT: f32 = 0.71;

/// Where the info column ends, as a share of the card's width.
pub const SPLIT: f32 = 0.46;

/// The artwork's state between frames.
#[derive(Clone)]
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
            lerp(split + art_w * MARK_AT, frame.stage.x + frame.stage.w / 2., glide),
            lerp(card.y + card.h / 2., frame.stage.y + frame.stage.h / 2., glide),
        );
        // The mark pops a little as it settles; the camera then eases back
        // before the push (see `push`).
        let pop = 1. + 0.06 * timeline::spring(frame.phases.settle / 0.7);
        let k = lerp(1., final_scale / idle_scale, glide) * pop;
        (centre, r, idle_scale * k)
    }

    /// The camera's push at `open`: the zoom about the lower counter, and
    /// where that pivot is.
    fn push(&self, frame: &Frame, open: f32, centre: P, scale: f32) -> (f32, P) {
        let s = frame.stage;
        let half_diag = (s.w * s.w + s.h * s.h).sqrt() / 2.;
        // The zoom at which the opened counter's circle covers the stage.
        let cover = (half_diag / (COUNTER_R * HOLE * scale)).max(1.02);
        let zoom = timeline::push_zoom(open, cover);
        let start = (
            centre.0 + (COUNTER_CENTRE.0 - MARK_CENTRE.0) * scale,
            centre.1 + (COUNTER_CENTRE.1 - MARK_CENTRE.1) * scale,
        );
        let end = (s.x + s.w / 2., s.y + s.h / 2.);
        let e = ease_in_out(clamp01(open / timeline::REVEAL));
        (zoom, (lerp(start.0, end.0, e), lerp(start.1, end.1, e)))
    }

    fn mark_xf(&self, frame: &Frame) -> Xf {
        self.mark_xf_at(frame, frame.phases.open, 0.)
    }

    /// The mark's placement at push progress `open`, for something at
    /// `depth` (parallax: nearer things rush past faster).
    fn mark_xf_at(&self, frame: &Frame, open: f32, depth: f32) -> Xf {
        let (centre, _, scale) = self.group(frame);
        if open <= 0. {
            return Xf {
                origin: (centre.0 - MARK_CENTRE.0 * scale, centre.1 - MARK_CENTRE.1 * scale),
                scale,
            };
        }
        let (zoom, pivot) = self.push(frame, open, centre, scale);
        let s = scale * timeline::parallax(zoom, depth);
        Xf { origin: (pivot.0 - COUNTER_CENTRE.0 * s, pivot.1 - COUNTER_CENTRE.1 * s), scale: s }
    }

    /// The hole the app shows through during the push, on the stage: the
    /// lower counter, opening from its middle as the push starts.
    /// Where the mark's foot rests (and with it everyone in the ascent).
    #[cfg(test)]
    fn ground(&self, frame: &Frame) -> f32 {
        self.mark_xf(frame).at((MARK_CENTRE.0, END_NODE.1 + 6.)).1
    }

    pub fn hole(&self, frame: &Frame) -> Option<Vec<P>> {
        let open = frame.phases.open;
        if open <= 0. {
            return None;
        }
        let grow = ease_out(clamp01(open / 0.3)) * HOLE;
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
    pub fn paint(&mut self, frame: &Frame, out: &mut dyn Backend) {
        let ph = frame.phases;
        let finale = ph != Phases::IDLE;
        if finale && self.upper_at_finish.is_none() {
            self.upper_at_finish = Some(upper_idle(frame.t));
        }
        let mut pen = Pen { out, dx: -frame.window.x, dy: -frame.window.y, alpha: frame.fade };
        // The bloom as the app is revealed: a brief green-white flash over it.
        let bloom = rgba(0.75, 1., 0.85, 0.16 * timeline::bloom(ph.open));
        let hole = self.hole(frame);
        if let Some(hole) = &hole
            && covers(hole, frame.window)
        {
            // The app shows through the whole window: only what rushes past
            // in front of it is left to draw.
            pen.wipe(bloom);
            self.paint_ribbons(&mut pen, frame);
            self.paint_sparks(&mut pen, frame);
            return;
        }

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
        let radius = frame.edges.map_or(0., |e| lerp(e.from, e.to, ph.grow));
        if frame.edges.is_some() {
            // The app window's place dims a little while the card grows
            // into it (a wipe: the window is the app window's place).
            let dim = 0.32 * ease_out(clamp01(ph.gather / 0.5)) * (1. - ph.grow);
            pen.wipe(rgba(0., 0., 0., dim));
        }
        pen.rect_round(now, ground, radius);
        if merge < 1. {
            let column = Rect { x: card.x, y: card.y, w: split - card.x, h: card.h };
            let colour = with_alpha(mix(BG_LEFT, frame.app_bg, ph.grow), 1. - merge);
            match frame.edges {
                // Its outer corners are the card's.
                Some(_) => {
                    pen.rect_round(column, colour, radius);
                    let inner = (radius + 1.).min(column.w);
                    pen.rect(Rect { x: split - inner, w: inner, ..column }, ground);
                    pen.rect(Rect { x: split - inner, w: inner, ..column }, colour);
                }
                None => pen.rect(column, colour),
            }
            pen.rect(
                Rect { x: split.round(), y: card.y, w: 1., h: card.h },
                ink(0.06 * (1. - merge)),
            );
        }
        if card.h >= 480. && !finale {
            Self::signals(&mut pen, card, frame.t);
        }
        if let Some(edges) = frame.edges {
            let border = 1. - ph.grow;
            if border > 0. {
                pen.outline(now, radius, with_alpha(edges.border, border));
            }
        }
        // A soft green light behind the mark: over the grown card, as solid
        // rings of the ground tinted green (cheap to fill); before, a glow.
        let halo = r * 1.25 * k;
        let light = green(0.035 + 0.06 * ph.settle);
        let reach = halo * 0.5 + halo;
        let inside = gx - reach >= now.x
            && gx + reach <= now.x + now.w
            && gy - reach >= now.y
            && gy + reach <= now.y + now.h;
        if inside && merge >= 1. && frame.edges.is_some() {
            const RINGS: usize = 10;
            for i in 0..RINGS {
                // Outermost first; each ring's share of the radius.
                let share = 1. - i as f32 / RINGS as f32;
                // A smooth falloff from the middle to nothing at the edge.
                let a = light.a * 1.6 * (1. - smooth(0., 1., share));
                pen.disc((gx, gy), reach * share, mix(ground, Rgba { a: 1., ..light }, clamp01(a)));
            }
        } else {
            pen.glow((gx, gy), halo * 0.5, light, halo);
        }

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

        // The reactor's far half, the mark, then its near half over the mark.
        let reactor = self.reactor(frame, (gx, gy), r, k);
        reactor.paint(&mut pen, false);
        self.paint_ascent(&mut pen, frame, split, art_w);
        self.paint_mark(&mut pen, frame);
        reactor.paint(&mut pen, true);
        self.paint_pixels(&mut pen, frame, split, card);
        if ph.open > 0. {
            // The app shows through the counter (where the backend can make
            // pixels see-through), with a rim of light round the opening;
            // the strands and sparks rush past in front of it.
            if let Some(hole) = hole {
                pen.clear(&hole, bloom);
                let rim = clamp01(ph.open / 0.06) * (1. - smooth(0.7, 0.95, ph.open));
                if rim > 0. {
                    let mut ring = hole.clone();
                    ring.push(hole[0]);
                    let xf = self.mark_xf(frame);
                    pen.line(&ring, 1.6 * xf.scale.min(6.), tone(GREEN_LIGHT, 0.75 * rim));
                    pen.line(&ring, 0.5 * xf.scale.min(6.), ink(0.9 * rim));
                }
            }
            self.paint_ribbons(&mut pen, frame);
            self.paint_sparks(&mut pen, frame);
        }
    }

    /// A branching trace in the quiet space below the wordmark.
    fn signals(pen: &mut Pen, card: Rect, t: f32) {
        let x = card.x + 34.;
        let y = card.y + card.h * 0.30;
        let w = card.w * SPLIT - 68.;
        let a = ease_out(clamp01((t - 0.12) / 0.55));
        if a <= 0. {
            return;
        }
        for tick in 0..=32 {
            let u = x + w * tick as f32 / 32.;
            let h = if tick % 8 == 0 { 6. } else { 2. };
            pen.line(&[(u, y + 46.), (u, y + 46. + h)], 1., ink(0.19 * a));
        }
        for branch in -2..=2 {
            let b = branch as f32;
            let phase = (t * 0.59 + 0.12 * b).rem_euclid(1.);
            let point = |u: f32| {
                let envelope = (u * std::f32::consts::PI).sin().powi(2);
                let drift = (u * 7. + t * 2.2 + b * 0.6).sin();
                (x + w * u, y + envelope * (b * 15. + drift * 8.))
            };
            let path: [P; 49] = std::array::from_fn(|i| point(i as f32 / 48.));
            pen.line(&path, 1., green(a * (0.52 - 0.14 * b.abs())));
            let tail: [P; 9] =
                std::array::from_fn(|i| point((phase - 0.012 * (8 - i) as f32).max(0.)));
            pen.line(&tail, 1.4, green(0.8 * a));
            pen.disc(point(phase), 5., green(0.13 * a));
            pen.disc(point(phase), 2., ink(0.94 * a));
        }
        for end in [x, x + w] {
            pen.ring((end, y), 4., 1., green(a), Some(BG_LEFT));
        }
    }

    /// The ascent: an ape, an early human and a modern human, sketched live
    /// in flowing fibres and walking a timeline towards the mark, which
    /// stands at its end as what comes next. A spark passes from the
    /// human's hand to the mark's node. Every launch draws them a little
    /// differently (the fibres take their sway from the seed).
    fn paint_ascent(&self, pen: &mut Pen, frame: &Frame, split: f32, art_w: f32) {
        let ph = frame.phases;
        let t = frame.t;
        let fade = ph.construction * (1. - ease_out(clamp01(ph.gather / 0.55)));
        if fade <= 0.01 || ph.open > 0. {
            return;
        }
        let card = frame.card;
        let xf = self.mark_xf(frame);
        // Everyone stands on the line the mark stands on.
        let ground = xf.at((MARK_CENTRE.0, END_NODE.1 + 6.)).1;
        let tall = MARK_HEIGHT * xf.scale;
        let sway = self.comp.turn0;
        // In the finale they stream into the mark.
        let drift = ph.gather * ph.gather * art_w * 0.12;
        pen.alpha_scale(fade, |pen| {
            let caption = ease_out(span(t, 0.2, 0.8));
            pen.text("fig. 1 \u{2014} ascent", (split + 30., card.y + 34.), 9., ink(0.3 * caption));

            // The timeline they walk.
            let line = ease_in_out(span(t, 0.1, 1.6));
            let (x0, x1) = (split + art_w * 0.06, split + art_w * 0.94);
            pen.line(&[(x0, ground), (lerp(x0, x1, line), ground)], 1., ink(0.16));
            for tick in 0..=44 {
                let u = tick as f32 / 44.;
                if u > line {
                    break;
                }
                let h = if tick % 4 == 0 { 5. } else { 2. };
                let x = lerp(x0, x1, u);
                pen.line(&[(x, ground), (x, ground + h)], 1., ink(0.14));
            }

            let mut hand = None;
            let mut last = 0.;
            for (i, (walker, at, height, when, epoch)) in WALKERS.into_iter().enumerate() {
                let shown = ease_in_out(span(t, when, 1.1));
                let x = split + art_w * at;
                let label = ease_out(span(t, when + 0.5, 0.7));
                let w = pen.text_width(epoch, 9.);
                pen.text(epoch, (x - w / 2., ground + 18.), 9., ink(0.34 * label));
                if shown <= 0. {
                    continue;
                }
                let figure = walker.stand(t * 1.15 + i as f32 * 1.9);
                let scale = tall * height;
                let place = |p: P| (x + drift + p.0 * scale, ground + p.1 * scale);
                // Later walkers are drawn brighter: nearer to now.
                let bright = 0.42 + 0.22 * i as f32;
                for (n, limb) in figure.limbs.iter().enumerate() {
                    let seed = sway + (i * 17 + n * 5) as f32;
                    let depth = if limb.far { 0.45 } else { 1. };
                    fibres(
                        pen,
                        place(limb.from),
                        place(limb.to),
                        (limb.thick.0 * scale, limb.thick.1 * scale),
                        seed,
                        t,
                        shown,
                        bright * depth,
                    );
                }
                // The head: a few swaying rings.
                let centre = place(figure.head.0);
                let radius = figure.head.1 * scale;
                for ring in 0..3 {
                    let rr = radius * (1. - 0.24 * ring as f32);
                    let sweep = TAU * shown;
                    let points: Vec<P> = (0..=22)
                        .map(|n| {
                            let a = -PI / 2. + sweep * n as f32 / 22.;
                            let wob =
                                1. + 0.05 * (a * 3. + t * 1.3 + sway + ring as f32 * 2.1).sin();
                            (centre.0 + a.cos() * rr * wob, centre.1 + a.sin() * rr * wob)
                        })
                        .collect();
                    pen.line(&points, 1., ink(bright * (0.75 - 0.2 * ring as f32)));
                }
                hand = Some(place(figure.hand));
                last = shown;
            }

            // The mark's own caption, and the spark handed to it.
            let now = ease_out(span(t, 2.0, 0.7));
            let mark_x = xf.at((MARK_CENTRE.0, 0.)).0;
            let w = pen.text_width("now", 9.);
            pen.text("now", (mark_x - w / 2., ground + 18.), 9., green(0.8 * now));
            if let Some(hand) = hand {
                let node = xf.at(START_NODE);
                let lift = (hand.0 - node.0).abs() * 0.35;
                let bend = ((hand.0 + node.0) / 2., hand.1.min(node.1) - lift);
                let arc = |u: f32| {
                    let v = 1. - u;
                    (
                        v * v * hand.0 + 2. * v * u * bend.0 + u * u * node.0,
                        v * v * hand.1 + 2. * v * u * bend.1 + u * u * node.1,
                    )
                };
                let drawn = ease_in_out(span(t, 1.9, 0.9)) * last;
                if drawn > 0. {
                    let steps = (40. * drawn) as usize;
                    for piece in 0..steps / 5 {
                        let points: Vec<P> =
                            (0..=5).map(|n| arc((piece * 5 + n) as f32 / 40.)).collect();
                        let u = (piece as f32 * 5. + 2.5) / 40.;
                        pen.line(&points, 1.6, mix(green(0.4), tone(GREEN_LIGHT, 0.95), u));
                    }
                    pen.ring(hand, 3., 1., green(0.7 * drawn), None);
                    for spark in 0..3 {
                        let u = (t * 0.45 + spark as f32 / 3.).fract();
                        if u < drawn {
                            let glow = (u * PI).sin();
                            pen.disc(arc(u), 4.5, green(0.2 * glow));
                            pen.disc(arc(u), 1.8, ink(0.95 * glow));
                        }
                    }
                }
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

            // A light sweeping across the finished mark as it settles: a soft
            // band with a bright core, then a glint on the start node.
            let (at, bright) = timeline::sweep(ph.settle);
            if bright > 0.01 {
                let (x0, x1) = (xf.at((30., 0.)).0, xf.at((92., 0.)).0);
                let band = lerp(x0 - 24. * s, x1 + 24. * s, at);
                for (half, w, a) in [(14., 0.9, 0.18), (8., 0.75, 0.32), (3.5, 0.55, 0.75)] {
                    let half = half * s;
                    for stroke in self.mark.strokes() {
                        for piece in clip_x(&xf.all(&stroke.partial(1.)), band - half, band + half)
                        {
                            pen.line(&piece, width * w, tone((0xff, 0xff, 0xff), a * bright));
                        }
                    }
                }
            }
            let glint = span(ph.settle, 0.7, 0.3);
            if glint > 0. && ph.open <= 0. {
                let c = xf.at(START_NODE);
                let g = (glint * PI).sin();
                let reach = 22. * s * g;
                pen.glow(c, 4. * s * g, tone(GREEN_LIGHT, 0.5 * g), 12. * s * g);
                pen.line(&[(c.0 - reach, c.1), (c.0 + reach, c.1)], 1.4, ink(0.85 * g));
                pen.line(&[(c.0, c.1 - reach * 0.6), (c.0, c.1 + reach * 0.6)], 1.2, ink(0.7 * g));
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

    /// The mind round the Branch B mark, as flat drawing orders: a turning
    /// globe of meridians and parallels with signals along them, crossings
    /// that fire and a scan line, real 3D geometry seen through a
    /// perspective lens and shaded by depth. What is behind the mark and
    /// what is in front of it come back apart, so the globe holds the mark
    /// inside it. Lines only: no images, nothing for the GPU.
    fn reactor(&self, frame: &Frame, c: P, r: f32, k: f32) -> Reactor {
        let mut out = Reactor::default();
        let ph = frame.phases;
        let t = frame.t;
        let fade =
            (1. - ease_out(clamp01(ph.gather / 0.8))) * (1. - ease_out(clamp01(ph.open / 0.05)));
        // It assembles itself once the walkers have arrived.
        let build = ease_in_out(span(t, 1.2, 1.5));
        let unit = r * k;
        if fade <= 0.01 || build <= 0. || unit < 24. {
            return out;
        }
        out.alpha = fade * ease_out(clamp01(build * 3.));
        // Where the two notes hang: off the globe's top right and the
        // ring's near left edge.
        // In the finale the housing turns to face the viewer and spins up.
        let lock = ease_in_out(clamp01(ph.gather / 0.7));
        let rush = lock * lock * 2.4;
        let pulse = 0.5 + 0.5 * (t * 2.1).sin();
        let weight = k.clamp(0.6, 2.5);
        let lens = Lens { centre: c, unit };

        // The core's light, behind everything.
        out.back.push(Prim::Glow(c, unit * 0.2, green(0.22 + 0.1 * pulse), unit * 0.6));
        out.back.push(Prim::Glow(
            c,
            unit * 0.08,
            tone(GREEN_LIGHT, 0.22 + 0.1 * pulse),
            unit * 0.22,
        ));

        // The mind: a globe of meridians and parallels round the mark, turning
        // on a leaning axis. Signals run along its meridians and the grid's
        // crossings fire now and then; a scan line travels up and down it.
        // The far side shows behind the mark, the near side over it.
        let globe = 0.62 * (0.6 + 0.4 * ease_out_back(span(t, 1.2, 1.2)));
        let turn = t * 0.2 + rush;
        let place = |v: V3| -> V3 {
            let v = rot_x(rot_y(v, turn), 0.3);
            [v[0] * globe, v[1] * globe, v[2] * globe]
        };
        // A point by longitude and latitude.
        let on = |long: f32, lat: f32| {
            place([long.cos() * lat.cos(), lat.sin(), long.sin() * lat.cos()])
        };
        let wire = |lit: f32| green((0.035 + 0.2 * lit * lit) * build);
        const MERIDIANS: usize = 6;
        for m in 0..MERIDIANS {
            let long = m as f32 / MERIDIANS as f32 * PI;
            out.curve(&lens, 16, build, weight, globe, |u| on(long, u * TAU), wire);
        }
        let parallels = [-0.52_f32, 0., 0.52];
        for lat in parallels {
            out.curve(&lens, 16, build, weight, globe, |u| on(u * TAU, lat), wire);
        }
        // Crossings fire.
        for m in 0..MERIDIANS * 2 {
            for (n, lat) in parallels.into_iter().enumerate() {
                let at = on(m as f32 / MERIDIANS as f32 * PI, lat);
                let lit = lit(at[2], globe);
                let (p, s) = lens.see(at);
                let fire = (t * 1.3 + (m * 3 + n) as f32 * 2.4).sin().max(0.).powi(10);
                if fire > 0.05 {
                    out.put(at[2], Prim::Disc(p, 5. * weight * s, green(0.3 * fire * lit)));
                }
                out.put(
                    at[2],
                    Prim::Disc(
                        p,
                        (0.9 + 0.9 * lit) * weight * s,
                        mix(green(0.12 + 0.5 * lit), ink(0.95), fire * lit),
                    ),
                );
            }
        }
        // Signals along the meridians, each with a short fading tail.
        for i in 0..5 {
            let long = (i * 5 % (MERIDIANS * 2)) as f32 / MERIDIANS as f32 * PI;
            let head = t * (0.42 + 0.05 * i as f32) + i as f32 * 1.7;
            for (n, a) in [0.12, 0.3, 0.6].into_iter().enumerate() {
                let from = head - 0.3 + 0.1 * n as f32;
                let mid = on(long, from + 0.05);
                let tail: Vec<P> =
                    (0..=3).map(|k| lens.see(on(long, from + 0.1 * k as f32 / 3.)).0).collect();
                let lit = lit(mid[2], globe);
                out.put(mid[2], Prim::Line(tail, 1.6 * weight, tone(GREEN_LIGHT, a * lit * build)));
            }
            let at = on(long, head);
            let (p, s) = lens.see(at);
            let lit = lit(at[2], globe);
            out.put(at[2], Prim::Disc(p, 1.8 * weight * s, ink(0.95 * lit * build)));
        }
        // The scan line.
        let height = 0.9 * (t * 0.8).sin();
        out.curve(
            &lens,
            16,
            build,
            1.2 * weight,
            globe,
            |u| on(u * TAU, height.asin()),
            |lit| tone(GREEN_LIGHT, (0.05 + 0.5 * lit) * build),
        );

        out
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
    /// The push: each stroke splits into coloured strands that fan out as
    /// the camera rushes through, nearer ones faster (parallax), each
    /// trailing fading copies of where it just was (motion blur).
    fn paint_ribbons(&self, pen: &mut Pen, frame: &Frame) {
        let open = frame.phases.open;
        let view = frame.window;
        for (n, stroke) in self.mark.strokes().into_iter().enumerate() {
            for i in 0..RIBBONS {
                let ribbon = &self.comp.ribbons[n * RIBBONS + i];
                let base = -STROKE / 2. + STROKE * (i as f32 + 0.5) / RIBBONS as f32;
                let colour = tone(SHADES[ribbon.shade as usize % SHADES.len()], 1.);
                // The strand now, then its trail.
                // Nearer strands move further each frame and trail longer.
                let trails: &[f32] =
                    if ribbon.depth > 0.6 { &[1., 0.42, 0.16] } else { &[1., 0.35] };
                for (k, &trail) in trails.iter().enumerate() {
                    let at = open - k as f32 * 0.022;
                    if at <= 0. {
                        break;
                    }
                    let fade = clamp01(at / 0.08) * (1. - smooth(0.6, 0.97, at));
                    let a = fade * ribbon.alpha * trail;
                    if a <= 0.004 {
                        continue;
                    }
                    let part = clamp01(at * at * 1.6 - ribbon.lag);
                    let offset =
                        base * (1. + ribbon.spread.abs() * 2.6 * part) + ribbon.spread * 7. * part;
                    let xf = self.mark_xf_at(frame, at, ribbon.depth);
                    let thin = lerp(1., 0.16, clamp01(at * 1.3));
                    let width = STROKE / RIBBONS as f32 * 1.2 * thin * xf.scale;
                    let points = xf.all(&stroke.offset(offset));
                    for piece in clip_rect(&points, view, width) {
                        pen.line(&piece, width, with_alpha(colour, a));
                    }
                }
            }
        }
    }

    /// The push: commit pixels streak out of the counter towards the
    /// camera, nearer ones faster, as short trails with a bright head.
    fn paint_sparks(&self, pen: &mut Pen, frame: &Frame) {
        let open = frame.phases.open;
        let view = frame.window;
        for spark in &self.comp.sparks {
            let life = clamp01((open - spark.delay) / (1. - spark.delay));
            if life <= 0. || life >= 1. {
                continue;
            }
            let a = clamp01(life / 0.1) * (1. - smooth(0.55, 1., life));
            let place = |at: f32| {
                let xf = self.mark_xf_at(frame, at, 0.4 + spark.depth * 0.6);
                let d = spark.reach * (1. + life * 1.5);
                xf.at((
                    COUNTER_CENTRE.0 + spark.angle.cos() * d,
                    COUNTER_CENTRE.1 + spark.angle.sin() * d,
                ))
            };
            let head = place(open);
            let tail = place((open - 0.05).max(spark.delay));
            let colour = tone(SHADES[spark.shade as usize % SHADES.len()], 1.);
            let size = lerp(1.2, 5.5, spark.depth) * lerp(1., 2.2, life);
            if !view_has(view, head, size * 4.) && !view_has(view, tail, size * 4.) {
                continue;
            }
            for piece in clip_rect(&[tail, head], view, size) {
                pen.line(&piece, size * 0.7, with_alpha(colour, a * 0.55));
            }
            let half = size / 2.;
            pen.rect(
                Rect { x: head.0 - half, y: head.1 - half, w: size, h: size },
                with_alpha(colour, a),
            );
        }
    }
}

fn with_alpha(colour: Rgba, a: f32) -> Rgba {
    Rgba { a: clamp01(a), ..colour }
}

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

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a: clamp01(a) }
}

/// Whether `p` is inside `polygon` (even-odd).
fn inside(polygon: &[P], p: P) -> bool {
    let mut odd = false;
    let mut j = polygon.len().wrapping_sub(1);
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[j];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// Whether the (convex enough) `hole` covers all of `view`.
fn covers(hole: &[P], view: Rect) -> bool {
    hole.len() >= 3
        && [(0., 0.), (1., 0.), (0., 1.), (1., 1.), (0.5, 0.), (0.5, 1.), (0., 0.5), (1., 0.5)]
            .iter()
            .all(|&(u, v)| inside(hole, (view.x + view.w * u, view.y + view.h * v)))
}

/// Whether `p` is within `margin` of `view`.
fn view_has(view: Rect, p: P, margin: f32) -> bool {
    p.0 >= view.x - margin
        && p.0 <= view.x + view.w + margin
        && p.1 >= view.y - margin
        && p.1 <= view.y + view.h + margin
}

/// The pieces of a polyline inside `view` grown by `margin` (segments
/// wholly outside are dropped, so a stroke zoomed far past the window
/// never hands the rasteriser huge coordinates).
pub fn clip_rect(points: &[P], view: Rect, margin: f32) -> Vec<Vec<P>> {
    let (x0, y0) = (view.x - margin, view.y - margin);
    let (x1, y1) = (view.x + view.w + margin, view.y + view.h + margin);
    let mut pieces = Vec::new();
    let mut current: Vec<P> = Vec::new();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        // Liang–Barsky: the part of a→b inside the box.
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut t0, mut t1) = (0f32, 1f32);
        let mut inside = true;
        for (p, q) in [(-dx, a.0 - x0), (dx, x1 - a.0), (-dy, a.1 - y0), (dy, y1 - a.1)] {
            if p.abs() < 1e-9 {
                if q < 0. {
                    inside = false;
                    break;
                }
            } else {
                let r = q / p;
                if p < 0. {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        if !inside || t0 > t1 {
            if current.len() > 1 {
                pieces.push(std::mem::take(&mut current));
            }
            current.clear();
            continue;
        }
        let at = |t: f32| (a.0 + dx * t, a.1 + dy * t);
        if current.is_empty() {
            current.push(at(t0));
        } else if t0 > 0. {
            pieces.push(std::mem::take(&mut current));
            current.push(at(t0));
        }
        current.push(at(t1));
        if t1 < 1. {
            pieces.push(std::mem::take(&mut current));
        }
    }
    if current.len() > 1 {
        pieces.push(current);
    }
    pieces.retain(|p| p.len() > 1);
    pieces
}

/// One limb of a walker: from joint to joint, its half-width at each end,
/// and whether it is the far-side one. In units of the walker's height,
/// from its feet (y up is negative).
#[derive(Debug, Clone, Copy)]
struct Limb {
    from: P,
    to: P,
    thick: (f32, f32),
    far: bool,
}

/// A walker mid-stride.
#[derive(Debug, Clone)]
struct Figure {
    limbs: Vec<Limb>,
    /// The head's centre and radius.
    head: (P, f32),
    /// The leading hand.
    hand: P,
}

/// How a walker is built and carries itself: lengths as shares of its
/// height before it is stood up, angles in radians.
#[derive(Debug, Clone, Copy)]
struct Walker {
    /// How far the trunk leans forward from upright.
    lean: f32,
    torso: f32,
    thigh: f32,
    shin: f32,
    /// How bent the knees stay.
    knee: f32,
    upper: f32,
    fore: f32,
    /// Where the arms hang (forward of straight down) and bend.
    arm: f32,
    elbow: f32,
    neck: f32,
    head: f32,
    /// How far the head juts forward of the trunk's line.
    nod: f32,
    /// A muzzle, as a share of the head (0 for none).
    muzzle: f32,
    stride: f32,
    girth: f32,
}

/// The ascent, left to right: who, where across the panel, how tall
/// against the mark, when they are drawn and their time.
const WALKERS: [(Walker, f32, f32, f32, &str); 3] = [
    (
        Walker {
            lean: 1.02,
            torso: 0.44,
            thigh: 0.2,
            shin: 0.2,
            knee: 0.55,
            upper: 0.27,
            fore: 0.27,
            arm: 0.28,
            elbow: -0.12,
            neck: 0.04,
            head: 0.085,
            nod: 0.35,
            muzzle: 0.9,
            stride: 0.24,
            girth: 1.25,
        },
        0.11,
        0.46,
        0.25,
        "7 Ma",
    ),
    (
        Walker {
            lean: 0.42,
            torso: 0.37,
            thigh: 0.23,
            shin: 0.23,
            knee: 0.3,
            upper: 0.2,
            fore: 0.2,
            arm: 0.22,
            elbow: 0.3,
            neck: 0.05,
            head: 0.075,
            nod: 0.3,
            muzzle: 0.45,
            stride: 0.3,
            girth: 1.1,
        },
        0.285,
        0.72,
        0.6,
        "2 Ma",
    ),
    (
        Walker {
            lean: 0.05,
            torso: 0.33,
            thigh: 0.25,
            shin: 0.25,
            knee: 0.08,
            upper: 0.17,
            fore: 0.16,
            arm: 0.3,
            elbow: 0.55,
            neck: 0.05,
            head: 0.068,
            nod: 0.05,
            muzzle: 0.,
            stride: 0.36,
            girth: 0.95,
        },
        0.455,
        0.93,
        0.95,
        "0.3 Ma",
    ),
];

impl Walker {
    /// The walker at `phase` of its stride, stood on the ground (y = 0)
    /// and scaled to a height of 1.
    fn stand(&self, phase: f32) -> Figure {
        // A direction `a` forward of straight down, and of straight up.
        let down = |a: f32| (a.sin(), a.cos());
        let up = |a: f32| (a.sin(), -a.cos());
        let add = |p: P, d: P, len: f32| (p.0 + d.0 * len, p.1 + d.1 * len);
        let g = self.girth;
        let hip = (0., 0.);
        let shoulder = add(hip, up(self.lean), self.torso);
        let mut limbs =
            vec![Limb { from: hip, to: shoulder, thick: (0.07 * g, 0.085 * g), far: false }];
        let mut floor = f32::MIN;
        let mut hand = shoulder;
        // The far side first, so the near side is drawn over it.
        for (far, ph) in [(true, phase + PI), (false, phase)] {
            let swing = ph.sin();
            let thigh = self.knee * 0.6 + self.stride * swing;
            let knee = add(hip, down(thigh), self.thigh);
            // The knee folds as the leg comes through.
            let shin = thigh - self.knee * 1.3 - self.stride * 0.9 * (ph.cos().max(0.));
            let ankle = add(knee, down(shin), self.shin);
            let toe = (ankle.0 + 0.075, ankle.1);
            floor = floor.max(ankle.1);
            limbs.push(Limb { from: hip, to: knee, thick: (0.055 * g, 0.04 * g), far });
            limbs.push(Limb { from: knee, to: ankle, thick: (0.04 * g, 0.024 * g), far });
            limbs.push(Limb { from: ankle, to: toe, thick: (0.02 * g, 0.012 * g), far });
            // Arms swing against the legs.
            let arm = self.arm - self.stride * 0.8 * swing;
            let elbow = add(shoulder, down(arm), self.upper);
            let wrist = add(elbow, down(arm + self.elbow), self.fore);
            limbs.push(Limb { from: shoulder, to: elbow, thick: (0.04 * g, 0.03 * g), far });
            limbs.push(Limb { from: elbow, to: wrist, thick: (0.03 * g, 0.018 * g), far });
            if !far || wrist.0 > hand.0 {
                hand = wrist;
            }
        }
        let crown = up(self.lean + self.nod);
        let nape = add(shoulder, crown, self.neck);
        let head = add(shoulder, crown, self.neck + self.head);
        limbs.push(Limb { from: shoulder, to: nape, thick: (0.04 * g, 0.035 * g), far: false });
        if self.muzzle > 0. {
            let tip = add(head, (0.94, 0.34), self.head * (1. + self.muzzle));
            limbs.push(Limb {
                from: head,
                to: tip,
                thick: (self.head * 0.6, self.head * 0.3),
                far: false,
            });
        }
        // Stand it on the ground and measure it to its crown.
        let top = head.1 - self.head - floor;
        let size = 1. / -top;
        let fit = |p: P| (p.0 * size, (p.1 - floor) * size);
        for limb in &mut limbs {
            limb.from = fit(limb.from);
            limb.to = fit(limb.to);
            limb.thick = (limb.thick.0 * size, limb.thick.1 * size);
        }
        Figure { limbs, head: (fit(head), self.head * size), hand: fit(hand) }
    }
}

/// A limb as a sheaf of fine fibres that sway along its length: `shown`
/// (0 … 1) of each is drawn, at `bright`.
#[allow(clippy::too_many_arguments)]
fn fibres(
    pen: &mut Pen,
    from: P,
    to: P,
    thick: (f32, f32),
    seed: f32,
    t: f32,
    shown: f32,
    bright: f32,
) {
    const STEPS: usize = 7;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy).max(0.001);
    let (nx, ny) = (-dy / len, dx / len);
    let widest = thick.0.max(thick.1);
    // Thicker limbs carry more fibres.
    let count = ((widest / 1.6) as usize).clamp(2, 7);
    let last = ((STEPS as f32 * shown).ceil() as usize).min(STEPS);
    if last == 0 {
        return;
    }
    for j in 0..count {
        let across = j as f32 / (count - 1) as f32 * 2. - 1.;
        let points: Vec<P> = (0..=last)
            .map(|i| {
                let u = i as f32 / STEPS as f32;
                let half = lerp(thick.0, thick.1, u);
                let wave = (u * 4.5 + t * 1.4 + seed + j as f32 * 1.7).sin();
                let off = across * half + wave * half * 0.22;
                (from.0 + dx * u + nx * off, from.1 + dy * u + ny * off)
            })
            .collect();
        // The outline fibres are the firmest.
        let edge = across.abs();
        pen.line(&points, 1., ink(bright * (0.3 + 0.5 * edge * edge)));
    }
}

/// A point in the reactor's space: x right, y down, z towards the viewer,
/// in units of the reactor's radius.
type V3 = [f32; 3];

fn rot_x(v: V3, a: f32) -> V3 {
    let (s, c) = a.sin_cos();
    [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c]
}

fn rot_y(v: V3, a: f32) -> V3 {
    let (s, c) = a.sin_cos();
    [v[0] * c + v[2] * s, v[1], v[2] * c - v[0] * s]
}

/// The camera's distance, in reactor radii (nearer exaggerates depth).
const FOCAL: f32 = 4.2;

/// The perspective camera looking at the reactor.
struct Lens {
    centre: P,
    /// Pixels per unit at the centre's depth.
    unit: f32,
}

impl Lens {
    /// Where a point lands on screen, and how much nearness enlarges it.
    fn see(&self, v: V3) -> (P, f32) {
        let s = FOCAL / (FOCAL - v[2]);
        ((self.centre.0 + v[0] * self.unit * s, self.centre.1 + v[1] * self.unit * s), s)
    }
}

/// How lit something at depth `z` on a ring of `radius` is: 0 far … 1 near.
fn lit(z: f32, radius: f32) -> f32 {
    clamp01(0.5 + z / (2. * radius.max(0.01)))
}

/// One drawing order of the reactor, already on screen.
#[derive(Debug, Clone)]
enum Prim {
    Line(Vec<P>, f32, Rgba),
    Disc(P, f32, Rgba),
    Glow(P, f32, Rgba, f32),
}

/// The reactor for one frame: what lies behind the mark and what in front.
#[derive(Debug, Default)]
struct Reactor {
    alpha: f32,
    back: Vec<Prim>,
    front: Vec<Prim>,
}

impl Reactor {
    fn put(&mut self, z: f32, prim: Prim) {
        if z < 0. { self.back.push(prim) } else { self.front.push(prim) }
    }

    /// A closed curve through `point(0 … 1)` on something of `radius`, in
    /// `runs` short pieces each shaded by its own depth.
    #[allow(clippy::too_many_arguments)]
    fn curve(
        &mut self,
        lens: &Lens,
        runs: usize,
        shown: f32,
        width: f32,
        radius: f32,
        point: impl Fn(f32) -> V3,
        colour: impl Fn(f32) -> Rgba,
    ) {
        const STEPS: usize = 4;
        let step = 1. / (runs * STEPS) as f32;
        for run in 0..runs {
            if run as f32 / runs as f32 >= shown {
                break;
            }
            let from = (run * STEPS) as f32 * step;
            let points: Vec<P> =
                (0..=STEPS).map(|i| lens.see(point(from + i as f32 * step)).0).collect();
            let mid = point(from + STEPS as f32 * step / 2.);
            self.put(mid[2], Prim::Line(points, width, colour(lit(mid[2], radius))));
        }
    }

    fn paint(&self, pen: &mut Pen, front: bool) {
        let prims = if front { &self.front } else { &self.back };
        pen.alpha_scale(self.alpha, |pen| {
            for prim in prims {
                match prim {
                    Prim::Line(points, width, colour) => pen.line(points, *width, *colour),
                    Prim::Disc(c, r, colour) => pen.disc(*c, *r, *colour),
                    Prim::Glow(c, r, colour, blur) => pen.glow(*c, *r, *colour, *blur),
                }
            }
        });
    }
}

/// What the artwork draws with, in the window's logical pixels and final
/// colours: GPUI on the card, tiny-skia on the finale's stage.
pub trait Backend {
    /// A filled rectangle, its corners rounded by `radius`.
    fn rect(&mut self, r: Rect, colour: Rgba, radius: f32);
    /// A rounded rectangle's 1 px outline, inside its edge.
    fn rounded_outline(&mut self, r: Rect, radius: f32, width: f32, colour: Rgba);
    fn disc(&mut self, c: P, r: f32, colour: Rgba);
    /// A circle of radius `r` stroked `width` wide, optionally filled.
    fn ring(&mut self, c: P, r: f32, width: f32, colour: Rgba, inside: Option<Rgba>);
    /// A soft light: a disc of radius `r` blurred by `blur`.
    fn glow(&mut self, c: P, r: f32, colour: Rgba, blur: f32);
    fn stroke(&mut self, points: &[P], width: f32, colour: Rgba, dash: Option<[f32; 2]>);
    fn text_width(&mut self, _text: &str, _size: f32) -> f32 {
        0.
    }
    /// Text whose left end sits at `origin` (its line box's top-left).
    fn text(&mut self, _text: &str, _origin: P, _size: f32, _height: f32, _colour: Rgba) {}
    /// Makes the polygon see-through, or just `tint` (where the backend
    /// can; the card's window cannot).
    fn clear(&mut self, _polygon: &[P], _tint: Rgba) {}
    /// Replaces the whole window with `colour` (see-through where it is).
    fn wipe(&mut self, colour: Rgba);
}

/// Paints on a backend in stage coordinates, with a global opacity.
struct Pen<'a> {
    out: &'a mut dyn Backend,
    dx: f32,
    dy: f32,
    alpha: f32,
}

impl Pen<'_> {
    fn pt(&self, p: P) -> P {
        (p.0 + self.dx, p.1 + self.dy)
    }

    fn moved(&self, r: Rect) -> Rect {
        Rect { x: r.x + self.dx, y: r.y + self.dy, ..r }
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

    fn rect(&mut self, r: Rect, c: Rgba) {
        self.rect_round(r, c, 0.);
    }

    fn rect_round(&mut self, r: Rect, c: Rgba, radius: f32) {
        let c = self.colour(c);
        if c.a <= 0.003 || r.w <= 0. || r.h <= 0. {
            return;
        }
        let r = self.moved(r);
        self.out.rect(r, c, radius);
    }

    fn outline(&mut self, r: Rect, radius: f32, c: Rgba) {
        let c = self.colour(c);
        if c.a <= 0.003 || r.w <= 0. || r.h <= 0. {
            return;
        }
        let r = self.moved(r);
        self.out.rounded_outline(r, radius, 1., c);
    }

    fn disc(&mut self, c: P, r: f32, colour: Rgba) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let c = self.pt(c);
        self.out.disc(c, r, colour);
    }

    fn ring(&mut self, c: P, r: f32, width: f32, colour: Rgba, inside: Option<Rgba>) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let inside = inside.map(|i| self.colour(i));
        let c = self.pt(c);
        self.out.ring(c, r, width, colour, inside);
    }

    fn glow(&mut self, c: P, r: f32, colour: Rgba, blur: f32) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 || r <= 0. {
            return;
        }
        let c = self.pt(c);
        self.out.glow(c, r, colour, blur);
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
        let points: Vec<P> = points.iter().map(|&p| self.pt(p)).collect();
        self.out.stroke(&points, width, colour, dash);
    }

    fn clear(&mut self, polygon: &[P], tint: Rgba) {
        if polygon.len() < 3 {
            return;
        }
        let tint = self.colour(tint);
        let points: Vec<P> = polygon.iter().map(|&p| self.pt(p)).collect();
        self.out.clear(&points, tint);
    }

    fn wipe(&mut self, colour: Rgba) {
        let colour = self.colour(colour);
        self.out.wipe(colour);
    }

    fn text_width(&mut self, text: &str, size: f32) -> f32 {
        self.out.text_width(text, size)
    }

    /// Text whose left end sits at `at`, centred on it vertically.
    fn text(&mut self, text: &str, at: P, size: f32, colour: Rgba) {
        let colour = self.colour(colour);
        if colour.a <= 0.003 {
            return;
        }
        let height = size * 1.3;
        let origin = self.pt((at.0, at.1 - height / 2.));
        self.out.text(text, origin, size, height, colour);
    }
}

/// The artwork on the GPUI card.
pub struct Gpui<'a> {
    pub window: &'a mut Window,
    pub cx: &'a mut App,
}

impl Gpui<'_> {
    fn bounds(r: Rect) -> Bounds<Pixels> {
        Bounds { origin: point(px(r.x), px(r.y)), size: size(px(r.w), px(r.h)) }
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
}

fn gpui_point(p: P) -> Point<Pixels> {
    point(px(p.0), px(p.1))
}

impl Backend for Gpui<'_> {
    fn rect(&mut self, r: Rect, colour: Rgba, radius: f32) {
        let mut q = fill(Self::bounds(r), colour);
        if radius > 0. {
            q = q.corner_radii(px(radius));
        }
        self.window.paint_quad(q);
    }

    fn rounded_outline(&mut self, r: Rect, radius: f32, width: f32, colour: Rgba) {
        self.window.paint_quad(quad(
            Self::bounds(r),
            px(radius),
            Rgba { a: 0., ..colour },
            px(width),
            Hsla::from(colour),
            Default::default(),
        ));
    }

    fn disc(&mut self, c: P, r: f32, colour: Rgba) {
        let b = Self::bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        self.window.paint_quad(fill(b, colour).corner_radii(px(r)));
    }

    fn ring(&mut self, c: P, r: f32, width: f32, colour: Rgba, inside: Option<Rgba>) {
        let r = r + width / 2.;
        let b = Self::bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        let bg = inside.unwrap_or(Rgba { a: 0., ..colour });
        self.window.paint_quad(quad(
            b,
            px(r),
            bg,
            px(width),
            Hsla::from(colour),
            Default::default(),
        ));
    }

    fn glow(&mut self, c: P, r: f32, colour: Rgba, blur: f32) {
        let b = Self::bounds(Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. });
        let shadow = BoxShadow {
            color: Hsla::from(colour),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        };
        self.window.paint_shadows(b, px(r).into(), &[shadow]);
    }

    fn stroke(&mut self, points: &[P], width: f32, colour: Rgba, dash: Option<[f32; 2]>) {
        let mut path = PathBuilder::stroke(px(width));
        if let Some([on, off]) = dash {
            path = path.dash_array(&[px(on), px(off)]);
        }
        path.move_to(gpui_point(points[0]));
        for &p in &points[1..] {
            path.line_to(gpui_point(p));
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn text_width(&mut self, text: &str, size: f32) -> f32 {
        let run = Self::run(text, ink(1.));
        let line =
            self.window.text_system().shape_line(text.to_string().into(), px(size), &[run], None);
        f32::from(line.width)
    }

    fn text(&mut self, text: &str, origin: P, size: f32, height: f32, colour: Rgba) {
        let run = Self::run(text, colour);
        let line =
            self.window.text_system().shape_line(text.to_string().into(), px(size), &[run], None);
        let _ = line.paint(gpui_point(origin), px(height), self.window, self.cx);
    }

    fn wipe(&mut self, colour: Rgba) {
        let size = self.window.viewport_size();
        self.window.paint_quad(fill(Bounds { origin: point(px(0.), px(0.)), size }, colour));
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
        assert_eq!(c.sparks.len(), SPARKS);
        assert!(c.ribbons.iter().all(|r| (r.shade as usize) < SHADES.len()));
        assert!(c.sparks.iter().all(|s| (s.shade as usize) < SHADES.len() && s.delay < 0.5));
        // Inner strands sit nearer the camera than the outer ones.
        let depth = |i: usize| c.ribbons[i].depth;
        assert!(depth(RIBBONS / 2) > depth(0) && depth(RIBBONS / 2) > depth(RIBBONS - 1));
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
    fn a_hole_covers_the_window_only_when_round_it() {
        let view = Rect { x: 0., y: 0., w: 100., h: 50. };
        let square = |r: f32| {
            vec![(50. - r, 25. - r), (50. + r, 25. - r), (50. + r, 25. + r), (50. - r, 25. + r)]
        };
        assert!(covers(&square(60.), view));
        assert!(!covers(&square(40.), view));
        assert!(inside(&square(10.), (50., 25.)) && !inside(&square(10.), (0., 0.)));
    }

    #[test]
    fn strokes_are_clipped_to_the_window() {
        let view = Rect { x: 0., y: 0., w: 100., h: 100. };
        // Wholly inside: unchanged.
        let inside = [(10., 10.), (50., 50.), (90., 10.)];
        assert_eq!(clip_rect(&inside, view, 0.), vec![inside.to_vec()]);
        // Across it: cut at its edges.
        let across = clip_rect(&[(-50., 50.), (150., 50.)], view, 0.);
        assert_eq!(across, vec![vec![(0., 50.), (100., 50.)]]);
        // Out, in, out and back in: two pieces.
        let zig = [(-10., 50.), (50., 50.), (50., 200.), (60., 200.), (60., 50.)];
        assert_eq!(clip_rect(&zig, view, 0.).len(), 2);
        // Far away: nothing (a zoomed stroke never reaches the rasteriser).
        assert!(clip_rect(&[(1e6, 1e6), (2e6, 1e6)], view, 10.).is_empty());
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
            edges: None,
        }
    }

    #[test]
    fn the_reactor_is_in_perspective_and_wraps_the_mark() {
        // Nearer is larger; the centre's depth is life size.
        let lens = Lens { centre: (100., 100.), unit: 50. };
        assert_eq!(lens.see([0., 0., 0.]), ((100., 100.), 1.));
        assert!(lens.see([1., 0., 1.]).0.0 > lens.see([1., 0., -1.]).0.0);
        assert!(lit(0.5, 1.) > lit(-0.5, 1.));
        // Rotation keeps lengths.
        let v = rot_y(rot_x([0.3, -0.4, 0.5], 0.7), -1.1);
        assert!((v.iter().map(|c| c * c).sum::<f32>() - 0.5).abs() < 1e-5);

        // Built and idle: parts both behind the mark and in front of it,
        // and few enough orders to draw every frame.
        let art = Art::new(3);
        let idle = frame(Phases::IDLE);
        let (c, r, scale) = art.group(&idle);
        let k = scale / (r * IDLE_MARK / MARK_HEIGHT);
        let reactor = art.reactor(&idle, c, r, k);
        assert!(reactor.alpha > 0.99);
        assert!(reactor.back.len() > 40 && reactor.front.len() > 40);
        assert!(reactor.back.len() + reactor.front.len() < 480);
        // Nothing before it starts to assemble, nothing once the app shows.
        let early = Frame { t: 0.1, ..idle };
        assert!(art.reactor(&early, c, r, k).back.is_empty());
        let end = frame(Phases::at(super::super::timeline::FINALE));
        assert!(art.reactor(&end, c, r, k).front.is_empty());
    }

    #[test]
    fn the_walkers_stand_on_the_ground_and_rise() {
        let mut leans = Vec::new();
        for (walker, at, height, _, _) in WALKERS {
            for step in 0..24 {
                let figure = walker.stand(step as f32 * 0.3);
                // Exactly its own height, feet on the ground, facing right.
                let top = figure.head.0.1 - figure.head.1;
                assert!((top + 1.).abs() < 1e-4, "{top}");
                let lowest =
                    figure.limbs.iter().map(|l| l.from.1.max(l.to.1)).fold(f32::MIN, f32::max);
                assert!(lowest.abs() < 1e-4, "{lowest}");
                assert!(figure.limbs.iter().all(|l| l.thick.0 > 0. && l.thick.1 > 0.));
                assert!(figure.hand.0.is_finite() && figure.head.0.0 > -0.2);
            }
            assert!((0. ..MARK_AT).contains(&at) && height < 1.);
            leans.push((walker.lean, height));
        }
        // Each stands straighter and taller than the one before.
        assert!(leans.windows(2).all(|w| w[1].0 < w[0].0 && w[1].1 > w[0].1));
        // The mark stands on the same line, inside the card.
        let art = Art::new(3);
        let idle = frame(Phases::IDLE);
        let ground = art.ground(&idle);
        assert!(ground > idle.card.y + idle.card.h / 2. && ground < idle.card.y + idle.card.h);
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
