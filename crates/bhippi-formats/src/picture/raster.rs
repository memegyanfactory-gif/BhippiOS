//! The everyday formats through the `image` crate: PNG (16-bit, APNG), JPEG
//! (CMYK, EXIF rotation), GIF and WebP (animated), BMP, ICO/CUR (every
//! size), TGA, QOI, PNM, Radiance HDR's sibling formats; TIFF pages through
//! the `tiff` crate.

use std::io::Cursor;

use image::{
    AnimationDecoder, DynamicImage, ExtendedColorType, ImageDecoder, ImageFormat, ImageReader,
    Limits,
};

use super::{Frame, Info, PictureError, Pixels, Surface, damaged, unsupported};

fn format_name(f: ImageFormat) -> &'static str {
    match f {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Gif => "GIF",
        ImageFormat::WebP => "WebP",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tga => "TGA",
        ImageFormat::Qoi => "QOI",
        ImageFormat::Pnm => "PNM",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Hdr => "Radiance HDR",
        _ => "Image",
    }
}

fn reader(bytes: &[u8], f: ImageFormat) -> ImageReader<Cursor<&[u8]>> {
    let mut r = ImageReader::with_format(Cursor::new(bytes), f);
    // The worker process is held to the load limit; the decoder's own
    // 512 MB cap would refuse big but good files.
    r.limits(Limits::no_limits());
    r
}

fn image_error(e: image::ImageError) -> PictureError {
    match e {
        image::ImageError::Unsupported(u) => unsupported(u),
        image::ImageError::Limits(l) => PictureError::Damaged(format!("It is too big: {l}")),
        image::ImageError::IoError(io) => damaged(format!("it ends too soon ({io})")),
        other => damaged(other),
    }
}

/// Channel and depth words for a colour type.
pub(super) fn describe(info: &mut Info, ct: ExtendedColorType, has_alpha: bool) {
    use ExtendedColorType as E;
    let channels = ct.channel_count().max(1);
    let bits = ct.bits_per_pixel() / u16::from(channels);
    info.channels = match (ct, channels) {
        (E::Cmyk8 | E::Cmyk16, _) => "CMYK".into(),
        (E::Unknown(_), _) => "Indexed".into(),
        (_, 1) => "Grey".into(),
        (_, 2) => "Grey + alpha".into(),
        (_, 3) => "RGB".into(),
        _ => "RGBA".into(),
    };
    info.bit_depth = match ct {
        E::Rgb32F | E::Rgba32F => "32-bit float".into(),
        E::Unknown(b) => format!("{b}-bit palette"),
        _ => format!("{bits}-bit"),
    };
    if matches!(ct, E::Cmyk8 | E::Cmyk16) {
        info.colour_space = "CMYK (shown as sRGB)".into();
    }
    info.has_alpha = has_alpha;
}

pub(super) fn info(bytes: &[u8], f: ImageFormat) -> Result<Info, PictureError> {
    let mut decoder = reader(bytes, f).into_decoder().map_err(image_error)?;
    let (mut w, mut h) = decoder.dimensions();
    let mut info = Info::still(format_name(f), w, h);
    describe(&mut info, decoder.original_color_type(), decoder.color_type().has_alpha());
    if let Ok(o) = decoder.orientation()
        && o != image::metadata::Orientation::NoTransforms
    {
        use image::metadata::Orientation as O;
        if matches!(o, O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH) {
            std::mem::swap(&mut w, &mut h);
            (info.width, info.height) = (w, h);
        }
        info.notes.push("Turned upright by its EXIF tag".into());
    }
    if decoder.icc_profile().ok().flatten().is_some() && info.colour_space == "sRGB" {
        info.colour_space = "sRGB (ICC profile)".into();
    }
    info.frames = match f {
        ImageFormat::Png => apng_frames(bytes),
        ImageFormat::Gif => gif_frames(bytes),
        ImageFormat::WebP => webp_frames(bytes),
        _ => 1,
    }
    .max(1);
    if f == ImageFormat::Png && info.frames > 1 {
        info.format = "APNG".into();
    }
    if f == ImageFormat::Hdr {
        info.hdr = true;
        info.colour_space = "Linear".into();
    }
    Ok(info)
}

/// Pixels of a decoded image in our form.
pub(super) fn surface_of(img: DynamicImage) -> Surface {
    let (width, height) = (img.width(), img.height());
    let pixels = match img {
        DynamicImage::ImageRgba8(b) => Pixels::Rgba8(b.into_raw()),
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_) => Pixels::Rgba16(img.to_rgba16().into_raw()),
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => {
            Pixels::RgbaF32(img.to_rgba32f().into_raw())
        }
        other => Pixels::Rgba8(other.to_rgba8().into_raw()),
    };
    Surface { width, height, pixels }
}

pub(super) fn decode(bytes: &[u8], f: ImageFormat) -> Result<Surface, PictureError> {
    let mut decoder = reader(bytes, f).into_decoder().map_err(image_error)?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(surface_of(img))
}

/// Every frame of a GIF, APNG or animated WebP, composited, shrunk.
pub(super) fn frames(
    bytes: &[u8],
    f: ImageFormat,
    max_side: u32,
) -> Result<Vec<Frame>, PictureError> {
    let cursor = Cursor::new(bytes);
    let frames = match f {
        ImageFormat::Gif => {
            image::codecs::gif::GifDecoder::new(cursor).map_err(image_error)?.into_frames()
        }
        ImageFormat::Png => image::codecs::png::PngDecoder::new(cursor)
            .and_then(|d| d.apng())
            .map_err(image_error)?
            .into_frames(),
        ImageFormat::WebP => {
            image::codecs::webp::WebPDecoder::new(cursor).map_err(image_error)?.into_frames()
        }
        _ => return Err(unsupported("animation in this format")),
    };
    let mut out = Vec::new();
    for frame in frames {
        let frame = match frame {
            Ok(f) => f,
            // A damaged tail: keep the frames that decoded.
            Err(_) if !out.is_empty() => break,
            Err(e) => return Err(image_error(e)),
        };
        let (n, d) = frame.delay().numer_denom_ms();
        // Browsers show 0–10 ms frame delays at 100 ms.
        let mut delay_ms = n.checked_div(d).unwrap_or(100);
        if delay_ms <= 10 {
            delay_ms = 100;
        }
        let buf = frame.into_buffer();
        let surface = Surface::rgba8(buf.width(), buf.height(), buf.into_raw());
        out.push(Frame { surface: surface.fit_within(max_side), delay_ms });
    }
    if out.is_empty() {
        return Err(damaged("the animation has no frames"));
    }
    Ok(out)
}

/// APNG frame count from its `acTL` chunk (1 for a still PNG).
fn apng_frames(bytes: &[u8]) -> u32 {
    let mut at = 8;
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4")) as usize;
        let kind = &bytes[at + 4..at + 8];
        if kind == b"acTL" && at + 12 <= bytes.len() {
            return u32::from_be_bytes(bytes[at + 8..at + 12].try_into().expect("4"));
        }
        if kind == b"IDAT" {
            break;
        }
        at = at.saturating_add(12 + len);
    }
    1
}

/// Animated WebP frame count (its `ANMF` chunks).
fn webp_frames(bytes: &[u8]) -> u32 {
    let mut at = 12;
    let mut n = 0;
    while at + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("4")) as usize;
        if &bytes[at..at + 4] == b"ANMF" {
            n += 1;
        }
        at = at.saturating_add(8 + len + (len & 1));
    }
    n
}

/// GIF frame count, by walking its blocks (no pixels decoded).
fn gif_frames(b: &[u8]) -> u32 {
    let skip_table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
    let sub_blocks = |mut at: usize| {
        while at < b.len() && b[at] != 0 {
            at += 1 + b[at] as usize;
        }
        at + 1
    };
    if b.len() < 13 {
        return 1;
    }
    let mut at = 13 + skip_table(b[10]);
    let mut n = 0;
    while at < b.len() {
        match b[at] {
            0x2c if at + 10 <= b.len() => {
                n += 1;
                at = sub_blocks(at + 10 + skip_table(b[at + 9]) + 1);
            }
            0x21 => at = sub_blocks(at + 2),
            _ => break,
        }
    }
    n.max(1)
}

// --- ICO and CUR: every size in the file is a part ---

struct IcoEntry {
    width: u32,
    height: u32,
    bits: u16,
    offset: usize,
    len: usize,
}

fn ico_entries(b: &[u8]) -> Result<Vec<IcoEntry>, PictureError> {
    if b.len() < 6 {
        return Err(damaged("the icon header is cut short"));
    }
    let count = u16::from_le_bytes([b[4], b[5]]) as usize;
    let mut out = Vec::new();
    for i in 0..count {
        let e = 6 + i * 16;
        let Some(d) = b.get(e..e + 16) else { return Err(damaged("the icon list is cut short")) };
        let side = |v: u8| if v == 0 { 256 } else { u32::from(v) };
        let offset = u32::from_le_bytes(d[12..16].try_into().expect("4")) as usize;
        let len = u32::from_le_bytes(d[8..12].try_into().expect("4")) as usize;
        if offset.checked_add(len).is_none_or(|end| end > b.len()) {
            return Err(damaged("an icon image lies past the end of the file"));
        }
        // An embedded PNG knows its real size (256 may be bigger).
        let (mut width, mut height) = (side(d[0]), side(d[1]));
        let data = &b[offset..offset + len];
        if data.starts_with(b"\x89PNG") && data.len() >= 24 {
            width = u32::from_be_bytes(data[16..20].try_into().expect("4"));
            height = u32::from_be_bytes(data[20..24].try_into().expect("4"));
        }
        out.push(IcoEntry { width, height, bits: u16::from_le_bytes([d[6], d[7]]), offset, len });
    }
    if out.is_empty() {
        return Err(damaged("the icon holds no images"));
    }
    Ok(out)
}

/// The order parts are offered in: biggest first.
fn ico_order(entries: &[IcoEntry]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|&i| {
        std::cmp::Reverse((entries[i].width * entries[i].height, entries[i].bits))
    });
    order
}

pub(super) fn ico_info(b: &[u8]) -> Result<Info, PictureError> {
    let entries = ico_entries(b)?;
    let order = ico_order(&entries);
    let first = &entries[order[0]];
    let format = if b[2] == 2 { "CUR (cursor)" } else { "ICO" };
    let mut info = Info::still(format, first.width, first.height);
    info.has_alpha = true;
    info.part_label = "Size".into();
    if entries.len() > 1 {
        info.parts = order
            .iter()
            .map(|&i| {
                let e = &entries[i];
                let bits = if e.bits > 0 { format!(", {}-bit", e.bits) } else { String::new() };
                format!("{} \u{00d7} {}{bits}", e.width, e.height)
            })
            .collect();
    }
    Ok(info)
}

pub(super) fn ico_entry(b: &[u8], part: u32) -> Result<Surface, PictureError> {
    let entries = ico_entries(b)?;
    let order = ico_order(&entries);
    let e = &entries[*order.get(part as usize).unwrap_or(&order[0])];
    let data = &b[e.offset..e.offset + e.len];
    if data.starts_with(b"\x89PNG") {
        return decode(data, ImageFormat::Png);
    }
    // A one-entry icon around this image, for the BMP-in-ICO decoder.
    let mut one = vec![0, 0, 1, 0, 1, 0];
    let side = |v: u32| if v >= 256 { 0 } else { v as u8 };
    one.extend_from_slice(&[side(e.width), side(e.height), 0, 0, 1, 0]);
    one.extend_from_slice(&e.bits.to_le_bytes());
    one.extend_from_slice(&(e.len as u32).to_le_bytes());
    one.extend_from_slice(&22u32.to_le_bytes());
    one.extend_from_slice(data);
    decode(&one, ImageFormat::Ico)
}

// --- TIFF: every page is a part ---

fn tiff_decoder(b: &[u8]) -> Result<tiff::decoder::Decoder<Cursor<&[u8]>>, PictureError> {
    tiff::decoder::Decoder::new(Cursor::new(b))
        .map(|d| d.with_limits(tiff::decoder::Limits::unlimited()))
        .map_err(damaged)
}

pub(super) fn tiff_info(b: &[u8]) -> Result<Info, PictureError> {
    // Page one through `image` (its colour handling), the page count here.
    let mut info = match info(b, ImageFormat::Tiff) {
        Ok(i) => i,
        Err(_) => {
            let mut d = tiff_decoder(b)?;
            let (w, h) = d.dimensions().map_err(damaged)?;
            let mut i = Info::still("TIFF", w, h);
            if let Ok(ct) = d.colortype() {
                i.channels = format!("{ct:?}");
            }
            i
        }
    };
    let mut d = tiff_decoder(b)?;
    let mut pages = 1;
    while d.more_images() && d.next_image().is_ok() {
        pages += 1;
    }
    if pages > 1 {
        info.part_label = "Page".into();
        info.parts = (1..=pages).map(|p| format!("Page {p}")).collect();
    }
    Ok(info)
}

pub(super) fn tiff_page(b: &[u8], page: u32) -> Result<Surface, PictureError> {
    if page == 0
        && let Ok(s) = decode(b, ImageFormat::Tiff)
    {
        return Ok(s);
    }
    use tiff::ColorType as C;
    use tiff::decoder::DecodingResult as R;
    let mut d = tiff_decoder(b)?;
    d.seek_to_image(page as usize).map_err(damaged)?;
    let (w, h) = d.dimensions().map_err(damaged)?;
    let ct = d.colortype().map_err(damaged)?;
    let data = d.read_image().map_err(damaged)?;
    let samples: Vec<f32> = match data {
        R::U8(v) => v.into_iter().map(|x| f32::from(x) / 255.0).collect(),
        R::U16(v) => v.into_iter().map(|x| f32::from(x) / 65535.0).collect(),
        R::U32(v) => v.into_iter().map(|x| x as f32 / u32::MAX as f32).collect(),
        R::F16(v) => v.into_iter().map(f32::from).collect(),
        R::F32(v) => v,
        R::F64(v) => v.into_iter().map(|x| x as f32).collect(),
        _ => return Err(unsupported("this TIFF sample type")),
    };
    let float = matches!(ct, C::RGB(32) | C::RGBA(32) | C::Gray(32)) && !samples.is_empty();
    let n = (w * h) as usize;
    let per = samples.len() / n.max(1);
    let mut out = vec![0f32; n * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let s = &samples[i * per..(i + 1) * per];
        let rgba = match (ct, per) {
            (C::CMYK(_), 4..) => {
                let k = 1.0 - s[3];
                [(1.0 - s[0]) * k, (1.0 - s[1]) * k, (1.0 - s[2]) * k, 1.0]
            }
            (_, 1) => [s[0], s[0], s[0], 1.0],
            (_, 2) => [s[0], s[0], s[0], s[1]],
            (_, 3) => [s[0], s[1], s[2], 1.0],
            (_, 4..) => [s[0], s[1], s[2], s[3]],
            _ => return Err(unsupported("this TIFF colour layout")),
        };
        px.copy_from_slice(&rgba);
    }
    let pixels = if float {
        Pixels::RgbaF32(out)
    } else {
        Pixels::Rgba16(
            out.iter().map(|v| (v * 65535.0).round().clamp(0.0, 65535.0) as u16).collect(),
        )
    };
    Ok(Surface { width: w, height: h, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_frames_are_counted_without_decoding() {
        // Header, 1×1 canvas, no global table, two image descriptors.
        let mut g = b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec();
        for _ in 0..2 {
            g.extend_from_slice(&[0x21, 0xf9, 4, 0, 10, 0, 0, 0]);
            g.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0]);
        }
        g.push(0x3b);
        assert_eq!(gif_frames(&g), 2);
    }
}
