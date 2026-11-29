//! What is carried while a chat is dragged: from a chat pane's header or a
//! sidebar row onto the working surface (to dock it beside, above, below or
//! in place of another pane) or onto another sidebar row (to reorder).
//! The host decides what a drop does; this is only the payload and the
//! small pill that follows the pointer.

use gpui::{
    Context, IntoElement, ParentElement, Render, Rgba, SharedString, Styled, Window, div, px,
};

use crate::theme::{RADIUS, SPACE_MD, SPACE_SM, TEXT_UI, Theme};

/// A chat being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatDrag {
    pub chat_id: SharedString,
    /// Its name, for the pill under the pointer.
    pub label: SharedString,
    /// It was picked up by its pane's header (it is on screen already).
    pub from_pane: bool,
}

impl ChatDrag {
    pub fn new(
        chat_id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        from_pane: bool,
    ) -> Self {
        Self { chat_id: chat_id.into(), label: label.into(), from_pane }
    }
}

/// The pill that follows the pointer while dragging.
pub struct DragGhost {
    label: SharedString,
    bg: Rgba,
    border: Rgba,
    text: Rgba,
    accent: Rgba,
}

impl DragGhost {
    pub fn new(label: SharedString, theme: &Theme) -> Self {
        Self {
            label,
            bg: theme.popover,
            border: theme.border,
            text: theme.text,
            accent: theme.accent_green,
        }
    }
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(28.))
            .px(px(SPACE_MD))
            .rounded(px(RADIUS))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_lg()
            .opacity(0.92)
            .text_size(px(TEXT_UI))
            .text_color(self.text)
            .child(div().size(px(6.)).rounded_full().bg(self.accent))
            .child(div().max_w(px(220.)).truncate().child(self.label.clone()))
    }
}
