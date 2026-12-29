//! `AcpAdapter` against the real `bhippi-fake-agent` binary over stdio.
//!
//! The fake agent is built once per test run with `cargo build -p
//! bhippi-fake-agent`; its path comes from cargo's JSON messages, so this
//! works with any target dir and on any OS.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use bhippi_adapters::{AcpAdapter, AcpAgentConfig};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason,
    FileChange, McpServerRef, PermissionMode, PlanItemStatus, SessionCommand, SessionHandle,
    StartOptions, ToolKind, UserInput,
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

fn config(args: &[&str]) -> AcpAgentConfig {
    AcpAgentConfig::new("fake", "Fake Agent", fake_agent().to_string_lossy(), args.iter().copied())
}

fn adapter() -> AcpAdapter {
    AcpAdapter::new(config(&[]))
}

fn cwd() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

async fn timed<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_TIMEOUT, future).await.expect("test timed out")
}

async fn start(adapter: &AcpAdapter, opts: StartOptions) -> SessionHandle {
    let handle = adapter.start(opts).await.expect("start the fake agent");
    match handle.events.recv().await {
        Ok(AgentEvent::SessionReady { .. }) => handle,
        other => panic!("expected SessionReady first, got {other:?}"),
    }
}

/// Events up to and including the first one matching `stop`.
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

/// Sends a prompt and returns the turn's events, ending with `Status(Idle | Error)`.
async fn turn(handle: &SessionHandle, text: &str) -> Vec<AgentEvent> {
    handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.expect("send");
    until(handle, is_turn_end).await
}

/// Every event until the adapter closes the channel.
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
async fn happy_path_streams_and_message_done_equals_the_deltas() {
    let adapter = adapter();
    timed(async {
        let handle = adapter.start(StartOptions::new(cwd())).await.expect("start");
        assert_eq!(
            handle.events.recv().await.expect("ready"),
            AgentEvent::SessionReady { native_session_id: Some("fake-session-1".into()) }
        );
        let events = turn(&handle, "hello").await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));

        let deltas = deltas(&events);
        assert!(deltas.len() >= 4, "expected several chunks: {deltas:?}");
        let message_id = deltas[0].0.clone();
        assert!(deltas.iter().all(|(id, _)| *id == message_id));
        let streamed: String = deltas.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(streamed, "Hello from the **fake** agent (turn 1).\n\n- one\n- two\n");

        let done = position(&events, |e| matches!(e, AgentEvent::MessageDone { .. }));
        assert_eq!(
            events[done],
            AgentEvent::MessageDone { message_id: message_id.clone(), text: streamed }
        );
        let last_delta =
            events.iter().rposition(|e| matches!(e, AgentEvent::MessageDelta { .. })).unwrap_or(0);
        assert!(done > last_delta, "MessageDone must follow the deltas");

        let thinking: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ThinkingDelta { message_id: id, text } => Some((id, text)),
                _ => None,
            })
            .collect();
        assert_eq!(thinking.len(), 1);
        assert_eq!(thinking[0].1, "Thinking about turn 1.");
        assert_ne!(*thinking[0].0, message_id);
        assert!(errors(&events).is_empty());
    })
    .await;
}

#[tokio::test]
async fn two_turns_in_one_session() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let first = turn(&handle, "hello").await;
        let second = turn(&handle, "hello again").await;
        assert!(done_texts(&first)[0].contains("(turn 1)"));
        assert!(done_texts(&second)[0].contains("(turn 2)"));
        assert_ne!(deltas(&first)[0].0, deltas(&second)[0].0, "each message gets its own id");
        assert_eq!(second.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn sends_during_a_turn_are_queued() {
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
    })
    .await;
}

#[tokio::test]
async fn tool_calls_map_to_start_update_end() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "use a tool").await;

        let start = position(&events, |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "call_1"));
        let AgentEvent::ToolStart { kind, title, input, .. } = &events[start] else { unreachable!() };
        assert_eq!(*kind, ToolKind::Read);
        assert_eq!(title, "Read README.md");
        assert!(input.as_deref().is_some_and(|i| i.contains("README.md")), "{input:?}");

        let update = position(&events, |e| matches!(e, AgentEvent::ToolUpdate { tool_call_id, .. } if tool_call_id == "call_1"));
        assert_eq!(
            events[update],
            AgentEvent::ToolUpdate { tool_call_id: "call_1".into(), output: "# Readme".into() }
        );
        let end = position(&events, |e| matches!(e, AgentEvent::ToolEnd { tool_call_id, .. } if tool_call_id == "call_1"));
        assert_eq!(
            events[end],
            AgentEvent::ToolEnd {
                tool_call_id: "call_1".into(),
                ok: true,
                output: Some("# Readme\nhello".into())
            }
        );
        assert!(start < update && update < end);

        let bash = position(&events, |e| matches!(e, AgentEvent::ToolStart { tool_call_id, .. } if tool_call_id == "call_2"));
        assert!(matches!(&events[bash], AgentEvent::ToolStart { kind: ToolKind::Bash, .. }));
        let failed = position(&events, |e| matches!(e, AgentEvent::ToolEnd { tool_call_id, .. } if tool_call_id == "call_2"));
        let AgentEvent::ToolEnd { ok, output, .. } = &events[failed] else { unreachable!() };
        assert!(!ok);
        assert!(output.as_deref().is_some_and(|o| o.contains("exitCode")), "{output:?}");

        assert_eq!(done_texts(&events), ["The file has a title."]);
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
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

/// Runs the permission scenario up to the approval request; returns its id.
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
    assert_eq!(tool_call_id.as_deref(), Some("perm_1"));
    assert_eq!(*kind, ToolKind::Edit);
    assert_eq!(title, "Edit README.md");
    assert_eq!(*detail, None);
    assert_eq!(handle.events.recv().await.expect("status"), status(ChatStatus::Waiting));
    approval_id.clone()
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
            (ApprovalDecision::AllowOnce, "Permission granted (allow)."),
            (ApprovalDecision::AllowAlways, "Permission granted (always)."),
        ] {
            let approval_id = ask_permission(&handle).await;
            approve(&handle, approval_id, decision).await;
            let events = until(&handle, is_turn_end).await;
            assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
            assert!(events.contains(&AgentEvent::ToolEnd {
                tool_call_id: "perm_1".into(),
                ok: true,
                output: Some(format!(
                    "--- {0}/README.md\n+++ {0}/README.md\n-old\n+new",
                    cwd().display()
                )),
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

#[tokio::test]
async fn permission_deny() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let approval_id = ask_permission(&handle).await;
        // Unknown approval ids are ignored.
        approve(&handle, "nope".into(), ApprovalDecision::AllowOnce).await;
        approve(&handle, approval_id, ApprovalDecision::Deny).await;
        let events = until(&handle, is_turn_end).await;
        assert!(events.contains(&AgentEvent::ToolEnd {
            tool_call_id: "perm_1".into(),
            ok: false,
            output: None
        }));
        assert_eq!(done_texts(&events), ["Permission denied."]);
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn full_auto_mode_answers_permission_requests_itself() {
    let adapter = adapter();
    timed(async {
        let opts = StartOptions { mode: PermissionMode::FullAuto, ..StartOptions::new(cwd()) };
        let handle = start(&adapter, opts).await;
        let events = turn(&handle, "permission please").await;
        assert!(!events.iter().any(|e| matches!(e, AgentEvent::ApprovalRequest { .. })));
        assert_eq!(done_texts(&events), ["Permission granted (allow)."]);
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
        assert!(!partial[0].contains("tick 39"), "the turn was not cancelled: {partial:?}");

        let next = turn(&handle, "hello").await;
        assert!(done_texts(&next)[0].contains("(turn 2)"));
        assert_eq!(next.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

/// A message sent while the agent works: the running step stops, the agent
/// gets the message with a note to carry on, and the chat never goes idle
/// in between.
#[tokio::test]
async fn a_message_sent_mid_turn_is_read_and_the_work_goes_on() {
    let adapter = adapter();
    assert!(adapter.capabilities().steer);
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("go slow"))).await.expect("send");
        until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
        let steer = SessionCommand::Steer {
            input: UserInput::text("also say hello"),
            message_id: "u2".into(),
            now: false,
        };
        handle.commands.send(steer).await.expect("steer");
        let events = until(&handle, is_turn_end).await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let read = position(
            &events,
            |e| matches!(e, AgentEvent::MessageRead { message_id } if message_id == "u2"),
        );
        // Idle only once, at the very end.
        let idle = position(&events, |e| *e == status(ChatStatus::Idle));
        assert_eq!(idle, events.len() - 1, "{events:?}");
        assert!(read < idle);
        let texts = done_texts(&events);
        assert!(!texts[0].contains("tick 39"), "the step was not stopped: {texts:?}");
        assert!(texts.last().is_some_and(|t| t.contains("(turn 2)")), "{texts:?}");
    })
    .await;
}

/// "Send now" on a waiting message is an interrupt: the message still goes.
#[tokio::test]
async fn send_now_on_a_waiting_message_delivers_it() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle
            .commands
            .send(SessionCommand::Send(UserInput::text("ask permission")))
            .await
            .expect("send");
        until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. })).await;
        // A tool is open (it waits for the user), so the message waits.
        let steer = SessionCommand::Steer {
            input: UserInput::text("never mind, say hello"),
            message_id: "u2".into(),
            now: false,
        };
        handle.commands.send(steer).await.expect("steer");
        handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
        let events = until(&handle, is_turn_end).await;
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AgentEvent::MessageRead { message_id } if message_id == "u2")),
            "{events:?}"
        );
        assert!(done_texts(&events).last().is_some_and(|t| t.contains("(turn 2)")), "{events:?}");
    })
    .await;
}

#[tokio::test]
async fn interrupt_while_waiting_for_permission_cancels_it() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let approval_id = ask_permission(&handle).await;
        handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
        let events = until(&handle, is_turn_end).await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
        assert!(done_texts(&events).is_empty());
        // Answering after the cancel is a no-op.
        approve(&handle, approval_id, ApprovalDecision::AllowOnce).await;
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
        assert!(done_texts(&events)[0].starts_with("Hello from the **fake** agent"));
        assert_eq!(events.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn auth_error_reports_account_exhausted_and_the_session_survives() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "auth").await;
        let errors = errors(&events);
        assert_eq!(errors.len(), 1);
        assert!(!errors[0].1);
        assert!(errors[0].0.contains("Authentication required"), "{errors:?}");
        assert!(events.contains(&AgentEvent::AccountExhausted {
            reason: ExhaustedReason::AuthExpired,
            resets_at: None
        }));
        assert_eq!(events.last(), Some(&status(ChatStatus::Error)));

        let next = turn(&handle, "hello").await;
        assert_eq!(next.last(), Some(&status(ChatStatus::Idle)));
    })
    .await;
}

#[tokio::test]
async fn usage_is_reported_when_the_agent_sends_it() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        let events = turn(&handle, "usage").await;
        let usage: Vec<_> =
            events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).collect();
        assert_eq!(
            usage,
            [
                &AgentEvent::Usage {
                    input_tokens: None,
                    output_tokens: None,
                    cache_tokens: None,
                    cost_usd: Some(0.25),
                    context_used: Some(1200),
                    context_limit: Some(200_000),
                },
                &AgentEvent::Usage {
                    input_tokens: Some(100),
                    output_tokens: Some(50),
                    cache_tokens: Some(20),
                    cost_usd: None,
                    context_used: None,
                    context_limit: None,
                },
            ]
        );
        // The default reply carries no usage, and none is invented.
        let plain = turn(&handle, "hello").await;
        assert!(!plain.iter().any(|e| matches!(e, AgentEvent::Usage { .. })));
    })
    .await;
}

#[tokio::test]
async fn start_options_reach_the_agent() {
    let adapter = adapter();
    timed(async {
        let cwd = cwd();
        let file = cwd.join("Cargo.toml");
        let opts = StartOptions {
            model: Some("fake-large".into()),
            mode: PermissionMode::AutoEdit,
            mcp_servers: vec![McpServerRef {
                name: "bhippi".into(),
                url: "http://127.0.0.1:1234/mcp".into(),
                headers: vec![("Authorization".into(), "Bearer x".into())],
                stdio: None,
            }],
            env: vec![("FAKE_AGENT_ECHO".into(), "hi there".into())],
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
        let cwd_text = cwd.display().to_string();
        assert!(text.contains(&format!("session_cwd={cwd_text}\n")), "{text}");
        assert!(text.contains(&format!("process_cwd={cwd_text}\n")), "{text}");
        assert!(text.contains("env=hi there\n"), "{text}");
        assert!(text.contains("mcp=http:bhippi:http://127.0.0.1:1234/mcp:1\n"), "{text}");
        assert!(text.contains("mode=acceptEdits\n"), "{text}");
        assert!(text.contains("model=fake-large\n"), "{text}");
        assert!(text.contains("files=file:///"), "{text}");
        assert!(text.contains("Cargo.toml\nimages="), "{text}");
    })
    .await;
}

#[tokio::test]
async fn images_go_inline_only_when_the_agent_takes_them() {
    let adapter = adapter();
    timed(async {
        let dir = std::env::temp_dir().join(format!("bhippi-acp-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let png = dir.join("shot.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([1, 2, 3])).save(&png).expect("png");
        for (env, inline) in
            [(vec![], true), (vec![("FAKE_ACP_NO_IMAGES".into(), "1".into())], false)]
        {
            let opts = StartOptions { env, ..StartOptions::new(cwd()) };
            let handle = start(&adapter, opts).await;
            let input =
                UserInput { text: "info".into(), files: vec![png.clone()], ..Default::default() };
            handle.commands.send(SessionCommand::Send(input)).await.expect("send");
            let text = done_texts(&until(&handle, is_turn_end).await).join("");
            let images = text.lines().find_map(|l| l.strip_prefix("images=")).unwrap_or_default();
            let files = text.lines().find_map(|l| l.strip_prefix("files=")).unwrap_or_default();
            if inline {
                assert!(images.starts_with("image/png:") && files.is_empty(), "{text}");
            } else {
                assert!(images.is_empty() && files.ends_with("shot.png"), "{text}");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn resume_loads_the_session_without_replaying_history() {
    let adapter = adapter();
    timed(async {
        let opts =
            StartOptions { resume_id: Some("old-session".into()), ..StartOptions::new(cwd()) };
        let handle = adapter.start(opts).await.expect("start");
        assert_eq!(
            handle.events.recv().await.expect("ready"),
            AgentEvent::SessionReady { native_session_id: Some("old-session".into()) }
        );
        let events = turn(&handle, "hello").await;
        assert_eq!(events.first(), Some(&status(ChatStatus::Running)), "{events:?}");
        assert!(!done_texts(&events).iter().any(|t| t.contains("old answer")));
    })
    .await;
}

#[tokio::test]
async fn dispose_kills_the_agent_and_closes_the_channel() {
    let adapter = adapter();
    timed(async {
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Dispose).await.expect("dispose");
        assert!(drain(&handle).await.is_empty());

        // Dropping every command sender does the same, even mid-turn.
        let handle = start(&adapter, StartOptions::new(cwd())).await;
        handle.commands.send(SessionCommand::Send(UserInput::text("slow"))).await.expect("send");
        let SessionHandle { commands, events } = handle;
        drop(commands);
        while events.recv().await.is_ok() {}
    })
    .await;
}

#[tokio::test]
async fn missing_program_is_not_installed() {
    let adapter = AcpAdapter::new(AcpAgentConfig::new(
        "missing",
        "Missing CLI",
        "bhippi-no-such-cli-anywhere",
        ["acp"],
    ));
    timed(async {
        assert_eq!(adapter.detect().await, None);
        let result = adapter.start(StartOptions::new(cwd())).await;
        assert_eq!(result.err(), Some(AdapterError::NotInstalled("Missing CLI".into())));
    })
    .await;
}

#[tokio::test]
async fn detect_reports_path_and_version() {
    let adapter = adapter();
    timed(async {
        let install = adapter.detect().await.expect("detected");
        assert_eq!(install.path, fake_agent());
        assert_eq!(
            install.version,
            Some(format!("bhippi-fake-agent {}", env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(install.logged_in, None);
    })
    .await;
}

#[tokio::test]
async fn startup_failures_are_protocol_errors() {
    let exits = AcpAdapter::new(config(&["--exit-immediately"]));
    let silent =
        AcpAdapter::new(config(&["--silent"])).with_startup_timeout(Duration::from_millis(500));
    timed(async {
        match exits.start(StartOptions::new(cwd())).await {
            Err(AdapterError::Protocol(message)) => {
                assert!(message.contains("initialize"), "{message}");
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

#[test]
fn builtin_agents_match_the_spike() {
    let agents = bhippi_adapters::builtin_acp_agents();
    let commands: Vec<_> =
        agents.iter().map(|a| format!("{} {}", a.command, a.args.join(" "))).collect();
    assert_eq!(
        commands,
        [
            "opencode acp",
            // `--process-per-session`: needed for client-supplied HTTP MCP
            // servers (docs/cli-spike.md §5b, §5g).
            "agy acp --process-per-session",
            "grok agent stdio",
            "kimi acp",
            "gemini --acp"
        ]
    );
    assert!(agents.iter().all(|a| a.version_args == ["--version"]));
}

// -- models() ---------------------------------------------------------------

/// A fresh log file for `FAKE_AGENT_LOG`, and the env that points at it.
fn agent_log(name: &str) -> (PathBuf, Vec<(String, String)>) {
    let path = std::env::temp_dir().join(format!("bhippi-acp-log-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let env = vec![("FAKE_AGENT_LOG".to_owned(), path.to_string_lossy().into_owned())];
    (path, env)
}

#[tokio::test]
async fn models_come_from_the_session_model_option_and_no_prompt_is_sent() {
    let (log, env) = agent_log("models");
    let models = timed(adapter().models(&env)).await.expect("models");
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fake-small", "fake-large", "fake-huge"]);
    let defaults: Vec<_> = models.iter().filter(|m| m.is_default).map(|m| m.id.as_str()).collect();
    assert_eq!(defaults, ["fake-small"]);
    assert_eq!(models[0].display_name, "Small");
    assert_eq!(models[0].description.as_deref(), Some("Quick and cheap"));
    assert_eq!(models[1].description, None);
    // The session's `thought_level` option is offered with every model.
    assert!(models.iter().all(|m| m.reasoning_efforts == ["low", "medium", "high"]));
    assert!(models.iter().all(|m| m.default_effort.as_deref() == Some("medium")));

    let log = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(log.lines().any(|l| l.starts_with("start")), "{log}");
    assert!(
        !log.lines().any(|l| l.starts_with("prompt ")),
        "models() must not send a prompt: {log}"
    );
}

#[tokio::test]
async fn models_without_a_model_option_is_empty() {
    let env = vec![("FAKE_ACP_NO_MODELS".to_owned(), "1".to_owned())];
    assert_eq!(timed(adapter().models(&env)).await, Ok(Vec::new()));
}

#[tokio::test]
async fn models_needing_sign_in_is_auth_required() {
    let env = vec![("FAKE_ACP_AUTH".to_owned(), "1".to_owned())];
    assert!(matches!(timed(adapter().models(&env)).await, Err(AdapterError::AuthRequired(_))));
}

#[tokio::test]
async fn models_time_out_and_report_missing_agents() {
    let silent =
        AcpAdapter::new(config(&["--silent"])).with_startup_timeout(Duration::from_secs(1));
    let started = std::time::Instant::now();
    match timed(silent.models(&[])).await {
        Err(AdapterError::Protocol(message)) => {
            assert!(message.contains("initialize"), "{message}")
        }
        other => panic!("expected a timeout, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(10), "took {:?}", started.elapsed());

    let missing = AcpAdapter::new(AcpAgentConfig::new(
        "none",
        "Nobody",
        "bhippi-surely-not-installed-anywhere",
        Vec::<String>::new(),
    ));
    assert!(matches!(timed(missing.models(&[])).await, Err(AdapterError::NotInstalled(_))));
}

#[tokio::test]
async fn reasoning_effort_sets_the_thought_level_option() {
    timed(async {
        let opts =
            StartOptions { reasoning_effort: Some("high".into()), ..StartOptions::new(cwd()) };
        let handle = start(&adapter(), opts).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "effort=high"), "{text}");

        let handle = start(&adapter(), StartOptions::new(cwd())).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "effort=medium"), "agent default kept: {text}");
    })
    .await;
}

#[tokio::test]
async fn standing_instructions_go_once_with_a_new_sessions_first_prompt() {
    timed(async {
        let opts = StartOptions {
            instructions: Some(bhippi_protocol::PLAN_GUIDANCE.into()),
            ..StartOptions::new(cwd())
        };
        let handle = start(&adapter(), opts).await;
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "instructions=1"), "{text}");
        let text = done_texts(&turn(&handle, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "instructions=0"), "only once: {text}");

        let plain = start(&adapter(), StartOptions::new(cwd())).await;
        let text = done_texts(&turn(&plain, "info").await).join("\n");
        assert!(text.lines().any(|l| l == "instructions=0"), "{text}");
    })
    .await;
}

// -- older model fields, authenticate, sign-in errors, probe cache -----------

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

/// Launches recorded in an agent log, `--version` runs left out.
fn session_starts(log: &Path) -> usize {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("start") && !l.contains("--version"))
        .count()
}

#[tokio::test]
async fn models_from_the_older_session_model_state() {
    let (_log, mut env) = agent_log("old-models");
    env.push(("FAKE_ACP_OLD_MODELS".into(), "1".into()));
    let models = timed(adapter().models(&env)).await.expect("models");
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fake-small", "fake-large", "fake-huge"]);
    let defaults: Vec<_> = models.iter().filter(|m| m.is_default).map(|m| m.id.as_str()).collect();
    assert_eq!(defaults, ["fake-small"]);
    assert_eq!(models[2].display_name, "Huge");
    assert_eq!(models[2].description.as_deref(), Some("Slow and thorough"));
    assert!(models.iter().all(|m| m.reasoning_efforts == ["low", "medium", "high"]));
}

#[tokio::test]
async fn model_switch_falls_back_to_session_set_model() {
    timed(async {
        let opts = StartOptions {
            model: Some("fake-large".into()),
            env: env(&[("FAKE_ACP_OLD_MODELS", "1")]),
            ..StartOptions::new(cwd())
        };
        let handle = start(&adapter(), opts).await;
        let events = turn(&handle, "info").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("\n");
        assert!(text.lines().any(|l| l == "model=fake-large"), "{text}");

        handle.commands.send(SessionCommand::SetModel("fake-huge".into())).await.expect("send");
        let events = turn(&handle, "info").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("\n");
        assert!(text.lines().any(|l| l == "model=fake-huge"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_cached_token_auth_method_is_used_before_session_new() {
    let (log, mut agent_env) = agent_log("authenticate");
    agent_env.push(("FAKE_ACP_AUTH_METHOD".into(), "cached_token".into()));
    timed(async {
        let opts = StartOptions { env: agent_env.clone(), ..StartOptions::new(cwd()) };
        let handle = start(&adapter(), opts).await;
        let events = turn(&handle, "info").await;
        assert!(errors(&events).is_empty(), "{events:?}");
        let text = done_texts(&events).join("\n");
        assert!(text.lines().any(|l| l == "auth=cached_token"), "{text}");

        // Listing models goes through the same handshake.
        let models = adapter().models(&agent_env).await.expect("models");
        assert_eq!(models.len(), 3);
    })
    .await;
    let log = std::fs::read_to_string(&log).unwrap_or_default();
    let authenticated: Vec<_> = log.lines().filter(|l| l.starts_with("authenticate")).collect();
    // Never the interactive `oauth-personal` method the agent also offers.
    assert_eq!(authenticated, ["authenticate cached_token"; 2], "{log}");
}

#[tokio::test]
async fn auth_required_is_a_sign_in_error() {
    let refused = env(&[("FAKE_ACP_AUTH", "1")]);
    let expired = env(&[("FAKE_ACP_AUTH_METHOD", "cached_token"), ("FAKE_ACP_AUTH_FAILS", "1")]);
    timed(async {
        for agent_env in [refused, expired] {
            let opts = StartOptions { env: agent_env.clone(), ..StartOptions::new(cwd()) };
            match adapter().start(opts).await {
                Err(error @ AdapterError::AuthRequired(_)) => {
                    let text = error.to_string();
                    // What the app's Providers page and model picker look for.
                    assert!(text.contains("sign in"), "{text}");
                    assert!(text.contains("Fake Agent"), "{text}");
                }
                Err(other) => panic!("expected AuthRequired for {agent_env:?}, got {other:?}"),
                Ok(_) => panic!("expected AuthRequired for {agent_env:?}, the session started"),
            }
            match adapter().models(&agent_env).await {
                Err(AdapterError::AuthRequired(_)) => {}
                other => panic!("expected AuthRequired for {agent_env:?}, got {other:?}"),
            }
        }
    })
    .await;
}

#[tokio::test]
async fn handshake_failures_say_what_failed() {
    let silent =
        AcpAdapter::new(config(&["--silent"])).with_startup_timeout(Duration::from_millis(500));
    match timed(silent.models(&[])).await {
        Err(error @ AdapterError::Protocol(_)) => {
            let text = error.to_string();
            assert!(text.contains("Fake Agent did not start"), "{text}");
            assert!(text.contains("no answer to `initialize`"), "{text}");
            assert!(!text.contains("sign in"), "not a sign-in problem: {text}");
        }
        other => panic!("expected a protocol error, got {other:?}"),
    }
}

#[tokio::test]
async fn models_are_cached_until_refreshed() {
    let (log, env) = agent_log("cache");
    let adapter = adapter();
    timed(async {
        let first = adapter.models(&env).await.expect("models");
        assert_eq!(session_starts(&log), 1);
        // Asked again (also through another adapter for the same program):
        // answered from memory, nothing is started.
        assert_eq!(adapter.models(&env).await.expect("models"), first);
        assert_eq!(AcpAdapter::new(config(&[])).models(&env).await.expect("models"), first);
        assert_eq!(session_starts(&log), 1);
        // Asked at the same time as a refresh: the one probe serves both.
        let (a, b) = tokio::join!(adapter.refresh_models(&env), adapter.models(&env));
        assert_eq!(a.expect("refresh"), first);
        assert_eq!(b.expect("models"), first);
        assert_eq!(session_starts(&log), 2);
        assert_eq!(adapter.refresh_models(&env).await.expect("refresh"), first);
        assert_eq!(session_starts(&log), 3);
        // Another agent on the same program is asked itself: it may offer
        // other models (Open Models runs on OpenCode's program).
        let mut twin = config(&[]);
        twin.id = "twin".into();
        AcpAdapter::new(twin).models(&env).await.expect("models");
        assert_eq!(session_starts(&log), 4);
    })
    .await;
}

// Opt in per installed provider. Never print provider responses or credentials.
macro_rules! live_chat {
    ($name:ident) => {
        #[tokio::test]
        #[ignore = "uses the installed CLI and its signed-in account"]
        async fn $name() {
            let config = bhippi_adapters::builtin_acp_agents()
                .into_iter()
                .find(|a| a.id == stringify!($name))
                .unwrap();
            let adapter = AcpAdapter::new(config);
            let dir = std::env::temp_dir().join(format!(
                "bhippi-probe-{}-{}",
                stringify!($name),
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            timed(async {
                let handle =
                    adapter.start(StartOptions::new(dir)).await.unwrap_or_else(|e| match e {
                        AdapterError::AuthRequired(_) => panic!("sign-in required"),
                        _ => panic!("startup failed"),
                    });
                for word in ["BANANA", "PEAR"] {
                    let events =
                        turn(&handle, &format!("Reply only with {word}. Do not use tools.")).await;
                    assert!(
                        deltas(&events)
                            .into_iter()
                            .map(|(_, s)| s)
                            .collect::<String>()
                            .contains(word)
                    );
                }
            })
            .await;
        }
    };
}
live_chat!(gemini);
live_chat!(kimi);
live_chat!(opencode);
live_chat!(grok);
live_chat!(antigravity);
