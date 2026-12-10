//! The first-run welcome screen, laid out like Nexa's: the Branch B mark,
//! "Welcome to Bhippi OS", one line about the app, a big Get started
//! button with a quiet line under it, two small links (Agents, Appearance),
//! and the name and version in the footer. It covers the whole window
//! (with its own title bar) until Get started is pressed, which is
//! remembered; then it goes to Settings › Providers when no agent can run
//! chats yet, else to the home screen.

use bhippi_store::Store;
use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::{
    CARD_PAD, ICON_SM, RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_DISPLAY,
    TEXT_META, TEXT_UI, Theme, WELCOME_BUTTON_H, WELCOME_BUTTON_W, WELCOME_MARK, mix,
};
use gpui::{
    AnyElement, Context, FontWeight, SharedString, Window, WindowControlArea, deferred, div, img,
    prelude::*, px,
};

use super::settings::Section;
use super::top_bar::{BarMenu, MENU_W, window_control};
use super::{Shell, TITLE_BAR_HEIGHT, art};

/// The setting that remembers Get started was pressed.
pub const WELCOME_DONE_KEY: &str = "welcome_done";

/// Whether the welcome screen still shows, from the saved setting.
pub fn should_show(store: &Store) -> bool {
    store.get_setting(WELCOME_DONE_KEY).ok().flatten().as_deref() != Some("1")
}

/// Remembers that Get started was pressed.
pub fn mark_done(store: &Store) -> bhippi_store::Result<()> {
    store.set_setting(WELCOME_DONE_KEY, "1")
}

/// Where Get started goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Settings › Providers: install or sign in an agent first.
    Providers,
    /// The home screen: an agent can run chats already.
    Home,
}

/// Get started's destination: Providers until some agent can run chats.
pub fn next_screen(agent_ready: bool) -> Next {
    if agent_ready { Next::Home } else { Next::Providers }
}

/// The version the footer shows.
pub fn version_label() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

impl Shell {
    /// The smoke run's `welcome` screen (nothing is saved).
    pub fn demo_welcome(&mut self, cx: &mut Context<Self>) {
        self.welcome = true;
        cx.notify();
    }

    /// Get started: remembered, then the intro tour (once), then
    /// Providers or home.
    fn finish_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.welcome = false;
        self.bar_menu = None;
        let saved =
            mark_done(&self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if let Err(err) = saved {
            self.error = Some(format!("Could not save: {err}").into());
        }
        let ready =
            self.provider_agents(cx).iter().any(|agent| self.provider_state(agent, cx).connected());
        let next = next_screen(ready);
        let tour = super::tour::should_show(
            &self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if tour {
            self.open_tour(Some(next), window, cx);
        } else {
            match next {
                Next::Providers => self.open_settings(Section::Providers, cx),
                Next::Home => self.show_workspace(cx),
            }
        }
        cx.notify();
    }

    /// The Agents link: Settings › Providers now; the welcome screen comes
    /// back next time until Get started is pressed.
    fn welcome_to_providers(&mut self, cx: &mut Context<Self>) {
        self.welcome = false;
        self.bar_menu = None;
        self.open_settings(Section::Providers, cx);
    }

    pub(super) fn render_welcome(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let primary_hover = mix(theme.text, theme.text_muted, 0.25);
        let get_started = div()
            .id("welcome-get-started")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(WELCOME_BUTTON_W))
            .h(px(WELCOME_BUTTON_H))
            .rounded(px(RADIUS_LG))
            .bg(theme.text)
            .text_color(theme.bg)
            .text_size(px(TEXT_UI))
            .font_weight(FontWeight::SEMIBOLD)
            .shadow_md()
            .cursor_pointer()
            .hover(move |s| s.bg(primary_hover))
            .child("Get started")
            .on_click(cx.listener(|this, _, window, cx| this.finish_welcome(window, cx)));
        let get_started = bhippi_ui::focus::tab_stop(get_started, theme.focus_ring);

        let link = |id: &'static str, label: &'static str| {
            let hover = theme.text;
            div()
                .id(id)
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(move |s| s.text_color(hover))
                .child(label)
        };
        let appearance_open = self.bar_menu == Some(BarMenu::Appearance);
        let appearance = div()
            .relative()
            .child(link("welcome-appearance", "Appearance").on_click(
                cx.listener(|this, _, _, cx| this.toggle_bar_menu(BarMenu::Appearance, cx)),
            ))
            .when(appearance_open, |d| {
                d.child(deferred(
                    div().absolute().top(px(TEXT_META + SPACE_MD)).left(px(-SPACE_MD)).child(
                        kit::popover("welcome-appearance-menu", theme)
                            .w(px(MENU_W))
                            .on_mouse_down_out(
                                cx.listener(|this, _, _, cx| this.close_bar_menu(cx)),
                            )
                            .child(self.render_appearance_menu(theme, cx)),
                    ),
                ))
            });
        let links = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .mt(px(SPACE_XL * 2.))
            .child(
                link("welcome-agents", "Agents")
                    .on_click(cx.listener(|this, _, _, cx| this.welcome_to_providers(cx))),
            )
            .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child("·"))
            .child(appearance);

        let middle = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .px(px(CARD_PAD))
            .child(img(art::mark_large_for(theme)).flex_none().size(px(WELCOME_MARK)))
            .child(
                div()
                    .mt(px(SPACE_XL + SPACE_MD))
                    .text_size(px(TEXT_DISPLAY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .text_center()
                    .child("Welcome to Bhippi OS"),
            )
            .child(
                div()
                    .mt(px(SPACE_LG))
                    .text_size(px(TEXT_UI))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child("Your AI agents, terminal and browser in one place."),
            )
            .child(div().mt(px(SPACE_XL * 2.)).child(get_started))
            .child(
                div()
                    .mt(px(SPACE_LG + SPACE_XS))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .text_center()
                    .child("Agents run with their own CLIs and sign-ins on this PC."),
            )
            .child(links);

        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .px(px(CARD_PAD))
            .pb(px(CARD_PAD))
            .text_size(px(TEXT_META))
            .text_color(theme.text_faint)
            .child("Bhippi OS")
            .child(SharedString::from(version_label()));

        div()
            .id("welcome")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .child(render_title_bar(theme))
            .child(middle)
            .child(footer)
            .into_any_element()
    }
}

/// The welcome screen's own title bar: the mark and name at the left,
/// the window buttons at the right; the rest moves the window.
fn render_title_bar(theme: &Theme) -> impl IntoElement {
    div()
        .id("welcome-title-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(SPACE_MD))
        .h(px(TITLE_BAR_HEIGHT))
        .pl(px(SPACE_LG))
        .window_control_area(WindowControlArea::Drag)
        .child(img(art::mark_for(theme)).flex_none().size(px(ICON_SM + 2.)))
        .child(
            div()
                .text_size(px(TEXT_META))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Bhippi OS"),
        )
        .child(div().flex_1())
        .child(
            window_control("welcome-min", Icon::Minimize, false, theme)
                .window_control_area(WindowControlArea::Min),
        )
        .child(
            window_control("welcome-max", Icon::Maximize, false, theme)
                .window_control_area(WindowControlArea::Max),
        )
        .child(
            window_control("welcome-close", Icon::Close, true, theme)
                .window_control_area(WindowControlArea::Close),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_welcome_screen_shows_until_get_started_is_pressed() {
        let store = Store::open_in_memory().unwrap();
        assert!(should_show(&store), "a fresh install shows it");
        // Anything but the saved mark leaves it showing.
        store.set_setting(WELCOME_DONE_KEY, "0").unwrap();
        assert!(should_show(&store));
        mark_done(&store).unwrap();
        assert!(!should_show(&store), "Get started is remembered");
        // And stays remembered (read again, as on the next launch).
        assert_eq!(store.get_setting(WELCOME_DONE_KEY).unwrap().as_deref(), Some("1"));
        assert!(!should_show(&store));
    }

    #[test]
    fn get_started_goes_to_providers_until_an_agent_is_ready() {
        assert_eq!(next_screen(false), Next::Providers);
        assert_eq!(next_screen(true), Next::Home);
    }

    #[test]
    fn the_footer_shows_the_version() {
        assert_eq!(version_label(), format!("v{}", env!("CARGO_PKG_VERSION")));
    }
}
