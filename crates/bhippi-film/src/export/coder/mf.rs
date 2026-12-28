//! The encoders of Windows and of the graphics card's maker, through Media
//! Foundation. They are driven directly and not through its sink writer:
//! every piece needs its own full picture at the right place, and every
//! picture its own time.

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{Error, GUID, Interface, PWSTR, Result, implement};

use super::super::nv12::{Nv12, Ready};
use super::super::stream::Codec;
use super::{Care, Coder, Packet, SLOW, Way, Wish, whole};
use crate::card::Card;
use crate::reader::begin;

/// Windows counts so many in a second.
const SECOND: i64 = 10_000_000;
/// A chip that says nothing for so long has stopped.
const PATIENCE: Duration = Duration::from_secs(30);
/// Only the pictures that are asked for are full: no other in so many.
const FAR: u32 = 1_000;

fn kind(codec: Codec) -> GUID {
    match codec {
        Codec::H264 => MFVideoFormat_H264,
        Codec::Hevc => MFVideoFormat_HEVC,
        Codec::Av1 => MFVideoFormat_AV1,
    }
}

/// Those that can be had for this codec, with their names.
fn found(codec: Codec, chip: bool) -> Vec<(String, IMFActivate)> {
    let flags = if chip {
        MFT_ENUM_FLAG_HARDWARE.0
    } else {
        MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_ASYNCMFT.0
    };
    let flags = MFT_ENUM_FLAG(flags | MFT_ENUM_FLAG_SORTANDFILTER.0);
    let gives =
        MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: kind(codec) };
    if begin().is_err() {
        return Vec::new();
    }
    // SAFETY: the list is Windows' own until it is freed here, after every
    // object in it was taken out.
    unsafe {
        let (mut all, mut n) = (std::ptr::null_mut(), 0);
        let category = MFT_CATEGORY_VIDEO_ENCODER;
        if MFTEnumEx(category, flags, None, Some(&gives), &mut all, &mut n).is_err() {
            return Vec::new();
        }
        let taken = (0..n as usize).filter_map(|i| (*all.add(i)).take()).collect::<Vec<_>>();
        CoTaskMemFree(Some(all as _));
        taken.into_iter().map(|a| (name(&a), a)).collect()
    }
}

fn text(of: &IMFActivate, what: &GUID) -> Option<String> {
    // SAFETY: the text is freed after it was copied.
    unsafe {
        let (mut text, mut n) = (PWSTR::null(), 0);
        of.GetAllocatedString(what, &mut text, &mut n).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as _));
        name
    }
}

fn name(of: &IMFActivate) -> String {
    text(of, &MFT_FRIENDLY_NAME_Attribute).unwrap_or_else(|| "Encoder".into())
}

/// The number of a chip's maker, as graphics cards have it too: `VEN_10DE`.
fn maker(of: &IMFActivate) -> Option<u32> {
    let text = text(of, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute)?;
    u32::from_str_radix(text.strip_prefix("VEN_")?.get(..4)?, 16).ok()
}

pub fn encoders() -> Vec<super::Encoder> {
    let mut all = Vec::new();
    for chip in [true, false] {
        for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
            let some = found(codec, chip).into_iter();
            all.extend(some.map(|(name, _)| super::Encoder { codec, name, chip }));
        }
    }
    all
}

/// What a chip says while it works.
enum Word {
    /// It wants another picture.
    More,
    /// It has something ready.
    Ready,
    /// Everything is out.
    Empty,
    Trouble(String),
}

pub struct Encoder {
    made: IMFActivate,
    does: IMFTransform,
    /// Pictures lie in its memory before they are asked for.
    card: Option<Arc<Card>>,
    how: Option<ICodecAPI>,
    /// Of a chip, which works by itself. Windows' own one works while it is
    /// spoken to.
    says: Option<Receiver<Word>>,
    /// So many pictures it wants now.
    wants: usize,
    /// It has memory of its own for what it gives. Otherwise so much of ours
    /// is needed.
    own: bool,
    room: u32,
    /// Length of one picture, and how many went in.
    rate: (u32, u32),
    count: i64,
    came: Vec<Packet>,
}

// SAFETY: Windows' film parts belong to no thread (`begin` puts every one of
// ours into the multithreaded apartment), and this is only used through
// `&mut`.
unsafe impl Send for Encoder {}

fn say(e: &Error) -> String {
    let text = e.message();
    let text = text.trim().trim_end_matches('.');
    if text.is_empty() {
        return format!("Error {:#x}", e.code().0);
    }
    format!("{text} ({:#x})", e.code().0)
}

fn two(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

impl Encoder {
    pub fn new(way: &Way, wish: &Wish) -> std::result::Result<Self, String> {
        let find = || found(way.codec, way.chip).into_iter().find(|(name, _)| *name == way.by);
        let find = || find().ok_or_else(|| format!("{} is not here any more", way.by));
        if way.chip && way.care == Care::Full {
            let (_, made) = find()?;
            let card = maker(&made).and_then(Card::of);
            // Without a card it only takes longer.
            if card.is_some()
                && let Ok(all) = Self::open(made, card, way, wish)
            {
                return Ok(all);
            }
        }
        Self::open(find()?.1, None, way, wish).map_err(|e| say(&e))
    }

    fn open(made: IMFActivate, card: Option<Arc<Card>>, way: &Way, wish: &Wish) -> Result<Self> {
        begin()?;
        let (num, den) = wish.rate.parts();
        let (rate, bits) = if way.care == Care::Slow {
            let part = f64::from(SLOW) / wish.rate.per_second();
            ((SLOW, 1), (f64::from(wish.bits) * part) as u32)
        } else {
            ((num, den), wish.bits)
        };
        let size = whole(way, wish.size);
        // SAFETY: plain calls on objects this function owns; the outputs
        // live until the calls return.
        unsafe {
            let does: IMFTransform = made.ActivateObject()?;
            // From here on it is put away, whatever happens.
            let mut all = Self {
                how: does.cast().ok(),
                made,
                does,
                card,
                says: None,
                wants: 0,
                own: false,
                room: 0,
                rate,
                count: 0,
                came: Vec::new(),
            };
            let facts = all.does.GetAttributes().ok();
            let alone = facts.as_ref().and_then(|f| f.GetUINT32(&MF_TRANSFORM_ASYNC).ok());
            let alone = alone == Some(1);
            if let (true, Some(f)) = (alone, &facts) {
                f.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            }
            if let Some(card) = &all.card {
                let card = card.manager.as_raw() as usize;
                all.does.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card)?;
            }
            if way.care == Care::Full {
                all.careful(way.codec, bits);
            }
            let gives = all.picture(&kind(way.codec), size)?;
            gives.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
            if way.codec == Codec::H264 {
                gives.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            }
            all.does.SetOutputType(0, &gives, 0)?;
            let takes = all.picture(&MFVideoFormat_NV12, size)?;
            takes.SetUINT32(&MF_MT_DEFAULT_STRIDE, size[0])?;
            all.does.SetInputType(0, &takes, 0)?;
            let info = all.does.GetOutputStreamInfo(0)?;
            let own =
                MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
            all.own = info.dwFlags & own as u32 != 0;
            all.room = info.cbSize.max(size[0] * size[1] * 2);
            if alone {
                all.says = Some(listen(all.does.cast()?)?);
            }
            all.does.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            all.does.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(all)
        }
    }

    /// The finer settings. Whoever does not know one goes without it.
    fn careful(&self, codec: Codec, bits: u32) {
        let more = bits.saturating_mul(2);
        self.set(
            &CODECAPI_AVEncCommonRateControlMode,
            eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32,
        );
        self.set(&CODECAPI_AVEncCommonMeanBitRate, bits);
        self.set(&CODECAPI_AVEncCommonMaxBitRate, more);
        self.set(&CODECAPI_AVEncMPVGOPSize, FAR);
        if codec == Codec::H264
            && let Some(how) = &self.how
        {
            // SAFETY: a plain call with a value of our own.
            let _ = unsafe { how.SetValue(&CODECAPI_AVEncH264CABACEnable, &VARIANT::from(true)) };
        }
    }

    fn set(&self, what: &GUID, to: u32) -> bool {
        // SAFETY: a plain call with a value of our own.
        self.how.as_ref().is_some_and(|h| unsafe { h.SetValue(what, &VARIANT::from(to)) }.is_ok())
    }

    /// How pictures look, on both sides.
    fn picture(&self, kind: &GUID, size: [u32; 2]) -> Result<IMFMediaType> {
        // SAFETY: plain calls on an object of our own.
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, kind)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, two(size[0], size[1]))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, two(self.rate.0, self.rate.1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, two(1, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            Ok(t)
        }
    }

    /// Waits for what a chip says next.
    fn hear(&mut self) -> Result<bool> {
        let Some(says) = &self.says else { return Ok(false) };
        match says.recv_timeout(PATIENCE) {
            Ok(Word::More) => self.wants += 1,
            Ok(Word::Ready) => {
                self.fetch()?;
            }
            Ok(Word::Empty) => return Ok(false),
            Ok(Word::Trouble(why)) => return Err(Error::new(E_UNEXPECTED, why)),
            Err(RecvTimeoutError::Timeout) => {
                return Err(Error::new(E_UNEXPECTED, "It does not answer any more"));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::new(E_UNEXPECTED, "It ended by itself"));
            }
        }
        Ok(true)
    }

    /// Takes out what is ready. False: nothing is.
    fn fetch(&mut self) -> Result<bool> {
        let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
        // SAFETY: the sample in `out` is taken out again whatever the call
        // says; the buffer is locked while it is copied.
        unsafe {
            if !self.own {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(self.room)?)?;
                out[0].pSample = ManuallyDrop::new(Some(sample));
            }
            let mut state = 0;
            let said = self.does.ProcessOutput(0, &mut out, &mut state);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match said {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                // It says once more what it gives. Nothing changes with that.
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let now = self.does.GetOutputAvailableType(0, 0)?;
                    self.does.SetOutputType(0, &now, 0)?;
                    return Ok(true);
                }
                said => said?,
            }
            let sample = sample.ok_or(E_POINTER)?;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut from, mut n) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut n))?;
            let data = if n == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(from, n as usize).to_vec()
            };
            buffer.Unlock()?;
            if !data.is_empty() {
                self.came.push(Packet { at: sample.GetSampleTime()?, data });
            }
        }
        Ok(true)
    }

    /// When this picture begins.
    fn time(&self, i: i64) -> i64 {
        let (num, den) = self.rate;
        (i128::from(i) * i128::from(SECOND) * i128::from(den) / i128::from(num)) as i64
    }

    fn put(&mut self, picture: Ready, full: bool) -> Result<()> {
        begin()?;
        let here = || picture.here().map_err(|e| Error::new(E_UNEXPECTED, e));
        let buffer = match (&self.card, &picture) {
            // Where it was drawn it is packed too.
            (Some(card), Ready::There(p)) if p.is_on(card) => p.surface()?,
            // Before the chip wants it, which takes one at a time: it is
            // still busy with the last one. To fetch it itself from the PC's
            // memory takes it long, while others use that as well.
            (Some(card), _) => {
                let here = here()?;
                card.bring(here.size, &here.all)?
            }
            (None, _) => {
                let here = here()?;
                Memory(AtomicU32::new(here.all.len() as u32), here).into()
            }
        };
        while self.says.is_some() && self.wants == 0 {
            self.hear()?;
        }
        let at = self.time(self.count);
        let long = self.time(self.count + 1) - at;
        self.count += 1;
        // SAFETY: plain calls on objects this function owns.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(long)?;
            if full && self.count > 1 && !self.set(&CODECAPI_AVEncVideoForceKeyFrame, 1) {
                return Err(Error::new(E_UNEXPECTED, "It does not begin anew when it is asked to"));
            }
            self.does.ProcessInput(0, &sample, 0)?;
        }
        if self.says.is_some() {
            self.wants -= 1;
        } else {
            while self.fetch()? {}
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        begin()?;
        // SAFETY: plain messages to an object of our own.
        unsafe {
            self.does.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.does.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        if self.says.is_some() {
            while self.hear()? {}
        } else {
            while self.fetch()? {}
        }
        Ok(())
    }
}

impl Coder for Encoder {
    fn give(&mut self, picture: Ready, full: bool) -> std::result::Result<(), String> {
        self.put(picture, full).map_err(|e| say(&e))
    }

    fn end(&mut self) -> std::result::Result<(), String> {
        self.finish().map_err(|e| say(&e))
    }

    fn take(&mut self) -> Vec<Packet> {
        std::mem::take(&mut self.came)
    }

    fn sets(&self) -> Vec<u8> {
        // SAFETY: the memory is as large as it was said to be.
        unsafe {
            let Ok(now) = self.does.GetOutputCurrentType(0) else { return Vec::new() };
            let n = now.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).unwrap_or(0);
            let mut all = vec![0; n as usize];
            match now.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut all, None) {
                Ok(()) => all,
                Err(_) => Vec::new(),
            }
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: plain calls on objects of our own. This also ends the
        // thread that listens to a chip.
        unsafe {
            let _ = self.does.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.made.ShutdownObject();
        }
        if self.says.is_some() {
            Closed::keep(self.does.clone());
        }
    }
}

/// A chip's part that has ended. NVIDIA's still does a last thing on one of
/// Windows' threads then, and crashes when it is gone already.
struct Closed(Instant, #[expect(dead_code)] IMFTransform);
// SAFETY: as for the encoder: it belongs to no thread. Nobody calls it here,
// it is only let go of.
unsafe impl Send for Closed {}

impl Closed {
    /// Long enough on the busiest PC. All it held of the chip it has given
    /// back already.
    const LONG: Duration = Duration::from_secs(5);

    /// Lets go of it later, when another one ends. The last ones stay.
    fn keep(is: IMFTransform) {
        static ALL: Mutex<Vec<Closed>> = Mutex::new(Vec::new());
        let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
        all.push(Self(Instant::now(), is));
        let old = all.iter().take_while(|c| c.0.elapsed() > Self::LONG).count();
        let old: Vec<_> = all.drain(..old).collect();
        // First the lock: they may take a while.
        drop(all);
        drop(old);
    }
}

struct Speaks(IMFMediaEventGenerator);
// SAFETY: as for the encoder: it belongs to no thread, and only one listens.
unsafe impl Send for Speaks {}

/// Hears what a chip says, on a thread of its own: Windows only waits for
/// ever, or not at all.
fn listen(speaks: IMFMediaEventGenerator) -> Result<Receiver<Word>> {
    let (to, from) = channel();
    let speaks = Speaks(speaks);
    let run = move || {
        let speaks = speaks;
        let _ = begin();
        loop {
            // SAFETY: plain calls on an object this thread holds.
            let word = unsafe {
                let next = speaks.0.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0));
                next.and_then(|e| {
                    e.GetStatus()?.ok()?;
                    e.GetType()
                })
            };
            let word = match word.map(|t| MF_EVENT_TYPE(t as i32)) {
                Ok(t) if t == METransformNeedInput => Word::More,
                Ok(t) if t == METransformHaveOutput => Word::Ready,
                Ok(t) if t == METransformDrainComplete => Word::Empty,
                Ok(_) => continue,
                Err(e) => Word::Trouble(say(&e)),
            };
            let over = matches!(word, Word::Trouble(_));
            if to.send(word).is_err() || over {
                return;
            }
        }
    };
    std::thread::Builder::new().name("chip".into()).spawn(run).map_err(Error::from)?;
    Ok(from)
}

/// A picture as Windows' parts see it: our own memory, and nobody copies it.
/// It goes back to the pool when the last of them lets go of it.
#[implement(IMFMediaBuffer)]
struct Memory(AtomicU32, Arc<Nv12>);

impl IMFMediaBuffer_Impl for Memory_Impl {
    fn Lock(&self, at: *mut *mut u8, most: *mut u32, now: *mut u32) -> Result<()> {
        if at.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: the places are given by whoever calls, null or good. An
        // encoder only reads what it was given, as Windows says it must.
        unsafe {
            *at = self.1.all.as_ptr().cast_mut();
            if !most.is_null() {
                *most = self.1.all.len() as u32;
            }
            if !now.is_null() {
                *now = self.0.load(Ordering::Relaxed);
            }
        }
        Ok(())
    }

    fn Unlock(&self) -> Result<()> {
        Ok(())
    }

    fn GetCurrentLength(&self) -> Result<u32> {
        Ok(self.0.load(Ordering::Relaxed))
    }

    fn SetCurrentLength(&self, n: u32) -> Result<()> {
        self.0.store(n.min(self.1.all.len() as u32), Ordering::Relaxed);
        Ok(())
    }

    fn GetMaxLength(&self) -> Result<u32> {
        Ok(self.1.all.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Sheet;
    use bhippi_video::time::Rate;

    /// NVIDIA's crashed about once in five hundred times.
    #[test]
    #[ignore = "takes a minute"]
    fn many_are_opened_and_closed() {
        let size = [320, 192];
        let picture = |_| Ready::Here(Arc::new(Nv12::of(&Sheet::raw(size, false), [0, 0])));
        let all: Vec<_> = (0..12).map(picture).collect();
        let wish = Wish { size, rate: Rate::USUAL, bits: 1_000_000 };
        for e in encoders().into_iter().filter(|e| e.chip) {
            let way = Way { codec: e.codec, by: e.name.clone(), chip: true, care: Care::Full };
            let (all, wish, way) = (&all, &wish, &way);
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(move || {
                        for i in 0..100 {
                            let mut to = Encoder::new(way, wish).unwrap();
                            let many = if i % 3 == 0 { 5 } else { all.len() };
                            for (i, p) in all[..many].iter().enumerate() {
                                to.give(p.clone(), i == 0).unwrap();
                            }
                            // Some end in the middle.
                            if i % 3 != 0 {
                                to.end().unwrap();
                                assert_eq!(to.take().len(), many);
                            }
                        }
                    });
                }
            });
        }
    }

    /// Only where there is a chip.
    #[test]
    fn it_does_not_matter_where_a_chip_finds_the_pictures() {
        let size = [320, 192];
        let picture = |n: u32| {
            let mut s = Sheet::raw(size, false);
            for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % size[0] + n * 3, i as u32 / size[0]);
                *p = [(x / 16 * 40 % 251) as u8, (y / 16 * 30 % 241) as u8, (x + y) as u8, 255];
            }
            Ready::Here(Arc::new(Nv12::of(&s, [0, 0])))
        };
        let all: Vec<_> = (0..30).map(picture).collect();
        let wish = Wish { size, rate: Rate::USUAL, bits: 1_000_000 };
        for e in encoders().into_iter().filter(|e| e.chip) {
            let way = Way { codec: e.codec, by: e.name.clone(), chip: true, care: Care::Full };
            let packed = |mut to: Encoder| {
                for (i, p) in all.iter().enumerate() {
                    to.give(p.clone(), i % 15 == 0).unwrap();
                }
                to.end().unwrap();
                to.take().iter().map(|p| p.data.len()).collect::<Vec<_>>()
            };
            let made = found(e.codec, true).into_iter().find(|(name, _)| *name == e.name);
            let plain = packed(Encoder::open(made.unwrap().1, None, &way, &wish).unwrap());
            let quick = Encoder::new(&way, &wish).unwrap();
            println!("{}: on its card: {}", e.name, quick.card.is_some());
            let quick = packed(quick);
            assert_eq!((plain.len(), quick.len()), (all.len(), all.len()), "{}", e.name);
            let [a, b] = [&plain, &quick].map(|all| all.iter().sum::<usize>() as f64);
            assert!((a / b - 1.0).abs() < 0.05, "{}: {a} and {b} bytes", e.name);
        }
    }
}
