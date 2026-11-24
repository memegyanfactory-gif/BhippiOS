use std::time::Duration;

use async_trait::async_trait;
use bhippi_protocol::{AdapterError, Capabilities, Install, ToolKind};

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
}

struct ScriptedAdapter {
    script: Script,
    fail_start: bool,
    starts: Arc<Mutex<Vec<StartOptions>>>,
}

impl ScriptedAdapter {
    fn new(script: Script) -> Self {
        Self { script, fail_start: false, starts: Arc::default() }
    }
}

#[async_trait]
impl AgentAdapter for ScriptedAdapter {
    fn id(&self) -> &str {
        "scripted"
    }
    fn display_name(&self) -> &str {
        "Scripted"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn detect(&self) -> Option<Install> {
        None
    }

    async fn start(&self, opts: StartOptions) -> Result<SessionHandle, AdapterError> {
        if self.fail_start {
            return Err(AdapterError::NotInstalled("scripted".into()));
        }
        let session_number = {
            let mut starts = lock(&self.starts);
            starts.push(opts);
            starts.len()
        };
        let (commands_tx, commands) = async_channel::unbounded::<SessionCommand>();
        let (events, events_rx) = async_channel::unbounded();
        let script = self.script;

        tokio::spawn(async move {
            let status = |status| AgentEvent::Status { status };
            let _ = events
                .send(AgentEvent::SessionReady {
                    native_session_id: Some(format!("native-{session_number}")),
                })
                .await;

            while let Ok(command) = commands.recv().await {
                let SessionCommand::Send(input) = command else { continue };
                let _ = events.send(status(ChatStatus::Running)).await;
                match script {
                    Script::DieMidTurn => return,
                    Script::AskFirst => {
                        let _ = events
                            .send(AgentEvent::ApprovalRequest {
                                approval_id: "ap-1".into(),
                                tool_call_id: None,
                                kind: ToolKind::Bash,
                                title: "run tests".into(),
                                detail: None,
                            })
                            .await;
                        let _ = events.send(status(ChatStatus::Waiting)).await;
                        let Ok(SessionCommand::Approve { approval_id, decision }) =
                            commands.recv().await
                        else {
                            return;
                        };
                        let _ = events.send(status(ChatStatus::Running)).await;
                        let text = format!("{approval_id}: {decision:?}");
                        let _ = events
                            .send(AgentEvent::MessageDone { message_id: "m".into(), text })
                            .await;
                    }
                    Script::Reply | Script::ReplyThenExit => {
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
                let _ = events.send(status(ChatStatus::Idle)).await;
                if script == Script::ReplyThenExit {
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
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(r"D:\Projects\demo-app").unwrap();
    let chat = store.create_chat(&project.id, "scripted").unwrap();
    let store: SharedStore = Arc::new(Mutex::new(store));
    let starts = adapter.starts.clone();
    let (core, updates) = Core::new(store.clone(), vec![Arc::new(adapter)]).unwrap();
    let target =
        ChatTarget { chat_id: chat.id, agent_id: "scripted".into(), cwd: project.path.into() };
    Harness { core, updates, store, target, starts }
}

impl Harness {
    fn send(&self, text: &str) {
        self.core.send_message(self.target.clone(), text.into());
    }

    /// Collects updates until `done` matches one; panics if that takes too long.
    fn collect_until(&self, done: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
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
fn a_failed_start_is_shown_as_an_error_and_the_message_is_kept() {
    let mut adapter = ScriptedAdapter::new(Script::Reply);
    adapter.fail_start = true;
    let h = harness(adapter);
    h.send("hi");
    let seen = h.collect_until(is_status(ChatStatus::Error));

    assert_eq!(type_names(&seen), ["user-message", "status", "error", "status"]);
    assert!(
        matches!(&seen[2], AgentEvent::Error { message, fatal: true } if message.contains("not installed"))
    );
    assert_eq!(h.stored_status(), ChatStatus::Error);
    assert_eq!(h.stored_events().len(), 4);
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
