//! Facades: which module stands in which cell, the walls with their openings,
//! the mouldings that run round them and what stands on their corners.

use std::collections::BTreeMap;

use bhippi_vehicle::family;
use serde_json::{Map, Value, json};

use crate::module::{Hole, Place, num, row, three};
use crate::plan::{self, Body, Side};
use crate::roof::Crown;
use crate::spec::{Band, P2, Walls};
use crate::work::{Spot, Work};

/// An opening in a wall as the room behind it sees it.
#[derive(Clone, Debug)]
pub(crate) struct Through {
    pub body: usize,
    pub side: usize,
    pub floor: usize,
    /// Its middle, along the side.
    pub x: f64,
    pub hole: Hole,
}

/// The entry of a row or a cell with its module's name looked up.
pub(crate) fn module(work: &Work<'_>, v: &Value, deep: usize) -> Result<Value, String> {
    if deep > 8 {
        return Err(format!("{v}: modules that name each other"));
    }
    match v {
        Value::Null => Ok(Value::Null),
        Value::String(name) => match name.as_str() {
            "" => Ok(Value::Null),
            // A plain wall, unless the style has something for those.
            "blank" if !work.b.cells.contains_key("blank") => Ok(Value::Null),
            name => match work.b.cells.get(name) {
                Some(v) if v.as_object().is_some_and(Map::is_empty) => Ok(Value::Null),
                Some(v) => module(work, v, deep + 1),
                None => Ok(json!({"kit": name})),
            },
        },
        Value::Object(o) => {
            let mut own = o.clone();
            own.remove("times");
            own.remove("span");
            let Some(is) = own.remove("is") else { return Ok(own.into()) };
            let mut base = module(work, &is, deep + 1)?;
            family::merge(&mut base, own.into())?;
            Ok(base)
        }
        _ => Err(format!("{v} is no module")),
    }
}

/// The material of the walls on one floor of one side.
fn stone(walls: &[&Walls], body: &Body, side: &str, floor: usize) -> String {
    for w in walls {
        for (k, m) in &w.sides {
            let (block, name) = k.split_once('.').unwrap_or(("*", k));
            if (block == "*" || block == body.n) && name == side {
                return m.clone();
            }
        }
        let place = Place { block: "", side: "x", floor, floors: body.floors(), bay: 0, bays: 1 };
        let best = (w.m.iter())
            .filter_map(|(k, m)| Some((place.fits(&format!("x.{k}"), 2)?, m)))
            .max_by_key(|a| a.0);
        if let Some((_, m)) = best {
            return m.clone();
        }
    }
    "wall".into()
}

fn one_word(walls: &[&Walls], word: &str) -> Option<String> {
    walls.iter().find_map(|w| w.m.get(word).cloned())
}

/// A number for a cell that no other one has.
fn chance(seed: f64, words: [&str; 2], floor: usize, bay: usize) -> f64 {
    let mut h = 2_166_136_261u32;
    for b in words.iter().flat_map(|w| w.bytes().chain([46])) {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    (seed * 13.0 + f64::from(h % 9973) + floor as f64 * 131.0 + bay as f64 * 17.0).rem_euclid(1e5)
}

fn is_side(w: &str) -> bool {
    ["front", "right", "back", "left", "*"].contains(&w)
        || w.strip_prefix('s').is_some_and(|n| n.parse::<usize>().is_ok())
}

/// A row's address may leave out its floor: `front` is `front.*`.
fn widened(all: &BTreeMap<String, crate::spec::Floors>) -> BTreeMap<String, crate::spec::Floors> {
    (all.iter())
        .map(|(k, v)| {
            let short = k.rsplit('.').next().is_some_and(is_side) && k.split('.').count() < 3;
            let two = k.split('.').count() == 2 && k.split('.').next().is_some_and(is_side);
            (if short && !two { format!("{k}.*") } else { k.clone() }, v.clone())
        })
        .collect()
}

/// All facades of one block.
pub(crate) fn walls(work: &mut Work<'_>, at: usize) -> Result<(), String> {
    let body = work.bodies[at].clone();
    if work.b.blocks[at].open {
        return Ok(());
    }
    let own_walls = work.b.blocks[at].walls.clone();
    let usual = work.b.walls.clone();
    let materials: Vec<&Walls> = own_walls.iter().chain([&usual]).collect();
    let bays_said = widened(&work.b.bays);
    let floors = body.floors();
    for (si, side) in body.sides.iter().enumerate() {
        let crown = work.crowns[at].side(si);
        // Its floors one by one, and the gable above them.
        let mut runs: Vec<Run> = Vec::new();
        for f in 0..=floors {
            let gable = f == floors;
            let (y0, y1) = if gable {
                match &crown {
                    Crown::Line(line) => {
                        let most = line.iter().map(|p| p[1]).fold(0.0, f64::max);
                        (body.top(), body.top() + most)
                    }
                    Crown::Level(_) => continue,
                }
            } else {
                (body.y[f], body.y[f + 1])
            };
            let free = if gable {
                plan::seen(&work.bodies, at, side, [y0, (y0 + y1) / 2.0])
            } else {
                plan::seen(&work.bodies, at, side, [y0, y1])
            };
            let place =
                Place { block: &body.n, side: &side.name, floor: f, floors, bay: 0, bays: 1 };
            let own = place.best(&bays_said, 2);
            let bays = plan::bays(side.len, work.bay[at], own);
            let said = place.best(&work.b.rows, 2).cloned();
            // Walls nobody speaks of get the windows of their style.
            let bare = gable || !work.b.cells.contains_key("window");
            let said = said.unwrap_or_else(|| json!(if bare { "blank*" } else { "window*" }));
            let cells = row(&said, bays.len())?;
            let mut cut: Vec<(f64, f64, Hole)> = Vec::new();
            for (what, first, span) in cells {
                let place = Place { bay: first, bays: bays.len(), ..place };
                let dots = work.b.cells.iter().filter(|(k, _)| k.contains('.'));
                let what = place.best(dots, 3).cloned().unwrap_or(what);
                let what = module(work, &what, 0)?;
                if what.is_null() {
                    continue;
                }
                let x = [bays[first][0], bays[first + span - 1][1]];
                let shown = free.iter().any(|s| s[0] < x[0] + 0.03 && s[1] > x[1] - 0.03);
                if !shown {
                    continue;
                }
                let mid = (x[0] + x[1]) / 2.0;
                let mut given = work.b.vars.clone();
                let high = |x: f64| if gable { gable_room(&crown, x) } else { y1 - y0 };
                for (k, v) in [
                    ("w", x[1] - x[0]),
                    ("free", clear(&body, &side, x)),
                    ("h", high(mid)),
                    // Under a gable's slope its two sides are not as high.
                    ("high_l", high(x[0])),
                    ("high_r", high(x[1])),
                    ("thick", body.thick),
                    ("floor", f as f64),
                    ("floors", floors as f64),
                    ("bay", first as f64),
                    ("bays", bays.len() as f64),
                    ("last", f64::from(u8::from(first + span == bays.len()))),
                    ("top", f64::from(u8::from(f + 1 == floors))),
                    ("base", y0 - body.foot),
                    ("r", side.round.map_or(0.0, |r| r.0)),
                    ("seed", chance(work.b.seed, [&body.n, &side.name], f, first)),
                ] {
                    given.insert(k.into(), num(v));
                }
                let made = work
                    .kits
                    .make(&what, &given)
                    .map_err(|e| format!("{}.{}.{f}.{first}: {e}", body.n, side.name))?;
                for h in &made.holes {
                    cut.push((mid + h.x, y0 + h.y, h.clone()));
                    if !h.blind {
                        let hole = Hole { x: 0.0, ..h.clone() };
                        work.through.push(Through {
                            body: at,
                            side: si,
                            floor: f,
                            x: mid + h.x,
                            hole,
                        });
                    }
                }
                let (p, yaw) = side.place(mid, 0.0);
                let spot = Spot { at: [p[0], y0, p[1]], yaw };
                let name = format!("{}_{}_{f}_{first}", body.n, side.name);
                work.out.module(&name, &made, spot)?;
            }
            // What hangs there besides: air conditioners, pipes, lamps, signs.
            for (k, e) in work.b.extras.iter().enumerate() {
                for (i, x) in bays.iter().enumerate() {
                    let place = Place { bay: i, bays: bays.len(), ..place };
                    let here = |on: &String| {
                        // Side and floor alone are all their bays.
                        let short = on.split('.').count() < 3;
                        let first = on.split('.').next().unwrap_or("");
                        let on =
                            if short && is_side(first) { format!("{on}.*") } else { on.clone() };
                        place.fits(&on, 3).is_some()
                    };
                    if !e.on.iter().any(here) {
                        continue;
                    }
                    let shown = free.iter().any(|s| s[0] < x[0] + 0.03 && s[1] > x[1] - 0.03);
                    let seed =
                        chance(work.b.seed + e.seed + k as f64 * 13.7, [&body.n, &side.name], f, i);
                    if !shown || (seed * 7.31).fract() >= e.share {
                        continue;
                    }
                    let what = module(work, &e.kit, 0)?;
                    let mid = (x[0] + x[1]) / 2.0;
                    let mut given = work.b.vars.clone();
                    for (k, v) in [
                        ("w", x[1] - x[0]),
                        ("h", y1 - y0),
                        ("thick", body.thick),
                        ("floor", f as f64),
                        ("floors", floors as f64),
                        ("bay", i as f64),
                        ("bays", bays.len() as f64),
                        ("base", y0 - body.foot),
                        ("seed", seed),
                    ] {
                        given.insert(k.into(), num(v));
                    }
                    let name = format!("{}_{}_{f}_{i}_x{k}", body.n, side.name);
                    let mut made =
                        work.kits.make(&what, &given).map_err(|e| format!("{name}: {e}"))?;
                    if !made.holes.is_empty() {
                        return Err(format!("{name}: an extra cannot have an opening"));
                    }
                    made.holes.clear();
                    let (p, yaw) = side.place(mid + e.at[0], e.at[2]);
                    work.out.module(&name, &made, Spot { at: [p[0], y0 + e.at[1], p[1]], yaw })?;
                }
            }
            let m = if gable {
                one_word(&materials, "gable")
                    .unwrap_or_else(|| stone(&materials, &body, &side.name, floors - 1))
            } else {
                stone(&materials, &body, &side.name, f)
            };
            let foot = if f == 0 { body.foot } else { y0 };
            for s in free {
                let holes = (cut.iter().filter(|c| c.0 > s[0] && c.0 < s[1])).cloned();
                let same = runs.iter_mut().find(|r| {
                    r.m == m
                        && (r.x[0] - s[0]).abs() + (r.x[1] - s[1]).abs() < 1e-6
                        && (r.y[1] - foot).abs() < 1e-6
                        && !r.gable
                });
                match same {
                    Some(r) => {
                        r.y[1] = y1;
                        r.holes.extend(holes);
                        r.gable = gable;
                    }
                    None => runs.push(Run {
                        m: m.clone(),
                        x: s,
                        y: [foot, y1],
                        holes: holes.collect(),
                        gable,
                    }),
                }
            }
        }
        for r in runs {
            work.wall(&body, side, &crown, &r)?;
        }
    }
    Ok(())
}

/// How much room there is under a gable's line at a place along it.
fn gable_room(crown: &Crown, x: f64) -> f64 {
    match crown {
        Crown::Line(line) => crate::roof::height(line, x),
        Crown::Level(h) => *h,
    }
}

/// A piece of a side that is one sheet: some floors of one material.
struct Run {
    m: String,
    x: P2,
    y: P2,
    /// Middle, foot, and what it is.
    holes: Vec<(f64, f64, Hole)>,
    gable: bool,
}

impl Work<'_> {
    fn wall(&mut self, body: &Body, side: &Side, crown: &Crown, r: &Run) -> Result<(), String> {
        let w = r.x[1] - r.x[0];
        let mut h = r.y[1] - r.y[0];
        let mut top: Vec<Value> = Vec::new();
        let last = (r.y[1] - body.top()).abs() < 1e-6;
        match crown {
            Crown::Level(more) if last => h += more,
            Crown::Line(line) if r.gable => {
                let below = body.top() - r.y[0];
                let mut xs: Vec<f64> = vec![r.x[0], r.x[1]];
                xs.extend(
                    line.iter().map(|p| p[0]).filter(|x| *x > r.x[0] + 1e-4 && *x < r.x[1] - 1e-4),
                );
                xs.sort_by(f64::total_cmp);
                h = below;
                for x in xs {
                    let y = below + crate::roof::height(line, x);
                    h = h.max(y);
                    top.push(json!([num(x - r.x[0]), num(y)]));
                }
            }
            _ => {}
        }
        let holes: Vec<Value> = (r.holes.iter())
            .map(|(x, y, o)| {
                json!({"x": num(x - r.x[0]), "y": num(y - r.y[0]), "w": num(o.w), "h": num(o.h),
                    "arch": num(o.arch), "point": o.point, "round": o.round,
                    "m": if o.reveal.is_empty() { r.m.as_str() } else { o.reveal.as_str() },
                    "deep": num(if o.deep > 0.0 { o.deep } else if o.blind { 0.1 } else { body.thick })})
            })
            .collect();
        let mut wall = json!({"t": "wall", "w": num(w), "h": num(h), "holes": holes, "m": r.m,
            "uv": [num(side.far + r.x[0]), num(r.y[0])]});
        if !top.is_empty() {
            wall["top"] = top.into();
        }
        if let Some((radius, mid)) = side.round {
            // Its middle looks to the front; it begins at the back.
            wall["at"] = three([mid[0] - w / 2.0, r.y[0], mid[1] + radius]);
            wall["bend"] = num(radius);
        } else {
            let (p, yaw) = side.place(r.x[0], 0.0);
            wall["at"] = three([p[0], r.y[0], p[1]]);
            wall["rot"] = three([0.0, yaw, 0.0]);
        }
        self.out.parts.push(wall);
        // A niche has a back.
        for (x, y, o) in r.holes.iter().filter(|h| h.2.blind) {
            let deep = if o.deep > 0.0 { o.deep } else { 0.1 };
            let (p, yaw) = side.place(*x, -deep);
            self.out.parts.push(json!({"t": "wall", "w": num(o.w + 0.04), "h": num(o.h + o.arch + 0.04),
                "at": three([p[0] - (o.w / 2.0 + 0.02) * yaw.to_radians().cos(), *y - 0.02, p[1] + (o.w / 2.0 + 0.02) * yaw.to_radians().sin()]),
                "rot": three([0.0, yaw, 0.0]), "m": if o.reveal.is_empty() { r.m.as_str() } else { o.reveal.as_str() },
                "uv": [num(side.far + x), num(*y)]}));
        }
        Ok(())
    }
}

/// Stretches joined end to end: the way round the building at one height.
pub(crate) struct Way {
    pub p: Vec<P2>,
    pub closed: bool,
}

/// Joins what begins where another ends. Each comes with its length left out
/// of the ends of its side, so that corners meet.
pub(crate) fn ways(mut all: Vec<[P2; 2]>) -> Vec<Way> {
    let near = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.012;
    let mut out = Vec::new();
    while let Some(first) = all.pop() {
        let mut p = vec![first[0], first[1]];
        let mut closed = false;
        loop {
            let end = p[p.len() - 1];
            if near(end, p[0]) && p.len() > 2 {
                p.pop();
                closed = true;
                break;
            }
            if let Some(i) = all.iter().position(|s| near(s[0], end)) {
                p.push(all.remove(i)[1]);
            } else if let Some(i) = all.iter().position(|s| near(s[1], p[0])) {
                p.insert(0, all.remove(i)[0]);
            } else {
                break;
            }
        }
        // Points on a straight line are none.
        let n = p.len();
        let straight = |i: usize| {
            if !closed && (i == 0 || i == n - 1) {
                return false;
            }
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let l = u[0].hypot(u[1]) * v[0].hypot(v[1]);
            (u[0] * v[1] - u[1] * v[0]).abs() < 1e-6 * l.max(1e-9)
                && u[0] * v[0] + u[1] * v[1] > 0.0
        };
        let p = (0..n).filter(|i| !straight(*i)).map(|i| p[i]).collect();
        out.push(Way { p, closed });
    }
    out
}

/// All the mouldings.
pub(crate) fn bands(work: &mut Work<'_>) -> Result<(), String> {
    let bands: Vec<(String, Band)> =
        work.b.bands.iter().filter_map(|(n, b)| Some((n.clone(), b.clone()?))).collect();
    for (name, band) in bands {
        band_of(work, &band).map_err(|e| format!("band {name}: {e}"))?;
    }
    Ok(())
}

/// The heights a band runs at on one block.
fn heights(body: &Body, parapet: f64, on: &str) -> Result<Vec<f64>, String> {
    let n = body.floors();
    Ok(match on {
        "foot" => vec![body.foot],
        "base" => vec![body.y[0]],
        "floor" => body.y[1..n].to_vec(),
        "eaves" => vec![body.top()],
        "top" => vec![body.top() + parapet],
        _ => match on.strip_prefix("floor").and_then(|k| k.parse::<usize>().ok()) {
            Some(k) => body.y.get(k).copied().into_iter().collect(),
            None => {
                return Err(format!(
                    "it cannot run on {on}: there are foot, base, floor, floor2, eaves, top, gable"
                ));
            }
        },
    })
}

fn band_of(work: &mut Work<'_>, band: &Band) -> Result<(), String> {
    if band.on == "gable" {
        return gable_band(work, band);
    }
    let (lo, hi) =
        (band.p.iter()).fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    let (lo, hi) = if band.p.is_empty() { (0.0, 0.1) } else { (lo, hi) };
    // Height by height, so that blocks as high as each other share one way.
    let mut levels: BTreeMap<i64, Vec<[P2; 2]>> = BTreeMap::new();
    let mut round: Vec<(f64, f64, P2)> = Vec::new();
    for (i, body) in work.bodies.iter().enumerate() {
        if !(band.blocks.is_empty() || band.blocks.contains(&body.n)) || work.b.blocks[i].open {
            continue;
        }
        let parapet = match work.crowns[i].side(0) {
            Crown::Level(h) => h,
            Crown::Line(_) => 0.0,
        };
        for y in heights(body, parapet, &band.on)? {
            let y = y + band.y;
            for (si, side) in body.sides.iter().enumerate() {
                if !(band.sides.is_empty() || band.sides.contains(&side.name)) {
                    continue;
                }
                if let Some((r, mid)) = side.round {
                    round.push((y, r, mid));
                    continue;
                }
                // What stands before it, up to its own top.
                let to = (y + hi).min(body.top());
                let from = (y + lo).min(to - 0.15);
                let mut free = plan::seen(&work.bodies, i, side, [from, to]);
                if band.gap >= 0.0 {
                    for t in work.through.iter().filter(|t| t.body == i && t.side == si) {
                        let foot = body.y.get(t.floor).copied().unwrap_or(body.top()) + t.hole.y;
                        let head = foot + t.hole.h + t.hole.arch;
                        if head < y + lo + 0.01 || foot > y + hi - 0.01 {
                            continue;
                        }
                        let half = t.hole.w / 2.0 + band.gap;
                        free = without(free, [t.x - half, t.x + half]);
                    }
                }
                let list = levels.entry((y * 1000.0).round() as i64).or_default();
                list.extend(
                    free.iter().map(|f| [side.place(f[0], 0.0).0, side.place(f[1], 0.0).0]),
                );
            }
        }
    }
    for (y, all) in levels {
        let y = y as f64 / 1000.0;
        if band.p.len() > 1 {
            for w in ways(all.clone()) {
                let p: Vec<Value> = w.p.iter().map(|p| three([p[0], y, p[1]])).collect();
                work.out
                    .parts
                    .push(json!({"t": "mold", "p": p, "s": points(&band.p), "closed": w.closed,
                    "caps": !w.closed, "m": band.m, "uv": [0, num(y)]}));
            }
        }
        if band.kit.is_some() {
            for [a, b] in all {
                along(work, band, a, b, y)?;
            }
        }
    }
    for (y, r, mid) in round {
        if band.p.len() > 1 {
            let n = ((r * 8.0).ceil() as usize * 4).clamp(24, 96);
            let p: Vec<Value> = (0..n)
                .map(|k| {
                    // As the walls run: from left to right as seen from outside.
                    let t = k as f64 / n as f64 * std::f64::consts::TAU;
                    three([mid[0] - r * t.sin(), y, mid[1] - r * t.cos()])
                })
                .collect();
            work.out.parts.push(
                json!({"t": "mold", "p": p, "s": points(&band.p), "closed": true, "m": band.m}),
            );
        }
        if let Some(kit) = &band.kit {
            let n = (std::f64::consts::TAU * r / band.step.max(0.05)).round().max(3.0);
            let made = band_kit(work, kit, std::f64::consts::TAU * r / n)?;
            for k in 0..n as usize {
                let t = k as f64 / n * std::f64::consts::TAU;
                let at = [mid[0] + r * t.sin(), y, mid[1] + r * t.cos()];
                work.out.module("", &made, Spot { at, yaw: t.to_degrees() })?;
            }
        }
    }
    Ok(())
}

fn points(p: &[P2]) -> Value {
    p.iter().map(|p| json!([num(p[0]), num(p[1])])).collect()
}

/// Takes a stretch out of others.
pub(crate) fn without(free: Vec<P2>, cut: P2) -> Vec<P2> {
    (free.into_iter())
        .flat_map(|f| [[f[0], f[1].min(cut[0])], [f[0].max(cut[1]), f[1]]])
        .filter(|f| f[1] - f[0] > 0.02)
        .collect()
}

fn band_kit(work: &Work<'_>, kit: &Value, w: f64) -> Result<crate::module::Made, String> {
    let mut given = work.b.vars.clone();
    given.insert("w".into(), num(w));
    given.insert("seed".into(), num(work.b.seed));
    let kit = module(work, kit, 0)?;
    work.kits.make(&kit, &given)
}

/// A band's module, repeated from one place to another.
fn along(work: &mut Work<'_>, band: &Band, a: P2, b: P2, y: f64) -> Result<(), String> {
    let Some(kit) = &band.kit else { return Ok(()) };
    let long = (b[0] - a[0]).hypot(b[1] - a[1]);
    let room = long - 2.0 * band.ends;
    if room < band.step * 0.5 {
        return Ok(());
    }
    let n = (room / band.step.max(0.02)).round().max(1.0);
    let step = room / n;
    let made = band_kit(work, kit, step)?;
    let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
    let yaw = (-way[1]).atan2(way[0]).to_degrees();
    for k in 0..n as usize {
        let t = band.ends + (k as f64 + 0.5) * step;
        let at = [a[0] + way[0] * t, y, a[1] + way[1] * t];
        work.out.module("", &made, Spot { at, yaw })?;
    }
    Ok(())
}

/// Up the slopes of every gable.
fn gable_band(work: &mut Work<'_>, band: &Band) -> Result<(), String> {
    for i in 0..work.bodies.len() {
        let body = work.bodies[i].clone();
        if !(band.blocks.is_empty() || band.blocks.contains(&body.n)) || work.b.blocks[i].open {
            continue;
        }
        for (si, side) in body.sides.iter().enumerate() {
            let Crown::Line(line) = work.crowns[i].side(si) else { continue };
            let named = band.sides.is_empty() || band.sides.contains(&side.name);
            let most = line.iter().map(|p| p[1]).fold(0.0, f64::max);
            let free = plan::seen(&work.bodies, i, side, [body.top(), body.top() + most / 2.0]);
            if !named || free.len() != 1 || free[0][1] - free[0][0] < side.len - 0.05 {
                continue;
            }
            let p: Vec<Value> = (line.iter())
                .map(|q| {
                    let (p, _) = side.place(q[0], 0.0);
                    three([p[0], body.top() + q[1] + band.y, p[1]])
                })
                .collect();
            let (s, c) = side.yaw.to_radians().sin_cos();
            if band.p.len() > 1 {
                work.out.parts.push(
                    json!({"t": "mold", "p": p, "s": points(&band.p), "face": three([s, 0.0, c]),
                    "caps": true, "m": band.m}),
                );
            }
        }
    }
    Ok(())
}

/// How wide an opening in the middle of a cell may be: it keeps clear of the
/// next cells and of the wall that comes in at the corner.
fn clear(body: &Body, side: &Side, x: [f64; 2]) -> f64 {
    let corner = if side.round.is_some() { 0.2 } else { body.thick + 0.16 };
    let (lo, hi) = ((x[0] + 0.12).max(corner), (x[1] - 0.12).min(side.len - corner));
    let mid = (x[0] + x[1]) / 2.0;
    (2.0 * (mid - lo).min(hi - mid)).max(0.3)
}

/// What stands on the outer corners.
pub(crate) fn corners(work: &mut Work<'_>) -> Result<(), String> {
    let Some(corner) = work.b.corners.clone() else { return Ok(()) };
    let kit = if corner.with.is_object() {
        json!({"kit": corner.kit, "with": corner.with})
    } else {
        corner.kit.clone()
    };
    let kit = module(work, &kit, 0)?;
    if kit.is_null() {
        return Ok(());
    }
    for i in 0..work.bodies.len() {
        let body = work.bodies[i].clone();
        if !(corner.blocks.is_empty() || corner.blocks.contains(&body.n)) || work.b.blocks[i].open {
            continue;
        }
        let n = body.sides.len();
        if body.sides[0].round.is_some() {
            continue;
        }
        for f in 0..body.floors() {
            let floors = if corner.floors.is_empty() { "*" } else { &corner.floors };
            let place =
                Place { block: "", side: "x", floor: f, floors: body.floors(), bay: 0, bays: 1 };
            if place.fits(&format!("x.{floors}"), 2).is_none() {
                continue;
            }
            let (y0, y1) = (if f == 0 { body.foot } else { body.y[f] }, body.y[f + 1]);
            for k in 0..n {
                // The side that begins here, and the one that ends here.
                let (side, before) = (&body.sides[k], &body.sides[(k + n - 1) % n]);
                let (a, b) = (before.way, side.way);
                // Hollow corners have none.
                if a[0] * b[1] - a[1] * b[0] > -0.05 {
                    continue;
                }
                let y = [body.y[f], y1];
                let here = plan::seen(&work.bodies, i, side, y).iter().any(|s| s[0] < 0.02);
                let there = (plan::seen(&work.bodies, i, before, y).iter())
                    .any(|s| s[1] > before.len - 0.02);
                if !here || !there {
                    continue;
                }
                let mut given = work.b.vars.clone();
                let turn = (a[0] * b[1] - a[1] * b[0]).abs().atan2(a[0] * b[0] + a[1] * b[1]);
                for (key, v) in [
                    ("h", y1 - y0),
                    ("floor", f as f64),
                    ("floors", body.floors() as f64),
                    ("top", f64::from(u8::from(f + 1 == body.floors()))),
                    ("base", y0 - body.foot),
                    ("angle", turn.to_degrees()),
                    ("seed", chance(work.b.seed, [&body.n, "corner"], f, k)),
                ] {
                    given.insert(key.into(), num(v));
                }
                let made = work.kits.make(&kit, &given)?;
                let (p, yaw) = side.place(0.0, 0.0);
                let name = format!("{}_corner_{f}_{k}", body.n);
                work.out.module(&name, &made, Spot { at: [p[0], y0, p[1]], yaw })?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretches_join_to_the_way_round_a_corner_house() {
        // An L: six stretches in any order, one of them in two pieces.
        let p = [[0.0, 0.0], [6.0, 0.0], [6.0, -3.0], [3.0, -3.0], [3.0, -6.0], [0.0, -6.0]];
        let mut all: Vec<[P2; 2]> = (0..6).map(|i| [p[i], p[(i + 1) % 6]]).collect();
        let cut = all.remove(0);
        all.push([[2.0, 0.0], cut[1]]);
        all.push([cut[0], [2.0, 0.0]]);
        let w = ways(all);
        assert_eq!((w.len(), w[0].closed, w[0].p.len()), (1, true, 6));
        // With a gap it is open.
        let all: Vec<[P2; 2]> = (0..5).map(|i| [p[i], p[i + 1]]).collect();
        let w = ways(all);
        assert_eq!((w.len(), w[0].closed, w[0].p.len()), (1, false, 6));
        assert_eq!(without(vec![[0.0, 6.0]], [2.0, 3.0]), vec![[0.0, 2.0], [3.0, 6.0]]);
    }
}
