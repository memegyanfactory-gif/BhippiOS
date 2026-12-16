//! The host side of Bhippi games (engine plan §5.1–5.2), with no UI: used
//! by the app's Game pane and by agent tools alike.

pub mod agent;
pub mod asset_gate;
mod asset_tools;
pub use asset_tools::viewport_edit;
mod base_mesh;
pub mod bench;
pub mod docs;
pub mod draw_tools;
pub mod export;
pub mod gate;
mod graph_tools;
pub mod guidance;
pub mod library;
mod library_built_in;
pub mod perf;
pub mod picture;
pub mod plan;
pub mod player;
pub mod project;
pub mod rounds;
pub mod stdio;
pub mod templates;
pub mod tools;
pub mod typecheck;

pub use player::{PlayerHost, PlayerOptions};
