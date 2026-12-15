//! Material nodes (engine plan §10.1a N2 and N4, task G3.33): `material`
//! gathers PBR channels; `layer` puts one material over another through a
//! mask, so a Paint-mode layer stack is a chain of `layer` nodes.
//!
//! The layer stack itself (G3.10) is built elsewhere; [`crate::layers`] is
//! the interface between it and these nodes.

use std::sync::Arc;

use crate::nodes::texture::{BLEND_MODES, blend_value, normal_from_height};
use crate::registry::{Inputs, NodeSpec, choice, data, float, text};
use crate::value::{CHANNELS, Material, SocketType, Texture, Value};

const T: SocketType = SocketType::Texture;
const M: SocketType = SocketType::Material;

/// Layer modes: the texture blend modes plus `height` (the higher surface
/// shows through, softened by `contrast`: stones poking out of sand).
pub const LAYER_MODES: &[&str] =
    &["mix", "multiply", "add", "subtract", "screen", "overlay", "max", "min", "height"];

fn flat(v: f32) -> Arc<Texture> {
    Arc::new(Texture::flat([v, v, v, 1.0]))
}

pub(crate) fn register(v: &mut Vec<NodeSpec>) {
    v.push(NodeSpec {
        kind: "material",
        category: "material",
        doc: "A PBR material from channels. Unlinked channels are flat: grey 0.8 colour, roughness 0.5, metallic 0, height 0.5. The normal comes from the height when not linked.",
        inputs: vec![
            data("base_color", T, "Colour"),
            data("roughness", T, "Roughness"),
            data("metallic", T, "Metalness"),
            data("height", T, "Height"),
            data("normal", T, "Normal map"),
            float("normal_strength", 1.0, 0.0, 1000.0, "Steepness of the normal made from height"),
        ],
        outputs: vec![data("material", M, "The material")],
        eval: |i| {
            let height = i.texture("height").unwrap_or_else(|| flat(0.5));
            let normal = match i.texture("normal") {
                Some(n) => n,
                None if height.pixels.len() > 1 => {
                    Arc::new(normal_from_height(&height, i.f("normal_strength")))
                }
                None => Arc::new(Texture::flat([0.5, 0.5, 1.0, 1.0])),
            };
            Ok(vec![Value::Material(Arc::new(Material {
                base_color: i
                    .texture("base_color")
                    .unwrap_or_else(|| Arc::new(Texture::flat([0.8, 0.8, 0.8, 1.0]))),
                roughness: i.texture("roughness").unwrap_or_else(|| flat(0.5)),
                metallic: i.texture("metallic").unwrap_or_else(|| flat(0.0)),
                height,
                normal,
            }))])
        },
    });
    v.push(NodeSpec {
        kind: "layer",
        category: "material",
        doc: "One layer of a layer stack: `fill` over `base` through `mask` × `opacity`, per channel with `mode`. `channels` is `all` or a comma list (base_color, roughness, metallic, height, normal). Chain layers to make a stack.",
        inputs: vec![
            data("base", M, "What is below"),
            data("fill", M, "This layer's material"),
            data("mask", T, "Where it shows (white: everywhere)"),
            float("opacity", 1.0, 0.0, 1.0, "How much it shows"),
            choice("mode", LAYER_MODES, "How it combines"),
            text("channels", "all", "Which channels it changes"),
            float("contrast", 8.0, 0.0, 1000.0, "Sharpness of the height mode's edge"),
        ],
        outputs: vec![data("material", M, "The material with this layer on top")],
        eval: |i| Ok(vec![Value::Material(Arc::new(layer(i)?))]),
    });
}

fn layer(i: &Inputs) -> Result<Material, String> {
    let default = || {
        Arc::new(Material {
            base_color: Arc::new(Texture::flat([0.8, 0.8, 0.8, 1.0])),
            roughness: flat(0.5),
            metallic: flat(0.0),
            height: flat(0.5),
            normal: Arc::new(Texture::flat([0.5, 0.5, 1.0, 1.0])),
        })
    };
    let base = i.material("base").unwrap_or_else(default);
    let Some(fill) = i.material("fill") else {
        return Ok((*base).clone());
    };
    let mask = i.texture("mask").unwrap_or_else(|| flat(1.0));
    let opacity = i.f("opacity");
    let mode = i.text("mode");
    let contrast = i.f("contrast");
    let chosen = i.text("channels");
    let wanted: Vec<&str> = if chosen.trim() == "all" || chosen.trim().is_empty() {
        CHANNELS.to_vec()
    } else {
        let list: Vec<&str> = chosen.split(',').map(str::trim).collect();
        if let Some(bad) = list.iter().find(|c| !CHANNELS.contains(c)) {
            return Err(format!("`{bad}` is not a channel; use {} or all", CHANNELS.join(", ")));
        }
        list
    };
    // The size of the result: the largest texture involved.
    let mut w = mask.width;
    let mut h = mask.height;
    for m in [&base, &fill] {
        for c in CHANNELS {
            let t = m.channel(c).unwrap();
            w = w.max(t.width);
            h = h.max(t.height);
        }
    }
    let weight = |u: f32, v: f32| -> f32 {
        let t = (mask.value(u, v) * opacity).clamp(0.0, 1.0);
        if mode == "height" {
            let d = fill.height.value(u, v) - base.height.value(u, v);
            ((d + (2.0 * t - 1.0)) * contrast + 0.5).clamp(0.0, 1.0) * t.min(1.0).ceil()
        } else {
            t
        }
    };
    let mut outm = (*base).clone();
    for c in &wanted {
        let (b, f) = (base.channel(c).unwrap().clone(), fill.channel(c).unwrap().clone());
        let tex = Texture::from_fn(w, h, |u, v| {
            let (x, y, k) = (b.sample(u, v), f.sample(u, v), weight(u, v));
            let m = if mode == "height" { "mix" } else { mode };
            [0, 1, 2, 3].map(|ch| x[ch] + (blend_value(m, x[ch], y[ch]) - x[ch]) * k)
        });
        *outm.channel_mut(c).unwrap() = Arc::new(tex);
    }
    Ok(outm)
}

/// Keeps the blend list visible to docs (the texture modes are a subset).
pub fn layer_modes_cover_blend_modes() -> bool {
    BLEND_MODES.iter().all(|m| LAYER_MODES.contains(m))
}
