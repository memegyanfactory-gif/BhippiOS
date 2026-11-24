//! Spoken replies: Windows speech synthesis (`Windows.Media.SpeechSynthesis`,
//! the local voices in Settings › Time & language › Speech) played with
//! `PlaySound`. A small thread does the work so the voice loop never waits;
//! a new reply or [`Speaker::stop`] cuts the current one off.

use std::sync::mpsc;

use crate::VoiceError;

/// Text worth reading aloud: markdown marks, code blocks and links are
/// dropped, and long replies are cut after about `limit` characters at a
/// sentence end.
pub fn speakable(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() || trimmed.starts_with('|') {
            continue;
        }
        let line = trimmed.trim_start_matches(['#', '>', '-', '*', ' ']).trim();
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&strip_inline(line));
    }
    if out.chars().count() <= limit {
        return out;
    }
    let cut: String = out.chars().take(limit).collect();
    match cut.rfind(['.', '!', '?']) {
        Some(end) if end > limit / 3 => cut[..=end].to_string(),
        _ => format!("{}…", cut.trim_end()),
    }
}

/// Removes `**`, `_`, backticks, and `[text](url)` → `text`.
fn strip_inline(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' | '_' => {}
            '[' => {
                let mut label = String::new();
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    label.push(c);
                }
                if chars.peek() == Some(&'(') {
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                out.push_str(&label);
            }
            _ => out.push(c),
        }
    }
    out
}

enum Command {
    Speak(String),
    Stop,
}

/// Reads text aloud on its own thread.
pub struct Speaker {
    tx: mpsc::Sender<Command>,
}

impl Speaker {
    /// `on_error` hears about failures (no voices installed, …).
    pub fn new(on_error: impl Fn(String) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("bhippi-speaker".into()).spawn(move || {
            #[cfg(windows)]
            crate::windows_stt::init_com();
            // The sound being played; PlaySound reads it until it ends or is stopped.
            let mut playing: Option<Vec<u8>> = None;
            while let Ok(command) = rx.recv() {
                stop_sound();
                playing = None;
                if let Command::Speak(text) = command {
                    match synthesize(&text) {
                        Ok(wav) => {
                            play(&wav);
                            playing = Some(wav);
                        }
                        Err(err) => on_error(err.to_string()),
                    }
                }
            }
            stop_sound();
            drop(playing);
        });
        Self { tx }
    }

    pub fn speak(&self, text: &str) {
        let _ = self.tx.send(Command::Speak(text.to_string()));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
}

/// Synthesises `text` to a WAV file in memory.
#[cfg(windows)]
pub fn synthesize(text: &str) -> Result<Vec<u8>, VoiceError> {
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    use windows::core::HSTRING;

    let fail = |e: windows::core::Error| VoiceError::Synthesis(e.message().to_string());
    let synth = SpeechSynthesizer::new().map_err(fail)?;
    let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text)).map_err(fail)?;
    let stream = stream.join().map_err(fail)?;
    let size = stream.Size().map_err(fail)? as u32;
    let reader =
        DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(fail)?).map_err(fail)?;
    reader.LoadAsync(size).map_err(fail)?.join().map_err(fail)?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).map_err(fail)?;
    Ok(bytes)
}

#[cfg(not(windows))]
pub fn synthesize(_: &str) -> Result<Vec<u8>, VoiceError> {
    Err(VoiceError::Unavailable("Speech synthesis needs Windows.".into()))
}

#[cfg(windows)]
fn play(wav: &[u8]) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;
    // SAFETY: SND_MEMORY reads the WAV from this buffer, which the caller
    // keeps alive until the sound is stopped or replaced.
    unsafe {
        let _ =
            PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(windows)]
fn stop_sound() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_FLAGS};
    use windows::core::PCWSTR;
    // SAFETY: a null sound stops whatever this process is playing.
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
}

#[cfg(not(windows))]
fn play(_: &[u8]) {}

#[cfg(not(windows))]
fn stop_sound() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_read_as_plain_words() {
        let reply = "## Done\n\nI created **Atlas** and started a [Codex chat](bhippi://chat/1).\n\n```rust\nfn main() {}\n```\n- `cargo build` passes";
        assert_eq!(
            speakable(reply, 500),
            "Done I created Atlas and started a Codex chat. cargo build passes"
        );
    }

    #[test]
    fn long_replies_stop_at_a_sentence() {
        let reply = "First sentence here. Second sentence is longer than the first one. Third.";
        assert_eq!(speakable(reply, 40), "First sentence here.");
        assert_eq!(speakable("no sentence end at all in this text", 10), "no sentenc…");
    }

    /// Needs Windows voices; no sound is played.
    #[cfg(windows)]
    #[test]
    #[ignore = "uses the installed Windows voices"]
    fn synthesis_makes_a_wav() {
        crate::windows_stt::init_com();
        let wav = synthesize("Hello from Bhippi.").unwrap();
        let decoded = crate::wav::decode(&wav).expect("16-bit PCM WAV");
        assert!(decoded.samples.len() > decoded.rate as usize / 2);
    }
}
