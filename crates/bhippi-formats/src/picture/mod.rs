//! Pictures (UI fixes U14): every image and texture format the Files viewer,
//! the chat's file cards and the 3D viewer's textures show, read into one
//! form: an [`Info`] (what the file is) and [`Surface`]s (its pixels).
//!
//! - everyday: PNG (16-bit, APNG), JPEG (CMYK, EXIF rotation), WebP and GIF
//!   (animated), BMP, ICO/CUR (every size), TIFF (every page), TGA, QOI, PNM,
//!   AVIF, HEIC;
//! - HDR and textures: OpenEXR (half/float, layers, parts), Radiance HDR,
//!   DDS and KTX/KTX2 (uncompressed, BC1–BC7, ETC1/ETC2/EAC, ASTC, mips,
//!   arrays, cube maps), Basis Universal (`.basis`, and KTX2 with ETC1S or
//!   UASTC), our own `.bhdr`;
//! - design files: SVG (rendered), PSD (the flattened composite, layers
//!   listed and each one shown on its own).
//!
//! Decoding never panics out of here: a decoder that stops on damaged data
//! gives a [`PictureError`]. The app decodes in a worker process held to the
//! load limit (`app/src/picture_worker.rs`), and the pixels travel in
//! [`wire`] form.

mod bc6h;
mod design;
pub mod display;
mod gpu;
mod hdr;
mod heif;
mod raster;
#[doc(hidden)]
pub mod samples;
mod texture;
pub mod wire;

use std::path::Path;

pub use display::{Channel, Look, ToneMap};

/// File extensions read as pictures (lowercase). Keep in step with
/// `bhippi_protocol::PICTURE_EXTENSIONS` (a test checks).
pub const EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "ico", "cur", "tif",
    "tiff", "tga", "qoi", "pbm", "pgm", "ppm", "pnm", "pam", "avif", "heic", "heif", "exr", "hdr",
    "dds", "ktx", "ktx2", "basis", "bhdr", "svg", "psd",
];

/// Whether `path` names a picture (by its extension).
pub fn is_picture_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Why a picture could not be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureError {
    /// The file is broken or cut short.
    Damaged(String),
    /// A real file in a variant no reader here handles.
    Unsupported(String),
    /// The file could not be read at all (missing, locked).
    Unreadable(String),
}

impl PictureError {
    pub fn message(&self) -> &str {
        match self {
            Self::Damaged(m) | Self::Unsupported(m) | Self::Unreadable(m) => m,
        }
    }
}

impl std::fmt::Display for PictureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for PictureError {}

pub(crate) fn damaged(e: impl std::fmt::Display) -> PictureError {
    PictureError::Damaged(format!("The file is damaged: {e}"))
}

pub(crate) fn unsupported(what: impl std::fmt::Display) -> PictureError {
    PictureError::Unsupported(format!("Not supported yet: {what}"))
}

/// What a picture is: the facts the info card shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    /// The container ("PNG", "OpenEXR", "DDS").
    pub format: String,
    /// The compression or pixel format inside, when it says more
    /// ("BC7", "ETC1S (Basis Universal)", "PIZ").
    pub codec: Option<String>,
    /// The full-size picture (after EXIF rotation).
    pub width: u32,
    pub height: u32,
    /// "8-bit", "16-bit", "16-bit float", "32-bit float".
    pub bit_depth: String,
    /// "sRGB", "Linear", "Linear (data)", "CMYK → sRGB".
    pub colour_space: String,
    /// "RGBA", "RGB", "Grey", "Grey + alpha", "RG".
    pub channels: String,
    pub has_alpha: bool,
    /// Scene-referred floats (exposure and tone mapping apply).
    pub hdr: bool,
    /// What [`Selection::part`] picks: EXR layers, TIFF pages, ICO sizes,
    /// PSD layers (the composite first). Empty when there is one.
    pub parts: Vec<String>,
    /// What one part is called ("Layer", "Page", "Size").
    pub part_label: String,
    pub mips: u32,
    pub layers: u32,
    /// 6 for a cube map.
    pub faces: u32,
    /// Depth slices of a volume texture (slice 0 is shown).
    pub depth: u32,
    /// Animation frames (1 for a still).
    pub frames: u32,
    pub file_size: u64,
    /// Anything else worth saying ("Rotated by its EXIF tag").
    pub notes: Vec<String>,
}

impl Info {
    fn still(format: &str, width: u32, height: u32) -> Self {
        Self {
            format: format.to_string(),
            width,
            height,
            bit_depth: "8-bit".into(),
            colour_space: "sRGB".into(),
            channels: "RGBA".into(),
            mips: 1,
            layers: 1,
            faces: 1,
            depth: 1,
            frames: 1,
            ..Default::default()
        }
    }

    /// The label/value pairs of the info card, in order.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let mut rows = vec![("Format", self.format.clone())];
        if let Some(codec) = &self.codec {
            rows.push(("Encoding", codec.clone()));
        }
        rows.push(("Size", format!("{} \u{00d7} {}", self.width, self.height)));
        rows.push(("Bit depth", self.bit_depth.clone()));
        rows.push(("Colour", self.colour_space.clone()));
        rows.push(("Channels", self.channels.clone()));
        if self.mips > 1 {
            rows.push(("Mip levels", self.mips.to_string()));
        }
        if self.layers > 1 {
            rows.push(("Array layers", self.layers.to_string()));
        }
        if self.faces == 6 {
            rows.push(("Cube map", "6 faces".into()));
        }
        if self.depth > 1 {
            rows.push(("Depth", format!("{} slices", self.depth)));
        }
        if self.parts.len() > 1 {
            rows.push((part_rows_label(&self.part_label), self.parts.len().to_string()));
        }
        if self.frames > 1 {
            rows.push(("Frames", self.frames.to_string()));
        }
        rows.push(("File size", file_size_text(self.file_size)));
        rows
    }
}

fn part_rows_label(label: &str) -> &'static str {
    match label {
        "Page" => "Pages",
        "Size" => "Sizes",
        "Part" => "Parts",
        _ => "Layers",
    }
}

/// "812 B", "14 KB", "3.2 MB", "1.4 GB".
pub fn file_size_text(bytes: u64) -> String {
    const KB: u64 = 1024;
    match bytes {
        b if b < KB => format!("{b} B"),
        b if b < KB * KB => format!("{} KB", b.div_ceil(KB)),
        b if b < KB * KB * KB => format!("{:.1} MB", b as f64 / (KB * KB) as f64),
        b => format!("{:.1} GB", b as f64 / (KB * KB * KB) as f64),
    }
}

/// Which image of a file to decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Selection {
    /// See [`Info::parts`].
    pub part: u32,
    /// Texture array layer.
    pub layer: u32,
    /// Cube face (+X, −X, +Y, −Y, +Z, −Z).
    pub face: u32,
    /// Mip level (0 is the full size).
    pub mip: u32,
}

/// Names of the six cube faces, in file order.
pub const CUBE_FACES: [&str; 6] = ["+X", "\u{2212}X", "+Y", "\u{2212}Y", "+Z", "\u{2212}Z"];

/// Decoded pixels, always four channels, rows top to bottom, straight alpha.
#[derive(Debug, Clone, PartialEq)]
pub enum Pixels {
    /// 8 bits a channel, display-encoded (sRGB).
    Rgba8(Vec<u8>),
    /// 16 bits a channel, display-encoded.
    Rgba16(Vec<u16>),
    /// Linear-light floats (HDR); alpha 0–1.
    RgbaF32(Vec<f32>),
}

/// One decoded image.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

impl Surface {
    pub fn rgba8(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self { width, height, pixels: Pixels::Rgba8(rgba) }
    }

    pub fn is_hdr(&self) -> bool {
        matches!(self.pixels, Pixels::RgbaF32(_))
    }

    /// The pixel at (x, y) as floats: 0–1 for 8/16-bit, linear for HDR.
    pub fn texel(&self, x: u32, y: u32) -> [f32; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        match &self.pixels {
            Pixels::Rgba8(p) => std::array::from_fn(|c| f32::from(p[i + c]) / 255.0),
            Pixels::Rgba16(p) => std::array::from_fn(|c| f32::from(p[i + c]) / 65535.0),
            Pixels::RgbaF32(p) => std::array::from_fn(|c| p[i + c]),
        }
    }

    /// Bytes the pixels take.
    pub fn byte_len(&self) -> usize {
        match &self.pixels {
            Pixels::Rgba8(p) => p.len(),
            Pixels::Rgba16(p) => p.len() * 2,
            Pixels::RgbaF32(p) => p.len() * 4,
        }
    }

    /// Scaled down (never up) so neither side passes `max_side`, by
    /// averaging the pixels each new one covers (alpha-weighted, so
    /// transparent edges do not darken).
    pub fn fit_within(&self, max_side: u32) -> Surface {
        let max_side = max_side.max(1);
        if self.width <= max_side && self.height <= max_side {
            return self.clone();
        }
        let scale = max_side as f64 / self.width.max(self.height) as f64;
        let w = ((self.width as f64 * scale).round() as u32).clamp(1, max_side);
        let h = ((self.height as f64 * scale).round() as u32).clamp(1, max_side);
        self.resized(w, h)
    }

    /// Box-filtered to exactly `w × h` (for shrinking).
    pub fn resized(&self, w: u32, h: u32) -> Surface {
        let (sw, sh) = (self.width as usize, self.height as usize);
        let (w, h) = (w.max(1) as usize, h.max(1) as usize);
        let mut out = vec![0f32; w * h * 4];
        for y in 0..h {
            let y0 = y * sh / h;
            let y1 = ((y + 1) * sh / h).max(y0 + 1).min(sh);
            for x in 0..w {
                let x0 = x * sw / w;
                let x1 = ((x + 1) * sw / w).max(x0 + 1).min(sw);
                let mut sum = [0f64; 4];
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let t = self.texel(sx as u32, sy as u32);
                        let a = f64::from(t[3]);
                        sum[0] += f64::from(t[0]) * a;
                        sum[1] += f64::from(t[1]) * a;
                        sum[2] += f64::from(t[2]) * a;
                        sum[3] += a;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as f64;
                let o = (y * w + x) * 4;
                if sum[3] > 0.0 {
                    for c in 0..3 {
                        out[o + c] = (sum[c] / sum[3]) as f32;
                    }
                }
                out[o + 3] = (sum[3] / n) as f32;
            }
        }
        let pixels = match &self.pixels {
            Pixels::Rgba8(_) => Pixels::Rgba8(
                out.iter().map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8).collect(),
            ),
            Pixels::Rgba16(_) => Pixels::Rgba16(
                out.iter().map(|v| (v * 65535.0).round().clamp(0.0, 65535.0) as u16).collect(),
            ),
            Pixels::RgbaF32(_) => Pixels::RgbaF32(out),
        };
        Surface { width: w as u32, height: h as u32, pixels }
    }

    /// The rectangle `x, y, w, h` (clamped to the picture).
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Surface {
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        let w = w.clamp(1, self.width - x) as usize;
        let h = h.clamp(1, self.height - y) as usize;
        let stride = self.width as usize * 4;
        fn rows<T: Copy>(p: &[T], stride: usize, x: u32, y: u32, w: usize, h: usize) -> Vec<T> {
            let mut out = Vec::with_capacity(w * h * 4);
            for row in 0..h {
                let start = (y as usize + row) * stride + x as usize * 4;
                out.extend_from_slice(&p[start..start + w * 4]);
            }
            out
        }
        let pixels = match &self.pixels {
            Pixels::Rgba8(p) => Pixels::Rgba8(rows(p, stride, x, y, w, h)),
            Pixels::Rgba16(p) => Pixels::Rgba16(rows(p, stride, x, y, w, h)),
            Pixels::RgbaF32(p) => Pixels::RgbaF32(rows(p, stride, x, y, w, h)),
        };
        Surface { width: w as u32, height: h as u32, pixels }
    }
}

/// One frame of an animation.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub surface: Surface,
    /// How long it shows.
    pub delay_ms: u32,
}

/// The file kinds, found by their first bytes (the extension only when
/// the bytes say nothing: TGA, SVG).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Raster(image::ImageFormat),
    Tiff,
    Ico,
    Exr,
    Radiance,
    Bhdr,
    Dds,
    Ktx1,
    Ktx2,
    Basis,
    Svg,
    Psd,
    Avif,
    Heic,
}

fn sniff(bytes: &[u8], ext: &str) -> Option<Kind> {
    use image::ImageFormat as F;
    let starts = |m: &[u8]| bytes.starts_with(m);
    let brand = |b: &[&[u8]]| {
        bytes.len() >= 12
            && &bytes[4..8] == b"ftyp"
            && (b.iter().any(|x| &bytes[8..12] == *x)
                || bytes[16..bytes.len().min(64)].chunks(4).any(|c| b.contains(&c)))
    };
    Some(if starts(b"\x89PNG\r\n\x1a\n") {
        Kind::Raster(F::Png)
    } else if starts(b"\xff\xd8\xff") {
        Kind::Raster(F::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Kind::Raster(F::Gif)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Kind::Raster(F::WebP)
    } else if starts(b"BM") {
        Kind::Raster(F::Bmp)
    } else if starts(b"\0\0\x01\0") || starts(b"\0\0\x02\0") {
        Kind::Ico
    } else if starts(b"II*\0") || starts(b"MM\0*") || starts(b"II+\0") || starts(b"MM\0+") {
        Kind::Tiff
    } else if starts(b"qoif") {
        Kind::Raster(F::Qoi)
    } else if starts(b"v/1\x01") {
        Kind::Exr
    } else if starts(b"#?RADIANCE") || starts(b"#?RGBE") {
        Kind::Radiance
    } else if starts(b"BHDR") {
        Kind::Bhdr
    } else if starts(b"DDS ") {
        Kind::Dds
    } else if starts(b"\xabKTX 11\xbb\r\n\x1a\n") {
        Kind::Ktx1
    } else if starts(b"\xabKTX 20\xbb\r\n\x1a\n") {
        Kind::Ktx2
    } else if starts(b"sB") && ext == "basis" {
        Kind::Basis
    } else if starts(b"8BPS") {
        Kind::Psd
    } else if brand(&[b"avif", b"avis"]) {
        Kind::Avif
    } else if brand(&[b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1"]) {
        Kind::Heic
    } else if bytes.len() > 2 && bytes[0] == b'P' && (b'1'..=b'7').contains(&bytes[1]) {
        Kind::Raster(F::Pnm)
    } else {
        match ext {
            "tga" => Kind::Raster(F::Tga),
            "svg" => Kind::Svg,
            "basis" => Kind::Basis,
            _ => return None,
        }
    })
}

/// An opened picture: its bytes and what they are.
pub struct Picture {
    bytes: Vec<u8>,
    kind: Kind,
    info: Info,
}

/// Runs a decoder, turning a panic on damaged data into an error.
fn guarded<T>(f: impl FnOnce() -> Result<T, PictureError>) -> Result<T, PictureError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(PictureError::Damaged("The file is damaged: its decoder stopped on bad data.".into()))
    })
}

impl Picture {
    /// Reads `path` and its header.
    pub fn open(path: &Path) -> Result<Picture, PictureError> {
        let bytes = std::fs::read(path)
            .map_err(|e| PictureError::Unreadable(format!("It could not be read: {e}")))?;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        Self::from_bytes(bytes, &ext)
    }

    /// A picture from its bytes; `ext` (lowercase, no dot) helps formats
    /// with no signature (TGA, SVG).
    pub fn from_bytes(bytes: Vec<u8>, ext: &str) -> Result<Picture, PictureError> {
        if bytes.is_empty() {
            return Err(PictureError::Damaged("The file is empty.".into()));
        }
        let Some(kind) = sniff(&bytes, ext) else {
            return Err(if EXTENSIONS.contains(&ext) {
                PictureError::Damaged(format!(
                    "The file is damaged: it does not start like a .{ext} file."
                ))
            } else {
                unsupported("this kind of file")
            });
        };
        let mut info = guarded(|| match kind {
            Kind::Raster(f) => raster::info(&bytes, f),
            Kind::Tiff => raster::tiff_info(&bytes),
            Kind::Ico => raster::ico_info(&bytes),
            Kind::Exr => hdr::exr_info(&bytes),
            Kind::Radiance => hdr::radiance_info(&bytes),
            Kind::Bhdr => hdr::bhdr_info(&bytes),
            Kind::Dds => texture::dds_info(&bytes),
            Kind::Ktx1 => texture::ktx1_info(&bytes),
            Kind::Ktx2 => texture::ktx2_info(&bytes),
            Kind::Basis => texture::basis_info(&bytes),
            Kind::Svg => design::svg_info(&bytes),
            Kind::Psd => design::psd_info(&bytes),
            Kind::Avif => heif::avif_info(&bytes),
            Kind::Heic => heif::heic_info(&bytes),
        })?;
        info.file_size = bytes.len() as u64;
        Ok(Picture { bytes, kind, info })
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Whether [`Self::frames`] gives an animation.
    pub fn is_animated(&self) -> bool {
        self.info.frames > 1
    }

    /// Decodes one image at full size. `max_side` is a hint for vector
    /// files (SVG renders to fit it); raster pictures ignore it (shrink
    /// with [`Surface::fit_within`]).
    pub fn decode(&self, sel: Selection, max_side: u32) -> Result<Surface, PictureError> {
        let b = &self.bytes;
        let surface = guarded(|| match self.kind {
            Kind::Raster(f) => raster::decode(b, f),
            Kind::Tiff => raster::tiff_page(b, sel.part),
            Kind::Ico => raster::ico_entry(b, sel.part),
            Kind::Exr => hdr::exr_decode(b, sel.part),
            Kind::Radiance => hdr::radiance_decode(b),
            Kind::Bhdr => hdr::bhdr_decode(b),
            Kind::Dds => texture::dds_decode(b, sel),
            Kind::Ktx1 => texture::ktx1_decode(b, sel),
            Kind::Ktx2 => texture::ktx2_decode(b, sel),
            Kind::Basis => texture::basis_decode(b, sel),
            Kind::Svg => design::svg_decode(b, max_side),
            Kind::Psd => design::psd_decode(b, sel.part),
            Kind::Avif => heif::avif_decode(b),
            Kind::Heic => heif::heic_decode(b),
        })?;
        if surface.width == 0 || surface.height == 0 {
            return Err(PictureError::Damaged("The file is damaged: the image is empty.".into()));
        }
        Ok(surface)
    }

    /// Every frame of an animation, each shrunk to fit `max_side`; a still
    /// picture gives one frame.
    pub fn frames(&self, max_side: u32) -> Result<Vec<Frame>, PictureError> {
        match self.kind {
            Kind::Raster(f) if self.is_animated() => {
                guarded(|| raster::frames(&self.bytes, f, max_side))
            }
            _ => Ok(vec![Frame {
                surface: self.decode(Selection::default(), max_side)?.fit_within(max_side),
                delay_ms: 0,
            }]),
        }
    }
}

/// The picture at `path` for a small card or a texture: the first image,
/// shrunk to fit `max_side`, in display form (HDR tone-mapped).
pub fn thumbnail(path: &Path, max_side: u32) -> Result<Surface, PictureError> {
    let picture = Picture::open(path)?;
    thumbnail_of(&picture, max_side)
}

fn thumbnail_of(picture: &Picture, max_side: u32) -> Result<Surface, PictureError> {
    let surface = picture.decode(Selection::default(), max_side)?.fit_within(max_side);
    let look = Look::for_info(picture.info());
    let rgba = display::render(&surface, &look);
    Ok(Surface::rgba8(surface.width, surface.height, rgba))
}

/// Encoded picture bytes (a texture inside a 3D file) as 8-bit RGBA:
/// `(width, height, rgba)`.
pub fn decode_rgba8(bytes: Vec<u8>, ext: &str) -> Result<(u32, u32, Vec<u8>), PictureError> {
    let picture = Picture::from_bytes(bytes, ext)?;
    let surface = thumbnail_of(&picture, u32::MAX)?;
    match surface.pixels {
        Pixels::Rgba8(p) => Ok((surface.width, surface.height, p)),
        _ => unreachable!("thumbnail_of renders 8-bit"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_well() {
        assert_eq!(file_size_text(812), "812 B");
        assert_eq!(file_size_text(14 * 1024), "14 KB");
        assert_eq!(file_size_text(3 * 1024 * 1024 + 300_000), "3.3 MB");
    }

    #[test]
    fn shrinking_keeps_transparent_edges_clean() {
        // A red opaque pixel beside a transparent black one: the average is
        // half-transparent red, not dark red.
        let s = Surface::rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 0, 0]);
        let small = s.resized(1, 1);
        assert_eq!(small.pixels, Pixels::Rgba8(vec![255, 0, 0, 128]));
        let crop = Surface::rgba8(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).crop(1, 0, 5, 5);
        assert_eq!(crop.pixels, Pixels::Rgba8(vec![5, 6, 7, 8]));
    }

    #[test]
    fn extensions_are_known() {
        assert!(is_picture_file(Path::new("a/B.EXR")));
        assert!(is_picture_file(Path::new("t.ktx2")));
        assert!(!is_picture_file(Path::new("m.glb")));
    }
}
