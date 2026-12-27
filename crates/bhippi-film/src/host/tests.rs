//! The other process is this very test program, told by its environment what
//! to be.

use std::io::{BufWriter, stdin, stdout};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use bhippi_video::commands::{World, run};
use bhippi_video::doc::{Facts, Video};
use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::*;
use crate::copy::Cache;
use crate::play::{Remote, Screen, serve};
use crate::talk::{Ask, Said, Say, line};
use crate::ticks::SECOND;
use crate::work::{self, Copies, Job, Kind, State};

const BE: &str = "BHIPPI_FILM_BE";
/// Ends it as a fault would.
const DIE: i64 = 666;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Number {
    n: i64,
}

impl Word for Number {
    fn replaces(&self, before: &Self) -> bool {
        // Those over a thousand are only worth something when they are new.
        self.n > 1_000 && before.n > 1_000
    }

    fn line(self) -> String {
        line(&self)
    }
}

struct Dark;

impl Screen for Dark {
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64 {
        paint(&mut vec![0; (size[0] * size[1] * 4) as usize]);
        1
    }
}

/// Not a test: what the others start.
#[test]
#[ignore = "started by the other tests"]
fn as_another_process() {
    // The test program has begun a line of its own.
    println!();
    match std::env::var(BE).as_deref() {
        Ok("echo") => {
            for text in stdin().lock().lines() {
                let word: Number = serde_json::from_str(&text.unwrap()).unwrap();
                if word.n == DIE {
                    std::process::abort();
                }
                println!("something else, not for anybody");
                print!("{}", line(&word));
                stdout().flush().unwrap();
            }
        }
        Ok("player") => serve(Dark, stdin().lock(), stdout()),
        Ok("work") => work::serve(stdin().lock(), BufWriter::new(stdout()), 2),
        _ => return,
    }
    if let Ok(file) = std::env::var("BHIPPI_FILM_BYE") {
        std::fs::write(file, "bye").unwrap();
    }
    std::process::exit(0);
}

fn program(be: &str) -> Program {
    let args = ["--exact", "host::tests::as_another_process", "--ignored", "--nocapture"];
    Program {
        exe: std::env::current_exe().unwrap(),
        args: args.map(String::from).to_vec(),
        env: vec![(BE.into(), be.into())],
        limit: Some(90),
        quiet: false,
    }
}

fn film(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name)
}

/// The next thing that is heard, or that nothing comes.
#[track_caller]
fn next<T>(all: &Receiver<T>) -> T {
    all.recv_timeout(Duration::from_secs(30)).expect("nothing more was heard")
}

fn until<T>(all: &Receiver<T>, there: impl Fn(&T) -> bool) -> T {
    loop {
        let heard = next(all);
        if there(&heard) {
            return heard;
        }
    }
}

#[test]
fn it_hears_everything_and_gets_up_again() {
    let (tell, all) = channel();
    let host = Host::start(program("echo"), move |h: Heard<Number>| drop(tell.send(h)));
    // Long before it runs.
    (1..=5).for_each(|n| host.say(Number { n }));
    [2_000, 3_000, 4_000].into_iter().for_each(|n| host.say(Number { n }));
    assert!(matches!(next(&all), Heard::Begun { again: false }));
    for want in [1, 2, 3, 4, 5, 4_000] {
        let Heard::Said(word) = next(&all) else { panic!("{want}") };
        assert_eq!(word.n, want);
    }
    for _ in 0..2 {
        host.say(Number { n: DIE });
        assert!(matches!(next(&all), Heard::Begun { again: true }));
        host.say(Number { n: 7 });
        assert!(matches!(next(&all), Heard::Said(Number { n: 7 })));
    }
}

#[test]
fn it_is_given_up_when_it_dies_and_dies() {
    let (tell, all) = channel();
    let host = Host::start(program("echo"), move |h: Heard<Number>| drop(tell.send(h)));
    let mut begun = 0;
    let why = loop {
        match next(&all) {
            Heard::Begun { .. } => begun += 1,
            Heard::Lost(why) => break why,
            Heard::Said(_) => unreachable!(),
        }
        host.say(Number { n: DIE });
    };
    assert_eq!(begun, DEATHS, "{why}");
    let none = Program { exe: "no such program".into(), ..program("echo") };
    let (tell, all) = channel();
    let _host = Host::<Number>::start(none, move |h: Heard<Number>| drop(tell.send(h)));
    assert!(matches!(next(&all), Heard::Lost(_)));
}

#[test]
fn it_ends_when_nobody_needs_it() {
    let file = std::env::temp_dir().join(format!("bhippi-film-bye-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut program = program("echo");
    program.env.push(("BHIPPI_FILM_BYE".into(), file.display().to_string()));
    let (tell, all) = channel();
    let host = Host::<Number>::start(program, move |h: Heard<Number>| drop(tell.send(h)));
    next(&all);
    drop(host);
    let begun = Instant::now();
    while !file.exists() {
        assert!(begun.elapsed() < Duration::from_secs(10), "it goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_film_that_kills_the_player() {
    let (tell, all) = channel();
    let player = Remote::start(program("player"), move |s| drop(tell.send(s)));
    let until = |film: u64, there: &dyn Fn(&Say) -> bool| {
        until(&all, |s: &Said| s.film == film && there(&s.say)).say
    };
    let open =
        |number, name: &str| Ask::Open { film: number, path: film(name), copies: None, at: 0 };
    player.ask(Ask::Room { size: [96, 64] });
    player.ask(open(1, "uneven.mp4"));
    until(1, &|s| matches!(s, Say::Opened { .. }));
    until(1, &|s| matches!(s, Say::Shown(_)));
    player.ask(open(2, "deadly.mp4"));
    let Say::Failed { error } = until(2, &|s| matches!(s, Say::Failed { .. })) else { panic!() };
    assert_eq!(error.code, "player_died");
    // Another one, as if nothing had been.
    player.ask(open(3, "uneven.mp4"));
    until(3, &|s| matches!(s, Say::Opened { .. }));
    let Say::Shown(shown) = until(3, &|s| matches!(s, Say::Shown(_))) else { panic!() };
    assert_eq!((shown.number, shown.size), (Some(0), [96, 64]));
    player.ask(Ask::Step { by: 7 });
    until(3, &|s| matches!(s, Say::Shown(s) if s.number == Some(7)));
}

/// Every file is two seconds long and looks well.
struct Any;
impl World for Any {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        Ok((path.into(), Facts { seconds: Some(2.0), picture: Some([72, 48]), sound: false }))
    }
}

/// In a video only the one file is missing that does it.
#[test]
fn a_video_with_a_film_that_kills_the_player() {
    let (tell, all) = channel();
    let player = Remote::start(program("player"), move |s| drop(tell.send(s)));
    let shows = |n: u32| {
        let there = |s: &Said| match &s.say {
            Say::Failed { error } => panic!("{error:?}"),
            Say::Reads { .. } | Say::Behind => panic!("nobody else is to hear that"),
            Say::Shown(s) => s.number == Some(n),
            _ => false,
        };
        until(&all, there)
    };
    let changed = |v: &Arc<Video>, all: &str| run(v, &Any, all).unwrap().video;
    let v = changed(
        &Arc::new(Video::new("t", [72, 48], Rate::USUAL)),
        "source_add file=numbers.mp4 id=n\nsource_add file=deadly.mp4 id=d
clip_add source=n at=0 length=1s id=a\nclip_add source=d at=1s length=1s id=b",
    );
    player.video(1, v.clone(), (&film(""), None), None, 0);
    shows(0);
    player.ask(Ask::Seek { at: SECOND * 3 / 2, drag: false });
    // It dies, comes back and stands where it was.
    let gone = |s: &Said| matches!(s.say, Say::Playing { on: false, at } if at == SECOND * 3 / 2);
    until(&all, gone);
    shows(45);
    player.ask(Ask::Step { by: -30 });
    shows(15);
    // It still hears of every change, however many there are at once.
    let mut now = v;
    for i in 0..50 {
        now = changed(&now, &format!("clip_trim b length={}f", 10 + i));
        player.change(now.clone());
    }
    player.ask(Ask::Step { by: 1_000 });
    shows(88);
    // Never the same video under another number, nor one after it is closed.
    player.video(2, now, (&film(""), None), None, SECOND / 2);
    assert_eq!(shows(15).film, 2);
}

#[test]
fn copies_one_after_the_other() {
    let root = std::env::temp_dir().join(format!("bhippi-film-work-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (tell, all) = channel();
    let copies = Copies::new(program("work"), move |j, s| drop(tell.send((j.clone(), s.clone()))));
    let job = |kind, name: &str| Job { kind, path: film(name), copies: root.clone() };
    let good = [
        job(Kind::Copy, "numbers.mp4"),
        job(Kind::Look, "uneven.mp4"),
        job(Kind::Look, "numbers.mp4"),
        job(Kind::Look, "sound.m4a"),
        job(Kind::Copy, "sound.m4a"),
    ];
    let bad = [job(Kind::Copy, "deadly.mp4"), job(Kind::Look, "make.py")];
    for j in good.iter().chain(&bad) {
        assert_eq!(copies.want(j), State::Waiting);
    }
    // Wanted twice, made once.
    copies.want(&good[0]);
    let mut left = good.len() + bad.len();
    let mut sound = false;
    while left > 0 {
        let (j, s) = next(&all);
        sound |= j == good[0] && matches!(s, State::Working { sound: true, .. });
        match s {
            State::Done(facts) => {
                assert!(good.contains(&j), "{j:?}");
                let seen = !j.path.ends_with("sound.m4a");
                assert_eq!(facts.pictures, seen.then_some(60));
                assert_eq!(work::there(&j), Some(facts));
            }
            State::Failed(e) => {
                assert!(bad.contains(&j), "{j:?} {e:?}");
                assert_eq!(e.code == "reader_died", j == bad[0], "{e:?}");
            }
            _ => continue,
        }
        left -= 1;
    }
    assert!(sound, "the sound can be used before the pictures");
    let entry = work::entry(&root, &film("numbers.mp4")).unwrap();
    assert_eq!(entry.look().unwrap().count(), 32);
    copies.rest();
    // Once more: it is there already.
    assert_eq!(copies.want(&good[0]), State::Waiting);
    until(&all, |(j, s)| j == &good[0] && matches!(s, State::Done(_)));
    copies.clean(&root, 0);
    let begun = Instant::now();
    while Cache::new(&root, 0).entry(&film("numbers.mp4")).unwrap().facts().is_some() {
        assert!(begun.elapsed() < Duration::from_secs(10), "nothing is cleaned");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(copies);
    let _ = std::fs::remove_dir_all(&root);
}
