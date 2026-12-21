//! Made-up projects, agents that never run, and a long chat, for the phone
//! app's demo and its measurements.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use bhippi_core::{ChatHub, Core, SharedStore};
use bhippi_phone::{FrameTap, GameState, PhoneApp, Pick, PickerInput, ViewInput};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, ChatStatus, Install, LimitWindow,
    LimitsSnapshot, ModelInfo, PlanItem, PlanItemStatus, SessionHandle, StartOptions, ToolKind,
};
use bhippi_ui::composer::{
    ComposerChoice, ProviderAccount, ProviderOption, ProviderStatus, TileUsage, favorite_key,
};

pub struct Named(pub &'static str, pub &'static str);

#[async_trait]
impl AgentAdapter for Named {
    fn id(&self) -> &str {
        self.0
    }
    fn display_name(&self) -> &str {
        self.1
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn detect(&self) -> Option<Install> {
        None
    }
    async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
        if std::env::var_os("BHIPPI_PHONE_ECHO").is_some() {
            let (commands, rx) = async_channel::unbounded();
            let (tx, events) = async_channel::unbounded();
            tokio::spawn(async move {
                let _ = tx.send(AgentEvent::SessionReady { native_session_id: None }).await;
                let mut turn = 0;
                while let Ok(bhippi_protocol::SessionCommand::Send(input)) = rx.recv().await {
                    turn += 1;
                    let _ = tx.send(AgentEvent::Status { status: ChatStatus::Running }).await;
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    let line = input
                        .text
                        .lines()
                        .rev()
                        .find(|s| s.trim() == "Phone check")
                        .unwrap_or_default();
                    let _ = tx.send(reply(&format!("echo-{turn}"), &format!("Echo: {line}"))).await;
                    let _ = tx.send(AgentEvent::Status { status: ChatStatus::Idle }).await;
                }
            });
            return Ok(SessionHandle { commands, events });
        }
        Err(AdapterError::NotInstalled(self.1.into()))
    }
}

pub struct NoVoice;

impl bhippi_phone::VoiceBackend for NoVoice {
    fn engine(&self) -> Result<Box<dyn bhippi_voice::SpeechToText>, String> {
        Err("No speech engine in the demo.".into())
    }
    fn phrases(&self) -> (String, String, f32) {
        ("Chamunda".into(), "Chamunda stop".into(), 0.5)
    }
    fn synthesize(&self, _: &str) -> Result<Vec<u8>, String> {
        Err("No voice in the demo.".into())
    }
}

pub struct NoInput;

impl bhippi_phone::InputSink for NoInput {
    fn desktop_ready(&self) -> bool {
        true
    }
    fn run(&self, _: &bhippi_phone::input::Action) -> Result<(), String> {
        Ok(())
    }
}

fn tool(id: &str, kind: ToolKind, title: &str, input: Option<&str>) -> AgentEvent {
    AgentEvent::ToolStart {
        tool_call_id: id.into(),
        kind,
        title: title.into(),
        input: input.map(str::to_string),
    }
}

fn end(id: &str) -> AgentEvent {
    AgentEvent::ToolEnd { tool_call_id: id.into(), ok: true, output: None }
}

pub fn user(id: &str, text: &str) -> AgentEvent {
    AgentEvent::UserMessage { message_id: id.into(), text: text.into(), files: vec![] }
}

pub fn reply(id: &str, text: &str) -> AgentEvent {
    AgentEvent::MessageDone { message_id: id.into(), text: text.into() }
}

pub fn fill(store: &SharedStore, root: &std::path::Path) -> std::io::Result<()> {
    let mut s = store.lock().unwrap();
    let err = |e: bhippi_store::StoreError| std::io::Error::other(e.to_string());
    let atlas = s.add_project(&root.join("Atlas").to_string_lossy()).map_err(err)?;
    let shop = s.add_project(&root.join("Shop").to_string_lossy()).map_err(err)?;
    let notes = s.add_project(&root.join("Field Notes").to_string_lossy()).map_err(err)?;
    s.set_project_avatar(&shop.id, Some("builtin:12")).map_err(err)?;

    let mercury = s.create_chat(&atlas.id, "claude").map_err(err)?;
    s.rename_chat(&mercury.id, "Fix the login redirect").map_err(err)?;
    s.append_events(
        &mercury.id,
        &[
            user("u1", "The login page sends people back to /home instead of where they came from. Fix it and add a test."),
            tool("t1", ToolKind::Search, "redirect", Some(r#"{"pattern":"redirect_to","path":"src"}"#)),
            end("t1"),
            tool("t2", ToolKind::Read, "src/auth/login.rs", None),
            end("t2"),
            AgentEvent::MessageDone {
                message_id: "a1".into(),
                text: "Found it: `login.rs` drops the `next` parameter before redirecting. I'll keep it and check it is a local path.".into(),
            },
            tool("t3", ToolKind::Edit, "src/auth/login.rs", Some("@@\n-    redirect(\"/home\")\n+    redirect(safe_next(&next))\n+    // only local paths\n")),
            end("t3"),
            tool("t4", ToolKind::Bash, "cargo test auth", Some(r#"{"command":"cargo test auth","description":"Running the auth tests"}"#)),
            AgentEvent::Status { status: ChatStatus::Running },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&mercury.id, ChatStatus::Running).map_err(err)?;

    let venus = s.create_chat(&atlas.id, "codex").map_err(err)?;
    s.rename_chat(&venus.id, "Upgrade the HTTP client").map_err(err)?;
    s.append_events(
        &venus.id,
        &[
            user("u1", "Move us to the new HTTP client version."),
            tool("t1", ToolKind::Bash, "cargo update -p reqwest", None),
            end("t1"),
            AgentEvent::ApprovalRequest {
                approval_id: "ap1".into(),
                tool_call_id: None,
                kind: ToolKind::Bash,
                title: "Run cargo build --release".into(),
                detail: Some("cargo build --release".into()),
            },
            AgentEvent::Status { status: ChatStatus::Waiting },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&venus.id, ChatStatus::Waiting).map_err(err)?;

    let earth = s.create_chat(&atlas.id, "claude").map_err(err)?;
    s.rename_chat(&earth.id, "Write the release notes").map_err(err)?;
    s.append_events(
        &earth.id,
        &[
            user("u1", "Draft release notes for 2.4."),
            AgentEvent::PlanUpdate {
                items: vec![
                    PlanItem { content: "Read the merged PRs".into(), status: PlanItemStatus::Completed, active_form: None },
                    PlanItem { content: "Group them by area".into(), status: PlanItemStatus::Completed, active_form: None },
                    PlanItem { content: "Write the notes".into(), status: PlanItemStatus::Completed, active_form: None },
                ],
            },
            reply("a1", "Release notes are in `CHANGELOG.md`:\n\n- **Login** keeps you on the page you came from\n- **Search** is 3× faster on big projects\n- Fixed a crash when a project folder is renamed"),
            AgentEvent::Status { status: ChatStatus::Done },
        ],
    )
    .map_err(err)?;
    s.set_chat_status(&earth.id, ChatStatus::Done).map_err(err)?;

    let mars = s.create_chat(&shop.id, "claude").map_err(err)?;
    s.rename_chat(&mars.id, "Checkout page layout").map_err(err)?;
    s.append_events(
        &mars.id,
        &[
            user("u1", "Tidy the checkout page on phones."),
            reply("a1", "Done — the summary card now stacks under the form below 600 px."),
        ],
    )
    .map_err(err)?;
    let jupiter = s.create_chat(&notes.id, "claude").map_err(err)?;
    s.append_events(
        &jupiter.id,
        &[
            user("u1", "Summarise this week's notes."),
            reply("a1", "Three themes this week: onboarding, pricing, and the iOS beta."),
        ],
    )
    .map_err(err)?;
    Ok(())
}

/// Turns of the long chat; each is a question, six steps and a reply.
pub const TURNS: usize = 400;

fn turn(n: usize) -> Vec<AgentEvent> {
    let mut out = vec![user(
        &format!("lu{n}"),
        &format!(
            "Step {n}: the export still drops the last row when the filter is on. Look at why and fix it."
        ),
    )];
    for t in 0..6 {
        let id = format!("lt{n}-{t}");
        let (kind, title) = match t % 3 {
            0 => (ToolKind::Read, format!("src/export/part_{}.rs", n % 17)),
            1 => (ToolKind::Edit, format!("src/export/part_{}.rs", n % 17)),
            _ => (ToolKind::Bash, format!("cargo test export_{n}_{t}")),
        };
        out.push(tool(&id, kind, &title, None));
        let output = (0..30)
            .map(|l| format!("test export::part_{l}::keeps_row_{} ... ok", n * 31 + l * t))
            .collect::<Vec<_>>()
            .join("\n");
        out.push(AgentEvent::ToolEnd { tool_call_id: id, ok: true, output: Some(output) });
    }
    out.push(reply(
        &format!("la{n}"),
        &format!(
            "The filter was applied after the page was cut, so **row {n}** fell off the end.\n\n\
             - `cut_page` now runs last\n- the count comes from the filtered rows\n\
             - a new test covers an odd number of rows\n\n```rust\nlet rows = filter(rows, &query);\n\
             let page = cut_page(&rows, {n}, PAGE);\nassert_eq!(page.len(), expected);\n```\n\n\
             All the export tests pass. The slowest part is still reading the file twice; \
             reading it once and keeping the header would save about a third of the time.",
        ),
    ));
    out
}

/// A project with one very long chat and 24 more chats of a fair length.
/// Returns the project's and the long chat's ids.
pub fn fill_long(store: &SharedStore, root: &std::path::Path) -> std::io::Result<(String, String)> {
    let mut s = store.lock().unwrap();
    let err = |e: bhippi_store::StoreError| std::io::Error::other(e.to_string());
    let big = s.add_project(&root.join("Big").to_string_lossy()).map_err(err)?;
    let mut long = String::new();
    for c in 0..25 {
        let chat =
            s.create_chat(&big.id, if c % 2 == 0 { "claude" } else { "codex" }).map_err(err)?;
        s.rename_chat(&chat.id, &format!("Export work {c}")).map_err(err)?;
        let turns = if c == 24 { TURNS } else { 40 };
        let events: Vec<AgentEvent> = (0..turns).flat_map(turn).collect();
        s.append_events(&chat.id, &events).map_err(err)?;
        s.set_chat_status(&chat.id, ChatStatus::Done).map_err(err)?;
        long = chat.id;
    }
    Ok((big.id, long))
}

/// One working turn as an agent streams it, about four seconds: 12 steps,
/// then a reply of 600 pieces 5 ms apart.
pub fn stream_turn(hub: &ChatHub, chat: &str, n: usize) {
    hub.record_event(chat, AgentEvent::Status { status: ChatStatus::Running });
    hub.record_event(chat, user(&format!("su{n}"), "And once more, please."));
    for t in 0..12 {
        let id = format!("st{n}-{t}");
        hub.record_event(chat, AgentEvent::Activity { text: Some(format!("Checking part {t}")) });
        hub.record_event(chat, tool(&id, ToolKind::Bash, &format!("cargo test part_{t}"), None));
        std::thread::sleep(Duration::from_millis(60));
        let output = "test export::keeps_row ... ok\n".repeat(50);
        hub.record_event(
            chat,
            AgentEvent::ToolEnd { tool_call_id: id, ok: true, output: Some(output) },
        );
    }
    let (id, mut text) = (format!("sa{n}"), String::new());
    for p in 0..600 {
        let piece = if p % 40 == 39 { "\n\n- a point " } else { "some words " };
        text.push_str(piece);
        hub.record_event(
            chat,
            AgentEvent::MessageDelta { message_id: id.clone(), text: piece.into() },
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    hub.record_event(chat, AgentEvent::MessageDone { message_id: id, text });
    hub.record_event(chat, AgentEvent::Status { status: ChatStatus::Done });
}

/// A window made up: several accounts with usage, and a scene that turns.
pub struct DemoApp {
    picker: Mutex<PickerInput>,
    frames: Arc<FrameTap>,
    scene: Arc<Mutex<Scene>>,
}

struct Scene {
    watched: bool,
    run: &'static str,
    selected: Option<&'static str>,
    turn: f32,
    tilt: f32,
    slide: (f32, f32),
    near: f32,
    ball: (f32, f32),
    dirty: bool,
}

fn model(id: &str, name: &str, about: &str, efforts: &[&str], is_default: bool) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        display_name: name.into(),
        description: Some(about.into()),
        reasoning_efforts: efforts.iter().map(|e| (*e).to_string()).collect(),
        is_default,
        default_effort: None,
    }
}

fn provider(
    id: &str,
    name: &str,
    account: Option<(&str, &str)>,
    used: Option<f64>,
    models: Vec<ModelInfo>,
) -> ProviderOption {
    let soon = bhippi_protocol::now_ms() / 1000;
    let window = |kind: &str, label: &str, used_pct: f64, hours: i64| LimitWindow {
        kind: kind.into(),
        label: label.into(),
        used_pct,
        resets_at: Some(soon + hours * 3600),
    };
    ProviderOption {
        id: id.to_string().into(),
        name: name.to_string().into(),
        status: ProviderStatus::Ready,
        update: None,
        models,
        account: account.map(|(badge, label)| ProviderAccount {
            id: format!("{id}-{badge}").into(),
            label: label.to_string().into(),
            badge: badge.to_string().into(),
        }),
        usage: used.map(|used| {
            TileUsage(LimitsSnapshot {
                agent_id: id.into(),
                plan: None,
                windows: vec![
                    window("five_hour", "5-hour limit", used * 0.4, 3),
                    window("weekly", "Weekly · all models", used, 60),
                ],
                updated_at_ms: soon * 1000,
            })
        }),
    }
}

impl DemoApp {
    pub fn start() -> Arc<Self> {
        const LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
        let claude = || {
            vec![
                model("large", "Large model", "For the hardest work", &LEVELS, true),
                model(
                    "middle",
                    "Middle model",
                    "Quick and capable for most work",
                    &LEVELS[..3],
                    false,
                ),
                model("little", "Little model", "Fastest answers", &[], false),
                model(
                    "large-1m",
                    "Large model (1M context)",
                    "For very long sessions; uses the limits faster",
                    &LEVELS,
                    false,
                ),
            ]
        };
        let mut grok = provider("grok", "Grok Build", None, None, vec![]);
        grok.status = ProviderStatus::SignedOut;
        let mut opencode = provider("opencode", "OpenCode", None, None, vec![]);
        opencode.update = Some("1.2.0".into());
        let providers = vec![
            provider("claude", "Claude Code", Some(("1", "Work")), Some(79.4), claude()),
            provider("claude", "Claude Code", Some(("2", "Home")), Some(34.), claude()),
            provider(
                "codex",
                "Codex",
                None,
                Some(93.2),
                vec![
                    model("code-a", "Code model A", "Latest coding model", &LEVELS[..4], true),
                    model("code-b", "Code model B", "Smaller and faster", &LEVELS[..3], false),
                ],
            ),
            provider(
                "antigravity",
                "Antigravity",
                None,
                Some(12.),
                vec![model("gem", "Gem model", "Everyday work", &LEVELS[..2], true)],
            ),
            opencode,
            grok,
        ];
        let app = Arc::new(Self {
            picker: Mutex::new(PickerInput {
                providers,
                choice: ComposerChoice {
                    agent_id: "claude".into(),
                    model: Some("large".into()),
                    effort: Some("high".into()),
                    mode: Default::default(),
                    account: Some("claude-1".into()),
                },
                favorites: vec![favorite_key("claude", "middle"), favorite_key("codex", "code-a")],
                started: true,
            }),
            frames: Arc::default(),
            scene: Arc::new(Mutex::new(Scene {
                watched: false,
                run: "stopped",
                selected: None,
                turn: 0.5,
                tilt: 0.45,
                slide: (0., 0.),
                near: 1.,
                ball: (0.5, 0.5),
                dirty: true,
            })),
        });
        let (frames, scene) = (app.frames.clone(), app.scene.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(16));
                let mut s = scene.lock().unwrap();
                if !s.watched || !(s.dirty || s.run == "playing") {
                    continue;
                }
                s.dirty = false;
                if s.run == "playing" {
                    s.turn += 0.02;
                }
                let picture = draw(&s);
                drop(s);
                frames.put(WIDE, HIGH, Arc::new(picture));
            }
        });
        app
    }
}

const WIDE: u32 = 1280;
const HIGH: u32 = 720;

/// A floor of squares, three boxes and a ball, seen from where the fingers
/// put the camera.
fn draw(s: &Scene) -> Vec<u8> {
    let (sin, cos) = s.turn.sin_cos();
    let (down, level) = s.tilt.clamp(0.1, 1.4).sin_cos();
    let far = 7. / s.near;
    let mut out = Vec::with_capacity((WIDE * HIGH * 4) as usize);
    let ball = ((s.ball.0 - 0.5) * 5., (s.ball.1 - 0.5) * 5.);
    let eye = [-sin * level * far + s.slide.0, down * far, -cos * level * far + s.slide.1];
    let boxes = [
        ([-1.6, 0., 0.4], [210, 110, 80]),
        ([0.4, 0., -0.8], [90, 150, 220]),
        ([1.5, 0., 1.4], [120, 190, 110]),
    ];
    for y in 0..HIGH {
        let v = 0.5 - (y as f32 + 0.5) / HIGH as f32;
        for x in 0..WIDE {
            let u = ((x as f32 + 0.5) / WIDE as f32 - 0.5) * 16. / 9.;
            // Forward, right and up of the camera.
            let f = [sin * level, -down, cos * level];
            let up = [sin * down, level, cos * down];
            let d: [f32; 3] = std::array::from_fn(|i| f[i] + u * [cos, 0., -sin][i] + v * up[i]);
            let mut near = f32::MAX;
            let mut colour = [150. - 60. * v, 170. - 40. * v, 200.];
            if d[1] < 0. {
                let t = -eye[1] / d[1];
                let (px, pz) = (eye[0] + d[0] * t, eye[2] + d[2] * t);
                if px.abs() < 6. && pz.abs() < 6. {
                    near = t;
                    let odd = (px.floor() as i32 + pz.floor() as i32) & 1 == 0;
                    let shade = if (px - ball.0).hypot(pz - ball.1) < 0.45 {
                        40.
                    } else if odd {
                        92.
                    } else {
                        74.
                    };
                    colour = [shade, shade + 4., shade + 10.];
                }
            }
            for (ix, (at, rgb)) in boxes.iter().enumerate() {
                let (mut a, mut b, mut face) = (0f32, f32::MAX, 0);
                for i in 0..3 {
                    let (lo, hi) = (
                        at[i] - if i == 1 { 0. } else { 0.5 },
                        at[i] + if i == 1 { 1. } else { 0.5 },
                    );
                    let (t0, t1) = ((lo - eye[i]) / d[i], (hi - eye[i]) / d[i]);
                    if t0.min(t1) > a {
                        (a, face) = (t0.min(t1), i);
                    }
                    b = b.min(t0.max(t1));
                }
                if a < b && a < near {
                    near = a;
                    let light = [0.8, 1.1, 0.6][face]
                        + if s.selected.is_some() && ix == 0 { 0.25 } else { 0. };
                    colour = rgb.map(|c| c as f32 * light);
                }
            }
            out.extend([colour[2], colour[1], colour[0], 255.].map(|c| c.clamp(0., 255.) as u8));
        }
    }
    out
}

impl PhoneApp for DemoApp {
    fn picker(&self, _: &str) -> Result<PickerInput, String> {
        Ok(self.picker.lock().unwrap().clone())
    }
    fn choose(&self, _: &str, pick: &Pick) -> Result<(), String> {
        let choice = &mut self.picker.lock().unwrap().choice;
        choice.agent_id = pick.agent.clone().into();
        choice.account = pick.account.clone().map(Into::into);
        (choice.model, choice.effort) = (pick.model.clone(), pick.effort.clone());
        Ok(())
    }
    fn favorite(&self, agent: &str, model: &str) -> Result<(), String> {
        let (key, all) = (favorite_key(agent, model), &mut self.picker.lock().unwrap().favorites);
        match all.iter().position(|k| *k == key) {
            Some(ix) => drop(all.remove(ix)),
            None => all.push(key),
        }
        Ok(())
    }
    fn viewport(&self) -> Arc<FrameTap> {
        self.frames.clone()
    }
    fn watched(&self, on: bool) {
        let mut s = self.scene.lock().unwrap();
        (s.watched, s.dirty) = (on, true);
        self.tell(&s);
    }
    fn view(&self, input: ViewInput) {
        let mut s = self.scene.lock().unwrap();
        s.dirty = true;
        match input {
            ViewInput::Play => s.run = "playing",
            ViewInput::Pause => s.run = "paused",
            ViewInput::Stop => s.run = "stopped",
            ViewInput::Orbit { dx, dy } => {
                s.turn += dx * 0.0065;
                s.tilt += dy * 0.0065;
            }
            ViewInput::Pan { dx, dy } => s.slide = (s.slide.0 - dx * 0.01, s.slide.1 + dy * 0.01),
            ViewInput::Zoom { by } => s.near = (s.near * by).clamp(0.3, 4.),
            ViewInput::Tap { .. } => s.selected = Some("Crate_01"),
            ViewInput::Touch { x, y, .. } => s.ball = (x, 1. - y),
            ViewInput::Open | ViewInput::Focus => {}
        }
        self.tell(&s);
    }
}

impl DemoApp {
    fn tell(&self, s: &Scene) {
        self.frames.set_state(GameState {
            run: s.run,
            name: "Beacon Reach".into(),
            message: None,
            selected: s.selected.map(Into::into),
        });
    }
}

/// The agents that are listed but never start.
pub fn adapters() -> Vec<Arc<dyn AgentAdapter>> {
    vec![Arc::new(Named("claude", "Claude Code")), Arc::new(Named("codex", "Codex"))]
}

/// Feeds the server what the core tells the app, as the workspace does.
pub fn forward(
    updates: async_channel::Receiver<bhippi_core::CoreUpdate>,
    tap: std::sync::mpsc::SyncSender<bhippi_phone::Tap>,
) {
    std::thread::spawn(move || {
        while let Ok(update) = updates.recv_blocking() {
            let _ = tap.try_send(bhippi_phone::Tap::Update(update));
        }
    });
}

pub fn core(
    store: &SharedStore,
) -> std::io::Result<(Core, async_channel::Receiver<bhippi_core::CoreUpdate>)> {
    Core::new(store.clone(), adapters())
}

/// The desktop's rich demo chat (every kind of markdown, then live tasks),
/// for putting the phone and the desktop side by side.
pub fn fill_rich(store: &SharedStore, root: &std::path::Path) -> std::io::Result<String> {
    let mut s = store.lock().unwrap();
    let err = |e: bhippi_store::StoreError| std::io::Error::other(e.to_string());
    let project = s.add_project(&root.join("Rendering").to_string_lossy()).map_err(err)?;
    let chat = s.create_chat(&project.id, "claude").map_err(err)?;
    s.rename_chat(&chat.id, "Export drops the last row").map_err(err)?;
    let events: Vec<AgentEvent> = bhippi_ui::chat_view::rich_turns(bhippi_protocol::now_ms())
        .into_iter()
        .map(|(event, _)| event)
        .collect();
    s.append_events(&chat.id, &events).map_err(err)?;
    s.set_chat_status(&chat.id, ChatStatus::Running).map_err(err)?;
    Ok(chat.id)
}
