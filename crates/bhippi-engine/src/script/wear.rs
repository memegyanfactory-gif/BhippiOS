//! `engine.wear`: what scripts do with live wear (`crate::wear`).
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Function};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Frame, with_world};
use crate::render::math::V3;
use crate::wear::{self, Mark, MarkKind, Wear};
use crate::world::{StableId, World};

/// One call of a script, as JSON.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
enum Call {
    Levels,
    Set { levels: Levels },
    Mark { kind: MarkKind, from: V3, to: V3, radius: f32, strength: f32 },
    WashAll,
    Repair,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Levels {
    mud: Option<f32>,
    dust: Option<f32>,
    scratches: Option<f32>,
    water: Option<f32>,
}

/// `engine.wear` on top of the native call.
const API: &str = r#"
(() => {
  const native = globalThis.__wear;
  delete globalThis.__wear;
  const place = (f, v) => {
    if (Array.isArray(v) && v.length === 3 && v.every(Number.isFinite)) return v;
    throw new Error(`engine.wear.${f}: a place is [x, y, z] in the world, not ${JSON.stringify(v)}`);
  };
  const number = (f, v, usual) => {
    if (v === undefined) return usual;
    if (Number.isFinite(v)) return v;
    throw new Error(`engine.wear.${f}: ${JSON.stringify(v)} is not a number`);
  };
  const run = (f, id, call) => {
    const back = JSON.parse(native(id, JSON.stringify(call)));
    if (back?.error) throw new Error(`engine.wear.${f}: ${back.error}`);
    return back;
  };
  const mark = (f, id, kind, from, to, radius, strength, usual) => run(f, id, {
    do: "mark", kind, from: place(f, from), to: place(f, to),
    radius: number(f, radius, usual[0]), strength: number(f, strength, usual[1]),
  });
  engine.wear = {
    levels: (id) => run("levels", id, { do: "levels" }) ?? undefined,
    set: (id, levels) => run("set", id, { do: "set", levels: levels ?? {} }),
    splash: (id, at, radius, strength, kind) =>
      mark("splash", id, kind === "dust" ? "dust" : "mud", at, at, radius, strength, [0.25, 1]),
    scratch: (id, from, to, radius, strength) =>
      mark("scratch", id, "scratch", from, to, radius, strength, [0.05, 0.8]),
    dent: (id, at, radius, strength) => mark("dent", id, "dent", at, at, radius, strength, [0.3, 0.7]),
    wash: (id, at, radius, strength) => at === undefined
      ? run("wash", id, { do: "wash_all" })
      : mark("wash", id, "wash", at, at, radius, strength, [0.4, 1]),
    repair: (id) => run("repair", id, { do: "repair" }),
  };
})();
"#;

/// Puts `engine.wear` beside the rest of the engine.
pub(super) fn install(ctx: &Ctx<'_>, frame: &Rc<RefCell<Frame>>) -> rquickjs::Result<()> {
    let f = frame.clone();
    let native = move |id: f64, call: String| -> String {
        let answer = match serde_json::from_str(&call) {
            Ok(call) => with_world(&f, |w, _| run(w, id, call)).unwrap_or(Value::Bool(false)),
            Err(e) => json!({ "error": e.to_string() }),
        };
        answer.to_string()
    };
    ctx.globals().set("__wear", Function::new(ctx.clone(), native)?)?;
    ctx.eval::<(), _>(API)
}

fn run(world: &mut World, id: f64, call: Call) -> Value {
    let e = world.entity(StableId(id as u64));
    let Some(e) = e.filter(|e| wear::owner(world, *e).is_some()) else {
        return if matches!(call, Call::Levels) { Value::Null } else { Value::Bool(false) };
    };
    let done = match call {
        Call::Levels => {
            let levels = wear::owner(world, e).and_then(|e| world.get::<Wear>(e));
            let [mud, dust, scratches, water] = levels.map(Wear::levels).unwrap_or_default();
            return json!({ "mud": mud, "dust": dust, "scratches": scratches, "water": water });
        }
        Call::Set { levels: l } => {
            wear::set_levels(world, e, [l.mud, l.dust, l.scratches, l.water])
        }
        Call::Mark { kind, from, to, radius, strength } => {
            wear::mark(world, e, Mark { kind, from, to, radius, strength })
        }
        Call::WashAll => wear::wash_all(world, e),
        Call::Repair => wear::repair(world, e),
    };
    Value::Bool(done)
}
