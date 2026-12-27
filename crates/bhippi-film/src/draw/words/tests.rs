use bhippi_video::commands::{NoWorld, run};
use bhippi_video::doc::Video;
use bhippi_video::seen::{Eye, Thing};
use bhippi_video::time::Rate;

use super::*;
use crate::draw::Sheet;

fn words(commands: &str, at: f64) -> Words {
    let v = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
    let v = run(&v, &NoWorld, commands).unwrap_or_else(|e| panic!("{commands}: {e}")).video;
    let mut seen = Eye::new(v).seen(None, at, &());
    match seen.things.pop() {
        Some(Thing::Words(w)) => w,
        _ => panic!("no words at {at}: {commands}"),
    }
}

const SIZE: [u32; 2] = [960, 540];

fn drawn(commands: &str, at: f64) -> Drawing {
    drawing(&words(commands, at), 30.0, SIZE)
}

fn stamps(d: &Drawing) -> Vec<&Stamp> {
    let all = d.parts.iter();
    all.filter_map(|p| if let Part::Letter(s) = p { Some(s) } else { None }).collect()
}

/// On black, as the painter does it.
fn sheet(commands: &str, at: f64, size: [u32; 2]) -> Sheet {
    let mut to = Sheet::new(size, Some([0; 3]));
    if let Some(ink) = Texts::default().ink(&words(commands, at), 30.0, size) {
        to.put(&ink.sheet, ink.at, 1.0, bhippi_video::seen::Blend::Normal);
    }
    to
}

/// How much light there is, and its middle.
fn light(s: &Sheet) -> (f64, [f64; 2]) {
    let (mut all, mut x, mut y) = (0.0, 0.0, 0.0);
    for (i, p) in s.bgra.as_chunks::<4>().0.iter().enumerate() {
        let v = f64::from(p[1]);
        all += v;
        x += v * (i % s.size[0] as usize) as f64;
        y += v * (i / s.size[0] as usize) as f64;
    }
    (all / 255.0, [x / all / f64::from(s.size[0]), y / all / f64::from(s.size[1])])
}

/// Beside small letters the second line is nearly a third as large, beside
/// large ones a fifth.
#[test]
fn the_second_line_keeps_calm() {
    let small = |size: f64| {
        let d = drawn(&format!("title_add \"One\" sub=\"two\" style=still size={size}"), 1.0);
        let sizes: Vec<f32> = stamps(&d).iter().map(|s| s.size).collect();
        sizes[sizes.len() - 1] / sizes[0]
    };
    for (size, want) in [(8.0, 0.32), (14.0, 0.3), (20.0, 0.21), (30.0, 0.2)] {
        assert!((small(size) - want).abs() < 0.001, "{size}: {}", small(size));
    }
}

#[test]
fn a_title_stands_where_it_should() {
    let t = "title_add HELLO at=0 length=4s style=still size=12";
    let d = drawn(t, 30.0);
    let mid = [(d.frame[0] + d.frame[2]) / 2.0, (d.frame[1] + d.frame[3]) / 2.0];
    assert!((mid[0] - 480.0).abs() < 0.1 && (mid[1] - 243.0).abs() < 0.1, "{mid:?}");
    assert!((stamps(&d)[0].size - 64.8).abs() < 0.01);
    let (much, mid) = light(&sheet(t, 30.0, SIZE));
    assert!(
        much > 2_000.0 && (mid[0] - 0.5).abs() < 0.01 && (mid[1] - 0.45).abs() < 0.01,
        "{mid:?}"
    );
    // The same at another size.
    let (large, there) = light(&sheet(t, 30.0, [1920, 1080]));
    assert!(
        (large / much - 4.0).abs() < 0.15 && (there[0] - mid[0]).abs() < 0.002,
        "{}",
        large / much
    );
    // What is too long is written smaller.
    let long =
        drawn("title_add \"A very long title that nobody can read\" at=0 length=4s size=20", 60.0);
    assert!((long.frame[2] - long.frame[0] - 960.0 * 0.88).abs() < 0.5);
    let left = drawn("title_add A at=0 length=4s style=still align=left x=0.1", 30.0);
    assert!((left.frame[0] - 96.0).abs() < 0.01);
}

#[test]
fn titles_come_and_go() {
    let at =
        |style: &str, at: f64| drawn(&format!("title_add WORDS at=0 length=3s style={style}"), at);
    let seen = |d: &Drawing| stamps(d).len();
    for (style, start) in
        [("fade", 0), ("rise", 0), ("track", 0), ("type", 1), ("pop", 1), ("still", 5)]
    {
        assert_eq!(seen(&at(style, 0.0)), start, "{style} at its start");
        assert_eq!(seen(&at(style, 60.0)), 5, "{style} while it stands");
    }
    // One letter after the other.
    assert_eq!((seen(&at("type", 3.5)), seen(&at("type", 7.0))), (3, 5));
    let (early, late) = (at("rise", 8.0), at("rise", 60.0));
    assert!(seen(&early) == 5 && stamps(&early)[4].at[1] > stamps(&late)[4].at[1]);
    // It stands still until it goes, and is not drawn again.
    let mut texts = Texts::default();
    let t = |at| words("title_add WORDS at=0 length=3s style=rise", at);
    let a = texts.ink(&t(40.0), 30.0, SIZE).unwrap();
    assert!(Arc::ptr_eq(&a, &texts.ink(&t(70.0), 30.0, SIZE).unwrap()));
    assert!(!Arc::ptr_eq(&a, &texts.ink(&t(85.0), 30.0, SIZE).unwrap()));
    assert!(texts.ink(&t(0.0), 30.0, SIZE).is_none());
}

#[test]
fn a_name_with_its_line() {
    let text = "title_add \"Mira Dass\" sub=Guide at=0 length=4s style=lower x=0.1 y=0.8 size=8";
    let d = drawn(text, 60.0);
    let Part::Plate { at, colour, .. } = &d.parts[0] else { panic!("no line") };
    assert_eq!(*colour, [1.0, 180.0 / 255.0, 94.0 / 255.0, 1.0]);
    assert!(at[2] < 96.0 && at[3] - at[1] > 70.0, "{at:?}");
    let s = stamps(&d);
    assert_eq!(s.len(), 8 + 5);
    assert!((s[0].at[0] - 96.0).abs() < 0.01 && s[8].size < s[0].size);
    assert!(d.frame[3] > s[8].at[1]);
}

#[test]
fn what_does_not_fit_is_written_smaller() {
    let of = |text: &str| {
        let d = drawn(text, 30.0);
        (d.size, d.frame[2] - d.frame[0])
    };
    let (size, wide) = of("title_add HI at=0 length=4s size=9");
    assert!((size - 9.0).abs() < 0.001 && wide < 200.0, "{size} {wide}");
    let long = "title_add \"A very long title that goes on and on until it ends\" at=0 length=4s";
    let (size, wide) = of(&format!("{long} size=9"));
    assert!(size < 8.0 && (wide - 960.0 * 0.88).abs() < 1.0, "{size} {wide}");
}

#[test]
fn turned_around_its_middle() {
    let (_, flat) = light(&sheet("title_add HOOH at=0 length=4s style=still size=20", 30.0, SIZE));
    let t = "title_add HOOH at=0 length=4s style=still size=20 turn=90";
    let s = sheet(t, 30.0, SIZE);
    let (_, mid) = light(&s);
    assert!((mid[0] - flat[0]).abs() < 0.02 && (mid[1] - flat[1]).abs() < 0.03, "{mid:?} {flat:?}");
    // It is high now, not wide.
    let lit = |x: usize, y: usize| s.bgra.as_chunks::<4>().0[y * 960 + x][1] > 128;
    let wide = (0..960).filter(|x| (0..540).any(|y| lit(*x, y))).count();
    let high = (0..540).filter(|y| (0..960).any(|x| lit(x, *y))).count();
    assert!(high > wide * 2, "{wide} {high}");
}

#[test]
fn subtitles_in_two_even_rows() {
    let long = "subtitle_add text=\"They reach the old lighthouse before the rain comes down on the bay\" at=0 length=4s";
    let d = drawn(long, 30.0);
    let mut rows: Vec<f32> = stamps(&d).iter().map(|s| s.at[1]).collect();
    rows.dedup();
    assert_eq!(rows.len(), 2);
    assert!((rows[1] - 540.0 * 0.885).abs() < 0.01 && rows[0] < rows[1]);
    let ends = |y: f32| {
        let on = stamps(&d).into_iter().filter(|s| s.at[1] == y).map(|s| s.at[0]);
        on.fold((f32::MAX, f32::MIN), |a, x| (a.0.min(x), a.1.max(x)))
    };
    let (a, b) = (ends(rows[0]), ends(rows[1]));
    let (a, b) = (a.1 - a.0, b.1 - b.0);
    assert!(a / b < 1.5 && b / a < 1.5, "{a} {b}");
    assert!(d.shadow.is_some());
}

#[test]
fn words_light_up_when_they_are_said() {
    let line = "subtitle_add text=\"one two three four\" at=0 length=4s\nsubtitles_style ";
    let at = |style: &str, at: f64| drawn(&format!("{line}{style}"), at);
    // Spread evenly over 3.6 s: "two" comes after 0.9 s.
    let d = at("word", 30.0);
    let much: Vec<f32> = stamps(&d).iter().map(|s| s.colour[3]).collect();
    assert_eq!((much[0], much[4]), (1.0, 1.0));
    assert!(much[7] < 0.5);
    assert!(d.parts.iter().any(|p| matches!(p, Part::Plate { .. })), "a line under the word");
    let d = at("plate", 30.0);
    assert!(matches!(d.parts[0], Part::Plate { round, .. } if round > 3.0) && d.shadow.is_none());
    // Large ones: three words, then the last by itself.
    let d = at("big", 30.0);
    let (edges, letters): (Vec<_>, Vec<_>) = stamps(&d).into_iter().partition(|s| s.edge > 0.0);
    assert_eq!((edges.len(), letters.len()), (11, 11));
    assert_eq!(letters.iter().filter(|s| s.colour[2] < 0.5).count(), 3, "TWO is yellow");
    assert_eq!(stamps(&at("big", 90.0)).len(), 8);
}

#[test]
fn emojis_are_drawn() {
    let s = sheet("title_add 🔥 at=0 length=4s style=still size=40", 30.0, SIZE);
    let hot = s.bgra.as_chunks::<4>().0.iter().filter(|p| p[2] > 200 && p[0] < 120).count();
    assert!(hot > 5_000, "{hot}");
}
