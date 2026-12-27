use super::*;
use crate::commands::tests::{At, Dice, by_chance, empty, film, many, rounds};
use crate::commands::{NoWorld, run};

/// Nothing shines through any file.
struct Solid;
impl Files for Solid {
    fn is_solid(&self, _: &Source) -> bool {
        true
    }
}

fn go(v: &Arc<Video>, t: &str) -> Arc<Video> {
    run(v, &NoWorld, t).unwrap_or_else(|e| panic!("{t}: {e}")).video
}

/// `lake@12 [canoe@3 title]`, from the bottom up; a comp in brackets.
fn told(s: &Seen) -> String {
    let shot = |s: &Shot| match &s.show {
        Show::Source { at, .. } => format!("{}@{at:.1}", s.clip.id),
        Show::Comp { seen, .. } => format!("[{}]", told(seen)),
        Show::Code { at, .. } => format!("{}@{at:.1}", s.clip.id),
    };
    let all = s.things.iter().map(|t| match t {
        Thing::Shot(s) => shot(s),
        Thing::Turn(t) => {
            let [a, b] = &t.shots;
            let one = |s: &Option<Box<Shot>>| s.as_ref().map_or("-".into(), |s| shot(s));
            format!("{}:{:.3}({} {})", t.kind, t.part, one(a), one(b))
        }
        Thing::Words(w) => w.clip.id.to_string(),
        Thing::Layer(l) => format!("~{}", l.clip.id),
    });
    all.collect::<Vec<_>>().join(" ")
}

fn at(v: &Arc<Video>, f: f64) -> String {
    told(&Eye::new(v.clone()).seen(None, f, &Solid))
}

/// The only shot there is.
fn only(v: &Arc<Video>, f: f64) -> Shot {
    let s = Eye::new(v.clone()).seen(None, f, &Solid);
    match &s.things[..] {
        [Thing::Shot(s)] => s.clone(),
        _ => panic!("not one shot: {}", told(&s)),
    }
}

#[test]
fn from_the_bottom_up_as_far_as_it_can_be_seen() {
    // lake 0 to 120, canoe to 210, forest to 270; a title from 135 to 195.
    let v = film();
    assert_eq!((at(&v, 0.0), at(&v, 119.0)), ("lake@0.0".into(), "lake@119.0".into()));
    assert_eq!((at(&v, 135.0), at(&v, 210.0)), ("canoe@15.0 hello".into(), "forest@0.0".into()));
    assert_eq!((at(&v, 270.0), at(&v, -1.0)), (String::new(), String::new()));
    // A sum may miss the picture by a hair.
    assert_eq!(at(&v, 120.0 - 1e-9), "canoe@-0.0".replace('-', ""));

    // A smaller one leaves it to be seen, a full one hides it, a faint one not.
    let on = |set: &str| go(&v, &format!("clip_add source=camp at=0 length=2s id=top {set}"));
    assert_eq!(at(&on("track=overlay scale=0.3"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay"), 5.0), "top@5.0");
    assert_eq!(at(&on("track=overlay opacity=0.9"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay blend=add"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay scale=1.2 x=0.1"), 5.0), "top@5.0");
    assert_eq!(at(&on("track=overlay scale=1.2 x=0.11"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay turn=1"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay crop_left=0.1"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay green_screen=0.4"), 5.0), "lake@5.0 top@5.0");
    assert_eq!(at(&on("track=overlay glow=0.4 shake=0.4"), 5.0), "top@5.0");
    // What nobody can see is not there at all.
    for set in ["opacity=0", "x=1.1", "y=-2 scale=0.5", "crop_top=0.6 crop_bottom=0.5"] {
        assert_eq!(at(&on(&format!("track=overlay {set}")), 5.0), "lake@5.0", "{set}");
    }
    assert_eq!(at(&on("track=overlay x=0.99 turn=45"), 5.0), "lake@5.0 top@5.0");
    let hidden = go(&on("track=overlay"), "track_set overlay hidden=true");
    assert_eq!(at(&hidden, 5.0), "lake@5.0");

    // Nobody knows whether one can look through it: then nothing is hidden.
    let all = Eye::new(on("track=overlay")).seen(None, 5.0, &());
    assert_eq!((told(&all), all.solid), ("lake@5.0 top@5.0".into(), false));
}

#[test]
fn fades_come_and_go() {
    let v = go(&film(), "clip_set lake fade_in=10f fade_out=4f opacity=0.5");
    let o = |f| only(&v, f).opacity;
    assert_eq!([o(0.0), o(4.0), o(9.0), o(60.0)], [0.05, 0.25, 0.5, 0.5]);
    assert_eq!([o(116.0), o(118.0), o(119.0)], [0.5, 0.25, 0.125]);
}

#[test]
fn from_one_picture_to_the_next() {
    let v = go(
        &film(),
        "clip_remove hello\nclip_trim canoe start=1s ripple=true\ntransition_add between=[lake, canoe] length=20f",
    );
    // The cut lies in the middle; both go on beyond it. The one that comes
    // begins earlier than its clip, the one that goes later than its end.
    let t = v.main.track(crate::doc::TrackId::PICTURE).unwrap();
    assert_eq!((t.clips[0].end(), t.clips[1].at, t.transitions[0].length), (120, 120, 20), "{t:?}");
    assert_eq!(at(&v, 109.0), "lake@109.0");
    assert_eq!(at(&v, 110.0), "dissolve:0.025(lake@110.0 canoe@20.0)");
    assert_eq!(at(&v, 120.0), "dissolve:0.525(lake@120.0 canoe@30.0)");
    assert_eq!(at(&v, 129.0), "dissolve:0.975(lake@129.0 canoe@39.0)");
    assert_eq!(at(&v, 130.0), "canoe@40.0");
    // A fade on that side would leave a hole in the middle.
    let v = go(&v, "clip_set lake fade_out=1s\nclip_set canoe fade_in=1s");
    let seen = Eye::new(v.clone()).seen(None, 119.0, &Solid);
    let [Thing::Turn(t)] = &seen.things[..] else { panic!("{}", told(&seen)) };
    assert!(t.shots.iter().flatten().all(|s| s.opacity == 1.0) && seen.solid);
    // Backwards and faster it goes on in its own way, and never past the file.
    let v = go(&v, "speed_set canoe speed=2 keep=true\nclip_reverse canoe");
    let c = v.clip("canoe").unwrap().1;
    let (first, before) = (c.source_beyond(0.0), c.source_beyond(-3.0));
    assert_eq!(before - first, 6.0);
}

#[test]
fn through_comps() {
    let v = go(&film(), "comp_make clip=[canoe, hello] name=\"Water\"");
    let c = v.main.clips().find(|(_, c)| c.comp().is_some()).unwrap().1.id.to_string();
    assert_eq!(at(&v, 135.0), "[canoe@15.0 hello]");
    // It fills everything, as its picture does.
    let top = go(
        &v,
        "track_add overlay\nclip_add source=stars track=overlay at=4s length=1s id=o scale=0.2",
    );
    assert_eq!(at(&top, 135.0), "[canoe@15.0 hello] o@15.0");
    // Twice as fast: between two pictures too.
    let v = go(&v, &format!("speed_set {c} speed=1.5 keep=true"));
    assert_eq!(at(&v, 121.0), "[canoe@1.5]");
    // Beside its end, in a transition, its last picture goes on.
    let v = go(&film(), "comp_make clip=canoe name=\"Water\"");
    let c = v.main.clips().find(|(_, c)| c.comp().is_some()).unwrap().1.id.to_string();
    let v = go(&v, &format!("transition_add between=[{c}, forest] length=10f"));
    assert_eq!(at(&v, 212.0), "dissolve:0.750([canoe@92.0] forest@2.0)");
    assert_eq!(at(&v, 206.0), "dissolve:0.150([canoe@86.0] forest@0.0)");
}

#[test]
fn a_layer_changes_what_is_under_it() {
    let v = go(
        &film(),
        "layer_add vignette at=0 length=2s id=dark\nlayer_add glow at=0 length=2s id=none amount=0",
    );
    assert_eq!(at(&v, 5.0), "lake@5.0 ~dark", "one that does nothing is not there");
    // It mixes with what was there, and so does a title.
    let v = go(&v, "clip_set dark blend=multiply\ntitle_add X at=0 length=1s id=x");
    let v = go(&v, "clip_set x blend=add glow=0.5");
    let s = Eye::new(v).seen(None, 5.0, &Solid);
    let [_, Thing::Layer(l), Thing::Words(w)] = &s.things[..] else { panic!("{}", told(&s)) };
    assert_eq!(
        (l.blend, w.blend, w.change.knob("glow", "amount")),
        (Blend::Multiply, Blend::Add, Some(0.5))
    );
    let v = go(&film(), "clip_set lake look=ember amount=0.5 warmth=[0, 1] wave=0.4 mirror=1");
    let c = only(&v, 60.0).change;
    assert_eq!(c.look, Some(("ember".into(), 0.5)));
    assert!((c.warmth - 0.5).abs() < 0.01, "{c:?}");
    assert_eq!((c.knob("wave", "amount"), c.knob("wave", "speed")), (Some(0.4), Some(1.0)));
    assert_eq!((c.knob("mirror", "side"), c.knob("glow", "amount")), (Some(1.0), None));
}

/// A picture with another shape on top of others is seen as a whole.
#[test]
fn another_shape() {
    let mut v = (*film()).clone();
    let tall = |s: &Arc<Source>| {
        let mut s = (**s).clone();
        s.id = "logo".into();
        s.facts.picture = Some([500, 500]);
        Arc::new(s)
    };
    let logo = tall(&v.sources[0]);
    v.sources.push(logo);
    let v = Arc::new(v);
    let on = go(&v, "clip_add source=logo track=overlay at=0 length=1s id=o");
    assert_eq!(on.clip("o").unwrap().1.say(Say::Fit), Some("whole"));
    assert_eq!(at(&on, 5.0), "lake@5.0 o@5.0");
    // One may want it otherwise, and on the main picture it fills the video.
    let full = go(&v, "clip_add source=logo track=overlay at=0 length=1s id=o fit=fill");
    assert_eq!((full.clip("o").unwrap().1.say(Say::Fit), at(&full, 5.0)), (None, "o@5.0".into()));
    let main = go(&v, "clip_add source=logo length=1s id=o");
    assert!(!only(&main, 275.0).spot.whole);
}

/// Every setting that changes how a clip looks gives another mark, and
/// nothing else does.
#[test]
fn the_same_picture_as_before() {
    let v = go(&film(), "clip_set lake look=ember");
    let mark = |v: &Arc<Video>, f: f64| Eye::new(v.clone()).seen(None, f, &Solid).mark();
    let was = mark(&v, 50.0);
    for t in [
        "clip_set lake volume=0.2",
        "clip_set canoe scale=2",
        "clip_move forest by=1s",
        "clip_set lake name=\"Other\"",
        "video_set name=\"Other\"",
        "marker_add at=50f",
        "clip_set lake pan=0.3",
    ] {
        assert_eq!(mark(&go(&v, t), 50.0), was, "{t}");
    }
    assert_eq!(mark(&go(&v, "clip_split at=30f"), 50.0), was, "cut elsewhere");
    let mut all = vec![was, mark(&v, 51.0)];
    for t in [
        "x=0.1",
        "y=0.1",
        "scale=1.1",
        "turn=3",
        "opacity=0.5",
        "light=0.1",
        "contrast=0.1",
        "saturation=0.1",
        "warmth=0.1",
        "tint=0.1",
        "amount=0.1",
        "crop_left=0.1",
        "crop_right=0.1",
        "crop_top=0.1",
        "crop_bottom=0.1",
        "focus_x=0.1",
        "focus_y=0.1",
        "look=mono",
        "blend=screen",
        "fit=whole",
        "glow=0.2",
        "blur=0.2",
        "mirror=1",
        "speed=2",
        "fade_in=60f",
    ] {
        let t = format!("clip_set lake {t}");
        all.push(mark(&go(&v, &t), 50.0));
    }
    let title = "title_add X at=0 length=3s id=x";
    let v = go(&v, title);
    all.push(mark(&v, 50.0));
    for t in [
        "size=9",
        "colour=gold",
        "style=pop",
        "text=Y",
        "sub=Y",
        "x=0.2",
        "opacity=0.4",
        "font=Arial",
    ] {
        all.push(mark(&go(&v, &format!("clip_set x {t}")), 50.0));
    }
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n, "two of them look the same");
}

/// Nothing that can be seen is left out, and nothing is drawn that cannot be
/// seen: the short list is the end of the long one, whatever the video.
#[test]
fn the_short_way_shows_the_same() {
    fn end_of(short: &Seen, long: &Seen, path: &str) {
        assert!(!long.solid, "nobody knows whether it is solid");
        let more = long.things.len().checked_sub(short.things.len()).expect(path);
        assert!(
            more == 0 || short.solid,
            "{path}: something is missing: {} of {}",
            told(short),
            told(long)
        );
        for (a, b) in short.things.iter().zip(&long.things[more..]) {
            match (a, b) {
                (Thing::Shot(a), Thing::Shot(b)) => same(a, b, path),
                (Thing::Turn(a), Thing::Turn(b)) => {
                    assert_eq!(a.part, b.part);
                    for (a, b) in a.shots.iter().zip(&b.shots) {
                        assert_eq!(a.is_some(), b.is_some());
                        a.iter().zip(b).for_each(|(a, b)| same(a, b, path));
                    }
                }
                (a, b) => assert_eq!(a, b, "{path}"),
            }
        }
    }
    fn same(a: &Shot, b: &Shot, path: &str) {
        assert_eq!((&a.clip, a.spot, a.opacity), (&b.clip, b.spot, b.opacity), "{path}");
        match (&a.show, &b.show) {
            (Show::Comp { seen: a, .. }, Show::Comp { seen: b, .. }) => end_of(a, b, path),
            (a, b) => assert_eq!(a, b, "{path}"),
        }
    }
    let (mut looked, mut short, mut long) = (0, 0, 0);
    for seed in rounds(60) {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut v = empty();
        for _ in 0..60 {
            let t = by_chance(&mut d, &v);
            if let Ok(r) = run(&v, &At(d.to(600) as i64), &t) {
                v = r.video;
            }
        }
        let eye = Eye::new(v.clone());
        for _ in 0..40 {
            let f = d.to(v.end().max(1) as usize) as f64;
            let (a, b) = (eye.seen(None, f, &Solid), eye.seen(None, f, &()));
            end_of(&a, &b, &format!("seed {seed} at {f}"));
            assert_eq!(a.mark(), eye.seen(None, f, &Solid).mark());
            (looked, short, long) = (looked + 1, short + a.count(), long + b.count());
        }
    }
    eprintln!("{looked} moments: {short} clips instead of {long}");
    assert!(short > looked / 2 && short < long);
}

#[test]
fn many_layers_are_looked_at_quickly() {
    let v = many();
    let eye = Eye::new(v.clone());
    let from = std::time::Instant::now();
    let mut most = 0;
    for f in 0..v.end() {
        most = most.max(eye.seen(None, f as f64, &Solid).count());
    }
    let each = from.elapsed().as_secs_f64() * 1000.0 / v.end() as f64;
    eprintln!("{} moments, up to {most} clips: {each:.3} ms each", v.end());
    assert!(each < if cfg!(debug_assertions) { 40.0 } else { 1.0 }, "{each}");
}
