//! Master surfaces: the smooth shape a body's panels are cut from. A cage
//! of few points (Catmull-Clark) gives the shape; pressings (arches, crease
//! lines, scoops) are worked into it; panels then lie on it exactly, so that
//! reflections run on from one to the next.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::math::*;
use crate::mesh::Cage;
use crate::spec::{Body, Loft, LoftSection, MasterSpec, Press, Side};
use crate::tree::Tree;

/// Lines across half of the top: the middle, two between, the roof rail or
/// hood line, the foot of the glass, the shoulder.
const ACROSS: usize = 5;

pub(crate) struct Master {
    p: Vec<V>,
    n: Vec<V>,
    tri: Vec<[u32; 3]>,
    tree: Tree,
    /// Worked into the smooth surface wherever it is asked for a place, so
    /// that a crease is as fine as the panels' own points.
    press: Vec<Ready>,
    arches: Vec<ArchAt>,
    /// Where it has an edge that light breaks on.
    pub crests: Vec<Line>,
    /// Both its ends are shut, as a tank's: panels on it are wider in the
    /// middle than their borders say.
    pub closed: bool,
    /// Where it runs backwards past itself: the middle of each quad of its
    /// cage that does. Nothing can lie well there.
    pub turned: Vec<V>,
}

/// Where an arch is: its middle (z, y) and radius, seen from the side.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ArchAt {
    pub z: f64,
    pub y: f64,
    pub r: f64,
}

/// Looking from a side at a place drawn there: from where, which way, and
/// about where the body is.
fn sight(side: Side, a: f64, b: f64) -> (V, V, V) {
    match side {
        Side::S => (v(60.0, b, a), v(-1.0, 0.0, 0.0), v(0.85, b, a)),
        Side::T => (v(a, 90.0, b), v(0.0, -1.0, 0.0), v(a, 1.2, b)),
        Side::F => (v(a, b, 90.0), v(0.0, 0.0, -1.0), v(a, b, 2.2)),
        Side::R => (v(a, b, -90.0), v(0.0, 0.0, 1.0), v(a, b, -2.2)),
    }
}

impl Master {
    pub fn new(spec: &MasterSpec, press: &[&Press], arches: &[ArchAt]) -> Result<Master, String> {
        let (mut cage, turned) = match spec {
            MasterSpec::Body(b) => body_cage(b)?,
            MasterSpec::Loft(l) => loft_cage(&l.drawn())?,
            MasterSpec::Ship(s) => (crate::parts::sea::Hull::new(s)?.cage(), Vec::new()),
        };
        let turned = (turned.iter())
            .map(|k| cage.q[*k].iter().fold(V::default(), |a, i| a + cage.p[*i as usize]) * 0.25)
            .collect();
        let steps = match spec {
            // As fine as it is drawn.
            MasterSpec::Ship(_) => 0,
            _ if cage.q.len() > 900 => 3,
            _ => 4,
        };
        for _ in 0..steps {
            cage = cage.refined();
        }
        let drawn = cage.crests();
        let mut m = Master::of(cage);
        m.press = press.iter().map(|f| Ready::new(f)).collect();
        m.arches = arches.to_vec();
        m.closed = matches!(spec, MasterSpec::Loft(l) if l.close);
        m.turned = turned;
        m.crests = drawn.into_iter().flat_map(|l| m.keen(&Line::new(l))).collect();
        Ok(m)
    }

    /// The stretches of a line where the surface turns so sharply across it
    /// that quads beside it would not show it.
    fn keen(&self, line: &Line) -> Vec<Line> {
        const REACH: f64 = 0.012;
        let long = line.length();
        // One side is enough: the other is its mirror image.
        if long < 0.04 || line.p.iter().all(|p| p.x < 0.0) {
            return Vec::new();
        }
        let n = ((long / 0.015).round() as usize).clamp(3, 600);
        let at: Vec<(V, bool)> = (0..=n)
            .map(|i| {
                let s = long * i as f64 / n as f64;
                let (p, m) = self.snap(line.along(s));
                let across = m.cross(line.tangent(s)).unit();
                let (a, b) = (self.snap(p - across * REACH).1, self.snap(p + across * REACH).1);
                (p, a.dot(b).clamp(-1.0, 1.0).acos() > 0.30)
            })
            .collect();
        let mut all = Vec::new();
        let mut run: Vec<V> = Vec::new();
        for (p, sharp) in at.iter().chain([&(V::default(), false)]) {
            if *sharp {
                run.push(*p);
            } else {
                if run.len() > 3 {
                    all.push(Line::new(std::mem::take(&mut run)));
                }
                run.clear();
            }
        }
        all
    }

    fn of(cage: Cage) -> Master {
        let mut tri = Vec::with_capacity(cage.q.len() * 2);
        for q in &cage.q {
            tri.push([q[0], q[1], q[2]]);
            tri.push([q[0], q[2], q[3]]);
        }
        let mut m = Master {
            tree: tree_of(&cage.p, &tri),
            n: Vec::new(),
            p: cage.p,
            tri,
            press: Vec::new(),
            arches: Vec::new(),
            crests: Vec::new(),
            closed: false,
            turned: Vec::new(),
        };
        m.normals();
        m
    }

    fn normals(&mut self) {
        let mut n = vec![V::default(); self.p.len()];
        for t in &self.tri {
            let [a, b, c] = t.map(|i| self.p[i as usize]);
            let f = (b - a).cross(c - a);
            for i in t {
                n[*i as usize] += f;
            }
        }
        self.n = n.into_iter().map(V::unit).collect();
    }

    fn at(&self, tri: u32, w: [f64; 3]) -> (V, V) {
        let t = self.tri[tri as usize].map(|i| i as usize);
        let p = self.p[t[0]] * w[0] + self.p[t[1]] * w[1] + self.p[t[2]] * w[2];
        let n = self.n[t[0]] * w[0] + self.n[t[1]] * w[1] + self.n[t[2]] * w[2];
        self.place(p, n.unit())
    }

    /// A place of the smooth surface with the pressings worked in.
    fn place(&self, p: V, n: V) -> (V, V) {
        if self.press.is_empty() {
            return (p, n);
        }
        let get = |q: V| self.press.iter().fold(q, |now, f| f.pressed(q, n, now, &self.arches));
        let u = if n.x.abs() < 0.9 { X.cross(n).unit() } else { Y.cross(n).unit() };
        let w = n.cross(u);
        const STEP: f64 = 0.0022;
        let du = get(p + u * STEP) - get(p - u * STEP);
        let dw = get(p + w * STEP) - get(p - w * STEP);
        (get(p), du.cross(dw).unit())
    }

    /// The nearest place on the surface, and which way it faces.
    pub fn snap(&self, p: V) -> (V, V) {
        let look = |q: V| self.tree.nearest(q).map_or((q, Y), |h| self.at(h.tri, h.w));
        // How far a found place lies beside the one that was asked for.
        let beside = |f: &(V, V)| {
            let d = p - f.0;
            d - f.1 * d.dot(f.1)
        };
        let mut found = look(p);
        if self.press.is_empty() {
            return found;
        }
        // A pressing moves the place sideways a little: aim again.
        let mut aim = p;
        for _ in 0..2 {
            let d = beside(&found);
            if !(1e-4..0.03).contains(&d.len()) {
                break;
            }
            aim += d;
            let next = look(aim);
            if beside(&next).len() >= d.len() {
                break;
            }
            found = next;
        }
        found
    }

    /// A line that was drawn near an edge of the shape, laid right along the
    /// edge: where the surface has turned half the way from one side of it
    /// to the other. Where there is no edge it stays.
    pub fn crest(&self, line: &Line) -> Line {
        const REACH: f64 = 0.024;
        let long = line.length();
        let n = ((long / 0.012).round() as usize).clamp(8, 320);
        let mut out = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let s = long * i as f64 / n as f64;
            let (p, m) = self.snap(line.along(s));
            let across = m.cross(line.tangent(s)).unit();
            let facing = |u: f64| self.snap(p + across * u).1;
            let (a, b) = (facing(-REACH), facing(REACH));
            // Less than a real edge: the line knows better.
            let turn = a.dot(b).clamp(-1.0, 1.0).acos();
            let much = smooth(0.35, 0.7, turn);
            if much <= 0.0 {
                out.push(p);
                continue;
            }
            let way = (b - a).unit();
            let half = (a + b).dot(way) * 0.5;
            let (mut lo, mut hi) = (-REACH, REACH);
            for _ in 0..12 {
                let u = (lo + hi) * 0.5;
                if facing(u).dot(way) < half { lo = u } else { hi = u }
            }
            out.push(self.snap(p + across * ((lo + hi) * 0.5 * much)).0);
        }
        let mut l = Line::new(out).faired(0.007, 0.5, [false; 2]);
        for p in &mut l.p {
            *p = self.snap(*p).0;
        }
        Line::new(l.p)
    }

    /// A line drawn from a side, on the body. Where it runs out past the
    /// outline one sees from there it goes on round the body, as far as it
    /// was drawn: seen from behind, a bumper's edge goes on along the side.
    pub fn drawn(&self, side: Side, line: &[V]) -> Vec<V> {
        let mut p: Vec<V> = line.iter().map(|a| self.seen(side, a.x, a.y).0).collect();
        let met: Vec<bool> = (line.iter())
            .map(|a| {
                let (o, d, _) = sight(side, a.x, a.y);
                self.tree.ray(o, d, 200.0).is_some()
            })
            .collect();
        let (Some(first), Some(last)) = (met.iter().position(|m| *m), met.iter().rposition(|m| *m))
        else {
            return p;
        };
        let away = sight(side, 0.0, 0.0).1;
        let on = |from: V, i: usize, k: usize| {
            let n = self.snap(from).1;
            let way = (away - n * away.dot(n)).unit();
            let mut q = from + way * (line[i] - line[k]).len();
            match side {
                Side::S | Side::F | Side::R => q.y = line[i].y,
                Side::T => q.z = line[i].y,
            }
            // Never over the middle to the other side.
            q.x = q.x.max(0.0);
            self.snap(q).0
        };
        for i in last + 1..p.len() {
            p[i] = on(p[i - 1], i, i - 1);
        }
        for i in (0..first).rev() {
            p[i] = on(p[i + 1], i, i + 1);
        }
        p
    }

    /// What is seen from a side at two of its coordinates.
    pub fn seen(&self, side: Side, a: f64, b: f64) -> (V, V) {
        let look = |a: f64, b: f64| {
            let (o, d, near) = sight(side, a, b);
            match self.tree.ray(o, d, 200.0) {
                Some(h) => (self.at(h.tri, h.w), true),
                None => (self.snap(near), false),
            }
        };
        let (mut found, hit) = look(a, b);
        if hit && !self.press.is_empty() {
            // A pressing moves the place sideways a little: aim again.
            let off = |q: V| match side {
                Side::S => (a - q.z, b - q.y),
                Side::T => (a - q.x, b - q.z),
                Side::F | Side::R => (a - q.x, b - q.y),
            };
            let (mut aim, mut d) = ((a, b), off(found.0));
            for _ in 0..4 {
                if d.0.abs().max(d.1.abs()) < 1e-4 {
                    break;
                }
                aim = (aim.0 + d.0, aim.1 + d.1);
                let (next, hit) = look(aim.0, aim.1);
                let left = off(next.0);
                if !hit || left.0.hypot(left.1) >= d.0.hypot(d.1) {
                    break;
                }
                (found, d) = (next, left);
            }
        }
        found
    }

    /// Its lower edge on the left, from the front middle to the rear middle.
    pub fn brim(&self) -> Line {
        let mut once: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.tri {
            for k in 0..3 {
                *once.entry(crate::mesh::edge(t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for ((a, b), n) in once {
            if n == 1 {
                next.entry(a).or_default().push(b);
                next.entry(b).or_default().push(a);
            }
        }
        let at = |i: u32| self.p[i as usize];
        let middle = |i: &u32| at(*i).x.abs() < 1e-6;
        let start =
            next.keys().copied().filter(middle).max_by(|a, b| at(*a).z.total_cmp(&at(*b).z));
        let Some(start) = start else { return Line::default() };
        let mut line = vec![start];
        let mut last = start;
        let mut now = next[&start].iter().copied().max_by(|a, b| at(*a).x.total_cmp(&at(*b).x));
        while let Some(i) = now {
            line.push(i);
            if middle(&i) || line.len() > next.len() {
                break;
            }
            now = next[&i].iter().copied().find(|j| *j != last);
            last = i;
        }
        Line::new(line.into_iter().map(|i| self.place(at(i), self.n[i as usize]).0).collect())
    }

    /// The way along the middle plane from one place to another.
    pub fn middle(&self, a: V, b: V) -> Option<Line> {
        let on = |i: u32| self.p[i as usize].x.abs() < 1e-9;
        let mut next: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
        for t in &self.tri {
            for k in 0..3 {
                let (i, j) = (t[k], t[(k + 1) % 3]);
                if on(i) && on(j) {
                    for (i, j) in [(i, j), (j, i)] {
                        let l = next.entry(i).or_default();
                        if !l.contains(&j) {
                            l.push(j);
                        }
                    }
                }
            }
        }
        let mut done: std::collections::HashSet<u32> = Default::default();
        let mut best: Option<(f64, Line)> = None;
        // Lines with two ends first, then those that close.
        let ends: Vec<u32> = next.iter().filter(|(_, l)| l.len() == 1).map(|(i, _)| *i).collect();
        for start in ends.into_iter().chain(next.keys().copied()) {
            if !done.insert(start) {
                continue;
            }
            let mut line = vec![start];
            let mut now = start;
            while let Some(n) = next[&now].iter().copied().find(|n| !done.contains(n)) {
                done.insert(n);
                line.push(n);
                now = n;
            }
            let closed = line.len() > 2 && next[&now].contains(&start);
            if closed {
                line.push(start);
            }
            let p = line.iter().map(|i| {
                let i = *i as usize;
                let q = self.place(self.p[i], self.n[i]).0;
                v(0.0, q.y, q.z)
            });
            let l = Line::new(p.collect());
            let ((s, da), (t, db)) = (l.nearest(a), l.nearest(b));
            if best.as_ref().is_some_and(|b| b.0 <= da + db) || (s - t).abs() < 1e-6 {
                continue;
            }
            let mut way = l.part(s, t);
            if closed && (s - t).abs() > l.length() / 2.0 {
                let mut p = l.part(s.max(t), l.length()).p;
                p.pop();
                p.extend(l.part(0.0, s.min(t)).p);
                if s < t {
                    p.reverse();
                }
                way = Line::new(p);
            }
            best = Some((da + db, way));
        }
        best.filter(|b| b.0 < 0.06).map(|b| b.1)
    }

    /// The bare surface, for looking at the shape by itself.
    pub fn shown(&self) -> (Vec<V>, Vec<V>, Vec<[u32; 3]>) {
        let all: Vec<(V, V)> =
            self.p.iter().zip(&self.n).map(|(p, n)| self.place(*p, *n)).collect();
        (all.iter().map(|a| a.0).collect(), all.iter().map(|a| a.1).collect(), self.tri.clone())
    }
}

fn tree_of(p: &[V], tri: &[[u32; 3]]) -> Tree {
    Tree::new(tri.iter().map(|t| t.map(|i| p[i as usize])).collect())
}

/// Half a cage's points with those in the middle shared by both halves.
struct Halves {
    cage: Cage,
    /// Each point's number on the left and on the right.
    ids: Vec<[u32; 2]>,
}

impl Halves {
    fn new() -> Self {
        Self { cage: Cage::default(), ids: Vec::new() }
    }
    fn point(&mut self, p: V, middle: bool) -> usize {
        let a = self.cage.p.len() as u32;
        if middle {
            self.cage.p.push(v(0.0, p.y, p.z));
            self.ids.push([a, a]);
        } else {
            self.cage.p.push(p);
            self.cage.p.push(p.mirrored());
            self.ids.push([a, a + 1]);
        }
        self.ids.len() - 1
    }
    /// A quad whose corners run anticlockwise seen from outside on the left.
    fn quad(&mut self, q: [usize; 4]) {
        let l = q.map(|i| self.ids[i][0]);
        let r = q.map(|i| self.ids[i][1]);
        self.cage.q.push(l);
        self.cage.q.push([r[3], r[2], r[1], r[0]]);
    }
    fn crease(&mut self, a: usize, b: usize, s: f64) {
        for k in 0..2 {
            let (a, b) = (self.ids[a][k], self.ids[b][k]);
            self.cage.crease(a, b, s);
        }
    }
    /// Moves the cage so that the smooth surface goes through its points. Also
    /// tells over which of its quads the surface stands nearly across or runs
    /// backwards then: where a short one lies beside a very long one, it can
    /// swing past itself.
    fn fitted(mut self, share: f64) -> (Cage, Vec<usize>) {
        if share <= 0.0 {
            return (self.cage, Vec::new());
        }
        let want = self.cage.p.clone();
        for _ in 0..4 {
            let fine = self.cage.refined().refined();
            for (i, w) in want.iter().enumerate() {
                self.cage.p[i] += (*w - fine.p[i]) * share;
            }
        }
        let looks = |p: &[V], q: &[u32; 4]| -> V {
            let [a, b, c, d] = q.map(|i| p[i as usize]);
            (c - a).cross(d - b)
        };
        let fine = self.cage.refined().refined();
        let turned = (0..self.cage.q.len())
            .filter(|k| {
                let way = looks(&want, &self.cage.q[*k]).unit();
                (k * 16..k * 16 + 16).any(|c| {
                    let n = looks(&fine.p, &fine.q[c]);
                    n.len() > 1e-9 && n.unit().dot(way) < 0.1
                })
            })
            .collect();
        (self.cage, turned)
    }
}

fn body_cage(b: &Body) -> Result<(Cage, Vec<usize>), String> {
    if b.plan.len() < 4 || b.rows.len() < 2 || b.top.len() < 2 {
        return Err("a body needs at least four plan points, two sections and two top lines".into());
    }
    let plan: Vec<V> = b.plan.iter().map(|p| v(p[0], 0.0, p[1])).collect();
    let outline = Line::new(spline_from(&plan, &[], false, 24, [true; 2]));
    let corner = |p: [f64; 2]| outline.nearest(v(p[0], 0.0, p[1])).0;
    let (cf, cr) = (corner(b.corners[0]), corner(b.corners[1]));
    // Where each column stands on the outline.
    let mut cols: Vec<f64> = Vec::new();
    for k in 0..=ACROSS {
        cols.push(cf * b.front.get(k).copied().unwrap_or(k as f64 / ACROSS as f64));
    }
    let side = outline.part(cf, cr);
    for t in &b.top {
        // The outline's place at this z, between the corners.
        let mut best = (0.0, f64::MAX);
        for (q, s) in side.p.iter().zip(&side.at) {
            if (q.z - t[0]).abs() < best.1 {
                best = (*s, (q.z - t[0]).abs());
            }
        }
        cols.push(cf + best.0);
    }
    let rear = outline.length() - cr;
    for k in 0..=ACROSS {
        let f = b.rear.get(k).copied().unwrap_or(k as f64 / ACROSS as f64);
        cols.push(cr + rear * f);
    }
    if cols.windows(2).any(|w| w[1] < w[0] - 1e-9) {
        return Err("the top lines must run from front to rear, between the corners".into());
    }
    // The sections, keyed by their place on the outline.
    let count = b.rows[0].s.len();
    if count < 2 || b.rows.iter().any(|r| r.s.len() != count) {
        return Err("every section needs the same number of points".into());
    }
    let mut keyed: Vec<(f64, &Vec<Vec<f64>>)> = Vec::new();
    for r in &b.rows {
        let at = match &r.at {
            crate::spec::Key::Name(n) => match n.as_str() {
                "f" => 0.0,
                "fc" => cf,
                "rc" => cr,
                "r" => outline.length(),
                _ => return Err(format!("a section stands at f, fc, a z, rc or r, not {n}")),
            },
            crate::spec::Key::At(z) => {
                let mut best = (0.0, f64::MAX);
                for (q, s) in side.p.iter().zip(&side.at) {
                    if (q.z - z).abs() < best.1 {
                        best = (cf + *s, (q.z - z).abs());
                    }
                }
                best.0
            }
        };
        keyed.push((at, &r.s));
    }
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let value = |row: usize, k: usize, s: f64| -> f64 {
        let stops: Vec<(f64, f64)> =
            keyed.iter().map(|(a, r)| (*a, r[row].get(k).copied().unwrap_or(0.0))).collect();
        through(&stops, s)
    };
    let mut h = Halves::new();
    let last = cols.len() - 1;
    let mut wall: Vec<Vec<usize>> = Vec::new();
    for (c, s) in cols.iter().enumerate() {
        let p = outline.along(*s);
        let t = outline.tangent(*s);
        // Out of the outline: to the left of the way round, front to rear.
        let mut out = v(-t.z, 0.0, t.x);
        if c == 0 {
            out = Z;
        } else if c == last {
            out = -Z;
        }
        let mut column = Vec::new();
        for row in 0..count {
            let (y, inset) = (value(row, 0, *s), value(row, 1, *s));
            let q = p - out * inset;
            column.push(h.point(v(q.x.max(0.0), y, q.z), c == 0 || c == last));
        }
        wall.push(column);
    }
    for c in 0..last {
        for row in 0..count - 1 {
            h.quad([wall[c][row], wall[c + 1][row], wall[c + 1][row + 1], wall[c][row + 1]]);
            let s = value(row, 2, (cols[c] + cols[c + 1]) / 2.0);
            h.crease(wall[c][row], wall[c + 1][row], s);
        }
        let s = value(count - 1, 2, (cols[c] + cols[c + 1]) / 2.0);
        h.crease(wall[c][count - 1], wall[c + 1][count - 1], s);
    }
    // The top: from the front edge over hood, glass and roof to the rear.
    let edge = |c: usize| wall[c][count - 1];
    let rows = b.top.len() + 2;
    let mut top: Vec<Vec<usize>> = Vec::with_capacity(rows);
    top.push((0..=ACROSS).map(edge).collect());
    for (i, t) in b.top.iter().enumerate() {
        if t.len() < 8 {
            return Err(
                "a top line has at least 8 numbers: z, foot x y, rail x y z, middle y z".into()
            );
        }
        let (bx, by) = (t[1], t[2]);
        let rail = v(t[3], t[4], t[5]);
        let (cy, cz) = (t[6], t[7]);
        let mut line = vec![h.point(v(0.0, cy, cz), true)];
        for f in [0.37, 0.71] {
            let k = f64::powf(f, b.crown);
            line.push(h.point(v(rail.x * f, mix(cy, rail.y, k), mix(cz, rail.z, f * f)), false));
        }
        line.push(h.point(rail, false));
        // The foot of the glass: between the shoulder's place and the rail's.
        let e = h.cage.p[h.ids[edge(ACROSS + 1 + i)][0] as usize];
        let share = ((e.y - by).abs() / (e.y - rail.y).abs().max(0.05)).clamp(0.0, 0.35);
        line.push(h.point(v(bx, by, mix(e.z, rail.z, share)), false));
        line.push(edge(ACROSS + 1 + i));
        top.push(line);
    }
    top.push((0..=ACROSS).map(|k| edge(last - k)).collect());
    for i in 0..rows - 1 {
        for k in 0..ACROSS {
            // Seen from above with the front away: the left is at +x.
            h.quad([top[i][k], top[i][k + 1], top[i + 1][k + 1], top[i + 1][k]]);
        }
        if (1..rows - 2).contains(&i) {
            let t = &b.top[i - 1];
            let get = |k: usize| t.get(k).copied().unwrap_or(0.0);
            h.crease(top[i][3], top[i + 1][3], get(9));
            h.crease(top[i][4], top[i + 1][4], get(10));
        }
        if (1..rows - 1).contains(&i) {
            let s = b.top[i - 1].get(8).copied().unwrap_or(0.0);
            for k in 0..ACROSS {
                h.crease(top[i][k], top[i][k + 1], if k < 3 { s } else { s * 0.5 });
            }
        }
    }
    Ok(h.fitted(b.fit))
}

/// The cage of a loft. Where a short span between two sections stands beside a
/// very long one, sections are put into the long one until the surface no
/// longer swings past itself.
fn loft_cage(l: &Loft) -> Result<(Cage, Vec<usize>), String> {
    let mut l = l.clone();
    for _ in 0..12 {
        let (cage, turned) = loft_through(&l)?;
        let across = l.sections[0].p.len() - 1;
        let long: Vec<f64> = l.sections.windows(2).map(|w| (w[1].z - w[0].z).abs()).collect();
        // Which span gets a section, and how far along it.
        let mut new: BTreeMap<usize, f64> = BTreeMap::new();
        // Two quads of each step across, one on either side.
        for i in turned.iter().map(|k| k / (2 * across)).collect::<BTreeSet<usize>>() {
            for (a, b) in [(i.wrapping_sub(1), i), (i, i + 1)] {
                let (Some(p), Some(q)) = (long.get(a), long.get(b)) else { continue };
                if p.min(*q) > 1e-6 && p.max(*q) > 2.2 * p.min(*q) {
                    // Twice as long as the short one, next to it.
                    let f = (2.0 * p.min(*q) / p.max(*q)).min(0.5);
                    if p > q {
                        new.insert(a, 1.0 - f)
                    } else {
                        new.insert(b, f)
                    };
                }
            }
        }
        if new.is_empty() {
            return Ok((cage, turned));
        }
        for (i, f) in new.into_iter().rev() {
            let one = between(&l.sections, i, f);
            l.sections.insert(i + 1, one);
        }
    }
    loft_through(&l)
}

/// A section between two others, `f` of the way: its points run through all
/// the sections without swinging out.
fn between(all: &[LoftSection], i: usize, f: f64) -> LoftSection {
    let z0 = all[i].z;
    let z = mix(z0, all[i + 1].z, f);
    let turn = if all[i + 1].z < z0 { -1.0 } else { 1.0 };
    let at = |j: usize, k: usize| -> f64 {
        // The run of sections round it that all go the same way.
        let mut run: Vec<(f64, f64)> = Vec::new();
        for s in &all[i.saturating_sub(1)..(i + 3).min(all.len())] {
            let here = s.z * turn;
            if run.last().is_none_or(|l| here > l.0 + 1e-6) {
                run.push((here, s.p[j].get(k).copied().unwrap_or(0.0)));
            }
        }
        through(&run, z * turn)
    };
    let p = (0..all[i].p.len())
        .map(|j| {
            let n = all[i].p[j].len().max(all[i + 1].p[j].len());
            (0..n).map(|k| at(j, k)).collect()
        })
        .collect();
    LoftSection { z, p, sharp: 0.0 }
}

fn loft_through(l: &Loft) -> Result<(Cage, Vec<usize>), String> {
    let count = l.sections.first().map_or(0, |s| s.p.len());
    if l.sections.len() < 2 || count < 2 || l.sections.iter().any(|s| s.p.len() != count) {
        return Err("a loft needs two sections or more, all with the same number of points".into());
    }
    let mut h = Halves::new();
    let mut ids: Vec<Vec<usize>> = Vec::new();
    for s in &l.sections {
        let line =
            s.p.iter()
                .map(|p| {
                    let z = s.z + p.get(2).copied().unwrap_or(0.0);
                    h.point(v(p[0], p[1], z), p[0].abs() < 1e-9)
                })
                .collect();
        ids.push(line);
    }
    for i in 0..ids.len() - 1 {
        for j in 0..count - 1 {
            // Points go from the bottom up; sections from front to rear.
            h.quad([ids[i][j], ids[i + 1][j], ids[i + 1][j + 1], ids[i][j + 1]]);
        }
        for (j, s) in l.sharp.iter().enumerate().take(count) {
            h.crease(ids[i][j], ids[i + 1][j], *s);
        }
    }
    for (i, s) in l.sections.iter().enumerate() {
        for j in 0..count - 1 {
            h.crease(ids[i][j], ids[i][j + 1], s.sharp);
        }
    }
    // Closed across the middle, each point joined to its mirror image.
    if l.close && count > 5 {
        for (end, back) in [(0, false), (ids.len() - 1, true)] {
            let ring = &ids[end];
            let mut mid = vec![ring[0]; count];
            for j in 2..count - 2 {
                let p = h.cage.p[h.ids[ring[j]][0] as usize];
                mid[j] = h.point(p, true);
            }
            let mut put = |q: [usize; 4]| h.quad(if back { [q[3], q[2], q[1], q[0]] } else { q });
            put([ring[0], ring[1], ring[2], mid[2]]);
            for j in 2..count - 3 {
                put([ring[j], ring[j + 1], mid[j + 1], mid[j]]);
            }
            let j = count - 3;
            put([ring[j], ring[j + 1], ring[j + 2], mid[j]]);
        }
    }
    Ok(h.fitted(l.fit))
}

/// How far a pressing reaches at a distance: 1 there, 0 at the end.
fn fall(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t)
}

/// A pressing with its line and reach worked out once.
struct Ready {
    f: Press,
    line: Line,
    lo: [f64; 2],
    hi: [f64; 2],
}

impl Ready {
    fn new(f: &Press) -> Self {
        let line = if f.p.len() > 1 {
            let p: Vec<V> = f.p.iter().map(|a| v(a[0], a[1], 0.0)).collect();
            let middle = |q: &V| f.v != Side::S && q.x.abs() < 1e-9;
            let ends = [middle(&p[0]), middle(&p[p.len() - 1])];
            Line::new(spline_from(&p, &[], false, 10, ends))
        } else {
            Line::default()
        };
        let reach = f.w[0].max(f.w[1]);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in line.p.iter().map(|p| [p.x, p.y]).chain(f.area.iter().copied()) {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k] - reach);
                hi[k] = hi[k].max(q[k] + reach);
            }
        }
        Self { f: f.clone(), line, lo, hi }
    }

    /// Where a point goes when this is worked in. `p` and `n` are the place
    /// on the plain surface; `now` is where it has got to.
    fn pressed(&self, p: V, n: V, now: V, arches: &[ArchAt]) -> V {
        let f = &self.f;
        let left = v(p.x.abs(), p.y, p.z);
        let ln = v(if p.x < 0.0 { -n.x } else { n.x }, n.y, n.z);
        if let Some(k) = f.arch {
            let Some(a) = arches.get(k) else { return now };
            if ln.x < 0.15 {
                return now;
            }
            let dz = (left.z - a.z).abs();
            let d = if left.y > a.y { (dz * dz + (left.y - a.y).powi(2)).sqrt() } else { dz };
            // Round it off where the surface turns to the top.
            let side = smooth(0.15, 0.6, ln.x);
            let much = if d < a.r { 1.0 } else { fall((d - a.r) / f.w[0].max(1e-6)) };
            let much = if f.edge { much.sqrt() } else { much };
            return now + v(if p.x < 0.0 { -1.0 } else { 1.0 }, 0.0, 0.0) * (much * f.h * side);
        }
        let (q, facing) = match f.v {
            Side::S => ([left.z, left.y], smooth(0.05, 0.35, ln.x)),
            Side::T => ([left.x, left.z], smooth(0.05, 0.35, ln.y)),
            Side::F => ([left.x, left.y], smooth(0.05, 0.35, ln.z)),
            Side::R => ([left.x, left.y], smooth(0.05, 0.35, -ln.z)),
        };
        if facing <= 0.0 || (0..2).any(|k| q[k] < self.lo[k] || q[k] > self.hi[k]) {
            return now;
        }
        let much = if f.area.len() > 2 {
            let inside = depth_in(&f.area, q);
            if inside <= 0.0 {
                return now;
            }
            let grown = |r: Option<[f64; 2]>, k: usize| {
                r.map_or(1.0, |r| {
                    let span = r[1] - r[0];
                    let t = if span.abs() < 1e-9 { 1.0 } else { (q[k] - r[0]) / span };
                    smooth(0.0, 1.0, t)
                })
            };
            smooth(0.0, f.w[0].max(1e-6), inside) * grown(f.ramp, 0) * grown(f.fade, 1)
        } else {
            let at = v(q[0], q[1], 0.0);
            let (s, d) = self.line.nearest(at);
            let t = s / self.line.length().max(1e-9);
            let left_of = self.line.tangent(s).cross(at - self.line.along(s)).z > 0.0;
            let w = if left_of { f.w[0] } else { f.w[1] }.max(1e-6);
            // Without a share to fade over, it is whole up to its end.
            let fade = |share: f64, t: f64| if share > 0.0 { smooth(0.0, share, t) } else { 1.0 };
            let ends = fade(f.ends[0], t) * fade(f.ends[1], 1.0 - t);
            let body = if f.edge { (1.0 - (d / w).clamp(0.0, 1.0)).powi(2) } else { fall(d / w) };
            body * ends
        };
        now + n * (much * f.h * facing)
    }
}

/// How far inside a polygon a point is (below zero: outside).
fn depth_in(area: &[[f64; 2]], q: [f64; 2]) -> f64 {
    let n = area.len();
    let mut inside = false;
    let mut near = f64::MAX;
    for i in 0..n {
        let (a, b) = (area[i], area[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l = ab[0] * ab[0] + ab[1] * ab[1];
        let t = (((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / l.max(1e-18)).clamp(0.0, 1.0);
        let d = ((a[0] + ab[0] * t - q[0]).powi(2) + (a[1] + ab[1] * t - q[1]).powi(2)).sqrt();
        near = near.min(d);
    }
    if inside { near } else { -near }
}
