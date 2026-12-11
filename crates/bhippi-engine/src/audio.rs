//! Audio (engine plan G2.11): sounds, music and 3D attenuation.
//!
//! Sounds are components, so scripts and tools play them by spawning or
//! editing entities:
//! - [`AudioSource`] ("audio-source"): a sound file, volume, looping and,
//!   when `spatial`, a fade with distance and a left/right pan from the
//!   [`AudioListener`] ("audio-listener", usually on the camera).
//! - [`AudioSystem`] runs after each fixed step: starts new sources, updates
//!   gain and pan, stops removed ones and despawns finished one-shots that
//!   ask for it.
//!
//! The game never reads audio back, so the simulation stays deterministic.
//! Output goes through a [`Backend`]: [`KiraBackend`] for the speakers
//! (kira 0.12 on cpal), [`NullBackend`] for headless runs and tests.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::world::{Entity, Registry, SceneComponent, World};

/// A sound playing from an entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AudioSource {
    /// The sound file, relative to the project (`.ogg`, `.wav`, `.mp3`, `.flac`).
    pub sound: String,
    /// 0 is silent, 1 is as recorded.
    pub volume: f32,
    /// Starts again from the beginning when it ends (music, engines, wind).
    pub looped: bool,
    /// Plays as soon as the entity exists.
    pub autoplay: bool,
    /// Fades with distance from the listener and pans left/right.
    pub spatial: bool,
    /// Full volume up to this distance (metres).
    pub min_distance: f32,
    /// Silent from this distance on.
    pub max_distance: f32,
    /// Remove the entity when a non-looping sound ends (one-shot effects).
    pub despawn_when_done: bool,
}

impl Default for AudioSource {
    fn default() -> Self {
        Self {
            sound: String::new(),
            volume: 1.0,
            looped: false,
            autoplay: true,
            spatial: false,
            min_distance: 1.0,
            max_distance: 30.0,
            despawn_when_done: false,
        }
    }
}

impl SceneComponent for AudioSource {
    fn check(&self) -> Result<(), String> {
        if self.sound.trim().is_empty() {
            return Err("sound is empty: give the sound file, e.g. \"sounds/jump.ogg\"".into());
        }
        if !self.volume.is_finite() || self.volume < 0.0 {
            return Err("volume must be 0 or more".into());
        }
        if !(self.min_distance.is_finite() && self.max_distance.is_finite())
            || self.min_distance <= 0.0
            || self.max_distance <= self.min_distance
        {
            return Err("min_distance must be above 0 and max_distance above min_distance".into());
        }
        Ok(())
    }
}

/// Where the game hears from (one per scene; the first found is used).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioListener {}

impl SceneComponent for AudioListener {}

pub fn register(registry: &mut Registry) {
    registry.register::<AudioSource>("audio-source");
    registry.register::<AudioListener>("audio-listener");
}

/// Gain 0–1 and pan −1 (left) to 1 (right) for a source heard from a listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    pub gain: f32,
    pub pan: f32,
}

/// Distance fade: 1 up to `min`, then inverse distance, reaching 0 at `max`.
pub fn attenuation(distance: f32, min: f32, max: f32) -> f32 {
    if distance <= min {
        return 1.0;
    }
    if distance >= max {
        return 0.0;
    }
    (min / distance) * ((max - distance) / (max - min))
}

fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let u = [x, y, z];
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let t = cross(u, v).map(|c| 2.0 * c);
    let c = cross(u, t);
    [v[0] + w * t[0] + c[0], v[1] + w * t[1] + c[1], v[2] + w * t[2] + c[2]]
}

/// The mix of `source` heard by a listener at `listener` (world matrices).
pub fn mix_for(source: &AudioSource, at: [f32; 3], listener: Option<([f32; 3], [f32; 4])>) -> Mix {
    if !source.spatial {
        return Mix { gain: source.volume, pan: 0.0 };
    }
    let Some((pos, rot)) = listener else { return Mix { gain: source.volume, pan: 0.0 } };
    let d = [at[0] - pos[0], at[1] - pos[1], at[2] - pos[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let gain = source.volume * attenuation(dist, source.min_distance, source.max_distance);
    let pan = if dist < 1e-4 {
        0.0
    } else {
        let right = rotate(rot, [1.0, 0.0, 0.0]);
        ((d[0] * right[0] + d[1] * right[1] + d[2] * right[2]) / dist).clamp(-1.0, 1.0)
    };
    Mix { gain, pan }
}

/// A playing sound in a backend.
pub type Voice = u64;

/// Where sound goes.
pub trait Backend {
    fn play(&mut self, file: &Path, looped: bool, mix: Mix) -> Result<Voice, String>;
    fn set(&mut self, voice: Voice, mix: Mix);
    fn stop(&mut self, voice: Voice);
    fn finished(&mut self, voice: Voice) -> bool;
}

impl<T: Backend + ?Sized> Backend for Box<T> {
    fn play(&mut self, file: &Path, looped: bool, mix: Mix) -> Result<Voice, String> {
        (**self).play(file, looped, mix)
    }
    fn set(&mut self, voice: Voice, mix: Mix) {
        (**self).set(voice, mix)
    }
    fn stop(&mut self, voice: Voice) {
        (**self).stop(voice)
    }
    fn finished(&mut self, voice: Voice) -> bool {
        (**self).finished(voice)
    }
}

/// Plays nothing; records what would play (headless runs and tests).
#[derive(Default, Debug)]
pub struct NullBackend {
    next: Voice,
    /// Voice → (file, looped, last mix).
    pub voices: BTreeMap<Voice, (PathBuf, bool, Mix)>,
    /// Voices a test has marked as ended.
    pub ended: Vec<Voice>,
}

impl Backend for NullBackend {
    fn play(&mut self, file: &Path, looped: bool, mix: Mix) -> Result<Voice, String> {
        self.next += 1;
        self.voices.insert(self.next, (file.to_path_buf(), looped, mix));
        Ok(self.next)
    }
    fn set(&mut self, voice: Voice, mix: Mix) {
        if let Some(v) = self.voices.get_mut(&voice) {
            v.2 = mix;
        }
    }
    fn stop(&mut self, voice: Voice) {
        self.voices.remove(&voice);
    }
    fn finished(&mut self, voice: Voice) -> bool {
        self.ended.contains(&voice)
    }
}

/// The speakers, through kira.
pub struct KiraBackend {
    manager: kira::AudioManager<kira::DefaultBackend>,
    cache: HashMap<PathBuf, kira::sound::static_sound::StaticSoundData>,
    voices: HashMap<Voice, kira::sound::static_sound::StaticSoundHandle>,
    next: Voice,
}

impl KiraBackend {
    /// Opens the default output device.
    pub fn new() -> Result<Self, String> {
        let manager =
            kira::AudioManager::<kira::DefaultBackend>::new(kira::AudioManagerSettings::default())
                .map_err(|e| format!("no audio output: {e}"))?;
        Ok(Self { manager, cache: HashMap::new(), voices: HashMap::new(), next: 0 })
    }
}

fn decibels(gain: f32) -> f32 {
    if gain <= 1e-5 { -60.0 } else { 20.0 * gain.log10() }
}

impl Backend for KiraBackend {
    fn play(&mut self, file: &Path, looped: bool, mix: Mix) -> Result<Voice, String> {
        let data = match self.cache.get(file) {
            Some(d) => d.clone(),
            None => {
                let d = kira::sound::static_sound::StaticSoundData::from_file(file)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                self.cache.insert(file.to_path_buf(), d.clone());
                d
            }
        };
        let mut data = data.volume(decibels(mix.gain)).panning(mix.pan);
        if looped {
            data = data.loop_region(..);
        }
        let handle = self.manager.play(data).map_err(|e| e.to_string())?;
        self.next += 1;
        self.voices.insert(self.next, handle);
        Ok(self.next)
    }
    fn set(&mut self, voice: Voice, mix: Mix) {
        if let Some(h) = self.voices.get_mut(&voice) {
            h.set_volume(decibels(mix.gain), kira::Tween::default());
            h.set_panning(mix.pan, kira::Tween::default());
        }
    }
    fn stop(&mut self, voice: Voice) {
        if let Some(mut h) = self.voices.remove(&voice) {
            h.stop(kira::Tween::default());
        }
    }
    fn finished(&mut self, voice: Voice) -> bool {
        self.voices.get(&voice).is_none_or(|h| h.state() == kira::sound::PlaybackState::Stopped)
    }
}

struct Playing {
    voice: Voice,
    sound: String,
    looped: bool,
    mix: Mix,
}

/// Keeps a backend in step with the world's audio sources.
pub struct AudioSystem<B: Backend> {
    pub backend: B,
    project: PathBuf,
    playing: HashMap<Entity, Playing>,
    /// Sources that ended (non-looping) and are not restarted.
    done: HashMap<Entity, String>,
    /// Problems (missing files), each reported once.
    pub errors: Vec<String>,
}

impl<B: Backend> AudioSystem<B> {
    pub fn new(backend: B, project: &Path) -> Self {
        Self {
            backend,
            project: project.to_path_buf(),
            playing: HashMap::new(),
            done: HashMap::new(),
            errors: Vec::new(),
        }
    }

    fn listener(world: &World) -> Option<([f32; 3], [f32; 4])> {
        let (e, _) = world.query::<AudioListener>().next()?;
        let m = world.world_matrix(e);
        let pos = [m[3][0], m[3][1], m[3][2]];
        let rot =
            world.get::<crate::world::Transform>(e).map_or([0.0, 0.0, 0.0, 1.0], |t| t.rotation);
        Some((pos, rot))
    }

    /// Runs after a fixed step.
    pub fn update(&mut self, world: &mut World) {
        let listener = Self::listener(world);
        let sources: Vec<(Entity, AudioSource)> =
            world.query::<AudioSource>().map(|(e, s)| (e, s.clone())).collect();
        let alive: std::collections::HashSet<Entity> = sources.iter().map(|(e, _)| *e).collect();
        // Removed sources (or despawned entities) stop.
        let gone: Vec<Entity> =
            self.playing.keys().filter(|e| !alive.contains(e)).copied().collect();
        for e in gone {
            if let Some(p) = self.playing.remove(&e) {
                self.backend.stop(p.voice);
            }
        }
        self.done.retain(|e, _| alive.contains(e));
        let mut despawn = Vec::new();
        for (e, source) in sources {
            let m = world.world_matrix(e);
            let mix = mix_for(&source, [m[3][0], m[3][1], m[3][2]], listener);
            if let Some(p) = self.playing.get_mut(&e) {
                if p.sound != source.sound || p.looped != source.looped {
                    self.backend.stop(p.voice);
                    self.playing.remove(&e);
                } else {
                    if p.mix != mix {
                        self.backend.set(p.voice, mix);
                        p.mix = mix;
                    }
                    if !p.looped && self.backend.finished(p.voice) {
                        self.playing.remove(&e);
                        self.done.insert(e, source.sound.clone());
                        if source.despawn_when_done {
                            despawn.push(e);
                        }
                    }
                    continue;
                }
            }
            if !source.autoplay || self.done.get(&e) == Some(&source.sound) {
                continue;
            }
            let file = self.project.join(&source.sound);
            match self.backend.play(&file, source.looped, mix) {
                Ok(voice) => {
                    self.playing.insert(
                        e,
                        Playing { voice, sound: source.sound.clone(), looped: source.looped, mix },
                    );
                }
                Err(err) => {
                    let line = format!("audio: {err}");
                    if !self.errors.contains(&line) {
                        self.errors.push(line);
                    }
                    self.done.insert(e, source.sound.clone());
                }
            }
        }
        for e in despawn {
            world.despawn(e);
        }
    }

    /// Stops every sound (Stop, pause, unload).
    pub fn stop_all(&mut self) {
        for (_, p) in self.playing.drain() {
            self.backend.stop(p.voice);
        }
        self.done.clear();
    }

    /// How many sounds are playing.
    pub fn playing(&self) -> usize {
        self.playing.len()
    }
}

#[cfg(test)]
mod tests;
