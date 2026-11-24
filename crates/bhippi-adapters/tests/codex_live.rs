//! `CodexAdapter` against the real `codex` CLI.
//!
//! All but `signed_out_profile_is_auth_required` and `models_lists_the_real_models` spend a little of the
//! signed-in account's usage, so they are ignored by default. Run them on
//! purpose, after `codex login`:
//!
//! ```text
//! cargo test -p bhippi-adapters --test codex_live -- --ignored --nocapture --test-threads=1
//! ```

use std::path::PathBuf;
use std::time::Duration;

use bhippi_adapters::CodexAdapter;
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, PermissionMode,
    SessionCommand, SessionHandle, StartOptions, ToolKind, UserInput,
};

const TURN_TIMEOUT: Duration = Duration::from_secs(180);

/// A throwaway folder so the agent never touches a real project.
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bhippi-codex-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn short(text: &str) -> String {
    let flat = text.replace('\n', "\\n");
    if flat.chars().count() > 90 {
        format!("{}…", flat.chars().take(90).collect::<String>())
    } else {
        flat
    }
}

fn describe(event: &AgentEvent) -> String {
    match event {
        AgentEvent::MessageDelta { message_id, text } => {
            format!("delta[{message_id}] {}", short(text))
        }
        AgentEvent::MessageDone { message_id, text } => {
            format!("DONE[{message_id}] {}", short(text))
        }
        AgentEvent::ThinkingDelta { text, .. } => format!("thinking {}", short(text)),
        other => short(&format!("{other:?}")),
    }
}

async fn next(handle: &SessionHandle) -> AgentEvent {
    let event = tokio::time::timeout(TURN_TIMEOUT, handle.events.recv())
        .await
        .expect("timed out waiting for an event")
        .expect("event channel closed early");
    println!("    {}", describe(&event));
    event
}

async fn until(handle: &SessionHandle, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut events = Vec::new();
    loop {
        let event = next(handle).await;
        let done = stop(&event);
        events.push(event);
        if done {
            return events;
        }
    }
}

fn turn_ended(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error })
}

async fn send(handle: &SessionHandle, text: &str) {
    println!("  > {text}");
    handle.commands.send(SessionCommand::Send(UserInput::text(text))).await.expect("send");
}

fn final_text(events: &[AgentEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ended_idle(events: &[AgentEvent]) -> bool {
    matches!(events.last(), Some(AgentEvent::Status { status: ChatStatus::Idle }))
}

#[tokio::test]
#[ignore = "needs the real Codex CLI"]
async fn detect_reports_the_installed_cli() {
    let install = CodexAdapter::new().detect().await.expect("codex should be detected");
    println!("  {install:?}");
    assert!(install.version.is_some_and(|v| v.starts_with("codex-cli")));
}

/// `initialize` + `model/list` only: no thread, no turn, no usage spent.
/// Works signed out (verified with 0.172.0).
#[tokio::test]
#[ignore = "needs the real Codex CLI"]
async fn models_lists_the_real_models() {
    let started = std::time::Instant::now();
    let models = CodexAdapter::new().models(&[]).await.expect("models");
    println!("  {} models in {:?}", models.len(), started.elapsed());
    for m in &models {
        println!(
            "  {}{} | {} | {} | {:?}",
            m.id,
            if m.is_default { " (default)" } else { "" },
            m.display_name,
            m.description.as_deref().unwrap_or("-"),
            m.reasoning_efforts
        );
    }
    assert!(!models.is_empty());
    assert_eq!(models.iter().filter(|m| m.is_default).count(), 1);
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// Uses no account: an empty `CODEX_HOME` must be refused at startup.
#[tokio::test]
#[ignore = "needs the real Codex CLI"]
async fn signed_out_profile_is_auth_required() {
    let cwd = scratch_dir("signed-out");
    let home = scratch_dir("signed-out-home");
    let mut opts = StartOptions::new(&cwd);
    opts.env = vec![("CODEX_HOME".into(), home.to_string_lossy().into_owned())];
    match CodexAdapter::new().start(opts).await {
        Err(AdapterError::AuthRequired(message)) => println!("  {message}"),
        other => panic!("expected AuthRequired, got {other:?}"),
    }
    let _ = std::fs::remove_dir_all(&cwd);
    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test]
#[ignore = "talks to the real Codex account"]
async fn a_plain_turn_streams_and_reports_usage_then_resumes() {
    let cwd = scratch_dir("plain");
    let adapter = CodexAdapter::new();

    let mut opts = StartOptions::new(&cwd);
    opts.mode = PermissionMode::Plan;
    let handle = adapter.start(opts).await.expect("start (is the login recognised?)");
    let ready = next(&handle).await;
    let AgentEvent::SessionReady { native_session_id: Some(thread_id) } = ready else {
        panic!("expected SessionReady with a thread id, got {ready:?}");
    };

    send(&handle, "Reply with exactly the single word: pineapple").await;
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events), "turn did not end idle");
    assert!(
        final_text(&events).to_lowercase().contains("pineapple"),
        "reply: {}",
        final_text(&events)
    );

    // Streamed deltas must add up to the final text of the same message.
    for done in events.iter().filter_map(|e| match e {
        AgentEvent::MessageDone { message_id, text } => Some((message_id, text)),
        _ => None,
    }) {
        let streamed: String = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::MessageDelta { message_id, text } if message_id == done.0 => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect();
        assert!(!streamed.is_empty(), "no deltas for message {}", done.0);
        assert_eq!(&streamed, done.1, "deltas and final text differ");
    }

    let usage: Vec<_> = events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).collect();
    println!("  usage: {usage:?}");
    assert_eq!(usage.len(), 1, "one Usage per turn");
    assert!(
        matches!(usage[0], AgentEvent::Usage { input_tokens: Some(_), output_tokens: Some(o), .. } if *o > 0),
        "usage has no token counts"
    );

    handle.commands.send(SessionCommand::Dispose).await.expect("dispose");
    while handle.events.recv().await.is_ok() {}

    // A new process resuming the same thread remembers the conversation.
    println!("  -- resume {thread_id}");
    let mut opts = StartOptions::new(&cwd);
    opts.mode = PermissionMode::Plan;
    opts.resume_id = Some(thread_id.clone());
    let handle = adapter.start(opts).await.expect("resume");
    assert_eq!(
        next(&handle).await,
        AgentEvent::SessionReady { native_session_id: Some(thread_id) }
    );
    send(&handle, "Which single word did I ask you to reply with? Answer with that word only.")
        .await;
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events));
    assert!(
        final_text(&events).to_lowercase().contains("pineapple"),
        "resume lost the conversation"
    );
    let _ = std::fs::remove_dir_all(&cwd);
}

#[tokio::test]
#[ignore = "talks to the real Codex account"]
async fn a_file_write_needs_approval_and_deny_then_allow_both_work() {
    let cwd = scratch_dir("write");
    // Ask = `untrusted`: Codex asks before every patch and every command
    // outside its known-safe list, whichever way the model writes the file.
    let handle = CodexAdapter::new().start(StartOptions::new(&cwd)).await.expect("start");
    next(&handle).await;

    send(&handle, "Create a file named hello.txt in the current folder containing the text hi. Use apply_patch. If the change is declined, say so and stop.").await;
    let events =
        until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. }) || turn_ended(e)).await;
    let Some(AgentEvent::ApprovalRequest { approval_id, kind, .. }) = events.last() else {
        panic!("expected an approval request before any file was written");
    };
    assert!(matches!(kind, ToolKind::Edit | ToolKind::Bash), "{kind:?}");
    assert!(!cwd.join("hello.txt").exists(), "file was written before approval");
    assert!(matches!(next(&handle).await, AgentEvent::Status { status: ChatStatus::Waiting }));

    handle
        .commands
        .send(SessionCommand::Approve {
            approval_id: approval_id.clone(),
            decision: ApprovalDecision::Deny,
        })
        .await
        .expect("deny");
    // The model may ask again in the same turn; keep declining.
    loop {
        let events =
            until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. }) || turn_ended(e))
                .await;
        match events.last() {
            Some(AgentEvent::ApprovalRequest { approval_id, .. }) => {
                let approval_id = approval_id.clone();
                handle
                    .commands
                    .send(SessionCommand::Approve { approval_id, decision: ApprovalDecision::Deny })
                    .await
                    .expect("deny");
            }
            _ => {
                assert!(ended_idle(&events));
                break;
            }
        }
    }
    assert!(!cwd.join("hello.txt").exists(), "file was written despite the denial");

    send(&handle, "Try again now: create hello.txt containing hi.").await;
    loop {
        let events =
            until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. }) || turn_ended(e))
                .await;
        match events.last() {
            Some(AgentEvent::ApprovalRequest { approval_id, .. }) => {
                let approval_id = approval_id.clone();
                handle
                    .commands
                    .send(SessionCommand::Approve {
                        approval_id,
                        decision: ApprovalDecision::AllowOnce,
                    })
                    .await
                    .expect("allow");
            }
            _ => {
                assert!(ended_idle(&events));
                break;
            }
        }
    }
    assert_eq!(std::fs::read_to_string(cwd.join("hello.txt")).unwrap_or_default().trim(), "hi");
    let _ = std::fs::remove_dir_all(&cwd);
}

#[tokio::test]
#[ignore = "talks to the real Codex account"]
async fn interrupt_stops_the_turn_and_the_session_stays_usable() {
    let cwd = scratch_dir("interrupt");
    let mut opts = StartOptions::new(&cwd);
    opts.mode = PermissionMode::Plan;
    let handle = CodexAdapter::new().start(opts).await.expect("start");
    next(&handle).await;

    send(&handle, "Write the numbers from 1 to 400, one per line, with no other text.").await;
    until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
    println!("  -- interrupt");
    handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events), "an interrupted turn ends idle");
    assert!(!final_text(&events).contains("400"), "the turn ran to the end despite the interrupt");

    send(&handle, "Reply with exactly the single word: mango").await;
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events));
    assert!(final_text(&events).to_lowercase().contains("mango"));
    let _ = std::fs::remove_dir_all(&cwd);
}
