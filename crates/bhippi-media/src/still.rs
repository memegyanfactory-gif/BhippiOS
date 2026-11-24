//! Still images (jpg/png/webp) via the `image` crate, and video/still thumbnails.

use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, ImageError, RgbaImage};

use crate::error::{MediaError, check_file};
use crate::fit::cover_decode_size;

/// File extensions treated as video by [`thumbnail`].
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv"];
/// File extensions treated as still images by [`thumbnail`].
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// Whether `path` looks like a video (by extension).
pub fn is_video_path(path: &Path) -> bool {
    has_ext(path, VIDEO_EXTENSIONS)
}

fn has_ext(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn map_image_error(path: &Path, err: ImageError) -> MediaError {
    match err {
        ImageError::IoError(e) if e.kind() == std::io::ErrorKind::NotFound => {
            MediaError::NotFound(path.to_path_buf())
        }
        ImageError::IoError(source) => MediaError::Io { path: path.to_path_buf(), source },
        ImageError::Unsupported(e) => {
            MediaError::Unsupported { path: path.to_path_buf(), detail: e.to_string() }
        }
        other => MediaError::Image { path: path.to_path_buf(), detail: other.to_string() },
    }
}

/// Decode a still image file (format sniffed from content, not just the extension).
pub fn decode_image(path: &Path) -> Result<DynamicImage, MediaError> {
    check_file(path)?;
    image::ImageReader::open(path)
        .map_err(|source| MediaError::Io { path: path.to_path_buf(), source })?
        .with_guessed_format()
        .map_err(|source| MediaError::Io { path: path.to_path_buf(), source })?
        .decode()
        .map_err(|e| map_image_error(path, e))
}

/// Decode a still and downscale it once to the "cover" size for `target` (aspect kept, no
/// crop, never upscaled). Returns pixels in **BGRA** order, ready for GPUI's `RenderImage`.
pub fn load_still_bgra(path: &Path, target: (u32, u32)) -> Result<RgbaImage, MediaError> {
    let img = decode_image(path)?;
    let (w, h) = cover_decode_size((img.width(), img.height()), target);
    let mut rgba = if (w, h) == (img.width(), img.height()) {
        img.into_rgba8()
    } else {
        img.resize_exact(w, h, FilterType::Triangle).into_rgba8()
    };
    rgba_to_bgra_in_place(&mut rgba);
    Ok(rgba)
}

/// Swap R and B channels in place (RGBA <-> BGRA).
pub fn rgba_to_bgra_in_place(img: &mut [u8]) {
    for px in img.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

/// A `size.0 x size.1` RGBA thumbnail (cover fit, centre crop) for a wallpaper picker.
/// Videos use a frame about 1 s in (or the first frame for very short clips); stills are
/// decoded with `image`. Blocking: call it from a background thread.
pub fn thumbnail(path: impl AsRef<Path>, size: (u32, u32)) -> Result<RgbaImage, MediaError> {
    let path = path.as_ref();
    check_file(path)?;
    let size = (size.0.max(1), size.1.max(1));
    let img = if is_video_path(path) {
        video_frame_rgba(path, size)?
    } else if has_ext(path, IMAGE_EXTENSIONS) {
        decode_image(path)?
    } else {
        // Unknown extension: try as an image, then as a video.
        match decode_image(path) {
            Ok(img) => img,
            Err(_) => video_frame_rgba(path, size)?,
        }
    };
    Ok(img.resize_to_fill(size.0, size.1, FilterType::Triangle).into_rgba8())
}

#[cfg(not(windows))]
fn video_frame_rgba(_path: &Path, _size: (u32, u32)) -> Result<DynamicImage, MediaError> {
    Err(MediaError::PlatformUnsupported)
}

/// Decode one representative frame on a private thread (so the caller's COM apartment is
/// never touched).
#[cfg(windows)]
fn video_frame_rgba(path: &Path, size: (u32, u32)) -> Result<DynamicImage, MediaError> {
    use crate::mf::{MfRuntime, ReadOutcome, Reader};
    use crate::player::DecodeMode;
    use std::time::Duration;

    let owned: PathBuf = path.to_path_buf();
    let path = owned.clone();
    let worker = std::thread::Builder::new()
        .name("bhippi-thumbnail".into())
        .spawn(move || -> Result<RgbaImage, MediaError> {
            let _runtime = MfRuntime::init()?;
            let mut reader = Reader::open(&path, size, DecodeMode::Auto)?;
            let seek_one_second = reader.info.duration.is_some_and(|d| d > Duration::from_secs(2));
            if seek_one_second {
                reader.seek_to(Duration::from_secs(1))?;
            }
            let mut rewound = false;
            for _ in 0..120 {
                match reader.read_frame()? {
                    ReadOutcome::Frame(frame) => {
                        let mut data = frame.data;
                        rgba_to_bgra_in_place(&mut data);
                        return RgbaImage::from_raw(frame.width, frame.height, data).ok_or_else(
                            || MediaError::Image {
                                path: path.clone(),
                                detail: "frame buffer size mismatch".into(),
                            },
                        );
                    }
                    ReadOutcome::NoSample => {}
                    ReadOutcome::EndOfStream if !rewound => {
                        rewound = true;
                        reader.seek_to(Duration::ZERO)?;
                    }
                    ReadOutcome::EndOfStream => break,
                }
            }
            Err(MediaError::Unsupported {
                path: path.clone(),
                detail: "no decodable video frame".into(),
            })
        })
        .map_err(|source| MediaError::Io { path: owned, source })?;
    worker.join().map_err(|_| MediaError::ThreadGone)?.map(DynamicImage::ImageRgba8)
}

/// An RGBA image (such as a [`thumbnail`]) ready to paint with GPUI, which
/// expects BGRA pixels.
pub fn to_render_image(mut rgba: RgbaImage) -> std::sync::Arc<gpui::RenderImage> {
    rgba_to_bgra_in_place(&mut rgba);
    std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(rgba)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_channels() {
        let mut px = vec![1, 2, 3, 4, 5, 6, 7, 8];
        rgba_to_bgra_in_place(&mut px);
        assert_eq!(px, vec![3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn extension_classification() {
        assert!(is_video_path(Path::new("a/B.MP4")));
        assert!(!is_video_path(Path::new("a/b.jpg")));
        assert!(has_ext(Path::new("x.WebP"), IMAGE_EXTENSIONS));
    }

    #[test]
    fn png_roundtrip_thumbnail_and_still() {
        let dir = std::env::temp_dir().join("bhippi-media-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("red-blue.png");
        // 400x200: left half red, right half blue.
        let img = RgbaImage::from_fn(400, 200, |x, _| {
            if x < 200 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) }
        });
        img.save(&path).unwrap();

        let thumb = thumbnail(&path, (100, 100)).unwrap();
        assert_eq!(thumb.dimensions(), (100, 100));
        // Cover crop keeps the middle: left edge red-ish, right edge blue-ish.
        assert!(thumb.get_pixel(2, 50)[0] > 200);
        assert!(thumb.get_pixel(97, 50)[2] > 200);

        let bgra = load_still_bgra(&path, (100, 100)).unwrap();
        // Cover size for a 2:1 image into 100x100 is 200x100.
        assert_eq!(bgra.dimensions(), (200, 100));
        // BGRA: red pixel has its 255 in byte 2.
        assert_eq!(bgra.get_pixel(5, 5).0, [0, 0, 255, 255]);
    }

    #[test]
    fn garbage_image_is_an_error_not_a_panic() {
        let dir = std::env::temp_dir().join("bhippi-media-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("garbage.jpg");
        std::fs::write(&path, b"not a jpeg").unwrap();
        assert!(thumbnail(&path, (10, 10)).is_err());
        assert!(matches!(thumbnail("Z:/missing.jpg", (10, 10)), Err(MediaError::NotFound(_))));
    }
}
