//! Pictures in a row, from files or from a video, and the one guarded way in
//! which these tools run ffmpeg: only local files, only real video formats,
//! one thread, no window, and never for longer than allowed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bhippi_draw::Pic;

use crate::canvas::resized;
use crate::files::picture;
use crate::{Place, Problem};

/// ffmpeg, ready for its input. Playlists and scripts that name other files
/// are not opened: see [`ONLY_VIDEO`].
pub fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error"])
        .args(["-threads", "1", "-filter_threads", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// What ffmpeg may open; goes before `-i`.
pub const ONLY_VIDEO: [&str; 4] = [
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,gif",
];

/// Why ffmpeg did not finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    Missing,
    Failed,
    TooLong,
}

impl Stopped {
    pub fn problem(self, name: &str) -> Problem {
        match self {
            Self::Missing => Problem::new(
                "no_ffmpeg",
                "FFmpeg is not installed, or not on PATH, so videos cannot be opened.",
                "Give the frames as pictures, or ask the user to install FFmpeg.",
            ),
            Self::Failed => Problem::new(
                "bad_video",
                format!("FFmpeg could not read {name}."),
                "Check that it is a video, and the times asked for.",
            ),
            Self::TooLong => Problem::new(
                "too_long",
                format!("Reading {name} took too long and was stopped."),
                "Ask for a shorter part with from and to.",
            ),
        }
    }
}

/// Runs a command to its end, but not for longer than this.
pub fn run(cmd: &mut Command, most: Duration) -> Result<(), Stopped> {
    let mut child = cmd.spawn().map_err(|_| Stopped::Missing)?;
    let end = Instant::now() + most;
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => return Err(Stopped::Failed),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Stopped::TooLong);
            }
        }
    }
}

const LONGEST: Duration = Duration::from_secs(40);

/// Whether a file is opened as a video.
pub fn is_video(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        ".mp4", ".mov", ".m4v", ".webm", ".mkv", ".avi", ".mpg", ".mpeg", ".ts", ".flv", ".wmv",
        ".ogv", ".gif",
    ]
    .iter()
    .any(|e| name.ends_with(e))
}

/// Pictures in a row.
#[derive(Debug, Default)]
pub struct Row {
    /// Name or time of each, and the picture, no larger than asked for.
    pub frames: Vec<(String, Pic)>,
    /// The size they really have.
    pub size: [usize; 2],
    /// Pictures a second, when it is a video.
    pub fps: Option<f64>,
    /// Which picture of the file or folder the first is, from 1.
    pub first: usize,
    /// How many there are in the file or folder, when known.
    pub all: usize,
    /// One in so many is here.
    pub every: usize,
    /// These are single moments far apart, too far to say how things move.
    pub moments: bool,
}

/// What is read of a row.
#[derive(Debug, Clone, Copy)]
pub struct Want {
    /// Seconds of a video, numbers of pictures; None is the start and the end.
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// At most so many frames, evenly taken.
    pub most: usize,
    /// So many moments when a video is too long to go through.
    pub moments: usize,
    /// No side longer than this.
    pub long: f64,
}

/// Pixels that are decoded at most: about 40 seconds of full HD.
const DECODED: f64 = 2.6e9;

/// A picture no larger than `long` on its longest side.
pub fn small(p: &Pic, long: f64) -> Pic {
    let k = long / p.w.max(p.h) as f64;
    if k >= 1.0 {
        return p.clone();
    }
    let [w, h] = [p.w, p.h].map(|v| ((v as f64 * k).round() as usize).max(1));
    resized(p, [0.0, 0.0, p.w as f64, p.h as f64], w, h)
}

/// What a video says of itself: seconds, pictures a second, size.
fn about(path: &Path) -> Result<(f64, f64, [usize; 2]), Stopped> {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .args(["-nostdin", "-hide_banner"])
        .args(ONLY_VIDEO)
        .arg("-i")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|_| Stopped::Missing)?;
    let said = String::from_utf8_lossy(&out.stderr);
    let time = said.split("Duration: ").nth(1).and_then(|s| s.split(',').next()).unwrap_or("");
    let seconds =
        time.split(':').filter_map(|v| v.trim().parse::<f64>().ok()).fold(0.0, |a, v| a * 60.0 + v);
    let line = said.lines().find(|l| l.contains(" Video: ")).ok_or(Stopped::Failed)?;
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    let rate = |unit: &str| {
        parts
            .iter()
            .find_map(|p| p.strip_suffix(unit)?.trim().parse::<f64>().ok())
            .filter(|v| *v > 0.0)
    };
    let fps = rate(" fps").or_else(|| rate(" tbr")).unwrap_or(24.0);
    let size = parts.iter().find_map(|p| {
        let (w, h) = p.split_whitespace().next()?.split_once('x')?;
        Some([w.parse().ok()?, h.parse().ok()?])
    });
    Ok((seconds, fps, size.unwrap_or([0; 2])))
}

impl Row {
    /// Reads pictures or a part of a video.
    pub fn read(place: &Place, names: &[&str], want: Want) -> Result<Self, Problem> {
        match names {
            [] => Err(Problem::new(
                "bad_value",
                "There is nothing to look at.",
                "Give a video, a folder or pictures.",
            )),
            [one] if is_video(one) => Self::video(&place.read(one)?, one, want),
            _ => {
                let mut paths: Vec<PathBuf> = Vec::new();
                for n in names {
                    paths.extend(place.row(n)?);
                }
                Self::pictures(&paths, want)
            }
        }
    }

    fn pictures(paths: &[PathBuf], want: Want) -> Result<Self, Problem> {
        let Want { from, to, most, long, .. } = want;
        let all = paths.len();
        let first = from.map_or(1, |f| (f.round().max(1.0) as usize).min(all));
        let last = to.map_or(all, |t| (t.round().max(1.0) as usize).clamp(first, all));
        let part = &paths[first - 1..last];
        let every = part.len().div_ceil(most.max(1)).max(1);
        let mut out = Self { first, all, every, ..Self::default() };
        for path in part.iter().step_by(every) {
            let p = picture(path)?;
            if out.frames.is_empty() {
                out.size = [p.w, p.h];
            }
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            out.frames.push((name, small(&p, long)));
        }
        Ok(out)
    }

    fn video(path: &Path, name: &str, want: Want) -> Result<Self, Problem> {
        let Want { from, to, most, moments, long } = want;
        let problem = |s: Stopped| s.problem(name);
        let (seconds, fps, size) = about(path).map_err(problem)?;
        let from = from.unwrap_or(0.0).max(0.0);
        let to = to.unwrap_or(f64::MAX).min(if seconds > 0.0 { seconds } else { f64::MAX });
        if to <= from {
            return Err(Problem::new(
                "bad_value",
                format!("{name} is {seconds} seconds long; from {from} there is nothing."),
                "Give from and to in seconds, inside the video.",
            ));
        }
        let count = ((to - from).min(3600.0) * fps).round().max(1.0) as usize;
        let long = long as usize;
        let dir =
            tempfile::tempdir().map_err(|e| Problem::new("write_failed", e.to_string(), ""))?;
        let scale = format!(
            "scale='min({long},iw)':'min({long},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2"
        );
        let all = (seconds * fps).round() as usize;
        if count as f64 * (size[0] * size[1]) as f64 > DECODED && count > moments {
            // Too long to go through: single moments, each found on its own.
            let every = count / moments.max(1);
            let first = (from * fps).round() as usize + 1;
            let mut out =
                Self { size, fps: Some(fps), first, all, every, moments: true, ..Self::default() };
            let end = Instant::now() + LONGEST;
            for i in 0..moments {
                let at = from + (i * every) as f64 / fps;
                let mut cmd = ffmpeg();
                cmd.current_dir(dir.path()).args(ONLY_VIDEO);
                cmd.args(["-ss", &at.to_string()]).arg("-i").arg(path);
                cmd.args(["-map", "0:V:0", "-an", "-sn", "-dn", "-vf", &scale, "-frames:v", "1"]);
                let file = format!("{i}.bmp");
                cmd.args(["-threads", "1", "-c:v", "bmp", &file]);
                run(&mut cmd, end.saturating_duration_since(Instant::now())).map_err(problem)?;
                let file = dir.path().join(file);
                if file.exists() {
                    out.frames.push((format!("{at:.1} s"), picture(&file)?));
                }
            }
            return if out.frames.is_empty() { Err(problem(Stopped::Failed)) } else { Ok(out) };
        }
        let every = count.div_ceil(most.max(1)).max(1);
        let filter = format!("select=not(mod(n\\,{every})),{scale}");
        let mut cmd = ffmpeg();
        cmd.current_dir(dir.path()).args(ONLY_VIDEO);
        if from > 0.0 {
            cmd.args(["-ss", &from.to_string()]);
        }
        if to < f64::MAX {
            cmd.args(["-t", &(to - from).to_string()]);
        }
        cmd.arg("-i").arg(path);
        cmd.args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
        ]);
        cmd.args(["-frames:v", &most.to_string(), "-threads", "1", "-c:v", "bmp", "%05d.bmp"]);
        run(&mut cmd, LONGEST).map_err(problem)?;
        let mut out = Self {
            size,
            fps: Some(fps),
            first: (from * fps).round() as usize + 1,
            all,
            every,
            ..Self::default()
        };
        for i in 0..most {
            let file = dir.path().join(format!("{:05}.bmp", i + 1));
            if !file.exists() {
                break;
            }
            let at = from + (i * every) as f64 / fps;
            out.frames.push((format!("{at:.2} s"), picture(&file)?));
        }
        if out.frames.is_empty() {
            return Err(Stopped::Failed.problem(name));
        }
        if out.size == [0; 2] {
            out.size = [out.frames[0].1.w, out.frames[0].1.h];
        }
        Ok(out)
    }

    /// How a frame is named to the agent: its number among all, from 1.
    pub fn number(&self, i: usize) -> usize {
        self.first + i * self.every
    }
}

/// The frames of a film or a row of pictures, each at hand at any time.
pub struct Frames {
    from: From,
    pub size: [usize; 2],
    /// How many are at hand.
    pub count: usize,
    /// Which one of the film or folder the first is, from 1.
    pub first: usize,
    /// How many the film or folder has.
    pub all: usize,
    pub fps: Option<f64>,
}

enum From {
    Files(Vec<PathBuf>),
    /// One frame after another, three bytes a pixel.
    Raw(std::sync::Mutex<std::fs::File>, #[allow(dead_code)] tempfile::TempDir),
}

/// Bytes of a film's frames that are kept beside the memory at most.
const KEPT: usize = 1_800_000_000;

impl Frames {
    /// The same with a start and an end in seconds, when it is a video; of
    /// pictures their numbers.
    pub fn timed(
        place: &Place,
        names: &[&str],
        from: Option<f64>,
        to: Option<f64>,
    ) -> Result<Self, Problem> {
        let whole = |v: f64| (v.round().max(1.0)) as usize;
        if let [one] = names
            && is_video(one)
            && (from.is_some() || to.is_some())
        {
            let (_, fps, _) = about(&place.read(one)?).map_err(|s| s.problem(one))?;
            let from = from.map(|v| whole(v * fps + 1.0));
            return Self::open(place, names, from, to.map(|v| whole(v * fps)));
        }
        Self::open(place, names, from.map(whole), to.map(whole))
    }

    /// Frames `from` to `to`, counted from 1, both included.
    pub fn open(
        place: &Place,
        names: &[&str],
        from: Option<usize>,
        to: Option<usize>,
    ) -> Result<Self, Problem> {
        let first = from.unwrap_or(1).max(1);
        let few = |all: usize| {
            Problem::new(
                "bad_value",
                format!(
                    "There are {all} frames; {first} to {} is not among them.",
                    to.unwrap_or(all)
                ),
                "Give frame numbers from 1 on, as motion_look names them.",
            )
        };
        if let [one] = names
            && is_video(one)
        {
            return Self::film(&place.read(one)?, one, first, to, few);
        }
        let mut paths = Vec::new();
        for n in names {
            paths.extend(place.row(n)?);
        }
        let all = paths.len();
        let last = to.unwrap_or(all).min(all);
        if all == 0 || last < first {
            return Err(few(all));
        }
        let paths = paths[first - 1..last].to_vec();
        let p = picture(&paths[0])?;
        Ok(Self {
            size: [p.w, p.h],
            count: paths.len(),
            first,
            all,
            fps: None,
            from: From::Files(paths),
        })
    }

    fn film(
        path: &Path,
        name: &str,
        first: usize,
        to: Option<usize>,
        few: impl Fn(usize) -> Problem,
    ) -> Result<Self, Problem> {
        let problem = |s: Stopped| s.problem(name);
        let (seconds, fps, size) = about(path).map_err(problem)?;
        let all = (seconds * fps).round() as usize;
        let last = to.unwrap_or(if all > 0 { all } else { usize::MAX });
        if last < first || (all > 0 && first > all) {
            return Err(few(all));
        }
        // Turned films (phones) come out turned; ask one frame for its size.
        let dir =
            tempfile::tempdir().map_err(|e| Problem::new("write_failed", e.to_string(), ""))?;
        let start = (first as f64 - 1.5).max(0.0) / fps;
        let input = |cmd: &mut Command| {
            cmd.current_dir(dir.path()).args(ONLY_VIDEO);
            if first > 1 {
                cmd.args(["-ss", &format!("{start:.6}")]);
            }
            cmd.arg("-i").arg(path).args([
                "-map",
                "0:V:0",
                "-an",
                "-sn",
                "-dn",
                "-fps_mode",
                "passthrough",
            ]);
        };
        let mut cmd = ffmpeg();
        input(&mut cmd);
        run(cmd.args(["-frames:v", "1", "-c:v", "bmp", "one.bmp"]), LONGEST).map_err(problem)?;
        let one = dir.path().join("one.bmp");
        let size = if one.exists() { picture(&one).map(|p| [p.w, p.h])? } else { size };
        let each = size[0] * size[1] * 3;
        let want = last - first + 1;
        if each == 0 || want.saturating_mul(each) > KEPT {
            let most = KEPT / each.max(1);
            let m = format!(
                "{} frames of {} by {} are too many at once.",
                if want > 1 << 40 { "All".into() } else { want.to_string() },
                size[0],
                size[1]
            );
            return Err(Problem::new(
                "too_long",
                m,
                format!("Give from and to: at most {most} frames."),
            ));
        }
        let mut cmd = ffmpeg();
        input(&mut cmd);
        cmd.args([
            "-frames:v",
            &want.to_string(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "all.raw",
        ]);
        run(&mut cmd, LONGEST).map_err(problem)?;
        let file = std::fs::File::open(dir.path().join("all.raw"))
            .map_err(|_| problem(Stopped::Failed))?;
        let count = file.metadata().map_or(0, |m| m.len() as usize) / each;
        if count == 0 {
            return Err(problem(Stopped::Failed));
        }
        Ok(Self {
            from: From::Raw(std::sync::Mutex::new(file), dir),
            size,
            count,
            first,
            all: all.max(first + count - 1),
            fps: Some(fps),
        })
    }

    /// A frame, counted from 0 among those at hand.
    pub fn get(&self, i: usize) -> Result<Pic, Problem> {
        match &self.from {
            From::Files(all) => {
                let p = picture(&all[i])?;
                if [p.w, p.h] == self.size {
                    return Ok(p);
                }
                let name = all[i].file_name().unwrap_or_default().to_string_lossy().into_owned();
                let m = format!(
                    "{name} has {} by {} pixels, the first frame {} by {}.",
                    p.w, p.h, self.size[0], self.size[1]
                );
                Err(Problem::new("bad_value", m, "All frames of a row must have the same size."))
            }
            From::Raw(file, _) => {
                use std::io::{Read as _, Seek as _, SeekFrom};
                let mut bytes = vec![0u8; self.size[0] * self.size[1] * 3];
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                file.seek(SeekFrom::Start((i * bytes.len()) as u64))
                    .and_then(|_| file.read_exact(&mut bytes))
                    .map_err(|e| {
                        Problem::new(
                            "bad_video",
                            format!("Frame {} cannot be read: {e}.", self.first + i),
                            "",
                        )
                    })?;
                let px =
                    bytes.as_chunks::<3>().0.iter().map(|[r, g, b]| [*r, *g, *b, 255]).collect();
                Ok(Pic { w: self.size[0], h: self.size[1], px })
            }
        }
    }
}
