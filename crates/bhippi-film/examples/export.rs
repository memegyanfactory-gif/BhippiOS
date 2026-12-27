//! Exports a video and says how long that took, for trying and measuring.
//!
//! `export <commands file or .video.json> <out folder> <WxH[:format]>…`
//!
//! Formats are `h264` (the usual), `hevc`, `av1`, `gif`, `png`, `wav`,
//! `wav16`, `m4a`, `pro_res`, `webm`, `lossless`, `mp3` and `flac`; those with
//! nothing but sound need no size. What comes before a file counts for it and
//! for all that follow: `chip=no`, `quality=small|good|best`, `kbit=9000`,
//! `under=25` (MB), `fps=60`, `part=0-300` (pictures), `loud=-14`,
//! `subtitles=picture|beside|none`, `threads=12`, `cache=<folder>`.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use bhippi_film::export::{self, File, Format, Gate, Order, Quality, Step, Subtitles, Tell};
use bhippi_video::commands::{World, run};
use bhippi_video::doc::{Facts, Video};
use bhippi_video::time::Rate;

struct Here(PathBuf);

impl World for Here {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let film = bhippi_film::reader::look(&self.0.join(path)).map_err(|e| e.message)?;
        let still = film.kind == bhippi_film::reader::Kind::Still;
        let seconds = (!still).then(|| bhippi_film::ticks::seconds(film.end));
        let picture = (film.kind != bhippi_film::reader::Kind::Sound).then_some(film.size);
        Ok((path.into(), Facts { seconds, picture, sound: film.sound.is_some() }))
    }
}

/// The video of a file, and where its sources begin.
fn video(path: &Path) -> Result<(Arc<Video>, PathBuf), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let base = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    if text.trim_start().starts_with('{') {
        let read = bhippi_video::file::read(&text).map_err(|e| e.to_string())?;
        return Ok((Arc::new(read.video), base));
    }
    let empty = Arc::new(Video::new(
        &*path.file_stem().unwrap_or_default().to_string_lossy(),
        [1920, 1080],
        Rate::USUAL,
    ));
    let made = run(&empty, &Here(base.clone()), &text).map_err(|e| e.to_string())?;
    Ok((made.video, base))
}

/// `16:9`-like words of the command line for one file after the other.
struct Words {
    file: File,
    chip: bool,
    threads: usize,
    cache: Option<PathBuf>,
    files: Vec<File>,
}

impl Words {
    fn word(&mut self, word: &str, name: &str, out: &Path) -> Option<()> {
        let f = &mut self.file;
        if let Some((key, value)) = word.split_once('=') {
            match key {
                "chip" => self.chip = value != "no",
                "threads" => self.threads = value.parse().ok()?,
                "cache" => self.cache = Some(value.into()),
                "kbit" => f.quality = Quality::Rate(value.parse().ok()?),
                "under" => f.quality = Quality::Under(value.parse().ok()?),
                "loud" => f.loudness = Some(value.parse().ok()?),
                "fps" => {
                    let (num, den) = Rate::read(value)?.parts();
                    f.rate = Some([num, den]);
                }
                "part" => {
                    let (from, to) = value.split_once('-')?;
                    f.part = Some([from.parse().ok()?, to.parse().ok()?]);
                }
                "quality" => {
                    f.quality = [Quality::Small, Quality::Good, Quality::Best]
                        [["small", "good", "best"].iter().position(|q| *q == value)?];
                }
                "subtitles" => {
                    f.subtitles = [Subtitles::Picture, Subtitles::Beside, Subtitles::None]
                        [["picture", "beside", "none"].iter().position(|q| *q == value)?];
                }
                _ => return None,
            }
            return Some(());
        }
        let (size, format) = word.split_once(':').unwrap_or((word, "h264"));
        let of = |name: &str| {
            let name = format!("\"{name}\"");
            Format::ALL.into_iter().find(|f| serde_json::to_string(f).is_ok_and(|n| n == name))
        };
        let (size, format) = match of(size) {
            Some(format) => ([16, 16], format),
            None => {
                let (w, h) = size.split_once('x')?;
                ([w.parse().ok()?, h.parse().ok()?], of(format)?)
            }
        };
        let mut file = f.clone();
        (file.size, file.format) = (size, format);
        file.to = out.join(export::name(name, size, true, format));
        self.files.push(file);
        Some(())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, out, words @ ..] = &args[..] else {
        return println!("export <commands file or .video.json> <out folder> <WxH[:format]>...");
    };
    let (video, base) = match video(Path::new(from)) {
        Ok(found) => found,
        Err(e) => return println!("{e}"),
    };
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    let mut all = Words {
        file: File::new("", [16, 16], Format::H264),
        chip: true,
        threads: (cores * 2 / 3).clamp(1, 12),
        cache: None,
        files: Vec::new(),
    };
    for word in words {
        if all.word(word, &video.name, Path::new(out)).is_none() {
            return println!("What is \"{word}\"?");
        }
    }
    let cache = all.cache.unwrap_or_else(|| base.join(".bhippi/cache/video"));
    let mut order = Order::new(&video, &base, &cache, all.files);
    order.chip = all.chip;
    let guess: Vec<u64> = order.files.iter().map(|f| export::weigh(f, &video)).collect();
    let begun = Instant::now();
    let seen = std::io::stderr().is_terminal();
    let tell: Tell = Arc::new(move |step| {
        let Step::Now(n) = step else { return };
        if !seen {
            return;
        }
        let left = n.left.map_or(String::new(), |l| format!(", {l:.1} s left"));
        let (part, took) = (n.part * 100.0, begun.elapsed().as_secs_f64());
        eprint!("\r{part:5.1} %  picture {} of {}  {took:.1} s{left}      ", n.picture, n.pictures);
    });
    let ended = export::make(&order, &Gate::default(), all.threads, &tell);
    eprintln!();
    let took = begun.elapsed().as_secs_f64();
    for ((end, file), guess) in ended.iter().zip(&order.files).zip(guess) {
        let mb = |n: u64| n as f64 / 1e6;
        match end {
            Ok(d) => println!(
                "{}: {:.2} s, {} pictures, {:.2} MB (guessed {:.2}), by {}{}, {} of {} pieces from before{}",
                d.path.display(),
                d.seconds,
                d.pictures,
                mb(d.bytes),
                mb(guess),
                if d.by.is_empty() { "Bhippi" } else { &d.by },
                if d.chip { " (chip)" } else { "" },
                d.kept[0],
                d.kept[1],
                if d.srt.is_some() { ", subtitles beside it" } else { "" }
            ),
            Err(e) => println!("{}: {} {} {}", file.to.display(), e.code, e.message, e.fix),
        }
    }
    println!("{took:.2} s");
}
