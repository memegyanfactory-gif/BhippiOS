//! `ClaudeAdapter` against the real, signed-in `claude` CLI.
//!
//! These spend a little of the signed-in account's usage (except
//! `models_lists_the_real_models`, which sends no prompt), so they are ignored
//! by default. Run them on purpose:
//!
//! ```text
//! cargo test -p bhippi-adapters --test claude_live -- --ignored --nocapture --test-threads=1
//! ```

use std::path::PathBuf;
use std::time::Duration;

use bhippi_adapters::ClaudeAdapter;
use bhippi_protocol::{
    AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, PermissionMode, SessionCommand,
    SessionHandle, StartOptions, ToolKind, UserInput,
};

const TURN_TIMEOUT: Duration = Duration::from_secs(120);

/// A throwaway folder so the agent never touches a real project.
fn scratch_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("bhippi-claude-live-{name}-{}", std::process::id()));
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
#[ignore = "talks to the real Claude account"]
async fn detect_reports_the_installed_cli() {
    let install = ClaudeAdapter::new().detect().await.expect("claude should be detected");
    println!("  {install:?}");
    assert!(install.version.is_some());
}

/// Sends only `initialize` (no prompt, no usage spent).
#[tokio::test]
#[ignore = "needs the real Claude CLI"]
async fn models_lists_the_real_models() {
    let started = std::time::Instant::now();
    let models = ClaudeAdapter::new().models(&[]).await.expect("models");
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
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[tokio::test]
#[ignore = "talks to the real Claude account"]
async fn a_plain_turn_streams_and_reports_usage_then_resumes() {
    let cwd = scratch_dir("plain");
    let adapter = ClaudeAdapter::new();

    let handle =
        adapter.start(StartOptions::new(&cwd)).await.expect("start (is the login recognised?)");
    let ready = next(&handle).await;
    let AgentEvent::SessionReady { native_session_id: Some(session_id) } = ready else {
        panic!("expected SessionReady with an id, got {ready:?}");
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

    let usage =
        events.iter().find(|e| matches!(e, AgentEvent::Usage { .. })).expect("no Usage event");
    println!("  usage: {usage:?}");
    assert!(
        matches!(usage, AgentEvent::Usage { input_tokens: Some(_), output_tokens: Some(o), .. } if *o > 0),
        "usage has no token counts"
    );

    handle.commands.send(SessionCommand::Dispose).await.expect("dispose");
    while handle.events.recv().await.is_ok() {}

    // A new process resuming the same session remembers the conversation.
    println!("  -- resume {session_id}");
    let mut opts = StartOptions::new(&cwd);
    opts.resume_id = Some(session_id);
    let handle = adapter.start(opts).await.expect("resume");
    next(&handle).await;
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
#[ignore = "talks to the real Claude account"]
async fn a_tool_needs_approval_and_deny_then_allow_both_work() {
    let cwd = scratch_dir("tool");
    let handle = ClaudeAdapter::new().start(StartOptions::new(&cwd)).await.expect("start");
    next(&handle).await;

    send(&handle, "Use the Write tool to create a file named hello.txt containing the text hi. Do not use any other tool. If it is refused, say so and stop.").await;
    let events =
        until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. }) || turn_ended(e)).await;
    let Some(AgentEvent::ApprovalRequest { approval_id, kind, .. }) = events.last() else {
        panic!("expected an approval request before any file was written");
    };
    assert_eq!(*kind, ToolKind::Edit);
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
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events));
    assert!(!cwd.join("hello.txt").exists(), "file was written despite the denial");

    send(&handle, "Try again now: create hello.txt containing hi with the Write tool.").await;
    let events =
        until(&handle, |e| matches!(e, AgentEvent::ApprovalRequest { .. }) || turn_ended(e)).await;
    let Some(AgentEvent::ApprovalRequest { approval_id, .. }) = events.last() else {
        panic!("expected a second approval request");
    };
    handle
        .commands
        .send(SessionCommand::Approve {
            approval_id: approval_id.clone(),
            decision: ApprovalDecision::AllowOnce,
        })
        .await
        .expect("allow");
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events));
    assert!(
        events.iter().any(|e| matches!(e, AgentEvent::ToolEnd { ok: true, .. })),
        "no successful tool end"
    );
    assert_eq!(std::fs::read_to_string(cwd.join("hello.txt")).unwrap_or_default().trim(), "hi");
    let _ = std::fs::remove_dir_all(&cwd);
}

#[tokio::test]
#[ignore = "talks to the real Claude account"]
async fn interrupt_stops_the_turn_and_the_session_stays_usable() {
    let cwd = scratch_dir("interrupt");
    let mut opts = StartOptions::new(&cwd);
    opts.mode = PermissionMode::Plan;
    let handle = ClaudeAdapter::new().start(opts).await.expect("start");
    next(&handle).await;

    send(&handle, "Write the numbers from 1 to 400, one per line, with no other text.").await;
    until(&handle, |e| matches!(e, AgentEvent::MessageDelta { .. })).await;
    println!("  -- interrupt");
    handle.commands.send(SessionCommand::Interrupt).await.expect("interrupt");
    let events = until(&handle, turn_ended).await;
    assert!(!final_text(&events).contains("400"), "the turn ran to the end despite the interrupt");

    send(&handle, "Reply with exactly the single word: mango").await;
    let events = until(&handle, turn_ended).await;
    assert!(ended_idle(&events));
    assert!(final_text(&events).to_lowercase().contains("mango"));
    let _ = std::fs::remove_dir_all(&cwd);
}

/// A long Bash command goes through Bhippi's hook into a file and runs.
#[cfg(windows)]
#[tokio::test]
#[ignore = "talks to the real Claude account"]
async fn a_long_command_runs_from_a_file() {
    let dir = scratch_dir("long");
    let mut opts = StartOptions::new(&dir);
    opts.model = Some("haiku".into());
    opts.mode = PermissionMode::FullAuto;
    let handle = ClaudeAdapter::new().start(opts).await.expect("start");
    send(
        &handle,
        "Make exactly one Bash call and use no other tool. The command: cat > list.txt <<'E' with \
         180 lines written out in full, line N being `N: the quick brown fox jumps over the dog`, \
         then E, then `wc -l list.txt; echo $BASH_SOURCE`. No loops: every line literally.",
    )
    .await;
    let events = until(&handle, turn_ended).await;
    let output = events
        .iter()
        .find_map(|e| match e {
            AgentEvent::ToolEnd { ok: true, output: Some(o), .. } => Some(o.clone()),
            _ => None,
        })
        .expect("the command ran");
    println!("  {output}");
    assert!(output.contains("bhippi-commands"), "it was read from a file");
    assert!(dir.join("list.txt").is_file());
}
