//! The script host (engine plan G2.8, §5.5): gameplay scripts run in
//! QuickJS-NG through `rquickjs` (MIT), sandboxed and deterministic.
//!
//! - **Scripts** are ES modules (`scripts/*.ts`, already turned into
//!   JavaScript by G2.9) that may export `onStart(state)` and
//!   `onUpdate(state, dt)`. Each script gets one `state` object that lives
//!   as long as the game, so a hot reload swaps the code and keeps it.
//!   They import each other, `.js` libraries and `.json` data (see [`modules`]).
//! - **The `engine` global** is the API (`engine.d.ts`, see [`dts`]):
//!   components by name as JSON values, spawning, input, time, logging,
//!   and `engine.ui` for the HUD (text, visibility, clicks; see [`UiCommand`]).
//! - **Sandbox:** a memory limit, a stack limit, a time budget per call (an
//!   endless loop stops with the file and line), and no file or network
//!   access (QuickJS's `std`/`os` modules are never loaded).
//! - **Deterministic:** `Math.random` draws from the game's seeded
//!   [`Rng`](crate::sim::Rng); `Date.now()`, `new Date()` and
//!   `performance.now()` read game time; `setTimeout`/`setInterval` run on
//!   game time, in order.

pub mod dts;
mod lamps;
mod land;
mod modules;
mod moves;
mod places;
pub mod transpile;
mod wear;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{Context, Ctx, Function, Module, Object, Runtime, Value};

use modules::Modules;
pub use modules::{Reader, project_reader};
use transpile::Js;

use crate::sim::Rng;
use crate::world::{EngineError, Entity, Registry, StableId, World};

/// Memory scripts may use (bytes).
pub const MEMORY_LIMIT: usize = 512 << 20;
/// Stack scripts may use (bytes).
pub const STACK_LIMIT: usize = 1 << 20;
/// Longest one call may run in a step. It only has to catch endless loops: a
/// slow frame is the game's own affair.
pub const CALL_BUDGET: Duration = Duration::from_secs(2);
/// Longest a script may take to load or to start: worlds are built there.
pub const START_BUDGET: Duration = Duration::from_secs(8);

/// Runs before any script: seeded randomness, game-time clocks and timers.
const PRELUDE: &str = r#"
(() => {
  const host = globalThis.__host;
  Math.random = () => host.random();
  const RealDate = Date;
  function GameDate(...args) {
    if (!new.target) return new RealDate(host.now()).toString();
    return args.length ? new RealDate(...args) : new RealDate(host.now());
  }
  GameDate.now = () => host.now();
  GameDate.UTC = RealDate.UTC;
  GameDate.parse = RealDate.parse;
  GameDate.prototype = RealDate.prototype;
  globalThis.Date = GameDate;
  globalThis.performance = { now: () => host.now() };
  let nextTimer = 1;
  const timers = new Map();
  globalThis.setTimeout = (fn, ms = 0, ...a) => { const id = nextTimer++; timers.set(id, { fn, at: host.now() + ms, every: 0, a }); return id; };
  globalThis.setInterval = (fn, ms = 0, ...a) => { const id = nextTimer++; timers.set(id, { fn, at: host.now() + ms, every: Math.max(1, ms), a }); return id; };
  globalThis.clearTimeout = globalThis.clearInterval = (id) => { timers.delete(id); };
  globalThis.__runTimers = (now) => {
    const due = [...timers.entries()].filter(([, t]) => t.at <= now).sort((x, y) => x[1].at - y[1].at || x[0] - y[0]);
    for (const [id, t] of due) {
      if (!timers.has(id)) continue;
      if (t.every) t.at += t.every; else timers.delete(id);
      t.fn(...t.a);
    }
  };
  globalThis.__scripts = {};
  delete globalThis.__host;
})();
"#;

/// What scripts touch during a call (set only while a call runs).
#[derive(Default)]
struct Frame {
    world: Option<*mut World>,
    registry: Option<*const Registry>,
    inputs: HashMap<String, f32>,
    logs: Vec<String>,
    /// The project's folder.
    project: std::path::PathBuf,
}

/// A change scripts made to the HUD (`engine.ui.*`), applied by the
/// player after the step.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCommand {
    SetText { id: String, text: String },
    SetVisible { id: String, visible: bool },
}

/// What `engine.ui` knows about the HUD.
#[derive(Default)]
struct UiState {
    /// Widget ids; `None` = not told (any id is taken).
    ids: Option<Vec<String>>,
    texts: HashMap<String, String>,
    commands: Vec<UiCommand>,
    /// Button handlers (`file#function`) to call at the next step.
    calls: Vec<String>,
}

impl UiState {
    /// An error message when `id` is not a widget.
    fn check(&self, id: &str) -> Option<String> {
        let ids = self.ids.as_ref()?;
        if ids.iter().any(|i| i == id) {
            return None;
        }
        if ids.is_empty() {
            return Some(format!(
                "engine.ui: no widget \"{id}\": this game has no HUD (add ui/hud.ui.json)"
            ));
        }
        let near = crate::world::did_you_mean(id, ids.iter().map(String::as_str));
        Some(match near.first() {
            Some(n) => format!("engine.ui: no widget \"{id}\" in the HUD; did you mean \"{n}\"?"),
            None => {
                format!("engine.ui: no widget \"{id}\" in the HUD; widgets: {}", ids.join(", "))
            }
        })
    }
}

/// `engine.ui` on top of the native calls.
const UI_API: &str = r#"
(() => {
  const n = globalThis.__ui;
  delete globalThis.__ui;
  const known = (id) => { const e = n.check(String(id)); if (e !== undefined) throw new Error(e); return String(id); };
  engine.ui = {
    setText: (id, text) => { n.setText(known(id), String(text)); },
    setVisible: (id, visible) => { n.setVisible(known(id), !!visible); },
    text: (id) => n.text(known(id)),
    clicked: (id) => engine.input("ui:" + known(id)) > 0,
  };
})();
"#;

/// The scripts of one game.
pub struct ScriptHost {
    _runtime: Runtime,
    context: Context,
    frame: Rc<RefCell<Frame>>,
    rng: Rc<RefCell<Rng>>,
    /// Game time in milliseconds.
    now_ms: Rc<Cell<f64>>,
    frame_no: Rc<Cell<u64>>,
    /// When the call in progress has to be done, and how long it had.
    until: Rc<Cell<Option<(Instant, Duration)>>>,
    modules: Modules,
    order: Vec<String>,
    ui: Rc<RefCell<UiState>>,
}

/// Where a script error happened, from the QuickJS stack ("file:line[:col]").
fn place_of(stack: &str, fallback: &str) -> String {
    for line in stack.lines() {
        let inner = line.rsplit('(').next().unwrap_or(line).trim_end_matches(')').trim();
        let inner = inner.trim_start_matches("at ").trim();
        let mut parts = inner.rsplitn(3, ':');
        let (a, b) = (parts.next(), parts.next());
        let rest = parts.next();
        match (rest, b, a) {
            (Some(file), Some(l), Some(c))
                if l.parse::<u32>().is_ok() && c.parse::<u32>().is_ok() && file.contains('/') =>
            {
                return format!("{file}:{l}:{c}");
            }
            (_, Some(file), Some(l)) if l.parse::<u32>().is_ok() && file.contains('/') => {
                let file = file.rsplit(' ').next().unwrap_or(file);
                return format!("{file}:{l}");
            }
            _ => {}
        }
    }
    fallback.to_string()
}

fn script_error(
    ctx: &Ctx<'_>,
    err: rquickjs::Error,
    file: &str,
    modules: &Modules,
    budget: Duration,
) -> EngineError {
    if !matches!(err, rquickjs::Error::Exception) {
        return EngineError::new("script_error", file, err.to_string());
    }
    let exception: Value = ctx.catch();
    // What could not be imported says more than the exception made of it.
    if let Some(e) = modules.take_error() {
        return e;
    }
    let (message, stack) = match exception.as_object() {
        Some(o) => (
            o.get::<_, String>("message").unwrap_or_else(|_| "an error was thrown".into()),
            o.get::<_, String>("stack").unwrap_or_default(),
        ),
        None => (format!("{exception:?}"), String::new()),
    };
    let location = modules.place(&place_of(&stack, file));
    let interrupted = message.contains("interrupted");
    let (message, fix) = if interrupted {
        (
            format!(
                "The script ran longer than {} seconds in one call (an endless loop?).",
                budget.as_secs()
            ),
            "Make sure every loop ends; spread long work over several frames.".to_string(),
        )
    } else if message.contains("out of memory") {
        (
            format!("The script used more than {} MB.", MEMORY_LIMIT >> 20),
            "Keep fewer or smaller objects alive.".to_string(),
        )
    } else {
        (message, "Fix the script at that line; it reloads when saved.".to_string())
    };
    EngineError::new("script_error", location, message).fix(fix)
}

impl ScriptHost {
    /// A fresh host with the game's seed.
    pub fn new(seed: u64) -> Result<Self, EngineError> {
        let fail = |e: rquickjs::Error| EngineError::new("script_host", "QuickJS", e.to_string());
        let runtime = Runtime::new().map_err(fail)?;
        runtime.set_memory_limit(MEMORY_LIMIT);
        runtime.set_max_stack_size(STACK_LIMIT);
        let until: Rc<Cell<Option<(Instant, Duration)>>> = Rc::new(Cell::new(None));
        let modules = Modules::default();
        runtime.set_loader(modules.clone(), modules.clone());
        {
            let until = until.clone();
            runtime.set_interrupt_handler(Some(Box::new(move || {
                until.get().is_some_and(|(end, _)| Instant::now() > end)
            })));
        }
        let context = Context::full(&runtime).map_err(fail)?;
        let host = Self {
            _runtime: runtime,
            context,
            frame: Rc::new(RefCell::new(Frame::default())),
            rng: Rc::new(RefCell::new(Rng::new(seed))),
            now_ms: Rc::new(Cell::new(0.0)),
            frame_no: Rc::new(Cell::new(0)),
            until,
            modules,
            order: Vec::new(),
            ui: Rc::new(RefCell::new(UiState::default())),
        };
        host.install().map_err(fail)?;
        Ok(host)
    }

    /// The `engine` API and the prelude.
    fn install(&self) -> rquickjs::Result<()> {
        let frame = self.frame.clone();
        let rng = self.rng.clone();
        let now = self.now_ms.clone();
        let frame_no = self.frame_no.clone();
        let ui = self.ui.clone();
        self.context.with(|ctx| {
            let host = Object::new(ctx.clone())?;
            let r = rng.clone();
            host.set("random", Function::new(ctx.clone(), move || r.borrow_mut().next_f64())?)?;
            let n = now.clone();
            host.set("now", Function::new(ctx.clone(), move || n.get())?)?;
            ctx.globals().set("__host", host)?;
            let engine = Object::new(ctx.clone())?;
            let f = frame.clone();
            engine.set(
                "get",
                Function::new(ctx.clone(), move |id: f64, component: String| -> Option<String> {
                    with_world(&f, |w, reg| {
                        let e = w.entity(StableId(id as u64))?;
                        reg.get_json(w, e, &component).map(|v| v.to_string())
                    })
                    .flatten()
                })?,
            )?;
            let f = frame.clone();
            engine.set(
                "set",
                Function::new(ctx.clone(), move |id: f64, component: String, json: String| -> bool {
                    with_world(&f, |w, reg| {
                        let Some(e) = w.entity(StableId(id as u64)) else { return false };
                        let Ok(value) = serde_json::from_str(&json) else { return false };
                        reg.set_json(w, e, &component, &value).is_ok()
                    })
                    .unwrap_or(false)
                })?,
            )?;
            let f = frame.clone();
            engine.set(
                "spawn",
                Function::new(ctx.clone(), move |name: Option<String>| -> f64 {
                    with_world(&f, |w, _| {
                        let e = w.spawn();
                        if let Some(n) = name {
                            w.insert(e, crate::world::Name(n));
                        }
                        w.stable_id(e).map_or(0.0, |s| s.0 as f64)
                    })
                    .unwrap_or(0.0)
                })?,
            )?;
            let f = frame.clone();
            engine.set(
                "despawn",
                Function::new(ctx.clone(), move |id: f64| -> bool {
                    with_world(&f, |w, _| w.entity(StableId(id as u64)).is_some_and(|e| w.despawn(e))).unwrap_or(false)
                })?,
            )?;
            let f = frame.clone();
            engine.set(
                "find",
                Function::new(ctx.clone(), move |name: String| -> Option<f64> {
                    with_world(&f, |w, _| {
                        let found: Option<Entity> = w
                            .query::<crate::world::Name>()
                            .filter(|(_, n)| n.0 == name)
                            .map(|(e, _)| e)
                            .min_by_key(|e| w.stable_id(*e));
                        found.and_then(|e| w.stable_id(e)).map(|s| s.0 as f64)
                    })
                    .flatten()
                })?,
            )?;
            let f = frame.clone();
            engine.set(
                "input",
                Function::new(ctx.clone(), move |action: String| -> f64 {
                    f64::from(f.borrow().inputs.get(&action).copied().unwrap_or(0.0))
                })?,
            )?;
            let f = frame.clone();
            engine.set("log", Function::new(ctx.clone(), move |text: String| f.borrow_mut().logs.push(text))?)?;
            let n = now.clone();
            engine.set("time", Function::new(ctx.clone(), move || n.get() / 1000.0)?)?;
            let born = Instant::now();
            engine.set(
                "clock",
                Function::new(ctx.clone(), move || born.elapsed().as_secs_f64() * 1e3)?,
            )?;
            let fr = frame_no.clone();
            engine.set("frame", Function::new(ctx.clone(), move || fr.get() as f64)?)?;
            ctx.globals().set("engine", engine)?;
            // Component values cross as JSON text; scripts see plain objects.
            ctx.eval::<(), _>(
                r#"(() => { const g = engine.get, s = engine.set;
                     engine.get = (id, c) => { const t = g(id, c); return t === undefined ? undefined : JSON.parse(t); };
                     engine.set = (id, c, v) => s(id, c, JSON.stringify(v)); })();"#,
            )?;
            let native = Object::new(ctx.clone())?;
            let u = ui.clone();
            native.set("check", Function::new(ctx.clone(), move |id: String| u.borrow().check(&id))?)?;
            let u = ui.clone();
            native.set(
                "setText",
                Function::new(ctx.clone(), move |id: String, text: String| {
                    let mut u = u.borrow_mut();
                    u.texts.insert(id.clone(), text.clone());
                    u.commands.push(UiCommand::SetText { id, text });
                })?,
            )?;
            let u = ui.clone();
            native.set(
                "setVisible",
                Function::new(ctx.clone(), move |id: String, visible: bool| {
                    u.borrow_mut().commands.push(UiCommand::SetVisible { id, visible });
                })?,
            )?;
            let u = ui.clone();
            native.set(
                "text",
                Function::new(ctx.clone(), move |id: String| -> String {
                    u.borrow().texts.get(&id).cloned().unwrap_or_default()
                })?,
            )?;
            ctx.globals().set("__ui", native)?;
            ctx.eval::<(), _>(UI_API)?;
            wear::install(&ctx, &frame)?;
            lamps::install(&ctx, &frame)?;
            moves::install(&ctx, &frame)?;
            land::install(&ctx, &frame)?;
            places::install(&ctx, &frame)?;
            ctx.eval::<(), _>(PRELUDE)?;
            Ok(())
        })
    }

    /// Where imported files come from; without it scripts import only each other.
    pub fn read_with(&mut self, reader: Reader) {
        self.modules.set_reader(reader);
    }

    /// Runs `f` within a time budget; what goes wrong is told by its place.
    fn call<R>(
        &self,
        budget: Duration,
        file: &str,
        f: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<R>,
    ) -> Result<R, EngineError> {
        self.until.set(Some((Instant::now() + budget, budget)));
        let r = self.context.with(|ctx| {
            f(&ctx).map_err(|e| {
                let budget = self.until.take().map_or(budget, |(_, b)| b);
                script_error(&ctx, e, file, &self.modules, budget)
            })
        });
        self.until.set(None);
        r
    }

    /// Loads (or reloads) a script from its JavaScript text. A reload
    /// replaces the code and keeps the script's `state`.
    pub fn load(&mut self, file: &str, source: &str) -> Result<(), EngineError> {
        self.load_js(file, Js::plain(source))
    }

    /// Loads (or reloads) a script; those that import it run again with it.
    pub fn load_js(&mut self, file: &str, js: Js) -> Result<(), EngineError> {
        let again = self.order.iter().any(|f| f == file);
        let (_, users) = self.modules.put(file, js, again);
        self.run_module(file)?;
        if !again {
            self.order.push(file.to_string());
        }
        for user in self.order.clone() {
            if users.contains(&user) {
                self.run_module(&user)?;
            }
        }
        Ok(())
    }

    fn run_module(&self, file: &str) -> Result<(), EngineError> {
        let Some(module) = self.modules.name(file) else { return Ok(()) };
        self.call(START_BUDGET, file, |ctx| {
            let ns: Object = Module::import(ctx, module)?.finish()?;
            let scripts: Object = ctx.globals().get("__scripts")?;
            let entry: Object = match scripts.get::<_, Option<Object>>(file)? {
                Some(e) => e,
                None => {
                    let e = Object::new(ctx.clone())?;
                    e.set("state", Object::new(ctx.clone())?)?;
                    e.set("started", false)?;
                    e
                }
            };
            entry.set("exports", ns)?;
            scripts.set(file, entry)
        })
    }

    /// One fixed step: runs due timers, `onStart` for scripts that have not
    /// started, then every script's `onUpdate(state, dt)`, in load order.
    /// Returns the log lines scripts wrote; stops at the first error.
    pub fn update(
        &mut self,
        world: &mut World,
        registry: &Registry,
        inputs: &HashMap<String, f32>,
        dt: f32,
    ) -> Result<Vec<String>, EngineError> {
        {
            let mut f = self.frame.borrow_mut();
            f.world = Some(world as *mut World);
            f.registry = Some(registry as *const Registry);
            f.inputs = inputs.clone();
            f.logs.clear();
        }
        self.frame_no.set(self.frame_no.get() + 1);
        self.now_ms.set(self.now_ms.get() + f64::from(dt) * 1000.0);
        let order = self.order.clone();
        let now = self.now_ms.get();
        let result = (|| -> Result<(), EngineError> {
            self.call_global("__runTimers", now, "(timers)")?;
            let calls = std::mem::take(&mut self.ui.borrow_mut().calls);
            for target in &calls {
                self.call_handler(target)?;
            }
            for file in &order {
                self.call_script(file, dt)?;
            }
            Ok(())
        })();
        let logs = {
            let mut f = self.frame.borrow_mut();
            f.world = None;
            f.registry = None;
            std::mem::take(&mut f.logs)
        };
        result.map(|()| logs)
    }

    fn call_global(&self, name: &str, arg: f64, file: &str) -> Result<(), EngineError> {
        self.call(CALL_BUDGET, file, |ctx| {
            let f: Function = ctx.globals().get(name)?;
            f.call::<_, ()>((arg,))
        })
    }

    fn call_script(&self, file: &str, dt: f32) -> Result<(), EngineError> {
        let until = self.until.clone();
        self.call(CALL_BUDGET, file, |ctx| {
            let scripts: Object = ctx.globals().get("__scripts")?;
            let entry: Object = scripts.get(file)?;
            let exports: Object = entry.get("exports")?;
            let state: Object = entry.get("state")?;
            if !entry.get::<_, bool>("started")? {
                entry.set("started", true)?;
                if let Some(start) = exports.get::<_, Option<Function>>("onStart")? {
                    until.set(Some((Instant::now() + START_BUDGET, START_BUDGET)));
                    start.call::<_, ()>((state.clone(),))?;
                    until.set(Some((Instant::now() + CALL_BUDGET, CALL_BUDGET)));
                }
            }
            if let Some(update) = exports.get::<_, Option<Function>>("onUpdate")? {
                update.call::<_, ()>((state, f64::from(dt)))?;
            }
            Ok(())
        })
    }

    /// Where the project's files are: `engine.land` reads its world there.
    pub fn set_project(&mut self, project: &std::path::Path) {
        self.frame.borrow_mut().project = project.to_path_buf();
    }

    /// Tells `engine.ui` the HUD's widgets as (id, text); scripts may then
    /// use only these ids. Without a HUD, pass none: every `engine.ui`
    /// call then explains that the game has no HUD.
    pub fn set_ui(&mut self, widgets: Vec<(String, String)>) {
        let mut u = self.ui.borrow_mut();
        u.ids = Some(widgets.iter().map(|(id, _)| id.clone()).collect());
        u.texts = widgets.into_iter().collect();
    }

    /// A widget's text changed outside `engine.ui` (the `ui-text` component).
    pub fn note_ui_text(&mut self, id: &str, text: &str) {
        self.ui.borrow_mut().texts.insert(id.to_string(), text.to_string());
    }

    /// The HUD changes scripts made since the last call, in order.
    pub fn take_ui(&mut self) -> Vec<UiCommand> {
        std::mem::take(&mut self.ui.borrow_mut().commands)
    }

    /// A button's `on_click` (`scripts/file.ts#function`) to call at the
    /// start of the next step, with the script's `state`.
    pub fn queue_call(&mut self, target: &str) {
        self.ui.borrow_mut().calls.push(target.to_string());
    }

    fn call_handler(&self, target: &str) -> Result<(), EngineError> {
        let (file, name) = target.split_once('#').unwrap_or((target, ""));
        if !self.order.iter().any(|f| f == file) {
            let near = crate::world::did_you_mean(file, self.order.iter().map(String::as_str));
            let fix = match near.first() {
                Some(n) => format!("Did you mean {n}#{name}?"),
                None => "Point on_click at a loaded script as scripts/<file>.ts#<function>.".into(),
            };
            return Err(EngineError::new(
                "ui_handler",
                target,
                format!("The button's on_click names {file}, which is not a loaded script."),
            )
            .fix(fix));
        }
        let r = self.call(CALL_BUDGET, file, |ctx| {
            let scripts: Object = ctx.globals().get("__scripts")?;
            let entry: Object = scripts.get(file)?;
            let exports: Object = entry.get("exports")?;
            let state: Object = entry.get("state")?;
            let Some(f) = exports.get::<_, Option<Function>>(name)? else { return Ok(false) };
            f.call::<_, ()>((state,))?;
            Ok(true)
        });
        if !r? {
            return Err(EngineError::new(
                "ui_handler",
                target,
                format!("{file} does not export a function \"{name}\" for the button's on_click."),
            )
            .fix(format!("Add `export function {name}(state) {{ … }}` to {file}.")));
        }
        Ok(())
    }

    /// Scripts loaded, in order.
    pub fn files(&self) -> &[String] {
        &self.order
    }

    /// Reads export `name` of the loaded module `file` as JSON: a value as
    /// it is, a function called with no arguments (with the world readable
    /// through `engine.*`). `None` when there is no such export.
    pub fn export_json(
        &mut self,
        world: &mut World,
        registry: &Registry,
        file: &str,
        name: &str,
    ) -> Result<Option<serde_json::Value>, EngineError> {
        {
            let mut f = self.frame.borrow_mut();
            f.world = Some(world as *mut World);
            f.registry = Some(registry as *const Registry);
            f.logs.clear();
        }
        let r = self.call(START_BUDGET, file, |ctx| {
            let scripts: Object = ctx.globals().get("__scripts")?;
            let Some(entry) = scripts.get::<_, Option<Object>>(file)? else { return Ok(None) };
            let exports: Object = entry.get("exports")?;
            let value: Value = exports.get(name)?;
            if value.is_undefined() {
                return Ok(None);
            }
            let value = match value.as_function() {
                Some(f) => f.call::<_, Value>(())?,
                None => value,
            };
            ctx.json_stringify(value)?.map(|s| s.to_string()).transpose()
        });
        {
            let mut f = self.frame.borrow_mut();
            f.world = None;
            f.registry = None;
        }
        match r? {
            None => Ok(None),
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| EngineError::new("script_error", file, format!("export {name}: {e}"))),
        }
    }
}

/// Runs `f` with the world and registry of the call in progress.
fn with_world<R>(
    frame: &Rc<RefCell<Frame>>,
    f: impl FnOnce(&mut World, &Registry) -> R,
) -> Option<R> {
    let (w, r) = {
        let fr = frame.borrow();
        (fr.world?, fr.registry?)
    };
    // SAFETY: the pointers are set only inside `ScriptHost::update`, which
    // holds `&mut World` and `&Registry` for the whole call and clears them
    // before returning; scripts run on this thread only, one call at a time.
    unsafe { Some(f(&mut *w, &*r)) }
}

#[cfg(test)]
mod tests;
