//! Makes agent CLIs findable however Bhippi was started.
//!
//! A program started from the Start menu inherits Explorer's environment,
//! which was read when Windows signed in. A CLI installed afterwards (npm's
//! `%APPDATA%\npm`, Claude's native `~\.local\bin`) is in the registry's PATH
//! but not in Explorer's, so Bhippi would say "Install Claude Code" although
//! it is installed. At startup Bhippi therefore rebuilds PATH from: the PATH
//! it was given, the machine and user PATH from the registry (with
//! `%VAR%` expanded), and the folders the common agent installers use.

use std::ffi::OsString;
use std::path::PathBuf;

/// Folders agent installers put their programs in, whether or not they are
/// on PATH.
fn known_install_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        dirs.push(home.join(".local").join("bin")); // Claude Code native installer
        dirs.push(home.join(".bun").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        dirs.push(appdata.join("npm")); // npm global installs
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        dirs.push(local.join("pnpm"));
        dirs.push(local.join("Programs").join("nodejs"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        dirs.push(pf.join("nodejs"));
    }
    dirs
}

/// `%NAME%` references expanded from the current environment; unknown names
/// are left as they are.
fn expand(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(windows)]
fn registry_paths() -> Vec<String> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let mut out = Vec::new();
    if let Ok(key) =
        LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
        && let Ok(v) = key.get_string("Path")
    {
        out.push(v);
    }
    if let Ok(key) = CURRENT_USER.open("Environment")
        && let Ok(v) = key.get_string("Path")
    {
        out.push(v);
    }
    out
}

#[cfg(not(windows))]
fn registry_paths() -> Vec<String> {
    Vec::new()
}

/// `current` followed by every entry of `extra` not already in it (compared
/// case-insensitively, ignoring a trailing slash), skipping empty entries.
fn merge(current: &[PathBuf], extra: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let key = |p: &PathBuf| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut seen: Vec<String> = current.iter().map(key).collect();
    let mut out: Vec<PathBuf> = current.to_vec();
    for p in extra {
        if p.as_os_str().is_empty() {
            continue;
        }
        let k = key(&p);
        if !seen.contains(&k) {
            seen.push(k);
            out.push(p);
        }
    }
    out
}

/// Rebuilds PATH as described above. Call before any thread starts.
pub fn refresh() {
    let current: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let from_registry = registry_paths()
        .into_iter()
        .flat_map(|v| expand(&v).split(';').map(|s| PathBuf::from(s.trim())).collect::<Vec<_>>());
    let known = known_install_dirs().into_iter().filter(|d| d.is_dir());
    let merged = merge(&current, from_registry.chain(known));
    if let Ok(joined) = std::env::join_paths(&merged) {
        let joined: OsString = joined;
        // SAFETY: called at the very start of main, before any other thread
        // exists, so nothing reads the environment concurrently.
        unsafe { std::env::set_var("PATH", joined) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_order_and_skips_duplicates() {
        let current = vec![PathBuf::from(r"C:\A"), PathBuf::from(r"C:\B\")];
        let merged = merge(
            &current,
            [
                PathBuf::from(r"c:\a"),
                PathBuf::from(r"C:\B"),
                PathBuf::from(""),
                PathBuf::from(r"D:\New"),
            ],
        );
        assert_eq!(
            merged,
            vec![PathBuf::from(r"C:\A"), PathBuf::from(r"C:\B\"), PathBuf::from(r"D:\New")]
        );
    }

    #[test]
    fn expand_replaces_known_names_and_keeps_unknown_ones() {
        // SAFETY: test-only variable name, unique to this test.
        unsafe { std::env::set_var("BHIPPI_TEST_EXPAND", "X") };
        assert_eq!(
            expand(r"%BHIPPI_TEST_EXPAND%\bin;%NOPE_NOT_SET%\x;50%"),
            r"X\bin;%NOPE_NOT_SET%\x;50%"
        );
    }
}
