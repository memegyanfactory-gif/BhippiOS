//! The phone's trackpad and keyboard on the PC. Messages are mapped to
//! [`Action`]s here (pure, tested with a recording sink) and run by an
//! [`InputSink`]: on Windows, `SendInput` through `bhippi_computer::control`.
//!
//! Safety: nothing runs while input is paused from the PC, switched off in
//! Settings, or the PC is on the lock screen / secure desktop. Buttons held
//! for a drag are released when the phone stops, pauses or disconnects.

use bhippi_computer::keys::{self, Combo};
use serde_json::Value;

/// Most pixels one move may carry (a fast flick is split by the phone).
pub const MAX_MOVE: i32 = 600;
/// Most characters one `text` message may type.
pub const MAX_TEXT: usize = 2000;
/// Wheel units per pixel of two-finger scrolling (120 units = one notch).
pub const WHEEL_PER_PX: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "" | "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "middle" => Some(Self::Middle),
            _ => None,
        }
    }
}

/// One thing to do with the mouse or keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Move(i32, i32),
    Click(Button, u32),
    Down(Button),
    Up(Button),
    /// Wheel units, positive down / right.
    Wheel(i32, i32),
    Text(String),
    Keys(Vec<Combo>),
}

/// Where actions go.
pub trait InputSink: Send + Sync {
    /// Whether input can reach the user's desktop now (not locked).
    fn desktop_ready(&self) -> bool;
    fn run(&self, action: &Action) -> Result<(), String>;
}

/// The real mouse and keyboard.
pub struct SystemInput;

impl InputSink for SystemInput {
    fn desktop_ready(&self) -> bool {
        #[cfg(windows)]
        {
            bhippi_computer::control::input_desktop_is_default()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    #[cfg(windows)]
    fn run(&self, action: &Action) -> Result<(), String> {
        use bhippi_computer::control as c;
        let button = |b: &Button| match b {
            Button::Left => c::Button::Left,
            Button::Right => c::Button::Right,
            Button::Middle => c::Button::Middle,
        };
        match action {
            Action::Move(dx, dy) => c::move_by(*dx, *dy),
            Action::Click(b, n) => c::click_at_pointer(button(b), *n),
            Action::Down(b) => c::button_at_pointer(button(b), true),
            Action::Up(b) => c::button_at_pointer(button(b), false),
            Action::Wheel(dx, dy) => c::wheel_at_pointer(*dx, *dy),
            Action::Text(text) => c::type_text(text),
            Action::Keys(combos) => c::press(combos),
        }
    }

    #[cfg(not(windows))]
    fn run(&self, _: &Action) -> Result<(), String> {
        Err("Controlling the PC needs Windows.".into())
    }
}

/// Why input was not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Switched off in Settings › Phone.
    Disabled,
    /// Stop was pressed on the PC.
    Paused,
    /// The lock screen, a UAC prompt or Ctrl+Alt+Del is up.
    Locked,
    /// The message did not make sense.
    Invalid(String),
    /// Windows refused it (an elevated window in front).
    Failed(String),
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Self::Disabled => {
                "Controlling the PC from the phone is off in Settings › Phone.".into()
            }
            Self::Paused => "Control was paused on the PC. Allow it there to go on.".into(),
            Self::Locked => "The PC is locked or showing a secure prompt.".into(),
            Self::Invalid(why) | Self::Failed(why) => why.clone(),
        }
    }
}

/// One phone's input state: scroll remainders and held buttons.
#[derive(Debug, Default)]
pub struct InputState {
    wheel_rest: (f64, f64),
    held: Vec<Button>,
}

impl InputState {
    /// Maps one phone message to actions. `None`: not an input message.
    pub fn map(&mut self, msg: &Value) -> Option<Result<Vec<Action>, Refused>> {
        let t = msg.get("t")?.as_str()?;
        let num = |k: &str| msg.get(k).and_then(Value::as_f64).unwrap_or(0.);
        let button = || {
            let name = msg.get("b").and_then(Value::as_str).unwrap_or("left");
            Button::parse(name)
                .ok_or_else(|| Refused::Invalid(format!("Unknown button \"{name}\".")))
        };
        let out = match t {
            "move" => {
                let clamp =
                    |v: f64| (v.round() as i64).clamp(-(MAX_MOVE as i64), MAX_MOVE as i64) as i32;
                let (dx, dy) = (clamp(num("dx")), clamp(num("dy")));
                Ok(if dx == 0 && dy == 0 { vec![] } else { vec![Action::Move(dx, dy)] })
            }
            "click" => button().map(|b| {
                let n = (num("n") as u32).clamp(1, 3);
                vec![Action::Click(b, n)]
            }),
            "down" => button().map(|b| {
                if self.held.contains(&b) {
                    vec![]
                } else {
                    self.held.push(b);
                    vec![Action::Down(b)]
                }
            }),
            "up" => button().map(|b| {
                if let Some(at) = self.held.iter().position(|h| *h == b) {
                    self.held.remove(at);
                    vec![Action::Up(b)]
                } else {
                    vec![]
                }
            }),
            "scroll" => {
                let clamp = |v: f64| v.clamp(-4000., 4000.);
                self.wheel_rest.0 += clamp(num("dx")) * WHEEL_PER_PX;
                self.wheel_rest.1 += clamp(num("dy")) * WHEEL_PER_PX;
                let (wx, wy) = (self.wheel_rest.0.trunc(), self.wheel_rest.1.trunc());
                self.wheel_rest.0 -= wx;
                self.wheel_rest.1 -= wy;
                Ok(if wx == 0. && wy == 0. {
                    vec![]
                } else {
                    vec![Action::Wheel(wx as i32, wy as i32)]
                })
            }
            "text" => {
                let text = msg.get("s").and_then(Value::as_str).unwrap_or_default();
                if text.chars().count() > MAX_TEXT {
                    Err(Refused::Invalid(format!("At most {MAX_TEXT} characters at a time.")))
                } else if text.is_empty() {
                    Ok(vec![])
                } else {
                    Ok(vec![Action::Text(text.to_string())])
                }
            }
            "key" => {
                let k = msg.get("k").and_then(Value::as_str).unwrap_or_default();
                keys::parse(k).map(|combos| vec![Action::Keys(combos)]).map_err(Refused::Invalid)
            }
            _ => return None,
        };
        Some(out)
    }

    /// Releases whatever is held (Stop, pause, disconnect).
    pub fn release_all(&mut self) -> Vec<Action> {
        self.wheel_rest = (0., 0.);
        self.held.drain(..).map(Action::Up).collect()
    }

    pub fn holding(&self) -> bool {
        !self.held.is_empty()
    }
}

/// Runs a mapped message, unless input may not run now.
pub fn run(
    state: &mut InputState,
    msg: &Value,
    sink: &dyn InputSink,
    enabled: bool,
    paused: bool,
) -> Option<Result<usize, Refused>> {
    let mapped = state.map(msg)?;
    let refusal = if !enabled {
        Some(Refused::Disabled)
    } else if paused {
        Some(Refused::Paused)
    } else {
        None
    };
    if let Some(refused) = refusal {
        // Nothing stays held while input is off.
        for action in state.release_all() {
            let _ = sink.run(&action);
        }
        return Some(Err(refused));
    }
    let actions = match mapped {
        Ok(actions) => actions,
        Err(refused) => return Some(Err(refused)),
    };
    if actions.is_empty() {
        return Some(Ok(0));
    }
    if !sink.desktop_ready() {
        state.release_all();
        return Some(Err(Refused::Locked));
    }
    for action in &actions {
        if let Err(why) = sink.run(action) {
            return Some(Err(Refused::Failed(why)));
        }
    }
    Some(Ok(actions.len()))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use serde_json::json;

    use super::*;

    /// Records actions instead of sending them.
    #[derive(Default)]
    pub struct Recorder {
        pub actions: Mutex<Vec<Action>>,
        pub locked: AtomicBool,
    }

    impl InputSink for Recorder {
        fn desktop_ready(&self) -> bool {
            !self.locked.load(Ordering::SeqCst)
        }
        fn run(&self, action: &Action) -> Result<(), String> {
            self.actions.lock().unwrap().push(action.clone());
            Ok(())
        }
    }

    fn go(state: &mut InputState, sink: &Recorder, msg: Value) -> Result<usize, Refused> {
        run(state, &msg, sink, true, false).expect("an input message")
    }

    #[test]
    fn moves_clicks_and_keys_map_to_actions() {
        let (mut s, sink) = (InputState::default(), Recorder::default());
        go(&mut s, &sink, json!({"t":"move","dx":3.4,"dy":-2.6})).unwrap();
        go(&mut s, &sink, json!({"t":"move","dx":9999,"dy":0})).unwrap();
        go(&mut s, &sink, json!({"t":"move","dx":0.2,"dy":0.1})).unwrap();
        go(&mut s, &sink, json!({"t":"click","b":"right"})).unwrap();
        go(&mut s, &sink, json!({"t":"click","n":2})).unwrap();
        go(&mut s, &sink, json!({"t":"text","s":"héllo"})).unwrap();
        go(&mut s, &sink, json!({"t":"key","k":"ctrl+c"})).unwrap();
        let actions = sink.actions.lock().unwrap().clone();
        assert_eq!(actions[0], Action::Move(3, -3));
        assert_eq!(actions[1], Action::Move(MAX_MOVE, 0), "clamped");
        assert_eq!(actions[2], Action::Click(Button::Right, 1), "a zero move sends nothing");
        assert_eq!(actions[3], Action::Click(Button::Left, 2));
        assert_eq!(actions[4], Action::Text("héllo".into()));
        assert_eq!(actions[5], Action::Keys(vec![Combo { keys: vec![0x11, u16::from(b'C')] }]));
        assert_eq!(s.map(&json!({"t":"home"})), None, "not input");
    }

    #[test]
    fn scrolling_accumulates_into_whole_wheel_units() {
        let (mut s, sink) = (InputState::default(), Recorder::default());
        go(&mut s, &sink, json!({"t":"scroll","dx":0,"dy":0.3})).unwrap();
        go(&mut s, &sink, json!({"t":"scroll","dx":0,"dy":0.3})).unwrap();
        go(&mut s, &sink, json!({"t":"scroll","dx":-1,"dy":10})).unwrap();
        let actions = sink.actions.lock().unwrap().clone();
        // 0.6 px → 1 unit (rest 0.2), then 10 px → 20 units + 0.2.
        assert_eq!(actions, vec![Action::Wheel(0, 1), Action::Wheel(-2, 20)]);
    }

    #[test]
    fn drags_hold_once_and_are_released_on_stop() {
        let (mut s, sink) = (InputState::default(), Recorder::default());
        go(&mut s, &sink, json!({"t":"down"})).unwrap();
        go(&mut s, &sink, json!({"t":"down"})).unwrap();
        go(&mut s, &sink, json!({"t":"move","dx":5,"dy":5})).unwrap();
        assert!(s.holding());
        assert_eq!(s.release_all(), vec![Action::Up(Button::Left)]);
        assert!(!s.holding());
        go(&mut s, &sink, json!({"t":"up"})).unwrap();
        let actions = sink.actions.lock().unwrap().clone();
        assert_eq!(actions, vec![Action::Down(Button::Left), Action::Move(5, 5)]);
    }

    #[test]
    fn nothing_runs_when_off_paused_or_locked_and_held_buttons_let_go() {
        let (mut s, sink) = (InputState::default(), Recorder::default());
        go(&mut s, &sink, json!({"t":"down"})).unwrap();
        let paused = run(&mut s, &json!({"t":"move","dx":1,"dy":1}), &sink, true, true).unwrap();
        assert_eq!(paused, Err(Refused::Paused));
        assert_eq!(
            sink.actions.lock().unwrap().clone(),
            vec![Action::Down(Button::Left), Action::Up(Button::Left)],
            "the drag was released"
        );
        let off = run(&mut s, &json!({"t":"click"}), &sink, false, false).unwrap();
        assert_eq!(off, Err(Refused::Disabled));
        sink.locked.store(true, Ordering::SeqCst);
        assert_eq!(go(&mut s, &sink, json!({"t":"click"})), Err(Refused::Locked));
        assert_eq!(sink.actions.lock().unwrap().len(), 2);
    }

    #[test]
    fn bad_input_is_refused() {
        let (mut s, sink) = (InputState::default(), Recorder::default());
        assert!(matches!(
            go(&mut s, &sink, json!({"t":"key","k":"ctrl+alt+delete"})),
            Err(Refused::Invalid(_))
        ));
        assert!(matches!(
            go(&mut s, &sink, json!({"t":"key","k":"win+l"})),
            Err(Refused::Invalid(_))
        ));
        assert!(matches!(
            go(&mut s, &sink, json!({"t":"click","b":"fourth"})),
            Err(Refused::Invalid(_))
        ));
        let long = "a".repeat(MAX_TEXT + 1);
        assert!(matches!(
            go(&mut s, &sink, json!({"t":"text","s":long})),
            Err(Refused::Invalid(_))
        ));
        assert!(sink.actions.lock().unwrap().is_empty());
    }
}
