//! The process that looks is this very test program, told by its environment
//! what to be.

use std::io::{BufWriter, stdin, stdout};

use super::*;
use crate::export::tests::Folder;
use crate::reader::Film;
use crate::sound;

const BE: &str = "BHIPPI_GLANCE_BE";
const LONG: Duration = Duration::from_secs(60);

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

fn glances() -> Glances {
    let args = ["--exact", "glance::tests::as_another_process", "--ignored", "--nocapture"];
    Glances::new(Program {
        exe: std::env::current_exe().unwrap(),
        args: args.map(String::from).to_vec(),
        env: vec![(BE.into(), "1".into())],
        limit: Some(90),
        quiet: true,
    })
}

fn of(folder: &Folder, commands: &str) -> Of {
    let video = folder.video([96, 64], commands);
    Of { text: file(&video), base: folder.0.clone(), copies: folder.at("cache") }
}

fn file(video: &bhippi_video::Video) -> String {
    bhippi_video::file::write(video)
}

/// The picture a test film has at its own picture `n`.
fn own(folder: &Folder, name: &str, n: i64) -> Vec<u8> {
    let mut film = Film::open(&folder.at(name)).unwrap();
    let at = crate::ticks::begin(n, bhippi_video::Rate::USUAL) + crate::ticks::SECOND / 500;
    let (_, p) = film.at(at).unwrap().unwrap();
    let mut out = vec![0; 96 * 64 * 4];
    p.planes([96, 64]).paint([96, 64], &mut out);
    out
}

fn far(a: &[u8], b: &[u8]) -> f64 {
    let all = a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>();
    all / a.len() as f64
}

#[test]
fn moments_come_as_they_are_asked_for() {
    let here = Folder::new("glance", &["numbers.mp4"]);
    let g = glances();
    let of = of(&here, "clip_add source=numbers.mp4 at=0 id=n\ntitle_add \"Hi\" at=1 length=0.5");
    let shots = g.look(&of, &[3.0, 20.0, 9.0, 3.0], [96, 64], LONG).unwrap();
    assert_eq!(shots.iter().map(|s| s.at).collect::<Vec<_>>(), [3.0, 20.0, 9.0, 3.0]);
    for s in &shots {
        assert_eq!(s.lost, None);
        let near = far(&s.bgra, &own(&here, "numbers.mp4", s.at as i64));
        assert!(near < 3.0, "{}: {near}", s.at);
        assert!(far(&s.bgra, &own(&here, "numbers.mp4", s.at as i64 + 1)) > near, "{}", s.at);
    }
    assert_eq!(shots[0].bgra, shots[3].bgra);
    // Another size, and words on it.
    let big = g.look(&of, &[35.0], [192, 128], LONG).unwrap().remove(0);
    assert_eq!((big.size, big.bgra.len()), ([192, 128], 192 * 128 * 4));
    assert!(g.runs());
    assert_eq!(g.look(&of, &[], [96, 64], LONG).unwrap(), []);
    let left = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    let mine = format!("{NAME}-{}-", std::process::id());
    let left = left.filter(|f| f.file_name().to_string_lossy().starts_with(&mine)).count();
    assert!(left <= 2, "{left} files are left");
}

#[test]
fn a_file_that_changed_is_seen_anew() {
    let here = Folder::new("glance-new", &["numbers.mp4", "cut.mp4"]);
    let g = glances();
    let of = of(&here, "clip_add source=numbers.mp4 at=0 id=n");
    let one = g.look(&of, &[5.0], [96, 64], LONG).unwrap().remove(0);
    // Whoever reads it still lets go of it with the next look.
    let new = std::fs::read(here.at("cut.mp4")).unwrap();
    std::fs::write(here.at("numbers.mp4"), new).unwrap();
    let two = g.look(&of, &[5.0], [96, 64], LONG).unwrap().remove(0);
    assert!(far(&one.bgra, &two.bgra) > 1.0);
}

#[test]
fn what_is_heard_comes_as_a_file() {
    let here = Folder::new("glance-hear", &["tv.mov", "sound.m4a"]);
    let g = glances();
    let of = of(&here, "clip_add source=tv.mov at=0\nclip_add source=sound.m4a at=0");
    let to = here.at("mix.wav");
    let hear = |lost: &str| {
        let why = g.hear(&of, [0.5, 1.5], &to, LONG).unwrap();
        assert!(why.as_deref().unwrap_or_default().contains(lost), "{why:?}");
        let mut all = Vec::new();
        sound::decode(&to, |s, _| {
            all.extend_from_slice(s);
            true
        })
        .unwrap();
        assert_eq!(all.len(), 48_000);
        all.iter().flatten().map(|v| f64::from(v.abs())).sum::<f64>() / 96_000.0
    };
    let both = hear("");
    assert!(both > 0.001, "{both}");
    // What is not there any more is said, and the rest is heard.
    std::fs::remove_file(here.at("sound.m4a")).unwrap();
    let rest = hear("sound.m4a");
    assert!(rest > 0.001 && (rest - both).abs() > 1e-5, "{rest} of {both}");
}

/// Two parts of one film with a cut in it, and what the rest gives.
#[test]
fn what_is_in_a_film_is_found() {
    let here = Folder::new("glance-study", &["numbers.mp4", "sound.m4a"]);
    std::fs::copy(here.at("numbers.mp4"), here.at("deadly.mp4")).unwrap();
    std::fs::write(here.at("words.mp4"), "no film at all").unwrap();
    let g = glances();
    let names = ["numbers.mp4", "deadly.mp4", "sound.m4a", "words.mp4"];
    let files: Vec<_> = names.iter().map(|n| (here.at(n), 0.0)).collect();
    let all = g.study(&files, &here.at("cache"), LONG).unwrap();
    let Some(Studied::Shots(film, _)) = &all[0] else { panic!("{all:?}") };
    assert!(film.is_whole() && !film.shots.is_empty(), "{film:?}");
    assert_eq!(film.shots[0].from, 0.0);
    let ends = film.shots.windows(2).all(|s| s[0].to == s[1].from);
    assert!(ends && (film.shots.last().unwrap().to - film.to).abs() < 1e-9, "{film:?}");
    assert!(matches!(&all[1], Some(Studied::Not(t)) if t.code == "broken_file"), "{all:?}");
    let Some(Studied::Shots(sound, _)) = &all[2] else { panic!("{all:?}") };
    assert!(sound.shots.is_empty() && sound.is_whole());
    assert!(matches!(&all[3], Some(Studied::Not(_))), "{all:?}");
    // With no time there is nothing, and it goes on where it stopped.
    let none = g.study(&files[..1], &here.at("cache"), Duration::ZERO).unwrap();
    assert_eq!(none, [None]);
    let rest = g.study(&[(here.at("numbers.mp4"), 1.0)], &here.at("cache"), LONG).unwrap();
    let Some(Studied::Shots(rest, _)) = &rest[0] else { panic!("{rest:?}") };
    assert!(rest.is_whole() && rest.shots[0].from == 1.0, "{rest:?}");
}

#[test]
fn a_film_that_kills_its_reader_is_left_out() {
    let here = Folder::new("glance-dead", &["numbers.mp4"]);
    std::fs::copy(here.at("numbers.mp4"), here.at("deadly.mp4")).unwrap();
    let g = glances();
    let of = of(
        &here,
        "clip_add source=numbers.mp4 at=0 length=1\nclip_add source=deadly.mp4 at=1 length=1",
    );
    let shots = g.look(&of, &[5.0, 35.0], [96, 64], LONG).unwrap();
    assert_eq!(shots[0].lost, None);
    let why = shots[1].lost.as_deref().unwrap();
    assert!(why.contains("deadly.mp4"), "{why}");
}

#[test]
fn of_several_only_the_deadly_ones_are_left_out() {
    let here = Folder::new("glance-two", &["numbers.mp4", "cut.mp4"]);
    for f in ["a", "b"] {
        std::fs::create_dir(here.at(f)).unwrap();
        std::fs::copy(here.at("numbers.mp4"), here.at(f).join("deadly.mp4")).unwrap();
    }
    let g = glances();
    let all = ["numbers.mp4", "a/deadly.mp4", "cut.mp4", "b/deadly.mp4"];
    let all = all.map(|f| format!("clip_add source=\"{f}\" length=1"));
    let of = of(&here, &all.join("\n"));
    let shots = g.look(&of, &[5.0, 35.0, 65.0, 95.0], [96, 64], LONG).unwrap();
    let lost: Vec<_> = shots.iter().map(|s| s.lost.is_some()).collect();
    assert_eq!(lost, [false, true, false, true]);
    // And it is known from then on.
    let begun = Instant::now();
    assert!(g.look(&of, &[36.0], [96, 64], LONG).unwrap()[0].lost.is_some());
    assert!(begun.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_video_that_cannot_be_read_says_so() {
    let here = Folder::new("glance-bad", &[]);
    let of = Of { text: "{".into(), base: here.0.clone(), copies: here.at("cache") };
    let e = glances().look(&of, &[0.0], [96, 64], LONG).unwrap_err();
    assert_eq!(e.code, "bad_video");
}
