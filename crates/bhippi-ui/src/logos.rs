//! Provider logos for the model picker. Files and their sources are listed in
//! `assets/providers/SOURCES.md`; marks belong to their owners.

use std::sync::{Arc, OnceLock};

use gpui::{Image, ImageFormat, Rgba, rgb};

/// A logo and how to show it.
pub struct Logo {
    pub image: Arc<Image>,
    /// Tile colour behind a single-colour logo; `None` when the logo brings its own background.
    pub tile: Option<Rgba>,
}

/// `(key, svg, tile colour)`: the brand colour, or a mid grey for black marks so
/// they read on light and dark; `None` = full-colour logo drawn as is.
const LOGOS: &[(&str, &str, Option<u32>)] = &[
    ("claude", include_str!("../assets/providers/claude.svg"), Some(0xD97757)),
    ("codex", include_str!("../assets/providers/codex.svg"), Some(0x45464F)),
    ("gemini", include_str!("../assets/providers/gemini.svg"), Some(0x8E75B2)),
    ("kimi", include_str!("../assets/providers/kimi.svg"), Some(0x45464F)),
    ("opencode", include_str!("../assets/providers/opencode.svg"), Some(0x45464F)),
    ("antigravity", include_str!("../assets/providers/antigravity.svg"), None),
];

/// Single-colour Simple Icons paths have no fill; draw them white on the tile.
fn whiten(svg: &str) -> String {
    svg.replacen("<svg ", "<svg fill=\"#ffffff\" ", 1)
}

/// The logo for a provider, matched by its id or display name (case-insensitive prefix).
pub fn provider_logo(name: &str) -> Option<&'static Logo> {
    static CACHE: OnceLock<Vec<(&'static str, Logo)>> = OnceLock::new();
    let logos = CACHE.get_or_init(|| {
        LOGOS
            .iter()
            .map(|(key, svg, tile)| {
                let bytes = if tile.is_some() { whiten(svg) } else { (*svg).to_string() };
                let image = Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.into_bytes()));
                (*key, Logo { image, tile: tile.map(rgb) })
            })
            .collect()
    });
    let lower = name.to_lowercase();
    logos.iter().find(|(key, _)| lower.starts_with(key)).map(|(_, logo)| logo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_providers_have_logos_and_others_do_not() {
        for name in
            ["claude", "Claude Code", "Codex", "Gemini CLI", "Kimi Code", "OpenCode", "Antigravity"]
        {
            assert!(provider_logo(name).is_some(), "{name}");
        }
        assert!(provider_logo("Grok Build").is_none());
        assert!(provider_logo("Demo agent").is_none());
        assert!(provider_logo("Antigravity").is_some_and(|l| l.tile.is_none()));
    }

    #[test]
    fn single_colour_logos_are_drawn_white() {
        assert_eq!(whiten("<svg role=\"img\">"), "<svg fill=\"#ffffff\" role=\"img\">");
    }
}
