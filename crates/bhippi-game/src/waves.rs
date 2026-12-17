//! Sounds as pictures: how loud a file is along its length, read in one pass
//! without holding the file in memory, and drawn as bars. Also the decoder
//! that listening uses ([`crate::listen`]).

use std::path::Path;

use image::{Rgba, RgbaImage};
use symphonia::core::codecs::{CodecParameters, audio::AudioDecoder};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::Timestamp;

/// The colour of sounds in the Content panel.
pub const COLOUR: [u8; 3] = [129, 114, 202];
/// The most steps a wave has; it keeps at least half as many for anything
/// longer than that.
const STEPS: usize = 1024;

/// Whether the file is of a kind that can be shown and heard.
pub fn is_sound(path: &str) -> bool {
    let low = path.to_lowercase();
    [".wav", ".ogg", ".oga", ".mp3", ".flac"].iter().any(|e| low.ends_with(e))
}

/// Reads a sound bit by bit.
pub(crate) struct Decoder {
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

/// How loud a sound is along its length.
#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    pub rate: u32,
    pub channels: u32,
    pub frames: u64,
    /// For equal steps of time: the highest level and the average one, 0 to 1.
    pub levels: Vec<[f32; 2]>,
}

impl Wave {
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate.max(1))
    }

    /// The same in `n` steps: highest and average.
    pub fn bars(&self, n: usize) -> Vec<[f32; 2]> {
        let have = self.levels.len();
        (0..n)
            .map(|i| {
                let from = (i * have / n.max(1)).min(have.saturating_sub(1));
                let to = ((i + 1) * have).div_ceil(n.max(1)).clamp(from + 1, have.max(from + 1));
                let part = self.levels.get(from..to).unwrap_or_default();
                let top = part.iter().fold(0f32, |a, l| a.max(l[0]));
                let sum: f32 = part.iter().map(|l| l[1] * l[1]).sum();
                [top, (sum / part.len().max(1) as f32).sqrt()]
            })
            .collect()
    }

    /// [`Wave::bars`] as heights to draw, 0 to 1: a quiet sound is lifted so
    /// that its shape shows, yet stays lower than a loud one.
    pub fn heights(&self, n: usize) -> Vec<[f32; 2]> {
        let top = self.levels.iter().fold(0f32, |a, l| a.max(l[0]));
        let gain = if top > 1e-4 { top.min(1.).powf(0.35) / top } else { 0. };
        self.bars(n).into_iter().map(|b| b.map(|v| (v * gain).min(1.))).collect()
    }

    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut b = b"wave1\0\0\0".to_vec();
        b.extend(self.rate.to_le_bytes());
        b.extend(self.channels.to_le_bytes());
        b.extend(self.frames.to_le_bytes());
        self.levels.iter().flatten().for_each(|v| b.extend(v.to_le_bytes()));
        b
    }

    pub(crate) fn from_bytes(b: &[u8]) -> Option<Self> {
        let (head, rest) = b.split_at_checked(24)?;
        let (levels, left) = rest.as_chunks::<8>();
        let fits = head.starts_with(b"wave1\0\0\0")
            && left.is_empty()
            && (1..=STEPS).contains(&levels.len());
        let four = |b: &[u8]| b.try_into().map(u32::from_le_bytes).ok();
        let level = |b: &[u8]| Some(f32::from_bits(four(b)?)).filter(|v| v.is_finite());
        Some(Self {
            rate: four(&head[8..12]).filter(|_| fits)?,
            channels: four(&head[12..16])?,
            frames: u64::from_le_bytes(head[16..24].try_into().ok()?),
            levels: levels
                .iter()
                .map(|l| Some([level(&l[..4])?, level(&l[4..])?]))
                .collect::<Option<_>>()?,
        })
    }
}

/// Reads how loud a sound is, however long it is, in little memory. A file
/// that breaks off gives what there is of it.
pub fn read(path: &Path) -> Result<Wave, String> {
    let mut sound = Decoder::open(path)?;
    let (mut frames, mut channels) = (0u64, 0);
    // Steps of `each` frames; when there are too many, two become one.
    let (mut steps, mut each) = (Vec::<(f32, f64)>::with_capacity(STEPS), 1u64);
    let (mut top, mut sum, mut held) = (0f32, 0f64, 0u64);
    while let Some((samples, n)) = sound.next() {
        channels = channels.max(n);
        for frame in samples.chunks_exact(n) {
            let mut square = 0.;
            for s in frame.iter().copied().filter(|s| s.is_finite()) {
                top = top.max(s.abs());
                square += f64::from(s) * f64::from(s);
            }
            sum += square / n as f64;
            held += 1;
            if held == each {
                steps.push((top, sum));
                (top, sum, held) = (0., 0., 0);
                if steps.len() == STEPS {
                    for i in 0..STEPS / 2 {
                        let (a, b) = (steps[2 * i], steps[2 * i + 1]);
                        steps[i] = (a.0.max(b.0), a.1 + b.1);
                    }
                    steps.truncate(STEPS / 2);
                    each *= 2;
                }
            }
        }
        frames += (samples.len() / n) as u64;
    }
    let mut levels: Vec<[f32; 2]> =
        steps.iter().map(|(t, s)| [t.min(1.), ((s / each as f64).sqrt() as f32).min(1.)]).collect();
    if held > 0 {
        levels.push([top.min(1.), ((sum / held as f64).sqrt() as f32).min(1.)]);
    }
    if levels.is_empty() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("{name} has no sound in it."));
    }
    Ok(Wave { rate: sound.rate, channels: channels as u32, frames, levels })
}

/// The wave as bars on a transparent ground, in the colour of sounds: the
/// average strong, the highest level behind it lighter.
pub fn picture(wave: &Wave, size: u32) -> RgbaImage {
    let bars = (size / 5).clamp(8, 64) as usize;
    let step = size as f32 / (bars as f32 + 1.);
    let (half, middle) = (step * 0.3, size as f32 / 2.);
    let heights = wave.heights(bars);
    // How much of a pixel lies in an upright bar with round ends.
    let inside = |x: f32, y: f32, tall: f32| {
        let reach = (tall - half).max(0.);
        let past = ((y - middle).abs() - reach).max(0.);
        (half - x.hypot(past) + 0.5).clamp(0., 1.)
    };
    let mut p = RgbaImage::new(size, size);
    for (x, y, px) in p.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let i = (x / step - 0.5).floor();
        if i < 0. || i as usize >= bars {
            continue;
        }
        let [top, mean] = heights[i as usize];
        let off = x - (i + 1.) * step;
        let full = size as f32 * 0.4;
        let a = inside(off, y, (top * full).max(half)) * 0.5;
        let b = inside(off, y, (mean * full).max(half));
        let alpha = a.max(b);
        if alpha > 0. {
            let [r, g, b] = COLOUR;
            *px = Rgba([r, g, b, (alpha * 255.) as u8]);
        }
    }
    p
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A 16-bit WAV of what `f` gives for a time and a channel.
    pub(crate) fn wav(
        rate: u32,
        channels: u16,
        frames: u32,
        f: impl Fn(f64, u16) -> f64,
    ) -> Vec<u8> {
        let data: Vec<u8> = (0..frames)
            .flat_map(|i| (0..channels).map(move |c| (i, c)))
            .flat_map(|(i, c)| {
                ((f(f64::from(i) / f64::from(rate), c) * 32767.) as i16).to_le_bytes()
            })
            .collect();
        let mut w = b"RIFF".to_vec();
        w.extend((36 + data.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        w.extend(channels.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend((rate * u32::from(channels) * 2).to_le_bytes());
        w.extend((channels * 2).to_le_bytes());
        w.extend(b"\x10\0data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        w
    }

    pub(crate) fn tone(t: f64) -> f64 {
        (t * 440. * std::f64::consts::TAU).sin()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bhippi-waves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_wave_follows_the_sound() {
        let d = folder("shape");
        let read = |name: &str, bytes: Vec<u8>| {
            std::fs::write(d.join(name), bytes).unwrap();
            super::read(&d.join(name))
        };
        // Loud, then nothing, then half as loud; only the right channel.
        let loud = |t: f64| if t < 1. { 0.8 } else { 0.4 * f64::from(t >= 2.) };
        let w =
            read("a.wav", wav(8000, 2, 24000, |t, c| f64::from(c) * loud(t) * tone(t))).unwrap();
        assert_eq!((w.rate, w.channels, w.frames, w.seconds()), (8000, 2, 24000, 3.));
        assert!((STEPS / 2..=STEPS).contains(&w.levels.len()));
        let b = w.bars(3);
        assert!((b[0][0] - 0.8).abs() < 0.02 && b[1][0] < 0.5 && (b[2][0] - 0.4).abs() < 0.02);
        let b = w.bars(30);
        assert!(b[15] == [0., 0.] && (b[5][1] - 0.4).abs() < 0.02, "{b:?}");
        assert_eq!(Wave::from_bytes(&w.to_bytes()), Some(w));
        // Silent, one sample, eight channels.
        let w = read("b.wav", wav(8000, 1, 8000, |_, _| 0.)).unwrap();
        assert!(w.channels == 1 && w.heights(9).iter().all(|h| *h == [0., 0.]));
        assert!(picture(&w, 96).pixels().any(|p| p.0[3] > 200), "a line for silence");
        let w = read("c.wav", wav(44100, 1, 1, |_, _| 0.5)).unwrap();
        assert!(w.frames == 1 && w.bars(40).iter().all(|b| (b[0] - 0.5).abs() < 0.01));
        // Nothing in it, not a sound, broken off, not there.
        assert!(read("e.wav", wav(8000, 1, 0, |_, _| 0.)).is_err());
        assert!(read("f.ogg", b"OggS but not really".to_vec()).unwrap_err().contains("damaged"));
        let mut cut = wav(8000, 1, 8000, |t, _| tone(t));
        cut.truncate(4044);
        assert!(read("g.wav", cut).unwrap().frames <= 2000);
        assert!(super::read(&d.join("no.wav")).unwrap_err().contains("no longer there"));
        assert!(super::read(&d.join("no.m4a")).unwrap_err().contains("Use WAV"));
        for bad in [&b"wave1\0\0\0"[..], b"", &[b'x'; 40]] {
            assert_eq!(Wave::from_bytes(bad), None);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn every_kind_of_file_is_read_and_sought() {
        // One second of 440 Hz at half level, 22 050 Hz, made with ffmpeg.
        for (name, bytes) in SAMPLES {
            let d = folder(name);
            let file = d.join(format!("tone.{name}"));
            std::fs::write(&file, bytes).unwrap();
            let w = read(&file).unwrap();
            assert!((w.seconds() - 1.).abs() < 0.06, "{name}: {}", w.seconds());
            assert!((w.bars(10)[5][0] - 0.5).abs() < 0.06, "{name}: {:?}", w.bars(10));
            let mut s = Decoder::open(&file).unwrap();
            let said = s.said.unwrap_or_else(|| Decoder::open(&file).unwrap().count());
            assert!(said.abs_diff(w.frames) < 2400, "{name}: {said} and {}", w.frames);
            let at = s.seek(11025).unwrap();
            assert!(at <= 11025, "{name}: {at}");
            assert!(s.next().is_some());
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    pub(crate) const SAMPLES: [(&str, &[u8]); 3] = [
        ("mp3", include_bytes!("samples/tone.mp3")),
        ("ogg", include_bytes!("samples/tone.ogg")),
        ("flac", include_bytes!("samples/tone.flac")),
    ];
}
