//! Which apps are installed: Start menu shortcuts, the `App Paths`
//! registry keys, the recipes' usual install folders and `PATH`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::apps::{AppEntry, RECIPES, expand_env, glob, recipe_for_exe};

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";

/// The target of a `.lnk` shortcut, read from its LinkInfo (local paths
/// only). `None` for shortcuts without one (advertised installer
/// shortcuts, network paths) or anything malformed.
pub fn lnk_target(bytes: &[u8]) -> Option<String> {
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at =
        |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if u32_at(0)? != 0x4C {
        return None;
    }
    let flags = u32_at(20)?;
    let mut at = 0x4C;
    if flags & 0x1 != 0 {
        at += 2 + usize::from(u16_at(at)?);
    }
    if flags & 0x2 == 0 {
        return None;
    }
    let info = at;
    let header = u32_at(info + 4)? as usize;
    let info_flags = u32_at(info + 8)?;
    if info_flags & 0x1 == 0 {
        return None;
    }
    let ansi = |offset: usize| -> Option<String> {
        let start = info + offset;
        let rest = bytes.get(start..)?;
        let end = rest.iter().position(|b| *b == 0)?;
        Some(rest[..end].iter().map(|b| char::from(*b)).collect())
    };
    let wide = |offset: usize| -> Option<String> {
        let start = info + offset;
        let mut units = Vec::new();
        let mut i = start;
        loop {
            let unit = u16_at(i)?;
            if unit == 0 {
                break;
            }
            units.push(unit);
            i += 2;
        }
        Some(String::from_utf16_lossy(&units))
    };
    let (base, suffix) = if header >= 0x24 {
        (wide(u32_at(info + 28)? as usize)?, wide(u32_at(info + 32)? as usize).unwrap_or_default())
    } else {
        (ansi(u32_at(info + 16)? as usize)?, ansi(u32_at(info + 24)? as usize).unwrap_or_default())
    };
    let path = format!("{base}{suffix}");
    (!path.is_empty()).then_some(path)
}

fn wide(text: &str) -> HSTRING {
    HSTRING::from(text)
}

/// `App Paths` entries in one hive: (exe file name, its path).
fn app_paths(root: HKEY) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    // SAFETY: the key opened here is closed below; buffers are ours and sized.
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, &wide(APP_PATHS), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return found;
        }
        for index in 0..2000u32 {
            let mut name = [0u16; 260];
            let mut len = name.len() as u32;
            let status = RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            );
            if status != ERROR_SUCCESS {
                break;
            }
            let sub = String::from_utf16_lossy(&name[..len as usize]);
            let mut data = [0u16; 1024];
            let mut size = (data.len() * 2) as u32;
            let status = RegGetValueW(
                key,
                &wide(&sub),
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut size),
            );
            if status != ERROR_SUCCESS {
                continue;
            }
            let chars = (size as usize / 2).min(data.len());
            let value = String::from_utf16_lossy(&data[..chars]);
            let value = value.trim_end_matches('\0').trim().trim_matches('"').trim();
            if !value.is_empty() {
                found.push((sub, PathBuf::from(value)));
            }
        }
        let _ = RegCloseKey(key);
    }
    found
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn shortcuts(dir: &Path, depth: u32, out: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if depth > 0 {
                shortcuts(&path, depth - 1, out);
            }
            continue;
        }
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let lower = name.to_lowercase();
        if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if let Some(target) = lnk_target(&bytes) {
            out.push((name, PathBuf::from(target)));
        }
    }
}

/// Exe stubs that open the Microsoft Store instead of running (App
/// Execution Aliases for apps that are not installed).
fn store_stub(path: &Path) -> bool {
    path.to_string_lossy().to_lowercase().contains(r"\microsoft\windowsapps\")
}

/// Every installed app found, sorted by name. Takes a moment (disk and
/// registry); callers cache it.
pub fn installed_apps() -> Vec<AppEntry> {
    let mut apps: Vec<AppEntry> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |name: String, exe: PathBuf| {
        let is_exe = exe
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"));
        if !is_exe || store_stub(&exe) || !exe.is_file() {
            return;
        }
        let key = exe.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            return;
        }
        let recipe = recipe_for_exe(&exe).map(|r| r.id);
        apps.push(AppEntry { name, exe, recipe });
    };
    // The recipes first, so their best exe (soffice.com, inkscape.com) wins.
    let path_dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    for recipe in &RECIPES {
        let mut found: Option<PathBuf> = None;
        for place in recipe.places {
            if let Some(pattern) = expand_env(place, env)
                && let Some(hit) = glob(&pattern).into_iter().next()
            {
                found = Some(hit);
                break;
            }
        }
        if found.is_none() {
            found = recipe.exes.iter().find_map(|exe| {
                path_dirs.iter().map(|d| d.join(exe)).find(|p| p.is_file() && !store_stub(p))
            });
        }
        if let Some(exe) = found {
            add(recipe.name.to_string(), exe);
        }
    }
    let mut links = Vec::new();
    for base in [env("ProgramData"), env("APPDATA")].into_iter().flatten() {
        shortcuts(&Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"), 3, &mut links);
    }
    links.sort();
    for (name, exe) in links {
        add(name, exe);
    }
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for (sub, exe) in app_paths(root) {
            let name =
                Path::new(&sub).file_stem().and_then(|s| s.to_str()).unwrap_or(&sub).to_string();
            add(name, exe);
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal shortcut: header, no ID list, a LinkInfo with an ANSI
    /// local base path (or a Unicode one when `unicode`).
    fn shortcut(path: &str, unicode: bool) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[20] = 0x2; // HasLinkInfo
        let header: u32 = if unicode { 0x24 } else { 0x1C };
        let base_at = header as usize;
        let mut strings = Vec::new();
        if unicode {
            for u in path.encode_utf16().chain([0]) {
                strings.extend(u.to_le_bytes());
            }
            strings.extend([0, 0]); // empty suffix
        } else {
            strings.extend(path.bytes());
            strings.push(0);
            strings.push(0); // empty suffix
        }
        let suffix_at = if unicode {
            base_at + (path.encode_utf16().count() + 1) * 2
        } else {
            base_at + path.len() + 1
        };
        let size = header as usize + strings.len();
        let mut info = Vec::new();
        info.extend((size as u32).to_le_bytes());
        info.extend(header.to_le_bytes());
        info.extend(1u32.to_le_bytes()); // VolumeIDAndLocalBasePath
        info.extend(0u32.to_le_bytes()); // VolumeIDOffset (unused here)
        info.extend((if unicode { 0 } else { base_at as u32 }).to_le_bytes());
        info.extend(0u32.to_le_bytes());
        info.extend((if unicode { 0 } else { suffix_at as u32 }).to_le_bytes());
        if unicode {
            info.extend((base_at as u32).to_le_bytes());
            info.extend((suffix_at as u32).to_le_bytes());
        }
        info.extend(strings);
        b.extend(info);
        b
    }

    #[test]
    fn shortcut_targets_are_read() {
        let ansi = shortcut(r"C:\Program Files\Blender Foundation\Blender 4.2\blender.exe", false);
        assert_eq!(
            lnk_target(&ansi).as_deref(),
            Some(r"C:\Program Files\Blender Foundation\Blender 4.2\blender.exe")
        );
        let uni = shortcut(r"C:\Apps\Ünïcode\app.exe", true);
        assert_eq!(lnk_target(&uni).as_deref(), Some(r"C:\Apps\Ünïcode\app.exe"));
        assert_eq!(lnk_target(b"not a shortcut"), None);
        let mut no_info = ansi.clone();
        no_info[20] = 0;
        assert_eq!(lnk_target(&no_info), None);
        assert_eq!(lnk_target(&ansi[..0x50]), None, "truncated");
    }

    #[test]
    fn store_stubs_are_skipped() {
        assert!(store_stub(Path::new(
            r"C:\Users\x\AppData\Local\Microsoft\WindowsApps\python.exe"
        )));
        assert!(!store_stub(Path::new(r"C:\Python312\python.exe")));
    }
}
