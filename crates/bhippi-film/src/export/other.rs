//! Kinds of files only FFmpeg can write, for whoever has it. It stays a
//! program of its own: the pictures go in through a pipe, the sound as a
//! file.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use bhippi_geom::CommandError;
use bhippi_video::time::Rate;

use super::belt::{Drawn, Form};
use super::hear::stopped;
use super::weight::Bits;
use super::{Format, Quality};
use crate::reader::{command, input, trouble};

/// How FFmpeg is told to make one kind.
struct Recipe {
    /// Its parts for pictures and sound: without them it cannot.
    needs: &'static [&'static str],
    picture: Vec<String>,
    sound: Vec<String>,
    /// What it calls the kind of file.
    kind: &'static str,
    /// It gets every colour as it is, not halved.
    whole: bool,
}

/// A player on the internet can begin before all of it is there.
const FAST: &str = "-movflags +faststart";

/// Puts a finished film into another kind of file, as [`Format::case`] calls
/// it. Nothing of it is packed again. Ends early when `stop` says so.
pub fn cased(
    from: &Path,
    to: &Path,
    case: &str,
    stop: &dyn Fn() -> bool,
) -> Result<(), CommandError> {
    let mut run = command("ffmpeg", to)?;
    run.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y", "-i"]).arg(input(from));
    run.args(["-map", "0", "-c", "copy", "-map_metadata", "-1"]);
    if case == "mov" {
        run.args(words(FAST));
    }
    run.args(["-f", case]).arg(input(to));
    run.stdout(Stdio::null()).stderr(Stdio::piped());
    Pipe::begin(run, to, case_name(case), false)?.end(stop)
}

fn case_name(case: &str) -> &'static str {
    Format::ALL.into_iter().find(|f| f.case() == Some(case)).map_or("the film", Format::name)
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

fn recipe(format: Format, quality: Quality, bits: Bits) -> Option<Recipe> {
    let (b, s) = (bits.picture, bits.sound);
    let r = |needs, picture: &str, sound: &str, kind, whole| {
        let (picture, sound) = (words(picture), words(sound));
        Some(Recipe { needs, picture, sound, kind, whole })
    };
    let half = "-pix_fmt yuv420p";
    // How much more an older codec needs for the same.
    let more = |k: f64| (f64::from(b) * k).min(400e6) as u32;
    let step = match quality {
        Quality::Small => 0,
        Quality::Good => 1,
        _ => 2,
    };
    match format {
        // For a system that has no encoder of its own.
        Format::H264 | Format::Mov | Format::Mkv | Format::Ts | Format::Flv => {
            let fast = if matches!(format, Format::H264 | Format::Mov) { FAST } else { "" };
            r(
                &["libx264", "aac"],
                &format!("-c:v libx264 -preset medium -b:v {b} {half} {fast}"),
                &format!("-c:a aac -b:a {s}"),
                format.case().unwrap_or("mp4"),
                false,
            )
        }
        Format::M4a => {
            let sound = format!("-c:a aac -b:a {s} {FAST}");
            r(&["aac"], "", &sound, "ipod", false)
        }
        Format::Hevc => r(
            &["libx265", "aac"],
            &format!("-c:v libx265 -preset medium -b:v {b} -tag:v hvc1 {half} {FAST}"),
            &format!("-c:a aac -b:a {s}"),
            "mp4",
            false,
        ),
        Format::Av1 => r(
            &["libsvtav1", "aac"],
            &format!("-c:v libsvtav1 -preset 7 -b:v {b} {half} {FAST}"),
            &format!("-c:a aac -b:a {s}"),
            "mp4",
            false,
        ),
        Format::Webm => r(
            &["libvpx-vp9", "libopus"],
            &format!("-c:v libvpx-vp9 -b:v {b} -deadline good -cpu-used 4 -row-mt 1 {half}"),
            &format!("-c:a libopus -b:a {s}"),
            "webm",
            false,
        ),
        Format::ProRes => {
            // 3 is HQ, 2 the usual one.
            let step = if quality == Quality::Small { 2 } else { 3 };
            let picture =
                format!("-c:v prores_ks -profile:v {step} -vendor apl0 -pix_fmt yuv422p10le");
            r(&["prores_ks"], &picture, "-c:a pcm_s24le", "mov", true)
        }
        Format::Avi => r(
            &["mpeg4", "libmp3lame"],
            &format!("-c:v mpeg4 -vtag xvid -b:v {} -bf 0 -g 60 {half}", more(1.7)),
            &format!("-c:a libmp3lame -b:a {s}"),
            "avi",
            false,
        ),
        Format::Wmv => r(
            &["wmv2", "wmav2"],
            &format!("-c:v wmv2 -b:v {} -g 60 {half}", more(2.0)),
            &format!("-c:a wmav2 -b:a {s}"),
            "asf",
            false,
        ),
        Format::Mpg => {
            let b = more(2.0);
            let most = u64::from(b) * 3 / 2;
            let picture =
                format!("-c:v mpeg2video -b:v {b} -maxrate {most} -bufsize {most} {half}");
            r(&["mpeg2video", "mp2"], &picture, "-c:a mp2 -b:a 256k", "vob", false)
        }
        Format::Dnxhr => {
            let kind = ["dnxhr_lb", "dnxhr_sq", "dnxhr_hq"][step];
            let picture = format!("-c:v dnxhd -profile:v {kind} -pix_fmt yuv422p");
            r(&["dnxhd"], &picture, "-c:a pcm_s24le", "mov", true)
        }
        Format::Webp => {
            let good = [60, 78, 92][step];
            let picture = format!("-c:v libwebp_anim -quality {good} -loop 0 -pix_fmt yuv420p");
            r(&["libwebp_anim"], &picture, "", "webp", true)
        }
        Format::Apng => r(&["apng"], "-c:v apng -plays 0 -pix_fmt rgb24", "", "apng", true),
        Format::Aac => r(&["aac"], "", &format!("-c:a aac -b:a {s}"), "adts", false),
        Format::Ogg => r(&["libvorbis"], "", &format!("-c:a libvorbis -b:a {s}"), "ogg", false),
        Format::Opus => r(&["libopus"], "", &format!("-c:a libopus -b:a {s}"), "opus", false),
        Format::Aiff => r(&["pcm_s24be"], "", "-c:a pcm_s24be", "aiff", false),
        Format::Wma => r(&["wmav2"], "", &format!("-c:a wmav2 -b:a {s}"), "asf", false),
        Format::Lossless => {
            r(&["ffv1", "flac"], "-c:v ffv1 -level 3 -pix_fmt bgr0", "-c:a flac", "matroska", true)
        }
        Format::Mp3 => {
            let s = if quality == Quality::Best { 320_000 } else { s };
            r(&["libmp3lame"], "", &format!("-c:a libmp3lame -b:a {s}"), "mp3", false)
        }
        Format::Flac => r(&["flac"], "", "-c:a flac", "flac", false),
        _ => None,
    }
}

/// Which of these kinds it can make here. None: there is no FFmpeg.
pub fn kinds() -> Option<Vec<Format>> {
    let mut ask = command("ffmpeg", Path::new("FFmpeg")).ok()?;
    let said = ask.args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).output().ok()?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    let has: Vec<&str> = said.lines().filter_map(|l| l.split_whitespace().nth(1)).collect();
    let bits = Bits { picture: 1, sound: 1 };
    let can = |f: &Format| {
        let recipe = recipe(*f, Quality::Good, bits);
        recipe.is_some_and(|r| r.needs.iter().all(|n| has.contains(n)))
    };
    Some(Format::ALL.into_iter().filter(can).collect())
}

/// What it needs of a drawn picture.
pub fn form(format: Format) -> Form {
    let bits = Bits { picture: 1, sound: 1 };
    let whole = recipe(format, Quality::Good, bits).is_some_and(|r| r.whole);
    if whole { Form::Sheet } else { Form::Nv12([0, 0]) }
}

/// FFmpeg at work. It ends with this, whether it is done or not.
pub struct Pipe {
    child: Child,
    to: Option<ChildStdin>,
    said: Option<JoinHandle<String>>,
    name: &'static str,
}

/// What it is told besides the kind of the file.
pub struct Wanted<'a> {
    pub format: Format,
    pub quality: Quality,
    pub bits: Bits,
    pub size: [u32; 2],
    pub rate: Rate,
    /// A WAV file.
    pub sound: Option<&'a Path>,
}

impl Pipe {
    /// Writes to `to`, which may be there already and be empty.
    pub fn new(w: &Wanted, to: &Path) -> Result<Self, CommandError> {
        let named = |m: String| trouble("cannot_write", to, m, "");
        let recipe = recipe(w.format, w.quality, w.bits)
            .ok_or_else(|| named(format!("{} is not made by FFmpeg.", w.format.name())))?;
        let mut run = command("ffmpeg", to)?;
        run.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"]);
        let seen = w.format.has_picture();
        let sound = w.sound.filter(|_| !recipe.sound.is_empty());
        const COLOURS: &str =
            "-color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709";
        if seen {
            let (num, den) = w.rate.parts();
            let [wide, high] = w.size;
            run.args([
                "-f",
                "rawvideo",
                "-pixel_format",
                if recipe.whole { "bgra" } else { "nv12" },
            ]);
            run.args(["-video_size", &format!("{wide}x{high}")]);
            run.args(["-framerate", &format!("{num}/{den}")]);
            if !recipe.whole {
                run.args(words(COLOURS));
            }
            run.args(["-i", "pipe:0"]);
        }
        if let Some(sound) = sound {
            run.arg("-i").arg(input(sound));
        }
        // What is said from here on is about the file it makes.
        if seen {
            run.args(["-map", "0:v"]);
            if recipe.whole && w.format != Format::Lossless {
                run.args(["-vf", "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd"]);
            }
            run.args(&recipe.picture);
            if w.format != Format::Lossless {
                run.args(words(COLOURS));
            }
        }
        if sound.is_some() {
            run.args(["-map", if seen { "1:a" } else { "0:a" }]);
            run.args(&recipe.sound);
        }
        run.args(["-map_metadata", "-1"]);
        run.args(["-f", recipe.kind]).arg(input(to));
        run.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        Self::begin(run, to, w.format.name(), seen)
    }

    /// `seen`: it gets pictures.
    fn begin(
        mut run: Command,
        to: &Path,
        name: &'static str,
        seen: bool,
    ) -> Result<Self, CommandError> {
        let named = |m: String| trouble("cannot_write", to, m, "");
        let mut child = run.spawn().map_err(|e| named(format!("FFmpeg does not start: {e}.")))?;
        let listen = child.stderr.take().map(|from| {
            std::thread::spawn(move || {
                // The last thing it says is mostly why.
                BufReader::new(from).lines().map_while(Result::ok).last().unwrap_or_default()
            })
        });
        let to = child.stdin.take().filter(|_| seen);
        Ok(Self { child, to, said: listen, name })
    }

    /// The next picture.
    pub fn give(&mut self, picture: &Drawn) -> Result<(), CommandError> {
        let here;
        let bytes: &[u8] = match picture {
            Drawn::Nv12(p) => {
                here =
                    p.here().map_err(|e| trouble("cannot_write", Path::new(self.name), e, ""))?;
                &here.all
            }
            Drawn::Sheet(s) => &s.bgra,
            Drawn::File(_) => &[],
        };
        let gone = self.to.as_mut().is_none_or(|to| to.write_all(bytes).is_err());
        if gone { Err(self.why()) } else { Ok(()) }
    }

    /// Nothing more comes: waits until the file is written, or until `stop`
    /// says that nobody needs it.
    pub fn end(mut self, stop: &dyn Fn() -> bool) -> Result<(), CommandError> {
        self.to = None;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(None) if stop() => return Err(stopped()),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                _ => return Err(self.why()),
            }
        }
    }

    fn why(&mut self) -> CommandError {
        self.to = None;
        let _ = self.child.wait();
        let said = self.said.take().and_then(|s| s.join().ok()).unwrap_or_default();
        let message = format!("FFmpeg could not write it: {}", said.trim());
        trouble("cannot_write", Path::new(self.name), message, "Try another kind of file.")
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.to = None;
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
