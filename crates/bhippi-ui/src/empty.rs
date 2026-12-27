//! The one empty state every pane shows when it has nothing to draw: a
//! faint 28 px icon (or a small picture made of squares), a 14 px title, a
//! muted 13 px line and at most one action (an outline button), centred.

use gpui::{AnyElement, FontWeight, Hsla, div, prelude::*, px};

use crate::icons::{Icon, icon};
use crate::pixels;
use crate::theme::{SPACE_MD, TEXT_HEADING, TEXT_UI, Theme};

/// Side of the icon an empty state shows when it has no art.
pub const EMPTY_ICON: f32 = 28.;
/// Widest the explanation line grows before it wraps.
pub const EMPTY_TEXT_W: f32 = 300.;

/// What sits above an empty state's title.
pub enum EmptyVisual {
    /// A faint line icon.
    Icon(Icon),
    /// A picture made of squares.
    Picture(Picture),
}

/// Pictures for the larger empty places, drawn in squares like the
/// projects' own pictures: one quiet colour, and one green spot where
/// something will be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// A speech bubble: no chat yet.
    Chat,
    /// Four tiles: nothing in Mission Control.
    Tiles,
    /// A folder: no file to show.
    Folder,
}

impl Picture {
    /// Side of one square, in px.
    const SQUARE: f32 = 3.;

    /// `x`: a square of the line, `o`: a green one.
    const fn rows(self) -> &'static [&'static str] {
        match self {
            Self::Chat => &[
                "  xxxxxxxxxx  ",
                " x          x ",
                "x            x",
                "x            x",
                "x  xx xx oo  x",
                "x  xx xx oo  x",
                "x            x",
                "x            x",
                " x          x ",
                "  xx  xxxxxx  ",
                "   x x        ",
                "   xx         ",
            ],
            Self::Tiles => &[
                " xxxx   xxxx ",
                "x    x x    x",
                "x    x x oo x",
                "x    x x oo x",
                "x    x x    x",
                " xxxx   xxxx ",
                "             ",
                " xxxx   xxxx ",
                "x    x x    x",
                "x    x x    x",
                "x    x x    x",
                "x    x x    x",
                " xxxx   xxxx ",
            ],
            Self::Folder => &[
                " xxxxx        ",
                "x     x       ",
                "x      xxxxxx ",
                "x            x",
                "xxxxxxxxxxxxxx",
                "x            x",
                "x            x",
                "x            x",
                "x        oo  x",
                "x        oo  x",
                "x            x",
                " xxxxxxxxxxxx ",
            ],
        }
    }
}

/// Draws one of the [`Picture`]s.
pub fn picture(picture: Picture, theme: &Theme) -> AnyElement {
    let (line, spot) = (Hsla::from(theme.text_muted), Hsla::from(theme.accent_green));
    let ink = move |letter| match letter {
        b'x' => Some(line),
        b'o' => Some(spot),
        _ => None,
    };
    pixels::picture(picture.rows(), Picture::SQUARE, 0., ink).into_any_element()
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
        EmptyVisual::Picture(drawn) => picture(drawn, theme),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_is_whole_and_has_one_green_spot() {
        for picture in [Picture::Chat, Picture::Tiles, Picture::Folder] {
            let rows = picture.rows();
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{picture:?}");
            let count =
                |letter| rows.iter().flat_map(|r| r.bytes()).filter(|b| *b == letter).count();
            assert_eq!(count(b'o'), 4, "{picture:?}: one spot of two by two");
            assert_eq!(count(b'o') + count(b'x') + count(b' '), rows.len() * rows[0].len());
            // Nothing sticks out of its box, and no edge of it is empty.
            let drawn = |r: &str| !r.trim().is_empty();
            assert!(drawn(rows[0]) && drawn(rows[rows.len() - 1]), "{picture:?}");
            assert!(
                rows.iter().any(|r| r.starts_with('x')) && rows.iter().any(|r| r.ends_with('x'))
            );
        }
    }
}
