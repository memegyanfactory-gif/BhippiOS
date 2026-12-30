//! A material: up to eight layers, each a surface with its settings, where it
//! lies, how it lies on what is under it, and what light does with it. See
//! `docs/materials/GUIDE.md`.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::surface::Lay;
use crate::tone::Tone;

/// So many layers at most.
pub const LAYERS: usize = 8;

/// A word of a mask, a blend or a look: what it is called, what it may be and
/// what it does.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Word {
    pub key: &'static str,
    /// None: it is a colour.
    pub range: Option<(f64, f64)>,
    pub about: &'static str,
}

/// What a word's value is.
trait Kind {
    fn number(&self) -> Option<f64>;
    fn tone(&self) -> Option<&Tone>;
}

impl Kind for f64 {
    fn number(&self) -> Option<f64> {
        Some(*self)
    }
    fn tone(&self) -> Option<&Tone> {
        None
    }
}

impl Kind for Tone {
    fn number(&self) -> Option<f64> {
        None
    }
    fn tone(&self) -> Option<&Tone> {
        Some(self)
    }
}

/// Words that may be left out, each with its range and what it does.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($key:ident: $ty:ty = $range:expr, $about:literal;)* }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            $(#[doc = $about] #[serde(skip_serializing_if = "Option::is_none")] pub $key: Option<$ty>,)*
        }

        impl $name {
            pub const WORDS: &'static [Word] = &[$(Word { key: stringify!($key), range: $range, about: $about }),*];

            pub fn is_empty(&self) -> bool {
                *self == Self::default()
            }

            /// These words, and `below`'s where they say nothing.
            #[must_use]
            pub fn over(&self, below: &Self) -> Self {
                Self { $($key: self.$key.clone().or_else(|| below.$key.clone()),)* }
            }

            /// What is out of its range, in words.
            pub(crate) fn wrong(&self) -> Vec<String> {
                let mut out = Vec::new();
                $(if let Some(v) = &self.$key {
                    let range: Option<(f64, f64)> = $range;
                    if let (Some(x), Some((low, high))) = (Kind::number(v), range)
                        && !(low..=high).contains(&x)
                    {
                        out.push(format!("{} is {x}, and it goes from {low} to {high}", stringify!($key)));
                    }
                    if let Some(why) = Kind::tone(v).and_then(Tone::wrong) {
                        out.push(format!("{}: {why}", stringify!($key)));
                    }
                })*
                out
            }
        }
    };
}

words! {
    /// Where a layer lies. The shares add up; each may be negative.
    Mask {
        amount: f64 = Some((-2.0, 2.0)), "everywhere";
        edges: f64 = Some((-2.0, 2.0)), "on edges that stand out";
        hollows: f64 = Some((-2.0, 2.0)), "in corners and hollows";
        up: f64 = Some((-2.0, 2.0)), "on what looks up: dust, snow, moss";
        under: f64 = Some((-2.0, 2.0)), "on what looks down";
        foot: f64 = Some((-2.0, 2.0)), "near the ground";
        noise: f64 = Some((0.0, 1.0)), "how much noise breaks it up";
        noise_size: f64 = Some((0.001, 100.0)), "metres of that noise";
        contrast: f64 = Some((0.0, 2.0)), "0.05 a sharp border, 1 a soft one";
        streaks: f64 = Some((0.0, 1.0)), "how much the noise runs down walls";
    }
}

words! {
    /// How a layer lies on what is under it.
    Blend {
        fill: f64 = Some((-2.0, 2.0)), "above 0 it lies in the low places of what is under it, below 0 on the high ones";
        own: f64 = Some((-2.0, 2.0)), "it lies where its own height is high";
        soft: f64 = Some((0.0, 2.0)), "kept for later";
        lift: f64 = Some((-50.0, 50.0)), "how thick its edge is, in millimetres: paint 0.1 to 0.4, moss 3 to 8";
    }
}

words! {
    /// What light does with it.
    Look {
        ior: f64 = Some((1.0, 4.5)), "index of refraction of what is not metal: water 1.33, plastic, stone and cloth 1.5, diamond 2.42";
        f0: f64 = Some((0.0, 1.0)), "how much is mirrored straight on, instead of `ior`";
        coat: f64 = Some((0.0, 1.0)), "clear lacquer over it: varnish, glaze, wet";
        coat_rough: f64 = Some((0.0, 1.0)), "how dull the lacquer is: glaze 0.02, varnish 0.05";
        coat_bump: f64 = Some((0.0, 1.0)), "how much of the relief the lacquer shows";
        sheen: f64 = Some((0.0, 1.0)), "fine hairs that catch light at the rim: cotton 0.12, wool 0.4, velvet 1";
        sheen_color: Tone = None, "the colour of those hairs";
        aniso: f64 = Some((0.0, 1.0)), "brushed one way: satin 0.6, brushed steel 0.8";
        scatter: f64 = Some((0.0, 1.0)), "light goes in and comes out again: marble 0.25, skin 0.5, wax 0.8";
        scatter_color: Tone = None, "the colour of that light";
        film: f64 = Some((0.0, 4095.0)), "a clear film so thin that it shimmers, in nanometres: soap 200 to 600, oil 300";
        film_vary: f64 = Some((0.0, 1.0)), "how much its thickness changes from place to place";
        film_ior: f64 = Some((1.0, 2.6)), "index of refraction of the film: soap 1.33, oil 1.47, oxides of metals 2 to 2.5";
        f82: Tone = None, "how a metal's colour fades at the rim; a named metal brings its own";
        glow: f64 = Some((0.0, 100.0)), "light it gives by itself, where the surface glows";
        glass: f64 = Some((0.0, 1.0)), "1: one sees through it (the first layer only)";
        glass_depth: f64 = Some((1e-6, 1000.0)), "metres of it that give its colour";
        disperse: f64 = Some((0.0, 0.2)), "how far it splits light into colours: diamond 0.022";
        cloudy: f64 = Some((0.0, 10_000.0)), "how milky it is, per metre";
        cloud_color: Tone = None, "the colour of the milk in it";
        veil: f64 = Some((0.0, 1.0)), "clouds and flaws inside";
        veil_size: f64 = Some((1e-5, 100.0)), "metres of those clouds";
        veil_color: Tone = None, "their colour";
        veil_dense: f64 = Some((0.0, 100_000.0)), "how dense they are, per metre";
        bounces: f64 = Some((0.0, 24.0)), "how often light is thrown back inside before it is let go: cut stones 8";
        thin: f64 = Some((0.0, 1.0)), "1: a thin wall, as of a bubble";
    }
}

/// Roughness: what is added, or what is added after a share is taken.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Rough {
    Add(f64),
    /// Added, and times.
    Both([f64; 2]),
}

fn on(off: &bool) -> bool {
    !off
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub surface: String,
    /// A measured metal: it gives `main` and `f82`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metal: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub set: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, Tone>,
    /// Metres that a tile covers here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Metres of its relief at the surface's own size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deep: Option<f64>,
    /// Degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Its colour times this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<Tone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rough: Option<Rough>,
    /// How strongly its relief shades.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bump: Option<f64>,
    /// How much its tone changes over many tiles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vary: Option<f64>,
    /// How dark its own hollows are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shade: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lay: Option<Lay>,
    #[serde(skip_serializing_if = "on")]
    pub off: bool,
    #[serde(skip_serializing_if = "Mask::is_empty")]
    pub mask: Mask,
    #[serde(skip_serializing_if = "Blend::is_empty")]
    pub blend: Blend,
    #[serde(skip_serializing_if = "Look::is_empty")]
    pub look: Look,
}

/// The numbers of a layer itself: what they may be and what they do.
pub const LAYER: &[Word] = &[
    Word { key: "size", range: Some((1e-4, 1000.0)), about: "metres that a tile covers" },
    Word { key: "deep", range: Some((0.0, 10.0)), about: "metres of its relief" },
    Word { key: "turn", range: Some((-360.0, 360.0)), about: "degrees" },
    Word { key: "tint", range: None, about: "its colour times this" },
    Word {
        key: "rough",
        range: Some((-1.0, 1.0)),
        about: "added to its roughness, or [add, times]",
    },
    Word {
        key: "bump",
        range: Some((0.0, 4.0)),
        about: "how strongly its relief shades; 1 is true",
    },
    Word {
        key: "vary",
        range: Some((0.0, 1.0)),
        about: "how much its tone changes over many tiles",
    },
    Word { key: "shade", range: Some((0.0, 2.0)), about: "how dark its own hollows are" },
];

/// How the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Show {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// Metres that the shape stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// 1: its relief is really raised.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rise: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Material {
    /// Its file's name.
    #[serde(skip)]
    pub id: String,
    pub format: String,
    pub version: u32,
    pub name: String,
    /// Its shelf: `metals`, `woods`, ...
    pub kind: String,
    /// What groups a shelf: `iron`, `oak`.
    pub family: String,
    pub about: String,
    pub order: i64,
    pub layers: Vec<Layer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<Show>,
}

impl Material {
    /// Reads `<id>.material.json`.
    pub fn read(id: &str, text: &str) -> Result<Self, String> {
        let mut m: Self = serde_json::from_str(text).map_err(|e| format!("{id}: {e}"))?;
        if m.version != 2 {
            return Err(format!("{id}: it is of version {}, and this reads version 2", m.version));
        }
        if m.layers.is_empty() {
            return Err(format!("{id}: there is no layer in it"));
        }
        m.id = id.into();
        Ok(m)
    }

    /// What the layers are called: by their surface, the second of the same
    /// one `dust-2`.
    pub fn names(&self) -> Vec<String> {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        self.layers
            .iter()
            .map(|l| {
                let nth = seen.entry(&l.surface).or_default();
                *nth += 1;
                if *nth == 1 { l.surface.clone() } else { format!("{}-{nth}", l.surface) }
            })
            .collect()
    }

    /// Where the layer called so lies: by its name or by its number from
    /// below, 1 the first.
    pub fn layer(&self, name: &str) -> Option<usize> {
        let nth = name.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        nth.filter(|n| *n < self.layers.len())
            .or_else(|| self.names().iter().position(|n| n == name))
    }
}

/// What a number of a word may be.
pub(crate) fn range(w: &Word) -> Option<RangeInclusive<f64>> {
    w.range.map(|(low, high)| low..=high)
}
