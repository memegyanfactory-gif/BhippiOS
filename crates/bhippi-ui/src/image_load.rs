//! Chat images decoded off the UI thread and scaled down: a thumbnail
//! never holds more than [`THUMB_SIDE`] pixels a side and the full-screen
//! viewer never more than [`VIEW_SIDE`], however big the file. GPUI's
//! asset cache keeps each (path, size) once and redraws the view that
//! asked when it is ready.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Asset, ImageCacheError, ImageFormat, ImageSource, RenderImage, Window};

/// Longest side of a decoded thumbnail (2× the largest drawn, for crisp
/// high-DPI screens).
pub const THUMB_SIDE: u32 = 160;
/// Longest side of an image decoded for the viewer.
pub const VIEW_SIDE: u32 = 2560;

/// An image file at a size cap.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub path: PathBuf,
    pub max_side: u32,
    revision: Option<(u64, Option<std::time::SystemTime>)>,
}

impl ImageKey {
    fn new(path: &Path, max_side: u32) -> Self {
        let revision = path.metadata().ok().map(|m| (m.len(), m.modified().ok()));
        Self { path: path.into(), max_side, revision }
    }
}

pub(crate) fn failure_reason(path: &Path) -> &'static str {
    use std::io::ErrorKind;
    match std::fs::File::open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => "Image file not found",
        Err(e) if e.kind() == ErrorKind::PermissionDenied => "Image access denied",
        Err(_) => "Cannot read image file",
        Ok(f) if f.metadata().is_ok_and(|m| m.len() == 0) => "Image file is empty",
        Ok(_) => "Damaged or unsupported image",
    }
}

/// The loader: decodes the file and scales it to fit [`ImageKey::max_side`].
pub enum ScaledImage {}

impl Asset for ScaledImage {
    type Source = ImageKey;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    // Not `async fn`: the future must not hold on to the `&mut App`.
    #[allow(clippy::manual_async_fn)]
    fn load(
        source: Self::Source,
        _: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        async move {
            let mut result = decode(&source.path, source.max_side);
            if result.is_err() {
                // Some agents report a path before the writer closes the file.
                for delay in [120, 480] {
                    gpui::Timer::after(std::time::Duration::from_millis(delay)).await;
                    result = decode(&source.path, source.max_side);
                    if result.is_ok() {
                        break;
                    }
                }
            }
            result
        }
    }
}

/// Reads and decodes `path`, scaled to fit `max_side` (never enlarged),
/// in GPUI's BGRA order. Runs on a background thread. Every picture format
/// goes through `bhippi_formats::picture`, the readers the Files viewer
/// uses (UI fixes U14.5): EXR, textures and SVG work here too, photos are
/// turned upright by their EXIF tag and HDR files are tone-mapped.
pub fn decode(path: &Path, max_side: u32) -> Result<Arc<RenderImage>, ImageCacheError> {
    use bhippi_formats::picture::{self, PictureError, Pixels};
    let thumb = picture::thumbnail(path, max_side.max(1)).map_err(|e| match e {
        PictureError::Unreadable(m) => {
            ImageCacheError::Io(Arc::new(std::io::Error::new(std::io::ErrorKind::NotFound, m)))
        }
        other => ImageCacheError::Asset(other.message().to_string().into()),
    })?;
    let Pixels::Rgba8(mut rgba) = thumb.pixels else {
        return Err(ImageCacheError::Asset("unexpected pixel form".into()));
    };
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let pixels = image::RgbaImage::from_raw(thumb.width, thumb.height, rgba)
        .ok_or_else(|| ImageCacheError::Asset("bad image size".into()))?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

/// An image source that loads `path` scaled to `max_side`, off the UI
/// thread; the element shows its loading or fallback look meanwhile.
pub fn scaled_source(path: &Path, max_side: u32) -> ImageSource {
    let key = ImageKey::new(path, max_side);
    ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
        window.use_asset::<ScaledImage>(&key, cx)
    }))
}

/// The decoded image for the viewer: `None` while it loads.
pub fn use_scaled(
    path: &Path,
    max_side: u32,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    window.use_asset::<ScaledImage>(&ImageKey::new(path, max_side), cx)
}

/// The clipboard format of an image file, by its extension.
pub fn clipboard_format(path: &Path) -> Option<ImageFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_preview_is_invalidated_when_file_arrives() {
        let path = std::env::temp_dir().join(format!(
            "preview-{}-{}.png",
            std::process::id(),
            bhippi_protocol::now_ms()
        ));
        let missing = ImageKey::new(&path, 160);
        assert_eq!(failure_reason(&path), "Image file not found");
        std::fs::write(&path, []).unwrap();
        assert_eq!(failure_reason(&path), "Image file is empty");
        let empty = ImageKey::new(&path, 160);
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let ready = ImageKey::new(&path, 160);
        assert_ne!(empty, ready);
        assert_ne!(missing, ready);
        assert!(decode(&path, 160).is_ok());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn huge_images_are_scaled_down_and_missing_files_fail() {
        let dir = std::env::temp_dir().join(format!("bhippi-load-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        image::RgbaImage::from_pixel(3000, 1000, image::Rgba([10, 20, 30, 255]))
            .save(&path)
            .unwrap();
        let thumb = decode(&path, THUMB_SIDE).unwrap();
        let size = thumb.size(0);
        assert_eq!((i32::from(size.width), i32::from(size.height)), (160, 53));
        // Blue and red swapped for GPUI.
        assert_eq!(&thumb.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
        let full = decode(&path, VIEW_SIDE).unwrap();
        assert_eq!(i32::from(full.size(0).width), 2560);
        assert!(matches!(decode(&dir.join("nope.png"), 100), Err(ImageCacheError::Io(_))));
        std::fs::write(dir.join("bad.png"), b"not an image").unwrap();
        assert!(decode(&dir.join("bad.png"), 100).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_picture_format_is_known_here() {
        // The extension list the chat uses is the readers' list (U14.5).
        assert_eq!(bhippi_protocol::PICTURE_EXTENSIONS, bhippi_formats::picture::EXTENSIONS);
    }

    #[test]
    fn textures_and_hdr_files_get_thumbnails() {
        let dir = std::env::temp_dir().join(format!("bhippi-load-tex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in bhippi_formats::picture::samples::all() {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        for name in ["studio.exr", "skybox.dds", "badge.svg", "spinner.gif"] {
            let thumb =
                decode(&dir.join(name), THUMB_SIDE).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert!(i32::from(thumb.size(0).width) <= THUMB_SIDE as i32, "{name}");
        }
        assert!(decode(&dir.join("broken.png"), THUMB_SIDE).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_formats() {
        assert_eq!(clipboard_format(Path::new("a.PNG")), Some(ImageFormat::Png));
        assert_eq!(clipboard_format(Path::new("a.jpeg")), Some(ImageFormat::Jpeg));
        assert_eq!(clipboard_format(Path::new("a.txt")), None);
    }
}
