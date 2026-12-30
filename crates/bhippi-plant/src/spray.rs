//! Whole shoots with their leaves as one picture with holes. What hides in a
//! crown and what is far away is made of these, drawn from the same leaves
//! that stand as surfaces where one can walk up to them.

use crate::dress::Dress;
use crate::grow::Shoot;
use crate::leaf::{Blade, SEASONS, Stand, blade};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::{LeafSpec, P2};

/// Of a cell of the picture, what the shoot fills.
pub const FILL: f64 = 0.94;
/// Dots taken for one of the picture, to each side.
const FINE: usize = 3;

pub struct Spray {
    pub color: Vec<u8>,
    pub normal: Vec<u8>,
    /// What a cell shows: metres to each side of the shoot, and along it.
    pub x: f64,
    pub y: P2,
    pub leaves: usize,
}

#[derive(Clone, Copy)]
struct Dot {
    z: f32,
    uv: [f32; 2],
    n: [f32; 3],
    twig: bool,
}

/// How many pictures of a shoot lie beside one another.
pub const LOOKS: usize = 4;

const NONE: Dot = Dot { z: f32::MIN, uv: [0.0; 2], n: [0.0; 3], twig: false };

/// Draws one shoot of each look. `d` dresses for summer; the other seasons
/// take the same leaves in their own colours.
pub fn draw(d: &Dress<'_>, leaf: &Picture, twig: [f64; 3], cell: usize) -> Result<Spray, String> {
    let long = d.o.shoot;
    let mut leaves = 0;
    let many: Vec<[Mesh; 2]> = (0..LOOKS)
        .map(|k| {
            let mut rng = Rng::part(d.s.seed, 40 + k as u64);
            let sh = Shoot {
                dir: Y,
                out: v(0.0, 0.0, 1.0),
                long,
                seen: 0.95 - 0.27 * k as f64,
                ..Shoot::default()
            };
            let (mut m, mut wood) = (Mesh::default(), Mesh::default());
            leaves += d.shoot(&sh, v(0.0, 0.0, 1.0), &mut m, &mut wood, &mut rng);
            [m, wood]
        })
        .collect();
    let all = || many.iter().flatten().flat_map(|m| &m.p);
    let x = all().fold(1e-4f64, |a, p| a.max(p.x.abs()));
    let y = all().fold([f64::MAX, f64::MIN], |a, p| [a[0].min(p.y), a[1].max(p.y)]);
    let side = cell * FINE;
    let drawn: Vec<Vec<Dot>> = many.iter().map(|m| lay(m, x, y, side)).collect();
    let [color, normal] = picture(&drawn, x, leaf, twig, cell, 1.0)?;
    Ok(Spray { color, normal, x, y, leaves: leaves / LOOKS })
}

/// One leaf or flower seen from above as a picture with holes, and the quad
/// that bears it.
pub fn flat(l: &LeafSpec, leaf: &Picture, cell: usize) -> Result<(Spray, Blade), String> {
    let many: Vec<[Mesh; 2]> = (0..LOOKS)
        .map(|k| {
            let one = blade(l, l.fold * [0.6, 1.0, 1.4, 0.8][k % 4], l.curl * 0.4);
            let mut m = Mesh::default();
            let up = v(0.0, 0.0, 1.0);
            let stand = Stand { at: V::default(), way: Y, up, size: 1.0 };
            one.put(&mut m, &stand, k * 2, 1, Sway::default(), up, 0.0);
            [m, Mesh::default()]
        })
        .collect();
    let all = || many.iter().flatten().flat_map(|m| &m.p);
    let x = all().fold(1e-4f64, |a, p| a.max(p.x.abs()));
    let y = all().fold([f64::MAX, f64::MIN], |a, p| [a[0].min(p.y), a[1].max(p.y)]);
    let drawn: Vec<Vec<Dot>> = many.iter().map(|m| lay(m, x, y, cell * FINE)).collect();
    let [color, normal] = picture(&drawn, x, leaf, [0.0; 3], cell, 0.3)?;
    Ok((Spray { color, normal, x, y, leaves: 1 }, Blade::card(x, y, FILL)))
}

/// The four looks in the colours of the four seasons, and their relief.
fn picture(
    drawn: &[Vec<Dot>],
    x: f64,
    leaf: &Picture,
    twig: [f64; 3],
    cell: usize,
    dark: f32,
) -> Result<[Vec<u8>; 2], String> {
    let side = cell * FINE;
    // What lies deep is dark, and more so right beside what lies over it.
    let deep: Vec<Vec<f32>> = drawn
        .iter()
        .map(|d| {
            let mut z: Vec<f32> = d.iter().map(|d| d.z).filter(|z| *z > f32::MIN).collect();
            z.sort_by(f32::total_cmp);
            let at = |t: f64| z.get((t * z.len() as f64) as usize).copied().unwrap_or(0.0);
            let (lo, hi) = (at(0.08), at(0.80).max(at(0.08) + x as f32 * 0.02));
            let r = FINE;
            (0..side * side)
                .map(|i| {
                    let own = d[i].z;
                    if own == f32::MIN {
                        return 0.0;
                    }
                    let (px, py) = (i % side, i / side);
                    let mut over = 0.0f32;
                    for (dx, dy) in [(0i64, -2i64), (2, 0), (-2, 0), (0, 2), (1, -4), (3, -3)] {
                        let (qx, qy) = (px as i64 + dx * r as i64, py as i64 + dy * r as i64);
                        if qx < 0 || qy < 0 || qx >= side as i64 || qy >= side as i64 {
                            continue;
                        }
                        let z = d[qy as usize * side + qx as usize].z;
                        if z > own + x as f32 * 0.03 {
                            over += 1.0;
                        }
                    }
                    let k = 0.52 + 0.54 * ((own - lo) / (hi - lo)).clamp(0.0, 1.0);
                    1.0 + (k * (1.0 - 0.085 * over) - 1.0) * dark
                })
                .collect()
        })
        .collect();
    let (w, h) = (cell * LOOKS, cell * SEASONS.len());
    let mut out = Picture::new(w, h);
    let mut alpha = vec![0.0f32; w * h];
    let mut normal = Picture::new(w, h);
    let at = |px: usize, py: usize| -> ([f32; 3], f32, [f32; 3]) {
        let (look, season) = (px / cell, py / cell);
        let (cx, cy) = (px % cell, py % cell);
        let (mut c, mut n, mut there) = ([0.0f32; 3], [0.0f32; 3], 0.0f32);
        for j in 0..FINE {
            for i in 0..FINE {
                let dot = &drawn[look][(cy * FINE + j) * side + cx * FINE + i];
                if dot.z == f32::MIN {
                    continue;
                }
                there += 1.0;
                let own = if dot.twig {
                    twig.map(|c| c as f32)
                } else {
                    let v = dot.uv[1] + (season as f32 - 1.0) / SEASONS.len() as f32;
                    let x = ((dot.uv[0] * leaf.w as f32) as usize).min(leaf.w - 1);
                    let y = ((v.max(0.0) * leaf.h as f32) as usize).min(leaf.h - 1);
                    leaf.px[y * leaf.w + x]
                };
                let k = deep[look][(cy * FINE + j) * side + cx * FINE + i];
                (0..3).for_each(|i| c[i] += own[i] * k);
                (0..3).for_each(|i| n[i] += dot.n[i]);
            }
        }
        if there == 0.0 {
            ([-1.0; 3], 0.0, [0.0, 0.0, 1.0])
        } else {
            (c.map(|c| c / there), there / (FINE * FINE) as f32, n)
        }
    };
    rows(&mut out.px, w, |y, row| row.iter_mut().enumerate().for_each(|(x, o)| *o = at(x, y).0));
    rows(&mut alpha, w, |y, row| row.iter_mut().enumerate().for_each(|(x, o)| *o = at(x, y).1));
    rows(&mut normal.px, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let n = at(x, y).2;
            let n = v(n[0] as f64, n[1] as f64, n[2] as f64 + 1e-6).unit();
            *o = [n.x, n.y, n.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    // Holes have the colour of the leaves round them, for when it is small.
    for season in 0..SEASONS.len() {
        for look in 0..LOOKS {
            let cells = || {
                (0..cell).flat_map(move |j| {
                    (0..cell).map(move |i| (season * cell + j) * w + look * cell + i)
                })
            };
            let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
            for i in cells().filter(|i| alpha[*i] > 0.0) {
                (0..3).for_each(|c| sum[c] += out.px[i][c] * alpha[i]);
                n += alpha[i];
            }
            let mean = sum.map(|c| c / n.max(1e-6));
            for i in cells() {
                if out.px[i][0] < 0.0 {
                    out.px[i] = mean;
                }
            }
        }
    }
    Ok([out.png(&alpha, true)?, normal.jpeg(false, 86)?])
}

/// Lays a shoot flat: for each dot what is on top there.
fn lay(m: &[Mesh; 2], x: f64, y: P2, side: usize) -> Vec<Dot> {
    let mut dots = vec![NONE; side * side];
    let n = side as f64;
    let place = |p: V| {
        let u = 0.5 + p.x / x * 0.5 * FILL;
        let t = 0.5 + ((p.y - y[0]) / (y[1] - y[0]) - 0.5) * FILL;
        [u * n, (1.0 - t) * n]
    };
    for (twig, m) in [(false, &m[0]), (true, &m[1])] {
        for q in &m.q {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let t = t.map(|i| i as usize);
                let [a, b, c] = t.map(|i| place(m.p[i]));
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                if area.abs() < 1e-9 {
                    continue;
                }
                let lo = [0, 1].map(|k| (a[k].min(b[k]).min(c[k]).floor().max(0.0)) as usize);
                let hi = [0, 1].map(|k| (a[k].max(b[k]).max(c[k]).ceil().min(n - 1.0)) as usize);
                for py in lo[1]..=hi[1] {
                    for px in lo[0]..=hi[0] {
                        let p = [px as f64 + 0.5, py as f64 + 0.5];
                        let w1 =
                            ((p[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (p[1] - a[1])) / area;
                        let w2 =
                            ((b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1])) / area;
                        let w = [1.0 - w1 - w2, w1, w2];
                        if w.iter().any(|w| *w < 0.0) {
                            continue;
                        }
                        let of = |f: &dyn Fn(usize) -> f64| {
                            (0..3).map(|k| f(t[k]) * w[k]).sum::<f64>() as f32
                        };
                        let z = of(&|i| m.p[i].z);
                        let dot = &mut dots[py * side + px];
                        if z > dot.z {
                            let mut n = [of(&|i| m.n[i].x), of(&|i| m.n[i].y), of(&|i| m.n[i].z)];
                            if n[2] < 0.0 {
                                n = n.map(|c| -c);
                            }
                            *dot =
                                Dot { z, uv: [of(&|i| m.uv[i][0]), of(&|i| m.uv[i][1])], n, twig };
                        }
                    }
                }
            }
        }
    }
    dots
}

/// Puts one on a plant: two quads folded along the shoot, or one flat one.
#[derive(Clone, Copy)]
pub struct Card {
    pub at: V,
    pub way: V,
    pub up: V,
    pub scale: f64,
    pub fold: f64,
    pub droop: f64,
    pub look: usize,
    pub row: usize,
}

impl Spray {
    pub fn put(&self, to: &mut Mesh, c: &Card, sway: Sway, out: V, round: f64) {
        let base = to.p.len() as u32;
        let side = c.way.cross(c.up);
        let (nx, ny) = (LOOKS as f64, SEASONS.len() as f64);
        let (sin, cos) = c.fold.sin_cos();
        let cols: &[f64] = if c.fold == 0.0 { &[-1.0, 1.0] } else { &[-1.0, 0.0, 1.0] };
        for t in [0.0, 1.0] {
            let y = mix(self.y[0], self.y[1], t) * c.scale;
            for k in cols {
                let x = k * self.x * c.scale;
                let at = c.at + c.way * y + side * (x * cos) + c.up * (x.abs() * sin)
                    - Y * (c.droop * t * y);
                let n = (c.up * cos - side * (k * sin)).unit().lerp(out, round).unit();
                let u = (c.look as f64 + 0.5 + k * 0.5 * FILL) / nx;
                let w = (c.row as f64 + 0.5 - (t - 0.5) * FILL) / ny;
                to.point(at, n, [u, w], Sway { leaf: t * 0.7, ..sway });
            }
        }
        let m = cols.len() as u32;
        for k in 0..m - 1 {
            to.q.push([base + k, base + k + 1, base + m + k + 1, base + m + k]);
        }
    }
}
