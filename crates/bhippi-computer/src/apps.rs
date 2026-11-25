//! Windows apps in the dock: the saved list, real icons, launching, and
//! which of them have a window open.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// An app the user put in the dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockApp {
    pub name: String,
    /// The exe, or a `.lnk` for programs without one (Store apps).
    pub path: PathBuf,
    pub args: String,
}

impl DockApp {
    /// A stable id for the dock (the path, lower case).
    pub fn id(&self) -> String {
        self.path.to_string_lossy().to_lowercase()
    }

    /// From a picked `.exe` or `.lnk`: the name is the file's name, and a
    /// shortcut to an exe is replaced by that exe (so its window is tracked).
    pub fn from_path(path: &Path, resolved: Option<(Option<PathBuf>, String)>) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let name = crate::shortcuts::name_from_lnk(path);
        match ext.as_str() {
            "exe" => Some(Self { name, path: path.to_path_buf(), args: String::new() }),
            "lnk" => Some(match resolved {
                Some((Some(target), args)) if crate::shortcuts::is_exe(&target) => {
                    Self { name, path: target, args }
                }
                _ => Self { name, path: path.to_path_buf(), args: String::new() },
            }),
            _ => None,
        }
    }

    /// Whether a running window belongs to this app: the same exe path, or
    /// the same exe file name (apps installed under versioned folders).
    pub fn owns(&self, exe: &Path) -> bool {
        if !crate::shortcuts::is_exe(&self.path) {
            return false;
        }
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        lower(&self.path) == lower(exe)
            || self.path.file_name().map(|f| f.to_string_lossy().to_lowercase())
                == exe.file_name().map(|f| f.to_string_lossy().to_lowercase())
    }
}

/// The dock's apps from the saved setting (a JSON array).
pub fn parse_list(text: &str) -> Vec<DockApp> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut apps: Vec<DockApp> = Vec::new();
    for item in items {
        let (Some(name), Some(path)) = (item["name"].as_str(), item["path"].as_str()) else {
            continue;
        };
        let app = DockApp {
            name: name.to_string(),
            path: PathBuf::from(path),
            args: item["args"].as_str().unwrap_or_default().to_string(),
        };
        if !app.name.trim().is_empty() && !apps.iter().any(|a| a.id() == app.id()) {
            apps.push(app);
        }
    }
    apps
}

pub fn to_json(apps: &[DockApp]) -> String {
    let items: Vec<Value> = apps
        .iter()
        .map(|a| json!({ "name": a.name, "path": a.path.to_string_lossy(), "args": a.args }))
        .collect();
    Value::Array(items).to_string()
}

/// For each app, the first window it owns (front-most first), if any.
pub fn match_windows<'a>(
    apps: &[DockApp],
    windows: &'a [crate::TopWindowInfo],
) -> Vec<Option<&'a crate::TopWindowInfo>> {
    apps.iter()
        .map(|app| windows.iter().find(|w| w.exe.as_deref().is_some_and(|exe| app.owns(exe))))
        .collect()
}

/// An icon's pixels, RGBA, straight alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Premultiplied BGRA (as GDI hands it over) to straight RGBA.
pub fn bgra_premultiplied_to_rgba(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3];
        let (b, g, r) = (px[0], px[1], px[2]);
        let un = |c: u8| {
            if a == 0 {
                0
            } else {
                ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
            }
        };
        px[0] = un(r);
        px[1] = un(g);
        px[2] = un(b);
    }
}

/// The file's icon as the shell shows it, `size` pixels square (the
/// shell may hand back the nearest size it has). Needs no COM set up.
#[cfg(windows)]
pub fn icon_for(path: &Path, size: u32) -> Option<IconImage> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, HGDIOBJ, ReleaseDC,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    };
    use windows::core::HSTRING;

    let _com = crate::win::ComGuard::init();
    // SAFETY: COM and GDI calls with owned buffers; the bitmap is deleted.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let side = size as i32;
        let bitmap = factory
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let mut info = BITMAP::default();
        let read = GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(std::ptr::from_mut(&mut info).cast()),
        );
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        let mut pixels = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = GetDC(None);
        let lines = if read > 0 && w > 0 && h > 0 {
            GetDIBits(
                dc,
                bitmap,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        if lines <= 0 {
            return None;
        }
        // Old-style icons come with no alpha at all: make them opaque.
        if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for p in pixels.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        }
        bgra_premultiplied_to_rgba(&mut pixels);
        Some(IconImage { width: w as u32, height: h as u32, rgba: pixels })
    }
}

/// Starts the app; returns its process id when Windows says which.
#[cfg(windows)]
pub fn launch(app: &DockApp) -> Result<Option<u32>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::GetProcessId;
    use windows::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};

    let _com = crate::win::ComGuard::init();
    let file = HSTRING::from(app.path.as_os_str());
    let args = HSTRING::from(app.args.as_str());
    let dir = app
        .path
        .parent()
        .filter(|_| crate::shortcuts::is_exe(&app.path))
        .map(|d| HSTRING::from(d.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: if app.args.is_empty() { PCWSTR::null() } else { PCWSTR(args.as_ptr()) },
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the process handle is closed.
    unsafe {
        ShellExecuteExW(&mut info)
            .map_err(|e| format!("Could not open {}: {}", app.name, e.message()))?;
        if info.hProcess.is_invalid() {
            return Ok(None);
        }
        let pid = GetProcessId(info.hProcess);
        let _ = CloseHandle(info.hProcess);
        Ok((pid != 0).then_some(pid))
    }
}

/// Brings a window to the front (restoring it if minimised).
#[cfg(windows)]
pub fn focus_window(raw: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    let window = crate::win::hwnd(raw);
    // SAFETY: plain window calls; a stale handle just fails.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool()
    }
}

/// Asks a window to close, as its close button would (the app may ask to save).
#[cfg(windows)]
pub fn close_window(raw: isize) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    // SAFETY: posting a message to a window handle; a stale one just fails.
    unsafe { PostMessageW(Some(crate::win::hwnd(raw)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TopWindowInfo;

    fn app(name: &str, path: &str) -> DockApp {
        DockApp { name: name.into(), path: PathBuf::from(path), args: String::new() }
    }

    #[test]
    fn the_list_round_trips_and_drops_bad_rows() {
        let apps = vec![app("Notepad", r"C:\Windows\notepad.exe"), app("Calc", r"C:\S\Calc.lnk")];
        let parsed = parse_list(&to_json(&apps));
        assert_eq!(parsed, apps);
        let messy = r#"[{"name":"A","path":"C:\\a.exe"},{"name":"dup","path":"c:\\A.EXE"},
                       {"path":"C:\\nameless.exe"},{"name":" ","path":"C:\\b.exe"},7]"#;
        assert_eq!(parse_list(messy), vec![app("A", r"C:\a.exe")]);
        assert!(parse_list("nope").is_empty());
    }

    #[test]
    fn picked_files_become_apps() {
        let exe = DockApp::from_path(Path::new(r"C:\Tools\Paint.NET.exe"), None).unwrap();
        assert_eq!(
            (exe.name.as_str(), exe.path.as_path()),
            ("Paint.NET", Path::new(r"C:\Tools\Paint.NET.exe"))
        );
        let resolved = Some((Some(PathBuf::from(r"C:\Code\Code.exe")), "--new-window".to_string()));
        let lnk =
            DockApp::from_path(Path::new(r"C:\Start\Visual Studio Code.lnk"), resolved).unwrap();
        assert_eq!(lnk.name, "Visual Studio Code");
        assert_eq!(lnk.path, PathBuf::from(r"C:\Code\Code.exe"));
        assert_eq!(lnk.args, "--new-window");
        let store =
            DockApp::from_path(Path::new(r"C:\Start\Calculator.lnk"), Some((None, String::new())))
                .unwrap();
        assert_eq!(store.path, PathBuf::from(r"C:\Start\Calculator.lnk"));
        assert!(DockApp::from_path(Path::new(r"C:\notes.txt"), None).is_none());
    }

    #[test]
    fn windows_are_matched_to_apps() {
        let windows = vec![
            TopWindowInfo {
                hwnd: 1,
                pid: 10,
                exe: Some(PathBuf::from(r"C:\Users\me\AppData\Code\2.0\Code.exe")),
                title: "a.rs - Code".into(),
            },
            TopWindowInfo {
                hwnd: 2,
                pid: 11,
                exe: Some(PathBuf::from(r"C:\WINDOWS\notepad.exe")),
                title: "Untitled".into(),
            },
            TopWindowInfo { hwnd: 3, pid: 12, exe: None, title: "Admin thing".into() },
        ];
        let apps = vec![
            app("Notepad", r"C:\Windows\Notepad.exe"),
            app("Code", r"C:\Users\me\AppData\Code\1.0\Code.exe"),
            app("Calc", r"C:\S\Calc.lnk"),
            app("Paint", r"C:\Windows\mspaint.exe"),
        ];
        let found: Vec<Option<isize>> =
            match_windows(&apps, &windows).into_iter().map(|w| w.map(|w| w.hwnd)).collect();
        assert_eq!(found, [Some(2), Some(1), None, None]);
    }

    #[test]
    fn icon_pixels_are_unpremultiplied() {
        // Half-transparent pure red, premultiplied BGRA.
        let mut px = vec![0, 0, 128, 128, 10, 20, 30, 0, 1, 2, 3, 255];
        bgra_premultiplied_to_rgba(&mut px);
        assert_eq!(&px[0..4], &[255, 0, 0, 128]);
        assert_eq!(&px[4..8], &[0, 0, 0, 0]);
        assert_eq!(&px[8..12], &[3, 2, 1, 255]);
    }
}
