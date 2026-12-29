//! Media tools plan M35, M36: the tip of a pen, what it writes, flat things,
//! many points and the camera, each against a film whose truth is known.

use std::path::Path;

use bhippi_draw::Pic;
use bhippi_media::{Answer, Place, Problem, call, files};
use serde_json::{Value, json};

use crate::stage::{Eye, Flat, P, V, far, film, folder, plus, shape, size_of, worn};

fn run(dir: &Path, tool: &str, args: Value) -> Result<Answer, Problem> {
    call(tool, &args, &Place::new(dir)).unwrap()
}

fn saved(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

fn place(v: &Value) -> P {
    [number(&v[0]), number(&v[1])]
}

fn list(p: &[P]) -> String {
    p.iter().map(|p| format!("{:.2},{:.2}", p[0], p[1])).collect::<Vec<_>>().join(" ")
}

// ---- a pen on paper ----

const DESK: [usize; 2] = [640, 360];
const WRITTEN: usize = 44;
/// The sheet, in centimetres.
const SHEET: [f64; 2] = [20.0, 11.0];

/// Where on the sheet the pen is, and how high above it.
fn pen(t: f64) -> (P, f64) {
    let first = |s: f64| [5.0 + 6.5 * s, 4.6 - 1.5 * (s * 9.4).sin()];
    let second = |s: f64| [5.2 + 7.0 * s, 8.4 + 0.5 * (s * 3.1).sin()];
    match t {
        t if t < 20.0 => (first((t / 20.0).max(0.0)), 0.0),
        t if t < 27.0 => {
            let k = (t - 20.0) / 7.0;
            let k2 = k * k * (3.0 - 2.0 * k);
            let (a, b) = (first(1.0), second(0.0));
            (
                [a[0] + k2 * (b[0] - a[0]), a[1] + k2 * (b[1] - a[1])],
                (k * std::f64::consts::PI).sin(),
            )
        }
        t => (second(((t - 27.0) / 16.0).min(1.0)), 0.0),
    }
}

fn desk(t: f64) -> Eye {
    Eye {
        at: [0.5 * (t * 0.11).sin(), -17.0, -9.5 + 0.02 * t],
        to: [0.3 * (t * 0.07).cos(), 0.0, 5.2],
        lens: 540.0,
    }
}

/// A place of the sheet in the room: its top edge is the far one.
fn on_sheet(p: P) -> V {
    [p[0] - SHEET[0] / 2.0, 0.0, SHEET[1] - p[1]]
}

fn tip(t: f64) -> P {
    let (at, up) = pen(t);
    let p = desk(t).see(on_sheet(at), DESK);
    [p[0], p[1] - 9.0 * up]
}

fn leans(t: f64) -> f64 {
    -0.92 + 0.05 * (t * 0.21).sin()
}

/// A place on the pen: so far along it from its tip, so far across it.
fn on_pen(t: f64, along: f64, across: f64) -> P {
    let ((s, c), p) = (leans(t).sin_cos(), tip(t));
    [p[0] + along * c - across * s, p[1] + along * s + across * c]
}

/// When each place of the sheet got its ink, in 1/20 cm.
fn ink() -> Vec<f64> {
    let (w, h) = ((SHEET[0] * 20.0) as i64, (SHEET[1] * 20.0) as i64);
    let mut out = vec![f64::MAX; (w * h) as usize];
    for k in 0..=(WRITTEN * 40) {
        let t = k as f64 / 40.0;
        let ([x, y], up) = pen(t);
        if up > 0.02 {
            continue;
        }
        for (dy, dx) in (-2..=2i64)
            .flat_map(|a| (-2..=2i64).map(move |b| (a, b)))
            .filter(|(a, b)| a * a + b * b < 6)
        {
            let i = ((y * 20.0) as i64 + dy) * w + (x * 20.0) as i64 + dx;
            out[i as usize] = out[i as usize].min(t);
        }
    }
    out
}

/// `box_at`: where the upper edge of a thing in front of the sheet lies.
fn write_film(dir: &Path, name: &str, box_at: Option<f64>) {
    let wet: &'static [f64] = Vec::leak(ink());
    let stage = |t: f64| {
        let marks = worn([0.0; 3], 31, 2.3);
        let paper = move |x: f64, y: f64, t: f64| -> V {
            let inked = wet
                .get((y * 20.0) as usize * (SHEET[0] * 20.0) as usize + (x * 20.0) as usize)
                .is_some_and(|at| *at < t);
            let line = (y - y.round()).abs() < 0.035;
            let m = marks(x, y, t);
            let base = if inked {
                [28.0, 34.0, 70.0]
            } else if line {
                [165.0, 178.0, 214.0]
            } else {
                [226.0, 224.0, 214.0]
            };
            std::array::from_fn(|k| base[k] + if inked { 0.0 } else { 0.16 * m[k] })
        };
        let sheet = Flat {
            corner: on_sheet([0.0, 0.0]),
            sides: [[SHEET[0], 0.0, 0.0], [0.0, 0.0, -SHEET[1]]],
            paint: Box::new(paper),
        };
        let table = Flat {
            corner: [-30.0, 0.02, -8.0],
            sides: [[60.0, 0.0, 0.0], [0.0, 0.0, 40.0]],
            paint: worn([120.0, 92.0, 66.0], 5, 3.0),
        };
        (desk(t), vec![sheet, table])
    };
    let over = |p: &mut Pic, t: f64| {
        let q = |a: f64, b: f64| on_pen(t, a, b);
        shape(p, &[q(17.0, -4.5), q(260.0, -4.5), q(260.0, 4.5), q(17.0, 4.5)], [34, 70, 168, 255]);
        shape(
            p,
            &[q(17.0, -4.5), q(260.0, -4.5), q(260.0, -2.0), q(17.0, -2.0)],
            [92, 130, 214, 255],
        );
        shape(p, &[q(0.0, -0.4), q(17.0, -4.5), q(17.0, 4.5), q(0.0, 0.4)], [58, 58, 66, 255]);
        for a in [62.0, 96.0, 150.0] {
            shape(
                p,
                &[q(a, -4.5), q(a + 5.0, -4.5), q(a + 5.0, 4.5), q(a, 4.5)],
                [226, 226, 232, 255],
            );
        }
        // The hand holds it from the side.
        let round = |mid: P, r: f64| {
            (0..40)
                .map(|k| (f64::from(k) * std::f64::consts::TAU / 40.0).sin_cos())
                .map(|(s, c)| [mid[0] + r * c, mid[1] + r * s])
                .collect::<Vec<P>>()
        };
        shape(p, &round(q(125.0, 34.0), 36.0), [214, 164, 134, 255]);
        if let Some(y) = box_at {
            shape(
                p,
                &[[120.0, y], [420.0, y], [420.0, 330.0], [120.0, 330.0]],
                [96, 104, 100, 255],
            );
        }
    };
    film(dir, name, WRITTEN, DESK, &stage, &over);
}

fn sheet_corners(t: f64) -> Vec<P> {
    [[0.0, 0.0], [SHEET[0], 0.0], SHEET, [0.0, SHEET[1]]]
        .map(|p| desk(t).see(on_sheet(p), DESK))
        .to_vec()
}

#[test]
fn a_tip_is_followed_and_what_it_writes_is_read() {
    let dir = folder("t_pen");
    write_film(dir.path(), "pen", None);
    let by: Vec<P> =
        [(1.0, -1.0), (17.0, -4.5), (88.0, -4.5), (88.0, 4.5), (17.0, 4.5), (1.0, 1.0)]
            .map(|(a, b)| on_pen(0.0, a, b))
            .to_vec();
    let things = format!(
        "point tip 1: {} by {}\nflat paper 1: {} real=20x11cm\ndraw tip on paper",
        list(&[tip(0.0)]),
        list(&by),
        list(&sheet_corners(0.0))
    );
    let out = run(
        dir.path(),
        "motion_track",
        json!({ "video": "pen", "things": things, "save": "pen.json", "out": "marks" }),
    )
    .unwrap();
    let all = saved(dir.path(), "pen.json");
    let rows = all["things"]["tip"].as_array().unwrap();
    assert_eq!(rows.len(), WRITTEN);
    let off: Vec<f64> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| far([number(&r["x"]), number(&r["y"])], tip(i as f64)))
        .collect();
    let (mean, worst) = size_of(&off);
    // Of a pen nine pixels wide.
    assert!(mean < 0.5 && worst < 1.6, "the tip is off by {mean:.2} px, at worst {worst:.2}");
    let turned: Vec<f64> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (number(&r["angle"]) + leans(i as f64).to_degrees()).abs())
        .collect();
    assert!(size_of(&turned).1 < 1.2, "the pen's angle: {turned:.1?}");
    let paper: Vec<f64> = all["things"]["paper"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(i, r)| {
            r["corners"]
                .as_array()
                .unwrap()
                .iter()
                .zip(sheet_corners(i as f64))
                .map(|(a, b)| far(place(a), b))
                .collect::<Vec<_>>()
        })
        .collect();
    let (mean, worst) = size_of(&paper);
    assert!(
        mean < 0.35 && worst < 1.5,
        "the sheet's corners are off by {mean:.2} px, at worst {worst:.2}"
    );
    // When it touches the paper.
    let right = rows
        .iter()
        .enumerate()
        .filter(|(i, r)| r["touches"].as_bool() == Some(pen(*i as f64).1 < 0.02))
        .count();
    assert!(right + 5 >= WRITTEN, "touching is right in {right} of {WRITTEN} frames");
    let drawn = &out.facts["drawn_by_tip"];
    assert_eq!(drawn["strokes"].as_array().map(Vec::len), Some(2), "{drawn}");
    // Its lengths, in the sheet's own centimetres.
    let true_long: f64 = (0..WRITTEN * 40 - 40)
        .map(|k| k as f64 / 40.0)
        .filter(|t| pen(*t).1 < 0.02 && pen(t + 0.025).1 < 0.02)
        .map(|t| far(pen(t).0, pen(t + 0.025).0))
        .sum();
    let long: f64 = drawn["strokes"].as_array().unwrap().iter().map(|s| number(&s["length"])).sum();
    assert!((long / true_long - 1.0).abs() < 0.08, "{long:.1} cm drawn, truly {true_long:.1}");
    // The film with the marks: as many frames, and a mark on the tip.
    let frames = std::fs::read_dir(dir.path().join("marks")).unwrap().count();
    assert_eq!(frames, WRITTEN);
}

/// The pen in a film in which something hides its tip: for each frame how far
/// off the tip was said to be, and whether the tool was sure of it.
fn hidden_tip(box_at: f64) -> Vec<(f64, bool)> {
    let dir = folder(&format!("t_hidden{box_at}"));
    write_film(dir.path(), "covered", Some(box_at));
    // What shows of the pen is outlined, and on beyond the picture's edge.
    let low = (tip(0.0)[1] - box_at) / -leans(0.0).sin() + 4.0;
    let by: Vec<P> = [(low, -4.5), (300.0, -4.5), (300.0, 4.5), (low, 4.5)]
        .map(|(a, b)| on_pen(0.0, a, b))
        .to_vec();
    let things = format!("point tip 1: {} by {}", list(&[tip(0.0)]), list(&by));
    run(
        dir.path(),
        "motion_track",
        json!({ "video": "covered", "things": things, "save": "covered.csv" }),
    )
    .unwrap();
    let text = std::fs::read_to_string(dir.path().join("covered.csv")).unwrap();
    let rows = text.lines().skip(1).enumerate().map(|(i, l)| {
        let v: Vec<&str> = l.split(',').collect();
        (far([v[3].parse().unwrap(), v[4].parse().unwrap()], tip(i as f64)), v[7] == "1")
    });
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows.len(), WRITTEN);
    rows
}

#[test]
fn a_hidden_tip_is_worked_out() {
    let off = hidden_tip(130.0);
    // As long as two of the pen's three bands show, they say where its tip is.
    let (first, later) = off.split_at(23);
    let (mean, worst) = size_of(&first.iter().map(|v| v.0).collect::<Vec<_>>());
    assert!(
        mean < 1.0 && worst < 2.5 && first.iter().all(|v| v.1),
        "the hidden tip is off by {mean:.2} px, at worst {worst:.2}: {off:.1?}"
    );
    // Further down on the sheet one band is left, and it could be any of them.
    assert!(later.iter().all(|v| v.0 < 4.0 || !v.1), "{off:.1?}");
}

#[test]
fn a_tip_that_cannot_be_known_is_no_sure_place() {
    // In the later frames only the pen's plain middle shows: it looks the same
    // all along, and nothing says how far down it reaches.
    let off = hidden_tip(96.0);
    let sure: Vec<f64> = off.iter().filter(|v| v.1).map(|v| v.0).collect();
    let (mean, worst) = size_of(&sure);
    assert!(
        sure.len() > 20 && mean < 1.5 && worst < 5.0,
        "{} sure places are off by {mean:.2} px, at worst {worst:.2}: {off:.1?}",
        sure.len()
    );
    assert!(off.iter().filter(|v| v.0 > 6.0).all(|v| !v.1), "{off:.1?}");
}

// ---- a room with things standing and moving in it ----

const ROOM: [usize; 2] = [640, 360];
const WALKED: usize = 40;

fn walker(t: f64) -> Eye {
    let u = t / (WALKED - 1) as f64;
    let hand = [0.012 * (t * 0.9).sin(), 0.010 * (t * 1.3).cos(), 0.008 * (t * 0.7).sin()];
    Eye {
        at: plus([-1.0 + 1.5 * u, -1.5, -0.6 + 1.0 * u], hand, 1.0),
        to: plus([0.1, -0.8, 5.5], hand, -1.5),
        lens: 520.0,
    }
}

fn card(t: f64) -> Flat<'static> {
    let u = t / (WALKED - 1) as f64;
    Flat {
        corner: [-2.1 + 2.2 * u, -1.9, 5.2],
        sides: [[1.0, 0.0, 0.0], [0.0, 1.8, 0.0]],
        paint: worn([170.0, 70.0, 180.0], 91, 0.45),
    }
}

fn room(t: f64) -> Vec<Flat<'static>> {
    vec![
        Flat {
            corner: [-8.0, 0.0, -2.0],
            sides: [[16.0, 0.0, 0.0], [0.0, 0.0, 14.0]],
            paint: worn([120.0, 124.0, 118.0], 11, 0.9),
        },
        Flat {
            corner: [-8.0, -6.0, 9.0],
            sides: [[16.0, 0.0, 0.0], [0.0, 6.0, 0.0]],
            paint: worn([150.0, 142.0, 132.0], 21, 1.0),
        },
        // A box: its front and its right side.
        Flat {
            corner: [-1.6, -1.2, 3.7],
            sides: [[1.1, 0.0, 0.0], [0.0, 1.2, 0.0]],
            paint: worn([190.0, 110.0, 70.0], 41, 0.4),
        },
        Flat {
            corner: [-0.5, -1.2, 3.7],
            sides: [[0.0, 0.0, 1.0], [0.0, 1.2, 0.0]],
            paint: worn([150.0, 86.0, 54.0], 51, 0.4),
        },
        Flat {
            corner: [1.1, -1.5, 5.8],
            sides: [[1.0, 0.0, 0.3], [0.0, 1.5, 0.0]],
            paint: worn([90.0, 160.0, 90.0], 61, 0.4),
        },
        card(t),
    ]
}

fn room_film(dir: &Path) {
    film(dir, "room", WALKED, ROOM, &|t| (walker(t), room(t)), &|_, _| ());
}

/// The nearest flat thing at a place of the picture, and where on it.
fn under(t: f64, p: P) -> Option<(usize, V)> {
    let (eye, flats) = (walker(t), room(t));
    let mut best: Option<(f64, usize, V)> = None;
    for (k, f) in flats.iter().enumerate() {
        // Four corners make a change of view; its inverse finds the place.
        let c = f.corners().map(|c| eye.see(c, ROOM));
        let _ = c;
        let (mut a, mut b) = (0.5, 0.5);
        for _ in 0..30 {
            let at =
                |a: f64, b: f64| eye.see(plus(plus(f.corner, f.sides[0], a), f.sides[1], b), ROOM);
            let (q, qa, qb) = (at(a, b), at(a + 1e-5, b), at(a, b + 1e-5));
            let m = [
                [(qa[0] - q[0]) * 1e5, (qb[0] - q[0]) * 1e5],
                [(qa[1] - q[1]) * 1e5, (qb[1] - q[1]) * 1e5],
            ];
            let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
            let e = [p[0] - q[0], p[1] - q[1]];
            a += ((m[1][1] * e[0] - m[0][1] * e[1]) / det).clamp(-0.4, 0.4);
            b += ((m[0][0] * e[1] - m[1][0] * e[0]) / det).clamp(-0.4, 0.4);
        }
        let x = plus(plus(f.corner, f.sides[0], a), f.sides[1], b);
        let depth = far([x[0], x[2]], [eye.at[0], eye.at[2]]);
        if (0.0..=1.0).contains(&a)
            && (0.0..=1.0).contains(&b)
            && far(eye.see(x, ROOM), p) < 0.01
            && x[2] > eye.at[2] + 0.05
            && best.is_none_or(|n| depth < n.0)
        {
            best = Some((depth, k, [a, b, 0.0]));
        }
    }
    best.map(|b| (b.1, b.2))
}

fn seen_later(k: usize, [a, b, _]: V, t: f64) -> P {
    let f = &room(t)[k];
    walker(t).see(plus(plus(f.corner, f.sides[0], a), f.sides[1], b), ROOM)
}

#[test]
fn many_points_stay_where_they_are() {
    let dir = folder("t_many");
    room_film(dir.path());
    let out = run(
        dir.path(),
        "motion_track",
        json!({ "video": "room", "things": "many dots count=200", "save": "room.json" }),
    )
    .unwrap();
    assert!(
        number(&out.facts["many"]["dots"]["in_a_frame"]["usual"]) > 110.0,
        "{}",
        out.facts["many"]
    );
    let all = saved(dir.path(), "room.json");
    let (mut off, mut long) = (Vec::new(), 0);
    for d in all["dots"]["points"].as_array().unwrap() {
        let from = number(&d["from"]) as usize - 1;
        let at = d["at"].as_array().unwrap();
        // Points of an edge belong to one of two things: only clear ones here.
        let Some((k, on)) = under(from as f64, place(&at[0])) else { continue };
        let p = place(&at[0]);
        if (0..8).any(|n| {
            under(
                from as f64,
                [
                    p[0] + 9.0 * (f64::from(n) * 0.785).cos(),
                    p[1] + 9.0 * (f64::from(n) * 0.785).sin(),
                ],
            )
            .is_none_or(|u| u.0 != k)
        }) {
            continue;
        }
        long += usize::from(at.len() > 20);
        off.extend(
            at.iter()
                .enumerate()
                .skip(1)
                .filter(|(_, p)| p.is_array())
                .map(|(n, p)| far(place(p), seen_later(k, on, (from + n) as f64))),
        );
    }
    off.sort_by(f64::total_cmp);
    let part = |t: f64| off[((off.len() - 1) as f64 * t) as usize];
    assert!(off.len() > 1500 && long > 40, "{} places, {long} long ways", off.len());
    assert!(
        part(0.5) < 0.16 && part(0.95) < 0.6,
        "half under {:.3} px, 95 % under {:.3} px",
        part(0.5),
        part(0.95)
    );
}

#[test]
fn a_picture_stays_on_a_moving_thing_and_behind_another() {
    let dir = folder("t_lay");
    room_film(dir.path());
    // The sign: plain red. The mask: the box in front, as it truly is.
    std::fs::write(
        dir.path().join("sign.png"),
        files::png(&Pic { w: 60, h: 40, px: vec![[230, 20, 30, 255]; 2400] }).unwrap(),
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("front")).unwrap();
    let box_seen = |t: f64, p: P| matches!(under(t, p), Some((2 | 3, _)));
    for i in 0..WALKED {
        let mut m = Pic { w: ROOM[0], h: ROOM[1], px: vec![[0, 0, 0, 255]; ROOM[0] * ROOM[1]] };
        for f in &room(i as f64)[2..4] {
            shape(&mut m, &f.corners().map(|c| walker(i as f64).see(c, ROOM)), [255; 4]);
        }
        std::fs::write(dir.path().join(format!("front/{:04}.png", i + 1)), files::png(&m).unwrap())
            .unwrap();
    }
    let at = |t: f64, a: f64, b: f64| seen_later(5, [a, b, 0.0], t);
    let whole = [at(0.0, 0.0, 0.0), at(0.0, 1.0, 0.0), at(0.0, 1.0, 1.0), at(0.0, 0.0, 1.0)];
    let sign = [at(0.0, 0.2, 0.2), at(0.0, 0.8, 0.2), at(0.0, 0.8, 0.8), at(0.0, 0.2, 0.8)];
    // Only its upper part can be seen in the first frame.
    let top = [at(0.0, 0.02, 0.02), at(0.0, 0.98, 0.02), at(0.0, 0.98, 0.3), at(0.0, 0.02, 0.3)];
    let things = format!(
        "flat card 1: {} by {}\nput sign.png on card: {} behind=front",
        list(&whole),
        list(&top),
        list(&sign)
    );
    let out = run(
        dir.path(),
        "motion_track",
        json!({ "video": "room", "things": things, "save": "card.json", "out": "laid" }),
    )
    .unwrap();
    let all = saved(dir.path(), "card.json");
    let off: Vec<f64> = all["things"]["card"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(i, r)| {
            (0..4)
                .map(|k| {
                    far(
                        place(&r["corners"][k]),
                        at(i as f64, [0.0, 1.0, 1.0, 0.0][k], [0.0, 0.0, 1.0, 1.0][k]),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let (mean, worst) = size_of(&off);
    assert!(
        mean < 0.9 && worst < 4.0,
        "the card's corners are off by {mean:.2} px, at worst {worst:.2}; {}",
        out.facts["things"]
    );
    // Red on the card, not on what is in front of it.
    let (mut red, mut clean) = (0, 0);
    for i in (0..WALKED).step_by(4) {
        let p = files::picture(&dir.path().join(format!("laid/{:04}.png", i + 1))).unwrap();
        for (a, b) in [(0.3, 0.3), (0.5, 0.5), (0.7, 0.7), (0.3, 0.7), (0.7, 0.3)] {
            let q = at(i as f64, a, b);
            if !(3.0..ROOM[0] as f64 - 3.0).contains(&q[0]) {
                continue;
            }
            let c = p.px[q[1].round() as usize * p.w + q[0].round() as usize];
            let is_red = c[0] > 200 && c[1] < 60;
            if [[0.0, 0.0], [3.0, 0.0], [-3.0, 0.0], [0.0, 3.0], [0.0, -3.0]]
                .iter()
                .all(|d| box_seen(i as f64, [q[0] + d[0], q[1] + d[1]]))
            {
                assert!(!is_red, "frame {}: the sign lies over the box", i + 1);
                clean += 1;
            } else if matches!(under(i as f64, q), Some((5, _))) {
                assert!(is_red, "frame {}: no sign at {q:.0?}, but {c:?}", i + 1);
                red += 1;
            }
        }
    }
    assert!(red > 12 && clean > 3, "{red} places seen, {clean} hidden");
}

#[test]
fn the_camera_is_found_again() {
    let dir = folder("t_camera");
    room_film(dir.path());
    // Something to pin: a corner on the wall and one on the box.
    let pins = [[1.5, -2.2, 9.0], [-1.0, -0.9, 3.7]];
    let pin = |k: usize, t: f64| walker(t).see(pins[k], ROOM);
    let scene =
        format!("pin wall 1: {}\npin box 1: {}", list(&[pin(0, 0.0)]), list(&[pin(1, 0.0)]));
    let out = run(
        dir.path(),
        "camera_track",
        json!({ "video": "room", "scene": scene, "save": "cam.json" }),
    )
    .unwrap();
    let all = saved(dir.path(), "cam.json");
    assert_eq!(all["camera"], "moving");
    let lens = number(&all["frames"][0]["lens_px"]);
    assert!((lens / 520.0 - 1.0).abs() < 0.02, "a lens of {lens:.1} px, truly 520");
    assert_eq!(
        out.facts["how_sure"].as_str().map(|s| s.starts_with("good")),
        Some(true),
        "{}",
        out.facts["how_sure"]
    );
    for (k, name) in ["wall", "box"].iter().enumerate() {
        let rows = all["pins"][name]["in_the_picture"].as_array().unwrap();
        let off: Vec<f64> = rows
            .iter()
            .map(|r| far([number(&r["x"]), number(&r["y"])], pin(k, number(&r["frame"]) - 1.0)))
            .collect();
        let (mean, worst) = size_of(&off);
        assert!(
            off.len() > 30 && mean < 0.5 && worst < 1.2,
            "{name}: {mean:.2} px beside, at worst {worst:.2}, in {} frames",
            off.len()
        );
    }
    // Every way to take it along can be read by others.
    for name in ["cam.csv", "cam.chan", "cam.py", "cam.gltf"] {
        run(dir.path(), "camera_track", json!({ "video": "room", "save": name })).unwrap();
        let text = std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(!text.to_lowercase().contains("bhippi"), "{name} has a maker's name in it");
        match name {
            "cam.gltf" => {
                assert!(serde_json::from_str::<Value>(&text).unwrap()["cameras"].is_array())
            }
            "cam.py" => assert!(text.contains("import bpy")),
            _ => assert!(text.lines().count() >= WALKED, "{name}"),
        }
    }
}

#[test]
fn a_shaken_film_is_made_to_stand_still() {
    let dir = folder("t_shaken");
    let shaken = |t: f64| {
        let i = t.round();
        let by = |k: f64| 0.09 * (i * k).sin();
        Eye { at: [0.0, -1.5, 0.0], to: [by(12.9), -0.9 + by(78.2), 6.0], lens: 520.0 }
    };
    film(dir.path(), "shaken", 24, ROOM, &|t| (shaken(t), room(0.0)), &|_, _| ());
    run(
        dir.path(),
        "camera_track",
        json!({ "video": "shaken", "steady": "still", "out": "still" }),
    )
    .unwrap();
    // How far the wall jumps from frame to frame, before and after.
    let jumps = |name: &str| -> f64 {
        let file = format!("{name}.json");
        run(
            dir.path(),
            "motion_track",
            json!({ "video": name, "things": "many dots count=120", "save": file }),
        )
        .unwrap();
        let mut all: Vec<f64> = Vec::new();
        for d in saved(dir.path(), &file)["dots"]["points"].as_array().unwrap() {
            let at: Vec<P> =
                d["at"].as_array().unwrap().iter().filter(|p| p.is_array()).map(place).collect();
            all.extend(at.windows(2).map(|w| far(w[0], w[1])));
        }
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    let (before, after) = (jumps("shaken"), jumps("still"));
    assert!(before > 4.0 && after < 0.25, "it jumped {before:.2} px a frame, now {after:.2} px");

    // Also as one film; made anew without asking, as it is the tool's own.
    if bhippi_media::clip::ffmpeg().arg("-version").status().is_err() {
        return;
    }
    for way in ["still", "smooth"] {
        let film = json!({ "video": "shaken", "to": 12, "steady": way, "out": "film.mp4" });
        run(dir.path(), "camera_track", film).unwrap();
    }
    let seen = run(dir.path(), "motion_look", json!({ "files": ["film.mp4"] })).unwrap();
    assert!(!seen.shown.is_empty());
}

#[test]
fn lines_that_make_no_sense_are_explained() {
    let dir = folder("t_lines");
    film(dir.path(), "short", 4, [160, 90], &|t| (walker(t), room(t)), &|_, _| ());
    let ask = |things: &str| {
        run(dir.path(), "motion_track", json!({ "video": "short", "things": things })).unwrap_err()
    };
    for (things, word) in [
        ("point tip 1: 400,20", "not_found"),
        ("point tip 9: 40,20", "bad_value"),
        ("flat sheet 1: 10,10 20,20", "bad_command"),
        ("key tip 2: 40,20", "bad_command"),
        ("many dots 1: 10,10 20,20", "bad_command"),
        ("put sign.png on wall", "bad_command"),
        ("wave tip 1: 10,10", "bad_command"),
        ("", "bad_value"),
    ] {
        let no = ask(things);
        assert_eq!(no.code, word, "{things}: {no}");
        assert!(!no.fix.is_empty());
    }
}
