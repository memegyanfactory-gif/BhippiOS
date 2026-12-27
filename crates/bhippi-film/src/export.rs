//! Finished films: MP4, GIF, pictures and sound from a video as it is now,
//! in any size and shape, always from the originals.

mod aac;
mod belt;
mod check;
mod coder;
mod count;
mod cut;
mod gate;
mod gif;
mod hear;
mod known;
mod loud;
mod mp4;
mod names;
mod nv12;
mod order;
mod other;
mod pieces;
mod png;
mod stream;
mod wave;
mod weight;
mod words;

pub use names::name;
pub use order::{File, Format, Order, Quality, ROOM, SIDES, Subtitles};
pub use weight::weigh;

#[cfg(test)]
mod tests;
