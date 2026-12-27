//! The editor's colours, derived from the app theme: VS Code's Dark Modern
//! and Light Modern syntax colours over Bhippi's own surfaces.

use bhippi_ui::theme::{Theme, mix, with_alpha};
use gpui::{Rgba, rgb};

use crate::highlight::Hl;

#[derive(Debug, Clone, Copy)]
pub struct EditorColors {
    pub bg: Rgba,
    pub text: Rgba,
    pub gutter_text: Rgba,
    pub gutter_active: Rgba,
    pub current_line: Rgba,
    pub selection: Rgba,
    /// Other occurrences / selections while the editor is not focused.
    pub selection_inactive: Rgba,
    pub caret: Rgba,
    pub indent_guide: Rgba,
    pub bracket_border: Rgba,
    pub find_match: Rgba,
    pub find_current: Rgba,
    pub find_current_border: Rgba,
    pub error: Rgba,
    pub warning: Rgba,
    pub info: Rgba,
    pub scrollbar: Rgba,
    pub scrollbar_hover: Rgba,
    pub flash: Rgba,
    syntax: [Rgba; 20],
}

impl EditorColors {
    pub fn new(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        // keyword, function, type, string, number, constant, comment, property,
        // variable, builtin, operator, punctuation, tag, attribute, escape,
        // macro, label, heading, link, emphasis
        let syntax = if dark {
            [
                rgb(0x569cd6),
                rgb(0xdcdcaa),
                rgb(0x4ec9b0),
                rgb(0xce9178),
                rgb(0xb5cea8),
                rgb(0x4fc1ff),
                rgb(0x6a9955),
                rgb(0x9cdcfe),
                rgb(0x9cdcfe),
                rgb(0x569cd6),
                rgb(0xd4d4d4),
                rgb(0xa8a8a8),
                rgb(0x569cd6),
                rgb(0x9cdcfe),
                rgb(0xd7ba7d),
                rgb(0x4ec9b0),
                rgb(0xc8c8c8),
                rgb(0x569cd6),
                rgb(0x4fc1ff),
                rgb(0xce9178),
            ]
        } else {
            [
                rgb(0x0000ff),
                rgb(0x795e26),
                rgb(0x267f99),
                rgb(0xa31515),
                rgb(0x098658),
                rgb(0x0070c1),
                rgb(0x008000),
                rgb(0x001080),
                rgb(0x001080),
                rgb(0x0000ff),
                rgb(0x000000),
                rgb(0x555555),
                rgb(0x800000),
                rgb(0xe50000),
                rgb(0xee0000),
                rgb(0x267f99),
                rgb(0x000000),
                rgb(0x800000),
                rgb(0x0451a5),
                rgb(0xa31515),
            ]
        };
        let text = if dark { rgb(0xd4d4d4) } else { rgb(0x1f1f1f) };
        Self {
            bg: theme.bg,
            text,
            gutter_text: if dark { rgb(0x6e7681) } else { rgb(0x8a8a8a) },
            gutter_active: theme.text,
            current_line: with_alpha(theme.text, if dark { 0.045 } else { 0.05 }),
            selection: if dark { rgb(0x264f78) } else { rgb(0xadd6ff) },
            selection_inactive: if dark { rgb(0x3a3d41) } else { rgb(0xe5ebf1) },
            caret: if dark { rgb(0xaeafad) } else { rgb(0x000000) },
            indent_guide: with_alpha(theme.text, if dark { 0.09 } else { 0.12 }),
            bracket_border: if dark { rgb(0x888888) } else { rgb(0xb9b9b9) },
            find_match: if dark {
                with_alpha(rgb(0x9e6a03), 0.45)
            } else {
                with_alpha(rgb(0xf8c35a), 0.5)
            },
            find_current: if dark {
                with_alpha(rgb(0x9e6a03), 0.85)
            } else {
                with_alpha(rgb(0xf5a524), 0.75)
            },
            find_current_border: if dark { rgb(0xd7a35b) } else { rgb(0xb07d00) },
            error: if dark { rgb(0xf14c4c) } else { rgb(0xe51400) },
            warning: if dark { rgb(0xcca700) } else { rgb(0xbf8803) },
            info: if dark { rgb(0x3794ff) } else { rgb(0x1a85ff) },
            scrollbar: with_alpha(mix(theme.text, theme.bg, 0.3), 0.22),
            scrollbar_hover: with_alpha(mix(theme.text, theme.bg, 0.3), 0.4),
            flash: with_alpha(theme.accent_green, 0.08),
            syntax,
        }
    }

    /// The same for a text inside another view: calmer, on a deeper ground.
    /// Only a few kinds stand out: names, texts, numbers.
    pub fn calm(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |d: u32, l: u32| rgb(if dark { d } else { l });
        let mut all = Self::new(theme);
        let (name, text) = (pick(0x8f9bab, 0x566375), pick(0xa5cf9c, 0x3d7434));
        let (number, rest) = (pick(0xe0b46e, 0x96570c), pick(0x8c8c8c, 0x6b6b6b));
        all.syntax = [rest; 20];
        for (kind, ink) in [
            (Hl::Property, name),
            (Hl::Variable, name),
            (Hl::Attribute, name),
            (Hl::String, text),
            (Hl::Escape, text),
            (Hl::Number, number),
            (Hl::Constant, number),
            (Hl::Builtin, number),
            (Hl::Keyword, number),
        ] {
            all.syntax[index(kind)] = ink;
        }
        (all.bg, all.text) = (pick(0x161616, 0xffffff), rest);
        (all.gutter_text, all.current_line) = (pick(0x6a6a6a, 0x949494), with_alpha(rest, 0.));
        all
    }

    pub fn syntax(&self, hl: Hl) -> Rgba {
        self.syntax[index(hl)]
    }
}

/// Where a kind stands in the list of colours.
fn index(hl: Hl) -> usize {
    match hl {
        Hl::Keyword => 0,
        Hl::Function => 1,
        Hl::Type => 2,
        Hl::String => 3,
        Hl::Number => 4,
        Hl::Constant => 5,
        Hl::Comment => 6,
        Hl::Property => 7,
        Hl::Variable => 8,
        Hl::Builtin => 9,
        Hl::Operator => 10,
        Hl::Punctuation => 11,
        Hl::Tag => 12,
        Hl::Attribute => 13,
        Hl::Escape => 14,
        Hl::Macro => 15,
        Hl::Label => 16,
        Hl::Heading => 17,
        Hl::Link => 18,
        Hl::Emphasis => 19,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_colours_are_readable() {
        for theme in [Theme::dark(), Theme::light()] {
            let c = EditorColors::new(&theme);
            for hl in [Hl::Keyword, Hl::String, Hl::Comment, Hl::Function, Hl::Type, Hl::Number] {
                let ratio = bhippi_ui::theme::contrast(c.syntax(hl), c.bg);
                assert!(ratio >= 3.0, "{hl:?} contrast {ratio} too low");
            }
            assert!(bhippi_ui::theme::contrast(c.text, c.bg) >= 7.0);
            let c = EditorColors::calm(&theme);
            for hl in [Hl::Property, Hl::String, Hl::Number, Hl::Punctuation] {
                let ratio = bhippi_ui::theme::contrast(c.syntax(hl), c.bg);
                assert!(ratio >= 4.5, "{hl:?} contrast {ratio} too low");
            }
        }
    }
}
