// A release build is a GUI app: no console window behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod diagnostics;
mod empty_states;
mod env_path;
mod fuzzy;
mod import_worker;
mod instance;
mod mobile;
mod mobile_preview;
mod notice;
mod notify;
mod perf;
mod pets;
mod picture_worker;
mod prefs;
mod private_browser;
mod shell;
mod shortcuts;
mod smoke;
mod smoke_drive;
#[cfg(feature = "press")]
mod smoke_press;
mod splash;
mod standalone;
mod terminal_launch;
mod tray;
mod videos;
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
    App, AppContext as _, Application, AsyncApp, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};

use crate::shell::Shell;
use crate::splash::steps::StepId;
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
    /// `--background` (the sign-in start): straight to the notification
    /// area, with no window and no splash.
    background: bool,
}

/// A fresh, empty data folder for a smoke run. The process id alone is not
/// enough: a run's folder can outlive it (the browser's profile is still
/// locked when the app removes it), Windows reuses ids, and a run that
/// started on an old run's database saw its projects and chats and failed.
fn smoke_data_dir(temp: &std::path::Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let base = format!("bhippi-smoke-{}-{nanos}", std::process::id());
    (0..)
        .map(|n| temp.join(if n == 0 { base.clone() } else { format!("{base}-{n}") }))
        .find(|dir| !dir.exists())
        .expect("an unused name")
}

fn parse_launch() -> Result<Launch> {
    let perf = std::env::args().any(|arg| arg == "--perf");
    let smoke = perf || std::env::args().any(|arg| arg == "--smoke");
    let data_dir = if smoke {
        smoke_data_dir(&std::env::temp_dir())
    } else if let Some(dir) = std::env::var_os("BHIPPI_DATA_DIR") {
        PathBuf::from(dir)
    } else {
        let base = std::env::var_os("APPDATA").context("APPDATA is not set")?;
        PathBuf::from(base).join("BhippiOS")
    };
    std::fs::create_dir_all(&data_dir)
        .with_context(|| format!("could not create {}", data_dir.display()))?;
    // Pasted and returned images outlive the temp folder's clean-ups.
    bhippi_protocol::set_media_root(&data_dir);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let background = !smoke && instance::is_background(&args);
    Ok(Launch { data_dir, smoke, perf, background })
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
        {
            let mut agents = builtin_acp_agents();
            agents.push(open_models_agent());
            agents
        }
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

/// Starting a program that turns out to be broken (a half-installed CLI)
/// must fail with an error the app shows, not with a Windows message box
/// that holds the starting thread until someone clicks OK.
fn quiet_launch_errors() {
    #[cfg(windows)]
    {
        const SEM_FAILCRITICALERRORS: u32 = 0x0001;
        const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetErrorMode(mode: u32) -> u32;
        }
        // SAFETY: sets this process's error mode; no pointers are involved.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
        }
    }
}

struct LocalModel {
    id: &'static str,
    name: &'static str,
    port: u16,
    source: &'static str,
}

const LOCAL_MODELS: &[LocalModel] = &[
    LocalModel {
        id: "qwen4",
        name: "Qwen4 35B A3B",
        port: 8080,
        source: "qwen4-35b-a3b/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf",
    },
    LocalModel {
        id: "qwen36",
        name: "Qwen3.6 35B A3B",
        port: 18081,
        source: "qwen3.6-35b-a3b/Qwen3.6-35B-A3B-UD-IQ4_XS.gguf",
    },
    LocalModel {
        id: "coder",
        name: "Qwen2.5 Coder 1.5B",
        port: 18082,
        source: "Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF:Q4_K_M",
    },
    LocalModel { id: "qwen3:4b", name: "Qwen3 4B", port: 11434, source: "Ollama" },
];

fn open_models_agent() -> AcpAgentConfig {
    let mut config = AcpAgentConfig::new("open-models", "Open Models", "opencode", ["acp"]);
    let mut providers = serde_json::Map::new();
    for m in LOCAL_MODELS {
        providers.insert(
            format!("bhippi-{}", m.port),
            serde_json::json!({
                "name":"Open Models", "npm":"@ai-sdk/openai-compatible",
                "options":{"baseURL":format!("http://127.0.0.1:{}/v1",m.port)},
                "models":{(m.id):{"name":m.name,"limit":{"context":16384,"output":4096}}}
            }),
        );
    }
    let settings = serde_json::json!({"provider":providers,"enabled_providers":providers.keys().collect::<Vec<_>>(),"model":"bhippi-8080/qwen4","small_model":"bhippi-8080/qwen4"});
    config.env.push(("OPENCODE_CONFIG_CONTENT".into(), settings.to_string()));
    config
}

#[test]
fn local_chat_catalog_is_loopback_only() {
    let agent = open_models_agent();
    assert_eq!(agent.args, ["acp"]);
    let settings: serde_json::Value = serde_json::from_str(&agent.env[0].1).unwrap();
    assert_eq!(settings["model"], "bhippi-8080/qwen4");
    assert_eq!(settings["enabled_providers"].as_array().unwrap().len(), LOCAL_MODELS.len());
    for model in LOCAL_MODELS {
        let provider = &settings["provider"][format!("bhippi-{}", model.port)];
        assert_eq!(provider["options"]["baseURL"], format!("http://127.0.0.1:{}/v1", model.port));
        assert_eq!(provider["models"][model.id]["name"], model.name);
    }
}

fn main() -> Result<()> {
    splash::boot::start_clock();
    if let Some(result) = run_mcp_bridge() {
        return result;
    }
    if run_update_guard().is_some() {
        return Ok(());
    }
    // A game player process for the Game pane (engine G2.16): no window, no app.
    if std::env::args().nth(1).as_deref() == Some("--player") {
        bhippi_player::run(std::env::args().skip(2).collect());
        return Ok(());
    }
    // The game tools as a stdio MCP server on the current folder (GameBench).
    if std::env::args().nth(1).as_deref() == Some("--game-mcp") {
        let folder = std::env::current_dir().unwrap_or_default();
        bhippi_game::stdio::run(
            folder,
            std::sync::Arc::new(|| {
                let exe = std::env::current_exe().unwrap_or_default();
                let mut o =
                    bhippi_game::PlayerOptions::new(exe, bhippi_engine::control::Mode::Headless);
                o.prefix = vec!["--player".into()];
                o
            }),
        );
        return Ok(());
    }
    // An exported game (game\game.json beside this program): only the game.
    if let Some(result) = standalone::run_if_game() {
        return result;
    }
    // A 3D file reader process (see import_worker): no window, no app.
    if let Some(code) = import_worker::run_if_asked() {
        std::process::exit(code);
    }
    // A picture decoder process (see picture_worker): no window, no app.
    if let Some(code) = picture_worker::run_if_asked() {
        std::process::exit(code);
    }
    // The player of a video, or the maker of editing copies (video plan §4.6).
    if let Some(code) = bhippi_video_ui::run_if_asked() {
        std::process::exit(code);
    }
    quiet_launch_errors();
    // A Start-menu launch carries Explorer's PATH from sign-in time; agent
    // CLIs installed since then would look missing without this.
    env_path::refresh();
    // Claude Code compacts long conversations near the limit in anything
    // started from a terminal tab (chats get it per account at their start).
    // Nothing else runs yet; no other thread reads the environment.
    bhippi_adapters::auto_compact::set_on_process();
    // The built-in browser's pages are native child windows. GPUI's default
    // DirectComposition surface is drawn above child windows and would hide
    // them, so the window uses a plain swap chain instead.
    if std::env::var_os("GPUI_DISABLE_DIRECT_COMPOSITION").is_none() {
        // SAFETY: nothing else runs yet; no other thread reads the environment.
        unsafe { std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1") };
    }
    let launch = parse_launch()?;
    // Whoever sits at this PC hears nothing of a trial.
    // SAFETY: nothing else runs yet; no other thread reads the environment.
    unsafe { bhippi_protocol::hush(launch.smoke) };
    // Without the demo agent a test run would talk to the user's real one and
    // spend their usage: only when asked for by name.
    let named = std::env::var_os("BHIPPI_SMOKE_AGENT").is_some()
        || std::env::var("BHIPPI_PERF_WHAT").is_ok_and(|what| what == "e2e");
    if launch.smoke && !named && demo_agent_path().is_none() {
        anyhow::bail!(
            "the demo agent is not next to this program: build it with \
             `cargo build -p bhippi-fake-agent` (same profile), or name an agent in BHIPPI_SMOKE_AGENT"
        );
    }
    // One Bhippi per data folder: a second launch (a clicked notification)
    // hands its arguments over and exits. The smoke and benchmark runs use
    // their own throwaway folder and never forward.
    let launch_args: Vec<String> = std::env::args().skip(1).collect();
    // Started as an agent CLI's browser from an account's sign-in terminal:
    // hand the page to the running Bhippi (which offers a fresh browser for
    // it) and never start another app.
    let signing_in = std::env::var(instance::SIGN_IN_ACCOUNT_ENV).ok();
    if let Some(forward) = instance::browser_handoff(&launch_args, signing_in.as_deref()) {
        instance::forward_if_running(&launch.data_dir, &forward);
        return Ok(());
    }
    // `--quit` (the installer, before it replaces the files): the running
    // Bhippi really quits, and this launch waits for it; it never starts one.
    if !launch.smoke && instance::is_quit(&launch_args) {
        return match instance::quit_running(&launch.data_dir) {
            instance::QuitOutcome::NotRunning | instance::QuitOutcome::Quit => Ok(()),
            instance::QuitOutcome::StillRunning => anyhow::bail!(
                "Bhippi OS is still running after {} s",
                instance::QUIT_WAIT.as_secs()
            ),
        };
    }
    let forwarded = if launch.smoke {
        async_channel::unbounded().1
    } else {
        match instance::claim(&launch.data_dir, &launch_args) {
            instance::Instance::Forwarded => return Ok(()),
            instance::Instance::Primary(rx) => rx,
        }
    };
    diagnostics::init(&launch.data_dir);
    bhippi_core::set_log(diagnostics::log);
    if !launch.smoke {
        diagnostics::log(&format!("Bhippi OS {} started", env!("CARGO_PKG_VERSION")));
    }
    // The launch splash comes up now, on a thread and with a window of its
    // own: everything below is start-up work it tells about. Never for the
    // smoke and benchmark runs (the smoke's `splash` shows it).
    let splash =
        if launch.smoke || launch.background { None } else { splash::open(&launch.data_dir) };
    let startup = update_startup(launch.smoke);
    splash::boot::begin(StepId::Data);
    let store = match Store::open(&launch.data_dir.join("bhippi.db")) {
        Ok(store) => store,
        Err(err) => {
            // Said on the splash: a release build has no console to say it on.
            diagnostics::log(&format!("could not open the database: {err}"));
            splash::boot::fail(StepId::Data, &err.to_string());
            if let Some(splash) = splash {
                splash.show_failure();
            }
            return Err(err).context("could not open the database");
        }
    };
    splash::boot::done(StepId::Data, "");
    let store: SharedStore = Arc::new(Mutex::new(store));
    // Settings › General › Launch animation: normally known before the
    // database is open; the first start after an update asks here.
    let splash = splash.filter(|_| {
        let on = prefs::launch_animation(&store);
        if !on {
            splash::boot::end();
        }
        on
    });
    prefs::load_engine_prefs(&store);

    splash::boot::begin(StepId::Sessions);
    let (adapters, default_agent) = adapters();
    let (core, updates) =
        Core::new(store.clone(), adapters).context("could not start the session runtime")?;
    // Code checkpoints before each turn (Restore code), kept with the app's data.
    core.set_checkpoints_root(Some(launch.data_dir.join("checkpoints")));
    // Every project chat's message says who it is and what is open (U12.5).
    core.set_chat_awareness(true);
    splash::boot::done(StepId::Sessions, "");

    let (smoke_run, smoke_dir) = (launch.smoke, launch.data_dir.clone());
    splash::boot::begin(StepId::Window);
    Application::new().with_assets(shell::art::AppAssets).run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        workspace::init(cx);
        bhippi_terminal::init(cx);
        shell::keys::init(cx);
        shell::orchestrator::init(cx);
        // Settings › Keyboard: the user's own keys replace the defaults.
        let overrides =
            if launch.smoke { shortcuts::Overrides::new() } else { shortcuts::load(&store) };
        shortcuts::apply(cx, &overrides);
        prefs::init_editor(&store, cx);
        // Status dots breathe and branches draw in unless Windows' animation
        // effects are off; checked again now and then, as the user may change it.
        bhippi_ui::status::set_motion(shell::bubble::animations_on(), cx);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(30)).await;
                let on = shell::bubble::animations_on();
                if cx.update(|cx| bhippi_ui::status::set_motion(on, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // A normal window that Bhippi draws the title bar of (with Windows'
        // own move, snap, minimise, maximise and close behind it). It opens
        // where it was last time; the smoke and benchmark runs use a fixed
        // size so their screenshots compare, and remember nothing.
        let (min_w, min_h) = shell::window_state::MIN_SIZE;
        let (bounds, display_id) = if launch.smoke {
            let (w, h) = shell::window_state::smoke_size();
            (WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx)), None)
        } else {
            shell::window_state::initial(&store, cx)
        };

        let options = WindowOptions {
            window_bounds: Some(bounds),
            titlebar: Some(TitlebarOptions {
                title: Some("Bhippi OS".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            display_id,
            window_min_size: Some(size(px(min_w), px(min_h))),
            app_id: Some("BhippiOS".into()),
            show: splash.is_none() && !launch.background,
            // A demo run leaves the keyboard where the user has it.
            focus: !bhippi_protocol::hands_tied(),
            ..Default::default()
        };
        let start = MainStart {
            store,
            core,
            updates,
            default_agent,
            launch,
            launch_args,
            forwarded,
            startup,
            options,
            splash,
        };
        open_main(start, cx);
    });
    // However the app ended, no icon is left behind.
    tray::remove();
    if smoke_run {
        // Everything the run opened is closed by now; the data folder was a throwaway.
        let _ = std::fs::remove_dir_all(&smoke_dir);
        std::process::exit(smoke::EXIT_CODE.load(std::sync::atomic::Ordering::SeqCst));
    }
    Ok(())
}

/// Everything the app window needs, made before GPUI starts.
struct MainStart {
    store: SharedStore,
    core: Core,
    updates: async_channel::Receiver<bhippi_core::CoreUpdate>,
    default_agent: String,
    launch: Launch,
    launch_args: Vec<String>,
    forwarded: async_channel::Receiver<Vec<String>>,
    startup: bhippi_updater::StartupState,
    options: WindowOptions,
    /// The launch splash is up: the window is made hidden and cloaked, and
    /// the splash lets it out when it is drawn.
    splash: Option<splash::Splash>,
}

/// Opens the app window and everything that hangs off it.
fn open_main(start: MainStart, cx: &mut App) {
    let MainStart {
        store,
        core,
        updates,
        default_agent,
        launch,
        launch_args,
        forwarded,
        startup,
        options,
        splash,
    } = start;
    let behind_splash = splash.is_some();
    let smoke_run = launch.smoke;
    let background = launch.background;
    let smoke_store = store.clone();
    let smoke_agent = default_agent.clone();
    let shell_store = store.clone();
    let data_dir = launch.data_dir.clone();
    let splash_dir = data_dir.clone();
    let splash_store = store.clone();
    let opened = cx.open_window(options, |window, cx| {
        let hwnd = browser::window_hwnd(window);
        if behind_splash {
            // Drawn, but kept off screen until the splash opens onto it.
            splash::cloak(hwnd, true);
        }
        splash::boot::done(StepId::Window, "");
        // `project_create` from the Orchestrator uses the Projects folder setting.
        let root_store = store.clone();
        let projects_root = Arc::new(move || shell::projects_root(&root_store));
        // Computer use for the Orchestrator: off until Settings › Computer use.
        let computer = shell::computer::controller(store.clone());
        // Approval cards for headless app runs and computer use's downloads.
        let approvals = Arc::new(bhippi_mcp::Approvals::new());
        // The browser's tabs are child windows of this window.
        splash::boot::begin(StepId::Server);
        let (web, mcp) = browser::start(
            &data_dir,
            hwnd,
            store.clone(),
            &core,
            projects_root,
            Some(computer.clone()),
            approvals.clone(),
            bhippi_video_ui::agents::videos(cx),
        );
        splash::boot::done(StepId::Server, if mcp.is_some() { "" } else { "not available" });
        splash::boot::begin(StepId::Projects);
        let projects = store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .list_projects()
            .map_or(0, |p| p.len());
        // Asked for in `Workspace::new`; the answer comes when it comes.
        splash::boot::begin(StepId::Agents);
        let workspace =
            cx.new(|cx| Workspace::new(store, core, updates, default_agent, &data_dir, window, cx));
        splash::boot::done(StepId::Projects, &format!("{projects} loaded"));
        splash::boot::begin(StepId::Panels);
        cx.new(|cx| {
            let mut shell = Shell::new(shell_store, workspace, web, !smoke_run, window, cx);
            shell.set_mcp(mcp);
            shell.set_quiet(smoke_run);
            shell.set_computer(computer, window, cx);
            shell.set_approvals(approvals, window, cx);
            // The smoke run never starts voice, so it never opens the mic.
            if !smoke_run {
                shell.start_voice(window, cx);
                // Double-tap Ctrl Everywhere's keyboard hook (if turned on);
                // never in the smoke run.
                shell.allow_global_ctrl(window, cx);
                // The notification-area icon; never in the smoke run.
                shell.start_tray(background, window, cx);
                // Phone mode, if it was on (Settings › Phone); never in the
                // smoke run, which only shows it on 127.0.0.1.
                shell.start_phone(cx);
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
            diagnostics::log(&format!("could not open the window: {err:#}"));
            splash::boot::fail(StepId::Window, &err.to_string());
            let said = cx.background_spawn(async move {
                if let Some(splash) = splash {
                    splash.show_failure();
                }
            });
            cx.spawn(async move |cx| {
                said.await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
            return;
        }
    };
    when_drawn(window, behind_splash, !smoke_run, splash_store, splash_dir, cx);

    // A chat link this launch was started with (a notification clicked
    // while Bhippi was closed), then the ones later launches forward.
    let first = instance::parse_activation(&launch_args);
    let shell_window = window;
    cx.spawn(async move |cx| {
        if let instance::Activation::OpenChat(_) = &first {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = shell_window
                .update(cx, |shell, window, cx| shell.on_activation(first.clone(), window, cx));
        }
        while let Ok(args) = forwarded.recv().await {
            let activation = instance::parse_activation(&args);
            let alive = shell_window
                .update(cx, |shell, window, cx| shell.on_activation(activation, window, cx));
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();

    // Closing the app window quits, even with the Orchestrator's bubble up.
    let main_window = window.window_id();
    cx.on_window_closed(move |cx| {
        if !cx.windows().iter().any(|w| w.window_id() == main_window) {
            cx.quit();
        }
    })
    .detach();
    if bhippi_protocol::hands_tied() {
        bhippi_hands::behind(window.into(), cx);
    } else {
        cx.activate(true);
    }

    if launch.perf {
        perf::enable();
        perf::run(window, smoke_store, launch.data_dir.clone(), cx);
    } else if launch.smoke {
        smoke::run(window, smoke_store, smoke_agent, launch.data_dir.clone(), cx);
    }
}

/// Waits for the app window's first drawn frames, then hands it (still
/// cloaked) to the splash, which lets it out. If there is no splash, or it
/// does not let the window out in time, that is done here.
fn when_drawn(
    window: gpui::WindowHandle<Shell>,
    behind_splash: bool,
    learn: bool,
    store: SharedStore,
    data_dir: PathBuf,
    cx: &mut App,
) {
    let mut hwnd = 0;
    let (drawn_tx, drawn) = async_channel::bounded::<()>(1);
    let _ = window.update(cx, |_, window, _| {
        hwnd = browser::window_hwnd(window);
        if behind_splash {
            // Places and shows it (still cloaked), and gives it the focus.
            window.activate_window();
        }
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |_, _| {
                let _ = drawn_tx.try_send(());
            });
        });
    });
    cx.spawn(async move |cx| {
        // Its first frames, or three seconds, whichever comes first.
        within(&drawn, 3000, cx).await;
        splash::boot::done(StepId::Panels, "");
        let out = splash::boot::app_ready(hwnd);
        if behind_splash {
            // The splash takes a moment (its last strokes); far longer means
            // it is stuck, and the app must not wait for it.
            let let_out = match &out {
                Some(out) => within(out, 4000, cx).await,
                None => false,
            };
            if !let_out {
                splash::boot::end();
                splash::cloak(hwnd, false);
                splash::boot::shown();
            }
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        // One line on how the start went, and what the next splash must
        // know before the database is open. Files: off the UI thread.
        cx.background_spawn(async move {
            diagnostics::log(&splash::boot::summary());
            splash::remember(&data_dir, prefs::launch_animation(&store), Some(hwnd));
            if learn {
                learn_wording(&data_dir);
            }
        })
        .detach();
    })
    .detach();
}

/// The composer's typing suggestions learn how the user words prompts from
/// what was sent before (off the UI thread; nothing leaves the PC). Only once
/// the app is on screen, and on a connection of its own: these are thousands
/// of reads all over the database, 2 s from a cold SSD and a minute from a
/// cold hard disk. They used to hold the shared store meanwhile, and the
/// start waited for them.
fn learn_wording(data_dir: &std::path::Path) {
    let texts = Store::open_to_read(&data_dir.join("bhippi.db"))
        .and_then(|store| store.recent_user_texts(3000));
    bhippi_ui::suggest::seed(texts.unwrap_or_default());
}

/// Whether `heard` got its word within `ms` milliseconds.
async fn within(heard: &async_channel::Receiver<()>, ms: u64, cx: &AsyncApp) -> bool {
    use futures_lite::FutureExt as _;
    let word = async { heard.recv().await.is_ok() };
    let late = async {
        cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
        false
    };
    word.or(late).await
}

#[cfg(test)]
mod smoke_dir_tests {
    use super::smoke_data_dir;

    #[test]
    fn never_reuses_a_left_over_folder() {
        let temp =
            std::env::temp_dir().join(format!("bhippi-smoke-dir-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let first = smoke_data_dir(&temp);
        assert!(!first.exists());
        std::fs::create_dir_all(&first).unwrap();
        let second = smoke_data_dir(&temp);
        assert_ne!(first, second);
        assert!(!second.exists());
        let _ = std::fs::remove_dir_all(&temp);
    }
}
