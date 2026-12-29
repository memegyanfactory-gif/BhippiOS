//! Media tools plan M13 and M14: a drawing is where it was asked to be, in
//! numbers. Circles are round to the pixel, curves go through their points,
//! a turned arm stays on its joint, a hand reaches the point it was given.

use std::sync::Arc;

use bhippi_draw::{DrawDoc, Pic, Wanted, sheet};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn doc(text: &str) -> DrawDoc {
    DrawDoc::from_text(text, None).unwrap_or_else(|e| panic!("{e}"))
}

/// Pixels that a picture and its mirror image do not share: left and right,
/// top and bottom, across the diagonal.
fn uneven(p: &Pic) -> [usize; 3] {
    let differ = |f: &dyn Fn(usize, usize) -> [usize; 2]| {
        let mut n = 0;
        for y in 0..p.h {
            for x in 0..p.w {
                let [a, b] = f(x, y);
                n += usize::from(p.px[y * p.w + x] != p.px[b * p.w + a]);
            }
        }
        n
    };
    [differ(&|x, y| [p.w - 1 - x, y]), differ(&|x, y| [x, p.h - 1 - y]), differ(&|x, y| [y, x])]
}

/// Pixels on the wrong side of a circle (or between two).
fn wrong(p: &Pic, c: f64, r: [f64; 2]) -> usize {
    let cell = |i: usize| {
        let d =
            (((i % p.w) as f64 + 0.5 - c).powi(2) + ((i / p.w) as f64 + 0.5 - c).powi(2)).sqrt();
        d <= r[0] + 1e-9 && d > r[1] - 1e-9
    };
    (0..p.px.len()).filter(|i| (p.px[*i][3] > 0) != cell(*i)).count()
}

/// The middle and the area of what is drawn, by how much of each pixel it
/// covers.
fn mass(p: &Pic, cover: impl Fn([u8; 4]) -> f64) -> ([f64; 2], f64) {
    let (mut sum, mut at) = (0.0, [0.0; 2]);
    for (i, c) in p.px.iter().enumerate().filter(|(_, c)| c[3] > 0) {
        let a = cover(*c) * f64::from(c[3]) / 255.0;
        sum += a;
        at[0] += a * ((i % p.w) as f64 + 0.5);
        at[1] += a * ((i / p.w) as f64 + 0.5);
    }
    (at.map(|v| v / sum), sum)
}

fn drawn(_: [u8; 4]) -> f64 {
    1.0
}

/// How much blue covers a pixel, also where it is mixed with grey, red or green.
fn blue(c: [u8; 4]) -> f64 {
    f64::from(c[2].saturating_sub(c[0].max(c[1]))) / 255.0
}

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Before (2026-12-26, plan §1.6): 45 of these 80 circles were lopsided and
/// up to 55 pixels were on the wrong side.
#[test]
fn hard_circles_are_round_to_the_pixel() {
    for size in (3..=160).step_by(2).chain((4..=160).step_by(2)) {
        let r = size as f64 / 2.0 - 1.0;
        let c = size as f64 / 2.0;
        let of = |look: &str| {
            let at = format!("canvas size=[{size}, {size}]\ncircle center=[{c}, {c}] radius={r}");
            doc(&format!("{at} {look}")).frame(0, 1.0)
        };
        let full = of("color=#f00");
        assert_eq!((uneven(&full), wrong(&full, c, [r, -1.0])), ([0; 3], 0), "{size}");
        for width in [2.0, 3.0, 7.0] {
            let ring = of(&format!("stroke=#f00 width={width}"));
            let hole = if r > width { r - width } else { -1.0 };
            let hole = if hole > 0.0 { hole + 2e-9 } else { hole };
            assert_eq!((uneven(&ring), wrong(&ring, c, [r, hole])), ([0; 3], 0), "{size} {width}");
        }
        // A line of one pixel: the outermost pixels, without a gap.
        let thin = of("stroke=#f00");
        assert_eq!(uneven(&thin), [0; 3], "{size}");
        assert_eq!(thin.bounds(), full.bounds(), "{size}");
        let mut poured = thin.clone();
        poured.pour([0, 0], BLUE, 0);
        let inside = poured.px.iter().filter(|p| **p != BLUE).count();
        assert_eq!(inside, full.px.iter().filter(|p| p[3] > 0).count(), "{size} leaks");
    }
}

/// Smooth circles, at one time and at four times their size: the middle to a
/// hundredth of a pixel, the size to a thousandth, the edge round.
#[test]
fn soft_circles_lie_where_they_were_asked() {
    for (kind, scale) in [("paint", 1.0), ("vector", 1.0), ("vector", 4.0)] {
        for (c, r) in [([40.0, 40.0], 30.0), ([37.3, 44.8], 21.6), ([50.5, 33.25], 8.0)] {
            let p = doc(&format!(
                "canvas size=[90, 80] kind={kind}\ncircle center=[{}, {}] radius={r} color=#f00",
                c[0], c[1]
            ))
            .frame(0, scale);
            let s = f64::from(scale);
            let (at, area) = mass(&p, drawn);
            let off = far(at.map(|v| v / s), c);
            let radius = (area / std::f64::consts::PI).sqrt() / s;
            assert!(off < 0.02, "{kind} {scale} {c:?}: the middle is {off} off");
            assert!((radius - r).abs() < 0.02, "{kind} {scale} {c:?}: radius {radius}, not {r}");
            // From the middle outwards, in every direction, the edge lies on the circle.
            for a in 0..90 {
                let (sin, cos) = (f64::from(a) * 4.0).to_radians().sin_cos();
                let cover: f64 = (0..(r * s * 2.0) as i32 * 4)
                    .map(|i| {
                        let d = f64::from(i) / 4.0;
                        let at = [c[0] * s + cos * d, c[1] * s + sin * d];
                        f64::from(p.sample(at[0] as f32, at[1] as f32)[3]) / 255.0 / 4.0
                    })
                    .sum::<f64>();
                assert!((cover / s - r).abs() < 0.2 / s + 0.05, "{kind} {scale} {a}: {cover}");
            }
        }
    }
}

#[test]
fn a_curve_goes_through_every_point_and_does_not_swing_out() {
    let points = [[10.5, 60.5], [30.5, 20.5], [34.5, 22.5], [70.5, 50.5], [88.5, 12.5]];
    let list: Vec<String> = points.iter().map(|p| format!("{}, {}", p[0], p[1])).collect();
    let list = list.join(", ");
    let p = doc(&format!("canvas size=[100, 80]\ncurve points=[{list}] stroke=#f00")).frame(0, 1.0);
    for [x, y] in points {
        assert_eq!(p.get(x as i32, y as i32), Some(RED), "{x} {y}");
    }
    let b = p.bounds().unwrap();
    // It bulges at its ends like an arc, by 3 pixels, and nowhere more.
    assert!(b[0] >= 7 && b[0] + b[2] <= 92 && b[1] >= 11 && b[1] + b[3] <= 63, "{b:?}");
    // One pixel wide: no pixel is there only to make a corner.
    let on = |x: usize, y: usize| p.get(x as i32, y as i32) == Some(RED);
    for y in 0..79 {
        for x in 0..99 {
            let four = [on(x, y), on(x + 1, y), on(x, y + 1), on(x + 1, y + 1)];
            assert!(four.iter().filter(|v| **v).count() < 4, "{x} {y}");
        }
    }
    // Closed through four points of a circle it is that circle.
    let p = doc("canvas size=[80, 80] kind=vector\n\
                 curve points=[70, 40, 40, 70, 10, 40, 40, 10] closed=true color=#f00")
    .frame(0, 1.0);
    let (at, area) = mass(&p, drawn);
    assert!(far(at, [40.0, 40.0]) < 0.05, "{at:?}");
    assert!((area - std::f64::consts::PI * 900.0).abs() < 3.0, "{area}");
    // Three points of a half circle give the half circle, ends and all.
    let p = doc("canvas size=[80, 80] kind=vector\n\
                 curve points=[10, 40, 40, 10, 70, 40] stroke=#f00 width=2")
    .frame(0, 1.0);
    let off = p.px.iter().enumerate().filter(|(_, c)| c[3] > 250).map(|(i, _)| {
        (far([(i % 80) as f64 + 0.5, (i / 80) as f64 + 0.5], [40.0, 40.0]) - 30.0).abs()
    });
    assert!(off.fold(0.0, f64::max) < 0.75);
}

#[test]
fn arcs_run_clockwise_between_their_angles() {
    // A quarter from the right to below, as a slice.
    let quarter = doc("canvas size=[80, 80] kind=vector\n\
                       arc center=[40, 40] radius=30 start=0 end=90 pie=true color=#f00")
    .frame(0, 1.0);
    let (at, area) = mass(&quarter, drawn);
    let middle = 40.0 + 4.0 * 30.0 / (3.0 * std::f64::consts::PI);
    assert!(far(at, [middle; 2]) < 0.05, "{at:?}");
    assert!((area - std::f64::consts::PI * 225.0).abs() < 2.0, "{area}");
    // From above over the right to below: the end is the smaller number.
    let half =
        doc("canvas size=[80, 80]\narc center=[40, 40] radius=30 start=270 end=90 stroke=#f00")
            .frame(0, 1.0);
    let b = half.bounds().unwrap();
    assert!(b[0] >= 39 && b[0] + b[2] >= 69 && b[1] <= 10 && b[1] + b[3] >= 70, "{b:?}");
    // The arc of SVG draws the same circle: two halves, written short.
    let circle = "canvas size=[80, 80] kind=vector\ncircle center=[40, 40] radius=30 color=#f00";
    let path = "canvas size=[80, 80] kind=vector\n\
                path d=\"M10 40a30 30 0 0160 0A30 30 0 0110 40Z\" color=#f00";
    let (a, b) = (doc(circle).frame(0, 2.0), doc(path).frame(0, 2.0));
    let differ = a.px.iter().zip(&b.px).filter(|(a, b)| a[3].abs_diff(b[3]) > 24).count();
    assert_eq!(differ, 0);
    for line in [
        "arc center=[40, 40] radius=30 start=0 end=90 color=#f00",
        "curve points=[1, 1, 9, 9] color=#f00",
    ] {
        let e = DrawDoc::from_text(&format!("canvas size=[80, 80]\n{line}"), None).unwrap_err();
        assert_eq!(e.code, "open_line", "{line}");
        assert!(e.fix.contains("stroke"), "{line}");
    }
}

#[test]
fn stars_and_even_shapes_have_their_points_on_the_circle() {
    let far_out = |text: &str| {
        let p = doc(&format!("canvas size=[200, 200] kind=vector\n{text}")).frame(0, 1.0);
        let b = p.bounds().unwrap();
        (b, mass(&p, drawn))
    };
    let (b, (at, _)) = far_out("star center=[100, 100] radius=80 points=5 inner=32 color=#f00");
    assert!(b[1] == 20 && far(at, [100.0, 100.0]) < 0.1, "{b:?} {at:?}");
    let (b, (_, area)) = far_out("star center=[100, 100] radius=80 points=6 turn=0 color=#f00");
    assert!((b[0], b[2]) == (20, 160), "{b:?}");
    assert!((area / (19200.0 * 60f64.to_radians().sin()) - 1.0).abs() < 5e-4, "{area}");
}

/// Text stands on its line, as high as it says, at the side it was asked.
#[test]
fn text_stands_on_its_line() {
    for align in ["left", "center", "right"] {
        let p = doc(&format!(
            "canvas size=[200, 100] kind=vector\ntext at=[100, 70] text=\"HIH\" size=55 align={align} color=#f00"
        ))
        .frame(0, 1.0);
        let b = p.bounds().unwrap();
        assert_eq!(b[1] + b[3], 70, "{b:?}");
        assert!((39..=41).contains(&b[3]), "capital letters are 0.73 of 55: {b:?}");
        let ([x, _], area) = mass(&p, drawn);
        let half = (b[2] as f64) / 2.0;
        let middle = match align {
            "left" => 100.0 + half,
            "center" => 100.0,
            _ => 100.0 - half,
        };
        assert!((x - middle).abs() < 5.0 && area > 500.0, "{align}: {x} {b:?}");
    }
    // The hole of an O stays open, also in hard pixels.
    let p = doc("canvas size=[60, 60]\ntext at=[30, 50] text=O size=60 align=center color=#f00");
    let p = p.frame(0, 1.0);
    let b = p.bounds().unwrap();
    assert_eq!(p.get((b[0] + b[2] / 2) as i32, (b[1] + b[3] / 2) as i32), Some([0; 4]), "{b:?}");
}

/// Turned and scaled by any amount about a point that stays.
#[test]
fn drawings_turn_about_the_point_they_are_given() {
    for kind in ["paint", "vector"] {
        let text = format!(
            "canvas size=[200, 200] kind={kind}\ncircle center=[140, 100] radius=6 color=#f00\n"
        );
        for turn in [17.0f64, 90.0, 143.0, -60.0] {
            let p = doc(&format!("{text}rotate by={turn} around=[100, 100]")).frame(0, 1.0);
            let (s, c) = turn.to_radians().sin_cos();
            let (at, _) = mass(&p, drawn);
            assert!(far(at, [100.0 + 40.0 * c, 100.0 + 40.0 * s]) < 0.05, "{kind} {turn}: {at:?}");
        }
        let p = doc(&format!("{text}scale by=[0.5, 0.5] around=[100, 100]")).frame(0, 1.0);
        let (at, area) = mass(&p, drawn);
        assert!(far(at, [120.0, 100.0]) < 0.05, "{kind}: {at:?}");
        assert!((area - std::f64::consts::PI * 9.0).abs() < 0.6, "{kind}: {area}");
    }
}

/// A shoulder, an elbow and a hand: a red upper arm, a green forearm and,
/// a little apart so its pixels can be measured, a blue hand at its tip.
fn arm(kind: &str) -> String {
    format!(
        "canvas size=[300, 300] kind={kind}\nrect at=[130, 130] size=[40, 90] color=#888\n\
         layer_add name=forearm\nline points=[150, 195, 150, 220] color=#0f0 width=10\n\
         circle center=[150, 245] radius=5 color=#00f\n\
         layer_add name=upper\nline points=[150, 150, 150, 195] color=#f00 width=12\n\
         frame_add count=23 copy=0\n\
         part layer=upper joint=[150, 150]\n\
         part layer=forearm joint=[150, 195] tip=[150, 245] on=upper\n"
    )
}

/// Before, an arm could only be moved, never turned (plan §1.6).
#[test]
fn a_turned_arm_keeps_its_joint_and_its_length() {
    for kind in ["pixel", "paint", "vector"] {
        let d = doc(&format!(
            "{}poses layer=upper turns=[0, 80, -140, 360]\nposes layer=forearm turns=[0, -120, 30, 0]",
            arm(kind)
        ));
        let mut moved = 0.0f64;
        for f in 0..24 {
            let parts = d.placed(f);
            let [forearm, upper] = &parts[..] else { panic!("{parts:?}") };
            assert_eq!(upper.joint, [150.0, 150.0], "the shoulder stays, frame {f}");
            // The elbow is where the upper arm ends, 45 from the shoulder.
            let elbow = forearm.joint.map(f64::from);
            let (s, c) = f64::from(upper.turn).to_radians().sin_cos();
            assert!(far(elbow, [150.0 - 45.0 * s, 150.0 + 45.0 * c]) < 1e-3, "frame {f}");
            let hand = forearm.tip.unwrap().map(f64::from);
            assert!((far(elbow, hand) - 50.0).abs() < 1e-3, "frame {f}");
            moved = moved.max(far(hand, [150.0, 245.0]));
            // And so it is in the picture: the blue hand, by its pixels.
            let p = d.frame(f, 1.0);
            let (at, area) = mass(&p, blue);
            let off = far(at, hand);
            // Hard pixels lie on the grid: half a pixel off in each direction.
            let most = if kind == "pixel" { 0.71 } else { 0.03 };
            assert!(off < most, "{kind} frame {f}: the hand is {off} off");
            assert!((area - 78.5).abs() < 5.0, "{kind} frame {f}: {area}");
            // The shoulder is covered by the arm in every frame.
            let c = p.get(150, 150).unwrap();
            assert!(c[0] > 200 && c[1] < 60, "{kind} frame {f}: {c:?}");
        }
        assert!(moved > 100.0, "it really moves: {moved}");
    }
}

#[test]
fn a_hand_reaches_the_point_it_is_given() {
    for kind in ["paint", "vector"] {
        let mut d = doc(&arm(kind));
        for (f, (to, side)) in [
            ([200.0, 175.0], "up"),
            ([200.0, 175.0], "down"),
            ([110.0, 205.0], "left"),
            ([110.0, 205.0], "right"),
            ([150.0, 95.0], "right"),
        ]
        .into_iter()
        .enumerate()
        {
            d.run(&format!("reach layer=forearm to=[{}, {}] bend={side} frame={f}", to[0], to[1]))
                .unwrap();
            let (at, _) = mass(&d.frame(f, 1.0), blue);
            assert!(far(at, to) < 0.03, "{kind} frame {f}: {at:?} is not {to:?}");
            let elbow = d.placed(f)[0].joint.map(f64::from);
            // The side of the line from shoulder to hand the elbow lies on.
            let on = |t: f64| [150.0 + (to[0] - 150.0) * t, 150.0 + (to[1] - 150.0) * t];
            let near = (0..=100)
                .map(|i| on(f64::from(i) / 100.0))
                .min_by(|a, b| far(*a, elbow).total_cmp(&far(*b, elbow)));
            let [x, y] = near.unwrap();
            assert!(
                match side {
                    "up" => elbow[1] < y,
                    "down" => elbow[1] > y,
                    "left" => elbow[0] < x,
                    _ => elbow[0] > x,
                },
                "{side}: {elbow:?} beside {x} {y}"
            );
        }
        let e = d.run("reach layer=forearm to=[239, 239]").unwrap_err();
        assert_eq!(e.code, "out_of_reach");
        assert!(e.message.contains("5.0 to 95.0"), "{e}");
        assert_eq!(d.run("reach layer=upper to=[100, 100]").unwrap_err().code, "cannot_reach");
    }
}

/// Between two poses the way is smooth, never past either, and a walk that
/// goes round has no jump where it starts again.
#[test]
fn frames_between_two_poses_run_smoothly() {
    let mut d = doc(&arm("vector"));
    d.run("part layer=upper joint=[150, 150] cycle=true").unwrap();
    d.run("poses layer=upper turns=[-30, 0, 30, 0]").unwrap();
    let turns: Vec<f32> = (0..24).map(|f| d.placed(f)[1].turn).collect();
    for (f, want) in [(0, -30.0), (6, 0.0), (12, 30.0), (18, 0.0)] {
        assert!((turns[f] - want).abs() < 1e-3, "{f}: {turns:?}");
    }
    assert!(turns.iter().all(|t| (-30.001..=30.001).contains(t)), "{turns:?}");
    // The largest step between two frames is near the mean, also round the end.
    let steps: Vec<f32> = (0..24).map(|f| (turns[(f + 1) % 24] - turns[f]).abs()).collect();
    assert!(steps.iter().all(|s| *s < 5.0 * 1.6), "{steps:?}");
    // The other leg, half a walk later, is the same half a cycle on.
    d.run("part layer=forearm joint=[150, 195] cycle=true").unwrap();
    d.run("poses layer=forearm turns=[-30, 0, 30, 0] from=12").unwrap();
    for (f, b) in turns.iter().enumerate() {
        let a = d.placed((f + 12) % 24)[0].turn;
        assert!((a - b).abs() < 1e-3, "{f}: {a} {b}");
    }
    // One pose changed later keeps what it does not name.
    d.run("pose layer=upper by=[0, -3] frame=6").unwrap();
    let p = &d.placed(6)[1];
    assert!((p.joint, p.turn.abs() < 1e-3) == ([150.0, 147.0], true), "{p:?}");
    let e = d.run("poses layer=upper turns=[0, 1, 2, 3, 4, 5, 6, 7, 8] step=3").unwrap_err();
    assert_eq!(e.code, "too_many");
}

#[test]
fn a_part_has_one_drawing_and_keeps_its_place_in_the_body() {
    let mut d = doc(&arm("vector"));
    d.run("pose layer=upper turn=90 frame=5").unwrap();
    // Drawn on in one frame, it changes in all; a layer without a joint does not.
    d.run("circle center=[150, 150] radius=3 color=#fff layer=upper frame=5").unwrap();
    for f in [0, 5, 23] {
        assert_eq!(d.frame(f, 1.0).get(150, 150), Some([255; 4]), "frame {f}");
    }
    // Names follow, and what hung on a removed part hangs on its parent.
    d.run("layer_add name=body").unwrap();
    d.run("rect at=[130, 130] size=[40, 90] color=#888").unwrap();
    d.run("part layer=body joint=[150, 220]").unwrap();
    d.run("part layer=upper joint=[150, 150] on=body").unwrap();
    d.run("layer_set layer=upper name=arm").unwrap();
    let on =
        |d: &DrawDoc, n: &str| d.placed(0).into_iter().find(|p| p.name == n).and_then(|p| p.on);
    assert_eq!(on(&d, "forearm").as_deref(), Some("arm"));
    d.run("layer_remove layer=arm").unwrap();
    assert_eq!(on(&d, "forearm").as_deref(), Some("body"));
    for (line, code) in [
        ("part layer=body joint=[1, 1] on=forearm", "hangs_on_itself"),
        ("part layer=body joint=[1, 1] on=body", "hangs_on_itself"),
        ("pose layer=main turn=5", "no_joint"),
        ("poses layer=body turns=[1, 2] by=[1, 1]", "wrong_count"),
        ("pose layer=body size=0", "out_of_range"),
        ("scale by=[0, 1]", "out_of_range"),
    ] {
        assert_eq!(d.run(line).unwrap_err().code, code, "{line}");
    }
    let two = "canvas size=[9, 9]\ndots points=[1, 1] color=#f00\nframe_add\n\
               dots points=[2, 2] color=#f00\npart layer=main joint=[1, 1]";
    assert_eq!(DrawDoc::from_text(two, None).unwrap_err().code, "many_drawings");
    // Hidden until another pose: one hand for another.
    let mut d = doc("canvas size=[9, 9]\ndots points=[1, 1] color=#f00\nframe_add count=5\n\
                     part layer=main joint=[1.5, 1.5]\npose layer=main frame=0\n\
                     pose layer=main show=false frame=2\npose layer=main show=true frame=4");
    let seen: Vec<bool> = (0..6).map(|f| !d.frame(f, 1.0).is_empty()).collect();
    assert_eq!(seen, [true, true, false, false, true, true]);
    d.run("frame_remove frame=1").unwrap();
    let seen: Vec<bool> = (0..5).map(|f| !d.frame(f, 1.0).is_empty()).collect();
    assert_eq!(seen, [true, false, false, true, true]);
}

/// A part that is only told where it ends up does not get there.
#[test]
fn a_single_pose_at_the_end_is_reported() {
    let mut d = doc("canvas size=[60, 20] kind=vector\nlayer_add name=ball\n\
                     circle center=[10, 10] radius=5 color=#c33\npart layer=ball joint=[10, 10]\n\
                     frame_add count=9 copy=0\npose layer=ball by=[40, 0] frame=9");
    let stands = |d: &DrawDoc| d.frame(0, 1.0).get(10, 10).is_some_and(|c| c[3] == 255);
    // A pose that says nothing holds the part where it is.
    for step in ["pose layer=ball frame=9", "pose layer=ball frame=0"] {
        d.run(step).unwrap();
        let (_, problems) = sheet::facts(&d);
        assert!(problems.iter().any(|p| p.starts_with("one_pose: `ball`")), "{problems:?}");
        assert!(!stands(&d));
    }
    d.run("pose layer=ball turn=0 by=[0, 0] frame=0").unwrap();
    assert_eq!(sheet::facts(&d).1, Vec::<String>::new());
    assert!(stands(&d));
}

/// The answer says so when a joint lies beside the arm or the body.
#[test]
fn a_joint_beside_its_drawing_is_reported() {
    let fine = doc(&arm("pixel"));
    assert_eq!(sheet::facts(&fine).1, Vec::<String>::new());
    let mut d = fine.clone();
    d.run("part layer=forearm joint=[90, 195] on=upper").unwrap();
    let (facts, problems) = sheet::facts(&d);
    assert!(
        problems.iter().any(|p| p.starts_with("loose_joint: the joint of `forearm`")
            && p.contains("55 pixels beside its own drawing")),
        "{problems:?}"
    );
    assert_eq!(facts["parts"]["standing"][0]["on"], "upper");
    // Beside its drawing is right where nothing comes off: a head turns about
    // the neck, a lash about the middle of the eye.
    let face = doc("canvas size=[400, 400] kind=vector\nlayer_add name=body\n\
                    rect at=[100, 300] size=[200, 100] color=#246\nlayer_add name=head\n\
                    circle center=[200, 150] radius=90 color=#fc9\nlayer_add name=lash\n\
                    arc center=[240, 140] radius=30 start=200 end=340 stroke=#000 width=4\n\
                    part layer=body joint=[200, 400]\npart layer=head joint=[200, 270] on=body\n\
                    part layer=lash joint=[240, 140] on=head");
    assert_eq!(sheet::facts(&face).1, Vec::<String>::new());
    let svg = {
        let mut d = doc(&arm("vector"));
        d.run("pose layer=upper turn=90 frame=0").unwrap();
        sheet::svg(&d, 0).unwrap()
    };
    // The hand's right edge (155, 245), turned a quarter about the shoulder (150, 150).
    assert!(svg.contains("M55.00 155.00") || svg.contains("M55 155"), "{svg}");
}

/// Paintings: soft edges, a rubber, and a picture to draw after that never
/// comes into the result.
#[test]
fn paint_has_soft_edges_and_a_rubber() {
    let d = doc("canvas size=[60, 40] kind=paint\nrect at=[10.5, 10] size=[30, 20] color=#f00\n\
                 circle center=[25, 20] radius=6 color=none");
    let p = d.frame(0, 1.0);
    assert_eq!(p.get(10, 15).map(|c| (120..=136).contains(&c[3])), Some(true), "half a pixel");
    assert_eq!(p.get(25, 20), Some([0; 4]), "rubbed out");
    let (_, area) = mass(&p, drawn);
    assert!((area - (600.0 - std::f64::consts::PI * 36.0)).abs() < 1.5, "{area}");

    let loader = |w: &Wanted| {
        assert_eq!(w, &Wanted::Image { file: "pose.png".into() });
        let mut p = Pic::new(120, 80);
        p.px.fill(BLUE);
        Ok(vec![p])
    };
    let text = "canvas size=[60, 40] kind=paint\nframe_add\non frame=0\n\
                circle center=[25, 20] radius=6 color=#f00";
    let plain = doc(text);
    let with = format!("{text}\nreference file=pose.png opacity=0.5 frame=0");
    let mut d = DrawDoc::from_text(&with, Some(Arc::new(loader))).unwrap();
    assert_eq!(sheet::sheet(&d, 1.0), sheet::sheet(&plain, 1.0), "never in the result");
    let seen = d.over_reference(0, 2.0, 1.0).unwrap();
    assert_eq!(((seen.w, seen.h), seen.get(2, 2)), ((120, 80), Some([0, 0, 255, 128])));
    assert_eq!(seen.get(50, 40), Some(RED));
    assert!(d.over_reference(1, 1.0, 1.0).is_none(), "for the first frame only");
    d.run("frame_remove frame=1").unwrap();
    assert!(d.reference(0).is_some());
}

/// Going back in a long list of a big picture runs it again once, not once a step.
#[test]
fn going_back_far_is_quick() {
    let mut d = doc("canvas size=[1600, 900] kind=paint");
    for i in 0..90 {
        d.run(&format!("circle center=[{}, 400] radius=9 color=#f00", 20 + i * 15)).unwrap();
    }
    let start = std::time::Instant::now();
    d.keep(11);
    assert_eq!(d.steps(), 11);
    let (at, _) = mass(&d.frame(0, 1.0), drawn);
    assert!(far(at, [20.0 + 4.5 * 15.0, 400.0]) < 0.05, "{at:?}");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
