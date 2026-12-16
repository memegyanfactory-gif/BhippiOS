//! Evaluation with caching (engine plan §10.1a N6). Each node's result is
//! kept under a key made from its type, its typed-in values and the keys of
//! the nodes feeding it. After an edit only the nodes whose key changed —
//! the edited node and those downstream of it — are computed again;
//! [`Stats`] counts them.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use crate::graph::{Graph, GraphError, split_end};
use crate::registry::{Inputs, spec};
use crate::value::{Geometry, Material, Value, fnv1a};

struct Entry {
    key: u64,
    outputs: Arc<Vec<Value>>,
}

/// What the last evaluation did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Nodes computed, in order.
    pub computed: Vec<String>,
    /// Nodes whose kept result was used.
    pub reused: Vec<String>,
}

/// The result of a graph.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub geometry: Arc<Geometry>,
    pub material: Option<Arc<Material>>,
}

impl Outcome {
    /// The exact bytes of the result (geometry, then material).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = self.geometry.to_bytes();
        if let Some(m) = &self.material {
            b.extend(m.to_bytes());
        }
        b
    }
}

/// Evaluates graphs and keeps each node's last result.
#[derive(Default)]
pub struct Evaluator {
    cache: HashMap<String, Entry>,
    /// The folder relative image paths are read from (the graph's folder).
    pub base_dir: Option<PathBuf>,
    pub stats: Stats,
}

impl Evaluator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_base_dir(dir: impl Into<PathBuf>) -> Self {
        Self { base_dir: Some(dir.into()), ..Self::default() }
    }

    /// Forgets every kept result.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Evaluates the graph's `output` node.
    pub fn evaluate(&mut self, g: &Graph) -> Result<Outcome, GraphError> {
        if g.output.is_empty() {
            return Err(GraphError::new("no_output", "output", "the graph has no output node")
                .fix("Add an `output` node and set it with `graph_set_output`."));
        }
        let out = g.output.clone();
        self.evaluate_node(g, &out)?;
        let get = |socket: &str| self.input_value(g, &out, socket);
        let geometry = match get("geometry") {
            Some(Value::Geometry(geo)) => geo,
            _ => Arc::new(Geometry::default()),
        };
        let material = match get("material") {
            Some(Value::Material(m)) => Some(m),
            _ => None,
        };
        Ok(Outcome { geometry, material })
    }

    /// The value arriving at an input (from its link), if evaluated.
    pub fn input_value(&self, g: &Graph, node: &str, input: &str) -> Option<Value> {
        let l = g.link_into(node, input)?;
        let (from, socket) = split_end(&l.from)?;
        self.output_value(g, from, socket)
    }

    /// A node's output from the last evaluation (for previews).
    pub fn output_value(&self, g: &Graph, node: &str, socket: &str) -> Option<Value> {
        let n = g.node(node)?;
        let s = spec(&n.kind)?;
        let k = s.outputs.iter().position(|o| o.name == socket)?;
        self.cache.get(node).map(|e| e.outputs[k].clone())
    }

    /// Evaluates one node and everything feeding it.
    pub fn evaluate_node(
        &mut self,
        g: &Graph,
        target: &str,
    ) -> Result<Arc<Vec<Value>>, GraphError> {
        g.check()?;
        g.find_node(target, "evaluate")?;
        self.stats = Stats::default();
        self.cache.retain(|id, _| g.node(id).is_some());
        let mut keys: HashMap<String, u64> = HashMap::new();
        let order: Vec<String> = g.upstream_order(target);
        for (done, id) in order.iter().cloned().enumerate() {
            bhippi_governor::progress(done, order.len());
            bhippi_governor::breathe().map_err(|e| {
                GraphError::new("stopped", format!("node `{id}`"), e.to_string())
                    .fix("What was computed is kept; run it again to go on.")
            })?;
            let node = g.node(&id).expect("checked");
            let spec = spec(&node.kind).expect("checked");
            let mut key_text = format!("{}|{}|", node.kind, g.seed);
            let mut values = Vec::with_capacity(spec.inputs.len());
            for input in &spec.inputs {
                let value = if let Some(l) = g.link_into(&id, input.name) {
                    let (from, socket) = split_end(&l.from).expect("checked");
                    let _ = write!(key_text, "{}=L{:x}.{socket};", input.name, keys[from]);
                    let fspec = spec_of(g, from);
                    let k = fspec.outputs.iter().position(|o| o.name == socket).expect("checked");
                    self.cache[from].outputs[k].clone().convert(input.ty)
                } else {
                    let v = g.param_value(node, input.name).unwrap_or(Value::None);
                    let _ = write!(key_text, "{}=P{};", input.name, v.to_json());
                    v
                };
                values.push((input.name, value));
            }
            if node.kind == "image" {
                key_text.push_str(&file_stamp(self.base_dir.as_ref(), &values));
            }
            let key = fnv1a(key_text.as_bytes());
            keys.insert(id.clone(), key);
            if self.cache.get(&id).is_some_and(|e| e.key == key) {
                self.stats.reused.push(id);
                continue;
            }
            let inputs = Inputs { values, graph_seed: g.seed, base_dir: self.base_dir.clone() };
            let outputs = (spec.eval)(&inputs).map_err(|m| {
                GraphError::new("node_failed", format!("node `{id}` ({})", node.kind), m)
                    .fix("Change this node's inputs.")
            })?;
            self.cache.insert(id.clone(), Entry { key, outputs: Arc::new(outputs) });
            self.stats.computed.push(id);
        }
        Ok(self.cache[target].outputs.clone())
    }
}

fn spec_of(g: &Graph, id: &str) -> &'static crate::registry::NodeSpec {
    spec(&g.node(id).expect("checked").kind).expect("checked")
}

/// The file's size and change time, so an edited image is read again.
fn file_stamp(base: Option<&PathBuf>, values: &[(&str, Value)]) -> String {
    let Some((_, Value::Text(p))) = values.iter().find(|(n, _)| *n == "path") else {
        return String::new();
    };
    let path = std::path::Path::new(p);
    let full = match (base, path.is_relative()) {
        (Some(b), true) => b.join(path),
        _ => path.to_path_buf(),
    };
    match std::fs::metadata(&full) {
        Ok(m) => format!("|{}|{}|{:?}", full.display(), m.len(), m.modified().ok()),
        Err(_) => "|missing".into(),
    }
}
