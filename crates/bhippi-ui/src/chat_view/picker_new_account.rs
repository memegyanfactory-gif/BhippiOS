//! Adding an account from the model picker itself (the owner's mix,
//! `docs/ui-mix-plan.md` M5.2).
//!
//! "+ Account" turns the picker into a small form: a name, and an API key
//! for providers that take one. Add hands both to the host, which saves
//! the key, or starts the provider's own sign-in for an account that signs
//! in. A provider that keeps a single sign-in says so instead.

use gpui::{
    Context, Div, Entity, Focusable, FontWeight, KeyDownEvent, SharedString, Stateful,
    Subscription, Window, div, prelude::*, px,
};

use super::picker::provider_mark;
use super::{ChatView, ChatViewEvent, FONT_UI};
use crate::icons::{Icon, icon};
use crate::kit::{icon_button, tooltip};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    CONTROL_H, RADIUS, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_META,
    TEXT_UI, Theme,
};

/// How a provider takes another account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAdd {
    /// A separate sign-in of the provider's own (its browser page).
    SignIn,
    /// An API key typed here.
    ApiKey,
}

/// The form while it is open.
pub struct NewAccountForm {
    agent_id: SharedString,
    provider: SharedString,
    how: AccountAdd,
    name: Entity<TextInput>,
    key: Option<Entity<TextInput>>,
    /// Shown under the fields ("Paste the API key first").
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// The name an account gets when none was typed.
pub fn account_name(typed: &str) -> Option<String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

impl ChatView {
    /// The agents that can take another account, and how.
    pub fn set_account_adders(
        &mut self,
        agents: Vec<(SharedString, AccountAdd)>,
        cx: &mut Context<Self>,
    ) {
        if self.account_adders != agents {
            self.account_adders = agents;
            cx.notify();
        }
    }

    pub(super) fn account_add(&self, agent_id: &str) -> Option<AccountAdd> {
        self.account_adders.iter().find(|(id, _)| id.as_ref() == agent_id).map(|(_, how)| *how)
    }

    /// Opens the form for `agent_id` in place of the picker's list.
    pub(super) fn open_new_account(
        &mut self,
        agent_id: SharedString,
        provider: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(how) = self.account_add(&agent_id) else { return };
        let input = |placeholder: &'static str, masked: bool, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input.set_max_lines(1, cx);
                input.set_spell_check(false);
                input.set_masked(masked, cx);
                input
            })
        };
        let name = input(
            match how {
                AccountAdd::ApiKey => "Name, e.g. Work key",
                AccountAdd::SignIn => "Name or email, e.g. you@work.com",
            },
            false,
            cx,
        );
        let key = (how == AccountAdd::ApiKey).then(|| input("API key", true, cx));
        // Enter in either box adds the account.
        let mut subscriptions = vec![cx.subscribe(&name, Self::on_new_account_input)];
        if let Some(key) = &key {
            subscriptions.push(cx.subscribe(key, Self::on_new_account_input));
        }
        window.focus(&name.focus_handle(cx));
        self.new_account = Some(NewAccountForm {
            agent_id,
            provider,
            how,
            name,
            key,
            problem: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn on_new_account_input(
        &mut self,
        _: Entity<TextInput>,
        event: &TextInputEvent,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, TextInputEvent::Submit(_)) {
            self.submit_requested = true;
            cx.notify();
        }
    }

    /// Back to the model list.
    pub(super) fn cancel_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_account.take().is_some() {
            window.focus(&self.search.focus_handle(cx));
            cx.notify();
        }
    }

    /// Hands the form to the host and closes the picker.
    pub(super) fn submit_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.new_account.as_mut() else { return };
        let label = account_name(form.name.read(cx).text());
        let key = form.key.as_ref().map(|key| key.read(cx).text().trim().to_string());
        if key.as_deref() == Some("") {
            form.problem = Some("Paste the API key first.".into());
            if let Some(key) = &form.key {
                window.focus(&key.focus_handle(cx));
            }
            cx.notify();
            return;
        }
        let agent_id = form.agent_id.to_string();
        self.new_account = None;
        cx.emit(ChatViewEvent::AddAccount { agent_id, label, key });
        self.close_popups(window, cx);
    }

    /// Enter was pressed in the form since the last draw: add the account.
    pub(super) fn settle_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.submit_requested) {
            self.submit_new_account(window, cx);
        }
    }

    /// Smoke screen: the picker with the form open for the chat's provider.
    pub fn demo_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_model_picker(window, cx);
        let Some(agent_id) = self.picker.choice().map(|c| c.agent_id.clone()) else { return };
        // The demo agent takes no second account of its own: shown as one
        // that signs in.
        if self.account_add(&agent_id).is_none() {
            self.account_adders.push((agent_id.clone(), AccountAdd::SignIn));
        }
        let provider = self
            .picker
            .providers()
            .iter()
            .find(|p| p.id == agent_id)
            .map_or_else(|| agent_id.clone(), |p| p.name.clone());
        self.open_new_account(agent_id, provider, window, cx);
    }

    /// The form, in the picker's place.
    pub(super) fn render_new_account(
        &self,
        width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let form = self.new_account.as_ref()?;
        let field = |label: &'static str, input: &Entity<TextInput>| {
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_XS))
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(label))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(CONTROL_H))
                        .px(px(SPACE_MD))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg_raised)
                        .child(div().flex_1().min_w_0().child(input.clone())),
                )
        };
        let next = match form.how {
            AccountAdd::SignIn => format!(
                "Add starts {}'s own sign-in. Its page opens in a private browser window, and \
                 Settings shows how it goes.",
                form.provider
            ),
            AccountAdd::ApiKey => {
                "The key is kept on this PC and used only to talk to the provider.".to_string()
            }
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .child(
                icon_button("new-account-back", Icon::ChevronLeft, false, theme)
                    .tooltip(tooltip("Back to the models"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.cancel_new_account(window, cx);
                    })),
            )
            .child(provider_mark(&form.agent_id, 16., theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("New {} account", form.provider)),
            );
        let (accent, hover) = (theme.text, theme.bg_hover);
        let add = div()
            .id("new-account-add")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(SPACE_SM))
            .h(px(CONTROL_H - 4.))
            .px(px(SPACE_LG))
            .rounded(px(RADIUS_SM))
            .bg(accent)
            .text_color(theme.bg)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .tooltip(tooltip(match form.how {
                AccountAdd::SignIn => "Add the account and sign in (Enter)",
                AccountAdd::ApiKey => "Save the key as a new account (Enter)",
            }))
            .child(icon(Icon::Plus).size(px(12.)).text_color(theme.bg))
            .child("Add")
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_new_account(window, cx);
            }));
        let cancel = div()
            .id("new-account-cancel")
            .flex()
            .flex_none()
            .items_center()
            .h(px(CONTROL_H - 4.))
            .px(px(SPACE_LG))
            .rounded(px(RADIUS_SM))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child("Cancel")
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.cancel_new_account(window, cx);
            }));
        Some(
            div()
                .id("new-account-form")
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.cancel_new_account(window, cx);
                    }
                }))
                .on_mouse_down_out(cx.listener(|this, event, window, cx| {
                    this.dismiss_from_outside(super::picker::Popup::Picker, event, window, cx)
                }))
                .occlude()
                .cursor_default()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .w(px(width.min(380.)))
                .p(px(SPACE_XL))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .font_family(FONT_UI)
                .text_size(px(TEXT_UI))
                .text_color(theme.text)
                .child(head)
                .child(field("Name", &form.name))
                .children(form.key.as_ref().map(|key| field("API key", key)))
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(next))
                .children(form.problem.clone().map(|problem| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .text_size(px(TEXT_META))
                        .text_color(theme.warn)
                        .child(icon(Icon::Shield).flex_none().size(px(12.)))
                        .child(problem)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(SPACE_SM))
                        .child(cancel)
                        .child(add),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_name_is_tidied_and_may_be_left_out() {
        assert_eq!(account_name("  Work   key "), Some("Work key".to_string()));
        assert_eq!(account_name("   "), None);
        assert_eq!(account_name(""), None);
    }
}
