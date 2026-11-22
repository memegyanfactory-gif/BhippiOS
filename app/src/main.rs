// A release build is a GUI app: no console window behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;
mod workspace;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result};
use bhippi_store::Store;
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};

use crate::workspace::Workspace;

/// `--smoke`: boot against a throwaway data folder, drive the real view and
/// store once, print a `SMOKE {json}` report, and exit non-zero on failure.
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

fn main() -> Result<()> {
    let launch = parse_launch()?;
    let store =
        Store::open(&launch.data_dir.join("bhippi.db")).context("could not open the database")?;

    Application::new().run(move |cx: &mut App| {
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

        let window = match cx.open_window(options, |_, cx| cx.new(|_| Workspace::new(store))) {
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
            run_smoke(window, launch.data_dir.clone(), cx);
        }
    });
    Ok(())
}

fn run_smoke(window: WindowHandle<Workspace>, data_dir: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        // Let the first frame land so a rendering panic would surface before the checks.
        cx.background_executor().timer(Duration::from_millis(400)).await;

        let project_dir = data_dir.join("Demo Project");
        let _ = std::fs::create_dir_all(&project_dir);

        let outcome = window.update(cx, |workspace, _, cx| {
            let mut failures: Vec<String> = Vec::new();

            let project = workspace.add_project(&project_dir.to_string_lossy());
            let project_id = project.as_ref().map(|p| p.id.clone()).unwrap_or_default();
            let first = workspace.create_chat(&project_id).map(|c| c.planet_name);
            let second = workspace.create_chat(&project_id);
            let second_name = second.as_ref().map(|c| c.planet_name.clone());

            if project.as_ref().map(|p| p.name.as_str()) != Some("Demo Project") {
                failures.push(format!("unexpected project: {project:?}"));
            }
            if (first.as_deref(), second_name.as_deref()) != (Some("Sun"), Some("Mercury")) {
                failures.push(format!("unexpected chat names: {first:?}, {second_name:?}"));
            }
            if workspace.projects().len() != 1 || workspace.chats().len() != 2 {
                failures.push("view state does not match the store".into());
            }

            // A failed action must surface as a visible error, not vanish.
            if workspace.create_chat("no-such-project").is_some() || workspace.error().is_none() {
                failures.push("creating a chat in an unknown project did not report an error".into());
            }

            cx.notify();
            serde_json::json!({
                "version": env!("CARGO_PKG_VERSION"),
                "project": project.map(|p| p.name),
                "chats": workspace.chats().iter().map(|c| c.planet_name.clone()).collect::<Vec<_>>(),
                "shownError": workspace.error(),
                "failures": failures,
            })
        });

        let ok = match &outcome {
            Ok(report) => {
                println!("SMOKE {report}");
                report["failures"].as_array().is_some_and(|f| f.is_empty())
            }
            Err(err) => {
                println!("SMOKE {}", serde_json::json!({ "failures": [format!("window closed: {err:#}")] }));
                false
            }
        };

        // Keep the populated window up briefly so a screenshot can be taken.
        let hold = std::env::var("BHIPPI_SMOKE_HOLD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        cx.background_executor().timer(Duration::from_millis(hold)).await;

        // The database lives in the throwaway folder; close the window first so it is released.
        let _ = window.update(cx, |_, window, _| window.remove_window());
        cx.background_executor().timer(Duration::from_millis(100)).await;
        let _ = std::fs::remove_dir_all(&data_dir);
        std::process::exit(if ok { 0 } else { 1 });
    })
    .detach();
}
