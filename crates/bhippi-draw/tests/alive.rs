//! Figures that live (media plan M45): layers inside others, shadows, pen
//! lines, parts that bend, drawings that change, hair that swings after.

use bhippi_draw::{DrawDoc, Pic, sheet};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn doc(text: &str) -> DrawDoc {
    DrawDoc::from_text(text, None).unwrap_or_else(|e| panic!("{e}"))
}

fn code(text: &str) -> &'static str {
    DrawDoc::from_text(text, None).expect_err("it is refused").code
}

fn covers(p: &Pic) -> f64 {
    p.px.iter().map(|c| f64::from(c[3]) / 255.0).sum()
}

/// How much of a column is covered, in pixels.
fn column(p: &Pic, x: usize) -> f64 {
    (0..p.h).map(|y| f64::from(p.px[y * p.w + x][3]) / 255.0).sum()
}

/// The middle of what is painted.
fn middle(p: &Pic) -> [f64; 2] {
    let all = covers(p).max(1e-9);
    let sum = |k: usize| -> f64 {
        p.px.iter()
            .enumerate()
            .map(|(i, c)| ([i % p.w, i / p.w][k] as f64 + 0.5) * f64::from(c[3]) / 255.0)
            .sum()
    };
    [sum(0) / all, sum(1) / all]
}

#[test]
fn a_layer_shows_only_inside_others_and_leaves_their_rim_alone() {
    for kind in ["vector", "paint", "pixel"] {
        let face = format!(
            "canvas size=[60, 60] kind={kind}\nlayer_add name=face\ncircle center=[30, 30] radius=20 color=#00f\n"
        );
        let lit = format!(
            "{face}layer_add name=red inside=face\nrect at=[0, 0] size=[60, 60] color=#f00"
        );
        let (plain, both) = (doc(&face).frame(0, 1.0), doc(&lit).frame(0, 1.0));
        // Red wherever the face is, exactly as solid as the face, and not
        // one bit of blue at its rim.
        for (a, b) in plain.px.iter().zip(&both.px) {
            assert_eq!(a[3], b[3], "{kind}");
            assert!(b[3] == 0 || b[..3] == RED[..3], "{kind}: {b:?}");
        }
        // Hidden, a layer still cuts what is inside it.
        let cut = doc(&format!("{lit}\nlayer_set layer=face visible=false")).frame(0, 1.0);
        assert!((covers(&cut) - covers(&plain)).abs() < 1.0, "{kind}");
    }
    // Inside two of them, and inside one that is itself inside another.
    let two = doc(
        "canvas size=[40, 10]\nlayer_add name=a\nrect at=[0, 0] size=[10, 10] color=#00f\nlayer_add name=b\nrect at=[20, 0] size=[10, 10] color=#00f\nlayer_add name=c inside=[a, b]\nrect at=[5, 2] size=[30, 2] color=#f00\nlayer_add name=d inside=c\nrect at=[0, 2] size=[24, 1] color=#0f0",
    );
    let p = two.frame(0, 1.0);
    let row = |y: usize| -> String {
        let one = |c: &[u8; 4]| match *c {
            RED => 'R',
            BLUE => 'B',
            [0, 255, 0, 255] => 'G',
            _ => '.',
        };
        p.px[y * 40..y * 40 + 40].iter().map(one).collect()
    };
    assert_eq!(row(2), "BBBBBGGGGG..........GGGGRRRRRR..........");
    assert_eq!(row(3), "BBBBBRRRRR..........RRRRRRRRRR..........");
}

#[test]
fn what_is_inside_a_part_goes_along_with_it() {
    let text = "canvas size=[80, 80] kind=vector\nlayer_add name=eye\nellipse center=[40, 40] radius=[20, 12] color=#fff\nlayer_add name=iris inside=eye\ncircle center=[40, 40] radius=6 color=#00f\npart layer=eye joint=[40, 40]\npose layer=eye by=[10, -5] turn=90 size=1.5";
    let d = doc(text);
    let blue = |p: &Pic| {
        let mut only = p.clone();
        only.px.iter_mut().filter(|c| c[2] < 200 || c[0] > 60).for_each(|c| *c = [0; 4]);
        only
    };
    let at = middle(&blue(&d.frame(0, 1.0)));
    assert!((at[0] - 50.0).abs() < 0.1 && (at[1] - 35.0).abs() < 0.1, "{at:?}");
    let own = covers(&d.cel(2, 0, 1.0));
    assert!(
        (own - std::f64::consts::PI * 81.0).abs() < 1.5,
        "one and a half times as large: {own}"
    );
}

#[test]
fn a_shape_is_painted_only_on_what_its_layer_shows() {
    for kind in ["vector", "paint", "pixel"] {
        let mouth = format!(
            "canvas size=[60, 40] kind={kind}\nellipse center=[30, 20] radius=[20, 10] color=#00f\n"
        );
        let teeth = format!(
            "{mouth}rect at=[0, 0] size=[60, 20] color=#f00 inside=true\nline points=[0, 35, 59, 35] color=#f00 width=30 inside=true"
        );
        let (plain, both) = (doc(&mouth).frame(0, 1.0), doc(&teeth).frame(0, 1.0));
        for (i, (a, b)) in plain.px.iter().zip(&both.px).enumerate() {
            // Colours of a nearly empty pixel are kept in few steps.
            assert!(a[3].abs_diff(b[3]) <= 1, "{kind} at {i}: {a:?} {b:?}");
            assert!(b[3] < 40 || b[0] > 200, "{kind} at {i}: {b:?}");
        }
    }
}

#[test]
fn a_pen_line_is_as_wide_as_it_is_told() {
    let line = |more: &str| {
        doc(&format!(
            "canvas size=[240, 60] kind=vector\nline points=[20, 30, 220, 30] color=#000 {more}"
        ))
        .frame(0, 1.0)
    };
    let p = line("widths=[2, 12, 4]");
    for (x, want) in [(21, 2.1), (120, 12.0), (218, 4.1)] {
        let got = column(&p, x);
        assert!((got - want).abs() < 0.35, "at {x}: {got} for {want}");
    }
    let wide: Vec<f64> = (22..=119).map(|x| column(&p, x)).collect();
    assert!(wide.windows(2).all(|w| w[1] >= w[0] - 0.26), "it grows without a step back");
    assert!(wide.windows(2).all(|w| w[1] - w[0] < 0.6), "and without a jump");
    // The same width all along is the line there was before.
    let (a, b) = (line("widths=[9]"), line("width=9"));
    let off = a.px.iter().zip(&b.px).filter(|(a, b)| a[3].abs_diff(b[3]) > 20).count();
    assert!(off < 3, "{off} pixels differ");
    // A tip that comes to a point does not break into dashes.
    let p = line("widths=[6, 0]");
    assert!((20..219).all(|x| column(&p, x) > 0.1));
    assert_eq!(
        code(
            "canvas size=[9, 9] kind=vector\ncircle center=[4, 4] radius=3 color=#000\ncurve points=[0, 0, 5, 5] closed=true color=#000 widths=[1, 2]"
        ),
        "too_few"
    );
    assert_eq!(
        code("canvas size=[9, 9] kind=vector\npath d=\"M0 0H5V5Z\" color=#000 widths=[1, 2]"),
        "missing_parameter"
    );
}

#[test]
fn a_pen_line_has_no_holes_in_tight_corners() {
    for path in [
        "curve points=[40, 60, 60, 40, 80, 60, 60, 80, 45, 60]",
        "path d=\"M 30 30 L 90 32 L 34 40 L 90 90 L 30 88\"",
        "path d=\"M 60 60 C 120 0 0 0 62 64 C 124 128 0 128 58 62\"",
        "curve closed=true points=[40, 40, 80, 42, 78, 80, 41, 79]",
    ] {
        for scale in [1.0, 3.0] {
            let draw = |more: &str| {
                doc(&format!("canvas size=[120, 120] kind=vector\n{path} stroke=#000 {more}"))
                    .frame(0, scale)
            };
            let (pen, line) = (draw("widths=[14, 14, 14]"), draw("width=14"));
            let off = pen.px.iter().zip(&line.px).filter(|(a, b)| a[3].abs_diff(b[3]) > 70).count();
            assert!(off as f32 <= 6.0 * scale, "{path} at {scale}: {off} pixels differ");
        }
    }
}

/// A lock of hair that hangs from [100, 20] down to [100, 120].
const LOCK: &str = "canvas size=[200, 160] kind=KIND\nlayer_add name=lock\npolygon points=[95, 20, 105, 20, 102, 120, 98, 120] color=#00f\npart layer=lock joint=[100, 20] tip=[100, 120]\n";

#[test]
fn a_part_bends_little_at_its_root_and_fully_at_its_tip() {
    let turned = |far: f64, turn: f64| {
        let (s, c) = turn.to_radians().sin_cos();
        [100.0 - far * s, 20.0 + far * c]
    };
    for kind in ["vector", "paint"] {
        let d = doc(&format!("{}pose layer=lock bend=40", LOCK.replace("KIND", kind)));
        let tip = d.placed(0)[0].tip.expect("a tip").map(f64::from);
        let want = turned(100.0, 40.0);
        assert!((tip[0] - want[0]).hypot(tip[1] - want[1]) < 0.01, "{tip:?}");
        let p = d.frame(0, 1.0);
        for far in [10.0, 30.0, 60.0, 95.0] {
            let [x, y] = turned(far, 40.0 * (far / 100.0f64).powf(1.4));
            let on = p.get(x as i32, y as i32).expect("in the picture");
            assert!(
                on[3] > 200,
                "{kind}: the middle of the lock {far} from its root is at {x:.1}, {y:.1}"
            );
        }
        // Turned as it is, it keeps its width and so its area.
        let before = covers(&doc(&LOCK.replace("KIND", kind)).frame(0, 1.0));
        assert!((covers(&p) - before).abs() < before * 0.02, "{kind}: {} of {before}", covers(&p));
    }
    // A shine on the lock bends with it: nothing of it leaves the lock.
    let shine = "layer_add name=shine\nline points=[100, 24, 100, 118] color=#f00 width=2\nlayer_set layer=shine inside=lock\n";
    let d = doc(&format!("{}{shine}pose layer=lock bend=40", LOCK.replace("KIND", "vector")));
    let steps = (4000..98_000).map(|i| f64::from(i) / 1000.0);
    let angle = |far: f64| (40.0 * (far / 100.0f64).powf(1.4)).to_radians();
    let long: f64 =
        steps.map(|far| 0.001f64.hypot(far * (angle(far + 0.001) - angle(far)))).sum::<f64>();
    let bent = covers(&d.cel(2, 0, 1.0));
    assert!((bent - 2.0 * long).abs() < 5.0, "{bent}, and it is {long} long and 2 wide");
    // What hangs at its tip stays there.
    let bead = "layer_add name=bead\ncircle center=[100, 120] radius=5 color=#f00\npart layer=bead joint=[100, 120] on=lock\n";
    let d = doc(&format!("{}{bead}pose layer=lock bend=40", LOCK.replace("KIND", "vector")));
    let (at, want) = (middle(&d.cel(2, 0, 1.0)), turned(100.0, 40.0));
    assert!((at[0] - want[0]).hypot(at[1] - want[1]) < 0.1, "{at:?} for {want:?}");
}

const MOUTH: &str = "canvas size=[100, 80] kind=vector\nlayer_add name=mouth\npath d=\"M 30 40 Q 50 44 70 40 Q 50 44 30 40 Z\" color=#701020 stroke=#200008 width=2\nlayer_add name=open\npath d=\"M 30 40 Q 50 44 70 40 Q 50 84 30 40 Z\" color=#901030 stroke=#200008 width=4\n";

#[test]
fn a_mouth_opens_by_numbers() {
    let d = doc(&format!(
        "{MOUTH}frame_add count=4 copy=0\nmorph layer=mouth to=open amounts=[0, 0.5, 1, 0.25, 0]"
    ));
    assert!(!d.layers()[2].visible, "the other drawing is hidden");
    let shut = doc(&format!("{MOUTH}layer_set layer=open visible=false")).frame(0, 1.0);
    let open = doc(&format!("{MOUTH}layer_set layer=mouth visible=false")).frame(0, 1.0);
    assert_eq!(d.frame(0, 1.0), shut);
    assert_eq!(d.frame(4, 1.0), shut);
    assert_eq!(d.frame(2, 1.0), open);
    let low =
        |f: usize| d.shapes(1, f)[0].path.clone().compute_tight_bounds().expect("a box").bottom();
    let [a, b, c, e] = [low(0), low(1), low(2), low(3)];
    assert!((b - (a + c) / 2.0).abs() < 1.1 && e < b && e > a, "{a} {e} {b} {c}");
    let half = &d.shapes(1, 1)[0];
    assert_eq!(half.stroke.expect("a line").1, 3.0);
    assert_eq!(half.fill.expect("a colour").color, [128, 16, 40, 255]);
    // Fewer numbers than frames: the frames between are filled smoothly.
    let d =
        doc(&format!("{MOUTH}frame_add count=8 copy=0\nmorph layer=mouth to=open amounts=[0, 1]"));
    let low: Vec<f32> = (0..9)
        .map(|f| d.shapes(1, f)[0].path.clone().compute_tight_bounds().expect("a box").bottom())
        .collect();
    assert!(low.windows(2).all(|w| w[1] > w[0]), "{low:?}");
    // Drawings that do not go together are named, with what differs.
    let e = DrawDoc::from_text(&MOUTH.replace("Q 50 84 30 40 Z", "Q 50 84 40 50 L 30 40 Z"), None)
        .and_then(|mut d| d.run("morph layer=mouth to=open amounts=[0]"))
        .expect_err("they differ");
    assert_eq!(e.code, "cannot_change");
    assert!(
        e.message.contains("shape 1 is a path of 2 pieces in one and of 3 in the other"),
        "{e}"
    );
}

#[test]
fn what_hangs_swings_after_and_comes_to_rest() {
    let head = "layer_add name=head under=lock\ncircle center=[100, 30] radius=20 color=#f00\npart layer=head joint=[100, 60]\npart layer=lock joint=[100, 20] tip=[100, 120] on=head\nframe_add count=47 copy=0\nclip name=nod from=0 to=47 fps=24 looping=false\n";
    let own = LOCK
        .replace("KIND", "vector")
        .replace("part layer=lock joint=[100, 20] tip=[100, 120]\n", "");
    // The head jumps 12 pixels to the right and stays there.
    let jump = format!(
        "{own}{head}pose layer=head by=[0, 0] frame=5\npose layer=head by=[12, 0] frame=7\n"
    );
    let bends = |more: &str| -> Vec<f32> {
        let d = doc(&format!("{jump}swing layers=lock {more}"));
        let l = d.layers().iter().find(|l| l.name == "lock").expect("the lock");
        (0..48).map(|f| l.part.as_ref().expect("a part").pose(f, 48).bend).collect()
    };
    let b = bends("speed=2 fade=0.15");
    assert!(b[..5].iter().all(|v| *v == 0.0), "at rest before: {b:?}");
    // The tip stays behind: it hangs down, so it turns clockwise, to the left.
    let first = b.iter().copied().fold(0.0, f32::max);
    assert!((4.0..30.0).contains(&first), "{b:?}");
    let back = b.iter().copied().fold(0.0, f32::min);
    assert!(
        back < -first * 0.35 && back > -first,
        "it swings over to the other side: {back} {first}"
    );
    assert!(b[44..].iter().all(|v| v.abs() < first * 0.15), "and comes to rest: {b:?}");
    // Two swings a second are twelve frames each: from one side to the other
    // in six.
    let top = b.iter().position(|v| *v == first).expect("there") as i32;
    let low = b.iter().position(|v| *v == back).expect("there") as i32;
    assert!((low - top - 6).abs() <= 1, "{top} {low}");
    assert!(bends("speed=2 fade=0.15 amount=2")[top as usize] > first * 1.5);
    // Nothing moves, nothing swings, and that is said.
    assert_eq!(code(&format!("{own}{head}swing layers=lock")), "nothing_moves");
    // In a loop the last frame leads to the first.
    let head = head.replace("count=47", "count=15").replace("to=47", "to=15");
    let turns = "part layer=head joint=[100, 60] cycle=true\nposes layer=head turns=[-10, 10]\nswing layers=lock speed=2.5";
    let d = doc(&format!("{own}{head}{turns}"));
    let p = d
        .layers()
        .iter()
        .find_map(|l| l.part.clone().filter(|_| l.name == "lock"))
        .expect("a part");
    let all: Vec<f32> = (0..16).map(|f| p.pose(f, 16).bend).collect();
    let step = |i: usize| (all[(i + 1) % 16] - all[i]).abs();
    let most = (0..15).map(step).fold(0.0, f32::max);
    assert!(most > 0.5 && step(15) <= most * 1.05, "{} at the seam, {most} elsewhere", step(15));
    assert_eq!(code("canvas size=[9, 9]\nswing layers=main"), "no_joint");
}

#[test]
fn a_shadow_goes_wherever_what_throws_it_goes() {
    let face = "canvas size=[100, 100] kind=vector\nlayer_add name=face\nrect at=[20, 20] size=[60, 60] color=#fff\nlayer_add name=hair\nrect at=[10, 10] size=[80, 30] color=#000\npart layer=hair joint=[50, 25]\nframe_add count=1 copy=0\n";
    let d = doc(&format!(
        "{face}shadow name=dark of=hair color=#f00 by=[3, 8] inside=face under=hair\npose layer=hair by=[0, 0] frame=0\npose layer=hair by=[0, 10] frame=1"
    ));
    let name = |d: &DrawDoc, n: &str| d.layers().iter().position(|l| l.name == n).expect("a layer");
    let at = |f: usize| d.cel(name(&d, "dark"), f, 1.0).bounds().expect("a shadow");
    assert_eq!(at(0), [20, 20, 60, 28], "on the face only, 8 lower than the hair");
    assert_eq!(at(1), [20, 28, 60, 30]);
    assert_eq!(d.frame(0, 1.0).get(50, 45), Some(RED));
    // The shadow of two is one: they do not add up.
    let two = doc(
        "canvas size=[40, 20]\nlayer_add name=a\nrect at=[0, 0] size=[20, 10] color=#000\nlayer_add name=b\nrect at=[10, 0] size=[20, 10] color=#000\nshadow name=s of=[a, b] color=#ff000080 by=[0, 5]",
    );
    let p = two.cel(name(&two, "s"), 0, 1.0);
    assert!(p.px.iter().all(|c| c[3] == 0 || *c == [255, 0, 0, 128]));
    assert_eq!(p.bounds(), Some([0, 5, 30, 10]));
    // A soft one keeps its middle and what it covers.
    let soft = |s: u32| {
        doc(&format!("canvas size=[100, 100] kind=vector\nlayer_add name=a\ncircle center=[50, 50] radius=20 color=#000\nshadow name=s of=a color=#f00 soft={s}")).cel(2, 0, 1.0)
    };
    let (hard, soft) = (soft(0), soft(12));
    assert!((covers(&hard) - covers(&soft)).abs() < 3.0, "{} {}", covers(&hard), covers(&soft));
    assert!((middle(&soft)[0] - 50.0).abs() < 0.05 && (middle(&soft)[1] - 50.0).abs() < 0.05);
    let edge = |p: &Pic| (0..100).filter(|x| (30..225).contains(&p.px[50 * 100 + x][3])).count();
    assert!(
        edge(&hard) <= 2 && (14..=36).contains(&edge(&soft)),
        "{} {}",
        edge(&hard),
        edge(&soft)
    );
    assert_eq!(
        code(
            "canvas size=[9, 9]\nshadow name=s of=main color=#000\ndots points=[1, 1] color=#000 layer=s"
        ),
        "is_a_shadow"
    );
}

#[test]
fn the_other_eye_is_a_mirrored_copy() {
    let eye = "canvas size=[100, 60] kind=vector\nlayer_add name=right\npath d=\"M 60 30 Q 75 10 90 30 Q 75 50 60 30 Z\" color=#00f\nlayer_add name=shut\npath d=\"M 60 34 Q 75 20 92 36 Q 75 22 60 34 Z\" color=#00f\npart layer=right joint=[75, 30] tip=[90, 30]\nframe_add count=2 copy=0\nmorph layer=right to=shut amounts=[0, 1, 0.5]\npose layer=right turn=20 by=[4, 2] frame=2\nlayer_add name=left copy=right mirror=true";
    let d = doc(eye);
    let at = |n: &str| d.layers().iter().position(|l| l.name == n).expect("a layer");
    for f in 0..3 {
        let (a, b) = (d.cel(at("right"), f, 1.0).flipped(true), d.cel(at("left"), f, 1.0));
        let off = a.px.iter().zip(&b.px).filter(|(a, b)| a[3].abs_diff(b[3]) > 40).count();
        assert!(off <= 2, "frame {f}: {off} pixels differ");
    }
    // Copied before it moves, it takes the shut eye of the first one mirrored.
    let (before, moves) = eye.split_once("frame_add").expect("a clip");
    let (moves, copy) = moves.split_once("layer_add").expect("a copy");
    let later = moves.replace("layer=right", "layer=left").replace("by=[4, 2]", "by=[-4, 2]");
    let later = later.replace("turn=20", "turn=-20").replace(" count=2 copy=0", "");
    let turned = doc(&format!("{before}layer_add{copy}\nframe_add{moves}{}", &later[1..]));
    for f in 0..3 {
        assert_eq!(turned.cel(at("left"), f, 1.0), d.cel(at("left"), f, 1.0), "frame {f}");
    }
    // The joint of the right one is at 75, moved by 4 and 2.
    assert_eq!(d.placed(0)[1].joint, [100.0 - 79.0, 32.0]);
}

#[test]
fn a_shape_is_drawn_with_its_other_half() {
    for kind in ["vector", "paint", "pixel"] {
        let p = doc(&format!(
            "canvas size=[101, 40] kind={kind}\nline points=[10, 5, 40, 30] color=#f00 width=4 mirror=true\npath d=\"M 5 8 L 30 8 L 12 30 Z\" color=#00f mirror=true\ncurve points=[20, 35, 30, 30, 44, 36] stroke=#f00 widths=[1, 5, 0] mirror=true"
        ))
        .frame(0, 1.0);
        let other = p.flipped(true);
        let unlike = |a: &[u8; 4], b: &[u8; 4]| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 40);
        let off = p.px.iter().zip(&other.px).filter(|(a, b)| unlike(a, b)).count();
        assert!(off <= if kind == "pixel" { 0 } else { 4 }, "{kind}: {off} pixels differ");
        assert!(covers(&p) > 800.0 && column(&p, 50) == 0.0, "{kind}");
    }
    // About any x, where shapes are exact.
    let two = doc(
        "canvas size=[100, 30] kind=vector\nrect at=[10, 10] size=[20, 10] color=#00f mirror=40\nrect at=[80, 0] size=[5, 5] color=#00f mirror=false",
    )
    .frame(0, 1.0);
    let wide = |x: usize| column(&two, x);
    assert_eq!([9, 10, 29, 30, 49, 50, 69, 70].map(wide), [0., 10., 10., 0., 0., 10., 10., 0.]);
    assert!((covers(&two) - 425.0).abs() < 0.01);
    let pixels = "canvas size=[20, 20]\nrect at=[0, 0] size=[5, 5] color=#00f mirror=";
    assert_eq!(code(&format!("{pixels}3")), "out_of_range");
    assert_eq!(code(&format!("{pixels}maybe")), "wrong_type");
}

#[test]
fn a_copy_is_mirrored_about_any_line_with_all_it_becomes() {
    let d = doc(
        "canvas size=[200, 60] kind=vector\nlayer_add name=right\nrect at=[80, 10] size=[20, 10] color=#00f\nlayer_add name=low\nrect at=[84, 40] size=[20, 10] color=#00f\nframe_add count=1 copy=0\nmorph layer=right to=low amounts=[0, 1]\nlayer_add name=left copy=right mirror=60\nlayer_add name=far copy=left mirror=true",
    );
    let at = |n: &str, f: usize| {
        let i = d.layers().iter().position(|l| l.name == n).expect("a layer");
        d.cel(i, f, 1.0).bounds().expect("something")
    };
    assert_eq!((at("left", 0), at("left", 1)), ([20, 10, 20, 10], [16, 40, 20, 10]));
    assert_eq!((at("far", 0), at("far", 1)), ([160, 10, 20, 10], [164, 40, 20, 10]));
}

#[test]
fn layers_that_name_each_other_stay_together() {
    let base = "canvas size=[20, 20] kind=vector\nlayer_add name=a\nrect at=[0, 0] size=[10, 10] color=#00f\nlayer_add name=b inside=a\nrect at=[5, 5] size=[10, 10] color=#f00\nlayer_add name=c inside=b\nrect at=[0, 0] size=[20, 20] color=#0f0\nshadow name=s of=[b, c] color=#000\n";
    let same = doc(&format!("{base}layer_set layer=a name=face\nlayer_set layer=b name=mark"));
    assert_eq!(same.frame(0, 1.0), doc(base).frame(0, 1.0));
    // Without the one between, the third lies inside the first.
    let less = doc(&format!("{base}layer_remove layer=b"));
    assert_eq!(less.layers()[2].inside, ["a"]);
    assert_eq!(less.cel(2, 0, 1.0).bounds(), Some([0, 0, 10, 10]));
    assert_eq!(code(&format!("{base}layer_set layer=a inside=c")), "hangs_on_itself");
    assert_eq!(code(&format!("{base}layer_set layer=a inside=s")), "hangs_on_itself");
    assert_eq!(code(&format!("{base}part layer=a joint=[0, 0] on=c")), "hangs_on_itself");
    assert_eq!(code(&format!("{base}layer_add name=x inside=[a, nose]")), "unknown_layer");
    // A part that hangs on something else keeps its joint, tip and poses.
    let arm = "part layer=b joint=[6, 6] tip=[14, 6]\npose layer=b turn=90\n";
    assert_eq!(code(&format!("{base}part layer=b on=a")), "missing_parameter");
    let hung = doc(&format!("{base}{arm}part layer=a joint=[0, 0]\npart layer=b on=a"));
    let b = hung.layers()[2].part.clone().expect("a part");
    assert_eq!((b.joint, b.tip, b.on.as_deref()), ([6.0, 6.0], Some([14.0, 6.0]), Some("a")));
    assert_eq!(hung.placed(0)[1].turn, 90.0);
    let free = doc(&format!("{base}layer_set layer=b inside=none"));
    assert_eq!(free.cel(2, 0, 1.0).bounds(), Some([5, 5, 10, 10]));
}

#[test]
fn an_svg_holds_masks_shadows_and_pen_lines() {
    let d = doc(
        "canvas size=[60, 60] kind=vector\nlayer_add name=face\ncircle center=[30, 30] radius=20 color=#fff\nrect at=[0, 40] size=[60, 20] color=#ccc inside=true\ncurve points=[20, 30, 30, 25, 40, 30] stroke=#000 widths=[0, 3, 0]\nshadow name=dark of=face color=#0008 by=[2, 3] soft=4\nlayer_add name=mark inside=face\nrect at=[0, 0] size=[30, 60] color=#f00",
    );
    let svg = sheet::svg(&d, 0).expect("shapes");
    for part in [
        "mask=\"url(#f1-u1)\"",
        "mask=\"url(#f3-w)\"",
        "filter=\"url(#f2-c)\"",
        "stdDeviation=\"2\"",
        "translate(2 3)",
    ] {
        assert!(svg.contains(part), "{part} in {svg}");
    }
    // Every name is there once.
    let mut ids: Vec<&str> =
        svg.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n);
}

/// What the AI of the media plan's M44 wrote a program for: keys at uneven
/// times, the same movement for several layers, and hair that opens when
/// the head drops.
#[test]
fn keys_lie_where_they_are_said_and_several_parts_move_alike() {
    let two = "canvas size=[60, 40] kind=vector\nlayer_add name=lid\nrect at=[10, 10] size=[10, 4] color=#f00\nlayer_add name=lash\nrect at=[10, 20] size=[10, 2] color=#0f0\nlayer_add name=lid_shut\nrect at=[10, 10] size=[30, 4] color=#f00\nlayer_add name=lash_shut\nrect at=[10, 20] size=[20, 2] color=#0f0\nlayer_add name=looks\npart layer=looks joint=[20, 20]\npart layer=lid joint=[15, 12] on=looks\npart layer=lash joint=[15, 21] on=looks\nframe_add count=12 copy=0\n";
    let d = doc(&format!(
        "{two}morph layer=[lid, lash] to=[lid_shut, lash_shut] amounts=[0, 1, 1, 0.5] frames=[0, 3, 9, 12]\nposes layer=[lid, lash] by=[0, 0, 0, 6] frames=[4, 7]\npose layer=[lid, lash] turn=0 frame=12"
    ));
    let wide = |layer: usize, f: usize| d.cel(layer, f, 1.0).bounds().expect("drawn");
    for (f, own, other) in [(0, 10, 10), (3, 30, 20), (6, 30, 20), (12, 20, 15)] {
        assert_eq!([wide(1, f)[2], wide(2, f)[2]], [own, other], "frame {f}");
    }
    assert_eq!([4, 7, 12].map(|f| wide(1, f)[1]), [10, 16, 16], "held after the last");
    assert_eq!([4, 7, 12].map(|f| wide(2, f)[1]), [20, 26, 26]);
    // An empty layer carries what hangs on it, and nobody calls it a mistake.
    let d = doc(&format!("{two}poses layer=looks by=[0, 0, 0, 8] frames=[0, 12]"));
    assert_eq!([0, 12].map(|f| d.cel(1, f, 1.0).bounds().expect("drawn")[1]), [10, 18]);
    assert_eq!([0, 12].map(|f| d.cel(2, f, 1.0).bounds().expect("drawn")[1]), [20, 28]);

    for (line, wanted) in [
        ("morph layer=[lid, lash] to=lid_shut amounts=[0, 1]", "wrong_count"),
        ("morph layer=lid to=lid_shut amounts=[0, 1] frames=[0, 3, 5]", "wrong_count"),
        ("morph layer=lid to=lid_shut amounts=[0, 1] frames=[3, 3]", "out_of_order"),
        ("morph layer=lid to=lid_shut amounts=[0, 1] frames=[0, 2.5]", "out_of_order"),
        ("morph layer=lid to=lid_shut amounts=[0, 1] frames=[0, 13]", "unknown_frame"),
        ("poses layer=lid turns=[0, 1] frames=[0, 3] step=3", "two_ways"),
        ("poses layer=[lid, lish] turns=[0, 1]", "unknown_layer"),
        ("poses layer=[lid, lid_shut] turns=[0, 1]", "no_joint"),
    ] {
        assert_eq!(code(&format!("{two}{line}")), wanted, "{line}");
    }
}

#[test]
fn hair_beside_the_head_opens_when_the_head_drops() {
    // A lock on either side, and one in the middle, all hanging down.
    let head = "canvas size=[200, 200] kind=vector\nlayer_add name=head\ncircle center=[100, 60] radius=40 color=#f00\nlayer_add name=left\ncurve points=[62, 60, 62, 100, 62, 130] stroke=#00f width=8\nlayer_add name=mid\ncurve points=[100, 60, 100, 100, 100, 130] stroke=#00f width=8\nlayer_add name=right\ncurve points=[138, 60, 138, 100, 138, 130] stroke=#00f width=8\npart layer=head joint=[100, 100]\npart layer=left joint=[62, 60] tip=[62, 130] on=head\npart layer=mid joint=[100, 60] tip=[100, 130] on=head\npart layer=right joint=[138, 60] tip=[138, 130] on=head\nframe_add count=23 copy=0\nposes layer=head by=[0, 0, 0, 14] frames=[4, 8]\n";
    let bends = |more: &str| -> [Vec<f32>; 3] {
        let d = doc(&format!("{head}swing layers=[left, mid, right] {more}"));
        ["left", "mid", "right"].map(|n| {
            let l = d.layers().iter().find(|l| l.name == n).expect("a lock");
            (0..24).map(|f| l.part.as_ref().expect("a part").pose(f, 24).bend).collect()
        })
    };
    let [left, mid, right] = bends("");
    // It drops from frame 4 on: the left one's tip goes left, which is
    // clockwise, the right one's as far to the right.
    assert!(left[6] > 1.0, "{left:?}");
    for f in 0..24 {
        assert!((left[f] + right[f]).abs() < 1e-3, "{f}: {} {}", left[f], right[f]);
        assert!(mid[f].abs() < 1e-3, "{f}: {}", mid[f]);
    }
    let most = |v: &[f32]| v.iter().fold(0f32, |m, b| m.max(b.abs()));
    assert!(most(&bends("flare=1.5")[0]) > most(&left) * 1.3);
    for more in ["flare=0", "stiff=true"] {
        assert!(bends(more).iter().all(|b| most(b) < 1e-3), "{more}");
    }
    // To the side they all swing alike, whatever they do besides.
    let across = head.replace("by=[0, 0, 0, 14]", "by=[0, 0, 14, 0]");
    let d = doc(&format!("{across}swing layers=[left, mid, right]"));
    let at = |n: &str| {
        let l = d.layers().iter().find(|l| l.name == n).expect("a lock");
        l.part.as_ref().expect("a part").pose(6, 24).bend
    };
    let [left, mid, right] = ["left", "mid", "right"].map(at);
    assert!((left - right).abs() < 1e-3 && mid > 1.0, "{left} {mid} {right}");
    assert!((0.8..1.0).contains(&(left / mid)), "{left} {mid}");
}
