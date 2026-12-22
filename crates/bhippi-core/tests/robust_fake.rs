//! Harness robustness end to end (docs/harness-plan.md H1): the core with the
//! real Claude and Codex adapters running `bhippi-fake-agent`. The fake's
//! prompt words pick what goes wrong: `flaky` / `overloaded` (a 529),
//! `quietturn` (3 s without a word), `samecall` (the same failing call three
//! times), `auth` (signed out), `crash` (the CLI exits mid-turn).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::{ClaudeAdapter, CodexAdapter};
use bhippi_core::{
    AccountError, ChatSettings, ChatTarget, Core, CoreOptions, CoreUpdate, DEFAULT_COOLDOWN_SECS,
    SecretStore, SystemClock, robust,
};
use bhippi_protocol::{AgentEvent, ChatStatus, HarnessNotice};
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

struct NoKeys;

impl SecretStore for NoKeys {
    fn set(&self, _: &str, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
    fn get(&self, _: &str) -> Result<Option<String>, AccountError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
}

struct Harness {
    core: Core,
    updates: Receiver<CoreUpdate>,
    chat: ChatTarget,
    store: Arc<Mutex<Store>>,
    root: PathBuf,
}

impl Harness {
    /// `settings`: harness settings written before the core starts.
    fn new(name: &str, settings: &[(&str, &str)]) -> Self {
        let root =
            std::env::temp_dir().join(format!("bhippi-robust-fake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        for (key, value) in settings {
            store.set_setting(key, value).unwrap();
        }
        let project = store.add_project(&work.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let chat = ChatTarget {
            chat_id: chat.id,
            agent_id: "claude".into(),
            cwd: work,
            settings: ChatSettings::default(),
        };
        let fake = fake_agent().to_string_lossy().into_owned();
        let claude = ClaudeAdapter::with_command(fake.clone(), ["claude-stream"]);
        let codex = CodexAdapter::with_command(fake, ["codex-app-server"]);
        let options = CoreOptions {
            clock: Arc::new(SystemClock),
            secrets: Arc::new(NoKeys),
            default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
        };
        let store = Arc::new(Mutex::new(store));
        let (core, updates) =
            Core::with_options(store.clone(), vec![Arc::new(claude), Arc::new(codex)], options)
                .unwrap();
        core.set_retry_backoff(Duration::from_millis(50));
        Self { core, updates, chat, store, root }
    }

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

    fn send(&self, text: &str) -> Vec<AgentEvent> {
        self.core.send_message(self.chat.clone(), text.into());
        self.until(settled)
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn settled(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
}

fn notices(events: &[AgentEvent]) -> Vec<&HarnessNotice> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Harness { notice } => Some(notice),
            _ => None,
        })
        .collect()
}

fn errors(events: &[AgentEvent]) -> Vec<&AgentEvent> {
    events.iter().filter(|e| matches!(e, AgentEvent::Error { .. })).collect()
}

fn replies(events: &[AgentEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// H1.1: a 529 on the first try is sent again after a backoff; the chat
/// shows one quiet retry line and the answer, never the error.
#[test]
fn an_overloaded_turn_is_retried_and_answers_without_an_error() {
    let h = Harness::new("retry", &[]);
    let events = h.send("flaky hello");
    assert!(errors(&events).is_empty(), "{events:#?}");
    assert!(matches!(notices(&events)[..], [HarnessNotice::Retrying { attempt: 1, max: 3, .. }]));
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    assert!(!replies(&events).is_empty());
}

/// H1.1: retries stop at the setting; only then is the error shown.
#[test]
fn retries_stop_at_the_limit_and_then_show_the_error() {
    let h = Harness::new("giveup", &[(robust::RETRY_MAX_SETTING, "2")]);
    let events = h.send("overloaded");
    let retries = notices(&events);
    assert_eq!(retries.len(), 2, "{events:#?}");
    assert!(matches!(retries[1], HarnessNotice::Retrying { attempt: 2, max: 2, .. }));
    assert_eq!(errors(&events).len(), 1);
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Error }));

    // Retries off: the first error stands.
    let h = Harness::new("noretry", &[(robust::RETRY_MAX_SETTING, "0")]);
    let events = h.send("overloaded");
    assert!(notices(&events).is_empty());
    assert_eq!(errors(&events).len(), 1);
}

/// H1.1: Stop during the backoff ends the turn; nothing is sent again.
#[test]
fn stop_during_a_retry_wait_ends_the_turn() {
    let h = Harness::new("stopwait", &[]);
    h.core.set_retry_backoff(Duration::from_secs(30));
    h.core.send_message(h.chat.clone(), "overloaded".into());
    h.until(|e| matches!(e, AgentEvent::Harness { .. }));
    h.core.interrupt(&h.chat.chat_id);
    let events = h.until(settled);
    assert!(events.contains(&AgentEvent::TurnInterrupted), "{events:#?}");
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
}

/// H1.3: a turn that says nothing past the watchdog time gets a "gone
/// quiet" card (its process is still there), and goes on when it answers.
#[test]
fn a_silent_turn_is_reported_by_the_watchdog() {
    let h = Harness::new("silent", &[(robust::WATCHDOG_SETTING, "1")]);
    let events = h.send("quietturn please");
    assert!(
        notices(&events).iter().any(|n| matches!(n, HarnessNotice::Stalled { idle_secs: 1.. })),
        "{events:#?}"
    );
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
}

/// H1.3: the per-turn limit stops a turn that runs past it.
#[test]
fn a_turn_past_its_limit_is_stopped() {
    let h = Harness::new("limit", &[(robust::TURN_LIMIT_SETTING, "1")]);
    let events = h.send("quietturn please");
    assert!(
        notices(&events).iter().any(|n| matches!(n, HarnessNotice::TimeLimit { limit_secs: 1 })),
        "{events:#?}"
    );
    assert!(events.contains(&AgentEvent::TurnInterrupted));
}

/// H1.4: the same failing call three times is shown once, and the next
/// message to the agent opens with the nudge.
#[test]
fn a_repeated_failing_call_is_a_loop_and_nudges_the_next_message() {
    let h = Harness::new("loop", &[]);
    let events = h.send("samecall it");
    let loops: Vec<_> =
        notices(&events).into_iter().filter(|n| matches!(n, HarnessNotice::Loop { .. })).collect();
    assert_eq!(loops.len(), 1, "one notice per turn: {events:#?}");
    let events = h.send("info");
    assert!(replies(&events).contains("you repeated the same step"), "{}", replies(&events));
    // Only once.
    let events = h.send("info");
    assert!(!replies(&events).contains("you repeated the same step"));
}

/// H1.6: a sign-in that ran out stops the turn with one card (no raw error,
/// no account notice), and the turn goes again once the agent is signed in.
#[test]
fn an_expired_sign_in_shows_one_card_and_resumes_after_sign_in() {
    let h = Harness::new("auth", &[]);
    let events = h.send("auth please");
    assert!(errors(&events).is_empty(), "{events:#?}");
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::AccountExhausted { .. })));
    assert!(matches!(
        notices(&events)[..],
        [HarnessNotice::SignInNeeded { agent, account: None }] if agent == "Claude Code"
    ));
    h.core.signed_in("claude");
    // The fake fails it again (its prompt says `auth`): it was sent again.
    let events = h.until(settled);
    assert!(
        notices(&events).iter().any(|n| matches!(n, HarnessNotice::SignInNeeded { .. })),
        "{events:#?}"
    );
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::UserMessage { .. })));
}

/// H1.7: a turn the agent's crash cut off is offered again, naming its message.
#[test]
fn a_crashed_turn_is_offered_for_a_rerun() {
    let h = Harness::new("crash", &[]);
    let events = h.send("crash now");
    let id = events.iter().find_map(|e| match e {
        AgentEvent::UserMessage { message_id, .. } => Some(message_id.clone()),
        _ => None,
    });
    let after = h.until(|e| matches!(e, AgentEvent::Harness { .. }));
    assert!(
        matches!(after.last(), Some(AgentEvent::Harness { notice: HarnessNotice::CutOff { message_id } }) if *message_id == id),
        "{events:#?} {after:#?}"
    );
}

/// H1.7: a turn the last run of Bhippi left running is offered again.
#[test]
fn a_turn_left_running_by_the_last_run_is_offered_again() {
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project("C:/nowhere").unwrap();
    let chat = store.create_chat(&project.id, "claude").unwrap();
    let message = AgentEvent::UserMessage {
        message_id: "m-1".into(),
        text: "build it".into(),
        files: Vec::new(),
    };
    store.append_event(&chat.id, &message).unwrap();
    store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Running }).unwrap();
    let store = Arc::new(Mutex::new(store));
    let (_core, _updates) = Core::new(store.clone(), Vec::new()).unwrap();
    let events = store.lock().unwrap().list_events(&chat.id).unwrap();
    assert_eq!(
        events.last(),
        Some(&AgentEvent::Harness {
            notice: HarnessNotice::CutOff { message_id: Some("m-1".into()) }
        })
    );
}

/// H1.2: with the fallback set, a turn whose agent has no usable account
/// continues on the next agent, which the chat then uses.
#[test]
fn a_used_up_agent_falls_back_to_the_next_one() {
    let h = Harness::new("fallback", &[(robust::FALLBACK_SETTING, "codex")]);
    used_up_claude(&h);
    let events = h.send("hello there");
    assert!(
        notices(&events)
            .iter()
            .any(|n| matches!(n, HarnessNotice::FellBack { to, .. } if to == "Codex")),
        "{events:#?}"
    );
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    assert!(!replies(&events).is_empty());
    let chat = h.store.lock().unwrap().chat(&h.chat.chat_id).unwrap().unwrap();
    assert_eq!(chat.agent_id, "codex");
}

/// H1.2: with the fallback turned off, the first time it would have helped
/// the chat says once that it exists.
#[test]
fn without_a_fallback_the_chat_says_once_that_it_exists() {
    let h = Harness::new("offer", &[(robust::FALLBACK_SETTING, robust::FALLBACK_OFF)]);
    used_up_claude(&h);
    h.core.send_message(h.chat.clone(), "hello".into());
    let events = h.until(|e| matches!(e, AgentEvent::NoAccountAvailable { .. }));
    assert!(matches!(notices(&events)[..], [HarnessNotice::FallbackOffer { .. }]), "{events:#?}");
    h.core.interrupt(&h.chat.chat_id);
    h.until(settled);
    h.core.send_message(h.chat.clone(), "hello".into());
    let events = h.until(|e| matches!(e, AgentEvent::NoAccountAvailable { .. }));
    assert!(notices(&events).is_empty(), "only once: {events:#?}");
}

/// H1.2 (owner, 2026-12-22): with nothing set, a used-up agent moves to
/// another agent that is on by itself, so the chat never just stops.
#[test]
fn by_default_a_used_up_agent_moves_to_another_provider() {
    let h = Harness::new("auto-fallback", &[]);
    used_up_claude(&h);
    let events = h.send("hello there");
    assert!(
        notices(&events).iter().any(|n| matches!(n, HarnessNotice::FellBack { .. })),
        "{events:#?}"
    );
    assert!(!replies(&events).is_empty());
    let chat = h.store.lock().unwrap().chat(&h.chat.chat_id).unwrap().unwrap();
    assert_ne!(chat.agent_id, "claude");
}

/// Claude's only usable account is out of its limit (resets in an hour).
fn used_up_claude(h: &Harness) {
    let account =
        h.core.create_profile_account("claude", "Only", &h.root.join("accounts")).unwrap();
    let dir = account.profile_dir.clone().unwrap();
    let login = serde_json::json!({ "email": "only@example.test", "subscriptionType": "max" });
    std::fs::write(dir.join("fake-login.json"), login.to_string()).unwrap();
    std::fs::write(dir.join("fake-limit"), "").unwrap();
    h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    let default = h
        .core
        .accounts("claude")
        .into_iter()
        .find(|s| s.account.kind == bhippi_protocol::AccountKind::Default)
        .unwrap();
    h.core.set_account_enabled(&default.account.id, false).unwrap();
}
