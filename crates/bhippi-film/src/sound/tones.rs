//! WAV, FLAC, MP3 and OGG, read by `symphonia`.

use std::path::Path;

use symphonia::core::codecs::{CodecParameters, audio::AudioDecoder};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::Timestamp;

use super::{About, Packet, Packets};
use crate::reader::{By, SoundFacts, codec};
use crate::ticks;

struct Reader {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    channels: usize,
    /// Where the first sample is, as the file counts.
    begin: i64,
    /// Where the next packet lies after a jump.
    at: Option<i64>,
    name: &'static str,
    /// In samples.
    long: Option<u64>,
    said: usize,
}

pub fn open(path: &Path) -> Result<Box<dyn Packets>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let format = symphonia::default::get_probe()
        .probe(&Hint::default(), source, Default::default(), Default::default())
        .map_err(|e| e.to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("no sound")?;
    let Some(CodecParameters::Audio(sound)) = track.codec_params.as_ref() else {
        return Err("no sound".into());
    };
    let rate = sound.sample_rate.filter(|r| *r > 0).ok_or("no rate")?;
    let codecs = symphonia::default::get_codecs();
    let name = codecs.get_audio_decoder(sound.codec).map_or("", |d| d.codec.info.short_name);
    let said = sound.channels.as_ref().map_or(2, |c| c.count());
    let codec = codecs.make_audio_decoder(sound, &Default::default()).map_err(|e| e.to_string())?;
    let (track, begin, long) = (track.id, track.start_ts.get(), track.num_frames);
    let (channels, at) = (0, None);
    Ok(Box::new(Reader { format, codec, track, rate, channels, begin, at, name, long, said }))
}

impl Packets for Reader {
    fn about(&self) -> About {
        let sound =
            SoundFacts { codec: codec(self.name), rate: self.rate, channels: self.said as u32 };
        let end = self.long.map(|n| ticks::of(n as i64, self.rate));
        About { sound, end, by: By::Bhippi }
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Option<Packet> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) if p.track_id == self.track => p,
                Ok(Some(_)) => continue,
                _ => return None,
            };
            match self.codec.decode(&packet) {
                Ok(b) if b.frames() > 0 => {
                    self.channels = b.num_planes();
                    b.copy_to_vec_interleaved(out);
                }
                Ok(_) => continue,
                // One bad part is silence of the same length, so what follows
                // stays in time.
                Err(Error::DecodeError(_)) if self.channels > 0 => {
                    let frames = (packet.dur.get() as usize).min(1 << 16);
                    out.clear();
                    out.resize(frames * self.channels, 0.0);
                }
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return None,
            }
            // These files have no holes: one after the other.
            return Some(Packet { at: self.at.take(), rate: self.rate, channels: self.channels });
        }
    }

    fn go(&mut self, at: i64) -> Option<()> {
        let ts = Timestamp::new(ticks::to(at.max(0), self.rate) + self.begin);
        let to = SeekTo::Timestamp { ts, track_id: self.track };
        let there = self.format.seek(SeekMode::Accurate, to).ok()?;
        self.codec.reset();
        self.at = Some(ticks::of(there.actual_ts.get() - self.begin, self.rate));
        Some(())
    }
}
