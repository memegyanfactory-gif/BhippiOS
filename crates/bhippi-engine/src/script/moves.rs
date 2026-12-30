//! `engine.moves`: what scripts do with the moving parts of vehicles
//! (`crate::moves`).
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Function};
use serde::Deserialize;
use serde_json::json;

use super::{Frame, with_world};
use crate::land::close;
use crate::moves;
use crate::world::{StableId, World};

/// `engine.moves` on top of the native call.
const API: &str = r#"
(() => {
  const native = globalThis.__moves;
  delete globalThis.__moves;
  const run = (f, id, ask) => {
    const back = JSON.parse(native(id, JSON.stringify(ask)));
    if (back?.error) throw new Error(`engine.moves.${f}: ${back.error}`);
    return back;
  };
  const number = (f, value) => {
    if (!Number.isFinite(value)) throw new Error(`engine.moves.${f}: ${value} is not a number`);
    return value;
  };
  engine.moves = {
    get: (id) => run("get", id, null) ?? undefined,
    set: (id, part, to, over) =>
      run("set", id, {
        part: String(part),
        to: to === null ? null : number("set", to),
        over: over === undefined ? null : number("set", over),
      }),
    steer: (id, degrees) => run("steer", id, { steer: number("steer", degrees) }),
    engine: (id, much) => run("engine", id, { engine: number("engine", much) }),
    at: (from, way, reach = 2.5) =>
      run("at", 0, { look: [...from, ...way, reach].map((v) => number("at", v)) }) ?? undefined,
    near: (from, reach = 3) => run("near", 0, { round: [...from, reach].map((v) => number("near", v)) }),
  };
})();
"#;

/// Puts `engine.moves` beside the rest of the engine.
pub(super) fn install(ctx: &Ctx<'_>, frame: &Rc<RefCell<Frame>>) -> rquickjs::Result<()> {
    let f = frame.clone();
    let native = move |id: f64, ask: String| -> String {
        let answer = serde_json::from_str(&ask)
            .map_err(|e| e.to_string())
            .and_then(|ask| with_world(&f, |w, _| run(w, id, ask)).unwrap_or(Ok("false".into())));
        answer.unwrap_or_else(|e| json!({ "error": e }).to_string())
    };
    ctx.globals().set("__moves", Function::new(ctx.clone(), native)?)?;
    ctx.eval::<(), _>(API)
}

/// What a script learns of a part that opens.
fn told(f: close::Found) -> serde_json::Value {
    json!({ "id": f.id.0, "part": f.part, "label": f.label, "now": f.now, "ends": f.ends,
        "at": f.at, "distance": f.distance })
}

/// What a script asks for: a part, or one of the other settings.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Ask {
    part: Option<String>,
    to: Option<f32>,
    over: Option<f32>,
    steer: Option<f32>,
    engine: Option<f32>,
    /// From where, which way, how far.
    look: Option<[f32; 7]>,
    /// Round where, how far.
    round: Option<[f32; 4]>,
}

/// Does what is asked, or with nothing asked reads it all. The answer is JSON.
fn run(world: &mut World, id: f64, ask: Option<Ask>) -> Result<String, String> {
    if let Some([x, y, z, a, b, c, reach]) = ask.as_ref().and_then(|a| a.look) {
        let found = close::at(world, [x, y, z], [a, b, c], reach).map(told);
        return serde_json::to_string(&found).map_err(|e| e.to_string());
    }
    if let Some([x, y, z, reach]) = ask.as_ref().and_then(|a| a.round) {
        let found: Vec<_> = close::near(world, [x, y, z], reach).into_iter().map(told).collect();
        return serde_json::to_string(&found).map_err(|e| e.to_string());
    }
    let e = world.entity(StableId(id as u64));
    let Some(ask) = ask else {
        let now = e.and_then(|e| moves::now(world, e));
        return serde_json::to_string(&now).map_err(|e| e.to_string());
    };
    let Some(e) = e else { return Ok("false".into()) };
    let done = match ask.part {
        Some(part) => moves::set(world, e, &part, ask.to, ask.over)?,
        None => moves::change(world, e, |m| {
            m.steer = ask.steer.unwrap_or(m.steer);
            m.engine = ask.engine.unwrap_or(m.engine);
        })?,
    };
    Ok(done.to_string())
}
