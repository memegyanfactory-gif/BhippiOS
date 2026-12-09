//! Mobile plan, phase M0: can GPUI paint a live phone screen?
//!
//! Shows a phone-sized picture that changes every frame (a fresh
//! `RenderImage` each time, the old one's texture freed), and prints how
//! many frames were made and painted. CPU and memory are measured from
//! outside while it runs. Not product code.
//!
//! Flags: `--fps <n>` (30), `--w <px>` (1080), `--h <px>` (2400),
//! `--secs <n>` (30), `--keep` (never free old textures, to show the leak).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Application, AsyncApp, Bounds, Context, Corners, IntoElement,
    ParentElement as _, Render, RenderImage, Styled as _, WeakEntity, Window, WindowBounds,
    WindowOptions, canvas, div, point, px, rgb, size,
};

struct Spike {
    frame: Option<Arc<RenderImage>>,
    old: Vec<Arc<RenderImage>>,
    painted: Rc<Cell<u64>>,
    keep: bool,
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if !self.keep {
            for old in self.old.drain(..) {
                let _ = window.drop_image(old);
            }
        }
        let frame = self.frame.clone();
        let painted = self.painted.clone();
        div().size_full().bg(rgb(0x101010)).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let Some(frame) = frame else { return };
                    let image = frame.size(0);
                    let (iw, ih) = (image.width.0 as f32, image.height.0 as f32);
                    let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let scale = (bw / iw).min(bh / ih) * 0.94;
                    let (w, h) = (iw * scale, ih * scale);
                    let origin = point(
                        bounds.origin.x + px((bw - w) / 2.),
                        bounds.origin.y + px((bh - h) / 2.),
                    );
                    let rect = Bounds { origin, size: size(px(w), px(h)) };
                    let _ = window.paint_image(rect, Corners::all(px(28.)), frame, 0, false);
                    painted.set(painted.get() + 1);
                },
            )
            .size_full(),
        )
    }
}

/// One BGRA frame: bands that scroll with `n`, built by copying two ready rows.
fn make(w: u32, h: u32, n: u64, rows: &[Vec<u8>; 2]) -> image::RgbaImage {
    let stride = (w * 4) as usize;
    let mut out = vec![0u8; stride * h as usize];
    for (y, row) in out.chunks_exact_mut(stride).enumerate() {
        let band = ((y as u64 + n * 12) / 96) % 2;
        row.copy_from_slice(&rows[band as usize]);
    }
    image::RgbaImage::from_raw(w, h, out).expect("sized above")
}

fn arg(name: &str, default: u64) -> u64 {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == name {
            return args.next().and_then(|v| v.parse().ok()).unwrap_or(default);
        }
    }
    default
}

fn main() {
    let fps = arg("--fps", 30);
    let (w, h) = (arg("--w", 1080) as u32, arg("--h", 2400) as u32);
    let secs = arg("--secs", 30);
    let keep = std::env::args().any(|a| a == "--keep");
    println!("spike: {w}x{h} at {fps} fps for {secs} s, pid {}", std::process::id());

    Application::new().run(move |cx: &mut App| {
        let painted = Rc::new(Cell::new(0u64));
        let counter = painted.clone();
        let bounds = Bounds::centered(None, size(px(520.), px(960.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let window = cx
            .open_window(options, |_, cx| {
                cx.new(|_| Spike { frame: None, old: Vec::new(), painted, keep })
            })
            .expect("window");
        let view: WeakEntity<Spike> = window.entity(cx).expect("view").downgrade();

        cx.spawn(async move |cx: &mut AsyncApp| {
            let rows = Arc::new([
                [40u8, 200, 90, 255].repeat(w as usize),
                [30u8, 30, 34, 255].repeat(w as usize),
            ]);
            let start = Instant::now();
            let interval = Duration::from_secs_f64(1. / fps as f64);
            let (mut made, mut last_report, mut make_time) = (0u64, 0u64, Duration::ZERO);
            loop {
                let rows = rows.clone();
                let n = made;
                let began = Instant::now();
                let buffer =
                    cx.background_executor().spawn(async move { make(w, h, n, &rows) }).await;
                make_time += began.elapsed();
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                let alive = view.update(cx, |spike, cx| {
                    if let Some(old) = spike.frame.replace(image) {
                        spike.old.push(old);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                made += 1;
                let elapsed = start.elapsed();
                if elapsed.as_secs() >= last_report + 5 {
                    last_report = elapsed.as_secs();
                    println!(
                        "t={:>3}s made={} painted={} ({:.1}/s painted) make={:.2} ms/frame",
                        last_report,
                        made,
                        counter.get(),
                        counter.get() as f64 / elapsed.as_secs_f64(),
                        make_time.as_secs_f64() * 1000. / made as f64,
                    );
                }
                if elapsed.as_secs() >= secs {
                    let _ = cx.update(|cx| cx.quit());
                    break;
                }
                let due = interval * made as u32;
                if due > elapsed {
                    cx.background_executor().timer(due - elapsed).await;
                }
            }
        })
        .detach();
    });
}
