//! Open models on this PC (`docs/local-models-plan.md`): which there are,
//! where their files are, how much context and graphics memory each gets,
//! and what OpenCode is told about them.
//!
//! [`hub`] finds and downloads them; [`server`] loads and ejects them; [`relay`] stands between OpenCode and
//! the model, so a message waits for a model that is still loading and the
//! real speed is known.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, PoisonError, RwLock};

use bhippi_adapters::AcpAgentConfig;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub mod hub;
pub mod others;
pub mod relay;
pub mod server;

/// The agent id of chats that use these models.
pub const AGENT: &str = "open-models";

pub struct LocalModel {
    pub id: &'static str,
    pub name: &'static str,
    pub port: u16,
    /// `owner/repo:quant` on Hugging Face.
    pub repo: &'static str,
    /// Most of it is experts, which may stay in the PC's own memory.
    pub experts: bool,
    /// It reads pictures.
    pub sees: bool,
    /// The most context the model was made for.
    pub max_context: u32,
    /// The names of its files, for a model that was picked from Hugging
    /// Face: the first part, then the part that reads pictures.
    pub file: Option<&'static str>,
    pub eyes: Option<&'static str>,
    /// How big all its files are together; 0: not known.
    pub size: u64,
}

impl LocalModel {
    /// `owner/repo` on Hugging Face.
    pub fn hub_id(&self) -> &'static str {
        self.repo.split_once(':').map_or(self.repo, |(id, _)| id)
    }

    /// The name OpenCode knows it by, as stored with a chat.
    pub fn choice(&self) -> String {
        format!("bhippi-{}/{}", self.port, self.id)
    }
}

/// The models Bhippi always lists.
const OWN: &[LocalModel] = &[
    LocalModel {
        id: "qwen4",
        name: "Qwen4 35B",
        port: 8080,
        repo: "unsloth/Qwen4-35B-A3B-GGUF:UD-Q4_K_M",
        experts: true,
        sees: true,
        max_context: 1_048_576,
        file: None,
        eyes: None,
        size: 36_100_000_000,
    },
    LocalModel {
        id: "qwen36",
        name: "Qwen3.6 35B",
        port: 18081,
        repo: "unsloth/Qwen3.6-35B-A3B-GGUF:UD-IQ4_XS",
        experts: true,
        sees: true,
        max_context: 262_144,
        file: None,
        eyes: None,
        size: 0,
    },
    LocalModel {
        id: "coder",
        name: "Qwen2.5 Coder 1.5B",
        port: 18082,
        repo: "Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF:Q4_K_M",
        experts: false,
        sees: false,
        max_context: 32_768,
        file: None,
        eyes: None,
        size: 0,
    },
];

/// The setting that keeps the models the user picked from Hugging Face.
pub const SETTING: &str = "local_models.added";
/// The first port of the models the user added.
const FIRST_PORT: u16 = 18_110;

/// A model the user picked from Hugging Face, as it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    id: String,
    name: String,
    port: u16,
    repo: String,
    file: String,
    #[serde(default)]
    eyes: Option<String>,
    #[serde(default)]
    experts: bool,
    max_context: u32,
    #[serde(default)]
    size: u64,
}

struct Added {
    saved: Vec<Saved>,
    models: Vec<&'static LocalModel>,
}

static ADDED: RwLock<Added> = RwLock::new(Added { saved: Vec::new(), models: Vec::new() });

/// A model lives as long as the app: chats, servers and pages point at it.
/// There are only ever a few.
fn keep(saved: &Saved) -> &'static LocalModel {
    static KEPT: LazyLock<std::sync::Mutex<Vec<(Saved, &'static LocalModel)>>> =
        LazyLock::new(Default::default);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, model)) = kept.iter().find(|(s, _)| s == saved) {
        return model;
    }
    let text = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
    let model: &'static LocalModel = Box::leak(Box::new(LocalModel {
        id: text(&saved.id),
        name: text(&saved.name),
        port: saved.port,
        repo: text(&saved.repo),
        experts: saved.experts,
        sees: saved.eyes.is_some(),
        max_context: saved.max_context,
        file: Some(text(&saved.file)),
        eyes: saved.eyes.as_deref().map(text),
        size: saved.size,
    }));
    kept.push((saved.clone(), model));
    model
}

/// Every model: Bhippi's own list, then what the user added.
pub fn models() -> Vec<&'static LocalModel> {
    let added = ADDED.read().unwrap_or_else(PoisonError::into_inner);
    OWN.iter().chain(added.models.iter().copied()).collect()
}

pub fn by_id(id: &str) -> Option<&'static LocalModel> {
    models().into_iter().find(|m| m.id == id)
}

/// The model of this repository and version, when it is in the list.
pub fn by_repo(id: &str, quant: &str) -> Option<&'static LocalModel> {
    let repo = format!("{id}:{quant}");
    models().into_iter().find(|m| m.repo.eq_ignore_ascii_case(&repo))
}

/// Takes over the saved models.
pub fn restore(json: &str) {
    let saved: Vec<Saved> = serde_json::from_str(json).unwrap_or_default();
    set_added(saved.into_iter().filter(|s| hub::valid_id(hub_id(&s.repo))).collect());
}

fn hub_id(repo: &str) -> &str {
    repo.split_once(':').map_or(repo, |(id, _)| id)
}

/// Gives back what to save.
fn set_added(saved: Vec<Saved>) -> String {
    let json = serde_json::to_string(&saved).unwrap_or_default();
    let models = saved.iter().map(keep).collect();
    *ADDED.write().unwrap_or_else(PoisonError::into_inner) = Added { saved, models };
    others::list_changed();
    json
}

fn added() -> Vec<Saved> {
    ADDED.read().unwrap_or_else(PoisonError::into_inner).saved.clone()
}

/// Puts a version of a model in the list, with what to save. One that is in
/// it already is given back as it is.
pub fn add(detail: &hub::Detail, version: usize) -> Option<(&'static LocalModel, Option<String>)> {
    let version = detail.versions.get(version)?;
    let id = &detail.found.id;
    if let Some(model) = by_repo(id, &version.quant) {
        return Some((model, None));
    }
    let mut saved = added();
    let port = (FIRST_PORT..).find(|p| saved.iter().all(|s| s.port != *p))?;
    // Two versions of one model are told apart by their version.
    let name = short_name(id);
    let twin = models().iter().any(|m| m.name == name);
    let name = if twin { format!("{name} {}", version.quant) } else { name };
    let slug: String = format!("{id}-{}", version.quant)
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let new = Saved {
        id: slug,
        name,
        port,
        repo: format!("{id}:{}", version.quant),
        file: version.parts[0].name().to_string(),
        eyes: detail.eyes.as_ref().map(|e| e.name().to_string()),
        experts: detail.found.experts,
        max_context: if detail.found.context == 0 { 32_768 } else { detail.found.context },
        size: version.size() + detail.eyes.as_ref().map_or(0, |e| e.size),
    };
    saved.push(new.clone());
    let json = set_added(saved);
    Some((keep(&new), Some(json)))
}

/// Takes a model the user added out of the list and off the disk (only out
/// of Bhippi's own folder); gives back what to save.
pub fn remove(model: &'static LocalModel) -> Option<String> {
    let mut saved = added();
    let before = saved.len();
    saved.retain(|s| s.id != model.id);
    if saved.len() == before {
        return None;
    }
    server::eject(model);
    server::cancel_download(model);
    let id = model.hub_id();
    let folder = hub::folder(id);
    if saved.iter().any(|s| hub_id(&s.repo) == id) {
        // Another version of it stays, and shares the part for pictures.
        let mut found = Vec::new();
        walk(&folder, 0, &mut found);
        let stem =
            model.file.map(|f| f.split("-00001-of-").next().unwrap_or(f)).unwrap_or(model.id);
        for path in found {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.starts_with(stem) {
                let _ = std::fs::remove_file(path);
            }
        }
    } else if hub::valid_id(id) && folder.is_dir() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    Some(set_added(saved))
}

/// "unsloth/Qwen3.5-9B-GGUF" is "Qwen3.5 9B".
pub fn short_name(id: &str) -> String {
    let repo = id.rsplit('/').next().unwrap_or(id);
    let at = repo.to_lowercase().rfind("gguf").unwrap_or(repo.len());
    let name = repo[..at].trim_end_matches(['-', '_', '.', ' ']);
    let name = if name.is_empty() { repo } else { name };
    name.replace(['-', '_'], " ").replace("gpt oss", "gpt-oss")
}

/// The model a chat's choice names; no choice is the first one.
pub fn chosen(model: Option<&str>) -> Option<&'static LocalModel> {
    match model {
        None => OWN.first(),
        Some(choice) => models().into_iter().find(|m| m.choice() == choice || m.id == choice),
    }
}

/// `~/.cache/bhippi`: the runtimes, and models put there by hand.
pub fn root() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join(".cache/bhippi")
}

/// The program that runs models: the newest engine Bhippi fetched, else the
/// one put there by hand for the graphics card or for the processor alone.
pub fn runtime(gpu: bool) -> Option<PathBuf> {
    let number = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().ok()
    };
    let engines = std::fs::read_dir(hub::engines()).into_iter().flatten().flatten();
    let newest = engines.map(|e| e.path()).filter(|p| number(p).is_some()).max_by_key(number);
    newest
        .and_then(|dir| engine_in(&dir))
        .or_else(|| engine_in(&root().join(if gpu { "llama-vulkan" } else { "llama-cpu" })))
}

/// The server program in a folder or one below it.
fn engine_in(folder: &Path) -> Option<PathBuf> {
    let exe = format!("llama-server{}", std::env::consts::EXE_SUFFIX);
    let below = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(folder.to_path_buf())
        .chain(below.flat_map(|dir| [dir.join("bin"), dir]))
        .map(|dir| dir.join(&exe))
        .find(|path| path.is_file())
}

/// A model's files on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub model: PathBuf,
    /// The part that reads pictures.
    pub eyes: Option<PathBuf>,
}

/// Where Hugging Face keeps a model's repository on this PC.
fn hub_folder(model: &LocalModel) -> Option<PathBuf> {
    let (repo, _) = model.repo.split_once(':')?;
    let home = std::env::home_dir()?;
    let hub = std::env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HF_HOME").map(|d| PathBuf::from(d).join("hub")))
        .unwrap_or_else(|| home.join(".cache/huggingface/hub"));
    Some(hub.join(format!("models--{}", repo.replace('/', "--"))))
}

/// Where the model's files are: Bhippi's folder, Hugging Face's own or LM
/// Studio's.
pub fn files(model: &LocalModel) -> Option<Files> {
    let (repo, quant) = model.repo.split_once(':')?;
    let own = hub::folder(repo);
    let hub = hub_folder(model)?.join("snapshots");
    if let Some(file) = model.file {
        let studio = std::env::home_dir()?.join(".lmstudio/models").join(repo);
        return [own, hub, studio].iter().find_map(|dir| find_exactly(dir, file, model.eyes));
    }
    let name = repo.rsplit('/').next().unwrap_or(repo).trim_end_matches("-GGUF");
    find_in(&own, name, quant)
        .or_else(|| find_in(&hub, name, quant))
        .or_else(|| find_in(&root().join("models"), name, quant))
}

/// These files, all parts of the model and the part for pictures too.
fn find_exactly(folder: &Path, file: &str, eyes: Option<&str>) -> Option<Files> {
    let mut found = Vec::new();
    walk(folder, 4, &mut found);
    let named = |name: &str| {
        found.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == name)).cloned()
    };
    let model = named(file).filter(|p| whole(p, &file.to_ascii_lowercase()))?;
    let eyes = match eyes {
        Some(name) => Some(named(name)?),
        None => None,
    };
    Some(Files { model, eyes })
}

fn find_in(folder: &Path, name: &str, quant: &str) -> Option<Files> {
    let mut found = Vec::new();
    walk(folder, 4, &mut found);
    let lower = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let (name, quant) = (name.to_ascii_lowercase(), quant.to_ascii_lowercase());
    let model = found
        .iter()
        .filter(|p| {
            let file = lower(p);
            file.starts_with(&name) && file.contains(&quant) && whole(p, &file)
        })
        .min()?
        .clone();
    // Beside the model or in the folder above it, so never another model's.
    let near = |p: &&PathBuf| {
        lower(p).starts_with("mmproj")
            && p.parent().is_some_and(|dir| {
                model.parent() == Some(dir) || model.parent().and_then(Path::parent) == Some(dir)
            })
            && !folder.ends_with("models")
    };
    let eyes = found.iter().filter(near).min().cloned();
    Some(Files { model, eyes })
}

/// A first or only part whose other parts are there too.
fn whole(path: &Path, file: &str) -> bool {
    let Some((_, tail)) = file.split_once("-00001-of-") else {
        return !file.contains("-of-0");
    };
    let Some(parts) = tail.strip_suffix(".gguf").and_then(|n| n.parse::<u32>().ok()) else {
        return false;
    };
    let own = path.to_string_lossy();
    (2..=parts).all(|n| Path::new(&own.replace("-00001-of-", &format!("-{n:05}-of-"))).is_file())
}

fn walk(folder: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) {
            out.push(path);
        }
    }
}

/// How a model is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub gpu: bool,
    pub context: u32,
    /// The context is kept in half the memory.
    pub small_cache: bool,
    /// Graphics memory the runtime leaves alone, in MiB, by its own count.
    pub leave: u32,
}

/// Graphics memory always left for everything else, in MiB: this PC's
/// driver has crashed when it ran full.
const SPARE: u32 = 1_536;

/// Picks the context by the graphics memory that is free: `free` as the
/// driver says, `seen` as the runtime does (it does not see what other
/// programs hold, so the difference is left alone too).
pub fn plan(model: &LocalModel, free: Option<u32>, seen: Option<u32>) -> Plan {
    let free = free.or(seen).unwrap_or(0);
    let hidden = seen.map_or(0, |seen| seen.saturating_sub(free));
    // What the model takes beside its context with every expert in the PC's
    // own memory, and with that the room for context.
    let (gpu, context, small_cache) = match free {
        f if f >= 7_000 => (true, 131_072, true),
        f if f >= 5_000 => (true, 65_536, false),
        f if f >= 4_500 => (true, 32_768, false),
        f if f >= 3_000 && !model.experts => (true, 32_768, false),
        _ => (false, 32_768, false),
    };
    let context = context.min(model.max_context);
    Plan { gpu, context, small_cache: small_cache && context > 65_536, leave: SPARE + hidden }
}

impl Plan {
    pub fn mode(&self) -> &'static str {
        if self.gpu { "Hybrid" } else { "CPU" }
    }

    /// The runtime's arguments besides the model's files. How many layers
    /// and experts go to the graphics card is left to the runtime, which
    /// fits them to the memory that `leave` allows.
    pub fn args(&self, port: u16) -> Vec<String> {
        let mut args: Vec<String> = [
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "-c",
            &self.context.to_string(),
            "-np",
            "1",
            "--cache-reuse",
            "256",
        ]
        .map(String::from)
        .into();
        if self.gpu {
            args.extend(["-fit", "on", "-fitt", &self.leave.to_string()].map(String::from));
        } else {
            args.extend(["-ngl", "0"].map(String::from));
        }
        if self.small_cache {
            args.extend(["-ctk", "q8_0", "-ctv", "q8_0"].map(String::from));
        }
        args
    }
}

/// OpenCode, told about these models at every start (see [`settings`]).
pub fn agent() -> AcpAgentConfig {
    let mut config = AcpAgentConfig::new(AGENT, "Open Models", "opencode", ["acp"]);
    config.env_now = Some(|| {
        let relay = relay::port();
        let settings = settings(relay, server::context_for);
        vec![("OPENCODE_CONFIG_CONTENT".into(), settings.to_string())]
    });
    config
}

/// What a small model is told instead of OpenCode's long text.
const SYSTEM: &str = "You are a coding agent in Bhippi OS, working in the user's project folder. \
    Do what the user asks, then say briefly what you did.\n\
    - Use tools to look before you answer or change anything; never guess a file's content.\n\
    - Read only the part of a file you need, and search before reading whole files.\n\
    - Use edit for existing files and write for new ones. Keep the project's style.\n\
    - Check your change by running the project's own test or build when there is one.\n\
    - For a big reading job over many files, start one sub-chat with subchat_spawn and use its \
    answer.\n\
    - If a tool fails, read the error and try another way; do not repeat the same call.\n\
    - Other Bhippi tools are reached with more_tools: give a name to see its parameters, then \
    the name with arguments to run it.";

/// OpenCode tools these models do without: each costs context in every
/// request, Bhippi has its own for most, and `execute` hides all tools in
/// a script a small model cannot write.
const LEFT_OUT: [&str; 9] = [
    "execute",
    "skill",
    "websearch",
    "webfetch",
    "subagent",
    "question",
    "automation_*",
    "opencode_*",
    "worktree*",
];

/// OpenCode's settings: the models behind the relay, each with the context
/// it really has, a short text and few tools.
fn settings(relay: u16, context: impl Fn(&LocalModel) -> u32) -> Value {
    let providers: serde_json::Map<String, Value> = models()
        .into_iter()
        .map(|m| {
            let context = context(m);
            let input: &[&str] = if m.sees { &["text", "image"] } else { &["text"] };
            let provider = json!({
                "name": "Open Models",
                "package": "@ai-sdk/openai-compatible",
                "settings": { "baseURL": format!("http://127.0.0.1:{relay}/m/{}/v1", m.port) },
                "models": { (m.id): {
                    "name": m.name,
                    "capabilities": { "tools": true, "input": input, "output": ["text"] },
                    "limit": { "context": context, "output": (context / 8).clamp(2_048, 8_192) },
                } },
            });
            (format!("bhippi-{}", m.port), provider)
        })
        .chain(others::providers(relay))
        .collect();
    let names: Vec<&String> = providers.keys().collect();
    let permissions: Vec<Value> = LEFT_OUT
        .iter()
        .map(|tool| json!({ "action": tool, "resource": "*", "effect": "deny" }))
        .collect();
    json!({
        "enabled_providers": names,
        "providers": providers,
        "model": OWN[0].choice(),
        "permissions": permissions,
        // Bhippi names its chats itself; a second request would also push
        // the chat out of the model's memory.
        "agents": { "build": { "system": SYSTEM }, "title": { "disabled": true } },
        // Longer results go to a file the model can search.
        "tool_output": { "max_lines": 400, "max_bytes": 12_000 },
        // Summarised near the end, not beside the work: a second request
        // would push the chat out of the model's memory.
        "compaction": { "background": false, "buffer": "15%", "keep": { "tokens": 4_000 } },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_chat_catalog_is_loopback_only() {
        let settings = settings(4_000, |_| 65_536);
        assert_eq!(settings["model"], "bhippi-8080/qwen4");
        assert!(settings["enabled_providers"].as_array().unwrap().len() >= OWN.len());
        for model in OWN {
            let provider = &settings["providers"][format!("bhippi-{}", model.port)];
            let url = format!("http://127.0.0.1:4000/m/{}/v1", model.port);
            assert_eq!(provider["settings"]["baseURL"], url);
            assert_eq!(provider["models"][model.id]["name"], model.name);
            assert_eq!(provider["models"][model.id]["limit"]["context"], 65_536);
        }
    }

    #[test]
    fn context_follows_the_free_graphics_memory() {
        let qwen = &OWN[0];
        let at = |free| plan(qwen, Some(free), Some(9_500));
        assert_eq!((at(9_000).context, at(9_000).small_cache), (131_072, true));
        assert_eq!((at(5_700).context, at(5_700).gpu), (65_536, true));
        assert_eq!((at(4_600).context, at(4_600).gpu), (32_768, true));
        assert!(!at(3_200).gpu, "too little: the processor alone");
        // What others hold and the runtime cannot see is left alone.
        assert_eq!(at(5_700).leave, SPARE + 3_800);
        // No model gets more than it was made for.
        assert_eq!(plan(&OWN[2], Some(9_000), None).context, 32_768);
        assert!(!plan(&OWN[2], Some(9_000), None).small_cache);
        assert!(!plan(qwen, None, None).gpu, "no card");
    }

    #[test]
    fn a_model_counts_as_there_only_with_all_its_parts() {
        let dir = std::env::temp_dir().join(format!("bhippi-models-{}", std::process::id()));
        let folder = dir.join("snap/UD-Q4_K_M");
        std::fs::create_dir_all(&folder).unwrap();
        let part = |n: u32| folder.join(format!("Qwen4-35B-A3B-UD-Q4_K_M-{n:05}-of-00002.gguf"));
        std::fs::write(part(1), "x").unwrap();
        let find = || find_in(&dir, "Qwen4-35B-A3B", "UD-Q4_K_M");
        assert_eq!(find(), None);
        std::fs::write(part(2), "x").unwrap();
        std::fs::write(dir.join("snap/mmproj-BF16.gguf"), "x").unwrap();
        let files = find().unwrap();
        assert_eq!(files.model, part(1));
        assert!(files.eyes.is_some());
        assert_eq!(find_in(&dir, "Qwen3.6-35B-A3B", "UD-IQ4_XS"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_chat_names_its_model() {
        assert_eq!(chosen(None).unwrap().id, "qwen4");
        assert_eq!(chosen(Some("bhippi-18082/coder")).unwrap().id, "coder");
        assert!(chosen(Some("something/else")).is_none());
    }
}
