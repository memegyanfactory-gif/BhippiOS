//! Landing gates end to end (harness plan H2): the core with the real Claude
//! adapter running `bhippi-fake-agent claude-stream`. A turn that ticks a
//! plan box without evidence, names a file that is not there and claims a
//! test run it never made gets a failed landing check, and the agent gets
//! one follow-up; the follow-up's own turn never sends another.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::ClaudeAdapter;
use bhippi_core::landing::FOLLOW_UP_TAG;
use bhippi_core::{ChatSettings, ChatTarget, Core, CoreUpdate};
use bhippi_protocol::{AgentEvent, ChatStatus, LandingKind};
use bhippi_store::Store;

const TIMEOUT: Duration = Duration::from_secs(60);

fn fake_agent() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args(["build", "-p", "bhippi-fake-agent", "--message-format=json"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()
            .expect("run cargo build for the fake agent");
        assert!(output.status.success(), "building bhippi-fake-agent failed");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|m| {
                m["reason"] == "compiler-artifact" && m["target"]["name"] == "bhippi-fake-agent"
            })
            .find_map(|m| m["executable"].as_str().map(PathBuf::from))
            .expect("cargo reported no bhippi-fake-agent executable")
    })
}

struct Harness {
    core: Core,
    updates: Receiver<CoreUpdate>,
    chat: ChatTarget,
    store: Arc<Mutex<Store>>,
    root: PathBuf,
}

impl Harness {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("bhippi-landing-fake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("NOTES.md"), "- [x] Ship it\n").unwrap();
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(&work.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let chat = ChatTarget {
            chat_id: chat.id,
            agent_id: "claude".into(),
            cwd: work,
            settings: ChatSettings::default(),
        };
        let adapter =
            ClaudeAdapter::with_command(fake_agent().to_string_lossy(), ["claude-stream"]);
        let store = Arc::new(Mutex::new(store));
        let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
        Self { core, updates, chat, store, root }
    }

    /// The chat's events until `done` matches one (that one included).
    fn until(&self, done: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
        let deadline = Instant::now() + TIMEOUT;
        let mut seen = Vec::new();
        loop {
            match self.updates.try_recv() {
                Ok(update) if update.chat_id == self.chat.chat_id => {
                    let stop = done(&update.event);
                    seen.push(update.event);
                    if stop {
                        return seen;
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    assert!(Instant::now() < deadline, "timed out; saw {seen:#?}");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    /// Every event of the chat in the store.
    fn stored(&self) -> Vec<AgentEvent> {
        self.store.lock().unwrap().list_events(&self.chat.chat_id).unwrap()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn is_landing(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::LandingCheck { .. })
}

fn reply_is(text: &'static str) -> impl Fn(&AgentEvent) -> bool {
    move |e| matches!(e, AgentEvent::MessageDone { text: t, .. } if t.contains(text))
}

#[test]
fn a_failed_gate_asks_the_agent_once() {
    let h = Harness::new("once");
    h.core.send_message(h.chat.clone(), "landing".into());
    let events = h.until(is_landing);
    let Some(AgentEvent::LandingCheck { ok, checks }) = events.last() else { unreachable!() };
    assert!(!ok, "{checks:#?}");
    let failed = |kind| checks.iter().any(|c| c.kind == kind && !c.ok);
    assert!(failed(LandingKind::Files), "src/ghost.rs is missing: {checks:#?}");
    assert!(failed(LandingKind::Plan), "the box has no evidence: {checks:#?}");
    assert!(failed(LandingKind::Claims), "no test run: {checks:#?}");

    // One follow-up, answered; its turn sends no other.
    h.until(reply_is("Fixed: the evidence is now written."));
    h.until(|e| matches!(e, AgentEvent::Status { status: ChatStatus::Idle }));
    std::thread::sleep(Duration::from_millis(500));
    let stored = h.stored();
    let follow_ups = stored
        .iter()
        .filter(|e| {
            matches!(e, AgentEvent::UserMessage { text, .. } if text.starts_with(FOLLOW_UP_TAG))
        })
        .count();
    assert_eq!(follow_ups, 1, "{stored:#?}");
    assert_eq!(stored.iter().filter(|e| is_landing(e)).count(), 1, "{stored:#?}");
}

#[test]
fn gates_switched_off_check_nothing() {
    let h = Harness::new("off");
    h.store.lock().unwrap().set_setting(bhippi_core::landing::ENABLED_KEY, "off").unwrap();
    h.core.send_message(h.chat.clone(), "landing".into());
    h.until(|e| matches!(e, AgentEvent::Status { status: ChatStatus::Idle }));
    std::thread::sleep(Duration::from_millis(500));
    let stored = h.stored();
    assert!(!stored.iter().any(is_landing), "{stored:#?}");
    let users = stored.iter().filter(|e| matches!(e, AgentEvent::UserMessage { .. })).count();
    assert_eq!(users, 1);
}
