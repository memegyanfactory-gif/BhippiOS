//! How long things may take (video plan §16), on the stress video of the
//! mockup and on ten times as much. The limits are those of the finished
//! program; without optimising everything takes many times as long, so there
//! a test only sees that nothing got slower by a whole order.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::commands::tests::{film, many};
use crate::commands::{NoWorld, run};
use crate::doc::Video;
use crate::history::{History, Who};
use crate::outline::{Ask, read};

fn go(v: &Arc<Video>, t: &str) -> Arc<Video> {
    let d = run(v, &NoWorld, t).unwrap_or_else(|e| panic!("{t}: {e}"));
    assert_eq!(d.video.broken(), None, "{t}");
    d.video
}

/// The best of a few runs: other programs may be at work beside the test.
fn within(limit: f64, what: &str, mut job: impl FnMut()) {
    let slower = if cfg!(debug_assertions) { 40.0 } else { 1.0 };
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let at = Instant::now();
        job();
        best = best.min(at.elapsed());
    }
    let ms = best.as_secs_f64() * 1000.0;
    eprintln!("{what}: {ms:.2} ms (at most {limit})");
    assert!(ms <= limit * slower, "{what} took {ms:.2} ms, at most {limit} are allowed");
}

/// Everything of the stress video on the main timeline, ten times over:
/// 3,500 layers, 20,000 clips.
fn huge() -> Arc<Video> {
    let mut v = film();
    for n in 0..10 {
        let at = f64::from(n) * 36.0;
        v = go(
            &v,
            &format!(
                "clip_add source=lake,canoe,camp,stars,ocean at={at} count=100 every=1.5f length=8s grid=10x10\n\
                 clip_add text=\"one|two|three\" at={at} count=60 every=2f length=6s grid=6x10\n\
                 clip_add source=crickets,water,fire,birds at={at} count=1900 every=0.5f length=3.2s volume=0.03"
            ),
        );
    }
    v
}

#[test]
fn twenty_thousand_clips_stay_quick() {
    let v = huge();
    let t = v.tally();
    assert!(t.clips > 20_000 && t.layers > 330, "{t:?}");
    eprintln!("{t:?}");
    let mut h = History::new((*v).clone(), 0);
    let (you, venus) = (Who::you(), Who::new("venus", "Venus"));
    let mut n = 0;
    within(5.0, "one change", || {
        n += 1;
        let t = format!("clip_set lake light={}", 0.01 * f64::from(n));
        h.run(&you, &NoWorld, &t, None, 0).unwrap();
    });
    within(5.0, "undo", || {
        h.undo(&you, 0).unwrap().unwrap();
    });
    h.run(&you, &NoWorld, "clip_set lake light=0.5", None, 0).unwrap();
    h.run(&venus, &NoWorld, "clip_set canoe light=0.5", None, 0).unwrap();
    let head = h.head();
    within(5.0, "undo under a later step of somebody else", || {
        h.go(head).unwrap();
        h.undo(&you, 0).unwrap().unwrap();
    });
    within(20.0, "one clip more", || {
        go(&v, "title_add HELLO at=1:00 length=2s");
    });
    within(5.0, "what is there at a moment", || {
        for f in (0..10_800).step_by(100) {
            let seen = v.main.tracks.iter().filter_map(|t| t.hit(f)).count();
            assert!(seen < 2_500);
        }
    });
    within(60.0, "the outline for agents", || {
        assert!(read(&v, None, &Ask::default()).unwrap().len() < 2_000);
    });
}

#[test]
fn one_line_for_five_hundred_clips() {
    let v = go(&film(), "clip_add source=camp,stars count=500 every=20f length=15f");
    within(200.0, "clip_set where= on 500 clips", || {
        go(&v, "clip_set where=\"source=camp or stars\" light=0.01*n");
    });
    let list: String =
        (0..100).map(|n| format!("title_add \"T{n}\" at={n} length=20f\n")).collect();
    within(150.0, "a list of 100 commands", || {
        go(&v, &list);
    });
    within(20.0, "one command", || {
        go(&v, "clip_move canoe by=1s");
    });
}

#[test]
fn the_stress_video_stays_quick() {
    let v = many();
    within(20.0, "one change inside a comp", || {
        go(&v, "clip_set where=\"longer than 1f\" opacity=0.9 in=\"Word field\"");
    });
    within(20.0, "all of it as text", || {
        assert!(crate::file::write(&v).len() > 100_000);
    });
    let text = crate::file::write(&v);
    within(60.0, "and back", || {
        assert!(crate::file::read(&text).unwrap().video.same(&v));
    });
}
