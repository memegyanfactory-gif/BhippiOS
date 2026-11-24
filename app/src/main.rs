// A release build is a GUI app: no console window behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod workspace;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use bhippi_adapters::{AcpAdapter, AcpAgentConfig, ClaudeAdapter, builtin_acp_agents};
use bhippi_core::{Core, SharedStore};
use bhippi_protocol::{AgentAdapter, AgentEvent, ChatStatus};
use bhippi_store::Store;
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};

use crate::workspace::{DEMO_AGENT, Workspace};

/// `--smoke`: boot against a throwaway data folder, hold a real conversation
/// with the demo agent through the same path the UI uses, print a
/// `SMOKE {json}` report, and exit non-zero on failure.
struct Launch {
    data_dir: PathBuf,
    smoke: bool,
}

fn parse_launch() -> Result<Launch> {
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    let data_dir = if smoke {
        std::env::temp_dir().join(format!("bhippi-smoke-{}", std::process::id()))
    } else if let Some(dir) = std::env::var_os("BHIPPI_DATA_DIR") {
        PathBuf::from(dir)
    } else {
        let base = std::env::var_os("APPDATA").context("APPDATA is not set")?;
        PathBuf::from(base).join("BhippiOS")
    };
    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("could not create {}", data_dir.display()))?;
    Ok(Launch { data_dir, smoke })
}

/// The demo agent's executable, when it sits next to this one.
fn demo_agent_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(format!("bhippi-fake-agent{}", std::env::consts::EXE_SUFFIX));
    path.is_file().then_some(path)
}

/// Every adapter the app knows, and the agent new chats get by default.
fn adapters() -> (Vec<Arc<dyn AgentAdapter>>, String) {
    let mut adapters: Vec<Arc<dyn AgentAdapter>> = vec![Arc::new(ClaudeAdapter::new())];
    adapters.extend(
        builtin_acp_agents()
            .into_iter()
            .map(|config| Arc::new(AcpAdapter::new(config)) as Arc<dyn AgentAdapter>),
    );

    // Until the agent picker exists, new chats use the demo agent when it is present.
    let mut default_agent = "claude".to_string();
    if let Some(path) = demo_agent_path() {
        let config = AcpAgentConfig::new(
            DEMO_AGENT,
            "Demo agent",
            path.to_string_lossy(),
            Vec::<String>::new(),
        );
        adapters.push(Arc::new(AcpAdapter::new(config)));
        default_agent = DEMO_AGENT.to_string();
    }
    (adapters, default_agent)
}

fn main() -> Result<()> {
    let launch = parse_launch()?;
    let store =
        Store::open(&launch.data_dir.join("bhippi.db")).context("could not open the database")?;
    let store: SharedStore = Arc::new(Mutex::new(store));

    let (adapters, default_agent) = adapters();
    let (core, updates) =
        Core::new(store.clone(), adapters).context("could not start the session runtime")?;

    Application::new().run(move |cx: &mut App| {
        bhippi_ui::init(cx);

        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Bhippi OS".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(900.), px(560.))),
            app_id: Some("BhippiOS".into()),
            ..Default::default()
        };

        let smoke_store = store.clone();
        let smoke_agent = default_agent.clone();
        let opened = cx.open_window(options, |window, cx| {
            cx.new(|cx| Workspace::new(store, core, updates, default_agent, window, cx))
        });
        let window = match opened {
            Ok(window) => window,
            Err(err) => {
                eprintln!("could not open the window: {err:#}");
                cx.quit();
                return;
            }
        };

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);

        if launch.smoke {
            run_smoke(window, smoke_store, smoke_agent, launch.data_dir.clone(), cx);
        }
    });
    Ok(())
}

fn run_smoke(
    window: WindowHandle<Workspace>,
    store: SharedStore,
    default_agent: String,
    data_dir: PathBuf,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        let timer = move |ms| executor.timer(Duration::from_millis(ms));
        // Let the first frame land so a rendering panic would surface before the checks.
        timer(400).await;

        let mut failures: Vec<String> = Vec::new();
        // The demo agent unless a real one is named on purpose (that spends the account's usage).
        let agent = std::env::var("BHIPPI_SMOKE_AGENT").unwrap_or_else(|_| DEMO_AGENT.to_string());
        if agent == DEMO_AGENT && default_agent != DEMO_AGENT {
            failures.push("the demo agent executable is not next to the app".into());
        }
        let chat_agent = agent.clone();

        let project_dir = data_dir.join("Demo Project");
        let _ = std::fs::create_dir_all(&project_dir);

        // Set up a project and two chats, then send a message the way the composer does.
        let setup = window.update(cx, |workspace, _, cx| {
            workspace.set_default_agent(&chat_agent);
            let project = workspace.add_project(&project_dir.to_string_lossy());
            let project_id = project.as_ref().map(|p| p.id.clone()).unwrap_or_default();
            let first = workspace.create_chat(&project_id, cx).map(|c| c.planet_name);
            let second = workspace.create_chat(&project_id, cx);
            let names = (first, second.as_ref().map(|c| c.planet_name.clone()));

            // A failed action must surface as a visible error, not vanish.
            let bad = workspace.create_chat("no-such-project", cx).is_some();
            let shown_error = workspace.error().map(str::to_string);

            // The failed attempt must not have moved the selection off the second chat.
            let sent = workspace.send_message("hello from the smoke run".into());
            cx.notify();
            (project.map(|p| p.name), names, bad, shown_error, sent, second.map(|c| c.id))
        });
        let Ok((project, names, bad, shown_error, sent, chat_id)) = setup else {
            println!("SMOKE {}", serde_json::json!({ "failures": ["window closed during setup"] }));
            std::process::exit(1);
        };
        let chat_id = chat_id.unwrap_or_default();

        if project.as_deref() != Some("Demo Project") {
            failures.push(format!("unexpected project: {project:?}"));
        }
        if (names.0.as_deref(), names.1.as_deref()) != (Some("Sun"), Some("Mercury")) {
            failures.push(format!("unexpected chat names: {names:?}"));
        }
        if bad || shown_error.is_none() {
            failures.push("creating a chat in an unknown project did not report an error".into());
        }
        if !sent {
            failures.push("the message could not be sent: no active chat".into());
        }

        // Wait for the agent's reply to come back through core -> store -> view.
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut view_state = (0usize, ChatStatus::Idle, ChatStatus::Idle);
        let mut saved: Vec<AgentEvent>;
        loop {
            timer(100).await;
            saved = store
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .list_events(&chat_id)
                .unwrap_or_default();
            let read = window.update(cx, |workspace, _, cx| {
                let transcript = workspace.chat_view().read(cx).transcript();
                let sidebar = workspace
                    .chats()
                    .iter()
                    .find(|c| c.id == chat_id)
                    .map(|c| c.status)
                    .unwrap_or_default();
                (transcript.len(), transcript.status(), sidebar)
            });
            if let Ok(state) = read {
                view_state = state;
            }
            let replied = saved.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. }));
            let settled = matches!(saved.last(), Some(AgentEvent::Status { status }) if *status != ChatStatus::Running);
            if (replied && settled) || Instant::now() > deadline {
                break;
            }
        }

        let reply = saved.iter().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.clone()),
            _ => None,
        });
        let saved_types: Vec<&str> = saved.iter().map(AgentEvent::type_name).collect();
        if reply.as_deref().is_none_or(str::is_empty) {
            failures.push(format!("no reply from the agent; saved events: {saved_types:?}"));
        }
        if !matches!(saved.first(), Some(AgentEvent::UserMessage { text, .. }) if text == "hello from the smoke run")
        {
            failures.push("the user's message was not saved first".into());
        }
        if saved.iter().any(|e| matches!(e, AgentEvent::MessageDelta { .. } | AgentEvent::Error { .. })) {
            failures.push(format!("unexpected saved events: {saved_types:?}"));
        }
        let (items, view_status, sidebar_status) = view_state;
        if items < 2 {
            failures.push(format!("the chat view shows {items} items, expected the message and a reply"));
        }
        if view_status != ChatStatus::Idle || sidebar_status != ChatStatus::Idle {
            failures.push(format!(
                "status did not settle: view {view_status:?}, sidebar {sidebar_status:?}"
            ));
        }

        let ok = failures.is_empty();
        println!(
            "SMOKE {}",
            serde_json::json!({
                "version": env!("CARGO_PKG_VERSION"),
                "project": project,
                "chats": [names.0, names.1],
                "shownError": shown_error,
                "agent": agent,
                "savedEvents": saved_types,
                "reply": reply,
                "viewItems": items,
                "failures": failures,
            })
        );

        // Keep the populated window up briefly so a screenshot can be taken.
        let hold =
            std::env::var("BHIPPI_SMOKE_HOLD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        if hold > 0 {
            // Show the agent list in the screenshot.
            let _ = window.update(cx, |workspace, _, cx| {
                workspace.open_agent_menu();
                cx.notify();
            });
        }
        timer(hold).await;

        // The database lives in the throwaway folder; close the window first so it is released.
        let _ = window.update(cx, |_, window, _| window.remove_window());
        timer(100).await;
        drop(store);
        let _ = std::fs::remove_dir_all(&data_dir);
        std::process::exit(if ok { 0 } else { 1 });
    })
    .detach();
}
