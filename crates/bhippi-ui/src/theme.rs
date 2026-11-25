//! Design tokens. Views take colors and fonts from here, never from literals.

use std::sync::OnceLock;

use gpui::{
    App, Font, FontFallbacks, Global, Rgba, SharedString, Window, WindowAppearance, font, rgb, rgba,
};

/// Neutral greys (no warm tint) for light and dark appearance; the dark one
/// follows `docs/design-reference.md`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub bg: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_raised: Rgba,
    pub bg_hover: Rgba,
    pub bg_active: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,
    pub accent: Rgba,
    pub success: Rgba,
    pub warn: Rgba,
    pub danger: Rgba,
    /// Background of fenced code blocks and inline code.
    pub code_bg: Rgba,
    /// Border around fenced code blocks.
    pub code_border: Rgba,
    /// Background of the user's message bubbles.
    pub user_bubble: Rgba,
    /// Link text.
    pub link: Rgba,
    /// Text selection highlight in inputs.
    pub selection: Rgba,
    /// Soft tint behind error notices.
    pub danger_soft: Rgba,
    /// Soft tint behind warnings and approval cards.
    pub warn_soft: Rgba,
    /// Side panels and tool panes (a step off the window background).
    pub panel: Rgba,
    /// `+N` line counts and added lines.
    pub diff_add: Rgba,
    /// `−N` line counts and removed lines.
    pub diff_del: Rgba,
    /// Progress: the working dots, a nearly full context ring.
    pub progress: Rgba,
    /// Keyboard focus rings.
    pub focus_ring: Rgba,
    /// The 1 px frame around the project window.
    pub window_border: Rgba,
    /// Menus and popovers.
    pub popover: Rgba,
    /// Bhippi's signature toxic green, used sparingly (a few percent of the
    /// UI): finished chats' dots, the live lines of a working chat tree, the
    /// selected marker, small highlights. Never large fills.
    pub accent_green: Rgba,
    /// The chat graph's resting lines (rails and branches of idle trees).
    pub graph_line: Rgba,
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: rgb(0xfafafa),
            bg_sidebar: rgb(0xf2f2f2),
            bg_raised: rgb(0xffffff),
            bg_hover: rgb(0xe9e9e9),
            bg_active: rgb(0xe2e2e2),
            border: rgb(0xe0e0e0),
            text: rgb(0x1d1d1d),
            // Secondary text keeps 4.5:1 on every light surface (WCAG AA).
            text_muted: rgb(0x555555),
            text_faint: rgb(0x6b6b6b),
            accent: rgb(0x2563eb),
            success: rgb(0x16a34a),
            warn: rgb(0xb7791f),
            danger: rgb(0xdc2626),
            code_bg: rgb(0xf2f2f2),
            code_border: rgb(0xe3e3e3),
            user_bubble: rgb(0xececec),
            link: rgb(0x2563eb),
            selection: rgba(0x2563eb33),
            danger_soft: rgba(0xdc262612),
            warn_soft: rgba(0xb7791f14),
            panel: rgb(0xf6f6f6),
            diff_add: rgb(0x16a34a),
            diff_del: rgb(0xdc2626),
            progress: rgb(0xd99a00),
            focus_ring: rgb(0x3b82f6),
            window_border: rgb(0xcfcfcf),
            popover: rgb(0xffffff),
            // Deep enough to read as text on the light surfaces (4.5:1).
            accent_green: rgb(0x087f3d),
            graph_line: rgb(0xcdcdcd),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: rgb(0x1f1f1f),
            bg_sidebar: rgb(0x1a1a1a),
            bg_raised: rgb(0x2a2a2a),
            bg_hover: rgb(0x2c2c2c),
            bg_active: rgb(0x333333),
            border: rgb(0x2e2e2e),
            text: rgb(0xe8e8e8),
            // Secondary text keeps 4.5:1 on every dark surface (WCAG AA).
            text_muted: rgb(0xa8a8a8),
            text_faint: rgb(0x959595),
            accent: rgb(0x3b82f6),
            success: rgb(0x57d68d),
            warn: rgb(0xd7a35b),
            danger: rgb(0xf06060),
            code_bg: rgb(0x1a1a1a),
            code_border: rgb(0x2e2e2e),
            user_bubble: rgb(0x2a2a2a),
            link: rgb(0x6aa3f8),
            selection: rgba(0x3b82f655),
            danger_soft: rgba(0xf060601a),
            warn_soft: rgba(0xd7a35b14),
            panel: rgb(0x1e1e1e),
            diff_add: rgb(0x57d68d),
            diff_del: rgb(0xf06060),
            progress: rgb(0xf5b400),
            focus_ring: rgb(0x3b82f6),
            window_border: rgb(0x3a3a3a),
            popover: rgb(0x262626),
            accent_green: rgb(0x3be47a),
            graph_line: rgb(0x3c3c3c),
        }
    }
}

/// Forces a theme regardless of the window appearance (a settings toggle, demos).
#[derive(Default)]
struct ThemeOverride(Option<Theme>);

impl Global for ThemeOverride {}

/// Sets or clears (`None`) the theme override and redraws every window.
pub fn set_theme_override(theme: Option<Theme>, cx: &mut App) {
    cx.set_global(ThemeOverride(theme));
    cx.refresh_windows();
}

/// The theme views should paint with: the override if set, else the one
/// matching the window's appearance.
pub fn active_theme(window: &Window, cx: &App) -> Theme {
    cx.try_global::<ThemeOverride>()
        .and_then(|theme| theme.0)
        .unwrap_or_else(|| Theme::for_appearance(window.appearance()))
}

/// Corner radius of cards, dialogs and menus.
pub const RADIUS: f32 = 8.;
/// Corner radius of cards in the chat column (task list, approvals,
/// notices), as the design reference draws them.
pub const RADIUS_LG: f32 = 10.;
/// Corner radius of small controls: buttons, fields, chips, tab pills.
pub const RADIUS_SM: f32 = 6.;
/// Height of every pane's header strip (chats and tool panes alike, so
/// their hairlines line up), the same as the title bar.
pub const PANE_HEADER_H: f32 = 44.;
/// Height of a pane's secondary toolbar (search, filter, tab strip).
pub const TOOLBAR_H: f32 = 36.;
/// Height of a tab pill in a pane's tab strip (terminals, files, browser).
pub const TAB_H: f32 = 26.;
/// Text sizes: UI labels, small meta, and headings (semibold).
pub const TEXT_UI: f32 = 13.;
pub const TEXT_META: f32 = 12.;
pub const TEXT_HEADING: f32 = 14.;
/// Height of a dialog or toolbar button.
pub const BUTTON_H: f32 = 28.;

/// The one sans-serif family used for everything, prose included.
pub const FONT_UI: &str = "Segoe UI";
/// Kept for compatibility; Bhippi no longer draws serif text, so this is the UI family.
pub const FONT_SERIF: &str = FONT_UI;
/// Preferred monospace family; see [`mono_font`] for the resolved one.
pub const FONT_MONO: &str = "Cascadia Code";
/// Used when [`FONT_MONO`] is not installed.
pub const FONT_MONO_FALLBACK: &str = "Consolas";

/// The installed monospace family: Cascadia Code when present, else Consolas.
pub fn mono_family(cx: &App) -> SharedString {
    static FAMILY: OnceLock<SharedString> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let installed = cx.text_system().all_font_names().iter().any(|name| name == FONT_MONO);
            if installed { FONT_MONO.into() } else { FONT_MONO_FALLBACK.into() }
        })
        .clone()
}

/// The monospace font, with Consolas as a glyph fallback.
pub fn mono_font(cx: &App) -> Font {
    let mut mono = font(mono_family(cx));
    mono.fallbacks = Some(FontFallbacks::from_fonts(vec![FONT_MONO_FALLBACK.to_string()]));
    mono
}

/// Choices from Settings › General that views read while drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPrefs {
    /// Size of chat prose and user bubbles, in pixels.
    pub chat_text_size: f32,
    /// Ctrl+Enter sends and Enter adds a line (in multi-line inputs).
    pub ctrl_enter_sends: bool,
}

impl UiPrefs {
    /// The default chat text size.
    pub const CHAT_TEXT_SIZE: f32 = 15.;
    /// The sizes Settings offers.
    pub const CHAT_TEXT_SIZES: [f32; 5] = [13., 14., 15., 16., 18.];
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self { chat_text_size: Self::CHAT_TEXT_SIZE, ctrl_enter_sends: false }
    }
}

impl Global for UiPrefs {}

/// Sets the UI preferences and redraws every window.
pub fn set_ui_prefs(prefs: UiPrefs, cx: &mut App) {
    cx.set_global(prefs);
    cx.refresh_windows();
}

/// The current UI preferences (defaults until set).
pub fn ui_prefs(cx: &App) -> UiPrefs {
    cx.try_global::<UiPrefs>().copied().unwrap_or_default()
}

/// `a` moved `t` (0–1) of the way towards `b`.
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: lerp(a.r, b.r), g: lerp(a.g, b.g), b: lerp(a.b, b.b), a: lerp(a.a, b.a) }
}

/// WCAG contrast ratio of two opaque colours (1 to 21).
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    fn luminance(c: Rgba) -> f32 {
        let channel = |v: f32| {
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_matches_known_values() {
        assert!((contrast(rgb(0x000000), rgb(0xffffff)) - 21.).abs() < 0.01);
        assert!((contrast(rgb(0x777777), rgb(0xffffff)) - 4.48).abs() < 0.02);
    }

    /// Body and secondary text stay readable (WCAG AA, 4.5:1) on every
    /// surface they are drawn on, in both themes.
    #[test]
    fn text_meets_aa_on_every_surface() {
        for (name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let surfaces = [
                ("bg", theme.bg),
                ("sidebar", theme.bg_sidebar),
                ("raised", theme.bg_raised),
                ("panel", theme.panel),
                ("popover", theme.popover),
                ("code", theme.code_bg),
            ];
            for (surface, bg) in surfaces {
                for (role, fg) in
                    [("text", theme.text), ("muted", theme.text_muted), ("faint", theme.text_faint)]
                {
                    let ratio = contrast(fg, bg);
                    assert!(ratio >= 4.5, "{name}: {role} on {surface} is {ratio:.2}:1");
                }
            }
            // The green marks small dots and short labels: text contrast on
            // every surface it sits on, and it must not be mistaken for the
            // plain success colour of diffs.
            for (surface, bg) in surfaces {
                let ratio = contrast(theme.accent_green, bg);
                assert!(ratio >= 4.5, "{name}: green on {surface} is {ratio:.2}:1");
            }
            // Resting graph lines stay quiet but visible on the sidebar.
            let line = contrast(theme.graph_line, theme.bg_sidebar);
            assert!((1.3..3.).contains(&line), "{name}: graph line is {line:.2}:1");
            // Selected and hovered rows hold muted text.
            for (surface, bg) in [("hover", theme.bg_hover), ("active", theme.bg_active)] {
                let ratio = contrast(theme.text_muted, bg);
                assert!(ratio >= 4.5, "{name}: muted on {surface} is {ratio:.2}:1");
            }
        }
    }
}
