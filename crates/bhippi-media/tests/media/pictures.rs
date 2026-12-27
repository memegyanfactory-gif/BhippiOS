//! Media tools plan M16 to M18: what is seen, measured and traced is where
//! it is said to be, against pictures whose shapes are known exactly.

use bhippi_draw::pic::Colour;
use bhippi_draw::{DrawDoc, Pic};
use bhippi_media::geo::{P, far, from_line};
use bhippi_media::{Answer, Place, call, files};
use serde_json::{Value, json};

struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn place(&self) -> Place {
        Place::new(self.0.path())
    }
    fn put(&self, name: &str, p: &Pic) {
        std::fs::write(self.0.path().join(name), files::png(p).unwrap()).unwrap();
    }
    fn get(&self, name: &str) -> Pic {
        files::picture(&self.0.path().join(name)).unwrap()
    }
    fn run(&self, tool: &str, args: Value) -> Answer {
        let a = call(tool, &args, &self.place()).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
        keep(&a, tool);
        a
    }
}

/// Saves the pictures of an answer when someone wants to look at them.
fn keep(a: &Answer, name: &str) {
    let Some(dir) = std::env::var_os("BHIPPI_SHOW") else { return };
    let test = std::thread::current().name().unwrap_or("test").replace("::", "-");
    for s in &a.shown {
        for i in 0.. {
            let path = std::path::Path::new(&dir).join(format!("{test}-{name}-{i}.png"));
            if !path.exists() {
                std::fs::write(path, files::png(&s.pic).unwrap()).unwrap();
                break;
            }
        }
    }
}

fn paint(text: &str) -> Pic {
    DrawDoc::from_text(text, None).unwrap_or_else(|e| panic!("{e}")).frame(0, 1.0)
}

/// Grain and soft light over a drawing, as in a painting or a photo.
fn worn(p: &Pic, grain: i32) -> Pic {
    let mut seed = 99u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as i32 % (grain * 2 + 1) - grain
    };
    let one = |(i, c): (usize, &Colour)| {
        let light = ((i % p.w) as f32 / p.w as f32 * 24.0) as i32;
        let v = |k: usize, g: i32| (i32::from(c[k]) + light + g).clamp(0, 255) as u8;
        let g = next();
        [v(0, g), v(1, g), v(2, g), 255]
    };
    Pic { w: p.w, h: p.h, px: p.px.iter().enumerate().map(one).collect() }
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().filter_map(Value::as_f64).collect()
}
fn pairs(v: &Value) -> Vec<P> {
    numbers(v).as_chunks::<2>().0.to_vec()
}

/// A lamp whose outline is known: a round glass on a slanted foot, in a room
/// with other edges near it.
fn lamp() -> (Pic, Vec<P>) {
    let glass: Vec<P> = (0..=300)
        .map(|i| {
            let a = (130.0 + 280.0 * f64::from(i) / 300.0).to_radians();
            [400.0 + 90.0 * a.cos(), 260.0 + 90.0 * a.sin()]
        })
        .collect();
    let mut line = glass;
    line.extend([[500.0, 480.0], [300.0, 480.0]]);
    let points: Vec<String> = line.iter().map(|p| format!("{:.3}, {:.3}", p[0], p[1])).collect();
    let p = paint(&format!(
        "canvas size=[800, 600] kind=paint\nrect at=[0, 0] size=[800, 600] color=#54463c\n\
         rect at=[0, 505] size=[800, 95] color=#2e2622\nline points=[0, 120, 800, 90] color=#3f342d width=14\n\
         circle center=[620, 300] radius=60 color=#7a6a50\n\
         polygon points=[{}] color=#d8a24a to=#a86a2c",
        points.join(", ")
    ));
    (p, line)
}

/// The numbers of the owner's complaint (plan §1.5): an outline placed by eye
/// from a small copy lay 2 pixels off on average and 27 % of it more than 3.
#[test]
fn a_rough_line_is_laid_onto_the_edge() {
    let d = Dir::new();
    let (p, truth) = lamp();
    d.put("lamp.png", &worn(&p, 6));
    // As an agent guesses it: few points, each some pixels off.
    let rough: Vec<f64> = [
        [345.0, 335.0],
        [312.0, 290.0],
        [316.0, 230.0],
        [350.0, 186.0],
        [398.0, 166.0],
        [455.0, 182.0],
        [484.0, 226.0],
        [492.0, 280.0],
        [452.0, 334.0],
        [507.0, 474.0],
        [306.0, 486.0],
    ]
    .concat();
    let r = d.run("picture_trace", json!({ "file": "lamp.png", "points": rough, "save": "out/yellow.png", "cut": "out/lamp.png" }));
    let line = pairs(&r.facts["points"]);
    let off: Vec<f64> = line.iter().map(|q| from_line(*q, &truth, true).0).collect();
    let mean = off.iter().sum::<f64>() / off.len() as f64;
    let worst = off.iter().copied().fold(0.0, f64::max);
    assert!(mean < 0.3 && worst < 1.0, "mean {mean}, worst {worst}, {} points", line.len());
    // And all of the true outline is found, corners too.
    let missed = truth.iter().map(|q| from_line(*q, &line, true).0).fold(0.0, f64::max);
    assert!(missed < 1.5, "{missed}");
    let given = &r.facts["given_line_off_by_pixels"];
    assert!((2.0..6.0).contains(&given["mean"].as_f64().unwrap()), "{given}");
    assert!(given["worst"].as_f64().unwrap() > 5.0, "{given}");

    // The saved line covers the edge; the path draws the same thing.
    let yellow = d.get("out/yellow.png");
    let on = truth.iter().filter(|q| {
        let c = yellow.sample(q[0] as f32, q[1] as f32);
        c[0] > 200.0 && c[1] > 150.0 && c[2] < 90.0
    });
    assert!(on.count() * 100 > truth.len() * 97);
    let path = r.facts["path"].as_str().unwrap();
    assert!(path.len() < 900, "{} letters", path.len());
    let again = paint(&format!("canvas size=[800, 600] kind=paint\npath d=\"{path}\" color=#fff"));
    let cut = d.get("out/lamp.png");
    let differ = again.px.iter().zip(&cut.px).filter(|(a, b)| a[3].abs_diff(b[3]) > 128).count();
    assert!(differ < 60, "{differ} pixels");
}

/// A shape made larger (or smaller) by moving each side out, corners sharp.
fn grown(p: &[P], by: f64) -> Vec<P> {
    let n = p.len();
    let side = |i: usize| -> (P, P) {
        let (a, b) = (p[i % n], p[(i + 1) % n]);
        let l = far(a, b);
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        ([a[0] + u[1] * by, a[1] - u[0] * by], u)
    };
    (0..n)
        .map(|i| {
            let ((a, u), (b, v)) = (side(i + n - 1), side(i));
            let k = ((b[0] - a[0]) * v[1] - (b[1] - a[1]) * v[0]) / (u[0] * v[1] - u[1] * v[0]);
            [a[0] + u[0] * k, a[1] + u[1] * k]
        })
        .collect()
}

/// Corners, tips and gaps are reached, a drawn outline is taken at its outer
/// side, and the shadow of a thing is not taken for the thing.
#[test]
fn corners_and_tips_are_reached() {
    let star: Vec<P> = (0..10)
        .map(|i| {
            let (s, c) = (f64::from(i) * 36.0).to_radians().sin_cos();
            let r = if i % 2 == 0 { 180.0 } else { 80.0 };
            [260.0 + r * s, 260.0 - r * c]
        })
        .collect();
    let stand: Vec<P> = vec![[120.0, 140.0], [400.0, 120.0], [420.0, 380.0], [140.0, 400.0]];
    let hand: Vec<P> = [
        [150, 430],
        [150, 250],
        [130, 150],
        [150, 146],
        [178, 235],
        [182, 110],
        [206, 108],
        [212, 232],
        [232, 104],
        [256, 106],
        [246, 236],
        [286, 130],
        [308, 138],
        [282, 256],
        [300, 280],
        [352, 250],
        [366, 266],
        [306, 340],
        [290, 430],
    ]
    .map(|p| p.map(f64::from))
    .to_vec();
    // As an agent guesses them: each corner some pixels off.
    const BY: [P; 7] =
        [[3.0, -4.0], [-4.0, 1.0], [2.0, 4.0], [-3.0, -3.0], [4.0, 1.0], [-1.0, 4.0], [1.0, -4.0]];
    let list = |p: &[P]| {
        p.iter().map(|p| format!("{:.3}, {:.3}", p[0], p[1])).collect::<Vec<_>>().join(", ")
    };
    let d = Dir::new();
    let run = |name: &str,
               shape: &[P],
               ground: &str,
               colour: &str,
               ink: Option<&str>,
               shadow: bool,
               most: [f64; 3]| {
        let mut text = format!(
            "canvas size=[520, 520] kind=paint\nrect at=[0, 0] size=[520, 520] color={ground}\n"
        );
        if shadow {
            let fallen: Vec<P> = shape.iter().map(|p| [p[0] + 26.0, p[1] + 16.0]).collect();
            text += &format!("polygon points=[{}] color=#80705299\n", list(&fallen));
        }
        // The drawn line lies inside of the shape's outline.
        text += &format!("polygon points=[{}] color={}\n", list(shape), ink.unwrap_or(colour));
        if ink.is_some() {
            text += &format!("polygon points=[{}] color={colour}\n", list(&grown(shape, -4.0)));
        }
        d.put(&format!("{name}.png"), &worn(&paint(&text), 6));
        let rough: Vec<f64> = shape
            .iter()
            .zip(BY.iter().cycle())
            .flat_map(|(p, o)| [p[0] + o[0], p[1] + o[1]])
            .collect();
        let r = d.run("picture_trace", json!({ "file": format!("{name}.png"), "points": rough }));
        let line = pairs(&r.facts["points"]);
        let off: Vec<f64> = line.iter().map(|q| from_line(*q, shape, true).0).collect();
        let mean = off.iter().sum::<f64>() / off.len() as f64;
        let worst = off.iter().copied().fold(0.0, f64::max);
        let missed = shape.iter().map(|q| from_line(*q, &line, true).0).fold(0.0, f64::max);
        println!("{name}: mean {mean:.2}, worst {worst:.2}, corners missed by {missed:.2}");
        assert!(
            mean < most[0] && worst < most[1] && missed < most[2],
            "{name}: mean {mean}, worst {worst}, corners missed by {missed}"
        );
    };
    run("star", &star, "#d6ccb4", "#c43c32", None, false, [0.4, 1.8, 1.8]);
    run("drawn star", &star, "#d6ccb4", "#c43c32", Some("#1e1414"), false, [0.5, 1.8, 2.5]);
    run("box with a shadow", &stand, "#e8cc96", "#8c5428", None, true, [0.4, 1.8, 1.8]);
    run(
        "drawn box with a shadow",
        &stand,
        "#e8cc96",
        "#8c5428",
        Some("#1a100a"),
        true,
        [0.8, 1.8, 2.5],
    );
    // The last bit of the gaps between its fingers is closed by the line.
    run("drawn hand", &hand, "#5a6878", "#e0ac8c", Some("#281814"), false, [0.8, 3.5, 20.0]);
}

#[test]
fn a_line_is_told_how_far_off_it_is() {
    let d = Dir::new();
    let p = paint(
        "canvas size=[400, 400] kind=paint\nrect at=[0, 0] size=[400, 400] color=#222\n\
                   circle center=[200, 200] radius=80 color=#ccc",
    );
    d.put("a.png", &p);
    let ring = |r: f64, dx: f64| -> Vec<f64> {
        (0..36)
            .flat_map(|i| {
                let (s, c) = (f64::from(i) * 10.0).to_radians().sin_cos();
                [200.0 + dx + r * c, 200.0 + r * s]
            })
            .collect()
    };
    for (r, dx, mean, worst) in
        [(80.0, 0.0, 0.2, 0.4), (84.0, 0.0, 4.0, 4.0), (80.0, 5.0, 3.2, 5.0)]
    {
        let a = d
            .run("picture_trace", json!({ "file": "a.png", "points": ring(r, dx), "check": true }));
        let off = &a.facts["given_line_off_by_pixels"];
        let (m, w) = (off["mean"].as_f64().unwrap(), off["worst"].as_f64().unwrap());
        assert!((m - mean).abs() < 0.35 && (w - worst).abs() < 0.6, "{r} {dx}: {off}");
        assert!(a.facts.get("path").is_none());
    }
}

/// A patch by one point inside it, and the middle of a drawn line, as in manga.
#[test]
fn patches_and_drawn_lines_are_found() {
    let d = Dir::new();
    let p = paint(
        "canvas size=[500, 400] kind=paint\nrect at=[0, 0] size=[500, 400] color=#fff\n\
                   star center=[250, 200] radius=120 points=5 inner=60 color=#c0392b\n\
                   circle center=[250, 200] radius=20 color=#fff\n\
                   curve points=[20, 380, 140, 330, 260, 372, 380, 320, 480, 360] stroke=#111 width=5",
    );
    d.put("a.png", &p);
    let r = d.run("picture_trace", json!({ "file": "a.png", "at": [250, 120] }));
    let line = pairs(&r.facts["points"]);
    let truth: Vec<P> = (0..10)
        .map(|i| {
            let (s, c) = (-90.0 + 36.0 * f64::from(i)).to_radians().sin_cos();
            let r = if i % 2 == 0 { 120.0 } else { 60.0 };
            [250.0 + r * c, 200.0 + r * s]
        })
        .collect();
    let worst = truth.iter().map(|q| from_line(*q, &line, true).0).fold(0.0, f64::max);
    assert!(worst < 0.8, "the ten corners are kept: {worst}");
    let worst = line.iter().map(|q| from_line(*q, &truth, true).0).fold(0.0, f64::max);
    assert!(worst < 0.8, "{worst}");
    assert!(line.len() < 30, "ten corners, not {}", line.len());

    let rough = [20, 374, 130, 338, 250, 364, 390, 328, 478, 366];
    let args = json!({ "file": "a.png", "points": rough, "closed": false, "follow": "dark_line", "reach": 12 });
    let r = d.run("picture_trace", args);
    let line = pairs(&r.facts["points"]);
    for q in [[140.0, 330.0], [260.0, 372.0], [380.0, 320.0]] {
        assert!(from_line(q, &line, false).0 < 0.7, "{q:?}: {:?}", from_line(q, &line, false));
    }
    assert!(far(line[0], [20.0, 380.0]) < 14.0);
}

fn near(v: &Value, want: &[f64], by: f64) {
    let v = if v.is_array() { numbers(v) } else { vec![v.as_f64().unwrap()] };
    let ok = v.len() == want.len() && v.iter().zip(want).all(|(a, b)| (a - b).abs() <= by);
    assert!(ok, "{v:?}, not {want:?}");
}

#[test]
fn a_thing_is_measured() {
    let d = Dir::new();
    d.put("a.png", &paint("canvas size=[600, 400] kind=paint\nrect at=[0, 0] size=[600, 400] color=#f0f0f0\n\
        circle center=[210, 180] radius=90 color=#2a6fdb\ncircle center=[210, 180] radius=40 color=#f0f0f0"));
    let r = d.run("picture_measure", json!({ "file": "a.png" })).facts;
    near(&r["box"], &[120.0, 90.0, 180.0, 180.0], 0.0);
    near(&r["middle"], &[210.0, 180.0], 0.0);
    near(&r["margins_left_top_right_bottom"], &[120.0, 90.0, 300.0, 130.0], 0.0);
    near(&r["off_the_middle"], &[-90.0, -20.0], 0.0);
    near(&r["same_left_and_right_percent"], &[100.0], 0.2);
    assert_eq!(r["ground"], json!("#f0f0f0"));
    assert_eq!(r["main_colors_percent"][0][0], json!("#2a6fdb"));

    // Along a line through both rings, and points with their colours.
    let args = json!({ "file": "a.png", "line": [100, 180, 330, 180], "points": [210, 100, 210, 180, 290, 180] });
    let r = d.run("picture_measure", args).facts;
    near(&r["widths_between_edges"], &[50.0, 80.0, 50.0], 0.15);
    near(&r["edges"][0]["at"], &[120.0, 180.0], 0.15);
    assert_eq!(r["colors"], json!(["#2a6fdb", "#f0f0f0", "#2a6fdb"]));
    near(&r["angles_at_inner_points"], &[90.0], 0.0);
    near(&r["ways"][0]["long"], &[80.0], 0.0);
}

/// Circles between pixels, with grain, and one that is not quite round.
#[test]
fn circles_are_found_exactly() {
    let d = Dir::new();
    let p = paint(
        "canvas size=[500, 500] kind=paint\nrect at=[0, 0] size=[500, 500] color=#3a3a3a\n\
                   circle center=[231.4, 262.7] radius=101.3 color=#d9c27a\n\
                   rect at=[120, 250] size=[200, 14] color=#6b4b2a",
    );
    d.put("a.png", &worn(&p, 8));
    for args in [json!([240, 250]), json!([225, 270, 95])] {
        let r = d.run("picture_measure", json!({ "file": "a.png", "circle": args })).facts;
        near(&r["middle"], &[231.4, 262.7], 0.15);
        near(&r["radius"], &[101.3], 0.15);
        assert!(r["off_the_circle"]["mean"].as_f64().unwrap() < 0.35, "{r:?}");
    }
    d.put(
        "egg.png",
        &paint(
            "canvas size=[500, 500] kind=paint\nrect at=[0, 0] size=[500, 500] color=#fff\n\
                             ellipse center=[250, 250] radius=[120, 110] color=#111",
        ),
    );
    let r = d.run("picture_measure", json!({ "file": "egg.png", "circle": [250, 250] })).facts;
    near(&r["widest_and_narrowest"], &[240.0, 220.0], 0.6);
    near(&r["widest_way_degrees"], &[0.0], 1.0);
    near(&r["off_the_circle"]["worst"], &[5.0], 0.6);
}

#[test]
fn moves_and_places_are_found() {
    let d = Dir::new();
    let (p, _) = lamp();
    d.put("a.png", &worn(&p, 5));
    // The same picture moved by 13.5 and -7.25 pixels and made 6 % larger.
    let mut q = Pic::new(p.w, p.h);
    let (by, k, m) = ([13.5f32, -7.25f32], 1.06f32, [400.0f32, 300.0f32]);
    for (i, c) in q.px.iter_mut().enumerate() {
        let at = [(i % p.w) as f32 + 0.5, (i / p.w) as f32 + 0.5];
        let from = [0, 1].map(|j| (at[j] - m[j] - by[j]) / k + m[j]);
        *c = p.sample(from[0], from[1]).map(|v| v.round() as u8);
        c[3] = 255;
    }
    d.put("b.png", &q);
    let r = d.run("picture_measure", json!({ "file": "b.png", "with": "a.png" })).facts;
    near(&r["move_the_second_by"], &[13.5, -7.25], 0.3);
    near(&r["then_scale_it_about_its_middle_by"], &[1.06], 0.002);
    let r = d.run("picture_measure", json!({ "file": "a.png", "with": "a.png" })).facts;
    near(&r["move_the_second_by"], &[0.0, 0.0], 0.0);
    near(&r["alike_percent"], &[100.0], 0.1);

    d.put("small.png", &p.cut(455, 430, 90, 70));
    let r = d.run("picture_measure", json!({ "file": "a.png", "find": "small.png" })).facts;
    near(&r["found_box"], &[455.0, 430.0, 90.0, 70.0], 0.3);
    assert!(r["found_percent"].as_f64().unwrap() > 90.0);
}

/// Black and white cuts by itself between the two groups, lines are found,
/// a difference says where it is.
#[test]
fn a_picture_is_seen_in_other_ways() {
    let d = Dir::new();
    let logo = "canvas size=[300, 200] kind=paint\nrect at=[0, 0] size=[300, 200] color=#ded6c4\n\
                circle center=[110, 100] radius=60 color=#1c2f4a";
    d.put("a.png", &worn(&paint(logo), 6));
    d.put(
        "b.png",
        &worn(&paint(&format!("{logo}\nrect at=[240, 40] size=[6, 5] color=#b03030")), 6),
    );
    let r =
        d.run("picture_look", json!({ "file": "a.png", "view": "black_white", "save": "bw.png" }));
    let black = d.get("bw.png").px.iter().filter(|c| c[0] == 0).count() as f64;
    let round = std::f64::consts::PI * 3600.0;
    assert!((black - round).abs() < round * 0.005, "{black} {round}");
    near(&r.facts["white_percent"], &[100.0 - round / 600.0], 0.2);
    let r = d
        .run("picture_look", json!({ "file": "a.png", "with": "b.png", "mode": "difference" }))
        .facts;
    near(&r["changed_area"], &[240.0, 40.0, 6.0, 5.0], 0.0);
    let same = d
        .run("picture_look", json!({ "file": "a.png", "with": "a.png", "mode": "difference" }))
        .facts;
    near(&same["difference_percent"], &[0.0], 0.0);
    assert!(!same.contains_key("changed_area"));
    for view in ["gray", "lines", "saturation", "contrast", "alpha", "mirror"] {
        let args = json!({ "file": "b.png", "view": view, "area": [200, 20, 80, 60], "grid": 10 });
        let a = d.run("picture_look", args);
        assert!(a.shown.len() == 1 && a.facts["scale"].as_f64() == Some(8.0), "{view}");
    }
    for mode in ["side", "over", "outline"] {
        d.run("picture_look", json!({ "file": "a.png", "with": "b.png", "mode": mode }));
    }
}

/// Hairs that only one colour shows are found in that colour, and their
/// ground, however bright, is gone.
/// What someone would look for by eye: a smoothed patch, a soft one, and
/// where two pictures are not the same.
#[test]
fn heat_shows_what_the_eye_misses() {
    let d = Dir::new();
    let mut p = worn(&lamp().0, 7);
    let (w, h) = (p.w, p.h);
    // A stamp-sized patch without grain, in the colour of its surroundings.
    let [x, y] = [w - 70, h - 60];
    let mean: [u8; 3] = std::array::from_fn(|k| {
        let sum: u32 = (0..900).map(|i| u32::from(p.px[(y + i / 30) * w + x + i % 30][k])).sum();
        (sum / 900) as u8
    });
    let clean = p.clone();
    for i in 0..900 {
        p.px[(y + i / 30) * w + x + i % 30] = [mean[0], mean[1], mean[2], 255];
    }
    d.put("clean.png", &clean);
    d.put("patched.png", &p);
    let inside = |v: &Value| {
        let v = numbers(v);
        (x as f64..x as f64 + 30.0).contains(&v[0]) && (y as f64..y as f64 + 30.0).contains(&v[1])
    };
    let a = d.run("picture_look", json!({ "file": "patched.png", "view": "grain" }));
    assert!(inside(&a.facts["quietest_at"]), "{:?}", a.facts);
    let a = d.run("picture_look", json!({ "file": "clean.png", "view": "grain" }));
    assert!(!inside(&a.facts["quietest_at"]), "{:?}", a.facts);

    // Two pictures in heat: the one place where they differ, enlarged.
    let args = json!({ "file": "clean.png", "with": "patched.png", "mode": "heat" });
    let a = d.run("picture_look", args);
    let worst = a.facts["worst_places"].as_array().unwrap();
    assert_eq!(worst.len(), 1, "{worst:?}");
    assert!(inside(&json!([worst[0]["x"], worst[0]["y"]])), "{worst:?}");

    // Soft edges are measured in pixels.
    let soft = blurred(&clean, 3);
    d.put("soft.png", &soft);
    let half = |name: &str| {
        let a = d.run("picture_look", json!({ "file": name, "view": "sharpness" }));
        a.facts["edges_soft_px"]["half_under"].as_f64().unwrap()
    };
    let (sharp, soft) = (half("clean.png"), half("soft.png"));
    assert!(sharp < 1.3 && soft > 1.8, "{sharp} {soft}");
    let a = d.run("picture_look", json!({ "file": "clean.png", "view": "light" }));
    assert_eq!(a.facts["burnt_out_percent"].as_f64(), Some(0.0));
}

/// Three times the mean of a square: nearly a bell.
fn blurred(p: &Pic, r: i32) -> Pic {
    let mut p = p.clone();
    for _ in 0..3 {
        let mut out = p.clone();
        for (i, c) in out.px.iter_mut().enumerate() {
            let (x, y) = ((i % p.w) as i32, (i / p.w) as i32);
            let mut sum = [0u32; 3];
            let mut n = 0;
            for b in (y - r).max(0)..(y + r + 1).min(p.h as i32) {
                for a in (x - r).max(0)..(x + r + 1).min(p.w as i32) {
                    let c = p.px[b as usize * p.w + a as usize];
                    (0..3).for_each(|k| sum[k] += u32::from(c[k]));
                    n += 1;
                }
            }
            (0..3).for_each(|k| c[k] = (sum[k] / n) as u8);
        }
        p = out;
    }
    p
}

#[test]
fn each_colour_alone_shows_what_hides_in_the_others() {
    let dir = Dir::new();
    let mut p = Pic::new(160, 120);
    for (i, c) in p.px.iter_mut().enumerate() {
        let (x, y) = (i % 160, i / 160);
        // A light and a dark half; hairs in the dark one, 12 % more blue.
        *c = if x < 80 { [190, 170, 150, 255] } else { [70, 60, 50, 255] };
        if x >= 90 && x % 10 == 5 && y > 10 {
            c[2] += 30;
        }
    }
    dir.put("hair.png", &worn(&p, 3));
    let a = dir.run(
        "picture_look",
        json!({"file": "hair.png", "view": "thin_lines", "save": "lines.png"}),
    );
    assert_eq!(a.facts["thin_lines_show_best_in"], "blue", "{:?}", a.facts);
    let lines = dir.get("lines.png");
    let mean =
        |x: usize| (20..110).map(|y| f64::from(lines.px[y * 160 + x][0])).sum::<f64>() / 90.0;
    // At the picture's own rim a line cannot be told from a slope.
    for x in (95..150).step_by(10) {
        assert!(mean(x) > 200.0, "the hair at {x} is only {:.0} bright", mean(x));
    }
    // The step between the halves is no line, and what lies between is plain.
    for x in [30, 60, 77, 78, 79, 80, 81, 82, 100, 120] {
        assert!((mean(x) - 128.0).abs() < 20.0, "at {x} it is {:.0}", mean(x));
    }
    // One colour on its own is that colour's numbers.
    dir.run("picture_look", json!({"file": "hair.png", "view": "blue", "save": "blue.png"}));
    let (of, blue) = (dir.get("hair.png"), dir.get("blue.png"));
    assert!(of.px.iter().zip(&blue.px).all(|(a, b)| a[2] == b[0]));
    let a = dir.run(
        "picture_look",
        json!({"file": "hair.png", "view": "channels", "area": [80, 0, 80, 60]}),
    );
    assert!(
        a.shown[0].pic.w > 1000 && a.shown[0].caption.contains("each on its own"),
        "{}",
        a.shown[0].caption
    );
    // The difference in heat: black where they are alike.
    dir.put("plain.png", &p);
    let mut other = p.clone();
    (0..400).for_each(|i| other.px[(40 + i / 20) * 160 + 20 + i % 20] = [255, 255, 255, 255]);
    dir.put("other.png", &other);
    dir.run(
        "picture_look",
        json!({"file": "plain.png", "with": "other.png", "mode": "heat", "save": "heat.png"}),
    );
    let heat = dir.get("heat.png");
    let at = |x: usize, y: usize| heat.px[y * 160 + x];
    assert!(at(30, 50)[1] > 240 && at(100, 50)[0] < 5, "{:?} {:?}", at(30, 50), at(100, 50));
}

#[test]
fn wrong_requests_are_told_what_to_do() {
    let d = Dir::new();
    d.put("a.png", &Pic::new(50, 40));
    let e = |tool: &str, v: Value| call(tool, &v, &d.place()).unwrap().unwrap_err();
    let points = e("picture_trace", json!({ "file": "a.png", "points": [1, 1, 90, 10, 20, 20] }));
    assert!(points.message.contains("[90, 10] is outside"), "{points}");
    assert_eq!(e("picture_trace", json!({ "file": "a.png" })).code, "bad_value");
    assert_eq!(e("picture_trace", json!({ "file": "b.png", "at": [1, 1] })).code, "no_file");
    assert!(call("picture_paint", &json!({}), &d.place()).is_none());
}
