//! Roofs: the line in which each wall ends under them, their planes, eaves,
//! verges, ridges and gutters, and what stands on them.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::front::{module, ways, without};
use crate::module::{Hole, Place, num, three};
use crate::plan::{self, Body, Side};
use crate::spec::{P2, Roof, Thing};
use crate::work::{Spot, Work};

/// How a wall ends at its top: so much above the last floor, or along a line
/// from left to right.
#[derive(Clone, Debug)]
pub(crate) enum Crown {
    Level(f64),
    Line(Vec<P2>),
}

/// The roof of one block and what it does to its walls.
#[derive(Clone, Debug)]
pub(crate) struct Crowns {
    pub roof: Roof,
    pub sides: Vec<Crown>,
    /// The ridge runs along the block's own x.
    pub along_x: bool,
    /// The slopes, with their outer faces.
    pub slopes: Vec<Slope>,
}

impl Crowns {
    pub fn side(&self, i: usize) -> Crown {
        self.sides.get(i).cloned().unwrap_or(Crown::Level(0.0))
    }
}

/// The height of a line at a place.
pub(crate) fn height(line: &[P2], x: f64) -> f64 {
    let mut y = line.first().map_or(0.0, |p| p[1]);
    for w in line.windows(2) {
        let ([x0, y0], [x1, y1]) = (w[0], w[1]);
        if x >= x0 && x1 > x0 {
            y = y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).min(1.0);
        }
    }
    y
}

/// The outer face of a slope. It begins `inset` behind a side of its block at
/// height `y`, and rises from there.
#[derive(Clone, Debug)]
pub(crate) struct Slope {
    pub side: usize,
    pub a: P2,
    pub way: P2,
    pub yaw: f64,
    pub len: f64,
    pub y: f64,
    pub pitch: f64,
    /// Where its unwrap begins.
    pub far: f64,
    /// How far up it goes, along itself.
    pub to: f64,
}

impl Slope {
    fn of(side: &Side, i: usize, inset: f64, y: f64, pitch: f64, to: f64) -> Slope {
        let (a, _) = side.place(0.0, -inset);
        Slope {
            side: i,
            a,
            way: side.way,
            yaw: side.yaw,
            len: side.len,
            y,
            pitch,
            far: side.far,
            to,
        }
    }
    /// Out of the wall, seen from above.
    fn out(&self) -> P2 {
        [-self.way[1], self.way[0]]
    }
    /// A place on it: `u` along the eaves from the left, `v` up the slope.
    pub fn at(&self, u: f64, v: f64) -> [f64; 3] {
        let (s, c) = self.pitch.to_radians().sin_cos();
        let o = self.out();
        [
            self.a[0] + self.way[0] * u - o[0] * v * c,
            self.y + v * s,
            self.a[1] + self.way[1] * u - o[1] * v * c,
        ]
    }
    fn normal(&self) -> [f64; 3] {
        let (s, c) = self.pitch.to_radians().sin_cos();
        let o = self.out();
        [o[0] * s, c, o[1] * s]
    }
    /// How far a place lies above it.
    pub fn over(&self, p: [f64; 3]) -> f64 {
        let (n, a) = (self.normal(), self.at(0.0, 0.0));
        (0..3).map(|k| (p[k] - a[k]) * n[k]).sum()
    }
}

/// What the roof of a block is, and how its walls end.
pub(crate) fn crown(body: &Body, roof: &Roof) -> Result<Crowns, String> {
    let [w, d] = body.size;
    let along_x = match roof.ridge.as_str() {
        "x" => true,
        "z" => false,
        _ => w >= d,
    };
    let rect = body.shape == "rect";
    let level = |h: f64| vec![Crown::Level(h); body.sides.len()];
    let (span, tan) = (if along_x { d } else { w }, roof.pitch.to_radians().tan());
    let needs = |what: &str| {
        if rect {
            Ok(())
        } else {
            Err(format!("block {}: a {what} roof needs a rect block", body.n))
        }
    };
    // Gables stand on the sides across the ridge.
    let gables = |line: Vec<P2>| -> Vec<Crown> {
        (0..4)
            .map(|i| {
                if (i % 2 == 1) == along_x { Crown::Line(line.clone()) } else { Crown::Level(0.0) }
            })
            .collect()
    };
    let half = span / 2.0;
    let sides = match roof.kind.as_str() {
        "none" | "cone" | "dome" | "pyramid" => level(0.0),
        "flat" => level(roof.parapet.max(0.0)),
        "hip" | "mansard" => {
            needs(&roof.kind)?;
            level(0.0)
        }
        "gable" => {
            needs("gable")?;
            gables(vec![[0.0, 0.0], [half, half * tan], [span, 0.0]])
        }
        "gambrel" => {
            needs("gambrel")?;
            let a = roof.knee / roof.pitch2.to_radians().tan();
            if a >= half {
                return Err(format!(
                    "block {}: the lower slopes of its roof meet each other",
                    body.n
                ));
            }
            let top = roof.knee + (half - a) * tan;
            gables(vec![
                [0.0, 0.0],
                [a, roof.knee],
                [half, top],
                [span - a, roof.knee],
                [span, 0.0],
            ])
        }
        "barrel" => {
            needs("barrel")?;
            gables(arc(span, roof.rise * half).to_vec())
        }
        "shed" => {
            needs("shed")?;
            let high = shed_side(roof)?;
            let deep = if high.is_multiple_of(2) { d } else { w };
            let rise = deep * tan;
            (0..4)
                .map(|i| match (i + 4 - high) % 4 {
                    0 => Crown::Level(rise),
                    2 => Crown::Level(0.0),
                    // To its right, the wall falls away from the high side.
                    1 => Crown::Line(vec![[0.0, rise], [deep, 0.0]]),
                    _ => Crown::Line(vec![[0.0, 0.0], [deep, rise]]),
                })
                .collect()
        }
        "saw" => {
            needs("saw")?;
            let n = roof.teeth.max(1);
            let step = w / n as f64;
            let line = |back: bool| -> Vec<P2> {
                (0..n)
                    .flat_map(|k| {
                        let x = k as f64 * step;
                        let (a, b) = if back { (0.0, step * tan) } else { (step * tan, 0.0) };
                        [[x, a], [x + step, b]]
                    })
                    .collect()
            };
            vec![
                Crown::Line(line(false)),
                Crown::Level(0.0),
                Crown::Line(line(true)),
                Crown::Level(step * tan),
            ]
        }
        other => {
            return Err(format!(
                "there is no roof {other}; there are flat, gable, hip, shed, mansard, gambrel, pyramid, cone, dome, barrel, saw, none"
            ));
        }
    };
    let mut out = Crowns { roof: roof.clone(), sides, along_x, slopes: Vec::new() };
    out.slopes = slopes(body, &out);
    Ok(out)
}

/// Half an ellipse over a span, in even steps of its angle.
fn arc(span: f64, rise: f64) -> [P2; 17] {
    std::array::from_fn(|k| {
        let t = std::f64::consts::PI * k as f64 / 16.0;
        [span / 2.0 * (1.0 - t.cos()), rise * t.sin()]
    })
}

fn shed_side(roof: &Roof) -> Result<usize, String> {
    match roof.ridge.as_str() {
        "" | "back" => Ok(2),
        "front" => Ok(0),
        "right" => Ok(1),
        "left" => Ok(3),
        other => Err(format!(
            "a shed roof's `ridge` is its high side: front right back left, not {other}"
        )),
    }
}

/// Upright thickness of a roof that leans so.
fn upright(roof: &Roof, pitch: f64) -> f64 {
    roof.thick / pitch.to_radians().cos()
}

fn slopes(body: &Body, c: &Crowns) -> Vec<Slope> {
    let roof = &c.roof;
    let [w, d] = body.size;
    let half = if c.along_x { d } else { w } / 2.0;
    let cos = |p: f64| p.to_radians().cos();
    let y = body.top() + upright(roof, roof.pitch);
    let eaves = |i: usize| i.is_multiple_of(2) == c.along_x;
    let one = |i: usize, inset: f64, y: f64, pitch: f64, to: f64| {
        Slope::of(&body.sides[i], i, inset, y, pitch, to)
    };
    match roof.kind.as_str() {
        "gable" => (0..4)
            .filter(|i| eaves(*i))
            .map(|i| one(i, 0.0, y, roof.pitch, half / cos(roof.pitch)))
            .collect(),
        "hip" => (0..4)
            .map(|i| one(i, 0.0, y, roof.pitch, half.min(w.min(d) / 2.0) / cos(roof.pitch)))
            .collect(),
        "gambrel" => {
            let a = roof.knee / roof.pitch2.to_radians().tan();
            let y2 = body.top() + upright(roof, roof.pitch2);
            (0..4)
                .filter(|i| eaves(*i))
                .flat_map(|i| {
                    let up = y - body.top() - (y2 - body.top());
                    // Where both outer faces meet.
                    let (t1, t2) = (roof.pitch2.to_radians().tan(), roof.pitch.to_radians().tan());
                    let x = a + (roof.knee + up - a * t1) / (t1 - t2).max(0.05);
                    let x = if (x - a).abs() > 0.3 { a } else { x };
                    [
                        one(i, 0.0, y2, roof.pitch2, x / cos(roof.pitch2)),
                        one(i, a, y + roof.knee, roof.pitch, (half - a) / cos(roof.pitch)),
                    ]
                })
                .collect()
        }
        "mansard" => (0..4)
            .map(|i| {
                let y = body.top() + upright(roof, roof.pitch2) * 0.4;
                one(i, 0.0, y, roof.pitch2, roof.knee / roof.pitch2.to_radians().sin())
            })
            .collect(),
        "shed" => {
            let high = shed_side(roof).unwrap_or(2);
            let deep = if high.is_multiple_of(2) { d } else { w };
            vec![one((high + 2) % 4, 0.0, y, roof.pitch, deep / cos(roof.pitch))]
        }
        _ => Vec::new(),
    }
}

/// How an end of a roof meets what stands beside it.
#[derive(Clone, Debug, PartialEq)]
enum End {
    /// So far beyond the wall.
    Free(f64),
    /// Against a higher wall.
    Wall,
    /// Into the slopes of block so and so, on its side so and so.
    Into(usize),
}

/// What a gable's side meets, asked at the height of its middle.
fn end(work: &Work<'_>, at: usize, side: &Side, rise: f64, over: f64) -> End {
    let body = &work.bodies[at];
    let (p, _) = side.place(side.len / 2.0, 0.06);
    for (i, b) in work.bodies.iter().enumerate() {
        if i == at
            || !plan::holds(&b.outline, p)
            || b.top() < body.top() - 0.4
            || b.foot > body.top()
        {
            continue;
        }
        if b.top() >= body.top() + rise * 0.8 {
            return End::Wall;
        }
        if !work.crowns[i].slopes.is_empty() {
            return End::Into(i);
        }
        return End::Wall;
    }
    End::Free(over)
}

/// One line of an eaves: from left to right, with how far it goes beyond.
struct Eave {
    a: P2,
    b: P2,
}

/// Which openings dormers cut into the slopes.
pub(crate) fn cuts(work: &mut Work<'_>) -> Result<(), String> {
    for i in 0..work.bodies.len() {
        let (body, crowns) = (work.bodies[i].clone(), work.crowns[i].clone());
        for d in dormers(work, &body, &crowns)? {
            work.slopes_cut.extend(d.holes.iter().map(|h| (i, d.slope, d.at, h.clone())));
        }
    }
    Ok(())
}

/// Eaves that run together: their lines, the roof they are of, their height.
type Eaves = (Vec<[P2; 2]>, Roof, f64);

/// All roofs.
pub(crate) fn roofs(work: &mut Work<'_>) -> Result<(), String> {
    // Eaves of the same height and section run round corners together.
    let mut eaves: BTreeMap<(i64, String), Eaves> = BTreeMap::new();
    for i in 0..work.bodies.len() {
        let (body, crowns) = (work.bodies[i].clone(), work.crowns[i].clone());
        let n = body.n.clone();
        let lines = roof(work, i, &body, &crowns).map_err(|e| format!("roof of {n}: {e}"))?;
        for (y, pitch, line) in lines {
            let r = &crowns.roof;
            let key = (
                (y * 1000.0).round() as i64,
                format!("{pitch:.2} {:?} {} {}", r.over, r.fascia, r.edge),
            );
            let e = eaves.entry(key).or_insert_with(|| (Vec::new(), r.clone(), pitch));
            e.0.extend(line.into_iter().map(|l| [l.a, l.b]));
        }
        things(work, &body, &crowns)?;
    }
    for ((y, _), (all, r, pitch)) in eaves {
        let y = y as f64 / 1000.0;
        for w in ways(all) {
            eaves_box(work, &w.p, w.closed, y, pitch, &r);
        }
    }
    Ok(())
}

/// The box under the edge of a roof, its board and its gutter. `y` is the top
/// of the wall.
fn eaves_box(work: &mut Work<'_>, way: &[P2], closed: bool, y: f64, pitch: f64, r: &Roof) {
    let p: Vec<Value> = way.iter().map(|p| three([p[0], y, p[1]])).collect();
    let (tan, e) = (pitch.to_radians().tan(), r.over[0].max(0.0));
    let tv = upright(r, pitch);
    let outer = |x: f64| tv - x * tan;
    let board = r.fascia.max(tv * 0.6);
    // The board's front, its top right under the tiles, and its foot.
    let x = e + 0.022;
    let (top, foot) = (outer(x) - 0.028, outer(x) - 0.028 - board);
    let under = if r.under.is_empty() { r.edge.clone() } else { r.under.clone() };
    let mut mold = |s: &[P2], m: &str, caps: bool| {
        let s: Vec<Value> = s.iter().map(|q| json!([num(q[0]), num(q[1])])).collect();
        work.out.parts.push(
            json!({"t": "mold", "p": p, "s": s, "closed": closed, "caps": caps && !closed, "m": m}),
        );
    };
    if r.soft > 0.0 {
        // Straw, cut level underneath and rounded over its edge.
        let c = r.soft.min(tv * 0.4);
        let far = e + 0.066;
        let up = outer(far) + 0.004;
        let low = up - tv * 0.72;
        let mut l = vec![[-0.01, low + (far - 0.05) * 0.10], [far - 0.05, low]];
        l.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(|k: f64| {
            let (s, x) = (k * 90.0).to_radians().sin_cos();
            [far - c * 0.55 * (1.0 - x), up - c * (1.0 - s) * 0.9]
        }));
        l.push([far - c * 0.55 - 0.10, outer(far - c * 0.55 - 0.10) + 0.002]);
        mold(&l, &r.edge, false);
        return;
    }
    if e > 0.04 {
        mold(&[[-0.01, foot + 0.02], [e, foot + 0.02]], &under, false);
    }
    // Shut at its ends as the box it is.
    mold(
        &[
            [-0.01, foot],
            [e, foot],
            [x, foot],
            [x, top],
            [e + 0.066, outer(e + 0.066) - 0.030],
            [-0.01, top.max(foot + 0.05)],
        ],
        &r.edge,
        true,
    );
    let Some(g) = &r.gutter else { return };
    let (cx, cy) = (e + 0.030 + g.r, top - 0.045);
    let ring = |r: f64, back: bool| -> Vec<P2> {
        (0..=8)
            .map(|k| {
                let k = if back { 8 - k } else { k };
                let t = std::f64::consts::PI * (1.0 + f64::from(k) / 8.0);
                [cx + r * t.cos(), cy + r * t.sin()]
            })
            .collect()
    };
    let mut s = ring(g.r, false);
    s.push([cx + g.r + 0.008, cy + 0.006]);
    s.push([cx + g.r - 0.004, cy + 0.010]);
    s.extend(ring(g.r - 0.006, true));
    mold(&s, &g.m, true);
}

type Lines = Vec<(f64, f64, Vec<Eave>)>;

fn roof(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    match c.roof.kind.as_str() {
        "none" => Ok(Vec::new()),
        "flat" => {
            flat(work, i, body, &c.roof)?;
            Ok(Vec::new())
        }
        "gable" | "gambrel" => pitched(work, i, body, c),
        "shed" => shed(work, i, body, c),
        "hip" => hip(work, i, body, c),
        "mansard" => mansard(work, i, body, c),
        "pyramid" => spire(work, i, body, c),
        "cone" | "dome" => turned(work, body, c),
        "barrel" => barrel(work, body, c),
        "saw" => saw(work, body, c),
        other => Err(format!("no roof {other}")),
    }
}

/// Puts a slope down as a sheet: what lies between two lines, `(u, v)`.
fn sheet(work: &mut Work<'_>, s: &Slope, foot: &[P2], top: &[P2], r: &Roof, holes: &[(P2, Hole)]) {
    let all = || foot.iter().chain(top);
    let u = all().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
    let v = all().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    let line = |l: &[P2]| -> Value {
        l.iter().map(|p| json!([num(p[0] - u.0), num(p[1] - v.0)])).collect()
    };
    let holes: Vec<Value> = (holes.iter())
        .map(|(at, h)| {
            json!({"x": num(at[0] + h.x - u.0), "y": num(at[1] + h.y - v.0), "w": num(h.w), "h": num(h.h),
                "m": if h.reveal.is_empty() { "lining" } else { &h.reveal }, "deep": num(h.deep.max(0.12))})
        })
        .collect();
    let mut wall = json!({"t": "wall", "at": three(s.at(u.0, v.0)), "rot": three([s.pitch - 90.0, s.yaw, 0.0]),
        "w": num(u.1 - u.0), "h": num(v.1 - v.0), "m": r.m, "edge": r.m, "thick": 0.03, "sides": "b",
        "holes": holes, "uv": [num(s.far + u.0), num(v.0)]});
    let level = |l: &[P2], y: f64| l.iter().all(|p| (p[1] - y).abs() < 1e-6);
    if !level(foot, v.0) {
        wall["foot"] = line(foot);
        wall["sides"] = "".into();
    }
    if !level(top, v.1) {
        wall["top"] = line(top);
    }
    work.out.parts.push(wall);
}

/// Where a slope runs into the slopes of another block: `u` at each height
/// `v`, for the end so and so (1: the right one).
fn valley(s: &Slope, hosts: &[Slope], from: f64, to: f64, right: bool) -> Option<Vec<P2>> {
    let facing: Vec<&Slope> = (hosts.iter())
        // Those that rise away from it.
        .filter(|h| {
            let o = h.out();
            let into = if right { s.way } else { [-s.way[0], -s.way[1]] };
            o[0] * into[0] + o[1] * into[1] < -0.3
        })
        .collect();
    if facing.is_empty() {
        return None;
    }
    let cut = |v: f64| -> f64 {
        let ends = facing.iter().map(|h| {
            let (f0, f1) = (h.over(s.at(0.0, v)), h.over(s.at(1.0, v)));
            let k = f1 - f0;
            if k.abs() < 1e-9 { 0.0 } else { -f0 / k }
        });
        if right { ends.fold(f64::MIN, f64::max) } else { ends.fold(f64::MAX, f64::min) }
    };
    // Between two slopes of the host its line has a corner.
    let n = 24;
    let vs: Vec<f64> = (0..=n).map(|k| from + (to - from) * f64::from(k) / f64::from(n)).collect();
    let all: Vec<P2> = vs.iter().map(|v| [cut(*v), *v]).collect();
    let mut out = vec![all[0]];
    for w in all.windows(3) {
        let bent = (w[2][0] - 2.0 * w[1][0] + w[0][0]).abs();
        if bent > 1e-6 {
            out.push(w[1]);
        }
    }
    out.push(all[all.len() - 1]);
    Some(out)
}

/// The stretches of a side at its eaves that nothing stands before.
fn open(work: &Work<'_>, i: usize, side: &Side) -> Vec<P2> {
    let top = work.bodies[i].top();
    plan::seen(&work.bodies, i, side, [top - 0.4, top])
}

/// Gable and gambrel.
fn pitched(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let gable = if c.along_x { [3, 1] } else { [0, 2] };
    let Crown::Line(line) = c.side(gable[0]) else { return Ok(Vec::new()) };
    let rise = line.iter().map(|p| p[1]).fold(0.0, f64::max);
    let ends = gable.map(|g| end(work, i, &body.sides[g], rise, r.over[1].max(0.0)));
    let mut lines = Vec::new();
    let mut ridge: Vec<[f64; 3]> = Vec::new();
    let dormers = dormers(work, body, c)?;
    for (k, s) in c.slopes.iter().enumerate() {
        let lower = r.kind == "gable" || k % 2 == 0;
        let side = &body.sides[s.side];
        // Its left end is the gable that comes before it going round.
        let left = if gable[0] == (s.side + 3) % 4 { 0 } else { 1 };
        let (le, re) = (&ends[left], &ends[1 - left]);
        let over = |e: &End| match e {
            End::Free(o) => *o,
            _ => 0.0,
        };
        let reach =
            if lower { -(r.over[0].max(0.0) + 0.07) / s.pitch.to_radians().cos() } else { 0.0 };
        let (u0, u1) = (-over(le), s.len + over(re));
        let free = if lower { open(work, i, side) } else { vec![[0.0, s.len]] };
        // Its lower edge goes over the eaves where they are free.
        let mut foot: Vec<P2> = Vec::new();
        if lower {
            for f in &free {
                let a = if f[0] < 0.02 { u0 } else { f[0] };
                let b = if f[1] > s.len - 0.02 { u1 } else { f[1] };
                if foot.last().map_or(u0, |p| p[0]) < a - 1e-6 {
                    foot.push([foot.last().map_or(u0, |p| p[0]), 0.0]);
                    foot.push([a, 0.0]);
                }
                foot.extend([[a, reach], [b, reach]]);
            }
            if foot.last().map_or(u0, |p| p[0]) < u1 - 1e-6 {
                foot.push([foot.last().map_or(u0, |p| p[0]), 0.0]);
                foot.push([u1, 0.0]);
            }
        } else {
            foot = vec![[u0, 0.0], [u1, 0.0]];
        }
        let low = foot.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        let mut top = vec![[u0, s.to], [u1, s.to]];
        // Into another roof: along the valley.
        for (e, right) in [(le, false), (re, true)] {
            let End::Into(h) = e else { continue };
            let Some(cut) = valley(s, &work.crowns[*h].slopes, low, s.to, right) else { continue };
            let last = cut[cut.len() - 1];
            if right {
                foot.retain(|p| p[0] < cut[0][0] - 1e-3);
                if foot.is_empty() {
                    foot.push([u0, low]);
                }
                let y = foot[foot.len() - 1][1];
                foot.push([cut[0][0], y]);
                foot.extend(cut.iter().skip(1));
                top[1][0] = last[0];
            } else {
                foot.retain(|p| p[0] > cut[0][0] + 1e-3);
                if foot.is_empty() {
                    foot.push([u1, low]);
                }
                let y = foot[0][1];
                let mut own: Vec<P2> = cut.iter().skip(1).rev().copied().collect();
                own.push([cut[0][0], y]);
                own.extend(foot);
                foot = own;
                top[0][0] = last[0];
            }
        }
        let holes: Vec<(P2, Hole)> = (dormers.iter().filter(|d| d.slope == k))
            .flat_map(|d| d.holes.iter().map(|h| (d.at, h.clone())))
            .collect();
        sheet(work, s, &foot, &top, r, &holes);
        if ridge.is_empty() && (r.kind == "gable" || k % 2 == 1) {
            ridge = vec![s.at(top[0][0], s.to), s.at(top[1][0], s.to)];
        }
        if lower {
            let mut eave = Vec::new();
            for f in &free {
                let a = if f[0] < 0.02 { u0 } else { f[0] };
                let b = if f[1] > s.len - 0.02 { u1 } else { f[1] };
                eave.push(Eave { a: side.place(a, 0.0).0, b: side.place(b, 0.0).0 });
                let kit = r.eaves_kit.clone();
                row_on(work, s, kit.as_ref(), [a, b], reach)?;
                pipes(work, body, s, r, [a, b], f);
            }
            lines.push((body.top(), s.pitch, eave));
        }
    }
    for d in dormers {
        d.put(work)?;
    }
    if let [a, b] = ridge[..] {
        cap(work, r.ridge_kit.as_ref(), a, b, r)?;
    }
    // Boards and soffits up the free gables.
    for (g, e) in gable.iter().zip(&ends) {
        let End::Free(o) = e else { continue };
        let side = &body.sides[*g];
        verge(work, body, side, &line, *o, r)?;
    }
    Ok(lines)
}

/// The board that closes a roof over a gable, and the soffit behind it.
fn verge(
    work: &mut Work<'_>,
    body: &Body,
    side: &Side,
    line: &[P2],
    o: f64,
    r: &Roof,
) -> Result<(), String> {
    // On over the eaves at both ends.
    let e = r.over[0].max(0.0) + 0.066;
    let mut l: Vec<P2> = line.to_vec();
    let n = l.len();
    let slope = |a: P2, b: P2| (b[1] - a[1]) / (b[0] - a[0]);
    let (first, last) = (slope(l[0], l[1]), slope(l[n - 2], l[n - 1]));
    if first > 0.0 {
        l[0] = [l[0][0] - e, l[0][1] - e * first];
    }
    if last < 0.0 {
        l[n - 1] = [l[n - 1][0] + e, l[n - 1][1] + e * last];
    }
    let p: Vec<Value> = (l.iter())
        .map(|q| {
            let (p, _) = side.place(q[0], 0.0);
            three([p[0], body.top() + q[1], p[1]])
        })
        .collect();
    let (s, c) = side.yaw.to_radians().sin_cos();
    let face = three([s, 0.0, c]);
    // Down to the soffit, or one would look in between the two.
    let (t, b) = (r.thick, r.barge.max(r.thick + 0.02));
    let mut mold = |s: &[P2], m: &str, caps: bool| {
        let s: Vec<Value> = s.iter().map(|q| json!([num(q[0]), num(q[1])])).collect();
        work.out
            .parts
            .push(json!({"t": "mold", "p": p, "s": s, "face": face, "caps": caps, "m": m}));
    };
    let under = if r.under.is_empty() { &r.edge } else { &r.under };
    if r.soft > 0.0 {
        // Straw, cut slanting and rounded over.
        let c = r.soft.min(t * 0.5);
        let round = |k: f64| {
            let (s, e) = (k * 90.0).to_radians().sin_cos();
            [o - c + c * e, t + 0.006 - c + c * s]
        };
        let mut l = vec![[-0.01, 0.0], [o - 0.10, 0.0], [o - 0.03, 0.05]];
        l.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(round));
        l.push([o - c - 0.10, t + 0.002]);
        mold(&l, &r.edge, false);
        return Ok(());
    }
    if o > 0.05 {
        mold(&[[-0.01, 0.0], [o - 0.024, 0.0]], under, false);
    }
    mold(
        &[
            [o - 0.026, t - b],
            [o + 0.004, t - b],
            [o + 0.004, t + 0.012],
            [o - 0.050, t + 0.012],
            [o - 0.050, t - 0.01],
            [o - 0.026, t - 0.01],
        ],
        &r.edge,
        true,
    );
    if r.verge_kit.is_some() {
        for w in l.windows(2) {
            let at = |q: P2| {
                let (p, _) = side.place(q[0], o);
                [p[0], body.top() + q[1] + t / (slope(w[0], w[1])).atan().cos(), p[1]]
            };
            along(work, r.verge_kit.as_ref(), at(w[0]), at(w[1]), None)?;
        }
    }
    Ok(())
}

/// Modules along the lower edge of a slope, lying in it.
fn row_on(
    work: &mut Work<'_>,
    s: &Slope,
    kit: Option<&Value>,
    u: P2,
    v: f64,
) -> Result<(), String> {
    if kit.is_none() || u[1] - u[0] < 0.1 {
        return Ok(());
    }
    along(work, kit, s.at(u[0], v), s.at(u[1], v), Some(s.pitch))
}

/// A module laid piece by piece from one place to another: x runs along, y up,
/// z out to the right of the way. `lies`: it leans with a slope. The kit's
/// `step` says how long a piece is.
fn along(
    work: &mut Work<'_>,
    kit: Option<&Value>,
    a: [f64; 3],
    b: [f64; 3],
    lies: Option<f64>,
) -> Result<(), String> {
    let Some(kit) = kit else { return Ok(()) };
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let flat = d[0].hypot(d[2]);
    let long = flat.hypot(d[1]);
    if long < 0.05 {
        return Ok(());
    }
    let kit = module(work, kit, 0)?;
    let mut given = work.b.vars.clone();
    given.insert("seed".into(), num(work.b.seed));
    // Once to ask how long a piece is, and then as it fits.
    let ask = |work: &Work<'_>, given: &Map<String, Value>| work.kits.make(&kit, given);
    let step = ask(work, &given)?.with.get("step").and_then(Value::as_f64).unwrap_or(0.4);
    let n = (long / step.max(0.02)).round().max(1.0);
    given.insert("w".into(), num(long / n));
    given.insert("step".into(), num(long / n));
    let mut own = kit.clone();
    if let Some(w) = own.get_mut("with").and_then(Value::as_object_mut) {
        w.remove("step");
    }
    let mut made = work.kits.make(&own, &given)?;
    let yaw = (-d[2]).atan2(d[0]).to_degrees();
    let up = d[1].atan2(flat).to_degrees();
    let rot = match lies {
        Some(pitch) => [pitch - 90.0, 0.0, 0.0],
        None => [0.0, 0.0, up],
    };
    if rot.iter().any(|r| r.abs() > 1e-6) {
        let parts = std::mem::take(&mut made.parts);
        made.parts = vec![json!({"t": "group", "rot": three(rot), "parts": parts})];
    }
    for k in 0..n as usize {
        let t = (k as f64 + 0.5) / n;
        let at = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
        work.out.module("", &made, Spot { at, yaw })?;
    }
    Ok(())
}

/// What covers a ridge or a hip: tiles of its own, or a plain round cap.
fn cap(
    work: &mut Work<'_>,
    kit: Option<&Value>,
    a: [f64; 3],
    b: [f64; 3],
    r: &Roof,
) -> Result<(), String> {
    if kit.is_some() {
        return along(work, kit, a, b, None);
    }
    let w = 0.085;
    let s: Vec<Value> = (0..=8)
        .map(|k| {
            let t = std::f64::consts::PI * f64::from(k) / 8.0;
            json!([num(w * t.cos()), num(w * 0.62 * t.sin() - 0.035)])
        })
        .collect();
    work.out.parts.push(json!({"t": "mold", "p": [three(a), three(b)], "s": s, "caps": true, "sharp": 40, "m": r.m}));
    Ok(())
}

/// Rain pipes from the gutter to the ground.
fn pipes(work: &mut Work<'_>, body: &Body, s: &Slope, r: &Roof, u: P2, wall: &P2) {
    let Some(g) = r.gutter.clone() else { return };
    let side = &body.sides[s.side];
    let e = r.over[0].max(0.0);
    let tan = s.pitch.to_radians().tan();
    let x = e + 0.022;
    let lip = body.top() + upright(r, s.pitch) - x * tan - 0.028 - 0.045 - g.r;
    for (name, share) in &g.pipes {
        if *name != side.name && *name != format!("{}.{}", body.n, side.name) {
            continue;
        }
        let along = (wall[0] + 0.12).max(wall[0] + (wall[1] - wall[0]) * share).min(wall[1] - 0.12);
        if along < u[0] || along > u[1] || (side.len * share - along).abs() > side.len * 0.5 {
            continue;
        }
        let k = g.r * 0.72;
        let at = |out: f64, y: f64| {
            let (p, _) = side.place(along, out);
            three([p[0], y, p[1]])
        };
        let near = k + 0.035;
        let cx = e + 0.030 + g.r;
        let mut p = vec![at(cx, lip + 0.01), at(cx, lip - 0.05)];
        if cx - near > 0.06 {
            let down = (cx - near) * 0.75;
            p.push(at(near, lip - 0.08 - down));
        }
        let foot = body.foot.max(0.0);
        p.extend([at(near, foot + 0.20), at(near + 0.09, foot + 0.06)]);
        work.out
            .parts
            .push(json!({"t": "tube", "p": p, "r": num(k), "m": g.m, "n": 12, "lin": true}));
        // Its clips.
        let high = lip - 0.6 - foot;
        let n = (high / 1.9).ceil().max(1.0);
        for i in 0..n as usize {
            let y = foot + 0.35 + high * (i as f64 + 0.4) / n;
            let (q, yaw) = side.place(along, near);
            work.out.parts.push(json!({"t": "lathe", "at": three([q[0], y, q[1]]), "rot": [0, 0, 90], "n": 14, "m": g.m,
                "p": [[-0.018, num(k)], [-0.018, num(k + 0.007)], [0.018, num(k + 0.007)], [0.018, num(k)]]}));
            let (q, _) = side.place(along, near / 2.0 - 0.01);
            work.out.parts.push(
                json!({"t": "box", "at": three([q[0], y, q[1]]), "rot": three([0.0, yaw, 0.0]),
                "size": [0.022, 0.026, num(near)], "r": 0, "m": g.m}),
            );
        }
    }
}

fn shed(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let Some(s) = c.slopes.first() else { return Ok(Vec::new()) };
    let high = (s.side + 2) % 4;
    let rise = body.size[if high % 2 == 0 { 1 } else { 0 }] * r.pitch.to_radians().tan();
    let ends = [(s.side + 3) % 4, (s.side + 1) % 4]
        .map(|g| end(work, i, &body.sides[g], rise, r.over[1].max(0.0)));
    let back = end(work, i, &body.sides[high], rise, r.over[0].max(0.0));
    let over = |e: &End| match e {
        End::Free(o) => *o,
        _ => 0.0,
    };
    let cos = s.pitch.to_radians().cos();
    let (u0, u1) = (-over(&ends[0]), s.len + over(&ends[1]));
    let reach = -(r.over[0].max(0.0) + 0.07) / cos;
    let to = s.to + over(&back) / cos;
    let made = dormers(work, body, c)?;
    let holes: Vec<(P2, Hole)> =
        made.iter().flat_map(|d| d.holes.iter().map(|h| (d.at, h.clone()))).collect();
    sheet(work, s, &[[u0, reach], [u1, reach]], &[[u0, to], [u1, to]], r, &holes);
    for d in made {
        d.put(work)?;
    }
    row_on(work, s, r.eaves_kit.as_ref(), [u0, u1], reach)?;
    pipes(work, body, s, r, [u0, u1], &[0.0, s.len]);
    let side = &body.sides[s.side];
    for (g, e) in [(s.side + 3) % 4, (s.side + 1) % 4].iter().zip(&ends) {
        let (End::Free(o), Crown::Line(line)) = (e, c.side(*g)) else { continue };
        let mut line = line;
        // On over the high wall.
        let more = over(&back) + 0.02;
        let n = line.len() - 1;
        let k = (line[n][1] - line[0][1]) / (line[n][0] - line[0][0]);
        if k > 0.0 {
            line[n] = [line[n][0] + more, line[n][1] + k * more]
        } else {
            line[0] = [line[0][0] - more, line[0][1] - k * more]
        }
        verge(work, body, &body.sides[*g], &line, *o, r)?;
    }
    if let End::Free(o) = back {
        // The board along its upper edge.
        let p = [s.at(u0, to), s.at(u1, to)].map(three);
        let (sn, cs) = body.sides[high].yaw.to_radians().sin_cos();
        let b = r.fascia.max(r.thick);
        work.out.parts.push(json!({"t": "mold", "p": [p[1], p[0]], "face": three([sn, 0.0, cs]), "caps": true, "m": r.edge,
            "s": [[num(-o - 0.02), num(-r.thick - 0.004)], [-0.02, num(-r.thick - 0.004)], [-0.02, num(-b)], [0.004, num(-b)], [0.004, 0.012], [-0.06, 0.012]]}));
    }
    let (a, b) = (side.place(u0, 0.0).0, side.place(u1, 0.0).0);
    Ok(vec![(body.top(), s.pitch, vec![Eave { a, b }])])
}

fn hip(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let dormers = dormers(work, body, c)?;
    let reach = (r.over[0].max(0.0) + 0.07) / r.pitch.to_radians().cos();
    let e = r.over[0].max(0.0) + 0.07;
    let run = body.size[0].min(body.size[1]) / 2.0;
    let mut eave = Vec::new();
    for (k, s) in c.slopes.iter().enumerate() {
        let holes: Vec<(P2, Hole)> = (dormers.iter().filter(|d| d.slope == k))
            .flat_map(|d| d.holes.iter().map(|h| (d.at, h.clone())))
            .collect();
        let mut top = vec![[-e, -reach], [run, s.to]];
        if s.len - 2.0 * run > 1e-6 {
            top.push([s.len - run, s.to]);
        }
        top.push([s.len + e, -reach]);
        sheet(work, s, &[[-e, -reach], [s.len + e, -reach]], &top, r, &holes);
        cap(work, r.hip_kit.as_ref(), s.at(-e, -reach), s.at(run, s.to), r)?;
        if k == 0 || k == 1 {
            let (a, b) = (s.at(run, s.to), s.at(s.len - run, s.to));
            if s.len - 2.0 * run > 0.05 {
                cap(work, r.ridge_kit.as_ref(), a, b, r)?;
            }
        }
        let side = &body.sides[s.side];
        for f in open(work, i, side) {
            eave.push(Eave { a: side.place(f[0], 0.0).0, b: side.place(f[1], 0.0).0 });
            pipes(work, body, s, r, f, &f);
        }
        row_on(work, s, r.eaves_kit.as_ref(), [-e, s.len + e], -reach)?;
    }
    for d in dormers {
        d.put(work)?;
    }
    Ok(vec![(body.top(), r.pitch, eave)])
}

/// Steep below, with windows, and nearly flat above.
fn mansard(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let dormers = dormers(work, body, c)?;
    let a = r.knee / r.pitch2.to_radians().tan();
    let e = 0.05;
    let reach = e / r.pitch2.to_radians().cos();
    for (k, s) in c.slopes.iter().enumerate() {
        let holes: Vec<(P2, Hole)> = (dormers.iter().filter(|d| d.slope == k))
            .flat_map(|d| d.holes.iter().map(|h| (d.at, h.clone())))
            .collect();
        let up = s.to;
        let top = [[-e, -reach], [a, up], [s.len - a, up], [s.len + e, -reach]];
        sheet(work, s, &[[-e, -reach], [s.len + e, -reach]], &top, r, &holes);
        cap(work, r.hip_kit.as_ref(), s.at(-e, -reach), s.at(a, up), r)?;
        let side = &body.sides[s.side];
        for f in open(work, i, side) {
            pipes(work, body, s, r, f, &f);
        }
    }
    for d in dormers {
        d.put(work)?;
    }
    // Its upper part is a low hip on a smaller block.
    let mut up = body.clone();
    let y = c.slopes[0].at(0.0, c.slopes[0].to)[1];
    let inset = a - 0.02;
    up.size = [body.size[0] - 2.0 * inset, body.size[1] - 2.0 * inset];
    if up.size[0] < 0.4 || up.size[1] < 0.4 {
        return Err("the lower part of the mansard meets itself: make its knee lower".into());
    }
    let n = body.y.len() - 1;
    up.y[n] = y - 0.06;
    for (k, s) in up.sides.iter_mut().enumerate() {
        let p = body.sides[k].place(inset, -inset).0;
        s.a = p;
        s.len = body.sides[k].len - 2.0 * inset;
    }
    let mut low = r.clone();
    low.kind = "hip".into();
    low.over = [0.12, 0.12];
    low.fascia = 0.14;
    low.gutter = None;
    low.dormers.clear();
    low.eaves_kit = None;
    low.verge_kit = None;
    if !r.upper.is_empty() {
        low.m.clone_from(&r.upper);
    }
    let crowns = Crowns {
        slopes: Vec::new(),
        roof: low,
        sides: vec![Crown::Level(0.0); 4],
        along_x: up.size[0] >= up.size[1],
    };
    let crowns = Crowns { slopes: slopes(&up, &crowns), ..crowns };
    let e = low_hip(work, &up, &crowns)?;
    eaves_box(work, &e, true, up.y[n], crowns.roof.pitch, &crowns.roof);
    Ok(Vec::new())
}

fn low_hip(work: &mut Work<'_>, up: &Body, c: &Crowns) -> Result<Vec<P2>, String> {
    let r = &c.roof;
    let e = r.over[0] + 0.07;
    let reach = e / r.pitch.to_radians().cos();
    let run = up.size[0].min(up.size[1]) / 2.0;
    for (k, s) in c.slopes.iter().enumerate() {
        let mut top = vec![[-e, -reach], [run, s.to]];
        if s.len - 2.0 * run > 1e-6 {
            top.push([s.len - run, s.to]);
        }
        top.push([s.len + e, -reach]);
        sheet(work, s, &[[-e, -reach], [s.len + e, -reach]], &top, r, &[]);
        cap(work, r.hip_kit.as_ref(), s.at(-e, -reach), s.at(run, s.to), r)?;
        if k < 2 && s.len - 2.0 * run > 0.05 {
            cap(work, r.ridge_kit.as_ref(), s.at(run, s.to), s.at(s.len - run, s.to), r)?;
        }
    }
    Ok(up.sides.iter().map(|s| s.a).collect())
}

/// Slopes from every side to one point.
fn spire(work: &mut Work<'_>, i: usize, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let n = body.sides.len() as f64;
    let mid = body.outline.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    if body.sides[0].round.is_some() {
        return turned(work, body, c);
    }
    // As steep as the pitch says on the nearest side; the others go to the
    // same point.
    let away = |s: &Side| {
        let o = [-s.way[1], s.way[0]];
        (s.a[0] - mid[0]) * o[0] + (s.a[1] - mid[1]) * o[1]
    };
    let near = body.sides.iter().map(away).fold(f64::MAX, f64::min);
    let y = body.top() + upright(r, r.pitch);
    let tip = [mid[0], y + near * r.pitch.to_radians().tan(), mid[1]];
    let mut eave = Vec::new();
    let mut lowest = r.pitch;
    for (k, side) in body.sides.iter().enumerate() {
        let run = away(side);
        let pitch = (tip[1] - y).atan2(run).to_degrees();
        lowest = lowest.min(pitch);
        let to = run / pitch.to_radians().cos();
        let s = Slope::of(side, k, 0.0, y, pitch, to);
        let foot_of = (mid[0] - side.a[0]) * side.way[0] + (mid[1] - side.a[1]) * side.way[1];
        let e = r.over[0].max(0.0) + 0.07;
        let reach = e / pitch.to_radians().cos();
        // The hips go on in a straight line below the wall's top.
        let (l, q) = (foot_of / run * e, (side.len - foot_of) / run * e);
        let top = [[-l, -reach], [foot_of, to], [side.len + q, -reach]];
        sheet(work, &s, &[[-l, -reach], [side.len + q, -reach]], &top, r, &[]);
        cap(work, r.hip_kit.as_ref(), s.at(-l, -reach), s.at(foot_of, to), r)?;
        for f in open(work, i, side) {
            eave.push(Eave { a: side.place(f[0], 0.0).0, b: side.place(f[1], 0.0).0 });
            pipes(work, body, &s, r, f, &f);
        }
    }
    finial(work, tip, r)?;
    Ok(vec![(body.top(), lowest, eave)])
}

/// What crowns the point of a roof: its ridge kit.
fn finial(work: &mut Work<'_>, tip: [f64; 3], r: &Roof) -> Result<(), String> {
    let Some(kit) = &r.ridge_kit else { return Ok(()) };
    let kit = module(work, kit, 0)?;
    let made = work.kits.make(&kit, &work.b.vars.clone())?;
    work.out.module("", &made, Spot { at: tip, yaw: 0.0 })
}

/// Cones and domes over round and many-sided blocks.
fn turned(work: &mut Work<'_>, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let half = body.size[0].min(body.size[1]) / 2.0;
    let e = r.over[0].max(0.0);
    let y = body.top();
    let mut p: Vec<P2> = Vec::new();
    if r.kind == "dome" {
        let rise = r.rise * half;
        let around = half + e;
        // A foot of its own under it.
        p.push([-0.06, around + 0.02]);
        p.push([0.05, around + 0.02]);
        p.push([0.05, around - 0.02]);
        for k in 0..=14 {
            let t = std::f64::consts::FRAC_PI_2 * f64::from(k) / 14.0;
            p.push([0.05 + rise * t.sin(), (around - 0.02) * t.cos()]);
        }
    } else {
        let tan = r.pitch.to_radians().tan();
        let tv = upright(r, r.pitch);
        let to = half * tan + tv;
        p.push([tv - (e + 0.07) * tan - 0.03, half + e + 0.07]);
        for k in 0..=10 {
            let t = f64::from(k) / 10.0;
            // Bell-shaped at its foot where `rise` is not 1.
            let bell = (r.rise - 1.0) * 0.18 * half * tan * (std::f64::consts::PI * t).sin();
            let out = (half + e + 0.07) * (1.0 - t);
            p.push([(to - out * tan) - bell, out]);
        }
    }
    let n = if body.sides[0].round.is_some() { 48 } else { body.sides.len() };
    let l: Vec<Value> = p.iter().map(|q| json!([num(q[0]), num(q[1].max(0.0004))])).collect();
    work.out.parts.push(json!({"t": "lathe", "at": three([body.at[0], y, body.at[1]]), "rot": [0, 0, 90], "p": l, "n": n, "m": r.m}));
    if e > 0.02 {
        // What one sees from below, back to the wall.
        let (o, low) = (p[0][1], p[0][0]);
        work.out.parts.push(json!({"t": "lathe", "at": three([body.at[0], y, body.at[1]]), "rot": [0, 0, 90], "n": n,
            "p": [[num(low), num(o)], [num(low - 0.02), num(o - 0.03)], [num(low - 0.02), num(half - 0.02)]], "m": if r.under.is_empty() { &r.edge } else { &r.under }}));
    }
    let tip = [body.at[0], y + p[p.len() - 1][0], body.at[1]];
    finial(work, tip, r)?;
    Ok(Vec::new())
}

/// A round vault from gable to gable.
fn barrel(work: &mut Work<'_>, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let g = if c.along_x { 1 } else { 0 };
    let Crown::Line(line) = c.side(g) else { return Ok(Vec::new()) };
    let side = &body.sides[g];
    let o = r.over[1].max(0.0);
    let long = body.size[usize::from(!c.along_x)];
    let (s, k) = side.yaw.to_radians().sin_cos();
    let p: Vec<Value> = (line.iter())
        .map(|q| {
            let (p, _) = side.place(q[0], 0.0);
            three([p[0], body.top() + q[1], p[1]])
        })
        .collect();
    let t = r.thick;
    let sect = [[o, 0.0], [o, t], [-long - o, t], [-long - o, 0.0]];
    let sect: Vec<Value> = sect.iter().map(|q| json!([num(q[0]), num(q[1])])).collect();
    work.out.parts.push(json!({"t": "mold", "p": p, "s": sect, "face": three([s, 0.0, k]), "sharp": 40, "m": r.m, "caps": true}));
    if o > 0.02 {
        for s in [
            json!([[-0.01, 0.0], [num(o), 0.0]]),
            json!([[num(-long - o), 0.0], [num(-long + 0.01), 0.0]]),
        ] {
            work.out.parts.push(json!({"t": "mold", "p": p, "s": s, "face": three([side.yaw.to_radians().sin(), 0.0, side.yaw.to_radians().cos()]), "sharp": 40,
                "m": if r.under.is_empty() { &r.edge } else { &r.under }}));
        }
    }
    Ok(Vec::new())
}

/// Teeth of a saw: glass that looks to one side, a slope behind it.
fn saw(work: &mut Work<'_>, body: &Body, c: &Crowns) -> Result<Lines, String> {
    let r = &c.roof;
    let n = r.teeth.max(1);
    let [w, d] = body.size;
    let step = w / n as f64;
    let rise = step * r.pitch.to_radians().tan();
    let cos = r.pitch.to_radians().cos();
    let tv = upright(r, r.pitch);
    // Its right side: the slopes fall to the right.
    let side = &body.sides[1];
    for k in 0..n {
        let inset = (n - 1 - k) as f64 * step;
        let s = Slope::of(side, 1, inset, body.top() + tv, r.pitch, step / cos);
        let low = if k + 1 == n { -0.08 } else { 0.0 };
        sheet(
            work,
            &s,
            &[[-0.05, low], [d + 0.05, low]],
            &[[-0.05, step / cos], [d + 0.05, step / cos]],
            r,
            &[],
        );
        // The glazed side looks to the left.
        if let Some(kit) = &r.eaves_kit {
            let left = &body.sides[3];
            let (a, b) =
                (left.place(0.0, -(k as f64) * step).0, left.place(left.len, -(k as f64) * step).0);
            let kit = module(work, kit, 0)?;
            let count = (d / 2.4).round().max(1.0);
            let mut given = work.b.vars.clone();
            for (key, v) in [("w", d / count), ("h", rise + tv), ("thick", body.thick)] {
                given.insert(key.into(), num(v));
            }
            let made = work.kits.make(&kit, &given)?;
            for q in 0..count as usize {
                let t = (q as f64 + 0.5) / count;
                let at = [a[0] + (b[0] - a[0]) * t, body.top(), a[1] + (b[1] - a[1]) * t];
                work.out.module("", &made, Spot { at, yaw: left.yaw })?;
            }
        }
    }
    Ok(Vec::new())
}

/// A deck and the parapet round it.
fn flat(work: &mut Work<'_>, i: usize, body: &Body, r: &Roof) -> Result<(), String> {
    let y = body.top();
    let others: Vec<(usize, Body)> = (work.bodies.iter().enumerate())
        .filter(|(j, b)| *j != i && b.top() > y + 0.05 && b.foot <= y + 0.05)
        .map(|(j, b)| (j, b.clone()))
        .collect();
    let straight =
        |b: &Body| b.shape == "rect" && ((b.turn - body.turn) / 90.0).fract().abs() < 1e-6;
    if body.shape == "rect" && others.iter().all(|(_, b)| straight(b)) {
        // Strip by strip, as what stands on it leaves room.
        let [w, d] = body.size;
        let (sn, cs) = body.turn.to_radians().sin_cos();
        let own = |p: P2| {
            let q = [p[0] - body.at[0], p[1] - body.at[1]];
            [q[0] * cs - q[1] * sn, q[0] * sn + q[1] * cs]
        };
        let shut: Vec<[P2; 2]> = (others.iter())
            .map(|(_, b)| {
                let c: Vec<P2> = b.outline.iter().map(|p| own(*p)).collect();
                [0, 1].map(|k| {
                    let all = c.iter().map(|p| p[k]);
                    [all.clone().fold(f64::MAX, f64::min), all.fold(f64::MIN, f64::max)]
                })
            })
            .collect();
        let mut zs = vec![-d / 2.0, d / 2.0];
        zs.extend(shut.iter().flat_map(|s| s[1]).filter(|z| z.abs() < d / 2.0));
        zs.sort_by(f64::total_cmp);
        zs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        for z in zs.windows(2) {
            let mid = (z[0] + z[1]) / 2.0;
            let mut free = vec![[-w / 2.0, w / 2.0]];
            for s in shut.iter().filter(|s| s[1][0] < mid && s[1][1] > mid) {
                free = without(free, s[0]);
            }
            for f in free {
                // Looks up: x to the right, its foot at the front.
                let p = body.world([f[0], z[1]]);
                work.out.parts.push(json!({"t": "wall", "at": three([p[0], y, p[1]]), "rot": three([-90.0, body.turn, 0.0]),
                    "w": num(f[1] - f[0]), "h": num(z[1] - z[0]), "m": r.m, "uv": [num(f[0]), num(-z[1])]}));
            }
        }
    } else {
        let p: Vec<Value> = body.outline.iter().map(|p| json!([num(p[0]), num(p[1])])).collect();
        work.out.parts.push(json!({"t": "slab", "v": "t", "p": p, "at": num(y - 0.03), "thick": 0.06, "r": 0.0, "q": 1.2, "m": r.m}));
    }
    let high = r.parapet;
    let mut all = Vec::new();
    for side in &body.sides {
        if let Some((radius, mid)) = side.round {
            if high > 0.02 {
                let rim = |a: f64, b: f64| json!([num(a), num(b)]);
                work.out.parts.push(json!({"t": "lathe", "at": three([mid[0], y, mid[1]]), "rot": [0, 0, 90], "n": 48, "m": r.edge,
                    "p": [rim(high, radius - r.wall), rim(0.0, radius - r.wall)]}));
            }
            let s = coping(r);
            let n = 64;
            let p: Vec<Value> = (0..n)
                .map(|k| {
                    let t = f64::from(k) / f64::from(n) * std::f64::consts::TAU;
                    three([mid[0] - radius * t.sin(), y + high, mid[1] - radius * t.cos()])
                })
                .collect();
            work.out
                .parts
                .push(json!({"t": "mold", "p": p, "s": s, "closed": true, "m": r.coping}));
            continue;
        }
        // Blocks as high as this one, or higher, have no parapet between.
        for f in plan::seen(&work.bodies, i, side, [y - 0.3, y]) {
            all.push([side.place(f[0], 0.0).0, side.place(f[1], 0.0).0]);
        }
    }
    work.parapets
        .entry((y * 1000.0).round() as i64)
        .or_insert_with(|| (Vec::new(), r.clone()))
        .0
        .extend(all);
    Ok(())
}

fn coping(r: &Roof) -> Value {
    let (o, t, w) = (0.035, 0.055, r.wall);
    let s = [
        [-0.004, 0.0],
        [o, 0.0],
        [o, t * 0.8],
        [o - 0.012, t],
        [-w - o + 0.012, t * 0.86],
        [-w - o, t * 0.7],
        [-w - o, 0.0],
        [-w + 0.004, 0.0],
    ];
    s.iter().map(|q| json!([num(q[0]), num(q[1])])).collect()
}

/// The parapets of all flat roofs: their inner sides and what lies on them.
pub(crate) fn parapets(work: &mut Work<'_>) {
    for (y, (all, r)) in std::mem::take(&mut work.parapets) {
        let y = y as f64 / 1000.0;
        for w in ways(all) {
            let at =
                |h: f64| -> Vec<Value> { w.p.iter().map(|p| three([p[0], y + h, p[1]])).collect() };
            if r.parapet > 0.02 {
                let inner = r.edge.clone();
                work.out
                    .parts
                    .push(json!({"t": "mold", "p": at(0.0), "closed": w.closed, "m": inner,
                    "s": [[num(-r.wall), num(r.parapet + 0.002)], [num(-r.wall), 0.0]]}));
            }
            work.out.parts.push(json!({"t": "mold", "p": at(r.parapet), "s": coping(&r), "closed": w.closed, "caps": !w.closed, "m": r.coping}));
        }
    }
}

/// A dormer or a window in a slope, worked out.
struct Dormer {
    slope: usize,
    /// Its foot on the slope, `(u, v)`, and in space.
    at: P2,
    spot: Spot,
    name: String,
    holes: Vec<Hole>,
    made: crate::module::Made,
}

impl Dormer {
    fn put(self, work: &mut Work<'_>) -> Result<(), String> {
        work.out.module(&self.name, &self.made, self.spot)
    }
}

fn dormers(work: &Work<'_>, body: &Body, c: &Crowns) -> Result<Vec<Dormer>, String> {
    let mut out = Vec::new();
    for (di, d) in c.roof.dormers.iter().enumerate() {
        let Some(si) = body.sides.iter().position(|s| s.name == d.side) else {
            return Err(format!("there is no side {:?} for a dormer", d.side));
        };
        let side = &body.sides[si];
        // The lowest slope over that side that is high enough.
        let Some((k, s)) = c.slopes.iter().enumerate().find(|(_, s)| s.side == si) else {
            return Err(format!("the roof has no slope over {}", d.side));
        };
        let bays = plan::bays(side.len, work.bay_of(body), None);
        let mut places: Vec<f64> = d.at.clone();
        if !d.bay.is_empty() {
            for (i, b) in bays.iter().enumerate() {
                let place =
                    Place { block: "", side: "x", floor: 0, floors: 1, bay: i, bays: bays.len() };
                if place.fits(&format!("x.0.{}", d.bay), 3).is_some() {
                    places.push((b[0] + b[1]) / 2.0);
                }
            }
        }
        places.extend((0..d.n).map(|i| side.len * (i as f64 + 0.5) / d.n as f64));
        let (sn, cs) = s.pitch.to_radians().sin_cos();
        for (i, u) in places.iter().enumerate() {
            let v = d.up / sn;
            let mut given = work.b.vars.clone();
            for (key, x) in [
                ("w", bays.first().map_or(2.0, |b| b[1] - b[0])),
                ("pitch", s.pitch),
                ("up", d.up),
                ("room", (s.to - v) * sn),
                ("deep", (s.to - v) * cs),
                ("seed", work.b.seed + i as f64 * 17.0),
            ] {
                given.insert(key.into(), num(x));
            }
            let kit = module(work, &d.kit, 0)?;
            let mut made = work.kits.make(&kit, &given)?;
            if made.with.get("lies").and_then(Value::as_f64).unwrap_or(0.0) != 0.0 {
                let rot = three([s.pitch - 90.0, 0.0, 0.0]);
                for list in [&mut made.parts, &mut made.inside] {
                    let parts = std::mem::take(list);
                    if !parts.is_empty() {
                        *list = vec![json!({"t": "group", "rot": rot, "parts": parts})];
                    }
                }
            }
            let p = s.at(*u, v);
            out.push(Dormer {
                slope: k,
                at: [*u, v],
                spot: Spot { at: p, yaw: s.yaw },
                name: format!("{}_dormer_{di}_{i}", body.n),
                holes: made.holes.clone(),
                made,
            });
        }
    }
    Ok(out)
}

/// How high the outer face of a block's roof is over a place of its plan.
fn over(body: &Body, c: &Crowns, p: P2) -> f64 {
    if c.slopes.is_empty() {
        return body.top();
    }
    // Under all of its slopes.
    let mut by_side: BTreeMap<usize, f64> = BTreeMap::new();
    for s in &c.slopes {
        let o = s.out();
        let inward = -((p[0] - s.a[0]) * o[0] + (p[1] - s.a[1]) * o[1]);
        let y = s.y + inward * s.pitch.to_radians().tan();
        let e = by_side.entry(s.side).or_insert(f64::MAX);
        *e = e.min(y);
    }
    by_side.values().fold(f64::MAX, |a, b| a.min(*b))
}

/// Chimneys, tanks, lights: whatever stands on a roof.
fn things(work: &mut Work<'_>, body: &Body, c: &Crowns) -> Result<(), String> {
    let peak = c.slopes.iter().map(|s| s.at(0.0, s.to)[1]).fold(body.top(), f64::max);
    let here = work.b.blocks.iter().position(|b| b.n == body.n);
    // Things written in the block's own roof are its own.
    let own = here.is_none_or(|k| {
        k == 0 || work.b.blocks[k].roof.as_ref().is_some_and(|r| r.get("things").is_some())
    });
    let stands = |t: &Thing| {
        if t.on.is_empty() { own } else { t.on.iter().any(|n| n == "*" || *n == body.n) }
    };
    for (i, t) in c.roof.things.iter().enumerate().filter(|(_, t)| stands(t)) {
        let p = body.world(t.at);
        let y = over(body, c, p);
        let kit = module(work, &t.kit, 0)?;
        let mut given = work.b.vars.clone();
        for (key, v) in [
            ("peak", peak - y),
            ("pitch", if c.slopes.is_empty() { 0.0 } else { c.roof.pitch }),
            ("top", y),
            ("seed", work.b.seed + i as f64 * 31.0),
        ] {
            given.insert(key.into(), num(v));
        }
        let made = work.kits.make(&kit, &given)?;
        let spot = Spot { at: [p[0], y, p[1]], yaw: body.turn + t.turn };
        work.out.module(&format!("{}_roof_{i}", body.n), &made, spot)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Usual, body};
    use crate::spec::{Block, Floors};

    const USUAL: Usual = Usual { storey: 3.0, ground: 3.0, base: 0.0, bay: 2.0, thick: 0.3 };

    fn block(size: P2, at: P2) -> Body {
        let b = Block { size, at, floors: Floors::Many(1.0), ..Block::default() };
        body(&b, &USUAL, 0).unwrap()
    }

    #[test]
    fn a_gable_ends_as_high_as_its_slopes() {
        let r = Roof { kind: "gable".into(), pitch: 45.0, thick: 0.1, ..Roof::default() };
        let b = block([10.0, 6.0], [0.0, 0.0]);
        let c = crown(&b, &r).unwrap();
        assert!(c.along_x);
        let Crown::Line(l) = c.side(1) else { panic!("no gable") };
        assert!((height(&l, 3.0) - 3.0).abs() < 1e-9 && (height(&l, 1.5) - 1.5).abs() < 1e-9);
        assert!(matches!(c.side(0), Crown::Level(h) if h == 0.0));
        assert_eq!(c.slopes.len(), 2);
        // Both slopes meet over the middle.
        for s in &c.slopes {
            let p = s.at(2.0, s.to);
            assert!((p[1] - (6.0 + 0.1 * 2f64.sqrt())).abs() < 1e-9 && p[2].abs() < 1e-9, "{p:?}");
        }
        assert!((over(&b, &c, [1.0, 1.0]) - (5.0 + 0.1 * 2f64.sqrt())).abs() < 1e-9);
    }

    #[test]
    fn a_wing_runs_into_the_main_roof_along_a_valley() {
        let r = Roof { kind: "gable".into(), pitch: 45.0, thick: 0.1, ..Roof::default() };
        let main = crown(&block([12.0, 8.0], [0.0, 0.0]), &r).unwrap();
        // Before its front, ridge from front to back.
        let wing = Roof { ridge: "z".into(), ..r };
        let wing = crown(&block([4.0, 3.0], [0.0, 5.5]), &wing).unwrap();
        let s = wing.slopes.iter().find(|s| s.side == 1).unwrap();
        // The right slope of the wing: its right end is at the main house.
        let v = valley(s, &main.slopes, 0.0, s.to, true).unwrap();
        // At the eaves it ends at the wall, at the ridge half its width in.
        assert!((v[0][0] - 3.0).abs() < 1e-6, "{v:?}");
        assert!((v[v.len() - 1][0] - 5.0).abs() < 1e-6, "{v:?}");
        let s = wing.slopes.iter().find(|s| s.side == 3).unwrap();
        let v = valley(s, &main.slopes, 0.0, s.to, false).unwrap();
        assert!(v[0][0].abs() < 1e-6 && (v[v.len() - 1][0] + 2.0).abs() < 1e-6, "{v:?}");
    }

    #[test]
    fn every_roof_is_known_and_others_are_told() {
        let b = block([9.0, 6.0], [0.0, 0.0]);
        for k in [
            "flat", "gable", "hip", "shed", "mansard", "gambrel", "pyramid", "cone", "dome",
            "barrel", "saw", "none",
        ] {
            let r = Roof { kind: k.into(), pitch: 25.0, knee: 2.0, ..Roof::default() };
            assert!(crown(&b, &r).is_ok(), "{k}");
        }
        let r = Roof { kind: "onion".into(), ..Roof::default() };
        assert!(crown(&b, &r).unwrap_err().contains("mansard"));
    }
}
