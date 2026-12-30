//! Thin skins drawn by a few points: mudguards, shrouds, leg shields, tails.
//! And the mirror on its stalk.

use std::f64::consts::FRAC_PI_2;

use super::*;
use crate::parts::trim::mat;

/// How much each of the stops `t` counts at `x`, for a curve through all of
/// them that is smooth in its bend too, but has a crease at each of `cut`.
fn counts(t: &[f64], cut: &[usize], x: f64) -> Vec<f64> {
    let last = t.len() - 1;
    // The stretch between two creases that `x` lies in.
    let a = cut.iter().copied().filter(|c| *c < last && t[*c] <= x).max().unwrap_or(0);
    let b = cut.iter().copied().filter(|c| *c > a && *c < last).min().unwrap_or(last);
    let (s, n) = (&t[a..=b], b - a + 1);
    let mut out = vec![0.0; t.len()];
    let k = (1..n - 1).filter(|k| s[*k] <= x).max().unwrap_or(0);
    let h = s[k + 1] - s[k];
    let (p, q) = ((s[k + 1] - x) / h, (x - s[k]) / h);
    out[a + k] = p;
    out[a + k + 1] = q;
    if n < 3 {
        return out;
    }
    // The bend at every stop: at both ends that of its neighbour.
    let (cp, cq) = ((p.powi(3) - p) * h * h / 6.0, (q.powi(3) - q) * h * h / 6.0);
    let inner = n - 2;
    let step = |i: usize| s[i + 1] - s[i];
    let mut low = vec![0.0; inner];
    let mut mid = vec![0.0; inner];
    let mut up = vec![0.0; inner];
    for i in 0..inner {
        (low[i], up[i]) = (step(i), step(i + 1));
        mid[i] = 2.0 * (step(i) + step(i + 1));
    }
    mid[0] += low[0];
    mid[inner - 1] += up[inner - 1];
    for j in 0..n {
        let y = |i: usize| f64::from(i == j);
        let mut r: Vec<f64> = (0..inner)
            .map(|i| 6.0 * ((y(i + 2) - y(i + 1)) / step(i + 1) - (y(i + 1) - y(i)) / step(i)))
            .collect();
        let mut d = mid.clone();
        for i in 1..inner {
            let f = low[i] / d[i - 1];
            d[i] -= f * up[i - 1];
            r[i] -= f * r[i - 1];
        }
        for i in (0..inner).rev() {
            let next = if i + 1 < inner { up[i] * r[i + 1] } else { 0.0 };
            r[i] = (r[i] - next) / d[i];
        }
        let bend = |i: usize| r[i.clamp(1, inner) - 1];
        out[a + j] += cp * bend(k) + cq * bend(k + 1);
    }
    out
}

/// A smooth surface through rows of points.
struct Skin {
    p: Vec<Vec<V>>,
    /// Where the rows and the columns lie, in metres.
    at: [Vec<f64>; 2],
    cut: [Vec<usize>; 2],
}

impl Skin {
    fn new(p: Vec<Vec<V>>, cut: [Vec<usize>; 2]) -> Skin {
        let (nr, nc) = (p.len(), p[0].len());
        let mut rows = vec![0.0; nr];
        for r in 1..nr {
            let far: f64 = (0..nc).map(|c| (p[r][c] - p[r - 1][c]).len()).sum();
            rows[r] = rows[r - 1] + (far / nc as f64).max(1e-4);
        }
        let mut cols = vec![0.0; nc];
        for c in 1..nc {
            let far: f64 = (0..nr).map(|r| (p[r][c] - p[r][c - 1]).len()).sum();
            cols[c] = cols[c - 1] + (far / nr as f64).max(1e-4);
        }
        Skin { p, at: [rows, cols], cut }
    }
    fn size(&self) -> [f64; 2] {
        [0, 1].map(|k| self.at[k][self.at[k].len() - 1])
    }
    fn place(&self, u: f64, w: f64) -> V {
        let [a, b] = [(0, u), (1, w)].map(|(k, x)| counts(&self.at[k], &self.cut[k], x));
        let mut out = V::default();
        for (r, f) in a.iter().enumerate() {
            for (c, h) in b.iter().enumerate() {
                out += self.p[r][c] * (f * h);
            }
        }
        out
    }
    /// The same with the way its face looks.
    fn faced(&self, u: f64, w: f64) -> (V, V) {
        let e = 2e-4;
        let [lu, lw] = self.size();
        let d = |a: [f64; 2], b: [f64; 2]| self.place(b[0], b[1]) - self.place(a[0], a[1]);
        let du = d([(u - e).max(0.0), w], [(u + e).min(lu), w]);
        let dw = d([u, (w - e).max(0.0)], [u, (w + e).min(lw)]);
        (self.place(u, w), du.cross(dw).unit())
    }
    /// Even steps from crease to crease, about `q` long.
    fn stops(&self, k: usize, q: f64) -> Vec<f64> {
        let t = &self.at[k];
        let mut ends = vec![0];
        ends.extend(self.cut[k].iter().copied().filter(|c| *c > 0 && *c < t.len() - 1));
        ends.push(t.len() - 1);
        ends.sort_unstable();
        ends.dedup();
        let mut out = vec![0.0];
        for w in ends.windows(2) {
            let (a, b) = (t[w[0]], t[w[1]]);
            let n = (((b - a) / q).round() as usize).clamp(2, 160);
            out.extend((1..=n).map(|i| mix(a, b, i as f64 / n as f64)));
        }
        out
    }
}

pub(super) fn shell(s: &Shell) -> Result<Geo, String> {
    let (nr, nc) = (s.p.len(), s.p.first().map_or(0, Vec::len));
    if nr < 2 || nc < 2 || s.p.iter().any(|r| r.len() != nc) {
        return Err("a shell needs two rows or more, all with the same number of points".into());
    }
    let m = mat(&s.m)?;
    let inner = if s.inner.is_empty() { m } else { mat(&s.inner)? };
    let mut p: Vec<Vec<V>> = s.p.iter().map(|r| r.iter().map(|p| V::of(*p)).collect()).collect();
    let mut cut = s.cut.clone();
    cut.resize(2, Vec::new());
    let mut cut = [cut[0].clone(), cut[1].clone()];
    let mut round = s.round;
    if s.mid {
        // Its first column lies on the middle; the other half is its image.
        for r in &mut p {
            r[0].x = 0.0;
            let other: Vec<V> = r[1..].iter().rev().map(|p| p.mirrored()).collect();
            r.splice(0..0, other);
        }
        let mut both: Vec<usize> = Vec::new();
        for c in &cut[1] {
            both.extend([nc - 1 - c, nc - 1 + c]);
        }
        both.sort_unstable();
        both.dedup();
        cut[1] = both;
        round = [round[1], round[1], round[2], round[2]];
    }
    let skin = Skin::new(p, cut);
    let [lu, lw] = skin.size();
    let q = if s.q > 0.0 { s.q } else { (lu.min(lw) / 9.0).clamp(0.005, 0.012) };
    let (us, ws) = (skin.stops(0, q), skin.stops(1, q));
    let (nu, nw) = (us.len() - 1, ws.len() - 1);
    // Near a round corner the lines run round it.
    let bent = |u: f64, w: f64| -> (f64, f64) {
        let mut at = (u, w);
        for (k, (top, right)) in
            [(false, false), (false, true), (true, true), (true, false)].into_iter().enumerate()
        {
            let r = round[k].min(lu * 0.5).min(lw * 0.5);
            if r <= 0.0 {
                continue;
            }
            let a = 1.0 - if top { lu - u } else { u } / r;
            let b = 1.0 - if right { lw - w } else { w } / r;
            if a <= 0.0 || b <= 0.0 {
                continue;
            }
            let (x, y) = (a * (1.0 - b * b / 2.0).sqrt(), b * (1.0 - a * a / 2.0).sqrt());
            let (x, y) = ((1.0 - x) * r, (1.0 - y) * r);
            at = (if top { lu - x } else { x }, if right { lw - y } else { y });
        }
        at
    };
    let all: Vec<Vec<(V, V)>> = us
        .iter()
        .map(|u| {
            ws.iter()
                .map(|w| {
                    let (u, w) = bent(*u, *w);
                    skin.faced(u, w)
                })
                .collect()
        })
        .collect();
    // Which side is the outer one.
    let face = V::of(s.face);
    let sum: f64 = all.iter().flatten().map(|(_, n)| n.dot(face)).sum();
    let way = if sum < 0.0 { -1.0 } else { 1.0 };
    let t = s.thick;
    let mut g = grid(nw, nu, m, |i, j| all[j][i].0);
    let under = grid(nw, nu, inner, |i, j| all[j][i].0 - all[j][i].1 * (way * t));
    // Asked of one face and the skin at that very place: sides may hang straight down.
    let at = g.q[(nu / 2) * nw + nw / 2];
    let flip = g.face_normal(at).dot(all[nu / 2][nw / 2].1 * way) < 0.0;
    if flip {
        g = g.flipped();
    }
    g.add(if flip { under } else { under.flipped() });
    // Its edge, round over the thickness.
    let mut rim: Vec<(usize, usize)> = Vec::new();
    rim.extend((0..nw).map(|i| (0, i)));
    rim.extend((0..nu).map(|j| (j, nw)));
    rim.extend((0..nw).map(|i| (nu, nw - i)));
    rim.extend((0..nu).map(|j| (nu - j, 0)));
    let n = rim.len();
    let of = |k: usize| all[rim[k % n].0][rim[k % n].1];
    let edge = grid(n, 4, m, |i, j| {
        let ((p, up), (before, _), (after, _)) = (of(i), of(i + n - 1), of(i + 1));
        let out = (after - before).cross(up).unit();
        // Out is where the skin is not.
        let (r, c) = rim[i % n];
        let to = all[nu / 2][nw / 2].0;
        let near = all[r.clamp(1, nu - 1)][c.clamp(1, nw - 1)].0;
        let near = if (near - p).len() > 1e-6 { near } else { to };
        let out = if out.dot(near - p) > 0.0 { -out } else { out };
        let a = j as f64 / 4.0 * std::f64::consts::PI;
        p - up * (way * t * 0.5 * (1.0 - a.cos())) + out * (t * 0.5 * a.sin())
    });
    let e = edge.q[n + n / 2];
    let mid = e.iter().fold(V::default(), |a, i| a + edge.p[*i as usize]) * 0.25;
    let (at, up) = of(n / 2);
    let right = edge.face_normal(e).dot(mid - (at - up * (way * t * 0.5))) > 0.0;
    g.add(if right { edge } else { edge.flipped() });
    Ok(pair(g.shaded(s.soft), s.both))
}

pub(super) fn mirror(c: &Mirror) -> Result<Geo, String> {
    let m = mat(&c.m)?;
    let stalk = if c.m2.is_empty() { m } else { mat(&c.m2)? };
    let [w, h, deep] = c.size;
    let n = 48;
    // Drawn with its glass along +X, its height along Y.
    let ring = |x: f64, k: f64| -> Vec<V> {
        (oval(h * k, w * k, c.pow, n).iter())
            .map(|q| v(x, q[0], q[1] * (1.0 + c.drop * q[0] / h)))
            .collect()
    };
    let edge = |t: f64| 1.0 - 0.0016 * t / w.min(h);
    let shell: Vec<Vec<V>> = [
        (-0.0016, 0.945),
        (0.0012, 0.952),
        (0.0020, 0.972),
        (0.0012, 0.992),
        (-0.0020, 1.0),
        (-deep * 0.24, 0.985),
        (-deep * 0.48, 0.925),
        (-deep * 0.70, 0.815),
        (-deep * 0.87, 0.640),
        (-deep * 0.965, 0.420),
        (-deep * 0.993, 0.220),
        (-deep, 0.060),
    ]
    .iter()
    .map(|(x, k)| ring(*x, *k))
    .collect();
    let mut g = outward(loft(&shell, [false, true], m));
    let rows = 7;
    let glass = grid(n, rows, Mat::Mirror, |i, j| {
        let k = mix(0.948 * edge(1.0), 0.02, j as f64 / rows as f64);
        ring(-0.0014 + 0.0012 * (1.0 - k * k), k)[i % n]
    });
    g.add(glass.facing(X));
    let (at, dir) = (V::of(c.at), V::of(c.dir));
    let mut g = set(g, at, dir, Y);
    // The stalk, from its nut into the back of the shell.
    let mut line = vec![V::of(c.foot)];
    line.extend(c.by.iter().map(|p| V::of(*p)));
    line.push(at - dir.unit() * (deep * 0.70));
    let line = spline(&line, &[], false, 9);
    let r = c.r;
    g.add(outward(tube(&line, r, 16, stalk)));
    let first = (line[1] - line[0]).unit();
    let foot = [
        (-0.0010, 0.0002),
        (-0.0010, r * 1.9),
        (0.0010, r * 2.1),
        (0.0085, r * 2.1),
        (0.0095, r * 1.9),
        (0.0095, r * 0.9),
    ];
    g.add(set(lathe(&foot, 6, stalk), line[0], first, Z));
    let sleeve = [(0.0095, r * 1.7), (0.0180, r * 1.6), (0.0195, r * 1.3), (0.0195, r * 0.9)];
    g.add(set(lathe(&sleeve, 20, Mat::Rubber), line[0], first, Z));
    // A ball where it goes into the shell.
    let end = line[line.len() - 1];
    let way = (end - line[line.len() - 2]).unit();
    let ball: Vec<(f64, f64)> = (0..=8)
        .map(|k| f64::from(k) / 8.0 * FRAC_PI_2 * 2.0)
        .map(|a| (-r * 2.0 * a.cos(), (r * 2.0 * a.sin()).max(0.0002)))
        .collect();
    let back = end - way * (deep * 0.16 + r);
    g.add(set(lathe(&ball, 20, stalk), back, way, X));
    Ok(pair(g.shaded(42.0), c.both))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A curve through its stops, and a circle's part stays round.
    #[test]
    fn a_skin_goes_through_its_points() {
        let t = [0.0, 0.3, 1.0, 1.4, 2.0];
        for (i, x) in t.iter().enumerate() {
            for cut in [vec![], vec![2]] {
                let w = counts(&t, &cut, *x);
                for (j, k) in w.iter().enumerate() {
                    assert!((k - f64::from(i == j)).abs() < 1e-9, "{x}: {w:?}");
                }
            }
        }
        // A parabola is its own curve, also between the stops.
        for x in [0.1, 0.5, 1.2, 1.9] {
            let y: f64 = counts(&t, &[], x).iter().zip(&t).map(|(k, t)| k * t * t).sum();
            assert!((y - x * x).abs() < 0.02, "at {x}: {y}");
            let sum: f64 = counts(&t, &[], x).iter().sum();
            assert!((sum - 1.0).abs() < 1e-9);
        }
    }

    /// Its outer side looks where it is told, and nothing of it is open.
    #[test]
    fn a_shell_is_shut_and_looks_out() {
        let s: Shell = serde_json::from_str(
            r#"{"p":[[[0,0.9,0.4],[0.1,0.88,0.4],[0.14,0.8,0.4]],
                [[0,0.95,0.1],[0.1,0.93,0.1],[0.15,0.8,0.1]],
                [[0,0.9,-0.3],[0.09,0.88,-0.3],[0.12,0.8,-0.3]]],
                "mid":true,"round":[0,0.05,0.05,0]}"#,
        )
        .unwrap();
        let g = shell(&s).unwrap();
        let mut up = 0.0;
        let mut open: std::collections::HashMap<[i64; 6], i32> = std::collections::HashMap::new();
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 1e6).round() as i64);
        for q in &g.q {
            let n = g.face_normal(*q);
            let c = q.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
            up += n.dot(c - v(0.0, 0.7, 0.0));
            for k in 0..4 {
                let (a, b) = (key(g.p[q[k] as usize]), key(g.p[q[(k + 1) % 4] as usize]));
                if a == b {
                    continue;
                }
                let (a, b, s) = if a < b { (a, b, 1) } else { (b, a, -1) };
                *open.entry([a[0], a[1], a[2], b[0], b[1], b[2]]).or_default() += s;
            }
        }
        assert!(open.values().all(|n| *n == 0), "it has open edges, or faces turned over");
        assert!(up > 0.0);
    }

    #[test]
    fn a_shell_with_upright_sides_shows_its_outer_side() {
        // Its sides hang down and a little inwards, with an even and an odd number of quads.
        for q in [0.05, 0.06, 0.07, 0.08] {
            let s: Shell = serde_json::from_str(&format!(
                r#"{{"p":[[[0,1.7,-0.4],[0.35,1.6,-0.4],[0.48,1.3,-0.4],[0.46,1.0,-0.4]],
                    [[0,1.6,-1.8],[0.4,1.5,-1.8],[0.54,1.25,-1.8],[0.52,1.0,-1.8]]],
                    "mid":true,"m":"paint","inner":"dark","q":{q}}}"#
            ))
            .unwrap();
            let g = shell(&s).unwrap();
            let paint = mat("paint").unwrap();
            for (k, f) in g.q.iter().enumerate().filter(|(k, _)| g.m[*k] == paint) {
                let c = f.iter().fold(V::default(), |a, i| a + g.p[*i as usize]) * 0.25;
                let n = g.face_normal(*f);
                let out = n.dot(c - v(0.0, 1.0, c.z));
                assert!(out > -0.02, "face {k} at {q} looks inwards: {out}");
            }
        }
    }
}
