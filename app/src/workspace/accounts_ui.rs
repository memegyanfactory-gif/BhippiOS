//! The workspace's side of accounts: access to the core's account API, keeping
//! the UI current when an account changes. (Profiles sign in from Settings ›
//! Providers, in the terminal on that page.)

use std::path::PathBuf;

use bhippi_core::Core;
use gpui::Context;

use super::Workspace;

/// Where profile folders live: `%APPDATA%\BhippiOS\profiles`.
pub fn profiles_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("BhippiOS")
        .join("profiles")
}

impl Workspace {
    pub fn core(&self) -> &Core {
        &self.core
    }

    /// Re-renders whenever the core reports that an agent's accounts changed
    /// (switched, used up, reset, signed in).
    pub(super) fn watch_accounts(&mut self, cx: &mut Context<Self>) {
        let updates = self.core.account_updates();
        cx.spawn(async move |this, cx| {
            while updates.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.on_accounts_changed(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_accounts_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_pane_headers(cx);
        cx.notify();
    }
}
