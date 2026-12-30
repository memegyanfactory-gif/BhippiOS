//! Puts leaves, flowers and fruit on the shoots.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::flowers::turned;
use crate::grow::Shoot;
use crate::leaf::{Blade, LOOKS, Stand, blade, look};
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::spec::*;
use crate::spray::{self, Card, Spray};

/// A straight thin stem of a few quads.
#[allow(clippy::too_many_arguments)]
pub fn stem(to: &mut Mesh, a: V, b: V, r: [f64; 2], n: usize, sway: [Sway; 2], tile: f64) {
    let d = (b - a).unit();
    let x = beside(d);
    let y = d.cross(x);
    let base = to.p.len() as u32;
    let long = (b - a).len();
    for (k, (p, r)) in [(a, r[0]), (b, r[1])].into_iter().enumerate() {
        for j in 0..=n {
            let o = (j % n) as f64 / n as f64 * TAU;
            let w = x * o.cos() + y * o.sin();
            to.point(p + w * r, w, [j as f64 / n as f64, -(k as f64) * long / tile], sway[k]);
        }
    }
    let m = n as u32 + 1;
    for j in 0..n as u32 {
        to.q.push([base + j, base + j + 1, base + m + j + 1, base + m + j]);
    }
}

/// How many leaves are there in a season, and which row of the picture each
/// one takes, by its own number.
pub fn season(s: &Spec, l: &LeafSpec, own: f64) -> Option<usize> {
    match s.season.as_str() {
        "spring" if l.petal => Some(0),
        "autumn" if l.petal => Some(2),
        "spring" => (own < 0.86).then_some(0),
        "autumn" if !l.evergreen => (own > 0.10).then_some(if own < 0.38 { 3 } else { 2 }),
        "winter" if !l.evergreen => None,
        _ => Some(1),
    }
}

/// Where a side twig leaves its shoot, and how long it is beside it.
fn twig_at(k: usize, n: usize) -> f64 {
    0.12 + 0.70 * (k as f64 + 0.3) / n.max(1) as f64
}

fn twig_long(t: f64) -> f64 {
    0.22 + 0.55 * (1.0 - t)
}

impl Leaves {
    /// About how many leaves a shoot has with its side twigs.
    pub fn on_shoot(&self) -> f64 {
        let more: f64 = (0..self.twigs).map(|k| twig_long(twig_at(k, self.twigs))).sum();
        (self.per.max(1) as f64 * (1.0 + more)).max(1.0)
    }
}

pub struct Dress<'a> {
    pub s: &'a Spec,
    pub o: &'a Leaves,
    pub l: &'a LeafSpec,
    blades: Vec<Blade>,
}

/// What the leaves of a plant go into.
#[derive(Default)]
pub struct Green {
    /// Leaves cut out of quads.
    pub leaf: Mesh,
    /// Shoots as pictures with holes.
    pub spray: Mesh,
    /// How many leaves both are.
    pub n: usize,
}

impl<'a> Dress<'a> {
    pub fn new(s: &'a Spec, o: &'a Leaves, l: &'a LeafSpec) -> Dress<'a> {
        let blades = [(0.6, 0.4), (1.0, 1.0), (1.5, 0.7), (0.8, 1.7), (1.2, -0.3), (1.0, 1.3)]
            .iter()
            .map(|(f, c)| blade(l, l.fold * f, l.curl * c))
            .collect();
        Dress { s, o, l, blades }
    }

    /// Each leaf one flat picture.
    pub fn flat(s: &'a Spec, o: &'a Leaves, l: &'a LeafSpec, card: Blade) -> Dress<'a> {
        Dress { s, o, l, blades: vec![card] }
    }

    /// Leaves on all shoots. `far`: at most so many pictures and nothing
    /// else, each as much larger as there are fewer.
    pub fn shoots(
        &self,
        all: &[Shoot],
        spray: &Spray,
        far: Option<usize>,
        to: &mut Green,
        thin: &mut Mesh,
    ) {
        let mut rng = Rng::part(self.s.seed, 8);
        if self.s.season == "winter" && !self.l.evergreen && !self.l.petal {
            self.bare(all, far, thin, &mut rng);
            return;
        }
        if let Some(most) = far {
            let each = (all.len() as f64 / most as f64).max(1.0);
            let scale = each.sqrt().min(3.2) * 1.12;
            let mut k = 0.0;
            while (k as usize) < all.len() {
                self.card(&all[k as usize], spray, scale, 0.0, &mut to.spray, &mut rng);
                k += each;
            }
            return;
        }
        // Those one may stand beside are cut out: outside and low.
        let low = |sh: &Shoot| {
            let some = hash((sh.at.x * 997.0) as i64, (sh.at.z * 997.0) as i64, 3);
            sh.at.y - 5.0 * sh.seen - 1.4 * some
        };
        let mut order: Vec<f64> = all.iter().map(low).collect();
        order.sort_by(f64::total_cmp);
        let share = (order.len() as f64 * self.o.fine) as usize;
        let edge = order.get(share).copied().unwrap_or(f64::MAX);
        // Large ones are folded along their shoot.
        let o_fold = if spray.x > 0.30 { 0.42 } else { 0.0 };
        for sh in all {
            if low(sh) < edge {
                to.n += self.shoot(sh, Y, &mut to.leaf, thin, &mut rng);
            } else {
                self.card(sh, spray, 1.0, o_fold, &mut to.spray, &mut rng);
                to.n += spray.leaves;
            }
        }
    }

    /// Winter: only the twigs, as narrow strips, for there are very many.
    fn bare(&self, all: &[Shoot], far: Option<usize>, to: &mut Mesh, rng: &mut Rng) {
        let o = self.o;
        let most = far.unwrap_or(62_000);
        let each = (all.len() as f64 / most as f64).max(1.0);
        let more = if far.is_some() { 0 } else { most / all.len().max(1) };
        let sides = more.saturating_sub(1).min(o.twigs);
        let wide = 0.0026 * each.sqrt().min(3.0);
        let mut strip = |at: V, dir: V, long: f64, wide: f64, sway: Sway, rng: &mut Rng| {
            let side = turn(beside(dir), dir, rng.next() * TAU);
            let end = at + dir * long - Y * (o.droop * 0.35 * long);
            let up = side.cross(dir);
            let up = if up.y < 0.0 { up * -1.0 } else { up };
            let base = to.p.len() as u32;
            for (p, w) in [(at, wide), (end, wide * 0.45)] {
                for x in [-1.0, 1.0] {
                    let n = (up + side * (x * 0.8)).unit();
                    to.point(p + side * (x * w), n, [0.5 + 0.02 * x, 0.5], sway);
                }
            }
            to.q.push([base, base + 1, base + 3, base + 2]);
        };
        let mut k = 0.0;
        while (k as usize) < all.len() {
            let sh = &all[k as usize];
            strip(sh.at, sh.dir, sh.long, wide, sh.sway, rng);
            let flat = beside(sh.dir);
            for i in 0..sides {
                let t = twig_at(i, sides);
                let a = (o.fork + rng.near() * 13.0).to_radians();
                let way = turn(flat, sh.dir, i as f64 * 2.4 + rng.near());
                let dir = (sh.dir * a.cos() + way * a.sin()).unit();
                let long = sh.long * twig_long(t) * rng.from(0.7, 1.1);
                strip(sh.at + sh.dir * (sh.long * t), dir, long, wide * 0.7, sh.sway, rng);
            }
            k += each;
        }
    }

    /// All of them cut out of quads.
    pub fn cut(&self, all: &[Shoot], to: &mut Green, thin: &mut Mesh) {
        let mut rng = Rng::part(self.s.seed, 8);
        for sh in all {
            to.n += self.shoot(sh, Y, &mut to.leaf, thin, &mut rng);
        }
    }

    fn card(&self, sh: &Shoot, spray: &Spray, scale: f64, fold: f64, to: &mut Mesh, rng: &mut Rng) {
        let o = self.o;
        let own = rng.next();
        let (a, b, c) = (rng.near(), rng.near(), rng.near());
        let light = (1.0 - sh.seen) * 2.0 + 1.6 * rng.next();
        let Some(row) = season(self.s, self.l, own) else { return };
        let want = Y * (0.25 + o.sky) + sh.out * 0.8 + v(a, b, c) * (0.8 * (1.15 - o.sky));
        let card = Card {
            at: sh.at,
            way: sh.dir,
            up: want.across(sh.dir).unit(),
            scale: scale * sh.long / o.shoot,
            fold: if c > 0.3 { -fold } else { fold },
            droop: o.droop * 0.4,
            look: ((light * spray::LOOKS as f64 / 3.0) as usize).min(spray::LOOKS - 1),
            row,
        };
        spray.put(to, &card, Sway { own, ..sh.sway }, sh.out, 0.62);
        if self.l.petal {
            // Flowers are round: a second one across the first.
            let up = card.way.cross(card.up);
            spray.put(to, &Card { up, ..card }, Sway { own, ..sh.sway }, sh.out, 0.62);
        }
    }

    /// One shoot with its side twigs and its leaves; how many. `sky`: where up
    /// is.
    pub fn shoot(
        &self,
        sh: &Shoot,
        sky: V,
        leaf: &mut Mesh,
        thin: &mut Mesh,
        rng: &mut Rng,
    ) -> usize {
        let o = self.o;
        let mut n = self.twig(sh, sky, leaf, thin, rng);
        let flat = sh.dir.cross(sky.across(sh.dir).unit());
        for k in 0..o.twigs {
            let t = twig_at(k, o.twigs);
            let a = (o.fork + rng.near() * 13.0).to_radians();
            let side = flat * if k % 2 == 0 { 1.0 } else { -1.0 } + sky * (0.40 * rng.near());
            let one = Shoot {
                at: sh.at + sh.dir * (sh.long * t),
                dir: (sh.dir * a.cos() + side.unit() * a.sin()).unit(),
                long: sh.long * twig_long(t) * rng.from(0.85, 1.15),
                hangs: false,
                ..*sh
            };
            n += self.twig(&one, sky, leaf, thin, rng);
        }
        n
    }

    /// One of many small flowers that make a cone along a shoot or a ball at
    /// its end; each looks outwards.
    fn floret(&self, sh: &Shoot, k: usize, per: usize, r: [f64; 5], leaf: &mut Mesh) -> usize {
        let [a, b, c, e, own] = r;
        let o = self.o;
        let Some(row) = season(self.s, self.l, own) else { return 0 };
        let round = k as f64 * 2.399_963 + a * 0.2;
        let x = beside(sh.dir);
        let side = turn(x, sh.dir, round);
        let t = (k as f64 + 0.5) / per as f64;
        let scale = sh.long / o.shoot;
        let (at, out) = if o.way == "ball" {
            let up = mix(1.0, -0.55, t);
            let d = side * (1.0 - up * up).max(0.0).sqrt() + sh.dir * up;
            // Some lie deeper, so that one does not look through.
            let deep = if k % 4 == 3 { 0.78 } else { 1.0 };
            (sh.at + sh.dir * sh.long + d * (o.wide * scale * deep * (1.0 + 0.09 * b)), d)
        } else {
            // More of them where the cone is wide.
            let t = t.powf(1.25);
            let form = (1.0 - t).powf(0.65) * smooth(-0.10, 0.16, t);
            let far = o.wide * scale * form * (0.72 + 0.32 * c);
            (sh.at + sh.dir * (sh.long * t) + side * far, (side + sh.dir * 0.45).unit())
        };
        let wild = if o.way == "ball" { 0.60 } else { 0.35 };
        let up = (out + (x * e + sh.dir * b + side * a) * wild).unit();
        let way = turn(beside(up), up, own * TAU);
        let size = o.size * (0.82 + 0.36 * c);
        let one = &self.blades[(own * 6.0) as usize % self.blades.len()];
        let looks = if one.looks > 0 { one.looks } else { LOOKS };
        let look = ((own * 7.0).fract() * looks as f64) as usize;
        let stand = Stand { at, way, up, size };
        one.put(leaf, &stand, look.min(looks - 1), row, Sway { own, ..sh.sway }, out, 0.45);
        1
    }

    fn twig(&self, sh: &Shoot, sky: V, leaf: &mut Mesh, thin: &mut Mesh, rng: &mut Rng) -> usize {
        if !sh.hangs {
            let r = (sh.long * 0.010).clamp(0.0011, 0.004);
            let end = sh.at + sh.dir * sh.long;
            // A bunch hangs on what is no more than a line.
            let sides = if self.o.way == "ball" && self.o.per < 20 { 2 } else { 3 };
            stem(thin, sh.at, end, [r, r * 0.5], sides, [sh.sway; 2], 0.2);
            if self.o.way == "ball" && self.o.per >= 40 {
                // Its inside is dark.
                let r = self.o.wide * sh.long / self.o.shoot * 0.70;
                let line = [[0.05, -1.0], [0.75, -0.66], [1.0, 0.0], [0.75, 0.66], [0.05, 1.0]];
                turned(thin, &line, end, sh.dir, r, 8, |x, y| [x, y], sh.sway);
            }
        }
        let mut n = 0;
        let o = self.o;
        let per = ((o.per as f64 * sh.long / o.shoot).round() as usize).max(1);
        let x = beside(sh.dir);
        let first = rng.next() * TAU;
        for k in 0..per {
            let (t, round) = match o.way.as_str() {
                // Two at each knot, each pair across the last.
                "opposite" => {
                    let knot = k / 2;
                    let knots = per.div_ceil(2);
                    (
                        (knot as f64 + 1.0) / knots as f64,
                        (knot % 4) as f64 * FRAC_PI_2 + (k % 2) as f64 * PI,
                    )
                }
                // Left and right in one plane.
                "flat" => ((k as f64 + 0.7) / per as f64, (k % 2) as f64 * PI),
                // Whorls on short knobs (larch, cedar).
                "tufts" => {
                    let knots = (per / 14).max(1);
                    let k = k as f64;
                    (((k / 14.0).floor() + 0.6) / knots as f64, k * 2.399_963)
                }
                // Long needles round the young end (pine).
                "brush" => (0.30 + 0.70 * (k as f64 + 1.0) / per as f64, k as f64 * 2.399_963),
                // The petals of one bloom, the inner ones first.
                "bloom" => (1.0, k as f64 * 2.399_963),
                "rosette" => (0.72 + 0.28 * (k as f64 + 1.0) / per as f64, k as f64 * 2.399_963),
                _ => ((k as f64 + 0.8) / per as f64, k as f64 * 2.399_963),
            };
            let own = rng.next();
            let (a, b, c, e) = (rng.near(), rng.near(), rng.next(), rng.near());
            if o.way == "panicle" || o.way == "ball" {
                n += self.floret(sh, k, per, [a, b, c, e, own], leaf);
                continue;
            }
            let Some(row) = season(self.s, self.l, own) else { continue };
            let bloom = o.way == "bloom";
            let end = !sh.hangs && k + 1 == per && o.way != "opposite" && !bloom;
            let at = sh.at + sh.dir * (sh.long * t.min(1.0));
            let side = if o.way == "flat" {
                // The plane lies towards the sky.
                let flat = sh.dir.cross((sky + sh.out * 0.3).across(sh.dir).unit());
                turn(flat, sh.dir, round + a * 0.25)
            } else {
                turn(x, sh.dir, first + round + a * 0.3)
            };
            let part = k as f64 / (per - 1).max(1) as f64;
            let open = match () {
                () if end => 0.15,
                () if bloom => (o.angle * mix(o.inner, 1.0, part.powf(0.8)) + 5.0 * b).to_radians(),
                () => (o.angle + 14.0 * b).to_radians(),
            };
            let mut way = sh.dir * open.cos() + side * open.sin();
            way = (way - sky * (o.droop * 1.1) + sh.out * 0.18).unit();
            let want = sky * (0.35 + o.sky) + sh.out * 0.55 + v(a, b, e) * (0.75 * (1.1 - o.sky));
            let want = if bloom { sh.dir } else { want };
            let up = want.across(way).unit();
            let size = o.size
                * if bloom { mix(0.5 + 0.5 * o.inner, 1.0, part) } else { 1.0 }
                * (0.80 + 0.36 * c)
                * if end { 0.85 } else { 1.0 };
            // In the sun paler, in the shade dark.
            let light = (1.0 - sh.seen) * 1.9 + 2.0 * rng.next() - 0.3 * up.dot(sky);
            let look = if self.l.petal {
                ((own * 7.0).fract() * LOOKS as f64) as usize
            } else {
                look(light / 3.0, k + 2 >= per, own)
            };
            let one = &self.blades[(own * 6.0) as usize % self.blades.len()];
            let stand = Stand { at, way, up, size };
            let sway = Sway { own, ..sh.sway };
            one.put(leaf, &stand, look, row, sway, sh.out, 0.38);
            n += 1;
        }
        n
    }
}
