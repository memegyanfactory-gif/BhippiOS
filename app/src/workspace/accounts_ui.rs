//! The workspace's side of accounts: access to the core's account API, keeping
//! the UI current when an account changes. (Profiles sign in from Settings ›
//! Providers, in the terminal on that page.)

use std::path::PathBuf;

use bhippi_core::Core;
use gpui::Context;

use super::Workspace;

/// Where new accounts' folders go: `<data folder>\accounts\<agent>\<account id>`
/// (each its own CLI config folder, never the CLI's default one). Accounts
/// made before keep the folder recorded with them.
pub fn profiles_root() -> PathBuf {
    crate::diagnostics::data_dir()
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("BhippiOS")))
        .unwrap_or_else(std::env::temp_dir)
        .join("accounts")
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
        // The composer's limits follow the account a chat moved to.
        self.push_limits(cx);
        cx.notify();
    }
}
