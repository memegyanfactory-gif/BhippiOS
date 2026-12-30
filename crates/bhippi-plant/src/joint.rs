//! Where strong wood grows out of other wood. Both skins are drawn onto one
//! smooth surface there, as if a cloth lay over them: the limb's foot flows
//! into the trunk, the light runs on, and no edge shows.

use std::f64::consts::TAU;

use crate::grow::Grown;
use crate::math::*;
use crate::spec::Spec;
use crate::wood::{Way, girth};

/// The middle of a piece of wood, with its thickness.
struct Line {
    p: Vec<V>,
    r: Vec<f64>,
    s: Vec<f64>,
}

/// The nearest place on it: how far it is, which way it looks from there, how
/// thick the wood is and how far along it lies.
struct Near {
    far: f64,
    way: V,
    r: f64,
    s: f64,
    y: f64,
}

impl Line {
    fn new(w: &Way<'_>, from: f64, to: f64, step: f64) -> Line {
        let (from, to) = (from.max(0.0), to.min(w.long()));
        let n = (((to - from) / step).ceil() as usize).clamp(2, 120);
        let mut l = Line { p: vec![], r: vec![], s: vec![] };
        for k in 0..=n {
            let s = mix(from, to, k as f64 / n as f64);
            let (p, r, _) = w.get(s);
            l.p.push(p);
            l.r.push(r);
            l.s.push(s);
        }
        l
    }

    fn near(&self, q: V) -> Near {
        let mut best = (f64::MAX, 0, 0.0);
        for k in 0..self.p.len() - 1 {
            let (a, d) = (self.p[k], self.p[k + 1] - self.p[k]);
            let t = ((q - a).dot(d) / d.dot(d).max(1e-12)).clamp(0.0, 1.0);
            let e = q - (a + d * t);
            let l = e.dot(e);
            if l < best.0 {
                best = (l, k, t);
            }
        }
        let (_, k, t) = best;
        let c = self.p[k].lerp(self.p[k + 1], t);
        let along = (self.p[k + 1] - self.p[k]).unit();
        let e = q - c;
        // Beyond an end it is round.
        let past = k + 2 == self.p.len() && t == 1.0 || k == 0 && t == 0.0;
        let way = if past { e.unit() } else { e.across(along).unit() };
        Near {
            far: e.len(),
            way,
            r: mix(self.r[k], self.r[k + 1], t),
            s: mix(self.s[k], self.s[k + 1], t),
            y: c.y,
        }
    }
}

pub struct Joint {
    pub parent: usize,
    pub child: usize,
    on: Line,
    limb: Line,
    /// How wide the hollow between both is filled.
    pub soft: f64,
    trunk: bool,
    /// Between which places of the parent the limb touches its skin, and how
    /// far along the limb that goes.
    pub along: [f64; 2],
    pub out: f64,
    pub r: f64,
}

/// Lets the feet of strong limbs run down into the wood they come from, so
/// that they rise out of it as roots rise out of the ground.
pub fn sink(g: &mut Grown, least: f64) {
    let mut moved = vec![0usize; g.branches.len()];
    for i in 0..g.branches.len() {
        let Some((on, at)) = g.branches[i].on else { continue };
        if g.branches[i].root || g.branches[i].r[0] < least || g.branches[i].p.len() < 4 {
            continue;
        }
        let par = &g.branches[on];
        let k = at.min(par.p.len() - 1);
        let along = (par.p[(k + 1).min(par.p.len() - 1)] - par.p[k.saturating_sub(1)]).unit();
        let (big, c) = (par.r[k], par.p[k]);
        let b = &g.branches[i];
        let (r, from) = (b.r[0], b.p[0]);
        let off = (from - c).across(along);
        let far = off.len();
        if far < big * 0.30 || far < 1e-6 {
            continue;
        }
        let low = c + along * (from - c).dot(along);
        let long = r * 2.4 + big * 0.35;
        let out = off.unit();
        let place = |t: f64, k: f64| low - along * (long * t) + out * (far * k);
        let (a, m) = (place(1.0, 0.45), place(0.5, 0.84));
        let (sway, b) = (b.sway.first().copied().unwrap_or(0.0), &mut g.branches[i]);
        b.p.splice(0..0, [a, m]);
        b.r.splice(0..0, [r * 0.60, r * 0.88]);
        b.sway.splice(0..0, [sway; 2]);
        moved[i] = 2;
    }
    for b in &mut g.branches {
        if let Some((on, at)) = &mut b.on {
            *at += moved[*on];
        }
    }
}

/// All joints of strong wood.
pub fn joints(g: &Grown, s: &Spec) -> Vec<Joint> {
    let least = (s.trunk.r * 0.13).clamp(0.030, 0.075);
    let mut all = Vec::new();
    for (child, c) in g.branches.iter().enumerate() {
        let Some((parent, k)) = c.on else { continue };
        let r = c.r[c.r.len().min(3) - 1];
        if c.root || c.p.len() < 4 || r < least {
            continue;
        }
        let par = &g.branches[parent];
        let (w, pw) = (Way::new(c), Way::new(par));
        let (big, at) = (par.r[k], pw.at[k]);
        let soft = (r * 0.95).min(big * 0.42);
        let limb = Line::new(&w, 0.0, 9.0 * r + 3.0 * big, r * 0.35);
        let on = Line::new(&pw, at - 3.0 * big - 3.0 * r, at + 4.0 * big + 9.0 * r, big * 0.3);
        let trunk = par.on.is_none() && s.trunk.stems <= 1;
        let mut j = Joint {
            parent,
            child,
            on,
            limb,
            soft,
            trunk,
            along: [f64::MAX, f64::MIN],
            out: 0.0,
            r,
        };
        for (p, s) in j.limb.p.iter().zip(&j.limb.s) {
            let n = j.on.near(*p);
            if n.far - n.r < r + soft {
                j.along = [j.along[0].min(n.s), j.along[1].max(n.s)];
                j.out = *s;
            }
        }
        j.along = [j.along[0] - r * 1.4 - soft, j.along[1] + r * 0.8 + soft];
        all.push(j);
    }
    all
}

impl Joint {
    /// How far a place lies outside the limb's skin or the parent's, and which
    /// way out is.
    fn over(&self, s: &Spec, limb: bool, q: V) -> (f64, V) {
        if limb {
            let n = self.limb.near(q);
            return (n.far - n.r, n.way);
        }
        let n = self.on.near(q);
        let k = if self.trunk {
            let o = (-n.way.z).atan2(n.way.x).rem_euclid(TAU);
            girth(s, true, n.way, n.y, n.r, o, n.s)
        } else {
            1.0
        };
        (n.far - n.r * k, n.way)
    }

    /// Draws a place of one skin onto the surface both share, with the way out
    /// there; nothing if it is too far from the other one, or deep in it.
    pub fn draw(&self, s: &Spec, limb: bool, from: V, out: V) -> Option<(V, V)> {
        let soft = self.soft;
        let (far, _) = self.over(s, !limb, from);
        if far > soft || far < -soft * 1.1 {
            return None;
        }
        // The soft lesser of both distances, and which way it grows.
        let both = |p: V| {
            let a = (p - from).dot(out);
            let (b, way) = self.over(s, !limb, p);
            let h = (1.0 - (a - b).abs() / soft).max(0.0);
            let w = if a < b { 1.0 - h * 0.5 } else { h * 0.5 };
            (a.min(b) - h * h * soft * 0.25, out * w + way * (1.0 - w), a - b)
        };
        let mut p = from;
        for _ in 0..5 {
            let (d, g, _) = both(p);
            p -= g * (d / g.dot(g).max(0.18)).clamp(-soft * 0.5, soft * 0.5);
        }
        let (_, g, side) = both(p);
        let n = g.unit();
        // Where one skin ends and the other goes on: a ragged line, and what
        // runs on below it lies a little deeper.
        let rag = noise(p.y * 24.0 + 60.0, (p.x + p.z * 1.7) * 24.0 + 90.0, 9999, 9999, 7) - 0.5;
        let side = side / soft + rag * if limb { -0.8 } else { 0.8 };
        Some((p - n * (soft * 0.12 * smooth(-0.12, 0.30, side)), n))
    }
}
