//! Media tools plan M41: how near each place is, against rooms whose every
//! distance is known, and what is made with it, against how light behaves.

use bhippi_draw::Pic;
use bhippi_media::{Answer, Place, Problem, call, files};
use serde_json::{Value, json};

use super::stage::{self, Eye, Flat, worn};

fn ask(place: &Place, args: Value) -> Result<Answer, Problem> {
    call("depth_map", &args, place).unwrap()
}

#[track_caller]
fn run(dir: &std::path::Path, args: Value) -> Answer {
    // As an agent does: the same call again while it is not finished.
    for _ in 0..40 {
        let a = ask(&Place::new(dir), args.clone()).unwrap_or_else(|e| panic!("{e}"));
        if a.facts.get("go_on").is_none() {
            return a;
        }
    }
    panic!("it never ends");
}

#[track_caller]
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

fn px(p: &Pic, x: usize, y: usize) -> [u8; 4] {
    p.get(x as i32, y as i32).unwrap()
}

fn write(dir: &std::path::Path, name: &str, p: &Pic) {
    let to = dir.join(name);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, files::png(p).unwrap()).unwrap();
}

fn read(dir: &std::path::Path, name: &str) -> Pic {
    files::picture(&dir.join(name)).unwrap()
}

/// A hall: the ground, a far wall, and three boards that stand in it 3, 5 and
/// 9 metres away. The eye is 1.6 m above the ground.
fn hall(at: [f64; 3]) -> (Eye, Vec<Flat<'static>>) {
    let eye = Eye { at, to: [at[0] * 0.5, 0.35, 8.0], lens: 420.0 };
    let board = |x: f64, z: f64, wide: f64, tall: f64, c: [f64; 3], seed: u32| Flat {
        corner: [x, 1.6 - tall, z],
        sides: [[wide, 0.0, 0.0], [0.0, tall, 0.0]],
        paint: worn(c, seed, 1.3),
    };
    let mut all = vec![
        Flat {
            corner: [-9.0, 1.6, 0.5],
            sides: [[18.0, 0.0, 0.0], [0.0, 0.0, 13.5]],
            paint: worn([122.0, 104.0, 84.0], 3, 1.1),
        },
        board(-9.0, 14.0, 18.0, 5.0, [150.0, 160.0, 172.0], 11),
    ];
    all.push(board(-1.5, 3.0, 1.0, 1.5, [178.0, 70.0, 56.0], 21));
    all.push(board(0.5, 5.0, 1.3, 1.9, [70.0, 118.0, 74.0], 31));
    all.push(board(-1.2, 9.0, 2.0, 2.4, [84.0, 84.0, 150.0], 41));
    (eye, all)
}

const SIZE: [usize; 2] = [480, 336];

/// The middle of each board as seen, and how far along the view it lies.
fn seen(eye: &Eye) -> Vec<([f64; 2], f64)> {
    let far = |x: [f64; 3]| {
        let d: [f64; 3] = std::array::from_fn(|k| x[k] - eye.at[k]);
        let z: [f64; 3] = std::array::from_fn(|k| eye.to[k] - eye.at[k]);
        stage::dot(d, z) / stage::dot(z, z).sqrt()
    };
    [[-1.0, 0.85, 3.0], [1.15, 0.65, 5.0], [-0.2, 0.4, 9.0], [5.5, -1.5, 14.0], [0.2, 1.6, 4.0]]
        .map(|x| (eye.see(x, SIZE).map(|v| v + 0.5), far(x)))
        .to_vec()
}

#[test]
fn distances_in_a_known_hall_come_out_in_metres() {
    let dir = stage::folder("depth-hall");
    stage::film(dir.path(), "hall", 1, SIZE, &|_| hall([0.0, 0.0, 0.0]), &|_, _| {});
    let all = seen(&hall([0.0, 0.0, 0.0]).0);
    let places: Vec<f64> = all.iter().flat_map(|p| p.0).collect();
    // Two of them are told; the others have to come out.
    let known: Vec<f64> =
        [0, 2].iter().flat_map(|i| [all[*i].0[0], all[*i].0[1], all[*i].1]).collect();
    let args =
        json!({ "files": ["hall/0001.png"], "places": places, "known": known, "save": "near.png" });
    let a = run(dir.path(), args);
    let said = a.facts["places"].as_array().unwrap();
    let near: Vec<f64> = said.iter().map(|p| number(&p["near"])).collect();
    assert!(
        near[0] > near[4] && near[4] > near[1] && near[1] > near[2] && near[2] > near[3],
        "{near:?}"
    );
    for (p, (_, far)) in said.iter().zip(&all).take(3) {
        let off = number(&p["metres"]) / far - 1.0;
        assert!(off.abs() < 0.2, "{} for {far}", p["metres"]);
    }
    assert_eq!(a.shown.len(), 1);
    // The saved map: near is white, and its steps lie on the board's edges.
    let map = read(dir.path(), "near.png");
    assert_eq!([map.w, map.h], SIZE);
    let eye = hall([0.0, 0.0, 0.0]).0;
    let [left, right] = [-1.5, -0.5].map(|x| eye.see([x, 0.6, 3.0], SIZE));
    let row = left[1].round() as usize;
    let light = |x: f64| f64::from(px(&map, x.round() as usize, row)[0]);
    let inside = light((left[0] + right[0]) / 2.0);
    for (edge, out) in [(left[0], -1.0), (right[0], 1.0)] {
        assert!(inside - light(edge + 5.0 * out) > 25.0, "{inside} {}", light(edge + 5.0 * out));
        assert!((inside - light(edge - 5.0 * out)).abs() < 12.0);
    }
}

#[test]
fn a_film_is_calmer_than_its_frames_and_can_be_blurred() {
    let dir = stage::folder("depth-film");
    // Six steps to the right, then another place: a cut.
    let at = |t: f64| {
        if t < 5.5 { hall([t * 0.05, 0.0, 0.0]) } else { hall([-2.5, -0.4, 1.4]) }
    };
    stage::film(dir.path(), "walk", 8, SIZE, &at, &|_, _| {});
    let first = seen(&at(0.0).0);
    let focus = first[1].0;
    let args = json!({
        "files": ["walk"], "save": "near", "bits": 16, "make": "blur", "focus": focus, "strength": 9, "out": "soft",
    });
    let a = run(dir.path(), args);
    assert_eq!(a.facts["shots_begin_at"], json!([1, 7]));
    let of = |k: &str| {
        let v = &a.facts["change_from_frame_to_frame"][k];
        v.as_str().and_then(|s| s.split(' ').next()?.parse::<f64>().ok()).unwrap()
    };
    assert!(of("as_written") < 0.6 * of("as_guessed"), "{}", a.facts["change_from_frame_to_frame"]);
    for i in 1..=8 {
        let map = image::open(dir.path().join(format!("near/{i:04}.png"))).unwrap();
        assert_eq!(map.color(), image::ColorType::L16);
        assert!(dir.path().join(format!("soft/{i:04}.png")).is_file());
    }
    // In focus nothing changes; the wall behind becomes soft.
    let (sharp, soft) = (read(dir.path(), "walk/0001.png"), read(dir.path(), "soft/0001.png"));
    let rough = |p: &Pic, [x, y]: [f64; 2]| {
        let (x, y) = (x as usize, y as usize);
        let mut sum = 0;
        for b in y - 9..y + 9 {
            for a in x - 9..x + 9 {
                sum += u32::from(px(p, a, b)[1].abs_diff(px(p, a + 1, b)[1]));
            }
        }
        f64::from(sum)
    };
    assert!(rough(&soft, focus) > 0.9 * rough(&sharp, focus));
    assert!(rough(&soft, first[3].0) < 0.6 * rough(&sharp, first[3].0));
}

/// A board in front of a wall, and its map: the board is wholly near.
fn board(dir: &std::path::Path) -> Pic {
    let (w, h) = (240usize, 160usize);
    let on = |x: usize, y: usize| (80..150).contains(&x) && (50..120).contains(&y);
    let mut p = Pic::new(w, h);
    let mut map = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let v = if (x / 10 + y / 10) % 2 == 0 { 60 } else { 200 };
            p.px[i] = if on(x, y) { [v, 90, 40, 255] } else { [40, 90, v, 255] };
            map.px[i] = if on(x, y) { [255, 255, 255, 255] } else { [51, 51, 51, 255] };
        }
    }
    // One bright point on the wall.
    p.px[20 * w + 200] = [255, 255, 255, 255];
    write(dir, "board.png", &p);
    write(dir, "map.png", &map);
    p
}

#[test]
fn a_map_of_another_program_blurs_as_a_lens_does() {
    let dir = stage::folder("depth-lens");
    let p = board(dir.path());
    let place = [[115.0, 85.0], [20.0, 20.0]];
    let args = json!({
        "files": ["board.png"], "depth": "map.png", "places": place.concat(), "make": "blur", "focus": place[0], "strength": 10, "out": "soft.png",
    });
    let a = run(dir.path(), args.clone());
    assert_eq!(number(&a.facts["places"][0]["near"]), 100.0);
    assert_eq!(number(&a.facts["places"][1]["near"]), 20.0);
    let soft = read(dir.path(), "soft.png");
    // The board stays as it was, up to its edge.
    for (x, y) in [(115, 85), (83, 53), (146, 116)] {
        let (a, b) = (px(&soft, x, y), px(&p, x, y));
        assert!((0..3).all(|k| a[k].abs_diff(b[k]) < 12), "{x} {y}: {a:?} {b:?}");
    }
    // The squares behind it are 0.788 · 10 pixels out of focus: a square ten
    // pixels wide nearly melts into the next.
    let blues: Vec<u8> = (15..60).map(|x| px(&soft, x, 135)[2]).collect();
    let (lo, hi) = (blues.iter().min().unwrap(), blues.iter().max().unwrap());
    assert!(hi - lo < 60, "{lo} to {hi}, before 60 to 200");
    // Far is white in this one: now the board is the farthest.
    let mut args = args;
    args["far_is_white"] = true.into();
    args["replace"] = true.into();
    let a = run(dir.path(), args);
    assert_eq!(number(&a.facts["places"][0]["near"]), 0.0);
    assert_eq!(number(&a.facts["places"][1]["near"]), 80.0);
}

#[test]
fn haze_layers_and_a_move_keep_to_the_map() {
    let dir = stage::folder("depth-made");
    let p = board(dir.path());
    let ask = |more: Value| {
        let mut args = json!({ "files": ["board.png"], "depth": "map.png" });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run(dir.path(), args)
    };
    // The farthest place is hidden to 80 %, a nearer one less.
    ask(json!({ "make": "haze", "strength": 80, "colour": "#ffffff", "out": "haze.png" }));
    let haze = read(dir.path(), "haze.png");
    let hidden = |x: usize, y: usize| {
        let (a, b) = (px(&haze, x, y), px(&p, x, y));
        f64::from(a[1] - b[1]) / f64::from(255 - b[1])
    };
    let clear = |near: f64| 1.0 - 0.2f64.powf(0.08 / (near + 0.08));
    assert!((hidden(115, 85) - clear(1.0)).abs() < 0.01, "{}", hidden(115, 85));
    assert!((hidden(20, 20) - clear(0.2)).abs() < 0.01, "{}", hidden(20, 20));

    // Two layers: laid on each other they are the picture again, and behind
    // the board the wall goes on.
    let a = ask(json!({ "make": "layers", "parts": 2, "out": "parts" }));
    assert_eq!(a.facts["made"], json!(["parts/1-near.png", "parts/2-far.png"]));
    let (near, far) = (read(dir.path(), "parts/1-near.png"), read(dir.path(), "parts/2-far.png"));
    assert_eq!(px(&near, 115, 85)[3], 255);
    assert_eq!(px(&near, 20, 20)[3], 0);
    let hole = px(&far, 115, 85);
    assert!(hole[3] == 255 && hole[0].abs_diff(40) < 12, "the wall behind the board: {hole:?}");
    let mut whole = far;
    whole.lay(&near, [0, 0], 1.0, bhippi_draw::pic::Blend::Normal);
    let off = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap();
    let off: Vec<u8> = whole.px.iter().zip(&p.px).map(off).filter(|v| *v > 3).collect();
    // A few where the corners of four squares meet on the board's edge.
    assert!(off.len() < 40 && off.iter().all(|v| *v < 20), "{off:?}");

    // Two things to be careful about: neither hides the other.
    let a = ask(json!({ "make": "layers", "parts": 2, "known": [115, 85, 2.0] }));
    let careful = a.facts["careful"].as_str().unwrap();
    assert!(careful.contains("a second one") && careful.contains("work for roto."), "{careful}");

    // The camera goes right, the wall stays: the board goes left by 5 % of
    // the width for the whole range, so 0.8 of that against the wall.
    let args =
        json!({ "make": "move", "focus": [20, 20], "go": [5, 0, 0], "count": 3, "out": "move" });
    ask(args);
    let edge = |name: &str| {
        let p = read(dir.path(), name);
        // The board has hardly any blue.
        (60..170).find(|x| px(&p, *x, 85)[2] == 40 && px(&p, *x + 1, 85)[2] == 40)
    };
    let [a, b] = ["move/0001.png", "move/0003.png"].map(|n| edge(n).unwrap() as f64);
    assert!((a - b - 0.8 * 0.05 * 240.0).abs() < 1.6, "from {a} to {b}");
}

#[test]
fn mistakes_are_explained_before_any_work() {
    let dir = stage::folder("depth-wrong");
    board(dir.path());
    let code = |place: &Place, args: Value| match ask(place, args.clone()) {
        Ok(a) => panic!("{args} was taken: {:?}", a.facts),
        Err(e) => e.code,
    };
    let here = Place::new(dir.path());
    let plan = Place { look_only: true, ..here.clone() };
    let begun = std::time::Instant::now();
    assert_eq!(code(&plan, json!({ "files": ["board.png"], "save": "near.png" })), "plan_mode");
    assert_eq!(code(&here, json!({ "files": ["board.png"], "save": "map.png" })), "file_exists");
    assert_eq!(code(&here, json!({ "files": ["board.png"], "depth": "board.png" })), "bad_value");
    assert_eq!(code(&here, json!({ "files": ["board.png"], "make": "blur" })), "bad_value");
    // The map is written with `save`; `out` is for what is made with it.
    assert_eq!(code(&here, json!({ "files": ["board.png"], "out": "near.png" })), "bad_value");
    assert!(begun.elapsed().as_secs() < 5);
    let map = json!({ "files": ["board.png"], "depth": "map.png" });
    let with = |k: &str, v: Value| {
        let mut m = map.clone();
        m[k] = v;
        code(&here, m)
    };
    assert_eq!(with("make", "blur".into()), "bad_value", "no focus");
    assert_eq!(with("places", json!([500, 10])), "bad_value");
    assert_eq!(with("bits", 12.into()), "bad_value");
    assert_eq!(with("known", json!([115, 85])), "bad_value", "no distance");
    // Looking alone works in Plan mode.
    let a = ask(&plan, map).unwrap();
    assert_eq!(a.shown.len(), 1);
}
