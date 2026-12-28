//! Films through Windows (Media Foundation), one picture after the other.
//! Large ones can be unpacked by the graphics card.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use bhippi_geom::CommandError;
use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HRESULT, Interface, Result};

use super::{
    By, Chip, Facts, Frames, Held, Kind, Open, SoundFacts, Times, codec, name_of, square, trouble,
};
use crate::card::{Card, Fetched, Stays};
use crate::picture::{Colours, Picture, Pixels};
use crate::table::{Table, Video};
use crate::ticks;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;

/// Windows counts in ten millionths of a second.
const WINDOWS: u32 = 10_000_000;

/// So many pictures the graphics card is ahead when they are fetched. Those
/// that stay there are not waited for anyway.
const EARLY: usize = 3;

/// No decoder for this, no such stream, not a film at all.
const NO_DECODER: HRESULT = HRESULT(0xC00D_5212_u32 as i32);
const NO_STREAM: HRESULT = HRESULT(0xC00D_36B3_u32 as i32);

/// How the pictures lie in memory.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    /// With the rows that only fill the last blocks.
    whole: [u32; 2],
    /// What is to be seen of it: left, top, width, height.
    seen: [u32; 4],
    stride: i32,
    ten: bool,
    colours: Colours,
    turn: u8,
    flip: bool,
}

struct Reader {
    reader: IMFSourceReader,
    path: std::path::PathBuf,
    shape: Shape,
    /// How far Windows' times are ahead of the film's.
    shift: i64,
    end: i64,
    /// Read already, and not given yet.
    early: VecDeque<(i64, Arc<dyn Held>)>,
    /// Who unpacks it. None: the processor.
    card: Option<Arc<Card>>,
    /// The pictures stay there.
    stays: bool,
}

// SAFETY: a source reader belongs to the multithreaded apartment, so every
// thread may call it. It is only called through `&mut`, one at a time, and
// `begin` puts the calling thread into that apartment first.
unsafe impl Send for Reader {}

struct Sample {
    sample: IMFSample,
    shape: Shape,
}

// SAFETY: samples and their buffers are free-threaded objects; this one is
// only read.
unsafe impl Send for Sample {}
unsafe impl Sync for Sample {}

/// One that the card unpacked.
struct Far {
    picture: Fetched,
    shape: Shape,
}

/// One that stays there.
struct Lies(Stays);

/// Windows' film parts are ready for this thread.
pub fn begin() -> Result<()> {
    thread_local! {
        static HERE: bool = {
            // SAFETY: no pointers; a second call only counts one up. Another
            // apartment on this thread is fine too, the reader does not mind.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            true
        };
    }
    HERE.with(|_| {});
    static ONCE: OnceLock<HRESULT> = OnceLock::new();
    // SAFETY: called once, and never shut down while the program runs.
    ONCE.get_or_init(|| match unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
        Ok(()) => HRESULT(0),
        Err(e) => e.code(),
    })
    .ok()
}

pub fn open(
    path: &Path,
    table: Option<&Table>,
    chip: Chip,
) -> std::result::Result<Open, CommandError> {
    if table.is_some_and(|t| t.video.is_none()) {
        return Err(trouble("no_picture", path, "There is only sound in it.", ""));
    }
    let said = table.and_then(|t| t.video.as_ref()).map(|v| v.codec.as_str());
    start(path, table, chip).map_err(|e| explain(path, said, &e))
}

/// Why Windows cannot read it, and what helps.
fn explain(path: &Path, said: Option<&str>, e: &windows::core::Error) -> CommandError {
    let name = name_of(path);
    let kind = said.map(codec).unwrap_or_default();
    let store = match kind.as_str() {
        "HEVC" => Some("HEVC Video Extensions"),
        "AV1" => Some("AV1 Video Extension"),
        _ => None,
    };
    if let Some(store) = store {
        return trouble(
            "no_codec",
            path,
            format!("{name} is {kind}, and Windows has no reader for that yet."),
            format!("Install FFmpeg, or \"{store}\" from the Microsoft Store."),
        );
    }
    match e.code() {
        NO_DECODER | MF_E_UNSUPPORTED_BYTESTREAM_TYPE => trouble(
            "no_codec",
            path,
            match kind.as_str() {
                "" => format!("Windows cannot read {name}."),
                k => format!("{name} is {k}, which Windows cannot read."),
            },
            "Install FFmpeg: it reads nearly everything.",
        ),
        NO_STREAM => trouble("no_picture", path, "There is no picture in it.", ""),
        _ => trouble(
            "damaged",
            path,
            format!("{name} is damaged or cut short: {}", e.message()),
            "Copy it again from where it came.",
        ),
    }
}

fn start(path: &Path, table: Option<&Table>, chip: Chip) -> Result<Open> {
    begin()?;
    // SAFETY: plain calls on objects this function owns; every output is
    // checked by the `windows` crate.
    unsafe {
        let mut reader = super::shared::reader(path, None)?;
        let size = reader.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
        let is_large = (size >> 32) * (size & 0xffff_ffff) >= chip.from;
        let card = if is_large { Card::shared() } else { None };
        if let Some(card) = &card {
            let mut a = None;
            MFCreateAttributes(&mut a, 1)?;
            let a = a.ok_or(E_POINTER)?;
            a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &card.manager)?;
            reader = super::shared::reader(path, Some(&a))?;
        }
        // Only the pictures: otherwise sound piles up that nobody takes.
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let of = |f: &GUID| -> Result<()> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, f)?;
            reader.SetCurrentMediaType(VIDEO, None, &t)
        };
        if let Err(e) = of(&MFVideoFormat_NV12) {
            of(&MFVideoFormat_P010).map_err(|_| e)?;
        }
        let video = table.and_then(|t| t.video.as_ref());
        // The times are all there, or only the first ones.
        let listed = video.filter(|v| v.whole);
        let shape = shape(&reader, &native, video)?;

        let end = long(&reader);
        let sub = native.GetGUID(&MF_MT_SUBTYPE)?;
        let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
        let mut rate = (rate >> 32) as f64 / (rate & 0xffff_ffff).max(1) as f64;
        let mut uneven = false;
        if let Some((r, u)) = video.and_then(|v| super::pace(&v.times)) {
            (rate, uneven) = (r, u);
        }
        let par = native.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).unwrap_or(0);
        let (px, py) = ((par >> 32) as f64, (par & 0xffff_ffff) as f64);
        let par = if px > 0.0 && py > 0.0 { px / py } else { 1.0 };
        let sound = match table.and_then(|t| t.sound.as_ref()) {
            Some(s) => Some((s.codec.clone(), s.rate, s.channels)),
            None => sound_said(&reader),
        };
        let facts = Facts {
            kind: Kind::Film,
            size: square([shape.seen[2], shape.seen[3]], par, shape.turn),
            rate,
            uneven,
            pictures: listed.map(|v| v.times.len() as u32),
            end: video.map_or(end, |v| v.end),
            codec: codec(&video.map_or_else(|| letters(&sub), |v| v.codec.clone())),
            bits: video.and_then(|v| v.bits).unwrap_or(if shape.ten { 10 } else { 8 }),
            sound: sound.map(|(c, rate, channels)| SoundFacts { codec: codec(&c), rate, channels }),
            by: By::Windows,
        };
        let path = path.to_path_buf();
        let early = VecDeque::new();
        let stays = chip.stays;
        let mut frames = Reader { reader, path, shape, shift: 0, end, early, card, stays };
        // Where Windows puts the first picture depends on the file: 0, or as
        // late as others wait for it. So it is looked at, not worked out.
        let first = frames.read().ok().flatten();
        if let (Some(v), Some((at, _))) = (video, &first) {
            frames.shift = at - v.first;
        }
        frames.early.extend(first.map(|(at, p)| (at - frames.shift, p)));
        Ok(Open {
            facts,
            times: listed.map(|v| Times { at: v.times.clone(), keys: v.keys.clone() }),
            frames: Box::new(frames),
        })
    }
}

/// How long Windows says a file is.
pub fn long(reader: &IMFSourceReader) -> i64 {
    // SAFETY: a plain question to a reader that is there.
    let long = unsafe { reader.GetPresentationAttribute(SOURCE, &MF_PD_DURATION) }.ok();
    ticks::of(long.and_then(|p| u64::try_from(&p).ok()).unwrap_or(0) as i64, WINDOWS)
}

/// The first sound in a file, as it lies there: codec, samples a second,
/// channels.
pub fn sound_said(reader: &IMFSourceReader) -> Option<(String, u32, u32)> {
    // SAFETY: plain questions to a reader that is there.
    let t = unsafe { reader.GetNativeMediaType(AUDIO, 0) }.ok()?;
    let n = |k| unsafe { t.GetUINT32(k) }.unwrap_or(0);
    let sub = unsafe { t.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or_default();
    let known = [
        (MFAudioFormat_AAC, "aac"),
        (MFAudioFormat_Opus, "opus"),
        (MFAudioFormat_Vorbis, "vorbis"),
        (MFAudioFormat_MP3, "mp3"),
        (MFAudioFormat_FLAC, "flac"),
        (MFAudioFormat_ALAC, "alac"),
        (MFAudioFormat_PCM, "pcm"),
        (MFAudioFormat_Float, "pcm"),
        (MFAudioFormat_Dolby_AC3, "ac3"),
        (MFAudioFormat_WMAudioV8, "wma"),
        (MFAudioFormat_WMAudioV9, "wma"),
        (MFAudioFormat_WMAudio_Lossless, "wma"),
    ];
    let known = known.iter().find(|k| k.0 == sub).map_or("", |k| k.1);
    Some((known.into(), n(&MF_MT_AUDIO_SAMPLES_PER_SECOND), n(&MF_MT_AUDIO_NUM_CHANNELS)))
}

fn letters(sub: &GUID) -> String {
    let b = sub.data1.to_le_bytes();
    let plain = b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ');
    if plain { String::from_utf8_lossy(&b).trim().into() } else { String::new() }
}

/// SAFETY: `reader` is a source reader with a chosen output for its pictures.
unsafe fn shape(
    reader: &IMFSourceReader,
    native: &IMFMediaType,
    video: Option<&Video>,
) -> Result<Shape> {
    // SAFETY: as above; the blob gets a structure of the size it is told.
    unsafe {
        let now = reader.GetCurrentMediaType(VIDEO)?;
        let size = now.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let whole = [(size >> 32) as u32, size as u32];
        let mut seen = [0, 0, whole[0], whole[1]];
        let mut area = MFVideoArea::default();
        let bytes =
            std::slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>());
        if now.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok()
            && area.Area.cx > 0
            && area.Area.cy > 0
        {
            // Colours have half the size, so it begins at an even place.
            let (x, y) =
                (area.OffsetX.value.max(0) as u32 & !1, area.OffsetY.value.max(0) as u32 & !1);
            let (w, h) = (area.Area.cx as u32, area.Area.cy as u32);
            seen = [x, y, w.min(whole[0].saturating_sub(x)), h.min(whole[1].saturating_sub(y))];
        }
        // Rows can say they go upwards; pictures of films never do.
        let stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(0, |s| (s as i32).abs());
        let ten = now.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_P010;
        // What the file says itself, or else what Windows found in the stream.
        let colours = match video.and_then(|v| v.colour) {
            Some(c) if c.matrix != 2 => Colours::read(c.matrix, c.full, seen[3]),
            _ => {
                let get = |k| now.GetUINT32(k).or_else(|_| native.GetUINT32(k)).unwrap_or(0) as i32;
                // `MFVideoTransferMatrix` in the numbers files use.
                let matrix = match get(&MF_MT_YUV_MATRIX) {
                    1 => 1,
                    2 => 6,
                    4 | 5 => 9,
                    _ => 2,
                };
                let range = MFNominalRange(get(&MF_MT_VIDEO_NOMINAL_RANGE));
                Colours::read(matrix, range == MFNominalRange_0_255, seen[3])
            }
        };
        let (turn, flip) = match video {
            Some(v) => (v.turn, v.flip),
            // How far it was turned against the clock: that much back.
            None => ((native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) / 90 % 4) as u8, false),
        };
        Ok(Shape { whole, seen, stride, ten, colours, turn, flip })
    }
}

impl Frames for Reader {
    fn go(&mut self, at: i64) -> std::result::Result<(), CommandError> {
        begin().map_err(|e| self.failed(&e))?;
        self.early.clear();
        // Past the end it refuses, so the last moment that is there.
        let at = (at + self.shift).clamp(0, (self.end - 1).max(0));
        let at = ticks::to(at, WINDOWS);
        // SAFETY: the position is a plain number inside its own variant.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at)) }
            .map_err(|e| self.failed(&e))
    }

    fn next(&mut self) -> super::Shown {
        // The card unpacks these while somebody looks at the one before.
        while self.card.is_some() && !self.stays && self.early.len() <= EARLY {
            let Some(next) = self.read()? else { break };
            self.early.push_back(next);
        }
        if let Some(early) = self.early.pop_front() {
            return Ok(Some(early));
        }
        self.read()
    }

    fn by_chip(&self) -> bool {
        self.card.is_some()
    }
}

impl Reader {
    fn failed(&self, e: &windows::core::Error) -> CommandError {
        explain(&self.path, None, e)
    }

    /// The card breaks down in the middle of a film with this name.
    #[cfg(test)]
    fn gives_up(&self, at: i64) -> bool {
        let named = self.path.file_name().is_some_and(|n| n == "breaks down.mp4");
        named && self.card.is_some() && at > i64::from(WINDOWS)
    }

    fn lost(&self) -> CommandError {
        let name = name_of(&self.path);
        trouble("cannot_read", &self.path, format!("The graphics card cannot read {name}."), "")
    }

    fn read(&mut self) -> super::Shown {
        begin().map_err(|e| self.failed(&e))?;
        loop {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            // SAFETY: the three outputs live until the call returns.
            let read = unsafe {
                self.reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut at),
                    Some(&mut sample),
                )
            };
            #[cfg(test)]
            let read = if self.gives_up(at) { Err(E_POINTER.into()) } else { read };
            if read.is_err() || flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                // A film that breaks off ends there. But it may be the card's
                // fault.
                return if self.card.is_some() { Err(self.lost()) } else { Ok(None) };
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                // SAFETY: the reader has an output type, it only changed it.
                let new = unsafe {
                    let native = self.reader.GetNativeMediaType(VIDEO, 0);
                    native.and_then(|n| shape(&self.reader, &n, None))
                };
                let new = new.map_err(|e| self.failed(&e))?;
                // Which way up and which colours were known better before.
                let (turn, flip, colours) = (self.shape.turn, self.shape.flip, self.shape.colours);
                self.shape = Shape { turn, flip, colours, ..new };
            }
            if let Some(sample) = sample {
                let (at, shape) = (ticks::of(at, WINDOWS) - self.shift, self.shape);
                let far = self.card.as_ref().and_then(|card| -> Option<Arc<dyn Held>> {
                    let looks = (shape.colours, shape.turn, shape.flip);
                    if self.stays
                        && let Ok(there) = card.keep(&sample, shape.seen, looks)
                    {
                        return Some(Arc::new(Lies(there)));
                    }
                    let picture = card.fetch(&sample).ok()?;
                    Some(Arc::new(Far { picture, shape }))
                });
                // Or else the processor unpacked it.
                return Ok(Some((at, far.unwrap_or_else(|| Arc::new(Sample { sample, shape })))));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }
}

fn fetched(
    picture: &Fetched,
    shape: &Shape,
    look: &mut dyn FnMut(&Picture),
) -> std::result::Result<(), CommandError> {
    let rows = picture.rows as usize;
    let seen = picture.show(|all, pitch| lay(all, pitch, rows, shape).map(|p| look(&p)));
    match seen {
        Ok(Some(())) => Ok(()),
        _ => Err(trouble("damaged", Path::new("the film"), "One picture is damaged.", "")),
    }
}

impl Held for Far {
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> std::result::Result<(), CommandError> {
        fetched(&self.picture, &self.shape, look)
    }
}

impl Held for Lies {
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> std::result::Result<(), CommandError> {
        let gone = |_| trouble("damaged", Path::new("the film"), "The graphics card lost it.", "");
        let (picture, whole, ten) = self.0.fetch().map_err(gone)?;
        let [w, h] = self.0.size;
        let (colours, turn, flip) = (self.0.colours, self.0.turn, self.0.flip);
        let shape = Shape { whole, seen: [0, 0, w, h], stride: 0, ten, colours, turn, flip };
        fetched(&picture, &shape, look)
    }

    fn stays(&self) -> Option<&Stays> {
        Some(&self.0)
    }
}

impl Held for Sample {
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> std::result::Result<(), CommandError> {
        // SAFETY: the memory is as long as the lock says, and what is lent of
        // it is given back before the lock is.
        let done = unsafe {
            (|| -> Result<bool> {
                let b = self.sample.ConvertToContiguousBuffer()?;
                if let Ok(b) = b.cast::<IMF2DBuffer2>() {
                    let (mut p, mut start) = (std::ptr::null_mut(), std::ptr::null_mut());
                    let (mut pitch, mut len) = (0, 0);
                    b.Lock2DSize(
                        MF2DBuffer_LockFlags_Read,
                        &mut p,
                        &mut pitch,
                        &mut start,
                        &mut len,
                    )?;
                    let all = std::slice::from_raw_parts(start, len as usize);
                    let rows = self.shape.whole[1] as usize;
                    let seen = usize::try_from(pitch).ok();
                    let seen = seen.and_then(|p| lay(all, p, rows, &self.shape));
                    let there = seen.map(|p| look(&p)).is_some();
                    b.Unlock2D()?;
                    return Ok(there);
                }
                let (mut p, mut len) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut len))?;
                let all = std::slice::from_raw_parts(p, len as usize);
                let wide = self.shape.whole[0] * if self.shape.ten { 2 } else { 1 };
                let stride = if self.shape.stride > 0 { self.shape.stride as u32 } else { wide };
                let rows = self.shape.whole[1] as usize;
                let seen = lay(all, stride as usize, rows, &self.shape);
                let there = seen.map(|p| look(&p)).is_some();
                b.Unlock()?;
                Ok(there)
            })()
        };
        match done {
            Ok(true) => Ok(()),
            _ => Err(trouble("damaged", Path::new("the film"), "One picture is damaged.", "")),
        }
    }
}

/// The part of the memory that is seen, eight bits for each value: lent, or
/// copied where it has to be changed. The colours follow after so many rows.
fn lay<'a>(all: &'a [u8], pitch: usize, rows: usize, s: &Shape) -> Option<Picture<'a>> {
    let [x, y, w, h] = s.seen.map(|n| n as usize);
    let (wide, bytes) = (w.next_multiple_of(2), if s.ten { 2 } else { 1 });
    let colours = pitch * rows;
    let light = (all.get(y * pitch + x * bytes..)?, h);
    let two = (all.get(colours + y / 2 * pitch + x / 2 * 2 * bytes..)?, h.div_ceil(2));
    let whole = |(part, rows): (&[u8], usize)| part.len() >= (rows - 1) * pitch + wide;
    let (y, uv, stride) = if !s.ten && whole(light) && whole(two) {
        (light.0.into(), two.0.into(), pitch)
    } else {
        let copy = |(part, rows): (&[u8], usize)| -> Option<Vec<u8>> {
            let mut out = Vec::with_capacity(wide * rows);
            for r in 0..rows {
                let row = part.get(r * pitch..)?;
                // The last column of an odd width may be missing.
                let row = &row[..(wide * bytes).min(row.len())];
                if s.ten {
                    let round =
                        |v: &[u8; 2]| (u16::from_le_bytes(*v).saturating_add(128) >> 8) as u8;
                    out.extend(row.as_chunks::<2>().0.iter().map(round));
                } else {
                    out.extend_from_slice(row);
                }
                out.resize(wide * (r + 1), 128);
            }
            Some(out)
        };
        (copy(light)?.into(), copy(two)?.into(), wide)
    };
    Some(Picture {
        size: [s.seen[2], s.seen[3]],
        pixels: Pixels::Yuv { y, uv, stride, colours: s.colours },
        turn: s.turn,
        flip: s.flip,
    })
}
