//! The log file, and the diagnostics zip from Settings › About. Nothing
//! secret leaves the PC through it: tokens, keys and passwords are replaced
//! by `[redacted]`, and the database, browser profile and credentials are
//! never included.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
/// The log starts over once it passes this size.
const LOG_LIMIT: u64 = 1_000_000;
pub use bhippi_core::redact::redact;
use bhippi_core::redact::{REDACTED, is_secret_name};

/// Remembers the data folder (call once at startup).
pub fn init(data_dir: &Path) {
    if DATA_DIR.set(data_dir.to_path_buf()).is_ok() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Never persist panic payloads, user paths or thread names.
            if let Some(at) = info.location() {
                let file = at.file().rsplit(['/', '\\']).next().unwrap_or("unknown");
                log(&format!(
                    "Rust panic in {file}:{}:{} (Bhippi {})",
                    at.line(),
                    at.column(),
                    env!("CARGO_PKG_VERSION")
                ));
            }
            previous(info);
        }));
    }
}

/// The data folder, once [`init`] ran.
pub fn data_dir() -> Option<PathBuf> {
    DATA_DIR.get().cloned()
}

/// `<data>/logs`, created when missing.
pub fn logs_dir() -> Option<PathBuf> {
    let dir = DATA_DIR.get()?.join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Appends a timestamped line to `logs/bhippi.log` (secrets removed).
pub fn log(line: &str) {
    let Some(dir) = logs_dir() else { return };
    let path = dir.join("bhippi.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::rename(&path, dir.join("bhippi.old.log"));
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{stamp} {}", redact(line));
    }
}

/// Logs an error toast or notice the app showed, once per message in a
/// row per kind (the views redraw it many times while it is up).
pub fn log_notice(kind: &str, message: &str) {
    static LAST: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match last.iter_mut().find(|(k, _)| k == kind) {
        Some((_, shown)) if shown == message => return,
        Some((_, shown)) => *shown = message.to_string(),
        None => last.push((kind.to_string(), message.to_string())),
    }
    drop(last);
    log(&format!("{kind}: {message}"));
}

/// One setting as the diagnostics show it.
pub fn redact_setting(key: &str, value: &str) -> String {
    // Paired phones carry token hashes: left out like secrets.
    if is_secret_name(key) || key == bhippi_phone::DEVICES_KEY {
        REDACTED.to_string()
    } else {
        redact(value)
    }
}

/// What goes into the zip, gathered on the UI thread.
pub struct Report {
    pub about: String,
    pub settings: Vec<(String, String)>,
    pub agents: String,
    pub stats: String,
}

/// Writes `bhippi-diagnostics-<time>.zip` into `dir` and returns its path.
pub fn export(report: &Report, dir: &Path) -> Result<PathBuf, String> {
    use zip::write::SimpleFileOptions;

    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("bhippi-diagnostics-{stamp}.zip"));
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    let mut add = |name: &str, text: &str| -> Result<(), String> {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())
    };
    add("about.txt", &redact(&report.about))?;
    let settings: String =
        report.settings.iter().map(|(k, v)| format!("{k} = {}\n", redact_setting(k, v))).collect();
    add("settings.txt", &settings)?;
    add("agents.txt", &redact(&report.agents))?;
    add("stats.txt", &redact(&report.stats))?;
    if let Some(logs) = logs_dir() {
        for name in ["bhippi.log", "bhippi.old.log"] {
            if let Ok(text) = std::fs::read_to_string(logs.join(name)) {
                add(&format!("logs/{name}"), &redact(&text))?;
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(path)
}

/// Opens a folder in Explorer (or selects a file in it).
pub fn reveal(path: &Path) {
    if bhippi_protocol::hands_tied() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut command = std::process::Command::new("explorer.exe");
        // Explorer reads its own command line: the path alone goes in
        // quotes (spaces, commas), with backslashes and no `\\?\` prefix.
        command.raw_arg(explorer_arg(path, path.is_file()));
        let _ = command.spawn();
    }
    #[cfg(not(windows))]
    {
        let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
        let app = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = std::process::Command::new(app).arg(dir).spawn();
    }
}

/// Explorer's argument for `path`: `/select,"C:\a b\c.mp4"` for a file,
/// `"C:\a b"` for a folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn explorer_arg(path: &Path, select: bool) -> String {
    let shown = path.to_string_lossy().replace('/', "\\");
    let plain = match shown.strip_prefix("\\\\?\\UNC\\") {
        Some(share) => format!("\\\\{share}"),
        None => shown.strip_prefix("\\\\?\\").unwrap_or(&shown).to_string(),
    };
    if select { format!("/select,\"{plain}\"") } else { format!("\"{plain}\"") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_core::redact::redact_emails;

    #[test]
    fn explorer_gets_a_quoted_backslash_path() {
        let file = Path::new("C:/Users/me/My Videos/clip, final.mp4");
        assert_eq!(explorer_arg(file, true), r#"/select,"C:\Users\me\My Videos\clip, final.mp4""#);
        assert_eq!(explorer_arg(Path::new(r"\\?\C:\a b"), false), r#""C:\a b""#);
        assert_eq!(explorer_arg(Path::new(r"\\?\UNC\nas\share\x"), false), r#""\\nas\share\x""#);
    }

    #[test]
    fn emails_are_hidden() {
        assert_eq!(
            redact("Could not start claude auth login --email jane.doe+x@mail.example.com."),
            "Could not start claude auth login --email [email]."
        );
        assert_eq!(redact_emails("<a@b.io>, c@d.org"), "<[email]>, [email]");
        // Not addresses: npm scopes, a lone @, a host without a dot.
        assert_eq!(redact_emails(r"node_modules\@anthropic-ai\x"), r"node_modules\@anthropic-ai\x");
        assert_eq!(redact_emails("me @ home, user@localhost"), "me @ home, user@localhost");
    }

    #[test]
    fn secret_settings_are_hidden_whole() {
        assert_eq!(redact_setting("updates.token", "github_pat_abc"), REDACTED);
        assert_eq!(redact_setting("voice.deepgram_key", "x"), REDACTED);
        assert_eq!(redact_setting(bhippi_phone::DEVICES_KEY, "[]"), REDACTED);
        assert_eq!(redact_setting("ui.theme", "dark"), "dark");
        assert!(!is_secret_name("keyboard.layout"));
        assert!(!is_secret_name("monkey"));
    }

    #[test]
    fn name_value_pairs_lose_their_values() {
        assert_eq!(redact("GITHUB_TOKEN=abc123"), format!("GITHUB_TOKEN= {REDACTED}"));
        assert_eq!(redact(r#"  "apiKey": "zzz","#), format!(r#"  "apiKey": {REDACTED}"#));
        assert_eq!(redact("Authorization: Bearer abc"), format!("Authorization: {REDACTED}"));
    }

    #[test]
    fn tokens_in_free_text_are_replaced() {
        let line = "used ghp_1234567890abcdefghij and sk-ant-api03-ABCDEFGHIJKLmnop to call";
        let out = redact(line);
        assert!(!out.contains("ghp_"), "{out}");
        assert!(!out.contains("sk-ant"), "{out}");
        assert!(out.starts_with("used [redacted] and [redacted] to call"));
        let bearer = redact("header was Bearer abcdef then more");
        assert_eq!(bearer, format!("header was Bearer {REDACTED} then more"));
        assert_eq!(
            redact("open https://x.test/a?token=abc&page=2"),
            format!("open https://x.test/a?token={REDACTED}&page=2")
        );
        let long = "k=v x Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5MGFiY2RlZg9 end";
        assert!(redact(long).contains(REDACTED));
    }

    #[test]
    fn ordinary_text_survives() {
        for line in [
            r"D:\Projects\Bhippi OS\target\debug\bhippi.exe started",
            "chat 1a2b3c4d-1234-4abc-8def-0123456789ab finished in 12s",
            "Claude Code 2.1.331 signed in",
        ] {
            assert_eq!(redact(line), line);
        }
    }

    #[test]
    fn export_writes_a_redacted_zip() {
        let dir = std::env::temp_dir().join(format!("bhippi-diag-{}", std::process::id()));
        let report = Report {
            about: "Bhippi OS 0.1.0".into(),
            settings: vec![
                ("updates.token".into(), "github_pat_secretsecret".into()),
                ("ui.theme".into(), "dark".into()),
            ],
            agents: "claude 2.1 token=ghp_aaaaaaaaaaaaaaaaaaaa".into(),
            stats: "2 projects".into(),
        };
        let path = export(&report, &dir).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut all = String::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            std::io::Read::read_to_string(&mut file, &mut all).unwrap();
        }
        assert!(all.contains("ui.theme = dark"));
        assert!(!all.contains("github_pat_secret"));
        assert!(!all.contains("ghp_aaaa"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
