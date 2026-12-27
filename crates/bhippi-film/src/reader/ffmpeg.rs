//! What the system cannot read goes through FFmpeg, a program of its own.
//! It is never part of Bhippi; without it these files say what would help.
//!
//! `ffprobe` tells when every picture is shown. `ffmpeg` then sends the
//! pictures as they are, wrapped in Matroska, which carries their times.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;

use bhippi_geom::CommandError;

use super::{By, Facts, Frames, Held, Kind, Open, SoundFacts, Times, codec, name_of, trouble};
use crate::picture::{Colours, Matrix, Picture, Pixels};
use crate::ticks;

/// Only files on this computer, and no lists that name other files.
pub(crate) const ONLY: [&str; 4] = [
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,gif,mxf,dv,rm,ivf,nut,wtv,\
     h264,hevc,av1,wav,w64,aiff,flac,mp3,aac,ac3,eac3,amr,caf,wv,ape,tta",
];

/// Where FFmpeg is, if it is here. Looked for again each time, so it is found
/// right after it was installed.
pub fn ffmpeg() -> Option<PathBuf> {
    program("ffmpeg")
}

fn program(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // A program that runs already does not see a new PATH.
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        places.push(Path::new(&local).join("Microsoft/WinGet/Links"));
    }
    places.extend(["C:/ffmpeg/bin", "C:/Program Files/ffmpeg/bin"].map(PathBuf::from));
    places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    places.into_iter().map(|p| p.join(&file)).find(|p| p.is_file())
}

/// The program, without a window of its own.
pub(crate) fn command(name: &str, path: &Path) -> Result<Command, CommandError> {
    let Some(exe) = program(name) else {
        return Err(trouble(
            "no_ffmpeg",
            path,
            format!("{} needs FFmpeg, which is not installed.", name_of(path)),
            "Install FFmpeg, then open it again.",
        ));
    };
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    Ok(cmd)
}

/// A path that FFmpeg cannot take for an option or a protocol.
pub(crate) fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

fn unreadable(path: &Path) -> CommandError {
    trouble(
        "cannot_read",
        path,
        format!("FFmpeg cannot read {} either.", name_of(path)),
        "Check that it is a film and not cut short.",
    )
}

/// What `ffprobe` says, one `key=value` after another.
#[derive(Debug, Default)]
struct Said {
    video: Vec<(String, String)>,
    sound: Vec<(String, String)>,
    film: Vec<(String, String)>,
    /// Time and "can be read by itself".
    packets: Vec<(i64, bool)>,
    /// How long the last one is shown, in the same units.
    long: i64,
}

fn get<'a>(from: &'a [(String, String)], key: &str) -> &'a str {
    let v = from.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str());
    if v == "N/A" || v == "unknown" { "" } else { v }
}

/// `30000/1001`, `4:3`.
fn parts(text: &str) -> Option<(i64, i64)> {
    let (a, b) = text.split_once(['/', ':'])?;
    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0 && b > 0).then_some((a, b))
}

fn probe(path: &Path) -> Result<Said, CommandError> {
    const WANTED: &str = "packet=pts,duration,flags:\
        stream=codec_type,codec_name,width,height,pix_fmt,sample_aspect_ratio,color_range,\
        color_space,r_frame_rate,time_base,start_time,duration,sample_rate,channels,\
        bits_per_raw_sample:stream_disposition=attached_pic:stream_tags=alpha_mode:\
        stream_side_data=rotation:format=duration,start_time";
    let mut cmd = command("ffprobe", path)?;
    cmd.args(["-hide_banner", "-loglevel", "error"]).args(ONLY);
    cmd.args(["-show_entries", WANTED, "-of", "compact=escape=none"]).arg(input(path));
    // Packets of the picture only, but facts of both: two selections do not
    // exist, so the first picture stream is asked for by itself.
    cmd.args(["-select_streams", "v:0"]);
    let mut said = Said::default();
    ask(cmd, path, &mut said)?;
    ask_sound(path, &mut said)?;
    Ok(said)
}

/// What is said about the sound of a file, and how long that is.
pub(crate) fn sound_of(path: &Path) -> Result<Option<(SoundFacts, i64)>, CommandError> {
    let mut said = Said::default();
    ask_sound(path, &mut said)?;
    let long = get(&said.film, "duration").parse().map_or(0, ticks::from_seconds);
    Ok(sound(&said).map(|s| (s, long)))
}

fn sound(said: &Said) -> Option<SoundFacts> {
    let s = &said.sound;
    (!s.is_empty()).then(|| SoundFacts {
        codec: codec(get(s, "codec_name")),
        rate: get(s, "sample_rate").parse().unwrap_or(0),
        channels: get(s, "channels").parse().unwrap_or(0),
    })
}

fn ask_sound(path: &Path, said: &mut Said) -> Result<(), CommandError> {
    let mut cmd = command("ffprobe", path)?;
    cmd.args(["-hide_banner", "-loglevel", "error"]).args(ONLY);
    const WANTED: &str = "stream=codec_type,codec_name,sample_rate,channels:\
        format=duration,start_time";
    cmd.args(["-show_entries", WANTED]);
    cmd.args(["-select_streams", "a:0", "-of", "compact=escape=none"]).arg(input(path));
    ask(cmd, path, said)
}

fn ask(mut cmd: Command, path: &Path, said: &mut Said) -> Result<(), CommandError> {
    let mut child = cmd.spawn().map_err(|_| unreadable(path))?;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let mut words = line.split('|');
            let kind = words.next().unwrap_or_default().to_string();
            let pairs = words.filter_map(|w| w.split_once('='));
            if kind == "packet" {
                let (mut at, mut key) = (None, false);
                for (k, v) in pairs {
                    match k {
                        "pts" => at = v.parse().ok(),
                        "duration" => said.long = v.parse().unwrap_or(said.long),
                        "flags" => key = v.contains('K'),
                        _ => {}
                    }
                }
                said.packets.extend(at.map(|at| (at, key)));
                continue;
            }
            let pairs: Vec<_> = pairs.map(|(k, v)| (k.to_string(), v.to_string())).collect();
            match (kind.as_str(), get(&pairs, "codec_type")) {
                ("format", _) => said.film = pairs,
                ("stream", "video") if said.video.is_empty() => said.video = pairs,
                ("stream", "audio") if said.sound.is_empty() => said.sound = pairs,
                _ => {}
            }
        }
    }
    let _ = child.wait();
    Ok(())
}

struct Reader {
    path: PathBuf,
    out: Out,
    stream: Option<Stream>,
}

/// What comes through the pipe.
#[derive(Debug, Clone, Copy)]
struct Out {
    size: [u32; 2],
    /// That is less than the film has.
    smaller: bool,
    /// With what can be seen through.
    clear: bool,
    /// The decoder that knows about see-through parts.
    vpx: Option<&'static str>,
    colours: Colours,
    /// It comes as red, green and blue.
    rgb: bool,
    turn: u8,
}

struct Stream {
    child: Child,
    pipe: BufReader<ChildStdout>,
    /// Where it began to send.
    from: i64,
    /// The time of the present part, in thousandths.
    part: i64,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Shown(Vec<u8>, Out);

impl Held for Shown {
    fn show(&self, look: &mut dyn FnMut(&Picture)) -> Result<(), CommandError> {
        let Self(all, out) = self;
        let [w, h] = out.size.map(|n| n as usize);
        let pixels = if out.clear {
            Pixels::Rgba(all.into())
        } else {
            let (y, uv) = all.split_at(w * h);
            let stride = w.next_multiple_of(2);
            let y = if stride == w {
                y.into()
            } else {
                // FFmpeg leaves no gap in brightness when the width is odd.
                y.chunks_exact(w).flat_map(|r| r.iter().copied().chain([128])).collect()
            };
            Pixels::Yuv { y, uv: uv.into(), stride, colours: out.colours }
        };
        look(&Picture { size: out.size, pixels, turn: out.turn, flip: false });
        Ok(())
    }
}

impl Out {
    fn bytes(&self) -> usize {
        let [w, h] = self.size.map(|n| n as usize);
        if self.clear { w * h * 4 } else { w * h + w.div_ceil(2) * h.div_ceil(2) * 2 }
    }

    /// The values as they are in the file, only laid out for us.
    fn filter(&self) -> String {
        if self.clear {
            return "format=rgba".into();
        }
        let [w, h] = self.size;
        // Each new pixel the mean of all it covers, as everywhere here.
        let size = if self.smaller { format!("{w}:{h}:flags=area:") } else { String::new() };
        let matrix = match self.colours.matrix {
            Matrix::Bt601 => "bt601",
            Matrix::Bt709 => "bt709",
            Matrix::Bt2020 => "bt2020",
        };
        let range = if self.colours.full { "pc" } else { "tv" };
        let from = if self.rgb {
            String::new()
        } else {
            format!("in_range={range}:in_color_matrix={matrix}:")
        };
        format!("scale={size}{from}out_range={range}:out_color_matrix={matrix},format=nv12")
    }
}

/// Its pictures come at the size `small` asks for, if that is less.
pub fn open(path: &Path, small: &dyn Fn(&Facts) -> [u32; 2]) -> Result<Open, CommandError> {
    let said = probe(path)?;
    let v = &said.video;
    let number = |k: &str| get(v, k).parse::<u32>().unwrap_or(0);
    let size = [number("width"), number("height")];
    if v.is_empty() || said.packets.is_empty() || get(v, "disposition:attached_pic") == "1" {
        return Err(if said.sound.is_empty() {
            unreadable(path)
        } else {
            trouble("no_picture", path, "There is only sound in it.", "")
        });
    }
    if size.contains(&0) || size.iter().any(|n| *n > 16_384) {
        return Err(unreadable(path));
    }

    // Times: from where the film begins, as FFmpeg's own seeking counts.
    let (num, den) = parts(get(v, "time_base")).unwrap_or((1, 1000));
    let begin = ticks::from_seconds(get(&said.film, "start_time").parse().unwrap_or(0.0));
    let at = |t: i64| {
        (i128::from(t) * i128::from(num) * i128::from(ticks::SECOND) / i128::from(den)) as i64
    };
    let mut packets: Vec<(i64, bool)> =
        said.packets.iter().map(|(t, k)| (at(*t) - begin, *k)).collect();
    packets.sort_unstable_by_key(|p| p.0);
    packets.dedup_by_key(|p| p.0);
    // What comes before the beginning is only there to read the rest.
    let hidden = packets.partition_point(|p| p.0 < -ticks::of(1, 1000));
    packets.drain(..hidden.min(packets.len() - 1));
    let times = Times {
        keys: (0..).zip(&packets).filter(|(_, p)| p.1).map(|(i, _)| i).collect(),
        at: packets.iter().map(|p| p.0).collect(),
    };
    let last = times.at.last().copied().unwrap_or(0);
    let (rate, uneven) = super::pace(&times.at).unwrap_or_else(|| {
        let r = parts(get(v, "r_frame_rate")).map_or(30.0, |(a, b)| a as f64 / b as f64);
        (r, false)
    });
    let long = if said.long > 0 { at(said.long) } else { ticks::from_seconds(1.0 / rate) };

    let format = get(v, "pix_fmt");
    let vpx = match (get(v, "codec_name"), get(v, "tag:alpha_mode")) {
        ("vp9", "1") => Some("libvpx-vp9"),
        ("vp8", "1") => Some("libvpx"),
        _ => None,
    };
    let clear = vpx.is_some()
        || ["yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya8", "ya16", "pal8"]
            .iter()
            .any(|f| format.starts_with(f));
    let rgb = ["rgb", "bgr", "gbr", "gray", "0rgb", "0bgr"].iter().any(|f| format.starts_with(f));
    let matrix = match get(v, "color_space") {
        "bt709" => 1,
        "bt470bg" | "smpte170m" | "fcc" => 6,
        "bt2020nc" | "bt2020c" => 9,
        _ => 2,
    };
    let full = !rgb && (get(v, "color_range") == "pc" || format.starts_with("yuvj"));
    // The words in front of it have changed between versions.
    let turned = v.iter().find(|(k, _)| k.ends_with(":rotation")).map_or("", |(_, v)| v);
    let turned = turned.parse::<f64>().unwrap_or(0.0);
    let turn = (-(turned / 90.0).round() as i64).rem_euclid(4) as u8;
    let par = parts(get(v, "sample_aspect_ratio")).map_or(1.0, |(a, b)| a as f64 / b as f64);
    let bits = match get(v, "bits_per_raw_sample").parse() {
        Ok(n) if n > 0 => n,
        _ if format.contains("10") => 10,
        _ if format.contains("12") => 12,
        _ => 8,
    };
    let facts = Facts {
        kind: Kind::Film,
        size: super::square(size, par, turn),
        rate,
        uneven,
        pictures: Some(times.at.len() as u32),
        end: last + long,
        codec: codec(get(v, "codec_name")),
        bits,
        sound: sound(&said),
        by: By::Ffmpeg,
    };
    let colours = Colours::read(matrix, full, size[1]);
    let mut out = Out { size, smaller: false, clear, vpx, colours, rgb, turn };
    // Asked for upright, sent as it is stored. What can be seen through has
    // to count less at edges, which is done here and not there.
    let [w, h] = small(&facts).map(|n| n.max(1));
    if !clear && w < facts.size[0] && h < facts.size[1] {
        (out.size, out.smaller) = (if turn % 2 == 1 { [h, w] } else { [w, h] }, true);
    }
    Ok(Open {
        facts,
        times: Some(times),
        frames: Box::new(Reader { path: path.to_path_buf(), out, stream: None }),
    })
}

impl Reader {
    fn start(&mut self, at: i64) -> Result<(), CommandError> {
        self.stream = None;
        // A little earlier: files round their times.
        let from = (at - ticks::of(2, 1000)).max(0);
        let mut cmd = command("ffmpeg", &self.path)?;
        cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "6"]).args(ONLY);
        if from > 0 {
            cmd.args(["-ss", &format!("{:.6}", ticks::seconds(from))]);
        }
        if let Some(d) = self.out.vpx {
            cmd.args(["-c:v", d]);
        }
        cmd.arg("-noautorotate").arg("-i").arg(input(&self.path));
        cmd.args(["-map", "0:v:0", "-vf", &self.out.filter(), "-fps_mode", "passthrough"]);
        // Or it rounds times to its idea of the rate.
        cmd.args(["-enc_time_base", "1:1000"]);
        cmd.args(["-c:v", "rawvideo", "-f", "matroska", "-allow_raw_vfw", "1"]);
        cmd.args(["-flush_packets", "1", "pipe:1"]);
        let mut child = cmd.spawn().map_err(|_| unreadable(&self.path))?;
        let Some(pipe) = child.stdout.take() else { return Err(unreadable(&self.path)) };
        self.stream = Some(Stream { child, pipe: BufReader::new(pipe), from, part: 0 });
        Ok(())
    }
}

impl Frames for Reader {
    fn go(&mut self, at: i64) -> Result<(), CommandError> {
        self.start(at)
    }

    fn next(&mut self) -> super::Shown {
        if self.stream.is_none() {
            self.start(0)?;
        }
        let Some(s) = &mut self.stream else { return Ok(None) };
        Ok(s.block(self.out.bytes()).map(|(ms, all)| {
            let shown: Arc<dyn Held> = Arc::new(Shown(all, self.out));
            (s.from + ticks::of(ms, 1000), shown)
        }))
    }
}

impl Stream {
    /// One byte.
    fn byte(&mut self) -> Option<u8> {
        let mut b = [0];
        self.pipe.read_exact(&mut b).ok()?;
        Some(b[0])
    }

    /// A number whose first byte says how long it is. `mark` keeps that bit,
    /// as the names of elements do.
    fn number(&mut self, mark: bool) -> Option<u64> {
        let first = self.byte()?;
        let more = first.leading_zeros();
        if more > 7 {
            return None;
        }
        let mut n = u64::from(first) & if mark { 0xff } else { 0xff >> (more + 1) };
        for _ in 0..more {
            n = n << 8 | u64::from(self.byte()?);
        }
        Some(n)
    }

    /// The next picture and its time in thousandths. Everything else in the
    /// stream is stepped over. None at the end.
    fn block(&mut self, bytes: usize) -> Option<(i64, Vec<u8>)> {
        loop {
            let (name, size) = (self.number(true)?, self.number(false)?);
            match name {
                // What holds others: its parts simply come next.
                0x1853_8067 | 0x1f43_b675 | 0xa0 => {}
                0xe7 => {
                    self.part = 0;
                    for _ in 0..size.min(8) {
                        self.part = self.part << 8 | i64::from(self.byte()?);
                    }
                }
                0xa3 | 0xa1 => {
                    let track = size - self.number(false).map(|_| 1)?;
                    let at = i16::from_be_bytes([self.byte()?, self.byte()?]);
                    self.byte()?;
                    if track.checked_sub(3)? as usize != bytes {
                        return None;
                    }
                    let mut all = vec![0; bytes];
                    self.pipe.read_exact(&mut all).ok()?;
                    return Some((self.part + i64::from(at), all));
                }
                _ => {
                    let mut left = (&mut self.pipe).take(size);
                    std::io::copy(&mut left, &mut std::io::sink()).ok()?;
                }
            }
        }
    }
}
