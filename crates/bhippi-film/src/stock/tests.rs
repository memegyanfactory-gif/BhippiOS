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
        stock.all.kept((slot.number, key)).is_some()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 8].map(there),
        [true, true, true, true, true, true, true, false]
    );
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
