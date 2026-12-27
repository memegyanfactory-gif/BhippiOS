//! Stop, a message sent while the agent works, and stopping a monitor, with
//! the real, signed-in `claude` CLI (docs/ui-fixes-plan.md, U37).
//!
//! Spends a little of the signed-in account's usage (a handful of short turns
//! on the smallest model), so it is ignored by default. Run it on purpose:
//!
//! ```text
//! cargo test -p bhippi-core --test steering_live -- --ignored --nocapture
//! ```
//!
//! It works in a throwaway folder and allows only its own waiting commands.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::ClaudeAdapter;
use bhippi_core::{ChatSettings, ChatTarget, Core, CoreUpdate};
use bhippi_protocol::{AgentEvent, ApprovalDecision, ChatStatus, PermissionMode, TaskStatus};
use bhippi_store::Store;

const TURN: Duration = Duration::from_secs(120);

struct Live {
    core: Core,
    updates: Receiver<CoreUpdate>,
    chat: ChatTarget,
    began: Instant,
}

fn short(event: &AgentEvent) -> String {
    let text = format!("{event:?}").replace('\n', " ");
    text.chars().take(170).collect()
}

impl Live {
    fn new(work: &Path) -> Self {
        let mut store = Store::open_in_memory().unwrap();
        let project = store.add_project(&work.to_string_lossy()).unwrap();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let chat = ChatTarget {
            chat_id: chat.id,
            agent_id: "claude".into(),
            cwd: work.to_path_buf(),
            settings: ChatSettings {
                model: Some("haiku".into()),
                mode: PermissionMode::Ask,
                ..Default::default()
            },
        };
        let (core, updates) =
            Core::new(Arc::new(Mutex::new(store)), vec![Arc::new(ClaudeAdapter::new())]).unwrap();
        Self { core, updates, chat, began: Instant::now() }
    }

    fn send(&self, text: &str) {
        println!("{:6.1} > {text}", self.began.elapsed().as_secs_f32());
        self.core.send_message(self.chat.clone(), text.into());
    }

    /// As the message box sends it while the agent works.
    fn send_meanwhile(&self, text: &str) {
        println!("{:6.1} > (meanwhile) {text}", self.began.elapsed().as_secs_f32());
        self.core.steer_message_with_files(self.chat.clone(), text.into(), Vec::new(), false);
    }

    /// Every event until `done`, or for as long as `limit`.
    fn read(&self, limit: Duration, done: impl Fn(&AgentEvent) -> bool) -> (Vec<AgentEvent>, bool) {
        let end = Instant::now() + limit;
        let mut seen = Vec::new();
        while Instant::now() < end {
            let Ok(update) = self.updates.try_recv() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            let event = update.event;
            let small = matches!(
                event,
                AgentEvent::MessageDelta { .. }
                    | AgentEvent::ThinkingDelta { .. }
                    | AgentEvent::ThinkingProgress { .. }
                    | AgentEvent::CommandsAvailable { .. }
            );
            if !small {
                println!("{:6.1}   {}", self.began.elapsed().as_secs_f32(), short(&event));
            }
            if let AgentEvent::ApprovalRequest { approval_id, title, detail, .. } = &event {
                let asked = format!("{title} {}", detail.as_deref().unwrap_or_default());
                let ours = asked.contains("time.sleep(");
                let decision =
                    if ours { ApprovalDecision::AllowOnce } else { ApprovalDecision::Deny };
                self.core.approve(&self.chat.chat_id, approval_id.clone(), decision);
            }
            let stop = done(&event);
            seen.push(event);
            if stop {
                return (seen, true);
            }
        }
        (seen, false)
    }

    fn until(&self, what: &str, done: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
        let (seen, found) = self.read(TURN, done);
        assert!(found, "timed out waiting for {what}");
        seen
    }

    /// The command runs: its tool call began and nothing more is asked.
    fn until_it_runs(&self) {
        self.until("the command", |e| matches!(e, AgentEvent::ToolStart { .. }));
        let _ = self.read(Duration::from_secs(4), |_| false);
    }
}

fn ended(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
}

fn count(events: &[AgentEvent], wanted: impl Fn(&AgentEvent) -> bool) -> usize {
    events.iter().filter(|e| wanted(e)).count()
}

fn words(events: &[AgentEvent]) -> String {
    let texts = events.iter().filter_map(|e| match e {
        AgentEvent::MessageDone { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

fn wait_for(seconds: u32) -> String {
    format!(
        "Run exactly this command with your shell tool, in the foreground, and wait for it: \
         `python -c \"import time; time.sleep({seconds})\"`. When it is done, reply with one line: \
         FINISHED."
    )
}

fn running(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Running })
}

/// A throwaway folder, gone afterwards.
struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bhippi-live-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "talks to the real Claude account"]
fn messages_meanwhile_and_stop() {
    let work = Work::new("stop");
    let live = Live::new(&work.0);

    println!("\n== A message sent meanwhile is read in the same turn");
    live.send(&wait_for(15));
    live.until_it_runs();
    live.send_meanwhile("Put the word PINEAPPLE at the end of that line.");
    let turn = live.until("the end of the turn", ended);
    assert_eq!(count(&turn, |e| matches!(e, AgentEvent::MessageRead { .. })), 1);
    assert_eq!(count(&turn, running), 0, "it became a turn of its own");
    assert!(words(&turn).contains("PINEAPPLE"), "{}", words(&turn));

    println!("\n== Stop ends the turn, and nothing starts by itself");
    live.send(&wait_for(45));
    live.until_it_runs();
    let pressed = Instant::now();
    live.core.interrupt(&live.chat.chat_id);
    live.until("the stop", ended);
    let took = pressed.elapsed();
    println!("       stopped after {:.2} s", took.as_secs_f32());
    assert!(took < Duration::from_secs(6), "{took:?}");
    let (after, _) = live.read(Duration::from_secs(8), |_| false);
    assert_eq!(count(&after, running), 0, "something ran after the stop");

    println!("\n== Stop with an unread message: that message goes next, once");
    live.send(&wait_for(45));
    live.until_it_runs();
    live.send_meanwhile("Forget the command. Reply with just the word KIWI.");
    std::thread::sleep(Duration::from_millis(700));
    live.core.interrupt(&live.chat.chat_id);
    let (after, _) = live.read(Duration::from_secs(30), |_| false);
    assert_eq!(words(&after).matches("KIWI").count(), 1, "{}", words(&after));
}

#[test]
#[ignore = "talks to the real Claude account"]
fn a_monitor_runs_on_after_its_reports_and_can_be_stopped() {
    let work = Work::new("monitor");
    let live = Live::new(&work.0);
    live.send(
        "Start a monitor with your Monitor tool (look it up first if you have to), described as \
         \"ticks\", with exactly this command: `python -u -c \"import time; [(print('tick', i), \
         time.sleep(5)) for i in range(30)]\"`. Then reply STARTED and end your turn. Whenever it \
         reports something later, reply with just OK.",
    );
    let start = live.until("the monitor", |e| matches!(e, AgentEvent::TaskStarted { .. }));
    // Its card showed the command that runs, not only "Monitor".
    let shown = |e: &AgentEvent| matches!(e, AgentEvent::ApprovalRequest { title, .. } if title.contains("time.sleep("));
    assert_eq!(count(&start, shown), 1);
    let Some(AgentEvent::TaskStarted { task_id, stoppable, .. }) = start.last().cloned() else {
        unreachable!()
    };
    assert!(stoppable);
    let (reports, _) = live.read(Duration::from_secs(25), |_| false);
    let over =
        |e: &AgentEvent| matches!(e, AgentEvent::TaskEnded { task_id: t, .. } if *t == task_id);
    assert_eq!(count(&reports, over), 0, "a report ended the monitor's row");
    let pressed = Instant::now();
    live.core.stop_task(&live.chat.chat_id, &task_id);
    let stop = live.until("the monitor's end", over);
    println!("       monitor stopped after {:.2} s", pressed.elapsed().as_secs_f32());
    assert!(matches!(stop.last(), Some(AgentEvent::TaskEnded { status: TaskStatus::Stopped, .. })));
    let (after, _) = live.read(Duration::from_secs(12), |_| false);
    assert_eq!(count(&after, |e| matches!(e, AgentEvent::TaskStarted { .. })), 0);
}
