//! Image thumbnails in the chat, as in Claude's app: a row of small
//! squares at the end of an activity line and of a step row (the images
//! those steps read or made; up to four, then "+N"), attached images as
//! thumbnails in the composer (× on hover, the name in the tooltip) and
//! under a sent message. A click opens the full-screen viewer on every
//! image of the chat ([`ChatViewEvent::OpenImage`]).

use std::path::{Path, PathBuf};

use bhippi_protocol::is_picture_path as is_image_path;
use gpui::{AnyElement, Div, ObjectFit, SharedString, StyledImage as _, div, img, prelude::*, px};

use super::{ChatView, ChatViewEvent};
use crate::file_cards::path_key;
use crate::icons::{Icon, icon};
use crate::image_load::{THUMB_SIDE, scaled_source};
use crate::images::{ChatImage, chat_images, index_of, thumb_split, tool_images};
use crate::kit::tooltip;
use crate::theme::{ICON_XS, RADIUS_SM, SPACE_SM, TEXT_META, Theme};
use crate::transcript::ToolCall;

/// A thumbnail on an activity line.
const LINE_THUMB: f32 = 24.;
/// A thumbnail on a step row.
const STEP_THUMB: f32 = 20.;
/// A sent message's image under its bubble.
const SENT_THUMB: f32 = 96.;

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

/// A square thumbnail of `path`, decoded off the UI thread; a muted tile
/// while it loads or when the file is gone.
fn thumb(path: &Path, side: f32, radius: f32, theme: &Theme) -> Div {
    let tile = theme.code_bg;
    let faint = theme.text_faint;
    let glyph = (side * 0.5).clamp(10., 22.);
    let source = path.to_path_buf();
    div()
        .flex_none()
        .size(px(side))
        .rounded(px(radius))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .bg(tile)
        .child(
            img(scaled_source(path, THUMB_SIDE))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(move || div().size_full().bg(tile).into_any_element())
                .with_fallback(move || {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(tile)
                        .id(SharedString::from(format!("failed-{}", source.display())))
                        .tooltip(tooltip(format!(
                            "{} · {}",
                            file_name(&source),
                            crate::image_load::failure_reason(&source)
                        )))
                        .child(icon(Icon::FileImage).size(px(glyph)).text_color(faint))
                        .into_any_element()
                }),
        )
}

impl ChatView {
    /// Every image of the chat, in order (what the viewer pages through).
    pub fn chat_images(&self) -> Vec<ChatImage> {
        chat_images(&self.transcript, self.folder.as_deref())
    }

    /// The images one step read or made.
    pub(super) fn tool_thumb_paths(&self, tool: &ToolCall) -> Vec<PathBuf> {
        tool_images(tool, self.transcript.file_changes(&tool.tool_call_id), self.folder.as_deref())
    }

    /// Opens the viewer on `path`: among the chat's images, or alone
    /// (`extra` are the images it pages through then, e.g. the composer's).
    pub(super) fn open_image(
        &mut self,
        path: &Path,
        extra: &[PathBuf],
        cx: &mut gpui::Context<Self>,
    ) {
        let mut images = self.chat_images();
        let index = match index_of(&images, path) {
            Some(ix) => ix,
            None => {
                let list = if extra.is_empty() { vec![path.to_path_buf()] } else { extra.to_vec() };
                images = list
                    .into_iter()
                    .map(|path| ChatImage { path, caption: "Attached".to_string() })
                    .collect();
                index_of(&images, path).unwrap_or(0)
            }
        };
        cx.emit(ChatViewEvent::OpenImage { images, index });
    }

    /// A row of clickable thumbnails (up to four, then "+N").
    fn thumb_row(
        &self,
        id: &str,
        paths: &[PathBuf],
        side: f32,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        if paths.is_empty() {
            return None;
        }
        let (shown, more) = thumb_split(paths.len());
        let ring = theme.text_faint;
        let mut row = div().flex().flex_none().items_center().gap(px(4.)).ml(px(4.));
        for (ix, path) in paths.iter().take(shown).enumerate() {
            let open = path.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("thumb-{id}-{ix}")))
                    .flex_none()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.opacity(0.85))
                    .tooltip(tooltip(file_name(path)))
                    .child(thumb(path, side, 4., theme).hover(move |s| s.border_color(ring)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_image(&open, &[], cx);
                    })),
            );
        }
        if more > 0 {
            // "+5": opens the first of those not shown.
            let open = paths[shown].clone();
            let hover = theme.text;
            row = row.child(
                div()
                    .id(SharedString::from(format!("thumb-{id}-more")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(side))
                    .min_w(px(side))
                    .px(px(4.))
                    .rounded(px(4.))
                    .bg(theme.code_bg)
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(hover))
                    .child(format!("+{more}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_image(&open, &[], cx);
                    })),
            );
        }
        Some(row.into_any_element())
    }

    /// The thumbnails at the end of a step group's activity line.
    pub(super) fn group_thumbs(
        &self,
        key: &str,
        tools: &[&ToolCall],
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        let mut paths: Vec<PathBuf> = Vec::new();
        for tool in tools {
            for path in self.tool_thumb_paths(tool) {
                let k = path_key(&path.to_string_lossy());
                if !paths.iter().any(|p| path_key(&p.to_string_lossy()) == k) {
                    paths.push(path);
                }
            }
        }
        self.thumb_row(key, &paths, LINE_THUMB, theme, cx)
    }

    /// The thumbnails on one step row.
    pub(super) fn step_thumbs(
        &self,
        tool: &ToolCall,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        let paths = self.tool_thumb_paths(tool);
        self.thumb_row(&format!("step-{}", tool.tool_call_id), &paths, STEP_THUMB, theme, cx)
    }

    /// An attached image in the composer: its thumbnail only, × on hover,
    /// the name in the tooltip; a click opens it in the viewer.
    pub(super) fn attachment_thumb(
        &self,
        ix: usize,
        path: &Path,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let side = super::attach::THUMB;
        let group = SharedString::from(format!("attachment-thumb-{ix}"));
        let open = path.to_path_buf();
        let all: Vec<PathBuf> =
            self.attachments.iter().filter(|p| is_image_path(p)).cloned().collect();
        let remove = div()
            .id(("attachment-thumb-remove", ix))
            .absolute()
            .top(px(3.))
            .right(px(3.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded_full()
            .bg(gpui::hsla(0., 0., 0., 0.62))
            .cursor_pointer()
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(|s| s.bg(gpui::hsla(0., 0., 0., 0.85)))
            .child(icon(Icon::Close).size(px(ICON_XS)).text_color(gpui::white()))
            .tooltip(tooltip("Remove"))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove_attachment(ix, cx);
            }));
        div()
            .id(("attachment", ix))
            .group(group)
            .relative()
            .flex_none()
            .cursor_pointer()
            .tooltip(tooltip(file_name(path)))
            .child(thumb(path, side, RADIUS_SM + 2., theme))
            .child(remove)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_image(&open, &all, cx);
            }))
            .into_any_element()
    }

    /// A sent message's files under its bubble: images as thumbnails (a
    /// click opens the viewer), other files as chips.
    pub(super) fn sent_files(
        &self,
        ix: usize,
        files: &[String],
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<Div> {
        if files.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().justify_end().gap(px(SPACE_SM)).w_full();
        for (n, file) in files.iter().enumerate() {
            let path = PathBuf::from(file);
            if is_image_path(&path) {
                let open = path.clone();
                let ring = theme.text_faint;
                row = row.child(
                    div()
                        .id(SharedString::from(format!("sent-thumb-{ix}-{n}")))
                        .flex_none()
                        .cursor_pointer()
                        .tooltip(tooltip(file_name(&path)))
                        .child(
                            thumb(&path, SENT_THUMB, RADIUS_SM + 2., theme)
                                .hover(move |s| s.border_color(ring)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_image(&open, &[], cx);
                        })),
                );
            } else {
                row = row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .h(px(28.))
                        .px(px(SPACE_SM))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child(
                            icon(Icon::File).flex_none().size(px(14.)).text_color(theme.text_muted),
                        )
                        .child(div().max_w(px(200.)).truncate().child(file_name(&path))),
                );
            }
        }
        Some(row)
    }
}
