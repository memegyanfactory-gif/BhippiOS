//! Node graphs for the creation suite (engine plan §10.1a; tasks G3.25,
//! G3.31–G3.34): every asset is a graph whose mesh, textures and placement
//! are outputs, recomputed on change. No UI and no GPU.
//!
//! - [`graph`]: the `*.graph.json` format and its checks (types, cycles,
//!   unknown names with did-you-mean).
//! - [`commands`]: the `graph_*` commands, the only way a graph changes.
//! - [`eval`]: evaluation that recomputes only what an edit touched.
//! - [`file`]: graphs on disk.
//! - [`registry`]: every node type; [`registry::docs_markdown`] for `engine_docs`.
//! - [`nodes`]: geometry, scatter and instancing, textures, materials,
//!   layers, terrain.
//! - [`layers`]: the layer stack ↔ node chain interface (N4).
//! - [`layout`], [`session`]: what the node editor draws and edits by.
//! - [`recipes`]: the ground and terrain graphs.
//! - [`preview`]: a small CPU picture of a result.

pub mod commands;
pub mod eval;
pub mod file;
pub mod graph;
pub mod layers;
pub mod layout;
pub mod nodes;
pub mod preview;
pub mod recipes;
pub mod registry;
pub mod rng;
pub mod session;
pub mod value;

pub use commands::{GraphChange, GraphCommand, apply_all};
pub use eval::{Evaluator, Outcome, Stats};
pub use graph::{Graph, GraphError, Link, Node};
pub use layers::{LayerSpec, read_stack, restack};
pub use registry::{NodeSpec, docs_markdown, node_markdown, spec, specs};
pub use value::{Geometry, Material, Point, Points, SocketType, Texture, Value};
