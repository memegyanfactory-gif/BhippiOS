use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{
    AdapterError, Capabilities, ChatOrigin, HandoffDirection, Install, TaskStatus, ToolKind,
};
use bhippi_store::NewAccount;

use super::*;

/// What the scripted agent does with each message it receives.
#[derive(Clone, Copy, PartialEq)]
enum Script {
    /// Streams "Hello, <text>" in two deltas, then finishes the turn.
    Reply,
    /// Asks for approval, then reports the decision it got.
    AskFirst,
    /// Goes to Running and closes the stream without finishing.
    DieMidTurn,
    /// Finishes one turn normally, then closes the stream.
    ReplyThenExit,
    /// Finishes one turn normally, then stops taking messages while its
    /// stream has not closed yet: a CLI exiting just as the next message
    /// arrives, before Bhippi has seen the exit.
    ReplyThenExitUnseen,
    /// Holds each turn open until the test calls [`Holds::finish`] (or
    /// [`Holds::crash`]) with the message's text. Messages starting with "ask"
    /// behave like [`Script::AskFirst`] instead.
    Hold,
}

/// Turns held open by [`Script::Hold`], keyed by message text.
#[derive(Default)]
struct Holds {
    open: Mutex<HashMap<String, Sender<()>>>,
    changed: std::sync::Condvar,
}

impl Holds {
    fn insert(&self, text: String, release: Sender<()>) {
        lock(&self.open).insert(text, release);
        self.changed.notify_all();
    }

    /// Waits until the agent is holding the turn for `text` (its process started
    /// and the message arrived), and returns its release handle.
    fn take(&self, text: &str) -> Sender<()> {
        let (mut open, timeout) = self
            .changed
            .wait_timeout_while(lock(&self.open), Duration::from_secs(5), |open| {
                !open.contains_key(text)
            })
            .unwrap();
        assert!(!timeout.timed_out(), "the agent never received {text:?}");
        open.remove(text).unwrap()
    }

    fn wait_held(&self, text: &str) {
        let release = self.take(text);
        self.insert(text.to_string(), release);
    }

    /// Ends the held turn normally.
    fn finish(&self, text: &str) {
        self.take(text).send_blocking(()).unwrap();
    }

    /// Kills the session mid-turn: the stream closes without the turn ending.
    fn crash(&self, text: &str) {
        drop(self.take(text));
    }
}

/// The environments `account_status` and `sign_out` ran with, in order.
type AuthCalls = Arc<Mutex<Vec<(&'static str, Vec<(String, String)>)>>>;

struct ScriptedAdapter {
    id: &'static str,
    script: Script,
    /// How many starts fail as "not installed" (`usize::MAX`: every one).
    fail_starts: Arc<std::sync::atomic::AtomicUsize>,
    /// Per account (keyed by the first env value, "" for the default
    /// sign-in): every message on it runs out with this reason and reset time.
    limits: Limits,
    /// Accounts (same keys) whose start fails for want of a sign-in.
    signed_out: Arc<Mutex<Vec<String>>>,
    starts: Arc<Mutex<Vec<StartOptions>>>,
    holds: Arc<Holds>,
    /// Every message text the agent received, in order.
    received: Arc<Mutex<Vec<String>>>,
    /// Every other command the sessions received, in order.
    controls: Arc<Mutex<Vec<SessionCommand>>>,
    /// The files attached to each message the agent received.
    files: Arc<Mutex<Vec<Vec<PathBuf>>>>,
    /// Each turn reports plan limits (`used_pct` 42) before it ends.
    report_limits: bool,
    /// Who each account (same keys) is signed in as; absent: signed out.
    logins: Arc<Mutex<HashMap<String, bhippi_protocol::AccountIdentity>>>,
    /// The environments `account_status` and `sign_out` ran with, in order.
    auth_calls: AuthCalls,
    account_limits: Arc<Mutex<Option<bhippi_protocol::AccountUsageLimits>>>,
    /// While set, starting a session never finishes (a slow CLI).
    hang_starts: Arc<std::sync::atomic::AtomicBool>,
    /// Rewinds and forks its own sessions (like Claude Code).
    native: bool,
    /// Takes messages mid-turn.
    steer: bool,
}

impl ScriptedAdapter {
    fn new(script: Script) -> Self {
        Self {
            id: "scripted",
            script,
            fail_starts: Arc::default(),
            limits: Arc::default(),
            signed_out: Arc::default(),
            starts: Arc::default(),
            holds: Arc::default(),
            received: Arc::default(),
            controls: Arc::default(),
            files: Arc::default(),
            report_limits: false,
            logins: Arc::default(),
            auth_calls: Arc::default(),
            account_limits: Arc::default(),
            hang_starts: Arc::default(),
            native: false,
            steer: false,
        }
    }
}

#[async_trait]
impl AgentAdapter for ScriptedAdapter {
    fn id(&self) -> &str {
        self.id
    }
    fn display_name(&self) -> &str {
        "Scripted"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rewind: self.native,
            fork: self.native,
            steer: self.steer,
            ..Capabilities::default()
        }
    }
    async fn detect(&self) -> Option<Install> {
        None
    }

    async fn account_status(
        &self,
        env: &[(String, String)],
    ) -> Result<bhippi_protocol::AccountStatusReport, AdapterError> {
        lock(&self.auth_calls).push(("status", env.to_vec()));
        let key = env.first().map(|(_, v)| v.clone()).unwrap_or_default();
        let identity = lock(&self.logins).get(&key).cloned();
        Ok(bhippi_protocol::AccountStatusReport { logged_in: Some(identity.is_some()), identity })
    }

    async fn usage_limits(
        &self,
        _env: &[(String, String)],
    ) -> Result<Option<bhippi_protocol::AccountUsageLimits>, AdapterError> {
        Ok(lock(&self.account_limits).clone())
    }

    async fn sign_out(&self, env: &[(String, String)]) -> Result<(), AdapterError> {
        lock(&self.auth_calls).push(("sign_out", env.to_vec()));
        let key = env.first().map(|(_, v)| v.clone()).unwrap_or_default();
        lock(&self.logins).remove(&key);
        Ok(())
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        {
            use std::sync::atomic::Ordering;
            let left = self.fail_starts.load(Ordering::SeqCst);
            if left > 0 {
                if left != usize::MAX {
                    self.fail_starts.store(left - 1, Ordering::SeqCst);
                }
                return Err(AdapterError::NotInstalled("scripted".into()));
            }
        }
        if self.hang_starts.load(std::sync::atomic::Ordering::SeqCst) {
            lock(&self.starts).push(opts);
            return std::future::pending().await;
        }
        let account_key = opts.env.first().map(|(_, v)| v.clone()).unwrap_or_default();
        if lock(&self.signed_out).contains(&account_key) {
            lock(&self.starts).push(opts);
            return Err(AdapterError::AuthRequired("not logged in".into()));
        }
        let limits = self.limits.clone();
        let session_number = {
            let mut starts = lock(&self.starts);
            starts.push(opts);
            starts.len()
        };
        let (commands_tx, commands) = async_channel::unbounded::<SessionCommand>();
        let (events, events_rx) = async_channel::unbounded();
        let script = self.script;
        let holds = self.holds.clone();
        let received = self.received.clone();
        let controls = self.controls.clone();
        let files = self.files.clone();
        let report_limits = self.report_limits;
        let native = self.native;

        tokio::spawn(async move {
            let status = |status| AgentEvent::Status { status };
            let _ = events
                .send(AgentEvent::SessionReady {
                    native_session_id: Some(format!("native-{session_number}")),
                })
                .await;

            while let Ok(command) = commands.recv().await {
                let input = match command {
                    SessionCommand::Send(input) => input,
                    SessionCommand::Dispose => return,
                    SessionCommand::RewindConversation { message_id } => {
                        let error = (!native).then(|| "cannot".to_string());
                        lock(&controls).push(SessionCommand::RewindConversation {
                            message_id: message_id.clone(),
                        });
                        let _ = events
                            .send(AgentEvent::ConversationRewound { message_id, error })
                            .await;
                        continue;
                    }
                    other => {
                        lock(&controls).push(other);
                        continue;
                    }
                };
                lock(&received).push(input.text.clone());
                lock(&files).push(input.files.clone());
                let limit = lock(&limits).get(&account_key).copied();
                if let Some((reason, resets_at)) = limit {
                    // As the real adapters do: a warning, the signal, then the turn fails.
                    let _ = events.send(status(ChatStatus::Running)).await;
                    let message = "limit reached".to_string();
                    let _ = events.send(AgentEvent::Error { message, fatal: false }).await;
                    let _ = events.send(AgentEvent::AccountExhausted { reason, resets_at }).await;
                    let _ = events.send(status(ChatStatus::Error)).await;
                    continue;
                }
                let ask = script == Script::AskFirst
                    || (script == Script::Hold && input.text.starts_with("ask"));
                let mut release = None;
                if script == Script::Hold && !ask {
                    let (tx, rx) = async_channel::bounded(1);
                    holds.insert(input.text.clone(), tx);
                    release = Some(rx);
                }
                let _ = events.send(status(ChatStatus::Running)).await;
                match script {
                    Script::DieMidTurn => return,
                    Script::Hold if !ask => {
                        let Some(release) = release else { return };
                        if release.recv().await.is_err() {
                            return;
                        }
                        // What came meanwhile; "read …" was read in time.
                        while let Ok(command) = commands.try_recv() {
                            if let SessionCommand::Steer { input, message_id, .. } = &command
                                && input.text.starts_with("read")
                            {
                                let message_id = message_id.clone();
                                let _ = events.send(AgentEvent::MessageRead { message_id }).await;
                            }
                            lock(&controls).push(command);
                        }
                        // The account ran out while it worked.
                        let limit = lock(&limits).get(&account_key).copied();
                        if let Some((reason, resets_at)) = limit {
                            let _ = events
                                .send(AgentEvent::AccountExhausted { reason, resets_at })
                                .await;
                            let _ = events.send(status(ChatStatus::Error)).await;
                            continue;
                        }
                        let text = format!("Hello, {}", input.text);
                        let _ = events
                            .send(AgentEvent::MessageDone { message_id: "m".into(), text })
                            .await;
                    }
                    Script::AskFirst | Script::Hold => {
                        let _ = events
                            .send(AgentEvent::ApprovalRequest {
                                approval_id: "ap-1".into(),
                                tool_call_id: None,
                                kind: ToolKind::Bash,
                                title: "run tests".into(),
                                detail: input.text.strip_prefix("saying ").map(str::to_string),
                            })
                            .await;
                        let _ = events.send(status(ChatStatus::Waiting)).await;
                        // Other commands while it waits (a mode switched
                        // mid-turn) are noted; the answer goes on.
                        let (approval_id, decision) = loop {
                            match commands.recv().await {
                                Ok(SessionCommand::Approve { approval_id, decision }) => {
                                    break (approval_id, decision);
                                }
                                Ok(SessionCommand::Dispose) | Err(_) => return,
                                Ok(other) => lock(&controls).push(other),
                            }
                        };
                        let _ = events.send(status(ChatStatus::Running)).await;
                        let text = format!("{approval_id}: {decision:?}");
                        let _ = events
                            .send(AgentEvent::MessageDone { message_id: "m".into(), text })
                            .await;
                    }
                    Script::Reply | Script::ReplyThenExit | Script::ReplyThenExitUnseen => {
                        // "fill N" reports N tokens of context in use.
                        let filled = input.text.strip_prefix("fill ");
                        if let Some(used) = filled.and_then(|n| n.parse().ok()) {
                            let _ = events
                                .send(AgentEvent::Usage {
                                    input_tokens: None,
                                    output_tokens: None,
                                    cache_tokens: None,
                                    cost_usd: None,
                                    context_used: Some(used),
                                    context_limit: Some(1_000_000),
                                })
                                .await;
                        }
                        // An agent whose model gives no usable summary.
                        if input.text == "/compact badly" {
                            let state = bhippi_protocol::CompactState::NoSummary;
                            let notice = bhippi_protocol::HarnessNotice::Compact { state };
                            let _ = events.send(AgentEvent::Harness { notice }).await;
                        }
                        // "bg …" leaves a command running in the background.
                        if input.text.starts_with("bg") {
                            let _ = events
                                .send(AgentEvent::TaskStarted {
                                    task_id: format!("task-{}", input.text),
                                    kind: bhippi_protocol::TaskKind::Command,
                                    description: "Push to main".into(),
                                    subagent_type: None,
                                    model: None,
                                    started_at_ms: Some(1),
                                    stoppable: true,
                                })
                                .await;
                        }
                        let id = "m".to_string();
                        for part in ["Hello, ", input.text.as_str()] {
                            let _ = events
                                .send(AgentEvent::MessageDelta {
                                    message_id: id.clone(),
                                    text: part.into(),
                                })
                                .await;
                        }
                        let _ = events
                            .send(AgentEvent::MessageDone {
                                message_id: id,
                                text: format!("Hello, {}", input.text),
                            })
                            .await;
                    }
                }
                if report_limits {
                    let window = bhippi_protocol::LimitWindow {
                        kind: "five_hour".into(),
                        label: "5-hour limit".into(),
                        used_pct: 42.0,
                        resets_at: Some(1_900_000_000),
                    };
                    let limits =
                        AgentEvent::UsageLimits { plan: Some("Max".into()), windows: vec![window] };
                    let _ = events.send(limits).await;
                }
                let _ = events.send(status(ChatStatus::Idle)).await;
                // Background work that asks once the turn is over.
                if input.text.starts_with("asks later") {
                    let _ = events
                        .send(AgentEvent::ApprovalRequest {
                            approval_id: "ap-late".into(),
                            tool_call_id: None,
                            kind: ToolKind::Bash,
                            title: "git push".into(),
                            detail: None,
                        })
                        .await;
                    let _ = events.send(status(ChatStatus::Waiting)).await;
                }
                if script == Script::ReplyThenExit {
                    return;
                }
                if script == Script::ReplyThenExitUnseen {
                    drop(commands);
                    // The stream stays open: the exit is never seen.
                    std::future::pending::<()>().await;
                    return;
                }
            }
        });

        Ok(SessionHandle { commands: commands_tx, events: events_rx })
    }
}

struct Harness {
    core: Core,
    updates: Receiver<CoreUpdate>,
    store: SharedStore,
    target: ChatTarget,
    starts: Arc<Mutex<Vec<StartOptions>>>,
}

fn harness(adapter: ScriptedAdapter) -> Harness {
    harness_in(adapter, r"D:\Projects\demo-app")
}

fn harness_in(adapter: ScriptedAdapter, folder: &str) -> Harness {
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(folder).unwrap();
    let agent = adapter.id;
    let chat = store.create_chat(&project.id, agent).unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let starts = adapter.starts.clone();
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
    // A start that finds no CLI looks again for this long (not 15 s).
    core.set_missing_cli_wait(Duration::from_millis(400));
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: agent.into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    Harness { core, updates, store, target, starts }
}

impl Harness {
    fn send(&self, text: &str) {
        self.core.send_message(self.target.clone(), text.into());
    }

    /// Collects updates until `done` matches one; panics if that takes too long.
    fn collect_until(&self, done: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
        self.collect_within(Duration::from_secs(5), done)
    }

    fn collect_within(
        &self,
        limit: Duration,
        done: impl Fn(&AgentEvent) -> bool,
    ) -> Vec<AgentEvent> {
        let deadline = std::time::Instant::now() + limit;
        let mut seen = Vec::new();
        loop {
            match self.updates.try_recv() {
                Ok(update) => {
                    assert_eq!(update.chat_id, self.target.chat_id);
                    let finished = done(&update.event);
                    seen.push(update.event);
                    if finished {
                        return seen;
                    }
                }
                Err(_) => {
                    assert!(std::time::Instant::now() < deadline, "timed out; saw {seen:#?}");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn stored_status(&self) -> ChatStatus {
        lock(&self.store).list_chats().unwrap()[0].status
    }

    fn stored_events(&self) -> Vec<AgentEvent> {
        lock(&self.store).list_events(&self.target.chat_id).unwrap()
    }
}

fn is_status(wanted: ChatStatus) -> impl Fn(&AgentEvent) -> bool {
    move |event| matches!(event, AgentEvent::Status { status } if *status == wanted)
}

fn type_names(events: &[AgentEvent]) -> Vec<&'static str> {
    events.iter().map(AgentEvent::type_name).collect()
}

#[test]
fn usage_limits_are_kept_for_the_account_and_not_logged() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.report_limits = true;
    let h = harness(adapter);
    h.send("world");
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    // The UI hears of it ...
    assert!(seen.iter().any(|e| matches!(e, AgentEvent::UsageLimits { .. })), "{seen:?}");
    // ... the chat's log does not keep it ...
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::UsageLimits { .. })));
    // ... and the agent's own sign-in has it as its latest reading.
    let kept = lock(&h.store).usage_limits("scripted:default").unwrap().unwrap();
    assert_eq!(kept.agent_id, "scripted");
    assert_eq!(kept.plan.as_deref(), Some("Max"));
    assert_eq!(kept.windows[0].used_pct, 42.0);
    assert!(kept.updated_at_ms > 0);
}

#[test]
fn a_turn_reaches_the_ui_in_order_and_is_persisted_without_deltas() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("world");
    let seen = h.collect_until(is_status(ChatStatus::Idle));

    assert_eq!(
        type_names(&seen),
        [
            "user-message",
            "status",
            "session-ready",
            "status",
            "message-delta",
            "message-delta",
            "message-done",
            "status"
        ]
    );
    assert!(matches!(&seen[0], AgentEvent::UserMessage { text, .. } if text == "world"));
    assert!(matches!(&seen[6], AgentEvent::MessageDone { text, .. } if text == "Hello, world"));

    let stored = h.stored_events();
    let expected: Vec<_> =
        seen.iter().filter(|e| !matches!(e, AgentEvent::MessageDelta { .. })).cloned().collect();
    assert_eq!(stored, expected);
    assert_eq!(h.stored_status(), ChatStatus::Idle);
    assert_eq!(
        lock(&h.store).native_session_id(&h.target.chat_id).unwrap().as_deref(),
        Some("native-1")
    );
}

#[test]
fn desktop_permission_ends_on_interrupt_before_cli_acknowledges() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    let active = h.core.control_turn_guard();
    h.send("desktop");
    holds.wait_held("desktop");
    assert!(active(&h.target.chat_id));
    h.core.interrupt(&h.target.chat_id);
    h.collect_until(|e| matches!(e, AgentEvent::TurnInterrupted));
    assert!(!active(&h.target.chat_id));
    holds.finish("desktop");
}

#[test]
fn acp_keeps_its_session_when_computer_tools_come_and_go() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.id = "gemini";
    let h = harness(adapter);
    let active = h.core.control_turn_guard();
    for enabled in [false, true, true, false] {
        if enabled {
            h.core.set_guidance_provider(Some(Arc::new(|_| Some("computer_screenshot".into()))));
        } else {
            h.core.set_guidance_provider(None);
        }
        h.send("tools");
        h.collect_until(is_status(ChatStatus::Idle));
        assert!(!active(&h.target.chat_id));
    }
    // Harness plan H4.3: one session throughout.
    assert_eq!(lock(&h.starts).len(), 1);
}

/// Harness plan H4.3: changed guidance does not end the session; it opens
/// the next message once, and the session keeps its thread and cache.
#[test]
fn changed_guidance_goes_into_the_next_message_once() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.id = "codex";
    let received = adapter.received.clone();
    let h = harness(adapter);
    let send = || {
        h.send("hello");
        h.collect_until(is_status(ChatStatus::Idle));
    };
    send();
    h.core.set_guidance_provider(Some(Arc::new(|_| Some("computer_screenshot".into()))));
    send();
    send();
    h.core.set_guidance_provider(None);
    send();
    assert_eq!(lock(&h.starts).len(), 1, "the session is kept");
    let received = lock(&received).clone();
    assert_eq!(received.len(), 4);
    assert_eq!(received[0], "hello");
    assert!(received[1].contains("computer_screenshot") && received[1].ends_with("hello"));
    assert_eq!(received[2], "hello", "said once");
    assert_eq!(received[3], "hello", "nothing to say when it went away");
}

/// Harness plan H4.7: a new session's first message opens with the
/// environment snapshot; later messages of the same session do not.
#[test]
fn a_new_session_opens_with_the_environment_snapshot() {
    let dir =
        std::env::temp_dir().join(format!("bhippi-env-chat-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.id = "codex";
    let received = adapter.received.clone();
    let h = harness_in(adapter, &dir.to_string_lossy());
    for _ in 0..2 {
        h.send("hello");
        h.collect_until(is_status(ChatStatus::Idle));
    }
    let received = lock(&received).clone();
    assert!(received[0].starts_with("<bhippi-environment>"), "{}", received[0]);
    assert!(received[0].contains("Project: Rust") && received[0].ends_with("hello"));
    assert_eq!(received[1], "hello");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sessions_get_the_chats_mcp_servers() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.core.set_mcp_provider(Some(Arc::new(|chat_id: &str| {
        vec![bhippi_protocol::McpServerRef {
            name: "bhippi".into(),
            url: format!("http://127.0.0.1:9/mcp/{chat_id}"),
            headers: Vec::new(),
            stdio: None,
        }]
    })));
    h.send("hi");
    h.collect_until(is_status(ChatStatus::Idle));
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].mcp_servers.len(), 1);
    assert_eq!(
        starts[0].mcp_servers[0].url,
        format!("http://127.0.0.1:9/mcp/{}", h.target.chat_id)
    );
}

#[test]
fn two_messages_use_one_session_and_stay_in_order() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("one");
    h.send("two");
    h.collect_until(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, two"));

    assert_eq!(lock(&h.starts).len(), 1);
    let replies: Vec<String> = h
        .stored_events()
        .into_iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(replies, ["Hello, one", "Hello, two"]);
}

#[test]
fn an_approval_is_forwarded_to_the_agent() {
    let h = harness(ScriptedAdapter::new(Script::AskFirst));
    h.send("go");
    h.collect_until(is_status(ChatStatus::Waiting));
    assert_eq!(h.stored_status(), ChatStatus::Waiting);

    h.core.approve(&h.target.chat_id, "ap-1".into(), ApprovalDecision::Deny);
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(
        seen.iter()
            .any(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "ap-1: Deny"))
    );
}

#[test]
fn attached_files_reach_the_agent_and_the_log() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let files = adapter.files.clone();
    let h = harness(adapter);
    let attached = vec![PathBuf::from(r"C:\shots\a.png"), PathBuf::from(r"C:\logs\b.log")];
    h.core.send_message_with_files(h.target.clone(), "look".into(), attached.clone());
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&files).clone(), [attached]);
    assert!(h.stored_events().iter().any(|e| matches!(
        e,
        AgentEvent::UserMessage { text, files, .. }
            if text == "look" && files == &[r"C:\shots\a.png", r"C:\logs\b.log"]
    )));
}

#[test]
fn answers_to_questions_are_kept_and_reach_the_agent() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let controls = adapter.controls.clone();
    let h = harness(adapter);
    h.send("hi");
    h.collect_until(is_status(ChatStatus::Idle));
    let answers =
        vec![bhippi_protocol::QuestionAnswer { selected: vec!["chrono".into()], other: None }];
    h.core.answer_question(&h.target.chat_id, "q-1".into(), Some(answers.clone()));
    h.collect_until(|e| matches!(e, AgentEvent::QuestionAnswered { .. }));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while lock(&controls).is_empty() {
        assert!(std::time::Instant::now() < deadline, "the answer never reached the agent");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        lock(&controls)[0],
        SessionCommand::Answer { question_id: "q-1".into(), answers: Some(answers.clone()) }
    );
    assert!(h.stored_events().contains(&AgentEvent::QuestionAnswered {
        question_id: "q-1".into(),
        answers: Some(answers),
    }));
}

#[test]
fn plan_decisions_are_kept_and_reach_the_agent() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let controls = adapter.controls.clone();
    let h = harness(adapter);
    h.send("hi");
    h.collect_until(is_status(ChatStatus::Idle));
    let decision = bhippi_protocol::PlanDecision::Approve { mode: PermissionMode::Auto };
    h.core.decide_plan(&h.target.chat_id, "p-1".into(), decision.clone());
    h.collect_until(|e| matches!(e, AgentEvent::PlanDecided { .. }));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while lock(&controls).is_empty() {
        assert!(std::time::Instant::now() < deadline, "the decision never reached the agent");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        lock(&controls)[0],
        SessionCommand::DecidePlan { approval_id: "p-1".into(), decision: decision.clone() }
    );
    assert!(
        h.stored_events()
            .contains(&AgentEvent::PlanDecided { approval_id: "p-1".into(), decision })
    );
}

#[test]
fn a_project_allow_rule_answers_the_approval_and_reaches_the_cli() {
    let h = harness(ScriptedAdapter::new(Script::AskFirst));
    let project_id = lock(&h.store).list_projects().unwrap()[0].id.clone();
    crate::allow_rules::save(&lock(&h.store), &project_id, &["Bash(run tests)".into()]).unwrap();
    h.send("go");
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalAutoAllowed { approval_id, rule }
            if approval_id == "ap-1" && rule == "Bash(run tests)"
    )));
    assert!(
        seen.iter().any(
            |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "ap-1: AllowOnce")
        )
    );
    // The adapter's "waiting for you" never reached the chat.
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Status { status: ChatStatus::Waiting })));
    assert_eq!(lock(&h.starts)[0].allowed_tools, ["Bash(run tests)"]);
}

#[test]
fn sessions_are_told_to_plan_unless_the_setting_is_off() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("go");
    h.collect_until(is_status(ChatStatus::Idle));
    // The plan line first (Codex looks for it there), then the standing
    // "do what the user asked, the way they asked" line.
    let mut expected =
        format!("{}\n\n{}", bhippi_protocol::PLAN_GUIDANCE, bhippi_protocol::INTENT_GUIDANCE);
    if cfg!(windows) {
        expected += &format!("\n\n{}", bhippi_protocol::LONG_COMMAND_GUIDANCE);
    }
    assert_eq!(lock(&h.starts)[0].instructions.as_deref(), Some(expected.as_str()));
    assert!(expected.contains("change code only when they ask"));
    lock(&h.store).set_setting(crate::PLAN_TASKS_SETTING, "off").unwrap();
    assert!(!crate::plan_tasks_on(&lock(&h.store)));
    lock(&h.store).set_setting(crate::PLAN_TASKS_SETTING, "on").unwrap();
    assert!(crate::plan_tasks_on(&lock(&h.store)));
}

#[test]
fn bypass_permissions_answers_whatever_the_agent_still_asks() {
    let h = harness(ScriptedAdapter::new(Script::AskFirst));
    let mut target = h.target.clone();
    target.settings.mode = PermissionMode::FullAuto;
    h.core.send_message(target, "go".into());
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalAutoAllowed { approval_id, rule }
            if approval_id == "ap-1" && rule == bhippi_protocol::BYPASS_RULE
    )));
    assert!(
        seen.iter().any(
            |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "ap-1: AllowOnce")
        )
    );
    // The user was never asked.
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Status { status: ChatStatus::Waiting })));
}

#[test]
fn switching_to_bypass_mid_turn_answers_the_waiting_approval() {
    let adapter = ScriptedAdapter::new(Script::AskFirst);
    let controls = adapter.controls.clone();
    let h = harness(adapter);
    h.send("go");
    h.collect_until(is_status(ChatStatus::Waiting));
    let mut bypass = h.target.clone();
    bypass.settings.mode = PermissionMode::FullAuto;
    h.core.retarget(bypass);
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalAutoAllowed { approval_id, rule }
            if approval_id == "ap-1" && rule == bhippi_protocol::BYPASS_RULE
    )));
    assert!(
        seen.iter().any(
            |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "ap-1: AllowOnce")
        )
    );
    // The CLI heard the new mode at once, while the turn still ran.
    assert!(lock(&controls).contains(&SessionCommand::SetMode(PermissionMode::FullAuto)));
}

#[test]
fn a_rule_for_something_else_still_asks() {
    let h = harness(ScriptedAdapter::new(Script::AskFirst));
    let project_id = lock(&h.store).list_projects().unwrap()[0].id.clone();
    crate::allow_rules::save(&lock(&h.store), &project_id, &["Bash(npm test)".into()]).unwrap();
    h.send("go");
    h.collect_until(is_status(ChatStatus::Waiting));
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::ApprovalAutoAllowed { .. })));
    h.core.approve(&h.target.chat_id, "ap-1".into(), ApprovalDecision::Deny);
    h.collect_until(is_status(ChatStatus::Idle));
}

#[test]
fn a_rule_does_not_match_what_the_agent_says_about_its_command() {
    let h = harness(ScriptedAdapter::new(Script::AskFirst));
    let project_id = lock(&h.store).list_projects().unwrap()[0].id.clone();
    crate::allow_rules::save(&lock(&h.store), &project_id, &["Bash(npm test)".into()]).unwrap();
    // The command is "run tests"; its description is the agent's own.
    h.send("saying npm test");
    h.collect_until(is_status(ChatStatus::Waiting));
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::ApprovalAutoAllowed { .. })));
    h.core.approve(&h.target.chat_id, "ap-1".into(), ApprovalDecision::Deny);
    h.collect_until(is_status(ChatStatus::Idle));
}

#[test]
fn stop_reaches_background_work_that_asks_after_its_turn() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let controls = adapter.controls.clone();
    let h = harness(adapter);
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let seen = stopped.clone();
    h.core.hub().on_chat_stopped(Arc::new(move |chat| lock(&seen).push(chat.to_string())));
    h.send("asks later");
    h.collect_until(is_status(ChatStatus::Waiting));
    h.core.interrupt(&h.target.chat_id);
    wait_until("the session to hear the stop", || {
        lock(&controls).contains(&SessionCommand::Interrupt)
    });
    assert_eq!(*lock(&stopped), std::slice::from_ref(&h.target.chat_id));
}

#[test]
fn a_failed_start_is_shown_as_an_error_and_the_message_is_kept() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    adapter.fail_starts.store(usize::MAX, std::sync::atomic::Ordering::SeqCst);
    let h = harness(adapter);
    let notices = h.core.notices();
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Error));

    // Meanwhile a live line says it waits for the CLI, cleared before the error.
    let waiting: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Activity { text } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(waiting, [Some(crate::waiting_for_cli_text("Scripted")), None]);
    let seen: Vec<_> =
        seen.into_iter().filter(|e| !matches!(e, AgentEvent::Activity { .. })).collect();
    assert_eq!(type_names(&seen), ["user-message", "status", "error", "status"]);
    // The message says where Bhippi looked and what to do.
    assert!(matches!(
        &seen[2],
        AgentEvent::Error { message, fatal: true }
            if message.contains("wasn't found in PATH or its usual install folders")
                && message.contains("Settings › Providers")
    ));
    assert_eq!(h.stored_status(), ChatStatus::Error);
    assert_eq!(h.stored_events().len(), 4);
    // The UI is asked to detect agents again.
    assert_eq!(notices.try_recv(), Ok(HubNotice::AgentMissing("scripted".into())));
}

#[test]
fn a_start_that_finds_no_cli_keeps_looking_for_it() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    // The CLI is missing for a few looks (an updater is swapping it), then back.
    adapter.fail_starts.store(3, std::sync::atomic::Ordering::SeqCst);
    let h = harness(adapter);
    h.core.set_missing_cli_wait(Duration::from_secs(4));
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Error { .. })), "{seen:?}");
    assert_eq!(lock(&h.starts).len(), 1);
    assert!(
        seen.iter()
            .any(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, hi"))
    );
}

#[test]
fn an_unknown_agent_is_reported() {
    let mut h = harness(ScriptedAdapter::new(Script::Reply));
    h.target.agent_id = "missing".into();
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Error));
    assert!(seen.iter().any(
        |e| matches!(e, AgentEvent::Error { message, .. } if message.contains("\"missing\""))
    ));
}

#[test]
fn an_agent_that_dies_mid_turn_is_reported_and_the_chat_does_not_stay_running() {
    let h = harness(ScriptedAdapter::new(Script::DieMidTurn));
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Error));

    assert!(seen.iter().any(
        |e| matches!(e, AgentEvent::Error { message, fatal: true } if message.contains("unexpectedly"))
    ));
    assert_eq!(h.stored_status(), ChatStatus::Error);
}

#[test]
fn after_the_agent_exits_the_next_message_resumes_its_session() {
    let h = harness(ScriptedAdapter::new(Script::ReplyThenExit));
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("two");
    let seen = h.collect_until(
        |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, two"),
    );

    // A clean exit between turns is not an error.
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Error { .. })));
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0].resume_id, None);
    assert_eq!(starts[1].resume_id.as_deref(), Some("native-1"));
    assert_eq!(starts[1].cwd, PathBuf::from(r"D:\Projects\demo-app"));
}

/// The race behind the flaky test above, made certain: the CLI exits as
/// the next message arrives, before its exit reaches the chat. The message
/// starts the session again (resumed) instead of failing the turn.
#[test]
fn a_message_that_meets_an_exiting_agent_starts_it_again() {
    let h = harness(ScriptedAdapter::new(Script::ReplyThenExitUnseen));
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("two");
    let seen = h.collect_until(
        |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, two"),
    );

    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Error { .. })), "{seen:?}");
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].resume_id.as_deref(), Some("native-1"));
}

/// The task-ended events in a list: (task id, status, summary).
fn task_ends(events: &[AgentEvent]) -> Vec<(String, TaskStatus, Option<String>)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::TaskEnded { task_id, status, summary, .. } => {
                Some((task_id.clone(), *status, summary.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn background_tasks_of_an_exited_session_end_as_unknown() {
    let h = harness(ScriptedAdapter::new(Script::ReplyThenExit));
    h.send("bg ship");
    // The CLI exits after the turn: nobody will report the command's end.
    let seen = h.collect_until(|e| matches!(e, AgentEvent::TaskEnded { .. }));
    let lost = vec![(
        "task-bg ship".to_string(),
        TaskStatus::Unknown,
        Some(lost_tasks::SESSION_ENDED.to_string()),
    )];
    assert_eq!(task_ends(&seen), lost);
    assert_eq!(task_ends(&h.stored_events()), lost);
    // A task that did end is not ended again by the next session's exit.
    h.send("two");
    h.collect_until(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, two"));
    h.collect_until(is_status(ChatStatus::Idle));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(task_ends(&h.stored_events()).len(), 1);
}

#[test]
fn closing_a_chat_ends_its_running_background_tasks_as_unknown() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("bg build");
    h.collect_until(is_status(ChatStatus::Idle));
    h.core.close_chat(&h.target.chat_id);
    let seen = h.collect_until(|e| matches!(e, AgentEvent::TaskEnded { .. }));
    assert_eq!(
        task_ends(&seen),
        vec![("task-bg build".into(), TaskStatus::Unknown, Some(lost_tasks::SESSION_ENDED.into()))]
    );
}

#[test]
fn tasks_left_running_by_the_last_run_end_when_the_core_starts() {
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let started = |id: &str| AgentEvent::TaskStarted {
        task_id: id.into(),
        kind: bhippi_protocol::TaskKind::Command,
        description: "Push to main".into(),
        subagent_type: None,
        model: None,
        started_at_ms: Some(1),
        stoppable: true,
    };
    store.append_event(&chat.id, &started("toolu_ship")).unwrap();
    store.append_event(&chat.id, &started("toolu_build")).unwrap();
    store
        .append_event(
            &chat.id,
            &AgentEvent::TaskEnded {
                task_id: "toolu_build".into(),
                status: TaskStatus::Completed,
                duration_ms: Some(9),
                summary: None,
            },
        )
        .unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));

    let (_core, _updates) = Core::new(store.clone(), Vec::new()).unwrap();
    let events = lock(&store).list_events(&chat.id).unwrap();
    assert_eq!(
        task_ends(&events),
        vec![
            ("toolu_build".into(), TaskStatus::Completed, None),
            ("toolu_ship".into(), TaskStatus::Unknown, Some(lost_tasks::APP_CLOSED.into())),
        ]
    );
    // A second start finds nothing left to end.
    let (_core, _updates) = Core::new(store.clone(), Vec::new()).unwrap();
    assert_eq!(task_ends(&lock(&store).list_events(&chat.id).unwrap()).len(), 2);
}

#[test]
fn stale_running_chats_are_reset_when_the_core_starts() {
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    store.set_chat_status(&chat.id, ChatStatus::Running).unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));

    let (_core, _updates) = Core::new(store.clone(), Vec::new()).unwrap();
    assert_eq!(lock(&store).list_chats().unwrap()[0].status, ChatStatus::Idle);
}

#[test]
fn agents_are_listed_in_registration_order_and_detected() {
    struct Named(&'static str, bool);
    #[async_trait]
    impl AgentAdapter for Named {
        fn id(&self) -> &str {
            self.0
        }
        fn display_name(&self) -> &str {
            self.0
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }
        async fn detect(&self) -> Option<Install> {
            self.1.then(|| Install { path: self.0.into(), version: None, logged_in: None })
        }
        async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
            Err(AdapterError::NotInstalled(self.0.into()))
        }
    }

    let store: SharedStore = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let adapters: Vec<Arc<dyn AgentAdapter>> =
        vec![Arc::new(Named("zeta", true)), Arc::new(Named("alpha", false))];
    let (core, _updates) = Core::new(store, adapters).unwrap();

    let listed: Vec<_> = core.agents().into_iter().map(|a| (a.id, a.install.is_some())).collect();
    assert_eq!(listed, [("zeta".to_string(), false), ("alpha".to_string(), false)]);

    let detected = core.detect_agents().recv_blocking().unwrap();
    let found: Vec<_> = detected.into_iter().map(|a| (a.id, a.install.is_some())).collect();
    assert_eq!(found, [("zeta".to_string(), true), ("alpha".to_string(), false)]);
}

#[test]
fn fresh_model_lists_bypass_the_adapters_cache() {
    fn model(id: &str) -> Vec<ModelInfo> {
        vec![ModelInfo {
            id: id.into(),
            display_name: id.into(),
            description: None,
            is_default: false,
            reasoning_efforts: Vec::new(),
            default_effort: None,
        }]
    }
    /// Answers `models` with "cached" and `refresh_models` with "fresh".
    struct Cached;
    #[async_trait]
    impl AgentAdapter for Cached {
        fn id(&self) -> &str {
            "cached"
        }
        fn display_name(&self) -> &str {
            "Cached"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }
        async fn detect(&self) -> Option<Install> {
            None
        }
        async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
            Err(AdapterError::NotInstalled("Cached".into()))
        }
        async fn models(&self, _: &[(String, String)]) -> Result<Vec<ModelInfo>, AdapterError> {
            Ok(model("cached"))
        }
        async fn refresh_models(
            &self,
            _: &[(String, String)],
        ) -> Result<Vec<ModelInfo>, AdapterError> {
            Ok(model("fresh"))
        }
    }

    let store: SharedStore = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let (core, _updates) = Core::new(store, vec![Arc::new(Cached)]).unwrap();
    let ids = |rx: Receiver<Result<Vec<ModelInfo>, String>>| {
        rx.recv_blocking().unwrap().unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(core.list_models("cached")), ["cached"]);
    assert_eq!(ids(core.list_models_fresh("cached")), ["fresh"]);
    assert!(core.list_models_fresh("nobody").recv_blocking().unwrap().is_err());
}

/// Several chats in one project, all on one [`Script::Hold`] agent, with a
/// chosen turn limit. Updates for every chat land in one log; each chat reads
/// it with its own cursor, so waiting on one chat never loses another's events.
struct Multi {
    core: Core,
    store: SharedStore,
    chats: Vec<ChatTarget>,
    holds: Arc<Holds>,
    received: Arc<Mutex<Vec<String>>>,
    starts: Arc<Mutex<Vec<StartOptions>>>,
    updates: Receiver<CoreUpdate>,
    log: std::cell::RefCell<Vec<CoreUpdate>>,
    cursors: std::cell::RefCell<Vec<usize>>,
    /// Only for timing out on the update channel.
    clock: tokio::runtime::Runtime,
}

fn multi(chats: usize, max_running: usize) -> Multi {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let (holds, received, starts) =
        (adapter.holds.clone(), adapter.received.clone(), adapter.starts.clone());
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chats: Vec<_> = (0..chats)
        .map(|_| ChatTarget {
            chat_id: store.create_chat(&project.id, "scripted").unwrap().id,
            agent_id: "scripted".into(),
            cwd: project.path.clone().into(),
            settings: ChatSettings::default(),
        })
        .collect();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
    core.set_max_running(max_running);
    let clock = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let cursors = std::cell::RefCell::new(vec![0; chats.len()]);
    Multi {
        core,
        store,
        chats,
        holds,
        received,
        starts,
        updates,
        log: Default::default(),
        cursors,
        clock,
    }
}

impl Multi {
    fn send(&self, chat: usize, text: &str) {
        self.core.send_message(self.chats[chat].clone(), text.into());
    }

    fn id(&self, chat: usize) -> &str {
        &self.chats[chat].chat_id
    }

    /// The chat's next event (after the last one waited for) that matches `done`.
    fn wait(&self, chat: usize, done: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        let deadline =
            self.clock.block_on(async { tokio::time::Instant::now() }) + Duration::from_secs(5);
        loop {
            {
                let log = self.log.borrow();
                let mut cursors = self.cursors.borrow_mut();
                while cursors[chat] < log.len() {
                    let update = &log[cursors[chat]];
                    cursors[chat] += 1;
                    if update.chat_id == self.chats[chat].chat_id && done(&update.event) {
                        return update.event.clone();
                    }
                }
            }
            let next = self
                .clock
                .block_on(async { tokio::time::timeout_at(deadline, self.updates.recv()).await });
            match next {
                Ok(Ok(update)) => self.log.borrow_mut().push(update),
                _ => panic!("chat {chat} timed out; saw {:#?}", self.log.borrow()),
            }
        }
    }

    fn wait_status(&self, chat: usize, status: ChatStatus) {
        self.wait(chat, is_status(status));
    }

    /// The statuses the chat has recorded so far that were already waited past.
    fn statuses_seen(&self, chat: usize) -> Vec<ChatStatus> {
        let upto = self.cursors.borrow()[chat];
        self.log.borrow()[..upto]
            .iter()
            .filter(|u| u.chat_id == self.chats[chat].chat_id)
            .filter_map(|u| match u.event {
                AgentEvent::Status { status } => Some(status),
                _ => None,
            })
            .collect()
    }

    fn stored_status(&self, chat: usize) -> ChatStatus {
        let chats = lock(&self.store).list_chats().unwrap();
        chats.into_iter().find(|c| c.id == self.chats[chat].chat_id).unwrap().status
    }

    fn received(&self) -> Vec<String> {
        lock(&self.received).clone()
    }
}

#[test]
fn with_a_limit_of_two_the_third_chat_queues_until_a_turn_ends() {
    let h = multi(3, 2);
    assert_eq!(h.core.max_running(), 2);
    h.send(0, "a");
    h.send(1, "b");
    h.holds.wait_held("a");
    h.holds.wait_held("b");

    h.send(2, "c");
    let seen = h.wait(2, |_| true);
    assert!(matches!(seen, AgentEvent::UserMessage { .. }));
    // Queued comes straight after the user's message, and is persisted.
    assert_eq!(h.wait(2, |_| true), AgentEvent::Status { status: ChatStatus::Queued });
    assert_eq!(h.stored_status(2), ChatStatus::Queued);
    assert_eq!(lock(&h.starts).len(), 2, "no process starts without a slot");
    assert_eq!((h.core.running_turns(), h.core.queued_chats()), (2, 1));

    h.holds.finish("a");
    h.wait_status(0, ChatStatus::Idle);
    h.wait_status(2, ChatStatus::Running);
    h.holds.wait_held("c");
    assert_eq!(lock(&h.starts).len(), 3);

    h.holds.finish("b");
    h.holds.finish("c");
    h.wait_status(1, ChatStatus::Idle);
    h.wait_status(2, ChatStatus::Idle);
    assert_eq!((h.core.running_turns(), h.core.queued_chats()), (0, 0));
}

#[test]
fn queued_chats_get_slots_first_come_first_served() {
    let h = multi(4, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    for (chat, text) in [(2, "c"), (1, "b"), (3, "d")] {
        h.send(chat, text);
        h.wait_status(chat, ChatStatus::Queued);
    }

    for (done, next, next_text) in [("a", 2, "c"), ("c", 1, "b"), ("b", 3, "d")] {
        h.holds.finish(done);
        h.wait_status(next, ChatStatus::Running);
        h.holds.wait_held(next_text);
    }
    h.holds.finish("d");
    h.wait_status(3, ChatStatus::Idle);
    assert_eq!(h.received(), ["a", "c", "b", "d"]);
}

#[test]
fn a_chats_quick_messages_reach_the_agent_one_turn_at_a_time_in_order() {
    let h = multi(1, 6);
    h.send(0, "one");
    h.send(0, "two");
    h.holds.wait_held("one");
    // "two" is recorded right away but waits behind the running turn.
    h.wait(0, |e| matches!(e, AgentEvent::UserMessage { text, .. } if text == "two"));
    assert_eq!(h.received(), ["one"]);

    h.holds.finish("one");
    h.holds.finish("two");
    h.wait(0, |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, two"));
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.received(), ["one", "two"]);
    assert_eq!(lock(&h.starts).len(), 1);
    let replies: Vec<_> = lock(&h.store)
        .list_events(h.id(0))
        .unwrap()
        .into_iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(replies, ["Hello, one", "Hello, two"]);
}

#[test]
fn a_follow_up_waits_behind_chats_that_queued_before_its_turn_ended() {
    let h = multi(2, 1);
    h.send(0, "one");
    h.holds.wait_held("one");
    h.send(1, "x");
    h.wait_status(1, ChatStatus::Queued);
    h.send(0, "two");
    h.wait(0, |e| matches!(e, AgentEvent::UserMessage { text, .. } if text == "two"));

    h.holds.finish("one");
    h.wait_status(0, ChatStatus::Idle);
    h.wait_status(0, ChatStatus::Queued);
    h.wait_status(1, ChatStatus::Running);
    h.holds.finish("x");
    h.holds.finish("two");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.received(), ["one", "x", "two"]);
}

#[test]
fn interrupting_a_queued_chat_drops_its_message_without_starting_the_agent() {
    let h = multi(2, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    h.send(1, "b");
    h.wait_status(1, ChatStatus::Queued);

    h.core.interrupt(h.id(1));
    h.wait_status(1, ChatStatus::Idle);
    assert_eq!(h.stored_status(1), ChatStatus::Idle);
    assert_eq!(h.core.queued_chats(), 0);

    h.holds.finish("a");
    h.wait_status(0, ChatStatus::Idle);
    // Were "b" still queued, it would take the freed slot and this would queue.
    h.send(0, "a2");
    h.holds.wait_held("a2");
    assert!(!h.statuses_seen(0).contains(&ChatStatus::Queued));
    assert_eq!(lock(&h.starts).len(), 1);
    assert_eq!(h.received(), ["a", "a2"]);
    h.holds.finish("a2");
    h.wait_status(0, ChatStatus::Idle);
}

#[test]
fn interrupting_a_running_turn_keeps_the_messages_sent_meanwhile() {
    let h = multi(1, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    // Sent while "a" runs: waits for the turn to end.
    h.send(0, "b");
    h.core.interrupt(h.id(0));
    h.holds.finish("a");
    // The stopped turn ends and "b" goes right after.
    h.holds.wait_held("b");
    assert_eq!(h.received(), ["a", "b"]);
    h.holds.finish("b");
    h.wait_status(0, ChatStatus::Idle);
}

#[test]
fn closing_a_queued_chat_takes_it_out_of_the_queue() {
    let h = multi(3, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    h.send(1, "b");
    h.wait_status(1, ChatStatus::Queued);
    h.core.close_chat(h.id(1));
    h.send(2, "c");
    h.wait_status(2, ChatStatus::Queued);

    h.holds.finish("a");
    h.wait_status(2, ChatStatus::Running);
    h.holds.finish("c");
    h.wait_status(2, ChatStatus::Idle);
    assert_eq!(h.received(), ["a", "c"]);
}

#[test]
fn raising_the_limit_starts_queued_chats_at_once() {
    let h = multi(3, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    h.send(1, "b");
    h.send(2, "c");
    h.wait_status(1, ChatStatus::Queued);
    h.wait_status(2, ChatStatus::Queued);

    h.core.set_max_running(3);
    assert_eq!(h.core.max_running(), 3);
    h.wait_status(1, ChatStatus::Running);
    h.wait_status(2, ChatStatus::Running);
    h.holds.wait_held("b");
    h.holds.wait_held("c");
    assert_eq!(h.core.running_turns(), 3);
    for text in ["a", "b", "c"] {
        h.holds.finish(text);
    }
}

#[test]
fn lowering_the_limit_lets_running_turns_finish() {
    let h = multi(3, 2);
    h.send(0, "a");
    h.send(1, "b");
    h.holds.wait_held("a");
    h.holds.wait_held("b");
    h.core.set_max_running(0);
    assert_eq!(h.core.max_running(), 1);
    h.send(2, "c");
    h.wait_status(2, ChatStatus::Queued);

    h.holds.finish("a");
    h.wait_status(0, ChatStatus::Idle);
    // One turn still runs, which is the new limit: "c" keeps waiting.
    assert_eq!(h.stored_status(2), ChatStatus::Queued);
    h.holds.finish("b");
    h.wait_status(2, ChatStatus::Running);
    h.holds.finish("c");
    h.wait_status(2, ChatStatus::Idle);
}

#[test]
fn a_crashed_turn_frees_its_slot() {
    let h = multi(2, 1);
    h.send(0, "a");
    h.holds.wait_held("a");
    h.send(1, "b");
    h.wait_status(1, ChatStatus::Queued);

    h.holds.crash("a");
    h.wait(0, |e| matches!(e, AgentEvent::Error { fatal: true, .. }));
    h.wait_status(0, ChatStatus::Error);
    h.wait_status(1, ChatStatus::Running);
    h.holds.finish("b");
    h.wait_status(1, ChatStatus::Idle);
}

#[test]
fn a_failed_start_frees_its_slot() {
    let mut h = multi(2, 1);
    h.chats[0].agent_id = "missing".into();
    h.send(0, "a");
    h.wait_status(0, ChatStatus::Error);
    assert_eq!(h.core.running_turns(), 0);

    h.send(1, "b");
    h.holds.wait_held("b");
    h.wait_status(1, ChatStatus::Running);
    assert!(!h.statuses_seen(1).contains(&ChatStatus::Queued));
    h.holds.finish("b");
    h.wait_status(1, ChatStatus::Idle);
}

#[test]
fn a_turn_waiting_for_approval_keeps_its_slot() {
    let h = multi(2, 1);
    h.send(0, "ask");
    h.wait_status(0, ChatStatus::Waiting);
    h.send(1, "b");
    h.wait_status(1, ChatStatus::Queued);
    assert_eq!(h.core.running_turns(), 1);

    h.core.approve(h.id(0), "ap-1".into(), ApprovalDecision::AllowOnce);
    h.wait_status(0, ChatStatus::Idle);
    h.wait_status(1, ChatStatus::Running);
    h.holds.finish("b");
    h.wait_status(1, ChatStatus::Idle);
}

#[test]
fn updates_carry_the_stored_sequence_number() {
    let h = multi(2, 6);
    h.send(0, "a");
    h.send(1, "b");
    h.holds.finish("a");
    h.holds.finish("b");
    h.wait_status(0, ChatStatus::Idle);
    h.wait_status(1, ChatStatus::Idle);

    for chat in 0..2 {
        let log = h.log.borrow();
        let mine: Vec<_> = log.iter().filter(|u| u.chat_id == h.chats[chat].chat_id).collect();
        let stored: Vec<_> = mine.iter().filter(|u| u.seq.is_some()).collect();
        let seqs: Vec<i64> = stored.iter().filter_map(|u| u.seq).collect();
        assert_eq!(seqs, (1..=seqs.len() as i64).collect::<Vec<_>>());
        let events: Vec<_> = stored.iter().map(|u| u.event.clone()).collect();
        assert_eq!(lock(&h.store).list_events(h.id(chat)).unwrap(), events);
        assert!(
            mine.iter()
                .filter(|u| u.seq.is_none())
                .all(|u| matches!(u.event, AgentEvent::MessageDelta { .. }))
        );
    }
}

#[test]
fn settings_reach_the_agent_and_change_a_live_session() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let controls = adapter.controls.clone();
    let mut h = harness(adapter);
    let idle = |e: &AgentEvent| matches!(e, AgentEvent::Status { status: ChatStatus::Idle });

    // The first message starts the agent with the chat's settings.
    h.target.settings = ChatSettings {
        model: Some("model-a".into()),
        effort: Some("high".into()),
        mode: PermissionMode::Plan,
    };
    h.send("one");
    h.collect_until(idle);
    {
        let starts = lock(&h.starts);
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].model.as_deref(), Some("model-a"));
        assert_eq!(starts[0].reasoning_effort.as_deref(), Some("high"));
        assert_eq!(starts[0].mode, PermissionMode::Plan);
    }

    // Model and mode change in place, without a new process.
    h.target.settings.model = Some("model-b".into());
    h.target.settings.mode = PermissionMode::Ask;
    h.send("two");
    h.collect_until(idle);
    assert_eq!(lock(&h.starts).len(), 1);
    assert_eq!(
        *lock(&controls),
        vec![
            SessionCommand::SetModel("model-b".into()),
            SessionCommand::SetMode(PermissionMode::Ask)
        ]
    );

    // A new effort restarts the session, resuming it, with everything current.
    h.target.settings.effort = Some("low".into());
    h.send("three");
    h.collect_until(idle);
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].resume_id.as_deref(), Some("native-1"));
    assert_eq!(starts[1].model.as_deref(), Some("model-b"));
    assert_eq!(starts[1].reasoning_effort.as_deref(), Some("low"));
    assert_eq!(starts[1].mode, PermissionMode::Ask);
}

#[test]
fn switching_agent_starts_fresh_without_resuming() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let mut h = harness(adapter);
    let idle = |e: &AgentEvent| matches!(e, AgentEvent::Status { status: ChatStatus::Idle });
    h.send("one");
    h.collect_until(idle);

    // Another agent cannot resume this one's session; the old id is dropped.
    h.target.agent_id = "missing".into();
    h.send("two");
    h.collect_until(|e| matches!(e, AgentEvent::Status { status: ChatStatus::Error }));
    assert_eq!(lock(&h.store).native_session_id(&h.target.chat_id).unwrap(), None);
}

/// Two scripted agents ("scripted" and "other") on one chat.
fn two_agents() -> (Harness, ScriptedAdapterParts) {
    let first = ScriptedAdapter::new(Script::Reply);
    let mut other = ScriptedAdapter::new(Script::Reply);
    other.id = "other";
    let parts =
        ScriptedAdapterParts { received: other.received.clone(), starts: other.starts.clone() };
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let starts = first.starts.clone();
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(first), Arc::new(other)]).unwrap();
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: "scripted".into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    (Harness { core, updates, store, target, starts }, parts)
}

struct ScriptedAdapterParts {
    received: Arc<Mutex<Vec<String>>>,
    starts: Arc<Mutex<Vec<StartOptions>>>,
}

#[test]
fn switching_agent_carries_a_summary_of_the_conversation() {
    let (mut h, other) = two_agents();
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    h.target.agent_id = "other".into();
    h.send("Now add tests");
    h.collect_until(is_status(ChatStatus::Idle));
    let starts = lock(&other.starts);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].resume_id, None);
    let received = lock(&other.received).clone();
    assert_eq!(received.len(), 1);
    let first = &received[0];
    assert!(first.starts_with("[Continuing an earlier conversation]"), "{first}");
    assert!(first.contains("Fix the login page"), "{first}");
    assert!(first.contains("Hello, Fix the login page"), "{first}");
    assert!(first.ends_with("The user's message:\n\nNow add tests"), "{first}");
    drop(starts);

    // Later messages in that session are passed as they are.
    h.send("Thanks");
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&other.received)[1], "Thanks");
}

/// Waits until `check` holds; panics after five seconds.
fn wait_until(what: &str, check: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !check() {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn picking_another_agent_starts_it_before_the_next_message() {
    let (mut h, other) = two_agents();
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    // The picker switched: the new agent starts now, with no message yet.
    h.target.agent_id = "other".into();
    h.core.retarget(h.target.clone());
    wait_until("the new agent to start", || lock(&other.starts).len() == 1);
    assert_eq!(lock(&other.starts)[0].resume_id, None);
    assert!(lock(&other.received).is_empty());

    // The first message goes to that session (no second start) and still
    // carries the summary of the conversation so far.
    h.send("Now add tests");
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&other.starts).len(), 1);
    let first = lock(&other.received)[0].clone();
    assert!(first.starts_with("[Continuing an earlier conversation]"), "{first}");
    assert!(first.contains("Hello, Fix the login page"), "{first}");
    assert!(first.ends_with("Now add tests"), "{first}");

    // Later ones are passed as they are.
    h.send("Thanks");
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&other.received)[1], "Thanks");
}

#[test]
fn picking_a_model_on_an_idle_chat_changes_it_in_place() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let controls = adapter.controls.clone();
    let mut h = harness(adapter);
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.target.settings.model = Some("model-b".into());
    h.core.retarget(h.target.clone());
    wait_until("the model change", || {
        lock(&controls).iter().any(|c| matches!(c, SessionCommand::SetModel(m) if m == "model-b"))
    });
    // Same session: no restart.
    assert_eq!(lock(&h.starts).len(), 1);
}

#[test]
fn a_message_for_another_agent_is_not_steered_into_the_running_turn() {
    let mut first = ScriptedAdapter::new(Script::Hold);
    first.steer = true;
    let holds = first.holds.clone();
    let controls = first.controls.clone();
    let mut other = ScriptedAdapter::new(Script::Reply);
    other.id = "other";
    let other_received = other.received.clone();
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let starts = first.starts.clone();
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(first), Arc::new(other)]).unwrap();
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: "scripted".into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    let mut h = Harness { core, updates, store, target, starts };
    h.send("work");
    holds.wait_held("work");

    // Switched to "other" mid-turn, then a message: it waits for the turn.
    h.target.agent_id = "other".into();
    h.core.steer_message_with_files(h.target.clone(), "for other".into(), Vec::new(), true);
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !lock(&controls).iter().any(|c| matches!(c, SessionCommand::Steer { .. })),
        "the message went into the old agent's turn"
    );
    holds.finish("work");
    wait_until("the other agent to get it", || !lock(&other_received).is_empty());
    assert!(lock(&other_received)[0].ends_with("for other"));
}

fn steered_texts(controls: &Mutex<Vec<SessionCommand>>) -> Vec<String> {
    lock(controls)
        .iter()
        .filter_map(|c| match c {
            SessionCommand::Steer { input, .. } => Some(input.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_message_goes_into_the_turn_past_one_that_waits_for_its_own() {
    let mut adapter = ScriptedAdapter::new(Script::Hold);
    adapter.steer = true;
    let (holds, controls) = (adapter.holds.clone(), adapter.controls.clone());
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("work");
    holds.wait_held("work");
    // Waits for the end of the turn, like a `/compact`.
    h.send("/compact");
    for text in ["there are three hands here", "is it done"] {
        h.core.steer_message_with_files(h.target.clone(), text.into(), Vec::new(), true);
    }
    wait_until("the messages", || user_texts(&h.stored_events()).len() == 4);
    std::thread::sleep(Duration::from_millis(50));
    holds.finish("work");
    holds.wait_held("/compact");
    assert_eq!(steered_texts(&controls), ["there are three hands here", "is it done"]);
    assert_eq!(*lock(&received), ["work", "/compact"], "nothing old runs later");
    holds.finish("/compact");
}

#[test]
fn messages_sent_before_the_turn_could_start_go_into_it_together() {
    let mut adapter = ScriptedAdapter::new(Script::Hold);
    adapter.steer = true;
    let (holds, controls) = (adapter.holds.clone(), adapter.controls.clone());
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.core.set_max_running(1);
    let (grants, _grants) = async_channel::unbounded();
    lock(&h.core.inner.scheduler).request("busy", crate::scheduler::Priority::User, &grants);
    for text in ["first", "second", "third"] {
        h.core.steer_message_with_files(h.target.clone(), text.into(), Vec::new(), false);
    }
    wait_until("the messages", || user_texts(&h.stored_events()).len() == 3);
    lock(&h.core.inner.scheduler).release("busy");
    holds.wait_held("first");
    std::thread::sleep(Duration::from_millis(50));
    holds.finish("first");
    wait_until("the others", || steered_texts(&controls) == ["second", "third"]);
    assert_eq!(*lock(&received), ["first"]);
}

/// The harness; the first agent's holds, commands and limits; what the
/// second one received.
type HoldingAgent =
    (Harness, Arc<Holds>, Arc<Mutex<Vec<SessionCommand>>>, Limits, Arc<Mutex<Vec<String>>>);

/// An agent that works until told to finish and takes messages meanwhile,
/// and a second agent.
fn holding_agent_and_another() -> HoldingAgent {
    let mut first = ScriptedAdapter::new(Script::Hold);
    first.steer = true;
    let (holds, controls, limits) =
        (first.holds.clone(), first.controls.clone(), first.limits.clone());
    let mut other = ScriptedAdapter::new(Script::Reply);
    other.id = "other";
    let received = other.received.clone();
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let starts = first.starts.clone();
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(first), Arc::new(other)]).unwrap();
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: "scripted".into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    (Harness { core, updates, store, target, starts }, holds, controls, limits, received)
}

#[test]
fn a_used_up_sign_in_hands_the_turn_and_its_unread_messages_to_another_agent() {
    let (h, holds, controls, limits, received) = holding_agent_and_another();
    h.send("work");
    holds.wait_held("work");
    for text in ["read in time", "never read"] {
        h.core.steer_message_with_files(h.target.clone(), text.into(), Vec::new(), true);
    }
    wait_until("both messages", || user_texts(&h.stored_events()).len() == 3);
    std::thread::sleep(Duration::from_millis(50));
    // No account was added: the agent's own sign-in ran out.
    lock(&limits).insert(String::new(), (ExhaustedReason::UsageLimit, None));
    holds.finish("work");
    wait_until("the other agent to get both", || lock(&received).len() == 2);
    assert_eq!(lock(&controls).len(), 2);
    let received = lock(&received).clone();
    assert!(received[0].ends_with("work"), "{}", received[0]);
    assert!(received[0].contains("read in time"), "{}", received[0]);
    assert!(!received[0].contains("never read"), "it comes by itself: {}", received[0]);
    assert_eq!(received[1], "never read");
    // Shown once each.
    assert_eq!(user_texts(&h.stored_events()), ["work", "read in time", "never read"]);
}

#[test]
fn a_stopped_turn_is_not_started_again_by_a_limit() {
    let (h, holds, _, limits, received) = holding_agent_and_another();
    h.send("work");
    holds.wait_held("work");
    h.core.interrupt(&h.target.chat_id);
    h.collect_until(|e| matches!(e, AgentEvent::TurnInterrupted));
    lock(&limits).insert(String::new(), (ExhaustedReason::UsageLimit, None));
    holds.finish("work");
    h.collect_until(is_status(ChatStatus::Idle));
    std::thread::sleep(Duration::from_millis(100));
    assert!(lock(&received).is_empty(), "the stopped turn ran on another agent");
}

#[test]
fn messages_a_crashed_agent_never_read_come_with_the_next_one() {
    let mut adapter = ScriptedAdapter::new(Script::Hold);
    adapter.steer = true;
    let (holds, received) = (adapter.holds.clone(), adapter.received.clone());
    let h = harness(adapter);
    h.send("work");
    holds.wait_held("work");
    h.core.steer_message_with_files(h.target.clone(), "use tabs".into(), Vec::new(), true);
    wait_until("the message", || user_texts(&h.stored_events()).len() == 2);
    std::thread::sleep(Duration::from_millis(50));
    holds.crash("work");
    h.collect_until(is_status(ChatStatus::Error));
    h.send("go on");
    wait_until("the next message", || lock(&received).len() == 2);
    let next = lock(&received)[1].clone();
    assert!(next.contains("use tabs") && next.ends_with("go on"), "{next}");
}

#[test]
fn a_chat_switched_while_the_app_was_closed_also_gets_the_summary() {
    let (h, _) = two_agents();
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    drop(h.core);

    // As the UI does when the picker switches an unavailable chat's agent:
    // the new agent is saved and the old native session is forgotten.
    {
        let store = lock(&h.store);
        store.set_native_session_id(&h.target.chat_id, None).unwrap();
        store
            .set_chat_settings(&h.target.chat_id, "other", None, None, PermissionMode::Ask)
            .unwrap();
    }
    let mut other = ScriptedAdapter::new(Script::Reply);
    other.id = "other";
    let received = other.received.clone();
    let (core, updates) = Core::new(h.store.clone(), vec![Arc::new(other)]).unwrap();
    let target = ChatTarget { agent_id: "other".into(), ..h.target.clone() };
    let h2 = Harness { core, updates, store: h.store.clone(), target, starts: Arc::default() };
    h2.send("Continue");
    h2.collect_until(is_status(ChatStatus::Idle));
    let first = lock(&received)[0].clone();
    assert!(first.contains("Hello, Fix the login page"), "{first}");
    assert!(first.ends_with("Continue"), "{first}");
}

#[test]
fn a_new_chat_gets_its_message_unchanged() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(
        seen.iter()
            .any(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, hi"))
    );
}

// ----- Accounts -----

/// Wall-clock time that only moves when a test says so.
struct ManualClock {
    millis: tokio::sync::watch::Sender<i64>,
}

impl ManualClock {
    fn new(secs: i64) -> Self {
        Self { millis: tokio::sync::watch::Sender::new(secs * 1000) }
    }

    fn set_secs(&self, secs: i64) {
        self.millis.send_replace(secs * 1000);
    }
}

impl Clock for ManualClock {
    fn now_millis(&self) -> i64 {
        *self.millis.borrow()
    }

    fn sleep_until(&self, unix_secs: i64) -> accounts::BoxFuture {
        let mut rx = self.millis.subscribe();
        Box::pin(async move {
            loop {
                if *rx.borrow_and_update() >= unix_secs * 1000 {
                    return;
                }
                if rx.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        })
    }
}

#[derive(Default)]
struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn set(&self, id: &str, secret: &str) -> Result<(), AccountError> {
        lock(&self.0).insert(id.into(), secret.into());
        Ok(())
    }
    fn get(&self, id: &str) -> Result<Option<String>, AccountError> {
        Ok(lock(&self.0).get(id).cloned())
    }
    fn delete(&self, id: &str) -> Result<(), AccountError> {
        lock(&self.0).remove(id);
        Ok(())
    }
}

const T0: i64 = 1_800_000_000;

type Limits = Arc<Mutex<HashMap<String, (ExhaustedReason, Option<i64>)>>>;

/// Chats on a `Reply` agent with id "claude" (so profiles and API keys are
/// supported), a manual clock at [`T0`] and in-memory secrets.
struct Acc {
    core: Core,
    store: SharedStore,
    clock: Arc<ManualClock>,
    secrets: Arc<MemorySecrets>,
    starts: Arc<Mutex<Vec<StartOptions>>>,
    received: Arc<Mutex<Vec<String>>>,
    limits: Limits,
    signed_out: Arc<Mutex<Vec<String>>>,
    logins: Arc<Mutex<HashMap<String, bhippi_protocol::AccountIdentity>>>,
    auth_calls: AuthCalls,
    account_limits: Arc<Mutex<Option<bhippi_protocol::AccountUsageLimits>>>,
    chats: Vec<ChatTarget>,
    updates: Receiver<CoreUpdate>,
    log: std::cell::RefCell<Vec<CoreUpdate>>,
    cursors: std::cell::RefCell<Vec<usize>>,
}

fn acc_harness(chats: usize) -> Acc {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.id = "claude";
    let (starts, received, limits, signed_out) = (
        adapter.starts.clone(),
        adapter.received.clone(),
        adapter.limits.clone(),
        adapter.signed_out.clone(),
    );
    let (logins, auth_calls, account_limits) =
        (adapter.logins.clone(), adapter.auth_calls.clone(), adapter.account_limits.clone());
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chats: Vec<_> = (0..chats)
        .map(|_| ChatTarget {
            chat_id: store.create_chat(&project.id, "claude").unwrap().id,
            agent_id: "claude".into(),
            cwd: project.path.clone().into(),
            settings: ChatSettings::default(),
        })
        .collect();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let clock = Arc::new(ManualClock::new(T0));
    let secrets = Arc::new(MemorySecrets::default());
    let options = CoreOptions {
        clock: clock.clone(),
        secrets: secrets.clone(),
        default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
    };
    let (core, updates) =
        Core::with_options(store.clone(), vec![Arc::new(adapter)], options).unwrap();
    let cursors = std::cell::RefCell::new(vec![0; chats.len()]);
    Acc {
        core,
        store,
        clock,
        secrets,
        starts,
        received,
        limits,
        signed_out,
        logins,
        auth_calls,
        account_limits,
        chats,
        updates,
        log: Default::default(),
        cursors,
    }
}

fn profile_dir(label: &str) -> String {
    format!(r"C:\profiles\{label}")
}

/// Everything a Claude profile's process gets: its folder for the config and
/// the stored login, and inherited tokens blanked.
fn profile_env(label: &str) -> Vec<(String, String)> {
    let support = account_support("claude");
    let mut env = vec![("CLAUDE_CONFIG_DIR".to_string(), profile_dir(label))];
    env.extend(support.profile_dir_aliases.iter().map(|v| (v.to_string(), profile_dir(label))));
    env.extend(support.profile_cleared.iter().map(|v| (v.to_string(), String::new())));
    assert!(env.contains(&("CLAUDE_SECURESTORAGE_CONFIG_DIR".to_string(), profile_dir(label))));
    env
}

fn switched(events: &[AgentEvent]) -> Vec<&AgentEvent> {
    events.iter().filter(|e| matches!(e, AgentEvent::AccountSwitched { .. })).collect()
}

/// Polls `updates` for the next account update; panics after 5 s.
fn next_account_update(updates: &Receiver<String>) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(agent) = updates.try_recv() {
            return agent;
        }
        assert!(std::time::Instant::now() < deadline, "no account update arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Acc {
    /// Adds a signed-in profile account (the first also adds the default one).
    fn add_profile(&self, label: &str) -> Account {
        let new = NewAccount {
            id: None,
            agent_id: "claude".into(),
            label: label.into(),
            kind: AccountKind::Profile,
            profile_dir: Some(PathBuf::from(profile_dir(label))),
            needs_login: false,
        };
        lock(&self.store).add_account(new, DEFAULT_ACCOUNT_LABEL).unwrap()
    }

    fn account(&self, label: &str) -> Account {
        let all = lock(&self.store).list_accounts(Some("claude")).unwrap();
        all.into_iter().find(|a| a.label == label).unwrap()
    }

    fn limit(&self, key: &str, reason: ExhaustedReason, resets_at: Option<i64>) {
        lock(&self.limits).insert(key.into(), (reason, resets_at));
    }

    fn send(&self, chat: usize, text: &str) {
        self.core.send_message(self.chats[chat].clone(), text.into());
    }

    /// The chat's next event that matches `done`; panics after 5 s.
    fn wait(&self, chat: usize, done: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            {
                let log = self.log.borrow();
                let mut cursors = self.cursors.borrow_mut();
                while cursors[chat] < log.len() {
                    let update = &log[cursors[chat]];
                    cursors[chat] += 1;
                    if update.chat_id == self.chats[chat].chat_id && done(&update.event) {
                        return update.event.clone();
                    }
                }
            }
            match self.updates.try_recv() {
                Ok(update) => self.log.borrow_mut().push(update),
                Err(_) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "chat {chat} timed out; saw {:#?}",
                        self.log.borrow()
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn wait_status(&self, chat: usize, status: ChatStatus) {
        self.wait(chat, is_status(status));
    }

    fn events(&self, chat: usize) -> Vec<AgentEvent> {
        lock(&self.store).list_events(&self.chats[chat].chat_id).unwrap()
    }

    fn start_env(&self, n: usize) -> Vec<(String, String)> {
        lock(&self.starts)[n].env.clone()
    }

    fn chat_account(&self, chat: usize) -> Option<String> {
        self.core.chat_account(&self.chats[chat].chat_id).map(|s| s.account.label)
    }
}

#[test]
fn a_used_up_account_moves_the_turn_to_the_next_with_a_continuation_first() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.send(0, "one");
    h.wait_status(0, ChatStatus::Idle);
    assert!(h.start_env(0).is_empty(), "the default account adds no environment");
    assert_eq!(h.chat_account(0).as_deref(), Some(DEFAULT_ACCOUNT_LABEL));

    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 600));
    h.send(0, "two");
    let notice = h.wait(0, |e| matches!(e, AgentEvent::AccountSwitched { .. }));
    assert_eq!(
        notice,
        AgentEvent::AccountSwitched {
            from: DEFAULT_ACCOUNT_LABEL.into(),
            to: "A".into(),
            reason: ExhaustedReason::UsageLimit,
            resets_at: Some(T0 + 600),
        }
    );
    h.wait_status(0, ChatStatus::Idle);

    let starts = lock(&h.starts).clone();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].env, profile_env("A"));
    assert_eq!(starts[1].resume_id, None, "another profile cannot resume the old session");

    let received = lock(&h.received).clone();
    assert_eq!(received.len(), 3);
    assert_eq!(received[..2], ["one", "two"]);
    let continued = &received[2];
    assert!(continued.starts_with("[Continuing a conversation started under another account]"));
    let one = continued.find("one").unwrap();
    let reply = continued.find("Hello, one").unwrap();
    let two = continued.rfind("two").unwrap();
    assert!(one < reply && reply < two, "history first, then the request");
    assert!(continued.ends_with("two"));

    assert_eq!(h.account(DEFAULT_ACCOUNT_LABEL).exhausted_until, Some(T0 + 600));
    assert_eq!(h.chat_account(0).as_deref(), Some("A"));
    let stored = h.events(0);
    assert_eq!(switched(&stored).len(), 1);
    let exhausted = stored.iter().position(|e| matches!(e, AgentEvent::AccountExhausted { .. }));
    let notice = stored.iter().position(|e| matches!(e, AgentEvent::AccountSwitched { .. }));
    assert!(exhausted < notice);
    assert_eq!(lock(&h.store).list_chats().unwrap()[0].status, ChatStatus::Idle);
}

#[test]
fn strategies_choose_accounts_for_new_chats() {
    let d = DEFAULT_ACCOUNT_LABEL;
    let cases = [
        (SwitchStrategy::Priority, [d, d, d, d]),
        (SwitchStrategy::RoundRobin, ["B", d, "A", "B"]),
        (SwitchStrategy::LeastRecentlyUsed, [d, "B", "A", d]),
    ];
    for (strategy, expected) in cases {
        let h = acc_harness(4);
        let a = h.add_profile("A");
        let b = h.add_profile("B");
        // B was used long ago, A more recently, the default never.
        lock(&h.store).touch_account(&b.id, 1).unwrap();
        lock(&h.store).touch_account(&a.id, 2).unwrap();
        h.core.set_switch_strategy(strategy).unwrap();
        assert_eq!(h.core.switch_strategy(), strategy);
        for chat in 0..4 {
            h.send(chat, "x");
            h.wait_status(chat, ChatStatus::Idle);
        }
        let used: Vec<_> = (0..4).map(|chat| h.chat_account(chat).unwrap()).collect();
        assert_eq!(used, expected, "{strategy:?}");
        for (n, label) in expected.iter().enumerate() {
            let want = if *label == d { Vec::new() } else { profile_env(label) };
            assert_eq!(h.start_env(n), want, "{strategy:?} start {n}");
        }
    }
}

#[test]
fn with_every_account_used_up_the_chat_waits_and_resumes_after_the_reset() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.limit(&profile_dir("A"), ExhaustedReason::RateLimit, Some(T0 + 50));
    h.send(0, "go");

    assert_eq!(
        h.wait(0, |e| matches!(e, AgentEvent::NoAccountAvailable { .. })),
        AgentEvent::NoAccountAvailable { resets_at: Some(T0 + 50) }
    );
    h.wait_status(0, ChatStatus::Queued);
    assert_eq!(lock(&h.store).list_chats().unwrap()[0].status, ChatStatus::Queued);
    assert_eq!(h.core.running_turns(), 0, "a waiting chat holds no slot");
    let states: Vec<_> = h.core.accounts("claude").into_iter().map(|s| s.state).collect();
    assert!(states.iter().all(|s| matches!(s, AccountState::Exhausted { .. })), "{states:?}");

    // The reset passes: no user action needed.
    lock(&h.limits).clear();
    h.clock.set_secs(T0 + 50);
    assert_eq!(
        h.wait(0, |e| matches!(e, AgentEvent::AccountResumed { .. })),
        AgentEvent::AccountResumed { account: "A".into() }
    );
    h.wait_status(0, ChatStatus::Idle);

    assert_eq!(*lock(&h.received), ["go", "go", "go"], "the same profile resumes: no continuation");
    let starts = lock(&h.starts).clone();
    assert_eq!(starts.len(), 3);
    assert_eq!(starts[2].env, profile_env("A"));
    assert_eq!(starts[2].resume_id.as_deref(), Some("native-2"));
    let accounts = h.core.accounts("claude");
    assert!(
        matches!(accounts[0].state, AccountState::Exhausted { until, .. } if until == T0 + 100)
    );
    assert_eq!(accounts[1].state, AccountState::Ready);
}

#[test]
fn interrupt_cancels_a_wait_and_no_reset_time_means_error() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.limit(&profile_dir("A"), ExhaustedReason::AuthExpired, None);
    h.send(0, "go");
    h.wait_status(0, ChatStatus::Queued);
    // Waiting for the default account's reset; the user gives up.
    h.core.interrupt(&h.chats[0].chat_id);
    h.wait_status(0, ChatStatus::Idle);
    h.clock.set_secs(T0 + 100);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(lock(&h.received).len(), 2, "an interrupted wait does not resume");

    // Now every account needs a sign-in: no reset time, so an error.
    h.limit("", ExhaustedReason::AuthExpired, None);
    h.send(0, "again");
    assert_eq!(
        h.wait(0, |e| matches!(e, AgentEvent::NoAccountAvailable { .. })),
        AgentEvent::NoAccountAvailable { resets_at: None }
    );
    h.wait(0, |e| matches!(e, AgentEvent::Error { fatal: true, .. }));
    h.wait_status(0, ChatStatus::Error);
}

/// The messages of the user's that the chat said were read, in order.
fn read_texts(events: &[AgentEvent]) -> Vec<String> {
    let text_of = |id: &str| {
        events.iter().find_map(|e| match e {
            AgentEvent::UserMessage { message_id, text, .. } if message_id == id => {
                Some(text.clone())
            }
            _ => None,
        })
    };
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageRead { message_id } => text_of(message_id),
            _ => None,
        })
        .collect()
}

#[test]
fn stop_ends_a_start_that_hangs() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let hang = adapter.hang_starts.clone();
    hang.store(true, std::sync::atomic::Ordering::SeqCst);
    let h = harness(adapter);
    h.send("one");
    wait_until("the start", || lock(&h.starts).len() == 1);
    h.core.interrupt(&h.target.chat_id);
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.contains(&AgentEvent::TurnInterrupted), "{seen:#?}");
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Error { .. })), "{seen:#?}");
    assert_eq!(h.core.running_turns(), 0, "the slot is free again");

    // The chat goes on as usual, and the old Stop does not end the new turn.
    hang.store(false, std::sync::atomic::Ordering::SeqCst);
    h.send("two");
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(!seen.contains(&AgentEvent::TurnInterrupted), "{seen:#?}");
    assert!(seen.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })), "{seen:#?}");
}

#[test]
fn closing_a_chat_mid_turn_leaves_it_idle_with_nothing_waiting() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    h.send("work");
    holds.wait_held("work");
    h.send("next");
    h.collect_until(|e| matches!(e, AgentEvent::UserMessage { text, .. } if text == "next"));
    h.core.close_chat(&h.target.chat_id);
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.contains(&AgentEvent::TurnInterrupted), "{seen:#?}");
    assert_eq!(h.stored_status(), ChatStatus::Idle, "restored, it is not still running");
    assert_eq!(read_texts(&h.stored_events()), ["next"]);

    // An idle chat that is closed has nothing to add.
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.core.close_chat(&h.target.chat_id);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!h.stored_events().contains(&AgentEvent::TurnInterrupted));
}

#[test]
fn a_clear_sent_while_waiting_runs_at_stop_and_spares_the_next_conversation() {
    let h = acc_harness(1);
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.add_profile("A");
    h.limit(&profile_dir("A"), ExhaustedReason::UsageLimit, Some(T0 + 200));
    h.send(0, "go");
    h.wait_status(0, ChatStatus::Queued);
    h.core.chat_action(h.chats[0].clone(), bhippi_protocol::ChatAction::Clear);
    h.core.interrupt(&h.chats[0].chat_id);
    h.wait_status(0, ChatStatus::Idle);
    h.wait(0, is_cleared);

    lock(&h.limits).clear();
    h.clock.set_secs(T0 + 300);
    h.send(0, "a new topic");
    h.wait(0, |e| matches!(e, AgentEvent::MessageDone { .. }));
    h.wait_status(0, ChatStatus::Idle);
    std::thread::sleep(Duration::from_millis(50));
    let cleared = h.events(0).iter().filter(|e| is_cleared(e)).count();
    assert_eq!(cleared, 1, "the new conversation was cleared too");
}

#[test]
fn accounts_that_just_failed_wait_even_when_their_readings_show_room() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.limit(&profile_dir("A"), ExhaustedReason::UsageLimit, Some(T0 + 200));
    // A limit the CLI's own numbers do not show.
    *lock(&h.account_limits) = Some(bhippi_protocol::AccountUsageLimits {
        plan: None,
        windows: vec![bhippi_protocol::LimitWindow {
            kind: "five_hour".into(),
            label: "5-hour limit".into(),
            used_pct: 10.0,
            resets_at: Some(T0 + 3600),
        }],
    });
    h.send(0, "go");
    let end = h.wait(0, |e| {
        matches!(e, AgentEvent::Status { status: ChatStatus::Queued | ChatStatus::Error })
    });
    assert_eq!(end, AgentEvent::Status { status: ChatStatus::Queued });
    assert!(
        h.events(0).contains(&AgentEvent::NoAccountAvailable { resets_at: Some(T0 + 100) }),
        "{:#?}",
        h.events(0)
    );
    assert_eq!(h.account("A").exhausted_until, Some(T0 + 200));
}

#[test]
fn another_sign_in_does_not_inherit_the_used_up_mark() {
    let h = acc_harness(0);
    let a = h.add_profile("A");
    let check = || h.core.check_account(&a.id).recv_blocking().unwrap().unwrap();
    let sign_in = |email: &str| {
        lock(&h.logins).insert(profile_dir("A"), identity(email));
    };
    sign_in("one@x.com");
    check();
    lock(&h.store)
        .mark_account_exhausted(&a.id, ExhaustedReason::UsageLimit, Some(T0 + 600))
        .unwrap();
    // The same person again: still used up.
    sign_in("ONE@x.com");
    check();
    assert_eq!(h.account("A").exhausted_until, Some(T0 + 600));
    sign_in("two@x.com");
    check();
    let now = h.account("A");
    assert_eq!((now.exhausted_until, now.needs_login), (None, false));
}

#[test]
fn stop_during_a_wait_settles_the_messages_sent_meanwhile() {
    let h = acc_harness(1);
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.add_profile("A");
    h.limit(&profile_dir("A"), ExhaustedReason::UsageLimit, Some(T0 + 200));
    h.send(0, "go");
    h.wait_status(0, ChatStatus::Queued);
    h.send(0, "hello?");
    h.wait(0, |e| matches!(e, AgentEvent::UserMessage { text, .. } if text == "hello?"));
    h.core.interrupt(&h.chats[0].chat_id);
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(read_texts(&h.events(0)), ["hello?"], "no longer shown as about to be read");
    h.clock.set_secs(T0 + 100);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!lock(&h.received).iter().any(|text| text.contains("hello?")));
}

#[test]
fn an_account_picked_while_waiting_is_asked_again_and_runs_the_message() {
    let h = acc_harness(1);
    let a = h.add_profile("A");
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 100));
    h.limit(&profile_dir("A"), ExhaustedReason::UsageLimit, Some(T0 + 200));
    h.send(0, "go");
    h.wait_status(0, ChatStatus::Queued);
    // A has room again (bought, or reset early): Bhippi's note is stale.
    lock(&h.limits).remove(&profile_dir("A"));
    h.core.set_chat_account(&h.chats[0].chat_id, Some(&a.id)).unwrap();
    h.wait(0, |e| matches!(e, AgentEvent::MessageDone { .. }));
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.chat_account(0).as_deref(), Some("A"));
    assert_eq!(h.account("A").exhausted_until, None);
}

#[test]
fn two_accounts_with_one_sign_in_are_not_tried_twice() {
    let h = acc_harness(1);
    h.add_profile("Twin");
    h.add_profile("Other");
    lock(&h.logins).insert(String::new(), identity("one@x.com"));
    lock(&h.logins).insert(profile_dir("Twin"), identity("ONE@x.com"));
    lock(&h.logins).insert(profile_dir("Other"), identity("two@x.com"));
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 600));
    h.send(0, "go");
    h.wait(0, |e| matches!(e, AgentEvent::MessageDone { .. }));
    h.wait_status(0, ChatStatus::Idle);

    let envs: Vec<_> = lock(&h.starts).iter().map(|s| s.env.clone()).collect();
    assert_eq!(envs, [Vec::new(), profile_env("Other")], "the twin shares the used-up limit");
    assert_eq!(h.account("Twin").exhausted_until, Some(T0 + 600));
    let said = h.events(0).iter().any(|e| {
        matches!(e, AgentEvent::Error { message, fatal: false }
            if message.contains("\"Twin\"") && message.contains("share one limit"))
    });
    assert!(said, "the chat says why it passed the account over");
}

#[test]
fn a_chat_waiting_for_an_account_goes_on_with_another_provider() {
    let mut claude = ScriptedAdapter::new(Script::Reply);
    claude.id = "claude";
    let mut other = ScriptedAdapter::new(Script::Reply);
    other.id = "other";
    let received = other.received.clone();
    lock(&claude.limits).insert(String::new(), (ExhaustedReason::UsageLimit, Some(4_000_000_000)));
    lock(&claude.limits)
        .insert(profile_dir("A"), (ExhaustedReason::UsageLimit, Some(4_000_000_000)));
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "claude").unwrap();
    let new = NewAccount {
        id: None,
        agent_id: "claude".into(),
        label: "A".into(),
        kind: AccountKind::Profile,
        profile_dir: Some(PathBuf::from(profile_dir("A"))),
        needs_login: false,
    };
    store.add_account(new, DEFAULT_ACCOUNT_LABEL).unwrap();
    // Moving on by itself is off, so the chat waits for the person's pick.
    store.set_setting(crate::robust::FALLBACK_SETTING, crate::robust::FALLBACK_OFF).unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) =
        Core::new(store.clone(), vec![Arc::new(claude), Arc::new(other)]).unwrap();
    let target = ChatTarget {
        chat_id: chat.id.clone(),
        agent_id: "claude".into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    let mut h = Harness { core, updates, store, target, starts: Arc::default() };
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Queued));

    // As the app does when another provider is picked.
    {
        let store = lock(&h.store);
        store.set_chat_settings(&chat.id, "other", None, None, PermissionMode::Ask).unwrap();
        store.set_native_session_id(&chat.id, None).unwrap();
        store.set_chat_account(&chat.id, None).unwrap();
    }
    h.target.agent_id = "other".into();
    h.core.retarget(h.target.clone());
    let seen = h.collect_until(is_status(ChatStatus::Idle));
    assert!(seen.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. })), "{seen:#?}");
    let received = lock(&received).clone();
    assert_eq!(received.len(), 1, "the waiting message went out once");
    assert!(received[0].ends_with("Fix the login page"), "{}", received[0]);
}

#[test]
fn an_expired_sign_in_marks_the_account_and_time_does_not_clear_it() {
    let h = acc_harness(1);
    h.add_profile("A");
    lock(&h.signed_out).push(String::new());
    h.send(0, "hi");
    h.wait_status(0, ChatStatus::Idle);

    let events = h.events(0);
    assert!(events.contains(&AgentEvent::AccountExhausted {
        reason: ExhaustedReason::AuthExpired,
        resets_at: None
    }));
    assert_eq!(
        switched(&events),
        [&AgentEvent::AccountSwitched {
            from: DEFAULT_ACCOUNT_LABEL.into(),
            to: "A".into(),
            reason: ExhaustedReason::AuthExpired,
            resets_at: None,
        }]
    );
    let default = h.account(DEFAULT_ACCOUNT_LABEL);
    assert!(default.needs_login);
    h.clock.set_secs(T0 + 365 * 24 * 3600);
    assert_eq!(h.core.accounts("claude")[0].state, AccountState::NeedsLogin);
    h.core.mark_account_signed_in(&default.id).unwrap();
    assert_eq!(h.core.accounts("claude")[0].state, AccountState::Ready);
}

#[test]
fn disabled_and_signed_out_accounts_are_skipped() {
    let h = acc_harness(1);
    let a = h.add_profile("A");
    let b = h.add_profile("B");
    let c = h.add_profile("C");
    let default = h.account(DEFAULT_ACCOUNT_LABEL);
    h.core.set_account_enabled(&default.id, false).unwrap();
    h.core.set_account_enabled(&a.id, false).unwrap();
    lock(&h.store).set_account_needs_login(&b.id, true).unwrap();
    assert_eq!(h.core.accounts("claude")[0].state, AccountState::Disabled);

    h.send(0, "hi");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.start_env(0), profile_env("C"));

    // A chat on an account that gets disabled moves at its next turn.
    h.core.set_account_enabled(&a.id, true).unwrap();
    h.core.set_account_enabled(&c.id, false).unwrap();
    h.send(0, "next");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.start_env(1), profile_env("A"));
}

#[test]
fn with_auto_switch_off_the_chat_stays_and_shows_the_error() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.core.set_auto_switch(false).unwrap();
    assert!(!h.core.auto_switch());
    h.limit("", ExhaustedReason::UsageLimit, None);
    h.send(0, "hi");
    h.wait(0, |e| matches!(e, AgentEvent::Error { fatal: false, .. }));
    h.wait_status(0, ChatStatus::Error);

    h.send(0, "again");
    h.wait(0, |e| matches!(e, AgentEvent::AccountExhausted { .. }));
    h.wait_status(0, ChatStatus::Error);
    assert_eq!(lock(&h.starts).len(), 1, "no new session on another account");
    assert_eq!(*lock(&h.received), ["hi", "again"]);
    assert!(switched(&h.events(0)).is_empty());
    // The default cool-down applies, since no reset time was given.
    assert_eq!(h.account(DEFAULT_ACCOUNT_LABEL).exhausted_until, Some(T0 + DEFAULT_COOLDOWN_SECS));
}

#[test]
fn an_agent_without_accounts_behaves_as_before() {
    let h = acc_harness(1);
    h.send(0, "one");
    h.wait_status(0, ChatStatus::Idle);
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 60));
    h.send(0, "two");
    h.wait_status(0, ChatStatus::Error);

    assert!(h.start_env(0).is_empty());
    assert_eq!(lock(&h.starts).len(), 1);
    assert!(lock(&h.store).list_accounts(None).unwrap().is_empty());
    assert_eq!(h.chat_account(0), None);
    let events = h.events(0);
    let names = type_names(&events);
    assert!(names.contains(&"account-exhausted"));
    for absent in ["account-switched", "no-account-available", "account-resumed"] {
        assert!(!names.contains(&absent));
    }
}

#[test]
fn an_api_key_reaches_only_the_agent_environment() {
    const KEY: &str = "sk-ant-TEST-never-stored-0042";
    let h = acc_harness(2);
    let account = h.core.add_api_key_account("claude", "Key", &format!("  {KEY} ")).unwrap();
    assert_eq!(account.kind, AccountKind::ApiKey);
    assert_eq!(lock(&h.secrets.0).get(&account.id).map(String::as_str), Some(KEY));

    h.limit("", ExhaustedReason::RateLimit, None);
    h.send(0, "hi");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.start_env(1), [("ANTHROPIC_API_KEY".to_string(), KEY.to_string())]);
    // Default and API-key accounts share the CLI's folder, so the session resumes.
    assert_eq!(lock(&h.starts)[1].resume_id.as_deref(), Some("native-1"));
    assert_eq!(*lock(&h.received), ["hi", "hi"]);

    // A missing key fails the account as signed out, without leaking anything.
    lock(&h.secrets.0).remove(&account.id);
    h.core.set_account_enabled(&h.account(DEFAULT_ACCOUNT_LABEL).id, false).unwrap();
    h.send(1, "other");
    h.wait(1, |e| matches!(e, AgentEvent::NoAccountAvailable { .. }));
    h.wait_status(1, ChatStatus::Error);
    assert!(h.account("Key").needs_login);
    lock(&h.secrets.0).insert(account.id.clone(), KEY.into());

    let store = lock(&h.store);
    let mut dump = String::new();
    for chat in &h.chats {
        dump.push_str(&format!("{:?}", store.list_events(&chat.chat_id).unwrap()));
    }
    dump.push_str(&format!("{:?}", store.list_accounts(None).unwrap()));
    dump.push_str(&format!("{:?}", store.list_chats().unwrap()));
    for key in ["accounts.auto_switch", "accounts.strategy"] {
        dump.push_str(&format!("{:?}", store.get_setting(key).unwrap()));
    }
    drop(store);
    while let Ok(update) = h.updates.try_recv() {
        h.log.borrow_mut().push(update);
    }
    dump.push_str(&format!("{:?}", h.log.borrow()));
    dump.push_str(&format!("{:?}", h.core.accounts("claude")));
    assert!(dump.contains("Key") && dump.contains("Error"), "the dump covers accounts and errors");
    assert!(!dump.contains("TEST-never"), "the key leaked into stored data or updates");

    h.core.remove_account(&account.id).unwrap();
    assert!(lock(&h.secrets.0).get(&account.id).is_none(), "removing deletes the key");
}

#[test]
fn the_account_api_manages_profiles_settings_and_announces_changes() {
    let h = acc_harness(0);
    let updates = h.core.account_updates();
    let root = std::env::temp_dir().join(format!("bhippi-accounts-{}", uuid::Uuid::new_v4()));

    let work = h.core.create_profile_account("codex", "Work", &root).unwrap();
    let dir = root.join("codex").join(&work.id);
    assert_eq!(work.profile_dir.as_deref(), Some(dir.as_path()));
    let config = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(config.contains("cli_auth_credentials_store = \"file\""));
    let listed = h.core.accounts("codex");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].account.kind, AccountKind::Default);
    assert_eq!(listed[1].state, AccountState::NeedsLogin);
    assert_eq!(next_account_update(&updates), "codex");

    let sign_in = h.core.sign_in_command(&work.id).unwrap();
    assert_eq!(sign_in.program, "codex");
    assert_eq!(sign_in.args, ["login"]);
    assert_eq!(sign_in.env[0], ("CODEX_HOME".to_string(), dir.to_string_lossy().into_owned()));
    assert!(sign_in.env[1..].iter().all(|(_, v)| v.is_empty()), "the rest only blanks keys");
    assert!(matches!(
        h.core.add_api_key_account("codex", "Key", "sk"),
        Err(AccountError::Unsupported { .. })
    ));
    assert!(matches!(
        h.core.create_profile_account("antigravity", "x", &root),
        Err(AccountError::Unsupported { .. })
    ));
    assert!(matches!(h.core.add_api_key_account("claude", "k", "  "), Err(AccountError::EmptyKey)));
    assert_eq!(h.core.account_support("grok").kinds(), [AccountKind::Default, AccountKind::ApiKey]);

    h.core.rename_account(&work.id, "Office").unwrap();
    h.core.mark_account_signed_in(&work.id).unwrap();
    let default_id = listed[0].account.id.clone();
    h.core.reorder_accounts("codex", &[work.id.clone(), default_id]).unwrap();
    let order: Vec<_> =
        h.core.accounts("codex").into_iter().map(|s| (s.account.label, s.state)).collect();
    assert_eq!(
        order,
        [
            ("Office".to_string(), AccountState::Ready),
            (DEFAULT_ACCOUNT_LABEL.to_string(), AccountState::Ready)
        ]
    );
    assert!(h.core.auto_switch());
    assert_eq!(h.core.switch_strategy(), SwitchStrategy::Priority);

    // An exhausted account comes back by itself, and the UI hears of it.
    lock(&h.store)
        .mark_account_exhausted(&work.id, ExhaustedReason::UsageLimit, Some(T0 + 30))
        .unwrap();
    h.core.set_account_enabled(&work.id, true).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    while updates.try_recv().is_ok() {}
    assert!(matches!(
        h.core.accounts("codex")[0].state,
        AccountState::Exhausted { until, .. } if until == T0 + 30
    ));
    h.clock.set_secs(T0 + 30);
    assert_eq!(next_account_update(&updates), "codex");
    assert_eq!(h.core.accounts("codex")[0].state, AccountState::Ready);

    let removed = h.core.remove_account(&work.id).unwrap();
    assert_eq!(removed.id, work.id);
    assert_eq!(h.core.accounts("codex").len(), 1);
    // Its folder (with its login and sessions) goes too, in the background.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while dir.exists() {
        assert!(std::time::Instant::now() < deadline, "the removed profile's folder stays");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(h.core.rename_account(&work.id, "x"), Err(AccountError::UnknownAccount(_))));
    let _ = std::fs::remove_dir_all(&root);
}

fn identity(email: &str) -> bhippi_protocol::AccountIdentity {
    bhippi_protocol::AccountIdentity {
        email: Some(email.into()),
        plan: Some("Max".into()),
        ..Default::default()
    }
}

#[test]
fn checking_accounts_records_who_they_are_with_their_own_environment() {
    let h = acc_harness(0);
    let a = h.add_profile("A");
    let b = h.add_profile("B");
    let c = h.add_profile("C");
    let default = h.account(DEFAULT_ACCOUNT_LABEL);
    lock(&h.logins).insert(String::new(), identity("one@x.com"));
    lock(&h.logins).insert(profile_dir("A"), identity("two@x.com"));
    // B was signed in in a browser still logged in as the first email.
    lock(&h.logins).insert(profile_dir("B"), identity("ONE@x.com"));

    for account in [&default, &a, &b, &c] {
        h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    }
    let calls = lock(&h.auth_calls).clone();
    assert_eq!(calls[0], ("status", Vec::new()), "the default sign-in is asked as is");
    assert_eq!(calls[1], ("status", profile_env("A")), "each profile with its own folder");
    assert_eq!(calls[2], ("status", profile_env("B")));

    let all: Vec<Account> = h.core.accounts("claude").into_iter().map(|s| s.account).collect();
    let find = |id: &str| all.iter().find(|x| x.id == id).unwrap();
    assert_eq!(find(&a.id).identity, Some(identity("two@x.com")));
    assert_eq!(find(&a.id).shown_name(), "A \u{b7} t\u{2022}\u{2022}\u{2022}@x.com");
    assert_eq!(duplicate_of(find(&b.id), &all).map(|x| x.id.as_str()), Some(default.id.as_str()));
    assert_eq!(duplicate_of(find(&a.id), &all), None);
    // C has no login in its folder: it needs a sign-in, whatever the others have.
    assert_eq!(h.core.accounts("claude")[3].state, AccountState::NeedsLogin);
    assert_eq!(find(&c.id).identity, None);

    // Signing B out touches B's folder only, and forgets who it was.
    h.core.sign_out_account(&b.id).recv_blocking().unwrap().unwrap();
    assert_eq!(lock(&h.auth_calls).last().unwrap(), &("sign_out", profile_env("B")));
    let b_now = h.account("B");
    assert!(b_now.needs_login && b_now.identity.is_none());
    assert!(lock(&h.logins).contains_key(""), "the default login is untouched");
    assert!(lock(&h.logins).contains_key(&profile_dir("A")));
    // The CLI's own sign-in is never signed out from Bhippi.
    assert!(h.core.sign_out_account(&default.id).recv_blocking().unwrap().is_err());
    assert_eq!(lock(&h.auth_calls).len(), 5);
}

#[test]
fn checking_an_account_saves_its_direct_usage_limits_under_its_own_key() {
    let h = acc_harness(0);
    let account = h.add_profile("Codex second");
    lock(&h.logins).insert(profile_dir("Codex second"), identity("second@x.com"));
    *lock(&h.account_limits) = Some(bhippi_protocol::AccountUsageLimits {
        plan: Some("Plus".into()),
        windows: vec![bhippi_protocol::LimitWindow {
            kind: "codex:primary".into(),
            label: "Monthly limit".into(),
            used_pct: 37.0,
            resets_at: Some(T0 + 3600),
        }],
    });

    h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();

    let reading = lock(&h.store).usage_limits(&account.id).unwrap().unwrap();
    assert_eq!(reading.agent_id, "claude");
    assert_eq!(reading.plan.as_deref(), Some("Plus"));
    assert_eq!(reading.windows[0].label, "Monthly limit");
    assert_eq!(reading.windows[0].used_pct, 37.0);
    assert_eq!(lock(&h.store).usage_limits("claude:default").unwrap(), None);
}

#[test]
fn checking_fresh_usage_clears_an_expired_account_cooldown() {
    let h = acc_harness(0);
    let account = h.add_profile("Recovered");
    lock(&h.logins).insert(profile_dir("Recovered"), identity("recovered@x.com"));
    lock(&h.store)
        .mark_account_exhausted(&account.id, ExhaustedReason::UsageLimit, Some(T0 + 3600))
        .unwrap();
    *lock(&h.account_limits) = Some(bhippi_protocol::AccountUsageLimits {
        plan: Some("Team".into()),
        windows: vec![
            bhippi_protocol::LimitWindow {
                kind: "five_hour".into(),
                label: "5-hour limit".into(),
                used_pct: 0.0,
                resets_at: Some(T0 - 60),
            },
            bhippi_protocol::LimitWindow {
                kind: "seven_day".into(),
                label: "Weekly".into(),
                used_pct: 1.0,
                resets_at: Some(T0 + 5 * 86_400),
            },
        ],
    });
    h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    assert!(
        h.core.accounts("claude").iter().any(|status| {
            status.account.id == account.id && status.state == AccountState::Ready
        })
    );
}
#[test]
fn routing_releases_an_account_when_its_saved_window_has_reset() {
    let h = acc_harness(1);
    let account = h.add_profile("Snapshot");
    h.core.set_chat_account(&h.chats[0].chat_id, Some(&account.id)).unwrap();
    lock(&h.store)
        .mark_account_exhausted(&account.id, ExhaustedReason::UsageLimit, Some(T0 + 3600))
        .unwrap();
    let snapshot = bhippi_protocol::LimitsSnapshot {
        agent_id: "claude".into(),
        plan: Some("Team".into()),
        windows: vec![
            bhippi_protocol::LimitWindow {
                kind: "five_hour".into(),
                label: "5-hour limit".into(),
                used_pct: 0.0,
                resets_at: Some(T0 - 60),
            },
            bhippi_protocol::LimitWindow {
                kind: "seven_day".into(),
                label: "Weekly".into(),
                used_pct: 1.0,
                resets_at: Some(T0 + 5 * 86_400),
            },
        ],
        updated_at_ms: T0 * 1000,
    };
    lock(&h.store).set_usage_limits(&account.id, &snapshot).unwrap();

    let next = h.core.next_account(&h.chats[0].chat_id, "claude").unwrap();

    assert_eq!(next.id, account.id);
    assert!(
        h.core.accounts("claude").iter().any(|status| {
            status.account.id == account.id && status.state == AccountState::Ready
        })
    );
}
#[test]
fn a_switch_shows_the_account_now_in_use() {
    let h = acc_harness(1);
    let a = h.add_profile("A");
    lock(&h.logins).insert(profile_dir("A"), identity("two@x.com"));
    h.core.check_account(&a.id).recv_blocking().unwrap().unwrap();
    h.send(0, "one");
    h.wait_status(0, ChatStatus::Idle);
    let shown = |h: &Acc| h.core.chat_account(&h.chats[0].chat_id).map(|s| s.account.shown_name());
    assert_eq!(shown(&h).as_deref(), Some(DEFAULT_ACCOUNT_LABEL));

    // The default account hits its 5-hour limit: the chat moves on to A.
    h.limit("", ExhaustedReason::UsageLimit, Some(T0 + 3600));
    h.send(0, "two");
    h.wait(0, |e| matches!(e, AgentEvent::AccountSwitched { .. }));
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(shown(&h).as_deref(), Some("A \u{b7} t\u{2022}\u{2022}\u{2022}@x.com"));
    let states: Vec<_> = h.core.accounts("claude").into_iter().map(|s| s.state).collect();
    assert!(matches!(states[0], AccountState::Exhausted { until, .. } if until == T0 + 3600));
    assert_eq!(states[1], AccountState::Ready);
    // Its plan limits are read under A's own key from now on.
    assert_eq!(
        lock(&h.store).chat_account_id(&h.chats[0].chat_id).unwrap().as_deref(),
        Some(a.id.as_str())
    );
}

// ----- The hub: handoffs and chats started outside the UI -----

/// Waits until `chat_id`'s stored events satisfy `done`.
fn wait_stored(store: &SharedStore, chat_id: &str, done: impl Fn(&[AgentEvent]) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let events = lock(store).list_events(chat_id).unwrap();
        if done(&events) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "timed out; stored {events:#?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn replied(events: &[AgentEvent]) -> bool {
    events.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. }))
        && matches!(events.last(), Some(AgentEvent::Status { status: ChatStatus::Idle }))
}

#[test]
fn orchestrator_submission_preserves_files_and_immediate_steering() {
    let mut adapter = ScriptedAdapter::new(Script::AskFirst);
    adapter.steer = true;
    let controls = adapter.controls.clone();
    let files = adapter.files.clone();
    let h = harness(adapter);
    let hub = h.core.hub();
    let id = &h.target.chat_id;
    let clip = std::path::PathBuf::from("clip.mp4");
    hub.submit(id, "inspect", vec![clip.clone()], Some(true)).unwrap();
    h.collect_until(is_status(ChatStatus::Waiting));
    assert_eq!(lock(&files)[0], vec![clip.clone()]);
    hub.submit(id, "redirect", vec![clip.clone()], Some(true)).unwrap();
    wait_until("immediate steer with the video", || {
        lock(&controls).iter().any(|c| {
            matches!(c, SessionCommand::Steer { input, now: true, .. }
            if input.text == "redirect" && input.files == std::slice::from_ref(&clip))
        })
    });
    h.core.interrupt(id);
}

#[test]
fn hub_recovers_a_disconnected_chat_actor() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let id = &h.target.chat_id;
    let (tx, rx) = async_channel::unbounded();
    drop(rx);
    lock(&h.core.inner.chats).insert(id.clone(), tx);
    h.core.set_max_running(1);
    let (grants, old_rx) = async_channel::unbounded();
    {
        let mut scheduler = lock(&h.core.inner.scheduler);
        scheduler.request("busy", crate::scheduler::Priority::User, &grants);
        scheduler.request(id, crate::scheduler::Priority::Background, &grants);
        assert_eq!(scheduler.queued(), 1);
    }
    drop(old_rx);
    let hub = h.core.hub();
    hub.send(id, "recover").unwrap();
    assert!(!lock(&h.core.inner.chats)[id].is_closed());
    wait_until("replacement worker to queue", || h.core.queued_chats() == 1);
    lock(&h.core.inner.scheduler).release("busy");
    wait_stored(&h.store, id, replied);
    assert_eq!(hub.last_reply(id).unwrap().as_deref(), Some("Hello, recover"));
}

#[test]
fn the_hub_creates_chats_sends_and_reads_replies() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let notices = h.core.notices();
    let project_id = lock(&h.store).list_projects().unwrap()[0].id.clone();
    let chat = hub
        .create_chat(NewChat {
            project_id,
            agent_id: "scripted".into(),
            model: Some("m1".into()),
            effort: None,
            mode: PermissionMode::Plan,
            origin: ChatOrigin::Orchestrator,
            parent_chat_id: Some(h.target.chat_id.clone()),
            placement: Placement::Auto,
        })
        .unwrap();
    assert_eq!(chat.planet_name, "Mercury");
    assert_eq!(
        (chat.origin, chat.mode, chat.model.as_deref()),
        (ChatOrigin::Orchestrator, PermissionMode::Plan, Some("m1"))
    );
    assert_eq!(notices.try_recv(), Ok(HubNotice::ChatsChanged));
    assert_eq!(
        lock(&h.store).count_children(&h.target.chat_id, ChatOrigin::Orchestrator).unwrap(),
        1
    );

    assert_eq!(hub.last_reply(&chat.id).unwrap(), None);
    hub.send(&chat.id, "brief").unwrap();
    wait_stored(&h.store, &chat.id, replied);
    assert_eq!(hub.last_reply(&chat.id).unwrap().as_deref(), Some("Hello, brief"));
    assert_eq!(hub.status(&chat.id).unwrap(), ChatStatus::Idle);
    // The session ran with the chat's saved settings.
    let starts = lock(&h.starts);
    assert_eq!((starts[0].model.as_deref(), starts[0].mode), (Some("m1"), PermissionMode::Plan));
    drop(starts);

    assert!(matches!(hub.send("nope", "x"), Err(HubError::UnknownChat(_))));
    let unknown = NewChat {
        project_id: "p".into(),
        agent_id: "missing".into(),
        model: None,
        effort: None,
        mode: PermissionMode::Ask,
        origin: ChatOrigin::User,
        parent_chat_id: None,
        placement: Placement::Shared,
    };
    assert!(matches!(hub.create_chat(unknown), Err(HubError::UnknownAgent(_))));
}

#[test]
fn a_handoff_links_both_chats_and_sends_the_brief_first() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("build the parser");
    h.collect_until(is_status(ChatStatus::Idle));
    let hub = h.core.hub();
    let source = h.target.chat_id.clone();

    let draft = hub.draft_brief(&source, Some("Mind the tests")).unwrap();
    assert!(draft.brief.starts_with("# Handoff from Sun (Scripted · demo-app)"), "{}", draft.brief);
    assert!(draft.brief.contains("## Goal\nbuild the parser"));
    assert!(draft.brief.contains("Mind the tests"));
    assert!(draft.brief.contains("> Hello, build the parser"));
    assert!(draft.brief.contains("same project folder"));

    let outcome = hub
        .handoff(HandoffRequest {
            from_chat_id: source.clone(),
            agent_id: "scripted".into(),
            brief_md: format!("  {}  ", draft.brief),
            files: vec!["src/parser.rs".into()],
            same_workspace: true,
            ..Default::default()
        })
        .unwrap();
    let target = outcome.chat.clone();
    assert_eq!(target.planet_name, "Mercury");
    assert_eq!(
        (target.origin, target.parent_chat_id.as_deref()),
        (ChatOrigin::Handoff, Some(source.as_str()))
    );
    // Same folder as the source (shared; worktree sharing is covered by the store's tests).
    assert_eq!(target.branch, None);
    assert_eq!(outcome.handoff.files, ["src/parser.rs"]);
    assert_eq!(outcome.handoff.brief_md, draft.brief.trim());

    wait_stored(&h.store, &target.id, replied);
    let received = lock(&h.store).list_events(&target.id).unwrap();
    assert!(
        matches!(&received[0], AgentEvent::Handoff { direction: HandoffDirection::From, chat_name, chat_id, .. } if chat_name == "Sun" && *chat_id == source)
    );
    assert!(
        matches!(&received[1], AgentEvent::UserMessage { text, .. } if text.starts_with("# Handoff from Sun"))
    );
    wait_stored(&h.store, &source, |events| {
        events.iter().any(|e| matches!(e, AgentEvent::HandoffReport { .. }))
    });
    let sent = lock(&h.store).list_events(&source).unwrap();
    assert!(sent.iter().any(|e| matches!(e, AgentEvent::Handoff { direction: HandoffDirection::To, chat_name, .. } if chat_name == "Mercury")));
    // Once Mercury's first turn ended, Sun got a report with its reply.
    let report = sent.iter().find_map(|e| match e {
        AgentEvent::HandoffReport { chat_name, summary, ok, chat_id, .. } => {
            Some((chat_name.clone(), summary.clone(), *ok, chat_id.clone()))
        }
        _ => None,
    });
    let (name, summary, ok, report_chat) = report.expect("a report in the source chat");
    assert_eq!((name.as_str(), ok, report_chat.as_str()), ("Mercury", true, target.id.as_str()));
    assert!(summary.starts_with("Hello, # Handoff from Sun"), "{summary}");
    // The new chat's first turn ended, so the handoff is done.
    let stored = lock(&h.store).handoff(&outcome.handoff.id).unwrap().unwrap();
    assert_eq!(stored.status, bhippi_protocol::HandoffStatus::Done);
    let starts = lock(&h.starts);
    assert_eq!(starts.last().unwrap().cwd, Path::new(r"D:\Projects\demo-app"));
    drop(starts);

    let empty = HandoffRequest {
        from_chat_id: source,
        agent_id: "scripted".into(),
        brief_md: "   ".into(),
        same_workspace: true,
        ..Default::default()
    };
    assert!(matches!(hub.handoff(empty), Err(HubError::Invalid(_))));
}

#[test]
fn a_handoff_can_go_to_an_existing_chat_or_another_project() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("build the parser");
    h.collect_until(is_status(ChatStatus::Idle));
    let hub = h.core.hub();
    let source = h.target.chat_id.clone();
    let project = hub.chat(&source).unwrap().project_id;
    let existing = lock(&h.store).create_chat(&project, "scripted").unwrap();

    // To itself, or to an unknown chat: refused.
    let to = |chat: &str| HandoffRequest {
        from_chat_id: source.clone(),
        to_chat_id: Some(chat.to_string()),
        brief_md: "# Handoff from Sun\n\n## Goal\nparse".into(),
        ..Default::default()
    };
    assert!(matches!(hub.handoff(to(&source)), Err(HubError::Invalid(_))));
    assert!(matches!(hub.handoff(to("nope")), Err(HubError::UnknownChat(_))));

    let outcome = hub.handoff(to(&existing.id)).unwrap();
    assert_eq!(outcome.chat.id, existing.id);
    // The existing chat keeps its origin; it gets the link and the brief.
    assert_eq!(outcome.chat.origin, ChatOrigin::User);
    wait_stored(&h.store, &existing.id, replied);
    let received = lock(&h.store).list_events(&existing.id).unwrap();
    assert!(matches!(&received[0], AgentEvent::Handoff { direction: HandoffDirection::From, .. }));
    assert!(
        matches!(&received[1], AgentEvent::UserMessage { text, .. } if text.starts_with("# Handoff"))
    );
    wait_stored(&h.store, &source, |events| {
        events.iter().any(|e| matches!(e, AgentEvent::HandoffReport { chat_name, ok: true, .. } if *chat_name == existing.planet_name))
    });

    // A new chat in another project works in that project's folder.
    let other = lock(&h.store).add_project(r"D:\Projects\other-app").unwrap();
    let outcome = hub
        .handoff(HandoffRequest {
            from_chat_id: source.clone(),
            project_id: Some(other.id.clone()),
            agent_id: "scripted".into(),
            brief_md: "# Handoff from Sun\n\n## Goal\nport it".into(),
            same_workspace: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(outcome.chat.project_id, other.id);
    assert_eq!(outcome.chat.origin, ChatOrigin::Handoff);
    wait_stored(&h.store, &outcome.chat.id, replied);
    let starts = lock(&h.starts);
    assert_eq!(starts.last().unwrap().cwd, Path::new(r"D:\Projects\other-app"));
}

#[test]
fn the_chats_own_agent_can_write_the_brief() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("build the parser");
    h.collect_until(is_status(ChatStatus::Idle));
    let hub = h.core.hub();
    let source = h.target.chat_id.clone();
    // The scripted agent answers "Hello, <first line of the prompt>".
    let draft = hub.agent_brief(&source, Some("Mind the tests"), Duration::from_secs(10)).unwrap();
    assert!(
        draft.brief.starts_with("# Handoff from Sun\n\nHello, Bhippi: the user"),
        "{}",
        draft.brief
    );
    assert!(draft.brief.contains("## How to verify"), "{}", draft.brief);
    // The note was in the prompt the agent answered, so it is not added twice.
    assert_eq!(draft.brief.matches("Mind the tests").count(), 1, "{}", draft.brief);
    let events = lock(&h.store).list_events(&source).unwrap();
    assert!(events.iter().any(
        |e| matches!(e, AgentEvent::UserMessage { text, .. } if text.contains("## How to verify"))
    ));
}

#[test]
fn a_busy_or_silent_agent_does_not_write_the_brief() {
    let h = harness(ScriptedAdapter::new(Script::Hold));
    let hub = h.core.hub();
    let source = h.target.chat_id.clone();
    let err = hub.agent_brief(&source, None, Duration::from_millis(400)).unwrap_err();
    assert!(err.to_string().contains("did not answer within"), "{err}");
    // Still held open, so the chat is busy: no second try.
    let err = hub.agent_brief(&source, None, Duration::from_millis(400)).unwrap_err();
    assert!(err.to_string().contains("busy"), "{err}");
}

#[test]
fn a_run_spends_what_its_chats_report() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let lead = h.target.chat_id.clone();
    let project = hub.chat(&lead).unwrap().project_id;
    let usage = |cost| AgentEvent::Usage {
        input_tokens: None,
        output_tokens: None,
        cache_tokens: None,
        cost_usd: Some(cost),
        context_used: None,
        context_limit: None,
    };
    let mut spawned = Vec::new();
    for _ in 0..2 {
        let chat = hub
            .create_chat(NewChat {
                project_id: project.clone(),
                agent_id: "scripted".into(),
                model: None,
                effort: None,
                mode: PermissionMode::Auto,
                origin: ChatOrigin::Orchestrator,
                parent_chat_id: Some(lead.clone()),
                placement: Placement::Shared,
            })
            .unwrap();
        spawned.push(chat.id);
    }
    {
        let mut store = lock(&h.store);
        store.append_event(&spawned[0], &usage(1.25)).unwrap();
        store.append_event(&spawned[1], &usage(2.5)).unwrap();
        store.append_event(&spawned[1], &usage(1.25)).unwrap();
        // The lead's own spending is not the run's chats'.
        store.append_event(&lead, &usage(9.)).unwrap();
    }
    assert!((hub.run_spent(&lead) - 5.).abs() < 1e-9);
    // No budget by default: spending never stops a run on its own.
    assert!(!hub.run_budget(&lead).is_reached(), "no limit by default");
    crate::orchestrator::OrchestratorSettings { budget_cents: 500, ..Default::default() }
        .save(&lock(&h.store))
        .unwrap();
    assert!(hub.run_budget(&lead).is_reached(), "$5.00 of a $5.00 budget the user set");
    crate::orchestrator::OrchestratorSettings { budget_cents: 0, ..Default::default() }
        .save(&lock(&h.store))
        .unwrap();
    assert!(!hub.run_budget(&lead).is_reached());
    assert_eq!(hub.run_spent("nobody"), 0.);

    // A chat whose agent reports tokens but no cost (like Codex) counts at
    // standard API rates: 1M input tokens at the default $3 per million.
    let quiet = hub
        .create_chat(NewChat {
            project_id: project.clone(),
            agent_id: "scripted".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Auto,
            origin: ChatOrigin::Orchestrator,
            parent_chat_id: Some(lead.clone()),
            placement: Placement::Shared,
        })
        .unwrap();
    let tokens = AgentEvent::Usage {
        input_tokens: Some(1_000_000),
        output_tokens: Some(0),
        cache_tokens: None,
        cost_usd: None,
        context_used: None,
        context_limit: None,
    };
    lock(&h.store).append_event(&quiet.id, &tokens).unwrap();
    let expected = 5. + crate::prices::DEFAULT.input;
    assert!((hub.run_spent(&lead) - expected).abs() < 1e-9, "{}", hub.run_spent(&lead));
}

#[test]
fn the_orchestrator_works_in_a_hidden_project() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let dir = std::env::temp_dir().join(format!("bhippi-orch-{}", uuid::Uuid::new_v4().simple()));
    let project = hub.orchestrator_project(&dir).unwrap();
    assert_eq!(hub.orchestrator_project(&dir).unwrap(), project);
    assert!(dir.is_dir());
    assert!(!lock(&h.store).list_projects().unwrap().iter().any(|p| p.id == project.id));

    let root = dir.join("projects");
    let made = hub.create_project(&root, "Invoice Tracker").unwrap();
    assert_eq!(made.name, "Invoice Tracker");
    assert_eq!(h.core.notices().try_recv(), Ok(HubNotice::ProjectsChanged));
    assert!(hub.create_project(&root, "Invoice Tracker").is_err());
    assert!(hub.create_project(&root, "a/b").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

// ----- Sub-chats -----

fn subchat(parent: &str, brief: &str, by_agent: bool) -> SubChatRequest {
    SubChatRequest {
        parent_chat_id: parent.into(),
        brief: brief.into(),
        by_agent,
        ..Default::default()
    }
}

fn has_report(events: &[AgentEvent], name: &str) -> bool {
    events.iter().any(
        |e| matches!(e, AgentEvent::SubChatReport { chat_name, ok: true, .. } if chat_name == name),
    )
}

fn results_sent(events: &[AgentEvent]) -> usize {
    events
        .iter()
        .filter(|e| {
            matches!(e, AgentEvent::UserMessage { text, .. } if text.starts_with("[Bhippi] Results"))
        })
        .count()
}

#[test]
fn an_agents_sub_chat_reports_back_and_its_result_reaches_the_idle_parent() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("plan the work");
    h.collect_until(is_status(ChatStatus::Idle));
    let hub = h.core.hub();
    let parent = h.target.chat_id.clone();

    let child = hub.spawn_subchat(subchat(&parent, "Write the parser tests", true)).unwrap();
    assert_eq!(child.origin, ChatOrigin::SubChat);
    assert_eq!(child.parent_chat_id.as_deref(), Some(parent.as_str()));
    assert_eq!(child.project_id, lock(&h.store).chat(&parent).unwrap().unwrap().project_id);
    wait_stored(&h.store, &child.id, replied);
    let first = lock(&h.store).list_events(&child.id).unwrap();
    assert!(matches!(
        &first[0],
        AgentEvent::UserMessage { text, .. } if text.starts_with("# Sub-chat brief from Sun")
            && text.ends_with("Write the parser tests")
    ));

    // The parent shows a card, then its agent gets the result and answers it.
    wait_stored(&h.store, &parent, |events| {
        has_report(events, &child.planet_name) && results_sent(events) == 1 && replied(events)
    });
    assert_eq!(
        lock(&h.store).result_state(&child.id).unwrap(),
        Some(bhippi_store::ResultState::Delivered)
    );
    let events = lock(&h.store).list_events(&parent).unwrap();
    let delivered = events
        .iter()
        .find_map(|e| match e {
            AgentEvent::UserMessage { text, .. } if text.starts_with("[Bhippi]") => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(
        delivered.contains(&format!("## {} finished [chat id {}]", child.planet_name, child.id))
    );
    assert!(delivered.contains("Hello, # Sub-chat brief from Sun"));
    // Delivered once, not again after the parent's next turn.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(results_sent(&lock(&h.store).list_events(&parent).unwrap()), 1);
}

#[test]
fn a_users_sub_chat_only_leaves_a_card() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let parent = h.target.chat_id.clone();
    let child = hub.spawn_subchat(subchat(&parent, "Look into the flaky test", false)).unwrap();
    assert_eq!(child.origin, ChatOrigin::SubChatUser);
    wait_stored(&h.store, &parent, |events| has_report(events, &child.planet_name));
    std::thread::sleep(Duration::from_millis(100));
    let events = lock(&h.store).list_events(&parent).unwrap();
    assert_eq!(results_sent(&events), 0);
    assert_eq!(lock(&h.store).result_state(&child.id).unwrap(), None);
}

#[test]
fn a_busy_parent_gets_results_when_its_turn_ends_unless_it_collected_them() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let received = adapter.received.clone();
    let h = harness(adapter);
    let hub = h.core.hub();
    let parent = h.target.chat_id.clone();
    h.send("lead");
    holds.wait_held("lead");

    let brief = |text: &str| subchats::child_brief("Sun", true, text, None);
    let a = hub.spawn_subchat(subchat(&parent, "part a", true)).unwrap();
    let b = hub.spawn_subchat(subchat(&parent, "part b", true)).unwrap();
    holds.finish(&brief("part a"));
    holds.finish(&brief("part b"));
    wait_stored(&h.store, &parent, |events| {
        has_report(events, &a.planet_name) && has_report(events, &b.planet_name)
    });
    // The lead is still working (maybe waiting for them): nothing is sent yet.
    assert_eq!(results_sent(&lock(&h.store).list_events(&parent).unwrap()), 0);
    // It reads one of them itself.
    hub.collect_result(&b.id);

    holds.finish("lead");
    wait_stored(&h.store, &parent, |events| results_sent(events) == 1);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let delivered = loop {
        let found = lock(&received).iter().find(|t| t.starts_with("[Bhippi] Results")).cloned();
        if let Some(found) = found {
            break found;
        }
        assert!(std::time::Instant::now() < deadline, "the results never reached the agent");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(delivered.contains(&a.planet_name), "{delivered}");
    assert!(!delivered.contains(&b.planet_name), "{delivered}");
    assert_eq!(
        lock(&h.store).result_state(&b.id).unwrap(),
        Some(bhippi_store::ResultState::Collected)
    );
}

#[test]
fn only_unfinished_subchats_occupy_slots() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let root = h.target.chat_id.clone();
    subchats::SubChatSettings { max_children: 1, ..Default::default() }
        .save(&lock(&h.store))
        .unwrap();
    let child = hub.spawn_subchat(subchat(&root, "finish", true)).unwrap();
    hub.wait_for(std::slice::from_ref(&child.id), false, std::time::Duration::from_secs(5))
        .unwrap();
    for status in [
        ChatStatus::Running,
        ChatStatus::Waiting,
        ChatStatus::Queued,
        ChatStatus::Done,
        ChatStatus::Error,
        ChatStatus::Idle,
    ] {
        lock(&h.store).set_chat_status(&child.id, status).unwrap();
        assert_eq!(hub.spawn_refusal(&root).is_none(), crate::is_settled(status), "{status:?}");
    }
}

#[test]
fn spawning_stops_at_the_switch_depth_count_and_tree_budget() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let hub = h.core.hub();
    let root = h.target.chat_id.clone();
    let save = |settings: subchats::SubChatSettings| settings.save(&lock(&h.store)).unwrap();
    let refused = |result: Result<bhippi_protocol::Chat, HubError>, words: &str| match result {
        Err(HubError::Invalid(message)) => assert!(message.contains(words), "{message}"),
        other => panic!("expected a refusal with {words:?}, got {other:?}"),
    };

    save(subchats::SubChatSettings { enabled: true, max_children: 2, max_depth: 2, team: false });
    let a = hub.spawn_subchat(subchat(&root, "a", true)).unwrap();
    hub.spawn_subchat(subchat(&root, "b", true)).unwrap();
    refused(hub.spawn_subchat(subchat(&root, "c", true)), "the limit (2)");
    let a1 = hub.spawn_subchat(subchat(&a.id, "a1", true)).unwrap();
    refused(hub.spawn_subchat(subchat(&a1.id, "a1x", true)), "only 2 deep");
    refused(hub.spawn_subchat(subchat(&root, "  ", true)), "empty");

    // Archiving a sub-chat frees its place.
    lock(&h.store).archive_chat(&a.id).unwrap();
    let c = hub.spawn_subchat(subchat(&root, "c", true)).unwrap();

    // The budget covers the whole tree, from any chat in it.
    crate::orchestrator::OrchestratorSettings { budget_cents: 100, ..Default::default() }
        .save(&lock(&h.store))
        .unwrap();
    let usage = AgentEvent::Usage {
        input_tokens: None,
        output_tokens: None,
        cache_tokens: None,
        cost_usd: Some(1.),
        context_used: None,
        context_limit: None,
    };
    lock(&h.store).append_event(&a1.id, &usage).unwrap();
    assert!(hub.tree_budget(&c.id).is_reached());
    assert!((hub.run_spent(&root) - 1.).abs() < 1e-9);
    save(subchats::SubChatSettings { max_children: 4, ..Default::default() });
    refused(hub.spawn_subchat(subchat(&root, "d", true)), "Budget reached");
    refused(hub.spawn_subchat(subchat(&c.id, "c1", true)), "Budget reached");

    save(subchats::SubChatSettings { enabled: false, ..Default::default() });
    refused(hub.spawn_subchat(subchat(&root, "e", true)), "turned sub-chats off");
}

#[test]
fn waiting_for_sub_chats_returns_when_they_settle_or_time_runs_out() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    let hub = h.core.hub();
    let parent = h.target.chat_id.clone();
    let child = hub.spawn_subchat(subchat(&parent, "slow part", true)).unwrap();
    let text = subchats::child_brief("Sun", true, "slow part", None);
    holds.wait_held(&text);

    let ids = vec![child.id.clone()];
    let early = hub.wait_for(&ids, false, Duration::from_millis(50)).unwrap();
    assert!(!early.finished);
    assert_eq!(early.chats[0].status, ChatStatus::Running);

    let waiter = {
        let hub = hub.clone();
        let ids = ids.clone();
        std::thread::spawn(move || hub.wait_for(&ids, false, Duration::from_secs(5)).unwrap())
    };
    std::thread::sleep(Duration::from_millis(50));
    holds.finish(&text);
    let started = std::time::Instant::now();
    let outcome = waiter.join().unwrap();
    assert!(outcome.finished);
    assert_eq!(outcome.chats[0].status, ChatStatus::Idle);
    assert!(started.elapsed() < Duration::from_secs(2), "woken by the status change");
    assert!(hub.wait_for(&["nope".into()], true, Duration::ZERO).is_err());
}

#[test]
fn picking_an_account_of_the_same_folder_keeps_the_session() {
    let h = acc_harness(1);
    h.add_profile("A");
    h.send(0, "one");
    h.wait_status(0, ChatStatus::Idle);
    let id = &h.chats[0].chat_id;
    let native = lock(&h.store).native_session_id(id).unwrap();
    assert!(native.is_some());
    // Picking the account the chat is on already changes nothing.
    let default = h.account(DEFAULT_ACCOUNT_LABEL);
    h.core.set_chat_account(id, Some(&default.id)).unwrap();
    assert_eq!(lock(&h.store).native_session_id(id).unwrap(), native);
    // Another folder: its CLI cannot have this session.
    h.core.set_chat_account(id, Some(&h.account("A").id)).unwrap();
    assert_eq!(lock(&h.store).native_session_id(id).unwrap(), None);
}

/// The model picker moved a chat to another provider and one of its account
/// tiles: the first message runs there, on that account, without an error.
#[test]
fn the_first_message_after_switching_provider_runs_on_the_picked_account() {
    let first = ScriptedAdapter::new(Script::Reply);
    let mut claude = ScriptedAdapter::new(Script::Reply);
    claude.id = "claude";
    let (starts, received) = (claude.starts.clone(), claude.received.clone());
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let mut profile = |label: &str| {
        let new = NewAccount {
            id: None,
            agent_id: "claude".into(),
            label: label.into(),
            kind: AccountKind::Profile,
            profile_dir: Some(PathBuf::from(profile_dir(label))),
            needs_login: false,
        };
        store.add_account(new, DEFAULT_ACCOUNT_LABEL).unwrap()
    };
    profile("A");
    let b = profile("B");
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) =
        Core::new(store.clone(), vec![Arc::new(first), Arc::new(claude)]).unwrap();
    let target = ChatTarget {
        chat_id: chat.id.clone(),
        agent_id: "scripted".into(),
        cwd: project.path.into(),
        settings: ChatSettings::default(),
    };
    let mut h = Harness { core, updates, store, target, starts: Arc::default() };
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    // As the app does for a tile of another provider: the chat's settings,
    // then the account.
    {
        let store = lock(&h.store);
        store.set_chat_settings(&chat.id, "claude", None, None, PermissionMode::Ask).unwrap();
        store.set_native_session_id(&chat.id, None).unwrap();
        store.set_chat_account(&chat.id, None).unwrap();
    }
    h.core.set_chat_account(&chat.id, Some(&b.id)).unwrap();
    h.target.agent_id = "claude".into();
    h.send("Now add tests");
    let seen = h.collect_until(|e| {
        matches!(e, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
    });
    assert!(!seen.iter().any(|e| matches!(e, AgentEvent::Error { .. })), "{seen:#?}");
    assert_eq!(seen.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
    let starts = lock(&starts);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].env, profile_env("B"), "the picked account, not the strategy's");
    assert_eq!(starts[0].resume_id, None);
    assert_eq!(h.core.chat_account(&chat.id).map(|s| s.account.label).as_deref(), Some("B"));
    let message = lock(&received)[0].clone();
    assert!(message.starts_with("[Continuing an earlier conversation]"), "{message}");
}

#[test]
fn resume_refusals_are_told_from_other_start_errors() {
    assert!(is_resume_refusal(
        "Claude Code exited during startup:\nNo conversation found with session ID: 0b1c"
    ));
    assert!(!is_resume_refusal("Claude Code exited during startup"));
    assert!(!is_resume_refusal("no answer to `initialize` within 30 s"));
}

#[test]
fn a_chat_pinned_to_an_account_runs_its_next_turn_there() {
    let h = acc_harness(1);
    let a = h.add_profile("A");
    let b = h.add_profile("B");
    let next = |h: &Acc| h.core.next_account(&h.chats[0].chat_id, "claude").map(|a| a.label);
    assert_eq!(next(&h).as_deref(), Some(DEFAULT_ACCOUNT_LABEL), "before its first turn");
    h.send(0, "one");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.chat_account(0).as_deref(), Some(DEFAULT_ACCOUNT_LABEL));

    // The composer picks B: the live session ends and the next turn starts
    // with B's own folder.
    h.core.set_chat_account(&h.chats[0].chat_id, Some(&b.id)).unwrap();
    assert_eq!(next(&h).as_deref(), Some("B"));
    h.send(0, "two");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(h.start_env(1), profile_env("B"));
    assert_eq!(h.chat_account(0).as_deref(), Some("B"));
    // B's folder does not have the default sign-in's session: nothing is
    // resumed there (the CLI would refuse), the conversation goes as a summary.
    assert_eq!(lock(&h.starts)[1].resume_id, None);
    let second = lock(&h.received)[1].clone();
    assert!(second.starts_with("[Continuing an earlier conversation]"), "{second}");
    assert!(second.ends_with("two"), "{second}");
    assert!(!h.events(0).iter().any(|e| matches!(e, AgentEvent::Error { .. })));

    // Only an enabled account of the chat's own agent can be picked.
    h.core.set_account_enabled(&a.id, false).unwrap();
    assert!(matches!(
        h.core.set_chat_account(&h.chats[0].chat_id, Some(&a.id)),
        Err(AccountError::Disabled(_))
    ));
    assert!(matches!(
        h.core.set_chat_account(&h.chats[0].chat_id, Some("nope")),
        Err(AccountError::UnknownAccount(_))
    ));
    assert!(h.core.set_chat_account("no-chat", None).is_err());
    assert_eq!(h.chat_account(0).as_deref(), Some("B"));
}

#[test]
fn a_finished_turn_is_remembered_as_activity() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("world");
    h.collect_until(is_status(ChatStatus::Idle));
    let activity = lock(&h.store).memories_of_kind(bhippi_store::MemoryKind::Activity).unwrap();
    assert_eq!(activity.len(), 1, "{activity:?}");
    let text = &activity[0].text;
    assert!(text.contains(" in demo-app (Scripted) finished: Hello, world"), "{text}");
    // The same chat again soon after: its entry is updated, not repeated.
    h.send("again");
    h.collect_until(is_status(ChatStatus::Idle));
    let activity = lock(&h.store).memories_of_kind(bhippi_store::MemoryKind::Activity).unwrap();
    assert_eq!(activity.len(), 1);
    assert!(activity[0].text.ends_with("Hello, again"), "{}", activity[0].text);
}

#[test]
fn a_message_of_the_orchestrators_own_chat_can_be_taken_back() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let mut store = Store::open_in_memory().unwrap();
    let project = store.hidden_project(r"D:\data\orchestrator", "Orchestrator").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
    // The hub knows the chat although its project is on no list.
    let target = core.hub().chat_target(&chat.id).unwrap();
    assert_eq!((target.chat_id.as_str(), target.agent_id.as_str()), (chat.id.as_str(), "scripted"));
    let h = Harness { core, updates, store, target, starts: Arc::default() };
    h.send("first");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("second");
    h.collect_until(is_status(ChatStatus::Idle));
    let second = user_ids(&h.stored_events())[1].clone();
    let outcome = rewind_now(&h, &second, RewindScope::Conversation, None).unwrap();
    assert_eq!(outcome.prefill, Some(("second".to_string(), Vec::new())));
    assert_eq!(user_texts(&bhippi_protocol::visible_events(h.stored_events())), ["first"]);
}

#[test]
fn the_orchestrator_gets_the_brains_context_when_it_changes() {
    use bhippi_store::{MemoryKind, MemorySource};
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let mut store = Store::open_in_memory().unwrap();
    let project = store.hidden_project(r"D:\data\orchestrator", "Orchestrator").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    store.add_memory(MemoryKind::Person, "Goes by Sam", MemorySource::User, None).unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
    let h = Harness {
        core,
        updates,
        store,
        target: ChatTarget {
            chat_id: chat.id,
            agent_id: "scripted".into(),
            cwd: project.path.into(),
            settings: ChatSettings::default(),
        },
        starts: Arc::default(),
    };
    // The run's own messages, not the learner's questions (asked in their own session).
    let sent = || -> Vec<String> {
        lock(&received).iter().filter(|t| !t.starts_with("You keep the memory")).cloned().collect()
    };
    h.send("hi");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("again");
    h.collect_until(is_status(ChatStatus::Idle));
    let first = sent();
    assert!(first[0].starts_with("<bhippi-context>"), "{}", first[0]);
    assert!(first[0].contains("- Goes by Sam") && first[0].ends_with("</bhippi-context>\n\nhi"));
    assert_eq!(first[1], "again", "unchanged: not sent again");
    // A new memory: the next turn gets the context again.
    lock(&h.store)
        .add_memory(MemoryKind::Preference, "Likes short answers", MemorySource::User, None)
        .unwrap();
    h.send("third");
    h.collect_until(is_status(ChatStatus::Idle));
    let third = sent();
    assert!(third[2].contains("Likes short answers") && third[2].ends_with("third"));
    // The Orchestrator's own turns are not activity.
    let activity = lock(&h.store).memories_of_kind(MemoryKind::Activity).unwrap();
    assert!(activity.is_empty(), "{activity:?}");
}

// ----- Rewind, edit, retry, fork -----

/// The ids of the user messages in the chat's log, in order.
fn user_ids(events: &[AgentEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::UserMessage { message_id, .. } => Some(message_id.clone()),
            _ => None,
        })
        .collect()
}

fn user_texts(events: &[AgentEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::UserMessage { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// How long a step that runs git may take before the test calls it hung.
/// Starting git's processes takes seconds on a loaded PC, and how fast they
/// are is not what these tests check.
const GIT_WAIT: Duration = Duration::from_secs(60);

fn rewind_now(
    h: &Harness,
    message_id: &str,
    scope: RewindScope,
    resend: Option<(String, Vec<PathBuf>)>,
) -> Result<RewindOutcome, String> {
    let rx = h.core.rewind(h.target.clone(), message_id.to_string(), scope, resend);
    let deadline = std::time::Instant::now() + GIT_WAIT;
    loop {
        if let Ok(result) = rx.try_recv() {
            return result;
        }
        assert!(std::time::Instant::now() < deadline, "the rewind never answered");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn messages_reach_the_agent_with_their_recorded_id() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let h = harness(adapter);
    h.send("world");
    h.collect_until(is_status(ChatStatus::Idle));
    // The id is what Claude gets as the message's `uuid` (rewinds name it).
    let ids = user_ids(&h.stored_events());
    assert_eq!(ids.len(), 1);
}

#[test]
fn a_rewind_without_native_support_starts_fresh_with_only_what_is_left() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("Make it purple");
    h.collect_until(is_status(ChatStatus::Idle));
    let second = user_ids(&h.stored_events())[1].clone();

    let outcome = rewind_now(&h, &second, RewindScope::Conversation, None).unwrap();
    assert!(outcome.conversation && !outcome.native);
    // The message goes back into the composer.
    assert_eq!(outcome.prefill, Some(("Make it purple".to_string(), Vec::new())));
    // The store keeps everything plus the marker; the chat forgot its session.
    let stored = h.stored_events();
    assert!(stored.iter().any(|e| matches!(e, AgentEvent::ConversationRewound { message_id, error: None } if *message_id == second)));
    assert_eq!(user_texts(&bhippi_protocol::visible_events(stored)), ["Fix the login page"]);
    assert_eq!(lock(&h.store).native_session_id(&h.target.chat_id).unwrap(), None);

    // The next message starts a fresh session carrying only what is left.
    h.send("Make it green");
    h.collect_until(is_status(ChatStatus::Idle));
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.starts_with("[Continuing an earlier conversation]"), "{last}");
    assert!(last.contains("Fix the login page"), "{last}");
    assert!(!last.contains("purple"), "{last}");
    assert!(last.ends_with("Make it green"), "{last}");
    assert_eq!(lock(&h.starts).len(), 2);
}

#[test]
fn a_native_rewind_keeps_the_session_and_asks_the_agent() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.native = true;
    let (received, controls) = (adapter.received.clone(), adapter.controls.clone());
    let h = harness(adapter);
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("two");
    h.collect_until(is_status(ChatStatus::Idle));
    let second = user_ids(&h.stored_events())[1].clone();

    let outcome = rewind_now(&h, &second, RewindScope::Conversation, None).unwrap();
    assert!(outcome.native);
    assert!(lock(&controls).contains(&SessionCommand::RewindConversation { message_id: second }));
    assert_eq!(
        lock(&h.store).native_session_id(&h.target.chat_id).unwrap().as_deref(),
        Some("native-1")
    );
    // The same session goes on; no summary is needed.
    h.send("three");
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&received).last().map(String::as_str), Some("three"));
    assert_eq!(lock(&h.starts).len(), 1);
}

#[test]
fn a_native_rewind_resumes_a_closed_session_first() {
    let mut adapter = ScriptedAdapter::new(Script::ReplyThenExit);
    adapter.native = true;
    let controls = adapter.controls.clone();
    let h = harness(adapter);
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    let first = user_ids(&h.stored_events())[0].clone();
    std::thread::sleep(Duration::from_millis(50));
    let outcome = rewind_now(&h, &first, RewindScope::Conversation, None).unwrap();
    assert!(outcome.native, "{outcome:?}");
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].resume_id.as_deref(), Some("native-1"));
    assert_eq!(lock(&controls).len(), 1);
}

#[test]
fn edit_resends_the_new_text_from_that_point() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("Make it purple");
    h.collect_until(is_status(ChatStatus::Idle));
    let second = user_ids(&h.stored_events())[1].clone();

    let resend = Some(("Make it green".to_string(), Vec::new()));
    rewind_now(&h, &second, RewindScope::Conversation, resend).unwrap();
    h.collect_until(is_status(ChatStatus::Idle));
    let visible = bhippi_protocol::visible_events(h.stored_events());
    assert_eq!(user_texts(&visible), ["Fix the login page", "Make it green"]);
    assert!(lock(&received).last().unwrap().ends_with("Make it green"));
}

#[test]
fn a_rewind_is_refused_while_a_turn_runs() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    h.send("long job");
    holds.wait_held("long job");
    let id = user_ids(&h.stored_events())[0].clone();
    let refused = rewind_now(&h, &id, RewindScope::Both, None);
    assert_eq!(refused, Err("Stop the turn first.".to_string()));
    holds.finish("long job");
    h.collect_until(is_status(ChatStatus::Idle));
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::ConversationRewound { .. })));
}

#[test]
fn stopping_a_turn_records_that_the_user_interrupted_it() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    h.send("long job");
    holds.wait_held("long job");
    h.core.interrupt(&h.target.chat_id);
    h.collect_until(|e| matches!(e, AgentEvent::TurnInterrupted));
    holds.finish("long job");
}

/// A scratch folder removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bhippi-core-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn code_is_checkpointed_before_each_turn_and_restores_without_losing_work() {
    let (root, work) = (TempDir::new("ckpt"), TempDir::new("work"));
    let mut h = harness(ScriptedAdapter::new(Script::Reply));
    h.target.cwd = work.0.clone();
    h.core.set_checkpoints_root(Some(root.0.clone()));
    std::fs::write(work.0.join("app.rs"), "v1\n").unwrap();
    h.send("make it v2");
    h.collect_within(GIT_WAIT, is_status(ChatStatus::Idle));
    // What the agent (and the user) changed during and after the turn.
    std::fs::write(work.0.join("app.rs"), "v2\n").unwrap();
    std::fs::write(work.0.join("notes.txt"), "mine\n").unwrap();
    let id = user_ids(&h.stored_events())[0].clone();

    let checkpoints = h.core.checkpoints().unwrap();
    let preview = checkpoints.preview(&work.0, &h.target.chat_id, &id).unwrap();
    assert_eq!(preview.len(), 2);

    let outcome = rewind_now(&h, &id, RewindScope::Code, None).unwrap();
    assert!(!outcome.conversation);
    let restored = outcome.code.unwrap();
    assert_eq!(std::fs::read_to_string(work.0.join("app.rs")).unwrap(), "v1\n");
    assert!(!work.0.join("notes.txt").exists());
    // The conversation is untouched.
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::ConversationRewound { .. })));

    // Undo brings every later change back.
    checkpoints.undo(&work.0, &h.target.chat_id, &restored.undo_ref).unwrap();
    assert_eq!(std::fs::read_to_string(work.0.join("app.rs")).unwrap(), "v2\n");
    assert_eq!(std::fs::read_to_string(work.0.join("notes.txt")).unwrap(), "mine\n");
}

#[test]
fn a_checkpoint_that_takes_too_long_is_given_up_and_the_chat_says_so() {
    static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    crate::set_log(|line| lock(&LOGGED).push(line.to_string()));
    let (root, work) = (TempDir::new("ckpt-late"), TempDir::new("work-late"));
    let mut h = harness(ScriptedAdapter::new(Script::Reply));
    h.target.cwd = work.0.clone();
    h.core.set_checkpoints_root(Some(root.0.clone()));
    *lock(&h.core.inner.checkpoint_wait) = Duration::ZERO;
    std::fs::write(work.0.join("app.rs"), "v1\n").unwrap();
    for text in ["one", "two"] {
        h.send(text);
        h.collect_within(GIT_WAIT, is_status(ChatStatus::Idle));
    }
    // Both turns ran; the chat was told once why there is no checkpoint.
    let told = h
        .stored_events()
        .iter()
        .filter(|e| {
            matches!(e, AgentEvent::Error { message, fatal: false }
                if message.contains("cannot be restored to here"))
        })
        .count();
    assert_eq!(told, 1);
    assert!(
        lock(&LOGGED).iter().any(|l| l.contains(&h.target.chat_id) && l.contains("checkpoint"))
    );
    // The snapshots given up save nothing, also not once this one, which
    // waits for them to be over, is done.
    let checkpoints = h.core.checkpoints().unwrap();
    checkpoints.snapshot(&work.0, &h.target.chat_id, "later").unwrap();
    for id in user_ids(&h.stored_events()) {
        assert!(checkpoints.preview(&work.0, &h.target.chat_id, &id).is_err());
    }
}

#[test]
fn a_chat_says_it_works_before_its_code_is_saved() {
    let (root, work) = (TempDir::new("ckpt-first"), TempDir::new("work-first"));
    let mut h = harness(ScriptedAdapter::new(Script::Reply));
    h.target.cwd = work.0.clone();
    h.core.set_checkpoints_root(Some(root.0.clone()));
    // The snapshot is given up at once and leaves a line in the chat.
    *lock(&h.core.inner.checkpoint_wait) = Duration::ZERO;
    h.send("one");
    h.collect_within(GIT_WAIT, is_status(ChatStatus::Idle));
    let events = h.stored_events();
    let at = |wanted: fn(&AgentEvent) -> bool| events.iter().position(wanted).unwrap();
    let message = at(|e| matches!(e, AgentEvent::UserMessage { .. }));
    let snapshot = at(|e| matches!(e, AgentEvent::Error { fatal: false, .. }));
    assert!(is_status(ChatStatus::Running)(&events[message + 1]), "{:?}", type_names(&events));
    assert!(message + 1 < snapshot);
}

#[test]
fn restoring_code_without_checkpoints_is_refused() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    let id = user_ids(&h.stored_events())[0].clone();
    assert!(rewind_now(&h, &id, RewindScope::Code, None).is_err());
}

#[test]
fn a_fork_copies_the_turn_and_starts_fresh_for_agents_that_cannot_fork() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("Make it purple");
    h.collect_until(is_status(ChatStatus::Idle));
    let first = user_ids(&h.stored_events())[0].clone();

    let fork = h.core.fork_chat(&h.target.chat_id, &first).unwrap();
    assert_ne!(fork.id, h.target.chat_id);
    assert!(fork.display_name().ends_with("(fork)"));
    let copied = lock(&h.store).list_events(&fork.id).unwrap();
    assert_eq!(user_texts(&copied), ["Fix the login page"]);

    let target = ChatTarget { chat_id: fork.id.clone(), ..h.target.clone() };
    h.core.send_message(target, "Make it green".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while lock(&received).len() < 3 {
        assert!(std::time::Instant::now() < deadline, "the fork's message never arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.contains("Fix the login page") && !last.contains("purple"), "{last}");
}

#[test]
fn a_fork_leaves_a_tools_old_reports_behind() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    h.send("Run the build");
    h.collect_until(is_status(ChatStatus::Idle));
    let first = user_ids(&h.stored_events())[0].clone();
    let reports: Vec<AgentEvent> = (0..50)
        .map(|n| AgentEvent::ToolUpdate { tool_call_id: "t".into(), output: "x".repeat(n) })
        .collect();
    lock(&h.store).append_events(&h.target.chat_id, &reports).unwrap();

    let fork = h.core.hub().fork_chat(&h.target.chat_id, &first).unwrap();
    let copied = lock(&h.store).list_events(&fork.id).unwrap();
    let kept: Vec<_> =
        copied.iter().filter(|e| matches!(e, AgentEvent::ToolUpdate { .. })).collect();
    // The newest report, which is what the chat shows, is always there.
    assert_eq!(kept.last().copied(), reports.last());
    assert!(kept.len() < 10, "{} old reports were copied", kept.len());
}

#[test]
fn a_native_fork_copies_the_session_and_rewinds_the_copy() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.native = true;
    let (received, controls) = (adapter.received.clone(), adapter.controls.clone());
    let h = harness(adapter);
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("two");
    h.collect_until(is_status(ChatStatus::Idle));
    let ids = user_ids(&h.stored_events());

    let fork = h.core.fork_chat(&h.target.chat_id, &ids[0]).unwrap();
    let target = ChatTarget { chat_id: fork.id.clone(), ..h.target.clone() };
    h.core.send_message(target, "three".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while lock(&received).len() < 3 {
        assert!(std::time::Instant::now() < deadline, "the fork's message never arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    let starts = lock(&h.starts);
    let last = starts.last().unwrap();
    assert_eq!(last.fork_from.as_deref(), Some("native-1"));
    assert_eq!(last.resume_id, None);
    // The copy is taken back to the fork point, and the message goes as is.
    assert!(
        lock(&controls)
            .contains(&SessionCommand::RewindConversation { message_id: ids[1].clone() })
    );
    assert_eq!(lock(&received).last().map(String::as_str), Some("three"));
}

// ----- Slash commands: /clear, /compact, /add-dir -----

fn is_cleared(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::ConversationCleared { .. })
}

#[test]
fn clear_starts_a_fresh_session_that_hears_nothing_of_before() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::Clear);
    h.collect_until(is_cleared);
    assert_eq!(lock(&h.store).native_session_id(&h.target.chat_id).unwrap(), None);

    h.send("A new topic");
    h.collect_until(is_status(ChatStatus::Idle));
    let starts = lock(&h.starts);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].resume_id, None);
    // No summary of the cleared conversation: the message as it is.
    assert_eq!(lock(&received).last().map(String::as_str), Some("A new topic"));
    // The transcript keeps everything.
    let stored = h.stored_events();
    assert!(stored.iter().any(
        |e| matches!(e, AgentEvent::MessageDone { text, .. } if text == "Hello, Fix the login page")
    ));
    assert!(stored.iter().any(is_cleared));
}

#[test]
fn the_users_own_clear_leaves_nothing_to_read() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    let dir = std::env::temp_dir().join(format!("bhippi-erase-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (pasted, theirs) = (dir.join("pasted.png"), dir.with_extension("txt"));
    std::fs::write(&pasted, "picture").unwrap();
    std::fs::write(&theirs, "the user's own file").unwrap();
    let at = dir.clone();
    h.core.set_file_places(Box::new(move || crate::delete_chat::ChatFilePlaces {
        pasted: Some(at.clone()),
        ..Default::default()
    }));
    lock(&h.store)
        .append_event(
            &h.target.chat_id,
            &AgentEvent::UserMessage {
                message_id: "with-files".into(),
                text: "the secret word".into(),
                files: vec![pasted.display().to_string(), theirs.display().to_string()],
            },
        )
        .unwrap();
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::Erase);
    h.collect_until(|e| matches!(e, AgentEvent::ConversationCleared { erased: true }));
    h.send("A new topic");
    h.collect_until(is_status(ChatStatus::Idle));
    // No word of before: not for the agent, not in the store.
    assert_eq!(lock(&received).last().map(String::as_str), Some("A new topic"));
    let stored = serde_json::to_string(&h.stored_events()).unwrap();
    assert!(!stored.contains("secret") && !stored.contains("login"), "{stored}");
    assert!(stored.contains("A new topic"));
    let start = lock(&h.store).conversation_start(&h.target.chat_id).unwrap();
    assert_eq!(lock(&h.store).earlier_start(&h.target.chat_id, start, 9).unwrap(), None);
    // The pasted copy went too, the user's own file did not.
    assert!(!pasted.exists() && theirs.exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&theirs);
}

#[test]
fn a_message_written_after_the_users_clear_stays() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let (holds, received) = (adapter.holds.clone(), adapter.received.clone());
    let h = harness(adapter);
    let dir = std::env::temp_dir().join(format!("bhippi-erase-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let pasted = dir.join("new.png");
    std::fs::write(&pasted, "picture").unwrap();
    let at = dir.clone();
    h.core.set_file_places(Box::new(move || crate::delete_chat::ChatFilePlaces {
        pasted: Some(at.clone()),
        ..Default::default()
    }));
    h.send("the secret word");
    holds.wait_held("the secret word");
    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::Erase);
    h.core.send_message_with_files(h.target.clone(), "A new topic".into(), vec![pasted.clone()]);
    std::thread::sleep(Duration::from_millis(50));
    holds.finish("the secret word");
    h.collect_until(|e| matches!(e, AgentEvent::ConversationCleared { erased: true }));
    holds.wait_held("A new topic");
    holds.finish("A new topic");
    h.collect_until(is_status(ChatStatus::Idle));
    assert!(lock(&received).last().is_some_and(|m| m.ends_with("A new topic")));
    let stored = serde_json::to_string(&h.stored_events()).unwrap();
    assert!(!stored.contains("secret") && stored.contains("A new topic"), "{stored}");
    assert!(pasted.exists(), "the new message's picture stays");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clear_sent_mid_turn_waits_for_the_turn_to_end() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    h.send("work");
    holds.wait_held("work");
    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::Clear);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!h.stored_events().iter().any(is_cleared), "cleared while the turn ran");
    holds.finish("work");
    let seen = h.collect_until(is_cleared);
    let idle = seen.iter().position(is_status(ChatStatus::Idle)).expect("the turn ended");
    assert!(idle < seen.len() - 1, "{seen:?}");
}

#[test]
fn compact_without_an_agent_command_hands_over_a_summary() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));

    let compact = bhippi_protocol::ChatAction::Compact { instructions: None };
    h.core.chat_action(h.target.clone(), compact);
    let seen = h.collect_until(|e| matches!(e, AgentEvent::Compacted { .. }));
    assert!(
        matches!(seen.last(), Some(AgentEvent::Compacted { trigger: Some(t) }) if t == "summary")
    );
    h.send("Go on");
    h.collect_until(is_status(ChatStatus::Idle));
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.starts_with("[Continuing an earlier conversation]"), "{last}");
    assert!(last.ends_with("Go on"), "{last}");
}

#[test]
fn a_turn_past_the_limit_compacts_the_chat_once() {
    let h = harness(ScriptedAdapter::new(Script::Reply));
    let compacted = |h: &Harness| {
        h.stored_events().iter().filter(|e| matches!(e, AgentEvent::Compacted { .. })).count()
    };
    // The scripted agent reports a window of 1,000,000 tokens.
    let limit = bhippi_protocol::compact_at("scripted", None, Some(1_000_000));
    h.send(&format!("fill {}", limit - 1));
    h.collect_until(is_status(ChatStatus::Idle));
    h.send(&format!("fill {limit}"));
    let seen = h.collect_until(|e| matches!(e, AgentEvent::Compacted { .. }));
    assert!(seen.iter().any(is_status(ChatStatus::Idle)), "compacted mid-turn: {seen:?}");
    // Still over: not again, until it was below in between.
    h.send(&format!("fill {}", limit + 100_000));
    h.collect_until(is_status(ChatStatus::Idle));
    h.send("fill 1000");
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(compacted(&h), 1);
    h.send(&format!("fill {}", limit + 50_000));
    h.collect_until(|e| matches!(e, AgentEvent::Compacted { .. }));
    assert_eq!(compacted(&h), 2);
}

#[test]
fn an_agent_that_compacts_itself_gets_no_compact_of_ours() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.id = "claude";
    let received = adapter.received.clone();
    let mut h = harness(adapter);
    h.target.agent_id = "claude".into();
    for text in ["fill 900000", "fill 1000", "fill 900000"] {
        h.send(text);
        h.collect_until(is_status(ChatStatus::Idle));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(lock(&received).len(), 3);
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::Compacted { .. })));
}

/// Found with local models: an agent takes `/compact` only when nothing
/// stands before it, and its model may be too weak to write the summary.
#[test]
fn compact_goes_alone_and_a_failed_one_hands_over_a_summary() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    let commands = vec![bhippi_protocol::AgentCommand::new("compact", "Compact the session")];
    h.core.inner.keep_commands(&h.target.chat_id, "scripted", commands);
    let action = |action| h.core.chat_action(h.target.clone(), action);
    let compact = |more: &str| bhippi_protocol::ChatAction::Compact {
        instructions: Some(more.to_string()).filter(|m| !m.is_empty()),
    };
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    // The agent has not heard of this folder yet: a note for its next message.
    let dir = std::env::temp_dir().to_string_lossy().into_owned();
    action(bhippi_protocol::ChatAction::AddDir { path: dir });
    action(compact(""));
    h.collect_until(is_status(ChatStatus::Idle));
    assert_eq!(lock(&received).last().map(String::as_str), Some("/compact"));
    h.send("Go on");
    h.collect_until(is_status(ChatStatus::Idle));
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.len() > "Go on".len() && last.contains("Go on"), "the note comes now: {last}");
    assert!(!last.contains("[Continuing an earlier conversation]"), "{last}");

    action(compact("badly"));
    let seen = h.collect_until(|e| matches!(e, AgentEvent::Compacted { .. }));
    assert!(seen.iter().any(is_status(ChatStatus::Idle)), "after the turn: {seen:?}");
    h.send("And now");
    h.collect_until(is_status(ChatStatus::Idle));
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.contains("[Continuing an earlier conversation]"), "{last}");
    assert!(last.contains("Fix the login page"), "{last}");
}

#[test]
fn a_compact_during_a_turn_says_that_it_waits_and_comes_once() {
    let adapter = ScriptedAdapter::new(Script::Hold);
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    h.send("work");
    holds.wait_held("work");
    let compact = bhippi_protocol::ChatAction::Compact { instructions: None };
    h.core.chat_action(h.target.clone(), compact.clone());
    h.core.chat_action(h.target.clone(), compact);
    let waits = |e: &AgentEvent| {
        let state = bhippi_protocol::CompactState::Waits;
        *e == AgentEvent::Harness { notice: bhippi_protocol::HarnessNotice::Compact { state } }
    };
    h.collect_until(waits);
    h.collect_until(waits);
    holds.finish("work");
    h.collect_until(|e| matches!(e, AgentEvent::Compacted { .. }));
    std::thread::sleep(Duration::from_millis(50));
    let compacted = |e: &&AgentEvent| matches!(e, AgentEvent::Compacted { .. });
    assert_eq!(h.stored_events().iter().filter(compacted).count(), 1);
}

#[test]
fn compact_goes_to_an_agent_that_compacts_itself() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    let commands = vec![bhippi_protocol::AgentCommand::new("compact", "Free up context")];
    h.core.inner.keep_commands(&h.target.chat_id, "scripted", commands.clone());
    // The UI hears of the list; the chat's log does not keep it.
    h.collect_until(|e| matches!(e, AgentEvent::CommandsAvailable { .. }));
    assert_eq!(h.core.agent_commands("scripted"), commands);

    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    let instructions = Some("keep the test plan".to_string());
    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::Compact { instructions });
    h.collect_until(
        |e| matches!(e, AgentEvent::MessageDone { text, .. } if text.contains("/compact")),
    );
    assert_eq!(lock(&received).last().map(String::as_str), Some("/compact keep the test plan"));
    assert!(!h.stored_events().iter().any(|e| matches!(e, AgentEvent::CommandsAvailable { .. })));
    // Before any session reported a list, Claude Code's known commands.
    assert!(h.core.agent_commands("claude").iter().any(|c| c.name == "compact"));
    assert!(h.core.agent_commands("nobody").is_empty());
}

#[test]
fn an_added_folder_reaches_the_agent_and_the_next_message_names_it() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("one");
    h.collect_until(is_status(ChatStatus::Idle));
    let dir = std::env::temp_dir();
    let path = dir.to_string_lossy().into_owned();
    h.core.chat_action(h.target.clone(), bhippi_protocol::ChatAction::AddDir { path });
    h.send("two");
    h.collect_until(|e| matches!(e, AgentEvent::MessageDone { text, .. } if text.contains("two")));
    let starts = lock(&h.starts);
    // The session restarted (resuming) to take the folder.
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].add_dirs, vec![dir.clone()]);
    assert!(starts[1].resume_id.is_some());
    let last = lock(&received).last().cloned().unwrap();
    assert!(last.starts_with("[Bhippi] The user added these folders"), "{last}");
    assert!(last.ends_with("two"), "{last}");
    assert_eq!(h.core.chat_dirs(&h.target.chat_id), vec![dir]);
}

/// Plan U12.5: with awareness on, a project chat's message ends with the
/// standing line (who it is, which chats are open), sent again only when it
/// changed, never on a slash command; a new chat shows at once.
#[test]
fn project_chats_hear_what_is_open_when_it_changes() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.core.set_chat_awareness(true);
    let me = lock(&h.store).chat(&h.target.chat_id).unwrap().unwrap();
    let reply = |text: &str| {
        let text = text.to_string();
        move |e: &AgentEvent| matches!(e, AgentEvent::MessageDone { text: t, .. } if t.starts_with(&format!("Hello, {text}")))
    };

    h.send("one");
    h.collect_until(reply("one"));
    let first = lock(&received)[0].clone();
    assert!(first.starts_with("one\n\n[Bhippi, live: you are "), "{first}");
    assert!(
        first.contains(&format!("This project has 1 chat: {} (you).", me.planet_name)),
        "{first}"
    );
    assert!(!first.contains("chat_list"), "no tools without Bhippi's MCP server: {first}");

    // Nothing changed: the line is not sent again.
    h.send("two");
    h.collect_until(reply("two"));
    assert_eq!(lock(&received)[1], "two");

    // A chat opened a moment ago is in the next message.
    let other = lock(&h.store).create_chat(&me.project_id, "scripted").unwrap();
    h.send("three");
    h.collect_until(reply("three"));
    let third = lock(&received)[2].clone();
    assert!(third.contains("This project has 2 chats: "), "{third}");
    assert!(third.contains(&format!("{} (idle)", other.planet_name)), "{third}");

    // Slash commands go as typed.
    h.send("/frobnicate now");
    h.collect_until(reply("/frobnicate"));
    assert_eq!(lock(&received)[3], "/frobnicate now");
}

#[test]
fn without_awareness_messages_go_as_typed() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    h.send("hi");
    h.collect_until(|e| matches!(e, AgentEvent::MessageDone { .. }));
    assert_eq!(lock(&received)[0], "hi");
}

/// Plan U12.8: after a switch of provider the new agent's session gets
/// Bhippi's MCP server and the PEERS guidance (with the awareness rule),
/// and its first message carries the standing line again.
#[test]
fn a_provider_switch_keeps_the_chat_tools_and_the_standing_line() {
    let (mut h, other) = two_agents();
    h.core.set_chat_awareness(true);
    h.core.set_mcp_provider(Some(Arc::new(|chat_id: &str| {
        vec![bhippi_protocol::McpServerRef {
            name: "bhippi".into(),
            url: format!("http://127.0.0.1:9/mcp/{chat_id}"),
            headers: Vec::new(),
            stdio: None,
        }]
    })));
    h.send("Fix the login page");
    h.collect_until(is_status(ChatStatus::Idle));
    let first = lock(&h.starts)[0].clone();
    assert_eq!(first.mcp_servers.len(), 1);
    assert!(first.instructions.as_deref().unwrap_or_default().contains("chat_list"));

    h.target.agent_id = "other".into();
    h.core.retarget(h.target.clone());
    wait_until("the new agent to start", || lock(&other.starts).len() == 1);
    let switched = lock(&other.starts)[0].clone();
    assert_eq!(switched.mcp_servers.len(), 1, "the new provider has the tools too");
    let rules = switched.instructions.unwrap_or_default();
    assert!(rules.contains("never say a chat does not exist"), "{rules}");

    h.send("Now add tests");
    h.collect_until(is_status(ChatStatus::Idle));
    let message = lock(&other.received)[0].clone();
    assert!(message.contains("[Bhippi, live: you are "), "{message}");
    assert!(message.contains("call chat_list or app_state first"), "{message}");
}

#[test]
fn changed_cli_login_stops_a_pinned_message_before_start() {
    let h = acc_harness(1);
    let a = h.add_profile("A");
    lock(&h.logins).insert(profile_dir("A"), identity("before@example.test"));
    h.core.check_account(&a.id).recv_blocking().unwrap().unwrap();
    h.core.set_chat_account(&h.chats[0].chat_id, Some(&a.id)).unwrap();
    lock(&h.logins).insert(profile_dir("A"), identity("after@example.test"));
    assert!(
        h.core.terminal_account(&h.chats[0].chat_id, "claude").recv_blocking().unwrap().is_err()
    );
    h.send(0, "do not deliver");
    h.wait_status(0, ChatStatus::Error);
    assert!(lock(&h.starts).is_empty());
    assert!(lock(&h.received).is_empty());
}

/// The owner's case of 2026-12-29: the first sign-in had ended, two others
/// worked, and the chat failed instead of going on with the next.
#[test]
fn a_known_sign_in_that_ended_hands_the_message_to_the_next_account() {
    let h = acc_harness(1);
    let (a, b) = (h.add_profile("A"), h.add_profile("B"));
    for (account, label) in [(&a, "A"), (&b, "B")] {
        let who = identity(&format!("{label}@example.test"));
        lock(&h.logins).insert(profile_dir(label), who);
        h.core.check_account(&account.id).recv_blocking().unwrap().unwrap();
    }
    h.core.set_account_enabled(&h.account(DEFAULT_ACCOUNT_LABEL).id, false).unwrap();
    lock(&h.logins).remove(&profile_dir("A"));
    h.send(0, "hi");
    h.wait_status(0, ChatStatus::Idle);
    assert_eq!(lock(&h.received).len(), 1, "delivered once");
    assert_eq!(h.start_env(0), profile_env("B"));
    assert!(h.account("A").needs_login, "and the account says that it needs a sign-in");
    assert_eq!(switched(&h.events(0)).len(), 1);
}

#[test]
fn mid_turn_pick_changes_terminal_and_next_turn_but_not_the_running_account() {
    let mut adapter = ScriptedAdapter::new(Script::Hold);
    adapter.id = "claude";
    let holds = adapter.holds.clone();
    let h = harness(adapter);
    let id = &h.target.chat_id;
    let add = |label: &str| {
        lock(&h.store)
            .add_account(
                NewAccount {
                    id: None,
                    agent_id: "claude".into(),
                    label: label.into(),
                    kind: AccountKind::Profile,
                    profile_dir: Some(PathBuf::from(profile_dir(label))),
                    needs_login: false,
                },
                DEFAULT_ACCOUNT_LABEL,
            )
            .unwrap()
    };
    let (a, b) = (add("A"), add("B"));
    h.core.set_chat_account(id, Some(&a.id)).unwrap();
    h.send("work");
    holds.wait_held("work");
    h.core.set_chat_account(id, Some(&b.id)).unwrap();
    assert_eq!(h.core.running_account(id).unwrap().id, a.id);
    assert_eq!(h.core.next_account(id, "claude").unwrap().id, b.id);
    let terminal = h.core.terminal_account(id, "claude").recv_blocking().unwrap().unwrap().unwrap();
    assert_eq!(account_env(&terminal).unwrap(), profile_env("B"));
    holds.finish("work");
    h.collect_until(is_status(ChatStatus::Idle));
    assert!(h.core.running_account(id).is_none());
    assert_eq!(lock(&h.starts)[0].env, profile_env("A"));
}

/// Harness H3.2: a sub-chat whose report is half there is asked once for
/// the rest; its result reaches the parent after the answer, with a note on
/// what is still missing.
#[test]
fn a_half_report_is_asked_for_once_before_the_parent_gets_it() {
    let adapter = ScriptedAdapter::new(Script::Reply);
    let received = adapter.received.clone();
    let h = harness(adapter);
    let hub = h.core.hub();
    let parent = h.target.chat_id.clone();
    let child = hub
        .spawn_subchat(subchat(&parent, "Do it.\n**Built**: the parser\n**Tests**: none run", true))
        .unwrap();
    wait_stored(&h.store, &parent, |events| results_sent(events) == 1 && replied(events));
    let asks = lock(&received).iter().filter(|t| t.starts_with(report::ASK_TAG)).count();
    assert_eq!(asks, 1, "asked once");
    let child_events = lock(&h.store).list_events(&child.id).unwrap();
    let cards = lock(&h.store)
        .list_events(&parent)
        .unwrap()
        .iter()
        .filter(|e| matches!(e, AgentEvent::SubChatReport { .. }))
        .count();
    assert_eq!(cards, 1, "one card, after the answer: {child_events:#?}");
    let events = lock(&h.store).list_events(&parent).unwrap();
    let delivered = events
        .iter()
        .find_map(|e| match e {
            AgentEvent::UserMessage { text, .. } if text.starts_with("[Bhippi]") => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(delivered.contains("Hello, [Result check]"), "{delivered}");
    assert!(delivered.contains("Result check: report lacks"), "{delivered}");
}
