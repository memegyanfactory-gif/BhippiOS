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
    /// It stands free in a wider opening: its walls are seen from outside too.
    pub shell: bool,
}

pub(crate) fn lamp(shop: &Shop, l: &LampShape<'_>) -> Result<Geo, String> {
    let d = shop.line(l.c)?;
    let on: &Master = shop.master(Some(l.on.unwrap_or(&d.on)))?;
    let aim = Aim::new(l.dir);
    let sides = quarters(d, on, aim.dir)?;
    let cloth = Cloth::new(&sides, on);
    let clear = matches!(l.cover, Mat::Lens | Mat::LensRed | Mat::LensAmber);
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
        // A lamp's cover is printed black along its edge.
        rim: if clear && cloth.size[1] > 0.045 { Some((0.0055, Mat::Frit)) } else { None },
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
    // A place this far in from the outline, in metres.
    let inner = |a: [f64; 2], far: f64| -> [f64; 2] {
        let k = |t: f64, size: f64, lo: bool, hi: bool| {
            let d = (far / size.max(1e-6)).min(0.3);
            mix(if lo { d } else { 0.0 }, if hi { 1.0 - d } else { 1.0 }, t)
        };
        [
            k(a[0], cloth.size[0], middle != Some(3), middle != Some(1)),
            k(a[1], cloth.size[1], middle != Some(0), middle != Some(2)),
        ]
    };
    // A black lip along the cover, then steps down to the rear wall. Small
    // lamps have smaller steps.
    let k = (cloth.size[1] / 0.09).clamp(0.25, 1.0);
    let deep = l.depth;
    let red = l.cover == Mat::LensRed;
    let (wall, line) = if clear {
        (if red { Mat::Ruby } else { l.house }, if red { Mat::Ruby } else { Mat::Satin })
    } else {
        (l.house, l.house)
    };
    let steps = [
        (0.0, 0.004, Mat::Gloss),
        (0.006 * k, 0.006, Mat::Gloss),
        (0.0075 * k, 0.010, l.house),
        (0.0085 * k, mix(0.010, deep, 0.34), line),
        (0.0125 * k, mix(0.011, deep, 0.35), l.house),
        (0.0135 * k, mix(0.011, deep, 0.70), wall),
        (0.0180 * k, mix(0.012, deep, 0.72), wall),
        (0.0190 * k, deep, wall),
    ];
    for s in 0..4 {
        if middle == Some(s) {
            continue;
        }
        let n = if s % 2 == 0 { 26 } else { 10 };
        let mut side = grid(n, steps.len() - 1, l.house, |i, j| {
            let a = border(s, i as f64 / n as f64);
            let (far, d, _) = steps[j];
            let (p, m) = cloth.at(inner(a, far)[0], inner(a, far)[1]);
            back(p - m * 0.004, d.min(deep))
        });
        for (q, m) in side.m.iter_mut().enumerate() {
            *m = steps[q / n].2;
        }
        house.add(side);
    }
    // The rear wall is fluted: it glitters as a real one does.
    let flutes = ((cloth.size[0] / 0.0065).round() as usize).clamp(8, 90) * 2;
    house.add(grid(flutes, 6, wall, |i, j| {
        let a = inner([i as f64 / flutes as f64, j as f64 / 6.0], 0.0190 * k);
        let rib = if clear && i % 2 == 1 { 0.0022 } else { 0.0 };
        back(cloth.at(a[0], a[1]).0, deep - rib)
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
    if l.shell {
        for s in (0..4).filter(|s| middle != Some(*s)) {
            let n = if s % 2 == 0 { 22 } else { 10 };
            let wall = grid(n, 2, l.house, |i, j| {
                let a = border(s, i as f64 / n as f64);
                let d = l.depth * [0.02, 0.45, 1.0][j];
                let p = back(cloth.at(a[0], a[1]).0, d);
                p + (p - (c - aim.dir * d)).unit() * 0.003
            });
            let out: f64 = (wall.q.iter())
                .map(|q| {
                    let p = wall.p[q[0] as usize] - c;
                    wall.face_normal(*q).dot(p - aim.dir * p.dot(aim.dir))
                })
                .sum();
            g.add(if out < 0.0 { wall.flipped() } else { wall }.shaded(40.0));
        }
    }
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
            // A black bucket that steps down to the lens.
            let mut bucket = vec![
                (-it.d.max(r * 0.8), r * 1.34),
                (r * 0.10, r * 1.36),
                (r * 0.15, r * 1.33),
                (r * 0.14, r * 1.285),
            ];
            for k in 0..3 {
                let (x, q) = (r * (0.10 - 0.07 * k as f64), r * (1.275 - 0.052 * k as f64));
                bucket.push((x, q));
                bucket.push((x - r * 0.055, q - r * 0.010));
            }
            bucket.push((-r * 0.12, r * 1.10));
            g.add(put(lathe(&bucket, 40, Mat::Gloss)));
            // Its bright ring.
            let ring = [
                (-r * 0.14, r * 1.125),
                (r * 0.00, r * 1.12),
                (r * 0.05, r * 1.085),
                (r * 0.055, r * 1.035),
                (r * 0.02, r * 0.995),
                (-r * 0.06, r * 0.985),
            ];
            g.add(put(lathe(&ring, 40, m)));
            // The lens: a thick glass dome, a silver bowl behind it.
            let dome: Vec<(f64, f64)> = (0..=7)
                .map(|i| {
                    let a = i as f64 / 7.0 * 1.2;
                    (
                        r * (0.46 * (a.cos() - 1.2f64.cos()) / (1.0 - 1.2f64.cos()) - 0.04),
                        (r * 0.99 * a.sin() / 1.2f64.sin()).max(0.0004),
                    )
                })
                .collect();
            g.add(put(lathe(&dome, 40, Mat::Lens).flipped()));
            let bowl: Vec<(f64, f64)> = (0..=7)
                .map(|i| {
                    let t = 1.0 - i as f64 / 7.0;
                    (-r * (0.06 + 0.66 * (1.0 - t * t)), (r * 0.975 * t).max(0.0005))
                })
                .collect();
            g.add(put(lathe(&bowl, 32, Mat::Beam)));
            // The shutter that cuts the beam off, and the light itself.
            let shutter = grid(12, 2, Mat::Dark, |i, j| {
                let a = -std::f64::consts::PI * i as f64 / 12.0;
                let q = r * mix(0.62, 0.90, j as f64 / 2.0);
                v(-r * 0.20, q * a.cos(), q * a.sin())
            });
            g.add(put(shutter.facing(X)));
            let bulb = [(-r * 0.46, 0.0005), (-r * 0.47, r * 0.15), (-r * 0.66, r * 0.19)];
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
            g.add(put(blob([r * 0.46, r * 0.50, r * 0.50], 2.0, 4, m).at(v(-r * 0.36, 0.0, 0.0))));
            // A cap in front of the bulb.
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
            let line = Line::new(spline(&p, &[], false, 10));
            let high = it.size[1].min(0.012);
            // A guide of clear plastic, ribbed so that it lets its light out.
            let n = ((line.length() / 0.0052).round() as usize).clamp(8, 160);
            let pts = line.even(n);
            let half = it.w / 2.0;
            let rings: Vec<Vec<V>> = pts
                .iter()
                .enumerate()
                .map(|(i, q)| {
                    let t = (pts[(i + 1).min(n)] - pts[i.saturating_sub(1)]).unit();
                    let side = aim.dir.cross(t).unit();
                    let up = t.cross(side).unit();
                    let k = if i % 2 == 0 || it.i == "bar" { 1.0 } else { 0.90 };
                    let k = if i == 0 || i == n { 0.75 } else { k };
                    [(1.0, 0.0), (1.0, 0.45), (0.72, 0.86), (0.28, 1.0)]
                        .iter()
                        .map(|(x, y)| (*x, *y))
                        .chain([(-0.28, 1.0), (-0.72, 0.86), (-1.0, 0.45), (-1.0, 0.0)])
                        .map(|(x, y)| *q + side * (x * half * k) + up * (y * high * k))
                        .collect()
                })
                .collect();
            g.add(outward(loft(&rings, [true, true], m)));
            // The bright tray it lies in.
            if it.w > 0.0045 {
                let tray = if matches!(m, Mat::LedRed) { Mat::Ruby } else { Mat::Satin };
                let path = line.even((n / 4).max(4));
                let ups = vec![aim.dir; path.len()];
                let path: Vec<V> = path.iter().map(|q| *q - aim.dir * 0.0065).collect();
                g.add(sweep(&path, Some(&ups), &bar_section(it.w + 0.006, 0.006, 0.0015), tray));
            }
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
                // A small silver cup with straight sides, the light at its
                // foot, a clear lid over it.
                let shell = rbox([w, h, 0.016], 0.002, Mat::Gloss);
                g.add(shell.moved(|p| aim.face(at, p - Z * 0.0085)));
                let deep = (w.min(h) * 0.45).min(0.012);
                let cup = [
                    (0.98, 0.0),
                    (0.99, 0.0024),
                    (0.90, 0.0026),
                    (0.86, 0.0010),
                    (0.60, 0.0012 - deep * 0.4),
                    (0.58, -deep * 0.55),
                ];
                let rings: Vec<Vec<V>> = cup
                    .iter()
                    .map(|(s, z)| {
                        let ring = bar_section(w * s, h * s, w.min(h) * 0.16 * s);
                        ring.iter()
                            .map(|q| aim.face(at, v(q[0], q[1] - h * s / 2.0, z + 0.0005)))
                            .collect()
                    })
                    .collect();
                let mut walls = loft(&rings, [false, false], Mat::Reflector);
                for m in walls.m.iter_mut().take(24) {
                    *m = Mat::Satin;
                }
                g.add(walls.facing(aim.dir));
                let light = rbox([w * 0.60, h * 0.60, 0.002], 0.0008, m);
                let foot = deep * 0.55 - 0.0012;
                g.add(light.moved(|p| aim.face(at, p - Z * foot)));
                let lid = rbox([w * 0.88, h * 0.88, 0.0024], 0.0010, Mat::Lens);
                g.add(lid.moved(|p| aim.face(at, p + Z * 0.0022)));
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
    /// How far the dark behind the bars goes in.
    pub room: f64,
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
        "none" | "frame" => {}
        other => {
            return Err(format!(
                "a grille has no style {other}; there are: slats, bars, hex, mesh, cells, none, frame"
            ));
        }
    }
    // Walls round it, so that nobody looks past it into the body; a frame by
    // itself has none.
    let walls = s.style != "frame";
    let deep = s.back + s.d + s.room;
    let c = place(0.5, 0.5, deep);
    for (k, side) in sides.iter().enumerate() {
        if !walls || side.p.iter().all(|p| p.x.abs() < 1e-6) {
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
    if walls {
        let b = grid(12, 6, Mat::Dark, |i, j| place(i as f64 / 12.0, j as f64 / 6.0, deep));
        g.add(if b.face_normal(b.q[0]).dot(aim.dir) >= 0.0 { b } else { b.flipped() });
    }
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
