//! The local Whisper model (ggml base.en): where it lives, the download the
//! user starts from Settings › Voice, and its state. The download is checked
//! against a SHA-256 before it replaces anything; a partial or wrong file is
//! never left at the model's path.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const MODEL_FILE: &str = "ggml-base.en.bin";
pub const MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";
/// From the file's Git LFS details on huggingface.co/ggerganov/whisper.cpp.
pub const MODEL_SHA256: &str = "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002";
pub const MODEL_SIZE_LABEL: &str = "about 148 MB";
pub const MODEL_SOURCE: &str = "huggingface.co/ggerganov/whisper.cpp";
/// Anything bigger is not the model.
const MAX_BYTES: u64 = 400 * 1024 * 1024;
/// Progress is reported at most this often (in bytes).
const PROGRESS_STEP: u64 = 1024 * 1024;

/// `<data>/models/ggml-base.en.bin`.
pub fn model_path(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join(MODEL_FILE)
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    Missing,
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    /// Checking the SHA-256.
    Verifying,
    Installed,
    /// The last download failed; the button offers it again.
    Failed(String),
}

/// What a running download reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadEvent {
    Started { total: Option<u64> },
    Progress { received: u64 },
    Verifying,
    Installed,
    Failed(String),
    Cancelled,
}

impl ModelState {
    /// Installed if the file is there.
    pub fn detect(path: &Path) -> Self {
        if path.is_file() { Self::Installed } else { Self::Missing }
    }

    /// A download is running (or checking).
    pub fn busy(&self) -> bool {
        matches!(self, Self::Downloading { .. } | Self::Verifying)
    }

    /// The download button is offered.
    pub fn can_start(&self) -> bool {
        matches!(self, Self::Missing | Self::Failed(_))
    }

    /// Moves to downloading when a download may start; false otherwise.
    pub fn begin(&mut self) -> bool {
        if !self.can_start() {
            return false;
        }
        *self = Self::Downloading { received: 0, total: None };
        true
    }

    /// Applies an event from the running download. Events that arrive when
    /// no download is running (a late one after Cancel) change nothing.
    pub fn apply(&mut self, event: DownloadEvent) {
        if !self.busy() {
            return;
        }
        *self = match (std::mem::replace(self, Self::Missing), event) {
            (Self::Downloading { .. }, DownloadEvent::Started { total }) => {
                Self::Downloading { received: 0, total }
            }
            (Self::Downloading { total, .. }, DownloadEvent::Progress { received }) => {
                Self::Downloading { received, total }
            }
            (Self::Downloading { .. }, DownloadEvent::Verifying) => Self::Verifying,
            (_, DownloadEvent::Installed) => Self::Installed,
            (_, DownloadEvent::Failed(why)) => Self::Failed(why),
            (_, DownloadEvent::Cancelled) => Self::Missing,
            // Out of order (progress while verifying): keep the state.
            (state, _) => state,
        };
    }

    /// 0–1 while downloading with a known size.
    pub fn fraction(&self) -> Option<f32> {
        match self {
            Self::Downloading { received, total: Some(total) } if *total > 0 => {
                Some((*received as f64 / *total as f64).clamp(0., 1.) as f32)
            }
            Self::Verifying => Some(1.),
            _ => None,
        }
    }

    /// One line for Settings › Voice.
    pub fn describe(&self) -> String {
        let mb = |b: u64| b as f64 / (1024. * 1024.);
        match self {
            Self::Missing => format!("Not downloaded ({MODEL_SIZE_LABEL})."),
            Self::Downloading { received, total: Some(total) } => format!(
                "Downloading… {:.0} of {:.0} MB ({:.0}%)",
                mb(*received),
                mb(*total),
                self.fraction().unwrap_or(0.) * 100.
            ),
            Self::Downloading { received, total: None } => {
                format!("Downloading… {:.0} MB", mb(*received))
            }
            Self::Verifying => "Checking the download…".into(),
            Self::Installed => "Installed.".into(),
            Self::Failed(why) => format!("Download failed: {why}"),
        }
    }
}

/// Reads the model from `reader` into `dest`'s `.part` file while hashing,
/// then moves it to `dest` only if its SHA-256 is `expected`. Reports every
/// step through `report`; returns when it is done, failed or cancelled.
pub fn save_verified(
    mut reader: impl Read,
    total: Option<u64>,
    dest: &Path,
    expected: &str,
    cancel: &AtomicBool,
    mut report: impl FnMut(DownloadEvent),
) {
    report(DownloadEvent::Started { total });
    let part = part_path(dest);
    let result = (|| -> Result<Option<String>, String> {
        if total.is_some_and(|t| t > MAX_BYTES) {
            return Err("the file is far bigger than the model".into());
        }
        if let Some(dir) = dest.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("could not create the folder: {e}"))?;
        }
        let mut file = std::fs::File::create(&part)
            .map_err(|e| format!("could not write {}: {e}", part.display()))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let (mut received, mut reported) = (0u64, 0u64);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("the connection dropped ({e})")),
            };
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("could not save: {e}"))?;
            received += n as u64;
            if received > MAX_BYTES {
                return Err("the file is far bigger than the model".into());
            }
            if received - reported >= PROGRESS_STEP {
                reported = received;
                report(DownloadEvent::Progress { received });
            }
        }
        file.flush().map_err(|e| format!("could not save: {e}"))?;
        drop(file);
        report(DownloadEvent::Progress { received });
        report(DownloadEvent::Verifying);
        Ok(Some(hex(&hasher.finalize())))
    })();
    let event = match result {
        Ok(None) => DownloadEvent::Cancelled,
        Ok(Some(actual)) if actual.eq_ignore_ascii_case(expected) => {
            let _ = std::fs::remove_file(dest);
            match std::fs::rename(&part, dest) {
                Ok(()) => DownloadEvent::Installed,
                Err(e) => DownloadEvent::Failed(format!("could not save: {e}")),
            }
        }
        Ok(Some(_)) => DownloadEvent::Failed(
            "the file did not match its checksum, so it was not used. Try again.".into(),
        ),
        Err(why) => DownloadEvent::Failed(why),
    };
    if event != DownloadEvent::Installed {
        let _ = std::fs::remove_file(&part);
    }
    report(event);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A download running on its own thread.
pub struct Download {
    pub events: async_channel::Receiver<DownloadEvent>,
    cancel: Arc<AtomicBool>,
}

impl Download {
    /// Fetches [`MODEL_URL`] into `dest` (only ever started by the user's click).
    pub fn start(dest: PathBuf) -> Self {
        let (tx, events) = async_channel::unbounded();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let spawned =
            std::thread::Builder::new().name("bhippi-model-download".into()).spawn(move || {
                let send = |event| {
                    let _ = tx.send_blocking(event);
                };
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_connect(Some(Duration::from_secs(15)))
                    .timeout_recv_body(Some(Duration::from_secs(60)))
                    .user_agent("BhippiOS/0.1")
                    .build()
                    .into();
                match agent.get(MODEL_URL).call() {
                    Ok(response) => {
                        let total = response
                            .headers()
                            .get("content-length")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.parse().ok());
                        let reader = response.into_body().into_reader();
                        save_verified(reader, total, &dest, MODEL_SHA256, &stop, send);
                    }
                    Err(ureq::Error::StatusCode(code)) => {
                        send(DownloadEvent::Failed(format!("{MODEL_SOURCE} answered {code}")))
                    }
                    Err(_) => {
                        send(DownloadEvent::Failed(format!("could not reach {MODEL_SOURCE}")))
                    }
                }
            });
        if spawned.is_err() {
            // The receiver sees the channel close; say why instead.
            let (tx, rx) = async_channel::unbounded();
            let _ = tx.send_blocking(DownloadEvent::Failed("could not start the download".into()));
            return Self { events: rx, cancel };
        }
        Self { events, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-model-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    fn run(bytes: &[u8], expected: &str, dest: &Path, cancel: bool) -> Vec<DownloadEvent> {
        let mut events = Vec::new();
        let flag = AtomicBool::new(cancel);
        save_verified(bytes, Some(bytes.len() as u64), dest, expected, &flag, |e| events.push(e));
        events
    }

    #[test]
    fn a_matching_download_is_installed() {
        let dir = temp_dir("ok");
        let dest = model_path(&dir);
        let data = vec![7u8; 3 * PROGRESS_STEP as usize + 10];
        let events = run(&data, &sha(&data), &dest, false);
        assert_eq!(
            events.first(),
            Some(&DownloadEvent::Started { total: Some(data.len() as u64) })
        );
        assert_eq!(events.last(), Some(&DownloadEvent::Installed));
        assert!(events.contains(&DownloadEvent::Verifying));
        let progress =
            events.iter().filter(|e| matches!(e, DownloadEvent::Progress { .. })).count();
        assert!((3..=5).contains(&progress), "{progress} progress events");
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert!(!part_path(&dest).exists());

        // The state machine follows the same events to Installed.
        let mut state = ModelState::detect(&dir.join("nothing.bin"));
        assert_eq!(state, ModelState::Missing);
        assert!(state.begin());
        assert!(!state.begin(), "one download at a time");
        for event in events {
            state.apply(event);
        }
        assert_eq!(state, ModelState::Installed);
        assert_eq!(ModelState::detect(&dest), ModelState::Installed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_checksum_leaves_nothing_behind() {
        let dir = temp_dir("bad");
        let dest = model_path(&dir);
        let events = run(b"not the model", MODEL_SHA256, &dest, false);
        assert!(
            matches!(events.last(), Some(DownloadEvent::Failed(why)) if why.contains("checksum"))
        );
        assert!(!dest.exists() && !part_path(&dest).exists());

        let mut state = ModelState::Missing;
        state.begin();
        events.into_iter().for_each(|e| state.apply(e));
        assert!(matches!(state, ModelState::Failed(_)));
        assert!(state.can_start(), "a failed download can be tried again");
        assert!(state.describe().starts_with("Download failed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_checksum_keeps_an_installed_model() {
        let dir = temp_dir("keep");
        let dest = model_path(&dir);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"good model").unwrap();
        run(b"bad", MODEL_SHA256, &dest, false);
        assert_eq!(std::fs::read(&dest).unwrap(), b"good model");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_goes_back_to_missing() {
        let dir = temp_dir("cancel");
        let dest = model_path(&dir);
        let events = run(b"data", "", &dest, true);
        assert_eq!(events.last(), Some(&DownloadEvent::Cancelled));
        assert!(!dest.exists() && !part_path(&dest).exists());
        let mut state = ModelState::Missing;
        state.begin();
        events.into_iter().for_each(|e| state.apply(e));
        assert_eq!(state, ModelState::Missing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_transitions_and_labels() {
        let mut state = ModelState::Installed;
        assert!(!state.begin(), "nothing to download");
        state.apply(DownloadEvent::Failed("late".into()));
        assert_eq!(state, ModelState::Installed, "late events are ignored");

        let mut state = ModelState::Missing;
        assert!(state.describe().contains("148 MB"));
        state.begin();
        assert_eq!(state.fraction(), None);
        state.apply(DownloadEvent::Started { total: Some(200 * 1024 * 1024) });
        state.apply(DownloadEvent::Progress { received: 50 * 1024 * 1024 });
        assert_eq!(state.fraction(), Some(0.25));
        assert_eq!(state.describe(), "Downloading… 50 of 200 MB (25%)");
        state.apply(DownloadEvent::Verifying);
        assert_eq!(state, ModelState::Verifying);
        state.apply(DownloadEvent::Progress { received: 1 });
        assert_eq!(state, ModelState::Verifying, "progress after the end is ignored");
        state.apply(DownloadEvent::Installed);
        assert_eq!(state, ModelState::Installed);

        let mut unknown = ModelState::Missing;
        unknown.begin();
        unknown.apply(DownloadEvent::Started { total: None });
        unknown.apply(DownloadEvent::Progress { received: 3 * 1024 * 1024 });
        assert_eq!(unknown.describe(), "Downloading… 3 MB");
    }

    #[test]
    fn a_huge_file_is_refused_before_writing() {
        let dir = temp_dir("huge");
        let dest = model_path(&dir);
        let mut events = Vec::new();
        let flag = AtomicBool::new(false);
        save_verified(&b""[..], Some(MAX_BYTES + 1), &dest, MODEL_SHA256, &flag, |e| {
            events.push(e)
        });
        assert!(matches!(events.last(), Some(DownloadEvent::Failed(_))));
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_model_lives_in_the_data_folder() {
        let path = model_path(Path::new("D:/data"));
        assert!(path.ends_with("models/ggml-base.en.bin"));
        assert_eq!(part_path(&path).file_name().unwrap(), "ggml-base.en.bin.part");
    }
}
