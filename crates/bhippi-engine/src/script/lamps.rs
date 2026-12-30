//! `engine.lamps`: what scripts do with the lamps of vehicles
//! (`crate::lamps`).
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Function};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Frame, with_world};
use crate::lamps::{self, Lamps};
use crate::world::{StableId, World, did_you_mean};

/// `engine.lamps` on top of the native call.
const API: &str = r#"
(() => {
  const native = globalThis.__lamps;
  delete globalThis.__lamps;
  const run = (f, id, change) => {
    const back = JSON.parse(native(id, JSON.stringify(change)));
    if (back?.error) throw new Error(`engine.lamps.${f}: ${back.error}`);
    return back;
  };
  // One setting; left out or not a number it arrives as null, and is refused.
  const one = (f) => (id, value) => run(f, id, { [f]: value ?? null });
  engine.lamps = {
    get: (id) => run("get", id, null) ?? undefined,
    set: (id, change) => run("set", id, change ?? {}),
    lights: one("lights"),
    turn: one("turn"),
    flash: one("flash"),
    brake: one("brake"),
    reverse: one("reverse"),
    engine: one("engine"),
  };
})();
"#;

/// Puts `engine.lamps` beside the rest of the engine.
pub(super) fn install(ctx: &Ctx<'_>, frame: &Rc<RefCell<Frame>>) -> rquickjs::Result<()> {
    let f = frame.clone();
    let native = move |id: f64, change: String| -> String {
        let answer = serde_json::from_str(&change).map_err(|e| e.to_string()).and_then(|change| {
            with_world(&f, |w, _| run(w, id, change)).unwrap_or(Ok("false".into()))
        });
        answer.unwrap_or_else(|e| json!({ "error": e }).to_string())
    };
    ctx.globals().set("__lamps", Function::new(ctx.clone(), native)?)?;
    ctx.eval::<(), _>(API)
}

/// What `get` gives: the component, and what the lamps do at this moment.
#[derive(Serialize)]
struct Seen {
    #[serde(flatten)]
    lamps: Lamps,
    lit: bool,
    braking: f32,
    reversing: bool,
}

/// Answers of `get` that `set` passes over, so that a script may give back
/// what it got.
const SEEN: [&str; 3] = ["lit", "braking", "reversing"];

/// Changes what is given, or with none reads it all. The answer is JSON.
fn run(world: &mut World, id: f64, change: Option<Map<String, Value>>) -> Result<String, String> {
    let e = world.entity(StableId(id as u64));
    let Some(change) = change else {
        let seen = e.and_then(|e| lamps::now(world, e));
        return serde_json::to_string(&seen.map(|n| Seen {
            lamps: n.lamps,
            lit: n.lit,
            braking: n.brake,
            reversing: n.reverse,
        }))
        .map_err(|e| e.to_string());
    };
    let done = match e {
        Some(e) => lamps::change(world, e, |old| changed(old, change))?,
        None => false,
    };
    Ok(done.to_string())
}

fn changed(old: &Lamps, change: Map<String, Value>) -> Result<Lamps, String> {
    let Ok(Value::Object(mut all)) = serde_json::to_value(old) else { return Ok(*old) };
    let names: Vec<String> = all.keys().cloned().collect();
    for (name, value) in change {
        if SEEN.contains(&name.as_str()) {
            continue;
        }
        let Some(place) = all.get_mut(&name) else {
            let near = did_you_mean(&name, names.iter().map(String::as_str));
            let near = near.first().map(|n| format!(" Did you mean `{n}`?"));
            let (near, all) = (near.unwrap_or_default(), names.join(", "));
            return Err(format!("lamps have no `{name}`.{near} There are {all}."));
        };
        *place = value;
        // One at a time, so that an error can say which it is.
        Lamps::deserialize(Value::Object(all.clone())).map_err(|e| format!("`{name}`: {e}"))?;
    }
    Lamps::deserialize(Value::Object(all)).map_err(|e| e.to_string())
}
