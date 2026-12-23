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
    /// The soft purple of the "Thinking deeply" line and its shimmer.
    pub thinking: Rgba,
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    /// A dark theme: light text on dark surfaces. Art and highlights that
    /// come in two versions pick theirs by this.
    pub fn is_dark(&self) -> bool {
        contrast(self.bg, rgb(0x000000)) < contrast(self.bg, rgb(0xffffff))
    }

    /// The fill of a count pill: a step up from the sidebar on the dark
    /// theme; white on the light one, where a grey fill would dim the
    /// coloured counts below 4.5:1.
    pub fn pill_fill(&self) -> Rgba {
        if self.is_dark() { self.bg_hover } else { self.bg_raised }
    }

    /// A pill toggle's track while off: the white knob needs a darker
    /// track than the light theme's selected-row grey to stand out.
    pub fn toggle_off(&self) -> Rgba {
        if self.is_dark() { self.bg_active } else { mix(self.bg_active, self.text_faint, 0.45) }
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
            text_faint: rgb(0x666666),
            accent: rgb(0x2563eb),
            // Status colours are read as text ("Signed in", "2 failed", +N
            // counts), so they keep 4.5:1 on every light surface too.
            success: rgb(0x137a38),
            warn: rgb(0x8a5a00),
            danger: rgb(0xc42020),
            code_bg: rgb(0xf2f2f2),
            code_border: rgb(0xe3e3e3),
            user_bubble: rgb(0xececec),
            link: rgb(0x1d4ed8),
            selection: rgba(0x2563eb33),
            danger_soft: rgba(0xc4202012),
            warn_soft: rgba(0x8a5a0014),
            panel: rgb(0xf6f6f6),
            diff_add: rgb(0x137a38),
            diff_del: rgb(0xc42020),
            // Deep enough for a ring or a chart line on light surfaces (3:1).
            progress: rgb(0xb07d00),
            focus_ring: rgb(0x3b82f6),
            window_border: rgb(0xcfcfcf),
            popover: rgb(0xffffff),
            // Deep enough to read as text on the light surfaces (4.5:1).
            accent_green: rgb(0x087f3d),
            graph_line: rgb(0xcdcdcd),
            thinking: rgb(0x6f55c2),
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
            danger: rgb(0xf16464),
            code_bg: rgb(0x1a1a1a),
            code_border: rgb(0x2e2e2e),
            user_bubble: rgb(0x2a2a2a),
            link: rgb(0x6aa3f8),
            selection: rgba(0x3b82f655),
            danger_soft: rgba(0xf164641a),
            warn_soft: rgba(0xd7a35b14),
            panel: rgb(0x1e1e1e),
            diff_add: rgb(0x57d68d),
            diff_del: rgb(0xf16464),
            progress: rgb(0xf5b400),
            focus_ring: rgb(0x3b82f6),
            window_border: rgb(0x3a3a3a),
            popover: rgb(0x262626),
            accent_green: rgb(0x3be47a),
            graph_line: rgb(0x3c3c3c),
            thinking: rgb(0xa99be0),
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
    let theme = cx
        .try_global::<ThemeOverride>()
        .and_then(|theme| theme.0)
        .unwrap_or_else(|| Theme::for_appearance(window.appearance()));
    ui_prefs(cx).accent.apply(theme)
}

/// Settings › General › Accent: Bhippi's toxic green in small touches (the
/// default), or the plain greys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Accent {
    /// `accent_green` on the connector and guide lines, selection markers,
    /// the focused panel's top line, the send button's ring, lit toggles'
    /// dots, meters and done dots: about 2–5 % of the screen, never fills.
    #[default]
    ToxicGreen,
    /// The same places in the theme's muted grey.
    Neutral,
}

impl Accent {
    pub const ALL: [Self; 2] = [Self::ToxicGreen, Self::Neutral];

    /// The stored value; anything unknown (or nothing) is the default.
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("neutral") => Self::Neutral,
            _ => Self::ToxicGreen,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ToxicGreen => "toxic-green",
            Self::Neutral => "neutral",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ToxicGreen => "Toxic green",
            Self::Neutral => "Neutral",
        }
    }

    /// The theme with this accent: Neutral turns the green touches grey.
    pub fn apply(self, mut theme: Theme) -> Theme {
        if self == Self::Neutral {
            theme.accent_green = theme.text_muted;
        }
        theme
    }
}

// Sizes. Measured from the Nexa reference frames at 100 % scale (see
// `docs/nexa-restyle-plan.md`, "Measured values"); views take every size
// from here, never from literals.

/// Corner radius of tiny marks: checkboxes, keycaps, count pills' inner parts.
pub const RADIUS_XS: f32 = 4.;
/// Corner radius of small controls: buttons, fields, chips, tab pills, the
/// selected segment of a segmented control, icon buttons' fill.
pub const RADIUS_SM: f32 = 6.;
/// Corner radius of menus, tooltips, dialogs and a segmented control's well.
pub const RADIUS: f32 = 8.;
/// Corner radius of cards (header cards, section cards, option tiles, the
/// chat column's task list, approvals and notices).
pub const RADIUS_LG: f32 = 10.;
/// Corner radius of big sheets (Settings) and popovers that hold cards.
pub const RADIUS_XL: f32 = 12.;
/// Corner radius of the one working surface inside the window frame.
pub const RADIUS_SURFACE: f32 = 14.;

/// Spacing scale (gaps and padding).
pub const SPACE_2XS: f32 = 2.;
pub const SPACE_XS: f32 = 4.;
pub const SPACE_SM: f32 = 6.;
pub const SPACE_MD: f32 = 8.;
pub const SPACE_LG: f32 = 12.;
pub const SPACE_XL: f32 = 16.;
pub const SPACE_2XL: f32 = 20.;
pub const SPACE_3XL: f32 = 24.;

/// Height of the window's top bar (icon groups and window buttons).
pub const TOP_BAR_H: f32 = 40.;
/// Gap between the working surface and the window's right and bottom edges:
/// none, it runs flush to them like Nexa's (the sidebar keeps its own
/// spacing on the left).
pub const SURFACE_GAP: f32 = 0.;
/// Height of every pane's header strip (chats and tool panes alike, so
/// their hairlines line up).
pub const PANE_HEADER_H: f32 = 44.;
/// Height of a pane's secondary toolbar (search, filter, tab strip).
pub const TOOLBAR_H: f32 = 36.;
/// Height of a tab pill in a pane's tab strip (terminals, files, browser).
pub const TAB_H: f32 = 26.;

/// Text sizes: small caps labels, small meta and descriptions, UI labels
/// and row titles, headings and section titles (semibold), and the 20 px
/// titles of header cards and dialogs.
pub const TEXT_CAPS: f32 = 11.;
pub const TEXT_META: f32 = 12.;
pub const TEXT_UI: f32 = 13.;
pub const TEXT_HEADING: f32 = 14.;
pub const TEXT_TITLE: f32 = 20.;
/// The one big line of a whole-window screen ("Welcome to Bhippi OS").
pub const TEXT_DISPLAY: f32 = 24.;

/// Icon glyph sizes: regular (top bar, menus, header cards), small (pane
/// headers, chips) and extra small (chevrons beside a label).
pub const ICON: f32 = 16.;
pub const ICON_SM: f32 = 14.;
pub const ICON_XS: f32 = 12.;
/// Hit box of an icon button (the top bar's, a 16 px glyph inside).
pub const ICON_BUTTON: f32 = 28.;
/// Hit box of a small icon button in pane headers and rows.
pub const ICON_BUTTON_SM: f32 = 24.;
/// Gap between neighbouring icon buttons in a group (33 px pitch, as measured).
pub const ICON_BUTTON_GAP: f32 = 5.;
/// Gap between the top bar's icon groups.
pub const GROUP_GAP: f32 = SPACE_2XL;
/// Width of each Windows caption button (minimise, maximise, close).
pub const WINDOW_BUTTON_W: f32 = 46.;

/// Height of a dialog, outline or toolbar button.
pub const BUTTON_H: f32 = 30.;
/// Height of a segmented control's well; its segments are 4 px shorter.
pub const CONTROL_H: f32 = 32.;
/// Height of a menu row and of a settings nav row.
pub const MENU_ROW_H: f32 = 30.;
/// Height of a chip (icon + text, outlined).
pub const CHIP_H: f32 = 24.;
/// Height of a count pill.
pub const COUNT_PILL_H: f32 = 16.;
/// A pill toggle: track width and height, and its knob.
pub const TOGGLE_W: f32 = 32.;
pub const TOGGLE_H: f32 = 18.;
pub const TOGGLE_KNOB: f32 = 14.;
/// A status dot beside a label.
pub const STATUS_DOT: f32 = 6.;
/// Padding inside cards, and the gap between stacked cards.
pub const CARD_PAD: f32 = SPACE_2XL;
pub const CARD_GAP: f32 = SPACE_3XL;
/// Vertical padding of a settings row (title + description, control right).
pub const ROW_PAD_Y: f32 = 18.;
/// Padding inside a tooltip.
pub const TOOLTIP_PAD_X: f32 = 10.;
pub const TOOLTIP_PAD_Y: f32 = SPACE_SM;
/// Widest a page's centred content column grows (Settings pages, galleries).
pub const CONTENT_MAX_W: f32 = 980.;
/// Side of a picker tile (icons, avatars).
pub const TILE: f32 = 40.;
/// Padding inside a popover (menus sit on it).
pub const POPOVER_PAD: f32 = SPACE_SM;

// The sidebar (measured from Nexa's frames and the user's screenshots 21,
// 23 and 27 at 100 %: the rail's tiles at x 4–40, the connector at x 51,
// the project panel's cards at x 60–258, the working surface at x 271; the
// full nav column's rows at x 12–184, 36 px tall on a 40 px pitch).

/// Width of the icon rail (the nav column with its labels hidden).
pub const SIDEBAR_RAIL_W: f32 = 64.;
/// Width of the nav column with labels.
pub const SIDEBAR_NAV_W: f32 = 196.;
/// Width of the project panel, with the connector's gutter on its left and
/// the gap to the working surface on its right.
pub const SIDEBAR_PANEL_W: f32 = 220.;
/// The project panel's left gutter (the connector runs in it) and right gap.
pub const SIDEBAR_PANEL_PAD_L: f32 = SPACE_XL;
pub const SIDEBAR_PANEL_PAD_R: f32 = SPACE_LG;
/// Height of a sidebar row: nav rows, project rows and chat cards.
pub const SIDEBAR_ROW_H: f32 = 36.;
/// Gap between nav rows (a 40 px pitch).
pub const SIDEBAR_ROW_GAP: f32 = SPACE_XS;
/// Side of a project's icon tile in the rail and the nav rows.
pub const RAIL_TILE: f32 = 36.;
/// Side of a project's icon tile in the project panel's header card.
pub const PROJECT_TILE: f32 = 28.;
/// Height of the sidebar's bottom bar (machine, settings, version, view).
pub const SIDEBAR_BOTTOM_H: f32 = 44.;

// Panels tiled in the working surface (Nexa's screenshots 32–38: a 1 px
// hairline between panels, a ~44 px header with a 14 px icon and a 13 px
// semibold title 16 px in, no hairline under the header).

/// Narrowest and shortest a panel can be dragged.
pub const PANEL_MIN_W: f32 = 240.;
pub const PANEL_MIN_H: f32 = 140.;
/// The invisible grip over a divider hairline.
pub const DIVIDER_GRIP: f32 = 7.;
/// How long panels take to move to their new places (ease-out cubic).
pub const PANEL_ANIM_MS: u64 = 200;
/// Left padding of a panel header (icon and title).
pub const PANEL_HEADER_PAD: f32 = SPACE_XL;
/// The Organize popover's width and its layout thumbnails.
pub const ORGANIZE_W: f32 = 340.;
pub const THUMB_W: f32 = 44.;
pub const THUMB_H: f32 = 30.;
/// A popped-out panel's window when it first opens.
pub const POPOUT_W: f32 = 760.;
pub const POPOUT_H: f32 = 560.;

// The right card column and the Usage panel (Nexa's screenshots 26 and 33).

/// The right card column beside the chat (Environment, Context, Changes).
pub const RIGHT_COLUMN_W: f32 = 260.;
/// Padding inside a small card (the right column's, the Usage stat cards').
pub const SMALL_CARD_PAD: f32 = SPACE_LG;
/// A sparkline under a stat card's number.
pub const SPARK_H: f32 = 28.;
/// The Activity card's bar chart and donut.
pub const CHART_H: f32 = 160.;
pub const DONUT: f32 = 148.;
/// The donut ring's thickness.
pub const DONUT_RING: f32 = 12.;

// The first-run welcome screen (Nexa's, user's screenshot 17: the mark
// ~45 px, a 24 px title, a 300 × 44 button with ~10 px corners).

/// The mark above the welcome title.
pub const WELCOME_MARK: f32 = 64.;
/// The welcome screen's Get started button.
pub const WELCOME_BUTTON_W: f32 = 300.;
pub const WELCOME_BUTTON_H: f32 = 44.;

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
    /// Toxic green touches or plain greys.
    pub accent: Accent,
    /// How many quality passes the chat's QA button runs (1–3; Settings ›
    /// Projects › Chats).
    pub qa_passes: u8,
    /// Run the QA passes by themselves after a big task (one that edited
    /// files and took more than two minutes).
    pub auto_qa: bool,
    /// Typing fields that opt in mark misspelt words with a red wavy line.
    pub spell_check: bool,
    /// Fix a misspelt word as soon as the next space or stop is typed, when
    /// the system's autocorrect list knows it ("teh" → "the").
    pub autocorrect: bool,
}

impl UiPrefs {
    /// The default chat text size.
    pub const CHAT_TEXT_SIZE: f32 = 15.;
    /// The sizes Settings offers.
    pub const CHAT_TEXT_SIZES: [f32; 5] = [13., 14., 15., 16., 18.];
    /// The default number of QA passes.
    pub const QA_PASSES: u8 = 2;
    /// The most QA passes Settings offers.
    pub const QA_PASSES_MAX: u8 = 3;
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            chat_text_size: Self::CHAT_TEXT_SIZE,
            ctrl_enter_sends: false,
            accent: Accent::default(),
            qa_passes: Self::QA_PASSES,
            auto_qa: false,
            spell_check: true,
            autocorrect: true,
        }
    }
}

impl Global for UiPrefs {}

/// Saves a changed [`UiPrefs`] (set by the app, which owns the settings
/// store); views that change a preference themselves (the composer's
/// right-click menu) call [`save_ui_prefs`].
pub struct UiPrefsSaver(pub std::rc::Rc<SavePrefs>);

/// Stores the prefs on disk (set by the app).
pub type SavePrefs = dyn Fn(UiPrefs, &mut App);

impl Global for UiPrefsSaver {}

/// Applies `prefs` and keeps them for the next start.
pub fn save_ui_prefs(prefs: UiPrefs, cx: &mut App) {
    set_ui_prefs(prefs, cx);
    if let Some(saver) = cx.try_global::<UiPrefsSaver>().map(|s| s.0.clone()) {
        saver(prefs, cx);
    }
}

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

/// The fill of a chat tile that is not in focus (several chats side by
/// side, docs/ui-mix-plan.md M2): a step back from the surface, towards
/// the window's base, so the tile in focus reads as lit.
pub fn tile_rest(theme: &Theme) -> Rgba {
    mix(theme.bg_sidebar, theme.bg, 0.45)
}

/// `colour` at `alpha` opacity (soft tints behind notices, diff lines).
pub fn with_alpha(colour: Rgba, alpha: f32) -> Rgba {
    Rgba { a: alpha, ..colour }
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
    fn the_accent_is_toxic_green_by_default() {
        assert_eq!(Accent::default(), Accent::ToxicGreen);
        assert_eq!(UiPrefs::default().accent, Accent::ToxicGreen);
        assert_eq!(Accent::parse(None), Accent::ToxicGreen);
        assert_eq!(Accent::parse(Some("something old")), Accent::ToxicGreen);
        for accent in Accent::ALL {
            assert_eq!(Accent::parse(Some(accent.as_str())), accent);
        }
        let dark = Theme::dark();
        assert_eq!(Accent::ToxicGreen.apply(dark).accent_green, rgb(0x3be47a));
        assert_eq!(Accent::Neutral.apply(dark).accent_green, dark.text_muted);
    }

    #[test]
    fn each_theme_knows_it_is_dark_or_light() {
        assert!(Theme::dark().is_dark());
        assert!(!Theme::light().is_dark());
    }

    /// The toxic green keeps its light variant: deeper, still green, and
    /// apart from the plain success colour.
    #[test]
    fn the_green_has_a_light_variant() {
        let (dark, light) = (Theme::dark(), Theme::light());
        assert_ne!(dark.accent_green, light.accent_green);
        for theme in [dark, light] {
            let g = theme.accent_green;
            assert!(g.g > g.r && g.g > g.b, "still green");
            assert_ne!(g, theme.success);
        }
    }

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
            // Status colours and links are read as text (a provider's
            // "Signed in", "2 failed", +N / −N counts, the thinking line).
            let status = [
                ("success", theme.success),
                ("warn", theme.warn),
                ("danger", theme.danger),
                ("diff add", theme.diff_add),
                ("diff del", theme.diff_del),
                ("link", theme.link),
                ("thinking", theme.thinking),
            ];
            for (surface, bg) in surfaces {
                for (role, fg) in status {
                    let ratio = contrast(fg, bg);
                    assert!(ratio >= 4.5, "{name}: {role} on {surface} is {ratio:.2}:1");
                }
            }
            // The user's bubble and the welcome screen's Get started button
            // (the background's colour on a text-coloured fill).
            let bubble = contrast(theme.text, theme.user_bubble);
            assert!(bubble >= 4.5, "{name}: text on the user bubble is {bubble:.2}:1");
            let primary = contrast(theme.bg, theme.text);
            assert!(primary >= 4.5, "{name}: the primary button is {primary:.2}:1");
            // Icons, rings and toggles in the accent are UI marks: 3:1.
            for (surface, bg) in surfaces {
                for (role, fg) in [("accent", theme.accent), ("focus ring", theme.focus_ring)] {
                    let ratio = contrast(fg, bg);
                    assert!(ratio >= 3., "{name}: {role} on {surface} is {ratio:.2}:1");
                }
            }
            // Progress rings, chart lines and series colours are graphics: 3:1.
            for (surface, bg) in surfaces {
                for (role, fg) in [("progress", theme.progress), ("green", theme.accent_green)] {
                    let ratio = contrast(fg, bg);
                    assert!(ratio >= 3., "{name}: {role} on {surface} is {ratio:.2}:1");
                }
            }
            // White on the filled buttons (primary, danger) and toggles.
            for (role, fill) in [("accent", theme.accent), ("danger", theme.danger)] {
                let ratio = contrast(rgb(0xffffff), fill);
                assert!(ratio >= 3., "{name}: white on {role} is {ratio:.2}:1");
            }
            // Count pills: their coloured numbers on the pill's fill.
            let tints = [
                ("green", theme.accent_green),
                ("warn", theme.warn),
                ("muted", theme.text_muted),
                ("faint", theme.text_faint),
            ];
            for (role, fg) in tints {
                let ratio = contrast(fg, theme.pill_fill());
                assert!(ratio >= 4.5, "{name}: {role} count on its pill is {ratio:.2}:1");
            }
            // Menu rows' trailing hints stay readable under the pointer.
            let hint = contrast(theme.text_faint, theme.bg_hover);
            assert!(hint >= 4.5, "{name}: faint on hover is {hint:.2}:1");
            // A toggle's white knob shows on its off track.
            let knob = contrast(rgb(0xffffff), theme.toggle_off());
            assert!(knob >= 1.8, "{name}: the off toggle's knob is {knob:.2}:1");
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
