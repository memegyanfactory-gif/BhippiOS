//! Live wallpaper demo and benchmark.
//!
//! Window:   cargo run -p bhippi-media --example wallpaper_demo -- --file <video> [--fps 30]
//!           [--exit-after-ms N] [--decode auto|hw|sw] [--still <image>] [--hide-ms A-B]
//! Bench:    cargo run -p bhippi-media --example wallpaper_demo --release -- --bench <video>
//!           [--seconds 20] [--window] [--size 1920x1080] [--fps 30] [--decode auto|hw|sw]
//!
//! The bench prints decoded/dropped frames, decode time (avg/p95), process CPU %
//! (GetProcessTimes) and working set at start and end.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bhippi_media::diagnostics::{ProcessSample, logical_cpus};
use bhippi_media::{
    DecodeMode, PlaybackStats, PlayerOptions, StillWallpaper, VideoPlayer, VideoWallpaper,
    WallpaperEvent,
};
use gpui::{
    App, AppContext, Application, Bounds, Context, Entity, IntoElement, ParentElement, Render,
    Styled, TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, rgb, size,
};

#[derive(Debug)]
struct Args {
    file: Option<PathBuf>,
    still: Option<PathBuf>,
    bench: Option<PathBuf>,
    seconds: u64,
    exit_after_ms: Option<u64>,
    fps: u32,
    window: bool,
    size: (u32, u32),
    decode: DecodeMode,
    hide: Option<(u64, u64)>,
    thumb: Option<(PathBuf, PathBuf)>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        file: None,
        still: None,
        bench: None,
        seconds: 20,
        exit_after_ms: None,
        fps: 30,
        window: false,
        size: (1920, 1080),
        decode: DecodeMode::Auto,
        hide: None,
        thumb: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--file" => args.file = Some(PathBuf::from(value()?)),
            "--still" => args.still = Some(PathBuf::from(value()?)),
            "--bench" => args.bench = Some(PathBuf::from(value()?)),
            "--seconds" => {
                args.seconds = value()?.parse().map_err(|e| format!("--seconds: {e}"))?
            }
            "--exit-after-ms" => {
                args.exit_after_ms =
                    Some(value()?.parse().map_err(|e| format!("--exit-after-ms: {e}"))?)
            }
            "--fps" => args.fps = value()?.parse().map_err(|e| format!("--fps: {e}"))?,
            "--window" => args.window = true,
            "--thumb" => {
                let input = PathBuf::from(value()?);
                let output = PathBuf::from(it.next().ok_or("--thumb <input> <output.png>")?);
                args.thumb = Some((input, output));
            }
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                args.size = (
                    w.parse().map_err(|e| format!("--size: {e}"))?,
                    h.parse().map_err(|e| format!("--size: {e}"))?,
                );
            }
            "--decode" => {
                args.decode = match value()?.as_str() {
                    "auto" => DecodeMode::Auto,
                    "hw" => DecodeMode::Hardware,
                    "sw" => DecodeMode::Software,
                    other => return Err(format!("--decode auto|hw|sw, got {other}")),
                }
            }
            "--hide-ms" => {
                let v = value()?;
                let (a, b) = v.split_once('-').ok_or("--hide-ms A-B")?;
                args.hide = Some((
                    a.parse().map_err(|e| format!("--hide-ms: {e}"))?,
                    b.parse().map_err(|e| format!("--hide-ms: {e}"))?,
                ));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    if let Some((input, output)) = &args.thumb {
        let started = Instant::now();
        match bhippi_media::thumbnail(input, (480, 270)).and_then(|img| {
            img.save(output).map_err(|e| bhippi_media::MediaError::Image {
                path: output.clone(),
                detail: e.to_string(),
            })
        }) {
            Ok(()) => println!("thumbnail -> {} in {:?}", output.display(), started.elapsed()),
            Err(e) => {
                eprintln!("thumbnail failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let (Some(path), false) = (&args.bench, args.window) {
        std::process::exit(headless_bench(path.clone(), &args));
    }
    run_window(args);
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn print_report(
    path: &std::path::Path,
    player: &VideoPlayer,
    stats: &PlaybackStats,
    start: &ProcessSample,
    end: &ProcessSample,
    mode: &str,
) {
    let info = player.info();
    let wall = end.at.saturating_duration_since(start.at).as_secs_f64();
    let (core, machine) = end.cpu_percent_since(start);
    println!("== bench: {} ({mode})", path.display());
    println!(
        "   source {}x{} {} @ {:.3} fps, duration {}, hardware={}, output {}x{}",
        info.source_size.0,
        info.source_size.1,
        info.codec,
        info.frame_rate.unwrap_or(0.0),
        info.duration.map_or("unknown".to_string(), |d| format!("{:.2}s", d.as_secs_f64())),
        info.hardware,
        player.output_size().0,
        player.output_size().1,
    );
    println!(
        "   decoded {} | shown {} ({:.2} fps) | taken by UI {} | dropped late {} | superseded {} | capped {} | loops {}",
        stats.decoded,
        stats.published,
        stats.published as f64 / wall,
        stats.taken,
        stats.dropped_late,
        stats.superseded,
        stats.skipped_for_cap,
        stats.loops,
    );
    println!(
        "   decode+copy per frame: avg {:.2} ms, p95 {:.2} ms; max gap between shown frames {:.1} ms",
        stats.decode_avg.as_secs_f64() * 1e3,
        stats.decode_p95.as_secs_f64() * 1e3,
        stats.max_publish_gap.as_secs_f64() * 1e3,
    );
    println!(
        "   CPU {:.1}% of one core = {:.2}% of machine ({} logical CPUs) over {:.1} s",
        core,
        machine,
        logical_cpus(),
        wall
    );
    println!(
        "   working set {:.1} MB -> {:.1} MB, private {:.1} MB -> {:.1} MB",
        mb(start.working_set),
        mb(end.working_set),
        mb(start.private_bytes),
        mb(end.private_bytes)
    );
}

/// Decode-only benchmark: a consumer thread takes every published frame (as the UI would).
fn headless_bench(path: PathBuf, args: &Args) -> i32 {
    let options = PlayerOptions { max_fps: args.fps, decode_mode: args.decode, looping: true };
    let player = match VideoPlayer::open_with(&path, args.size, options) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("open failed: {e}");
            return 1;
        }
    };
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    player.set_frame_callback(move || {
        let _ = tx.try_send(());
    });
    let warmup = Duration::from_secs(1);
    let total = Duration::from_secs(args.seconds) + warmup;
    let begun = Instant::now();
    let mut start: Option<ProcessSample> = None;
    let mut next_mem_print = begun + warmup + Duration::from_secs(5);
    while begun.elapsed() < total {
        let _ = rx.recv_timeout(Duration::from_millis(50));
        drop(player.take_latest_frame());
        if start.is_none() && begun.elapsed() >= warmup {
            player.reset_stats();
            start = ProcessSample::now();
        }
        if Instant::now() >= next_mem_print {
            next_mem_print += Duration::from_secs(5);
            if let Some(s) = ProcessSample::now() {
                println!(
                    "   t={:>4.1}s working set {:.1} MB",
                    begun.elapsed().as_secs_f64(),
                    mb(s.working_set)
                );
            }
        }
        if let Some(e) = player.take_error() {
            eprintln!("decoder failed: {e}");
            return 1;
        }
    }
    let stats = player.stats();
    match (start, ProcessSample::now()) {
        (Some(s), Some(e)) => print_report(&path, &player, &stats, &s, &e, "headless"),
        _ => eprintln!("could not read process counters"),
    }
    0
}

struct Demo {
    video: Option<Entity<VideoWallpaper>>,
    still: Option<Entity<StillWallpaper>>,
}

impl Render for Demo {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().size_full().bg(rgb(0x101014));
        if let Some(v) = &self.video {
            root = root.child(v.clone());
        } else if let Some(s) = &self.still {
            root = root.child(s.clone());
        }
        root
    }
}

fn run_window(args: Args) {
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1600.), px(900.)), cx);
        let video_path = args.bench.clone().or(args.file.clone());
        let options = PlayerOptions {
            max_fps: args.fps,
            decode_mode: args.decode,
            looping: true,
        };
        let still = args.still.clone();
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Bhippi wallpaper demo".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| {
                let video = video_path.map(|path| {
                    cx.new(|cx| {
                        let w = VideoWallpaper::new(path, options, cx);
                        match &still {
                            Some(s) => w.with_fallback(s.clone()),
                            None => w,
                        }
                    })
                });
                let still = if video.is_none() {
                    still.map(|s| cx.new(|cx| StillWallpaper::new(s, cx)))
                } else {
                    None
                };
                cx.new(|cx| {
                    if let Some(v) = &video {
                        cx.subscribe(v, |_, _, event: &WallpaperEvent, _| match event {
                            WallpaperEvent::VideoFailed(msg) => {
                                eprintln!("video failed, showing fallback: {msg}")
                            }
                        })
                        .detach();
                    }
                    Demo { video, still }
                })
            },
        );
        let window = match window {
            Ok(w) => w,
            Err(e) => {
                eprintln!("could not open window: {e}");
                cx.quit();
                return;
            }
        };
        cx.activate(true);

        let bench = args.bench.clone();
        let seconds = args.seconds;
        let exit_after = args.exit_after_ms.map(Duration::from_millis);
        let hide = args.hide;
        cx.spawn(async move |cx| {
            let video = window
                .update(cx, |demo: &mut Demo, _, _| demo.video.clone())
                .ok()
                .flatten();
            let begun = Instant::now();
            let warmup = Duration::from_secs(2);
            let mut start: Option<ProcessSample> = None;
            let mut hidden = false;
            let mut last_print = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let elapsed = begun.elapsed();
                let player = video
                    .as_ref()
                    .and_then(|v| cx.update(|cx| v.read(cx).player().cloned()).ok().flatten());

                if let (Some((a, b)), Some(v)) = (hide, &video) {
                    let ms = elapsed.as_millis() as u64;
                    let want_hidden = ms >= a && ms < b;
                    if want_hidden != hidden {
                        hidden = want_hidden;
                        let _ = cx.update(|cx| v.update(cx, |w, _| w.set_visible(!hidden)));
                        println!("t={ms} ms: wallpaper {}", if hidden { "hidden (paused)" } else { "shown (resumed)" });
                    }
                }

                if start.is_none()
                    && elapsed >= warmup
                    && let Some(p) = &player
                {
                    p.reset_stats();
                    start = ProcessSample::now();
                }
                if last_print.elapsed() >= Duration::from_secs(5) {
                    last_print = Instant::now();
                    if let (Some(p), Some(s)) = (&player, ProcessSample::now()) {
                        let st = p.stats();
                        let cpu = start.map(|st0| s.cpu_percent_since(&st0).1).unwrap_or(0.0);
                        println!(
                            "t={:>5.1}s shown {} taken {} dropped {} | CPU {:.2}% machine | working set {:.1} MB",
                            elapsed.as_secs_f64(),
                            st.published,
                            st.taken,
                            st.dropped_late + st.superseded,
                            cpu,
                            mb(s.working_set)
                        );
                    }
                }

                let bench_done = bench.is_some() && elapsed >= warmup + Duration::from_secs(seconds);
                let exit_now = exit_after.is_some_and(|d| elapsed >= d);
                if bench_done
                    && let (Some(p), Some(s), Some(e)) = (&player, start, ProcessSample::now())
                {
                    let path = p.path().to_path_buf();
                    print_report(&path, p, &p.stats(), &s, &e, "window 1600x900");
                }
                if bench_done || exit_now {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
            }
        })
        .detach();
    });
}
