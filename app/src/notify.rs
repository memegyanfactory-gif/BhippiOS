//! Windows toast notifications (Settings › Notifications): a chat finished,
//! a chat needs an approval, an update is ready. Only when Bhippi is not
//! already showing that chat to the user.

use std::collections::HashSet;

use bhippi_core::SharedStore;
use bhippi_protocol::ChatStatus;
use bhippi_protocol::qp::{QpPause, QpState};

/// What a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    ChatDone,
    Approval,
    UpdateReady,
}

impl NotifyKind {
    pub const ALL: [Self; 3] = [Self::ChatDone, Self::Approval, Self::UpdateReady];

    /// The setting that turns it on or off (all on by default).
    pub const fn key(self) -> &'static str {
        match self {
            Self::ChatDone => "notify.chat_done",
            Self::Approval => "notify.approval",
            Self::UpdateReady => "notify.update",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ChatDone => "A chat finished",
            Self::Approval => "A chat needs your approval",
            Self::UpdateReady => "An update is ready",
        }
    }

    pub const fn detail(self) -> &'static str {
        match self {
            Self::ChatDone => "When an agent finishes its turn in a chat you are not looking at.",
            Self::Approval => "When an agent waits for you to allow a command or an edit.",
            Self::UpdateReady => "When a new version of Bhippi has downloaded.",
        }
    }
}

pub fn enabled(store: &SharedStore, kind: NotifyKind) -> bool {
    crate::prefs::get(store, kind.key()).is_none_or(|v| v != "off")
}

/// What the user can see right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visibility {
    /// Bhippi is the active (foreground) window.
    pub app_active: bool,
    /// The window is not minimised and nothing (Settings) covers the chats.
    pub chats_shown: bool,
    /// The chat is in one of the panes on screen (not Mission Control).
    pub chat_on_screen: bool,
}

/// Whether to show a toast: the kind is on and the user is not already
/// looking at what it is about.
pub fn should_notify(kind: NotifyKind, enabled: bool, seen: Visibility) -> bool {
    if !enabled {
        return false;
    }
    match kind {
        NotifyKind::ChatDone | NotifyKind::Approval => {
            !(seen.app_active && seen.chats_shown && seen.chat_on_screen)
        }
        NotifyKind::UpdateReady => !seen.app_active,
    }
}

/// Chats whose "finished" waits for their quality pass: one notification when
/// all its passes are done, not one after each of them.
#[derive(Debug, Default)]
pub struct HeldNews(HashSet<String>);

impl HeldNews {
    /// Whether to tell the user about `kind` now. `goes_on`: the chat works on
    /// by itself, through its `passes`, or else as a fresh reviewer, whose
    /// requests answer themselves.
    pub fn tell(&mut self, chat: &str, kind: NotifyKind, goes_on: bool, passes: bool) -> bool {
        let done = kind == NotifyKind::ChatDone;
        if goes_on && (done || !passes) {
            if passes {
                self.0.insert(chat.into());
            }
            return false;
        }
        if done {
            self.0.remove(chat);
        }
        true
    }

    /// The chat's quality pass came to `state` and no turn of it runs: how the
    /// chat ended, if that was held back until now.
    pub fn passes_at(&mut self, chat: &str, state: QpState) -> Option<ChatStatus> {
        if state.is_on() || !self.0.remove(chat) {
            return None;
        }
        match state {
            QpState::Done { .. } => Some(ChatStatus::Done),
            QpState::Paused(QpPause::Failed) => Some(ChatStatus::Error),
            // Stopped or switched off by the user, who knows.
            _ => None,
        }
    }
}

/// The app's id for toasts (registered under HKCU the first time).
pub const APP_ID: &str = "BhippiOS";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The toast's XML: a title line and a body line. With `launch` (a
/// `bhippi://` link), clicking the toast starts Bhippi with that link,
/// which the running app receives (see `instance`).
pub fn toast_xml(title: &str, body: &str, launch: Option<&str>) -> String {
    let body: String = body.chars().take(200).collect();
    let open = match launch {
        Some(url) => format!("<toast activationType=\"protocol\" launch=\"{}\">", escape(url)),
        None => "<toast>".to_string(),
    };
    format!(
        "{open}<visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>\
         </binding></visual></toast>",
        escape(title),
        escape(&body)
    )
}

/// Shows a toast off the UI thread. Errors are only logged: a missing toast
/// should never get in the way. `chat_id`: the chat a click opens.
pub fn show_toast(title: String, body: String, chat_id: Option<String>) {
    std::thread::spawn(move || {
        let launch = chat_id.map(|id| crate::instance::chat_url(&id));
        if let Err(err) = toast(&title, &body, launch.as_deref()) {
            eprintln!("notification failed: {err}");
        }
    });
}

#[cfg(windows)]
fn toast(title: &str, body: &str, launch: Option<&str>) -> Result<(), String> {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::HSTRING;

    register_app_id()?;
    // Clicking opens the chat through `bhippi://`; without it the toast still shows.
    let launch = launch.filter(|_| crate::instance::register_scheme().is_ok());
    // SAFETY: initialises COM for this short-lived thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let run = || -> windows::core::Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(toast_xml(title, body, launch)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
    };
    run().map_err(|e| e.message().to_string())
}

/// An unpackaged app needs its id registered with a display name before
/// Windows shows its toasts.
#[cfg(windows)]
fn register_app_id() -> Result<(), String> {
    let key = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|e| e.message().to_string())?;
    if key.get_string("DisplayName").is_err() {
        key.set_string("DisplayName", "Bhippi OS").map_err(|e| e.message().to_string())?;
    }
    // Without `IconUri` Windows shows a blank square instead of Bhippi's
    // logo: the logo is written next to the app's data and named there.
    if let Some(icon) = toast_icon() {
        let icon = icon.to_string_lossy().to_string();
        if key.get_string("IconUri").ok().as_deref() != Some(icon.as_str()) {
            key.set_string("IconUri", &icon).map_err(|e| e.message().to_string())?;
        }
    }
    Ok(())
}

/// Registers the toast id and returns the logo file Windows was given and
/// whether it is there (for the smoke check).
#[cfg(windows)]
pub fn toast_logo() -> Result<(String, bool), String> {
    register_app_id()?;
    let key = windows_registry::CURRENT_USER
        .open(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|e| e.message().to_string())?;
    let icon = key.get_string("IconUri").map_err(|e| e.message().to_string())?;
    let there = std::path::Path::new(&icon).is_file();
    Ok((icon, there))
}

/// Bhippi's logo as a file toasts can show (written once per version).
#[cfg(windows)]
fn toast_icon() -> Option<std::path::PathBuf> {
    const LOGO: &[u8] = include_bytes!("../../crates/bhippi-ui/assets/brand/app/app-icon-128.png");
    let path = crate::diagnostics::data_dir()?.join("bhippi-logo.png");
    if std::fs::read(&path).ok().as_deref() != Some(LOGO) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, LOGO).ok()?;
    }
    Some(path)
}

#[cfg(not(windows))]
fn toast(_: &str, _: &str, _: Option<&str>) -> Result<(), String> {
    Err("notifications need Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKING: Visibility =
        Visibility { app_active: true, chats_shown: true, chat_on_screen: true };

    #[test]
    fn no_toast_for_the_chat_on_screen() {
        assert!(!should_notify(NotifyKind::ChatDone, true, LOOKING));
        assert!(!should_notify(NotifyKind::Approval, true, LOOKING));
    }

    #[test]
    fn toasts_when_the_chat_is_out_of_sight() {
        let elsewhere = Visibility { chat_on_screen: false, ..LOOKING };
        let minimised = Visibility { chats_shown: false, ..LOOKING };
        let other_app = Visibility { app_active: false, ..LOOKING };
        for seen in [elsewhere, minimised, other_app] {
            assert!(should_notify(NotifyKind::ChatDone, true, seen));
            assert!(should_notify(NotifyKind::Approval, true, seen));
        }
    }

    #[test]
    fn turned_off_means_never() {
        let away = Visibility { app_active: false, chats_shown: false, chat_on_screen: false };
        for kind in NotifyKind::ALL {
            assert!(!should_notify(kind, false, away));
        }
    }

    #[test]
    fn update_toasts_only_while_another_app_is_in_front() {
        assert!(!should_notify(NotifyKind::UpdateReady, true, LOOKING));
        let away = Visibility { app_active: false, ..LOOKING };
        assert!(should_notify(NotifyKind::UpdateReady, true, away));
    }

    #[test]
    fn a_quality_pass_tells_once_when_all_its_passes_are_done() {
        const DONE: NotifyKind = NotifyKind::ChatDone;
        const FINISHED: QpState = QpState::Done { early: false };
        // The first version and two passes: nothing yet, except what waits
        // for the user.
        let started = || {
            let mut held = HeldNews::default();
            for _ in 0..3 {
                assert!(!held.tell("a", DONE, true, true));
                assert_eq!(held.passes_at("a", QpState::Working), None);
            }
            assert!(held.tell("a", NotifyKind::Approval, true, true));
            held
        };
        // The last turn's end is told, whichever comes first: the turn ...
        let mut held = started();
        assert!(!held.tell("a", DONE, true, true));
        assert_eq!(held.passes_at("a", FINISHED), Some(ChatStatus::Done));
        assert_eq!(held.passes_at("a", FINISHED), None);
        // ... or the quality pass.
        let mut held = started();
        assert!(held.tell("a", DONE, false, false));
        assert_eq!(held.passes_at("a", FINISHED), None);
        // An error is news, the user's own Stop is not.
        let failed = started().passes_at("a", QpState::Paused(QpPause::Failed));
        assert_eq!(failed, Some(ChatStatus::Error));
        assert_eq!(started().passes_at("a", QpState::Paused(QpPause::Stopped)), None);
        assert_eq!(started().passes_at("a", QpState::Off), None);
        // Other chats tell as ever; a fresh reviewer never does.
        assert!(held.tell("b", DONE, false, false));
        assert!(!held.tell("c", DONE, true, false));
        assert!(!held.tell("c", NotifyKind::Approval, true, false));
        assert_eq!(held.passes_at("c", QpState::Off), None);
    }

    #[test]
    fn toast_text_is_escaped() {
        let xml = toast_xml("Mars <done>", "R&D \"ok\"", None);
        assert!(xml.contains("Mars &lt;done&gt;"));
        assert!(xml.contains("R&amp;D &quot;ok&quot;"));
        assert!(xml.starts_with("<toast><visual>"));
    }

    #[test]
    fn a_chat_toast_launches_its_link() {
        let xml = toast_xml("Mars", "done", Some("bhippi://chat/abc-1"));
        assert!(xml.starts_with(
            "<toast activationType=\"protocol\" launch=\"bhippi://chat/abc-1\"><visual>"
        ));
    }
}
