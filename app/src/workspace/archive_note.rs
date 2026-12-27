//! "Archived <chat> · Undo" (the owner's mix, docs/ui-mix-plan.md M4.2): a
//! small note at the foot of the working surface, above the message box, for
//! a few seconds after a chat is archived, so a slip is one click to take
//! back.

use std::time::Duration;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::theme::{
    ICON_SM, RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, TEXT_UI, Theme,
};
use gpui::{AnyElement, App, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::{PanelKey, Workspace};

/// How long the note stays.
const STAY: Duration = Duration::from_secs(7);

/// The chat just archived.
pub struct ArchiveNote {
    chat_id: String,
    name: SharedString,
    /// Which showing this is: an older timer never closes a newer note.
    serial: u64,
}

impl Workspace {
    /// Shows the note for a chat about to be archived. Call before the
    /// archive, while the chat is still in the list.
    pub(super) fn note_archived(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.id == chat_id && !c.archived) else {
            return;
        };
        let serial = self.archive_note.as_ref().map_or(0, |n| n.serial) + 1;
        self.archive_note = Some(ArchiveNote {
            chat_id: chat_id.to_string(),
            name: chat.display_name().to_string().into(),
            serial,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAY).await;
            let _ = this.update(cx, |this, cx| {
                if this.archive_note.as_ref().is_some_and(|n| n.serial == serial) {
                    this.archive_note = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The smoke run's `mix-archived` screen: the note for the first chat
    /// (nothing is archived).
    pub fn demo_archive_note(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.iter().find(|c| !c.archived) {
            self.archive_note = Some(ArchiveNote {
                chat_id: chat.id.clone(),
                name: chat.display_name().to_string().into(),
                serial: 0,
            });
            cx.notify();
        }
    }

    fn undo_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.archive_note.take() {
            self.restore_chat(&note.chat_id, false, window, cx);
            cx.notify();
        }
    }

    /// The note's distance from the surface's foot: above the message box of
    /// the chats on screen, which stays free to use.
    fn note_bottom(&self, cx: &App) -> f32 {
        let foot = if self.dense_shown() {
            self.panels.shared_box_h.get()
        } else {
            let filled = self.filled();
            self.panes
                .iter()
                .filter(|p| filled.as_ref().is_none_or(|key| *key == PanelKey::Chat(p.uid)))
                .map(|p| p.view.read(cx).foot_height(cx))
                .fold(0., f32::max)
        };
        if foot > 0. { foot + SPACE_SM } else { SPACE_XL }
    }

    /// The note, centred at the foot of the working surface (its parent
    /// must be `relative()`).
    pub(super) fn render_archive_note(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let note = self.archive_note.as_ref()?;
        let hover = theme.bg_hover;
        let pill = div()
            .id("archive-note")
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .max_w(px(420.))
            .pl(px(SPACE_LG))
            .pr(px(SPACE_SM))
            .py(px(SPACE_SM))
            .rounded(px(RADIUS_LG))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .text_size(px(TEXT_UI))
            .text_color(theme.text)
            .child(icon(Icon::Archive).flex_none().size(px(ICON_SM)).text_color(theme.text_muted))
            .child(div().flex_none().text_color(theme.text_muted).child("Archived"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(note.name.clone()),
            )
            .child(
                div()
                    .id("archive-undo")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .px(px(SPACE_MD))
                    .py(px(SPACE_SM))
                    .rounded(px(RADIUS_LG - 2.))
                    .bg(theme.bg_active)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(kit::tooltip("Bring the chat back"))
                    .child(icon(Icon::Undo).size(px(ICON_SM)).text_color(theme.text))
                    .child("Undo")
                    .on_click(cx.listener(|this, _, window, cx| this.undo_archive(window, cx))),
            )
            .child(
                kit::icon_button_sm("archive-note-close", Icon::Close, theme)
                    .tooltip(kit::tooltip("Dismiss"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.archive_note = None;
                        cx.notify();
                    })),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(self.note_bottom(cx)))
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }
}
