//! The templates through the real player (engine plan G2.23, G2.27, G2.29):
//! each template's own tests pass through the gate (with the no-input
//! control), runs are deterministic, and cold start stays in budget.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_engine::control::{Command, Event, Mode};
use bhippi_game::{PlayerHost, PlayerOptions};

fn player() -> PlayerOptions {
    let mut o = PlayerOptions::new(env!("CARGO_BIN_EXE_bhippi-player"), Mode::Headless);
    o.load_limit = None;
    o
}

fn project(key: &str) -> PathBuf {
    // Its own folder per call: tests run in parallel and several use the same template.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("bhippi-tpl-{key}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    bhippi_game::templates::create(&d, key).unwrap();
    d
}

/// The template's tests, run as the gate runs them.
#[test]
fn every_template_passes_its_own_tests_with_the_no_input_control() {
    for t in &bhippi_game::templates::ALL {
        let d = project(t.key);
        let file = t.files.iter().find(|(f, _)| f.starts_with("tests/")).map(|(f, _)| *f).unwrap();
        let v = bhippi_game::gate::verdict(&player(), &d, "T", file, None);
        assert!(v.passed, "{}: {}", t.key, v.reason);
        assert_eq!(v.passes_without_input, Some(false), "{}: the test needs its input", t.key);
        std::fs::remove_dir_all(&d).ok();
    }
}

/// Steps a project `frames` with one held action; the final state hash.
fn hash_after(dir: &std::path::Path, seed: u64, frames: u64, action: Option<(&str, f32)>) -> u64 {
    let mut h = PlayerHost::spawn(player()).unwrap();
    let _ = h.request(
        Command::Load { project: dir.to_path_buf(), seed: Some(seed) },
        Duration::from_secs(30),
    );
    if let Some((a, v)) = action {
        h.send(Command::Input { action: a.into(), value: v }).unwrap();
    }
    h.send(Command::Step { frames }).unwrap();
    let hash = loop {
        match h.recv(Duration::from_secs(120)).expect("an answer") {
            Event::State { hash, .. } => break hash,
            Event::Error { error } => panic!("{}: {}", error.code, error.message),
            _ => {}
        }
    };
    h.quit();
    hash
}

/// B5: the same seed and input give the same state, every run.
#[test]
fn runs_are_deterministic() {
    for (key, action) in [
        ("runner", ("move_x", 1.0)),
        ("physics-puzzle", ("move_x", 1.0)),
        ("platformer", ("jump", 1.0)),
        ("top-down", ("move_y", 1.0)),
    ] {
        let d = project(key);
        let a = hash_after(&d, 7, 240, Some(action));
        let b = hash_after(&d, 7, 240, Some(action));
        assert_eq!(a, b, "{key}: same seed, same input, same state");
        std::fs::remove_dir_all(&d).ok();
    }
    // The runner places blocks with Math.random: another seed, another game.
    let d = project("runner");
    assert_ne!(hash_after(&d, 7, 600, None), hash_after(&d, 8, 600, None));
    std::fs::remove_dir_all(&d).ok();
}

/// B13: the player starts and has the project loaded in under a second.
#[test]
fn cold_start_is_under_a_second() {
    let d = project("runner");
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        let mut h = PlayerHost::spawn(player()).unwrap();
        h.send(Command::Load { project: d.clone(), seed: Some(1) }).unwrap();
        loop {
            match h.recv(Duration::from_secs(30)).expect("an answer") {
                Event::Loaded { .. } => break,
                Event::Error { error } => panic!("{}: {}", error.code, error.message),
                _ => {}
            }
        }
        let took = started.elapsed();
        h.quit();
        best = best.min(took);
    }
    eprintln!("player cold start (best of 3): {:.0} ms", best.as_secs_f64() * 1000.0);
    assert!(best < Duration::from_secs(1), "cold start {best:?} (budget 1 s)");
    std::fs::remove_dir_all(&d).ok();
}
