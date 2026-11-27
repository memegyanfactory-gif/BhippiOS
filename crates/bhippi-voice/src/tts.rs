//! Spoken replies: Deepgram's Aura voices when a key is saved (falling back
//! to Windows when Deepgram fails), or Windows speech synthesis
//! (`Windows.Media.SpeechSynthesis`, the local voices in Settings › Time &
//! language › Speech). Either is played with
//! `PlaySound` on the Windows default output, or through `cpal` on the
//! speaker chosen in Settings › Voice. A small thread does the work so the
//! voice loop never waits; a new reply or [`Speaker::stop`] cuts the current
//! one off.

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

/// Who reads a reply.
#[derive(Clone, PartialEq, Eq)]
pub enum Voice {
    Windows,
    /// Deepgram Aura with the user's key and a voice id ("thalia").
    Deepgram {
        key: String,
        voice: String,
    },
}

impl std::fmt::Debug for Voice {
    // Never shows the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows => f.write_str("Windows"),
            Self::Deepgram { voice, .. } => write!(f, "Deepgram({voice})"),
        }
    }
}

enum Command {
    /// The text, the output device by name (`None`: the Windows default)
    /// and the voice.
    Speak(String, Option<String>, Voice),
    Stop,
}

/// What is playing, kept alive until it ends or is replaced.
enum Playing {
    /// A WAV in memory that `PlaySound` reads.
    Sound(#[allow(dead_code)] Vec<u8>),
    /// An output stream on a chosen device.
    Stream(#[allow(dead_code)] cpal::Stream),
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
            let mut playing: Option<Playing> = None;
            // Deepgram failed and the user was told (once, until it works again).
            let mut deepgram_down = false;
            // The chosen speaker that went missing (said once).
            let mut missing_speaker: Option<String> = None;
            let mut next: Option<Command> = None;
            while let Some(command) = next.take().or_else(|| rx.recv().ok()) {
                stop_sound();
                playing = None;
                let Command::Speak(text, device, voice) = command else { continue };
                let wav = match voice {
                    Voice::Deepgram { key, voice } => {
                        match crate::deepgram::speak(&key, &voice, &text) {
                            Ok(wav) => {
                                deepgram_down = false;
                                Ok(wav)
                            }
                            Err(err) => {
                                if !deepgram_down {
                                    deepgram_down = true;
                                    on_error(format!("{err}. Using the Windows voice for now."));
                                }
                                synthesize(&text)
                            }
                        }
                    }
                    Voice::Windows => synthesize(&text),
                };
                // A stop or a newer reply that came while the voice was made wins.
                if let Some(later) = rx.try_iter().last() {
                    next = Some(later);
                    continue;
                }
                let wav = match wav {
                    Ok(wav) => wav,
                    Err(err) => {
                        on_error(err.to_string());
                        continue;
                    }
                };
                if let Some(name) = device {
                    match play_on(&wav, &name) {
                        Ok(stream) => {
                            missing_speaker = None;
                            playing = Some(Playing::Stream(stream));
                            continue;
                        }
                        Err(_) if missing_speaker.as_deref() != Some(name.as_str()) => {
                            let default = default_output_name()
                                .unwrap_or_else(|| "the default speaker".into());
                            on_error(format!("Switched to {default}"));
                            missing_speaker = Some(name);
                        }
                        Err(_) => {}
                    }
                }
                // The Windows default output, whatever it is right now.
                play(&wav);
                playing = Some(Playing::Sound(wav));
            }
            stop_sound();
            drop(playing);
        });
        Self { tx }
    }

    /// Reads `text` aloud on the output device called `device` (the
    /// Windows default when `None` or when that device is gone).
    pub fn speak(&self, text: &str, device: Option<String>, voice: Voice) {
        let _ = self.tx.send(Command::Speak(text.to_string(), device, voice));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
}

/// The default output device's name.
fn default_output_name() -> Option<String> {
    use cpal::traits::HostTrait;
    cpal::default_host().default_output_device().map(|d| crate::capture::device_name(&d))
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

/// Plays a synthesised WAV on the output device called `name`, through
/// cpal (shared mode), converted to the device's rate and channels. The
/// sound plays while the returned stream is kept.
fn play_on(wav: &[u8], name: &str) -> Result<cpal::Stream, VoiceError> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let fail = |e: String| VoiceError::Synthesis(e);
    let decoded = crate::wav::decode(wav)
        .ok_or_else(|| fail("the voice gave an unreadable sound.".into()))?;
    let host = cpal::default_host();
    let devices: Vec<cpal::Device> =
        host.output_devices().map_err(|e| fail(e.to_string()))?.collect();
    let names: Vec<String> = devices.iter().map(crate::capture::device_name).collect();
    let ix = crate::capture::pick_device(&names, Some(name))
        .ok_or_else(|| fail(format!("The speaker \"{name}\" was not found.")))?;
    let device = &devices[ix];
    let config = device.default_output_config().map_err(|e| fail(e.to_string()))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let mut source = Playback::new(&decoded, config.sample_rate, config.channels);
    let on_error = |err: cpal::Error| eprintln!("speaker: {err}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| source.fill(out, |s| s),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            config,
            move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                source.fill(out, |s| (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16)
            },
            on_error,
            None,
        ),
        other => {
            return Err(fail(format!("the speaker's sample format {other} is not supported.")));
        }
    }
    .map_err(|e| fail(e.to_string()))?;
    stream.play().map_err(|e| fail(e.to_string()))?;
    Ok(stream)
}

/// A decoded sound turned into a device's rate and channel count as it is
/// read (linear interpolation; mono copied to every channel, other layouts
/// mixed down first), then silence.
pub(crate) struct Playback {
    mono: Vec<f32>,
    /// Source samples per device frame.
    step: f64,
    pos: f64,
    channels: usize,
}

impl Playback {
    pub(crate) fn new(decoded: &crate::wav::Decoded, rate: u32, channels: u16) -> Self {
        let source_channels = usize::from(decoded.channels.max(1));
        let mono = decoded
            .samples
            .chunks(source_channels)
            .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
            .collect();
        Self {
            mono,
            step: f64::from(decoded.rate.max(1)) / f64::from(rate.max(1)),
            pos: 0.,
            channels: usize::from(channels.max(1)),
        }
    }

    /// The next device frame's sample, or `None` once the sound has ended.
    fn next_sample(&mut self) -> Option<f32> {
        let i = self.pos as usize;
        let a = *self.mono.get(i)?;
        let b = self.mono.get(i + 1).copied().unwrap_or(a);
        let t = (self.pos - i as f64) as f32;
        self.pos += self.step;
        Some(a + (b - a) * t)
    }

    /// Fills an interleaved output buffer.
    pub(crate) fn fill<T: Copy>(&mut self, out: &mut [T], convert: impl Fn(f32) -> T) {
        for frame in out.chunks_mut(self.channels) {
            let sample = convert(self.next_sample().unwrap_or(0.));
            frame.iter_mut().for_each(|s| *s = sample);
        }
    }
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
    fn playback_follows_the_device_rate_and_channels() {
        let decoded =
            crate::wav::Decoded { samples: vec![0., 1., 0., -1.], rate: 24_000, channels: 1 };
        // 48 kHz stereo: every source sample becomes two frames, each on both channels.
        let mut playback = Playback::new(&decoded, 48_000, 2);
        let mut out = vec![9f32; 20];
        playback.fill(&mut out, |s| s);
        assert_eq!(&out[..4], [0., 0., 0.5, 0.5]);
        assert_eq!(&out[4..8], [1., 1., 0.5, 0.5]);
        // After the sound: silence.
        assert!(out[16..].iter().all(|s| *s == 0.));
        let stereo = crate::wav::Decoded { samples: vec![1., 0.], rate: 8_000, channels: 2 };
        let mut down = Playback::new(&stereo, 8_000, 1);
        let mut one = [0i16; 2];
        down.fill(&mut one, |s| (s * 100.) as i16);
        assert_eq!(one, [50, 0]);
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
