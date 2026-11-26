//! Everything round the transcript: the header, the home screen, the error
//! banner, the queued-message chips, the composer and the floating
//! Orchestrator button.

use std::sync::{Arc, OnceLock};

use bhippi_protocol::ChatStatus;
use gpui::{
    AnyElement, Context, Corner, Div, Focusable, FontWeight, Hsla, Image, ImageFormat, MouseButton,
    Stateful, Window, anchored, deferred, div, img, point, prelude::*, px,
};

use super::{COLUMN_WIDTH, ChatRequest, ChatView, ChatViewEvent, Stop};
use crate::icons::{Icon, icon};
use crate::kit::{menu_row, popover, tooltip};
use crate::theme::{
    CHIP_H, ICON_SM, ICON_XS, PANE_HEADER_H, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_XL, SPACE_LG,
    SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, STATUS_DOT, TEXT_META, TEXT_UI, Theme,
};

/// Width of the composer on the home screen.
pub const HOME_COMPOSER_W: f32 = 600.;
/// The home screen's question.
pub const HOME_TITLE: &str = "What would you like to work on?";
/// The composer's round send and stop buttons.
const SEND_SIZE: f32 = 28.;
/// The floating Orchestrator button.
const FLOAT_SIZE: f32 = 36.;

/// The Bhippi mark (Branch B, rendered in 3D), for the thinking line and
/// the floating button: light on the dark theme, dark on the light one.
pub fn mark_image(theme: &Theme) -> Arc<Image> {
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    if theme.is_dark() {
        png(&DARK, include_bytes!("../../assets/brand/app/mark-3d-48.png"))
    } else {
        png(&LIGHT, include_bytes!("../../assets/brand/app/mark-3d-light-48.png"))
    }
}

/// The same at 128 px, for the home screen's 40 px mark.
pub fn mark_image_large(theme: &Theme) -> Arc<Image> {
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    if theme.is_dark() {
        png(&DARK, include_bytes!("../../assets/brand/app/mark-3d-128.png"))
    } else {
        png(&LIGHT, include_bytes!("../../assets/brand/app/mark-3d-light-128.png"))
    }
}

fn png(cell: &OnceLock<Arc<Image>>, bytes: &'static [u8]) -> Arc<Image> {
    cell.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))).clone()
}

// The header.
impl ChatView {
    /// Provider logo · agent · live dot · title ▾, the project under it,
    /// usage chips at the right.
    pub(super) fn render_header(
        &self,
        theme: &Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let name =
            if self.chat_name.is_empty() { "New chat".into() } else { self.chat_name.clone() };
        let agent_id = self
            .picker
            .choice()
            .map(|c| c.agent_id.to_string())
            .unwrap_or_else(|| self.agent_name.to_string());
        let dot = if self.disconnected() {
            Some(theme.danger)
        } else if self.live {
            Some(theme.accent_green)
        } else {
            None
        };
        let hover = theme.bg_hover;
        let title: AnyElement = match &self.rename {
            Some(input) => div()
                .w(px(240.))
                .px(px(SPACE_SM))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.focus_ring)
                .bg(theme.bg_raised)
                .text_size(px(TEXT_UI))
                .child(input.clone())
                .into_any_element(),
            None => div()
                .id("chat-title")
                .relative()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .px(px(SPACE_XS))
                .ml(px(-SPACE_XS))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(self.title_menu_open, |t| t.bg(hover))
                .child(
                    div()
                        .max_w(px(280.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(name),
                )
                .child(icon(Icon::ChevronDown).size(px(ICON_XS)).text_color(theme.text_faint))
                .tooltip(tooltip("Rename or start a new chat"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.title_menu_open = !this.title_menu_open;
                        this.attach_menu_open = false;
                        cx.notify();
                    }),
                )
                .children(self.title_menu_open.then(|| self.render_title_menu(theme, cx)))
                .into_any_element(),
        };

        let top_line = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .min_w_0()
            .text_size(px(TEXT_UI))
            .when(!agent_id.is_empty(), |row| {
                row.child(super::picker::provider_mark(&agent_id, 14., theme))
            })
            .when(!self.agent_name.is_empty(), |row| {
                row.child(
                    div()
                        .flex_none()
                        .max_w(px(200.))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(self.agent_name.clone()),
                )
            })
            .when_some(dot, |row, color| {
                row.child(div().flex_none().size(px(STATUS_DOT)).rounded_full().bg(color))
            })
            .child(title);

        let project_line = (!self.project_name.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .pl(px(20.))
                .min_w_0()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(icon(Icon::Folder).size(px(ICON_XS)).text_color(theme.text_faint))
                .child(div().truncate().max_w(px(220.)).child(self.project_name.clone()))
                .when_some(self.branch.clone(), |row, branch| {
                    row.child(div().px(px(2.)).child("·"))
                        .child(icon(Icon::Branch).size(px(ICON_XS)).text_color(theme.text_faint))
                        .child(div().truncate().max_w(px(180.)).child(branch))
                })
        });

        let usage = (!self.usage_limits.is_empty()).then(|| {
            let text = self
                .usage_limits
                .iter()
                .map(|(label, percent)| format!("{label} {percent}%"))
                .collect::<Vec<_>>()
                .join(" · ");
            crate::kit::chip(Some(Icon::Gauge), text, theme)
        });

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(PANE_HEADER_H))
            .pl(px(SPACE_XL))
            .pr(px(SPACE_MD))
            // The focused split pane: a 2 px accent line along the top.
            .when(self.highlighted, |header| {
                header.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(theme.accent))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(1.))
                    .min_w_0()
                    .child(top_line)
                    .children(project_line),
            )
            .child(div().flex_1())
            .children(usage)
            .when(self.closable, |header| {
                let close = crate::focus::tab_stop(
                    crate::kit::icon_button("close-pane", Icon::Close, false, theme),
                    theme.focus_ring,
                );
                header.child(close.on_click(cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatViewEvent::Close);
                })))
            })
    }

    fn render_title_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let menu = popover("chat-title-menu", theme)
            .w(px(200.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.title_menu_open = false;
                cx.notify();
            }))
            .child(
                menu_row("title-rename", Some(Icon::Pencil), "Rename", None, false, theme)
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.start_rename(window, cx);
                    })),
            )
            .child(
                menu_row("title-new", Some(Icon::Plus), "New chat", None, false, theme).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.title_menu_open = false;
                        cx.emit(ChatViewEvent::Request(ChatRequest::NewChat));
                        cx.notify();
                    }),
                ),
            );
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .size_0()
            .child(
                deferred(
                    anchored()
                        .anchor(Corner::TopLeft)
                        .offset(point(px(0.), px(6.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(menu),
                )
                .with_priority(1),
            )
            .into_any_element()
    }
}

// The home screen.
impl ChatView {
    /// Centred: the mark, "What would you like to work on?", the machine,
    /// the composer and three quick chips.
    pub(super) fn render_home(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let composer = self.render_composer_box(theme, window, cx).into_any_element();
        let chip = |id: &'static str, glyph: Icon, label: &'static str, request: ChatRequest| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(30.))
                .px(px(SPACE_LG))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_faint))
                .child(label)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatViewEvent::Request(request.clone()));
                }))
        };
        div()
            .id("home")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .px(px(SPACE_XL))
            .pb(px(48.))
            .child(img(mark_image_large(theme)).flex_none().size(px(40.)))
            .child(
                div()
                    .mt(px(SPACE_XS))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child("Bhippi OS"),
            )
            .child(
                div()
                    .mt(px(SPACE_XL + 2.))
                    .text_size(px(22.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .text_center()
                    .child(HOME_TITLE),
            )
            .child(
                div()
                    .id("home-machine")
                    .mt(px(SPACE_LG))
                    .child(crate::kit::chip(Some(Icon::Laptop), "This computer", theme))
                    .tooltip(tooltip("Agents run on this computer")),
            )
            .child(div().mt(px(SPACE_LG + 2.)).w_full().max_w(px(HOME_COMPOSER_W)).child(composer))
            .child(
                div()
                    .mt(px(SPACE_LG + 2.))
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(SPACE_MD))
                    .child(chip("home-new-chat", Icon::Pencil, "New chat", ChatRequest::NewChat))
                    .child(chip(
                        "home-appearance",
                        Icon::Palette,
                        "Appearance",
                        ChatRequest::Appearance,
                    ))
                    .child(chip(
                        "home-terminal",
                        Icon::Terminal,
                        "Terminal",
                        ChatRequest::Terminal,
                    )),
            )
            .into_any_element()
    }

    /// The small host's empty state (the Orchestrator bubble).
    pub(super) fn render_compact_empty(&self, theme: &Theme) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .px_4()
            .text_size(px(TEXT_UI))
            .text_color(theme.text_muted)
            .child("Ask anything, or talk with the mic.")
            .into_any_element()
    }
}

// The error banner, queued chips and the floating button.
impl ChatView {
    /// A red strip under the header when the last turn failed: what went
    /// wrong, and Reconnect / Retry prompt.
    pub(super) fn render_error_banner(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let error = self.latest_error()?;
        let fatal = error.fatal;
        let first = error.message.lines().next().unwrap_or("").trim().to_string();
        let lead = if fatal { format!("Disconnected · {first}") } else { first };
        let hint = if fatal {
            "Live context dropped. Reconnect, then retry this prompt."
        } else {
            "The turn stopped with an error. Retry the prompt, or send a new message."
        };
        let retry = self.last_user_text();
        let danger: Hsla = theme.danger.into();
        let button = |id: &'static str, glyph: Option<Icon>, label: &'static str| {
            let hover = danger.opacity(0.14);
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_XS))
                .h(px(24.))
                .px(px(SPACE_MD + 2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(danger.opacity(0.5))
                .text_size(px(TEXT_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.danger)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when_some(glyph, |b, glyph| {
                    b.child(icon(glyph).size(px(ICON_XS)).text_color(theme.danger))
                })
                .child(label)
        };
        Some(
            div()
                .flex_none()
                .w_full()
                .px(px(SPACE_LG))
                .pb(px(SPACE_MD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_LG))
                        .w_full()
                        .px(px(SPACE_LG + 2.))
                        .py(px(SPACE_MD + 2.))
                        .rounded(px(RADIUS_LG))
                        .bg(theme.danger_soft)
                        .border_1()
                        .border_color(danger.opacity(0.45))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .text_size(px(TEXT_META))
                                .text_color(theme.danger)
                                .child(div().truncate().child(lead))
                                .child(
                                    div().truncate().text_color(danger.opacity(0.8)).child(hint),
                                ),
                        )
                        .when(fatal, |row| {
                            row.child(
                                button("banner-reconnect", Some(Icon::Refresh), "Reconnect")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.reconnect(cx);
                                    })),
                            )
                        })
                        .when_some(retry, |row, text| {
                            row.child(button("banner-retry", None, "Retry prompt").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.retry(text.clone(), cx);
                                }),
                            ))
                        }),
                )
                .into_any_element(),
        )
    }

    /// Messages waiting for the running turn, as chips with a ×.
    pub(super) fn render_queue(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.queue.is_empty() {
            return None;
        }
        let chips = self.queue.items().iter().map(|message| {
            let id = message.id;
            let hover = theme.bg_hover;
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .h(px(CHIP_H))
                .pl(px(SPACE_MD))
                .pr(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_raised)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(Icon::ListTodo).size(px(ICON_XS)).text_color(theme.text_faint))
                .child(div().max_w(px(260.)).truncate().child(message.text.clone()))
                .child(
                    div()
                        .id(("queued-remove", id as usize))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(RADIUS_SM - 2.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(icon(Icon::Close).size(px(ICON_XS)).text_color(theme.text_faint))
                        .tooltip(tooltip("Remove from the queue"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue.remove(id);
                            cx.notify();
                        })),
                )
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(SPACE_SM))
                .w_full()
                .max_w(px(COLUMN_WIDTH))
                .pb(px(SPACE_SM))
                .child(
                    div()
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child("After this turn:"),
                )
                .children(chips),
        )
    }

    /// The round logo button at the bottom right: opens the Orchestrator.
    pub(super) fn render_float_button(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let hover = theme.bg_hover;
        div()
            .id("open-orchestrator")
            .absolute()
            .right(px(SPACE_XL))
            .bottom(px(96.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(FLOAT_SIZE))
            .rounded_full()
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.window_border)
            .shadow_md()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(img(mark_image(theme)).flex_none().size(px(18.)))
            .tooltip(tooltip("Open the Orchestrator"))
            .on_click(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ChatViewEvent::Request(ChatRequest::Orchestrator));
            }))
            .into_any_element()
    }
}

// The composer.
impl ChatView {
    /// The composer docked under the transcript (chips and notices above it).
    pub(super) fn render_composer(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let compact = self.compact;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .when(!compact, |d| d.px_6().pt_1().pb(px(SPACE_LG)))
            .when(compact, |d| d.px_2().pb_2())
            .children(self.render_queue(theme, cx))
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .child(self.render_composer_box(theme, window, cx)),
            )
    }

    /// The box itself: the text on the first row; then + · mode · connection
    /// · … · model · context ring · mic · send. The same on home and in chat.
    pub(super) fn render_composer_box(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.busy();
        let input = self.input.read(cx);
        let has_text = !input.text().trim().is_empty();
        let focused = input.focus_handle(cx).is_focused(window);
        let compact = self.compact;

        let button = if busy && !has_text {
            send_button("stop", Icon::Stop, theme, ButtonLook::Stop)
                .tooltip(tooltip("Stop (Esc)"))
                .on_click(cx.listener(|this, _, window, cx| this.stop(&Stop, window, cx)))
        } else if has_text {
            send_button("send", Icon::ArrowUp, theme, ButtonLook::Send)
                .tooltip(tooltip(if busy { "Queue after this turn" } else { "Send" }))
                .on_click(cx.listener(|this, _, window, cx| {
                    let text = this.input.read(cx).text().to_string();
                    this.submit(&text, window, cx);
                }))
        } else {
            send_button("send", Icon::ArrowUp, theme, ButtonLook::Off)
        };
        let mic = match self.mic {
            None => crate::kit::icon_button("dictate", Icon::Mic, false, theme)
                .tooltip(tooltip("Dictation (coming soon)")),
            Some(listening) => crate::focus::tab_stop(
                crate::kit::icon_button(
                    "dictate",
                    if listening { Icon::Stop } else { Icon::Mic },
                    false,
                    theme,
                ),
                theme.focus_ring,
            )
            .when(listening, |b| b.bg(Hsla::from(theme.danger).opacity(0.25)))
            .tooltip(tooltip(if listening {
                "Stop listening and send"
            } else {
                "Talk to the Orchestrator"
            }))
            .on_click(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ChatViewEvent::Mic);
            })),
        };
        let popover = self.render_popover(theme, window, cx);
        let attach = (!compact).then(|| self.render_attach(theme, cx));

        let border: Hsla =
            if focused { Hsla::from(theme.text_faint).opacity(0.7) } else { theme.border.into() };
        let frame = div()
            .id("composer")
            .key_context(super::COMPOSER_CONTEXT)
            .on_action(cx.listener(Self::steer))
            .relative()
            .w_full()
            .rounded(px(if compact { RADIUS_XL } else { RADIUS_XL + 2. }))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(border)
            .cursor_text()
            .on_click(cx.listener(|this, _, window, cx| this.focus_input(window, cx)));

        if compact {
            return frame
                .flex()
                .items_end()
                .gap_1()
                .min_h(px(44.))
                .p(px(5.))
                .child(div().flex_1().min_w_0().py(px(5.)).px_1().child(self.input.clone()))
                .child(mic)
                .child(button)
                .children(popover);
        }

        let connection = self.disconnected().then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_SM))
                .ml(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .child(div().size(px(STATUS_DOT)).rounded_full().bg(theme.danger))
                .child(div().text_color(theme.danger).child("Disconnected"))
                .child(
                    div()
                        .id("composer-reconnect")
                        .text_color(theme.text_muted)
                        .underline()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.8))
                        .child("Reconnect")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.reconnect(cx);
                        })),
                )
        });

        frame
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .pt(px(SPACE_MD + 2.))
            .pb(px(SPACE_SM))
            .px(px(SPACE_SM))
            .child(div().min_w_0().px(px(SPACE_SM)).py(px(2.)).child(self.input.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .h(px(SEND_SIZE + 2.))
                    .text_size(px(TEXT_UI))
                    .children(attach)
                    .children(self.render_mode_chip(theme, cx))
                    .children(connection)
                    .child(div().flex_1())
                    .children(self.render_model_chip(theme, cx))
                    .children(self.render_context_ring(theme))
                    .child(mic)
                    .child(div().w(px(2.)))
                    .child(button),
            )
            .children(popover)
    }

    /// The + button and its menu.
    fn render_attach(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.attach_menu_open;
        let menu = open.then(|| {
            let soon = div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .h(px(30.))
                .px(px(SPACE_MD))
                .text_color(theme.text_faint)
                .child(icon(Icon::Upload).size(px(16.)).text_color(theme.text_faint))
                .child(div().flex_1().child("Attach files"))
                .child(div().text_size(px(TEXT_META)).child("Coming soon"));
            let menu = popover("attach-menu", theme)
                .w(px(240.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.attach_menu_open = false;
                    cx.notify();
                }))
                .child(soon)
                .child(crate::kit::menu_separator(theme))
                .child(
                    menu_row("attach-new-chat", Some(Icon::Pencil), "New chat", None, false, theme)
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.attach_menu_open = false;
                            cx.emit(ChatViewEvent::Request(ChatRequest::NewChat));
                            cx.notify();
                        })),
                )
                .child(
                    menu_row(
                        "attach-terminal",
                        Some(Icon::Terminal),
                        "Open a terminal",
                        None,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.attach_menu_open = false;
                        cx.emit(ChatViewEvent::Request(ChatRequest::Terminal));
                        cx.notify();
                    })),
                );
            div().absolute().left_0().top_0().size_0().child(
                deferred(
                    anchored()
                        .anchor(Corner::BottomLeft)
                        .offset(point(px(0.), px(-8.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(menu),
                )
                .with_priority(1),
            )
        });
        div()
            .relative()
            .child(
                crate::kit::icon_button("attach", Icon::Plus, open, theme)
                    .tooltip(tooltip("Add…"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.attach_menu_open = !this.attach_menu_open;
                            this.title_menu_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .children(menu)
            .into_any_element()
    }
}

/// How the round button at the end of the composer looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonLook {
    Send,
    Off,
    Stop,
}

/// The composer's round send arrow, or the red stop square while a turn runs.
fn send_button(id: &'static str, glyph: Icon, theme: &Theme, look: ButtonLook) -> Stateful<Div> {
    let (bg, fg) = match look {
        ButtonLook::Send => (theme.text, theme.bg),
        ButtonLook::Off => (theme.bg_active, theme.text_faint),
        ButtonLook::Stop => (theme.danger, gpui::rgb(0xffffff)),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(SEND_SIZE))
        .rounded_full()
        .bg(bg)
        // A hairline that lights up in Bhippi's green on hover: one of the
        // few places the accent shows.
        .border_1()
        .border_color(bg)
        .when(look != ButtonLook::Off, |button| {
            let ring = if look == ButtonLook::Stop { theme.text } else { theme.accent_green };
            crate::focus::tab_stop(button, theme.focus_ring)
                .cursor_pointer()
                .hover(move |style| style.opacity(0.92).border_color(ring))
        })
        .child(
            icon(glyph).size(px(if look == ButtonLook::Stop { 12. } else { 15. })).text_color(fg),
        )
}

/// Whether the chat's status means a turn is under way.
pub fn is_busy(status: ChatStatus) -> bool {
    matches!(status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
}
