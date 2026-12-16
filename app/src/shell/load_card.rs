//! The card for long work (engine plan §5.6, G3.23): bakes, graphs, renders
//! and exports that run longer than a moment show here with how far they are,
//! Pause and Stop, and "held at 80 %" while the load limit slows them. It
//! comes and goes by itself and does nothing while nothing runs.

use std::time::Duration;

use bhippi_governor::{self as governor, WorkView};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, card, icon_button_sm, tooltip};
use bhippi_ui::theme::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, active_theme};
use gpui::{Context, Render, Window, div, prelude::*, px};

/// Work that ends sooner than this is never shown.
const SOON: f32 = 1.5;
const LOOK: Duration = Duration::from_millis(400);
const WIDTH: f32 = 300.;

#[derive(Default)]
pub struct LoadCard {
    works: Vec<WorkView>,
    /// The limit that holds now, while it slows the work.
    held: Option<u32>,
    /// Smoke: what is shown stays.
    demo: bool,
}

impl LoadCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (tx, rx) = async_channel::bounded(1);
        governor::on_change(move || {
            let _ = tx.try_send(());
        });
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                // Something runs: look until nothing does.
                loop {
                    let Ok(more) = this.update(cx, |this, cx| this.look(cx)) else { return };
                    if !more {
                        break;
                    }
                    cx.background_executor().timer(LOOK).await;
                }
            }
        })
        .detach();
        Self::default()
    }

    fn look(&mut self, cx: &mut Context<Self>) -> bool {
        if self.demo {
            return false;
        }
        let all = governor::works();
        let any = !all.is_empty();
        let works: Vec<_> = all.into_iter().filter(|w| w.seconds >= SOON).collect();
        let held = (!works.is_empty() && governor::held()).then(governor::limit_now);
        if works != self.works || held != self.held {
            (self.works, self.held) = (works, held);
            cx.notify();
        }
        any
    }

    /// Smoke (`load-card`): two pieces of work, one paused.
    pub fn demo(&mut self, cx: &mut Context<Self>) {
        let work = |id, name: &str, progress, paused| WorkView {
            id,
            name: name.into(),
            seconds: 12.,
            progress,
            paused,
        };
        self.demo = true;
        self.works = vec![
            work(1, "Painting chair.paint.txt", Some(0.42), false),
            work(2, "Rendering market.model.txt", None, true),
        ];
        self.held = Some(80);
        cx.notify();
    }
}

impl Render for LoadCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.works.is_empty() {
            return div().into_any_element();
        }
        let theme = active_theme(window, cx);
        let mut body = card(&theme).occlude().w(px(WIDTH)).p(px(SPACE_SM)).gap(px(SPACE_SM));
        for w in &self.works {
            let (id, paused) = (w.id, w.paused);
            let state = match (paused, self.held, w.progress) {
                (true, ..) => "Paused".to_string(),
                (_, Some(limit), Some(p)) => format!("{:.0} % · held at {limit} %", p * 100.),
                (_, Some(limit), None) => format!("Held at {limit} %"),
                (_, None, Some(p)) => format!("{:.0} %", p * 100.),
                _ => "Working".to_string(),
            };
            let held = self.held.is_some() && !paused;
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(TEXT_UI))
                                    .text_color(theme.text)
                                    .ellipsis()
                                    .child(w.name.clone()),
                            )
                            .child(
                                icon_button_sm(
                                    format!("work-pause-{id}"),
                                    if paused { Icon::Play } else { Icon::Pause },
                                    &theme,
                                )
                                .tooltip(tooltip(if paused { "Go on" } else { "Pause" }))
                                .on_click(move |_, _, _| governor::pause(id, !paused)),
                            )
                            .child(
                                icon_button_sm(format!("work-stop-{id}"), Icon::Stop, &theme)
                                    .tooltip(tooltip("Stop this work"))
                                    .on_click(move |_, _, _| governor::cancel(id)),
                            ),
                    )
                    .child(
                        div().h(px(3.)).rounded_full().overflow_hidden().bg(theme.border).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui::relative(w.progress.unwrap_or(0.)))
                                .bg(if paused { theme.text_faint } else { theme.accent }),
                        ),
                    )
                    .child(
                        div()
                            .id(("work-state", id as usize))
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .when(held, |d| {
                                d.child(icon(Icon::Gauge).size(px(12.)).text_color(theme.text_muted)).tooltip(tooltip(
                                    "Slowed so this PC stays under your load limit (Settings \u{203a} 3D & engine)",
                                ))
                            })
                            .child(state),
                    ),
            );
        }
        div().p(px(SPACE_MD)).child(body).into_any_element()
    }
}
