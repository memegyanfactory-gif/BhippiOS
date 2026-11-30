//! Images a tool returned (a screenshot, Claude's Read of a png): saved
//! once to a cache folder and left in the tool's output as
//! `[image: <path>]`, so the chat can show them as thumbnails (the bytes
//! never travel in the event stream).

use std::hash::{Hash as _, Hasher as _};
use std::path::PathBuf;

use base64::Engine as _;
use serde_json::Value;

/// Base64 text longer than this (about 30 MB of image) is not kept.
const MAX_BASE64: usize = 40 * 1024 * 1024;

/// Where returned images are kept.
pub fn image_dir() -> PathBuf {
    std::env::temp_dir().join("bhippi-images")
}

/// The output text for an image content block: `[image: <path>]` once
/// saved, `[image]` when it carries no data or cannot be saved. Takes
/// Claude's shape (`source: {data, media_type}`) and MCP/ACP's
/// (`data`, `mimeType`).
pub(crate) fn image_text(block: &Value) -> String {
    save_image(block)
        .map_or_else(|| "[image]".to_owned(), |path| format!("[image: {}]", path.display()))
}

fn save_image(block: &Value) -> Option<PathBuf> {
    let source = block.get("source").unwrap_or(block);
    let data = source.get("data").and_then(Value::as_str)?;
    if data.is_empty() || data.len() > MAX_BASE64 {
        return None;
    }
    let mime = source
        .get("media_type")
        .or_else(|| source.get("mimeType"))
        .and_then(Value::as_str)
        .unwrap_or("image/png");
    let ext = match mime {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "png",
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    let dir = image_dir();
    let path = dir.join(format!("{:016x}.{ext}", hasher.finish()));
    if path.is_file() {
        return Some(path);
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn returned_images_are_saved_once() {
        let data = base64::engine::general_purpose::STANDARD.encode(b"fake png bytes 1");
        let claude = json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } });
        let text = image_text(&claude);
        let path = text.strip_prefix("[image: ").and_then(|t| t.strip_suffix(']')).unwrap();
        assert!(path.ends_with(".png"));
        assert_eq!(std::fs::read(path).unwrap(), b"fake png bytes 1");
        // The same picture again: the same file.
        assert_eq!(image_text(&claude), text);
        let mcp = json!({ "type": "image", "data": data, "mimeType": "image/jpeg" });
        assert!(image_text(&mcp).ends_with(".jpg]"));
        // No data: the plain placeholder.
        assert_eq!(image_text(&json!({ "type": "image" })), "[image]");
        assert_eq!(image_text(&json!({ "type": "image", "data": "%%%" })), "[image]");
    }
}
