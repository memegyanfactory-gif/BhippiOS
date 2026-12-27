//! Plays a video in real time, without a window and without a sound, and says
//! how well that went.
//!
//! `run <WxH> <seconds> <copies folder> <commands or file with commands>`
//! Sources are files beside the commands. Copies that are not there yet are
//! made first.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use bhippi_film::copy::{self, Cache, Wish};
use bhippi_film::play::{Player, Screen};
use bhippi_film::talk::{Ask, Said, Say, Shown};
use bhippi_film::{reader, ticks};
use bhippi_video::commands::{World, run};
use bhippi_video::doc::{Facts, Video};
use bhippi_video::file;
use bhippi_video::time::Rate;

struct Here(PathBuf);

impl World for Here {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let film = reader::look(&self.0.join(path)).map_err(|e| e.message)?;
        let seconds = (film.kind != reader::Kind::Still).then(|| ticks::seconds(film.end));
        let picture = (film.kind != reader::Kind::Sound).then_some(film.size);
        Ok((path.into(), Facts { seconds, picture, sound: film.sound.is_some() }))
    }
}

/// Only counts, but touches every pixel as a window would.
struct Dark(Vec<u8>, Arc<AtomicU64>);

impl Screen for Dark {
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64 {
        self.0.resize((size[0] * size[1] * 4) as usize, 0);
        paint(&mut self.0);
        self.1.fetch_add(1, Ordering::SeqCst)
    }
}

type Heard = Arc<Mutex<Vec<(Instant, Say)>>>;

fn copies(all: &Video, base: &Path, to: &Path) {
    for source in &all.sources {
        let film = base.join(source.origin.path());
        let Ok(entry) = Cache::new(to, u64::MAX).entry(&film) else { continue };
        if entry.facts().is_some() {
            continue;
        }
        let begun = Instant::now();
        let wish = Wish { threads: 4, say: &|_| {}, stop: &AtomicBool::new(false) };
        let facts = match source.has_picture() {
            true => copy::pictures(&film, &entry, &wish),
            false => reader::look(&film),
        };
        let done = facts.and_then(|f| {
            if f.sound.is_some() {
                copy::sound(&film, &entry, &wish)?;
            }
            entry.note(&film, &f).ok();
            Ok(())
        });
        let name = source.origin.path();
        println!("copy of {name}: {:?} in {:.1} s", done.is_ok(), begun.elapsed().as_secs_f64());
    }
}

/// The middle one, one in a hundred, and the largest.
fn spread(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    let at = |part: f64| all.get(((all.len() as f64 - 1.0) * part) as usize).copied();
    let [a, b, c] = [0.5, 0.99, 1.0].map(|p| at(p).unwrap_or(0.0));
    format!("{a:.1} / {b:.1} / {c:.1} ms")
}

fn shown(all: &Heard) -> Vec<(Instant, Shown)> {
    let all = all.lock().unwrap();
    all.iter()
        .filter_map(|(t, s)| if let Say::Shown(s) = s { Some((*t, s.clone())) } else { None })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [room, seconds, to, commands] = &args[..] else {
        return println!("run <WxH> <seconds> <copies folder> <commands or their file>");
    };
    let room: Vec<u32> = room.split('x').filter_map(|n| n.parse().ok()).collect();
    let seconds: f64 = seconds.parse().unwrap_or(5.0);
    let (text, here) = match std::fs::read_to_string(commands) {
        Ok(t) => (t, Path::new(commands).parent().unwrap_or(Path::new(".")).to_path_buf()),
        Err(_) => (commands.clone(), PathBuf::from(".")),
    };
    let here = std::path::absolute(&here).unwrap_or(here);
    let video = Arc::new(Video::new("run", [1920, 1080], Rate::USUAL));
    let video = match run(&video, &Here(here.clone()), &text) {
        Ok(done) => done.video,
        Err(e) => return println!("{e}"),
    };
    copies(&video, &here, Path::new(to));
    let clips: usize = video.main.tracks.iter().map(|t| t.clips.len()).sum();
    println!("{} pictures, {clips} clips, {} layers", video.main.end(), video.main.tracks.len());

    let all = Heard::default();
    let hear = all.clone();
    let say = move |s: Said| hear.lock().unwrap().push((Instant::now(), s.say));
    let player = Player::new(Dark(Vec::new(), Arc::default()), say);
    player.ask(Ask::Room { size: [room[0], room[1]] });
    player.ask(Ask::Volume { volume: 0.0 });
    let begun = Instant::now();
    let open = Ask::Video {
        film: 1,
        text: file::write(&video),
        base: here,
        copies: Some(PathBuf::from(to)),
        comp: None,
        at: 0,
        without: Vec::new(),
    };
    player.ask(open);
    let wait = |what: &str, there: &dyn Fn() -> bool| {
        let begun = Instant::now();
        while !there() && begun.elapsed() < Duration::from_secs(20) {
            sleep(Duration::from_micros(200));
        }
        if !there() {
            println!("{what}: never");
        }
    };
    wait("first picture", &|| !shown(&all).is_empty());
    println!("first picture after {:.0} ms", begun.elapsed().as_secs_f64() * 1e3);
    sleep(Duration::from_millis(400));

    // Playing.
    let before = shown(&all).len();
    let begun = Instant::now();
    player.ask(Ask::Play { on: true });
    sleep(Duration::from_secs_f64(seconds));
    player.ask(Ask::Play { on: false });
    let gone = begun.elapsed().as_secs_f64();
    let some = shown(&all).split_off(before);
    let apart = some.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1e3).collect();
    let small = some.iter().filter(|s| s.1.rough).count();
    let made: Vec<f64> =
        some.iter().map(|s| f64::from(s.1.took) * 1e3).filter(|t| *t > 0.0).collect();
    println!(
        "played {gone:.1} s: {} pictures, {} left out, {small} smaller, {} drawn just then",
        some.len(),
        some.last().map_or(0, |s| s.1.late),
        made.len()
    );
    println!("  from one to the next {}, one drawn in {}", spread(apart), spread(made));

    // Dragged to and fro, sixty times a second.
    let end = ticks::begin(video.main.end(), video.rate) as f64;
    let before = shown(&all).len();
    let mut waits = Vec::new();
    for i in 0..180 {
        let x = (f64::from(i) / 180.0 * std::f64::consts::TAU).cos() * -0.5 + 0.5;
        let (asked, n) = (Instant::now(), shown(&all).len());
        player.ask(Ask::Seek { at: (end * x) as i64, drag: true });
        while asked.elapsed() < Duration::from_micros(16_600) {
            sleep(Duration::from_micros(300));
            if waits.len() <= i as usize && shown(&all).len() > n {
                waits.push(asked.elapsed().as_secs_f64() * 1e3);
            }
        }
        if waits.len() <= i as usize {
            waits.push(f64::from(99));
        }
    }
    let some = shown(&all).split_off(before);
    let small = some.iter().filter(|s| s.1.rough).count();
    println!(
        "dragged 180 times: {} pictures, {small} smaller or close, after {}",
        some.len(),
        spread(waits)
    );

    // Here and there.
    let mut waits = Vec::new();
    for i in 0..20u32 {
        let at = (end * f64::from(i * 7_919 % 1_000) / 1_000.0) as i64;
        let picture = |at| ticks::picture(at, video.rate);
        if shown(&all).last().is_some_and(|s| picture(s.1.at) == picture(at)) {
            // It is there already.
            continue;
        }
        let (asked, n) = (Instant::now(), shown(&all).len());
        player.ask(Ask::Seek { at, drag: false });
        wait("a jump", &|| shown(&all).len() > n);
        waits.push(asked.elapsed().as_secs_f64() * 1e3);
        sleep(Duration::from_millis(60));
    }
    println!("jumped {} times: there after {}", waits.len(), spread(waits));
}
