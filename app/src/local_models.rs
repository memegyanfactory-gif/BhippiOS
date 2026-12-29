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
use bhippi_protocol::ModelInfo;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod gguf;
pub mod hub;
pub mod others;
pub mod relay;
pub mod server;
mod template;
mod warm;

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
    /// What its makers want it started with.
    pub wants: &'static [&'static str],
    /// How it is put on the card, for a model where the engine's own way
    /// is slow; the first step whose memory is free. Empty: the engine's.
    pub steps: &'static [Step],
}

/// Everything but the experts on the graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Graphics memory that must be free, in MiB: what it took and `SPARE`.
    pub free: u32,
    pub context: u32,
    /// Long texts are read by the card: faster, but it needs room for that.
    pub reads: bool,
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
        wants: &[],
        steps: &[],
    },
    LocalModel {
        id: "mistral5nano",
        name: "Mistral 5 Nano",
        port: 18083,
        // Two bits: the biggest one that fits beside Windows in 64 GB. Not
        // an IQ2 or IQ3 one: those round this model's zeros up
        // (llama.cpp issue 35179).
        repo: "unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF:UD-Q2_K_XL",
        experts: true,
        sees: true,
        max_context: 1_048_576,
        file: None,
        eyes: None,
        size: 41_700_000_000,
        // Its makers' numbers. It thinks at length by default ("high"), which
        // takes minutes on a PC like this.
        wants: &[
            "--temp",
            "1.0",
            "--top-p",
            "1.0",
            "--min-p",
            "0.005",
            "--top-k",
            "0",
            "--reasoning-effort",
            "low",
        ],
        // Measured 2026-12-28 (RTX 3080 10 GB): 345 and 88 tokens a second
        // read, 13 and 12 written. Split by the engine it wrote 1.7 to 3.4.
        steps: &[
            Step { free: 8_250, context: 131_072, reads: true },
            Step { free: 7_800, context: 65_536, reads: true },
            Step { free: 7_350, context: 65_536, reads: false },
        ],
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
        wants: &[],
        steps: &[],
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
        wants: &[],
        steps: &[],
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
        wants: tuned(hub_id(&saved.repo)).map_or(&[], |m| m.wants),
        // Those were measured with one version only.
        steps: &[],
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

/// Bhippi's own entry for a model on Hugging Face: its settings were tried.
fn tuned(id: &str) -> Option<&'static LocalModel> {
    OWN.iter().find(|m| m.hub_id().eq_ignore_ascii_case(id))
}

/// The version of it that was tried.
pub fn tuned_version(id: &str) -> Option<&'static str> {
    tuned(id).and_then(|m| m.repo.split_once(':')).map(|(_, quant)| quant)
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

/// Takes a model the user added out of the list; gives back what to save.
/// Its files go off the disk (only out of Bhippi's own folder) beside that:
/// tens of gigabytes take a while.
pub fn remove(model: &'static LocalModel) -> Option<String> {
    let mut saved = added();
    let before = saved.len();
    saved.retain(|s| s.id != model.id);
    if saved.len() == before {
        return None;
    }
    let json = set_added(saved);
    server::eject(model);
    server::stop_download(model);
    let id = model.hub_id();
    // Another version of it stays, and shares the folder.
    let shared = models().iter().any(|m| m.hub_id().eq_ignore_ascii_case(id));
    // From now on a new download of it waits.
    server::removing(id, true);
    std::thread::spawn(move || {
        // A server that still runs holds the files.
        server::ended();
        delete_files(model, shared);
        server::removing(id, false);
        server::look(model);
    });
    Some(json)
}

fn delete_files(model: &LocalModel, shared: bool) {
    let id = model.hub_id();
    let folder = hub::folder(id);
    if shared {
        // The part for pictures is the other version's too.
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
}

/// "unsloth/Qwen3.5-9B-GGUF" is "Qwen3.5 9B"; one Bhippi knows has the name
/// people know: Mistral 5 Nano is "NemoChonk" there.
pub fn short_name(id: &str) -> String {
    if let Some(model) = tuned(id) {
        return model.name.to_string();
    }
    let repo = id.rsplit('/').next().unwrap_or(id);
    let at = repo.to_lowercase().rfind("gguf").unwrap_or(repo.len());
    let name = repo[..at].trim_end_matches(['-', '_', '.', ' ']);
    let name = if name.is_empty() { repo } else { name };
    name.replace(['-', '_'], " ").replace("gpt oss", "gpt-oss")
}

/// The models a chat can be given now: those on this PC, then those other
/// programs offer. Made here and not asked of OpenCode, which lists its own
/// online models under the same program, and knows nothing of downloads. The
/// first is what a chat gets that names none.
pub fn offered() -> Vec<ModelInfo> {
    let info = |id: String, display_name: String| ModelInfo {
        id,
        display_name,
        description: None,
        is_default: false,
        reasoning_efforts: Vec::new(),
        default_effort: None,
    };
    let own = models().into_iter().filter(|m| server::is_here(m));
    let mut list: Vec<ModelInfo> = own.map(|m| info(m.choice(), m.name.to_string())).collect();
    for other in others::servers() {
        for offer in others::offers(&other.key).unwrap_or_default() {
            let name = format!("{} / {}", other.name, offer.id);
            list.push(info(format!("bhippi-{}/{}", other.key, offer.id), name));
        }
    }
    if let Some(first) = list.first_mut() {
        first.is_default = true;
    }
    list
}

/// What a chat uses that names no model.
pub fn default_choice() -> String {
    offered().into_iter().next().map_or_else(|| OWN[0].choice(), |m| m.id)
}

/// The model a chat has, or the first one there is: a chat keeps its own. One
/// of OpenCode's online models (offered by mistake until 0.1.45) is none.
pub fn keep_or_first(model: Option<String>) -> Option<String> {
    model
        .filter(|m| m.starts_with("bhippi-"))
        .or_else(|| offered().into_iter().next().map(|m| m.id))
}

/// The model on this PC a choice names, if it is one of those.
pub fn chosen(choice: &str) -> Option<&'static LocalModel> {
    models().into_iter().find(|m| m.choice() == choice || m.id == choice)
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
    /// The part that guesses the next words, when it is a file of its own.
    pub guesser: Option<PathBuf>,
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
    let name = file_start(repo);
    find_in(&own, name, quant)
        .or_else(|| find_in(&hub, name, quant))
        .or_else(|| find_in(&root().join("models"), name, quant))
}

/// What the names of a repository's files start with.
fn file_start(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo).trim_end_matches("-GGUF")
}

/// Whether a file is this model's, by its name: a server someone else
/// started says only that.
fn is_file_of(model: &LocalModel, path: &str) -> bool {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    if let Some(own) = model.file {
        return file == own.to_ascii_lowercase();
    }
    model.repo.split_once(':').is_some_and(|(repo, quant)| {
        file.starts_with(&file_start(repo).to_ascii_lowercase())
            && file.contains(&quant.to_ascii_lowercase())
    })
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
    let stem = file.split("-UD-").next().unwrap_or(file);
    let guesser = guesser_in(&found, stem);
    Some(Files { model, eyes, guesser })
}

/// "mtp-<model>-Q8_0.gguf" belongs to the model whose name starts with `name`.
fn guesser_in(found: &[PathBuf], name: &str) -> Option<PathBuf> {
    let start = format!("mtp-{}", name.to_ascii_lowercase());
    let named = |p: &&PathBuf| {
        let file = p.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        file.starts_with(&start)
    };
    found.iter().filter(named).min_by_key(|p| p.metadata().map_or(u64::MAX, |m| m.len())).cloned()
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
    let guesser = guesser_in(&found, &name);
    Some(Files { model, eyes, guesser })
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

/// Whether the model has a layer of its own that guesses the next words.
/// The engine then checks a few guesses at once, which is faster and gives
/// the same answers.
pub fn guesses(model: &Path) -> bool {
    use std::io::Read as _;
    let Ok(file) = std::fs::File::open(model) else { return false };
    // The facts about a model are at the start of its file, before the words.
    let mut start = Vec::new();
    let _ = file.take(256 * 1024).read_to_end(&mut start);
    let key = b".nextn_predict_layers";
    let Some(at) = start.windows(key.len()).position(|w| w == key) else { return false };
    // Its kind (4: a whole number) and the number itself.
    let value = start.get(at + key.len()..at + key.len() + 8);
    value.is_some_and(|v| v[..4] == [4, 0, 0, 0] && v[4..] != [0; 4])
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
    /// What it takes while it works beyond its own count, in MiB.
    pub working: u32,
    /// Everything but the experts on the card.
    pub step: Option<Step>,
    /// The PC's memory for the starts of chats that were read, in MiB.
    pub keep: u32,
}

/// Graphics memory always left for everything else, in MiB: this PC's
/// driver has crashed when it ran full.
const SPARE: u32 = 1_536;

/// What the runtime takes while it works beyond its own count, in MiB, with
/// up to 64K of context and with more (measured with Qwen4, 2026-12-28).
const WORKING: (u32, u32) = (256, 896);
/// The same for a model held whole in the PC's memory, guessing included:
/// with this 1.9 GB of a 10 GB card stay free, and Qwen4 with 128K reads 750
/// and writes 13 to 20 tokens a second (2026-12-28).
pub const HELD: u32 = 800;

/// Processor threads. On a big processor eight wrote faster than all of
/// them (13.6 against 9.4 tokens a second): the experts wait for the PC's
/// memory, not for the processor. `None`: as the runtime picks.
fn threads(logical: usize) -> Option<usize> {
    (logical >= 24).then_some(8)
}

/// Picks the context by the graphics memory that is free: `free` as the
/// driver says, `seen` as the runtime does (it does not see what other
/// programs hold, so the difference is left alone too). Without the driver's
/// word others are taken to hold a quarter, and no step is used: a step does
/// not look what is free.
pub fn plan(model: &LocalModel, free: Option<u32>, seen: Option<u32>) -> Plan {
    let known = free.is_some();
    let free = free.or(seen.map(|seen| seen - seen / 4)).unwrap_or(0);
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
    let step = model.steps.iter().find(|step| known && free >= step.free).copied();
    let context = step.map_or(context, |step| step.context).min(model.max_context);
    let working = if context > 65_536 { WORKING.1 } else { WORKING.0 };
    Plan {
        gpu,
        context,
        small_cache: step.is_some() || small_cache && context > 65_536,
        leave: SPARE + hidden,
        working,
        step,
        keep: (own_memory() / 8).clamp(1_024, 8_192),
    }
}

/// What the engine takes for its sums, in MiB, on top of model and context.
const SUMS: u32 = 700;

/// A plan made better by what the model's own file says: a context that does
/// not push a model off the card. Models with measured steps keep them, and
/// so do kinds whose memory cannot be counted.
fn fitted(mut plan: Plan, model: &LocalModel, file: &gguf::Gguf, free: u32) -> Plan {
    let most = model.max_context.min(if file.context > 0 { file.context } else { u32::MAX });
    plan.context = plan.context.min(most);
    if !model.steps.is_empty() {
        return plan;
    }
    // Experts may stay in the PC's memory, and so may the table.
    let held = file.other_bytes.saturating_sub(file.table_bytes);
    let fits = |context: u32, small: bool| {
        let cache = file.known_cache_bytes(context, small)?;
        let working = if context > 65_536 { WORKING.1 } else { WORKING.0 };
        let taken = (held + cache) >> 20;
        Some(taken + u64::from(SPARE + working + SUMS) <= u64::from(free))
    };
    // Not a kind that can be counted.
    if fits(1_024, true).is_none() {
        return plan;
    }
    let sizes = [131_072, 65_536, 32_768].map(|size: u32| size.min(most));
    let best = sizes.into_iter().find(|size| fits(*size, true) == Some(true));
    // With none that fits, a part of the model is with the processor anyway:
    // the smallest that agents can work with.
    plan.context = best.unwrap_or(sizes[2]);
    plan.gpu |= best.is_some();
    plan.small_cache = plan.gpu && fits(plan.context, false) != Some(true);
    plan.working = if plan.context > 65_536 { WORKING.1 } else { WORKING.0 };
    plan
}

/// What a model's file says, read once.
fn about(file: &Path) -> Option<std::sync::Arc<gguf::Gguf>> {
    type Known = std::collections::HashMap<PathBuf, Option<std::sync::Arc<gguf::Gguf>>>;
    static KNOWN: LazyLock<std::sync::Mutex<Known>> = LazyLock::new(Default::default);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(about) = known().get(file) {
        return about.clone();
    }
    let about = match gguf::read(file) {
        Ok(about) => Some(std::sync::Arc::new(about)),
        Err(why) => {
            crate::diagnostics::log(&format!("{}: {why}", file.display()));
            None
        }
    };
    known().insert(file.to_path_buf(), about.clone());
    about
}

/// The PC's own memory, in MiB.
fn own_memory() -> u32 {
    u32::try_from(hub::Memory::here().own >> 20).unwrap_or(u32::MAX)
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
        if let Some(step) = self.step {
            args.extend(["-fit", "off", "-ngl", "all", "-cmoe"].map(String::from));
            args.extend(["-b", "2048", "-ub", "512"].map(String::from));
            if !step.reads {
                args.push("--no-op-offload".into());
            }
        } else if self.gpu {
            let leave = (self.leave + self.working).to_string();
            args.extend(["-fit", "on", "-fitt", &leave].map(String::from));
            // Reads long texts more than twice as fast when experts are in
            // the PC's memory (98 to 250 tokens a second, 2026-12-28); 2048
            // is no faster and takes 1 GB more of the card.
            args.extend(["-b", "2048", "-ub", "1024"].map(String::from));
        } else {
            args.extend(["-ngl", "0"].map(String::from));
        }
        // Models like Qwen4 cannot forget the end of what they read: when a
        // chat's end changes they go back to the last saved place and read
        // on from there. Close places cost a little of the PC's memory and
        // save reading up to 8,192 tokens again.
        let places = if own_memory() >= 30_000 { "32" } else { "8" };
        let keep = self.keep.to_string();
        args.extend(["-cms", "2048", "-ctxcp", places, "-cram", &keep].map(String::from));
        if let Some(threads) =
            std::thread::available_parallelism().ok().and_then(|n| threads(n.get()))
        {
            args.extend(["-t".to_string(), threads.to_string()]);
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

/// What an open model is told instead of OpenCode's long text.
const SYSTEM: &str = "You are a coding agent in Bhippi OS, working in the user's project folder. \
    Do what the user asks, then say briefly what you did.\n\
    - Use tools to look before you answer or change anything; never guess a file's content.\n\
    - Read only the part of a file you need, and search before reading whole files.\n\
    - Use edit for existing files and write for new ones. Keep the project's style.\n\
    - Check your change by running the project's own test or build when there is one.\n\
    - For work with four or more real steps, keep a task list with todowrite and tick steps off. \
    Send it in the same answer as the next tool call, never alone.\n\
    - Send tool calls that do not need each other's results together, in one answer.\n\
    - Give a file's path as the user or a tool named it, from the project folder on; commands already run there.\n\
    - Before a group of tool calls say in one short sentence what you are doing and why.\n\
    - Answer in clear Markdown, result first: short paragraphs, lists only for lists, `code` for \
    names and paths. No filler, no repeating what tools printed.\n\
    - For a big reading job over many files, start one sub-chat with subchat_spawn and use its \
    answer.\n\
    - If a tool fails, read the error and try another way; do not repeat the same call.\n\
    - A new message while you work is a change of direction: follow it at once. A limit the user \
    sets holds until they lift it.\n\
    - For any question about chats or the app call chat_list first. Call peers only when other \
    chats work in this project, before you edit files.\n\
    - In Plan mode look and think, but change nothing and run nothing that changes anything. Answer \
    with a plan the user can agree to: the goal in one line, then short numbered steps that name the \
    files, then how you will check it. Ask when something important is open.\n\
    - \"Show me\" a file, the changes or a page \"in Bhippi\" means: open it on the user's screen with \
    the panel tool (more_tools), then answer in a line or two.\n\
    - Other Bhippi tools are reached with more_tools: give a name to see its \
    parameters, or say what you need (\"edit a film\", \"phone\", \"draw\") to \
    find one, then the name with arguments to run it. There: app_state, chat_status, chat_result, \
    subchat_status, subchat_list, subchat_result, handoff_create, browser_tabs, browser_console, \
    browser_network, apps_list, app_launch, app_run_headless, video_status (Bhippi's video editor), \
    game_status (call it before making a game, 3D or 2D art: Bhippi has its own engine and tools, \
    use others only when the user names them), picture_check (look at a render before you show it).";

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
            // Without its part for pictures it would answer with an error.
            let sees = m.sees && files(m).is_some_and(|f| f.eyes.is_some());
            let input: &[&str] = if sees { &["text", "image"] } else { &["text"] };
            let provider = json!({
                "name": "Open Models",
                "package": "@ai-sdk/openai-compatible",
                "settings": {
                    "baseURL": format!("http://127.0.0.1:{relay}/m/{}/v1", m.port),
                    // A model may be loading for longer than its five minutes.
                    "headerTimeout": false,
                },
                "models": { (m.id): {
                    "name": m.name,
                    "capabilities": { "tools": true, "input": input, "output": ["text"] },
                    "limit": { "context": context, "output": (context / 8).clamp(2_048, 16_384) },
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
        "model": default_choice(),
        "permissions": permissions,
        // Bhippi names its chats itself; a second request would also push
        // the chat out of the model's memory.
        "agents": {
            "build": { "system": SYSTEM },
            // The same text: OpenCode says in the chat when planning begins
            // and ends. Another start would make the model read the whole
            // chat again each time.
            "plan": { "system": SYSTEM },
            "title": { "disabled": true },
        },
        // Its task list, which Bhippi shows as the chat's Tasks.
        "experimental": { "todo": true },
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
    fn only_models_that_are_here_are_offered() {
        let gone = &OWN[OWN.len() - 1];
        server::set_here(&OWN[0], true);
        server::set_here(gone, false);
        let list = offered();
        assert!(list.iter().all(|m| m.id != gone.choice()), "{list:?}");
        assert!(list.iter().all(|m| m.id.starts_with("bhippi-")), "none of OpenCode's own");
        assert!(list.iter().any(|m| m.id == OWN[0].choice()));
        assert_eq!(list.iter().filter(|m| m.is_default).count(), 1);
        assert_eq!(default_choice(), list[0].id, "one answer for the picker and the chat");
        let kept = Some("bhippi-18082/coder".to_string());
        assert_eq!(keep_or_first(kept.clone()), kept);
        assert_eq!(keep_or_first(Some("opencode/big-pickle".into())), Some(list[0].id.clone()));
    }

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
        assert_eq!((at(5_700).leave, at(5_700).working), (SPARE + 3_800, WORKING.0));
        assert_eq!((at(9_000).leave, at(9_000).working), (SPARE + 500, WORKING.1));
        assert_eq!((threads(32), threads(16)), (Some(8), None));
        // No model gets more than it was made for.
        assert_eq!(plan(&OWN[3], Some(9_000), None).context, 32_768);
        assert!(!plan(&OWN[3], Some(9_000), None).small_cache);
        assert!(!plan(qwen, None, None).gpu, "no card");
        // Mistral's experts beside the card, the rest on it.
        let nano = |free| plan(&OWN[1], Some(free), Some(9_500));
        let args = nano(8_400).args(1).join(" ");
        assert!(args.contains("-c 131072") && args.contains("-ngl all -cmoe"), "{args}");
        assert!(!args.contains("-fitt") && !args.contains("--no-op-offload"), "{args}");
        assert_eq!(nano(8_000).context, 65_536);
        assert!(nano(7_400).args(1).contains(&"--no-op-offload".to_string()));
        assert!(nano(6_000).step.is_none());
        // Nobody says what other programs hold: more is left alone.
        let blind = plan(&OWN[1], None, Some(12_000));
        assert_eq!((blind.gpu, blind.step, blind.leave), (true, None, SPARE + 3_000));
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
    fn a_model_that_guesses_ahead_says_so_in_its_file() {
        let path = std::env::temp_dir().join(format!("bhippi-gguf-{}", std::process::id()));
        let with = |layers: &[u8]| {
            let file = [b"GGUF....qwen4exp.nextn_predict_layers", layers, b"more"].concat();
            std::fs::write(&path, file).unwrap();
            guesses(&path)
        };
        assert!(with(&[4, 0, 0, 0, 1, 0, 0, 0]));
        assert!(!with(&[4, 0, 0, 0, 0, 0, 0, 0]), "no such layer");
        std::fs::write(&path, "GGUF").unwrap();
        assert!(!guesses(&path));
        std::fs::remove_file(&path).unwrap();
        assert!(!guesses(&path), "no file");
    }

    #[test]
    fn a_server_of_someone_else_is_known_by_its_file() {
        let is = |path| is_file_of(&OWN[0], path);
        assert!(is("C:\\models\\Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf"));
        assert!(is("/home/me/qwen4-35b-a3b-ud-q4_k_m.gguf"));
        assert!(!is("/home/me/Qwen4-35B-A3B-UD-Q2_K.gguf"), "another version");
        assert!(!is("/qwen4-35b-a3b-ud-q4_k_m/other.gguf"));
        assert!(!is(""));
    }

    #[test]
    fn a_chat_names_its_model() {
        assert_eq!(chosen("bhippi-8080/qwen4").unwrap().id, "qwen4");
        assert_eq!(chosen("bhippi-18082/coder").unwrap().id, "coder");
        assert!(chosen("something/else").is_none());
    }
}
