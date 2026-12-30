//! Our own typeface for badges, plates and liveries: wide letters of even
//! strokes with squared-round bends, like the lettering on cars. A letter is
//! told by how far any place is from its edge, and becomes a mesh of quads
//! with a bevel all round.

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;

type P2 = [f64; 2];

/// A stroke along points: flat at its free ends, round where it bends,
/// pointed at a sharp corner.
struct Path {
    p: Vec<P2>,
    sharp: Vec<bool>,
    closed: bool,
}

#[derive(Default)]
struct Letter {
    paths: Vec<Path>,
    /// How wide the letter is, and half its strokes' width.
    wide: f64,
    h: f64,
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn unit(a: P2) -> P2 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l]
}

/// Where a stroke runs out of its letter: the points past its foot or top, and
/// for both ends the line it is cut off at, by a point of it and the way in.
struct Cut {
    points: Vec<bool>,
    ends: [Option<(P2, P2)>; 2],
}

impl Path {
    /// How far a place is from its edge, `h` being half its width.
    fn away(&self, q: P2, h: f64) -> f64 {
        let n = self.p.len() - 1;
        let mut near = f64::MAX;
        // Along and across the segment before.
        let mut last: Option<(f64, f64)> = None;
        let place = |k: usize| -> (f64, f64, f64) {
            let (a, b) = (self.p[k], self.p[k + 1]);
            let d = sub(b, a);
            let l = dot(d, d).sqrt().max(1e-12);
            let o = sub(q, a);
            (dot(o, d) / l, (o[1] * d[0] - o[0] * d[1]) / l, l)
        };
        if self.closed {
            let (s, c, l) = place(n - 1);
            last = Some((s - l, c));
        }
        for k in 0..n {
            let (s, c, l) = place(k);
            let (first, end) = (k == 0 && !self.closed, k + 1 == n && !self.closed);
            let side = c.abs() - h;
            let flat = |dx: f64| if side > 0.0 { (dx * dx + side * side).sqrt() } else { dx };
            let v = if s < 0.0 {
                if first { flat(-s) } else { (s * s + c * c).sqrt() - h }
            } else if s > l {
                if end { flat(s - l) } else { ((s - l).powi(2) + c * c).sqrt() - h }
            } else {
                let mut v = side;
                if first {
                    v = v.max(-s);
                }
                if end {
                    v = v.max(s - l);
                }
                v
            };
            near = near.min(v);
            if let Some((ps, pc)) = last
                && self.sharp[k]
                && ps >= 0.0
                && s <= 0.0
            {
                near = near.min(pc.abs().max(c.abs()) - h);
            }
            last = Some((s - l, c));
        }
        near
    }
}

impl Letter {
    fn bar(&mut self, a: P2, b: P2) {
        self.paths.push(Path { p: vec![a, b], sharp: vec![false; 2], closed: false });
    }
    /// A path whose corners are rounded by the radii given; 0 is sharp.
    fn path(&mut self, p: &[(f64, f64, f64)], closed: bool) {
        let n = p.len();
        let at = |i: usize| -> P2 { [p[i % n].0, p[i % n].1] };
        let free = |i: usize| !closed && (i == 0 || i == n - 1);
        let round = |i: usize| !free(i % n) && p[i % n].2 > 0.0;
        let mut line: Vec<P2> = Vec::new();
        let mut sharp: Vec<bool> = Vec::new();
        for i in 0..n {
            if !round(i) {
                line.push(at(i));
                sharp.push(!free(i));
                continue;
            }
            let (before, c, after) = (at(i + n - 1), at(i), at(i + 1));
            // Two bends share the leg between them.
            let leg = |o: usize, q: P2| {
                let d = sub(q, c);
                dot(d, d).sqrt() * if round(o) { 0.5 } else { 0.98 }
            };
            let r = p[i % n].2.min(leg(i + n - 1, before)).min(leg(i + 1, after));
            let (u, w) = (unit(sub(before, c)), unit(sub(after, c)));
            let steps = 12;
            for k in 0..=steps {
                let a = f64::from(k) / f64::from(steps) * std::f64::consts::FRAC_PI_2;
                // Squarer than a circle.
                let e = 2.0 / 2.35;
                let (x, y) = (r * (1.0 - a.sin().powf(e)), r * (1.0 - a.cos().max(0.0).powf(e)));
                line.push([c[0] + u[0] * x + w[0] * y, c[1] + u[1] * x + w[1] * y]);
                sharp.push(false);
            }
        }
        if closed {
            line.push(line[0]);
            sharp.push(sharp[0]);
        }
        // No segment without a length.
        let mut k = 1;
        while k < line.len() {
            let d = sub(line[k], line[k - 1]);
            if dot(d, d) < 1e-12 {
                line.remove(k);
                sharp.remove(k);
            } else {
                k += 1;
            }
        }
        self.paths.push(Path { p: line, sharp, closed });
    }
    /// How far from the edge, below nothing inside.
    fn away(&self, q: P2) -> f64 {
        let near = self.paths.iter().map(|p| p.away(q, self.h)).fold(f64::MAX, f64::min);
        // Nothing above the capitals' height, below the line, or beside it.
        near.max((q[1] - 0.5).abs() - 0.5).max((q[0] - self.wide / 2.0).abs() - self.wide / 2.0)
    }
}

/// A letter with strokes `w` wide, one high; `k` makes it wider or
/// narrower.
fn letter(c: char, w: f64, k: f64) -> Letter {
    let h = w / 2.0;
    let c = c.to_ascii_uppercase();
    let wide = k * match c {
        'I' => w / k,
        '1' => 0.46,
        'J' => 0.70,
        'L' => 0.70,
        'E' => 0.76,
        'F' => 0.73,
        'T' => 0.82,
        'M' => 1.08,
        'W' => 1.34,
        'A' | 'V' => 0.96,
        'X' | 'Y' => 0.92,
        'K' => 0.86,
        'O' | 'Q' | 'G' | 'D' | 'N' | 'H' | 'U' | 'C' => 0.90,
        '.' => w * 1.1 / k,
        '-' => 0.46,
        '/' => 0.60,
        ' ' => 0.36,
        _ => 0.84,
    };
    let mut g = Letter { wide, h, ..Letter::default() };
    let (l, r, b, t) = (h, wide - h, h, 1.0 - h);
    let mid = 0.505;
    // The bend of the wide round letters, and of those in two storeys.
    let big = (0.36f64).min((r - l) / 2.0).min((t - b) / 2.0);
    let low = ((t - mid) / 2.0).min((r - l) / 2.0) * 0.98;
    // Slanting strokes run past the edges and are cut there.
    let slant = |g: &mut Letter, a: P2, b: P2| {
        let d = unit(sub(b, a));
        g.bar([a[0] - d[0] * 0.4, a[1] - d[1] * 0.4], [b[0] + d[0] * 0.4, b[1] + d[1] * 0.4]);
    };
    // How far a slanting stroke's middle keeps from the letter's side.
    let foot = |run: f64| h * (1.0 + run * run).sqrt();
    match c {
        'A' | 'V' => {
            // Its legs meet at the top line and are cut flat there.
            let a = foot(wide / 2.0 - h);
            let run = (wide / 2.0 - a) * 0.3;
            let (y, z) = if c == 'A' { (1.0, -0.3) } else { (0.0, 1.3) };
            g.path(&[(a - run, z, 0.0), (wide / 2.0, y, 0.0), (wide - a + run, z, 0.0)], false);
            if c == 'A' {
                let x = mix(a, wide / 2.0, 0.25);
                g.bar([x, 0.255], [wide - x, 0.255]);
            }
        }
        'B' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.path(
                &[(0.0, t, 0.0), (r - 0.03, t, low), (r - 0.03, mid, low), (0.0, mid, 0.0)],
                false,
            );
            g.path(&[(0.0, mid, 0.0), (r, mid, low), (r, b, low), (0.0, b, 0.0)], false);
        }
        'C' => g.path(
            &[(r, 0.665, 0.0), (r, t, big), (l, t, big), (l, b, big), (r, b, big), (r, 0.335, 0.0)],
            false,
        ),
        'D' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.path(&[(0.0, t, 0.0), (r, t, big), (r, b, big), (0.0, b, 0.0)], false);
        }
        'E' | 'F' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.bar([0.0, t], [wide, t]);
            g.bar([0.0, mid], [wide * 0.92, mid]);
            if c == 'E' {
                g.bar([0.0, b], [wide, b]);
            }
        }
        'G' => {
            let y = 0.46;
            g.path(
                &[
                    (r, 0.680, 0.0),
                    (r, t, big),
                    (l, t, big),
                    (l, b, big),
                    (r, b, big),
                    (r, y + h, 0.0),
                ],
                false,
            );
            g.bar([wide * 0.52, y], [wide, y]);
        }
        'H' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.bar([r, 0.0], [r, 1.0]);
            g.bar([0.0, mid], [wide, mid]);
        }
        'I' => g.bar([l, 0.0], [l, 1.0]),
        'J' => g.path(&[(r, 1.0, 0.0), (r, b, big), (l, b, big), (l, 0.34, 0.0)], false),
        'K' => {
            g.bar([l, 0.0], [l, 1.0]);
            let (a, z) = ([w * 0.6, 0.355], [wide - h * 1.35, 1.0]);
            slant(&mut g, a, z);
            let s = 0.36;
            let from = [mix(a[0], z[0], s), mix(a[1], z[1], s)];
            let d = unit(sub([wide - h * 1.30, 0.0], from));
            g.bar(
                [from[0] - d[0] * h * 0.5, from[1] - d[1] * h * 0.5],
                [wide - h * 1.30 + d[0] * 0.4, d[1] * 0.4],
            );
        }
        'L' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.bar([0.0, b], [wide, b]);
        }
        'M' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.bar([r, 0.0], [r, 1.0]);
            let x = wide / 2.0;
            let (a, y) = (foot(x) * 0.98, 0.15);
            let run = (x - a) * 0.3 / (1.0 - y);
            g.path(&[(a - run, 1.3, 0.0), (x, y, 0.0), (wide - a + run, 1.3, 0.0)], false);
        }
        'N' => {
            g.bar([l, 0.0], [l, 1.0]);
            g.bar([r, 0.0], [r, 1.0]);
            let a = foot(wide - w) * 0.92;
            slant(&mut g, [a, 1.0], [wide - a, 0.0]);
        }
        'O' | '0' => g.path(&[(l, t, big), (l, b, big), (r, b, big), (r, t, big)], true),
        'Q' => {
            g.path(&[(l, t, big), (l, b, big), (r, b, big), (r, t, big)], true);
            g.bar([wide * 0.60, 0.33], [wide * 1.10, -0.17]);
        }
        'P' | 'R' => {
            let y = if c == 'P' { 0.42 } else { 0.44 };
            let bend = ((t - y) / 2.0) * 0.98;
            g.bar([l, 0.0], [l, 1.0]);
            g.path(&[(0.0, t, 0.0), (r, t, bend), (r, y, bend), (0.0, y, 0.0)], false);
            if c == 'R' {
                let (a, z) = ([wide * 0.47, y], [wide - h * 1.25, 0.0]);
                let d = unit(sub(z, a));
                g.bar(
                    [a[0] - d[0] * h * 0.5, a[1] - d[1] * h * 0.5],
                    [z[0] + d[0] * 0.4, z[1] + d[1] * 0.4],
                );
            }
        }
        'S' | '5' => {
            if c == 'S' {
                g.path(
                    &[
                        (r, 0.725, 0.0),
                        (r, t, low),
                        (l, t, low),
                        (l, mid, low),
                        (r, mid, low),
                        (r, b, low),
                        (l, b, low),
                        (l, 0.275, 0.0),
                    ],
                    false,
                );
            } else {
                g.bar([l, t], [wide, t]);
                g.path(
                    &[
                        (l, 1.0, 0.0),
                        (l, 0.56, 0.0),
                        (r, 0.56, low),
                        (r, b, low),
                        (l, b, low),
                        (l, 0.27, 0.0),
                    ],
                    false,
                );
            }
        }
        'T' => {
            g.bar([0.0, t], [wide, t]);
            g.bar([wide / 2.0, 0.0], [wide / 2.0, 1.0]);
        }
        'U' => g.path(&[(l, 1.0, 0.0), (l, b, big), (r, b, big), (r, 1.0, 0.0)], false),
        'W' => {
            let a = foot(wide / 4.0) * 0.98;
            let q = mix(a, wide / 2.0, 0.5);
            let run = (q - a) * 0.3;
            g.path(
                &[
                    (a - run, 1.3, 0.0),
                    (q, 0.0, 0.0),
                    (wide / 2.0, 1.0, 0.0),
                    (wide - q, 0.0, 0.0),
                    (wide - a + run, 1.3, 0.0),
                ],
                false,
            );
        }
        'X' => {
            let a = foot(wide - w) * 0.96;
            slant(&mut g, [a, 0.0], [wide - a, 1.0]);
            slant(&mut g, [a, 1.0], [wide - a, 0.0]);
        }
        'Y' => {
            let (x, y) = (wide / 2.0, 0.40);
            let a = foot(x / (1.0 - y));
            let run = (x - a) * 0.3 / (1.0 - y);
            g.path(&[(a - run, 1.3, 0.0), (x, y, 0.0), (wide - a + run, 1.3, 0.0)], false);
            g.bar([x, 0.0], [x, y + h * 0.4]);
        }
        'Z' => {
            g.bar([0.0, t], [wide, t]);
            g.bar([0.0, b], [wide, b]);
            let a = foot(wide) * 0.86;
            slant(&mut g, [a, 0.0], [wide - a, 1.0]);
        }
        '1' => {
            g.bar([r, 0.0], [r, 1.0]);
            // Its flag ends inside the letter, or it would lie across the one before.
            g.bar([h * 0.9, 0.70], [r, 1.0 - h]);
        }
        '2' => {
            g.path(
                &[
                    (l, 0.70, 0.0),
                    (l, t, low),
                    (r, t, low),
                    (r, mid, low),
                    (l, mid - 0.02, low),
                    (l, 0.0, 0.0),
                ],
                false,
            );
            g.bar([0.0, b], [wide, b]);
        }
        '3' => {
            g.path(
                &[
                    (l, 0.73, 0.0),
                    (l, t, low),
                    (r - 0.02, t, low),
                    (r - 0.02, mid, low),
                    (wide * 0.30, mid, 0.0),
                ],
                false,
            );
            g.path(
                &[(wide * 0.30, mid, 0.0), (r, mid, low), (r, b, low), (l, b, low), (l, 0.27, 0.0)],
                false,
            );
        }
        '4' => {
            let x = wide * 0.76 - h;
            g.bar([x, 0.0], [x, 1.0]);
            g.bar([0.0, 0.26], [wide, 0.26]);
            let a = [foot(x) * 0.62, 0.26];
            let d = unit(sub([x - h * 0.2, 1.0], a));
            g.bar(
                [a[0] - d[0] * h * 0.6, a[1] - d[1] * h * 0.6],
                [a[0] + d[0] * 1.2, a[1] + d[1] * 1.2],
            );
        }
        '6' | '9' => {
            let p = [
                (r, 0.73, 0.0),
                (r, t, big),
                (l, t, big),
                (l, b, big),
                (r, b, low),
                (r, 0.555, low),
                (l, 0.555, 0.0),
            ];
            let p = if c == '6' { p } else { p.map(|q| (wide - q.0, 1.0 - q.1, q.2)) };
            g.path(&p, false);
        }
        '7' => {
            g.bar([0.0, t], [wide, t]);
            let a = foot(0.5);
            slant(&mut g, [wide * 0.28, 0.0], [wide - a * 0.95, 1.0]);
        }
        '8' => {
            g.path(
                &[
                    (l + 0.02, t, low),
                    (l + 0.02, mid, low),
                    (r - 0.02, mid, low),
                    (r - 0.02, t, low),
                ],
                true,
            );
            g.path(&[(l, mid, low), (l, b, low), (r, b, low), (r, mid, low)], true);
        }
        '-' | '+' => {
            g.bar([0.0, mid], [wide, mid]);
            if c == '+' {
                g.bar([wide / 2.0, 0.14], [wide / 2.0, 0.87]);
            }
        }
        '/' => slant(&mut g, [h * 1.1, 0.0], [wide - h * 1.1, 1.0]),
        '.' => g.bar([0.0, b], [wide, b]),
        '&' => {
            g.path(
                &[
                    (r, 0.0, 0.0),
                    (l + 0.06, 0.70, 0.12),
                    (l + 0.06, t, low),
                    (r - 0.10, t, low),
                    (r - 0.10, mid + 0.05, low),
                    (l, mid - 0.10, low),
                    (l, b, low),
                    (r - 0.08, b, low),
                    (r, 0.40, 0.0),
                ],
                false,
            );
        }
        _ => {}
    }
    g
}

/// A line of text: each letter with where it starts, and how long it all is.
pub(crate) struct Words {
    letters: Vec<(Letter, f64)>,
    pub long: f64,
}

/// Sets a line. `w`: how wide the strokes are, `k`: how wide the letters
/// (1 is wide), `loose`: the room between two of them, all in heights.
pub(crate) fn set(text: &str, w: f64, k: f64, loose: f64) -> Words {
    let mut out: Vec<(Letter, f64)> = Vec::new();
    let rows = 11;
    // How far the ink stands from the letter's left or right edge.
    let sides = |l: &Letter| -> Vec<(f64, f64)> {
        (0..rows)
            .map(|i| {
                let y = (f64::from(i) + 0.5) / f64::from(rows);
                let n = 60;
                let ink = |i: i32| l.away([l.wide * (f64::from(i) + 0.5) / f64::from(n), y]) < 0.0;
                let a = (0..n).find(|i| ink(*i)).map_or(9.0, |i| f64::from(i) / f64::from(n));
                let b = (0..n)
                    .rev()
                    .find(|i| ink(*i))
                    .map_or(9.0, |i| 1.0 - (f64::from(i) + 1.0) / f64::from(n));
                (a * l.wide, b * l.wide)
            })
            .collect()
    };
    let mut x = 0.0;
    let mut last: Option<Vec<(f64, f64)>> = None;
    for c in text.chars() {
        let l = letter(c, w, k);
        if l.paths.is_empty() {
            x += 0.40 * k + loose;
            last = None;
            continue;
        }
        let s = sides(&l);
        if let Some(b) = &last {
            // The same white between any two letters, as far as the eye
            // counts it.
            let cap = 0.26;
            let mut gap = 0.0f64;
            for _ in 0..24 {
                let white: f64 = b
                    .iter()
                    .zip(&s)
                    .map(|(a, z)| (a.1 + z.0 + gap).clamp(0.0, cap + loose))
                    .sum::<f64>()
                    / f64::from(rows);
                gap += (loose + 0.035 - white) * 0.8;
            }
            let closest = b.iter().zip(&s).map(|(a, z)| a.1 + z.0).fold(f64::MAX, f64::min);
            x += gap.max(loose * 0.85 - closest).max(-0.30);
        }
        out.push((l, x));
        x += out[out.len() - 1].0.wide;
        last = Some(s);
    }
    Words { letters: out, long: x }
}

impl Words {
    /// How far a place is from the letters' edge; below nothing inside.
    pub fn away(&self, q: P2) -> f64 {
        if !(-0.2..=1.2).contains(&q[1]) {
            return 1.0;
        }
        self.letters
            .iter()
            .filter(|(l, x)| q[0] > x - 0.15 && q[0] < x + l.wide + 0.15)
            .map(|(l, x)| l.away([q[0] - x, q[1]]))
            .fold(1.0, f64::min)
    }

    /// The letters raised from a surface: `put` places a point of the text
    /// (in heights, from its middle) at a share of their thickness. `soft`
    /// is the bevel's width in strokes.
    pub fn raised(&self, m: Mat, soft: f64, put: &dyn Fn(P2, f64) -> V, face: V) -> Geo {
        let mut g = Geo::default();
        for (l, x) in &self.letters {
            let place = |q: P2, up: f64| put([q[0] + x - self.long / 2.0, q[1] - 0.5], up);
            // Where strokes meet the first one lies on top, by a hair.
            for (k, p) in l.paths.iter().enumerate() {
                g.add(p.raised(l, m, soft, k as f64 * 0.004, &place));
            }
        }
        // Seen from its own side.
        if let Some(q) = g.q.first()
            && g.face_normal(*q).dot(face) < 0.0
        {
            g = g.flipped();
        }
        g
    }
}

impl Words {
    /// The letters printed flat: every stroke a ribbon of a few quads.
    /// `put` places a point of the text, in heights from its middle.
    pub fn printed(&self, m: Mat, put: &dyn Fn(P2) -> V, face: V) -> Geo {
        let mut g = Geo::default();
        for (l, x) in &self.letters {
            for p in &l.paths {
                g.add(p.ribbon(l, m, &|q| put([q[0] + x - self.long / 2.0, q[1] - 0.5])));
            }
        }
        g.facing(face)
    }
}

impl Path {
    /// Its line with only the points where it has turned enough since the last.
    fn turned(&self, same: f64) -> Vec<P2> {
        let n = self.p.len();
        let way = |i: usize| unit(sub(self.p[i + 1], self.p[i]));
        let mut keep = vec![self.p[0]];
        let mut last = way(0);
        for i in 1..n - 1 {
            if dot(way(i), last) >= same {
                continue;
            }
            // Two round corners that all but touch share their point.
            let d = sub(self.p[i], keep[keep.len() - 1]);
            if self.sharp[i] || dot(d, d) > 1.5e-4 || keep.len() == 1 {
                keep.push(self.p[i]);
            }
            last = way(i);
        }
        keep.push(self.p[n - 1]);
        keep
    }

    /// Places on the left and on the right of the line `p`, `w` out from its
    /// middle, for every one of its points; they stay `e` within its ends and
    /// within the letter's foot and top. A corner that runs out past those is
    /// cut off flat: there are two for each of the `cut` points.
    fn flanks(&self, p: &[P2], cut: &Cut, w: f64, e: f64) -> Vec<[P2; 2]> {
        let n = p.len();
        let p = if self.closed { p.to_vec() } else { self.within(p, e) };
        let mut out: Vec<[P2; 2]> = Vec::with_capacity(n + 3);
        for i in 0..n {
            let way = |a: usize, b: usize| unit(sub(p[b], p[a]));
            let (a, b) = match (i, self.closed) {
                (0, true) => (way(n - 2, n - 1), way(0, 1)),
                (i, true) if i + 1 == n => (way(n - 2, n - 1), way(0, 1)),
                (0, false) => (way(0, 1), way(0, 1)),
                (i, false) if i + 1 == n => (way(n - 2, n - 1), way(n - 2, n - 1)),
                (i, _) => (way(i - 1, i), way(i, i + 1)),
            };
            let mid = unit([a[0] + b[0], a[1] + b[1]]);
            let far = w / dot(mid, a).max(0.2);
            let at = |s: f64| [p[i][0] - mid[1] * far * s, p[i][1] + mid[0] * far * s];
            if !cut.points[i] {
                out.push([at(1.0), at(-1.0)]);
                continue;
            }
            let pair = [1.0, -1.0].map(|s| {
                let m = at(s);
                let line = m[1].clamp(e, 1.0 - e);
                [a, b].map(|d| {
                    if line == m[1] || d[1].abs() < 1e-6 {
                        return [m[0], line];
                    }
                    let o = [p[i][0] - d[1] * w * s, p[i][1] + d[0] * w * s];
                    [o[0] + d[0] * (line - o[1]) / d[1], line]
                })
            });
            out.extend([0, 1].map(|k| [pair[0][k], pair[1][k]]));
        }
        // Slanting strokes run past the foot and the top, or out at the side:
        // there they end at a line, and `e` within it.
        let last = out.len() - 1;
        for (end, i, k) in [(0, 0, 1), (1, last, last - 1)] {
            let Some((on, into)) = cut.ends[end] else { continue };
            for s in 0..2 {
                let (a, b) = (out[i][s], out[k][s]);
                let far = |q: P2| dot(sub(q, on), into) - e;
                let t = (far(a) / (far(a) - far(b))).clamp(-1.0, 0.95);
                out[i][s] = [mix(a[0], b[0], t), mix(a[1], b[1], t)];
            }
        }
        out
    }

    /// The same points pushed together at both ends, so that they begin and end
    /// `e` along the line.
    fn within(&self, p: &[P2], e: f64) -> Vec<P2> {
        let long = |a: P2, b: P2| dot(sub(b, a), sub(b, a)).sqrt();
        let mut at = vec![0.0];
        for w in p.windows(2) {
            at.push(at[at.len() - 1] + long(w[0], w[1]));
        }
        let all = at[at.len() - 1];
        let e = e.min(all * 0.24);
        // Points up to twice as far in make room for the end.
        let to = |s: f64| if s < 2.0 * e { e + s / 2.0 } else { s };
        let last = p.len() - 1;
        (at.iter().enumerate())
            .map(|(i, s)| {
                let s = if *s < all / 2.0 { to(*s) } else { all - to(all - *s) };
                if s == at[i] {
                    return p[i];
                }
                let k = (1..last).find(|k| at[*k] >= s).unwrap_or(last);
                let t = (s - at[k - 1]) / (at[k] - at[k - 1]).max(1e-12);
                [mix(p[k - 1][0], p[k][0], t), mix(p[k - 1][1], p[k][1], t)]
            })
            .collect()
    }

    /// Where a stroke `w` wide on both sides runs out of the letter.
    fn cut(&self, l: &Letter, p: &[P2], w: f64) -> Cut {
        let n = p.len();
        let mut cut = Cut { points: vec![false; n], ends: [None; 2] };
        let all = self.flanks(p, &cut, w, 0.0);
        let past = |q: &P2| q[1] < -1e-6 || q[1] > 1.0 + 1e-6;
        cut.points = (0..n).map(|i| i > 0 && i + 1 < n && all[i].iter().any(past)).collect();
        if self.closed {
            return cut;
        }
        let all = self.flanks(p, &cut, w, 0.0);
        let last = all.len() - 1;
        cut.ends = [(0, 1), (last, last - 1)].map(|(i, k)| {
            // Each side back along its line to the foot or the top, and then
            // to the letter's side; a hair out there does not count.
            let ends = [0, 1].map(|s| {
                let (mut a, b) = (all[i][s], all[k][s]);
                let edge = a[1].clamp(0.0, 1.0);
                if (a[1] - edge).abs() > 1e-9 && (b[1] - a[1]).abs() > 1e-9 {
                    a = [mix(a[0], b[0], (edge - a[1]) / (b[1] - a[1])), edge];
                }
                let edge = a[0].clamp(0.0, l.wide);
                if (a[0] - edge).abs() > 0.15 * l.h && (b[0] - a[0]).abs() > 1e-9 {
                    a = [edge, mix(a[1], b[1], (edge - a[0]) / (b[0] - a[0]))];
                }
                a
            });
            let moved = (0..2).any(|s| dot(sub(ends[s], all[i][s]), sub(ends[s], all[i][s])) > 1e-12);
            let across = unit(sub(ends[1], ends[0]));
            let into = [-across[1], across[0]];
            let inside = sub(all[k][0], ends[0]);
            let into = if dot(into, inside) < 0.0 { [-into[0], -into[1]] } else { into };
            moved.then_some((ends[0], into))
        });
        cut
    }

    /// Lines beside it, each `w` out and `e` within, as rows of the same
    /// places along it. On the inner side of a narrow bend they meet and do not
    /// cross.
    fn lines(&self, l: &Letter, p: &[P2], rows: &[[f64; 2]]) -> Vec<Vec<[P2; 2]>> {
        let widest = rows.iter().fold(0.0f64, |a, r| a.max(r[0]));
        let cut = self.cut(l, p, widest);
        let mut all: Vec<Vec<[P2; 2]>> =
            rows.iter().map(|[w, e]| self.flanks(p, &cut, *w, *e)).collect();
        let n = all[0].len();
        let mut rings: Vec<Vec<V>> = (0..n)
            .map(|i| all.iter().flat_map(|r| r[i]).map(|q| v(q[0], q[1], 0.0)).collect())
            .collect();
        let of: Vec<usize> =
            (0..p.len()).flat_map(|i| std::iter::repeat_n(i, 1 + usize::from(cut.points[i]))).collect();
        let last = p.len() - 1;
        let ways: Vec<V> = (of.iter())
            .map(|i| {
                let way = |a: usize| unit(sub(p[a + 1], p[a]));
                let (a, b) = if self.closed && (*i == 0 || *i == last) {
                    (way(last - 1), way(0))
                } else {
                    (way(i.saturating_sub(1)), way((*i).min(last - 1)))
                };
                v(a[0] + b[0], a[1] + b[1], 0.0).unit()
            })
            .collect();
        // Two at one place stand a hair apart.
        for i in 1..n {
            if of[i] == of[i - 1] {
                for k in 0..rings[i].len() {
                    if (rings[i][k] - rings[i - 1][k]).len() < 1e-6 {
                        rings[i - 1][k] = rings[i - 1][k] - ways[i] * 0.0002;
                        rings[i][k] += ways[i] * 0.0002;
                    }
                }
            }
        }
        crate::mesh::unfolded(&mut rings, &ways, self.closed);
        for (i, r) in rings.iter().enumerate() {
            for (k, q) in r.iter().enumerate() {
                all[k / 2][i][k % 2] = [q.x, q.y];
            }
        }
        all
    }

    /// Its stroke as one row of quads, cut off flat at the letter's edges.
    fn ribbon(&self, l: &Letter, m: Mat, put: &dyn Fn(P2) -> V) -> Geo {
        let mut g = Geo::default();
        let p = self.turned(0.965);
        let sides = self.lines(l, &p, &[[l.h, 0.0]]).remove(0);
        let sides = [0, 1].map(|s| sides.iter().map(|r| r[s]).collect::<Vec<P2>>());
        let n = sides[0].len();
        // Long strokes bend along with what they are printed on.
        let mut rows: Vec<[P2; 2]> = vec![[sides[0][0], sides[1][0]]];
        for i in 1..n {
            let at = |k: usize, t: f64| {
                let (a, b) = (sides[k][i - 1], sides[k][i]);
                [mix(a[0], b[0], t), mix(a[1], b[1], t)]
            };
            let off =
                |k: usize| (put(at(k, 0.0)).lerp(put(at(k, 1.0)), 0.5) - put(at(k, 0.5))).len();
            let steps = (off(0).max(off(1)) / 0.0002).sqrt().ceil().clamp(1.0, 24.0) as usize;
            for s in 1..=steps {
                let t = s as f64 / steps as f64;
                rows.push([at(0, t), at(1, t)]);
            }
        }
        // Broad ones bend across as well: big words on a tank.
        let between = |r: &[P2; 2], t: f64| [mix(r[0][0], r[1][0], t), mix(r[0][1], r[1][1], t)];
        let bow = |r: &[P2; 2]| (put(r[0]).lerp(put(r[1]), 0.5) - put(between(r, 0.5))).len();
        let bow = rows.iter().map(bow).fold(0.0, f64::max);
        let across = (bow / 0.0002).sqrt().ceil().clamp(1.0, 8.0) as usize;
        let ids: Vec<Vec<u32>> = (rows.iter())
            .map(|r| {
                let point = |k: usize| between(r, k as f64 / across as f64);
                (0..=across).map(|k| g.vert(put(point(k)), point(k), 0)).collect()
            })
            .collect();
        for w in ids.windows(2) {
            for k in 0..across {
                g.quad([w[0][k], w[0][k + 1], w[1][k + 1], w[1][k]], m);
            }
        }
        g
    }
}

impl Path {
    /// Its stroke raised: flat on top, a bevel and a flank all round it, in
    /// rows that follow it. `sink`: by what share of the thickness it lies
    /// lower than the letter's first one.
    fn raised(
        &self,
        l: &Letter,
        m: Mat,
        soft: f64,
        sink: f64,
        put: &dyn Fn(P2, f64) -> V,
    ) -> Geo {
        // Down the bevel and the flank: how far out, how high.
        const ROWS: [(f64, f64); 5] =
            [(0.0, 1.0), (0.45, 0.955), (0.80, 0.84), (1.0, 0.66), (1.0, -0.12)];
        let high = (put([0.0, 1.0], 0.0) - put([0.0, 0.0], 0.0)).len();
        // Large ones are seen from close by.
        let p = self.turned(if high > 0.35 { 0.9925 } else { 0.967 });
        let bevel = l.h * 2.0 * soft;
        let rows = ROWS.map(|(out, _)| [l.h - bevel * (1.0 - out), bevel * (1.0 - out)]);
        let lines = self.lines(l, &p, &rows);
        let n = lines[0].len();
        // They bend along with what they stand on.
        let mut along: Vec<(usize, f64)> = vec![(0, 0.0)];
        let on = |r: usize, s: usize, (i, t): (usize, f64)| -> P2 {
            let (a, b) = (lines[r][i][s], lines[r][(i + 1).min(n - 1)][s]);
            [mix(a[0], b[0], t), mix(a[1], b[1], t)]
        };
        for i in 0..n - 1 {
            let off = |s: usize| {
                let [a, b, c] = [0.0, 1.0, 0.5].map(|t| put(on(4, s, (i, t)), 1.0));
                (a.lerp(b, 0.5) - c).len()
            };
            let steps = (off(0).max(off(1)) / 0.0002).sqrt().ceil().clamp(1.0, 24.0) as usize;
            along.extend((1..=steps).map(|k| (i, k as f64 / steps as f64)));
        }
        let across = {
            let bow = |at: &(usize, f64)| {
                let (a, b) = (on(0, 0, *at), on(0, 1, *at));
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                (put(a, 1.0).lerp(put(b, 1.0), 0.5) - put(mid, 1.0)).len()
            };
            let most = along.iter().map(bow).fold(0.0, f64::max);
            (most / 0.0002).sqrt().ceil().clamp(1.0, 8.0) as usize
        };
        let mut g = Geo::default();
        let mut place = |r: usize, at: (usize, f64), k: usize| -> u32 {
            let of = |r: usize| -> P2 {
                let (a, b, t) = (on(r, 0, at), on(r, 1, at), k as f64 / across as f64);
                [mix(a[0], b[0], t), mix(a[1], b[1], t)]
            };
            let q = of(r);
            // The flank goes straight down: in the picture it runs on outwards.
            let flat = if r == 4 { [0, 1].map(|c| 2.0 * q[c] - of(2)[c]) } else { q };
            g.vert(put(q, ROWS[r].1 - sink), flat, 0)
        };
        // Every place along it: over the top from left to right, then down
        // both sides; at an open end the lines run right across.
        let last = along.len() - 1;
        let ids: Vec<Vec<Vec<u32>>> = (along.iter().enumerate())
            .map(|(i, at)| {
                let end = !self.closed && (i == 0 || i == last);
                (0..ROWS.len())
                    .map(|r| {
                        let all = r == 0 || end;
                        (0..=across)
                            .map(|k| {
                                let here = all || k == 0 || k == across;
                                if here { place(r, *at, k) } else { u32::MAX }
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        for w in ids.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            for k in 0..across {
                g.quad([a[0][k], a[0][k + 1], b[0][k + 1], b[0][k]], m);
            }
            for r in 0..ROWS.len() - 1 {
                g.quad([a[r][0], b[r][0], b[r + 1][0], a[r + 1][0]], m);
                g.quad([a[r + 1][across], b[r + 1][across], b[r][across], a[r][across]], m);
            }
        }
        if !self.closed {
            let (a, b) = (&ids[0], &ids[last]);
            for r in 0..ROWS.len() - 1 {
                for k in 0..across {
                    g.quad([a[r][k], a[r + 1][k], a[r + 1][k + 1], a[r][k + 1]], m);
                    g.quad([b[r][k + 1], b[r + 1][k + 1], b[r + 1][k], b[r][k]], m);
                }
            }
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A raised letter has no face that lies folded over another.
    #[test]
    fn raised_letters_lie_open() {
        let mut bad = Vec::new();
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789&-./".chars() {
            for (bold, k) in [(0.145, 0.62), (0.11, 1.0), (0.17, 0.8), (0.22, 1.0), (0.2, 0.55)] {
                let w = set(&c.to_string(), bold, k, 0.13);
                let g = w
                    .raised(Mat::Paint, 0.24, &|q, up| v(q[0], q[1], up * 0.02), Z)
                    .metred()
                    .shaded(34.0);
                let folded = crate::folds::area(&g);
                // Bold and narrow, some close up: a hair of the letter may fold.
                if folded > 400.0 {
                    bad.push(format!("{c} at {bold} {k}: {folded:.0} mm2"));
                }
                if let Ok(dir) = std::env::var("BHIPPI_LETTERS") {
                    let mut t = String::new();
                    for p in &g.p {
                        t += &format!("v {} {} {}\n", p.x, p.y, p.z);
                    }
                    for q in &g.q {
                        t += &format!("f {} {} {} {}\n", q[0], q[1], q[2], q[3]);
                    }
                    let name = if c.is_alphanumeric() { c } else { '_' };
                    std::fs::write(format!("{dir}/{name}{bold}_{k}.txt"), t).unwrap();
                }
            }
        }
        assert!(bad.is_empty(), "{} folded:\n{}", bad.len(), bad.join("\n"));
    }
}
