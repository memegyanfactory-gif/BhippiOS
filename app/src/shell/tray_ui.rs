//! The shell's side of the notification-area icon ([`crate::tray`]): what
//! its clicks and menu do, and keeping its tooltip and badge in step with
//! the chats.

use gpui::{Context, Window};

use super::palette::PaletteAction;
use super::settings::Section;
use super::{QuitTo, Shell};
use crate::tray::{self, TrayEvent};

impl Shell {
    /// Puts Bhippi in the notification area. `background`: this launch
    /// started there (`--background`), with the window not shown yet.
    pub fn start_tray(&mut self, background: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_tray_settings();
        super::settings_pages::refresh_launch_at_signin();
        let Some(events) = tray::start(self.hwnd, !background) else {
            // No icon: a background start must not stay invisible.
            if background {
                self.bring_back(window);
            }
            return;
        };
        self.sync_tray(cx);
        self._subscriptions.push(cx.observe(&self.workspace, |this, _, cx| this.sync_tray(cx)));
        cx.on_app_quit(|_, _| {
            tray::remove();
            async {}
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = this.update_in(cx, |this, window, cx| this.on_tray(event, window, cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Settings › General's two switches, passed to the icon's thread.
    pub(super) fn apply_tray_settings(&self) {
        tray::set_behaviour(
            crate::prefs::minimize_to_tray(&self.store),
            crate::prefs::close_to_tray(&self.store),
        );
    }

    /// The tooltip and the "needs you" dot from the chats.
    fn sync_tray(&self, cx: &Context<Self>) {
        tray::set_status(&tray::status_of(self.workspace.read(cx).chats()));
    }

    /// Shows and focuses the window, wherever it went (hidden, minimised,
    /// or never shown in a background start).
    pub(super) fn bring_back(&mut self, window: &mut Window) {
        super::restore_window(self.hwnd);
        window.activate_window();
        tray::mark_shown();
    }

    /// The window was hidden to the icon: the first time ever, a balloon
    /// says Bhippi is still running.
    pub(super) fn hidden_to_tray(&mut self) {
        if !self.quiet && crate::prefs::take_tray_hint(&self.store) {
            tray::show_hint();
        }
    }

    fn on_tray(&mut self, event: TrayEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TrayEvent::Open => self.bring_back(window),
            TrayEvent::NewChat => {
                self.bring_back(window);
                self.run_palette_action(PaletteAction::NewChat, window, cx);
                self.show_workspace(cx);
            }
            // The bubble opens over whatever is on screen; the window
            // stays where it is.
            TrayEvent::Orchestrator => self.open_orchestrator(cx),
            TrayEvent::MissionControl => {
                self.bring_back(window);
                self.open_mission_control(cx);
            }
            TrayEvent::Settings => {
                self.bring_back(window);
                self.open_settings(Section::General, cx);
            }
            TrayEvent::Quit => self.request_quit(QuitTo::Close, window, cx),
            TrayEvent::Hidden => self.hidden_to_tray(),
            TrayEvent::Failed => {
                // Nothing may stay hidden without an icon to bring it back.
                if !tray::was_shown() {
                    self.bring_back(window);
                }
            }
        }
        cx.notify();
    }
}
