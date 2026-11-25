//! The "Orchestrator is controlling your PC" overlay: a red frame around
//! the primary monitor and a banner at the top, in a topmost, click-through
//! window of its own (it shows over other apps, where Bhippi's own window
//! cannot). It is left out of screen captures, so the agent's screenshots
//! do not show it.

use std::sync::mpsc;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint,
    FW_SEMIBOLD, FillRect, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, HWND_TOPMOST,
    LWA_COLORKEY, MSG, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
    TranslateMessage, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_PAINT, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, w};

/// The banner's words.
pub const BANNER: &str = "Orchestrator is controlling your PC  —  Esc ×3 to stop";

const SHOW: u32 = WM_APP + 1;
const HIDE: u32 = WM_APP + 2;
/// Painted where the window is see-through.
const KEY: COLORREF = COLORREF(0x00FF00FF);
/// #E5484D as 0x00BBGGRR.
const RED: COLORREF = COLORREF(0x004D48E5);
const BORDER: i32 = 5;

/// The overlay's window, on its own thread.
pub struct Overlay {
    hwnd: isize,
}

impl Overlay {
    /// Creates the (hidden) overlay window.
    pub fn start() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("bhippi-computer-overlay".into())
            .spawn(move || run(&tx))
            .map_err(|e| e.to_string())?;
        let hwnd = rx.recv().map_err(|_| "the overlay thread ended".to_string())??;
        Ok(Self { hwnd })
    }

    pub fn show(&self) {
        self.post(SHOW);
    }

    pub fn hide(&self) {
        self.post(HIDE);
    }

    fn post(&self, message: u32) {
        // SAFETY: posting to the overlay's own window.
        let _ = unsafe {
            PostMessageW(Some(crate::win::hwnd(self.hwnd)), message, WPARAM(0), LPARAM(0))
        };
    }
}

fn run(tx: &mpsc::Sender<Result<isize, String>>) {
    let (sw, sh) = crate::control::primary_size();
    // SAFETY: a window class and window owned by this thread, then its message loop.
    unsafe {
        let instance = match GetModuleHandleW(None) {
            Ok(module) => module.into(),
            Err(err) => {
                let _ = tx.send(Err(err.message()));
                return;
            }
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: w!("BhippiComputerOverlay"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("BhippiComputerOverlay"),
            &HSTRING::from("Bhippi computer use"),
            WS_POPUP,
            0,
            0,
            sw as i32,
            sh as i32,
            None,
            None,
            Some(instance),
            None,
        );
        let window = match window {
            Ok(window) => window,
            Err(err) => {
                let _ = tx.send(Err(err.message()));
                return;
            }
        };
        let _ = SetLayeredWindowAttributes(window, KEY, 255, LWA_COLORKEY);
        // Keep it out of screenshots (Windows 10 2004 and later).
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        let _ = tx.send(Ok(window.0 as isize));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: called by Windows on the overlay thread for its own window.
    unsafe {
        match message {
            SHOW => {
                let (sw, sh) = crate::control::primary_size();
                let _ = SetWindowPos(
                    window,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    sw as i32,
                    sh as i32,
                    SWP_NOACTIVATE,
                );
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                LRESULT(0)
            }
            HIDE => {
                let _ = ShowWindow(window, SW_HIDE);
                LRESULT(0)
            }
            WM_PAINT => {
                paint(window);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

/// See-through everywhere except the red frame and the banner.
unsafe fn paint(window: HWND) {
    // SAFETY: painting the overlay's own window inside BeginPaint/EndPaint.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(window, &mut client);
        let clear = CreateSolidBrush(KEY);
        let red = CreateSolidBrush(RED);
        FillRect(dc, &client, clear);
        let (r, b) = (client.right, client.bottom);
        for edge in [
            RECT { left: 0, top: 0, right: r, bottom: BORDER },
            RECT { left: 0, top: b - BORDER, right: r, bottom: b },
            RECT { left: 0, top: 0, right: BORDER, bottom: b },
            RECT { left: r - BORDER, top: 0, right: r, bottom: b },
        ] {
            FillRect(dc, &edge, red);
        }
        let width = 600.min(r - 40);
        let mut banner = RECT {
            left: (r - width) / 2,
            top: BORDER,
            right: (r + width) / 2,
            bottom: BORDER + 38,
        };
        FillRect(dc, &banner, red);
        let font = CreateFontW(
            -17,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dc, HGDIOBJ(font.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FFFFFF));
        let mut text: Vec<u16> = BANNER.encode_utf16().collect();
        DrawTextW(dc, &mut text, &mut banner, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let _ = DeleteObject(HGDIOBJ(clear.0));
        let _ = DeleteObject(HGDIOBJ(red.0));
        let _ = EndPaint(window, &ps);
    }
}
