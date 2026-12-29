//! What a `models()` probe learned, kept in memory for the life of the
//! process so the Providers page and model pickers do not start a whole ACP
//! session every time they ask.
//!
//! - Models are cached per (agent, program path, version, launch arguments, env):
//!   two agents may run one program with other settings, and offer other models;
//!   an update of the CLI changes its version and so asks again. Only
//!   successful probes are cached, so an agent that needed a sign-in is asked
//!   again next time.
//! - The version itself is cached per (program path, version arguments) while
//!   the program file's size and modification time stay the same, so a
//!   repeated probe starts nothing at all.
//! - Whether the last probe (with no extra env) found the agent signed out,
//!   so `detect` can say so.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use bhippi_protocol::ModelInfo;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ModelsKey {
    pub agent: String,
    pub path: PathBuf,
    pub version: Option<String>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// One cache entry; its lock is held while a probe runs, so callers asking
/// at the same time wait for that probe instead of starting their own.
pub(crate) type ModelsSlot = Arc<tokio::sync::Mutex<Option<Vec<ModelInfo>>>>;

static MODELS: LazyLock<Mutex<HashMap<ModelsKey, ModelsSlot>>> = LazyLock::new(Mutex::default);

type VersionKey = (PathBuf, Vec<String>);
/// (file size, modification time) when the version was read, and the version.
type VersionEntry = ((u64, Option<SystemTime>), Option<String>);

static VERSIONS: LazyLock<Mutex<HashMap<VersionKey, VersionEntry>>> = LazyLock::new(Mutex::default);

/// By agent and program.
static SIGNED_OUT: LazyLock<Mutex<HashSet<(String, PathBuf)>>> = LazyLock::new(Mutex::default);

pub(crate) fn models_slot(key: ModelsKey) -> ModelsSlot {
    let mut map = MODELS.lock().unwrap_or_else(PoisonError::into_inner);
    map.entry(key).or_default().clone()
}

fn stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The cached version of `path`, if the file is unchanged since it was read.
pub(crate) fn version(path: &Path, args: &[String]) -> Option<Option<String>> {
    let stamp = stamp(path)?;
    let map = VERSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    map.get(&(path.to_path_buf(), args.to_vec()))
        .filter(|(seen, _)| *seen == stamp)
        .map(|(_, version)| version.clone())
}

pub(crate) fn remember_version(path: &Path, args: &[String], version: Option<String>) {
    let Some(stamp) = stamp(path) else { return };
    let mut map = VERSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    map.insert((path.to_path_buf(), args.to_vec()), (stamp, version));
}

/// Forgets the version of `path` so the next probe reads it again.
pub(crate) fn forget_version(path: &Path) {
    let mut map = VERSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    map.retain(|(p, _), _| p != path);
}

pub(crate) fn set_signed_out(agent: &str, path: &Path, signed_out: bool) {
    let key = (agent.to_owned(), path.to_path_buf());
    let mut set = SIGNED_OUT.lock().unwrap_or_else(PoisonError::into_inner);
    if signed_out {
        set.insert(key);
    } else {
        set.remove(&key);
    }
}

pub(crate) fn signed_out(agent: &str, path: &Path) -> bool {
    let key = (agent.to_owned(), path.to_path_buf());
    SIGNED_OUT.lock().unwrap_or_else(PoisonError::into_inner).contains(&key)
}
