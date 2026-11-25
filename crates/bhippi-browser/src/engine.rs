//! The browser thread: owns every `wry::WebView`, runs a Win32 message loop,
//! and applies commands from [`crate::BrowserHost`].
//!
//! WebView2 needs a single-threaded COM apartment and a message pump on the
//! thread that created it. Keeping it off the GPUI thread matters: creating a
//! web view pumps messages while it waits, which would re-enter GPUI.
//! The tabs' windows are children of the app's window anyway (Windows allows
//! a child on another thread; the two threads then share input state).

use std::collections::HashMap;
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, mpsc};

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    NavigationCompletedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, IsChild, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetTimer, TranslateMessage, WM_APP,
};
use windows_core::{HSTRING, PWSTR};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::{Command, ConsoleEntry, PhysRect, Shared, TabEvent, TabId, check_url, lock};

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
                views: HashMap::new(),
                shown: None,
                last_size: None,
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
    views: HashMap<TabId, WebView>,
    shown: Option<(TabId, PhysRect)>,
    /// The size tabs were last shown at, for painting hidden tabs off screen.
    last_size: Option<(i32, i32)>,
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
            let mut msg = MSG::default();
            // SAFETY: the standard message loop.
            unsafe {
                if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Create { id, url } => self.create(id, &url),
            Command::Close(id) => {
                self.views.remove(&id);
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
            Command::Place(placement) => self.place(placement),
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

    fn create(&mut self, id: TabId, url: &str) {
        // Closed again before it got here.
        if !lock(&self.shared.table).tabs.iter().any(|t| t.id == id) {
            return;
        }
        let tx = self.tx.clone();
        let event = move |event: TabEvent| {
            let _ = tx.send(Command::Event(id, event));
        };
        let on_title = event.clone();
        let on_load = event.clone();
        let on_window = event.clone();
        let on_download = event.clone();
        let on_navigate = event.clone();
        let shared = self.shared.clone();

        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_url(url)
            .with_visible(false)
            .with_bounds(Rect {
                position: PhysicalPosition::new(0, 0).into(),
                size: PhysicalSize::new(1, 1).into(),
            })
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
            // Nothing is saved to disk without the user asking.
            .with_download_started_handler(move |url, _| {
                on_download(TabEvent::Download(url));
                false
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
                watch_failures(&view.webview(), self.tx.clone(), id);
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
            let (width, height) = self.last_size.unwrap_or((1280, 800));
            let _ = view.set_bounds(Rect {
                position: PhysicalPosition::new(-width - 64, -height - 64).into(),
                size: PhysicalSize::new(width, height).into(),
            });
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
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap_or_else(|_| Err("The page did not paint in time.".into()));
            let _ = reply.send(result);
            let _ = tx.send(Command::Event(id, TabEvent::Captured));
            wake(thread_id);
        });
    }

    fn place(&mut self, placement: Option<(TabId, PhysRect)>) {
        let previous = self.shown.map(|(id, _)| id);
        let next = placement.map(|(id, _)| id);
        if let Some(prev) = previous
            && Some(prev) != next
            && let Some(view) = self.views.get(&prev)
        {
            let _ = view.set_visible(false);
        }
        self.shown = placement;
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
            TabEvent::Download(url) => {
                let name = url.rsplit('/').next().unwrap_or(&url).to_string();
                let name: String = name.chars().take(60).collect();
                self.shared.update_tab(id, |t| {
                    t.notice = Some(format!(
                        "Download blocked: {name}. Bhippi does not save files from the web yet."
                    ))
                });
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
            TabEvent::Captured => {
                if self.shown.map(|(t, _)| t) != Some(id)
                    && let Some(view) = self.views.get(&id)
                {
                    let _ = view.set_visible(false);
                }
            }
        }
    }
}

impl Engine {
    /// Clears the profile's browsing data through any web view (they share
    /// one profile); with no tab open, a hidden blank one is made for it.
    fn clear_data(&mut self, reply: Sender<Result<(), String>>) {
        let result = match self.views.values().next() {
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
}
