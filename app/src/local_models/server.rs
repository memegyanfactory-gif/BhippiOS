//! Loading and ejecting models. One of Bhippi's own servers runs at a time:
//! picking a model loads it, picking another (or none) ejects it, and its
//! memory is free again. A server someone else started is used as it is and
//! never stopped.

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bhippi_ui::limits::{LocalModelState, LocalPhase};
use serde_json::Value;

use super::{LocalModel, Plan, by_id, files, hub, plan, runtime};

/// A cold start reads tens of gigabytes from the disk.
const LOAD_LIMIT: Duration = Duration::from_secs(300);
/// How long a model nobody shows any more stays loaded.
const LINGER: Duration = Duration::from_secs(600);

/// Why a load ended when its model was ejected meanwhile: not a failure.
const EJECTED: &str = "The model was ejected. Send the message again to load it.";

/// Why a load ended when the engine does not know this kind of model.
const TOO_NEW: &str = "It needs a newer engine.";

/// Less free graphics memory than this, in MiB, is too little: this PC's
/// driver has crashed when it ran full.
const TIGHT: u32 = 700;
/// The same while an answer is under way: a reload in the middle of it costs
/// the user a minute, so only when it cannot wait.
const FULL: u32 = 350;
/// How often that is looked at while a model is on the card.
const LOOK: Duration = Duration::from_secs(5);
/// A model just made smaller is left alone for this long.
const SETTLE: Duration = Duration::from_secs(60);
/// So much more graphics memory free than right after loading, in MiB, is
/// worth loading again: with 1.2 GB of the card instead of 5 the same model
/// wrote 8 tokens a second, not 13 (2026-12-28).
const ROOMIER: u32 = 1_536;
/// The room is taken back only when nothing was asked for this long, and not
/// again for `REST`: some programs take and leave the card all the time.
const QUIET: Duration = Duration::from_secs(60);
const REST: Duration = Duration::from_secs(15 * 60);

/// What a model's own guessing takes of the card beyond the runtime's count.
const GUESSING: u32 = 400;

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
    /// Downloads under way, by model; set to true, one stops.
    downloads: HashMap<&'static str, Arc<AtomicBool>>,
    /// Ejected while they were loading.
    cancelled: HashSet<&'static str>,
    /// Models whose own guessing the engine cannot use.
    no_guesses: HashSet<&'static str>,
    /// Models that would not start when held whole in the PC's memory.
    no_holding: HashSet<&'static str>,
    /// When a model was last loaded bigger again.
    grown: Option<Instant>,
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
    facts.size_mib = Some(model.size >> 20).filter(|size| *size > 0);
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

pub(super) fn no_window(command: &mut Command) {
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

/// All of the graphics card's memory, in MiB.
pub(super) fn card_memory() -> Option<u32> {
    let ask = ["--query-gpu=memory.total", "--format=csv,noheader,nounits"];
    let driver = output("nvidia-smi", &ask).and_then(|t| t.lines().next()?.trim().parse().ok());
    driver.or_else(|| {
        let text = output(runtime(true)?, &["--list-devices"])?;
        let line = text.lines().find(|l| l.contains("MiB free)"))?;
        line.rsplit('(').next()?.split(' ').next()?.parse().ok()
    })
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
    let Some(model) = by_id(model.id) else { return 16_384 };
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
        match start(model) {
            // Newer than the program that runs it: with the newest one.
            Err(why) if why == TOO_NEW => match hub::get_engine(true, &AtomicBool::new(false)) {
                Ok(true) => {
                    state().contexts.remove(model.id);
                    start(model)
                }
                Ok(false) => Err(format!("No engine can run {} yet.", model.name)),
                Err(e) => Err(format!("{} needs a newer engine. {e}", model.name)),
            },
            done => done,
        }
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
    let mut plan = plan_for(model);
    let built_in = super::guesses(&files.model);
    let guesses = plan.gpu
        && !state().no_guesses.contains(model.id)
        && (built_in || (files.guesser.is_some() && guesser_helps(&files.model)));
    stop_own();
    let spare = spare_with(&files).filter(|_| !state().no_holding.contains(model.id));
    let holds = plan.gpu && spare.is_some();
    if let (true, Some(spare)) = (holds, spare) {
        plan.working = super::HELD;
        // What is left over is for other programs first.
        plan.keep = plan.keep.min(u32::try_from((spare >> 20) / 2).unwrap_or(u32::MAX));
    } else if guesses {
        plan.working += GUESSING;
    }
    let Some(exe) = runtime(plan.gpu).or_else(|| runtime(false)).or_else(|| runtime(true)) else {
        return Err(
            "The engine that runs open models is not here. Get it in Settings \u{203a} Providers \
                    \u{203a} Open Models \u{203a} Get models."
                .into(),
        );
    };
    let before = driver_free();
    if state().cancelled.contains(model.id) {
        return Err(EJECTED.into());
    }
    let mut command = Command::new(exe);
    command
        .arg("-m")
        .arg(&files.model)
        .args(plan.args(port(model)))
        .args(model.wants)
        .stdin(Stdio::null());
    if guesses {
        // Three at a time: as fast as two in prose, a fifth faster in code
        // (Qwen4, 2026-12-28: 12.9 and 15.6 tokens a second).
        command.args(["--spec-type", "draft-mtp", "--spec-draft-n-max", "3"]);
        command.args(["--spec-draft-n-ubatch", "256"]);
        if let Some(guesser) = files.guesser.as_ref().filter(|_| !built_in) {
            command.arg("--spec-draft-model").arg(guesser);
        }
    }
    if holds {
        // The experts are read into memory the graphics card can reach by
        // itself: long texts are read more than twice as fast (450 tokens a
        // second against 180, 2026-12-28), from the first message on.
        command.args(["-lm", "none"]);
    }
    match &files.eyes {
        // Pictures are read by the processor: they are few, and the card's
        // memory is worth more for the model.
        Some(eyes) => command.arg("--mmproj").arg(eyes).arg("--no-mmproj-offload"),
        None => command.arg("--no-mmproj"),
    };
    let log = log_file();
    let writer = || log.as_ref().and_then(|path| std::fs::File::create(path).ok());
    if let Some(file) = writer() {
        let other = file.try_clone().ok();
        command.stdout(file).stderr(other.map_or_else(Stdio::null, Stdio::from));
    } else {
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    no_window(&mut command);
    let child = command.spawn().map_err(|e| format!("{} did not start: {e}", model.name))?;
    let id = child.id();
    // The user waits for its words: it does not stand behind other programs
    // (4 tokens a second beside a compiler that way, 2026-12-28).
    let job = bhippi_governor::Job::hold_front(id, None, None);
    state().own = Some(Own { id: model.id, child, _job: job });
    note(model, |f| {
        f.mode = Some(plan.mode());
        f.context = Some(plan.context.into());
        f.reading = None;
        f.writing = None;
        f.gpu_mib = None;
    });
    if !holds {
        warm_up(files.model.clone(), id);
    }
    let ready = wait(model);
    if ready.is_ok() {
        if plan.gpu {
            watch(model);
        }
        let took = before.zip(driver_free()).map(|(b, now)| b.saturating_sub(now));
        let context = running_context(model);
        note(model, |f| {
            f.gpu_mib = took.filter(|_| plan.gpu);
            f.context = context.or(f.context);
        });
    } else if state().own.as_ref().is_some_and(|own| own.id == model.id) {
        stop_own();
        let its_own_fault = !matches!(&ready, Err(why) if why == EJECTED || why == TOO_NEW);
        if holds && its_own_fault {
            state().no_holding.insert(model.id);
            return start(model);
        }
        if guesses && its_own_fault {
            state().no_guesses.insert(model.id);
            return start(model);
        }
    }
    ready
}

/// Memory left for other programs when a model is held whole.
const ROOM: u64 = 6 << 30;

/// The PC's memory that stays free when the whole model is held in it;
/// `None` when that is too little.
fn spare_with(files: &super::Files) -> Option<u64> {
    let parts = [Some(&files.model), files.eyes.as_ref()];
    let need: u64 = parts.into_iter().flatten().map(|path| super::warm::size(path)).sum();
    let (used, total) = bhippi_governor::meter::memory()?;
    total.saturating_sub(used).checked_sub(need).filter(|spare| *spare >= ROOM)
}

/// A guessing part in a file of its own takes the card's memory: only when
/// the model is on the card whole is it worth that (Mistral 5 Nano beside a
/// 10 GB card wrote 4 tokens a second with it and 13 without, 2026-12-28).
fn guesser_helps(model: &std::path::Path) -> bool {
    hub::Memory::here().fit(super::warm::size(model)) == hub::Fit::Card
}

/// Reads the model's files into memory beside the load, so the first answer
/// does not wait for the disk. Ends when that server does.
fn warm_up(path: std::path::PathBuf, server: u32) {
    let Some((used, total)) = bhippi_governor::meter::memory() else { return };
    std::thread::spawn(move || {
        let since = Instant::now();
        let read = super::warm::warm(&path, total.saturating_sub(used), || {
            state().own.as_ref().is_some_and(|own| own.child.id() == server)
        });
        crate::diagnostics::log(&format!(
            "local model: {} MiB read into memory in {:.1} s",
            read >> 20,
            since.elapsed().as_secs_f32()
        ));
    });
}

fn log_file() -> Option<std::path::PathBuf> {
    // Kept beside the requests when these are measured.
    if let Some(folder) = std::env::var_os("BHIPPI_MODEL_REQUESTS") {
        return Some(std::path::Path::new(&folder).join("local-model.log"));
    }
    crate::diagnostics::logs_dir().map(|d| d.join("local-model.log"))
}

/// Whether the server said this in its last run.
fn log_says(what: &str) -> bool {
    let log = log_file().and_then(|path| std::fs::read(path).ok()).unwrap_or_default();
    String::from_utf8_lossy(&log).contains(what)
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
            if ours.is_some()
                && (log_says("unknown model architecture") || log_says("error: invalid argument"))
            {
                return Err(TOO_NEW.into());
            }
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

/// Other programs take graphics memory after a model was loaded too. When
/// the card is nearly full, the model gives way: it is loaded again in the
/// room that is left. A request that was under way is sent again by the
/// agent and waits at the relay until the model is back.
///
/// And the other way round: when a program has left the card and nobody is
/// waiting for the model, it is loaded again with the room that is free now.
fn watch(model: &'static LocalModel) {
    let pid = |state: &State| state.own.as_ref().map(|own| own.child.id());
    let server = pid(&state());
    std::thread::spawn(move || {
        let since = Instant::now();
        let mut tight = 0;
        // What was free once it had settled, and since when nothing is asked.
        let mut left = None;
        let mut quiet = Instant::now();
        let grows = loop {
            std::thread::sleep(LOOK);
            if server.is_none() || pid(&state()) != server {
                return;
            }
            // Twice in a row: a short peak is not worth a load.
            let answering = super::relay::answering();
            let least = if answering { FULL } else { TIGHT };
            let free = driver_free();
            tight = if free.is_some_and(|free| free < least) { tight + 1 } else { 0 };
            if tight >= 2 && since.elapsed() > SETTLE {
                break false;
            }
            let roomy = free.is_some_and(|free| free >= *left.get_or_insert(free) + ROOMIER);
            if answering || !roomy {
                quiet = Instant::now();
            }
            let rested = state().grown.is_none_or(|at| at.elapsed() > REST);
            if quiet.elapsed() > QUIET && rested {
                break true;
            }
        };
        crate::diagnostics::log(if grows {
            "local model: the graphics card has room again, loading bigger"
        } else {
            "local model: the graphics card is nearly full, loading smaller"
        });
        {
            let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
            // Ejected or changed for another one meanwhile.
            if pid(&state()) != server {
                return;
            }
            // A message came in the meantime: that goes first.
            if grows && super::relay::answering() {
                drop(_turn);
                return watch(model);
            }
            if grows {
                state().grown = Some(Instant::now());
            }
            stop_own();
            state().contexts.remove(model.id);
        }
        note(model, |f| f.makes_room = !grows);
        // A failure is shown in the chat.
        let _ = load(model);
        note(model, |f| f.makes_room = false);
    });
}

/// Ends Bhippi's own server and waits until its memory is free.
fn stop_own() {
    let own = state().own.take();
    let Some(mut own) = own else { return };
    let _ = own.child.kill();
    let _ = own.child.wait();
    // Its plan stays: open sessions were told that context.
    if let Some(model) = by_id(own.id) {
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

/// Downloads the model from Hugging Face, and the program that runs it when
/// there is none; then the model is there to be picked, and `then` runs.
pub fn download(model: &'static LocalModel, then: impl FnOnce() + Send + 'static) {
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut state = state();
        if state.downloads.contains_key(model.id) {
            return;
        }
        state.downloads.insert(model.id, stop.clone());
    }
    note(model, |f| f.phase = LocalPhase::Downloading(0));
    std::thread::spawn(move || {
        let done = get_all(model, &stop);
        {
            let mut state = state();
            // Cancelled and started again meanwhile: that one goes on.
            if state.downloads.get(model.id).is_some_and(|now| Arc::ptr_eq(now, &stop)) {
                state.downloads.remove(model.id);
            } else if state.downloads.contains_key(model.id) {
                return;
            }
        }
        match done {
            Ok(()) => {
                state().contexts.remove(model.id);
                look(model);
                super::others::list_changed();
                then();
            }
            Err(why) if why == hub::STOPPED => look(model),
            Err(why) => note(model, |f| f.phase = LocalPhase::Failed(why)),
        }
    });
}

fn get_all(model: &'static LocalModel, stop: &AtomicBool) -> Result<(), String> {
    if files(model).is_none() {
        let (id, quant) = model.repo.split_once(':').ok_or("Its name is not complete.")?;
        let detail = hub::detail(id)?;
        let version = detail
            .versions
            .iter()
            .find(|v| match model.file {
                Some(file) => v.parts[0].name() == file,
                None => v.quant.eq_ignore_ascii_case(quant),
            })
            .ok_or("This version is not on Hugging Face any more. Pick another one.")?;
        let mut parts = version.parts.clone();
        parts.extend(detail.eyes.clone().filter(|_| model.sees));
        let mut told = Instant::now();
        hub::fetch(id, &parts, stop, &mut |bytes| {
            if told.elapsed() > Duration::from_millis(500) {
                told = Instant::now();
                note(model, |f| f.phase = LocalPhase::Downloading(bytes >> 20));
            }
        })?;
        // Guessing makes it faster: the part for that, when the model has
        // none built in. Without it the model works too.
        if let Some(part) = detail.guesser.filter(|_| {
            files(model).is_some_and(|f| {
                f.guesser.is_none() && !super::guesses(&f.model) && guesser_helps(&f.model)
            })
        }) {
            match hub::fetch(id, &[part], stop, &mut |_| ()) {
                Err(why) if why == hub::STOPPED => return Err(why),
                _ => {}
            }
        }
    }
    if runtime(true).is_none() && runtime(false).is_none() {
        hub::get_engine(false, stop)?;
    }
    if files(model).is_none() {
        return Err("The files are here but could not be found again. Try once more.".into());
    }
    Ok(())
}

/// Stops a download; what is here stays for the next try.
pub fn cancel_download(model: &'static LocalModel) {
    let stop = state().downloads.remove(model.id);
    if let Some(stop) = stop {
        stop.store(true, Ordering::Relaxed);
        look(model);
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
