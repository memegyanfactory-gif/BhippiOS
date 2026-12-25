//! The character maker (engine plan G3.42). A person is a short list of
//! named [`Settings`]; [`make`] gives their pieces, each a mesh with its own
//! pictures, all in one place so that they fit: body, eyes, teeth, tongue,
//! lashes, brows, hair, beard and every garment.
//!
//! The body, its shapes and the suit the clothes are cut from are
//! MakeHuman's CC0 data; none of that program's code is here. Hair, eyes,
//! teeth and every picture are made here. Adults only.

mod clips;
mod clothes;
mod data;
mod face;
mod faults;
mod hair;
mod light;
mod lips;
mod math;
mod parts;
mod photo;
mod refine;
mod rig;
mod skin;
mod strand;
mod surface;

use std::collections::BTreeMap;

use bhippi_formats::glb::{self, GlbAsset, Motion, Part, Shape};
use serde::{Deserialize, Serialize};

pub use faults::Fault;
use hair::Head;
pub use hair::styles as hairstyles;
use math::*;
use rig::Hold;
use surface::Surface;

/// Where the body and its shapes come from.
pub const SOURCE: &str = "https://github.com/makehumancommunity/makehuman/tree/a8bc2d54ff0ac92e78ff71431b1023eda42bf482/makehuman/data";
pub const LICENCE: &str = "CC0-1.0 (MakeHuman body data)";
pub const AGES: [f32; 2] = [18.0, 90.0];
pub const HEIGHTS: [f32; 2] = [1.3, 2.3];

/// Skin tones by name.
pub const SKINS: [(&str, &str); 9] = [
    ("porcelain", "#e4bfab"),
    ("fair", "#dbb099"),
    ("light", "#cfa086"),
    ("medium", "#bb8d71"),
    ("olive", "#a98463"),
    ("tan", "#976c4f"),
    ("brown", "#76503b"),
    ("dark", "#573929"),
    ("deep", "#3d2a21"),
];
pub const HAIR_COLORS: [(&str, &str); 10] = [
    ("black", "#1c1816"),
    ("dark-brown", "#35241a"),
    ("brown", "#553723"),
    ("light-brown", "#7d5636"),
    ("dark-blonde", "#a1794b"),
    ("blonde", "#c9a368"),
    ("platinum", "#e2d2b0"),
    ("red", "#743a22"),
    ("grey", "#8d8a86"),
    ("white", "#d8d5cf"),
];
pub const EYE_COLORS: [(&str, &str); 7] = [
    ("brown", "#5a3518"),
    ("dark-brown", "#33200f"),
    ("hazel", "#7d5c28"),
    ("amber", "#a5691c"),
    ("green", "#55753f"),
    ("blue", "#5a7d97"),
    ("grey", "#77868f"),
];
/// Faces by name, as the face keys that make them.
const FACES: [(&str, &[(&str, f32)]); 8] = [
    ("neutral", &[]),
    (
        "smile",
        &[
            ("mouthSmileLeft", 0.65),
            ("mouthSmileRight", 0.65),
            ("mouthUpperUpLeft", 0.4),
            ("mouthUpperUpRight", 0.4),
            ("mouthLowerDownLeft", 0.12),
            ("mouthLowerDownRight", 0.12),
            ("cheekSquintLeft", 0.4),
            ("cheekSquintRight", 0.4),
        ],
    ),
    (
        "laugh",
        &[
            ("mouthSmileLeft", 0.75),
            ("mouthSmileRight", 0.75),
            ("mouthUpperUpLeft", 0.55),
            ("mouthUpperUpRight", 0.55),
            ("jawOpen", 0.4),
            ("eyeSquintLeft", 0.55),
            ("eyeSquintRight", 0.55),
        ],
    ),
    ("sad", &[("mouthFrownLeft", 0.7), ("mouthFrownRight", 0.7), ("browInnerUp", 0.9)]),
    (
        "angry",
        &[
            ("browDownLeft", 1.0),
            ("browDownRight", 1.0),
            ("mouthPressLeft", 0.5),
            ("mouthPressRight", 0.5),
            ("noseSneerLeft", 0.4),
            ("noseSneerRight", 0.4),
        ],
    ),
    (
        "surprised",
        &[
            ("browInnerUp", 0.9),
            ("browOuterUpLeft", 0.9),
            ("browOuterUpRight", 0.9),
            ("eyeWideLeft", 0.8),
            ("eyeWideRight", 0.8),
            ("jawOpen", 0.45),
        ],
    ),
    ("eyes-closed", &[("eyeBlinkLeft", 1.0), ("eyeBlinkRight", 1.0)]),
    ("wink", &[("eyeBlinkLeft", 1.0), ("mouthSmileLeft", 0.7), ("mouthSmileRight", 0.3)]),
];
/// How every face rests: eyes a little open, lips shut.
const REST: [(&str, f32); 3] =
    [("eye-left-opened-up", 0.3), ("eye-right-opened-up", 0.3), ("mouth-compression", 0.3)];
pub const BEARDS: [&str; 4] = ["none", "stubble", "short", "full"];

/// Everything that makes a person. A setting left out has its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// female or male.
    pub gender: String,
    pub age: f32,
    pub height_m: Option<f32>,
    /// 0 to 1; 0.5 is average.
    pub muscle: f32,
    pub weight: f32,
    /// Shares of African, Asian and European features.
    pub features: [f32; 3],
    /// A tone by name, or #rrggbb.
    pub skin: String,
    /// A colour for the lips; `None`: as the skin has it.
    pub lips: Option<String>,
    /// 0 to 1.
    pub freckles: f32,
    pub eyes: String,
    pub hair: String,
    pub hair_color: String,
    /// Times the style's own length.
    pub hair_length: f32,
    pub beard: String,
    /// How thick, 0 to 2.
    pub brows: f32,
    pub lashes: f32,
    pub expression: String,
    /// "t-shirt", or with a colour: "t-shirt #aa3322".
    pub clothes: Vec<String>,
    /// Sliders by name, -1 to 1.
    pub shapes: BTreeMap<String, f32>,
    /// A face of its own for every number; 0 is the plain average. `shapes`
    /// come on top.
    pub face: u64,
    /// How much its two sides differ, 0 to 1.
    pub uneven: f32,
    /// Another number, other strands.
    pub seed: u64,
    /// Times the strands: 0.3 for phones, 2 for close-ups.
    pub detail: f32,
    /// Side of the skin's picture.
    pub texture: u32,
    /// Skeleton, face keys and clips. Off: a still figure.
    pub rig: bool,
    /// A line to speak, made into the clip `say`.
    pub say: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gender: "female".into(),
            age: 28.0,
            height_m: None,
            muscle: 0.5,
            weight: 0.5,
            features: [1.0, 1.0, 1.0],
            skin: "light".into(),
            lips: None,
            freckles: 0.0,
            eyes: "brown".into(),
            hair: "bob".into(),
            hair_color: "dark-brown".into(),
            hair_length: 1.0,
            beard: "none".into(),
            brows: 1.0,
            lashes: 1.0,
            expression: "neutral".into(),
            clothes: ["t-shirt", "trousers", "shoes"].map(String::from).to_vec(),
            shapes: BTreeMap::new(),
            face: 0,
            uneven: 0.35,
            seed: 1,
            detail: 1.0,
            texture: 2048,
            rig: true,
            say: None,
        }
    }
}

/// A setting that cannot be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub setting: &'static str,
    pub value: String,
    pub message: String,
    /// What would have been right.
    pub known: Vec<String>,
}

/// The sliders by what they shape.
pub fn sliders() -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, s) in &data::human()?.sliders {
        out.entry(s.group.clone()).or_default().push(name.clone());
    }
    Ok(out)
}

/// Whether a slider also goes below zero.
pub fn two_way(slider: &str) -> bool {
    data::human().is_ok_and(|h| h.two_way(slider))
}

/// The face keys that make an expression, with their strength.
pub fn expression_keys(name: &str) -> &'static [(&'static str, f32)] {
    FACES.iter().find(|f| f.0 == name).map_or(&[], |f| f.1)
}

pub fn expressions() -> impl Iterator<Item = &'static str> {
    FACES.iter().map(|f| f.0)
}

/// Every garment, with a word on each.
pub fn garments() -> impl Iterator<Item = (&'static str, &'static str)> {
    clothes::CUTS.iter().map(|c| (c.name, c.about))
}

fn hex(text: &str) -> Option<V3> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6)?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([n >> 16, n >> 8, n].map(|v| (v & 255) as f32 / 255.0))
}

fn color(setting: &'static str, text: &str, names: &[(&str, &str)]) -> Result<V3, Wrong> {
    let named = names.iter().find(|(n, _)| *n == text).map_or(text, |(_, h)| *h);
    hex(named).ok_or_else(|| Wrong {
        setting,
        value: text.into(),
        message: "Give a colour by name or as #rrggbb.".into(),
        known: names.iter().map(|(n, _)| n.to_string()).collect(),
    })
}

fn one_of(
    setting: &'static str,
    value: &str,
    known: impl Iterator<Item = &'static str>,
) -> Result<(), Wrong> {
    let known: Vec<String> = known.map(String::from).collect();
    if known.iter().any(|k| k == value) {
        return Ok(());
    }
    let message = format!("No {setting} is called `{value}`.");
    Err(Wrong { setting, value: value.into(), message, known })
}

impl Settings {
    /// Refuses what cannot be made, naming what could.
    pub fn check(&self) -> Result<(), Wrong> {
        let within = |setting, v: f32, lo: f32, hi: f32| {
            if (lo..=hi).contains(&v) {
                return Ok(());
            }
            let message = format!("`{setting}` goes from {lo} to {hi}.");
            Err(Wrong { setting, value: v.to_string(), message, known: Vec::new() })
        };
        one_of("gender", &self.gender, ["female", "male"].into_iter())?;
        within("age", self.age, AGES[0], AGES[1])?;
        if let Some(h) = self.height_m {
            within("height_m", h, HEIGHTS[0], HEIGHTS[1])?;
        }
        within("muscle", self.muscle, 0.0, 1.0)?;
        within("weight", self.weight, 0.0, 1.0)?;
        for v in self.features {
            within("features", v, 0.0, 1.0)?;
        }
        within("features", self.features.iter().sum(), 0.01, 3.0)?;
        within("uneven", self.uneven, 0.0, 1.0)?;
        within("freckles", self.freckles, 0.0, 1.0)?;
        within("hair_length", self.hair_length, 0.3, 2.0)?;
        within("brows", self.brows, 0.0, 2.0)?;
        within("lashes", self.lashes, 0.0, 2.0)?;
        within("detail", self.detail, 0.2, 3.0)?;
        within("texture", self.texture as f32, 256.0, 4096.0)?;
        color("skin", &self.skin, &SKINS)?;
        color("eyes", &self.eyes, &EYE_COLORS)?;
        color("hair_color", &self.hair_color, &HAIR_COLORS)?;
        if let Some(l) = &self.lips {
            color("lips", l, &[])?;
        }
        one_of("hair", &self.hair, hairstyles().map(|h| h.0))?;
        one_of("beard", &self.beard, BEARDS.into_iter())?;
        one_of("expression", &self.expression, expressions())?;
        for c in &self.clothes {
            let (name, tint) = c.split_once(' ').unwrap_or((c, "#000000"));
            one_of("clothes", name, garments().map(|g| g.0))?;
            color("clothes", tint, &[])?;
        }
        let human = data::human().map_err(|message| Wrong {
            setting: "data",
            value: String::new(),
            message,
            known: Vec::new(),
        })?;
        for (name, v) in &self.shapes {
            let Some(_) = human.sliders.get(name) else {
                return Err(Wrong {
                    setting: "shapes",
                    value: name.clone(),
                    message: format!("No shape is called `{name}`."),
                    known: human.sliders.keys().cloned().collect(),
                });
            };
            within("shapes", *v, if human.two_way(name) { -1.0 } else { 0.0 }, 1.0)?;
        }
        Ok(())
    }
}

/// How many metres of face the whole picture is wide.
fn texel(human: &data::Human, points: &[V3], body: &[data::Quad]) -> f32 {
    let (mut real, mut flat) = (0.0f32, 0.0f32);
    for t in surface::triangles(body) {
        let i = t.map(|(p, _)| usize::from(p));
        let p = human.points[i[0]];
        if p[1] < 6.4 || p[2] < 0.9 {
            continue;
        }
        let [a, b, c] = i.map(|i| points[i]);
        real += len(cross(sub(b, a), sub(c, a)));
        let [a, b, c] = t.map(|(_, uv)| human.uvs[usize::from(uv)]);
        flat += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs();
    }
    (real / flat.max(1e-9)).sqrt()
}

/// The 52 face keys, under their ARKit names.
pub fn face_keys() -> Vec<&'static str> {
    rig::KEYS.iter().map(|k| k.0).collect()
}

/// Mouth shapes of speech, as face keys with their strength.
pub fn visemes() -> impl Iterator<Item = (&'static str, &'static [(&'static str, f32)])> {
    clips::VISEMES.into_iter()
}

/// The names of the bones, parents first.
pub fn bones() -> Result<Vec<&'static str>, String> {
    Ok(data::human()?.bones.iter().map(|b| b.name.as_str()).collect())
}

/// A finished person: pieces in one place, on one skeleton.
#[derive(Default)]
pub struct Person {
    /// Body first; each with what holds it and the face keys that move it.
    pub parts: Vec<Part>,
    pub bones: Vec<(String, Option<usize>, [f32; 3])>,
    pub clips: Vec<Motion>,
    /// What does not look right, and what mends it.
    pub faults: Vec<Fault>,
}

impl Person {
    /// The whole person as one `.glb` of named pieces.
    pub fn glb(&self, name: &str) -> Result<Vec<u8>, String> {
        glb::write_rigged(name, &self.parts, &self.bones, &self.clips)
    }

    /// One piece alone, on the same skeleton, without clips.
    pub fn piece(&self, part: &Part) -> Result<Vec<u8>, String> {
        glb::write_rigged(&part.asset.name, std::slice::from_ref(part), &self.bones, &[])
    }
}

/// Every point of the skin that lies inside the mouth, 0 to 1.
fn inside_mouth(human: &data::Human, used: &[bool]) -> Vec<f32> {
    let body = human.quads("body");
    let near = |i: &usize| {
        let p = human.points[*i];
        used[*i] && p[0].abs() < 0.6 && (6.2..7.05).contains(&p[1]) && p[2] > 0.3
    };
    let mut deep = vec![0.0; human.points.len()];
    for i in (0..deep.len()).filter(near) {
        let p = human.points[i];
        if let Some(front) = surface::from_front(&human.points, body, p[0], p[1]) {
            deep[i] = smooth(0.035, 0.08, front.of(&human.points)[2] - p[2]);
        }
    }
    // The neck lies behind the jaw too: only what is joined to the throat.
    let mut out = vec![0.0; deep.len()];
    let throat = [0.0, 6.68, 0.589];
    let far = |i: &usize| len(sub(human.points[*i], throat));
    let first = (0..deep.len()).filter(|i| deep[*i] > 0.0).min_by(|a, b| far(a).total_cmp(&far(b)));
    let mut next: Vec<usize> = first.into_iter().collect();
    let mut beside = vec![Vec::new(); deep.len()];
    for q in body {
        for (k, (p, _)) in q.iter().enumerate() {
            let other = q[(k + 1) % 4].0;
            beside[usize::from(*p)].push(usize::from(other));
            beside[usize::from(other)].push(usize::from(*p));
        }
    }
    while let Some(i) = next.pop() {
        if out[i] == 0.0 && deep[i] > 0.0 {
            out[i] = deep[i];
            next.extend(&beside[i]);
        }
    }
    out
}

/// Makes the person, body first.
pub fn make(s: &Settings) -> Result<Person, String> {
    s.check().map_err(|w| format!("{}: {}", w.setting, w.message))?;
    let human = data::human()?;
    let female = s.gender == "female";
    let sum: f32 = s.features.iter().sum();
    let mut points = human.build(female, s.age, s.muscle, s.weight, s.features.map(|f| f / sum));
    for (name, v) in face::sliders(s.face) {
        human.slide(&mut points, &name, v);
    }
    for (name, v) in &s.shapes {
        human.slide(&mut points, name, *v);
    }
    for (name, v) in REST {
        human.slide(&mut points, name, v);
    }
    face::uneven(human, &mut points, s.uneven, s.face ^ s.seed);
    lips::seal(human, &mut points);
    let body = human.quads("body");
    let mut used = vec![false; points.len()];
    for (p, _) in body.iter().flatten() {
        used[usize::from(*p)] = true;
    }
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (p, _) in points.iter().zip(&used).filter(|(_, u)| **u) {
        (lo, hi) = (lo.min(p[1]), hi.max(p[1]));
    }
    let tall = s.height_m.unwrap_or(if female { 1.66 } else { 1.78 });
    let k = tall / (hi - lo);
    for p in &mut points {
        *p = [p[0] * k, (p[1] - lo) * k, p[2] * k];
    }
    let normals = surface::normals(&points, body);
    let head = Head {
        human,
        base: &human.points,
        points: &points,
        normals: &normals,
        used: &used,
        size: k * 10.0,
        seed: s.seed,
    };
    let get = |r: Result<V3, Wrong>| r.map_err(|w| w.message);
    let tone = get(color("skin", &s.skin, &SKINS))?;
    let strands = get(color("hair_color", &s.hair_color, &HAIR_COLORS))?;
    let lips = match &s.lips {
        Some(l) => get(color("lips", l, &[]))?,
        None => skin::times(tone, [0.93, 0.72, 0.7]),
    };
    let grey = smooth(42.0, 85.0, s.age) * 0.85;
    let grown = lerp(strands, [0.7, 0.69, 0.67], grey * 0.8);
    // Dye is on the hair of the head only: brows, stubble and roots are not
    // pink or green. No hair grows bluer than it is green, or greener than red.
    let dyed = grown[2] > grown[1] * 1.05 || grown[1] > grown[0] * 1.05;
    let native = if dyed { [0.055, 0.04, 0.032] } else { grown };

    let rig = rig::Rig::new(human, &points);
    let mut out: Vec<(GlbAsset, Hold)> = Vec::new();
    let paint = skin::Skin {
        tone,
        lips,
        hair: native,
        photo: photo::Photo::of(female, s.age, s.features, tone)?,
        scalp: match s.hair.as_str() {
            "bald" => 0.0,
            "mohawk" => 0.35,
            // Dark between the hairs, as in the shade of a full head of hair.
            _ => 0.95,
        },
        jaw: match s.beard.as_str() {
            // Even a fresh shave leaves a shadow.
            "none" => {
                if female {
                    0.0
                } else {
                    0.13
                }
            }
            "stubble" => 0.45,
            _ => 0.82,
        },
        brows: (s.brows * 0.4).min(0.6),
        freckles: s.freckles,
        age: s.age,
        creases: {
            let much = |keys: &[&str]| {
                let of = |k: &&str| expression_keys(&s.expression).iter().find(|f| f.0 == *k);
                keys.iter().filter_map(of).map(|f| f.1).sum::<f32>() / keys.len() as f32
            };
            skin::Creases {
                smile: much(&["mouthSmileLeft", "mouthSmileRight"]),
                raised: much(&["browInnerUp", "browInnerUp", "browOuterUpLeft"]),
                drawn: much(&["browDownLeft", "browDownRight"]),
                squint: much(&["cheekSquintLeft", "eyeSquintLeft"]),
            }
        },
    };
    let masks = [
        human.mask("nose/nose-volume-incr"),
        human.mask("ears/ear-scale-incr"),
        human.mask("cheek/cheek-volume-incr"),
        human.mask("armslegs/hand-scale-incr"),
    ];
    let folds = surface::folds(&points, &normals, body);
    let eyes_at = parts::eye_balls(&head);
    let around = light::Light::new(&points, body, eyes_at[0].0, k * 1.9);
    let whole = light::Light::new(&points, body, [0.0, tall * 0.5, 0.0], tall * 0.62);
    let open: Vec<f32> = (0..points.len())
        .map(|i| match around.holds(points[i]) {
            _ if !used[i] => 1.0,
            true => around.open(points[i], normals[i]),
            false => whole.open(points[i], normals[i]),
        })
        .collect();
    let wet = inside_mouth(human, &used);
    let still = surface::normals(&human.points, body);
    let corners: Vec<skin::Corner> = (0..points.len())
        .map(|i| {
            let [x, y, z] = human.points[i];
            let mut c = [x, y, z, 0.0, 0.0, 0.0, 0.0, folds[i], 0.0, wet[i], open[i]];
            c[skin::NOSE] = masks[0][i];
            c[skin::EARS] = masks[1][i];
            c[skin::CHEEKS] = masks[2][i];
            c[skin::HANDS] = masks[3][i];
            // Palms look down and forward in the data's pose, soles down.
            let hand = smooth(4.05, 4.35, x.abs());
            let palm = dot(still[i], unit([0.0, -0.8, 0.6]));
            let sole = smooth(-7.75, -7.95, y) * smooth(0.3, 0.7, -still[i][1]);
            c[skin::PALM] = (hand * smooth(0.0, 0.45, palm)).max(sole);
            c
        })
        .collect();
    // The face has a picture of its own: in the body's it is some 300 spots
    // across, too few for a pore.
    let (front, rest): (Vec<data::Quad>, Vec<data::Quad>) = body
        .iter()
        .copied()
        .partition(|q| q.iter().all(|(_, uv)| photo::on_the_face(human.uvs[usize::from(*uv)])));
    let real = texel(human, &points, body);
    for (name, quads, frame) in
        [("body", &rest, [0.0, 0.0, 1.0, 1.0]), ("face", &front, photo::FACE)]
    {
        let (mut skinned, hold) = parts::plain(&head, name, quads, body);
        let [l, t, r, b] = frame;
        for uv in &mut skinned.uvs {
            *uv = [(uv[0] - l) / (r - l), (uv[1] - t) / (b - t)];
        }
        let spots =
            skin::by_uv(s.texture, &human.uvs, quads, &corners, frame, |c, uv| paint.paint(c, uv));
        let size = real * ((r - l) * (b - t)).sqrt() / s.texture as f32;
        skinned.maps = Some(skin::maps([s.texture; 2], &spots, size, false)?);
        skinned.soft = [0.44, 0.17, 0.11];
        out.push((skinned, hold));
    }

    let (mut eyes, hold) = parts::eyes(&head, [rig.bone("eye.R") as u16, rig.bone("eye.L") as u16]);
    let iris = get(color("eyes", &s.eyes, &EYE_COLORS))?;
    let side = (s.texture / 4).clamp(128, 512);
    let whites = lerp([0.8, 0.775, 0.75], [0.76, 0.71, 0.62], smooth(40.0, 90.0, s.age));
    let [one, other] = eyes_at.map(|(middle, r)| {
        skin::eye_picture(side, iris, whites, |way| around.open(add(middle, mul(way, r)), way))
    });
    let rows = one.chunks(side as usize).zip(other.chunks(side as usize));
    let two: Vec<skin::Paint> = rows.flat_map(|(a, b)| [a, b].concat()).collect();
    eyes.maps = Some(skin::maps([side * 2, side], &two, 0.0001, false)?);
    eyes.soft = [0.16, 0.1, 0.08];
    out.push((eyes, hold));

    let (mut teeth, hold) = parts::teeth(&head, rig.bone("head") as u16, rig.bone("jaw") as u16);
    parts::behind_the_lips(&head, &mut teeth);
    let enamel = lerp([0.93, 0.9, 0.83], [0.86, 0.78, 0.62], smooth(35.0, 85.0, s.age));
    let gum = [0.72, 0.38, 0.36];
    let picture = skin::teeth_picture(256, enamel, gum);
    teeth.maps = Some(skin::maps([256; 2], &picture, 0.0002, false)?);
    teeth.soft = [0.2, 0.17, 0.13];
    out.push((teeth, hold));
    let (mut tongue, hold) = parts::tongue(&head);
    let picture = skin::tongue_picture(256);
    tongue.maps = Some(skin::maps([256; 2], &picture, 0.0003, false)?);
    tongue.soft = [0.4, 0.14, 0.1];
    out.push((tongue, hold));

    let combed = |color: V3, grey: f32| {
        let picture = skin::hair_picture(512, 512, color, grey);
        skin::maps([512; 2], &picture, 0.0002, false)
    };
    let hairs = combed(strands, grey)?;
    let mut strand_piece = |(mut piece, hold): (GlbAsset, Hold),
                            maps: &bhippi_formats::glb::GlbMaps| {
        if !piece.indices.is_empty() {
            piece.maps = Some(maps.clone());
            out.push((piece, hold));
        }
    };
    if s.lashes > 0.0 {
        let dark = combed([0.09, 0.07, 0.06], 0.0)?;
        strand_piece(hair::lashes(&head, s.lashes, s.detail), &dark);
    }
    if s.brows > 0.0 {
        let brows = combed(mul(if dyed { native } else { strands }, 0.8), grey * 0.6)?;
        strand_piece(
            hair::brows(&head, s.brows * if female { 0.72 } else { 1.0 }, s.detail),
            &brows,
        );
    }
    let locks = hair::hair(&head, &s.hair, s.hair_length, s.detail);
    let hold = Hold::Bones(vec![rig.bone("head") as u16; locks.positions.len()]);
    if locks.cut_out {
        let (picture, solid) = skin::strands_picture(2048, 512, strands, grey);
        let maps = skin::cut_maps([2048, 512], &picture, 0.00006, false, Some(&solid))?;
        strand_piece((locks, hold), &maps);
    } else {
        strand_piece((locks, hold), &hairs);
    }
    if matches!(s.beard.as_str(), "short" | "full") {
        strand_piece(hair::beard(&head, s.beard == "full", s.detail), &hairs);
    }
    for wanted in &s.clothes {
        let (name, tint) = wanted.split_once(' ').unwrap_or((wanted, ""));
        let Some(cut) = clothes::CUTS.iter().find(|c| c.name == name) else { continue };
        let tint = hex(if tint.is_empty() { cut.color } else { tint }).unwrap_or([0.5; 3]);
        let (mut piece, hold) = clothes::sew(&head, cut);
        let picture = if cut.leather {
            skin::plain_picture(256, &[(tint, 0.62), ([0.16, 0.15, 0.14], 0.85)])
        } else {
            skin::cloth_picture(256, tint, cut.twill)
        };
        piece.maps = Some(skin::maps([256; 2], &picture, 0.0004, !cut.leather)?);
        if !piece.indices.is_empty() {
            out.push((piece, hold));
        }
    }
    let mut person = Person::default();
    let close = Surface::new(&points, &normals, &used, 0.02 * k * 10.0);
    let pieces: Vec<&GlbAsset> = out.iter().map(|(a, _)| a).collect();
    person.faults = faults::find(s, &pieces, &close, eyes_at, k * 10.0);
    let face = FACES.iter().find(|f| f.0 == s.expression).map_or(&[][..], |f| f.1);
    let keys = rig::keys(human, &rig, &points, k * 10.0);
    // How the skin's light turns with each key.
    let shade: Vec<Vec<V3>> = keys
        .iter()
        .map(|key| {
            let moved: Vec<V3> = points.iter().zip(&key.field).map(|(p, d)| add(*p, *d)).collect();
            surface::normals(&moved, body)
        })
        .collect();
    for (mut asset, hold) in out {
        let mut shapes = Vec::new();
        for (key, shade) in keys.iter().zip(&shade) {
            let weight = face.iter().find(|f| f.0 == key.name).map_or(0.0, |f| f.1);
            let mut moves = Vec::new();
            for (i, p) in asset.positions.iter().enumerate() {
                let (d, n) = match &hold {
                    Hold::Bones(bones) => {
                        let to = key.places.as_ref();
                        let to = to.map(|to| rig.carry(to, usize::from(bones[i]), *p));
                        (to.map_or([0.0; 3], |to| sub(to, *p)), [0.0; 3])
                    }
                    Hold::Skin(on) => {
                        let d = on[i].iter().filter(|m| m.1 > 0.0).fold([0.0; 3], |s, (at, w)| {
                            add(s, mul(key.field[usize::from(*at)], *w))
                        });
                        let at = usize::from(on[i][0].0);
                        let skin = matches!(asset.name.as_str(), "body" | "face");
                        (d, if skin { sub(shade[at], normals[at]) } else { [0.0; 3] })
                    }
                };
                if len(d) > 0.00003 {
                    moves.push((i as u32, d, if len(n) > 0.004 { n } else { [0.0; 3] }));
                }
            }
            if !moves.is_empty() {
                shapes.push(Shape { name: key.name.into(), weight, moves });
            }
        }
        if s.rig {
            let held = hold.bones(human);
            person.parts.push(Part {
                asset,
                joints: held.iter().map(|h| h.map(|h| h.0)).collect(),
                weights: held.iter().map(|h| h.map(|h| h.1)).collect(),
                shapes,
            });
        } else {
            for shape in shapes.iter().filter(|s| s.weight != 0.0) {
                for (i, d, n) in &shape.moves {
                    let i = *i as usize;
                    asset.positions[i] = add(asset.positions[i], mul(*d, shape.weight));
                    asset.normals[i] = unit(add(asset.normals[i], mul(*n, shape.weight)));
                }
            }
            person.parts.push(Part { asset, ..Part::default() });
        }
    }
    if s.rig {
        person.bones = (rig.names.iter().zip(&rig.parents).zip(&rig.heads))
            .map(|((n, p), h)| (n.clone(), *p, *h))
            .collect();
        person.clips = clips::all(&rig, s.say.as_deref())
            .into_iter()
            .map(|c| Motion {
                name: c.name,
                times: c.times,
                turns: c.turns,
                root: c.root,
                shapes: c.face.into_iter().map(|(n, v)| (n.to_string(), v)).collect(),
            })
            .collect();
    }
    Ok(person)
}
