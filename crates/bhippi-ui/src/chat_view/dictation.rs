//! Dictating into this composer: the lit mic, the live waveform beside the
//! model chip, words appearing in the input (italic and muted until final),
//! ↵ on the send button, and the hint when voice cannot be used. The logic
//! lives in [`crate::dictation`]; the host's voice service sends
//! [`DictationUpdate`]s through [`ChatView::dictation_update`].

use std::time::Duration;

use gpui::{AnyElement, Context, Focusable, SharedString, Stateful, Task, div, prelude::*, px};

use super::{ChatRequest, ChatView, ChatViewEvent};
use crate::dictation::{
    DictationStop, DictationUpdate, GhostFate, WAVE_BARS, WAVE_FPS, Waveform, bar_height,
};
use crate::icons::{Icon, icon};
use crate::kit::tooltip;
use crate::theme::{ICON, ICON_BUTTON, RADIUS_SM, SPACE_SM, TEXT_META, Theme};

/// The placeholder an engine without live words shows while it listens.
pub const LISTENING: &str = "Listening\u{2026}";
/// How long a hint or notice stays under the composer.
const HINT_FOR: Duration = Duration::from_secs(8);
/// The waveform's tallest bar.
const WAVE_MAX: f32 = 16.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Phase {
    #[default]
    Off,
    /// The mic is open for this composer.
    Listening,
    /// Stopped with the mic button; the last words are on their way.
    Finishing,
}

/// The composer's dictation state.
#[derive(Default)]
pub(super) struct Dictation {
    pub phase: Phase,
    wave: Waveform,
    /// Why dictation cannot run, with a link to Settings › Voice.
    hint: Option<SharedString>,
    /// A short message ("Didn't hear anything.").
    notice: Option<SharedString>,
    /// Moves the waveform while listening.
    ticker: Option<Task<()>>,
    /// Clears the hint or notice.
    hint_timer: Option<Task<()>>,
}

impl ChatView {
    /// Whether this composer is being dictated into.
    pub fn is_dictating(&self) -> bool {
        self.dictation.phase != Phase::Off
    }

    /// Whether the composer's input has the keyboard focus.
    pub fn composer_focused(&self, window: &gpui::Window, cx: &gpui::App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// An update from the host's voice service for this composer.
    pub fn dictation_update(&mut self, update: DictationUpdate, cx: &mut Context<Self>) {
        let off = self.dictation.phase == Phase::Off;
        match update {
            DictationUpdate::Listening => {
                self.dictation.phase = Phase::Listening;
                self.dictation.hint = None;
                self.dictation.notice = None;
                self.dictation.wave = Waveform::default();
                self.start_wave(cx);
            }
            DictationUpdate::Level(level) => {
                if self.dictation.phase == Phase::Listening {
                    self.dictation.wave.feed(level);
                }
                return;
            }
            DictationUpdate::Interim(words) if !off => {
                self.edit_draft(|d| d.interim(&words), cx);
            }
            DictationUpdate::Final(words) if !off => {
                self.edit_draft(|d| d.commit(&words), cx);
            }
            DictationUpdate::Transcribing => {}
            DictationUpdate::Notice(text) => self.show_hint(None, Some(text.into()), cx),
            DictationUpdate::Stopped => {
                if !off {
                    self.edit_draft(|d| d.drop_ghost(), cx);
                }
                self.end_dictation();
            }
            DictationUpdate::Unavailable(why) => {
                if !off {
                    self.edit_draft(|d| d.drop_ghost(), cx);
                }
                self.end_dictation();
                self.show_hint(Some(why.into()), None, cx);
            }
            DictationUpdate::Interim(_) | DictationUpdate::Final(_) => {}
        }
        cx.notify();
    }

    /// The mic button or its shortcut on a composer that dictates into
    /// itself: start (the host answers), or stop and finish the words.
    pub fn toggle_dictation(&mut self, cx: &mut Context<Self>) {
        match self.dictation.phase {
            Phase::Listening => self.stop_dictation(DictationStop::Mic, cx),
            Phase::Off | Phase::Finishing => {
                self.dictation.hint = None;
                cx.emit(ChatViewEvent::Mic);
            }
        }
        cx.notify();
    }

    /// Stops dictating (Enter, Esc or the mic) and tells the host.
    pub(super) fn stop_dictation(&mut self, how: DictationStop, cx: &mut Context<Self>) {
        if self.dictation.phase == Phase::Off {
            return;
        }
        let plan = how.plan();
        match plan.ghost {
            GhostFate::Keep => self.edit_draft(|d| d.keep_ghost(LISTENING), cx),
            GhostFate::Drop => self.edit_draft(|d| d.drop_ghost(), cx),
            GhostFate::Wait => {}
        }
        if plan.cancel {
            self.end_dictation();
        } else {
            self.dictation.phase = Phase::Finishing;
            self.dictation.ticker = None;
        }
        cx.emit(ChatViewEvent::StopDictation { cancel: plan.cancel });
        cx.notify();
    }

    fn end_dictation(&mut self) {
        self.dictation.phase = Phase::Off;
        self.dictation.ticker = None;
    }

    fn edit_draft(
        &mut self,
        edit: impl FnOnce(&crate::dictation::Draft) -> crate::dictation::Draft,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| {
            let draft = edit(&input.draft());
            input.set_draft(draft, cx);
        });
    }

    fn start_wave(&mut self, cx: &mut Context<Self>) {
        self.dictation.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1000 / WAVE_FPS)).await;
                let alive = this.update(cx, |this, cx| {
                    this.dictation.wave.tick();
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    fn show_hint(
        &mut self,
        hint: Option<SharedString>,
        notice: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.dictation.hint = hint;
        self.dictation.notice = notice;
        self.dictation.hint_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HINT_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.dictation.hint = None;
                this.dictation.notice = None;
                cx.notify();
            });
        }));
    }

    /// The mic button of a composer that dictates into itself: lit with
    /// the accent while listening.
    pub(super) fn render_dictation_mic(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let listening = self.dictation.phase == Phase::Listening;
        let button = if listening {
            div()
                .id("dictate")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(ICON_BUTTON))
                .rounded(px(RADIUS_SM))
                .bg(theme.accent)
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .child(icon(Icon::Mic).size(px(ICON)).text_color(gpui::rgb(0xffffff)))
        } else {
            crate::kit::icon_button("dictate", Icon::Mic, false, theme)
        };
        crate::focus::tab_stop(button, theme.focus_ring)
            .tooltip(tooltip(if listening {
                "Stop dictating (Ctrl+M)"
            } else {
                "Dictate (Ctrl+M)"
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_dictation(cx);
            }))
    }

    /// The room the waveform takes in the control row (0 when hidden), so
    /// the chips give way to it.
    pub(super) fn dictation_wave_width(&self) -> f32 {
        if self.dictation.phase == Phase::Listening {
            WAVE_BARS as f32 * 4. - 2. + SPACE_SM
        } else {
            0.
        }
    }

    /// The live waveform beside the model chip while listening.
    pub(super) fn render_dictation_wave(&self, theme: &Theme) -> Option<AnyElement> {
        if self.dictation.phase != Phase::Listening {
            return None;
        }
        let bars = self.dictation.wave.bars();
        let quiet = gpui::Hsla::from(theme.text_faint).opacity(0.7);
        let loud = theme.text_muted;
        let mut row = div()
            .id("dictation-wave")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(WAVE_MAX + 2.))
            .mr(px(SPACE_SM));
        for level in bars.iter().take(WAVE_BARS) {
            let height = bar_height(*level, WAVE_MAX);
            row = row.child(div().w(px(2.)).h(px(height)).rounded_full().bg(if height <= 2. {
                quiet
            } else {
                loud.into()
            }));
        }
        Some(row.into_any_element())
    }

    /// The hint (voice off, no engine) or a notice, under the input.
    pub(super) fn render_dictation_hint(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let row = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(SPACE_SM))
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted);
        if let Some(hint) = self.dictation.hint.clone() {
            return Some(
                row.child(icon(Icon::Mic).size(px(12.)).text_color(theme.text_faint))
                    .child(hint)
                    .child(
                        div()
                            .id("dictation-settings")
                            .text_color(theme.link)
                            .underline()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .child("Open Settings \u{203a} Voice")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.dictation.hint = None;
                                cx.emit(ChatViewEvent::Request(ChatRequest::VoiceSettings));
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        self.dictation.notice.clone().map(|notice| row.child(notice).into_any_element())
    }
}
