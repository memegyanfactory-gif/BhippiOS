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

/// An action the user is asked about first. Downloads and program runs
/// ask unless the user allows them (Any app plus "Allow downloads and
/// running programs"); the others (deleting, sending, paying, installing)
/// ask every time, whatever the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Risky {
    Run,
    Download,
    Delete,
    Send,
    Pay,
    Install,
}

impl Risky {
    pub fn key(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Download => "download",
            Self::Delete => "delete",
            Self::Send => "send",
            Self::Pay => "pay",
            Self::Install => "install",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        [Self::Run, Self::Download, Self::Delete, Self::Send, Self::Pay, Self::Install]
            .into_iter()
            .find(|risky| risky.key() == key)
    }

    /// "run a program" / "download a file".
    pub fn verb(self) -> &'static str {
        match self {
            Self::Run => "run a program",
            Self::Download => "download a file",
            Self::Delete => "delete something",
            Self::Send => "send or post something",
            Self::Pay => "pay or buy something",
            Self::Install => "install or remove software",
        }
    }

    /// Asked about at every action: no "always" answer and no setting
    /// switches the card off.
    pub fn every_time(self) -> bool {
        !matches!(self, Self::Run | Self::Download)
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

/// What a short control name ("Send", "Delete forever", "Pay now") says
/// the control does, if that is something to ask about first. Long names
/// (a sentence in a link) are not commands.
pub fn named_action(name: &str) -> Option<Risky> {
    let lower = name.to_lowercase();
    let words: Vec<&str> =
        lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 5 {
        return None;
    }
    let has = |word: &str| words.contains(&word);
    let phrase = |text: &str| lower.contains(text);
    if has("install") || has("uninstall") {
        Some(Risky::Install)
    } else if has("pay")
        || has("buy")
        || has("purchase")
        || has("checkout")
        || has("donate")
        || has("subscribe")
        || phrase("place order")
        || phrase("place your order")
        || phrase("confirm order")
    {
        Some(Risky::Pay)
    } else if has("delete")
        || has("erase")
        || phrase("empty recycle bin")
        || phrase("empty trash")
        || phrase("move to trash")
        || phrase("move to bin")
        || has("permanently")
    {
        Some(Risky::Delete)
    } else if matches!(words[0], "send" | "submit" | "publish" | "post" | "reply" | "tweet") {
        Some(Risky::Send)
    } else {
        None
    }
}

/// Controls that do something when clicked: button, link, list item, menu
/// item, split button.
fn acts(kind: i32) -> bool {
    matches!(kind, 50000 | 50005 | 50007 | 50011 | 50031)
}

/// Where text is written: edit, document.
fn writes(kind: i32) -> bool {
    matches!(kind, 50004 | 50030)
}

/// An item picked in a list, tree or table (a file, a mail, a row).
fn item(kind: i32) -> bool {
    matches!(kind, 50007 | 50008 | 50023 | 50024 | 50028 | 50029 | 50036)
}

/// Whether the window offers a way to send what is being written: an
/// enabled, visible control named like "Send".
pub fn offers_send(controls: &[crate::ui::Control]) -> bool {
    controls.iter().any(|c| {
        acts(c.kind) && c.enabled && !c.offscreen && named_action(&c.name) == Some(Risky::Send)
    })
}

/// What is on screen where an action lands, read at action time.
#[derive(Debug, Clone, Copy, Default)]
pub struct Seen<'a> {
    /// The control under a click, or the focused one for keys and typing.
    pub on: Option<&'a crate::ui::Control>,
    /// The window has a Send control ([`offers_send`]).
    pub send_nearby: bool,
}

/// Whether an action deletes, sends, pays or installs, judged from what
/// it lands on rather than from a list of apps: a click (or Enter / Space)
/// on a control named Send, Delete, Pay or Install; Delete while an item
/// in a list is picked (or in Explorer); Enter while writing in a window
/// that offers Send. A best guess, like [`risky`]: apps that expose no
/// control names are not seen.
pub fn consequential(act: Act<'_>, exe: Option<&str>, seen: Seen<'_>) -> Option<Risky> {
    let on_action = seen.on.filter(|c| acts(c.kind)).and_then(|c| named_action(&c.name));
    let writing = seen.on.is_some_and(|c| writes(c.kind));
    match act {
        Act::Click { .. } => on_action,
        Act::Type(text) => {
            (text.contains('\n') && writing && seen.send_nearby).then_some(Risky::Send)
        }
        Act::Keys(text) => {
            let combos: Vec<Vec<String>> = text
                .split_whitespace()
                .map(|c| c.to_lowercase().split('+').map(str::to_string).collect())
                .collect();
            let pressed = |names: &[&str]| {
                combos.iter().any(|c| c.iter().any(|p| names.contains(&p.as_str())))
            };
            let explorer = exe.and_then(exe_key).is_some_and(|e| e == "explorer.exe");
            if pressed(&["delete", "del"])
                && !writing
                && (seen.on.is_some_and(|c| item(c.kind)) || (seen.on.is_none() && explorer))
            {
                return Some(Risky::Delete);
            }
            if pressed(&["enter", "return"]) {
                if on_action.is_some() {
                    return on_action;
                }
                if writing && seen.send_nearby {
                    return Some(Risky::Send);
                }
            }
            if pressed(&["space", "spacebar"]) {
                return on_action;
            }
            None
        }
    }
}

/// What to ask about before an action, if anything. Deleting, sending,
/// paying and installing win over "runs a program": that one can be allowed
/// for good, and must not carry an Install button through with it.
pub fn risk_of(act: Act<'_>, exe: Option<&str>, title: &str, seen: Seen<'_>) -> Option<Risky> {
    consequential(act, exe, seen).or_else(|| risky(act, exe, title))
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

    fn seen_control(kind: i32, name: &str) -> crate::ui::Control {
        crate::ui::Control {
            kind,
            name: name.into(),
            rect: (0, 0, 10, 10),
            enabled: true,
            focused: false,
            password: false,
            offscreen: false,
        }
    }

    #[test]
    fn control_names_say_what_they_do() {
        for (name, risky) in [
            ("Send", Risky::Send),
            ("Send now", Risky::Send),
            ("Reply all", Risky::Send),
            ("Post", Risky::Send),
            ("Delete", Risky::Delete),
            ("Delete forever", Risky::Delete),
            ("Empty Recycle Bin", Risky::Delete),
            ("Move to Trash", Risky::Delete),
            ("Pay now", Risky::Pay),
            ("Place your order", Risky::Pay),
            ("Buy", Risky::Pay),
            ("Install", Risky::Install),
            ("Uninstall", Risky::Install),
        ] {
            assert_eq!(named_action(name), Some(risky), "{name}");
        }
        for name in [
            "Save",
            "Open",
            "",
            "Resend code later",
            "Sender",
            "Payment history",
            "Read how to delete your account in the help centre today",
        ] {
            assert_eq!(named_action(name), None, "{name}");
        }
    }

    #[test]
    fn deleting_sending_paying_and_installing_are_spotted_from_the_screen() {
        fn on(c: &crate::ui::Control, send_nearby: bool) -> Seen<'_> {
            Seen { on: Some(c), send_nearby }
        }
        let none = Seen::default();
        let click = Act::Click { count: 1 };
        // Any app: what matters is the control the click lands on.
        let send = seen_control(50000, "Send");
        assert_eq!(consequential(click, Some("anymail.exe"), on(&send, true)), Some(Risky::Send));
        let menu_delete = seen_control(50011, "Delete");
        assert_eq!(consequential(click, None, on(&menu_delete, false)), Some(Risky::Delete));
        let pay = seen_control(50005, "Pay now");
        assert_eq!(consequential(click, None, on(&pay, false)), Some(Risky::Pay));
        let save = seen_control(50000, "Save");
        assert_eq!(consequential(click, None, on(&save, false)), None);
        // A text that only mentions deleting is not a command.
        let text = seen_control(50020, "Delete");
        assert_eq!(consequential(click, None, on(&text, false)), None);
        assert_eq!(consequential(click, None, none), None, "nothing readable: no card");

        // Delete on a picked item asks; in a text field it is editing.
        let file = seen_control(50007, "report.docx");
        let keys = |k| Act::Keys(k);
        assert_eq!(consequential(keys("delete"), None, on(&file, false)), Some(Risky::Delete));
        assert_eq!(
            consequential(keys("shift+delete"), None, on(&file, false)),
            Some(Risky::Delete)
        );
        let edit = seen_control(50004, "Message");
        assert_eq!(consequential(keys("delete"), None, on(&edit, true)), None);
        assert_eq!(consequential(keys("ctrl+a backspace"), None, on(&file, false)), None);
        // Explorer with nothing readable still asks; other apps do not.
        assert_eq!(
            consequential(keys("del"), Some(r"C:\Windows\explorer.exe"), none),
            Some(Risky::Delete)
        );
        assert_eq!(consequential(keys("del"), Some("notepad.exe"), none), None);

        // Enter while writing where a Send control is offered sends.
        assert_eq!(consequential(keys("enter"), None, on(&edit, true)), Some(Risky::Send));
        assert_eq!(consequential(keys("ctrl+enter"), None, on(&edit, true)), Some(Risky::Send));
        assert_eq!(consequential(keys("enter"), None, on(&edit, false)), None, "a plain form");
        assert_eq!(consequential(keys("tab"), None, on(&edit, true)), None);
        // Enter or Space on the focused button is a click on it.
        assert_eq!(consequential(keys("enter"), None, on(&send, false)), Some(Risky::Send));
        assert_eq!(
            consequential(keys("space"), None, on(&menu_delete, false)),
            Some(Risky::Delete)
        );
        // Typed text that ends a line sends too; plain text does not.
        assert_eq!(consequential(Act::Type("hi\n"), None, on(&edit, true)), Some(Risky::Send));
        assert_eq!(consequential(Act::Type("hi"), None, on(&edit, true)), None);
        assert_eq!(consequential(Act::Type("hi\n"), None, on(&edit, false)), None);

        let mut grey = seen_control(50000, "Send");
        grey.enabled = false;
        assert!(!offers_send(&[grey, save.clone()]));
        assert!(offers_send(&[save, send]));
        for risky in [Risky::Delete, Risky::Send, Risky::Pay, Risky::Install] {
            assert!(risky.every_time());
            assert_eq!(Risky::parse(risky.key()), Some(risky));
        }
        assert!(!Risky::Run.every_time() && !Risky::Download.every_time());
    }

    #[test]
    fn an_install_button_asks_even_where_running_programs_is_allowed() {
        let install = seen_control(50000, "Install");
        let click = Act::Click { count: 1 };
        let (exe, title) = (Some("setup.exe"), "Example Setup");
        assert_eq!(risky(click, exe, title), Some(Risky::Run));
        let seen = Seen { on: Some(&install), send_nearby: false };
        assert_eq!(risk_of(click, exe, title, seen), Some(Risky::Install));
        assert_eq!(risk_of(click, exe, title, Seen::default()), Some(Risky::Run));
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
