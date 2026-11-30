//! Files attached to the next message: picked with the Windows file dialog
//! (the + menu), pasted from the clipboard (an image, Ctrl+V) or dropped on
//! the composer. They show as chips above the input (images with a
//! thumbnail) and go out with the message.

use std::path::{Path, PathBuf};

use bhippi_protocol::is_image_path;
use gpui::{
    Context, Div, ExternalPaths, ImageFormat, ObjectFit, PathPromptOptions, StyledImage as _, div,
    img, prelude::*, px,
};

use super::{COLUMN_WIDTH, ChatView};
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{ICON_XS, RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, Theme};

/// The side of an image chip's thumbnail.
pub const THUMB: f32 = 40.;
/// Most files one message carries.
pub const MAX_ATTACHMENTS: usize = 20;

/// Where pasted images are saved before they are sent.
pub fn paste_dir() -> PathBuf {
    std::env::temp_dir().join("bhippi-attachments")
}

/// The file extension for a pasted image, when agents take that format.
pub fn paste_extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
    }
}

/// Saves pasted image bytes as a file to attach.
pub fn save_pasted(format: ImageFormat, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = paste_dir();
    std::fs::create_dir_all(&dir)?;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "pasted-{}-{}-{n}.{}",
        bhippi_protocol::now_ms(),
        std::process::id(),
        paste_extension(format)
    );
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// Adds `new` files to `list`: files only (no folders), no duplicates, at
/// most [`MAX_ATTACHMENTS`]. Returns how many were added.
pub fn merge(list: &mut Vec<PathBuf>, new: impl IntoIterator<Item = PathBuf>) -> usize {
    let before = list.len();
    for path in new {
        if list.len() >= MAX_ATTACHMENTS {
            break;
        }
        if path.is_dir() || list.contains(&path) {
            continue;
        }
        list.push(path);
    }
    list.len() - before
}

/// A chip's text: the file name, or `file.rs:12-30` for lines attached
/// from the code editor.
fn file_name(path: &Path) -> String {
    if let Some((label, _)) = bhippi_protocol::editor_context::context_label(path) {
        return label;
    }
    path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

/// A chip's icon: a file, or code / a comment from the code editor.
fn chip_icon(path: &Path) -> Icon {
    match bhippi_protocol::editor_context::context_label(path) {
        Some((_, true)) => Icon::Message,
        Some((_, false)) => Icon::Code,
        None => Icon::File,
    }
}

impl ChatView {
    /// The files attached to the next message.
    pub fn attachments(&self) -> &[PathBuf] {
        &self.attachments
    }

    /// Attaches files to the next message (folders and duplicates are skipped).
    pub fn add_attachments(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if merge(&mut self.attachments, paths) > 0 {
            cx.notify();
        }
    }

    pub fn remove_attachment(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.attachments.len() {
            self.attachments.remove(ix);
            cx.notify();
        }
    }

    /// Takes the attachments for a message being sent.
    pub(super) fn take_attachments(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.attachments)
    }

    /// "Attach files": the Windows file dialog, several files at once.
    pub(super) fn pick_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |this, cx| this.add_attachments(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// An image pasted into the composer (Ctrl+V with an image on the
    /// clipboard): saved to a file and attached.
    pub(super) fn paste_image(
        &mut self,
        format: ImageFormat,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) {
        match save_pasted(format, bytes) {
            Ok(path) => self.add_attachments([path], cx),
            Err(err) => eprintln!("could not keep the pasted image: {err}"),
        }
    }

    /// Files dropped on the composer.
    pub(super) fn drop_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        self.add_attachments(paths.paths().iter().cloned(), cx);
    }

    /// The attachment chips above the input, or nothing.
    pub(super) fn render_attachments(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.attachments.is_empty() {
            return None;
        }
        let chips = self.attachments.iter().enumerate().map(|(ix, path)| {
            let image = is_image_path(path);
            let hover = theme.bg_hover;
            let remove = div()
                .id(("attachment-remove", ix))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded(px(RADIUS_SM - 2.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(icon(Icon::Close).size(px(ICON_XS)).text_color(theme.text_faint))
                .tooltip(tooltip("Remove"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove_attachment(ix, cx);
                }));
            let lead = if image {
                img(path.clone())
                    .flex_none()
                    .size(px(THUMB))
                    .rounded(px(RADIUS_SM - 2.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            } else {
                icon(chip_icon(&path))
                    .flex_none()
                    .size(px(14.))
                    .text_color(theme.text_muted)
                    .into_any_element()
            };
            div()
                .id(("attachment", ix))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .when(image, |d| d.p(px(3.)).pr(px(2.)))
                .when(!image, |d| d.h(px(28.)).pl(px(SPACE_SM)).pr(px(2.)))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .tooltip(tooltip(path.to_string_lossy().into_owned()))
                .child(lead)
                .child(div().max_w(px(180.)).truncate().child(file_name(path)))
                .child(remove)
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(SPACE_SM))
                .w_full()
                .max_w(px(COLUMN_WIDTH))
                .px(px(SPACE_XS))
                .pb(px(SPACE_XS))
                .children(chips),
        )
    }
}

/// The files of a sent message, under its bubble.
pub(super) fn sent_files(files: &[String], theme: &Theme) -> Option<Div> {
    if files.is_empty() {
        return None;
    }
    let chips = files.iter().map(|file| {
        let path = PathBuf::from(file);
        let lead = if is_image_path(&path) && path.exists() {
            img(path.clone())
                .flex_none()
                .size(px(THUMB))
                .rounded(px(RADIUS_SM - 2.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            icon(chip_icon(&path))
                .flex_none()
                .size(px(14.))
                .text_color(theme.text_muted)
                .into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .p(px(3.))
            .pr(px(SPACE_SM))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(lead)
            .child(div().max_w(px(200.)).truncate().child(file_name(&path)))
    });
    Some(div().flex().flex_wrap().justify_end().gap(px(SPACE_SM)).w_full().children(chips))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_skips_folders_and_duplicates() {
        let dir = std::env::temp_dir();
        let mut list = vec![PathBuf::from("C:\\a.png")];
        let added =
            merge(&mut list, [PathBuf::from("C:\\a.png"), dir.clone(), PathBuf::from("C:\\b.rs")]);
        assert_eq!(added, 1);
        assert_eq!(list, [PathBuf::from("C:\\a.png"), PathBuf::from("C:\\b.rs")]);
        let many = (0..40).map(|i| PathBuf::from(format!("C:\\f{i}.txt")));
        merge(&mut list, many);
        assert_eq!(list.len(), MAX_ATTACHMENTS);
    }

    #[test]
    fn pasted_images_become_files() {
        let path = save_pasted(ImageFormat::Png, b"not really a png").unwrap();
        assert!(path.starts_with(paste_dir()));
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(is_image_path(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"not really a png");
        let _ = std::fs::remove_file(path);
    }
}
