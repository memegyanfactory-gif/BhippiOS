//! One quick question to a chat's own agent (its provider and model), e.g.
//! "name a branch for this work". Agents with a fast one-off route use it
//! ([`AgentAdapter::quick_answer`], Claude's `-p`); every other agent gets a
//! short throwaway session through its normal adapter: an empty temporary
//! folder, Plan mode, every tool request refused, the reply collected, then
//! the session closed. So it works for whatever provider the chat runs
//! (Antigravity, OpenCode, Gemini, Codex, ...), never borrowing another one.

use std::sync::Arc;
use std::time::Duration;

use bhippi_protocol::{
    AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, PermissionMode, PlanDecision,
    SessionCommand, StartOptions, UserInput,
};

/// How long the whole question may take, session start included.
const ASK_TIMEOUT: Duration = Duration::from_secs(90);

/// Asks `adapter` `prompt` with `model` (`None`: the CLI's default) and the
/// account environment `env`; returns the reply text.
pub async fn ask_agent(
    adapter: &Arc<dyn AgentAdapter>,
    prompt: &str,
    model: Option<&str>,
    env: &[(String, String)],
) -> Result<String, String> {
    if let Some(quick) = adapter.quick_answer(prompt, model, env).await {
        return quick.map_err(|e| e.to_string());
    }
    let dir = std::env::temp_dir().join(format!(
        "bhippi-ask-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut opts = StartOptions::new(&dir);
    opts.model = model.map(str::to_owned);
    opts.mode = PermissionMode::Plan;
    opts.env = env.to_vec();
    let answer = tokio::time::timeout(ASK_TIMEOUT, ask_in_session(adapter, opts, prompt))
        .await
        .unwrap_or_else(|_| Err(format!("{} did not answer in time", adapter.display_name())));
    let _ = std::fs::remove_dir_all(&dir);
    answer
}

async fn ask_in_session(
    adapter: &Arc<dyn AgentAdapter>,
    opts: StartOptions,
    prompt: &str,
) -> Result<String, String> {
    let session = adapter.start(opts).await.map_err(|e| e.to_string())?;
    let commands = session.commands.clone();
    let send = |command| {
        let commands = commands.clone();
        async move { commands.send(command).await.map_err(|_| "the session ended".to_string()) }
    };
    send(SessionCommand::Send(UserInput::text(prompt))).await?;
    let (mut done, mut streamed) = (String::new(), String::new());
    let mut turn_started = false;
    let result = loop {
        let Ok(event) = session.events.recv().await else {
            break Err("the session ended before answering".to_string());
        };
        match event {
            AgentEvent::MessageDone { text, .. } if !text.trim().is_empty() => done = text,
            AgentEvent::MessageDelta { text, .. } => streamed.push_str(&text),
            // Nothing to do here but answer: no tools, no questions, no plan.
            AgentEvent::ApprovalRequest { approval_id, .. } => {
                send(SessionCommand::Approve { approval_id, decision: ApprovalDecision::Deny })
                    .await?;
            }
            AgentEvent::Question { question_id, .. } => {
                send(SessionCommand::Answer { question_id, answers: None }).await?;
            }
            AgentEvent::PlanApproval { approval_id, .. } => {
                let decision =
                    PlanDecision::KeepPlanning { feedback: "Just answer in text, no plan.".into() };
                send(SessionCommand::DecidePlan { approval_id, decision }).await?;
            }
            AgentEvent::Status { status: ChatStatus::Running } => turn_started = true,
            AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Done } if turn_started => {
                let text = if done.trim().is_empty() { streamed } else { done };
                break if text.trim().is_empty() {
                    Err(format!("{} gave no answer", adapter.display_name()))
                } else {
                    Ok(text.trim().to_string())
                };
            }
            AgentEvent::Status { status: ChatStatus::Error } => {
                break Err(format!("{} could not answer", adapter.display_name()));
            }
            _ => {}
        }
    };
    let _ = commands.send(SessionCommand::Dispose).await;
    result
}
