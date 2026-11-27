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
const REDACTED: &str = "[redacted]";

/// Remembers the data folder (call once at startup).
pub fn init(data_dir: &Path) {
    let _ = DATA_DIR.set(data_dir.to_path_buf());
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

/// Words in a setting name or `name=value` pair that mark a secret.
const SECRET_NAMES: [&str; 9] = [
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "api_key",
    "authorization",
    "credential",
    "cookie",
];

/// True when a setting or field name holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase().replace('-', "_");
    SECRET_NAMES.iter().any(|word| lower.contains(word))
        || lower == "key"
        || lower.ends_with("_key")
        || lower.ends_with(".key")
}

/// Well-known token prefixes (GitHub, OpenAI/Anthropic-style, Slack, Google).
const TOKEN_PREFIXES: [&str; 9] =
    ["ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AIza"];

fn is_uuid(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n)
        && word.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// True for a word that looks like a credential: a known token prefix, or
/// a long run of mixed letters and digits (UUIDs and paths are kept).
pub fn looks_like_token(word: &str) -> bool {
    if TOKEN_PREFIXES.iter().any(|p| word.starts_with(p) && word.len() >= p.len() + 12) {
        return true;
    }
    if word.len() < 32 || is_uuid(word) {
        return false;
    }
    let letters = word.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
    let allowed =
        word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '='));
    allowed && letters >= 8 && digits >= 4
}

/// Removes secrets from free text: values after secret-looking names
/// (`token=…`, `"apiKey": "…"`, `Authorization: Bearer …`) and anything
/// that looks like a token by itself.
pub fn redact(text: &str) -> String {
    text.lines().map(|line| redact_line(&redact_emails(line))).collect::<Vec<_>>().join("\n")
}

const EMAIL: &str = "[email]";

/// Email addresses replaced by `[email]` (an account named by its address
/// shows up in sign-in commands and messages).
pub fn redact_emails(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let local = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
    let domain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-');
    let mut out = String::with_capacity(line.len());
    // Everything before `copied` is in `out` already.
    let mut copied = 0;
    for at in (0..chars.len()).filter(|&i| chars[i] == '@') {
        if at < copied {
            continue;
        }
        let mut start = at;
        while start > copied && local(chars[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && domain(chars[end]) {
            end += 1;
        }
        // A trailing dot ends the sentence, not the address.
        while end > at + 1 && chars[end - 1] == '.' {
            end -= 1;
        }
        let host = &chars[at + 1..end];
        if start < at && host.contains(&'.') && host.first().is_some_and(|c| c.is_alphanumeric()) {
            out.extend(&chars[copied..start]);
            out.push_str(EMAIL);
            copied = end;
        }
    }
    out.extend(&chars[copied..]);
    out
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

fn redact_line(line: &str) -> String {
    // `name=value`, `name: value`, `"name": "value"` with a secret name.
    for sep in ['=', ':'] {
        if let Some(at) = line.find(sep) {
            let name = line[..at].trim().trim_matches(['"', '\'']);
            let plain =
                name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if !name.is_empty()
                && plain
                && is_secret_name(name)
                && !line[at + 1..].trim().is_empty()
            {
                return format!("{}{sep} {REDACTED}", &line[..at]);
            }
        }
    }
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    let mut after_bearer = false;
    let flush = |word: &mut String, out: &mut String, after_bearer: &mut bool| {
        if word.is_empty() {
            return;
        }
        if *after_bearer || looks_like_token(word) {
            out.push_str(REDACTED);
        } else if let Some((name, _)) = word.split_once('=')
            && is_secret_name(name)
        {
            // `?token=…` inside a URL.
            out.push_str(name);
            out.push('=');
            out.push_str(REDACTED);
        } else {
            out.push_str(word);
        }
        *after_bearer = word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic");
        word.clear();
    };
    for ch in line.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/' | '=' | '.') {
            word.push(ch);
        } else {
            flush(&mut word, &mut out, &mut after_bearer);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out, &mut after_bearer);
    out
}

/// One setting as the diagnostics show it.
pub fn redact_setting(key: &str, value: &str) -> String {
    if is_secret_name(key) { REDACTED.to_string() } else { redact(value) }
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
    let mut command = std::process::Command::new("explorer.exe");
    if path.is_file() {
        command.arg(format!("/select,{}", path.display()));
    } else {
        command.arg(path);
    }
    let _ = command.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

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
