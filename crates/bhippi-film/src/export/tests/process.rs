//! The process that exports is this very test program, told by its
//! environment what to be.

use std::io::{BufWriter, stdin, stdout};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::again::FIVE;
use super::*;
use crate::export::{Export, Exports, State, offered, serve};
use crate::host::Program;

const BE: &str = "BHIPPI_EXPORT_BE";

/// Not a test: what the others start.
#[test]
#[ignore = "started by the other tests"]
fn as_another_process() {
    if std::env::var(BE).is_err() {
        return;
    }
    // The test program has begun a line of its own.
    println!();
    serve(stdin().lock(), BufWriter::new(stdout()));
    std::process::exit(0);
}

fn program() -> Program {
    let args =
        ["--exact", "export::tests::process::as_another_process", "--ignored", "--nocapture"];
    Program {
        exe: std::env::current_exe().unwrap(),
        args: args.map(String::from).to_vec(),
        env: vec![(BE.into(), "1".into())],
        limit: Some(90),
        quiet: true,
    }
}

/// All exports, and what is heard of them.
fn desk(program: Program) -> (Exports, Receiver<Export>) {
    let (to, from) = channel();
    let to = Mutex::new(to);
    let tell = move |e: &Export| drop(to.lock().unwrap().send(e.clone()));
    (Exports::new(program, tell), from)
}

/// Waits until this is heard of that export.
#[track_caller]
fn until(all: &Receiver<Export>, id: u64, there: impl Fn(&Export) -> bool) -> Export {
    let begun = Instant::now();
    loop {
        let left = Duration::from_secs(60).saturating_sub(begun.elapsed());
        let e = all.recv_timeout(left).expect("nothing more was heard");
        if e.id == id && there(&e) {
            return e;
        }
    }
}

fn files(e: &Export) -> Vec<Done> {
    e.files.iter().map(|f| done(f.clone().expect("it is over"))).collect()
}

/// The process ends by itself when there is nothing left to do.
#[track_caller]
fn rests(exports: &Exports) {
    let begun = Instant::now();
    while exports.runs() {
        assert!(begun.elapsed() < Duration::from_secs(5), "the process still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn exports_are_made_one_after_the_other_by_another_process() {
    let here = Folder::new("process", &["numbers.mp4"]);
    let (exports, all) = desk(program());
    assert!(!exports.runs() && exports.all().is_empty(), "nobody asked for anything");
    let v = here.video(SMALL, ALL);
    let file = |name: &str| File::new(here.at("out").join(name), SMALL, Format::H264);
    let one = exports.start(here.order(&v, vec![file("a.mp4"), file("b.gif.mp4")]));
    let two = exports.start(here.order(&v, vec![File::new("x.mp4", [1, 1], Format::H264)]));
    let three = exports.start(here.order(&v, vec![file("a.mp4")]));
    assert_eq!(exports.get(three).unwrap().state, State::Waiting);
    assert!(exports.busy());
    let e = until(&all, one, |e| e.state.over());
    assert_eq!(e.state, State::Done);
    let done = files(&e);
    assert_eq!((done[0].path.clone(), done[0].pictures), (here.at("out/a.mp4"), 60));
    assert_eq!(numbers(&done[0].path, Rate::USUAL), (0..60).collect::<Vec<_>>());
    let State::Failed(error) = until(&all, two, |e| e.state.over()).state else { panic!() };
    assert_eq!(error.code, "bad_size");
    let e = until(&all, three, |e| e.state.over());
    assert_eq!(files(&e)[0].path, here.at("out/a 2.mp4"));
    assert_eq!(files(&e)[0].kept, [1, 1], "nothing had to be made for it");
    rests(&exports);
    let states: Vec<bool> = exports.all().iter().map(|e| e.state == State::Done).collect();
    assert_eq!((states, exports.busy()), (vec![true, false, true], false));
    exports.forget(two);
    assert_eq!(exports.all().len(), 2);
}

#[test]
fn it_waits_stops_and_goes_on() {
    let here = Folder::new("waits", &["numbers.mp4"]);
    let (exports, all) = desk(program());
    let v = here.video(SMALL, FIVE);
    let film = File::new(here.at("out/a.mp4"), [1440, 960], Format::H264);
    let id = exports.start(here.order(&v, vec![film]));
    let State::Working(now) =
        until(&all, id, |e| matches!(&e.state, State::Working(n) if n.picture > 30)).state
    else {
        panic!()
    };
    assert_eq!((now.pictures, &now.each), (300, &vec![now.part]));
    exports.pause(id, true);
    std::thread::sleep(Duration::from_millis(700));
    while all.try_recv().is_ok() {}
    let State::Paused(before) = exports.get(id).unwrap().state else { panic!() };
    std::thread::sleep(Duration::from_millis(500));
    assert!(all.try_recv().is_err(), "it does not go on");
    // On again, one picture at a time.
    exports.quiet(true);
    exports.pause(id, false);
    let on = |e: &Export| matches!(&e.state, State::Working(n) if n.picture > before.picture);
    let e = until(&all, id, on);
    assert!(e.files[0].is_none());
    exports.quiet(false);
    // Stopped once a piece is there: that one stays.
    let there = |e: &Export| {
        let all = here.list("cache/pieces");
        matches!(e.state, State::Working(_))
            && all.iter().filter(|n| n.ends_with(".piece")).count() > 3
    };
    until(&all, id, there);
    exports.stop(id);
    assert_eq!(exports.get(id).unwrap().state, State::Stopped);
    rests(&exports);
    assert_eq!((here.list("out"), exports.get(id).unwrap().state), (vec![], State::Stopped));
    exports.again(id);
    let e = until(&all, id, |e| e.state.over());
    let d = &files(&e)[0];
    assert!(d.kept[0] > 0, "{:?}", d.kept);
    assert_eq!(numbers(&d.path, Rate::USUAL), (0..300).map(|n| n % 60).collect::<Vec<_>>());
    exports.again(id);
    assert_eq!(exports.get(id).unwrap().state, State::Done, "there is nothing to do");
}

#[test]
fn a_film_that_kills_it_is_said_by_name_and_the_next_one_is_made() {
    let here = Folder::new("dies", &["numbers.mp4"]);
    fs::copy(here.at("numbers.mp4"), here.at("deadly.mp4")).unwrap();
    let (exports, all) = desk(program());
    let of = |film: &str| here.video(SMALL, &format!("clip_add source={film} at=0"));
    let file = |name: &str| vec![File::new(here.at("out").join(name), SMALL, Format::H264)];
    let bad = exports.start(here.order(&of("deadly.mp4"), file("a.mp4")));
    let good = exports.start(here.order(&of("numbers.mp4"), file("b.mp4")));
    let e = until(&all, bad, |e| e.state.over());
    let State::Failed(error) = &e.state else { panic!("{:?}", e.state) };
    assert_eq!((&*error.code, e.deaths), ("export_died", 3));
    assert!(error.message.contains("deadly.mp4") && !error.fix.is_empty(), "{error:?}");
    assert_eq!(until(&all, good, |e| e.state.over()).state, State::Done);
    rests(&exports);
    // Another film under that name, and it goes on.
    exports.stop(bad);
    assert!(matches!(exports.get(bad).unwrap().state, State::Failed(_)));
    assert_eq!(here.list("out"), ["b.mp4"]);
}

#[test]
fn a_process_that_dies_once_goes_on_by_itself() {
    let here = Folder::new("once", &["numbers.mp4"]);
    let (exports, all) = desk(program());
    let v = here.video(SMALL, FIVE);
    let film = File::new(here.at("out/a.mp4"), [1440, 960], Format::H264);
    let id = exports.start(here.order(&v, vec![film]));
    let there = |e: &Export| {
        let all = here.list("cache/pieces");
        matches!(e.state, State::Working(_))
            && all.iter().filter(|n| n.ends_with(".piece")).count() > 3
    };
    until(&all, id, there);
    exports.kill();
    let e = until(&all, id, |e| e.state.over());
    assert_eq!((&e.state, e.deaths), (&State::Done, 1));
    let d = &files(&e)[0];
    assert!(d.kept[0] > 0 && d.kept[1] == 5, "{:?}", d.kept);
    assert_eq!(numbers(&d.path, Rate::USUAL), (0..300).map(|n| n % 60).collect::<Vec<_>>());
    assert_eq!(here.list("out"), ["a.mp4"], "nothing is left of the first one");
}

#[test]
fn a_program_that_cannot_be_started_is_said() {
    let here = Folder::new("nobody", &["numbers.mp4"]);
    let nobody = Program { exe: here.at("nobody.exe"), ..program() };
    let (exports, all) = desk(nobody);
    let v = here.video(SMALL, ALL);
    let file = vec![File::new(here.at("a.mp4"), SMALL, Format::H264)];
    let id = exports.start(here.order(&v, file));
    let State::Failed(error) = until(&all, id, |e| e.state.over()).state else { panic!() };
    assert_eq!(error.code, "export_lost");
    let (to, from) = channel();
    exports.can(&here.at("app"), move |o| drop(to.send(o)));
    assert!(from.recv_timeout(Duration::from_secs(10)).unwrap().is_err());
}

#[test]
fn it_says_what_can_be_made_here() {
    let here = Folder::new("can", &[]);
    let (exports, _all) = desk(program());
    let ask = || {
        let (to, from) = channel();
        exports.can(&here.at("app"), move |o| drop(to.send(o)));
        from.recv_timeout(Duration::from_secs(60)).unwrap().unwrap()
    };
    let offers = ask();
    assert!(offers.iter().any(|o| o.format == Format::Gif && o.plain));
    assert_eq!(offered(&here.at("app")).as_ref(), Some(&offers));
    rests(&exports);
    assert_eq!(ask(), offers);
}
