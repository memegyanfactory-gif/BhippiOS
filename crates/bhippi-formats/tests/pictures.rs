//! UI fixes U14.6: a sample of every picture format, decoded and checked
//! against the pixels it was made from; damaged files give a clear error.
//! Samples are made here with each format's own encoder (or written byte by
//! byte for the texture containers); the few that cannot be made in Rust are
//! small licensed files in `tests/pictures/` (see `SOURCES.md` there).

use std::io::Cursor;
use std::path::PathBuf;

use bhippi_formats::picture::{
    Channel, Look, Picture, PictureError, Pixels, Selection, Surface, ToneMap, display, thumbnail,
};

fn open(bytes: Vec<u8>, ext: &str) -> Picture {
    Picture::from_bytes(bytes, ext).unwrap_or_else(|e| panic!(".{ext}: {e}"))
}

fn first(p: &Picture) -> Surface {
    p.decode(Selection::default(), 1024).unwrap_or_else(|e| panic!("{}: {e}", p.info().format))
}

/// The pixel at (x, y) as 8-bit sRGB RGBA, as the viewer shows it.
fn shown(s: &Surface, x: u32, y: u32) -> [u8; 4] {
    let look = Look { tone: ToneMap::Clamp, ..Look::default() };
    let one = s.crop(x, y, 1, 1);
    let px = display::render(&one, &look);
    [px[0], px[1], px[2], px[3]]
}

fn near(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tolerance)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pictures").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A 4×2 test card: red, green, blue, white / half-transparent grey, black,
/// yellow, transparent.
fn card() -> image::RgbaImage {
    let px: [[u8; 4]; 8] = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 255],
        [128, 128, 128, 128],
        [0, 0, 0, 255],
        [255, 255, 0, 255],
        [0, 0, 0, 0],
    ];
    image::RgbaImage::from_fn(4, 2, |x, y| image::Rgba(px[(y * 4 + x) as usize]))
}

fn encode(img: &image::DynamicImage, f: image::ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, f).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    out.into_inner()
}

fn check_card(s: &Surface, alpha: bool, tolerance: u8) {
    assert_eq!((s.width, s.height), (4, 2));
    let src = card();
    for (x, y, p) in src.enumerate_pixels() {
        let mut want = p.0;
        if !alpha {
            want[3] = 255;
        }
        // A fully transparent pixel's colour does not matter.
        if alpha && want[3] == 0 {
            assert_eq!(shown(s, x, y)[3], 0);
            continue;
        }
        let got = shown(s, x, y);
        let got = if alpha { got } else { [got[0], got[1], got[2], 255] };
        assert!(near(got, want, tolerance), "({x},{y}): {got:?} vs {want:?}");
    }
}

#[test]
fn lossless_everyday_formats() {
    let img = image::DynamicImage::ImageRgba8(card());
    let rgb = image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(card()).to_rgb8());
    for (f, ext, alpha) in [
        (image::ImageFormat::Png, "png", true),
        (image::ImageFormat::Bmp, "bmp", true),
        (image::ImageFormat::Tga, "tga", true),
        (image::ImageFormat::Qoi, "qoi", true),
        (image::ImageFormat::WebP, "webp", true),
        (image::ImageFormat::Tiff, "tiff", true),
    ] {
        let p = open(encode(&img, f), ext);
        assert_eq!(p.info().width, 4, "{ext}");
        check_card(&first(&p), alpha, 0);
    }
    let p = open(encode(&rgb, image::ImageFormat::Pnm), "ppm");
    assert_eq!(p.info().format, "PNM");
    check_card(&first(&p), false, 0);
}

#[test]
fn sixteen_bit_png_keeps_its_depth() {
    let img = image::ImageBuffer::<image::Rgba<u16>, _>::from_fn(2, 1, |x, _| {
        image::Rgba([if x == 0 { 65535 } else { 257 }, 1000, 0, 65535])
    });
    let p = open(encode(&image::DynamicImage::ImageRgba16(img), image::ImageFormat::Png), "png");
    assert_eq!(p.info().bit_depth, "16-bit");
    let s = first(&p);
    let Pixels::Rgba16(px) = &s.pixels else { panic!("16-bit pixels expected") };
    assert_eq!(&px[..4], &[65535, 1000, 0, 65535]);
}

#[test]
fn jpeg_is_turned_upright_by_exif() {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(8, 4, |x, _| {
        if x < 4 { image::Rgb([250, 0, 0]) } else { image::Rgb([0, 0, 250]) }
    }));
    let plain = encode(&img, image::ImageFormat::Jpeg);
    // An APP1 Exif segment after SOI: orientation 6 (turn 90° clockwise).
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
    let mut jpeg = plain[..2].to_vec();
    jpeg.extend_from_slice(&[0xff, 0xe1]);
    jpeg.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&exif);
    jpeg.extend_from_slice(&plain[2..]);
    let p = open(jpeg, "jpg");
    assert_eq!((p.info().width, p.info().height), (4, 8), "{:?}", p.info());
    assert!(p.info().notes.iter().any(|n| n.contains("EXIF")));
    let s = first(&p);
    assert_eq!((s.width, s.height), (4, 8));
    // Red was on the left; turned clockwise it is at the top.
    let top = shown(&s, 2, 1);
    assert!(top[0] > 200 && top[2] < 60, "{top:?}");
}

#[test]
fn gif_and_apng_animate() {
    let colours = [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    // GIF.
    let mut gif = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
        for c in colours {
            let frame = image::Frame::from_parts(
                image::RgbaImage::from_pixel(3, 3, image::Rgba(c)),
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            );
            enc.encode_frame(frame).unwrap();
        }
    }
    let p = open(gif, "gif");
    assert_eq!(p.info().frames, 3);
    let frames = p.frames(64).unwrap();
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].delay_ms, 80);
    for (f, c) in frames.iter().zip(colours) {
        assert!(near(shown(&f.surface, 1, 1), c, 8));
    }
    // APNG.
    let mut apng = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut apng, 2, 2);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(3, 0).unwrap();
        enc.set_frame_delay(1, 10).unwrap();
        let mut w = enc.write_header().unwrap();
        for c in colours {
            w.write_image_data(&c.repeat(4)).unwrap();
        }
        w.finish().unwrap();
    }
    let p = open(apng, "png");
    assert_eq!(p.info().format, "APNG");
    assert_eq!(p.info().frames, 3);
    let frames = p.frames(64).unwrap();
    assert_eq!(frames.len(), 3);
    assert!(near(shown(&frames[2].surface, 0, 0), colours[2], 0));
    assert_eq!(frames[0].delay_ms, 100);
}

#[test]
fn icons_offer_every_size_and_cursors_read() {
    let small = image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]));
    let big = image::RgbaImage::from_pixel(32, 32, image::Rgba([0, 0, 255, 255]));
    let mut ico = Vec::new();
    image::codecs::ico::IcoEncoder::new(&mut ico)
        .encode_images(&[
            image::codecs::ico::IcoFrame::as_png(&small, 16, 16, image::ExtendedColorType::Rgba8)
                .unwrap(),
            image::codecs::ico::IcoFrame::as_png(&big, 32, 32, image::ExtendedColorType::Rgba8)
                .unwrap(),
        ])
        .unwrap();
    let p = open(ico.clone(), "ico");
    assert_eq!(p.info().parts.len(), 2);
    assert_eq!((p.info().width, p.info().height), (32, 32), "biggest first");
    let s = p.decode(Selection { part: 1, ..Default::default() }, 64).unwrap();
    assert_eq!(s.width, 16);
    assert!(near(shown(&s, 0, 0), [255, 0, 0, 255], 0));
    // The same file as a cursor (type 2).
    ico[2] = 2;
    let p = open(ico, "cur");
    assert!(p.info().format.starts_with("CUR"));
    assert_eq!(first(&p).width, 32);
}

#[test]
fn tiff_pages_are_parts() {
    let mut out = Cursor::new(Vec::new());
    {
        let mut enc = tiff::encoder::TiffEncoder::new(&mut out).unwrap();
        enc.write_image::<tiff::encoder::colortype::RGB8>(2, 2, &[255, 0, 0].repeat(4)).unwrap();
        enc.write_image::<tiff::encoder::colortype::RGB8>(3, 1, &[0, 0, 255].repeat(3)).unwrap();
    }
    let p = open(out.into_inner(), "tif");
    assert_eq!(p.info().parts.len(), 2);
    let page2 = p.decode(Selection { part: 1, ..Default::default() }, 64).unwrap();
    assert_eq!((page2.width, page2.height), (3, 1));
    assert!(near(shown(&page2, 2, 0), [0, 0, 255, 255], 1));
}

#[test]
fn hdr_formats_keep_values_above_one() {
    // Radiance HDR.
    let img = image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_pixel(
        2,
        2,
        image::Rgb([4.0, 0.5, 0.25]),
    ));
    let p = open(encode(&img, image::ImageFormat::Hdr), "hdr");
    assert!(p.info().hdr);
    let s = first(&p);
    let t = s.texel(1, 1);
    assert!((t[0] - 4.0).abs() < 0.1 && (t[1] - 0.5).abs() < 0.02, "{t:?}");
    // Exposure: −3 stops brings 4.0 down to 0.5.
    let look = Look { exposure: -3.0, tone: ToneMap::Clamp, ..Look::default() };
    let px = display::render(&s.crop(0, 0, 1, 1), &look);
    assert!((185..=190).contains(&px[0]), "{px:?}");
    // .bhdr.
    let e = bhippi_formats::hdri::Equirect { width: 2, height: 1, rgb: vec![[3.0, 1.0, 0.5]; 2] };
    let p = open(bhippi_formats::hdri::encode_baked(&e), "bhdr");
    assert!(p.info().hdr);
    assert!((first(&p).texel(0, 0)[0] - 3.0).abs() < 0.05);
}

#[test]
fn exr_layers_and_parts() {
    use exr::prelude::*;
    let (w, h) = (3usize, 2usize);
    let plain = |v: f32| FlatSamples::F32(vec![v; w * h]);
    let half = |v: f32| FlatSamples::F16(vec![f16::from_f32(v); w * h]);
    let beauty = Layer::new(
        (w, h),
        LayerAttributes::named("beauty"),
        Encoding::FAST_LOSSLESS,
        AnyChannels::sort(
            vec![
                AnyChannel::new("R", half(2.5)),
                AnyChannel::new("G", half(0.5)),
                AnyChannel::new("B", half(0.0)),
                AnyChannel::new("A", half(1.0)),
                AnyChannel::new("depth.Z", plain(7.0)),
            ]
            .into(),
        ),
    );
    let second = Layer::new(
        (w, h),
        LayerAttributes::named("normals"),
        Encoding::FAST_LOSSLESS,
        AnyChannels::sort(
            vec![
                AnyChannel::new("R", plain(0.0)),
                AnyChannel::new("G", plain(1.0)),
                AnyChannel::new("B", plain(0.0)),
            ]
            .into(),
        ),
    );
    let image = Image::from_layers(
        ImageAttributes::new(IntegerBounds::from_dimensions((w, h))),
        vec![beauty, second],
    );
    let mut out = Cursor::new(Vec::new());
    image.write().to_buffered(&mut out).unwrap();
    let p = open(out.into_inner(), "exr");
    let info = p.info();
    assert_eq!(info.format, "OpenEXR");
    assert!(info.hdr);
    assert_eq!(info.bit_depth, "16-bit half float", "the first part is all half");
    assert_eq!(info.parts.len(), 3, "{:?}", info.parts);
    // Part 0: beauty RGBA.
    let s = first(&p);
    let t = s.texel(1, 1);
    assert!((t[0] - 2.5).abs() < 0.01 && (t[1] - 0.5).abs() < 0.01, "{t:?}");
    // Every part decodes; one is the depth (grey 7), one the normals.
    let mut seen_depth = false;
    let mut seen_normals = false;
    for part in 0..info.parts.len() as u32 {
        let s = p.decode(Selection { part, ..Default::default() }, 64).unwrap();
        let t = s.texel(0, 0);
        seen_depth |= (t[0] - 7.0).abs() < 1e-3 && (t[2] - 7.0).abs() < 1e-3;
        seen_normals |= t[1] == 1.0 && t[0] == 0.0;
    }
    assert!(seen_depth && seen_normals, "{:?}", info.parts);
}

/// A legacy DDS header for `w × h`.
fn dds_header(w: u32, h: u32, mips: u32, fourcc: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..4].copy_from_slice(b"DDS ");
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut b, 4, 124);
    put(&mut b, 12, h);
    put(&mut b, 16, w);
    put(&mut b, 28, mips);
    put(&mut b, 76, 32);
    put(&mut b, 80, 0x4);
    b[84..88].copy_from_slice(fourcc);
    b
}

/// A DX10 DDS header for `w × h` of DXGI `format`.
fn dds_dx10(w: u32, h: u32, format: u32, array: u32, cube: bool) -> Vec<u8> {
    let mut b = dds_header(w, h, 1, b"DX10");
    for v in [format, 3, if cube { 4 } else { 0 }, array, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

/// A BC1 block of one solid colour (565).
fn bc1_solid(c565: u16) -> [u8; 8] {
    let [lo, hi] = c565.to_le_bytes();
    [lo, hi, 0, 0, 0, 0, 0, 0]
}

#[test]
fn dds_textures() {
    // BC1, 8×8 with 4 mips, each level a different colour.
    let mut b = dds_header(8, 8, 4, b"DXT1");
    for (blocks, c) in [(4, 0xf800u16), (1, 0x07e0), (1, 0x001f), (1, 0xffff)] {
        for _ in 0..blocks {
            b.extend_from_slice(&bc1_solid(c));
        }
    }
    let p = open(b, "dds");
    assert_eq!(p.info().mips, 4);
    let colours = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];
    for (mip, want) in colours.into_iter().enumerate() {
        let s = p.decode(Selection { mip: mip as u32, ..Default::default() }, 64).unwrap();
        assert_eq!(s.width, (8 >> mip).max(1));
        assert!(near(shown(&s, 0, 0), want, 4), "mip {mip}");
    }
    // Uncompressed RGBA8 array of 2 layers.
    let mut b = dds_dx10(1, 1, 28, 2, false);
    b.extend_from_slice(&[10, 20, 30, 40, 50, 60, 70, 80]);
    let p = open(b, "dds");
    assert_eq!(p.info().layers, 2);
    let s = p.decode(Selection { layer: 1, ..Default::default() }, 64).unwrap();
    assert_eq!(shown(&s, 0, 0), [50, 60, 70, 80]);
    // A BC7 cube map: each face a solid colour, encoded with basisu's BC7 packer.
    let mut b = dds_dx10(4, 4, 98, 1, true);
    let faces: [[u8; 4]; 6] = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [0, 255, 255, 255],
        [255, 0, 255, 255],
    ];
    for c in faces {
        let pixels = [c; 16];
        let mut block = [0u8; 16];
        basisu::fastenc::bc7f::fast_pack_bc7_auto_rgba(&mut block, &pixels, 0);
        b.extend_from_slice(&block);
    }
    let p = open(b, "dds");
    assert_eq!(p.info().faces, 6);
    assert_eq!(p.info().codec.as_deref(), Some("BC7"));
    for (face, want) in faces.into_iter().enumerate() {
        let s = p.decode(Selection { face: face as u32, ..Default::default() }, 64).unwrap();
        assert!(near(shown(&s, 2, 2), want, 6), "face {face}: {:?}", shown(&s, 2, 2));
    }
    // BC6H keeps HDR values (2.0 stays 2.0).
    let halves: [u16; 48] =
        std::array::from_fn(|i| half::f16::from_f32(if i % 3 == 0 { 2.0 } else { 0.25 }).to_bits());
    let mut block = [0u8; 16];
    basisu::fastenc::bc6h_enc::fast_encode_bc6h(
        &halves,
        &mut block,
        &basisu::fastenc::bc6h_enc::FastBc6hParams::default(),
    );
    let mut b = dds_dx10(4, 4, 95, 1, false);
    b.extend_from_slice(&block);
    let p = open(b, "dds");
    assert!(p.info().hdr);
    let t = first(&p).texel(1, 1);
    assert!((t[0] - 2.0).abs() < 0.1 && (t[1] - 0.25).abs() < 0.05, "{t:?}");
}

/// An ASTC void-extent (single colour) block.
fn astc_solid(c: [u16; 4]) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&0xffff_ffff_ffff_fdfcu64.to_le_bytes());
    for (i, v) in c.iter().enumerate() {
        b[8 + i * 2..10 + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// A KTX2 file: header, level index, then the levels as given.
fn ktx2(vk: u32, w: u32, h: u32, scheme: u32, levels: &[(Vec<u8>, usize)]) -> Vec<u8> {
    let mut b = b"\xabKTX 20\xbb\r\n\x1a\n".to_vec();
    for v in [vk, 1, w, h, 0, 0, 1, levels.len() as u32, scheme] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    // Index: dfd and kvd offset/length (u32 each), sgd offset/length (u64 each).
    b.extend_from_slice(&[0u8; 32]);
    let mut at = (80 + 24 * levels.len()) as u64;
    for (data, full) in levels {
        for v in [at, data.len() as u64, *full as u64] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        at += data.len() as u64;
    }
    for (data, _) in levels {
        b.extend_from_slice(data);
    }
    b
}

#[test]
fn ktx2_textures() {
    // ASTC 4×4 and 8×8 (sRGB), solid red.
    for (vk, side) in [(158u32, 4u32), (172, 8)] {
        let block = astc_solid([0xffff, 0, 0, 0xffff]).to_vec();
        let p = open(ktx2(vk, side, side, 0, &[(block, 16)]), "ktx2");
        assert_eq!(p.info().colour_space, "sRGB");
        assert!(near(shown(&first(&p), 1, 1), [255, 0, 0, 255], 1), "vk {vk}");
    }
    // Half-float RGBA, Zstandard-supercompressed, two mips.
    let level = |v: f32, n: usize| -> Vec<u8> {
        (0..n * 4)
            .flat_map(|i| half::f16::from_f32(if i % 4 == 3 { 1.0 } else { v }).to_le_bytes())
            .collect()
    };
    let (l0, l1) = (level(3.0, 4), level(0.5, 1));
    let z0 =
        ruzstd::encoding::compress_to_vec(&l0[..], ruzstd::encoding::CompressionLevel::Fastest);
    let z1 =
        ruzstd::encoding::compress_to_vec(&l1[..], ruzstd::encoding::CompressionLevel::Fastest);
    let p = open(ktx2(97, 2, 2, 2, &[(z0, l0.len()), (z1, l1.len())]), "ktx2");
    assert!(p.info().hdr);
    assert_eq!(p.info().mips, 2);
    assert!(p.info().codec.as_deref().is_some_and(|c| c.contains("Zstandard")));
    assert_eq!(first(&p).texel(1, 1)[0], 3.0);
    let m1 = p.decode(Selection { mip: 1, ..Default::default() }, 64).unwrap();
    assert_eq!(m1.texel(0, 0)[2], 0.5);
    // ETC2 RGB via basisu's ETC1 packer (ETC1 blocks are valid ETC2).
    let pixels = [[0u8, 200, 0, 255]; 16];
    let mut block = [0u8; 8];
    let mut state = basisu::fastenc::etc1f::PackEtc1State::new();
    basisu::fastenc::etc1f::pack_etc1(&mut block, &pixels, &mut state);
    let p = open(ktx2(147, 4, 4, 0, &[(block.to_vec(), 8)]), "ktx2");
    assert!(near(shown(&first(&p), 0, 0), [0, 200, 0, 255], 12));
}

#[test]
fn ktx1_with_mips() {
    let mut b = b"\xabKTX 11\xbb\r\n\x1a\n".to_vec();
    // RGBA8, 2×2 with 2 mips.
    for v in [0x0403_0201u32, 0x1401, 1, 0x1908, 0x8058, 0x1908, 2, 2, 0, 0, 1, 2, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&[9, 8, 7, 255].repeat(4));
    b.extend_from_slice(&4u32.to_le_bytes());
    b.extend_from_slice(&[1, 2, 3, 4]);
    let p = open(b, "ktx");
    assert_eq!(p.info().mips, 2);
    assert_eq!(shown(&first(&p), 1, 1), [9, 8, 7, 255]);
    let m1 = p.decode(Selection { mip: 1, ..Default::default() }, 64).unwrap();
    assert_eq!(shown(&m1, 0, 0), [1, 2, 3, 4]);
}

#[test]
fn svg_is_drawn_at_the_size_shown() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5" viewBox="0 0 10 5"><rect width="5" height="5" fill="#ff0000"/></svg>"##;
    let p = open(svg.to_vec(), "svg");
    assert_eq!((p.info().width, p.info().height), (10, 5));
    let s = p.decode(Selection::default(), 200).unwrap();
    assert_eq!((s.width, s.height), (200, 100));
    assert_eq!(shown(&s, 50, 50), [255, 0, 0, 255]);
    assert_eq!(shown(&s, 150, 50)[3], 0, "the right half is transparent");
}

#[test]
fn psd_composite_and_layers() {
    let p = open(fixture("two-layers-red-green-1x1.psd"), "psd");
    assert_eq!(p.info().parts.len(), 3, "composite + 2 layers: {:?}", p.info().parts);
    assert!(near(shown(&first(&p), 0, 0), [255, 0, 0, 255], 0), "red on top");
    let colours: Vec<[u8; 4]> = (1..3)
        .map(|part| shown(&p.decode(Selection { part, ..Default::default() }, 8).unwrap(), 0, 0))
        .collect();
    assert!(colours.contains(&[0, 255, 0, 255]), "{colours:?}");
    let p = open(fixture("transparent-top-layer-2x1.psd"), "psd");
    assert_eq!(first(&p).width, 2);
}

#[test]
fn avif_decodes_in_pure_rust() {
    for (name, bits) in [("yuv420p-lossy.avif", "8-bit"), ("gray10le-lossy.avif", "10-bit")] {
        let p = open(fixture(name), "avif");
        assert_eq!(p.info().bit_depth, bits, "{name}");
        let s = first(&p);
        assert_eq!((s.width, s.height), (p.info().width, p.info().height));
        // A test pattern, not a flat or empty picture.
        let a = shown(&s, 2, 2);
        let b = shown(&s, s.width - 3, s.height - 3);
        assert!(a != b, "{name}: {a:?}");
    }
}

/// HEIC and Basis Universal: no permissive sample can be made here; set
/// `BHIPPI_PICTURE_SAMPLES` to a folder with `sample.heic` and
/// `sample.ktx2` (Basis) to check them.
#[test]
fn heic_and_basis_samples_when_given() {
    let Some(dir) = std::env::var_os("BHIPPI_PICTURE_SAMPLES") else {
        eprintln!("BHIPPI_PICTURE_SAMPLES not set: HEIC and Basis samples not checked");
        return;
    };
    let dir = PathBuf::from(dir);
    for name in ["sample.heic", "sample.ktx2"] {
        let p = Picture::open(&dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let s = first(&p);
        assert!(s.width > 0 && s.height > 0, "{name}");
    }
}

#[test]
fn damaged_files_say_so() {
    let img = image::DynamicImage::ImageRgba8(card());
    let png = encode(&img, image::ImageFormat::Png);
    let cut = png[..png.len() / 2].to_vec();
    let broken = Picture::from_bytes(cut, "png").and_then(|p| p.decode(Selection::default(), 64));
    assert!(matches!(broken, Err(PictureError::Damaged(_))), "{broken:?}");
    // A texture whose data is missing.
    let mut dds = dds_header(8, 8, 1, b"DXT1");
    dds.extend_from_slice(&bc1_solid(0xf800));
    assert!(matches!(Picture::from_bytes(dds, "dds"), Err(PictureError::Damaged(_))));
    // Noise named .exr, an empty file, an unknown kind.
    assert!(matches!(
        Picture::from_bytes(b"this is not an exr".to_vec(), "exr"),
        Err(PictureError::Damaged(_))
    ));
    assert!(matches!(Picture::from_bytes(Vec::new(), "png"), Err(PictureError::Damaged(_))));
    assert!(matches!(
        Picture::from_bytes(b"hello".to_vec(), "xyz"),
        Err(PictureError::Unsupported(_))
    ));
    assert!(matches!(
        Picture::open(std::path::Path::new("Z:/no/such/file.png")),
        Err(PictureError::Unreadable(_))
    ));
    // A DDS with an unknown FourCC is unsupported, not damaged.
    let mut odd = dds_header(4, 4, 1, b"ZZZZ");
    odd.extend_from_slice(&[0; 16]);
    assert!(matches!(Picture::from_bytes(odd, "dds"), Err(PictureError::Unsupported(_))));
}

#[test]
fn thumbnails_and_channels() {
    let dir = std::env::temp_dir().join(format!("bhippi-picture-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wide.tga");
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        300,
        100,
        image::Rgba([10, 20, 30, 40]),
    ))
    .save(&path)
    .unwrap();
    let t = thumbnail(&path, 60).unwrap();
    assert_eq!((t.width, t.height), (60, 20));
    let s = Surface::rgba8(1, 1, vec![10, 20, 30, 40]);
    let only = |c| display::render(&s, &Look { channel: c, ..Look::default() });
    assert_eq!(only(Channel::Blue), [30, 30, 30, 255]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn damaged_texture_headers_give_errors_not_panics() {
    // A KTX2 level whose uncompressed length is absurd (the old capacity
    // overflow): the length is not trusted, the short level is reported.
    let block = astc_solid([0xffff, 0, 0, 0xffff]).to_vec();
    let mut b = ktx2(158, 4, 4, 2, &[(block, 16)]);
    b[80 + 16..80 + 24].copy_from_slice(&u64::MAX.to_le_bytes());
    let r = Picture::from_bytes(b, "ktx2").and_then(|p| p.decode(Selection::default(), 64));
    assert!(matches!(r, Err(PictureError::Damaged(_))), "{r:?}");
    // Zstandard data that unpacks to less than the header says.
    let small = ruzstd::encoding::compress_to_vec(
        &[0u8; 4][..],
        ruzstd::encoding::CompressionLevel::Fastest,
    );
    let r = Picture::from_bytes(ktx2(97, 64, 64, 2, &[(small, 4)]), "ktx2")
        .and_then(|p| p.decode(Selection::default(), 64));
    assert!(matches!(r, Err(PictureError::Damaged(_))), "{r:?}");
    // Sides of four billion pixels and a silly mip count.
    let mut huge = dds_header(u32::MAX, u32::MAX, 1, b"DXT1");
    huge.extend_from_slice(&[0; 64]);
    assert!(matches!(Picture::from_bytes(huge, "dds"), Err(PictureError::Damaged(_))));
    let mut mips = dds_header(4, 4, 1000, b"DXT1");
    mips.extend_from_slice(&[0; 64]);
    assert!(matches!(Picture::from_bytes(mips, "dds"), Err(PictureError::Damaged(_))));
    let mut ktx = ktx2(37, u32::MAX, u32::MAX, 0, &[(vec![0; 16], 16)]);
    ktx[40..44].copy_from_slice(&40u32.to_le_bytes());
    assert!(
        Picture::from_bytes(ktx, "ktx2").and_then(|p| p.decode(Selection::default(), 64)).is_err()
    );
}

#[test]
fn every_bc6h_mode_decodes_without_panicking() {
    // The mode sits in the first 2 or 5 bits; mode 15 (0b01111) has
    // 16-bit endpoints, the one that overflowed. Random-ish payloads.
    for mode in 0u8..32 {
        for seed in 0u8..4 {
            let mut block = [0u8; 16];
            for (i, v) in block.iter_mut().enumerate() {
                *v = (i as u8).wrapping_mul(37).wrapping_add(seed.wrapping_mul(91));
            }
            block[0] = (block[0] & !0x1f) | mode;
            for signed in [false, true] {
                let mut b = dds_dx10(4, 4, if signed { 96 } else { 95 }, 1, false);
                b.extend_from_slice(&block);
                let s = first(&open(b, "dds"));
                assert!(s.is_hdr());
            }
        }
    }
}
