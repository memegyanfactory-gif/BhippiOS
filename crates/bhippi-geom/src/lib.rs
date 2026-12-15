//! The creation suite's core (engine plan §10, phase G3): the mesh kernel
//! first; commands, modelling operations, modifiers, UVs, baking and paint
//! layers build on it. No UI and no GPU.

pub mod mesh;

pub use mesh::{EdgeId, FaceId, HalfEdgeId, KernelError, Mesh, VertexId};
