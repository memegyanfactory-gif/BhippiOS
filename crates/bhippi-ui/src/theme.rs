//! Design tokens. Views take colors and fonts from here, never from literals.

use std::sync::OnceLock;

use gpui::{
    App, Font, FontFallbacks, Global, Rgba, SharedString, Window, WindowAppearance, font, rgb, rgba,
};

/// Calm, warm-neutral palette for light and dark appearance.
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
            bg: rgb(0xfaf9f5),
            bg_sidebar: rgb(0xf3f1ea),
            bg_raised: rgb(0xffffff),
            bg_hover: rgb(0xebe8df),
            bg_active: rgb(0xe3dfd3),
            border: rgb(0xe2ded3),
            text: rgb(0x1f1e1b),
            text_muted: rgb(0x6f6c63),
            text_faint: rgb(0x9a968b),
            accent: rgb(0x2f6f6a),
            success: rgb(0x3b8552),
            warn: rgb(0xb7791f),
            danger: rgb(0xb4443c),
            code_bg: rgb(0xf3f1ea),
            code_border: rgb(0xe6e2d8),
            user_bubble: rgb(0xefece3),
            link: rgb(0x2f6f6a),
            selection: rgba(0x2f6f6a40),
            danger_soft: rgba(0xb4443c14),
            warn_soft: rgba(0xb7791f14),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: rgb(0x1e1d1b),
            bg_sidebar: rgb(0x181716),
            bg_raised: rgb(0x272624),
            bg_hover: rgb(0x2c2b28),
            bg_active: rgb(0x36342f),
            border: rgb(0x33312d),
            text: rgb(0xecebe6),
            text_muted: rgb(0xa3a097),
            text_faint: rgb(0x75726a),
            accent: rgb(0x5fb3ab),
            success: rgb(0x6cbf86),
            warn: rgb(0xdba54a),
            danger: rgb(0xe0766d),
            code_bg: rgb(0x171615),
            code_border: rgb(0x2e2c29),
            user_bubble: rgb(0x2e2c29),
            link: rgb(0x6fc2ba),
            selection: rgba(0x5fb3ab55),
            danger_soft: rgba(0xe0766d1a),
            warn_soft: rgba(0xdba54a14),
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

pub const FONT_UI: &str = "Segoe UI";
pub const FONT_SERIF: &str = "Georgia";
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
