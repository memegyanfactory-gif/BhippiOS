//! Media tools plan M1, M2: a row of frames on one sheet, and how it moves as
//! numbers that agree with how it was made.

use std::path::Path;

use bhippi_draw::Pic;
use bhippi_media::{Answer, Place, Problem, call, files};
use serde_json::{Value, json};

fn run(dir: &Path, args: Value) -> Result<Answer, Problem> {
    call("motion_look", &args, &Place::new(dir)).unwrap()
}

/// A painted ground, seen from a place and a size, with a round thing on it.
fn scene(from: [f64; 2], zoom: f64, thing: [f64; 2], grain: u32) -> Pic {
    let (w, h) = (320usize, 200usize);
    let mut p = Pic::new(w, h);
    let mut dice = grain.wrapping_mul(2_654_435_761) | 1;
    for (i, c) in p.px.iter_mut().enumerate() {
        let at = [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];
        let (x, y) = ((at[0] - 160.0) / zoom + from[0], (at[1] - 100.0) / zoom + from[1]);
        let v = (x * 0.11).sin() * (y * 0.13).cos()
            + (x * 0.047 + y * 0.071).sin()
            + (x * 0.21 - y * 0.17).sin() * 0.5;
        dice ^= dice << 13;
        dice ^= dice >> 17;
        dice ^= dice << 5;
        let g = f64::from(dice % 7) - 3.0;
        let far = ((at[0] - thing[0]).powi(2) + (at[1] - thing[1]).powi(2)).sqrt();
        let round = (14.5 - far).clamp(0.0, 1.0);
        let stripe = if (at[1] - thing[1]).abs() < 4.0 { 60.0 } else { 235.0 };
        let ground = 128.0 + v * 38.0;
        *c = [0.9, 1.0, 1.1]
            .map(|k| ((ground * (1.0 - round) + stripe * round) * k + g).clamp(0.0, 255.0) as u8)
            .to_vec()[..]
            .try_into()
            .map(|c: [u8; 3]| [c[0], c[1], c[2], 255])
            .unwrap();
    }
    p
}

fn save(dir: &Path, name: &str, frames: &[Pic]) {
    std::fs::create_dir_all(dir.join(name)).unwrap();
    for (i, p) in frames.iter().enumerate() {
        std::fs::write(
            dir.join(name).join(format!("{name}-{}.png", i + 1)),
            files::png(p).unwrap(),
        )
        .unwrap();
    }
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

#[test]
fn a_still_ground_and_a_moving_thing_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    // It moves 6.5 across and 1.5 up each frame, leaps before frame 8, and
    // frame 11 is the same as frame 10.
    let mut at = [40.0, 150.0];
    let mut truth = Vec::new();
    let mut frames: Vec<Pic> = Vec::new();
    for i in 0..14u32 {
        if i > 0 && i != 10 {
            let by = if i == 7 { 34.0 } else { 6.5 };
            at = [at[0] + by, at[1] - 1.5];
        }
        truth.push(at);
        let same = frames.last().cloned();
        frames.push(if i == 10 { same.unwrap() } else { scene([0.0; 2], 1.0, at, i) });
    }
    save(dir.path(), "ball", &frames);
    let args = json!({ "files": ["ball"], "frames": 14, "track": [24, 134, 32, 32] });
    let r = run(dir.path(), args).unwrap();
    assert_eq!(r.facts["frames"], 14);
    assert_eq!(r.facts["camera"], "stands still");
    assert_eq!(r.facts["jumps_at_frames"], json!([8]));
    assert_eq!(r.facts["same_as_the_frame_before"], "11");
    assert!(
        r.facts["loop_seam"].as_str().unwrap().contains("does not loop")
            || r.facts["loop_seam"].as_str().unwrap().contains("jump")
    );
    let way = r.facts["followed_frame_x_y"].as_array().unwrap();
    assert_eq!(way.len(), 14);
    for (f, t) in way.iter().zip(&truth) {
        let off = [number(&f[1]) - t[0], number(&f[2]) - t[1]];
        assert!(off.iter().all(|o| o.abs() < 0.6), "{f} should be {t:?}");
    }
    assert_eq!(r.facts["largest_step"]["to_frame"], 8);
    // What moves lies in one box round the way of the thing.
    let r = run(dir.path(), json!({ "files": ["ball/*.png"], "view": "motion" })).unwrap();
    assert!(number(&r.facts["stands_still_percent"]) > 60.0, "{}", r.facts["stands_still_percent"]);
    let boxes: Vec<Vec<f64>> = serde_json::from_value(r.facts["moving_boxes"].clone()).unwrap();
    assert_eq!(boxes.len(), 2, "before the leap and after it: {boxes:?}");
    for (x, t) in [(0, &truth[0]), (1, &truth[13])] {
        let b = boxes
            .iter()
            .min_by(|a, b| if x == 0 { a[0].total_cmp(&b[0]) } else { b[0].total_cmp(&a[0]) })
            .unwrap();
        assert!(
            b[0] < t[0] && b[0] + b[2] > t[0] && b[1] < t[1] && b[1] + b[3] > t[1],
            "{b:?} {t:?}"
        );
        assert!(b[1] > t[1] - 60.0 && b[3] < 70.0, "{b:?}");
    }
    let r = run(
        dir.path(),
        json!({ "files": ["ball"], "view": "onion", "from": 3, "to": 9, "frames": 4 }),
    )
    .unwrap();
    assert!(r.shown[0].caption.starts_with("Frames 3, 5, 7, 9"), "{}", r.shown[0].caption);
}

#[test]
fn a_moving_camera_is_measured() {
    let dir = tempfile::tempdir().unwrap();
    // The camera goes right and down, so the ground goes left and up.
    let pan: Vec<Pic> = (0..10u32)
        .map(|i| scene([f64::from(i) * 3.3, f64::from(i) * 1.2], 1.0, [160.0, 100.0], i))
        .collect();
    save(dir.path(), "pan", &pan);
    let r = run(dir.path(), json!({ "files": ["pan"] })).unwrap();
    let by = &r.facts["camera"]["ground_moves_px"];
    assert!((number(&by[0]) + 29.7).abs() < 1.0 && (number(&by[1]) + 10.8).abs() < 1.0, "{by}");
    assert!(number(&r.facts["camera"]["unsteady_px"]) < 0.5);
    assert!(number(&r.facts["camera"]["grows_percent"]).abs() < 0.5);
    // Going closer: everything grows from the middle.
    let push: Vec<Pic> =
        (0..10i32).map(|i| scene([0.0; 2], 1.015f64.powi(i), [160.0, 100.0], i as u32)).collect();
    save(dir.path(), "push", &push);
    let r = run(dir.path(), json!({ "files": ["push"] })).unwrap();
    let grown = number(&r.facts["camera"]["grows_percent"]);
    assert!((grown - 14.3).abs() < 1.5, "{grown}");
    // A cut is a cut, not a movement.
    let mut cut = pan;
    cut.truncate(5);
    cut.extend((0..5u32).map(|i| scene([900.0, 700.0 + f64::from(i) * 2.0], 0.4, [40.0, 40.0], i)));
    save(dir.path(), "cut", &cut);
    let r = run(dir.path(), json!({ "files": ["cut"] })).unwrap();
    assert_eq!(r.facts["cuts_at_frames"], json!([6]), "{:?}", r.facts);
}

#[test]
fn a_video_is_read_as_its_frames() {
    if bhippi_media::clip::ffmpeg().arg("-version").status().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let frames: Vec<Pic> =
        (0..12u32).map(|i| scene([0.0; 2], 1.0, [40.0 + f64::from(i) * 8.0, 100.0], 1)).collect();
    save(dir.path(), "row", &frames);
    let mut make = bhippi_media::clip::ffmpeg();
    make.current_dir(dir.path()).args(["-framerate", "12", "-i", "row/row-%d.png"]);
    make.args(["-c:v", "mpeg4", "-q:v", "2", "-threads", "1", "row.mp4"]);
    assert!(make.status().unwrap().success());
    let r =
        run(dir.path(), json!({ "files": ["row.mp4"], "track": [24, 84, 32, 32], "frames": 12 }))
            .unwrap();
    assert_eq!((&r.facts["fps"], &r.facts["frames"]), (&json!(12), &json!(12)));
    assert_eq!(r.facts["size"], json!([320, 200]));
    let last = &r.facts["followed_frame_x_y"][11];
    assert!(
        (number(&last[1]) - 128.0).abs() < 1.0 && (number(&last[2]) - 100.0).abs() < 1.0,
        "{last}"
    );
    // A part of it, beside the pictures it was made from.
    let part = json!({ "files": ["row.mp4"], "from": 0.5, "to": 1.0, "with": ["row"] });
    let r = run(dir.path(), part).unwrap();
    assert!(r.shown[0].caption.contains("second row"));
    assert!(number(&r.facts["usual_change_percent"]) > 0.0);
    // Something that only calls itself a video is refused, not opened.
    std::fs::write(dir.path().join("list.mp4"), "ffconcat version 1.0\nfile 'row.mp4'\n").unwrap();
    assert_eq!(run(dir.path(), json!({ "files": ["list.mp4"] })).unwrap_err().code, "bad_video");
}

/// The mean of a picture's square, moved up or down by so many levels.
fn lifted(p: &mut Pic, [x, y]: [usize; 2], size: usize, by: i32) {
    for b in y - size / 2..y + size / 2 {
        for a in x - size / 2..x + size / 2 {
            let c = &mut p.px[b * p.w + a];
            (0..3).for_each(|k| c[k] = (i32::from(c[k]) + by).clamp(0, 255) as u8);
        }
    }
}

#[test]
fn flicker_is_found_where_it_is_and_movement_is_none() {
    let dir = tempfile::tempdir().unwrap();
    // The camera goes along and nearer, and a ball passes: nothing flickers.
    let frame = |i: usize| {
        let t = i as f64;
        scene([t * 2.3, t * 0.8], 1.0 + t * 0.004, [60.0 + t * 9.0, 110.0], i as u32 + 1)
    };
    let calm: Vec<Pic> = (0..9).map(frame).collect();
    save(dir.path(), "calm", &calm);
    let look = |name: &str| run(dir.path(), json!({ "files": [name], "view": "flicker" })).unwrap();
    let a = look("calm");
    assert_eq!(a.facts["frames"], "1 to 9");
    let (mean, worst) = (number(&a.facts["flicker_mean"]), number(&a.facts["flicker_worst"]));
    assert!(mean < 1.0 && worst < 5.0, "grain of two levels is all there is: {:?}", a.facts);
    assert_eq!(a.shown.len(), 1);

    // One place is lighter in one frame, another one darker in the sixth.
    let mut wild = calm;
    lifted(&mut wild[3], [250, 60], 30, 16);
    lifted(&mut wild[5], [80, 150], 30, -10);
    save(dir.path(), "wild", &wild);
    let a = look("wild");
    let all = a.facts["worst_places"].as_array().unwrap();
    for (place, [frame, x, y, by]) in
        all.iter().zip([[4.0, 250.0, 60.0, 16.0], [6.0, 80.0, 150.0, 10.0]])
    {
        assert_eq!(number(&place["frame"]), frame, "{all:?}");
        assert!(
            (number(&place["x"]) - x).abs() < 14.0 && (number(&place["y"]) - y).abs() < 14.0,
            "{all:?}"
        );
        assert!((number(&place["levels"]) - by).abs() < 3.0, "{all:?}");
    }
    assert!(number(&a.facts["half_of_all_places_under"]) < 1.0);

    // Only a part of the clip, and what this view does not take.
    let part =
        json!({ "files": ["wild"], "view": "flicker", "from": 7, "to": 9, "save": "heat.png" });
    let a = run(dir.path(), part).unwrap();
    assert!(number(&a.facts["flicker_worst"]) < 5.0);
    assert!(dir.path().join("heat.png").is_file());
    let code = |args: Value| run(dir.path(), args).unwrap_err().code;
    assert_eq!(code(json!({ "files": ["wild"], "view": "flicker", "to": 2 })), "too_short");
    assert_eq!(
        code(json!({ "files": ["wild"], "view": "flicker", "save": "heat.txt" })),
        "bad_name"
    );
    for (k, v) in
        [("with", json!("calm")), ("track", json!([1, 2, 30, 30])), ("area", json!([0, 0, 50, 50]))]
    {
        assert_eq!(code(json!({ "files": ["wild"], "view": "flicker", k: v })), "bad_value", "{k}");
    }
}

#[test]
fn wrong_requests_are_told_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), "one", &[scene([0.0; 2], 1.0, [50.0, 50.0], 1)]);
    let code = |args: Value| run(dir.path(), args).unwrap_err().code;
    assert_eq!(code(json!({ "files": ["none"] })), "no_file");
    assert_eq!(code(json!({ "files": ["one"], "track": [1, 2] })), "bad_value");
    assert_eq!(code(json!({ "files": ["one"], "track": [310, 2, 40, 40] })), "bad_value");
    // One picture is a sheet of one.
    let r = run(dir.path(), json!({ "files": ["one"] })).unwrap();
    assert_eq!((r.shown.len(), &r.facts["frames"]), (1, &json!(1)));
}
