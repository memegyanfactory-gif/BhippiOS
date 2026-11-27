//! Makes agent CLIs findable however Bhippi was started.
//!
//! A program started from the Start menu inherits Explorer's environment,
//! which was read when Windows signed in. A CLI installed afterwards (npm's
//! `%APPDATA%\npm`, Claude's native `~\.local\bin`) is in the registry's PATH
//! but not in Explorer's. At startup Bhippi therefore rebuilds PATH from: the
//! PATH it was given, the machine and user PATH from the registry (with
//! `%VAR%` expanded), and the folders the common agent installers use (see
//! [`bhippi_adapters::locate`], which also re-reads all of this at every
//! session start, so this PATH is only what terminals and tools inherit).

/// Rebuilds PATH as described above. Call before any thread starts.
pub fn refresh() {
    if let Some(joined) = bhippi_adapters::locate::merged_process_path() {
        // SAFETY: called at the very start of main, before any other thread
        // exists, so nothing reads the environment concurrently.
        unsafe { std::env::set_var("PATH", joined) };
    }
}
