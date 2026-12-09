//! What a model's body looks like from the front: the colour and finish of
//! its frame and where its buttons sit. Original drawings of the general
//! shape; no maker's logo or artwork.

use crate::{DeviceSpec, Family, System};

/// A side of the body, held upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
}

/// A button on the frame's edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    pub side: Side,
    /// Where it starts along its side, as a part of that side's length
    /// (from the top for Left and Right, from the left for Top).
    pub at: f32,
    /// Its length, as a part of that side's length.
    pub len: f32,
    /// Set into the frame (a touch-sensitive strip), not standing out.
    pub flush: bool,
}

const fn button(side: Side, at: f32, len: f32) -> Button {
    Button { side, at, len, flush: false }
}

const fn strip(side: Side, at: f32, len: f32) -> Button {
    Button { side, at, len, flush: true }
}

/// The frame's metal (or plastic), as it catches the light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The frame's colour: red, green, blue.
    pub frame: [u8; 3],
    /// How strongly the frame shines: 0 is matt, 1 is polished.
    pub gloss: f32,
    /// The band of frame seen around the glass, as a part of the bezel.
    pub band: f32,
    pub buttons: &'static [Button],
}

use Side::{Left, Right, Top};

const IPHONE_ACTION: &[Button] = &[
    button(Left, 0.170, 0.034),
    button(Left, 0.238, 0.064),
    button(Left, 0.320, 0.064),
    button(Right, 0.262, 0.104),
];
const IPHONE_CAMERA: &[Button] = &[
    button(Left, 0.170, 0.034),
    button(Left, 0.238, 0.064),
    button(Left, 0.320, 0.064),
    button(Right, 0.262, 0.104),
    strip(Right, 0.560, 0.074),
];
const IPHONE_SWITCH: &[Button] = &[
    button(Left, 0.168, 0.030),
    button(Left, 0.232, 0.062),
    button(Left, 0.312, 0.062),
    button(Right, 0.250, 0.100),
];
const PIXEL: &[Button] = &[button(Right, 0.262, 0.060), button(Right, 0.352, 0.124)];
const GALAXY: &[Button] = &[button(Right, 0.236, 0.124), button(Right, 0.396, 0.064)];
const ONEPLUS: &[Button] =
    &[button(Left, 0.250, 0.120), button(Right, 0.215, 0.040), button(Right, 0.300, 0.070)];
const ANDROID: &[Button] = &[button(Right, 0.230, 0.120), button(Right, 0.390, 0.064)];
const IPAD: &[Button] =
    &[button(Top, 0.860, 0.070), button(Right, 0.060, 0.046), button(Right, 0.116, 0.046)];
const TABLET: &[Button] = &[button(Top, 0.070, 0.060), button(Top, 0.150, 0.100)];

impl DeviceSpec {
    /// How the model's body is drawn.
    pub fn look(&self) -> Look {
        let pro = self.id.contains("-pro") || self.id.contains("ultra");
        let (frame, gloss) = match (self.system, self.maker, pro) {
            // Brushed titanium on the Pro iPhones, coloured aluminium on
            // the others, silver aluminium on iPads.
            // The Duo's titanium is polished to a mirror.
            (System::Ios, ..) if self.id.contains("duo") => ([0xc2, 0xbf, 0xb8], 0.95),
            (System::Ios, _, true) => ([0x9b, 0x96, 0x8d], 0.55),
            (System::Ios, ..) => ([0x4a, 0x4c, 0x52], 0.45),
            (System::Ipados, ..) => ([0xb2, 0xb4, 0xb8], 0.50),
            (_, "Samsung", true) => ([0x8c, 0x8b, 0x87], 0.55),
            (_, "Samsung", false) => ([0x5a, 0x5d, 0x64], 0.70),
            (_, "Google", _) => ([0x6a, 0x6c, 0x70], 0.60),
            (_, "OnePlus", _) => ([0x3f, 0x46, 0x44], 0.75),
            _ => ([0x44, 0x45, 0x4a], 0.35),
        };
        let number = |prefix: &str| -> u32 {
            self.id
                .strip_prefix(prefix)
                .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>())
                .and_then(|digits| digits.parse().ok())
                .unwrap_or(0)
        };
        let buttons = match (self.system, self.family, self.maker) {
            (System::Ipados, ..) => IPAD,
            (System::Ios, ..) => match number("iphone-") {
                // The camera strip came with the 16; the action button
                // with the 15 Pro, then every model from the 16 on.
                16.. if !self.id.ends_with('e') => IPHONE_CAMERA,
                16.. => IPHONE_ACTION,
                15 if pro => IPHONE_ACTION,
                _ if self.id.contains("air") || self.id.contains("duo") => IPHONE_CAMERA,
                _ => IPHONE_SWITCH,
            },
            (_, Family::Tablet, _) => TABLET,
            (_, _, "Google") => PIXEL,
            (_, _, "Samsung") => GALAXY,
            (_, _, "OnePlus") => ONEPLUS,
            _ => ANDROID,
        };
        Look { frame, gloss, band: 0.38, buttons }
    }
}
