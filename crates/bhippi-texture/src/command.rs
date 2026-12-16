//! Texturing as commands (engine plan §10.3 "every item is a command"), in
//! the text form and with the error shape of the mesh commands (G3.2).
//!
//! A [`TextureDoc`] holds a mesh, its UVs, its bakes and its layer stack.
//! Every change is one line, kept in order, so the list of lines is the
//! saved file: [`TextureDoc::to_text`] read back by [`TextureDoc::from_text`]
//! gives the same UVs, bakes and layers.
//!
//! ```text
//! uv_unwrap hard_angle=40 resolution=512 padding=8
//! bake resolution=512 ao_samples=64
//! material_apply name=rusty_iron
//! layer_add_fill name=snow base_color=[0.9, 0.92, 0.95] roughness=0.8
//! mask_generator layer=snow kind=dust amount=0.4
//! channel_set layer=snow channel=roughness opacity=0.5
//! ```

use std::sync::Arc;

use bhippi_geom::command::{Call, CommandError, Value, did_you_mean};
use bhippi_geom::{EdgeId, Mesh};

use crate::bake::{BakeOptions, BakeSet, HighPart, LowPart, bake_parts};
use crate::layers::{
    BlendMode, Channel, Layer, LayerSource, LayerStack, Mask, MaskOp, MaskSource, TextureSet,
};
use crate::smart::{Noise, SmartKind, SmartMask, UP, starter_set};
use crate::surface::hard_edges;
use crate::uv::{UnwrapOptions, UvMap, repack, unwrap};

/// The type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Number,
    /// A whole number, 0 or more.
    Count,
    /// `true` or `false`.
    Switch,
    /// A name: letters, digits, `_` and `-`, no spaces.
    Name,
    /// `[r, g, b]`, or one number for grey.
    Colour,
    /// `[x, y, z]`.
    Vector,
    /// Edge ids: `[3, 8]`.
    Edges,
}

impl Kind {
    pub fn written(self) -> &'static str {
        match self {
            Kind::Number => "a number",
            Kind::Count => "a whole number, 0 or more",
            Kind::Switch => "true or false",
            Kind::Name => "a name without spaces (letters, digits, _ and -)",
            Kind::Colour => "a colour [r, g, b] or one number, each 0 to 1",
            Kind::Vector => "three numbers [x, y, z]",
            Kind::Edges => "a list of edge ids [a, b, …]",
        }
    }
}

/// One parameter: its name, type, whether it must be given, and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub about: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub about: &'static str,
    pub params: &'static [Param],
}

const fn must(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, required: true, about }
}
const fn may(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, required: false, about }
}

const LAYER: Param = must("layer", Kind::Name, "The layer's name");

/// Every command, in the order the docs list them.
pub const COMMANDS: &[Spec] = &[
    Spec {
        name: "uv_unwrap",
        about: "Cuts the mesh into charts and packs them. Clears the bakes.",
        params: &[
            may("angle_limit", Kind::Number, "Most degrees a face may lean from its chart (60)"),
            may("hard_angle", Kind::Number, "Edges sharper than this many degrees become seams"),
            may("seams", Kind::Edges, "Edges no chart crosses"),
            may("resolution", Kind::Count, "Texture size the padding is for (1024)"),
            may("padding", Kind::Count, "Texels kept free between charts (4)"),
            may("texel_density", Kind::Number, "Texels per unit; left out, as many as fit"),
        ],
    },
    Spec {
        name: "uv_pack",
        about: "Packs the same charts again. Clears the bakes.",
        params: &[
            may("resolution", Kind::Count, "Texture size the padding is for (1024)"),
            may("padding", Kind::Count, "Texels kept free between charts (4)"),
            may("texel_density", Kind::Number, "Texels per unit; left out, as many as fit"),
        ],
    },
    Spec {
        name: "bake",
        about: "Bakes normal, AO, curvature, position, thickness, ID and height maps.",
        params: &[
            may("resolution", Kind::Count, "Size of the maps (256)"),
            may("antialias", Kind::Count, "Points per texel side: 1, 2 or 4 (1)"),
            may("max_distance", Kind::Number, "Farthest the detailed mesh is from this one (0.1)"),
            may("smooth_angle", Kind::Number, "Edges sharper than this shade hard (40)"),
            may("ao_samples", Kind::Count, "AO rays per point (32)"),
            may("ao_distance", Kind::Number, "How far AO looks (1)"),
            may("thickness_samples", Kind::Count, "Thickness rays per point (16)"),
            may("max_thickness", Kind::Number, "Thickness shown as 1 (1)"),
            may("curvature_samples", Kind::Count, "Curvature rays per point (16)"),
            may("curvature_radius", Kind::Number, "Width of edges (2.5 % of the mesh's size)"),
            may("curvature_scale", Kind::Number, "Strength of curvature (2)"),
            may("padding", Kind::Count, "Texels grown past chart borders (4)"),
            may("seed", Kind::Count, "Seed of the rays (1)"),
        ],
    },
    Spec {
        name: "layer_add_fill",
        about: "Adds a layer of one value per channel, on top.",
        params: &[
            must("name", Kind::Name, "A name no other layer has"),
            may("folder", Kind::Name, "The folder to put it in"),
            may("base_color", Kind::Colour, "Display-encoded (sRGB) colour"),
            may("roughness", Kind::Number, "0 mirror to 1 matt"),
            may("metallic", Kind::Number, "0 or 1"),
            may("normal", Kind::Colour, "Tangent normal, flat is [0.5, 0.5, 1]"),
            may("height", Kind::Number, "0.5 is the surface"),
            may("ao", Kind::Number, "1 is open"),
            may("emissive", Kind::Colour, "Display-encoded (sRGB) glow"),
            may("alpha", Kind::Number, "The opacity channel of the material"),
        ],
    },
    Spec {
        name: "layer_add_group",
        about: "Adds an empty folder, on top.",
        params: &[
            must("name", Kind::Name, "A name no other layer has"),
            may("folder", Kind::Name, "The folder to put it in"),
        ],
    },
    Spec { name: "layer_remove", about: "Removes a layer.", params: &[LAYER] },
    Spec {
        name: "layer_move",
        about: "Moves a layer within its folder.",
        params: &[LAYER, must("index", Kind::Count, "Its new place, 0 is the bottom")],
    },
    Spec {
        name: "layer_set",
        about: "Shows, hides, renames or fades a layer.",
        params: &[
            LAYER,
            may("opacity", Kind::Number, "0 to 1"),
            may("visible", Kind::Switch, "Is it shown"),
            may("name", Kind::Name, "Its new name"),
        ],
    },
    Spec {
        name: "channel_set",
        about: "Sets how a layer blends in one channel.",
        params: &[
            LAYER,
            must("channel", Kind::Name, "Such as base_color or roughness"),
            may("blend", Kind::Name, "Such as multiply or overlay; disabled leaves it alone"),
            may("opacity", Kind::Number, "0 to 1, times the layer's"),
        ],
    },
    Spec {
        name: "mask_generator",
        about: "Adds a smart mask, worked out from the bakes, to a layer.",
        params: &[
            LAYER,
            must(
                "kind",
                Kind::Name,
                "edge_wear, dirt, dust, slope, thickness, position, flow or grunge",
            ),
            may("op", Kind::Name, "How it joins: replace, multiply, add, subtract, max or min"),
            may("amount", Kind::Number, "How much is covered, 0 to 1 (0.4)"),
            may("softness", Kind::Number, "Width of its border (0.1)"),
            may("sharpness", Kind::Number, "edge_wear: times the curvature (1)"),
            may("up", Kind::Vector, "dust, slope: which way is up ([0, 1, 0])"),
            may("min_deg", Kind::Number, "slope: least angle from up (0)"),
            may("max_deg", Kind::Number, "slope: most angle from up (45)"),
            may("level", Kind::Number, "thickness: where it changes (0.3)"),
            may("thin", Kind::Switch, "thickness: covers thin parts (true)"),
            may("from", Kind::Number, "position: height where it starts, 0 to 1 (0)"),
            may("to", Kind::Number, "position: height where it is full (1)"),
            may(
                "scale",
                Kind::Number,
                "grunge: cells along longest side. flow: even UV repetitions from 2 to 2048 (6)",
            ),
            may("seed", Kind::Count, "grunge or flow: seed (1)"),
            may("noise_scale", Kind::Number, "Cells of the noise that breaks it up (16)"),
            may("noise_strength", Kind::Number, "How much it is broken up (0, none)"),
            may("noise_seed", Kind::Count, "Seed of that noise (1)"),
        ],
    },
    Spec {
        name: "mask_value",
        about: "Adds one value over the whole texture to a layer's mask.",
        params: &[
            LAYER,
            must("value", Kind::Number, "0 hides, 1 shows"),
            may("op", Kind::Name, "replace, multiply, add, subtract, max or min"),
        ],
    },
    Spec {
        name: "mask_invert",
        about: "Turns a layer's mask over: shown becomes hidden.",
        params: &[LAYER],
    },
    Spec {
        name: "mask_clear",
        about: "Takes a layer's mask away: all of it shows.",
        params: &[LAYER],
    },
    Spec {
        name: "material_apply",
        about: "Adds a starter smart material as a folder, on top.",
        params: &[
            must("name", Kind::Name, "Such as rusty_iron"),
            may("as", Kind::Name, "The folder's name (the material's)"),
        ],
    },
];

pub fn spec(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|s| s.name == name)
}

fn error(
    code: &'static str,
    location: impl Into<String>,
    message: impl Into<String>,
    fix: impl Into<String>,
) -> CommandError {
    CommandError {
        code,
        location: location.into(),
        message: message.into(),
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

/// A checked call: every parameter is known, given once and of its type.
struct Args<'a> {
    spec: &'static Spec,
    call: &'a Call,
}

impl<'a> Args<'a> {
    fn check(call: &'a Call) -> Result<Self, CommandError> {
        let Some(spec) = spec(&call.name) else {
            let mut e = error(
                "unknown_command",
                format!("`{}`", call.name),
                format!("There is no command `{}`.", call.name),
                "Use one of the listed commands.",
            );
            e.did_you_mean = did_you_mean(&call.name, COMMANDS.iter().map(|s| s.name));
            return Err(e);
        };
        let args = Args { spec, call };
        for (i, (key, value)) in call.args.iter().enumerate() {
            let Some(p) = spec.params.iter().find(|p| p.name == key) else {
                let names: Vec<&str> = spec.params.iter().map(|p| p.name).collect();
                let mut e = error(
                    "unknown_parameter",
                    args.place(key),
                    format!("`{}` takes no parameter `{key}`.", spec.name),
                    format!("It takes: {}.", names.join(", ")),
                );
                e.did_you_mean = did_you_mean(key, names);
                return Err(e);
            };
            if call.args[..i].iter().any(|(k, _)| k == key) {
                return Err(error(
                    "repeated_parameter",
                    args.place(key),
                    format!("`{key}` is given twice."),
                    "Give it once.",
                ));
            }
            if !fits(p.kind, value) {
                return Err(error(
                    "wrong_type",
                    args.place(key),
                    format!("`{key}` is {}.", p.kind.written()),
                    format!("{}: {}.", p.name, p.about),
                ));
            }
        }
        if let Some(p) = spec.params.iter().find(|p| p.required && args.value(p.name).is_none()) {
            return Err(error(
                "missing_parameter",
                args.place(p.name),
                format!("`{}` needs `{}`.", spec.name, p.name),
                format!("{}: {}; it is {}.", p.name, p.about, p.kind.written()),
            ));
        }
        Ok(args)
    }
    fn place(&self, key: &str) -> String {
        format!("{}.{key}", self.spec.name)
    }
    fn value(&self, key: &str) -> Option<&'a Value> {
        self.call.args.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn word(&self, key: &str) -> Option<&'a str> {
        match self.value(key)? {
            Value::Word(w) => Some(w),
            Value::List(_) => None,
        }
    }
    fn number(&self, key: &str) -> Option<f32> {
        self.word(key)?.parse().ok()
    }
    fn count(&self, key: &str) -> Option<u32> {
        self.word(key)?.parse().ok()
    }
    fn switch(&self, key: &str) -> Option<bool> {
        self.word(key)?.parse().ok()
    }
    fn numbers(&self, key: &str) -> Option<Vec<f32>> {
        match self.value(key)? {
            Value::Word(w) => Some(vec![w.parse().ok()?]),
            Value::List(l) => l.iter().map(|w| w.parse().ok()).collect(),
        }
    }
    /// A number from 0 to 1.
    fn share(&self, key: &str) -> Result<Option<f32>, CommandError> {
        match self.number(key) {
            Some(v) if !(0.0..=1.0).contains(&v) => Err(error(
                "out_of_range",
                self.place(key),
                format!("`{key}` is {v}; it goes from 0 to 1."),
                "Give a number from 0 to 1.",
            )),
            v => Ok(v),
        }
    }
    /// One of a list of names.
    fn pick<T>(
        &self,
        key: &str,
        find: impl Fn(&str) -> Option<T>,
        known: &[&str],
    ) -> Result<Option<T>, CommandError> {
        let Some(w) = self.word(key) else { return Ok(None) };
        if let Some(v) = find(w) {
            return Ok(Some(v));
        }
        let mut e = error(
            "unknown_name",
            self.place(key),
            format!("There is no {key} `{w}`."),
            format!("Use one of: {}.", known.join(", ")),
        );
        e.did_you_mean = did_you_mean(w, known.iter().copied());
        Err(e)
    }
}

/// Is the value written as its type asks?
fn fits(kind: Kind, value: &Value) -> bool {
    let number = |w: &String| w.parse::<f32>().is_ok_and(f32::is_finite);
    match (kind, value) {
        (Kind::Number | Kind::Colour, Value::Word(w)) => number(w),
        (Kind::Count, Value::Word(w)) => w.parse::<u32>().is_ok(),
        (Kind::Switch, Value::Word(w)) => matches!(w.as_str(), "true" | "false"),
        (Kind::Name, Value::Word(w)) => {
            w.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        }
        (Kind::Colour | Kind::Vector, Value::List(l)) => l.len() == 3 && l.iter().all(number),
        (Kind::Edges, Value::List(l)) => l.iter().all(|w| w.parse::<u32>().is_ok()),
        _ => false,
    }
}

const SMART_KINDS: [&str; 8] =
    ["edge_wear", "dirt", "dust", "slope", "thickness", "position", "flow", "grunge"];

/// What undo puts back. The big parts are shared, not copied.
#[derive(Debug, Clone, Default)]
struct State {
    uv: Option<Arc<UvMap>>,
    bakes: Option<Arc<BakeSet>>,
    stack: LayerStack,
}

/// A mesh being textured.
#[derive(Debug, Clone)]
pub struct TextureDoc {
    mesh: Arc<Mesh>,
    high: Vec<Arc<Mesh>>,
    now: State,
    /// Every command run, with the state before it.
    done: Vec<(String, State)>,
}

impl TextureDoc {
    pub fn new(mesh: Mesh) -> Self {
        Self { mesh: Arc::new(mesh), high: Vec::new(), now: State::default(), done: Vec::new() }
    }
    /// Adds a detailed mesh the bakes read from.
    pub fn with_high(mut self, mesh: Mesh) -> Self {
        self.high.push(Arc::new(mesh));
        self
    }
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }
    pub fn uv(&self) -> Option<&UvMap> {
        self.now.uv.as_deref()
    }
    pub fn bakes(&self) -> Option<&BakeSet> {
        self.now.bakes.as_deref()
    }
    pub fn stack(&self) -> &LayerStack {
        &self.now.stack
    }

    /// Puts a changed mesh in and runs every command again: UVs, bakes and
    /// smart masks follow it. On an error nothing changes.
    pub fn set_mesh(&mut self, mesh: Mesh) -> Result<(), CommandError> {
        let mut next = Self::new(mesh);
        next.high = self.high.clone();
        next.run_text(&self.to_text())?;
        *self = next;
        Ok(())
    }

    /// Runs one command. On an error nothing changes.
    pub fn run(&mut self, line: &str) -> Result<(), CommandError> {
        let call = Call::parse(line)?;
        let args = Args::check(&call)?;
        let before = self.now.clone();
        if let Err(e) = self.apply(&args) {
            self.now = before;
            return Err(e);
        }
        self.done.push((line.trim().to_string(), before));
        Ok(())
    }

    /// Runs lines in order; blank lines and `#` comments are skipped. Stops
    /// at the first error, which names its step; the steps before it stay.
    pub fn run_text(&mut self, text: &str) -> Result<(), CommandError> {
        let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        for (i, line) in lines.enumerate() {
            self.run(line).map_err(|e| e.at_step(i + 1))?;
        }
        Ok(())
    }

    /// Takes the last command back; returns it.
    pub fn undo(&mut self) -> Option<String> {
        let (line, before) = self.done.pop()?;
        self.now = before;
        Some(line)
    }

    /// The commands that made this, one a line: the saved form.
    pub fn to_text(&self) -> String {
        self.done.iter().map(|(l, _)| format!("{l}\n")).collect()
    }
    pub fn from_text(mesh: Mesh, text: &str) -> Result<Self, CommandError> {
        let mut doc = Self::new(mesh);
        doc.run_text(text)?;
        Ok(doc)
    }

    /// The finished material.
    pub fn textures(&self, resolution: u32) -> Result<TextureSet, CommandError> {
        if resolution == 0 || resolution > 16_384 {
            return Err(error(
                "out_of_range",
                "textures.resolution",
                format!("{resolution} is not a texture size."),
                "Give a size from 1 to 16384.",
            ));
        }
        if self.bakes().is_none() && self.now.stack.layers.iter().any(Layer::needs_bakes) {
            return Err(error(
                "no_bake",
                "textures",
                "A layer has a smart mask, and there are no bakes for it to read.",
                "Run `uv_unwrap` (if there are no UVs) and then `bake`.",
            ));
        }
        Ok(self.now.stack.evaluate(resolution, self.bakes()))
    }

    fn apply(&mut self, a: &Args) -> Result<(), CommandError> {
        match a.spec.name {
            "uv_unwrap" | "uv_pack" => self.make_uv(a),
            "bake" => self.make_bakes(a),
            "layer_add_fill" => {
                let layer = fill_layer(a)?;
                self.add(a, "name", layer, a.word("folder"))
            }
            "layer_add_group" => {
                let layer = Layer::group(a.word("name").unwrap_or_default(), Vec::new());
                self.add(a, "name", layer, a.word("folder"))
            }
            "material_apply" => self.apply_material(a),
            "layer_remove" => {
                let (list, i) = self.find(a, "layer")?;
                list.remove(i);
                Ok(())
            }
            "layer_move" => {
                let (list, i) = self.find(a, "layer")?;
                let to = a.count("index").unwrap_or(0) as usize;
                if to >= list.len() {
                    return Err(error(
                        "out_of_range",
                        a.place("index"),
                        format!("There are {} layers here; {to} is past the top.", list.len()),
                        format!("Give an index from 0 to {}.", list.len() - 1),
                    ));
                }
                let l = list.remove(i);
                list.insert(to, l);
                Ok(())
            }
            "layer_set" => {
                let opacity = a.share("opacity")?;
                if let Some(new) = a.word("name") {
                    self.free_name(a, "name", new)?;
                }
                let l = self.layer(a)?;
                l.opacity = opacity.unwrap_or(l.opacity);
                l.visible = a.switch("visible").unwrap_or(l.visible);
                if let Some(new) = a.word("name") {
                    l.name = new.into();
                }
                Ok(())
            }
            "channel_set" => self.set_channel(a),
            "mask_generator" => {
                let mask = smart_mask(a)?;
                self.mask(a, MaskSource::Smart(mask))
            }
            "mask_value" => {
                let v = a.share("value")?.unwrap_or(1.0);
                self.mask(a, MaskSource::Value(v))
            }
            "mask_invert" => {
                let l = self.layer(a)?;
                l.mask.invert = !l.mask.invert;
                Ok(())
            }
            "mask_clear" => {
                self.layer(a)?.mask = Mask::full();
                Ok(())
            }
            other => unreachable!("{other} is in COMMANDS but not here"),
        }
    }

    fn make_uv(&mut self, a: &Args) -> Result<(), CommandError> {
        let name = a.spec.name;
        let d = UnwrapOptions::default();
        let mut seams: Vec<EdgeId> = match a.value("seams") {
            Some(Value::List(l)) => l.iter().filter_map(|w| w.parse().ok()).map(EdgeId).collect(),
            _ => Vec::new(),
        };
        if let Some(deg) = a.number("hard_angle") {
            seams.extend(hard_edges(&self.mesh, deg));
        }
        let o = UnwrapOptions {
            angle_limit: a.number("angle_limit").unwrap_or(d.angle_limit),
            seams,
            resolution: a.count("resolution").unwrap_or(d.resolution),
            padding: a.count("padding").unwrap_or(d.padding),
            texel_density: a.number("texel_density"),
        };
        let made = if name == "uv_unwrap" {
            unwrap(&self.mesh, &o)
        } else {
            repack(&self.mesh, self.now.uv.as_ref().ok_or_else(|| no_uv(name))?, &o)
        };
        let made = made.map_err(|e| {
            error("uv_failed", name, e.to_string(), "Change the parameter it names.")
        })?;
        self.now.uv = Some(Arc::new(made));
        self.now.bakes = None;
        Ok(())
    }

    fn make_bakes(&mut self, a: &Args) -> Result<(), CommandError> {
        let d = BakeOptions::default();
        let count = |key: &str, or: u32| a.count(key).unwrap_or(or);
        let number = |key: &str, or: f32| a.number(key).unwrap_or(or);
        let angle = number("smooth_angle", d.smooth_angle_low);
        let o = BakeOptions {
            resolution: count("resolution", d.resolution),
            antialias: count("antialias", d.antialias),
            max_distance: number("max_distance", d.max_distance),
            smooth_angle_low: angle,
            smooth_angle_high: angle,
            ao_samples: count("ao_samples", d.ao_samples),
            ao_distance: number("ao_distance", d.ao_distance),
            thickness_samples: count("thickness_samples", d.thickness_samples),
            max_thickness: number("max_thickness", d.max_thickness),
            curvature_samples: count("curvature_samples", d.curvature_samples),
            curvature_radius: a.number("curvature_radius"),
            curvature_scale: number("curvature_scale", d.curvature_scale),
            padding: count("padding", d.padding),
            seed: a.count("seed").map_or(d.seed, u64::from),
            threads: d.threads,
        };
        let uv = self.now.uv.as_ref().ok_or_else(|| no_uv("bake"))?;
        // One low mesh: every detailed mesh belongs to it.
        let low = [LowPart { name: "mesh", mesh: &self.mesh, uv }];
        let high: Vec<HighPart> =
            self.high.iter().map(|mesh| HighPart { name: "mesh", mesh, ids: None }).collect();
        let made = bake_parts(&low, &high, &o).map_err(|e| {
            error("bake_failed", "bake", e.to_string(), "Change the parameter it names.")
        })?;
        self.now.bakes = Some(Arc::new(made));
        Ok(())
    }

    fn apply_material(&mut self, a: &Args) -> Result<(), CommandError> {
        let set = starter_set();
        let names: Vec<&str> = set.iter().map(|m| m.name).collect();
        let found = a.pick("name", |w| set.iter().find(|m| m.name == w), &names)?;
        let Some(m) = found else { return Ok(()) };
        let folder = a.word("as").unwrap_or(m.name);
        // Layer names stay unique: `<folder>_<layer>`.
        let layers = m
            .layers
            .iter()
            .map(|l| Layer { name: format!("{folder}_{}", l.name), ..l.clone() })
            .collect();
        let key = if a.word("as").is_some() { "as" } else { "name" };
        self.add(a, key, Layer::group(folder, layers), None)
    }

    fn set_channel(&mut self, a: &Args) -> Result<(), CommandError> {
        let names = Channel::ALL.map(Channel::name);
        let Some(c) = a.pick("channel", Channel::from_name, &names)? else { return Ok(()) };
        let modes = BlendMode::ALL.map(BlendMode::name);
        let mode = a.pick("blend", BlendMode::from_name, &modes)?;
        if mode == Some(BlendMode::NormalDetail) && c != Channel::Normal {
            return Err(error(
                "wrong_channel",
                a.place("blend"),
                "`normal_detail` adds normals; it works in the normal channel only.",
                "Use it with channel=normal, or pick another blend.",
            ));
        }
        let opacity = a.share("opacity")?;
        let l = self.layer(a)?;
        if matches!(l.source, LayerSource::Group(_))
            && mode.is_some_and(|m| !matches!(m, BlendMode::Normal | BlendMode::Disabled))
        {
            return Err(error(
                "wrong_layer",
                a.place("blend"),
                format!("`{}` is a folder; folders only take normal or disabled.", l.name),
                "Set the blend on the layers inside it.",
            ));
        }
        if let Some(m) = mode {
            *l = l.clone().with_blend(c, m);
        }
        if let Some(o) = opacity {
            *l = l.clone().with_channel_opacity(c, o);
        }
        Ok(())
    }

    fn mask(&mut self, a: &Args, part: MaskSource) -> Result<(), CommandError> {
        let names = MaskOp::ALL.map(|o| o.1);
        let find = |w: &str| MaskOp::ALL.into_iter().find(|o| o.1 == w).map(|o| o.0);
        let op = a.pick("op", find, &names)?;
        let mask = &mut self.layer(a)?.mask;
        let first = mask.parts.is_empty();
        let op = op.unwrap_or(if first { MaskOp::Replace } else { MaskOp::Multiply });
        mask.parts.push((part, op));
        Ok(())
    }

    fn names(&self) -> Vec<String> {
        fn walk(layers: &[Layer], out: &mut Vec<String>) {
            for l in layers {
                out.push(l.name.clone());
                if let LayerSource::Group(inner) = &l.source {
                    walk(inner, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.now.stack.layers, &mut out);
        out
    }

    fn free_name(&self, a: &Args, key: &str, name: &str) -> Result<(), CommandError> {
        if self.names().iter().any(|n| n == name) {
            return Err(error(
                "name_taken",
                a.place(key),
                format!("There is already a layer `{name}`."),
                "Give a name no other layer has.",
            ));
        }
        Ok(())
    }

    fn add(
        &mut self,
        a: &Args,
        key: &str,
        layer: Layer,
        folder: Option<&str>,
    ) -> Result<(), CommandError> {
        self.free_name(a, key, &layer.name)?;
        if let LayerSource::Group(inner) = &layer.source {
            for l in inner {
                self.free_name(a, key, &l.name)?;
            }
        }
        if folder.is_none() {
            self.now.stack.push(layer);
            return Ok(());
        }
        let (list, i) = self.find(a, "folder")?;
        match &mut list[i].source {
            LayerSource::Group(inner) => {
                inner.push(layer);
                Ok(())
            }
            _ => Err(error(
                "not_a_folder",
                a.place("folder"),
                format!("`{}` is a layer, not a folder.", list[i].name),
                "Make a folder with `layer_add_group`.",
            )),
        }
    }

    /// The list a layer is in, and its place there.
    fn find(&mut self, a: &Args, key: &str) -> Result<(&mut Vec<Layer>, usize), CommandError> {
        fn walk<'l>(layers: &'l mut Vec<Layer>, name: &str) -> Option<(&'l mut Vec<Layer>, usize)> {
            if let Some(i) = layers.iter().position(|l| l.name == name) {
                return Some((layers, i));
            }
            layers.iter_mut().find_map(|l| match &mut l.source {
                LayerSource::Group(inner) => walk(inner, name),
                _ => None,
            })
        }
        let name = a.word(key).unwrap_or_default();
        let names = self.names();
        walk(&mut self.now.stack.layers, name).ok_or_else(|| {
            let fix = if names.is_empty() {
                "Add one first with `layer_add_fill`.".to_string()
            } else {
                format!("The layers are: {}.", names.join(", "))
            };
            let message = format!("There is no layer `{name}`.");
            let mut e = error("unknown_layer", a.place(key), message, fix);
            e.did_you_mean = did_you_mean(name, names.iter().map(String::as_str));
            e
        })
    }

    fn layer(&mut self, a: &Args) -> Result<&mut Layer, CommandError> {
        let (list, i) = self.find(a, "layer")?;
        Ok(&mut list[i])
    }
}

fn no_uv(command: &str) -> CommandError {
    error("no_uv", command, "The mesh has no UVs yet.", "Run `uv_unwrap` first.")
}

fn fill_layer(a: &Args) -> Result<Layer, CommandError> {
    let mut values = Vec::new();
    for c in Channel::ALL {
        // `opacity` is a layer's own setting; the material's is `alpha`.
        let key = if c == Channel::Opacity { "alpha" } else { c.name() };
        let Some(v) = a.numbers(key) else { continue };
        if v.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(error(
                "out_of_range",
                a.place(key),
                format!("`{key}` is {v:?}; each value goes from 0 to 1."),
                "Give numbers from 0 to 1.",
            ));
        }
        values.push((c, v));
    }
    if values.is_empty() {
        return Err(error(
            "missing_parameter",
            a.spec.name,
            "A fill needs a value for at least one channel.",
            "Give one, such as base_color=[0.5, 0.2, 0.1].",
        ));
    }
    let mut layer = Layer::fill(a.word("name").unwrap_or_default(), &[]);
    layer.source = LayerSource::Fill(values);
    Ok(layer)
}

fn smart_mask(a: &Args) -> Result<SmartMask, CommandError> {
    let find = |w: &str| SMART_KINDS.into_iter().find(|k| *k == w);
    let kind = a.pick("kind", find, &SMART_KINDS)?.unwrap_or_default();
    let n = |key: &str, or: f32| a.number(key).unwrap_or(or);
    let amount = a.share("amount")?.unwrap_or(0.4);
    let up = match a.numbers("up").as_deref() {
        Some([x, y, z]) => [*x, *y, *z],
        _ => UP,
    };
    let kind = match kind {
        "edge_wear" => SmartKind::EdgeWear { amount, sharpness: n("sharpness", 1.0) },
        "dirt" => SmartKind::Dirt { amount },
        "dust" => SmartKind::Dust { amount, up },
        "slope" => SmartKind::Slope { min_deg: n("min_deg", 0.0), max_deg: n("max_deg", 45.0), up },
        "thickness" => {
            SmartKind::Thickness { level: n("level", 0.3), thin: a.switch("thin").unwrap_or(true) }
        }
        "flow" => {
            SmartKind::Flow { amount, scale: n("scale", 6.), seed: a.count("seed").unwrap_or(1) }
        }
        "position" => SmartKind::Position { from: n("from", 0.0), to: n("to", 1.0) },
        _ => {
            SmartKind::Grunge { amount, scale: n("scale", 6.0), seed: a.count("seed").unwrap_or(1) }
        }
    };
    let strength = n("noise_strength", 0.0);
    let noise = (strength != 0.0).then(|| Noise {
        scale: n("noise_scale", 16.0),
        strength,
        seed: a.count("noise_seed").unwrap_or(1),
    });
    Ok(SmartMask { kind, softness: n("softness", 0.1), noise })
}
