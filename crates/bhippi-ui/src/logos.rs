//! Provider logos for the model picker and everywhere a provider is shown.
//! Files and their sources are listed in `assets/providers/SOURCES.md`; marks
//! belong to their owners.
//!
//! A logo is always drawn for the size it is shown at: scaled down from a
//! bigger picture, its fine lines come out grainy.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use gpui::{Div, Image, ImageFormat, Rgba, img, prelude::*, px, rgb, svg};

/// A logo and how to show it.
pub struct Logo {
    key: &'static str,
    svg: &'static str,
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
    ("open-models", include_str!("../assets/providers/open-models.svg"), Some(0x2F6F8F)),
    ("antigravity", include_str!("../assets/providers/antigravity.svg"), None),
    // Who made an open model.
    ("model-qwen", include_str!("../assets/providers/model-qwen.svg"), Some(0x615CED)),
    ("model-deepseek", include_str!("../assets/providers/model-deepseek.svg"), Some(0x4D6BFE)),
    ("model-meta", include_str!("../assets/providers/model-meta.svg"), Some(0x0467DF)),
    ("model-mistralai", include_str!("../assets/providers/model-mistralai.svg"), Some(0xFA520F)),
    ("model-nvidia", include_str!("../assets/providers/model-nvidia.svg"), Some(0x76B900)),
    ("model-google", include_str!("../assets/providers/model-google.svg"), Some(0x4285F4)),
    ("model-minimax", include_str!("../assets/providers/model-minimax.svg"), Some(0xE73562)),
    ("model-bytedance", include_str!("../assets/providers/model-bytedance.svg"), Some(0x3C8CFF)),
    ("model-zdotai", include_str!("../assets/providers/model-zdotai.svg"), Some(0x45464F)),
    ("model-microsoft", include_str!("../assets/providers/model-microsoft.svg"), Some(0x5E5E5E)),
    ("model-ibm", include_str!("../assets/providers/model-ibm.svg"), Some(0x052FAD)),
    (
        "model-huggingface",
        include_str!("../assets/providers/model-huggingface.svg"),
        Some(0xFF9D00),
    ),
    ("model-xiaomi", include_str!("../assets/providers/model-xiaomi.svg"), Some(0xFF6900)),
    ("model-baidu", include_str!("../assets/providers/model-baidu.svg"), Some(0x2932E1)),
    ("model-lg", include_str!("../assets/providers/model-lg.svg"), Some(0xA50034)),
];

static ALL: LazyLock<Vec<Logo>> = LazyLock::new(|| {
    LOGOS.iter().map(|(key, svg, tile)| Logo { key, svg, tile: tile.map(rgb) }).collect()
});

/// The files for GPUI's `svg()` element, as `logos/<key>.svg`.
pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
    let key = path.strip_prefix("logos/")?.strip_suffix(".svg")?;
    LOGOS.iter().find(|(k, ..)| *k == key).map(|(_, svg, _)| svg.as_bytes())
}

/// Single-colour Simple Icons paths have no fill; draw them white on the tile.
fn whiten(svg: &str) -> String {
    svg.replacen("<svg ", "<svg fill=\"#ffffff\" ", 1)
}

/// The same drawing with another width and height, on white: see-through
/// edges come out grey when they are drawn smaller.
fn sized(svg: &str, side: u32) -> String {
    let Some((head, rest)) = svg.split_once('>') else { return svg.to_string() };
    let keep = |word: &&str| !word.starts_with("width=") && !word.starts_with("height=");
    let head: Vec<&str> = head.split(' ').filter(keep).collect();
    let head =
        head.join(" ").replacen("<svg", &format!("<svg width=\"{side}\" height=\"{side}\""), 1);
    format!("{head}>{WHITE}{rest}")
}

const WHITE: &str = "<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>";

/// How big a single-colour mark is on its tile: about two thirds, and whole
/// pixels on every side, so that it sits in the middle and stays sharp.
fn mark_on(tile: f32) -> f32 {
    let odd = tile.round() % 2.;
    ((tile * 0.66 - odd) / 2.).round() * 2. + odd
}

impl Logo {
    /// The drawing for a page (the phone's), white if it stands on a tile.
    pub fn page_svg(&self) -> String {
        if self.tile.is_some() { whiten(self.svg) } else { self.svg.to_string() }
    }

    /// The logo on its rounded tile, `size` wide.
    pub fn on_tile(&self, size: f32) -> Div {
        let round = px(size * 0.28);
        gpui::div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded(round)
            // One in its own colours is made for white, so all have one shape.
            .bg(self.tile.unwrap_or(rgb(0xFFFFFF)))
            .map(|tile| match self.tile {
                Some(_) => tile.child(
                    svg()
                        .path(format!("logos/{}.svg", self.key))
                        .flex_none()
                        .size(px(mark_on(size)))
                        .text_color(gpui::white()),
                ),
                None => {
                    tile.child(img(self.picture(size)).flex_none().size(px(size)).rounded(round))
                }
            })
    }

    /// In its own colours, with two pixels for each one shown.
    fn picture(&self, size: f32) -> Arc<Image> {
        type Pictures = HashMap<(&'static str, u32), Arc<Image>>;
        static MADE: LazyLock<Mutex<Pictures>> = LazyLock::new(Mutex::default);
        let side = (size * 2.).round().max(1.) as u32;
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        let new = || {
            let svg = sized(self.svg, side);
            Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
        };
        Arc::clone(made.entry((self.key, side)).or_insert_with(new))
    }
}

/// The logo for a provider, matched by its id or display name (case-insensitive prefix).
pub fn provider_logo(name: &str) -> Option<&'static Logo> {
    let lower = name.to_lowercase().replacen("open models", "open-models", 1);
    ALL.iter().find(|logo| lower.starts_with(logo.key))
}

/// The logo of who made an open model, by its name on Hugging Face
/// (`owner/repo`). Packagers put other makers' models up, so the model's own
/// name counts before the owner's.
pub fn model_logo(id: &str) -> Option<&'static Logo> {
    const MAKERS: &[(&str, &str)] = &[
        // First: these are also built from others' models and named so.
        ("nemotron", "model-nvidia"),
        // Mistral 5 Nano and Flash go by this name.
        ("nemochonk", "model-mistralai"),
        ("deepseek", "model-deepseek"),
        ("qwen", "model-qwen"),
        ("qwq", "model-qwen"),
        ("gpt-oss", "codex"),
        ("llama", "model-meta"),
        ("muse-", "model-meta"),
        ("mistral", "model-mistralai"),
        ("ministral", "model-mistralai"),
        ("magistral", "model-mistralai"),
        ("devstral", "model-mistralai"),
        ("codestral", "model-mistralai"),
        ("mixtral", "model-mistralai"),
        ("gemma", "model-google"),
        ("kimi", "kimi"),
        ("minimax", "model-minimax"),
        ("seed-", "model-bytedance"),
        ("nvidia", "model-nvidia"),
        ("glm-", "model-zdotai"),
        ("zai-org", "model-zdotai"),
        ("phi-", "model-microsoft"),
        ("microsoft", "model-microsoft"),
        ("granite", "model-ibm"),
        ("smollm", "model-huggingface"),
        ("mimo-", "model-xiaomi"),
        ("ernie", "model-baidu"),
        ("exaone", "model-lg"),
    ];
    // "GLM 5 Air" is "glm-5-air" on Hugging Face.
    let lower = id.to_lowercase().replace(' ', "-");
    let (owner, name) = lower.split_once('/').unwrap_or(("", &lower));
    let of = |text: &str| MAKERS.iter().find(|(word, _)| text.contains(word)).map(|(_, key)| *key);
    let key = of(name).or_else(|| of(owner))?;
    ALL.iter().find(|logo| logo.key == key)
}

/// The logo of a chat: its provider's, or for an open model the one of who
/// made that model (`model`: its name or id).
pub fn chat_logo(provider: &str, model: Option<&str>) -> Option<&'static Logo> {
    let logo = provider_logo(provider);
    let open = logo.is_some_and(|logo| logo.key == "open-models");
    model.filter(|_| open).and_then(model_logo).or(logo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_providers_have_logos_and_others_do_not() {
        for name in [
            "claude",
            "Claude Code",
            "Codex",
            "Gemini CLI",
            "Kimi Code",
            "OpenCode",
            "Antigravity",
            "Open Models",
            "open-models",
        ] {
            assert!(provider_logo(name).is_some(), "{name}");
        }
        assert!(provider_logo("Grok Build").is_none());
        assert!(provider_logo("Demo agent").is_none());
        let of = |id| model_logo(id).map(|logo| logo.key);
        assert_eq!(of("unsloth/Qwen4-35B-A3B-GGUF"), Some("model-qwen"));
        assert_eq!(of("unsloth/DeepSeek-R1-Distill-Qwen-8B"), Some("model-deepseek"));
        assert_eq!(of("unsloth/gpt-oss-20b-GGUF"), Some("codex"));
        assert_eq!(of("nvidia/Dory-4B-GGUF"), Some("model-nvidia"));
        assert_eq!(of("someone/thing-GGUF"), None);
        assert_eq!(of("unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF"), Some("model-mistralai"));
        assert_eq!(of("GLM 5 Air"), Some("model-zdotai"));
        let chat = |provider, model| chat_logo(provider, model).map(|logo| logo.key);
        assert_eq!(chat("open-models", Some("Mistral 5 Nano")), Some("model-mistralai"));
        assert_eq!(chat("open-models", Some("bhippi-8080/qwen4")), Some("model-qwen"));
        assert_eq!(chat("open-models", Some("my own model")), Some("open-models"));
        assert_eq!(chat("open-models", None), Some("open-models"));
        assert_eq!(chat("codex", Some("qwen")), Some("codex"));
        assert!(provider_logo("Antigravity").is_some_and(|l| l.tile.is_none()));
    }

    #[test]
    fn single_colour_logos_are_drawn_white() {
        assert_eq!(whiten("<svg role=\"img\">"), "<svg fill=\"#ffffff\" role=\"img\">");
    }

    #[test]
    fn a_logo_is_drawn_for_the_size_it_is_shown_at() {
        let svg = sized("<svg width=\"120\" height=\"120\" viewBox=\"0 0 136 136\"><g/></svg>", 36);
        let head = "<svg width=\"36\" height=\"36\" viewBox=\"0 0 136 136\">";
        assert_eq!(svg, format!("{head}{WHITE}<g/></svg>"));
        let logo = provider_logo("Antigravity").unwrap();
        let (small, large) = (logo.picture(18.), logo.picture(32.));
        assert!(Arc::ptr_eq(&small, &logo.picture(18.)), "made once");
        assert!(small.bytes().starts_with(b"<svg width=\"36\" height=\"36\""));
        assert!(large.bytes().starts_with(b"<svg width=\"64\" height=\"64\""));
    }

    #[test]
    fn marks_sit_in_the_middle_of_their_tile() {
        let sizes = [14., 15., 16., 18., 22., 26., 32., 36.].map(|s| (s, mark_on(s)));
        for (tile, mark) in sizes {
            assert_eq!((tile - mark) % 2., 0., "{mark} on {tile}");
            assert!((0.6..0.75).contains(&(mark / tile)), "{mark} on {tile}");
        }
    }

    #[test]
    fn every_logo_is_served_by_its_path() {
        for logo in ALL.iter() {
            assert_eq!(load(&format!("logos/{}.svg", logo.key)), Some(logo.svg.as_bytes()));
        }
        assert_eq!(load("logos/grok.svg"), None);
        assert_eq!(load("icons/plus.svg"), None);
    }
}
