//! Models other programs run: LM Studio and Ollama are found by themselves,
//! any other OpenAI-style address is added in Settings › Providers. Bhippi
//! only talks to them; loading and ejecting stays with the program.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bhippi_ui::limits::{LocalModelState, LocalPhase};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::server::{changed, get_at};

/// The setting the user's own addresses are kept under (JSON).
pub const SETTING: &str = "local_models.addresses";

/// A program that serves models at an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// Short and fixed: part of the choices stored with chats.
    pub key: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Where its OpenAI-style paths start, e.g. `/v1`.
    pub base: String,
}

/// A model a server offers, with the context it runs with if it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub context: Option<u64>,
}

#[derive(Default)]
struct Known {
    own: Vec<Server>,
    /// What each server offered when last asked; absent: it did not answer.
    offers: BTreeMap<String, Vec<Offer>>,
}

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
/// Counts changes of what is offered: the pickers' lists are then old.
static VERSION: AtomicU64 = AtomicU64::new(0);

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

fn found_by_itself() -> [Server; 2] {
    let server = |key: &str, name: &str, port| Server {
        key: key.into(),
        name: name.into(),
        host: "127.0.0.1".into(),
        port,
        base: "/v1".into(),
    };
    [server("lmstudio", "LM Studio", 1234), server("ollama", "Ollama", 11434)]
}

/// Every server, the two known ones first.
pub fn servers() -> Vec<Server> {
    found_by_itself().into_iter().chain(known().own.iter().cloned()).collect()
}

pub fn find(key: &str) -> Option<Server> {
    servers().into_iter().find(|s| s.key == key)
}

/// What a server offered when last asked; `None`: it did not answer.
pub fn offers(key: &str) -> Option<Vec<Offer>> {
    known().offers.get(key).cloned()
}

/// Other models are in the list now: pickers ask again.
pub(super) fn list_changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    changed();
}

/// Takes over the saved addresses.
pub fn restore(json: &str) {
    known().own = serde_json::from_str(json).unwrap_or_default();
}

/// Adds an address; gives back what to save.
pub fn add(address: &str) -> Result<(Server, String), String> {
    let (host, port, base) = parse(address)?;
    if servers().iter().any(|s| s.host == host && s.port == port) {
        return Err("That address is already in the list.".into());
    }
    let mut known = known();
    let server = Server {
        key: key_of(&host, port, &base),
        name: format!("{host}:{port}"),
        host,
        port,
        base,
    };
    known.own.push(server.clone());
    Ok((server, serde_json::to_string(&known.own).unwrap_or_default()))
}

/// The key of an address the user added. It comes from the address, so a
/// chat never goes on at another server than the one it was held with, and
/// the same server added again has its chats back. (Keys saved before this
/// were numbers: "own1".)
fn key_of(host: &str, port: u16, base: &str) -> String {
    let sum = Sha256::digest(format!("{host}:{port}{base}"));
    let short: String = sum.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("own{short}")
}

/// What the `Host` header says for a server: proxies that serve several
/// names go by it, and expect no port when it is the usual one.
pub(super) fn host_header(host: &str, port: u16) -> String {
    if port == 80 { host.to_string() } else { format!("{host}:{port}") }
}

/// Takes an address out; gives back what to save.
pub fn remove(key: &str) -> String {
    let mut known = known();
    known.own.retain(|s| s.key != key);
    if known.offers.remove(key).is_some() {
        VERSION.fetch_add(1, Ordering::Relaxed);
    }
    changed();
    serde_json::to_string(&known.own).unwrap_or_default()
}

/// "192.168.1.5:1234", "http://localhost:8000/v1/" as host, port and base.
fn parse(address: &str) -> Result<(String, u16, String), String> {
    let text = address.trim();
    if text.to_ascii_lowercase().starts_with("https://") {
        return Err("Only http:// addresses work for now, on this PC or your own network.".into());
    }
    let text = text.strip_prefix("http://").unwrap_or(text);
    let (place, path) = text.split_once('/').unwrap_or((text, ""));
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) => {
            (host, port.parse().map_err(|_| "The part after the colon is not a port.")?)
        }
        None => (place, 80),
    };
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    if host.is_empty() || !host.chars().all(fits) {
        return Err("Write it like localhost:1234 or 192.168.1.5:8000/v1.".into());
    }
    let path = path.trim_matches('/');
    if path.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err("The address has a space in it.".into());
    }
    let base = if path.is_empty() { "/v1".into() } else { format!("/{path}") };
    Ok((host.to_ascii_lowercase(), port, base))
}

/// Asks a server what it offers and keeps the answer.
pub fn look(server: &Server) {
    let offers = ask(server);
    let mut known = known();
    let before = known.offers.get(&server.key).cloned();
    if before != offers {
        match offers {
            Some(offers) => known.offers.insert(server.key.clone(), offers),
            None => known.offers.remove(&server.key),
        };
        VERSION.fetch_add(1, Ordering::Relaxed);
        drop(known);
        changed();
    }
}

pub fn look_at_all() {
    servers().iter().for_each(look);
}

/// Looks beside the app's work, at most every few seconds: a program that was
/// started or closed meanwhile is noticed when the user comes back.
pub fn look_soon() {
    const GAP: Duration = Duration::from_secs(5);
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.is_none_or(|at| at.elapsed() >= GAP) {
        *last = Some(Instant::now());
        std::thread::spawn(look_at_all);
    }
}

fn ask(server: &Server) -> Option<Vec<Offer>> {
    let json = |path: &str| -> Option<Value> {
        let (200, body) = get_at(&server.host, server.port, path)? else { return None };
        serde_json::from_str(&body).ok()
    };
    let list = json(&format!("{}/models", server.base))?;
    // Each program has its own way to say how much context it gives.
    let more = match server.key.as_str() {
        "lmstudio" => json("/api/v0/models"),
        "ollama" => json("/api/ps"),
        _ => json("/props").or_else(|| json("/api/v0/models")),
    };
    Some(read_offers(&list, more.as_ref().unwrap_or(&Value::Null)))
}

fn read_offers(list: &Value, more: &Value) -> Vec<Offer> {
    let context_of = |id: &str| {
        let same = |m: &&Value| m["id"] == id || m["name"] == id || m["model"] == id;
        let row = more["data"].as_array().or(more["models"].as_array())?.iter().find(same)?;
        row["loaded_context_length"].as_u64().or(row["context_length"].as_u64())
    };
    let one = more.pointer("/default_generation_settings/n_ctx").and_then(Value::as_u64);
    list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        // Models that only turn text into numbers cannot chat.
        .filter(|id| !id.to_ascii_lowercase().contains("embed"))
        .map(|id| Offer { id: id.to_string(), context: context_of(id).or(one) })
        .collect()
}

/// What OpenCode is told when a server does not say its context.
const ASSUMED_CONTEXT: u64 = 16_384;

/// OpenCode's providers for the servers that answered, behind the relay.
pub fn providers(relay: u16) -> Vec<(String, Value)> {
    servers()
        .into_iter()
        .filter_map(|server| {
            let models: serde_json::Map<String, Value> = offers(&server.key)?
                .into_iter()
                .map(|offer| {
                    let context = offer.context.unwrap_or(ASSUMED_CONTEXT);
                    let model = json!({
                        "name": offer.id,
                        "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
                        "limit": { "context": context, "output": (context / 8).clamp(1_024, 8_192) },
                    });
                    (offer.id, model)
                })
                .collect();
            let provider = json!({
                "name": server.name,
                "package": "@ai-sdk/openai-compatible",
                "settings": {
                    "baseURL": format!("http://127.0.0.1:{relay}/o/{}", server.key),
                    // A model may be loading for longer than its five minutes.
                    "headerTimeout": false,
                },
                "models": models,
            });
            (!models_empty(&provider)).then(|| (format!("bhippi-{}", server.key), provider))
        })
        .collect()
}

fn models_empty(provider: &Value) -> bool {
    provider["models"].as_object().is_none_or(serde_json::Map::is_empty)
}

/// The server and model of a chat's choice, `bhippi-<key>/<model>`.
fn chosen(choice: &str) -> Option<(Server, &str)> {
    let (key, model) = choice.strip_prefix("bhippi-")?.split_once('/')?;
    Some((find(key)?, model))
}

/// How the composer shows a chat's model from another program.
pub fn facts(choice: &str) -> Option<LocalModelState> {
    let (server, model) = chosen(choice)?;
    let offers = offers(&server.key);
    let phase = match &offers {
        Some(_) if has(&server, model) => LocalPhase::Ready,
        Some(_) => LocalPhase::Failed(format!("{} does not offer {model} any more.", server.name)),
        None => LocalPhase::Failed(not_there(&server)),
    };
    let context = offers.into_iter().flatten().find(|o| o.id == model).and_then(|o| o.context);
    let name = model.rsplit('/').next().unwrap_or(model).to_string();
    Some(LocalModelState { name: name.into(), phase, context, ..Default::default() })
}

/// Why a server cannot be used, and what to do.
pub fn not_there(server: &Server) -> String {
    match server.key.as_str() {
        "lmstudio" => "LM Studio does not answer. Open it and start its server (Developer › \
                       Start server); this chat goes on by itself."
            .into(),
        "ollama" => "Ollama does not answer. Start it; this chat goes on by itself.".into(),
        _ => format!("Nothing answers at {}. Start the program there.", server.name),
    }
}

/// Whether the program is open and has the model.
fn has(server: &Server, model: &str) -> bool {
    offers(&server.key).is_some_and(|all| all.iter().any(|o| o.id == model))
}

/// Looks again every few seconds while a chat on screen waits for a program
/// that is not open or does not have its model; stops when none does.
pub fn wait_for(choices: Vec<String>) {
    static WAITING: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static RUNS: AtomicBool = AtomicBool::new(false);
    let missing = |choices: &[String]| -> Vec<Server> {
        choices
            .iter()
            .filter_map(|c| chosen(c))
            .filter(|(server, model)| !has(server, model))
            .map(|(server, _)| server)
            .collect()
    };
    let any = !missing(&choices).is_empty();
    *WAITING.lock().unwrap_or_else(PoisonError::into_inner) = choices;
    if any && !RUNS.swap(true, Ordering::SeqCst) {
        std::thread::spawn(move || {
            loop {
                let choices = WAITING.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let left = missing(&choices);
                if left.is_empty() {
                    break;
                }
                left.iter().for_each(look);
                std::thread::sleep(Duration::from_secs(4));
            }
            RUNS.store(false, Ordering::SeqCst);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_the_way_people_write_them() {
        let ok = |s: &str| parse(s).unwrap();
        assert_eq!(ok("localhost:1234"), ("localhost".into(), 1234, "/v1".into()));
        assert_eq!(ok(" http://192.168.1.5:8000/v1/ "), ("192.168.1.5".into(), 8000, "/v1".into()));
        assert_eq!(ok("http://box/api/openai").2, "/api/openai");
        for bad in ["", "https://x.example", "local host:1", "pc:port", "pc:1/a b"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn offers_come_with_the_context_each_program_reports() {
        let list = json!({ "data": [{ "id": "qwen/q3" }, { "id": "text-embedding-nomic" }] });
        let studio = json!({ "data": [{ "id": "qwen/q3", "loaded_context_length": 8192 }] });
        let q3 = |context| vec![Offer { id: "qwen/q3".into(), context }];
        assert_eq!(read_offers(&list, &studio), q3(Some(8192)));
        assert_eq!(read_offers(&list, &Value::Null), q3(None));
        let llama = json!({ "default_generation_settings": { "n_ctx": 4096 } });
        assert_eq!(read_offers(&list, &llama), q3(Some(4096)));
        let ollama = json!({ "models": [{ "name": "qwen/q3", "context_length": 40_960 }] });
        assert_eq!(read_offers(&list, &ollama), q3(Some(40_960)));
    }

    #[test]
    fn a_key_belongs_to_one_address_for_good() {
        let key = key_of("box", 80, "/v1");
        assert_eq!(key, key_of("box", 80, "/v1"));
        assert!(key.starts_with("own") && !key.contains('/') && key.len() == 15, "{key}");
        for other in [("office", 80, "/v1"), ("box", 81, "/v1"), ("box", 80, "/api")] {
            assert_ne!(key, key_of(other.0, other.1, other.2));
        }
        assert_eq!(host_header("box", 80), "box");
        assert_eq!(host_header("box", 8000), "box:8000");
    }

    #[test]
    fn a_model_a_program_no_longer_has_is_not_ready() {
        let offer = Offer { id: "here".into(), context: None };
        known().offers.insert("lmstudio".into(), vec![offer]);
        let phase = |choice: &str| facts(choice).unwrap().phase;
        assert_eq!(phase("bhippi-lmstudio/here"), LocalPhase::Ready);
        let gone = LocalPhase::Failed("LM Studio does not offer gone any more.".into());
        assert_eq!(phase("bhippi-lmstudio/gone"), gone);
        known().offers.remove("lmstudio");
    }

    #[test]
    fn a_choice_names_its_program_and_model() {
        let (server, model) = chosen("bhippi-lmstudio/qwen/qwen3-4b").unwrap();
        assert_eq!((server.key.as_str(), model), ("lmstudio", "qwen/qwen3-4b"));
        assert!(chosen("bhippi-8080/qwen4").is_none(), "one of Bhippi's own");
        assert!(facts("bhippi-ollama/x").is_some_and(|f| !f.takes_messages()));
    }
}
