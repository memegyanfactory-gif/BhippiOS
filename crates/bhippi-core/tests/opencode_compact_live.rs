//! `/compact` with the real OpenCode, which runs the open models on this PC
//! (docs/local-models-plan.md). A few lines of HTTP stand in for the model,
//! so it costs nothing and loads nothing. Ignored because it needs
//! `opencode` installed. Run it on purpose:
//!
//! ```text
//! cargo test -p bhippi-core --test opencode_compact_live -- --ignored --nocapture
//! ```
//!
//! OpenCode gets a throwaway home and may not update itself.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_adapters::{AcpAdapter, AcpAgentConfig};
use bhippi_core::{ChatSettings, ChatTarget, Core, CoreUpdate};
use bhippi_protocol::{AgentEvent, ChatAction, ChatStatus, CompactState, HarnessNotice};
use bhippi_store::Store;

/// In every request for a summary, the first and the later ones.
const SUMMARY: &str = "Do not continue the task or call tools";

/// Answers one request the way a model's server does. Asked for a summary,
/// it fills in OpenCode's template, or chats on when it is `weak`.
fn answer(mut stream: TcpStream, weak: bool, asked: &Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let (mut line, mut length) = (String::new(), 0);
    while reader.read_line(&mut line)? > 2 {
        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
        line.clear();
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).into_owned();
    let summary = body.contains(SUMMARY);
    let text = if summary && !weak {
        "## Objective\\n- Remember BANANA\\n\\n## Requirements\\n- (none)\\n\\n## Decisions\\n- (none)\
         \\n\\n## Work State\\n### Completed\\n- (none)\\n\\n### Active\\n- (none)\\n\\n### Blocked\\n- (none)\
         \\n\\n## Next Move\\n1. (none)\\n\\n## Relevant Files\\n(none)\\n\\n## Important Context\\n- (none)"
    } else {
        "Fine."
    };
    let used = body.len() / 4;
    // As the app's door does (`too_long` in relay.rs): this model holds less
    // than OpenCode was told. Sent back once, not again after the summary.
    let full = body.contains("LOOK NOW")
        && body.contains("SMALL MODEL")
        && !summary
        && !asked.lock().unwrap().iter().any(|b| b.contains("SMALL MODEL"));
    asked.lock().unwrap().push(body);
    if full {
        let why = "{\"error\":{\"message\":\"request (9000 tokens) exceeds the available context \
                   size (8000 tokens), with room kept for the answer\",\
                   \"type\":\"invalid_request_error\"}}";
        return write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{why}",
            why.len()
        );
    }
    let part = |delta: &str, end: &str, usage: &str| {
        format!(
            "data: {{\"id\":\"x\",\"object\":\"chat.completion.chunk\",\"model\":\"m\",\"choices\":\
             [{{\"index\":0,\"delta\":{delta},\"finish_reason\":{end}}}]{usage}}}\n\n"
        )
    };
    let look = asked
        .lock()
        .unwrap()
        .last()
        .is_some_and(|b| b.contains("LOOK NOW") && !b.contains("SMALL MODEL"));
    let said = if look && !summary {
        "{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call00001\",\"type\":\
         \"function\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"note.txt\\\"}\"}}]}"
            .to_string()
    } else {
        format!("{{\"role\":\"assistant\",\"content\":\"{text}\"}}")
    };
    let said = part(&said, "null", "");
    let usage = format!(
        ",\"usage\":{{\"prompt_tokens\":{used},\"completion_tokens\":5,\"total_tokens\":{}}}",
        used + 5
    );
    let why = if look && !summary { "\"tool_calls\"" } else { "\"stop\"" };
    let end = part("{}", why, &usage);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n\
         {said}{end}data: [DONE]\n\n"
    )
}

#[test]
#[ignore = "needs opencode installed"]
fn compact_works_with_a_model_on_this_pc() {
    let (weak, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let (w, a) = (weak.clone(), asked.clone());
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let (w, a) = (w.load(Ordering::Relaxed), a.clone());
            std::thread::spawn(move || answer(stream, w, &a));
        }
    });

    let home = std::env::temp_dir().join(format!("bhippi-compact-live-{}", std::process::id()));
    let work = home.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let settings = format!(
        r#"{{"enabled_providers":["t"],"autoupdate":false,"model":"t/m",
        "agents":{{"title":{{"disabled":true}}}},
        "providers":{{"t":{{"name":"T","package":"@ai-sdk/openai-compatible",
        "settings":{{"baseURL":"http://127.0.0.1:{port}/v1","apiKey":"x"}},
        "models":{{"m":{{"name":"m","capabilities":{{"tools":true,"input":["text"],"output":["text"]}},
        "limit":{{"context":60000,"output":4000}}}}}}}}}},
        "compaction":{{"background":false,"buffer":"15%","keep":{{"tokens":4000}}}}}}"#
    );
    let mut config = AcpAgentConfig::new("open-models", "Open Models", "opencode", ["acp"]);
    let place = |name: &str| home.join(name).to_string_lossy().into_owned();
    config.env = vec![
        ("OPENCODE_CONFIG_CONTENT".into(), settings),
        ("OPENCODE_DISABLE_AUTOUPDATE".into(), "1".into()),
        ("HOME".into(), place("home")),
        ("USERPROFILE".into(), place("home")),
        ("XDG_DATA_HOME".into(), place("data")),
        ("XDG_CONFIG_HOME".into(), place("config")),
        ("XDG_STATE_HOME".into(), place("state")),
        ("XDG_CACHE_HOME".into(), place("cache")),
    ];

    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(&work.to_string_lossy()).unwrap();
    let chat = store.create_chat(&project.id, "open-models").unwrap();
    let target = ChatTarget {
        chat_id: chat.id,
        agent_id: "open-models".into(),
        cwd: work,
        settings: ChatSettings::default(),
    };
    let adapter = Arc::new(AcpAdapter::new(config));
    let (core, updates) = Core::new(Arc::new(Mutex::new(store)), vec![adapter]).unwrap();
    let began = Instant::now();
    let until = |what: &str, done: &dyn Fn(&AgentEvent) -> bool| -> Vec<AgentEvent> {
        let end = Instant::now() + Duration::from_secs(60);
        let mut seen = Vec::new();
        while Instant::now() < end {
            let Ok(CoreUpdate { event, .. }) = updates.try_recv() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            if !matches!(event, AgentEvent::CommandsAvailable { .. }) {
                let line: String = format!("{event:?}").chars().take(150).collect();
                println!("{:5.1} {line}", began.elapsed().as_secs_f32());
            }
            let found = done(&event);
            seen.push(event);
            if found {
                return seen;
            }
        }
        panic!("timed out waiting for {what}: {seen:?}");
    };
    let idle = |e: &AgentEvent| matches!(e, AgentEvent::Status { status: ChatStatus::Idle });
    let compacted = |e: &AgentEvent| matches!(e, AgentEvent::Compacted { .. });
    let send = |text: String| {
        core.send_message(target.clone(), text);
        until("the answer", &idle);
    };
    let compact = || core.chat_action(target.clone(), ChatAction::Compact { instructions: None });
    let last = || asked.lock().unwrap().last().cloned().unwrap();
    let long = "filler text ".repeat(4_000);

    // A model that writes the summary: OpenCode's own compacting, shown.
    send(format!("Remember the word BANANA. {long}"));
    compact();
    let seen = until("the compaction", &idle);
    assert!(seen.iter().any(compacted), "{seen:?}");
    assert!(seen.iter().any(|e| matches!(e, AgentEvent::Activity { text: Some(_) })), "{seen:?}");
    send("What was the word?".into());
    assert!(last().contains("Remember BANANA"), "it knows the summary");
    assert!(!last().contains("filler text filler text"), "and nothing of the long text");

    // Told more than the model holds, and full in the middle of its work: the
    // door sends the request back, OpenCode sums up and goes on by itself.
    std::fs::write(home.join("work/note.txt"), "SMALL MODEL").unwrap();
    let before = asked.lock().unwrap().len();
    send("LOOK NOW at note.txt".into());
    let since: Vec<String> = asked.lock().unwrap()[before..].to_vec();
    let sums = since.iter().filter(|b| b.contains(SUMMARY)).count();
    println!("{} requests, {sums} for a summary", since.len());
    assert_eq!(sums, 1);
    assert!(last().contains("Remember BANANA") && !last().contains("exceeds the available"));

    // One too weak for that: Bhippi's record of the conversation.
    weak.store(true, Ordering::Relaxed);
    send(format!("Remember CHERRY too. {long}"));
    compact();
    let seen = until("the hand-over", &compacted);
    let told =
        AgentEvent::Harness { notice: HarnessNotice::Compact { state: CompactState::NoSummary } };
    assert!(seen.contains(&told), "{seen:?}");
    let before = last().len();
    send("And now?".into());
    assert!(last().contains("CHERRY") && last().len() < before, "a new, shorter start");

    drop(core);
    let _ = std::fs::remove_dir_all(&home);
}
