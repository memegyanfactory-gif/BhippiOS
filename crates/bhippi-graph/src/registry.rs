//! Every node type: its sockets, their defaults and ranges, and the function
//! that computes it. `engine_docs` lists this table ([`docs_markdown`]).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::nodes;
use crate::value::{Geometry, Material, Points, SocketType, Texture, Value};

/// A socket of a node type.
#[derive(Debug, Clone)]
pub struct SocketSpec {
    pub name: &'static str,
    pub ty: SocketType,
    /// Used when an input is unlinked and nothing is typed in.
    pub default: Value,
    pub doc: &'static str,
    pub range: Option<(f64, f64)>,
    pub choices: Option<&'static [&'static str]>,
}

/// What a node computes from its inputs.
pub type EvalFn = fn(&Inputs) -> Result<Vec<Value>, String>;

/// A node type.
pub struct NodeSpec {
    pub kind: &'static str,
    /// `geometry`, `points`, `texture`, `material` or `output`.
    pub category: &'static str,
    pub doc: &'static str,
    pub inputs: Vec<SocketSpec>,
    pub outputs: Vec<SocketSpec>,
    pub eval: EvalFn,
}

impl NodeSpec {
    pub fn input(&self, name: &str) -> Option<&SocketSpec> {
        self.inputs.iter().find(|s| s.name == name)
    }
    pub fn output(&self, name: &str) -> Option<&SocketSpec> {
        self.outputs.iter().find(|s| s.name == name)
    }
}

impl std::fmt::Debug for NodeSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeSpec").field("kind", &self.kind).finish()
    }
}

/// A node's input values while it is computed.
pub struct Inputs {
    pub(crate) values: Vec<(&'static str, Value)>,
    /// The graph's seed.
    pub graph_seed: u64,
    /// The folder relative image paths are read from.
    pub base_dir: Option<PathBuf>,
}

impl Inputs {
    pub fn get(&self, name: &str) -> &Value {
        self.values.iter().find(|(n, _)| *n == name).map(|(_, v)| v).unwrap_or(&Value::None)
    }
    pub fn f(&self, name: &str) -> f32 {
        match self.get(name) {
            Value::Float(f) => *f,
            Value::Int(i) => *i as f32,
            _ => 0.0,
        }
    }
    pub fn i(&self, name: &str) -> i64 {
        match self.get(name) {
            Value::Int(i) => *i,
            Value::Float(f) => *f as i64,
            _ => 0,
        }
    }
    pub fn b(&self, name: &str) -> bool {
        matches!(self.get(name), Value::Bool(true))
    }
    pub fn v3(&self, name: &str) -> [f32; 3] {
        match self.get(name) {
            Value::Vec3(v) => *v,
            _ => [0.0; 3],
        }
    }
    pub fn color(&self, name: &str) -> [f32; 4] {
        match self.get(name) {
            Value::Color(c) => *c,
            Value::Float(f) => [*f, *f, *f, 1.0],
            _ => [0.0, 0.0, 0.0, 1.0],
        }
    }
    pub fn text(&self, name: &str) -> &str {
        match self.get(name) {
            Value::Text(s) => s,
            _ => "",
        }
    }
    pub fn geometry(&self, name: &str) -> Arc<Geometry> {
        match self.get(name) {
            Value::Geometry(g) => g.clone(),
            _ => Arc::new(Geometry::default()),
        }
    }
    pub fn points(&self, name: &str) -> Arc<Points> {
        match self.get(name) {
            Value::Points(p) => p.clone(),
            _ => Arc::new(Points::default()),
        }
    }
    pub fn texture(&self, name: &str) -> Option<Arc<Texture>> {
        match self.get(name) {
            Value::Texture(t) => Some(t.clone()),
            Value::Float(f) => Some(Arc::new(Texture::flat([*f, *f, *f, 1.0]))),
            Value::Color(c) => Some(Arc::new(Texture::flat(*c))),
            _ => None,
        }
    }
    pub fn material(&self, name: &str) -> Option<Arc<Material>> {
        match self.get(name) {
            Value::Material(m) => Some(m.clone()),
            _ => None,
        }
    }
    /// The node's `seed` input mixed with the graph's seed.
    pub fn seed(&self) -> u64 {
        crate::rng::mix(self.i("seed") as u64, self.graph_seed)
    }
}

// ----- socket builders -----

fn sock(name: &'static str, ty: SocketType, default: Value, doc: &'static str) -> SocketSpec {
    SocketSpec { name, ty, default, doc, range: None, choices: None }
}
pub(crate) fn float(name: &'static str, d: f32, lo: f64, hi: f64, doc: &'static str) -> SocketSpec {
    SocketSpec { range: Some((lo, hi)), ..sock(name, SocketType::Float, Value::Float(d), doc) }
}
pub(crate) fn int(name: &'static str, d: i64, lo: f64, hi: f64, doc: &'static str) -> SocketSpec {
    SocketSpec { range: Some((lo, hi)), ..sock(name, SocketType::Int, Value::Int(d), doc) }
}
pub(crate) fn seed() -> SocketSpec {
    int("seed", 0, 0.0, 4_294_967_295.0, "Seed: the same seed gives the same result")
}
pub(crate) fn boolean(name: &'static str, d: bool, doc: &'static str) -> SocketSpec {
    sock(name, SocketType::Bool, Value::Bool(d), doc)
}
pub(crate) fn vec3(name: &'static str, d: [f32; 3], doc: &'static str) -> SocketSpec {
    sock(name, SocketType::Vec3, Value::Vec3(d), doc)
}
pub(crate) fn color(name: &'static str, d: [f32; 4], doc: &'static str) -> SocketSpec {
    sock(name, SocketType::Color, Value::Color(d), doc)
}
pub(crate) fn text(name: &'static str, d: &str, doc: &'static str) -> SocketSpec {
    sock(name, SocketType::Text, Value::Text(d.into()), doc)
}
pub(crate) fn choice(
    name: &'static str,
    choices: &'static [&'static str],
    doc: &'static str,
) -> SocketSpec {
    SocketSpec { choices: Some(choices), ..text(name, choices[0], doc) }
}
pub(crate) fn data(name: &'static str, ty: SocketType, doc: &'static str) -> SocketSpec {
    sock(name, ty, Value::None, doc)
}
pub(crate) fn size() -> SocketSpec {
    int("size", 256, 1.0, 4096.0, "Texture size in pixels (square)")
}

/// All node types.
pub fn specs() -> &'static [NodeSpec] {
    static SPECS: OnceLock<Vec<NodeSpec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        let mut v = Vec::new();
        nodes::geometry::register(&mut v);
        nodes::texture::register(&mut v);
        nodes::material::register(&mut v);
        nodes::terrain::register(&mut v);
        v.push(NodeSpec {
            kind: "output",
            category: "output",
            doc: "The graph's result: the geometry and the material on it.",
            inputs: vec![
                data("geometry", SocketType::Geometry, "The finished mesh"),
                data("material", SocketType::Material, "Its material"),
            ],
            outputs: vec![],
            eval: |_| Ok(vec![]),
        });
        v
    })
}

/// One node type by name.
pub fn spec(kind: &str) -> Option<&'static NodeSpec> {
    specs().iter().find(|s| s.kind == kind)
}

/// Every node type with its inputs and outputs, as Markdown for `engine_docs`.
pub fn docs_markdown() -> String {
    let mut s = String::from(
        "# Nodes\n\nEvery node type a graph can hold; see topic `graphs` for the file and the commands. \
         An unlinked input takes its typed-in value or the default. Links convert int → float, \
         float → colour, and float or colour → texture.\n",
    );
    for cat in ["geometry", "points", "texture", "material", "output"] {
        s.push_str(&format!("\n## {cat}\n"));
        for n in specs().iter().filter(|n| n.category == cat) {
            s.push('\n');
            s.push_str(&node_markdown(n));
        }
    }
    s
}

/// One node type: what it does, its inputs and its outputs.
pub fn node_markdown(n: &NodeSpec) -> String {
    let mut s = format!("### `{}`\n{}\n\n", n.kind, n.doc);
    for i in &n.inputs {
        let def = match &i.default {
            Value::None => String::from("link"),
            v => v.to_json().to_string(),
        };
        let mut extra = String::new();
        if let Some((lo, hi)) = i.range {
            extra = format!(", {lo} to {hi}");
        }
        if let Some(c) = i.choices {
            extra = format!(", one of {}", c.join(" | "));
        }
        s.push_str(&format!("- in `{}`: {} (default {def}{extra}) — {}\n", i.name, i.ty, i.doc));
    }
    for o in &n.outputs {
        s.push_str(&format!("- out `{}`: {} — {}\n", o.name, o.ty, o.doc));
    }
    s
}
