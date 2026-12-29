//! Everything round the transcript: the header, the home screen, the error
//! banner, the queued-message chips, the composer and the floating
//! Orchestrator button.

use std::sync::{Arc, OnceLock};

use bhippi_protocol::ChatStatus;
use gpui::{
    AnyElement, App, Context, Corner, Div, Focusable, FontWeight, Hsla, Image, ImageFormat,
    MouseButton, SharedString, Stateful, Window, anchored, div, font, img, point, prelude::*, px,
};

use super::{COLUMN_WIDTH, ChatRequest, ChatView, ChatViewEvent, Stop};
use crate::icons::{Icon, icon};
use crate::kit::{menu_row, popover, tooltip};
use crate::theme::{
    CHIP_H, FONT_UI, ICON_SM, ICON_XS, PANE_HEADER_H, RADIUS, RADIUS_LG, RADIUS_SM, RADIUS_SURFACE,
    RADIUS_XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, STATUS_DOT, TEXT_META, TEXT_UI,
    Theme,
};

/// Width of the composer on the home screen.
pub const HOME_COMPOSER_W: f32 = 600.;
/// The home screen's question.
pub const HOME_TITLE: &str = "What would you like to work on?";
/// The composer's round send and stop buttons.
const SEND_SIZE: f32 = 28.;
/// The header's chat name and agent name at most, before "…".
const MAX_TITLE_W: f32 = 280.;
const MAX_AGENT_W: f32 = 200.;
/// The project's and the branch's name under them, the same.
const MAX_PROJECT_W: f32 = 220.;
const MAX_BRANCH_W: f32 = 180.;
/// How far the project's line stands in, and the space round its "·".
const PROJECT_INDENT: f32 = 20.;
const DOT_PAD: f32 = 2.;
/// A name with less room than this is not shown.
const LEAST_NAME_W: f32 = 28.;
/// Room kept in the header for the close button and the usage chip.
const ICON_BUTTON_W: f32 = 28.;
const USAGE_CHIP_W: f32 = 120.;
/// The gap between the controls in the composer's second row.
const ROW_GAP: f32 = 2.;
/// The floating Orchestrator button.
const FLOAT_SIZE: f32 = 36.;
/// Its distance from the working surface's bottom and right edges.
const FLOAT_INSET: f32 = SPACE_XL;
/// Room a chat in the surface's bottom-right corner keeps clear for it at
/// the right of its composer (and under its home screen).
pub const FLOAT_RESERVE: f32 = FLOAT_SIZE + FLOAT_INSET + SPACE_MD;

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

/// The width of `text` on one line in `font` at `size` px (rounded up).
fn text_width(cx: &App, text: &str, font: &gpui::Font, size: f32) -> f32 {
    let system = cx.text_system();
    let id = system.resolve_font(font);
    let width: f32 = text
        .chars()
        .map(|ch| system.advance(id, px(size), ch).map_or(size * 0.6, |a| f32::from(a.width)))
        .sum();
    width.ceil() + 1.
}

/// `text` cut to `max_w` px with "…" at the end (as is when it fits).
fn elide(cx: &App, text: &str, font: &gpui::Font, size: f32, max_w: f32) -> SharedString {
    if text_width(cx, text, font, size) <= max_w {
        return SharedString::from(text.to_string());
    }
    let room = max_w - text_width(cx, "…", font, size);
    let mut cut = String::new();
    for ch in text.chars() {
        cut.push(ch);
        if text_width(cx, &cut, font, size) > room {
            cut.pop();
            break;
        }
    }
    let cut = cut.trim_end();
    if cut.is_empty() { SharedString::default() } else { SharedString::from(format!("{cut}…")) }
}

/// How `room` px are shared by the project's and the branch's name: both
/// whole when they fit, else the shorter one whole (up to half) and the
/// longer one with the rest. `None`: hardly any room is left for a branch.
fn share_line(room: f32, project: f32, branch: f32) -> Option<(f32, f32)> {
    let half = room / 2.;
    let (project_w, branch_w) = if project + branch <= room {
        (project, branch)
    } else if project <= half {
        (project, room - project)
    } else if branch <= half {
        (room - branch, branch)
    } else {
        (half, half)
    };
    (branch_w >= branch.min(LEAST_NAME_W)).then_some((project_w, branch_w))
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
        let usage = self.limits.snapshot.as_ref().and_then(|snapshot| {
            let now = bhippi_protocol::now_ms() / 1000;
            let text = crate::limits::chip_text(snapshot, now)?;
            Some(crate::kit::chip(Some(Icon::Gauge), text, theme))
        });
        // The names are cut to fit here, from the pane's width at the last
        // layout: the chat's name keeps its room and the agent's name gives
        // way first (hidden when too little is left). Leaving it to GPUI's
        // clamped text cut both names even in wide panes ("De… ● V…"),
        // because it reuses a text's first, narrow measure.
        let mut name_font = font(FONT_UI);
        name_font.weight = FontWeight::SEMIBOLD;
        let mut agent_font = font(FONT_UI);
        agent_font.weight = FontWeight::MEDIUM;
        let pane_w = if self.transcript_w > 0. { self.transcript_w } else { f32::INFINITY };
        // The paddings, the usage chip and the close button.
        let sides = SPACE_XL
            + SPACE_MD
            + if self.closable { ICON_BUTTON_W + SPACE_MD } else { 0. }
            + if usage.is_some() { USAGE_CHIP_W + SPACE_MD } else { 0. };
        let reserved = sides
            + if agent_id.is_empty() { 0. } else { 14. + SPACE_SM }
            + if dot.is_some() { STATUS_DOT + SPACE_SM } else { 0. }
            + ICON_XS
            + 2. * SPACE_XS;
        let room = (pane_w - reserved).max(40.);
        let name_w = text_width(cx, &name, &name_font, TEXT_UI).min(MAX_TITLE_W).min(room);
        let shown_name = elide(cx, &name, &name_font, TEXT_UI, name_w);
        let agent_room = (room - name_w - SPACE_SM).min(MAX_AGENT_W);
        let shown_agent = (agent_room >= LEAST_NAME_W)
            .then(|| elide(cx, &self.agent_name, &agent_font, TEXT_UI, agent_room))
            .filter(|a| !a.is_empty());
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
                .flex_none()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(self.title_menu_open, |t| t.bg(hover))
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(shown_name),
                )
                .child(
                    icon(Icon::ChevronDown)
                        .flex_none()
                        .size(px(ICON_XS))
                        .text_color(theme.text_faint),
                )
                .tooltip(tooltip("Chat menu: rename, switch provider, archive…"))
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
                let model = self.picker.chip().map(|chip| chip.model);
                row.child(super::picker::chat_mark(&agent_id, model.as_deref(), 14., theme))
            })
            .when_some(shown_agent, |row, agent| {
                row.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(agent),
                )
            })
            .when_some(dot, |row, color| {
                row.child(div().flex_none().size(px(STATUS_DOT)).rounded_full().bg(color))
            })
            .child(title);

        let project_line = (!self.project_name.is_empty()).then(|| {
            // Cut to fit like the names above, and for the same reason.
            let small = font(FONT_UI);
            let width = |cx: &App, text: &str| text_width(cx, text, &small, TEXT_META);
            let room = (pane_w - sides - PROJECT_INDENT - ICON_XS - SPACE_XS).max(LEAST_NAME_W);
            let between = 3. * SPACE_XS + 2. * DOT_PAD + width(cx, "·") + ICON_XS;
            let project_w = width(cx, &self.project_name).min(MAX_PROJECT_W);
            let branch = self.branch.as_ref().and_then(|name| {
                let branch_w = width(cx, name).min(MAX_BRANCH_W);
                let (project_w, branch_w) = share_line(room - between, project_w, branch_w)?;
                Some((project_w, elide(cx, name, &small, TEXT_META, branch_w)))
            });
            let project_w = branch.as_ref().map_or(project_w.min(room), |(width, _)| *width);
            let project = elide(cx, &self.project_name, &small, TEXT_META, project_w);
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .pl(px(PROJECT_INDENT))
                .min_w_0()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(
                    icon(Icon::Folder).flex_none().size(px(ICON_XS)).text_color(theme.text_faint),
                )
                .child(div().flex_none().whitespace_nowrap().child(project))
                .when_some(branch, |row, (_, branch)| {
                    row.child(div().flex_none().px(px(DOT_PAD)).child("·"))
                        .child(
                            icon(Icon::Branch)
                                .flex_none()
                                .size(px(ICON_XS))
                                .text_color(theme.text_faint),
                        )
                        .child(div().flex_none().whitespace_nowrap().child(branch))
                })
        });

        let ghost_theme = *theme;
        div()
            .id("chat-pane-header")
            .when_some(self.header_drag.clone(), move |header, drag| {
                // Drag the header to dock the pane elsewhere (the host decides).
                header.on_drag(drag, move |drag, _, _, cx| {
                    let ghost = crate::dock_drag::DragGhost::new(drag.label.clone(), &ghost_theme);
                    cx.new(|_| ghost)
                })
            })
            // Right-click anywhere on the header: the chat's menu.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.rename.is_none() {
                        cx.stop_propagation();
                        this.title_menu_open = true;
                        this.attach_menu_open = false;
                        cx.notify();
                    }
                }),
            )
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .h(px(PANE_HEADER_H))
            .pl(px(SPACE_XL))
            .pr(px(SPACE_MD))
            // The focused split pane: a 2 px accent line along the top. It
            // stops short of both ends by the surface's corner radius, so it
            // never pokes out past a rounded corner of the working surface.
            .when(self.highlighted, |header| {
                header.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(RADIUS_SURFACE))
                        .right(px(RADIUS_SURFACE))
                        .h(px(2.))
                        .rounded_b(px(2.))
                        .bg(theme.accent_green),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(1.))
                    // Takes the room the chips and the close button leave,
                    // so its lines have a definite width to fit into.
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(top_line)
                    .children(project_line),
            )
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
        use super::ChatMenuAction;
        let host = |id: &'static str, glyph: Icon, label: &'static str, action: ChatMenuAction| {
            menu_row(id, Some(glyph), label, None, false, theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.title_menu_open = false;
                    cx.emit(ChatViewEvent::Menu(action));
                    cx.notify();
                },
            ))
        };
        let stop = self.busy().then(|| {
            menu_row("title-stop", Some(Icon::Stop), "Stop", None, false, theme).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.title_menu_open = false;
                    cx.emit(ChatViewEvent::Interrupt);
                    cx.notify();
                }),
            )
        });
        let pin = menu_row(
            "title-pin",
            Some(Icon::ArrowUp),
            "Keep on top",
            self.pinned.then(|| gpui::SharedString::from("On")),
            self.pinned,
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.title_menu_open = false;
            cx.emit(ChatViewEvent::Menu(ChatMenuAction::TogglePin));
            cx.notify();
        }));
        // The model picker lives in the composer: a read-only view has none.
        let switch = (!self.read_only).then(|| {
            menu_row("title-switch", Some(Icon::Switch), "Switch provider…", None, false, theme)
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.title_menu_open = false;
                    this.open_model_picker(window, cx);
                    cx.notify();
                }))
        });
        let menu = popover("chat-title-menu", theme)
            .w(px(200.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.title_menu_open = false;
                cx.notify();
            }))
            .children(stop)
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
            )
            .child(pin)
            .children(switch)
            .child(crate::kit::menu_separator(theme))
            .child(host("title-archive", Icon::Archive, "Archive", ChatMenuAction::Archive))
            .child(host("title-delete", Icon::Trash, "Delete…", ChatMenuAction::Delete));
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .size_0()
            .child(
                crate::layer(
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

/// How much of the home screen fits the space under the header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct HomeFit {
    /// No mark and name, tighter gaps.
    small: bool,
    /// The "This computer" chip.
    machine: bool,
    /// The question's text size, so it stays on one line.
    title: f32,
}

impl HomeFit {
    /// The full home needs about 440 px of height; a 22 px question needs
    /// about 420 px of width (with the side padding), an 18 px one
    /// about 340.
    pub(super) fn new(w: f32, h: f32) -> Self {
        // Not measured yet: the full home.
        if w <= 0. || h <= 0. {
            return Self { small: false, machine: true, title: 22. };
        }
        let title = if w >= 420. {
            22.
        } else if w >= 340. {
            18.
        } else {
            16.
        };
        Self { small: h < 440. || w < 440., machine: h >= 320., title }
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
        let one_row = self.input.read(cx).row_count() <= 1;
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
        // Sized to the space under the header (measured at the last paint;
        // the first frame of a new view has none yet and gets the full home).
        let (w, h) = self.home_size.get();
        let fit = HomeFit::new(w, h);
        let size = self.home_size.clone();
        let entity = cx.entity_id();
        let measure = gpui::canvas(
            move |bounds, _, cx| {
                let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let old = size.replace(now);
                if HomeFit::new(old.0, old.1) != HomeFit::new(now.0, now.1) {
                    cx.notify(entity);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let gap = if fit.small { SPACE_MD } else { SPACE_LG + 2. };
        div()
            .id("home")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(measure)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .px(px(SPACE_XL))
                    .pt(px(SPACE_MD))
                    .pb(px(if self.float_gap {
                        FLOAT_RESERVE
                    } else if fit.small {
                        SPACE_XL
                    } else {
                        48.
                    }))
                    .when(!fit.small, |col| {
                        col.child(img(mark_image_large(theme)).flex_none().size(px(40.))).child(
                            div()
                                .mt(px(SPACE_XS))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_faint)
                                .child("Bhippi OS"),
                        )
                    })
                    .child(
                        div()
                            .when(!fit.small, |t| t.mt(px(SPACE_XL + 2.)))
                            .max_w_full()
                            .text_size(px(fit.title))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .text_center()
                            .truncate()
                            .child(HOME_TITLE),
                    )
                    .when(fit.machine, |col| {
                        col.child(
                            div()
                                .id("home-machine")
                                .mt(px(SPACE_LG))
                                .child(crate::kit::chip(Some(Icon::Laptop), "This computer", theme))
                                .tooltip(tooltip("Agents run on this computer")),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .mt(px(gap))
                            .w_full()
                            .max_w(px(HOME_COMPOSER_W))
                            .child(composer),
                    )
                    // In the flow under the composer, so they move down as
                    // it grows; gone once the draft takes more than one row
                    // (the composer needs the room, and the chips are for
                    // starting out).
                    .when(one_row, |col| col.child(self.render_home_chips(gap, chip))),
            )
            .into_any_element()
    }

    fn render_home_chips(
        &self,
        gap: f32,
        chip: impl Fn(&'static str, Icon, &'static str, ChatRequest) -> Stateful<Div>,
    ) -> Div {
        div()
            .flex_none()
            .mt(px(gap))
            .w_full()
            .max_w(px(HOME_COMPOSER_W))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(SPACE_MD))
            .child(chip("home-new-chat", Icon::Pencil, "New chat", ChatRequest::NewChat))
            .child(chip("home-appearance", Icon::Palette, "Appearance", ChatRequest::Appearance))
            .child(chip("home-terminal", Icon::Terminal, "Terminal", ChatRequest::Terminal))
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
                // Into the running turn at once (agents that read messages mid-turn).
                .when(self.steers(), |chip| {
                    let (hover_text, muted) = (theme.text, theme.text_muted);
                    chip.child(
                        div()
                            .id(("queued-send-now", id as usize))
                            .flex_none()
                            .px(px(6.))
                            .rounded(px(RADIUS_SM - 2.))
                            .text_color(muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover).text_color(hover_text))
                            .child("Send now")
                            .tooltip(tooltip("Send into the running turn now"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.send_queued_now(id, cx);
                            })),
                    )
                })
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
}

/// The one round logo button at the bottom right of the working surface
/// (the host places it and adds the click): opens the Orchestrator.
pub fn float_button(theme: &Theme) -> Stateful<Div> {
    let hover = theme.bg_hover;
    div()
        .id("open-orchestrator")
        .absolute()
        .right(px(FLOAT_INSET))
        .bottom(px(FLOAT_INSET))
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
        // Pinned to the pane's bottom and never taller than a share of it:
        // the queued messages above the box give way (clipped, the newest
        // kept next to the box) before the box, whose text scrolls inside.
        let pane_h = self.pane_h.get();
        let queue = self.render_queue(theme, cx).map(|queue| {
            div()
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .w_full()
                .flex_shrink()
                .min_h_0()
                .overflow_hidden()
                .child(queue)
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .child(self.measure_composer())
            .when(pane_h > 0., |d| {
                d.max_h(px(pane_h * super::composer_height::COMPOSER_BLOCK_MAX_SHARE))
            })
            .when(!compact, |d| d.px(px(self.side_pad())).pt_1().pb(px(SPACE_LG)))
            // Centred between equal margins, clear of the floating button.
            .when(!compact && self.float_gap, |d| d.px(px(FLOAT_RESERVE)))
            .when(compact, |d| d.px_2().pb_2())
            .children(queue)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .child(self.render_composer_box(theme, window, cx))
                    .child(crate::pet_marks::mark(cx.entity_id().as_u64(), "composer")),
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
        let has_text = !input.text().trim().is_empty() || !self.attachments.is_empty();
        let focused = input.focus_handle(cx).is_focused(window);
        let compact = self.compact;

        let button = if self.is_dictating() {
            // While dictating, Enter sends what is shown: the button says so.
            send_button("send", Icon::Return, theme, ButtonLook::Send)
                .tooltip(tooltip("Send (Enter)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let text = this.input.read(cx).text().to_string();
                    this.submit(&text, window, cx);
                }))
        } else if (busy || self.qp.at_work()) && !has_text {
            send_button("stop", Icon::Stop, theme, ButtonLook::Stop)
                .tooltip(tooltip("Stop (Esc)"))
                .on_click(cx.listener(|this, _, window, cx| this.stop(&Stop, window, cx)))
        } else if let Some(model) = self.local_model().filter(|m| !busy && !m.takes_messages()) {
            send_button("send", Icon::ArrowUp, theme, ButtonLook::Off)
                .tooltip(tooltip(model.waits_for()))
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
            // Dictates into this composer.
            None => self.render_dictation_mic(theme, cx),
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
        // The `/` menu or `@` picker, above the box.
        let menu = self.render_composer_menu(theme, cx);
        let slash_open = self.menus.kind == Some(super::composer_menu::MenuKind::Slash);
        let slash = (!compact).then(|| {
            crate::kit::icon_button("slash-menu", Icon::Slash, slash_open, theme)
                .tooltip(tooltip("Commands and skills (/)"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.toggle_slash_menu(window, cx);
                }))
        });

        // The control row collapses to the box's width (measured at the
        // last paint): the ring goes first, then the mode's word, the
        // quality pass's, the model's name; +, QP, mic and send always stay.
        let (mode_chars, model_chars) = self.chip_chars();
        // The ring of a model on this PC has its percent beside it.
        let model_chars = model_chars + if self.local_model().is_some() { 5 } else { 0 };
        let qp_chars = self.qp.label_chars();
        let wave = self.dictation_wave_width();
        let fits =
            move |width: f32| ComposerFit::new(width - wave, mode_chars, qp_chars, model_chars);
        let fit = fits(self.composer_w.get());
        let measure = {
            let width = self.composer_w.clone();
            let place = self.composer_at.clone();
            let entity = cx.entity_id();
            gpui::canvas(
                move |bounds, _, cx| {
                    place.set(bounds);
                    let now = f32::from(bounds.size.width);
                    if fits(width.replace(now)) != fits(now) {
                        cx.notify(entity);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };

        let border: Hsla =
            if focused { Hsla::from(theme.text_faint).opacity(0.7) } else { theme.border.into() };
        let frame = div()
            .id("composer")
            .key_context(super::COMPOSER_CONTEXT)
            .on_action(cx.listener(Self::steer))
            .on_action(cx.listener(Self::composer_menu_up))
            .on_action(cx.listener(Self::composer_menu_down))
            .on_action(cx.listener(Self::composer_menu_accept))
            .on_action(cx.listener(Self::composer_menu_complete))
            .on_action(cx.listener(Self::composer_menu_close))
            .on_action(cx.listener(|this, _: &super::ToggleDictation, _, cx| {
                if this.mic.is_none() {
                    this.toggle_dictation(cx);
                } else {
                    cx.emit(ChatViewEvent::Mic);
                }
            }))
            .relative()
            .w_full()
            .rounded(px(if compact { RADIUS_XL } else { RADIUS_XL + 2. }))
            .bg(theme.bg_raised)
            .border_1()
            .border_color(border)
            .cursor_text()
            .on_click(cx.listener(|this, _, window, cx| this.focus_input(window, cx)));
        // Files dropped on the composer are attached (not in the small host).
        let drop_ring: Hsla = theme.accent_green.into();
        let frame = if compact {
            frame
        } else {
            frame
                .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                    style.border_color(drop_ring.opacity(0.7))
                })
                .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.drop_paths(paths, cx);
                    this.focus_input(window, cx);
                }))
        };

        if compact {
            return frame
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .pt(px(SPACE_SM + 2.))
                .pb(px(5.))
                .px(px(5.))
                .child(measure)
                .child(div().min_w_0().px(px(SPACE_SM)).child(self.input.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_full()
                        .min_w_0()
                        .text_size(px(TEXT_UI))
                        .children(self.render_model_chip(true, theme, cx))
                        .child(div().flex_1().min_w_0())
                        .child(mic)
                        .child(button),
                )
                .children(popover)
                .children(menu);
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
            .child(measure)
            .children(self.render_attachments(theme, cx))
            .child(div().min_w_0().px(px(SPACE_SM)).py(px(2.)).child(self.input.clone()))
            .children(self.render_dictation_hint(theme, cx))
            .child(
                // Stretched by the box, not a share of its width: such a share
                // came out too small in a narrow start screen, and mic and
                // send stood in the middle.
                div()
                    .flex()
                    .items_center()
                    .gap(px(ROW_GAP))
                    .min_w_0()
                    .h(px(SEND_SIZE + 2.))
                    .text_size(px(TEXT_UI))
                    .children(attach)
                    .when(fit.slash, |row| row.children(slash))
                    .children(self.render_mode_chip(fit.mode_label, theme, cx))
                    .children(connection)
                    .child(div().flex_1().min_w_0())
                    .children(self.render_dictation_wave(theme))
                    .child(self.render_qp_button(fit.qp_label, theme, cx))
                    .children(self.render_model_chip(fit.model_label, theme, cx))
                    .when(fit.ring, |row| row.children(self.render_context_ring(theme, cx)))
                    .child(mic)
                    .child(div().flex_none().w(px(ROW_GAP)))
                    .child(button),
            )
            .children(popover)
            .children(menu)
    }

    /// The + button and its menu.
    fn render_attach(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let open = self.attach_menu_open;
        let menu = open.then(|| {
            let attach =
                menu_row("attach-files", Some(Icon::Upload), "Attach files", None, false, theme)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.attach_menu_open = false;
                        this.pick_files(cx);
                        cx.notify();
                    }));
            let hint = div()
                .px(px(SPACE_MD))
                .pb(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child("Or paste an image (Ctrl+V), or drop files here");
            // The picture of the video that is open beside the chat.
            let video = self.beside.as_ref().and_then(|b| b.at.clone()).map(|at| {
                [
                    ("attach-frame", Icon::Film, format!("Frame at {at}"), ChatRequest::VideoFrame),
                    (
                        "attach-drawing",
                        Icon::Pencil,
                        "Draw on the picture".to_string(),
                        ChatRequest::VideoDraw,
                    ),
                ]
                .map(|(id, glyph, label, request)| {
                    menu_row(id, Some(glyph), label, None, false, theme).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.attach_menu_open = false;
                            cx.emit(ChatViewEvent::Request(request.clone()));
                            cx.notify();
                        },
                    ))
                })
            });
            let menu = popover("attach-menu", theme)
                .w(px(240.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.attach_menu_open = false;
                    cx.notify();
                }))
                .child(attach)
                .children(video.into_iter().flatten())
                .child(hint)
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
                crate::layer(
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

/// What the composer's control row shows at a width, so it always fits
/// inside the box: the context ring goes first, then the mode chip's word,
/// the QP button's, the model chip's name (each keeps its icon), and in the
/// narrowest box the / button (typing a / opens its menu too).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComposerFit {
    pub ring: bool,
    pub mode_label: bool,
    pub qp_label: bool,
    pub model_label: bool,
    pub slash: bool,
}

impl ComposerFit {
    /// The box's padding and border, +, mic, send and the gaps between.
    const FIXED: f32 = 2. * SPACE_SM + 2. + 3. * SEND_SIZE + 8. * ROW_GAP;
    /// The / button.
    const SLASH: f32 = SEND_SIZE;
    /// The QP button with only its mark, and what words add around them.
    const QP_MARK: f32 = super::qp::MARK_ONLY + ROW_GAP;
    const QP_WORDS: f32 = super::qp::WORDS;
    /// The context ring with its margins.
    const RING: f32 = 16. + 12.;
    /// A chip with only its icon and chevron (padding, icon, gap, chevron).
    const MODE_ICON: f32 = 16. + 13. + 5. + 12.;
    const MODEL_ICON: f32 = 16. + 14. + 5. + 12.;
    /// One character of a chip's 13 px label, generously.
    const CHAR: f32 = 7.5;

    /// For a box `width` wide (0 before it was first measured: everything)
    /// with labels of so many characters.
    pub fn new(width: f32, mode_chars: usize, qp_chars: usize, model_chars: usize) -> Self {
        let full =
            Self { ring: true, mode_label: true, qp_label: true, model_label: true, slash: true };
        if width <= 0. {
            return full;
        }
        let label = |chars: usize| if chars == 0 { 0. } else { 5. + chars as f32 * Self::CHAR };
        let need = |fit: Self| {
            Self::FIXED
                + if fit.ring { Self::RING } else { 0. }
                + if fit.slash { Self::SLASH } else { 0. }
                + Self::MODE_ICON
                + if fit.mode_label { label(mode_chars) } else { 0. }
                + Self::QP_MARK
                + if fit.qp_label {
                    Self::QP_WORDS + (qp_chars as f32 * Self::CHAR).max(20.)
                } else {
                    0.
                }
                + Self::MODEL_ICON
                + if fit.model_label { label(model_chars) } else { 0. }
        };
        let no_ring = Self { ring: false, ..full };
        let no_mode = Self { mode_label: false, ..no_ring };
        let no_words = Self { qp_label: false, ..no_mode };
        let icons = Self { model_label: false, ..no_words };
        [full, no_ring, no_mode, no_words, icons]
            .into_iter()
            .find(|fit| need(*fit) <= width)
            .unwrap_or(Self { slash: false, ..icons })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_and_the_branch_share_their_line() {
        assert_eq!(share_line(f32::INFINITY, 80., 120.), Some((80., 120.)));
        assert_eq!(share_line(200., 80., 120.), Some((80., 120.)), "both whole");
        assert_eq!(share_line(180., 80., 120.), Some((80., 100.)), "the longer one gives way");
        assert_eq!(share_line(180., 120., 80.), Some((100., 80.)));
        assert_eq!(share_line(180., 200., 160.), Some((90., 90.)), "both long: half each");
        assert_eq!(share_line(40., 80., 120.), None, "no room for a branch");
        assert_eq!(share_line(200., 80., 14.), Some((80., 14.)), "a short name needs less");
    }

    #[test]
    fn the_composer_row_collapses_in_order() {
        // "Auto" (4), "QP" (2) and "Small" (5): full from about 400 px.
        let fit = |w| ComposerFit::new(w, 4, 2, 5);
        let full = ComposerFit {
            ring: true,
            mode_label: true,
            qp_label: true,
            model_label: true,
            slash: true,
        };
        assert_eq!(fit(0.), full, "not measured yet");
        assert_eq!(fit(600.), full);
        assert_eq!(fit(402.), full);
        // The ring goes first.
        let mut left = ComposerFit { ring: false, ..full };
        assert_eq!(fit(395.), left);
        // Then the mode's word, the quality pass's, the model's name.
        left.mode_label = false;
        assert_eq!(fit(350.), left);
        left.qp_label = false;
        assert_eq!(fit(320.), left);
        left.model_label = false;
        assert_eq!(fit(290.), left);
        // The / button last: the QP button's mark is always there.
        left.slash = false;
        assert_eq!(fit(255.), left);
        assert_eq!(fit(120.), left);
        // Longer words give way sooner.
        assert!(!ComposerFit::new(402., 4, 2, 15).ring);
        assert!(!ComposerFit::new(402., 4, 5, 5).ring);
    }

    #[test]
    fn the_home_screen_shrinks_in_small_panels() {
        let big = HomeFit::new(900., 700.);
        assert!(!big.small && big.machine && big.title == 22.);
        assert!(HomeFit::new(340., 390.).small);
        assert_eq!(HomeFit::new(340., 390.).title, 18.);
        assert_eq!(HomeFit::new(300., 390.).title, 16.);
        assert!(!HomeFit::new(500., 300.).machine);
        assert_eq!(HomeFit::new(0., 0.), HomeFit::new(-1., 5.));
    }
}
