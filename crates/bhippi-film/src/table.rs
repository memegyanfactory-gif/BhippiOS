//! What a film file says about itself, read here: when each picture is shown,
//! which ones can be read by themselves, which way up it is held.
//!
//! Windows' reader mostly leaves out the edit list of an MP4, the note that
//! says "begin two pictures later". Without it, pictures come late against
//! the sound. Here it is read, and the reader puts its times right with
//! [`Video::first`].

mod boxes;
mod matroska;

use std::io::BufReader;
use std::path::Path;

/// What the file says about its picture and its sound.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub video: Option<Video>,
    pub sound: Option<Sound>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Video {
    /// `avc1`, `hvc1`, `av01`…
    pub codec: String,
    /// As stored.
    pub size: [u32; 2],
    /// How wide a stored pixel is shown: 1 for square ones.
    pub stretch: f64,
    /// Quarter turns clockwise to hold it upright.
    pub turn: u8,
    /// Mirrored, before it is turned.
    pub flip: bool,
    /// Parts of it can be seen through.
    pub clear: bool,
    /// Bits for each colour, when the file says so.
    pub bits: Option<u8>,
    pub colour: Option<Colour>,
    /// When each picture is shown, in order, from the start of the film.
    pub times: Vec<i64>,
    /// All of them are listed. Large Matroska files have no such list, and
    /// going through one would take too long: then these are the first ones.
    pub whole: bool,
    /// Which of them can be read without the ones before.
    pub keys: Vec<u32>,
    /// Where the last picture ends.
    pub end: i64,
    /// Where the very first picture in the file would be. It lies before the
    /// beginning when a film was cut without writing it again.
    pub first: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    pub codec: String,
    pub rate: u32,
    pub channels: u32,
    /// Where the very first sample in the file would be. Most encoders put a
    /// few before the beginning, which are not to be heard.
    pub first: i64,
    /// How much of it is not to be heard, where that is written apart from
    /// the times (Matroska, and Opus in MP4).
    pub delay: i64,
    pub end: i64,
}

/// The numbers of `colr`: primaries, transfer, matrix (ITU-T H.273).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colour {
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub full: bool,
}

/// Reads the tables. None when it is neither MP4 nor Matroska.
pub fn read(path: &Path) -> std::io::Result<Option<Table>> {
    let file = std::fs::File::open(path)?;
    let end = file.metadata()?.len();
    let mut file = BufReader::new(file);
    match boxes::scan(&mut file, end)? {
        Some(t) => Ok(Some(t)),
        None => matroska::scan(&mut file, end, Some(matroska::PATIENCE)),
    }
}
