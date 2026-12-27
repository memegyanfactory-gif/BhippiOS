//! WAV, FLAC, MP3 and OGG, read by `symphonia`.

use std::path::Path;

use symphonia::core::codecs::{CodecParameters, audio::AudioDecoder};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;

use super::{Packet, Packets};

struct Reader {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    channels: usize,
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
    let codec = symphonia::default::get_codecs()
        .make_audio_decoder(sound, &Default::default())
        .map_err(|e| e.to_string())?;
    let track = track.id;
    Ok(Box::new(Reader { format, codec, track, rate, channels: 0 }))
}

impl Packets for Reader {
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
            return Some(Packet { at: None, rate: self.rate, channels: self.channels });
        }
    }
}
