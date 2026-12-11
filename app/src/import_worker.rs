//! 3D files are read in a worker process (engine plan G1.9, acceptance A19):
//! the app starts itself again with `--import-worker <file>`; the worker
//! reads the file and writes the model to its standard output in
//! `bhippi_formats::wire` form. On Windows the worker runs in a job object
//! whose memory limit is the load limit's share of this PC's memory, so a
//! file that would need more stops with a clear message and the app keeps
//! running. A crash in a reader takes only the worker down.

use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

use bhippi_formats::Model;

const FLAG: &str = "--import-worker";
/// Triangles in the early look of a very big model.
const PREVIEW_TRIANGLES: usize = 500_000;

/// Writes one frame: its length (u64, little-endian), then the bytes.
fn write_frame(out: &mut impl std::io::Write, bytes: &[u8]) -> std::io::Result<()> {
    out.write_all(&(bytes.len() as u64).to_le_bytes())?;
    out.write_all(bytes)?;
    out.flush()
}

/// In the worker: reads the file named after the flag and writes frames to
/// stdout: first the shapes alone when there are textures still to decode
/// (so a big file shows at once), then the finished model. Returns the
/// exit code; `None` when this is not a worker.
pub fn run_if_asked() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return None;
    }
    let Some(path) = args.next() else {
        eprintln!("no file given");
        return Some(2);
    };
    let mut model = match bhippi_formats::read_parts(Path::new(&path)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}");
            return Some(2);
        }
    };
    let mut out = std::io::stdout().lock();
    // An early look while the rest is prepared: a lighter stand-in for a
    // very big model, or the shapes before their textures.
    let big = model.stats.triangles > PREVIEW_TRIANGLES * 2;
    if big || !model.pending_textures.is_empty() {
        let early = if big { model.preview(PREVIEW_TRIANGLES) } else { model.clone() };
        if write_frame(&mut out, &bhippi_formats::wire::encode(&early)).is_err() {
            return Some(3);
        }
    }
    let decoded =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.decode_textures()));
    if decoded.is_err() {
        model.warnings.push("a texture could not be decoded".into());
    }
    Some(match write_frame(&mut out, &bhippi_formats::wire::encode(&model)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("could not hand the model over: {e}");
            3
        }
    })
}
/// This PC's physical memory in bytes (`None`: unknown).
pub fn physical_memory() -> Option<u64> {
    bhippi_governor::physical_memory()
}

/// The worker's memory budget for a load limit (percent of this PC's memory).
pub fn budget_for(load_limit_percent: u32) -> Option<u64> {
    // Test hook (smoke runs): a fixed budget in megabytes.
    if let Some(mb) =
        std::env::var("BHIPPI_IMPORT_BUDGET_MB").ok().and_then(|v| v.parse::<u64>().ok())
    {
        return Some(mb << 20);
    }
    bhippi_governor::Limits::new(load_limit_percent).memory()
}

fn gigabytes(bytes: u64) -> String {
    if bytes < 1 << 30 {
        return format!("{} MB", bytes >> 20);
    }
    format!("{:.1} GB", bytes as f64 / f64::from(1u32 << 30))
}

/// The model cache (engine plan G1.5): models already read, by the content
/// hash of their file: in the game project's `.bhippi/cache/models` when
/// the file is inside a game project (a folder with `game.json`), else in
/// the app's local cache folder.
mod cache {
    use std::hash::Hasher as _;
    use std::io::Read as _;
    use std::path::{Path, PathBuf};

    /// The app's cache holds at most this much; the oldest entries go first.
    const MAX_BYTES: u64 = 2 << 30;
    /// A project's own cache holds at most this much.
    const PROJECT_MAX_BYTES: u64 = 1 << 30;

    /// The game project holding `path` (the nearest folder above it with a
    /// `game.json`), if any.
    pub fn project_of(path: &Path) -> Option<PathBuf> {
        path.parent()?
            .ancestors()
            .find(|dir| dir.join("game.json").is_file())
            .map(Path::to_path_buf)
    }

    /// Where `path`'s model is cached, and that cache's size limit.
    pub fn dir_for(path: &Path) -> Option<(PathBuf, u64)> {
        match project_of(path) {
            Some(project) => {
                Some((project.join(".bhippi").join("cache").join("models"), PROJECT_MAX_BYTES))
            }
            None => Some((app_dir()?, MAX_BYTES)),
        }
    }

    /// The app's own model cache folder.
    pub fn app_dir() -> Option<PathBuf> {
        let base =
            std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("XDG_CACHE_HOME"))?;
        Some(PathBuf::from(base).join("BhippiOS").join("cache").join("models"))
    }

    /// A hash of the file's bytes (and the app version, the wire format and
    /// the readers' tag, so a reader change never serves an old result).
    pub fn key(path: &Path) -> Option<String> {
        let mut f = std::fs::File::open(path).ok()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write(env!("CARGO_PKG_VERSION").as_bytes());
        h.write(bhippi_formats::wire::FORMAT_TAG.as_bytes());
        h.write(bhippi_formats::READERS_TAG.as_bytes());
        let mut buf = vec![0u8; 1 << 20];
        let mut total = 0u64;
        loop {
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            total += n as u64;
            h.write(&buf[..n]);
        }
        h.write_u64(total);
        Some(format!("{:016x}", h.finish()))
    }

    pub fn load(dir: &Path, key: &str) -> Option<Vec<u8>> {
        std::fs::read(dir.join(format!("{key}.bhmd"))).ok()
    }

    pub fn store(dir: &Path, max: u64, key: &str, bytes: &[u8]) {
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        // A project's cache keeps itself out of git (`.bhippi/cache/*`).
        if let Some(cache) = dir.parent().filter(|c| c.ends_with(".bhippi/cache")) {
            let ignore = cache.join(".gitignore");
            if !ignore.exists() {
                let _ = std::fs::write(ignore, "*\n");
            }
        }
        // Write then rename, so a half-written entry is never read.
        let tmp = dir.join(format!("{key}.tmp"));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(format!("{key}.bhmd")));
        }
        trim(dir, max);
    }

    fn trim(dir: &Path, max: u64) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort();
        for (_, len, path) in files {
            if total <= max {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }
}

/// Reads `path`: from the model cache when its contents were read before,
/// else in a worker process held to `budget` bytes of memory (and cached).
/// `early` gets the shapes alone first when textures are still decoding.
pub fn read(
    path: &Path,
    budget: Option<u64>,
    early: &mut dyn FnMut(Model),
) -> Result<Model, String> {
    let key = cache::key(path);
    let place = cache::dir_for(path);
    if let (Some(key), Some((dir, _))) = (&key, &place)
        && let Some(bytes) = cache::load(dir, key)
        && let Ok(model) = bhippi_formats::wire::decode(&bytes)
    {
        return Ok(model);
    }
    let (model, bytes) = read_fresh(path, budget, early)?;
    if let (Some(key), Some((dir, max))) = (key, place) {
        cache::store(&dir, max, &key, &bytes);
    }
    Ok(model)
}

/// Reads `path` in a worker process held to `budget` bytes of memory;
/// the model and its encoded bytes.
fn read_fresh(
    path: &Path,
    budget: Option<u64>,
    early: &mut dyn FnMut(Model),
) -> Result<(Model, Vec<u8>), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not start the reader: {e}"))?;
    let mut command = Command::new(exe);
    command.arg(FLAG).arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("Could not start the reader: {e}"))?;
    // Held to the load limit (Windows: job object; elsewhere not yet).
    let job = bhippi_governor::Job::hold(
        child.id(),
        budget,
        Some(bhippi_governor::Limits::new(crate::prefs::engine_load_limit()).cpu_rate()),
    );
    let mut stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    // Frames as they come: the last one is the model; any before it is
    // the early look (shapes before their textures).
    let mut bytes = Vec::new();
    if let Some(out) = child.stdout.as_mut() {
        let mut len = [0u8; 8];
        while out.read_exact(&mut len).is_ok() {
            let n = usize::try_from(u64::from_le_bytes(len)).unwrap_or(usize::MAX);
            let mut frame = Vec::new();
            if out.take(n as u64).read_to_end(&mut frame).is_err() || frame.len() != n {
                break;
            }
            if !bytes.is_empty()
                && let Ok(m) = bhippi_formats::wire::decode(&bytes)
            {
                early(m);
            }
            bytes = frame;
        }
    }
    let status = child.wait().map_err(|e| format!("The reader stopped: {e}"))?;
    let errors = errors.join().unwrap_or_default();
    // The worker came close to its limit: whatever failed, memory ran out.
    let near_limit = match (&job, budget) {
        (Some(job), Some(b)) => job.peak_memory().is_some_and(|p| p >= b / 10 * 9),
        _ => false,
    };
    if status.success() {
        let model = bhippi_formats::wire::decode(&bytes).map_err(|e| e.to_string())?;
        return Ok((model, bytes));
    }
    let out_of_memory = near_limit
        || errors.contains("memory allocation")
        || errors.contains("capacity overflow")
        || status.code().is_some_and(|c| c as u32 == 0xC000_0409 || c as u32 == 0xC000_0017);
    if out_of_memory {
        return Err(match budget {
            Some(b) => format!(
                "This file needs more memory than the load limit allows ({}). Raise the limit in \
                 Settings \u{203a} 3D & engine.",
                gigabytes(b)
            ),
            None => "This file needs more memory than this PC can give it.".into(),
        });
    }
    let message =
        errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
    Err(if message.is_empty() {
        format!("The reader stopped unexpectedly ({status}).")
    } else {
        message
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_scale_with_the_limit() {
        if let Some(total) = physical_memory() {
            assert!(total > 1 << 28);
            let b = budget_for(80).unwrap();
            assert!(b <= total && b > total / 2);
        }
        assert_eq!(gigabytes(3 << 30), "3.0 GB");
        assert_eq!(gigabytes(40 << 20), "40 MB");
    }

    #[test]
    fn models_in_a_game_project_are_cached_in_its_own_folder() {
        let root = std::env::temp_dir().join(format!("bhippi-cache-test-{}", std::process::id()));
        let game = root.join("game");
        let model_dir = game.join("assets").join("models");
        std::fs::create_dir_all(&model_dir).unwrap();
        std::fs::write(game.join("game.json"), "{}").unwrap();
        let model = model_dir.join("crate.glb");
        std::fs::write(&model, b"glb").unwrap();
        // Inside the game: its own `.bhippi/cache/models`.
        assert_eq!(cache::project_of(&model).as_deref(), Some(game.as_path()));
        let (dir, _) = cache::dir_for(&model).unwrap();
        assert_eq!(dir, game.join(".bhippi").join("cache").join("models"));
        // Stored there, kept out of git, and read back.
        cache::store(&dir, 1 << 20, "abc", b"bytes");
        assert_eq!(cache::load(&dir, "abc").as_deref(), Some(&b"bytes"[..]));
        let ignore = std::fs::read_to_string(game.join(".bhippi/cache/.gitignore")).unwrap();
        assert_eq!(ignore.trim(), "*");
        // Outside any game: the app's cache.
        let loose = root.join("loose.glb");
        std::fs::write(&loose, b"glb").unwrap();
        assert_eq!(cache::project_of(&loose), None);
        assert_eq!(cache::dir_for(&loose).map(|d| d.0), cache::app_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
