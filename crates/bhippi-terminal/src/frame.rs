//! The visible grid turned into paint instructions: background rectangles,
//! styled text runs, selection spans and the cursor. Pure (no GPUI) and tested.
//!
//! Runs keep cell alignment: consecutive ASCII cells of one style share a run
//! (a monospace font advances exactly one cell per ASCII glyph), while any
//! other character gets a run of its own placed at its column, so a fallback
//! glyph with a different advance cannot shift the rest of the line.

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};

/// The 16 ANSI colours plus the default foreground, background and cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
}

const fn hex(value: u32) -> Rgb {
    Rgb { r: (value >> 16) as u8, g: (value >> 8) as u8, b: value as u8 }
}

impl Palette {
    /// Warm-neutral dark palette matching `Theme::dark()`.
    pub const fn dark() -> Self {
        Self {
            ansi: [
                hex(0x3a3835),
                hex(0xe0766d),
                hex(0x6cbf86),
                hex(0xdba54a),
                hex(0x6b9fd8),
                hex(0xc38fd0),
                hex(0x5fb3ab),
                hex(0xd4d1c8),
                hex(0x75726a),
                hex(0xf08e85),
                hex(0x8ad6a2),
                hex(0xeec06a),
                hex(0x8cb8ec),
                hex(0xd8a9e3),
                hex(0x7fcdc5),
                hex(0xf5f4ef),
            ],
            foreground: hex(0xecebe6),
            background: hex(0x171615),
            cursor: hex(0x5fb3ab),
        }
    }

    /// Light palette matching `Theme::light()`. "White" is a mid grey so
    /// programs that assume a dark background stay readable.
    pub const fn light() -> Self {
        Self {
            ansi: [
                hex(0x1f1e1b),
                hex(0xb4443c),
                hex(0x3b8552),
                hex(0x9a6a12),
                hex(0x2f5f9e),
                hex(0x8a4a9a),
                hex(0x2f6f6a),
                hex(0x8a867c),
                hex(0x6f6c63),
                hex(0xc9554c),
                hex(0x4a9a62),
                hex(0xb7791f),
                hex(0x3b73b9),
                hex(0xa05bb0),
                hex(0x3a8a84),
                hex(0x5e5b53),
            ],
            foreground: hex(0x1f1e1b),
            background: hex(0xf3f1ea),
            cursor: hex(0x2f6f6a),
        }
    }

    /// Resolves a cell colour, honouring colours the program redefined (OSC 4/10/11).
    pub fn resolve(&self, color: Color, overrides: &Colors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Named(name) => self.named(name, overrides),
            Color::Indexed(index) => {
                overrides[index as usize].unwrap_or_else(|| self.indexed(index))
            }
        }
    }

    fn named(&self, name: NamedColor, overrides: &Colors) -> Rgb {
        if let Some(rgb) = overrides[name] {
            return rgb;
        }
        let index = name as usize;
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.foreground),
            NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite => dim(self.ansi[index - NamedColor::DimBlack as usize]),
            _ => self.ansi[index.min(15)],
        }
    }

    /// xterm's 256-colour table, with our 16 ANSI colours first.
    pub fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[index as usize],
            16..=231 => {
                let index = index - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb { r: level(index / 36), g: level((index / 6) % 6), b: level(index % 6) }
            }
            232..=255 => {
                let gray = 8 + (index - 232) * 10;
                Rgb { r: gray, g: gray, b: gray }
            }
        }
    }
}

/// WCAG relative luminance.
fn luminance(rgb: Rgb) -> f32 {
    let channel = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
}

/// WCAG contrast ratio between two colours (1 to 21).
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Below this, text is swapped for near-black or near-white (e.g. "white on
/// blue" under the light palette, where white is a dark grey).
const MIN_CONTRAST: f32 = 1.8;

/// `fg`, or whichever of near-black / near-white reads better on `bg` when
/// `fg` is nearly invisible there.
pub fn ensure_contrast(fg: Rgb, bg: Rgb) -> Rgb {
    if contrast(fg, bg) >= MIN_CONTRAST {
        return fg;
    }
    let (light, dark) = (hex(0xf5f4ef), hex(0x1f1e1b));
    if contrast(light, bg) >= contrast(dark, bg) { light } else { dark }
}

fn dim(rgb: Rgb) -> Rgb {
    let scale = |v: u8| ((v as u16 * 2) / 3) as u8;
    Rgb { r: scale(rgb.r), g: scale(rgb.g), b: scale(rgb.b) }
}

/// A horizontal stretch of cells on one viewport row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellSpan {
    pub row: usize,
    pub col: usize,
    /// Width in cells.
    pub width: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgRect {
    pub span: CellSpan,
    pub color: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStyle {
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

/// Text to paint starting at `span.col`, one cell per ASCII char (or one wide glyph).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRunSpec {
    pub span: CellSpan,
    pub text: String,
    pub style: CellStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    /// Filled cell; the glyph under it is already recoloured in the runs.
    Block,
    /// Outline, shown when the terminal is not focused.
    Hollow,
    Underline,
    Beam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorSpec {
    pub span: CellSpan,
    pub kind: CursorKind,
    pub color: Rgb,
}

/// Everything needed to paint one frame of the visible grid.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub cols: usize,
    pub rows: usize,
    pub backgrounds: Vec<BgRect>,
    pub runs: Vec<TextRunSpec>,
    pub selections: Vec<CellSpan>,
    pub cursor: Option<CursorSpec>,
    /// Lines scrolled up into history (0 at the bottom).
    pub display_offset: usize,
    pub history_size: usize,
}

struct RunBuilder {
    current: Option<(TextRunSpec, bool)>,
    runs: Vec<TextRunSpec>,
}

impl RunBuilder {
    fn close(&mut self) {
        if let Some((mut run, _)) = self.current.take() {
            let trimmed = run.text.trim_end_matches(' ').len();
            let trailing = run.text.len() - trimmed;
            run.text.truncate(trimmed);
            run.span.width -= trailing;
            let decorated = run.style.underline || run.style.strikethrough;
            if !run.text.is_empty() || decorated {
                self.runs.push(run);
            }
        }
    }

    /// Adds a cell. `simple` cells (ASCII, one column) may join the open run.
    fn push(&mut self, span: CellSpan, text: &str, style: CellStyle, simple: bool) {
        if let Some((run, run_simple)) = self.current.as_mut()
            && *run_simple
            && simple
            && run.style == style
            && run.span.row == span.row
            && run.span.col + run.span.width == span.col
        {
            run.text.push_str(text);
            run.span.width += span.width;
            return;
        }
        self.close();
        let decorated = style.underline || style.strikethrough;
        if text == " " && !decorated {
            return;
        }
        self.current = Some((TextRunSpec { span, text: text.to_string(), style }, simple));
        if !simple {
            self.close();
        }
    }
}

/// Builds the frame for the visible part of `term`.
///
/// `focused` picks a filled block cursor (focused) or an outline (not focused).
pub fn build_frame<T: EventListener>(term: &Term<T>, palette: &Palette, focused: bool) -> Frame {
    let content = term.renderable_content();
    let colors = content.colors;
    let display_offset = content.display_offset;
    let cols = term.columns();
    let rows = term.screen_lines();

    let cursor_row = content.cursor.point.line.0 + display_offset as i32;
    let cursor = (content.cursor.shape != CursorShape::Hidden
        && cursor_row >= 0
        && (cursor_row as usize) < rows)
        .then(|| {
            let kind = match content.cursor.shape {
                _ if !focused => CursorKind::Hollow,
                CursorShape::Underline => CursorKind::Underline,
                CursorShape::Beam => CursorKind::Beam,
                CursorShape::HollowBlock => CursorKind::Hollow,
                _ => CursorKind::Block,
            };
            let col = content.cursor.point.column.0.min(cols.saturating_sub(1));
            let color = colors[NamedColor::Cursor].unwrap_or(palette.cursor);
            CursorSpec { span: CellSpan { row: cursor_row as usize, col, width: 1 }, kind, color }
        });

    let selection = content.selection;
    let mut backgrounds: Vec<BgRect> = Vec::new();
    let mut selections: Vec<CellSpan> = Vec::new();
    let mut runs = RunBuilder { current: None, runs: Vec::new() };
    let mut text = String::new();

    for indexed in content.display_iter {
        let row = indexed.point.line.0 + display_offset as i32;
        if row < 0 || row as usize >= rows {
            continue;
        }
        let row = row as usize;
        let col = indexed.point.column.0;
        let cell = indexed.cell;
        let flags = cell.flags;

        if selection.is_some_and(|range| range.contains(indexed.point)) {
            match selections.last_mut() {
                Some(last) if last.row == row && last.col + last.width == col => last.width += 1,
                _ => selections.push(CellSpan { row, col, width: 1 }),
            }
        }

        let mut fg = palette.resolve(cell.fg, colors);
        let mut bg = palette.resolve(cell.bg, colors);
        if flags.contains(Flags::DIM) {
            fg = dim(fg);
        }
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if flags.contains(Flags::HIDDEN) {
            fg = bg;
        } else {
            fg = ensure_contrast(fg, bg);
        }

        let is_wide = flags.contains(Flags::WIDE_CHAR);
        let width = if is_wide { 2 } else { 1 };
        let on_cursor = cursor.is_some_and(|cursor| {
            cursor.kind == CursorKind::Block && cursor.span.row == row && cursor.span.col == col
        });
        if on_cursor {
            fg = bg;
        }

        let default_bg = palette.resolve(Color::Named(NamedColor::Background), colors);
        if bg != default_bg {
            match backgrounds.last_mut() {
                Some(last)
                    if last.color == bg
                        && last.span.row == row
                        && last.span.col + last.span.width == col =>
                {
                    last.span.width += 1;
                }
                _ => backgrounds.push(BgRect { span: CellSpan { row, col, width: 1 }, color: bg }),
            }
        }

        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            runs.close();
            continue;
        }

        let style = CellStyle {
            fg,
            bold: flags.contains(Flags::BOLD),
            italic: flags.contains(Flags::ITALIC),
            underline: flags.intersects(Flags::ALL_UNDERLINES),
            strikethrough: flags.contains(Flags::STRIKEOUT),
        };
        text.clear();
        let ch = if cell.c == '\0' || cell.c == '\t' { ' ' } else { cell.c };
        text.push(ch);
        let zero_width = cell.zerowidth().filter(|chars| !chars.is_empty());
        if let Some(chars) = zero_width {
            text.extend(chars);
        }
        let simple = ch.is_ascii() && !is_wide && zero_width.is_none();
        if on_cursor {
            runs.close();
        }
        runs.push(CellSpan { row, col, width }, &text, style, simple);
        if on_cursor {
            // Keep the recoloured glyph out of its neighbours' run.
            runs.close();
        }
    }
    runs.close();

    Frame {
        cols,
        rows,
        backgrounds,
        runs: runs.runs,
        selections,
        cursor,
        display_offset,
        history_size: term.history_size(),
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::index::{Column, Line, Point, Side};
    use alacritty_terminal::selection::{Selection, SelectionType};
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::terminal::TerminalSize;

    fn term(cols: u16, rows: u16, input: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TerminalSize::new(cols, rows), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, input.as_bytes());
        term
    }

    fn texts(frame: &Frame) -> Vec<(usize, usize, &str)> {
        frame.runs.iter().map(|run| (run.span.row, run.span.col, run.text.as_str())).collect()
    }

    #[test]
    fn plain_text_is_one_run_per_line() {
        let frame = build_frame(&term(20, 3, "hello world\r\nsecond"), &Palette::dark(), false);
        assert_eq!(texts(&frame), vec![(0, 0, "hello world"), (1, 0, "second")]);
        assert!(frame.backgrounds.is_empty());
        assert_eq!(frame.runs[0].span.width, 11);
        assert_eq!(frame.runs[0].style.fg, Palette::dark().foreground);
    }

    #[test]
    fn colours_split_runs_and_resolve() {
        let palette = Palette::dark();
        let frame = build_frame(
            &term(30, 2, "a\x1b[31mred\x1b[0m \x1b[1;38;5;196mX\x1b[0m\x1b[44m  \x1b[0m"),
            &palette,
            false,
        );
        assert_eq!(texts(&frame), vec![(0, 0, "a"), (0, 1, "red"), (0, 5, "X")]);
        assert_eq!(frame.runs[1].style.fg, palette.ansi[1]);
        assert!(frame.runs[2].style.bold);
        assert_eq!(frame.runs[2].style.fg, Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(
            frame.backgrounds,
            vec![BgRect { span: CellSpan { row: 0, col: 6, width: 2 }, color: palette.ansi[4] }]
        );
    }

    #[test]
    fn truecolor_inverse_italic_underline() {
        let palette = Palette::light();
        let frame = build_frame(
            &term(20, 1, "\x1b[38;2;1;2;3mT\x1b[0m\x1b[7mI\x1b[0m\x1b[3;4mu\x1b[9ms"),
            &palette,
            false,
        );
        assert_eq!(frame.runs[0].style.fg, Rgb { r: 1, g: 2, b: 3 });
        // Inverse: default background as text over a foreground-coloured cell.
        assert_eq!(frame.runs[1].style.fg, palette.background);
        assert_eq!(frame.backgrounds[0].color, palette.foreground);
        assert!(frame.runs[2].style.italic && frame.runs[2].style.underline);
        assert!(frame.runs[3].style.strikethrough);
    }

    #[test]
    fn wide_and_non_ascii_chars_get_their_own_runs() {
        let frame = build_frame(&term(20, 1, "ab漢字cd─e"), &Palette::dark(), false);
        assert_eq!(
            texts(&frame),
            vec![(0, 0, "ab"), (0, 2, "漢"), (0, 4, "字"), (0, 6, "cd"), (0, 8, "─"), (0, 9, "e")]
        );
        assert_eq!(frame.runs[1].span.width, 2);
        assert_eq!(frame.runs[4].span.width, 1);
    }

    #[test]
    fn block_cursor_recolours_its_cell() {
        let palette = Palette::dark();
        // Cursor moved back onto the "c" of "abcd".
        let frame = build_frame(&term(10, 2, "abcd\x1b[3G"), &palette, true);
        let cursor = frame.cursor.expect("cursor");
        assert_eq!(cursor.kind, CursorKind::Block);
        assert_eq!(cursor.span, CellSpan { row: 0, col: 2, width: 1 });
        assert_eq!(texts(&frame), vec![(0, 0, "ab"), (0, 2, "c"), (0, 3, "d")]);
        assert_eq!(frame.runs[1].style.fg, palette.background);

        let unfocused = build_frame(&term(10, 2, "abcd\x1b[3G"), &palette, false);
        assert_eq!(unfocused.cursor.map(|c| c.kind), Some(CursorKind::Hollow));
        assert_eq!(texts(&unfocused), vec![(0, 0, "abcd")]);
    }

    #[test]
    fn hidden_cursor_and_beam_shape() {
        let frame = build_frame(&term(10, 2, "x\x1b[?25l"), &Palette::dark(), true);
        assert!(frame.cursor.is_none());
        let frame = build_frame(&term(10, 2, "x\x1b[6 q"), &Palette::dark(), true);
        assert_eq!(frame.cursor.map(|c| c.kind), Some(CursorKind::Beam));
    }

    #[test]
    fn selection_spans_cover_selected_cells() {
        let mut term = term(10, 3, "hello\r\nworld");
        let mut selection =
            Selection::new(SelectionType::Simple, Point::new(Line(0), Column(1)), Side::Left);
        selection.update(Point::new(Line(1), Column(2)), Side::Right);
        term.selection = Some(selection);
        let frame = build_frame(&term, &Palette::dark(), false);
        assert_eq!(
            frame.selections,
            vec![CellSpan { row: 0, col: 1, width: 9 }, CellSpan { row: 1, col: 0, width: 3 }]
        );
        assert_eq!(term.selection_to_string().as_deref(), Some("ello\nwor"));
    }

    #[test]
    fn scrollback_shifts_rows() {
        let mut term = term(10, 2, "one\r\ntwo\r\nthree\r\nfour");
        assert_eq!(term.history_size(), 2);
        term.scroll_display(Scroll::Delta(1));
        let frame = build_frame(&term, &Palette::dark(), true);
        assert_eq!(frame.display_offset, 1);
        assert_eq!(texts(&frame), vec![(0, 0, "two"), (1, 0, "three")]);
        // The cursor is on "four", now below the viewport.
        assert!(frame.cursor.is_none());
    }

    #[test]
    fn unreadable_text_gets_contrast() {
        let palette = Palette::light();
        // Bright white (dark grey in the light palette) on dark blue.
        let frame = build_frame(&term(10, 1, "[97;44mw"), &palette, false);
        assert_eq!(frame.runs[0].style.fg, hex(0xf5f4ef));
        // Readable colours are left alone.
        let frame = build_frame(&term(10, 1, "[31mr"), &palette, false);
        assert_eq!(frame.runs[0].style.fg, palette.ansi[1]);
        assert!(contrast(hex(0x000000), hex(0xffffff)) > 20.0);
    }

    #[test]
    fn color_cube_and_grayscale() {
        let palette = Palette::dark();
        assert_eq!(palette.indexed(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(palette.indexed(231), Rgb { r: 255, g: 255, b: 255 });
        assert_eq!(palette.indexed(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(palette.indexed(232), Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(palette.indexed(255), Rgb { r: 238, g: 238, b: 238 });
        assert_eq!(palette.indexed(9), palette.ansi[9]);
    }

    #[test]
    fn redefined_colours_win() {
        let palette = Palette::dark();
        let frame =
            build_frame(&term(10, 1, "\x1b]4;1;rgb:c0/80/40\x07\x1b[31mr"), &palette, false);
        assert_eq!(frame.runs[0].style.fg, Rgb { r: 0xc0, g: 0x80, b: 0x40 });
    }
}
