//! Every film in `tests/films` carries the number of each picture along its
//! top edge, so "the right one" is something a test can read.

use super::*;
use crate::picture::Pixels;

mod kinds;

fn film(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name)
}

/// Who can be tried on this computer.
fn readers() -> Vec<By> {
    let mut all = Vec::new();
    if cfg!(windows) {
        all.push(By::Windows);
    }
    if ffmpeg().is_some() {
        all.push(By::Ffmpeg);
    }
    all
}

/// The number a picture carries: eight fields, the lowest bit on the left.
fn number(p: &Picture) -> usize {
    let [w, h] = p.size.map(|n| n as usize);
    (0..8)
        .filter(|bit| {
            let (x, y) = ((bit * 2 + 1) * w / 16, h / 8);
            match &p.pixels {
                Pixels::Yuv { y: all, stride, .. } => all[y * stride + x] > 126,
                Pixels::Rgba(all) => all[(y * w + x) * 4 + 1] > 126,
            }
        })
        .map(|bit| 1 << bit)
        .sum()
}

/// Red, green and blue in the middle of a corner's square.
fn corner(p: &Picture, right: bool, low: bool) -> [u8; 3] {
    let [w, h] = p.upright();
    let s = p.small([w, h]);
    let (x, y) = (if right { w - 8 } else { 8 }, if low { h - 8 } else { 8 });
    let i = ((y * w + x) * 4) as usize;
    [s.bgra[i + 2], s.bgra[i + 1], s.bgra[i]]
}

fn is_red(c: [u8; 3]) -> bool {
    c[0] > 215 && c[1] < 45 && c[2] < 45
}

fn is_blue(c: [u8; 3]) -> bool {
    c[2] > 215 && c[0] < 45 && c[1] < 45
}

const FILMS: [&str; 8] = [
    "numbers.mp4",
    "pieces.mp4",
    "late.mp4",
    "late.mkv",
    "uneven.mp4",
    "tv.mov",
    "numbers.webm",
    "ten.mp4",
];

fn open(name: &str, by: By) -> Option<Film> {
    match Film::open_by(&film(name), by) {
        Ok(f) => Some(f),
        // Only where Windows' own extension is missing.
        Err(e) if by == By::Windows && e.code == "no_codec" && name == "ten.mp4" => None,
        Err(e) => panic!("{name} by {by:?}: {e:?}"),
    }
}

#[test]
fn every_picture_in_its_order() {
    for by in readers() {
        for name in FILMS {
            let Some(mut f) = open(name, by) else { continue };
            f.rewind().unwrap();
            let mut last = i64::MIN;
            for want in 0..60 {
                let (at, p) = f.step().unwrap().unwrap_or_else(|| panic!("{name} {by:?}: {want}"));
                assert_eq!(number(&p), want, "{name} by {by:?}");
                assert!(at > last, "{name} by {by:?}: {want} at {at}");
                last = at;
            }
            assert!(f.step().unwrap().is_none(), "{name} by {by:?}: more than there are");
            // Again from the front, as for a second pass.
            f.rewind().unwrap();
            assert_eq!(f.step().unwrap().map(|(_, p)| number(&p)), Some(0), "{name} by {by:?}");
        }
    }
}

#[test]
fn the_graphics_card_gives_the_very_same_pictures() {
    let mut by_card = Vec::new();
    for name in FILMS {
        let open = |chip| Film::open_with(&film(name), &|f| f.size, chip).unwrap();
        let [mut card, mut plain] = [open(Chip { from: 0, stays: false }), open(Chip::NONE)];
        assert!(!plain.by_chip());
        if !card.by_chip() {
            continue;
        }
        by_card.push(name);
        assert_eq!(card.facts, plain.facts, "{name}");
        let same = |a: Option<(i64, Picture)>, b: Option<(i64, Picture)>, n: usize| {
            let ((at, a), (when, b)) = (a.unwrap(), b.unwrap());
            assert_eq!((at, a.size, a.turn, a.flip), (when, b.size, b.turn, b.flip), "{name}: {n}");
            let [a, b] = [a, b].map(|p| p.planes(p.upright()));
            assert!(a.y == b.y && a.u == b.u && a.v == b.v, "{name}: picture {n} is another one");
            assert_eq!(a.colours, b.colours, "{name}: {n}");
            at
        };
        // One after the other, and then here and there.
        card.rewind().unwrap();
        plain.rewind().unwrap();
        let all: Vec<_> =
            (0..60).map(|n| same(card.step().unwrap(), plain.step().unwrap(), n)).collect();
        assert!(card.step().unwrap().is_none(), "{name}");
        for n in [30, 3, 59, 17, 18, 21, 45, 0] {
            same(card.at(all[n]).unwrap(), plain.at(all[n]).unwrap(), n);
        }
    }
    println!("read by the graphics card: {by_card:?}");
}

#[test]
fn any_moment_gives_its_picture() {
    for by in readers() {
        for name in FILMS {
            let Some(mut f) = open(name, by) else { continue };
            f.rewind().unwrap();
            let mut at = Vec::new();
            while let Some((t, _)) = f.step().unwrap() {
                at.push(t);
            }
            let mut x = 7u64;
            let mut roll = |n: usize| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) as usize % n
            };
            // FFmpeg starts again for each jump, which takes a while.
            for _ in 0..if by == By::Ffmpeg { 4 } else { 60 } {
                let want = roll(60);
                let end = at.get(want + 1).copied().unwrap_or(at[want] + ticks::of(1, 30));
                // When it begins, in the middle, just before it is over.
                let t = [at[want], (at[want] + end) / 2, end - ticks::of(3, 1000)][roll(3)];
                let (from, p) = f.at(t).unwrap().unwrap();
                assert_eq!((number(&p), from), (want, at[want]), "{name} by {by:?} at {t}");
                // Two after each other, as when it plays.
                if want < 59 {
                    let p = f.at(at[want + 1]).unwrap().unwrap().1;
                    assert_eq!(number(&p), want + 1, "{name} by {by:?} after {want}");
                }
            }
            // Before the first and after the last.
            assert_eq!(number(&f.at(-ticks::SECOND).unwrap().unwrap().1), 0, "{name} by {by:?}");
            let p = f.at(ticks::SECOND * 100).unwrap().unwrap().1;
            assert_eq!(number(&p), 59, "{name} by {by:?}");
            assert_eq!(number(&f.at(at[30]).unwrap().unwrap().1), 30, "{name} by {by:?}");
        }
    }
}

#[test]
fn what_is_in_it() {
    for by in readers() {
        for name in FILMS {
            let Some(mut f) = open(name, by) else { continue };
            let p = f.at(0).unwrap().unwrap().1;
            assert!(
                is_red(corner(&p, false, true)),
                "{name} by {by:?}: {:?}",
                corner(&p, false, true)
            );
            assert!(
                is_blue(corner(&p, true, true)),
                "{name} by {by:?}: {:?}",
                corner(&p, true, true)
            );
            let facts = &f.facts;
            let near = |a: f64, b: f64| (a - b).abs() < 0.02;
            let rate = match name {
                "tv.mov" => 30_000.0 / 1001.0,
                "uneven.mp4" => 1.0 / (1.0 / 30.0 + 0.006),
                _ => 30.0,
            };
            assert!(near(facts.rate, rate), "{name} by {by:?}: {}", facts.rate);
            assert_eq!(facts.uneven, name == "uneven.mp4", "{name} by {by:?}");
            let end = ticks::seconds(facts.end);
            let want = if name.starts_with("late") { 2.5 } else { 2.0 };
            assert!((end - want).abs() < 0.08, "{name} by {by:?}: {end}");
            // Television's pixels are wider than high.
            let size = if name == "tv.mov" { [128, 64] } else { [96, 64] };
            assert_eq!(facts.size, size, "{name} by {by:?}");
            assert_eq!(facts.bits, if name == "ten.mp4" { 10 } else { 8 }, "{name} by {by:?}");
            let codec = match name {
                "ten.mp4" => "HEVC",
                "numbers.webm" => "VP9",
                _ => "H.264",
            };
            assert_eq!(facts.codec, codec, "{name} by {by:?}");
            let sound = facts.sound.as_ref().map(|s| (s.codec.as_str(), s.rate, s.channels));
            let want = match name {
                "numbers.webm" => Some(("Opus", 48_000, 2)),
                "tv.mov" => Some(("PCM", 8_000, 1)),
                "uneven.mp4" | "ten.mp4" => None,
                _ => Some(("AAC", 48_000, 2)),
            };
            assert_eq!(sound, want, "{name} by {by:?}");
        }
    }
}

#[test]
fn a_film_that_was_cut() {
    for by in readers() {
        let mut f = open("cut.mp4", by).unwrap();
        f.rewind().unwrap();
        for want in 21..60 {
            let (at, p) = f.step().unwrap().unwrap();
            assert_eq!(number(&p), want, "{by:?}");
            assert!((ticks::seconds(at) - (want - 21) as f64 / 30.0).abs() < 0.001, "{by:?} {at}");
        }
        assert!(f.step().unwrap().is_none());
        for (s, want) in [(1.0, 51), (0.0, 21), (0.05, 22), (0.31, 30), (0.0, 21)] {
            let p = f.at(ticks::from_seconds(s)).unwrap().unwrap().1;
            assert_eq!(number(&p), want, "{by:?} at {s}");
        }
    }
}

#[test]
fn a_phone_held_upright_is_upright() {
    for by in readers() {
        let mut f = open("turned.mp4", by).unwrap();
        assert_eq!(f.facts.size, [64, 96], "{by:?}");
        let p = f.at(ticks::SECOND).unwrap().unwrap().1;
        assert_eq!((number(&p), p.upright()), (30, [64, 96]), "{by:?}");
        // A quarter turn against the clock: what was at the lower left is at
        // the lower right, what was at the lower right at the upper right.
        assert!(is_red(corner(&p, true, true)), "{by:?}: {:?}", corner(&p, true, true));
        assert!(is_blue(corner(&p, true, false)), "{by:?}: {:?}", corner(&p, true, false));
    }
}

#[test]
fn what_is_wrong_is_said() {
    let dir = std::env::temp_dir().join(format!("bhippi-film-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let say = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        Film::open(&p).map(|mut f| {
            let mut n = 1;
            f.rewind().unwrap();
            while f.step().unwrap().is_some() {
                n += 1;
            }
            n - 1
        })
    };
    let all = std::fs::read(film("numbers.mp4")).unwrap();
    assert_eq!(say("whole.mp4", &all).unwrap(), 60);
    let code = |r: Result<usize, CommandError>| r.unwrap_err().code;
    assert_eq!(code(say("nothing.mp4", b"")), "empty_file");
    assert!(
        ["no_codec", "cannot_read", "damaged"].contains(&code(say("text.mp4", b"hello there")))
    );
    // The table is at the end, and gone.
    assert!(["damaged", "cannot_read", "no_codec"].contains(&code(say("half.mp4", &all[..5000]))));
    // Written in pieces: what is there can be seen.
    let pieces = std::fs::read(film("pieces.mp4")).unwrap();
    let n = say("some.mp4", &pieces[..pieces.len() * 7 / 10]).unwrap();
    assert!((15..60).contains(&n), "{n}");
    assert_eq!(code(say("sound.m4a", &std::fs::read(film("sound.m4a")).unwrap())), "no_picture");
    assert_eq!(code(say("bad.png", b"\x89PNG\r\n\x1a\nxxxxxxxx")), "damaged");
    assert_eq!(look(&dir.join("gone.mp4")).unwrap_err().code, "missing_file");
    assert_eq!(look(&dir).unwrap_err().code, "not_a_file");
    // Whatever it is, it is said in words, with the name of the file.
    let e = say("text.mp4", b"hello there").unwrap_err();
    assert!(e.message.contains("text.mp4") && !e.fix.is_empty(), "{e:?}");
    // Hundreds of files, each wrong in its own way: never a crash.
    let mut x = 5u64;
    let mut roll = |n: usize| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize % n
    };
    if cfg!(windows) {
        for _ in 0..60 {
            let mut b = all.clone();
            for _ in 0..1 + roll(8) {
                let at = roll(b.len());
                b[at] = roll(256) as u8;
            }
            let p = dir.join("wrong.mp4");
            std::fs::write(&p, &b).unwrap();
            if let Ok(mut f) = Film::open_by(&p, By::Windows) {
                let _ = f.at(ticks::SECOND);
                let _ = f.at(0);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stills_and_moving_pictures() {
    use image::{Delay, Frame, Rgba, RgbaImage};
    let dir = std::env::temp_dir().join(format!("bhippi-still-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // See-through at the left.
    let half = RgbaImage::from_fn(40, 20, |x, _| Rgba([200, 30, 10, if x < 20 { 0 } else { 255 }]));
    half.save(dir.join("half.png")).unwrap();
    let mut f = Film::open(&dir.join("half.png")).unwrap();
    assert_eq!(
        (f.facts.kind, f.facts.size, f.facts.codec.as_str()),
        (Kind::Still, [40, 20], "PNG")
    );
    for t in [0, ticks::SECOND * 60] {
        let s = f.at(t).unwrap().unwrap().1.small([20, 10]);
        assert!(s.clear);
        assert_eq!((s.bgra[3], &s.bgra[19 * 4..20 * 4]), (0, &[10, 30, 200, 255][..]));
    }

    // Three pictures, each on for its own time.
    let out = std::fs::File::create(dir.join("three.gif")).unwrap();
    let mut gif = image::codecs::gif::GifEncoder::new(out);
    for (c, ms) in [(250, 100), (120, 400), (10, 100)] {
        let p = RgbaImage::from_pixel(16, 16, Rgba([c, c, c, 255]));
        gif.encode_frame(Frame::from_parts(p, 0, 0, Delay::from_numer_denom_ms(ms, 1))).unwrap();
    }
    drop(gif);
    let mut f = Film::open(&dir.join("three.gif")).unwrap();
    assert_eq!((f.facts.kind, f.facts.pictures), (Kind::Film, Some(3)));
    for (ms, want) in
        [(0, 250), (99, 250), (100, 120), (499, 120), (500, 10), (50, 250), (9000, 10)]
    {
        // Just inside it: a time a hair early means the next one.
        let p = f.at(ticks::of(ms, 1000) - if ms % 100 == 99 { ticks::of(2, 1000) } else { 0 });
        let s = p.unwrap().unwrap().1.small([4, 4]);
        assert!(s.bgra[1].abs_diff(want) < 6, "{ms}: {}", s.bgra[1]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An agent makes a film anew under the same name while somebody looks at
/// it: whoever reads may not be in the way.
#[test]
fn a_film_in_use_can_be_written_anew() {
    let folder = std::env::temp_dir().join(format!("bhippi-in-use-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("out.mp4");
    std::fs::copy(film("numbers.mp4"), &path).unwrap();
    let mut open = Film::open(&path).unwrap();
    let sound = crate::sound::held_open(&path);
    assert_eq!(number(&open.at(0).unwrap().unwrap().1), 0);

    // Written over, as FFmpeg does it.
    let other = std::fs::read(film("turned.mp4")).unwrap();
    std::fs::write(&path, &other).unwrap();
    let new = look(&path).unwrap();
    assert_ne!(new.size, open.facts.size);
    // And replaced by another file, as many programs do it.
    std::fs::copy(film("uneven.mp4"), folder.join("new.mp4")).unwrap();
    std::fs::rename(folder.join("new.mp4"), &path).unwrap();
    assert!(look(&path).unwrap().uneven);
    drop((open, sound));
    std::fs::remove_dir_all(&folder).unwrap();
}
