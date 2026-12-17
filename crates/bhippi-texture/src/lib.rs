//! Texturing for the creation suite (engine plan §10.3, tasks G3.8–G3.12),
//! built on the mesh kernel in `bhippi-geom`:
//!
//! - [`uv`]: automatic unwrap that respects marked seams, packing with
//!   padding, texel density, a checker, and overlap and stretch maps (G3.8);
//! - [`bake`]: the CPU baker on `obvhs`: normal, AO, curvature, position,
//!   thickness, ID, height (and object-space normal) (G3.9);
//! - [`layers`]: the layer stack: fill and image layers, masks, per-channel
//!   blend modes (G3.10);
//! - [`smart`]: smart masks driven by the bakes, smart materials and the
//!   starter set (G3.11);
//! - [`export`]: texture export presets for ours, Unreal, Unity, Godot and
//!   glTF (G3.12);
//! - [`command`]: all of it as text commands, the saved form of a material;
//! - [`preview`]: a small CPU picture of the result;
//! - [`view`]: the Model editor's view: cameras, a fast CPU raster, picking.
//!
//! No UI and no GPU.

pub mod bake;
pub mod command;
pub mod export;
pub mod image;
pub mod layers;
mod math;
pub mod pick;
pub mod preview;
pub mod smart;
pub mod surface;
pub mod uv;
pub mod view;

pub use bake::{BakeError, BakeOptions, BakeSet, bake, bake_parts};
pub use command::TextureDoc;
pub use export::{ExportPreset, FileKind, export, export_as};
pub use image::Image;
pub use layers::{BlendMode, Channel, Layer, LayerStack, Mask, TextureSet};
pub use smart::{SmartMask, SmartMaterial, starter_set};
pub use uv::{UnwrapOptions, UvMap, UvReport, unwrap};
