//! The game tools agents use (engine plan G2.18), on Bhippi's MCP server:
//! status, docs, the plan, the project, scenes, running and observing.
//!
//! Every tool works on the folder of the chat that calls it and answers in
//! the §6.2 shape: `{ "ok": true, … }` or `{ "ok": false, "error": … }`
//! with what is wrong, where, what was meant and how to fix it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bhippi_engine::control::{Command, Event, Mode, Query};
use bhippi_engine::files::kinds::{PlanFile, Status};
use bhippi_engine::files::{Migrations, validate_project};
use bhippi_engine::world::{EngineError, load_scene};
use bhippi_mcp::rpc::{Caller, ToolOutput, ToolSet, tool_def as tool};
use serde_json::{Value, json};

use crate::plan::{Actor, Ledger};
use crate::{PlayerHost, PlayerOptions};

/// Standing guidance for chats that have the game tools (G2.22 makes it full).
pub const GUIDANCE: &str = crate::guidance::SHORT;

/// What the tools need from the app.
pub struct GameTools {
    /// The folder the chat works in.
    folder_of: Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>,
    /// How to start a headless player (the app starts itself with `--player`).
    player: Arc<dyn Fn() -> PlayerOptions + Send + Sync>,
}

const NAMES: [&str; 14] = [
    "game_status",
    "engine_docs",
    "game_plan_write",
    "game_plan_read",
    "game_plan_set",
    "game_project_create",
    "game_validate",
    "scene_read",
    "scene_add_entity",
    "scene_set_component",
    "scene_remove_entity",
    "game_run",
    "game_screenshot",
    "game_components",
];

fn ok(v: Value) -> ToolOutput {
    let mut v = v;
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    ToolOutput::text(serde_json::to_string_pretty(&v).unwrap_or_default())
}

fn fail(e: EngineError) -> ToolOutput {
    ToolOutput::error(serde_json::to_string_pretty(&e.to_json()).unwrap_or_default())
}

fn need<'a>(args: &'a Value, key: &str) -> Result<&'a Value, EngineError> {
    args.get(key)
        .ok_or_else(|| EngineError::new("missing_argument", key, format!("`{key}` is required.")))
}

fn need_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, EngineError> {
    need(args, key)?
        .as_str()
        .ok_or_else(|| EngineError::new("bad_argument", key, format!("`{key}` must be text.")))
}

/// A project-relative path that stays inside the project.
fn inside(root: &Path, rel: &str) -> Result<PathBuf, EngineError> {
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/') || rel.contains(':') || rel.split('/').any(|p| p == "..") {
        return Err(EngineError::new(
            "bad_path",
            rel,
            "Paths are relative to the project and stay inside it.",
        )
        .fix("Use a path like scenes/main.scene.json."));
    }
    Ok(root.join(rel))
}

impl GameTools {
    pub fn new(
        folder_of: Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>,
        player: Arc<dyn Fn() -> PlayerOptions + Send + Sync>,
    ) -> Self {
        Self { folder_of, player }
    }

    fn root(&self, caller: &Caller) -> Result<PathBuf, EngineError> {
        caller.chat_id.as_deref().and_then(|c| (self.folder_of)(c)).ok_or_else(|| {
            EngineError::new("no_folder", "", "This chat has no project folder.")
                .fix("Open the chat inside a project.")
        })
    }

    fn definitions() -> Vec<Value> {
        let s = |d: &str| json!({ "type": "string", "description": d });
        vec![
            tool(
                "game_status",
                "The game in this chat's folder: whether there is one, the plan's progress, validator problems and the next step. Call first.",
                json!({}),
                &[],
            ),
            tool(
                "engine_docs",
                "The engine's reference: `topic` is a component name (its JSON schema), `components` (all of them), `files` (project layout), `scripts` (the script API), or `recipes`. Read before writing files.",
                json!({ "topic": s("What to read; empty for the index.") }),
                &[],
            ),
            tool(
                "game_plan_write",
                "Writes plan.json (and PLAN.md) from a full plan: summary, size S/M/L, requirements G-R1…, content, art, structure, budgets, phases with tasks and tests, open questions. Statuses start at todo; nothing can be written as passed.",
                json!({ "plan": { "type": "object", "description": "The plan, as engine_docs topic `plan` describes." } }),
                &["plan"],
            ),
            tool(
                "game_plan_read",
                "plan.json with every status, plus its gaps (requirements with no phase or no test, open questions).",
                json!({}),
                &[],
            ),
            tool(
                "game_plan_set",
                "Sets one requirement, phase or task to todo, doing, done, blocked or needs_clarification. Only the engine's checks set passed; test results come from game_test.",
                json!({ "id": s("G-R1, a phase, task or test id"), "status": s("todo, doing, done, blocked, needs_clarification") }),
                &["id", "status"],
            ),
            tool(
                "game_project_create",
                "Makes game.json, the folders and an empty start scene (camera, light, sky for 3D; a 2D camera for 2D) in this chat's folder.",
                json!({ "name": s("The game's name"), "dimension": s("2d or 3d") }),
                &["name", "dimension"],
            ),
            tool(
                "game_validate",
                "Checks the whole project: structure, names, schemas, references, unused assets. Fix every error before running.",
                json!({}),
                &[],
            ),
            tool(
                "scene_read",
                "A scene file as JSON.",
                json!({ "file": s("scenes/main.scene.json") }),
                &["file"],
            ),
            tool(
                "scene_add_entity",
                "Adds an entity to a scene with its components (see engine_docs). Checked before it is written.",
                json!({ "file": s("The scene file"), "name": s("Lowercase, hyphenated"), "parent": s("The parent's name (optional)"), "components": { "type": "object" } }),
                &["file", "name"],
            ),
            tool(
                "scene_set_component",
                "Sets (or with null removes) one component of an entity, found by name or id. Checked before it is written.",
                json!({ "file": s("The scene file"), "entity": s("Name or id"), "component": s("Component name"), "value": { "description": "The component's JSON, or null to remove it" } }),
                &["file", "entity", "component"],
            ),
            tool(
                "scene_remove_entity",
                "Removes an entity and its children from a scene.",
                json!({ "file": s("The scene file"), "entity": s("Name or id") }),
                &["file", "entity"],
            ),
            tool(
                "game_run",
                "Runs the game headless for `frames` fixed steps (60 a second) with optional input, and reports logs, errors, the final frame and state hash, and the components of the `watch`ed entities. Same seed and input give the same result.",
                json!({
                    "frames": { "type": "integer", "description": "Steps to run (at most 36000)" },
                    "seed": { "type": "integer" },
                    "inputs": { "type": "array", "description": "[{ frame, action, value }]: input actions at frames", "items": { "type": "object" } },
                    "watch": { "type": "array", "items": { "type": "string" }, "description": "Entity names to report" }
                }),
                &["frames"],
            ),
            tool(
                "game_screenshot",
                "A picture of the game after `frames` steps (default 1), as the player would draw it.",
                json!({ "frames": { "type": "integer" }, "width": { "type": "integer" }, "height": { "type": "integer" } }),
                &[],
            ),
            tool(
                "game_components",
                "Every component name the engine knows, with one line each.",
                json!({}),
                &[],
            ),
        ]
    }

    fn run(&self, caller: &Caller, name: &str, args: &Value) -> Result<ToolOutput, EngineError> {
        let root = self.root(caller)?;
        match name {
            "game_status" => Ok(ok(status(&root))),
            "engine_docs" => Ok(ToolOutput::text(crate::docs::topic(
                args.get("topic").and_then(Value::as_str).unwrap_or(""),
            ))),
            "game_components" => Ok(ToolOutput::text(crate::docs::topic("components"))),
            "game_plan_write" => {
                let plan: PlanFile =
                    serde_json::from_value(need(args, "plan")?.clone()).map_err(|e| {
                        EngineError::new("bad_plan", "plan", e.to_string())
                            .fix("Follow engine_docs topic `plan`.")
                    })?;
                let l = Ledger::write(&root, plan)?;
                let gaps: Vec<String> = l.problems().into_iter().map(|p| p.text).collect();
                Ok(ok(
                    json!({ "written": ["plan.json", "PLAN.md"], "gaps": gaps, "approved": l.plan.approved }),
                ))
            }
            "game_plan_read" => {
                let l = Ledger::load(&root)?;
                let gaps: Vec<String> = l.problems().into_iter().map(|p| p.text).collect();
                Ok(ok(json!({ "plan": l.plan, "gaps": gaps })))
            }
            "game_plan_set" => {
                let mut l = Ledger::load(&root)?;
                let status: Status = serde_json::from_value(json!(need_str(args, "status")?))
                    .map_err(|_| {
                        EngineError::new("bad_status", "status", "Not a status.").suggest(vec![
                            "todo".into(),
                            "doing".into(),
                            "done".into(),
                            "blocked".into(),
                            "needs_clarification".into(),
                        ])
                    })?;
                let id = need_str(args, "id")?;
                l.set_status(id, status, Actor::Agent)?;
                Ok(ok(json!({ "id": id, "status": status })))
            }
            "game_project_create" => {
                let made = crate::project::create(
                    &root,
                    need_str(args, "name")?,
                    need_str(args, "dimension")?,
                )?;
                Ok(ok(json!({ "written": made })))
            }
            "game_validate" => {
                let report =
                    validate_project(&root, &bhippi_engine::registry(), &Migrations::new());
                Ok(ok(
                    json!({ "clean": report.is_clean(), "files": report.files, "errors": report.errors }),
                ))
            }
            "scene_read" => {
                let file = need_str(args, "file")?;
                let text = std::fs::read_to_string(inside(&root, file)?)
                    .map_err(|e| EngineError::new("read_failed", file, e.to_string()))?;
                Ok(ToolOutput::text(text))
            }
            "scene_add_entity" | "scene_set_component" | "scene_remove_entity" => {
                let file = need_str(args, "file")?;
                let written =
                    crate::project::edit_scene(&root, &inside(&root, file)?, file, name, args)?;
                Ok(ok(json!({ "file": file, "entities": written })))
            }
            "game_run" => self.game_run(&root, args),
            "game_screenshot" => self.screenshot(&root, args),
            _ => Err(EngineError::new("unknown_tool", name, "No such game tool.")),
        }
    }

    fn start(&self, root: &Path, seed: u64) -> Result<PlayerHost, EngineError> {
        let mut options = (self.player)();
        options.mode = Mode::Headless;
        let mut host = PlayerHost::spawn(options)?;
        match host.request(
            Command::Load { project: root.to_path_buf(), seed: Some(seed) },
            Duration::from_secs(30),
        ) {
            Some(Event::Error { error }) => {
                host.quit();
                Err(error)
            }
            Some(_) => Ok(host),
            None => {
                host.quit();
                Err(EngineError::new(
                    "player_silent",
                    "",
                    "The player did not answer the load in 30 s.",
                ))
            }
        }
    }

    fn game_run(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(60).min(36_000);
        let seed = args.get("seed").and_then(Value::as_u64).unwrap_or(1);
        let mut inputs: Vec<(u64, String, f32)> = args
            .get("inputs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|i| {
                        Some((
                            i.get("frame")?.as_u64()?,
                            i.get("action")?.as_str()?.to_string(),
                            i.get("value").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        inputs.sort_by_key(|i| i.0);
        let mut host = self.start(root, seed)?;
        let mut logs = Vec::new();
        let mut errors = Vec::new();
        let mut at = 0u64;
        let mut last_state = json!(null);
        // Step to each input's frame, send it, go on; then to the end.
        let mut marks: Vec<u64> = inputs.iter().map(|i| i.0.min(frames)).collect();
        marks.push(frames);
        let mut next_input = 0;
        for mark in marks {
            while next_input < inputs.len() && inputs[next_input].0 <= at {
                let (_, action, value) = inputs[next_input].clone();
                host.send(Command::Input { action, value })?;
                next_input += 1;
            }
            if mark > at {
                host.send(Command::Step { frames: mark - at })?;
                loop {
                    match host.recv(Duration::from_secs(120)) {
                        Some(Event::State { frame, hash, .. }) => {
                            last_state = json!({ "frame": frame, "hash": hash });
                            break;
                        }
                        Some(Event::Log { text }) => logs.push(text),
                        Some(Event::Error { error }) => {
                            errors.push(error);
                            break;
                        }
                        Some(_) => {}
                        None => {
                            host.quit();
                            return Err(EngineError::new(
                                "run_timeout",
                                "game_run",
                                "The game did not answer in 2 minutes.",
                            )
                            .fix("Look for an endless loop in a script."));
                        }
                    }
                }
                at = mark;
                if !errors.is_empty() {
                    break;
                }
            }
        }
        let watch: Vec<String> = args
            .get("watch")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let mut watched = serde_json::Map::new();
        if !watch.is_empty()
            && let Some(Event::Scene { text }) =
                host.request(Command::Query { what: Query::Scene }, Duration::from_secs(30))
            && let Ok(doc) = serde_json::from_str::<Value>(&text)
        {
            for e in doc.get("entities").and_then(Value::as_array).into_iter().flatten() {
                if let Some(n) = e.get("name").and_then(Value::as_str)
                    && watch.iter().any(|w| w == n)
                {
                    watched
                        .insert(n.to_string(), e.get("components").cloned().unwrap_or(json!({})));
                }
            }
            for w in &watch {
                if !watched.contains_key(w) {
                    watched.insert(w.clone(), json!(null));
                }
            }
        }
        host.quit();
        let logs_total = logs.len();
        if logs.len() > 200 {
            logs.drain(..logs.len() - 200);
        }
        Ok(ok(json!({
            "state": last_state,
            "logs": logs,
            "logs_total": logs_total,
            "errors": errors,
            "watch": watched,
        })))
    }

    fn screenshot(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(1).min(36_000);
        let (w, h) = (
            args.get("width").and_then(Value::as_u64).unwrap_or(960).clamp(64, 1920) as u32,
            args.get("height").and_then(Value::as_u64).unwrap_or(540).clamp(64, 1080) as u32,
        );
        let mut host = self.start(root, 1)?;
        if frames > 0 {
            host.send(Command::Step { frames })?;
            loop {
                match host.recv(Duration::from_secs(120)) {
                    Some(Event::State { .. }) => break,
                    Some(Event::Error { error }) => {
                        host.quit();
                        return Err(error);
                    }
                    Some(_) => {}
                    None => {
                        host.quit();
                        return Err(EngineError::new(
                            "run_timeout",
                            "game_screenshot",
                            "The game did not answer in 2 minutes.",
                        ));
                    }
                }
            }
        }
        let scene = host.request(Command::Query { what: Query::Scene }, Duration::from_secs(30));
        host.quit();
        let Some(Event::Scene { text }) = scene else {
            return Err(EngineError::new("no_scene", "", "The player sent no scene."));
        };
        let world = load_scene(&text, &bhippi_engine::registry(), "(running)")?;
        let mut renderer = bhippi_engine::render::GameRenderer::new(root)
            .map_err(|e| EngineError::new("no_renderer", "", e))?;
        let frame = renderer
            .render(&world, &[], &[], w, h)
            .map_err(|e| EngineError::new("render_failed", "", e))?;
        let mut rgba = frame.bgra;
        for px in rgba.chunks_mut(4) {
            px.swap(0, 2);
        }
        let mut png = Vec::new();
        image::RgbaImage::from_raw(w, h, rgba)
            .ok_or_else(|| EngineError::new("render_failed", "", "bad frame size"))?
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| EngineError::new("render_failed", "", e.to_string()))?;
        use base64::Engine as _;
        let mut out = ToolOutput::text(format!(
            "The game after {frames} frames ({w} × {h}). Problems: {:?}",
            renderer.errors
        ));
        out.content.push(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(&png), "mimeType": "image/png" }));
        Ok(out)
    }
}

/// `game_status`: what is there and what to do next.
fn status(root: &Path) -> Value {
    let has_game = root.join("game.json").is_file();
    if !has_game {
        return json!({ "game": false, "next": "Write the plan with game_plan_write, then game_project_create." });
    }
    let report = validate_project(root, &bhippi_engine::registry(), &Migrations::new());
    let plan = Ledger::load(root).ok();
    let (passed, total) = plan.as_ref().map_or((0, 0), |l| crate::plan::progress(&l.plan));
    let next = if plan.is_none() {
        "Write the plan with game_plan_write before building."
    } else if !report.errors.is_empty() {
        "Fix the validator errors (game_validate)."
    } else if plan.as_ref().is_some_and(|l| {
        !l.plan.approved && l.plan.size != bhippi_engine::files::kinds::PlanSize::S
    }) {
        "Show the plan to the user and wait for approval."
    } else {
        "Work on the current phase's next task; check it with game_run."
    };
    json!({
        "game": true,
        "plan": plan.is_some(),
        "requirements_passed": passed,
        "requirements": total,
        "validator_errors": report.errors.len(),
        "next": next,
    })
}

impl ToolSet for GameTools {
    fn list(&self, _caller: &Caller) -> Vec<Value> {
        Self::definitions()
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        if !NAMES.contains(&name) {
            return None;
        }
        Some(match self.run(caller, name, args) {
            Ok(out) => out,
            Err(e) => fail(e),
        })
    }

    /// The full rules in a game's folder; elsewhere one line, so coding
    /// chats are not burdened with game rules.
    fn instructions(&self, caller: &Caller) -> Option<String> {
        let in_game = self.root(caller).is_ok_and(|r| {
            r.join("game.json").is_file() || r.join(crate::plan::PLAN_JSON).is_file()
        });
        Some(if in_game { GUIDANCE.to_string() } else { crate::guidance::ONE_LINE.to_string() })
    }
}
