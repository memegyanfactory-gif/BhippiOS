//! Finished videos (`docs/video-plan.md` §15): one list for all the app, made
//! one after the other by a process of its own ([`make`] is what runs in it),
//! and whoever watches is told which one is further.

use std::collections::HashMap;
use std::io::{BufReader, stdin, stdout};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
pub use bhippi_film::export::Wish;
use bhippi_film::export::{
    Export, Exports, File, Format, Offer, Order, State, name, offered, tidy,
};
use bhippi_film::host::Program;
use bhippi_video::Video;
use serde::{Deserialize, Serialize};

use crate::copies;
use crate::cut::Cut;
use crate::stage::{limit, locked};
use crate::wall::EXPORTS;

/// How the program is told to export.
pub(crate) const EXPORT: &str = "--video-export";
/// So long after somebody played or dragged something, exports take all they
/// can get again.
const RESTS: Duration = Duration::from_millis(1_500);
/// So many that are over are still known.
const OLD: usize = 30;
/// What is remembered from one to the next.
const KEPT: &str = "exports.json";
/// How fast this PC is can only be told by one that took so long, and whose
/// pieces were mostly new.
const TELLS: Duration = Duration::from_millis(1_200);

struct Shared {
    exports: Exports,
    watchers: Mutex<Vec<Sender<u64>>>,
    /// Where it is written down what this PC can make.
    notes: Mutex<PathBuf>,
    /// Since when they make way for something else.
    quiet: Mutex<Option<Instant>>,
    runs: Mutex<HashMap<u64, Run>>,
    kept: Mutex<Option<Kept>>,
}

/// What is known here of one, beyond what its maker says.
#[derive(Debug, Clone, Default)]
struct Run {
    /// The file of the video, and the video's name.
    video: PathBuf,
    name: String,
    begun: Option<Instant>,
    took: Option<Duration>,
    /// Nobody has to see it any more.
    away: bool,
}

/// Also after the app was closed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    wish: Wish,
    /// So many pixels a second were made of each kind of file.
    #[serde(default)]
    pace: HashMap<Format, f64>,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let program = Program {
            exe: std::env::current_exe().unwrap_or_default(),
            args: vec![EXPORT.into()],
            env: Vec::new(),
            limit: Some(limit()),
            quiet: false,
        };
        let exports = Exports::new(program, heard);
        Shared {
            exports,
            watchers: Mutex::default(),
            notes: Mutex::new(std::env::temp_dir().join("bhippi-video")),
            quiet: Mutex::default(),
            runs: Mutex::default(),
            kept: Mutex::default(),
        }
    })
}

/// Its maker says something about this one.
fn heard(one: &Export) {
    let took = {
        let mut runs = locked(&shared().runs);
        let run = runs.entry(one.id).or_default();
        if matches!(one.state, State::Working(_)) {
            run.begun.get_or_insert_with(Instant::now);
        }
        if one.state.over() && run.took.is_none() {
            run.took = run.begun.map(|b| b.elapsed());
        }
        run.took
    };
    if let (State::Done, Some(took)) = (&one.state, took) {
        learn(one, took);
    }
    tell(one.id);
}

/// Everybody who watches hears of this one.
fn tell(id: u64) {
    locked(&shared().watchers).retain(|w| w.try_send(id).is_ok());
}

/// This process exports, until nobody speaks to it any more.
pub(crate) fn make() {
    bhippi_film::export::serve(BufReader::new(stdin()), stdout());
}

/// A folder of the app's own, the same for all projects.
pub fn set_notes(folder: &Path) {
    *locked(&shared().notes) = folder.into();
}

/// The numbers of exports that are further, or over, from now on.
pub fn watch() -> Receiver<u64> {
    let (tell, all) = async_channel::unbounded();
    locked(&shared().watchers).push(tell);
    all
}

// ----------------------------------------------------- what can be made

/// What this PC can make, as far as that is known.
pub fn can() -> Option<Vec<Offer>> {
    offered(&locked(&shared().notes))
}

/// Finds it out. The first time that takes a few seconds.
pub async fn find_out() -> Vec<Offer> {
    let folder = locked(&shared().notes).clone();
    let (tell, said) = async_channel::bounded(1);
    shared().exports.can(&folder, move |offers| {
        let _ = tell.try_send(offers.unwrap_or_default());
    });
    said.recv().await.unwrap_or_default()
}

// ------------------------------------------------------ what is wanted

fn with_kept<T>(f: impl FnOnce(&mut Kept, &Path) -> T) -> T {
    let note = locked(&shared().notes).join(KEPT);
    let mut kept = locked(&shared().kept);
    let read = || std::fs::read(&note).ok().and_then(|b| serde_json::from_slice(&b).ok());
    f(kept.get_or_insert_with(|| read().unwrap_or_default()), &note)
}

fn keep(change: impl FnOnce(&mut Kept)) {
    with_kept(|kept, note| {
        change(kept);
        if let (Some(folder), Ok(text)) = (note.parent(), serde_json::to_vec(kept)) {
            let _ = std::fs::create_dir_all(folder);
            // Without it the next one begins as the first one did.
            let _ = std::fs::write(note, text);
        }
    });
}

/// What was wanted last time.
pub fn last() -> Wish {
    with_kept(|kept, _| kept.wish.clone())
}

/// How fast this PC was with this one, for the next time.
fn learn(one: &Export, took: Duration) {
    let (mut all, mut fresh) = (0.0, 0.0);
    for done in one.files.iter().flatten().flatten() {
        let pixels: f64 = done.size.iter().map(|n| f64::from(*n)).product();
        let work = pixels * f64::from(done.pictures);
        let [kept, pieces] = done.kept.map(f64::from);
        all += work;
        fresh += work * (1.0 - kept / pieces.max(1.0));
    }
    let Some(format) = one.order.files.first().map(|f| f.format) else { return };
    if took >= TELLS && fresh > all * 0.5 {
        let now = fresh / took.as_secs_f64();
        keep(|kept| {
            let pace = kept.pace.entry(format).or_insert(now);
            *pace = (*pace + now) / 2.0;
        });
    }
}

/// How long these files will take, as far as that is known from those before.
pub fn ready_in(video: &Video, files: &[File]) -> Option<Duration> {
    let pace = with_kept(|kept, _| kept.pace.get(&files.first()?.format).copied())?;
    let work = |f: &File| {
        let [from, to] = f.part.unwrap_or([0, video.main.end()]);
        let pixels: f64 = f.sized().iter().map(|n| f64::from(*n)).product();
        let seconds = video.rate.seconds((to - from).max(0));
        pixels * seconds * f.rated(video.rate).per_second()
    };
    let took = files.iter().map(work).sum::<f64>() / pace.max(1.0);
    Duration::try_from_secs_f64(took).ok()
}

/// Where the finished files of a video go: beside it.
pub fn folder(cut: &Cut) -> PathBuf {
    cut.base().join(EXPORTS)
}

/// Exports a video as it is now, once in each of these sizes, and offers the
/// same the next time. Gives its number.
pub fn start(cut: &Cut, sizes: &[[u32; 2]], wish: &Wish) -> u64 {
    keep(|kept| kept.wish = wish.clone());
    begin(cut, sizes, wish)
}

/// The same for an agent: what the user has chosen the last time stays.
pub(crate) fn begin(cut: &Cut, sizes: &[[u32; 2]], wish: &Wish) -> u64 {
    let video = cut.video();
    let folder = folder(cut);
    let several = sizes.len() > 1;
    let file = |size: &[u32; 2]| {
        let name = name(&video.name, *size, several, wish.format);
        wish.file(video, *size, folder.join(name))
    };
    // Sounds have no shape, so there is one of them.
    let sizes = if wish.format.has_picture() { sizes } else { &sizes[..sizes.len().min(1)] };
    let files = sizes.iter().map(file).collect();
    // What was left when the app was closed in the middle of an export goes.
    std::thread::spawn(move || tidy(&folder));
    copies::prepare(cut.copies());
    clear();
    let id = shared().exports.start(Order::new(video, cut.base(), cut.copies(), files));
    let mut runs = locked(&shared().runs);
    let run = runs.entry(id).or_default();
    (run.video, run.name) = (cut.path().into(), video.name.clone());
    drop(runs);
    tell(id);
    id
}

/// Those that were over long ago are forgotten.
fn clear() {
    let mut over = shared().exports.all();
    over.retain(|e| e.state.over());
    let many = over.len().saturating_sub(OLD);
    for one in &over[..many] {
        shared().exports.forget(one.id);
        locked(&shared().runs).remove(&one.id);
    }
}

// ------------------------------------------------------ those there are

pub fn get(id: u64) -> Option<Export> {
    shared().exports.get(id)
}

/// One of them with what is known of it here.
#[derive(Debug, Clone)]
pub struct Job {
    pub one: Export,
    /// The video, and what it is called.
    pub video: PathBuf,
    pub name: String,
    /// How long it took, as soon as it is over.
    pub took: Option<Duration>,
}

impl Job {
    /// How far it is, in a word. None: it is over.
    pub fn how(&self) -> Option<String> {
        Some(match &self.one.state {
            State::Waiting => "Waiting".into(),
            State::Working(now) => format!("{:.0}%", now.part * 100.0),
            State::Paused(_) => "Paused".into(),
            State::Done | State::Failed(_) | State::Stopped => return None,
        })
    }
}

/// Those of the videos in this folder that somebody may want to see, the
/// first one first.
pub fn jobs(folder: &Path) -> Vec<Job> {
    those(|run| !run.away && run.video.starts_with(folder))
}

/// Those that are being made, or wait, in this folder.
pub fn running(folder: &Path) -> Vec<Job> {
    let mut all = those(|run| run.video.starts_with(folder));
    all.retain(|job| job.how().is_some());
    all
}

/// All of one video, the first one first.
pub fn of(video: &Path) -> Vec<Job> {
    those(|run| run.video == video)
}

fn those(which: impl Fn(&Run) -> bool) -> Vec<Job> {
    let all = shared().exports.all();
    let runs = locked(&shared().runs);
    let job = |one: Export| {
        let run = runs.get(&one.id).filter(|r| which(r))?;
        Some(Job { one, video: run.video.clone(), name: run.name.clone(), took: run.took })
    };
    all.into_iter().filter_map(job).collect()
}

/// Nobody has to see this one any more. It goes on.
pub fn put_away(id: u64) {
    if let Some(run) = locked(&shared().runs).get_mut(&id) {
        run.away = true;
    }
    tell(id);
}

/// Something is made, or waits.
pub fn is_busy() -> bool {
    shared().exports.busy()
}

/// What is finished stays, and is used when it goes on.
pub fn stop(id: u64) {
    shared().exports.stop(id);
    tell(id);
}

/// Goes on with one that was stopped or did not work.
pub fn again(id: u64) {
    if let Some(run) = locked(&shared().runs).get_mut(&id) {
        (run.begun, run.took, run.away) = (None, None, false);
    }
    shared().exports.again(id);
    tell(id);
}

/// Something is played or dragged right now: exports make way for it, until
/// a moment after this was said last. Cheap enough for every picture.
pub fn make_way() {
    let all = shared();
    if !all.exports.busy() {
        return;
    }
    let begun = locked(&all.quiet).replace(Instant::now()).is_none();
    if !begun {
        return;
    }
    all.exports.quiet(true);
    let _ = std::thread::Builder::new().name("exports rest".into()).spawn(move || {
        loop {
            std::thread::sleep(RESTS / 3);
            let mut quiet = locked(&all.quiet);
            if quiet.is_none_or(|since| since.elapsed() >= RESTS) {
                *quiet = None;
                break;
            }
        }
        all.exports.quiet(false);
    });
}

/// What a kind of file is called where there is little room.
pub fn short(format: Format) -> &'static str {
    match format {
        Format::Png => "PNG",
        Format::Apng => "APNG",
        Format::Jpeg => "JPEG",
        Format::Ts => "TS",
        Format::Wav | Format::Wav16 => "WAV",
        Format::ProRes => "ProRes",
        Format::Dnxhr => "DNxHR",
        Format::Lossless => "Lossless",
        other => other.name(),
    }
}

/// How long something took or takes, as it is said: `a second`, `8 s`,
/// `2 min`.
pub fn takes(long: Duration) -> String {
    let s = long.as_secs_f64();
    match s {
        s if s < 1.5 => "a second".into(),
        s if s < 90.0 => format!("{s:.0} s"),
        s if s < 5_400.0 => format!("{:.0} min", s / 60.0),
        s => format!("{:.1} h", s / 3_600.0),
    }
}

#[cfg(test)]
mod tests {
    use bhippi_film::export::Quality;
    use bhippi_video::Rate;

    use super::*;

    #[test]
    fn time_is_said_as_people_say_it() {
        let said = |s| takes(Duration::from_secs_f64(s));
        assert_eq!(
            [0.3, 1.4, 1.6, 42.2, 89.0].map(said),
            ["a second", "a second", "2 s", "42 s", "89 s"]
        );
        assert_eq!([95.0, 600.0, 7_200.0].map(said), ["2 min", "10 min", "2.0 h"]);
    }

    #[test]
    fn what_is_wanted_is_kept_without_the_part() {
        let part = Some([10, 20]);
        let wish =
            Wish { quality: Quality::Under(25.0), format: Format::Hevc, part, ..Wish::default() };
        let mut kept = Kept { wish, ..Kept::default() };
        kept.pace.insert(Format::H264, 5e8);
        let text = serde_json::to_string(&kept).unwrap();
        let back: Kept = serde_json::from_str(&text).unwrap();
        assert_eq!(back.wish, Wish { part: None, ..kept.wish });
        assert_eq!(back.pace.get(&Format::H264), Some(&5e8));
        // Written by an older one that knew less.
        let old: Kept = serde_json::from_str(r#"{"wish":{"format":"gif"}}"#).unwrap();
        assert_eq!((old.wish.format, old.wish.quality), (Format::Gif, Quality::Good));
    }

    #[test]
    fn a_file_is_as_loud_as_the_video_says_unless_somebody_wants_it_otherwise() {
        let mut video = Video::new("t", [1920, 1080], Rate::USUAL);
        video.loudness = Some(-14.0);
        let loud = |wish: &Wish| wish.file(&video, [1080, 1080], "a.mp4".into()).loudness;
        assert_eq!(loud(&Wish::default()), Some(-14.0));
        assert_eq!(loud(&Wish { loudness: Some(-23.0), ..Wish::default() }), Some(-23.0));
    }
}
