//! One Bhippi per data folder. A second launch (clicking a notification,
//! the Start menu while Bhippi runs, a `bhippi://` link) hands its
//! arguments to the running app over a named pipe and exits; the running
//! app then comes forward and does what they ask (open that chat).
//!
//! The pipe is local to this user's session (`PIPE_REJECT_REMOTE_CLIENTS`,
//! default security: this user and administrators), carries at most 64 KB
//! of JSON (a list of strings), and only [`parse_activation`]'s narrow
//! commands are acted on.
//!
//! `bhippi.exe --quit` (the installer, before it replaces the files) uses
//! the same pipe to make the running app really quit, then waits for it.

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
    /// Really quit, as Ctrl+Q does ([`QUIT_ARG`]: the installer before it
    /// replaces the files). Closing the window only hides it to the
    /// notification area, so `WM_CLOSE` is not enough.
    Quit,
    /// An account's sign-in in Settings › Providers reached its sign-in page
    /// ([`SIGN_IN_ARG`]): offer to open it in a fresh browser.
    SignInUrl { account_id: String, url: String },
}

/// `bhippi.exe --sign-in-url <account id> <url>`: what an agent CLI's
/// browser hand-off is forwarded as (see [`browser_handoff`]).
pub const SIGN_IN_ARG: &str = "--sign-in-url";

/// Set in an account's sign-in terminal, with `BROWSER` pointing at this
/// exe: the CLI then starts `bhippi.exe <url>` instead of the user's own
/// browser (which may already be signed in as someone else), and that launch
/// knows which account the page is for.
pub const SIGN_IN_ACCOUNT_ENV: &str = "BHIPPI_SIGNIN_ACCOUNT";

/// A launch started by an agent CLI as its browser: just `<url>`, a sign-in
/// page, with [`SIGN_IN_ACCOUNT_ENV`] set. Returns what to forward to the
/// running Bhippi. Such a launch never starts the app itself.
pub fn browser_handoff(args: &[String], account_id: Option<&str>) -> Option<Vec<String>> {
    let account_id = account_id.filter(|id| valid_id(id))?;
    let [url] = args else { return None };
    let url = url.trim().trim_matches('"');
    bhippi_terminal::is_sign_in_url(url)
        .then(|| vec![SIGN_IN_ARG.to_string(), account_id.to_string(), url.to_string()])
}

/// `bhippi.exe --quit`: the running Bhippi (for this data folder) quits,
/// and this launch waits up to [`QUIT_WAIT`] for it to be gone. It never
/// starts the app.
pub const QUIT_ARG: &str = "--quit";

/// How long a `--quit` launch waits for the running Bhippi to end.
pub const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a launch asked the running Bhippi to quit.
pub fn is_quit(args: &[String]) -> bool {
    args.iter().any(|a| a == QUIT_ARG)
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
    if is_quit(args) {
        return Activation::Quit;
    }
    if let [flag, account_id, url] = args
        && flag == SIGN_IN_ARG
        && valid_id(account_id)
        && bhippi_terminal::is_sign_in_url(url)
    {
        return Activation::SignInUrl { account_id: account_id.clone(), url: url.clone() };
    }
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
    let (start, rest) = text.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then_some(rest)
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

/// What a `--quit` launch found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitOutcome {
    /// No Bhippi runs for this data folder.
    NotRunning,
    /// It was asked to quit and is gone.
    Quit,
    /// It runs but did not take the request, or is still there after [`QUIT_WAIT`].
    StillRunning,
}

/// Polls `running` every `poll` until it says false or `timeout` has
/// passed; true when it ended in time. `sleep` is injected for tests.
pub fn wait_until_gone(
    timeout: std::time::Duration,
    poll: std::time::Duration,
    mut running: impl FnMut() -> bool,
    mut sleep: impl FnMut(std::time::Duration),
) -> bool {
    let mut waited = std::time::Duration::ZERO;
    loop {
        if !running() {
            return true;
        }
        if waited >= timeout {
            return false;
        }
        sleep(poll);
        waited += poll;
    }
}

/// `bhippi.exe --quit`: forwards the request to the Bhippi that runs for
/// `data_dir` (through the single-instance pipe) and waits for it to exit.
#[cfg(windows)]
pub fn quit_running(data_dir: &Path) -> QuitOutcome {
    let name = instance_name(data_dir);
    if !mutex_exists(&name) {
        return QuitOutcome::NotRunning;
    }
    if !forward(&pipe_name(&name), &[QUIT_ARG.to_string()]) {
        // It may have exited meanwhile.
        return if mutex_exists(&name) {
            QuitOutcome::StillRunning
        } else {
            QuitOutcome::NotRunning
        };
    }
    let gone = wait_until_gone(
        QUIT_WAIT,
        std::time::Duration::from_millis(100),
        || mutex_exists(&name),
        std::thread::sleep,
    );
    if gone { QuitOutcome::Quit } else { QuitOutcome::StillRunning }
}

#[cfg(not(windows))]
pub fn quit_running(_data_dir: &Path) -> QuitOutcome {
    QuitOutcome::NotRunning
}

/// Hands `args` to the Bhippi running for `data_dir`, if one runs; never
/// becomes one. True when it took them.
#[cfg(windows)]
pub fn forward_if_running(data_dir: &Path, args: &[String]) -> bool {
    let name = instance_name(data_dir);
    mutex_exists(&name) && forward(&pipe_name(&name), args)
}

#[cfg(not(windows))]
pub fn forward_if_running(_data_dir: &Path, _args: &[String]) -> bool {
    false
}

/// Whether a Bhippi holds the instance mutex (it lives exactly as long as
/// the process that created it).
#[cfg(windows)]
fn mutex_exists(name: &str) -> bool {
    use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED};
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    use windows::core::HSTRING;
    // SAFETY: opens (and at once closes) a named mutex; nothing is waited on.
    let mutex = HSTRING::from(mutex_name(name));
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &mutex) } {
        Ok(handle) => {
            // SAFETY: the handle was just opened here.
            unsafe {
                let _ = CloseHandle(handle);
            }
            true
        }
        // There, but not ours to open: still running.
        Err(err) => err.code() == E_ACCESSDENIED,
    }
}

/// The single-instance pipe for an instance name.
#[cfg(windows)]
fn pipe_name(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// The single-instance mutex for an instance name (this session only).
#[cfg(windows)]
fn mutex_name(name: &str) -> String {
    format!(r"Local\{name}")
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
    let created = unsafe { CreateMutexW(None, false, &HSTRING::from(mutex_name(&name))) };
    let first = match created {
        Ok(_) => {
            // SAFETY: reads this thread's last error, set by CreateMutexW.
            let error = unsafe { GetLastError() };
            error != ERROR_ALREADY_EXISTS
        }
        // Cannot tell: run normally.
        Err(_) => true,
    };
    let pipe = pipe_name(&name);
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
    fn letters_of_any_width_in_an_argument_are_fine() {
        for arg in ["bhippi:/é/x", "C:\\Bilder\\日本語", "bhippi://chaé", "bhippi://chat/é", "é"]
        {
            assert_eq!(parse_activation(&args(&[arg])), Activation::Show, "{arg}");
        }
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
    fn a_cli_handing_its_sign_in_page_over_reaches_the_running_app() {
        let url = "https://claude.com/cai/oauth/authorize?code=true&client_id=x&state=y";
        let id = "6f1c2e3d-0000-4000-8000-000000000001";
        // The CLI starts `bhippi.exe <url>` (BROWSER) in the sign-in terminal.
        let forwarded = browser_handoff(&args(&[url]), Some(id)).unwrap();
        assert_eq!(forwarded, [SIGN_IN_ARG, id, url]);
        assert_eq!(
            parse_activation(&forwarded),
            Activation::SignInUrl { account_id: id.into(), url: url.into() }
        );
        // Not from a sign-in terminal, not a sign-in page, or more arguments: no hand-off.
        assert_eq!(browser_handoff(&args(&[url]), None), None);
        assert_eq!(browser_handoff(&args(&["https://example.com/"]), Some(id)), None);
        assert_eq!(browser_handoff(&args(&[url, "--x"]), Some(id)), None);
        assert_eq!(browser_handoff(&args(&[url]), Some("../x")), None);
        assert_eq!(
            parse_activation(&args(&[SIGN_IN_ARG, id, "https://example.com/"])),
            Activation::Show
        );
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

    #[test]
    fn quit_is_its_own_request_and_wins() {
        assert_eq!(parse_activation(&args(&["--quit"])), Activation::Quit);
        assert!(is_quit(&args(&["--quit"])));
        assert!(!is_quit(&args(&["--quiet", "--background"])));
        // Whatever else the launch carries, it quits rather than opens.
        let link = chat_url("0b3f6c2e");
        assert_eq!(parse_activation(&args(&[&link, "--quit"])), Activation::Quit);
        assert_eq!(parse_activation(&args(&["--background", "--quit"])), Activation::Quit);
        // Forwarded as-is through the pipe's message format.
        let message = encode(&args(&[QUIT_ARG]));
        assert_eq!(decode(&message).map(|a| parse_activation(&a)), Some(Activation::Quit));
    }

    #[test]
    fn waiting_for_quit_stops_once_gone_or_after_the_timeout() {
        use std::time::Duration;
        let poll = Duration::from_millis(100);
        // Gone after three polls.
        let mut left = 3;
        let mut slept = Duration::ZERO;
        let gone = wait_until_gone(
            QUIT_WAIT,
            poll,
            || {
                left -= 1;
                left >= 0
            },
            |d| slept += d,
        );
        assert!(gone);
        assert_eq!(slept, poll * 3);
        // Never gone: gives up after the timeout, not before.
        let mut slept = Duration::ZERO;
        assert!(!wait_until_gone(QUIT_WAIT, poll, || true, |d| slept += d));
        assert_eq!(slept, QUIT_WAIT);
        // Not running at all: no wait.
        let mut slept = Duration::ZERO;
        assert!(wait_until_gone(QUIT_WAIT, poll, || false, |d| slept += d));
        assert_eq!(slept, Duration::ZERO);
    }

    #[cfg(windows)]
    #[test]
    fn quit_with_nothing_running_returns_at_once() {
        let dir = std::env::temp_dir().join(format!("bhippi-no-instance-{}", std::process::id()));
        let started = std::time::Instant::now();
        assert_eq!(quit_running(&dir), QuitOutcome::NotRunning);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[cfg(windows)]
    #[test]
    fn quit_is_forwarded_through_the_pipe() {
        let pipe = pipe_name(&format!("BhippiOS-test-quit-{}", std::process::id()));
        let (tx, rx) = async_channel::unbounded();
        let server = pipe.clone();
        std::thread::spawn(move || serve(&server, &tx));
        assert!(forward(&pipe, &args(&[QUIT_ARG])));
        let received = rx.recv_blocking().expect("a forwarded launch");
        assert_eq!(parse_activation(&received), Activation::Quit);
    }
}
