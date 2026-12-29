//! What makes a stiff figure move like a living one: parts that bend, a
//! drawing that changes into another one, and what swings after.

use std::collections::BTreeMap;

use tiny_skia::{Path, PathBuilder, PathSegment, Point};

use crate::parts::{Map, between, slim, wide};
use crate::pic::Colour;
use crate::shape::{Fill, Shape};

/// A bend grows faster than the way from the joint: little at the root.
const LIMP: f64 = 1.4;
/// Past the tip it goes on growing for this much of the length.
const PAST: f64 = 1.25;
/// Pieces a bent line is cut into, from the joint to the tip.
const PIECES: f64 = 12.0;

/// A part bent about its joint: every place turned by an angle that grows
/// with its distance from there, `turn` degrees at the tip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bow {
    pub about: [f64; 2],
    /// From the joint to the tip.
    pub long: f64,
    pub turn: f64,
}

impl Bow {
    fn at(&self, p: [f64; 2]) -> f64 {
        let far = (p[0] - self.about[0]).hypot(p[1] - self.about[1]) / self.long.max(1e-6);
        self.turn * far.min(PAST).powf(LIMP)
    }

    fn turned(&self, p: [f64; 2], turn: f64) -> [f64; 2] {
        Map::about(self.about, self.about, turn, [1.0; 2]).put(p)
    }

    pub fn put(&self, p: [f64; 2]) -> [f64; 2] {
        self.turned(p, self.at(p))
    }

    /// The way back: the distance from the joint stayed the same.
    pub fn back(&self, p: [f64; 2]) -> [f64; 2] {
        self.turned(p, -self.at(p))
    }

    /// How something stands that hangs on it at the point `p`: moved there,
    /// and turned as the part itself is turned at that place.
    pub fn held(&self, p: [f64; 2]) -> Map {
        let far = (p[0] - self.about[0]).hypot(p[1] - self.about[1]) / self.long.max(1e-6);
        let more = if far < PAST { 1.0 + LIMP } else { 1.0 };
        Map::about(p, self.put(p), self.at(p) * more, [1.0; 2])
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Stiff(Map),
    Bent(Bow),
}

/// The way of a layer from its resting place to where it stands in a frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Way(Vec<Step>);

impl Way {
    pub fn then(&mut self, map: Map) {
        match self.0.last_mut() {
            _ if map == Map::STAY => {}
            Some(Step::Stiff(old)) => *old = map.after(*old),
            _ => self.0.push(Step::Stiff(map)),
        }
    }

    pub fn bow(&mut self, bow: Bow) {
        if bow.turn != 0.0 {
            self.0.push(Step::Bent(bow));
        }
    }

    /// The whole way as one map, when nothing bends on it.
    pub fn stiff(&self) -> Option<Map> {
        match self.0[..] {
            [] => Some(Map::STAY),
            [Step::Stiff(m)] => Some(m),
            _ => None,
        }
    }

    pub fn put(&self, p: [f64; 2]) -> [f64; 2] {
        self.0.iter().fold(p, |p, s| match s {
            Step::Stiff(m) => m.put(p),
            Step::Bent(b) => b.put(p),
        })
    }

    /// Where a point came from; nowhere when a step has no way back.
    pub fn back(&self, p: [f64; 2]) -> Option<[f64; 2]> {
        self.0.iter().rev().try_fold(p, |p, s| match s {
            Step::Stiff(m) => Some(m.back()?.put(p)),
            Step::Bent(b) => Some(b.back(p)),
        })
    }

    /// Without its bends: how far it is turned, and how many times its size.
    pub fn plain(&self) -> Map {
        self.0.iter().fold(Map::STAY, |all, s| match s {
            Step::Stiff(m) => m.after(all),
            Step::Bent(_) => all,
        })
    }

    /// A shape at the end of the way.
    pub fn shape(&self, s: &Shape) -> Option<Shape> {
        if let Some(m) = self.stiff() {
            return if m == Map::STAY { Some(s.clone()) } else { s.changed(m.transform()) };
        }
        let short = self.0.iter().filter_map(|s| match s {
            Step::Bent(b) => Some(b.long / PIECES),
            Step::Stiff(_) => None,
        });
        let short = short.fold(f64::MAX, f64::min).max(0.05) as f32;
        let put = |p: Point| {
            let [x, y] = slim(self.put(wide([p.x, p.y])));
            Point::from_xy(x, y)
        };
        let mut out = s.clone();
        if let Some(f) = &mut out.fill {
            f.ends = f
                .ends(&s.path)
                .map(|(a, b)| [a, b].map(|p| slim(self.put([p.x, p.y].map(f64::from)))));
        }
        let [a, b, c, d, ..] = self.plain().0;
        let times = (a * d - b * c).abs().sqrt() as f32;
        out.stroke = s.stroke.map(|(c, w)| (c, w * times));
        out.path = finer(&s.path, short, put)?;
        Some(out)
    }
}

/// A path cut into pieces at most this long, each point moved by `put`.
fn finer(path: &Path, long: f32, put: impl Fn(Point) -> Point) -> Option<Path> {
    let mix =
        |a: Point, b: Point, t: f32| Point::from_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let mut b = PathBuilder::new();
    let (mut at, mut start) = (Point::zero(), Point::zero());
    // Every kind of piece is a curve with two points beside it.
    let curve = |b: &mut PathBuilder, from: Point, [q, r, to]: [Point; 3]| {
        let far = |a: Point, b: Point| (a.x - b.x).hypot(a.y - b.y);
        let n = ((far(from, q) + far(q, r) + far(r, to)) / long).ceil().clamp(1.0, 400.0) as usize;
        let mut left = [from, q, r, to];
        for i in 0..n {
            let t = 1.0 / (n - i) as f32;
            let [p, q, r, s] = left;
            let (pq, qr, rs) = (mix(p, q, t), mix(q, r, t), mix(r, s, t));
            let (x, y) = (mix(pq, qr, t), mix(qr, rs, t));
            let on = if i + 1 == n { s } else { mix(x, y, t) };
            let [u, v, w] = [pq, x, on].map(&put);
            b.cubic_to(u.x, u.y, v.x, v.y, w.x, w.y);
            left = [on, y, rs, s];
        }
    };
    for s in path.segments() {
        match s {
            PathSegment::MoveTo(p) => {
                let to = put(p);
                b.move_to(to.x, to.y);
                (at, start) = (p, p);
            }
            PathSegment::LineTo(p) => {
                curve(&mut b, at, [mix(at, p, 1.0 / 3.0), mix(at, p, 2.0 / 3.0), p]);
                at = p;
            }
            PathSegment::QuadTo(q, p) => {
                curve(&mut b, at, [mix(at, q, 2.0 / 3.0), mix(p, q, 2.0 / 3.0), p]);
                at = p;
            }
            PathSegment::CubicTo(q, r, p) => {
                curve(&mut b, at, [q, r, p]);
                at = p;
            }
            PathSegment::Close => {
                if (at.x - start.x).hypot(at.y - start.y) > 1e-4 {
                    curve(
                        &mut b,
                        at,
                        [mix(at, start, 1.0 / 3.0), mix(at, start, 2.0 / 3.0), start],
                    );
                }
                b.close();
                at = start;
            }
        }
    }
    b.finish()
}

// ----- a drawing that changes into another one -----

/// How far a layer's drawing has become that of another layer, by frame:
/// 0 is its own, 1 the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Morph {
    pub to: String,
    pub keys: BTreeMap<usize, f32>,
}

impl Morph {
    pub fn at(&self, frame: usize) -> f32 {
        if let Some(v) = self.keys.get(&frame) {
            return *v;
        }
        let keys: Vec<(f32, f32)> = self.keys.iter().map(|(f, v)| (*f as f32, *v)).collect();
        between(&keys, frame as f32, None)
    }
}

/// What a path is made of: the kind of each piece and its points.
fn pieces(p: &Path) -> Vec<(char, Vec<[f32; 2]>)> {
    p.segments()
        .map(|s| match s {
            PathSegment::MoveTo(p) => ('M', vec![p]),
            PathSegment::LineTo(p) => ('L', vec![p]),
            PathSegment::QuadTo(q, p) => ('Q', vec![q, p]),
            PathSegment::CubicTo(q, r, p) => ('C', vec![q, r, p]),
            PathSegment::Close => ('Z', vec![]),
        })
        .map(|(k, p)| (k, p.into_iter().map(|p| [p.x, p.y]).collect()))
        .collect()
}

/// Why one drawing cannot change into the other: they have to be drawn with
/// the same commands, with other numbers.
pub fn differ(a: &[Shape], b: &[Shape]) -> Option<String> {
    if a.len() != b.len() {
        return Some(format!("one has {} shapes and the other {}", a.len(), b.len()));
    }
    a.iter().zip(b).enumerate().find_map(|(i, (a, b))| {
        let kinds = |s: &Shape| pieces(&s.path).iter().map(|p| p.0).collect::<String>();
        let (p, q) = (kinds(a), kinds(b));
        let what = if p != q {
            let count = |k: &str| k.chars().filter(|c| *c != 'M' && *c != 'Z').count();
            format!("is a path of {} pieces in one and of {} in the other", count(&p), count(&q))
        } else if a.fill.is_some() != b.fill.is_some() {
            "has a colour inside in only one of them".into()
        } else if a.stroke.is_some() != b.stroke.is_some() {
            "has a line in only one of them".into()
        } else if a.pen.as_ref().map(|p| p.len()) != b.pen.as_ref().map(|p| p.len()) {
            "has another count of `widths`".into()
        } else if a.inside != b.inside {
            "is `inside` in only one of them".into()
        } else {
            return None;
        };
        Some(format!("shape {} {what}", i + 1))
    })
}

/// A drawing on its way to others; `None` where they do not go together.
pub fn mixed(from: &[Shape], to: &[(&[Shape], f32)]) -> Option<Vec<Shape>> {
    if to.iter().any(|(t, _)| differ(from, t).is_some()) {
        return None;
    }
    // Each number: its own, and so much of the way to each of the others.
    let sum = |own: f32, others: &mut dyn Iterator<Item = (f32, f32)>| {
        own + others.map(|(v, part)| (v - own) * part).sum::<f32>()
    };
    let one = |(i, s): (usize, &Shape)| -> Option<Shape> {
        let to: Vec<(&Shape, f32)> = to.iter().map(|(t, part)| (&t[i], *part)).collect();
        let colour = |own: Colour, of: &dyn Fn(&Shape) -> Option<Colour>| -> Colour {
            std::array::from_fn(|k| {
                let mut all = to
                    .iter()
                    .map(|(s, part)| (of(s).map_or(f32::from(own[k]), |c| f32::from(c[k])), *part));
                sum(f32::from(own[k]), &mut all).round().clamp(0.0, 255.0) as u8
            })
        };
        let paths: Vec<_> = to.iter().map(|(s, part)| (pieces(&s.path), *part)).collect();
        let mut b = PathBuilder::new();
        for (j, (kind, points)) in pieces(&s.path).into_iter().enumerate() {
            let p: Vec<[f32; 2]> = points
                .iter()
                .enumerate()
                .map(|(m, own)| {
                    [0, 1].map(|k| {
                        sum(own[k], &mut paths.iter().map(|(p, part)| (p[j].1[m][k], *part)))
                    })
                })
                .collect();
            match (kind, &p[..]) {
                ('M', [p]) => b.move_to(p[0], p[1]),
                ('L', [p]) => b.line_to(p[0], p[1]),
                ('Q', [q, p]) => b.quad_to(q[0], q[1], p[0], p[1]),
                ('C', [q, r, p]) => b.cubic_to(q[0], q[1], r[0], r[1], p[0], p[1]),
                _ => b.close(),
            }
        }
        let fill = s.fill.map(|f| Fill {
            color: colour(f.color, &|s| s.fill.map(|f| f.color)),
            to: f
                .to
                .map(|(c, angle)| (colour(c, &|s| s.fill.and_then(|f| f.to).map(|t| t.0)), angle)),
            ends: None,
        });
        let stroke = s.stroke.map(|(c, w)| {
            let mut all = to.iter().map(|(s, part)| (s.stroke.map_or(w, |s| s.1), *part));
            (colour(c, &|s| s.stroke.map(|s| s.0)), sum(w, &mut all).max(0.01))
        });
        let pen = s.pen.as_ref().map(|own| {
            (0..own.len())
                .map(|k| {
                    let of = |s: &Shape| s.pen.as_ref().map_or(own[k], |p| p[k]);
                    sum(own[k], &mut to.iter().map(|(s, part)| (of(s), *part))).max(0.0)
                })
                .collect()
        });
        Some(Shape { path: b.finish()?, fill, stroke, pen, inside: s.inside })
    };
    // A shape that is nothing on the way, such as a shut mouth, is left out.
    Some(from.iter().enumerate().filter_map(one).collect())
}

// ----- what swings after -----

/// Something that hangs on a moving thing: hair, an earring, a tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swing {
    /// Swings a second when it is let go.
    pub speed: f64,
    /// How soon it comes to rest: 0 never, 1 without swinging at all.
    pub fade: f64,
    /// How much of the movement it takes up.
    pub amount: f64,
}

/// Where the joint is in a frame, how far what it hangs on is turned
/// (degrees), and which way the thing itself points from the joint, in
/// pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    pub joint: [f64; 2],
    pub turn: f64,
    pub to_tip: [f64; 2],
}

/// The widest it swings, in degrees.
const WIDEST: f64 = 75.0;

/// Degrees it has swung in each frame. Before the first one everything was
/// at rest, or with `round` the last frame leads to the first again.
pub fn swung(held: &[Hold], fps: f64, s: Swing, round: bool) -> Vec<f64> {
    /// Steps from one frame to the next, and rounds until a loop closes.
    const FINE: usize = 24;
    const ROUNDS: usize = 6;
    let n = held.len();
    if n == 0 {
        return Vec::new();
    }
    // The frame `i`, which may lie before the first or after the last.
    let near = |i: isize| {
        let k = if round { i.rem_euclid(n as isize) } else { i.clamp(0, n as isize - 1) };
        &held[k as usize]
    };
    // How the joint speeds up, across the thing and per pixel of its length,
    // and how what it hangs on starts to turn: radians a second a second.
    let push: Vec<f64> = (0..n as isize)
        .map(|i| {
            let (a, b, c) = (near(i - 1), near(i), near(i + 1));
            let more = |k: usize| (a.joint[k] - 2.0 * b.joint[k] + c.joint[k]) * fps * fps;
            let (tx, ty) = (b.to_tip[0], b.to_tip[1]);
            let long = tx.hypot(ty).max(1.0);
            let across = (-ty * more(0) + tx * more(1)) / (long * long);
            let turns = (a.turn - 2.0 * b.turn + c.turn).to_radians() * fps * fps;
            -(across + turns) * s.amount
        })
        .collect();
    let own = std::f64::consts::TAU * s.speed;
    let dt = 1.0 / (fps * FINE as f64);
    let (mut at, mut fast) = (0.0f64, 0.0f64);
    let mut out = vec![0.0; n];
    for turn in 0..if round { ROUNDS } else { 1 } {
        for i in 0..n {
            if turn > 0 || i > 0 || !round {
                out[i] = at;
            }
            let next = push[if i + 1 < n {
                i + 1
            } else if round {
                0
            } else {
                i
            }];
            for k in 0..FINE {
                let t = (k as f64 + 0.5) / FINE as f64;
                let pushed = push[i] + (next - push[i]) * t;
                fast += (pushed - own * own * at - 2.0 * s.fade * own * fast) * dt;
                at += fast * dt;
            }
        }
    }
    let widest = WIDEST.to_radians();
    out.into_iter().map(|a| ((a / widest).tanh() * widest).to_degrees()).collect()
}
