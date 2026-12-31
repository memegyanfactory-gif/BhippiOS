//! The host side of Bhippi games (engine plan §5.1–5.2), with no UI: used
//! by the app's Game pane and by agent tools alike.

pub mod agent;
pub mod arrange;
pub mod asset_gate;
mod asset_tools;
mod base_mesh;
pub mod bench;
pub mod blank;
mod character_tools;
pub mod content;
pub mod docs;
pub mod draw_tools;
pub mod export;
pub mod find;
pub mod gate;
mod graph_tools;
pub mod guidance;
pub mod library;
mod library_built_in;
mod library_made;
pub mod library_online;
mod library_pieces;
mod library_vehicles;
pub mod listen;
pub mod materials;
mod packed;
pub mod perf;
pub mod picture;
mod pictures;
pub mod pieces;
pub mod plan;
pub mod player;
pub mod project;
pub mod rounds;
pub mod stdio;
pub mod studio;
pub mod templates;
pub mod tools;
pub mod typecheck;
pub mod waves;

pub use player::{PlayerHost, PlayerOptions};
