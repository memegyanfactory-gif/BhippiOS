use std::path::PathBuf;

use super::*;

fn film(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name)
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("bhippi-film-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).unwrap();
        Self(f)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn all(threads: usize, stop: &AtomicBool, f: impl FnOnce(&Wish)) {
    f(&Wish { threads, say: &|_| {}, stop });
}

/// The number written along the top edge: eight fields, white is a one.
fn number(p: &Planes) -> usize {
    let [w, h] = p.size.map(|n| n as usize);
    let at = |i: usize| p.y[h / 8 * w + (i * 2 + 1) * w / 16];
    (0..8).filter(|i| at(*i) > 128).map(|i| 1 << i).sum()
}

/// A few pictures of each film, from all over it, each the right one.
#[test]
fn a_look_at_every_film() {
    let f = Folder::new("looks");
    let cache = Cache::new(&f.0, u64::MAX);
    for name in ["numbers.mp4", "uneven.mp4", "late.mkv", "cut.mp4", "numbers.webm"] {
        let to = cache.entry(&film(name)).unwrap();
        assert!(to.look().is_none());
        let mut facts = None;
        all(1, &AtomicBool::new(false), |w| facts = look(&film(name), &to, w).ok());
        let (facts, looks) = (facts.unwrap(), to.look().unwrap());
        // A number like 25.42… can change in its last digit on the way.
        let noted = to.facts().unwrap();
        assert!((noted.rate - facts.rate).abs() < 1e-9);
        assert_eq!(Facts { rate: facts.rate, ..noted }, facts);
        assert!((12..=32).contains(&looks.count()), "{name}: {}", looks.count());
        assert!(to.poster() < looks.count());
        let mut film = Film::open(&film(name)).unwrap();
        for i in 0..looks.count() {
            let (at, there) = film.at(looks.time(i)).unwrap().unwrap();
            assert_eq!(at, looks.time(i), "{name} {i}");
            let there = there.planes(looks.size);
            assert_eq!(number(&looks.picture(i).unwrap()), number(&there), "{name} {i}");
        }
        // From the front to the end.
        let (first, last) = (looks.time(0), looks.time(looks.count() - 1));
        let begin = film.at(0).unwrap().unwrap().0;
        assert!(first - begin < facts.end / 8, "{name}: from {first}, the film from {begin}");
        assert!(last > facts.end / 8 * 7, "{name}: until {last} of {}", facts.end);
        // A copy made afterwards leaves the best one what it is.
        let best = to.poster();
        to.note(&self::film(name), &facts).unwrap();
        assert_eq!(to.poster(), best);
    }
}

#[test]
fn every_picture_is_in_the_copy_at_its_time() {
    let f = Folder::new("pictures");
    let cache = Cache::new(&f.0, u64::MAX);
    let go = AtomicBool::new(false);
    for name in ["numbers.mp4", "uneven.mp4", "late.mp4", "cut.mp4", "numbers.webm"] {
        let to = cache.entry(&film(name)).unwrap();
        let last = Mutex::new(0.0f32);
        let say = |part: f32| {
            let mut last = last.lock().unwrap();
            assert!(part >= *last && part <= 1.0, "{part} after {last}");
            *last = part;
        };
        let facts = pictures(&film(name), &to, &Wish { threads: 3, say: &say, stop: &go }).unwrap();
        assert_eq!(*last.lock().unwrap(), 1.0);
        let copy = Strip::open(&to.pictures()).unwrap();
        let mut original = Film::open(&film(name)).unwrap();
        original.rewind().unwrap();
        let mut n = 0;
        while let Some((at, p)) = original.step().unwrap() {
            assert_eq!(copy.time(n), at, "{name} {n}");
            // In the middle of it, and a hair before it is over.
            let end = if n + 1 < copy.count() { copy.time(n + 1) } else { copy.end };
            for t in [at, (at + end) / 2, end - 1] {
                assert_eq!(copy.shown(t), n, "{name} {n}");
            }
            let (small, whole) = (copy.picture(n).unwrap(), p.planes(copy.size));
            assert_eq!(number(&small), number(&whole), "{name} {n}");
            n += 1;
        }
        assert_eq!((copy.count(), copy.end), (n, facts.end), "{name}");
        assert_eq!((copy.shown(-5), copy.shown(i64::MAX)), (0, n - 1));
        assert!(copy.picture(n).is_none());
        // One thumbnail for every half second that has a picture.
        let thumbs = Strip::open(&to.thumbs()).unwrap();
        let mut halves: Vec<i64> =
            (0..n).map(|i| copy.time(i).max(0) / (ticks::SECOND / 2)).collect();
        halves.dedup();
        assert_eq!(thumbs.count(), halves.len(), "{name}: {halves:?}");
        assert_eq!(thumbs.time(0), copy.time(0));
        assert!(thumbs.picture(thumbs.count() - 1).is_some());
        // Nothing half-made is left.
        assert!(std::fs::read_dir(to.pictures().parent().unwrap()).unwrap().count() == 2);
    }
}

#[test]
fn large_ones_become_small_and_stay_as_they_look() {
    let f = Folder::new("large");
    let source = f.0.join("large.png");
    image::RgbaImage::from_fn(2600, 1300, |x, y| {
        image::Rgba([(x / 11) as u8, (y / 6) as u8, 90, if x < 1300 { 255 } else { 128 }])
    })
    .save(&source)
    .unwrap();
    let to = Cache::new(f.0.join("c"), u64::MAX).entry(&source).unwrap();
    all(2, &AtomicBool::new(false), |w| {
        let facts = pictures(&source, &to, w).unwrap();
        assert_eq!((facts.kind, facts.size), (Kind::Still, [2600, 1300]));
    });
    let copy = Strip::open(&to.pictures()).unwrap();
    assert_eq!((copy.count(), copy.size), (1, [1920, 960]));
    let small = copy.picture(0).unwrap().small([192, 96]);
    let at = |x: usize, y: usize| &small.bgra[(y * 192 + x) * 4..][..4];
    let near = |p: &[u8], want: [i32; 4]| {
        assert!(p.iter().zip(want).all(|(a, b)| (i32::from(*a) - b).abs() < 9), "{p:?} {want:?}");
    };
    near(at(48, 48), [90, 108, 59, 255]);
    near(at(144, 24), [90, 54, 177, 128]);
}

#[test]
fn sound_can_be_played_from_anywhere() {
    let f = Folder::new("sound");
    let cache = Cache::new(&f.0, u64::MAX);
    for (name, sides) in [("numbers.mp4", 2), ("tv.mov", 1), ("sound.m4a", 2)] {
        let to = cache.entry(&film(name)).unwrap();
        let mut want = Vec::new();
        sound::decode(&film(name), |s, _| {
            want.extend_from_slice(s);
            true
        })
        .unwrap();
        all(1, &AtomicBool::new(false), |w| {
            assert_eq!(super::sound(&film(name), &to, w).unwrap(), want.len() as u64);
        });
        let tape = Tape::open(&to.sound()).unwrap();
        // Less than half of what plain samples take.
        let size = std::fs::metadata(to.sound()).unwrap().len();
        assert!(size < 24 + want.len() as u64 * sides, "{name} takes {size}");
        let n = want.len() as i64;
        for from in [0, 1, 48_000, -100, n - 50, n, n + 7] {
            let mut got = vec![[9.0; 2]; 200];
            tape.read(from, &mut got);
            for (i, g) in got.iter().enumerate() {
                let w = usize::try_from(from + i as i64).ok().and_then(|i| want.get(i));
                let w = w.copied().unwrap_or([0.0; 2]);
                let far = (g[0] - w[0]).abs().max((g[1] - w[1]).abs());
                assert!(far <= 0.5001 / 32_768.0, "{name} {from}: {far}");
            }
        }
        // The wave says the same as the samples, at every zoom.
        let waves = Waves::open(&to.waves()).unwrap();
        assert_eq!(waves.samples, n as u64);
        for (a, b) in [(0, 256), (0, n), (40_000, 60_000), (48_128, 48_640), (90_000, 91_000)] {
            let [low, high, loud] = waves.between(a as f64, b as f64);
            let some = want[a as usize..b as usize].iter().flatten();
            let most = some.clone().fold(0f32, |m, v| m.max(*v));
            let least = some.fold(0f32, |m, v| m.min(*v));
            // Never less than there is; a little more from the pieces beside.
            assert!(high >= most - 1e-3 && low <= least + 1e-3, "{name} {a} {b}");
            assert!((0.0..=1.0).contains(&loud) && loud <= high.max(-low) + 1e-3);
        }
        assert!(waves.between(96_500.0, 96_600.0)[1] < 0.02);
        assert_eq!(waves.between(9e9, 9e10), [0.0; 3]);
        assert_eq!(waves.between(5.0, 5.0), [0.0; 3]);
    }
}

#[test]
fn stopped_and_broken_ones_leave_nothing() {
    let f = Folder::new("stopped");
    let cache = Cache::new(&f.0, u64::MAX);
    let source = film("numbers.mp4");
    let to = cache.entry(&source).unwrap();
    all(2, &AtomicBool::new(true), |w| {
        assert_eq!(pictures(&source, &to, w).unwrap_err().code, "stopped");
        assert_eq!(super::sound(&source, &to, w).unwrap_err().code, "stopped");
    });
    assert_eq!(std::fs::read_dir(to.pictures().parent().unwrap()).unwrap().count(), 0);
    // Cut short, or something else altogether: it says so and goes on.
    all(2, &AtomicBool::new(false), |w| {
        pictures(&source, &to, w).unwrap();
        super::sound(&source, &to, w).unwrap();
    });
    let b = std::fs::read(to.pictures()).unwrap();
    let bad = f.0.join("bad");
    let mut x = 5u64;
    let mut roll = |n: usize| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize % n
    };
    for i in 0..300 {
        let mut b = b.clone();
        match i % 3 {
            0 => b.truncate(roll(b.len())),
            // In the list and in the tail.
            1 => {
                let at = b.len() - 1 - roll(1_400);
                b[at] = roll(256) as u8;
            }
            _ => {
                for _ in 0..40 {
                    let at = roll(b.len());
                    b[at] = roll(256) as u8;
                }
            }
        }
        std::fs::write(&bad, &b).unwrap();
        if let Ok(s) = Strip::open(&bad) {
            let _ = s.picture(roll(s.count()));
        }
        let _ = (Tape::open(&bad).is_ok(), Waves::open(&bad).is_ok());
    }
}

#[test]
fn copies_follow_their_film_and_make_room() {
    let f = Folder::new("cache");
    let cache = Cache::new(f.0.join("c"), 3_200);
    let entry = |name: &str, what: &[u8]| {
        let p = f.0.join(name);
        std::fs::write(&p, what).unwrap();
        (cache.entry(&p).unwrap(), p)
    };
    let facts = Facts {
        kind: Kind::Film,
        size: [4, 2],
        rate: 30.0,
        uneven: false,
        pictures: Some(7),
        end: 99,
        codec: "H.264".into(),
        bits: 8,
        sound: None,
        by: crate::reader::By::Windows,
    };
    let (a, path) = entry("a.mp4", b"one film");
    assert_eq!(a.facts(), None);
    a.note(&path, &facts).unwrap();
    assert_eq!(a.facts(), Some(facts.clone()));
    // Whoever remembered its key finds it without the film.
    assert_eq!(cache.kept(&a.key()), Some(a.clone()));
    assert_eq!(cache.kept("../somewhere"), None);
    // Moved: the same copy. Changed: another one.
    let moved = f.0.join("b.mp4");
    std::fs::rename(&path, &moved).unwrap();
    assert_eq!(cache.entry(&moved).unwrap(), a);
    let (other, _) = entry("b.mp4", b"another!");
    assert_ne!(other, a);
    // Three of a thousand bytes and more: the one not used for longest goes.
    let mut all = Vec::new();
    for (i, name) in ["x", "y", "z"].iter().enumerate() {
        let (e, p) = entry(name, name.as_bytes());
        e.note(&p, &facts).unwrap();
        std::fs::write(e.pictures(), [0; 1_000]).unwrap();
        let when = std::time::SystemTime::now() - std::time::Duration::from_secs(900 - i as u64);
        for file in std::fs::read_dir(e.pictures().parent().unwrap()).unwrap().flatten() {
            let file = std::fs::File::options().append(true).open(file.path()).unwrap();
            file.set_modified(when).unwrap();
        }
        all.push(e);
    }
    // Something of somebody else in the same place stays.
    std::fs::create_dir_all(f.0.join("c/notes")).unwrap();
    a.used();
    all[0].used();
    assert!(cache.size() > 3_200);
    assert!(cache.clean() > 1_000);
    assert!(cache.size() <= 3_200);
    let there: Vec<bool> = all.iter().map(|e| e.pictures().exists()).collect();
    assert_eq!(there, [true, false, true], "x was used again, y was the oldest then");
    assert!(a.facts().is_some() && f.0.join("c/notes").exists());
    assert_eq!(cache.clean(), 0);
    // Nobody needed it for weeks, and one of an older Bhippi: both go,
    // however much room there is.
    let note = |e: &Entry| e.pictures().with_file_name("about.json");
    for file in [note(&all[0]), all[0].pictures()] {
        let file = std::fs::File::options().append(true).open(file).unwrap();
        file.set_modified(std::time::SystemTime::now() - cache::AGE * 2).unwrap();
    }
    let text = std::fs::read_to_string(note(&all[2])).unwrap();
    std::fs::write(note(&all[2]), text.replace("\"version\"", "\"was\"")).unwrap();
    assert!(Cache::new(f.0.join("c"), u64::MAX).clean() > 2_000);
    assert!(a.facts().is_some() && all.iter().all(|e| !e.pictures().exists()));
    // Everything but what somebody has open.
    let (b, path) = entry("b", b"b");
    b.note(&path, &facts).unwrap();
    cache.clear(std::slice::from_ref(&b));
    assert!(a.facts().is_none() && b.facts().is_some() && f.0.join("c/notes").exists());
}

#[test]
fn long_films_get_smaller_pictures() {
    let facts = |minutes: i64, size, rate| Facts {
        kind: Kind::Film,
        size,
        rate,
        uneven: false,
        pictures: None,
        end: minutes * 60 * ticks::SECOND,
        codec: String::new(),
        bits: 8,
        sound: None,
        by: crate::reader::By::Windows,
    };
    assert_eq!(size(&facts(5, [1920, 1080], 30.0)).0, [960, 540]);
    assert_eq!(size(&facts(5, [1080, 1920], 60.0)).0, [540, 960]);
    assert_eq!(size(&facts(5, [640, 360], 30.0)).0, [640, 360]);
    let [w, h] = size(&facts(240, [1920, 1080], 24.0)).0;
    assert!((640..800).contains(&w) && (h * 16).abs_diff(w * 9) <= 18, "{w} {h}");
    assert_eq!(size(&facts(600, [1920, 1080], 60.0)).0, [480, 270]);
}

/// A look at a sound and its copy can be done in the same moment. Neither
/// gets into the way of the other, and nobody reads half of anything.
#[test]
fn two_that_finish_at_the_same_time() {
    let f = Folder::new("twice");
    let path = film("numbers.mp4");
    let to = Cache::new(&f.0, u64::MAX).entry(&path).unwrap();
    let facts = crate::reader::look(&path).unwrap();
    to.note(&path, &facts).unwrap();
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        let hands = [0, 1, 2].map(|_| {
            s.spawn(|| {
                for _ in 0..150 {
                    to.note(&path, &facts).unwrap();
                    let mut w = strip::Whole::new(&to.waves()).unwrap();
                    w.write(&[7; 5_000]).unwrap();
                    w.finish(None).unwrap();
                }
            })
        });
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                assert!(to.facts().is_some());
                if let Ok(there) = std::fs::read(to.waves()) {
                    assert_eq!(there.len(), 5_000);
                }
            }
        });
        let done: Vec<_> = hands.into_iter().map(|h| h.join()).collect();
        over.store(true, Ordering::Relaxed);
        assert!(done.iter().all(|d| d.is_ok()));
    });
    let left = std::fs::read_dir(to.waves().parent().unwrap()).unwrap();
    let left: Vec<_> = left.map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "nothing half made is left behind: {left:?}");
}

/// How much room a copy takes, how good it is, and how long making it and
/// reading from it take. The films are those of BHIPPI_FILMS (`;` between), or
/// two of the tests.
#[test]
#[ignore = "a measurement"]
fn how_small() {
    use std::time::Instant;
    let films: Vec<PathBuf> = match std::env::var("BHIPPI_FILMS") {
        Ok(all) => all.split(';').map(PathBuf::from).collect(),
        Err(_) => vec![film("numbers.mp4"), film("cut.mp4")],
    };
    let f = Folder::new("small");
    let mut sum = (0u64, 0.0);
    for path in films {
        let to = Cache::new(&f.0, u64::MAX).entry(&path).unwrap();
        let t = Instant::now();
        let mut facts = None;
        all(4, &AtomicBool::new(false), |w| facts = pictures(&path, &to, w).ok());
        let (facts, made) = (facts.unwrap(), t.elapsed().as_secs_f64());
        let long = std::fs::metadata(to.pictures()).unwrap().len();
        let copy = Strip::open(&to.pictures()).unwrap();
        let count = copy.count();
        let t = Instant::now();
        let some = count.min(400);
        (0..some).for_each(|i| drop(copy.picture(i).unwrap()));
        let row = t.elapsed().as_secs_f64() / some as f64;
        let t = Instant::now();
        (0..200).for_each(|k| drop(copy.picture(k * 7_919 % count).unwrap()));
        let jump = t.elapsed().as_secs_f64() / 200.0;
        let mut film = Film::open_for(&path, &|f| size(f).0).unwrap();
        film.rewind().unwrap();
        let (mut off, mut worst) = (0.0, 0.0f64);
        for i in 0..some {
            let (_, held) = film.pass().unwrap().unwrap();
            let (a, b) = (held.with(|p| p.planes(copy.size)).unwrap(), copy.picture(i).unwrap());
            let all = a.y.iter().zip(&b.y).map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2));
            let one = all.sum::<f64>() / a.y.len() as f64;
            (off, worst) = (off + one, worst.max(one));
        }
        let db = |mse: f64| 10.0 * (255.0 * 255.0 / mse.max(1e-9)).log10();
        let seconds = ticks::seconds(facts.end);
        sum = (sum.0 + long, sum.1 + seconds);
        println!(
            "measured {:16} {:?} {count} pictures, {} stand alone: {:.1} kB each, {:.1} dB, worst \
             {:.1}; made in {:.0} ms ({:.0} a second), read {:.2} ms in a row, {:.2} jumping",
            path.file_name().unwrap().to_string_lossy(),
            copy.size,
            (0..count).filter(|i| copy.stands(*i)).count(),
            long as f64 / count as f64 / 1e3,
            db(off / some as f64),
            db(worst),
            made * 1e3,
            count as f64 / made,
            row * 1e3,
            jump * 1e3,
        );
    }
    println!("measured all of them: {:.0} kB a second", sum.0 as f64 / sum.1 / 1e3);
}

/// One of each group stands alone, and of two scenes in a group each has its
/// own. Whoever asks first and however many ask: it is the same picture.
#[test]
fn pictures_lean_on_one_that_stands_alone() {
    let f = Folder::new("lean");
    let cache = Cache::new(&f.0, u64::MAX);
    let scenes = |name: &str| {
        let to = cache.entry(&film(name)).unwrap();
        all(3, &AtomicBool::new(false), |w| drop(pictures(&film(name), &to, w).unwrap()));
        Strip::open(&to.pictures()).unwrap()
    };
    let copy = scenes("numbers.mp4");
    let alone = (0..copy.count()).filter(|i| copy.stands(*i)).count();
    assert!(alone * 4 < copy.count(), "{alone} of {} stand alone", copy.count());
    let row: Vec<Planes> = (0..copy.count()).map(|i| copy.picture(i).unwrap()).collect();
    std::thread::scope(|s| {
        for k in 0..4 {
            let (copy, row) = (&copy, &row);
            s.spawn(move || {
                for i in (0..row.len()).map(|i| (i * 37 + k * 11) % row.len()) {
                    assert!(copy.picture(i).unwrap() == row[i], "{i}");
                }
            });
        }
    });
    // Light and dark in turn: nothing leans over a cut.
    let size = [160, 96];
    let one = |i: usize| Small {
        i,
        at: i as i64,
        p: Planes {
            size,
            y: (0..160 * 96).map(|k| (k % 97) as u8 + if i < 3 { 20 } else { 130 }).collect(),
            u: vec![100; 80 * 48],
            v: vec![140; 80 * 48],
            a: None,
            colours: crate::picture::Colours::usual(96),
        },
        thumb: None,
    };
    // They come in any order.
    let some = [4, 0, 8, 1, 2, 7, 5, 3, 6].map(one).into();
    let all = together(some, &Writer::new(80), &Writer::new(REST));
    let on: Vec<i64> = all.iter().map(|r| r.at + i64::from(r.large.on)).collect();
    assert_eq!(on, [1, 1, 1, 6, 6, 6, 6, 6, 6]);
}

/// The same for sound: the files of BHIPPI_SOUNDS (`;` between).
#[test]
#[ignore = "a measurement"]
fn how_small_sound_is() {
    use std::time::Instant;
    let files: Vec<PathBuf> = match std::env::var("BHIPPI_SOUNDS") {
        Ok(all) => all.split(';').map(PathBuf::from).collect(),
        Err(_) => vec![film("numbers.mp4"), film("sound.m4a")],
    };
    let f = Folder::new("small-sound");
    for path in files {
        let to = Cache::new(&f.0, u64::MAX).entry(&path).unwrap();
        let t = Instant::now();
        let mut n = 0;
        all(1, &AtomicBool::new(false), |w| n = super::sound(&path, &to, w).unwrap());
        let (made, seconds) = (t.elapsed().as_secs_f64(), n as f64 / 48_000.0);
        let tape = Tape::open(&to.sound()).unwrap();
        let t = Instant::now();
        let mut out = vec![[0.0; 2]; 480];
        (0..n as i64 / 480).for_each(|i| tape.read(i * 480, &mut out));
        let row = t.elapsed().as_secs_f64() * 1e3 / seconds;
        let t = Instant::now();
        (0..500).for_each(|k| tape.read(k * 7_919_333 % n as i64, &mut out));
        println!(
            "measured {:16} {seconds:6.1} s: {:5.1} kB a second, made in {:.0} ms, a second read \
             in {row:.2} ms, {:.3} ms from anywhere",
            path.file_name().unwrap().to_string_lossy(),
            std::fs::metadata(to.sound()).unwrap().len() as f64 / seconds / 1e3,
            made * 1e3,
            t.elapsed().as_secs_f64() * 1e3 / 500.0,
        );
    }
}
