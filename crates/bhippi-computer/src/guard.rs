//! The guard rails' pure logic: the triple-Esc stop, the allow-list of apps
//! computer use may act on, the checks run on the target window before
//! every input, and the mapping from screenshot pixels to screen pixels.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

/// Esc presses that stop computer use.
pub const ESC_PRESSES: usize = 3;
/// …within this long.
pub const ESC_WINDOW: Duration = Duration::from_millis(1500);

/// Counts Esc presses; three within 1.5 s means stop.
#[derive(Debug, Clone)]
pub struct TripleEsc {
    presses: VecDeque<Instant>,
    count: usize,
    window: Duration,
}

impl Default for TripleEsc {
    fn default() -> Self {
        Self::new(ESC_PRESSES, ESC_WINDOW)
    }
}

impl TripleEsc {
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
    /// The user stopped computer use for this run.
    Stopped,
    NoWindow,
    NotAllowed(String),
    Elevated(String),
    Password,
    Sensitive,
    NeedScreenshot,
    OffScreen,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => write!(
                f,
                "Computer use is off. The user can turn it on in Settings › Computer use."
            ),
            Self::Stopped => write!(
                f,
                "The user stopped computer use for this run (Esc ×3 or \"Chamunda end\"). Do not \
                 try again in this run; tell the user what is left and let them continue."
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
                 input into elevated windows, and Bhippi never acts on them; ask the user to do \
                 this step."
            ),
            Self::Password => write!(
                f,
                "The focused field is a password field. Computer use never types passwords; ask \
                 the user to type it."
            ),
            Self::Sensitive => write!(
                f,
                "That text looks like a card number. Computer use never types payment details; \
                 ask the user to type it."
            ),
            Self::NeedScreenshot => write!(
                f,
                "Take computer_screenshot first: coordinates are pixels of the latest screenshot."
            ),
            Self::OffScreen => write!(f, "That point is outside the latest screenshot."),
        }
    }
}

/// The checks before every input action: an allowed app, not elevated.
pub fn check_target(target: Option<&Target>, allow: &AllowList) -> Result<(), Refusal> {
    let target = target.ok_or(Refusal::NoWindow)?;
    let exe = target.exe.as_deref().ok_or_else(|| Refusal::Elevated("That window".into()))?;
    let name = exe_key(exe).unwrap_or_else(|| exe.to_string());
    if !allow.allows(exe) {
        return Err(Refusal::NotAllowed(name));
    }
    if target.elevated != Some(false) {
        return Err(Refusal::Elevated(name));
    }
    Ok(())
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
    fn three_quick_escapes_stop() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut esc = TripleEsc::default();
        assert!(!esc.press(t0));
        assert!(!esc.press(t0 + ms(400)));
        assert!(esc.press(t0 + ms(900)));
        // Counting starts over.
        assert!(!esc.press(t0 + ms(1000)));
        // Too slow: the first press has expired by the third.
        let mut esc = TripleEsc::default();
        assert!(!esc.press(t0));
        assert!(!esc.press(t0 + ms(1000)));
        assert!(!esc.press(t0 + ms(1600)));
        // …but the last two plus a quick fourth make three.
        assert!(esc.press(t0 + ms(1700)));
        let mut esc = TripleEsc::default();
        esc.press(t0);
        esc.press(t0 + ms(10));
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
        let target = |exe: Option<&str>, elevated| Target {
            exe: exe.map(String::from),
            elevated,
            title: "Untitled".into(),
        };
        assert_eq!(check_target(None, &allow), Err(Refusal::NoWindow));
        assert!(
            check_target(Some(&target(Some(r"C:\Windows\notepad.exe"), Some(false))), &allow)
                .is_ok()
        );
        assert_eq!(
            check_target(Some(&target(Some(r"C:\x\cmd.exe"), Some(false))), &allow),
            Err(Refusal::NotAllowed("cmd.exe".into()))
        );
        assert!(matches!(
            check_target(Some(&target(Some("notepad.exe"), Some(true))), &allow),
            Err(Refusal::Elevated(_))
        ));
        // Unknown elevation or an unreadable process is treated as elevated.
        assert!(matches!(
            check_target(Some(&target(Some("notepad.exe"), None)), &allow),
            Err(Refusal::Elevated(_))
        ));
        assert!(matches!(
            check_target(Some(&target(None, Some(false))), &allow),
            Err(Refusal::Elevated(_))
        ));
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
        let shot = (1280, 720);
        let screen = (3840, 2160);
        assert_eq!(to_screen((0., 0.), shot, (0, 0), screen), Some((1, 1)));
        assert_eq!(to_screen((640., 360.), shot, (0, 0), screen), Some((1921, 1081)));
        assert_eq!(to_screen((1279., 719.), shot, (0, 0), screen), Some((3838, 2158)));
        assert_eq!(to_screen((1280., 10.), shot, (0, 0), screen), None);
        assert_eq!(to_screen((-1., 10.), shot, (0, 0), screen), None);
        assert_eq!(to_screen((f64::NAN, 10.), shot, (0, 0), screen), None);
        assert_eq!(to_screen((10., 10.), (100, 100), (-1920, 0), (100, 100)), Some((-1910, 10)));
        assert_eq!(to_absolute((0, 0), (1920, 1080)), (0, 0));
        assert_eq!(to_absolute((1919, 1079), (1920, 1080)), (65535, 65535));
        let (mx, my) = to_absolute((960, 540), (1920, 1080));
        assert!((mx - 32784).abs() <= 20 && (my - 32798).abs() <= 40, "{mx} {my}");
    }
}
