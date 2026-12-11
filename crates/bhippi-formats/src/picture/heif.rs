//! HEIF-family photos, pure Rust: AVIF through `avif-rust` (its own AV1
//! decoder) and HEIC through `zune-heic` (its own HEVC decoder).

use super::{Info, PictureError, Pixels, Surface, damaged, unsupported};

fn avif_error(e: avif_rust::DecoderError) -> PictureError {
    let text = e.to_string();
    if text.to_ascii_lowercase().contains("unsupported") {
        unsupported(format!("this AVIF ({text})"))
    } else {
        damaged(text)
    }
}

pub(super) fn avif_info(b: &[u8]) -> Result<Info, PictureError> {
    let parsed = avif_rust::container::parse_avif(b).map_err(avif_error)?;
    let (w, h) = (parsed.width.unwrap_or(0), parsed.height.unwrap_or(0));
    if w == 0 || h == 0 {
        return Err(damaged("the AVIF has no image size"));
    }
    let mut info = Info::still("AVIF", w, h);
    info.codec = Some("AV1".into());
    let bits = parsed
        .pixel_information
        .as_ref()
        .and_then(|p| p.bits_per_channel.first().copied())
        .unwrap_or(8);
    info.bit_depth = format!("{bits}-bit");
    info.has_alpha = !parsed.alpha_auxiliary_items.is_empty();
    info.channels = if info.has_alpha { "RGBA" } else { "RGB" }.into();
    Ok(info)
}

pub(super) fn avif_decode(b: &[u8]) -> Result<Surface, PictureError> {
    let frame = avif_rust::decode_frame_bytes(b).map_err(avif_error)?;
    if frame.bit_depth > 8 {
        let img = frame.to_rgba16().map_err(avif_error)?;
        return Ok(Surface {
            width: img.width as u32,
            height: img.height as u32,
            pixels: Pixels::Rgba16(img.rgba),
        });
    }
    let img = frame.to_rgba8().map_err(avif_error)?;
    Ok(Surface::rgba8(img.width as u32, img.height as u32, img.rgba))
}

fn heic_error(e: zune_heic::HeicErrors) -> PictureError {
    let text = format!("{e:?}");
    if text.to_ascii_lowercase().contains("unsupported") {
        unsupported(format!("this HEIC ({text})"))
    } else {
        damaged(text)
    }
}

fn heic_decoder(
    b: &[u8],
) -> zune_heic::HeifDecoder<zune_heic::zune_core::bytestream::ZCursor<&[u8]>> {
    zune_heic::HeifDecoder::new(zune_heic::zune_core::bytestream::ZCursor::new(b))
}

pub(super) fn heic_info(b: &[u8]) -> Result<Info, PictureError> {
    let mut d = heic_decoder(b);
    d.decode_headers().map_err(heic_error)?;
    let (w, h) = (d.width().unwrap_or(0) as u32, d.height().unwrap_or(0) as u32);
    let mut info = Info::still("HEIC", w, h);
    info.codec = Some("HEVC".into());
    use zune_heic::zune_core::colorspace::ColorSpace as C;
    let cs = d.colorspace();
    info.has_alpha = matches!(cs, Some(C::RGBA | C::LumaA));
    info.channels = match cs {
        Some(C::Luma) => "Grey",
        Some(C::LumaA) => "Grey + alpha",
        Some(C::RGBA) => "RGBA",
        _ => "RGB",
    }
    .into();
    Ok(info)
}

pub(super) fn heic_decode(b: &[u8]) -> Result<Surface, PictureError> {
    use zune_heic::zune_core::colorspace::ColorSpace as C;
    let mut d = heic_decoder(b);
    let px = d.decode().map_err(heic_error)?;
    let (w, h) = (d.width().unwrap_or(0), d.height().unwrap_or(0));
    let cs = d.colorspace().ok_or_else(|| damaged("no colour layout"))?;
    let n = w * h;
    let per = cs.num_components();
    if per == 0 || px.len() < n * per {
        return Err(damaged("the HEIC pixels are cut short"));
    }
    let mut out = vec![0u8; n * 4];
    for (i, o) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let s = &px[i * per..i * per + per];
        let rgba = match cs {
            C::RGB => [s[0], s[1], s[2], 255],
            C::RGBA => [s[0], s[1], s[2], s[3]],
            C::Luma => [s[0], s[0], s[0], 255],
            C::LumaA => [s[0], s[0], s[0], s[1]],
            C::BGR => [s[2], s[1], s[0], 255],
            C::BGRA => [s[2], s[1], s[0], s[3]],
            other => return Err(unsupported(format!("HEIC colour layout {other:?}"))),
        };
        o.copy_from_slice(&rgba);
    }
    Ok(Surface::rgba8(w as u32, h as u32, out))
}
