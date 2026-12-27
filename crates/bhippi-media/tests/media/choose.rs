//! Media tools plan M20: the agent's own version is kept when it is at least
//! as good as the proposed one, and the proposed one when it is not.

use std::path::Path;

use bhippi_draw::Pic;
use bhippi_media::canvas::resized;
use bhippi_media::{Answer, Place, Problem, call, files};
use serde_json::{Value, json};

fn tool(dir: &Path, name: &str, args: Value) -> Result<Answer, Problem> {
    call(name, &args, &Place::new(dir)).unwrap()
}

fn poses(dir: &Path, folder: &str, args: Value) {
    let mut all = json!({ "size": [256, 384], "folder": folder, "floor": "none", "frames": 8 });
    all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
    tool(dir, "pose_guide", all).unwrap();
}

/// As a picture maker would: other colours, a painted ground, and all of it a
/// little larger and beside its place.
fn painted(dir: &Path, from: &str, to: &str, by: [f64; 2], times: f64) {
    let p = files::picture(&dir.join(from)).unwrap();
    let (w, h) = (p.w as f64, p.h as f64);
    let big = resized(&p, [0.0, 0.0, w, h], (w * times) as usize, (h * times) as usize);
    let mut out = Pic::new(p.w, p.h);
    for (i, c) in out.px.iter_mut().enumerate() {
        let (x, y) = ((i % p.w) as f64, (i / p.w) as f64);
        let ground = 90.0
            + 30.0 * (x * 0.05).sin() * (y * 0.04).cos()
            + if y > h * 0.7 { 25.0 } else { 0.0 };
        *c = [ground as u8, (ground * 1.1) as u8, (ground * 1.3) as u8, 255];
        let at = [
            ((x - w / 2.0) - by[0] + big.w as f64 / 2.0) as i32,
            ((y - h / 2.0) - by[1] + big.h as f64 / 2.0) as i32,
        ];
        if let Some(q) =
            big.get(at[0], at[1]).filter(|q| q[0].abs_diff(236) > 24 || q[2].abs_diff(236) > 24)
        {
            *c = [230 - q[0] / 3, 180 - q[1] / 4, 120 - q[2] / 4, 255];
        }
    }
    std::fs::write(dir.join(to), files::png(&out).unwrap()).unwrap();
}

#[test]
fn the_better_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();
    poses(at, "walk", json!({ "action": "walk" }));
    let reference = "walk/walk-03.png";
    // The same pose painted, and another pose painted.
    painted(at, reference, "good.png", [9.0, -6.0], 1.05);
    painted(at, "walk/walk-05.png", "wrong.png", [0.0, 0.0], 1.0);
    let ask = |own: &[&str], ours: Option<&str>| {
        let mut a = json!({ "own": own, "reference": reference });
        if let Some(o) = ours {
            a["ours"] = json!(o);
        }
        tool(at, "picture_choose", a).unwrap()
    };
    let r = ask(&["good.png"], Some("wrong.png"));
    assert_eq!(
        (&r.facts["keep"], &r.facts["kept_is"]),
        (&json!("good.png"), &json!("own")),
        "{:#?}",
        r.facts
    );
    // It is found where it was put, and as large as it was made.
    let one = &r.facts["versions"][0];
    let n = |v: &Value| v.as_f64().unwrap();
    assert!(
        (n(&one["moved_px"][0]) - 9.0).abs() < 1.5 && (n(&one["moved_px"][1]) + 6.0).abs() < 1.5,
        "{one}"
    );
    assert!((n(&one["size_times"]) - 1.05).abs() < 0.012, "{one}");
    assert!(n(&one["points"]) > 85.0, "{one}");
    assert!(n(&r.facts["versions"][1]["points"]) < 70.0, "{}", r.facts["versions"][1]);
    let r = ask(&["wrong.png"], Some("good.png"));
    assert_eq!((&r.facts["keep"], &r.facts["kept_is"]), (&json!("good.png"), &json!("ours")));
    // As good is good enough.
    let r = ask(&["wrong.png", "good.png"], Some("good.png"));
    assert_eq!(r.facts["kept_is"], "own");
    assert_eq!(r.shown.len(), 1);
}

#[test]
fn rows_are_judged_frame_by_frame() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();
    poses(at, "walk", json!({ "action": "walk" }));
    poses(at, "own", json!({ "action": "walk", "style": "gray" }));
    poses(at, "ours", json!({ "action": "walk", "body": "slim" }));
    let own = |i: usize| at.join(format!("own/walk-{i:02}.png"));
    let ask = |ours: &str| {
        tool(at, "picture_choose", json!({ "own": ["own"], "ours": ours, "reference": "walk" }))
            .unwrap()
    };
    let r = ask("ours");
    assert_eq!(r.facts["kept_is"], "own", "{:#?}", r.facts);
    // The reference itself always matches; then yours only has to be close.
    let r = ask("walk");
    assert_eq!(r.facts["kept_is"], "own", "{:#?}", r.facts);
    assert!(r.facts["why"].as_str().unwrap().contains("the reference itself"));
    // Two frames show other poses: the row is no longer kept.
    std::fs::copy(own(1), own(3)).unwrap();
    std::fs::copy(own(1), own(7)).unwrap();
    let r = ask("ours");
    assert_eq!(r.facts["kept_is"], "ours", "{:#?}", r.facts);
    let worst = r.facts["versions"][0]["worst_frames_and_points"].as_array().unwrap();
    let mut worst: Vec<i64> = worst.iter().take(2).map(|w| w[0].as_i64().unwrap()).collect();
    worst.sort_unstable();
    assert_eq!(worst, [3, 7]);
}

#[test]
fn without_a_reference_the_eye_decides() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();
    poses(at, "walk", json!({ "action": "walk" }));
    let r = tool(at, "picture_choose", json!({ "own": ["walk/walk-01.png", "walk/walk-02.png"] }))
        .unwrap();
    assert!(r.facts["keep"].as_str().unwrap().starts_with("Decide by eye"));
    assert!(r.facts["versions"][0].get("points").is_none());
    std::fs::write(at.join("plain.png"), files::png(&Pic::new(64, 64)).unwrap()).unwrap();
    let e = tool(
        at,
        "picture_choose",
        json!({ "own": ["walk/walk-01.png"], "reference": "plain.png" }),
    );
    assert_eq!(e.unwrap_err().code, "bad_value");
}
