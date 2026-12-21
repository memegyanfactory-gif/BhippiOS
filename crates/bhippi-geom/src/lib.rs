//! The creation suite's core (engine plan §10, phase G3): the mesh kernel,
//! and on it the commands every edit goes through and the history that
//! replays them; primitives, modelling operations, booleans, modifiers,
//! curves and the checks run after every step. UVs, baking and paint
//! layers build on these. No UI and no GPU.

pub mod boolean;
pub mod carry;
pub mod check;
pub mod command;
pub mod curve;
pub mod cut;
pub mod edges;
pub mod edit;
pub mod history;
pub mod mesh;
pub mod modifier;
pub mod ops;
pub mod polys;
pub mod primitive;
pub mod rig;
pub mod rig_ops;
pub mod rig_pose;
pub mod soft;
pub mod stack_ops;
pub mod text;

pub use command::{
    COMMANDS, Call, Change, Command, CommandError, EDGE_COMMANDS, EdgeTool, Kind, Param, Spec,
    Value,
};
pub use history::{History, mesh_hash};
pub use mesh::{EdgeId, FaceId, HalfEdgeId, KernelError, Mesh, VertexId};
pub use polys::Polys;
pub use primitive::Primitive;
