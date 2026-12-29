//! Open models from Hugging Face: searching, looking at one, and fetching it
//! with the program that runs it (llama.cpp's official builds).
//!
//! Only what the user types in the search and the names of the models they
//! open leave this PC. A download goes on where it stopped and is checked
//! against the checksum Hugging Face gives, so a model that is here works.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek as _, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest as _, Sha256};

use super::root;

const HUB: &str = "https://huggingface.co";
const ENGINE: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases";
/// Why a download ended when the user stopped it.
pub const STOPPED: &str = "stopped";
/// Always left free on the disk.
const DISK_SPARE: u64 = 5 << 30;

/// A model as the search lists it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    /// `owner/repo`.
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    /// "2026-08-26".
    pub updated: String,
    /// How many numbers it is made of.
    pub params: u64,
    pub context: u32,
    pub architecture: String,
    /// Whether it was made to use tools; `None`: its files do not say.
    pub tools: Option<bool>,
    pub sees: bool,
    /// Mostly experts: runs well from the PC's own memory.
    pub experts: bool,
    /// Its owner wants people to sign in first.
    pub gated: bool,
}

/// One file of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its path in the repository.
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
}

impl Part {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// One version (quantization) of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// "UD-Q4_K_M".
    pub quant: String,
    pub parts: Vec<Part>,
}

impl Version {
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|p| p.size).sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub found: Found,
    /// Smallest first.
    pub versions: Vec<Version>,
    /// The part that reads pictures.
    pub eyes: Option<Part>,
    /// The part that guesses the next words, when it is a file of its own.
    pub guesser: Option<Part>,
    pub licence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Trending,
    Downloads,
    Newest,
}

impl Sort {
    fn key(self) -> &'static str {
        match self {
            Self::Trending => "trendingScore",
            Self::Downloads => "downloads",
            Self::Newest => "createdAt",
        }
    }
}

/// Models that are good to start with, small to big: all use tools and come
/// from their makers or a well-known packager.
pub const PICKS: &[(&str, &str)] = &[
    ("unsloth/Qwen3.5-4B-GGUF", "Small and quick, for almost any PC"),
    ("unsloth/Qwen3.5-9B-GGUF", "Fits most graphics cards whole"),
    ("unsloth/gpt-oss-20b-GGUF", "OpenAI's open model, light on memory"),
    ("unsloth/Qwen4-35B-A3B-GGUF", "Does a lot, and runs well partly from the PC's memory"),
    (
        "unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF",
        "Mistral 5 Nano: very capable, wants 64 GB of memory",
    ),
    ("unsloth/Inkling-2-Mini-GGUF", "Reads pictures, very long context"),
    ("unsloth/Muse-Glimmer-1.5-30B-GGUF", "Meta's open model, reads pictures"),
    ("unsloth/Qwen3.8-27B-GGUF", "Strong, wants a big graphics card"),
];

/// The pick that does the most on a PC like this one: big ones work partly
/// from its own memory, small ones whole on the graphics card.
pub fn best_pick(memory: Memory) -> &'static str {
    let (card, own) = (memory.card >> 30, memory.own.div_ceil(1 << 30));
    let named = |word: &str| PICKS.iter().find(|(id, _)| id.contains(word)).map(|(id, _)| *id);
    let word = match (card, own) {
        (6.., 48..) => "Qwen4-35B",
        (_, 24..) => "gpt-oss-20b",
        (8.., _) => "Qwen3.5-9B",
        _ => "Qwen3.5-4B",
    };
    named(word).unwrap_or(PICKS[0].0)
}

fn agent() -> &'static ureq::Agent {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            // For each piece, not for the whole: a download may take hours,
            // but one that hears nothing any more has to ask again.
            .timeout_per_read(Some(Duration::from_secs(30)))
            .user_agent("Bhippi")
            .https_only(true)
            .http_status_as_error(false)
            .build()
            .into()
    });
    &AGENT
}

fn offline() -> bool {
    std::env::var_os("BHIPPI_OFFLINE").is_some_and(|v| v != "0")
}

/// Models come from Hugging Face, their engine from GitHub.
fn from_hub(url: &str) -> bool {
    url.starts_with(HUB)
}

fn no_net(url: &str) -> String {
    let place = if from_hub(url) { "Hugging Face" } else { "GitHub" };
    format!("No connection to {place}. Check the internet and try again.")
}

/// Why a server did not give what was asked, in plain words.
fn refusal(url: &str, status: u16) -> String {
    match (status, from_hub(url)) {
        // GitHub says 403 when too much was asked from one address.
        (403 | 429, false) => {
            "GitHub allows no more requests for now. Try again in an hour.".into()
        }
        (401 | 403, true) => "Its owner wants people to sign in on Hugging Face first.".into(),
        (404, true) => "It is not on Hugging Face any more.".into(),
        (404, false) => "It is not on GitHub any more.".into(),
        (429, true) => "Too many requests. Wait a minute and try again.".into(),
        _ => format!("The server answered with an error ({status}). Try again later."),
    }
}

/// A page as text, `most` bytes at the longest.
fn text(url: &str, most: u64) -> Result<String, String> {
    if offline() {
        return Err("Bhippi is offline.".into());
    }
    let mut answer = agent().get(url).call().map_err(|e| {
        crate::diagnostics::log(&format!("open models: {e}"));
        no_net(url)
    })?;
    let status = answer.status().as_u16();
    if status != 200 {
        return Err(refusal(url, status));
    }
    let mut body = Vec::new();
    let read = answer.body_mut().as_reader().take(most).read_to_end(&mut body);
    read.map_err(|_| no_net(url))?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn json(url: &str) -> Result<Value, String> {
    serde_json::from_str(&text(url, 64 << 20)?)
        .map_err(|_| "The answer could not be read. Try again later.".into())
}

/// What is typed, for an address.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for byte in text.trim().bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `owner/repo` and nothing that could lead elsewhere.
pub fn valid_id(id: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    id.split_once('/').is_some_and(|(owner, repo)| part(owner) && part(repo))
}

/// Chat models in the format that runs here.
pub fn search(what: &str, sort: Sort) -> Result<Vec<Found>, String> {
    // A pasted address of a model finds that model.
    let what = what.trim().trim_start_matches("https://").trim_start_matches("huggingface.co/");
    let wanted = ["downloads", "likes", "gguf", "lastModified", "pipeline_tag", "tags", "gated"];
    let expand: String = wanted.iter().map(|w| format!("&expand[]={w}")).collect();
    let search = if what.is_empty() { String::new() } else { format!("&search={}", escaped(what)) };
    let url = format!(
        "{HUB}/api/models?filter=gguf&sort={}&direction=-1&limit=60{search}{expand}",
        sort.key()
    );
    let list = json(&url)?;
    Ok(list.as_array().into_iter().flatten().filter_map(found).collect())
}

/// One model of an answer; `None` when it is not one to talk with.
fn found(model: &Value) -> Option<Found> {
    let id = model["id"].as_str().filter(|id| valid_id(id))?.to_string();
    let kind = model["pipeline_tag"].as_str();
    if kind.is_some_and(|k| !matches!(k, "text-generation" | "image-text-to-text" | "any-to-any")) {
        return None;
    }
    // Some answers describe the small part that reads pictures, not the model.
    let of_model = |g: &&Value| {
        g["architecture"] != "clip" && g["total"].as_u64().is_none_or(|n| n > 100_000_000)
    };
    let gguf = Some(&model["gguf"]).filter(of_model).unwrap_or(&Value::Null);
    let template = gguf["chat_template"].as_str();
    let lower = id.to_lowercase();
    let not_chat = ["embed", "rerank", "-tts", "whisper"].iter().any(|w| lower.contains(w));
    // Nothing says that it is a chat model at all.
    if not_chat || (kind.is_none() && template.is_none()) {
        return None;
    }
    let tag = |wanted: &str| {
        model["tags"].as_array().is_some_and(|tags| tags.iter().any(|t| t == wanted))
    };
    let architecture = gguf["architecture"].as_str().unwrap_or_default().to_string();
    Some(Found {
        downloads: model["downloads"].as_u64().unwrap_or(0),
        likes: model["likes"].as_u64().unwrap_or(0),
        updated: model["lastModified"].as_str().unwrap_or_default().chars().take(10).collect(),
        params: gguf["total"].as_u64().unwrap_or(0),
        context: gguf["context_length"].as_u64().and_then(|c| c.try_into().ok()).unwrap_or(0),
        tools: template.map(|t| t.contains("tools")),
        sees: kind == Some("image-text-to-text") || kind == Some("any-to-any"),
        experts: tag("moe") || has_experts(&lower) || architecture.contains("moe"),
        gated: !matches!(&model["gated"], Value::Null | Value::Bool(false)),
        architecture,
        id,
    })
}

/// "…-35b-a3b": so much of it works on each word. `name` in small letters.
fn has_experts(name: &str) -> bool {
    name.contains("gpt-oss")
        || name.split(['-', '_', '/']).any(|word| {
            let number = word.strip_prefix('a').and_then(|w| w.strip_suffix('b'));
            number.is_some_and(|n| n.parse::<f32>().is_ok())
        })
}

/// Everything about one model.
pub fn detail(id: &str) -> Result<Detail, String> {
    if !valid_id(id) {
        return Err("That is not a model's name.".into());
    }
    let model = json(&format!("{HUB}/api/models/{id}?blobs=true"))?;
    read_detail(&model).ok_or_else(|| "It has no files that run here.".into())
}

fn read_detail(model: &Value) -> Option<Detail> {
    let mut with_kind = model.clone();
    if with_kind["pipeline_tag"].is_null() {
        with_kind["pipeline_tag"] = "text-generation".into();
    }
    let mut found = found(&with_kind)?;
    let mut parts: Vec<Part> = model["siblings"]
        .as_array()?
        .iter()
        .filter_map(|file| {
            let path = file["rfilename"].as_str()?;
            path.to_lowercase().ends_with(".gguf").then(|| Part {
                path: path.to_string(),
                size: file["size"].as_u64().unwrap_or(0),
                sha256: file["lfs"]["sha256"].as_str().map(str::to_string),
            })
        })
        .collect();
    parts.sort_by(|a, b| a.path.cmp(&b.path));
    let is_eyes = |p: &&Part| p.name().to_lowercase().contains("mmproj");
    let half = |p: &&Part| {
        let name = p.name().to_lowercase();
        !name.contains("bf16") && name.contains("f16")
    };
    let eyes = parts.iter().filter(is_eyes).find(half);
    let eyes = eyes.or_else(|| parts.iter().filter(is_eyes).min_by_key(|p| p.size)).cloned();
    found.sees = eyes.is_some();
    let is_guesser = |p: &&Part| p.name().to_lowercase().starts_with("mtp-") && p.size > 0;
    let guesser = parts.iter().filter(is_guesser).min_by_key(|p| p.size).cloned();
    let mut versions: Vec<Version> = Vec::new();
    for part in parts {
        let name = part.name().to_lowercase();
        // Helpers of a model, not the model.
        let helper = ["mmproj", "imatrix", "dflash", "dspark", "mtp-", "draft"];
        if part.size == 0 || helper.iter().any(|h| name.contains(h)) {
            continue;
        }
        let whole = without_number(part.name());
        match versions.iter_mut().find(|v| without_number(v.parts[0].name()) == whole) {
            Some(version) => version.parts.push(part),
            None => versions.push(Version { quant: quant(&whole), parts: vec![part] }),
        }
    }
    versions.sort_by_key(Version::size);
    if versions.is_empty() {
        return None;
    }
    let licence = model["cardData"]["license"].as_str().unwrap_or_default().to_string();
    Some(Detail { found, versions, eyes, guesser, licence })
}

/// A file's name without "-00001-of-00003" and ".gguf".
fn without_number(name: &str) -> String {
    let name = &name[..name.len().saturating_sub(5)];
    let split = name.len().checked_sub(15).filter(|at| name.is_char_boundary(*at));
    match split.map(|at| name.split_at(at)) {
        Some((start, end)) if end.contains("-of-") && end.starts_with('-') => start.to_string(),
        _ => name.to_string(),
    }
}

/// "Qwen4-35B-A3B-UD-Q4_K_M" is version "UD-Q4_K_M".
fn quant(name: &str) -> String {
    let words: Vec<&str> = name.split(['-', '.']).collect();
    let is_quant = |word: &str| {
        let w = word.to_ascii_uppercase();
        let numbered = |start: &str| {
            w.strip_prefix(start).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        };
        numbered("Q")
            || numbered("IQ")
            || numbered("TQ")
            || numbered("BF")
            || w == "F16"
            || w == "F32"
            || w.starts_with("NVFP")
            || w.starts_with("MXFP")
    };
    match words.iter().rposition(|w| is_quant(w)) {
        Some(at) if at > 0 && words[at - 1] == "UD" => format!("UD-{}", words[at]),
        Some(at) => words[at].to_string(),
        None => name.to_string(),
    }
}

/// How a version sits on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Whole on the graphics card: fast.
    Card,
    /// Partly in the PC's own memory.
    Shared,
    TooBig,
}

/// Bytes of memory: the graphics card's and the PC's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub card: u64,
    pub own: u64,
}

impl Memory {
    /// This PC's, asked once.
    pub fn here() -> Self {
        static HERE: LazyLock<Memory> = LazyLock::new(|| Memory {
            card: u64::from(super::server::card_memory().unwrap_or(0)) << 20,
            own: bhippi_governor::physical_memory().unwrap_or(16 << 30),
        });
        *HERE
    }

    pub fn fit(self, size: u64) -> Fit {
        // Room for the chat itself beside the model.
        let need = size + (3 << 29);
        let card = self.card.saturating_sub(u64::from(super::SPARE) << 20);
        if need <= card {
            Fit::Card
        } else if need <= card + self.own / 4 * 3 {
            Fit::Shared
        } else {
            Fit::TooBig
        }
    }
}

/// The version to offer first: a good four-bit one, or the biggest that
/// fits when even that is too big. `tuned`: the one Bhippi's own settings
/// were measured with, when it has some for this model. `None`: no version
/// fits this PC.
pub fn best(versions: &[Version], memory: Memory, tuned: Option<&str>) -> Option<usize> {
    let wanted = ["UD-Q4_K_M", "Q4_K_M", "UD-Q4_K_XL", "UD-IQ4_XS", "Q4_K_S", "IQ4_XS", "Q4_0"];
    let fits = |v: &Version| memory.fit(v.size()) != Fit::TooBig;
    tuned
        .iter()
        .chain(&wanted)
        .find_map(|w| versions.iter().position(|v| v.quant == *w && fits(v)))
        .or_else(|| {
            let small =
                |v: &Version| !["F16", "F32"].iter().any(|big| v.quant.ends_with(big)) && fits(v);
            versions.iter().rposition(small)
        })
        .or_else(|| versions.iter().rposition(fits))
}

/// The model's own page, as Markdown to read here.
pub fn readme(id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("That is not a model's name.".into());
    }
    Ok(plain(&text(&format!("{HUB}/{id}/raw/main/README.md"), 80 * 1024)?))
}

/// Without the header for machines, HTML tags and pictures.
fn plain(readme: &str) -> String {
    let readme = readme.replace("\r\n", "\n");
    let body = readme
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---").map(|(_, body)| body))
        .unwrap_or(&readme);
    let mut out = String::with_capacity(body.len());
    let mut code = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        if code {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let mut rest = line;
        let mut kept = String::new();
        while let Some(at) = rest.find('<') {
            let tag =
                rest[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!".contains(c));
            match rest[at..].find('>') {
                Some(end) if tag => {
                    kept.push_str(&rest[..at]);
                    rest = &rest[at + end + 1..];
                }
                _ => {
                    kept.push_str(&rest[..=at]);
                    rest = &rest[at + 1..];
                }
            }
        }
        kept.push_str(rest);
        while let Some(at) = kept.find("![") {
            let Some(end) = kept[at..].find(')') else { break };
            kept.replace_range(at..=at + end, "");
        }
        // Nothing but what was around a picture.
        if kept.trim().is_empty() || kept.trim() == "[](" {
            if !out.ends_with("\n\n") {
                out.push('\n');
            }
            continue;
        }
        out.push_str(kept.trim_end());
        out.push('\n');
    }
    out.trim().to_string()
}

/// Bhippi's own folder for a model's files.
pub fn folder(id: &str) -> PathBuf {
    root().join("models").join(id.replace('/', "--"))
}

/// Gets these files of a model into [`folder`]. `tell` hears how many bytes
/// are here.
pub fn fetch(
    id: &str,
    parts: &[Part],
    stop: &AtomicBool,
    tell: &mut dyn FnMut(u64),
) -> Result<(), String> {
    if !valid_id(id) || parts.is_empty() {
        return Err("There is nothing to download.".into());
    }
    let folder = folder(id);
    std::fs::create_dir_all(&folder).map_err(|e| format!("The folder could not be made: {e}"))?;
    let missing: u64 = parts
        .iter()
        .map(|p| {
            let here = |path: PathBuf| std::fs::metadata(path).map_or(0, |m| m.len());
            let done = here(folder.join(p.name())).max(here(part_path(&folder, p.name())));
            p.size.saturating_sub(done)
        })
        .sum();
    if let Some(free) = free_space(&folder)
        && free < missing + DISK_SPARE
    {
        let gb = |bytes: u64| bytes as f64 / 1e9;
        return Err(format!(
            "Not enough room on the disk: it needs {:.0} GB more than the {:.0} GB that are free.",
            gb(missing + DISK_SPARE - free).max(1.),
            gb(free)
        ));
    }
    let mut before = 0;
    for part in eyes_first(parts) {
        let url = format!("{HUB}/{id}/resolve/main/{}?download=true", escaped_path(&part.path));
        get_file(&url, &folder, part, stop, &mut |bytes| tell(before + bytes))?;
        before += part.size;
        tell(before);
    }
    Ok(())
}

/// The part for pictures comes before the model: a model that is here whole
/// counts as ready, so a download that stops must not lack only its eyes.
fn eyes_first(parts: &[Part]) -> Vec<&Part> {
    let mut parts: Vec<&Part> = parts.iter().collect();
    parts.sort_by_key(|p| !p.name().to_lowercase().contains("mmproj"));
    parts
}

fn escaped_path(path: &str) -> String {
    path.split('/').map(escaped).collect::<Vec<_>>().join("/")
}

fn part_path(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.part"))
}

/// A file or folder only one thread writes at a time; free again when this
/// is dropped.
struct Turn(PathBuf);

impl Turn {
    fn taken() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
        static TAKEN: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
        TAKEN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until nobody else writes there. A download that was stopped can
    /// still hold it for a moment, and two versions of a model share a part.
    fn wait(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        while !Self::taken().insert(path.to_path_buf()) {
            if stop.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(Self(path.to_path_buf()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        Self::taken().remove(&self.0);
    }
}

/// A download is written through to the disk after so many bytes.
const KEPT_EVERY: u64 = 64 << 20;

/// Cuts off the end of a half file that may never have reached the disk: when
/// the PC loses power the file has its length, but zeros where its last
/// bytes should be, and the checksum would refuse all of it after hours.
fn trust_only_what_is_kept(file: &mut File) -> std::io::Result<()> {
    const PIECE: u64 = 1 << 20;
    let long = file.metadata()?.len();
    let mut end = long;
    let mut piece = vec![0; PIECE as usize];
    while end > 0 {
        let from = end.saturating_sub(PIECE);
        let piece = &mut piece[..(end - from) as usize];
        file.seek(SeekFrom::Start(from))?;
        file.read_exact(piece)?;
        if let Some(last) = piece.iter().rposition(|b| *b != 0) {
            end = from + last as u64 + 1;
            break;
        }
        end = from;
    }
    // A few zeros may be the file's own; more mean a cut, and then there can
    // be holes in what was not yet written through.
    if long - end > 4_096 {
        file.set_len(end.saturating_sub(KEPT_EVERY))?;
    }
    file.rewind()
}

/// One file, going on where an earlier try stopped. It gets its real name
/// only when all of it is here and its checksum is right.
fn get_file(
    url: &str,
    folder: &Path,
    part: &Part,
    stop: &AtomicBool,
    tell: &mut dyn FnMut(u64),
) -> Result<(), String> {
    /// So many failed tries in a row without a byte end the download.
    const TRIES: u32 = 8;
    let name = part.name();
    if name.contains(['\\', ':']) || name.starts_with('.') {
        return Err("The file has a name that cannot be used here.".into());
    }
    let whole = folder.join(name);
    // Before looking whether it is here: whoever had it may have got it.
    let _turn = Turn::wait(&whole, stop)?;
    if std::fs::metadata(&whole).is_ok_and(|m| part.size == 0 || m.len() == part.size) {
        return Ok(());
    }
    if offline() {
        return Err("Bhippi is offline.".into());
    }
    let disk = |e: std::io::Error| format!("The file could not be written: {e}");
    let half = part_path(folder, name);
    let mut hash = Sha256::new();
    // Not for appending: Windows does not let such a file be emptied.
    let mut file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&half)
        .map_err(disk)?;
    trust_only_what_is_kept(&mut file).map_err(disk)?;
    let mut here = 0;
    let mut buffer = vec![0; 1 << 20];
    // What an earlier try got counts for the checksum too.
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let n = file.read(&mut buffer).map_err(disk)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        here += n as u64;
    }
    let mut kept = here;
    let mut failed = 0;
    while part.size == 0 || here < part.size {
        let mut request = agent().get(url);
        if here > 0 {
            request = request.header("Range", format!("bytes={here}-"));
        }
        let got = here;
        match request.call() {
            Ok(mut answer) => match (answer.status().as_u16(), here) {
                (200, 0) | (206, _) => {
                    let mut body = answer.body_mut().as_reader();
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            return Err(STOPPED.into());
                        }
                        let Ok(n) = body.read(&mut buffer) else { break };
                        if n == 0 {
                            break;
                        }
                        // Stopped while it waited for this piece.
                        if stop.load(Ordering::Relaxed) {
                            return Err(STOPPED.into());
                        }
                        file.write_all(&buffer[..n]).map_err(disk)?;
                        hash.update(&buffer[..n]);
                        here += n as u64;
                        if here - kept >= KEPT_EVERY {
                            file.sync_data().map_err(disk)?;
                            kept = here;
                        }
                        tell(here);
                    }
                    if part.size == 0 && here > got {
                        break;
                    }
                }
                (status @ (401 | 403), _) => return Err(refusal(url, status)),
                (404, _) => return Err("The file is not there any more.".into()),
                // Longer than the file, or a server that cannot go on in the
                // middle: from the start.
                (200 | 416, _) => {
                    file.set_len(0).and_then(|()| file.rewind()).map_err(disk)?;
                    hash = Sha256::new();
                    here = 0;
                    kept = 0;
                }
                _ => {}
            },
            Err(e) => crate::diagnostics::log(&format!("open models: {e}")),
        }
        failed = if here > got { 0 } else { failed + 1 };
        if failed >= TRIES {
            return Err("The connection was lost. Start the download again: it goes on where it \
                        stopped."
                .into());
        }
        // Longer after each failed try; Stop is heard meanwhile.
        for _ in 0..(failed * 8) {
            if stop.load(Ordering::Relaxed) {
                return Err(STOPPED.into());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    file.sync_all().map_err(disk)?;
    // The checksum is of what came; this is what is in the file.
    let written = file.metadata().map_err(disk)?.len();
    drop(file);
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let right_size = written == here && (part.size == 0 || here == part.size);
    let right_sum = part.sha256.as_ref().is_none_or(|wanted| wanted.eq_ignore_ascii_case(&sum));
    if !right_size || !right_sum {
        let _ = std::fs::remove_file(&half);
        return Err("The file came damaged and was deleted. Start the download again.".into());
    }
    std::fs::rename(&half, &whole).map_err(disk)
}

/// The bytes that are free on the disk this folder is on.
#[cfg(windows)]
fn free_space(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let mut free = 0;
    // SAFETY: the name lives as long as the call, which writes one number.
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&raw mut free), None, None).ok()?;
    }
    Some(free)
}

#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

/// Where the engines that Bhippi fetched are, each in a folder of its own.
pub fn engines() -> PathBuf {
    root().join("engine")
}

/// The end of the engine's file name for this PC.
fn engine_file() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "-bin-win-vulkan-x64.zip",
        ("windows", "aarch64") => "-bin-win-vulkan-arm64.zip",
        ("macos", "aarch64") => "-bin-macos-arm64.tar.gz",
        ("linux", "x86_64") => "-bin-ubuntu-vulkan-x64.tar.gz",
        _ => return None,
    })
}

/// The file of a release for this computer.
fn asset_for<'a>(release: &'a Value, ending: &str) -> Option<&'a Value> {
    release["assets"].as_array().into_iter().flatten().find(|a| {
        a["name"].as_str().is_some_and(|n| n.starts_with("llama-") && n.ends_with(ending))
    })
}

/// The last release that has a file for this computer (one that is still
/// being built has none yet).
fn last_build(ending: &str) -> Result<Value, String> {
    let list = json(&format!("{ENGINE}?per_page=10"))?;
    let found = list.as_array().into_iter().flatten().find(|r| asset_for(r, ending).is_some());
    found.cloned().ok_or_else(|| "The engine's newest version could not be read.".into())
}

fn recommended() -> Result<Value, String> {
    let mut release = json(&format!("{ENGINE}/latest"))?;
    // A named release only says which numbered one has the files.
    let pointer = release["assets"].as_array().into_iter().flatten().find_map(|a| {
        (a["name"] == "nightly-tag.txt").then(|| a["browser_download_url"].as_str()).flatten()
    });
    if let Some(url) = pointer {
        let tag = text(url, 100)?;
        let tag = tag.trim();
        if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("The engine's newest version could not be read.".into());
        }
        release = json(&format!("{ENGINE}/tags/{tag}"))?;
    }
    Ok(release)
}

/// Gets llama.cpp's official build, checked against the checksum GitHub
/// gives: the one its makers recommend, or with `newest` the last one built,
/// for a model that came out after that. False when it was here already.
pub fn get_engine(newest: bool, stop: &AtomicBool) -> Result<bool, String> {
    let ending = engine_file().ok_or("There is no ready-made engine for this computer.")?;
    let release = if newest { last_build(ending)? } else { recommended()? };
    let tag = release["tag_name"].as_str().unwrap_or_default().to_string();
    let asset = asset_for(&release, ending);
    let (Some(asset), true) = (asset, tag.chars().all(|c| c.is_ascii_alphanumeric())) else {
        return Err("The engine's newest version has no file for this computer.".into());
    };
    let to = engines().join(&tag);
    if to.is_dir() {
        return Ok(false);
    }
    let sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"));
    let url =
        asset["browser_download_url"].as_str().filter(|u| u.starts_with("https://github.com/"));
    let (Some(sum), Some(url)) = (sum, url) else {
        return Err("The engine cannot be checked, so it was not downloaded.".into());
    };
    std::fs::create_dir_all(engines()).map_err(|e| format!("The folder could not be made: {e}"))?;
    let _turn = Turn::wait(&to, stop)?;
    if to.is_dir() {
        // Another download got it meanwhile: new for this one too.
        return Ok(true);
    }
    let part = Part {
        path: asset["name"].as_str().unwrap_or_default().to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
        sha256: Some(sum.to_string()),
    };
    get_file(url, &engines(), &part, stop, &mut |_| ())?;
    let packed = engines().join(part.name());
    let half = engines().join(format!("{tag}.part"));
    let _ = std::fs::remove_dir_all(&half);
    let unpacked = std::fs::create_dir_all(&half).is_ok() && unpack(&packed, &half);
    let _ = std::fs::remove_file(&packed);
    if !unpacked || super::engine_in(&half).is_none() {
        let _ = std::fs::remove_dir_all(&half);
        return Err("The engine could not be unpacked. Try again.".into());
    }
    std::fs::rename(&half, &to)
        .map_err(|e| format!("The engine could not be put in place: {e}"))?;
    Ok(true)
}

/// Windows has a `tar` of its own that reads zip files too.
fn unpack(file: &Path, to: &Path) -> bool {
    let tar = if cfg!(windows) {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(windows).join("System32").join("tar.exe")
    } else {
        "tar".into()
    };
    let mut command = std::process::Command::new(tar);
    command.arg("-xf").arg(file).arg("-C").arg(to);
    super::server::no_window(&mut command);
    command.status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file(name: &str, gb: u64) -> Value {
        json!({ "rfilename": name, "size": gb << 30, "lfs": { "sha256": "ab" } })
    }

    fn model() -> Value {
        json!({
            "id": "unsloth/Qwen4-35B-A3B-GGUF", "downloads": 46, "likes": 5, "gated": false,
            "lastModified": "2026-12-01T10:00:00.000Z",
            "pipeline_tag": "image-text-to-text", "tags": ["gguf"],
            "gguf": { "architecture": "qwen4exp", "total": 56_000_000_000_u64, "context_length": 1_048_576,
                      "chat_template": "{% if tools %}" },
            "cardData": { "license": "apache-2.0" },
            "siblings": [
                { "rfilename": "README.md", "size": 5 },
                file("BF16/Qwen4-35B-A3B-BF16-00001-of-00002.gguf", 50),
                file("BF16/Qwen4-35B-A3B-BF16-00002-of-00002.gguf", 20),
                file("MTP/mtp-Qwen4-35B-A3B-Q8_0.gguf", 2),
                file("Q/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf", 22),
                file("Q/Qwen4-35B-A3B-UD-Q4_K_M-00002-of-00002.gguf", 11),
                file("Qwen4-35B-A3B-UD-IQ2_XS.gguf", 13),
                file("mmproj-BF16.gguf", 1), file("mmproj-F16.gguf", 1), file("mmproj-F32.gguf", 2),
            ],
        })
    }

    #[test]
    fn a_models_versions_are_whole_and_its_helpers_are_not_versions() {
        let detail = read_detail(&model()).unwrap();
        let versions: Vec<_> = detail
            .versions
            .iter()
            .map(|v| (v.quant.as_str(), v.parts.len(), v.size() >> 30))
            .collect();
        assert_eq!(versions, [("UD-IQ2_XS", 1, 13), ("UD-Q4_K_M", 2, 33), ("BF16", 2, 70)]);
        assert_eq!(detail.eyes.unwrap().path, "mmproj-F16.gguf");
        let found = detail.found;
        assert!(found.experts && found.sees && found.tools == Some(true) && !found.gated);
        assert_eq!((found.context, found.updated.as_str()), (1_048_576, "2026-12-01"));
    }

    #[test]
    fn only_models_to_talk_with_are_listed() {
        let of = |id: &str, kind: Value| found(&json!({ "id": id, "pipeline_tag": kind }));
        assert!(of("a/b-GGUF", "text-generation".into()).is_some());
        assert!(of("a/b-GGUF", "text-to-image".into()).is_none());
        assert!(of("a/b-GGUF", Value::Null).is_none(), "nothing says what it is");
        assert!(of("a/Qwen-Embedding-GGUF", "text-generation".into()).is_none());
        assert!(of("a/../../x", "text-generation".into()).is_none());
        let eyes = json!({ "id": "a/b", "pipeline_tag": "image-text-to-text",
            "gguf": { "architecture": "clip", "total": 34_531_328, "chat_template": "x" } });
        let eyes = found(&eyes).unwrap();
        assert_eq!((eyes.params, eyes.tools), (0, None), "that was not about the model");
        assert!(valid_id("Qwen/Qwen2.5-Coder") && !valid_id("a/..") && !valid_id("a/b c"));
        assert!(has_experts("unsloth/qwen4-35b-a3b-gguf") && !has_experts("a/abc-27b"));
    }

    /// Takes the engine's newest build from GitHub into Bhippi's folder.
    #[test]
    #[ignore = "downloads the engine"]
    fn live_the_newest_engine_is_fetched_and_runs() {
        get_engine(true, &AtomicBool::new(false)).unwrap();
        let exe = super::super::runtime(true).unwrap();
        assert!(exe.starts_with(engines()), "{}", exe.display());
        let out = std::process::Command::new(&exe).arg("--list-devices").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        println!("{}: {}", exe.display(), String::from_utf8_lossy(&out.stdout));
    }

    #[test]
    fn the_version_offered_first_fits_this_pc() {
        let versions = read_detail(&model()).unwrap().versions;
        let pc = |card: u64, own: u64| Memory { card: card << 30, own: own << 30 };
        assert_eq!(pc(10, 64).fit(33 << 30), Fit::Shared);
        assert_eq!(pc(10, 64).fit(5 << 30), Fit::Card);
        assert_eq!(pc(10, 64).fit(70 << 30), Fit::TooBig);
        assert_eq!(versions[best(&versions, pc(10, 64), None).unwrap()].quant, "UD-Q4_K_M");
        assert_eq!(
            versions[best(&versions, pc(8, 16), None).unwrap()].quant,
            "UD-IQ2_XS",
            "the big one does not"
        );
        assert_eq!(best(&versions, pc(0, 4), None), None, "nothing fits: no star");
        let tuned = best(&versions, pc(10, 64), Some("UD-IQ2_XS")).unwrap();
        assert_eq!(versions[tuned].quant, "UD-IQ2_XS");
        assert!(best_pick(pc(10, 64)).contains("Qwen4-35B"));
        assert!(best_pick(pc(0, 32)).contains("gpt-oss"));
        assert!(best_pick(pc(12, 16)).contains("9B"));
        assert!(best_pick(pc(0, 8)).contains("4B"));
    }

    #[test]
    fn a_readme_is_left_without_its_header_tags_and_pictures() {
        let text = "---\nlicense: mit\n---\n<div align=\"center\">\n\n![logo](https://x/y.png)\n\
                    </div>\n# Name\nSmall <b>and</b> 3 < 5\n```\n<keep>\n```\n";
        assert_eq!(plain(text), "# Name\nSmall and 3 < 5\n```\n<keep>\n```");
    }

    #[test]
    fn the_part_for_pictures_is_fetched_first() {
        let part = |path: &str| Part { path: path.into(), size: 1, sha256: None };
        let parts = [part("Q/m-00001-of-00002.gguf"), part("Q/m-00002-of-00002.gguf")];
        let parts = [&parts[..], &[part("mmproj-F16.gguf")]].concat();
        let names: Vec<_> = eyes_first(&parts).into_iter().map(Part::name).collect();
        assert_eq!(names, ["mmproj-F16.gguf", "m-00001-of-00002.gguf", "m-00002-of-00002.gguf"]);
    }

    #[test]
    fn one_thread_writes_a_file_and_a_stopped_one_does_not_wait() {
        let (go, stop) = (AtomicBool::new(false), AtomicBool::new(true));
        let path = Path::new("bhippi-turn-test/a.gguf");
        let turn = Turn::wait(path, &go).unwrap();
        assert_eq!(Turn::wait(path, &stop).err().as_deref(), Some(STOPPED));
        assert!(Turn::wait(Path::new("bhippi-turn-test/b.gguf"), &go).is_ok());
        drop(turn);
        assert!(Turn::wait(path, &go).is_ok(), "free again");
    }

    #[test]
    fn an_error_names_the_place_it_came_from() {
        let engine = format!("{ENGINE}/latest");
        assert!(refusal(&engine, 403).starts_with("GitHub allows no more"));
        assert!(refusal(HUB, 403).contains("sign in on Hugging Face"));
        assert!(no_net(&engine).contains("GitHub") && no_net(HUB).contains("Hugging Face"));
        assert!(refusal(&engine, 500).contains("(500)"));
    }

    #[test]
    fn names_go_safely_into_addresses() {
        assert_eq!(escaped(" qwen 4&x=1 "), "qwen%204%26x%3D1");
        assert_eq!(escaped_path("Q4/a b.gguf"), "Q4/a%20b.gguf");
        assert_eq!(quant("Model-x-IQ4_XS"), "IQ4_XS");
        assert_eq!(without_number("a-Q8_0-00002-of-00003.gguf"), "a-Q8_0");
        assert_eq!(without_number("a.gguf"), "a");
    }

    #[test]
    fn a_half_file_loses_only_the_end_a_power_cut_left_empty() {
        let half = std::env::temp_dir().join(format!("bhippi-half-{}", std::process::id()));
        let after = |good: usize, zeros: usize| {
            let mut text = vec![7_u8; good];
            text.resize(good + zeros, 0);
            std::fs::write(&half, text).unwrap();
            let mut file = File::options().read(true).write(true).open(&half).unwrap();
            trust_only_what_is_kept(&mut file).unwrap();
            file.metadata().unwrap().len()
        };
        let kept = KEPT_EVERY as usize;
        assert_eq!(after(5_000, 0), 5_000);
        assert_eq!(after(5_000, 100), 5_100, "a file's own zeros");
        assert_eq!(after(kept + 9, 3 << 20), 9);
        assert_eq!((after(5_000, 9_000), after(0, 9_000), after(0, 0)), (0, 0, 0));
        let _ = std::fs::remove_file(&half);
    }
}
