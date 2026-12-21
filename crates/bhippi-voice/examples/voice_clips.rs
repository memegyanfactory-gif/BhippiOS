//! Before/after clips and latency numbers for the voice cleanup, from one
//! made-up scene: Bhippi reads a reply on open speakers in a room with a
//! fan; someone types, a door knocks, a bag is rustled, then the user says
//! "Wait, stop".
//!
//! `cargo run -p bhippi-voice --release --example voice_clips -- <folder>`
//!
//! Writes (16 kHz WAV):
//! - `mic.wav`: what the mic hears (echo + fan + typing + knock + user),
//!   the old path's input as it was;
//! - `mic-cleaned.wav`: the same after echo cancellation and noise
//!   suppression, what listening and speech recognition get now;
//! - `heard-before.wav` / `heard-after.wav`: Bhippi's reply as the user
//!   hears it, cut where each version interrupted it.
//!
//! Prints when each version interrupted, the echo and noise reduction, the
//! cleanup's cost per frame and the end-of-turn pauses. Voices come from
//! Windows speech synthesis (synthetic speech: no recording of anyone).

use std::time::Instant;

use bhippi_voice::conversation::{
    DEFAULT_GAP_MS, DEFAULT_UNFINISHED_GAP_MS, EchoGuard, EchoPath, Envelope,
};
use bhippi_voice::dsp::test_signals::{clicks, echo_of, noise, rms_db, vowel};
use bhippi_voice::dsp::{Cleanup, is_voiced};
use bhippi_voice::vad::{Vad, VadConfig, db_from_rms, rms};

const RATE: usize = 16_000;
const FRAME: usize = 320;

fn speech(text: &str, fallback_f0: f32, seconds: f32) -> Vec<f32> {
    let made = bhippi_voice::tts::synthesize(text)
        .ok()
        .and_then(|wav| bhippi_voice::wav::decode(&wav))
        .map(|d| bhippi_voice::resample::to_16k_mono(&d.samples, d.rate, d.channels));
    let mut s = made.unwrap_or_else(|| vowel((seconds * RATE as f32) as usize, 0.3, fallback_f0));
    // Bring it to a normal speaking level (−18 dBFS).
    let gain = 10f32.powf((-18. - rms_db(&s)) / 20.);
    s.iter_mut().for_each(|v| *v *= gain);
    s
}

/// Raises the pitch (and pace) by `factor`, so the user's voice is not
/// Bhippi's.
fn pitched(s: &[f32], factor: f32) -> Vec<f32> {
    let n = (s.len() as f32 / factor) as usize;
    (0..n)
        .map(|i| {
            let x = i as f32 * factor;
            let j = x as usize;
            let t = x - j as f32;
            let a = s.get(j).copied().unwrap_or(0.);
            let b = s.get(j + 1).copied().unwrap_or(a);
            a + (b - a) * t
        })
        .collect()
}

fn add(into: &mut [f32], what: &[f32], at: usize, gain: f32) {
    for (i, v) in what.iter().enumerate() {
        if let Some(slot) = into.get_mut(at + i) {
            *slot += gain * v;
        }
    }
}

/// Runs the barge-in guard over the scene; the time it interrupted, in
/// seconds. `clean`: the new path (cleanup and the voice check).
fn interrupted_at(
    mic: &[f32],
    reply: &[f32],
    clean: bool,
    fan: f32,
) -> (Option<f32>, Vec<f32>, f64) {
    let mut guard = EchoGuard::default();
    let mut envelope = Envelope::new(120);
    let mut vad = Vad::new(VadConfig::default());
    let mut cleanup = Cleanup::default();
    // As in the app, the room was heard before Bhippi answered: two
    // seconds of it set the noise floor (and the noise suppressor).
    for room in noise(2 * RATE, fan, 99).as_chunks::<FRAME>().0.iter() {
        let f = if clean { cleanup.process(room, &[]) } else { room.to_vec() };
        vad.push(&f);
    }
    let mut out = Vec::with_capacity(mic.len());
    let mut cost = 0f64;
    let mut at = None;
    for (n, (m, r)) in
        mic.as_chunks::<FRAME>().0.iter().zip(reply.as_chunks::<FRAME>().0.iter()).enumerate()
    {
        let start = Instant::now();
        let frame = if clean { cleanup.process(m, r) } else { m.to_vec() };
        let voiced = !clean || is_voiced(&frame);
        cost += start.elapsed().as_secs_f64();
        let db = db_from_rms(rms(&frame));
        vad.push(&frame);
        let play = envelope.push(Some(db_from_rms(rms(r))).filter(|d| *d > -60.));
        if at.is_none() && guard.frame(db, vad.noise_floor_db(), play, EchoPath::Open, voiced) {
            at = Some((n + 1) as f32 * FRAME as f32 / RATE as f32);
        }
        out.extend(frame);
    }
    let frames = (mic.len() / FRAME) as f64;
    (at, out, cost / frames * 1e6)
}

fn heard(reply: &[f32], cut: Option<f32>) -> Vec<f32> {
    let end = cut.map_or(reply.len(), |s| ((s * RATE as f32) as usize).min(reply.len()));
    let fade = 150 * RATE / 1000;
    let mut out = reply[..end].to_vec();
    let len = out.len();
    for (i, v) in out.iter_mut().enumerate().skip(len.saturating_sub(fade)) {
        *v *= (len - i) as f32 / fade as f32;
    }
    out
}

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| "voice-clips".into());
    std::fs::create_dir_all(&folder).expect("make the folder");
    let reply_text = "Sure. I looked at the export code, and the last row goes missing because the \
        page is cut before the filter runs. I moved the cut after the filter, added a test with \
        an odd number of rows, and all the export tests pass now. Do you want me to look at the \
        double file read next?";
    let mut reply = speech(reply_text, 180., 12.);
    reply.resize(reply.len().max(12 * RATE), 0.);
    let total = reply.len();
    let user = pitched(&speech("Wait, stop. Open the browser instead.", 120., 2.), 1.18);
    let user_at = 7 * RATE;

    scene(&folder, "quiet", 0.001, &reply, &user, user_at, total);
    scene(&folder, "noisy", 0.012, &reply, &user, user_at, total);
    println!(
        "end of turn after a finished sentence: 1600 ms before, {DEFAULT_GAP_MS} ms after \
         (unfinished words: 2500 -> {DEFAULT_UNFINISHED_GAP_MS} ms)"
    );
    let synth = Instant::now();
    let ok = bhippi_voice::tts::synthesize("Sure, I can do that.").is_ok();
    println!(
        "first spoken sentence, Windows voice: {} ms ({})",
        synth.elapsed().as_millis(),
        if ok { "synthesised" } else { "no voice available" }
    );
}

fn scene(
    folder: &str,
    tag: &str,
    fan: f32,
    reply: &[f32],
    user: &[f32],
    user_at: usize,
    total: usize,
) {
    // The mic: the reply's echo (60 ms late, −10 dB, reflections), a fan,
    // typing from 2.0 to 3.6 s, two knocks at 4.6 s, then the user.
    let mut mic = echo_of(reply, 960, 0.32);
    add(&mut mic, &noise(total, fan, 11), 0, 1.);
    add(&mut mic, &clicks(26_000, 0.5, 5), 2 * RATE, 1.);
    let knock = clicks(4_000, 0.9, 21);
    add(&mut mic, &knock, 4 * RATE + RATE * 6 / 10, 1.);
    // A bag rustled (or a chair dragged) for 0.8 s from 5.2 s: loud and
    // long, but no voice.
    let wobble = noise(800, 1., 31);
    let rustle: Vec<f32> = noise(12_800, 0.15, 23)
        .iter()
        .enumerate()
        .map(|(i, v)| v * (0.6 + 0.4 * wobble[i / 16]).abs())
        .collect();
    add(&mut mic, &rustle, 5 * RATE + RATE / 5, 1.);
    add(&mut mic, user, user_at, 1.);

    let (before_at, _, before_cost) = interrupted_at(&mic, reply, false, fan);
    let (after_at, cleaned, after_cost) = interrupted_at(&mic, reply, true, fan);

    let write = |name: &str, s: &[f32]| {
        let folder = &folder;
        let path = std::path::Path::new(&folder).join(name);
        std::fs::write(&path, bhippi_voice::wav::encode(s, RATE as u32)).expect("write");
    };
    write(&format!("{tag}-mic.wav"), &mic);
    write(&format!("{tag}-mic-cleaned.wav"), &cleaned);
    write(&format!("{tag}-heard-before.wav"), &heard(reply, before_at));
    write(&format!("{tag}-heard-after.wav"), &heard(reply, after_at));

    // Levels: echo alone (5.0–6.9 s, after the knocks), fan alone after
    // the reply ended, the user's words.
    let span =
        |s: &[f32], a: f32, b: f32| rms_db(&s[(a * 16_000.) as usize..(b * 16_000.) as usize]);
    let user_end = (user_at + user.len()) as f32 / RATE as f32;
    let show = |t: Option<f32>| t.map_or("never".to_string(), |t| format!("{t:.2} s"));
    println!("\n== {tag} room (fan at {:.0} dBFS) ==", rms_db(&noise(16_000, fan, 1)));
    println!(
        "scene: typing 2.00–3.62 s, knocks 4.60 s, a bag rustled 5.20–6.00 s, the user speaks at 7.00 s"
    );
    println!("interrupted, before: {}", show(before_at));
    println!("interrupted, after:  {}", show(after_at));
    println!(
        "echo while Bhippi talks (6.1–6.9 s): {:.1} dB -> {:.1} dB",
        span(&mic, 6.1, 6.9),
        span(&cleaned, 6.1, 6.9)
    );
    println!(
        "the user's words ({:.2}–{:.2} s): {:.1} dB -> {:.1} dB",
        user_at as f32 / RATE as f32,
        user_end,
        span(&mic, 7.0, user_end),
        span(&cleaned, 7.0, user_end)
    );
    let quiet = (total as f32 / RATE as f32) - 0.6;
    println!(
        "room noise with nothing else ({quiet:.1}–end): {:.1} dB -> {:.1} dB",
        span(&mic, quiet, quiet + 0.5),
        span(&cleaned, quiet, quiet + 0.5)
    );
    println!(
        "cost per 20 ms frame: {before_cost:.0} µs before, {after_cost:.0} µs after ({:.1}% of a core)",
        after_cost / 20_000. * 100.
    );
}
