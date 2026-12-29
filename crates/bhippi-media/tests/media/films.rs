//! Media tools plan M45: a drawing becomes a film with its sound. What was
//! written is read back with FFmpeg alone.

use std::path::Path;
use std::process::Stdio;

use bhippi_draw::DrawDoc;
use bhippi_media::{Answer, Place, Problem, call, clip, film};
use serde_json::{Value, json};

use super::sound::{Dir, both, laugh};

const RATE: usize = 44_100;

/// Half a second of a tone, 440 Hz at half level.
fn tone(dir: &Path) {
    let n = RATE / 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + n as u32 * 2).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend((n as u32 * 2).to_le_bytes());
    let one = |i: usize| (i as f64 / RATE as f64 * 440.0 * std::f64::consts::TAU).sin();
    out.extend((0..n).flat_map(|i| ((one(i) * 16_000.0) as i16).to_le_bytes()));
    std::fs::write(dir.join("tone.wav"), out).unwrap();
}

fn read(dir: &Path, file: &str, how: &[&str]) -> Vec<u8> {
    let mut cmd = clip::ffmpeg();
    cmd.current_dir(dir).args(["-i", file]).args(how).arg("-");
    let out = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// Where the film is not silent: from and to, in seconds, and how loud.
fn heard(dir: &Path, file: &str) -> [f64; 3] {
    let raw = read(dir, file, &["-ac", "2", "-ar", "48000", "-f", "f32le"]);
    let v = raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
    let v: Vec<f32> = v.step_by(2).collect();
    let loud = |s: &f32| s.abs() > 0.1;
    let at = |i: usize| i as f64 / 48_000.0;
    let (from, to) = (v.iter().position(loud).unwrap(), v.iter().rposition(loud).unwrap());
    [at(from), at(to), f64::from(v.iter().fold(0f32, |m, s| m.max(s.abs())))]
}

#[test]
fn a_drawing_becomes_a_film_with_its_sound() {
    if clip::ffmpeg().arg("-version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let place = Place::new(dir.path());
    tone(dir.path());
    // An odd size, and see-through beside the box.
    let doc = DrawDoc::from_text(
        "canvas size=[121, 81] kind=vector\nlayer_add name=box\n\
         rect at=[10, 20] size=[20, 40] color=#c83220\npart layer=box joint=[20, 40]\n\
         frame_add count=47 copy=0\npose layer=box by=[0, 0] frame=0\npose layer=box by=[80, 0] frame=47\n\
         clip name=go from=0 to=47 fps=24",
        None,
    )
    .unwrap();
    let write = |name: &str, scale: f32, at: f64| {
        film::of_drawing(&doc, &place, name, false, scale, Some(("tone.wav", at)))
    };
    let (file, facts) = write("go.mp4", 2.0, 0.75).unwrap();
    assert_eq!(file, "go.mp4");
    assert_eq!(
        facts,
        json!({ "file": "go.mp4", "size": [242, 162], "frames": 48, "fps": 24, "seconds": 2,
                "sound": { "file": "tone.wav", "from": 0.75, "to": 1.25 } })
    );
    let (w, h) = (242, 162);
    // The colours as a player shows them, who goes by BT.709.
    let as_seen = "scale=in_color_matrix=bt709:in_range=tv,format=rgb24";
    let px = read(dir.path(), "go.mp4", &["-vf", as_seen, "-f", "rawvideo"]);
    assert_eq!(px.len(), w * h * 3 * 48);
    let near = |f: usize, [x, y]: [usize; 2], want: [u8; 3]| {
        let at = ((f * h + y) * w + x) * 3;
        let got = &px[at..at + 3];
        let off = got.iter().zip(want).map(|(a, b)| a.abs_diff(b)).max().unwrap();
        assert!(off <= 5, "frame {f} at {x}, {y}: {got:?} and not {want:?}");
    };
    for f in [0, 23, 47] {
        let x = 2 * (20 + 80 * f / 47);
        near(f, [x, 80], [200, 50, 32]);
        near(f, [x - 28, 80], [255; 3]);
        near(f, [x, 8], [255; 3]);
    }
    let mut cmd = clip::ffmpeg();
    cmd.current_dir(dir.path()).args(["-loglevel", "info", "-i", "go.mp4"]);
    let out = cmd.stderr(Stdio::piped()).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(said.contains("yuv420p(tv, bt709, progressive)"), "{said}");
    let [from, to, high] = heard(dir.path(), "go.mp4");
    assert!((from - 0.75).abs() < 0.004 && (to - 1.25).abs() < 0.004, "{from} {to}");
    assert!((high - 0.488).abs() < 0.04, "{high}");

    // Cut off where the film ends, without a click; begun before it starts.
    let (_, facts) = write("late.mov", 1.0, 1.8).unwrap();
    assert_eq!(
        facts["sound"],
        json!({ "file": "tone.wav", "from": 1.8, "to": 2, "left_out_at_the_end": 0.3 })
    );
    let raw = read(dir.path(), "late.mov", &["-f", "rawvideo", "-pix_fmt", "rgb24"]);
    assert_eq!(raw.len(), 122 * 82 * 3 * 48, "even sides, and as long as the drawing");
    let [from, to, _] = heard(dir.path(), "late.mov");
    assert!((from - 1.8).abs() < 0.004 && (1.96..2.01).contains(&to), "{from} {to}");
    let (_, facts) = write("early.mp4", 1.0, -0.3).unwrap();
    assert_eq!(facts["sound"], json!({ "file": "tone.wav", "from": 0, "to": 0.2 }));
    let [from, to, _] = heard(dir.path(), "early.mp4");
    assert!(from < 0.004 && (to - 0.2).abs() < 0.004, "{from} {to}");

    // Nothing of it would be heard; nothing is written then.
    for at in [2.0, -0.5] {
        assert_eq!(write("none.mp4", 1.0, at).unwrap_err().code, "bad_value");
    }
    assert!(!dir.path().join("none.mp4").exists());
    // Without a sound, and as single pictures.
    let (_, facts) = film::of_drawing(&doc, &place, "still.mp4", false, 1.0, None).unwrap();
    assert!(facts.get("sound").is_none());
}

/// A face in a film: the mouth is open by these amounts, the head goes up
/// and down, and `along` pixels to the right in each frame.
fn face(d: &Dir, name: &str, open: &[f64], along: f64) {
    let row = |v: Vec<String>| v.join(", ");
    let text = format!(
        "canvas size=[320, 240] kind=vector\nlayer_add name=face\n\
         rect at=[-40, -40] size=[400, 330] color=#ffe3cf\n\
         path d=\"M 60 0 L 120 0 L 90 60 Z\" color=#262a3f\n\
         path d=\"M 156 92 L 172 116 L 150 118 Z\" color=#e2b294 stroke=#8a5a44 width=2\nlayer_add name=mouth\n\
         path d=\"M 130 150 C 140 154 180 154 190 150 C 180 156 140 156 130 150 Z\" color=#7d1f33 stroke=#1b1626 width=3\n\
         layer_add name=wide\n\
         path d=\"M 130 146 C 140 154 180 154 190 146 C 188 200 132 200 130 146 Z\" color=#7d1f33 stroke=#1b1626 width=3\n\
         part layer=face joint=[160, 200]\npart layer=mouth joint=[160, 150] on=face\n\
         frame_add count={} copy=0\nmorph layer=mouth to=wide amounts=[{}] step=1\n\
         poses layer=face by=[{}] step=1\nclip name=go from=0 to={} fps=24",
        open.len() - 1,
        row(open.iter().map(|v| format!("{v:.2}")).collect()),
        row((0..open.len()).map(|i| format!("{}, {}", i as f64 * along, (i * 5) % 9)).collect()),
        open.len() - 1,
    );
    let doc = DrawDoc::from_text(&text, None).unwrap();
    let place = Place::new(d.0.path());
    film::of_drawing(&doc, &place, name, true, 1.0, Some(("laugh.wav", 0.0))).unwrap();
}

/// What the AI of the plan's M44 had to work out itself, twice: whether the
/// mouth goes with the sound in the finished film.
#[test]
fn a_mouth_is_held_against_the_voice_of_its_film() {
    if clip::ffmpeg().arg("-version").output().is_err() {
        return;
    }
    let d = Dir::new("lips");
    let at = [0.35, 0.6, 0.85, 1.3, 1.55];
    d.put("laugh.wav", &both(&laugh(2.0, &at, 240.0, 0.8)));
    let said = d.look(json!({ "file": "laugh.wav", "view": "pitch", "fps": 24 }));
    let open: Vec<f64> = said.facts["mouth"]["open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(open.len(), 48);
    let ask = |args: Value| -> Result<Answer, Problem> {
        let mut args = args;
        args["view"] = "lips".into();
        call("motion_look", &args, &Place::new(d.0.path())).unwrap()
    };
    let area = json!([110, 125, 100, 80]);
    for late in [0usize, 3] {
        let row: Vec<f64> =
            (0..48).map(|i: usize| i.checked_sub(late).map_or(0.0, |i| open[i])).collect();
        // The second one walks across the picture, and its nose is followed.
        let along = if late == 0 { 0.0 } else { 1.7 };
        face(&d, "face.mp4", &row, along);
        let mut args = json!({ "files": ["face.mp4"], "area": area });
        if along > 0.0 {
            args["track"] = json!([140, 84, 40, 40]);
        }
        let a = ask(args).unwrap();
        assert!(a.facts.get("lost_in_frames").is_none(), "{:?}", a.facts);
        let m = &a.facts["mouth"];
        assert_eq!(m["opens_on"], "5 of 5 syllables", "{late}: {m}");
        assert!(m["alike"].as_f64().unwrap() > 0.95, "{late}: {m}");
        let ms: Vec<f64> =
            m["all"].as_array().unwrap().iter().map(|s| s[3].as_f64().unwrap()).collect();
        for v in &ms {
            assert!((v - late as f64 * 41.7).abs() < 30.0, "{late}: {ms:?}");
        }
        for (s, want) in m["all"].as_array().unwrap().iter().zip(at) {
            assert!((s[0].as_f64().unwrap() - want).abs() < 0.03, "{late}: {s} and not {want}");
        }
        let comes = m["comes"].as_str().unwrap();
        let word = if late == 0 { "with the voice" } else { "after the voice" };
        assert!(comes.contains(word), "{comes}");
        for quiet in ["does_not_open_at_seconds", "open_without_a_voice_in_frames"] {
            assert!(m.get(quiet).is_none(), "{late}: {m}");
        }
        assert_eq!(a.shown.len(), 1);
    }

    // One syllable is missed, and the mouth moves where nothing is heard.
    let mut row = open.clone();
    row[11..18].fill(0.0);
    row[43..47].fill(0.9);
    face(&d, "face.mp4", &row, 0.0);
    let a = ask(json!({ "files": ["face.mp4"], "area": area, "save": "seen.png" })).unwrap();
    let m = &a.facts["mouth"];
    assert_eq!(m["opens_on"], "4 of 5 syllables", "{m}");
    assert_eq!(m["does_not_open_at_seconds"].as_array().unwrap().len(), 1, "{m}");
    assert_eq!(m["open_without_a_voice_in_frames"], "44-47", "{m}");
    assert!(d.0.path().join("seen.png").exists());
    // A part of it: the same seconds and frame numbers as in the whole.
    let a = ask(json!({ "files": ["face.mp4"], "area": area, "from": 1.1, "to": 1.8 })).unwrap();
    let m = &a.facts["mouth"];
    assert_eq!(m["opens_on"], "2 of 2 syllables", "{m}");
    assert!((m["all"][0][0].as_f64().unwrap() - 1.3).abs() < 0.03, "{m}");
    assert!((31..=33).contains(&m["all"][0][1].as_i64().unwrap()), "{m}");

    // Nothing opens there; and what it cannot do is said.
    let a = ask(json!({ "files": ["face.mp4"], "area": [220, 20, 60, 40] })).unwrap();
    assert!(a.facts["note"].as_str().unwrap().starts_with("Nothing opens"), "{:?}", a.facts);
    for (args, place) in [
        (json!({ "files": ["face.mp4"] }), "area"),
        (json!({ "files": ["seen.png"], "area": area }), "files"),
        (json!({ "files": ["face.mp4"], "area": area, "with": ["face.mp4"] }), "with"),
        (json!({ "files": ["face.mp4"], "area": area, "track": [300, 84, 40, 40] }), "track"),
        (json!({ "files": ["face.mp4"], "area": area, "from": 0.0, "to": 0.2 }), "sound"),
    ] {
        let p = ask(args).unwrap_err();
        assert!(p.code == "bad_value" && p.message.contains(&format!(".{place}:")), "{p}");
    }
}
