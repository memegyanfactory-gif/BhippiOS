//! What is wanted: which files of a video, how large, how good and where to.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_geom::CommandError;
use bhippi_video::doc::{Kind, Place, Video};
use bhippi_video::seen::same_shape;
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use crate::reader::trouble;

/// Sides of a picture, in pixels.
pub const SIDES: [u32; 2] = [16, 8192];
/// The longer side of a GIF, and how many pictures a second it has at most.
pub const GIF: (u32, u32) = (640, 15);
/// Finished pieces may take so many bytes, unless an order says otherwise.
pub const ROOM: u64 = 2_000_000_000;

/// Files of one video, made in one go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    /// What the video's file says now. Later changes do not count.
    pub text: String,
    /// Where the paths in it begin.
    pub base: PathBuf,
    /// The project's cache for videos (`.bhippi/cache/video`). Finished
    /// pieces are kept there, and sounds that were read before are taken from
    /// it.
    pub cache: PathBuf,
    /// The bytes finished pieces may take there. The oldest go first.
    #[serde(default = "room")]
    pub room: u64,
    /// The chips of the graphics card may be used: the one that packs films,
    /// and for large ones the one that unpacks them.
    #[serde(default = "yes")]
    pub chip: bool,
    pub files: Vec<File>,
}

fn room() -> u64 {
    ROOM
}

fn yes() -> bool {
    true
}

impl Order {
    /// A video as it is now, whose sources lie in `base`.
    pub fn new(video: &Video, base: &Path, cache: &Path, files: Vec<File>) -> Self {
        Self {
            text: bhippi_video::file::write(video),
            base: base.into(),
            cache: cache.into(),
            room: ROOM,
            chip: true,
            files,
        }
    }
}

/// One file that is wanted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct File {
    /// Where to. A name that is taken gets a number: nothing is written over.
    /// For [`Format::Png`] it is a folder.
    pub to: PathBuf,
    /// Even numbers from 16 to 8192. In another shape than the video's every
    /// clip keeps its focus point in view, as `frame_to` does it. Of no
    /// meaning for sounds.
    pub size: [u32; 2],
    /// Pictures a second as a fraction (`[30000, 1001]`). None: as the video.
    #[serde(default)]
    pub rate: Option<[u32; 2]>,
    pub format: Format,
    #[serde(default)]
    pub quality: Quality,
    #[serde(default)]
    pub subtitles: Subtitles,
    /// How loud all of it is to be, in LUFS (-14 for most sites), with no peak
    /// above -1 dB. None: as it is.
    #[serde(default)]
    pub loudness: Option<f64>,
    /// Only from this picture of the video up to that one. None: all of the
    /// main timeline.
    #[serde(default)]
    pub part: Option<[i64; 2]>,
}

impl File {
    /// As good as usual, subtitles in the picture, all of the video.
    pub fn new(to: impl Into<PathBuf>, size: [u32; 2], format: Format) -> Self {
        Self {
            to: to.into(),
            size,
            rate: None,
            format,
            quality: Quality::default(),
            subtitles: Subtitles::default(),
            loudness: None,
            part: None,
        }
    }

    /// The size it really gets: GIFs end at 640.
    pub fn sized(&self) -> [u32; 2] {
        if self.format != Format::Gif {
            return self.size;
        }
        let most = match self.quality {
            Quality::Small => GIF.0 * 9 / 16,
            Quality::Good => GIF.0 * 3 / 4,
            _ => GIF.0,
        };
        smaller(self.size, most)
    }

    /// How many pictures a second it really gets.
    pub fn rated(&self, video: Rate) -> Rate {
        let own = self.rate.and_then(|[num, den]| Rate::new(num, den)).unwrap_or(video);
        let most = Rate::new(GIF.1, 1).filter(|m| m.per_second() < own.per_second());
        most.filter(|_| self.format == Format::Gif).unwrap_or(own)
    }

    /// What is wrong with it, said before anything begins.
    pub(super) fn check(&self, video: &Video) -> Result<(), CommandError> {
        let no = |code, message: String, fix: &str| Err(trouble(code, &self.to, message, fix));
        let [w, h] = self.size;
        let fits = |n: u32| (SIDES[0]..=SIDES[1]).contains(&n) && n.is_multiple_of(2);
        if self.format.has_picture() && !(fits(w) && fits(h)) {
            let message = format!("{w} × {h} is not a size a video can have.");
            return no("bad_size", message, "Both sides are even, from 16 to 8192.");
        }
        if let Some([num, den]) = self.rate
            && Rate::new(num, den).is_none()
        {
            let message = format!("{num}/{den} pictures a second do not work.");
            return no("bad_rate", message, "From 1 to 240 pictures a second.");
        }
        match self.quality {
            Quality::Rate(0) => {
                return no("bad_quality", "0 bits a second hold nothing.".into(), "Try 8000.");
            }
            Quality::Under(mb) if !(mb > 0.0 && mb.is_finite()) => {
                return no("bad_quality", format!("{mb} MB hold nothing."), "Try 25.");
            }
            _ => {}
        }
        let end = video.main.end();
        let [from, to] = self.part.unwrap_or([0, end]);
        if end == 0 {
            let fix = "Put a clip on the timeline first.";
            return no("empty", "The timeline is empty.".into(), fix);
        }
        if from < 0 || to > end || from >= to {
            let message = format!("There is nothing from picture {from} to {to} of {end}.");
            return no("bad_part", message, "Choose a part inside the video.");
        }
        if self.to.file_name().is_none() {
            return no("bad_name", "The file needs a name.".into(), "Such as trailer.mp4.");
        }
        Ok(())
    }
}

/// How the files of an export shall be, whatever their size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    pub quality: Quality,
    pub format: Format,
    /// None: as many pictures a second as the video has.
    pub rate: Option<[u32; 2]>,
    pub subtitles: Subtitles,
    /// In LUFS. None: as the video says.
    pub loudness: Option<f64>,
    /// Only from this picture up to that one.
    #[serde(skip)]
    pub part: Option<[i64; 2]>,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            quality: Quality::Good,
            format: Format::H264,
            rate: None,
            subtitles: Subtitles::Picture,
            loudness: None,
            part: None,
        }
    }
}

impl Wish {
    /// One file, in this size.
    pub fn file(&self, video: &Video, size: [u32; 2], to: PathBuf) -> File {
        let mut file = File::new(to, size, self.format);
        (file.quality, file.rate) = (self.quality, self.rate);
        (file.subtitles, file.part) = (self.subtitles, self.part);
        file.loudness = self.loudness.or(video.loudness);
        file
    }
}

/// No longer than `most` on its longer side, and even.
fn smaller(size: [u32; 2], most: u32) -> [u32; 2] {
    let long = size[0].max(size[1]).max(1);
    if long <= most {
        return size;
    }
    let k = f64::from(most) / f64::from(long);
    size.map(|n| ((f64::from(n) * k / 2.0).round() as u32 * 2).max(2))
}

/// The kinds of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// MP4 with H.264 and AAC: plays everywhere.
    H264,
    /// MP4 with HEVC and AAC: as good at two thirds of the size.
    Hevc,
    /// MP4 with AV1 and AAC: smaller still, for newer devices.
    Av1,
    Gif,
    /// Every picture as a file, in a folder.
    Png,
    /// Only the sound, 24 bits a sample.
    Wav,
    /// Only the sound, 16 bits a sample.
    Wav16,
    /// Only the sound, small.
    M4a,
    /// For other editors, very large.
    ProRes,
    /// For websites.
    Webm,
    /// Nothing is lost: FFV1 and FLAC in Matroska.
    Lossless,
    Mp3,
    Flac,
}

impl Format {
    pub const ALL: [Self; 13] = [
        Self::H264,
        Self::Hevc,
        Self::Av1,
        Self::Gif,
        Self::Png,
        Self::Wav,
        Self::Wav16,
        Self::M4a,
        Self::ProRes,
        Self::Webm,
        Self::Lossless,
        Self::Mp3,
        Self::Flac,
    ];

    /// What the name of such a file ends with; nothing for a folder.
    pub fn ending(self) -> &'static str {
        match self {
            Self::H264 | Self::Hevc | Self::Av1 => "mp4",
            Self::Gif => "gif",
            Self::Png => "",
            Self::Wav | Self::Wav16 => "wav",
            Self::M4a => "m4a",
            Self::ProRes => "mov",
            Self::Webm => "webm",
            Self::Lossless => "mkv",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
        }
    }

    /// As people know it.
    pub fn name(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
            Self::Gif => "GIF",
            Self::Png => "PNG pictures",
            Self::Wav => "WAV, 24 bit",
            Self::Wav16 => "WAV, 16 bit",
            Self::M4a => "M4A",
            Self::ProRes => "ProRes 422 HQ",
            Self::Webm => "WebM",
            Self::Lossless => "Lossless (FFV1)",
            Self::Mp3 => "MP3",
            Self::Flac => "FLAC",
        }
    }

    pub fn has_picture(self) -> bool {
        !matches!(self, Self::Wav | Self::Wav16 | Self::M4a | Self::Mp3 | Self::Flac)
    }

    pub fn has_sound(self) -> bool {
        !matches!(self, Self::Gif | Self::Png)
    }
}

/// How good, or how large.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Small,
    #[default]
    Good,
    Best,
    /// So many thousand bits a second for the pictures, or for the sound when
    /// there is nothing else.
    Rate(u32),
    /// The whole file no larger than so many megabytes (1,000,000 bytes).
    Under(f64),
}

/// What becomes of the subtitles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subtitles {
    /// They are part of the picture.
    #[default]
    Picture,
    /// A file `.srt` beside the video.
    Beside,
    None,
}

/// The video as this file shows it: in its shape, with or without subtitles.
pub(super) fn shaped(video: &Arc<Video>, file: &File) -> Arc<Video> {
    let mut v = Video::clone(video);
    if !same_shape(video.size, file.size) {
        // The same as the command `frame_to`: every clip keeps its focus.
        let tall = |s: [u32; 2]| s[0] < s[1];
        v.size = file.size;
        if tall(v.size) && !tall(video.size) && v.subtitles == "clean" {
            v.subtitles = "big".into();
        }
    }
    if file.subtitles != Subtitles::Picture {
        let quiet = |p: &mut Place| {
            for t in p.tracks.iter_mut().filter(|t| t.id.kind == Kind::Subtitles) {
                Arc::make_mut(t).head.hidden = true;
            }
        };
        quiet(&mut v.main);
        v.comps.iter_mut().for_each(|c| quiet(&mut Arc::make_mut(c).place));
    }
    Arc::new(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_comes_back_from_its_text() {
        let mut file = File::new("out/trailer 9x16.mp4", [1080, 1920], Format::Hevc);
        file.quality = Quality::Under(25.0);
        file.rate = Some([30_000, 1_001]);
        file.part = Some([10, 90]);
        file.loudness = Some(-14.0);
        let gif = File::new("a.gif", [640, 360], Format::Gif);
        let video = Video::new("t", [1920, 1080], Rate::USUAL);
        let order = Order::new(&video, Path::new("base"), Path::new("cache"), vec![file, gif]);
        let text = serde_json::to_string(&order).unwrap();
        assert_eq!(serde_json::from_str::<Order>(&text).unwrap(), order);
        // Only what is needed has to be said.
        let short = r#"{"text": "", "base": "b", "cache": "c",
            "files": [{"to": "a.mp4", "size": [16, 16], "format": "h264"}]}"#;
        let short: Order = serde_json::from_str(short).unwrap();
        assert_eq!((short.chip, short.room, short.files[0].quality), (true, ROOM, Quality::Good));
        for f in Format::ALL {
            let text = serde_json::to_string(&f).unwrap();
            assert_eq!(serde_json::from_str::<Format>(&text).unwrap(), f);
        }
    }

    #[test]
    fn a_gif_ends_at_its_size() {
        let of = |size, quality| {
            let mut f = File::new("a.gif", size, Format::Gif);
            f.quality = quality;
            f.sized()
        };
        assert_eq!(of([1920, 1080], Quality::Best), [640, 360]);
        assert_eq!(of([1080, 1920], Quality::Good), [270, 480]);
        assert_eq!(of([1080, 1080], Quality::Small), [360, 360]);
        assert_eq!(of([320, 200], Quality::Best), [320, 200]);
        assert_eq!(of([8192, 16], Quality::Best), [640, 2]);
        let gif = File::new("a.gif", [64, 64], Format::Gif);
        assert_eq!(gif.rated(Rate::USUAL).parts(), (15, 1));
        assert_eq!(gif.rated(Rate::read("12.5").unwrap()).parts(), (25, 2));
        let film = File::new("a.mp4", [64, 64], Format::H264);
        assert_eq!(film.rated(Rate::USUAL).parts(), (30, 1));
    }
}
