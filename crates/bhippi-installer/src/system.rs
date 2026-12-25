//! The real [`System`]: HKCU registry, a Start menu shortcut through
//! `IShellLink`, and message boxes.

use std::io;
use std::path::Path;

use crate::install::{RUN_KEY, System, UNINSTALL_ROOT, UninstallEntry};

pub struct WindowsSystem;

#[cfg(windows)]
fn reg_err(err: windows_registry::Result<()>) -> io::Result<()> {
    err.map_err(|e| io::Error::other(e.message()))
}

#[cfg(windows)]
impl System for WindowsSystem {
    fn write_uninstall(&self, name: &str, entry: &UninstallEntry) -> io::Result<()> {
        let key = windows_registry::CURRENT_USER
            .create(format!(r"{UNINSTALL_ROOT}\{name}"))
            .map_err(|e| io::Error::other(e.message()))?;
        for (value, text) in [
            ("DisplayName", &entry.display_name),
            ("DisplayVersion", &entry.display_version),
            ("Publisher", &entry.publisher),
            ("InstallLocation", &entry.install_location),
            ("DisplayIcon", &entry.display_icon),
            ("UninstallString", &entry.uninstall_string),
            ("QuietUninstallString", &entry.quiet_uninstall_string),
            ("BhippiShortcut", &entry.shortcut),
        ] {
            reg_err(key.set_string(value, text))?;
        }
        reg_err(key.set_u32("EstimatedSize", entry.estimated_size_kb))?;
        reg_err(key.set_u32("NoModify", 1))?;
        reg_err(key.set_u32("NoRepair", 1))
    }

    fn read_uninstall(&self, name: &str) -> Option<UninstallEntry> {
        let key = windows_registry::CURRENT_USER.open(format!(r"{UNINSTALL_ROOT}\{name}")).ok()?;
        let get = |v: &str| key.get_string(v).unwrap_or_default();
        Some(UninstallEntry {
            display_name: get("DisplayName"),
            display_version: get("DisplayVersion"),
            publisher: get("Publisher"),
            install_location: get("InstallLocation"),
            display_icon: get("DisplayIcon"),
            uninstall_string: get("UninstallString"),
            quiet_uninstall_string: get("QuietUninstallString"),
            estimated_size_kb: key.get_u32("EstimatedSize").unwrap_or(0),
            shortcut: get("BhippiShortcut"),
        })
    }

    fn remove_uninstall(&self, name: &str) -> io::Result<()> {
        reg_err(windows_registry::CURRENT_USER.remove_tree(format!(r"{UNINSTALL_ROOT}\{name}")))
    }

    fn set_run(&self, name: &str, command: Option<&str>) -> io::Result<()> {
        let key = windows_registry::CURRENT_USER
            .create(RUN_KEY)
            .map_err(|e| io::Error::other(e.message()))?;
        match command {
            Some(command) => reg_err(key.set_string(name, command)),
            None => {
                if key.get_string(name).is_ok() {
                    reg_err(key.remove_value(name))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn run_value(&self, name: &str) -> Option<String> {
        windows_registry::CURRENT_USER.open(RUN_KEY).ok()?.get_string(name).ok()
    }

    fn create_shortcut(&self, lnk: &Path, target: &Path, workdir: &Path) -> io::Result<()> {
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            IPersistFile,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        use windows::core::{HSTRING, Interface};
        let to_io = |e: windows::core::Error| io::Error::other(e.message());
        // SAFETY: plain COM calls on this thread; every pointer is an owned HSTRING.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(to_io)?;
            link.SetPath(&HSTRING::from(target.as_os_str())).map_err(to_io)?;
            link.SetWorkingDirectory(&HSTRING::from(workdir.as_os_str())).map_err(to_io)?;
            link.SetDescription(&HSTRING::from("Bhippi OS")).map_err(to_io)?;
            link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0).map_err(to_io)?;
            let file: IPersistFile = link.cast().map_err(to_io)?;
            file.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(to_io)?;
        }
        Ok(())
    }

    fn refresh_icons(&self, exe: &Path) {
        crate::system::refresh_shell_icons(exe);
    }
}

#[cfg(not(windows))]
impl System for WindowsSystem {
    fn write_uninstall(&self, _: &str, _: &UninstallEntry) -> io::Result<()> {
        Err(io::Error::other("Windows only"))
    }
    fn read_uninstall(&self, _: &str) -> Option<UninstallEntry> {
        None
    }
    fn remove_uninstall(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn set_run(&self, _: &str, _: Option<&str>) -> io::Result<()> {
        Ok(())
    }
    fn run_value(&self, _: &str) -> Option<String> {
        None
    }
    fn create_shortcut(&self, _: &Path, _: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::other("Windows only"))
    }
}

/// What [`ask`] shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Only OK.
    Notice,
    /// Yes and No.
    Question,
    /// Yes and No, with No chosen by Enter: Yes deletes something.
    Careful,
}

/// A question or notice box. Returns true for Yes / OK.
pub fn ask(title: &str, text: &str, kind: Ask) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            IDOK, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK,
            MB_YESNO, MessageBoxW,
        };
        use windows::core::HSTRING;
        let style = match kind {
            Ask::Notice => MB_OK | MB_ICONINFORMATION,
            Ask::Question => MB_YESNO | MB_ICONQUESTION,
            Ask::Careful => MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        };
        // SAFETY: owned strings; no parent window.
        let answer =
            unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), style) };
        answer == IDYES || answer == IDOK
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text, kind);
        false
    }
}

/// A warning with Retry and Cancel. Returns true for Retry.
pub fn retry(title: &str, text: &str) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL, MessageBoxW,
        };
        use windows::core::HSTRING;
        // SAFETY: owned strings; no parent window.
        let answer = unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(text),
                &HSTRING::from(title),
                MB_RETRYCANCEL | MB_ICONWARNING,
            )
        };
        answer == IDRETRY
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text);
        false
    }
}

pub fn error(title: &str, text: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        // SAFETY: owned strings; no parent window.
        unsafe {
            MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR)
        };
    }
    #[cfg(not(windows))]
    let _ = (title, text);
}

/// Asks Explorer to drop its cached icons for `exe` and re-read file
/// associations, so the Start menu, desktop and taskbar pins show a changed
/// app icon without a sign-out. Harmless when nothing changed.
pub fn refresh_shell_icons(exe: &Path) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{
            SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_IDLIST, SHCNF_PATHW,
            SHChangeNotify,
        };
        use windows::core::HSTRING;
        let path = HSTRING::from(exe.as_os_str());
        // SAFETY: SHChangeNotify only reads the path string for the call.
        unsafe {
            SHChangeNotify(
                SHCNE_UPDATEITEM,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                Some(path.as_ptr().cast()),
                None,
            );
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
}
