//! Films for the Video section (`docs/video-plan.md` §4, §7 to §9): what is in
//! a file, reading its pictures and its sound, small copies for editing,
//! putting everything together, writing the finished film. No UI.
//!
//! - [`ticks`]: time that holds every usual rate exactly;
//! - [`table`]: what MP4 and Matroska files say about themselves;
//! - [`picture`]: one picture, its colours, and making it smaller;
//! - [`jpeg`]: the pictures of editing copies;
//! - [`copy`]: the small copies themselves, thumbnails, sound and waves;
//! - [`reader`]: films, stills and GIFs, the exact picture at any time;
//! - [`sound`]: the sound of anything as 48 kHz stereo, in its place.

pub mod copy;
pub mod jpeg;
pub mod picture;
mod pool;
pub mod reader;
pub mod sound;
pub mod table;
pub mod ticks;
mod wide;
