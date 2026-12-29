//! The composer's usage ring and its popover: "Your usage limits · Team",
//! one meter per plan-limit window, the chat's context use, and when the
//! reading was taken.
//!
//! The ring shows the fullest limit window (else the context window); a
//! click opens the popover above it, right-aligned. Esc or a click outside
//! closes it.

use bhippi_protocol::{RingValue, now_ms};
use gpui::{
    AnyElement, Context, Corner, Div, FontWeight, MouseButton, SharedString, Stateful, Window,
    anchored, div, point, prelude::*, px, svg,
};

use super::picker::{LIMITS_CONTEXT, Popup};
use super::{ChatRequest, ChatView, ChatViewEvent};
use crate::icons::{Icon, icon, ring_path, ring_track_path};
use crate::kit::tooltip;
use crate::limits::{
    LocalModelState, LocalPhase, level_color, meter_row, ring_hint, speed_text, tokens_short,
    updated_text, window_row,
};
use crate::theme::{
    FONT_UI, ICON_XS, RADIUS, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META,
    TEXT_UI, Theme,
};

/// The popover's width.
const WIDTH: f32 = 340.;
const RING: f32 = 16.;

impl ChatView {
    /// Opens the usage-limits popover.
    pub(super) fn open_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.limits_open = true;
        self.picker_open = false;
        self.mode_menu_open = false;
        self.qp.close_menu();
        window.focus(&self.limits_focus);
        cx.notify();
    }

    /// What the ring shows now.
    fn ring_value(&self, now: i64) -> RingValue {
        let context = self.context_reading().map(|(_, _, fraction)| fraction * 100.);
        RingValue::pick(self.limits.snapshot.as_ref(), context, now)
    }

    /// Context use now: tokens used, the window, and the share (0–1). When
    /// the CLI gives tokens but no window size (several ACP agents,
    /// Antigravity among them), the model's known size is used.
    fn context_reading(&self) -> Option<(u64, u64, f64)> {
        // A model on this PC: its size is known before the first answer.
        if let Some(local) = self.local_model() {
            let usage = self.transcript.usage();
            let (used, limit) = local.context_reading(
                usage.and_then(|u| u.context_used),
                usage.and_then(|u| u.context_limit),
                self.busy(),
            )?;
            return Some((used, limit, (used as f64 / limit as f64).clamp(0., 1.)));
        }
        let usage = self.transcript.usage()?;
        let used = usage.context_used.or(usage.input_tokens)?;
        let limit = usage.context_limit.filter(|l| *l > 0).or_else(|| {
            let choice = self.picker.choice()?;
            bhippi_protocol::known_context_window(&choice.agent_id, choice.model.as_deref())
        })?;
        Some((used, limit, (used as f64 / limit as f64).clamp(0.0, 1.0)))
    }

    /// Tokens in the context and its size, for a chat with a model on this
    /// PC (also during its first answer); `None` while there are none.
    pub fn local_context(&self) -> Option<(u64, u64)> {
        self.local_model()?;
        self.context_reading().map(|(used, limit, _)| (used, limit)).filter(|(used, _)| *used > 0)
    }

    /// The small round meter left of the mic: the fullest limit window's
    /// share (else the context window's), coloured by how full it is.
    pub(super) fn render_context_ring(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.picker.choice()?;
        let now = now_ms() / 1000;
        let value = self.ring_value(now);
        let hover = theme.bg_hover;
        // The meter has a box of its own, so that a number can stand beside it.
        let mut meter = div().relative().flex_none().size(px(RING)).child(
            svg()
                .path(ring_track_path())
                .absolute()
                .top_0()
                .left_0()
                .size(px(RING))
                .text_color(theme.bg_active),
        );
        if let Some(pct) = value.pct() {
            meter = meter.child(
                svg()
                    .path(ring_path(bhippi_protocol::percent_floor(pct)))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size(px(RING))
                    .text_color(level_color(pct, theme)),
            );
        }
        let mut ring = div()
            .id("context-ring")
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(RING + 8.))
            .mx(px(2.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(self.limits_open, |d| d.bg(hover))
            .when(!self.limits_open, |d| d.hover(move |s| s.bg(hover)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.chip_pressed(Popup::Limits, event, window, cx)
                }),
            );
        ring = ring.child(meter);
        let hint = match &value {
            RingValue::Limit { .. } => {
                let window = self.limits.snapshot.as_ref().and_then(|s| s.most_used(now));
                window.map(|w| ring_hint(w, now)).unwrap_or_default()
            }
            RingValue::Context(pct) => {
                format!("{}% of context used", bhippi_protocol::percent_floor(*pct))
            }
            RingValue::Empty => "Usage".into(),
        };
        if !self.limits_open {
            ring = ring.tooltip(tooltip(format!("{hint} · click for usage limits")));
        }
        if self.local_model().is_some()
            && let Some(pct) = value.pct()
        {
            ring = ring.w_auto().gap(px(SPACE_SM)).px(px(SPACE_XS)).child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(format!("{}%", bhippi_protocol::percent_floor(pct))),
            );
        }
        Some(ring.children(self.limits_open.then(|| self.render_limits_anchor(theme, cx))))
    }

    /// The popover, anchored at the ring's top-right corner.
    fn render_limits_anchor(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .right_0()
            .w(px(0.))
            .h(px(0.))
            .child(
                crate::layer(
                    anchored()
                        .anchor(Corner::BottomRight)
                        .offset(point(px(0.), px(-10.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(self.render_limits_popover(theme, cx)),
                )
                .with_priority(1),
            )
            .into_any_element()
    }

    fn render_limits_popover(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let now_ms = now_ms();
        let now = now_ms / 1000;
        let snapshot = self.limits.snapshot.as_ref();
        let agent_id = self.picker.choice().map(|c| c.agent_id.to_string());

        let plan = snapshot.and_then(|s| s.plan.clone());
        let title = div()
            .flex()
            .items_center()
            .gap(px(SPACE_XS))
            .flex_1()
            .min_w_0()
            .text_size(px(TEXT_UI))
            .font_weight(FontWeight::SEMIBOLD)
            .child(if self.limits.supported { "Your usage limits" } else { "Usage" })
            .when_some(plan, |d, plan| {
                d.child(
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.text_muted)
                        .child(format!("· {plan}")),
                )
            });
        let muted = theme.text_muted;
        let text = theme.text;
        let see_all = div()
            .id("limits-see-all")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_XS))
            .px(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_META))
            .text_color(muted)
            .cursor_pointer()
            .hover(move |s| s.text_color(text))
            .child("See all")
            .child(icon(Icon::ArrowRight).size(px(ICON_XS)).text_color(muted))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_popups(window, cx);
                cx.emit(ChatViewEvent::Request(ChatRequest::OpenUsage {
                    agent_id: agent_id.clone(),
                }));
            }));
        let header = div().flex().items_center().gap(px(SPACE_MD)).child(title).child(see_all);
        // Which account these limits belong to, when the agent has several.
        let account = self.limits.account.clone().map(|account| {
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(Icon::Switch).size(px(ICON_XS)).text_color(theme.text_muted))
                .child(div().min_w_0().truncate().child(account))
        });

        let windows: Vec<Div> = snapshot
            .map(|s| s.windows.iter().map(|w| window_row(w, now, theme)).collect())
            .unwrap_or_default();
        let note =
            |text: String| div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(text);
        let body = if let Some(local) = self.local_model() {
            local_facts(local, theme)
        } else if !self.limits.supported {
            let agent = self.picker.chip().map(|chip| chip.provider_name.to_string());
            vec![note(match agent {
                Some(agent) => format!("Limits not reported by {agent}"),
                None => "This agent doesn't report usage limits".into(),
            })]
        } else if windows.is_empty() {
            vec![note("Send a message to see your limits".into())]
        } else {
            windows
        };

        let footer = snapshot.map(|s| {
            div()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(updated_text(s.updated_at_ms, now_ms))
        });

        div()
            .id("limits-popover")
            .key_context(LIMITS_CONTEXT)
            .track_focus(&self.limits_focus)
            .on_action(cx.listener(Self::menu_dismiss))
            .on_mouse_down_out(cx.listener(|this, event, window, cx| {
                this.dismiss_from_outside(Popup::Limits, event, window, cx)
            }))
            .occlude()
            .cursor_default()
            .flex()
            .flex_col()
            .gap(px(SPACE_LG))
            .w(px(WIDTH))
            .p(px(SPACE_LG + 2.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_lg()
            .font_family(FONT_UI)
            .text_color(theme.text)
            .child(header)
            .children(account)
            .children(body)
            .child(div().h(px(1.)).w_full().bg(theme.border))
            .child(self.render_context_meter(theme))
            .children(footer)
    }

    /// "Context · 102k / 200k tokens · 51%", or a note before any reading.
    fn render_context_meter(&self, theme: &Theme) -> Div {
        let usage = self.transcript.usage();
        match self.context_reading() {
            Some((used, limit, fraction)) => {
                let pct = fraction * 100.;
                let detail: SharedString =
                    format!("{} / {} tokens", tokens_short(used), tokens_short(limit)).into();
                let row =
                    meter_row("Context", detail, pct, bhippi_protocol::percent_floor(pct), theme);
                if self.local_model().is_none() {
                    return row;
                }
                div().flex().flex_col().gap(px(SPACE_SM)).child(row).child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child(format!("Makes room by itself at {}", tokens_short(limit / 5 * 4))),
                )
            }
            None => div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .text_size(px(TEXT_UI))
                .child(div().flex_1().child("Context"))
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(
                    match usage.and_then(|u| u.total_tokens()) {
                        Some(tokens) => format!("{} tokens this chat", tokens_short(tokens)),
                        None => "No reading yet".into(),
                    },
                )),
        }
    }
}

/// What is known about a model on this PC, as label and value.
fn local_facts(local: &LocalModelState, theme: &Theme) -> Vec<Div> {
    let phase = match &local.phase {
        LocalPhase::Off => "Loads when you write",
        LocalPhase::Missing => "Not on this PC",
        LocalPhase::Downloading(_) => "Downloading",
        LocalPhase::Loading => "Loading",
        LocalPhase::Ready => "Ready",
        LocalPhase::Failed(_) => "Did not load",
    };
    let memory = |mib: u32| format!("{:.1} GB", f64::from(mib) / 1024.);
    let speed = |s: Option<f64>| s.map(speed_text);
    [
        ("Model", Some(local.name.to_string())),
        ("State", Some(phase.to_string())),
        (
            "Runs on",
            local.mode.map(|m| {
                if m == "CPU" { "Processor" } else { "Graphics card + processor" }.to_string()
            }),
        ),
        ("Graphics memory", local.gpu_mib.map(memory)),
        ("Writing", speed(local.writing)),
        ("Reading", speed(local.reading)),
        ("Limits", Some("None \u{b7} runs on this PC".to_string())),
    ]
    .into_iter()
    .filter_map(|(label, value)| {
        Some(
            div()
                .flex()
                .items_center()
                .text_size(px(TEXT_META))
                .child(div().flex_1().text_color(theme.text_muted).child(label))
                .child(div().text_color(theme.text).child(value?)),
        )
    })
    .collect()
}
