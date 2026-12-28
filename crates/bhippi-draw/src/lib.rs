//! 2D art for the creation suite (engine plan §11.2, tasks G3.21 and
//! G3.22). A picture is a list of text commands, `hero.draw.txt`: the
//! Draw editor and the agents' `draw_run` write the same list, and what
//! the game loads (`hero.png`, `hero.sheet.json`, `hero.svg`) is made from
//! it again after every change.
//!
//! - [`args`] one command line read and checked
//! - [`pic`] pixels: drawing, fills, outlines, blending
//! - [`shape`] vector shapes: SVG paths, drawn at any size
//! - [`doc`] the document: layers, frames, clips, every command, undo
//! - [`parts`] parts with a joint: arms that turn and keep their place
//! - [`alive`] parts that bend, drawings that change, what swings after
//! - [`pen`] lines whose width changes along their way
//! - [`stage`] one frame laid together: layers inside others, shadows
//! - [`tiles`] tilesets: seams, 16-way auto-tiles, maps
//! - [`sheet`] sprite sheets, PNG and SVG files, numbers about a picture

pub mod alive;
pub mod args;
pub mod doc;
pub mod parts;
pub mod pen;
pub mod pic;
pub mod shape;
pub mod sheet;
pub mod stage;
pub mod tiles;

pub use args::{COMMANDS, Kind, Param, Spec};
pub use doc::{Clip, DrawDoc, Loader, Medium, Reference, Wanted};
pub use parts::{Map, Part, Placed, Pose};
pub use pic::{Colour, Pic};

/// What a draw list's file name ends in.
pub const SUFFIX: &str = ".draw.txt";

/// Is this a picture made of commands?
pub fn is_draw_file(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > SUFFIX.len() && n.to_ascii_lowercase().ends_with(SUFFIX))
}
