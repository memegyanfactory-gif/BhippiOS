//! Opens a `ChatView` and plays a scripted agent session on a timer.
//!
//! Click a button on the approval card to continue the script. Anything sent
//! from the composer is echoed back as a streamed reply.
//!
//! Flags:
//! - `--exit-after-ms <n>`: quit after `n` milliseconds (unattended runs).
//! - `--theme light|dark`: force a theme instead of following the system.
//! - `--auto-approve`: answer the approval automatically.
//! - `--expand`: expand thinking blocks and tool cards once the script ends.
//! - `--say <text>`: send `text` from the composer once the script ends.
//! - `--draft <text>`: leave `text` in the composer (use `\n` for new lines).
//! - `--fast`: play the script quickly.
//!
//! The composer's model picker is filled with fake providers (Claude Code
//! ready, Codex signed out, Gemini CLI not installed, an ACP agent with no
//! model list and an update available). Picker flags act once the window is open:
//! - `--agent <id>`: the chosen provider (default `claude`).
//! - `--locked`: lock the provider, as in a started chat.
//! - `--open-picker` / `--open-modes`: open the model picker or the mode menu.
//! - `--keys "<k> <k>…"`: then press these keys (GPUI keystroke syntax, e.g.
//!   `down right` or `o p u s`); typed letters go to the search box.
//! - `--mode ask|auto-edit|plan|full-auto`: the starting permission mode.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, ExhaustedReason, ModelInfo, PermissionMode, PlanItem,
    PlanItemStatus, ToolKind,
};
use bhippi_ui::theme::{Theme, set_theme_override};
use bhippi_ui::{ChatView, ChatViewEvent, ComposerChoice, ProviderOption, ProviderStatus};
use gpui::{
    App, AppContext as _, Application, AsyncApp, Bounds, Entity, Keystroke, Task, TitlebarOptions,
    WeakEntity, WindowBounds, WindowOptions, px, size,
};

#[derive(Default, Clone)]
struct Args {
    exit_after_ms: Option<u64>,
    theme: Option<String>,
    auto_approve: bool,
    expand: bool,
    say: Option<String>,
    draft: Option<String>,
    fast: bool,
    agent: Option<String>,
    locked: bool,
    open_picker: bool,
    open_modes: bool,
    keys: Option<String>,
    mode: Option<String>,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--exit-after-ms" => args.exit_after_ms = iter.next().and_then(|v| v.parse().ok()),
            "--theme" => args.theme = iter.next(),
            "--auto-approve" => args.auto_approve = true,
            "--expand" => args.expand = true,
            "--say" => args.say = iter.next().map(|text| text.replace("\\n", "\n")),
            "--draft" => args.draft = iter.next().map(|text| text.replace("\\n", "\n")),
            "--fast" => args.fast = true,
            "--agent" => args.agent = iter.next(),
            "--locked" => args.locked = true,
            "--open-picker" => args.open_picker = true,
            "--open-modes" => args.open_modes = true,
            "--keys" => args.keys = iter.next(),
            "--mode" => args.mode = iter.next(),
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    args
}

fn model(id: &str, name: &str, description: &str, default: bool, efforts: &[&str]) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        display_name: name.into(),
        description: (!description.is_empty()).then(|| description.into()),
        is_default: default,
        default_effort: None,
        reasoning_efforts: efforts.iter().map(|effort| effort.to_string()).collect(),
    }
}

fn fake_providers() -> Vec<ProviderOption> {
    let efforts = ["low", "medium", "high", "max"];
    vec![
        ProviderOption {
            usage: None,
            id: "claude".into(),
            name: "Claude Code".into(),
            status: ProviderStatus::Ready,
            update: None,
            models: vec![
                model("opus", "Opus", "Opus 5.5 · Most capable, for complex work", false, &efforts),
                model(
                    "sonnet",
                    "Sonnet",
                    "Sonnet 4.5 · Fast and capable, for everyday tasks",
                    true,
                    &efforts,
                ),
                model("haiku", "Haiku", "Haiku 4.5 · Fastest, for quick answers", false, &[]),
                model(
                    "opus[1m]",
                    "Opus (1M context)",
                    "Long sessions and big codebases",
                    false,
                    &["low", "high"],
                ),
            ],
            account: None,
        },
        ProviderOption {
            usage: None,
            id: "codex".into(),
            name: "Codex".into(),
            status: ProviderStatus::SignedOut,
            update: None,
            models: vec![model("gpt-5-codex", "GPT-5 Codex", "", true, &["low", "medium", "high"])],
            account: None,
        },
        ProviderOption {
            usage: None,
            id: "gemini".into(),
            name: "Gemini CLI".into(),
            status: ProviderStatus::NotInstalled {
                install_page: "github.com/google-gemini/gemini-cli".into(),
            },
            update: None,
            models: Vec::new(),
            account: None,
        },
        ProviderOption {
            usage: None,
            id: "acp".into(),
            name: "OpenCode".into(),
            status: ProviderStatus::Ready,
            update: Some("0.14.2".into()),
            models: Vec::new(),
            account: None,
        },
    ]
}

fn parse_mode(mode: Option<&str>) -> PermissionMode {
    match mode {
        Some("auto-edit") => PermissionMode::AutoEdit,
        Some("plan") => PermissionMode::Plan,
        Some("full-auto") => PermissionMode::FullAuto,
        _ => PermissionMode::Ask,
    }
}

/// An event to push after waiting `delay_ms`.
struct Step {
    delay_ms: u64,
    event: AgentEvent,
}

fn step(delay_ms: u64, event: AgentEvent) -> Step {
    Step { delay_ms, event }
}

/// Streams `text` as deltas of a few words each, then sends `MessageDone`.
fn stream(steps: &mut Vec<Step>, message_id: &str, text: &str, delay_ms: u64) {
    let mut chunk = String::new();
    for (ix, word) in text.split_inclusive(' ').enumerate() {
        chunk.push_str(word);
        if ix % 3 == 2 {
            steps.push(step(
                delay_ms,
                AgentEvent::MessageDelta {
                    message_id: message_id.into(),
                    text: std::mem::take(&mut chunk),
                },
            ));
        }
    }
    if !chunk.is_empty() {
        steps.push(step(
            delay_ms,
            AgentEvent::MessageDelta { message_id: message_id.into(), text: chunk },
        ));
    }
    steps.push(step(
        delay_ms,
        AgentEvent::MessageDone { message_id: message_id.into(), text: text.into() },
    ));
}

fn plan(statuses: [PlanItemStatus; 4]) -> AgentEvent {
    let tasks =
        ["Read the HTTP client", "Add a retry helper", "Wire it into send", "Run the tests"];
    AgentEvent::PlanUpdate {
        items: tasks
            .iter()
            .zip(statuses)
            .map(|(content, status)| PlanItem {
                content: (*content).into(),
                status,
                active_form: None,
            })
            .collect(),
    }
}

fn status(status: ChatStatus) -> AgentEvent {
    AgentEvent::Status { status }
}

const REPLY: &str = "I'll add a small **retry helper** with exponential backoff and jitter, \
then wire it into `Client::send`.

## The helper

```rust
pub async fn with_retry<T, F, Fut>(mut attempt: F, policy: RetryPolicy) -> Result<T, Error>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, Error>>,
{
    let mut delay = policy.initial_delay;
    for n in 0..policy.max_attempts {
        match attempt().await {
            Ok(value) => return Ok(value),
            Err(err) if err.is_retryable() && n + 1 < policy.max_attempts => {
                sleep(jitter(delay)).await;
                delay = (delay * 2).min(policy.max_delay);
            }
            Err(err) => return Err(err),
        }
    }
    unreachable!(\"max_attempts is at least 1\")
}
```

What changes:

1. Retries only on *retryable* errors: timeouts, `429` and `5xx`.
2. Backoff doubles each time, capped at `max_delay`:
   - starts at 200 ms
   - never exceeds 5 s
3. Jitter spreads retries out so clients ~~stampede~~ don't stampede.

> Non-idempotent requests (`POST`) are **not** retried unless they carry an idempotency key.

| Setting | Default | Notes |
|---|:---:|---|
| `max_attempts` | 4 | including the first try |
| `initial_delay` | 200 ms | doubled per retry |

See [the backoff guide](https://aws.amazon.com/builders-library/timeouts-retries-and-backoff-with-jitter/) for background.";

fn opening_script(fast: bool) -> Vec<Step> {
    let t = |ms: u64| if fast { ms / 6 } else { ms };
    let mut steps = vec![
        step(t(300), AgentEvent::UserMessage {
            message_id: "u1".into(),
            text: "Can you add retry with exponential backoff to the HTTP client in net/client.rs, \
                   and make sure the tests still pass?"
                .into(),
            files: Vec::new(),
        }),
        step(t(200), status(ChatStatus::Running)),
        step(t(100), AgentEvent::SessionReady { native_session_id: Some("demo".into()) }),
    ];
    for chunk in [
        "The user wants retries in the HTTP client. ",
        "I should read net/client.rs first to see how requests are sent, ",
        "then add a helper with jittered exponential backoff, ",
        "wire it into send, and run the net tests.",
    ] {
        steps.push(step(
            t(250),
            AgentEvent::ThinkingDelta { message_id: "m1".into(), text: chunk.into() },
        ));
    }
    steps.extend([
        step(t(300), AgentEvent::ToolStart {
            tool_call_id: "t1".into(),
            kind: ToolKind::Read,
            title: "net/client.rs".into(),
            input: Some("path: crates/net/src/client.rs".into()),
        }),
        step(t(400), AgentEvent::ToolEnd {
            tool_call_id: "t1".into(),
            ok: true,
            output: Some(
                "pub struct Client {\n    http: reqwest::Client,\n    base: Url,\n}\n\nimpl Client {\n    pub async fn send(&self, req: Request) -> Result<Response, Error> {\n        self.http.execute(req.into()).await.map_err(Error::from)\n    }\n}"
                    .into(),
            ),
        }),
        step(t(150), AgentEvent::ToolStart {
            tool_call_id: "t1b".into(),
            kind: ToolKind::Search,
            title: "rg \"fn send\" crates/net".into(),
            input: Some("rg \"fn send\" crates/net".into()),
        }),
        step(t(250), AgentEvent::ToolEnd {
            tool_call_id: "t1b".into(),
            ok: true,
            output: Some("crates/net/src/client.rs:8:    pub async fn send(".into()),
        }),
        step(t(200), plan([
            PlanItemStatus::Completed,
            PlanItemStatus::InProgress,
            PlanItemStatus::Pending,
            PlanItemStatus::Pending,
        ])),
    ]);
    stream(&mut steps, "m1", REPLY, t(40));
    steps.extend([
        step(
            t(200),
            plan([
                PlanItemStatus::Completed,
                PlanItemStatus::Completed,
                PlanItemStatus::Completed,
                PlanItemStatus::InProgress,
            ]),
        ),
        step(
            t(300),
            AgentEvent::ToolStart {
                tool_call_id: "t2".into(),
                kind: ToolKind::Bash,
                title: "cargo test -p net".into(),
                input: Some("cargo test -p net".into()),
            },
        ),
    ]);
    let mut output = String::new();
    for line in [
        "   Compiling net v0.1.0 (crates/net)\n",
        "    Finished `test` profile [unoptimized + debuginfo] target(s) in 3.21s\n",
        "     Running unittests src/lib.rs\n",
        "test retry::tests::gives_up_after_max_attempts ... ok\n",
        "test retry::tests::backs_off_exponentially ... ok\n",
        "test client::tests::sends_requests ... ok\n",
        "test result: ok. 3 passed; 0 failed; 0 ignored\n",
    ] {
        // Each update carries the whole output so far.
        output.push_str(line);
        steps.push(step(
            t(180),
            AgentEvent::ToolUpdate { tool_call_id: "t2".into(), output: output.clone() },
        ));
    }
    steps.extend([
        step(t(200), AgentEvent::ToolEnd { tool_call_id: "t2".into(), ok: true, output: None }),
        step(t(100), AgentEvent::Usage {
            input_tokens: Some(18_240),
            output_tokens: Some(2_310),
            cache_tokens: Some(12_000),
            cost_usd: Some(0.07),
            context_used: Some(41_000),
            context_limit: Some(200_000),
        }),
        step(t(300), AgentEvent::ApprovalRequest {
            approval_id: "a1".into(),
            tool_call_id: Some("t3".into()),
            kind: ToolKind::Edit,
            title: "Edit crates/net/src/client.rs".into(),
            detail: Some(
                "@@ -12,3 +12,6 @@ impl Client {\n-        self.http.execute(req.into()).await.map_err(Error::from)\n+        with_retry(|| async {\n+            self.http.execute(req.try_clone()?.into()).await.map_err(Error::from)\n+        }, self.retry).await"
                    .into(),
            ),
        }),
        step(t(100), status(ChatStatus::Waiting)),
    ]);
    steps
}

fn resume_script(decision: ApprovalDecision, fast: bool) -> Vec<Step> {
    let t = |ms: u64| if fast { ms / 6 } else { ms };
    let mut steps = vec![step(t(200), status(ChatStatus::Running))];
    if decision == ApprovalDecision::Deny {
        stream(&mut steps, "m2", "Okay, I left `client.rs` unchanged.", t(60));
        steps.push(step(t(200), status(ChatStatus::Done)));
        return steps;
    }
    steps.extend([
        step(
            t(200),
            AgentEvent::ToolStart {
                tool_call_id: "t3".into(),
                kind: ToolKind::Edit,
                title: "crates/net/src/client.rs".into(),
                input: None,
            },
        ),
        step(
            t(400),
            AgentEvent::ToolEnd {
                tool_call_id: "t3".into(),
                ok: true,
                output: Some(
                    "--- a/crates/net/src/client.rs\n+++ b/crates/net/src/client.rs\n@@ -12,3 +12,6 @@ impl Client {\n-        self.http.execute(req.into()).await.map_err(Error::from)\n+        with_retry(|| async {\n+            self.http.execute(req.try_clone()?.into()).await.map_err(Error::from)\n+        }, self.retry)\n+        .await"
                        .into(),
                ),
            },
        ),
        step(
            t(300),
            AgentEvent::ToolStart {
                tool_call_id: "t4".into(),
                kind: ToolKind::Bash,
                title: "cargo clippy -p net -- -D warnings".into(),
                input: None,
            },
        ),
        step(
            t(500),
            AgentEvent::ToolEnd {
                tool_call_id: "t4".into(),
                ok: false,
                output: Some(
                    "error: this `if` has identical blocks\n  --> crates/net/src/retry.rs:31:9"
                        .into(),
                ),
            },
        ),
        step(
            t(200),
            AgentEvent::Error {
                message: "The language server stopped responding; diagnostics may be stale.".into(),
                fatal: false,
            },
        ),
    ]);
    stream(
        &mut steps,
        "m3",
        "Applied the edit. Clippy flagged one lint in `retry.rs`, which I'll fix next; \
         the tests pass.",
        t(60),
    );
    steps.extend([
        step(t(200), plan([PlanItemStatus::Completed; 4])),
        step(
            t(200),
            AgentEvent::AccountExhausted {
                reason: ExhaustedReason::UsageLimit,
                resets_at: Some(unix_now() + 2 * 3600 + 15 * 60),
            },
        ),
        step(t(100), status(ChatStatus::Done)),
    ]);
    steps
}

fn echo_script(message_id: &str, reply_id: &str, text: &str) -> Vec<Step> {
    let mut steps = vec![
        step(
            0,
            AgentEvent::UserMessage {
                message_id: message_id.into(),
                text: text.into(),
                files: Vec::new(),
            },
        ),
        step(150, status(ChatStatus::Running)),
    ];
    let quoted: String = text.lines().map(|line| format!("> {line}\n")).collect();
    let reply = format!("You said:\n\n{quoted}\nThis demo echoes whatever you send.");
    stream(&mut steps, reply_id, &reply, 50);
    steps.push(step(100, status(ChatStatus::Idle)));
    steps
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Plays `steps` into the view, then runs `then` (if the view is still open).
fn play(
    view: WeakEntity<ChatView>,
    steps: Vec<Step>,
    then: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) -> Task<()> {
    cx.spawn(async move |cx: &mut AsyncApp| {
        for Step { delay_ms, event } in steps {
            cx.background_executor().timer(Duration::from_millis(delay_ms)).await;
            if view.update(cx, |view, cx| view.push(&event, cx)).is_err() {
                return;
            }
        }
        cx.update(then).ok();
    })
}

/// The script currently playing; replacing or dropping it cancels it.
#[derive(Clone, Default)]
struct Player(Rc<RefCell<Option<Task<()>>>>);

impl Player {
    fn set(&self, task: Task<()>) {
        self.0.borrow_mut().replace(task);
    }

    fn stop(&self) {
        self.0.borrow_mut().take();
    }
}

fn main() {
    let args = parse_args();
    Application::new().with_assets(bhippi_ui::icons::Assets).run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        match args.theme.as_deref() {
            Some("light") => set_theme_override(Some(Theme::light()), cx),
            Some("dark") => set_theme_override(Some(Theme::dark()), cx),
            _ => {}
        }

        let bounds = Bounds::centered(None, size(px(940.), px(860.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Bhippi chat demo".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        let window = match cx.open_window(options, |window, cx| {
            cx.new(|cx| {
                let mut view = ChatView::new(window, cx);
                view.set_header("Mercury", "bhippi-os", "claude", cx);
                view.set_providers(fake_providers(), cx);
                view.set_choice(
                    ComposerChoice {
                        agent_id: args.agent.clone().unwrap_or_else(|| "claude".into()).into(),
                        // Opus at high effort unless another provider was asked for.
                        model: args.agent.is_none().then(|| "opus".into()),
                        effort: args.agent.is_none().then(|| "high".into()),
                        mode: parse_mode(args.mode.as_deref()),
                        account: None,
                    },
                    cx,
                );
                view.set_chat_started(args.locked, cx);
                view
            })
        }) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("could not open the window: {err:#}");
                cx.quit();
                return;
            }
        };
        let Ok(view) = window.update(cx, |view, window, cx| {
            view.focus_input(window, cx);
            if let Some(draft) = &args.draft {
                view.input().update(cx, |input, cx| input.set_text(draft.clone(), cx));
            }
            cx.entity()
        }) else {
            return;
        };

        if args.open_picker || args.open_modes {
            let picker_args = args.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(Duration::from_millis(600)).await;
                window
                    .update(cx, |view, window, cx| {
                        if picker_args.open_modes {
                            view.open_mode_menu(window, cx);
                        } else {
                            view.open_model_picker(window, cx);
                        }
                    })
                    .ok();
                let keys = picker_args.keys.unwrap_or_default();
                for key in keys.split_whitespace() {
                    cx.background_executor().timer(Duration::from_millis(80)).await;
                    let Ok(keystroke) = Keystroke::parse(key) else {
                        eprintln!("bad keystroke {key}");
                        continue;
                    };
                    // Not `window.update`: that would lease the view the keys go to.
                    cx.update_window(window.into(), |_, window, cx| {
                        window.dispatch_keystroke(keystroke, cx);
                    })
                    .ok();
                }
            })
            .detach();
        }

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);

        let player = Player::default();
        let next_id = Rc::new(Cell::new(1u32));
        subscribe(&view, player.clone(), next_id, args.fast, cx);

        let weak = view.downgrade();
        let finale = {
            let (args, view) = (args.clone(), view.clone());
            move |cx: &mut App| {
                if args.auto_approve {
                    view.update(cx, |view, cx| {
                        view.resolve_approval("a1", ApprovalDecision::AllowOnce, cx)
                    });
                }
            }
        };
        player.set(play(weak, opening_script(args.fast), finale, cx));

        // The rest of the flags act once the whole script, including the resumed part, has run.
        let after_ms = if args.fast { 4_000 } else { 16_000 };
        let late_args = args.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(after_ms)).await;
            view.update(cx, |view, cx| {
                if late_args.expand {
                    view.set_all_expanded(true, cx);
                }
                if let Some(text) = &late_args.say {
                    view.input().update(cx, |input, cx| {
                        input.set_text(text.clone(), cx);
                        input.submit(cx);
                    });
                }
            })
            .ok();
        })
        .detach();

        if let Some(ms) = args.exit_after_ms {
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                cx.update(|cx| cx.quit()).ok();
            })
            .detach();
        }
    });
}

fn subscribe(
    view: &Entity<ChatView>,
    player: Player,
    next_id: Rc<Cell<u32>>,
    fast: bool,
    cx: &mut App,
) {
    cx.subscribe(view, move |view, event: &ChatViewEvent, cx| {
        let weak = view.downgrade();
        match event {
            ChatViewEvent::Send(text) | ChatViewEvent::SendNow { text, .. } => {
                let n = next_id.get();
                next_id.set(n + 1);
                let steps = echo_script(&format!("echo-u{n}"), &format!("echo-m{n}"), text);
                player.set(play(weak, steps, |_| {}, cx));
            }
            ChatViewEvent::Approve { approval_id, decision } => {
                eprintln!("approval {approval_id}: {decision:?}");
                player.set(play(weak, resume_script(*decision, fast), |_| {}, cx));
            }
            ChatViewEvent::Interrupt => {
                player.stop();
                view.update(cx, |view, cx| view.push(&status(ChatStatus::Idle), cx));
            }
            ChatViewEvent::ChooseModel { agent_id, model, effort, account } => {
                eprintln!(
                    "choose model: {agent_id} {model:?} effort {effort:?} account {account:?}"
                );
            }
            ChatViewEvent::ChooseMode(mode) => eprintln!("choose mode: {mode:?}"),
            ChatViewEvent::ToggleFavoriteModel { agent_id, model_id } => {
                eprintln!("favourite: {agent_id} {model_id}");
            }
            ChatViewEvent::OpenProviderSetup { agent_id } => {
                eprintln!("open provider setup: {agent_id}");
            }
            ChatViewEvent::AddAccount { agent_id, .. } => eprintln!("add account: {agent_id}"),
            ChatViewEvent::Menu(action) => eprintln!("chat menu: {action:?}"),
            ChatViewEvent::CheckProviderAgain { agent_id } => {
                eprintln!("check provider again: {agent_id}");
            }
            ChatViewEvent::OpenChat { chat_id } => eprintln!("open chat: {chat_id}"),
            ChatViewEvent::Widget { widget_id, revision, command } => {
                eprintln!("widget {widget_id} at {revision}: {command:?}");
            }
            ChatViewEvent::OpenTask { task_id } => eprintln!("open task: {task_id}"),
            ChatViewEvent::RevealFile(path) => eprintln!("show in folder: {path}"),
            ChatViewEvent::Notice(why) => eprintln!("notice: {why}"),
            ChatViewEvent::OpenFile(card) => eprintln!("open file: {}", card.path),
            ChatViewEvent::OpenImage { images, index } => {
                eprintln!("open image {index} of {}", images.len())
            }
            ChatViewEvent::Rename(title) => eprintln!("rename: {title}"),
            ChatViewEvent::Command { command, args } => {
                eprintln!("command: /{} {args}", command.name());
            }
            ChatViewEvent::SendFiles { text, files } => eprintln!("send {text:?} with {files:?}"),
            ChatViewEvent::Answer { question_id, answers } => {
                eprintln!("answer {question_id}: {answers:?}");
            }
            ChatViewEvent::DecidePlan { approval_id, decision } => {
                eprintln!("plan {approval_id}: {decision:?}");
            }
            ChatViewEvent::Request(request) => eprintln!("request: {request:?}"),
            ChatViewEvent::SetQp(passes) => eprintln!("quality pass: {passes:?}"),
            ChatViewEvent::Rewind { .. }
            | ChatViewEvent::PreviewCode { .. }
            | ChatViewEvent::Resend { .. }
            | ChatViewEvent::Fork { .. }
            | ChatViewEvent::UndoRestore { .. } => eprintln!("message action: {event:?}"),
            ChatViewEvent::Close
            | ChatViewEvent::Activated
            | ChatViewEvent::ShowEarlier
            | ChatViewEvent::Mic
            | ChatViewEvent::StopDictation { .. } => {}
        }
    })
    .detach();
}
