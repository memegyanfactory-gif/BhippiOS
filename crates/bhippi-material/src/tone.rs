//! Colours as people write them, and as light.

use serde::{Deserialize, Serialize};

/// Red, green and blue in linear light (sRGB's primaries, daylight is white).
pub type Light = [f64; 3];

/// A colour: `"#rrggbb"` as on a screen, `[r, g, b]` in linear light, or one
/// number for a grey.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Tone {
    Screen(Hex),
    Light(Light),
    Grey(f64),
}

/// `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hex(String);

impl TryFrom<String> for Hex {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let digits = s.strip_prefix('#').unwrap_or(&s);
        let good = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
        if good { Ok(Self(format!("#{digits}"))) } else { Err(format!("{s} is no #rrggbb")) }
    }
}

impl From<Hex> for String {
    fn from(h: Hex) -> String {
        h.0
    }
}

impl Tone {
    pub fn screen(hex: &str) -> Result<Self, String> {
        Hex::try_from(hex.to_string()).map(Self::Screen)
    }

    pub fn light(&self) -> Light {
        match self {
            Self::Screen(Hex(s)) => {
                let at = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0);
                [at(1), at(3), at(5)].map(|c| linear(f64::from(c) / 255.0))
            }
            Self::Light(c) => *c,
            Self::Grey(x) => [*x; 3],
        }
    }

    /// Why this can be no colour: light that is no share of light.
    pub fn wrong(&self) -> Option<String> {
        let bad = self.light().into_iter().find(|x| !(0.0..=1.0).contains(x))?;
        Some(format!("{bad} is no share of light, which goes from 0 to 1"))
    }
}

/// From what a screen is told to light, as sRGB has it.
pub fn linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// And back: `#rrggbb` of a light.
pub fn hex(c: Light) -> String {
    let shown =
        |c: f64| if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    let [r, g, b] = c.map(|c| (shown(c).clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}
