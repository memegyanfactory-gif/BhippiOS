//! Phone mode in the shell: the server's life (Settings › Phone › Phone
//! mode), the QR code, the "Allow this phone?" card, the title bar's
//! "Phone connected" pill with Stop, and the Settings page. The server
//! itself is `bhippi_phone`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_core::{KeyringSecrets, SecretStore};
use bhippi_phone::{
    Bind, CoreHost, DEFAULT_PORT, Devices, ENABLED_KEY, INPUT_KEY, PORT_KEY, PhoneEvent,
    PhoneOptions, PhoneServer, SystemInput, SystemVoice,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, SharedString, canvas, div, point, prelude::*, px,
    rgba, size,
};

use super::settings::{
    Section, button, danger_button, note, note_row, page, section, setting_block, setting_row,
    stepper, toggle,
};
use super::{Shell, glass};

/// How long the title bar says "controlling" after a phone's last input.
const CONTROL_SHOWN: Duration = Duration::from_secs(3);

/// Phone mode as the shell sees it.
#[derive(Default)]
pub struct PhoneState {
    pub server: Option<PhoneServer>,
    /// The QR code: what it holds, its width and its dark modules.
    qr: Option<(String, usize, Vec<bool>)>,
    pub pending: Vec<bhippi_phone::PairRequest>,
    pub connections: Vec<bhippi_phone::Connection>,
    /// When a phone last moved the mouse or typed, and which.
    last_input: Option<(Instant, String)>,
    pub error: Option<String>,
    /// The smoke run's server (loopback only).
    demo: bool,
    /// Reads the Game pane for the phones that watch it.
    pub(super) watching: Option<gpui::Task<()>>,
}

/// This PC's name as Windows knows it.
fn pc_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "This PC".into())
}

fn ago(ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let s = (now - ms).max(0) / 1000;
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}

/// "ABCDEFGH23" → "ABCD-EFGH-23", easier to type.
fn grouped(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

impl Shell {
    /// At start: phone mode comes back on if it was on.
    pub fn start_phone(&mut self, cx: &mut Context<Self>) {
        if self.setting(ENABLED_KEY).as_deref() == Some("on") {
            self.launch_phone(Bind::Lan, cx);
        }
    }

    fn phone_port(&self) -> u16 {
        self.setting(PORT_KEY)
            .and_then(|p| p.parse().ok())
            .filter(|p| *p >= 1024)
            .unwrap_or(DEFAULT_PORT)
    }

    fn launch_phone(&mut self, bind: Bind, cx: &mut Context<Self>) {
        self.stop_phone_server();
        let (hub, orchestrator_dir) = {
            let workspace = self.workspace.read(cx);
            (workspace.hub(), workspace.orchestrator_dir().to_path_buf())
        };
        let Some(data_dir) = crate::diagnostics::data_dir() else {
            self.phone.error = Some("Bhippi's data folder is not known yet.".into());
            return;
        };
        let pc = pc_name();
        let window = self.phone_window(cx);
        let host = Arc::new(CoreHost::new(hub, orchestrator_dir, pc.clone()).with_app(window));
        let voice = Arc::new(SystemVoice::new(
            self.store.clone(),
            super::voice_ui::whisper_model_path(),
            || KeyringSecrets.get(bhippi_voice::settings::DEEPGRAM_SECRET).ok().flatten(),
        ));
        let loopback = bind == Bind::Loopback;
        let options = PhoneOptions {
            dir: data_dir.join("phone"),
            pc_name: pc,
            port: if loopback { 0 } else { self.phone_port() },
            bind,
            input_enabled: self.setting(INPUT_KEY).as_deref() != Some("off"),
        };
        let started = PhoneServer::start(
            options,
            host,
            voice,
            Arc::new(SystemInput),
            Devices::new(self.store.clone()),
        );
        match started {
            Ok((server, events, tap)) => {
                self.workspace.update(cx, |w, _| w.add_phone_tap(tap));
                cx.spawn(async move |this, cx| {
                    while let Ok(event) = events.recv().await {
                        if this.update(cx, |this, cx| this.on_phone_event(event, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                if !loopback {
                    crate::diagnostics::log(&format!(
                        "phone mode on at {}",
                        server
                            .addresses()
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                self.phone.server = Some(server);
                self.phone.error = None;
                self.phone.demo = loopback;
                self.refresh_phone_qr();
            }
            Err(err) => {
                self.phone.error = Some(format!("Phone mode could not start: {err}"));
            }
        }
        cx.notify();
    }

    fn stop_phone_server(&mut self) {
        if let Some(server) = self.phone.server.take() {
            server.stop();
        }
        self.phone.qr = None;
        self.phone.watching = None;
        self.phone.pending.clear();
        self.phone.connections.clear();
        self.phone.last_input = None;
    }

    fn set_phone_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.save_setting(ENABLED_KEY, if on { "on" } else { "off" });
        if on {
            self.launch_phone(Bind::Lan, cx);
        } else {
            self.stop_phone_server();
            crate::diagnostics::log("phone mode off");
        }
        cx.notify();
    }

    /// Phone mode in a few words, for the Orchestrator's `app_state`.
    pub(super) fn phone_summary(&self) -> String {
        let Some(server) = &self.phone.server else { return "off".into() };
        let at = server.url().map(|u| format!(" at {u}")).unwrap_or_default();
        let n = self.phone.connections.len();
        let pending = self.phone.pending.len();
        let mut line = format!("on{at}; {n} phone{} connected", if n == 1 { "" } else { "s" });
        if pending > 0 {
            line.push_str(&format!("; {pending} waiting for Allow"));
        }
        line
    }

    /// The QR code for the current pairing code (made again when it changed).
    fn refresh_phone_qr(&mut self) {
        let Some(url) = self.phone.server.as_ref().and_then(PhoneServer::pairing_url) else {
            self.phone.qr = None;
            return;
        };
        if self.phone.qr.as_ref().is_some_and(|(shown, _, _)| *shown == url) {
            return;
        }
        self.phone.qr = bhippi_phone::qr::modules(&url).map(|(w, dark)| (url, w, dark));
    }

    fn on_phone_event(&mut self, event: PhoneEvent, cx: &mut Context<Self>) {
        let Some(server) = &self.phone.server else { return };
        match event {
            PhoneEvent::Pairing => {
                let before = self.phone.pending.len();
                self.phone.pending = server.pending();
                if self.phone.pending.len() > before {
                    // Someone is waiting at the phone: bring Bhippi up.
                    super::restore_window(self.hwnd);
                }
                self.refresh_phone_qr();
            }
            PhoneEvent::Devices => self.refresh_phone_qr(),
            PhoneEvent::Connections => {
                let before: Vec<String> =
                    self.phone.connections.iter().map(|c| c.device_id.clone()).collect();
                self.phone.connections = server.connections();
                for c in &self.phone.connections {
                    if !before.contains(&c.device_id) && !self.phone.demo {
                        crate::diagnostics::log(&format!("phone connected: {}", c.name));
                    }
                }
            }
            PhoneEvent::Input { device } => {
                self.phone.last_input = Some((Instant::now(), device));
                // Back to "connected" once the phone stops.
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(CONTROL_SHOWN + Duration::from_millis(100))
                        .await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn answer_phone(&mut self, request: &str, allow: bool, cx: &mut Context<Self>) {
        if let Some(server) = &self.phone.server {
            let name = self.phone.pending.iter().find(|r| r.id == request).map(|r| r.name.clone());
            server.answer(request, allow);
            self.phone.pending = server.pending();
            if allow && let Some(name) = name {
                crate::diagnostics::log(&format!("phone paired: {name}"));
            }
        }
        self.refresh_phone_qr();
        cx.notify();
    }

    /// Stop in the title bar: phones may not move the mouse or type until
    /// allowed again.
    fn pause_phone_input(&mut self, paused: bool, cx: &mut Context<Self>) {
        if let Some(server) = &self.phone.server {
            server.set_input_paused(paused);
        }
        self.phone.last_input = None;
        cx.notify();
    }

    /// The smoke run: Settings › Phone with a real QR code from a server on
    /// 127.0.0.1 only (no LAN address, so no firewall prompt), and a
    /// made-up paired phone in the list.
    pub fn demo_phone(&mut self, cx: &mut Context<Self>) {
        let devices = Devices::new(self.store.clone());
        if devices.list().is_empty() {
            devices.add("Pixel 8 · Chrome", "192.168.1.42");
        }
        self.launch_phone(Bind::Loopback, cx);
        self.open_settings(Section::Phone, cx);
    }

    /// The title bar's pill: a phone is connected (and controlling).
    pub(super) fn render_phone_indicator(
        &self,
        theme: &bhippi_ui::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let server = self.phone.server.as_ref()?;
        // Phones wear the colours Bhippi has now.
        server.set_theme(&glass::theme());
        let first = self.phone.connections.first()?;
        let paused = server.input_paused();
        let controlling = !paused
            && self.phone.last_input.as_ref().is_some_and(|(at, _)| at.elapsed() < CONTROL_SHOWN);
        let label = if paused {
            "Phone · control paused".to_string()
        } else if controlling {
            "Phone · controlling mouse".to_string()
        } else if self.phone.connections.len() > 1 {
            format!("{} phones connected", self.phone.connections.len())
        } else {
            format!("Phone connected · {}", first.name)
        };
        let green = glass::accent();
        let hover = theme.bg_active;
        let mut pill = div()
            .id("title-phone")
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .pl_2()
            .pr(px(if controlling || paused { 3. } else { 8. }))
            .rounded_full()
            .bg(theme.bg_hover)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(div().size(px(7.)).rounded_full().bg(if paused {
                theme.text_muted
            } else {
                green
            }))
            .child(icon(Icon::Smartphone).size(px(13.)).text_color(theme.text_muted))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text)
                    .max_w(px(220.))
                    .truncate()
                    .child(label),
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(Section::Phone, cx)));
        if controlling {
            pill = pill.child(
                div()
                    .id("title-phone-stop")
                    .h(px(20.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.danger)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::white())
                    .child("Stop")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.pause_phone_input(true, cx);
                    })),
            );
        } else if paused {
            pill = pill.child(
                div()
                    .id("title-phone-allow")
                    .h(px(20.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(theme.bg_active)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Allow")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.pause_phone_input(false, cx);
                    })),
            );
        }
        Some(pill.into_any_element())
    }

    /// "Allow ‹phone› to use Bhippi?" over the window while a phone waits.
    pub(super) fn render_phone_request(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let request = self.phone.pending.first()?.clone();
        let theme = glass::theme();
        let (allow_id, deny_id) = (request.id.clone(), request.id.clone());
        let card = div()
            .id("phone-request")
            .occlude()
            .w(px(420.))
            .flex()
            .flex_col()
            .gap(px(SPACE_MD))
            .p(px(20.))
            .rounded(px(16.))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .child(
                        div()
                            .size(px(36.))
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme.bg_hover)
                            .child(icon(Icon::Smartphone).size(px(18.)).text_color(theme.text)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("Allow \u{201c}{}\u{201d}?", request.name)),
                            )
                            .child(
                                div()
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .child(format!("From {} on your network", request.address)),
                            ),
                    ),
            )
            .child(div().text_size(px(TEXT_UI)).text_color(theme.text_muted).child(
                "It will see your projects and chats, send messages, talk to the Orchestrator, \
                 and move this PC's mouse and type. Only allow a phone you are holding. You can \
                 remove it any time in Settings \u{203a} Phone.",
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(SPACE_SM))
                    .child(button("phone-deny", "Deny").on_click(
                        cx.listener(move |this, _, _, cx| this.answer_phone(&deny_id, false, cx)),
                    ))
                    .child(
                        button("phone-allow", "Allow")
                            .bg(theme.text)
                            .text_color(theme.bg)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.answer_phone(&allow_id, true, cx)
                            })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .pt(px(super::TITLE_BAR_HEIGHT + 48.))
                .bg(rgba(0x00000066))
                .child(card)
                .into_any_element(),
        )
    }

    /// The QR code, painted module by module on white.
    fn render_qr(&self) -> AnyElement {
        let Some((_, width, dark)) = self.phone.qr.clone() else {
            return div().size(px(196.)).into_any_element();
        };
        let side = 196.;
        div()
            .size(px(side))
            .flex_none()
            .rounded(px(12.))
            .bg(gpui::white())
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        // A quiet zone of three modules on each side.
                        let cells = width as f32 + 6.;
                        let m = f32::from(bounds.size.width) / cells;
                        let black = gpui::black();
                        for (ix, on) in dark.iter().enumerate() {
                            if !*on {
                                continue;
                            }
                            let (x, y) = ((ix % width) as f32 + 3., (ix / width) as f32 + 3.);
                            let origin =
                                point(bounds.origin.x + px(x * m), bounds.origin.y + px(y * m));
                            // A hair larger, so no seams show between modules.
                            window.paint_quad(gpui::fill(
                                Bounds::new(origin, size(px(m + 0.4), px(m + 0.4))),
                                black,
                            ));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// Settings › Phone.
    pub(super) fn render_phone_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.refresh_phone_qr();
        let on = self.setting(ENABLED_KEY).as_deref() == Some("on") || self.phone.demo;
        let input_on = self.setting(INPUT_KEY).as_deref() != Some("off");
        let theme = glass::theme();
        let mut sections = vec![section(
            "Phone mode",
            [
                note_row(
                    "Use Bhippi from your phone on the same Wi-Fi: every project and chat live, \
                     messages and approvals, the Orchestrator by voice, and a trackpad and \
                     keyboard for this PC. No app to install: the phone opens a page Bhippi serves.",
                ),
                setting_row(
                    "Phone mode",
                    "Off by default. Listens on this PC's private network address only, never \
                     the internet.",
                    toggle("phone-enabled", on).on_click(cx.listener(move |this, _, _, cx| {
                        this.set_phone_mode(!on, cx)
                    })),
                ),
            ]
            .into_iter()
            .chain(self.phone.error.clone().map(note_row)),
        )];

        if let Some(server) = &self.phone.server {
            let url = server.url().unwrap_or_default();
            let code = grouped(&server.code());
            let fingerprint = server.fingerprint();
            let fact = |label: &str, value: String| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_muted)
                            .child(label.to_string()),
                    )
                    .child(
                        div().text_size(px(TEXT_UI)).font_weight(FontWeight::MEDIUM).child(value),
                    )
            };
            let details = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .min_w_0()
                .child(fact("Address", url))
                .child(fact("Pairing code", code))
                .child(fact("Certificate", fingerprint))
                .child(div().flex().gap(px(SPACE_SM)).child(
                    button("phone-new-code", "New code").on_click(cx.listener(|this, _, _, cx| {
                        if let Some(server) = &this.phone.server {
                            server.new_code();
                        }
                        this.refresh_phone_qr();
                        cx.notify();
                    })),
                ));
            let steps = div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child("1. Point the phone's camera at the code and open the link.")
                .child("2. The browser warns once about Bhippi's own certificate: tap Advanced, then Proceed.")
                .child("3. Name the phone, tap Pair, and allow it here.")
                .child("The code works once and for 10 minutes.");
            sections.push(section(
                "Pair a phone",
                [setting_block(
                    "Scan with your phone",
                    "The phone must be on the same Wi-Fi as this PC.",
                    div().flex().gap(px(20.)).items_start().child(self.render_qr()).child(
                        div().flex().flex_col().gap(px(SPACE_LG)).child(details).child(steps),
                    ),
                )],
            ));
        }

        let port = self.phone_port();
        sections.push(section(
            "Control",
            [
                setting_row(
                    "Let phones control the mouse and keyboard",
                    "The trackpad and keyboard screens. Chats and voice work either way. A pill \
                     in the title bar shows while a phone is controlling, with Stop.",
                    toggle("phone-input", input_on).on_click(cx.listener(move |this, _, _, cx| {
                        this.save_setting(INPUT_KEY, if input_on { "off" } else { "on" });
                        if let Some(server) = &this.phone.server {
                            server.set_input_enabled(!input_on);
                        }
                        cx.notify();
                    })),
                ),
                setting_row(
                    "Port",
                    "Phones connect to this port (47820 by default; the next free one if taken).",
                    stepper(
                        "phone-port",
                        port.to_string(),
                        54.,
                        cx.listener(move |this, _, _, cx| {
                            this.change_phone_port(port.saturating_sub(1), cx)
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.change_phone_port(port.saturating_add(1), cx)
                        }),
                    ),
                ),
            ],
        ));

        let devices = Devices::new(self.store.clone()).list();
        let mut list = div().flex().flex_col().gap(px(SPACE_SM));
        if devices.is_empty() {
            list = list.child(note("No phones yet. Turn on Phone mode and scan the code."));
        }
        for device in devices {
            let connected = self.phone.connections.iter().any(|c| c.device_id == device.id);
            let id = device.id.clone();
            let status = if connected {
                "Connected now".to_string()
            } else {
                format!("Last seen {} · {}", ago(device.last_seen), device.last_address)
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_MD))
                    .py(px(SPACE_XS))
                    .child(icon(Icon::Smartphone).size(px(16.)).text_color(theme.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(TEXT_UI))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(device.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(TEXT_META))
                                    .text_color(theme.text_muted)
                                    .when(connected, |d| {
                                        d.child(
                                            div().size(px(6.)).rounded_full().bg(glass::accent()),
                                        )
                                    })
                                    .child(status),
                            ),
                    )
                    .child(
                        danger_button(SharedString::from(format!("phone-remove-{id}")), "Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                match &this.phone.server {
                                    Some(server) => server.remove_device(&id),
                                    None => {
                                        Devices::new(this.store.clone()).remove(&id);
                                    }
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        sections.push(section(
            "Paired phones",
            [setting_block(
                "Paired phones",
                "Remembered until removed. Removing one disconnects it at once.",
                list,
            )],
        ));

        let notes = [
            "Windows asks once whether Bhippi may use the network: allow it on private networks only. If phones cannot connect, check Windows Security \u{203a} Firewall \u{203a} Allow an app, and that this Wi-Fi is set to Private, not Public.",
            "To skip the browser's warning, open the phone app's \u{22ef} menu \u{203a} Trust this PC and install Bhippi's certificate (recommended on iPhone). It can only vouch for addresses on private networks.",
            "Talking from the phone uses the speech recognition chosen in Settings \u{203a} Voice; the Orchestrator's spoken reply plays on the phone.",
            "Input is refused while this PC is locked or showing a secure prompt, and held buttons are let go when a phone disconnects.",
        ];
        let mut note_list = div().flex().flex_col().gap(px(SPACE_XS));
        for text in notes {
            note_list = note_list.child(
                div()
                    .flex()
                    .gap(px(SPACE_MD))
                    .text_size(px(TEXT_UI))
                    .text_color(glass::muted())
                    .child("•")
                    .child(div().flex_1().child(text)),
            );
        }
        sections.push(section("Good to know", [setting_block("Good to know", "", note_list)]));

        let mut out = page(Section::Phone, None);
        for s in sections {
            out = out.child(s);
        }
        out.into_any_element()
    }

    fn change_phone_port(&mut self, port: u16, cx: &mut Context<Self>) {
        let port = port.clamp(1024, 65000);
        self.save_setting(PORT_KEY, &port.to_string());
        if self.phone.server.is_some() && !self.phone.demo {
            self.launch_phone(Bind::Lan, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_grouped_for_typing() {
        assert_eq!(super::grouped("ABCDEFGH23"), "ABCD-EFGH-23");
        assert_eq!(super::grouped(""), "");
    }
}
