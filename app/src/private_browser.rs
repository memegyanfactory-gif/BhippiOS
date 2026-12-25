//! Opens a link in a private window of the user's own browser.
//!
//! Signing a second account in needs a browser with no login yet: the user's
//! normal window would approve the account it is already signed in to, and
//! the embedded browser cannot do Google sign-in and must reach the CLI's
//! `http://localhost:<port>/callback`. A private window of the default
//! browser does all of that.

use std::path::{Path, PathBuf};

/// A browser and the switch that opens a private window in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Private {
    pub name: &'static str,
    /// What the window is called in that browser, e.g. "incognito".
    pub window: &'static str,
    pub flag: &'static str,
}

/// The private-window switch for a browser's URL handler ProgId
/// (`HKCU\...\UrlAssociations\https\UserChoice`), when it is one we know.
pub fn private_for_prog_id(prog_id: &str) -> Option<Private> {
    let id = prog_id.to_ascii_lowercase();
    let known = [
        ("chromehtml", Private { name: "Chrome", window: "incognito", flag: "--incognito" }),
        ("msedgehtm", Private { name: "Edge", window: "InPrivate", flag: "--inprivate" }),
        ("firefoxurl", Private { name: "Firefox", window: "private", flag: "-private-window" }),
        ("bravehtml", Private { name: "Brave", window: "private", flag: "--incognito" }),
        ("opera", Private { name: "Opera", window: "private", flag: "--private" }),
        ("vivaldihtm", Private { name: "Vivaldi", window: "private", flag: "--incognito" }),
    ];
    known.iter().find(|(prefix, _)| id.starts_with(prefix)).map(|(_, p)| *p)
}

/// The program in a registry `shell\open\command` value, e.g.
/// `"C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1`.
pub fn exe_from_command(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let exe = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.split_whitespace().next()?,
    };
    (!exe.is_empty()).then(|| PathBuf::from(exe))
}

/// Edge ships with Windows 11: the fallback when the default browser is unknown.
const EDGE: Private = Private { name: "Edge", window: "InPrivate", flag: "--inprivate" };

#[cfg(windows)]
fn default_browser() -> Option<(Private, PathBuf)> {
    let prog_id = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice")
        .ok()?
        .get_string("ProgId")
        .ok()?;
    let private = private_for_prog_id(&prog_id)?;
    let command = windows_registry::CLASSES_ROOT
        .open(format!(r"{prog_id}\shell\open\command"))
        .ok()?
        .get_string("")
        .ok()?;
    let exe = exe_from_command(&command).filter(|p| p.is_file())?;
    Some((private, exe))
}

#[cfg(not(windows))]
fn default_browser() -> Option<(Private, PathBuf)> {
    None
}

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| Path::new(&root).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

/// Opens `url` in a private window of the default browser (else Edge
/// InPrivate). Returns how it was opened, e.g. "a Chrome incognito window".
pub fn open(url: &str) -> Result<String, String> {
    if bhippi_protocol::hands_tied() {
        return Err("nothing is opened in this run".into());
    }
    let (private, exe) = default_browser()
        .or_else(|| edge().map(|exe| (EDGE, exe)))
        .ok_or_else(|| "no browser with a private window was found".to_string())?;
    std::process::Command::new(&exe)
        .arg(private.flag)
        .arg(url)
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", private.name))?;
    Ok(format!("a {} {} window", private.name, private.window))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_browsers_get_their_private_switch() {
        assert_eq!(private_for_prog_id("ChromeHTML").map(|p| p.flag), Some("--incognito"));
        assert_eq!(private_for_prog_id("MSEdgeHTM").map(|p| p.flag), Some("--inprivate"));
        assert_eq!(
            private_for_prog_id("FirefoxURL-308046B0AF4A39CB").map(|p| p.flag),
            Some("-private-window")
        );
        assert_eq!(private_for_prog_id("BraveHTML").map(|p| p.name), Some("Brave"));
        assert_eq!(private_for_prog_id("SomethingElse"), None);
    }

    #[test]
    fn the_program_is_read_from_the_open_command() {
        assert_eq!(
            exe_from_command(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#
            ),
            Some(PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"))
        );
        assert_eq!(
            exe_from_command(r"C:\Apps\browser.exe %1"),
            Some(PathBuf::from(r"C:\Apps\browser.exe"))
        );
        assert_eq!(exe_from_command("  "), None);
    }
}
