//! Settings › Terminal › Cursor: the shape (block, bar, underline) and
//! whether it blinks. Programs may still change the shape themselves
//! (DECSCUSR, e.g. vim's insert mode); this is what they start with and
//! return to.

use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorShapePref {
    #[default]
    Block,
    Bar,
    Underline,
}

impl CursorShapePref {
    pub const ALL: [Self; 3] = [Self::Block, Self::Bar, Self::Underline];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Bar => "bar",
            Self::Underline => "underline",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Block => "Block",
            Self::Bar => "Bar",
            Self::Underline => "Underline",
        }
    }

    /// Unknown values fall back to the block.
    pub fn parse(text: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.as_str() == text.trim()).unwrap_or_default()
    }

    const fn shape(self) -> CursorShape {
        match self {
            Self::Block => CursorShape::Block,
            Self::Bar => CursorShape::Beam,
            Self::Underline => CursorShape::Underline,
        }
    }
}

/// The cursor a terminal starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CursorPrefs {
    pub shape: CursorShapePref,
    pub blink: bool,
}

impl CursorPrefs {
    /// As `alacritty_terminal` wants it for its default style.
    pub fn style(self) -> CursorStyle {
        CursorStyle { shape: self.shape.shape(), blinking: self.blink }
    }
}

/// How long the cursor stays shown, then hidden, while blinking.
pub const BLINK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(530);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_round_trip_and_map() {
        for shape in CursorShapePref::ALL {
            assert_eq!(CursorShapePref::parse(shape.as_str()), shape);
        }
        assert_eq!(CursorShapePref::parse("beam?"), CursorShapePref::Block);
        let style = CursorPrefs { shape: CursorShapePref::Bar, blink: true }.style();
        assert_eq!(style.shape, CursorShape::Beam);
        assert!(style.blinking);
        assert_eq!(
            CursorPrefs { shape: CursorShapePref::Underline, blink: false }.style().shape,
            CursorShape::Underline
        );
    }
}
