//! What the start-up reports to the launch splash while the app window is
//! made behind it: a status line per real step, the agents found, and when
//! the window is ready to be seen. Anything may report from anywhere; with
//! no splash listening (it is off, or already gone) a report does nothing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use async_channel::{Receiver, Sender};
use bhippi_core::AgentInfo;

#[derive(Clone)]
pub enum BootEvent {
    /// A step started or finished.
    Line(String),
    /// Agent detection answered, with its line.
    Agents(String),
    /// The app window has drawn its first frames (still cloaked): the
    /// splash may open onto it.
    AppReady { window: gpui::AnyWindowHandle, hwnd: isize },
}

static LISTENER: Mutex<Option<Sender<BootEvent>>> = Mutex::new(None);
/// The splash has uncloaked the app window.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// A splash starts listening; reports go to it until [`end`].
pub fn listen() -> Receiver<BootEvent> {
    let (tx, rx) = async_channel::unbounded();
    *LISTENER.lock().unwrap_or_else(PoisonError::into_inner) = Some(tx);
    rx
}

/// The splash is gone: later reports are dropped.
pub fn end() {
    LISTENER.lock().unwrap_or_else(PoisonError::into_inner).take();
}

fn send(event: BootEvent) -> bool {
    let listener = LISTENER.lock().unwrap_or_else(PoisonError::into_inner);
    listener.as_ref().is_some_and(|tx| tx.try_send(event).is_ok())
}

/// The splash has shown the app window.
pub fn shown() {
    SHOWN.store(true, Ordering::SeqCst);
}

/// Whether the splash has shown the app window (the start-up's watchdog
/// shows it itself if not).
pub fn was_shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// A status line for the splash's corner.
pub fn say(line: impl Into<String>) {
    send(BootEvent::Line(line.into()));
}

/// Agent detection answered.
pub fn agents(found: &[AgentInfo]) {
    agents_said(agents_line(found));
}

/// Agent detection answered with `line` (see [`agents_line`]).
pub fn agents_said(line: String) {
    send(BootEvent::Agents(line));
}

/// The app window is drawn and waiting under the splash. `false` when no
/// splash took it, so the caller shows the window itself.
pub fn app_ready(window: gpui::AnyWindowHandle, hwnd: isize) -> bool {
    send(BootEvent::AppReady { window, hwnd })
}

/// "Agents · Claude Code ✓  Codex ✓": the two main agents always, ticked
/// when installed, and how many others were found.
pub fn agents_line(found: &[AgentInfo]) -> String {
    let mut parts = Vec::new();
    let mut others = 0;
    for agent in found {
        let installed = agent.install.is_some();
        match agent.id.as_str() {
            "claude" | "codex" => {
                parts.push(format!("{} {}", agent.display_name, if installed { "✓" } else { "✗" }));
            }
            _ if installed && agent.id != crate::workspace::DEMO_AGENT => others += 1,
            _ => {}
        }
    }
    if others > 0 {
        parts.push(format!("+{others}"));
    }
    if parts.is_empty() {
        "Agents · none found".into()
    } else {
        format!("Agents · {}", parts.join("  "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, name: &str, installed: bool) -> AgentInfo {
        AgentInfo {
            id: id.into(),
            display_name: name.into(),
            install: installed.then(|| bhippi_protocol::Install {
                path: std::path::PathBuf::from("x"),
                version: None,
                logged_in: None,
            }),
        }
    }

    #[test]
    fn the_agents_line_ticks_the_main_two_and_counts_the_rest() {
        let found = [
            agent("claude", "Claude Code", true),
            agent("codex", "Codex", false),
            agent("gemini", "Gemini CLI", true),
            agent("qwen", "Qwen Code", false),
            agent(crate::workspace::DEMO_AGENT, "Demo agent", true),
        ];
        assert_eq!(agents_line(&found), "Agents · Claude Code ✓  Codex ✗  +1");
        assert_eq!(agents_line(&[]), "Agents · none found");
    }

    #[test]
    fn reports_go_nowhere_without_a_splash() {
        // Nothing listens in tests unless one starts.
        say("ignored");
        let rx = listen();
        say("Opening your data…");
        say("Opening your data…");
        end();
        say("after");
        let got: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(got.len(), 2);
        assert!(matches!(&got[0], BootEvent::Line(l) if l == "Opening your data…"));
    }
}
