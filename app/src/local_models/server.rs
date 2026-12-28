//! Loading and ejecting models. One of Bhippi's own servers runs at a time:
//! picking a model loads it, picking another (or none) ejects it, and its
//! memory is free again. A server someone else started is used as it is and
//! never stopped.

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::process::{Child, Command, Stdio};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bhippi_ui::limits::{LocalModelState, LocalPhase};
use serde_json::Value;

use super::{LOCAL_MODELS, LocalModel, Plan, files, plan, runtime};

/// A cold start reads tens of gigabytes from the disk.
const LOAD_LIMIT: Duration = Duration::from_secs(300);
/// How long a model nobody shows any more stays loaded.
const LINGER: Duration = Duration::from_secs(600);

/// Why a load ended when its model was ejected meanwhile: not a failure.
const EJECTED: &str = "The model was ejected. Send the message again to load it.";

/// A server Bhippi started.
struct Own {
    id: &'static str,
    child: Child,
    /// Ends the server with the app, however the app ends.
    _job: Option<bhippi_governor::Job>,
}

#[derive(Default)]
struct State {
    own: Option<Own>,
    facts: HashMap<&'static str, LocalModelState>,
    /// The context a model is started with: sessions were told so.
    contexts: HashMap<&'static str, Plan>,
    /// Downloads under way, by model.
    downloads: HashMap<&'static str, Child>,
    /// Ejected while they were loading.
    cancelled: HashSet<&'static str>,
    /// Since when no chat shows Bhippi's own model.
    unused: Option<Instant>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// Held while a model is loaded or ejected.
static TURN: Mutex<()> = Mutex::new(());
static CHANGES: LazyLock<(async_channel::Sender<()>, async_channel::Receiver<()>)> =
    LazyLock::new(|| async_channel::bounded(1));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says when [`facts`] has something new.
pub fn changes() -> async_channel::Receiver<()> {
    CHANGES.1.clone()
}

/// What is known about a model now.
pub fn facts(model: &'static LocalModel) -> LocalModelState {
    let state = state();
    let mut facts = state.facts.get(model.id).cloned().unwrap_or_default();
    facts.name = model.name.into();
    if facts.context.is_none() {
        facts.context = state.contexts.get(model.id).map(|p| p.context.into());
    }
    facts
}

pub(super) fn note(model: &'static LocalModel, change: impl FnOnce(&mut LocalModelState)) {
    let mut state = state();
    let facts = state.facts.entry(model.id).or_default();
    let before = facts.clone();
    change(facts);
    if *facts != before {
        changed();
    }
}

/// Something new is there to be shown.
pub(super) fn changed() {
    let _ = CHANGES.0.try_send(());
}

/// The port a model's server listens on. `BHIPPI_MODEL_PORTS_UP` moves them
/// all, so a trial run does not meet the user's own server.
pub(super) fn port(model: &LocalModel) -> u16 {
    static UP: LazyLock<u16> = LazyLock::new(|| {
        std::env::var("BHIPPI_MODEL_PORTS_UP").ok().and_then(|n| n.parse().ok()).unwrap_or(0)
    });
    model.port.saturating_add(*UP)
}

fn get(port: u16, path: &str) -> Option<(u16, String)> {
    get_at("127.0.0.1", port, path)
}

/// A `GET` to a server: its status and body.
pub(super) fn get_at(host: &str, port: u16, path: &str) -> Option<(u16, String)> {
    let address = (host, port).to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(500)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n").ok()?;
    let mut answer = Vec::new();
    let _ = stream.take(256 * 1024).read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let status = answer.split(' ').nth(1)?.parse().ok()?;
    let body = answer.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    Some((status, body))
}

/// The context of a server that is up.
fn running_context(model: &LocalModel) -> Option<u64> {
    let (200, body) = get(port(model), "/props")? else { return None };
    let props: Value = serde_json::from_str(&body).ok()?;
    props.pointer("/default_generation_settings/n_ctx")?.as_u64()
}

/// A small helper program's output, without a window.
fn output(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    no_window(&mut command);
    let output = command.output().ok()?;
    Some(format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Free graphics memory as NVIDIA's driver counts it, in MiB.
fn driver_free() -> Option<u32> {
    let text = output("nvidia-smi", &["--query-gpu=memory.free", "--format=csv,noheader,nounits"])?;
    text.lines().next()?.trim().parse().ok()
}

/// Free graphics memory as the runtime counts it: "(10267 MiB, 9484 MiB free)".
fn runtime_free(listing: &str) -> Option<u32> {
    let line = listing.lines().find(|l| l.contains("MiB free)"))?;
    line.rsplit(',').next()?.trim().split(' ').next()?.parse().ok()
}

/// How the model is or would be started. Asked once, then kept, so that a
/// session and the server agree; [`eject`] forgets it.
fn plan_for(model: &'static LocalModel) -> Plan {
    if let Some(plan) = state().contexts.get(model.id) {
        return *plan;
    }
    let seen = runtime(true)
        .and_then(|exe| output(exe, &["--list-devices"]))
        .and_then(|text| runtime_free(&text));
    // The model that is loaded now makes room for this one.
    let held = {
        let state = state();
        let own = state.own.as_ref().filter(|own| own.id != model.id);
        own.and_then(|own| state.facts.get(own.id)?.gpu_mib).unwrap_or(0)
    };
    let free = driver_free().map(|free| free + held);
    // Without the runtime for the card there is only the processor.
    let plan = if seen.is_some() { plan(model, free, seen) } else { plan(model, None, None) };
    *state().contexts.entry(model.id).or_insert(plan)
}

/// The context a session is told about: what the running server has, else
/// what it will be started with.
pub fn context_for(model: &LocalModel) -> u32 {
    let Some(model) = LOCAL_MODELS.iter().find(|m| m.id == model.id) else { return 16_384 };
    if let Some(context) = running_context(model) {
        note(model, |f| f.context = Some(context));
        return u32::try_from(context).unwrap_or(u32::MAX);
    }
    if files(model).is_none() {
        return 16_384.min(model.max_context);
    }
    plan_for(model).context
}

/// Looks what is there without loading anything.
pub fn look(model: &'static LocalModel) {
    if state().downloads.contains_key(model.id) {
        return;
    }
    let phase = match get(port(model), "/health") {
        Some((200, _)) => LocalPhase::Ready,
        Some((503, _)) => LocalPhase::Loading,
        _ if files(model).is_none() => LocalPhase::Missing,
        _ => LocalPhase::Off,
    };
    let context = (phase == LocalPhase::Ready).then(|| running_context(model)).flatten();
    note(model, |f| {
        f.phase = phase;
        f.context = context.or(f.context);
    });
}

/// Loads the model and waits until it takes messages. The model Bhippi had
/// loaded before is ejected first.
pub fn load(model: &'static LocalModel) -> Result<(), String> {
    if matches!(get(port(model), "/health"), Some((200, _))) {
        look(model);
        return Ok(());
    }
    if state().downloads.contains_key(model.id) {
        return Err(format!("{} is still being downloaded.", model.name));
    }
    state().cancelled.remove(model.id);
    note(model, |f| f.phase = LocalPhase::Loading);
    let done = {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        start(model)
    };
    note(model, |f| {
        f.phase = match &done {
            Ok(()) => LocalPhase::Ready,
            Err(_) if files(model).is_none() => LocalPhase::Missing,
            Err(why) if why == EJECTED => LocalPhase::Off,
            Err(why) => LocalPhase::Failed(why.clone()),
        }
    });
    done
}

fn start(model: &'static LocalModel) -> Result<(), String> {
    let own = state().own.as_ref().map(|own| own.id);
    match get(port(model), "/health") {
        Some((200, _)) => return Ok(()),
        // Someone else's server that is still loading.
        Some((503, _)) if own != Some(model.id) => return wait(model),
        _ => {}
    }
    let Some(files) = files(model) else {
        return Err(format!(
            "{} is not on this PC yet. Download it in Settings › Providers › Open Models.",
            model.name
        ));
    };
    let plan = plan_for(model);
    stop_own();
    let Some(exe) = runtime(plan.gpu).or_else(|| runtime(false)).or_else(|| runtime(true)) else {
        return Err("The program that runs open models (llama-server) is not installed.".into());
    };
    let before = driver_free();
    if state().cancelled.contains(model.id) {
        return Err(EJECTED.into());
    }
    let mut command = Command::new(exe);
    command.arg("-m").arg(&files.model).args(plan.args(port(model))).stdin(Stdio::null());
    match &files.eyes {
        // Pictures are read by the processor: they are few, and the card's
        // memory is worth more for the model.
        Some(eyes) => command.arg("--mmproj").arg(eyes).arg("--no-mmproj-offload"),
        None => command.arg("--no-mmproj"),
    };
    let log = crate::diagnostics::logs_dir().map(|d| d.join("local-model.log"));
    let writer = || log.as_ref().and_then(|path| std::fs::File::create(path).ok());
    if let Some(file) = writer() {
        let other = file.try_clone().ok();
        command.stdout(file).stderr(other.map_or_else(Stdio::null, Stdio::from));
    } else {
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    no_window(&mut command);
    let child = command.spawn().map_err(|e| format!("{} did not start: {e}", model.name))?;
    let job = bhippi_governor::Job::hold(child.id(), None, None);
    state().own = Some(Own { id: model.id, child, _job: job });
    note(model, |f| {
        f.mode = Some(plan.mode());
        f.context = Some(plan.context.into());
        f.reading = None;
        f.writing = None;
        f.gpu_mib = None;
    });
    let ready = wait(model);
    if ready.is_ok() {
        let took = before.zip(driver_free()).map(|(b, now)| b.saturating_sub(now));
        let context = running_context(model);
        note(model, |f| {
            f.gpu_mib = took.filter(|_| plan.gpu);
            f.context = context.or(f.context);
        });
    } else if state().own.as_ref().is_some_and(|own| own.id == model.id) {
        stop_own();
    }
    ready
}

/// Waits for the server on the model's port.
fn wait(model: &'static LocalModel) -> Result<(), String> {
    let since = Instant::now();
    loop {
        if matches!(get(port(model), "/health"), Some((200, _))) {
            return Ok(());
        }
        if state().cancelled.contains(model.id) {
            return Err(EJECTED.into());
        }
        let ours = {
            let mut state = state();
            let own = state.own.as_mut().filter(|own| own.id == model.id);
            own.map(|own| own.child.try_wait().ok().flatten().is_some())
        };
        // Someone else's server: gone when nothing answers.
        if ours.unwrap_or_else(|| get(port(model), "/health").is_none()) {
            return Err(format!(
                "{} stopped while it was loading. The reason is in logs\\local-model.log.",
                model.name
            ));
        }
        if since.elapsed() > LOAD_LIMIT {
            return Err(format!("{} took too long to load.", model.name));
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// Ends Bhippi's own server and waits until its memory is free.
fn stop_own() {
    let own = state().own.take();
    let Some(mut own) = own else { return };
    let _ = own.child.kill();
    let _ = own.child.wait();
    // Its plan stays: open sessions were told that context.
    if let Some(model) = LOCAL_MODELS.iter().find(|m| m.id == own.id) {
        note(model, |f| *f = LocalModelState::default());
    }
}

/// Ejects the model if Bhippi loaded it.
pub fn eject(model: &'static LocalModel) {
    // Ending the server also ends a load that is under way and holds TURN.
    state().cancelled.insert(model.id);
    if state().own.as_ref().is_some_and(|own| own.id == model.id) {
        stop_own();
        // Loaded again, it is measured anew.
        state().contexts.remove(model.id);
    }
}

/// Downloads the model from Hugging Face. The runtime does it (it goes on
/// where an earlier one stopped) and is ended as soon as every file is
/// here; then the model is there to be picked, and `then` runs.
pub fn download(model: &'static LocalModel, then: impl FnOnce() + Send + 'static) {
    if state().downloads.contains_key(model.id) {
        return;
    }
    let fail = |why: String| note(model, |f| f.phase = LocalPhase::Failed(why));
    let Some(exe) = runtime(false).or_else(|| runtime(true)) else {
        return fail("The program that runs open models (llama-server) is not installed.".into());
    };
    // A port of its own: the half-ready server must not pass for the model.
    let free = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr());
    let port = free.map_or(18_099, |a| a.port()).to_string();
    let mut command = Command::new(exe);
    command
        .args(["-hf", model.repo, "--host", "127.0.0.1", "--port", &port, "-c", "512", "-ngl", "0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    no_window(&mut command);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return fail(format!("The download did not start: {e}")),
    };
    let job = bhippi_governor::Job::hold(child.id(), None, None);
    state().downloads.insert(model.id, child);
    std::thread::spawn(move || {
        let _job = job;
        let done = loop {
            let (bytes, under_way) = super::arrived(model);
            note(model, |f| f.phase = LocalPhase::Downloading(bytes / (1024 * 1024)));
            // The part that reads pictures is a file of its own.
            let all = files(model).is_some_and(|f| f.eyes.is_some() || !model.sees);
            if !under_way && all {
                break Some(true);
            }
            let ended = match state().downloads.get_mut(model.id) {
                Some(child) => child.try_wait().ok().flatten().is_some(),
                None => break None, // Cancelled.
            };
            if ended {
                break Some(false);
            }
            std::thread::sleep(Duration::from_secs(1));
        };
        let child = state().downloads.remove(model.id);
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
        match done {
            Some(true) => {
                look(model);
                then();
            }
            Some(false) => note(model, |f| {
                f.phase = LocalPhase::Failed(format!(
                    "The download of {} stopped. Check the connection and the free disk space, \
                     then start it again: it goes on where it stopped.",
                    model.name
                ));
            }),
            None => look(model),
        }
    });
}

/// Stops a download; what is here stays for the next try.
pub fn cancel_download(model: &'static LocalModel) {
    let child = state().downloads.remove(model.id);
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Tells which models the open or working chats use. One that no chat uses
/// any more is ejected after a while: looking at another chat for a moment
/// must not cost a whole load.
pub fn used(ids: &[&'static str]) {
    let mut state = state();
    let idle = state.own.as_ref().is_some_and(|own| !ids.contains(&own.id));
    if !idle {
        state.unused = None;
    } else if state.unused.is_none() {
        let since = Instant::now();
        state.unused = Some(since);
        drop(state);
        std::thread::spawn(move || {
            std::thread::sleep(LINGER);
            if self::state().unused == Some(since) {
                stop_own();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_memory_is_read_from_the_runtimes_list() {
        let text =
            "Available devices:\n  Vulkan0: NVIDIA GeForce RTX 3080 (10267 MiB, 9484 MiB free)\n";
        assert_eq!(runtime_free(text), Some(9_484));
        assert_eq!(runtime_free("Available devices:\n"), None);
    }
}
