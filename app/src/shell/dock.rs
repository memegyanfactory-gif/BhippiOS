//! The dock: Home, Mission Control, one icon per project.

use bhippi_protocol::ChatStatus;
use gpui::{Context, FontWeight, Rgba, SharedString, div, prelude::*, px, rgba};

use super::{Shell, glass};

/// Calm tile colours, picked per project from its name so they stay stable.
const TILES: [u32; 8] =
    [0x5b8def, 0x47b39c, 0xe0915a, 0xb07cd8, 0xd8687a, 0x6aa9c8, 0x9aa35a, 0xc79a4b];

impl Shell {
    pub(super) fn render_dock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.workspace.read(cx);
        let projects: Vec<(String, String, bool, bool)> = workspace
            .projects()
            .iter()
            .map(|p| {
                let chats = workspace.chats().iter().filter(|c| c.project_id == p.id);
                let (mut busy, mut waiting) = (false, false);
                for chat in chats {
                    busy |= matches!(chat.status, ChatStatus::Running | ChatStatus::Queued);
                    waiting |= chat.status == ChatStatus::Waiting;
                }
                (p.id.clone(), p.name.clone(), busy, waiting)
            })
            .collect();

        let mut dock = div()
            .flex()
            .items_end()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(px(20.))
            .bg(glass::card())
            .border_1()
            .border_color(glass::edge())
            .shadow_lg()
            .child(
                tile("dock-home", "⌂", rgba(0x3a3a40ff), "Desktop", false, false)
                    .on_click(cx.listener(|this, _, _, cx| this.close_window(cx))),
            )
            .child(
                tile("dock-mission", "▦", rgba(0x3a3a40ff), "Mission Control", false, false)
                    .on_click(cx.listener(|this, _, _, cx| this.open_mission_control(cx))),
            )
            .child(
                tile("dock-settings", "⚙", rgba(0x3a3a40ff), "Settings", false, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_settings(super::settings::Section::General, cx)
                    }),
                ),
            );

        if !projects.is_empty() {
            dock = dock.child(div().w(px(1.)).h(px(36.)).mb(px(6.)).bg(glass::edge()));
        }
        for (id, name, busy, waiting) in projects {
            let initial =
                name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let colour = rgba((TILES[stable_index(&name)] << 8) | 0xff);
            dock = dock.child(
                tile(
                    SharedString::from(format!("dock-{id}")),
                    initial,
                    colour,
                    name,
                    busy,
                    waiting,
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.open_project(&id, window, cx)),
                ),
            );
        }

        div().absolute().bottom(px(14.)).left_0().right_0().flex().justify_center().child(dock)
    }
}

fn stable_index(name: &str) -> usize {
    name.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)) % TILES.len()
}

/// An app icon: a rounded tile with a glyph, a dot under it while busy,
/// and an amber badge when a chat is waiting for the user.
fn tile(
    id: impl Into<SharedString>,
    glyph: impl Into<SharedString>,
    colour: Rgba,
    label: impl Into<SharedString>,
    busy: bool,
    waiting: bool,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    div()
        .id(id.clone())
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(46.))
                .rounded(px(12.))
                .bg(colour)
                .border_1()
                .border_color(rgba(0xffffff2e))
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(0xffffffff))
                .hover(|s| s.mt(px(-6.)))
                .child(glyph.into())
                .when(waiting, |t| {
                    t.child(
                        div()
                            .absolute()
                            .top(px(-3.))
                            .right(px(-3.))
                            .size(px(12.))
                            .rounded_full()
                            .bg(rgba(0xffb340ff))
                            .border_2()
                            .border_color(rgba(0x16161aff)),
                    )
                }),
        )
        .child(div().size(px(4.)).rounded_full().bg(if busy {
            glass::text()
        } else {
            rgba(0x00000000)
        }))
        .tooltip(move |window, cx| {
            let _ = window;
            cx.new(|_| Tip(label.clone())).into()
        })
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .bg(rgba(0x1c1c20f2))
            .border_1()
            .border_color(glass::edge())
            .text_size(px(12.))
            .text_color(glass::text())
            .child(self.0.clone())
    }
}
