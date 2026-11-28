//! The one look every modal dialog shares: a dimmed backdrop, a popover card
//! (1 px border, 8 px corners, 20 px padding), a 16 px semibold title, muted
//! 13 px body text and a right-aligned row of 28 px buttons.

use gpui::{
    Div, ElementId, FontWeight, MouseButton, SharedString, Stateful, div, prelude::*, px, relative,
};

use crate::icons::{Icon, icon};
use crate::theme::{BUTTON_H, RADIUS, RADIUS_SM, TEXT_UI, Theme};

/// Size of a dialog's title.
pub const TITLE_SIZE: f32 = 16.;

/// The dimmed layer over the window that centres a dialog card.
pub fn backdrop() -> Div {
    div().absolute().inset_0().flex().items_center().justify_center().bg(gpui::rgba(0x0000_0066))
}

/// The dialog card itself; clicks inside it do not reach the backdrop.
pub fn card(id: impl Into<ElementId>, width: f32, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id.into())
        .occlude()
        .w(px(width))
        // Narrow windows: the card shrinks with the window instead of
        // running off its edges.
        .max_w(relative(0.95))
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .rounded(px(RADIUS))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .text_size(px(TEXT_UI))
        .text_color(theme.text)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The dialog's title line.
pub fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(TITLE_SIZE)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// The title with an 18 px muted icon in front, as every dialog has.
pub fn icon_title(glyph: Icon, text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon(glyph).size(px(18.)).text_color(theme.text_muted))
        .child(title(text))
}

/// A paragraph of explanation under the title.
pub fn body(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(text.into())
}

/// The row of buttons at the bottom, right-aligned.
pub fn buttons() -> Div {
    div().flex().items_center().justify_end().gap_2()
}

/// What a dialog button does, which sets its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Cancel and other quiet choices: raised fill, hairline border.
    Secondary,
    /// The main action: accent fill, white text.
    Primary,
    /// A destructive main action: danger fill, white text.
    Danger,
}

/// A 28 px dialog button.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    theme: &Theme,
) -> Stateful<Div> {
    let base = div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(BUTTON_H))
        .px_3()
        .rounded(px(RADIUS_SM))
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(label.into());
    match kind {
        ButtonKind::Secondary => {
            let hover = theme.bg_hover;
            base.bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border)
                .text_color(theme.text)
                .hover(move |s| s.bg(hover))
        }
        ButtonKind::Primary => base.bg(theme.accent).text_color(gpui::white()),
        ButtonKind::Danger => base.bg(theme.danger).text_color(gpui::white()),
    }
}

/// A text field's frame (the input goes inside).
pub fn field(theme: &Theme) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded(px(RADIUS_SM))
        .bg(theme.bg)
        .border_1()
        .border_color(theme.border)
        .text_size(px(TEXT_UI))
}

/// A 16 px checkbox square, ticked when `on`.
pub fn checkbox(on: bool, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { theme.accent } else { theme.border })
        .bg(if on { theme.accent } else { theme.bg })
        .when(on, |b| b.child(icon(Icon::Check).size(px(12.)).text_color(gpui::white())))
}
