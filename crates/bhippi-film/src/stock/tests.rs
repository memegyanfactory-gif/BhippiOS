use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use bhippi_video::doc::{Facts as Known, Origin};

use super::*;
use crate::copy::{self, Wish};
use crate::sound::Stereo;

fn films() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films")
}

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("bhippi-stock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).unwrap();
        Self(f)
    }

    fn copy(&self, film: &Path) {
        let to = Cache::new(&self.0, u64::MAX).entry(film).unwrap();
        let wish = Wish { threads: 2, say: &|_| {}, stop: &AtomicBool::new(false) };
        let facts = copy::pictures(film, &to, &wish).unwrap();
        if facts.sound.is_some() {
            copy::sound(film, &to, &wish).unwrap();
        }
        to.note(film, &facts).unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn source(path: &str) -> Arc<Source> {
    Arc::new(Source {
        id: path.into(),
        origin: Origin::File(path.into()),
        facts: Known { seconds: Some(2.0), picture: Some([64, 48]), sound: true },
        notes: String::new(),
        name: None,
        extra: vec![],
    })
}

/// Every test film carries the number of each picture in it.
fn number(p: &Planes) -> usize {
    let [w, h] = p.size.map(|n| n as usize);
    (0..8).filter(|i| p.y[h / 8 * w + (i * 2 + 1) * w / 16] > 128).map(|i| 1 << i).sum()
}

fn never() -> bool {
    false
}

fn stock(copies: Option<&Folder>) -> Stock {
    Stock::new(&films(), copies.map(|c| &*c.0), &[], Box::new(|_| {}))
}

#[test]
fn the_right_picture_with_and_without_a_copy() {
    let folder = Folder::new("right");
    let s = source("numbers.mp4");
    for copied in [false, true] {
        if copied {
            folder.copy(&films().join("numbers.mp4"));
        }
        let stock = stock(Some(&folder));
        // The film has 30 a second, the video 30, 24 or 60.
        for (rate, per) in [("30", 1.0), ("24", 30.0 / 24.0), ("60", 0.5), ("29.97", 1.001)] {
            let mut v = stock.view(Rate::read(rate).unwrap(), Want::Right, false, &never);
            for at in [0.0, 1.0, 5.0, 4.0, 37.0, 38.0, 12.0, 47.0, 500.0] {
                let p = v.picture(&s, at, [40.0, 30.0]).unwrap();
                let want = ((at * per + 1e-3) as usize).min(59);
                assert_eq!(number(&p), want, "{at} at {rate}, copy {copied}");
            }
            // The same one again is the very same.
            let two = [0, 1].map(|_| v.picture(&s, 7.0, [40.0, 30.0]).unwrap());
            assert!(Arc::ptr_eq(&two[0], &two[1]));
        }
        assert_eq!(stock.is_solid(&s), copied);
    }
}

#[test]
fn sharp_when_it_is_asked_for() {
    let folder = Folder::new("sharp");
    let film = films().join("numbers.mp4");
    let to = Cache::new(&folder.0, u64::MAX).entry(&film).unwrap();
    let wish = Wish { threads: 2, say: &|_| {}, stop: &AtomicBool::new(false) };
    let facts = copy::pictures_at(&film, &to, &wish, &|_| ([32, 24], 90)).unwrap();
    to.note(&film, &facts).unwrap();
    let stock = stock(Some(&folder));
    let s = source("numbers.mp4");
    let own = facts.size;
    let size = |want, need: [f64; 2]| {
        let mut v = stock.view(Rate::USUAL, want, false, &never);
        let p = v.picture(&s, 9.0, need).unwrap();
        (p.size, v.small)
    };
    let large = own.map(|n| f64::from(n) * 3.0);
    assert_eq!(size(Want::Right, large), ([32, 24], true));
    assert_eq!(size(Want::Sharp, large), (own, false));
    // Seen small the copy is all there is to see.
    assert_eq!(size(Want::Sharp, [30.0, 22.0]), ([32, 24], false));
    assert_ne!(size(Want::Own, [30.0, 22.0]).0, [32, 24]);
}

/// Without a copy, as several threads ask for it while it plays: in no fixed
/// order, two places at once, each from a reader that only goes on.
#[test]
fn several_at_the_same_time() {
    let busy = Arc::new(Mutex::new(0));
    let seen = busy.clone();
    let reads = Box::new(move |files: &[PathBuf]| {
        let mut most = locked(&seen);
        *most = files.len().max(*most);
    });
    let stock = Stock::new(&films(), None, &[], reads);
    let (s, next) = (source("numbers.mp4"), AtomicU64::new(0));
    std::thread::scope(|all| {
        for _ in 0..4 {
            all.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::SeqCst);
                    if n >= 60 {
                        return;
                    }
                    let mut v = stock.view(Rate::USUAL, Want::Right, true, &never);
                    let p = v.picture(&s, n as f64, [64.0, 48.0]).unwrap();
                    assert_eq!(number(&p), n as usize);
                }
            });
        }
    });
    assert_eq!(locked(&stock.all.readers).len(), 1);
    assert!(*locked(&busy) >= 1);
    // The next one is asked for first: the one before comes by and is kept.
    stock.again(Some(&films().join("numbers.mp4")));
    let mut v = stock.view(Rate::USUAL, Want::Right, true, &never);
    let mut ask = |n: usize| number(&v.picture(&s, n as f64, [64.0, 48.0]).unwrap());
    assert_eq!([ask(3), ask(7)], [3, 7]);
    let slot = stock.all.slot(&s);
    let there = |n: i64| {
        let key = Which::File(crate::ticks::of(n, 30), [72, 48]);
        <Arc<Planes> as Out>::kept(&stock.all, (slot.number, key)).is_some()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 8].map(there),
        [true, true, true, true, true, true, true, false]
    );
}

/// Clips of one film a few pictures apart that grow and shrink: what was read
/// for one of them the other one finds.
#[test]
fn clips_that_grow_share_what_was_read() {
    let s = source("numbers.mp4");
    let stock = stock(None).whole(false);
    let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
    for n in 5..60 {
        let k = f64::from(n);
        // Whoever reads for both of them asks for the larger one.
        for (at, k) in [(k, 0.99 - k * 0.003), (k - 5.0, 0.3 + k * 0.004)] {
            let p = view.picture(&s, at, [72.0 * k, 48.0 * k]).unwrap();
            assert_eq!(number(&p), at as usize);
            assert!(f64::from(p.size[0]) >= 72.0 * k);
        }
    }
    let all = locked(&stock.all.readers);
    let jumps: Vec<_> = all.iter().map(|r| locked(&r.film).jumps).collect();
    assert!(jumps.len() == 1 && jumps[0] <= 2, "{jumps:?}");
}

/// Backwards, which films cannot: many of them are read at once.
#[test]
fn backwards_it_is_read_in_stretches() {
    let s = source("numbers.mp4");
    let stock = stock(None).whole(false);
    let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
    for n in (0..60).rev() {
        let p = view.picture(&s, f64::from(n), [72.0, 48.0]).unwrap();
        assert_eq!(number(&p), n as usize);
    }
    let jumps: Vec<_> = locked(&stock.all.readers).iter().map(|r| locked(&r.film).jumps).collect();
    assert!(jumps.len() == 1 && jumps[0] <= 7, "{jumps:?}");
}

#[test]
fn sizes_are_counted_in_a_whole_film() {
    let own = [3840, 2160];
    let all = |need: [f64; 2], n| fitting(own, need, n).collect::<Vec<_>>();
    assert_eq!(all([1000.0, 400.0], 0), [[1000, 563]]);
    assert_eq!(all([900.0, 400.0], 1), [[960, 540], [1920, 1080], [3840, 2160]]);
    // Exactly one of them, and a hair more.
    assert_eq!(sized(own, [960.0, 540.0], 1), [960, 540]);
    assert_eq!(sized(own, [960.0001, 540.0], 1), [960, 540]);
    assert_eq!(sized(own, [961.0, 540.0], 1), [1920, 1080]);
    assert_eq!(sized(own, [961.0, 540.0], 4), [1142, 643]);
    assert_eq!(all([9000.0, 1.0], 4), [own]);
}

/// While it is dragged: at once, and not always right.
#[test]
fn close_is_enough() {
    let stock = stock(None);
    let s = source("numbers.mp4");
    let mut v = stock.view(Rate::USUAL, Want::Close, false, &never);
    let p = v.picture(&s, 29.0, [64.0, 48.0]).unwrap();
    assert!(number(&p) <= 29 && (v.close == (number(&p) != 29)));
    // Stopped in between it says so.
    let mut v = stock.view(Rate::USUAL, Want::Right, false, &|| true);
    assert!(v.picture(&s, 40.0, [64.0, 48.0]).is_none() && v.gone);
    // What ended badly is not touched any more.
    let without = [films().join("numbers.mp4")];
    let stock = Stock::new(&films(), None, &without, Box::new(|_| {}));
    let mut v = stock.view(Rate::USUAL, Want::Right, false, &never);
    assert!(v.picture(&s, 0.0, [64.0, 48.0]).is_none() && !v.gone);
    stock.again(Some(&without[0]));
    assert!(v.picture(&s, 0.0, [64.0, 48.0]).is_some(), "it is another one by now");
}

#[test]
fn a_copy_that_comes_later_and_files_that_are_gone() {
    let folder = Folder::new("later");
    let stock = stock(Some(&folder));
    let (s, gone) = (source("numbers.mp4"), source("nobody.mp4"));
    let seen = |stock: &Stock| stock.all.slot(&s).number;
    let before = seen(&stock);
    let mut v = stock.view(Rate::USUAL, Want::Right, false, &never);
    assert!(v.picture(&gone, 0.0, [64.0, 48.0]).is_none());
    assert!(v.picture(&s, 3.0, [64.0, 48.0]).is_some());
    let mut ears = stock.reels();
    assert!(ears.reel(&s).is_none(), "no copy, no sound");
    folder.copy(&films().join("numbers.mp4"));
    stock.again(None);
    assert_ne!(seen(&stock), before);
    let begun = Instant::now();
    let reel = loop {
        if let Some(r) = ears.reel(&s) {
            break r;
        }
        assert!(begun.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    };
    let mut some = vec![Stereo::default(); 48_000];
    reel.read(0, &mut some);
    assert!(some.iter().any(|s| s[0].abs() > 0.05));
    // Whole now: nothing is looked at again without a reason.
    let now = seen(&stock);
    stock.again(None);
    assert_eq!(seen(&stock), now);
    stock.again(Some(&films().join("numbers.mp4")));
    assert_ne!(seen(&stock), now);
}

#[test]
fn films_are_opened_before_their_turn_and_closed_after_it() {
    let folder = Folder::new("turns");
    let films = ["a.mp4", "b.mp4", "c.mp4", "d.mp4"].map(|name| {
        std::fs::copy(films().join("numbers.mp4"), folder.0.join(name)).unwrap();
        source(name)
    });
    let stock = Stock::new(&folder.0, None, &[], Box::new(|_| {}));
    // Two at a time are too much, but not by far.
    stock.all.heavy.store(72 * 48 * TAKES[0] * 3 / 2, Ordering::Relaxed);
    let open = || {
        let all = locked(&stock.all.readers);
        films.each_ref().map(|s| {
            let slot = stock.all.slot(s).number;
            all.iter().filter(|r| r.slot == slot).count()
        })
    };
    let [a, b, c, d] = &films;
    let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
    // Each of its pictures twice: that is more often than one has to rest.
    let mut whole = |s: &Arc<Source>| {
        for n in 0..60 {
            for size in [[64.0, 48.0], [32.0, 24.0]] {
                assert_eq!(number(&view.picture(s, f64::from(n), size).unwrap()), n as usize);
            }
        }
    };
    whole(a);
    assert_eq!(open(), [1, 0, 0, 0]);
    let soon = |s: &Arc<Source>, at: f64| {
        stock.view(Rate::USUAL, Want::Own, true, &never).soon(s, at, [64.0, 48.0]);
    };
    // The first one is still in use, so both are open.
    soon(b, 40.0);
    soon(b, 41.0);
    assert_eq!(open(), [1, 1, 0, 0]);
    // By now the first one rests, and the second one still waits.
    whole(c);
    soon(d, 0.0);
    assert_eq!(open(), [0, 1, 1, 1]);
    // It is where it was opened.
    let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
    assert_eq!(number(&view.picture(b, 40.0, [64.0, 48.0]).unwrap()), 40);
    assert_eq!(open(), [0, 1, 1, 1]);
    // What is light enough stays.
    stock.all.heavy.store(usize::MAX, Ordering::Relaxed);
    soon(a, 7.0);
    assert_eq!(open(), [1, 1, 1, 1]);
    // One that is not there is no trouble yet.
    soon(&source("nothing.mp4"), 1.0);
}

#[test]
fn what_the_graphics_card_cannot_read_the_processor_does() {
    let folder = Folder::new("card");
    let name = "breaks down.mp4";
    std::fs::copy(films().join("numbers.mp4"), folder.0.join(name)).unwrap();
    let stock = Stock::new(&folder.0, None, &[], Box::new(|_| {}));
    stock.all.large.store(0, Ordering::Relaxed);
    let on_card = || locked(&stock.all.readers).iter().map(|r| r.chip).collect::<Vec<_>>();
    let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
    let mut first = Vec::new();
    for n in 0..60 {
        let p = view.picture(&source(name), f64::from(n), [64.0, 48.0]);
        assert_eq!(p.map(|p| number(&p)), Some(n as usize));
        if n == 0 {
            first = on_card();
        }
    }
    assert!(view.lost.is_none());
    println!("read by a graphics card first: {first:?}");
    assert_eq!(on_card(), [false]);
}

#[test]
fn many_films_that_are_seen_at_once_stay_open() {
    let folder = Folder::new("many");
    let films: Vec<_> = (0..14).map(|i| format!("{i}.mp4")).collect();
    for name in &films {
        std::fs::copy(self::films().join("numbers.mp4"), folder.0.join(name)).unwrap();
    }
    let films: Vec<_> = films.iter().map(|name| source(name)).collect();
    let new = || Stock::new(&folder.0, None, &[], Box::new(|_| {}));
    let opened = |stock: &Stock| {
        let mut view = stock.view(Rate::USUAL, Want::Own, true, &never);
        // As long as they are kept here, no other one can lie where they do.
        let mut all: Vec<Arc<Reader>> = Vec::new();
        for n in 0..4 {
            for s in &films {
                let p = view.picture(s, f64::from(n), [64.0, 48.0]).unwrap();
                assert_eq!(number(&p), n as usize);
                for r in locked(&stock.all.readers).iter() {
                    if !all.iter().any(|o| Arc::ptr_eq(o, r)) {
                        all.push(r.clone());
                    }
                }
            }
        }
        all.len()
    };
    assert_eq!(opened(&new().whole(true)), films.len());
    // Somebody who only looks at it here and there has less open.
    let stock = new();
    opened(&stock);
    assert_eq!(locked(&stock.all.readers).len(), OPEN.0);
}
