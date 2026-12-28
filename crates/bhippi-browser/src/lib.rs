//! The built-in browser. Every tab is a WebView2 (through `wry`) living on a
//! dedicated browser thread with its own message loop; each tab's window is
//! a native child of the app's window, moved over the Browser pane's
//! rectangle and hidden whenever the pane is not on screen.
//!
//! [`BrowserHost`] is the handle the UI and the MCP server share. It is
//! cheap to clone and usable from any thread except the browser thread
//! itself. Tab state lives in a shared table so readers never wait for the
//! browser thread; commands go to the thread over a channel.
//!
//! Pages get no bridge into the app: no IPC handler, no custom protocols,
//! no host objects. `file://`, the browser's internal pages and the app's
//! own MCP server are blocked ([`url_rules::check_url`]), new windows open
//! as tabs, downloads wait for the user's Save or Cancel ([`downloads`]),
//! and agents ask before using a new site ([`site`]).

pub mod downloads;
pub mod error_page;
pub mod mark;
#[cfg(windows)]
mod marker;
pub mod network;
pub mod region;
pub mod site;
pub mod url_rules;

#[cfg(windows)]
mod engine;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

pub use downloads::{DownloadId, DownloadInfo, DownloadState};
pub use error_page::{LoadFailure, error_page};
pub use network::{NetRequest, NetworkLog, human_size};
pub use site::{SiteDecision, SiteGate, SitePrompt, SiteRefused, site_of};
pub use url_rules::{BLANK, Blocked, check_url, data_url, normalize_input, short_label};

/// How many console messages each tab keeps.
const CONSOLE_KEEP: usize = 200;

pub type TabId = u64;

/// Who opened a tab. Agent tabs are labelled with the chat's planet name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabOwner {
    User,
    Agent { chat_id: String, name: String },
}

impl TabOwner {
    pub fn agent_name(&self) -> Option<&str> {
        match self {
            Self::User => None,
            Self::Agent { name, .. } => Some(name),
        }
    }
}

/// One tab as the UI and the agents see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    pub id: TabId,
    pub owner: TabOwner,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Finished page loads so far, so callers can wait for the next one.
    pub loads: u64,
    /// The last thing the tab refused (a blocked address or a download).
    pub notice: Option<String>,
    /// Why the tab's web view could not be created, if it failed.
    pub error: Option<String>,
    /// The last load failed (offline, unknown host…); the tab shows Bhippi's
    /// error page and `url` keeps the address that failed.
    pub failed: Option<LoadFailure>,
    /// Not one of the Browser pane's tabs: a page another part of the app
    /// runs out of sight (the Mobile pane's layout preview). Left out of
    /// [`BrowserHost::tabs`] and never the active tab.
    pub hidden: bool,
}

impl TabInfo {
    /// What the tab strip shows.
    pub fn label(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() || title == self.url { short_label(&self.url) } else { title.into() }
    }
}

/// One `console.*` call or uncaught exception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    /// "log", "info", "warning", "error", "debug", or "exception".
    pub level: String,
    pub text: String,
}

/// A rectangle in the parent window's client area, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Radii of the window corners the page's bottom-left and bottom-right
    /// corners sit on (0: square). The page's native window is clipped to them.
    pub radius_bottom_left: i32,
    pub radius_bottom_right: i32,
}

pub(crate) enum Command {
    Create {
        id: TabId,
        url: String,
        /// Its own WebView2 user-data folder instead of the browser's shared
        /// profile (a sign-in that must not see the user's other logins).
        profile: Option<PathBuf>,
    },
    Close(TabId),
    Navigate(TabId, String),
    Back(TabId),
    Forward(TabId),
    Reload(TabId),
    Stop(TabId),
    /// An agent's marker on a tab's page (plan SW15), or none.
    Mark(TabId, Option<mark::PageMark>),
    /// Shows one tab at a rectangle and hides the rest; `None` hides all.
    Place(Option<(TabId, PhysRect)>),
    /// Keeps a hidden tab painting, out of sight, at this size (or stops).
    Park(TabId, Option<(i32, i32)>),
    /// An agent's action on a tab begins (true) or ends: the tab paints
    /// meanwhile, out of sight when it is not on screen.
    Act(TabId, bool),
    Focus(TabId),
    Eval {
        id: TabId,
        script: String,
        reply: mpsc::Sender<Result<String, String>>,
    },
    Cdp {
        id: TabId,
        method: String,
        params: String,
        reply: mpsc::Sender<Result<String, String>>,
    },
    /// A PNG screenshot (`Page.captureScreenshot`), painting the tab off screen first if it is hidden.
    /// Deletes cookies, cache and site data of the browser profile.
    ClearData(mpsc::Sender<Result<(), String>>),
    Capture {
        id: TabId,
        reply: mpsc::Sender<Result<String, String>>,
    },
    /// Something a web view reported, handled on the browser thread.
    Event(TabId, TabEvent),
    /// The user's answer to a download: save to this path, or cancel.
    DownloadAnswer {
        id: DownloadId,
        save_to: Option<PathBuf>,
    },
    Shutdown,
}

pub(crate) enum TabEvent {
    Title(String),
    LoadStarted(String),
    LoadFinished(String),
    NewWindow(String),
    Blocked(String, Blocked),
    Console(ConsoleEntry),
    /// A screenshot of a hidden tab finished; hide it again.
    Captured,
    /// A navigation failed with this WebView2 web error status.
    Failed(i32),
    /// A DevTools `Network.*` event: its name and JSON parameters.
    Network(&'static str, String),
}

#[derive(Default)]
pub(crate) struct Table {
    pub tabs: Vec<TabInfo>,
    pub active: Option<TabId>,
    pub console: HashMap<TabId, VecDeque<ConsoleEntry>>,
    activity: HashMap<TabId, (u64, BrowserAction)>,
    pub network: HashMap<TabId, NetworkLog>,
    /// Downloads asked about or saved this run, oldest first.
    pub downloads: Vec<DownloadInfo>,
}

pub(crate) struct Shared {
    pub table: Mutex<Table>,
    changed: async_channel::Sender<()>,
    changes: async_channel::Receiver<()>,
    next_id: AtomicU64,
    thread_id: AtomicU32,
    commands: Mutex<mpsc::Sender<Command>>,
    /// `127.0.0.1:port` pairs pages may not reach (the app's own servers).
    pub internal: Mutex<Vec<String>>,
    placement: Mutex<Option<Option<(TabId, PhysRect)>>>,
    /// What a new tab the user opens shows (`None`: a blank page).
    homepage: Mutex<Option<String>>,
    /// Which sites agents may use, and the questions waiting for the user.
    pub sites: Arc<SiteGate>,
    /// Where saved downloads go.
    pub downloads_dir: Mutex<PathBuf>,
    pub next_download: AtomicU64,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn notify(&self) {
        let _ = self.changed.try_send(());
    }

    pub fn update_tab(&self, id: TabId, f: impl FnOnce(&mut TabInfo)) {
        let mut table = lock(&self.table);
        if let Some(tab) = table.tabs.iter_mut().find(|t| t.id == id) {
            f(tab);
        }
        drop(table);
        self.notify();
    }

    pub fn update_download(&self, id: DownloadId, f: impl FnOnce(&mut DownloadInfo)) {
        let mut table = lock(&self.table);
        if let Some(download) = table.downloads.iter_mut().find(|d| d.id == id) {
            f(download);
        }
        drop(table);
        self.notify();
    }

    pub fn push_console(&self, id: TabId, entry: ConsoleEntry) {
        let mut table = lock(&self.table);
        let log = table.console.entry(id).or_default();
        if log.len() >= CONSOLE_KEEP {
            log.pop_front();
        }
        log.push_back(entry);
    }

    fn send(&self, command: Command) {
        let _ = lock(&self.commands).send(command);
        #[cfg(windows)]
        engine::wake(self.thread_id.load(Ordering::SeqCst));
    }
}

/// Labels are fixed by the host. A page cannot supply status text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    Navigate,
    Read,
    Inspect,
    Click,
    Type,
    Capture,
    Console,
    Network,
}

impl BrowserAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Navigate => "Opening a page",
            Self::Read => "Reading page",
            Self::Inspect => "Finding controls",
            Self::Click => "Clicking",
            Self::Type => "Typing text",
            Self::Capture => "Capturing page",
            Self::Console => "Reading console",
            Self::Network => "Checking requests",
        }
    }
}

/// Why [`BrowserHost::begin_activity`] refuses a tab another action uses.
pub const BUSY: &str = "Another action is using this tab. Wait for it to finish.";

/// One reservation per tab. Drop clears the indicator on success, error or unwind.
pub struct BrowserActivity {
    host: BrowserHost,
    tab: TabId,
}

impl Drop for BrowserActivity {
    fn drop(&mut self) {
        lock(&self.host.shared.table).activity.remove(&self.tab);
        self.host.shared.send(Command::Act(self.tab, false));
        self.host.shared.notify();
    }
}

/// The handle to the browser. Clone it freely.
#[derive(Clone)]
pub struct BrowserHost {
    shared: Arc<Shared>,
}

impl BrowserHost {
    /// Starts the browser thread. `parent` is the app window's HWND; tabs
    /// keep their logins in `profile_dir`, apart from the user's own browsers.
    pub fn start(profile_dir: PathBuf, parent: isize) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let (changed, changes) = async_channel::bounded(1);
        let ping = changed.clone();
        let sites = Arc::new(SiteGate::new(move || {
            let _ = ping.try_send(());
        }));
        let shared = Arc::new(Shared {
            table: Mutex::new(Table::default()),
            changed,
            changes,
            next_id: AtomicU64::new(1),
            thread_id: AtomicU32::new(0),
            commands: Mutex::new(tx.clone()),
            internal: Mutex::new(Vec::new()),
            placement: Mutex::new(None),
            homepage: Mutex::new(None),
            sites,
            downloads_dir: Mutex::new(default_downloads_dir()),
            next_download: AtomicU64::new(1),
        });
        #[cfg(windows)]
        {
            let thread_id = engine::spawn(shared.clone(), tx, rx, profile_dir, parent)?;
            shared.thread_id.store(thread_id, Ordering::SeqCst);
            Ok(Self { shared })
        }
        #[cfg(not(windows))]
        {
            let _ = (rx, profile_dir, parent);
            Err("The built-in browser needs Windows (WebView2).".into())
        }
    }

    pub fn begin_activity(
        &self,
        tab: TabId,
        action: BrowserAction,
    ) -> Result<BrowserActivity, String> {
        let mut table = lock(&self.shared.table);
        let loads = table
            .tabs
            .iter()
            .find(|t| t.id == tab && !t.hidden)
            .ok_or_else(|| "The browser tab closed.".to_string())?
            .loads;
        if table.activity.contains_key(&tab) {
            return Err(BUSY.into());
        }
        table.activity.insert(tab, (loads, action));
        drop(table);
        self.shared.send(Command::Act(tab, true));
        self.shared.notify();
        Ok(BrowserActivity { host: self.clone(), tab })
    }

    pub fn activity(&self, tab: &TabInfo) -> Option<BrowserAction> {
        let (loads, action) = *lock(&self.shared.table).activity.get(&tab.id)?;
        (loads == tab.loads || action == BrowserAction::Navigate).then_some(action)
    }

    /// Fires (coalesced) whenever any tab changes.
    pub fn changes(&self) -> async_channel::Receiver<()> {
        self.shared.changes.clone()
    }

    /// Pages may not open these `127.0.0.1:port` addresses (the app's own servers).
    pub fn block_internal(&self, host_port: String) {
        lock(&self.shared.internal).push(host_port);
    }

    /// The Browser pane's tabs (hidden ones are left out).
    pub fn tabs(&self) -> Vec<TabInfo> {
        lock(&self.shared.table).tabs.iter().filter(|t| !t.hidden).cloned().collect()
    }

    pub fn tab(&self, id: TabId) -> Option<TabInfo> {
        lock(&self.shared.table).tabs.iter().find(|t| t.id == id).cloned()
    }

    pub fn active(&self) -> Option<TabId> {
        lock(&self.shared.table).active
    }

    pub fn activate(&self, id: TabId) {
        let mut table = lock(&self.shared.table);
        if table.tabs.iter().any(|t| t.id == id && !t.hidden) {
            table.active = Some(id);
        }
        drop(table);
        self.shared.notify();
    }

    /// Checks typed text: the URL it means, or why it is refused.
    pub fn resolve(&self, input: &str) -> Result<String, Blocked> {
        let url = normalize_input(input).ok_or(Blocked::Invalid)?;
        check_url(&url, &lock(&self.shared.internal))?;
        Ok(url)
    }

    /// Sets the page new tabs the user opens start on (`None`: blank).
    pub fn set_homepage(&self, homepage: Option<String>) {
        *lock(&self.shared.homepage) = homepage.filter(|h| !h.trim().is_empty());
    }

    pub fn homepage(&self) -> Option<String> {
        lock(&self.shared.homepage).clone()
    }

    /// Deletes cookies, cache, history and site data (sign-ins included) of
    /// the browser profile. Waits up to 20 s for WebView2 to finish.
    pub fn clear_browsing_data(&self) -> Result<(), String> {
        let (reply, done) = mpsc::channel();
        self.shared.send(Command::ClearData(reply));
        done.recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| Err("The browser did not answer.".into()))
    }

    /// Opens a tab on `input` (or, for the user, the homepage; else a blank
    /// page) and makes it the active one.
    pub fn open_tab(&self, input: Option<&str>, owner: TabOwner) -> Result<TabId, Blocked> {
        self.open_tab_in(input, owner, None, false)
    }

    /// Opens a page that is not one of the Browser pane's tabs: it is not
    /// listed, never becomes the active tab, and is never placed on
    /// screen. Its owner reads its pixels ([`BrowserHost::cdp`]) once it is
    /// parked ([`BrowserHost::park`]).
    pub fn open_hidden_tab(&self, input: &str) -> Result<TabId, Blocked> {
        self.open_tab_in(Some(input), TabOwner::User, None, true)
    }

    /// Keeps a hidden tab painting out of sight at `size` (physical
    /// pixels), so it can be captured at any moment; `None` lets it rest.
    pub fn park(&self, id: TabId, size: Option<(i32, i32)>) {
        self.shared.send(Command::Park(id, size));
    }

    /// Like [`BrowserHost::open_tab`], in its own browser profile kept in
    /// `profile_dir`: none of the shared profile's cookies or logins (nor the
    /// user's own browsers') reach it. Used to sign an agent account in as
    /// someone other than whoever is signed in elsewhere.
    pub fn open_tab_in_profile(
        &self,
        url: &str,
        owner: TabOwner,
        profile_dir: PathBuf,
    ) -> Result<TabId, Blocked> {
        self.open_tab_in(Some(url), owner, Some(profile_dir), false)
    }

    fn open_tab_in(
        &self,
        input: Option<&str>,
        owner: TabOwner,
        profile: Option<PathBuf>,
        hidden: bool,
    ) -> Result<TabId, Blocked> {
        let homepage = match owner {
            TabOwner::User if !hidden => self.homepage(),
            _ => None,
        };
        let url = match input.map(str::to_string).or(homepage) {
            Some(input) => self.resolve(&input)?,
            None => BLANK.to_string(),
        };
        let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
        {
            let mut table = lock(&self.shared.table);
            table.tabs.push(TabInfo {
                id,
                owner,
                title: String::new(),
                url: url.clone(),
                loading: true,
                can_go_back: false,
                can_go_forward: false,
                loads: 0,
                notice: None,
                error: None,
                failed: None,
                hidden,
            });
            if !hidden {
                table.active = Some(id);
            }
        }
        self.shared.send(Command::Create { id, url, profile });
        self.shared.notify();
        Ok(id)
    }

    pub fn close_tab(&self, id: TabId) {
        {
            let mut table = lock(&self.shared.table);
            let Some(ix) = table.tabs.iter().position(|t| t.id == id) else { return };
            table.tabs.remove(ix);
            table.console.remove(&id);
            table.network.remove(&id);
            if table.active == Some(id) {
                // The neighbour that is one of the pane's own tabs.
                let shown: Vec<TabId> =
                    table.tabs.iter().filter(|t| !t.hidden).map(|t| t.id).collect();
                let before =
                    table.tabs[..ix.min(table.tabs.len())].iter().filter(|t| !t.hidden).count();
                table.active = shown.get(before.min(shown.len().saturating_sub(1))).copied();
            }
        }
        self.shared.send(Command::Close(id));
        self.shared.notify();
    }

    /// Loads typed text (a URL or a search) in a tab. Returns the URL, or why it was refused.
    pub fn navigate(&self, id: TabId, input: &str) -> Result<String, Blocked> {
        let url = match self.resolve(input) {
            Ok(url) => url,
            Err(blocked) => {
                self.shared.update_tab(id, |t| t.notice = Some(blocked.to_string()));
                return Err(blocked);
            }
        };
        self.shared.update_tab(id, |t| {
            t.notice = None;
            t.failed = None;
            t.loading = true;
            t.url = url.clone();
        });
        self.shared.send(Command::Navigate(id, url.clone()));
        Ok(url)
    }

    pub fn back(&self, id: TabId) {
        self.shared.send(Command::Back(id));
    }

    pub fn forward(&self, id: TabId) {
        self.shared.send(Command::Forward(id));
    }

    pub fn reload(&self, id: TabId) {
        self.shared.send(Command::Reload(id));
    }

    pub fn stop(&self, id: TabId) {
        self.shared.send(Command::Stop(id));
    }

    /// Gives an agent's tab to the user; the agent opens a new one next time.
    pub fn take_over(&self, id: TabId) {
        self.shared.update_tab(id, |t| t.owner = TabOwner::User);
    }

    pub fn dismiss_notice(&self, id: TabId) {
        self.shared.update_tab(id, |t| t.notice = None);
    }

    /// Shows `id` over `rect` (physical pixels in the parent window) and hides
    /// every other tab. Repeated identical calls cost nothing.
    pub fn show(&self, id: TabId, rect: PhysRect) {
        self.place(Some((id, rect)));
    }

    /// Shows where an agent is acting on a tab's page: a ring round the
    /// element and a label, in a host window above the page (never in its
    /// DOM). It hides itself after `hold_ms`; `None` clears it now.
    pub fn mark(&self, id: TabId, mark: Option<mark::PageMark>) {
        self.shared.send(Command::Mark(id, mark));
    }

    /// Hides every tab (the pane is off screen or something covers it).
    pub fn hide(&self) {
        self.place(None);
    }

    fn place(&self, placement: Option<(TabId, PhysRect)>) {
        let mut last = lock(&self.shared.placement);
        if *last == Some(placement) {
            return;
        }
        *last = Some(placement);
        drop(last);
        self.shared.send(Command::Place(placement));
    }

    /// Moves keyboard focus into the tab's page.
    pub fn focus(&self, id: TabId) {
        self.shared.send(Command::Focus(id));
    }

    /// Runs `script` in the tab's page and returns its JSON-encoded result.
    /// Blocks the calling thread; never call it on the browser thread.
    pub fn eval(&self, id: TabId, script: &str, timeout: Duration) -> Result<String, String> {
        let (reply, rx) = mpsc::channel();
        self.shared.send(Command::Eval { id, script: script.to_string(), reply });
        rx.recv_timeout(timeout).map_err(|_| "The page did not answer in time.".to_string())?
    }

    /// Calls a Chrome DevTools Protocol method on the tab and returns the JSON result.
    pub fn cdp(
        &self,
        id: TabId,
        method: &str,
        params: &serde_json::Value,
        timeout: Duration,
    ) -> Result<String, String> {
        let (reply, rx) = mpsc::channel();
        let params = params.to_string();
        self.shared.send(Command::Cdp { id, method: method.to_string(), params, reply });
        rx.recv_timeout(timeout).map_err(|_| format!("{method} did not answer in time."))?
    }

    /// A PNG screenshot of the tab's page: the `Page.captureScreenshot` JSON result.
    /// A tab that is not on screen is painted off screen for it.
    pub fn capture(&self, id: TabId, timeout: Duration) -> Result<String, String> {
        let (reply, rx) = mpsc::channel();
        self.shared.send(Command::Capture { id, reply });
        rx.recv_timeout(timeout)
            .map_err(|_| "The screenshot did not finish in time.".to_string())?
    }

    /// The tab's recent console messages, oldest first.
    pub fn console(&self, id: TabId) -> Vec<ConsoleEntry> {
        lock(&self.shared.table)
            .console
            .get(&id)
            .map(|c| c.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The tab's recent network requests, oldest first.
    pub fn network(&self, id: TabId) -> Vec<NetRequest> {
        lock(&self.shared.table).network.get(&id).map(NetworkLog::entries).unwrap_or_default()
    }

    /// The agents' site rules and open prompts.
    pub fn sites(&self) -> &Arc<SiteGate> {
        &self.shared.sites
    }

    /// Downloads asked about or saved this run, oldest first.
    pub fn downloads(&self) -> Vec<DownloadInfo> {
        lock(&self.shared.table).downloads.clone()
    }

    pub fn set_downloads_dir(&self, dir: PathBuf) {
        *lock(&self.shared.downloads_dir) = dir;
    }

    pub fn downloads_dir(&self) -> PathBuf {
        lock(&self.shared.downloads_dir).clone()
    }

    /// Saves a download the page asked for into the downloads folder (under
    /// a free name). Only the user's click calls this; agents cannot.
    pub fn save_download(&self, id: DownloadId) {
        let Some(info) = self.downloads().into_iter().find(|d| d.id == id) else { return };
        if info.state != DownloadState::Asking {
            return;
        }
        let dir = self.downloads_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = downloads::unique_path(&dir, &info.file_name, |p| p.exists());
        self.shared.update_download(id, |d| d.state = DownloadState::Saving { received: 0 });
        self.shared.send(Command::DownloadAnswer { id, save_to: Some(path) });
    }

    /// Cancels a download that is asking or saving.
    pub fn cancel_download(&self, id: DownloadId) {
        self.shared.send(Command::DownloadAnswer { id, save_to: None });
    }

    /// Hides a finished download's bar.
    pub fn dismiss_download(&self, id: DownloadId) {
        let mut table = lock(&self.shared.table);
        table.downloads.retain(|d| d.id != id || !d.is_finished());
        drop(table);
        self.shared.notify();
    }

    /// Shows a download bar with no file behind it (the smoke run's screenshot).
    pub fn demo_download(
        &self,
        file_name: &str,
        host: &str,
        total: Option<u64>,
        state: DownloadState,
    ) {
        let id = self.shared.next_download.fetch_add(1, Ordering::SeqCst);
        let tab = self.active().unwrap_or(0);
        lock(&self.shared.table).downloads.push(DownloadInfo {
            id,
            tab,
            file_name: file_name.into(),
            host: host.into(),
            total,
            state,
        });
        self.shared.notify();
    }

    /// Waits until the tab has finished more than `after` page loads and is
    /// not loading. False on timeout or when the tab is gone.
    pub fn wait_loaded(&self, id: TabId, after: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match self.tab(id) {
                None => return false,
                Some(tab) if tab.error.is_some() => return false,
                Some(tab) if tab.loads > after && !tab.loading => return true,
                Some(_) => {}
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// Ends the browser thread and closes every tab.
    pub fn shutdown(&self) {
        self.shared.send(Command::Shutdown);
    }
}

/// The user's Downloads folder (`%USERPROFILE%\Downloads`), else the temp folder.
pub fn default_downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

/// Gives keyboard focus back to the app's window if a web page holds it, so
/// clicks on the app's own UI reach its text fields again.
pub fn reclaim_focus(parent: isize) {
    #[cfg(windows)]
    engine::reclaim_focus(parent);
    #[cfg(not(windows))]
    let _ = parent;
}
