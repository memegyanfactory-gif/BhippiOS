//! The one empty state every pane shows when it has nothing to draw: a
//! faint 28 px icon (or a piece of the app's 3D art), a 14 px title and a
//! muted 13 px line, centred.

use gpui::{AnyElement, FontWeight, ImageSource, div, img, prelude::*, px};

use crate::icons::{Icon, icon};
use crate::theme::{TEXT_HEADING, TEXT_UI, Theme};

/// A centred empty state; `detail` may be empty.
pub fn empty_state(glyph: Icon, title: &str, detail: &str, theme: &Theme) -> AnyElement {
    centred(
        icon(glyph).size(px(28.)).text_color(theme.text_faint).into_any_element(),
        title,
        detail,
        theme,
    )
}

/// The same with a picture (`side` px square) instead of the icon.
pub fn empty_state_art(
    art: ImageSource,
    side: f32,
    title: &str,
    detail: &str,
    theme: &Theme,
) -> AnyElement {
    centred(img(art).flex_none().size(px(side)).into_any_element(), title, detail, theme)
}

fn centred(visual: AnyElement, title: &str, detail: &str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .child(visual)
        .child(
            div()
                .mt_1()
                .text_size(px(TEXT_HEADING))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .text_center()
                .child(title.to_string()),
        )
        .when(!detail.is_empty(), |d| {
            d.child(
                div()
                    .max_w(px(300.))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(detail.to_string()),
            )
        })
        .into_any_element()
}
