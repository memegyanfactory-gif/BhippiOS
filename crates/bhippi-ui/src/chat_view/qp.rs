//! The chat's QP button: the quality pass (docs/qp-plan.md).
//!
//! The core runs the passes (`bhippi_core::qp`); this is what the user sees
//! and presses. A click switches it on, at any moment; a right click offers
//! 3x, 6x and 12x. What moves in the button are small squares, a view of
//! their own ([`Squares`]).
//!
//! A pass's message shows as a chip instead of its text, and the live line
//! names the pass and what it works on.

mod squares;

use bhippi_protocol::qp::{self, PASSES, PassMessage, QpPause, QpState, QpView};
use gpui::{
    AnyElement, Context, Corner, Div, Entity, FocusHandle, FontWeight, Hsla, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, SharedString, Stateful, Window, anchored, div, point,
    prelude::*, px,
};

use self::squares::Squares;
use super::picker::{MODE_CONTEXT, MenuConfirm, MenuDismiss, MenuDown, MenuUp, Popup};
use super::turns::{LiveKind, LiveStatus};
use super::{ChatView, ChatViewEvent};
use crate::icons::{Icon, icon};
use crate::kit::{menu_separator, popover, popover_title, tooltip};
use crate::theme::{
    FONT_UI, ICON_SM, RADIUS, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme,
    active_theme, ui_prefs,
};
use crate::transcript::TranscriptItem;

/// The menu's width: each line about a number of passes stays one line.
const MENU_W: f32 = 348.;
/// From the button's mark to its words, and from those to its end.
const BESIDE_MARK: f32 = 6.;
const AFTER_WORDS: f32 = 9.;
/// The button with only its mark.
pub(super) const MARK_ONLY: f32 = 2. * squares::MARK_X + squares::MARK_W;
/// What the words add to that, besides their own width.
pub(super) const WORDS: f32 =
    squares::MARK_X + squares::MARK_W + BESIDE_MARK + AFTER_WORDS - MARK_ONLY;

/// What each number of passes is good for.
const CHOICES: [(&str, &str); 3] = [
    ("Quick", "Checks the result and lifts its weakest points"),
    ("Thorough", "A pass for every stage, one fresh reviewer"),
    ("As good as it gets", "Every stage twice, three fresh reviewers"),
];

/// The quality pass as one chat view shows it.
pub(super) struct Quality {
    view: QpView,
    squares: Entity<Squares>,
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
            squares: cx.new(|_| Squares::new()),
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

/// How much room the words get. "QP", "3x" and "2/3" get the same, and so do
/// "12x" and "9/12": nothing beside the button moves when the passes start.
/// With each of these the button is as wide as a whole number of squares.
fn room(words: &str) -> f32 {
    match words.len() {
        3 if words.ends_with('x') => 29.,
        ..=3 => 20.,
        4 => 29.,
        n => 7. * n as f32,
    }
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
        self.qp.squares.update(cx, |squares, cx| squares.set(&view, news, cx));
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
        let done = message.pass as f32 / message.total.max(1) as f32;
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
            .child(squares::ring(done, theme))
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
        let (on, words) = (view.is_on(), words.then(|| label(view)));
        let accent: Hsla = theme.accent_green.into();
        let (rest, hover, press) = if on {
            (accent.opacity(0.09), accent.opacity(0.15), accent.opacity(0.22))
        } else {
            let rest = match view.state {
                _ if self.qp.menu_open => theme.bg_hover.into(),
                QpState::Done { .. } => accent.opacity(0.05),
                _ => gpui::transparent_black(),
            };
            (rest, theme.bg_hover.into(), theme.bg_active.into())
        };
        let button = div()
            .id("qp-button")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(squares::HEIGHT))
            .rounded_full()
            .cursor_pointer()
            .bg(rest)
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(press))
            .text_size(px(TEXT_UI))
            .text_color(if on { theme.text } else { theme.text_muted });
        let edge = if on { accent.opacity(0.38) } else { theme.window_border.into() };
        let button = crate::focus::tab_stop(button, theme.focus_ring)
            .border_color(edge)
            // Behind the words, over the whole button.
            .child(self.qp.squares.clone())
            .map(|b| match words {
                // The border counts as room at both ends.
                Some(words) => b
                    .pl(px(squares::MARK_X + squares::MARK_W + BESIDE_MARK - 1.))
                    .pr(px(AFTER_WORDS - 1.))
                    .child(
                        div()
                            // Not a least width: "4/6" is a hair wider than
                            // its room, and would wrap and widen the button.
                            .w(px(room(&words)))
                            .whitespace_nowrap()
                            .text_center()
                            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(words),
                    ),
                None => b.w(px(MARK_ONLY)),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatViewEvent::Activated);
                    this.qp.shut = this.dismissed.take() == Some((Popup::Quality, event.position));
                    if !this.qp.shut {
                        this.qp.squares.update(cx, |squares, cx| squares.touch(event.position, cx));
                    }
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

    #[test]
    fn nothing_beside_the_button_moves_when_the_passes_start() {
        assert_eq!([room("QP"), room("3x"), room("2/3")], [20.; 3]);
        assert_eq!([room("12x"), room("1/12"), room("9/12")], [29.; 3]);
        // As wide as a whole number of squares, so they end as they begin.
        for words in ["", "QP", "12x", "10/12"] {
            let wide = MARK_ONLY + if words.is_empty() { 0. } else { WORDS + room(words) };
            assert_eq!((wide - 2. * 5. + 1.) % 3., 0., "{words}: {wide}");
        }
    }
}
