//! The "Bhippi" menu in the menu bar, and the app-wide Hide and Quit keys.
//! The window has no title bar, so this menu, Ctrl+Q and Alt+F4 are the way out.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, BoxShadow, Context, KeyBinding, SharedString, Window, actions, div, hsla,
    point, prelude::*, px, rgba,
};

use super::settings::Section;
use super::{Shell, glass};

actions!(bhippi, [Quit, Hide]);

/// Registers Ctrl+Q / Alt+F4 (quit) and Ctrl+H (hide). Global, so they work
/// wherever the focus is, including when nothing has it.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("alt-f4", Quit, None),
        KeyBinding::new("ctrl-h", Hide, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| hide_active_window(cx));
}

/// Minimises the Bhippi window (the taskbar brings it back).
pub fn hide_active_window(cx: &mut App) {
    // Deferred: a key action runs while the window is being updated, so it
    // cannot be borrowed again until the dispatch is over.
    cx.defer(|cx| {
        if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });
}

/// How long a click that just closed the menu should keep it from reopening.
const REOPEN_GUARD: Duration = Duration::from_millis(200);

impl Shell {
    pub(super) fn toggle_bhippi_menu(&mut self, cx: &mut Context<Self>) {
        let just_closed = self.menu_closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD);
        if self.menu_open {
            self.menu_open = false;
        } else if !just_closed {
            self.menu_open = true;
            self.picker_open = false;
        }
        cx.notify();
    }

    fn close_bhippi_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu_open {
            self.menu_open = false;
            self.menu_closed_at = Some(Instant::now());
            cx.notify();
        }
    }

    pub(super) fn render_bhippi_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let item = |id: &'static str, label: &'static str, keys: Option<&'static str>| {
            div()
                .id(id)
                .group(id)
                .flex()
                .items_center()
                .justify_between()
                .gap_6()
                .h(px(24.))
                .px(px(10.))
                .mx(px(5.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x3478f6ff)).text_color(rgba(0xffffffff)))
                .child(label)
                .when_some(keys, |row, keys| {
                    row.child(
                        div()
                            .text_color(glass::faint())
                            .group_hover(id, |s| s.text_color(rgba(0xffffffcc)))
                            .child(SharedString::from(keys)),
                    )
                })
        };
        let separator = || div().h(px(1.)).mx(px(12.)).my(px(5.)).bg(rgba(0xffffff1f));

        div()
            .id("bhippi-menu")
            .absolute()
            .top(px(29.))
            .left(px(8.))
            .w(px(232.))
            .py(px(5.))
            .flex()
            .flex_col()
            .rounded(px(9.))
            .bg(rgba(0x26262bf2))
            .border_1()
            .border_color(rgba(0xffffff26))
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.4),
                offset: point(px(0.), px(10.)),
                blur_radius: px(30.),
                spread_radius: px(0.),
            }])
            .text_size(px(13.))
            .text_color(glass::text())
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_bhippi_menu(cx)))
            .child(item("menu-about", "About Bhippi", None).on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu_open = false;
                    this.open_settings(Section::About, cx);
                },
            )))
            .child(separator())
            .child(item("menu-prefs", "Settings…", None).on_click(cx.listener(|this, _, _, cx| {
                this.menu_open = false;
                this.open_settings(Section::General, cx);
            })))
            .child(separator())
            .child(item("menu-hide", "Hide Bhippi", Some("Ctrl+H")).on_click(cx.listener(
                |this, _, window: &mut Window, cx| {
                    this.menu_open = false;
                    cx.notify();
                    window.minimize_window();
                },
            )))
            .child(
                item("menu-quit", "Quit Bhippi", Some("Ctrl+Q"))
                    .on_click(cx.listener(|_, _, _, cx| cx.quit())),
            )
            .into_any_element()
    }
}
