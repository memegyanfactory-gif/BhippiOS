//! The creation suite's core (engine plan §10, phase G3): the mesh kernel,
//! and on it the commands every edit goes through and the history that
//! replays them. Modelling operations, modifiers, UVs, baking and paint
//! layers build on these. No UI and no GPU.

pub mod command;
pub mod history;
pub mod mesh;

pub use command::{COMMANDS, Call, Change, Command, CommandError, Kind, Param, Spec, Value};
pub use history::{History, mesh_hash};
pub use mesh::{EdgeId, FaceId, HalfEdgeId, KernelError, Mesh, VertexId};
