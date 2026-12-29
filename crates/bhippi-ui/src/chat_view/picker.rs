//! The composer's model chip, permission chip and their popovers.
//!
//! Selection logic lives in [`crate::composer::PickerState`]; this module
//! only draws it and turns clicks and key presses into `ChatViewEvent`s.

use bhippi_protocol::PermissionMode;
use gpui::{
    AnyElement, App, Context, Corner, Div, Focusable, FontWeight, Hsla, KeyBinding, KeyDownEvent,
    MouseButton, MouseDownEvent, SharedString, Stateful, Window, actions, anchored, div, hsla,
    point, prelude::*, px, svg,
};

use super::{ChatView, ChatViewEvent};
use crate::composer::{
    MODES, PickerAction, PickerFocus, PickerRow, ProviderOption, ProviderStatus, RowKind,
    SWITCH_HINT, effort_label, mode_index, mode_label,
};
use crate::icons::{Icon, icon};
use crate::kit::{icon_button, tooltip};
use crate::theme::{BUTTON_H, FONT_UI, RADIUS, RADIUS_SM, TEXT_META, TEXT_UI, Theme};

const PICKER_CONTEXT: &str = "BhippiModelPicker";
pub(super) const MODE_CONTEXT: &str = "BhippiModeMenu";
pub(super) const LIMITS_CONTEXT: &str = "BhippiLimitsPopover";
const PICKER_WIDTH: f32 = 560.;
const PICKER_HEIGHT: f32 = 388.;
const MODE_MENU_WIDTH: f32 = 316.;

actions!(bhippi_model_picker, [MenuUp, MenuDown, MenuLeft, MenuRight, MenuConfirm, MenuDismiss]);

/// Binds the picker's keys. Must run after `text_input::init`: the picker's
/// bindings override the search box's own Up/Down/Left/Right/Enter.
pub(super) fn init(cx: &mut App) {
    let in_search = format!("{PICKER_CONTEXT} > BhippiTextInput");
    let mut bindings = Vec::new();
    for context in [in_search.as_str(), PICKER_CONTEXT] {
        bindings.extend([
            KeyBinding::new("up", MenuUp, Some(context)),
            KeyBinding::new("down", MenuDown, Some(context)),
            KeyBinding::new("left", MenuLeft, Some(context)),
            KeyBinding::new("right", MenuRight, Some(context)),
            KeyBinding::new("enter", MenuConfirm, Some(context)),
            KeyBinding::new("escape", MenuDismiss, Some(context)),
        ]);
    }
    bindings.extend([
        KeyBinding::new("up", MenuUp, Some(MODE_CONTEXT)),
        KeyBinding::new("down", MenuDown, Some(MODE_CONTEXT)),
        KeyBinding::new("enter", MenuConfirm, Some(MODE_CONTEXT)),
        KeyBinding::new("escape", MenuDismiss, Some(MODE_CONTEXT)),
        KeyBinding::new("escape", MenuDismiss, Some(LIMITS_CONTEXT)),
    ]);
    cx.bind_keys(bindings);
}

/// Which popover a mouse-down outside it just closed (so the chip that
/// opens it does not immediately reopen it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Popup {
    Picker,
    Modes,
    Limits,
    Quality,
}

// Opening, closing and acting.
impl ChatView {
    /// Opens the model picker with the search box focused.
    pub fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_account = None;
        if self.picker.chip().is_none() {
            return;
        }
        self.picker.open();
        self.search.update(cx, |search, cx| search.clear(cx));
        self.picker_open = true;
        self.mode_menu_open = false;
        self.limits_open = false;
        self.qp.close_menu();
        window.focus(&self.search.focus_handle(cx));
        self.picker_scroll.scroll_to_item(self.picker.highlight());
        cx.notify();
    }

    pub fn is_model_picker_open(&self) -> bool {
        self.picker_open
    }

    /// A press on a chip outside the chat (the Orchestrator's bar): opens
    /// the picker, or closes it.
    pub fn toggle_model_picker(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chip_pressed(Popup::Picker, event, window, cx);
    }

    /// The chosen agent and what its chip says.
    pub fn chosen_model(&self) -> Option<(gpui::SharedString, crate::composer::ChipSummary)> {
        Some((self.picker.choice()?.agent_id.clone(), self.picker.chip()?))
    }

    /// The open picker alone, `width` wide and without a frame, for a host
    /// that shows it somewhere else than over the message box.
    pub fn model_picker(
        &self,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.picker_open.then(|| self.render_picker(width, theme, window, cx))?;
        Some(
            picker
                .border_0()
                .rounded(px(0.))
                .shadow(Vec::new())
                .border_t_1()
                .border_color(theme.border)
                .into_any_element(),
        )
    }

    /// Opens the permission-mode menu.
    pub fn open_mode_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.picker.choice() else { return };
        self.mode_highlight = mode_index(choice.mode);
        self.mode_menu_open = true;
        self.picker_open = false;
        self.limits_open = false;
        self.qp.close_menu();
        window.focus(&self.mode_focus);
        cx.notify();
    }

    pub(super) fn close_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_popup() {
            self.new_account = None;
            self.picker_open = false;
            self.mode_menu_open = false;
            self.limits_open = false;
            self.qp.close_menu();
            self.focus_input(window, cx);
            cx.notify();
        }
    }

    pub(super) fn search_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_string();
        self.picker.set_query(&query);
        self.picker_scroll.scroll_to_item(self.picker.highlight());
        cx.notify();
    }

    pub(super) fn apply_picker_action(
        &mut self,
        action: PickerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PickerAction::Choose { agent_id, model, effort, account } => {
                cx.emit(ChatViewEvent::ChooseModel {
                    agent_id: agent_id.to_string(),
                    model,
                    effort,
                    account: account.map(|id| id.to_string()),
                });
                self.close_popups(window, cx);
            }
            PickerAction::Setup { agent_id } => {
                cx.emit(ChatViewEvent::OpenProviderSetup { agent_id: agent_id.to_string() });
                self.close_popups(window, cx);
            }
            PickerAction::None => {
                window.focus(&self.search.focus_handle(cx));
                self.picker_scroll.scroll_to_item(self.picker.highlight());
                cx.notify();
            }
            PickerAction::Unhandled => cx.propagate(),
        }
    }

    fn choose_mode(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((mode, ..)) = MODES.get(ix) else { return };
        self.picker.set_mode(*mode);
        cx.emit(ChatViewEvent::ChooseMode(*mode));
        self.close_popups(window, cx);
    }

    fn setup(&mut self, agent_id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_picker_action(PickerAction::Setup { agent_id }, window, cx);
    }

    fn menu_up(&mut self, _: &MenuUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_menu(-1, cx);
    }

    fn menu_down(&mut self, _: &MenuDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_menu(1, cx);
    }

    fn move_menu(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.mode_menu_open {
            self.mode_highlight =
                (self.mode_highlight as isize + delta).clamp(0, MODES.len() as isize - 1) as usize;
        } else {
            self.picker.move_by(delta);
            self.picker_scroll.scroll_to_item(self.picker.highlight());
        }
        cx.notify();
    }

    fn menu_left(&mut self, _: &MenuLeft, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.picker.left();
        self.apply_picker_action(action, window, cx);
    }

    fn menu_right(&mut self, _: &MenuRight, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.picker.right();
        self.apply_picker_action(action, window, cx);
    }

    fn menu_confirm(&mut self, _: &MenuConfirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode_menu_open {
            self.choose_mode(self.mode_highlight, window, cx);
        } else {
            let action = self.picker.confirm();
            self.apply_picker_action(action, window, cx);
        }
    }

    pub(super) fn menu_dismiss(
        &mut self,
        _: &MenuDismiss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popups(window, cx);
    }

    /// Mouse-down on a chip: toggles its popover, unless that very mouse-down
    /// just closed it from outside.
    pub(super) fn chip_pressed(
        &mut self,
        popup: Popup,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        cx.emit(ChatViewEvent::Activated);
        if self.dismissed.take() == Some((popup, event.position)) {
            return;
        }
        let open = match popup {
            Popup::Picker => self.picker_open,
            Popup::Modes => self.mode_menu_open,
            Popup::Limits => self.limits_open,
            Popup::Quality => self.qp.menu_open(),
        };
        if open {
            self.close_popups(window, cx);
        } else {
            match popup {
                Popup::Picker => self.open_model_picker(window, cx),
                Popup::Modes => self.open_mode_menu(window, cx),
                Popup::Limits => self.open_limits(window, cx),
                Popup::Quality => self.open_qp_menu(window, cx),
            }
        }
    }

    pub(super) fn dismiss_from_outside(
        &mut self,
        popup: Popup,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Remembered by position, so only this same mouse-down on the chip is ignored.
        self.dismissed = Some((popup, event.position));
        self.close_popups(window, cx);
    }
}

// The composer's second row: the mode chip at the left; the model chip and
// the context ring at the right.
impl ChatView {
    /// "Auto" with a bolt and a chevron: opens the permission-mode menu.
    /// Nothing before a choice is set.
    /// The characters of the mode chip's word and the model chip's name
    /// (with its effort and any "Unavailable" badge), for [`ComposerFit`].
    pub(super) fn chip_chars(&self) -> (usize, usize) {
        let mode = self.picker.choice().map_or(0, |c| mode_label(c.mode).chars().count());
        let model = self.picker.chip().map_or(0, |chip| {
            chip.model.chars().count()
                + chip.effort.as_ref().map_or(0, |e| 1 + effort_label(e).chars().count())
                + if chip.unavailable { 14 } else { 0 }
        });
        (mode, model)
    }

    pub(super) fn render_mode_chip(
        &self,
        label: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let choice = self.picker.choice()?;
        let mode = choice.mode;
        let bypass = mode == PermissionMode::FullAuto;
        let color = if bypass { theme.warn } else { theme.text_muted };
        Some(
            crate::focus::tab_stop(
                control("mode-chip", self.mode_menu_open, theme),
                theme.focus_ring,
            )
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                if event.is_keyboard() {
                    this.open_mode_menu(window, cx);
                }
            }))
            .text_color(color)
            .child(icon(Icon::Zap).size(px(13.)).text_color(color))
            .when(label, |chip| chip.child(mode_label(mode)))
            .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_faint))
            .tooltip(tooltip(format!("Permission mode: {}", mode_label(mode))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.chip_pressed(Popup::Modes, event, window, cx)
                }),
            ),
        )
    }

    /// "Opus 5.5 Medium" with the provider's logo and a chevron: opens the
    /// model picker (with its effort column). Nothing before a choice is set.
    pub(super) fn render_model_chip(
        &self,
        label: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let chip = self.picker.chip()?;
        let agent_id = self.picker.choice().map(|c| c.agent_id.to_string()).unwrap_or_default();
        Some(
            crate::focus::tab_stop(
                control("model-chip", self.picker_open, theme),
                theme.focus_ring,
            )
            // Enter or Space on the focused chip opens it, as a press does.
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                if event.is_keyboard() {
                    this.open_model_picker(window, cx);
                }
            }))
            // The last to give way when the row is short of room.
            .flex_shrink()
            .min_w_0()
            .overflow_hidden()
            .child(chat_mark(&agent_id, Some(&chip.model), 14., theme))
            .when(label, |row| {
                row.child(
                    div()
                        .min_w_0()
                        .max_w(px(200.))
                        .truncate()
                        .text_color(theme.text)
                        .child(chip.model.clone()),
                )
                .when_some(chip.effort.clone(), |row, effort| {
                    row.child(
                        div().flex_none().text_color(theme.text_muted).child(effort_label(&effort)),
                    )
                })
                .when(chip.unavailable, |row| row.child(badge("Unavailable", theme.danger)))
            })
            .when(!label && chip.unavailable, |row| {
                row.child(div().flex_none().size(px(6.)).rounded_full().bg(theme.danger))
            })
            .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_faint))
            .tooltip(tooltip(if chip.unavailable {
                format!(
                    "{} isn't available · pick another provider to continue",
                    chip.provider_name
                )
            } else {
                format!("{} · choose a model and effort", chip.provider_name)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.chip_pressed(Popup::Picker, event, window, cx)
                }),
            ),
        )
    }

    /// The open popover above the composer box: the model picker at its
    /// right edge, the mode menu at its left.
    pub(super) fn render_popover(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (popover, left) = if self.picker_open {
            // In the small host it is as wide as the message box.
            let room = self.composer_w.get();
            let width =
                if self.compact && room > 0. { room.min(PICKER_WIDTH) } else { PICKER_WIDTH };
            (self.render_picker(width, theme, window, cx).into_any_element(), false)
        } else if self.mode_menu_open {
            (self.render_mode_menu(theme, cx).into_any_element(), true)
        } else {
            return None;
        };
        Some(
            div()
                .absolute()
                .top_0()
                .when(left, |d| d.left_0())
                .when(!left, |d| d.right_0())
                .w(px(0.))
                .h(px(0.))
                .child(
                    crate::layer(
                        anchored()
                            .anchor(if left { Corner::BottomLeft } else { Corner::BottomRight })
                            .offset(point(px(0.), px(-8.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(popover),
                    )
                    .with_priority(1),
                )
                .into_any_element(),
        )
    }
}

/// A plain text button under the composer: no border, a subtle hover background.
fn control(id: &'static str, open: bool, theme: &Theme) -> Stateful<Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(26.))
        .px(px(8.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .when(open, |chip| chip.bg(theme.bg_hover))
        .when(!open, |chip| chip.hover(move |s| s.bg(hover_bg)))
}

// The model picker.
impl ChatView {
    fn render_picker(
        &self,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // "+ Account": the form takes the picker's place.
        if let Some(form) = self.render_new_account(width, theme, cx) {
            return form;
        }
        let tab = self.picker.tab();
        let provider = self.picker.providers().get(tab).cloned();
        let searching = !self.picker.query().trim().is_empty();
        let rows = self.picker.rows();

        let rail = div()
            .flex()
            .flex_col()
            .flex_none()
            .id("provider-rail")
            .items_center()
            .gap_1()
            .w(px(56.))
            .py_2()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.bg_sidebar)
            .children(
                self.picker
                    .providers()
                    .iter()
                    .enumerate()
                    // Only what is installed (see `PickerState::tab_shown`),
                    // and one mark per agent: its accounts are rows beside
                    // the models (`picker_accounts.rs`).
                    .filter(|(ix, provider)| {
                        self.picker.tab_shown(*ix)
                            && self.picker.providers().iter().position(|p| p.id == provider.id)
                                == Some(*ix)
                    })
                    .map(|(ix, provider)| self.rail_tile(ix, provider, theme, cx)),
            );

        let favorites_mode = self.picker.favorites_across_providers();
        let header_text = match (&provider, searching, favorites_mode) {
            (_, true, _) => "Models from all providers".to_string(),
            (_, false, true) => "Favorite models · all providers".to_string(),
            (Some(provider), false, false) => provider.name.to_string(),
            (None, false, false) => String::new(),
        };
        // Whose models these are, its accounts as round marks, and the stars.
        let plain = !searching && !favorites_mode;
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(48.))
            .pl_4()
            .pr_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(header_text),
            )
            .children(plain.then(|| self.render_accounts(theme, cx)).flatten())
            .child(
                icon_button(
                    "picker-favorites-across-providers",
                    if favorites_mode { Icon::StarFilled } else { Icon::Star },
                    favorites_mode,
                    theme,
                )
                .tooltip(tooltip(if favorites_mode {
                    "Show all models"
                } else {
                    "Show favorite models of every provider"
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.picker.toggle_favorites_across_providers();
                    cx.notify();
                })),
            );

        let list_body = if !rows.is_empty() {
            let list = div()
                .id("picker-list")
                .flex()
                .flex_col()
                .size_full()
                .px_1p5()
                .pb_1p5()
                .overflow_y_scroll()
                .track_scroll(&self.picker_scroll)
                .children(
                    rows.iter().enumerate().map(|(ix, row)| self.model_row(ix, row, theme, cx)),
                );
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(list)
                .children(crate::scrollbar::for_handle(
                    "picker-bar",
                    crate::scrollbar::Axis::Vertical,
                    &self.picker_scroll,
                    theme,
                    window,
                    cx,
                ))
                .into_any_element()
        } else if !searching
            && let Some(p) = provider.as_ref().filter(|p| p.id == super::OPEN_MODELS)
        {
            self.status_panel(p, theme, cx).into_any_element()
        } else if searching || provider.as_ref().is_none_or(|p| p.status.is_ready()) {
            empty_state("No models found", theme).into_any_element()
        } else if let Some(provider) = &provider {
            self.status_panel(provider, theme, cx).into_any_element()
        } else {
            div().into_any_element()
        };

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .h(px(40.))
                    .px_4()
                    .child(icon(Icon::Search).size(px(14.)).text_color(theme.text_faint))
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .child(div().flex().flex_1().min_h_0().child(list_body))
            .children(self.effort_bar(theme, cx))
            .when_some(self.picker_footer(provider.as_ref(), theme, cx), |main, footer| {
                main.child(footer)
            });

        div()
            .id("model-picker")
            .key_context(PICKER_CONTEXT)
            .on_action(cx.listener(Self::menu_up))
            .on_action(cx.listener(Self::menu_down))
            .on_action(cx.listener(Self::menu_left))
            .on_action(cx.listener(Self::menu_right))
            .on_action(cx.listener(Self::menu_confirm))
            .on_action(cx.listener(Self::menu_dismiss))
            .on_mouse_down_out(cx.listener(|this, event, window, cx| {
                this.dismiss_from_outside(Popup::Picker, event, window, cx)
            }))
            .occlude()
            .cursor_default()
            .flex()
            .w(px(width))
            .h(px(PICKER_HEIGHT))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_lg()
            .overflow_hidden()
            .font_family(FONT_UI)
            .text_size(px(TEXT_UI))
            .text_color(theme.text)
            .child(rail)
            .child(main)
    }

    fn rail_tile(
        &self,
        ix: usize,
        provider: &ProviderOption,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        // The agent's mark stands for all its accounts: it is lit while
        // any of them is open, and shows that one's usage.
        let tab = self.picker.tab();
        let open = self.picker.providers().get(tab).filter(|p| p.id == provider.id);
        let selected = open.is_some();
        // A click goes to the chat's own account of this agent, else the first.
        let target = self
            .picker
            .current_provider()
            .filter(|current| self.picker.providers()[*current].id == provider.id)
            .unwrap_or(ix);
        let accounts = self.picker.providers().iter().filter(|p| p.id == provider.id).count();
        let provider = open.unwrap_or(provider);
        let enabled = self.picker.tab_enabled(ix);
        let rail_focused = self.picker.focus() == PickerFocus::Rail;
        let name = match &provider.account {
            Some(_) => format!("{} · {accounts} accounts", provider.name),
            None => provider.name.to_string(),
        };
        let hint = if !enabled {
            name.clone()
        } else {
            match &provider.status {
                ProviderStatus::Ready => match &provider.update {
                    Some(version) => format!("{name} · update {version} available"),
                    None => name.clone(),
                },
                ProviderStatus::NotInstalled { .. } => format!("{name}: not installed"),
                ProviderStatus::SignedOut => format!("{name}: signed out"),
                ProviderStatus::Error(message) => format!("{name} isn't working: {message}"),
            }
        };
        // The tile's own usage: a ring round its mark, filled to its
        // fullest limit window.
        let now = bhippi_protocol::now_ms() / 1000;
        let fullest = provider.usage.as_ref().and_then(|u| u.0.most_used(now));
        let hint = match fullest {
            Some(window) => format!("{hint} \u{b7} {}", crate::limits::ring_hint(window, now)),
            None => hint,
        };
        let hover = theme.bg_hover;
        let tile = div()
            .id(("rail-tile", ix))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(38.))
            .rounded(px(RADIUS))
            .when(selected, |tile| tile.bg(theme.bg_active))
            .when(selected && rail_focused, |tile| tile.border_1().border_color(theme.accent))
            .when(enabled && !selected, |tile| tile.cursor_pointer().hover(move |s| s.bg(hover)))
            .when(!enabled, |tile| tile.cursor_not_allowed())
            .child(
                div()
                    .when(!provider.status.is_ready() || !enabled, |mark| mark.opacity(0.4))
                    .child(provider_mark(
                        &provider.name,
                        if fullest.is_some() { 22. } else { 26. },
                        theme,
                    )),
            )
            .when_some(fullest, |tile, window| {
                let pct = window.used_at(now);
                tile.child(
                    svg()
                        .path(crate::icons::ring_track_path())
                        .absolute()
                        .size(px(34.))
                        .text_color(theme.bg_active),
                )
                .child(
                    svg()
                        .path(crate::icons::ring_path(bhippi_protocol::percent_floor(pct)))
                        .absolute()
                        .size(px(34.))
                        .text_color(crate::limits::level_color(pct, theme)),
                )
            })
            .when(provider.update.is_some(), |tile| {
                tile.child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .right(px(3.))
                        .size(px(8.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.bg_sidebar)
                        .bg(theme.accent),
                )
            })
            .tooltip(tooltip(hint))
            .on_click(cx.listener(move |this, _, window, cx| {
                if selected {
                    return;
                }
                if this.picker.select_tab(target) {
                    this.search.update(cx, |search, cx| search.clear(cx));
                    this.picker.set_query("");
                }
                this.apply_picker_action(PickerAction::None, window, cx);
            }));
        div()
            .relative()
            .flex()
            .justify_center()
            .w_full()
            .when(selected, |row| {
                row.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(10.))
                        .w(px(3.))
                        .h(px(18.))
                        .rounded_r(px(2.))
                        .bg(theme.accent),
                )
            })
            .child(tile)
    }

    fn model_row(
        &self,
        ix: usize,
        row: &PickerRow,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let providers = self.picker.providers();
        let provider = &providers[row.provider];
        let searching = !self.picker.query().trim().is_empty();
        let query = self.picker.query().trim();
        let model = self.picker.model(row);
        let (name, secondary): (String, String) = match row.kind {
            RowKind::Default => {
                ("Default".into(), format!("{} picks its own model", provider.name))
            }
            RowKind::Model(_) => {
                let model = model.expect("model row");
                let local = crate::composer::on_this_pc(model);
                let detail = if local {
                    crate::composer::local_source(model).to_string()
                } else {
                    model.description.clone().unwrap_or_else(|| model.id.clone())
                };
                let secondary =
                    if searching { format!("{} · {detail}", provider.name) } else { detail };
                // "Default (recommended)": which model that is stands beside it.
                let name = if model.is_default && model.display_name.starts_with("Default") {
                    "Default".to_string()
                } else if local {
                    crate::composer::model_label(model)
                } else {
                    model.display_name.clone()
                };
                (name, secondary)
            }
            RowKind::Custom if query.is_empty() => {
                ("Use model id…".into(), "Type a model id in the search box".into())
            }
            RowKind::Custom => {
                (format!("Use “{query}”"), format!("Custom model id for {}", provider.name))
            }
        };
        let maker = model
            .filter(|_| provider.id.as_ref() == "open-models")
            .and_then(|_| crate::logos::chat_logo("open-models", Some(&name)));
        // The model's own limit, when its provider reports one.
        let now = bhippi_protocol::now_ms() / 1000;
        let own_limit = provider
            .usage
            .as_ref()
            .filter(|_| matches!(row.kind, RowKind::Model(_)))
            .and_then(|usage| super::picker_accounts::model_window(&usage.0, &name));
        let marked_default = model.is_some_and(|model| model.is_default) && name != "Default";
        let highlighted = ix == self.picker.highlight() && row.enabled;
        let list_focused = self.picker.focus() != PickerFocus::Rail;
        let current = self.picker.is_current(row);
        let favorite = self.picker.is_favorite(row);
        let star_row = row.clone();
        let hover = theme.bg_hover;
        // Filled (amber) on favourites; an outline on the highlighted row to add one.
        let star = (model.is_some() && (favorite || highlighted)).then(|| {
            div()
                .id(("model-star", ix))
                .flex_none()
                .p_1()
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(tooltip(if favorite {
                    "Remove from favourites"
                } else {
                    "Add to favourites"
                }))
                .child(
                    icon(if favorite { Icon::StarFilled } else { Icon::Star })
                        .size(px(14.))
                        .text_color(if favorite { theme.warn } else { theme.text_faint }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some((agent_id, model_id)) = this.picker.toggle_favorite(&star_row) {
                        cx.emit(ChatViewEvent::ToggleFavoriteModel {
                            agent_id: agent_id.to_string(),
                            model_id,
                        });
                    }
                    cx.notify();
                }))
        });

        div()
            .id(("model-row", ix))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_2()
            .rounded(px(RADIUS_SM))
            .when(highlighted, |r| r.bg(if list_focused { theme.bg_hover } else { theme.bg }))
            .when(!row.enabled, |r| r.opacity(0.45).cursor_not_allowed())
            .when(row.enabled, |r| r.cursor_pointer())
            .child(div().flex_none().w(px(14.)).text_color(theme.accent).when(current, |check| {
                check.child(icon(Icon::Check).size(px(14.)).text_color(theme.accent))
            }))
            // Open models come from many makers: each shows its own.
            .children(maker.map(|logo| logo.on_tile(18.)))
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(name))
            .when(marked_default, |line| line.child(badge("default", theme.text_faint)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child(secondary),
            )
            .children(star)
            .children(own_limit.map(|window| {
                div()
                    .id(("model-ring", ix))
                    .flex_none()
                    .tooltip(tooltip(crate::limits::ring_hint(window, now)))
                    .child(super::picker_accounts::usage_ring(window, now, 20., theme))
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.picker.highlight() != ix {
                    this.picker.hover_row(ix);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                let action = this.picker.choose_row(ix);
                this.apply_picker_action(action, window, cx);
            }))
    }

    /// How hard the model thinks: every level of it in one row under the
    /// list, so none is ever out of sight.
    fn effort_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (row_ix, row) = self.picker.effort_row()?;
        let efforts = self.picker.efforts_of(&row);
        if efforts.is_empty() {
            return None;
        }
        let now = self.picker.effort_for(&row);
        let level = bhippi_protocol::split_effort(now.as_deref()).0.map(str::to_owned);
        let chosen = self.picker.is_current(&row).then_some(level);
        let levels = efforts.len();
        let focused = self.picker.focus() == PickerFocus::Effort;
        let hover = theme.bg_hover;
        let model = self.picker.model(&row).map(crate::composer::model_label).unwrap_or_default();
        let pills = efforts.into_iter().enumerate().map(|(ix, effort)| {
            let lit = chosen.as_ref() == Some(&effort);
            let label = effort.as_deref().map_or_else(|| "Auto".to_string(), effort_label);
            let hint = match effort.as_deref() {
                None => format!("{model} decides how long to think"),
                Some("max") => "The deepest thinking. Uses your limits much faster".to_string(),
                Some(_) => format!("{label} effort for {model}"),
            };
            div()
                .id(("effort", ix))
                .flex()
                .flex_none()
                .items_center()
                .h(px(26.))
                .px(px(9.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if focused && ix == self.picker.effort_highlight() {
                    theme.focus_ring.into()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .text_color(if lit { theme.text } else { theme.text_muted })
                .when(lit, |pill| pill.bg(theme.bg_active).font_weight(FontWeight::MEDIUM))
                .when(!lit, |pill| pill.hover(move |s| s.bg(hover)))
                .tooltip(tooltip(hint))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let action = this.picker.choose_effort(row_ix, ix);
                    this.apply_picker_action(action, window, cx);
                }))
        });
        let label = |text: &'static str| {
            div().flex_none().w(px(76.)).pl_2().text_color(theme.text_muted).child(text)
        };
        let ultracode = self.picker.ultracode_of(&row).map(|on| {
            let on = on && self.picker.is_current(&row);
            div()
                .id("ultracode")
                .flex()
                .items_center()
                .h(px(32.))
                .pr_2()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if focused && self.picker.effort_highlight() == levels {
                    theme.focus_ring.into()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(tooltip("Works with any effort. Uses your limits much faster"))
                .child(label("Ultracode"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .pl(px(9.))
                        .text_color(theme.text_faint)
                        .child("For big tasks: plans, then runs many agents at once"),
                )
                .child(switch(on, theme))
                // Stays open, so the switch is seen to turn.
                .on_click(cx.listener(move |this, _, _, cx| {
                    let action = this.picker.choose_effort(row_ix, levels);
                    if let PickerAction::Choose { agent_id, model, effort, account } = action {
                        cx.emit(ChatViewEvent::ChooseModel {
                            agent_id: agent_id.to_string(),
                            model,
                            effort,
                            account: account.map(|id| id.to_string()),
                        });
                        cx.notify();
                    }
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(2.))
                .p(px(6.))
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(TEXT_META))
                .child(
                    div()
                        .flex()
                        .items_center()
                        // In line with the switch, which has a border.
                        .pl(px(1.))
                        .child(label("Effort"))
                        .child(div().flex().flex_1().flex_wrap().gap(px(2.)).children(pills)),
                )
                .children(ultracode),
        )
    }

    /// The panel shown instead of models for a provider that is not ready.
    fn status_panel(
        &self,
        provider: &ProviderOption,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = &provider.name;
        let (title, body, button) = match &provider.status {
            ProviderStatus::NotInstalled { .. } if provider.id == super::OPEN_MODELS => (
                "OpenCode is missing".to_string(),
                super::OPEN_MODELS_NEED.to_string(),
                "Get OpenCode".to_string(),
            ),
            ProviderStatus::NotInstalled { install_page } => (
                format!("{name} isn't installed"),
                format!("Get it from {install_page}, then reopen this menu."),
                format!("Install {name}"),
            ),
            ProviderStatus::SignedOut => (
                format!("{name} is signed out"),
                format!("Sign in to {name} from its Settings page, then come back."),
                "Sign in".to_string(),
            ),
            // Installed, but it failed when asked for its models.
            ProviderStatus::Error(message) => {
                (format!("{name} isn't working"), message.to_string(), "Open settings".to_string())
            }
            ProviderStatus::Ready if provider.id == super::OPEN_MODELS => (
                "No open models yet".to_string(),
                "Models you download, and those of LM Studio and Ollama while they run, are listed here.".to_string(),
                "Get models".to_string(),
            ),
            ProviderStatus::Ready => return div(),
        };
        let agent_id = provider.id.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap_2()
            .px_8()
            .pb_4()
            .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(title))
            .child(
                div()
                    .text_center()
                    .text_size(px(TEXT_META))
                    .line_height(px(18.))
                    .text_color(theme.text_muted)
                    .child(body),
            )
            .child(
                div()
                    .id("provider-setup")
                    .mt_1()
                    .flex()
                    .items_center()
                    .h(px(BUTTON_H))
                    .px_3()
                    .rounded(px(RADIUS_SM))
                    .bg(theme.text)
                    .text_color(theme.bg)
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .child(button)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.setup(agent_id.clone(), window, cx)
                    })),
            )
    }

    /// The update notice and the locked-provider hint, if any.
    fn picker_footer(
        &self,
        provider: Option<&ProviderOption>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let searching = !self.picker.query().trim().is_empty();
        let update = provider
            .filter(|_| !searching)
            .and_then(|p| p.update.clone().map(|version| (p.id.clone(), version)));
        // Only said where it matters: on the tab of another provider.
        let own = self.picker.choice().map(|c| &c.agent_id);
        let hands_over =
            self.picker.is_started() && !searching && provider.is_some_and(|p| Some(&p.id) != own);
        if update.is_none() && !hands_over {
            return None;
        }
        let link = theme.link;
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(34.))
                .px_4()
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .when_some(update, |footer, (agent_id, version)| {
                    footer.child(format!("Update available: {version}")).child(
                        div()
                            .id("provider-update")
                            .text_color(link)
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child("Update")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.setup(agent_id.clone(), window, cx)
                            })),
                    )
                })
                .child(div().flex_1())
                .when(hands_over, |footer| {
                    footer.child(div().text_color(theme.text_faint).child(SWITCH_HINT))
                }),
        )
    }
}

// The permission-mode menu.
impl ChatView {
    fn render_mode_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let current = self.picker.choice().map(|choice| choice.mode).unwrap_or_default();
        let hover = theme.bg_hover;
        div()
            .id("mode-menu")
            .key_context(MODE_CONTEXT)
            .track_focus(&self.mode_focus)
            .on_action(cx.listener(Self::menu_up))
            .on_action(cx.listener(Self::menu_down))
            .on_action(cx.listener(Self::menu_confirm))
            .on_action(cx.listener(Self::menu_dismiss))
            // The number keys pick a row while the menu is open.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if let Some(n) = key.parse::<usize>().ok().filter(|n| (1..=MODES.len()).contains(n))
                {
                    cx.stop_propagation();
                    this.choose_mode(n - 1, window, cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event, window, cx| {
                this.dismiss_from_outside(Popup::Modes, event, window, cx)
            }))
            .occlude()
            .cursor_default()
            .flex()
            .flex_col()
            .gap_0p5()
            .w(px(MODE_MENU_WIDTH))
            .p_1p5()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_lg()
            .font_family(FONT_UI)
            .text_color(theme.text)
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .pb_1()
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_faint)
                    .child("Mode"),
            )
            .children(MODES.iter().enumerate().map(|(ix, (mode, label, detail))| {
                let highlighted = ix == self.mode_highlight;
                div()
                    .id(("mode", ix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(7.))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .when(highlighted, |r| r.bg(hover))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.mode_highlight != ix {
                            this.mode_highlight = ix;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(TEXT_UI))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(*label),
                                    )
                                    // The first mode is the recommended one.
                                    .when(ix == 0, |row| {
                                        row.child(
                                            div()
                                                .px_1p5()
                                                .rounded(px(4.))
                                                .bg(hover)
                                                .text_size(px(TEXT_META))
                                                .text_color(theme.text_muted)
                                                .child("Recommended"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(*detail),
                            ),
                    )
                    .child(div().flex_none().w(px(16.)).when(*mode == current, |check| {
                        check.child(icon(Icon::Check).size(px(15.)).text_color(theme.text))
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(12.))
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child((ix + 1).to_string()),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose_mode(ix, window, cx)),
                    )
            }))
    }
}

/// Two-letter marks for the agents Bhippi knows, so similar names stay apart
/// (Claude Code / Codex, Grok / Gemini). Unknown agents use their initials.
fn mark_text(name: &str) -> String {
    let known = [
        ("claude", "Cl"),
        ("codex", "Cx"),
        ("opencode", "Oc"),
        ("antigravity", "Ag"),
        ("grok", "Gk"),
        ("kimi", "Ki"),
        ("gemini", "Ge"),
        ("demo", "De"),
    ];
    let lower = name.to_lowercase();
    if let Some((_, mark)) = known.iter().find(|(key, _)| lower.starts_with(key)) {
        return (*mark).to_string();
    }
    let mut letters =
        name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    match (letters.next(), letters.next()) {
        (Some(a), Some(b)) => format!("{}{}", a.to_uppercase(), b.to_lowercase()),
        (Some(a), None) => a.to_uppercase().to_string(),
        _ => "?".into(),
    }
}

/// The provider's logo on a rounded tile, or a short letter mark when Bhippi has no logo for it.
pub fn provider_mark(name: &str, size: f32, theme: &Theme) -> gpui::AnyElement {
    chat_mark(name, None, size, theme)
}

/// The same for a chat: an open model has the logo of who made it.
pub fn chat_mark(name: &str, model: Option<&str>, size: f32, theme: &Theme) -> gpui::AnyElement {
    if let Some(logo) = crate::logos::chat_logo(name, model) {
        return logo.on_tile(size).into_any_element();
    }
    let letter = mark_text(name);
    // FNV-1a over the name: a stable hue per provider.
    let hash = name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let hue = hash % 360;
    let dark = theme.bg.r < 0.5;
    let bg = hsla(hue as f32 / 360., 0.32, if dark { 0.42 } else { 0.46 }, 1.);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.28))
        .bg(bg)
        .text_color(gpui::white())
        .text_size(px(size * if letter.chars().count() > 1 { 0.42 } else { 0.56 }))
        .line_height(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letter)
        .into_any_element()
}

/// A small on/off switch.
fn switch(on: bool, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(28.))
        .h(px(16.))
        .p(px(2.))
        .rounded_full()
        .bg(if on { theme.accent } else { theme.bg_active })
        .when(on, |d| d.justify_end())
        .child(div().size(px(12.)).rounded_full().bg(if on {
            theme.popover
        } else {
            theme.text_muted
        }))
}

fn badge(label: &'static str, color: gpui::Rgba) -> impl IntoElement {
    let color: Hsla = color.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(16.))
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(color.opacity(0.5))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(color)
        .child(label)
}

fn empty_state(message: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .pb_6()
        .text_size(px(TEXT_UI))
        .text_color(theme.text_muted)
        .child(message)
}

#[cfg(test)]
mod mark_tests {
    use super::mark_text;

    #[test]
    fn similar_agents_get_different_marks() {
        assert_eq!(mark_text("Claude Code"), "Cl");
        assert_eq!(mark_text("Codex"), "Cx");
        assert_eq!(mark_text("Grok Build"), "Gk");
        assert_eq!(mark_text("Gemini CLI"), "Ge");
        assert_eq!(mark_text("My Agent"), "Ma");
        assert_eq!(mark_text("solo"), "S");
        assert_eq!(mark_text(""), "?");
    }
}
