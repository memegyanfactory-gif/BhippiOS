//! Media tools plan M44 by hand: a whole job done by a real, signed-in agent
//! in a chat of Bhippi. The real core, the real connection to the agent and
//! Bhippi's real MCP server with the tools a chat gets in the app
//! (`app/src/browser.rs`), without the browser, the computer, other apps and
//! the phone. Every step is written down, so that one can see which tools the
//! agent finds by itself and what it stumbles over.
//!
//! It spends the signed-in account's usage, so it is ignored by default:
//!
//! ```text
//! $env:BHIPPI_JOB="D:\job"          # ask.txt: what the user asks; work\: the chat's folder
//! $env:BHIPPI_LIVE_AGENT="claude"   # or codex, opencode
//! $env:BHIPPI_LIVE_MODEL="opus"     # optional
//! $env:BHIPPI_LIVE_EFFORT="medium"  # optional: how hard it thinks
//! $env:BHIPPI_LIVE_HOME="<folder>"  # optional: the account's config folder
//! $env:BHIPPI_JOB_MINUTES="120"     # optional
//! cargo test -p bhippi-game --test job_live -- --ignored --nocapture
//! ```
//!
//! While it runs, files in the job's folder speak for the user: `say.txt`
//! is the next message (read at once, also while the agent works), `yes.txt`
//! and `no.txt` answer a card (with words, if any), `end.txt` ends it.
//! `data\` then holds the chat: start the app with `BHIPPI_DATA_DIR` on it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bhippi_core::{ChatSettings, ChatTarget, Core, SharedStore};
use bhippi_mcp::{AllTools, ChatTools, CoreChatOps, McpServer, MediaTools};
use bhippi_protocol::{
    AccountKind, AgentAdapter, AgentEvent, ApprovalDecision, ChatStatus, PermissionMode,
    QuestionAnswer,
};
use bhippi_store::{NewAccount, Store};

fn adapter(agent: &str) -> Arc<dyn AgentAdapter> {
    match agent {
        "claude" => Arc::new(bhippi_adapters::ClaudeAdapter::new()),
        "codex" => Arc::new(bhippi_adapters::CodexAdapter::new()),
        other => {
            let known = bhippi_adapters::builtin_acp_agents().into_iter().find(|c| c.id == other);
            let config = known.unwrap_or_else(|| panic!("no agent \"{other}\""));
            Arc::new(bhippi_adapters::AcpAdapter::new(config))
        }
    }
}

/// A note the user left for the run; it is gone once read.
fn take(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    std::fs::remove_file(path).ok()?;
    Some(text.trim().to_string())
}

/// The first letters of a text, on one line.
fn head(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(most).collect()
}

/// What of an event is worth a line on the screen.
fn line(event: &AgentEvent) -> Option<String> {
    Some(match event {
        AgentEvent::MessageDone { text, .. } => format!("SAYS   {}", head(text, 1200)),
        AgentEvent::ToolStart { title, input, .. } => {
            format!("TOOL   {} | {}", head(title, 160), head(input.as_deref().unwrap_or(""), 400))
        }
        AgentEvent::ToolEnd { ok, output, .. } => {
            let what = if *ok { "ok" } else { "FAILED" };
            format!("       {what}: {}", head(output.as_deref().unwrap_or(""), 260))
        }
        AgentEvent::ApprovalRequest { title, detail, .. } => {
            format!("ASKS   {} | {}", head(title, 400), head(detail.as_deref().unwrap_or(""), 1500))
        }
        AgentEvent::Question { questions, .. } => format!("ASKS   {questions:?}"),
        AgentEvent::PlanApproval { plan, .. } => format!("PLAN   {}", head(plan, 1500)),
        AgentEvent::Error { message, fatal } => format!("ERROR  {message} (fatal: {fatal})"),
        AgentEvent::Status { status } => format!("STATE  {status:?}"),
        AgentEvent::ApprovalAutoAllowed { rule, .. } => format!("RULE   {rule}"),
        AgentEvent::AccountExhausted { reason, .. } => format!("LIMIT  {reason:?}"),
        _ => return None,
    })
}

#[test]
#[ignore = "talks to a real agent account"]
fn a_whole_job_in_a_chat() {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let job = PathBuf::from(var("BHIPPI_JOB").expect("BHIPPI_JOB: the job's folder"));
    let agent = var("BHIPPI_LIVE_AGENT").unwrap_or_else(|| "claude".into());
    let minutes: u64 = var("BHIPPI_JOB_MINUTES").and_then(|m| m.parse().ok()).unwrap_or(120);
    let (work, data) = (job.join("work"), job.join("data"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let ask = std::fs::read_to_string(job.join("ask.txt")).expect("ask.txt");
    let mut steps = std::fs::File::create(job.join("steps.jsonl")).unwrap();

    let mut store = Store::open(&data.join("bhippi.db")).unwrap();
    let project = store.add_project(&work.to_string_lossy()).unwrap();
    let chat = store.create_chat(&project.id, &agent).unwrap();
    let account = var("BHIPPI_LIVE_HOME").map(|home| {
        let new = NewAccount {
            id: None,
            agent_id: agent.clone(),
            label: "Job".into(),
            kind: AccountKind::Profile,
            profile_dir: Some(home.into()),
            needs_login: false,
        };
        store.add_account(new, "Default").unwrap().id
    });
    let store: SharedStore = Arc::new(Mutex::new(store));
    let (core, updates) = Core::new(store.clone(), vec![adapter(&agent)]).unwrap();
    core.set_checkpoints_root(Some(data.join("checkpoints")));
    core.set_chat_awareness(true);
    if let Some(account) = &account {
        core.set_chat_account(&chat.id, Some(account)).unwrap();
    }

    let root = data.join("projects");
    let ops =
        CoreChatOps::new(core.hub(), data.join("orchestrator"), Arc::new(move || root.clone()));
    let ops = Arc::new(ops);
    let folders = store.clone();
    let folder = move |chat: &str| {
        let store = folders.lock().unwrap_or_else(PoisonError::into_inner);
        let chat = store.chat(chat).ok()??;
        Some(PathBuf::from(store.project(&chat.project_id).ok()??.path))
    };
    let app = PathBuf::from(var("BHIPPI_EXE").unwrap_or_else(|| "bhippi.exe".into()));
    let player = app.clone();
    let game = bhippi_game::agent::GameTools::new(
        Arc::new(folder),
        Arc::new(move || {
            let mode = bhippi_engine::control::Mode::Headless;
            let mut options = bhippi_game::PlayerOptions::new(player.clone(), mode);
            options.prefix = vec!["--player".into()];
            options
        }),
    );
    let tools = Arc::new(AllTools {
        chats: ChatTools::new(ops.clone()),
        browser: None,
        browser_enabled: Arc::new(|| false),
        computer: None,
        apps: None,
        mobile: None,
        extra: vec![Arc::new(MediaTools::for_chats(core.hub(), ops)), Arc::new(game)],
        used: Default::default(),
    });
    let guided = tools.clone();
    core.set_guidance_provider(Some(Arc::new(move |chat: &str| guided.standing_guidance(chat))));
    let server = Arc::new(McpServer::start(tools, Arc::new(|_: &str| None)).unwrap());
    core.set_mcp_provider(Some(Arc::new(move |chat: &str| {
        vec![server.server_ref(chat, Some(&app))]
    })));

    let target = ChatTarget {
        chat_id: chat.id.clone(),
        agent_id: agent,
        cwd: work,
        settings: ChatSettings {
            model: var("BHIPPI_LIVE_MODEL"),
            effort: var("BHIPPI_LIVE_EFFORT"),
            mode: PermissionMode::Auto,
        },
    };
    let begun = Instant::now();
    let deadline = begun + Duration::from_secs(minutes * 60);
    let (mut busy, mut card, mut question) = (true, None::<String>, None::<(String, usize)>);
    core.send_message(target.clone(), ask.trim().to_string());
    loop {
        while let Ok(update) = updates.try_recv() {
            if update.chat_id != chat.id {
                continue;
            }
            let secs = begun.elapsed().as_secs_f32();
            if let Some(line) = line(&update.event) {
                println!("{secs:>7.1} {line}");
            }
            let part = matches!(
                update.event,
                AgentEvent::MessageDelta { .. }
                    | AgentEvent::ThinkingDelta { .. }
                    | AgentEvent::ToolUpdate { .. }
            );
            if !part {
                let step = serde_json::json!({ "at": secs, "event": update.event });
                writeln!(steps, "{step}").unwrap();
            }
            match update.event {
                AgentEvent::Status { status } => {
                    busy = !matches!(status, ChatStatus::Idle | ChatStatus::Error);
                }
                AgentEvent::ApprovalRequest { approval_id, .. } => card = Some(approval_id),
                AgentEvent::Question { question_id, questions, .. } => {
                    question = Some((question_id, questions.len()));
                }
                _ => {}
            }
        }
        if let Some(text) = take(&job.join("say.txt")) {
            println!("USER   {text}");
            if busy {
                core.steer_message_with_files(target.clone(), text, Vec::new(), false);
            } else {
                core.send_message(target.clone(), text);
                busy = true;
            }
        }
        let (yes, no) = (take(&job.join("yes.txt")), take(&job.join("no.txt")));
        if (yes.is_some() || no.is_some())
            && let Some(id) = card.take()
        {
            let decision = match yes {
                Some(_) => ApprovalDecision::AllowOnce,
                None => ApprovalDecision::Deny,
            };
            println!("USER   {decision:?}");
            core.approve(&chat.id, id, decision);
        } else if let Some(words) = yes
            && let Some((id, count)) = question.take()
        {
            println!("USER   {words}");
            let answer = QuestionAnswer { selected: Vec::new(), other: Some(words) };
            core.answer_question(&chat.id, id, Some(vec![answer; count]));
        }
        if take(&job.join("end.txt")).is_some() || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if busy {
        core.interrupt(&chat.id);
        std::thread::sleep(Duration::from_secs(3));
    }
    println!("END    after {:.0} s", begun.elapsed().as_secs_f32());
}
