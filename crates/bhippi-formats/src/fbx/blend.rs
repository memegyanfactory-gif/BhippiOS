//! FBX blend shapes, by the rules ufbx reads them with:
//!
//! - FBX 7: a `Deformer` "BlendShape" on the geometry holds `Deformer`
//!   "BlendShapeChannel"s, each with one or more `Geometry` "Shape"s
//!   (in-between shapes reached fully at `FullWeights` percent; a single
//!   shape at 100). The channel's weight is its `DeformPercent`.
//! - Files the Blender exporter writes use `FullWeights` as one weight per
//!   offset (a vertex group), not as in-between targets.
//! - FBX 7.1 and older (and FBX 6 meshes inside `Model`) may keep `Shape`
//!   nodes inside the geometry itself; each is a channel whose weight is the
//!   geometry's property of the same name.

use std::collections::HashMap;

use super::node::{Node, Value};
use super::scene::{Scene, props};

/// One shape's offsets per control point: (position, normal when the file has one).
pub(super) type Offsets = HashMap<usize, ([f64; 3], Option<[f64; 3]>)>;

/// A blend-shape channel of one geometry, as read.
pub(super) struct BlendChannel {
    /// Stable key (the channel object's, or geometry + shape name), so
    /// every instance and animation finds the same channel.
    pub key: String,
    pub name: String,
    /// The weight at rest (`DeformPercent` / 100).
    pub weight: f64,
    /// (full weight, offsets), sorted by full weight (stable).
    pub shapes: Vec<(f64, Offsets)>,
}

/// The key of a shape kept inside a geometry.
pub(super) fn inline_key(geometry: &str, name: &str) -> String {
    format!("{geometry}\u{0}shape\u{0}{name}")
}

/// The FBX version the file declares.
pub(super) fn version(root: &Node) -> i64 {
    root.child("FBXHeaderExtension")
        .and_then(|h| h.child_value("FBXVersion"))
        .and_then(Value::as_i64)
        .unwrap_or(7400)
}

/// Whether the Blender exporter wrote the file (its `Creator` reads
/// "Blender … - … - x.y.z" or "Blender … - x.y").
fn by_blender(root: &Node) -> bool {
    let creator = root
        .child("Creator")
        .and_then(|c| c.values.first())
        .and_then(Value::as_str)
        .or_else(|| root.child("FBXHeaderExtension").and_then(|h| h.child_str("Creator")))
        .unwrap_or("");
    let lower = creator.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("blender") else { return false };
    // Up to two '-' separators, then a version number.
    let mut parts = rest.split('-').skip(1);
    parts.any(|p| p.trim_start().starts_with(|c: char| c.is_ascii_digit()))
}

/// A `Shape` node's offsets; `weights` (one per offset, 0–1) scale them.
fn offsets(node: &Node, weights: Option<&[f64]>) -> Offsets {
    let indexes = node.child_ints("Indexes");
    let vertices = node.child_floats("Vertices");
    let normals = node.child_floats("Normals");
    let mut out: Offsets = HashMap::new();
    if vertices.len() != indexes.len() * 3 {
        return out;
    }
    let with_normals = normals.len() == vertices.len();
    for (i, &v) in indexes.iter().enumerate() {
        let Ok(v) = usize::try_from(v) else { continue };
        let k = weights.and_then(|w| w.get(i)).copied().unwrap_or(1.0);
        let p = [vertices[i * 3] * k, vertices[i * 3 + 1] * k, vertices[i * 3 + 2] * k];
        let n = with_normals.then(|| [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]]);
        // A vertex listed twice gets both offsets (as ufbx adds them).
        let e = out.entry(v).or_insert(([0.0; 3], None));
        for c in 0..3 {
            e.0[c] += p[c];
        }
        if let Some(n) = n {
            let en = e.1.get_or_insert([0.0; 3]);
            for c in 0..3 {
                en[c] += n[c] * k;
            }
        }
    }
    out
}

impl Scene<'_> {
    /// The blend-shape channels deforming a geometry, in file order.
    pub(super) fn blend_channels(&self, geometry: &str) -> Vec<BlendChannel> {
        let mut out = Vec::new();
        let blender = by_blender(self.root);
        for (deformer, _, _) in self.children_of(geometry) {
            if !self
                .objects
                .get(deformer)
                .is_some_and(|o| o.class == "Deformer" && o.subtype == "BlendShape")
            {
                continue;
            }
            for (channel, _, _) in self.children_of(deformer) {
                let Some(o) = self.objects.get(channel) else { continue };
                if !(o.class == "Deformer" && o.subtype == "BlendShapeChannel") {
                    continue;
                }
                // Blender writes `DeformPercent` as a plain field; it counts
                // when the channel has no properties of its own.
                let field = o.node.child("DeformPercent");
                let percent = match field {
                    Some(f) if props(o.node).is_empty() => {
                        f.values.first().and_then(Value::as_f64).unwrap_or(100.0)
                    }
                    _ => self
                        .object_props(channel)
                        .get("DeformPercent")
                        .and_then(|v| v.first())
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0),
                };
                let full = o.node.child_floats("FullWeights");
                let shape_nodes: Vec<&Node> = self
                    .children_of(channel)
                    .filter_map(|(c, _, _)| {
                        self.objects
                            .get(c)
                            .filter(|s| s.class == "Geometry" && s.subtype == "Shape")
                            .map(|s| s.node)
                    })
                    .collect();
                let mut shapes: Vec<(f64, Offsets)> = shape_nodes
                    .iter()
                    .enumerate()
                    .map(|(i, node)| {
                        let count = node.child_ints("Indexes").len();
                        if blender {
                            // Per-offset weights when they line up; else a plain shape.
                            let per = (i < full.len() && full.len() == count)
                                .then(|| full.iter().map(|w| w / 100.0).collect::<Vec<_>>());
                            (1.0, offsets(node, per.as_deref()))
                        } else {
                            (full.get(i).map_or(1.0, |w| w / 100.0), offsets(node, None))
                        }
                    })
                    .collect();
                shapes.sort_by(|a, b| a.0.total_cmp(&b.0));
                out.push(BlendChannel {
                    key: channel.clone(),
                    name: o.name.clone(),
                    weight: percent / 100.0,
                    shapes,
                });
            }
        }
        // Shapes kept inside the geometry (FBX 7.1 and older, FBX 6).
        let o = &self.objects[geometry];
        if version(self.root) <= 7100 || o.class == "Model" {
            let own = props(o.node);
            for node in o.node.children_named("Shape") {
                let Some(name) = node.values.first().and_then(Value::as_str) else { continue };
                let name = super::scene::clean_name(name);
                let percent =
                    own.get(&name).and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(0.0);
                out.push(BlendChannel {
                    key: inline_key(geometry, &name),
                    name: name.clone(),
                    weight: percent / 100.0,
                    shapes: vec![(1.0, offsets(node, None))],
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_files_are_recognised_by_their_creator() {
        let header = |creator: &str| Node {
            name: String::new(),
            values: Vec::new(),
            children: vec![Node {
                name: "Creator".into(),
                values: vec![Value::String(creator.into())],
                children: Vec::new(),
            }],
        };
        assert!(by_blender(&header("Blender (stable FBX IO) - 2.93.0 - 4.22.0")));
        assert!(by_blender(&header("blender-2.79 (sub 0)")));
        assert!(!by_blender(&header("FBX SDK/FBX Plugins version 2020.2")));
        assert!(!by_blender(&header("Blender")));
    }
}
