//! `--perf`: a frame-time benchmark against a throwaway data folder.
//!
//! One project with eight demo-agent chats; one of them holds 10,000 stored
//! messages. Four chats are on screen (2x2, the long one among them). Three phases are
//! timed: `idle` (nothing happening), `scroll` (the long chat scrolled
//! upwards every 16 ms) and `stream` (all eight chats streaming markdown from
//! the demo agent at once, four of them on screen). Prints `PERF {json}` with
//! the vsync-to-vsync frame intervals and the CPU time of each drawn frame
//! (render to the end of paint), and exits. The whole run takes about 25 s.
//!
//! - `BHIPPI_PERF_WORDS`: words each chat streams (default 4000).
//! - `BHIPPI_PERF_EVERY_MS`: milliseconds between words (default 2).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_protocol::{AgentEvent, ChatStatus};
use gpui::{App, AsyncApp, IntoElement, Styled, Window, WindowHandle, canvas, px};

use crate::shell::Shell;
use crate::smoke::{EXIT_CODE, ws};
use crate::workspace::{DEMO_AGENT, OpenMode};

/// Messages stored in the long chat.
const LONG_CHAT_MESSAGES: usize = 10_000;
/// Chats streaming at once; the first four are on screen.
const LIVE_CHATS: usize = 8;
/// The budget of one frame at 60 Hz.
const FRAME_BUDGET_MS: f32 = 16.7;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// True in a `--perf` run: the shell records frame times.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

#[derive(Default)]
struct Samples {
    /// Time between consecutive vsync callbacks, ms.
    intervals: Vec<f32>,
    /// CPU time of each drawn frame (root render to the end of paint), ms.
    draws: Vec<f32>,
}

#[derive(Default)]
struct Recorder {
    phase: Option<&'static str>,
    phases: BTreeMap<&'static str, Samples>,
    last_tick: Option<Instant>,
    render_start: Option<Instant>,
}

thread_local! {
    static RECORDER: RefCell<Recorder> = RefCell::new(Recorder::default());
}

/// Called at the top of the root view's render: a frame is being drawn.
pub fn render_started() {
    RECORDER.with_borrow_mut(|r| r.render_start = Some(Instant::now()));
}

/// An empty element painted last in the root view; its paint ends the frame's timing.
pub fn probe() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, _, _| {
            RECORDER.with_borrow_mut(|r| {
                let Some(start) = r.render_start.take() else { return };
                let ms = start.elapsed().as_secs_f32() * 1000.;
                if let Some(phase) = r.phase {
                    r.phases.entry(phase).or_default().draws.push(ms);
                }
            });
        },
    )
    .absolute()
    .size(px(0.))
}

/// Runs once per vsync for the rest of the run.
fn tick(window: &mut Window, _: &mut App) {
    RECORDER.with_borrow_mut(|r| {
        let now = Instant::now();
        if let (Some(last), Some(phase)) = (r.last_tick, r.phase) {
            let ms = (now - last).as_secs_f32() * 1000.;
            r.phases.entry(phase).or_default().intervals.push(ms);
        }
        r.last_tick = Some(now);
    });
    window.on_next_frame(tick);
}

fn set_phase(phase: Option<&'static str>) {
    RECORDER.with_borrow_mut(|r| {
        r.phase = phase;
        r.last_tick = None;
    });
}

/// Turns the mouse wheel over `at` for three seconds, one notch every 60 ms
/// (`notches` each time, down when positive).
async fn turn_wheel(
    window: WindowHandle<Shell>,
    at: gpui::Point<gpui::Pixels>,
    notches: i16,
    cx: &mut AsyncApp,
) {
    let executor = cx.background_executor().clone();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        let _ = window.update(cx, |_, window, _| post_wheel(window, at, notches));
        executor.timer(Duration::from_millis(60)).await;
    }
    // The last notch runs out.
    executor.timer(Duration::from_millis(400)).await;
}

/// Puts a real wheel message in the window's own queue, as Windows does for
/// the mouse; the user's pointer is not touched.
#[cfg(windows)]
fn post_wheel(window: &Window, at: gpui::Point<gpui::Pixels>, notches: i16) {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEWHEEL};

    let hwnd = HWND(crate::browser::window_hwnd(window) as _);
    let scale = window.scale_factor();
    let mut point =
        POINT { x: (f32::from(at.x) * scale) as i32, y: (f32::from(at.y) * scale) as i32 };
    // SAFETY: the window is open (it is being updated) and `point` outlives the call.
    unsafe {
        let _ = ClientToScreen(hwnd, &mut point);
        let turn = (-notches * 120) as u16 as usize;
        let place = (point.y as u16 as u32) << 16 | point.x as u16 as u32;
        let _ = PostMessageW(
            Some(hwnd),
            WM_MOUSEWHEEL,
            WPARAM(turn << 16),
            LPARAM(place as i32 as isize),
        );
    }
}

#[cfg(not(windows))]
fn post_wheel(_: &Window, _: gpui::Point<gpui::Pixels>, _: i16) {}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.;
    }
    let ix = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[ix.min(sorted.len() - 1)]
}

fn round2(v: f32) -> f64 {
    (f64::from(v) * 100.).round() / 100.
}

fn stats(values: &[f32], over: f32) -> serde_json::Value {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    serde_json::json!({
        "count": sorted.len(),
        "p50": round2(percentile(&sorted, 0.5)),
        "p95": round2(percentile(&sorted, 0.95)),
        "p99": round2(percentile(&sorted, 0.99)),
        "max": round2(sorted.last().copied().unwrap_or(0.)),
        "over": sorted.iter().filter(|v| **v > over).count(),
    })
}

fn report() -> serde_json::Value {
    RECORDER.with_borrow(|r| {
        let phases: serde_json::Map<String, serde_json::Value> = r
            .phases
            .iter()
            .map(|(name, s)| {
                // A missed vsync: an interval well past the display's own.
                let mut sorted = s.intervals.clone();
                sorted.sort_by(f32::total_cmp);
                let vsync = percentile(&sorted, 0.5);
                let missed = s.intervals.iter().filter(|v| **v > vsync * 1.5).count();
                let value = serde_json::json!({
                    "intervalMs": stats(&s.intervals, FRAME_BUDGET_MS),
                    "missedVsyncs": missed,
                    "drawMs": stats(&s.draws, FRAME_BUDGET_MS),
                });
                ((*name).to_string(), value)
            })
            .collect();
        serde_json::Value::Object(phases)
    })
}

/// A stored conversation of `count` messages: questions and markdown answers
/// with lists, code and tables now and then.
fn synthetic_history(count: usize) -> Vec<AgentEvent> {
    (0..count)
        .map(|ix| {
            let turn = ix / 2;
            if ix % 2 == 0 {
                AgentEvent::UserMessage {
                    message_id: format!("u-{turn}"),
                    text: format!(
                        "Question {turn}: can you check the parser for edge case {turn}?"
                    ),
                    files: Vec::new(),
                }
            } else {
                let text = match turn % 4 {
                    0 => format!(
                        "Checked case {turn}. The **parser** handles it; `parse()` returns early \
                         when the input is empty.\n\n- first point\n- second point\n- third point"
                    ),
                    1 => format!(
                        "Here is the fix for case {turn}:\n\n```rust\nfn parse(input: &str) -> \
                         Option<u32> {{\n    input.trim().parse().ok()\n}}\n```\n\nIt keeps the \
                         old behaviour for valid input."
                    ),
                    2 => format!(
                        "## Case {turn}\n\nThe test passes now. Nothing else changed in the \
                         module, and the build is clean."
                    ),
                    _ => format!(
                        "| case | result |\n|---|---|\n| {turn} | ok |\n| {} | ok |\n\nBoth \
                         cases pass.",
                        turn + 1
                    ),
                };
                AgentEvent::MessageDone { message_id: format!("a-{turn}"), text }
            }
        })
        .collect()
}

pub fn run(window: WindowHandle<Shell>, store: SharedStore, data_dir: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        let what = std::env::var("BHIPPI_PERF_WHAT").unwrap_or_default();
        let report = if what == "files" {
            bench_files(window, &data_dir, cx).await
        } else if what == "diff" {
            bench_diff(window, &data_dir, cx).await
        } else if what == "game" {
            bench_game(window, cx).await
        } else if what == "e2e" {
            bench_e2e(window, &data_dir, cx).await
        } else {
            bench(window, &store, &data_dir, cx).await
        };
        let ok = report.get("error").is_none();
        println!("PERF {report}");
        EXIT_CODE.store(if ok { 0 } else { 1 }, Ordering::SeqCst);
        drop(store);
        let _ = window.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

/// `BHIPPI_PERF_WHAT=files`: the Files pane on a real folder.
///
/// `BHIPPI_PERF_DIR` is the folder shown (a plain folder, not a git
/// repository) and `BHIPPI_PERF_FILES` the files to open in it, separated by
/// `;`. Each file is timed while it opens (`open N`), while it sits still
/// (`still N`) and while it is scrolled down 120 px every 16 ms (`scroll N`);
/// then two folders of the tree are opened and closed (`tree`).
async fn bench_files(
    window: WindowHandle<Shell>,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> serde_json::Value {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    timer(400).await;
    let dir = std::env::var("BHIPPI_PERF_DIR")
        .map_or_else(|_| data_dir.join("Perf Project"), PathBuf::from);
    let _ = std::fs::create_dir_all(&dir);
    let files: Vec<String> = std::env::var("BHIPPI_PERF_FILES")
        .unwrap_or_default()
        .split(';')
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    let made = ws(window, cx, |w, window, cx| {
        w.set_default_agent(DEMO_AGENT);
        let project = w.add_project(&dir.to_string_lossy(), window, cx)?;
        w.create_chat(&project.id, OpenMode::Split, window, cx).map(|c| c.id)
    });
    let Ok(Some(_)) = made else {
        return serde_json::json!({ "error": "could not create the project and chat" });
    };
    let _ = window.update(cx, |_, window, _| window.on_next_frame(tick));
    timer(600).await;

    set_phase(Some("pane opens"));
    let _ = ws(window, cx, |w, window, cx| {
        w.show_panel(crate::workspace::PaneTab::Files, window, cx);
    });
    timer(2500).await;
    set_phase(None);

    let mut shown = Vec::new();
    for (ix, file) in files.iter().enumerate() {
        let name =
            |what: &str| -> &'static str { Box::leak(format!("{what} {ix}").into_boxed_str()) };
        set_phase(Some(name("open")));
        let _ = ws(window, cx, |w, window, cx| w.open_file(file, window, cx));
        timer(2500).await;
        set_phase(Some(name("still")));
        timer(1500).await;
        set_phase(Some(name("scroll")));
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            let _ = ws(window, cx, |w, _, cx| w.perf_scroll_file(120., cx));
            timer(16).await;
        }
        // Back up by the wheel (over the text, left of the tree): the
        // frames drawn say whether it glides.
        let at = window.update(cx, |_, window, _| {
            let size = window.viewport_size();
            gpui::point(size.width * 0.63, size.height * 0.6)
        });
        if let Ok(at) = at {
            set_phase(Some(name("wheel")));
            turn_wheel(window, at, -1, cx).await;
        }
        set_phase(None);
        shown.push(serde_json::json!({ "n": ix, "file": file }));
        timer(200).await;
    }

    set_phase(Some("tree"));
    let folders: Vec<String> = std::env::var("BHIPPI_PERF_FOLDERS")
        .unwrap_or_default()
        .split(';')
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    for round in 0..20 {
        if let Some(folder) = folders.get(round % folders.len().max(1)) {
            let _ = ws(window, cx, |w, _, cx| w.perf_toggle_folder(folder, cx));
        }
        timer(120).await;
    }
    set_phase(None);

    serde_json::json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "version": env!("CARGO_PKG_VERSION"),
        "files": shown,
        "phases": report(),
    })
}

/// A git repository with 60 changed files, like an agent's day of work: half
/// of them new (800 lines), half long files (3,000 lines) with a few edits.
fn changed_repo(dir: &std::path::Path) -> std::io::Result<()> {
    let git = |args: &[&str]| {
        std::process::Command::new("git").arg("-C").arg(dir).args(args).output().map(drop)
    };
    let code = |lines: usize, edited: bool| -> String {
        (0..lines)
            .map(|n| match n {
                n if edited && n % 400 == 7 => format!("    let changed_{n} = \"new {n}\";\n"),
                n => format!("    let value_{n} = compute({n}, \"text\"); // line {n}\n"),
            })
            .collect()
    };
    std::fs::create_dir_all(dir.join("src/long"))?;
    std::fs::create_dir_all(dir.join("src/new"))?;
    git(&["init", "--quiet", "--initial-branch=main"])?;
    git(&["config", "user.email", "perf@example.invalid"])?;
    git(&["config", "user.name", "Perf"])?;
    for n in 0..30 {
        std::fs::write(dir.join(format!("src/long/long_{n}.rs")), code(3000, false))?;
    }
    git(&["add", "."])?;
    git(&["commit", "--quiet", "-m", "first"])?;
    for n in 0..30 {
        std::fs::write(dir.join(format!("src/long/long_{n}.rs")), code(3000, true))?;
        std::fs::write(dir.join(format!("src/new/new_{n}.rs")), code(800, false))?;
    }
    Ok(())
}

/// `BHIPPI_PERF_WHAT=diff`: the Diff panel on a folder with 60 changed files,
/// alone and with the Background tasks panel (running tasks) beside it. How
/// long until the files and their diffs are there, and what a frame costs.
async fn bench_diff(
    window: WindowHandle<Shell>,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> serde_json::Value {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    timer(400).await;
    let dir = data_dir.join("Perf Diff");
    if let Err(e) = changed_repo(&dir) {
        return serde_json::json!({ "error": format!("could not make the repository: {e}") });
    }
    let made = ws(window, cx, |w, window, cx| {
        w.set_default_agent(DEMO_AGENT);
        let project = w.add_project(&dir.to_string_lossy(), window, cx)?;
        let chat = w.create_chat(&project.id, OpenMode::Split, window, cx).map(|c| c.id);
        w.set_right_column(false, cx);
        w.forget_changes(cx);
        w.set_diff_split(true, window, cx);
        chat
    });
    let Ok(Some(_)) = made else {
        return serde_json::json!({ "error": "could not create the project and chat" });
    };
    let _ = window.update(cx, |_, window, _| window.on_next_frame(tick));
    timer(1500).await;
    // Asks for frames the way a turning spinner does.
    let redraw = async |ms: u64, cx: &mut AsyncApp| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            let _ = ws(window, cx, |_, _, cx| cx.notify());
            timer(16).await;
        }
    };
    set_phase(Some("1 no panel"));
    redraw(1500, cx).await;

    set_phase(Some("2 diff opens"));
    let opened = Instant::now();
    let _ = ws(window, cx, |w, window, cx| {
        w.forget_changes(cx);
        w.show_panel(crate::workspace::PaneTab::Diff, window, cx);
    });
    let (mut listed, mut ready) = (None, None);
    while ready.is_none() && opened.elapsed() < Duration::from_secs(60) {
        timer(8).await;
        let (list, all) = ws(window, cx, |w, _, _| w.changes_loaded()).unwrap_or_default();
        let ms = opened.elapsed().as_millis() as u64;
        listed = listed.or(list.then_some(ms));
        ready = ready.or(all.then_some(ms));
    }
    timer(600).await;
    set_phase(Some("3 diff still"));
    redraw(3000, cx).await;
    set_phase(Some("4 diff scrolls"));
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        let _ = ws(window, cx, |w, _, cx| w.perf_scroll_diff(90., cx));
        timer(16).await;
    }
    set_phase(Some("5 tasks open"));
    let _ = ws(window, cx, |w, window, cx| w.demo_tasks_all(window, cx));
    timer(1500).await;
    set_phase(Some("6 diff and tasks"));
    redraw(3000, cx).await;
    set_phase(Some("7 diff closed"));
    let _ = ws(window, cx, |w, _, cx| w.close_panel(crate::workspace::PaneTab::Diff, cx));
    redraw(2000, cx).await;
    set_phase(None);
    serde_json::json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "version": env!("CARGO_PKG_VERSION"),
        "listedMs": listed,
        "readyMs": ready,
        "phases": report(),
    })
}

/// `BHIPPI_PERF_WHAT=game`: the game of the folder `BHIPPI_PERF_DIR` beside a
/// chat. What the window's frames cost while it opens, stands still and plays,
/// each also while the mouse selects words in the message box.
async fn bench_game(window: WindowHandle<Shell>, cx: &mut AsyncApp) -> serde_json::Value {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    timer(400).await;
    let dir = std::env::var("BHIPPI_PERF_DIR").unwrap_or_default();
    let made = ws(window, cx, |w, window, cx| {
        w.set_default_agent(DEMO_AGENT);
        let project = w.add_project(&dir, window, cx)?;
        let chat = w.create_chat(&project.id, OpenMode::Split, window, cx).map(|c| c.id)?;
        let view = w.chat_view(&chat).cloned()?;
        view.update(cx, |v, cx| {
            v.insert_text(&"some words to select with the mouse ".repeat(12), cx)
        });
        Some(chat)
    });
    let Ok(Some(_)) = made else {
        return serde_json::json!({ "error": "could not create the project and chat" });
    };
    let _ = window.update(cx, |_, window, _| window.on_next_frame(tick));
    timer(1500).await;
    let select = async |ms: u64, cx: &mut AsyncApp| {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut n = 0u32;
        while Instant::now() < end {
            n += 1;
            let _ = ws(window, cx, |w, window, cx| {
                let Some(chat) = w.focused_chat_id().and_then(|id| w.chat_view(&id).cloned())
                else {
                    return;
                };
                chat.update(cx, |chat, cx| chat.perf_select((n as usize * 7) % 400, window, cx));
            });
            timer(16).await;
        }
    };
    set_phase(Some("1 select, no game"));
    select(2000, cx).await;
    set_phase(Some("2 game opens"));
    let _ =
        ws(window, cx, |w, window, cx| w.show_panel(crate::workspace::PaneTab::Game, window, cx));
    let from = Instant::now();
    let facts =
        |cx: &mut AsyncApp| ws(window, cx, |w, _, cx| w.smoke_game_facts(cx)).unwrap_or_default();
    let mut opened = None;
    while opened.is_none() && from.elapsed() < Duration::from_secs(40) {
        timer(20).await;
        if facts(cx)["picture"].as_bool() == Some(true) {
            opened = Some(from.elapsed().as_millis() as u64);
        }
    }
    timer(1500).await;
    set_phase(Some("3 stands still"));
    timer(3000).await;
    set_phase(Some("4 select, still"));
    select(3000, cx).await;
    set_phase(None);
    let _ = ws(window, cx, |w, _, cx| w.demo_game("just-play", cx));
    timer(3000).await;
    let before = facts(cx)["shown"].as_u64().unwrap_or(0);
    set_phase(Some("5 plays"));
    timer(5000).await;
    let shown = facts(cx)["shown"].as_u64().unwrap_or(0) - before;
    set_phase(Some("6 select, plays"));
    select(3000, cx).await;
    set_phase(None);
    serde_json::json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "version": env!("CARGO_PKG_VERSION"),
        "firstPictureMs": opened,
        "picturesASecond": shown as f32 / 5.0,
        "facts": facts(cx),
        "phases": report(),
    })
}

/// `BHIPPI_PERF_WHAT=e2e`: a real piece of work with real agents, start to
/// finish, the way a user would do it: a new project folder, a chat, one
/// message asking for a small web page, then waiting for the agent to finish.
///
/// `BHIPPI_PERF_AGENTS` names the agents to try, separated by `;` (the ids
/// are printed first as `AGENTS …`). Each spends its signed-in account's
/// usage. For each one the report says how long the first sign of life and
/// the whole turn took, what the chat holds (messages, tools, the task list,
/// errors), which files exist afterwards, and the frame times meanwhile.
async fn bench_e2e(
    window: WindowHandle<Shell>,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> serde_json::Value {
    use bhippi_ui::TranscriptItem as Item;
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    timer(1500).await;
    let known = ws(window, cx, |w, _, _| {
        w.agents().iter().map(|a| (a.id.clone(), a.display_name.clone())).collect::<Vec<_>>()
    })
    .unwrap_or_default();
    println!("AGENTS {known:?}");
    let wanted: Vec<String> = std::env::var("BHIPPI_PERF_AGENTS")
        .unwrap_or_default()
        .split(';')
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect();
    let minutes: u64 =
        std::env::var("BHIPPI_PERF_MINUTES").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let prompt = std::env::var("BHIPPI_PERF_PROMPT").unwrap_or_else(|_| {
        "Build a small to-do list web page in this folder: index.html, style.css and app.js \
         (add a task, tick it done, delete it, kept in localStorage). Write a task list for \
         yourself first and keep it up to date as you go. Do not ask me anything; when the \
         three files are written, say in two lines what you made."
            .to_string()
    });
    let _ = window.update(cx, |_, window, _| window.on_next_frame(tick));

    let mut runs = Vec::new();
    for agent in &wanted {
        if !known.iter().any(|(id, _)| id == agent) {
            runs.push(serde_json::json!({ "agent": agent, "error": "no such agent in this app" }));
            continue;
        }
        let dir = data_dir.join(format!("Todo Page {agent}"));
        let _ = std::fs::create_dir_all(&dir);
        let made = ws(window, cx, |w, window, cx| {
            w.set_default_agent(agent);
            // The run cannot answer permission cards: the agent may write freely
            // in its own throwaway folder.
            w.set_default_mode(bhippi_protocol::PermissionMode::FullAuto);
            let project = w.add_project(&dir.to_string_lossy(), window, cx)?;
            let chat = w.create_chat(&project.id, OpenMode::Replace, window, cx)?;
            Some(chat.id)
        });
        let Ok(Some(chat)) = made else {
            let error = ws(window, cx, |w, _, _| w.error().map(str::to_string)).ok().flatten();
            runs.push(serde_json::json!({ "agent": agent, "error": "no chat", "shown": error }));
            continue;
        };
        let phase: &'static str = Box::leak(format!("e2e {agent}").into_boxed_str());
        set_phase(Some(phase));
        let started = Instant::now();
        let sent = ws(window, cx, |w, _, _| w.send_message(&chat, prompt.clone())).unwrap_or(false);
        let deadline = started + Duration::from_secs(minutes * 60);
        let (mut first_sign, mut first_text, mut first_plan) = (None, None, None);
        // A second message, sent while the agent works (`BHIPPI_PERF_STEER`).
        let steer = std::env::var("BHIPPI_PERF_STEER").ok().filter(|s| !s.is_empty());
        let (mut steered_at, mut read_at) = (None, None);
        let mut seen_running = false;
        let mut status = ChatStatus::Idle;
        loop {
            timer(250).await;
            let now = ws(window, cx, |w, _, cx| {
                let status =
                    w.chats().iter().find(|c| c.id == chat).map_or(ChatStatus::Error, |c| c.status);
                let (mut items, mut text, mut plan) = (0, false, false);
                if let Some(view) = w.chat_view(&chat) {
                    for item in view.read(cx).transcript().items() {
                        match item {
                            Item::User(_) => {}
                            Item::Assistant(m) => {
                                items += 1;
                                text |= !m.text.is_empty();
                            }
                            Item::Plan(_) => {
                                items += 1;
                                plan = true;
                            }
                            _ => items += 1,
                        }
                    }
                }
                let read = w.chat_view(&chat).is_some_and(|view| {
                    view.read(cx).transcript().items().iter().any(|item| match item {
                        Item::User(m) => m.mid_turn && m.read,
                        _ => false,
                    })
                });
                (status, items, text, plan, read)
            });
            let Ok((now_status, items, text, plan, read)) = now else { break };
            status = now_status;
            let at = started.elapsed().as_secs_f32();
            if items > 0 && first_sign.is_none() {
                first_sign = Some(at);
            }
            if text && first_text.is_none() {
                first_text = Some(at);
            }
            if plan && first_plan.is_none() {
                first_plan = Some(at);
            }
            let running = matches!(status, ChatStatus::Running | ChatStatus::Queued);
            seen_running |= running;
            if read && read_at.is_none() {
                read_at = Some(at);
            }
            // Once it has started working (two things in the chat).
            if let Some(text) = &steer
                && steered_at.is_none()
                && running
                && items >= 2
            {
                let text = text.clone();
                let _ = ws(window, cx, |w, _, _| w.steer_message(&chat, text, Vec::new(), false));
                steered_at = Some(at);
            }
            if (seen_running && !running) || Instant::now() > deadline {
                break;
            }
            // Never started at all (not signed in, the program is missing).
            if !seen_running && started.elapsed() > Duration::from_secs(45) {
                break;
            }
        }
        let seconds = started.elapsed().as_secs_f32();
        set_phase(None);
        let chat_now = ws(window, cx, |w, _, cx| {
            let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
            let (mut plan, mut errors, mut last, mut tools) =
                (Vec::new(), Vec::new(), String::new(), Vec::new());
            if let Some(view) = w.chat_view(&chat) {
                for item in view.read(cx).transcript().items() {
                    let kind = match item {
                        Item::User(_) => "user",
                        Item::Assistant(m) => {
                            if !m.text.is_empty() {
                                last = m.text.to_string();
                            }
                            "assistant"
                        }
                        Item::Thinking(_) => "thinking",
                        Item::Tool(tool) => {
                            tools.push(format!("{tool:?}").chars().take(1500).collect::<String>());
                            "tool"
                        }
                        Item::Approval(_) => "approval",
                        Item::Question(_) => "question",
                        Item::PlanReview(_) => "plan review",
                        Item::Plan(items) => {
                            plan = items
                                .iter()
                                .map(|i| format!("{:?}: {}", i.status, i.content))
                                .collect();
                            "task list"
                        }
                        Item::Error(e) => {
                            errors.push(format!("{e:?}"));
                            "error"
                        }
                        Item::AccountNotice(n) => {
                            errors.push(format!("{n:?}"));
                            "account notice"
                        }
                        _ => "other",
                    };
                    *counts.entry(kind).or_default() += 1;
                }
            }
            let browser = w.is_panel_visible(crate::workspace::PaneTab::Browser);
            let texts: Vec<String> = w
                .chat_view(&chat)
                .map(|view| {
                    view.read(cx)
                        .transcript()
                        .items()
                        .iter()
                        .filter_map(|item| match item {
                            Item::Assistant(m) => Some(m.text.chars().take(160).collect()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            (counts, plan, errors, last, tools, w.error().map(str::to_string), browser, texts)
        });
        let (counts, plan, errors, last, tools, shown, browser, texts) =
            chat_now.unwrap_or_default();
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .map(|d| {
                d.flatten()
                    .filter(|e| e.path().is_file())
                    .map(|e| {
                        let size = e.metadata().map_or(0, |m| m.len());
                        format!("{} ({size} bytes)", e.file_name().to_string_lossy())
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let round1 = |v: Option<f32>| v.map(|v| (f64::from(v) * 10.).round() / 10.);
        let run = serde_json::json!({
            "agent": agent,
            "sent": sent,
            "started": seen_running,
            "finalStatus": format!("{status:?}"),
            "seconds": round1(Some(seconds)),
            "firstSignSeconds": round1(first_sign),
            "firstTextSeconds": round1(first_text),
            "firstTaskListSeconds": round1(first_plan),
            "midTurnSentSeconds": round1(steered_at),
            "midTurnReadSeconds": round1(read_at),
            "items": counts,
            "toolCalls": tools.len(),
            "tools": tools,
            "taskList": plan,
            "errors": errors,
            "errorBar": shown,
            "browserPaneOpen": browser,
            "chatTexts": texts,
            "lastReply": last.chars().take(400).collect::<String>(),
            "files": files,
        });
        println!("RUN {run}");
        runs.push(run);
        timer(1000).await;
    }
    serde_json::json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "version": env!("CARGO_PKG_VERSION"),
        "agents": known,
        "runs": runs,
        "phases": report(),
    })
}

async fn bench(
    window: WindowHandle<Shell>,
    store: &SharedStore,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> serde_json::Value {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    timer(400).await;

    let words: usize =
        std::env::var("BHIPPI_PERF_WORDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
    let every: u64 =
        std::env::var("BHIPPI_PERF_EVERY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);

    // One plain folder (not git), so every chat shares it and none waits for a worktree.
    let dir = data_dir.join("Perf Project");
    let _ = std::fs::create_dir_all(&dir);
    let setup = ws(window, cx, |w, window, cx| {
        w.set_default_agent(DEMO_AGENT);
        w.set_max_running(LIVE_CHATS);
        let project = w.add_project(&dir.to_string_lossy(), window, cx)?;
        let ids: Vec<String> = (0..LIVE_CHATS)
            .filter_map(|_| w.create_chat(&project.id, OpenMode::Split, window, cx))
            .map(|c| c.id)
            .collect();
        Some(ids)
    });
    let Ok(Some(ids)) = setup else {
        return serde_json::json!({ "error": "could not create the project and chats" });
    };
    if ids.len() != LIVE_CHATS {
        return serde_json::json!({ "error": format!("created {} chats", ids.len()) });
    }
    let long = ids[0].clone();

    // 10,000 stored messages in the first chat, then its pane loads them as on opening.
    let history = synthetic_history(LONG_CHAT_MESSAGES);
    let insert_started = Instant::now();
    let inserted =
        store.lock().unwrap_or_else(PoisonError::into_inner).append_events(&long, &history);
    if let Err(err) = inserted {
        return serde_json::json!({ "error": format!("could not store the history: {err}") });
    }
    let insert_ms = insert_started.elapsed().as_millis();
    let on_screen: Vec<String> = ids[..4].to_vec();
    let load_ms = ws(window, cx, |w, window, cx| {
        let started = Instant::now();
        w.show_chats(&on_screen, window, cx);
        started.elapsed().as_millis()
    })
    .unwrap_or_default();
    let items =
        ws(window, cx, |w, _, cx| w.chat_view(&long).map_or(0, |v| v.read(cx).transcript().len()))
            .unwrap_or(0);

    let _ = window.update(cx, |_, window, _| window.on_next_frame(tick));
    timer(1000).await;

    // Idle: nothing moves.
    set_phase(Some("idle"));
    timer(3000).await;

    // Scroll the long chat upwards, 90 px every 16 ms.
    set_phase(Some("scroll"));
    let scroll_end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < scroll_end {
        let _ = ws(window, cx, |w, _, cx| {
            if let Some(view) = w.chat_view(&long).cloned() {
                view.update(cx, |v, cx| v.scroll_by(px(-90.), cx));
            }
        });
        timer(16).await;
    }
    // The same by the wheel, from the newest message up: it must leave the
    // bottom although the chat follows new content there.
    let place = |cx: &mut AsyncApp| {
        ws(window, cx, |w, _, cx| w.chat_view(&long).map(|v| v.read(cx).transcript_place()))
            .ok()
            .flatten()
    };
    let _ = ws(window, cx, |w, _, cx| {
        if let Some(view) = w.chat_view(&long).cloned() {
            view.update(cx, |v, cx| v.scroll_to_bottom(cx));
        }
    });
    set_phase(None);
    timer(300).await;
    let before = place(cx);
    if let Some((bounds, ..)) = before {
        set_phase(Some("wheel"));
        turn_wheel(window, bounds.center(), -1, cx).await;
        set_phase(None);
    }
    let after = place(cx);
    println!("WHEEL chat rows at the top: {:?} to {:?}", before.map(|p| p.1), after.map(|p| p.1));
    let _ = ws(window, cx, |w, _, cx| {
        if let Some(view) = w.chat_view(&long).cloned() {
            view.update(cx, |v, cx| v.scroll_to_bottom(cx));
        }
    });
    set_phase(None);
    timer(500).await;

    // Everyone streams at once.
    let prompt = format!("stream {words} every {every} ms");
    let sent = ws(window, cx, |w, _, _| {
        ids.iter().filter(|id| w.send_message(id, prompt.clone())).count()
    })
    .unwrap_or(0);
    set_phase(Some("stream"));
    let stream_started = Instant::now();
    let deadline = stream_started + Duration::from_secs(16);
    let mut seen_running = false;
    loop {
        timer(100).await;
        let statuses = ws(window, cx, |w, _, _| {
            ids.iter()
                .map(|id| {
                    w.chats().iter().find(|c| &c.id == id).map_or(ChatStatus::Error, |c| c.status)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        let running = statuses
            .iter()
            .filter(|s| matches!(s, ChatStatus::Running | ChatStatus::Queued))
            .count();
        seen_running |= running > 0;
        if (seen_running && running == 0) || Instant::now() > deadline {
            break;
        }
    }
    let stream_secs = stream_started.elapsed().as_secs_f32();
    set_phase(None);

    // What reached the screen: the long chat's last reply length.
    let streamed = ws(window, cx, |w, _, cx| {
        on_screen
            .iter()
            .filter_map(|id| w.chat_view(id))
            .map(|v| {
                v.read(cx)
                    .transcript()
                    .items()
                    .iter()
                    .rev()
                    .find_map(|item| match item {
                        bhippi_ui::TranscriptItem::Assistant(m) => Some(m.text.len()),
                        _ => None,
                    })
                    .unwrap_or(0)
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();

    serde_json::json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "version": env!("CARGO_PKG_VERSION"),
        "longChat": { "messages": LONG_CHAT_MESSAGES, "items": items, "insertMs": insert_ms, "loadMs": load_ms },
        "liveChats": LIVE_CHATS,
        "onScreen": on_screen.len(),
        "sent": sent,
        "wordsPerChat": words,
        "everyMs": every,
        "streamSeconds": (f64::from(stream_secs) * 10.).round() / 10.,
        "streamedBytesOnScreen": streamed,
        "phases": report(),
    })
}
