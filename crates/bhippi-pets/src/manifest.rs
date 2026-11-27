//! `pet.json`: a pet's name, personality, frame size and anchor, its
//! animations (one PNG strip each) and its effects.
//!
//! Unknown keys are ignored, and most keys are optional, so pets drawn by
//! hand or imported by the user load as long as they name their strips.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The animations every pet should have (missing ones fall back, see
/// [`fallbacks`]).
pub const REQUIRED: [&str; 12] = [
    "idle", "walk", "run", "sit", "sleep", "jump", "fall", "dragged", "land", "happy", "sad",
    "alert",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Personality {
    Calm,
    #[default]
    Playful,
    Proud,
    Lazy,
    Hyper,
}

impl Personality {
    pub const ALL: [Self; 5] = [Self::Calm, Self::Playful, Self::Proud, Self::Lazy, Self::Hyper];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str().eq_ignore_ascii_case(text.trim()))
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Playful => "playful",
            Self::Proud => "proud",
            Self::Lazy => "lazy",
            Self::Hyper => "hyper",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Calm => "Calm",
            Self::Playful => "Playful",
            Self::Proud => "Proud",
            Self::Lazy => "Lazy",
            Self::Hyper => "Hyper",
        }
    }
}

/// How the engine moves the pet while an animation plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Motion {
    /// In place.
    #[default]
    None,
    /// Fast along the ground (zoomies, slide, roll, drive).
    Dash,
    /// Thrown forward in a jump arc (pounce, leap).
    Leap,
    /// Through the air, ignoring gravity (fly).
    Fly,
}

impl Motion {
    fn parse(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "dash" | "run" | "slide" | "roll" | "drive" => Self::Dash,
            "leap" | "jump" | "pounce" => Self::Leap,
            "fly" | "hover" => Self::Fly,
            _ => Self::None,
        }
    }
}

/// What an effect does (see the crate docs for each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    /// A line from the pet to a target point (a web line), tiled with the strip.
    Line,
    /// A straight beam ahead of the pet, tiled with the strip.
    Beam,
    /// Things flying from the pet (fire, water, sound waves).
    Projectile,
    /// Small minions that walk along the ground.
    Spawn,
    /// A pair of portals: the pet goes in one and comes out of the other.
    Portal,
    /// The panel under the pet shakes (drawn in the overlay only).
    Shake,
    /// Played once where it is made (shockwave, splat, slash arc).
    Puff,
    /// Follows the pet while its animation plays (jets, scan beam).
    Attach,
}

impl EffectKind {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "line" | "web" => Self::Line,
            "beam" | "laser" => Self::Beam,
            "projectile" | "shot" => Self::Projectile,
            "spawn" | "minion" | "minions" => Self::Spawn,
            "portal" => Self::Portal,
            "shake" => Self::Shake,
            "puff" | "burst" | "once" => Self::Puff,
            "attach" | "attached" | "follow" => Self::Attach,
            _ => return None,
        })
    }

    /// A best guess from an effect's name, for manifests without a "type".
    pub fn guess(name: &str, tile: bool) -> Self {
        let n = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if has(&["portal"]) {
            Self::Portal
        } else if has(&["shake", "quake"]) {
            Self::Shake
        } else if has(&["jet", "thruster", "scan", "aura", "glow"]) {
            Self::Attach
        } else if tile && has(&["web", "line", "rope", "chain", "lasso"]) {
            Self::Line
        } else if tile || has(&["beam", "laser", "ray"]) {
            Self::Beam
        } else if has(&["shock", "ring", "splat", "puff", "burst", "slash", "arc", "dust", "spark"])
        {
            Self::Puff
        } else if has(&["soldier", "minion", "spawn", "clone", "drone", "shadow_"]) {
            Self::Spawn
        } else if has(&["fire", "flame", "spray", "water", "drop", "wave", "ball", "shot", "bolt"])
        {
            Self::Projectile
        } else {
            Self::Puff
        }
    }
}

/// One animation's entry in `pet.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct AnimSpec {
    pub file: String,
    #[serde(default = "one")]
    pub frames: u32,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default = "yes", rename = "loop")]
    pub looping: bool,
    /// Overrides the pet's anchor for this animation (e.g. hanging from the top).
    #[serde(default)]
    pub anchor: Option<[f32; 2]>,
    #[serde(default, deserialize_with = "motion")]
    pub motion: Motion,
    /// Leaves fading copies of itself behind while it moves fast.
    #[serde(default)]
    pub afterimages: bool,
}

/// How a pet hangs when picked up and comes down when let go (`"carry"`).
#[derive(Debug, Clone, Deserialize)]
pub struct CarrySpec {
    /// How it moves while held, for the record (the `dragged` strip shows
    /// it): limp, paddle, flap, struggle, spin, flail.
    #[serde(default)]
    pub style: String,
    /// Somersaults when thrown (heroes).
    #[serde(default)]
    pub flip: bool,
    /// Flaps to stay up while held: swings slower and lighter.
    #[serde(default)]
    pub hovers: bool,
    /// The animation of a hard landing (a superhero landing).
    #[serde(default)]
    pub hard_land: Option<String>,
    /// The animation of a smash landing (shockwave and a crack).
    #[serde(default)]
    pub smash_land: Option<String>,
    /// How heavy it hangs (1 = a cat): heavier swings slower, overshoots
    /// less, is thrown less far and lands with a thump.
    #[serde(default = "unit")]
    pub weight: f32,
    /// How much it squirms while held (0 = hangs still, 1 = a lot).
    #[serde(default)]
    pub wriggle: f32,
}

impl Default for CarrySpec {
    fn default() -> Self {
        Self {
            style: String::new(),
            flip: false,
            hovers: false,
            hard_land: None,
            smash_land: None,
            weight: 1.,
            wriggle: 0.,
        }
    }
}

/// One effect's entry in `pet.json`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct EffectSpec {
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default = "one")]
    pub frames: u32,
    #[serde(default = "default_fx_fps")]
    pub fps: f32,
    #[serde(default = "yes", rename = "loop")]
    pub looping: bool,
    /// Frame size; defaults to the strip's height, square.
    #[serde(default)]
    pub size: Option<[u32; 2]>,
    /// The point of the effect frame placed on its position.
    #[serde(default)]
    pub anchor: Option<[f32; 2]>,
    /// Repeat the strip along a line or beam instead of drawing it once.
    #[serde(default)]
    pub tile: bool,
    /// The animation that fires it.
    #[serde(default)]
    pub anim: Option<String>,
    /// The frame of that animation it fires on.
    #[serde(default)]
    pub at_frame: Option<u32>,
    /// Where it starts, in the pet's (right-facing) frame.
    #[serde(default)]
    pub origin: Option<[f32; 2]>,
    /// Sprite pixels per second.
    #[serde(default)]
    pub speed: Option<f32>,
    /// How far it goes, in sprite pixels.
    #[serde(default)]
    pub range: Option<f32>,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub gravity: bool,
    /// For lines and beams drawn without a strip, "#rrggbb".
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u32>,
}

impl EffectSpec {
    pub fn kind(&self, name: &str) -> EffectKind {
        self.kind
            .as_deref()
            .and_then(EffectKind::parse)
            .unwrap_or_else(|| EffectKind::guess(name, self.tile))
    }
}

#[derive(Debug, Clone, Deserialize)]
struct RawManifest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    personality: String,
    #[serde(default)]
    size: Option<[u32; 2]>,
    #[serde(default)]
    anchor: Option<[f32; 2]>,
    #[serde(default)]
    facing: Option<String>,
    #[serde(default)]
    animations: BTreeMap<String, AnimSpec>,
    #[serde(default)]
    signature: Vec<String>,
    #[serde(default)]
    effects: BTreeMap<String, EffectSpec>,
    #[serde(default)]
    moves: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    carry: CarrySpec,
    #[serde(default)]
    reactions: BTreeMap<String, String>,
}

/// A parsed `pet.json`.
#[derive(Debug, Clone)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// "animal", "character" or "custom".
    pub kind: String,
    pub personality: Personality,
    /// Frame size in pixels.
    pub size: [u32; 2],
    /// The feet point in a frame.
    pub anchor: [f32; 2],
    /// The strips face left (the engine mirrors them so they face right).
    pub faces_left: bool,
    pub animations: BTreeMap<String, AnimSpec>,
    pub signature: Vec<String>,
    pub effects: BTreeMap<String, EffectSpec>,
    /// The engine's scripted moves this pet does (`wall_climb`, `web_swing`,
    /// `flight`, `smash_leap`, `grapple`, …), each with its own settings.
    pub moves: BTreeMap<String, serde_json::Value>,
    pub carry: CarrySpec,
    /// Animations that replace the usual reaction (`"failed": "roar"`).
    pub reactions: BTreeMap<String, String>,
}

impl Manifest {
    /// Whether the pet does scripted move `name`.
    pub fn has_move(&self, name: &str) -> bool {
        self.moves.contains_key(name)
    }

    /// A number from a move's settings.
    pub fn move_f32(&self, name: &str, key: &str, default: f32) -> f32 {
        self.moves
            .get(name)
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_f64())
            .map_or(default, |v| v as f32)
    }

    /// A yes/no from a move's settings.
    pub fn move_bool(&self, name: &str, key: &str, default: bool) -> bool {
        self.moves.get(name).and_then(|m| m.get(key)).and_then(|v| v.as_bool()).unwrap_or(default)
    }

    /// An animation named in a move's settings, if the pet has it; else
    /// `fallback` if it has that.
    pub fn move_anim(&self, name: &str, key: &str, fallback: &str) -> Option<String> {
        let named = self.moves.get(name).and_then(|m| m.get(key)).and_then(|v| v.as_str());
        named
            .filter(|a| self.animations.contains_key(*a))
            .or(Some(fallback).filter(|a| self.animations.contains_key(*a)))
            .map(String::from)
    }

    pub fn parse(json: &str) -> Result<Self, String> {
        let raw: RawManifest =
            serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if raw.animations.is_empty() {
            return Err("pet.json lists no animations".into());
        }
        for (name, anim) in &raw.animations {
            if anim.frames == 0 || anim.frames > 256 {
                return Err(format!("animation \"{name}\" has {} frames", anim.frames));
            }
            if !(anim.fps.is_finite() && anim.fps > 0.) {
                return Err(format!("animation \"{name}\" has fps {}", anim.fps));
            }
        }
        let size = raw.size.unwrap_or([32, 32]);
        if size[0] == 0 || size[1] == 0 || size[0] > 512 || size[1] > 512 {
            return Err(format!("frame size {}×{} is out of range", size[0], size[1]));
        }
        let anchor = raw.anchor.unwrap_or([size[0] as f32 / 2., size[1] as f32 - 1.]);
        let signature =
            raw.signature.into_iter().filter(|s| raw.animations.contains_key(s)).collect();
        Ok(Self {
            name: if raw.name.trim().is_empty() { raw.id.clone() } else { raw.name },
            id: raw.id,
            kind: if raw.kind.is_empty() { "custom".into() } else { raw.kind },
            personality: Personality::parse(&raw.personality).unwrap_or_default(),
            size,
            anchor,
            faces_left: raw.facing.is_some_and(|f| f.eq_ignore_ascii_case("left")),
            animations: raw.animations,
            signature,
            effects: raw.effects,
            moves: raw.moves,
            carry: raw.carry,
            reactions: raw.reactions,
        })
    }

    /// Required animations this pet does not have.
    pub fn missing(&self) -> Vec<&'static str> {
        REQUIRED.into_iter().filter(|a| !self.animations.contains_key(*a)).collect()
    }

    /// The animation actually played for `name`: itself, else the first of its
    /// fallbacks the pet has, else idle, else any.
    pub fn resolve<'a>(&'a self, name: &'a str) -> &'a str {
        if self.animations.contains_key(name) {
            return name;
        }
        for alt in fallbacks(name) {
            if self.animations.contains_key(*alt) {
                return alt;
            }
        }
        if self.animations.contains_key("idle") {
            return "idle";
        }
        self.animations.keys().next().map_or("idle", String::as_str)
    }

    /// The anchor of an animation (its own, else the pet's).
    pub fn anchor_of(&self, anim: &str) -> [f32; 2] {
        self.animations.get(anim).and_then(|a| a.anchor).unwrap_or(self.anchor)
    }

    /// The effects fired by `anim`, with the frame each fires on.
    pub fn effects_for(&self, anim: &str) -> Vec<(&str, u32)> {
        self.effects
            .iter()
            .filter(|(name, spec)| effect_fires_with(name, spec, anim, &self.signature))
            .map(|(name, spec)| (name.as_str(), spec.at_frame.unwrap_or(0)))
            .collect()
    }
}

/// Other animations to use when a pet lacks one.
pub fn fallbacks(name: &str) -> &'static [&'static str] {
    match name {
        "run" => &["walk"],
        "walk" => &["run"],
        "sleep" => &["sit"],
        "sad" => &["sit"],
        "jump" => &["fall"],
        "fall" => &["jump"],
        "dragged" => &["fall", "jump"],
        "land" => &["sit"],
        "alert" => &["happy"],
        "happy" => &["alert"],
        "climb_wall" => &["climb"],
        "wall_cling" => &["climb_wall", "climb"],
        "wall_slip" => &["wall_cling", "climb_wall", "climb"],
        "hero_land" => &["land"],
        "tuck" => &["fall"],
        _ => &[],
    }
}

/// Effects whose names do not say which animation fires them.
const KNOWN: [(&str, &[&str]); 6] = [
    ("shockwave", &["smash", "stomp"]),
    ("node", &["branch"]),
    ("jet", &["fly"]),
    ("splash", &["leap", "swim"]),
    ("roar_shake", &["roar"]),
    ("water_spray", &["trumpet"]),
];

/// Whether effect `name` plays with animation `anim`: the effect says so
/// ("anim"), or the names share a word, or a known pairing; an effect that
/// matches no animation at all goes with the first signature move.
fn effect_fires_with(name: &str, spec: &EffectSpec, anim: &str, signature: &[String]) -> bool {
    if let Some(wanted) = &spec.anim {
        return wanted == anim;
    }
    let matches = |a: &str| {
        let words = |s: &str| -> Vec<String> {
            s.to_ascii_lowercase().split('_').filter(|w| w.len() >= 3).map(String::from).collect()
        };
        let (ew, aw) = (words(name), words(a));
        KNOWN.iter().any(|(fx, anims)| *fx == name && anims.contains(&a))
            || ew.iter().any(|w| aw.contains(w))
            || name.starts_with(a)
            || a.starts_with(name)
    };
    if matches(anim) {
        return true;
    }
    // Unmatched effects go with the first signature move.
    !signature.iter().any(|s| matches(s)) && signature.first().is_some_and(|s| s == anim)
}

fn unit() -> f32 {
    1.
}
fn one() -> u32 {
    1
}
fn yes() -> bool {
    true
}
fn default_fps() -> f32 {
    8.
}
fn default_fx_fps() -> f32 {
    10.
}

fn motion<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Motion, D::Error> {
    let text = Option::<String>::deserialize(d)?;
    Ok(text.as_deref().map_or(Motion::None, Motion::parse))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEBLINE: &str = r#"{
      "id": "webline", "name": "Webline", "kind": "character", "personality": "playful",
      "size": [32, 32], "anchor": [16, 30], "facing": "right",
      "animations": {
        "idle": { "file": "idle.png", "frames": 8, "fps": 8, "loop": true },
        "walk": { "file": "walk.png", "frames": 8, "fps": 10, "loop": true },
        "hang": { "file": "hang.png", "frames": 8, "fps": 8, "loop": true, "anchor": [16, 0] },
        "web_shoot": { "file": "web_shoot.png", "frames": 6, "fps": 12, "loop": false },
        "web_swing": { "file": "web_swing.png", "frames": 8, "fps": 10, "loop": true, "anchor": [16, 0] }
      },
      "signature": ["web_shoot", "web_swing", "hang", "nope"],
      "effects": {
        "web": { "file": "fx_web.png", "frames": 1, "size": [8, 3], "fps": 1, "loop": true, "tile": true, "note": "x" },
        "web_splat": { "file": "fx_web_splat.png", "frames": 4, "size": [11, 11], "fps": 12, "loop": false, "anchor": [5, 5] }
      }
    }"#;

    #[test]
    fn parses_a_character() {
        let m = Manifest::parse(WEBLINE).unwrap();
        assert_eq!(m.id, "webline");
        assert_eq!(m.personality, Personality::Playful);
        assert_eq!(m.anchor, [16., 30.]);
        assert!(!m.faces_left);
        assert_eq!(m.signature, ["web_shoot", "web_swing", "hang"]);
        assert_eq!(m.anchor_of("hang"), [16., 0.]);
        assert_eq!(m.anchor_of("idle"), [16., 30.]);
        assert!(m.animations["web_shoot"].frames == 6 && !m.animations["web_shoot"].looping);
        assert_eq!(m.effects["web"].kind("web"), EffectKind::Line);
        assert_eq!(m.effects["web_splat"].kind("web_splat"), EffectKind::Puff);
        let fx: Vec<_> = m.effects_for("web_shoot").into_iter().map(|(n, _)| n).collect();
        assert_eq!(fx, ["web", "web_splat"]);
        assert!(m.effects_for("idle").is_empty());
        assert_eq!(
            m.missing(),
            ["run", "sit", "sleep", "jump", "fall", "dragged", "land", "happy", "sad", "alert"]
        );
    }

    #[test]
    fn fallbacks_and_defaults() {
        let m = Manifest::parse(
            r#"{"id":"x","animations":{"walk":{"file":"w.png","frames":4},"idle":{"file":"i.png"}}}"#,
        )
        .unwrap();
        assert_eq!(m.name, "x");
        assert_eq!(m.size, [32, 32]);
        assert_eq!(m.anchor, [16., 31.]);
        assert_eq!(m.resolve("run"), "walk");
        assert_eq!(m.resolve("sleep"), "idle");
        assert_eq!(m.resolve("walk"), "walk");
        assert_eq!(m.animations["idle"].frames, 1);
        assert!(m.animations["idle"].looping);
        assert_eq!(m.personality, Personality::Playful);
    }

    #[test]
    fn rejects_broken_files() {
        assert!(Manifest::parse("{").is_err());
        assert!(Manifest::parse(r#"{"id":"x","animations":{}}"#).is_err());
        assert!(
            Manifest::parse(r#"{"id":"x","animations":{"idle":{"file":"a","frames":0}}}"#).is_err()
        );
        assert!(
            Manifest::parse(r#"{"id":"x","size":[0,3],"animations":{"idle":{"file":"a"}}}"#)
                .is_err()
        );
    }

    #[test]
    fn effect_kinds_and_bindings() {
        let guess = |n, t| EffectKind::guess(n, t);
        assert_eq!(guess("beam", true), EffectKind::Beam);
        assert_eq!(guess("jet", false), EffectKind::Attach);
        assert_eq!(guess("scan_beam", false), EffectKind::Attach);
        assert_eq!(guess("portal_open", false), EffectKind::Portal);
        assert_eq!(guess("shadow_soldier", false), EffectKind::Spawn);
        assert_eq!(guess("fire_breath", false), EffectKind::Projectile);
        assert_eq!(guess("shockwave", false), EffectKind::Puff);
        assert_eq!(EffectKind::parse("Shake"), Some(EffectKind::Shake));
        let m = Manifest::parse(
            r#"{"id":"b","signature":["smash","flex","stomp"],"animations":{
              "idle":{"file":"i.png"},"smash":{"file":"s.png"},"flex":{"file":"f.png"},"stomp":{"file":"t.png"}},
              "effects":{"shockwave":{"file":"fx.png"},"spark":{"file":"x.png","anim":"flex","at_frame":2}}}"#,
        )
        .unwrap();
        assert_eq!(m.effects_for("smash"), [("shockwave", 0)]);
        assert_eq!(m.effects_for("stomp"), [("shockwave", 0)]);
        assert_eq!(m.effects_for("flex"), [("spark", 2)]);
        // An effect matching nothing goes with the first signature move.
        let m = Manifest::parse(
            r#"{"id":"c","signature":["zap"],"animations":{"idle":{"file":"i.png"},"zap":{"file":"z.png","motion":"dash"}},
              "effects":{"glitter":{"file":"g.png"}}}"#,
        )
        .unwrap();
        assert_eq!(m.effects_for("zap"), [("glitter", 0)]);
        assert_eq!(m.animations["zap"].motion, Motion::Dash);
    }
}
