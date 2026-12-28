//! What is wanted: which files of a video, how large, how good and where to.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_geom::CommandError;
use bhippi_video::doc::{Kind, Place, Video};
use bhippi_video::seen::same_shape;
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::stream::Codec;
use crate::reader::trouble;

/// Sides of a picture, in pixels.
pub const SIDES: [u32; 2] = [16, 8192];
/// The longer side of a GIF, and how many pictures a second it has at most.
pub const GIF: (u32, u32) = (640, 15);
/// The same for a WebP that moves, which is a tenth as large.
pub const WEBP: (u32, u32) = (1280, 30);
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
    /// For single pictures it is a folder.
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
        let Some((long, _)) = self.format.most() else { return self.size };
        let most = match self.quality {
            Quality::Small => long * 9 / 16,
            Quality::Good => long * 3 / 4,
            _ => long,
        };
        smaller(self.size, most)
    }

    /// How many pictures a second it really gets.
    pub fn rated(&self, video: Rate) -> Rate {
        let own = self.rate.and_then(|[num, den]| Rate::new(num, den)).unwrap_or(video);
        if self.format == Format::Mpg {
            return television(own);
        }
        let most = self.format.most().and_then(|(_, most)| Rate::new(most, 1));
        most.filter(|m| m.per_second() < own.per_second()).unwrap_or(own)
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
        if self.format == Format::Dnxhr && (w < 256 || h < 120) {
            let message = format!("{w} × {h} is too small for {}.", self.format.name());
            return no("bad_size", message, "It takes 256 × 120 and more.");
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

/// MPEG-2 only knows the rates of television: the closest one, or the next
/// faster one, so that no picture is lost.
fn television(rate: Rate) -> Rate {
    let all = [(24_000, 1_001), (24, 1), (25, 1), (30_000, 1_001), (30, 1), (50, 1)];
    let all = all.into_iter().chain([(60_000, 1_001), (60, 1)]);
    let mut all = all.filter_map(|(num, den)| Rate::new(num, den));
    let enough = |r: &Rate| r.per_second() > rate.per_second() - 1e-6;
    all.find(enough).or_else(|| Rate::new(60, 1)).unwrap_or(rate)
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
    /// H.264 and AAC in Apple's kind of file.
    Mov,
    /// The same in Matroska.
    Mkv,
    /// The same as television sends it.
    Ts,
    /// The same in Flash's kind of file.
    Flv,
    /// MPEG-4 and MP3, for older players.
    Avi,
    /// For older programs on Windows.
    Wmv,
    /// MPEG-2, as on a DVD.
    Mpg,
    /// For websites.
    Webm,
    /// For other editors, very large.
    ProRes,
    /// The same as Avid wants it.
    Dnxhr,
    /// Nothing is lost: FFV1 and FLAC in Matroska.
    Lossless,
    Gif,
    /// A WebP that moves: as a GIF, in all colours.
    Webp,
    /// A PNG that moves: nothing is lost.
    Apng,
    /// Every picture as a file, in a folder.
    Png,
    /// The same as JPEGs.
    Jpeg,
    /// Only the sound, 24 bits a sample.
    Wav,
    /// Only the sound, 16 bits a sample.
    Wav16,
    /// Only the sound, small.
    M4a,
    Mp3,
    /// AAC with nothing around it.
    Aac,
    Flac,
    /// Vorbis.
    Ogg,
    Opus,
    /// Apple's WAV, 24 bits a sample.
    Aiff,
    Wma,
}

impl Format {
    /// Films, pictures, sounds; the usual ones first.
    pub const ALL: [Self; 29] = [
        Self::H264,
        Self::Hevc,
        Self::Av1,
        Self::Mov,
        Self::Mkv,
        Self::Avi,
        Self::Webm,
        Self::Wmv,
        Self::Mpg,
        Self::Ts,
        Self::Flv,
        Self::ProRes,
        Self::Dnxhr,
        Self::Lossless,
        Self::Gif,
        Self::Webp,
        Self::Apng,
        Self::Png,
        Self::Jpeg,
        Self::Mp3,
        Self::Wav,
        Self::Wav16,
        Self::M4a,
        Self::Aac,
        Self::Flac,
        Self::Ogg,
        Self::Opus,
        Self::Aiff,
        Self::Wma,
    ];

    /// What it is called where its name has to be typed.
    pub fn word(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Av1 => "av1",
            Self::Mov => "mov",
            Self::Mkv => "mkv",
            Self::Ts => "ts",
            Self::Flv => "flv",
            Self::Avi => "avi",
            Self::Wmv => "wmv",
            Self::Mpg => "mpg",
            Self::Webm => "webm",
            Self::ProRes => "prores",
            Self::Dnxhr => "dnxhr",
            Self::Lossless => "lossless",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Apng => "apng",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Wav => "wav",
            Self::Wav16 => "wav16",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Opus => "opus",
            Self::Aiff => "aiff",
            Self::Wma => "wma",
        }
    }

    /// The kind somebody means: `mp4`, `.mkv`, `jpeg`, `ProRes`.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('.').to_lowercase();
        let word = match &*text {
            "mp4" | "m4v" | "h.264" | "avc" => "h264",
            "h265" | "h.265" | "x265" => "hevc",
            "matroska" => "mkv",
            "quicktime" => "mov",
            "mpeg" | "mpeg2" | "mpeg-2" | "vob" => "mpg",
            "m2ts" | "mts" | "mpegts" => "ts",
            "vp9" => "webm",
            "dnxhd" => "dnxhr",
            "jpeg" => "jpg",
            "wave" => "wav",
            "vorbis" | "oga" => "ogg",
            "aif" => "aiff",
            other => other,
        };
        Self::ALL.into_iter().find(|f| f.word() == word)
    }

    /// What the name of such a file ends with; nothing for a folder.
    pub fn ending(self) -> &'static str {
        match self {
            Self::H264 | Self::Hevc | Self::Av1 => "mp4",
            Self::Mov | Self::ProRes | Self::Dnxhr => "mov",
            Self::Mkv | Self::Lossless => "mkv",
            Self::Ts => "ts",
            Self::Flv => "flv",
            Self::Avi => "avi",
            Self::Wmv => "wmv",
            Self::Mpg => "mpg",
            Self::Webm => "webm",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Apng => "png",
            Self::Png | Self::Jpeg => "",
            Self::Wav | Self::Wav16 => "wav",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Opus => "opus",
            Self::Aiff => "aiff",
            Self::Wma => "wma",
        }
    }

    /// As people know it.
    pub fn name(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
            Self::Mov => "MOV",
            Self::Mkv => "MKV",
            Self::Ts => "MPEG-TS",
            Self::Flv => "FLV",
            Self::Avi => "AVI",
            Self::Wmv => "WMV",
            Self::Mpg => "MPEG-2",
            Self::Webm => "WebM",
            Self::ProRes => "ProRes 422 HQ",
            Self::Dnxhr => "DNxHR HQ",
            Self::Lossless => "Lossless (FFV1)",
            Self::Gif => "GIF",
            Self::Webp => "WebP",
            Self::Apng => "Animated PNG",
            Self::Png => "PNG pictures",
            Self::Jpeg => "JPEG pictures",
            Self::Wav => "WAV, 24 bit",
            Self::Wav16 => "WAV, 16 bit",
            Self::M4a => "M4A",
            Self::Mp3 => "MP3",
            Self::Aac => "AAC",
            Self::Flac => "FLAC",
            Self::Ogg => "OGG",
            Self::Opus => "Opus",
            Self::Aiff => "AIFF",
            Self::Wma => "WMA",
        }
    }

    /// Nothing but sound.
    pub fn is_sound(self) -> bool {
        !self.has_picture()
    }

    pub fn has_picture(self) -> bool {
        use Format::*;
        !matches!(self, Wav | Wav16 | M4a | Mp3 | Aac | Flac | Ogg | Opus | Aiff | Wma)
    }

    pub fn has_sound(self) -> bool {
        !matches!(self, Self::Gif | Self::Webp | Self::Apng | Self::Png | Self::Jpeg)
    }

    /// It can be better or worse. All others keep everything, or have one way.
    pub fn has_quality(self) -> bool {
        use Format::*;
        !matches!(self, Png | Apng | ProRes | Lossless | Wav | Wav16 | Flac | Aiff)
    }

    /// It takes as many bits as it is told.
    pub(super) fn has_rate(self) -> bool {
        let steps = matches!(self, Self::Dnxhr | Self::Jpeg | Self::Gif | Self::Webp);
        self.has_quality() && !steps
    }

    /// Every picture is a file of its own, in a folder.
    pub fn is_folder(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg)
    }

    /// Those that play over and over in a page: how long their longer side is
    /// at most, and how many pictures a second they have.
    pub fn most(self) -> Option<(u32, u32)> {
        match self {
            Self::Gif | Self::Apng => Some(GIF),
            Self::Webp => Some(WEBP),
            _ => None,
        }
    }

    /// What packs its pictures, when an encoder of the system does it.
    pub(super) fn codec(self) -> Option<Codec> {
        match self {
            Self::H264 | Self::Mov | Self::Mkv | Self::Ts | Self::Flv => Some(Codec::H264),
            Self::Hevc => Some(Codec::Hevc),
            Self::Av1 => Some(Codec::Av1),
            _ => None,
        }
    }

    /// It is made as an MP4 first, and then put into this kind of file, as
    /// FFmpeg calls it. Nothing is packed again for that.
    pub(super) fn case(self) -> Option<&'static str> {
        match self {
            Self::Mov => Some("mov"),
            Self::Mkv => Some("matroska"),
            Self::Ts => Some("mpegts"),
            Self::Flv => Some("flv"),
            _ => None,
        }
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
        let webp = File::new("a.webp", [1920, 1080], Format::Webp);
        assert_eq!(webp.sized(), [960, 540]);
        assert_eq!(webp.rated(Rate::new(60, 1).unwrap()).parts(), (30, 1));
    }

    #[test]
    fn television_has_few_rates() {
        let rate = |text: &str| {
            File::new("a.mpg", [64, 64], Format::Mpg).rated(Rate::read(text).unwrap()).parts()
        };
        assert_eq!(["30", "29.97", "25"].map(rate), [(30, 1), (30_000, 1_001), (25, 1)]);
        // No picture is lost, unless there are more than anybody sees.
        assert_eq!(["12", "48", "120"].map(rate), [(24_000, 1_001), (50, 1), (60, 1)]);
    }

    #[test]
    fn every_kind_has_a_name_and_an_ending() {
        for f in Format::ALL {
            assert_eq!(f.ending().is_empty(), f.is_folder(), "{f:?}");
            assert!(!f.name().is_empty() && f.has_picture() != f.is_sound());
            assert!(f.has_picture() || f.has_sound(), "{f:?}");
            assert_eq!(f.case().is_some(), f.codec().is_some() && f.ending() != "mp4", "{f:?}");
            let known = Format::read(f.ending()).is_some_and(|o| o.ending() == f.ending());
            // One is a PNG that moves.
            assert!(known || f.is_folder() || f == Format::Apng, "{f:?}");
            assert_eq!(Format::ALL.iter().filter(|o| o.name() == f.name()).count(), 1);
            assert_eq!(Format::read(f.word()), Some(f));
        }
    }
}
