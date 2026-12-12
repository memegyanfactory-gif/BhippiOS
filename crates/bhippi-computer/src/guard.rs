//! The guard rails' pure logic: the Esc-Esc stop, the allow-list of apps
//! computer use may act on (or "any app"), the checks run on the target
//! window before every input, which actions download or run programs, and
//! the mapping from screenshot pixels to screen pixels.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

/// Esc presses that stop computer use.
pub const ESC_PRESSES: usize = 2;
/// …within this long.
pub const ESC_WINDOW: Duration = Duration::from_millis(1000);

/// Counts Esc presses; two within 1 s means stop.
#[derive(Debug, Clone)]
pub struct EscStop {
    presses: VecDeque<Instant>,
    count: usize,
    window: Duration,
}

impl Default for EscStop {
    fn default() -> Self {
        Self::new(ESC_PRESSES, ESC_WINDOW)
    }
}

impl EscStop {
    pub fn new(count: usize, window: Duration) -> Self {
        Self { presses: VecDeque::new(), count: count.max(1), window }
    }

    /// One press at `at`. True when it completes the run of presses (the
    /// counter then starts over).
    pub fn press(&mut self, at: Instant) -> bool {
        while self.presses.front().is_some_and(|t| at.saturating_duration_since(*t) > self.window) {
            self.presses.pop_front();
        }
        self.presses.push_back(at);
        if self.presses.len() >= self.count {
            self.presses.clear();
            return true;
        }
        false
    }

    pub fn reset(&mut self) {
        self.presses.clear();
    }
}

/// An app's name on the allow-list: the exe's file name, lower case, with
/// `.exe` added when it has no extension. `None` for nothing usable.
pub fn exe_key(name_or_path: &str) -> Option<String> {
    let trimmed = name_or_path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let file = Path::new(trimmed).file_name()?.to_str()?.trim().to_lowercase();
    if file.is_empty() || file == "." || file == ".." {
        return None;
    }
    Some(if Path::new(&file).extension().is_some() { file } else { format!("{file}.exe") })
}

/// The apps (by exe name) computer use may act on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AllowList {
    names: Vec<String>,
}

impl AllowList {
    pub fn new<I: IntoIterator<Item = S>, S: AsRef<str>>(names: I) -> Self {
        let mut list = Self::default();
        for name in names {
            list.add(name.as_ref());
        }
        list
    }

    /// From the saved setting (a JSON array of names); anything else is empty.
    pub fn from_json(text: &str) -> Self {
        let names: Vec<String> = serde_json::from_str(text).unwrap_or_default();
        Self::new(names)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.names).unwrap_or_else(|_| "[]".into())
    }

    /// Adds an app; false when it was there already or is not a name.
    pub fn add(&mut self, name: &str) -> bool {
        match exe_key(name) {
            Some(key) if !self.names.contains(&key) => {
                self.names.push(key);
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let Some(key) = exe_key(name) else { return false };
        let before = self.names.len();
        self.names.retain(|n| *n != key);
        before != self.names.len()
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Whether the exe (a path or a bare name) is on the list.
    pub fn allows(&self, exe: &str) -> bool {
        exe_key(exe).is_some_and(|key| self.names.contains(&key))
    }
}

/// What is known about the window an action would land in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The owning process's exe path, when it could be read.
    pub exe: Option<String>,
    /// Whether that process runs elevated; `None` when it could not be checked.
    pub elevated: Option<bool>,
    pub title: String,
}

/// Why an action was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Disabled,
    /// The user stopped computer use for this chat (why, e.g. "you moved the mouse").
    Stopped(String),
    /// The user took the mouse back while this chat acted (why, e.g. "you
    /// moved the mouse"): paused until they resume it.
    TookOver(String),
    /// Another chat is in control right now.
    Busy,
    /// The user is using the mouse right now (before the agent acted).
    UserActive,
    NoWindow,
    NotAllowed(String),
    Elevated(String),
    Password,
    Sensitive,
    NeedScreenshot,
    /// The point is outside the latest screenshot (its width and height).
    OffScreen(u32, u32),
    /// A UAC prompt, Ctrl+Alt+Del or the lock screen is up.
    SecureDesktop,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => write!(
                f,
                "Computer use is off for this chat. The user can turn it on in Settings › \
                 Computer use."
            ),
            Self::Stopped(why) => write!(
                f,
                "The user stopped computer use ({why}). It stays off for this chat until they \
                 allow it again; do not retry. Tell the user what is left."
            ),
            Self::TookOver(why) => write!(
                f,
                "The user took the mouse ({why}). Computer use is paused for this chat until they \
                 press Resume; do not retry. Ask the user before going on, and tell them what is \
                 left."
            ),
            Self::Busy => write!(
                f,
                "Another chat is using the computer right now. Wait a minute or ask the user."
            ),
            Self::UserActive => write!(
                f,
                "The user is using the mouse right now. Wait a few seconds, take a new screenshot, \
                 then try again."
            ),
            Self::NoWindow => write!(f, "There is no window there to act on."),
            Self::NotAllowed(exe) => write!(
                f,
                "{exe} is not on the computer-use allow-list. Ask the user to add it in Settings › \
                 Computer use, or to do this step themselves."
            ),
            Self::Elevated(exe) => write!(
                f,
                "{exe} runs as administrator (or could not be checked). Windows blocks simulated \
                 input into elevated windows, and Bhippi does not act on them; ask the user to do \
                 this step."
            ),
            Self::Password => write!(
                f,
                "The focused field is a password field. Computer use does not type passwords; ask \
                 the user to type it."
            ),
            Self::Sensitive => write!(
                f,
                "That text looks like a card number. Computer use does not type payment details; \
                 ask the user to type it."
            ),
            Self::NeedScreenshot => write!(
                f,
                "Take computer_screenshot first: coordinates are pixels of the latest screenshot."
            ),
            Self::OffScreen(w, h) => write!(
                f,
                "That point is outside the latest screenshot ({w}x{h}): x must be 0 to {}, y 0 \
                 to {}.",
                w.saturating_sub(1),
                h.saturating_sub(1)
            ),
            Self::SecureDesktop => write!(
                f,
                "A UAC prompt, Ctrl+Alt+Del or the lock screen is up. Windows lets no app act \
                 there; ask the user to do this step."
            ),
        }
    }
}

/// Which apps computer use may act on, and what it refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Any app, not just the allow-list.
    pub any_app: bool,
    /// Refuse administrator windows, password fields and card numbers (on by default).
    pub refuse_sensitive: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self { any_app: false, refuse_sensitive: true }
    }
}

/// The checks before every input action: an allowed app (or any app),
/// not elevated (unless the user turned that refusal off).
pub fn check_target(
    target: Option<&Target>,
    allow: &AllowList,
    policy: Policy,
) -> Result<(), Refusal> {
    let target = target.ok_or(Refusal::NoWindow)?;
    let Some(exe) = target.exe.as_deref() else {
        // Unreadable processes are usually elevated ones.
        if policy.refuse_sensitive {
            return Err(Refusal::Elevated("That window".into()));
        }
        return if policy.any_app { Ok(()) } else { Err(Refusal::NotAllowed("That app".into())) };
    };
    let name = exe_key(exe).unwrap_or_else(|| exe.to_string());
    if !policy.any_app && !allow.allows(exe) {
        return Err(Refusal::NotAllowed(name));
    }
    if policy.refuse_sensitive && target.elevated != Some(false) {
        return Err(Refusal::Elevated(name));
    }
    Ok(())
}

/// An action that downloads something or runs a program: asked about
/// first unless the user allows it (Any app plus "Allow downloads and
/// running programs").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Risky {
    Run,
    Download,
}

impl Risky {
    pub fn key(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Download => "download",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "run" => Some(Self::Run),
            "download" => Some(Self::Download),
            _ => None,
        }
    }

    /// "run a program" / "download a file".
    pub fn verb(self) -> &'static str {
        match self {
            Self::Run => "run a program",
            Self::Download => "download a file",
        }
    }
}

/// One computer-use input action, for [`risky`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act<'a> {
    Click { count: u32 },
    Type(&'a str),
    Keys(&'a str),
}

/// Consoles and shells: typing there and pressing Enter runs commands.
const SHELLS: [&str; 12] = [
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "windowsterminal.exe",
    "wt.exe",
    "openconsole.exe",
    "conhost.exe",
    "bash.exe",
    "wsl.exe",
    "mintty.exe",
    "git-bash.exe",
    "powershell_ise.exe",
];

/// File types that are programs or archives of them.
const DOWNLOADABLE: [&str; 13] = [
    ".exe", ".msi", ".msix", ".appx", ".zip", ".7z", ".rar", ".iso", ".bat", ".cmd", ".ps1",
    ".dmg", ".jar",
];

/// Whether an action downloads something or runs a program, judged from
/// the action and the window it lands in. A best guess: it catches shells,
/// the Run box (Win+R), Task Manager's "Create new task", installers,
/// opening files in Explorer, Save / download prompts and typed links to
/// programs; it cannot see inside every app.
pub fn risky(act: Act<'_>, exe: Option<&str>, title: &str) -> Option<Risky> {
    let exe = exe.and_then(exe_key).unwrap_or_default();
    let title = title.trim().to_lowercase();
    let shell = SHELLS.contains(&exe.as_str())
        || (exe == "explorer.exe" && title == "run")
        || (exe == "taskmgr.exe" && title.contains("create new task"));
    let installer = exe == "msiexec.exe"
        || exe.contains("setup")
        || exe.contains("install")
        || title.contains("setup wizard")
        || title.ends_with(" setup");
    let saving = title.contains("save as")
        || title.contains("download")
        || title.contains("keep this file")
        || title.contains("save file");
    match act {
        Act::Keys(text) => {
            let combos: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
            let run_box = combos.iter().any(|c| {
                let parts: Vec<&str> = c.split('+').collect();
                parts.iter().any(|p| matches!(*p, "win" | "meta" | "super" | "cmd"))
                    && parts.contains(&"r")
            });
            let enter = combos
                .iter()
                .any(|c| c.split('+').any(|p| matches!(p, "enter" | "return" | "kp_enter")));
            if run_box || (enter && (shell || installer)) {
                Some(Risky::Run)
            } else if enter && saving {
                Some(Risky::Download)
            } else {
                None
            }
        }
        Act::Type(text) => {
            let lower = text.to_lowercase();
            let link = lower.split_whitespace().any(|w| {
                let bare = w.split(['?', '#']).next().unwrap_or(w);
                (w.starts_with("http://") || w.starts_with("https://") || w.starts_with("ftp://"))
                    && DOWNLOADABLE.iter().any(|ext| bare.ends_with(ext))
            });
            if shell {
                Some(Risky::Run)
            } else if link {
                Some(Risky::Download)
            } else {
                None
            }
        }
        Act::Click { count } => {
            if installer || (exe == "explorer.exe" && count >= 2) {
                Some(Risky::Run)
            } else if saving {
                Some(Risky::Download)
            } else {
                None
            }
        }
    }
}

/// Why a computer-use action did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    /// Refused or failed; the text is for the agent.
    Refused(String),
    /// It would download or run something: the user must allow it first.
    NeedsApproval { risky: Risky, what: String },
}

impl std::fmt::Display for ActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(text) => f.write_str(text),
            Self::NeedsApproval { risky, what } => {
                write!(f, "This would {} ({what}); the user has to allow it first.", risky.verb())
            }
        }
    }
}

impl From<Refusal> for ActionError {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal.to_string())
    }
}

impl From<String> for ActionError {
    fn from(text: String) -> Self {
        Self::Refused(text)
    }
}

impl From<&str> for ActionError {
    fn from(text: &str) -> Self {
        Self::Refused(text.to_string())
    }
}

/// A card-number-like run of 13–19 digits (spaces and dashes allowed) that
/// passes the Luhn check.
pub fn looks_like_card_number(text: &str) -> bool {
    let mut digits: Vec<u32> = Vec::new();
    let check = |digits: &[u32]| {
        (13..=19).contains(&digits.len()) && {
            let sum: u32 = digits
                .iter()
                .rev()
                .enumerate()
                .map(
                    |(i, d)| {
                        if i % 2 == 1 { if d * 2 > 9 { d * 2 - 9 } else { d * 2 } } else { *d }
                    },
                )
                .sum();
            sum.is_multiple_of(10)
        }
    };
    for c in text.chars().chain(std::iter::once('x')) {
        match c {
            '0'..='9' => digits.push(c as u32 - '0' as u32),
            ' ' | '-' if !digits.is_empty() => {}
            _ => {
                if check(&digits) {
                    return true;
                }
                digits.clear();
            }
        }
    }
    false
}

/// Screenshot size for a screen, longest edge at most `max_edge`, never upscaled.
pub fn shot_size(screen: (u32, u32), max_edge: u32) -> (u32, u32) {
    let (w, h) = (screen.0.max(1), screen.1.max(1));
    let long = w.max(h);
    if long <= max_edge {
        return (w, h);
    }
    let scale = f64::from(max_edge) / f64::from(long);
    let fit = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    (fit(w), fit(h))
}

/// A point in screenshot pixels to screen pixels (the screen's top-left at
/// `origin`, `screen` pixels across). `None` outside the screenshot.
pub fn to_screen(
    point: (f64, f64),
    shot: (u32, u32),
    origin: (i32, i32),
    screen: (u32, u32),
) -> Option<(i32, i32)> {
    let (x, y) = point;
    if !(x.is_finite() && y.is_finite()) || x < 0. || y < 0. {
        return None;
    }
    if x >= f64::from(shot.0) || y >= f64::from(shot.1) {
        return None;
    }
    let sx = (x + 0.5) * f64::from(screen.0) / f64::from(shot.0);
    let sy = (y + 0.5) * f64::from(screen.1) / f64::from(shot.1);
    let clamp = |v: f64, n: u32| (v.floor() as i64).clamp(0, i64::from(n) - 1) as i32;
    Some((origin.0 + clamp(sx, screen.0), origin.1 + clamp(sy, screen.1)))
}

/// Screen pixels (on the primary monitor) to `SendInput`'s absolute
/// 0–65535 coordinates.
pub fn to_absolute(point: (i32, i32), screen: (u32, u32)) -> (i32, i32) {
    let norm = |v: i32, n: u32| {
        let n = i64::from(n.max(2));
        ((i64::from(v).clamp(0, n - 1) * 65535 + (n - 1) / 2) / (n - 1)) as i32
    };
    (norm(point.0, screen.0), norm(point.1, screen.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_escapes_stop() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut esc = EscStop::default();
        assert!(!esc.press(t0));
        assert!(esc.press(t0 + ms(900)));
        // Counting starts over.
        assert!(!esc.press(t0 + ms(1000)));
        // Too slow: the first press has expired by the second.
        let mut esc = EscStop::default();
        assert!(!esc.press(t0));
        assert!(!esc.press(t0 + ms(1200)));
        // …but that one plus a quick third make two.
        assert!(esc.press(t0 + ms(1700)));
        // Exactly at the edge still counts.
        let mut esc = EscStop::default();
        assert!(!esc.press(t0));
        assert!(esc.press(t0 + ms(1000)));
        let mut esc = EscStop::default();
        esc.press(t0);
        esc.reset();
        assert!(!esc.press(t0 + ms(20)));
    }

    #[test]
    fn allow_list_matches_exe_names() {
        assert_eq!(exe_key(r"C:\Windows\System32\notepad.exe").as_deref(), Some("notepad.exe"));
        assert_eq!(exe_key("Notepad").as_deref(), Some("notepad.exe"));
        assert_eq!(exe_key(" \"CALC.EXE\" ").as_deref(), Some("calc.exe"));
        assert_eq!(exe_key("   "), None);
        let mut list = AllowList::new(["notepad", "C:/Apps/Code.exe"]);
        assert!(!list.add("NOTEPAD.EXE"), "no duplicates");
        assert!(list.allows(r"C:\Windows\notepad.exe"));
        assert!(list.allows("code.exe"));
        assert!(!list.allows("cmd.exe"));
        assert!(!list.allows(""));
        let json = list.to_json();
        assert_eq!(AllowList::from_json(&json), list);
        assert!(list.remove("Code"));
        assert!(!list.allows("code.exe"));
        assert!(AllowList::from_json("not json").is_empty());
    }

    #[test]
    fn targets_must_be_allowed_and_not_elevated() {
        let allow = AllowList::new(["notepad.exe"]);
        let check = |t: Option<&Target>| check_target(t, &allow, Policy::default());
        let target = |exe: Option<&str>, elevated| Target {
            exe: exe.map(String::from),
            elevated,
            title: "Untitled".into(),
        };
        assert_eq!(check(None), Err(Refusal::NoWindow));
        assert!(check(Some(&target(Some(r"C:\Windows\notepad.exe"), Some(false)))).is_ok());
        assert_eq!(
            check(Some(&target(Some(r"C:\x\cmd.exe"), Some(false)))),
            Err(Refusal::NotAllowed("cmd.exe".into()))
        );
        assert!(matches!(
            check(Some(&target(Some("notepad.exe"), Some(true)))),
            Err(Refusal::Elevated(_))
        ));
        // Unknown elevation or an unreadable process is treated as elevated.
        assert!(matches!(
            check(Some(&target(Some("notepad.exe"), None))),
            Err(Refusal::Elevated(_))
        ));
        assert!(matches!(check(Some(&target(None, Some(false)))), Err(Refusal::Elevated(_))));
    }

    #[test]
    fn any_app_and_the_sensitive_switch() {
        let allow = AllowList::default();
        let t = |exe: Option<&str>, elevated| Target {
            exe: exe.map(String::from),
            elevated,
            title: "x".into(),
        };
        let any = Policy { any_app: true, refuse_sensitive: true };
        assert!(check_target(Some(&t(Some("cmd.exe"), Some(false))), &allow, any).is_ok());
        assert!(matches!(
            check_target(Some(&t(Some("cmd.exe"), Some(true))), &allow, any),
            Err(Refusal::Elevated(_))
        ));
        assert!(matches!(
            check_target(Some(&t(None, None)), &allow, any),
            Err(Refusal::Elevated(_))
        ));
        let loose = Policy { any_app: true, refuse_sensitive: false };
        assert!(check_target(Some(&t(Some("cmd.exe"), Some(true))), &allow, loose).is_ok());
        assert!(check_target(Some(&t(None, None)), &allow, loose).is_ok());
        // The allow-list still applies without Any app, even with the refusal off.
        let listed = Policy { any_app: false, refuse_sensitive: false };
        assert!(matches!(
            check_target(Some(&t(Some("cmd.exe"), Some(false))), &allow, listed),
            Err(Refusal::NotAllowed(_))
        ));
        assert_eq!(check_target(None, &allow, loose), Err(Refusal::NoWindow));
    }

    #[test]
    fn downloads_and_running_programs_are_spotted() {
        let r = |act, exe: &str, title: &str| risky(act, Some(exe), title);
        assert_eq!(r(Act::Keys("win+r"), "notepad.exe", "Untitled"), Some(Risky::Run));
        assert_eq!(r(Act::Keys("ctrl+s"), "notepad.exe", "Untitled"), None);
        assert_eq!(r(Act::Type("dir"), "cmd.exe", "Command Prompt"), Some(Risky::Run));
        assert_eq!(r(Act::Keys("enter"), r"C:\x\WindowsTerminal.exe", "pwsh"), Some(Risky::Run));
        assert_eq!(r(Act::Type("calc"), "explorer.exe", "Run"), Some(Risky::Run));
        assert_eq!(r(Act::Type("notes"), "explorer.exe", "Documents"), None);
        assert_eq!(r(Act::Click { count: 2 }, "explorer.exe", "Downloads"), Some(Risky::Run));
        assert_eq!(r(Act::Click { count: 1 }, "chrome.exe", "Save As"), Some(Risky::Download));
        assert_eq!(r(Act::Keys("enter"), "chrome.exe", "Save As"), Some(Risky::Download));
        assert_eq!(r(Act::Click { count: 1 }, "msiexec.exe", "Installer"), Some(Risky::Run));
        assert_eq!(r(Act::Click { count: 1 }, "chrome.exe", "News"), None);
        assert_eq!(
            r(Act::Type("https://example.com/tool-setup.exe?x=1"), "chrome.exe", "New tab"),
            Some(Risky::Download)
        );
        assert_eq!(r(Act::Type("https://example.com/docs"), "chrome.exe", "New tab"), None);
        assert_eq!(risky(Act::Type("hi"), None, ""), None);
        assert_eq!(Risky::parse(Risky::Download.key()), Some(Risky::Download));
    }

    #[test]
    fn card_numbers_are_spotted() {
        assert!(looks_like_card_number("4111 1111 1111 1111"));
        assert!(looks_like_card_number("pay with 5500-0000-0000-0004 now"));
        assert!(!looks_like_card_number("4111 1111 1111 1112"), "fails Luhn");
        assert!(!looks_like_card_number("call 555 0100"));
        assert!(!looks_like_card_number("Order 123456"));
        assert!(!looks_like_card_number("hello world"));
    }

    #[test]
    fn screenshot_coordinates_scale_to_the_screen() {
        assert_eq!(shot_size((3840, 2160), 1280), (1280, 720));
        assert_eq!(shot_size((1080, 1920), 1280), (720, 1280));
        assert_eq!(shot_size((1024, 768), 1280), (1024, 768), "never upscaled");
        // The agent's edge (`SHOT_EDGE`, 1,568 px).
        assert_eq!(shot_size((3840, 2160), 1568), (1568, 882));
        assert_eq!(shot_size((2560, 1440), 1568), (1568, 882));
        assert_eq!(shot_size((1920, 1080), 1568), (1568, 882));
        assert_eq!(shot_size((1080, 1920), 1568), (882, 1568));
        assert_eq!(shot_size((3440, 1440), 1568), (1568, 656));
        assert_eq!(shot_size((1366, 768), 1568), (1366, 768), "never upscaled");
        assert_eq!(shot_size((1568, 1000), 1568), (1568, 1000), "exactly the edge");
        let shot = (1280, 720);
        let screen = (3840, 2160);
        assert_eq!(to_screen((0., 0.), shot, (0, 0), screen), Some((1, 1)));
        assert_eq!(to_screen((640., 360.), shot, (0, 0), screen), Some((1921, 1081)));
        assert_eq!(to_screen((1279., 719.), shot, (0, 0), screen), Some((3838, 2158)));
        assert_eq!(to_screen((1280., 10.), shot, (0, 0), screen), None);
        assert_eq!(to_screen((-1., 10.), shot, (0, 0), screen), None);
        assert_eq!(to_screen((f64::NAN, 10.), shot, (0, 0), screen), None);
        let off = Refusal::OffScreen(1568, 882).to_string();
        assert!(off.contains("1568x882") && off.contains("0 to 1567"), "{off}");
        assert_eq!(to_screen((10., 10.), (100, 100), (-1920, 0), (100, 100)), Some((-1910, 10)));
        assert_eq!(to_absolute((0, 0), (1920, 1080)), (0, 0));
        assert_eq!(to_absolute((1919, 1079), (1920, 1080)), (65535, 65535));
        let (mx, my) = to_absolute((960, 540), (1920, 1080));
        assert!((mx - 32784).abs() <= 20 && (my - 32798).abs() <= 40, "{mx} {my}");
    }
}
