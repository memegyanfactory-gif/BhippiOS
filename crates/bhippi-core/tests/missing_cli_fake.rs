//! A CLI that is missing when a message is sent, the way Claude Code is for
//! a few seconds while it updates itself (its package folder is replaced):
//! the core with the real Claude and ACP adapters, whose program is a copy of
//! `bhippi-fake-agent` that only appears after a delay, or never.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::{AcpAdapter, AcpAgentConfig, ClaudeAdapter};
use bhippi_core::{ChatSettings, ChatTarget, Core, CoreUpdate, waiting_for_cli_text};
use bhippi_protocol::{AgentAdapter, AgentEvent, ChatStatus};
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
    root: PathBuf,
}

impl Harness {
    /// A core with one agent whose program is `program(root)`, missing for now.
    fn new(
        name: &str,
        agent_id: &str,
        adapter: impl FnOnce(&Path) -> Arc<dyn AgentAdapter>,
    ) -> Self {
        let root =
            std::env::temp_dir().join(format!("bhippi-missing-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(&work.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, agent_id).unwrap();
        let chat = ChatTarget {
            chat_id: chat.id,
            agent_id: agent_id.into(),
            cwd: work,
            settings: ChatSettings::default(),
        };
        let adapter = adapter(&root);
        let (core, updates) = Core::new(Arc::new(Mutex::new(store)), vec![adapter]).unwrap();
        Self { core, updates, chat, root }
    }

    /// Where the agent's program goes (`bhippi-fake-agent` copied there).
    fn program(root: &Path) -> PathBuf {
        root.join("bin").join(format!("agent-cli{}", std::env::consts::EXE_SUFFIX))
    }

    /// Puts the program in place after `delay`, as an update finishing would.
    fn install_after(&self, delay: Duration) {
        let to = Self::program(&self.root);
        let from = fake_agent().to_path_buf();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            // Written beside it and renamed, so a look never sees half a file.
            let part = to.with_extension("part");
            std::fs::copy(&from, &part).unwrap();
            std::fs::rename(&part, &to).unwrap();
        });
    }

    fn send(&self, text: &str) {
        self.core.send_message(self.chat.clone(), text.into());
    }

    /// The chat's events until its turn ends (idle or error).
    fn until_done(&self) -> Vec<AgentEvent> {
        let deadline = Instant::now() + TIMEOUT;
        let mut seen = Vec::new();
        loop {
            match self.updates.try_recv() {
                Ok(update) if update.chat_id == self.chat.chat_id => {
                    let done = matches!(
                        update.event,
                        AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error }
                    );
                    seen.push(update.event);
                    if done {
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
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn claude(root: &Path) -> Arc<dyn AgentAdapter> {
    Arc::new(ClaudeAdapter::with_command(
        Harness::program(root).to_string_lossy(),
        ["claude-stream"],
    ))
}

fn acp(root: &Path) -> Arc<dyn AgentAdapter> {
    Arc::new(AcpAdapter::new(AcpAgentConfig::new(
        "fake",
        "Fake Agent",
        Harness::program(root).to_string_lossy(),
        Vec::<String>::new(),
    )))
}

fn activities(events: &[AgentEvent]) -> Vec<Option<String>> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Activity { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn errors(events: &[AgentEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Error { message, .. } => Some(message.as_str()),
            _ => None,
        })
        .collect()
}

/// The CLI is being updated when the message is sent and is back 2 s later:
/// the message goes through with no action from the user, and meanwhile the
/// chat says it is waiting.
#[test]
fn a_cli_that_appears_while_the_message_waits_gets_it() {
    for (name, id, adapter, shown) in [
        ("claude", "claude", claude as fn(&Path) -> Arc<dyn AgentAdapter>, "Claude Code"),
        ("acp", "fake", acp, "Fake Agent"),
    ] {
        let h = Harness::new(name, id, adapter);
        assert!(h.core.locate_agents().recv_blocking().unwrap()[0].1.is_none(), "{name}");
        h.install_after(Duration::from_secs(2));
        let started = Instant::now();
        h.send("hi");
        let seen = h.until_done();
        assert!(errors(&seen).is_empty(), "{name}: {seen:#?}");
        assert!(
            seen.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })),
            "{name}: the agent answered: {seen:#?}"
        );
        assert!(started.elapsed() >= Duration::from_secs(2), "{name}");
        // "… is updating… waiting for it", then cleared.
        assert_eq!(
            activities(&seen).first().cloned().flatten(),
            Some(waiting_for_cli_text(shown)),
            "{name}"
        );
        assert!(activities(&seen).contains(&None), "{name}: the waiting line is cleared");
        // A quick look now finds it.
        let located = h.core.locate_agents().recv_blocking().unwrap();
        assert_eq!(located[0].1.as_deref(), Some(Harness::program(&h.root).as_path()), "{name}");
    }
}

/// A CLI that never comes back: the clear "not found" error, only once the
/// wait is over, and with no stray spaces in it.
#[test]
fn a_cli_that_never_appears_fails_after_the_wait() {
    let h = Harness::new("never", "claude", claude);
    h.core.set_missing_cli_wait(Duration::from_secs(2));
    let started = Instant::now();
    h.send("hi");
    let seen = h.until_done();
    assert!(started.elapsed() >= Duration::from_secs(2));
    let errors = errors(&seen);
    assert_eq!(
        errors,
        ["Claude Code wasn't found in PATH or its usual install folders. Install it or set \
             its path in Settings › Providers."]
    );
    assert!(!errors[0].contains("  "), "no stray spaces: {:?}", errors[0]);
    assert_eq!(
        activities(&seen),
        [Some(waiting_for_cli_text("Claude Code")), None],
        "waiting, then cleared before the error"
    );
}
