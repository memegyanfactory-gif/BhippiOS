//! Parts that find their own place on the body: the frame round a
//! windscreen, the slats over a rear window, the net behind a race car's side
//! window, small wings at the corners of a nose. They follow the panels' own
//! borders and the body's surface, so they fit whatever body they are put on.

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::{self, mat};
use crate::shop::{Cloth, Shop};
use crate::spec::{P2, P3, Side};

/// A frame along a panel's borders: smooth lines, round corners, straight
/// across the middle, in one piece.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Surround {
    /// The panel it goes round, such as the windscreen's glass.
    pub panel: String,
    /// Along which of its sides, one after the other: 0 below, 1 right, 2
    /// above, 3 left. An open car's windscreen has `12`.
    pub s: String,
    /// Or along these curves, each up to where it meets the next: the edge of
    /// an open car's cockpit is `["belt", "backhead"]`.
    pub c: Vec<String>,
    /// From where along the first of them, 0 to 1.
    pub from: f64,
    /// Which way it stands up, everywhere the same; else away from the panel.
    pub up: Option<P3>,
    /// How round its corners are.
    pub r: f64,
    /// Across the glass, and how high it stands.
    pub w: f64,
    pub h: f64,
    /// Rounding of its own edges.
    pub edge: f64,
    /// Moved into the panel, and up from it.
    pub off: f64,
    pub lift: f64,
    /// How far its ends run on into the body.
    pub foot: f64,
    /// Small waves of the border up to this much are left out.
    pub even: f64,
    pub m: String,
}

impl Default for Surround {
    fn default() -> Self {
        Self {
            panel: "windshield".into(),
            s: "12".into(),
            c: Vec::new(),
            from: 0.0,
            up: None,
            r: 0.05,
            w: 0.03,
            h: 0.024,
            edge: 0.008,
            off: 0.0,
            lift: -0.010,
            foot: 0.03,
            even: 0.009,
            m: "gloss".into(),
        }
    }
}

/// Slats over a sloping window, between two rails.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Slats {
    pub panel: String,
    pub n: usize,
    /// From where to where up the panel, 0 to 1.
    pub v: P2,
    /// How far its rails stay away from the panel's sides.
    pub inset: f64,
    pub w: f64,
    pub h: f64,
    /// Their lower edges stand away from the glass by this many degrees.
    pub tilt: f64,
    pub lift: f64,
    /// How wide the rails are; 0: none.
    pub rail: f64,
    pub m: String,
}

impl Default for Slats {
    fn default() -> Self {
        Self {
            panel: "backlight".into(),
            n: 6,
            v: [0.16, 0.86],
            inset: 0.07,
            w: 0.062,
            h: 0.005,
            tilt: 24.0,
            lift: 0.004,
            rail: 0.018,
            m: "gloss".into(),
        }
    }
}

/// A race car's window net: flat straps, crossing, right behind the window.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Net {
    pub panel: String,
    /// Straps standing and lying.
    pub n: [usize; 2],
    pub w: f64,
    pub inset: f64,
    /// How far behind the window.
    pub back: f64,
    pub m: String,
    pub both: bool,
}

impl Default for Net {
    fn default() -> Self {
        Self {
            panel: "glass_f".into(),
            n: [8, 4],
            w: 0.02,
            inset: 0.03,
            back: 0.03,
            m: "rubber".into(),
            both: false,
        }
    }
}

/// A small wing that grows out of the body: a race car's canard, a fence, a
/// drip rail.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fin {
    /// Its root, front end first: places on the body as seen from `v`.
    pub p: Vec<Vec<f64>>,
    pub v: Side,
    pub on: Option<String>,
    /// How far it stands out, at places evenly along the root.
    pub out: Vec<f64>,
    /// Degrees it rises outwards, and how much more it curls up at its tip.
    pub up: f64,
    pub curl: f64,
    /// An upright edge at its tip.
    pub lip: f64,
    pub thick: f64,
    pub m: String,
    pub both: bool,
}

impl Default for Fin {
    fn default() -> Self {
        Self {
            p: Vec::new(),
            v: Side::S,
            on: None,
            out: vec![0.05, 0.09],
            up: 4.0,
            curl: 0.008,
            lip: 0.012,
            thick: 0.005,
            m: "carbon".into(),
            both: true,
        }
    }
}

/// A lip that grows out of the body along a line across it: a boot's
/// ducktail, the edge over a tail lamp. It leaves the surface level, rises to
/// its edge, drops back to the body behind it and runs out at its ends.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lip {
    /// Where its edge stands, from the middle outwards: places on the body as
    /// seen from `v`.
    pub p: Vec<Vec<f64>>,
    pub v: Side,
    pub on: Option<String>,
    /// How far before the edge it starts to rise.
    pub chord: f64,
    /// How high its edge stands over the body, and how far out behind.
    pub rise: f64,
    pub over: f64,
    /// Over which share of its length it runs out.
    pub ends: f64,
    /// How thick the edge is.
    pub edge: f64,
    /// A shut line that goes through it, as wide as `gap`.
    pub cut: Option<String>,
    pub gap: f64,
    pub m: String,
}

impl Default for Lip {
    fn default() -> Self {
        Self {
            p: Vec::new(),
            v: Side::T,
            on: None,
            chord: 0.14,
            rise: 0.04,
            over: 0.012,
            ends: 0.25,
            edge: 0.008,
            cut: None,
            gap: 0.004,
            m: "paint".into(),
        }
    }
}

/// A rise that grows out of the body along a line: the humps behind an open
/// car's headrests, a tail fin, a bulge over an engine. It runs out softly
/// into the surface on both sides.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hump {
    /// The line it follows: places on the body as seen from `v`.
    pub p: Vec<Vec<f64>>,
    pub v: Side,
    pub on: Option<String>,
    /// How far it reaches to both sides, at places evenly along the line:
    /// [towards the left or up, the other way].
    pub w: Vec<P2>,
    /// How high it is at such places.
    pub h: Vec<f64>,
    /// Which share of its half width is level on top.
    pub flat: f64,
    pub m: String,
    pub both: bool,
}

impl Default for Hump {
    fn default() -> Self {
        Self {
            p: Vec::new(),
            v: Side::T,
            on: None,
            w: vec![[0.12, 0.12]],
            h: vec![0.05],
            flat: 0.1,
            m: "paint".into(),
            both: true,
        }
    }
}

fn mirrored(p: V) -> V {
    v(-p.x, p.y, p.z)
}

/// A line whose points know which way is up from the surface.
struct Track {
    line: Line,
    up: Vec<V>,
}

impl Track {
    fn at(&self, s: f64) -> (V, V) {
        let l = &self.line;
        let i = l.at.partition_point(|a| *a <= s).clamp(1, l.p.len() - 1);
        let span = l.at[i] - l.at[i - 1];
        let t = if span > 1e-12 { ((s - l.at[i - 1]) / span).clamp(0.0, 1.0) } else { 0.0 };
        (l.p[i - 1].lerp(l.p[i], t), self.up[i - 1].lerp(self.up[i], t).unit())
    }
}

fn panel<'a>(shop: &'a Shop, name: &str) -> Result<&'a ([Line; 4], Option<String>), String> {
    shop.sides.get(name).ok_or_else(|| format!("there is no panel {name}"))
}

/// Whether a border lies in the vehicle's middle.
fn in_the_middle(l: &Line) -> bool {
    l.p.iter().all(|p| p.x.abs() < 1e-5)
}

/// Curves one after the other, each cut where it meets its neighbours.
fn chain(shop: &Shop, names: &[String], from: f64) -> Result<Vec<Line>, String> {
    let all: Vec<Line> =
        names.iter().map(|c| Ok(shop.line(c)?.line.clone())).collect::<Result<_, String>>()?;
    let n = all.len();
    let mut ends: Vec<[Option<f64>; 2]> = vec![[None; 2]; n];
    for k in 1..n {
        let (a, b, off) = crate::panel::crossing(&all[k - 1], &all[k]);
        if off > 0.06 {
            return Err(format!("{} and {} do not meet", names[k - 1], names[k]));
        }
        (ends[k - 1][1], ends[k][0]) = (Some(a), Some(b));
    }
    let mut out = Vec::with_capacity(n);
    for (l, e) in all.iter().zip(&ends) {
        let long = l.length();
        let far = |s: f64| if s < long / 2.0 { long } else { 0.0 };
        let (a, b) = match *e {
            [Some(a), Some(b)] => (a, b),
            [None, Some(b)] => (mix(far(b), b, from), b),
            [Some(a), None] => (a, far(a)),
            _ => (long * from, long),
        };
        let mut part = l.part(a, b);
        // A curve that ends in the middle does so exactly.
        if let Some(q) = part.p.last_mut().filter(|q| q.x.abs() < 1e-4) {
            q.x = 0.0;
        }
        out.push(part);
    }
    Ok(out)
}

pub(crate) fn surround(shop: &Shop, s: &Surround) -> Result<Geo, String> {
    let mid = |p: V| p.x.abs() < 1e-5;
    let even = |l: &Line| l.faired(s.even, 0.7, [mid(l.p[0]), mid(l.p[l.p.len() - 1])]);
    let fixed = s.up.map(|u| V::of(u).unit());
    // Each border by itself: even, with the way up from the glass.
    let runs: Vec<Track> = if s.c.is_empty() {
        let (sides, on) = panel(shop, &s.panel)?;
        let master = shop.master(on.as_deref())?;
        let bare = Cloth::bare(sides);
        let out = master.snap(bare.at(0.5, 0.5).0).1;
        let order = s.s.chars().filter_map(|c| c.to_digit(10)).map(|d| d as usize);
        order
            .filter(|d| *d < 4)
            .map(|k| {
                let line = even(&sides[k]);
                let long = line.length().max(1e-9);
                let up = (line.at.iter().zip(&line.p))
                    .map(|(at, p)| {
                        let t = at / long;
                        let (a, b) = match k {
                            0 => (t, 0.2),
                            1 => (0.8, t),
                            2 => (1.0 - t, 0.8),
                            _ => (0.2, 1.0 - t),
                        };
                        let n = line.tangent(*at).cross(bare.at(a, b).0 - *p).unit();
                        fixed.unwrap_or(if n.dot(out) < 0.0 { n * -1.0 } else { n })
                    })
                    .collect();
                Track { line, up }
            })
            .collect()
    } else {
        let on = shop.line(&s.c[0])?.on.clone();
        let master = shop.master(Some(&on))?;
        chain(shop, &s.c, s.from)?
            .iter()
            .map(|l| {
                let line = even(l);
                let up = line.p.iter().map(|p| fixed.unwrap_or_else(|| master.snap(*p).1));
                Track { up: up.collect(), line }
            })
            .collect()
    };
    if runs.is_empty() {
        return Err("a frame needs the sides it runs along, such as 12".into());
    }
    let first = runs[0].line.p[0];
    let last = &runs[runs.len() - 1].line;
    let last = last.p[last.p.len() - 1];
    let ring = runs.len() > 2 && !mid(first) && (first - last).len() < 1e-4;
    let n = runs.len();
    let joins = if ring { n } else { n - 1 };
    // The corners: cut both ways off and bend across, by the tangents, for
    // close to a corner a border often dips.
    let mut trim = vec![[0.0f64; 2]; n];
    let mut bows: Vec<Vec<(V, V)>> = Vec::new();
    for k in 0..joins {
        let (a, b) = (&runs[k], &runs[(k + 1) % n]);
        let (la, lb) = (a.line.length(), b.line.length());
        let off = s.r.min(la * 0.45).min(lb * 0.45);
        let ((pa, ua), (pb, ub)) = (a.at(la - off), b.at(off));
        let (ta, tb) = (a.line.tangent(la - off), b.line.tangent(off));
        // Where the two ways come closest to each other.
        let d = pb - pa;
        let c = ta.dot(tb);
        let det = 1.0 - c * c;
        let knee = if det > 0.02 {
            let x = (d.dot(ta) - d.dot(tb) * c) / det;
            let y = (d.dot(ta) * c - d.dot(tb)) / det;
            (pa + ta * x).lerp(pb + tb * y, 0.5)
        } else {
            pa.lerp(pb, 0.5)
        };
        trim[k][1] = off;
        trim[(k + 1) % n][0] = off;
        bows.push(
            (0..=12)
                .map(|i| {
                    let t = f64::from(i) / 12.0;
                    let p = pa.lerp(knee, t).lerp(knee.lerp(pb, t), t);
                    (p, ua.lerp(ub, smooth(0.0, 1.0, t)).unit())
                })
                .collect(),
        );
    }
    let mut all: Vec<(V, V)> = Vec::new();
    for k in 0..n {
        let (from, to) = (trim[k][0], runs[k].line.length() - trim[k][1]);
        let steps = (((to - from) / 0.02).ceil() as usize).max(2);
        all.extend((0..=steps).map(|i| runs[k].at(mix(from, to, i as f64 / steps as f64))));
        if k < bows.len() {
            all.extend(bows[k].iter().copied());
        }
    }
    all.dedup_by(|a, b| (a.0 - b.0).len() < 1e-5);
    // What crosses the middle goes on as its mirror image.
    let over = |a: &(V, V)| (mirrored(a.0), mirrored(a.1));
    let (starts, ends) = (mid(first), mid(last));
    if ends {
        let more: Vec<(V, V)> = all.iter().rev().skip(1).map(over).collect();
        all.extend(more);
    } else if starts {
        let mut more: Vec<(V, V)> = all.iter().rev().map(over).collect();
        more.pop();
        more.extend(all);
        all = more;
    }
    let closed = ring || (starts && ends);
    if closed {
        all.pop();
    } else if s.foot > 0.0 {
        let l = all.len();
        let (a, b) = (all[0].0 - all[1].0, all[l - 1].0 - all[l - 2].0);
        let (head, tail) = (all[0], all[l - 1]);
        all.insert(0, (head.0 + a.unit() * s.foot, head.1));
        all.push((tail.0 + b.unit() * s.foot, tail.1));
    }
    let track = Track {
        line: Line::new(all.iter().map(|a| a.0).collect()),
        up: all.iter().map(|a| a.1).collect(),
    };
    let long = track.line.length();
    let stops = track.line.stops(0.0002, 0.05 * shop.coarse, 0.003);
    let (mut path, mut ups) = (Vec::new(), Vec::new());
    for t in stops {
        let (p, u) = track.at(t * long);
        let across = u.cross(track.line.tangent(t * long)).unit();
        path.push(p + u * s.lift + across * s.off);
        ups.push(u);
    }
    let section = bar_section(s.w, s.h, s.edge);
    let m = mat(&s.m)?;
    let g =
        if closed { hoop(&path, &ups, &section, m) } else { sweep(&path, Some(&ups), &section, m) };
    let g = g.shaded(50.0);
    Ok(if closed || starts || ends { g } else { g.both() })
}

/// Places over a panel by (u, v), across its middle as well.
struct Over {
    cloth: Cloth,
    /// The side that lies in the vehicle's middle, 1 or 3.
    middle: Option<usize>,
}

impl Over {
    fn new(shop: &Shop, name: &str) -> Result<Over, String> {
        let (sides, on) = panel(shop, name)?;
        let cloth = Cloth::new(sides, shop.master(on.as_deref())?);
        let middle = [3, 1].into_iter().find(|k| in_the_middle(&sides[*k]));
        Ok(Over { cloth, middle })
    }
    /// `x` from -1 (the other side) to 1, or 0 to 1 where it has only one.
    fn at(&self, x: f64, w: f64) -> (V, V) {
        let u = match self.middle {
            Some(3) => x.abs(),
            Some(_) => 1.0 - x.abs(),
            None => x,
        };
        let (p, n) = self.cloth.at(u, w);
        if self.middle.is_some() && x < 0.0 { (mirrored(p), mirrored(n)) } else { (p, n) }
    }
    fn from(&self) -> f64 {
        if self.middle.is_some() { -1.0 } else { 0.0 }
    }
    /// How far it is over the panel there.
    fn wide(&self, w: f64) -> f64 {
        let p: Vec<V> =
            (0..=24).map(|i| self.at(mix(self.from(), 1.0, f64::from(i) / 24.0), w).0).collect();
        p.windows(2).map(|a| (a[1] - a[0]).len()).sum()
    }
    /// Up the panel.
    fn way_up(&self, x: f64, w: f64) -> V {
        (self.at(x, (w + 0.02).min(1.0)).0 - self.at(x, (w - 0.02).max(0.0)).0).unit()
    }
}

pub(crate) fn slats(shop: &Shop, s: &Slats) -> Result<Geo, String> {
    let over = Over::new(shop, &s.panel)?;
    let m = mat(&s.m)?;
    let (sin, cos) = s.tilt.to_radians().sin_cos();
    let from = over.from();
    // Its rails: as far from both sides at every height.
    let ends = |w: f64| {
        let f = s.inset / over.wide(w).max(1e-6) * (1.0 - from);
        (from + f, 1.0 - f)
    };
    let mut g = Geo::default();
    let mut section = bar_section(s.w, s.h, s.h * 0.45);
    section.iter_mut().for_each(|a| a[1] -= s.h / 2.0);
    for k in 0..s.n {
        let w = mix(s.v[0], s.v[1], k as f64 / (s.n.max(2) - 1) as f64);
        let (a, b) = ends(w);
        let (mut path, mut ups) = (Vec::new(), Vec::new());
        for i in 0..=28 {
            let x = mix(a, b, f64::from(i) / 28.0);
            let (p, n) = over.at(x, w);
            let d = over.way_up(x, w);
            path.push(p + n * (s.lift + s.w * 0.5 * sin + s.h * 0.5));
            ups.push((d * sin + n * cos).unit());
        }
        g.add(sweep(&path, Some(&ups), &section, m).shaded(40.0));
    }
    if s.rail > 0.0 {
        let high = s.lift + s.w * sin + s.h;
        let long = over.wide(0.5).max(1e-6);
        let more = (s.w * 0.62 / long).min(0.06);
        for side in 0..2 {
            let (mut path, mut ups) = (Vec::new(), Vec::new());
            for i in 0..=16 {
                let w = mix(s.v[0] - more, s.v[1] + more, f64::from(i) / 16.0).clamp(0.01, 0.99);
                let (a, b) = ends(w);
                let (p, n) = over.at(if side == 0 { a } else { b }, w);
                path.push(p - n * 0.002);
                ups.push(n);
            }
            let section = bar_section(s.rail, high + 0.004, s.rail.min(high) * 0.35);
            g.add(sweep(&path, Some(&ups), &section, m).shaded(40.0));
        }
    }
    Ok(if over.middle.is_some() { g } else { g.both() })
}

pub(crate) fn net(shop: &Shop, s: &Net) -> Result<Geo, String> {
    let over = Over::new(shop, &s.panel)?;
    let m = mat(&s.m)?;
    let wide = over.wide(0.5).max(1e-6);
    let high = (over.at(0.5, 1.0).0 - over.at(0.5, 0.0).0).len().max(1e-6);
    let (iu, iv) = ((s.inset / wide).min(0.3), (s.inset / high).min(0.3));
    let mut g = Geo::default();
    let mut strap = |from: [f64; 2], to: [f64; 2], back: f64, w: f64| {
        let (mut path, mut ups) = (Vec::new(), Vec::new());
        for i in 0..=14 {
            let t = f64::from(i) / 14.0;
            let (p, n) = over.at(mix(from[0], to[0], t), mix(from[1], to[1], t));
            path.push(p - n * back);
            ups.push(n);
        }
        g.add(sweep(&path, Some(&ups), &bar_section(w, 0.0022, 0.0008), m).shaded(40.0));
    };
    let [a, b] = s.n.map(|n| n.max(2));
    for i in 0..a {
        let u = mix(iu, 1.0 - iu, i as f64 / (a - 1) as f64);
        strap([u, iv], [u, 1.0 - iv], s.back, s.w);
    }
    for j in 0..b {
        let w = mix(iv, 1.0 - iv, j as f64 / (b - 1) as f64);
        let edge = if j == 0 || j + 1 == b { 1.5 } else { 1.0 };
        strap([iu, w], [1.0 - iu, w], s.back + 0.0024, s.w * edge);
    }
    Ok(if s.both { g.both() } else { g })
}

pub(crate) fn fin(shop: &Shop, s: &Fin) -> Result<Geo, String> {
    let on = shop.master(s.on.as_deref())?;
    if s.p.len() < 2 || s.p.iter().any(|p| p.len() < 2) || s.out.is_empty() {
        return Err("a fin needs a root of two places or more, and how far it stands out".into());
    }
    let flat: Vec<V> = s.p.iter().map(|p| v(p[0], p[1], 0.0)).collect();
    let root = Line::new(spline(&flat, &[], false, 12));
    let n = ((root.length() / 0.014).ceil() as usize).clamp(8, 40);
    let feet: Vec<(V, V)> = root.even(n).iter().map(|p| on.seen(s.v, p.x, p.y)).collect();
    let level = |n: V| v(n.x, 0.0, n.z).unit();
    let mean = feet.iter().fold(V::default(), |a, f| a + level(f.1)).unit();
    let stops: Vec<(f64, f64)> = (s.out.iter().enumerate())
        .map(|(i, o)| (i as f64 / (s.out.len() - 1).max(1) as f64, *o))
        .collect();
    let (sin, cos) = s.up.to_radians().sin_cos();
    const ACROSS: usize = 7;
    let bend = if s.lip > 0.0 { 5 } else { 0 };
    let row = n + 1;
    let mut p: Vec<[f64; 3]> = Vec::with_capacity(row * (ACROSS + bend + 1));
    for j in 0..=ACROSS + bend {
        for (i, (foot, n0)) in feet.iter().enumerate() {
            let t = i as f64 / n as f64;
            let far = through(&stops, t);
            let away = level(*n0).lerp(mean, 0.6).unit();
            let way = away * cos + Y * sin;
            let k = (j.min(ACROSS)) as f64 / ACROSS as f64;
            // From a little inside, so that nothing shows between.
            let mut q = *foot + way * mix(-0.012, far, k) + Y * (s.curl * k * k);
            if j > ACROSS {
                // Round, then straight up.
                let r = (s.lip * 0.6).min(0.008);
                let a = ((j - ACROSS) as f64 / (bend - 1) as f64).min(1.0)
                    * std::f64::consts::FRAC_PI_2;
                q = q + away * (r * a.sin()) + Y * (r * (1.0 - a.cos()));
                if j == ACROSS + bend {
                    q += Y * (s.lip - r);
                }
            }
            p.push([q.x, q.y, q.z]);
        }
    }
    let g = trim::net(&p, row, s.thick, mat(&s.m)?)?;
    // Its upper face looks up.
    let up: f64 = (0..g.q.len() / 3).map(|i| g.face_normal(g.q[i]).y).sum();
    let g = if up < 0.0 { g.flipped() } else { g };
    Ok(if s.both { g.both() } else { g })
}

/// Where a drawn line stands as seen from above or behind, at the place with
/// the same second number as `at`, nearest to it.
fn beside(line: &Line, v0: Side, at: V) -> Option<f64> {
    let flat = |p: V| match v0 {
        Side::S => (p.z, p.y),
        Side::T => (p.x, p.z),
        Side::F | Side::R => (p.x, p.y),
    };
    line.p
        .windows(2)
        .filter_map(|w| {
            let (a, b) = (flat(w[0]), flat(w[1]));
            let d = b.1 - a.1;
            let t = if d.abs() > 1e-9 { (at.y - a.1) / d } else { return None };
            (0.0..=1.0).contains(&t).then(|| mix(a.0, b.0, t))
        })
        .min_by(|a, b| (a - at.x).abs().total_cmp(&(b - at.x).abs()))
}

pub(crate) fn lip(shop: &Shop, s: &Lip) -> Result<Geo, String> {
    let on = shop.master(s.on.as_deref())?;
    if s.p.len() < 2 || s.p.iter().any(|p| p.len() < 2) {
        return Err("a lip needs a line of two places or more to stand along".into());
    }
    let m = mat(&s.m)?;
    let flat: Vec<V> = s.p.iter().map(|p| v(p[0], p[1], 0.0)).collect();
    let middle = flat[0].x.abs() < 1e-9;
    let root = Line::new(spline_from(&flat, &vec![false; flat.len()], false, 12, [middle, false]));
    let long = root.length();
    // Up from the body, and which way is forward in the drawing.
    let up = towards(s.v);
    let ahead = if s.v == Side::S { v(1.0, 0.0, 0.0) } else { v(0.0, 1.0, 0.0) };
    let line = s.cut.as_ref().map(|c| shop.line(c).map(|d| d.line.clone())).transpose()?;
    // Where the shut line crosses it.
    let cross = line.as_ref().and_then(|l| {
        let off = |t: f64| {
            let p = root.along(t);
            beside(l, s.v, p).map(|x| x - p.x)
        };
        (1..=200).map(|i| long * f64::from(i) / 200.0).find(|t| {
            let before = off(t - long / 200.0);
            matches!((before, off(*t)), (Some(a), Some(b)) if a * b <= 0.0)
        })
    });
    const UP: usize = 10;
    let ring = |at: f64, side: f64| -> Vec<V> {
        let t = root.along(at);
        let way = root.tangent(at.clamp(1e-4, long - 1e-4));
        let across = v(-way.y, way.x, 0.0);
        let across = if across.dot(ahead) < 0.0 { across * -1.0 } else { across };
        let fade = smooth(0.0, 1.0, ((long - at) / (s.ends * long).max(1e-6)).min(1.0));
        let chord = s.chord * mix(0.3, 1.0, fade);
        // It lies on the body from its start to its edge.
        let share = |k: usize| match k {
            0 => 0.0,
            _ => 0.002 / chord + (1.0 - 0.002 / chord) * (k - 1) as f64 / (UP - 1) as f64,
        };
        let feet: Vec<V> = (0..=UP)
            .map(|k| {
                let mut q = t + across * (chord * (1.0 - share(k)));
                if let (Some(l), Some(c)) = (&line, cross) {
                    // Beside the shut line it follows that one.
                    let near = 1.0 - smooth(0.0, 0.10, (at - c).abs());
                    if near > 0.0
                        && let Some(x) = beside(l, s.v, q)
                    {
                        q.x += (x - q.x + (t.x - root.along(c).x)) * near;
                    }
                }
                q.x += side * s.gap * 0.5;
                on.seen(s.v, q.x, q.y).0
            })
            .collect();
        let back = (feet[UP] - feet[UP - 2]).unit();
        let back = (back - up * back.dot(up)).unit();
        let (rise, over, edge) = (s.rise * fade, s.over * fade, s.edge * mix(0.2, 1.0, fade));
        let mut out: Vec<V> = Vec::with_capacity(UP + 14);
        for (k, foot) in feet.iter().enumerate() {
            let t = share(k);
            // It starts with a thin edge of its own, as one glued on does:
            // two skins that part slowly would come through each other.
            let h = if k == 0 { -0.002 } else { 0.0014 + rise * t.powf(2.1) };
            out.push(*foot + up * h + back * (over * t.powi(3)));
        }
        // Round its edge, down behind it, and back inside the body.
        let tip = out[UP];
        let c = tip - up * (edge / 2.0);
        for k in 1..=4 {
            let a = (90.0 - 45.0 * f64::from(k)).to_radians();
            out.push(c + up * (edge / 2.0 * a.sin()) + back * (edge / 2.0 * a.cos()));
        }
        let (from, to) = (out[UP + 4], feet[UP] - up * 0.006);
        let knee = feet[UP] + up * ((rise - edge).max(0.0) * 0.45) - back * 0.002;
        for k in 1..=4 {
            let t = f64::from(k) / 4.0;
            out.push(from.lerp(knee, t).lerp(knee.lerp(to, t), t));
        }
        for k in [6usize, 3, 0] {
            out.push(feet[k] - up * 0.006);
        }
        out
    };
    let run = |a: f64, b: f64, sides: [f64; 2]| -> Geo {
        let n = (((b - a) / 0.022).ceil() as usize).max(4);
        let rings: Vec<Vec<V>> = (0..=n)
            .map(|i| {
                let side = if i == 0 {
                    sides[0]
                } else if i == n {
                    sides[1]
                } else {
                    0.0
                };
                ring(mix(a, b, i as f64 / n as f64), side)
            })
            .collect();
        loft(&rings, [true, true], m)
    };
    // From the middle it goes on to the other side in one piece.
    let whole = |b: f64, side: f64| -> Geo {
        let n = ((b / 0.022).ceil() as usize).max(4);
        let half: Vec<Vec<V>> = (0..=n)
            .map(|i| {
                let mut r = ring(b * i as f64 / n as f64, if i == n { side } else { 0.0 });
                if i == 0 {
                    r.iter_mut().for_each(|p| p.x = 0.0);
                }
                r
            })
            .collect();
        let other = half.iter().skip(1).rev().map(|r| r.iter().map(|p| mirrored(*p)).collect());
        let rings: Vec<Vec<V>> = other.chain(half.iter().cloned()).collect();
        loft(&rings, [true, true], m)
    };
    let mut g = Geo::default();
    match (cross, middle) {
        (Some(c), true) => {
            g.add(whole(c, -1.0));
            g.add(run(c, long, [1.0, 0.0]).both());
        }
        (None, true) => g.add(whole(long, 0.0)),
        (Some(c), false) => {
            g.add(run(0.0, c, [0.0, -1.0]).both());
            g.add(run(c, long, [1.0, 0.0]).both());
        }
        (None, false) => g.add(run(0.0, long, [0.0, 0.0]).both()),
    }
    Ok(outwards(g).shaded(40.0))
}

/// The way a side is looked at from, seen from the body.
fn towards(side: Side) -> V {
    match side {
        Side::T => Y,
        Side::S => v(1.0, 0.0, 0.0),
        Side::F => v(0.0, 0.0, 1.0),
        Side::R => v(0.0, 0.0, -1.0),
    }
}

/// Rings may go round either way: the faces look outwards.
fn outwards(g: Geo) -> Geo {
    let c = g.p.iter().fold(V::default(), |a, p| a + *p) * (1.0 / g.p.len().max(1) as f64);
    let volume: f64 = (g.q.iter())
        .map(|q| {
            let p = q.map(|i| g.p[i as usize] - c);
            p[0].dot(p[1].cross(p[2])) + p[0].dot(p[2].cross(p[3]))
        })
        .sum();
    if volume < 0.0 { g.flipped() } else { g }
}

pub(crate) fn hump(shop: &Shop, s: &Hump) -> Result<Geo, String> {
    let on = shop.master(s.on.as_deref())?;
    if s.p.len() < 2 || s.p.iter().any(|p| p.len() < 2) || s.w.is_empty() || s.h.is_empty() {
        return Err("a hump needs a line of two places or more, widths and heights".into());
    }
    let flat: Vec<V> = s.p.iter().map(|p| v(p[0], p[1], 0.0)).collect();
    let line = Line::new(spline(&flat, &[], false, 12));
    let long = line.length();
    let places = |all: &mut dyn Iterator<Item = f64>, n: usize| -> Vec<(f64, f64)> {
        all.enumerate().map(|(i, a)| (i as f64 / (n - 1).max(1) as f64, a)).collect()
    };
    let wide = [0, 1].map(|k| places(&mut s.w.iter().map(|w| w[k]), s.w.len()));
    let high = places(&mut s.h.iter().copied(), s.h.len());
    let up = towards(s.v);
    let most = s.w.iter().flatten().copied().fold(0.0f64, f64::max);
    let tall = s.h.iter().copied().fold(0.0f64, f64::max);
    // As many quads across as its slopes need.
    let half = (((most + tall) / 0.017).ceil() as usize).clamp(6, 18);
    let n = ((long / 0.022).ceil() as usize).max(6);
    let level = s.flat.clamp(0.0, 0.9);
    let rings: Vec<Vec<V>> = (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let (at, way) =
                (line.along(t * long), line.tangent((t * long).clamp(1e-4, long - 1e-4)));
            let across = v(-way.y, way.x, 0.0);
            let h = through(&high, t).max(0.0);
            let mut out = Vec::with_capacity(half * 2 + 8);
            let mut low = Vec::new();
            for k in 0..=half * 2 {
                let x = k as f64 / half as f64 - 1.0;
                let w = through(&wide[usize::from(x > 0.0)], t);
                let q = at - across * (x * w);
                let foot = on.seen(s.v, q.x, q.y).0;
                let edge = k == 0 || k == half * 2;
                // A thin edge of its own, or two skins would come through
                // each other where they part.
                let rise = 0.0014 + h * (1.0 - smooth(level, 1.0, x.abs()));
                if edge {
                    out.push(foot - up * 0.002);
                    out.push(foot + up * 0.0014);
                } else {
                    out.push(foot + up * rise);
                }
                if k % half == 0 {
                    low.push(foot - up * 0.006);
                }
            }
            // The first of the two at the far edge is the one below.
            let last = out.len() - 1;
            out.swap(last - 1, last);
            out.extend(low.into_iter().rev());
            out
        })
        .collect();
    let g = outwards(loft(&rings, [true, true], mat(&s.m)?)).shaded(40.0);
    Ok(if s.both { g.both() } else { g })
}

/// A bar whose ends are round: they run out over `cap`. `flat`: they run out
/// into the surface it stands on, as a wheel arch's flare does.
pub(crate) fn capped(
    path: &[V],
    ups: &[V],
    section: &[[f64; 2]],
    cap: f64,
    flat: bool,
    m: Mat,
) -> Geo {
    let line = Line::new(path.to_vec());
    let long = line.length();
    let cap = cap.min(long * 0.45);
    const STEPS: usize = 6;
    let stops: Vec<f64> = (0..=STEPS)
        .map(|i| i as f64 / STEPS as f64)
        .map(|t| if flat { t } else { 1.0 - (t * std::f64::consts::FRAC_PI_2).cos() })
        .map(|t| t * cap)
        .collect();
    // Shares of the full section along the way: a quarter of an ellipse.
    let share = |s: f64| {
        let d = s.min(long - s);
        match d / cap {
            t if t >= 1.0 => 1.0,
            t if flat => smooth(-0.12, 1.0, t).max(0.05),
            t => (1.0 - (1.0 - t).powi(2)).max(0.0).sqrt().max(0.06),
        }
    };
    let mut at = stops.clone();
    at.extend(line.at.iter().copied().filter(|s| *s > cap + 1e-4 && *s < long - cap - 1e-4));
    at.extend(stops.iter().rev().map(|s| long - s));
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let track = Track { line, up: ups.to_vec() };
    let mid = section.iter().fold([0.0; 2], |a, s| [a[0] + s[0], a[1] + s[1]]);
    let mid = mid.map(|c| c / section.len() as f64);
    let mid = if flat { [mid[0], -0.002] } else { mid };
    let ways: Vec<V> =
        at.iter().map(|s| track.line.tangent(s.clamp(1e-4, long - 1e-4)).unit()).collect();
    let mut rings: Vec<Vec<V>> = at
        .iter()
        .map(|s| {
            let (p, u) = track.at(*s);
            let t = track.line.tangent(s.clamp(1e-4, long - 1e-4));
            let side = u.cross(t).unit();
            let u = t.cross(side).unit();
            let k = share(*s);
            (section.iter())
                .map(|a| {
                    let (x, y) = (mid[0] + (a[0] - mid[0]) * k, mid[1] + (a[1] - mid[1]) * k);
                    p + side * x + u * y
                })
                .collect()
        })
        .collect();
    unfolded(&mut rings, &ways, false);
    loft(&rings, [true, true], m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capped_bar_is_as_long_as_its_line_and_closed() {
        let path = [v(-0.5, 0.4, 2.0), v(0.0, 0.4, 2.1), v(0.5, 0.4, 2.0)];
        let g = capped(&path, &[Y; 3], &bar_section(0.05, 0.03, 0.01), 0.03, false, Mat::Chrome);
        let far = g.p.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        assert!((far - 0.5).abs() < 0.004, "{far}");
        let mut edges = std::collections::HashMap::new();
        let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64);
        for q in &g.q {
            for k in 0..4 {
                let (a, b) = (key(g.p[q[k] as usize]), key(g.p[q[(k + 1) % 4] as usize]));
                if a != b {
                    *edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += 1;
                }
            }
        }
        assert!(edges.values().all(|n| *n == 2), "it has an open edge");
    }
}
