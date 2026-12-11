use super::*;
use crate::world::Transform;

fn source(sound: &str) -> AudioSource {
    AudioSource { sound: sound.into(), ..Default::default() }
}

fn at(world: &mut World, pos: [f32; 3]) -> Entity {
    let e = world.spawn();
    world.insert(e, Transform { translation: pos, ..Default::default() });
    e
}

#[test]
fn attenuation_is_full_near_and_silent_far() {
    assert_eq!(attenuation(0.5, 1.0, 30.0), 1.0);
    assert_eq!(attenuation(1.0, 1.0, 30.0), 1.0);
    assert_eq!(attenuation(30.0, 1.0, 30.0), 0.0);
    let mut last = 1.0;
    for d in 2..30 {
        let g = attenuation(d as f32, 1.0, 30.0);
        assert!(g < last && g > 0.0, "falls with distance at {d}");
        last = g;
    }
}

#[test]
fn spatial_sources_pan_toward_their_side() {
    let s = AudioSource { spatial: true, ..source("a.ogg") };
    let listener = Some(([0.0; 3], [0.0, 0.0, 0.0, 1.0]));
    assert!(mix_for(&s, [5.0, 0.0, 0.0], listener).pan > 0.99, "right");
    assert!(mix_for(&s, [-5.0, 0.0, 0.0], listener).pan < -0.99, "left");
    assert!(mix_for(&s, [0.0, 0.0, -5.0], listener).pan.abs() < 1e-5, "ahead");
    // Turned 180° about Y, the right-hand sound is now on the left.
    let turned = Some(([0.0; 3], [0.0, 1.0, 0.0, 0.0]));
    assert!(mix_for(&s, [5.0, 0.0, 0.0], turned).pan < -0.99);
    // Non-spatial sources ignore position.
    assert_eq!(mix_for(&source("a.ogg"), [100.0, 0.0, 0.0], listener), Mix { gain: 1.0, pan: 0.0 });
}

#[test]
fn sources_start_follow_and_stop_with_the_world() {
    let mut world = World::new();
    let ear = at(&mut world, [0.0; 3]);
    world.insert(ear, AudioListener {});
    let e = at(&mut world, [2.0, 0.0, 0.0]);
    world.insert(e, AudioSource { spatial: true, looped: true, ..source("sounds/engine.ogg") });
    let mut audio = AudioSystem::new(NullBackend::default(), Path::new("C:/game"));
    audio.update(&mut world);
    assert_eq!(audio.playing(), 1);
    let (file, looped, mix) = audio.backend.voices.values().next().unwrap().clone();
    assert!(file.ends_with("sounds/engine.ogg") && looped);
    assert!(mix.pan > 0.9 && (mix.gain - 0.5 * (28.0 / 29.0)).abs() < 1e-4);
    // Moving it updates the mix; nothing restarts.
    world.insert(e, Transform { translation: [40.0, 0.0, 0.0], ..Default::default() });
    audio.update(&mut world);
    assert_eq!(audio.backend.voices.len(), 1);
    assert_eq!(audio.backend.voices.values().next().unwrap().2.gain, 0.0, "beyond max_distance");
    // Removing the component stops it.
    world.remove::<AudioSource>(e);
    audio.update(&mut world);
    assert!(audio.backend.voices.is_empty());
}

#[test]
fn one_shots_end_once_and_can_despawn() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, AudioSource { despawn_when_done: true, ..source("sounds/jump.wav") });
    let keep = world.spawn();
    world.insert(keep, source("sounds/coin.wav"));
    let mut audio = AudioSystem::new(NullBackend::default(), Path::new("p"));
    audio.update(&mut world);
    assert_eq!(audio.playing(), 2);
    let voices: Vec<Voice> = audio.backend.voices.keys().copied().collect();
    audio.backend.ended.extend(voices);
    audio.update(&mut world);
    assert!(!world.is_alive(e), "despawned when done");
    assert!(world.is_alive(keep));
    audio.update(&mut world);
    assert_eq!(audio.backend.voices.len(), 2, "ended voices are not restarted");
    assert_eq!(audio.playing(), 0);
}

#[test]
fn bad_sources_are_explained() {
    assert!(source("").check().unwrap_err().contains("sounds/jump.ogg"));
    assert!(
        AudioSource { min_distance: 5.0, max_distance: 2.0, ..source("a.ogg") }.check().is_err()
    );
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, source("missing.ogg"));
    struct Failing;
    impl Backend for Failing {
        fn play(&mut self, file: &Path, _: bool, _: Mix) -> Result<Voice, String> {
            Err(format!("{}: file not found", file.display()))
        }
        fn set(&mut self, _: Voice, _: Mix) {}
        fn stop(&mut self, _: Voice) {}
        fn finished(&mut self, _: Voice) -> bool {
            true
        }
    }
    let mut audio = AudioSystem::new(Failing, Path::new("p"));
    audio.update(&mut world);
    audio.update(&mut world);
    assert_eq!(audio.errors.len(), 1, "reported once, not every frame");
    assert!(audio.errors[0].contains("missing.ogg"));
}
