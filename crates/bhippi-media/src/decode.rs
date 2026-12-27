//! Reads sounds bit by bit, however long they are, in little memory. One
//! reader for the game's sounds and for the sound tools. Films and other
//! kinds of files give their sound through ffmpeg, when it is installed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use symphonia::core::codecs::{CodecParameters, audio::AudioDecoder};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::Timestamp;

use crate::Problem;
use crate::clip::{ONLY_VIDEO, Stopped, ffmpeg, run};

/// Whether the file is of a kind that can be shown and heard.
pub fn is_sound(path: &str) -> bool {
    let low = path.to_lowercase();
    [".wav", ".ogg", ".oga", ".mp3", ".flac"].iter().any(|e| low.ends_with(e))
}

/// Reads a sound bit by bit.
pub struct Decoder {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    channels: usize,
    pub rate: u32,
    /// As the file says; it may hold less.
    pub said: Option<u64>,
    samples: Vec<f32>,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !is_sound(&name) {
            return Err(format!("{name} cannot be played. Use WAV, OGG, MP3 or FLAC."));
        }
        let file = std::fs::File::open(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{name} is no longer there."),
            _ => format!("{name} cannot be opened: {e}."),
        })?;
        let damaged = |_| format!("{name} is damaged or not really a sound.");
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&Hint::default(), source, Default::default(), Default::default())
            .map_err(|e| damaged(e.to_string()))?;
        let track = format.default_track(TrackType::Audio).ok_or_else(|| damaged(String::new()))?;
        let Some(CodecParameters::Audio(sound)) = track.codec_params.as_ref() else {
            return Err(damaged(String::new()));
        };
        let rate = sound.sample_rate.filter(|r| *r > 0).ok_or_else(|| damaged(String::new()))?;
        let codec = symphonia::default::get_codecs()
            .make_audio_decoder(sound, &Default::default())
            .map_err(|e| damaged(e.to_string()))?;
        let (track, said) = (track.id, track.num_frames.filter(|n| *n > 0));
        Ok(Self { format, codec, track, channels: 0, rate, said, samples: Vec::new() })
    }

    /// The next samples, one channel after another, and how many channels
    /// there are. `None` at the end, also where a damaged file breaks off.
    #[expect(clippy::should_implement_trait, reason = "it lends its samples, an iterator cannot")]
    pub fn next(&mut self) -> Option<(&[f32], usize)> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) if p.track_id == self.track => p,
                Ok(Some(_)) => continue,
                _ => return None,
            };
            match self.codec.decode(&packet) {
                Ok(b) if b.frames() > 0 => {
                    self.channels = b.num_planes();
                    b.copy_to_vec_interleaved(&mut self.samples);
                }
                Ok(_) => continue,
                // One bad part is silence of the same length, so what follows
                // stays in time. Before the first good one nothing is known.
                Err(symphonia::core::errors::Error::DecodeError(_)) if self.channels > 0 => {
                    let frames = (packet.dur.get() as usize).min(1 << 16);
                    if frames == 0 {
                        continue;
                    }
                    self.samples.clear();
                    self.samples.resize(frames * self.channels, 0.);
                }
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(_) => return None,
            }
            return Some((&self.samples, self.channels.max(1)));
        }
    }

    /// Goes to a frame or a little before it; says where it is now.
    pub fn seek(&mut self, frame: u64) -> Option<u64> {
        let ts = Timestamp::new(i64::try_from(frame).ok()?);
        let to = SeekTo::Timestamp { ts, track_id: self.track };
        let at = self.format.seek(SeekMode::Accurate, to).ok()?;
        self.codec.reset();
        Some(at.actual_ts.get().max(0) as u64)
    }

    /// How many frames there are when the file does not say: counted without
    /// decoding. The decoder is at the end afterwards.
    pub fn count(&mut self) -> u64 {
        let mut frames = 0;
        while let Ok(Some(p)) = self.format.next_packet() {
            if p.track_id == self.track {
                frames += p.dur.get();
            }
        }
        frames
    }
}

/// A sound being read, and the folder that holds it when it came from a film.
pub struct Sound {
    pub reader: Decoder,
    /// The reader begins this many seconds into the file.
    pub begins: f64,
    path: PathBuf,
    _folder: Option<tempfile::TempDir>,
}

impl Sound {
    /// Every frame of samples from a moment to a moment of the file, one
    /// value for each channel.
    pub fn each(&mut self, from: f64, to: Option<f64>, mut f: impl FnMut(&[f32])) {
        let rate = f64::from(self.reader.rate);
        let place = |t: f64| ((t - self.begins).max(0.0) * rate).round() as u64;
        let (first, last) = (place(from), to.map(place));
        let mut at = 0u64;
        // Far ahead: go there rather than read all of it.
        if first as f64 > rate * 5.0 {
            at = self.reader.seek(first).unwrap_or(0);
        }
        while let Some((samples, n)) = self.reader.next() {
            for frame in samples.chunks_exact(n) {
                if last.is_some_and(|l| at >= l) {
                    return;
                }
                if at >= first {
                    f(frame);
                }
                at += 1;
            }
        }
    }

    /// Ready to be read from its beginning once more.
    pub fn again(&mut self) -> Result<(), Problem> {
        self.reader = Decoder::open(&self.path).map_err(bad)?;
        Ok(())
    }
}

fn bad(message: String) -> Problem {
    Problem::new("bad_sound", message, "Use a WAV, OGG, MP3 or FLAC file, or a film with sound.")
}

/// Opens a sound, or the sound of a film from a moment on.
pub fn open(path: &Path, from: f64, to: Option<f64>) -> Result<Sound, Problem> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let own = if is_sound(&name) { Decoder::open(path).map_err(Some) } else { Err(None) };
    let why = match own {
        Ok(reader) => return Ok(Sound { reader, begins: 0.0, path: path.into(), _folder: None }),
        Err(why) => why,
    };
    let folder =
        tempfile::tempdir().map_err(|e| Problem::new("write_failed", e.to_string(), ""))?;
    let mut cmd = ffmpeg();
    cmd.current_dir(folder.path()).args(ONLY_VIDEO);
    if from > 0.0 {
        cmd.args(["-ss", &from.to_string()]);
    }
    if let Some(to) = to {
        cmd.args(["-t", &(to - from).max(0.0).to_string()]);
    }
    cmd.arg("-i").arg(path);
    cmd.args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "2", "-c:a", "pcm_f32le", "sound.wav"]);
    run(&mut cmd, Duration::from_secs(40)).map_err(|s| match (s, why) {
        (Stopped::TooLong, _) => s.problem(&name),
        (_, Some(why)) => bad(why),
        (Stopped::Missing, None) => s.problem(&name),
        (Stopped::Failed, None) => bad(format!("{name} has no sound that can be read.")),
    })?;
    let path = folder.path().join("sound.wav");
    let reader = Decoder::open(&path).map_err(bad)?;
    Ok(Sound { reader, begins: from, path, _folder: Some(folder) })
}
