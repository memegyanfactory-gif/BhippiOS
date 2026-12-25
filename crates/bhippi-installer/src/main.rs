// A GUI program: message boxes only, no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! `BhippiOS-Setup-<version>.exe` and, copied without its payload, the
//! installed `uninstall.exe`.
//!
//! Install: `[--silent] [--dir <folder>] [--start-menu-dir <folder> | --no-shortcut]
//! [--autostart | --no-autostart] [--reg-name <name>] [--launch]`
//!
//! Uninstall: `--uninstall [--silent] [--dir <folder>] [--reg-name <name>]
//! [--remove-data | --keep-data]`
//!
//! Exit codes: 0 done, 1 failed, 2 cancelled. A log goes to
//! `%TEMP%\bhippi-setup.log`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use bhippi_installer::install::{self, APP_NAME, Layout, REG_NAME};
use bhippi_installer::payload;
use bhippi_installer::running::{self, Closing, WindowsProcesses};
use bhippi_installer::system::{Ask, WindowsSystem, ask, error, retry};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
struct Args {
    silent: bool,
    uninstall: bool,
    relocated: bool,
    launch: bool,
    no_shortcut: bool,
    dir: Option<PathBuf>,
    start_menu: Option<PathBuf>,
    autostart: Option<bool>,
    remove_data: Option<bool>,
    reg_name: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--silent" | "/S" | "/quiet" => args.silent = true,
            "--uninstall" => args.uninstall = true,
            "--relocated" => args.relocated = true,
            "--launch" => args.launch = true,
            "--no-shortcut" => args.no_shortcut = true,
            "--autostart" => args.autostart = Some(true),
            "--no-autostart" => args.autostart = Some(false),
            "--remove-data" => args.remove_data = Some(true),
            "--keep-data" => args.remove_data = Some(false),
            "--dir" => args.dir = Some(PathBuf::from(value("--dir")?)),
            "--start-menu-dir" => args.start_menu = Some(PathBuf::from(value("--start-menu-dir")?)),
            "--reg-name" => args.reg_name = Some(value("--reg-name")?),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(args)
}

fn log(line: &str) {
    let path = std::env::temp_dir().join("bhippi-setup.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{}] {line}", std::process::id());
    }
}

fn main() {
    let code = match parse_args() {
        Err(message) => {
            log(&message);
            error("Bhippi OS Setup", &message);
            1
        }
        Ok(args) if args.uninstall => run_uninstall(&args),
        Ok(args) => run_install(&args),
    };
    log(&format!("exit {code}"));
    std::process::exit(code);
}

fn fail(silent: bool, message: &str) -> i32 {
    log(message);
    if !silent {
        error("Bhippi OS Setup", message);
    }
    1
}

fn run_install(args: &Args) -> i32 {
    let Ok(exe) = std::env::current_exe() else { return fail(args.silent, "cannot find myself") };
    let (zip, stub_len) = match payload::open(&exe) {
        Ok(Some(found)) => found,
        Ok(None) => {
            return fail(args.silent, "This setup file has no app inside it. Download it again.");
        }
        Err(err) => return fail(args.silent, &format!("Could not read the setup file: {err}")),
    };
    let Some(install_dir) = args.dir.clone().or_else(install::default_install_dir) else {
        return fail(args.silent, "LOCALAPPDATA is not set");
    };
    let start_menu = if args.no_shortcut {
        None
    } else {
        args.start_menu.clone().or_else(install::default_start_menu)
    };
    let autostart = if args.silent {
        args.autostart.unwrap_or(false)
    } else {
        let go = ask(
            "Bhippi OS Setup",
            &format!(
                "Install {APP_NAME} {VERSION} for you?\n\nFolder: {}\n\nNo administrator rights are needed.",
                install_dir.display()
            ),
            Ask::Question,
        );
        if !go {
            return 2;
        }
        args.autostart.unwrap_or_else(|| {
            ask("Bhippi OS Setup", "Start Bhippi OS when you sign in to Windows?", Ask::Question)
        })
    };
    let layout = Layout {
        install_dir,
        start_menu,
        reg_name: args.reg_name.clone().unwrap_or_else(|| REG_NAME.into()),
        autostart,
    };
    // A running Bhippi first quits (closing its window only hides it).
    if let Some(code) = close_running_bhippi(&layout.install_dir, args.silent) {
        return code;
    }
    log(&format!("installing {VERSION} to {}", layout.install_dir.display()));
    let done = install::install(zip, &layout, VERSION, &WindowsSystem, |out| {
        payload::write_stub(&exe, Some(stub_len), out)
    });
    if let Err(err) = done {
        return fail(args.silent, &format!("Bhippi OS could not be installed: {err}"));
    }
    log("installed");
    let launch = if args.silent {
        args.launch
    } else {
        ask("Bhippi OS Setup", "Bhippi OS is installed. Open it now?", Ask::Question)
    };
    if launch {
        let _ = Command::new(layout.exe()).current_dir(&layout.install_dir).spawn();
    }
    0
}

/// Asks a Bhippi running from `install_dir` to quit and waits for it.
/// `None` to go on; otherwise the exit code. If it does not quit, the user
/// is asked to quit it and retry; silent setup fails. Nothing is killed.
fn close_running_bhippi(install_dir: &Path, silent: bool) -> Option<i32> {
    loop {
        match running::close_running(&WindowsProcesses, install_dir, running::QUIT_WAIT) {
            Closing::NotRunning => return None,
            Closing::Quit => {
                log("the running Bhippi OS quit");
                return None;
            }
            Closing::StillRunning(left) => {
                let list =
                    left.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
                log(&format!("still running after {} s: {list}", running::QUIT_WAIT.as_secs()));
                let message = format!(
                    "Bhippi OS is still running and did not quit within {} seconds.\n\n\
                     Quit it (Ctrl+Q, or right-click its icon by the clock and choose Quit), \
                     then {}.",
                    running::QUIT_WAIT.as_secs(),
                    if silent { "run setup again" } else { "choose Retry" }
                );
                if silent {
                    return Some(fail(true, &message));
                }
                if !retry("Bhippi OS Setup", &message) {
                    return Some(2);
                }
            }
        }
    }
}

fn inside(path: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    lower(path).starts_with(&lower(dir))
}

fn run_uninstall(args: &Args) -> i32 {
    let Ok(exe) = std::env::current_exe() else { return fail(args.silent, "cannot find myself") };
    let Some(dir) = args.dir.clone().or_else(|| exe.parent().map(Path::to_path_buf)) else {
        return fail(args.silent, "no install folder");
    };
    let reg_name = args.reg_name.clone().unwrap_or_else(|| REG_NAME.into());

    // A running exe cannot delete its own folder: continue from a temp copy.
    if !args.relocated && inside(&exe, &dir) {
        let copy =
            std::env::temp_dir().join(format!("bhippi-uninstall-{}.exe", std::process::id()));
        if let Err(err) = std::fs::copy(&exe, &copy) {
            return fail(args.silent, &format!("Could not start the uninstaller: {err}"));
        }
        let mut command = Command::new(&copy);
        command.args(std::env::args().skip(1)).arg("--relocated").arg("--dir").arg(&dir);
        command.current_dir(std::env::temp_dir());
        return match command.spawn() {
            Ok(_) => 0,
            Err(err) => fail(args.silent, &format!("Could not start the uninstaller: {err}")),
        };
    }

    let remove_data = if args.silent {
        args.remove_data.unwrap_or(false)
    } else {
        if !ask("Uninstall Bhippi OS", "Remove Bhippi OS from this PC?", Ask::Question) {
            return 2;
        }
        args.remove_data.unwrap_or_else(|| {
            let dir = install::data_dir().unwrap_or_default();
            let data = dir.display();
            let kept = install::kept_worktrees(&dir)
                .map(|w| {
                    format!(
                        "The folders your chats worked in are kept, as they may hold work that \
                         was never committed:\n{}\n\n",
                        w.display()
                    )
                })
                .unwrap_or_default();
            ask(
                "Uninstall Bhippi OS",
                &format!(
                    "Also delete your chats and settings?\n\n{data}\n\n{kept}Choose No to keep them for a later install. \
                     Your update token stays in Windows Credential Manager (entry \"BhippiOS\")."
                ),
                Ask::Careful,
            )
        })
    };
    if let Some(code) = close_running_bhippi(&dir, args.silent) {
        if args.relocated {
            delete_self_later(&exe);
        }
        return code;
    }
    let data = remove_data.then(install::data_dir).flatten();
    log(&format!("uninstalling {} (remove data: {remove_data})", dir.display()));
    let result = install::uninstall(&dir, &reg_name, &WindowsSystem, data.as_deref());
    let code = match result {
        Ok(()) => {
            log("uninstalled");
            if !args.silent {
                ask("Uninstall Bhippi OS", "Bhippi OS was removed.", Ask::Notice);
            }
            0
        }
        Err(err) => fail(
            args.silent,
            &format!("Bhippi OS could not be fully removed (is it still open?): {err}"),
        ),
    };
    if args.relocated {
        delete_self_later(&exe);
    }
    code
}

/// The temp copy deletes itself a moment after it exits.
fn delete_self_later(exe: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new("cmd");
        // Raw, so cmd sees exactly one quoted path.
        command.raw_arg(format!("/C ping -n 3 127.0.0.1 >NUL & del /F /Q \"{}\"", exe.display()));
        command.creation_flags(CREATE_NO_WINDOW);
        let _ = command.spawn();
    }
    #[cfg(not(windows))]
    let _ = exe;
}
