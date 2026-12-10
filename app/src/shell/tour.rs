//! The intro tour (UI fixes plan U9.5): six short steps after Get started,
//! one idea each with a small drawn picture, then the app. A card over a
//! dimmed window with step dots, Back, Next and Skip; ← and → move, Enter
//! goes on, Esc skips. Shown once (`tour_done`), and again from Settings ›
//! About, the command palette and the start screen.

use std::time::{Duration, Instant};

use bhippi_store::Store;
use bhippi_ui::folder_art;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{
    ICON, ICON_SM, ICON_XS, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_XL, SPACE_LG, SPACE_MD, SPACE_SM,
    SPACE_XL, SPACE_XS, TEXT_CAPS, TEXT_META, TEXT_TITLE, TEXT_UI, Theme, mix, with_alpha,
};
use gpui::{
    AnyElement, Context, Div, FocusHandle, FontWeight, KeyDownEvent, Rgba, SharedString, Window,
    div, img, prelude::*, px,
};

use super::welcome::Next;
use super::{Shell, art};
use crate::workspace::start::{keycap, primary_button, primary_button_trailing};

/// The setting that remembers the tour was seen (finished or skipped).
pub const TOUR_DONE_KEY: &str = "tour_done";

/// Widest the card grows.
const CARD_W: f32 = 540.;
/// Height of the picture at the top of the card.
const VISUAL_H: f32 = 210.;
/// The text part's height on every step (the longest step's).
const TEXT_MIN_H: f32 = 172.;
/// How long a step takes to fade in.
const STEP_FADE: Duration = Duration::from_millis(180);

/// Whether the tour still shows after Get started.
pub fn should_show(store: &Store) -> bool {
    store.get_setting(TOUR_DONE_KEY).ok().flatten().as_deref() != Some("1")
}

/// Remembers the tour was seen.
pub fn mark_done(store: &Store) -> bhippi_store::Result<()> {
    store.set_setting(TOUR_DONE_KEY, "1")
}

/// A step's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Visual {
    /// The app window in miniature: sidebar, chats, terminal, browser.
    Window,
    /// The folder, with a project and its worktrees.
    Project,
    /// Two chats side by side over a composer with the agent picker.
    Chats,
    /// The tools beside a chat.
    Tools,
    /// Mission Control's tiles and the Orchestrator's button.
    Mission,
    /// A few Settings rows and the load limit.
    Settings,
}

/// One step of the tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub title: &'static str,
    pub body: &'static str,
    pub visual: Visual,
    /// Shortcuts worth knowing here: a label and its keys.
    pub keys: &'static [(&'static str, &'static [&'static str])],
}

/// The tour, in order. Every fact here is checked against the app.
pub const STEPS: [Step; 6] = [
    Step {
        title: "Your agents and tools, in one window",
        body: "Bhippi runs AI coding agents like Claude Code and Codex beside a terminal, a \
               browser and your files. They use their own CLIs and sign-ins on this PC.",
        visual: Visual::Window,
        keys: &[("Find anything", &["Ctrl", "K"])],
    },
    Step {
        title: "A project is a folder",
        body: "Add a folder you have, or make a new one in your Projects folder. Agents work \
               inside it, and chats can get their own git worktrees so parallel work never \
               collides.",
        visual: Visual::Project,
        keys: &[],
    },
    Step {
        title: "Pick an agent, give it a task",
        body: "Start a chat, choose the agent and model in the composer, and send what you \
               want done. Open several chats side by side: they all work at once.",
        visual: Visual::Chats,
        keys: &[("Next panel", &["Ctrl", "Tab"]), ("Close panel", &["Ctrl", "W"])],
    },
    Step {
        title: "Tools beside the chat",
        body: "The top bar opens the Editor (it shows 3D models too), the Terminal, the \
               Browser and Git changes next to your chats. Agents can use the browser as well.",
        visual: Visual::Tools,
        keys: &[("Sidebar", &["Ctrl", "B"])],
    },
    Step {
        title: "See everything at once",
        body: "Mission Control shows every chat in every project and what it is doing. The \
               Orchestrator, a lead agent above your projects, opens with the B button or a \
               double-tap of Ctrl.",
        visual: Visual::Mission,
        keys: &[("Mission Control", &["Ctrl", "Shift", "O"]), ("Orchestrator", &["Ctrl", "Ctrl"])],
    },
    Step {
        title: "Make it yours",
        body: "Settings holds your agents and sign-ins, appearance, permissions and more. The \
               load limit, how much of this PC the 3D viewer may use, is under 3D & engine.",
        visual: Visual::Settings,
        keys: &[("Settings", &["Ctrl", ","])],
    },
];

/// A move in the tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Next,
    Back,
    /// A step dot.
    To(usize),
    Skip,
}

/// Where `step` goes on `mv`: `None` closes the tour (Skip, or Next on
/// the last step). Back on the first step stays.
pub fn step_after(step: usize, mv: Move) -> Option<usize> {
    match mv {
        Move::Next => (step + 1 < STEPS.len()).then_some(step + 1),
        Move::Back => Some(step.saturating_sub(1)),
        Move::To(ix) => Some(ix.min(STEPS.len() - 1)),
        Move::Skip => None,
    }
}

/// The move a key makes, if any.
pub fn key_move(key: &str) -> Option<Move> {
    match key {
        "right" | "enter" => Some(Move::Next),
        "left" => Some(Move::Back),
        "escape" => Some(Move::Skip),
        _ => None,
    }
}

/// The open tour.
pub struct TourState {
    step: usize,
    /// Where to go afterwards (after Get started: Providers or home).
    then: Option<Next>,
    focus: FocusHandle,
    changed_at: Instant,
}

impl Shell {
    /// Opens the tour on its first step; `then`: where to go when it closes.
    pub(super) fn open_tour(
        &mut self,
        then: Option<Next>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.bar_menu = None;
        if self.settings_open {
            self.close_settings(cx);
        }
        self.tour = Some(TourState { step: 0, then, focus, changed_at: Instant::now() });
        cx.notify();
    }

    /// The smoke run's `tour-N` screens (nothing is saved).
    pub fn demo_tour(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tour(None, window, cx);
        if let Some(tour) = &mut self.tour {
            tour.step = step.min(STEPS.len() - 1);
            // Shown settled, not mid-fade.
            tour.changed_at = Instant::now() - STEP_FADE;
        }
    }

    pub fn is_tour_open(&self) -> bool {
        self.tour.is_some()
    }

    fn tour_move(&mut self, mv: Move, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tour) = &mut self.tour else { return };
        match step_after(tour.step, mv) {
            Some(step) if step == tour.step => {}
            Some(step) => {
                tour.step = step;
                tour.changed_at = Instant::now();
            }
            None => self.close_tour(window, cx),
        }
        cx.notify();
    }

    /// Closes the tour, remembers it was seen, and goes where Get started
    /// was going.
    fn close_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tour) = self.tour.take() else { return };
        let saved =
            mark_done(&self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        match tour.then {
            Some(Next::Providers) => self.open_settings(super::settings::Section::Providers, cx),
            Some(Next::Home) => self.show_workspace(cx),
            None => {}
        }
        // Give the keyboard back to the window.
        window.blur();
        cx.notify();
    }

    pub(super) fn render_tour(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tour = self.tour.as_ref()?;
        let step = STEPS[tour.step];
        let ix = tour.step;
        let last = ix + 1 == STEPS.len();
        let motion = bhippi_ui::status::motion(cx);
        let since = tour.changed_at.elapsed();
        let shown =
            if motion { (since.as_secs_f32() / STEP_FADE.as_secs_f32()).clamp(0., 1.) } else { 1. };
        if shown < 1. {
            window.request_animation_frame();
        }
        let shown = 1. - (1. - shown).powi(3);

        let dots =
            div().flex().items_center().gap(px(SPACE_SM)).children((0..STEPS.len()).map(|dot| {
                let on = dot == ix;
                let (fill, hover) = (
                    if on { theme.text } else { mix(theme.text_faint, theme.bg, 0.3) },
                    theme.text_muted,
                );
                div()
                    .id(("tour-dot", dot))
                    .flex_none()
                    .h(px(6.))
                    .w(px(if on { 18. } else { 6. }))
                    .rounded_full()
                    .bg(fill)
                    .cursor_pointer()
                    .when(!on, |d| d.hover(move |s| s.bg(hover)))
                    .tooltip(kit::tooltip(format!("Step {} of {}", dot + 1, STEPS.len())))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tour_move(Move::To(dot), window, cx)
                    }))
            }));

        let back = kit::icon_button("tour-back", Icon::ChevronLeft, false, theme)
            .tooltip(kit::tooltip("Back (\u{2190})"))
            .when(ix == 0, |b| b.opacity(0.35).cursor_default())
            .on_click(cx.listener(|this, _, window, cx| this.tour_move(Move::Back, window, cx)));
        let next = if last {
            primary_button("tour-next", Icon::Check, "Start building", 32., theme)
        } else {
            primary_button_trailing("tour-next", "Next", Icon::ArrowRight, 32., theme)
        }
        .tooltip(kit::tooltip(if last { "Close the tour (Enter)" } else { "Next (\u{2192})" }))
        .on_click(cx.listener(|this, _, window, cx| this.tour_move(Move::Next, window, cx)));
        let skip_hover = theme.text;
        let skip = div()
            .id("tour-skip")
            .px(px(SPACE_MD))
            .py(px(SPACE_XS))
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_META))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(move |s| s.text_color(skip_hover))
            .tooltip(kit::tooltip("Skip the tour (Esc)"))
            .child("Skip")
            .on_click(cx.listener(|this, _, window, cx| this.tour_move(Move::Skip, window, cx)));
        let close = kit::icon_button_sm("tour-close", Icon::Close, theme)
            .tooltip(kit::tooltip("Close (Esc)"))
            .on_click(cx.listener(|this, _, window, cx| this.tour_move(Move::Skip, window, cx)));

        let keys = (!step.keys.is_empty()).then(|| {
            div().flex().flex_wrap().gap(px(SPACE_SM)).mt(px(SPACE_LG)).children(
                step.keys.iter().map(|(label, keys)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .h(px(26.))
                        .pl(px(SPACE_MD))
                        .pr(px(SPACE_XS))
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg_raised)
                        .child(
                            div()
                                .mr(px(SPACE_XS))
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child(*label),
                        )
                        .children(keys.iter().map(|k| keycap(k, theme)))
                }),
            )
        });

        let visual = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(px(VISUAL_H))
            .w_full()
            .overflow_hidden()
            .rounded_t(px(RADIUS_XL))
            .bg(mix(theme.bg_sidebar, theme.bg, 0.4))
            .border_b_1()
            .border_color(theme.border)
            .child(dot_grid(theme))
            .child(div().opacity(shown).mt(px((1. - shown) * 6.)).child(render_visual(
                step.visual,
                theme,
                window,
                cx,
            )))
            .child(div().absolute().top(px(SPACE_MD)).right(px(SPACE_MD)).child(close));

        let text = div()
            .flex()
            .flex_col()
            .px(px(SPACE_XL + SPACE_XS))
            .pt(px(SPACE_XL))
            // The same height on every step, so the buttons stay put.
            .min_h(px(TEXT_MIN_H))
            .opacity(shown)
            .child(
                div()
                    .text_size(px(TEXT_CAPS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child(SharedString::from(format!("STEP {} OF {}", ix + 1, STEPS.len()))),
            )
            .child(
                div()
                    .mt(px(SPACE_SM))
                    .text_size(px(TEXT_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(step.title),
            )
            .child(
                div()
                    .mt(px(SPACE_SM))
                    .text_size(px(TEXT_UI))
                    .line_height(px(20.))
                    .text_color(theme.text_muted)
                    .child(step.body),
            )
            .children(keys);

        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(SPACE_XL + SPACE_XS))
            .pt(px(SPACE_XL))
            .pb(px(SPACE_XL))
            .child(dots)
            .child(
                div().flex().items_center().gap(px(SPACE_SM)).child(skip).child(back).child(next),
            );

        let card = div()
            .id("tour-card")
            .occlude()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(CARD_W))
            .rounded(px(RADIUS_XL))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .child(visual)
            .child(text)
            .child(footer);

        Some(
            div()
                .id("tour")
                .track_focus(&tour.focus)
                .key_context("Tour")
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let k = &event.keystroke;
                    if k.modifiers.modified() {
                        return;
                    }
                    if let Some(mv) = key_move(k.key.as_str()) {
                        cx.stop_propagation();
                        this.tour_move(mv, window, cx);
                    }
                }))
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(px(SPACE_XL))
                .bg(with_alpha(gpui::black().into(), if theme.is_dark() { 0.55 } else { 0.32 }))
                .child(card)
                .into_any_element(),
        )
    }
}

/// A faint dot grid behind the pictures, as on the splash.
fn dot_grid(theme: &Theme) -> impl IntoElement {
    let colour = with_alpha(theme.text, 0.06);
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let step = 16.;
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let mut y = step / 2.;
            while y < h {
                let mut x = step / 2.;
                while x < w {
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(
                            gpui::point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                            gpui::size(px(1.5), px(1.5)),
                        ),
                        colour,
                    ));
                    x += step;
                }
                y += step;
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A small surface of the miniatures: raised, hairline, rounded.
fn mini(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg)
}

/// A line of "text" in a miniature, `w` px long.
fn bar(w: f32, colour: Rgba) -> Div {
    div().flex_none().w(px(w)).h(px(4.)).rounded_full().bg(colour)
}

/// A mini pane header: an icon and a short label.
fn mini_header(glyph: Icon, label: &'static str, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .h(px(18.))
        .px(px(SPACE_SM))
        .border_b_1()
        .border_color(theme.border)
        .child(icon(glyph).size(px(9.)).text_color(theme.text_muted))
        .child(div().text_size(px(9.)).text_color(theme.text_muted).child(label))
}

fn render_visual(
    visual: Visual,
    theme: &Theme,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AnyElement {
    let ink = mix(theme.text_faint, theme.bg, 0.35);
    let ink_soft = mix(theme.text_faint, theme.bg, 0.6);
    match visual {
        Visual::Window => {
            let chat = |name: &'static str, dot: Rgba| {
                mini(theme)
                    .flex_1()
                    .h_full()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .h(px(18.))
                            .px(px(SPACE_SM))
                            .border_b_1()
                            .border_color(theme.border)
                            .child(div().size(px(5.)).rounded_full().bg(dot))
                            .child(
                                div().text_size(px(9.)).text_color(theme.text_muted).child(name),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .p(px(SPACE_SM))
                            .child(div().flex().justify_end().child(
                                div().w(px(46.)).h(px(10.)).rounded(px(4.)).bg(theme.user_bubble),
                            ))
                            .child(bar(70., ink))
                            .child(bar(54., ink_soft))
                            .child(bar(62., ink_soft)),
                    )
            };
            let terminal =
                mini(theme).flex_1().child(mini_header(Icon::Terminal, "Terminal", theme)).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(SPACE_SM))
                        .child(
                            div()
                                .flex()
                                .gap(px(3.))
                                .child(bar(5., theme.accent_green))
                                .child(bar(36., ink)),
                        )
                        .child(bar(48., ink_soft)),
                );
            let browser =
                mini(theme).flex_1().child(mini_header(Icon::Globe, "Browser", theme)).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(SPACE_SM))
                        .child(div().w(px(56.)).h(px(14.)).rounded(px(3.)).bg(ink_soft))
                        .child(bar(40., ink_soft)),
                );
            let sidebar = div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .w(px(56.))
                .h_full()
                .p(px(SPACE_SM))
                .child(img(art::mark_for(theme)).size(px(12.)))
                .child(div().mt(px(4.)).child(bar(34., ink)))
                .child(bar(28., ink_soft))
                .child(bar(38., ink_soft));
            div()
                .flex()
                .flex_col()
                .w(px(360.))
                .h(px(168.))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme.window_border)
                .bg(theme.bg_sidebar)
                .shadow_md()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(5.))
                        .h(px(16.))
                        .px(px(SPACE_SM))
                        .children((0..5).map(|_| div().size(px(6.)).rounded(px(2.)).bg(ink_soft))),
                )
                .child(
                    div().flex().flex_1().min_h_0().child(sidebar).child(
                        div()
                            .flex()
                            .flex_1()
                            .gap(px(4.))
                            .pr(px(4.))
                            .pb(px(4.))
                            .child(chat("Mercury", theme.text_muted))
                            .child(chat("Sun", theme.accent_green))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .gap(px(4.))
                                    .child(terminal)
                                    .child(browser),
                            ),
                    ),
                )
                .into_any_element()
        }
        Visual::Project => {
            let chip = |glyph: Icon, label: &'static str| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_XS))
                    .h(px(22.))
                    .px(px(SPACE_SM))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .child(icon(glyph).size(px(ICON_XS)).text_color(theme.text_muted))
                    .child(div().text_size(px(TEXT_META)).text_color(theme.text).child(label))
            };
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XL + SPACE_MD))
                .child(folder_art::folder("tour-folder-art", 132., None, theme, window, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(SPACE_SM))
                        .child(chip(Icon::Folder, "my-app"))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(SPACE_SM))
                                .ml(px(SPACE_LG))
                                .pl(px(SPACE_MD))
                                .border_l_1()
                                .border_color(with_alpha(theme.accent_green, 0.5))
                                .child(chip(Icon::Branch, "fix-login"))
                                .child(chip(Icon::Branch, "dark-mode")),
                        ),
                )
                .into_any_element()
        }
        Visual::Chats => {
            let card = |name: &'static str, dot: Dot, lines: [f32; 3]| {
                let colour = dot.color(theme).unwrap_or(theme.text_faint);
                mini(theme)
                    .w(px(168.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .h(px(22.))
                            .px(px(SPACE_SM))
                            .border_b_1()
                            .border_color(theme.border)
                            .child(div().size(px(6.)).rounded_full().bg(colour))
                            .child(div().text_size(px(10.)).text_color(theme.text).child(name))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .text_color(theme.text_faint)
                                    .child(dot.label()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .p(px(SPACE_SM))
                            .child(bar(lines[0], ink))
                            .child(bar(lines[1], ink_soft))
                            .child(bar(lines[2], ink_soft)),
                    )
            };
            let composer = div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .w(px(310.))
                .h(px(34.))
                .pl(px(SPACE_MD))
                .pr(px(SPACE_XS))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme.window_border)
                .bg(theme.bg)
                .shadow_sm()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child("Fix the login bug"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .h(px(22.))
                        .px(px(SPACE_SM))
                        .rounded(px(RADIUS_SM))
                        .bg(theme.bg_hover)
                        .child(icon(Icon::Agent).size(px(ICON_XS)).text_color(theme.text_muted))
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text)
                                .child("Claude Code"),
                        )
                        .child(icon(Icon::ChevronDown).size(px(10.)).text_color(theme.text_muted)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded(px(RADIUS_SM))
                        .bg(theme.text)
                        .child(icon(Icon::ArrowUp).size(px(ICON_SM)).text_color(theme.bg)),
                );
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_LG))
                .child(
                    div()
                        .flex()
                        .gap(px(SPACE_MD))
                        .child(card("Mercury", Dot::Working, [90., 70., 104.]))
                        .child(card("Sun", Dot::Done, [76., 100., 60.])),
                )
                .child(composer)
                .into_any_element()
        }
        Visual::Tools => {
            let tile = |glyph: Icon, label: &'static str| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .w(px(78.))
                    .py(px(SPACE_MD + 2.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .child(icon(glyph).size(px(ICON + 4.)).text_color(theme.text))
                    .child(div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(label))
            };
            div()
                .flex()
                .gap(px(SPACE_MD))
                .child(tile(Icon::Code, "Editor"))
                .child(tile(Icon::Cube, "3D view"))
                .child(tile(Icon::Terminal, "Terminal"))
                .child(tile(Icon::Globe, "Browser"))
                .child(tile(Icon::Branch, "Git"))
                .into_any_element()
        }
        Visual::Mission => {
            let tile = |name: &'static str, dot: Dot| {
                let colour = dot.color(theme);
                mini(theme)
                    .w(px(128.))
                    .p(px(SPACE_SM))
                    .gap(px(5.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_XS))
                            .child(match colour {
                                Some(c) => div().size(px(6.)).rounded_full().bg(c),
                                None => div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme.graph_line),
                            })
                            .child(div().text_size(px(10.)).text_color(theme.text).child(name))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .text_color(theme.text_faint)
                                    .child(dot.label()),
                            ),
                    )
                    .child(bar(86., ink_soft))
                    .child(bar(60., ink_soft))
            };
            let bubble = div()
                .flex()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(32.))
                .pl(px(SPACE_XS))
                .pr(px(SPACE_MD))
                .rounded_full()
                .border_1()
                .border_color(theme.window_border)
                .bg(theme.popover)
                .shadow_md()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded_full()
                        .bg(theme.bg)
                        .child(img(art::mark_for(theme)).size(px(14.))),
                )
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_muted)
                        .child("Orchestrator"),
                );
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XL))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(SPACE_SM))
                        .child(
                            div()
                                .flex()
                                .gap(px(SPACE_SM))
                                .child(tile("Mercury", Dot::Working))
                                .child(tile("Sun", Dot::Done)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(SPACE_SM))
                                .child(tile("Venus", Dot::Waiting))
                                .child(tile("Mars", Dot::Idle)),
                        ),
                )
                .child(bubble)
                .into_any_element()
        }
        Visual::Settings => {
            let row = |glyph: Icon, label: &'static str, value: Option<&'static str>| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .h(px(28.))
                    .px(px(SPACE_MD))
                    .child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
                    .child(div().text_size(px(TEXT_META)).text_color(theme.text).child(label))
                    .child(div().flex_1())
                    .children(value.map(|v| {
                        div().text_size(px(TEXT_META)).text_color(theme.text_muted).child(v)
                    }))
            };
            let divider = || div().h(px(1.)).bg(theme.border);
            let limit = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS + 1.))
                .px(px(SPACE_MD))
                .pt(px(SPACE_SM))
                .pb(px(SPACE_MD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .child(icon(Icon::Cube).size(px(ICON_SM)).text_color(theme.text_muted))
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text)
                                .child("3D & engine"),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.text_muted)
                                .child("Load limit"),
                        )
                        .child(
                            div()
                                .text_size(px(TEXT_META))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child("80%"),
                        ),
                )
                .child(
                    div()
                        .ml(px(ICON_SM + SPACE_SM))
                        .h(px(4.))
                        .rounded_full()
                        .bg(theme.bg_hover)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(0.8))
                                .rounded_full()
                                .bg(theme.text_muted),
                        ),
                );
            div()
                .flex()
                .flex_col()
                .w(px(300.))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg)
                .shadow_md()
                .child(row(Icon::Agent, "Providers", Some("Sign-ins, models")))
                .child(divider())
                .child(row(Icon::Palette, "Appearance", Some("Light, dark")))
                .child(divider())
                .child(row(Icon::Shield, "Permissions", Some("What agents may do")))
                .child(divider())
                .child(limit)
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_is_six_short_steps_with_one_idea_each() {
        assert_eq!(STEPS.len(), 6);
        let mut visuals = std::collections::HashSet::new();
        for step in STEPS {
            assert!(visuals.insert(step.visual), "{:?} used twice", step.visual);
            assert!(step.title.len() <= 40, "title too long: {}", step.title);
            assert!(!step.title.ends_with('.'));
            assert!(step.body.ends_with('.'));
            assert!(step.body.len() <= 220, "body too long: {}", step.body);
        }
        // The facts it names exist: the shortcuts are the app's defaults.
        let keys = |id| crate::shortcuts::REBINDABLE.iter().find(|r| r.id == id).unwrap().default;
        assert_eq!(keys(crate::shortcuts::PALETTE), "ctrl-k");
        assert_eq!(keys(crate::shortcuts::MISSION_CONTROL), "ctrl-shift-o");
        assert_eq!(keys(crate::shortcuts::SETTINGS), "ctrl-,");
        assert_eq!(keys(crate::shortcuts::SIDEBAR), "ctrl-b");
        assert_eq!(keys(crate::shortcuts::CLOSE_PANE), "ctrl-w");
        assert_eq!(keys(crate::shortcuts::NEXT_PANE), "ctrl-tab");
        assert_eq!(crate::shell::settings::Section::Engine.label(), "3D & engine");
    }

    #[test]
    fn next_back_and_skip_move_through_the_steps() {
        assert_eq!(step_after(0, Move::Next), Some(1));
        assert_eq!(step_after(0, Move::Back), Some(0), "Back on the first step stays");
        assert_eq!(step_after(3, Move::Back), Some(2));
        assert_eq!(step_after(5, Move::Next), None, "Next on the last step closes");
        assert_eq!(step_after(2, Move::Skip), None);
        assert_eq!(step_after(1, Move::To(4)), Some(4));
        assert_eq!(step_after(1, Move::To(99)), Some(5));
        assert_eq!(key_move("right"), Some(Move::Next));
        assert_eq!(key_move("enter"), Some(Move::Next));
        assert_eq!(key_move("left"), Some(Move::Back));
        assert_eq!(key_move("escape"), Some(Move::Skip));
        assert_eq!(key_move("a"), None);
    }

    #[test]
    fn the_tour_shows_once() {
        let store = Store::open_in_memory().unwrap();
        assert!(should_show(&store), "a fresh install shows it");
        mark_done(&store).unwrap();
        assert!(!should_show(&store), "seen is remembered");
    }
}
