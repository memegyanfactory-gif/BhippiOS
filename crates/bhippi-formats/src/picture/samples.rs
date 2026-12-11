//! Sample pictures made in code, for the smoke run's viewer screens
//! (UI fixes U14.6): a transparent PNG, an animated GIF, an HDR EXR with
//! several layers, a cube-map DDS with mips, an SVG and a damaged file.

use std::io::Cursor;

/// (file name, bytes) of every sample.
pub fn all() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("sunset.png", png()),
        ("spinner.gif", gif()),
        ("studio.exr", exr()),
        ("skybox.dds", dds_cube()),
        ("badge.svg", svg().into_bytes()),
        ("broken.png", damaged()),
        ("odd.dds", unsupported()),
    ]
}

fn encode(img: image::DynamicImage, f: image::ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let _ = img.write_to(&mut out, f);
    out.into_inner()
}

/// 480×320: a warm gradient sky, a sun, and a fade to transparent at the
/// bottom (the checkerboard shows through).
pub fn png() -> Vec<u8> {
    let (w, h) = (480u32, 320u32);
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        let t = y as f32 / h as f32;
        let (dx, dy) = (x as f32 - 330.0, y as f32 - 120.0);
        let sun = (1.0 - ((dx * dx + dy * dy).sqrt() / 46.0)).clamp(0.0, 1.0);
        let r = 255.0 * (0.98 - 0.25 * t) + 0.0 * sun;
        let g = 255.0 * (0.55 - 0.35 * t) + 120.0 * sun;
        let b = 255.0 * (0.35 + 0.35 * t) * (1.0 - sun) + 60.0 * sun;
        let a = if t > 0.7 { 255.0 * (1.0 - (t - 0.7) / 0.3) } else { 255.0 };
        image::Rgba([r.min(255.0) as u8, g.min(255.0) as u8, b.min(255.0) as u8, a as u8])
    });
    encode(image::DynamicImage::ImageRgba8(img), image::ImageFormat::Png)
}

/// 12 frames of a dot going round, 80 ms each.
pub fn gif() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        let _ = enc.set_repeat(image::codecs::gif::Repeat::Infinite);
        for f in 0..12 {
            let angle = f as f32 / 12.0 * std::f32::consts::TAU;
            let (cx, cy) = (64.0 + 40.0 * angle.cos(), 64.0 + 40.0 * angle.sin());
            let img = image::RgbaImage::from_fn(128, 128, |x, y| {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if d < 14.0 {
                    image::Rgba([59, 228, 122, 255])
                } else {
                    image::Rgba([30, 32, 38, 255])
                }
            });
            let frame =
                image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(80, 1));
            let _ = enc.encode_frame(frame);
        }
    }
    out
}

/// 256×128 HDR: a sky up to 6.0 and a bright lamp up to 40, with a
/// "diffuse" and a "depth" layer beside the main one.
pub fn exr() -> Vec<u8> {
    use exr::prelude::*;
    let (w, h) = (256usize, 128usize);
    let mut r = vec![0f32; w * h];
    let mut g = vec![0f32; w * h];
    let mut b = vec![0f32; w * h];
    let mut depth = vec![0f32; w * h];
    let mut diffuse = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let t = 1.0 - y as f32 / h as f32;
            let (dx, dy) = (x as f32 - 180.0, y as f32 - 40.0);
            let lamp = (-(dx * dx + dy * dy) / 200.0).exp() * 40.0;
            r[i] = 0.4 + 2.0 * t * t + lamp;
            g[i] = 0.6 + 3.0 * t * t + lamp * 0.9;
            b[i] = 1.0 + 5.0 * t * t + lamp * 0.7;
            depth[i] = x as f32 / w as f32;
            diffuse[i] = 0.18 + 0.5 * ((x / 16 + y / 16) % 2) as f32;
        }
    }
    let ch = |name: &str, v: &Vec<f32>| {
        AnyChannel::new(name, FlatSamples::F16(v.iter().map(|x| f16::from_f32(*x)).collect()))
    };
    let main = Layer::new(
        (w, h),
        LayerAttributes::default(),
        Encoding::FAST_LOSSLESS,
        AnyChannels::sort(
            vec![
                ch("R", &r),
                ch("G", &g),
                ch("B", &b),
                ch("diffuse.R", &diffuse),
                ch("diffuse.G", &diffuse),
                ch("diffuse.B", &diffuse),
                AnyChannel::new("depth.Z", FlatSamples::F32(depth)),
            ]
            .into(),
        ),
    );
    let image = Image::from_layer(main);
    let mut out = Cursor::new(Vec::new());
    let _ = image.write().to_buffered(&mut out);
    out.into_inner()
}

/// A 64×64 RGBA8 cube map with its 7 mips: each face its own colour and a
/// grid, each mip a little darker.
pub fn dds_cube() -> Vec<u8> {
    let side = 64u32;
    let mips = 7u32;
    let mut b = vec![0u8; 128];
    b[..4].copy_from_slice(b"DDS ");
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut b, 4, 124);
    put(&mut b, 8, 0x0002_100f);
    put(&mut b, 12, side);
    put(&mut b, 16, side);
    put(&mut b, 28, mips);
    put(&mut b, 76, 32);
    put(&mut b, 80, 0x4);
    b[84..88].copy_from_slice(b"DX10");
    put(&mut b, 108, 0x0040_1008);
    put(&mut b, 112, 0xfe00);
    // DX10: R8G8B8A8_UNORM_SRGB, 2D, cube, 1 array element.
    for v in [29u32, 3, 4, 1, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    let faces: [[u8; 3]; 6] = [
        [220, 70, 70],
        [70, 200, 90],
        [70, 110, 230],
        [230, 200, 60],
        [60, 200, 210],
        [200, 80, 210],
    ];
    for c in faces {
        for m in 0..mips {
            let s = (side >> m).max(1);
            let shade = 1.0 - m as f32 * 0.1;
            for y in 0..s {
                for x in 0..s {
                    let grid = s >= 8 && (x % (s / 4) == 0 || y % (s / 4) == 0);
                    let k = if grid { 0.55 } else { shade };
                    b.extend_from_slice(&[
                        (f32::from(c[0]) * k) as u8,
                        (f32::from(c[1]) * k) as u8,
                        (f32::from(c[2]) * k) as u8,
                        255,
                    ]);
                }
            }
        }
    }
    b
}

pub fn svg() -> String {
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120" viewBox="0 0 120 120">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#3be47a"/><stop offset="1" stop-color="#1b7f45"/></linearGradient></defs>
<circle cx="60" cy="60" r="52" fill="url(#g)"/>
<path d="M38 62 l14 14 l30 -32" fill="none" stroke="#fff" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##
        .to_string()
}

/// A PNG cut off half way.
pub fn damaged() -> Vec<u8> {
    let full = png();
    full[..full.len() / 3].to_vec()
}

/// A DDS in a compression nobody reads ("ZZZZ").
pub fn unsupported() -> Vec<u8> {
    let mut b = vec![0u8; 128 + 16];
    b[..4].copy_from_slice(b"DDS ");
    b[4..8].copy_from_slice(&124u32.to_le_bytes());
    b[12..16].copy_from_slice(&4u32.to_le_bytes());
    b[16..20].copy_from_slice(&4u32.to_le_bytes());
    b[80..84].copy_from_slice(&4u32.to_le_bytes());
    b[84..88].copy_from_slice(b"ZZZZ");
    b
}

#[cfg(test)]
mod tests {
    use super::super::{Picture, PictureError, Selection};

    #[test]
    fn samples_open_as_meant() {
        for (name, bytes) in super::all() {
            let ext = name.rsplit('.').next().unwrap_or("");
            let picture = Picture::from_bytes(bytes, ext);
            match name {
                "broken.png" => {
                    let e = picture.and_then(|p| p.decode(Selection::default(), 64)).unwrap_err();
                    assert!(matches!(e, PictureError::Damaged(_)), "{e:?}");
                }
                "odd.dds" => assert!(matches!(picture, Err(PictureError::Unsupported(_)))),
                _ => {
                    let p = picture.unwrap_or_else(|e| panic!("{name}: {e}"));
                    p.decode(Selection::default(), 256).unwrap_or_else(|e| panic!("{name}: {e}"));
                    if name == "skybox.dds" {
                        assert_eq!((p.info().faces, p.info().mips), (6, 7));
                    }
                    if name == "studio.exr" {
                        assert_eq!(p.info().parts.len(), 3);
                    }
                    if name == "spinner.gif" {
                        assert_eq!(p.info().frames, 12);
                    }
                }
            }
        }
    }
}
