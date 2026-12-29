//! The panel system. Every tool (Session, Tasks, Diff, Files, Terminal,
//! Browser, Usage, Mission Control) and every open chat is a panel; the
//! panels tile the working surface by the rules in [`super::panel_layout`]
//! (auto-fit by count, or a suggested layout), with hairline dividers that
//! drag and reset, an eased move whenever the set changes, a pop-out
//! window per tool, and the set remembered per project.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{
    DIVIDER_GRIP, ICON_SM, PANE_HEADER_H, PANEL_ANIM_MS, PANEL_HEADER_PAD, PANEL_MIN_H,
    PANEL_MIN_W, RADIUS, SPACE_SM, SPACE_XS, TEXT_UI, Theme,
};
use gpui::{
    AnyElement, AnyWindowHandle, AppContext as _, Context, CursorStyle, DragMoveEvent, FontWeight,
    MouseButton, SharedString, Window, canvas, div, prelude::*, px, relative,
};

use super::panel_layout::{
    self as pl, Animator, Arrangement, Axis, Divider, EPS, Frame, Rect, SavedPanels, Sizes,
};
use super::terminal_pane::give_back_focus;
use super::{PaneTab, Workspace, WorkspaceEvent};
use bhippi_core::app_actions::{WindowAsk, WindowCall};
use bhippi_core::app_nav::NavTarget;

/// A panel an agent asks for waits so long at a time while the user types.
const HANDS_FULL: Duration = Duration::from_millis(600);

/// Setting holding a project's open panels and layout.
const PANELS_KEY: &str = "panels";
/// Setting holding a project's named panel sets.
const PANEL_SETS_KEY: &str = "panel_sets";

/// One panel in the layout.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PanelKey {
    /// A chat pane, by its pane's id (kept when another chat replaces it).
    Chat(u64),
    Tool(PaneTab),
}

/// The panel system's state.
pub(super) struct Panels {
    /// Open tool panels, in the order they were opened.
    pub tools: Vec<PaneTab>,
    /// The panel last clicked or opened (`None`: the focused chat).
    pub focus: Option<PanelKey>,
    /// The suggested layout chosen while auto-fit is off.
    pub arrangement: Arrangement,
    /// Tile by count (Organize › Auto-fit panels).
    pub auto_fit: bool,
    /// The right card column is wanted (shown while a chat is open).
    pub right: bool,
    /// Dragged divider positions, for `sizes_for`.
    pub sizes: Sizes,
    /// The panel set the sizes were dragged for; a new set starts even.
    sizes_for: Vec<PanelKey>,
    anim: Animator<PanelKey>,
    /// Take the next layout without moving (a divider drag).
    snap: bool,
    /// Tools in their own windows.
    pub popped: HashMap<PaneTab, AnyWindowHandle>,
    /// The working surface's size in px, as last laid out.
    surface: Rc<Cell<(f32, f32)>>,
    /// The size it will have when the sidebar has arrived where it is going
    /// (`settle_surface`): what the chats and tools are arranged for.
    pub settled: (f32, f32),
    /// The sidebar's width when the surface was last laid out (0: not drawn).
    pub side: Cell<f32>,
    /// Its top left corner in the window, in px.
    pub origin: Rc<Cell<(f32, f32)>>,
    /// The project whose panels are loaded.
    project: Option<String>,
    /// What was last written for it.
    saved_line: Option<String>,
    /// Icon and title of every panel drawn, for one fading out.
    meta: HashMap<PanelKey, (Icon, SharedString)>,
    /// The surface corners each panel touched when the chats were last
    /// told (they round their own).
    corners_for: Vec<(PanelKey, [bool; 4])>,
    /// The window is too narrow for the right column beside the chats:
    /// it steps aside until there is room again (the user's choice stays).
    pub right_squeezed: Cell<bool>,
    /// The right column's width when the surface was last laid out (0: not
    /// drawn).
    pub right_w: Cell<f32>,
    /// The right column shows, or is on its way in; `right_anim`: when it
    /// started to slide in or out, and how far open it was then.
    pub right_open: bool,
    pub right_anim: Option<(Instant, f32)>,
    /// Something else stood in the right column's place last frame (a file's
    /// side view, a panel over the whole window).
    pub right_replaced: bool,
    /// The user turned the column on while squeezed: it shows anyway.
    pub right_forced: Cell<bool>,
    /// How far the panels are scrolled down, in px, when there are more
    /// than fit on the surface (Multi-chat past its fit limit).
    pub scroll_y: Rc<Cell<f32>>,
    /// A panel to bring into view on the next frame (one just opened or
    /// focused while the panels scroll).
    pub reveal: Option<PanelKey>,
    /// Height of the shared message box under the dense grid as last laid
    /// out (0 while it is not shown).
    pub shared_box_h: Rc<Cell<f32>>,
}

impl Panels {
    /// The working surface's size in px, as last laid out.
    pub fn surface_size(&self) -> (f32, f32) {
        self.surface.get()
    }
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            tools: Vec::new(),
            focus: None,
            arrangement: Arrangement::ChatTools,
            auto_fit: true,
            right: true,
            sizes: Sizes::new(),
            sizes_for: Vec::new(),
            anim: Animator::new(Duration::from_millis(PANEL_ANIM_MS)),
            snap: false,
            popped: HashMap::new(),
            surface: Rc::new(Cell::new((0., 0.))),
            settled: (0., 0.),
            side: Cell::new(0.),
            origin: Rc::new(Cell::new((0., 0.))),
            project: None,
            saved_line: None,
            meta: HashMap::new(),
            corners_for: Vec::new(),
            right_squeezed: Cell::new(false),
            right_w: Cell::new(0.),
            right_open: false,
            right_anim: None,
            right_replaced: false,
            right_forced: Cell::new(false),
            scroll_y: Rc::new(Cell::new(0.)),
            reveal: None,
            shared_box_h: Rc::new(Cell::new(0.)),
        }
    }
}

/// Dragging the divider after child `index` of split `split`.
#[derive(Debug, Clone, Copy)]
pub struct DividerDrag {
    split: usize,
    index: usize,
}

/// What follows the mouse while dragging a divider: nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Workspace {
    // ------------------------------------------------------------ the set

    /// Every panel in the window, in layout order: the chats (the first is
    /// the main one), then the tools in the order they were opened.
    pub(super) fn panel_keys(&self) -> Vec<PanelKey> {
        let chats = self.panes.iter().map(|p| PanelKey::Chat(p.uid));
        let tools = self
            .panels
            .tools
            .iter()
            .filter(|t| !self.panels.popped.contains_key(t))
            .map(|t| PanelKey::Tool(*t));
        chats.chain(tools).collect()
    }

    /// The panel that has focus: the last clicked or opened one if still
    /// there, else the focused chat, else the first.
    pub(super) fn focused_panel(&self) -> Option<PanelKey> {
        let keys = self.panel_keys();
        let chat = self.panes.get(self.focused).map(|p| PanelKey::Chat(p.uid));
        self.panels
            .focus
            .clone()
            .filter(|k| keys.contains(k))
            .or(chat)
            .or_else(|| keys.first().cloned())
    }

    /// Open panels in the window (popped-out ones not counted).
    pub fn panel_count(&self) -> usize {
        self.panel_keys().len()
    }

    /// The suggested layout in use: auto-fit's choice for the count, or the
    /// chosen one.
    pub fn current_arrangement(&self) -> Arrangement {
        if self.panels.auto_fit {
            Arrangement::auto_for(self.panel_count())
        } else {
            self.panels.arrangement
        }
    }

    pub fn auto_fit(&self) -> bool {
        self.panels.auto_fit
    }

    /// Multi-chat's tiling for the panels on screen, aware of the
    /// surface's size (`None`: tiled by count or as arranged). Four and
    /// more panels tile to fit; past what fits at the minimum size, the
    /// panels keep that size and the surface scrolls.
    pub(super) fn panel_fit(&self) -> Option<pl::Fit> {
        let full_focus = !self.panels.auto_fit && self.panels.arrangement == Arrangement::FullFocus;
        if full_focus || !self.multi_chat() {
            return None;
        }
        let n = self.panel_keys().len();
        let (w, h) = self.panels.settled;
        // More than fit as conversations: small tiles, as many as fit.
        // The tools keep a column of their own beside the grid.
        if self.dense_shown() {
            let chats = self.panes.len();
            let w = if n > chats { w * (1. - pl::DENSE_TOOLS_SHARE) } else { w };
            return pl::fit_grid_min(
                chats,
                w,
                h,
                super::dense::DENSE_MIN_W,
                super::dense::DENSE_MIN_H,
            );
        }
        let fit = pl::fit_grid(n, w, h)?;
        // Up to three panels keep their own arrangements unless even they
        // do not fit; the user's own docking is kept while all fit.
        let arranged = n <= 3 || !self.panels.auto_fit || self.dock.tree.is_some();
        (fit.scrolls() || (!arranged && n >= 4)).then_some(fit)
    }

    /// How many surface heights the panels take (1: all in view).
    pub(super) fn surface_scale(&self) -> f32 {
        self.panel_fit().map_or(1., |f| f.scale())
    }

    /// Where every shown panel goes, and the dividers between them.
    pub(super) fn target_layout(&self) -> (Vec<(PanelKey, Rect)>, Vec<Divider>) {
        let mut keys = self.panel_keys();
        if let Some(key) = self.filled.as_ref().filter(|k| keys.contains(k)) {
            return (vec![(key.clone(), Rect::FULL)], Vec::new());
        }
        let full_focus = !self.panels.auto_fit && self.panels.arrangement == Arrangement::FullFocus;
        if full_focus {
            keys = self.focused_panel().into_iter().collect();
        }
        // Past what fits on the surface: rows to scroll; else the chats as
        // the user docked them (`dock.rs`), else tiled by count.
        let fitted = self.panel_fit().and_then(|f| {
            if self.dense_shown() {
                pl::tree_dense(&f.rows, keys.len().saturating_sub(self.panes.len()))
            } else {
                pl::tree_rows(&f.rows)
            }
        });
        let docked = if full_focus || fitted.is_some() { None } else { self.dock_node(&keys) };
        let Some(node) = fitted
            .or(docked)
            .or_else(|| pl::tree(keys.len(), self.panels.arrangement, self.panels.auto_fit))
        else {
            return (Vec::new(), Vec::new());
        };
        let (rects, dividers) = pl::layout(&node, keys.len(), &self.panels.sizes);
        (keys.into_iter().zip(rects).collect(), dividers)
    }

    /// A panel's place once settled, if it is shown.
    pub(super) fn panel_rect(&self, key: &PanelKey) -> Option<Rect> {
        self.target_layout().0.into_iter().find(|(k, _)| k == key).map(|(_, r)| r)
    }

    /// A tool panel's width in px (0 when not shown here).
    pub(super) fn tool_width(&self, tab: PaneTab) -> f32 {
        let (w, _) = self.panels.surface.get();
        self.panel_rect(&PanelKey::Tool(tab)).map_or(0., |r| r.w * w)
    }

    /// The open tool panels (in this window or their own).
    pub fn side_tabs(&self) -> &[PaneTab] {
        &self.panels.tools
    }

    /// `tab` is open (here or popped out): its top-bar toggle is lit.
    pub fn is_panel_open(&self, tab: PaneTab) -> bool {
        self.panels.tools.contains(&tab)
    }

    /// `tab` is drawn in this window now (open, not popped out, not hidden
    /// by Full focus).
    pub fn is_panel_visible(&self, tab: PaneTab) -> bool {
        self.panel_rect(&PanelKey::Tool(tab)).is_some()
    }

    /// A chat is on screen in this window.
    pub(super) fn is_chat_visible(&self, chat_id: &str) -> bool {
        self.panes
            .iter()
            .find(|p| p.chat_id == chat_id)
            .is_some_and(|p| self.panel_rect(&PanelKey::Chat(p.uid)).is_some())
    }

    /// Mission Control is the panel in focus (the sidebar lights its row
    /// instead of the chat's).
    pub(super) fn mission_focused(&self) -> bool {
        self.focused_panel() == Some(PanelKey::Tool(PaneTab::Mission))
    }

    /// Opens `tab` (or focuses it when open; a popped-out one's window is
    /// brought up).
    pub fn show_panel(&mut self, tab: PaneTab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panels.tools.contains(&tab) {
            self.panels.tools.push(tab);
            self.panel_chosen(tab, true);
            if tab == PaneTab::Video {
                self.bring_video(cx);
            }
        }
        self.panels.focus = Some(PanelKey::Tool(tab));
        // Another panel has the window to itself: it makes room.
        if self.filled.as_ref().is_some_and(|k| *k != PanelKey::Tool(tab)) {
            self.set_filled(None, cx);
        }
        if let Some(handle) = self.panels.popped.get(&tab) {
            handle.update(cx, |_, window, _| window.activate_window()).ok();
        }
        self.prepare_tool(tab, window, cx);
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// The top bar's toggle: opens `tab`, or closes it when it is on
    /// screen (one hidden by Full focus is brought forward instead).
    pub fn toggle_panel(&mut self, tab: PaneTab, window: &mut Window, cx: &mut Context<Self>) {
        let on_screen = self.is_panel_visible(tab) || self.panels.popped.contains_key(&tab);
        if self.is_panel_open(tab) && on_screen {
            self.close_panel(tab, cx);
        } else {
            self.show_panel(tab, window, cx);
        }
    }

    /// The user closes it.
    pub fn close_panel(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        if self.panels.tools.contains(&tab) {
            self.panel_chosen(tab, false);
        }
        self.shut_panel(tab, cx);
    }

    pub(super) fn shut_panel(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        self.leave_panel(tab, cx);
        self.panels.tools.retain(|t| *t != tab);
        if let Some(handle) = self.panels.popped.remove(&tab) {
            handle.update(cx, |_, window, _| window.remove_window()).ok();
        }
        if self.panels.focus == Some(PanelKey::Tool(tab)) {
            self.panels.focus = None;
        }
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// What runs in a panel rests when it goes.
    pub(super) fn leave_panel(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        if let Some(pane) = self.game.as_ref().filter(|_| tab == PaneTab::Game) {
            pane.update(cx, |pane, _| pane.closed());
        }
        if tab == PaneTab::Video {
            self.videos_closed(cx);
        }
    }

    /// Whatever a tool needs before it is drawn (terminals, the file tree,
    /// the changes).
    fn prepare_tool(&mut self, tab: PaneTab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            PaneTab::Terminal => self.ensure_terminals(window, cx),
            // (`refresh_changes` below lists the tree when the pane is open.)
            PaneTab::Files if !self.is_panel_open(PaneTab::Files) => self.refresh_browser(cx),
            PaneTab::Files => {}
            PaneTab::Mission => self.load_activity(cx),
            PaneTab::Usage => self.load_usage(cx),
            _ => {}
        }
        if !matches!(
            tab,
            PaneTab::Browser
                | PaneTab::Mission
                | PaneTab::Usage
                | PaneTab::Mobile
                | PaneTab::Game
                | PaneTab::Video
        ) {
            self.refresh_changes(cx);
        }
    }

    // ------------------------------------------------- what agents ask for

    /// A chat's `panel` or `terminal` call ([`bhippi_core::ChatHub::ask_window`]):
    /// done, then answered.
    pub(super) fn on_window_ask(
        &mut self,
        call: WindowCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Nobody waits for it any more.
        if call.left().is_zero() {
            return;
        }
        if !matches!(call.ask, WindowAsk::Panels | WindowAsk::Show { .. } | WindowAsk::Close { .. })
        {
            return self.on_terminal_ask(call, window, cx);
        }
        if call.ask == WindowAsk::Panels {
            return call.answer(Ok(self.panels_for_agent(&call.chat, cx).into()));
        }
        if let Some(away) = self.away_from(&call.chat) {
            return call.answer(Err(format!(
                "Nothing was changed: {away}. Tell them in your reply, or try again later."
            )));
        }
        // Nothing moves under the user's hands.
        if self.has_hands_full(cx) {
            if call.left() < HANDS_FULL * 3 {
                return call.answer(Err("Nothing was changed: the user is busy typing or \
                     dragging. Try again later."
                    .into()));
            }
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(HANDS_FULL).await;
                this.update_in(cx, |this, window, cx| this.on_window_ask(call, window, cx)).ok();
            })
            .detach();
            return;
        }
        let done = match call.ask.clone() {
            WindowAsk::Show { panel, at } => {
                self.show_for_agent(&call.chat, panel, at.as_deref(), window, cx)
            }
            WindowAsk::Close { panel } => self.close_for_agent(panel, cx),
            _ => return,
        };
        // After the shell has done its part (Settings).
        cx.defer(move |_| call.answer(done.map(Into::into)));
    }

    /// Why what this chat shows would not be seen: the user looks at another
    /// project. The Orchestrator belongs to none.
    pub(super) fn away_from(&self, chat: &str) -> Option<String> {
        let project = self.hub().chat(chat).ok()?.project_id;
        if !self.projects.iter().any(|p| p.id == project) {
            return None;
        }
        let Some(front) = self.focused_project_id() else {
            return Some("the user has no chat of this project in front".into());
        };
        let name = self.projects.iter().find(|p| p.id == front).map_or("", |p| p.name.as_str());
        (front != project).then(|| format!("the user is looking at another project, {name}"))
    }

    /// What lies over the panels now, to be said with an answer.
    fn covered_by(&self) -> &'static str {
        let view = self.hub().app_view();
        match view.screen.as_str() {
            "settings" => " Settings lies over it.",
            _ if view.orchestrator_open => " The Orchestrator is open over it.",
            _ if !view.active => " Bhippi is not the active window.",
            _ => "",
        }
    }

    fn panels_for_agent(&self, chat: &str, cx: &gpui::App) -> String {
        if let Some(away) = self.away_from(chat) {
            return format!("Nothing of this project is on screen: {away}.");
        }
        let open: Vec<String> = self
            .side_tabs()
            .iter()
            .map(|tab| match self.panels.popped.contains_key(tab) {
                true => format!("{} (own window)", tab.label()),
                false => tab.label().to_string(),
            })
            .collect();
        let none = || "none".to_string();
        let mut said =
            format!("Open panels: {}.", if open.is_empty() { none() } else { open.join(", ") });
        if let Some(file) = self.file_in_view() {
            said.push_str(&format!("\nFile beside the chat: {file}"));
        }
        if self.is_panel_open(PaneTab::Files)
            && let Some(file) = self.browser.editor.as_ref().and_then(|e| e.read(cx).active_path())
        {
            said.push_str(&format!("\nFile in the Files panel: {file}"));
        }
        let unsaved = self.unsaved_files(cx);
        if !unsaved.is_empty() {
            said.push_str(&format!("\nUnsaved edits of the user: {}", unsaved.join(", ")));
        }
        said + self.covered_by()
    }

    pub(super) fn show_for_agent(
        &mut self,
        chat: &str,
        panel: &str,
        at: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if panel == "settings" {
            let page = at.map(String::from);
            let said = page.as_ref().map_or("Settings".into(), |p| format!("Settings › {p}"));
            cx.emit(WorkspaceEvent::Navigate(NavTarget::Settings(page)));
            return Ok(format!("Showing {said}."));
        }
        let tab = PaneTab::from_action_name(panel);
        let key = tab.map(PanelKey::Tool);
        if self.filled().is_some_and(|filled| Some(&filled) != key.as_ref()) {
            return Err("Nothing was changed: the user has one panel filling the window.".into());
        }
        let covered = self.covered_by();
        let before = window.focused(cx);
        match (tab, at) {
            (None, None) => return Err("Give `at`: the file.".into()),
            (None | Some(PaneTab::Files | PaneTab::Diff | PaneTab::Video), Some(at)) => {
                let shown = self.show_file_for_agent(chat, at, tab == Some(PaneTab::Diff), cx);
                give_back_focus(before, window);
                return shown.map(|said| said + covered);
            }
            (Some(PaneTab::Terminal), Some(at)) => {
                let number = at.trim_start_matches('#').parse::<u64>();
                let number = number.map_err(|_| "For terminal, `at` is a tab's number.")?;
                let (id, _) = self.agent_tab(chat, Some(number), cx)?;
                if let Some(tabs) = self.terminals.clone() {
                    tabs.update(cx, |tabs, cx| tabs.activate(id, window, cx));
                }
            }
            // An address goes through the site question of the browser tools.
            (Some(PaneTab::Browser), Some(_)) => {
                return Err("Open the page with browser_navigate; then show the browser.".into());
            }
            (Some(tab), Some(_)) => {
                return Err(format!("{} takes no `at`.", tab.label()));
            }
            (Some(_), None) => {}
        }
        let Some(tab) = tab else { return Err("Which panel?".into()) };
        let key = PanelKey::Tool(tab);
        if self.panels.popped.contains_key(&tab) {
            give_back_focus(before, window);
            return Ok(format!("{} is open in a window of its own.", tab.label()));
        }
        let focus = self.panels.focus.clone();
        self.show_panel(tab, window, cx);
        self.panels.focus = focus;
        if !self.is_panel_visible(tab) {
            // Full focus draws only the panel in focus.
            self.panels.focus = Some(key.clone());
        }
        self.panels.reveal = Some(key);
        give_back_focus(before, window);
        let mut said = format!("{} is on screen.", tab.label());
        // These follow the chat in front, which may be another one.
        let front = self.focused_chat_id().unwrap_or_default();
        if !chat.is_empty()
            && front != chat
            && matches!(tab, PaneTab::Diff | PaneTab::Files | PaneTab::Session | PaneTab::Tasks)
            && let Some(other) = self.chats.iter().find(|c| c.id == front)
        {
            said.push_str(&format!(" It shows the chat in front, {}.", other.display_name()));
        }
        Ok(said + covered)
    }

    fn close_for_agent(&mut self, panel: &str, cx: &mut Context<Self>) -> Result<String, String> {
        match panel {
            "file" => return self.close_files_for_agent(cx),
            "settings" => {
                // The shell closes Settings when the projects window is wanted.
                let front = self.focused_project_id().unwrap_or_default();
                cx.emit(WorkspaceEvent::ShowProject(front));
                return Ok("Settings is closed.".into());
            }
            _ => {}
        }
        let Some(tab) = PaneTab::from_action_name(panel) else {
            return Err(format!("There is no panel \"{panel}\"."));
        };
        if !self.is_panel_open(tab) {
            return Ok(format!("{} was not open.", tab.label()));
        }
        if self.panels.popped.contains_key(&tab) {
            return Err(format!(
                "{} is in a window of its own, which the user closes.",
                tab.label()
            ));
        }
        self.close_panel(tab, cx);
        Ok(format!("{} is closed.", tab.label()))
    }

    /// Mission Control on or off (the top bar, the sidebar, Ctrl+Shift+O).
    pub fn set_overview(&mut self, on: bool, cx: &mut Context<Self>) {
        if on {
            self.load_activity(cx);
            if !self.panels.tools.contains(&PaneTab::Mission) {
                self.panels.tools.push(PaneTab::Mission);
            }
            self.panels.focus = Some(PanelKey::Tool(PaneTab::Mission));
            if let Some(handle) = self.panels.popped.get(&PaneTab::Mission) {
                handle.update(cx, |_, window, _| window.activate_window()).ok();
            }
            self.refresh_pane_headers(cx);
            cx.notify();
        } else {
            self.close_panel(PaneTab::Mission, cx);
        }
    }

    pub fn is_overview(&self) -> bool {
        self.is_panel_open(PaneTab::Mission)
    }

    /// Picks a suggested layout (auto-fit turns off so it stays).
    pub fn set_arrangement(&mut self, arrangement: Arrangement, cx: &mut Context<Self>) {
        self.panels.arrangement = arrangement;
        self.panels.auto_fit = false;
        self.clear_dock();
        self.panels.sizes.clear();
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    pub fn set_auto_fit(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.panels.auto_fit != on {
            self.panels.auto_fit = on;
            if !on {
                // Keep what is on screen.
                self.panels.arrangement = Arrangement::auto_for(self.panel_count());
            }
            self.panels.sizes.clear();
            self.refresh_pane_headers(cx);
            cx.notify();
        }
    }

    fn set_panel_focus(&mut self, key: PanelKey, cx: &mut Context<Self>) {
        if self.panels.focus.as_ref() != Some(&key) {
            self.panels.focus = Some(key);
            cx.notify();
        }
    }

    // ------------------------------------------------------------ dividers

    fn drag_divider(&mut self, drag: DividerDrag, ux: f32, uy: f32, w: f32, h: f32) {
        let (_, dividers) = self.target_layout();
        let Some(d) = dividers.iter().find(|d| d.split == drag.split && d.index == drag.index)
        else {
            return;
        };
        // The largest minimum of the panels the split holds (a browser
        // needs more room than a chat).
        let (layout, _) = self.target_layout();
        let inside = |r: &Rect| {
            r.x >= d.area.x - EPS
                && r.y >= d.area.y - EPS
                && r.right() <= d.area.right() + EPS
                && r.bottom() <= d.area.bottom() + EPS
        };
        let (min_w, min_h) = layout
            .iter()
            .filter(|(_, r)| inside(r))
            .map(|(k, _)| panel_min(k))
            .fold((PANEL_MIN_W, PANEL_MIN_H), |(a, b), (w, h)| (a.max(w), b.max(h)));
        let (at, min) = match d.axis {
            Axis::Row => ((ux - d.area.x) / d.area.w, min_w / (d.area.w * w).max(1.)),
            Axis::Column => ((uy - d.area.y) / d.area.h, min_h / (d.area.h * h).max(1.)),
        };
        let fracs = d.shares.clone();
        self.panels.sizes.insert(d.split, pl::set_boundary(&fracs, d.index, at, min));
        self.panels.sizes_for = self.panel_keys();
        self.panels.snap = true;
    }

    /// The smoke run (UI fixes U11): `count` chat panes in Multi-chat (new
    /// chats made in the projects in turn, as "New chat beside" would),
    /// tiled in balanced rows; with `resize`, the first divider of each
    /// direction then dragged as a user would (the first column wider, the
    /// top row taller).
    pub fn demo_many_panes(
        &mut self,
        count: usize,
        resize: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_layout_mode(true);
        self.clear_dock();
        let projects: Vec<String> = self.projects.iter().map(|p| p.id.clone()).collect();
        let mut turn = 0;
        while self.panes.len() < count && !projects.is_empty() && turn < count * 2 {
            let project = projects[turn % projects.len()].clone();
            self.create_chat(&project, super::OpenMode::Split, window, cx);
            turn += 1;
        }
        self.drop_stale_dock();
        self.panels.sizes.clear();
        self.panels.sizes_for = self.panel_keys();
        if resize {
            let (w, h) = self.panels.surface.get();
            let (w, h) = (w.max(800.), h.max(500.));
            let (_, dividers) = self.target_layout();
            for axis in [Axis::Row, Axis::Column] {
                let Some(d) = dividers.iter().find(|d| d.axis == axis).cloned() else { continue };
                // The boundary moved a fifth of the split towards the far side.
                let (ux, uy) = match axis {
                    Axis::Row => (d.at + d.area.w * 0.2, 0.),
                    Axis::Column => (0., d.at + d.area.h * 0.2),
                };
                self.drag_divider(DividerDrag { split: d.split, index: d.index }, ux, uy, w, h);
            }
        }
        self.panels.snap = true;
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// "Reset layout" (the command palette and the app menu, UI fixes
    /// U15.6): the clean default. The tools close, the chats on screen stay
    /// and tile by count with even dividers, the right card column shows,
    /// the sidebar is the bar; the project's saved layout becomes that.
    pub fn reset_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dock.tree = None;
        self.panels.focus = None;
        self.panels.right_forced.set(false);
        self.apply_saved(SavedPanels::default(), window, cx);
        self.set_sidebar_mode(super::SidebarMode::Rail, cx);
        self.save_panels();
        cx.notify();
    }

    /// The smoke run (U15): two chats, Background tasks and the Terminal;
    /// the Terminal moved below the first chat and a divider of each
    /// direction dragged. With `restore`, the layout is then saved, thrown
    /// away (balanced again) and put back from the saved line the way a
    /// restart does.
    pub fn demo_panels_moved(
        &mut self,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.demo_many_panes(2, false, window, cx);
        self.show_panel(PaneTab::Tasks, window, cx);
        self.show_panel(PaneTab::Terminal, window, cx);
        self.drop_stale_dock();
        let first = self.panes.first().map(|p| p.uid);
        if let Some(first) = first {
            let terminal = super::dock::dock_uid(&PanelKey::Tool(PaneTab::Terminal));
            self.move_panel(terminal, first, super::dock::Zone::Bottom, window, cx);
        }
        self.panels.sizes_for = self.panel_keys();
        let (w, h) = self.panels.surface.get();
        let (w, h) = (w.max(800.), h.max(500.));
        let (_, dividers) = self.target_layout();
        for axis in [Axis::Row, Axis::Column] {
            let Some(d) = dividers.iter().find(|d| d.axis == axis).cloned() else { continue };
            let (ux, uy) = match axis {
                Axis::Row => (d.at + d.area.w * 0.15, 0.),
                Axis::Column => (0., d.at - d.area.h * 0.15),
            };
            self.drag_divider(DividerDrag { split: d.split, index: d.index }, ux, uy, w, h);
        }
        if restore {
            self.panels.project = self.focused_project_id();
            self.save_panels();
            self.dock.tree = None;
            self.panels.sizes.clear();
            self.restore_saved_layout();
        }
        self.panels.snap = true;
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// Double-click on a divider: its split back to even shares.
    fn reset_divider(&mut self, split: usize, cx: &mut Context<Self>) {
        self.panels.sizes.remove(&split);
        cx.notify();
    }

    // ------------------------------------------------------------ saving

    fn saved_now(&self) -> SavedPanels {
        SavedPanels {
            tools: self.panels.tools.iter().map(|t| t.key().to_string()).collect(),
            arrangement: self.panels.arrangement,
            auto_fit: self.panels.auto_fit,
            sizes: self.panels.sizes.clone(),
            right: self.panels.right,
            dock: self.dock_line(),
        }
    }

    /// The user's arrangement by name (chats by id, tools by key), for the
    /// saved layout; empty when tiled by count.
    fn dock_line(&self) -> String {
        let Some(tree) = &self.dock.tree else { return String::new() };
        let name = |uid: u64| match super::dock::key_for_uid(uid) {
            PanelKey::Chat(uid) => {
                self.panes.iter().find(|p| p.uid == uid).map(|p| format!("c:{}", p.chat_id))
            }
            PanelKey::Tool(tab) => Some(format!("t:{}", tab.key())),
        };
        super::dock::encode_dock(tree, &name).unwrap_or_default()
    }

    /// Puts back a saved arrangement over the panels open now: chats and
    /// tools that are gone are dropped quietly and the rest closes up;
    /// panels it does not name join it. The saved divider sizes come back
    /// only when the arrangement came back whole.
    fn apply_saved_dock(&mut self, saved: &SavedPanels) {
        let uids = self.panel_uids();
        let uid_of = |name: &str| -> Option<u64> {
            let uid = if let Some(chat_id) = name.strip_prefix("c:") {
                self.panes.iter().find(|p| p.chat_id == chat_id).map(|p| p.uid)
            } else {
                let tab = PaneTab::parse(name.strip_prefix("t:")?)?;
                Some(super::dock::dock_uid(&PanelKey::Tool(tab)))
            };
            uid.filter(|u| uids.contains(u))
        };
        let restored = super::dock::decode_dock(&saved.dock, &uid_of);
        let whole = restored.as_ref().is_some_and(|tree| {
            let mut leaves = tree.leaves();
            let mut all = uids.clone();
            leaves.sort_unstable();
            all.sort_unstable();
            leaves == all
        });
        self.dock.tree = restored.and_then(|tree| tree.reconcile(&uids));
        if self.dock.tree.is_some() {
            self.panels.sizes = if whole { saved.sizes.clone() } else { Sizes::new() };
        }
        self.panels.sizes_for = self.panel_keys();
    }

    /// At launch, once the chats that were on screen are open again: the
    /// focused project's saved arrangement and sizes (U15.5).
    pub(super) fn restore_saved_layout(&mut self) {
        let Some(project) = self.panels.project.clone() else { return };
        let saved = self
            .with_store(|s| s.get_setting(&format!("{PANELS_KEY}:{project}")))
            .flatten()
            .and_then(|line| SavedPanels::decode(&line));
        let Some(saved) = saved else { return };
        if saved.dock.is_empty() {
            // Tiled by count: the saved sizes fit when the count is the same.
            let keys = self.panel_keys();
            if self.panels.sizes_for != keys {
                self.panels.sizes = saved.sizes;
                self.panels.sizes_for = keys;
            }
            return;
        }
        self.apply_saved_dock(&saved);
    }

    /// Writes the focused project's panels when they changed.
    fn save_panels(&mut self) {
        let Some(project) = self.panels.project.clone() else { return };
        let line = self.saved_now().encode();
        if self.panels.saved_line.as_deref() != Some(line.as_str()) {
            self.with_store(|s| s.set_setting(&format!("{PANELS_KEY}:{project}"), &line));
            self.panels.saved_line = Some(line);
        }
    }

    /// When the focused chat is in another project, brings up that
    /// project's panels; one with nothing saved starts with just the chat
    /// and the right card column.
    pub(super) fn sync_project_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.focused_project_id();
        if project == self.panels.project {
            return;
        }
        self.panels.project = project.clone();
        self.panels.saved_line = None;
        let Some(project) = project else { return };
        let saved = self
            .with_store(|s| s.get_setting(&format!("{PANELS_KEY}:{project}")))
            .flatten()
            .and_then(|line| SavedPanels::decode(&line));
        self.apply_saved(saved.unwrap_or_default(), window, cx);
    }

    fn apply_saved(&mut self, saved: SavedPanels, window: &mut Window, cx: &mut Context<Self>) {
        let tools: Vec<PaneTab> = saved
            .tools
            .iter()
            .filter_map(|t| PaneTab::parse(t))
            .filter(|t| *t != PaneTab::Browser || self.web.is_some())
            .collect();
        let closing: Vec<PaneTab> =
            self.panels.tools.iter().copied().filter(|t| !tools.contains(t)).collect();
        for tab in closing {
            self.shut_panel(tab, cx);
        }
        // From here on they are the user's own.
        self.previews.forget_own();
        self.panels.tools = tools.clone();
        for tab in tools {
            self.prepare_tool(tab, window, cx);
        }
        self.panels.arrangement = saved.arrangement;
        self.panels.auto_fit = saved.auto_fit;
        self.panels.right = saved.right;
        self.panels.sizes = saved.sizes.clone();
        self.panels.sizes_for = self.panel_keys();
        self.apply_saved_dock(&saved);
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// The focused project's named panel sets (Organize › Workspace).
    pub fn panel_sets(&self) -> Vec<(String, SavedPanels)> {
        let Some(project) = self.focused_project_id() else { return Vec::new() };
        let text = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_setting(&format!("{PANEL_SETS_KEY}:{project}"))
            .ok()
            .flatten()
            .unwrap_or_default();
        pl::decode_sets(&text)
    }

    fn write_panel_sets(&mut self, sets: &[(String, SavedPanels)]) {
        let Some(project) = self.focused_project_id() else { return };
        let text = pl::encode_sets(sets);
        self.with_store(|s| s.set_setting(&format!("{PANEL_SETS_KEY}:{project}"), &text));
    }

    /// Saves the panels on screen as a named set (replacing one of the same
    /// name).
    pub fn save_panel_set(&mut self, cx: &mut Context<Self>) {
        let mut sets = self.panel_sets();
        let mut n = sets.len() + 1;
        let name = loop {
            let name = format!("Workspace {n}");
            if !sets.iter().any(|(s, _)| *s == name) {
                break name;
            }
            n += 1;
        };
        sets.push((name, self.saved_now()));
        self.write_panel_sets(&sets);
        cx.notify();
    }

    pub fn restore_panel_set(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, saved)) = self.panel_sets().into_iter().nth(ix) {
            self.apply_saved(saved, window, cx);
        }
    }

    pub fn delete_panel_set(&mut self, ix: usize, cx: &mut Context<Self>) {
        let mut sets = self.panel_sets();
        if ix < sets.len() {
            sets.remove(ix);
            self.write_panel_sets(&sets);
            cx.notify();
        }
    }

    // ------------------------------------------------------------ pop-out

    /// Tools that can live in their own window (the browser's page is a
    /// child of the main window, so it stays).
    pub(super) fn can_pop_out(tab: PaneTab) -> bool {
        tab != PaneTab::Browser
    }

    pub fn pop_out(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        if !Self::can_pop_out(tab) || self.panels.popped.contains_key(&tab) {
            return;
        }
        let workspace = cx.entity();
        cx.defer(move |cx| {
            let opened = super::popout::open(workspace.clone(), tab, cx);
            workspace.update(cx, |this, cx| {
                match opened {
                    Ok(handle) => {
                        this.panels.popped.insert(tab, handle);
                    }
                    Err(err) => {
                        this.error =
                            Some(format!("The panel could not open in a window: {err:#}").into());
                    }
                }
                this.refresh_pane_headers(cx);
                cx.notify();
            });
        });
    }

    /// The pop-out window's Dock button: back into the layout.
    pub fn dock(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        self.panels.popped.remove(&tab);
        self.panels.focus = Some(PanelKey::Tool(tab));
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    /// The pop-out window was closed: the panel closes with it.
    pub fn popout_closed(&mut self, tab: PaneTab, cx: &mut Context<Self>) {
        if self.panels.popped.remove(&tab).is_some() {
            self.close_panel(tab, cx);
        }
    }

    // ------------------------------------------------------------ drawing

    /// The page corners of the Browser panel that sit on the surface's
    /// rounded bottom corners (bottom-left, bottom-right).
    pub fn browser_corner_radius(&self) -> (f32, f32) {
        let Some(rect) = self.panel_rect(&PanelKey::Tool(PaneTab::Browser)) else {
            return (0., 0.);
        };
        let [_, _, br, bl] = self.surface_corners(rect);
        let r = |on: bool| if on { super::surface_inner_radius() } else { 0. };
        (r(bl), r(br))
    }

    /// Settles the layout for this frame: new sets start with even
    /// dividers, the move to the new places starts, and the set is saved.
    pub(super) fn sync_panels(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A chat pane opened or closed (not dropped into place): balanced
        // again, then even dividers below (the set changed).
        self.drop_stale_dock();
        let keys = self.panel_keys();
        if keys != self.panels.sizes_for {
            self.panels.sizes.clear();
            self.panels.sizes_for = keys;
        }
        let (target, _) = self.target_layout();
        let corners: Vec<(PanelKey, [bool; 4])> =
            target.iter().map(|(k, r)| (k.clone(), self.surface_corners(*r))).collect();
        if corners != self.panels.corners_for {
            self.panels.corners_for = corners;
            self.refresh_pane_headers(cx);
        }
        let motion = bhippi_ui::status::motion(cx);
        let snap = std::mem::take(&mut self.panels.snap);
        self.panels.anim.set_target(target, now, motion && !snap);
        if self.panels.anim.is_animating(now) {
            window.request_animation_frame();
        }
        if !cx.has_active_drag() {
            self.save_panels();
        }
    }

    /// The working surface's panels.
    pub(super) fn render_panel_surface(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let frames = self.panels.anim.frames(now);
        if frames.is_empty() {
            return self.render_no_panels(theme, window, cx);
        }
        let animating = self.panels.anim.is_animating(now);
        let focused = self.focused_panel();
        let split = frames.len() > 1;
        let surface = self.panels.surface.clone();
        let origin = self.panels.origin.clone();
        // More panels than fit: they keep a usable size, laid out over
        // `scale` surface heights, and the surface scrolls.
        let scale = self.surface_scale();
        let (_, sh) = self.panels.surface_size();
        let content_h = sh * scale;
        let max_scroll = (content_h - sh).max(0.);
        let scroll = self.panels.scroll_y.clone();
        if let Some(key) = self.panels.reveal.take() {
            // Bring a panel just opened or focused into view.
            if let Some(r) = self.panel_rect(&key).filter(|_| scale > 1.) {
                let (top, bottom) = (r.y * content_h, r.bottom() * content_h);
                let at = scroll.get();
                if top < at {
                    scroll.set(top);
                } else if bottom > at + sh {
                    scroll.set(bottom - sh);
                }
            }
        }
        scroll.set(scroll.get().clamp(0., max_scroll));
        let offset = scroll.get();

        let mut root = div()
            .id("panel-surface")
            .relative()
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DividerDrag>, _, cx| {
                let drag = *event.drag(cx);
                let b = event.bounds;
                let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                if w > 0. && h > 0. {
                    let ux = f32::from(event.event.position.x - b.left()) / w;
                    let uy = f32::from(event.event.position.y - b.top()) / h;
                    this.drag_divider(drag, ux, uy, w, h);
                    cx.notify();
                }
            }))
            // A chat dragged by its header or from the sidebar: drop zones.
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<bhippi_ui::dock_drag::ChatDrag>, _, cx| {
                    this.on_chat_drag_move(event, cx);
                },
            ))
            // A panel dragged by its header (U15.2).
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<super::dock::PanelDrag>, _, cx| {
                    this.on_panel_drag_move(event, cx);
                },
            ));
        // All in view: the panels fill the surface; else they are laid out
        // `scale` surface heights tall and moved up by the scroll.
        root = if scale > 1. {
            root.absolute().left_0().w_full().top(px(-offset)).h(px(content_h))
        } else {
            root.size_full()
        };

        for frame in &frames {
            let is_focused = !split || focused.as_ref() == Some(&frame.key);
            root = root.child(self.render_panel_frame(frame, is_focused, split, theme, window, cx));
        }
        // Nothing to take hold of on the way: a divider passing under a resting
        // pointer would light up for a picture.
        let sliding = self.sidebar_animating(now) || self.right_animating(now);
        if !animating && !sliding {
            let (_, dividers) = self.target_layout();
            for d in dividers {
                root = root.child(divider_grip(d, theme, cx));
            }
        }
        root = root.children(self.render_dock_overlay(theme, window, cx));

        let wheel = scroll.clone();
        let viewport = div()
            .id("panel-viewport")
            .relative()
            .flex_1()
            .min_w_0()
            .size_full()
            .overflow_hidden()
            // Measures the surface (the Diff panel puts its file list beside
            // the diff when wide enough; dividers keep panels' minimums;
            // Multi-chat's fit limit). Alt+wheel scrolls the panels when
            // there are more than fit (a plain wheel scrolls the chat under
            // the pointer).
            .child(
                canvas(
                    move |bounds, window, _| {
                        let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        origin.set((f32::from(bounds.left()), f32::from(bounds.top())));
                        // A new size (the window resized) is drawn again, so
                        // rules that read it (the right column) catch up.
                        if surface.replace(size) != size {
                            window.request_animation_frame();
                        }
                    },
                    move |bounds, _, window, _| {
                        if max_scroll <= 0. {
                            return;
                        }
                        let wheel = wheel.clone();
                        window.on_mouse_event(
                            move |event: &gpui::ScrollWheelEvent, phase, window, cx| {
                                // Over the scrollbar's strip a plain wheel
                                // scrolls the panels too.
                                let on_bar = event.position.x
                                    > bounds.right() - px(bhippi_ui::scrollbar::BAR);
                                if phase != gpui::DispatchPhase::Capture
                                    || !(event.modifiers.alt || on_bar)
                                    || !bounds.contains(&event.position)
                                {
                                    return;
                                }
                                let dy = f32::from(event.delta.pixel_delta(px(40.)).y);
                                let to = (wheel.get() - dy).clamp(0., max_scroll);
                                if to != wheel.get() {
                                    wheel.set(to);
                                    window.refresh();
                                }
                                cx.stop_propagation();
                            },
                        );
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(root);
        let bar = (max_scroll > 0.)
            .then(|| {
                let to = scroll.clone();
                bhippi_ui::scrollbar::scrollbar(
                    "panel-surface-bar",
                    bhippi_ui::scrollbar::Axis::Vertical,
                    bhippi_ui::scrollbar::ScrollModel { offset, max: max_scroll, viewport: sh },
                    move |y, window, _| {
                        to.set(y.clamp(0., max_scroll));
                        window.refresh();
                    },
                    theme,
                    window,
                    cx,
                )
            })
            .flatten();
        viewport.children(bar).into_any_element()
    }

    /// Every panel closed: the start screen when there is no project yet,
    /// else New chat and the tools (`start.rs`).
    fn render_no_panels(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.projects.is_empty() {
            self.render_start(theme, window, cx)
        } else {
            self.render_launcher(theme, window, cx)
        }
    }

    /// One panel at its place in this frame. Its content is laid out at the
    /// size it is moving to and clipped, so a move does not re-wrap text.
    fn render_panel_frame(
        &mut self,
        frame: &Frame<PanelKey>,
        focused: bool,
        tiles: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (r, t) = (frame.rect, frame.target);
        let [tl, tr, br, bl] = self.surface_corners(t);
        let radius = px(super::surface_inner_radius());
        let content = if frame.leaving {
            let (glyph, title) = self
                .panels
                .meta
                .get(&frame.key)
                .cloned()
                .unwrap_or((Icon::Message, SharedString::default()));
            div()
                .flex()
                .flex_col()
                .size_full()
                .child(header_strip(glyph, title, theme))
                .into_any_element()
        } else {
            match &frame.key {
                // The dense grid: the chat as a small tile; its message box
                // is the shared one under the grid.
                PanelKey::Chat(uid) if self.dense_shown() => {
                    self.render_dense_tile(*uid, focused, theme, window, cx)
                }
                PanelKey::Chat(uid) => match self.panes.iter().find(|p| p.uid == *uid) {
                    // Each chat view is cached: it is laid out again only when
                    // it changed itself.
                    Some(pane) => gpui::AnyView::from(pane.view.clone())
                        .cached(gpui::StyleRefinement::default().size_full())
                        .into_any_element(),
                    None => div().into_any_element(),
                },
                PanelKey::Tool(tab) => self.render_tool_panel(*tab, focused, theme, window, cx),
            }
        };
        let (sx, sy) = ((t.w / r.w.max(1e-3)).clamp(0.2, 5.), (t.h / r.h.max(1e-3)).clamp(0.2, 5.));
        // Where the pet can walk (Settings › Pet): every panel on screen
        // reports its rect.
        let track = (!frame.leaving)
            .then(|| match &frame.key {
                PanelKey::Chat(uid) => self
                    .panes
                    .iter()
                    .find(|p| p.uid == *uid)
                    .map(|p| crate::pets::chat_key(&p.chat_id)),
                PanelKey::Tool(tab) => Some(crate::pets::panel_key(tab.key())),
            })
            .flatten()
            .map(crate::pets::track);
        let key = frame.key.clone();
        let is_tool = matches!(key, PanelKey::Tool(_));
        let place = div()
            .absolute()
            .left(relative(r.x))
            .top(relative(r.y))
            .w(relative(r.w))
            .h(relative(r.h))
            .opacity(frame.opacity);
        let inner = div()
            .absolute()
            .top_0()
            .left_0()
            .w(relative(sx))
            .h(relative(sy))
            .flex()
            .flex_col()
            .child(content);
        if tiles {
            // Several panels: each is a tile of its own (the owner's mix,
            // docs/ui-mix-plan.md M2), half a gap from every neighbour and
            // flush with the surface's edges. The one in focus is lit.
            // The chat the Orchestrator is on right now is outlined.
            let named = match &key {
                PanelKey::Chat(uid) => {
                    self.panes.iter().any(|p| p.uid == *uid && self.is_named(&p.chat_id))
                }
                PanelKey::Tool(_) => false,
            };
            let half = px(TILE_GAP / 2.);
            let edge = |on: bool| if on { half } else { px(0.) };
            let fill = if let PanelKey::Tool(tab) = &key {
                tool_ground(*tab, theme)
            } else if focused {
                theme.bg
            } else {
                bhippi_ui::theme::tile_rest(theme)
            };
            return place
                .flex()
                .pl(edge(t.x > EPS))
                .pt(edge(t.y > EPS))
                .pr(edge(t.right() < 1. - EPS))
                .pb(edge(t.bottom() < 1. - EPS))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .rounded(px(TILE_RADIUS))
                        .bg(fill)
                        .border_1()
                        .border_color(if named {
                            super::named::named_border(theme)
                        } else if focused {
                            theme.window_border
                        } else {
                            fill
                        })
                        .when(is_tool && !frame.leaving, |d| {
                            d.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_panel_focus(key.clone(), cx)
                                }),
                            )
                        })
                        .child(inner)
                        .children(track),
                )
                .into_any_element();
        }
        place
            .overflow_hidden()
            .bg(match &key {
                PanelKey::Tool(tab) => tool_ground(*tab, theme),
                PanelKey::Chat(_) => theme.bg,
            })
            .when(t.x > EPS, |d| d.border_l_1())
            .when(t.y > EPS, |d| d.border_t_1())
            .border_color(theme.border)
            .when(tl, |d| d.rounded_tl(radius))
            .when(tr, |d| d.rounded_tr(radius))
            .when(br, |d| d.rounded_br(radius))
            .when(bl, |d| d.rounded_bl(radius))
            .when(is_tool && !frame.leaving, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.set_panel_focus(key.clone(), cx)),
                )
            })
            .child(inner)
            .children(track)
            .into_any_element()
    }

    /// Beside other chats only the one in focus keeps its composer, and
    /// every tile but the one in focus steps back (docs/ui-mix-plan.md M2).
    pub(super) fn sync_tiles(&mut self, cx: &mut Context<Self>) {
        let tiles = self.tiles_shown();
        let dense = self.dense_shown();
        let several = self.panes.len() > 1;
        let lit = self.focused_panel();
        for (ix, pane) in self.panes.iter().enumerate() {
            let quiet = several && ix != self.focused;
            let dimmed = tiles && lit != Some(PanelKey::Chat(pane.uid));
            let pinned = self.chats.iter().any(|c| c.id == pane.chat_id && c.pinned);
            pane.view.update(cx, |view, cx| {
                view.set_pinned(pinned, cx);
                view.set_quiet(quiet && !dense, cx);
                view.set_dimmed(dimmed && !dense, cx);
                view.set_compose_only(dense && ix == self.focused, cx);
            });
        }
    }

    /// Several panels are on screen: they show as separate tiles and the
    /// working surface itself has no frame.
    pub(super) fn tiles_shown(&self) -> bool {
        self.panel_count() > 1
    }

    /// A tool's icon and title.
    pub(super) fn panel_title(&self, tab: PaneTab) -> (Icon, SharedString) {
        match tab {
            PaneTab::Diff => (Icon::Branch, self.diff_title().into()),
            other => (other.icon(), other.label().into()),
        }
    }

    /// A tool's own header buttons.
    pub(super) fn tool_actions(
        &self,
        tab: PaneTab,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match tab {
            PaneTab::Diff => Some(self.diff_header_actions(theme, cx)),
            PaneTab::Files => Some(self.files_header_actions(theme, cx)),
            PaneTab::Terminal => Some(self.terminal_header_actions(theme, cx)),
            PaneTab::Usage => Some(self.usage_header_actions(theme, cx)),
            PaneTab::Browser => self.web.clone().map(|web| {
                bhippi_ui::kit::icon_button_sm("browser-pane-new-tab", Icon::Plus, theme)
                    .tooltip(bhippi_ui::kit::tooltip("New tab"))
                    .on_click(move |_, window, cx| {
                        web.update(cx, |web, cx| web.new_tab(None, window, cx));
                    })
                    .into_any_element()
            }),
            _ => None,
        }
    }

    /// A tool event identifies a surface, not necessarily a point on it.
    /// Keep it in the header until a trusted adapter supplies a real target.
    pub(super) fn observe_surface_work(
        &mut self,
        chat: &str,
        event: &bhippi_protocol::AgentEvent,
        cx: &mut Context<Self>,
    ) {
        let before = self.surface_work.len();
        let changed = self.record_surface_work(chat, event);
        if changed || before != self.surface_work.len() {
            self.sync_agent_work(cx);
        }
        // What it works on now is shown while it does.
        let tab = self.surface_work.last().filter(|_| changed).map(|(_, _, tab, ..)| *tab);
        match tab {
            Some(PaneTab::Game | PaneTab::Mobile | PaneTab::Video | PaneTab::Browser) => {
                self.show_work(chat, tab.unwrap_or(PaneTab::Video), cx);
            }
            _ => self.look_for_new(chat, event, cx),
        }
    }

    /// Applies one event to `surface_work`; true when an entry was added.
    fn record_surface_work(&mut self, chat: &str, event: &bhippi_protocol::AgentEvent) -> bool {
        use bhippi_core::presence::{State, protocol_state};
        use bhippi_protocol::AgentEvent;
        match event {
            AgentEvent::ToolEnd { tool_call_id, .. } => {
                self.surface_work.retain(|(id, call, ..)| id != chat || call != tool_call_id);
                false
            }
            AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
                let Some((tab, label)) = works_in(*kind, title, input.as_deref()) else {
                    return false;
                };
                let file = (tab == PaneTab::Files)
                    .then(|| input.as_deref().and_then(bhippi_core::presence::file_anchor))
                    .flatten()
                    .and_then(|anchor| {
                        let path = std::path::PathBuf::from(&anchor.path);
                        let path =
                            if path.is_absolute() { path } else { self.chat_dir(chat)?.join(path) };
                        Some(super::SurfaceFile { path, lines: anchor.lines, find: anchor.find })
                    });
                self.surface_work.retain(|(id, call, ..)| id != chat || call != tool_call_id);
                if self.surface_work.len() >= bhippi_core::presence::MAX_AGENTS * 4 {
                    self.surface_work.remove(0);
                }
                self.surface_work.push((chat.into(), tool_call_id.clone(), tab, label, file));
                true
            }
            AgentEvent::Status { .. }
            | AgentEvent::ComputerStopped { .. }
            | AgentEvent::TurnInterrupted
            | AgentEvent::ApprovalRequest { .. }
            | AgentEvent::Question { .. }
                if !matches!(protocol_state(event), Some(State::Working)) =>
            {
                self.surface_work.retain(|(id, ..)| id != chat);
                false
            }
            _ => false,
        }
    }

    /// A chat's folder (its worktree or its project's).
    fn chat_dir(&self, chat: &str) -> Option<std::path::PathBuf> {
        if let Some(dir) = self.cwds.get(chat) {
            return Some(dir.clone());
        }
        let (_, project) = self.chat_and_project(chat)?;
        Some(std::path::PathBuf::from(&project.path))
    }

    /// The focused project's chats' file work, as the code editor shows it.
    pub(super) fn agent_file_work(
        &self,
    ) -> Vec<(String, String, &'static str, &super::SurfaceFile)> {
        let Some(focus) = self.focused_chat_id() else { return Vec::new() };
        let Some(project) = self.chats.iter().find(|c| c.id == focus).map(|c| &c.project_id) else {
            return Vec::new();
        };
        self.surface_work
            .iter()
            .filter_map(|(id, _, _, label, file)| {
                let chat = self
                    .chats
                    .iter()
                    .find(|c| c.id == *id && &c.project_id == project && !c.archived)?;
                Some((id.clone(), chat.planet_name.clone(), *label, file.as_ref()?))
            })
            .collect()
    }

    /// Hands the file work to the code editor's open files.
    pub(super) fn sync_agent_work(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.browser.editor.clone() else { return };
        let work: Vec<bhippi_editor::AgentWork> = self
            .agent_file_work()
            .into_iter()
            .map(|(_, name, label, file)| bhippi_editor::AgentWork {
                path: file.path.to_string_lossy().into_owned(),
                label: format!("{name} · {label}").into(),
                badge: bhippi_core::presence::badge(&name).into(),
                editing: label == "Editing",
                lines: file.lines.clone(),
                find: file.find.clone(),
            })
            .collect();
        editor.update(cx, |panel, cx| panel.set_agent_work(work, cx));
    }

    fn surface_badge(&self, tab: PaneTab) -> Option<AnyElement> {
        use bhippi_ui::kit::Ellipsis as _;
        if self.surface_work.is_empty() {
            return None;
        }
        let focus = self.focused_chat_id()?;
        let project = &self.chats.iter().find(|c| c.id == focus)?.project_id;
        let mut team = Vec::new();
        for (id, _, surface, label, _) in self.surface_work.iter().rev() {
            if *surface != tab || team.iter().any(|(known, _)| known == &id) {
                continue;
            }
            if let Some(chat) =
                self.chats.iter().find(|c| c.id == *id && &c.project_id == project && !c.archived)
            {
                team.push((id, format!("{} · {label}", chat.planet_name)));
            }
        }
        let mut title = team.first()?.1.clone();
        if team.len() > 1 {
            title.push_str(&format!(" +{}", team.len() - 1));
        }
        let detail = team.into_iter().map(|(_, label)| label).collect::<Vec<_>>().join("\n");
        Some(
            div()
                .id(SharedString::from(format!("agent-work-{}", tab.key())))
                .px_2()
                .py_0p5()
                .rounded(px(RADIUS))
                .min_w_0()
                .flex_shrink()
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(gpui::rgba(0x14904aff), 0.),
                    gpui::linear_color_stop(gpui::rgba(0x0b6634ff), 1.),
                ))
                .text_color(gpui::rgba(0xffffffff))
                .text_size(px(bhippi_ui::theme::TEXT_META))
                .font_weight(FontWeight::SEMIBOLD)
                .ellipsis()
                .child(title)
                .tooltip(bhippi_ui::kit::tooltip(detail))
                .into_any_element(),
        )
    }

    /// A tool panel: its small header (icon, title, its buttons, pop out,
    /// close) over its content.
    fn render_tool_panel(
        &mut self,
        tab: PaneTab,
        focused: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (glyph, title) = self.panel_title(tab);
        self.panels.meta.insert(PanelKey::Tool(tab), (glyph, title.clone()));
        let actions = self.tool_actions(tab, theme, cx);
        let key = tab.key();
        // An open video has more to say than the panel's name.
        let strip = match self.tool_head(tab, theme, cx) {
            // (What it begins with has some air of its own.)
            Some(head) => header_row()
                .pl(px(PANEL_HEADER_PAD - SPACE_SM))
                .child(div().flex_1().min_w_0().h_full().child(head)),
            None => header_strip(glyph, title, theme),
        };
        let header = strip
            .when(!focused, |h| h.text_color(theme.text_muted))
            .children(self.surface_badge(tab))
            .children(actions)
            .when(Self::can_pop_out(tab), |h| {
                h.child(
                    bhippi_ui::kit::icon_button_sm(
                        SharedString::from(format!("panel-pop-{key}")),
                        Icon::ExternalLink,
                        theme,
                    )
                    .tooltip(bhippi_ui::kit::tooltip("Open in its own window"))
                    .on_click(cx.listener(move |this, _, _, cx| this.pop_out(tab, cx))),
                )
            })
            .child(
                bhippi_ui::kit::icon_button_sm(
                    SharedString::from(format!("panel-close-{key}")),
                    Icon::Close,
                    theme,
                )
                .tooltip(bhippi_ui::kit::tooltip("Close"))
                .on_click(cx.listener(move |this, _, _, cx| this.close_panel(tab, cx))),
            );
        // Drag the header to move the panel, like a chat's (U15.2).
        let drag = super::dock::PanelDrag {
            uid: super::dock::dock_uid(&PanelKey::Tool(tab)),
            label: self.panel_title(tab).1,
        };
        let ghost_theme = *theme;
        let header = div()
            .id(SharedString::from(format!("panel-header-{key}")))
            .flex_none()
            .on_drag(drag, move |drag, _, _, cx| cx.new(|_| drag.ghost(&ghost_theme)))
            .child(header);
        let body = self.render_tool_body(tab, theme, window, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// A tool's content (the panel's, or its own window's).
    pub(super) fn render_tool_body(
        &mut self,
        tab: PaneTab,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match tab {
            PaneTab::Session => self.render_session(theme, window, cx),
            // Every open chat's tasks, by project (`tasks_all.rs`).
            PaneTab::Tasks => match self.focused_chat_id() {
                Some(_) => self.render_all_tasks(theme, cx),
                None => bhippi_ui::empty::empty_state(
                    Icon::ListTodo,
                    "No chat open",
                    "Open a chat to see its background tasks.",
                    theme,
                ),
            },
            PaneTab::Diff => self.render_diff(theme, window, cx),
            PaneTab::Files => self.render_files(theme, window, cx),
            PaneTab::Terminal => self.render_terminal(theme, cx),
            PaneTab::Browser => match &self.web {
                Some(web) => web.clone().into_any_element(),
                None => super::diff_pane::empty_state(
                    Icon::Globe,
                    "The browser is unavailable",
                    "WebView2 could not start on this PC, so the built-in browser is off.",
                    theme,
                ),
            },
            PaneTab::Mission => self.render_overview(theme, window, cx),
            PaneTab::Usage => self.render_usage(theme, window, cx),
            PaneTab::Mobile => self.mobile_view(cx).into_any_element(),
            PaneTab::Game => self.game_view(cx),
            PaneTab::Video => self.video_view(theme, cx),
        }
    }

    /// What a tool shows in its header in place of its icon and name.
    pub(super) fn tool_head(
        &mut self,
        tab: PaneTab,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        (tab == PaneTab::Video).then(|| self.video_head(theme, cx)).flatten()
    }

    /// Whether `tab` is in this window, and how round its corners are there:
    /// at the top left, the top right, the bottom right and the bottom left.
    pub(super) fn tool_corners(&self, tab: PaneTab) -> [f32; 4] {
        let round = super::surface_inner_radius();
        if self.panels.popped.contains_key(&tab) {
            return [round, 0., 0., 0.];
        }
        if self.tiles_shown() {
            return [TILE_RADIUS - 1.; 4];
        }
        let rect = self.panel_rect(&PanelKey::Tool(tab));
        let on = rect.map_or([false; 4], |r| self.surface_corners(r));
        on.map(|on| if on { round } else { 0. })
    }

    /// `new` in the place of `old`, just as large: what was open there goes
    /// on in another panel.
    pub(super) fn swap_tool(&mut self, old: PaneTab, new: PaneTab, cx: &mut Context<Self>) {
        let Some(at) = self.panels.tools.iter().position(|t| *t == old) else { return };
        self.panels.tools[at] = new;
        let [from, to] = [old, new].map(|t| super::dock::dock_uid(&PanelKey::Tool(t)));
        self.dock.tree = self.dock.tree.take().map(|tree| tree.replace(from, to));
        self.panels.sizes_for = self.panel_keys();
        if self.filled == Some(PanelKey::Tool(old)) {
            self.filled = Some(PanelKey::Tool(new));
        }
        self.panels.focus = Some(PanelKey::Tool(new));
        self.refresh_pane_headers(cx);
        cx.notify();
    }

    pub(super) fn render_error(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = self.error.clone()?;
        crate::diagnostics::log_notice("error toast", &message);
        // Over the panels, clear of the browser's page: it is a native
        // window that would hide a toast drawn under it.
        let (left, width) = match self.panel_rect(&PanelKey::Tool(PaneTab::Browser)) {
            Some(b) if b.y < EPS && b.x > EPS => (0., b.x),
            Some(b) if b.y < EPS && b.right() < 1. - EPS => (b.right(), 1. - b.right()),
            _ => (0., 1.),
        };
        Some(
            div()
                .absolute()
                .top(px(8.))
                .left_0()
                .right_0()
                .child(
                    div()
                        .relative()
                        .left(relative(left))
                        .w(relative(width))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .pl_4()
                                .pr_2()
                                .py_2()
                                .rounded(px(RADIUS))
                                .bg(theme.popover)
                                .border_1()
                                .border_color(theme.border)
                                .shadow_lg()
                                .text_size(px(TEXT_UI))
                                .child(
                                    icon(Icon::AlertCircle).size(px(15.)).text_color(theme.danger),
                                )
                                .child(div().text_color(theme.danger).child(message))
                                .child(
                                    bhippi_ui::kit::icon_button_sm(
                                        "dismiss-error",
                                        Icon::Close,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.error = None;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Space between two tiles.
pub(super) const TILE_GAP: f32 = 10.;
/// A tile's corner radius.
pub(super) const TILE_RADIUS: f32 = bhippi_ui::theme::RADIUS_SURFACE;

/// The panel in which this can be seen, and what the header says there.
fn works_in(
    kind: bhippi_protocol::ToolKind,
    title: &str,
    input: Option<&str>,
) -> Option<(PaneTab, &'static str)> {
    use bhippi_protocol::ToolKind;
    match kind {
        ToolKind::Edit => return Some((PaneTab::Files, "Editing")),
        ToolKind::Read => return Some((PaneTab::Files, "Reading")),
        ToolKind::Search => return Some((PaneTab::Files, "Searching")),
        ToolKind::Bash => return Some((PaneTab::Terminal, "Shell task")),
        ToolKind::Web => return None,
        ToolKind::Mcp | ToolKind::Other => {}
    }
    let (name, _) = bhippi_ui::steps::server_tool(title, input)?;
    Some(match name.as_str() {
        "mobile_tap" => (PaneTab::Mobile, "Tapping"),
        "mobile_swipe" => (PaneTab::Mobile, "Swiping"),
        "mobile_type" => (PaneTab::Mobile, "Typing text"),
        "mobile_ui" | "mobile_screenshot" => (PaneTab::Mobile, "Reading screen"),
        "mobile_logs" => (PaneTab::Mobile, "Reading logs"),
        "game_play" => (PaneTab::Game, "Playing"),
        "game_export" => (PaneTab::Game, "Exporting"),
        "game_status" | "game_plan_read" => (PaneTab::Game, "Reading plan"),
        "game_plan_write" | "game_plan_set" => (PaneTab::Game, "Updating plan"),
        "browser_navigate" => (PaneTab::Browser, "Opening a page"),
        "browser_click" => (PaneTab::Browser, "Clicking"),
        "browser_type" => (PaneTab::Browser, "Typing text"),
        "browser_read_text" | "browser_snapshot" => (PaneTab::Browser, "Reading page"),
        "browser_extract" => (PaneTab::Browser, "Collecting data"),
        "browser_screenshot" => (PaneTab::Browser, "Capturing page"),
        "browser_console" => (PaneTab::Browser, "Reading console"),
        "browser_network" => (PaneTab::Browser, "Reading network"),
        n if n.starts_with("browser_") => (PaneTab::Browser, "Browser tool"),
        n if n.starts_with("mobile_") => (PaneTab::Mobile, "Mobile tool"),
        n if n.starts_with("game_") => (PaneTab::Game, "Game tool"),
        n if n.starts_with("scene_") => (PaneTab::Game, "Editing the scene"),
        // Pictures out of any film: that is no work on a timeline.
        "video_frames" => return None,
        n if n.starts_with("video_") => (PaneTab::Video, super::video_pane::work(n)),
        _ => return None,
    })
}

/// The least room a panel keeps while dividers are dragged: a chat or most
/// tools the theme's minimum, the browser and the phone more so their
/// pages stay usable (UI fixes U15.3).
pub(super) fn panel_min(key: &PanelKey) -> (f32, f32) {
    match key {
        PanelKey::Tool(PaneTab::Browser) => (360., 220.),
        PanelKey::Tool(PaneTab::Mobile) => (300., 360.),
        PanelKey::Tool(PaneTab::Usage) => (320., PANEL_MIN_H),
        PanelKey::Tool(PaneTab::Video) => (380., 300.),
        _ => (PANEL_MIN_W, PANEL_MIN_H),
    }
}

/// A tool's ground: what is shot and cut stands on the same as the chats.
pub(super) fn tool_ground(tab: PaneTab, theme: &Theme) -> gpui::Rgba {
    if tab == PaneTab::Video { theme.bg } else { theme.panel }
}

/// A panel header's left part: icon and title, 16 px in; callers add
/// their buttons at the right.
pub(super) fn header_strip(glyph: Icon, title: SharedString, theme: &Theme) -> gpui::Div {
    header_row()
        .pl(px(PANEL_HEADER_PAD))
        .text_size(px(TEXT_UI))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text)
        .child(icon(glyph).size(px(ICON_SM)).text_color(theme.text_muted))
        .child({
            use bhippi_ui::kit::Ellipsis as _;
            div()
                .id(SharedString::from(format!("panel-title-{title}")))
                .min_w(px(48.))
                .flex_shrink()
                .ellipsis()
                // Long titles (a branch) may be cut; the whole one shows on hover.
                .when(title.chars().count() > 16, |d| {
                    d.tooltip(bhippi_ui::kit::tooltip(title.clone()))
                })
                .child(title)
        })
        .child(div().flex_1().min_w(px(SPACE_XS)))
}

/// The row of a panel's header, still empty.
fn header_row() -> gpui::Div {
    div().flex().flex_none().items_center().gap(px(SPACE_SM)).h(px(PANE_HEADER_H)).pr(px(SPACE_SM))
}

/// The invisible grip over a divider: drag to resize, double-click to
/// even it out.
fn divider_grip(d: Divider, theme: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    let line = d.line();
    let focus_ring = theme.focus_ring;
    let drag = DividerDrag { split: d.split, index: d.index };
    let split = d.split;
    let grip = div()
        .id(SharedString::from(format!("panel-divider-{}-{}", d.split, d.index)))
        .absolute()
        // The grip overlaps the panes' edges: a press on it is its own and
        // never reaches the pane below (a 3D view would turn its model).
        .occlude()
        .hover(move |s| s.bg(gpui::Rgba { a: 0.5, ..focus_ring }))
        .on_drag(drag, |_, _, _, cx| cx.new(|_| NoGhost))
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                this.reset_divider(split, cx);
            }
        }));
    let half = px(-DIVIDER_GRIP / 2.);
    match d.axis {
        Axis::Row => grip
            .left(relative(line.x))
            .ml(half)
            .top(relative(line.y))
            .h(relative(line.h))
            .w(px(DIVIDER_GRIP))
            .cursor(CursorStyle::ResizeColumn),
        Axis::Column => grip
            .top(relative(line.y))
            .mt(half)
            .left(relative(line.x))
            .w(relative(line.w))
            .h(px(DIVIDER_GRIP))
            .cursor(CursorStyle::ResizeRow),
    }
    .into_any_element()
}

/// A pane's scrolling body (`scroller`: `overflow_y_scroll()` and
/// `size_full()`) filling the rest of the pane, with a thin scrollbar.
pub(super) fn pane_scroll(
    key: &str,
    scroller: gpui::Stateful<gpui::Div>,
    theme: &Theme,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> AnyElement {
    let frame = div().flex().flex_col().flex_1().min_w_0().min_h_0();
    bhippi_ui::scrollbar::vertical(key, frame, scroller, theme, window, cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_seen_in_its_panel_whoever_uses_it() {
        use bhippi_protocol::ToolKind;
        let tab = |title: &str, input| works_in(ToolKind::Mcp, title, input).map(|(tab, _)| tab);
        // Claude and Codex, the raw name, and the two forms of others.
        for title in ["bhippi: mobile_tap", "mcp__bhippi__mobile_tap", "bhippi/mobile_tap (MCP)"] {
            assert_eq!(tab(title, None), Some(PaneTab::Mobile), "{title}");
        }
        let through = r#"{"name":"game_play","arguments":{}}"#;
        assert_eq!(tab("bhippi: more_tools", Some(through)), Some(PaneTab::Game));
        assert_eq!(tab("bhippi: video_run", None), Some(PaneTab::Video));
        // Not everything belongs to a panel.
        for title in ["bhippi: video_frames", "bhippi: more_tools", "github: create_issue", "Plan"]
        {
            assert_eq!(tab(title, None), None, "{title}");
        }
        let shell = works_in(ToolKind::Bash, "python game_play.py", None);
        assert_eq!(shell, Some((PaneTab::Terminal, "Shell task")));
    }

    #[test]
    fn every_panel_kind_keeps_a_usable_minimum() {
        for tab in PaneTab::ALL {
            let (w, h) = panel_min(&PanelKey::Tool(tab));
            assert!(w >= PANEL_MIN_W && h >= PANEL_MIN_H, "{tab:?}");
        }
        // A terminal keeps at least 20 columns (about 8 px each, plus padding).
        assert!(panel_min(&PanelKey::Tool(PaneTab::Terminal)).0 >= 20. * 8. + 32.);
        // The browser and the phone need more room than a chat.
        let chat = panel_min(&PanelKey::Chat(1));
        assert!(panel_min(&PanelKey::Tool(PaneTab::Browser)).0 > chat.0);
        assert!(panel_min(&PanelKey::Tool(PaneTab::Mobile)).1 > chat.1);
    }
}
