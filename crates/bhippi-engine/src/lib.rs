//! The Bhippi game engine. Phase G1 holds its renderer, used by the 3D file
//! viewer: physically based shading lit by a studio HDRI (image-based
//! lighting), rendered offscreen and read back as BGRA frames.

pub mod viewer;

pub use bhippi_formats::hdri;
pub use viewer::{Frame, GIZMO_SIZE, Overlays, View, Viewer, built_in_environment};
