//! The Start menu's programs: every `.lnk` under the all-users and the
//! current user's Start Menu\Programs folders, resolved to its target with
//! `IShellLink`, with uninstallers, read-mes and duplicates left out.

use std::path::{Path, PathBuf};

/// A program from the Start menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// The shortcut's name ("Visual Studio Code").
    pub name: String,
    /// The `.lnk` file.
    pub lnk: PathBuf,
    /// What it starts, when it points at a file (Store apps and some
    /// installer-advertised shortcuts do not).
    pub target: Option<PathBuf>,
    pub args: String,
}

impl Shortcut {
    /// What to launch: the target exe, or the shortcut itself.
    pub fn launch_path(&self) -> &Path {
        self.target.as_deref().filter(|t| is_exe(t)).unwrap_or(&self.lnk)
    }
}

/// The name a shortcut file shows: its file name without `.lnk`.
pub fn name_from_lnk(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().trim().to_string()
}

pub fn is_exe(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Shortcuts that are not programs to keep in a dock: uninstallers, help,
/// read-mes, licences, web links and documents.
pub fn is_noise(name: &str, target: Option<&Path>) -> bool {
    const WORDS: [&str; 12] = [
        "uninstall",
        "readme",
        "read me",
        "help",
        "documentation",
        "license",
        "licence",
        "release notes",
        "website",
        "manual",
        "changelog",
        "what's new",
    ];
    let lower = name.to_lowercase();
    if lower.is_empty() || WORDS.iter().any(|w| lower.contains(w)) {
        return true;
    }
    let Some(target) = target else { return false };
    let file = target.file_name().and_then(|f| f.to_str()).unwrap_or_default().to_lowercase();
    if file.starts_with("unins") || file.contains("uninstall") {
        return true;
    }
    // A target that is a document, not a program (folders are fine too: no).
    match target.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        None => false,
        Some("exe" | "lnk" | "bat" | "cmd" | "msc" | "cpl") => false,
        Some(_) => true,
    }
}

/// Drops noise and duplicates (the same target, or the same name for
/// shortcuts without one; the first seen wins, a shortcut with a target
/// over one without) and sorts by name.
pub fn clean(entries: Vec<Shortcut>) -> Vec<Shortcut> {
    let mut kept: Vec<Shortcut> = Vec::new();
    for entry in entries {
        if is_noise(&entry.name, entry.target.as_deref()) {
            continue;
        }
        let target_key = |s: &Shortcut| {
            s.target.as_ref().map(|t| t.to_string_lossy().to_lowercase() + "|" + &s.args)
        };
        let same = kept.iter().position(|k| match (target_key(k), target_key(&entry)) {
            (Some(a), Some(b)) if a == b => true,
            _ => k.name.eq_ignore_ascii_case(&entry.name),
        });
        match same {
            Some(i) if kept[i].target.is_none() && entry.target.is_some() => kept[i] = entry,
            Some(_) => {}
            None => kept.push(entry),
        }
    }
    kept.sort_by_key(|s| s.name.to_lowercase());
    kept
}

/// Every `.lnk` under `dir`, a few folders deep.
pub fn find_lnk_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 6 {
                walk(&path, depth + 1, out);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 0, &mut out);
    out.sort();
    out
}

/// The all-users and current-user Start Menu\Programs folders.
pub fn start_menu_dirs() -> Vec<PathBuf> {
    let programs = |base: Option<std::ffi::OsString>| {
        base.map(|b| PathBuf::from(b).join(r"Microsoft\Windows\Start Menu\Programs"))
    };
    [programs(std::env::var_os("ProgramData")), programs(std::env::var_os("APPDATA"))]
        .into_iter()
        .flatten()
        .filter(|p| p.is_dir())
        .collect()
}

/// The Start menu's programs, cleaned and sorted. Blocking (reads every
/// shortcut): call it off the UI thread.
#[cfg(windows)]
pub fn list_start_menu() -> Vec<Shortcut> {
    let _com = crate::win::ComGuard::init();
    let entries = start_menu_dirs()
        .iter()
        .flat_map(|dir| find_lnk_files(dir))
        .map(|lnk| {
            let (target, args) = resolve(&lnk).unwrap_or_default();
            Shortcut { name: name_from_lnk(&lnk), lnk, target, args }
        })
        .collect();
    clean(entries)
}

#[cfg(not(windows))]
pub fn list_start_menu() -> Vec<Shortcut> {
    Vec::new()
}

/// A shortcut's target and arguments (`None` target for Store apps and
/// other shortcuts that point at no file). Needs COM on this thread.
#[cfg(windows)]
pub fn resolve(lnk: &Path) -> Option<(Option<PathBuf>, String)> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    // SAFETY: COM calls on an initialised apartment with owned buffers.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut path = [0u16; 1024];
        let target = link
            .GetPath(&mut path, std::ptr::null_mut(), 0)
            .ok()
            .map(|_| crate::win::from_wide(&path))
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(crate::win::expand_env(&p)));
        let mut args = [0u16; 1024];
        let args = link
            .GetArguments(&mut args)
            .ok()
            .map(|_| crate::win::from_wide(&args))
            .unwrap_or_default();
        Some((target, args))
    }
}

#[cfg(not(windows))]
pub fn resolve(_: &Path) -> Option<(Option<PathBuf>, String)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, target: Option<&str>) -> Shortcut {
        Shortcut {
            name: name.into(),
            lnk: PathBuf::from(format!(r"C:\Start\{name}.lnk")),
            target: target.map(PathBuf::from),
            args: String::new(),
        }
    }

    #[test]
    fn names_come_from_the_file() {
        assert_eq!(name_from_lnk(Path::new(r"C:\x\Visual Studio Code.lnk")), "Visual Studio Code");
        assert_eq!(name_from_lnk(Path::new("Notepad++.lnk")), "Notepad++");
    }

    #[test]
    fn noise_is_left_out() {
        assert!(is_noise("Uninstall Foo", None));
        assert!(is_noise("Foo Help", None));
        assert!(is_noise("Foo", Some(Path::new(r"C:\Foo\unins000.exe"))));
        assert!(is_noise("Foo Manual", Some(Path::new(r"C:\Foo\foo.exe"))));
        assert!(is_noise("Foo Docs", Some(Path::new(r"C:\Foo\docs.chm"))));
        assert!(is_noise("Foo site", Some(Path::new(r"C:\Foo\site.url"))));
        assert!(!is_noise("Foo", Some(Path::new(r"C:\Foo\foo.exe"))));
        assert!(!is_noise("Calculator", None), "Store apps have no target");
        assert!(!is_noise("Services", Some(Path::new(r"C:\Windows\system32\services.msc"))));
    }

    #[test]
    fn duplicates_collapse_and_the_list_is_sorted() {
        let list = clean(vec![
            entry("zed", Some(r"C:\Zed\zed.exe")),
            entry("Code", None),
            entry("Visual Studio Code", Some(r"C:\Code\Code.exe")),
            entry("VS Code (copy)", Some(r"c:\code\code.EXE")),
            entry("code", Some(r"C:\Other\code.exe")),
            entry("Uninstall Zed", Some(r"C:\Zed\uninstall.exe")),
            entry("Calculator", None),
            entry("Calculator", None),
        ]);
        let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Calculator", "code", "Visual Studio Code", "zed"]);
        // The same name: the one with a target replaced the one without.
        let code = list.iter().find(|s| s.name == "code").unwrap();
        assert_eq!(code.target.as_deref(), Some(Path::new(r"C:\Other\code.exe")));
        assert_eq!(code.launch_path(), Path::new(r"C:\Other\code.exe"));
        let calc = list.iter().find(|s| s.name == "Calculator").unwrap();
        assert_eq!(calc.launch_path(), Path::new(r"C:\Start\Calculator.lnk"));
    }

    #[test]
    fn lnk_files_are_found_in_sub_folders() {
        let root = std::env::temp_dir().join(format!("bhippi-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Tools").join("Deep")).unwrap();
        std::fs::write(root.join("A.lnk"), b"").unwrap();
        std::fs::write(root.join("Tools").join("Deep").join("B.LNK"), b"").unwrap();
        std::fs::write(root.join("Tools").join("readme.txt"), b"").unwrap();
        let found = find_lnk_files(&root);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|p| p.extension().unwrap().eq_ignore_ascii_case("lnk")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
