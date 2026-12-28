//! Plays a video in real time, without a window and without a sound, and says
//! how well that went.
//!
//! `run <WxH> <seconds> <copies folder> <commands or file with commands>`
//! Sources are files beside the commands. Copies that are not there yet are
//! made first.
//!
//! `run <WxH> 0-10,10-20 <copies folder> <commands or their file>` looks at
//! each of these parts by itself: how smoothly it plays, how it follows a
//! drag, how long a jump takes, and how much of the fine detail is seen while
//! it plays, compared with the picture that is seen when it stands.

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
struct Dark(Vec<u8>, Arc<Eyes>);

/// Which picture, its size and its pixels.
type Seen = (u64, [u32; 2], Vec<u8>);

/// What was seen.
#[derive(Default)]
struct Eyes {
    count: AtomicU64,
    /// The next picture is to be kept.
    want: AtomicBool,
    kept: Mutex<Vec<Seen>>,
}

impl Screen for Dark {
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64 {
        self.0.resize((size[0] * size[1] * 4) as usize, 0);
        paint(&mut self.0);
        let number = self.1.count.fetch_add(1, Ordering::SeqCst);
        if self.1.want.swap(false, Ordering::SeqCst) {
            self.1.kept.lock().unwrap().push((number, size, self.0.clone()));
        }
        number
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
    let parts: Vec<[f64; 2]> = seconds
        .split(',')
        .filter_map(|p| p.split_once('-'))
        .filter_map(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))
        .collect();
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
    let eyes = Arc::new(Eyes::default());
    let player = Player::new(Dark(Vec::new(), eyes.clone()), say);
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
    if !parts.is_empty() {
        println!(
            "  part   shown  late small |  apart (middle/99th/worst)  | drawn in              | drag shown small after | jump after | detail"
        );
        for part in parts {
            one_part(&player, &all, &eyes, video.rate, part);
        }
        return;
    }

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

/// All of it for one part of the video.
fn one_part(player: &Player, all: &Heard, eyes: &Eyes, rate: Rate, [from, to]: [f64; 2]) {
    let time = |s: f64| (s * ticks::SECOND as f64) as i64;
    let until = |long: f64, there: &dyn Fn() -> bool| {
        let begun = Instant::now();
        while !there() && begun.elapsed().as_secs_f64() < long {
            sleep(Duration::from_micros(300));
        }
        begun.elapsed().as_secs_f64() * 1e3
    };
    player.ask(Ask::Seek { at: time(from), drag: false });
    sleep(Duration::from_millis(700));
    eyes.kept.lock().unwrap().clear();
    let before = shown(all).len();
    player.ask(Ask::Play { on: true });
    let begun = Instant::now();
    // (Its last picture is not to be the next part's first.)
    let long = to - from - 0.2;
    for look in [0.3, 0.5, 0.7, 0.9] {
        until(long * look - begun.elapsed().as_secs_f64(), &|| false);
        eyes.want.store(true, Ordering::SeqCst);
    }
    until(long - begun.elapsed().as_secs_f64(), &|| false);
    player.ask(Ask::Play { on: false });
    let some = shown(all).split_off(before);
    let apart = some.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1e3).collect();
    let small = some.iter().filter(|s| s.1.rough).count();
    let made: Vec<f64> =
        some.iter().map(|s| f64::from(s.1.took) * 1e3).filter(|t| *t > 0.0).collect();
    let late = some.last().map_or(0, |s| s.1.late);
    print!(
        "{from:3.0}-{to:3.0} {:4}/{:3.0} {late:4} {small:4}  | {} | {}",
        some.len(),
        long * rate.per_second(),
        spread(apart),
        spread(made)
    );

    // The same pictures again, standing: that is how they are meant.
    // Where the copies show all there is, no sharper one follows.
    let sharp = |at: i64, n: usize| {
        let begun = Instant::now();
        let is = || shown(all)[n..].iter().any(|s| s.1.at == at && s.1.sharp);
        let mut some = (n, begun);
        while !is() && some.1.elapsed().as_secs_f64() < 1.5 {
            sleep(Duration::from_millis(2));
            let many = shown(all).len();
            if many != some.0 {
                some = (many, Instant::now());
            }
        }
    };
    let kept = std::mem::take(&mut *eyes.kept.lock().unwrap());
    let mut detail = Vec::new();
    for (number, size, bgra) in kept {
        let Some(at) = some.iter().find(|s| s.1.sequence == number).map(|s| s.1.at) else {
            continue;
        };
        let n = shown(all).len();
        player.ask(Ask::Seek { at, drag: false });
        sharp(at, n);
        eyes.kept.lock().unwrap().clear();
        // Asking for more room and back shows it once more.
        eyes.want.store(true, Ordering::SeqCst);
        player.ask(Ask::Seek { at: at + time(1.0), drag: false });
        until(3.0, &|| !eyes.kept.lock().unwrap().is_empty());
        sleep(Duration::from_millis(300));
        eyes.kept.lock().unwrap().clear();
        let n = shown(all).len();
        player.ask(Ask::Seek { at, drag: false });
        sharp(at, n);
        sleep(Duration::from_millis(100));
        // The sharp one is kept now: a step away and back shows it at once.
        player.ask(Ask::Seek { at: at + time(1.0), drag: false });
        sleep(Duration::from_millis(300));
        eyes.want.store(true, Ordering::SeqCst);
        player.ask(Ask::Seek { at, drag: false });
        until(3.0, &|| !eyes.kept.lock().unwrap().is_empty());
        if let Some((_, full, best)) = eyes.kept.lock().unwrap().pop() {
            detail.push(compare((size, &bgra), (full, &best)));
        }
    }

    // Dragged to and fro in it, sixty times a second.
    let before = shown(all).len();
    let mut waits = Vec::new();
    for i in 0..150 {
        let x = (f64::from(i) / 150.0 * std::f64::consts::TAU).cos() * -0.5 + 0.5;
        let (asked, n) = (Instant::now(), shown(all).len());
        player.ask(Ask::Seek { at: time(from + (to - from) * x), drag: true });
        let mut there = None;
        until(0.0166, &|| shown(all).len() > n);
        if shown(all).len() > n {
            there = Some(asked.elapsed().as_secs_f64() * 1e3);
        }
        until(0.0166 - asked.elapsed().as_secs_f64(), &|| false);
        waits.push(there.unwrap_or(99.0));
    }
    let some = shown(all).split_off(before);
    let small = some.iter().filter(|s| s.1.rough).count();
    print!(" | {:3}/150 {small:3} {}", some.len(), spread(waits));
    player.ask(Ask::Seek { at: time(from), drag: false });
    sleep(Duration::from_millis(400));

    // Here and there.
    let mut waits = Vec::new();
    for i in 1..15u32 {
        let at = time(from + (to - from) * f64::from(i * 7_919 % 1_000) / 1_000.0);
        let (asked, n) = (Instant::now(), shown(all).len());
        player.ask(Ask::Seek { at, drag: false });
        until(5.0, &|| shown(all).len() > n);
        waits.push(asked.elapsed().as_secs_f64() * 1e3);
        sleep(Duration::from_millis(60));
    }
    print!(" | {}", spread(waits));
    let n = detail.len().max(1) as f64;
    let (fine, db) = detail.iter().fold((0.0, 0.0), |a, d| (a.0 + d.0 / n, a.1 + d.1 / n));
    println!(" | {:.0} % {db:.1} dB", fine * 100.0);
}

/// How much of the fine detail of the second is in the first, and how close
/// they are, in dB.
fn compare(a: ([u32; 2], &[u8]), b: ([u32; 2], &[u8])) -> (f64, f64) {
    let grey = |(size, bgra): ([u32; 2], &[u8]), to: [u32; 2]| {
        let one = |p: &[u8; 4]| {
            ((u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) >> 8) as u8
        };
        let grey: Vec<u8> = bgra.as_chunks::<4>().0.iter().map(one).collect();
        let p = image::GrayImage::from_raw(size[0], size[1], grey).unwrap();
        if size == to {
            return p;
        }
        image::imageops::resize(&p, to[0], to[1], image::imageops::FilterType::Triangle)
    };
    let (a, b) = (grey(a, b.0), grey(b, b.0));
    let fine = |p: &image::GrayImage| {
        let (w, h) = p.dimensions();
        let at = |x: u32, y: u32| f64::from(p.get_pixel(x, y).0[0]);
        let mut sum = 0.0;
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let round = at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1);
                sum += (4.0 * at(x, y) - round).abs();
            }
        }
        sum
    };
    let off = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2));
    let off = off.sum::<f64>() / a.as_raw().len() as f64;
    (fine(&a) / fine(&b), 10.0 * (255.0f64 * 255.0 / off.max(1e-3)).log10())
}
