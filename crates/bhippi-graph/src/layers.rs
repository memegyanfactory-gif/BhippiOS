//! The interface between the Paint-mode layer stack (task G3.10, built in
//! another part of the suite) and the node graph (§10.1a N4: "layers =
//! nodes"). A stack is a list of [`LayerSpec`]s, bottom first; it maps to a
//! chain of `layer` nodes and back, so both views edit the same file.
//!
//! Each layer becomes one `layer` node with id `layer_<name>`; its fill is
//! the material linked into `fill`, its mask the texture linked into `mask`
//! (a hand-painted mask is an `image` node). The chain starts at
//! `base_node.material` and the top layer feeds `output.material`.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::commands::GraphCommand;
use crate::graph::{Graph, GraphError, split_end};

/// Where new layer nodes go in the editor.
const LAYER_X: f32 = 1200.0;
const LAYER_Y: f32 = 600.0;
const LAYER_STEP: f32 = 220.0;

/// One layer of a stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerSpec {
    /// Unique within the stack; the node id is `layer_<name>`.
    pub name: String,
    /// `node.socket` of the material this layer paints (its fill).
    pub fill: String,
    /// `node.socket` of its mask texture, if any.
    #[serde(default)]
    pub mask: Option<String>,
    pub opacity: f32,
    /// One of [`crate::nodes::material::LAYER_MODES`].
    pub mode: String,
    /// Sharpness of the `height` mode's edge.
    #[serde(default = "default_contrast")]
    pub contrast: f32,
    /// `all` or a comma list of channels.
    pub channels: String,
}

fn default_contrast() -> f32 {
    8.0
}

/// The node id a layer gets.
pub fn layer_node_id(name: &str) -> String {
    format!("layer_{name}")
}

/// Commands that build the stack as a node chain on top of `base`
/// (`node.socket` of a material) and send the top to `output.material`,
/// in a graph that has no layers yet. See [`restack`] for later edits.
pub fn stack_commands(base: &str, layers: &[LayerSpec], output: &str) -> Vec<GraphCommand> {
    restack(&Graph::new(), Some(base), layers, output)
}

/// Commands that turn the stack under `output` into `layers` (bottom
/// first): layers that stay keep their node (its place, its exposed
/// values), new ones are added, missing ones are removed, and the chain is
/// linked in the new order. Run them with [`crate::apply_all`]. A layer's
/// `name` must be usable in a node id (no dots or spaces).
pub fn restack(
    g: &Graph,
    base: Option<&str>,
    layers: &[LayerSpec],
    output: &str,
) -> Vec<GraphCommand> {
    // A layer node made by hand may not have the `layer_` prefix.
    let id_of = |name: &str| match g.node(name) {
        Some(n) if n.kind == "layer" => name.to_string(),
        _ => layer_node_id(name),
    };
    let wanted: Vec<String> = layers.iter().map(|l| id_of(&l.name)).collect();
    let mut cmds = Vec::new();
    // Take the old chain apart first, so that no order makes a loop midway.
    let mut cur = g.link_into(output, "material").map(|l| l.from.clone());
    if cur.is_some() {
        cmds.push(GraphCommand::Disconnect { to: format!("{output}.material") });
    }
    while let Some((id, _)) = cur.as_deref().and_then(split_end) {
        if g.node(id).is_none_or(|n| n.kind != "layer") {
            break;
        }
        let below = g.link_into(id, "base").map(|l| l.from.clone());
        if below.is_some() {
            cmds.push(GraphCommand::Disconnect { to: format!("{id}.base") });
        }
        if !wanted.iter().any(|w| w == id) {
            cmds.push(GraphCommand::RemoveNode { node: id.into() });
        }
        cur = below;
    }
    let mut below = base.map(str::to_string);
    for (k, (l, id)) in layers.iter().zip(&wanted).enumerate() {
        if g.node(id).is_none() {
            cmds.push(GraphCommand::AddNode {
                kind: "layer".into(),
                id: Some(id.clone()),
                pos: Some([LAYER_X + LAYER_STEP * k as f32, LAYER_Y]),
            });
        }
        if let Some(from) = below {
            cmds.push(GraphCommand::Connect { from, to: format!("{id}.base") });
        }
        let fill = Some(&l.fill).filter(|f| !f.is_empty());
        for (from, input) in [(fill, "fill"), (l.mask.as_ref(), "mask")] {
            let to = format!("{id}.{input}");
            match from {
                Some(from) => cmds.push(GraphCommand::Connect { from: from.clone(), to }),
                None if g.link_into(id, input).is_some() => {
                    cmds.push(GraphCommand::Disconnect { to })
                }
                None => {}
            }
        }
        for (input, value) in [
            ("opacity", json!(l.opacity)),
            ("mode", json!(l.mode)),
            ("contrast", json!(l.contrast)),
            ("channels", json!(l.channels)),
        ] {
            cmds.push(GraphCommand::SetParam { node: id.clone(), input: input.into(), value });
        }
        below = Some(format!("{id}.material"));
    }
    if let Some(from) = below {
        cmds.push(GraphCommand::Connect { from, to: format!("{output}.material") });
    }
    cmds
}

/// Reads the stack back from the graph: walks down from `output.material`
/// through `layer` nodes. Returns the base (`node.socket`) and the layers,
/// bottom first.
pub fn read_stack(g: &Graph, output: &str) -> Result<(Option<String>, Vec<LayerSpec>), GraphError> {
    let mut layers = Vec::new();
    let mut cur = g.link_into(output, "material").map(|l| l.from.clone());
    while let Some(end) = cur.clone() {
        let (id, _) = split_end(&end)
            .ok_or_else(|| GraphError::new("bad_link_end", &end, "not node.socket"))?;
        let node = g.find_node(id, "layer stack")?;
        if node.kind != "layer" {
            break;
        }
        let name = id.strip_prefix("layer_").unwrap_or(id).to_string();
        let text = |input: &str| match g.param_value(node, input) {
            Some(crate::value::Value::Text(s)) => s,
            _ => String::new(),
        };
        let number = |input: &str| match g.param_value(node, input) {
            Some(crate::value::Value::Float(f)) => f,
            _ => 1.0,
        };
        layers.push(LayerSpec {
            name,
            fill: g.link_into(id, "fill").map(|l| l.from.clone()).unwrap_or_default(),
            mask: g.link_into(id, "mask").map(|l| l.from.clone()),
            opacity: number("opacity"),
            mode: text("mode"),
            contrast: number("contrast"),
            channels: text("channels"),
        });
        cur = g.link_into(id, "base").map(|l| l.from.clone());
    }
    layers.reverse();
    Ok((cur, layers))
}
