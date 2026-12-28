//! The dense grid (the owner's mix, `docs/ui-mix-plan.md` M2.3 and M2.4).
//!
//! With more chats on screen than fit as conversations, every chat becomes
//! a small tile: its provider and name, its project, the last thing the
//! agent said and how it stands. A chat that waits for an answer carries
//! the answer buttons on its tile. One message box, for the chat in focus,
//! runs under the grid. A click focuses a tile, a double click opens the
//! chat over the whole surface.

use bhippi_protocol::{AgentEvent, ChatStatus, Question, QuestionOption};
use bhippi_ui::chat_view::dense::{TileAsk, TileChoice, TileState};
use bhippi_ui::chat_view::quiet::quiet_words;
use bhippi_ui::chat_view::{COLUMN_WIDTH, chat_mark};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::status::{self, Dot};
use bhippi_ui::theme::{
    ICON_XS, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_META, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, AnyView, Context, FontWeight, MouseButton, SharedString, Window, canvas, div,
    prelude::*, px,
};

use super::panel_layout as pl;
use super::{PanelKey, Workspace};

/// The smallest a dense tile gets before the grid scrolls.
pub(super) const DENSE_MIN_W: f32 = 220.;
pub(super) const DENSE_MIN_H: f32 = 132.;

// Small tiles are smaller than conversation tiles, or the grid would never show.
const _: () = assert!(DENSE_MIN_W < pl::FIT_MIN_W && DENSE_MIN_H < pl::FIT_MIN_H);

/// Height of a tile's answer buttons.
const ANSWER_H: f32 = 22.;

/// The chat menu's key for a tile (a row in the tree uses the chat's id, so
/// the same chat never shows two menus).
pub(super) fn tile_menu_key(chat_id: &str) -> String {
    format!("tile:{chat_id}")
}

impl Workspace {
    /// More chats are on screen than fit as conversations: they show as
    /// small tiles over one shared message box.
    pub(super) fn dense_shown(&self) -> bool {
        let full_focus =
            !self.panels.auto_fit && self.panels.arrangement == pl::Arrangement::FullFocus;
        if full_focus || !self.multi_chat() || self.filled().is_some() || self.panes.len() < 2 {
            return false;
        }
        let (w, h) = self.panels.settled;
        // The surface as it is without the shared box, so showing the box
        // does not change the answer.
        let h = h + self.panels.shared_box_h.get();
        pl::fit_grid(self.panel_keys().len(), w, h).is_some_and(|fit| fit.scrolls())
    }

    /// Brings a chat on screen into focus (a click on its tile).
    pub(super) fn activate_pane(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.panels.focus = None;
        if let Some(ix) = self.panes.iter().position(|p| p.chat_id == chat_id)
            && ix != self.focused
        {
            if self.panel_project.is_none() {
                self.panel_project = self.panel_project_id();
            }
            self.focused = ix;
            self.note_visit();
            self.refresh_pane_headers(cx);
            // The Files and Diff panes follow the chat now in front.
            self.refresh_changes(cx);
        }
        // A click into a pane: the project panel shows its project.
        self.panel_follows_focus(cx);
    }

    /// Opens a chat over the whole surface (a double click on its tile, or
    /// a question too long for buttons).
    fn open_tile(&mut self, uid: u64, chat_id: &str, cx: &mut Context<Self>) {
        self.activate_pane(chat_id, cx);
        self.set_filled(Some(PanelKey::Chat(uid)), cx);
    }

    /// A chat as a small tile.
    pub(super) fn render_dense_tile(
        &self,
        uid: u64,
        focused: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pane) = self.panes.iter().find(|p| p.uid == uid) else {
            return div().into_any_element();
        };
        let Some(chat) = self.chats.iter().find(|c| c.id == pane.chat_id) else {
            return div().into_any_element();
        };
        let state: TileState = pane.view.read(cx).tile_state();
        let chat_id = chat.id.clone();
        let group: SharedString = format!("dense-tile-{uid}").into();
        let dot = self.chat_dot(chat);
        let project = self
            .projects
            .iter()
            .find(|p| p.id == chat.project_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let agent = self.agent_name(&chat.agent_id);
        let menu_open = self.chat_menu.as_deref() == Some(tile_menu_key(&chat_id).as_str());

        // Top: provider, name, the "…" menu.
        let menu_id = chat_id.clone();
        let more = div()
            .relative()
            .flex_none()
            .child(
                kit::icon_button_sm(format!("tile-more-{uid}"), Icon::Ellipsis, theme)
                    .size(px(20.))
                    .tooltip(kit::tooltip("Chat menu: rename, keep on top, archive…"))
                    .when(!menu_open, |b| b.invisible().group_hover(group.clone(), |s| s.visible()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let key = tile_menu_key(&menu_id);
                        this.chat_menu =
                            (this.chat_menu.as_deref() != Some(key.as_str())).then_some(key);
                        cx.notify();
                    })),
            )
            .when(menu_open, |more| more.child(self.render_chat_menu(chat, theme, cx)));
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_MD))
            .min_w_0()
            .child(chat_mark(&chat.agent_id, chat.model.as_deref(), 16., theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(chat.display_name().to_string()),
            )
            .child(more);
        // In a row of its own so the text is cut to the tile's width.
        let place = div().flex().flex_none().min_w_0().child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(if project.is_empty() { agent } else { format!("{project} · {agent}") }),
        );

        // Middle: what it waits for, else the last thing said.
        let last = self.activity.get(&chat.id).and_then(|a| a.last_line.clone());
        let middle = match &state.ask {
            Some(ask) => self.render_tile_ask(uid, &chat_id, ask, theme, cx),
            None => div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .line_clamp(3)
                .child(last.unwrap_or_else(|| {
                    if state.empty { "Nothing said yet".into() } else { String::new() }
                }))
                .into_any_element(),
        };

        // Foot: how it stands, and when it last did something.
        // A chat with a question open waits, whatever its last status said.
        let status = if state.ask.is_some() { ChatStatus::Waiting } else { chat.status };
        let dot = if state.ask.is_some() { Dot::Waiting } else { dot };
        let (_, words) = quiet_words(status, state.empty);
        let strong = matches!(dot, Dot::Waiting | Dot::Failed);
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .min_w_0()
            .text_size(px(TEXT_META))
            .when(dot.color(theme).is_some(), |foot| {
                foot.child(status::dot(dot, 6., false, theme, window, cx))
            })
            .child(
                div()
                    .flex_none()
                    .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if strong {
                        dot.color(theme).unwrap_or(theme.text_muted)
                    } else {
                        theme.text_muted
                    })
                    .child(words),
            )
            .child(div().flex_1())
            .children(state.when.clone().map(|when| {
                div().flex_none().min_w_0().truncate().text_color(theme.text_faint).child(when)
            }));

        let (click_id, context_id) = (chat_id.clone(), chat_id.clone());
        div()
            .id(("dense-tile", uid as usize))
            .group(group)
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .gap(px(SPACE_XS))
            .px(px(SPACE_LG))
            .pt(px(SPACE_MD + 2.))
            .pb(px(SPACE_MD + 2.))
            .cursor_pointer()
            .when(!focused, |tile| {
                let hover = theme.bg_hover;
                tile.hover(move |s| s.bg(hover))
            })
            // Right-click: the chat's menu.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.chat_menu = Some(tile_menu_key(&context_id));
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.chat_menu = None;
                if event.click_count() >= 2 {
                    this.open_tile(uid, &click_id, cx);
                } else {
                    this.activate_pane(&click_id, cx);
                }
                cx.notify();
            }))
            .child(top)
            .child(place)
            .child(div().flex_none().h(px(SPACE_XS)))
            .child(middle)
            .child(foot)
            .into_any_element()
    }

    /// "Needs you: …" with the answer buttons.
    fn render_tile_ask(
        &self,
        uid: u64,
        chat_id: &str,
        ask: &TileAsk,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let button = |id: SharedString, glyph: Option<Icon>, label: SharedString, lit: bool| {
            let (hover, border) = (theme.bg_hover, theme.border);
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(SPACE_XS))
                .h(px(ANSWER_H))
                .max_w(px(160.))
                .px(px(SPACE_MD))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(border)
                .bg(if lit { theme.bg_active } else { theme.bg_raised })
                .text_size(px(TEXT_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if lit { theme.text } else { theme.text_muted })
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .children(glyph.map(|glyph| {
                    icon(glyph).flex_none().size(px(ICON_XS)).text_color(if lit {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                }))
                .child(div().min_w_0().truncate().child(label))
        };
        let mut answers = div().flex().flex_none().flex_wrap().gap(px(SPACE_SM)).overflow_hidden();
        if ask.choices.is_empty() {
            // More than a button can answer: the chat itself.
            let open_id = chat_id.to_string();
            answers = answers.child(
                button(
                    format!("tile-open-{uid}").into(),
                    Some(Icon::ExternalLink),
                    "Open to answer".into(),
                    true,
                )
                .tooltip(kit::tooltip("Open this chat and answer there"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_tile(uid, &open_id, cx);
                    cx.notify();
                })),
            );
        }
        for (ix, choice) in ask.choices.iter().enumerate() {
            let glyph = match choice {
                TileChoice::Approve { .. } if choice.is_deny() => Some(Icon::Close),
                TileChoice::Approve { .. } => Some(Icon::Check),
                TileChoice::Pick { .. } => None,
            };
            let (answer_id, choice, label) = (chat_id.to_string(), choice.clone(), choice.label());
            answers = answers.child(
                button(format!("tile-answer-{uid}-{ix}").into(), glyph, label.clone(), ix == 0)
                    .tooltip(kit::tooltip(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(view) = this.chat_view(&answer_id).cloned() {
                            view.update(cx, |view, cx| view.answer_from_tile(&choice, cx));
                        }
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(SPACE_SM))
            .overflow_hidden()
            .child(
                div().flex_none().text_size(px(TEXT_UI)).line_clamp(2).child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.warn)
                        .child(format!("Needs you: {}", ask.words)),
                ),
            )
            .child(answers)
            .into_any_element()
    }

    /// The one message box under the dense grid: the chat in focus, as its
    /// composer alone, under a line that says which chat it writes to.
    pub(super) fn render_shared_box(&self, theme: &Theme) -> AnyElement {
        let height = self.panels.shared_box_h.clone();
        let measure = canvas(
            move |bounds, window, _| {
                let now = f32::from(bounds.size.height).round();
                if height.replace(now) != now {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let Some(pane) = self.panes.get(self.focused) else {
            self.panels.shared_box_h.set(0.);
            return div().into_any_element();
        };
        let chat = self.chats.iter().find(|c| c.id == pane.chat_id);
        let name = chat.map(|c| c.display_name().to_string()).unwrap_or_default();
        let agent_id = chat.map(|c| c.agent_id.clone()).unwrap_or_default();
        let model = chat.and_then(|c| c.model.clone());
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w_full()
            .pt(px(SPACE_MD))
            .child(measure)
            .child(
                div().flex().justify_center().w_full().px(px(SPACE_XL + SPACE_MD)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .w_full()
                        .max_w(px(COLUMN_WIDTH))
                        .pb(px(SPACE_XS))
                        .text_size(px(TEXT_META))
                        .text_color(theme.text_faint)
                        .child("Writing to")
                        .when(!agent_id.is_empty(), |line| {
                            line.child(chat_mark(&agent_id, model.as_deref(), 14., theme))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_muted)
                                .child(name),
                        ),
                ),
            )
            .child(AnyView::from(pane.view.clone()))
            .into_any_element()
    }

    /// A chat opened over the whole surface while others are on screen:
    /// the way back to all of them, at the top of the surface.
    pub(super) fn render_back_to_chats(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let filled_chat = matches!(self.filled(), Some(PanelKey::Chat(_)));
        if !filled_chat || self.panes.len() < 2 {
            return None;
        }
        let hover = theme.bg_hover;
        let pill = div()
            .id("back-to-chats")
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(26.))
            .px(px(SPACE_LG))
            .rounded_full()
            .bg(theme.bg_raised)
            .border_1()
            .border_color(theme.border)
            .text_size(px(TEXT_META))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(kit::tooltip("Back to all chats (Ctrl+Space)"))
            .child(icon(Icon::Grid).flex_none().size(px(ICON_XS)).text_color(theme.text_muted))
            .child(format!("All {} chats", self.panes.len()))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.set_filled(None, cx);
            }));
        Some(
            div()
                .absolute()
                .top(px(SPACE_MD + 1.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }

    /// Smoke screens (`mix-twelve`, `mix-dense-ask`): every tile says what
    /// its chat last did; with `asks`, one asks to run a command and one
    /// asks a question with three options.
    pub fn demo_dense(&mut self, asks: bool, cx: &mut Context<Self>) {
        let lines = [
            "Moved the date parsing into its own module and added tests for leap years.",
            "The build passes. 3 files changed, 42 lines added.",
            "Reading src/parser.rs",
            "Renamed the helper and updated its four callers.",
        ];
        for (ix, pane) in self.panes.iter().enumerate() {
            self.activity.entry(pane.chat_id.clone()).or_default().last_line =
                Some(lines[ix % lines.len()].to_string());
        }
        if asks {
            self.demo_dense_asks(cx);
        }
        // The demo projects have no commits; the notice about that (it
        // arrives a moment later) is not what this screen shows.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            let _ = this.update(cx, |this, cx| {
                this.error = None;
                cx.notify();
            });
        })
        .detach();
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    fn demo_dense_asks(&mut self, cx: &mut Context<Self>) {
        let asks = [
            AgentEvent::ApprovalRequest {
                approval_id: "demo-approval".into(),
                tool_call_id: None,
                kind: bhippi_protocol::ToolKind::Bash,
                title: "cargo test --workspace".into(),
                detail: None,
            },
            AgentEvent::Question {
                question_id: "demo-question".into(),
                tool_call_id: None,
                questions: vec![Question {
                    id: "dates".into(),
                    header: "Library".into(),
                    question: "Which library should parse the dates?".into(),
                    options: ["chrono", "time", "jiff"]
                        .into_iter()
                        .map(|label| QuestionOption {
                            label: label.into(),
                            description: String::new(),
                        })
                        .collect(),
                    multi_select: false,
                    allow_other: false,
                }],
            },
        ];
        let panes: Vec<_> =
            self.panes.iter().skip(1).map(|p| (p.chat_id.clone(), p.view.clone())).collect();
        for ((chat_id, view), ask) in panes.into_iter().step_by(3).zip(asks) {
            let said = AgentEvent::MessageDone {
                message_id: "demo-said".into(),
                text: "I looked at the failing parser and have a fix ready.".into(),
            };
            view.update(cx, |view, cx| view.load(vec![said, ask], cx));
            if let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) {
                chat.status = ChatStatus::Waiting;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_and_a_tree_row_never_share_a_menu() {
        assert_eq!(tile_menu_key("abc"), "tile:abc");
        assert_ne!(tile_menu_key("abc"), "abc");
    }
}
