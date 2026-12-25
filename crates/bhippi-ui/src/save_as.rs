//! "Save as…": a copy of a file (a picture or video from the chat) wherever
//! the user wants it, through the system's save dialog.
use gpui::{App, AppContext as _, Task};
use std::path::{Path, PathBuf};

/// Where the dialog opens: the user's Downloads folder when there is one.
fn start_folder() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    let home = home.map(PathBuf::from).unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// The chosen path with the source's ending when the user typed none
/// ("holiday" for a PNG becomes "holiday.png").
pub fn with_ending(mut chosen: PathBuf, source: &Path) -> PathBuf {
    if chosen.extension().is_none()
        && let Some(ending) = source.extension()
    {
        chosen.set_extension(ending);
    }
    chosen
}

/// Asks where to save a copy of `source` and copies it there. `None` when
/// the user closed the dialog; else the new file, or why it failed.
pub fn save_copy(source: PathBuf, cx: &mut App) -> Task<Option<Result<PathBuf, String>>> {
    let name = source.file_name().map(|n| n.to_string_lossy().into_owned());
    let asked = crate::outside::prompt_for_new_path(cx, &start_folder(), name.as_deref());
    cx.background_spawn(async move {
        let chosen = asked.await.ok().and_then(Result::ok).flatten()?;
        let target = with_ending(chosen, &source);
        // Saving over itself would empty the file.
        if target == source {
            return Some(Ok(target));
        }
        Some(match std::fs::copy(&source, &target) {
            Ok(_) => Ok(target),
            Err(e) => Err(format!("Could not save {}: {e}", target.display())),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_without_an_ending_gets_the_sources() {
        let source = Path::new("C:/out/cover.png");
        assert_eq!(with_ending("D:/x/holiday".into(), source), PathBuf::from("D:/x/holiday.png"));
        assert_eq!(
            with_ending("D:/x/holiday.jpg".into(), source),
            PathBuf::from("D:/x/holiday.jpg")
        );
        assert_eq!(with_ending("D:/x/a".into(), Path::new("noending")), PathBuf::from("D:/x/a"));
    }
}
