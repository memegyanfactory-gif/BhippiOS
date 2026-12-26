//! `ClaudeAdapter` against `bhippi-fake-agent claude-stream`, which emulates
//! Claude Code's stream-JSON mode and control protocol over stdio.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use bhippi_adapters::ClaudeAdapter;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason,
    FileChange, McpServerRef, PermissionMode, PlanDecision, PlanItem, PlanItemStatus,
    QuestionAnswer, SessionCommand, SessionHandle, StartOptions, ToolKind, UserInput,
};

/// Generous: the first test also builds the fake agent, and other builds may load the PC.
const TEST_TIMEOUT: Duration = Duration::from_secs(120);

fn fake_agent() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(build_fake_agent)
}

fn build_fake_agent() -> PathBuf {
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
}

fn adapter() -> ClaudeAdapter {
    ClaudeAdapter::with_command(fake_agent().to_string_lossy(), ["claude-stream"])
}

fn cwd() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

async fn timed<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_TIMEOUT, future).await.expect("test timed out")
}

async fn start(adapter: &ClaudeAdapter, opts: StartOptions) -> SessionHandle {
    let handle = adapter.start(opts).await.expect("start the fake claude");
    match handle.events.recv().await {
        Ok(AgentEvent::SessionReady { .. }) => {}
        other => panic!("expected SessionReady first, got {other:?}"),
    }
    // Then the commands of its `initialize` answer.
    match handle.events.recv().await {
        Ok(AgentEvent::CommandsAvailable { .. }) => handle,
        other => panic!("expected CommandsAvailable second, got {other:?}"),
    }
}

async fn until(handle: &SessionHandle, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut events = Vec::new();
    loop {
        let event = handle.events.recv().await.expect("event channel closed early");
        let done = stop(&event);
        events.push(event);
        if done {
            return events;
        }
    }
}

fn is_turn_end(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
}

async fn turn(handle: &SessionHandle, text: &str) -> Vec<AgentEvent> {
    handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.expect("send");
    until(handle, is_turn_end).await
}

async fn drain(handle: &SessionHandle) -> Vec<AgentEvent> {
    let mut events = Vec::new();
    while let Ok(event) = handle.events.recv().await {
        events.push(event);
    }
    events
}

fn deltas(events: &[AgentEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDelta { message_id, text } => {
                Some((message_id.clone(), text.clone()))
            }
            _ => None,
        })
        .collect()
}

fn done_texts(events: &[AgentEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn errors(events: &[AgentEvent]) -> Vec<(String, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Error { message, fatal } => Some((message.clone(), *fatal)),
            _ => None,
        })
        .collect()
}

fn status(status: ChatStatus) -> AgentEvent {
    AgentEvent::Status { status }
}

fn position(events: &[AgentEvent], pred: impl Fn(&AgentEvent) -> bool) -> usize {
    events.iter().position(pred).unwrap_or_else(|| panic!("event not found in {events:#?}"))
}

#[tokio::test]
async fn a_message_sent_mid_turn_is_read_in_the_same_turn() {
    timed(async {
        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("steer please"))).await.unwrap();
        // The step runs and Claude says what it does.
        let early = until(&handle, |e| matches!(e, AgentEvent::Activity { text: Some(_) })).await;
        assert!(early.iter().any(|e| matches!(e, AgentEvent::ToolStart { .. })));
        let id = "0b9d7c1e-6f1a-4a51-9a0e-3c2f1d5e8a77".to_string();
        let steer = SessionCommand::Steer {
            input: UserInput::text("also count the replies"),
            message_id: id.clone(),
            now: false,
        };
        handle.commands.send(steer).await.unwrap();
        let events = until(&handle, is_turn_end).await;
        let read = position(
            &events,
            |e| matches!(e, AgentEvent::MessageRead { message_id } if *message_id == id),
        );
        let answer = position(&events, |e| {
            matches!(e, AgentEvent::MessageDone { text, .. }
                if text.contains("I saw your message: also count the replies"))
        });
        assert!(read < answer, "{events:?}");
        assert!(events.iter().any(
            |e| matches!(e, AgentEvent::TurnSummary { detail, .. } if detail.contains("8/8"))
        ));
        // One turn: a single end, and it never went back to running.
        assert_eq!(events.iter().filter(|e| is_turn_end(e)).count(), 1, "{events:?}");
        assert!(!events.iter().any(|e| *e == status(ChatStatus::Running)));
    })
    .await;
}

#[tokio::test]
async fn happy_path_streams_thinking_and_text() {
    let adapter = adapter();
    timed(async {
        let handle = adapter.start(StartOptions::new(cwd())).await.expect("start");
        let Ok(AgentEvent::SessionReady { native_session_id: Some(id) }) =
            handle.events.recv().await
        else {
            panic!("expected SessionReady with an id")
        };
        assert_eq!(id.len(), 36, "a generated --session-id: {id}");
        // The slash commands of `initialize`: internal ones left out, skills marked.
        let Ok(AgentEvent::CommandsAvailable { commands }) = handle.events.recv().await else {
            panic!("expected CommandsAvailable")
        };
        let names: Vec<&str> = commands.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"compact") && names.contains(&"code-review"), "{names:?}");
        assert!(!names.iter().any(|n| n.starts_with("__")), "{names:?}");
        assert!(commands.iter().any(|c| c.name == "fake-skill" && c.skill));

        let events = turn(&handle, "hello").await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        // The fake reports the id it was given, so no second SessionReady.
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::SessionReady { .. })));

        let deltas = deltas(&events);
        assert_eq!(deltas.len(), 4, "{deltas:?}");
        let message_id = deltas[0].0.clone();
        assert!(deltas.iter().all(|(id, _)| *id == message_id));
        let streamed: String = deltas.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(streamed, "Hello from the **fake** claude (turn 1).\n\n- one\n- two\n");
        let done = position(&events, |e| matches!(e, AgentEvent::MessageDone { .. }));
        assert_eq!(events[done], AgentEvent::MessageDone { message_id, text: streamed });

        let thinking: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ThinkingDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(thinking, ["Thinking about turn 1."]);
        assert!(errors(&events).is_empty());
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::Usage { .. })), "none invented");
    })
    .await;
}

/// Claude ends a turn while background work runs, then goes on by itself
/// when that ends: the chat is working again until that turn's end.
#[tokio::test]
async fn a_turn_claude_starts_by_itself_shows_as_working() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let first = turn(&handle, "wakeup").await;
        assert_eq!(done_texts(&first), ["Waiting for the build."]);
        let woke = until(&handle, is_turn_end).await;
        assert_eq!(woke.first(), Some(&status(ChatStatus::Running)), "{woke:?}");
        assert_eq!(done_texts(&woke), ["The build passed."]);
        assert_eq!(woke.last(), Some(&status(ChatStatus::Idle)));
        // The session takes the next message as usual.
        let next = turn(&handle, "hello").await;
        assert_eq!(next.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn two_turns_and_queued_sends() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        for text in ["one", "two"] {
            handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.expect("send");
        }
        let first = until(&handle, is_turn_end).await;
        let second = until(&handle, is_turn_end).await;
        assert!(done_texts(&first)[0].contains("(turn 1)"));
        assert!(done_texts(&second)[0].contains("(turn 2)"));
        assert_ne!(deltas(&first)[0].0, deltas(&second)[0].0);
        assert_eq!(second.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn tool_use_and_results() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "use a tool").await;
        let start = position(&events, |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "t-read"));
        assert_eq!(
            events[start],
            AgentEvent::ToolStart {
                tool_call_id: "t-read".into(),
                kind: ToolKind::Read,
                title: "Read README.md".into(),
                input: Some(r#"{"file_path":"README.md"}"#.into()),
            }
        );
        let end = position(&events, |e| matches!(e, AgentEvent::ToolEnd { tool_call_id, .. } if tool_call_id == "t-read"));
        assert_eq!(
            events[end],
            AgentEvent::ToolEnd {
                tool_call_id: "t-read".into(),
                ok: true,
                output: Some("# Readme\nhello".into())
            }
        );
        assert!(start < end);
        let bash = position(&events, |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "t-bash"));
        assert!(matches!(&events[bash], AgentEvent::ToolStart { kind: ToolKind::Bash, title, .. } if title == "cargo test"));
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "t-bash".into(),
            ok: false,
            output: Some("exit code 1".into())
        }));
        assert_eq!(done_texts(&events), ["The file has a title."]);
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn todo_write_becomes_a_plan() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "make a plan").await;
        let plan = position(&events, |e| matches!(e, AgentEvent::PlanUpdate { .. }));
        let AgentEvent::PlanUpdate { items } = &events[plan] else { unreachable!() };
        let summary: Vec<_> = items.iter().map(|i| (i.content.as_str(), i.status)).collect();
        assert_eq!(
            summary,
            [
                ("Read the code", PlanItemStatus::Completed),
                ("Write the fix", PlanItemStatus::InProgress),
                ("Run the tests", PlanItemStatus::Pending),
            ]
        );
        assert_eq!(done_texts(&events), ["Here is my plan."]);
    })
    .await;
}

#[tokio::test]
async fn task_tools_become_a_plan() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "track tasks").await;
        let plans: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::PlanUpdate { items } => Some(items.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(plans.len(), 3, "{plans:?}");
        assert_eq!(
            plans[2],
            [
                PlanItem {
                    content: "Write code".into(),
                    status: PlanItemStatus::InProgress,
                    active_form: None
                },
                PlanItem {
                    content: "Test it".into(),
                    status: PlanItemStatus::Pending,
                    active_form: None
                },
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn a_subagent_starts_while_a_task_is_in_progress() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions {
            instructions: Some(bhippi_protocol::PLAN_GUIDANCE.into()),
            ..StartOptions::new(cwd())
        };
        let handle = start(&adapter, opts).await;
        let events = turn(&handle, "use a subagent").await;
        let first_plan = position(&events, |e| matches!(e, AgentEvent::PlanUpdate { .. }));
        let agent = position(&events, |e| matches!(e, AgentEvent::TaskStarted { .. }));
        assert!(first_plan < agent, "{events:?}");
        let AgentEvent::PlanUpdate { items } = &events[first_plan] else { unreachable!() };
        assert_eq!(items[1].status, PlanItemStatus::InProgress);
        assert_eq!(items[1].active_form.as_deref(), Some("Surveying the callers"));
        let last = events
            .iter()
            .rev()
            .find_map(|e| match e {
                AgentEvent::PlanUpdate { items } => Some(items.clone()),
                _ => None,
            })
            .expect("a last plan");
        assert!(last.iter().all(|i| i.status == PlanItemStatus::Completed));
    })
    .await;
}

#[tokio::test]
async fn quality_passes_meet_more_and_more_checks() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let met = |events: &[AgentEvent]| done_texts(events).join("\n").matches("- [x] ").count();
        let first = turn(&handle, "[Quality pass 1 of 3 · Benchmark]\n\"build it\"").await;
        assert_eq!(met(&first), 2);
        let last = turn(&handle, "[Quality pass 3 of 3 · Finish]\n\"build it\"").await;
        assert_eq!(met(&last), 5);
        let review = done_texts(&turn(&handle, "[Fresh review]\n\"build it\"").await);
        assert!(review.join("\n").starts_with("Weakest points:\n1. "));
        let content = done_texts(&turn(&handle, "[Fresh review]\n\"flawless\"").await);
        assert_eq!(content, ["Nothing left to improve"]);
    })
    .await;
}

/// Runs the permission scenario up to the approval request; returns its id.
async fn ask_permission(handle: &SessionHandle) -> String {
    handle
        .commands
        .send(SessionCommand::Send(UserInput::text("permission please")))
        .await
        .expect("send");
    let events = until(handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
    assert!(events.iter().any(
        |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "t-perm")
    ));
    let Some(AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail }) =
        events.last()
    else {
        unreachable!()
    };
    assert_eq!(tool_call_id.as_deref(), Some("t-perm"));
    assert_eq!(*kind, ToolKind::Edit);
    assert!(title.starts_with("Edit ") && title.ends_with("README.md"), "{title}");
    assert!(detail.as_deref().is_some_and(|d| d.contains("old_string")), "{detail:?}");
    assert_eq!(handle.events.recv().await.expect("status"), status(ChatStatus::Waiting));
    approval_id.clone()
}

/// Writes a `w`×`h` PNG into a fresh temp folder.
fn png_file(name: &str, w: u32, h: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-img-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create image dir");
    let path = dir.join(format!("{name}.png"));
    image::RgbImage::from_pixel(w, h, image::Rgb([20, 200, 90])).save(&path).expect("save png");
    path
}

/// Starts the `question` turn and returns the question's id and questions.
async fn ask_question(handle: &SessionHandle) -> (String, Vec<bhippi_protocol::Question>) {
    let send = SessionCommand::Send(UserInput::text("question please"));
    handle.commands.send(send).await.expect("send");
    let events = until(handle, |e| matches!(e, AgentEvent::Question { .. })).await;
    assert!(
        !events.iter().any(|e| matches!(e, AgentEvent::ApprovalRequest { .. })),
        "AskUserQuestion must not show as an approval: {events:?}"
    );
    let Some(AgentEvent::Question { question_id, tool_call_id, questions }) = events.last() else {
        unreachable!()
    };
    assert_eq!(tool_call_id.as_deref(), Some("t-ask"));
    assert_eq!(handle.events.recv().await.expect("status"), status(ChatStatus::Waiting));
    (question_id.clone(), questions.clone())
}

#[tokio::test]
async fn ask_user_question_round_trip() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let (question_id, questions) = ask_question(&handle).await;
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].header, "Library");
        assert_eq!(questions[0].question, "Which library should we use?");
        assert_eq!(questions[0].options.len(), 2);
        assert_eq!(questions[0].options[0].description, "Full-featured dates and times");
        assert!(!questions[0].multi_select && questions[1].multi_select);
        assert!(questions.iter().all(|q| q.allow_other));
        let answers = vec![
            QuestionAnswer { selected: vec![], other: Some("jiff".into()) },
            QuestionAnswer { selected: vec!["Tests".into(), "Lints".into()], other: None },
        ];
        let answer = SessionCommand::Answer { question_id, answers: Some(answers) };
        handle.commands.send(answer).await.expect("answer");
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        let text = done_texts(&events).join("");
        assert!(text.contains(r#""Which library should we use?":"jiff""#), "{text}");
        assert!(text.contains(r#""Which checks should run?":"Tests, Lints""#), "{text}");

        // Skipping denies the tool; the turn goes on.
        let (question_id, _) = ask_question(&handle).await;
        let skip = SessionCommand::Answer { question_id, answers: None };
        handle.commands.send(skip).await.expect("skip");
        let events = until(&handle, is_turn_end).await;
        assert!(done_texts(&events).join("").starts_with("skipped="), "{events:?}");
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn attached_images_reach_the_cli_as_image_blocks() {
    let adapter = adapter();
    timed(async {
        let small = png_file("claude-small", 8, 6);
        let big = png_file("claude-big", 2400, 100);
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let input = UserInput {
            text: "info".into(),
            files: vec![small, big, cwd().join("Cargo.toml")],
            ..Default::default()
        };
        handle.commands.send(SessionCommand::Send(input)).await.expect("send");
        let text = done_texts(&until(&handle, is_turn_end).await).join("");
        let images = text.lines().find_map(|l| l.strip_prefix("images=")).unwrap_or_default();
        assert_eq!(images.matches("image/png:").count(), 2, "{text}");
        assert!(text.contains("Attached files:") && text.contains("Cargo.toml"), "{text}");
        assert!(!text.contains("claude-small.png"), "images are not listed as paths: {text}");
    })
    .await;
}

async fn approve(handle: &SessionHandle, approval_id: String, decision: ApprovalDecision) {
    handle.commands.send(SessionCommand::Approve { approval_id, decision }).await.expect("approve");
}

#[tokio::test]
async fn permission_allow_once_and_always() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        for (decision, reply) in [
            (ApprovalDecision::AllowOnce, "Permission granted (once)."),
            (ApprovalDecision::AllowAlways, "Permission granted (always)."),
        ] {
            let approval_id = ask_permission(&handle).await;
            approve(&handle, approval_id, decision).await;
            let events = until(&handle, is_turn_end).await;
            assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
            assert!(events.contains(&AgentEvent::ToolEnd {
                tool_call_id: "t-perm".into(),
                ok: true,
                output: Some("The file has been updated.".into()),
            }));
            assert!(events.iter().any(|e| matches!(
                e,
                AgentEvent::FileChanged { path, change: FileChange::Modified } if path.ends_with("README.md")
            )));
            assert_eq!(done_texts(&events), [reply]);
            assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        }
    })
    .await;
}

/// A command longer than Windows takes runs from a file, and the approval
/// card shows what the agent wrote.
#[cfg(windows)]
#[tokio::test]
async fn a_command_too_long_for_windows_runs_from_a_file() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("longcmd"))).await.expect("send");
        let events = until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
        let Some(AgentEvent::ApprovalRequest { approval_id, title, detail, .. }) = events.last()
        else {
            unreachable!()
        };
        assert!(title.contains("echo start"), "{title}");
        assert!(detail.as_deref().is_some_and(|d| d.contains("echo start")), "{detail:?}");
        approve(&handle, approval_id.clone(), ApprovalDecision::AllowOnce).await;
        let events = until(&handle, is_turn_end).await;
        assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolEnd { ok: true, .. })));
        let replies = done_texts(&events);
        let file = replies[0].split('\'').nth(1).expect("a file");
        let kept = std::fs::read_to_string(file).expect("the command");
        assert!(kept.starts_with("echo start # xxx") && kept.len() > 40_000);
        std::fs::remove_file(file).expect("remove");
    })
    .await;
}

#[tokio::test]
async fn permission_deny() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let approval_id = ask_permission(&handle).await;
        approve(&handle, "nope".into(), ApprovalDecision::AllowOnce).await; // ignored
        approve(&handle, approval_id, ApprovalDecision::Deny).await;
        let events = until(&handle, is_turn_end).await;
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "t-perm".into(),
            ok: false,
            output: Some("The user denied this action.".into())
        }));
        assert_eq!(done_texts(&events), ["Permission denied."]);
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn full_auto_is_applied_by_the_cli() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions { mode: PermissionMode::FullAuto, ..StartOptions::new(cwd()) };
        let handle = start(&adapter, opts).await;
        let events = turn(&handle, "permission please").await;
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::ApprovalRequest { .. })));
        assert_eq!(done_texts(&events), ["Permission granted (mode)."]);
    })
    .await;
}

#[tokio::test]
async fn interrupt_mid_turn_then_a_second_turn_works() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("go slow"))).await.expect("send");
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        assert!(errors(&events).is_empty(), "{events:?}");
        let partial = done_texts(&events);
        assert_eq!(partial.len(), 1);
        assert!(partial[0].starts_with("tick 0 "));
        assert!(!partial[0].contains("tick 39"), "not interrupted: {partial:?}");

        let next = turn(&handle, "hello").await;
        assert!(done_texts(&next)[0].contains("(turn 2)"));
    })
    .await;
}

/// Starts the `exitplan` turn and returns the plan approval's id and plan.
async fn ask_plan(handle: &SessionHandle) -> (String, String) {
    let send = SessionCommand::Send(UserInput::text("exitplan please"));
    handle.commands.send(send).await.expect("send");
    let events = until(handle, |e| matches!(e, AgentEvent::PlanApproval { .. })).await;
    assert!(
        !events.iter().any(|e| matches!(e, AgentEvent::ApprovalRequest { .. })),
        "ExitPlanMode must not show as a plain approval: {events:?}"
    );
    let Some(AgentEvent::PlanApproval { approval_id, tool_call_id, plan }) = events.last() else {
        unreachable!()
    };
    assert_eq!(tool_call_id.as_deref(), Some("t-exit"));
    assert_eq!(handle.events.recv().await.expect("status"), status(ChatStatus::Waiting));
    (approval_id.clone(), plan.clone())
}

#[tokio::test]
async fn exit_plan_mode_round_trip() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions { mode: PermissionMode::Plan, ..StartOptions::new(cwd()) };
        let handle = start(&adapter, opts).await;
        // Keep planning: denied with the feedback as the message.
        let (approval_id, plan) = ask_plan(&handle).await;
        assert!(plan.starts_with("# Plan") && plan.contains("2. Add the date column"), "{plan}");
        let decision = PlanDecision::KeepPlanning { feedback: "Split step 2".into() };
        let ignored = SessionCommand::Approve {
            approval_id: approval_id.clone(),
            decision: ApprovalDecision::AllowOnce,
        };
        handle.commands.send(ignored).await.expect("approve"); // not a plain approval
        handle.commands.send(SessionCommand::DecidePlan { approval_id, decision }).await.unwrap();
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(done_texts(&events), ["keep planning: Split step 2"]);

        // Yes, and use Auto mode: allowed, and the session's mode moves.
        for (mode, name) in [(PermissionMode::Auto, "auto"), (PermissionMode::Ask, "default")] {
            let (approval_id, _) = ask_plan(&handle).await;
            let decision = PlanDecision::Approve { mode };
            handle
                .commands
                .send(SessionCommand::DecidePlan { approval_id, decision })
                .await
                .unwrap();
            let events = until(&handle, is_turn_end).await;
            assert_eq!(done_texts(&events), [format!("approved mode={name}")]);
            assert!(events.contains(&AgentEvent::ToolEnd {
                tool_call_id: "t-exit".into(),
                ok: true,
                output: Some("User has approved your plan.".into()),
            }));
            assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        }
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("mode=default\n"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn messages_sent_mid_turn_survive_an_interrupt() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("go slow"))).await.unwrap();
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        let id = "5e0c1f8a-2b7d-4c3e-9f10-aa55bb66cc77".to_string();
        let steer = SessionCommand::Steer {
            input: UserInput::text("info after the stop"),
            message_id: id.clone(),
            now: false,
        };
        handle.commands.send(steer).await.unwrap();
        handle.commands.send(SessionCommand::Interrupt).await.unwrap();
        // The stopped turn ends; the message has not been read yet.
        let stopped = until(&handle, is_turn_end).await;
        assert_eq!(stopped.last(), Some(&status(ChatStatus::Idle)));
        assert!(
            !stopped.iter().any(|e| matches!(e, AgentEvent::MessageRead { .. })),
            "{stopped:?}"
        );
        // Right after, Claude takes it in as a turn of its own.
        let next = until(&handle, is_turn_end).await;
        let running = position(&next, |e| *e == status(ChatStatus::Running));
        let read = position(
            &next,
            |e| matches!(e, AgentEvent::MessageRead { message_id } if *message_id == id),
        );
        let reply = position(&next, |e| {
            matches!(e, AgentEvent::MessageDone { text, .. } if text.contains("prompt=info after the stop"))
        });
        assert!(read < reply && running < reply, "{next:?}");
        assert_eq!(next.last(), Some(&status(ChatStatus::Idle)));
        assert!(errors(&next).is_empty(), "{next:?}");
    })
    .await;
}

#[tokio::test]
async fn interrupt_while_waiting_for_permission() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let approval_id = ask_permission(&handle).await;
        handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        assert!(errors(&events).is_empty(), "{events:?}");
        approve(&handle, approval_id, ApprovalDecision::AllowOnce).await; // no-op now
        let next = turn(&handle, "hello").await;
        assert!(done_texts(&next)[0].contains("(turn 2)"));
    })
    .await;
}

#[tokio::test]
async fn crash_is_fatal_and_closes_the_channel() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle
            .commands
            .send(SessionCommand::Send(UserInput::text("crash now")))
            .await
            .expect("send");
        let events = drain(&handle).await;
        assert_eq!(done_texts(&events), ["About to crash"]);
        let errors = errors(&events);
        assert_eq!(errors.len(), 1, "{events:?}");
        let (message, fatal) = &errors[0];
        assert!(fatal);
        assert!(message.contains("simulated crash in turn 1"), "{message}");
        assert!(message.contains("exit code 3"), "{message}");
        assert_eq!(
            &events[events.len() - 2..],
            [
                AgentEvent::Error { message: message.clone(), fatal: true },
                status(ChatStatus::Error)
            ]
        );
        assert!(handle.events.is_closed());
        assert!(handle.commands.send(SessionCommand::Interrupt).await.is_err());
    })
    .await;
}

#[tokio::test]
async fn garbage_lines_are_tolerated() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "garbage please").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(done_texts(&events)[0].starts_with("Hello from the **fake** claude"));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn auth_failure_in_a_turn_reports_account_exhausted() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "auth").await;
        assert!(done_texts(&events).is_empty(), "the synthetic text is not a reply");
        let errors = errors(&events);
        assert_eq!(errors.len(), 1);
        assert!(!errors[0].1);
        assert!(errors[0].0.contains("Not logged in"), "{errors:?}");
        let n = events.len();
        assert_eq!(
            events[n - 2..],
            [
                AgentEvent::AccountExhausted {
                    reason: ExhaustedReason::AuthExpired,
                    resets_at: None
                },
                status(ChatStatus::Error)
            ]
        );
        let next = turn(&handle, "hello").await;
        assert_eq!(next.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn usage_limit_reports_the_reset_time() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "limit").await;
        let errors = errors(&events);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].0.contains("hit your limit"), "{errors:?}");
        assert!(events.contains(&AgentEvent::AccountExhausted {
            reason: ExhaustedReason::UsageLimit,
            resets_at: Some(1_767_225_600)
        }));
        assert_eq!(events.last(), Some(&status(ChatStatus::Error)));
    })
    .await;
}

#[tokio::test]
async fn usage_is_reported_from_the_result() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "usage").await;
        let usage: Vec<_> =
            events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).collect();
        assert_eq!(
            usage,
            [&AgentEvent::Usage {
                input_tokens: Some(100),
                output_tokens: Some(50),
                cache_tokens: Some(25),
                cost_usd: Some(0.25),
                context_used: Some(1200),
                context_limit: Some(200_000),
            }]
        );
        let usage_at = position(&events, |e| matches!(e, AgentEvent::Usage { .. }));
        assert_eq!(usage_at, events.len() - 2, "Usage comes right before Status(Idle)");
    })
    .await;
}

#[tokio::test]
async fn not_signed_in_at_start_is_auth_required() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions {
            env: vec![("FAKE_CLAUDE_LOGGED_OUT".into(), "1".into())],
            ..StartOptions::new(cwd())
        };
        match adapter.start(opts).await {
            Err(AdapterError::AuthRequired(message)) => {
                assert!(message.contains("not signed in"), "{message}");
            }
            other => panic!("expected AuthRequired, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn account_status_and_sign_out_stay_in_the_accounts_folder() {
    let adapter = adapter();
    let root = std::env::temp_dir().join(format!("bhippi-claude-auth-{}", std::process::id()));
    let (work, home) = (root.join("work"), root.join("home"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        work.join("fake-login.json"),
        r#"{"email":"b@corp.io","orgId":"org-2","orgName":"Corp","subscriptionType":"team"}"#,
    )
    .unwrap();
    std::fs::write(home.join("fake-login.json"), r#"{"email":"a@x.com"}"#).unwrap();
    let env = |dir: &Path| {
        let dir = dir.to_string_lossy().into_owned();
        vec![
            ("CLAUDE_CONFIG_DIR".to_string(), dir.clone()),
            ("CLAUDE_SECURESTORAGE_CONFIG_DIR".to_string(), dir),
            ("ANTHROPIC_API_KEY".to_string(), String::new()),
        ]
    };
    timed(async {
        let report = adapter.account_status(&env(&work)).await.expect("status");
        assert_eq!(report.logged_in, Some(true));
        let identity = report.identity.expect("identity");
        assert_eq!(identity.email.as_deref(), Some("b@corp.io"));
        assert_eq!(identity.org_id.as_deref(), Some("org-2"));
        assert_eq!(identity.plan.as_deref(), Some("Team"));

        adapter.sign_out(&env(&work)).await.expect("sign out");
        assert!(!work.join("fake-login.json").exists());
        assert!(home.join("fake-login.json").exists(), "only that folder was signed out");
        let report = adapter.account_status(&env(&work)).await.expect("status");
        assert_eq!((report.logged_in, report.identity), (Some(false), None));
        let report = adapter.account_status(&env(&home)).await.expect("status");
        assert_eq!(report.identity.and_then(|i| i.email).as_deref(), Some("a@x.com"));
    })
    .await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn start_options_reach_the_cli() {
    let adapter = adapter();
    timed(async {
        let cwd = cwd();
        let file = cwd.join("Cargo.toml");
        let opts = StartOptions {
            model: Some("sonnet".into()),
            mode: PermissionMode::AutoEdit,
            mcp_servers: vec![McpServerRef {
                name: "bhippi".into(),
                url: "http://127.0.0.1:1234/mcp".into(),
                headers: vec![("Authorization".into(), "Bearer x".into())],
                stdio: None,
            }],
            env: vec![
                ("FAKE_AGENT_ECHO".into(), "hi there".into()),
                ("CLAUDE_CONFIG_DIR".into(), "C:\\profiles\\work".into()),
            ],
            ..StartOptions::new(&cwd)
        };
        let handle = start(&adapter, opts).await;
        handle
            .commands
            .send(SessionCommand::Send(UserInput {
                text: "info".into(),
                files: vec![file],
                ..Default::default()
            }))
            .await
            .expect("send");
        let events = until(&handle, is_turn_end).await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("");
        assert!(text.contains(&format!("cwd={}\n", cwd.display())), "{text}");
        assert!(text.contains("env=hi there\n"), "{text}");
        assert!(text.contains("config_dir=C:\\profiles\\work\n"), "{text}");
        assert!(text.contains("model=sonnet\n"), "{text}");
        assert!(text.contains("mode=acceptEdits\n"), "{text}");
        assert!(text.contains("resume=\n"), "{text}");
        assert!(text.contains("mcp=http:bhippi:http://127.0.0.1:1234/mcp:1\n"), "{text}");
        assert!(text.contains("--permission-prompt-tool=stdio"), "{text}");
        assert!(text.contains("prompt=info\n\nAttached files:\n- "), "{text}");
        assert!(text.ends_with("Cargo.toml"), "{text}");
    })
    .await;
}

/// Only an npm `.cmd` shim, no native binary next to it: the shim itself is
/// run (through `cmd.exe`), and arguments with JSON, quotes, `%`, `&` and `^`
/// reach the CLI unchanged.
#[cfg(windows)]
#[tokio::test]
async fn a_cmd_shim_without_its_native_binary_gets_its_arguments_intact() {
    let dir = std::env::temp_dir().join(format!("bhippi-claude-cmd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let shim = dir.join("claude.cmd");
    std::fs::write(&shim, format!("@\"{}\" claude-stream %*\r\n", fake_agent().display()))
        .expect("write shim");
    let adapter = ClaudeAdapter::with_command(shim.to_string_lossy(), Vec::<String>::new());
    let model = r#"so&n %PATH% "q" ^x|y"#;
    timed(async {
        let install = adapter.detect().await.expect("detected through the shim");
        assert_eq!(install.path, shim);
        let opts = StartOptions {
            model: Some(model.into()),
            mcp_servers: vec![McpServerRef {
                name: "bhippi".into(),
                url: "http://127.0.0.1:1234/mcp".into(),
                headers: vec![("Authorization".into(), "Bearer x".into())],
                stdio: None,
            }],
            ..StartOptions::new(cwd())
        };
        let handle = start(&adapter, opts).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("info"))).await.expect("send");
        let events = until(&handle, is_turn_end).await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("");
        assert!(text.contains(&format!("model={model}\n")), "{text}");
        assert!(text.contains("mcp=http:bhippi:http://127.0.0.1:1234/mcp:1\n"), "{text}");
        let _ = handle.commands.send(SessionCommand::Dispose).await;
    })
    .await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn resume_uses_the_given_session_id() {
    let adapter = adapter();
    timed(async {
        let opts =
            StartOptions { resume_id: Some("old-session".into()), ..StartOptions::new(cwd()) };
        let handle = adapter.start(opts).await.expect("start");
        assert_eq!(
            handle.events.recv().await.expect("ready"),
            AgentEvent::SessionReady { native_session_id: Some("old-session".into()) }
        );
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("resume=old-session\n"), "{text}");
        assert!(text.contains("session=old-session\n"), "{text}");
        assert!(!text.contains("--session-id"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn model_and_mode_change_mid_session() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::SetModel("opus".into())).await.expect("model");
        handle.commands.send(SessionCommand::SetMode(PermissionMode::Plan)).await.expect("mode");
        let events = turn(&handle, "info").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("");
        assert!(text.contains("model=opus\n"), "{text}");
        assert!(text.contains("mode=plan\n"), "{text}");
        handle.commands.send(SessionCommand::SetMode(PermissionMode::Ask)).await.expect("mode");
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("mode=manual\n"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn dispose_and_dropping_the_sender_end_the_process() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Dispose).await.expect("dispose");
        assert!(drain(&handle).await.is_empty());

        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("slow"))).await.expect("send");
        let SessionHandle { commands, events } = handle;
        drop(commands);
        while events.recv().await.is_ok() {}
    })
    .await;
}

#[tokio::test]
async fn detect_and_missing_program() {
    timed(async {
        let install = adapter().detect().await.expect("detected");
        assert_eq!(install.path, fake_agent());
        assert_eq!(
            install.version,
            Some(format!("bhippi-fake-agent {}", env!("CARGO_PKG_VERSION")))
        );

        let missing = ClaudeAdapter::with_command("bhippi-no-such-claude", Vec::<String>::new());
        assert_eq!(missing.id(), "claude");
        assert_eq!(missing.display_name(), "Claude Code");
        assert_eq!(missing.detect().await, None);
        assert_eq!(
            missing.start(StartOptions::new(cwd())).await.err(),
            Some(AdapterError::NotInstalled("Claude Code".into()))
        );
    })
    .await;
}

#[tokio::test]
async fn startup_failures_are_protocol_errors() {
    let exits = ClaudeAdapter::with_command(fake_agent().to_string_lossy(), ["--exit-immediately"]);
    // ACP mode with --silent reads stdin and never answers `initialize`.
    let silent = ClaudeAdapter::with_command(fake_agent().to_string_lossy(), ["--silent"])
        .with_startup_timeout(Duration::from_millis(500));
    timed(async {
        match exits.start(StartOptions::new(cwd())).await {
            Err(AdapterError::Protocol(message)) => {
                assert!(message.contains("exited during startup"), "{message}");
                assert!(message.contains("refusing to start"), "{message}");
            }
            other => panic!("expected a protocol error, got {other:?}"),
        }
        match silent.start(StartOptions::new(cwd())).await {
            Err(AdapterError::Protocol(message)) => {
                assert!(message.contains("no answer to `initialize`"), "{message}");
            }
            other => panic!("expected a protocol error, got {other:?}"),
        }
    })
    .await;
}

// -- models() ---------------------------------------------------------------

/// A fresh log file for `FAKE_AGENT_LOG`, and the env that points at it.
fn agent_log(name: &str) -> (PathBuf, Vec<(String, String)>) {
    let path =
        std::env::temp_dir().join(format!("bhippi-claude-log-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let env = vec![("FAKE_AGENT_LOG".to_owned(), path.to_string_lossy().into_owned())];
    (path, env)
}

#[tokio::test]
async fn models_come_from_initialize_and_no_prompt_is_sent() {
    let (log, env) = agent_log("init");
    let models = timed(adapter().models(&env)).await.expect("models");
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["default", "opus", "fake-haiku-1"]);
    let defaults: Vec<_> = models.iter().filter(|m| m.is_default).map(|m| m.id.as_str()).collect();
    assert_eq!(defaults, ["default"]);
    assert_eq!(models[0].display_name, "Default (recommended)");
    assert_eq!(models[0].description.as_deref(), Some("Fake Opus 9 · Best for everyday tasks"));
    assert_eq!(models[1].reasoning_efforts, ["low", "medium", "high", "xhigh", "max"]);
    assert!(models[2].reasoning_efforts.is_empty());

    let log = std::fs::read_to_string(&log).unwrap_or_default();
    let start = log.lines().find(|l| l.starts_with("start ")).unwrap_or_default();
    assert!(start.contains("--no-session-persistence"), "{start}");
    assert!(start.contains("--input-format stream-json"), "same flags as start: {start}");
    assert!(
        !log.lines().any(|l| l.starts_with("prompt ")),
        "models() must not send a prompt: {log}"
    );
}

#[tokio::test]
async fn models_signed_out_still_lists_what_the_cli_offers() {
    let env = vec![("FAKE_CLAUDE_LOGGED_OUT".to_owned(), "1".to_owned())];
    let models = timed(adapter().models(&env)).await.expect("models");
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["default", "sonnet"]);

    let env = vec![
        ("FAKE_CLAUDE_LOGGED_OUT".to_owned(), "1".to_owned()),
        ("FAKE_CLAUDE_NO_MODELS".to_owned(), "1".to_owned()),
    ];
    assert!(matches!(timed(adapter().models(&env)).await, Err(AdapterError::AuthRequired(_))));
}

#[tokio::test]
async fn models_from_a_missing_or_broken_cli() {
    let missing =
        ClaudeAdapter::with_command("bhippi-surely-not-installed-anywhere", Vec::<String>::new());
    assert!(matches!(timed(missing.models(&[])).await, Err(AdapterError::NotInstalled(_))));
    let broken =
        ClaudeAdapter::with_command(fake_agent().to_string_lossy(), ["--exit-immediately"]);
    assert!(matches!(timed(broken.models(&[])).await, Err(AdapterError::Protocol(_))));
}

#[tokio::test]
async fn reasoning_effort_is_passed_as_the_effort_flag() {
    timed(async {
        let opts =
            StartOptions { reasoning_effort: Some("xhigh".into()), ..StartOptions::new(cwd()) };
        let handle = start(&adapter(), opts).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.contains("effort=xhigh"), "{text}");
        assert!(text.contains("--effort xhigh"), "{text}");
        assert!(!text.contains("--settings"), "{text}");

        // Ultracode over a level, and by itself.
        for (effort, flags) in [
            ("low+ultracode", r#"--settings {"ultracode":true} --effort low"#),
            ("ultracode", "--effort ultracode"),
        ] {
            let opts =
                StartOptions { reasoning_effort: Some(effort.into()), ..StartOptions::new(cwd()) };
            let handle = start(&adapter(), opts).await;
            let text = done_texts(&turn(&handle, "info").await).join("\n");
            assert!(text.contains(flags), "{text}");
        }

        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "effort="), "no flag without an effort: {text}");
        assert!(!text.contains("--effort"), "{text}");
    })
    .await;
}

/// A turn whose message carries its recorded id (Claude's `uuid`).
async fn turn_with_id(handle: &SessionHandle, text: &str, id: &str) -> Vec<AgentEvent> {
    let input = UserInput { id: Some(id.to_owned()), ..UserInput::text(text) };
    handle.commands.send(SessionCommand::Send(input)).await.expect("send");
    until(handle, is_turn_end).await
}

async fn rewind(handle: &SessionHandle, id: &str) -> Option<String> {
    let command = SessionCommand::RewindConversation { message_id: id.to_owned() };
    handle.commands.send(command).await.expect("send");
    let events = until(handle, |e| matches!(e, AgentEvent::ConversationRewound { .. })).await;
    match events.last() {
        Some(AgentEvent::ConversationRewound { message_id, error }) => {
            assert_eq!(message_id, id);
            error.clone()
        }
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn the_conversation_rewinds_to_before_a_message_by_its_id() {
    timed(async {
        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        turn_with_id(&handle, "first words", "u-1").await;
        turn_with_id(&handle, "second words", "u-2").await;
        assert_eq!(rewind(&handle, "u-2").await, None);
        let text = done_texts(&turn_with_id(&handle, "history please", "u-3").await).join("");
        assert_eq!(text, "history=first words|history please");
        // An id Claude never saw is refused, and the core falls back.
        assert!(rewind(&handle, "nope").await.is_some());
    })
    .await;
}

#[tokio::test]
async fn a_rewind_is_refused_while_a_turn_runs() {
    timed(async {
        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("slow"))).await.expect("send");
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        assert!(rewind(&handle, "u-1").await.is_some());
        handle.commands.send(SessionCommand::Interrupt).await.expect("send");
        until(&handle, is_turn_end).await;
    })
    .await;
}

#[tokio::test]
async fn a_forked_session_copies_the_original_under_a_new_id() {
    timed(async {
        let opts =
            StartOptions { fork_from: Some("original-1".into()), ..StartOptions::new(cwd()) };
        let handle = start(&adapter(), opts).await;
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("--resume original-1 --fork-session --session-id"), "{text}");
        let session = text.lines().find_map(|l| l.strip_prefix("session=")).unwrap_or_default();
        assert!(!session.is_empty() && session != "original-1", "{text}");
    })
    .await;
}
