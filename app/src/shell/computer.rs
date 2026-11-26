//! Computer use in the shell: the controller (built from Settings ›
//! Computer use), its events, the in-app "in control" strip with a Stop
//! button, and the Settings page. The red frame over other apps is the
//! controller's own overlay window.

use std::sync::PoisonError;

use bhippi_computer::guard::{AllowList, exe_key};
use bhippi_computer::{ALLOW_KEY, ComputerConfig, ComputerEvent, Controller, ENABLED_KEY};
use bhippi_core::SharedStore;
use bhippi_ui::theme::{SPACE_MD, SPACE_XS, TEXT_UI};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, rgba};

use super::settings::{
    Section, button, note, note_row, page, section, setting_block, setting_row, toggle,
};
use super::{Shell, glass};

/// The controller, reading its settings from the store before every action.
pub fn controller(store: SharedStore) -> Controller {
    Controller::new(move || {
        let store = store.lock().unwrap_or_else(PoisonError::into_inner);
        let get = |key: &str| store.get_setting(key).ok().flatten();
        ComputerConfig {
            enabled: get(ENABLED_KEY).is_some_and(|v| v == "on"),
            allow: get(ALLOW_KEY).map(|t| AllowList::from_json(&t)).unwrap_or_default(),
        }
    })
}

/// Computer use as the shell sees it.
#[derive(Default)]
pub struct ComputerState {
    pub controller: Option<Controller>,
    /// The run in control (the strip shows).
    pub controlling: Option<String>,
    /// Why it last stopped, for Settings.
    pub last_stop: Option<String>,
    /// The smoke run's made-up "in control" state.
    demo: bool,
    /// Programs with a window open, read when Settings › Computer use opens.
    pub open_apps: Vec<String>,
}

impl Shell {
    pub fn set_computer(
        &mut self,
        controller: Controller,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let events = controller.events();
        self.computer.controller = Some(controller);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = this.update(cx, |this, cx| {
                    match event {
                        ComputerEvent::Controlling { run } => this.computer.controlling = Some(run),
                        ComputerEvent::Released => this.computer.controlling = None,
                        ComputerEvent::Stopped { reason, .. } => {
                            this.computer.controlling = None;
                            this.computer.last_stop = Some(reason.clone());
                            this.error = Some(
                                format!("Computer use stopped ({reason}). The Orchestrator may not use the PC again in this run.")
                                    .into(),
                            );
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads which programs have a window open, for the allow-list's suggestions.
    pub(super) fn refresh_open_apps(&mut self) {
        self.computer.open_apps = bhippi_computer::top_windows()
            .into_iter()
            .filter_map(|w| w.exe.map(|e| e.to_string_lossy().into_owned()))
            .collect();
    }

    fn computer_setting(&self) -> ComputerConfig {
        ComputerConfig {
            enabled: self.setting(ENABLED_KEY).is_some_and(|v| v == "on"),
            allow: self.setting(ALLOW_KEY).map(|t| AllowList::from_json(&t)).unwrap_or_default(),
        }
    }

    /// Stops computer use now ("Chamunda end", the Stop button) and revokes it for the run.
    pub fn stop_computer(&mut self, reason: &str, cx: &mut Context<Self>) {
        if self.computer.demo {
            self.computer.demo = false;
            self.computer.controlling = None;
        }
        if let Some(controller) = &self.computer.controller {
            controller.stop(reason);
        }
        cx.notify();
    }

    /// The smoke run: the strip as it looks while an agent is in control.
    /// Nothing is captured or sent.
    pub fn demo_computer(&mut self, cx: &mut Context<Self>) {
        self.computer.demo = true;
        self.computer.controlling = Some("demo".into());
        cx.notify();
    }

    /// The smoke run: an allow-list to show in Settings (computer use stays off).
    pub fn demo_allow_list(&mut self, cx: &mut Context<Self>) {
        let mut config = self.computer_setting();
        config.enabled = false;
        config.allow.add("notepad.exe");
        config.allow.add("mspaint.exe");
        self.save_computer(&config, cx);
    }

    /// The red frame and strip while the Orchestrator is in control.
    pub(super) fn render_computer_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.computer.controlling.as_ref()?;
        let frame = div().absolute().inset_0().border(px(4.)).border_color(rgba(0xe5484dff));
        let strip =
            div()
                .absolute()
                .top(px(super::TITLE_BAR_HEIGHT + 4.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("computer-strip")
                        .occlude()
                        .flex()
                        .items_center()
                        .gap_3()
                        .pl_4()
                        .pr_1()
                        .py_1()
                        .rounded_full()
                        .bg(rgba(0xe5484dff))
                        .shadow_lg()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffffffff))
                        .child(div().size(px(8.)).rounded_full().bg(rgba(0xffffffff)))
                        .child(bhippi_computer::BANNER)
                        .child(
                            div()
                                .id("computer-stop")
                                .px_3()
                                .py_1()
                                .rounded_full()
                                .bg(rgba(0xffffffff))
                                .text_color(rgba(0xc0262bff))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xffe4e4ff)))
                                .child("Stop")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stop_computer("Stop pressed", cx)
                                })),
                        ),
                );
        Some(div().absolute().inset_0().child(frame).child(strip).into_any_element())
    }

    fn save_computer(&mut self, config: &ComputerConfig, cx: &mut Context<Self>) {
        self.save_setting(ENABLED_KEY, if config.enabled { "on" } else { "off" });
        self.save_setting(ALLOW_KEY, &config.allow.to_json());
        if !config.enabled {
            self.stop_computer("turned off in Settings", cx);
        }
        cx.notify();
    }

    /// Settings › Computer use.
    pub(super) fn render_computer_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let config = self.computer_setting();
        let on = config.enabled;

        let mut allowed = div().flex().flex_wrap().gap(px(SPACE_XS));
        if config.allow.is_empty() {
            allowed = allowed.child(note(
                "None yet: the Orchestrator can look, but not click or type anywhere.",
            ));
        }
        for name in config.allow.names().to_vec() {
            let remove = name.clone();
            allowed = allowed.child(
                button(SharedString::from(format!("allow-{name}")), format!("{name}  ×")).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let mut config = this.computer_setting();
                        config.allow.remove(&remove);
                        this.save_computer(&config, cx);
                    }),
                ),
            );
        }
        // Suggestions: whatever was open when the page was opened.
        let mut suggestions: Vec<String> = self
            .computer
            .open_apps
            .iter()
            .filter_map(|p| exe_key(p))
            .filter(|k| k.ends_with(".exe") && !config.allow.allows(k) && k != "bhippi.exe")
            .collect();
        suggestions.sort();
        suggestions.dedup();
        let mut add = div().flex().flex_wrap().gap(px(SPACE_XS));
        if suggestions.is_empty() {
            add = add.child(note("No other apps are open."));
        }
        for name in suggestions.into_iter().take(16) {
            let key = name.clone();
            add = add.child(
                button(SharedString::from(format!("allow-add-{name}")), format!("+ {name}"))
                    .border_1()
                    .border_color(glass::edge())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut config = this.computer_setting();
                        config.allow.add(&key);
                        this.save_computer(&config, cx);
                    })),
            );
        }

        let rules = [
            "Press Esc three times quickly, say \"Chamunda end\", or press Stop on the red strip to stop it at once; it may not use the PC again in that run.",
            "A red frame and banner show over every app while it is in control (they are left out of its screenshots).",
            "Clicks, scrolls and keys only reach apps on the list above, checked against the window under the pointer or in front before every action.",
            "It never types into password fields, and never types card numbers. Purchases, sending messages, deleting and system settings must be asked of you first.",
            "Administrator (elevated) windows, UAC prompts and the lock screen stay manual: Windows blocks simulated input there, and Bhippi does not try.",
            "Screenshots cover the primary monitor only, scaled to 1280 px. What is on screen is treated as untrusted data.",
        ];
        let mut rule_list = div().flex().flex_col().gap(px(SPACE_XS));
        for rule in rules {
            rule_list = rule_list.child(
                div()
                    .flex()
                    .gap(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .text_color(glass::muted())
                    .child("•")
                    .child(div().flex_1().child(rule)),
            );
        }

        page(Section::ComputerUse, None)
            .child(section(
                "Control",
                [
                    note_row(
                        "The Orchestrator can operate this PC for tasks with no better route: it \
                         takes screenshots, moves the mouse, clicks and types. It prefers project \
                         tools, then the built-in browser; this comes last.",
                    ),
                    setting_row(
                        "Let the Orchestrator use this PC",
                        "Off by default. Only the Orchestrator gets these tools, never project \
                         chats.",
                        toggle("computer-enabled", on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let mut config = this.computer_setting();
                                config.enabled = !on;
                                this.save_computer(&config, cx);
                            },
                        )),
                    ),
                ],
            ))
            .child(section(
                "Apps",
                [
                    setting_block("Apps it may act on", "Remove one with its ×.", allowed),
                    setting_block("Add an app that is open", "", add),
                ],
            ))
            .child(section(
                "Guard rails",
                std::iter::once(setting_block("Guard rails", "", rule_list)).chain(
                    self.computer
                        .last_stop
                        .clone()
                        .map(|why| note_row(format!("Last stopped: {why}."))),
                ),
            ))
            .into_any_element()
    }
}
