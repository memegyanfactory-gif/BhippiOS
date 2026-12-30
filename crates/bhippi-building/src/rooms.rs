//! What is behind the facades: rooms with floors, walls, ceilings, skirting
//! boards, doors and stairs, floor by floor, and the attic under a roof. A
//! room's furniture is a module like any other.

use bhippi_vehicle::family;
use serde_json::{Map, Value, json};

use crate::front::{module, ways};
use crate::module::{Hole, Place, num, three};
use crate::plan::{Body, Usual};
use crate::roof::{Crown, height};
use crate::spec::{Finish, P2, Room};
use crate::work::{Spot, Work};

/// Half the thickness of a wall between two rooms.
const HALF: f64 = 0.05;

/// One wall of a room as one sees it from inside, from left to right.
#[derive(Clone, Debug)]
struct Face {
    a: P2,
    way: P2,
    len: f64,
    yaw: f64,
    /// The side of the block it lines; none: another room is behind it.
    outer: Option<usize>,
    /// Of a round room: its radius and its middle.
    round: Option<(f64, P2)>,
}

/// A room with its place in the world.
struct Chamber {
    body: usize,
    floor: usize,
    y: f64,
    h: f64,
    /// Its corners as seen from above: left front, right front, right back,
    /// left back; or all of a room with other corners.
    corners: Vec<P2>,
    faces: Vec<Face>,
    r: Room,
    look: Looks,
    /// Width and depth.
    size: P2,
    mid: P2,
    turn: f64,
}

#[derive(Clone, Debug)]
struct Looks {
    floor: String,
    wall: String,
    ceiling: String,
    trim: String,
    skirting: f64,
    cornice: f64,
    dado: Option<(f64, String)>,
}

/// A way through a wall between two rooms, or up through a ceiling.
struct Gate {
    y: f64,
    at: P2,
    w: f64,
    h: f64,
    kit: Option<Value>,
    done: bool,
}

struct Well {
    /// The floor it goes up from, and the block.
    body: usize,
    floor: usize,
    lo: P2,
    hi: P2,
}

fn looks(work: &Work<'_>, r: &Room) -> Looks {
    let all = &work.b.rooms.looks;
    let given: Vec<&Finish> = r.look.iter().chain(all.get(&r.kind)).chain(all.get("*")).collect();
    let word = |f: fn(&Finish) -> &Option<String>, usual: &str| {
        given.iter().find_map(|g| f(g).clone()).unwrap_or_else(|| usual.to_string())
    };
    let wet = ["bath", "kitchen", "toilet", "wet"].contains(&r.kind.as_str());
    Looks {
        floor: word(|f| &f.floor, if wet { "floor_wet" } else { "floor" }),
        wall: word(|f| &f.wall, "inner"),
        ceiling: word(|f| &f.ceiling, "ceiling"),
        trim: word(|f| &f.trim, "skirting"),
        skirting: given.iter().find_map(|g| g.skirting).unwrap_or(0.12),
        cornice: given.iter().find_map(|g| g.cornice).unwrap_or(0.0),
        dado: given.iter().find_map(|g| g.dado.clone()),
    }
}

/// Whether an entry is about this floor.
fn on(r: &Room, floor: usize, floors: usize) -> bool {
    let words: Vec<String> = match &r.floor {
        None => vec!["*".into()],
        Some(Value::Array(a)) => a.iter().map(word).collect(),
        Some(v) => vec![word(v)],
    };
    let place = Place { block: "", side: "x", floor, floors, bay: 0, bays: 1 };
    words.iter().any(|w| place.fits(&format!("x.{w}"), 2).is_some())
}

fn word(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => format!("{}", n.as_f64().unwrap_or(0.0) as i64),
        other => other.to_string(),
    }
}

/// The plan's entries for one floor with their numbers worked out.
fn entries(work: &Work<'_>, i: usize, floor: usize, size: [f64; 3]) -> Result<Vec<Room>, String> {
    let body = &work.bodies[i];
    let mut given = work.b.vars.clone();
    given.extend(work.b.rooms.vars.clone());
    for (k, v) in [
        ("W", size[0]),
        ("D", size[1]),
        ("H", size[2]),
        ("floor", floor as f64),
        ("floors", body.floors() as f64),
    ] {
        given.insert(k.into(), num(v));
    }
    family::settle(&mut given)?;
    let mut out = Vec::new();
    let mut all = Vec::new();
    for e in &work.b.rooms.plan {
        spread(work, e, &given, &mut all, 0)?;
    }
    for (mut e, given) in all {
        // What a kit gets is worked out when it is made.
        let kit = e.as_object_mut().and_then(|o| o.remove("kit"));
        let block = e.get("block").and_then(Value::as_str).unwrap_or("");
        if !(block == "*" || block == body.n || block.is_empty() && i == 0) {
            continue;
        }
        if e.get("if").is_some_and(Value::is_object) {
            return Err(format!("`if` takes a formula, not {}", e["if"]));
        }
        let is = e.as_object_mut().and_then(|o| o.remove("if")).filter(|v| !v.is_null());
        let known: Room = serde_json::from_value(numbers(&e, &given, false)?)
            .map_err(|e| format!("a room of the plan: {e}"))?;
        let attic = known.floor.as_ref().is_some_and(|f| f == "attic");
        if attic != (floor == body.floors()) || !attic && !on(&known, floor, body.floors()) {
            continue;
        }
        if let Some(mut is) = is {
            family::fill(&mut is, &given)?;
            if is.as_f64() == Some(0.0) {
                continue;
            }
        }
        let mut r: Room =
            serde_json::from_value(numbers(&e, &given, true)?).map_err(|e| e.to_string())?;
        r.kit = kit.map(|k| kit_of(k, &given));
        out.push(r);
    }
    Ok(out)
}

/// The values a plan hands to a room's kit are worked out here; what they
/// need of the room itself (`w`, `d`, `h`) when the kit is made.
fn kit_of(mut kit: Value, given: &Map<String, Value>) -> Value {
    // Which kit it is may be a value of the plan: `"$stairs"`.
    let mut name = if kit.is_object() { kit["kit"].take() } else { kit.take() };
    if family::fill(&mut name, given).is_ok() && name.is_object() && kit.is_null() {
        return name;
    }
    if kit.is_object() {
        kit["kit"] = name;
    } else {
        kit = name;
    }
    if let Some(with) = kit.get_mut("with").and_then(Value::as_object_mut) {
        for v in with.values_mut() {
            let mut own = v.clone();
            if family::fill(&mut own, given).is_ok() {
                *v = own;
            }
        }
    }
    kit
}

/// An entry may stand for many: `{"repeat": 4, "as": "i", "rooms": [..]}`,
/// `{"with": {..}, "rooms": [..]}`, and `{"plan": "corridor", "with": {..}}`
/// for the rooms of the kit `plan_corridor`.
fn spread(
    work: &Work<'_>,
    e: &Value,
    given: &Map<String, Value>,
    out: &mut Vec<(Value, Map<String, Value>)>,
    deep: usize,
) -> Result<(), String> {
    if deep > 8 {
        return Err("plans in plans without end".into());
    }
    // What stands for many rooms may say for all of them which block it means.
    let within = |r: &Value| -> Value {
        let mut r = r.clone();
        if let (Some(block), Some(o)) = (e.get("block"), r.as_object_mut()) {
            o.entry("block").or_insert_with(|| block.clone());
        }
        r
    };
    let own = |with: Option<&Value>| -> Result<Map<String, Value>, String> {
        let mut all = given.clone();
        if let Some(with) = with.and_then(Value::as_object) {
            all.extend(with.clone());
            family::settle(&mut all)?;
        }
        Ok(all)
    };
    if let Some(name) = e.get("plan").and_then(Value::as_str) {
        let kit = work.kits.read(&format!("plan_{name}"))?;
        // What the building says wins over what the plan says of itself.
        let mut with = kit.get("with").and_then(Value::as_object).cloned().unwrap_or_default();
        with.extend(e.get("with").and_then(Value::as_object).cloned().unwrap_or_default());
        let all = own(Some(&Value::Object(with))).map_err(|e| format!("plan {name}: {e}"))?;
        for r in kit["rooms"].as_array().into_iter().flatten() {
            spread(work, &within(r), &all, out, deep + 1)?;
        }
        return Ok(());
    }
    let Some(rooms) = e.get("rooms").and_then(Value::as_array) else {
        out.push((e.clone(), given.clone()));
        return Ok(());
    };
    let given = own(e.get("with"))?;
    if let Some(is) = e.get("if") {
        let mut is = is.clone();
        family::fill(&mut is, &given)?;
        if is.as_f64() == Some(0.0) {
            return Ok(());
        }
    }
    let mut n = e.get("repeat").cloned().unwrap_or(json!(1));
    family::fill(&mut n, &given)?;
    let n = n.as_f64().unwrap_or(0.0).round().clamp(0.0, 200.0) as usize;
    for i in 0..n {
        let mut one = given.clone();
        if let Some(name) = e.get("as").and_then(Value::as_str) {
            one.insert(name.into(), json!(i));
        }
        for r in rooms {
            spread(work, &within(r), &one, out, deep + 1)?;
        }
    }
    Ok(())
}

/// Its formulas as numbers; before it is known whether the entry is about this
/// floor they only have to be numbers of some sort.
fn numbers(e: &Value, given: &Map<String, Value>, true_ones: bool) -> Result<Value, String> {
    let mut e = e.clone();
    if true_ones {
        family::fill(&mut e, given)?;
        return Ok(e);
    }
    fn some(v: &mut Value) {
        match v {
            Value::String(s) if s.starts_with('=') => *v = json!(1.0),
            Value::Array(a) => a.iter_mut().for_each(some),
            Value::Object(o) => o.values_mut().for_each(some),
            _ => {}
        }
    }
    some(&mut e);
    Ok(e)
}

pub(crate) fn rooms(work: &mut Work<'_>, usual: &Usual) -> Result<(), String> {
    if work.b.rooms.kind == "none" {
        return Ok(());
    }
    let slab = work.b.rooms.slab.unwrap_or(0.30).clamp(0.05, usual.storey * 0.4);
    let mut all: Vec<Chamber> = Vec::new();
    let mut gates: Vec<Gate> = Vec::new();
    let mut wells: Vec<Well> = Vec::new();
    for i in 0..work.bodies.len() {
        let body = work.bodies[i].clone();
        if work.b.blocks[i].open {
            continue;
        }
        let [w, d] = [body.size[0] - 2.0 * body.thick, body.size[1] - 2.0 * body.thick];
        for f in 0..body.floors() {
            let (y, h) = (body.y[f], body.y[f + 1] - body.y[f] - slab);
            let mut own =
                entries(work, i, f, [w, d, h]).map_err(|e| format!("rooms of {}: {e}", body.n))?;
            if body.shape == "rect" {
                walls_find_room(work, i, f, [w, d], &mut own, &wells);
            }
            if !own.iter().any(|r| r.door.is_none() && !r.stairs) {
                own.push(Room { size: [w, d], kind: work.b.rooms.kind.clone(), ..Room::default() });
            }
            for r in own {
                if let Some(at) = r.door {
                    let (w, h) = (
                        if r.size[0] > 0.0 { r.size[0] } else { 0.86 },
                        if r.size[1] > 0.0 { r.size[1] } else { 2.05 },
                    );
                    // `none`: an opening without a door.
                    let kit = r.kit.clone().or_else(|| work.b.rooms.door.clone());
                    let kit = kit.filter(|k| *k != json!("none"));
                    // Two plans may ask for the same door.
                    let at = from_corner(&body, at);
                    let near = |g: &Gate| {
                        (g.y - y).abs() < 0.1 && (g.at[0] - at[0]).hypot(g.at[1] - at[1]) < 0.6
                    };
                    if !gates.iter().any(near) {
                        gates.push(Gate { y, at, w, h, kit, done: false });
                    }
                } else if r.stairs {
                    stairs(work, &body, f, &r, h + slab, slab)?;
                    let (lo, hi) = (r.at, [r.at[0] + r.size[0], r.at[1] + r.size[1]]);
                    wells.push(Well { body: i, floor: f, lo, hi });
                } else {
                    all.push(chamber(work, &body, i, f, r, y, h)?);
                }
            }
        }
        attic(work, i, &body)?;
    }
    for c in &all {
        lined(work, c, &mut gates, &wells, slab)?;
    }
    if let Some(g) = gates.iter().find(|g| !g.done) {
        return Err(format!(
            "a door at {:.2}, {:.2} is on no wall between rooms",
            g.at[0], g.at[1]
        ));
    }
    // Where one walks: doors between rooms, and those in the walls outside.
    let mut ways: Vec<(f64, P2)> = gates.iter().map(|g| (g.y, g.at)).collect();
    for t in work.through.iter().filter(|t| t.hole.door) {
        let body = &work.bodies[t.body];
        if t.floor < body.floors() {
            ways.push((body.y[t.floor], body.sides[t.side].place(t.x, -body.thick).0));
        }
    }
    for c in all {
        furnished(work, &c, &ways, &wells)?;
    }
    Ok(())
}

/// A place counted from the inner left front corner of a block.
/// Inner walls that would end in a window or a door of the outer wall move to
/// the nearest free place, and doors go with them. What finds none stays, and
/// is told of when the room is made.
fn walls_find_room(
    work: &Work<'_>,
    i: usize,
    f: usize,
    size: P2,
    own: &mut [Room],
    wells: &[Well],
) {
    const NEAR: f64 = 0.03;
    // Half a wall, and the casing beside the window.
    const BESIDE: f64 = 0.13;
    let body = &work.bodies[i];
    // Openings by where they are: across the front, the back, the left, the right.
    let mut open: [[Vec<P2>; 2]; 2] = Default::default();
    for t in work.through.iter().filter(|t| t.body == i && t.floor == f) {
        let (p, _) = body.sides[t.side].place(t.x, -body.thick);
        let p = to_corner(body, p);
        let (axis, far) = if p[1].abs() < 0.05 {
            (0, 0)
        } else if (p[1] - size[1]).abs() < 0.05 {
            (0, 1)
        } else if p[0].abs() < 0.05 {
            (1, 0)
        } else {
            (1, 1)
        };
        open[axis][far].push([p[axis] - t.hole.w / 2.0, p[axis] + t.hole.w / 2.0]);
    }
    let rooms = |own: &[Room]| -> Vec<(P2, P2)> {
        own.iter()
            .filter(|r| r.door.is_none() && !r.stairs)
            .map(|r| (r.at, [r.at[0] + r.size[0], r.at[1] + r.size[1]]))
            .collect()
    };
    for axis in 0..2 {
        let side = 1 - axis;
        let mut lines: Vec<f64> = Vec::new();
        for (lo, hi) in rooms(own) {
            for e in [lo[axis], hi[axis]] {
                let touches = lo[side] < NEAR || hi[side] > size[side] - NEAR;
                if touches
                    && e > NEAR
                    && e < size[axis] - NEAR
                    && !lines.iter().any(|l| (l - e).abs() < NEAR)
                {
                    lines.push(e);
                }
            }
        }
        for line in lines {
            let at = |e: f64| (e - line).abs() < NEAR;
            let along: Vec<(P2, P2)> =
                rooms(own).into_iter().filter(|(lo, hi)| at(lo[axis]) || at(hi[axis])).collect();
            let mut shut: Vec<P2> = Vec::new();
            if along.iter().any(|r| r.0[side] < NEAR) {
                shut.extend(&open[axis][0]);
            }
            if along.iter().any(|r| r.1[side] > size[side] - NEAR) {
                shut.extend(&open[axis][1]);
            }
            let from = along.iter().map(|r| r.0[side]).fold(f64::MAX, f64::min);
            let to = along.iter().map(|r| r.1[side]).fold(0.0, f64::max);
            // Stairs beside it, of this floor and of the one below.
            let mut stairs: Vec<(P2, P2)> = (own.iter().filter(|r| r.stairs))
                .map(|r| (r.at, [r.at[0] + r.size[0], r.at[1] + r.size[1]]))
                .collect();
            stairs.extend(
                wells.iter().filter(|w| w.body == i && w.floor + 1 == f).map(|w| (w.lo, w.hi)),
            );
            stairs.retain(|(lo, hi)| {
                along.iter().any(|r| hi[side] > r.0[side] + NEAR && lo[side] < r.1[side] - NEAR)
            });
            let free =
                |e: f64, beside: f64| !shut.iter().any(|o| e > o[0] - beside && e < o[1] + beside);
            if free(line, 0.07) {
                continue;
            }
            let good = |e: f64| {
                free(e, BESIDE - 0.001)
                    && (e - line).abs() < 1.9
                    && !stairs.iter().any(|(lo, hi)| {
                        let (a, b) = (line.min(e), line.max(e));
                        a < hi[axis] - 0.12 && b > lo[axis] + 0.12
                    })
                    && along.iter().all(|(lo, hi)| {
                        let left = if at(lo[axis]) { hi[axis] - e } else { e - lo[axis] };
                        left > 1.0
                    })
            };
            let best = (shut.iter().flat_map(|o| [o[0] - BESIDE, o[1] + BESIDE]))
                .filter(|e| good(*e))
                .min_by(|a, b| (a - line).abs().total_cmp(&(b - line).abs()));
            let Some(new) = best else { continue };
            for r in own.iter_mut() {
                if let Some(d) = &mut r.door {
                    if d[side] < from - NEAR || d[side] > to + NEAR {
                        continue;
                    }
                    // Doors in this wall go with it; doors in walls that meet it
                    // keep clear of it.
                    let clear = r.size[0].max(0.86) / 2.0 + 0.2;
                    if at(d[axis]) {
                        d[axis] = new;
                    } else if d[axis] < line && d[axis] > new - clear {
                        d[axis] = new - clear;
                    } else if d[axis] > line && d[axis] < new + clear {
                        d[axis] = new + clear;
                    }
                } else if !r.stairs {
                    let hi = r.at[axis] + r.size[axis];
                    if at(r.at[axis]) {
                        r.at[axis] = new;
                        r.size[axis] = hi - new;
                    } else if at(hi) {
                        r.size[axis] = new - r.at[axis];
                    }
                }
            }
        }
    }
}

/// The other way round from [`from_corner`].
fn to_corner(body: &Body, p: P2) -> P2 {
    let (s, c) = body.turn.to_radians().sin_cos();
    let (x, z) = (p[0] - body.at[0], p[1] - body.at[1]);
    let (x, z) = (x * c - z * s, x * s + z * c);
    [x + body.size[0] / 2.0 - body.thick, body.size[1] / 2.0 - body.thick - z]
}

fn from_corner(body: &Body, p: P2) -> P2 {
    body.world([-body.size[0] / 2.0 + body.thick + p[0], body.size[1] / 2.0 - body.thick - p[1]])
}

fn chamber(
    work: &Work<'_>,
    body: &Body,
    i: usize,
    f: usize,
    r: Room,
    y: f64,
    h: f64,
) -> Result<Chamber, String> {
    let look = looks(work, &r);
    let t = body.thick;
    if body.shape != "rect" {
        return around(body, i, f, r, look, y, h);
    }
    let [w, d] = [body.size[0] - 2.0 * t, body.size[1] - 2.0 * t];
    let near = |a: f64, b: f64| (a - b).abs() < 0.03;
    let (mut lo, mut hi) = (r.at, [r.at[0] + r.size[0], r.at[1] + r.size[1]]);
    if r.size[0] < 0.3
        || r.size[1] < 0.3
        || lo[0] < -0.03
        || lo[1] < -0.03
        || hi[0] > w + 0.03
        || hi[1] > d + 0.03
    {
        return Err(format!(
            "room {:?} on floor {f} of {}: {:.2} by {:.2} at {:.2}, {:.2} does not fit into {w:.2} by {d:.2}",
            if r.n.is_empty() { &r.kind } else { &r.n },
            body.n,
            r.size[0],
            r.size[1],
            r.at[0],
            r.at[1]
        ));
    }
    // Front, right, back, left: on the outer wall, or half a thin wall in.
    let outer = [near(lo[1], 0.0), near(hi[0], w), near(hi[1], d), near(lo[0], 0.0)];
    lo = [if outer[3] { 0.0 } else { lo[0] + HALF }, if outer[0] { 0.0 } else { lo[1] + HALF }];
    hi = [if outer[1] { w } else { hi[0] - HALF }, if outer[2] { d } else { hi[1] - HALF }];
    let p = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]]
        .map(|p| from_corner(body, p));
    // Seen from inside a wall goes from its left to its right.
    let face = |a: P2, b: P2, k: usize| {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dz);
        Face {
            a,
            way: [dx / len, dz / len],
            len,
            yaw: (-dz).atan2(dx).to_degrees(),
            outer: outer[k].then_some(k),
            round: None,
        }
    };
    let faces =
        vec![face(p[1], p[0], 0), face(p[2], p[1], 1), face(p[3], p[2], 2), face(p[0], p[3], 3)];
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    let mid = from_corner(body, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    Ok(Chamber {
        body: i,
        floor: f,
        y,
        h,
        corners: p.to_vec(),
        faces,
        r,
        look,
        size,
        mid,
        turn: body.turn,
    })
}

/// One room from wall to wall in a block that is not a rectangle.
fn around(
    body: &Body,
    i: usize,
    f: usize,
    r: Room,
    look: Looks,
    y: f64,
    h: f64,
) -> Result<Chamber, String> {
    let t = body.thick;
    if let Some((radius, mid)) = body.sides[0].round {
        let k = radius - t;
        let corners = (0..40)
            .map(|n| {
                let a = f64::from(n) / 40.0 * std::f64::consts::TAU;
                [mid[0] - k * a.sin(), mid[1] + k * a.cos()]
            })
            .collect();
        let face = Face {
            a: mid,
            way: [1.0, 0.0],
            len: std::f64::consts::TAU * k,
            yaw: 0.0,
            outer: Some(0),
            round: Some((k, mid)),
        };
        // The largest square in it.
        let s = k * 1.40;
        return Ok(Chamber {
            body: i,
            floor: f,
            y,
            h,
            corners,
            faces: vec![face],
            r,
            look,
            size: [s, s],
            mid,
            turn: body.turn,
        });
    }
    // Every side moved in by the wall's thickness, cut with its neighbours.
    let n = body.sides.len();
    let line = |k: usize| {
        let s = &body.sides[k % n];
        (s.place(0.0, -t).0, s.way)
    };
    let mut corners = Vec::with_capacity(n);
    for k in 0..n {
        let ((a, u), (b, v)) = (line(k + n - 1), line(k));
        let cross = u[0] * v[1] - u[1] * v[0];
        if cross.abs() < 1e-6 {
            corners.push(b);
            continue;
        }
        let s = ((b[0] - a[0]) * v[1] - (b[1] - a[1]) * v[0]) / cross;
        corners.push([a[0] + u[0] * s, a[1] + u[1] * s]);
    }
    let faces = (0..n)
        .map(|k| {
            let (a, b) = (corners[(k + 1) % n], corners[k]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz);
            Face {
                a,
                way: [dx / len, dz / len],
                len,
                yaw: (-dz).atan2(dx).to_degrees(),
                outer: Some(k),
                round: None,
            }
        })
        .collect();
    let m = corners.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n as f64, a[1] + p[1] / n as f64]);
    let near = corners.iter().map(|p| (p[0] - m[0]).hypot(p[1] - m[1])).fold(f64::MAX, f64::min);
    Ok(Chamber {
        body: i,
        floor: f,
        y,
        h,
        corners,
        faces,
        r,
        look,
        size: [near * 1.4; 2],
        mid: m,
        turn: body.turn,
    })
}

fn stairs(
    work: &mut Work<'_>,
    body: &Body,
    f: usize,
    r: &Room,
    high: f64,
    slab: f64,
) -> Result<(), String> {
    if f + 1 >= body.floors() && r.floor.as_ref().is_none_or(|f| *f == "*") {
        return Ok(());
    }
    let Some(kit) = &r.kit else { return Err("stairs need a `kit`".into()) };
    let kit = module(work, kit, 0)?;
    let mid = from_corner(body, [r.at[0] + r.size[0] / 2.0, r.at[1] + r.size[1] / 2.0]);
    let across = ((r.turn / 90.0).round() as i64).rem_euclid(2) == 1;
    let (w, d) = if across { (r.size[1], r.size[0]) } else { (r.size[0], r.size[1]) };
    let mut given = work.b.vars.clone();
    for (k, v) in [
        ("w", w),
        ("d", d),
        ("h", high),
        ("slab", slab),
        ("floor", f as f64),
        ("floors", body.floors() as f64),
        ("last", f64::from(u8::from(f + 2 >= body.floors()))),
        ("seed", work.b.seed),
    ] {
        given.insert(k.into(), num(v));
    }
    let mut made = work.kits.make(&kit, &given).map_err(|e| format!("stairs: {e}"))?;
    // Stairs are inside, whichever list their kit has them in.
    let own = std::mem::take(&mut made.parts);
    made.inside.splice(0..0, own);
    let spot = Spot { at: [mid[0], body.y[f], mid[1]], yaw: body.turn + r.turn };
    work.out.module(&format!("{}_stairs_{f}", body.n), &made, spot)
}

/// Its openings: `(along, hole, how deep its lining is)`.
fn openings(
    work: &Work<'_>,
    c: &Chamber,
    face: &Face,
    gates: &mut [Gate],
) -> Result<Vec<(f64, Hole, f64)>, String> {
    let body = &work.bodies[c.body];
    let mut out: Vec<(f64, Hole, f64)> = Vec::new();
    if let Some(side) = face.outer {
        for t in
            work.through.iter().filter(|t| t.body == c.body && t.side == side && t.floor == c.floor)
        {
            let s = &body.sides[side];
            let u = match face.round {
                // Counted the other way round.
                Some((r, _)) => (s.len - t.x) / s.len * std::f64::consts::TAU * r,
                None => {
                    let (p, _) = s.place(t.x, -body.thick);
                    (p[0] - face.a[0]) * face.way[0] + (p[1] - face.a[1]) * face.way[1]
                }
            };
            let half = t.hole.w / 2.0;
            if u + half < 0.01 || u - half > face.len - 0.01 {
                continue;
            }
            // In front of a wide pane, or a wall all of glass, an inner wall just
            // ends at the glass; at a window it would look wrong.
            let (lo, hi) = ((u - half).max(0.02), (u + half).min(face.len - 0.02));
            let wide = t.hole.w > 2.1 && t.hole.arch == 0.0 && !t.hole.round && !t.hole.door;
            if (u - half < 0.0 || u + half > face.len) && wide {
                if hi - lo > 0.25 {
                    let mut h = t.hole.clone();
                    (h.w, h.h) = (hi - lo, h.h.min(c.h - 0.01 - h.y));
                    out.push(((lo + hi) / 2.0, h, (body.thick - t.hole.deep).max(0.02)));
                }
                continue;
            }
            if u - half < 0.0 || u + half > face.len {
                return Err(format!(
                    "a wall of room {:?} ends in an opening of {}.{}.{} at {:.2} m: move the wall or the opening",
                    if c.r.n.is_empty() { &c.r.kind } else { &c.r.n },
                    body.n,
                    s.name,
                    c.floor,
                    t.x
                ));
            }
            let mut h = t.hole.clone();
            if h.y > c.h - 0.2 {
                continue;
            }
            if h.y + h.h + h.arch > c.h - 0.01 {
                h.h = c.h - 0.01 - h.y;
                h.arch = 0.0;
                h.round = false;
            }
            let deep = (body.thick - h.deep).max(0.02);
            out.push((u, h, deep));
        }
    }
    if face.round.is_none() {
        for g in gates.iter_mut().filter(|g| (g.y - c.y).abs() < 0.06) {
            let q = [g.at[0] - face.a[0], g.at[1] - face.a[1]];
            let u = q[0] * face.way[0] + q[1] * face.way[1];
            let away = (q[0] * face.way[1] - q[1] * face.way[0]).abs();
            let reach = if face.outer.is_some() { body.thick + 0.12 } else { HALF + 0.05 };
            if away > reach || u - g.w / 2.0 < -0.01 || u + g.w / 2.0 > face.len + 0.01 {
                continue;
            }
            g.done = true;
            let hole = Hole { w: g.w, h: g.h.min(c.h - 0.02), door: true, ..Hole::default() };
            out.push((
                u.clamp(g.w / 2.0 + 0.002, face.len - g.w / 2.0 - 0.002),
                hole,
                away.max(0.01),
            ));
        }
    }
    Ok(out)
}

/// Floor, walls, ceiling and mouldings of a room.
fn lined(
    work: &mut Work<'_>,
    c: &Chamber,
    gates: &mut [Gate],
    wells: &[Well],
    slab: f64,
) -> Result<(), String> {
    let mut parts: Vec<Value> = Vec::new();
    let wells_in = |floor: Option<usize>| -> Vec<Value> {
        let Some(floor) = floor else { return Vec::new() };
        let body = &work.bodies[c.body];
        // In the room's own measures: x from its left, y from its front.
        let own = |p: P2| {
            let q = from_corner(body, p);
            let d = [q[0] - c.corners[0][0], q[1] - c.corners[0][1]];
            let (s, k) = c.turn.to_radians().sin_cos();
            [d[0] * k - d[1] * s, -(d[0] * s + d[1] * k)]
        };
        (wells.iter().filter(|w| w.body == c.body && w.floor == floor))
            .filter_map(|w| {
                let (a, b) = (own(w.lo), own(w.hi));
                let x = [a[0].max(0.0), b[0].min(c.size[0])];
                let y = [a[1].max(0.0), b[1].min(c.size[1])];
                (x[1] - x[0] > 0.1 && y[1] - y[0] > 0.1).then(|| {
                    json!({"x": num((x[0] + x[1]) / 2.0), "y": num(y[0]), "w": num(x[1] - x[0]), "h": num(y[1] - y[0])})
                })
            })
            .collect()
    };
    let below = c.floor.checked_sub(1);
    if c.corners.len() == 4 && c.faces.len() == 4 && work.bodies[c.body].shape == "rect" {
        let [w, d] = c.size;
        let [a, _, _, b] = c.corners[..] else { return Err("a room without corners".into()) };
        // Boards run on from room to room.
        let uv = [
            a[0] * c.turn.to_radians().cos() - a[1] * c.turn.to_radians().sin(),
            -(a[0] * c.turn.to_radians().sin() + a[1] * c.turn.to_radians().cos()),
        ];
        parts.push(json!({"t": "wall", "at": three([a[0], c.y, a[1]]), "rot": three([-90.0, c.turn, 0.0]), "w": num(w), "h": num(d),
            "m": c.look.floor, "holes": wells_in(below), "uv": [num(uv[0]), num(uv[1])]}));
        // The ceiling is seen from below: its foot is at the back.
        let up: Vec<Value> = (wells_in(Some(c.floor)).into_iter())
            .map(|mut h| {
                let of = |k: &str| h[k].as_f64().unwrap_or(0.0);
                let y = d - of("y") - of("h");
                h["y"] = num(y);
                h["deep"] = num(slab);
                h["m"] = json!(c.look.trim);
                h
            })
            .collect();
        parts.push(json!({"t": "wall", "at": three([b[0], c.y + c.h, b[1]]), "rot": three([90.0, c.turn, 0.0]), "w": num(w), "h": num(d),
            "m": c.look.ceiling, "holes": up}));
    } else {
        let p: Vec<Value> = c.corners.iter().map(|p| json!([num(p[0]), num(p[1])])).collect();
        parts.push(json!({"t": "slab", "v": "t", "p": p, "at": num(c.y - 0.02), "thick": 0.04, "r": 0.0, "q": 1.0, "m": c.look.floor}));
        parts.push(json!({"t": "slab", "v": "t", "p": p, "at": num(c.y + c.h + 0.02), "thick": 0.04, "r": 0.0, "q": 1.0, "m": c.look.ceiling}));
    }
    let names = ["front", "right", "back", "left"];
    let mut foot: Vec<[P2; 2]> = Vec::new();
    let mut whole: Vec<[P2; 2]> = Vec::new();
    for (k, f) in c.faces.iter().enumerate() {
        if c.faces.len() == 4 && c.r.open.iter().any(|o| *o == names[k]) {
            continue;
        }
        let cut = openings(work, c, f, gates)?;
        let sheet = |high: f64, from: f64, m: &str, out: f64| -> Value {
            let holes: Vec<Value> = (cut.iter())
                .filter(|(_, h, _)| h.y < from + high - 0.02 && h.y + h.h + h.arch > from + 0.02)
                .map(|(u, h, deep)| {
                    let (lo, hi) = (h.y.max(from), (h.y + h.h).min(from + high));
                    let arch = if hi < h.y + h.h - 1e-6 { 0.0 } else { h.arch };
                    json!({"x": num(*u), "y": num(lo - from), "w": num(h.w), "h": num(hi - lo), "arch": num(arch), "point": h.point, "round": h.round,
                        "m": c.look.trim, "deep": num(deep + out)})
                })
                .collect();
            let mut s = json!({"t": "wall", "w": num(f.len), "h": num(high), "holes": holes, "m": m, "uv": [0, num(from)]});
            match f.round {
                Some((r, mid)) => {
                    // Hollow: its middle looks from the front to the back.
                    s["at"] = three([mid[0] - f.len / 2.0, c.y + from, mid[1] - r]);
                    s["bend"] = num(-r);
                }
                None => {
                    let n = [-f.way[1], f.way[0]];
                    s["at"] = three([f.a[0] + n[0] * out, c.y + from, f.a[1] + n[1] * out]);
                    s["rot"] = three([0.0, f.yaw, 0.0]);
                }
            }
            s
        };
        parts.push(sheet(c.h, 0.0, &c.look.wall, 0.0));
        if let (Some((high, m)), None) = (&c.look.dado, f.round) {
            parts.push(sheet(*high, 0.0, m, 0.012));
        }
        if f.round.is_some() {
            continue;
        }
        let at = |u: f64| [f.a[0] + f.way[0] * u, f.a[1] + f.way[1] * u];
        whole.push([at(0.0), at(f.len)]);
        let mut free = vec![[0.0, f.len]];
        for (u, h, _) in cut.iter().filter(|(_, h, _)| h.y < 0.08) {
            free = crate::front::without(free, [u - h.w / 2.0 - 0.06, u + h.w / 2.0 + 0.06]);
        }
        foot.extend(free.iter().map(|s| [at(s[0]), at(s[1])]));
    }
    let mut mold = |all: Vec<[P2; 2]>, y: f64, s: Value, m: &str| {
        for w in ways(all) {
            let p: Vec<Value> = w.p.iter().map(|p| three([p[0], y, p[1]])).collect();
            parts.push(
                json!({"t": "mold", "p": p, "s": s, "closed": w.closed, "caps": !w.closed, "m": m}),
            );
        }
    };
    let (sk, co) = (c.look.skirting, c.look.cornice);
    if sk > 0.0 {
        let s = json!([
            [0.0, 0.0],
            [0.016, 0.0],
            [0.016, num(sk * 0.72)],
            [0.011, num(sk * 0.86)],
            [0.006, num(sk)],
            [0.0, num(sk)]
        ]);
        mold(foot, c.y, s, &c.look.trim);
    }
    if let Some((high, _)) = &c.look.dado {
        let s = json!([
            [0.0, -0.02],
            [0.020, -0.02],
            [0.030, 0.0],
            [0.030, 0.012],
            [0.020, 0.026],
            [0.0, 0.026]
        ]);
        // Under the windows it runs on, at the doors it ends: as the skirting.
        let _ = high;
        mold(Vec::new(), c.y, s, &c.look.trim);
    }
    if co > 0.0 {
        let s = json!([
            [0.0, num(-co)],
            [num(co * 0.16), num(-co)],
            [num(co * 0.22), num(-co * 0.78)],
            [num(co * 0.50), num(-co * 0.44)],
            [num(co * 0.80), num(-co * 0.24)],
            [num(co * 0.92), num(-co * 0.16)],
            [num(co * 0.92), 0.0]
        ]);
        mold(whole, c.y + c.h, s, &c.look.trim);
    }
    work.out.inside.extend(parts);
    // What stands in the doors: once for both rooms.
    let body_turn = c.turn;
    for g in gates.iter_mut().filter(|g| g.done && g.kit.is_some() && (g.y - c.y).abs() < 0.06) {
        let Some(face) = c.faces.iter().find(|f| {
            let q = [g.at[0] - f.a[0], g.at[1] - f.a[1]];
            let u = q[0] * f.way[0] + q[1] * f.way[1];
            let away = (q[0] * f.way[1] - q[1] * f.way[0]).abs();
            away < if f.outer.is_some() { 0.5 } else { HALF + 0.05 } && u > 0.0 && u < f.len
        }) else {
            continue;
        };
        let Some(kit) = g.kit.take() else { continue };
        let kit = module(work, &kit, 0)?;
        let mut given = work.b.vars.clone();
        let q = [g.at[0] - face.a[0], g.at[1] - face.a[1]];
        let away = (q[0] * face.way[1] - q[1] * face.way[0]).abs();
        for (k, v) in [("w", g.w), ("h", g.h), ("thick", 2.0 * away), ("seed", work.b.seed)] {
            given.insert(k.into(), num(v));
        }
        let mut made = work.kits.make(&kit, &given)?;
        let own = std::mem::take(&mut made.parts);
        made.inside.splice(0..0, own);
        let name = format!(
            "door_{}_{}_{}",
            c.floor,
            (g.at[0] * 100.0).round() as i64,
            (g.at[1] * 100.0).round() as i64
        )
        .replace('-', "m");
        let _ = body_turn;
        work.out.module(&name, &made, Spot { at: [g.at[0], g.y, g.at[1]], yaw: face.yaw })?;
    }
    Ok(())
}

/// What stands in a room, and where one looks from.
fn furnished(
    work: &mut Work<'_>,
    c: &Chamber,
    ways: &[(f64, P2)],
    wells: &[Well],
) -> Result<(), String> {
    let quarter = ((c.r.turn / 90.0).round() as i64).rem_euclid(4) as usize;
    let [w, d] = if quarter % 2 == 1 { [c.size[1], c.size[0]] } else { c.size };
    // A room that names no kit gets the usual one of its kind.
    let usual = json!(format!("room_{}", c.r.kind));
    let kit = match &c.r.kit {
        Some(k) if *k == json!("none") => None,
        Some(k) => Some(k.clone()),
        None => work.kits.has(&format!("room_{}", c.r.kind)).then_some(usual),
    };
    if let Some(kit) = &kit {
        let kit = module(work, kit, 0)?;
        let mut given = work.b.vars.clone();
        given.extend(work.b.rooms.vars.clone());
        for (k, v) in [
            ("w", w),
            ("d", d),
            ("h", c.h),
            ("floor", c.floor as f64),
            ("floors", work.bodies[c.body].floors() as f64),
            ("seed", work.b.seed + c.floor as f64 * 131.0 + c.mid[0] * 17.0 + c.mid[1] * 29.0),
        ] {
            given.insert(k.into(), num(v));
        }
        // How low the lowest window of each wall is: what may stand there.
        for (k, name) in ["front", "right", "back", "left"].iter().enumerate() {
            let face = c.faces.get((k + quarter) % 4).and_then(|f| f.outer);
            let low = (work.through.iter())
                .filter(|t| t.body == c.body && t.floor == c.floor && Some(t.side) == face)
                .map(|t| t.hole.y)
                .fold(9.0, f64::min);
            given.insert(format!("sill_{name}"), num(low));
        }
        // Where its doors are: how far along each wall, 99 for none.
        let turn = (c.turn + c.r.turn).to_radians();
        let own = |p: P2| {
            let q = [p[0] - c.mid[0], p[1] - c.mid[1]];
            [q[0] * turn.cos() - q[1] * turn.sin(), q[0] * turn.sin() + q[1] * turn.cos()]
        };
        let mut doors = [[99.0f64; 3]; 4];
        for (y, at) in ways {
            if (y - c.y).abs() > 0.3 {
                continue;
            }
            let q = own(*at);
            let off = [
                (q[1] - d / 2.0).abs(),
                (q[0] - w / 2.0).abs(),
                (q[1] + d / 2.0).abs(),
                (q[0] + w / 2.0).abs(),
            ];
            let k = (0..4).min_by(|a, b| off[*a].total_cmp(&off[*b])).unwrap_or(0);
            let (x, long) = if k % 2 == 0 { (q[0], w) } else { (q[1], d) };
            // Up to three in one wall; the same one is told of by both its rooms.
            if off[k] < 0.2 && x.abs() < long / 2.0 {
                let free = doors[k].iter().position(|o| *o > 90.0 || (*o - x).abs() < 0.05);
                if let Some(i) = free {
                    doors[k][i] = x;
                }
            }
        }
        for (k, name) in ["front", "right", "back", "left"].iter().enumerate() {
            given.insert(format!("door_{name}"), num(doors[k][0]));
            given.insert(format!("door2_{name}"), num(doors[k][1]));
            given.insert(format!("door3_{name}"), num(doors[k][2]));
        }
        let first = [1, 0, 2, 3].into_iter().find(|k| doors[*k][0] < 90.0).unwrap_or(1);
        given.insert("door".into(), num(first as f64));
        // Stairs in it: the place they take, as its middle and size.
        let mut well = [99.0, 99.0, 0.0, 0.0];
        for o in wells
            .iter()
            .filter(|o| o.body == c.body && (o.floor == c.floor || o.floor + 1 == c.floor))
        {
            let body = &work.bodies[c.body];
            let (a, b) = (own(from_corner(body, o.lo)), own(from_corner(body, o.hi)));
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            if mid[0].abs() < w / 2.0 && mid[1].abs() < d / 2.0 {
                well = [mid[0], mid[1], (a[0] - b[0]).abs(), (a[1] - b[1]).abs()];
            }
        }
        for (k, name) in ["stairs_x", "stairs_z", "stairs_w", "stairs_d"].iter().enumerate() {
            given.insert((*name).into(), num(well[k]));
        }
        let mut made =
            work.kits.make(&kit, &given).map_err(|e| format!("room {:?}: {e}", c.r.n))?;
        let own = std::mem::take(&mut made.parts);
        made.inside.splice(0..0, own);
        // Blocks may stand on each other.
        let block = if c.body > 0 { c.body.to_string() } else { String::new() };
        let name = format!(
            "room{block}_{}_{}_{}",
            c.floor,
            (c.mid[0] * 10.0).round() as i64,
            (c.mid[1] * 10.0).round() as i64
        )
        .replace('-', "m");
        work.out.module(
            &name,
            &made,
            Spot { at: [c.mid[0], c.y, c.mid[1]], yaw: c.turn + c.r.turn },
        )?;
    }
    let view = match &c.r.view {
        Some(v) if v.is_empty() => return Ok(()),
        Some(v) if v.len() >= 4 => [v[0], v[1], v[2], v[3]],
        Some(v) => return Err(format!("a room's view is [x, z, x, z], not {v:?}")),
        None => {
            [c.size[0] / 2.0 - 0.42, c.size[1] / 2.0 - 0.42, -c.size[0] / 2.0, -c.size[1] / 2.0]
        }
    };
    // Of the rooms nobody named, the first one of each kind can be looked into.
    if c.r.kit.is_none() && c.r.view.is_none() && c.r.n.is_empty() {
        let name = capital(&c.r.kind);
        let way = matches!(c.r.kind.as_str(), "stairwell" | "corridor" | "empty" | "");
        if way || work.out.views.len() >= 10 || work.out.views.iter().any(|v| v["n"] == name) {
            return Ok(());
        }
    }
    let spot = Spot { at: [c.mid[0], c.y, c.mid[1]], yaw: c.turn };
    let n = if c.r.n.is_empty() { capital(&c.r.kind) } else { c.r.n.clone() };
    let eye = 1.62f64.min(c.h - 0.25);
    work.out.views.push(json!({"n": n, "at": three(spot.put([view[0], eye, view[1]])), "to": three(spot.put([view[2], 1.05, view[3]]))}));
    Ok(())
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Room".into(),
    }
}

/// The space under a roof, where one can look into it or a plan asks for it.
fn attic(work: &mut Work<'_>, i: usize, body: &Body) -> Result<(), String> {
    let c = work.crowns[i].clone();
    let own = entries(work, i, body.floors(), [body.size[0], body.size[1], 2.0])?;
    let gable: Vec<_> = (work.through.iter())
        .filter(|t| t.body == i && t.floor == body.floors())
        .cloned()
        .collect();
    let seen = !gable.is_empty() || work.slopes_cut.iter().any(|s| s.0 == i);
    if c.slopes.is_empty() || body.shape != "rect" || !(seen || !own.is_empty()) {
        return Ok(());
    }
    let r = own.first().cloned().unwrap_or_default();
    let look = looks(work, &r);
    let y = body.top();
    let mut parts = Vec::new();
    let [w, d] = body.size;
    let a = body.world([-w / 2.0, d / 2.0]);
    parts.push(json!({"t": "wall", "at": three([a[0], y + 0.004, a[1]]), "rot": three([-90.0, body.turn, 0.0]), "w": num(w), "h": num(d), "m": look.floor}));
    let mut peak = y;
    for (k, s) in c.slopes.iter().enumerate() {
        // Its under side: as much below the outer one as the roof is thick.
        let up = c.roof.thick / s.pitch.to_radians().cos();
        let at = |u: f64, v: f64| {
            let p = s.at(u, v);
            [p[0], p[1] - up * 0.98, p[2]]
        };
        peak = peak.max(at(0.0, s.to)[1]);
        let holes: Vec<Value> = (work.slopes_cut.iter().filter(|h| h.0 == i && h.1 == k))
            .map(|(_, _, p, h)| {
                json!({"x": num(s.len - (p[0] + h.x)), "y": num(p[1] + h.y), "w": num(h.w), "h": num(h.h), "m": look.trim, "deep": 0.02})
            })
            .collect();
        let mut one = json!({"t": "wall", "at": three(at(s.len, 0.0)), "rot": three([90.0 - s.pitch, s.yaw + 180.0, 0.0]),
            "w": num(s.len), "h": num(s.to), "m": look.wall, "holes": holes});
        let run = s.to * s.pitch.to_radians().cos();
        if ["hip", "mansard"].contains(&c.roof.kind.as_str()) {
            let mut top = vec![json!([0, 0]), json!([num(run), num(s.to)])];
            if s.len - 2.0 * run > 1e-6 {
                top.push(json!([num(s.len - run), num(s.to)]));
            }
            top.push(json!([num(s.len), 0]));
            one["top"] = top.into();
        }
        parts.push(one);
    }
    if c.roof.kind == "mansard" {
        let run = c.slopes[0].to * c.slopes[0].pitch.to_radians().cos();
        let b = body.world([-w / 2.0 + run, -d / 2.0 + run]);
        parts.push(json!({"t": "wall", "at": three([b[0], peak, b[1]]), "rot": three([90.0, body.turn, 0.0]), "w": num(w - 2.0 * run), "h": num(d - 2.0 * run), "m": look.ceiling}));
    }
    for (si, side) in body.sides.iter().enumerate() {
        let Crown::Line(line) = c.side(si) else { continue };
        let (p, _) = side.place(side.len, -body.thick);
        let top: Vec<Value> =
            line.iter().rev().map(|q| json!([num(side.len - q[0]), num(q[1])])).collect();
        let most = line.iter().map(|q| q[1]).fold(0.0, f64::max);
        let holes: Vec<Value> = (gable.iter().filter(|t| t.side == si))
            .map(|t| {
                let h = &t.hole;
                json!({"x": num(side.len - t.x), "y": num(h.y), "w": num(h.w), "h": num(h.h), "arch": num(h.arch), "point": h.point, "round": h.round,
                    "m": look.trim, "deep": num((body.thick - h.deep).max(0.02))})
            })
            .collect();
        parts.push(json!({"t": "wall", "at": three([p[0], y, p[1]]), "rot": three([0.0, side.yaw + 180.0, 0.0]), "w": num(side.len), "h": num(most),
            "top": top, "holes": holes, "m": look.wall}));
        let _ = height(&line, 0.0);
    }
    work.out.inside.extend(parts);
    let high = peak - y;
    for r in own {
        let c = Chamber {
            body: i,
            floor: body.floors(),
            y: y + 0.004,
            h: high,
            corners: Vec::new(),
            faces: Vec::new(),
            size: if r.size[0] > 0.0 {
                r.size
            } else {
                [w - 2.0 * body.thick, d - 2.0 * body.thick]
            },
            mid: if r.size[0] > 0.0 {
                from_corner(body, [r.at[0] + r.size[0] / 2.0, r.at[1] + r.size[1] / 2.0])
            } else {
                body.at
            },
            look: look.clone(),
            turn: body.turn,
            r,
        };
        furnished(work, &c, &[], &[])?;
    }
    Ok(())
}
