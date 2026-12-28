//! The ways out of the app: links, folders and dialogs of the system, the
//! clipboard, the bin. Every one goes through here, so a run whose hands are
//! tied ([`bhippi_protocol::hands_tied`]) can press any button safely.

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

/// Shows this file in its folder, in the system's own window.
pub fn reveal(cx: &App, path: &Path) {
    if !hands_tied() {
        cx.reveal_path(path);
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

/// What the system calls the place deleted files go to.
pub const BIN: &str = if cfg!(target_os = "macos") { "Trash" } else { "Recycle Bin" };

/// Puts these files into the bin of the system, from where the user can take
/// them back. It waits for the disk, so it is for another thread. A run with
/// tied hands leaves the user's bin alone and uses a folder of its own.
pub fn to_bin(files: &[PathBuf]) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    if hands_tied() {
        let own = std::env::temp_dir().join(format!("bhippi-bin-{}", std::process::id()));
        return into_folder(files, &own);
    }
    bin(files)
}

/// Moves them into a folder, each under a name nobody has there.
fn into_folder(files: &[PathBuf], folder: &Path) -> Result<(), String> {
    let why = |e: std::io::Error| {
        // What it is called by the system, without its number.
        let text = e.to_string();
        format!("It cannot be deleted: {}", text.split(" (os error").next().unwrap_or_default())
    };
    std::fs::create_dir_all(folder).map_err(why)?;
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let named = |n: u32| match (n, name.split_once('.')) {
            (1, _) => folder.join(&name),
            (n, Some((stem, end))) if !stem.is_empty() => folder.join(format!("{stem} {n}.{end}")),
            (n, _) => folder.join(format!("{name} {n}")),
        };
        let to = (1..10_000).map(named).find(|p| !p.exists());
        let to = to.ok_or("It cannot be deleted: its name is taken in the bin.")?;
        let moved = std::fs::rename(file, &to).or_else(|e| match e.kind() {
            // The bin is on another disk.
            std::io::ErrorKind::CrossesDevices => {
                std::fs::copy(file, &to).and_then(|_| std::fs::remove_file(file))
            }
            _ => Err(e),
        });
        moved.map_err(why)?;
    }
    Ok(())
}

#[cfg(windows)]
fn bin(files: &[PathBuf]) -> Result<(), String> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;

    // Whole paths, each with a zero behind it, and one more at the end. Only
    // a whole path goes into the bin; another one would be gone for good.
    let mut names: Vec<u16> = Vec::new();
    for file in files {
        let whole = std::path::absolute(file).map_err(|e| e.to_string())?;
        names.extend(std::os::windows::ffi::OsStrExt::encode_wide(whole.as_os_str()));
        names.push(0);
    }
    names.push(0);
    // Windows asks by itself where there is no bin, as on a stick: there a
    // file would be gone for good.
    let how = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut what = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(names.as_ptr()),
        fFlags: how.0 as u16,
        ..Default::default()
    };
    // SAFETY: the names live until the call is over, and COM is let go only
    // where it was started.
    let done = unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let done = SHFileOperationW(&mut what);
        if started {
            CoUninitialize();
        }
        done
    };
    if done == 0 && !what.fAnyOperationsAborted.as_bool() {
        return Ok(());
    }
    Err(format!("It cannot be deleted: Windows says {done:#x}. Is it open somewhere?"))
}

#[cfg(not(windows))]
fn bin(files: &[PathBuf]) -> Result<(), String> {
    let home = std::env::var_os("HOME").ok_or("It cannot be deleted: there is no home folder.")?;
    let bin = if cfg!(target_os = "macos") { ".Trash" } else { ".local/share/Trash/files" };
    into_folder(files, &Path::new(&home).join(bin))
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

    #[test]
    fn a_name_that_is_taken_in_the_bin_gets_a_number() {
        let root = std::env::temp_dir().join(format!("bhippi-into-bin-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&root).unwrap();
        for _ in 0..2 {
            let files = [root.join("a.video.json"), root.join("notes")];
            files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
            super::into_folder(&files, &bin).unwrap();
        }
        let mut names: Vec<_> = std::fs::read_dir(&bin)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["a 2.video.json", "a.video.json", "notes", "notes 2"]);
        std::fs::remove_dir_all(&root).unwrap();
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
                        "reveal_path(",
                    ];
                    let around = |l: &&str| ways.iter().any(|w| l.contains(&format!("cx.{w}")));
                    bad.extend(text.lines().filter(around).map(|l| format!("{path:?}: {l}")));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        let others = ["bhippi-editor", "bhippi-terminal", "bhippi-video-ui"];
        let others = others.map(|name| format!("../{name}/src"));
        for dir in ["src", "../../app/src"].into_iter().chain(others.iter().map(|d| &**d)) {
            look(&root.join(dir), &mut bad);
        }
        assert!(bad.is_empty(), "use bhippi_ui::outside instead: {bad:#?}");
    }
}
