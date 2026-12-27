//! The ways out of the app: links, system dialogs, the clipboard. Every
//! one goes through here, so a run whose hands are tied
//! ([`bhippi_protocol::hands_tied`]) can press any button safely.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bhippi_protocol::hands_tied;
use futures::channel::oneshot;
use gpui::{App, ClipboardItem, PathPromptOptions, SharedString};

type Asked<T> = oneshot::Receiver<gpui::Result<Option<T>>>;

/// A dialog the user closed without an answer.
fn no_answer<T>() -> Asked<T> {
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(Ok(None));
    rx
}

pub fn open_url(cx: &App, url: &str) {
    if !hands_tied() {
        cx.open_url(url);
    }
}

/// The files a run with tied hands picks in the dialog of the system, with
/// `|` between them. Without it the dialog is closed at once.
const PICKS: &str = "BHIPPI_SMOKE_PICK";

pub fn prompt_for_paths(cx: &App, options: PathPromptOptions) -> Asked<Vec<PathBuf>> {
    if !hands_tied() {
        return cx.prompt_for_paths(options);
    }
    let Some(picks) = std::env::var(PICKS).ok().filter(|p| !p.is_empty()) else {
        return no_answer();
    };
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(Ok(Some(picks.split('|').map(PathBuf::from).collect())));
    rx
}

pub fn prompt_for_new_path(cx: &App, folder: &Path, name: Option<&str>) -> Asked<PathBuf> {
    if hands_tied() { no_answer() } else { cx.prompt_for_new_path(folder, name) }
}

pub fn copy(cx: &App, item: ClipboardItem) {
    if !hands_tied() {
        cx.write_to_clipboard(item);
    }
}

thread_local! {
    /// The copy button pressed last, by its id, and when.
    static COPIED: RefCell<Option<(SharedString, Instant)>> = const { RefCell::new(None) };
}

/// How long a copy button says "Copied".
const SAYS_COPIED: Duration = Duration::from_millis(1600);

/// Copies `text` and has the button `id` say so for a moment.
pub fn copy_saying_so(cx: &mut App, id: &SharedString, text: String) {
    copy(cx, ClipboardItem::new_string(text));
    remember_copied(id.clone());
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAYS_COPIED).await;
        cx.update(|cx| cx.refresh_windows()).ok();
    })
    .detach();
}

fn remember_copied(id: SharedString) {
    COPIED.set(Some((id, Instant::now())));
}

/// Whether the button `id` was pressed a moment ago.
pub fn just_copied(id: &str) -> bool {
    COPIED.with_borrow(|last| {
        last.as_ref().is_some_and(|(of, at)| of.as_ref() == id && at.elapsed() < SAYS_COPIED)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_copy_button_says_copied_and_only_that_one() {
        assert!(!super::just_copied("md-1-copy"));
        super::remember_copied("md-1-copy".into());
        assert!(super::just_copied("md-1-copy"));
        assert!(!super::just_copied("md-2-copy"));
    }

    /// A button that goes around this module could open or overwrite
    /// something of the user's while every button is pressed.
    #[test]
    fn nothing_leaves_the_app_another_way() {
        fn look(dir: &std::path::Path, bad: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    look(&path, bad);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("outside.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let ways = [
                        "open_url(",
                        "prompt_for_paths(",
                        "prompt_for_new_path(",
                        "write_to_clipboard(",
                    ];
                    let around = |l: &&str| ways.iter().any(|w| l.contains(&format!("cx.{w}")));
                    bad.extend(text.lines().filter(around).map(|l| format!("{path:?}: {l}")));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        for dir in ["src", "../../app/src", "../bhippi-editor/src", "../bhippi-terminal/src"] {
            look(&root.join(dir), &mut bad);
        }
        assert!(bad.is_empty(), "use bhippi_ui::outside instead: {bad:#?}");
    }
}
