//! Lamps with something in them, and grilles.

use crate::master::Master;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::panel::{End, Net};
use crate::parts::trim::{mat, outward};
use crate::shop::{Cloth, Shop, quarters};
use crate::spec::Item;

/// Three ways: right, up and forward as something looking along `dir` sees
/// them from the front.
struct Aim {
    right: V,
    up: V,
    dir: V,
}

impl Aim {
    fn new(dir: V) -> Aim {
        let dir = dir.unit();
        let up = if dir.y.abs() > 0.8 { Z } else { Y };
        let right = up.cross(dir).unit();
        Aim { right, up: dir.cross(right).unit(), dir }
    }
    /// From a lathe's axes: X out.
    fn lathe(&self, at: V, p: V) -> V {
        at + self.dir * p.x + self.right * p.y + self.up * p.z
    }
    fn face(&self, at: V, p: V) -> V {
        at + self.right * p.x + self.up * p.y + self.dir * p.z
    }
}

pub(crate) struct LampShape<'a> {
    pub c: &'a str,
    pub dir: V,
    pub depth: f64,
    pub cover: Mat,
    pub house: Mat,
    pub items: &'a [Item],
    pub on: Option<&'a str>,
    /// Size of the cover's quads.
    pub quad: f64,
}

pub(crate) fn lamp(shop: &Shop, l: &LampShape<'_>) -> Result<Geo, String> {
    let d = shop.line(l.c)?;
    let on: &Master = shop.master(Some(l.on.unwrap_or(&d.on)))?;
    let aim = Aim::new(l.dir);
    let sides = quarters(d, on, aim.dir)?;
    let cloth = Cloth::new(&sides, on);
    let mut ends = [End::Gap; 4];
    let mut middle = None;
    if !d.closed {
        let k = (0..4).find(|k| sides[*k].p.iter().all(|p| p.x.abs() < 1e-6)).unwrap_or(3);
        ends[k] = End::Middle;
        middle = Some(k);
    }
    let cover = Net {
        on,
        sides: sides.clone(),
        ends,
        holes: Vec::new(),
        size: l.quad,
        rim: None,
        mat: l.cover,
        gap: 0.003,
        roll: [0.003, 0.010],
        lift: 0.0,
        guides: Vec::new(),
        turns: Default::default(),
    };
    // The cover of a lamp across the middle is whole already.
    let whole = cover.build()?;
    let mut g = Geo::default();
    // The housing: walls leading back from the outline, and a rear wall.
    let border = |s: usize, t: f64| -> [f64; 2] {
        match s {
            0 => [t, 0.0],
            1 => [1.0, t],
            2 => [1.0 - t, 1.0],
            _ => [0.0, 1.0 - t],
        }
    };
    let c = {
        let (a, b) =
            (cloth.at(0.5, 0.5).0, cloth.at(if middle == Some(3) { 0.0 } else { 0.5 }, 0.5).0);
        a.lerp(b, 0.5)
    };
    let back = |p: V, d: f64| -> V {
        let s = 1.0 - 0.12 * d / l.depth.max(1e-6);
        let q = c + (p - c) * s - aim.dir * d;
        if middle.is_some() && p.x.abs() < 1e-6 { v(0.0, q.y, q.z) } else { q }
    };
    let mut house = Geo::default();
    for s in 0..4 {
        if middle == Some(s) {
            continue;
        }
        let n = if s % 2 == 0 { 22 } else { 10 };
        let wall = grid(n, 4, l.house, |i, j| {
            let a = border(s, i as f64 / n as f64);
            let (p, k) = cloth.at(a[0], a[1]);
            back(p - k * 0.004, l.depth * [0.0, 0.1, 0.35, 0.7, 1.0][j])
        });
        house.add(wall);
    }
    house.add(grid(22, 10, l.house, |i, j| {
        back(cloth.at(i as f64 / 22.0, j as f64 / 10.0).0, l.depth)
    }));
    // Seen from the front, all of it faces the cover.
    let eye = c + aim.dir * (l.depth * 4.0);
    let mut turned = Geo::default();
    let mut one = Geo::default();
    let last = house.islands();
    for k in 0..last {
        one.clone_from(&Geo::default());
        let mut names = std::collections::HashMap::new();
        for (q, m) in house.q.iter().zip(&house.m) {
            if house.isl[q[0] as usize] != k {
                continue;
            }
            let ids = q.map(|i| {
                *names
                    .entry(i)
                    .or_insert_with(|| one.vert(house.p[i as usize], house.uv[i as usize], 0))
            });
            one.quad(ids, *m);
        }
        let looks: f64 =
            one.q.iter().map(|q| one.face_normal(*q).dot(eye - one.p[q[0] as usize])).sum();
        turned.add(if looks < 0.0 { one.clone().flipped() } else { one.clone() });
    }
    g.add(turned.shaded(40.0));
    let place = |a: [f64; 2], d: f64| back(cloth.at(a[0], a[1]).0, d);
    for it in l.items {
        g.add(item(it, &aim, &place)?);
    }
    if middle.is_some() {
        g = g.both();
    }
    g.add(whole);
    Ok(g)
}

fn item(it: &Item, aim: &Aim, place: &dyn Fn([f64; 2], f64) -> V) -> Result<Geo, String> {
    let m = mat(&it.m)?;
    let mut g = Geo::default();
    match it.i.as_str() {
        "projector" => {
            let at = place(it.at, it.d);
            let r = it.r;
            let put = |g: Geo| g.moved(|p| aim.lathe(at, p));
            let shroud = [
                (-r * 0.9, r * 1.20),
                (r * 0.18, r * 1.20),
                (r * 0.24, r * 1.16),
                (r * 0.22, r * 1.07),
                (r * 0.02, r * 1.01),
                (-r * 0.25, r * 0.97),
            ];
            g.add(put(lathe(&shroud, 32, m)));
            // The lens: a thick glass dome with a light behind it.
            let dome: Vec<(f64, f64)> = (0..=6)
                .map(|i| {
                    let a = i as f64 / 6.0 * 1.15;
                    (
                        r * (0.42 * (a.cos() - 1.15f64.cos()) / (1.0 - 1.15f64.cos()) - 0.10),
                        (r * a.sin() / 1.15f64.sin()).max(0.0004),
                    )
                })
                .collect();
            g.add(put(lathe(&dome, 32, Mat::Lens).flipped()));
            let bowl = [
                (-r * 0.08, r * 0.97),
                (-r * 0.40, r * 0.72),
                (-r * 0.55, r * 0.30),
                (-r * 0.55, 0.0005),
            ];
            g.add(put(lathe(&bowl, 24, Mat::Reflector)));
            let bulb = [(-r * 0.30, 0.0005), (-r * 0.31, r * 0.22), (-r * 0.5, r * 0.26)];
            g.add(put(lathe(&bulb, 16, Mat::LedWhite).flipped()));
        }
        "bulb" => {
            let at = place(it.at, it.d);
            let r = it.r;
            let put = |g: Geo| g.moved(|p| aim.lathe(at, p));
            let rim = [(-0.01, r * 1.04), (0.008, r * 1.04), (0.012, r * 1.0), (0.004, r * 0.955)];
            g.add(put(lathe(&rim, 40, Mat::Chrome)));
            let bowl: Vec<(f64, f64)> = (0..=8)
                .map(|i| {
                    let t = 1.0 - i as f64 / 8.0;
                    (0.004 - r * 0.62 * (1.0 - t * t), (r * 0.955 * t).max(0.0006))
                })
                .collect();
            g.add(put(lathe(&bowl, 40, Mat::Reflector)));
            g.add(put(blob([r * 0.34, r * 0.24, r * 0.24], 2.0, 4, m).at(v(-r * 0.30, 0.0, 0.0))));
            // A cap in front of the bulb, on three legs.
            let cap = [(-r * 0.06, 0.0005), (-r * 0.07, r * 0.13), (-r * 0.14, r * 0.16)];
            g.add(put(lathe(&cap, 20, Mat::Chrome).flipped()));
        }
        "ring" => {
            let at = place(it.at, it.d);
            let n = 40;
            g.add(outward(grid(n, 8, m, |i, j| {
                let (a, b) = (
                    (i % n) as f64 / n as f64 * std::f64::consts::TAU,
                    (j % 8) as f64 / 8.0 * std::f64::consts::TAU,
                );
                let rr = it.r + it.w / 2.0 * b.cos();
                aim.face(at, v(rr * a.cos(), rr * a.sin(), it.w * 0.4 * b.sin()))
            })));
        }
        "led" | "bar" => {
            let p: Vec<V> = it.p.iter().map(|a| place(*a, it.d)).collect();
            if p.len() < 2 {
                return Err("a light strip needs two points or more in `p`".into());
            }
            let line = Line::new(spline(&p, &[], false, 10)).even((p.len() - 1) * 7);
            let ups = vec![aim.dir; line.len()];
            g.add(sweep(&line, Some(&ups), &bar_section(it.w, it.size[1].min(0.012), 0.003), m));
        }
        "cells" => {
            let (a, b) = match it.p.as_slice() {
                [a, b, ..] => (*a, *b),
                _ => return Err("cells stand between two points in `p`".into()),
            };
            for k in 0..it.n {
                let t = if it.n > 1 { k as f64 / (it.n - 1) as f64 } else { 0.5 };
                let at = place([mix(a[0], b[0], t), mix(a[1], b[1], t)], it.d);
                let [w, h] = it.size;
                let shell = rbox([w, h, 0.02], 0.003, Mat::Gloss);
                g.add(shell.moved(|p| aim.face(at, p)));
                let light = rbox([w * 0.78, h * 0.72, 0.006], 0.002, m);
                g.add(light.moved(|p| aim.face(at, p + v(0.0, 0.0, 0.009))));
            }
        }
        "block" => {
            let at = place(it.at, it.d);
            g.add(rbox([it.size[0], it.size[1], it.w], 0.004, m).moved(|p| aim.face(at, p)));
        }
        "fins" => {
            for k in 0..it.n {
                let t = (k as f64 + 0.5) / it.n as f64;
                let line: Vec<V> =
                    (0..=6).map(|i| place([t, 0.04 + 0.92 * i as f64 / 6.0], it.d)).collect();
                let ups = vec![aim.dir; line.len()];
                g.add(sweep(&line, Some(&ups), &bar_section(it.w, 0.01, 0.002), m));
            }
        }
        other => {
            return Err(format!(
                "a lamp has no {other}; there are: projector, bulb, ring, led, bar, cells, block, fins"
            ));
        }
    }
    Ok(g.shaded(42.0))
}

pub(crate) struct GrilleShape<'a> {
    pub c: &'a str,
    pub dir: V,
    pub style: &'a str,
    pub size: f64,
    pub w: f64,
    pub d: f64,
    pub back: f64,
    pub m: Mat,
    pub frame: f64,
    pub frame_m: Mat,
    pub on: Option<&'a str>,
}

/// A grille over an outline. An open outline gives half of it.
pub(crate) fn grille(shop: &Shop, s: &GrilleShape<'_>) -> Result<Geo, String> {
    let d = shop.line(s.c)?;
    let on = shop.master(Some(s.on.unwrap_or(&d.on)))?;
    let aim = Aim::new(s.dir);
    let sides = quarters(d, on, aim.dir)?;
    let cloth = Cloth::new(&sides, on);
    let [wide, high] = cloth.size;
    let place = |u: f64, w: f64, back: f64| cloth.at(u, w).0 - aim.dir * back;
    let mut g = Geo::default();
    let bar = |line: Vec<V>, w: f64| {
        let ups = vec![aim.dir; line.len()];
        sweep(&line, Some(&ups), &bar_section(w, s.d, s.w.min(s.d) * 0.3), s.m)
    };
    match s.style {
        "slats" => {
            let n = ((high / s.size).round() as usize).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let line: Vec<V> =
                    (0..=16).map(|i| place(i as f64 / 16.0, t, s.back + s.d)).collect();
                g.add(bar(line, s.w));
            }
        }
        "bars" => {
            let n = ((wide / s.size).round() as usize).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let line: Vec<V> =
                    (0..=10).map(|i| place(t, i as f64 / 10.0, s.back + s.d)).collect();
                g.add(bar(line, s.w));
            }
        }
        "hex" | "mesh" | "cells" => {
            let (n, r, from, step_x, step_y, shift) = match s.style {
                "hex" => (6, s.size / 3f64.sqrt(), 90.0f64, s.size, s.size * 0.866, 0.5),
                "mesh" => (4, s.size / 2.0, 0.0, s.size, s.size / 2.0, 0.5),
                _ => (4, s.size / 2f64.sqrt(), 45.0, s.size, s.size, 0.0),
            };
            // Whole cells across, so that both halves meet.
            let rows = (high / step_y).ceil() as i32 + 1;
            let cols = (wide / step_x).ceil() as i32 + 1;
            // A diamond is flatter than it is wide.
            let flat = if s.style == "mesh" { 0.62 } else { 1.0 };
            let step_y = step_y * flat;
            let rows = (f64::from(rows) / flat).ceil() as i32;
            let half = high / 2.0;
            for j in -rows / 2 - 1..=rows / 2 + 1 {
                for i in -1..=cols {
                    let odd = if j.rem_euclid(2) == 1 { shift } else { 0.0 };
                    let c = [(f64::from(i) + odd) * step_x, half + f64::from(j) * step_y];
                    let mut outer = Vec::new();
                    let mut inside = 0;
                    for k in 0..n {
                        let a = (from + 360.0 * k as f64 / n as f64).to_radians();
                        let q = [c[0] + r * a.cos(), c[1] + r * a.sin() * flat];
                        if (0.0..=wide).contains(&q[0]) && (0.0..=high).contains(&q[1]) {
                            inside += 1;
                        }
                        outer.push([q[0].clamp(0.0, wide), q[1].clamp(0.0, high)]);
                    }
                    let mid = [
                        outer.iter().map(|q| q[0]).sum::<f64>() / n as f64,
                        outer.iter().map(|q| q[1]).sum::<f64>() / n as f64,
                    ];
                    if inside < 2 {
                        continue;
                    }
                    let scale = 1.0 - (s.w / 2.0) / (r * 0.86 * flat.max(0.7));
                    let at = |q: [f64; 2], k: f64, back: f64| {
                        let x = mix(mid[0], q[0], k) / wide;
                        let y = mix(mid[1], q[1], k) / high;
                        place(x, y, back)
                    };
                    // The face of the web, its wall, going in.
                    let mut cell = grid(n, 3, s.m, |a, b| {
                        let q = outer[(n - a) % n];
                        match b {
                            0 => at(q, 1.0, s.back),
                            1 => at(q, scale + 0.03, s.back),
                            2 => at(q, scale, s.back + s.w * 0.4),
                            _ => at(q, scale * 0.97, s.back + s.d),
                        }
                    });
                    // All cells lie on one island, as they lie on the grille.
                    for b in 0..4 {
                        for a in 0..=n {
                            let q = outer[(n - a) % n];
                            let k = [1.0, scale + 0.03, scale, scale * 0.6][b];
                            cell.uv[b * (n + 1) + a] = [mix(mid[0], q[0], k), mix(mid[1], q[1], k)];
                        }
                    }
                    let f = cell.face_normal(cell.q[0]);
                    g.add_same(if f.dot(aim.dir) >= 0.0 { cell } else { cell.flipped() });
                }
            }
        }
        "none" => {}
        other => {
            return Err(format!(
                "a grille has no style {other}; there are: slats, bars, hex, mesh, cells, none"
            ));
        }
    }
    // Walls round it, so that nobody looks past it into the body.
    let deep = s.back + s.d + 0.05;
    let c = place(0.5, 0.5, deep);
    for (k, side) in sides.iter().enumerate() {
        if side.p.iter().all(|p| p.x.abs() < 1e-6) {
            continue;
        }
        let n = if k % 2 == 0 { 24 } else { 12 };
        let wall = grid(n, 3, Mat::Dark, |i, j| {
            let (p, k) = on.snap(side.get(i as f64 / n as f64));
            p - k * 0.012 - aim.dir * (deep * [0.0, 0.12, 0.5, 1.0][j])
        });
        let f = wall.face_normal(wall.q[wall.q.len() / 2]);
        let at = wall.p[wall.q[wall.q.len() / 2][0] as usize];
        g.add(if f.dot(c - at) >= 0.0 { wall } else { wall.flipped() });
    }
    // Dark behind it.
    let b = grid(12, 6, Mat::Dark, |i, j| place(i as f64 / 12.0, j as f64 / 6.0, deep));
    g.add(if b.face_normal(b.q[0]).dot(aim.dir) >= 0.0 { b } else { b.flipped() });
    if s.frame > 0.0 {
        let n = (d.line.length() / 0.025).ceil() as usize;
        let pts = d.line.even(n.clamp(12, 200));
        let mut path = Vec::new();
        let mut ups = Vec::new();
        for p in &pts {
            let (q, k) = on.snap(*p);
            path.push(q - k * 0.002);
            ups.push(k);
        }
        if d.closed {
            // Joins up: one step further than round.
            path.push(path[1]);
            ups.push(ups[1]);
        }
        let ring = sweep(&path, Some(&ups), &bar_section(s.frame, 0.010, 0.0035), s.frame_m);
        g.add(ring);
    }
    Ok(g.shaded(38.0))
}
