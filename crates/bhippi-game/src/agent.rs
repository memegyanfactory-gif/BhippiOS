//! The game tools agents use (engine plan G2.18), on Bhippi's MCP server:
//! status, docs, the plan, the project, scenes, running and observing.
//!
//! Every tool works on the folder of the chat that calls it and answers in
//! the §6.2 shape: `{ "ok": true, … }` or `{ "ok": false, "error": … }`
//! with what is wrong, where, what was meant and how to fix it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use bhippi_engine::control::{Command, Event, Mode, Query};
use bhippi_engine::files::kinds::{PlanFile, Status};
use bhippi_engine::files::{Migrations, validate_project};
use bhippi_engine::world::{EngineError, did_you_mean, load_scene};
pub use bhippi_mcp::rpc::{Caller, ToolSet};
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use serde_json::{Value, json};

use crate::plan::{Actor, Ledger};
use crate::{PlayerHost, PlayerOptions};

/// Standing guidance for chats that have the game tools (G2.22 makes it full).
pub const GUIDANCE: &str = crate::guidance::SHORT;

/// The folder a chat works in, by chat id.
pub type FolderOf = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;
/// How to start a player.
pub type PlayerFactory = Arc<dyn Fn() -> PlayerOptions + Send + Sync>;

/// What the tools need from the app.
pub struct GameTools {
    blender: Option<bhippi_mcp::AppTools>,
    /// The folder the chat works in.
    folder_of: FolderOf,
    /// How to start a headless player (the app starts itself with `--player`).
    player: PlayerFactory,
    /// The QA level from Settings (0–2); 1 until the app sets it.
    qa_level: Arc<dyn Fn() -> u32 + Send + Sync>,
    /// Whether a chat's quality pass is on (the composer's QP button): the
    /// gate is Thorough (level 2) for that chat (§7.6).
    chat_qp: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Starts a read-only reviewer sub-chat under a chat with a brief;
    /// returns the reviewer's chat id (QA level 2, G2.28).
    reviewer: Option<Reviewer>,
    /// Starts a chat on a provider that can make pictures (G3.39).
    image_maker: Option<ImageMaker>,
    /// Reviewer chats and what they review: (project folder, phase).
    reviewing: std::sync::Mutex<std::collections::HashMap<String, (PathBuf, String)>>,
    /// Unattended benchmark runs (GameBench): `game_approve` stands in for
    /// the absent user. Never in the app.
    unattended: bool,
    /// `graph_run` and `graph_inspect`, with the last graph's kept results.
    graphs: crate::graph_tools::GraphTools,
    /// `model_run`, `paint_run`, `asset_inspect` and `asset_render`.
    assets: crate::asset_tools::AssetTools,
    /// `draw_run`.
    drawings: crate::draw_tools::DrawTools,
    /// Shows the user a visual round and waits for the answer (QA level 3).
    ask_round: Option<crate::rounds::AskRound>,
    /// The user's own library, for every project.
    library: Option<PathBuf>,
    /// The games found in each chat's folder.
    games: std::sync::Mutex<std::collections::HashMap<String, Games>>,
    /// Whether the chat's model can see pictures.
    sees: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// What the Game pane shows of the game in a folder, in one line; `None`
    /// while it does not have that game open.
    user_sees: UserView,
}

/// What the user sees of the game in a folder, in one line.
pub type UserView = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

/// The games in a chat's folder, as last looked for.
#[derive(Default)]
struct Games {
    seen: Option<(Instant, Vec<PathBuf>)>,
    /// The one the chat works on when there are several, from its folder on.
    picked: Option<String>,
}

/// How long the games found in a folder are taken as they were.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// What a tool run by the player left: the player still has the game open.
struct Played {
    host: PlayerHost,
    state: Value,
    logs: Vec<String>,
    errors: Vec<EngineError>,
}

/// Starts a chat that makes a picture: (parent chat id, provider, brief) →
/// the new chat's id. Fails when that provider is not installed or signed in.
pub type ImageMaker = Arc<dyn Fn(&str, &str, String) -> Result<String, String> + Send + Sync>;

/// Providers whose agents can make pictures themselves, in the order tried.
/// Codex has an image tool of its own; no other adapter reports one today.
pub const IMAGE_MAKERS: [&str; 1] = ["codex"];

/// Starts a reviewer: (parent chat id, brief) → the reviewer's chat id.
pub type Reviewer = Arc<dyn Fn(&str, String) -> Result<String, String> + Send + Sync>;

const NAMES: [&str; 51] = [
    "character_make",
    "game_status",
    "engine_docs",
    "game_plan_write",
    "game_plan_read",
    "game_plan_set",
    "game_project_create",
    "game_validate",
    "scene_read",
    "asset_review",
    "reference_image",
    "blender_run",
    "environment_set",
    "lighting_bake",
    "scene_add_entity",
    "scene_set_component",
    "scene_remove_entity",
    "game_run",
    "game_screenshot",
    "game_components",
    "game_test",
    "game_replay_record",
    "game_replay",
    "game_phase_check",
    "game_phase_complete",
    "game_blocker",
    "game_plan_amend",
    "game_review",
    "game_review_submit",
    "game_template",
    "game_export",
    "picture_check",
    "picture_compare",
    "graph_run",
    "graph_inspect",
    "model_run",
    "paint_run",
    "asset_inspect",
    "asset_render",
    "draw_run",
    "library_search",
    "library_look",
    "library_add",
    "library_save",
    "library_fetch",
    "material_search",
    "material_read",
    "material_put",
    "material_take_off",
    "game_perf",
    "game_visual_round",
];

/// The game tools listed for chats outside a game's folder: the one that
/// starts every game task. The rest are reachable through the server's
/// `more_tools`. Harness plan H4.1: a coding chat should not pay 45 schemas
/// on every request.
pub const OUTSIDE_A_GAME: [&str; 1] = ["game_status"];

/// The game tools listed where there is a game: what most turns need. The
/// others stay one `more_tools` call away.
pub const CORE: [&str; 12] = [
    "game_status",
    "engine_docs",
    "game_plan_read",
    "game_plan_write",
    "scene_read",
    "scene_add_entity",
    "scene_set_component",
    "game_run",
    "game_screenshot",
    "game_validate",
    "game_test",
    "model_run",
];

pub(crate) fn ok(v: Value) -> ToolOutput {
    let mut v = v;
    if let Some(o) = v.as_object_mut() {
        o.insert("ok".into(), json!(true));
    }
    ToolOutput::text(serde_json::to_string_pretty(&v).unwrap_or_default())
}

fn fail(e: EngineError) -> ToolOutput {
    ToolOutput::error(serde_json::to_string_pretty(&e.to_json()).unwrap_or_default())
}

pub(crate) fn need<'a>(args: &'a Value, key: &str) -> Result<&'a Value, EngineError> {
    args.get(key)
        .ok_or_else(|| EngineError::new("missing_argument", key, format!("`{key}` is required.")))
}

pub(crate) fn need_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, EngineError> {
    need(args, key)?
        .as_str()
        .ok_or_else(|| EngineError::new("bad_argument", key, format!("`{key}` must be text.")))
}

/// `D:\game\art\a.png` in the project `D:\game` is `art/a.png`: agents give
/// whole paths, as their shell needs them. `None` for any other path.
fn from_project(root: &Path, path: &str) -> Option<String> {
    let clean = |p: &str| p.trim_start_matches(r"\\?\").replace('\\', "/");
    let (path, root) = (clean(path), clean(&root.to_string_lossy()));
    let (start, rest) = path.split_at_checked(root.trim_end_matches('/').len())?;
    let same = if cfg!(windows) {
        start.eq_ignore_ascii_case(root.trim_end_matches('/'))
    } else {
        start == root.trim_end_matches('/')
    };
    let rest = rest.strip_prefix('/').filter(|r| same && !r.is_empty())?;
    Some(rest.to_string())
}

/// Changes every one-line text in the arguments that `other` has another for.
fn each_text(args: &mut Value, other: &dyn Fn(&str) -> Option<String>) {
    match args {
        Value::String(text) if !text.contains('\n') => {
            if let Some(new) = other(text) {
                *text = new;
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|v| each_text(v, other)),
        Value::Object(map) => map.values_mut().for_each(|v| each_text(v, other)),
        _ => {}
    }
}

/// Some agents give full paths. The tools compare paths with those in the
/// project's own files, so they all get the short form.
fn short_paths(root: &Path, args: &mut Value) {
    each_text(args, &|text| from_project(root, text));
}

/// The same for paths that begin at the chat's folder when the game is in
/// `inner` below it, as the agent's own file tools name them.
fn paths_from_the_chat(root: &Path, inner: &str, args: &mut Value) {
    if inner.is_empty() || root.join(inner).exists() {
        return;
    }
    let before = format!("{inner}/");
    each_text(args, &|text| {
        let text = text.replace('\\', "/");
        text.strip_prefix(&before).filter(|rest| !rest.is_empty()).map(str::to_string)
    });
}

/// A game's folder from the chat's on: `apps/camp`; empty when they are one.
fn name_in(own: &Path, game: &Path) -> String {
    let inner = game.strip_prefix(own).unwrap_or(Path::new(""));
    inner.to_string_lossy().replace('\\', "/")
}

/// Tools for assets, which also work on files outside a game.
fn needs_no_game(tool: &str) -> bool {
    const TOOLS: [&str; 9] = [
        "model_run",
        "paint_run",
        "asset_inspect",
        "asset_render",
        "character_make",
        "draw_run",
        "reference_image",
        "material_search",
        "material_read",
    ];
    TOOLS.contains(&tool) || tool.starts_with("graph_") || tool.starts_with("library_")
}

/// Sends a command and waits for the event that answers it. What the game
/// logs meanwhile is kept.
fn ask(
    host: &mut PlayerHost,
    command: Command,
    seconds: u64,
    logs: &mut Vec<String>,
    answers: fn(&Event) -> bool,
) -> Result<Event, EngineError> {
    host.send(command)?;
    loop {
        match host.recv(Duration::from_secs(seconds)) {
            Some(Event::Error { error }) => return Err(error),
            Some(Event::Log { text }) => logs.push(text),
            Some(event) if answers(&event) => return Ok(event),
            Some(_) => {}
            None => {
                let why = format!("The player did not answer in {seconds} s.");
                return Err(EngineError::new("player_silent", "", why));
            }
        }
    }
}

/// `inputs` of a call as (frame, action, value), in the order of the frames.
fn inputs_of(args: &Value) -> Vec<(u64, String, f32)> {
    let one = |i: &Value| {
        Some((
            i.get("frame")?.as_u64()?,
            i.get("action")?.as_str()?.to_string(),
            i.get("value").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        ))
    };
    let list = args.get("inputs").and_then(Value::as_array);
    let mut inputs: Vec<_> = list.into_iter().flatten().filter_map(one).collect();
    inputs.sort_by_key(|i| i.0);
    inputs
}

/// For a model that cannot see: a line of measurements for each picture.
fn in_words(out: &mut ToolOutput) {
    use base64::Engine as _;
    /// Faults of any picture; the others are about one subject on a backdrop.
    const FAULTS: [&str; 5] = ["nothing_drawn", "too_dark", "burnt_out", "flat", "missing_texture"];
    for block in out.content.iter_mut().filter(|b| b["type"] == "image") {
        let data = block["data"].as_str().unwrap_or_default();
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default();
        let mut text = "Picture not sent, as this model cannot see pictures.".to_string();
        if let Ok(img) = image::load_from_memory(&bytes) {
            let c = crate::picture::check(&img.to_rgba8());
            text += &format!(" Measured: brightness {:.0} %", c.brightness * 100.0);
            for p in c.problems.iter().filter(|p| FAULTS.contains(&p.code)) {
                text += &format!("; {}", p.message.trim_end_matches('.'));
            }
            text.push('.');
        }
        *block = json!({ "type": "text", "text": text });
    }
}

/// A project-relative path that stays inside the project.
pub(crate) fn inside(root: &Path, rel: &str) -> Result<PathBuf, EngineError> {
    let rel = from_project(root, rel).unwrap_or_else(|| rel.replace('\\', "/"));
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

/// Whether the file is all there is of a model, so its hash stands for what
/// the user saw: a `.glb`, or a `.gltf` without files beside it.
fn whole_model(root: &Path, file: &str) -> bool {
    if !file.ends_with(".gltf") {
        return file.ends_with(".glb");
    }
    let doc = inside(root, file).ok().and_then(|p| std::fs::read(p).ok());
    let Some(doc) = doc.and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return false;
    };
    ["buffers", "images"]
        .iter()
        .flat_map(|k| doc[*k].as_array().into_iter().flatten())
        .filter_map(|e| e["uri"].as_str())
        .all(|uri| uri.starts_with("data:"))
}

impl GameTools {
    pub fn with_blender(mut self, apps: bhippi_mcp::AppTools) -> Self {
        self.blender = Some(apps);
        self
    }
    fn blender_run(
        &self,
        caller: &Caller,
        root: &Path,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let file = need_str(args, "file")?;
        let script = need_str(args, "script")?;
        let bad = |s: String| EngineError::new("blender", file, s);
        let apps = self
            .blender
            .as_ref()
            .ok_or_else(|| bad("Blender needs an interactive app session.".into()))?;
        if !file.starts_with("assets/models/")
            || !file.ends_with(".glb")
            || !script.ends_with(".py")
        {
            return Err(bad("Use a project .py script and assets/models/name.glb.".into()));
        }
        let glb = inside(root, file)?;
        let blend = glb.with_extension("blend");
        let script = inside(root, script)?.canonicalize().map_err(|e| bad(e.to_string()))?;
        if !script.starts_with(root.canonicalize().map_err(|e| bad(e.to_string()))?)
            || !script.is_file()
            || glb.exists()
            || blend.exists()
        {
            return Err(bad("Use a project script and unused output names.".into()));
        }
        // Neither was there before, so what a failed run leaves is its own:
        // gone, the same name can be tried again. The script stays.
        let clear = || {
            let _ = std::fs::remove_file(&glb);
            let _ = std::fs::remove_file(&blend);
        };
        apps.run_blender(caller, &script, root).map_err(|e| {
            clear();
            bad(e)
        })?;
        if !blend.is_file() || !glb.is_file() {
            clear();
            return Err(bad("The script must save both the .blend and the matching .glb.".into()));
        }
        let gate = crate::asset_gate::check_asset(
            &glb,
            file,
            &crate::asset_gate::Expect::from_plan(root, file),
        )
        .inspect_err(|_| clear())?;
        if !gate.passed {
            clear();
            return Err(bad(format!("Asset failed checks: {:?}", gate.items))
                .fix("Correct the script and run it again; its output was removed."));
        }
        Ok(ok(
            json!({"file":file,"blend":file.trim_end_matches(".glb").to_owned()+".blend","gate":gate}),
        ))
    }

    pub fn new(folder_of: FolderOf, player: PlayerFactory) -> Self {
        Self {
            blender: None,
            folder_of,
            player,
            qa_level: Arc::new(|| 1),
            chat_qp: Arc::new(|_| false),
            reviewer: None,
            image_maker: None,
            reviewing: Default::default(),
            unattended: false,
            graphs: Default::default(),
            assets: Default::default(),
            drawings: Default::default(),
            library: None,
            ask_round: None,
            games: Default::default(),
            sees: Arc::new(|_| true),
            user_sees: Arc::new(|_| None),
        }
    }

    /// Answers for a model that sees no pictures say what was measured.
    pub fn with_vision(mut self, sees: Arc<dyn Fn(&str) -> bool + Send + Sync>) -> Self {
        self.sees = sees;
        self
    }

    /// How `game_status` learns what the user has on screen of a game.
    pub fn with_user_view(mut self, user_sees: UserView) -> Self {
        self.user_sees = user_sees;
        self
    }

    /// The folder of the user's own library.
    pub fn with_library(mut self, folder: Option<PathBuf>) -> Self {
        self.library = folder;
        self
    }

    /// For GameBench runs only: adds `game_approve`, which approves the plan
    /// and locks a phase's tests as the user would.
    pub fn unattended(mut self) -> Self {
        self.unattended = true;
        self
    }

    /// How to start a chat that makes reference pictures.
    pub fn with_image_maker(mut self, maker: ImageMaker) -> Self {
        self.image_maker = Some(maker);
        self
    }

    /// G3.39: asks a signed-in provider that can make pictures for a
    /// reference; says so plainly when none can.
    fn reference_image(
        &self,
        caller: &Caller,
        root: &Path,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let save = need_str(args, "save")?;
        let prompt = need_str(args, "prompt")?.trim();
        if !save.starts_with("docs/reference/") || !save.ends_with(".png") {
            return Err(EngineError::new(
                "bad_path",
                save,
                "A reference picture is saved as docs/reference/<name>.png.",
            ));
        }
        if prompt.is_empty() {
            return Err(EngineError::new("no_prompt", save, "Say what the picture shows."));
        }
        let dest = inside(root, save)?;
        if dest.exists() {
            return Err(EngineError::new("exists", save, "There is a picture with this name.")
                .fix("Use it, or choose another name."));
        }
        let none = || {
            EngineError::new(
                "no_image_provider",
                save,
                "No signed-in provider here can make pictures.",
            )
            .fix("Ask the user for a reference picture, or go on from a written description and say so.")
        };
        let start = self.image_maker.as_ref().ok_or_else(none)?;
        let sheet = args.get("turnaround").and_then(Value::as_bool).unwrap_or(false);
        let layout = if sheet {
            " One sheet with four views side by side and in this order: front, right, back, left. \
             The same pose, the same height and one ground line in every view, a plain light \
             backdrop, even light, no text."
        } else {
            " One subject, whole and centred, on a plain light backdrop, even light, no text."
        };
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| EngineError::new("write_failed", save, e.to_string()))?;
        }
        let brief = format!(
            "Make one picture with your own image tool and save it as a PNG at {}. Do nothing \
             else: no code, no other files. If you cannot make pictures, answer exactly \
             \"cannot make images\" and stop.\n\nThe picture: {prompt}\n{layout}",
            dest.display()
        );
        let parent = caller.chat_id.as_deref().unwrap_or_default();
        let mut tried = Vec::new();
        for provider in IMAGE_MAKERS {
            match start(parent, provider, brief.clone()) {
                Ok(chat) => {
                    return Ok(ok(json!({
                        "chat": chat,
                        "provider": provider,
                        "save": save,
                        "next": "Wait for it (subchat_wait). Then run picture_check on the file; if the file is not there, no picture was made: tell the user and go on without one.",
                    })));
                }
                Err(e) => tried.push(format!("{provider}: {e}")),
            }
        }
        let mut e = none();
        e.message = format!("{} Tried: {}.", e.message, tried.join("; "));
        Err(e)
    }

    /// How to start fresh-context reviewers.
    pub fn with_reviewer(mut self, reviewer: Reviewer) -> Self {
        self.reviewer = Some(reviewer);
        self
    }

    /// Reads the QA level from the app's settings.
    pub fn with_qa_level(mut self, level: Arc<dyn Fn() -> u32 + Send + Sync>) -> Self {
        self.qa_level = level;
        self
    }

    /// Reads whether a chat's quality pass is on.
    pub fn with_chat_qp(mut self, on: Arc<dyn Fn(&str) -> bool + Send + Sync>) -> Self {
        self.chat_qp = on;
        self
    }

    /// How a visual round asks the user (G3.24).
    pub fn with_ask_round(mut self, ask: crate::rounds::AskRound) -> Self {
        self.ask_round = Some(ask);
        self
    }

    fn visual_round(
        &self,
        caller: &Caller,
        root: &Path,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let text = |k: &str| args.get(k).and_then(Value::as_str);
        let phase = need_str(args, "phase")?;
        if !Ledger::load(root)?.plan.phases.iter().any(|p| p.id == phase) {
            return Err(EngineError::new("no_phase", phase, "The plan has no such phase.")
                .fix("Use a phase id from game_plan_read."));
        }
        let call = crate::rounds::Call {
            phase,
            after: text("after"),
            before: text("before"),
            reference: text("reference"),
            note: text("note").unwrap_or_default(),
            panels: args.get("panels").and_then(Value::as_u64).unwrap_or(1).clamp(1, 12) as u32,
        };
        let chat = caller.chat_id.as_deref().unwrap_or_default();
        let (facts, sheet) = crate::rounds::run(root, chat, &call, self.ask_round.as_ref())?;
        let mut out = ok(facts);
        use base64::Engine as _;
        out.content.push(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(crate::asset_tools::png(&sheet)?), "mimeType": "image/png" }));
        Ok(out)
    }

    fn qa(&self, caller: &Caller, args: &Value) -> crate::gate::Qa {
        let button = caller.chat_id.as_deref().is_some_and(|c| (self.chat_qp)(c));
        crate::gate::Qa {
            level: qa_level_for((self.qa_level)(), button),
            review: args.get("review").and_then(Value::as_object).cloned(),
        }
    }

    /// The folder the chat works in.
    fn folder(&self, caller: &Caller) -> Result<PathBuf, EngineError> {
        caller.chat_id.as_deref().and_then(|c| (self.folder_of)(c)).ok_or_else(|| {
            EngineError::new("no_folder", "", "This chat has no project folder.")
                .fix("Open the chat inside a project.")
        })
    }

    /// The games in the chat's folder, and the one it picked of several.
    fn games(&self, caller: &Caller, own: &Path, again: bool) -> (Vec<PathBuf>, Option<PathBuf>) {
        if crate::find::opens(own) {
            return (vec![own.to_path_buf()], None);
        }
        let chat = caller.chat_id.clone().unwrap_or_default();
        let known = || self.games.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = known().get(&chat).and_then(|g| g.seen.clone());
        let mut found = match seen.filter(|(at, _)| !again && at.elapsed() < LOOK_AGAIN) {
            Some((_, found)) => found,
            None => {
                // Not while holding the lock: other chats ask too.
                let found = crate::find::games(own);
                known().entry(chat.clone()).or_default().seen =
                    Some((Instant::now(), found.clone()));
                found
            }
        };
        let there = |game: &Path| game.join("game.json").is_file();
        found.retain(|g| g.starts_with(own) && there(g));
        let picked = known().get(&chat).and_then(|g| g.picked.clone());
        (found, picked.map(|p| own.join(p)).filter(|p| there(p)))
    }

    /// The folder of the chat's game: its own, or the one below it that has
    /// a game, as the Game pane finds it.
    fn root(&self, caller: &Caller) -> Result<PathBuf, EngineError> {
        let own = self.folder(caller)?;
        let (games, picked) = self.games(caller, &own, false);
        if let Some(game) = picked {
            return Ok(game);
        }
        match &games[..] {
            [] => Ok(own),
            [one] => Ok(one.clone()),
            several => {
                let names: Vec<String> = several.iter().map(|g| name_in(&own, g)).collect();
                Err(EngineError::new("several_games", "", "This folder has several games.")
                    .suggest(names)
                    .fix("Call game_status with `game`: the folder of the one to work on."))
            }
        }
    }

    /// Where an asset tool works: in the game, unless the file it names (or
    /// that file's folder) is only outside of it.
    fn asset_root(&self, caller: &Caller, own: &Path, args: &Value) -> PathBuf {
        let Ok(game) = self.root(caller) else { return own.to_path_buf() };
        let file = args.get("file").and_then(Value::as_str).unwrap_or_default();
        let file = from_project(own, file).unwrap_or_else(|| file.replace('\\', "/"));
        let in_game = file.starts_with(&format!("{}/", name_in(own, &game)));
        let outside = |f: &str| own.join(f).exists() && !game.join(f).exists();
        let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
        if !in_game && (outside(&file) || outside(dir)) { own.to_path_buf() } else { game }
    }

    /// `game_status`: the game, or which there are to pick from.
    fn game_status(&self, caller: &Caller, args: &Value) -> Result<ToolOutput, EngineError> {
        let own = self.folder(caller)?;
        let (games, _) = self.games(caller, &own, true);
        let names: Vec<String> = games.iter().map(|g| name_in(&own, g)).collect();
        let asked = args.get("game").and_then(Value::as_str).unwrap_or_default();
        let asked = from_project(&own, asked).unwrap_or_else(|| asked.replace('\\', "/"));
        let asked = asked.trim_matches('/');
        if names.len() > 1 && !asked.is_empty() {
            if !names.iter().any(|n| n == asked) {
                return Err(EngineError::new("unknown_game", asked, "There is no such game here.")
                    .suggest(did_you_mean(asked, names.iter().map(String::as_str)))
                    .fix(format!("Games: {}.", names.join(", "))));
            }
            let chat = caller.chat_id.clone().unwrap_or_default();
            let mut known = self.games.lock().unwrap_or_else(PoisonError::into_inner);
            known.entry(chat).or_default().picked = Some(asked.to_string());
        }
        let root = match self.root(caller) {
            Err(e) if e.code == "several_games" => {
                return Ok(ok(json!({ "games": names, "next": e.fix })));
            }
            root => root?,
        };
        let mut v = status(&root);
        let inner = name_in(&own, &root);
        if !inner.is_empty() {
            v["paths_start_in"] = json!(inner);
        }
        if let Some(line) = (self.user_sees)(&root) {
            v["user_sees"] = json!(line);
        }
        Ok(ok(v))
    }

    fn definitions() -> Vec<Value> {
        let s = |d: &str| json!({ "type": "string", "description": d });
        let inputs = json!({ "type": "array", "description": "[{ frame, action, value }]: input actions at frames", "items": { "type": "object" } });
        let scene = s("Another scene than the first: scenes/<name>.scene.json");
        vec![
            tool(
                "game_status",
                "This chat's game: whether there is one, plan progress, problems, the next step. Call first.",
                json!({ "game": { "type": "string" } }),
                &[],
            ),
            tool(
                "engine_docs",
                "The engine's reference: `topic` is a component name (its JSON schema), `components` (all of them), `files` (project layout), `scripts` (the script API), `modelling` and `texturing` (3D assets), `graphs` (node graphs), a node type, or `recipes`. Read before writing files.",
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
                "Checks the whole project. `errors` keep the game from running; `tidy` (names, folders, spare files) does not.",
                json!({}),
                &[],
            ),
            tool(
                "scene_read",
                "A scene file as JSON, or with `near` what one can use round a place, in world metres: seats, beds, cover, climbs and finds with the way one looks there, doors, windows and drawers.",
                json!({
                    "file": s("scenes/main.scene.json"),
                    "near": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "reach": { "type": "number", "description": "Metres, 10" },
                }),
                &["file"],
            ),
            tool(
                "asset_review",
                "Show a planned GLB beside its review_reference and ask the owner for a score and comments. Set review_min (0 to 100) on the content item.",
                json!({"file":s("Planned GLB")}),
                &["file"],
            ),
            tool(
                "reference_image",
                "Asks a signed-in provider that can make pictures for a reference picture or a four-view turnaround sheet, saved in the project. Starts a sub-chat; wait for it, then check the file with picture_check. Says so when no provider can.",
                json!({"prompt":s("What the picture shows"),"save":s("docs/reference/<name>.png"),"turnaround":{"type":"boolean","description":"Front, right, back and left on one sheet"}}),
                &["prompt", "save"],
            ),
            tool(
                "blender_run",
                "Only when the user asked for Blender (or prefers it, see guidance). Run a project Python script on the installed Blender, with CPU rendering and one-time permission. The script must save both outputs relative to the project.",
                json!({"script":s("Project .py path"),"file":s("assets/models/name.glb and matching .blend")}),
                &["script", "file"],
            ),
            tool(
                "environment_set",
                "Set scene lighting. Use lighting_bake to create a baked grid first.",
                json!({"file":s("Scene file"),"mode":{"type":"string","enum":["live","none","baked"]},"show_sky":{"type":"boolean"},"background":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}}),
                &["file", "mode"],
            ),
            tool(
                "lighting_bake",
                "Bake a CPU light grid and activate it in the scene. List scripted moving objects to exclude.",
                json!({"file":s("Scene file"),"moving":{"type":"array","items":{"type":"string"}}}),
                &["file"],
            ),
            tool(
                "scene_add_entity",
                "Adds an entity to a scene with its components (see engine_docs). Checked before it is written.",
                json!({ "file": s("The scene file"), "name": s("Lowercase, hyphenated"), "parent": s("The parent's name (optional)"), "prefab": s("prefabs/*.prefab.json: adds an instance of it (optional)"), "components": { "type": "object" } }),
                &["file", "name"],
            ),
            tool(
                "scene_set_component",
                "Sets (or, without `value`, removes) one component of an entity, found by name or id. Checked before it is written.",
                json!({ "file": s("The scene file"), "entity": s("Name or id"), "component": s("Component name"), "value": { "type": "object", "description": "The component's fields; leave out to remove it" } }),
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
                    "inputs": inputs,
                    "scene": scene,
                    "watch": { "type": "array", "items": { "type": "string" }, "description": "Entity names to report" }
                }),
                &["frames"],
            ),
            tool(
                "game_screenshot",
                "A picture of the game with its HUD after `frames` steps (default 1), as the player would draw it. `inputs`, `seed` and `scene` as in game_run.",
                json!({ "frames": { "type": "integer" }, "inputs": { "type": "array", "items": { "type": "object" } }, "seed": { "type": "integer" }, "scene": { "type": "string" }, "width": { "type": "integer" }, "height": { "type": "integer" }, "save": s("Also save the PNG here, e.g. docs/evidence/P1.png") }),
                &[],
            ),
            tool(
                "game_test",
                "Runs the plan's acceptance tests (all, or one `id`) in the headless player and records the results: a test passes when its check() returns true, its file still matches the hash it was locked with, and (when it sends input) the same run with no input fails.",
                json!({ "id": s("One test id (optional)") }),
                &[],
            ),
            tool(
                "game_replay_record",
                "Records a replay: runs `frames` with `inputs` and saves tests/replays/<name>.replay.json with the final state hash.",
                json!({ "name": s("lowercase-hyphenated"), "frames": { "type": "integer" }, "inputs": { "type": "array", "items": { "type": "object" } } }),
                &["name", "frames"],
            ),
            tool(
                "game_replay",
                "Plays a recorded replay: it passes when the run ends in the recorded state and the same run with no input does not.",
                json!({ "name": s("The replay's name") }),
                &["name"],
            ),
            tool(
                "game_phase_check",
                "The phase gate, item by item: validator clean, locked tests pass with their no-input controls, every requirement of the phase has a passing test, a screenshot in docs/evidence/<phase>.png, docs pages, no plan gaps. Marks nothing.",
                json!({ "phase": s("The phase id"), "review": { "type": "object", "description": "QA level 1+: for each requirement of the phase, how the game meets it ({ \"G-R1\": \"…\" })" } }),
                &["phase"],
            ),
            tool(
                "game_phase_complete",
                "Ends a phase: runs game_phase_check and, only when every item passes, marks the phase and its requirements passed. Otherwise returns what to fix.",
                json!({ "phase": s("The phase id"), "review": { "type": "object", "description": "QA level 1+: for each requirement of the phase, how the game meets it" } }),
                &["phase"],
            ),
            tool(
                "game_blocker",
                "Records that an item is stuck and why; it shows in the user's Plan panel. Then move on to the next independent task.",
                json!({ "id": s("The requirement, phase, task or test"), "reason": s("What blocks it, in one sentence") }),
                &["id", "reason"],
            ),
            tool(
                "game_plan_amend",
                "Changes the plan (the whole new plan plus the reason). Unchanged items keep their status. When the plan is approved or a locked test changes, the change waits for the user's OK in the Plan panel; tell the user it is waiting.",
                json!({ "reason": s("Why: the user's words or the cause"), "plan": { "type": "object", "description": "The whole changed plan" } }),
                &["reason", "plan"],
            ),
            tool(
                "game_review",
                "QA level 2: starts a fresh-context reviewer (a read-only sub-chat that sees only the plan, the code and the evidence, never your reasoning) for a phase. It signs off or lists gaps; you cannot sign off yourself.",
                json!({ "phase": s("The phase id") }),
                &["phase"],
            ),
            tool(
                "game_review_submit",
                "For reviewer chats only: your verdict on the phase you were asked to review. signed true only when there are no gaps.",
                json!({ "signed": { "type": "boolean" }, "gaps": { "type": "array", "items": { "type": "string" }, "description": "Each missing or unproven requirement, as a task" } }),
                &["signed"],
            ),
            tool(
                "game_template",
                "Starts the game in this chat's empty folder: daylight (blank 3D scene), runner (3D), physics-puzzle (3D), platformer (2D) or top-down (2D). Each includes a test and a guide.",
                json!({ "template": s("daylight, runner, physics-puzzle, platformer or top-down") }),
                &["template"],
            ),
            tool(
                "game_export",
                "Exports the game for Windows: a folder with <name>.exe and the game's files (no tests, plans or docs) that runs without Bhippi. Default place: Documents\\Bhippi games.",
                json!({ "out": s("Another folder to export into (optional)") }),
                &[],
            ),
            tool(
                "game_visual_round",
                "QA level 3: shows the user the picture after your change beside the one before and the reference, and waits for \"Good now\" or \"Improve further\" with their words. One call per round; the next round's `before` is this one's `after`. Without an answer the round stays open: call again with only `phase`.",
                json!({
                    "phase": s("The phase id"),
                    "after": s("The picture as it is now (PNG or JPEG, relative to the project)"),
                    "before": s("First round only: the picture before your change"),
                    "reference": s("The picture to match; kept for later rounds"),
                    "note": s("What changed, in one sentence"),
                    "panels": { "type": "integer", "description": "Views side by side in both pictures (default 1)" }
                }),
                &["phase"],
            ),
            tool(
                "game_perf",
                "How busy this PC is and what still fits under the user's load limit: processor, memory, graphics card, video memory, the work running now and whether it is held back. Look before a big bake, export or render.",
                json!({}),
                &[],
            ),
            tool(
                "game_components",
                "Every component name the engine knows, with one line each.",
                json!({}),
                &[],
            ),
            tool(
                "picture_check",
                "Checks a render or screenshot (PNG or JPEG, from any program) before you show it: nothing drawn, too dark, burnt out, subject cut off or too small, missing-texture pink; returns numbers and the fix for each problem.",
                json!({ "path": s("The picture: absolute, or relative to this chat's folder") }),
                &["path"],
            ),
            tool(
                "picture_compare",
                "Compares a render with its reference picture: a 0–100 match of outline and colour, the part that differs most, the render's own problems, and both side by side on one sheet. For turnaround sheets give `panels` (views in the same order in both).",
                json!({
                    "reference": s("The target picture"),
                    "render": s("Your picture of the same view"),
                    "panels": { "type": "integer", "description": "Equal columns to compare one by one (3 for front, side, back); default 1" },
                    "save": s("Where to write the full-size sheet: in this chat's folder, or beside the render (optional)")
                }),
                &["reference", "render"],
            ),
        ]
    }

    /// A picture file an agent names: absolute, inside the chat's folder, or
    /// one a game tool saved in the game's.
    fn picture_path(&self, caller: &Caller, path: &str) -> Result<PathBuf, EngineError> {
        let p = Path::new(path);
        if p.is_absolute() {
            return Ok(p.to_path_buf());
        }
        let own = inside(&self.folder(caller)?, path)?;
        if own.exists() {
            return Ok(own);
        }
        let in_game = self.root(caller).and_then(|root| inside(&root, path));
        Ok(in_game.ok().filter(|p| p.exists()).unwrap_or(own))
    }

    fn load_picture(&self, caller: &Caller, path: &str) -> Result<image::RgbaImage, EngineError> {
        let file = self.picture_path(caller, path)?;
        let bad = |why: String| {
            EngineError::new("bad_picture", path, why).fix("Give a PNG or JPEG file that exists.")
        };
        let mut reader = image::ImageReader::open(&file)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| bad(e.to_string()))?;
        // Sizes come from the file: refuse ones that could not be a render.
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        limits.max_alloc = Some(1 << 30);
        reader.limits(limits);
        Ok(reader.decode().map_err(|e| bad(e.to_string()))?.to_rgba8())
    }

    /// `picture_check` and `picture_compare`: they read pictures anywhere
    /// (agents render with whatever program fits) and need no game.
    fn picture(
        &self,
        caller: &Caller,
        name: &str,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        if name == "picture_check" {
            // The other picture tools call it `file`.
            let given = |k| args.get(k).map(|v| v.get(0).unwrap_or(v)).and_then(Value::as_str);
            let path = given("path").or(given("file")).or(given("files"));
            let img = self.load_picture(caller, path.map_or(need_str(args, "path"), Ok)?)?;
            let c = crate::picture::check(&img);
            let next = if c.problems.is_empty() {
                "No faults found by measurement; still look at it, or compare it with the reference."
            } else {
                "Fix these before showing the picture to the user."
            };
            return Ok(ok(json!({ "picture": c, "next": next })));
        }
        let render_arg = need_str(args, "render")?;
        let reference = self.load_picture(caller, need_str(args, "reference")?)?;
        let render = self.load_picture(caller, render_arg)?;
        let panels = args.get("panels").and_then(Value::as_u64).unwrap_or(1).clamp(1, 12) as u32;
        let c = crate::picture::compare(&reference, &render, panels);
        let encode = |img: &image::RgbaImage| -> Result<Vec<u8>, EngineError> {
            let mut png = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .map_err(|e| EngineError::new("write_failed", "", e.to_string()))?;
            Ok(png)
        };
        let mut saved = None;
        if let Some(save) = args.get("save").and_then(Value::as_str) {
            let target = Path::new(save);
            let path = if target.is_absolute() {
                // Outside the chat's folder only beside the render itself.
                let render_dir = self.picture_path(caller, render_arg)?;
                if target.parent() != render_dir.parent() {
                    return Err(EngineError::new(
                        "bad_path",
                        save,
                        "The sheet is saved in this chat's folder or beside the render.",
                    )
                    .fix("Use a relative path, or a file name in the render's folder."));
                }
                target.to_path_buf()
            } else {
                inside(&self.folder(caller)?, save)?
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let full = crate::picture::side_by_side(&reference, &render, 4096);
            std::fs::write(&path, encode(&full)?)
                .map_err(|e| EngineError::new("write_failed", save, e.to_string()))?;
            saved = Some(path.to_string_lossy().into_owned());
        }
        let next = "Left: reference. Right: render. Work on the lowest panel and its worst part first. \
                    The score measures outline and flat colour only, not faces, folds or detail: \
                    a high score is not approval. Show the sheet to the user; they judge quality.";
        let mut out = ok(json!({ "comparison": c, "saved": saved, "next": next }));
        use base64::Engine as _;
        let sheet = crate::picture::side_by_side(&reference, &render, 768);
        out.content.push(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(encode(&sheet)?), "mimeType": "image/png" }));
        Ok(out)
    }

    fn run(&self, caller: &Caller, name: &str, args: &Value) -> Result<ToolOutput, EngineError> {
        if name == "game_review_submit" {
            return self.review_submit(caller, args);
        }
        if name.starts_with("picture_") {
            return self.picture(caller, name, args);
        }
        if name == "game_perf" {
            return Ok(crate::perf::report());
        }
        match name {
            "game_status" => return self.game_status(caller, args),
            "engine_docs" => {
                return Ok(ToolOutput::text(crate::docs::topic(
                    args.get("topic").and_then(Value::as_str).unwrap_or(""),
                )));
            }
            "game_components" => return Ok(ToolOutput::text(crate::docs::topic("components"))),
            _ => {}
        }
        let own = self.folder(caller)?;
        let root = match needs_no_game(name) {
            true => self.asset_root(caller, &own, args),
            false => self.root(caller)?,
        };
        let mut args = args.clone();
        short_paths(&root, &mut args);
        paths_from_the_chat(&root, &name_in(&own, &root), &mut args);
        let args = &args;
        // Long work is listed, paced and can be stopped (G3.23).
        let work = crate::perf::work_name(name, args).map(bhippi_governor::begin);
        let _in = work.as_ref().map(bhippi_governor::Work::enter);
        if name.starts_with("graph_") {
            return self.graphs.call(&root, name, args);
        }
        if matches!(name, "model_run" | "paint_run" | "asset_inspect" | "asset_render") {
            return self.assets.call(&root, name, args);
        }
        if name == "character_make" {
            return crate::character_tools::call(&root, args);
        }
        if name == "draw_run" {
            return self.drawings.call(&root, args);
        }
        if name.starts_with("library_") {
            return crate::library::call(self.library.as_deref(), &root, name, args);
        }
        if name.starts_with("material_") {
            return crate::materials::call(&root, name, args);
        }
        match name {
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
            "game_template" => {
                let written = crate::templates::create(&root, need_str(args, "template")?)?;
                Ok(ok(
                    json!({ "written": written, "next": "Read docs/README.md, run game_test, then plan your changes." }),
                ))
            }
            "game_visual_round" => self.visual_round(caller, &root, args),
            "game_export" => {
                if self.qa(caller, args).level >= 3 {
                    let open = crate::gate::export_problems(&root)?;
                    if !open.is_empty() {
                        return Err(EngineError::new(
                            "not_signed_off",
                            "game.json",
                            format!("QA is Strict, so this is not exported yet: {}.", open.join("; ")),
                        )
                        .fix("Finish what is named, or ask the user to lower the QA level in Settings."));
                    }
                }
                let left = crate::pieces::finish(&root);
                if left > 0 {
                    return Err(EngineError::new(
                        "models_to_come",
                        "world",
                        format!("The world still lacks {left} models. They are being made now."),
                    )
                    .fix("Export once they are there, or take out of the world what it does not need."));
                }
                let program = std::env::current_exe()
                    .map_err(|e| EngineError::new("export_failed", "", e.to_string()))?;
                let out = args
                    .get("out")
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                    .unwrap_or_else(crate::export::default_out);
                let e = crate::export::windows(&root, &program, &out)?;
                Ok(ok(
                    json!({ "exported": e, "next": "Tell the user where it is; they can zip the folder and share it." }),
                ))
            }
            "game_validate" => {
                let report =
                    validate_project(&root, &bhippi_engine::registry(), &Migrations::new());
                Ok(ok(
                    json!({ "clean": report.broken().is_empty(), "files": report.files, "errors": report.broken(), "tidy": tidy(&report) }),
                ))
            }
            "asset_review" => {
                let file = need_str(args, "file")?;
                let ledger = Ledger::load(&root)?;
                let item = ledger
                    .plan
                    .content
                    .iter()
                    .find(|i| i.file.as_deref() == Some(file))
                    .ok_or_else(|| {
                        EngineError::new("not_planned", file, "Add the asset to plan content.")
                    })?;
                let reference = item
                    .review_reference
                    .as_deref()
                    .filter(|_| whole_model(&root, file) && item.review_min.is_some_and(|n| n <= 100))
                    .ok_or_else(|| {
                        EngineError::new(
                            "no_reference",
                            file,
                            "Set review_reference and review_min (0 to 100) on a .glb, or a .gltf that holds all its data.",
                        )
                    })?;
                let key = crate::rounds::asset_key(&root, file, reference)?;
                let save = format!("docs/evidence/{key}.png");
                self.assets.call(
                    &root,
                    "asset_render",
                    &json!({"file":file,"turnaround":true,"save":save,crate::asset_tools::FILE_ITSELF:true}),
                )?;
                let note = format!(
                    "Rate {}. Start your comments with a score out of 100, for example 85/100, then give your feedback. Approval requires at least {}.",
                    item.name,
                    item.review_min.unwrap_or_default()
                );
                let call = crate::rounds::Call {
                    phase: &key,
                    after: Some(&save),
                    before: None,
                    reference: Some(reference),
                    note: &note,
                    panels: 4,
                };
                let (mut facts, sheet) = crate::rounds::run(
                    &root,
                    caller.chat_id.as_deref().unwrap_or_default(),
                    &call,
                    self.ask_round.as_ref(),
                )?;
                facts["accepted"] = json!(crate::rounds::accepted(&root, item).is_ok());
                let mut out = ok(facts);
                crate::asset_tools::show(&mut out, &sheet, "Reference and turnaround".into())?;
                Ok(out)
            }
            "blender_run" => self.blender_run(caller, &root, args),
            "reference_image" => self.reference_image(caller, &root, args),
            "environment_set" | "lighting_bake" => Ok(ok(crate::project::lighting(
                &root,
                need_str(args, "file")?,
                args,
                name == "lighting_bake",
            )?)),
            "scene_read" => {
                let file = need_str(args, "file")?;
                let text = std::fs::read_to_string(inside(&root, file)?)
                    .map_err(|e| EngineError::new("read_failed", file, e.to_string()))?;
                match args.get("near").filter(|n| !n.is_null()) {
                    Some(near) => {
                        let reach = args.get("reach").and_then(Value::as_f64).unwrap_or(10.0);
                        crate::project::usable(&root, &text, file, near, reach as f32).map(ok)
                    }
                    None => Ok(ToolOutput::text(text)),
                }
            }
            "scene_add_entity" | "scene_set_component" | "scene_remove_entity" => {
                let file = need_str(args, "file")?;
                let written =
                    crate::project::edit_scene(&root, &inside(&root, file)?, file, name, args)?;
                Ok(ok(json!({ "file": file, "entities": written })))
            }
            "game_run" => self.game_run(&root, args),
            "game_test" => {
                let v = crate::gate::game_test(
                    &(self.player)(),
                    &root,
                    args.get("id").and_then(Value::as_str),
                )?;
                let passed = v.iter().filter(|t| t.passed).count();
                Ok(ok(json!({ "passed": passed, "total": v.len(), "tests": v })))
            }
            "game_phase_check" => Ok(ok(
                json!({ "report": crate::gate::phase_check(&(self.player)(), &root, need_str(args, "phase")?, &self.qa(caller, args))? }),
            )),
            "game_phase_complete" => {
                let report = crate::gate::phase_complete(
                    &(self.player)(),
                    &root,
                    need_str(args, "phase")?,
                    &self.qa(caller, args),
                )?;
                let note = if report.passed {
                    "The phase passed and is marked passed."
                } else {
                    "Not passed: fix the failing items inside the phase, then try again."
                };
                Ok(ok(json!({ "report": report, "note": note })))
            }
            "game_blocker" => {
                let mut l = Ledger::load(&root)?;
                let id = need_str(args, "id")?;
                l.block(id, need_str(args, "reason")?)?;
                Ok(ok(
                    json!({ "blocked": id, "next": "Move on to the next task that does not depend on it." }),
                ))
            }
            "game_plan_amend" => {
                let mut l = Ledger::load(&root)?;
                let next: PlanFile =
                    serde_json::from_value(need(args, "plan")?.clone()).map_err(|e| {
                        EngineError::new("bad_plan", "plan", e.to_string())
                            .fix("Follow engine_docs topic `plan`.")
                    })?;
                let state = l.amend(need_str(args, "reason")?, next)?;
                let changes =
                    l.plan.amendments.last().map(|a| a.changes.clone()).unwrap_or_default();
                let note = match state {
                    bhippi_engine::files::kinds::AmendmentState::Waiting => {
                        "Waiting for the user's OK in the Plan panel; tell them what changes and why."
                    }
                    _ => "Applied.",
                };
                Ok(ok(json!({ "state": state, "changes": changes, "note": note })))
            }
            "game_review" => self.review(caller, &root, need_str(args, "phase")?),
            "game_replay_record" => self.replay_record(&root, args),
            "game_replay" => self.replay(&root, args),
            "game_screenshot" => self.screenshot(&root, args, self.sees_pictures(caller)),
            _ => Err(EngineError::new("unknown_tool", name, "No such game tool.")),
        }
    }

    /// Whether the caller's model can see pictures.
    fn sees_pictures(&self, caller: &Caller) -> bool {
        caller.chat_id.as_deref().is_none_or(|c| (self.sees)(c))
    }

    /// Opens the game (in `scene`) and runs `frames` steps of it with the
    /// `inputs` and `seed` of the call. Ends early at an error.
    fn play(
        &self,
        root: &Path,
        tool: &str,
        args: &Value,
        frames: u64,
    ) -> Result<Played, EngineError> {
        let seed = args.get("seed").and_then(Value::as_u64).unwrap_or(1);
        let inputs = inputs_of(args);
        let mut options = (self.player)();
        options.mode = Mode::Headless;
        let mut host = PlayerHost::spawn(options)?;
        let mut logs = Vec::new();
        let mut errors = Vec::new();
        let loaded = |e: &Event| matches!(e, Event::Loaded { .. });
        let load = Command::Load { project: root.to_path_buf(), seed: Some(seed) };
        ask(&mut host, load, 30, &mut logs, loaded)?;
        let scene = args.get("scene").and_then(Value::as_str).unwrap_or_default();
        if !scene.is_empty() {
            let open = Command::OpenScene { file: scene.replace('\\', "/") };
            ask(&mut host, open, 30, &mut logs, loaded)?;
            // The first scene's; what concerns the project comes again.
            logs.clear();
        }
        let mut at = 0u64;
        let mut state = json!(null);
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
                let step = Command::Step { frames: mark - at };
                let stepped = |e: &Event| matches!(e, Event::State { .. });
                match ask(&mut host, step, 120, &mut logs, stepped) {
                    Ok(Event::State { frame, hash, .. }) => {
                        state = json!({ "frame": frame, "hash": hash });
                    }
                    Ok(_) => {}
                    Err(e) if e.code == "player_silent" => {
                        return Err(EngineError::new(
                            "run_timeout",
                            tool,
                            "The game did not answer in 2 minutes.",
                        )
                        .fix("Look for an endless loop in a script."));
                    }
                    Err(e) => {
                        errors.push(e);
                        break;
                    }
                }
                at = mark;
            }
        }
        Ok(Played { host, state, logs, errors })
    }

    fn game_run(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(60).min(36_000);
        let Played { mut host, state, mut logs, errors } =
            self.play(root, "game_run", args, frames)?;
        // After a crash the player is back at the start: nothing to report.
        let crashed = errors.iter().any(|e| e.code == "player_crashed");
        let watch: Vec<String> = args
            .get("watch")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let mut watched = serde_json::Map::new();
        let query = Command::Query { what: Query::Scene };
        let is_scene = |e: &Event| matches!(e, Event::Scene { .. });
        if !watch.is_empty()
            && !crashed
            && let Ok(Event::Scene { text }) = ask(&mut host, query, 30, &mut logs, is_scene)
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
            "state": state,
            "logs": logs,
            "logs_total": logs_total,
            "errors": errors,
            "watch": watched,
        })))
    }

    fn review(&self, caller: &Caller, root: &Path, phase: &str) -> Result<ToolOutput, EngineError> {
        let ledger = Ledger::load(root)?;
        let Some(p) = ledger.plan.phases.iter().find(|p| p.id == phase) else {
            return Err(EngineError::new("unknown_phase", phase, "No such phase."));
        };
        let Some(start) = &self.reviewer else {
            return Err(EngineError::new(
                "no_reviewer",
                phase,
                "Reviewers cannot be started here.",
            )
            .fix("Use QA level 0 or 1, or run inside Bhippi."));
        };
        let reqs: Vec<String> = p
            .requirements
            .iter()
            .map(|r| {
                format!(
                    "- {r}: {}",
                    ledger
                        .plan
                        .requirements
                        .iter()
                        .find(|x| &x.id == r)
                        .map_or("", |x| x.text.as_str())
                )
            })
            .collect();
        let inner = self.folder(caller).map(|own| name_in(&own, root)).unwrap_or_default();
        let place = match inner.is_empty() {
            true => "this folder".to_string(),
            false => format!("{inner} (first call game_status with game: \"{inner}\")"),
        };
        let brief = format!(
            "You are a fresh-context reviewer for phase {phase} ({}) of the game in {place}. You have not seen how it was built, on purpose. \
             Read plan.json, the scripts and scenes, the tests in tests/ and the evidence in docs/evidence/. Use game_run, game_test and game_screenshot to check. \
             For each requirement below, decide whether the game really meets it and a passing test proves it:\n{}\n\n\
             Do not edit any file. When done, call game_review_submit once (through more_tools): signed true only if there are no gaps; otherwise signed false and each gap as a short task.",
            p.name,
            reqs.join("\n")
        );
        let chat = caller.chat_id.clone().unwrap_or_default();
        let reviewer =
            start(&chat, brief).map_err(|e| EngineError::new("reviewer_failed", phase, e))?;
        self.reviewing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(reviewer.clone(), (root.to_path_buf(), phase.to_string()));
        // An old sign-off no longer counts.
        let _ = std::fs::remove_file(
            root.join("docs").join("evidence").join(format!("{phase}.review.json")),
        );
        Ok(ok(
            json!({ "reviewer": reviewer, "next": "Wait for the reviewer (subchat_wait), then fix any gaps it lists and check the phase again." }),
        ))
    }

    fn review_submit(&self, caller: &Caller, args: &Value) -> Result<ToolOutput, EngineError> {
        let chat = caller.chat_id.clone().unwrap_or_default();
        let Some((root, phase)) =
            self.reviewing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&chat)
        else {
            return Err(EngineError::new(
                "not_a_reviewer",
                "game_review_submit",
                "Only a reviewer started with game_review can submit a review.",
            )
            .fix("Ask for a review with game_review; you cannot sign off your own work."));
        };
        let signed = args.get("signed").and_then(Value::as_bool).unwrap_or(false);
        let gaps: Vec<String> = args
            .get("gaps")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let signed = signed && gaps.is_empty();
        let rel = format!("docs/evidence/{phase}.review.json");
        let path = root.join(&rel);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let doc =
            json!({ "phase": phase, "reviewer": caller.name, "signed": signed, "gaps": gaps });
        std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n")
            .map_err(|e| EngineError::new("write_failed", &rel, e.to_string()))?;
        Ok(ok(json!({ "written": rel, "signed": signed })))
    }

    /// The final state hash of a run (through `game_run`), and its errors.
    fn final_hash(
        &self,
        root: &Path,
        frames: u64,
        seed: u64,
        inputs: &Value,
    ) -> Result<(Option<String>, Value), EngineError> {
        let out =
            self.game_run(root, &json!({ "frames": frames, "seed": seed, "inputs": inputs }))?;
        let text =
            out.content.first().and_then(|c| c.get("text")).and_then(Value::as_str).unwrap_or("{}");
        let v: Value = serde_json::from_str(text).unwrap_or(json!({}));
        let hash = v.pointer("/state/hash").and_then(Value::as_u64).map(|h| h.to_string());
        Ok((hash, v.get("errors").cloned().unwrap_or(json!([]))))
    }

    fn replay_record(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let name = need_str(args, "name")?.trim();
        if name.is_empty()
            || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(EngineError::new(
                "bad_name",
                name,
                "Replay names are lowercase and hyphenated.",
            ));
        }
        let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(60).min(36_000);
        let inputs = args.get("inputs").cloned().unwrap_or(json!([]));
        let (hash, errors) = self.final_hash(root, frames, 1, &inputs)?;
        let hash = hash.ok_or_else(|| {
            EngineError::new("run_failed", name, format!("The run did not finish: {errors}"))
        })?;
        let rel = format!("tests/replays/{name}.replay.json");
        let path = inside(root, &rel)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| EngineError::new("write_failed", &rel, e.to_string()))?;
        }
        let doc =
            json!({ "version": 1, "frames": frames, "seed": 1, "inputs": inputs, "hash": hash });
        std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n")
            .map_err(|e| EngineError::new("write_failed", &rel, e.to_string()))?;
        Ok(ok(json!({ "written": rel, "hash": hash })))
    }

    fn replay(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let name = need_str(args, "name")?.trim();
        let rel = format!("tests/replays/{name}.replay.json");
        let text = std::fs::read_to_string(inside(root, &rel)?).map_err(|e| {
            EngineError::new("no_replay", &rel, e.to_string())
                .fix("Record it with game_replay_record.")
        })?;
        let doc: Value = serde_json::from_str(&text)
            .map_err(|e| EngineError::new("bad_json", &rel, e.to_string()))?;
        let frames = doc.get("frames").and_then(Value::as_u64).unwrap_or(60);
        let seed = doc.get("seed").and_then(Value::as_u64).unwrap_or(1);
        let inputs = doc.get("inputs").cloned().unwrap_or(json!([]));
        let want = doc.get("hash").and_then(Value::as_str).unwrap_or_default().to_string();
        let (got, errors) = self.final_hash(root, frames, seed, &inputs)?;
        let same = got.as_deref() == Some(want.as_str());
        let has_input = inputs.as_array().is_some_and(|a| !a.is_empty());
        let control = if has_input {
            Some(
                self.final_hash(root, frames, seed, &json!([]))?.0.as_deref()
                    == Some(want.as_str()),
            )
        } else {
            None
        };
        let passed = same && control != Some(true);
        let reason = if !same {
            "the run no longer ends in the recorded state"
        } else if control == Some(true) {
            "the same run with no input ends the same way, so the replay checks nothing"
        } else {
            ""
        };
        Ok(ok(
            json!({ "replay": name, "passed": passed, "reason": reason, "passes_without_input": control, "errors": errors }),
        ))
    }

    fn screenshot(&self, root: &Path, args: &Value, sees: bool) -> Result<ToolOutput, EngineError> {
        let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(1).min(36_000);
        let (w, h) = (
            args.get("width").and_then(Value::as_u64).unwrap_or(960).clamp(64, 1920) as u32,
            args.get("height").and_then(Value::as_u64).unwrap_or(540).clamp(64, 1080) as u32,
        );
        let Played { mut host, mut logs, errors, .. } =
            self.play(root, "game_screenshot", args, frames)?;
        if let Some(e) = errors.into_iter().next() {
            return Err(e);
        }
        let query = Command::Query { what: Query::Scene };
        let scene = ask(&mut host, query, 30, &mut logs, |e| matches!(e, Event::Scene { .. }))?;
        let query = Command::Query { what: Query::Picture { width: w, height: h } };
        let rest = ask(&mut host, query, 30, &mut logs, |e| matches!(e, Event::Picture { .. }))?;
        host.quit();
        let (Event::Scene { text }, Event::Picture { hud, particles }) = (scene, rest) else {
            return Err(EngineError::new("no_scene", "", "The player sent no scene."));
        };
        let world = load_scene(&text, &bhippi_engine::registry(), "(running)")?;
        let mut renderer = bhippi_engine::render::GameRenderer::new(root)
            .map_err(|e| EngineError::new("no_renderer", "", e))?;
        let frame = renderer
            .render(&world, &particles, &hud, w, h)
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
        if let Some(save) = args.get("save").and_then(Value::as_str) {
            let path = inside(root, save)?;
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(&path, &png)
                .map_err(|e| EngineError::new("write_failed", save, e.to_string()))?;
        }
        use base64::Engine as _;
        let mut said =
            format!("The game after {frames} frames ({w} × {h}). Problems: {:?}", renderer.errors);
        if !sees {
            let texts: Vec<String> = hud
                .iter()
                .filter_map(|p| Some((p, p.text.as_deref().filter(|t| !t.is_empty())?)))
                .map(|(p, t)| format!("{} {t:?} at {:.0}, {:.0}", p.id, p.rect[0], p.rect[1]))
                .collect();
            if !texts.is_empty() {
                said += &format!(" On the HUD: {}.", texts.join("; "));
            }
        }
        let mut out = ToolOutput::text(said);
        out.content.push(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(&png), "mimeType": "image/png" }));
        Ok(out)
    }
}

/// What is only untidy, a line for each kind: hundreds of spare files are
/// one remark, not hundreds.
fn tidy(report: &bhippi_engine::files::Report) -> Vec<Value> {
    let mut kinds: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for e in report.untidy() {
        kinds.entry(e.code.to_string()).or_default().push(e.location.clone());
    }
    let line = |(code, files): (String, Vec<String>)| json!({ "code": code, "count": files.len(), "such_as": &files[..files.len().min(5)] });
    kinds.into_iter().map(line).collect()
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
    } else if !report.broken().is_empty() {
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
        "validator_errors": report.broken().len(),
        "next": next,
    })
}

impl GameTools {
    /// Whether the chat's folder holds a game (or a game's plan).
    fn in_game(&self, caller: &Caller) -> bool {
        self.root(caller).is_ok_and(|r| {
            r.join("game.json").is_file() || r.join(crate::plan::PLAN_JSON).is_file()
        })
    }
}

impl GameTools {
    /// Every tool definition this chat may call.
    fn all_definitions(&self) -> Vec<Value> {
        let mut defs = Self::definitions();
        defs.extend(crate::graph_tools::definitions());
        defs.extend(crate::asset_tools::definitions());
        defs.extend(crate::draw_tools::definitions());
        defs.extend(crate::character_tools::definitions());
        defs.extend(crate::library::definitions());
        defs.extend(crate::materials::definitions());
        if self.unattended {
            defs.push(tool(
                "game_approve",
                "Unattended benchmark only: approves the plan and, with `phase`, locks that phase's tests, as the user would.",
                json!({ "phase": { "type": "string" } }),
                &[],
            ));
        }
        defs
    }

    /// Whether a tool is listed: all in the benchmark (which has no
    /// `more_tools`), else the core where there is a game.
    fn shown(&self, caller: &Caller) -> impl Fn(&Value) -> bool {
        let all = self.unattended;
        let listed: &[&str] = if !all && self.in_game(caller) { &CORE } else { &OUTSIDE_A_GAME };
        move |d: &Value| all || d["name"].as_str().is_some_and(|n| listed.contains(&n))
    }
}

impl ToolSet for GameTools {
    /// Tool texts never depend on settings (H4.4): the Blender preference
    /// goes into the instructions instead.
    fn list(&self, caller: &Caller) -> Vec<Value> {
        let shown = self.shown(caller);
        self.all_definitions().into_iter().filter(|d| shown(d)).collect()
    }

    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        let shown = self.shown(caller);
        self.all_definitions().into_iter().filter(|d| !shown(d)).collect()
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        if name == "game_approve" && self.unattended {
            let run = || -> Result<ToolOutput, EngineError> {
                let root = self.root(caller)?;
                let mut l = Ledger::load(&root)?;
                l.approve(Actor::User)?;
                let locked = match args.get("phase").and_then(Value::as_str) {
                    Some(p) => l.lock_tests(p, Actor::User)?,
                    None => 0,
                };
                Ok(ok(json!({ "approved": true, "tests_locked": locked })))
            };
            return Some(run().unwrap_or_else(fail));
        }
        if !NAMES.contains(&name) {
            return None;
        }
        Some(match self.run(caller, name, args) {
            Ok(mut out) => {
                if !self.sees_pictures(caller) {
                    in_words(&mut out);
                }
                out
            }
            Err(e) => fail(e),
        })
    }

    /// The full rules in a game's folder; elsewhere one line, so coding
    /// chats are not burdened with game rules.
    fn instructions(&self, caller: &Caller) -> Option<String> {
        let mut text = if self.in_game(caller) {
            GUIDANCE.to_string()
        } else {
            crate::guidance::ONE_LINE.to_string()
        };
        if self.blender.as_ref().is_some_and(bhippi_mcp::AppTools::prefers_blender) {
            text.push_str(" The user prefers Blender where it helps (Settings): blender_run may be used without being asked.");
        }
        Some(text)
    }
}

/// The QA level a phase gate uses: the Settings level, raised to Thorough
/// (2) while the chat's quality pass is on (§7.6: "QP button on").
pub fn qa_level_for(settings: u32, button_on: bool) -> u32 {
    if button_on { settings.max(2) } else { settings }
}

#[cfg(test)]
mod path_tests {
    use super::{inside, short_paths};
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn every_tool_gets_the_short_form_of_a_path() {
        let root = Path::new(r"C:\work\My Game");
        let mut args = json!({ "file": "C:/work/My Game/art/a.png", "n": 1,
            "more": [{ "image": r"c:\work\my game\b.png" }, "D:/c.png", "art/d.png"],
            "text": "C:/work/My Game/a\nis a path" });
        short_paths(root, &mut args);
        assert_eq!(
            args,
            json!({ "file": "art/a.png", "n": 1,
                "more": [{ "image": "b.png" }, "D:/c.png", "art/d.png"],
                "text": "C:/work/My Game/a\nis a path" })
        );
    }

    #[test]
    fn a_full_path_in_the_project_is_as_good_as_a_short_one() {
        let root = Path::new("C:/work/My Game");
        let want = root.join("art/a.draw.txt");
        let given = [
            "art/a.draw.txt",
            r"art\a.draw.txt",
            "C:/work/My Game/art/a.draw.txt",
            r"c:\work\my game\art\a.draw.txt",
        ];
        for path in given {
            assert_eq!(inside(root, path).unwrap(), want, "{path}");
        }
        let long = Path::new(r"\\?\C:\work\My Game");
        assert_eq!(inside(long, given[2]).unwrap(), long.join("art/a.draw.txt"));
        for path in [
            "C:/work/My Game 2/a.txt",
            "C:/work/My Game/../a.txt",
            "C:/work/My Game//../a.txt",
            "C:/work/My Game/C:/a.txt",
            "D:/a.txt",
            "/a.txt",
            "../a.txt",
        ] {
            assert_eq!(inside(root, path).unwrap_err().code, "bad_path", "{path}");
        }
    }
}

/// A game further in than the chat's folder is found and worked on.
#[cfg(test)]
mod folder_tests {
    use super::*;

    const GAME: &str = r#"{"start_scene":"scenes/main.scene.json"}"#;

    fn put(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn tools(folder: &Path) -> GameTools {
        let folder = folder.to_path_buf();
        GameTools::new(
            Arc::new(move |_: &str| Some(folder.clone())),
            Arc::new(|| unreachable!("no player is started")),
        )
    }

    fn caller() -> Caller {
        Caller { chat_id: Some("c".into()), name: "Agent".into() }
    }

    fn said(tools: &GameTools, name: &str, args: Value) -> Value {
        let out = tools.call(&caller(), name, &args).unwrap();
        serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn the_one_game_in_a_subfolder_is_the_chats_game() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "game/game.json", GAME);
        put(dir.path(), "game/scenes/main.scene.json", "the scene");
        put(dir.path(), "models/tent.obj", "v 0 0 0");
        let tools = tools(dir.path()).with_user_view(Arc::new(|root: &Path| {
            Some(format!("{} open", root.ends_with("game")))
        }));
        assert_eq!(tools.list(&caller()).len(), CORE.len());
        let status = said(&tools, "game_status", json!({}));
        assert_eq!((&status["game"], &status["paths_start_in"]), (&json!(true), &json!("game")));
        assert_eq!(status["user_sees"], "true open");
        // A path from the game's folder on, from the chat's, or a full one.
        let full = dir.path().join("game/scenes/main.scene.json");
        let full = full.to_string_lossy().into_owned();
        for file in ["scenes/main.scene.json", "game/scenes/main.scene.json", full.as_str()] {
            let out = tools.call(&caller(), "scene_read", &json!({ "file": file })).unwrap();
            assert_eq!(out.content[0]["text"], "the scene", "{file}");
        }
        // Assets beside the game stay within reach.
        let at = |file: &str| tools.asset_root(&caller(), dir.path(), &json!({ "file": file }));
        assert_eq!(at("models/tent.obj"), dir.path());
        assert_eq!(at("models/new.model.txt"), dir.path());
        for file in ["assets/models/new.model.txt", "game/assets/new.model.txt", "new.model.txt"] {
            assert_eq!(at(file), dir.path().join("game"), "{file}");
        }
    }

    #[test]
    fn of_several_games_the_chat_picks_one() {
        let dir = tempfile::tempdir().unwrap();
        for game in ["game", "apps/camp"] {
            put(dir.path(), &format!("{game}/game.json"), GAME);
            put(dir.path(), &format!("{game}/scenes/main.scene.json"), game);
        }
        let tools = tools(dir.path());
        let scene = json!({ "file": "scenes/main.scene.json" });
        assert_eq!(tools.list(&caller()).len(), OUTSIDE_A_GAME.len());
        let status = said(&tools, "game_status", json!({}));
        assert_eq!(status["games"], json!(["game", "apps/camp"]));
        assert_eq!(said(&tools, "scene_read", scene.clone())["error"]["code"], "several_games");
        let wrong = said(&tools, "game_status", json!({ "game": "apps/cmp" }));
        assert_eq!(wrong["error"]["code"], "unknown_game");
        let status = said(&tools, "game_status", json!({ "game": "apps/camp" }));
        assert_eq!(status["paths_start_in"], "apps/camp");
        let out = tools.call(&caller(), "scene_read", &scene).unwrap();
        assert_eq!(out.content[0]["text"], "apps/camp");
        assert_eq!(tools.list(&caller()).len(), CORE.len());
    }

    #[test]
    fn a_model_that_cannot_see_gets_words() {
        let dir = tempfile::tempdir().unwrap();
        let square = image::RgbaImage::from_fn(64, 64, |x, y| {
            let on = (16..48).contains(&x) && (16..48).contains(&y);
            image::Rgba(if on { [90, 120, 200, 255] } else { [255; 4] })
        });
        square.save(dir.path().join("a.png")).unwrap();
        let args = json!({ "reference": "a.png", "render": "a.png" });
        let images = |tools: &GameTools| {
            let out = tools.call(&caller(), "picture_compare", &args).unwrap();
            assert!(!out.is_error, "{:?}", out.content);
            let blind = out
                .content
                .iter()
                .any(|b| b["text"].as_str().is_some_and(|t| t.contains("cannot see pictures")));
            (out.content.iter().filter(|b| b["type"] == "image").count(), blind)
        };
        assert_eq!(images(&tools(dir.path())), (1, false));
        assert_eq!(images(&tools(dir.path()).with_vision(Arc::new(|_| false))), (0, true));
    }
}

#[cfg(test)]
mod qp_button_tests {
    use super::qa_level_for;

    #[test]
    fn the_qp_button_makes_the_gate_thorough() {
        assert_eq!(qa_level_for(0, false), 0);
        assert_eq!(qa_level_for(1, false), 1);
        assert_eq!(qa_level_for(0, true), 2);
        assert_eq!(qa_level_for(1, true), 2);
        assert_eq!(qa_level_for(2, true), 2);
    }
}

#[cfg(test)]
mod picture_tool_tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn figure(body: [u8; 3]) -> RgbaImage {
        RgbaImage::from_fn(120, 200, |x, y| {
            if (40..80).contains(&x) && (30..170).contains(&y) {
                let shade = 1.0 - (x - 40) as f32 / 80.0;
                Rgba([
                    (body[0] as f32 * shade) as u8,
                    (body[1] as f32 * shade) as u8,
                    (body[2] as f32 * shade) as u8,
                    255,
                ])
            } else {
                Rgba([255, 255, 255, 255])
            }
        })
    }

    /// Both tools as an agent calls them: files in, numbers, a sheet and a
    /// saved file out; a chat cannot write outside its folder or the
    /// render's folder.
    #[test]
    fn pictures_are_checked_and_compared_through_the_tools() {
        let dir = std::env::temp_dir().join(format!("bhippi-picture-tools-{}", std::process::id()));
        let elsewhere = dir.join("elsewhere");
        let project = dir.join("project");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        figure([200, 120, 80]).save(project.join("reference.png")).unwrap();
        // The render lives outside the chat's folder, as agents' renders do.
        let render = elsewhere.join("render.png");
        figure([60, 90, 210]).save(&render).unwrap();
        RgbaImage::from_pixel(64, 64, Rgba([30, 30, 30, 255]))
            .save(project.join("empty.png"))
            .unwrap();

        let folder = project.clone();
        let tools = GameTools::new(
            Arc::new(move |_: &str| Some(folder.clone())),
            Arc::new(|| unreachable!("the picture tools start no player")),
        );
        let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };
        let text = |o: &ToolOutput| -> Value {
            serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
        };

        let empty = tools.call(&caller, "picture_check", &json!({ "path": "empty.png" })).unwrap();
        assert!(!empty.is_error);
        assert_eq!(text(&empty)["picture"]["problems"][0]["code"], "nothing_drawn");

        let good = tools
            .call(&caller, "picture_check", &json!({ "path": render.to_string_lossy() }))
            .unwrap();
        assert_eq!(text(&good)["picture"]["problems"], json!([]));

        let sheet = elsewhere.join("sheet.png");
        let args = json!({ "reference": "reference.png", "render": render.to_string_lossy(), "save": sheet.to_string_lossy() });
        let cmp = tools.call(&caller, "picture_compare", &args).unwrap();
        assert!(!cmp.is_error, "{:?}", cmp.content);
        let v = text(&cmp);
        let score = v["comparison"]["score"].as_f64().unwrap();
        assert!(score > 50.0 && score < 95.0, "same outline, other colour: {score}");
        assert_eq!(cmp.content[1]["type"], "image");
        assert!(image::open(&sheet).unwrap().width() > 240);

        let stray = dir.join("stray.png");
        let args = json!({ "reference": "reference.png", "render": render.to_string_lossy(), "save": stray.to_string_lossy() });
        let refused = tools.call(&caller, "picture_compare", &args).unwrap();
        assert!(refused.is_error);
        assert!(!stray.exists());

        let missing = tools.call(&caller, "picture_check", &json!({ "path": "nope.png" })).unwrap();
        assert_eq!(text(&missing)["error"]["code"], "bad_picture");
        std::fs::remove_dir_all(dir).ok();
    }

    /// A stand-in for Blender: each run saves the next result beside a
    /// `.blend`.
    struct FakeBlender {
        root: PathBuf,
        results: std::sync::Mutex<Vec<Vec<u8>>>,
    }

    impl bhippi_mcp::AppsOps for FakeBlender {
        fn enabled(&self) -> bool {
            true
        }
        fn list(&self) -> Vec<bhippi_computer::apps::AppEntry> {
            vec![bhippi_computer::apps::AppEntry {
                name: "Blender".into(),
                exe: "blender.exe".into(),
                recipe: Some("blender"),
            }]
        }
        fn launch(&self, _: &bhippi_computer::apps::AppEntry, _: &[String]) -> Result<u32, String> {
            Err("not this way".into())
        }
        fn run(
            &self,
            spec: &bhippi_computer::apps::RunSpec,
        ) -> Result<bhippi_computer::apps::RunOutcome, String> {
            let glb = self.root.join("assets/models/crate.glb");
            std::fs::write(glb.with_extension("blend"), b"BLENDER").unwrap();
            std::fs::write(glb, self.results.lock().unwrap().remove(0)).unwrap();
            Ok(bhippi_computer::apps::RunOutcome {
                exit_code: Some(0),
                timed_out: false,
                elapsed: std::time::Duration::from_secs(1),
                stdout: spec.run_dir.join("stdout.txt"),
                stderr: spec.run_dir.join("stderr.txt"),
                stdout_tail: String::new(),
                stderr_tail: String::new(),
                new_files: vec![],
            })
        }
        fn runs_dir(&self) -> PathBuf {
            self.root.join("runs")
        }
        fn runs_freely(&self, _: &str) -> bool {
            true
        }
    }

    /// C33: what Blender made passes the asset gate or is taken away again;
    /// a Blender file beside its model is no stray asset.
    #[test]
    fn what_blender_made_goes_through_the_asset_gate() {
        let root = std::env::temp_dir().join(format!("bhippi-blender-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets/models")).unwrap();
        std::fs::write(root.join("make.py"), "import bpy\n").unwrap();
        // A model with a hole, and the same one whole.
        let made = |commands: Value| {
            let dir = root.join("made");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            crate::asset_tools::AssetTools::default()
                .call(&dir, "model_run", &json!({ "file": "a.model.txt", "commands": commands }))
                .unwrap();
            std::fs::read(dir.join("a.glb")).unwrap()
        };
        let cube = "cube position=[0, 0, 0.5] size=1";
        let holed = made(json!([cube, "remove_faces faces=[1]"]));
        let whole = made(json!([cube]));
        let blender = Arc::new(FakeBlender {
            root: root.clone(),
            results: std::sync::Mutex::new(vec![holed, whole]),
        });
        let approvals = Arc::new(bhippi_mcp::Approvals::new());
        let folder = root.clone();
        let tools = GameTools::new(
            Arc::new(move |_: &str| Some(folder.clone())),
            Arc::new(|| unreachable!("no player is started")),
        )
        .with_blender(bhippi_mcp::AppTools::new(blender, Some(approvals.clone())));
        let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };
        let args = json!({ "file": "assets/models/crate.glb", "script": "make.py" });
        let run = || {
            std::thread::scope(|t| {
                let call = t.spawn(|| tools.call(&caller, "blender_run", &args).unwrap());
                let asked = std::time::Instant::now();
                while approvals.pending().is_empty() && !call.is_finished() {
                    assert!(asked.elapsed().as_secs() < 10, "the user was not asked");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                for card in approvals.pending() {
                    approvals.answer(card.id, bhippi_mcp::ApprovalAnswer::Once);
                }
                call.join().unwrap()
            })
        };
        let glb = root.join("assets/models/crate.glb");

        let refused = run();
        assert!(refused.is_error, "{:?}", refused.content);
        assert!(refused.content[0]["text"].as_str().unwrap().contains("hole"));
        assert!(!glb.exists() && !glb.with_extension("blend").exists());

        let kept = run();
        assert!(!kept.is_error, "{:?}", kept.content);
        assert!(glb.is_file() && glb.with_extension("blend").is_file());
        let report = validate_project(&root, &bhippi_engine::registry(), &Migrations::new());
        assert!(
            !report
                .errors
                .iter()
                .any(|e| e.code == "unused_asset" && e.location.contains(".blend")),
            "{:?}",
            report.errors
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// G3.39: a reference picture is asked of a provider that can make
    /// pictures, into the project; without one the tool says so.
    #[test]
    fn a_reference_picture_is_asked_of_a_provider_that_makes_pictures() {
        let project =
            std::env::temp_dir().join(format!("bhippi-reference-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(&project).unwrap();
        let tools = |maker: Option<ImageMaker>| {
            let folder = project.clone();
            let t = GameTools::new(
                Arc::new(move |_: &str| Some(folder.clone())),
                Arc::new(|| unreachable!("no player is started")),
            );
            match maker {
                Some(m) => t.with_image_maker(m),
                None => t,
            }
        };
        let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };
        let text = |o: &ToolOutput| -> Value {
            serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
        };
        let args = json!({ "prompt": "A knight in blue plate armour", "save": "docs/reference/knight.png", "turnaround": true });

        let none = tools(None).call(&caller, "reference_image", &args).unwrap();
        assert!(none.is_error);
        assert_eq!(text(&none)["error"]["code"], "no_image_provider");

        let unsigned: ImageMaker = Arc::new(|_, _, _| Err("not signed in".into()));
        let out = tools(Some(unsigned)).call(&caller, "reference_image", &args).unwrap();
        assert_eq!(text(&out)["error"]["code"], "no_image_provider");
        assert!(text(&out)["error"]["message"].as_str().unwrap().contains("codex: not signed in"));

        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        let maker: ImageMaker = Arc::new(move |parent, provider, brief| {
            seen.lock().unwrap().push((parent.to_string(), provider.to_string(), brief));
            Ok("sub-1".into())
        });
        let t = tools(Some(maker));
        let out = t.call(&caller, "reference_image", &args).unwrap();
        assert!(!out.is_error, "{:?}", out.content);
        assert_eq!(text(&out)["chat"], "sub-1");
        assert_eq!(text(&out)["provider"], "codex");
        let (parent, provider, brief) = asked.lock().unwrap()[0].clone();
        assert_eq!((parent.as_str(), provider.as_str()), ("c", "codex"));
        let dest = project.join("docs/reference/knight.png");
        assert!(brief.contains(&dest.display().to_string()), "{brief}");
        assert!(brief.contains("A knight in blue plate armour"));
        assert!(brief.contains("front, right, back, left"));
        assert!(dest.parent().unwrap().is_dir());

        // Outside docs/reference, not a PNG, or over a picture that is there.
        for save in ["assets/knight.png", "docs/reference/knight.jpg", "docs/reference/../../k.png"]
        {
            let bad = t
                .call(&caller, "reference_image", &json!({ "prompt": "x", "save": save }))
                .unwrap();
            assert!(bad.is_error, "{save}");
        }
        std::fs::write(&dest, b"png").unwrap();
        let twice = t.call(&caller, "reference_image", &args).unwrap();
        assert_eq!(text(&twice)["error"]["code"], "exists");
        assert_eq!(asked.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(project).ok();
    }
}

/// Harness plan H4.1: a chat outside a game lists only `game_status` (and
/// pays only its tokens); a game's folder lists the core; the rest are
/// reported as unlisted so the server's `more_tools` reaches them.
#[cfg(test)]
mod listing_tests {
    use super::*;
    use bhippi_mcp::budget::tool_tokens;

    /// Most estimated tokens the game tools may add to a chat outside a
    /// game, on every request for agents without tool search. Trim
    /// descriptions to lower it, never raise it.
    const OUTSIDE_BUDGET: usize = 200;

    #[test]
    fn outside_a_game_lists_game_status_only_inside_the_core_and_the_rest_stay_callable() {
        let dir = std::env::temp_dir().join(format!("bhippi-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.clone();
        let tools = GameTools::new(
            Arc::new(move |_: &str| Some(folder.clone())),
            Arc::new(|| unreachable!("listing starts no player")),
        );
        let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };

        let outside = tools.list(&caller);
        let names: Vec<&str> = outside.iter().filter_map(|d| d["name"].as_str()).collect();
        assert_eq!(names, OUTSIDE_A_GAME.to_vec());
        let outside_tokens = tool_tokens(&outside);
        println!("outside a game: {} tools, {outside_tokens} tok", names.len());
        assert!(outside_tokens <= OUTSIDE_BUDGET, "{outside_tokens} > {OUTSIDE_BUDGET}");
        let hidden = tools.unlisted(&caller);
        assert!(hidden.iter().any(|d| d["name"] == "game_plan_read"));
        assert_eq!(hidden.len() + outside.len(), tools.all_definitions().len());

        // An unlisted tool still answers a direct call (more_tools calls it so).
        let run = tools.call(&caller, "game_plan_read", &json!({})).unwrap();
        assert!(!run.content.is_empty());

        // Once the folder holds a game, the core is listed.
        std::fs::write(dir.join("game.json"), "{}").unwrap();
        let inside = tools.list(&caller);
        println!("in a game: {} tools, {} tok", inside.len(), tool_tokens(&inside));
        assert_eq!(inside.len(), CORE.len());
        assert!(inside.iter().all(|d| CORE.contains(&d["name"].as_str().unwrap())));
        assert!(CORE.iter().all(|n| NAMES.contains(n)));
        let hidden = tools.unlisted(&caller);
        assert_eq!(hidden.len() + inside.len(), tools.all_definitions().len());
        // The benchmark has no more_tools: it lists them all.
        let folder = dir.clone();
        let bench = GameTools::new(
            Arc::new(move |_: &str| Some(folder.clone())),
            Arc::new(|| unreachable!("listing starts no player")),
        )
        .unattended();
        assert!(bench.list(&caller).len() > NAMES.len() && bench.unlisted(&caller).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a schema holds that some provider refuses or guesses at: Gemini
    /// and OpenAI-style models want one plain type everywhere, the items of
    /// every list, and no unions or references.
    fn unportable(at: &str, schema: &Value, out: &mut Vec<String>) {
        if !schema["type"].is_string() {
            out.push(format!("{at}: no single type"));
        }
        for k in ["anyOf", "oneOf", "allOf", "not", "$ref", "const", "patternProperties"] {
            if schema.get(k).is_some() {
                out.push(format!("{at}: {k}"));
            }
        }
        if schema["type"] == "array" {
            match schema.get("items") {
                Some(items) => unportable(&format!("{at}[]"), items, out),
                None => out.push(format!("{at}: a list without items")),
            }
        }
        for (name, part) in schema["properties"].as_object().into_iter().flatten() {
            unportable(&format!("{at}.{name}"), part, out);
        }
        for need in schema["required"].as_array().into_iter().flatten() {
            if schema["properties"].get(need.as_str().unwrap_or_default()).is_none() {
                out.push(format!("{at}: requires unknown {need}"));
            }
        }
    }

    /// Every provider's agent can call every engine tool, not only Claude's.
    #[test]
    fn every_tool_suits_every_provider() {
        let tools = GameTools::new(
            Arc::new(|_: &str| None),
            Arc::new(|| unreachable!("listing starts no player")),
        );
        let mut bad = Vec::new();
        for d in tools.all_definitions() {
            let name = d["name"].as_str().unwrap();
            // Gemini allows 63 characters with its `mcp_bhippi_` in front.
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            if name.len() > 50 || !name.chars().all(plain) {
                bad.push(format!("{name}: name"));
            }
            unportable(name, &d["inputSchema"], &mut bad);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// `scene_set_component` says its value is an object: true of them all.
    #[test]
    fn every_component_is_an_object() {
        let mut generator = schemars::SchemaGenerator::default();
        let all = bhippi_engine::registry().component_schemas(&mut generator);
        let defs = generator.definitions().clone();
        for (name, schema) in all {
            let target = schema["$ref"]
                .as_str()
                .and_then(|r| defs.get(r.rsplit('/').next().unwrap()))
                .unwrap_or(&schema);
            assert!(target["type"] == "object", "{name}: {target}");
        }
    }

    /// Settings Blender preference, read per call.
    struct Prefers(bool);

    impl bhippi_mcp::AppsOps for Prefers {
        fn enabled(&self) -> bool {
            true
        }
        fn list(&self) -> Vec<bhippi_computer::apps::AppEntry> {
            Vec::new()
        }
        fn launch(&self, _: &bhippi_computer::apps::AppEntry, _: &[String]) -> Result<u32, String> {
            Err("idle".into())
        }
        fn run(
            &self,
            _: &bhippi_computer::apps::RunSpec,
        ) -> Result<bhippi_computer::apps::RunOutcome, String> {
            Err("idle".into())
        }
        fn runs_dir(&self) -> PathBuf {
            std::env::temp_dir()
        }
        fn runs_freely(&self, _: &str) -> bool {
            false
        }
        fn prefers_blender(&self) -> bool {
            self.0
        }
    }

    /// Agents name files as their shell does; only those of the project count.
    #[test]
    fn a_whole_path_inside_the_project_is_understood() {
        let root = Path::new(if cfg!(windows) { r"D:\games\one" } else { "/games/one" });
        let whole = |rel: &str| format!("{}/{rel}", root.display());
        let there = root.join("art/a.png");
        assert_eq!(inside(root, "art/a.png").unwrap(), there);
        assert_eq!(inside(root, &whole("art/a.png")).unwrap(), there);
        if cfg!(windows) {
            for p in
                [r"D:\games\one\art\a.png", "d:/Games/One/art/a.png", r"\\?\D:\games\one\art\a.png"]
            {
                assert_eq!(inside(root, p).unwrap(), there, "{p}");
            }
        }
        for p in [
            "../a.png",
            &whole("../a.png"),
            &whole(""),
            "D:/games/one-more/a.png",
            "/etc/a.png",
            "C:/a.png",
        ] {
            assert_eq!(inside(root, p).unwrap_err().code, "bad_path", "{p}");
        }
        // In all that is asked for; what is no path is left as it is.
        let text = format!("{}\nsecond line", whole("a.txt"));
        let args = json!({ "file": whole("a.draw.txt"), "files": [whole("b.png"), "c.png"], "n": 3, "text": text });
        let mut short = args.clone();
        short_paths(root, &mut short);
        assert_eq!(
            short,
            json!({ "file": "a.draw.txt", "files": ["b.png", "c.png"], "n": 3, "text": text })
        );
    }

    /// Harness plan H4.4: tool texts never depend on a setting (the tool
    /// list stays cache-stable); the Blender preference is said in the
    /// instructions instead.
    #[test]
    fn tool_texts_do_not_change_with_the_blender_setting() {
        let dir = std::env::temp_dir().join(format!("bhippi-stable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("game.json"), "{}").unwrap();
        let caller = Caller { chat_id: Some("c".into()), name: "Agent".into() };
        let tools = |prefers: bool| {
            let folder = dir.clone();
            GameTools::new(
                Arc::new(move |_: &str| Some(folder.clone())),
                Arc::new(|| unreachable!("listing starts no player")),
            )
            .with_blender(bhippi_mcp::AppTools::new(Arc::new(Prefers(prefers)), None))
        };
        let (off, on) = (tools(false), tools(true));
        assert_eq!(off.list(&caller), on.list(&caller));
        assert!(!off.instructions(&caller).unwrap().contains("prefers Blender"));
        assert!(on.instructions(&caller).unwrap().contains("prefers Blender"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
