//! Attached files, the way agents take them: images read (and shrunk when
//! too big) for agents that accept image input, every other file as its
//! absolute path in the prompt text.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use bhippi_protocol::{UserInput, image_media_type};

/// Longest side an image is sent at; bigger ones are scaled down.
pub(crate) const MAX_IMAGE_SIDE: u32 = 2000;
/// Largest image file sent as it is; bigger ones are re-encoded smaller.
pub(crate) const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// An image ready to embed: its MIME type and bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageData {
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

impl ImageData {
    pub(crate) fn base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }
}

/// The input's files split into images and everything else, in order.
pub(crate) fn split(input: &UserInput) -> (Vec<PathBuf>, Vec<PathBuf>) {
    input.files.iter().cloned().partition(|f| bhippi_protocol::is_image_path(f))
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The prompt text with `files` listed after it as absolute paths (for the
/// model to read itself); folders (referenced with `@dir/`) under a heading
/// of their own.
pub(crate) fn text_with_files(text: &str, files: &[PathBuf]) -> String {
    let mut text = text.to_owned();
    let (dirs, files): (Vec<&PathBuf>, Vec<&PathBuf>) = files.iter().partition(|f| f.is_dir());
    for (heading, list) in [("Attached files:", files), ("Referenced folders:", dirs)] {
        if list.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(heading);
        for file in list {
            text.push_str("\n- ");
            text.push_str(&absolute(file).to_string_lossy());
        }
    }
    text
}

/// Reads an image to send inline. Files within the limits go as they are;
/// bigger ones are scaled to fit [`MAX_IMAGE_SIDE`] and re-encoded (PNG,
/// or JPEG when the PNG is still too big).
pub(crate) fn load_image(path: &Path) -> Result<ImageData, String> {
    let media_type = image_media_type(path).ok_or("not an image file")?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (w, h) = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|e| e.to_string())?;
    if bytes.len() <= MAX_IMAGE_BYTES && w.max(h) <= MAX_IMAGE_SIDE {
        return Ok(ImageData { media_type, bytes });
    }
    shrink(&bytes)
}

/// Decodes, scales down to fit and re-encodes an image.
pub(crate) fn shrink(bytes: &[u8]) -> Result<ImageData, String> {
    let image = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let image = if image.width().max(image.height()) > MAX_IMAGE_SIDE {
        image.resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    if png.len() <= MAX_IMAGE_BYTES {
        return Ok(ImageData { media_type: "image/png", bytes: png });
    }
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(image.to_rgb8())
        .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(ImageData { media_type: "image/jpeg", bytes: jpeg })
}

/// A path to an image within the limits, for agents that read the file
/// themselves: the file itself, or a smaller copy in the temp folder.
pub(crate) fn local_image(path: &Path) -> PathBuf {
    let path = absolute(path);
    let Ok(data) = load_image(&path) else { return path };
    let Ok(original) = std::fs::read(&path) else { return path };
    if data.bytes == original {
        return path;
    }
    let ext = if data.media_type == "image/png" { "png" } else { "jpg" };
    let dir = std::env::temp_dir().join("bhippi-attachments");
    let copy = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&copy, &data.bytes)) {
        Ok(()) => copy,
        Err(_) => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 7]));
        let mut out = Vec::new();
        image.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-attach-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn folders_are_listed_apart_from_files() {
        let file = temp("a.txt", b"x");
        let dir = file.parent().unwrap().to_path_buf();
        let text = text_with_files("look", &[file.clone(), dir.clone()]);
        let files_at = text.find("Attached files:").unwrap();
        let dirs_at = text.find("Referenced folders:").unwrap();
        assert!(files_at < dirs_at);
        assert!(text[dirs_at..].contains(&*absolute(&dir).to_string_lossy()));
        assert_eq!(text_with_files("plain", &[]), "plain");
    }

    #[test]
    fn small_images_go_as_they_are() {
        let bytes = png(4, 3);
        let path = temp("a.png", &bytes);
        let data = load_image(&path).unwrap();
        assert_eq!(data, ImageData { media_type: "image/png", bytes });
        assert_eq!(local_image(&path), absolute(&path));
    }

    #[test]
    fn big_images_are_scaled_to_fit() {
        let path = temp("big.png", &png(2600, 1300));
        let data = load_image(&path).unwrap();
        let image = image::load_from_memory(&data.bytes).unwrap();
        assert_eq!((image.width(), image.height()), (2000, 1000));
        let copy = local_image(&path);
        assert_ne!(copy, absolute(&path));
        assert_eq!(image::image_dimensions(&copy).unwrap(), (2000, 1000));
    }

    #[test]
    fn files_are_listed_after_the_text() {
        let input = UserInput {
            text: "look".into(),
            files: vec!["C:\\x\\a.rs".into(), "C:\\x\\b.PNG".into()],
            ..Default::default()
        };
        let (images, others) = split(&input);
        assert_eq!(images, [PathBuf::from("C:\\x\\b.PNG")]);
        let text = text_with_files(&input.text, &others);
        assert!(
            text.starts_with("look\n\nAttached files:\n- ") && text.ends_with("a.rs"),
            "{text}"
        );
        assert_eq!(text_with_files("hi", &[]), "hi");
    }
}
