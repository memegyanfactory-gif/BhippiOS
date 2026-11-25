//! Downloads: every file a page wants to save is held until the user answers
//! "Save file.zip (12 MB) from example.com?". Agents have no tool for this,
//! so they can never accept one. Pure helpers live here; the WebView2 side
//! is in the engine.

use std::path::{Path, PathBuf};

pub type DownloadId = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    /// Waiting for Save or Cancel.
    Asking,
    /// Saving; bytes so far.
    Saving { received: u64 },
    /// Saved at this path.
    Done(PathBuf),
    /// The user cancelled.
    Cancelled,
    /// WebView2 gave up (network error, disk full…).
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadInfo {
    pub id: DownloadId,
    /// The tab the page was in.
    pub tab: u64,
    pub file_name: String,
    /// The host the file comes from.
    pub host: String,
    /// Size the server announced, if any.
    pub total: Option<u64>,
    pub state: DownloadState,
}

impl DownloadInfo {
    /// "Save report.pdf (1.2 MB) from example.com?"
    pub fn question(&self) -> String {
        let size =
            self.total.map(|t| format!(" ({})", crate::network::human_size(t))).unwrap_or_default();
        format!("Save {}{size} from {}?", self.file_name, self.host)
    }

    /// Progress from 0 to 1 while saving, when the size is known.
    pub fn progress(&self) -> Option<f32> {
        match (&self.state, self.total) {
            (DownloadState::Saving { received }, Some(total)) if total > 0 => {
                Some((*received as f32 / total as f32).clamp(0., 1.))
            }
            _ => None,
        }
    }

    pub fn is_finished(&self) -> bool {
        matches!(
            self.state,
            DownloadState::Done(_) | DownloadState::Cancelled | DownloadState::Failed(_)
        )
    }
}

/// A file name safe to create on Windows: no folders, no reserved
/// characters or names, not empty, at most 150 characters.
pub fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).trim_start_matches('.').to_string();
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let cleaned = if cleaned.is_empty() {
        "download".to_string()
    } else if RESERVED.contains(&stem.as_str()) {
        format!("_{cleaned}")
    } else {
        cleaned
    };
    if cleaned.chars().count() <= 150 {
        return cleaned;
    }
    // Keep the extension when shortening.
    let (stem, ext) = split_ext(&cleaned);
    let keep = 150usize.saturating_sub(ext.chars().count());
    format!("{}{ext}", stem.chars().take(keep).collect::<String>())
}

/// "a.tar.gz" → ("a.tar", ".gz"); "README" → ("README", "").
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

/// `dir/name`, or `dir/name (2).ext`, `(3)`… when `exists` says it is taken.
pub fn unique_path(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let name = safe_file_name(name);
    let first = dir.join(&name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = split_ext(&name);
    (2..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !exists(p))
        .unwrap_or(first)
}

/// The file name a URL suggests when the page gives none.
pub fn name_from_url(url: &str) -> String {
    let path = url::Url::parse(url).ok().map(|u| u.path().to_string()).unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or("");
    let decoded = percent_decode(last);
    if decoded.trim().is_empty() { "download".into() } else { decoded }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(safe_file_name("report.pdf"), "report.pdf");
        assert_eq!(safe_file_name("..\\..\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(safe_file_name("a/b/c.zip"), "c.zip");
        assert_eq!(safe_file_name("what?<now>.txt"), "what__now_.txt");
        assert_eq!(safe_file_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_file_name("  "), "download");
        assert_eq!(safe_file_name("name. . "), "name");
        assert_eq!(safe_file_name(".hidden"), "hidden");
        let long = format!("{}.zip", "x".repeat(400));
        let short = safe_file_name(&long);
        assert_eq!(short.chars().count(), 150);
        assert!(short.ends_with(".zip"));
    }

    #[test]
    fn taken_names_get_a_number() {
        let dir = Path::new("D:/dl");
        let taken = [dir.join("a.zip"), dir.join("a (2).zip"), dir.join("README")];
        let exists = |p: &Path| taken.iter().any(|t| t == p);
        assert_eq!(unique_path(dir, "b.zip", exists), dir.join("b.zip"));
        assert_eq!(unique_path(dir, "a.zip", exists), dir.join("a (3).zip"));
        assert_eq!(unique_path(dir, "README", exists), dir.join("README (2)"));
    }

    #[test]
    fn questions_and_progress() {
        let mut info = DownloadInfo {
            id: 1,
            tab: 1,
            file_name: "file.zip".into(),
            host: "example.com".into(),
            total: Some(12_000_000),
            state: DownloadState::Asking,
        };
        assert_eq!(info.question(), "Save file.zip (12 MB) from example.com?");
        assert_eq!(info.progress(), None);
        info.state = DownloadState::Saving { received: 3_000_000 };
        assert_eq!(info.progress(), Some(0.25));
        assert!(!info.is_finished());
        info.state = DownloadState::Cancelled;
        assert!(info.is_finished());
        info.total = None;
        assert_eq!(info.question(), "Save file.zip from example.com?");
        assert_eq!(name_from_url("https://a.test/files/My%20Report.pdf?x=1"), "My Report.pdf");
        assert_eq!(name_from_url("https://a.test/"), "download");
    }
}
