use super::*;
use crate::commands::tests::{At, Dice, by_chance, empty, film, many, rounds};
use crate::commands::{NoWorld, run};
use crate::doc::Video;

fn go(v: &Arc<Video>, t: &str) -> Arc<Video> {
    run(v, &NoWorld, t).unwrap_or_else(|e| panic!("{t}: {e}")).video
}

fn ear(v: &Arc<Video>) -> Ear {
    Ear::new(Arc::new(Eye::new(v.clone())), None)
}

/// A third of a picture, as short as the mixer asks.
fn at(v: &Arc<Video>, f: f64) -> Vec<Sound> {
    ear(v).heard(f, f + 0.3)
}

/// `song@12.0 l0.50 r0.50`, one after the other.
fn told(s: &[Sound]) -> String {
    let one = |s: &Sound| {
        let [l, r] = s.loud[0];
        let side = if l == r { format!("{l:.2}") } else { format!("{l:.2}|{r:.2}") };
        format!("{}@{:.1}*{side}", s.source.id, s.at[0])
    };
    s.iter().map(one).collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn is(v: &Arc<Video>, f: f64, want: &str) {
    assert_eq!(told(&at(v, f)), want, "at {f}");
}

#[test]
fn what_sounds_and_how_loud() {
    // A film's own sound, and music under it. Nobody hears a title.
    let v = go(
        &film(),
        "clip_add source=song at=2s length=10s volume=0.5 id=m\nclip_add source=water at=2s length=1s track=effects pan=-0.5",
    );
    is(&v, 30.0, "lake@30.0*1.00");
    is(&v, 60.0, "lake@60.0*1.00 song@0.0*0.50 water@0.0*1.00|0.50");
    is(&v, 135.0, "song@75.0*0.50");
    is(&v, 400.0, "");
    // The layer's own volume, and quiet.
    let v = go(&v, "track_set music volume=0.5");
    is(&v, 150.0, "song@90.0*0.25");
    is(&go(&v, "track_set music muted=true"), 60.0, "lake@60.0*1.00 water@0.0*1.00|0.50");
    is(&go(&v, "track_set effects solo=true"), 60.0, "water@0.0*1.00|0.50");
    // A picture that is hidden is still heard.
    is(&go(&v, "track_set picture hidden=true"), 30.0, "lake@30.0*1.00");
    is(&go(&v, "clip_set lake volume=0"), 30.0, "");
}

#[test]
fn a_piece_ends_where_its_clip_does() {
    let v = go(&empty(), "clip_add source=song at=1s length=2s id=m");
    let one = ear(&v).heard(29.0, 31.0);
    assert_eq!((one[0].on, one[0].at), ([30.0, 31.0], [0.0, 1.0]));
    let one = ear(&v).heard(89.5, 95.0);
    assert_eq!((one[0].on, one[0].at), ([89.5, 90.0], [59.5, 60.0]));
    assert!(ear(&v).heard(90.0, 91.0).is_empty() && ear(&v).heard(29.0, 30.0).is_empty());
    assert_eq!(ear(&v).end(), 90);
}

#[test]
fn fades_and_ways_between() {
    let v = go(&empty(), "clip_add source=song length=4s fade_in=1s fade_out=2s id=m");
    is(&v, 0.0, "song@0.0*0.00");
    is(&v, 15.0, "song@15.0*0.50");
    is(&v, 30.0, "song@30.0*1.00");
    is(&v, 90.0, "song@90.0*0.50");
    // From one to the other: both together are as loud as one.
    let v = go(
        &empty(),
        "clip_add source=lake length=4s from=2s id=a\nclip_add source=lake length=4s from=5s id=b\ntransition_add dissolve between=[a, b] length=20f",
    );
    is(&v, 109.0, "lake@169.0*1.00");
    is(&v, 120.0, "lake@180.0*0.71 lake@150.0*0.71");
    is(&v, 131.0, "lake@161.0*1.00");
    for f in [110.0, 114.0, 120.0, 126.0, 129.0] {
        let power: f64 = at(&v, f).iter().map(|s| s.loud[0][0].powi(2)).sum();
        assert!((power - 1.0).abs() < 1e-9, "{f}: {power}");
    }
}

#[test]
fn faster_slower_and_backwards() {
    let v = go(&empty(), "clip_add source=song length=2s speed=2 id=m");
    let s = &ear(&v).heard(30.0, 31.0)[0];
    assert_eq!(s.at, [60.0, 62.0]);
    let s = &ear(&go(&v, "clip_reverse m")).heard(0.0, 1.0)[0];
    assert_eq!(s.at, [120.0, 118.0]);
    // A picture that is held is quiet, and what follows it is not.
    let v = go(&film(), "clip_freeze lake at=2s length=1s");
    assert!(ear(&v).heard(65.0, 66.0).is_empty());
    is(&v, 100.0, "lake@70.0*1.00");
}

#[test]
fn through_comps() {
    let two = "clip_add source=song at=1s length=4s id=m\nclip_add source=water at=2s length=2s id=w track=effects volume=0.5";
    let v = go(&empty(), two);
    let c = go(&v, "comp_make clip=[m, w] name=C");
    for f in [20.0, 30.0, 61.0, 100.0, 149.0, 200.0] {
        assert_eq!(told(&at(&c, f)), told(&at(&v, f)), "{f}");
    }
    // Everything of it: louder, faster and backwards.
    let c = go(&c, "clip_set C volume=0.5 speed=2");
    let s = ear(&c).heard(60.0, 61.0);
    assert_eq!(told(&s), "song@60.0*0.50 water@30.0*0.25");
    assert_eq!((s[0].at, s[0].on), ([60.0, 62.0], [60.0, 61.0]));
    let c = go(&c, "clip_reverse C");
    let s = ear(&c).heard(30.0, 31.0);
    assert!(s.iter().all(|s| s.at[1] < s.at[0]), "{s:?}");
    // The ways to them stay the same, and are different ones.
    let ways = |f| ear(&c).heard(f, f + 1.0).iter().map(|s| s.way).collect::<Vec<_>>();
    assert_eq!(ways(60.0), ways(61.0));
    assert_ne!(ways(60.0)[0], ways(60.0)[1]);
    // Alone it plays by its own time.
    let id = c.comps[0].id.clone();
    let alone = Ear::new(Arc::new(Eye::new(c.clone())), Some(&id));
    assert_eq!(told(&alone.heard(30.0, 31.0)), "song@30.0*1.00 water@0.0*0.50");
}

#[test]
fn music_steps_back_for_a_voice() {
    let v = go(
        &empty(),
        "clip_add source=song length=30s id=m\nclip_add source=voice-1 at=10s length=3s id=a\nclip_add source=voice-2 at=13.5s length=2s id=b\nsound_duck track=music by=-12",
    );
    let song = |v: &Arc<Video>, s: f64| {
        let all = at(v, s * 30.0);
        all.iter().find(|x| &*x.source.id == "song").unwrap().loud[0][0]
    };
    let down = 10f64.powf(-12.0 / 20.0);
    for (s, want) in [
        (5.0, 1.0),
        (9.7, 1.0),
        (10.0, down),
        (12.0, down),
        (13.2, down),
        (15.4, down),
        (16.2, 1.0),
    ] {
        assert!((song(&v, s) - want).abs() < 1e-3, "{s}: {}", song(&v, s));
    }
    assert!(song(&v, 9.85) < 0.6 && song(&v, 9.85) > 0.4);
    // The same when the voices lie in a comp, and when that is late.
    let c = go(&v, "comp_make clip=[a, b] name=C");
    for s in [5.0, 9.85, 11.0, 13.2, 15.8, 17.0] {
        assert!((song(&c, s) - song(&v, s)).abs() < 1e-6, "{s}");
    }
    let c = go(&c, "clip_set C volume=1\nclip_move C at=20s");
    assert!(song(&c, 11.0) > 0.99 && song(&c, 21.0) < 0.26);
    // A voice nobody hears does not count.
    let quiet = go(&v, "track_set voice muted=true");
    assert!(song(&quiet, 11.0) > 0.99);
}

/// Whatever is in a video: asking in small pieces gives what asking in large
/// ones gives, and every sound lies where it was asked for.
#[test]
fn any_video_can_be_heard() {
    let mut sounds = 0;
    for seed in rounds(60) {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut v = empty();
        for _ in 0..60 {
            let t = by_chance(&mut d, &v);
            if let Ok(r) = run(&v, &At(d.to(600) as i64), &t) {
                v = r.video;
            }
        }
        let ear = ear(&v);
        for _ in 0..40 {
            let from = d.to(v.end().max(1) as usize) as f64 + 0.25;
            let whole = ear.heard(from, from + 1.0);
            sounds += whole.len();
            for s in &whole {
                assert!(s.on[0] < s.on[1] && s.on[0] >= from && s.on[1] <= from + 1.0, "{s:?}");
                assert!(s.at.iter().chain(s.loud.iter().flatten()).all(|v| v.is_finite()));
                assert!(s.loud.iter().flatten().all(|v| *v >= 0.0), "{s:?}");
            }
            let mut ways: Vec<u64> = whole.iter().map(|s| s.way).collect();
            ways.sort_unstable();
            for part in [ear.heard(from, from + 0.5), ear.heard(from + 0.5, from + 1.0)] {
                assert!(part.iter().all(|s| ways.binary_search(&s.way).is_ok()), "seed {seed}");
            }
        }
    }
    assert!(sounds > 1_000, "{sounds}");
}

#[test]
fn hundreds_of_sounds_at_once_take_no_time() {
    let v = many();
    let ear = ear(&v);
    let from = std::time::Instant::now();
    let mut most = 0;
    for i in 0..1_000 {
        let at = 300.0 + f64::from(i) * 0.3;
        most = most.max(ear.heard(at, at + 0.3).len());
    }
    let s = from.elapsed().as_secs_f64();
    // Ten seconds of it, in a part of that time even without optimising.
    assert!(most > 100 && s < 3.0, "{s} s, {most} at once");
}
