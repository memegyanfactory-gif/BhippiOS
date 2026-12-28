//! Videos made of the test films: each picture says which one it is, so what
//! is seen says what was drawn. Time passes by hand, as in the tests of the
//! player.

use bhippi_video::commands::{World, run};
use bhippi_video::doc::Facts as Known;

use std::time::Duration;

use super::super::tests::{Folder, Room, film};
use super::*;
use crate::talk::Ask;

struct Films;
impl World for Films {
    fn file(&self, path: &str) -> Result<(String, Known), String> {
        let f = crate::reader::look(&film(path)).map_err(|e| e.message)?;
        let (seconds, sound) = (Some(ticks::seconds(f.end)), f.sound.is_some());
        let picture = (f.kind == Kind::Film).then_some(f.size);
        Ok((path.into(), Known { seconds, picture, sound }))
    }
}

/// 72 × 48 as the films are, 30 pictures a second.
fn made(commands: &str) -> Arc<Video> {
    let v = Video::new("t", [72, 48], Rate::USUAL);
    changed(&Arc::new(v), commands)
}

#[track_caller]
fn changed(v: &Arc<Video>, commands: &str) -> Arc<Video> {
    run(v, &Films, commands).unwrap_or_else(|e| panic!("{e}")).video
}

/// One second of the film from its 10th picture on, then half of one from its
/// 40th on.
const TWO: &str = "source_add file=numbers.mp4 id=n
clip_add source=n at=0 from=10f length=30f id=a
clip_add source=n at=30f from=40f length=15f id=b";

fn two(f: i64) -> usize {
    let f = f.clamp(0, 44) as usize;
    if f < 30 { 10 + f } else { 40 + f - 30 }
}

fn at(f: i64) -> i64 {
    ticks::of(f, 30)
}

/// A player with this video in it, and how it is changed.
struct Desk {
    room: Room,
    text: std::cell::RefCell<(String, u64)>,
}

impl std::ops::Deref for Desk {
    type Target = Room;
    fn deref(&self) -> &Room {
        &self.room
    }
}

impl Desk {
    fn new(v: &Arc<Video>, copies: Option<&Folder>) -> Self {
        let room = Room::new();
        room.player.ask(Ask::Room { size: [4_000, 4_000] });
        let text = file::write(v);
        room.player.ask(Ask::Video {
            film: 1,
            text: text.clone(),
            base: film(""),
            copies: copies.map(|c| c.0.clone()),
            comp: None,
            at: 0,
            without: vec![],
        });
        assert!(room.said(|s| matches!(s, Say::Opened { .. })));
        Self { room, text: (text, 0).into() }
    }

    fn patch(&self, v: &Arc<Video>) -> (u64, String) {
        let mut old = self.text.borrow_mut();
        let new = file::write(v);
        let mut patch = String::new();
        Patch::between(&old.0, &new).write(&mut patch);
        *old = (new, old.1 + 1);
        (old.1, patch)
    }

    fn change(&self, v: &Arc<Video>) {
        let (version, patch) = self.patch(v);
        self.player.ask(Ask::Change { version, patch });
    }

    fn go(&self, f: i64) {
        self.player.ask(Ask::Seek { at: at(f), drag: false });
    }

    /// The pictures that were said to be ready last.
    fn ready(&self) -> Vec<[i64; 2]> {
        let said = self.said.lock().unwrap();
        let kept = |s: &Say| if let Say::Kept { parts } = s { Some(parts.clone()) } else { None };
        said.iter().rev().find_map(kept).unwrap_or_default()
    }

    /// Nothing is left to do: then what is seen is what stays.
    #[track_caller]
    fn rests(&self) {
        self.pass(SECOND);
        self.until("it rests", |r| {
            let s = r.player.all.lock();
            let d = &s.draw;
            let done = d.doubt.is_empty() && !d.checking && !d.untold && s.ready.is_empty();
            let f = d.cut.as_ref().map(|c| c.place(s.at).0 as i64);
            let there = f.is_some_and(|f| s.seen.is_some_and(|x| x.number == Some(f as u32)));
            let next = f.is_some_and(|f| {
                let c = d.cut.as_ref().unwrap();
                (f..c.count.min(f + 13)).all(|f| d.line.contains_key(&f))
            });
            done && there && next && s.seen.is_some_and(|x| x.order == s.order)
        });
    }
}

#[test]
fn it_plays_what_was_put_together() {
    let copies = Folder::new("video-plays");
    copies.copy("numbers.mp4", 4_000);
    for copies in [Some(&copies), None] {
        let desk = Desk::new(&made(TWO), copies);
        desk.shows(10);
        desk.player.ask(Ask::Play { on: true });
        let heard = desk.play(1.5, |at| two(ticks::to(at, 30)));
        desk.until("the end", |r| {
            r.said(|s| matches!(s, Say::Playing { on: false, at: end } if *end == at(45)))
        });
        // Each of them once, in its order, whoever drew it.
        let want: Vec<usize> = (0..45).map(two).collect();
        assert_eq!(desk.numbers(), want, "copy: {}", copies.is_some());
        assert_eq!(desk.last().unwrap().1.late, 0);
        // There is a tone in the film; it is only heard from the copy.
        let loud = heard.iter().map(|s| s[0].abs()).fold(0.0, f32::max);
        assert_eq!(loud > 0.1, copies.is_some(), "{loud}");
        let said = desk.said.lock().unwrap();
        let bars: Vec<[f32; 2]> = said
            .iter()
            .filter_map(|s| if let Say::Heard { loud, .. } = s { Some(*loud) } else { None })
            .collect();
        assert!(bars.len() > 30 && bars.iter().any(|l| l[0] > 0.1) == copies.is_some());
    }
}

/// One picture stays for a second. It is painted once, and what comes after it
/// is there in time.
#[test]
fn a_picture_that_stays() {
    let copies = Folder::new("video-stays");
    copies.copy("numbers.mp4", 4_000);
    let v = changed(&made(TWO), "clip_freeze a at=10f length=30f");
    let desk = Desk::new(&v, Some(&copies));
    desk.shows(10);
    desk.player.ask(Ask::Play { on: true });
    let frozen = |f: i64| if f < 10 { two(f) } else { two((f - 30).max(10)) };
    desk.play(2.2, |at| frozen(ticks::to(at, 30).clamp(0, 74)));
    let mut want: Vec<usize> = (0..75).map(frozen).collect();
    want.dedup();
    let seen = desk.numbers();
    assert_eq!(seen, want[..seen.len()]);
    assert_eq!(desk.last().unwrap().1.late, 0);
}

#[test]
fn any_moment_and_what_is_ready() {
    let copies = Folder::new("video-any");
    copies.copy("numbers.mp4", 4_000);
    let desk = Desk::new(&made(TWO), Some(&copies));
    let mut x = 3i64;
    for _ in 0..40 {
        x = (x * 37 + 11) % 45;
        for part in [0, 1, 2] {
            let to = at(x) + SECOND / 91 * part;
            desk.player.ask(Ask::Seek { at: to, drag: x % 3 == 0 });
        }
        desk.shows(two(x));
        assert_eq!(desk.last().unwrap().1.at, at(x));
    }
    desk.go(20);
    for (by, want) in [(1, 21), (1, 22), (-1, 21), (10, 31), (-20, 11), (-20, 0), (500, 44)] {
        desk.player.ask(Ask::Step { by });
        desk.shows(two(want));
    }
    // Those that follow are drawn while it stands, and said to be ready.
    desk.go(5);
    desk.rests();
    let there = |f: i64| desk.ready().iter().any(|p| (p[0]..p[1]).contains(&f));
    assert!((5..=17).all(there), "{:?}", desk.ready());
    // Then nothing has to be drawn to play them.
    desk.player.ask(Ask::Play { on: true });
    desk.play(0.4, |at| two(ticks::to(at, 30)));
    let seen = desk.seen.lock().unwrap();
    assert!(seen[seen.len() - 11..].iter().all(|s| s.1.took == 0.0));
}

#[test]
fn it_changes_while_it_stands() {
    let copies = Folder::new("video-changes");
    copies.copy("numbers.mp4", 4_000);
    let v = made(TWO);
    let desk = Desk::new(&v, Some(&copies));
    desk.go(35);
    desk.shows(two(35));
    desk.rests();
    let (count, ready) = (desk.numbers().len(), desk.ready());
    assert!(ready.iter().any(|p| p[0] <= 35 && p[1] >= 45), "{ready:?}");
    // Another place, far from here: nothing is painted, and here all of it is
    // still ready.
    let far = changed(&v, "clip_set a opacity=0.5");
    desk.change(&far);
    desk.rests();
    let ready = vec![[35, 45]];
    assert_eq!((desk.numbers().len(), desk.ready()), (count, ready.clone()));
    // Here: at once.
    let here = changed(&far, "clip_slip b by=2f");
    desk.change(&here);
    desk.shows(two(35) + 2);
    desk.rests();
    // And back: it was kept, as were the ones after it.
    desk.change(&far);
    desk.shows(two(35));
    assert_eq!(desk.last().unwrap().1.took, 0.0);
    desk.rests();
    assert_eq!(desk.ready(), ready);
    // Many at once are made in one go.
    let mut now = far;
    let (mut patches, mut last) = (vec![], 0);
    for _ in 0..4 {
        now = changed(&now, "clip_slip b by=1f");
        let (version, patch) = desk.patch(&now);
        patches.push(patch);
        last = version;
    }
    desk.player.change(last, &patches);
    desk.shows(two(35) + 4);
    // One is lost: it says so, and shows what it knows.
    desk.patch(&now);
    desk.change(&now);
    assert!(desk.said(|s| *s == Say::Behind));
}

#[test]
fn it_changes_while_it_plays() {
    let copies = Folder::new("video-live");
    copies.copy("numbers.mp4", 4_000);
    let v = made(TWO);
    let desk = Desk::new(&v, Some(&copies));
    desk.shows(10);
    desk.player.ask(Ask::Play { on: true });
    desk.play(0.3, |at| two(ticks::to(at, 30)));
    // From now on three pictures further, and half a second longer.
    let new = changed(&v, "clip_slip a by=3f\nclip_trim b length=20f");
    desk.change(&new);
    let slipped = |at: i64| {
        let f = ticks::to(at, 30).min(49);
        two(f.min(44)) + if f < 30 { 3 } else { (f - 44).max(0) as usize }
    };
    let heard = desk.play(1.2, slipped);
    assert_eq!(desk.last().unwrap().1.late, 0);
    let steepest = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(steepest < 0.2, "it knocks: {steepest}");
    desk.until("the new end", |r| {
        r.pass(SECOND / 100);
        if let Some(card) = &mut *r.card.lock().unwrap() {
            card.fill(&mut [[0.0; 2]; 480], r.player.all.clock.time.now());
        }
        r.said(|s| matches!(s, Say::Playing { on: false, at: end } if *end == at(50)))
    });
}

/// Something is dragged and nothing is ever finished in time: what comes late
/// is seen all the same, and never something old after something new.
#[test]
fn late_is_better_than_never() {
    let copies = Folder::new("video-drag");
    copies.copy("numbers.mp4", 4_000);
    let desk = Desk::new(&made(TWO), Some(&copies));
    desk.shows(10);
    for f in (0..45).chain((0..45).rev()).chain(0..30) {
        desk.player.ask(Ask::Seek { at: at(f), drag: true });
        std::thread::sleep(Duration::from_micros(700));
    }
    desk.player.ask(Ask::Seek { at: at(29), drag: false });
    desk.shows(two(29));
    let all = desk.numbers();
    assert!(all.len() > 20, "only {} pictures were seen", all.len());
    // Up, down, up: it turned round twice and no more.
    let turns = |w: &&[usize]| (w[1] > w[0]) != (w[2] > w[1]);
    let once: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(i, n)| *i == 0 || all[i - 1] != **n)
        .map(|(_, n)| *n)
        .collect();
    assert_eq!(once.windows(3).filter(turns).count(), 2, "{once:?}");
}

#[test]
fn comps_open_like_tabs() {
    let copies = Folder::new("video-comps");
    copies.copy("numbers.mp4", 4_000);
    let v = made(&format!("{TWO}\ncomp_make clip=[b] name=C"));
    let comp = v.comps[0].id.to_string();
    let desk = Desk::new(&v, Some(&copies));
    desk.go(33);
    desk.shows(two(33));
    desk.rests();
    let ready = desk.ready();
    desk.player.ask(Ask::Comp { comp: Some(comp.clone()), at: at(5) });
    desk.shows(45);
    assert_eq!(desk.player.all.lock().end(), at(15));
    desk.player.ask(Ask::Step { by: 1 });
    desk.shows(46);
    desk.player.ask(Ask::Play { on: true });
    desk.play(0.1, |at| 40 + ticks::to(at, 30) as usize);
    desk.player.ask(Ask::Comp { comp: None, at: at(33) });
    desk.shows(two(33));
    desk.rests();
    assert_eq!(desk.ready(), ready, "what was ready there still is");
    // The comp is gone while it is open: back to the main timeline.
    desk.player.ask(Ask::Comp { comp: Some(comp), at: 0 });
    desk.shows(40);
    desk.change(&made(TWO));
    desk.shows(10);
}

#[test]
fn copies_that_come_later() {
    let copies = Folder::new("video-later");
    let more = "clip_add source=n at=0 from=0 length=45f scale=0.3 track=overlay id=c";
    let v = made(&format!("{TWO}\n{more}\nclip_set c y=0.3"));
    let desk = Desk::new(&v, Some(&copies));
    desk.go(12);
    desk.shows(two(12));
    let slow = desk.last().unwrap().1;
    assert!(slow.took > 0.0);
    copies.copy("numbers.mp4", 4_000);
    desk.player.ask(Ask::Files { path: Some(film("numbers.mp4")) });
    desk.until("from the copy", |r| {
        r.player.all.lock().draw.cut.as_ref().unwrap().stock.opened() > 0
    });
    desk.shows(two(12));
    desk.player.ask(Ask::Play { on: true });
    let heard = desk.play(0.5, |at| two(ticks::to(at, 30)));
    assert!(heard.iter().any(|s| s[0].abs() > 0.1), "its sound is there too");
}

/// Too much for this computer: smaller pictures, and all of them in time.
#[test]
fn smaller_before_any_is_left_out() {
    let copies = Folder::new("video-heavy");
    copies.copy("numbers.mp4", 4_000);
    let desk = Desk::new(&made(TWO), Some(&copies));
    desk.shows(10);
    {
        let mut state = desk.player.all.lock();
        state.draw.least = hands() as f64 / 30.0;
        (0..8).for_each(|_| state.draw.took(0.0));
    }
    // Dragged: first a smaller one, then all of it.
    desk.player.ask(Ask::Seek { at: at(20), drag: true });
    desk.until("a smaller one", |r| {
        r.last().is_some_and(|(n, s)| n == two(20) && s.rough && s.size == [36, 24])
    });
    desk.pass(SECOND / 4);
    desk.until("all of it", |r| r.last().is_some_and(|(_, s)| !s.rough && s.size == [72, 48]));
    // It stands: a good part of what follows is made ready.
    desk.go(0);
    desk.pass(SECOND);
    desk.until("ready", |_| desk.ready() == [[0, 45]]);
    // Those play as they are. What is new is drawn smaller.
    desk.player.ask(Ask::Play { on: true });
    desk.play(0.3, |at| two(ticks::to(at, 30)));
    assert_eq!(desk.last().unwrap().1.size, [72, 48]);
    desk.player.ask(Ask::Play { on: false });
    let new = changed(&made(TWO), "clip_slip a by=2f\nclip_slip b by=2f");
    desk.change(&new);
    desk.go(0);
    desk.shows(two(0) + 2);
    desk.player.ask(Ask::Play { on: true });
    desk.play(0.4, |at| two(ticks::to(at, 30)) + 2);
    let last = desk.last().unwrap().1;
    assert_eq!((last.size, last.rough), ([36, 24], true));
}

#[test]
fn a_video_that_is_no_video_and_files_that_are_gone() {
    let room = Room::new();
    let whole = |text: &str| Ask::Video {
        film: 1,
        text: text.into(),
        base: film(""),
        copies: None,
        comp: None,
        at: 0,
        without: vec![],
    };
    room.player.ask(whole("{ \"bhippi_video\": "));
    assert!(room.said(|s| matches!(s, Say::Failed { error } if error.code == "not_a_video")));
    room.player.ask(Ask::Play { on: true });
    // Without its file the picture is black: 0.
    let text = file::write(&made(TWO)).replace("numbers.mp4", "nobody.mp4");
    room.player.ask(whole(&text));
    room.until("something", |r| r.last().is_some_and(|l| l.0 == 0));
    // Nothing in it at all.
    room.player.ask(whole(&file::write(&Video::new("t", [72, 48], Rate::USUAL))));
    room.player.ask(Ask::Play { on: true });
    room.until("it is over at once", |r| {
        r.said(|s| matches!(s, Say::Playing { on: false, at: 0 }))
    });
}

#[test]
fn a_picture_of_it_is_saved() {
    let folder = Folder::new("video-save");
    folder.copy("numbers.mp4", 24);
    let desk = Desk::new(&made(TWO), Some(&folder));
    desk.go(31);
    desk.until("there", |r| r.last().is_some_and(|l| l.1.at == at(31)));
    let to = folder.0.join("one.png");
    desk.player.ask(Ask::Save { to: to.clone() });
    desk.until("saved", |r| r.said(|s| *s == Say::Saved { to: to.clone() }));
    let p = image::open(&to).unwrap().to_rgb8();
    assert_eq!(p.dimensions(), (72, 48));
    let bit = |i: u32| u32::from(p.get_pixel((i * 2 + 1) * 72 / 16, 6)[1] > 128) << i;
    assert_eq!((0..8).map(bit).sum::<u32>() as usize, two(31), "from the film, not from its copy");
}

/// Whatever is done with it in whatever order: when it rests, the picture is
/// the one that belongs there.
#[test]
fn whatever_is_done_by_chance() {
    let copies = Folder::new("video-chance");
    copies.copy("numbers.mp4", 4_000);
    let mut die = 77u64;
    let mut roll = |n: u64| {
        die = die.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (die >> 33) % n
    };
    let mut v = made(TWO);
    // Where each clip begins in the film.
    let mut from = [10i64, 40];
    let desk = Desk::new(&v, Some(&copies));
    for round in 0..60 {
        for _ in 0..=roll(6) {
            match roll(8) {
                0 | 1 => desk.go(roll(45) as i64),
                2 => desk.player.ask(Ask::Step { by: roll(9) as i32 - 4 }),
                3 => desk.player.ask(Ask::Play { on: roll(2) == 0 }),
                4 => desk.player.ask(Ask::Seek { at: at(roll(45) as i64), drag: true }),
                5 => desk.pass(SECOND / 30 * roll(9) as i64),
                6 => desk.player.ask(Ask::Room { size: [[4_000, 48, 60][roll(3) as usize]; 2] }),
                _ => {
                    let i = roll(2) as usize;
                    let to = [[8, 10, 14], [38, 40, 43]][i][roll(3) as usize];
                    let by = to - from[i];
                    if by != 0 {
                        v = changed(&v, &format!("clip_slip {} by={by}f", ["a", "b"][i]));
                        from[i] = to;
                        desk.change(&v);
                    }
                }
            }
        }
        desk.player.ask(Ask::Play { on: false });
        let here = roll(45) as i64;
        desk.go(here);
        let want = if here < 30 { from[0] + here } else { from[1] + here - 30 };
        desk.shows(want as usize);
        desk.rests();
        assert_eq!(desk.last().unwrap().0, want as usize, "round {round}");
    }
}

/// With a graphics card (here the one that Windows acts out on every PC) all
/// is the same, only that the film itself is seen where its copy is smaller.
#[cfg(windows)]
#[test]
fn the_card_draws_and_the_film_itself_is_seen() {
    let copies = Folder::new("video-card");
    copies.copy("numbers.mp4", 48);
    // Seen long enough that it is worth it.
    let video = made("source_add file=numbers.mp4 id=n\nclip_add source=n at=0 speed=0.5 id=a");
    let desk = Desk::new(&video, Some(&copies));
    let card = Arc::new(crate::card::Card::none().unwrap());
    let easel = Arc::new(crate::draw::card::Easel::new(card).unwrap());
    // The first pictures take it long, as it gets its programs ready. Here a
    // moment lasts until somebody says that it is over.
    let mut painter = crate::draw::card::Painter::new(easel.clone());
    let stock = Stock::new(&film(""), None, &[], Box::new(|_| {}));
    for f in 0..4 {
        let seen = Eye::new(video.clone()).seen(None, f64::from(f), &stock);
        let mut view = stock.view(video.rate, Want::Own, false, &|| false);
        painter.draw(&video, &seen, [72, 48], &mut view).unwrap().sheet().unwrap();
    }
    desk.player.all.cards.put(easel);
    desk.shows(0);
    desk.player.ask(Ask::Play { on: true });
    // As slow as in the world, or it is over before the film is open.
    desk.play(4.0, |at| {
        std::thread::sleep(std::time::Duration::from_millis(4));
        ticks::to(at, 30).min(119) as usize / 2
    });
    desk.until("the end", |r| r.said(|s| matches!(s, Say::Playing { on: false, .. })));
    // At the end it stands, and the last one is the one before it.
    let (is, want) = (desk.numbers(), (0..119).map(|f| f / 2).collect::<Vec<_>>());
    assert_eq!(is[..119], want);
    assert_eq!(desk.last().unwrap().1.late, 0);
    // Not all: nobody waits until it is open.
    let all = &desk.player.all;
    let cut = all.lock().draw.cut.clone().unwrap();
    let whole = |f: &i64| {
        let key = (cut.mark(*f), [72, 48], false);
        all.kept().get(&key).is_some_and(|d| !d.small)
    };
    let fine = (0..120).filter(whole).count();
    assert!(fine > 30, "only {fine} of 120 come from the film itself");
}
