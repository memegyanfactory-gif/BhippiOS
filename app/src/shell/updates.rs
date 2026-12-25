//! Bhippi's own updates in the shell: the check on start and every 6 hours,
//! the background download, "Update and restart", the Updates card on
//! Settings › About (and the update token on Secrets), and the title bar
//! badge. The work itself is in `bhippi-updater`.

use std::path::PathBuf;
use std::time::Duration;

use bhippi_core::{KeyringSecrets, SecretStore};
use bhippi_protocol::ChatStatus;
use bhippi_ui::TextInput;
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{
    CARD_PAD, ROW_PAD_Y, SPACE_LG, SPACE_MD, SPACE_XL, SPACE_XS, TEXT_META, TEXT_UI,
};
use bhippi_updater::apply::{self, StartupState};
use bhippi_updater::verify::PUBLIC_KEY_HEX;
use bhippi_updater::{
    CHECK_INTERVAL, CURRENT_VERSION, Channel, CheckResult, GitHub, OWNER, REPO, TOKEN_SECRET,
    Update, UpdateError, UreqHttp,
};
use chrono::{Local, TimeZone};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, Rgba, Window, div, prelude::*, px,
};

use super::settings::{
    button, choices, icon_button, note, note_row, section, setting_block, setting_row, toggle,
};
use super::{QuitTo, Shell, glass};

const CHANNEL_KEY: &str = "updates.channel";
const AUTO_KEY: &str = "updates.auto_download";
/// Install a downloaded update while Bhippi quits (off by default).
const ON_QUIT_KEY: &str = "updates.install_on_quit";
const LAST_CHECK_KEY: &str = "updates.last_check";
/// `<version>\n<notes>` of the update being installed, for "What's new".
const NOTES_KEY: &str = "updates.notes";
/// How long a new version runs before it tells the guard it started fine.
const CONFIRM_AFTER: Duration = Duration::from_secs(3);

/// Where updates are downloaded to, one folder per version.
fn downloads_dir() -> PathBuf {
    std::env::temp_dir().join("bhippi-update")
}

/// The latest check's outcome.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum CheckState {
    #[default]
    NotChecked,
    Checking,
    UpToDate(Option<String>),
    Available,
    Failed(String),
    /// `BHIPPI_OFFLINE` is set.
    Offline,
    /// The smoke run never checks.
    Skipped,
}

/// Update state kept by the shell.
#[derive(Default)]
pub struct UpdatesState {
    pub channel: Channel,
    pub auto_download: bool,
    pub token_saved: bool,
    /// The token test: the repo it can read, or why not.
    pub token_test: Option<Result<String, String>>,
    pub token_testing: bool,
    pub token_input: Option<Entity<TextInput>>,
    /// The token field shows what was typed (the eye button), else bullets.
    pub token_revealed: bool,
    /// Settings › About › Install updates when Bhippi quits.
    pub install_on_quit: bool,
    /// The update was installed while quitting (so quitting must not do it twice).
    pub installed_on_quit: bool,
    pub check: CheckState,
    pub last_check: Option<i64>,
    pub available: Option<Update>,
    /// Downloaded and verified, ready to swap in.
    pub ready: Option<PathBuf>,
    pub downloading: bool,
    pub progress: Option<(u64, Option<u64>)>,
    pub download_error: Option<String>,
    /// This start finished an update (what's new) or undid one.
    pub startup: Option<StartupState>,
    /// "What's new" notes for the version just installed.
    pub whats_new: Option<(String, String)>,
    pub whats_new_seen: bool,
}

impl Shell {
    pub(super) fn load_update_settings(&mut self) {
        self.updates.channel = Channel::parse(&self.setting(CHANNEL_KEY).unwrap_or_default());
        self.updates.auto_download = self.setting(AUTO_KEY).is_none_or(|v| v != "off");
        self.updates.last_check = self.setting(LAST_CHECK_KEY).and_then(|v| v.parse().ok());
        self.updates.install_on_quit = self.setting(ON_QUIT_KEY).is_some_and(|v| v == "on");
    }

    /// Quitting with a downloaded update and "Install on quit": it is put
    /// beside the app, and the next start installs it. Never for development builds
    /// (the updater refuses them) or the smoke run (nothing is downloaded).
    pub(super) fn install_update_on_quit(&mut self) {
        if !self.updates.install_on_quit || self.updates.installed_on_quit {
            return;
        }
        let (Some(update), Some(path)) = (&self.updates.available, &self.updates.ready) else {
            return;
        };
        if bhippi_protocol::hands_tied() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let version = update.version.to_string();
        let notes = format!(
            "{version}
{}",
            update.notes
        );
        let path = path.clone();
        self.save_setting(NOTES_KEY, &notes);
        match apply::stage_on_quit(&exe, &path, CURRENT_VERSION, &version) {
            Ok(()) => {
                self.updates.installed_on_quit = true;
                crate::diagnostics::log(&format!(
                    "update {version} is installed at the next start"
                ));
            }
            Err(err) => crate::diagnostics::log(&format!("update on quit failed: {err}")),
        }
    }

    /// Start-up: tidy after an update, confirm a new version, then check now
    /// and every 6 hours. Offline (`BHIPPI_OFFLINE`) and the smoke run make no
    /// requests and do not read the token.
    pub fn start_updates(&mut self, startup: StartupState, smoke: bool, cx: &mut Context<Self>) {
        self.load_update_settings();
        // Confirming a fresh update needs no network, so it happens offline too.
        self.on_update_startup(startup, cx);
        if bhippi_updater::offline() {
            self.updates.check = CheckState::Offline;
            return;
        }
        if smoke {
            self.updates.check = CheckState::Skipped;
            return;
        }
        self.updates.token_saved = KeyringSecrets.get(TOKEN_SECRET).ok().flatten().is_some();
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.check_updates(false, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
        })
        .detach();
    }

    fn on_update_startup(&mut self, startup: StartupState, cx: &mut Context<Self>) {
        match &startup {
            StartupState::JustUpdated { .. } => {
                let notes = self.setting(NOTES_KEY).unwrap_or_default();
                let (version, text) = notes.split_once('\n').unwrap_or((notes.as_str(), ""));
                if version == CURRENT_VERSION {
                    self.updates.whats_new = Some((version.to_string(), text.trim().to_string()));
                }
                // Tell the guard (running from the old exe) all is well, then
                // delete the old exe once it has exited.
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(CONFIRM_AFTER).await;
                    let Ok(exe) = std::env::current_exe() else { return };
                    if apply::confirm(&exe, CURRENT_VERSION) {
                        cx.background_spawn(async {
                            apply::remove_old_downloads(&downloads_dir(), CURRENT_VERSION);
                        })
                        .detach();
                    }
                    apply::record_installed_version(&exe, CURRENT_VERSION);
                    cx.background_executor().timer(Duration::from_secs(10)).await;
                    apply::cleanup(&exe);
                })
                .detach();
            }
            StartupState::UpdateFailed { version, reason } => {
                self.error = Some(
                    format!(
                        "The update to {version} did not start, so Bhippi went back to {CURRENT_VERSION}{}",
                        reason.as_deref().map(|r| format!(" ({r})")).unwrap_or_default()
                    )
                    .into(),
                );
            }
            StartupState::Normal => {}
        }
        self.updates.startup = Some(startup);
    }

    /// The update token, else the GitHub sign-in's token (Settings › Git),
    /// which can read the private repo too when it has the "repo" scope.
    fn update_token(&self) -> Result<String, UpdateError> {
        [TOKEN_SECRET, bhippi_github::TOKEN_SECRET]
            .into_iter()
            .find_map(|name| {
                KeyringSecrets.get(name).ok().flatten().filter(|t| !t.trim().is_empty())
            })
            .ok_or(UpdateError::TokenMissing)
    }

    /// Whether the token in use is the GitHub sign-in's (no update token set).
    fn using_github_token(&self) -> bool {
        KeyringSecrets.get(TOKEN_SECRET).ok().flatten().is_none_or(|t| t.trim().is_empty())
            && KeyringSecrets
                .get(bhippi_github::TOKEN_SECRET)
                .ok()
                .flatten()
                .is_some_and(|t| !t.trim().is_empty())
    }

    /// Asks GitHub for the newest release on the channel (off the UI thread).
    pub fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if bhippi_updater::offline() {
            self.updates.check = CheckState::Offline;
            cx.notify();
            return;
        }
        // The smoke run (Skipped) never reads the token or calls GitHub.
        if matches!(self.updates.check, CheckState::Checking | CheckState::Skipped)
            || self.updates.downloading
        {
            return;
        }
        let token = match self.update_token() {
            Ok(token) => token,
            Err(err) => {
                self.updates.token_saved = false;
                self.updates.check = CheckState::Failed(err.to_string());
                cx.notify();
                return;
            }
        };
        self.updates.token_saved = true;
        self.updates.check = CheckState::Checking;
        let channel = self.updates.channel;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let http = UreqHttp::default();
                    GitHub::new(&http, &token)?.check(channel, CURRENT_VERSION)
                })
                .await;
            this.update(cx, |this, cx| this.on_checked(result, manual, cx)).ok();
        })
        .detach();
    }

    fn on_checked(
        &mut self,
        result: Result<CheckResult, UpdateError>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        let now = Local::now().timestamp_millis();
        self.updates.last_check = Some(now);
        self.save_setting(LAST_CHECK_KEY, &now.to_string());
        match result {
            Ok(CheckResult::UpToDate { latest }) => {
                self.updates.check = CheckState::UpToDate(latest);
                self.updates.available = None;
                self.updates.ready = None;
            }
            Ok(CheckResult::Available(update)) => {
                let same = self.updates.available.as_ref().is_some_and(|u| u.tag == update.tag);
                if !same {
                    self.updates.ready = None;
                    self.updates.download_error = None;
                }
                self.updates.available = Some(*update);
                self.updates.check = CheckState::Available;
                if (self.updates.auto_download || manual) && self.updates.ready.is_none() {
                    self.download_update(cx);
                }
            }
            Err(err) => {
                if matches!(err, UpdateError::TokenRejected | UpdateError::NoAccess) {
                    self.updates.token_test = Some(Err(err.to_string()));
                }
                self.updates.check = CheckState::Failed(err.to_string());
            }
        }
        cx.notify();
    }

    /// Downloads and verifies the available update, with progress.
    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.updates.available.clone() else { return };
        if self.updates.downloading || bhippi_updater::offline() {
            return;
        }
        let token = match self.update_token() {
            Ok(token) => token,
            Err(err) => {
                self.updates.download_error = Some(err.to_string());
                cx.notify();
                return;
            }
        };
        self.updates.downloading = true;
        self.updates.download_error = None;
        self.updates.progress = Some((0, Some(update.exe.size).filter(|s| *s > 0)));
        let dir = downloads_dir().join(update.version.to_string());
        let (tx, rx) = async_channel::unbounded::<(u64, Option<u64>)>();
        let task = cx.background_spawn(async move {
            let http = UreqHttp::default();
            let github = GitHub::new(&http, &token)?;
            let mut sent = 0u64;
            github.download(&update, &dir, PUBLIC_KEY_HEX, &mut |done, total| {
                if done == 0 || done - sent >= 256 * 1024 || Some(done) == total {
                    sent = done;
                    let _ = tx.try_send((done, total));
                }
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(progress) = rx.recv().await {
                let alive = this.update(cx, |this, cx| {
                    this.updates.progress = Some(progress);
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let result = task.await;
            this.update(cx, |this, cx| {
                this.updates.downloading = false;
                match result {
                    Ok(path) => {
                        this.updates.ready = Some(path);
                        let version =
                            this.updates.available.as_ref().map(|u| u.version.to_string());
                        this.notify(
                            crate::notify::NotifyKind::UpdateReady,
                            "Bhippi update ready",
                            &format!(
                                "Version {} is ready. Restart Bhippi to update.",
                                version.unwrap_or_default()
                            ),
                            false,
                            None,
                        );
                    }
                    Err(err) => this.updates.download_error = Some(err.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Chats that would be cut off by a restart.
    fn busy_chats(&self, cx: &Context<Self>) -> usize {
        self.workspace
            .read(cx)
            .chats()
            .iter()
            .filter(|c| matches!(c.status, ChatStatus::Running | ChatStatus::Queued))
            .count()
    }

    /// Whether a working chat keeps the update waiting (and says so).
    fn update_must_wait(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.busy_chats(cx);
        if busy > 0 {
            self.updates.download_error = Some(format!(
                "{busy} chat{} still working; update once {} done.",
                if busy == 1 { " is" } else { "s are" },
                if busy == 1 { "it is" } else { "they are" }
            ));
            cx.notify();
        }
        busy > 0
    }

    /// "Update and restart": never while a chat is working, and only after
    /// asking about files with unsaved changes.
    pub fn apply_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.updates.ready.is_some() && !self.update_must_wait(cx) {
            self.request_quit(QuitTo::Update, window, cx);
        }
    }

    /// Swaps in the verified download and restarts into it.
    pub(super) fn update_and_restart(&mut self, cx: &mut Context<Self>) {
        let (Some(update), Some(path)) =
            (self.updates.available.clone(), self.updates.ready.clone())
        else {
            return;
        };
        // One may have started while the question was open.
        if self.update_must_wait(cx) {
            return;
        }
        if bhippi_protocol::hands_tied() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let version = update.version.to_string();
        self.save_setting(NOTES_KEY, &format!("{version}\n{}", update.notes));
        match apply::apply_and_restart(&exe, &path, CURRENT_VERSION, &version) {
            Ok(()) => {
                // Already in place: quitting must not install it again.
                self.updates.installed_on_quit = true;
                cx.quit()
            }
            Err(err) => {
                self.updates.download_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    fn set_update_channel(&mut self, channel: Channel, cx: &mut Context<Self>) {
        self.save_setting(CHANNEL_KEY, channel.as_str());
        self.updates.channel = channel;
        self.updates.available = None;
        self.updates.ready = None;
        self.check_updates(true, cx);
    }

    fn test_update_token(&mut self, cx: &mut Context<Self>) {
        if bhippi_updater::offline() {
            self.updates.token_test = Some(Err(UpdateError::Offline.to_string()));
            cx.notify();
            return;
        }
        let token = match self.update_token() {
            Ok(token) => token,
            Err(err) => {
                self.updates.token_test = Some(Err(err.to_string()));
                cx.notify();
                return;
            }
        };
        self.updates.token_testing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let http = UreqHttp::default();
                    GitHub::new(&http, &token)?.test_token()
                })
                .await;
            this.update(cx, |this, cx| {
                this.updates.token_testing = false;
                this.updates.token_test = Some(result.map_err(|e| e.to_string()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn edit_update_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Paste the GitHub token (github_pat_…), then Enter", cx);
            input.set_max_lines(1, cx);
            input.set_masked(true, cx);
            input
        });
        self.updates.token_revealed = false;
        cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let bhippi_ui::TextInputEvent::Submit(token) = event {
                let token = token.trim().to_string();
                this.updates.token_input = None;
                if !token.is_empty() {
                    match KeyringSecrets.set(TOKEN_SECRET, &token) {
                        Ok(()) => {
                            this.updates.token_saved = true;
                            this.updates.token_test = None;
                            // Test it right away (one read of the repo).
                            this.test_update_token(cx);
                        }
                        Err(err) => {
                            this.error = Some(format!("Could not save the token: {err}").into())
                        }
                    }
                }
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.updates.token_input = Some(input);
        cx.notify();
    }

    fn remove_update_token(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = KeyringSecrets.delete(TOKEN_SECRET) {
            self.error = Some(format!("Could not remove the token: {err}").into());
        }
        self.updates.token_saved = false;
        self.updates.token_test = None;
        cx.notify();
    }

    /// Whether an update wants the user's attention (the title bar badge and the nav dot).
    pub(super) fn update_badge(&self) -> Option<String> {
        if let Some(update) = &self.updates.available {
            if self.updates.ready.is_some() {
                return Some(format!("Update {} ready", update.version));
            }
            if !self.updates.auto_download && !self.updates.downloading {
                return Some(format!("Update {} available", update.version));
            }
        }
        if !self.updates.whats_new_seen
            && let Some((version, _)) = &self.updates.whats_new
        {
            return Some(format!("What's new in {version}"));
        }
        None
    }

    /// The title bar's badge: an update is ready (or what's new after one).
    pub(super) fn render_update_badge(
        &self,
        theme: &bhippi_ui::theme::Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let label = self.update_badge()?;
        Some(
            div()
                .id("title-update")
                .occlude()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .px_2()
                .rounded_full()
                .bg(glass::tint(glass::accent(), 0.2))
                .cursor_pointer()
                .hover(|s| s.bg(glass::tint(glass::accent(), 0.33)))
                .child(div().size(px(7.)).rounded_full().bg(glass::accent()))
                .child(div().text_size(px(12.)).text_color(theme.text).child(label))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_settings(super::settings::Section::About, cx)
                }))
                .into_any_element(),
        )
    }

    /// The smoke run's Settings › Updates with a made-up ready update (no
    /// network, no token read, nothing applied).
    pub fn demo_updates(&mut self) {
        let release =
            include_str!("../../../crates/bhippi-updater/tests/fixtures/release_latest.json");
        let Ok(release) = serde_json::from_str::<bhippi_updater::Release>(release) else { return };
        let Ok(mut update) = bhippi_updater::github::update_from_release(&release) else { return };
        update.version = semver_bump();
        update.tag = format!("v{}", update.version);
        self.updates.token_saved = true;
        self.updates.token_test = Some(Ok(format!("{OWNER}/{REPO}")));
        self.updates.check = CheckState::Available;
        self.updates.last_check = Some(Local::now().timestamp_millis() - 4 * 60 * 1000);
        self.updates.available = Some(update);
        self.updates.ready = Some(PathBuf::from("bhippi-x64.exe"));
        self.updates.progress = Some((7_340_032, Some(7_340_032)));
    }

    pub fn update_check_state(&self) -> &CheckState {
        &self.updates.check
    }

    /// The Check for updates card's second line: the version, or what the
    /// check is doing or found.
    pub(super) fn update_card_text(&self) -> String {
        let s = &self.updates;
        match (&s.check, &s.available) {
            (_, Some(update)) if s.ready.is_some() => format!("Update {} ready", update.version),
            (_, _) if s.downloading => "Downloading…".to_string(),
            (CheckState::Checking, _) => "Checking…".to_string(),
            (_, Some(update)) => format!("{} available", update.version),
            (CheckState::UpToDate(_), _) => format!("Up to date · v{CURRENT_VERSION}"),
            (CheckState::Failed(_), _) => format!("Check failed · v{CURRENT_VERSION}"),
            _ => format!("Current v{CURRENT_VERSION}"),
        }
    }

    /// Settings › Secrets › Update token.
    pub(super) fn render_update_token_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.updates;
        let token_status: (String, Option<Rgba>) = match (&s.token_test, s.token_testing) {
            (_, true) => ("Testing…".into(), None),
            (Some(Ok(repo)), _) => {
                (format!("Token works: can read {repo}"), Some(glass::success()))
            }
            (Some(Err(why)), _) => (why.clone(), Some(glass::danger())),
            (None, _) if s.token_saved && self.using_github_token() => {
                ("Not set: using your GitHub token instead".into(), None)
            }
            (None, _) if s.token_saved => ("Saved in Windows Credential Manager".into(), None),
            (None, _) => ("Not set".into(), None),
        };
        let control = match &s.token_input {
            Some(input) => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(super::settings_extra::secret_field(
                    input.clone(),
                    300.,
                    s.token_revealed,
                    "update-token-reveal",
                    cx.listener(|this, _, _, cx| {
                        this.updates.token_revealed = !this.updates.token_revealed;
                        let masked = !this.updates.token_revealed;
                        if let Some(input) = &this.updates.token_input {
                            input.update(cx, |i, cx| i.set_masked(masked, cx));
                        }
                        cx.notify();
                    }),
                ))
                .child(button("update-token-cancel", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.updates.token_input = None;
                        cx.notify();
                    },
                )))
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(
                    button("update-token-set", if s.token_saved { "Replace…" } else { "Add…" })
                        .on_click(
                            cx.listener(|this, _, window, cx| this.edit_update_token(window, cx)),
                        ),
                )
                .when(s.token_saved, |row| {
                    row.child(
                        button("update-token-test", "Test")
                            .on_click(cx.listener(|this, _, _, cx| this.test_update_token(cx))),
                    )
                    .child(
                        button("update-token-remove", "Remove")
                            .on_click(cx.listener(|this, _, _, cx| this.remove_update_token(cx))),
                    )
                })
                .into_any_element(),
        };
        let detail = div()
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .text_size(px(TEXT_META))
            .text_color(glass::muted())
            .child(format!(
                "For Bhippi's own updates from the private {OWNER}/{REPO} repo: a fine-grained \
                 token with Contents: Read-only on this repo only. Sent only to api.github.com."
            ))
            .child(
                div().text_color(token_status.1.unwrap_or_else(glass::text)).child(token_status.0),
            );
        // A row whose description has a coloured status line under it.
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_XL))
            .px(px(CARD_PAD))
            .py(px(ROW_PAD_Y))
            .when(super::settings::row_matches("Update token", "github token updates"), |r| {
                r.bg(glass::tint(glass::accent(), 0.08))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(SPACE_XS))
                    .child(
                        div()
                            .text_size(px(TEXT_UI))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Update token"),
                    )
                    .child(detail),
            )
            .child(div().flex_none().child(control))
            .into_any_element()
    }

    /// Settings › About › Updates: the channel, automatic download, install
    /// on quit, the last check, and the update or what's new when there is one.
    pub(super) fn render_update_rows(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.updates;
        let offline = s.check == CheckState::Offline;
        let channel = choices(
            "update-channel",
            Channel::ALL.map(|c| (c, c.label().to_string())),
            s.channel,
            cx,
            |this, channel, cx| this.set_update_channel(channel, cx),
        );
        let auto = s.auto_download;
        let checked = s
            .last_check
            .and_then(|ms| Local.timestamp_millis_opt(ms).single())
            .map(|t| t.format("%-d %b, %H:%M").to_string());
        let status = match &s.check {
            CheckState::NotChecked => "Not checked yet".to_string(),
            CheckState::Checking => "Checking…".to_string(),
            CheckState::UpToDate(Some(latest)) => format!("Up to date (latest is {latest})"),
            CheckState::UpToDate(None) => "Up to date (no releases yet)".to_string(),
            CheckState::Available => "An update is available".to_string(),
            CheckState::Failed(why) => format!("Update check failed: {why}"),
            CheckState::Offline => "Offline mode (BHIPPI_OFFLINE): no update checks".to_string(),
            CheckState::Skipped => "Not checked in this run".to_string(),
        };
        let failed = matches!(s.check, CheckState::Failed(_));
        let install_on_quit = s.install_on_quit;
        let mut rows = vec![
            note_row(format!(
                "Bhippi updates itself from the private {OWNER}/{REPO} repo's GitHub Releases, \
                 checking on start and every 6 hours. Each download is checked against its \
                 SHA-256 and Bhippi's release signature before anything is replaced, and a \
                 version that fails to start is rolled back. The token is under Secrets."
            )),
            setting_row("Channel", "Beta also installs pre-releases.", channel),
            setting_row(
                "Download updates automatically",
                "Downloads in the background; installing always waits for you.",
                toggle("update-auto", auto).on_click(cx.listener(move |this, _, _, cx| {
                    this.updates.auto_download = !auto;
                    this.save_setting(AUTO_KEY, if auto { "off" } else { "on" });
                    if !auto && this.updates.available.is_some() && this.updates.ready.is_none() {
                        this.download_update(cx);
                    }
                    cx.notify();
                })),
            ),
            setting_row(
                "Install updates when Bhippi quits",
                "A downloaded update is put in place as Bhippi closes; the next start runs the \
                 new version. Off: it waits for \"Update and restart\".",
                toggle("update-on-quit", install_on_quit).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let on = !this.updates.install_on_quit;
                        this.updates.install_on_quit = on;
                        this.save_setting(ON_QUIT_KEY, if on { "on" } else { "off" });
                        cx.notify();
                    },
                )),
            ),
            setting_row(
                "Last check",
                checked.unwrap_or_else(|| "Never".into()),
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_LG))
                    .child(
                        div()
                            .max_w(px(320.))
                            .text_size(px(TEXT_META))
                            .text_color(if failed { glass::danger() } else { glass::muted() })
                            .child(status),
                    )
                    .when(!offline, |row| {
                        row.child(
                            icon_button("update-check", Icon::Refresh, "Check now").on_click(
                                cx.listener(|this, _, _, cx| this.check_updates(true, cx)),
                            ),
                        )
                    }),
            ),
        ];
        rows.extend(self.render_update_card(cx));
        rows.extend(self.render_whats_new());
        section("Updates", rows)
    }

    fn render_update_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = &self.updates;
        let update = s.available.as_ref()?;
        let mb = |b: u64| format!("{:.1} MB", b as f64 / 1_048_576.);
        let progress = s.progress.map(|(done, total)| match total {
            Some(total) if total > 0 => (
                (done as f32 / total as f32).clamp(0., 1.),
                format!("{} of {}", mb(done), mb(total)),
            ),
            _ => (0., mb(done)),
        });
        let action = if s.ready.is_some() {
            icon_button("update-apply", Icon::Refresh, "Update and restart")
                .bg(glass::accent())
                .on_click(cx.listener(|this, _, window, cx| this.apply_update(window, cx)))
                .into_any_element()
        } else if s.downloading {
            note("Downloading…").into_any_element()
        } else {
            button("update-download", "Download")
                .on_click(cx.listener(|this, _, _, cx| this.download_update(cx)))
                .into_any_element()
        };
        let notes = trimmed_notes(&update.notes);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .px(px(CARD_PAD))
                .py(px(SPACE_XL))
                .bg(glass::tint(glass::accent(), 0.10))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_LG))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                                    "Bhippi OS {}{}",
                                    update.version,
                                    if update.prerelease { " (beta)" } else { "" }
                                )))
                                .child(note(if s.ready.is_some() {
                                    "Downloaded and verified (SHA-256 and signature). Restarts \
                                     Bhippi; open chats are kept."
                                        .to_string()
                                } else {
                                    format!(
                                        "Published {}",
                                        update
                                            .published_at
                                            .as_deref()
                                            .unwrap_or("recently")
                                            .get(..10)
                                            .unwrap_or("recently")
                                    )
                                })),
                        )
                        .child(action),
                )
                .when_some(progress.filter(|_| s.downloading), |card, (fraction, text)| {
                    card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_LG))
                            .child(
                                div().flex_1().h(px(6.)).rounded_full().bg(glass::edge()).child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(fraction))
                                        .rounded_full()
                                        .bg(glass::accent()),
                                ),
                            )
                            .child(note(text)),
                    )
                })
                .when_some(s.download_error.clone(), |card, err| {
                    card.child(
                        div().text_size(px(TEXT_META)).text_color(glass::danger()).child(err),
                    )
                })
                .when(!notes.is_empty(), |card| {
                    card.child(div().text_size(px(TEXT_UI)).text_color(glass::text()).child(notes))
                })
                .into_any_element(),
        )
    }

    fn render_whats_new(&self) -> Option<AnyElement> {
        let (version, notes) = self.updates.whats_new.as_ref()?;
        Some(setting_block(
            format!("What's new in {version}"),
            "",
            note(if notes.is_empty() {
                "No release notes were published.".to_string()
            } else {
                trimmed_notes(notes)
            }),
        ))
    }

    /// Settings › About was opened: the what's-new badge has done its job.
    pub(super) fn saw_update_settings(&mut self) {
        if self.updates.whats_new.is_some() {
            self.updates.whats_new_seen = true;
        }
    }
}

/// Release notes as plain lines, markdown markers dropped, kept short.
fn trimmed_notes(notes: &str) -> String {
    let lines: Vec<String> = notes
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim().replace("**", ""))
        .filter(|l| !l.is_empty())
        .map(|l| match l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            Some(item) => format!("• {item}"),
            None => l,
        })
        .take(14)
        .collect();
    let text = lines.join("\n");
    if text.chars().count() > 1200 {
        text.chars().take(1200).collect::<String>() + "…"
    } else {
        text
    }
}

/// The demo's made-up next version: the running one with the minor raised.
fn semver_bump() -> semver::Version {
    let mut v = semver::Version::parse(CURRENT_VERSION).unwrap_or(semver::Version::new(0, 1, 0));
    v.minor += 1;
    v.patch = 0;
    v
}

impl Shell {
    pub(super) fn close_update_inputs(&mut self) {
        self.updates.token_input = None;
    }
}
