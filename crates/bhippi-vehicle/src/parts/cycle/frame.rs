//! What carries: welded tubes, beams, forks, springs.

use std::f64::consts::TAU;

use super::*;
use crate::parts::trim::mat;

/// A smooth line through points, or a straight one.
pub(super) fn path(p: &[P3], lin: bool, per: usize) -> Vec<V> {
    let q: Vec<V> = p.iter().map(|a| V::of(*a)).collect();
    if lin || q.len() < 3 { q } else { spline(&q, &[], false, per) }
}

/// One tube, its middle line and its radii.
struct Pipework {
    line: Line,
    side: Vec<V>,
    r: P2,
    flat: f64,
    m: Mat,
}

impl Pipework {
    fn r_at(&self, s: f64) -> f64 {
        mix(self.r[0], self.r[1], s / self.line.length().max(1e-9))
    }
    /// The two ways across it at a place, the first one level where it begins
    /// and carried along from there: a steep tube does not twist.
    fn across(&self, s: f64) -> (V, V) {
        let t = self.line.tangent(s);
        let i = self.line.at.partition_point(|a| *a <= s).clamp(1, self.side.len()) - 1;
        let a = (self.side[i] - t * self.side[i].dot(t)).unit();
        (a, t.cross(a))
    }
    /// For each point of a line which way is across it.
    fn sides(line: &Line) -> Vec<V> {
        let t = line.tangent(0.0);
        let level = Y.cross(t);
        let mut last = if level.len() > 0.3 { level } else { X };
        (line.at.iter())
            .map(|s| {
                let t = line.tangent(*s);
                last = (last - t * last.dot(t)).unit();
                last
            })
            .collect()
    }
    /// The skin at an angle.
    fn skin(&self, s: f64, a: f64) -> V {
        let (x, y) = self.across(s);
        let r = self.r_at(s);
        self.line.along(s) + x * (r * a.cos() * (1.0 - self.flat)) + y * (r * a.sin())
    }
    fn made(&self, n: usize) -> Geo {
        let mut stops = vec![0.0];
        // Fine where it bends.
        let long = self.line.length();
        stops.extend(self.line.stops(0.0006, 0.09, 0.012).into_iter().skip(1));
        let rings: Vec<Vec<V>> = stops
            .iter()
            .map(|t| (0..n).map(|i| self.skin(t * long, i as f64 / n as f64 * TAU)).collect())
            .collect();
        outward(loft(&rings, [true, true], self.m))
    }
}

pub(super) fn frame(f: &Frame) -> Result<Geo, String> {
    let m = mat(&f.m)?;
    let weld_m = if f.weld_m.is_empty() { m } else { mat(&f.weld_m)? };
    let mut all: Vec<(Pipework, bool)> = Vec::new();
    for t in &f.tubes {
        if t.p.len() < 2 || t.r <= 0.0 {
            return Err("a tube needs two points or more and a radius".into());
        }
        let line = Line::new(path(&t.p, t.lin, 6));
        let r2 = if t.r2 > 0.0 { t.r2 } else { t.r };
        let own = if t.m.is_empty() { m } else { mat(&t.m)? };
        let side = Pipework::sides(&line);
        all.push((Pipework { line, side, r: [t.r, r2], flat: t.flat, m: own }, t.both));
    }
    let mut g = Geo::default();
    for (i, (t, both)) in all.iter().enumerate() {
        let mut one = t.made(f.n);
        for end in [0.0, 1.0] {
            if f.weld <= 0.0 {
                break;
            }
            // The tube it is let into there: the nearest one it reaches.
            let long = t.line.length();
            let tip = t.line.along(end * long);
            let into = (all.iter().enumerate())
                .filter(|(k, _)| *k != i)
                .flat_map(|(_, (o, twin))| {
                    let far = |p: V| {
                        let (s, d) = o.line.nearest(p);
                        (d / o.r_at(s), o)
                    };
                    let there = far(tip);
                    let (d, _) = far(tip.mirrored());
                    [(there.0, o, false), (if *twin { d } else { f64::MAX }, o, true)]
                })
                .filter(|(d, ..)| *d < 0.98)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, o, twin)) = into else { continue };
            if let Some(bead) = bead(t, end, o, twin, f.weld, weld_m) {
                one.add(bead);
            }
        }
        g.add(pair(one, *both));
    }
    Ok(g.shaded(38.0))
}

/// The weld where a tube's skin comes out of another one.
fn bead(t: &Pipework, end: f64, o: &Pipework, twin: bool, w: f64, m: Mat) -> Option<Geo> {
    let long = t.line.length();
    let r = t.r_at(end * long);
    let n = ((TAU * r / 0.0021).round() as usize / 4 * 4).clamp(24, 96);
    let out = |p: V| -> bool {
        let p = if twin { p.mirrored() } else { p };
        let (s, d) = o.line.nearest(p);
        d >= o.r_at(s)
    };
    let mut ring = Vec::with_capacity(n);
    for i in 0..n {
        let a = i as f64 / n as f64 * TAU;
        let mut found = None;
        let most = (o.r[0].max(o.r[1]) * 6.0).min(long * 0.6);
        let steps = (most / 0.0008) as usize;
        for k in 0..steps {
            let s = k as f64 * 0.0008;
            let s = if end > 0.5 { long - s } else { s };
            if out(t.skin(s, a)) {
                found = Some(s);
                break;
            }
        }
        // It never comes out: two tubes side by side.
        let s = found?;
        let p = t.skin(s, a);
        ring.push((p, (p - t.line.along(s)).unit()));
    }
    let at: Vec<V> = ring.iter().map(|q| q.0).collect();
    let up: Vec<V> = ring.iter().map(|q| q.1).collect();
    // Laid down drop by drop.
    let k = 6;
    let g = grid(n, k, m, |i, j| {
        let i = i % n;
        let (a, b) = (at[(i + n - 1) % n], at[(i + 1) % n]);
        let t = (b - a).unit();
        let u = (up[i] - t * up[i].dot(t)).unit();
        let side = t.cross(u);
        let drop = if i.is_multiple_of(2) { 1.0 } else { 0.80 };
        let c = (j % k) as f64 / k as f64 * TAU;
        at[i] + side * (w * 1.25 * drop * c.cos()) + u * (w * 0.72 * drop * c.sin())
    });
    Some(outward(g))
}

pub(super) fn beam(b: &Beam) -> Result<Geo, String> {
    if b.p.len() < 2 || b.s.len() < 2 {
        return Err("a beam needs points `p` and their widths and heights `s`".into());
    }
    let line = path(&b.p, b.lin, 6);
    let last = (b.s.len() - 1) as f64;
    let g = swept(
        &line,
        V::of(b.up),
        |t| {
            let at = |k: usize| {
                let stops: Vec<(f64, f64)> =
                    b.s.iter().enumerate().map(|(i, s)| (i as f64 / last, s[k])).collect();
                through(&stops, t)
            };
            let (w, h) = (at(0), at(1));
            plate(w, h, b.r.min(w * 0.48).min(h * 0.48), 4)
        },
        mat(&b.m)?,
    );
    Ok(pair(g.shaded(40.0), b.both))
}

pub(super) fn fork(f: &Fork) -> Result<Geo, String> {
    let (m, m2) = (mat(&f.m)?, mat(&f.m2)?);
    let (clamp, foot_m, cap_m) = (mat(&f.clamp_m)?, mat(&f.foot_m)?, mat(&f.cap_m)?);
    let (top, axle) = (V::of(f.top), V::of(f.foot));
    // The legs' way down; the axle stands before it.
    let d = v(0.0, axle.y - top.y, axle.z - top.z);
    let far = d.len();
    let lead = f.lead.min(far * 0.4);
    let tilt = (lead / far).asin();
    let down = turn(d.unit(), X, -tilt);
    let down = if (turn(d.unit(), X, tilt)).z < down.z { turn(d.unit(), X, tilt) } else { down };
    let front = {
        let k = X.cross(down);
        if k.z > 0.0 { k } else { -k }
    };
    let long = (far * far - lead * lead).sqrt();
    let (rb, rs) = (f.r[0], f.r[1]);
    let usd = match f.style.as_str() {
        "usd" => true,
        "tele" => false,
        other => return Err(format!("no fork {other}; there are: usd, tele")),
    };
    let mut leg = Geo::default();
    // Along the leg: x is the way down from its top.
    let put = |g: Geo| set(g, top, down, front);
    let end = long - 0.004;
    if usd {
        let l = f.long;
        let tube = [
            (0.0, rb - 0.0035),
            (0.0, rb - 0.0006),
            (0.0010, rb),
            (l - 0.022, rb),
            (l - 0.020, rb + 0.0022),
            (l - 0.002, rb + 0.0022),
            (l, rb + 0.0008),
            (l + 0.0015, rs + 0.0030),
            (l + 0.0060, rs + 0.0016),
            (l + 0.0068, rs + 0.0002),
        ];
        leg.add(put(lathe(&tube, 40, m)));
        leg.add(put(lathe(&[(l, rs), (end - 0.040, rs)], 36, m2)));
    } else {
        let l = end - f.long;
        leg.add(put(lathe(
            &[(0.0, rs - 0.0030), (0.0, rs - 0.0006), (0.0010, rs), (l + 0.01, rs)],
            36,
            m2,
        )));
        let tube = [
            (l - 0.0120, rs + 0.0002),
            (l - 0.0112, rs + 0.0030),
            (l - 0.0030, rb - 0.0004),
            (l - 0.0020, rb + 0.0012),
            (l + 0.0080, rb + 0.0012),
            (l + 0.0092, rb),
            (l + f.long * 0.55, rb),
            (l + f.long * 0.62, rb * 0.955),
            (end - 0.050, rb * 0.95),
            (end - 0.020, rb * 0.92),
        ];
        leg.add(put(lathe(&tube, 40, m)));
        let seal =
            [(l - 0.0200, rs + 0.0004), (l - 0.0190, rs + 0.0050), (l - 0.0100, rs + 0.0062)];
        leg.add(put(lathe(&seal, 36, Mat::Rubber)));
        if f.boots {
            let from = f.clamps[1] + 0.022;
            let n = 15;
            let mut p =
                vec![(from - 0.012, rs + 0.0012), (from - 0.011, rs + 0.0060), (from, rs + 0.0060)];
            for i in 0..=n * 2 {
                let s = mix(from + 0.002, l - 0.012, i as f64 / (n * 2) as f64);
                p.push((s, if i % 2 == 0 { rs + 0.0050 } else { rb + 0.0055 }));
            }
            p.extend([(l - 0.010, rb + 0.0020), (l + 0.004, rb + 0.0020), (l + 0.005, rb)]);
            leg.add(put(lathe(&p, 36, Mat::Rubber)));
        }
        if !f.cans.is_empty() {
            let (a, b) = (f.clamps[0] + 0.012, f.clamps[1] - 0.018);
            let r = rb + 0.0050;
            let p = [
                (a, rs + 0.0010),
                (a, r - 0.0016),
                (a + 0.0016, r),
                (b - 0.0016, r),
                (b, r - 0.0016),
                (b, rs + 0.0010),
            ];
            leg.add(put(lathe(&p, 40, mat(&f.cans)?)));
        }
    }
    // The cap on top, with a hexagon and its adjuster.
    let r = if usd { rb } else { rs };
    let cap = [(-0.0002, r * 0.94), (-0.0040, r * 0.92), (-0.0048, r * 0.84), (-0.0048, r * 0.50)];
    leg.add(put(lathe(&cap, 36, cap_m).flipped()));
    let hex = [(-0.0048, r * 0.66), (-0.0118, r * 0.66), (-0.0126, r * 0.58), (-0.0126, 0.0002)];
    leg.add(put(lathe(&hex, 6, cap_m).flipped()));
    let knob = [(-0.0126, r * 0.26), (-0.0170, r * 0.26), (-0.0178, r * 0.20), (-0.0178, 0.0002)];
    leg.add(put(lathe(&knob, 16, Mat::Satin).flipped()));
    // The foot: from the thin tube forward to the axle's clamp.
    let line = top + down * (end - 0.064);
    let knee = top + down * (end - 0.018);
    let start = if usd { rs + 0.0060 } else { rb * 0.955 };
    let round = |c: V, w: f64, l: f64, p: f64| -> Vec<V> {
        oval(w * 2.0, l * 2.0, p, 24).iter().map(|q| c + X * q[0] + front * q[1]).collect()
    };
    let rings = vec![
        round(line - down * 0.004, start * 0.90, start * 0.90, 2.0),
        round(line, start, start, 2.0),
        round(line + down * 0.016, start, start * 1.02, 2.1),
        round(knee, start * 0.94, start * 1.12, 2.4),
        round(knee.lerp(axle, 0.55) + down * 0.004, start * 0.86, start * 1.05, 2.8),
        round(axle + down * 0.006, start * 0.80, start * 0.94, 3.0),
        round(axle + down * 0.024, start * 0.74, start * 0.72, 2.8),
        round(axle + down * 0.030, start * 0.55, start * 0.50, 2.4),
    ];
    leg.add(outward(loft(&rings, [true, true], foot_m)));
    let wide = start * 0.88;
    let eye = [
        (-wide, 0.0002),
        (-wide, 0.0165),
        (-wide + 0.0015, 0.0185),
        (wide - 0.0015, 0.0185),
        (wide, 0.0165),
        (wide, 0.0002),
    ];
    leg.add(lathe(&eye, 32, foot_m).at(axle));
    leg.add(set(nut(0.0105, Mat::Steel), axle + X * wide, X, front));
    // Two screws that hold the axle, on the flat of the foot above it.
    for (t, up) in [(0.36, 0.0), (0.0, 0.007)] {
        let at = knee.lerp(axle, t) - down * up;
        leg.add(set(allen(0.0042, Mat::Steel), at + X * (start * 0.88), X, front));
    }
    if f.eyes > 0.0 {
        // Two lugs behind for the caliper.
        for k in [0.0, 1.0] {
            let at =
                axle - down * mix(f.eyes * 0.62, f.eyes * 1.10, k) - front * (start * 0.95 + 0.010);
            let lug = swept(
                &[at + front * 0.030, at - front * 0.004],
                X,
                |_| plate(0.020, 0.016, 0.005, 3),
                foot_m,
            );
            leg.add(lug.at(X * (-start * 0.35)));
            leg.add(set(
                allen(0.0055, Mat::Steel),
                at - front * 0.004 - X * (start * 0.35),
                -front,
                X,
            ));
        }
    }
    let mut g = leg.both();
    // The clamps with the stem between them.
    let stem = |s: f64| v(0.0, top.y, top.z) + down * s - front * f.stem;
    for (k, s) in f.clamps.iter().enumerate() {
        let high = if k == 0 { 0.020 } else { 0.030 };
        let held = if usd { rb } else { rs };
        let ring = [
            (s - high / 2.0, held - 0.001),
            (s - high / 2.0, held + 0.0085),
            (s - high / 2.0 + 0.0014, held + 0.0100),
            (s + high / 2.0 - 0.0014, held + 0.0100),
            (s + high / 2.0, held + 0.0085),
            (s + high / 2.0, held - 0.001),
        ];
        let one = put(lathe(&ring, 40, clamp));
        g.add(one.both());
        let n = 16;
        let rings: Vec<Vec<V>> = (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64 * 2.0 - 1.0;
                let back = f.stem * (1.0 - t.abs().powf(1.7));
                let c = v(top.x * t * 0.93, top.y, top.z) + down * *s - front * back;
                let deep = mix(0.052, 0.036, t.abs().powf(1.4));
                let thick = high * mix(0.92, 0.80, (t.abs() * 1.0).min(1.0));
                plate(deep, thick, 0.0055, 3)
                    .iter()
                    .map(|q| c + front * q[0] + down * q[1])
                    .collect()
            })
            .collect();
        g.add(outward(loft(&rings, [true, true], clamp)));
        for x in [1.0, -1.0] {
            let at =
                v(x * (top.x - held * 0.2), top.y, top.z) + down * *s - front * (held + 0.0100);
            g.add(set(allen(0.0048, Mat::Steel), at, -front, X));
        }
    }
    let (a, b) = (stem(f.clamps[0]), stem(f.clamps[1]));
    let up = (a - b).unit();
    let span = (a - b).len();
    g.add(set(lathe(&[(0.0, 0.0150), (span, 0.0150)], 28, Mat::Steel), b, up, front));
    g.add(set(nut(0.0150, Mat::Satin), a + up * 0.0100, up, front));
    g.add(set(nut(0.0130, Mat::Satin), b - up * 0.0150, -up, front));
    Ok(g.shaded(38.0))
}

pub(super) fn shock(s: &Shock) -> Result<Geo, String> {
    let (m, m2) = (mat(&s.m)?, mat(&s.m2)?);
    let (a, b) = (V::of(s.a), V::of(s.b));
    let long = (b - a).len();
    let dir = (b - a).unit();
    if long < 0.05 {
        return Err("a damper's two eyes lie too close together".into());
    }
    let put = |g: Geo| set(g, a, dir, X);
    let mut g = Geo::default();
    let (s0, s1) = (s.span[0] * long, s.span[1] * long);
    let r = s.r;
    // The body above, with its thread and the ring that sets the spring.
    let body = [
        (0.018, r * 0.42),
        (0.022, r * 0.66),
        (s0 - 0.014, r * 0.66),
        (s0 - 0.013, r * 1.02),
        (s0 - 0.006, r * 1.06),
        (s0 - 0.005, r * 0.98),
        (s0 - 0.004, r * 1.16),
        (s0 + 0.001, r * 1.16),
        (s0 + 0.002, r * 0.72),
        (mix(s0, s1, 0.62), r * 0.70),
        (mix(s0, s1, 0.63), r * 0.60),
        (mix(s0, s1, 0.64), r * 0.24),
    ];
    g.add(put(lathe(&body, 32, m2)));
    let rod = [(mix(s0, s1, 0.6), r * 0.22), (s1, r * 0.22)];
    g.add(put(lathe(&rod, 20, Mat::Chrome)));
    let stop = [(s1 - 0.026, r * 0.24), (s1 - 0.024, r * 0.50), (s1 - 0.004, r * 0.56)];
    g.add(put(lathe(&stop, 24, Mat::Rubber)));
    let seat = [
        (s1 - 0.001, r * 0.30),
        (s1 - 0.001, r * 1.14),
        (s1 + 0.004, r * 1.14),
        (s1 + 0.007, r * 0.90),
        (s1 + 0.012, r * 0.46),
        (long - 0.014, r * 0.42),
    ];
    g.add(put(lathe(&seat, 32, m2)));
    // Both eyes, with rubber and a bolt through each.
    for (c, _) in [(a, 0), (b, 1)] {
        let (e, w) = ((r * 0.60).clamp(0.011, 0.019), 0.015);
        let eye = [(-w, e * 0.5), (-w, e), (w, e), (w, e * 0.5)];
        g.add(lathe(&eye, 28, m2).at(c));
        for x in [1.0, -1.0] {
            let one = set(
                lathe(&[(0.0, e * 0.72), (0.0016, e * 0.70), (0.0018, 0.0002)], 24, Mat::Rubber),
                c + X * (x * w),
                X * x,
                Y,
            );
            g.add(one);
            g.add(set(nut(e * 0.36, Mat::Steel), c + X * (x * (w + 0.0016)), X * x, Y));
        }
    }
    // The spring: its last rounds lie flat.
    let turns = s.coils;
    let n = (turns * 18.0) as usize;
    let wire = s.wire;
    let (x0, x1) = (s0 + 0.001 + wire, s1 - 0.001 - wire);
    let q = 0.8 / turns;
    let open = |t: f64| smooth(q * 0.6, q * 1.5, t) * smooth(q * 0.6, q * 1.5, 1.0 - t);
    let sum: f64 = (0..n).map(|i| open((i as f64 + 0.5) / n as f64)).sum::<f64>() / n as f64;
    let shut = wire * 2.05 * turns;
    let wide = ((x1 - x0) - shut * (1.0 - sum)) / sum.max(1e-6);
    let mut x = x0;
    let line: Vec<V> = (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let a = t * turns * TAU;
            let p = v(x, r * a.cos(), r * a.sin());
            x += mix(shut, wide, open(t + 0.5 / n as f64)) / n as f64;
            p
        })
        .collect();
    let ups: Vec<V> = line.iter().map(|p| v(0.0, p.y, p.z).unit()).collect();
    let ring: Vec<[f64; 2]> = oval(wire * 2.0, wire * 2.0, 2.0, 10);
    g.add(put(sweep(&line, Some(&ups), &ring, m)));
    if s.tank.abs() > 0.0 {
        let w = r * 0.62;
        let p = [
            (0.0, 0.0002),
            (0.0, w * 0.86),
            (0.004, w),
            (0.105, w),
            (0.109, w * 0.86),
            (0.109, w * 0.40),
            (0.104, 0.0002),
        ];
        let at = a + X * s.tank + dir * 0.006;
        g.add(set(lathe(&p, 28, m2), at, dir, X));
        let neck =
            swept(&[a + dir * 0.020, at + dir * 0.020], dir, |_| plate(0.018, 0.018, 0.006, 3), m2);
        g.add(neck);
    }
    Ok(pair(g.shaded(38.0), s.both))
}
