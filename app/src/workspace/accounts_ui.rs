//! The workspace's side of accounts: access to the core's account API, keeping
//! the UI current when an account changes, and signing a profile in.

use std::path::PathBuf;
use std::process::Command;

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

    /// Opens a terminal window with the profile's environment and runs the
    /// agent's sign-in there; the user finishes signing in in that window.
    pub fn sign_in_account(&mut self, account_id: &str, cx: &mut Context<Self>) {
        let command = match self.core.sign_in_command(account_id) {
            Ok(command) => command,
            Err(err) => {
                self.error = Some(format!("Cannot sign this account in: {err}").into());
                cx.notify();
                return;
            }
        };
        // A new PowerShell window: `start` detaches it from Bhippi, and the
        // environment set here applies only inside that window.
        let mut script = String::new();
        for (name, value) in &command.env {
            script.push_str(&format!("$env:{name} = '{}'; ", value.replace('\'', "''")));
        }
        let program = command.program.replace('\'', "''");
        let args: Vec<String> =
            command.args.iter().map(|a| format!("'{}'", a.replace('\'', "''"))).collect();
        script.push_str(&format!("& '{program}' {}", args.join(" ")));
        let launched = Command::new("cmd")
            .args(["/C", "start", "", "powershell", "-NoExit", "-Command", &script])
            .spawn();
        match launched {
            Ok(_) => {
                let hint = command.hint.unwrap_or_else(|| {
                    "Finish signing in in the new window, then press \"Signed in\".".into()
                });
                self.error = Some(hint.into());
            }
            Err(err) => {
                self.error = Some(format!("Could not open a terminal window: {err}").into());
            }
        }
        cx.notify();
    }
}
