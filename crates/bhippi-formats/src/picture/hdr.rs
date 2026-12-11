//! HDR pictures: OpenEXR (half and float, every layer of every part),
//! Radiance HDR and our baked `.bhdr` lighting files. All decode to
//! linear-light floats.

use std::io::Cursor;

use super::{Info, PictureError, Pixels, Surface, damaged, unsupported};

/// One selectable EXR image: a part (header), and a channel-name prefix in
/// it ("" for the plain R, G, B, A; "diffuse" for "diffuse.R" …).
struct ExrGroup {
    header: usize,
    prefix: String,
    label: String,
}

fn prefix_of(name: &str) -> &str {
    name.rfind('.').map_or("", |at| &name[..at])
}

fn suffix_of(name: &str) -> &str {
    name.rfind('.').map_or(name, |at| &name[at + 1..])
}

fn exr_groups(meta: &exr::meta::MetaData) -> Vec<ExrGroup> {
    let mut out: Vec<ExrGroup> = Vec::new();
    for (h, header) in meta.headers.iter().enumerate() {
        let part = header.own_attributes.layer_name.as_ref().map(|t| t.to_string());
        let mut prefixes: Vec<String> = Vec::new();
        for c in &header.channels.list {
            let p = prefix_of(&c.name.to_string()).to_string();
            if !prefixes.contains(&p) {
                prefixes.push(p);
            }
        }
        for prefix in prefixes {
            let channels: Vec<String> = header
                .channels
                .list
                .iter()
                .map(|c| c.name.to_string())
                .filter(|n| prefix_of(n) == prefix)
                .map(|n| suffix_of(&n).to_string())
                .collect();
            let name = match (&part, prefix.is_empty()) {
                (Some(p), true) => p.clone(),
                (Some(p), false) => format!("{p} \u{203a} {prefix}"),
                (None, true) => "Main".to_string(),
                (None, false) => prefix.clone(),
            };
            out.push(ExrGroup {
                header: h,
                prefix,
                label: format!("{name} ({})", channels.join("")),
            });
        }
    }
    // The plain RGBA first, as most viewers open it.
    out.sort_by_key(|g| (!g.prefix.is_empty(), g.header));
    out
}

fn exr_meta(b: &[u8]) -> Result<exr::meta::MetaData, PictureError> {
    exr::meta::MetaData::read_from_buffered(Cursor::new(b), false).map_err(exr_error)
}

fn exr_error(e: exr::error::Error) -> PictureError {
    match e {
        exr::error::Error::NotSupported(what) => unsupported(format!("EXR {what}")),
        other => damaged(other),
    }
}

pub(super) fn exr_info(b: &[u8]) -> Result<Info, PictureError> {
    use exr::meta::attribute::SampleType;
    let meta = exr_meta(b)?;
    let groups = exr_groups(&meta);
    let first = meta.headers.first().ok_or_else(|| damaged("the EXR has no parts"))?;
    if meta.headers.iter().all(|h| h.deep) {
        return Err(unsupported("deep EXR data"));
    }
    let g = &groups[0];
    let header = &meta.headers[g.header];
    let mut info =
        Info::still("OpenEXR", header.layer_size.x() as u32, header.layer_size.y() as u32);
    info.hdr = true;
    info.colour_space = "Linear".into();
    info.codec = Some(format!("{:?}", first.compression));
    let types: Vec<SampleType> = header
        .channels
        .list
        .iter()
        .filter(|c| prefix_of(&c.name.to_string()) == g.prefix)
        .map(|c| c.sample_type)
        .collect();
    info.bit_depth = if types.iter().all(|t| *t == SampleType::F16) {
        "16-bit half float".into()
    } else if types.iter().all(|t| *t == SampleType::F32) {
        "32-bit float".into()
    } else {
        "Mixed (half, float, integer)".into()
    };
    let names: Vec<String> = header
        .channels
        .list
        .iter()
        .map(|c| c.name.to_string())
        .filter(|n| prefix_of(n) == g.prefix)
        .map(|n| suffix_of(&n).to_string())
        .collect();
    info.channels = names.join(", ");
    info.has_alpha = names.iter().any(|n| n.eq_ignore_ascii_case("a"));
    if let exr::meta::BlockDescription::Tiles(t) = &header.blocks
        && t.level_mode != exr::meta::attribute::LevelMode::Singular
    {
        info.notes.push("Has smaller resolution levels (the full size is shown)".into());
    }
    if meta.headers.len() > 1 {
        info.notes.push(format!("{} parts", meta.headers.len()));
    }
    info.part_label = "Layer".into();
    if groups.len() > 1 {
        info.parts = groups.iter().map(|g| g.label.clone()).collect();
    }
    Ok(info)
}

pub(super) fn exr_decode(b: &[u8], part: u32) -> Result<Surface, PictureError> {
    use exr::prelude::*;
    let meta = exr_meta(b)?;
    let groups = exr_groups(&meta);
    let g = groups.get(part as usize).or(groups.first()).ok_or_else(|| damaged("no layers"))?;
    let image = read()
        .no_deep_data()
        .largest_resolution_level()
        .all_channels()
        .all_layers()
        .all_attributes()
        .non_parallel()
        .from_buffered(Cursor::new(b))
        .map_err(exr_error)?;
    let layer = image.layer_data.get(g.header).ok_or_else(|| damaged("a part is missing"))?;
    let (w, h) = (layer.size.x(), layer.size.y());
    let n = w * h;
    let samples = |data: &FlatSamples| -> Vec<f32> {
        match data {
            FlatSamples::F16(v) => v.iter().map(|x| x.to_f32()).collect(),
            FlatSamples::F32(v) => v.clone(),
            FlatSamples::U32(v) => v.iter().map(|x| *x as f32).collect(),
        }
    };
    let mut slots: [Option<Vec<f32>>; 4] = Default::default();
    let mut others: Vec<Vec<f32>> = Vec::new();
    for c in &layer.channel_data.list {
        let name = c.name.to_string();
        if prefix_of(&name) != g.prefix {
            continue;
        }
        let v = samples(&c.sample_data);
        if v.len() < n {
            return Err(damaged("a channel is cut short"));
        }
        let slot = match suffix_of(&name).to_ascii_lowercase().as_str() {
            "r" | "red" => Some(0),
            "g" | "green" => Some(1),
            "b" | "blue" => Some(2),
            "a" | "alpha" => Some(3),
            "y" => {
                // Luminance: grey unless colour comes too.
                if slots[0].is_none() {
                    slots[0] = Some(v.clone());
                    slots[1] = Some(v.clone());
                    slots[2] = Some(v.clone());
                }
                None
            }
            _ => {
                others.push(v.clone());
                None
            }
        };
        if let Some(s) = slot {
            slots[s] = Some(v);
        }
    }
    // A layer of other channels (depth, motion): the first as grey, or the
    // first two as red and green.
    if slots[..3].iter().all(Option::is_none) {
        match others.len() {
            0 => return Err(damaged("the layer has no channels")),
            1 => {
                slots[0] = Some(others[0].clone());
                slots[1] = Some(others[0].clone());
                slots[2] = Some(others.remove(0));
            }
            _ => {
                slots[0] = Some(others[0].clone());
                slots[1] = Some(others[1].clone());
                if let Some(third) = others.get(2) {
                    slots[2] = Some(third.clone());
                }
            }
        }
    }
    let mut out = vec![0f32; n * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        for c in 0..3 {
            px[c] = slots[c].as_ref().map_or(0.0, |v| v[i]);
        }
        px[3] = slots[3].as_ref().map_or(1.0, |v| v[i]);
    }
    Ok(Surface { width: w as u32, height: h as u32, pixels: Pixels::RgbaF32(out) })
}

pub(super) fn radiance_info(b: &[u8]) -> Result<Info, PictureError> {
    let mut info = super::raster::info(b, image::ImageFormat::Hdr)?;
    info.format = "Radiance HDR".into();
    info.codec = Some("RGBE".into());
    info.bit_depth = "32-bit float (shared exponent)".into();
    info.channels = "RGB".into();
    Ok(info)
}

pub(super) fn radiance_decode(b: &[u8]) -> Result<Surface, PictureError> {
    super::raster::decode(b, image::ImageFormat::Hdr)
}

pub(super) fn bhdr_info(b: &[u8]) -> Result<Info, PictureError> {
    if b.len() < 12 {
        return Err(damaged("the header is cut short"));
    }
    let w = u32::from_le_bytes(b[4..8].try_into().expect("4"));
    let h = u32::from_le_bytes(b[8..12].try_into().expect("4"));
    let mut info = Info::still("Bhippi HDRI (.bhdr)", w, h);
    info.codec = Some("RGBE".into());
    info.hdr = true;
    info.colour_space = "Linear".into();
    info.bit_depth = "32-bit float (shared exponent)".into();
    info.channels = "RGB".into();
    info.notes.push("Studio lighting baked for the 3D viewer".into());
    Ok(info)
}

pub(super) fn bhdr_decode(b: &[u8]) -> Result<Surface, PictureError> {
    let e = crate::hdri::decode_baked(b).map_err(damaged)?;
    let pixels = e.rgb.iter().flat_map(|p| [p[0], p[1], p[2], 1.0]).collect();
    Ok(Surface { width: e.width as u32, height: e.height as u32, pixels: Pixels::RgbaF32(pixels) })
}
