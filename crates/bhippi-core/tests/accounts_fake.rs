//! Several Claude accounts end to end: the core with the real Claude adapter
//! running `bhippi-fake-agent claude-stream`. Each separate sign-in gets its
//! own `CLAUDE_CONFIG_DIR`; the fake reads its "login" and "used up" state
//! from that folder, so these tests see exactly the environment each
//! account's process ran with.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::ClaudeAdapter;
use bhippi_core::{
    AccountError, AccountState, ChatSettings, ChatTarget, Core, CoreOptions, CoreUpdate,
    DEFAULT_COOLDOWN_SECS, SecretStore, SystemClock,
};
use bhippi_protocol::{AgentEvent, ChatStatus, ExhaustedReason};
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

/// No API keys in these tests (and never the real Credential Manager).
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
    root: PathBuf,
}

impl Harness {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir()
            .join(format!("bhippi-accounts-fake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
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
        let options = CoreOptions {
            clock: Arc::new(SystemClock),
            secrets: Arc::new(NoKeys),
            default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
        };
        let (core, updates) =
            Core::with_options(Arc::new(Mutex::new(store)), vec![Arc::new(adapter)], options)
                .unwrap();
        Self { core, updates, chat, root }
    }

    /// A separate sign-in whose folder holds a (fake) login as `email`.
    fn signed_in_profile(&self, label: &str, email: &str) -> bhippi_protocol::Account {
        let account =
            self.core.create_profile_account("claude", label, &self.root.join("accounts")).unwrap();
        let dir = account.profile_dir.clone().unwrap();
        let login = serde_json::json!({ "email": email, "subscriptionType": "max" });
        std::fs::write(dir.join("fake-login.json"), login.to_string()).unwrap();
        account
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
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn idle(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
}

fn replies(events: &[AgentEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn each_account_runs_and_signs_in_with_its_own_folder() {
    let h = Harness::new("env");
    let work = h.signed_in_profile("Work", "work@example.test");
    let home = h.signed_in_profile("Home", "home@example.test");
    let work_dir = work.profile_dir.clone().unwrap();

    // Asking each CLI who it is reads that account's folder only.
    for account in [&work, &home] {
        let report = h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
        assert_eq!(report.logged_in, Some(true));
    }
    let statuses = h.core.accounts("claude");
    let find = |id: &str| statuses.iter().find(|s| s.account.id == id).unwrap();
    assert_eq!(find(&work.id).state, AccountState::Ready, "the check cleared needs-sign-in");
    let email = |id: &str| find(id).account.identity.clone().and_then(|i| i.email);
    assert_eq!(email(&work.id).as_deref(), Some("work@example.test"));
    assert_eq!(email(&home.id).as_deref(), Some("home@example.test"));
    assert_eq!(find(&work.id).account.identity.clone().unwrap().plan.as_deref(), Some("Max"));
    assert_eq!(bhippi_core::duplicate_of(&find(&work.id).account, &[]), None);

    // A chat on Work: its CLI runs with Work's folder.
    let default = statuses.iter().find(|s| s.account.kind == bhippi_protocol::AccountKind::Default);
    h.core.set_account_enabled(&default.unwrap().account.id, false).unwrap();
    h.core.set_account_enabled(&home.id, false).unwrap();
    h.core.send_message(h.chat.clone(), "info".into());
    let events = h.until(idle);
    let reply = replies(&events).join("\n");
    assert!(
        reply.contains(&format!("config_dir={}", work_dir.to_string_lossy())),
        "the CLI ran in Work's folder: {reply}"
    );
    assert_eq!(h.core.chat_account(&h.chat.chat_id).unwrap().account.id, work.id);

    // Signing Work out removes its login only.
    h.core.sign_out_account(&work.id).recv_blocking().unwrap().unwrap();
    assert!(!work_dir.join("fake-login.json").exists());
    assert!(home.profile_dir.unwrap().join("fake-login.json").exists());
    let work_now = h.core.account_by_id(&work.id).unwrap();
    assert!(work_now.needs_login && work_now.identity.is_none());
}

/// Only the separate sign-ins take turns (the CLI's own sign-in is off).
fn profiles_only(h: &Harness) {
    let default = h
        .core
        .accounts("claude")
        .into_iter()
        .find(|s| s.account.kind == bhippi_protocol::AccountKind::Default)
        .unwrap();
    h.core.set_account_enabled(&default.account.id, false).unwrap();
}

fn errors(events: &[AgentEvent]) -> Vec<&AgentEvent> {
    events.iter().filter(|e| matches!(e, AgentEvent::Error { .. })).collect()
}

/// The reply to `info` names the folder the CLI ran in and what it resumed.
fn ran_in(reply: &str, dir: &Path, resumed: bool) {
    assert!(reply.contains(&format!("config_dir={}", dir.to_string_lossy())), "{reply}");
    let resume = reply.lines().find_map(|l| l.strip_prefix("resume=")).unwrap_or_default();
    assert_eq!(!resume.is_empty(), resumed, "{reply}");
}

/// Picking the other account's tile and sending: the first message must run
/// there. (It failed with "No conversation found with session ID": the first
/// account's session id was resumed in the second account's folder.)
#[test]
fn the_first_message_after_picking_another_account_runs_there() {
    let h = Harness::new("pick");
    let first = h.signed_in_profile("First", "first@example.test");
    let second = h.signed_in_profile("Second", "second@example.test");
    for account in [&first, &second] {
        h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    }
    profiles_only(&h);
    let (first_dir, second_dir) =
        (first.profile_dir.clone().unwrap(), second.profile_dir.clone().unwrap());

    let on = |account: &bhippi_protocol::Account| {
        assert_eq!(h.core.chat_account(&h.chat.chat_id).unwrap().account.id, account.id);
    };
    // (Plain messages first: the summary of an `info` reply would hold the
    // fake's other keywords.)
    h.core.send_message(h.chat.clone(), "hello".into());
    assert!(errors(&h.until(idle)).is_empty());
    on(&first);
    assert!(first_dir.join("fake-sessions").is_dir());

    // The other tile, then a message at once.
    h.core.set_chat_account(&h.chat.chat_id, Some(&second.id)).unwrap();
    h.core.send_message(h.chat.clone(), "info".into());
    let events = h.until(idle);
    assert!(errors(&events).is_empty(), "the first message failed: {events:#?}");
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    let reply = replies(&events).join("\n");
    ran_in(&reply, &second_dir, false);
    assert!(reply.contains("[Continuing an earlier conversation]"), "{reply}");
    on(&second);

    // And back, again at the first try.
    h.core.set_chat_account(&h.chat.chat_id, Some(&first.id)).unwrap();
    h.core.send_message(h.chat.clone(), "hello".into());
    let events = h.until(idle);
    assert!(errors(&events).is_empty(), "{events:#?}");
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    on(&first);
}

#[test]
fn manual_pick_does_not_fail_over_on_limit() {
    let h = Harness::new("pinned");
    let first = h.signed_in_profile("First", "first@example.test");
    let second = h.signed_in_profile("Second", "second@example.test");
    profiles_only(&h);
    h.core.set_chat_account(&h.chat.chat_id, Some(&first.id)).unwrap();
    std::fs::write(first.profile_dir.unwrap().join("fake-limit"), "").unwrap();
    h.core.send_message(h.chat.clone(), "info".into());
    let events = h.until(|e| {
        matches!(e, AgentEvent::Status { status: ChatStatus::Error | ChatStatus::Idle })
    });
    assert!(events.iter().any(|e| matches!(e, AgentEvent::AccountExhausted { .. })));
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::AccountSwitched { .. })));
    assert_eq!(h.core.next_account(&h.chat.chat_id, "claude").unwrap().id, first.id);
    assert!(!second.profile_dir.unwrap().join("fake-sessions").exists());
}

/// A session its CLI no longer has (deleted, or kept under another sign-in):
/// the chat starts a new one by itself instead of failing the message.
#[test]
fn a_session_the_cli_cannot_resume_starts_fresh_without_an_error() {
    let h = Harness::new("lost");
    let only = h.signed_in_profile("Only", "only@example.test");
    h.core.check_account(&only.id).recv_blocking().unwrap().unwrap();
    profiles_only(&h);
    let dir = only.profile_dir.clone().unwrap();
    h.core.send_message(h.chat.clone(), "hello".into());
    assert!(errors(&h.until(idle)).is_empty());

    // The CLI's sessions are gone, and the next message needs a new process.
    std::fs::remove_dir_all(dir.join("fake-sessions")).unwrap();
    let mut target = h.chat.clone();
    target.settings.effort = Some("high".into());
    h.core.send_message(target, "info".into());
    let events = h.until(idle);
    assert!(errors(&events).is_empty(), "{events:#?}");
    assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    let reply = replies(&events).join("\n");
    ran_in(&reply, &dir, false);
    assert!(reply.contains("[Continuing an earlier conversation]"), "{reply}");
}

#[test]
fn a_used_up_account_hands_the_chat_to_the_next_one() {
    let h = Harness::new("switch");
    let first = h.signed_in_profile("First", "first@example.test");
    let second = h.signed_in_profile("Second", "second@example.test");
    for account in [&first, &second] {
        h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    }
    // Only the two separate sign-ins take turns, First first.
    let default = h
        .core
        .accounts("claude")
        .into_iter()
        .find(|s| s.account.kind == bhippi_protocol::AccountKind::Default)
        .unwrap();
    h.core.set_account_enabled(&default.account.id, false).unwrap();
    // First is out of its 5-hour limit.
    std::fs::write(first.profile_dir.clone().unwrap().join("fake-limit"), "").unwrap();

    h.core.send_message(h.chat.clone(), "info".into());
    let events = h.until(|e| matches!(e, AgentEvent::AccountSwitched { .. }));
    match events.last().unwrap() {
        AgentEvent::AccountSwitched { from, to, reason, resets_at } => {
            assert_eq!((from.as_str(), to.as_str()), ("First", "Second"));
            assert_eq!(*reason, ExhaustedReason::UsageLimit);
            assert!(resets_at.is_some(), "the CLI's reset time is kept");
        }
        other => panic!("expected a switch, got {other:?}"),
    }
    let events = h.until(idle);
    let reply = replies(&events).join("\n");
    let second_dir = second.profile_dir.clone().unwrap();
    assert!(
        reply.contains(&format!("config_dir={}", second_dir.to_string_lossy())),
        "the turn went on in Second's folder: {reply}"
    );

    // The header, composer and Environment card read the chat's account.
    let shown = h.core.chat_account(&h.chat.chat_id).unwrap();
    assert_eq!(shown.account.id, second.id);
    assert_eq!(shown.account.shown_name(), "Second \u{b7} s\u{2022}\u{2022}\u{2022}@example.test");
    let first_now = h.core.accounts("claude").into_iter().find(|s| s.account.id == first.id);
    assert!(matches!(first_now.unwrap().state, AccountState::Exhausted { .. }));
}
