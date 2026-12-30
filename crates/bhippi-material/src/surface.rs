//! A surface: a small program in GLSL that draws one seamless tile by sums
//! (`surfaces/*.glsl`). What it is and what can be set about it stands in its
//! first lines, after `//!`.

use serde::Serialize;

use crate::material::Look;
use crate::tone::{Light, Tone};

/// One thing that can be set about a surface.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Setting {
    pub key: String,
    pub value: f64,
    pub low: f64,
    pub high: f64,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Color {
    pub key: String,
    pub value: Tone,
    pub about: String,
}

/// How a layer is laid on a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lay {
    /// As it comes.
    #[default]
    Any,
    /// Rows run level, upwards.
    Up,
    /// Along the longest side of every part that hangs together.
    Grain,
    /// As the model's own map lies: cloth.
    Own,
    /// Seen from above: water and its waves.
    Top,
}

/// The photograph that a surface is painted from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Picture {
    /// Its folder in `pictures/`.
    pub name: String,
    /// Its mean colour.
    pub mean: Light,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Surface {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub about: String,
    /// Metres that one tile covers.
    pub size: f64,
    /// Metres from its lowest to its highest place.
    pub deep: f64,
    pub lay: Option<Lay>,
    /// It has holes: nothing is there where its alpha is low.
    pub cut: bool,
    pub needs: Vec<String>,
    pub sets: Vec<Setting>,
    pub colors: Vec<Color>,
    /// Its physical nature where it is not the usual one.
    pub look: Look,
    pub picture: Option<Picture>,
    #[serde(skip)]
    pub code: String,
}

/// Names that a surface's program uses itself.
const TAKEN: [&str; 10] = ["col", "h", "rough", "metal", "ao", "alpha", "glow", "spec", "u", "s"];

/// What `pictures/<name>/about.json` says.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct About {
    pub size: f64,
    pub deep: f64,
    pub main: Tone,
}

/// The first number of a text: `0.96   metres one tile covers`.
fn number(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// A word and what comes after it.
fn split(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let (a, b) = text.split_once(char::is_whitespace)?;
    Some((a, b.trim()))
}

impl Setting {
    /// `spread 1.0 0..1 A few points, or all of it`.
    fn read(text: &str) -> Option<Self> {
        let (key, rest) = split(text)?;
        let (value, rest) = split(rest)?;
        let (range, about) = split(rest)?;
        let (low, high) = range.split_once("..")?;
        Some(Self {
            key: key.into(),
            value: value.parse().ok()?,
            low: low.parse().ok()?,
            high: high.parse().ok()?,
            about: about.into(),
        })
    }
}

impl Surface {
    /// Reads `<id>.glsl`; `picture` finds what is known of a photograph.
    pub fn read(
        id: &str,
        text: &str,
        picture: impl Fn(&str) -> Option<About>,
    ) -> Result<Self, String> {
        let bad = |line: &str| format!("{id}: cannot read \"{line}\"");
        let mut out = Self {
            id: id.into(),
            name: String::new(),
            kind: String::new(),
            about: String::new(),
            size: 0.0,
            deep: 0.0,
            lay: None,
            cut: false,
            needs: Vec::new(),
            sets: Vec::new(),
            colors: Vec::new(),
            look: Look::default(),
            picture: None,
            code: String::new(),
        };
        let (mut size, mut deep, mut from) = (None, None, None);
        let mut colors: Vec<(String, String, String)> = Vec::new();
        let mut look = serde_json::Map::new();
        for line in text.lines() {
            let Some(said) = line.strip_prefix("//!") else {
                out.code.push_str(line);
                out.code.push('\n');
                continue;
            };
            let said = said.trim_start();
            let end = said.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(said.len());
            let (key, rest) = said.split_at(end);
            let rest = rest.strip_prefix(':').unwrap_or(rest).trim();
            match key {
                "set" => out.sets.push(Setting::read(rest).ok_or_else(|| bad(line))?),
                "color" => {
                    let (key, rest) = split(rest).ok_or_else(|| bad(line))?;
                    let (value, about) = split(rest).ok_or_else(|| bad(line))?;
                    colors.push((key.into(), value.into(), about.into()));
                }
                "needs" => out.needs.extend(rest.split_whitespace().map(str::to_string)),
                "look" => {
                    for part in rest.split_whitespace() {
                        let (k, v) = part.split_once('=').ok_or_else(|| bad(line))?;
                        let number = |v: &str| v.parse::<f64>().map_err(|_| bad(line));
                        let v = if v.contains(',') {
                            v.split(',').map(number).collect::<Result<Vec<_>, _>>()?.into()
                        } else if v.starts_with('#') {
                            serde_json::Value::from(v)
                        } else {
                            number(v)?.into()
                        };
                        look.insert(k.into(), v);
                    }
                }
                "size" => size = Some(number(rest).ok_or_else(|| bad(line))?),
                "deep" => deep = Some(number(rest).ok_or_else(|| bad(line))?),
                "name" => out.name = rest.into(),
                "kind" => out.kind = rest.into(),
                "about" => out.about = rest.into(),
                "lay" => {
                    out.lay = Some(serde_json::from_value(rest.into()).map_err(|_| bad(line))?);
                }
                "cut" => out.cut = !matches!(rest, "" | "0"),
                "picture" => from = Some(rest.to_string()),
                _ => return Err(bad(line)),
            }
        }
        out.look = serde_json::from_value(look.into()).map_err(|e| format!("{id}: {e}"))?;
        let mut mean = None;
        if let Some(name) = from {
            let about = picture(&name).ok_or(format!("{id}: there is no picture called {name}"))?;
            size = size.or(Some(about.size));
            deep = deep.or(Some(about.deep));
            out.picture = Some(Picture { name, mean: about.main.light() });
            mean = Some(about.main);
        }
        out.size = size.filter(|s| *s > 0.0).ok_or(format!("{id}: it does not say its size"))?;
        out.deep = deep.unwrap_or(0.0);
        for (key, value, about) in colors {
            let value = match (value.as_str(), &mean) {
                ("auto", Some(mean)) => mean.clone(),
                (hex, _) => Tone::screen(hex).map_err(|e| format!("{id}: {key}: {e}"))?,
            };
            out.colors.push(Color { key, value, about });
        }
        if out.sets.len() > SETS || out.colors.len() > COLORS {
            return Err(format!("{id}: more than {SETS} settings or {COLORS} colours"));
        }
        if let Some(q) = out.sets.iter().find(|q| TAKEN.contains(&q.key.as_str())) {
            return Err(format!("{id}: a setting must not be called {}", q.key));
        }
        out.code = out.code.trim().to_string();
        Ok(out)
    }
}

/// So many settings and colours fit into what a painter is told.
pub const SETS: usize = 32;
pub const COLORS: usize = 6;
