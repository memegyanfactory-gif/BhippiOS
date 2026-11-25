// A release build is a GUI app: no console window behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod diagnostics;
mod fuzzy;
mod notify;
mod perf;
mod prefs;
mod shell;
mod shortcuts;
mod smoke;
mod workspace;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use bhippi_adapters::{
    AcpAdapter, AcpAgentConfig, ClaudeAdapter, CodexAdapter, builtin_acp_agents,
};
use bhippi_core::{Core, SharedStore};
use bhippi_protocol::AgentAdapter;
use bhippi_store::Store;
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

use crate::shell::Shell;
use crate::workspace::{DEMO_AGENT, Workspace};

/// `--smoke`: boot against a throwaway data folder, hold a real conversation
/// with the demo agent through the same path the UI uses, print a
/// `SMOKE {json}` report, and exit non-zero on failure.
struct Launch {
    data_dir: PathBuf,
    /// `--smoke` or `--perf`: a throwaway data folder and a fixed-size window.
    smoke: bool,
    /// `--perf`: the frame-time benchmark instead of the smoke checks.
    perf: bool,
}

fn parse_launch() -> Result<Launch> {
    let perf = std::env::args().any(|arg| arg == "--perf");
    let smoke = perf || std::env::args().any(|arg| arg == "--smoke");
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
    Ok(Launch { data_dir, smoke, perf })
}

/// The folder holding `wallpapers/`: `BHIPPI_ASSETS`, else `assets` next to the
/// executable or in one of its parent folders (which finds the repo's copy in development).
fn find_assets() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("BHIPPI_ASSETS") {
        return Some(PathBuf::from(dir));
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("assets"))
        .find(|dir| dir.join("wallpapers").is_dir())
}

/// The demo agent's executable, when it sits next to this one.
fn demo_agent_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(format!("bhippi-fake-agent{}", std::env::consts::EXE_SUFFIX));
    path.is_file().then_some(path)
}

/// Every adapter the app knows, and the agent new chats get by default.
fn adapters() -> (Vec<Arc<dyn AgentAdapter>>, String) {
    let mut adapters: Vec<Arc<dyn AgentAdapter>> =
        vec![Arc::new(ClaudeAdapter::new()), Arc::new(CodexAdapter::new())];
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

/// `--mcp-bridge <url>`: run as a stdio MCP server forwarding to the app's
/// HTTP server (started by agents that only speak stdio), then exit.
fn run_mcp_bridge() -> Option<Result<()>> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--mcp-bridge")?;
    let url = args.get(at + 1).cloned().unwrap_or_default();
    let token = std::env::var(bhippi_mcp::TOKEN_ENV).unwrap_or_default();
    Some(bhippi_mcp::bridge::run(&url, &token).context("the MCP bridge stopped"))
}

/// `bhippi.old.exe --update-guard <bhippi.exe>`: after an update was swapped
/// in, start the new version and roll back if it does not come up. No window.
fn run_update_guard() -> Option<()> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == bhippi_updater::apply::GUARD_ARG)?;
    let exe = PathBuf::from(args.get(at + 1)?);
    let outcome = bhippi_updater::apply::run_guard(&exe);
    eprintln!("update guard: {outcome:?}");
    Some(())
}

/// Tidies after an update (or a rolled-back one). The smoke run leaves the
/// exe's folder alone.
fn update_startup(smoke: bool) -> bhippi_updater::StartupState {
    if smoke {
        return bhippi_updater::StartupState::Normal;
    }
    match std::env::current_exe() {
        Ok(exe) => bhippi_updater::apply::on_start(&exe, bhippi_updater::CURRENT_VERSION),
        Err(_) => bhippi_updater::StartupState::Normal,
    }
}

fn main() -> Result<()> {
    if let Some(result) = run_mcp_bridge() {
        return result;
    }
    if run_update_guard().is_some() {
        return Ok(());
    }
    // The built-in browser's pages are native child windows. GPUI's default
    // DirectComposition surface is drawn above child windows and would hide
    // them, so the window uses a plain swap chain instead.
    if std::env::var_os("GPUI_DISABLE_DIRECT_COMPOSITION").is_none() {
        // SAFETY: nothing else runs yet; no other thread reads the environment.
        unsafe { std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1") };
    }
    let launch = parse_launch()?;
    diagnostics::init(&launch.data_dir);
    if !launch.smoke {
        diagnostics::log(&format!("Bhippi OS {} started", env!("CARGO_PKG_VERSION")));
    }
    let startup = update_startup(launch.smoke);
    let store =
        Store::open(&launch.data_dir.join("bhippi.db")).context("could not open the database")?;
    let store: SharedStore = Arc::new(Mutex::new(store));

    let (adapters, default_agent) = adapters();
    let (core, updates) =
        Core::new(store.clone(), adapters).context("could not start the session runtime")?;

    let (smoke_run, smoke_dir) = (launch.smoke, launch.data_dir.clone());
    Application::new().with_assets(shell::art::AppAssets).run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        workspace::init(cx);
        bhippi_terminal::init(cx);
        shell::menu::init(cx);
        shell::orchestrator::init(cx);

        let options = if launch.smoke {
            // The smoke run keeps a fixed-size framed window, so its screenshots compare.
            let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Bhippi OS".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(900.), px(560.))),
                app_id: Some("BhippiOS".into()),
                ..Default::default()
            }
        } else {
            // Borderless and full screen on the monitor under the pointer (the
            // one being used), else the primary one: no title bar and no window
            // buttons. The Bhippi menu, Ctrl+Q and Alt+F4 quit; Ctrl+H
            // minimises. Moved to another monitor, it fills that one (Shell).
            let under_pointer = bhippi_computer::monitor::under_cursor().map(|m| m.index);
            let display = under_pointer
                .and_then(|ix| cx.displays().into_iter().find(|d| u32::from(d.id()) as usize == ix))
                .or_else(|| cx.primary_display());
            let bounds = display
                .as_ref()
                .map(|d| d.bounds())
                .unwrap_or_else(|| Bounds::centered(None, size(px(1360.), px(860.)), cx));
            WindowOptions {
                window_bounds: Some(WindowBounds::Fullscreen(bounds)),
                titlebar: None,
                display_id: display.map(|d| d.id()),
                is_resizable: false,
                app_id: Some("BhippiOS".into()),
                ..Default::default()
            }
        };

        let smoke_store = store.clone();
        let smoke_agent = default_agent.clone();
        let shell_store = store.clone();
        let assets = find_assets();
        let data_dir = launch.data_dir.clone();
        let opened = cx.open_window(options, |window, cx| {
            // `project_create` from the Orchestrator uses the Projects folder setting.
            let root_store = store.clone();
            let projects_root = Arc::new(move || shell::projects_root(&root_store));
            // Computer use for the Orchestrator: off until Settings › Computer use.
            let computer = shell::computer::controller(store.clone());
            // The browser's tabs are child windows of this window.
            let (web, mcp) = browser::start(
                &data_dir,
                browser::window_hwnd(window),
                store.clone(),
                &core,
                projects_root,
                Some(computer.clone()),
            );
            let workspace = cx.new(|cx| {
                Workspace::new(store, core, updates, default_agent, &data_dir, window, cx)
            });
            cx.new(|cx| {
                let mut shell =
                    Shell::new(shell_store, workspace, assets, web, !smoke_run, window, cx);
                shell.set_mcp(mcp);
                shell.set_quiet(smoke_run);
                shell.set_computer(computer, window, cx);
                shell.load_dock_apps(cx);
                // The smoke run never starts voice, so it never opens the mic.
                if !smoke_run {
                    shell.start_voice(window, cx);
                    // Double-tap Ctrl Everywhere's keyboard hook (if turned on);
                    // never in the smoke run.
                    shell.allow_global_ctrl(window, cx);
                }
                // Offline (BHIPPI_OFFLINE) and the smoke run make no requests.
                shell.start_updates(startup, smoke_run, cx);
                shell
            })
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

        if launch.perf {
            perf::enable();
            perf::run(window, smoke_store, launch.data_dir.clone(), cx);
        } else if launch.smoke {
            smoke::run(window, smoke_store, smoke_agent, launch.data_dir.clone(), cx);
        }
    });
    if smoke_run {
        // Everything the run opened is closed by now; the data folder was a throwaway.
        let _ = std::fs::remove_dir_all(&smoke_dir);
        std::process::exit(smoke::EXIT_CODE.load(std::sync::atomic::Ordering::SeqCst));
    }
    Ok(())
}
