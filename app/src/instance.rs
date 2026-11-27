//! One Bhippi per data folder. A second launch (clicking a notification,
//! the Start menu while Bhippi runs, a `bhippi://` link) hands its
//! arguments to the running app over a named pipe and exits; the running
//! app then comes forward and does what they ask (open that chat).
//!
//! The pipe is local to this user's session (`PIPE_REJECT_REMOTE_CLIENTS`,
//! default security: this user and administrators), carries at most 64 KB
//! of JSON (a list of strings), and only [`parse_activation`]'s narrow
//! commands are acted on.

use std::path::Path;

/// What a launch asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activation {
    /// Show this chat (a notification was clicked).
    OpenChat(String),
    /// Just come forward.
    Show,
    /// Nothing to show: a sign-in start ([`BACKGROUND_ARG`]) while Bhippi
    /// already runs.
    Stay,
}

/// The Run command's argument: start straight to the notification area,
/// with no window and no splash.
pub const BACKGROUND_ARG: &str = "--background";

/// Whether a launch asked to start in the notification area.
pub fn is_background(args: &[String]) -> bool {
    args.iter().any(|a| a == BACKGROUND_ARG)
}

/// The URL scheme notifications launch Bhippi with.
pub const SCHEME: &str = "bhippi";

/// `bhippi://chat/<id>`: what a chat's notification opens.
pub fn chat_url(chat_id: &str) -> String {
    format!("{SCHEME}://chat/{chat_id}")
}

/// Reads a launch's arguments (without the program name).
pub fn parse_activation(args: &[String]) -> Activation {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--open-chat" {
            if let Some(id) = iter.next().filter(|id| valid_id(id)) {
                return Activation::OpenChat(id.clone());
            }
            continue;
        }
        if let Some(id) = chat_from_url(arg) {
            return Activation::OpenChat(id);
        }
    }
    if is_background(args) { Activation::Stay } else { Activation::Show }
}

/// `bhippi://chat/<id>` (a trailing `/` and a query are ignored).
fn chat_from_url(arg: &str) -> Option<String> {
    let rest = arg.trim().trim_matches('"');
    let rest = strip_prefix_ci(rest, &format!("{SCHEME}://"))?;
    let rest = strip_prefix_ci(rest, "chat/")?;
    let id = rest.split(['?', '#']).next()?.trim_end_matches('/');
    valid_id(id).then(|| id.to_string())
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    (text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix))
        .then(|| &text[prefix.len()..])
}

/// Chat ids are uuids; anything else is ignored.
fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The most a forwarded message may be.
pub const MAX_MESSAGE: usize = 64 * 1024;

pub fn encode(args: &[String]) -> Vec<u8> {
    serde_json::to_vec(args).unwrap_or_default()
}

/// A forwarded message, or `None` when it is not a short list of strings.
pub fn decode(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() > MAX_MESSAGE {
        return None;
    }
    let args: Vec<String> = serde_json::from_slice(bytes).ok()?;
    (args.len() <= 32).then_some(args)
}

/// The pipe and mutex name for a data folder (two data folders are two apps).
pub fn instance_name(data_dir: &Path) -> String {
    let text = data_dir.to_string_lossy().to_lowercase();
    // FNV-1a, enough to tell folders apart.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("BhippiOS-{hash:016x}")
}

/// How this process should go on.
pub enum Instance {
    /// The first Bhippi: forwarded launches arrive on the receiver.
    Primary(async_channel::Receiver<Vec<String>>),
    /// Another Bhippi has the arguments now; exit.
    Forwarded,
}

/// Becomes the one Bhippi for `data_dir`, or hands `args` to the one that is.
#[cfg(windows)]
pub fn claim(data_dir: &Path, args: &[String]) -> Instance {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;

    let name = instance_name(data_dir);
    // SAFETY: a named mutex owned by this process for its whole life (the
    // handle is never closed, so the name stays taken until exit).
    let created = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}"))) };
    let first = match created {
        Ok(_) => {
            // SAFETY: reads this thread's last error, set by CreateMutexW.
            let error = unsafe { GetLastError() };
            error != ERROR_ALREADY_EXISTS
        }
        // Cannot tell: run normally.
        Err(_) => true,
    };
    let pipe = format!(r"\\.\pipe\{name}");
    // A new version started by the update guard runs while the old one is
    // still quitting: it must not hand its start to that one.
    let updating = args.iter().any(|a| a == bhippi_updater::apply::UPDATED_ARG);
    // When the other one is starting or stuck, run normally rather than not at all.
    if !first && !updating && forward(&pipe, args) {
        return Instance::Forwarded;
    }
    let (tx, rx) = async_channel::unbounded();
    let started =
        std::thread::Builder::new().name("single-instance".into()).spawn(move || serve(&pipe, &tx));
    if let Err(err) = started {
        eprintln!("could not listen for other launches: {err}");
    }
    Instance::Primary(rx)
}

#[cfg(not(windows))]
pub fn claim(_data_dir: &Path, _args: &[String]) -> Instance {
    Instance::Primary(async_channel::unbounded().1)
}

/// Writes `args` into the running app's pipe, retrying for about 3 s.
#[cfg(windows)]
fn forward(pipe: &str, args: &[String]) -> bool {
    use std::io::Write;
    let message = encode(args);
    for _ in 0..30 {
        if let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(pipe) {
            return file.write_all(&message).and_then(|()| file.flush()).is_ok();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// Accepts one launch after another and passes each on.
#[cfg(windows)]
fn serve(pipe: &str, tx: &async_channel::Sender<Vec<String>>) {
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::core::HSTRING;

    let name = HSTRING::from(pipe);
    loop {
        // SAFETY: plain Win32 calls on a handle this loop owns and closes.
        let handle = unsafe {
            CreateNamedPipeW(
                &name,
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                0,
                MAX_MESSAGE as u32,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            eprintln!("could not open the single-instance pipe");
            return;
        }
        let connected = match unsafe { ConnectNamedPipe(handle, None) } {
            Ok(()) => true,
            Err(err) => err.code() == ERROR_PIPE_CONNECTED.to_hresult(),
        };
        let mut message = Vec::new();
        if connected {
            let mut buffer = [0u8; 4096];
            loop {
                let mut read = 0u32;
                let ok = unsafe { ReadFile(handle, Some(&mut buffer), Some(&mut read), None) };
                if ok.is_err() || read == 0 {
                    break;
                }
                message.extend_from_slice(&buffer[..read as usize]);
                if message.len() > MAX_MESSAGE {
                    break;
                }
            }
        }
        unsafe {
            let _ = DisconnectNamedPipe(handle);
            let _ = CloseHandle(handle);
        }
        if let Some(args) = decode(&message)
            && tx.send_blocking(args).is_err()
        {
            return;
        }
    }
}

/// Registers `bhippi://` for this user (HKCU), pointing at this exe, so
/// notifications can open a chat. Done before the first notification.
#[cfg(windows)]
pub fn register_scheme() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\{SCHEME}"))
        .map_err(|e| e.message().to_string())?;
    root.set_string("", "URL:Bhippi OS").map_err(|e| e.message().to_string())?;
    root.set_string("URL Protocol", "").map_err(|e| e.message().to_string())?;
    let command = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\{SCHEME}\shell\open\command"))
        .map_err(|e| e.message().to_string())?;
    let wanted = format!("\"{}\" \"%1\"", exe.display());
    if command.get_string("").ok().as_deref() != Some(wanted.as_str()) {
        command.set_string("", &wanted).map_err(|e| e.message().to_string())?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn register_scheme() -> Result<(), String> {
    Err("only on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn notification_links_open_their_chat() {
        let id = "0b3f6c2e-1d2a-4f7b-9a51-3c1e2d4f5a6b";
        assert_eq!(parse_activation(&args(&[&chat_url(id)])), Activation::OpenChat(id.into()));
        assert_eq!(
            parse_activation(&args(&[&format!("BHIPPI://Chat/{id}/?from=toast")])),
            Activation::OpenChat(id.into())
        );
        assert_eq!(parse_activation(&args(&["--open-chat", id])), Activation::OpenChat(id.into()));
        assert_eq!(
            parse_activation(&args(&[&format!("\"bhippi://chat/{id}\"")])),
            Activation::OpenChat(id.into())
        );
    }

    #[test]
    fn anything_else_just_shows_the_app() {
        assert_eq!(parse_activation(&[]), Activation::Show);
        assert_eq!(parse_activation(&args(&["--updated"])), Activation::Show);
        assert_eq!(parse_activation(&args(&["bhippi://chat/../../etc"])), Activation::Show);
        assert_eq!(parse_activation(&args(&["bhippi://settings"])), Activation::Show);
        assert_eq!(parse_activation(&args(&["--open-chat"])), Activation::Show);
        assert_eq!(parse_activation(&args(&["https://chat/abc"])), Activation::Show);
    }

    #[test]
    fn a_background_start_stays_in_the_notification_area() {
        assert_eq!(parse_activation(&args(&["--background"])), Activation::Stay);
        assert!(is_background(&args(&["--background"])));
        assert!(!is_background(&args(&["--smoke"])));
        // A chat link still opens its chat.
        let id = "0b3f6c2e";
        assert_eq!(
            parse_activation(&args(&["--background", &chat_url(id)])),
            Activation::OpenChat(id.into())
        );
    }

    #[test]
    fn messages_round_trip_and_are_bounded() {
        let sent = args(&["bhippi://chat/abc", "--x"]);
        assert_eq!(decode(&encode(&sent)), Some(sent));
        assert_eq!(decode(b"not json"), None);
        assert_eq!(decode(br#"{"a":1}"#), None);
        assert_eq!(decode(&vec![b' '; MAX_MESSAGE + 1]), None);
        let many: Vec<String> = (0..40).map(|i| i.to_string()).collect();
        assert_eq!(decode(&encode(&many)), None);
    }

    #[test]
    fn each_data_folder_has_its_own_instance() {
        let a = instance_name(Path::new(r"C:\Users\me\AppData\Roaming\BhippiOS"));
        let b = instance_name(Path::new(r"c:\users\ME\appdata\roaming\bhippios"));
        let c = instance_name(Path::new(r"D:\elsewhere"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("BhippiOS-"));
    }
}
