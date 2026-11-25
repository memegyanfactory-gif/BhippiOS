//! Local speech recognition with whisper.cpp (the `local-whisper` feature)
//! and the base.en model from [`crate::model`]. Runs on the CPU; each VAD
//! segment is transcribed on its own (no context carried between them).

use std::path::Path;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::stt::SpeechToText;
use crate::{SAMPLE_RATE, VoiceError};

/// whisper.cpp refuses input shorter than a second; short segments are
/// padded with silence to this length.
const MIN_SAMPLES: usize = SAMPLE_RATE as usize * 11 / 10;
/// CPU threads per transcription (kept low: this PC's power supply).
const MAX_THREADS: usize = 4;

pub struct LocalWhisper {
    context: WhisperContext,
    threads: i32,
}

impl LocalWhisper {
    pub fn load(model: &Path) -> Result<Self, VoiceError> {
        // whisper.cpp prints to stderr otherwise.
        whisper_rs::install_logging_hooks();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(false);
        let context = WhisperContext::new_with_params(model, params).map_err(|err| {
            VoiceError::Unavailable(format!(
                "The local Whisper model could not be loaded ({err}). Download it again in \
                 Settings › Voice."
            ))
        })?;
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(MAX_THREADS);
        Ok(Self { context, threads: threads as i32 })
    }
}

impl SpeechToText for LocalWhisper {
    fn name(&self) -> &'static str {
        "Whisper"
    }

    fn transcribe(&mut self, audio: &[f32], phrases: &[String]) -> Result<String, VoiceError> {
        let mut state = self
            .context
            .create_state()
            .map_err(|err| VoiceError::Recognition(format!("Whisper: {err}")))?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("en"));
        params.set_n_threads(self.threads);
        params.set_no_context(true);
        params.set_no_timestamps(true);
        params.set_suppress_blank(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // The phrases the caller listens for steer spelling ("Chamunda").
        let prompt = phrases.join(", ").replace('\0', "");
        if !prompt.is_empty() {
            params.set_initial_prompt(&prompt);
        }
        let mut padded;
        let audio = if audio.len() < MIN_SAMPLES {
            padded = audio.to_vec();
            padded.resize(MIN_SAMPLES, 0.);
            &padded[..]
        } else {
            audio
        };
        state
            .full(params, audio)
            .map_err(|err| VoiceError::Recognition(format!("Whisper: {err}")))?;
        let text: String = state
            .as_iter()
            .filter_map(|segment| segment.to_str_lossy().ok().map(|t| t.into_owned()))
            .collect();
        Ok(clean(&text))
    }
}

/// Drops the non-speech markers Whisper writes for noise or silence
/// ("[BLANK_AUDIO]", "(wind blowing)", "*music*") and tidies spaces.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '[' | '(' | '*' if depth == 0 || ch != '*' => depth += 1,
            '*' => depth = depth.saturating_sub(1),
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::{LocalWhisper, clean};

    #[test]
    fn a_broken_model_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("bhippi-whisper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ggml-base.en.bin");
        std::fs::write(&path, b"not a ggml model").unwrap();
        let err = LocalWhisper::load(&path).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains("could not be loaded"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markers_are_dropped() {
        assert_eq!(clean(" [BLANK_AUDIO]"), "");
        assert_eq!(clean(" Open the browser. (keyboard clicking)"), "Open the browser.");
        assert_eq!(clean(" *music*  Chamunda"), "Chamunda");
        assert_eq!(clean(" start typing"), "start typing");
    }
}
