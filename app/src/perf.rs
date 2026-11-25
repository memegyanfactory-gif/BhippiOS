//! `--perf`: a frame-time benchmark against a throwaway data folder.
//!
//! One project with eight demo-agent chats; one of them holds 10,000 stored
//! messages. Four chats are on screen (2x2, the long one among them) with the
//! live wallpaper kept playing around the projects window. Three phases are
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

/// True in a `--perf` run: the shell records frame times and keeps the
/// wallpaper playing behind the projects window.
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
        let report = bench(window, &store, &data_dir, cx).await;
        let ok = report.get("error").is_none();
        println!("PERF {report}");
        EXIT_CODE.store(if ok { 0 } else { 1 }, Ordering::SeqCst);
        drop(store);
        let _ = window.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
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

    let _ = window.update(cx, |shell, window, cx| {
        shell.open_window(cx);
        shell.keep_wallpaper_playing(cx);
        window.on_next_frame(tick);
    });
    timer(1000).await;
    let wallpaper = window.update(cx, |shell, _, cx| shell.video_playing(cx)).unwrap_or(false);

    // Idle: the wallpaper plays, nothing else moves.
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
        "wallpaperPlaying": wallpaper,
        "phases": report(),
    })
}
