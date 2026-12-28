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
//! - [`sound`]: the sound of anything as 48 kHz stereo, in its place;
//! - [`draw`]: puts together what is seen at a moment of a video;
//! - [`mix`]: adds up what is heard of it;
//! - [`stock`]: the files a video is made of, opened once;
//! - [`play`]: plays a film, the sound leading and the pictures with it;
//! - [`talk`]: what a window and its player say to each other;
//! - [`work`]: looks and copies made in the background;
//! - [`export`]: finished films, made in the background as well;
//! - [`found`]: which files are films and videos, and where they lie;
//! - [`glance`]: moments of a video and what is heard in it, for agents;
//! - [`live`]: what agents ask of a video that is open;
//! - [`host`]: the other process, started, kept alive and spoken to.

#[cfg(windows)]
mod card;
pub mod copy;
pub mod draw;
pub mod export;
pub mod found;
pub mod glance;
pub mod host;
pub mod jpeg;
mod kept;
pub mod live;
pub mod mix;
pub mod picture;
pub mod play;
mod pool;
pub mod reader;
pub mod sound;
pub mod stock;
pub mod store;
pub mod study;
pub mod table;
pub mod talk;
mod team;
pub mod ticks;
mod wide;
pub mod work;
