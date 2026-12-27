//! The chat's QP button: the quality pass (docs/qp-plan.md).
//!
//! The core runs the passes (`bhippi_core::qp`); this is what the user sees
//! and presses. A click switches it on, at any moment; a right click offers
//! 3x, 6x and 12x. The button's mark is a loop with one commit on it: the
//! commit breathes while the passes wait for the turn that runs, goes round
//! while one works, and the loop fills with every pass that is done.
//!
//! The mark is a small view of its own ([`QpMark`]): its ticks redraw it
//! and the chat's light chrome, never the transcript, and nothing ticks
//! while it is off or Windows' animation effects are.
//!
//! A pass's message shows as a chip instead of its text, and the live line
//! names the pass and what it works on.

use std::time::{Duration, Instant};

use bhippi_protocol::qp::{self, PASSES, PassMessage, QpPause, QpState, QpView};
use gpui::{
    AnyElement, Context, Corner, Div, Entity, FocusHandle, FontWeight, Hsla, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, SharedString, Stateful, Task, Window, anchored, div,
    point, prelude::*, px, svg,
};

use super::picker::{MODE_CONTEXT, MenuConfirm, MenuDismiss, MenuDown, MenuUp, Popup};
use super::turns::{LiveKind, LiveStatus};
use super::{ChatView, ChatViewEvent};
use crate::icons::{Icon, LOOP_RADIUS, icon, loop_path};
use crate::kit::{menu_separator, popover, popover_title, tooltip};
use crate::motion;
use crate::status;
use crate::theme::{
    FONT_UI, ICON_SM, RADIUS, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme,
    active_theme, mix, ui_prefs,
};
use crate::transcript::TranscriptItem;

/// Size of the button's mark.
const MARK: f32 = 16.;
/// The commit on the loop at rest.
const NODE: f32 = 4.6;
/// Once round the loop.
const LAP: Duration = Duration::from_millis(2600);
/// One slow breath while the passes wait.
const BREATH: Duration = Duration::from_millis(2400);
/// How often a breath draws: slower than the shared tick, because an idle
/// chat may wait like this for hours.
const BREATH_STEP: Duration = Duration::from_millis(80);
/// The sweep of light round the loop when it is switched on.
const SWEEP: motion::Spec =
    motion::Spec { duration: Duration::from_millis(620), ease: motion::ease_out_cubic };
/// The menu's width: each line about a number of passes stays one line.
const MENU_W: f32 = 348.;
/// The button's words are at least this wide, so "QP", "3x" and "2/3" do
/// not move what stands beside them.
const LABEL_W: f32 = 20.;

/// What each number of passes is good for.
const CHOICES: [(&str, &str); 3] = [
    ("Quick", "Checks the result and lifts its weakest points"),
    ("Thorough", "A pass for every stage, one fresh reviewer"),
    ("As good as it gets", "Every stage twice, three fresh reviewers"),
];

/// The quality pass as one chat view shows it.
pub(super) struct Quality {
    view: QpView,
    mark: Entity<QpMark>,
    menu_open: bool,
    /// Highlighted row of the menu.
    highlight: usize,
    focus: FocusHandle,
    /// The mouse went down on the button and closed the menu by that: the
    /// click it becomes does nothing more.
    shut: bool,
    /// The host said how it stands since the chat was loaded: what comes
    /// from now on happens before the user's eyes.
    known: bool,
    /// Shows a made-up state (the smoke run): the host's is ignored.
    demo: bool,
}

impl Quality {
    pub(super) fn new(cx: &mut Context<ChatView>) -> Self {
        Self {
            view: QpView::default(),
            mark: cx.new(|_| QpMark::new()),
            menu_open: false,
            highlight: 0,
            focus: cx.focus_handle(),
            shut: false,
            known: false,
            demo: false,
        }
    }

    /// The transcript was loaded, maybe another chat's.
    pub(super) fn loaded(&mut self) {
        self.known = false;
    }

    pub(super) fn menu_open(&self) -> bool {
        self.menu_open
    }

    pub(super) fn close_menu(&mut self) {
        self.menu_open = false;
    }

    /// Characters of the button's words.
    pub(super) fn label_chars(&self) -> usize {
        label(&self.view).chars().count()
    }

    /// The passes go on by themselves, also when no turn runs just now.
    pub(super) fn at_work(&self) -> bool {
        matches!(self.view.state, QpState::Working | QpState::Reviewing)
    }

    /// The next pass starts in a moment.
    pub(super) fn is_near(&self) -> bool {
        self.view.state == QpState::Working
    }

    /// The fresh reviewer that looks right now.
    pub(super) fn reviewer(&self) -> Option<&str> {
        self.view.reviewer.as_deref().filter(|_| self.view.state == QpState::Reviewing)
    }
}

/// The button's words: "QP" while it is off, "3x" while the passes wait,
/// "2/3" from then on.
fn label(view: &QpView) -> String {
    view.count().unwrap_or_else(|| "QP".into())
}

/// "5 of 8 checks met"; nothing before the benchmark is written.
fn checks_words(view: &QpView) -> Option<String> {
    match (view.met, view.checks) {
        (_, 0) => None,
        (met, all) if met == all => Some(format!("all {all} checks met")),
        (met, all) => Some(format!("{met} of {all} checks met")),
    }
}

/// The button's tooltip: what is going on, more about it, what a click does.
/// `passes`: what a plain click runs; `empty`: nothing was said yet.
fn tip(view: &QpView, passes: u32, empty: bool) -> [String; 3] {
    const OTHERS: &str = "Right-click: 3x, 6x or 12x";
    let and_checks = |words: String| match checks_words(view) {
        Some(checks) => format!("{words} · {checks}"),
        None => words,
    };
    let (pass, total) = (view.pass, view.total);
    match view.state {
        QpState::Off => [
            "Quality pass".into(),
            format!("Checks the result and makes it better, {passes} times in a row"),
            format!("Click: on · {OTHERS}"),
        ],
        QpState::Waiting => [
            format!("Quality pass is on · {total}x"),
            if empty {
                "Starts by itself once your first request is done".into()
            } else {
                "Starts by itself once the agent is done".into()
            },
            format!("Click: off · {OTHERS}"),
        ],
        QpState::Working => [
            qp::words(pass, total, &view.stage),
            checks_words(view).map_or_else(
                || {
                    if pass <= 1 {
                        "Looks at the result and writes down what really good means".into()
                    } else {
                        "Lifts the weakest points".into()
                    }
                },
                |checks| format!("Benchmark: {checks}"),
            ),
            format!("Click: off after this pass · {OTHERS}"),
        ],
        QpState::Reviewing => [
            qp::words(pass, total, ""),
            "First a fresh reviewer looks at the result".into(),
            format!("Click: off · {OTHERS}"),
        ],
        QpState::Paused(QpPause::SwitchedOff) => [
            "Quality pass is off".into(),
            "The pass that runs now is the last one".into(),
            format!("Click: on again · {OTHERS}"),
        ],
        QpState::Paused(why) => [
            format!("Quality pass paused at {pass} of {total}"),
            and_checks(
                match why {
                    QpPause::Failed => "The agent stopped with an error",
                    QpPause::Closed => "Bhippi was closed",
                    _ => "You stopped it",
                }
                .into(),
            ),
            "Click: go on · Right-click: 3x, 6x, 12x or off".into(),
        ],
        QpState::Done { early } => [
            "Quality pass finished".into(),
            and_checks(if early {
                format!("Nothing worth changing was left after pass {pass} of {total}")
            } else {
                format!("{pass} of {total} passes")
            }),
            format!("Click: {passes} more passes · {OTHERS}"),
        ],
    }
}

/// The arguments of `/qp`: how many passes (`Some(None)`: off), or nothing
/// it knows. Without any it is a plain click that never switches off.
fn arguments(args: &str, passes: u32) -> Option<Option<u32>> {
    let args = args.trim().to_lowercase();
    match args.as_str() {
        "" | "on" => Some(Some(passes)),
        "off" | "stop" | "0" => Some(None),
        n => {
            let n = n.trim_end_matches(['x', '×']).trim_start_matches(['x', '×']);
            n.trim().parse().ok().filter(|n| (1..=99).contains(n)).map(|n| Some(qp::passes(n)))
        }
    }
}

// What the host says and what the user does.
impl ChatView {
    /// How the chat's quality pass stands (the host passes on what the core
    /// says, whenever it changes).
    pub fn set_qp(&mut self, view: QpView, cx: &mut Context<Self>) {
        if !self.qp.demo {
            self.show_qp(view, cx);
        }
    }

    fn show_qp(&mut self, view: QpView, cx: &mut Context<Self>) {
        let news = std::mem::replace(&mut self.qp.known, true);
        if self.qp.view == view {
            return;
        }
        self.qp.mark.update(cx, |mark, cx| mark.set(&view, news, cx));
        self.qp.view = view;
        self.sync_live(cx);
        cx.notify();
    }

    /// Shows `view`, whatever the host says (the smoke run's screenshots).
    pub(super) fn demo_qp(&mut self, view: QpView, cx: &mut Context<Self>) {
        self.show_qp(view, cx);
        self.qp.demo = true;
    }

    /// The button was pressed: on, off, or on from where it stands still.
    fn press_qp(&mut self, cx: &mut Context<Self>) {
        let view = &self.qp.view;
        cx.emit(ChatViewEvent::SetQp(match view.state {
            state if state.is_on() => None,
            QpState::Paused(_) => Some(view.total),
            _ => Some(ui_prefs(cx).qp_passes),
        }));
    }

    /// `/qp`, `/qp 6`, `/qp off`.
    pub(super) fn qp_command(&mut self, args: &str, cx: &mut Context<Self>) {
        let view = &self.qp.view;
        // Alone it switches on; what is on or stands still keeps its number.
        let going = view.is_on() || matches!(view.state, QpState::Paused(_));
        let passes = if going { view.total } else { ui_prefs(cx).qp_passes };
        cx.emit(match arguments(args, passes) {
            Some(passes) => ChatViewEvent::SetQp(passes),
            None => ChatViewEvent::Notice("/qp takes 3, 6, 12 or off".into()),
        });
    }

    pub(super) fn open_qp_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let total = self.qp_choice().unwrap_or(ui_prefs(cx).qp_passes);
        self.qp.highlight = PASSES.iter().position(|p| *p == total).unwrap_or(0);
        self.qp.menu_open = true;
        self.picker_open = false;
        self.mode_menu_open = false;
        self.limits_open = false;
        window.focus(&self.qp.focus);
        cx.notify();
    }

    /// The number of passes that is chosen now: none when it is off or done.
    fn qp_choice(&self) -> Option<u32> {
        let view = &self.qp.view;
        (view.is_on() || matches!(view.state, QpState::Paused(_))).then_some(view.total)
    }

    /// A row of the menu: a number of passes, or "Switch off" under them.
    fn choose_qp(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < PASSES.len() || self.qp_choice().is_some() {
            cx.emit(ChatViewEvent::SetQp(PASSES.get(ix).copied()));
        }
        self.close_popups(window, cx);
    }

    fn move_qp_menu(&mut self, delta: isize, cx: &mut Context<Self>) {
        let last = PASSES.len() - usize::from(self.qp_choice().is_none());
        self.qp.highlight = (self.qp.highlight as isize + delta).clamp(0, last as isize) as usize;
        cx.notify();
    }
}

// What the live line and the transcript say.
impl ChatView {
    /// The pass that started the newest turn, if one did.
    fn running_pass(&self) -> Option<PassMessage> {
        let start = self.spans.last()?.user_ix;
        match self.transcript.items().get(start)? {
            TranscriptItem::User(message) => qp::parse(&message.text),
            _ => None,
        }
    }

    /// The live line of a running turn, with the pass in front when it is
    /// one: "Quality pass 2 of 6 · Detail · Editing chair.glb".
    pub(super) fn with_pass(&self, mut live: LiveStatus) -> LiveStatus {
        if let Some(pass) = self.running_pass() {
            // The number of passes may have changed since it was sent.
            let same = self.qp.view.pass == pass.pass && self.qp.view.total >= pass.pass;
            let total = if same { self.qp.view.total } else { pass.total };
            live.text = format!("{} · {}", qp::words(pass.pass, total, &pass.stage), live.text);
        }
        live
    }

    /// The live line while no turn runs but the passes go on: a fresh
    /// reviewer looks, or the next pass is about to go out (`tasks`: what
    /// still runs in the background, which it waits for). And since when.
    pub(super) fn between_passes(&self, tasks: Option<&LiveStatus>) -> Option<(LiveStatus, i64)> {
        let view = &self.qp.view;
        let text = match (view.state, tasks) {
            (QpState::Reviewing, _) => {
                qp::words(view.pass, view.total, "A fresh reviewer looks at it")
            }
            (QpState::Working, Some(tasks)) => {
                format!("{} · {}", qp::words(view.pass, view.total, &view.stage), tasks.text)
            }
            (QpState::Working, None) => qp::words(view.pass, view.total, &view.stage),
            _ => return None,
        };
        let since = if view.since > 0 { view.since } else { bhippi_protocol::now_ms() };
        Some((LiveStatus { kind: LiveKind::Running, text }, since))
    }

    /// A pass's message: a small chip instead of its text, which a click
    /// shows.
    pub(super) fn render_pass(
        &self,
        text: &str,
        ix: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let message = qp::parse(text)?;
        let key = format!("pass-{ix}");
        let open = self.expanded.contains(&key);
        let percent = (message.pass * 100 / message.total.max(1)) as u8;
        let hover = theme.bg_hover;
        let chip = div()
            .id(("pass", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(26.))
            .px(px(10.))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(if open { theme.bg_hover } else { theme.bg_raised })
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .child(ring(
                ICON_SM,
                percent,
                Hsla::from(theme.text_faint).opacity(0.5),
                theme.accent_green.into(),
            ))
            .child(message.words())
            .tooltip(tooltip(if open { "Hide what was asked" } else { "What was asked" }))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, ix, cx)));
        let asked = open.then(|| {
            let (_, asked) = text.split_once(']').unwrap_or(("", text));
            div()
                .max_w(px(600.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_raised)
                .text_size(px(TEXT_META))
                .line_height(gpui::relative(1.5))
                .text_color(theme.text_muted)
                .child(SharedString::from(asked.trim().to_string()))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(SPACE_SM))
                .w_full()
                .child(chip)
                .children(asked)
                .into_any_element(),
        )
    }
}

// The button and its menu.
impl ChatView {
    /// The composer's QP button, always there (`words`: with "QP" or how far
    /// it is beside the mark, when the row has room).
    pub(super) fn render_qp_button(
        &self,
        words: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let view = &self.qp.view;
        let on = view.is_on();
        let accent: Hsla = theme.accent_green.into();
        let (rest, hover) = if on {
            (accent.opacity(0.10), accent.opacity(0.17))
        } else if self.qp.menu_open {
            (theme.bg_hover.into(), theme.bg_hover.into())
        } else {
            (gpui::transparent_black(), theme.bg_hover.into())
        };
        let button = div()
            .id("qp-button")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .h(px(26.))
            .px(px(if words { 7. } else { 4. }))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .bg(rest)
            .hover(move |s| s.bg(hover))
            .text_size(px(TEXT_UI))
            .text_color(if on { theme.text } else { theme.text_muted });
        let button = crate::focus::tab_stop(button, theme.focus_ring)
            .when(on, |b| b.border_color(accent.opacity(0.32)))
            .child(self.qp.mark.clone())
            .when(words, |b| {
                b.child(
                    div()
                        .min_w(px(LABEL_W))
                        .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                        .child(label(view)),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatViewEvent::Activated);
                    this.qp.shut = this.dismissed.take() == Some((Popup::Quality, event.position));
                }),
            )
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                if !std::mem::take(&mut this.qp.shut) || event.is_keyboard() {
                    this.press_qp(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| {
                    this.chip_pressed(Popup::Quality, event, window, cx)
                }),
            )
            // The menu without a mouse, as a menu key or an arrow opens one.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let menu = matches!(key, "up" | "down" | "menu")
                    || (key == "f10" && event.keystroke.modifiers.shift);
                if menu && !this.qp.menu_open {
                    cx.stop_propagation();
                    this.open_qp_menu(window, cx);
                }
            }));
        if self.qp.menu_open {
            return button.child(self.render_qp_anchor(theme, cx));
        }
        let [title, detail, hint] =
            tip(view, ui_prefs(cx).qp_passes, self.transcript.is_empty()).map(SharedString::from);
        button.tooltip(move |window, cx| {
            let theme = active_theme(window, cx);
            let (title, detail, hint) = (title.clone(), detail.clone(), hint.clone());
            cx.new(|_| QpTip { title, detail, hint, theme }).into()
        })
    }

    /// The menu, anchored over the button's right corner.
    fn render_qp_anchor(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .right_0()
            .size(px(0.))
            .child(
                crate::layer(
                    anchored()
                        .anchor(Corner::BottomRight)
                        .offset(point(px(0.), px(-8.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(self.render_qp_menu(theme, cx)),
                )
                .with_priority(1),
            )
            .into_any_element()
    }

    fn render_qp_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.qp_choice();
        let hover = theme.bg_hover;
        let row = |ix: usize| {
            div()
                .id(("qp-row", ix))
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(ix == self.qp.highlight, |r| r.bg(hover))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered && this.qp.highlight != ix {
                        this.qp.highlight = ix;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.choose_qp(ix, window, cx);
                }))
        };
        let choices = PASSES.iter().zip(CHOICES).enumerate().map(|(ix, (passes, words))| {
            row(ix)
                .py(px(7.))
                .child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .text_size(px(TEXT_UI))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{passes}x")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(TEXT_UI)).child(words.0))
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(words.1),
                        ),
                )
                .child(div().flex_none().w(px(ICON_SM)).when(chosen == Some(*passes), |check| {
                    check.child(icon(Icon::Check).size(px(ICON_SM)).text_color(theme.accent_green))
                }))
                .child(
                    div()
                        .flex_none()
                        .w(px(8.))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child((ix + 1).to_string()),
                )
        });
        let off = chosen.map(|_| {
            row(PASSES.len())
                .h(px(30.))
                .child(
                    div()
                        .flex_none()
                        .w(px(28.))
                        .child(icon(Icon::Power).size(px(ICON_SM)).text_color(theme.text_muted)),
                )
                .child(div().text_size(px(TEXT_UI)).child("Switch off"))
        });
        popover("qp-menu", theme)
            .key_context(MODE_CONTEXT)
            .track_focus(&self.qp.focus)
            .on_action(cx.listener(|this, _: &MenuUp, _, cx| this.move_qp_menu(-1, cx)))
            .on_action(cx.listener(|this, _: &MenuDown, _, cx| this.move_qp_menu(1, cx)))
            .on_action(cx.listener(|this, _: &MenuConfirm, window, cx| {
                this.choose_qp(this.qp.highlight, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &MenuDismiss, window, cx| this.close_popups(window, cx)),
            )
            // The number keys pick a row while the menu is open.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let ix = event.keystroke.key.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                if let Some(ix) = ix.filter(|ix| *ix < PASSES.len()) {
                    cx.stop_propagation();
                    this.choose_qp(ix, window, cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event, window, cx| {
                this.dismiss_from_outside(Popup::Quality, event, window, cx)
            }))
            .cursor_default()
            .w(px(MENU_W))
            .child(popover_title("Quality pass", theme))
            .children(choices)
            .children(off.map(|off| div().child(menu_separator(theme)).child(off)))
            .child(menu_separator(theme))
            .child(
                div()
                    .px(px(SPACE_MD))
                    .pt(px(2.))
                    .pb(px(SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child("More passes take longer and use more of your plan."),
            )
    }
}

/// The button's tooltip: what is going on, a second line about it, and what
/// the mouse does.
struct QpTip {
    title: SharedString,
    detail: SharedString,
    hint: SharedString,
    theme: Theme,
}

impl Render for QpTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_w(px(360.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .font_family(FONT_UI)
            .text_size(px(TEXT_META))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(self.title.clone()),
            )
            .child(div().text_color(theme.text_muted).child(self.detail.clone()))
            .child(div().pt(px(2.)).text_color(theme.text_faint).child(self.hint.clone()))
    }
}

/// A loop of `size` pixels, filled to `percent` in `fill` over its `track`.
fn ring(size: f32, percent: u8, track: Hsla, fill: Hsla) -> Div {
    let line = |percent: u8, color: Hsla| {
        svg().path(loop_path(percent)).absolute().top_0().left_0().size(px(size)).text_color(color)
    };
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(line(100, track))
        .when(percent > 0, |d| d.child(line(percent, fill)))
}

/// What is drawn on the loop at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    /// How far the loop is filled, 0 to 1.
    fill: f32,
    on_loop: OnLoop,
    /// The light that runs round when it is switched on: how far it is, and
    /// how strong it still shows.
    sweep: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum OnLoop {
    /// The commit: where (in turns from the top), how big and how bright.
    /// `hollow`: a fresh reviewer, not the maker.
    Node { at: f32, size: f32, light: f32, hollow: bool },
    /// Two bars in the middle: it stands still.
    Pause,
    /// A check in the middle, as large as this (1 at rest).
    Check(f32),
}

/// Seconds since the parts of the mark that move began to.
#[derive(Debug, Clone, Copy, Default)]
struct Clock {
    /// Since the mark was made.
    t: f32,
    /// Since it was switched on, and since the last pass was done, when that
    /// happened before the user's eyes.
    lit: Option<Duration>,
    done: Option<Duration>,
}

impl Look {
    /// Without `clock` (Windows' animation effects are off) nothing moves:
    /// every state has a still picture of its own.
    fn of(view: &QpView, fill: f32, clock: Option<Clock>) -> Self {
        let node = |at: f32, size: f32, light: f32| OnLoop::Node { at, size, light, hollow: false };
        let on_loop = match view.state {
            QpState::Off | QpState::Paused(QpPause::SwitchedOff) => node(0., NODE - 0.4, 1.),
            QpState::Waiting => match clock {
                Some(clock) => {
                    let breath = motion::breathe(clock.t / BREATH.as_secs_f32(), 0.);
                    node(0., motion::lerp(NODE - 0.6, NODE + 1., breath), 0.45 + 0.55 * breath)
                }
                None => node(0., NODE + 0.4, 1.),
            },
            QpState::Working | QpState::Reviewing => {
                let at = clock.map_or(fill, |clock| {
                    // A little slower at the top of each round: it has a pulse.
                    let turn = (clock.t / LAP.as_secs_f32()).fract();
                    motion::lerp(turn, motion::ease_in_out_cubic(turn), 0.3)
                });
                let hollow = view.state == QpState::Reviewing;
                OnLoop::Node { at, size: NODE + 0.4, light: 1., hollow }
            }
            QpState::Paused(_) => OnLoop::Pause,
            QpState::Done { .. } => {
                OnLoop::Check(clock.and_then(|c| c.done).map_or(1., |d| motion::POP.value(d)))
            }
        };
        let sweep = clock.and_then(|c| c.lit).filter(|d| *d < SWEEP.duration).map(|d| {
            let t = d.as_secs_f32() / SWEEP.duration.as_secs_f32();
            (SWEEP.value(d), 1. - motion::ease_in_out_cubic((t - 0.35) / 0.65))
        });
        Self { fill, on_loop, sweep }
    }
}

/// The button's mark: a loop with one commit on it.
pub struct QpMark {
    view: QpView,
    epoch: Instant,
    /// How far the loop was filled before the last change, and when that was.
    from: f32,
    changed: Option<Instant>,
    lit: Option<Instant>,
    done: Option<Instant>,
    /// The next frame of a slow breath.
    breath: Option<Task<()>>,
    drawn: Instant,
}

impl QpMark {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            view: QpView::default(),
            epoch: now,
            from: 0.,
            changed: None,
            lit: None,
            done: None,
            breath: None,
            drawn: now,
        }
    }

    /// `news`: it happens now, so it may move; else it only shows how things
    /// stand (the chat was just opened).
    fn set(&mut self, view: &QpView, news: bool, cx: &mut Context<Self>) {
        let now = Instant::now();
        let (before, after) = (self.view.state, view.state);
        let done = |state: QpState| matches!(state, QpState::Done { .. });
        self.from = self.fill(now);
        self.changed = news.then_some(now);
        self.lit = if news && after.is_on() && !before.is_on() {
            Some(now)
        } else {
            self.lit.filter(|_| after.is_on())
        };
        self.done = (news && done(after) && !done(before)).then_some(now);
        if after == QpState::Waiting && before != after {
            // Every breath begins small.
            self.epoch = now;
        }
        self.view = view.clone();
        cx.notify();
    }

    /// How far the loop is filled at `now`: it grows into a new value.
    fn fill(&self, now: Instant) -> f32 {
        let to = self.view.progress();
        self.changed.map_or(to, |at| motion::lerp(self.from, to, motion::PROGRESS.at(at, now)))
    }

    /// Whether something moves in the next moment, besides a breath.
    fn moves(&self, now: Instant) -> bool {
        let running =
            |at: Option<Instant>, spec: &motion::Spec| at.is_some_and(|at| spec.running(at, now));
        matches!(self.view.state, QpState::Working | QpState::Reviewing)
            || running(self.changed, &motion::PROGRESS)
            || running(self.lit, &SWEEP)
            || running(self.done, &motion::POP)
    }

    /// Draws the next frame of a breath, unless something else (the live
    /// line) drew the mark meanwhile. Ends by itself when it is not on
    /// screen: only drawing asks for the next one.
    fn breathe(&mut self, cx: &mut Context<Self>) {
        if self.breath.is_some() {
            return;
        }
        self.breath = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BREATH_STEP).await;
            let _ = this.update(cx, |this, cx| {
                this.breath = None;
                if this.view.state != QpState::Waiting {
                    // Something else moves it now, or nothing does.
                } else if this.drawn.elapsed() < BREATH_STEP / 2 {
                    this.breathe(cx);
                } else {
                    cx.notify();
                }
            });
        }));
    }
}

impl Default for QpMark {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for QpMark {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::render_stats::count("qp_mark");
        let theme = active_theme(window, cx);
        let now = Instant::now();
        self.drawn = now;
        let moving = status::motion(cx);
        if moving && self.view.state == QpState::Waiting && !self.moves(now) {
            self.breathe(cx);
        }
        let tick = (moving && self.moves(now)).then(status::redraw_on_tick);
        let clock = moving.then(|| Clock {
            t: now.duration_since(self.epoch).as_secs_f32(),
            lit: self.lit.map(|at| now.duration_since(at)),
            done: self.done.map(|at| now.duration_since(at)),
        });
        let look =
            Look::of(&self.view, if moving { self.fill(now) } else { self.view.progress() }, clock);
        draw(&look, self.view.state, &theme).children(tick)
    }
}

/// Draws `look` in the colours of `state`.
fn draw(look: &Look, state: QpState, theme: &Theme) -> Div {
    let accent: Hsla = theme.accent_green.into();
    let muted: Hsla = theme.text_muted.into();
    let on = state.is_on();
    let faint = Hsla::from(theme.text_faint).opacity(0.55);
    let (track, fill, ink) = match state {
        // Off it is an icon like the others in the row.
        QpState::Off | QpState::Paused(QpPause::SwitchedOff) => (muted, muted, muted),
        QpState::Paused(QpPause::Failed) => (faint, muted, theme.warn.into()),
        QpState::Paused(_) => (faint, muted, theme.text.into()),
        QpState::Done { .. } => (faint, accent, accent),
        _ => (faint, accent, accent),
    };
    let percent = (look.fill * 100.).round().clamp(0., 100.) as u8;
    let mut mark = ring(MARK, percent, track, fill);
    if let Some((far, light)) = look.sweep {
        mark = mark.child(
            svg()
                .path(loop_path((far * 100.).round().clamp(1., 100.) as u8))
                .absolute()
                .top_0()
                .left_0()
                .size(px(MARK))
                .text_color(accent.opacity(light)),
        );
    }
    match look.on_loop {
        OnLoop::Node { at, size, light, hollow } => {
            // From the top, clockwise.
            let (x, y) = motion::orbit(at + 0.75, LOOP_RADIUS * MARK);
            // A dim node is mixed towards the track, never see-through: the
            // loop must not show through it.
            let ink =
                if on { mix(theme.text_faint, theme.accent_green, light).into() } else { ink };
            let inside = if hollow { theme.bg_raised.into() } else { ink };
            mark.child(shape(vec![(x, y, size, size, inside, ink)]))
        }
        OnLoop::Pause => {
            mark.child(shape([-1.5, 1.5].map(|x| (x, 0., 1.5, 5., ink, ink)).to_vec()))
        }
        OnLoop::Check(scale) => {
            let size = 9. * scale;
            mark.child(
                icon(Icon::Check)
                    .absolute()
                    .left(px((MARK - size) / 2.))
                    .top(px((MARK - size) / 2.))
                    .size(px(size))
                    .text_color(ink),
            )
        }
    }
}

/// Rounded shapes painted around the middle of the mark: where, how large,
/// filled and edged with what. Painted, not laid out: the layout rounds to
/// whole pixels, and the node moves by less than one from frame to frame.
fn shape(parts: Vec<(f32, f32, f32, f32, Hsla, Hsla)>) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (x, y, w, h, inside, edge) in parts {
                let middle = bounds.center() + point(px(x), px(y));
                let size = gpui::size(px(w), px(h));
                window.paint_quad(gpui::quad(
                    gpui::Bounds::centered_at(middle, size),
                    px(w.min(h) / 2.),
                    inside,
                    px(1.2),
                    edge,
                    gpui::BorderStyle::Solid,
                ));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(state: QpState) -> QpView {
        QpView {
            state,
            total: 6,
            pass: 2,
            stage: "Detail".into(),
            met: 5,
            checks: 8,
            ..QpView::default()
        }
    }

    const STATES: [QpState; 9] = [
        QpState::Off,
        QpState::Waiting,
        QpState::Working,
        QpState::Reviewing,
        QpState::Paused(QpPause::Stopped),
        QpState::Paused(QpPause::Failed),
        QpState::Paused(QpPause::Closed),
        QpState::Paused(QpPause::SwitchedOff),
        QpState::Done { early: true },
    ];

    #[test]
    fn the_button_says_where_it_is() {
        assert_eq!(label(&QpView::default()), "QP");
        assert_eq!(label(&view(QpState::Waiting)), "6x");
        assert_eq!(label(&view(QpState::Working)), "2/6");
        assert_eq!(label(&view(QpState::Paused(QpPause::Stopped))), "2/6");
        assert_eq!(label(&view(QpState::Paused(QpPause::SwitchedOff))), "QP");
    }

    #[test]
    fn a_tooltip_tells_what_happens_and_what_a_click_does() {
        for state in STATES {
            for empty in [true, false] {
                let [title, detail, hint] = tip(&view(state), 3, empty);
                assert!(title.starts_with("Quality pass"), "{title}");
                assert!(!detail.is_empty() && detail.chars().count() <= 80, "{detail}");
                assert!(hint.starts_with("Click: ") && hint.contains("12x"), "{hint}");
                // The owner's complaint about QA: it never puts the user off.
                let all = format!("{title} {detail} {hint}").to_lowercase();
                assert!(!all.contains("later") && !all.contains("cannot"), "{all}");
            }
        }
        assert!(tip(&view(QpState::Working), 3, false)[1].contains("5 of 8"));
        assert!(tip(&view(QpState::Waiting), 3, true)[1].contains("first request"));
        assert!(tip(&view(QpState::Done { early: false }), 3, false)[2].contains("3 more"));
        let clean = QpView { met: 8, ..view(QpState::Done { early: true }) };
        assert!(tip(&clean, 3, false)[1].contains("all 8 checks met"));
    }

    #[test]
    fn slash_qp_takes_a_number_or_off() {
        assert_eq!(arguments("", 3), Some(Some(3)));
        assert_eq!(arguments("on", 6), Some(Some(6)));
        for (text, passes) in [("3", 3), ("6x", 6), (" x12 ", 12), ("5", 6), ("20", 12)] {
            assert_eq!(arguments(text, 3), Some(Some(passes)), "{text}");
        }
        assert_eq!(arguments("OFF", 3), Some(None));
        for text in ["maybe", "-3", "3 please"] {
            assert_eq!(arguments(text, 3), None, "{text}");
        }
    }

    /// The mark `ms` after it was made (and, when `news`, switched on).
    fn at(state: QpState, ms: u64, news: bool) -> Look {
        let since = Duration::from_millis(ms);
        let clock = Clock {
            t: since.as_secs_f32(),
            lit: news.then_some(since),
            done: news.then_some(since),
        };
        Look::of(&view(state), 0.25, Some(clock))
    }

    #[test]
    fn it_moves_only_while_it_is_on() {
        for state in STATES {
            let moves = at(state, 700, false) != at(state, 1300, false);
            assert_eq!(moves, state.is_on(), "{state:?}");
            // With animation effects off nothing moves, and nothing pops in.
            let still = Look::of(&view(state), 0.25, None);
            assert_eq!(still.sweep, None);
            if state == (QpState::Done { early: true }) {
                assert_eq!(still.on_loop, OnLoop::Check(1.));
            }
        }
    }

    #[test]
    fn every_state_has_a_picture_of_its_own_without_motion() {
        let mut seen: Vec<OnLoop> = Vec::new();
        for state in [
            QpState::Off,
            QpState::Waiting,
            QpState::Working,
            QpState::Reviewing,
            QpState::Paused(QpPause::Stopped),
            QpState::Done { early: false },
        ] {
            let look = Look::of(&view(state), 0.25, None).on_loop;
            assert!(!seen.contains(&look), "{state:?} looks like another state");
            seen.push(look);
        }
    }

    #[test]
    fn the_light_runs_round_once_when_it_is_switched_on() {
        let sweep = |ms| at(QpState::Waiting, ms, true).sweep;
        let (start, middle, end) = (sweep(0), sweep(300), sweep(610));
        assert_eq!(start, Some((0., 1.)));
        assert!(middle.is_some_and(|(far, light)| far > 0.6 && light > 0.5), "{middle:?}");
        assert!(end.is_some_and(|(far, light)| far > 0.99 && light < 0.05), "{end:?}");
        assert_eq!(sweep(700), None);
        assert_eq!(at(QpState::Waiting, 300, false).sweep, None, "a chat just opened");
    }

    #[test]
    fn the_node_goes_round_and_comes_back_to_the_top() {
        let turn = |ms| match at(QpState::Working, ms, false).on_loop {
            OnLoop::Node { at, .. } => at,
            other => panic!("{other:?}"),
        };
        assert!(turn(0) < 0.01);
        let mut last = 0.;
        for ms in (0..2600).step_by(100) {
            assert!(turn(ms) >= last, "never backwards");
            last = turn(ms);
        }
        assert!(last > 0.9 && turn(2600) < 0.02);
    }
}
