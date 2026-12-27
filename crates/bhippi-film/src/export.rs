//! Finished films: MP4, GIF, pictures and sound from a video as it is now,
//! in any size and shape, always from the originals.

mod aac;
mod belt;
mod check;
mod coder;
mod count;
mod cut;
mod film;
mod gate;
mod gif;
mod hear;
mod known;
mod loud;
mod make;
mod mp4;
mod names;
mod nv12;
mod order;
mod other;
mod pieces;
mod png;
mod run;
mod stop;
mod stream;
mod voice;
mod wave;
mod weight;
mod words;

pub use count::Now;
pub use gate::Gate;
pub use names::name;
pub use order::{File, Format, Order, Quality, ROOM, SIDES, Subtitles};
pub use run::{Done, Ended, make};
pub use weight::weigh;

#[cfg(test)]
mod tests;
