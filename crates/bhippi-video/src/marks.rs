//! What is drawn on the picture with a note: strokes, arrows, boxes and
//! words. Places are parts of the picture, from 0 to 1, so they hold in every
//! size and shape.
//!
//! In the file and in commands a mark is one of these, each with an `ink`
//! when it is not the usual yellow:
//!
//! - `{ "pen": [x, y, x, y, …] }`, a stroke
//! - `{ "arrow": [x, y, x, y] }`, the second place is its tip
//! - `{ "box": [x, y, width, height] }`
//! - `{ "words": "softer", "at": [x, y] }`, from the middle of their left side
//!
//! [`Mark::shapes`] is how all of them look. The preview, the chat and the
//! pictures for agents are painted from it, so a mark is the same everywhere.

use crate::json::{Json, Node};

/// Across and down.
pub type Spot = [f64; 2];

/// The colours there are to draw with, the usual one first.
pub const INKS: [(&str, u32); 4] =
    [("Yellow", 0xffd23f), ("White", 0xffffff), ("Red", 0xff5d5d), ("Blue", 0x5aa9ff)];

/// A stroke has so many places at most, and a note so many marks.
const PLACES: usize = 4_000;
pub const MOST: usize = 200;
const LETTERS: usize = 200;

/// Places closer to a straight line than this are left out, in parts of the
/// picture's height.
const THIN: f64 = 0.0026;

#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    Pen(Vec<Spot>),
    /// From here to its tip.
    Arrow(Spot, Spot),
    /// Its left upper corner, and how wide and high it is.
    Box(Spot, Spot),
    Words(Spot, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Red, green, blue: `0xffd23f`.
    pub ink: u32,
    pub drawn: Drawn,
}

/// What a mark is painted of, in points of a picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Round at its ends and corners.
    Line(Vec<[f32; 2]>),
    Dot([f32; 2]),
    /// Words of this height, from the middle of their left side.
    Words([f32; 2], f32, String),
}

fn tidy(v: f64) -> f64 {
    (v.clamp(0.0, 1.0) * 1e4).round() / 1e4
}

impl Mark {
    pub fn new(ink: u32, drawn: Drawn) -> Self {
        Self { ink, drawn }
    }

    /// None: nobody here knows what it is. It stays in the file.
    pub fn read(n: &Node) -> Option<Self> {
        let nums = |key: &str| -> Option<Vec<f64>> {
            let all: Option<Vec<f64>> = n.get(key)?.list()?.iter().map(Node::number).collect();
            all.filter(|l| l.iter().all(|v| v.is_finite()))
        };
        let four = |key: &str| nums(key).and_then(|l| <[f64; 4]>::try_from(l).ok());
        let drawn = if let Some([a, b, c, d]) = four("box") {
            Drawn::Box([a, b], [c, d])
        } else if let Some([a, b, c, d]) = four("arrow") {
            Drawn::Arrow([a, b], [c, d])
        } else if let Some(l) = nums("pen").filter(|l| l.len() >= 2 && l.len() % 2 == 0) {
            Drawn::Pen(l.as_chunks::<2>().0.to_vec())
        } else {
            let at = nums("at").and_then(|l| <[f64; 2]>::try_from(l).ok())?;
            Drawn::Words(at, n.get("words")?.text()?.trim().to_string())
        };
        let ink = n.get("ink").and_then(Node::text).and_then(ink).unwrap_or(INKS[0].1);
        Some(Self { ink, drawn })
    }

    pub fn write(&self) -> Node {
        let nums = |l: &[f64]| -> Node {
            Json::List(l.iter().map(|v| Node::from(tidy(*v))).collect()).into()
        };
        let mut map: Vec<(String, Node)> = match &self.drawn {
            Drawn::Pen(l) => vec![("pen".into(), nums(l.as_flattened()))],
            Drawn::Arrow(a, b) => vec![("arrow".into(), nums(&[a[0], a[1], b[0], b[1]]))],
            Drawn::Box(a, b) => vec![("box".into(), nums(&[a[0], a[1], b[0], b[1]]))],
            Drawn::Words(at, text) => {
                vec![("words".into(), text.as_str().into()), ("at".into(), nums(at))]
            }
        };
        if self.ink != INKS[0].1 {
            map.push(("ink".into(), format!("#{:06x}", self.ink).as_str().into()));
        }
        Json::Map(map).into()
    }

    /// As it goes into the file: inside the picture, with no more places than
    /// it needs. `shape` is how much wider than high the picture is. None:
    /// there is nothing to be seen of it.
    pub fn tidy(&self, shape: f64) -> Option<Self> {
        let spot = |p: &Spot| p.map(tidy);
        let drawn = match &self.drawn {
            Drawn::Pen(l) => {
                let l: Vec<Spot> = l.iter().take(PLACES).map(spot).collect();
                Drawn::Pen(thin(&l, shape))
            }
            Drawn::Arrow(a, b) => Drawn::Arrow(spot(a), spot(b)),
            Drawn::Box(a, wide) => {
                // Pulled to the left or up it is the same box.
                let b = [0, 1].map(|i| a[i] + wide[i]);
                let from = spot(&[a[0].min(b[0]), a[1].min(b[1])]);
                let to = spot(&[a[0].max(b[0]), a[1].max(b[1])]);
                Drawn::Box(from, [tidy(to[0] - from[0]), tidy(to[1] - from[1])])
            }
            Drawn::Words(at, text) => {
                Drawn::Words(spot(at), text.trim().chars().take(LETTERS).collect())
            }
        };
        let some = match &drawn {
            Drawn::Pen(l) => !l.is_empty(),
            Drawn::Arrow(a, b) => (a[0] - b[0]).hypot(a[1] - b[1]) > 0.012,
            Drawn::Box(_, [w, h]) => w.hypot(*h) > 0.012,
            Drawn::Words(_, text) => !text.is_empty(),
        };
        some.then_some(Self { ink: self.ink, drawn })
    }

    /// Left, top, right and bottom of it.
    pub fn area(&self) -> [f64; 4] {
        let around = |all: &[Spot]| {
            all.iter().fold([1.0f64, 1.0, 0.0, 0.0], |a, [x, y]| {
                [a[0].min(*x), a[1].min(*y), a[2].max(*x), a[3].max(*y)]
            })
        };
        match &self.drawn {
            Drawn::Pen(l) => around(l),
            Drawn::Arrow(a, b) => around(&[*a, *b]),
            Drawn::Box(a, b) => around(&[*a, [a[0] + b[0], a[1] + b[1]]]),
            Drawn::Words([x, y], text) => {
                let wide = text.chars().count() as f64 * 0.014;
                [*x, y - 0.03, (x + wide).min(1.0), y + 0.03]
            }
        }
    }

    /// A stroke that comes back to where it began goes around something.
    pub fn is_ring(&self) -> bool {
        let Drawn::Pen(l) = &self.drawn else { return false };
        let [Some(a), Some(b)] = [l.first(), l.last()] else { return false };
        let [x0, y0, x1, y1] = self.area();
        l.len() > 5 && (a[0] - b[0]).hypot(a[1] - b[1]) < (x1 - x0).hypot(y1 - y0) * 0.3
    }

    /// How it looks in a picture of this size.
    pub fn shapes(&self, size: [f32; 2]) -> Vec<Shape> {
        let on = |p: &Spot| [p[0] as f32 * size[0], p[1] as f32 * size[1]];
        match &self.drawn {
            Drawn::Pen(l) => {
                let l: Vec<_> = l.iter().map(on).collect();
                let Some(first) = l.first().copied() else { return Vec::new() };
                let far = l.iter().map(|p| (p[0] - first[0]).hypot(p[1] - first[1]));
                // A click, or hardly more. A straight stroke has two places too.
                if far.fold(0.0, f32::max) < thick(size) {
                    vec![Shape::Dot(first)]
                } else {
                    vec![Shape::Line(smooth(&l))]
                }
            }
            Drawn::Arrow(a, b) => {
                let (a, b) = (on(a), on(b));
                let long = (b[0] - a[0]).hypot(b[1] - a[1]);
                let way = (b[1] - a[1]).atan2(b[0] - a[0]);
                let head = (thick(size) * 6.5).min(long * 0.6);
                let side = |by: f32| {
                    let (s, c) = (way + by).sin_cos();
                    [b[0] - c * head, b[1] - s * head]
                };
                vec![Shape::Line(vec![a, b]), Shape::Line(vec![side(-0.52), b, side(0.52)])]
            }
            Drawn::Box(a, wide) => {
                let (a, wide) = (on(a), on(wide));
                vec![Shape::Line(rounded([a[0], a[1], wide[0], wide[1]], thick(size) * 2.4))]
            }
            Drawn::Words(at, text) => vec![Shape::Words(on(at), letters(size), text.clone())],
        }
    }
}

/// How thick a line is in a picture of this size. Under it lies a darker one,
/// [`HALO`] times as thick: marks are seen on light and on dark pictures.
pub fn thick([w, h]: [f32; 2]) -> f32 {
    (w.min(h) * 0.0105).clamp(1.6, 10.0)
}

pub const HALO: f32 = 1.9;
/// How much of the darker one is seen.
pub const SHADE: f32 = 0.42;
/// A dot is so much wider than a line, from its middle.
pub const DOT: f32 = 1.2;

/// How high words are in a picture of this size.
pub fn letters([_, h]: [f32; 2]) -> f32 {
    (h * 0.052).max(10.0)
}

/// A colour as it is written: `#ffd23f`, or its name.
fn ink(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Some((_, ink)) = INKS.iter().find(|(name, _)| name.eq_ignore_ascii_case(text)) {
        return Some(*ink);
    }
    let text = text.strip_prefix('#').filter(|t| t.len() == 6)?;
    u32::from_str_radix(text, 16).ok()
}

/// The marks of a note that are known here.
pub fn all(marks: &[Node]) -> Vec<Mark> {
    marks.iter().filter_map(Mark::read).collect()
}

/// Left, top, right and bottom of all of them.
pub fn area(marks: &[Mark]) -> Option<[f64; 4]> {
    let all = marks.iter().map(Mark::area);
    all.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// In words, for agents: `a ring around x 0.51 to 0.62, y 0.54 to 0.8`.
pub fn said(marks: &[Mark]) -> String {
    let n = |v: f64| crate::json::number((v * 100.0).round() / 100.0);
    let one = |m: &Mark| {
        let [l, t, r, b] = m.area().map(n);
        match &m.drawn {
            Drawn::Arrow(from, to) => {
                let [a, b] = [from, to].map(|p| format!("{}, {}", n(p[0]), n(p[1])));
                format!("an arrow from {a} to {b}")
            }
            Drawn::Words([x, y], text) => format!("the words \"{text}\" at {}, {}", n(*x), n(*y)),
            Drawn::Pen(l) if l.len() < 3 => format!("a dot at {l}, {t}", l = n(l[0][0])),
            Drawn::Pen(_) if m.is_ring() => format!("a ring around x {l} to {r}, y {t} to {b}"),
            Drawn::Pen(_) => format!("a stroke over x {l} to {r}, y {t} to {b}"),
            Drawn::Box(..) => format!("a box around x {l} to {r}, y {t} to {b}"),
        }
    };
    marks.iter().map(one).collect::<Vec<_>>().join("; ")
}

/// Leaves out every place that a straight line goes past closely.
pub fn thin(all: &[Spot], shape: f64) -> Vec<Spot> {
    if all.len() < 4 {
        return all.to_vec();
    }
    let mut keep = vec![false; all.len()];
    (keep[0], keep[all.len() - 1]) = (true, true);
    let mut parts = vec![(0, all.len() - 1)];
    while let Some((from, to)) = parts.pop() {
        let off = |p: &Spot| [(p[0] - all[from][0]) * shape, p[1] - all[from][1]];
        let [dx, dy] = off(&all[to]);
        let long = dx.hypot(dy);
        let far = |p: &Spot| {
            let [x, y] = off(p);
            if long > 1e-6 { (dx * y - dy * x).abs() / long } else { x.hypot(y) }
        };
        let most = (from + 1..to).map(|i| (far(&all[i]), i)).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = most.filter(|(far, _)| *far > THIN) {
            keep[i] = true;
            parts.extend([(from, i), (i, to)]);
        }
    }
    all.iter().zip(keep).filter_map(|(p, keep)| keep.then_some(*p)).collect()
}

/// A line that goes around every corner, from the middle of one piece to the
/// middle of the next.
fn smooth(all: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mid = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut out = vec![all[0]];
    let mut from = all[0];
    for w in all.windows(2).skip(1) {
        let (by, to) = (w[0], mid(w[0], w[1]));
        let long = (by[0] - from[0]).hypot(by[1] - from[1]) + (to[0] - by[0]).hypot(to[1] - by[1]);
        let steps = ((long / 4.0).ceil() as usize).clamp(1, 16);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let k = [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t];
            out.push([0, 1].map(|i| from[i] * k[0] + by[i] * k[1] + to[i] * k[2]));
        }
        from = to;
    }
    out.extend(all.last());
    out
}

fn rounded([x, y, w, h]: [f32; 4], r: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 6;
    let r = r.min(w / 2.0).min(h / 2.0);
    let quarter = std::f32::consts::FRAC_PI_2;
    let corners = [[x + w - r, y + r], [x + w - r, y + h - r], [x + r, y + h - r], [x + r, y + r]];
    let mut out = Vec::with_capacity(corners.len() * (STEPS + 1) + 1);
    for (i, [cx, cy]) in corners.into_iter().enumerate() {
        for step in 0..=STEPS {
            let at = quarter * (i as f32 - 1.0 + step as f32 / STEPS as f32);
            let (s, c) = at.sin_cos();
            out.push([cx + c * r, cy + s * r]);
        }
    }
    // Round to its first place again, so that no gap is left there.
    out.push(out[0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn ring(n: usize) -> Vec<Spot> {
        let at = |i: usize| i as f64 / (n - 1) as f64 * 6.4;
        (0..n).map(|i| [0.5 + at(i).cos() * 0.1, 0.5 + at(i).sin() * 0.15]).collect()
    }

    #[test]
    fn written_and_read_again() {
        let all = [
            Drawn::Pen(vec![[0.1, 0.2], [0.3, 0.25], [0.5, 0.2]]),
            Drawn::Arrow([0.1, 0.2], [0.4, 0.5]),
            Drawn::Box([0.565, 0.672], [0.056, 0.135]),
            Drawn::Words([0.2, 0.3], "a bit \"softer\"".into()),
        ];
        for (i, drawn) in all.into_iter().enumerate() {
            let m = Mark::new(INKS[i].1, drawn);
            let text = m.write().write();
            assert_eq!(Mark::read(&json::read(&text).unwrap()), Some(m), "{text}");
        }
        let read = |t: &str| Mark::read(&json::read(t).unwrap());
        assert_eq!(read("{ \"box\": [0, 0, 1, 1] }").unwrap().ink, INKS[0].1);
        assert_eq!(read("{ \"box\": [0, 0, 1, 1], \"ink\": \"red\" }").unwrap().ink, INKS[2].1);
        for bad in [
            "{}",
            "{ \"box\": [0, 0, 1] }",
            "{ \"pen\": [0, 0, 1] }",
            "{ \"pen\": [] }",
            "{ \"words\": \"x\" }",
            "{ \"star\": [1, 2] }",
            "[]",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_stroke_keeps_only_what_it_needs() {
        let many = ring(400);
        let few = thin(&many, 16.0 / 9.0);
        assert!((8..60).contains(&few.len()), "{}", few.len());
        assert_eq!((few.first(), few.last()), (many.first(), many.last()));
        let straight: Vec<Spot> = (0..50).map(|i| [f64::from(i) / 50.0, 0.3]).collect();
        assert_eq!(thin(&straight, 1.0).len(), 2);
        // Every place of the long one lies close to the short one.
        let near = |p: &Spot| {
            few.windows(2)
                .map(|w| {
                    let [ax, ay] = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                    let [bx, by] = [p[0] - w[0][0], p[1] - w[0][1]];
                    let t = ((ax * bx + ay * by) / (ax * ax + ay * ay)).clamp(0.0, 1.0);
                    (bx - ax * t).hypot(by - ay * t)
                })
                .fold(f64::MAX, f64::min)
        };
        assert!(many.iter().map(near).fold(0.0, f64::max) <= THIN * 1.01);
    }

    #[test]
    fn a_mark_as_it_goes_into_the_file() {
        let tidy = |drawn| Mark::new(0xffffff, drawn).tidy(1.0).map(|m| m.drawn);
        // Pulled up and to the left, and out of the picture.
        let b = tidy(Drawn::Box([0.5, 0.5], [-0.7, -0.2]));
        assert_eq!(b, Some(Drawn::Box([0.0, 0.3], [0.5, 0.2])));
        assert_eq!(tidy(Drawn::Box([0.5, 0.5], [0.001, 0.0])), None);
        assert_eq!(tidy(Drawn::Arrow([0.5, 0.5], [0.501, 0.5])), None);
        assert_eq!(tidy(Drawn::Words([0.5, 0.5], "  ".into())), None);
        // A click is a dot.
        let dot = Mark::new(0, Drawn::Pen(vec![[0.123456, 0.5]])).tidy(1.0).unwrap();
        assert_eq!(dot.drawn, Drawn::Pen(vec![[0.1235, 0.5]]));
        assert_eq!(dot.shapes([1000.0, 1000.0]), [Shape::Dot([123.5, 500.0])]);
        // A straight stroke needs only two places, and is still a line.
        let line = Drawn::Pen((0..9).map(|i| [0.1 * f64::from(i), 0.5]).collect());
        let line = Mark::new(0, line).tidy(1.0).unwrap();
        assert_eq!(line.drawn, Drawn::Pen(vec![[0.0, 0.5], [0.8, 0.5]]));
        let ends = vec![[0.0, 500.0], [800.0, 500.0]];
        assert_eq!(line.shapes([1000.0, 1000.0]), [Shape::Line(ends)]);
    }

    #[test]
    fn said_in_words() {
        let all = [
            Mark::new(0, Drawn::Pen(thin(&ring(100), 1.0))),
            Mark::new(0, Drawn::Arrow([0.1, 0.2], [0.4, 0.5])),
            Mark::new(0, Drawn::Words([0.2, 0.3], "softer".into())),
            Mark::new(0, Drawn::Pen(vec![[0.1, 0.1], [0.3, 0.12], [0.5, 0.1]])),
        ];
        assert!(all[0].is_ring() && !all[3].is_ring());
        assert_eq!(
            said(&all),
            "a ring around x 0.4 to 0.6, y 0.35 to 0.65; an arrow from 0.1, 0.2 to 0.4, 0.5; \
             the words \"softer\" at 0.2, 0.3; a stroke over x 0.1 to 0.5, y 0.1 to 0.12"
        );
        let around = area(&all[..2]).unwrap().map(|v| (v * 100.0).round() / 100.0);
        assert_eq!(around, [0.1, 0.2, 0.6, 0.65]);
        assert_eq!(area(&[]), None);
    }

    #[test]
    fn it_looks_the_same_in_every_size() {
        let m = Mark::new(0, Drawn::Pen(thin(&ring(200), 1.0)));
        for size in [[320.0, 180.0], [1920.0, 1080.0]] {
            let [Shape::Line(l)] = &m.shapes(size)[..] else { panic!() };
            let xs = l.iter().map(|p| p[0] / size[0]);
            let (low, high) = xs.fold((1.0f32, 0.0f32), |a, x| (a.0.min(x), a.1.max(x)));
            assert!((low - 0.4).abs() < 0.006 && (high - 0.6).abs() < 0.006, "{low} {high}");
            // No step is longer than what the eye takes for a curve.
            let step = l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
            assert!(step.fold(0.0, f32::max) < size[1] * 0.03);
        }
        let arrow = Mark::new(0, Drawn::Arrow([0.0, 0.0], [0.5, 0.0]));
        let [Shape::Line(shaft), Shape::Line(head)] = &arrow.shapes([1000.0, 500.0])[..] else {
            panic!()
        };
        assert_eq!((shaft[1], head[1]), ([500.0, 0.0], [500.0, 0.0]));
        assert!(head[0][0] < 480.0 && head[0][1] > 5.0 && head[2][1] < -5.0, "{head:?}");
        let b = Mark::new(0, Drawn::Box([0.1, 0.1], [0.2, 0.2]));
        let [Shape::Line(l)] = &b.shapes([1000.0, 1000.0])[..] else { panic!() };
        assert_eq!(l.first(), l.last());
        let inside = |p: &[f32; 2]| p.iter().all(|v| (99.9..=300.1).contains(v));
        assert!(l.iter().all(inside));
    }
}
