//! Input actions (engine plan G2.10, §13): games read named actions
//! ("jump", "move_x"), never raw keys, so one action works from a keyboard,
//! a mouse, a gamepad or a touch screen alike.
//!
//! - [`ActionMap`] (the `actions` of `game.json`): each action has bindings.
//! - [`InputState`] turns [`DeviceEvent`]s into action values: buttons give
//!   0 or 1, axes give −1 to 1 (a dead zone near the centre), a key pair
//!   makes an axis, and the strongest binding wins.

use std::collections::{BTreeMap, HashMap, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One way to trigger an action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "device", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// A keyboard key by name: "space", "a", "left", "enter", "shift".
    Key { key: String },
    /// Two keys as an axis: `negative` gives −1, `positive` +1.
    KeyAxis { negative: String, positive: String },
    /// "left", "right" or "middle".
    MouseButton { button: String },
    /// Mouse movement since the last frame on "x" or "y", scaled.
    MouseAxis {
        axis: String,
        #[serde(default = "one")]
        scale: f32,
    },
    /// A gamepad button by its standard name: "south" (A), "east" (B),
    /// "west", "north", "left_shoulder", "right_shoulder", "start", "select",
    /// "dpad_up", "dpad_down", "dpad_left", "dpad_right".
    GamepadButton { button: String },
    /// A stick or trigger: "left_x", "left_y", "right_x", "right_y",
    /// "left_trigger", "right_trigger".
    GamepadAxis {
        axis: String,
        #[serde(default = "dead_zone")]
        dead_zone: f32,
    },
    /// A screen zone (0–1 of the screen: x, y, width, height) held by a finger.
    Touch { zone: [f32; 4] },
}

fn one() -> f32 {
    1.0
}

fn dead_zone() -> f32 {
    0.15
}

/// Action name → its bindings (the `actions` section of `game.json`).
pub type ActionMap = BTreeMap<String, Vec<Binding>>;

/// Something a device did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceEvent {
    KeyDown {
        key: String,
    },
    KeyUp {
        key: String,
    },
    MouseDown {
        button: String,
    },
    MouseUp {
        button: String,
    },
    /// Movement since the last event, in pixels.
    MouseMove {
        dx: f32,
        dy: f32,
    },
    GamepadButton {
        button: String,
        pressed: bool,
    },
    GamepadAxis {
        axis: String,
        value: f32,
    },
    /// A finger at (x, y), 0–1 of the screen; `id` follows one finger.
    TouchDown {
        id: u64,
        x: f32,
        y: f32,
    },
    TouchMove {
        id: u64,
        x: f32,
        y: f32,
    },
    TouchUp {
        id: u64,
    },
}

/// The current state of every device, read as actions.
#[derive(Default, Debug)]
pub struct InputState {
    keys: HashSet<String>,
    mouse_buttons: HashSet<String>,
    mouse_delta: (f32, f32),
    pad_buttons: HashSet<String>,
    pad_axes: HashMap<String, f32>,
    touches: HashMap<u64, (f32, f32)>,
}

fn norm(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

impl InputState {
    pub fn apply(&mut self, event: &DeviceEvent) {
        match event {
            DeviceEvent::KeyDown { key } => {
                self.keys.insert(norm(key));
            }
            DeviceEvent::KeyUp { key } => {
                self.keys.remove(&norm(key));
            }
            DeviceEvent::MouseDown { button } => {
                self.mouse_buttons.insert(norm(button));
            }
            DeviceEvent::MouseUp { button } => {
                self.mouse_buttons.remove(&norm(button));
            }
            DeviceEvent::MouseMove { dx, dy } => {
                self.mouse_delta.0 += dx;
                self.mouse_delta.1 += dy;
            }
            DeviceEvent::GamepadButton { button, pressed } => {
                if *pressed {
                    self.pad_buttons.insert(norm(button));
                } else {
                    self.pad_buttons.remove(&norm(button));
                }
            }
            DeviceEvent::GamepadAxis { axis, value } => {
                self.pad_axes.insert(norm(axis), value.clamp(-1.0, 1.0));
            }
            DeviceEvent::TouchDown { id, x, y } | DeviceEvent::TouchMove { id, x, y } => {
                self.touches.insert(*id, (*x, *y));
            }
            DeviceEvent::TouchUp { id } => {
                self.touches.remove(id);
            }
        }
    }

    fn value(&self, b: &Binding) -> f32 {
        let on =
            |set: &HashSet<String>, name: &str| if set.contains(&norm(name)) { 1.0 } else { 0.0 };
        match b {
            Binding::Key { key } => on(&self.keys, key),
            Binding::KeyAxis { negative, positive } => {
                on(&self.keys, positive) - on(&self.keys, negative)
            }
            Binding::MouseButton { button } => on(&self.mouse_buttons, button),
            Binding::MouseAxis { axis, scale } => {
                let d = if norm(axis) == "y" { self.mouse_delta.1 } else { self.mouse_delta.0 };
                (d * scale).clamp(-1.0, 1.0)
            }
            Binding::GamepadButton { button } => on(&self.pad_buttons, button),
            Binding::GamepadAxis { axis, dead_zone } => {
                let v = self.pad_axes.get(&norm(axis)).copied().unwrap_or(0.0);
                if v.abs() <= *dead_zone {
                    0.0
                } else {
                    // Rescaled so the edge of the dead zone is 0 and the end is 1.
                    v.signum() * (v.abs() - dead_zone) / (1.0 - dead_zone).max(1e-6)
                }
            }
            Binding::Touch { zone: [x, y, w, h] } => {
                let inside = self
                    .touches
                    .values()
                    .any(|(tx, ty)| *tx >= *x && *tx <= x + w && *ty >= *y && *ty <= y + h);
                if inside { 1.0 } else { 0.0 }
            }
        }
    }

    /// Every action's value now: the binding furthest from zero wins.
    pub fn actions(&self, map: &ActionMap) -> HashMap<String, f32> {
        map.iter()
            .map(|(name, bindings)| {
                let v = bindings
                    .iter()
                    .map(|b| self.value(b))
                    .fold(0.0f32, |best, v| if v.abs() > best.abs() { v } else { best });
                (name.clone(), v)
            })
            .collect()
    }

    /// Call after each fixed step: mouse movement counts once.
    pub fn end_frame(&mut self) {
        self.mouse_delta = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> ActionMap {
        let mut m = ActionMap::new();
        m.insert(
            "jump".into(),
            vec![
                Binding::Key { key: "space".into() },
                Binding::GamepadButton { button: "south".into() },
                Binding::Touch { zone: [0.8, 0.7, 0.2, 0.3] },
            ],
        );
        m.insert(
            "move_x".into(),
            vec![
                Binding::KeyAxis { negative: "a".into(), positive: "d".into() },
                Binding::GamepadAxis { axis: "left_x".into(), dead_zone: 0.2 },
            ],
        );
        m.insert("look_x".into(), vec![Binding::MouseAxis { axis: "x".into(), scale: 0.01 }]);
        m
    }

    /// B15: one action fires from a key, a gamepad button and a touch zone.
    #[test]
    fn one_action_from_every_device() {
        let m = map();
        let mut s = InputState::default();
        assert_eq!(s.actions(&m)["jump"], 0.0);
        s.apply(&DeviceEvent::KeyDown { key: "Space".into() });
        assert_eq!(s.actions(&m)["jump"], 1.0, "keyboard");
        s.apply(&DeviceEvent::KeyUp { key: "space".into() });
        s.apply(&DeviceEvent::GamepadButton { button: "south".into(), pressed: true });
        assert_eq!(s.actions(&m)["jump"], 1.0, "gamepad");
        s.apply(&DeviceEvent::GamepadButton { button: "south".into(), pressed: false });
        s.apply(&DeviceEvent::TouchDown { id: 7, x: 0.9, y: 0.9 });
        assert_eq!(s.actions(&m)["jump"], 1.0, "touch in the zone");
        s.apply(&DeviceEvent::TouchMove { id: 7, x: 0.1, y: 0.9 });
        assert_eq!(s.actions(&m)["jump"], 0.0, "finger left the zone");
        s.apply(&DeviceEvent::TouchUp { id: 7 });
        assert_eq!(s.actions(&m)["jump"], 0.0);
    }

    #[test]
    fn axes_combine_and_respect_the_dead_zone() {
        let m = map();
        let mut s = InputState::default();
        s.apply(&DeviceEvent::KeyDown { key: "a".into() });
        assert_eq!(s.actions(&m)["move_x"], -1.0);
        s.apply(&DeviceEvent::KeyDown { key: "d".into() });
        assert_eq!(s.actions(&m)["move_x"], 0.0, "both keys cancel");
        s.apply(&DeviceEvent::KeyUp { key: "a".into() });
        s.apply(&DeviceEvent::KeyUp { key: "d".into() });
        s.apply(&DeviceEvent::GamepadAxis { axis: "left_x".into(), value: 0.1 });
        assert_eq!(s.actions(&m)["move_x"], 0.0, "inside the dead zone");
        s.apply(&DeviceEvent::GamepadAxis { axis: "left_x".into(), value: 0.6 });
        assert!((s.actions(&m)["move_x"] - 0.5).abs() < 1e-5, "rescaled past the dead zone");
        s.apply(&DeviceEvent::MouseMove { dx: 50.0, dy: 0.0 });
        assert!((s.actions(&m)["look_x"] - 0.5).abs() < 1e-5);
        s.end_frame();
        assert_eq!(s.actions(&m)["look_x"], 0.0, "mouse movement counts once");
    }

    #[test]
    fn bindings_read_from_json() {
        let m: ActionMap = serde_json::from_str(
            r#"{ "fire": [ { "device": "mouse_button", "button": "left" }, { "device": "key", "key": "f" } ] }"#,
        )
        .unwrap();
        assert_eq!(m["fire"].len(), 2);
        assert!(
            serde_json::from_str::<ActionMap>(r#"{ "x": [ { "device": "keyy", "key": "f" } ] }"#)
                .is_err()
        );
    }
}
