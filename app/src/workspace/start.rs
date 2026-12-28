//! The first-run start screen and the empty working surface (UI fixes plan
//! U9.2–U9.4).
//!
//! - No project yet: the centre is a start screen. The folder (it opens
//!   when you point at it), one headline, Open a folder next to New
//!   project, and three quiet tiles: Try a sample, Ask the Orchestrator,
//!   Take the tour. The sidebar says the same in a few words and leaves the
//!   lead to the centre.
//! - A project but every panel closed: New chat, and a pill of the tools
//!   that open beside it.

use bhippi_ui::ChatRequest;
use bhippi_ui::folder_art;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit;
use bhippi_ui::theme::{
    BUTTON_H, ICON_SM, RADIUS_LG, RADIUS_SM, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL,
    SPACE_XS, TEXT_CAPS, TEXT_DISPLAY, TEXT_HEADING, TEXT_META, TEXT_UI, Theme, mix,
};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, SharedString, Stateful, Window, div, prelude::*,
    px,
};

use super::{PaneTab, Workspace, WorkspaceEvent};

/// The start screen's folder.
const HERO_FOLDER: f32 = 148.;
/// The folder over "Nothing open".
const LAUNCHER_FOLDER: f32 = 96.;
/// The sidebar's folder.
const SIDEBAR_FOLDER: f32 = 56.;
/// Widest the start screen's column grows.
const START_W: f32 = 560.;
/// Height of the start screen's two main buttons.
const MAIN_BUTTON_H: f32 = 38.;

/// The tools "Nothing open" offers, in the top bar's words.
pub const LAUNCHER_TOOLS: [(PaneTab, Icon, &str); 5] = [
    (PaneTab::Files, Icon::Code, "Editor (files and the 3D viewer)"),
    (PaneTab::Terminal, Icon::Terminal, "Terminal"),
    (PaneTab::Browser, Icon::Globe, "Browser"),
    (PaneTab::Diff, Icon::Branch, "Git changes"),
    (PaneTab::Mission, Icon::Grid, "Mission Control"),
];

/// What the start screen asks the shell for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartAction {
    /// A small starter project in the Projects folder.
    TrySample,
    /// The intro tour.
    Tour,
}

/// The smoke run's `first-run-open`: the folder shown open.
fn forced_open() -> Option<f32> {
    crate::smoke::showing("first-run-open").then_some(1.)
}

/// A filled button in the text colour (the app's main action), `height` tall.
pub fn primary_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    label: impl Into<SharedString>,
    height: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = mix(theme.text, theme.text_muted, 0.25);
    let button = div()
        .id(gpui::ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(SPACE_SM))
        .h(px(height))
        .px(px(SPACE_XL))
        .rounded(px(RADIUS_SM + 2.))
        .bg(theme.text)
        .text_color(theme.bg)
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::SEMIBOLD)
        .shadow_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(glyph).size(px(ICON_SM)).text_color(theme.bg))
        .child(label.into());
    bhippi_ui::focus::tab_stop(button, theme.focus_ring)
}

use gpui::Div;

/// The same with the icon after the label ("Next →").
pub fn primary_button_trailing(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    glyph: Icon,
    height: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = mix(theme.text, theme.text_muted, 0.25);
    let button = div()
        .id(gpui::ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(SPACE_SM))
        .h(px(height))
        .pl(px(SPACE_XL))
        .pr(px(SPACE_LG))
        .rounded(px(RADIUS_SM + 2.))
        .bg(theme.text)
        .text_color(theme.bg)
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::SEMIBOLD)
        .shadow_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
        .child(icon(glyph).size(px(ICON_SM)).text_color(theme.bg));
    bhippi_ui::focus::tab_stop(button, theme.focus_ring)
}

/// A key cap ("Ctrl", "K").
pub fn keycap(text: &'static str, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.))
        .px(px(SPACE_XS + 1.))
        .rounded(px(SPACE_XS))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_raised)
        .text_size(px(TEXT_CAPS))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(text)
}

/// A muted label and its keys: "Search everything  Ctrl K".
pub fn shortcut_hint(label: &'static str, keys: &[&'static str], theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .child(
            div()
                .mr(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(label),
        )
        .children(keys.iter().map(|k| keycap(k, theme)))
}

/// One quiet tile of the start screen: an icon in a small square, a title
/// and a muted line.
fn start_tile(
    id: &'static str,
    glyph: Icon,
    title: &'static str,
    detail: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    let (hover_bg, hover_text) = (theme.bg_hover, theme.text);
    let tile = div()
        .id(id)
        .group(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(SPACE_SM))
        .p(px(SPACE_LG))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_raised)
                .child(
                    icon(glyph)
                        .size(px(ICON_SM))
                        .text_color(theme.text_muted)
                        .group_hover(id, move |s| s.text_color(hover_text)),
                ),
        )
        .child(
            div()
                .mt(px(SPACE_2XS))
                .text_size(px(TEXT_UI))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .truncate()
                .child(title),
        )
        .child(
            div()
                // Two lines, fixed: a wrapped line in a flex row is
                // otherwise measured as one and drawn over the title.
                .h(px(32.))
                .overflow_hidden()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .line_height(px(16.))
                .child(detail),
        );
    bhippi_ui::focus::tab_stop(tile, theme.focus_ring)
}

/// A hairline between tiles.
fn tile_divider(theme: &Theme) -> Div {
    div().flex_none().w(px(1.)).my(px(SPACE_LG)).bg(theme.border)
}

impl Workspace {
    /// The centre with no project yet: the start screen.
    pub(super) fn render_start(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = div()
            .id("start-folder")
            .cursor_pointer()
            .tooltip(kit::tooltip("Open a folder"))
            .child(folder_art::folder(
                "start-folder-art",
                HERO_FOLDER,
                forced_open(),
                theme,
                window,
                cx,
            ))
            .on_click(cx.listener(|this, _, window, cx| this.prompt_add_project(window, cx)));

        let open =
            primary_button("start-open", Icon::FolderOpen, "Open a folder", MAIN_BUTTON_H, theme)
                .tooltip(kit::tooltip("Add a folder you already have as a project"))
                .on_click(cx.listener(|this, _, window, cx| this.prompt_add_project(window, cx)));
        let new_project =
            kit::outline_button("start-new", Some(Icon::FolderPlus), "New project", theme)
                .h(px(MAIN_BUTTON_H))
                .tooltip(kit::tooltip("Make a new folder in your Projects folder, set up with git"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::NewProject)));

        let tiles = kit::card(theme)
            .flex_row()
            .w_full()
            .overflow_hidden()
            .bg(theme.bg_raised)
            .child(
                start_tile(
                    "start-sample",
                    Icon::Sparkles,
                    "Try a sample",
                    "A small starter project to play with.",
                    theme,
                )
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(WorkspaceEvent::Start(StartAction::TrySample));
                })),
            )
            .child(tile_divider(theme))
            .child(
                start_tile(
                    "start-orchestrator",
                    Icon::Message,
                    "Just ask",
                    "Chat with the Orchestrator, no project needed.",
                    theme,
                )
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(WorkspaceEvent::ChatRequest(ChatRequest::Orchestrator));
                })),
            )
            .child(tile_divider(theme))
            .child(
                start_tile(
                    "start-tour",
                    Icon::Compass,
                    "Take the tour",
                    "Six short steps round the app.",
                    theme,
                )
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(WorkspaceEvent::Start(StartAction::Tour));
                })),
            );

        let column = div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .max_w(px(START_W))
            .child(folder)
            .child(
                div()
                    .mt(px(SPACE_XL + SPACE_SM))
                    .text_size(px(TEXT_DISPLAY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .text_center()
                    .child("Start with a project"),
            )
            .child(
                div()
                    .mt(px(SPACE_MD))
                    .max_w(px(380.))
                    .text_size(px(TEXT_UI))
                    .line_height(px(20.))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child("A project is a folder your agents work in. Pick one you have, or make a new one."),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(SPACE_MD))
                    .mt(px(SPACE_XL + SPACE_MD))
                    .child(open)
                    .child(new_project),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .w_full()
                    .mt(px(SPACE_XL * 2.5))
                    .mb(px(SPACE_MD))
                    .child(div().flex_1().h(px(1.)).bg(theme.border))
                    .child(
                        div()
                            .text_size(px(TEXT_CAPS))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_faint)
                            .child("OR"),
                    )
                    .child(div().flex_1().h(px(1.)).bg(theme.border)),
            )
            .child(tiles)
            .child(
                div()
                    .mt(px(SPACE_XL + SPACE_SM))
                    .child(shortcut_hint("Find anything", &["Ctrl", "K"], theme)),
            );

        div()
            .id("start-screen")
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .overflow_y_scroll()
            .px(px(SPACE_XL * 2.))
            .py(px(SPACE_XL))
            .child(column)
            .into_any_element()
    }

    /// The centre with a project but every panel closed.
    pub(super) fn render_launcher(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let project = self
            .panel_project_id()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .map(|p| SharedString::from(p.name.clone()));
        let tools = LAUNCHER_TOOLS.into_iter().fold(
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .p(px(SPACE_XS))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme.border)
                .bg(theme.bg_raised),
            |pill, (tab, glyph, label)| {
                pill.child(
                    kit::icon_button(format!("launch-{}", tab_key(tab)), glyph, false, theme)
                        .tooltip(kit::tooltip(label))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.show_panel(tab, window, cx);
                        })),
                )
            },
        );
        let new_chat =
            primary_button("launch-new-chat", Icon::Plus, "New chat", BUTTON_H + 4., theme)
                .tooltip(kit::tooltip("Start a chat in this project"))
                .on_click(cx.listener(|this, _, window, cx| this.new_chat_here(window, cx)));

        div()
            .id("launcher")
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .overflow_y_scroll()
            .p(px(SPACE_XL))
            .child(folder_art::folder(
                "launcher-folder-art",
                LAUNCHER_FOLDER,
                forced_open(),
                theme,
                window,
                cx,
            ))
            .child(
                div()
                    .mt(px(SPACE_LG + SPACE_XS))
                    .text_size(px(TEXT_HEADING + 4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .text_center()
                    .child("Nothing open"),
            )
            .child(
                div()
                    .mt(px(SPACE_SM))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child(match project {
                        Some(name) => format!("Start a chat in {name}, or open a tool beside it."),
                        None => "Start a chat, or open a tool beside it.".to_string(),
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .items_center()
                    .gap(px(SPACE_LG))
                    .mt(px(SPACE_XL + SPACE_XS))
                    .child(new_chat)
                    .child(tools),
            )
            .into_any_element()
    }

    /// The sidebar's panel with no project yet: a few quiet words. The
    /// centre's start screen and the nav's Add project lead.
    pub(super) fn render_sidebar_start(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .px(px(SPACE_LG))
            .pb(px(SPACE_XL * 2.))
            .child(folder_art::folder(
                "sidebar-folder-art",
                SIDEBAR_FOLDER,
                None,
                theme,
                window,
                cx,
            ))
            .child(
                div()
                    .mt(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child("No projects yet"),
            )
            .child(
                div()
                    .mt(px(SPACE_2XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .text_center()
                    .child("Your projects show up here."),
            )
            .into_any_element()
    }
}

/// A stable id part for a tool.
fn tab_key(tab: PaneTab) -> &'static str {
    match tab {
        PaneTab::Files => "files",
        PaneTab::Terminal => "terminal",
        PaneTab::Browser => "browser",
        PaneTab::Diff => "git",
        PaneTab::Mission => "mission",
        PaneTab::Session => "session",
        PaneTab::Tasks => "tasks",
        PaneTab::Usage => "usage",
        PaneTab::Mobile => "mobile",
        PaneTab::Game => "game",
        PaneTab::Video => "video",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_offers_each_tool_once_with_a_tooltip() {
        let mut seen = std::collections::HashSet::new();
        for (tab, _, label) in LAUNCHER_TOOLS {
            assert!(seen.insert(tab_key(tab)), "{tab:?} twice");
            assert!(!label.is_empty());
        }
        assert_eq!(seen.len(), LAUNCHER_TOOLS.len());
    }
}
