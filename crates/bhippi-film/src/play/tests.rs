//! A screen that reads which picture it shows (every test film carries its
//! numbers), a sound card that takes samples when the test says so, and time
//! that only passes by hand: whatever this computer is busy with, the same
//! happens.

use std::sync::atomic::{AtomicBool, AtomicI64};
use std::time::Instant;

use super::speaker::Line;
use super::*;
use crate::copy::{self, Wish};
use crate::talk::Trouble;

pub(super) fn film(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films").join(name)
}

fn open(name: &str, copies: Option<PathBuf>, at: i64) -> Ask {
    Ask::Open { film: 1, path: film(name), copies, at }
}

pub(super) struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("bhippi-play-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).unwrap();
        Self(f)
    }

    /// Makes the copy of a film in it, with pictures of this width.
    pub fn copy(&self, name: &str, wide: u32) {
        let to = Cache::new(&self.0, u64::MAX).entry(&film(name)).unwrap();
        let wish = Wish { threads: 2, say: &|_| {}, stop: &AtomicBool::new(false) };
        let size = |f: &Facts| (within(f.size, [wide, 10_000]), 90);
        let facts = copy::pictures_at(&film(name), &to, &wish, &size).unwrap();
        if facts.sound.is_some() {
            copy::sound(&film(name), &to, &wish).unwrap();
        }
        to.note(&film(name), &facts).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What was shown last: the number in the picture, and what was said of it.
pub(super) type Seen = Arc<Mutex<Vec<(usize, Shown)>>>;

struct Eye(Arc<Mutex<(usize, u64)>>);

impl Screen for Eye {
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64 {
        let [w, h] = size.map(|n| n as usize);
        let mut all = vec![0; w * h * 4];
        paint(&mut all);
        let at = |i: usize| all[(h / 8 * w + (i * 2 + 1) * w / 16) * 4 + 1];
        let mut s = self.0.lock().unwrap();
        *s = ((0..8).filter(|i| at(*i) > 128).map(|i| 1 << i).sum(), s.1 + 1);
        s.1
    }
}

pub(super) struct Room {
    pub player: Player,
    pub seen: Seen,
    pub said: Arc<Mutex<Vec<Say>>>,
    hand: Arc<AtomicI64>,
    pub card: Arc<Mutex<Option<Line>>>,
}

impl Room {
    pub fn new() -> Self {
        let (time, hand) = Time::by_hand();
        let (seen, said) = (Seen::default(), Arc::new(Mutex::new(Vec::new())));
        let eye = Arc::new(Mutex::new((0, 0)));
        let card = Arc::new(Mutex::new(None));
        let (a, b, c) = (seen.clone(), said.clone(), eye.clone());
        let say = move |s: Said| match s.say {
            Say::Shown(s) => a.lock().unwrap().push((c.lock().unwrap().0, s)),
            other => b.lock().unwrap().push(other),
        };
        let speakers = Speakers::Test(card.clone());
        let player = Player::with(Box::new(Eye(eye)), Box::new(say), time, speakers);
        Self { player, seen, said, hand, card }
    }

    fn open(name: &str, copies: Option<&Folder>) -> Self {
        let room = Self::new();
        room.player.ask(Ask::Room { size: [4_000, 4_000] });
        room.player.ask(open(name, copies.map(|c| c.0.clone()), 0));
        room.until("opened", |r| r.said(|s| matches!(s, Say::Opened { .. })));
        room
    }

    pub fn said(&self, what: impl Fn(&Say) -> bool) -> bool {
        self.said.lock().unwrap().iter().any(what)
    }

    #[track_caller]
    pub fn until(&self, what: &str, there: impl Fn(&Self) -> bool) {
        let begun = Instant::now();
        while !there(self) {
            assert!(
                begun.elapsed() < Duration::from_secs(20),
                "{what}: never. Seen {:?}, said {:?}",
                self.last(),
                self.said.lock().unwrap()
            );
            std::thread::sleep(Duration::from_micros(300));
        }
    }

    pub fn last(&self) -> Option<(usize, Shown)> {
        self.seen.lock().unwrap().last().cloned()
    }

    #[track_caller]
    pub fn shows(&self, number: usize) {
        self.until(&format!("picture {number}"), |r| {
            r.last().is_some_and(|(n, s)| n == number && !s.rough)
        });
    }

    pub fn pass(&self, long: i64) {
        self.hand.fetch_add(long, Ordering::SeqCst);
    }

    /// Lets the sound card take a hundredth of a second, as often as it
    /// takes, and looks after each what is seen. Gives back what was heard.
    #[track_caller]
    pub fn play(&self, long: f64, picture: impl Fn(i64) -> usize) -> Vec<Stereo> {
        let mut heard = Vec::new();
        let seen = !self.player.all.lock().only_sound();
        // The speakers are opened when the film is, but not by this thread.
        if self.player.all.lock().facts.as_ref().is_some_and(|f| f.sound.is_some()) {
            self.until("speakers", |r| r.card.lock().unwrap().is_some());
        }
        for i in 0..(long * 100.0).round() as i32 {
            let mut out = vec![[0.0; 2]; 480];
            if let Some(card) = &mut *self.card.lock().unwrap() {
                let begun = Instant::now();
                while card.waiting() < 2 && begun.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_micros(300));
                }
                card.fill(&mut out, self.player.all.clock.time.now());
            }
            heard.extend(out);
            self.pass(SECOND / 100);
            let at = self.player.all.clock.now();
            let want = picture(at);
            self.until(&format!("step {i}, picture {want}"), |r| {
                !seen || r.last().is_some_and(|l| l.0 == want) && r.is_there()
            });
        }
        heard
    }

    /// Whether a video is at the picture that belongs to this moment, also
    /// when that looks like the one before.
    fn is_there(&self) -> bool {
        let s = self.player.all.lock();
        let Some(cut) = s.draw.cut.as_ref().filter(|_| s.run.is_some()) else { return true };
        let want = cut.place(s.now(&self.player.all)).0;
        s.seen.is_some_and(|x| x.number == Some(want as u32))
    }

    pub fn numbers(&self) -> Vec<usize> {
        self.seen.lock().unwrap().iter().map(|s| s.0).collect()
    }
}

/// Which picture of a film with 30 a second is seen at this moment.
fn thirty(at: i64) -> usize {
    ticks::to(at.max(0), 30).clamp(0, 59) as usize
}

#[test]
fn it_shows_what_is_heard() {
    let copies = Folder::new("heard");
    copies.copy("numbers.mp4", 4_000);
    for copies in [None, Some(&copies)] {
        let room = Room::open("numbers.mp4", copies);
        room.shows(0);
        room.player.ask(Ask::Play { on: true });
        // The sound card has taken nothing yet: it waits for it.
        room.pass(SECOND);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(room.numbers(), [0]);
        room.play(2.0, thirty);
        room.until("the end", |r| {
            r.said(|s| matches!(s, Say::Playing { on: false, at } if *at == 2 * SECOND))
        });
        // Each of them, once, in its order.
        assert_eq!(room.numbers(), (0..60).collect::<Vec<_>>(), "copy: {}", copies.is_some());
        let seen = room.seen.lock().unwrap();
        assert!(seen.iter().all(|(n, s)| s.number == Some(*n as u32) && s.late == 0));
        assert!(seen.iter().all(|(_, s)| s.sharp != copies.is_some()));
        assert_eq!(seen.last().unwrap().1.at, ticks::of(59, 30));
        drop(seen);
        // Once more from the front.
        room.player.ask(Ask::Play { on: true });
        // What was heard before fades out first: 5 thousandths.
        room.play(0.12, thirty);
        room.shows(3);
    }
}

#[test]
fn a_sound_plays_without_pictures() {
    let copies = Folder::new("only-sound");
    for looked in [false, true] {
        if looked {
            // From then on it opens without a look into the file.
            let to = Cache::new(&copies.0, u64::MAX).entry(&film("sound.m4a")).unwrap();
            let wish = Wish { threads: 1, say: &|_| {}, stop: &AtomicBool::new(false) };
            let facts = copy::listen(&film("sound.m4a"), &to, &wish).unwrap();
            assert_eq!(facts.kind, Kind::Sound);
            assert!(to.waves().is_file() && !to.sound().exists());
        }
        let room = Room::open("sound.m4a", Some(&copies));
        let end = room.player.all.lock().end();
        assert!((ticks::seconds(end) - 2.0).abs() < 0.09, "{end}");
        let is_at = |r: &Room, want: i64| {
            r.said(|s| matches!(s, Say::Heard { at, .. } if (at - want).abs() < SECOND / 40))
        };
        room.player.ask(Ask::Play { on: true });
        let heard = room.play(1.0, |_| 0);
        let loud = heard.iter().map(|s| s[0].abs()).fold(0.0, f32::max);
        assert!(loud > 0.1, "{loud}");
        room.until("it says where it is", |r| is_at(r, SECOND));
        // An arrow goes a second on, and it stands there.
        room.player.ask(Ask::Seek { at: SECOND / 2, drag: false });
        room.player.ask(Ask::Step { by: 1 });
        room.until("it stands", |r| r.said(|s| matches!(s, Say::Playing { on: false, .. })));
        room.said.lock().unwrap().clear();
        room.player.ask(Ask::Seek { at: SECOND / 4, drag: false });
        room.player.ask(Ask::Step { by: 1 });
        room.until("a second on", |r| is_at(r, SECOND * 5 / 4));
        room.player.ask(Ask::Play { on: true });
        room.play(0.5, |_| 0);
        room.until("the end", |r| {
            // A sound card goes on taking, whether there is more or not.
            if let Some(card) = &mut *r.card.lock().unwrap() {
                card.fill(&mut [[0.0; 2]; 480], r.player.all.clock.time.now());
            }
            r.pass(SECOND / 100);
            r.said(|s| matches!(s, Say::Playing { on: false, at } if *at == end))
        });
        assert!(room.last().is_none(), "there is nothing to see");
    }
}

#[test]
fn any_moment_at_once() {
    let copies = Folder::new("moment");
    copies.copy("uneven.mp4", 4_000);
    for copies in [None, Some(&copies)] {
        let room = Room::open("uneven.mp4", copies);
        let times: Vec<i64> = {
            let mut f = crate::reader::Film::open(&film("uneven.mp4")).unwrap();
            f.rewind().unwrap();
            std::iter::from_fn(|| f.step().unwrap().map(|s| s.0)).collect()
        };
        let mut x = 3usize;
        for _ in 0..40 {
            x = (x * 37 + 11) % 60;
            let end = times.get(x + 1).copied().unwrap_or(times[x] + SECOND / 40);
            for at in [times[x], (times[x] + end) / 2, end - 1] {
                room.player.ask(Ask::Seek { at, drag: x.is_multiple_of(3) });
            }
            room.shows(x);
            assert_eq!(room.last().unwrap().1.at, times[x]);
        }
        // One by one, and never over an end.
        room.player.ask(Ask::Seek { at: times[7], drag: false });
        for (by, want) in [(1, 8), (1, 9), (-1, 8), (10, 18), (-10, 8), (-20, 0), (500, 59)] {
            room.player.ask(Ask::Step { by });
            room.shows(want);
        }
        room.player.ask(Ask::Seek { at: i64::MAX, drag: false });
        room.shows(59);
        room.player.ask(Ask::Seek { at: -5, drag: false });
        room.shows(0);
    }
}

#[test]
fn every_speed_and_backwards() {
    let copies = Folder::new("speed");
    copies.copy("numbers.mp4", 4_000);
    for speed in [0.5, 1.5, -1.0, -2.0] {
        let room = Room::open("numbers.mp4", Some(&copies));
        room.player.ask(Ask::Speed { speed });
        room.player.ask(Ask::Seek { at: SECOND, drag: false });
        room.shows(30);
        room.player.ask(Ask::Play { on: true });
        room.play(0.4, thirty);
        let last = room.last().unwrap().0 as f64;
        assert!((last - 30.0 - speed * 12.0).abs() <= 1.0, "{speed}: {last}");
        assert_eq!(room.last().unwrap().1.late, 0);
        // In the middle of it another speed: it goes on from there.
        room.player.ask(Ask::Speed { speed: 1.0 });
        room.play(0.2, thirty);
        room.player.ask(Ask::Play { on: false });
        let here = room.last().unwrap();
        room.until("it stands", |r| {
            r.said(|s| matches!(s, Say::Playing { on: false, at } if *at == here.1.at))
        });
    }
}

#[test]
fn a_part_over_and_over() {
    let copies = Folder::new("round");
    copies.copy("numbers.mp4", 4_000);
    for copies in [None, Some(&copies)] {
        let room = Room::open("numbers.mp4", copies);
        let part = [ticks::of(10, 30), ticks::of(16, 30)];
        room.player.ask(Ask::Round { part: Some(part) });
        room.player.ask(Ask::Seek { at: ticks::of(8, 30), drag: false });
        room.shows(8);
        room.player.ask(Ask::Play { on: true });
        room.play(0.9, |at| {
            let n = ticks::to(at, 30);
            if n < 16 { n as usize } else { 10 + (n - 10).rem_euclid(6) as usize }
        });
        let all = room.numbers();
        let from = all.iter().position(|n| *n == 8).unwrap();
        let want = [8, 9, 10, 11, 12, 13, 14, 15, 10, 11, 12, 13, 14, 15, 10, 11];
        assert_eq!(all[from..][..want.len()], want, "copy: {}", copies.is_some());
    }
}

/// The copy is small, the film itself sharp: that is seen when it rests, and
/// while it plays as soon as it is ahead.
#[test]
fn the_film_itself_when_there_is_time() {
    let copies = Folder::new("sharp");
    copies.copy("numbers.mp4", 48);
    let room = Room::open("numbers.mp4", Some(&copies));
    room.shows(0);
    room.player.ask(Ask::Seek { at: ticks::of(20, 30), drag: true });
    room.shows(20);
    std::thread::sleep(Duration::from_millis(50));
    let last = room.last().unwrap().1;
    assert_eq!((last.sharp, last.size[0]), (false, 48));
    room.pass(SECOND / 4);
    room.until("sharp", |r| r.last().is_some_and(|(n, s)| n == 20 && s.sharp));
    assert_eq!(room.last().unwrap().1.size, [96, 64]);
    // Let go of it, and it can play.
    room.player.ask(Ask::Seek { at: ticks::of(20, 30), drag: false });
    room.player.ask(Ask::Play { on: true });
    room.play(1.0, thirty);
    let seen = room.seen.lock().unwrap().clone();
    let after: Vec<bool> = seen[seen.len() - 25..].iter().map(|s| s.1.sharp).collect();
    assert!(after.iter().filter(|s| **s).count() > 20, "{after:?}");
    assert_eq!(seen.last().unwrap().1.late, 0);
}

#[test]
fn a_copy_that_comes_later() {
    let copies = Folder::new("later");
    let room = Room::open("numbers.mp4", Some(&copies));
    room.shows(0);
    assert!(room.last().unwrap().1.sharp);
    copies.copy("numbers.mp4", 4_000);
    room.player.ask(Ask::Copied);
    room.player.ask(Ask::Play { on: true });
    room.play(0.5, thirty);
    assert!(!room.last().unwrap().1.sharp, "it comes from the copy now");
}

#[test]
fn without_sound_it_goes_by_itself() {
    let copies = Folder::new("silent");
    let name = "uneven.mp4";
    let silent = crate::reader::look(&film(name)).unwrap().sound.is_none();
    copies.copy(name, 4_000);
    let room = Room::open(name, Some(&copies));
    assert!(silent && room.card.lock().unwrap().is_none(), "no speakers are opened for it");
    room.player.ask(Ask::Play { on: true });
    room.until("it runs", |r| r.player.all.clock.heard(r.player.all.lock().turn));
    let times: Vec<i64> = {
        let s = room.player.all.lock();
        let strip = s.strip.as_ref().unwrap();
        (0..strip.count()).map(|i| strip.time(i)).collect()
    };
    room.play(1.0, |at| times.partition_point(|t| *t <= at).max(1) - 1);
}

#[test]
fn what_cannot_be_played_says_why() {
    let room = Room::new();
    for (name, code) in [("none.mp4", "missing_file"), ("make.py", "")] {
        room.said.lock().unwrap().clear();
        room.player.ask(open(name, None, 0));
        // Impatient, before it is open.
        room.player.ask(Ask::Play { on: true });
        room.player.ask(Ask::Step { by: 1 });
        let failed = |s: &Say| {
            matches!(s, Say::Failed { error: Trouble { code: c, message, .. } }
                if c.contains(code) && !message.is_empty())
        };
        room.until("why", |r| r.said(failed));
    }
    // Then one that can; from its middle, and playing at once.
    let at = ticks::of(12, 30);
    room.player.ask(open("numbers.mp4", None, at));
    room.player.ask(Ask::Play { on: true });
    room.until("it opens", |r| r.said(|s| matches!(s, Say::Opened { .. })));
    room.play(0.3, thirty);
    room.shows(21);
    room.player.ask(Ask::Close);
    room.player.ask(Ask::Seek { at: 0, drag: false });
    room.player.ask(Ask::Play { on: true });
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(room.last().unwrap().0, 21, "nothing is open any more");
}

#[test]
fn it_fits_the_room() {
    assert_eq!(within([1920, 1080], [960, 960]), [960, 540]);
    assert_eq!(within([1080, 1920], [960, 960]), [540, 960]);
    assert_eq!(within([320, 180], [960, 960]), [320, 180]);
    assert_eq!(within([1920, 1080], [0, 0]), [1, 1]);
}

/// All that is said comes over the wire and back.
#[test]
fn words_come_through() {
    let facts = crate::reader::look(&film("numbers.mp4")).unwrap();
    let asks = [
        open("numbers.mp4", None, 5),
        Ask::Copied,
        Ask::Room { size: [3, 4] },
        Ask::Seek { at: i64::MAX, drag: true },
        Ask::Speed { speed: -0.5 },
        Ask::Round { part: Some([1, 2]) },
        Ask::Quit,
    ];
    for a in asks {
        let line = crate::talk::line(&a);
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        assert_eq!(serde_json::from_str::<Ask>(&line).unwrap(), a);
    }
    let shown = Shown {
        at: 1,
        number: None,
        size: [2, 2],
        sharp: true,
        rough: false,
        clear: true,
        late: 3,
        took: 0.25,
        sequence: 9,
    };
    for say in [Say::Opened { facts, copy: true }, Say::Shown(shown), Say::Ready] {
        let said = Said { film: 7, say };
        assert_eq!(serde_json::from_str::<Said>(&crate::talk::line(&said)).unwrap(), said);
    }
}

/// Everything that is said names the film it is about, also when another one
/// is opened while the one before still has pictures under way.
#[test]
fn it_says_which_film_it_means() {
    let all = Arc::new(Mutex::new(Vec::new()));
    let to = all.clone();
    let eye = Eye(Arc::default());
    let player = Player::with(
        Box::new(eye),
        Box::new(move |s| to.lock().unwrap().push(s)),
        Time::real(),
        Speakers::Test(Arc::default()),
    );
    // One lies, the other stands.
    let names = ["numbers.mp4", "turned.mp4"];
    let sizes = names.map(|n| crate::reader::look(&film(n)).unwrap().size);
    assert_ne!(sizes[0], sizes[1]);
    let count = 12;
    for n in 1..=count {
        let path = film(names[n as usize % 2]);
        player.ask(Ask::Open { film: n, path, copies: None, at: 0 });
        std::thread::sleep(Duration::from_millis(n * 3));
    }
    let begun = Instant::now();
    let last = |s: &Said| s.film == count && matches!(s.say, Say::Shown(_));
    while !all.lock().unwrap().iter().any(last) {
        assert!(begun.elapsed() < Duration::from_secs(20), "the last one never came");
        std::thread::sleep(Duration::from_millis(1));
    }
    for s in all.lock().unwrap().iter() {
        let size = match &s.say {
            Say::Opened { facts, .. } => facts.size,
            Say::Shown(shown) => shown.size,
            _ => continue,
        };
        let want = sizes[s.film as usize % 2];
        assert_eq!(size[0] > size[1], want[0] > want[1], "{} {size:?}", s.film);
    }
}

#[test]
fn a_picture_is_saved_beside_others() {
    let folder = Folder::new("save");
    let room = Room::open("numbers.mp4", None);
    room.player.ask(Ask::Seek { at: ticks::of(21, 30), drag: false });
    room.shows(21);
    let to = folder.0.join("a film.png");
    for want in ["a film.png", "a film 2.png"] {
        room.player.ask(Ask::Save { to: to.clone() });
        let want = folder.0.join(want);
        room.until("saved", |r| r.said(|s| *s == Say::Saved { to: want.clone() }));
        let p = image::open(&want).unwrap().to_rgb8();
        let (w, h) = p.dimensions();
        assert_eq!([w, h], room.player.all.lock().facts.as_ref().unwrap().size);
        let bit = |i: u32| u32::from(p.get_pixel((i * 2 + 1) * w / 16, h / 8)[1] > 128) << i;
        assert_eq!((0..8).map(bit).sum::<u32>(), 21);
    }
    let nowhere = folder.0.join("no folder").join("x.png");
    room.player.ask(Ask::Save { to: nowhere });
    room.until("not saved", |r| {
        r.said(|s| matches!(s, Say::Unsaved { error } if error.code == "not_saved"))
    });
}
