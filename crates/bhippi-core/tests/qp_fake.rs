//! Quality passes end to end (docs/qp-plan.md): the core and the real
//! adapters, with `bhippi-fake-agent` as the agent. How it answers passes and
//! fresh reviews, and the words that change it, are in its `quality.rs`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::{AcpAdapter, AcpAgentConfig, ClaudeAdapter, CodexAdapter};
use bhippi_core::qp::{AUTO_KEY, PASSES_KEY, REVIEWER_TITLE, Timing};
use bhippi_core::subchats::SubChatWorkspace;
use bhippi_core::{ChatHub, Core, CoreUpdate, HubNotice, SubChatRequest, is_settled};
use bhippi_protocol::qp::{QpEnd, QpPause, QpState, QpView, REVIEW_TAG, parse};
use bhippi_protocol::{AgentAdapter, AgentEvent, Chat, HarnessNotice, PermissionMode};
use bhippi_store::Store;

const TIMEOUT: Duration = Duration::from_secs(60);
/// The waits of the engine in these tests.
const TIMING: Timing = Timing {
    grace: Duration::from_millis(60),
    review_limit: Duration::from_secs(30),
    big_turn: Duration::from_secs(120),
};
/// Long enough for a pass that must not come.
const QUIET: Duration = Duration::from_millis(700);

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

/// Claude Code, Codex and an ACP agent, all played by the demo agent.
fn agents() -> Vec<Arc<dyn AgentAdapter>> {
    let program = fake_agent().to_string_lossy();
    vec![
        Arc::new(ClaudeAdapter::with_command(program.clone(), ["claude-stream"])),
        Arc::new(CodexAdapter::with_command(program.clone(), ["codex-app-server"])),
        Arc::new(AcpAdapter::new(AcpAgentConfig::new(
            "opencode",
            "OpenCode",
            program,
            [] as [&str; 0],
        ))),
    ]
}

struct Harness {
    core: Option<Core>,
    hub: ChatHub,
    updates: Receiver<CoreUpdate>,
    notices: Receiver<HubNotice>,
    chat: String,
    store: Arc<Mutex<Store>>,
    root: PathBuf,
}

impl Harness {
    fn new(name: &str) -> Self {
        Self::with_agent(name, "claude")
    }

    fn with_agent(name: &str, agent: &str) -> Self {
        Self::make(name, agent, None)
    }

    /// With the store in a file, as the app has it.
    fn on_disk(name: &str) -> Self {
        Self::make(name, "claude", Some("bhippi.db"))
    }

    fn make(name: &str, agent: &str, file: Option<&str>) -> Self {
        let root =
            std::env::temp_dir().join(format!("bhippi-qp-fake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("README.md"), "# Readme\nhello\n").unwrap();
        let mut store = match file {
            Some(file) => Store::open(&root.join(file)).unwrap(),
            None => Store::open_in_memory().unwrap(),
        };
        let project = store.add_project(&work.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, agent).unwrap().id;
        let store = Arc::new(Mutex::new(store));
        let (core, updates) = Self::open(&store);
        let (hub, notices) = (core.hub(), core.notices());
        Self { core: Some(core), hub, updates, notices, chat, store, root }
    }

    fn open(store: &Arc<Mutex<Store>>) -> (Core, Receiver<CoreUpdate>) {
        let (core, updates) = Core::new(store.clone(), agents()).unwrap();
        core.set_qp_timing(TIMING);
        (core, updates)
    }

    /// Closes the core and opens it again on the same store.
    fn restart(&mut self) {
        drop(self.core.take());
        let (core, updates) = Self::open(&self.store);
        (self.hub, self.notices, self.updates) = (core.hub(), core.notices(), updates);
        self.core = Some(core);
    }

    fn timing(&self, timing: Timing) {
        self.core.as_ref().unwrap().set_qp_timing(timing);
    }

    fn set(&self, key: &str, value: &str) {
        self.store.lock().unwrap().set_setting(key, value).unwrap();
    }

    fn send(&self, text: &str) {
        self.hub.send(&self.chat, text).unwrap();
    }

    fn qp(&self, passes: u32) {
        self.hub.set_qp(&self.chat, Some(passes));
    }

    fn view(&self) -> QpView {
        self.hub.qp(&self.chat)
    }

    fn state(&self) -> QpState {
        self.view().state
    }

    fn settled(&self) -> bool {
        is_settled(self.hub.status(&self.chat).unwrap())
    }

    fn events(&self, chat_id: &str) -> Vec<AgentEvent> {
        self.store.lock().unwrap().list_events(chat_id).unwrap()
    }

    /// Every message sent into the chat, by anyone.
    fn messages(&self) -> Vec<String> {
        self.events(&self.chat)
            .into_iter()
            .filter_map(|e| match e {
                AgentEvent::UserMessage { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    /// The passes sent so far, by number.
    fn passes(&self) -> Vec<u32> {
        self.messages().iter().filter_map(|m| parse(m)).map(|p| p.pass).collect()
    }

    /// The message of pass `pass` as sent last.
    fn pass(&self, pass: u32) -> String {
        let of = |m: &String| parse(m).is_some_and(|p| p.pass == pass);
        self.messages().into_iter().rfind(of).unwrap_or_else(|| panic!("no pass {pass}"))
    }

    fn reviewers(&self) -> Vec<Chat> {
        let store = self.store.lock().unwrap();
        let links = store.chat_links().unwrap();
        links
            .iter()
            .filter(|l| l.parent_chat_id.as_deref() == Some(self.chat.as_str()))
            .filter_map(|l| store.chat(&l.id).unwrap())
            .filter(|c| c.title.as_deref() == Some(REVIEWER_TITLE))
            .collect()
    }

    /// The lines about the passes' ends in the chat.
    fn ends(&self) -> Vec<QpEnd> {
        self.events(&self.chat)
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Harness { notice: HarnessNotice::QualityPass { end, .. } } => {
                    Some(*end)
                }
                _ => None,
            })
            .collect()
    }

    fn wait(&self, what: &str, until: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !until(self) {
            while self.updates.try_recv().is_ok() {}
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {:?}, chat {:?}\n{:#?}",
                self.view(),
                self.hub.status(&self.chat),
                self.messages()
                    .iter()
                    .map(|m| m.lines().next().unwrap_or_default().to_string())
                    .collect::<Vec<_>>(),
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Asks for something and waits for the answer.
    fn ask(&self, text: &str) {
        let before = self.messages().len();
        self.send(text);
        self.wait("the answer", |h| h.messages().len() > before && h.settled());
    }

    fn wait_done(&self) {
        self.wait("the last pass", |h| matches!(h.state(), QpState::Done { .. }));
    }

    fn wait_for_pass(&self, pass: u32) {
        self.wait("a running pass", |h| {
            h.passes().last() == Some(&pass)
                && h.hub.status(&h.chat).unwrap() == bhippi_protocol::ChatStatus::Running
        });
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        drop(self.core.take());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_click_after_a_finished_turn_runs_three_passes() {
    let h = Harness::new("three");
    h.ask("build a small page");
    assert_eq!(h.state(), QpState::Off);
    h.qp(3);
    assert!(h.view().is_on(), "it is on at once");
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
    assert!(h.pass(1).contains("\"build a small page\""), "{}", h.pass(1));
    // The demo agent called it a page: the later passes work on its stages.
    assert!(h.pass(2).starts_with("[Quality pass 2 of 3 · "), "{}", h.pass(2));
    assert!(h.pass(2).contains("Still open:\n- Holds up close\n"), "{}", h.pass(2));
    let view = h.view();
    assert_eq!((view.state, view.met, view.checks), (QpState::Done { early: false }, 5, 5));
    assert_eq!(h.ends(), [QpEnd::Finished]);
    assert!(h.settled());
    assert!(h.reviewers().is_empty(), "three passes do without a reviewer");
    let mut changes = 0;
    while let Ok(notice) = h.notices.try_recv() {
        changes += usize::from(notice == HubNotice::QpChanged(h.chat.clone()));
    }
    assert!(changes >= 5, "the button heard of every step: {changes}");
    // The next request puts the light out; a click starts over with it.
    h.ask("and a second page");
    assert_eq!(h.state(), QpState::Off);
    h.qp(3);
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3, 1, 2, 3]);
    assert!(h.pass(1).contains("and a second page"));
}

/// A press comes from the window's own thread. While something else has the
/// store, the button must not wait for it.
#[test]
fn a_press_never_waits_for_the_store() {
    let h = Harness::new("instant");
    h.ask("build a small page");
    let (store, (held, is_held)) = (h.store.clone(), std::sync::mpsc::channel());
    let other = std::thread::spawn(move || {
        let store = store.lock().unwrap();
        held.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        drop(store);
    });
    is_held.recv().unwrap();
    let began = Instant::now();
    let mut seen = Vec::new();
    for passes in [Some(6), None, Some(12), Some(3)] {
        h.hub.set_qp(&h.chat, passes);
        seen.push(h.view().count());
    }
    let took = began.elapsed();
    println!("four presses with the store in use: {took:?}");
    other.join().unwrap();
    assert!(took < Duration::from_millis(100), "{took:?}");
    assert_eq!(seen, [Some("6x".into()), None, Some("12x".into()), Some("3x".into())]);
    // All of it counts, and the last press wins.
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
}

/// A press in a chat with a long past reads that past, and so does the end of
/// every turn. The window needs the store all the time meanwhile.
#[test]
fn a_long_chat_keeps_nobody_waiting() {
    let h = Harness::on_disk("long");
    h.ask("build a small page");
    let words = "word ".repeat(400);
    let past: Vec<AgentEvent> = (0..12_000)
        .map(|n| AgentEvent::MessageDone {
            message_id: format!("old-{n}"),
            text: format!("{n} {words}"),
        })
        .collect();
    h.store.lock().unwrap().append_events(&h.chat, &past).unwrap();
    let began = Instant::now();
    let reader = Store::open_to_read(&h.root.join("bhippi.db")).unwrap();
    assert!(reader.conversation_events(&h.chat).unwrap().len() > 12_000);
    let reading = began.elapsed();

    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let window = std::thread::spawn({
        let (store, done) = (h.store.clone(), done.clone());
        move || {
            let mut longest = Duration::ZERO;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let began = Instant::now();
                drop(store.lock().unwrap());
                longest = longest.max(began.elapsed());
                std::thread::sleep(Duration::from_millis(2));
            }
            longest
        }
    });
    let began = Instant::now();
    h.qp(3);
    let press = began.elapsed();
    while !matches!(h.state(), QpState::Done { .. }) {
        assert!(began.elapsed() < TIMEOUT, "{:?}", h.view());
        std::thread::sleep(Duration::from_millis(5));
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let longest = window.join().unwrap();
    println!("one read {reading:?}, the press {press:?}, the longest wait {longest:?}");
    assert!(longest * 4 < reading, "waited {longest:?}, one read takes {reading:?}");
}

#[test]
fn every_provider_gets_its_passes() {
    for agent in ["codex", "opencode"] {
        let h = Harness::with_agent(&format!("provider-{agent}"), agent);
        h.ask("build a small page");
        h.qp(6);
        h.wait_done();
        assert_eq!(h.passes(), [1, 2, 3, 4, 5, 6], "{agent}");
        assert_eq!(h.reviewers().len(), 1, "{agent}");
        assert!(h.pass(4).contains("A fresh reviewer"), "{agent}: {}", h.pass(4));
    }
}

#[test]
fn on_in_an_empty_chat_it_waits_for_something_to_improve() {
    let h = Harness::new("empty");
    h.qp(3);
    assert_eq!((h.state(), h.view().count()), (QpState::Waiting, Some("3x".into())));
    // Nobody types faster than this.
    std::thread::sleep(Duration::from_millis(300));
    // Small talk is nothing to improve.
    h.ask("hi");
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes()), (QpState::Waiting, vec![]));
    // This turn runs a command.
    h.send("use a tool");
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
    assert!(h.pass(1).contains("\"hi → then: use a tool\""), "{}", h.pass(1));
}

#[test]
fn on_while_the_agent_works_six_passes_follow_with_one_fresh_review() {
    let h = Harness::new("six");
    h.send("slow work");
    h.wait("the turn", |h| !h.settled());
    h.qp(6);
    assert_eq!((h.state(), h.view().count()), (QpState::Waiting, Some("6x".into())));
    assert!(h.hub.qp_goes_on(&h.chat), "the turn's end is no news");
    h.wait("the reviewer", |h| h.state() == QpState::Reviewing && h.view().reviewer.is_some());
    assert_eq!(h.passes(), [1, 2, 3], "it looks before the fourth pass");
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3, 4, 5, 6]);
    let reviewers = h.reviewers();
    let [reviewer] = reviewers.as_slice() else { panic!("one reviewer: {reviewers:#?}") };
    assert!(reviewer.archived, "it is put away");
    // It hears the request and the checks, not what the maker said about them.
    let events = h.events(&reviewer.id);
    let brief = events.iter().find_map(|e| match e {
        AgentEvent::UserMessage { text, .. } => Some(text.clone()),
        _ => None,
    });
    let brief = brief.expect("a brief");
    assert!(brief.starts_with(REVIEW_TAG) && brief.contains("\"slow work\""), "{brief}");
    assert!(brief.contains("- Holds up close\n"), "{brief}");
    assert!(!brief.contains("looked at it in full size"), "no proof of the maker's: {brief}");
    // What it found is for the next pass only.
    assert!(h.pass(4).contains("- The top edge · razor sharp"), "{}", h.pass(4));
    assert!(!h.pass(5).contains("razor sharp"), "{}", h.pass(5));
    // The user sees its answer as a card.
    let cards = h.events(&h.chat);
    let card = |e: &&AgentEvent| {
        matches!(e, AgentEvent::SubChatReport { chat_id, summary, .. }
            if *chat_id == reviewer.id && summary.contains("Weakest points"))
    };
    assert_eq!(cards.iter().filter(card).count(), 1);
}

#[test]
fn twelve_passes_get_three_fresh_reviews() {
    let h = Harness::new("twelve");
    h.ask("build a small page");
    h.qp(12);
    h.wait_done();
    assert_eq!(h.passes(), (1..=12).collect::<Vec<_>>());
    assert_eq!(h.reviewers().len(), 3);
    assert!(h.reviewers().iter().all(|c| c.archived));
    assert_eq!(h.ends(), [QpEnd::Finished]);
}

#[test]
fn it_ends_early_only_when_a_second_look_agrees() {
    let h = Harness::new("early");
    h.ask("something flawless");
    // Without a reviewer the agent has to say it twice.
    h.qp(3);
    h.wait_done();
    assert_eq!((h.passes(), h.state()), (vec![1, 2], QpState::Done { early: true }));
    assert_eq!(h.ends(), [QpEnd::Met]);
    // With one, the reviewer has to agree.
    h.ask("something else, flawless");
    h.qp(12);
    h.wait_done();
    assert_eq!((h.passes(), h.reviewers().len()), (vec![1, 2, 1], 1));
}

#[test]
fn a_stop_pauses_and_a_click_goes_on() {
    let h = Harness::new("stop");
    h.ask("slowpass page");
    h.qp(3);
    h.wait_for_pass(1);
    h.hub.interrupt(&h.chat);
    h.wait("the stop", |h| h.settled());
    assert_eq!(h.state(), QpState::Paused(QpPause::Stopped));
    std::thread::sleep(QUIET);
    assert_eq!(h.passes(), [1], "nothing goes on by itself");
    h.qp(3);
    h.wait_done();
    assert_eq!(h.passes(), [1, 1, 2, 3], "from where it stood");
}

#[test]
fn an_error_pauses_and_a_click_goes_on() {
    let h = Harness::new("error");
    h.ask("failpass page");
    h.qp(3);
    h.wait("the error", |h| h.state() == QpState::Paused(QpPause::Failed));
    h.wait("the end of the turn", |h| h.settled());
    assert_eq!((h.passes(), h.ends()), (vec![1, 2], vec![QpEnd::Failed]));
    std::thread::sleep(QUIET);
    assert_eq!(h.passes(), [1, 2]);
    h.qp(3);
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 2, 3]);
}

#[test]
fn a_plan_limit_is_waited_out_and_the_passes_go_on() {
    let h = Harness::new("limit");
    h.ask("limitpass page");
    h.qp(3);
    // The core keeps the turn until the limit resets (here: at once), or
    // moves it to the next account; either way the same pass goes on.
    h.wait_done();
    let events = h.events(&h.chat);
    assert!(events.iter().any(|e| matches!(e, AgentEvent::AccountExhausted { .. })));
    assert_eq!((h.passes(), h.view().met), (vec![1, 2, 3], 5));
}

#[test]
fn big_work_gets_its_passes_by_itself_when_the_user_wants_that() {
    let h = Harness::new("by-itself");
    // Any turn counts as long here; it still has to change a file.
    h.timing(Timing { big_turn: Duration::ZERO, ..TIMING });
    h.ask("landing");
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes()), (QpState::Off, vec![]), "off unless switched on");
    h.set(AUTO_KEY, "on");
    h.set(PASSES_KEY, "6");
    h.ask("use a tool");
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes()), (QpState::Off, vec![]), "no file was changed");
    h.send("landing");
    h.wait_done();
    assert_eq!((h.passes(), h.view().total), (vec![1, 2, 3, 4, 5, 6], 6));
    // Nor when the work was short.
    h.timing(TIMING);
    h.ask("landing");
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes().len()), (QpState::Off, 6));
}

#[test]
fn clearing_the_chat_keeps_the_light_on_for_the_next_request() {
    let h = Harness::new("clear");
    h.ask("build a small page");
    let clear = || h.hub.chat_action(&h.chat, bhippi_protocol::ChatAction::Clear).unwrap();
    let cleared = |h: &Harness| {
        h.events(&h.chat)
            .iter()
            .filter(|e| matches!(e, AgentEvent::ConversationCleared { .. }))
            .count()
    };
    clear();
    h.wait("the cleared chat", |h| cleared(h) == 1);
    // Nothing is left to improve: it waits, and what comes next is the goal.
    h.qp(3);
    h.wait("the light", |h| h.state() == QpState::Waiting && !h.hub.qp_goes_on(&h.chat));
    clear();
    h.wait("the chat cleared again", |h| cleared(h) == 2);
    assert_eq!(h.state(), QpState::Waiting);
    h.send("use a tool");
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
    assert!(!h.pass(1).contains("small page"), "{}", h.pass(1));
}

#[test]
fn going_back_ends_a_paused_run_and_archiving_stops_a_running_one() {
    let h = Harness::new("back");
    h.ask("slowpass page");
    h.qp(3);
    h.wait_for_pass(1);
    h.hub.interrupt(&h.chat);
    h.wait("the stop", |h| h.settled());
    h.hub.rewind_last(&h.chat).unwrap();
    h.wait("the way back", |h| h.state() == QpState::Off);
    // The pass before the click is gone from the chat, the request is not.
    h.qp(6);
    h.wait("the reviewer", |h| h.state() == QpState::Reviewing && h.view().reviewer.is_some());
    h.hub.with_store(|store| store.archive_chat(&h.chat)).unwrap();
    h.core.as_ref().unwrap().close_chat(&h.chat);
    assert_eq!(h.state(), QpState::Paused(QpPause::Stopped));
    h.wait("the reviewer put away", |h| h.reviewers().iter().all(|c| c.archived));
    std::thread::sleep(QUIET);
    assert_eq!(h.passes().last(), Some(&3));
}

#[test]
fn a_message_in_between_is_answered_and_kept_in_mind() {
    let h = Harness::new("between");
    h.ask("slowpass page");
    h.qp(3);
    h.wait_for_pass(1);
    h.send("make it blue");
    h.wait_done();
    let messages = h.messages();
    let at = |start: &str| messages.iter().position(|m| m.starts_with(start)).expect(start);
    assert!(at("[Quality pass 1") < at("make it blue"));
    assert!(at("make it blue") < at("[Quality pass 2"), "it went first");
    assert_eq!(h.passes(), [1, 2, 3], "and the passes went on");
    assert!(h.pass(2).contains("slowpass page → then: make it blue"), "{}", h.pass(2));
}

#[test]
fn switched_off_the_running_pass_is_the_last() {
    let h = Harness::new("off");
    h.ask("slowpass page");
    h.qp(6);
    h.wait_for_pass(1);
    h.hub.set_qp(&h.chat, None);
    assert!(!h.view().is_on());
    assert_eq!(h.view().count(), None, "the button looks off at once");
    h.wait("the end of the pass", Harness::settled);
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes()), (QpState::Off, vec![1]));
    // Off and on again during a pass: nothing is lost.
    h.qp(3);
    h.wait_for_pass(1);
    h.hub.set_qp(&h.chat, None);
    h.qp(3);
    assert_eq!(h.view().count().as_deref(), Some("1/3"));
    h.wait_done();
    assert_eq!(h.passes(), [1, 1, 2, 3]);
}

#[test]
fn switched_off_before_it_starts_nothing_is_sent() {
    let h = Harness::new("off-early");
    h.send("slow work");
    h.wait("the turn", |h| !h.settled());
    h.qp(3);
    h.hub.set_qp(&h.chat, None);
    h.wait("the end of the turn", Harness::settled);
    std::thread::sleep(QUIET);
    assert_eq!((h.state(), h.passes()), (QpState::Off, vec![]));
}

#[test]
fn the_number_of_passes_can_change_on_the_way() {
    let h = Harness::new("change");
    h.ask("slowpass page");
    h.qp(12);
    h.wait_for_pass(1);
    h.qp(3);
    assert_eq!(h.view().count().as_deref(), Some("1/3"));
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
    assert!(h.pass(2).starts_with("[Quality pass 2 of 3"));
}

#[test]
fn after_a_restart_it_stands_still_until_the_user_goes_on() {
    let mut h = Harness::new("restart");
    h.ask("slowpass page");
    h.qp(3);
    h.wait("the second pass", |h| h.passes() == [1, 2] && !h.settled());
    h.restart();
    assert_eq!(h.state(), QpState::Paused(QpPause::Closed));
    assert_eq!((h.view().pass, h.view().met), (2, 2), "it knows how far it was");
    assert_eq!(h.ends(), [QpEnd::Closed]);
    std::thread::sleep(QUIET);
    assert_eq!(h.passes(), [1, 2]);
    h.qp(3);
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 2, 3]);
    // A finished one is forgotten; one that waits still waits.
    h.restart();
    assert_eq!(h.state(), QpState::Off);
    h.hub.chat_action(&h.chat, bhippi_protocol::ChatAction::Clear).unwrap();
    h.wait("the cleared chat", |h| {
        h.events(&h.chat).iter().any(|e| matches!(e, AgentEvent::ConversationCleared { .. }))
    });
    h.qp(6);
    h.wait("the light", |h| h.state() == QpState::Waiting);
    h.restart();
    assert_eq!((h.state(), h.view().total), (QpState::Waiting, 6));
}

#[test]
fn another_provider_goes_on_with_the_passes() {
    let h = Harness::new("switch");
    h.ask("slowpass page");
    h.qp(3);
    h.wait_for_pass(1);
    let mode = PermissionMode::default();
    let chosen = h.store.lock().unwrap().set_chat_settings(&h.chat, "opencode", None, None, mode);
    chosen.unwrap();
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3]);
    assert_eq!(h.view().met, 5);
}

#[test]
fn a_sub_chats_result_waits_for_its_last_pass() {
    let mut h = Harness::new("subchat");
    h.ask("hi");
    let parent = h.chat.clone();
    let sub = h
        .hub
        .spawn_subchat(SubChatRequest {
            parent_chat_id: parent.clone(),
            brief: "slow work".into(),
            agent_id: None,
            model: None,
            effort: None,
            mode: None,
            workspace: SubChatWorkspace::Shared,
            by_agent: false,
            account_id: None,
        })
        .unwrap();
    h.chat = sub.id.clone();
    h.wait("the sub-chat", |h| !h.settled());
    h.qp(3);
    let cards = |h: &Harness| {
        let of = |e: &&AgentEvent| matches!(e, AgentEvent::SubChatReport { chat_id, .. } if *chat_id == sub.id);
        h.events(&parent).iter().filter(of).count()
    };
    h.wait("the last pass", |h| {
        let running = !matches!(h.state(), QpState::Done { .. });
        assert!(!running || cards(h) == 0, "too early: {:?}", h.view());
        !running
    });
    h.wait("the result", |h| cards(h) > 0);
    std::thread::sleep(QUIET);
    assert_eq!((h.passes(), cards(&h)), (vec![1, 2, 3], 1));
}

#[test]
fn a_reviewer_that_asks_is_refused_and_one_that_dawdles_left_behind() {
    let h = Harness::new("reviewer");
    h.ask("asklook page");
    h.qp(6);
    h.wait_done();
    assert_eq!(h.passes(), [1, 2, 3, 4, 5, 6]);
    assert!(h.pass(4).contains("A fresh reviewer"), "it answered all the same");

    h.timing(Timing { review_limit: Duration::from_millis(400), ..TIMING });
    h.ask("slowlook page");
    h.qp(6);
    h.wait_done();
    assert_eq!(h.passes()[6..], [1, 2, 3, 4, 5, 6]);
    assert!(!h.pass(4).contains("A fresh reviewer"), "{}", h.pass(4));
    assert!(h.reviewers().iter().all(|c| c.archived));
}

#[test]
fn a_landing_follow_up_goes_first() {
    let h = Harness::new("landing");
    std::fs::write(h.root.join("work/NOTES.md"), "- [x] Ship it\n").unwrap();
    h.qp(3);
    h.send("landing");
    h.wait_done();
    let messages = h.messages();
    let at = |start: &str| messages.iter().position(|m| m.starts_with(start)).expect(start);
    assert!(at("[Landing check]") < at("[Quality pass 1"), "{messages:#?}");
    assert_eq!(h.passes(), [1, 2, 3]);
}
