//! `CodexAdapter` against `bhippi-fake-agent codex-app-server`, which emulates
//! `codex app-server` (JSON-RPC over stdio) as its 0.172.0 schema describes.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use bhippi_adapters::CodexAdapter;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason,
    FileChange, McpServerRef, PermissionMode, PlanItemStatus, QuestionAnswer, SessionCommand,
    SessionHandle, StartOptions, ToolKind, UserInput,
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

fn adapter() -> CodexAdapter {
    CodexAdapter::with_command(fake_agent().to_string_lossy(), ["codex-app-server"])
}

fn cwd() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-codex-fake-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

async fn timed<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_TIMEOUT, future).await.expect("test timed out")
}

async fn start(adapter: &CodexAdapter, opts: StartOptions) -> SessionHandle {
    let handle = adapter.start(opts).await.expect("start the fake codex");
    match handle.events.recv().await {
        Ok(AgentEvent::SessionReady { .. }) => handle,
        other => panic!("expected SessionReady first, got {other:?}"),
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
async fn account_status_reads_the_account_and_sign_out_runs_logout() {
    let adapter = adapter();
    timed(async {
        let report = adapter.account_status(&[]).await.expect("status");
        assert_eq!(report.logged_in, Some(true));
        let identity = report.identity.expect("identity");
        assert_eq!(identity.email.as_deref(), Some("fake@example.com"));
        assert_eq!(identity.plan.as_deref(), Some("Plus"));
        let env = vec![("FAKE_CODEX_LOGGED_OUT".to_owned(), "1".to_owned())];
        let report = adapter.account_status(&env).await.expect("status");
        assert_eq!((report.logged_in, report.identity), (Some(false), None));
        adapter.sign_out(&[]).await.expect("logout");
    })
    .await;
}

#[tokio::test]
async fn happy_path_streams_reasoning_and_text() {
    let adapter = adapter();
    timed(async {
        let handle = adapter.start(StartOptions::new(cwd())).await.expect("start");
        assert_eq!(
            handle.events.recv().await.expect("ready"),
            AgentEvent::SessionReady { native_session_id: Some("fake-thread-1".into()) }
        );
        let events = turn(&handle, "hello").await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));

        let deltas = deltas(&events);
        assert_eq!(deltas.len(), 4, "{deltas:?}");
        assert!(deltas.iter().all(|(id, _)| id == "msg-1"));
        let streamed: String = deltas.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(streamed, "Hello from the **fake** codex (turn 1).\n\n- one\n- two\n");
        let done = position(&events, |e| matches!(e, AgentEvent::MessageDone { .. }));
        assert_eq!(
            events[done],
            AgentEvent::MessageDone { message_id: "msg-1".into(), text: streamed }
        );

        let thinking: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ThinkingDelta { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(thinking, ["Thinking about turn 1."]);
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::Usage { .. })), "none invented");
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
        assert_eq!(second.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(second.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn command_executions_stream_their_output() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "run a command").await;
        let start = position(&events, |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "call-ok"));
        assert_eq!(
            events[start],
            AgentEvent::ToolStart {
                tool_call_id: "call-ok".into(),
                kind: ToolKind::Bash,
                title: "dir /b".into(),
                input: Some("dir /b".into()),
            }
        );
        let updates: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolUpdate { tool_call_id, output } if tool_call_id == "call-ok" => {
                    Some(output.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(updates, ["a.txt\r\n", "a.txt\r\nb.txt\r\n"]);
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "call-ok".into(),
            ok: true,
            output: Some("a.txt\r\nb.txt\r\n".into()),
        }));
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "call-bad".into(),
            ok: false,
            output: Some("error: 1 failed\r\n".into()),
        }));
        assert_eq!(done_texts(&events), ["Listed the files."]);
    })
    .await;
}

#[tokio::test]
async fn mcp_calls_and_web_searches() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "lookup").await;
        assert!(events.contains(&AgentEvent::ToolStart {
            tool_call_id: "mcp-1".into(),
            kind: ToolKind::Mcp,
            title: "bhippi: open".into(),
            input: Some(r#"{"path":"README.md"}"#.into()),
        }));
        assert!(events.contains(&AgentEvent::ToolUpdate {
            tool_call_id: "mcp-1".into(),
            output: "opening".into()
        }));
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "mcp-1".into(),
            ok: true,
            output: Some("opened README.md".into()),
        }));
        assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolStart { tool_call_id, kind: ToolKind::Web, .. } if tool_call_id == "ws-1")));
        assert!(events.contains(&AgentEvent::ToolEnd { tool_call_id: "ws-1".into(), ok: true, output: None }));
    })
    .await;
}

#[tokio::test]
async fn plan_updates() {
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
async fn usage_is_reported_once_per_turn() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "usage").await;
        let usage: Vec<_> =
            events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).collect();
        assert_eq!(
            usage,
            [&AgentEvent::Usage {
                input_tokens: Some(1500),
                output_tokens: Some(80),
                cache_tokens: Some(1000),
                cost_usd: None,
                context_used: Some(1330),
                context_limit: Some(272_000),
            }]
        );
        let usage_at = position(&events, |e| matches!(e, AgentEvent::Usage { .. }));
        assert_eq!(usage_at, events.len() - 2, "Usage comes right before Status(Idle)");
    })
    .await;
}

/// Runs the command-approval scenario up to the request; returns its id.
async fn ask_permission(handle: &SessionHandle) -> String {
    handle
        .commands
        .send(SessionCommand::Send(UserInput::text("permission please")))
        .await
        .expect("send");
    let events = until(handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
    let Some(AgentEvent::ApprovalRequest { approval_id, tool_call_id, kind, title, detail }) =
        events.last()
    else {
        unreachable!()
    };
    assert_eq!(tool_call_id.as_deref(), Some("call-perm"));
    assert_eq!(*kind, ToolKind::Bash);
    assert_eq!(title, "Set-Content README.md new");
    assert_eq!(detail.as_deref(), Some("Write README.md outside the sandbox?"));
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

#[tokio::test]
async fn user_input_request_round_trip() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let send = SessionCommand::Send(UserInput::text("question please"));
        handle.commands.send(send).await.expect("send");
        let events = until(&handle, |e| matches!(e, AgentEvent::Question { .. })).await;
        let Some(AgentEvent::Question { question_id, tool_call_id, questions }) = events.last()
        else {
            unreachable!()
        };
        assert_eq!(tool_call_id.as_deref(), Some("ask-1"));
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].id, "lib");
        assert!(questions[0].allow_other && !questions[0].multi_select);
        assert!(questions[1].options.is_empty() && questions[1].allow_other);
        assert_eq!(handle.events.recv().await.expect("status"), status(ChatStatus::Waiting));
        let answers = vec![
            QuestionAnswer { selected: vec!["time".into()], other: None },
            QuestionAnswer { selected: vec![], other: Some("bhippi-dates".into()) },
        ];
        let answer =
            SessionCommand::Answer { question_id: question_id.clone(), answers: Some(answers) };
        handle.commands.send(answer).await.expect("answer");
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        let text = done_texts(&events).join("");
        assert_eq!(
            text,
            r#"answers={"lib":{"answers":["time"]},"name":{"answers":["bhippi-dates"]}}"#
        );
    })
    .await;
}

#[tokio::test]
async fn attached_images_go_as_local_images() {
    let adapter = adapter();
    timed(async {
        let small = png_file("codex-small", 8, 6);
        let big = png_file("codex-big", 2400, 100);
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let input = UserInput {
            text: "info".into(),
            files: vec![small.clone(), big.clone(), cwd().join("Cargo.toml")],
            ..Default::default()
        };
        handle.commands.send(SessionCommand::Send(input)).await.expect("send");
        let text = done_texts(&until(&handle, is_turn_end).await).join("");
        let images = text.lines().find_map(|l| l.strip_prefix("images=")).unwrap_or_default();
        let paths: Vec<&str> = images.split(',').collect();
        assert_eq!(paths.len(), 2, "{text}");
        assert_eq!(PathBuf::from(paths[0]), small);
        // The too-wide image is sent as a smaller copy.
        assert_ne!(PathBuf::from(paths[1]), big);
        let (w, h) = image::image_dimensions(paths[1]).expect("copy");
        assert!(w == 2000 && (83..=84).contains(&h), "{w}x{h}");
        assert!(text.contains("Attached files:") && text.contains("Cargo.toml"), "{text}");
    })
    .await;
}

async fn approve(handle: &SessionHandle, approval_id: String, decision: ApprovalDecision) {
    handle.commands.send(SessionCommand::Approve { approval_id, decision }).await.expect("approve");
}

#[tokio::test]
async fn command_approval_allow_once_and_always() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        for (decision, reply) in [
            (ApprovalDecision::AllowOnce, "Permission granted (accept)."),
            (ApprovalDecision::AllowAlways, "Permission granted (acceptForSession)."),
        ] {
            let approval_id = ask_permission(&handle).await;
            approve(&handle, approval_id, decision).await;
            let events = until(&handle, is_turn_end).await;
            assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
            assert!(events.contains(&AgentEvent::ToolEnd {
                tool_call_id: "call-perm".into(),
                ok: true,
                output: Some("done\r\n".into()),
            }));
            assert_eq!(done_texts(&events), [reply]);
            assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        }
    })
    .await;
}

#[tokio::test]
async fn command_approval_deny() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let approval_id = ask_permission(&handle).await;
        approve(&handle, "nope".into(), ApprovalDecision::AllowOnce).await; // ignored
        approve(&handle, approval_id, ApprovalDecision::Deny).await;
        let events = until(&handle, is_turn_end).await;
        assert!(events.iter().any(|e| matches!(
            e,
            AgentEvent::ToolEnd { tool_call_id, ok: false, .. } if tool_call_id == "call-perm"
        )));
        assert_eq!(done_texts(&events), ["Permission denied."]);
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn file_change_approval_deny_then_allow() {
    let adapter = adapter();
    let dir = scratch_dir("edit");
    timed(async {
        let handle = start(&adapter, StartOptions::new(&dir)).await;
        let file = dir.join("hello.txt");
        for (decision, reply) in [
            (ApprovalDecision::Deny, "The edit was declined."),
            (ApprovalDecision::AllowOnce, "Created hello.txt (accept)."),
        ] {
            handle.commands.send(SessionCommand::Send(UserInput::text("edit"))).await.expect("send");
            let events = until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
            assert!(events.iter().any(|e| matches!(
                e,
                AgentEvent::ToolStart { tool_call_id, kind: ToolKind::Edit, title, .. }
                    if tool_call_id == "patch-1" && title.starts_with("Create ") && title.ends_with("hello.txt")
            )));
            let Some(AgentEvent::ApprovalRequest { approval_id, kind, title, detail, .. }) =
                events.last()
            else {
                unreachable!()
            };
            assert_eq!(*kind, ToolKind::Edit);
            assert!(title.ends_with("hello.txt"), "{title}");
            assert!(detail.as_deref().is_some_and(|d| d.contains("+hi")), "{detail:?}");
            assert!(!file.exists(), "written before approval");
            approve(&handle, approval_id.clone(), decision).await;
            let events = until(&handle, is_turn_end).await;
            assert_eq!(done_texts(&events), [reply]);
            let changed = events.iter().any(|e| matches!(
                e,
                AgentEvent::FileChanged { path, change: FileChange::Created } if path.ends_with("hello.txt")
            ));
            assert_eq!(changed, decision != ApprovalDecision::Deny);
            assert_eq!(file.exists(), decision != ApprovalDecision::Deny);
        }
    })
    .await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn full_auto_never_asks() {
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
async fn refused_steer_is_acknowledged_once_when_the_next_turn_starts() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("slow"))).await.unwrap();
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        handle
            .commands
            .send(SessionCommand::Steer {
                input: UserInput::text("follow up"),
                message_id: "follow".into(),
                now: false,
            })
            .await
            .unwrap();
        let first = until(&handle, is_turn_end).await;
        let second = until(&handle, is_turn_end).await;
        assert!(errors(&second).is_empty());
        assert_eq!(done_texts(&second).len(), 1);
        assert_eq!(
            first
                .iter()
                .chain(&second)
                .filter(
                    |e| matches!(e,AgentEvent::MessageRead {message_id} if message_id=="follow")
                )
                .count(),
            1
        );
    })
    .await;
}

#[tokio::test]
async fn redundant_interrupt_before_completion_is_quiet() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("stop-race"))).await.unwrap();
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        handle.commands.send(SessionCommand::Interrupt).await.unwrap();
        let events = until(&handle, is_turn_end).await;
        assert!(errors(&events).is_empty());
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        assert_eq!(done_texts(&turn(&handle, "next").await).len(), 1);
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
        assert!(errors(&next).is_empty(), "{next:?}");
    })
    .await;
}

#[tokio::test]
async fn interrupt_while_waiting_for_approval() {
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
        assert!(errors(&next).is_empty(), "{next:?}");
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
async fn garbage_lines_and_unknown_requests_are_tolerated() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "garbage please").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let texts = done_texts(&events);
        assert!(texts[0].starts_with("Hello from the **fake** codex"), "{texts:?}");
        assert_eq!(texts[1], "unknown request answered with error -32601");
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn unauthorized_turn_reports_auth_expired() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "auth").await;
        let errors = errors(&events);
        assert_eq!(errors.len(), 1, "{events:?}");
        assert!(!errors[0].1);
        assert!(errors[0].0.contains("401 Unauthorized"), "{errors:?}");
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
        assert_eq!(errors.len(), 1, "the retried error is not reported: {errors:?}");
        assert!(errors[0].0.contains("usage limit"), "{errors:?}");
        assert!(events.contains(&AgentEvent::AccountExhausted {
            reason: ExhaustedReason::UsageLimit,
            resets_at: Some(1_767_225_600)
        }));
        assert_eq!(events.last(), Some(&status(ChatStatus::Error)));
    })
    .await;
}

#[tokio::test]
async fn not_signed_in_at_start_is_auth_required() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions {
            env: vec![("FAKE_CODEX_LOGGED_OUT".into(), "1".into())],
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
async fn start_options_reach_the_server() {
    let adapter = adapter();
    timed(async {
        let cwd = cwd();
        let file = cwd.join("Cargo.toml");
        let opts = StartOptions {
            model: Some("gpt-5".into()),
            mode: PermissionMode::AutoEdit,
            mcp_servers: vec![McpServerRef {
                name: "bhippi".into(),
                url: "http://127.0.0.1:1234/mcp".into(),
                headers: vec![("Authorization".into(), "Bearer x".into())],
                stdio: None,
            }],
            env: vec![
                ("FAKE_AGENT_ECHO".into(), "hi there".into()),
                ("CODEX_HOME".into(), "C:\\profiles\\work".into()),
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
        assert!(text.contains(&format!("process_cwd={}\n", cwd.display())), "{text}");
        assert!(text.contains("env=hi there\n"), "{text}");
        assert!(text.contains("codex_home=C:\\profiles\\work\n"), "{text}");
        assert!(text.contains("model=gpt-5\n"), "{text}");
        assert!(text.contains("approval=on-request\n"), "{text}");
        assert!(text.contains("sandbox=workspace-write\n"), "{text}");
        assert!(text.contains("resume=\n"), "{text}");
        assert!(text.contains("mcp=bhippi:http://127.0.0.1:1234/mcp:1\n"), "{text}");
        // A chat compacts itself at the limit (ui-fixes-plan U24.4; 120k since U24.5).
        let limit = bhippi_protocol::AUTO_COMPACT_TOKENS;
        let args = format!("args=app-server -c model_auto_compact_token_limit={limit}\n");
        assert!(text.contains(&args), "{text}");
        assert!(text.contains("prompt=info\n\nAttached files:\n- "), "{text}");
        assert!(text.ends_with("Cargo.toml"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn resume_uses_the_given_thread() {
    let adapter = adapter();
    timed(async {
        let opts =
            StartOptions { resume_id: Some("old-thread".into()), ..StartOptions::new(cwd()) };
        let handle = adapter.start(opts).await.expect("start");
        assert_eq!(
            handle.events.recv().await.expect("ready"),
            AgentEvent::SessionReady { native_session_id: Some("old-thread".into()) }
        );
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("resume=old-thread\n"), "{text}");
        assert!(text.contains("thread=old-thread\n"), "{text}");

        let missing =
            StartOptions { resume_id: Some("missing".into()), ..StartOptions::new(cwd()) };
        match adapter.start(missing).await {
            Err(AdapterError::Protocol(message)) => {
                assert!(message.contains("thread/resume"), "{message}");
                assert!(message.contains("no rollout found"), "{message}");
            }
            other => panic!("expected a protocol error, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn model_and_mode_apply_to_the_next_turn() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("approval=untrusted\n"), "{text}");
        handle.commands.send(SessionCommand::SetModel("o3".into())).await.expect("model");
        handle.commands.send(SessionCommand::SetMode(PermissionMode::Plan)).await.expect("mode");
        let events = turn(&handle, "info").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("");
        assert!(text.contains("model=o3\n"), "{text}");
        assert!(text.contains("approval=on-request\n"), "{text}");
        assert!(text.contains("sandbox=readOnly\n"), "{text}");
        handle
            .commands
            .send(SessionCommand::SetMode(PermissionMode::FullAuto))
            .await
            .expect("mode");
        let text = done_texts(&turn(&handle, "info").await).join("");
        assert!(text.contains("approval=never\n"), "{text}");
        assert!(text.contains("sandbox=dangerFullAccess\n"), "{text}");
        assert!(text.contains("model=o3\n"), "the model override stays: {text}");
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

        let missing = CodexAdapter::with_command("bhippi-no-such-codex", Vec::<String>::new());
        assert_eq!(missing.id(), "codex");
        assert_eq!(missing.display_name(), "Codex");
        assert_eq!(missing.detect().await, None);
        assert_eq!(
            missing.start(StartOptions::new(cwd())).await.err(),
            Some(AdapterError::NotInstalled("Codex".into()))
        );
    })
    .await;
}

#[tokio::test]
async fn startup_failures_are_protocol_errors() {
    let exits = CodexAdapter::with_command(fake_agent().to_string_lossy(), ["--exit-immediately"]);
    // ACP mode with --silent reads stdin and never answers `initialize`.
    let silent = CodexAdapter::with_command(fake_agent().to_string_lossy(), ["--silent"])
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
    let path = std::env::temp_dir().join(format!("bhippi-codex-log-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let env = vec![("FAKE_AGENT_LOG".to_owned(), path.to_string_lossy().into_owned())];
    (path, env)
}

#[tokio::test]
async fn models_lists_every_page_and_starts_no_thread_or_turn() {
    let (log, env) = agent_log("pages");
    let models = timed(adapter().models(&env)).await.expect("models");
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fake-codex", "fake-codex-mini", "fake-codex-max"], "hidden one excluded");
    assert_eq!(models.iter().filter(|m| m.is_default).count(), 1);
    assert!(models[0].is_default);
    assert_eq!(models[0].display_name, "Fake Codex");
    assert_eq!(models[0].description.as_deref(), Some("Fake Codex, a fake model."));
    assert_eq!(models[0].reasoning_efforts, ["low", "medium", "high"]);
    assert_eq!(models[2].reasoning_efforts, ["high", "xhigh"]);

    let log = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(log.lines().any(|l| l == "start codex-app-server app-server"), "{log}");
    assert!(
        !log.lines().any(|l| l.starts_with("prompt ")),
        "models() must not start a thread or a turn: {log}"
    );
}

#[tokio::test]
async fn models_are_listed_while_signed_out() {
    let env = vec![("FAKE_CODEX_LOGGED_OUT".to_owned(), "1".to_owned())];
    let models = timed(adapter().models(&env)).await.expect("models");
    assert_eq!(models.len(), 3);
}

#[tokio::test]
async fn models_refused_for_auth_is_auth_required() {
    let env = vec![("FAKE_CODEX_MODELS_REFUSED".to_owned(), "1".to_owned())];
    match timed(adapter().models(&env)).await {
        Err(AdapterError::AuthRequired(message)) => assert!(message.contains("model/list")),
        other => panic!("expected AuthRequired, got {other:?}"),
    }
}

#[tokio::test]
async fn models_from_a_missing_or_broken_cli() {
    let missing =
        CodexAdapter::with_command("bhippi-surely-not-installed-anywhere", Vec::<String>::new());
    assert!(matches!(timed(missing.models(&[])).await, Err(AdapterError::NotInstalled(_))));
    let broken = CodexAdapter::with_command(fake_agent().to_string_lossy(), ["--exit-immediately"]);
    assert!(matches!(timed(broken.models(&[])).await, Err(AdapterError::Protocol(_))));
}

#[tokio::test]
async fn reasoning_effort_is_sent_with_every_turn() {
    timed(async {
        let opts =
            StartOptions { reasoning_effort: Some("high".into()), ..StartOptions::new(cwd()) };
        let handle = start(&adapter(), opts).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "effort=high"), "{text}");
        // Still set on the next turn.
        let text = done_texts(&turn(&handle, "info again").await).join("\n");
        assert!(text.lines().any(|l| l == "effort=high"), "{text}");

        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "effort="), "no effort unless asked: {text}");
    })
    .await;
}

#[tokio::test]
async fn stop_keeps_a_message_sent_before_the_turn_was_known() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let steer = SessionCommand::Steer {
            input: UserInput::text("info please"),
            message_id: "m-2".into(),
            now: false,
        };
        // All at once: the turn has no id yet.
        for command in
            [SessionCommand::Send(UserInput::text("slow")), steer, SessionCommand::Interrupt]
        {
            handle.commands.send(command).await.expect("send");
        }
        until(
            &handle,
            |e| matches!(e, AgentEvent::MessageRead { message_id } if message_id == "m-2"),
        )
        .await;
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.last(), Some(&AgentEvent::Status { status: ChatStatus::Idle }));
        assert!(
            events.iter().any(|e| matches!(e, AgentEvent::MessageDone { text, .. }
                if text.contains("info please"))),
            "{events:?}"
        );
    })
    .await;
}
