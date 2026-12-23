//! The one empty state every pane shows when it has nothing to draw: a
//! faint 28 px icon (or a piece of the app's 3D art), a 14 px title, a
//! muted 13 px line and at most one action (an outline button), centred.

use gpui::{AnyElement, FontWeight, ImageSource, div, img, prelude::*, px};

use crate::icons::{Icon, icon};
use crate::theme::{SPACE_MD, TEXT_HEADING, TEXT_UI, Theme};

/// Side of the icon an empty state shows when it has no art.
pub const EMPTY_ICON: f32 = 28.;
/// Widest the explanation line grows before it wraps.
pub const EMPTY_TEXT_W: f32 = 300.;

/// What sits above an empty state's title.
pub enum EmptyVisual {
    /// A faint line icon.
    Icon(Icon),
    /// A piece of the app's 3D art, `side` px square.
    Art(ImageSource, f32),
}

/// A centred empty state; `detail` may be empty.
pub fn empty_state(glyph: Icon, title: &str, detail: &str, theme: &Theme) -> AnyElement {
    empty_view(EmptyVisual::Icon(glyph), title, detail, None, theme)
}

/// The empty state with everything: the visual, the title, the line under
/// it (may be empty) and an optional action under that (callers pass a
/// [`crate::kit::outline_button`] with its click handler).
pub fn empty_view(
    visual: EmptyVisual,
    title: &str,
    detail: &str,
    action: Option<AnyElement>,
    theme: &Theme,
) -> AnyElement {
    let visual = match visual {
        EmptyVisual::Icon(glyph) => {
            icon(glyph).size(px(EMPTY_ICON)).text_color(theme.text_faint).into_any_element()
        }
        EmptyVisual::Art(art, side) => img(art).flex_none().size(px(side)).into_any_element(),
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        // In a pane too short for it, it is cut at the pane's edge and
        // never drawn over the toolbar above.
        .min_h_0()
        .overflow_hidden()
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
                    .max_w(px(EMPTY_TEXT_W))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(detail.to_string()),
            )
        })
        .when_some(action, |d, action| d.child(div().mt(px(SPACE_MD)).child(action)))
        .into_any_element()
}
