//! `engine.land`: what scripts ask a world from a file (`crate::land`).
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rquickjs::{Ctx, Function, Object};
use serde_json::{Value, json};

use super::{Frame, with_world};
use crate::land::going::Going;
use crate::land::{Land, Landscape, Rides};
use crate::world::World;

/// `engine.land` on top of the native calls.
const API: &str = r#"
(() => {
  const native = globalThis.__land;
  delete globalThis.__land;
  const place = (f, x, z) => {
    if (!Number.isFinite(x) || !Number.isFinite(z)) {
      throw new Error(`engine.land.${f}: x and z must be numbers`);
    }
    const y = native.height(x, z);
    return Number.isNaN(y) ? undefined : y;
  };
  engine.land = {
    height: (x, z) => place("height", x, z),
    water: () => { const y = native.water(); return Number.isNaN(y) ? undefined : y; },
    views: () => JSON.parse(native.views()),
    moving: () => JSON.parse(native.moving()),
    pieces: () => JSON.parse(native.pieces()),
  };
})();
"#;

/// The world's file and how it is said to be used.
fn land_of(world: &World, project: &Path) -> Option<(Arc<Land>, Landscape)> {
    let (_, of) = world.query::<Landscape>().next()?;
    Some((Land::load(project, &of.file).ok()?, of.clone()))
}

/// Puts `engine.land` beside the rest of the engine.
pub(super) fn install(ctx: &Ctx<'_>, frame: &Rc<RefCell<Frame>>) -> rquickjs::Result<()> {
    type Ask = fn(&World, &Land, &Landscape, &Path) -> Value;
    fn asked<R>(
        frame: &Rc<RefCell<Frame>>,
        ask: impl Fn(&World, &Land, &Landscape) -> R,
    ) -> Option<R> {
        let project = frame.borrow().project.clone();
        with_world(frame, |w, _| {
            let (land, of) = land_of(w, &project)?;
            Some(ask(w, &land, &of))
        })?
    }
    let native = Object::new(ctx.clone())?;
    let f = frame.clone();
    let height = move |x: f64, z: f64| -> f64 {
        asked(&f, |_, land, _| f64::from(land.ground.height(x as f32, z as f32)))
            .unwrap_or(f64::NAN)
    };
    native.set("height", Function::new(ctx.clone(), height)?)?;
    let f = frame.clone();
    let water =
        move || -> f64 { asked(&f, |_, land, _| land.water).flatten().map_or(f64::NAN, f64::from) };
    native.set("water", Function::new(ctx.clone(), water)?)?;
    let views: Ask = |_, land, _, _| {
        land.views
            .iter()
            .map(|v| {
                json!({ "name": v.name, "at": v.at, "to": v.to, "hour": v.hour, "rain": v.rain,
                    "lens": v.lens })
            })
            .collect()
    };
    let moving: Ask = |world, land, _, _| {
        let mut all: Vec<_> = world
            .query::<Rides>()
            .filter_map(|(e, r)| {
                let way = land.moving.get(r.way)?;
                let [_, half] = r.size.unwrap_or([[0.0; 3], [1.0, 1.0, 2.0]]);
                let kind = match r.kind {
                    Going::Rolls => "rolls",
                    Going::Flies => "flies",
                    Going::Floats => "floats",
                };
                let of = json!({ "id": world.stable_id(e)?.0, "piece": way.id, "kind": kind,
                "speed": r.speed, "size": half.map(|v| v * 2.0), "ready": r.size.is_some() });
                Some((r.way, of))
            })
            .collect();
        all.sort_by_key(|(way, _)| *way);
        all.into_iter().map(|(_, of)| of).collect()
    };
    let pieces: Ask = |_, land, of, project| {
        let made = land.made(project, of);
        json!({ "ready": made.all - made.missing.len(), "all": made.all, "making": made.making })
    };
    let none = json!({ "ready": 0, "all": 0, "making": 0 });
    for (name, ask, none) in
        [("views", views, json!([])), ("moving", moving, json!([])), ("pieces", pieces, none)]
    {
        let f = frame.clone();
        let call = move || -> String {
            let project = f.borrow().project.clone();
            asked(&f, |w, land, of| ask(w, land, of, &project)).unwrap_or(none.clone()).to_string()
        };
        native.set(name, Function::new(ctx.clone(), call)?)?;
    }
    ctx.globals().set("__land", native)?;
    ctx.eval::<(), _>(API)
}
