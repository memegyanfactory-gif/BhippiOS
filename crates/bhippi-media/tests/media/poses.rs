//! Media tools plan M19: a posed figure stands where it is told, in the
//! perspective of the picture, and comes as one ordinary picture per frame.

use std::path::Path;

use bhippi_draw::Pic;
use bhippi_media::{Answer, Place, Problem, call, files};
use serde_json::{Value, json};

fn run(dir: &Path, args: Value) -> Result<Answer, Problem> {
    call("pose_guide", &args, &Place::new(dir)).unwrap()
}

/// The box of all that is not the ground.
fn bounds(p: &Pic, ground: [u8; 4]) -> [usize; 4] {
    let mut b = [usize::MAX, usize::MAX, 0, 0];
    for (i, c) in p.px.iter().enumerate() {
        if (0..3).any(|k| c[k].abs_diff(ground[k]) > 60) {
            let (x, y) = (i % p.w, i / p.w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
    }
    b
}

#[test]
fn a_walk_is_24_ordinary_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let args =
        json!({ "action": "walk", "view": "three_quarter", "size": [320, 448], "folder": "walk" });
    let r = run(dir.path(), args.clone()).unwrap();
    assert_eq!(r.shown.len(), 1, "one sheet to check");
    assert_eq!(r.facts["frames"], 24);
    assert_eq!(
        r.facts["foot_on_the_ground"],
        "both 1, left 2-11, both 12-13, right 14-23, both 24"
    );
    assert_eq!(
        (&r.facts["first"], &r.facts["last"]),
        (&json!("walk/walk-01.png"), &json!("walk/walk-24.png"))
    );
    let list: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("walk/poses.json")).unwrap())
            .unwrap();
    let frames = list["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 24);
    let mut before = None;
    for f in frames {
        let p = files::picture(&dir.path().join(f["file"].as_str().unwrap())).unwrap();
        assert_eq!((p.w, p.h), (320, 448));
        // The joints of the list lie on the figure of the picture.
        for (name, at) in f["joints"].as_object().unwrap() {
            let at = [at[0].as_f64().unwrap() as i32, at[1].as_f64().unwrap() as i32];
            let c = p.get(at[0], at[1]).unwrap();
            assert!(c[..3] != [236, 236, 236], "{name} of frame {} is beside it", f["frame"]);
        }
        assert!(before.as_ref() != Some(&p.px), "each frame is another pose");
        before = Some(p.px);
    }
    // Its own frames are written again, one that was changed since is not.
    run(dir.path(), args.clone()).unwrap();
    let changed = dir.path().join("walk/walk-07.png");
    std::fs::write(&changed, b"mine").unwrap();
    assert_eq!(run(dir.path(), args.clone()).unwrap_err().code, "file_exists");
    assert_eq!(std::fs::read(&changed).unwrap(), b"mine");
    let mut again = args;
    again["replace"] = json!(true);
    run(dir.path(), again).unwrap();
    assert!(files::picture(&changed).is_ok());
}

#[test]
fn it_stands_where_it_is_told() {
    let dir = tempfile::tempdir().unwrap();
    for (x, ground, tall) in [(200.0, 520.0, 400.0), (430.0, 600.0, 250.0)] {
        for view in ["side", "front", "back"] {
            let args = json!({ "view": view, "size": [640, 640], "stand": [x, ground, tall], "floor": "none", "folder": "out" });
            let r = run(dir.path(), args).unwrap();
            assert!(!r.facts.contains_key("leaves_the_picture_in_frames"));
            let p = files::picture(&dir.path().join("out/stand-01.png")).unwrap();
            let [l, t, r, b] = bounds(&p, [236, 236, 236, 255]).map(|v| v as f64);
            assert!((b - ground).abs() <= tall * 0.02 + 1.0, "{view}: feet at {b}, not {ground}");
            assert!((b - t - tall).abs() <= tall * 0.03, "{view}: {} tall, not {tall}", b - t);
            assert!(
                ((l + r) / 2.0 - x).abs() < tall * 0.08,
                "{view}: at {}, not {x}",
                (l + r) / 2.0
            );
        }
    }
}

/// With the eye line of a picture, two figures of one height have their eyes
/// on it wherever they stand, as people in a photo taken at eye height have.
#[test]
fn the_eye_line_sets_the_perspective() {
    let dir = tempfile::tempdir().unwrap();
    for (ground, tall) in [(700.0, 430.0), (480.0, 193.5)] {
        // The eyes are .9 of the height up: at this eye line for both.
        let horizon = ground - tall * 0.9;
        let args = json!({ "size": [800, 800], "stand": [400, ground, tall], "horizon": horizon, "folder": "out", "view": "front" });
        run(dir.path(), args).unwrap();
        let list: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("out/poses.json")).unwrap())
                .unwrap();
        let head = list["frames"][0]["joints"]["head"][1].as_f64().unwrap();
        assert!((head - horizon).abs() < tall * 0.04, "{head} {horizon}");
    }
    let e = run(dir.path(), json!({ "horizon": 200, "above": 30 })).unwrap_err();
    assert!(e.message.contains("above"), "{e}");
}

#[test]
fn left_and_right_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let shot = |args: Value| {
        run(dir.path(), args).unwrap();
        files::picture(&dir.path().join("out/stand-01.png")).unwrap()
    };
    let middle = |p: &Pic, of: fn(&[u8; 4]) -> bool| {
        let (sum, n) =
            p.px.iter()
                .enumerate()
                .filter(|(_, c)| of(c))
                .fold((0, 0), |a, (i, _)| (a.0 + i % p.w, a.1 + 1));
        sum as f64 / f64::from(n)
    };
    let blue = |c: &[u8; 4]| c[2] > c[0].saturating_add(60);
    let orange = |c: &[u8; 4]| c[0] > c[2].saturating_add(60);
    let pose = json!(["arm_out=80"]);
    let p = shot(json!({ "poses": pose, "view": "front", "size": [300, 300], "folder": "out" }));
    assert!(
        middle(&p, blue) > middle(&p, orange) + 40.0,
        "facing us, its left hand is on our right"
    );
    let p = shot(json!({ "poses": pose, "view": "back", "size": [300, 300], "folder": "out" }));
    assert!(middle(&p, blue) < middle(&p, orange) - 40.0);
    // Points of a pose picture have the colours pose control expects.
    let p = shot(
        json!({ "poses": pose, "view": "front", "style": "openpose", "size": [512, 512], "folder": "out" }),
    );
    let list: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("out/poses.json")).unwrap()).unwrap();
    for (joint, color) in [("right_wrist", [170, 255, 0]), ("left_wrist", [0, 255, 0])] {
        let at = &list["frames"][0]["joints"][joint];
        let c = p.get(at[0].as_f64().unwrap() as i32, at[1].as_f64().unwrap() as i32).unwrap();
        let near = (0..3).all(|k| c[k].abs_diff(color[k]) < 110);
        assert!(near && c != [0, 0, 0, 255], "{joint}: {c:?}");
    }
}
