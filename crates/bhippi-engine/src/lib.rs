//! The Bhippi game engine: its renderer (phase G1, used by the 3D file
//! viewer: physically based shading lit by a studio HDRI, rendered offscreen
//! and read back as BGRA frames) and its world (G2: entities, components,
//! scene tree, change ticks, scenes as text; project file schemas and migrations).

pub mod anim;
pub mod audio;
pub mod control;
pub mod day;
pub mod files;
/// Frames from the player's process to the window.
pub use bhippi_frames as frames;
pub mod gpu_turn;
pub mod hud;
pub mod input;
pub mod inspect;
pub mod lamps;
pub mod land;
pub mod looks;
pub mod moves;
pub mod particles;
pub mod physics;
pub mod physics2d;
pub mod places;
pub mod render;
pub mod script;
pub mod sim;
pub mod text;
pub mod twod;
pub mod viewer;
pub mod wear;
pub mod world;

pub use bhippi_formats::hdri;
pub use viewer::{Frame, GIZMO_SIZE, Overlays, View, Viewer, built_in_environment};

/// Every component a game scene can hold, registered by name (the player,
/// the validator and the agent tools all use this one list).
pub fn registry() -> world::Registry {
    let mut r = world::Registry::new();
    physics::register(&mut r);
    physics2d::register(&mut r);
    audio::register(&mut r);
    particles::register(&mut r);
    twod::register(&mut r);
    render::register(&mut r);
    anim::register(&mut r);
    hud::register(&mut r);
    wear::register(&mut r);
    lamps::register(&mut r);
    looks::register(&mut r);
    moves::register(&mut r);
    r.register::<land::Landscape>("landscape");
    r.register::<day::Day>("day");
    r
}
