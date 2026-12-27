//! Stills, and pictures that move by themselves (GIF, WebP, APNG).

use std::io::{BufRead, BufReader, Seek};
use std::path::Path;
use std::sync::Arc;

use bhippi_geom::CommandError;
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::metadata::Orientation;
use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, Limits};

use super::{By, Facts, Frames, Held, Kind, Open, Times, name_of, trouble};
use crate::picture::{Picture, Pixels};
use crate::ticks;

/// All pictures of a GIF together, at most: they are kept in memory.
const MOST: usize = 1 << 30;

/// By its name, as everywhere in Files.
pub fn is_picture(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    matches!(end.as_str(), "png" | "apng" | "jpg" | "jpeg" | "jfif" | "webp" | "gif" | "bmp")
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
    let end = all.last().map_or(0, |(at, _)| *at);
    let size = all.first().map_or([1, 1], |(_, p)| p.upright());
    let times: Vec<i64> = all.iter().map(|p| p.0).collect();
    let (rate, uneven) = super::pace(&times).unwrap_or((0.0, false));
    // The last one is shown as long as the usual one.
    let long = if rate > 0.0 { ticks::from_seconds(1.0 / rate) } else { 0 };
    let all = all.into_iter().map(|(at, p)| (at, Arc::new(Shown(p)) as Arc<dyn Held>));
    Ok(Open {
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
    })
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
