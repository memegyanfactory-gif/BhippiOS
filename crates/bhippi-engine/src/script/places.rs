//! `engine.places`: what scripts ask of the places on models (`crate::places`).
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Function, Object};
use serde_json::json;

use super::{Frame, with_world};
use crate::places::{self, On, Place};
use crate::world::StableId;

/// `engine.places` on top of the native calls.
const API: &str = r#"
(() => {
  const native = globalThis.__places;
  delete globalThis.__places;
  engine.places = {
    of: (id) => JSON.parse(native.of(id)),
    near: (at, reach = 10, kind = "") => {
      if (!Array.isArray(at) || at.length !== 3 || !at.every(Number.isFinite) || !Number.isFinite(reach)) {
        throw new Error("engine.places.near: a place is [x, y, z], how far is in metres");
      }
      return JSON.parse(native.near(at[0], at[1], at[2], reach, kind));
    },
  };
})();
"#;

/// Puts `engine.places` beside the rest of the engine.
pub(super) fn install(ctx: &Ctx<'_>, frame: &Rc<RefCell<Frame>>) -> rquickjs::Result<()> {
    let told = |p: &Place| json!({ "kind": p.kind, "at": p.at, "yaw": p.yaw });
    let native = Object::new(ctx.clone())?;
    let f = frame.clone();
    let of = move |id: f64| -> String {
        let project = f.borrow().project.clone();
        let all = with_world(&f, |w, _| {
            let e = w.entity(StableId(id as u64))?;
            Some(places::on(w, &project, e).iter().map(told).collect())
        });
        serde_json::Value::Array(all.flatten().unwrap_or_default()).to_string()
    };
    native.set("of", Function::new(ctx.clone(), of)?)?;
    let f = frame.clone();
    let near = move |x: f64, y: f64, z: f64, reach: f64, kind: String| -> String {
        let project = f.borrow().project.clone();
        let kind = Some(kind.as_str()).filter(|k| !k.is_empty());
        let all = with_world(&f, |w, _| {
            let at = [x as f32, y as f32, z as f32];
            let found = places::near(w, &project, at, reach as f32, kind);
            let one = |found: &places::Found| {
                let mut out = told(&found.place);
                out["distance"] = json!(found.distance);
                match &found.on {
                    On::Entity(e) => out["id"] = json!(w.stable_id(*e).map(|i| i.0)),
                    On::Piece(piece) => out["piece"] = json!(piece),
                }
                out
            };
            found.iter().map(one).collect()
        });
        serde_json::Value::Array(all.unwrap_or_default()).to_string()
    };
    native.set("near", Function::new(ctx.clone(), near)?)?;
    ctx.globals().set("__places", native)?;
    ctx.eval::<(), _>(API)
}
