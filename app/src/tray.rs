//! Bhippi in the notification area (the system tray, by the clock).
//!
//! The icon lives on its own thread with a small hidden window that
//! receives the icon's clicks, so nothing here ever blocks GPUI's UI
//! thread: clicks and menu picks go back over a channel ([`TrayEvent`]),
//! and the UI asks for changes (tooltip, badge, the one-time hint) by
//! posting messages to that window. Windows belonging to the UI thread are
//! only touched with `ShowWindowAsync`, which never waits for it.
//!
//! - The close button hides Bhippi to the icon (Settings › General › Keep
//!   running when closed). Minimising leaves it on the taskbar, shown as
//!   open, unless Minimize to the notification area is turned on. Hiding
//!   only happens while the icon is really there.
//! - Left click or double click shows Bhippi; right click opens a menu.
//! - A chat that needs you puts a dot on the icon and its name in the tooltip.
//! - When Explorer restarts (`TaskbarCreated`), the icon is added again; on
//!   quit it is removed, so no ghost icon stays behind.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use bhippi_protocol::{Chat, ChatStatus};

pub const TITLE: &str = "Bhippi OS";
/// The balloon shown the first time Bhippi hides itself.
pub const HINT: &str = "Bhippi is still running in the notification area.";

/// What the icon asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Show and focus the window.
    Open,
    NewChat,
    Orchestrator,
    MissionControl,
    Settings,
    /// Really quit.
    Quit,
    /// Minimising hid the window.
    Hidden,
    /// The icon could not be added: nothing may stay hidden.
    Failed,
}

/// The right-click menu, top to bottom; `None` is a separator. (There is
/// no "pause all agents" action in the app yet, so the menu has none.)
pub const MENU: &[Option<(u32, &str, TrayEvent)>] = &[
    Some((1, "Open Bhippi", TrayEvent::Open)),
    Some((2, "New chat", TrayEvent::NewChat)),
    Some((3, "Orchestrator (double-tap Ctrl)", TrayEvent::Orchestrator)),
    Some((4, "Mission Control", TrayEvent::MissionControl)),
    Some((5, "Settings", TrayEvent::Settings)),
    None,
    Some((9, "Quit Bhippi", TrayEvent::Quit)),
];

/// What a picked menu item does.
pub fn menu_event(id: u32) -> Option<TrayEvent> {
    MENU.iter().flatten().find(|(item, _, _)| *item == id).map(|(_, _, event)| *event)
}

/// What a click on the icon does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Open,
    Menu,
}

/// `NOTIFYICON_VERSION_4` events (the low word of the callback's lParam).
const NIN_SELECT: u32 = 0x400;
const NIN_KEYSELECT: u32 = 0x401;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_CONTEXTMENU: u32 = 0x7B;

/// Left click (`NIN_SELECT`), Enter/Space on the focused icon and double
/// click show Bhippi; right click and Shift+F10 open the menu.
pub fn click_action(event: u32) -> Option<Click> {
    match event {
        NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONDBLCLK => Some(Click::Open),
        WM_CONTEXTMENU => Some(Click::Menu),
        _ => None,
    }
}

/// What the icon says about the chats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayStatus {
    /// Chats running or queued.
    pub working: usize,
    /// Chats waiting on the user (an approval or a question), by name.
    pub needs_you: Vec<String>,
}

impl TrayStatus {
    /// The dot on the icon.
    pub fn badge(&self) -> bool {
        !self.needs_you.is_empty()
    }
}

/// Counts the chats (archived ones left out).
pub fn status_of(chats: &[Chat]) -> TrayStatus {
    let mut status = TrayStatus::default();
    for chat in chats.iter().filter(|c| !c.archived) {
        match chat.status {
            ChatStatus::Running | ChatStatus::Queued => status.working += 1,
            ChatStatus::Waiting => status.needs_you.push(chat.display_name().to_string()),
            _ => {}
        }
    }
    status
}

/// The most the tooltip may hold (`szTip` is 128 UTF-16 units with the NUL).
pub const TIP_MAX: usize = 127;

/// "Bhippi OS", then who needs you and how many chats are working.
pub fn tooltip(status: &TrayStatus) -> String {
    let mut text = TITLE.to_string();
    if let Some((first, rest)) = status.needs_you.split_first() {
        text.push_str("\nNeeds you: ");
        text.push_str(first);
        if let Some(second) = rest.first() {
            text.push_str(", ");
            text.push_str(second);
        }
        if rest.len() > 1 {
            text.push_str(&format!(" +{}", rest.len() - 1));
        }
    }
    if status.working > 0 {
        let s = if status.working == 1 { "" } else { "s" };
        text.push_str(&format!("\n{} chat{s} working", status.working));
    }
    clip_utf16(&text, TIP_MAX)
}

/// `text` cut to at most `max` UTF-16 units, ending with "…" when cut.
fn clip_utf16(text: &str, max: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        if used + c.len_utf16() > max - 1 {
            break;
        }
        used += c.len_utf16();
        out.push(c);
    }
    out.push('…');
    out
}

/// The "needs you" dot's colour (BGR order is handled when painting).
const DOT_RGB: (u8, u8, u8) = (0xF5, 0xA5, 0x24);

/// Paints the "needs you" dot into the bottom-right corner of a square
/// `size`×`size` icon (BGRA rows, straight alpha), with a thin clear ring
/// round it so it reads on any icon.
pub fn paint_badge(bgra: &mut [u8], size: usize) {
    if size == 0 || bgra.len() < size * size * 4 {
        return;
    }
    let s = size as f32;
    let r = s * 0.24;
    let ring = (s * 0.07).max(1.);
    let centre = s - r - 0.25;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - centre;
            let dy = y as f32 + 0.5 - centre;
            let d = (dx * dx + dy * dy).sqrt();
            let i = (y * size + x) * 4;
            // The clear ring: fades the icon out just outside the dot.
            let cut = (r + ring + 0.5 - d).clamp(0., 1.);
            if cut > 0. {
                let a = f32::from(bgra[i + 3]) * (1. - cut);
                bgra[i + 3] = a.round() as u8;
            }
            // The dot, anti-aliased at its edge, over what is left.
            let cover = (r + 0.5 - d).clamp(0., 1.);
            if cover > 0. {
                let below = f32::from(bgra[i + 3]) / 255.;
                let out_a = cover + below * (1. - cover);
                let mix = |dot: u8, old: u8| {
                    let v = (f32::from(dot) * cover + f32::from(old) * below * (1. - cover))
                        / out_a.max(f32::EPSILON);
                    v.round().clamp(0., 255.) as u8
                };
                bgra[i] = mix(DOT_RGB.2, bgra[i]);
                bgra[i + 1] = mix(DOT_RGB.1, bgra[i + 1]);
                bgra[i + 2] = mix(DOT_RGB.0, bgra[i + 2]);
                bgra[i + 3] = (out_a * 255.).round() as u8;
            }
        }
    }
}

// ---------------------------------------------------------------- shared state

/// The icon's hidden window (0 while there is none).
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// Bhippi's app window.
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
/// The icon is in the notification area right now.
static ADDED: AtomicBool = AtomicBool::new(false);
/// Settings › General, mirrored here for the icon's thread.
static MINIMIZE: AtomicBool = AtomicBool::new(false);
static CLOSE: AtomicBool = AtomicBool::new(true);
/// The app window has been on screen (a `--background` start has not yet).
static SHOWN: AtomicBool = AtomicBool::new(true);

/// The tooltip and badge last asked for.
static WANTED: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// Minimise and close hide to the icon (Settings › General).
pub fn set_behaviour(minimize: bool, close: bool) {
    MINIMIZE.store(minimize, Ordering::SeqCst);
    CLOSE.store(close, Ordering::SeqCst);
}

/// The close button should hide the window rather than quit: the setting
/// is on and the icon is there to bring it back.
pub fn close_hides() -> bool {
    CLOSE.load(Ordering::SeqCst) && ADDED.load(Ordering::SeqCst)
}

/// Whether the app window has been shown since this launch.
pub fn was_shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

pub fn mark_shown() {
    SHOWN.store(true, Ordering::SeqCst);
}

/// Shows `status` on the icon (only posts when it changed).
pub fn set_status(status: &TrayStatus) {
    let wanted = (tooltip(status), status.badge());
    let mut last = WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if last.as_ref() == Some(&wanted) {
        return;
    }
    *last = Some(wanted);
    drop(last);
    win::post(win::WM_REFRESH);
}

/// The one-time "still running" balloon.
pub fn show_hint() {
    win::post(win::WM_BALLOON);
}

/// Hides the app window (it stays alive; the icon brings it back).
pub fn hide_main() {
    win::show_async(MAIN_HWND.load(Ordering::SeqCst), false);
}

/// Asks the app window to close as its close button does (hide or quit).
/// False when there is no app window known.
pub fn close_main() -> bool {
    win::close(MAIN_HWND.load(Ordering::SeqCst))
}

/// Starts the icon for the app window `main_hwnd`. `shown` is false for a
/// `--background` start. Events arrive on the receiver; `None` when the
/// icon's thread could not start.
pub fn start(main_hwnd: isize, shown: bool) -> Option<async_channel::Receiver<TrayEvent>> {
    MAIN_HWND.store(main_hwnd, Ordering::SeqCst);
    SHOWN.store(shown, Ordering::SeqCst);
    win::start()
}

/// Removes the icon and ends its thread (on quit). Safe to call twice.
pub fn remove() {
    win::remove();
}

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::sync::atomic::Ordering;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, GetDIBits, HGDIOBJ, ReleaseDC,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD,
        NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
        NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CS_HREDRAW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
        DestroyMenu, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_MINIMIZESTART, GetCursorPos,
        GetMessageW, HICON, ICONINFO, IMAGE_ICON, IsWindow, KillTimer, LR_DEFAULTCOLOR, LoadImageW,
        MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_SHOW, SetForegroundWindow,
        SetMenuDefaultItem, SetTimer, ShowWindowAsync, TPM_BOTTOMALIGN, TPM_NONOTIFY,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINEVENT_OUTOFCONTEXT,
        WM_APP, WM_CLOSE, WM_DESTROY, WM_NULL, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    use super::{ADDED, MAIN_HWND, MENU, MINIMIZE, TRAY_HWND, TrayEvent, WANTED};

    /// The icon's own messages.
    const WM_CALLBACK: u32 = WM_APP + 1;
    pub const WM_REFRESH: u32 = WM_APP + 2;
    pub const WM_BALLOON: u32 = WM_APP + 3;
    /// Bhippi has a single icon.
    const ICON_ID: u32 = 1;
    /// Retries adding the icon (Explorer not up yet at sign-in).
    const RETRY_TIMER: usize = 1;
    const RETRY_MS: u32 = 2_000;
    const RETRIES: u32 = 15;

    struct State {
        tx: async_channel::Sender<TrayEvent>,
        icon: HICON,
        badge: Option<HICON>,
        large: Option<HICON>,
        taskbar_created: u32,
        retries: u32,
        hook: HWINEVENTHOOK,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    pub fn post(message: u32) {
        let hwnd = TRAY_HWND.load(Ordering::SeqCst);
        if hwnd != 0 {
            // SAFETY: posting to our own window; a stale handle just fails.
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn show_async(hwnd: isize, show: bool) {
        if hwnd == 0 {
            return;
        }
        // SAFETY: ShowWindowAsync posts to the window's thread; never waits.
        unsafe {
            let _ = ShowWindowAsync(HWND(hwnd as _), if show { SW_SHOW } else { SW_HIDE });
        }
    }

    pub fn close(hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        // SAFETY: a plain posted WM_CLOSE, handled by GPUI's window procedure.
        unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() }
    }

    pub fn start() -> Option<async_channel::Receiver<TrayEvent>> {
        if TRAY_HWND.load(Ordering::SeqCst) != 0 {
            return None;
        }
        let (tx, rx) = async_channel::unbounded();
        std::thread::Builder::new().name("tray".into()).spawn(move || run(tx)).ok()?;
        Some(rx)
    }

    pub fn remove() {
        let hwnd = TRAY_HWND.swap(0, Ordering::SeqCst);
        ADDED.store(false, Ordering::SeqCst);
        if hwnd == 0 {
            return;
        }
        // Deleted from here at once (any thread may), so it is gone even if
        // the process ends before the icon's thread runs again.
        let data = base_data(HWND(hwnd as _), NOTIFY_ICON_DATA_FLAGS(0));
        // SAFETY: plain shell and window calls with valid structs.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = PostMessageW(Some(HWND(hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn base_data(hwnd: HWND, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: flags,
            ..Default::default()
        }
    }

    fn copy_wide(dst: &mut [u16], text: &str) {
        let mut n = 0;
        for unit in text.encode_utf16().take(dst.len() - 1) {
            dst[n] = unit;
            n += 1;
        }
        dst[n] = 0;
    }

    fn module() -> Option<HINSTANCE> {
        // SAFETY: the handle of this exe; never freed.
        unsafe { GetModuleHandleW(None) }.ok().map(|m| HINSTANCE(m.0))
    }

    /// The exe's icon (resource 1) at `metric`'s size for the system DPI.
    fn load_icon(
        metric: windows::Win32::UI::WindowsAndMessaging::SYSTEM_METRICS_INDEX,
    ) -> Option<(HICON, i32)> {
        // SAFETY: plain Win32 calls; the icon is destroyed by the caller.
        unsafe {
            let size = GetSystemMetricsForDpi(metric, GetDpiForSystem()).max(16);
            let handle = LoadImageW(
                module(),
                // MAKEINTRESOURCE(1): the exe icon, resource 1.
                PCWSTR(std::ptr::without_provenance(1)),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
            .ok()?;
            Some((HICON(handle.0), size))
        }
    }

    /// `base` with the "needs you" dot painted on.
    fn badge_icon(base: HICON, size: i32) -> Option<HICON> {
        let n = usize::try_from(size).ok()?;
        // SAFETY: GDI calls on bitmaps made and deleted here.
        unsafe {
            let mut info = ICONINFO::default();
            windows::Win32::UI::WindowsAndMessaging::GetIconInfo(base, &mut info).ok()?;
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; n * n * 4];
            let dc = GetDC(None);
            let lines = GetDIBits(
                dc,
                info.hbmColor,
                0,
                size as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, dc);
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
            if lines == 0 {
                return None;
            }
            // An icon without alpha: treat every pixel as opaque.
            if pixels.chunks(4).all(|p| p[3] == 0) {
                pixels.chunks_mut(4).for_each(|p| p[3] = 255);
            }
            super::paint_badge(&mut pixels, n);

            let mut bits = std::ptr::null_mut();
            let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
            let stride = n.div_ceil(16) * 2;
            let zeros = vec![0u8; stride * n];
            let mask = CreateBitmap(size, size, 1, 1, Some(zeros.as_ptr().cast()));
            let made = windows::Win32::UI::WindowsAndMessaging::CreateIconIndirect(&ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(HGDIOBJ(color.0));
            let _ = DeleteObject(HGDIOBJ(mask.0));
            made.ok()
        }
    }

    fn run(tx: async_channel::Sender<TrayEvent>) {
        let fail = |tx: &async_channel::Sender<TrayEvent>, why: &str| {
            crate::diagnostics::log(&format!("the notification-area icon could not start: {why}"));
            let _ = tx.send_blocking(TrayEvent::Failed);
        };
        let Some(instance) = module() else { return fail(&tx, "no module handle") };
        let Some((icon, size)) = load_icon(SM_CXSMICON) else {
            return fail(&tx, "the icon resource did not load");
        };
        let class = w!("BhippiTrayWindow");
        // SAFETY: a window class and window owned by this thread.
        let hwnd = unsafe {
            let wc = WNDCLASSW {
                style: CS_HREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            // A real (never shown) top-level window, not a message-only one:
            // only top-level windows hear Explorer's `TaskbarCreated`.
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                &HSTRING::from(super::TITLE),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        };
        let Ok(hwnd) = hwnd else {
            // SAFETY: the icon loaded above.
            unsafe {
                let _ = DestroyIcon(icon);
            }
            return fail(&tx, "no window");
        };
        // SAFETY: plain Win32 calls.
        let (taskbar_created, hook) = unsafe {
            (
                RegisterWindowMessageW(w!("TaskbarCreated")),
                SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZESTART,
                    None,
                    Some(on_win_event),
                    GetCurrentProcessId(),
                    0,
                    WINEVENT_OUTOFCONTEXT,
                ),
            )
        };
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                tx,
                icon,
                badge: badge_icon(icon, size),
                large: load_icon(SM_CXICON).map(|(i, _)| i),
                taskbar_created,
                retries: 0,
                hook,
            });
        });
        TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        if !add(hwnd) {
            // SAFETY: a timer on our own window.
            unsafe { SetTimer(Some(hwnd), RETRY_TIMER, RETRY_MS, None) };
        }

        let mut msg = MSG::default();
        // SAFETY: the standard message loop of this thread.
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().take() {
                // SAFETY: handles made by this thread.
                unsafe {
                    if !state.hook.is_invalid() {
                        let _ = UnhookWinEvent(state.hook);
                    }
                    let _ = DestroyIcon(state.icon);
                    if let Some(i) = state.badge {
                        let _ = DestroyIcon(i);
                    }
                    if let Some(i) = state.large {
                        let _ = DestroyIcon(i);
                    }
                }
            }
        });
    }

    /// The icon, tooltip and badge as last asked for.
    fn current(hwnd: HWND, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        let mut data = base_data(hwnd, flags);
        let (tip, badge) = WANTED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| (super::TITLE.to_string(), false));
        copy_wide(&mut data.szTip, &tip);
        data.uCallbackMessage = WM_CALLBACK;
        STATE.with(|s| {
            if let Some(state) = s.borrow().as_ref() {
                data.hIcon = if badge { state.badge.unwrap_or(state.icon) } else { state.icon };
            }
        });
        data
    }

    /// Puts the icon in the notification area. False when Explorer refused.
    fn add(hwnd: HWND) -> bool {
        let mut data = current(hwnd, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
        // SAFETY: valid structs for the shell.
        let added = unsafe {
            Shell_NotifyIconW(NIM_ADD, &data).as_bool()
                // Already there (Explorer kept it): update it instead.
                || Shell_NotifyIconW(NIM_MODIFY, &data).as_bool()
        };
        if added {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            // SAFETY: as above.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
        }
        ADDED.store(added, Ordering::SeqCst);
        added
    }

    fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) {
        // SAFETY: a valid struct for the shell.
        unsafe {
            let _ = Shell_NotifyIconW(message, data);
        }
    }

    fn send(event: TrayEvent) {
        STATE.with(|s| {
            if let Some(state) = s.borrow().as_ref() {
                let _ = state.tx.try_send(event);
            }
        });
    }

    /// Right click: the menu, at the click (or the cursor).
    fn show_menu(hwnd: HWND, wparam: WPARAM) {
        // SAFETY: a menu made, tracked and destroyed here, on our own window.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            for item in MENU {
                match item {
                    Some((id, label, _)) => {
                        let _ = AppendMenuW(menu, MF_STRING, *id as usize, &HSTRING::from(*label));
                    }
                    None => {
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    }
                }
            }
            let _ = SetMenuDefaultItem(menu, 1, 0);
            // Version 4 puts the anchor in wParam; fall back to the cursor.
            let mut at = POINT {
                x: i32::from((wparam.0 & 0xFFFF) as i16),
                y: i32::from(((wparam.0 >> 16) & 0xFFFF) as i16),
            };
            if at.x == 0 && at.y == 0 {
                let _ = GetCursorPos(&mut at);
            }
            // The menu closes when clicked away from only if our window is
            // in front (the documented TrackPopupMenu quirk).
            let _ = SetForegroundWindow(hwnd);
            let picked = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                at.x,
                at.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            if let Some(event) = u32::try_from(picked.0).ok().and_then(super::menu_event) {
                send(event);
            }
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CALLBACK => {
                let event = (lparam.0 as u32) & 0xFFFF;
                match super::click_action(event) {
                    Some(super::Click::Open) => send(TrayEvent::Open),
                    Some(super::Click::Menu) => show_menu(hwnd, wparam),
                    None => {}
                }
                LRESULT(0)
            }
            WM_REFRESH => {
                if ADDED.load(Ordering::SeqCst) {
                    notify(NIM_MODIFY, &current(hwnd, NIF_ICON | NIF_TIP | NIF_SHOWTIP));
                }
                LRESULT(0)
            }
            WM_BALLOON => {
                if ADDED.load(Ordering::SeqCst) {
                    let mut data = base_data(hwnd, NIF_INFO);
                    copy_wide(&mut data.szInfoTitle, super::TITLE);
                    copy_wide(&mut data.szInfo, super::HINT);
                    STATE.with(|s| {
                        if let Some(large) = s.borrow().as_ref().and_then(|s| s.large) {
                            data.hBalloonIcon = large;
                            data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
                        } else {
                            data.dwInfoFlags = NIIF_USER;
                        }
                    });
                    notify(NIM_MODIFY, &data);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == RETRY_TIMER => {
                let tries = STATE.with(|s| {
                    s.borrow_mut().as_mut().map_or(RETRIES, |s| {
                        s.retries += 1;
                        s.retries
                    })
                });
                if add(hwnd) || tries >= RETRIES {
                    // SAFETY: our own timer.
                    unsafe {
                        let _ = KillTimer(Some(hwnd), RETRY_TIMER);
                    }
                    if !ADDED.load(Ordering::SeqCst) {
                        crate::diagnostics::log("the notification area refused Bhippi's icon");
                        send(TrayEvent::Failed);
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: our own window, on its own thread.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                if ADDED.swap(false, Ordering::SeqCst) {
                    notify(NIM_DELETE, &base_data(hwnd, NOTIFY_ICON_DATA_FLAGS(0)));
                }
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => {
                let created = STATE.with(|s| s.borrow().as_ref().map(|s| s.taskbar_created));
                if created.is_some_and(|m| m != 0 && m == msg) {
                    // Explorer restarted: the icon is gone; add it again
                    // (unless Bhippi is quitting).
                    if TRAY_HWND.load(Ordering::SeqCst) == hwnd.0 as isize {
                        add(hwnd);
                    }
                    return LRESULT(0);
                }
                // SAFETY: default handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    /// Whether DWM has the window cloaked (the launch splash does this).
    fn is_cloaked(hwnd: HWND) -> bool {
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        let mut cloaked: u32 = 0;
        // SAFETY: reads one u32 attribute of a window into a local.
        let ok = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                std::ptr::from_mut(&mut cloaked).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        ok.is_ok() && cloaked != 0
    }

    /// Minimising the app window hides it to the icon.
    unsafe extern "system" fn on_win_event(
        _hook: HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        id_object: i32,
        _id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        // OBJID_WINDOW is 0: the window itself, not a part of it.
        if event != EVENT_SYSTEM_MINIMIZESTART || id_object != 0 {
            return;
        }
        let main = MAIN_HWND.load(Ordering::SeqCst);
        if main == 0 || hwnd.0 as isize != main {
            return;
        }
        if !MINIMIZE.load(Ordering::SeqCst) || !ADDED.load(Ordering::SeqCst) {
            return;
        }
        // While the window still waits, cloaked, behind the launch splash, a
        // minimise is part of the launch, not the user's: leave it alone.
        if is_cloaked(hwnd) {
            return;
        }
        // SAFETY: checks and hides (asynchronously) the app window.
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_HIDE);
            }
        }
        send(TrayEvent::Hidden);
    }
}

#[cfg(not(windows))]
mod win {
    pub const WM_REFRESH: u32 = 0;
    pub const WM_BALLOON: u32 = 0;
    pub fn post(_message: u32) {}
    pub fn show_async(_hwnd: isize, _show: bool) {}
    pub fn close(_hwnd: isize) -> bool {
        false
    }
    pub fn start() -> Option<async_channel::Receiver<super::TrayEvent>> {
        None
    }
    pub fn remove() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(name: &str, status: ChatStatus) -> Chat {
        use bhippi_protocol::{ChatOrigin, PermissionMode, WorkspaceMode};
        Chat {
            id: name.to_lowercase(),
            project_id: "p".into(),
            planet_name: name.into(),
            title: None,
            agent_id: "demo".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Auto,
            status,
            workspace: WorkspaceMode::Shared,
            branch: None,
            pinned: false,
            archived: false,
            created_at: 0,
            updated_at: 0,
            parent_chat_id: None,
            origin: ChatOrigin::default(),
        }
    }

    #[test]
    fn clicks_open_and_right_click_shows_the_menu() {
        assert_eq!(click_action(NIN_SELECT), Some(Click::Open));
        assert_eq!(click_action(NIN_KEYSELECT), Some(Click::Open));
        assert_eq!(click_action(WM_LBUTTONDBLCLK), Some(Click::Open));
        assert_eq!(click_action(WM_CONTEXTMENU), Some(Click::Menu));
        // Mouse moves, button downs and ups, balloon events: nothing.
        for other in [0x200, 0x201, 0x202, 0x204, 0x205, 0x402, 0x405] {
            assert_eq!(click_action(other), None, "{other:#x}");
        }
    }

    #[test]
    fn the_menu_maps_each_item_and_ends_with_quit() {
        assert_eq!(menu_event(1), Some(TrayEvent::Open));
        assert_eq!(menu_event(2), Some(TrayEvent::NewChat));
        assert_eq!(menu_event(3), Some(TrayEvent::Orchestrator));
        assert_eq!(menu_event(4), Some(TrayEvent::MissionControl));
        assert_eq!(menu_event(5), Some(TrayEvent::Settings));
        assert_eq!(menu_event(9), Some(TrayEvent::Quit));
        // Dismissed (0) or unknown: nothing.
        assert_eq!(menu_event(0), None);
        assert_eq!(menu_event(42), None);
        assert_eq!(MENU.last().copied().flatten().map(|(_, l, _)| l), Some("Quit Bhippi"));
        let mut ids: Vec<u32> = MENU.iter().flatten().map(|(id, _, _)| *id).collect();
        ids.dedup();
        assert_eq!(ids.len(), MENU.iter().flatten().count(), "menu ids are unique");
    }

    #[test]
    fn status_counts_working_and_waiting_chats() {
        let mut archived = chat("Pluto", ChatStatus::Waiting);
        archived.archived = true;
        let mut titled = chat("Venus", ChatStatus::Waiting);
        titled.title = Some("Fix login".into());
        let chats = [
            chat("Mercury", ChatStatus::Waiting),
            chat("Mars", ChatStatus::Running),
            chat("Earth", ChatStatus::Queued),
            chat("Saturn", ChatStatus::Done),
            chat("Jupiter", ChatStatus::Idle),
            titled,
            archived,
        ];
        let status = status_of(&chats);
        assert_eq!(status.working, 2);
        assert_eq!(status.needs_you, ["Mercury", "Fix login"]);
        assert!(status.badge());
        assert!(!status_of(&[chat("Mars", ChatStatus::Running)]).badge());
    }

    #[test]
    fn tooltip_says_who_needs_you_and_what_is_working() {
        let s = |working, needs: &[&str]| TrayStatus {
            working,
            needs_you: needs.iter().map(|n| n.to_string()).collect(),
        };
        assert_eq!(tooltip(&s(0, &[])), "Bhippi OS");
        assert_eq!(tooltip(&s(1, &[])), "Bhippi OS\n1 chat working");
        assert_eq!(tooltip(&s(2, &[])), "Bhippi OS\n2 chats working");
        assert_eq!(tooltip(&s(0, &["Mercury"])), "Bhippi OS\nNeeds you: Mercury");
        assert_eq!(
            tooltip(&s(3, &["Mercury", "Venus"])),
            "Bhippi OS\nNeeds you: Mercury, Venus\n3 chats working"
        );
        assert_eq!(
            tooltip(&s(0, &["Mercury", "Venus", "Mars", "Earth"])),
            "Bhippi OS\nNeeds you: Mercury, Venus +2"
        );
        let long = "x".repeat(300);
        let tip = tooltip(&s(1, &[&long]));
        assert!(tip.encode_utf16().count() <= TIP_MAX);
        assert!(tip.ends_with('…'));
    }

    #[test]
    fn the_badge_dot_sits_bottom_right() {
        for size in [16usize, 20, 24, 32] {
            let mut px = vec![0u8; size * size * 4];
            // An opaque grey icon.
            px.chunks_mut(4).for_each(|p| p.copy_from_slice(&[0x40, 0x40, 0x40, 0xFF]));
            paint_badge(&mut px, size);
            let at = |x: usize, y: usize| &px[(y * size + x) * 4..(y * size + x) * 4 + 4];
            let c = size - 1 - size / 5;
            assert_eq!(at(c, c), [DOT_RGB.2, DOT_RGB.1, DOT_RGB.0, 0xFF], "{size}");
            assert_eq!(at(1, 1), [0x40, 0x40, 0x40, 0xFF], "top left untouched at {size}");
        }
        // Too small a buffer: left alone rather than panicking.
        let mut tiny = vec![0u8; 8];
        paint_badge(&mut tiny, 16);
        assert_eq!(tiny, vec![0u8; 8]);
    }
}
