//! File cards in the transcript, the way Claude's apps show the files an
//! agent made or changed: a compact card per file (type icon, name, its
//! folder muted, "Created" or "+12 −3"), several files stacked in one box
//! under "3 files changed". A click opens the file in the host's side view
//! ([`ChatViewEvent::OpenFile`]). The file's contents are never drawn here.

use gpui::{AnyElement, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};

use super::{ChatView, ChatViewEvent};
use crate::file_cards::{
    FileAction, FileCard, FileKind, display_path, files_heading, resolve_path,
};
use crate::icons::{Icon, icon};
use crate::kit::Ellipsis as _;
use crate::theme::{ICON_SM, RADIUS_LG, RADIUS_SM, TEXT_META, TEXT_UI, Theme};

/// Height of one file row.
pub const FILE_ROW_H: f32 = 46.;
/// The icon tile beside a file's name.
const FILE_TILE: f32 = 28.;

/// The icon of a kind of file.
pub fn file_icon(kind: FileKind) -> Icon {
    match kind {
        FileKind::Markdown | FileKind::Text => Icon::FileText,
        FileKind::Image => Icon::FileImage,
        FileKind::Model3D => Icon::Cube,
        FileKind::Video => Icon::Film,
        FileKind::Sound => Icon::Wave,
        FileKind::Code => Icon::FileCode,
    }
}

/// The icon of a file. A video that is made in the app is written as a text,
/// and still it is a video.
pub fn path_icon(path: &str) -> Icon {
    match path.to_ascii_lowercase().ends_with(".video.json") {
        true => Icon::Film,
        false => file_icon(FileKind::of(path)),
    }
}

impl ChatView {
    /// The cards for `cards` (one box; a heading when there are several).
    /// `id` keeps the rows' ids unique in the window.
    pub(super) fn file_cards(
        &self,
        id: &str,
        cards: &[FileCard],
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        self.file_box(id, cards, cards.len() > 1, theme, cx)
    }

    /// A turn's files, kept out of the way: several fold to one line
    /// ("14 files changed  +1354 ›") that a click opens; one file is its card.
    pub(super) fn turn_file_cards(
        &self,
        id: &str,
        cards: &[FileCard],
        open: bool,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> (Stateful<Div>, Option<AnyElement>) {
        let (added, removed) =
            cards.iter().filter_map(|c| c.counts).fold((0, 0), |(a, r), (a2, r2)| (a + a2, r + r2));
        let hover = theme.text;
        let line = div()
            .id(SharedString::from(format!("files-fold-{id}")))
            .group("files-fold")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(26.))
            .cursor_pointer()
            .text_size(px(TEXT_UI))
            .text_color(theme.text_muted)
            .child(icon(Icon::FileCode).flex_none().size(px(ICON_SM)).text_color(theme.text_faint))
            .child(
                div()
                    .group_hover("files-fold", move |s| s.text_color(hover))
                    .child(files_heading(cards.len())),
            )
            .when(added + removed > 0, |d| d.child(counts_text((added, removed), theme)))
            .child(
                icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                    .flex_none()
                    .size(px(12.))
                    .text_color(theme.text_faint),
            );
        let list = open.then(|| self.file_box(id, cards, false, theme, cx));
        (line, list)
    }

    /// The box of file rows, under a heading when `titled`.
    fn file_box(
        &self,
        id: &str,
        cards: &[FileCard],
        titled: bool,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .overflow_hidden();
        if titled {
            column = column.child(heading(cards, theme));
        }
        for (ix, card) in cards.iter().enumerate() {
            let row = self.file_row(&format!("{id}-{ix}"), card, theme, cx);
            column = column.child(
                row.when(ix > 0 || titled, |row| row.border_t_1().border_color(theme.border)),
            );
        }
        column.into_any_element()
    }

    /// One file: tile, name over folder, what happened, an arrow on hover.
    fn file_row(
        &self,
        id: &str,
        card: &FileCard,
        theme: &Theme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let id = SharedString::from(format!("file-card-{id}"));
        let hover = theme.bg_hover;
        let faint = theme.text_faint;
        let folder = self.shown_folder(card);
        let open = card.clone();
        div()
            .id(id.clone())
            .group(id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .w_full()
            .h(px(FILE_ROW_H))
            .px(px(10.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(file_tile(card, theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .w_full()
                            .ellipsis()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(card.name().to_string()),
                    )
                    .when(!folder.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .ellipsis()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_faint)
                                .child(folder),
                        )
                    }),
            )
            .child(change_label(card, theme))
            .child(
                icon(Icon::ArrowRight)
                    .flex_none()
                    .size(px(ICON_SM))
                    .text_color(gpui::Rgba { a: 0., ..faint })
                    .group_hover(id, move |s| s.text_color(faint)),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ChatViewEvent::OpenFile(open.clone()));
            }))
    }

    /// The card's folder, relative to the chat's folder when inside it.
    fn shown_folder(&self, card: &FileCard) -> String {
        let full = resolve_path(&card.path, self.folder.as_deref());
        let shown = display_path(&full, self.folder.as_deref());
        match shown.rfind('/') {
            Some(0) => "/".to_string(),
            Some(at) => shown[..at].to_string(),
            None => String::new(),
        }
    }
}

/// "3 files changed" with the summed counts at the right.
fn heading(cards: &[FileCard], theme: &Theme) -> Div {
    let (added, removed) =
        cards.iter().filter_map(|c| c.counts).fold((0, 0), |(a, r), (a2, r2)| (a + a2, r + r2));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(32.))
        .px(px(12.))
        .text_size(px(TEXT_META))
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child(files_heading(cards.len())),
        )
        .when(added + removed > 0, |d| d.child(counts_text((added, removed), theme)))
}

/// The file's type icon on a small tile.
pub fn file_tile(card: &FileCard, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(FILE_TILE))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border)
        .child(icon(path_icon(&card.path)).size(px(ICON_SM)).text_color(theme.text_muted))
}

/// "Created", "Deleted", or the edit's "+12 −3".
fn change_label(card: &FileCard, theme: &Theme) -> AnyElement {
    let word = |text: &str, colour| {
        div()
            .flex_none()
            .text_size(px(TEXT_META))
            .text_color(colour)
            .child(text.to_string())
            .into_any_element()
    };
    match (card.action, card.counts) {
        (FileAction::Edited, Some(counts)) => counts_text(counts, theme).into_any_element(),
        (FileAction::Deleted, _) => word("Deleted", theme.diff_del),
        (FileAction::Created, _) if card.proposed => word("New file", theme.text_faint),
        (FileAction::Created, _) => word("Created", theme.text_faint),
        (FileAction::Edited, None) => word("Edited", theme.text_faint),
    }
}

/// "+12 −3" in the diff colours (the −0 left out).
fn counts_text((added, removed): (usize, usize), theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .text_size(px(TEXT_META))
        .child(div().text_color(theme.diff_add).child(format!("+{added}")))
        .when(removed > 0, |d| {
            d.child(div().text_color(theme.diff_del).child(format!("\u{2212}{removed}")))
        })
}
