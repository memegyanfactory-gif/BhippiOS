//! Media tools plan M20, M21, M34: what is said of a sound and drawn of it,
//! against sounds whose every tone, note and fault is known.

use std::f64::consts::TAU;

use bhippi_draw::Pic;
use bhippi_media::{Answer, Place, Problem, call};
use serde_json::{Value, json};

const RATE: u32 = 44_100;

pub(super) struct Dir(pub(super) tempfile::TempDir);

impl Dir {
    pub(super) fn new(name: &str) -> Self {
        Self(super::stage::folder(name))
    }
    pub(super) fn put(&self, name: &str, v: &[[f32; 2]]) {
        let mut out = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
        out.extend(RATE.to_le_bytes());
        out.extend((RATE * 4).to_le_bytes());
        out.extend(b"\x04\0\x10\0data");
        out.extend((v.len() as u32 * 4).to_le_bytes());
        out.extend(
            v.iter().flatten().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()),
        );
        let size = (out.len() as u32 - 8).to_le_bytes();
        out[4..8].copy_from_slice(&size);
        std::fs::write(self.0.path().join(name), out).unwrap();
    }
    fn ask(&self, args: &Value, look_only: bool) -> Result<Answer, Problem> {
        let place = Place { look_only, ..Place::new(self.0.path()) };
        call("sound_look", args, &place).unwrap()
    }
    pub(super) fn look(&self, args: Value) -> Answer {
        self.ask(&args, false).unwrap_or_else(|e| panic!("{e}"))
    }
}

/// So many samples, each from its second.
fn sound(seconds: f64, of: impl Fn(f64) -> [f64; 2]) -> Vec<[f32; 2]> {
    (0..(seconds * f64::from(RATE)) as usize)
        .map(|i| of(i as f64 / f64::from(RATE)).map(|v| v as f32))
        .collect()
}

fn noise(n: usize, high: f32, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 - 0.5) * 2.0 * high
        })
        .collect()
}

#[track_caller]
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("no number: {v}"))
}

#[track_caller]
fn near(v: &Value, want: f64, by: f64) {
    assert!((number(v) - want).abs() <= by, "{v} for {want}");
}

/// The first and last row of the marks beside each of some equal graphs.
fn marks(p: &Pic, graphs: usize) -> Vec<[usize; 2]> {
    let ground = p.px[p.w * p.h - 1];
    // They stand just right of the graph.
    let x = (p.w - 80..p.w).find(|x| {
        let own: Vec<usize> = (0..p.h).filter(|y| p.px[y * p.w + x] != ground).collect();
        own.len() > 4 && own.windows(2).all(|w| w[1] - w[0] > 1)
    });
    let rows: Vec<usize> =
        (0..p.h).filter(|y| p.px[y * p.w + x.expect("no marks")] != ground).collect();
    rows.chunks_exact(rows.len() / graphs).map(|r| [r[0], r[r.len() - 1]]).collect()
}

/// The brightest row between two rows, in the middle of a graph.
fn brightest(p: &Pic, from: usize, to: usize) -> usize {
    let sum = |y: usize| {
        (400..700)
            .map(|x| p.px[y * p.w + x][..3].iter().map(|c| u32::from(*c)).sum::<u32>())
            .sum::<u32>()
    };
    (from + 1..to).max_by_key(|y| sum(*y)).unwrap()
}

#[test]
fn a_tone_lies_at_its_frequency_in_its_own_channel() {
    let d = Dir::new("two");
    let (left, right) = (1500.0, 5200.0);
    d.put(
        "two.wav",
        &sound(2.0, |t| [0.3 * (TAU * left * t).sin(), 0.3 * (TAU * right * t).sin()]),
    );
    let a = d.look(
        json!({ "file": "two.wav", "view": "frequencies", "channels": "apart", "hz": [0, 8000] }),
    );
    let p = &a.shown[0].pic;
    for ([top, bottom], hz) in marks(p, 2).into_iter().zip([left, right]) {
        // The marks go from 8000 down to 0 Hz.
        let each = 8000.0 / (bottom - top) as f64;
        let found = (bottom - brightest(p, top, bottom)) as f64 * each;
        assert!((found - hz).abs() < 1.6 * each, "{found} for {hz}");
    }
    near(&a.facts["left_right"]["right_louder_by_db"], 0.0, 0.1);
    near(&a.facts["left_right"]["alike_percent"], 0.0, 1.0);

    // The whole, and a part cut out of its middle: the same two tones to the
    // tenth of a hertz, and nothing begins where it was cut.
    for (part, begins) in [(json!({}), 1), (json!({ "from": 0.4, "to": 1.6 }), 0)] {
        let mut args = json!({ "file": "two.wav", "view": "made_of" });
        args.as_object_mut().unwrap().extend(part.as_object().unwrap().clone());
        let one = d.look(args);
        let tones = one.facts["tones"]["strongest"].as_array().unwrap().iter().take(2);
        let tones: Vec<f64> = tones.map(|t| number(&t["hz"])).collect();
        for hz in [left, right] {
            assert!(tones.iter().any(|t| (t - hz).abs() < 0.051), "{part}: {tones:?}");
        }
        // Between two tones a middle is good to about a hundredth.
        near(&one.facts["middle_of_frequencies_hz"], (left + right) / 2.0, 60.0);
        let begin = one.facts.get("something_begins_at").and_then(Value::as_array);
        assert_eq!(begin.map_or(0, Vec::len), begins, "{part}: {begin:?}");
    }
}

#[test]
fn a_short_part_is_measured_as_one_wave() {
    let d = Dir::new("one");
    d.put(
        "a.wav",
        &sound(1.0, |t| [0.5 * (TAU * 440.0 * t).sin() + 0.2 * (TAU * 880.0 * t).sin(); 2]),
    );
    let a = d.look(json!({ "file": "a.wav", "view": "wave", "from": 0.4, "to": 0.42 }));
    near(&a.facts["one_wave"]["ms"], 1000.0 / 440.0, 0.01);
    near(&a.facts["one_wave"]["hz"], 440.0, 1.0);
    assert_eq!(a.facts["one_wave"]["note"], "A4");
    assert_eq!(a.facts["left_right"], "the same");
}

/// A buzzing voice whose pitch goes as `hz` says; 0 is silence.
fn voice(seconds: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    let mut turn = 0.0;
    let mut high = 0.0;
    (0..(seconds * f64::from(RATE)) as usize)
        .map(|i| {
            let f = hz(i as f64 / f64::from(RATE));
            turn += f / f64::from(RATE);
            high += (if f > 0.0 { 1.0 } else { 0.0 } - high) * 0.004;
            ((1..14).map(|k| (TAU * turn * f64::from(k)).sin() / f64::from(k)).sum::<f64>()
                * high
                * 0.2) as f32
        })
        .collect()
}

pub(super) fn both(v: &[f32]) -> Vec<[f32; 2]> {
    v.iter().map(|v| [*v; 2]).collect()
}

#[test]
fn a_pitch_that_glides_is_followed() {
    let d = Dir::new("glide");
    // From 120 to 240 Hz in two seconds.
    d.put("v.wav", &both(&voice(2.0, |t| 120.0 * 2f64.powf(t / 2.0))));
    let a = d.look(json!({ "file": "v.wav", "view": "pitch" }));
    let p = &a.facts["pitch"];
    near(&p["usual_hz"], 120.0 * 2f64.sqrt(), 3.0);
    let row = p["second_and_hz"].as_array().unwrap();
    assert!(row.len() > 20);
    for v in &row[1..row.len() - 1] {
        let want = 120.0 * 2f64.powf(number(&v[0]) / 2.0);
        assert!((number(&v[1]) / want - 1.0).abs() < 0.015, "{v} for {want}");
    }
}

#[test]
fn two_sounds_are_laid_on_each_other() {
    let d = Dir::new("laid");
    let line = |t: f64| {
        if (0.4..1.2).contains(&t) || (1.9..2.6).contains(&t) {
            170.0 + 30.0 * (t * 4.0).sin()
        } else {
            0.0
        }
    };
    let own = voice(3.5, line);
    let rest = noise(own.len(), 0.03, 7);
    let late = (0.25 * f64::from(RATE)) as usize;
    let mix: Vec<f32> = (0..own.len())
        .map(|i| rest[i] + 0.5 * i.checked_sub(late).map_or(0.0, |k| own[k]))
        .collect();
    d.put("own.wav", &both(&own));
    d.put("mix.wav", &both(&mix));
    let a = d.look(json!({ "file": "mix.wav", "voice": "own.wav" }));
    let v = &a.facts["voice"];
    assert_eq!(v["is_in_this_sound"], true);
    near(&v["its_file_begins_at"], 0.25, 0.0002);
    near(&v["laid_in_by_db"], -6.0, 0.1);
    let lines = v["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{v}");
    // In the seconds of the mix.
    near(&lines[0]["from"], 0.65, 0.03);
    near(&lines[1]["to"], 2.85, 0.03);
    assert!(lines.iter().all(|l| l["clear"] == true), "{v}");
    // One line alone, of a part of the mix that begins later.
    d.put(
        "line.wav",
        &both(&own[(1.8 * f64::from(RATE)) as usize..(2.7 * f64::from(RATE)) as usize]),
    );
    let v =
        d.look(json!({ "file": "mix.wav", "voice": "line.wav", "from": 1 })).facts["voice"].clone();
    near(&v["its_file_begins_at"], 2.05, 0.0002);
    assert_eq!(v["lines"].as_array().unwrap().len(), 1, "{v}");
    // A voice that is not in there is measured against all of it.
    d.put("other.wav", &both(&voice(1.0, |t| 260.0 - 60.0 * t)));
    assert_eq!(
        d.look(json!({ "file": "mix.wav", "voice": "other.wav" })).facts["voice"]["is_in_this_sound"],
        false
    );

    // The same six dB quieter and a third of a second later.
    let second: Vec<f32> =
        (0..own.len()).map(|i| 0.5 * i.checked_sub(14_700).map_or(0.0, |k| own[k])).collect();
    d.put("late.wav", &both(&second));
    let w = d.look(json!({ "file": "own.wav", "with": "late.wav" })).facts["with"].clone();
    near(&w["begins_later_by_s"], 0.3333, 0.0005);
    near(&w["same_wave_louder_by_db"], -6.02, 0.03);
    // Loudness is counted in blocks of 0.4 s, one every 0.1 s, so the same
    // words a third of a second later fall into other blocks.
    near(&w["louder_by_lu"], -6.0, 0.6);
    assert!(number(&w["same_wave_percent"]) > 97.0, "{w}");
}

#[test]
fn faults_are_named_and_a_clean_sound_has_none() {
    let d = Dir::new("faults");
    let clean = sound(2.0, |t| {
        [0.4 * (TAU * 330.0 * t).sin() * (t / 0.05).min((2.0 - t) / 0.1).clamp(0.0, 1.0); 2]
    });
    d.put("clean.wav", &clean);
    assert_eq!(d.look(json!({ "file": "clean.wav" })).facts["faults"], "none found");
    let mut bad = clean;
    bad[22_050] = [0.95, 0.95];
    bad[44_100..44_100 + 400].fill([0.0; 2]);
    bad[66_150..66_150 + 4000].iter_mut().for_each(|f| *f = f.map(|v| (v * 4.0).clamp(-1.0, 1.0)));
    d.put("bad.wav", &bad);
    let f = d.look(json!({ "file": "bad.wav" })).facts["faults"].clone();
    assert!(
        f["clicks_at"].as_array().unwrap().iter().any(|t| (number(t) - 0.5).abs() < 0.002),
        "{f}"
    );
    assert!(f["gaps_inside_a_sound"].as_array().unwrap().iter().any(|g| (number(&g["at"]) - 1.0).abs() < 0.003 && (number(&g["ms"]) - 9.0).abs() < 1.5), "{f}");
    assert!(number(&f["clipped_tops"]) > 10.0, "{f}");
}

const BPM: f64 = 104.3;
const FIRST: f64 = 0.7;
/// Where the off-beat lies between two beats.
const OFF: f64 = 0.62;

/// A piece whose notes are known: eight bars without drums, eight with other
/// chords and drums, and the first eight again.
struct Song {
    v: Vec<[f32; 2]>,
    /// Name, begin and end of each bar's chord.
    chords: Vec<(&'static str, f64, f64)>,
    /// The notes of the tune and of the bass.
    tune: Vec<(i32, f64, f64)>,
    bass: Vec<(i32, f64, f64)>,
}

fn song() -> Song {
    let at = |bar: usize, beat: f64| FIRST + (bar as f64 * 4.0 + beat) * 60.0 / BPM;
    let ends = at(24, 0.0) + 0.3;
    let mut s = Song {
        v: vec![[0.0; 2]; (ends * f64::from(RATE)) as usize],
        chords: Vec::new(),
        tune: Vec::new(),
        bass: Vec::new(),
    };
    // The chords by name, root and third.
    const FIRSTS: [(&str, i32, i32); 4] =
        [("Eb", 51, 4), ("Cm", 48, 3), ("Ab", 56, 4), ("Bb", 58, 4)];
    const SECONDS: [(&str, i32, i32); 4] =
        [("Cm", 48, 3), ("Ab", 56, 4), ("Eb", 51, 4), ("Bb", 58, 4)];
    const TUNE: [[i32; 4]; 4] =
        [[75, 77, 79, 75], [72, 75, 79, 77], [80, 79, 77, 75], [77, 74, 70, 74]];
    for bar in 0..24 {
        let second = bar / 8 == 1;
        let (name, root, third) = if second { SECONDS[bar % 4] } else { FIRSTS[bar % 4] };
        let (from, to) = (at(bar, 0.0), at(bar + 1, 0.0));
        s.chords.push((name, from, to));
        for (n, side) in [(root, 0.3), (root + third, 0.7), (root + 7, 0.2)] {
            s.play(n, from, to, 0.05, side, 6);
        }
        let low = root - if root > 55 { 24 } else { 12 };
        for half in 0..2 {
            let (a, b) = (at(bar, f64::from(half) * 2.0), at(bar, f64::from(half) * 2.0 + 1.9));
            s.play(low, a, b, 0.16, 0.5, 5);
            s.bass.push((low, a, b));
        }
        let own = TUNE[if second { (bar + 1) % 4 } else { bar % 4 }];
        for (beat, n) in own.into_iter().enumerate() {
            let (a, b) = (at(bar, beat as f64), at(bar, beat as f64 + 0.95));
            s.play(n, a, b, 0.13, 0.5, 7);
            s.tune.push((n, a, b));
        }
        for beat in 0..4 {
            let t = at(bar, f64::from(beat));
            if second {
                s.drum(t, if beat % 2 == 0 { "low" } else { "bright" });
            }
            s.drum(t, "hat");
            s.drum(t + OFF * 60.0 / BPM, "hat");
        }
    }
    s
}

impl Song {
    fn play(&mut self, note: i32, from: f64, to: f64, high: f64, side: f64, parts: i32) {
        let hz = 440.0 * 2f64.powf(f64::from(note - 69) / 12.0);
        let rate = f64::from(RATE);
        for i in (from * rate) as usize..((to * rate) as usize).min(self.v.len()) {
            let t = i as f64 / rate - from;
            let shape = (t / 0.008).min((to - from - t) / 0.03).clamp(0.0, 1.0) * (-0.5 * t).exp();
            let wave: f64 =
                (1..=parts).map(|k| (TAU * hz * f64::from(k) * t).sin() / f64::from(k)).sum();
            let own = high * shape * wave;
            self.v[i][0] += (own * (1.0 - side) * 2.0) as f32;
            self.v[i][1] += (own * side * 2.0) as f32;
        }
    }
    fn drum(&mut self, at: f64, kind: &str) {
        let first = (at * f64::from(RATE)) as usize;
        let hiss = noise(8000, 1.0, 1 + first as u32);
        let mut last = 0.0;
        for (i, n) in hiss.into_iter().enumerate() {
            let t = i as f64 / f64::from(RATE);
            let own = match kind {
                "low" => {
                    0.5 * (TAU * (52.0 * t + 2.2 * (1.0 - (-t * 40.0).exp()))).sin()
                        * (-t * 14.0).exp()
                }
                "bright" => 0.22 * f64::from(n) * (-t * 22.0).exp(),
                _ => 0.12 * f64::from(n - last) * (-t * 80.0).exp(),
            };
            last = n;
            if let Some(v) = self.v.get_mut(first + i) {
                *v = v.map(|v| v + own as f32);
            }
        }
    }
}

/// The share of the time of known notes in which a line has the same one.
fn alike(known: &[(i32, f64, f64)], got: &Value) -> f64 {
    let got: Vec<(i64, f64, f64)> = got
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["midi"].as_i64().unwrap(), number(&n["from"]), number(&n["to"])))
        .collect();
    let (mut same, mut all) = (0.0, 0.0);
    for (n, a, b) in known {
        for k in 0..20 {
            let t = a + (b - a) * (f64::from(k) + 0.5) / 20.0;
            all += b - a;
            if got.iter().any(|g| g.0 == i64::from(*n) && g.1 <= t && t < g.2) {
                same += b - a;
            }
        }
    }
    same / all
}

#[test]
fn a_piece_is_written_down() {
    let d = Dir::new("piece");
    let s = song();
    d.put("song.wav", &s.v);
    let a = d.look(json!({ "file": "song.wav", "view": "music", "notes": "song.json" }));
    let m = &a.facts["music"];
    near(&m["bpm"], BPM, 0.05);
    near(&m["first_beat"], FIRST, 0.012);
    near(&m["first_bar"], FIRST, 0.012);
    assert_eq!(m["beats_in_a_bar"], 4);
    // The tones on the beat rise more slowly than the hat between: 7 ms.
    near(&m["off_beat"]["at"], OFF, 0.015);
    assert_eq!(m["off_beat"]["feel"], "a shuffle");
    assert_eq!(m["key"]["name"], "Eb major", "{}", m["key"]);
    let parts: Vec<(String, f64)> = m["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap().into(), number(&p["from"])))
        .collect();
    assert_eq!(
        parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(),
        ["A", "B", "A"],
        "{parts:?}"
    );
    let bar = 240.0 / BPM;
    assert!(
        (parts[1].1 - FIRST - 8.0 * bar).abs() < 0.02
            && (parts[2].1 - FIRST - 16.0 * bar).abs() < 0.02,
        "{parts:?}"
    );

    let read: Value =
        serde_json::from_slice(&std::fs::read(d.0.path().join("song.json")).unwrap()).unwrap();
    let beats: Vec<f64> = read["beats"].as_array().unwrap().iter().map(number).collect();
    assert!((94..=97).contains(&beats.len()), "{}", beats.len());
    let off = beats
        .iter()
        .enumerate()
        .map(|(i, t)| (t - FIRST - i as f64 * 60.0 / BPM).abs())
        .fold(0.0, f64::max);
    assert!(off < 0.015, "a beat is {off} s off");
    let chord = |t: f64| {
        read["chords"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| number(&c["from"]) <= t && t < number(&c["to"]))
            .map_or("?", |c| c["name"].as_str().unwrap())
    };
    let wrong: Vec<_> = s
        .chords
        .iter()
        .filter(|c| chord((c.1 + c.2) / 2.0) != c.0)
        .map(|c| (c.0, chord((c.1 + c.2) / 2.0)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    let (tune, bass) = (alike(&s.tune, &read["tune"]), alike(&s.bass, &read["bass"]));
    assert!(tune > 0.95 && bass > 0.95, "tune {tune}, bass {bass}");

    // The same as MIDI: its header, four tracks, and as many bass notes.
    let a = d.look(json!({ "file": "song.wav", "notes": "song.mid", "bpm": 104, "beats": 4 }));
    assert_eq!(a.facts["notes_saved"], "song.mid");
    near(&a.facts["tempo"]["bpm"], BPM, 0.05);
    let midi = std::fs::read(d.0.path().join("song.mid")).unwrap();
    assert_eq!(&midi[..14], b"MThd\0\0\0\x06\0\x01\0\x04\x01\xe0");
    assert_eq!(midi.windows(4).filter(|w| w == b"MTrk").count(), 4);
    assert!(midi.windows(2).any(|w| w == b"Eb"));
}

#[test]
fn what_has_no_beat_gets_no_tempo() {
    let d = Dir::new("hiss");
    d.put("hiss.wav", &both(&noise(8 * RATE as usize, 0.2, 5)));
    let a = d.look(json!({ "file": "hiss.wav" }));
    assert!(!a.facts.contains_key("tempo") && !a.facts.contains_key("key"), "{:?}", a.facts);
    let a = d.look(json!({ "file": "hiss.wav", "view": "music" }));
    assert!(a.facts["music"]["note"].as_str().unwrap().contains("beat"), "{}", a.facts["music"]);
    // Nor a key: its tones lie anywhere.
    assert!(a.facts["music"].get("key").is_none(), "{}", a.facts["music"]);
    assert!(
        a.facts["music"]["key_note"].as_str().unwrap().contains("No key"),
        "{}",
        a.facts["music"]
    );
}

/// A laugh: each "ha" is a breath, then a voice that falls off. `at` is where
/// each one is loudest.
pub(super) fn laugh(seconds: f64, at: &[f64], hz: f64, high: f32) -> Vec<f32> {
    let mut v = voice(seconds, |_| hz);
    let air = noise(v.len(), 1.0, 77);
    for (i, s) in v.iter_mut().enumerate() {
        let t = i as f64 / f64::from(RATE);
        let mut sung = 0.0;
        let mut breath = 0.0;
        for a in at {
            let since = t - a;
            if (-0.02..0.0).contains(&since) {
                sung = 1.0 + since / 0.02;
            } else if (0.0..0.09).contains(&since) {
                sung = (since / 0.09 * std::f64::consts::FRAC_PI_2).cos().powi(2);
            }
            if (-0.05..0.0).contains(&since) {
                breath = 0.02;
            }
        }
        *s = high * (*s * sung as f32 + air[i] * breath);
    }
    v
}

#[test]
fn many_takes_lie_on_one_sheet_with_their_numbers() {
    let d = Dir::new("takes");
    std::fs::create_dir_all(d.0.path().join("takes")).unwrap();
    let row = |from: f64, apart: f64, n: usize| -> Vec<f64> {
        (0..n).map(|i| from + i as f64 * apart).collect()
    };
    let known = [
        ("a", 2.0, row(0.35, 0.17, 8), 240.0, 1.0),
        ("b", 1.6, row(0.1, 0.23, 5), 180.0, 1.0),
        ("c", 2.2, row(0.2, 0.15, 11), 310.0, 0.25),
    ];
    for (name, long, at, hz, high) in &known {
        let mut v = laugh(*long, at, *hz, *high);
        if *name == "a" {
            // A breath before it.
            let air = noise(8000, 0.12, 5);
            v[1000..9000].iter_mut().zip(air).for_each(|(s, n)| *s += n);
        }
        d.put(&format!("takes/{name}.wav"), &both(&v));
    }
    // Four knocks: no voice in them.
    let mut knocks = vec![0f32; 66_150];
    for (k, at) in [8000usize, 20_000, 33_000, 50_000].into_iter().enumerate() {
        for (i, n) in noise(3000, 0.5, 11 + k as u32).into_iter().enumerate() {
            knocks[at + i] = n * (1.0 - i as f32 / 3000.0);
        }
    }
    d.put("takes/d.wav", &both(&knocks));

    let a = d.look(json!({ "file": "takes", "save": "sheet.png" }));
    let all = a.facts["takes"].as_array().unwrap();
    assert_eq!(
        all.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(),
        ["a", "b", "c", "d"]
    );
    for ((name, _, at, hz, _), t) in known.iter().zip(all) {
        assert_eq!(t["syllables"], at.len(), "{name}: {t}");
        for (want, got) in at.iter().zip(t["at"].as_array().unwrap()) {
            near(got, *want, 0.03);
        }
        near(&t["apart_s"]["usual"], at[1] - at[0], 0.011);
        near(&t["pitch"]["usual_hz"], *hz, hz * 0.02);
        let ends = &t["from_to"];
        near(&ends[0], at[0] - 0.02, 0.05);
        near(&ends[1], at[at.len() - 1] + 0.08, 0.05);
    }
    // The breath before the first one is told, and that the others have none.
    near(&all[0]["before"]["loudest_dbfs"], -23.0, 2.5);
    assert!(number(&all[1]["after"]["loudest_dbfs"]) < -60.0);
    near(&all[3]["strokes"], 4.0, 0.0);
    assert!(all[3].get("syllables").is_none() && all[3].get("pitch").is_none(), "{}", all[3]);
    // A quarter as high is twelve decibels less.
    let loud = |k: usize| number(&all[k]["loudness_lufs"]);
    assert!((loud(0) - loud(2) - 12.0).abs() < 3.0, "{} {}", loud(0), loud(2));
    assert_eq!(a.shown.len(), 1);
    assert_eq!(a.shown[0].pic.w, 1200);
    assert!(d.0.path().join("sheet.png").is_file());

    // A list and a pattern say the same; one sound alone is no sheet.
    let args = json!({ "file": "takes/a.wav", "takes": ["takes/b.wav", "takes/c.wav", "takes/a.wav"], "view": "pitch" });
    assert_eq!(d.look(args).facts["takes"].as_array().unwrap().len(), 3);
    assert_eq!(d.look(json!({ "file": "takes/*.wav", "view": "wave" })).facts["takes"][2], all[2]);
    assert!(d.look(json!({ "file": "takes/a.wav" })).facts.get("takes").is_none());

    // Of one voice alone: when each syllable is loudest, begins and ends.
    let a = d.look(json!({ "file": "takes/b.wav", "view": "pitch" }));
    let said = &a.facts["syllables"];
    assert_eq!(said["count"], 5);
    for (v, want) in said["all"].as_array().unwrap().iter().zip(&known[1].2) {
        near(&v[0], *want, 0.03);
        near(&v[1], want - 0.02, 0.03);
        near(&v[2], want + 0.07, 0.03);
        near(&v[3], 0.0, 2.0);
    }
    assert!(!a.facts.contains_key("mouth"));
}

/// A mouth goes with a voice: wide where a syllable is loudest, shut between
/// two of them, whatever the frame rate and the part of the sound.
#[test]
fn a_mouth_opens_on_every_syllable() {
    let d = Dir::new("mouth");
    let at: Vec<f64> = (0..8).map(|i| 0.35 + f64::from(i) * 0.17).collect();
    d.put("laugh.wav", &both(&laugh(2.0, &at, 240.0, 1.0)));
    let mouth = |args: Value| -> Vec<f64> {
        let a = d.look(args);
        a.facts["mouth"]["open"].as_array().unwrap().iter().map(number).collect()
    };
    for fps in [24.0, 12.0, 30.0, 60.0] {
        let all = mouth(json!({ "file": "laugh.wav", "view": "pitch", "fps": fps }));
        assert_eq!(all.len(), (2.0 * fps) as usize, "{all:?}");
        let frame = |t: f64| (t * fps) as usize;
        for (k, t) in at.iter().enumerate() {
            let near = |f: usize| all[f.saturating_sub(1)..(f + 2).min(all.len())].to_vec();
            let widest = near(frame(*t)).into_iter().fold(0.0, f64::max);
            assert!(widest > 0.85, "{fps} a second, syllable {k}: {all:?}");
            if let Some(next) = at.get(k + 1).filter(|_| fps > 12.0) {
                let shut = all[frame(*t)..=frame(*next)].iter().copied().fold(1.0, f64::min);
                assert!(shut < 0.12, "{fps} a second, after {k}: {all:?}");
            }
        }
        // Nothing before the first one and after the last one.
        assert!(all[..frame(0.25)].iter().chain(&all[frame(1.75)..]).all(|v| *v == 0.0));
    }
    // A part counts its frames from its own beginning; every view tells them.
    let whole = mouth(json!({ "file": "laugh.wav", "fps": 24 }));
    let part =
        mouth(json!({ "file": "laugh.wav", "from": 0.5, "to": 1.5, "view": "wave", "fps": 24 }));
    assert_eq!(part.len(), 24);
    let off =
        part[2..22].iter().zip(&whole[14..34]).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(off < 0.35, "{part:?}\n{whole:?}");
    // A long vowel that only fades keeps it open, less and less.
    let v = voice(1.5, |_| 200.0);
    let fades: Vec<f32> = v
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let t = i as f32 / RATE as f32 - 0.2;
            if (0.0..1.0).contains(&t) { s * 10f32.powf(-t * 0.6) } else { 0.0 }
        })
        .collect();
    d.put("fades.wav", &both(&fades));
    let all = mouth(json!({ "file": "fades.wav", "fps": 24 }));
    let sung = &all[6..27];
    assert!(sung.windows(2).all(|w| w[1] <= w[0] + 0.02), "{all:?}");
    assert!(sung[0] > 0.9 && (0.1..0.6).contains(&sung[20]), "{all:?}");
    let wrong = |args: Value| d.ask(&args, false).unwrap_err();
    assert_eq!(wrong(json!({ "file": "laugh.wav", "fps": 0 })).code, "bad_value");
}

#[test]
fn a_sheet_of_takes_takes_no_settings_of_one_sound() {
    let d = Dir::new("mistakes");
    std::fs::create_dir_all(d.0.path().join("takes")).unwrap();
    for name in ["a", "b"] {
        d.put(&format!("takes/{name}.wav"), &both(&laugh(1.0, &[0.3, 0.5], 200.0, 1.0)));
    }

    let wrong = |args: Value| d.ask(&args, false).unwrap_err();
    assert_eq!(wrong(json!({ "file": "takes", "with": "takes/a.wav" })).code, "bad_value");
    assert_eq!(wrong(json!({ "file": "takes", "fps": 24 })).code, "bad_value");
    assert_eq!(wrong(json!({ "file": "takes", "view": "music" })).code, "bad_value");
    assert_eq!(wrong(json!({ "file": "takes/x*.wav" })).code, "no_file");
    for i in 0..25 {
        d.put(&format!("many/{i}.wav").replace('/', "-"), &both(&[0.0; 4410]));
    }
    assert!(wrong(json!({ "file": "many-*.wav" })).message.contains("25"));
}

#[test]
fn moments_are_marked_and_mistakes_explained() {
    let d = Dir::new("moments");
    let v = sound(12.0, |t| {
        [0.3 * (TAU * 220.0 * t).sin() * if t % 3.0 < 2.0 { 1.0 } else { 0.05 }; 2]
    });
    d.put("a.wav", &v);
    let args = json!({ "file": "a.wav", "view": "loudness", "row": 4, "marks": ["1.5 door", "0:05 bell"], "spans": ["6-8 line 2"], "save": "loud.png" });
    let a = d.look(args);
    assert_eq!(a.facts["saved"], "loud.png");
    // Marks are red, spans green; both are there.
    let p = &a.shown[0].pic;
    let has = |f: fn(i32, i32, i32) -> bool| {
        p.px.iter().filter(|c| f(i32::from(c[0]), i32::from(c[1]), i32::from(c[2]))).count()
    };
    assert!(has(|r, g, b| r > 180 && g < 90 && b < 90) > 100);
    assert!(has(|r, g, b| g > 140 && r < 90 && b < 170) > 100);

    let wrong = |args: Value| d.ask(&args, false).unwrap_err();
    assert!(wrong(json!({ "file": "a.wav", "marks": ["door 1.5"] })).message.contains("door 1.5"));
    assert!(wrong(json!({ "file": "a.wav", "from": 20 })).message.contains("12 seconds"));
    assert!(wrong(json!({ "file": "a.wav", "from": 5, "to": 4 })).to_string().contains("to"));
    assert!(wrong(json!({ "file": "none.wav" })).to_string().contains("none.wav"));

    // In Plan mode it looks and writes nothing.
    for (key, name) in [("save", "x.png"), ("notes", "x.mid")] {
        let e = d.ask(&json!({ "file": "a.wav", key: name }), true).unwrap_err();
        assert_eq!(e.code, "plan_mode");
        assert!(!d.0.path().join(name).exists());
    }
    assert!(d.ask(&json!({ "file": "a.wav" }), true).is_ok());
}
