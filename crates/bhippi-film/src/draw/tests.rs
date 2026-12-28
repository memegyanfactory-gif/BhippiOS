use std::collections::HashMap;

use bhippi_video::commands::{NoWorld, run};
use bhippi_video::doc::{Facts, Origin};
use bhippi_video::seen::{Eye, Files};
use bhippi_video::time::Rate;

use super::*;
use crate::picture::{Colours, Matrix};

/// Nothing shines through any file but `logo`.
pub(super) struct Solid;
impl Files for Solid {
    fn is_solid(&self, s: &Source) -> bool {
        &*s.id != "logo"
    }
}

/// Every source is one colour, or two halves; `logo` is a disc with nothing
/// around it.
#[derive(Default)]
pub(super) struct Paints {
    asked: Vec<(String, f64, [f64; 2])>,
    kept: HashMap<String, Arc<Planes>>,
}

const SIZE: [u32; 2] = [192, 108];

fn planes(size: [u32; 2], at: impl Fn(f32, f32) -> [f32; 4]) -> Planes {
    let colours = Colours { matrix: Matrix::Bt709, full: true };
    let small = crate::picture::half(size);
    let of = |size: [u32; 2], take: &dyn Fn([f32; 4]) -> f32| -> Vec<u8> {
        let all = (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y)));
        let part = |n: u32, of: u32| (n as f32 + 0.5) / of as f32;
        all.map(|(x, y)| take(at(part(x, size[0]), part(y, size[1]))).round() as u8).collect()
    };
    let luma = |c: [f32; 4]| (c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722) * c[3];
    let blue = |c: [f32; 4]| 128.0 + (c[2] * c[3] - luma(c)) / 1.8556 * 1.0;
    let red = |c: [f32; 4]| 128.0 + (c[0] * c[3] - luma(c)) / 1.5748 * 1.0;
    let clear = at(0.0, 0.0)[3] < 1.0;
    Planes {
        size,
        y: of(size, &luma),
        u: of(small, &blue),
        v: of(small, &red),
        a: clear.then(|| of(size, &|c| c[3] * 255.0)),
        colours,
    }
}

impl Pictures for Paints {
    fn picture(&mut self, s: &Arc<Source>, at: f64, need: [f64; 2]) -> Option<Arc<Planes>> {
        self.asked.push((s.id.to_string(), at, need));
        if &*s.id == "gone" {
            return None;
        }
        let make = || {
            let one = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
            Arc::new(match &*s.id {
                "red" => planes([96, 54], |_, _| one([255.0, 0.0, 0.0])),
                "blue" => planes([96, 54], |_, _| one([0.0, 0.0, 255.0])),
                "green" => planes([96, 54], |_, _| one([20.0, 200.0, 40.0])),
                "grey" => planes([96, 54], |_, _| one([128.0; 3])),
                "halves" => {
                    planes([96, 54], |x, _| one(if x < 0.5 { [255.0; 3] } else { [0.0; 3] }))
                }
                _ => planes([64, 64], |x, y| {
                    let far = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
                    [0.0, 255.0, 0.0, if far < 0.5 { 1.0 } else { 0.0 }]
                }),
            })
        };
        Some(self.kept.entry(s.id.to_string()).or_insert_with(make).clone())
    }
}

pub(super) fn video(commands: &str) -> Arc<Video> {
    let mut v = Video::new("t", [1920, 1080], Rate::USUAL);
    for id in ["red", "blue", "green", "grey", "halves", "logo", "gone"] {
        let picture = Some(if id == "logo" { [500, 500] } else { [1920, 1080] });
        v.sources.push(Arc::new(Source {
            id: id.into(),
            origin: Origin::File(format!("{id}.png")),
            facts: Facts { seconds: None, picture, sound: false },
            notes: String::new(),
            name: None,
            extra: Default::default(),
        }));
    }
    run(&Arc::new(v), &NoWorld, commands).unwrap_or_else(|e| panic!("{commands}: {e}")).video
}

fn drawn(commands: &str, at: f64) -> Sheet {
    let v = video(commands);
    let seen = Eye::new(v.clone()).seen(None, at, &Solid);
    Painter::default().draw(&v, &seen, SIZE, &mut Paints::default())
}

/// Red, green and blue.
fn at(s: &Sheet, x: f64, y: f64) -> [u8; 3] {
    let i = (y * f64::from(s.size[1])) as usize * s.size[0] as usize
        + (x * f64::from(s.size[0])) as usize;
    let p = s.bgra.as_chunks::<4>().0[i];
    assert_eq!(p[3], 255, "there is always a ground");
    [p[2], p[1], p[0]]
}

#[track_caller]
fn is(s: &Sheet, x: f64, y: f64, want: [u8; 3]) {
    let got = at(s, x, y);
    assert!(
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 4),
        "{x} {y}: {got:?}, not {want:?}"
    );
}

#[test]
fn pictures_lie_on_each_other() {
    let s = drawn(
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.5 x=0.25 y=0.25",
        5.0,
    );
    is(&s, 0.25, 0.25, [255, 0, 0]);
    is(&s, 0.75, 0.75, [0, 0, 255]);
    is(&s, 0.98, 0.98, [0, 0, 255]);
    is(&s, 0.49, 0.75, [255, 0, 0]);
    // Half there.
    let s = drawn(
        "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s opacity=0.5",
        5.0,
    );
    is(&s, 0.5, 0.5, [127, 0, 128]);
    // Nothing at all: the ground of the video.
    let s =
        drawn("video_set background=#204060\nclip_add source=blue at=1s length=1s scale=0.5", 5.0);
    is(&s, 0.5, 0.5, [0x20, 0x40, 0x60]);
}

#[test]
fn a_logo_keeps_its_shape_and_what_is_beside_it() {
    let s = drawn(
        "clip_add source=red length=2s\nclip_add source=logo track=overlay at=0 length=1s",
        5.0,
    );
    is(&s, 0.5, 0.5, [0, 255, 0]);
    is(&s, 0.5, 0.02, [0, 255, 0]);
    // The corners of the disc, and beside it.
    is(&s, 0.24, 0.04, [255, 0, 0]);
    is(&s, 0.1, 0.5, [255, 0, 0]);
    // No dark line around it.
    let row: Vec<[u8; 3]> = (0..192).map(|x| at(&s, (f64::from(x) + 0.5) / 192.0, 0.5)).collect();
    let dark = row.iter().find(|c| u16::from(c[0]) + u16::from(c[1]) < 225);
    assert_eq!(dark, None);
}

#[test]
fn colours_and_layers() {
    let s = drawn("clip_add source=red length=2s saturation=-1", 5.0);
    is(&s, 0.5, 0.5, [77, 77, 77]);
    let two = "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=1s scale=0.5 x=0.25";
    let s = drawn(&format!("{two}\nlayer_add saturation=-1 at=0 length=1s"), 5.0);
    is(&s, 0.25, 0.5, [77, 77, 77]);
    is(&s, 0.75, 0.5, [28, 28, 28]);
    let s = drawn(&format!("{two}\nlayer_add saturation=-1 at=0 length=1s opacity=0.5"), 5.0);
    is(&s, 0.25, 0.5, [166, 38, 38]);
    // What is changed is multiplied with what was there.
    let s = drawn(
        "clip_add source=grey length=2s\nlayer_add light=0.5 at=0 length=1s blend=multiply",
        5.0,
    );
    is(&s, 0.5, 0.5, [91, 91, 91]);
}

#[test]
fn from_clip_to_clip() {
    let cut = |kind: &str, at: f64| {
        let t = format!(
            "clip_add source=red length=2s id=a\nclip_add source=blue length=2s id=b\ntransition_add {kind} between=[a, b] length=20f"
        );
        drawn(&t, at)
    };
    // Just in the middle, where the next clip begins, a little is over half.
    let s = cut("dissolve", 60.0);
    is(&s, 0.5, 0.5, [118, 0, 137]);
    is(&cut("dissolve", 49.0), 0.5, 0.5, [255, 0, 0]);
    is(&cut("dissolve", 70.0), 0.5, 0.5, [0, 0, 255]);
    is(&cut("dip", 59.0), 0.5, 0.5, [2, 0, 0]);
    is(&cut("dip", 51.0), 0.5, 0.5, [239, 0, 0]);
    is(&cut("dip", 68.0), 0.5, 0.5, [0, 0, 239]);
    let s = cut("push", 60.0);
    is(&s, 0.4, 0.5, [255, 0, 0]);
    is(&s, 0.5, 0.5, [0, 0, 255]);
    let s = cut("slide", 60.0);
    is(&s, 0.5, 0.5, [0, 0, 255]);
    assert!(at(&s, 0.45, 0.5)[0] < at(&s, 0.05, 0.5)[0], "a shadow before the edge");
    let s = cut("wipe", 60.0);
    is(&s, 0.05, 0.5, [0, 0, 255]);
    is(&s, 0.95, 0.5, [255, 0, 0]);
}

#[test]
fn comps_are_drawn_as_if_they_were_not_there() {
    let plain = "clip_add source=grey length=2s\nclip_add source=logo track=overlay at=0 length=2s scale=0.4 id=l\nclip_add source=halves track=\"overlay 2\" at=0 length=2s scale=0.2 x=-0.3 opacity=0.5 id=h";
    let want = drawn(plain, 5.0);
    assert_eq!(drawn(&format!("{plain}\ncomp_make clip=[l, h] name=C"), 5.0), want);
    // Everything in one comp, as large as the video.
    assert_eq!(drawn(&format!("{plain}\ncomp_make where=all name=C"), 5.0), want);
    // A small comp is one small picture.
    let s =
        drawn(&format!("{plain}\ncomp_make clip=[l, h] name=C\nclip_set C scale=0.5 x=0.25"), 5.0);
    is(&s, 0.75, 0.5, [0, 255, 0]);
    is(&s, 0.5, 0.5, [128, 128, 128]);
    // Light on nothing stays light: no dark box around a flare in a comp.
    let flare = "clip_add source=red length=2s\nclip_add source=halves track=overlay at=0 length=2s blend=add id=f\ncomp_make clip=f name=F";
    let s = drawn(flare, 5.0);
    is(&s, 0.75, 0.5, [255, 0, 0]);
    is(&s, 0.25, 0.5, [255, 255, 255]);
}

#[test]
fn it_asks_for_what_it_needs_and_says_what_is_missing() {
    let v = video(
        "clip_add source=gone length=2s\nclip_add source=logo track=overlay at=0 length=1s scale=0.5",
    );
    let seen = Eye::new(v.clone()).seen(None, 6.0, &Solid);
    let (mut p, mut files) = (Painter::default(), Paints::default());
    p.draw(&v, &seen, SIZE, &mut files);
    assert_eq!(p.missing(), 1);
    assert_eq!(files.asked[0], ("gone".into(), 6.0, [192.0, 108.0]));
    assert_eq!(files.asked[1], ("logo".into(), 6.0, [54.0, 54.0]));
    // A still is painted once.
    p.draw(&v, &seen, SIZE, &mut files);
    assert_eq!(p.inks.len(), 1);
    assert_eq!(grown([1920.0, 1080.0], 0.3), [960, 540]);
    assert_eq!(grown([1920.0, 1080.0], 1.0), [1920, 1080]);
    assert_eq!(grown([1920.0, 1080.0], 9.0), [3840, 2160]);
}

#[test]
fn effects_on_everything() {
    // Dark corners on a small picture are its own corners.
    let small = "clip_add source=red length=2s\nclip_add source=grey track=overlay at=0 length=2s scale=0.5";
    let s = drawn(&format!("{small} vignette=1"), 5.0);
    is(&s, 0.5, 0.5, [128, 128, 128]);
    is(&s, 0.24, 0.24, [255, 0, 0]);
    is(&s, 0.26, 0.26, [10, 10, 10]);
    // What does not fit is cut first: a mirror has its middle in the middle.
    let v = video("clip_add source=halves length=2s focus_x=0 mirror=1\nvideo_set size=square");
    let seen = Eye::new(v.clone()).seen(None, 5.0, &Solid);
    let s = Painter::default().draw(&v, &seen, [108, 108], &mut Paints::default());
    is(&s, 0.02, 0.5, [0, 0, 0]);
    is(&s, 0.98, 0.5, [0, 0, 0]);
    is(&s, 0.5, 0.5, [255, 255, 255]);
    // On a layer they change all that lies below, on a comp what is in it.
    let two = "clip_add source=red length=2s\nclip_add source=blue track=overlay at=0 length=2s scale=0.5 x=0.25 id=b";
    let s = drawn(&format!("{two}\nlayer_add flip=0 at=0 length=1s"), 5.0);
    is(&s, 0.25, 0.5, [0, 0, 255]);
    is(&s, 0.75, 0.5, [255, 0, 0]);
    let s = drawn(&format!("{two}\ncomp_make clip=b name=C\nclip_set C flip=0"), 5.0);
    is(&s, 0.25, 0.5, [0, 0, 255]);
    is(&s, 0.75, 0.5, [255, 0, 0]);
    // Half of a layer is half of what it does.
    let s = drawn(&format!("{two}\nlayer_add flip=0 at=0 length=1s opacity=0.5"), 5.0);
    is(&s, 0.25, 0.5, [128, 0, 128]);
}

#[test]
fn a_green_screen_shows_what_is_behind() {
    let green = "clip_add source=red length=2s\nclip_add source=green track=overlay at=0 length=2s green_screen=0.6";
    is(&drawn(green, 5.0), 0.5, 0.5, [255, 0, 0]);
    // Alone on a layer it leaves the ground.
    let s =
        drawn("clip_add source=green length=2s\nlayer_add green_screen=0.6 at=0 length=1s", 5.0);
    is(&s, 0.5, 0.5, [0, 0, 0]);
}

#[test]
fn a_word_with_light_around_it() {
    let words = |more: &str| {
        drawn(&format!("title_add \"IIII\" at=0 length=2s style=still size=40{more}"), 5.0)
    };
    let (plain, lit) = (words(""), words(" glow=1"));
    let light = |s: &Sheet| s.bgra.iter().step_by(4).map(|v| u64::from(*v)).sum::<u64>();
    assert!(light(&lit) > light(&plain) * 3 / 2, "{} {}", light(&lit), light(&plain));
    // It is drawn once while nothing moves.
    let v = video("title_add \"Hi\" at=0 length=2s style=still glow=1");
    let (eye, mut p) = (Eye::new(v.clone()), Painter::default());
    for at in [20.0, 21.0, 22.0] {
        p.draw(&v, &eye.seen(None, at, &Solid), SIZE, &mut Paints::default());
    }
    assert_eq!(p.inks.len(), 1);
}

/// Something with points and edges at any size.
pub(super) fn scene(size: [u32; 2]) -> Arc<Planes> {
    Arc::new(planes(size, |x, y| {
        let far = (x - 0.6).hypot(y - 0.4);
        let sun = 255.0 * (1.0 - far * 6.0).max(0.0);
        [60.0 + 160.0 * x, 200.0 * y, 128.0 + 100.0 * (x * 40.0).sin() * (y * 30.0).cos(), 1.0]
            .map(|v| if v > 1.0 { (v + sun).min(255.0) } else { v })
    }))
}

/// Every film is this one picture.
pub(super) struct Still(pub Arc<Planes>);
impl Pictures for Still {
    fn picture(&mut self, _: &Arc<Source>, _: f64, _: [f64; 2]) -> Option<Arc<Planes>> {
        Some(self.0.clone())
    }
}

/// Every way, every effect and some places: commands, and a moment to look at.
pub(super) fn everything() -> Vec<(String, f64)> {
    use bhippi_video::table::{EFFECTS, TRANSITIONS};
    let two = "clip_add source=red length=2s id=a\nclip_add source=blue length=2s id=b";
    let ways = TRANSITIONS
        .iter()
        .map(|w| (format!("{two}\ntransition_add {} between=[a, b] length=20f", w.id), 57.0));
    let effects = EFFECTS.iter().map(|e| {
        let usual = e.knobs[0].usual;
        let clip = format!("clip_add source=red length=2s {}={usual}", e.id);
        (format!("{clip}\ntitle_add \"Hi\" at=0 length=2s glow=0.5"), 9.0)
    });
    let places = [
        "",
        "scale=2.05 x=-0.1 glow=0.4 look=ember",
        "scale=0.4 turn=23 x=0.2",
        "scale=1.3 turn=-8 blur=0.3",
        "scale=1.3 vignette=0.5",
        "scale=0.31 y=0.2 opacity=0.6 blend=overlay",
        "light=0.4 contrast=0.2",
        "glow=0.3 look=ember amount=0.45",
        "opacity=0.4 blur=0.2",
        "scale=1.2 grain=0.5 blend=screen",
    ];
    let places = places.map(|p| (format!("clip_add source=red length=2s {p}"), 9.0));
    ways.chain(effects).chain(places).collect()
}

/// How far two pictures are from each other: on the whole, and at most.
pub(super) fn off(a: &Sheet, b: &Sheet) -> (f64, u32) {
    assert_eq!(a.size, b.size);
    let off = a.bgra.iter().zip(&b.bgra).map(|(a, b)| u32::from(a.abs_diff(*b)));
    let (sum, most) = off.fold((0, 0), |(s, m), v| (s + u64::from(v), m.max(v)));
    (sum as f64 / a.bgra.len() as f64, most)
}

#[test]
fn it_looks_the_same_at_every_size_and_from_every_source() {
    let size = [320, 180];
    let twice = size.map(|n| n * 2);
    for (commands, at) in everything() {
        let v = video(&commands);
        let seen = Eye::new(v.clone()).seen(None, at, &Solid);
        let draw = |from, size| {
            let s = Painter::default().draw(&v, &seen, size, &mut Still(scene(from)));
            assert!(s.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "{commands}: a hole");
            s
        };
        let want = draw(size, size);
        for from in [size.map(|n| n / 2), twice] {
            let (mean, _) = off(&draw(from, size), &want);
            assert!(mean < 4.0, "{commands}, from {from:?}: {mean:.1}");
        }
        let (mean, _) = off(&stretched(&draw(size, twice), lay::ALL, size), &want);
        assert!(mean < 4.0, "{commands}, twice as large: {mean:.1}");
    }
}

/// Sheets are used again as they are: whatever was on them does not matter.
#[test]
fn nothing_of_an_old_sheet_is_seen() {
    let size = [322, 182];
    let more = [
        "video_set background=#204060",
        "clip_add source=gone length=2s",
        "clip_add source=gone length=2s\ntitle_add \"Hi\" at=0 length=2s",
        "clip_add source=red length=1s fit=whole x=0.6",
        "clip_add source=red length=2s id=a\nclip_add source=gone length=2s id=b\ntransition_add dissolve between=[a, b] length=20f",
        "clip_add source=red length=2s id=a glow=0.4\ncomp_make where=all name=C\nclip_set C scale=0.7",
        "clip_add source=red length=2s id=a glow=0.4\ncomp_make where=all name=C\nclip_set C glow=0.7",
        "clip_add source=red length=2s id=a\ncomp_make where=all name=C\nclip_set C scale=1.4 y=0.1",
        "layer_add light=0.5 at=0 length=1s",
        "layer_add glow=0.5 at=0 length=1s",
    ];
    for (commands, at) in everything().into_iter().chain(more.map(|c| (c.to_string(), 57.0))) {
        let v = video(&commands);
        let seen = Eye::new(v.clone()).seen(None, at, &Solid);
        let draw = |old: u8| {
            let n = (size[0] * size[1] * 4) as usize;
            (0..12).for_each(|_| crate::pool::give(vec![old; n]));
            let mut p = Painter::default();
            // Once and once more: what comes again may be kept.
            [(); 3].map(|()| p.draw(&v, &seen, size, &mut Gone(scene(size))))
        };
        let [a, b, c] = draw(0);
        assert!(a == b && b == c, "{commands}: the same looks different when it comes again");
        assert!(draw(0xcd) == [a, b, c], "{commands}");
    }
}

/// As [`Still`], but for one file that is not there.
pub(super) struct Gone(pub Arc<Planes>);
impl Pictures for Gone {
    fn picture(&mut self, s: &Arc<Source>, _: f64, _: [f64; 2]) -> Option<Arc<Planes>> {
        (&*s.id != "gone").then(|| self.0.clone())
    }
}

#[test]
fn a_team_draws_the_very_same_picture() {
    // Large enough that there is something to share.
    let size = [642, 361];
    let mut all = 0;
    for (commands, at) in everything() {
        let v = video(&commands);
        let seen = Eye::new(v.clone()).seen(None, at, &Solid);
        // As large as it is, smaller and larger.
        for from in [size, [1100, 620], [320, 180]] {
            let mut film = Still(scene(from));
            let mut draw = || Painter::default().draw(&v, &seen, size, &mut film);
            let alone = draw();
            let _team = crate::team::Team::new(4);
            assert!(alone == draw(), "{commands}, from {from:?}");
            all += 1;
        }
    }
    assert!(all > 80, "{all}");
}

/// What has no points of its own is not drawn larger than the picture is.
/// Nobody sees that.
#[test]
fn a_soft_effect_up_close_looks_the_same_from_any_size() {
    for effect in ["glow=0.5", "vignette=0.5", "blur=0.2", "spot=0.6", "glow=0.35 look=ember"] {
        let v = video(&format!("clip_add source=red length=2s scale=2.05 x=-0.13 y=-0.2 {effect}"));
        let seen = Eye::new(v.clone()).seen(None, 9.0, &Solid);
        let size = [480, 270];
        let draw = |from: Planes| {
            let mut p = Painter::default();
            let s = p.draw(&v, &seen, size, &mut Still(Arc::new(from)));
            (s, p.inks[0].how.size)
        };
        let small = scene(size);
        // The same points, only more of them.
        let ((a, one), (b, two)) = (draw(small.to(size)), draw(small.to([960, 540])));
        assert_eq!((one, two), (size, [960, 540]), "{effect}");
        let (mean, most) = off(&a, &b);
        assert!(mean < 0.6 && most <= 12, "{effect}: {mean:.2}, at most {most}");
    }
    // What has some is as large as it is seen.
    let v = video("clip_add source=red length=2s scale=2.05 grain=0.4 glow=0.4");
    let seen = Eye::new(v.clone()).seen(None, 9.0, &Solid);
    let mut p = Painter::default();
    p.draw(&v, &seen, [480, 270], &mut Still(scene([480, 270])));
    assert_eq!(p.inks[0].how.size, [960, 540]);
}

/// How long each piece takes: the best and the middle of some rounds.
/// `film.sh whole --lib -- --ignored --nocapture how_long`
#[test]
#[ignore = "takes the time"]
fn how_long_everything_takes() {
    use super::lay::Place;
    use bhippi_video::seen::Spot;

    let time = |name: &str, one: &mut dyn FnMut()| {
        let mut all: Vec<f64> = (0..15)
            .map(|_| {
                let begun = std::time::Instant::now();
                one();
                begun.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        all.sort_by(f64::total_cmp);
        println!("measured {name}: {:.2} best, {:.2} middle", all[0], all[7]);
    };
    let scene = |size| {
        planes(size, |x, y| {
            [255.0 * x, 255.0 * y, 128.0 + 100.0 * (x * 40.0).sin() * (y * 30.0).cos(), 1.0]
        })
    };
    let copy = scene([960, 540]);
    for size in [[800, 450], [960, 540], [1280, 720], [1600, 900], [1920, 1080]] {
        let mut out = vec![0; (size[0] * size[1] * 4) as usize];
        time(&format!("a copy painted at {size:?}"), &mut || copy.paint(size, &mut out));
    }
    let size = [1920, 1080];
    let sheet = Sheet::of(&copy, copy.size);
    let mut to = Sheet::new(size, Some([9, 9, 9]));
    let mut spot = Spot {
        x: 0.1,
        y: 0.1,
        scale: 0.35,
        turn: 0.0,
        crop: [0.0; 4],
        focus: [0.5; 2],
        whole: false,
    };
    for (scale, turn) in [(0.35, 0.0), (0.5, 0.0), (1.3, 0.0), (0.35, 8.0), (0.5, 8.0), (1.3, 8.0)]
    {
        (spot.scale, spot.turn) = (scale, turn);
        let at = Place::new(&spot, copy.size, size, size);
        time(&format!("laid at {scale}, turned by {turn}"), &mut || {
            lay(&mut to, &sheet, &at, 0.85, Blend::Normal);
        });
    }
    time("a new sheet", &mut || drop(Sheet::new(size, None)));
    let large = Sheet::of(&copy, size);
    for blend in [Blend::Normal, Blend::Screen, Blend::Overlay] {
        time(&format!("put on it, {blend:?}"), &mut || to.put(&large, [0, 0], 0.7, blend));
    }
    for e in bhippi_video::table::EFFECTS.iter() {
        let nums = e.knobs.iter().map(|k| k.usual).collect();
        let fx = [Fx::Known { info: e, nums }];
        let mut s = large.clone();
        time(&format!("effect {}", e.id), &mut || effects::apply(&mut s, &fx, 1.25));
    }
    let (a, b) = (large.clone(), Sheet::new(size, Some([200, 90, 20])));
    for w in bhippi_video::table::TRANSITIONS.iter() {
        time(&format!("way {}", w.id), &mut || {
            drop(ways::between(w.id, 0.4, a.clone(), b.clone()));
        });
    }
    for (name, look) in [("contrast", "contrast=0.3"), ("a look", "look=ember")] {
        let v = video(&format!("clip_add source=red at=0 length=1s {look} id=a"));
        let eye = Eye::new(v.clone());
        let seen = eye.seen(None, 3.0, &Solid);
        let Some(Thing::Shot(s)) = seen.things.last() else { panic!() };
        let (grade, mut s) = (Grade::of(&s.change), large.clone());
        time(&format!("colours, {name}"), &mut || grade.on(&mut s.bgra, false, 1.0));
    }
    for words in [
        "title_add \"NIGHT AT THE LAKE\" at=0 length=3s style=rise size=10",
        "subtitle_add text=\"They reach the old lighthouse before the rain\" at=0 length=4s",
    ] {
        let v = video(words);
        let eye = Eye::new(v.clone());
        let mut painter = Painter::default();
        let mut f = 0.0;
        time(&words[..12], &mut || {
            let seen = eye.seen(None, f % 90.0, &Solid);
            painter.draw(&v, &seen, size, &mut Paints::default());
            f += 1.0;
        });
    }
}
