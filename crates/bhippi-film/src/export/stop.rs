//! Why something was not finished.

use std::io::{self, ErrorKind};
use std::path::Path;

use bhippi_geom::CommandError;

use super::hear::stopped;
use crate::reader::{name_of, trouble};

/// Why a file is not made, or not yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// It was stopped, or there are no more pictures: who drew them says why.
    End,
    /// This encoder does not do it. Another one may.
    Refused(String),
    /// Something of it is of no use and gone now: once more.
    Again,
    /// Another file of the same run makes the same pieces just now.
    Later,
    /// It has so many bytes, and that is too much.
    Large(u64),
    Failed(CommandError),
}

impl From<CommandError> for Stop {
    fn from(e: CommandError) -> Self {
        if e.code == stopped().code { Self::End } else { Self::Failed(e) }
    }
}

/// Something of the system does not work.
pub fn cannot(what: &str, why: &str) -> CommandError {
    let message = format!("{what}: {}.", why.trim().trim_end_matches('.'));
    trouble("cannot_pack", Path::new("export"), message, "Try another kind of file.")
}

/// Why a file cannot be written, and what helps.
pub fn unwritten(path: &Path, e: &io::Error) -> CommandError {
    let folder = path.parent().unwrap_or(path).display();
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge => trouble(
            "disk_full",
            path,
            format!("There is no room left for it in {folder}."),
            "Make some room there, then go on: what is finished is not made again.",
        ),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => trouble(
            "cannot_write",
            path,
            format!("Nothing may be written to {folder}."),
            "Choose another folder, or close the program that uses the file.",
        ),
        _ => trouble(
            "cannot_write",
            path,
            format!("{} cannot be written: {e}.", name_of(path)),
            "Choose another folder.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_is_said_clearly() {
        let full = unwritten(Path::new("D:/out/a.mp4"), &ErrorKind::StorageFull.into());
        assert_eq!(
            (full.code, &*full.message),
            ("disk_full", "There is no room left for it in D:/out.")
        );
        assert_eq!(
            unwritten(Path::new("a"), &ErrorKind::PermissionDenied.into()).code,
            "cannot_write"
        );
        assert_eq!(Stop::from(stopped()), Stop::End);
        assert_eq!(cannot("It fails", "Odd. ").message, "It fails: Odd.");
    }
}
