//! The library of materials (engine plan G3.55). A material
//! (`library/<kind>/<id>.material.json`) is up to eight layers; each is a
//! surface (`surfaces/<name>.glsl`), a small program that draws one seamless
//! tile by sums, with settings, a mask that says where it lies, and real
//! optics. How to make one: `docs/materials/GUIDE.md`.
//!
//! This crate reads, checks and changes them, and tells a renderer what to
//! paint: [`glsl::paint`] is the program of a surface, [`glsl::noise`] that of
//! the noise in the masks, [`told`] what the shader that lays them on a model
//! has to know. The web page does the same in
//! `docs/vehicles/viewer/matgl.js` and `matlook.js`; both must stay alike.

mod change;
pub mod check;
pub mod glsl;
mod library;
pub mod material;
pub mod measured;
mod packed;
pub mod surface;
mod told;
pub mod tone;

pub use library::{Library, PHOTO, Photo, photo};
pub use material::{Layer, Material};
pub use surface::Surface;
pub use told::{Onto, ROWS, Tile, Told, color_of, look_of, told};

/// How a material's file name ends.
pub const FILE: &str = ".material.json";
