//! The images of a chat, the way Claude's app finds them: files an agent
//! read (Read of a png, Codex's "View shot.png"), files it wrote or edited
//! with an image extension, images a tool returned (the adapters save them
//! and leave `[image: <path>]` in the output) and image paths a command
//! printed, when the file is there. Each shows as a small thumbnail at the
//! end of its activity line and step row; a click opens the full-screen
//! viewer on every image of the chat, in order.
//!
//! Pure data: no GPUI.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bhippi_protocol::{FileChange, ToolKind};
use serde_json::Value;

use crate::file_cards::{FileAction, path_key, resolve_path, tool_files};
use crate::transcript::{ToolCall, ToolState, Transcript, TranscriptItem};

/// Extensions shown as images: every picture format Bhippi decodes
/// (`bhippi_formats::picture`, UI fixes U14).
pub const IMAGE_EXTENSIONS: &[&str] = bhippi_protocol::PICTURE_EXTENSIONS;

/// The marker the adapters leave in a tool's output for an image it
/// returned: `[image: C:\…\bhippi-images\3f2a….png]`.
pub const IMAGE_MARKER: &str = "[image: ";

/// Most thumbnails on one line before "+N".
pub const MAX_THUMBS: usize = 4;

/// One image of the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatImage {
    /// Full path (resolved against the chat's folder).
    pub path: PathBuf,
    /// The step it came from ("Read shot.png", "You attached").
    pub caption: String,
}

impl ChatImage {
    /// "shot.png".
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

/// Whether a path names an image file by its extension.
pub fn is_image_name(path: &str) -> bool {
    let name = path.trim().trim_end_matches(['"', '\'', '`']);
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => {
            let ext = ext.to_ascii_lowercase();
            IMAGE_EXTENSIONS.contains(&ext.as_str())
        }
        _ => false,
    }
}

/// The images one tool call read, made or returned, in order, without
/// repeats. `reported` are the `FileChanged` events after it; `dir` is the
/// chat's folder (for relative paths). A running or failed call has none.
pub fn tool_images(
    tool: &ToolCall,
    reported: &[(String, FileChange)],
    dir: Option<&Path>,
) -> Vec<PathBuf> {
    if tool.state != ToolState::Ok {
        return Vec::new();
    }
    let mut found: Vec<PathBuf> = Vec::new();
    let add = |found: &mut Vec<PathBuf>, path: PathBuf| {
        // An image from a since-deleted worktree shows its kept copy.
        let path = bhippi_protocol::existing_or_kept(path);
        let key = path_key(&path.to_string_lossy());
        if !found.iter().any(|p| path_key(&p.to_string_lossy()) == key) {
            found.push(path);
        }
    };
    // A read of an image file (Claude's Read, Codex's imageView).
    if tool.kind == ToolKind::Read {
        if let Some(path) = input_path(tool).filter(|p| is_image_name(p)) {
            add(&mut found, resolve_path(&path, dir));
        } else if let Some(path) = tool.title.trim().strip_prefix("View ")
            && is_image_name(path)
        {
            add(&mut found, resolve_path(path, dir));
        }
    }
    // Files written or edited with an image extension.
    for card in tool_files(tool, reported) {
        if card.action != FileAction::Deleted && is_image_name(&card.path) {
            add(&mut found, resolve_path(&card.path, dir));
        }
    }
    // Images the tool returned. A read already shows its file: the copy
    // the agent was handed is the same picture.
    if found.is_empty() {
        for path in marked_images(&tool.output) {
            let resolved = resolve_path(&path, dir);
            // Shell output often quotes source examples like [image: <path>].
            if tool.kind != ToolKind::Bash || (is_image_name(&path) && resolved.is_file()) {
                add(&mut found, resolved);
            }
        }
    }
    // Image paths a command printed, when the file exists.
    if found.is_empty() && tool.kind == ToolKind::Bash {
        for path in printed_images(tool, dir) {
            add(&mut found, path);
        }
    }
    found
}

/// The path in a tool's JSON input (`file_path`, `path`).
fn input_path(tool: &ToolCall) -> Option<String> {
    let raw = tool.input.as_deref()?.trim();
    let value: Value = serde_json::from_str(raw).ok()?;
    let text = |k: &str| value.get(k).and_then(Value::as_str).map(str::trim);
    text("file_path").or_else(|| text("path")).filter(|p| !p.is_empty()).map(str::to_owned)
}

/// The paths in `[image: <path>]` markers.
pub fn marked_images(output: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = output;
    while let Some(at) = rest.find(IMAGE_MARKER) {
        let after = &rest[at + IMAGE_MARKER.len()..];
        let Some(end) = after.find(']') else { break };
        let path = after[..end].trim();
        if !path.is_empty() {
            out.push(path.to_string());
        }
        rest = &after[end..];
    }
    out
}

/// Image paths in `text` (a command's output), in order: quoted paths
/// (which may hold spaces) and plain words, with wrappers and trailing
/// punctuation cut. Whether the files exist is not checked here.
pub fn image_paths_in(text: &str) -> Vec<String> {
    const SPLIT: &[char] =
        &['"', '\'', '`', '(', ')', '[', ']', '<', '>', '=', ',', ';', '|', '{', '}'];
    let mut out: Vec<String> = Vec::new();
    let mut push = |candidate: &str| {
        let c = candidate.trim().trim_end_matches(['.', ':', '!', '?']);
        if c.len() > 4 && is_image_name(c) && !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    };
    for line in text.lines().take(400) {
        // Quoted: "C:\My shots\a.png".
        for quote in ['"', '\'', '`'] {
            let parts: Vec<&str> = line.split(quote).collect();
            for (ix, part) in parts.iter().enumerate() {
                if ix % 2 == 1 && ix + 1 < parts.len() {
                    push(part);
                }
            }
        }
        // Outside quotes: words. (A quoted path with spaces is one path,
        // not its last word again.)
        let mut bare = String::with_capacity(line.len());
        let mut open: Option<char> = None;
        for ch in line.chars() {
            match open {
                Some(q) if ch == q => {
                    open = None;
                    bare.push(' ');
                }
                Some(_) => {}
                None if matches!(ch, '"' | '`') => {
                    open = Some(ch);
                    bare.push(' ');
                }
                None => bare.push(ch),
            }
        }
        // An unclosed quote hid the rest of the line: scan the whole line then.
        let scan = if open.is_some() { line } else { bare.as_str() };
        for word in scan.split(|c: char| c.is_whitespace() || SPLIT.contains(&c)) {
            push(word);
        }
        // "Saved: shot.png" leaves "Saved:"; a URL is not a file.
    }
    out.retain(|p| !p.contains("://"));
    out
}

/// Call id, working folder and output hash.
type PrintedKey = (String, Option<PathBuf>, u64);

thread_local! {
    /// Image paths a finished command printed, by call id and output
    /// length (asking the disk once, not on every frame).
    static PRINTED: RefCell<HashMap<PrintedKey, (Vec<PathBuf>, std::time::Instant)>> =
        RefCell::new(HashMap::new());
}

/// How long "none of those files exist" is trusted: a command can print a
/// path a moment before its file is written.
const RECHECK_MISSING: std::time::Duration = std::time::Duration::from_secs(2);

/// The existing image files a command's output names.
fn printed_images(tool: &ToolCall, dir: Option<&Path>) -> Vec<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    tool.output.hash(&mut hash);
    let key = (tool.tool_call_id.clone(), dir.map(Path::to_path_buf), hash.finish());
    let hit = PRINTED.with(|c| {
        c.borrow()
            .get(&key)
            .filter(|(found, at)| !found.is_empty() || at.elapsed() < RECHECK_MISSING)
            .map(|(found, _)| found.clone())
    });
    if let Some(hit) = hit {
        return hit;
    }
    let found: Vec<PathBuf> = image_paths_in(&tool.output)
        .into_iter()
        .map(|p| resolve_path(&p, dir))
        .filter(|p| p.is_file())
        .take(24)
        .collect();
    PRINTED.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 2_000 {
            c.clear();
        }
        c.insert(key, (found.clone(), std::time::Instant::now()));
    });
    found
}

/// The caption of a tool's images: its step label ("Read shot.png").
pub fn tool_caption(tool: &ToolCall) -> String {
    let label = crate::steps::step_label(tool);
    match label.subject {
        Some(subject) => format!("{} {subject}", label.verb),
        None => label.verb,
    }
}

/// Every image of the chat in order: the user's attached images and each
/// step's images. A file shown twice is listed once (where first seen).
pub fn chat_images(transcript: &Transcript, dir: Option<&Path>) -> Vec<ChatImage> {
    let mut out: Vec<ChatImage> = Vec::new();
    let mut push = |path: PathBuf, caption: &str| {
        let key = path_key(&path.to_string_lossy());
        if !out.iter().any(|i| path_key(&i.path.to_string_lossy()) == key) {
            out.push(ChatImage { path, caption: caption.to_string() });
        }
    };
    for item in transcript.items() {
        match item {
            TranscriptItem::User(message) => {
                for file in message.files.iter().filter(|f| is_image_name(f)) {
                    push(resolve_path(file, dir), "You attached");
                }
            }
            TranscriptItem::Tool(tool) => {
                let images = tool_images(tool, transcript.file_changes(&tool.tool_call_id), dir);
                if images.is_empty() {
                    continue;
                }
                let caption = tool_caption(tool);
                for path in images {
                    push(path, &caption);
                }
            }
            _ => {}
        }
    }
    out
}

/// Where `path` is in `images` (case- and separator-blind).
pub fn index_of(images: &[ChatImage], path: &Path) -> Option<usize> {
    let key = path_key(&path.to_string_lossy());
    images.iter().position(|i| path_key(&i.path.to_string_lossy()) == key)
}

/// "3 of 12".
pub fn position_label(index: usize, total: usize) -> String {
    format!("{} of {total}", index + 1)
}

/// How many thumbnails a line with `count` images draws, and the "+N"
/// after them (0: none).
pub fn thumb_split(count: usize) -> (usize, usize) {
    if count <= MAX_THUMBS { (count, 0) } else { (MAX_THUMBS, count - MAX_THUMBS) }
}

/// The size an image of `size` is drawn at to fit `area` (never enlarged),
/// keeping its shape.
pub fn fit_size(size: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    let (w, h) = (size.0.max(1.), size.1.max(1.));
    let scale = (area.0 / w).min(area.1 / h).min(1.);
    (w * scale, h * scale)
}

/// The image files a pasted text names, when it is nothing else: one
/// absolute path of an existing image file per line (quotes allowed). This
/// is what Windows puts on the clipboard for a screenshot or a copied file.
pub fn pasted_image_files(text: &str) -> Option<Vec<PathBuf>> {
    let mut files = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let path = PathBuf::from(line.trim_matches('"'));
        if !path.is_absolute() || image_format(&path).is_none() || !path.is_file() {
            return None;
        }
        files.push(path);
    }
    (!files.is_empty()).then_some(files)
}

/// The format of an image file, by its extension.
pub fn image_format(path: &std::path::Path) -> Option<gpui::ImageFormat> {
    use gpui::ImageFormat as F;
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => F::Png,
        "jpg" | "jpeg" => F::Jpeg,
        "webp" => F::Webp,
        "gif" => F::Gif,
        "bmp" => F::Bmp,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_protocol::AgentEvent;

    #[test]
    fn a_pasted_screenshot_path_is_its_picture() {
        let dir = std::env::temp_dir().join(format!("bhippi-paste-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shot = dir.join("{3ADF2FB9} clip.png");
        std::fs::write(&shot, b"png").unwrap();
        let text = shot.to_string_lossy().into_owned();
        assert_eq!(pasted_image_files(&text), Some(vec![shot.clone()]));
        assert_eq!(
            pasted_image_files(&format!(
                "\"{text}\"
"
            )),
            Some(vec![shot.clone()])
        );
        // Words round it, a file that is gone, a file that is no image or a
        // relative name: ordinary text.
        assert_eq!(pasted_image_files(&format!("see {text}")), None);
        assert_eq!(pasted_image_files(&dir.join("gone.png").to_string_lossy()), None);
        let notes = dir.join("notes.txt");
        std::fs::write(&notes, b"x").unwrap();
        assert_eq!(pasted_image_files(&notes.to_string_lossy()), None);
        assert_eq!(pasted_image_files("clip.png"), None);
        assert_eq!(pasted_image_files(""), None);
        assert_eq!(image_format(&shot), Some(gpui::ImageFormat::Png));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tool(kind: ToolKind, title: &str, input: Option<&str>, output: &str) -> ToolCall {
        ToolCall {
            tool_call_id: format!("t-{title}-{}", output.len()),
            kind,
            title: title.into(),
            input: input.map(str::to_owned),
            output: output.into(),
            state: ToolState::Ok,
        }
    }

    #[test]
    fn image_names() {
        assert!(is_image_name("shot.png"));
        assert!(is_image_name("C:\\a\\B.JPEG"));
        assert!(is_image_name("docs/x.webp"));
        assert!(is_image_name("\"a.gif\""));
        assert!(!is_image_name(".png"));
        // Every picture format counts (U14), SVG and textures included.
        assert!(is_image_name("a.svg"));
        assert!(is_image_name("sky.EXR"));
        assert!(is_image_name("t/albedo.ktx2"));
        assert!(!is_image_name("png"));
        assert!(!is_image_name("main.rs"));
    }

    #[test]
    fn a_read_of_an_image_shows_its_file() {
        let dir = Path::new("D:\\proj");
        let read = tool(ToolKind::Read, "Read shot.png", Some(r#"{"file_path":"shot.png"}"#), "");
        assert_eq!(tool_images(&read, &[], Some(dir)), [dir.join("shot.png")]);
        // The image the agent was handed is the same picture: one thumb.
        let read = tool(
            ToolKind::Read,
            "Read",
            Some(r#"{"file_path":"D:\\proj\\a.jpg"}"#),
            "[image: C:\\Temp\\bhippi-images\\ab.png]",
        );
        assert_eq!(tool_images(&read, &[], Some(dir)), [PathBuf::from("D:\\proj\\a.jpg")]);
        // A code file is no image.
        let code = tool(ToolKind::Read, "Read", Some(r#"{"file_path":"main.rs"}"#), "fn main");
        assert!(tool_images(&code, &[], Some(dir)).is_empty());
        // Codex's imageView: the path is in the title.
        let view = tool(ToolKind::Read, "View ./out/plot.png", None, "");
        assert_eq!(tool_images(&view, &[], Some(dir)), [dir.join("out").join("plot.png")]);
    }

    #[test]
    fn images_written_or_edited_show() {
        let write = tool(
            ToolKind::Edit,
            "Write",
            Some(r#"{"file_path":"assets/logo.png","content":"x"}"#),
            "",
        );
        let dir = Path::new("D:\\proj");
        assert_eq!(tool_images(&write, &[], Some(dir)), [dir.join("assets").join("logo.png")]);
        // A deleted image is gone.
        let reported = vec![("D:\\proj\\old.png".to_string(), FileChange::Deleted)];
        let delete = tool(ToolKind::Edit, "Delete", None, "");
        assert!(tool_images(&delete, &reported, Some(dir)).is_empty());
        // An image a tool reported changing (ACP).
        let reported = vec![("D:\\proj\\new.webp".to_string(), FileChange::Created)];
        let other = tool(ToolKind::Other, "Generate", None, "");
        assert_eq!(
            tool_images(&other, &reported, Some(dir)),
            [PathBuf::from("D:\\proj\\new.webp")]
        );
    }

    #[test]
    fn images_a_tool_returned_show() {
        let shot = tool(
            ToolKind::Mcp,
            "screenshot",
            Some("{}"),
            "Took a screenshot\n[image: C:\\Temp\\bhippi-images\\3f.png]\n[image: C:\\Temp\\bhippi-images\\40.png]",
        );
        assert_eq!(
            tool_images(&shot, &[], None),
            [
                PathBuf::from("C:\\Temp\\bhippi-images\\3f.png"),
                PathBuf::from("C:\\Temp\\bhippi-images\\40.png")
            ]
        );
        // Not finished: nothing yet.
        let mut running = shot.clone();
        running.state = ToolState::Running;
        assert!(tool_images(&running, &[], None).is_empty());
    }

    #[test]
    fn paths_in_output_are_found_in_every_form() {
        let text = "Saved to C:\\shots\\a.png.\n\
            wrote \"D:\\My Shots\\b c.jpg\" ok\n\
            ![plot](out/plot.webp) and `./x.gif`\n\
            see https://example.com/y.png\n\
            path=assets/z.PNG, done: e.bmp:";
        assert_eq!(
            image_paths_in(text),
            [
                "C:\\shots\\a.png",
                "D:\\My Shots\\b c.jpg",
                "./x.gif",
                "out/plot.webp",
                "assets/z.PNG",
                "e.bmp"
            ]
        );
    }

    #[test]
    fn a_command_shows_printed_images_that_exist() {
        let dir = std::env::temp_dir().join(format!("bhippi-img-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("real.png"), b"x").unwrap();
        let run = tool(
            ToolKind::Bash,
            "Take shots",
            Some(r#"{"command":"shoot"}"#),
            "saved real.png\nsaved missing.png",
        );
        assert_eq!(tool_images(&run, &[], Some(&dir)), [dir.join("real.png")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_chat_lists_every_image_once_in_order() {
        let mut t = Transcript::default();
        let events = vec![
            AgentEvent::UserMessage {
                message_id: "u1".into(),
                text: "look".into(),
                files: vec!["C:\\p\\pasted.png".into(), "C:\\p\\notes.txt".into()],
            },
            AgentEvent::ToolStart {
                tool_call_id: "r1".into(),
                kind: ToolKind::Read,
                title: "Read a.png".into(),
                input: Some(r#"{"file_path":"a.png"}"#.into()),
            },
            AgentEvent::ToolEnd { tool_call_id: "r1".into(), ok: true, output: None },
            AgentEvent::ToolStart {
                tool_call_id: "r2".into(),
                kind: ToolKind::Read,
                title: "Read A.PNG".into(),
                input: Some(r#"{"file_path":"./A.PNG"}"#.into()),
            },
            AgentEvent::ToolEnd { tool_call_id: "r2".into(), ok: true, output: None },
        ];
        for e in events {
            t.apply(&e);
        }
        let dir = Path::new("C:\\p");
        let images = chat_images(&t, Some(dir));
        let paths: Vec<_> = images.iter().map(|i| i.path.clone()).collect();
        if cfg!(windows) {
            assert_eq!(paths, [PathBuf::from("C:\\p\\pasted.png"), dir.join("a.png")]);
        }
        assert_eq!(images[0].caption, "You attached");
        assert_eq!(index_of(&images, &dir.join("a.png")), Some(1));
        assert_eq!(images[1].name(), "a.png");
    }

    #[test]
    fn thumbs_and_fit() {
        assert_eq!(thumb_split(3), (3, 0));
        assert_eq!(thumb_split(9), (4, 5));
        assert_eq!(position_label(128, 131), "129 of 131");
        assert_eq!(fit_size((4000., 2000.), (1000., 800.)), (1000., 500.));
        assert_eq!(fit_size((100., 50.), (1000., 800.)), (100., 50.));
    }
}
