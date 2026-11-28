//! Computer use in the shell: the controller (built from Settings ›
//! Computer use), its events, the in-app "in control" glow and pill with a
//! Stop button, and the Settings page. The glow over other apps is the
//! controller's own overlay windows (see `bhippi_computer::glow`).

use std::sync::PoisonError;
use std::time::Instant;

use bhippi_computer::glow;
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
    /// When control started (the glow's animation runs from here).
    pub since: Option<Instant>,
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
                        ComputerEvent::Controlling { run } => {
                            this.computer.controlling = Some(run);
                            this.computer.since = Some(Instant::now());
                        }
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

    /// Stops computer use now (the stop phrase, the Stop button) and revokes it for the run.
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
        self.computer.since = Some(Instant::now());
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

    /// While the Orchestrator is in control, the app window shows what the
    /// overlay shows over other apps: a green glow round the edges with
    /// two comets travelling round it, and the status pill with Stop. The
    /// smoke run's preview adds a looping click ripple.
    pub(super) fn render_computer_strip(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.computer.controlling.as_ref()?;
        window.request_animation_frame();
        let t = self.computer.since.map_or(0., |s| s.elapsed().as_secs_f32());
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let green = |a: f32| {
            let (r, g, b) = glow::GREEN;
            gpui::Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a }
        };
        let band = glow::GLOW_PX as f32;
        let fade = |angle: f32| {
            gpui::linear_gradient(
                angle,
                gpui::linear_color_stop(green(0.34), 0.),
                gpui::linear_color_stop(green(0.), 1.),
            )
        };
        let mut layer = div()
            .absolute()
            .inset_0()
            .child(div().absolute().top_0().left_0().right_0().h(px(band)).bg(fade(180.)))
            .child(div().absolute().bottom_0().left_0().right_0().h(px(band)).bg(fade(0.)))
            .child(div().absolute().top_0().bottom_0().left_0().w(px(band)).bg(fade(90.)))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(band)).bg(fade(270.)))
            .child(div().absolute().inset_0().border(px(2.)).border_color(green(0.7)));
        // The comets: soft discs of light riding the edge.
        for u in glow::comets(t) {
            for lag in 0..4 {
                let (x, y) = glow::perimeter_point(u - lag as f32 * 0.012, w, h);
                for (radius, alpha) in [(46., 0.10), (26., 0.20), (9., 0.75)] {
                    let radius = radius * (1. - lag as f32 * 0.18);
                    let alpha = alpha * (1. - lag as f32 * 0.24);
                    layer = layer.child(
                        div()
                            .absolute()
                            .left(px(x - radius))
                            .top(px(y - radius))
                            .size(px(radius * 2.))
                            .rounded_full()
                            .bg(green(alpha)),
                    );
                }
            }
        }
        // The preview's click: a ripple that loops.
        if self.computer.demo
            && let Some((radius, alpha)) = glow::ripple((t % 1.4) - 0.2)
        {
            let (x, y) = (w * 0.58, h * 0.52);
            layer = layer
                .child(
                    div()
                        .absolute()
                        .left(px(x - radius))
                        .top(px(y - radius))
                        .size(px(radius * 2.))
                        .rounded_full()
                        .border(px(2.5))
                        .border_color(green(alpha)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x - 5.))
                        .top(px(y - 5.))
                        .size(px(10.))
                        .rounded_full()
                        .bg(green(alpha * 0.9)),
                );
        }
        let pill =
            div()
                .absolute()
                .top(px(super::TITLE_BAR_HEIGHT + 8.))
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
                        .gap_2()
                        .h(px(40.))
                        .pl(px(14.))
                        .pr(px(5.))
                        .rounded_full()
                        .bg(rgba(0x161618ff))
                        .border_1()
                        .border_color(rgba(0xffffff1f))
                        .shadow_lg()
                        .text_size(px(14.))
                        .child(div().size(px(8.)).rounded_full().bg(green(1.)))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xf5f5f7ff))
                                .child(bhippi_computer::BANNER),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgba(0xf5f5f78c))
                                .child(format!("\u{b7}  {}", bhippi_computer::BANNER_HINT)),
                        )
                        .child(
                            div()
                                .id("computer-stop")
                                .ml_2()
                                .h(px(30.))
                                .px(px(16.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .bg(rgba(0xe5484dff))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xffffffff))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xd03b40ff)))
                                .child("Stop")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stop_computer("Stop pressed", cx)
                                })),
                        ),
                );
        Some(layer.child(pill).into_any_element())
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
            "Press Esc three times quickly, say the stop phrase (Settings › Voice; \"Chamunda stop\" by default), or press Stop on the pill to stop it at once; it may not use the PC again in that run.",
            "A green glow runs round the screen and a pill with Stop shows over every app while it is in control, with a ripple where it clicks (all left out of its screenshots).",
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
