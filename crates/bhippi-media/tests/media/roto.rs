//! Media tools plan M26: a thing cut out of a film, against a film whose true
//! outline is known in every frame.

use std::f64::consts::TAU;
use std::path::Path;

use bhippi_draw::Pic;
use bhippi_media::{Place, call, files};
use serde_json::json;

use super::stage::{Eye, Flat, P, film, folder, shape, size_of, worn};

const SIZE: [usize; 2] = [420, 300];
const COUNT: usize = 24;

/// The outline of a soft body that walks, turns and breathes; `k` makes it
/// smaller, for what is painted on it.
fn body(t: f64, k: f64) -> Vec<P> {
    let (x, y, turn) = (125.0 + 5.2 * t, 150.0 + 14.0 * (t * 0.35).sin(), 0.02 * t);
    (0..120)
        .map(|i| {
            let a = f64::from(i) * TAU / 120.0;
            let r = 62.0
                + 16.0 * (2.0 * a + 0.5).cos()
                + 7.0 * (3.0 * a).sin()
                + 4.0 * (t * 0.3).sin() * (2.0 * a).sin();
            [x + k * r * (a + turn).cos(), y + 1.15 * k * r * (a + turn).sin()]
        })
        .collect()
}

fn stage(_: f64) -> (Eye, Vec<Flat<'static>>) {
    let wall = Flat {
        corner: [-4.0, -4.0, 6.0],
        sides: [[8.0, 0.0, 0.0], [0.0, 8.0, 0.0]],
        paint: worn([122.0, 132.0, 140.0], 5, 1.1),
    };
    (Eye { at: [0.0; 3], to: [0.0, 0.0, 1.0], lens: 520.0 }, vec![wall])
}

fn over(p: &mut Pic, t: f64) {
    shape(p, &body(t, 1.0), [178, 62, 66, 255]);
    // Marks that go along with it.
    let inner = body(t, 0.72);
    shape(p, &inner[0..40], [214, 120, 92, 255]);
    shape(p, &body(t, 0.45)[50..100], [96, 34, 58, 255]);
}

fn moved(line: &[P], [x, y]: P) -> Vec<P> {
    line.iter().map(|p| [p[0] + x, p[1] + y]).collect()
}

/// How much of each pixel is painted white while the shutter is open.
fn covered(i: usize, [w, h]: [usize; 2], paint: &dyn Fn(&mut Pic, f64)) -> Vec<f64> {
    let mut sum = vec![0.0; w * h];
    for t in [-0.2, 0.0, 0.2].map(|t| i as f64 + t) {
        let mut p = Pic { w, h, px: vec![[0, 0, 0, 255]; w * h] };
        paint(&mut p, t);
        sum.iter_mut().zip(&p.px).for_each(|(s, c)| *s += f64::from(c[0]) / 765.0);
    }
    sum
}

fn truth(i: usize, size: [usize; 2], by: P) -> Vec<f64> {
    covered(i, size, &|p, t| shape(p, &moved(&body(t, 1.0), by), [255; 4]))
}

/// A loose hand: some points of a line, each a little beside it.
fn loose(line: &[P], each: usize) -> String {
    let one = |(i, p): (usize, &P)| {
        let k = if i % 2 == 0 { 1.5 } else { -1.5 };
        format!("{:.0},{:.0}", p[0] + k, p[1] - k)
    };
    line.iter().step_by(each).enumerate().map(one).collect::<Vec<_>>().join(" ")
}

/// Cuts all frames out by a list; the mask of each, 0 to 1.
fn masks(dir: &Path, commands: &str) -> Vec<Vec<f64>> {
    let place = Place::new(dir);
    let ask =
        |v: serde_json::Value| call("roto", &v, &place).unwrap().unwrap_or_else(|e| panic!("{e}"));
    let mut out = ask(json!({ "list": "a.roto.txt", "commands": commands, "out": "cut" }));
    for _ in 0..5 {
        if out.facts.contains_key("go_on") {
            out = ask(json!({ "list": "a.roto.txt", "out": "cut", "replace": true }));
        }
    }
    let of = |i: usize| files::picture(&dir.join(format!("cut/mask/{i:04}.png"))).unwrap();
    (1..=COUNT).map(|i| of(i).px.iter().map(|c| f64::from(c[0]) / 255.0).collect()).collect()
}

/// The area between a mask and the truth, for each pixel along the outline.
fn beside(mask: &[f64], truth: &[f64], long: f64) -> f64 {
    mask.iter().zip(truth).map(|(a, b)| (a - b).abs()).sum::<f64>() / long
}

#[test]
fn a_rough_outline_becomes_an_exact_mask_in_every_frame() {
    let dir = folder("t_roto");
    film(dir.path(), "walk", COUNT, SIZE, &stage, &over);
    // Drawn by a loose hand: fifteen points, each four pixels beside.
    let rough: Vec<String> = (0..15)
        .map(|i| {
            let k = if i % 2 == 0 { 1.06 } else { 0.94 };
            let p = body(0.0, k)[i * 8];
            format!("{:.0},{:.0}", p[0], p[1])
        })
        .collect();
    let all = masks(dir.path(), &format!("film walk\nkey 1: {}", rough.join(" ")));
    let long: f64 =
        body(0.0, 1.0).windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let off: Vec<f64> =
        all.iter().enumerate().map(|(i, m)| beside(m, &truth(i, SIZE, [0.0; 2]), long)).collect();
    let (mean, worst) = size_of(&off);
    assert!(
        mean < 0.6 && worst < 1.0,
        "the edge is {mean:.2} px off, at worst {worst:.2}: {off:.2?}"
    );
    // The cut-out: its own colours, and nothing round it.
    let last = files::picture(&dir.path().join(format!("cut/cut/{COUNT:04}.png"))).unwrap();
    let at = |p: P| last.px[p[1].round() as usize * last.w + p[0].round() as usize];
    let t = (COUNT - 1) as f64;
    assert!(
        body(t, 0.8).iter().all(|p| at(*p)[3] > 250) && body(t, 1.2).iter().all(|p| at(*p)[3] < 5)
    );
    assert!((i32::from(at(body(t, 0.85)[60])[0]) - 178).abs() < 12);
}

#[test]
fn one_shape_is_taken_from_another() {
    let dir = folder("t_minus");
    film(dir.path(), "walk", COUNT, SIZE, &stage, &over);
    // The light patch, which goes along with the body.
    let patch = |t: f64| body(t, 0.72)[0..40].to_vec();
    let ends = |t: f64| [patch(t).into_iter().step_by(5).collect(), vec![patch(t)[39]]].concat();
    let last = (COUNT - 1) as f64;
    let commands = format!(
        "film walk\nshape body\nkey 1: {}\nkey {COUNT}: {}\nshape patch minus\nkey 1: {}",
        loose(&body(0.0, 1.0), 8),
        loose(&body(last, 1.0), 8),
        loose(&ends(0.0), 1)
    );
    let off: Vec<f64> = masks(dir.path(), &commands)
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let truth = covered(i, SIZE, &|p, t| {
                shape(p, &body(t, 1.0), [255; 4]);
                shape(p, &patch(t), [0, 0, 0, 255]);
            });
            beside(m, &truth, 590.0)
        })
        .collect();
    let (mean, worst) = size_of(&off);
    assert!(
        mean < 0.7 && worst < 1.0,
        "the edges are {mean:.2} px off, at worst {worst:.2}: {off:.2?}"
    );
}

/// A bag on the back, forgotten in the outline and claimed by one stroke in a
/// later frame; then the other way round.
#[test]
fn a_stroke_says_what_is_part_of_it() {
    let bag = |t: f64| -> Vec<P> {
        let (s, c) = (0.02 * t).sin_cos();
        let (x, y) = (125.0 + 5.2 * t, 150.0 + 14.0 * (t * 0.35).sin());
        [[-104.0, -14.0], [-64.0, -20.0], [-62.0, 30.0], [-102.0, 28.0]]
            .map(|[a, b]: P| [x + a * c - b * s, y + a * s + b * c])
            .to_vec()
    };
    let with_bag = |p: &mut Pic, t: f64| {
        over(p, t);
        shape(p, &bag(t), [52, 74, 156, 255]);
    };
    let middle = |t: f64| -> String {
        let b = bag(t);
        let at = |k: f64| {
            [0, 1].map(|n| (1.0 - k) * (b[0][n] + b[3][n]) / 2.0 + k * (b[1][n] + b[2][n]) / 2.0)
        };
        [at(0.2), at(0.8)].map(|p| format!("{:.0},{:.0}", p[0], p[1])).join(" ")
    };
    let body_only = format!("film walk\nkey 1: {}", loose(&body(0.0, 1.0), 8));
    for (name, stroke, has) in [
        ("in", format!("{body_only}\nin 10: {}", middle(9.0)), true),
        (
            "out",
            format!("{body_only}\nadd 1: {}\nout 1: {}", loose(&bag(0.0), 1), middle(0.0)),
            false,
        ),
    ] {
        let dir = folder(&format!("t_{name}"));
        film(dir.path(), "walk", COUNT, SIZE, &stage, &with_bag);
        let off: Vec<f64> = masks(dir.path(), &stroke)
            .iter()
            .enumerate()
            .skip(9)
            .map(|(i, m)| {
                let truth = covered(i, SIZE, &|p, t| {
                    shape(p, &body(t, 1.0), [255; 4]);
                    shape(p, &bag(t), if has { [255; 4] } else { [0, 0, 0, 255] });
                });
                beside(m, &truth, 500.0)
            })
            .collect();
        let (mean, worst) = size_of(&off);
        assert!(
            mean < 0.8 && worst < 1.2,
            "{name}: the edges are {mean:.2} px off, at worst {worst:.2}: {off:.2?}"
        );
    }
}

#[test]
fn a_film_of_any_size_is_cut_up_to_its_rim() {
    // No side of it can be halved, and the thing is cut by the lower rim.
    const ODD: [usize; 2] = [1003, 567];
    const BY: P = [790.0, 345.0];
    let dir = folder("t_odd");
    let over = |p: &mut Pic, t: f64| {
        shape(p, &moved(&body(t, 1.0), BY), [178, 62, 66, 255]);
        shape(p, &moved(&body(t, 0.72)[0..40], BY), [214, 120, 92, 255]);
    };
    film(dir.path(), "odd", 3, ODD, &stage, &over);
    let line: Vec<String> = moved(&body(0.0, 1.04), BY)
        .iter()
        .step_by(8)
        .map(|p| format!("{:.0},{:.0}", p[0], p[1]))
        .collect();
    let args = json!({ "list": "odd.roto.txt", "commands": format!("film odd\nkey 1: {}", line.join(" ")), "out": "cut" });
    call("roto", &args, &Place::new(dir.path())).unwrap().unwrap_or_else(|e| panic!("{e}"));
    for i in 0..3 {
        let m = files::picture(&dir.path().join(format!("cut/mask/{:04}.png", i + 1))).unwrap();
        assert_eq!([m.w, m.h], ODD);
        let off =
            m.px.iter()
                .zip(truth(i, ODD, BY))
                .map(|(c, t)| (f64::from(c[0]) / 255.0 - t).abs())
                .sum::<f64>()
                / 400.0;
        assert!(off < 1.2, "frame {i}: {off:.2} px off");
    }
}
