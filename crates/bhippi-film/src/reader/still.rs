//! Stills, and pictures that move by themselves (GIF, WebP, APNG). The usual
//! ones are read here. For all others the app has a reader of its own, the one
//! of the 3D viewer and Files: TIFF, Photoshop, SVG, HEIC, AVIF, HDR, EXR,
//! DDS and more. FFmpeg reads the few that are left, and whatever these two
//! cannot.

use std::io::{BufRead, BufReader, Seek};
use std::path::Path;
use std::sync::Arc;

use bhippi_formats::picture::{Look, Picture as Other, PictureError, Selection, display};
use bhippi_geom::CommandError;
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::metadata::Orientation;
use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, Limits};

use super::{By, Facts, Frames, Held, Kind, Open, Times, name_of, trouble};
use crate::picture::{Picture, Pixels};
use crate::ticks;

/// All pictures of a GIF together, at most: they are kept in memory.
const MOST: usize = 1 << 30;

/// Pictures that are lines get so many pixels on their longer side: they stay
/// sharp in 4K.
const LINES: u32 = 3_840;

/// Those only FFmpeg reads, and what it calls them.
const LEFT: [(&str, &str); 4] =
    [("jxl", "jpegxl_pipe"), ("jp2", "j2k_pipe"), ("dpx", "dpx_pipe"), ("pcx", "pcx_pipe")];
/// The same for others of which it knows more kinds than we do.
const ALSO: [(&str, &str); 14] = [
    ("jpg", "jpeg_pipe"),
    ("jpeg", "jpeg_pipe"),
    ("png", "png_pipe"),
    ("webp", "webp_pipe"),
    ("bmp", "bmp_pipe"),
    ("tif", "tiff_pipe"),
    ("tiff", "tiff_pipe"),
    ("psd", "psd_pipe"),
    ("exr", "exr_pipe"),
    ("hdr", "hdr_pipe"),
    ("dds", "dds_pipe"),
    ("qoi", "qoi_pipe"),
    ("ppm", "ppm_pipe"),
    ("pgm", "pgm_pipe"),
];

fn end_of(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn is_usual(end: &str) -> bool {
    const USUAL: [&str; 10] =
        ["png", "apng", "jpg", "jpeg", "jpe", "jfif", "webp", "gif", "bmp", "dib"];
    USUAL.contains(&end)
}

fn named(end: &str, all: &[(&str, &'static str)]) -> Option<&'static str> {
    all.iter().find(|(e, _)| *e == end).map(|(_, kind)| *kind)
}

/// By its name, as everywhere in Files.
pub fn is_picture(path: &Path) -> bool {
    bhippi_formats::picture::is_picture_file(path) || named(&end_of(path), &LEFT).is_some()
}

struct Shown(Picture<'static>);

impl Held for Shown {
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> Result<(), CommandError> {
        look(&self.0);
        Ok(())
    }
}

/// Pictures that are all in memory.
struct Row {
    all: Vec<(i64, Arc<dyn Held>)>,
    next: usize,
}

impl Frames for Row {
    fn go(&mut self, at: i64) -> Result<(), CommandError> {
        self.next = self.all.partition_point(|p| p.0 <= at).saturating_sub(1);
        Ok(())
    }

    fn next(&mut self) -> super::Shown {
        self.next += 1;
        Ok(self.all.get(self.next - 1).cloned())
    }
}

pub fn open(path: &Path) -> Result<Open, CommandError> {
    let end = end_of(path);
    let by_ffmpeg = |kind| {
        super::ffmpeg::still(path, kind).and_then(|bytes| open_other(path, "png", Some(bytes)))
    };
    if let Some(kind) = named(&end, &LEFT) {
        return by_ffmpeg(kind);
    }
    let own = if is_usual(&end) { usual(path) } else { open_other(path, &end, None) };
    own.or_else(|e| {
        let kind = named(&end, &ALSO).filter(|_| e.code != "too_large");
        kind.and_then(|kind| by_ffmpeg(kind).ok()).ok_or(e)
    })
}

/// Whatever its name says.
pub(super) fn usual(path: &Path) -> Result<Open, CommandError> {
    read(path).map_err(|e| {
        let name = name_of(path);
        match e {
            image::ImageError::Limits(_) => trouble(
                "too_large",
                path,
                format!("{name} is too large to open."),
                "Make it smaller first.",
            ),
            image::ImageError::Unsupported(_) => trouble(
                "cannot_read",
                path,
                format!("{name} is of a kind that cannot be read."),
                "Save it as PNG or JPEG.",
            ),
            _ => trouble(
                "damaged",
                path,
                format!("{name} is damaged, or not really a picture."),
                "Save it again, or use another one.",
            ),
        }
    })
}

/// One that the app's own reader of pictures knows. `bytes`: what is in it, if
/// that is not the file itself.
fn open_other(path: &Path, end: &str, bytes: Option<Vec<u8>>) -> Result<Open, CommandError> {
    let too_large = "too large";
    let read = || -> Result<(String, [u32; 2], Vec<u8>), PictureError> {
        let file = match bytes {
            Some(bytes) => Other::from_bytes(bytes, end)?,
            None => Other::open(path)?,
        };
        let about = file.info();
        if about.width as usize * about.height as usize > MOST / 4 {
            return Err(PictureError::Unsupported(too_large.into()));
        }
        let all = file.decode(Selection::default(), LINES)?;
        let pixels = display::render(&all, &Look::for_info(about));
        Ok((about.format.clone(), [all.width, all.height], pixels))
    };
    let (codec, size, pixels) = read().map_err(|e| {
        let name = name_of(path);
        let (code, message, fix) = match &e {
            PictureError::Unsupported(m) if m == too_large => {
                ("too_large", format!("{name} is too large to open."), "Make it smaller first.")
            }
            PictureError::Unsupported(_) => (
                "cannot_read",
                format!("{name} is of a kind that cannot be read."),
                "Save it as PNG or JPEG.",
            ),
            _ => (
                "damaged",
                format!("{name} is damaged, or not really a picture."),
                "Save it again, or use another one.",
            ),
        };
        trouble(code, path, message, fix)
    })?;
    let one = Picture { size, pixels: Pixels::Rgba(pixels.into()), turn: 0, flip: false };
    Ok(shown(vec![(0, one)], codec))
}

fn read(path: &Path) -> image::ImageResult<Open> {
    let file = || std::fs::File::open(path).map(BufReader::new);
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST as u64);
    let reader = ImageReader::new(file()?).with_guessed_format()?;
    let kind = reader.format();
    let moving = match kind {
        Some(ImageFormat::Gif) => frames(GifDecoder::new(file()?)?, limits.clone())?,
        Some(ImageFormat::WebP) => {
            let d = WebPDecoder::new(file()?)?;
            if d.has_animation() { frames(d, limits.clone())? } else { Vec::new() }
        }
        Some(ImageFormat::Png) => {
            let d = PngDecoder::with_limits(file()?, limits.clone())?;
            if d.is_apng()? { frames(d.apng()?, limits.clone())? } else { Vec::new() }
        }
        _ => Vec::new(),
    };
    let codec = match kind {
        Some(ImageFormat::Jpeg) => "JPEG".into(),
        Some(ImageFormat::WebP) => "WebP".into(),
        Some(k) => k.extensions_str().first().map_or_else(String::new, |e| e.to_uppercase()),
        None => String::new(),
    };
    let all = if moving.len() > 1 { moving } else { vec![(0, one(reader, limits)?)] };
    Ok(shown(all, codec))
}

/// Pictures with their times, as everybody else reads films.
fn shown(all: Vec<(i64, Picture<'static>)>, codec: String) -> Open {
    let end = all.last().map_or(0, |(at, _)| *at);
    let size = all.first().map_or([1, 1], |(_, p)| p.upright());
    let times: Vec<i64> = all.iter().map(|p| p.0).collect();
    let (rate, uneven) = super::pace(&times).unwrap_or((0.0, false));
    // The last one is shown as long as the usual one.
    let long = if rate > 0.0 { ticks::from_seconds(1.0 / rate) } else { 0 };
    let all = all.into_iter().map(|(at, p)| (at, Arc::new(Shown(p)) as Arc<dyn Held>));
    Open {
        facts: Facts {
            kind: if times.len() > 1 { Kind::Film } else { Kind::Still },
            size,
            rate,
            uneven,
            pictures: Some(times.len() as u32),
            end: end + long,
            codec,
            bits: 8,
            sound: None,
            by: By::Bhippi,
        },
        frames: Box::new(Row { all: all.collect(), next: 0 }),
        times: Some(Times { keys: (0..times.len() as u32).collect(), at: times }),
    }
}

/// One picture, held upright as its camera noted.
fn one(
    reader: ImageReader<impl BufRead + Seek>,
    limits: Limits,
) -> image::ImageResult<Picture<'static>> {
    let mut decoder = reader.into_decoder()?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    decoder.set_limits(limits)?;
    let all = image::DynamicImage::from_decoder(decoder)?.into_rgba8();
    let (turn, flip) = match turned {
        Orientation::NoTransforms => (0, false),
        Orientation::Rotate90 => (1, false),
        Orientation::Rotate180 => (2, false),
        Orientation::Rotate270 => (3, false),
        Orientation::FlipHorizontal => (0, true),
        Orientation::FlipVertical => (2, true),
        Orientation::Rotate90FlipH => (3, true),
        Orientation::Rotate270FlipH => (1, true),
    };
    let size = all.dimensions().into();
    Ok(Picture { size, pixels: Pixels::Rgba(all.into_raw().into()), turn, flip })
}

fn frames<'a>(
    decoder: impl AnimationDecoder<'a>,
    _: Limits,
) -> image::ImageResult<Vec<(i64, Picture<'static>)>> {
    let (mut all, mut at, mut size) = (Vec::new(), 0, 0);
    for f in decoder.into_frames() {
        // Cut short: what is there is shown.
        let Ok(f) = f else { break };
        let (ms, per) = f.delay().numer_denom_ms();
        let picture = f.into_buffer();
        size += picture.len();
        if size > MOST {
            break;
        }
        let size = picture.dimensions().into();
        let pixels = Pixels::Rgba(picture.into_raw().into());
        all.push((at, Picture { size, pixels, turn: 0, flip: false }));
        // Browsers show "as fast as you can" ten times a second.
        let long = f64::from(ms) / f64::from(per.max(1)) / 1000.0;
        at += ticks::from_seconds(if long < 0.011 { 0.1 } else { long });
    }
    Ok(all)
}
