//! Bhippi OS's per-user installer: `BhippiOS-Setup-<version>.exe` is the
//! `bhippi-setup` stub with the portable zip appended ([`payload`]). It
//! installs to `%LOCALAPPDATA%\Programs\Bhippi OS` without admin rights,
//! adds a Start menu shortcut, optionally starts Bhippi at sign-in, and
//! registers an uninstaller under HKCU ([`install`]).

pub mod install;
pub mod payload;
pub mod running;
pub mod system;
