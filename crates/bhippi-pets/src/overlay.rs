//! The pet on screen: two small layered windows on a thread of their own.
//!
//! - The pet window is exactly the sprite's size and moves with it. It is
//!   drawn with `UpdateLayeredWindow` from a per-pixel-alpha bitmap, so
//!   Windows hit-tests it by alpha: clicks on the pet's pixels reach it,
//!   clicks anywhere else go to the window below.
//! - The effects window covers the effects and bubbles only while there are
//!   some, and is click-through (`WS_EX_TRANSPARENT`).
//!
//! Both are hidden from screen captures, never take focus, and are owned by
//! Bhippi's window when the pet stays inside it (so they go behind other
//! apps with it); when it roams the whole screen they are topmost. Frames
//! are drawn only when something changed, at most 30 per second; nothing
//! is drawn while the pet is still, and it pauses while the screen is
//! locked or a full-screen app or game is in front.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, LASTINPUTINFO, ReleaseCapture, SetCapture,
};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GWLP_HWNDPARENT, GetClientRect, GetCursorPos,
    GetSystemMetrics, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_HAND, IsIconic, IsWindow,
    IsWindowVisible, LoadCursorW, MA_NOACTIVATE, MF_SEPARATOR, MF_STRING, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage,
    QS_ALLINPUT, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetCursor, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CLOSE, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NULL, WM_QUIT, WM_RBUTTONUP,
    WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::{BOOL, w};

use crate::engine::{ChatState, Engine, Reaction, Tuning};
use crate::physics::Vec2;
use crate::render::Canvas;
use crate::sprite::Pet;
use crate::surface::{Layout, Panel, Rect};
use crate::{PetEvent, PetSettings, Roam, pixel_scale};

/// What Bhippi tells the pet about itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppScene {
    /// Panels in physical pixels, relative to Bhippi's client area.
    pub panels: Vec<Panel>,
    pub chats: Vec<(String, ChatState)>,
}

enum Cmd {
    Pet(Arc<Pet>),
    Settings(PetSettings),
    Scene(AppScene),
    Typing,
    Say(String, f32),
    Bond(crate::Bond),
    Quit,
}

const WAKE: u32 = WM_APP + 7;

/// The running pet. Dropping it closes the windows.
pub struct Overlay {
    tx: Sender<Cmd>,
    hwnd: isize,
    events: async_channel::Receiver<PetEvent>,
}

impl Overlay {
    /// Shows `pet` over Bhippi's window `app_hwnd`.
    pub fn start(pet: Arc<Pet>, settings: PetSettings, app_hwnd: isize) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("bhippi-pet".into())
            .spawn(move || run(pet, settings, app_hwnd, rx, ev_tx, ready_tx))
            .map_err(|e| e.to_string())?;
        // Never hold Bhippi's UI thread for long: the pet only creates two
        // small windows before answering.
        let hwnd = match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(answer) => answer?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = tx.send(Cmd::Quit);
                return Err("the pet took too long to start".into());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("the pet thread ended".into());
            }
        };
        Ok(Self { tx, hwnd, events: ev_rx })
    }

    pub fn set_pet(&self, pet: Arc<Pet>) {
        self.send(Cmd::Pet(pet));
    }
    pub fn set_settings(&self, settings: PetSettings) {
        self.send(Cmd::Settings(settings));
    }
    pub fn set_scene(&self, scene: AppScene) {
        self.send(Cmd::Scene(scene));
    }
    /// The user typed in Bhippi.
    pub fn typing(&self) {
        self.send(Cmd::Typing);
    }
    /// What it learned about the user before (docs/pets-plan.md LP3).
    pub fn set_bond(&self, bond: crate::Bond) {
        self.send(Cmd::Bond(bond));
    }
    /// The pet says `text` in a bubble for `secs` (docs/pets-plan.md SP2).
    pub fn say(&self, text: impl Into<String>, secs: f32) {
        self.send(Cmd::Say(text.into(), secs));
    }
    /// What the pet's menu asked for.
    pub fn events(&self) -> async_channel::Receiver<PetEvent> {
        self.events.clone()
    }

    fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_ok() {
            // SAFETY: posting to the pet thread's own window (ignored once it is gone).
            let _ = unsafe { PostMessageW(Some(hwnd(self.hwnd)), WAKE, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.send(Cmd::Quit);
    }
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

/// A 32-bit premultiplied bitmap selected into a memory DC.
struct Bitmap {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: u32,
    h: u32,
}

impl Bitmap {
    fn new(w: u32, h: u32) -> Option<Self> {
        // SAFETY: a DIB section owned by this struct, freed in Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            Some(Self { dc, bmp, old, bits: bits.cast(), w, h })
        }
    }

    /// Copies `canvas` in and shows it as window `window`'s picture.
    fn present(&mut self, window: HWND, canvas: &Canvas) {
        let n = (self.w * self.h) as usize;
        // SAFETY: the DIB holds w*h pixels; the canvas has the same size.
        unsafe {
            std::ptr::copy_nonoverlapping(
                canvas.img.px.as_ptr(),
                self.bits,
                n.min(canvas.img.px.len()),
            );
            let pos = POINT { x: canvas.x, y: canvas.y };
            let size = SIZE { cx: self.w as i32, cy: self.h as i32 };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                window,
                None,
                Some(&pos),
                Some(&size),
                Some(self.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: undoes Bitmap::new.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

/// One layered window and what it last showed.
struct Layer {
    window: HWND,
    bitmap: Option<Bitmap>,
    canvas: Canvas,
    shown: bool,
}

impl Layer {
    fn draw(&mut self, area: (i32, i32, u32, u32), paint: impl FnOnce(&mut Canvas)) {
        let (x, y, w, h) = area;
        let (w, h) = (w.clamp(1, 8192), h.clamp(1, 8192));
        if self.canvas.img.w != w || self.canvas.img.h != h {
            self.canvas = Canvas::new(x, y, w, h);
        }
        if self.bitmap.as_ref().is_none_or(|b| b.w != w || b.h != h) {
            self.bitmap = Bitmap::new(w, h);
        }
        self.canvas.x = x;
        self.canvas.y = y;
        self.canvas.clear();
        paint(&mut self.canvas);
        if let Some(b) = &mut self.bitmap {
            b.present(self.window, &self.canvas);
        }
        self.show(true);
    }

    fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(self.window, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
            if !on {
                self.bitmap = None;
            }
        }
    }
}

/// The pointer on the pet.
#[derive(Default)]
struct Press {
    at: Option<Vec2>,
    dragging: bool,
}

struct Runtime {
    engine: Engine,
    settings: PetSettings,
    app: HWND,
    pet_layer: Layer,
    fx_layer: Layer,
    scene: AppScene,
    press: Press,
    events: async_channel::Sender<PetEvent>,
    quit: bool,
    paused: bool,
    monitors: Vec<(Rect, Rect)>,
    monitors_at: Option<Instant>,
}

thread_local! {
    static RT: std::cell::RefCell<Option<Runtime>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` on the runtime unless it is already in use (re-entrant messages).
fn with_rt<T>(f: impl FnOnce(&mut Runtime) -> T) -> Option<T> {
    RT.with(|rt| rt.try_borrow_mut().ok().and_then(|mut rt| rt.as_mut().map(f)))
}

fn create_window(class: windows::core::PCWSTR, ex: u32) -> Result<HWND, String> {
    // SAFETY: plain window creation on this thread.
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.message())?;
        let window = CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ex),
            class,
            w!("Bhippi pet"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| e.message())?;
        // Keep it out of screenshots and recordings.
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        Ok(window)
    }
}

fn run(
    pet: Arc<Pet>,
    settings: PetSettings,
    app: isize,
    rx: Receiver<Cmd>,
    events: async_channel::Sender<PetEvent>,
    ready: Sender<Result<isize, String>>,
) {
    // SAFETY: this thread's DPI mode, its window class and windows.
    let (pet_window, fx_window) = unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = match GetModuleHandleW(None) {
            Ok(m) => m,
            Err(e) => {
                let _ = ready.send(Err(e.message()));
                return;
            }
        };
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("BhippiPet"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let pet_window = match create_window(w!("BhippiPet"), 0) {
            Ok(w) => w,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        let fx_window = match create_window(w!("BhippiPet"), WS_EX_TRANSPARENT.0) {
            Ok(w) => w,
            Err(e) => {
                let _ = DestroyWindow(pet_window);
                let _ = ready.send(Err(e));
                return;
            }
        };
        (pet_window, fx_window)
    };
    let app = hwnd(app);
    let tuning = Tuning {
        scale: pixel_scale(dpi_scale(app), settings.size_pct),
        personality: settings.personality.unwrap_or(pet.manifest.personality),
        reacts: settings.reacts,
    };
    let seed = Instant::now().elapsed().as_nanos() as u64 ^ (pet_window.0 as u64) ^ 0x5EED;
    let runtime = Runtime {
        engine: Engine::new(pet, tuning, seed),
        settings,
        app,
        pet_layer: Layer {
            window: pet_window,
            bitmap: None,
            canvas: Canvas::new(0, 0, 1, 1),
            shown: false,
        },
        fx_layer: Layer {
            window: fx_window,
            bitmap: None,
            canvas: Canvas::new(0, 0, 1, 1),
            shown: false,
        },
        scene: AppScene::default(),
        press: Press::default(),
        events,
        quit: false,
        paused: false,
        monitors: Vec::new(),
        monitors_at: None,
    };
    RT.with(|rt| *rt.borrow_mut() = Some(runtime));
    // Answer before attaching to Bhippi's window: making it the owner (and
    // reordering against it) sends messages to Bhippi's UI thread, which is
    // waiting for this answer, so doing it first deadlocked both.
    let _ = ready.send(Ok(pet_window.0 as isize));
    with_rt(|rt| rt.apply_mode());

    let mut last = Instant::now();
    let mut last_env = Instant::now() - Duration::from_secs(10);
    let mut last_pause_check = Instant::now() - Duration::from_secs(10);
    // BHIPPI_PET_DEBUG=1 logs what the pet does four times a second.
    let debug = std::env::var_os("BHIPPI_PET_DEBUG").is_some_and(|v| v != "0");
    let mut last_debug = Instant::now();
    loop {
        // SAFETY: the standard message pump for this thread's windows.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    RT.with(|rt| rt.borrow_mut().take());
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let wait = with_rt(|rt| {
            loop {
                match rx.try_recv() {
                    Ok(cmd) => rt.command(cmd),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        rt.quit = true;
                        break;
                    }
                }
            }
            if rt.quit || !unsafe { IsWindow(Some(rt.app)) }.as_bool() {
                if let Some(bond) = rt.engine.take_bond() {
                    let _ = rt.events.try_send(PetEvent::Bond(bond));
                }
                return None;
            }
            let now = Instant::now();
            if now.duration_since(last_pause_check) > Duration::from_millis(1000) {
                last_pause_check = now;
                rt.paused = rt.should_pause();
                if !rt.paused {
                    rt.keep_on_top();
                }
                // What it learned, for the app to save (at most once a second).
                if let Some(bond) = rt.engine.take_bond() {
                    let _ = rt.events.try_send(PetEvent::Bond(bond));
                }
            }
            if rt.paused {
                rt.pet_layer.show(false);
                rt.fx_layer.show(false);
                last = now;
                return Some(500);
            }
            let moving = rt.engine.is_moving() || rt.press.dragging;
            if moving || now.duration_since(last_env) > Duration::from_millis(150) {
                last_env = now;
                rt.refresh_env();
            }
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            rt.engine.tick(dt);
            if debug && now.duration_since(last_debug) > Duration::from_millis(250) {
                last_debug = now;
                let fx = rt.engine.fx_box();
                eprintln!("[pet] {} fxwin={fx:?}", rt.engine.debug_line());
            }
            if rt.engine.take_dirty() || !rt.pet_layer.shown {
                rt.paint();
            }
            // 30 fps while moving; otherwise until the next frame or a look around.
            let next = rt.engine.next_change().max(1. / 30.);
            Some(((next * 1000.) as u32).clamp(5, 200))
        });
        let Some(Some(timeout)) = wait else { break };
        // SAFETY: waits for input or the timeout.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    let windows = with_rt(|rt| (rt.pet_layer.window, rt.fx_layer.window));
    RT.with(|rt| rt.borrow_mut().take());
    if let Some((a, b)) = windows {
        // SAFETY: our own windows.
        unsafe {
            let _ = DestroyWindow(a);
            let _ = DestroyWindow(b);
        }
    }
}

fn dpi_scale(app: HWND) -> f32 {
    // SAFETY: a query on a window handle (0 when it is gone).
    let dpi = unsafe { GetDpiForWindow(app) };
    if dpi == 0 { 1. } else { dpi as f32 / 96. }
}

impl Runtime {
    fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Pet(pet) => {
                let pos = self.engine.body.pos;
                let placed = self.engine.is_placed();
                let layout = self.engine.layout().clone();
                let mut tuning = self.engine.tuning();
                tuning.personality = self.settings.personality.unwrap_or(pet.manifest.personality);
                self.engine = Engine::new(pet, tuning, pos.x.to_bits() as u64 ^ 0xFACE);
                self.engine.set_layout(layout);
                if placed {
                    self.engine.drop_at(Vec2::new(pos.x, pos.y - 1.));
                }
                self.engine.set_chats(&self.scene.chats);
            }
            Cmd::Settings(settings) => {
                let roam_changed = settings.roam != self.settings.roam;
                let personality =
                    settings.personality.unwrap_or(self.engine.pet.manifest.personality);
                self.settings = settings;
                self.engine.set_tuning(Tuning {
                    scale: pixel_scale(dpi_scale(self.app), self.settings.size_pct),
                    personality,
                    reacts: self.settings.reacts,
                });
                if roam_changed {
                    self.apply_mode();
                }
                self.refresh_env();
            }
            Cmd::Scene(scene) => {
                if scene.chats != self.scene.chats {
                    self.engine.set_chats(&scene.chats);
                }
                self.scene = scene;
            }
            Cmd::Typing => self.engine.react(Reaction::Typing),
            Cmd::Say(text, secs) => self.engine.say(&text, secs),
            Cmd::Bond(bond) => self.engine.set_bond(bond),
            Cmd::Quit => self.quit = true,
        }
    }

    /// Owned by Bhippi's window inside it; topmost when roaming the screen.
    fn apply_mode(&mut self) {
        for window in [self.pet_layer.window, self.fx_layer.window] {
            // SAFETY: our own windows; the owner is Bhippi's window or none.
            unsafe {
                match self.settings.roam {
                    Roam::App => {
                        SetWindowLongPtrW(window, GWLP_HWNDPARENT, self.app.0 as isize);
                        let _ = SetWindowPos(
                            window,
                            Some(HWND_NOTOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                    Roam::Screen => {
                        SetWindowLongPtrW(window, GWLP_HWNDPARENT, 0);
                        let _ = SetWindowPos(
                            window,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }
    }

    /// Claims the top again once a second: other topmost windows (the
    /// Orchestrator bubble, other apps' always-on-top windows) and Bhippi's
    /// own windows raised later otherwise end up over the pet. Roaming the
    /// screen it stays above everything; inside Bhippi it stays above
    /// Bhippi's windows while Bhippi is in front, and is left alone (behind
    /// other apps, with Bhippi) otherwise.
    fn keep_on_top(&mut self) {
        let after = match self.settings.roam {
            Roam::Screen => HWND_TOPMOST,
            Roam::App if bhippi_in_front() => HWND_TOP,
            Roam::App => return,
        };
        for window in [self.pet_layer.window, self.fx_layer.window] {
            // SAFETY: our own windows, z-order only; never activates them.
            unsafe {
                let _ = SetWindowPos(
                    window,
                    Some(after),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Locked screen, a full-screen app in front, or (inside Bhippi) Bhippi minimised.
    fn should_pause(&self) -> bool {
        // SAFETY: plain queries.
        unsafe {
            let away = matches!(
                SHQueryUserNotificationState(),
                Ok(s) if s == QUNS_NOT_PRESENT || s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE
            );
            let hidden = IsIconic(self.app).as_bool() || !IsWindowVisible(self.app).as_bool();
            away || (self.settings.roam == Roam::App && hidden)
        }
    }

    /// The layout, the cursor and the user's idle time.
    fn refresh_env(&mut self) {
        let client = client_rect(self.app);
        let app_visible =
            unsafe { !IsIconic(self.app).as_bool() && IsWindowVisible(self.app).as_bool() };
        let panels: Vec<Panel> = if app_visible {
            self.scene
                .panels
                .iter()
                .map(|p| Panel {
                    rect: Rect::new(client.x + p.rect.x, client.y + p.rect.y, p.rect.w, p.rect.h),
                    ..p.clone()
                })
                .collect()
        } else {
            Vec::new()
        };
        let layout = match self.settings.roam {
            Roam::App => Layout {
                bounds: client,
                areas: vec![client],
                window: Some(client),
                panels,
                floors: vec![client],
            },
            Roam::Screen => {
                if self.monitors_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                    self.monitors = monitors();
                    self.monitors_at = Some(Instant::now());
                }
                // Only the work areas (no taskbar), each monitor on its own.
                let work: Vec<Rect> = self.monitors.iter().map(|(_, work)| *work).collect();
                let bounds = work.iter().copied().reduce(|a, b| a.union(&b)).unwrap_or_else(|| {
                    // SAFETY: plain metrics.
                    unsafe {
                        Rect::new(
                            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
                            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
                            GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32,
                            GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32,
                        )
                    }
                });
                Layout {
                    bounds,
                    areas: work.clone(),
                    window: app_visible.then_some(client),
                    panels,
                    floors: work,
                }
            }
        };
        if !layout.bounds.is_empty() {
            self.engine.set_layout(layout);
        }
        let mut p = POINT::default();
        // SAFETY: plain queries.
        unsafe {
            if GetCursorPos(&mut p).is_ok() {
                self.engine.set_cursor(Some(Vec2::new(p.x as f32, p.y as f32)));
            }
            let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            if GetLastInputInfo(&mut info).as_bool() {
                let idle = GetTickCount().wrapping_sub(info.dwTime);
                self.engine.set_user_idle(idle as f32 / 1000.);
            }
        }
    }

    fn paint(&mut self) {
        let (left, top, w, h) = self.engine.sprite_box();
        let engine = &self.engine;
        self.pet_layer.draw((left as i32, top as i32, w as u32, h as u32), |c| engine.draw_pet(c));
        match engine.fx_box() {
            Some(r) if !r.is_empty() => {
                let area = (
                    r.x.floor() as i32,
                    r.y.floor() as i32,
                    r.w.ceil() as u32 + 1,
                    r.h.ceil() as u32 + 1,
                );
                self.fx_layer.draw(area, |c| engine.draw_fx(c));
            }
            _ => self.fx_layer.show(false),
        }
    }
}

fn client_rect(app: HWND) -> Rect {
    let mut r = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: queries on Bhippi's window.
    unsafe {
        let _ = GetClientRect(app, &mut r);
        let _ = ClientToScreen(app, &mut origin);
    }
    Rect::new(
        origin.x as f32,
        origin.y as f32,
        (r.right - r.left) as f32,
        (r.bottom - r.top) as f32,
    )
}

/// Every monitor: its area and its work area (above the taskbar).
fn monitors() -> Vec<(Rect, Rect)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec passed below, alive during the enumeration.
        unsafe {
            let out = &mut *(data.0 as *mut Vec<(Rect, Rect)>);
            let mut info =
                MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut info).as_bool() {
                let r = |r: RECT| {
                    Rect::new(
                        r.left as f32,
                        r.top as f32,
                        (r.right - r.left) as f32,
                        (r.bottom - r.top) as f32,
                    )
                };
                out.push((r(info.rcMonitor), r(info.rcWork)));
            }
        }
        BOOL(1)
    }
    let mut out: Vec<(Rect, Rect)> = Vec::new();
    // SAFETY: the callback only touches `out`.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn cursor() -> Vec2 {
    let mut p = POINT::default();
    // SAFETY: plain query.
    let _ = unsafe { GetCursorPos(&mut p) };
    Vec2::new(p.x as f32, p.y as f32)
}

const MENU_SLEEP: usize = 1;
const MENU_HIDE: usize = 2;
const MENU_CHANGE: usize = 3;
const MENU_SETTINGS: usize = 4;

/// The right-click menu; outside the runtime borrow (it runs a modal loop).
fn show_menu(window: HWND) {
    // SAFETY: a popup menu owned here and destroyed after use.
    let picked = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, MENU_SLEEP, w!("Sleep"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_HIDE, w!("Hide pet"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_CHANGE, w!("Change pet…"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Settings…"));
        let at = cursor();
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            at.x as i32,
            at.y as i32,
            None,
            window,
            None,
        );
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        picked.0 as usize
    };
    with_rt(|rt| match picked {
        MENU_SLEEP => rt.engine.react(Reaction::Sleep),
        MENU_HIDE => {
            let _ = rt.events.try_send(PetEvent::Hide);
        }
        MENU_CHANGE | MENU_SETTINGS => {
            let _ = rt.events.try_send(PetEvent::OpenSettings);
        }
        _ => {}
    });
}

unsafe extern "system" fn proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            // SAFETY: the system hand cursor.
            unsafe {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hand));
                }
            }
            return LRESULT(1);
        }
        WM_LBUTTONDOWN => {
            // SAFETY: capture for our own window while the button is down.
            unsafe { SetCapture(window) };
            let at = cursor();
            with_rt(|rt| rt.press = Press { at: Some(at), dragging: false });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let at = cursor();
            with_rt(|rt| {
                let Some(from) = rt.press.at else { return };
                if !rt.press.dragging && ((at.x - from.x).abs() > 4. || (at.y - from.y).abs() > 4.)
                {
                    rt.press.dragging = true;
                    rt.engine.grab(from);
                }
                if rt.press.dragging {
                    rt.engine.drag_to(at);
                    rt.paint();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            // SAFETY: ends our capture.
            let _ = unsafe { ReleaseCapture() };
            with_rt(|rt| {
                if rt.press.dragging {
                    rt.engine.release();
                } else if rt.press.at.is_some() {
                    rt.engine.react(Reaction::Click);
                    let _ = rt.events.try_send(PetEvent::Clicked);
                }
                rt.press = Press::default();
            });
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            with_rt(|rt| rt.engine.react(Reaction::DoubleClick));
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            show_menu(window);
            return LRESULT(0);
        }
        WM_CLOSE => {
            // SAFETY: ends this thread's loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Whether `chat` statuses from the app map onto the pet's.
pub fn chat_state(status: &str) -> ChatState {
    match status {
        "running" => ChatState::Running,
        "queued" => ChatState::Queued,
        "waiting" => ChatState::Waiting,
        "error" => ChatState::Error,
        "done" => ChatState::Done,
        _ => ChatState::Idle,
    }
}

/// Whether the window in front is one of Bhippi's (this process's).
fn bhippi_in_front() -> bool {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(front, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}
