//! When the user takes the PC back: the pure decision behind computer
//! use's stop. The low-level mouse and keyboard hooks (`hooks`, Windows)
//! turn every input event into a [`RawEvent`]; [`StopDetector`] decides.
//!
//! Real input and Bhippi's own are told apart by how Windows marks them:
//! events sent with `SendInput` arrive with the hook's "injected" flag
//! (`LLMHF_INJECTED` / `LLKHF_INJECTED`, or the lower-integrity variants),
//! and every event Bhippi sends carries [`INJECT_TAG`] in `dwExtraInfo`.
//! Only events that are injected *and* tagged are Bhippi's; everything else
//! is the user, including input injected by other programs (a remote
//! desktop tool the user drives, for example).

use std::time::Instant;

use crate::guard::EscStop;

/// The `dwExtraInfo` on every input event Bhippi sends. Not in the range
/// Windows uses to mark pen and touch input (`0xFF5157xx`).
pub const INJECT_TAG: usize = 0x0B41_5050;
/// Pointer moves shorter than this (in pixels, from where the pointer last
/// was put) are jitter, not the user taking over.
pub const JITTER_PX: i32 = 8;
/// The Esc key's virtual-key code.
pub const VK_ESCAPE: u32 = 0x1B;

/// One input event as a low-level hook saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawEvent {
    pub kind: RawKind,
    /// Windows marked it as injected (`SendInput`), by any program.
    pub injected: bool,
    /// The event's `dwExtraInfo`.
    pub extra: usize,
    pub at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawKind {
    /// The pointer moved; where it is now (screen pixels).
    Move {
        x: i32,
        y: i32,
    },
    /// A mouse button went down.
    Button {
        x: i32,
        y: i32,
    },
    /// The wheel turned.
    Wheel {
        x: i32,
        y: i32,
    },
    Key {
        vk: u32,
        down: bool,
    },
}

impl RawEvent {
    /// Bhippi sent it (injected and tagged).
    pub fn is_ours(&self) -> bool {
        self.injected && self.extra == INJECT_TAG
    }
}

/// Why computer use stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopCause {
    MovedMouse,
    Clicked,
    Scrolled,
    EscTwice,
    StopButton,
    StopPhrase,
    TurnedOff,
    Other(String),
}

impl StopCause {
    /// As the chat says it: "Stopped: you moved the mouse".
    pub fn reason(&self) -> String {
        match self {
            Self::MovedMouse => "you moved the mouse".into(),
            Self::Clicked => "you clicked".into(),
            Self::Scrolled => "you used the mouse wheel".into(),
            Self::EscTwice => "you pressed Esc twice".into(),
            Self::StopButton => "you pressed Stop".into(),
            Self::StopPhrase => "you said the stop phrase".into(),
            Self::TurnedOff => "computer use was turned off".into(),
            Self::Other(why) => why.clone(),
        }
    }

    /// The user only took the mouse back (moved it, clicked, used the
    /// wheel): computer use pauses for the chat, its turn goes on. Every
    /// other cause is a hard stop that also ends the chat's turn.
    pub fn is_takeover(&self) -> bool {
        matches!(self, Self::MovedMouse | Self::Clicked | Self::Scrolled)
    }
}

/// Watches input while an agent is in control and says when the user takes over.
#[derive(Debug, Clone)]
pub struct StopDetector {
    /// Where the pointer was last put (by Bhippi, or by the user before
    /// the agent started acting).
    anchor: Option<(i32, i32)>,
    jitter: i32,
    esc: EscStop,
    esc_held: bool,
    /// Mouse use stops control only once the agent has acted (clicked,
    /// typed…); while it only looks, the user's mouse is theirs.
    armed: bool,
}

impl StopDetector {
    pub fn new(anchor: Option<(i32, i32)>) -> Self {
        Self { anchor, jitter: JITTER_PX, esc: EscStop::default(), esc_held: false, armed: true }
    }

    pub fn set_armed(&mut self, armed: bool) {
        self.armed = armed;
    }

    pub fn anchor(&self) -> Option<(i32, i32)> {
        self.anchor
    }

    fn far(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        let (dx, dy) = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
        dx * dx + dy * dy >= i64::from(self.jitter) * i64::from(self.jitter)
    }

    /// One event; `Some` when it means the user is taking the PC back.
    pub fn on_event(&mut self, event: &RawEvent) -> Option<StopCause> {
        if event.is_ours() {
            if let RawKind::Move { x, y } | RawKind::Button { x, y } | RawKind::Wheel { x, y } =
                event.kind
            {
                self.anchor = Some((x, y));
            }
            return None;
        }
        match event.kind {
            RawKind::Move { x, y } => {
                let anchor = *self.anchor.get_or_insert((x, y));
                if !self.armed {
                    self.anchor = Some((x, y));
                    return None;
                }
                // Not re-anchored on small moves: slow drift adds up.
                self.far(anchor, (x, y)).then_some(StopCause::MovedMouse)
            }
            RawKind::Button { x, y } => {
                if self.armed {
                    Some(StopCause::Clicked)
                } else {
                    self.anchor = Some((x, y));
                    None
                }
            }
            RawKind::Wheel { .. } => self.armed.then_some(StopCause::Scrolled),
            RawKind::Key { vk: VK_ESCAPE, down: true } => {
                // Holding Esc repeats key-downs; that is one press.
                if self.esc_held {
                    return None;
                }
                self.esc_held = true;
                self.esc.press(event.at).then_some(StopCause::EscTwice)
            }
            RawKind::Key { vk: VK_ESCAPE, down: false } => {
                self.esc_held = false;
                None
            }
            RawKind::Key { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    fn real(kind: RawKind, at: Instant) -> RawEvent {
        RawEvent { kind, injected: false, extra: 0, at }
    }

    fn ours(kind: RawKind, at: Instant) -> RawEvent {
        RawEvent { kind, injected: true, extra: INJECT_TAG, at }
    }

    fn mv(x: i32, y: i32) -> RawKind {
        RawKind::Move { x, y }
    }

    fn esc(down: bool) -> RawKind {
        RawKind::Key { vk: VK_ESCAPE, down }
    }

    #[test]
    fn our_own_events_never_stop() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(Some((100, 100)));
        assert_eq!(d.on_event(&ours(mv(900, 500), t0)), None);
        assert_eq!(d.on_event(&ours(RawKind::Button { x: 900, y: 500 }, t0)), None);
        assert_eq!(d.on_event(&ours(RawKind::Wheel { x: 900, y: 500 }, t0)), None);
        assert_eq!(d.on_event(&ours(esc(true), t0)), None);
        assert_eq!(d.on_event(&ours(esc(false), t0)), None);
        assert_eq!(d.on_event(&ours(esc(true), at(t0, 100))), None);
        // Our move re-anchors: the user's hand resting there is not a move.
        assert_eq!(d.anchor(), Some((900, 500)));
        assert_eq!(d.on_event(&real(mv(903, 502), at(t0, 200))), None);
    }

    #[test]
    fn injected_by_someone_else_counts_as_the_user() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(Some((0, 0)));
        let other = RawEvent { kind: mv(50, 0), injected: true, extra: 0, at: t0 };
        assert_eq!(d.on_event(&other), Some(StopCause::MovedMouse));
        // Tagged but not injected (a forged tag on real input) is the user too.
        let mut d = StopDetector::new(Some((0, 0)));
        let forged = RawEvent { kind: mv(50, 0), injected: false, extra: INJECT_TAG, at: t0 };
        assert_eq!(d.on_event(&forged), Some(StopCause::MovedMouse));
    }

    #[test]
    fn jitter_under_eight_pixels_is_ignored_but_drift_adds_up() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(Some((500, 500)));
        assert_eq!(d.on_event(&real(mv(503, 504), t0)), None, "5 px");
        assert_eq!(d.on_event(&real(mv(497, 495), t0)), None, "back and forth");
        assert_eq!(d.on_event(&real(mv(505, 505), t0)), None, "7.07 px");
        // Slowly creeping away: 8 px from the anchor stops it.
        assert_eq!(d.on_event(&real(mv(508, 500), t0)), Some(StopCause::MovedMouse));
        // A real flick stops at once.
        let mut d = StopDetector::new(Some((500, 500)));
        assert_eq!(d.on_event(&real(mv(560, 540), t0)), Some(StopCause::MovedMouse));
        // Without a known position the first event becomes the anchor.
        let mut d = StopDetector::new(None);
        assert_eq!(d.on_event(&real(mv(10, 10), t0)), None);
        assert_eq!(d.on_event(&real(mv(10, 30), t0)), Some(StopCause::MovedMouse));
    }

    #[test]
    fn real_clicks_and_wheel_stop_too() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(Some((1, 1)));
        assert_eq!(d.on_event(&real(RawKind::Button { x: 1, y: 1 }, t0)), Some(StopCause::Clicked));
        let mut d = StopDetector::new(Some((1, 1)));
        assert_eq!(d.on_event(&real(RawKind::Wheel { x: 1, y: 1 }, t0)), Some(StopCause::Scrolled));
    }

    #[test]
    fn before_the_agent_acts_the_mouse_is_the_users() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(Some((0, 0)));
        d.set_armed(false);
        assert_eq!(d.on_event(&real(mv(400, 300), t0)), None);
        assert_eq!(d.on_event(&real(RawKind::Button { x: 400, y: 300 }, t0)), None);
        // Armed: measured from where the user left the pointer.
        d.set_armed(true);
        assert_eq!(d.on_event(&real(mv(404, 303), t0)), None);
        assert_eq!(d.on_event(&real(mv(420, 300), t0)), Some(StopCause::MovedMouse));
        // Esc Esc works either way.
        let mut d = StopDetector::new(None);
        d.set_armed(false);
        assert_eq!(d.on_event(&real(esc(true), t0)), None);
        assert_eq!(d.on_event(&real(esc(false), t0)), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 300))), Some(StopCause::EscTwice));
    }

    #[test]
    fn esc_twice_within_a_second() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(None);
        assert_eq!(d.on_event(&real(esc(true), t0)), None);
        assert_eq!(d.on_event(&real(esc(false), at(t0, 80))), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 600))), Some(StopCause::EscTwice));
        // Too slow.
        let mut d = StopDetector::new(None);
        d.on_event(&real(esc(true), t0));
        d.on_event(&real(esc(false), at(t0, 50)));
        assert_eq!(d.on_event(&real(esc(true), at(t0, 1300))), None);
        d.on_event(&real(esc(false), at(t0, 1350)));
        assert_eq!(d.on_event(&real(esc(true), at(t0, 1900))), Some(StopCause::EscTwice));
    }

    #[test]
    fn a_held_esc_is_one_press_and_our_esc_does_not_count() {
        let t0 = Instant::now();
        let mut d = StopDetector::new(None);
        // Auto-repeat: key-downs without a key-up.
        assert_eq!(d.on_event(&real(esc(true), t0)), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 500))), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 530))), None);
        // The agent pressing Esc between the user's two is not a press.
        let mut d = StopDetector::new(None);
        assert_eq!(d.on_event(&ours(esc(true), t0)), None);
        assert_eq!(d.on_event(&ours(esc(false), t0)), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 100))), None);
        assert_eq!(d.on_event(&real(esc(false), at(t0, 150))), None);
        assert_eq!(d.on_event(&ours(esc(true), at(t0, 200))), None);
        assert_eq!(d.on_event(&ours(esc(false), at(t0, 210))), None);
        assert_eq!(d.on_event(&real(esc(true), at(t0, 400))), Some(StopCause::EscTwice));
        // Other keys are ignored.
        let mut d = StopDetector::new(None);
        assert_eq!(d.on_event(&real(RawKind::Key { vk: 0x41, down: true }, t0)), None);
    }

    #[test]
    fn reasons_read_well() {
        assert_eq!(StopCause::MovedMouse.reason(), "you moved the mouse");
        assert_eq!(StopCause::EscTwice.reason(), "you pressed Esc twice");
        assert_eq!(StopCause::Other("x".into()).reason(), "x");
    }

    #[test]
    fn mouse_use_is_a_takeover_and_the_rest_are_hard_stops() {
        for cause in [StopCause::MovedMouse, StopCause::Clicked, StopCause::Scrolled] {
            assert!(cause.is_takeover(), "{cause:?}");
            // Reads naturally after "Paused: ".
            assert!(cause.reason().starts_with("you "), "{cause:?}");
        }
        for cause in [
            StopCause::EscTwice,
            StopCause::StopButton,
            StopCause::StopPhrase,
            StopCause::TurnedOff,
            StopCause::Other("the stop watch could not start".into()),
        ] {
            assert!(!cause.is_takeover(), "{cause:?}");
        }
    }
}
