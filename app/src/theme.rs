use gpui::{Rgba, WindowAppearance, rgb};

/// Design tokens. Views take colors from here, never from literals.
#[derive(Debug, Clone, Copy)]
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
        }
    }
}

pub const FONT_UI: &str = "Segoe UI";
pub const FONT_SERIF: &str = "Georgia";
