//! A running game inside the player: the simulation, its scripts and its
//! physics, stepped together at the fixed step (scripts first, then
//! physics), with the input actions currently held.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_engine::audio::{AudioSystem, Backend, KiraBackend, NullBackend};
use bhippi_engine::files::kinds::Dimension;
use bhippi_engine::hud::{Hud, RoughMeasure};
use bhippi_engine::input::{ActionMap, DeviceEvent, InputState};
use bhippi_engine::particles::Particles;
use bhippi_engine::physics::Physics3d;
use bhippi_engine::physics2d::Physics2d;
use bhippi_engine::render::GameRenderer;
use bhippi_engine::script::ScriptHost;
use bhippi_engine::script::transpile::transpile;
use bhippi_engine::sim::Sim;
use bhippi_engine::world::{EngineError, Registry, World};

enum Physics {
    Two(Box<Physics2d>),
    Three(Box<Physics3d>),
}

/// One call to `step`: the scripts' log lines and the input seen (action, value, frame).
pub type StepOutput = (Vec<String>, Vec<(String, f32, u64)>);
/// A test's `frames` and `inputs` (frame, action, value).
pub type TestSpec = (u64, Vec<(u64, String, f32)>);

pub struct Runtime {
    pub sim: Sim,
    scripts: ScriptHost,
    physics: Physics,
    /// Actions set directly by tools (held until changed; they win).
    held: HashMap<String, f32>,
    /// Raw devices, read through the game's action map.
    devices: InputState,
    actions: ActionMap,
    /// Sound output: the speakers when the game is seen, else nothing.
    pub audio: AudioSystem<Box<dyn Backend>>,
    /// CPU particles, seeded from the game's seed.
    pub particles: Particles,
    /// `ui/hud.ui.json`, when the project has one.
    pub hud: Option<Hud>,
    /// Button clicks waiting for the next step (as `ui:<id>` actions).
    pub clicks: Vec<String>,
    project: PathBuf,
}

/// The project's scripts (relative paths with `/`), in name order.
fn script_files(project: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from("scripts")];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(project.join(&rel)) else { continue };
        for e in entries.flatten() {
            let child = rel.join(e.file_name());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(child);
            } else if child.extension().is_some_and(|x| x == "ts")
                && !child.to_string_lossy().ends_with(".d.ts")
            {
                out.push(child.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

fn load_one(scripts: &mut ScriptHost, project: &Path, file: &str) -> Result<(), EngineError> {
    let source = std::fs::read_to_string(project.join(file))
        .map_err(|e| EngineError::new("read_failed", file, e.to_string()))?;
    let js = transpile(file, &source)?;
    scripts.load(file, &js)
}

/// The speakers when asked for and present, else silence.
fn backend(speakers: bool) -> Box<dyn Backend> {
    if speakers && let Ok(k) = KiraBackend::new() {
        return Box::new(k);
    }
    Box::new(NullBackend::default())
}

impl Runtime {
    /// Starts a game on `world`: every script loaded, physics for its dimension.
    pub fn start(
        project: &Path,
        world: World,
        seed: u64,
        dimension: Dimension,
        actions: ActionMap,
        speakers: bool,
    ) -> Result<Self, EngineError> {
        let mut world = world;
        if dimension == Dimension::TwoD {
            bhippi_engine::twod::build_tile_colliders(&mut world);
        }
        let mut scripts = ScriptHost::new(seed)?;
        for file in script_files(project) {
            load_one(&mut scripts, project, &file)?;
        }
        let physics = match dimension {
            Dimension::TwoD => Physics::Two(Box::default()),
            Dimension::ThreeD => Physics::Three(Box::default()),
        };
        Ok(Self {
            sim: Sim::new(world, seed, 60),
            scripts,
            physics,
            held: HashMap::new(),
            devices: InputState::default(),
            actions,
            audio: AudioSystem::new(backend(speakers), project),
            particles: Particles::new(seed),
            hud: std::fs::read_to_string(project.join("ui/hud.ui.json"))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .map(Hud::new),
            clicks: Vec::new(),
            project: project.to_path_buf(),
        })
    }

    /// Runs `frames` fixed steps. New input applies from the first step and
    /// is reported as seen on it. Returns the scripts' log lines and the
    /// input seen (action, value, frame).
    pub fn step(
        &mut self,
        registry: &Registry,
        frames: u64,
        new_input: Vec<(String, f32)>,
        device_events: Vec<DeviceEvent>,
    ) -> Result<StepOutput, EngineError> {
        let dt = self.sim.clock.step().as_secs_f32();
        let mut logs = Vec::new();
        let mut seen = Vec::new();
        for i in 0..frames {
            if i == 0 {
                for (action, value) in &new_input {
                    self.held.insert(action.clone(), *value);
                }
                for e in &device_events {
                    self.devices.apply(e);
                }
            }
            let mut now = self.devices.actions(&self.actions);
            now.extend(self.held.iter().map(|(k, v)| (k.clone(), *v)));
            if i == 0 {
                for id in self.clicks.drain(..) {
                    now.insert(format!("ui:{id}"), 1.0);
                }
            }
            logs.extend(self.scripts.update(&mut self.sim.world, registry, &now, dt)?);
            self.devices.end_frame();
            match &mut self.physics {
                Physics::Two(p) => p.step(&mut self.sim.world, dt),
                Physics::Three(p) => p.step(&mut self.sim.world, dt),
            }
            if matches!(self.physics, Physics::Two(_)) {
                bhippi_engine::twod::animate(&mut self.sim.world, dt);
                bhippi_engine::twod::follow(&mut self.sim.world, dt);
            }
            self.particles.step(&self.sim.world, dt);
            if let Some(hud) = self.hud.as_mut() {
                for (_, t) in self.sim.world.query::<bhippi_engine::hud::UiText>() {
                    if hud.set_text(&t.widget, &t.text).is_err() {
                        continue;
                    }
                    let _ = hud.set_visible(&t.widget, t.visible);
                }
            }
            self.sim.step(1);
            self.audio.update(&mut self.sim.world);
            logs.append(&mut self.audio.errors);
            if i == 0 {
                let frame = self.sim.frame;
                seen.extend(new_input.iter().map(|(a, v)| (a.clone(), *v, frame)));
            }
        }
        Ok((logs, seen))
    }

    /// Reloads one script (its state is kept); returns how long it took in ms.
    pub fn reload(&mut self, file: &str) -> Result<f64, EngineError> {
        let started = Instant::now();
        load_one(&mut self.scripts, &self.project, file)?;
        Ok(started.elapsed().as_secs_f64() * 1e3)
    }
}

/// Sound handles do not stop on drop, so a replaced or closed game stops its sounds.
impl Drop for Runtime {
    fn drop(&mut self) {
        self.audio.stop_all();
    }
}

impl Runtime {
    /// Loads a test module; returns its `frames` (default 60) and `inputs`
    /// as (frame, action, value).
    pub fn load_test(
        &mut self,
        registry: &bhippi_engine::world::Registry,
        file: &str,
    ) -> Result<TestSpec, EngineError> {
        load_one(&mut self.scripts, &self.project, file)?;
        let frames = self
            .scripts
            .export_json(&mut self.sim.world, registry, file, "frames")?
            .and_then(|v| v.as_u64())
            .unwrap_or(60)
            .min(36_000);
        let inputs = self
            .scripts
            .export_json(&mut self.sim.world, registry, file, "inputs")?
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|i| {
                Some((
                    i.get("frame")?.as_u64()?,
                    i.get("action")?.as_str()?.to_string(),
                    i.get("value").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                ))
            })
            .collect();
        Ok((frames, inputs))
    }

    /// Calls the test's `check()`: true passes, a string is the reason it failed.
    pub fn check_test(
        &mut self,
        registry: &bhippi_engine::world::Registry,
        file: &str,
    ) -> Result<(bool, String), EngineError> {
        match self.scripts.export_json(&mut self.sim.world, registry, file, "check")? {
            Some(serde_json::Value::Bool(true)) => Ok((true, String::new())),
            Some(serde_json::Value::String(s)) => Ok((false, s)),
            Some(serde_json::Value::Bool(false)) => Ok((false, "check() returned false".into())),
            None => Err(EngineError::new("no_check", file, "The test has no check() export.")
                .fix("Export function check(): true | string.")),
            Some(other) => Ok((false, format!("check() returned {other}, not true"))),
        }
    }

    /// Draws the game as it is now at `size` pixels.
    pub fn draw(
        &self,
        renderer: &mut GameRenderer,
        size: (u32, u32),
    ) -> Result<bhippi_engine::render::Frame, String> {
        let sprites = self.particles.draw_list(&self.sim.world);
        let hud = self
            .hud
            .as_ref()
            .map(|h| h.layout([size.0 as f32, size.1 as f32], &RoughMeasure))
            .unwrap_or_default();
        renderer.render(&self.sim.world, &sprites, &hud, size.0, size.1)
    }

    /// The pointer over the viewport: HUD buttons first; true when the HUD took it.
    pub fn pointer(&mut self, at: [f32; 2], down: Option<bool>, size: (u32, u32)) -> bool {
        let Some(hud) = self.hud.as_mut() else { return false };
        let screen = [size.0 as f32, size.1 as f32];
        hud.pointer_moved(Some(at));
        match down {
            Some(true) => hud.pointer_down(at, screen, &RoughMeasure),
            Some(false) => {
                // Pressed shows only while still over the button that was pressed.
                let layout = hud.layout(screen, &RoughMeasure);
                let pressed = layout.iter().find(|p| p.pressed).map(|p| p.id.clone());
                let _ = hud.pointer_up(at, screen, &RoughMeasure);
                let took = pressed.is_some();
                if let Some(id) = pressed {
                    self.clicks.push(id);
                }
                took
            }
            None => false,
        }
    }
}
