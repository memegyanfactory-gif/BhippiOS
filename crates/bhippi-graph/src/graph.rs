//! A graph as text (`*.graph.json`, engine plan §10.1a N6) and its checks.
//!
//! ```json
//! { "format": "bhippi-graph", "version": 1, "seed": 0,
//!   "nodes": [ { "id": "ground", "kind": "plane", "params": { "size": 10 }, "pos": [0, 0] } ],
//!   "links": [ { "from": "ground.geometry", "to": "out.geometry" } ],
//!   "exposed": [ { "name": "ground_size", "node": "ground", "input": "size" } ],
//!   "output": "out" }
//! ```
//!
//! Every input of a node is a socket. An input with no link takes the value
//! typed into `params`, or the node type's default. [`Graph::check`] refuses
//! an unknown node type, socket or parameter (with `did_you_mean`), a link
//! between types that do not fit, two links into one input, and a cycle.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use bhippi_geom::command::did_you_mean;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::registry::{NodeSpec, spec, specs};
use crate::value::{SocketType, Value};

pub const FORMAT: &str = "bhippi-graph";
pub const VERSION: u32 = 1;

/// Why a graph or a graph command was refused (the shape of plan §6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphError {
    /// A stable machine name, such as `type_mismatch`.
    pub code: &'static str,
    /// Where: the node, socket or link.
    pub location: String,
    pub message: String,
    /// Close names the caller may have meant.
    pub did_you_mean: Vec<String>,
    /// One sentence saying how to fix it.
    pub fix: String,
}

impl GraphError {
    pub fn new(
        code: &'static str,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            location: location.into(),
            message: message.into(),
            did_you_mean: Vec::new(),
            fix: String::new(),
        }
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    pub fn suggest(mut self, names: Vec<String>) -> Self {
        self.did_you_mean = names;
        self
    }

    /// The error as JSON for agents (§6.2).
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "code": self.code,
            "where": self.location,
            "message": self.message,
            "did_you_mean": self.did_you_mean,
            "fix": self.fix,
        })
    }
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}: {}", self.code, self.location, self.message)?;
        if !self.did_you_mean.is_empty() {
            write!(f, " (did you mean {}?)", self.did_you_mean.join(", "))?;
        }
        if !self.fix.is_empty() {
            write!(f, " {}", self.fix)?;
        }
        Ok(())
    }
}

impl std::error::Error for GraphError {}

/// One node of a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub kind: String,
    /// Values typed into unlinked inputs, by input name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Json>,
    /// Where the node editor draws it.
    #[serde(default)]
    pub pos: [f32; 2],
}

/// A link from an output to an input, each written `node.socket`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub from: String,
    pub to: String,
}

/// A parameter shown on the graph's outside, under its own name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exposed {
    pub name: String,
    pub node: String,
    pub input: String,
}

/// A node graph: an asset whose mesh, textures and placement are outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub format: String,
    pub version: u32,
    /// Added to every node's own seed: one number changes all variation.
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exposed: Vec<Exposed>,
    /// The id of the `output` node.
    #[serde(default)]
    pub output: String,
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

/// Splits `node.socket`.
pub fn split_end(end: &str) -> Option<(&str, &str)> {
    let (n, s) = end.rsplit_once('.')?;
    (!n.is_empty() && !s.is_empty()).then_some((n, s))
}

impl Graph {
    pub fn new() -> Self {
        Self {
            schema: None,
            format: FORMAT.into(),
            version: VERSION,
            seed: 0,
            nodes: Vec::new(),
            links: Vec::new(),
            exposed: Vec::new(),
            output: String::new(),
        }
    }

    /// Reads and checks a `*.graph.json` text.
    pub fn from_json(text: &str) -> Result<Self, GraphError> {
        let g: Graph = serde_json::from_str(text).map_err(|e| {
            GraphError::new("bad_graph_json", format!("line {}", e.line()), e.to_string())
                .fix("Write the graph in the shape shown by `engine_docs` topic `nodes`.")
        })?;
        g.check()?;
        Ok(g)
    }

    /// The graph as pretty JSON (stable: the same graph gives the same bytes).
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("a graph always serializes");
        s.push('\n');
        s
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// The link into an input, if any.
    pub fn link_into(&self, node: &str, input: &str) -> Option<&Link> {
        self.links.iter().find(|l| split_end(&l.to) == Some((node, input)))
    }

    /// A fresh node id starting with `stem` (`noise`, `noise_2`, …).
    pub fn fresh_id(&self, stem: &str) -> String {
        if self.node(stem).is_none() {
            return stem.to_string();
        }
        (2..).map(|i| format!("{stem}_{i}")).find(|id| self.node(id).is_none()).unwrap()
    }

    pub(crate) fn find_node(&self, id: &str, location: &str) -> Result<&Node, GraphError> {
        self.node(id).ok_or_else(|| {
            GraphError::new("unknown_node", location, format!("there is no node `{id}`"))
                .suggest(did_you_mean(id, self.nodes.iter().map(|n| n.id.as_str())))
                .fix("Use the id of a node in the graph.")
        })
    }

    pub(crate) fn find_spec(kind: &str, location: &str) -> Result<&'static NodeSpec, GraphError> {
        spec(kind).ok_or_else(|| {
            GraphError::new(
                "unknown_node_type",
                location,
                format!("there is no node type `{kind}`"),
            )
            .suggest(did_you_mean(kind, specs().iter().map(|s| s.kind)))
            .fix("Use a node type listed by `engine_docs` topic `nodes`.")
        })
    }

    /// The type of `node.socket` as an output (`out == true`) or an input.
    pub(crate) fn socket_type(
        &self,
        end: &str,
        out: bool,
        location: &str,
    ) -> Result<SocketType, GraphError> {
        let (id, socket) = split_end(end).ok_or_else(|| {
            GraphError::new("bad_link_end", location, format!("`{end}` is not `node.socket`"))
                .fix("Write a link end as the node id, a dot and the socket name.")
        })?;
        let node = self.find_node(id, location)?;
        let spec = Self::find_spec(&node.kind, location)?;
        let list = if out { &spec.outputs } else { &spec.inputs };
        list.iter().find(|s| s.name == socket).map(|s| s.ty).ok_or_else(|| {
            let side = if out { "output" } else { "input" };
            GraphError::new(
                "unknown_socket",
                location,
                format!("node `{id}` ({}) has no {side} `{socket}`", node.kind),
            )
            .suggest(did_you_mean(socket, list.iter().map(|s| s.name)))
            .fix(format!(
                "Its {side}s are: {}.",
                list.iter().map(|s| s.name).collect::<Vec<_>>().join(", ")
            ))
        })
    }

    /// Checks the whole graph; the first problem found is returned.
    pub fn check(&self) -> Result<(), GraphError> {
        if self.format != FORMAT {
            return Err(GraphError::new(
                "wrong_format",
                "format",
                format!("format is `{}`, not `{FORMAT}`", self.format),
            )
            .fix(format!("Set \"format\": \"{FORMAT}\".")));
        }
        if self.version > VERSION {
            return Err(GraphError::new(
                "newer_version",
                "version",
                format!("version {} is newer than this build reads ({VERSION})", self.version),
            )
            .fix("Update Bhippi."));
        }
        let mut seen = HashSet::new();
        for n in &self.nodes {
            let at = format!("node `{}`", n.id);
            if n.id.is_empty() || n.id.contains('.') || n.id.contains(char::is_whitespace) {
                return Err(GraphError::new(
                    "bad_node_id",
                    &at,
                    "a node id must be a word without dots or spaces",
                )
                .fix("Use letters, digits, `_` or `-`."));
            }
            if !seen.insert(n.id.as_str()) {
                return Err(GraphError::new("duplicate_node", &at, "two nodes have this id")
                    .fix("Give each node its own id."));
            }
            let spec = Self::find_spec(&n.kind, &at)?;
            for (name, json) in &n.params {
                check_param(spec, &n.id, name, json)?;
            }
        }
        let mut linked = HashSet::new();
        for l in &self.links {
            let at = format!("link {} -> {}", l.from, l.to);
            let from = self.socket_type(&l.from, true, &at)?;
            let to = self.socket_type(&l.to, false, &at)?;
            if !to.accepts(from) {
                return Err(GraphError::new(
                    "type_mismatch",
                    &at,
                    format!("a {from} output cannot feed a {to} input"),
                )
                .fix(format!(
                    "Link a {to} output here, or put a node between that turns {from} into {to}."
                )));
            }
            if !linked.insert(l.to.as_str()) {
                return Err(GraphError::new(
                    "input_already_linked",
                    &at,
                    format!("`{}` already has a link", l.to),
                )
                .fix("Disconnect the old link first; an input takes one link."));
            }
        }
        if let Some(cycle) = self.find_cycle() {
            return Err(GraphError::new(
                "cycle",
                format!("node `{}`", cycle[0]),
                format!("these nodes feed each other in a loop: {}", cycle.join(" -> ")),
            )
            .fix("Remove one of the links in the loop."));
        }
        for e in &self.exposed {
            let at = format!("exposed `{}`", e.name);
            let node = self.find_node(&e.node, &at)?;
            let spec = Self::find_spec(&node.kind, &at)?;
            let input = spec.input(&e.input).ok_or_else(|| {
                GraphError::new(
                    "unknown_socket",
                    &at,
                    format!("node `{}` has no input `{}`", e.node, e.input),
                )
                .suggest(did_you_mean(&e.input, spec.inputs.iter().map(|s| s.name)))
            })?;
            if !input.ty.is_param() {
                return Err(GraphError::new(
                    "not_a_parameter",
                    &at,
                    format!("a {} input cannot be typed in", input.ty),
                )
                .fix("Expose number, vector, colour, switch or text inputs."));
            }
        }
        if !self.output.is_empty() {
            let node = self.find_node(&self.output, "output")?;
            if node.kind != "output" {
                return Err(GraphError::new(
                    "not_an_output",
                    "output",
                    format!("node `{}` is a `{}`, not an `output`", node.id, node.kind),
                )
                .fix("Point `output` at an `output` node."));
            }
        }
        Ok(())
    }

    /// The ids of the nodes in one loop, if the links make one.
    fn find_cycle(&self) -> Option<Vec<String>> {
        let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
        for l in &self.links {
            if let (Some((a, _)), Some((b, _))) = (split_end(&l.from), split_end(&l.to)) {
                next.entry(a).or_default().push(b);
            }
        }
        // 0 = not seen, 1 = on the path, 2 = done.
        let mut state: HashMap<&str, u8> = HashMap::new();
        fn visit<'a>(
            n: &'a str,
            next: &HashMap<&'a str, Vec<&'a str>>,
            state: &mut HashMap<&'a str, u8>,
            path: &mut Vec<&'a str>,
        ) -> Option<Vec<String>> {
            state.insert(n, 1);
            path.push(n);
            for &m in next.get(n).map(Vec::as_slice).unwrap_or(&[]) {
                match state.get(m).copied().unwrap_or(0) {
                    1 => {
                        let start = path.iter().position(|p| *p == m).unwrap();
                        let mut c: Vec<String> =
                            path[start..].iter().map(|s| s.to_string()).collect();
                        c.push(m.to_string());
                        return Some(c);
                    }
                    0 => {
                        if let Some(c) = visit(m, next, state, path) {
                            return Some(c);
                        }
                    }
                    _ => {}
                }
            }
            path.pop();
            state.insert(n, 2);
            None
        }
        for n in &self.nodes {
            if state.get(n.id.as_str()).copied().unwrap_or(0) == 0 {
                let mut path = Vec::new();
                if let Some(c) = visit(&n.id, &next, &mut state, &mut path) {
                    return Some(c);
                }
            }
        }
        None
    }

    /// The nodes `target` depends on, itself last, in an order where every
    /// node comes after the nodes feeding it. Call on a checked graph.
    pub fn upstream_order(&self, target: &str) -> Vec<String> {
        let mut order = Vec::new();
        let mut done = HashSet::new();
        fn walk(g: &Graph, id: &str, done: &mut HashSet<String>, order: &mut Vec<String>) {
            if !done.insert(id.to_string()) {
                return;
            }
            for l in &g.links {
                if let (Some((a, _)), Some((b, _))) = (split_end(&l.from), split_end(&l.to))
                    && b == id
                {
                    walk(g, a, done, order);
                }
            }
            order.push(id.to_string());
        }
        walk(self, target, &mut done, &mut order);
        order
    }

    /// The typed value of an unlinked input: what is typed in, else the default.
    pub fn param_value(&self, node: &Node, input: &str) -> Option<Value> {
        let spec = spec(&node.kind)?;
        let s = spec.input(input)?;
        match node.params.get(input) {
            Some(j) => Value::from_json(s.ty, j).ok(),
            None => Some(s.default.clone()),
        }
    }

    /// Sets an exposed parameter by its outside name.
    pub fn set_exposed(&mut self, name: &str, value: Json) -> Result<(), GraphError> {
        let e = self.exposed.iter().find(|e| e.name == name).cloned().ok_or_else(|| {
            GraphError::new("unknown_exposed", name, format!("no exposed parameter `{name}`"))
                .suggest(did_you_mean(name, self.exposed.iter().map(|e| e.name.as_str())))
        })?;
        crate::commands::GraphCommand::SetParam { node: e.node, input: e.input, value }
            .apply(self)?;
        Ok(())
    }
}

pub(crate) fn check_param(
    spec: &NodeSpec,
    node: &str,
    name: &str,
    json: &Json,
) -> Result<(), GraphError> {
    let at = format!("node `{node}` input `{name}`");
    let input = spec.input(name).ok_or_else(|| {
        GraphError::new(
            "unknown_parameter",
            &at,
            format!("a `{}` node has no input `{name}`", spec.kind),
        )
        .suggest(did_you_mean(name, spec.inputs.iter().map(|s| s.name)))
        .fix(format!(
            "Its inputs are: {}.",
            spec.inputs.iter().map(|s| s.name).collect::<Vec<_>>().join(", ")
        ))
    })?;
    if !input.ty.is_param() {
        return Err(GraphError::new(
            "not_a_parameter",
            &at,
            format!("a {} input takes a link, not a typed value", input.ty),
        )
        .fix(format!("Connect a {} output to it.", input.ty)));
    }
    let v = Value::from_json(input.ty, json).map_err(|m| {
        GraphError::new("wrong_type", &at, m).fix(format!("Type a {} value.", input.ty))
    })?;
    if let (Some((lo, hi)), Some(x)) = (input.range, number(&v))
        && !(lo..=hi).contains(&x)
    {
        return Err(GraphError::new("out_of_range", &at, format!("{x} is outside {lo} to {hi}"))
            .fix(format!("Use a value from {lo} to {hi}.")));
    }
    if let (Some(choices), Value::Text(t)) = (input.choices, &v)
        && !choices.contains(&t.as_str())
    {
        return Err(GraphError::new(
            "unknown_choice",
            &at,
            format!("`{t}` is not one of {}", choices.join(", ")),
        )
        .suggest(did_you_mean(t, choices.iter().copied())));
    }
    Ok(())
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f as f64),
        Value::Int(i) => Some(*i as f64),
        _ => None,
    }
}
