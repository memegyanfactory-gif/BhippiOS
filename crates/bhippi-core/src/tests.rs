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

struct ScriptedAdapter {
    script: Script,
    fail_start: bool,
    starts: Arc<Mutex<Vec<StartOptions>>>,
    holds: Arc<Holds>,
    /// Every message text the agent received, in order.
    received: Arc<Mutex<Vec<String>>>,
    /// Every other command the sessions received, in order.
    controls: Arc<Mutex<Vec<SessionCommand>>>,
}

impl ScriptedAdapter {
    fn new(script: Script) -> Self {
        Self {
            script,
            fail_start: false,
            starts: Arc::default(),
            holds: Arc::default(),
            received: Arc::default(),
            controls: Arc::default(),
        }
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
        let holds = self.holds.clone();
        let received = self.received.clone();
        let controls = self.controls.clone();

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
                    other => {
                        lock(&controls).push(other);
                        continue;
                    }
                };
                lock(&received).push(input.text.clone());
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
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: "scripted".into(),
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
