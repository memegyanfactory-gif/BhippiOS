//! The launch splash: on a cold start, a borderless card in the middle of
//! where Bhippi will open, while the app window is made behind it, hidden.
//! Its left column names the app and says what stays private; its corner
//! shows each real start-up step as it happens ([`boot`]); its right side is
//! artwork drawn live ([`art`]). When the app is ready it plays a short
//! finale and opens onto the app window ([`timeline`]).
//!
//! The finale ([`overlay`]) is played by a layered, per-pixel-alpha window
//! the size of the app window, drawn on the CPU on a thread of its own and
//! paced by the compositor, so nothing resizes and the app window's first
//! frames on the UI thread cannot hold it up. It starts from a capture of
//! the card, so the hand-over is seamless; the card's window then hides.
//! The app window is cloaked while it loads (shown and drawing, but kept
//! off screen by DWM) and uncloaked under the overlay once the card covers
//! its place; the push then opens a see-through hole onto it. There is
//! never a frame where neither shows.
//!
//! Anything going wrong falls back to showing the app window directly.

pub mod art;
pub mod boot;
mod overlay;
pub mod pace;
pub mod timeline;
mod win;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use bhippi_ui::theme::{FONT_MONO, FONT_UI};
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, DisplayId, FontWeight,
    HighlightStyle, Hsla, IntoElement, ParentElement, Pixels, Render, Rgba, StyledText, Window,
    WindowBounds, WindowKind, WindowOptions, canvas, div, img, prelude::*, px, size,
};

use self::art::{Art, Frame, Rect};
use self::boot::BootEvent;
use self::timeline::{ArtClock, Phases, Readiness, StatusLines, ease_out, finale_due, span};

/// The card at 100 % scale.
pub const CARD: (f32, f32) = (940., 560.);

/// The card's size inside an area of `w` × `h`: [`CARD`], or smaller to
/// keep 32 px clear around it, always 940:560.
pub fn card_size(w: f32, h: f32) -> (f32, f32) {
    let width = CARD.0.min(w - 64.).min((h - 64.) * CARD.0 / CARD.1).max(320.);
    (width, width * CARD.1 / CARD.0)
}

/// An open splash.
pub struct Splash {
    hwnd: isize,
    drawn: Receiver<()>,
}

impl Splash {
    /// Waits (briefly) until the splash has drawn its first frame, so the
    /// card is on screen before the app's window is made.
    pub async fn drawn(&self, cx: &AsyncApp) {
        for _ in 0..40 {
            if self.drawn.try_recv().is_ok() {
                // One more frame for it to reach the screen.
                cx.background_executor().timer(Duration::from_millis(16)).await;
                return;
            }
            cx.background_executor().timer(Duration::from_millis(10)).await;
        }
        // Never drawn in time: show it anyway rather than leave nothing up.
        win::cloak(self.hwnd, false);
    }
}

/// Opens the splash centred on `around` (the app window's place, logical
/// pixels) and starts listening to [`boot`].
pub fn open(
    around: Bounds<Pixels>,
    display: Option<DisplayId>,
    cx: &mut App,
) -> anyhow::Result<Splash> {
    let (w, h) = card_size(f32::from(around.size.width), f32::from(around.size.height));
    let centre = around.center();
    let bounds = Bounds {
        origin: gpui::point(centre.x - px(w / 2.), centre.y - px(h / 2.)),
        size: size(px(w), px(h)),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display,
        app_id: Some("BhippiOS".into()),
        ..Default::default()
    };
    let events = boot::listen();
    let (drawn_tx, drawn) = async_channel::bounded(1);
    let mut splash_hwnd = 0;
    let opened = cx.open_window(options, |window, cx| {
        window.set_window_title("Bhippi OS");
        let hwnd = crate::browser::window_hwnd(window);
        splash_hwnd = hwnd;
        // Off screen until its first frame is drawn (GPUI's first frame can
        // take a moment, and the window would show black until then).
        win::cloak(hwnd, true);
        win::round_corners(hwnd, true);
        win::border_colour(hwnd, Some(0x2e_2e_33));
        win::topmost(hwnd);
        cx.new(|cx| SplashView::new(hwnd, events, drawn_tx, window, cx))
    });
    match opened {
        Ok(_) => Ok(Splash { hwnd: splash_hwnd, drawn }),
        Err(err) => {
            boot::end();
            Err(err)
        }
    }
}

/// Hides or shows the app window while it loads behind the splash.
pub fn cloak(hwnd: isize, on: bool) {
    win::cloak(hwnd, on);
}

/// The smoke run's `splash`: the splash over the (already open) app window,
/// with the start-up steps it would report, then its finale onto the app.
pub fn demo(main: AnyWindowHandle, hwnd: isize, agents: String, projects: usize, cx: &mut App) {
    let Some(rect) = win::visible_rect(hwnd) else { return };
    win::cloak(hwnd, true);
    cx.defer(move |cx| {
        let scale =
            cx.update_window(main, |_, window, _| window.scale_factor()).unwrap_or(1.).max(0.5);
        let around = Bounds {
            origin: gpui::point(px(rect.x as f32 / scale), px(rect.y as f32 / scale)),
            size: size(px(rect.w as f32 / scale), px(rect.h as f32 / scale)),
        };
        if open(around, None, cx).is_err() {
            win::cloak(hwnd, false);
            return;
        }
        boot::say("Opening your data…");
        boot::say("Starting the MCP server");
        boot::say(format!("Loading projects ({projects})"));
        boot::say("Finding agents…");
        boot::say("Preparing panels");
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            boot::app_ready(main, hwnd);
            cx.background_executor().timer(Duration::from_millis(300)).await;
            boot::agents_said(agents);
        })
        .detach();
    });
}

/// How the splash is ending.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ending {
    /// The finale is played by the overlay ([`overlay`]) on its own thread;
    /// the card stays as it was until the overlay is up, then hides.
    Overlay,
    /// No app window to open onto, or the overlay could not start: the card
    /// fades here.
    Fade,
}

pub struct SplashView {
    hwnd: Option<isize>,
    art: Rc<RefCell<Art>>,
    clock: ArtClock,
    born: Instant,
    last: Option<Instant>,
    lines: StatusLines,
    said_ready: bool,
    readiness: Readiness,
    main: Option<(AnyWindowHandle, isize)>,
    finale: Option<(Instant, Ending)>,
    /// Windows' animation effects are on.
    motion: bool,
    /// The app window is uncloaked under the splash.
    revealed: bool,
    closing: bool,
    drawn: Option<Sender<()>>,
    /// `BHIPPI_SPLASH_FRAMES`: frame timings, written when the splash closes.
    log: Option<pace::FrameLog>,
    /// Milliseconds the last paint took.
    paint_ms: Rc<Cell<f32>>,
}

impl SplashView {
    fn new(
        hwnd: isize,
        events: Receiver<BootEvent>,
        drawn: Sender<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |view, cx| view.on_boot(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut lines = StatusLines::default();
        lines.push("Starting Bhippi", 0.);
        Self {
            hwnd: Some(hwnd),
            art: Rc::new(RefCell::new(Art::new(art::launch_seed()))),
            clock: ArtClock::default(),
            born: Instant::now(),
            last: None,
            lines,
            said_ready: false,
            readiness: Readiness::default(),
            main: None,
            finale: None,
            motion: crate::shell::bubble::animations_on(),
            revealed: false,
            closing: false,
            drawn: Some(drawn),
            log: pace::FrameLog::from_env(),
            paint_ms: Rc::default(),
        }
    }

    fn elapsed(&self) -> f32 {
        self.born.elapsed().as_secs_f32()
    }

    fn on_boot(&mut self, event: BootEvent, cx: &mut Context<Self>) {
        let now = self.elapsed();
        match event {
            BootEvent::Line(line) => self.lines.push(line, now),
            BootEvent::Agents(line) => {
                self.lines.push(line, now);
                self.readiness.agents_settled = true;
            }
            BootEvent::AppReady { window, hwnd } => {
                self.main = Some((window, hwnd));
                self.readiness.app_ready_at = Some(now);
            }
        }
        cx.notify();
    }

    /// Starts the finale: the overlay when there is an app window to open
    /// onto, otherwise the fade here.
    fn start_finale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let overlay = match (self.main, self.hwnd) {
            (Some((_, main)), Some(hwnd)) => {
                match (win::client_rect(hwnd), win::client_rect(main)) {
                    (Some(card), Some(rect)) => Some(overlay::Start {
                        card,
                        main: rect,
                        scale: window.scale_factor().max(0.5),
                        kind: if self.motion {
                            overlay::Kind::Open { maximized: win::is_maximized(main) }
                        } else {
                            overlay::Kind::Fade
                        },
                        art: self.art.borrow().clone(),
                        t0: self.clock.t,
                        app_bg: bhippi_ui::theme::active_theme(window, cx).bg,
                    }),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(start) = overlay else {
            self.finale = Some((now, Ending::Fade));
            return;
        };
        self.finale = Some((now, Ending::Overlay));
        let (tx, rx) = async_channel::unbounded();
        overlay::spawn(start, tx);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let gone = this
                    .update_in(cx, |view, window, cx| view.on_overlay(event, window, cx))
                    .unwrap_or(true);
                if gone {
                    return;
                }
            }
            // The overlay went without a word: the card finishes here.
            let failed = overlay::Event::Failed("the finale stopped".into());
            let _ = this.update_in(cx, |view, window, cx| view.on_overlay(failed, window, cx));
        })
        .detach();
    }

    /// What the overlay reports; returns whether it is over.
    fn on_overlay(
        &mut self,
        event: overlay::Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            overlay::Event::Up => {
                // The overlay shows the card now: this window goes.
                if let Some(hwnd) = self.hwnd {
                    win::cloak(hwnd, true);
                }
                false
            }
            overlay::Event::Covered => {
                self.reveal();
                // On top (under the overlay) and focused, so the push opens
                // onto it and not whatever was in front before.
                if let Some((main, _)) = self.main {
                    let _ = main.update(cx, |_, window, _| window.activate_window());
                }
                false
            }
            overlay::Event::Done(frames) => {
                if let Some(log) = &mut self.log {
                    for frame in frames {
                        log.push(frame);
                    }
                }
                self.close(window, cx);
                true
            }
            overlay::Event::Failed(why) => {
                crate::diagnostics::log(&format!("the splash finale could not start: {why}"));
                if let Some(hwnd) = self.hwnd {
                    win::cloak(hwnd, false);
                }
                self.finale = Some((Instant::now(), Ending::Fade));
                self.last = None;
                cx.notify();
                true
            }
        }
    }

    /// The app window comes out from under its cloak (once).
    fn reveal(&mut self) {
        if self.revealed {
            return;
        }
        self.revealed = true;
        if let Some((_, main)) = self.main {
            win::cloak(main, false);
        }
        boot::shown();
    }

    /// The splash is done: the app window shows (and takes focus) and the
    /// splash window goes.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        if let Some(log) = &self.log {
            log.write();
        }
        self.reveal();
        boot::end();
        let main = self.main.map(|(handle, _)| handle);
        cx.defer_in(window, move |_, window, cx| {
            if let Some(main) = main {
                let _ = main.update(cx, |_, window, _| window.activate_window());
            }
            window.remove_window();
        });
    }
}

/// `text` with thin spaces between its letters (GPUI has no letter-spacing).
fn spaced(text: &str) -> String {
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}

fn hsla(c: Rgba) -> Hsla {
    c.into()
}

impl Render for SplashView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        // While the overlay plays the finale this window holds still (the
        // overlay starts from a capture of it), and soon hides.
        let handed_over = matches!(self.finale, Some((_, Ending::Overlay)));
        let dt =
            if handed_over { 0. } else { self.last.map_or(0., |last| (now - last).as_secs_f32()) };
        self.last = Some(now);
        let step = self.clock.advance(dt);
        let elapsed = self.elapsed();
        let t = self.clock.t;

        if !handed_over {
            if self.readiness.ready(elapsed) && !self.said_ready {
                self.said_ready = true;
                self.lines.push("Ready", elapsed);
            }
            self.lines.tick(elapsed);
        }
        if self.finale.is_none()
            && finale_due(t, elapsed, self.readiness.ready(elapsed), self.lines.caught_up(elapsed))
        {
            self.start_finale(window, cx);
        }

        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let app_bg = bhippi_ui::theme::active_theme(window, cx).bg;
        let whole = Rect { x: 0., y: 0., w: vw, h: vh };
        let fade = match self.finale {
            Some((at, Ending::Fade)) => timeline::fade((now - at).as_secs_f32()),
            _ => 1.,
        };
        let frame = Frame {
            t,
            dt: step,
            phases: Phases::IDLE,
            card: whole,
            stage: whole,
            window: whole,
            app_bg,
            fade,
            edges: None,
        };
        match self.finale {
            Some((_, Ending::Fade)) if fade <= 0. => self.close(window, cx),
            // The overlay drives the rest.
            Some((_, Ending::Overlay)) => {}
            _ => window.request_animation_frame(),
        }

        if let Some(log) = &mut self.log
            && !handed_over
        {
            log.push(pace::FrameStat {
                at: elapsed,
                dt,
                finale: -1.,
                work_ms: self.paint_ms.get() + now.elapsed().as_secs_f32() * 1000.,
                sys_ms: 0.,
            });
        }
        let art = self.art.clone();
        let drawn = self.drawn.take();
        if drawn.is_some()
            && let Some(hwnd) = self.hwnd
        {
            // The first frame is on its way: show the card once it is up.
            window.on_next_frame(move |_, _| win::cloak(hwnd, false));
        }
        let paint_ms = self.paint_ms.clone();
        let info = fade;
        let painting = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let started = Instant::now();
                art.borrow_mut().paint(&frame, &mut art::Gpui { window, cx });
                paint_ms.set(started.elapsed().as_secs_f32() * 1000.);
                if let Some(drawn) = drawn {
                    let _ = drawn.try_send(());
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        div().size_full().relative().bg(art::BG_ART).font_family(FONT_UI).child(painting).when(
            info > 0.01,
            |root| {
                root.child(self.info_column(t, info, frame.card))
                    .child(self.status(elapsed, info, frame.card))
            },
        )
    }
}

impl SplashView {
    /// The name, the product line, the credit and the legal lines, fading
    /// in one after another.
    fn info_column(&self, t: f32, info: f32, card: Rect) -> impl IntoElement {
        // Fade in and rise 4 px, `delay` seconds in.
        let shown = |delay: f32, duration: f32| ease_out(span(t, delay, duration));
        let line = |delay: f32| {
            let s = shown(delay, 0.7);
            div().relative().top(px(4. * (1. - s))).opacity(s * info)
        };
        let leave = 1. - info;
        let year = chrono::Local::now().format("%Y").to_string();
        let credit = "Artwork drawn live by Bhippi — a new composition every launch.";
        let bhippi = credit.find("Bhippi").unwrap_or(0);
        let credit = StyledText::new(credit).with_highlights([(
            bhippi..bhippi + "Bhippi".len(),
            HighlightStyle {
                color: Some(hsla(art::green(1.))),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        )]);
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        div()
            .absolute()
            .top(px(card.y))
            .left(px(card.x - 14. * leave))
            .h(px(card.h))
            .w(px(card.w * art::SPLIT))
            .pt(px(30.))
            .px(px(32.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .opacity(shown(0., 0.3) * info)
                    .child(img(crate::shell::art::mark()).flex_none().size(px(28.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .line_height(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(art::ink(0.98))
                                    .child("Bhippi OS"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .text_size(px(9.5))
                                    .line_height(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(art::ink(0.48))
                                    .child(spaced("AGENT WORKSPACE"))
                                    .child(
                                        div().opacity(shown(0.05, 0.4)).child(format!(
                                            "\u{2009} · \u{2009}{}",
                                            spaced(&version)
                                        )),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .text_size(px(10.5))
                    .line_height(px(16.8))
                    .text_color(art::ink(0.44))
                    .child(
                        line(0.42)
                            .mb(px(16.))
                            .text_size(px(11.5))
                            .line_height(px(18.))
                            .text_color(art::ink(0.72))
                            .child(credit),
                    )
                    .child(
                        line(0.54)
                            .mb(px(8.))
                            .child(format!("© {year} Bhippi OS. A personal, private build.")),
                    )
                    .child(line(0.64).mb(px(8.)).child(
                        "Your projects and chats stay on this computer. Agents send only what a \
                         request needs to the providers you connect, under their own terms.",
                    ))
                    .child(
                        line(0.74)
                            .text_size(px(10.))
                            .text_color(art::ink(0.32))
                            .child("Includes open-source software. Notices: Settings › About"),
                    ),
            )
    }

    /// Show real boot events only. Compact cards keep the single-line readout.
    fn status(&self, elapsed: f32, info: f32, card: Rect) -> impl IntoElement {
        let (line, age) = self.lines.current(elapsed).unwrap_or(("", 0.));
        let s = ease_out(age / 0.2);
        let large = card.h >= 480.;
        div()
            .absolute()
            .font_family(FONT_MONO)
            .text_size(px(11.))
            .line_height(px(19.))
            .opacity(info)
            .when(large, |d| {
                d.left(px(card.x + 32.))
                    .top(px(card.y + card.h * 0.43))
                    .w(px(card.w * art::SPLIT - 64.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .h(px(60.))
                    .children(self.lines.history().iter().map(|event| {
                        div().truncate().text_color(art::ink(0.48)).child(format!("  {event}"))
                    }))
            })
            .when(!large, |d| d.right(px(18.)).bottom(px(15.)))
            .child(
                div()
                    .relative()
                    .top(px(3. * (1. - s)))
                    .opacity(0.6 + 0.4 * s)
                    .truncate()
                    .text_color(art::green(0.98))
                    .child(format!("> {line}")),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_fits_its_window_at_940_by_560() {
        assert_eq!(card_size(1360., 860.), (940., 560.));
        // A small window keeps 32 px clear on every side.
        let (w, h) = card_size(900., 560.);
        assert!(w <= 836. && h <= 496.);
        assert!((w / h - 940. / 560.).abs() < 1e-3);
    }

    #[test]
    fn letters_are_spaced_out() {
        assert_eq!(spaced("AB C"), "A\u{2009}B\u{2009} \u{2009}C");
    }
}
