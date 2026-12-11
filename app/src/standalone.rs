//! An exported game (engine plan G2.24): `bhippi.exe`, renamed to the game,
//! with the game's files in `game\` beside it. Started with no arguments
//! and a `game\game.json` next to it, it opens one window that plays the
//! game full size (the same player and frame transport as the Game pane),
//! with none of Bhippi around it. Closing the window quits.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

/// The exported game's folder, when this program is one.
fn game_folder() -> Option<PathBuf> {
    if std::env::args().len() > 1 {
        return None;
    }
    let game = std::env::current_exe().ok()?.parent()?.join("game");
    game.join("game.json").is_file().then_some(game)
}

/// Runs the exported game; `None` when this is Bhippi itself.
pub fn run_if_game() -> Option<anyhow::Result<()>> {
    let folder = game_folder()?;
    let name = std::fs::read_to_string(folder.join("game.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(String::from))
        .unwrap_or_else(|| "Game".into());
    gpui::Application::new().with_assets(crate::shell::art::AppAssets).run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(720.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some(name.clone().into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(320.), px(240.))),
            app_id: Some(name.clone()),
            ..Default::default()
        };
        let opened = cx.open_window(options, |_, cx| {
            cx.new(|cx| {
                let mut pane = crate::workspace::game_pane::GamePane::new(cx);
                pane.play_standalone(folder.clone(), cx);
                pane
            })
        });
        if opened.is_err() {
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
    Some(Ok(()))
}
