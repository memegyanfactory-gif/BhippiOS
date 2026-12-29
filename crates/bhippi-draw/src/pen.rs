//! Pen lines: lines whose width changes along their way, as ink from a nib.

use std::f32::consts::PI;

use tiny_skia::{Path, PathBuilder};

use crate::parts::between;
use crate::shape::rows_at;

type P = [f32; 2];

/// Two pieces that turn by less than this share one edge; its cosine.
const SOFT: f32 = 0.966;
/// A line is at least this many pixels wide where it is seen at all: a
/// thinner one would come out in dashes.
const THIN: f32 = 0.3;
/// Steps from one given width to the next.
const STEPS: usize = 16;

/// What a pen line covers, as a shape to be filled when it is drawn at
/// `scale`. The widths are spread evenly over the way and go over into each
/// other without a step.
pub fn ink(path: &Path, widths: &[f32], scale: f32) -> Option<Path> {
    let keys: Vec<(f32, f32)> = widths.iter().enumerate().map(|(i, w)| (i as f32, *w)).collect();
    let mut b = PathBuilder::new();
    for (points, closed) in rows_at(path, scale) {
        one(&mut b, &points, closed, &keys, scale.max(0.01));
    }
    b.finish()
}

fn far(a: P, b: P) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn one(b: &mut PathBuilder, points: &[P], closed: bool, keys: &[(f32, f32)], scale: f32) {
    // Two points in one place say nothing about the way.
    let mut way: Vec<P> = Vec::with_capacity(points.len() + 1);
    for p in points.iter().chain(points.first().filter(|_| closed)) {
        if way.last().is_none_or(|l| far(*l, *p) > 1e-4) {
            way.push(*p);
        }
    }
    let long: f32 = way.windows(2).map(|w| far(w[0], w[1])).sum();
    let last = keys.len().saturating_sub(1);
    let half = |at: f32| {
        let wide = between(keys, at / long * last as f32, None);
        // Where it is meant to be gone it is gone.
        let gone = keys.iter().any(|k| k.1 > 0.0) && wide <= 0.0 && at > 0.0 && at < long;
        if gone { 0.0 } else { wide.max(THIN / scale) / 2.0 }
    };
    if way.len() < 2 {
        let (Some(p), Some(k)) = (points.first(), keys.first()) else { return };
        return disc(b, *p, k.1.max(THIN / scale) / 2.0, scale);
    }
    // Between two widths a straight piece needs steps too.
    let step = long / (STEPS * last.max(1)) as f32;
    let (mut line, mut at) = (vec![way[0]], 0.0);
    let mut wide = vec![half(0.0)];
    for w in way.windows(2) {
        let l = far(w[0], w[1]);
        let n = if last == 0 { 1 } else { (l / step).ceil().max(1.0) as usize };
        for k in 1..=n {
            let t = k as f32 / n as f32;
            line.push([0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t));
            wide.push(half((at + l * t).min(long)));
        }
        at += l;
    }
    let ways: Vec<(P, f32)> = line
        .windows(2)
        .map(|w| {
            let l = far(w[0], w[1]);
            ([(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l], l)
        })
        .collect();
    let n = ways.len();
    let side = |d: P| [-d[1], d[0]];
    // The edge two pieces share, where the way turns only a little.
    let shared: Vec<Option<P>> = (0..=n)
        .map(|i| {
            let before = if i > 0 { i - 1 } else { closed.then_some(n - 1)? };
            let after = if i < n { i } else { closed.then_some(0)? };
            let ((p, l1), (q, l2)) = (ways[before], ways[after]);
            let cos = p[0] * q[0] + p[1] * q[1];
            let back = wide[i] * ((1.0 - cos) / (1.0 + cos).max(1e-3)).max(0.0).sqrt();
            let sum = [p[0] + q[0], p[1] + q[1]];
            let l = sum[0].hypot(sum[1]);
            (cos > SOFT && back < l1.min(l2) / 2.0).then(|| side([sum[0] / l, sum[1] / l]))
        })
        .collect();
    for i in 0..n {
        let own = side(ways[i].0);
        let (a, c) = (shared[i].unwrap_or(own), shared[i + 1].unwrap_or(own));
        let (p, q, r, s) = (line[i], line[i + 1], wide[i], wide[i + 1]);
        if r <= 0.0 && s <= 0.0 {
            continue;
        }
        b.move_to(p[0] + a[0] * r, p[1] + a[1] * r);
        b.line_to(q[0] + c[0] * s, q[1] + c[1] * s);
        b.line_to(q[0] - c[0] * s, q[1] - c[1] * s);
        b.line_to(p[0] - a[0] * r, p[1] - a[1] * r);
        b.close();
    }
    for (i, _) in shared.iter().enumerate().filter(|(i, s)| s.is_none() && wide[*i] > 0.0) {
        disc(b, line[i], wide[i], scale);
    }
}

/// A round end, turning the same way as the pieces do.
fn disc(b: &mut PathBuilder, c: P, r: f32, scale: f32) {
    let n = (PI / (1.0 - 0.03 / (r * scale)).clamp(-1.0, 0.9999).acos()).ceil().clamp(8.0, 96.0);
    for i in 0..n as usize {
        let (s, k) = (-(i as f32) / n * 2.0 * PI).sin_cos();
        let (x, y) = (c[0] + r * k, c[1] + r * s);
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    b.close();
}
