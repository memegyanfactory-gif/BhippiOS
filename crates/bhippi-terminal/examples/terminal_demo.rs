//! Opens a window with `TerminalTabs` running PowerShell, for manual tests and screenshots.
//!
//! Flags:
//! - `--theme light|dark`: force a theme instead of following the system.
//! - `--cwd <dir>`: where the shell starts (default: the current directory).
//! - `--type <command>` (repeatable): typed key by key, then Enter, once the shell is up.
//! - `--raw <title> <program> [args…] --`: also open a raw-CLI tab running `program`.
//! - `--select-all`: select everything once the commands ran (to see the selection).
//! - `--scroll <lines>`: scroll back this many lines at the end.
//! - `--wait-ms <n>`: wait before typing (default 2500) and between commands (n/2).
//! - `--exit-after-ms <n>`: quit after `n` milliseconds (unattended runs).

use std::path::PathBuf;
use std::time::Duration;

use bhippi_terminal::{TerminalTabs, TerminalTabsEvent};
use bhippi_ui::theme::{Theme, set_theme_override};
use gpui::{
    App, AppContext as _, Application, AsyncApp, Bounds, Keystroke, Modifiers, TitlebarOptions,
    WindowBounds, WindowOptions, px, size,
};

#[derive(Default, Clone)]
struct Args {
    theme: Option<String>,
    cwd: Option<PathBuf>,
    commands: Vec<String>,
    raw: Option<(String, String, Vec<String>)>,
    select_all: bool,
    scroll: Option<i32>,
    wait_ms: u64,
    exit_after_ms: Option<u64>,
}

fn parse_args() -> Args {
    let mut args = Args { wait_ms: 2500, ..Args::default() };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--theme" => args.theme = iter.next(),
            "--cwd" => args.cwd = iter.next().map(PathBuf::from),
            "--type" => args.commands.extend(iter.next()),
            "--raw" => {
                let title = iter.next().unwrap_or_default();
                let program = iter.next().unwrap_or_default();
                let rest = iter.by_ref().take_while(|arg| arg != "--").collect();
                args.raw = Some((title, program, rest));
            }
            "--select-all" => args.select_all = true,
            "--scroll" => args.scroll = iter.next().and_then(|v| v.parse().ok()),
            "--wait-ms" => args.wait_ms = iter.next().and_then(|v| v.parse().ok()).unwrap_or(2500),
            "--exit-after-ms" => args.exit_after_ms = iter.next().and_then(|v| v.parse().ok()),
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    args
}

/// The keystroke a user would press to type `ch`.
fn keystroke_for(ch: char) -> Keystroke {
    let key = if ch == ' ' { "space".to_string() } else { ch.to_lowercase().to_string() };
    Keystroke {
        modifiers: Modifiers { shift: ch.is_uppercase(), ..Modifiers::default() },
        key,
        key_char: Some(ch.to_string()),
    }
}

fn main() {
    let args = parse_args();
    Application::new().run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        bhippi_terminal::init(cx);
        match args.theme.as_deref() {
            Some("light") => set_theme_override(Some(Theme::light()), cx),
            Some("dark") => set_theme_override(Some(Theme::dark()), cx),
            _ => {}
        }

        let bounds = Bounds::centered(None, size(px(900.), px(560.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Bhippi terminal demo".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        let cwd = args.cwd.clone().or_else(|| std::env::current_dir().ok());
        let raw = args.raw.clone();
        let window = match cx.open_window(options, |window, cx| {
            cx.new(|cx| {
                let mut tabs = TerminalTabs::new(cx);
                if let Err(err) = tabs.new_shell(cwd.clone(), Vec::new(), window, cx) {
                    eprintln!("could not start the shell: {err:#}");
                }
                // Opened last, so the raw-CLI tab is the active one.
                if let Some((title, program, rest)) = raw
                    && let Err(err) =
                        tabs.new_program(title, program, rest, cwd, Vec::new(), window, cx)
                {
                    eprintln!("could not start the program: {err:#}");
                }
                tabs
            })
        }) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("could not open the window: {err:#}");
                cx.quit();
                return;
            }
        };
        if let Ok(tabs) = window.update(cx, |_, _, cx| cx.entity()) {
            cx.subscribe(&tabs, |_, event, _| match event {
                TerminalTabsEvent::Exited { tab, status } => {
                    eprintln!("tab {} exited: {:?}", tab.0, status.code);
                }
                TerminalTabsEvent::SpawnFailed(message) => eprintln!("{message}"),
                _ => {}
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

        let script = args.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let executor = cx.background_executor().clone();
            let timer = move |ms: u64| executor.timer(Duration::from_millis(ms));
            timer(script.wait_ms).await;
            for command in &script.commands {
                let keys = command.chars().map(keystroke_for).chain([Keystroke {
                    modifiers: Modifiers::default(),
                    key: "enter".into(),
                    key_char: None,
                }]);
                for keystroke in keys {
                    // Not `window.update`: that would lease the view the keys go to.
                    cx.update_window(window.into(), |_, window, cx| {
                        window.dispatch_keystroke(keystroke, cx);
                    })
                    .ok();
                    timer(15).await;
                }
                timer(script.wait_ms / 2).await;
            }
            window
                .update(cx, |tabs, window, cx| {
                    let Some(view) = tabs.active_view().cloned() else { return };
                    view.update(cx, |view, cx| {
                        if let Some(lines) = script.scroll {
                            view.terminal().scroll(alacritty_terminal::grid::Scroll::Delta(lines));
                        }
                        cx.notify();
                    });
                    if script.select_all {
                        window.dispatch_action(Box::new(bhippi_terminal::view::SelectAll), cx);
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
