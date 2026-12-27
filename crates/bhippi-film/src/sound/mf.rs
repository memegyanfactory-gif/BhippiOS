//! The sound of films, through Windows.

use std::path::Path;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, Result};

use super::{About, Packet, Packets};
use crate::reader::{By, SoundFacts, begin, codec, long, shared_reader, sound_said};
use crate::table::Table;
use crate::ticks;

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const WINDOWS: u32 = 10_000_000;

struct Reader {
    reader: IMFSourceReader,
    rate: u32,
    channels: usize,
    /// Where the film's first sound lies, when the file says so.
    first: Option<i64>,
    /// How much of it Windows leaves out by itself. It does so for Opus, and
    /// counts on as if nothing were missing.
    left_out: i64,
    /// How far Windows' times are ahead of the film's.
    shift: i64,
    said: SoundFacts,
    end: i64,
}

// SAFETY: see `reader::mf`: it lives in the multithreaded apartment and is
// only called through `&mut`.
unsafe impl Send for Reader {}

pub fn open(path: &Path, table: Option<&Table>) -> Result<Box<dyn Packets>> {
    begin()?;
    // SAFETY: plain calls on objects this function owns.
    unsafe {
        let reader = shared_reader(path, None)?;
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(AUDIO, true)?;
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(AUDIO, None, &t)?;
        let now = reader.GetCurrentMediaType(AUDIO)?;
        let rate = now.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        let channels = now.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
        let sound = table.and_then(|t| t.sound.as_ref());
        let first = sound.map(|s| s.first);
        let opus = sound.filter(|s| s.codec.eq_ignore_ascii_case("opus"));
        let left_out = opus.map_or(0, |s| s.delay);
        let (name, rate_said, channels_said) = match sound {
            Some(s) => (s.codec.clone(), s.rate, s.channels),
            None => sound_said(&reader).unwrap_or_default(),
        };
        let said = SoundFacts { codec: codec(&name), rate: rate_said, channels: channels_said };
        let end = sound.map_or_else(|| long(&reader), |s| s.end);
        Ok(Box::new(Reader { reader, rate, channels, first, left_out, shift: 0, said, end }))
    }
}

impl Packets for Reader {
    fn about(&self) -> About {
        About { sound: self.said.clone(), end: Some(self.end), by: By::Windows }
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Option<Packet> {
        begin().ok()?;
        loop {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            // SAFETY: the outputs live until the call returns; the buffer is
            // locked while it is copied and given back at once.
            unsafe {
                self.reader
                    .ReadSample(AUDIO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))
                    .ok()?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    let now = self.reader.GetCurrentMediaType(AUDIO).ok()?;
                    self.rate = now.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok()?;
                    self.channels = now.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).ok()? as usize;
                }
                let Some(sample) = sample else {
                    let over = MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0;
                    if flags & over as u32 != 0 {
                        return None;
                    }
                    continue;
                };
                let b = sample.ConvertToContiguousBuffer().ok()?;
                let (mut p, mut len) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut len)).ok()?;
                let bytes = std::slice::from_raw_parts(p, len as usize);
                out.clear();
                out.extend(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)));
                b.Unlock().ok()?;
            }
            let at = ticks::of(at, WINDOWS);
            let mut left_out = 0;
            if let Some(first) = self.first.take() {
                (self.shift, left_out) = (at - first, self.left_out);
            }
            let at = Some(at - self.shift + left_out);
            return Some(Packet { at, rate: self.rate, channels: self.channels });
        }
    }

    fn go(&mut self, at: i64) -> Option<()> {
        // How Windows counts is only seen at the beginning.
        if self.first.is_some() {
            self.next(&mut Vec::new())?;
        }
        begin().ok()?;
        let at = ticks::to((at + self.shift).max(0), WINDOWS);
        // SAFETY: the position is a plain number inside its own variant.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at)) }.ok()
    }
}
