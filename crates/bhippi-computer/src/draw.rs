//! Drawing on the screen to explain things: arrows, boxes, circles,
//! highlights, short text labels and small panels with a title and a few
//! lines, which the agent places over what it is talking about. This file
//! is the pure part: reading the marks from the tool's JSON, laying them
//! out (panels and labels are kept on the screen and wrapped) and painting
//! the shapes into pixels. The overlay ([`crate::Controller::draw`]) shows
//! the result in a click-through window and adds the words with the
//! system's text renderer; nothing here sends input.
//!
//! The look: black or white, to suit the screen. Before drawing, the caller
//! gives a small picture of the screen ([`Backdrop`]); every mark reads what
//! is behind it and uses white ink on dark places and near-black ink on
//! light ones, with a faint edge of the other colour for mixed backgrounds.
//! Cards take the opposite tone of what they cover. Lines, boxes and circles
//! are drawn like a steady hand with a marker would: a slight bow and waver
//! (fixed per mark, so nothing flickers), box sides that overshoot their
//! corners a little, a circle whose end overlaps its start. Words stay in
//! the clean system font inside tidy cards. Sizes follow the monitor's scale.

use serde_json::Value;

/// Most marks in one drawing.
pub const MAX_MARKS: usize = 24;
/// How long a drawing stays when the agent does not say (seconds), and the
/// longest it may ask for.
pub const DEFAULT_SECONDS: u64 = 15;
pub const MAX_SECONDS: u64 = 60;
const LABEL_MAX: usize = 80;
const TITLE_MAX: usize = 60;
const BODY_MAX: usize = 400;

/// The two inks and the two cards (RGB).
pub const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
pub const INK: [u8; 3] = [0x11, 0x11, 0x14];
const LIGHT_CARD: [u8; 3] = [0xF7, 0xF7, 0xF8];
const LIGHT_HAIRLINE: [u8; 3] = [0xD4, 0xD4, 0xD8];
const LIGHT_BODY: [u8; 3] = [0x3F, 0x3F, 0x46];
const DARK_CARD: [u8; 3] = [0x16, 0x16, 0x18];
const DARK_HAIRLINE: [u8; 3] = [0x3C, 0x3C, 0x41];
const DARK_BODY: [u8; 3] = [0xC9, 0xC9, 0xCE];

/// What is behind something on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Dark,
    Light,
}

impl Tone {
    /// From a brightness (0 black, 1 white).
    pub fn of(brightness: f32) -> Self {
        if brightness > 0.55 { Self::Light } else { Self::Dark }
    }
    /// The ink that shows on it.
    pub fn ink(self) -> [u8; 3] {
        match self {
            Self::Dark => WHITE,
            Self::Light => INK,
        }
    }
    /// The faint edge under the ink (the other colour).
    pub fn edge(self) -> [u8; 3] {
        match self {
            Self::Dark => [0, 0, 0],
            Self::Light => WHITE,
        }
    }
    /// The card that shows on this ground and its hairline: light on dark
    /// places, dark on light ones.
    pub fn card(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Dark => (LIGHT_CARD, LIGHT_HAIRLINE),
            Self::Light => (DARK_CARD, DARK_HAIRLINE),
        }
    }
    /// The title's and the body's colours on that card.
    pub fn words(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Dark => (INK, LIGHT_BODY),
            Self::Light => (WHITE, DARK_BODY),
        }
    }
}

/// A small grey picture of the screen, to read what is behind a mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backdrop {
    w: u32,
    h: u32,
    luma: Vec<u8>,
}

impl Backdrop {
    /// From RGBA pixels of the whole screen at any (small) size.
    pub fn from_rgba(rgba: &[u8], size: (u32, u32)) -> Self {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let mut luma: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19) >> 8) as u8
            })
            .collect();
        luma.resize((w * h) as usize, 0);
        Self { w, h, luma }
    }

    /// One brightness everywhere (0 to 255).
    pub fn flat(value: u8) -> Self {
        Self { w: 1, h: 1, luma: vec![value] }
    }

    /// The mean brightness (0 to 1) behind `area` of a `screen`.
    pub fn brightness(&self, area: Area, screen: (i32, i32)) -> f32 {
        let (sw, sh) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
        let cell = |v: i32, of: f32, n: u32| {
            ((v as f32 / of * n as f32).floor() as i64).clamp(0, i64::from(n) - 1) as u32
        };
        let (x0, x1) = (cell(area.x, sw, self.w), cell(area.right() - 1, sw, self.w));
        let (y0, y1) = (cell(area.y, sh, self.h), cell(area.bottom() - 1, sh, self.h));
        let (mut sum, mut n) = (0u64, 0u64);
        for y in y0..=y1.max(y0) {
            for x in x0..=x1.max(x0) {
                sum += u64::from(self.luma[(y * self.w + x) as usize]);
                n += 1;
            }
        }
        sum as f32 / n.max(1) as f32 / 255.
    }

    fn tone(&self, area: Area, screen: (i32, i32)) -> Tone {
        Tone::of(self.brightness(area, screen))
    }
}

/// A rectangle of pixels (left, top, width, height).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    fn right(self) -> i32 {
        self.x + self.w
    }
    fn bottom(self) -> i32 {
        self.y + self.h
    }
    fn touches(self, other: Self, gap: i32) -> bool {
        self.x < other.right() + gap
            && other.x < self.right() + gap
            && self.y < other.bottom() + gap
            && other.y < self.bottom() + gap
    }
    fn holds(self, p: (i32, i32)) -> bool {
        (self.x..self.right()).contains(&p.0) && (self.y..self.bottom()).contains(&p.1)
    }
    /// The area round two points.
    fn round(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs().max(1),
            h: (a.1 - b.1).abs().max(1),
        }
    }
}

/// One thing drawn, in screen pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Arrow { from: (i32, i32), to: (i32, i32) },
    Box(Area),
    Circle(Area),
    Highlight(Area),
    Label { at: (i32, i32), text: String },
    Panel { at: (i32, i32), title: String, text: String },
}

fn clip(text: &str, max: usize) -> String {
    let flat: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        format!("{}…", flat.chars().take(max).collect::<String>())
    }
}

/// Reads the tool's `marks` (points and regions in screenshot pixels) into
/// screen marks. `to_screen` maps a screenshot point, or says it is outside.
/// The error is a message for the agent; nothing is drawn on an error.
pub fn parse(
    marks: &Value,
    to_screen: &dyn Fn(f64, f64) -> Option<(i32, i32)>,
) -> Result<Vec<Mark>, String> {
    let list =
        marks.as_array().filter(|l| !l.is_empty()).ok_or("`marks` needs at least one mark.")?;
    if list.len() > MAX_MARKS {
        return Err(format!("At most {MAX_MARKS} marks per drawing."));
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, mark) in list.iter().enumerate() {
        let n = i + 1;
        let kind = mark.get("kind").and_then(Value::as_str).unwrap_or_default();
        let point = |kx: &str, ky: &str| -> Result<(i32, i32), String> {
            let (x, y) =
                (mark.get(kx).and_then(Value::as_f64), mark.get(ky).and_then(Value::as_f64));
            let (Some(x), Some(y)) = (x, y) else {
                return Err(format!("Mark {n} ({kind}) needs `{kx}` and `{ky}`."));
            };
            to_screen(x, y)
                .ok_or_else(|| format!("Mark {n}: ({x}, {y}) is outside the latest screenshot."))
        };
        let region = || -> Result<Area, String> {
            let r: Vec<f64> = mark
                .get("region")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            let [x0, y0, x1, y1] = <[f64; 4]>::try_from(r)
                .map_err(|_| format!("Mark {n} ({kind}) needs `region`: [x0, y0, x1, y1]."))?;
            if x1 <= x0 || y1 <= y0 {
                return Err(format!("Mark {n}: the region is empty."));
            }
            let outside = || format!("Mark {n}: the region is outside the latest screenshot.");
            let (l, t) = to_screen(x0, y0).ok_or_else(outside)?;
            // The far corner is the last pixel inside the region.
            let (r, b) = to_screen(x1 - 1., y1 - 1.).ok_or_else(outside)?;
            Ok(Area { x: l, y: t, w: (r - l).max(1), h: (b - t).max(1) })
        };
        let words = |key: &str, max: usize| {
            clip(mark.get(key).and_then(Value::as_str).unwrap_or_default(), max)
        };
        out.push(match kind {
            "arrow" => Mark::Arrow { from: point("x", "y")?, to: point("to_x", "to_y")? },
            "box" => Mark::Box(region()?),
            "circle" => Mark::Circle(region()?),
            "highlight" => Mark::Highlight(region()?),
            "label" => {
                let text = words("text", LABEL_MAX);
                if text.is_empty() {
                    return Err(format!("Mark {n} (label) needs `text`."));
                }
                Mark::Label { at: point("x", "y")?, text }
            }
            "panel" => {
                let (title, text) = (words("title", TITLE_MAX), words("text", BODY_MAX));
                if title.is_empty() && text.is_empty() {
                    return Err(format!("Mark {n} (panel) needs `title` or `text`."));
                }
                Mark::Panel { at: point("x", "y")?, title, text }
            }
            other => {
                return Err(format!(
                    "Mark {n}: unknown kind \"{other}\". Use arrow, box, circle, highlight, \
                     label or panel."
                ));
            }
        });
    }
    Ok(out)
}

/// Which words a run of text is, for the font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// A panel's title: semibold.
    Title,
    /// A panel's lines: regular, wrapped.
    Body,
    /// A label: semibold, one line.
    Label,
}

impl Style {
    /// Font height in pixels at 100 % scale.
    pub fn size(self) -> f32 {
        match self {
            Self::Title => 13.5,
            Self::Body | Self::Label => 12.5,
        }
    }
    pub fn semibold(self) -> bool {
        !matches!(self, Self::Body)
    }
    pub fn wraps(self) -> bool {
        matches!(self, Self::Body)
    }
}

/// Words to draw inside a card, where the card is opaque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    pub area: Area,
    pub text: String,
    pub style: Style,
    /// The words' colour (RGB): dark on a light card, light on a dark one.
    pub colour: [u8; 3],
}

/// A painted shape, in screen pixels (floats: centres of strokes).
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// One pen stroke through the points, with round ends.
    Stroke { points: Vec<(f32, f32)>, width: f32, colour: [u8; 3], alpha: f32 },
    /// A rounded rectangle, filled and/or outlined.
    Round {
        area: Area,
        radius: f32,
        fill: Option<([u8; 3], f32)>,
        stroke: Option<([u8; 3], f32, f32)>,
    },
    /// A soft shadow under a rounded rectangle.
    Shadow { area: Area, radius: f32, blur: f32, alpha: f32 },
}

/// A drawing laid out for one screen: shapes first, then the words.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub texts: Vec<TextRun>,
}

/// A fixed stream of numbers from 0 to 1 for a seed: the same mark always
/// wavers the same way.
fn stream(seed: u32) -> impl FnMut() -> f32 {
    let mut s = seed % 233_280;
    move || {
        s = (s * 9301 + 49_297) % 233_280;
        s as f32 / 233_280.
    }
}

fn seed(a: (f32, f32), b: (f32, f32)) -> u32 {
    let n = |v: f32| (v.round() as i32).unsigned_abs();
    n(a.0).wrapping_mul(31)
        ^ n(a.1).wrapping_mul(131)
        ^ n(b.0).wrapping_mul(521)
        ^ n(b.1).wrapping_mul(1031)
}

/// A line from `a` to `b` as a steady hand draws it: a slight bow and a low
/// waver, running `over` past both ends. Never further than `6 × scale`
/// from the straight line.
pub fn hand_line(a: (f32, f32), b: (f32, f32), over: f32, scale: f32) -> Vec<(f32, f32)> {
    let mut next = stream(seed(a, b));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.);
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let whole = len + 2. * over;
    let bow = (next() - 0.5) * (9. * scale).min(len * 0.035);
    let (p1, p2) = (next() * std::f32::consts::TAU, next() * std::f32::consts::TAU);
    let steps = ((whole / (10. * scale)).round() as usize).max(4);
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let off = bow * (std::f32::consts::PI * t).sin()
                + 0.8 * scale * (p1 + t * whole / (60. * scale)).sin()
                + 0.4 * scale * (p2 + t * whole / (24. * scale)).sin();
            let along = whole * t - over;
            (a.0 + ux * along + nx * off, a.1 + uy * along + ny * off)
        })
        .collect()
}

/// A circle inside `area` as a hand draws it: one loop whose end runs a
/// little past its start, slightly outside it.
pub fn hand_loop(area: Area) -> Vec<(f32, f32)> {
    let (rx, ry) = ((area.w as f32 / 2.).max(1.), (area.h as f32 / 2.).max(1.));
    let (cx, cy) = (area.x as f32 + rx, area.y as f32 + ry);
    let mut next = stream(seed((cx, cy), (rx, ry)));
    let (phase, start) = (next() * std::f32::consts::TAU, -2.3 + next() * 0.4);
    let steps = (((rx + ry) * 0.5) as usize).clamp(48, 160);
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start + t * (std::f32::consts::TAU + 0.42);
            let f = 1. + 0.02 * (phase + a * 1.5).sin() + t * 0.06;
            (cx + a.cos() * rx * f, cy + a.sin() * ry * f)
        })
        .collect()
}

/// Where a card of `size` goes for an anchor point: beside it (right and
/// below first, then the other sides), fully on the screen, never over the
/// point, and clear of the cards already placed when a side allows it.
fn card_origin(
    at: (i32, i32),
    size: (i32, i32),
    screen: (i32, i32),
    gap: i32,
    taken: &[Area],
) -> (i32, i32) {
    let (w, h) = size;
    let fits = |x: i32, y: i32| x >= 0 && y >= 0 && x + w <= screen.0 && y + h <= screen.1;
    let sides = [
        (at.0 + gap, at.1 + gap),
        (at.0 + gap, at.1 - gap - h),
        (at.0 - gap - w, at.1 + gap),
        (at.0 - gap - w, at.1 - gap - h),
    ];
    let free = |x: i32, y: i32| !taken.iter().any(|t| t.touches(Area { x, y, w, h }, gap / 2));
    if let Some(&(x, y)) = sides.iter().find(|(x, y)| fits(*x, *y) && free(*x, *y)) {
        return (x, y);
    }
    let x = if at.0 + gap + w <= screen.0 { at.0 + gap } else { at.0 - gap - w };
    let y = if at.1 + gap + h <= screen.1 { at.1 + gap } else { at.1 - gap - h };
    (x.clamp(0, (screen.0 - w).max(0)), y.clamp(0, (screen.1 - h).max(0)))
}

/// The strokes of a drawing while it is laid out: every faint edge goes
/// under every ink stroke.
struct Pen {
    scale: f32,
    width: f32,
    edges: Vec<Shape>,
    inks: Vec<Shape>,
}

impl Pen {
    fn stroke(&mut self, points: Vec<(f32, f32)>, tone: Tone, width: f32) {
        self.edges.push(Shape::Stroke {
            points: points.clone(),
            width: width + (3. * self.scale).max(2.),
            colour: tone.edge(),
            alpha: 0.28,
        });
        self.inks.push(Shape::Stroke { points, width, colour: tone.ink(), alpha: 1. });
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), over: f32, tone: Tone, width: f32) {
        self.stroke(hand_line(a, b, over * self.scale, self.scale), tone, width);
    }

    /// A shaft and two short strokes back from the tip.
    fn arrow(&mut self, a: (f32, f32), b: (f32, f32), tone: Tone) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1.);
        self.line(a, b, 0., tone, self.width);
        let head = (14. * self.scale).min(len * 0.6);
        let angle = dy.atan2(dx);
        for turn in [0.48f32, -0.48] {
            let back = (b.0 - (angle + turn).cos() * head, b.1 - (angle + turn).sin() * head);
            self.line(b, back, 0., tone, self.width);
        }
    }

    /// Four sides, each running `over` past its corners.
    fn sides(&mut self, area: Area, over: f32, tone: Tone, width: f32) {
        let (l, t, r, b) =
            (area.x as f32, area.y as f32, area.right() as f32, area.bottom() as f32);
        for (a, b) in [((l, t), (r, t)), ((r, t), (r, b)), ((r, b), (l, b)), ((l, b), (l, t))] {
            self.line(a, b, over, tone, width);
        }
    }
}

/// Lays the marks out for a `screen`-sized canvas at `scale` (1.0 is
/// 100 %), choosing black or white for each from the `backdrop`. `measure`
/// gives the size of words in a style when wrapped to a width (the overlay
/// asks the system; tests use a fixed-width fake).
pub fn layout(
    marks: &[Mark],
    screen: (u32, u32),
    scale: f32,
    backdrop: &Backdrop,
    measure: &dyn Fn(&str, Style, i32) -> (i32, i32),
) -> Scene {
    let px = |v: f32| (v * scale).round();
    let screen = (screen.0 as i32, screen.1 as i32);
    let width = (2.6 * scale).max(2.);
    let mut pen = Pen { scale, width, edges: Vec::new(), inks: Vec::new() };
    let mut washes: Vec<Shape> = Vec::new();
    let mut cards: Vec<Shape> = Vec::new();
    let mut texts: Vec<TextRun> = Vec::new();
    let mut taken: Vec<Area> = Vec::new();
    let f = |p: (i32, i32)| (p.0 as f32, p.1 as f32);
    for mark in marks {
        match mark {
            Mark::Arrow { from, to } => {
                pen.arrow(f(*from), f(*to), backdrop.tone(Area::round(*from, *to), screen));
            }
            Mark::Box(area) => pen.sides(*area, 3.5, backdrop.tone(*area, screen), width),
            Mark::Highlight(area) => {
                let tone = backdrop.tone(*area, screen);
                washes.push(Shape::Round {
                    area: *area,
                    radius: px(5.),
                    fill: Some((tone.ink(), 0.14)),
                    stroke: None,
                });
                pen.sides(*area, 2., tone, (2. * scale).max(1.5));
            }
            Mark::Circle(area) => pen.stroke(hand_loop(*area), backdrop.tone(*area, screen), width),
            Mark::Label { at, text } => {
                let (pad_x, h) = (px(11.) as i32, px(26.) as i32);
                let max_w = (px(360.) as i32).min(screen.0 - 2 * pad_x).max(40);
                let (tw, th) = measure(text, Style::Label, max_w);
                let size = (tw.min(max_w) + 2 * pad_x, h.max(th + px(8.) as i32));
                let (x, y) = card_origin(*at, size, screen, px(18.) as i32, &taken);
                let area = Area { x, y, w: size.0, h: size.1 };
                taken.push(area);
                // A short stroke from the card to the point it names.
                let (lo, hi) = (x + size.1 / 2, (area.right() - size.1 / 2).max(x + size.1 / 2));
                let near = (at.0.clamp(lo, hi), if y >= at.1 { y } else { area.bottom() });
                if !area.holds(*at) {
                    let tone = backdrop.tone(Area::round(*at, near), screen);
                    pen.line(f(near), f(*at), 0., tone, width);
                }
                let ground = backdrop.tone(area, screen);
                card(&mut cards, area, size.1 as f32 / 2., scale, ground);
                texts.push(TextRun {
                    area: Area { x: x + pad_x, y, w: size.0 - 2 * pad_x, h: size.1 },
                    text: text.clone(),
                    style: Style::Label,
                    colour: ground.words().0,
                });
            }
            Mark::Panel { at, title, text } => {
                let pad = px(13.) as i32;
                let gap = if title.is_empty() || text.is_empty() { 0 } else { px(5.) as i32 };
                let inner = (px(280.) as i32).min(screen.0 - 2 * pad).max(60);
                let (tw, th) =
                    if title.is_empty() { (0, 0) } else { measure(title, Style::Title, inner) };
                let (bw, bh) =
                    if text.is_empty() { (0, 0) } else { measure(text, Style::Body, inner) };
                let w = tw.max(bw).clamp(px(120.) as i32, inner);
                let size = (w + 2 * pad, (th + gap + bh + 2 * pad).min(screen.1));
                let (x, y) = card_origin(*at, size, screen, px(34.) as i32, &taken);
                let area = Area { x, y, w: size.0, h: size.1 };
                taken.push(area);
                // An arrow from the card's nearest corner to the point.
                let corner = (
                    if x >= at.0 { x + pad } else { area.right() - pad },
                    if y >= at.1 { y } else { area.bottom() },
                );
                if !area.holds(*at) {
                    pen.arrow(f(corner), f(*at), backdrop.tone(Area::round(*at, corner), screen));
                }
                let ground = backdrop.tone(area, screen);
                card(&mut cards, area, px(10.), scale, ground);
                let (title_colour, body_colour) = ground.words();
                if !title.is_empty() {
                    texts.push(TextRun {
                        area: Area { x: x + pad, y: y + pad, w, h: th },
                        text: title.clone(),
                        style: Style::Title,
                        colour: title_colour,
                    });
                }
                if !text.is_empty() {
                    texts.push(TextRun {
                        area: Area { x: x + pad, y: y + pad + th + gap, w, h: bh },
                        text: text.clone(),
                        style: Style::Body,
                        colour: body_colour,
                    });
                }
            }
        }
    }
    let mut shapes = washes;
    shapes.extend(pen.edges);
    shapes.extend(pen.inks);
    shapes.extend(cards);
    Scene { shapes, texts }
}

/// A card with a hairline border and a soft shadow, for the ground it is on.
fn card(cards: &mut Vec<Shape>, area: Area, radius: f32, scale: f32, ground: Tone) {
    let (fill, hairline) = ground.card();
    cards.push(Shape::Shadow { area, radius, blur: 9. * scale, alpha: 0.10 });
    cards.push(Shape::Round {
        area,
        radius,
        fill: Some((fill, 1.)),
        stroke: Some((hairline, 1., scale.round().max(1.))),
    });
}

/// Signed distance from a point to a rounded rectangle's edge (negative inside).
fn round_distance(p: (f32, f32), area: Area, radius: f32) -> f32 {
    let (hw, hh) = (area.w as f32 / 2., area.h as f32 / 2.);
    let r = radius.min(hw).min(hh);
    let (cx, cy) = (area.x as f32 + hw, area.y as f32 + hh);
    let (qx, qy) = ((p.0 - cx).abs() - (hw - r), (p.1 - cy).abs() - (hh - r));
    let outside = (qx.max(0.).powi(2) + qy.max(0.).powi(2)).sqrt();
    outside + qx.max(qy).min(0.) - r
}

/// Blends a colour at `alpha` over a premultiplied BGRA pixel.
pub(crate) fn over(px: &mut [u8], colour: [u8; 3], alpha: f32) {
    if alpha <= 0. {
        return;
    }
    let a = alpha.min(1.);
    let src = [f32::from(colour[2]) * a, f32::from(colour[1]) * a, f32::from(colour[0]) * a];
    for (i, s) in src.iter().enumerate() {
        px[i] = (s + f32::from(px[i]) * (1. - a)).round().min(255.) as u8;
    }
    px[3] = (255. * a + f32::from(px[3]) * (1. - a)).round().min(255.) as u8;
}

/// Paints the scene's shapes into `size` premultiplied BGRA pixels
/// (transparent where nothing is drawn). The words are added by the caller.
pub fn paint(scene: &Scene, size: (u32, u32)) -> Vec<u8> {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let clip = |b: (f32, f32, f32, f32)| {
        (
            (b.0.floor() as i32).clamp(0, w),
            (b.1.floor() as i32).clamp(0, h),
            (b.2.ceil() as i32).clamp(0, w),
            (b.3.ceil() as i32).clamp(0, h),
        )
    };
    for shape in &scene.shapes {
        let mut each = |bounds: (f32, f32, f32, f32),
                        cover: &dyn Fn((f32, f32)) -> ([u8; 3], f32)| {
            let (x0, y0, x1, y1) = clip(bounds);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (colour, alpha) = cover((x as f32 + 0.5, y as f32 + 0.5));
                    if alpha > 0. {
                        let i = ((y * w + x) * 4) as usize;
                        over(&mut pixels[i..i + 4], colour, alpha);
                    }
                }
            }
        };
        match shape {
            Shape::Stroke { points, width, colour, alpha } => {
                // The whole stroke's cover first (the most of any piece), so
                // joints are no heavier than the rest of the line.
                let m = width / 2. + 1.;
                let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in points {
                    bounds = (
                        bounds.0.min(p.0 - m),
                        bounds.1.min(p.1 - m),
                        bounds.2.max(p.0 + m),
                        bounds.3.max(p.1 + m),
                    );
                }
                let (x0, y0, x1, y1) = clip(bounds);
                let (bw, bh) = ((x1 - x0).max(0), (y1 - y0).max(0));
                if points.len() < 2 || bw == 0 || bh == 0 {
                    continue;
                }
                let mut mask = vec![0u8; (bw * bh) as usize];
                for pair in points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let (sx0, sy0, sx1, sy1) = clip((
                        a.0.min(b.0) - m,
                        a.1.min(b.1) - m,
                        a.0.max(b.0) + m,
                        a.1.max(b.1) + m,
                    ));
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let len2 = (dx * dx + dy * dy).max(1e-6);
                    for y in sy0..sy1 {
                        for x in sx0..sx1 {
                            let p = (x as f32 + 0.5, y as f32 + 0.5);
                            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0., 1.);
                            let d = (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t);
                            let cover = ((width / 2. + 0.5 - d).clamp(0., 1.) * 255.) as u8;
                            let i = ((y - y0) * bw + (x - x0)) as usize;
                            mask[i] = mask[i].max(cover);
                        }
                    }
                }
                for (i, cover) in mask.iter().enumerate().filter(|(_, c)| **c > 0) {
                    let (x, y) = (x0 + i as i32 % bw, y0 + i as i32 / bw);
                    let at = ((y * w + x) * 4) as usize;
                    over(&mut pixels[at..at + 4], *colour, f32::from(*cover) / 255. * alpha);
                }
            }
            Shape::Round { area, radius, fill, stroke } => {
                let (area, radius) = (*area, *radius);
                let m = stroke.map_or(1., |s| s.2 / 2. + 1.);
                let bounds = (
                    area.x as f32 - m,
                    area.y as f32 - m,
                    area.right() as f32 + m,
                    area.bottom() as f32 + m,
                );
                if let Some((colour, alpha)) = *fill {
                    each(bounds, &|p| {
                        (colour, (0.5 - round_distance(p, area, radius)).clamp(0., 1.) * alpha)
                    });
                }
                if let Some((colour, alpha, width)) = *stroke {
                    each(bounds, &|p| {
                        let d = round_distance(p, area, radius).abs();
                        (colour, (width / 2. + 0.5 - d).clamp(0., 1.) * alpha)
                    });
                }
            }
            Shape::Shadow { area, radius, blur, alpha } => {
                let (area, radius, blur, alpha) = (*area, *radius, blur.max(1.), *alpha);
                // It falls a little below the card.
                let drop = blur * 0.45;
                let bounds = (
                    area.x as f32 - blur,
                    area.y as f32 - blur + drop,
                    area.right() as f32 + blur,
                    area.bottom() as f32 + blur + drop,
                );
                each(bounds, &|p| {
                    let d = round_distance((p.0, p.1 - drop), area, radius);
                    ([0, 0, 0], (0.5 - d / (2. * blur)).clamp(0., 1.) * alpha)
                });
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Screenshot pixels are screen pixels in these tests (a 1000×800 screen).
    fn same(x: f64, y: f64) -> Option<(i32, i32)> {
        ((0. ..1000.).contains(&x) && (0. ..800.).contains(&y)).then_some((x as i32, y as i32))
    }

    /// Words 7 px wide and 16 px high, wrapped to the width.
    fn fake(text: &str, style: Style, max: i32) -> (i32, i32) {
        let w = text.chars().count() as i32 * 7;
        if style.wraps() && w > max {
            (max, 16 * (w + max - 1).div_euclid(max))
        } else {
            (w.min(max), 16)
        }
    }

    fn at(pixels: &[u8], x: i32, y: i32) -> [u8; 4] {
        let i = ((y * 1000 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn marks_are_read_from_the_tools_json() {
        let marks = parse(
            &json!([
                { "kind": "arrow", "x": 10, "y": 20, "to_x": 200, "to_y": 220 },
                { "kind": "box", "region": [100, 100, 300, 200] },
                { "kind": "circle", "region": [0, 0, 50, 50] },
                { "kind": "highlight", "region": [400, 10, 500.5, 40] },
                { "kind": "label", "x": 5, "y": 5, "text": " Click\nhere " },
                { "kind": "panel", "x": 600, "y": 300, "title": "Layers", "text": "Each row is one layer." },
            ]),
            &same,
        )
        .unwrap();
        assert_eq!(marks.len(), 6);
        assert_eq!(marks[0], Mark::Arrow { from: (10, 20), to: (200, 220) });
        assert_eq!(marks[1], Mark::Box(Area { x: 100, y: 100, w: 199, h: 99 }));
        assert_eq!(marks[4], Mark::Label { at: (5, 5), text: "Click here".into() });
        // Long words are cut, never dropped.
        let long =
            parse(&json!([{ "kind": "label", "x": 1, "y": 1, "text": "x".repeat(500) }]), &same);
        let Mark::Label { text, .. } = &long.unwrap()[0] else { panic!() };
        assert_eq!(text.chars().count(), LABEL_MAX + 1);
    }

    #[test]
    fn bad_marks_draw_nothing_and_say_why() {
        let bad = |marks: Value| parse(&marks, &same).unwrap_err();
        assert!(bad(json!([])).contains("at least one"));
        assert!(bad(json!("arrow")).contains("at least one"));
        assert!(bad(json!([{ "kind": "squiggle" }])).contains("unknown kind"));
        assert!(bad(json!([{ "kind": "arrow", "x": 1, "y": 1 }])).contains("to_x"));
        assert!(bad(json!([{ "kind": "box", "region": [1, 2, 3] }])).contains("region"));
        assert!(bad(json!([{ "kind": "box", "region": [5, 5, 5, 9] }])).contains("empty"));
        assert!(bad(json!([{ "kind": "label", "x": 1, "y": 1 }])).contains("text"));
        assert!(bad(json!([{ "kind": "panel", "x": 1, "y": 1 }])).contains("title"));
        // A good mark before an off-screen one: still nothing.
        let err = bad(json!([
            { "kind": "label", "x": 1, "y": 1, "text": "ok" },
            { "kind": "label", "x": 5000, "y": 1, "text": "far" },
        ]));
        assert!(err.contains("Mark 2") && err.contains("outside"), "{err}");
        let many: Vec<Value> =
            (0..25).map(|_| json!({ "kind": "label", "x": 1, "y": 1, "text": "a" })).collect();
        assert!(bad(json!(many)).contains("At most 24"));
    }

    fn cards(scene: &Scene) -> Vec<Area> {
        scene
            .shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Round { area, fill: Some((_, a)), .. } if *a == 1. => Some(*area),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn cards_stay_on_the_screen_and_their_words_inside_them() {
        let screen = (1000, 800);
        let dark = Backdrop::flat(20);
        for anchor in [(10, 10), (990, 10), (990, 790), (10, 790), (500, 400)] {
            let marks = [
                Mark::Panel {
                    at: anchor,
                    title: "What this is".into(),
                    text: "The toolbar holds the tools you use most. ".repeat(4),
                },
                Mark::Label { at: anchor, text: "Start here".into() },
            ];
            let scene = layout(&marks, screen, 1., &dark, &fake);
            let cards = cards(&scene);
            assert_eq!(cards.len(), 2, "{anchor:?}");
            for card in &cards {
                assert!(card.x >= 0 && card.y >= 0, "{anchor:?} {card:?}");
                assert!(card.right() <= 1000 && card.bottom() <= 800, "{anchor:?} {card:?}");
                // The card never covers the point it explains.
                assert!(!card.holds(anchor), "{anchor:?} {card:?}");
            }
            assert_eq!(scene.texts.len(), 3);
            for run in &scene.texts {
                let holder = cards.iter().any(|c| {
                    run.area.x >= c.x
                        && run.area.y >= c.y
                        && run.area.right() <= c.right()
                        && run.area.bottom() <= c.bottom()
                });
                assert!(holder, "{anchor:?} {run:?}");
            }
            // The long body wrapped to the panel's width, under the title.
            let body = scene.texts.iter().find(|t| t.style == Style::Body).unwrap();
            let title = scene.texts.iter().find(|t| t.style == Style::Title).unwrap();
            assert!(body.area.w <= 280 && body.area.h > 16, "{body:?}");
            assert!(body.area.y >= title.area.bottom());
        }
        // With room round the point, cards for it do not sit on each other.
        let marks = [
            Mark::Panel { at: (500, 400), title: "One".into(), text: "First".into() },
            Mark::Label { at: (500, 400), text: "Second".into() },
            Mark::Label { at: (500, 400), text: "Third".into() },
        ];
        let placed = cards(&layout(&marks, screen, 1., &dark, &fake));
        assert_eq!(placed.len(), 3);
        for (i, a) in placed.iter().enumerate() {
            for b in &placed[i + 1..] {
                assert!(!a.touches(*b, 0), "{a:?} {b:?}");
            }
        }
        // Twice the scale, twice the padding and width.
        let label = [Mark::Label { at: (100, 100), text: "Hi".into() }];
        let one = layout(&label, screen, 1., &dark, &fake);
        let two = layout(&label, screen, 2., &dark, &fake);
        assert_eq!(two.texts[0].area.h, one.texts[0].area.h * 2);
    }

    fn inks(scene: &Scene) -> Vec<[u8; 3]> {
        scene
            .shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Stroke { colour, alpha, .. } if *alpha == 1. => Some(*colour),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ink_is_white_on_dark_screens_and_black_on_light_ones() {
        let marks = [
            Mark::Arrow { from: (100, 100), to: (300, 100) },
            Mark::Box(Area { x: 400, y: 100, w: 200, h: 100 }),
            Mark::Circle(Area { x: 400, y: 300, w: 200, h: 100 }),
            Mark::Highlight(Area { x: 100, y: 300, w: 200, h: 100 }),
            Mark::Panel { at: (700, 500), title: "Title".into(), text: "Body".into() },
        ];
        let on = |value: u8| layout(&marks, (1000, 800), 1., &Backdrop::flat(value), &fake);
        let (dark, light) = (on(18), on(245));
        assert!(!inks(&dark).is_empty() && inks(&dark).iter().all(|c| *c == WHITE));
        assert!(inks(&light).iter().all(|c| *c == INK));
        // Cards are the other way round, and their words suit the card.
        let fill = |scene: &Scene| {
            scene.shapes.iter().find_map(|s| match s {
                Shape::Round { fill: Some((c, a)), .. } if *a == 1. => Some(*c),
                _ => None,
            })
        };
        assert_eq!(fill(&dark), Some(LIGHT_CARD));
        assert_eq!(fill(&light), Some(DARK_CARD));
        assert_eq!(dark.texts[0].colour, INK);
        assert_eq!(light.texts[0].colour, WHITE);
        assert_ne!(light.texts[1].colour, light.texts[0].colour, "the body is quieter");
        // No colour anywhere: every shape is a grey.
        for scene in [&dark, &light] {
            for shape in &scene.shapes {
                let c = match shape {
                    Shape::Stroke { colour, .. } => *colour,
                    Shape::Round { fill: Some((c, _)), .. } => *c,
                    _ => continue,
                };
                assert!(c[0].abs_diff(c[1]) <= 3 && c[1].abs_diff(c[2]) <= 5, "{c:?}");
            }
        }
        // A screen dark on the left and light on the right: each mark suits its side.
        let mut rgba = Vec::new();
        for _ in 0..4 {
            for x in 0..8 {
                rgba.extend(if x < 4 { [10, 10, 10, 255] } else { [250, 250, 250, 255] });
            }
        }
        let split = Backdrop::from_rgba(&rgba, (8, 4));
        assert!(split.brightness(Area { x: 0, y: 0, w: 400, h: 800 }, (1000, 800)) < 0.1);
        assert!(split.brightness(Area { x: 600, y: 0, w: 400, h: 800 }, (1000, 800)) > 0.9);
        let two = [
            Mark::Circle(Area { x: 100, y: 100, w: 100, h: 100 }),
            Mark::Circle(Area { x: 800, y: 100, w: 100, h: 100 }),
        ];
        assert_eq!(inks(&layout(&two, (1000, 800), 1., &split, &fake)), [WHITE, INK]);
    }

    #[test]
    fn lines_are_drawn_like_a_steady_hand_and_never_change() {
        for scale in [1., 2.] {
            let (a, b) = ((100., 100.), (500., 260.));
            let line = hand_line(a, b, 0., scale);
            assert_eq!(line, hand_line(a, b, 0., scale), "the same every time: no flicker");
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            let off = |p: &(f32, f32)| ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len;
            let most = line.iter().map(off).fold(0f32, f32::max);
            assert!(most > 0.3 * scale, "not ruler-straight: {most}");
            assert!(most <= 6. * scale, "but steady: {most}");
            let (first, last) = (line[0], line[line.len() - 1]);
            assert!((first.0 - a.0).hypot(first.1 - a.1) <= 1.3 * scale);
            assert!((last.0 - b.0).hypot(last.1 - b.1) <= 1.3 * scale);
            // A box side runs a little past its corners.
            let side = hand_line((100., 100.), (300., 100.), 3.5 * scale, scale);
            assert!(side[0].0 < 100. - 3. * scale && side[side.len() - 1].0 > 300. + 3. * scale);
        }
        // A circle goes round once and a bit, ending just outside its start.
        let area = Area { x: 100, y: 100, w: 200, h: 120 };
        let ring = hand_loop(area);
        assert_eq!(ring, hand_loop(area));
        let far = |p: (f32, f32)| ((p.0 - 200.) / 100.).hypot((p.1 - 160.) / 60.);
        assert!(ring.iter().all(|p| (0.95..1.1).contains(&far(*p))), "close to the oval");
        assert!(far(ring[ring.len() - 1]) > far(ring[0]) + 0.02, "the end overlaps outside");
        let turn = |p: (f32, f32)| ((p.1 - 160.) / 60.).atan2((p.0 - 200.) / 100.);
        let gap = (turn(ring[ring.len() - 1]) - turn(ring[0])).rem_euclid(std::f32::consts::TAU);
        assert!((0.3..0.6).contains(&gap), "it runs past its start: {gap}");
    }

    #[test]
    fn shapes_are_painted_in_ink_with_a_faint_edge_on_a_clear_canvas() {
        let marks = [
            Mark::Arrow { from: (100, 100), to: (300, 100) },
            Mark::Box(Area { x: 400, y: 100, w: 200, h: 100 }),
            Mark::Highlight(Area { x: 100, y: 300, w: 200, h: 100 }),
            Mark::Circle(Area { x: 400, y: 300, w: 200, h: 100 }),
            Mark::Panel { at: (700, 500), title: "Title".into(), text: "Body".into() },
        ];
        let scene = layout(&marks, (1000, 800), 1., &Backdrop::flat(18), &fake);
        let pixels = paint(&scene, (1000, 800));
        let column = |x: i32, ys: std::ops::Range<i32>| -> Vec<[u8; 4]> {
            ys.map(|y| at(&pixels, x, y)).collect()
        };
        // The arrow's shaft: solid white within the hand's waver of y = 100,
        // a faint dark edge beside it, then nothing.
        for x in [150, 200, 250] {
            let shaft = column(x, 90..111);
            assert!(shaft.contains(&[255, 255, 255, 255]), "ink at x = {x}");
            assert!(shaft.iter().any(|p| p[3] > 30 && p[3] < 120 && p[0] < 40), "edge at {x}");
            assert_eq!(at(&pixels, x, 114), [0, 0, 0, 0]);
        }
        assert_eq!(at(&pixels, 500, 150), [0, 0, 0, 0], "a box is not filled");
        assert!(column(500, 93..108).iter().any(|p| p[3] == 255), "the box's top side");
        assert!(column(398, 94..106).iter().any(|p| p[3] > 0), "which runs past the corner");
        assert_eq!(at(&pixels, 500, 350), [0, 0, 0, 0], "nor is a circle");
        // A highlight is a light wash: mostly see-through, premultiplied, grey.
        let wash = at(&pixels, 200, 350);
        assert!((28..=44).contains(&wash[3]), "{wash:?}");
        assert!(wash[0] == wash[1] && wash[1] == wash[2] && wash[1] <= wash[3], "{wash:?}");
        // The panel is an opaque light card on this dark screen (words need a solid ground).
        let area = cards(&scene)[0];
        let inside = at(&pixels, area.x + area.w / 2, area.y + area.h / 2);
        assert_eq!(inside, [LIGHT_CARD[2], LIGHT_CARD[1], LIGHT_CARD[0], 255]);
        let border = at(&pixels, area.x + area.w / 2, area.y);
        assert!(border[3] > 200 && border[0] < LIGHT_CARD[2], "a hairline border: {border:?}");
        // A soft shadow below it, faint.
        let shadow = at(&pixels, area.x + area.w / 2, area.bottom() + 6);
        assert!(shadow[3] > 0 && shadow[3] <= 26 && shadow[0] == 0, "{shadow:?}");
        // No pixel is brighter than its alpha allows (premultiplied), and none is coloured.
        for p in pixels.as_chunks::<4>().0 {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
            assert!(p[0].abs_diff(p[1]) <= 5 && p[1].abs_diff(p[2]) <= 5, "{p:?}");
        }
        // Far from every mark the canvas is clear.
        assert_eq!(at(&pixels, 900, 50), [0, 0, 0, 0]);
    }
}
