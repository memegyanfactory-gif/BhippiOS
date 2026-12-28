//! Sound for MP4 files: AAC through Windows, two channels, 48,000 samples a
//! second.

use crate::sound::Stereo;

#[cfg(windows)]
pub use windows_one::Aac;

/// Samples of silence before the first one. Windows' encoder mutes the first
/// hundredth of a second of whatever it gets, so it gets this first.
pub const SKIP: u32 = 1_024;

#[cfg(windows)]
mod windows_one {
    use std::mem::ManuallyDrop;

    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::core::Result;

    use super::{SKIP, Stereo};
    use crate::export::mp4::PACKET;
    use crate::reader::begin;
    use crate::sound::RATE;

    /// What stands in front of the facts about the stream in Windows' type.
    const BEFORE: usize = 12;
    const SECOND: i64 = 10_000_000;

    /// From -1..1 to whole numbers, all of them possible.
    fn whole(v: f32) -> i16 {
        (v * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16
    }

    pub struct Aac {
        does: IMFTransform,
        room: u32,
        /// Samples that went in.
        count: i64,
        came: Vec<Vec<u8>>,
    }

    // SAFETY: Windows' film parts belong to no thread, and this one is only
    // used through `&mut`.
    unsafe impl Send for Aac {}

    impl Aac {
        /// 96,000, 128,000, 160,000 or 192,000 bits a second.
        pub fn new(bits: u32) -> std::result::Result<Self, String> {
            Self::open(bits).map_err(|e| e.message().trim().to_string())
        }

        fn open(bits: u32) -> Result<Self> {
            begin()?;
            // SAFETY: plain calls on objects this function owns.
            unsafe {
                let does: IMFTransform =
                    CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
                let kind = |k| -> Result<IMFMediaType> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, k)?;
                    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                    Ok(t)
                };
                let takes = kind(&MFAudioFormat_PCM)?;
                does.SetInputType(0, &takes, 0)?;
                let gives = kind(&MFAudioFormat_AAC)?;
                gives.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bits / 8)?;
                does.SetOutputType(0, &gives, 0)?;
                let room = does.GetOutputStreamInfo(0)?.cbSize.max(8_192);
                does.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                does.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
                let mut all = Self { does, room, count: 0, came: Vec::new() };
                all.put(&[[0.0; 2]; SKIP as usize])?;
                Ok(all)
            }
        }

        /// What a player has to know before the first packet.
        pub fn about(&self) -> Vec<u8> {
            // SAFETY: the memory is as large as it was said to be.
            unsafe {
                let Ok(now) = self.does.GetOutputCurrentType(0) else { return Vec::new() };
                let n = now.GetBlobSize(&MF_MT_USER_DATA).unwrap_or(0);
                let mut all = vec![0; n as usize];
                if now.GetBlob(&MF_MT_USER_DATA, &mut all, None).is_err() || all.len() <= BEFORE {
                    // AAC-LC, 48,000 a second, two channels.
                    return vec![0x11, 0x90];
                }
                all.split_off(BEFORE)
            }
        }

        pub fn give(&mut self, samples: &[Stereo]) -> std::result::Result<(), String> {
            self.put(samples).map_err(|e| e.message().trim().to_string())
        }

        /// Nothing more comes: what is left goes out, the last packet filled
        /// up with silence.
        pub fn end(&mut self) -> std::result::Result<(), String> {
            let full = i64::from(PACKET);
            let missing = (full - self.count % full) % full;
            self.give(&vec![[0.0; 2]; missing as usize])?;
            let out = || -> Result<()> {
                // SAFETY: plain messages to an object of our own.
                unsafe {
                    self.does.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
                    self.does.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)
                }
            };
            out()
                .and_then(|()| {
                    while self.fetch()? {}
                    Ok(())
                })
                .map_err(|e| e.message().trim().to_string())
        }

        /// The packets since the last time.
        pub fn take(&mut self) -> Vec<Vec<u8>> {
            std::mem::take(&mut self.came)
        }

        fn put(&mut self, samples: &[Stereo]) -> Result<()> {
            if samples.is_empty() {
                return Ok(());
            }
            begin()?;
            let time = |n: i64| n * SECOND / i64::from(RATE);
            let (at, next) = (time(self.count), time(self.count + samples.len() as i64));
            self.count += samples.len() as i64;
            let n = samples.len() * 4;
            // SAFETY: the buffer is locked while it is filled, and as large
            // as it was asked for.
            unsafe {
                let buffer = MFCreateMemoryBuffer(n as u32)?;
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None)?;
                let to = std::slice::from_raw_parts_mut(to, n);
                for (to, v) in to.as_chunks_mut::<2>().0.iter_mut().zip(samples.iter().flatten()) {
                    *to = whole(*v).to_le_bytes();
                }
                buffer.Unlock()?;
                buffer.SetCurrentLength(n as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(at)?;
                sample.SetSampleDuration(next - at)?;
                self.does.ProcessInput(0, &sample, 0)?;
            }
            while self.fetch()? {}
            Ok(())
        }

        fn fetch(&mut self) -> Result<bool> {
            // SAFETY: the sample is taken out again whatever the call says;
            // the buffer is locked while it is copied.
            unsafe {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(self.room)?)?;
                let mut out = [MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(Some(sample.clone())),
                    ..Default::default()
                }];
                let mut state = 0;
                let said = self.does.ProcessOutput(0, &mut out, &mut state);
                drop(ManuallyDrop::take(&mut out[0].pSample));
                drop(ManuallyDrop::take(&mut out[0].pEvents));
                match said {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                    said => said?,
                }
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut from, mut n) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut from, None, Some(&mut n))?;
                if n > 0 {
                    self.came.push(std::slice::from_raw_parts(from, n as usize).to_vec());
                }
                buffer.Unlock()?;
            }
            Ok(true)
        }
    }
}

/// No encoder for this system yet.
#[cfg(not(windows))]
pub struct Aac;

#[cfg(not(windows))]
impl Aac {
    pub fn new(_: u32) -> Result<Self, String> {
        Err("There is no encoder for sound here".into())
    }

    pub fn about(&self) -> Vec<u8> {
        Vec::new()
    }

    pub fn give(&mut self, _: &[Stereo]) -> Result<(), String> {
        Ok(())
    }

    pub fn end(&mut self) -> Result<(), String> {
        Ok(())
    }

    pub fn take(&mut self) -> Vec<Vec<u8>> {
        Vec::new()
    }
}
