//! The launch splash: on a cold start, a borderless card in the middle of
//! where Bhippi will open, while the app window is made behind it, hidden.
//! Its left column names the app and says what stays private; its corner
//! shows each real start-up step as it happens ([`boot`]); its right side is
//! artwork drawn live ([`art`]). When the app is ready it plays a short
//! finale and opens onto the app window ([`timeline`]).
//!
//! GPUI windows here cannot be see-through (the browser pane needs
//! DirectComposition off), so the finale works with real windows: the app
//! window is cloaked while it loads (it is shown and drawing, but DWM keeps
//! it off screen), the splash grows to exactly the app window's place, the
//! app window is uncloaked underneath, and the splash cuts a hole in itself
//! (a window region) that opens through the mark onto it before closing.
//! There is never a frame where neither shows.
//!
//! Anything going wrong falls back to showing the app window directly.

pub mod art;
pub mod boot;
pub mod timeline;
mod win;

use std::cell::RefCell;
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
use self::win::{DevRect, Insets};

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
    /// The full finale onto the app window.
    Open {
        /// The card's and the app window's client areas when it started.
        card: DevRect,
        main: DevRect,
        maximized: bool,
        /// The splash window's invisible frame round its client area.
        insets: Insets,
    },
    /// Animations off, or no app window to open onto: a plain fade.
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
    /// The splash window's place right now, in device pixels.
    placed: Option<DevRect>,
    placing: bool,
    /// The app window is uncloaked under the splash.
    revealed: bool,
    closing: bool,
    drawn: Option<Sender<()>>,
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
            placed: None,
            placing: false,
            revealed: false,
            closing: false,
            drawn: Some(drawn),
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

    fn start_finale(&mut self) {
        let ending = match (self.motion, self.main, self.hwnd) {
            (true, Some((_, main)), Some(hwnd)) => {
                match (win::window_rect(hwnd), win::client_rect(hwnd), win::client_rect(main)) {
                    (Some(frame), Some(card), Some(rect)) => Ending::Open {
                        card,
                        main: rect,
                        maximized: win::is_maximized(main),
                        insets: Insets::between(frame, card),
                    },
                    _ => Ending::Fade,
                }
            }
            _ => Ending::Fade,
        };
        if let Ending::Open { card, .. } = ending {
            self.placed = Some(card);
        }
        self.finale = Some((Instant::now(), ending));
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

    /// Moves the splash window to `rect` between frames (never while GPUI
    /// is drawing, which a resize would re-enter), then draws it there at
    /// once so the picture keeps up with the window.
    fn place(&mut self, rect: DevRect, insets: Insets, cx: &mut Context<Self>) {
        let Some(hwnd) = self.hwnd else { return };
        if self.placing || self.placed == Some(rect) {
            return;
        }
        self.placing = true;
        cx.spawn(async move |this, cx| {
            win::place(hwnd, insets.around(rect));
            let _ = this.update(cx, |view, _| {
                view.placed = Some(rect);
                view.placing = false;
            });
            win::redraw_now(hwnd);
        })
        .detach();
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
        let dt = self.last.map_or(0., |last| (now - last).as_secs_f32());
        self.last = Some(now);
        let step = self.clock.advance(dt);
        let elapsed = self.elapsed();
        let t = self.clock.t;

        if self.readiness.ready(elapsed) && !self.said_ready {
            self.said_ready = true;
            self.lines.push("Ready", elapsed);
        }
        self.lines.tick(elapsed);
        if self.finale.is_none()
            && finale_due(t, elapsed, self.readiness.ready(elapsed), self.lines.caught_up(elapsed))
        {
            self.start_finale();
        }

        let scale = window.scale_factor().max(0.5);
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let app_bg = bhippi_ui::theme::active_theme(window, cx).bg;
        let whole = Rect { x: 0., y: 0., w: vw, h: vh };

        let (phases, fade, mut frame) = match self.finale {
            Some((at, Ending::Open { card, main, maximized, insets })) => {
                let f = (now - at).as_secs_f32();
                let phases = Phases::at(f);
                let to_stage = |r: DevRect| Rect {
                    x: (r.x - main.x) as f32 / scale,
                    y: (r.y - main.y) as f32 / scale,
                    w: r.w as f32 / scale,
                    h: r.h as f32 / scale,
                };
                // The window grows with the card, between frames.
                let wanted = card.lerp(main, phases.grow);
                self.place(wanted, insets, cx);
                if phases.covered()
                    && let Some(hwnd) = self.hwnd
                {
                    // Edge to edge with the app window, which has no line
                    // round it (and no round corners when maximised).
                    win::border_colour(hwnd, None);
                    if maximized {
                        win::round_corners(hwnd, false);
                    }
                }
                let placed = self.placed.unwrap_or(card);
                let frame = Frame {
                    t,
                    dt: step,
                    phases,
                    card: to_stage(card),
                    stage: to_stage(main),
                    window: Rect { w: vw, h: vh, ..to_stage(placed) },
                    app_bg,
                    fade: 1.,
                };
                (phases, 1., frame)
            }
            Some((at, Ending::Fade)) => {
                let fade = timeline::fade((now - at).as_secs_f32());
                let frame = Frame {
                    t,
                    dt: step,
                    phases: Phases::IDLE,
                    card: whole,
                    stage: whole,
                    window: whole,
                    app_bg,
                    fade,
                };
                (Phases::IDLE, fade, frame)
            }
            None => {
                let frame = Frame {
                    t,
                    dt: step,
                    phases: Phases::IDLE,
                    card: whole,
                    stage: whole,
                    window: whole,
                    app_bg,
                    fade: 1.,
                };
                (Phases::IDLE, 1., frame)
            }
        };
        frame.dt = step;

        // The push: the app shows under the splash, through the mark's counter.
        if phases.opening()
            && let Some((_, Ending::Open { insets, .. })) = self.finale
        {
            self.reveal();
            if let Some(hwnd) = self.hwnd {
                let hole = self.art.borrow().hole(&frame).map(|points| {
                    points
                        .iter()
                        .map(|&(x, y)| {
                            (
                                ((x - frame.window.x) * scale).round() as i32 + insets.0,
                                ((y - frame.window.y) * scale).round() as i32 + insets.1,
                            )
                        })
                        .collect::<Vec<_>>()
                });
                let client = DevRect {
                    x: insets.0,
                    y: insets.1,
                    w: (vw * scale).round() as i32,
                    h: (vh * scale).round() as i32,
                };
                win::cut_hole(hwnd, client, hole.as_deref());
            }
        }
        let finished = match self.finale {
            Some((_, Ending::Open { .. })) => phases.done(),
            Some((_, Ending::Fade)) => fade <= 0.,
            None => false,
        };
        if finished {
            self.close(window, cx);
        } else {
            window.request_animation_frame();
        }

        let art = self.art.clone();
        let drawn = self.drawn.take();
        if drawn.is_some()
            && let Some(hwnd) = self.hwnd
        {
            // The first frame is on its way: show the card once it is up.
            window.on_next_frame(move |_, _| win::cloak(hwnd, false));
        }
        let info = phases.info * fade;
        let painting = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                art.borrow_mut().paint(&frame, window, cx);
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
                root.child(self.info_column(t, info, frame.card)).child(self.status(elapsed, info))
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

    /// The start-up step under way, bottom right.
    fn status(&self, elapsed: f32, info: f32) -> impl IntoElement {
        let (line, age) = self.lines.current(elapsed).unwrap_or(("", 0.));
        let s = ease_out(age / 0.2);
        div()
            .absolute()
            .right(px(18.))
            .bottom(px(15. - 3. * (1. - s)))
            .font_family(FONT_MONO)
            .text_size(px(10.5))
            .line_height(px(12.))
            .text_color(art::ink(0.55))
            .opacity(s * info)
            .child(line.to_string())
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
