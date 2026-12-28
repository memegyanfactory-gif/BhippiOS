//! The card's pictures beside the processor's.

use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use bhippi_video::seen::Eye;

use super::*;
use crate::draw::Sheet;
use crate::draw::tests::{Gone, Paints, Solid, Still, everything, off, scene, video};

/// The PC's own card, or none.
fn easel() -> Arc<Easel> {
    static EASEL: OnceLock<Arc<Easel>> = OnceLock::new();
    let make = || {
        let card = Card::new(None).or_else(|_| Card::none()).unwrap();
        Arc::new(Easel::new(Arc::new(card)).unwrap())
    };
    EASEL.get_or_init(make).clone()
}

/// The same moment, drawn by the processor and by the card.
fn two(commands: &str, at: f64, size: [u32; 2], mut files: impl Pictures) -> [Sheet; 2] {
    let v = video(commands);
    let seen = Eye::new(v.clone()).seen(None, at, &Solid);
    let own = crate::draw::Painter::default().draw(&v, &seen, size, &mut files);
    let mut painter = Painter::new(easel());
    let there = painter.draw(&v, &seen, size, &mut files).unwrap().sheet().unwrap();
    [own, there]
}

/// More that lies on something else in some way.
fn more() -> Vec<(String, f64)> {
    let some = [
        "video_set background=#204060",
        "clip_add source=red length=1s fit=whole x=0.6",
        "clip_add source=red length=2s scale=0.5 crop_left=0.1 crop_right=0.2 crop_top=0.05 turn=12",
        "clip_add source=red length=2s scale=0.7 crop_left=0.1 crop_right=0.2 crop_top=0.05",
        "clip_add source=red length=2s id=a glow=0.4\ncomp_make where=all name=C\nclip_set C scale=0.7",
        "clip_add source=red length=2s id=a glow=0.4\ncomp_make where=all name=C\nclip_set C glow=0.7",
        "clip_add source=red length=2s id=a scale=0.5\ncomp_make where=all name=C\nclip_set C scale=1.4 y=0.1 blend=overlay",
        "clip_add source=red length=2s id=a scale=0.5\ncomp_make where=all name=C\nclip_set C glow=0.4 vignette=0.3 blur=0.05",
        "clip_add source=red length=2s id=a scale=0.5\ncomp_make where=all name=C\nclip_set C split=0.4 pixelate=0.2 leak=0.5 look=ember",
        "clip_add source=red length=2s\nlayer_add light=0.5 at=0 length=1s",
        "clip_add source=red length=2s\nlayer_add look=teal opacity=0.4 at=0 length=1s",
        "clip_add source=red length=2s\nlayer_add glow=0.5 opacity=0.6 at=0 length=1s",
        "clip_add source=red length=2s\nlayer_add blur=0.3 blend=screen opacity=0.6 at=0 length=1s",
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.6 blend=multiply turn=10",
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.6 blend=multiply",
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.6 blend=overlay opacity=0.7",
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.6 blend=add turn=-31",
        "clip_add source=red length=2s id=a\nclip_add source=blue length=2s id=b\ntransition_add zoom between=[a, b] length=20f\nclip_set a scale=0.6",
        "clip_add source=red length=2s\ntitle_add \"THE LAKE\" at=0 length=2s style=rise size=12\nsubtitle_add text=\"They reach the old house\" at=0 length=2s",
        "clip_add source=red length=2s\ntitle_add \"THE LAKE\" at=0 length=2s style=still size=12 blend=screen split=0.4",
    ];
    some.iter()
        .map(|c| (c.to_string(), if c.contains("transition") { 57.0 } else { 9.0 }))
        .collect()
}

#[test]
fn both_painters_draw_the_same() {
    let size = [642, 362];
    let mut all = Vec::new();
    for (commands, at) in everything().into_iter().chain(more()) {
        // As large as it is, smaller and larger.
        for from in [size, [1100, 620], [320, 180]] {
            let [own, there] = two(&commands, at, size, Still(scene(from)));
            let (mean, most) = off(&own, &there);
            all.push((mean, most, from, commands.clone()));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    if std::env::var_os("SHOW_ALL").is_some() {
        for (mean, most, from, commands) in &all {
            println!("measured {mean:.3} {most} {from:?} {}", commands.replace('\n', " | "));
        }
    }
    let (mean, most, from, commands) = &all[0];
    assert!(*mean < 1.5, "{commands}, from {from:?}: {mean:.2}, at most {most}");
}

#[test]
fn what_has_holes_is_the_same_too() {
    let size = [480, 270];
    let some = [
        "clip_add source=red length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.5",
        "clip_add source=red length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.5 turn=20 look=mono",
        "clip_add source=red length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.5 glow=0.6",
        "clip_add source=red length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.8 blur=0.2 blend=multiply",
        "clip_add source=halves length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.8 blend=overlay grain=0.4",
        "clip_add source=logo length=2s id=a\nclip_add source=gone length=2s id=b\ntransition_add wipe between=[a, b] length=20f",
        "clip_add source=green length=2s green_screen=0.5",
    ];
    for commands in some {
        let at = if commands.contains("transition") { 57.0 } else { 9.0 };
        let [own, there] = two(commands, at, size, Paints::default());
        let (mean, most) = off(&own, &there);
        assert!(mean < 1.5, "{commands}: {mean:.2}, at most {most}");
    }
}

#[test]
fn what_is_not_there_is_left_out() {
    let size = [320, 180];
    for commands in [
        "clip_add source=gone length=2s",
        "clip_add source=red length=2s id=a\nclip_add source=gone length=2s id=b\ntransition_add dissolve between=[a, b] length=20f",
    ] {
        let v = video(commands);
        let seen = Eye::new(v.clone()).seen(None, 57.0, &Solid);
        let mut painter = Painter::new(easel());
        painter.draw(&v, &seen, size, &mut Gone(scene(size))).unwrap().sheet().unwrap();
        assert_eq!(painter.missing(), 1, "{commands}");
        let [own, there] = two(commands, 57.0, size, Gone(scene(size)));
        assert!(off(&own, &there).0 < 1.0, "{commands}");
    }
}

/// Several draw at the same time, and all the while memory of the card goes
/// back. Whoever gives it back has to wait for the one who tells the card
/// what to do, so he must not hold anything that one needs.
#[test]
fn many_at_a_time_never_wait_for_each_other() {
    let easel = Arc::new(Easel::new(easel().card.clone()).unwrap());
    let text = "clip_add source=red length=2s glow=0.5 blur=0.1\ntitle_add \"Hi\" at=0 length=2s";
    let v = video(text);
    let (say, done) = mpsc::channel();
    let all = 6;
    for who in 0..all {
        let (easel, v, say) = (easel.clone(), v.clone(), say.clone());
        std::thread::spawn(move || {
            let mut painter = Painter::new(easel);
            for at in 0..30 {
                // Rooms of another size and another picture each time.
                let size = [320 + 16 * ((at * 7 + who) % 30), 180 + 8 * ((at * 5 + who) % 20)];
                let seen = Eye::new(v.clone()).seen(None, f64::from(at), &Solid);
                let mut film = Still(scene([320, 180]));
                painter.draw(&v, &seen, size, &mut film).unwrap().sheet().unwrap();
            }
            say.send(())
        });
    }
    for _ in 0..all {
        done.recv_timeout(Duration::from_secs(60)).expect("they wait for each other");
    }
}

/// What stands still is brought once.
#[test]
fn a_picture_that_stays_is_not_brought_again() {
    let easel = Arc::new(Easel::new(easel().card.clone()).unwrap());
    let v = video("clip_add source=red length=2s\ntitle_add \"Hi\" at=0 length=2s style=still");
    let mut painter = Painter::new(easel.clone());
    let mut film = Still(scene([320, 180]));
    for at in 20..24 {
        let seen = Eye::new(v.clone()).seen(None, f64::from(at), &Solid);
        painter.draw(&v, &seen, [320, 180], &mut film).unwrap().sheet().unwrap();
    }
    assert_eq!(easel.brought().len(), 2, "the film and the title");
    // A new one of the film, and the old one is gone.
    film = Still(scene([320, 180]));
    let seen = Eye::new(v.clone()).seen(None, 24.0, &Solid);
    painter.draw(&v, &seen, [320, 180], &mut film).unwrap().sheet().unwrap();
    assert_eq!(easel.brought().len(), 2);
}
