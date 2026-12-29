//! The browser thread: owns every `wry::WebView`, runs a Win32 message loop,
//! and applies commands from [`crate::BrowserHost`].
//!
//! WebView2 needs a single-threaded COM apartment and a message pump on the
//! thread that created it. Keeping it off the GPUI thread matters: creating a
//! web view pumps messages while it waits, which would re-enter GPUI.
//! The tabs' windows are children of the app's window anyway (Windows allows
//! a child on another thread; the two threads then share input state).

use std::cell::RefCell;
use std::collections::HashMap;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED,
    COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2,
    ICoreWebView2_4, ICoreWebView2Deferral, ICoreWebView2DownloadOperation,
    ICoreWebView2DownloadStartingEventArgs,
};
use webview2_com::{
    BytesReceivedChangedEventHandler, CallDevToolsProtocolMethodCompletedHandler,
    DevToolsProtocolEventReceivedEventHandler, DownloadStartingEventHandler,
    NavigationCompletedEventHandler, StateChangedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateEllipticRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, IsChild, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetTimer, TranslateMessage, WM_APP, WM_TIMER,
};
use windows_core::{HSTRING, Interface, PWSTR};
use wry::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::downloads::{DownloadId, DownloadInfo, DownloadState, name_from_url};
use crate::network::NETWORK_EVENTS;
use crate::region::{Piece, bottom_corners_clip};
use crate::{Command, ConsoleEntry, PhysRect, Shared, TabEvent, TabId, check_url, lock};

/// The size of a tab that was never on screen: an ordinary laptop page, so
/// sites do not fold their menus away.
const AWAY_SIZE: (f64, f64) = (1280., 800.);
/// How long a hidden tab goes on painting after an agent's last action, so
/// an open menu stays open and a list goes on loading until the next one.
const LINGER: Duration = Duration::from_secs(20);

/// Starts the thread; returns its id once its message queue exists.
pub(crate) fn spawn(
    shared: Arc<Shared>,
    tx: Sender<Command>,
    rx: Receiver<Command>,
    profile_dir: PathBuf,
    parent: isize,
) -> Result<u32, String> {
    if parent == 0 {
        return Err("no parent window for the browser".into());
    }
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("bhippi-browser".into())
        .spawn(move || {
            // SAFETY: plain Win32 calls on this thread.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                // Creates the thread's message queue before anyone posts to it.
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                // A slow tick, so a wake-up eaten by WebView2's own waiting never stalls a command.
                SetTimer(None, 0, 50, None);
                let _ = ready_tx.send(GetCurrentThreadId());
            }
            let mut engine = Engine {
                shared,
                tx,
                parent,
                context: WebContext::new(Some(profile_dir)),
                profiles: HashMap::new(),
                separate: Default::default(),
                views: HashMap::new(),
                shown: None,
                last_size: None,
                parked: HashMap::new(),
                awake: HashMap::new(),
                regions: HashMap::new(),
                downloads: Rc::new(RefCell::new(HashMap::new())),
                marker: None,
            };
            engine.run(rx);
        })
        .map_err(|e| format!("could not start the browser thread: {e}"))?;
    ready_rx.recv().map_err(|_| "the browser thread stopped while starting".to_string())
}

/// Kicks the browser thread's message loop so it reads new commands.
pub(crate) fn wake(thread_id: u32) {
    if thread_id != 0 {
        // SAFETY: posting a message with no payload.
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_APP, WPARAM(0), LPARAM(0));
        }
    }
}

pub(crate) fn reclaim_focus(parent: isize) {
    let parent = HWND(parent as *mut _);
    // SAFETY: focus queries on windows of this process.
    unsafe {
        let focus = GetFocus();
        if !focus.0.is_null() && focus != parent && IsChild(parent, focus).as_bool() {
            let _ = SetFocus(Some(parent));
        }
    }
}

/// The app's window, as a parent for `build_as_child`.
struct Parent(isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        // SAFETY: the app's window outlives the browser thread's use of it.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

struct Engine {
    shared: Arc<Shared>,
    tx: Sender<Command>,
    parent: isize,
    context: WebContext,
    /// Separate profiles (one per folder), for tabs opened in their own.
    profiles: HashMap<PathBuf, WebContext>,
    /// Tabs in a separate profile.
    separate: std::collections::HashSet<TabId>,
    views: HashMap<TabId, WebView>,
    shown: Option<(TabId, PhysRect)>,
    /// The size tabs were last shown at, for painting hidden tabs off screen.
    last_size: Option<(i32, i32)>,
    /// Hidden tabs kept painting out of sight, and at what size.
    parked: HashMap<TabId, (i32, i32)>,
    /// Tabs an agent acts on: they paint even when hidden (a page that does
    /// not paint leaves mouse and wheel events unanswered). `None` while an
    /// action runs, then the moment they may rest again.
    awake: HashMap<TabId, Option<Instant>>,
    /// The clip each tab's window has: (width, height, left and right radius).
    regions: HashMap<TabId, (i32, i32, i32, i32)>,
    /// Downloads waiting for the user's answer or saving, by id.
    downloads: Rc<RefCell<HashMap<DownloadId, PendingDownload>>>,
    /// The agent marker's window (made the first time an agent acts).
    marker: Option<crate::marker::Marker>,
}

/// A download WebView2 holds until the deferral completes.
struct PendingDownload {
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: ICoreWebView2Deferral,
    operation: ICoreWebView2DownloadOperation,
    /// Set once saving started; cancelling then goes through the operation.
    started: bool,
}

impl Engine {
    fn run(&mut self, rx: Receiver<Command>) {
        loop {
            while let Ok(command) = rx.try_recv() {
                if matches!(command, Command::Shutdown) {
                    self.views.clear();
                    return;
                }
                self.handle(command);
            }
            self.rest_idle();
            let mut msg = MSG::default();
            // SAFETY: the standard message loop.
            unsafe {
                if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if msg.message == WM_TIMER
                && msg.wParam.0 == crate::marker::HIDE_TIMER
                && let Some(marker) = &mut self.marker
                && msg.hwnd == marker.hwnd()
            {
                marker.clear();
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Create { id, url, profile } => self.create(id, &url, profile),
            Command::Close(id) => {
                self.views.remove(&id);
                if let Some(marker) = &mut self.marker {
                    marker.set(self.parent, self.shown, id, None);
                }
                self.parked.remove(&id);
                self.awake.remove(&id);
                self.regions.remove(&id);
                self.separate.remove(&id);
                if self.shown.is_some_and(|(t, _)| t == id) {
                    self.shown = None;
                }
            }
            Command::Navigate(id, url) => {
                if let Some(view) = self.views.get(&id) {
                    let _ = view.load_url(&url);
                }
            }
            Command::Back(id) => self.with(id, |v| v.go_back()),
            Command::Forward(id) => self.with(id, |v| v.go_forward()),
            Command::Reload(id) => self.with(id, |v| v.reload()),
            Command::Stop(id) => {
                if let Some(view) = self.views.get(&id) {
                    // SAFETY: a plain call on the tab's own WebView2.
                    let _ = unsafe { view.webview().Stop() };
                }
            }
            Command::Place(placement) => {
                self.place(placement);
                if let Some(marker) = &mut self.marker {
                    marker.redraw(self.parent, self.shown);
                }
            }
            Command::Mark(id, mark) => {
                if self.marker.is_none() && mark.is_some() {
                    self.marker = crate::marker::Marker::new(self.parent);
                }
                if let Some(marker) = &mut self.marker {
                    marker.set(self.parent, self.shown, id, mark);
                }
            }
            Command::Park(id, size) => self.park(id, size),
            Command::Act(id, busy) => self.act(id, busy),
            Command::Focus(id) => self.with(id, |v| v.focus()),
            Command::Eval { id, script, reply } => match self.views.get(&id) {
                Some(view) => {
                    let failed = reply.clone();
                    if let Err(err) = view.evaluate_script_with_callback(&script, move |result| {
                        let _ = reply.send(Ok(result));
                    }) {
                        let _ = failed.send(Err(err.to_string()));
                    }
                }
                None => {
                    let _ = reply.send(Err(self.missing(id)));
                }
            },
            Command::Cdp { id, method, params, reply } => match self.views.get(&id) {
                Some(view) => call_cdp(&view.webview(), &method, &params, reply),
                None => {
                    let _ = reply.send(Err(self.missing(id)));
                }
            },
            Command::Capture { id, reply } => self.capture(id, reply),
            Command::Event(id, event) => self.on_event(id, event),
            Command::ClearData(reply) => self.clear_data(reply),
            Command::DownloadAnswer { id, save_to } => self.answer_download(id, save_to),
            Command::Shutdown => {}
        }
    }

    fn missing(&self, id: TabId) -> String {
        match self.shared_tab_error(id) {
            Some(err) => format!("The tab could not start: {err}"),
            None => "That tab is not open (or is still starting).".to_string(),
        }
    }

    fn shared_tab_error(&self, id: TabId) -> Option<String> {
        lock(&self.shared.table).tabs.iter().find(|t| t.id == id).and_then(|t| t.error.clone())
    }

    fn with(&self, id: TabId, f: impl FnOnce(&WebView) -> wry::Result<()>) {
        if let Some(view) = self.views.get(&id) {
            let _ = f(view);
        }
    }

    fn create(&mut self, id: TabId, url: &str, profile: Option<PathBuf>) {
        // Closed again before it got here.
        if !lock(&self.shared.table).tabs.iter().any(|t| t.id == id) {
            return;
        }
        let away = self.away();
        let context = match profile {
            Some(dir) => {
                let _ = std::fs::create_dir_all(&dir);
                self.separate.insert(id);
                self.profiles.entry(dir.clone()).or_insert_with(|| WebContext::new(Some(dir)))
            }
            None => &mut self.context,
        };
        let tx = self.tx.clone();
        let event = move |event: TabEvent| {
            let _ = tx.send(Command::Event(id, event));
        };
        let on_title = event.clone();
        let on_load = event.clone();
        let on_window = event.clone();
        let on_navigate = event.clone();
        let shared = self.shared.clone();

        let builder = WebViewBuilder::new_with_web_context(context)
            .with_url(url)
            .with_visible(false)
            .with_bounds(away)
            .with_devtools(cfg!(debug_assertions))
            .with_hotkeys_zoom(true)
            .with_navigation_handler(move |url| {
                let internal = lock(&shared.internal).clone();
                match check_url(&url, &internal) {
                    Ok(()) => true,
                    Err(blocked) => {
                        on_navigate(TabEvent::Blocked(url, blocked));
                        false
                    }
                }
            })
            // New windows become tabs; the browser never opens a window of its own.
            .with_new_window_req_handler(move |url, _| {
                on_window(TabEvent::NewWindow(url));
                NewWindowResponse::Deny
            })
            .with_document_title_changed_handler(move |title| on_title(TabEvent::Title(title)))
            .with_on_page_load_handler(move |kind, url| {
                on_load(match kind {
                    PageLoadEvent::Started => TabEvent::LoadStarted(url),
                    PageLoadEvent::Finished => TabEvent::LoadFinished(url),
                })
            })
            .with_default_context_menus(true);

        match builder.build_as_child(&Parent(self.parent)) {
            Ok(view) => {
                watch_console(&view.webview(), self.tx.clone(), id);
                watch_network(&view.webview(), self.tx.clone(), id);
                watch_failures(&view.webview(), self.tx.clone(), id);
                // Nothing is saved to disk without the user's Save.
                watch_downloads(&view.webview(), self.shared.clone(), self.downloads.clone(), id);
                self.views.insert(id, view);
                // It may have been asked to show before it existed.
                if let Some((shown, rect)) = self.shown
                    && shown == id
                {
                    self.shown = None;
                    self.place(Some((shown, rect)));
                }
            }
            Err(err) => {
                let message = err.to_string();
                self.shared.update_tab(id, |t| {
                    t.loading = false;
                    t.error = Some(message);
                });
            }
        }
    }

    /// Screenshots a tab. A hidden tab does not paint, so it is shown just
    /// outside the parent's client area (clipped, so nothing appears on
    /// screen) until the capture is done.
    fn capture(&mut self, id: TabId, reply: Sender<Result<String, String>>) {
        let Some(view) = self.views.get(&id) else {
            let _ = reply.send(Err(self.missing(id)));
            return;
        };
        let on_screen = self.shown.map(|(t, _)| t) == Some(id);
        if !on_screen {
            let _ = view.set_bounds(self.away());
            let _ = view.set_visible(true);
        }
        let (done_tx, done_rx) = mpsc::channel::<Result<String, String>>();
        call_cdp(&view.webview(), "Page.captureScreenshot", r#"{"format":"png"}"#, done_tx);
        // Forward the result, then let the loop hide the tab again.
        let tx = self.tx.clone();
        // SAFETY: reads this thread's id.
        let thread_id = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || {
            let result = done_rx
                .recv_timeout(Duration::from_secs(20))
                .unwrap_or_else(|_| Err("The page did not paint in time.".into()));
            let _ = reply.send(result);
            let _ = tx.send(Command::Event(id, TabEvent::Captured));
            wake(thread_id);
        });
    }

    /// Where a hidden tab goes: beyond the window's top-left corner, at the
    /// size tabs were last shown at.
    fn away(&self) -> Rect {
        match self.last_size {
            Some((width, height)) => Rect {
                position: PhysicalPosition::new(-width - 64, -height - 64).into(),
                size: PhysicalSize::new(width, height).into(),
            },
            None => Rect {
                position: LogicalPosition::new(-AWAY_SIZE.0 - 64., -AWAY_SIZE.1 - 64.).into(),
                size: LogicalSize::new(AWAY_SIZE.0, AWAY_SIZE.1).into(),
            },
        }
    }

    /// An agent's action on a tab begins or ends.
    fn act(&mut self, id: TabId, busy: bool) {
        if !self.views.contains_key(&id) {
            return;
        }
        let until = (!busy).then(|| Instant::now() + LINGER);
        if self.awake.insert(id, until).is_none() {
            self.rest(id);
        }
    }

    /// Lets tabs whose agent has gone quiet stop painting.
    fn rest_idle(&mut self) {
        let now = Instant::now();
        let quiet: Vec<TabId> = self
            .awake
            .iter()
            .filter(|(_, until)| until.is_some_and(|t| t <= now))
            .map(|(id, _)| *id)
            .collect();
        for id in quiet {
            self.awake.remove(&id);
            self.rest(id);
        }
    }

    /// A tab that is not on screen: painting out of sight while an agent
    /// uses it, else hidden. Tabs shown or parked stay as they are.
    fn rest(&self, id: TabId) {
        if self.shown.is_some_and(|(t, _)| t == id) || self.parked.contains_key(&id) {
            return;
        }
        let Some(view) = self.views.get(&id) else { return };
        let awake = self.awake.contains_key(&id);
        if awake {
            let _ = view.set_bounds(self.away());
        }
        let _ = view.set_visible(awake);
    }

    /// Puts a hidden tab beyond the window's top-left corner, visible to
    /// the engine (so it paints and animates) but not to the eye.
    fn park(&mut self, id: TabId, size: Option<(i32, i32)>) {
        match size {
            Some((width, height)) => {
                self.parked.insert(id, (width.max(1), height.max(1)));
            }
            None => {
                self.parked.remove(&id);
            }
        }
        let Some(view) = self.views.get(&id) else { return };
        match self.parked.get(&id) {
            Some(&(width, height)) => {
                let _ = view.set_bounds(Rect {
                    position: PhysicalPosition::new(-width - 64, -height - 64).into(),
                    size: PhysicalSize::new(width, height).into(),
                });
                let _ = view.set_visible(true);
            }
            None => {
                let _ = view.set_visible(false);
            }
        }
    }

    fn place(&mut self, placement: Option<(TabId, PhysRect)>) {
        let previous = self.shown.map(|(id, _)| id);
        let next = placement.map(|(id, _)| id);
        self.shown = placement;
        if let Some(prev) = previous
            && Some(prev) != next
        {
            self.rest(prev);
        }
        if let Some((_, rect)) = placement {
            self.last_size = Some((rect.width.max(1), rect.height.max(1)));
        }
        if let Some((id, rect)) = placement
            && let Some(view) = self.views.get(&id)
        {
            let _ = view.set_bounds(Rect {
                position: PhysicalPosition::new(rect.x, rect.y).into(),
                size: PhysicalSize::new(rect.width.max(1), rect.height.max(1)).into(),
            });
            let shape = (
                rect.width.max(1),
                rect.height.max(1),
                rect.radius_bottom_left.max(0),
                rect.radius_bottom_right.max(0),
            );
            if self.regions.get(&id) != Some(&shape) {
                self.regions.insert(id, shape);
                clip_corners(view.hwnd(), shape);
            }
            let _ = view.set_visible(true);
        }
    }

    fn on_event(&mut self, id: TabId, event: TabEvent) {
        let view = self.views.get(&id);
        let history = |view: Option<&WebView>| {
            view.map(|v| (v.can_go_back().unwrap_or(false), v.can_go_forward().unwrap_or(false)))
        };
        match event {
            TabEvent::Title(title) => self.shared.update_tab(id, |t| t.title = title),
            TabEvent::LoadStarted(url) => {
                let nav = history(view);
                self.shared.update_tab(id, |t| {
                    t.loading = true;
                    // The error page itself loads as a blank document; the
                    // tab keeps showing the address that failed.
                    if t.failed.is_some() && is_error_document(&url) {
                    } else if !url.is_empty() {
                        t.failed = None;
                        t.url = url;
                    }
                    if let Some((back, forward)) = nav {
                        (t.can_go_back, t.can_go_forward) = (back, forward);
                    }
                });
            }
            TabEvent::LoadFinished(url) => {
                let nav = history(view);
                self.shared.update_tab(id, |t| {
                    t.loading = false;
                    t.loads += 1;
                    if t.failed.is_some() && is_error_document(&url) {
                    } else if !url.is_empty() {
                        t.url = url;
                    }
                    if let Some((back, forward)) = nav {
                        (t.can_go_back, t.can_go_forward) = (back, forward);
                    }
                });
            }
            TabEvent::NewWindow(url) => {
                let internal = lock(&self.shared.internal).clone();
                if check_url(&url, &internal).is_err() || url.is_empty() {
                    return;
                }
                let owner = lock(&self.shared.table)
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.owner.clone());
                if let Some(owner) = owner {
                    let host = crate::BrowserHost { shared: self.shared.clone() };
                    let _ = host.open_tab(Some(&url), owner);
                }
            }
            TabEvent::Network(event, json) => {
                lock(&self.shared.table).network.entry(id).or_default().apply(event, &json);
            }
            TabEvent::Blocked(url, why) => {
                let url: String = url.chars().take(80).collect();
                self.shared.update_tab(id, |t| {
                    t.loading = false;
                    t.notice = Some(format!("{why} ({url})"));
                });
            }
            TabEvent::Console(entry) => self.shared.push_console(id, entry),
            TabEvent::Failed(status) => {
                let Some(failure) = crate::LoadFailure::from_status(status) else { return };
                let url = lock(&self.shared.table)
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.url.clone())
                    .unwrap_or_default();
                self.shared.update_tab(id, |t| {
                    t.loading = false;
                    t.failed = Some(failure);
                    t.title = failure.title().to_string();
                });
                if let Some(view) = view {
                    let page = crate::error_page(&url, failure);
                    // SAFETY: a COM call on the thread that owns the web view.
                    let _ = unsafe { view.webview().NavigateToString(&HSTRING::from(page)) };
                }
            }
            TabEvent::Captured => self.rest(id),
        }
    }
}

impl Engine {
    /// Saves (to `save_to`) or cancels a download the page started.
    fn answer_download(&mut self, id: DownloadId, save_to: Option<PathBuf>) {
        // Take what is needed and let go of the table before calling into
        // WebView2: completing the deferral can fire the download's events
        // at once, and their handlers use the table too.
        let (args, deferral, operation, started) = {
            let mut pending = self.downloads.borrow_mut();
            let Some(download) = pending.get_mut(&id) else { return };
            let started = download.started;
            let taken = (
                download.args.clone(),
                download.deferral.clone(),
                download.operation.clone(),
                started,
            );
            match &save_to {
                Some(_) => download.started = true,
                None if !started => {
                    pending.remove(&id);
                }
                None => {}
            }
            taken
        };
        // SAFETY: COM calls on the thread that owns the web view.
        unsafe {
            match save_to {
                Some(path) if !started => {
                    let _ = args.SetResultFilePath(&HSTRING::from(path.to_string_lossy().as_ref()));
                    let _ = deferral.Complete();
                }
                Some(_) => {}
                None if started => {
                    let _ = operation.Cancel();
                }
                None => {
                    let _ = args.SetCancel(true);
                    let _ = deferral.Complete();
                    self.shared.update_download(id, |d| d.state = DownloadState::Cancelled);
                }
            }
        }
    }

    /// Clears the profile's browsing data through any web view (they share
    /// one profile); with no tab open, a hidden blank one is made for it.
    fn clear_data(&mut self, reply: Sender<Result<(), String>>) {
        // A tab in a separate profile would clear that one instead.
        let shared_view =
            self.views.iter().find(|(id, _)| !self.separate.contains(id)).map(|(_, view)| view);
        let result = match shared_view {
            Some(view) => view.clear_all_browsing_data().map_err(|e| e.to_string()),
            None => WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(crate::BLANK)
                .with_visible(false)
                .build_as_child(&Parent(self.parent))
                .and_then(|view| view.clear_all_browsing_data())
                .map_err(|e| e.to_string()),
        };
        let _ = reply.send(result);
    }
}

/// The error page loads as `about:blank` or a `data:` document.
fn is_error_document(url: &str) -> bool {
    url.is_empty() || url.starts_with("about:blank") || url.starts_with("data:")
}

/// Clips a tab's window so its bottom corners follow the rounded corners of
/// the window around it: (width, height, left radius, right radius).
fn clip_corners(hwnd: HWND, (width, height, left, right): (i32, i32, i32, i32)) {
    // SAFETY: GDI region calls; the window owns the region it is given.
    unsafe {
        let Some(pieces) = bottom_corners_clip(width, height, left, right) else {
            SetWindowRgn(hwnd, None, true);
            return;
        };
        let region = CreateRectRgn(0, 0, 0, 0);
        for piece in pieces {
            let part = match piece {
                Piece::Rect((l, t, r, b)) => CreateRectRgn(l, t, r, b),
                Piece::Ellipse((l, t, r, b)) => CreateEllipticRgn(l, t, r, b),
            };
            CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

/// Holds every download the page starts until the user answers the bar in
/// the browser pane, then reports progress and the result.
fn watch_downloads(
    webview: &ICoreWebView2,
    shared: Arc<Shared>,
    pending: Rc<RefCell<HashMap<DownloadId, PendingDownload>>>,
    tab: TabId,
) {
    let Ok(webview4) = webview.cast::<ICoreWebView2_4>() else { return };
    let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: COM calls on the browser thread, inside the event.
        unsafe {
            // No default download flyout: the pane shows its own bar.
            args.SetHandled(true)?;
            let operation = args.DownloadOperation()?;
            let deferral = args.GetDeferral()?;
            let mut uri = PWSTR::null();
            operation.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            let mut suggested = PWSTR::null();
            args.ResultFilePath(&mut suggested)?;
            let suggested = take_pwstr(suggested);
            let mut total = 0i64;
            let _ = operation.TotalBytesToReceive(&mut total);
            let file_name = std::path::Path::new(&suggested)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| name_from_url(&uri));
            let host = url::Url::parse(&uri)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| "this page".into());
            let id = shared.next_download.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            watch_download_progress(&operation, shared.clone(), pending.clone(), id)?;
            pending.borrow_mut().insert(
                id,
                PendingDownload { args: args.clone(), deferral, operation, started: false },
            );
            lock(&shared.table).downloads.push(DownloadInfo {
                id,
                tab,
                file_name: crate::downloads::safe_file_name(&file_name),
                host,
                total: (total > 0).then_some(total as u64),
                state: DownloadState::Asking,
            });
            shared.notify();
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: a COM call on the thread that owns the web view.
    unsafe {
        let _ = webview4.add_DownloadStarting(&handler, &mut token);
    }
}

fn watch_download_progress(
    operation: &ICoreWebView2DownloadOperation,
    shared: Arc<Shared>,
    pending: Rc<RefCell<HashMap<DownloadId, PendingDownload>>>,
    id: DownloadId,
) -> windows_core::Result<()> {
    let progress = shared.clone();
    let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
        let Some(op) = op else { return Ok(()) };
        let mut received = 0i64;
        // SAFETY: reading the operation's counter on its own thread.
        unsafe { op.BytesReceived(&mut received)? };
        progress.update_download(id, |d| {
            if matches!(d.state, DownloadState::Saving { .. }) {
                d.state = DownloadState::Saving { received: received.max(0) as u64 };
            }
        });
        Ok(())
    }));
    let state = StateChangedEventHandler::create(Box::new(move |op, _| {
        let Some(op) = op else { return Ok(()) };
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        // SAFETY: reading the operation's state on its own thread.
        unsafe { op.State(&mut state)? };
        let result = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            let mut path = PWSTR::null();
            // SAFETY: as above; `take_pwstr` frees the string.
            unsafe { op.ResultFilePath(&mut path)? };
            Some(DownloadState::Done(PathBuf::from(take_pwstr(path))))
        } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
            // SAFETY: as above.
            unsafe { op.InterruptReason(&mut reason)? };
            Some(if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                DownloadState::Cancelled
            } else {
                DownloadState::Failed(format!("The download stopped (reason {}).", reason.0))
            })
        } else {
            None
        };
        if let Some(result) = result {
            pending.borrow_mut().remove(&id);
            shared.update_download(id, |d| d.state = result);
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: COM calls on the thread that owns the web view.
    unsafe {
        operation.add_BytesReceivedChanged(&bytes, &mut token)?;
        operation.add_StateChanged(&state, &mut token)?;
    }
    Ok(())
}

/// Collects the tab's requests over DevTools for `browser_network`.
fn watch_network(webview: &ICoreWebView2, tx: Sender<Command>, id: TabId) {
    let (ignore, _) = mpsc::channel();
    call_cdp(webview, "Network.enable", "{}", ignore);
    for event in NETWORK_EVENTS {
        let tx = tx.clone();
        let handler =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut json = PWSTR::null();
                // SAFETY: reading the event's JSON; `take_pwstr` frees it.
                unsafe { args.ParameterObjectAsJson(&mut json)? };
                let _ = tx.send(Command::Event(id, TabEvent::Network(event, take_pwstr(json))));
                Ok(())
            }));
        // SAFETY: COM calls on the thread that owns the web view.
        unsafe {
            if let Ok(receiver) = webview.GetDevToolsProtocolEventReceiver(&HSTRING::from(event)) {
                let mut token = 0i64;
                let _ = receiver.add_DevToolsProtocolEventReceived(&handler, &mut token);
            }
        }
    }
}

/// Reports navigations that fail (offline, unknown host, refused…).
fn watch_failures(webview: &ICoreWebView2, tx: Sender<Command>, id: TabId) {
    let handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut ok = windows_core::BOOL::default();
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
        // SAFETY: reading the event's fields.
        unsafe {
            args.IsSuccess(&mut ok)?;
            args.WebErrorStatus(&mut status)?;
        }
        if !ok.as_bool() {
            let _ = tx.send(Command::Event(id, TabEvent::Failed(status.0)));
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: a COM call on the thread that owns the web view.
    unsafe {
        let _ = webview.add_NavigationCompleted(&handler, &mut token);
    }
}

/// Calls a DevTools method; the reply arrives on the browser thread's loop.
fn call_cdp(
    webview: &ICoreWebView2,
    method: &str,
    params: &str,
    reply: Sender<Result<String, String>>,
) {
    let failed = reply.clone();
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
            let _ = reply.send(result.map(|()| json).map_err(|e| e.message().to_string()));
            Ok(())
        }));
    // SAFETY: a COM call on the thread that owns the web view.
    let called = unsafe {
        webview.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params), &handler)
    };
    if let Err(err) = called {
        let _ = failed.send(Err(err.message().to_string()));
    }
}

/// Collects `console.*` calls and uncaught exceptions over DevTools, without
/// adding anything the page could see.
fn watch_console(webview: &ICoreWebView2, tx: Sender<Command>, id: TabId) {
    let (ignore, _) = mpsc::channel();
    call_cdp(webview, "Runtime.enable", "{}", ignore);
    for event in ["Runtime.consoleAPICalled", "Runtime.exceptionThrown"] {
        let tx = tx.clone();
        let exception = event == "Runtime.exceptionThrown";
        let handler =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut json = PWSTR::null();
                // SAFETY: reading the event's JSON; `take_pwstr` frees it.
                unsafe { args.ParameterObjectAsJson(&mut json)? };
                let json = take_pwstr(json);
                if let Some(entry) = console_entry(&json, exception) {
                    let _ = tx.send(Command::Event(id, TabEvent::Console(entry)));
                }
                Ok(())
            }));
        // SAFETY: COM calls on the thread that owns the web view.
        unsafe {
            if let Ok(receiver) = webview.GetDevToolsProtocolEventReceiver(&HSTRING::from(event)) {
                let mut token = 0i64;
                let _ = receiver.add_DevToolsProtocolEventReceived(&handler, &mut token);
            }
        }
    }
}

/// One console line from a `Runtime.consoleAPICalled` or
/// `Runtime.exceptionThrown` event.
pub(crate) fn console_entry(json: &str, exception: bool) -> Option<ConsoleEntry> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    if exception {
        let details = value.get("exceptionDetails")?;
        let text = details
            .pointer("/exception/description")
            .and_then(|d| d.as_str())
            .or_else(|| details.get("text").and_then(|t| t.as_str()))
            .unwrap_or("Uncaught exception");
        return Some(ConsoleEntry { level: "exception".into(), text: text.to_string() });
    }
    let level = value.get("type").and_then(|t| t.as_str()).unwrap_or("log").to_string();
    let parts: Vec<String> = value
        .get("args")
        .and_then(|a| a.as_array())
        .map(|args| {
            args.iter()
                .map(|arg| match arg.get("value") {
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => arg
                        .get("description")
                        .and_then(|d| d.as_str())
                        .or_else(|| arg.get("type").and_then(|t| t.as_str()))
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    let text: String = parts.join(" ").chars().take(2000).collect();
    Some(ConsoleEntry { level, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_events_become_lines() {
        let log = r#"{"type":"warning","args":[{"type":"string","value":"careful"},{"type":"number","value":3},{"type":"object","description":"Object"}]}"#;
        assert_eq!(
            console_entry(log, false),
            Some(ConsoleEntry { level: "warning".into(), text: "careful 3 Object".into() })
        );
        let thrown = r#"{"exceptionDetails":{"text":"Uncaught","exception":{"description":"TypeError: x is undefined"}}}"#;
        assert_eq!(
            console_entry(thrown, true),
            Some(ConsoleEntry {
                level: "exception".into(),
                text: "TypeError: x is undefined".into()
            })
        );
        assert_eq!(console_entry("not json", false), None);
    }

    /// A window beyond the screen to hold the tabs, with its own message loop.
    fn window() -> isize {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, WINDOW_EX_STYLE, WS_POPUP, WS_VISIBLE,
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: a plain window of a system class, pumped on this thread.
            unsafe {
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    windows::core::w!("STATIC"),
                    windows::core::w!("Bhippi browser test"),
                    WS_POPUP | WS_VISIBLE,
                    -4000,
                    -4000,
                    900,
                    700,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let _ = tx.send(hwnd.0 as isize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    DispatchMessageW(&msg);
                }
            }
        });
        rx.recv().unwrap()
    }

    /// A tab that was never shown has an ordinary page's size, paints while
    /// an agent acts on it, and answers the mouse and the wheel.
    #[test]
    #[ignore = "needs a real WebView2"]
    fn a_tab_never_shown_works_like_one_on_screen() {
        let profile = std::env::temp_dir().join(format!("bhippi-tab-{}", std::process::id()));
        let host = crate::BrowserHost::start(profile, window()).unwrap();
        let page = "<title>t</title><body style='margin:0;height:5000px'>\
            <div onmouseover='window.over=1' style='height:300px'>menu</div>";
        let tab = host.open_tab(Some(&crate::data_url(page)), crate::TabOwner::User).unwrap();
        assert!(host.wait_loaded(tab, 0, Duration::from_secs(30)));
        let eval = |script: &str| host.eval(tab, script, Duration::from_secs(10)).unwrap();
        assert_eq!(eval("innerWidth"), "1280");
        assert_eq!(eval("innerHeight"), "800");
        let _activity = host.begin_activity(tab, crate::BrowserAction::Click).unwrap();
        let mouse = |params: serde_json::Value| {
            host.cdp(tab, "Input.dispatchMouseEvent", &params, Duration::from_secs(5)).unwrap();
        };
        mouse(serde_json::json!({ "type": "mouseMoved", "x": 50, "y": 50 }));
        assert_eq!(eval("window.over"), "1");
        mouse(serde_json::json!({
            "type": "mouseWheel", "x": 50, "y": 50, "deltaX": 0, "deltaY": 600
        }));
        std::thread::sleep(Duration::from_millis(600));
        assert_ne!(eval("scrollY"), "0");
        host.shutdown();
    }
}
