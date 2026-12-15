//! The `graph_*` commands (engine plan §10.1a N6): the only way the node
//! editor and agents change a graph. Each is JSON with an `op` field:
//!
//! ```json
//! { "op": "graph_add_node", "kind": "noise", "id": "bumps", "pos": [200, 40] }
//! { "op": "graph_connect", "from": "bumps.texture", "to": "disp.height" }
//! { "op": "graph_set_param", "node": "disp", "input": "strength", "value": 0.3 }
//! ```
//!
//! A command is checked on a copy first: if the graph would be wrong
//! afterwards (type mismatch, cycle, unknown name) it is refused with the
//! §6.2 error and the graph is unchanged. [`GraphCommand::dry_run`] says
//! what would change without changing anything.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::graph::{Exposed, Graph, GraphError, Link, Node, check_param, split_end};

/// One edit of a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum GraphCommand {
    /// Adds a node; `id` is made from the kind when not given. Without a
    /// `pos` it sits at the origin until [`crate::layout::place_new`].
    #[serde(rename = "graph_add_node")]
    AddNode {
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pos: Option<[f32; 2]>,
    },
    /// Removes a node and every link touching it.
    #[serde(rename = "graph_remove_node")]
    RemoveNode { node: String },
    #[serde(rename = "graph_move_node")]
    MoveNode { node: String, pos: [f32; 2] },
    /// Links an output to an input, replacing the input's old link.
    #[serde(rename = "graph_connect")]
    Connect { from: String, to: String },
    /// Removes the link into an input.
    #[serde(rename = "graph_disconnect")]
    Disconnect { to: String },
    /// Types a value into an input (`null` goes back to the default).
    #[serde(rename = "graph_set_param")]
    SetParam { node: String, input: String, value: Json },
    /// Shows an input on the graph's outside under `name`.
    #[serde(rename = "graph_expose_param")]
    ExposeParam { node: String, input: String, name: String },
    #[serde(rename = "graph_set_output")]
    SetOutput { node: String },
    /// Sets the graph's seed.
    #[serde(rename = "graph_set_seed")]
    SetSeed { seed: u64 },
}

/// All command names, for docs and did-you-mean.
pub const COMMAND_NAMES: &[&str] = &[
    "graph_add_node",
    "graph_remove_node",
    "graph_move_node",
    "graph_connect",
    "graph_disconnect",
    "graph_set_param",
    "graph_expose_param",
    "graph_set_output",
    "graph_set_seed",
];

/// What a command changed (or would change).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphChange {
    pub added_nodes: Vec<String>,
    pub removed_nodes: Vec<String>,
    pub added_links: Vec<Link>,
    pub removed_links: Vec<Link>,
    /// `node.input` values that changed.
    pub changed_params: Vec<String>,
}

impl GraphCommand {
    /// Reads a command from JSON, naming a misspelt `op`.
    pub fn from_json(text: &str) -> Result<Self, GraphError> {
        let json: Json = serde_json::from_str(text)
            .map_err(|e| GraphError::new("bad_command_json", "command", e.to_string()))?;
        let op = json.get("op").and_then(Json::as_str).unwrap_or("").to_string();
        let op = op.as_str();
        if !COMMAND_NAMES.contains(&op) {
            return Err(GraphError::new(
                "unknown_command",
                "op",
                format!("there is no command `{op}`"),
            )
            .suggest(bhippi_geom::command::did_you_mean(op, COMMAND_NAMES.iter().copied()))
            .fix(format!("Use one of: {}.", COMMAND_NAMES.join(", "))));
        }
        serde_json::from_value(json)
            .map_err(|e| GraphError::new("bad_command_json", op.to_string(), e.to_string()))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("commands always serialize")
    }

    /// What the command would change; the graph is not touched.
    pub fn dry_run(&self, g: &Graph) -> Result<GraphChange, GraphError> {
        let mut copy = g.clone();
        self.apply(&mut copy)
    }

    /// Applies the command, or refuses it and leaves the graph unchanged.
    pub fn apply(&self, g: &mut Graph) -> Result<GraphChange, GraphError> {
        let mut next = g.clone();
        let mut ch = GraphChange::default();
        match self {
            GraphCommand::AddNode { kind, id, pos } => {
                Graph::find_spec(kind, "graph_add_node kind")?;
                let id = match id {
                    Some(id) => {
                        if next.node(id).is_some() {
                            return Err(GraphError::new(
                                "duplicate_node",
                                format!("node `{id}`"),
                                "a node already has this id",
                            )
                            .fix(format!("Pick another id, such as `{}`.", next.fresh_id(id))));
                        }
                        id.clone()
                    }
                    None => next.fresh_id(kind),
                };
                next.nodes.push(Node {
                    id: id.clone(),
                    kind: kind.clone(),
                    params: Default::default(),
                    pos: pos.unwrap_or_default(),
                });
                if kind == "output" && next.output.is_empty() {
                    next.output = id.clone();
                }
                ch.added_nodes.push(id);
            }
            GraphCommand::RemoveNode { node } => {
                next.find_node(node, "graph_remove_node")?;
                next.nodes.retain(|n| &n.id != node);
                let (gone, kept): (Vec<Link>, Vec<Link>) = next.links.drain(..).partition(|l| {
                    split_end(&l.from).map(|e| e.0) == Some(node)
                        || split_end(&l.to).map(|e| e.0) == Some(node)
                });
                next.links = kept;
                next.exposed.retain(|e| &e.node != node);
                if &next.output == node {
                    next.output.clear();
                }
                ch.removed_nodes.push(node.clone());
                ch.removed_links = gone;
            }
            GraphCommand::MoveNode { node, pos } => {
                next.find_node(node, "graph_move_node")?;
                next.node_mut(node).unwrap().pos = *pos;
            }
            GraphCommand::Connect { from, to } => {
                let at = format!("graph_connect {from} -> {to}");
                next.socket_type(from, true, &at)?;
                next.socket_type(to, false, &at)?;
                let link = Link { from: from.clone(), to: to.clone() };
                // In the old link's place: linking what is linked is no change.
                match next.links.iter().position(|l| &l.to == to) {
                    Some(i) if next.links[i] == link => {}
                    Some(i) => {
                        ch.removed_links.push(std::mem::replace(&mut next.links[i], link.clone()));
                        ch.added_links.push(link);
                    }
                    None => {
                        next.links.push(link.clone());
                        ch.added_links.push(link);
                    }
                }
            }
            GraphCommand::Disconnect { to } => {
                let at = format!("graph_disconnect {to}");
                next.socket_type(to, false, &at)?;
                let i = next.links.iter().position(|l| &l.to == to).ok_or_else(|| {
                    GraphError::new("not_linked", at, format!("`{to}` has no link"))
                        .fix("Nothing to disconnect.")
                })?;
                ch.removed_links.push(next.links.remove(i));
            }
            GraphCommand::SetParam { node, input, value } => {
                let n = next.find_node(node, "graph_set_param")?;
                let spec = Graph::find_spec(&n.kind, "graph_set_param")?;
                let n = next.node_mut(node).unwrap();
                if value.is_null() {
                    if spec.input(input).is_none() {
                        check_param(spec, node, input, value)?;
                    }
                    n.params.remove(input);
                } else {
                    check_param(spec, node, input, value)?;
                    n.params.insert(input.clone(), value.clone());
                }
                ch.changed_params.push(format!("{node}.{input}"));
            }
            GraphCommand::ExposeParam { node, input, name } => {
                if next.exposed.iter().any(|e| &e.name == name) {
                    return Err(GraphError::new(
                        "duplicate_exposed",
                        name.clone(),
                        "this name is already exposed",
                    )
                    .fix("Pick another name."));
                }
                next.exposed.push(Exposed {
                    name: name.clone(),
                    node: node.clone(),
                    input: input.clone(),
                });
            }
            GraphCommand::SetOutput { node } => {
                next.output = node.clone();
            }
            GraphCommand::SetSeed { seed } => next.seed = *seed,
        }
        next.check()?;
        *g = next;
        Ok(ch)
    }
}

/// Runs a list of commands as one edit: all apply or none.
pub fn apply_all(g: &mut Graph, cmds: &[GraphCommand]) -> Result<Vec<GraphChange>, GraphError> {
    let mut next = g.clone();
    let mut out = Vec::new();
    for (k, c) in cmds.iter().enumerate() {
        out.push(c.apply(&mut next).map_err(|mut e| {
            e.location = format!("command {}: {}", k + 1, e.location);
            e
        })?);
    }
    *g = next;
    Ok(out)
}
