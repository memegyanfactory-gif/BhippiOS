//! Flower heads built of petals: roses, tulips, poppies, sunflowers. A head is
//! a few rounds of petals, a turned body and what stands on it, all in one
//! small picture.

use std::f64::consts::{PI, TAU};

use bhippi_formats::glb_scene::{SceneMaterial, SceneMesh, ScenePlant};

use crate::Book;
use crate::grow::{Grown, Shoot};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::*;

/// Where a head stands: its foot, its axis, its size against its settings.
struct Place {
    at: V,
    axis: V,
    size: f64,
    sway: Sway,
    /// Its colour, if they are mixed.
    look: Option<usize>,
}

/// The columns of the picture: each round of petals, the body, the seeds.
fn columns(h: &Head) -> usize {
    h.petals.len() + 2
}

/// Half the width of a petal at a share of its length, and how far down its
/// rim lies there.
fn form(p: &Petals, t: f64) -> f64 {
    let up = ((t / p.widest.max(0.05)).min(1.0) * PI / 2.0).sin();
    let narrow =
        if p.blunt < 1.0 { mix(0.86, 0.26, p.blunt) } else { mix(0.26, 0.02, p.blunt - 1.0) };
    mix(p.narrow, 1.0, up) * (1.0 - narrow * smooth(p.widest, 1.0, t))
}

fn petal(to: &mut Mesh, p: &Petals, own: (usize, usize), w: &Place, round: f64, rng: &mut Rng) {
    let (across, along) = (p.quads[0].max(1) * 2, p.quads[1].max(1));
    let x = beside(w.axis);
    let y = w.axis.cross(x);
    let out = x * round.cos() + y * round.sin();
    let side = w.axis.cross(out);
    let (long, wide) = (
        p.size[0] * w.size * rng.from(0.93, 1.06),
        p.size[1] * 0.5 * w.size * rng.from(0.94, 1.06),
    );
    let open = (p.open + rng.near() * p.wild).to_radians();
    let bend = (p.bend + rng.near() * p.wild).to_radians();
    let twist = rng.near() * p.wild.to_radians() * 0.6;
    let phase = rng.next() * TAU;
    let own_look = (rng.next() * 4.0) as usize;
    let look = w.look.unwrap_or(own_look);
    let base = to.p.len() as u32;
    let steps = along * 4;
    // The line of its middle: out and up.
    let mut line = vec![(p.at[0] * w.size, p.at[1] * w.size)];
    for k in 0..steps {
        let a = open + bend * (k as f64 + 0.5) / steps as f64;
        let l = line[k];
        line.push((l.0 + a.sin() * long / steps as f64, l.1 + a.cos() * long / steps as f64));
    }
    let blunt = p.blunt.min(1.0);
    for j in 0..=along {
        let r = j as f64 / along as f64;
        for i in 0..=across {
            let c = i as f64 / across as f64 * 2.0 - 1.0;
            let tip = 1.0 - mix(0.10, 0.30, blunt) * c.abs().powf(mix(1.0, 2.2, blunt));
            let t = r * mix(1.0, tip, r);
            let k = ((t * steps as f64) as usize).min(steps - 1);
            let f = t * steps as f64 - k as f64;
            let (a, b) = (line[k], line[k + 1]);
            let (o, u) = (mix(a.0, b.0, f), mix(a.1, b.1, f));
            let turned = open + bend * t;
            let inner = out * -turned.cos() + w.axis * turned.sin();
            let half = form(p, r) * wide;
            let hollow = p.cup * c * c * half * (0.35 + 0.65 * (t * PI).sin().max(0.0));
            let ruffle = p.wave * wide * 0.30 * (c * 5.0 + phase).sin() * t.powi(2)
                + p.wave * wide * 0.16 * (c * 11.0 + phase * 2.0).sin() * t.powi(3);
            let dir = side * twist.cos() + inner * twist.sin();
            let at = w.at
                + out * o
                + w.axis * u
                + dir * (c * half * (1.0 - 0.22 * p.cup * c * c))
                + inner * (hollow + ruffle);
            let uv = [
                (own.0 as f64 + 0.5 + c * 0.46) / own.1 as f64,
                (look as f64 + 0.98 - 0.96 * t) / 4.0,
            ];
            to.point(at, V::default(), uv, Sway { leaf: 0.35 * t, ..w.sway });
        }
    }
    let m = across as u32 + 1;
    for j in 0..along as u32 {
        for i in 0..across as u32 {
            let k = base + j * m + i;
            to.q.push([k, k + 1, k + m + 1, k + m]);
        }
    }
    light(to, base as usize, to.q.len() - along * across);
}

/// Smooth normals for the points from `p` on, from the quads from `q` on.
fn light(to: &mut Mesh, p: usize, q: usize) {
    for k in q..to.q.len() {
        let ids = to.q[k];
        let [a, b, c, d] = ids.map(|i| to.p[i as usize]);
        let n = (c - a).cross(d - b);
        ids.iter().for_each(|i| to.n[*i as usize] += n);
    }
    to.n[p..].iter_mut().for_each(|n| *n = n.unit());
}

/// A body turned round the axis: radius and height from below.
#[allow(clippy::too_many_arguments)]
pub fn turned(
    to: &mut Mesh,
    line: &[P2],
    at: V,
    axis: V,
    size: f64,
    n: usize,
    uv: impl Fn(f64, f64) -> P2,
    sway: Sway,
) {
    let x = beside(axis);
    let y = axis.cross(x);
    let (base, first) = (to.p.len(), to.q.len());
    let all: f64 = line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let mut far = 0.0;
    for (k, [r, h]) in line.iter().enumerate() {
        if k > 0 {
            far += (r - line[k - 1][0]).hypot(h - line[k - 1][1]);
        }
        for j in 0..=n {
            let o = (j % n) as f64 / n as f64 * TAU;
            let p = at + (x * o.cos() + y * o.sin()) * (r * size) + axis * (h * size);
            to.point(p, V::default(), uv(j as f64 / n as f64, far / all.max(1e-9)), sway);
        }
    }
    let m = n + 1;
    for k in 0..line.len() - 1 {
        for j in 0..n {
            let i = base + k * m + j;
            to.q.push([i, i + 1, i + m + 1, i + m].map(|i| i as u32));
        }
    }
    light(to, base, first);
    // Both ends of the seam look the same way.
    for k in 0..line.len() {
        let (a, b) = (base + k * m, base + k * m + n);
        let s = (to.n[a] + to.n[b]).unit();
        (to.n[a], to.n[b]) = (s, s);
    }
}

fn head(to: &mut Mesh, h: &Head, w: &Place, far: bool, rng: &mut Rng) {
    let all = columns(h);
    let first = rng.next() * TAU;
    for (k, p) in h.petals.iter().enumerate() {
        let mut one = p.clone();
        if far {
            const MOST: usize = 8;
            one.quads = [1, 1];
            if one.n > MOST {
                one.n = MOST;
                one.size[1] *= p.n as f64 / MOST as f64;
            }
        }
        for i in 0..one.n {
            let round = if one.spiral {
                first + i as f64 * 2.399_963
            } else {
                first + (i as f64 + 0.5 * (k % 2) as f64) / one.n as f64 * TAU + rng.near() * 0.08
            };
            petal(to, &one, (k, all), w, round, rng);
        }
    }
    if h.body.len() > 1 {
        let c = h.petals.len() as f64;
        let uv =
            |x: f64, y: f64| [(c + 0.5 + (x - 0.5) * 0.92) / all as f64, 1.0 - (0.02 + 0.96 * y)];
        turned(to, &h.body, w.at, w.axis, w.size, if far { 6 } else { h.sides }, uv, w.sway);
    }
    let Some(s) = h.seeds.as_ref().filter(|_| !far) else { return };
    let x = beside(w.axis);
    let y = w.axis.cross(x);
    let c = h.petals.len() as f64 + 1.0;
    for i in 0..s.n {
        let t = ((i as f64 + 0.5) / s.n as f64).sqrt();
        let r = mix(s.r[0], s.r[1], t);
        let o = i as f64 * 2.399_963;
        let away = x * o.cos() + y * o.sin();
        let high = s.high * (1.0 - t * t);
        let lean = s.lean.to_radians() * t;
        let dir = (w.axis * lean.cos() + away * lean.sin()).unit();
        let at = w.at + (away * r + w.axis * (s.up + high)) * w.size;
        let long = s.size[1] * w.size * rng.from(0.8, 1.15);
        let wide = s.size[0] * w.size * 0.5;
        let u = (c + 0.08 + 0.84 * (i % 9) as f64 / 9.0) / all as f64;
        let line = [[1.0, 0.0], [s.tip, 1.0]];
        let base = to.p.len() as u32;
        let (a, b) = (beside(dir), dir.cross(beside(dir)));
        for (k, [r, h]) in line.iter().enumerate() {
            for j in 0..4 {
                let o = j as f64 * PI / 2.0;
                let d = a * o.cos() + b * o.sin();
                let v = 1.0 - (0.04 + 0.92 * (0.5 * t + 0.5 * k as f64));
                to.point(
                    at + d * (wide * r) + dir * (h * long),
                    (d + dir * 0.3).unit(),
                    [u, v],
                    w.sway,
                );
            }
        }
        for j in 0..4u32 {
            let n = (j + 1) % 4;
            to.q.push([base + j, base + n, base + 4 + n, base + 4 + j]);
        }
        to.q.push([base + 4, base + 5, base + 6, base + 7]);
    }
}

/// Its colours: a column for each round of petals, four looks from the top.
fn paint(h: &Head) -> Result<Picture, String> {
    let all = columns(h);
    let one = |c: &str, other: [f64; 3]| if c.is_empty() { Ok(other) } else { hex(c) };
    let mut tones = Vec::new();
    for p in &h.petals {
        let c = hex(&p.color)?;
        tones.push([one(&p.foot, c)?, c, one(&p.rim, c)?]);
    }
    let body = one(&h.body_color, [0.05, 0.10, 0.02])?;
    tones.push([body, body, one(&h.body_top, body)?]);
    let s = h.seeds.as_ref();
    let a = s.map_or(Ok(body), |s| hex(&s.color))?;
    let b = s.map_or(Ok(a), |s| one(&s.second, a))?;
    tones.push([a, a, b]);
    let mixed: Result<Vec<_>, _> = h.mixed.iter().map(|c| hex(c)).collect();
    let mixed = mixed?;
    let (cw, ch) = (96, 128);
    let mut out = Picture::new(cw * all, ch * 4);
    let w = out.w;
    rows(&mut out.px, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let (k, look) = (x / cw, y / ch);
            let petals = k < h.petals.len();
            let c = ((x % cw) as f64 + 0.5) / cw as f64 * 2.0 - 1.0;
            let t = if petals {
                1.0 - ((y % ch) as f64 + 0.5) / ch as f64
            } else {
                1.0 - (y as f64 + 0.5) / (ch * 4) as f64
            };
            let [mut foot, mut mid, mut rim] = tones[k];
            if let (true, Some(own)) = (petals && k < 2, mixed.get(look)) {
                foot = if h.petals[k].foot.is_empty() { *own } else { foot };
                rim = if h.petals[k].rim.is_empty() { *own } else { rim };
                mid = *own;
            }
            let seed = (k * 5 + if petals { look * 31 } else { 0 }) as i64;
            let line = noise(c * 14.0 + 40.0, t * 1.6 + 9.0, 999, 999, seed)
                + 0.5 * noise(c * 34.0 + 90.0, t * 2.6 + 9.0, 999, 999, seed + 1)
                - 0.75;
            let blot = noise(c * 1.6 + 20.0, t * 2.2 + 20.0, 999, 999, seed + 2) - 0.5;
            let (f0, f1) = if petals { h.petals[k].stain.into() } else { (0.1, 0.4) };
            let low = 1.0 - smooth(f0, f1.max(f0 + 1e-3), t + line * 0.16 + c * c * 0.05);
            let edge = if k == h.petals.len() {
                smooth(h.body_edge[0], h.body_edge[1], t + blot * 0.03)
            } else {
                smooth(0.62, 1.0, t.max(c.abs()) + blot * 0.12)
            };
            let own =
                1.0 + (hash(look as i64, k as i64, 7) - 0.5) * if petals { 0.16 } else { 0.0 };
            *o = [0, 1, 2].map(|i| {
                let c = mix(mix(mid[i], rim[i], edge), foot[i], low);
                (c * own * (1.0 + 0.20 * line + 0.20 * blot)).clamp(0.0, 1.0) as f32
            });
        }
    });
    Ok(out)
}

/// Heads on the shoots `at`, and their material.
pub fn heads(
    book: &mut Book,
    s: &Spec,
    h: &Head,
    at: &[Shoot],
    far: bool,
    thin: &mut Mesh,
) -> Result<(Mesh, SceneMesh), String> {
    let mut to = Mesh::default();
    let mut rng = Rng::part(s.seed, 31);
    for sh in at {
        let gone = rng.next();
        if s.season == "winter" && gone < 0.9 {
            continue;
        }
        let nod = h.nod.to_radians() * rng.from(0.7, 1.2);
        let over = (sh.out + rng.way() * 0.4).across(sh.dir).unit();
        let axis = (sh.dir * nod.cos() + over * nod.sin()).unit();
        let size = h.scale * rng.from(1.0 - h.differs, 1.0 + h.differs);
        let sway = Sway { own: gone, ..sh.sway };
        let mut foot = sh.at;
        if h.stalk > 0.0 {
            // Its own short stalk, bent where it nods.
            let long = h.stalk * rng.from(0.8, 1.2);
            let bent = |t: f64| {
                let (a, b) = (sh.at + sh.dir * (long * 0.6 * t), sh.at + sh.dir * (long * 0.6));
                a.lerp(b + axis * (long * 0.6 * t), t)
            };
            foot = bent(1.0);
            let (r, sides) = (h.stalk_r, if h.stalk_r > 0.006 { 8 } else { 5 });
            for k in 0..4 {
                let (a, b) = (bent(k as f64 / 4.0), bent((k + 1) as f64 / 4.0));
                crate::dress::stem(thin, a, b, [r; 2], sides, [sway; 2], 0.2);
            }
        }
        let look = (!h.mixed.is_empty()).then(|| (gone * 977.0) as usize % h.mixed.len().min(4));
        head(&mut to, h, &Place { at: foot, axis, size, sway, look }, far, &mut rng);
    }
    let c = book.picture("flower", paint(h)?.jpeg(true, 90)?);
    let m = book.material(SceneMaterial {
        name: "petal".into(),
        base_color: [1.0; 4],
        base_color_texture: Some(c),
        roughness: h.rough as f32,
        double_sided: true,
        plant: Some(ScenePlant {
            kind: "petal",
            through: h.through.map(|x| x as f32),
            under: [1.0; 3],
            seasons: 1,
            season: 0,
            gone: h.gone.map(|x| x as f32),
            wind: s.wind as f32,
        }),
        ..SceneMaterial::default()
    });
    let mesh = to.scene("flowers", m);
    Ok((to, mesh))
}

/// Where heads stand on a bush: at the ends of its outermost shoots.
pub fn places(s: &Spec, h: &Head, g: &Grown) -> Vec<Shoot> {
    if s.habit == "tuft" {
        return g.shoots.clone();
    }
    let o = Leaves { n: h.n, per: 1, twigs: 0, shoot: 0.0, stand: h.stand, ..Leaves::default() };
    crate::grow::flowering(s, &o, g)
}
