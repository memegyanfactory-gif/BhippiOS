//! Loading and ejecting models. One of Bhippi's own servers runs at a time:
//! picking a model loads it, picking another (or none) ejects it, and its
//! memory is free again. A server someone else started is used as it is and
//! never stopped.

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs as _};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use bhippi_ui::limits::{LocalModelState, LocalPhase};
use serde_json::Value;

use super::{LocalModel, Plan, by_id, files, hub, plan, relay, runtime};

/// A cold start reads tens of gigabytes from the disk: so long may a load
/// stand still, and so long may it take in all.
const LOAD_LIMIT: Duration = Duration::from_secs(300);
const LOAD_MOST: Duration = Duration::from_secs(30 * 60);
/// How long a model nobody shows any more stays loaded.
const LINGER: Duration = Duration::from_secs(600);

/// What a chat is told when its model was ejected meanwhile.
const EJECTED: &str = "The model was ejected. Send the message again to load it.";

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

/// How long a model may be busy for another chat before a load gives up.
const PATIENCE: Duration = Duration::from_secs(600);
/// A chat that asked nothing for this long is not between two short steps:
/// another model may be loaded. Without it two chats would eject each
/// other's model at every step.
const PAUSE: Duration = Duration::from_secs(5);
/// How soon a request comes after its model was loaded for it.
const PROMISE: Duration = Duration::from_secs(10);
/// How long after an eject a request can be one that the eject cut off.
const CUT: Duration = Duration::from_secs(600);

/// Set by the workspace while a turn of a chat with an open model runs. An
/// agent asks nothing while its tools run, but the model must stay.
pub static AT_WORK: AtomicBool = AtomicBool::new(false);

/// A server Bhippi started.
struct Own {
    id: &'static str,
    child: Child,
    port: u16,
    plan: Plan,
    /// What was free before it was started.
    room: Room,
    /// Ends the server with the app, however the app ends.
    _job: Option<bhippi_governor::Job>,
}

#[derive(Default)]
struct State {
    own: Option<Own>,
    /// Servers that were ended and may still hold their memory.
    ending: Vec<Own>,
    facts: HashMap<&'static str, LocalModelState>,
    /// The context sessions were told for a model that was not running.
    told: HashMap<&'static str, u32>,
    /// What was free lately, for such guesses.
    room: Option<(Instant, Room)>,
    /// Downloads under way, by model; set to true, one stops.
    downloads: HashMap<&'static str, Arc<AtomicBool>>,
    /// Whether a model's files are on this PC, by the last look.
    here: HashMap<&'static str, bool>,
    /// The same for an engine that is fetched to load a model.
    fetching: HashMap<&'static str, Arc<AtomicBool>>,
    /// Hugging Face ids of models whose folder is being deleted.
    removing: Vec<&'static str>,
    /// How often a model was ejected: a load that was asked for before the
    /// last time is not wanted any more.
    ejects: HashMap<&'static str, u64>,
    /// Models that were ejected in the middle of a chat's work, and when.
    cut: HashMap<&'static str, Instant>,
    /// When the own server was last said to be ready for a request.
    promised: Option<Instant>,
    /// Models whose own guessing the engine cannot use.
    no_guesses: HashSet<&'static str>,
    /// Models that would not start when held whole in the PC's memory.
    no_holding: HashSet<&'static str>,
    /// When a model was last loaded bigger again.
    grown: Option<Instant>,
    /// Since when no chat shows Bhippi's own model.
    unused: Option<Instant>,
    /// The app is closing.
    quit: bool,
}

impl State {
    fn ejects(&self, id: &str) -> u64 {
        self.ejects.get(id).copied().unwrap_or(0)
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// Held while a model is loaded or its end is waited for. Never taken with
/// the state held.
static TURN: Mutex<()> = Mutex::new(());
static CHANGES: LazyLock<(async_channel::Sender<()>, async_channel::Receiver<()>)> =
    LazyLock::new(|| async_channel::bounded(1));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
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
    facts.ours = true;
    facts.used = relay::used(model.id);
    facts.size_mib = Some(model.size >> 20).filter(|size| *size > 0);
    if facts.context.is_none() {
        facts.context = state.told.get(model.id).map(|context| (*context).into());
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

/// Whether a model's files are on this PC, or a server runs it.
pub fn is_here(model: &LocalModel) -> bool {
    if let Some(here) = state().here.get(model.id) {
        return *here;
    }
    // Not looked at yet: only its files are, that takes no time.
    let here = files(model).is_some();
    *state().here.entry(model.id).or_insert(here)
}

pub(super) fn set_here(model: &LocalModel, here: bool) {
    if state().here.insert(model.id, here) != Some(here) {
        changed();
    }
}

/// Something new is there to be shown.
pub(super) fn changed() {
    let _ = CHANGES.0.try_send(());
}

/// The port a model has when it is free. `BHIPPI_MODEL_PORTS_UP` moves them
/// all, so a trial run does not meet the user's own server.
fn fixed_port(model: &LocalModel) -> u16 {
    static UP: LazyLock<u16> = LazyLock::new(|| {
        std::env::var("BHIPPI_MODEL_PORTS_UP").ok().and_then(|n| n.parse().ok()).unwrap_or(0)
    });
    model.port.saturating_add(*UP)
}

/// The port of the server Bhippi started for this model, while it runs.
fn own_port(model: &LocalModel) -> Option<u16> {
    let mut state = state();
    let own = state.own.as_mut().filter(|own| own.id == model.id)?;
    matches!(own.child.try_wait(), Ok(None)).then_some(own.port)
}

/// The port a model's server listens on.
pub(super) fn port(model: &LocalModel) -> u16 {
    own_port(model).unwrap_or_else(|| fixed_port(model))
}

/// This port, or any free one when another program has it.
fn open_port(wanted: u16) -> Option<u16> {
    let address = SocketAddr::from(([127, 0, 0, 1], wanted));
    // Asked too: Windows lets two programs share a port in some cases.
    let taken = TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok();
    let free = |port: u16| {
        let listener = TcpListener::bind(("127.0.0.1", port)).ok()?;
        Some(listener.local_addr().ok()?.port())
    };
    if taken { free(0) } else { free(wanted).or_else(|| free(0)) }
}

fn get(port: u16, path: &str) -> Option<(u16, String)> {
    get_at("127.0.0.1", port, path)
}

/// A `GET` to a server: its status and body.
pub(super) fn get_at(host: &str, port: u16, path: &str) -> Option<(u16, String)> {
    // "localhost" has two addresses, and many programs listen on the old
    // kind only. That one first: a closed port takes Windows half a second.
    let mut addresses: Vec<SocketAddr> = (host, port).to_socket_addrs().ok()?.collect();
    addresses.sort_by_key(SocketAddr::is_ipv6);
    let mut stream = addresses
        .iter()
        .find_map(|a| TcpStream::connect_timeout(a, Duration::from_millis(500)).ok())?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let name = super::others::host_header(host, port);
    let ask = format!("GET {path} HTTP/1.0\r\nHost: {name}\r\nConnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).ok()?;
    let mut answer = Vec::new();
    let _ = stream.take(256 * 1024).read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let status = answer.split(' ').nth(1)?.parse().ok()?;
    let body = answer.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    Some((status, body))
}

/// What a llama.cpp server says about itself.
fn props(port: u16) -> Option<Value> {
    let (200, body) = get(port, "/props")? else { return None };
    serde_json::from_str(&body).ok()
}

/// Whether a server someone else started runs this model.
fn has_model(model: &LocalModel, props: &Value) -> bool {
    props["model_path"].as_str().is_some_and(|path| super::is_file_of(model, path))
}

/// The context of a server that is up.
fn running_context(model: &LocalModel) -> Option<u64> {
    let own = own_port(model);
    let props = props(own.unwrap_or_else(|| fixed_port(model)))?;
    if own.is_none() && !has_model(model, &props) {
        return None;
    }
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

/// Graphics memory that is free, in MiB, as the driver and as the runtime
/// count it.
#[derive(Debug, Clone, Copy)]
struct Room {
    free: Option<u32>,
    seen: Option<u32>,
}

impl Room {
    /// `ended`: a server went just now; the driver may still be clearing up.
    fn now(ended: bool) -> Self {
        let mut free = driver_free();
        for _ in 0..if ended { 5 } else { 0 } {
            std::thread::sleep(Duration::from_millis(300));
            let now = driver_free();
            if now <= free {
                break;
            }
            free = now;
        }
        let seen = runtime(true)
            .and_then(|exe| output(exe, &["--list-devices"]))
            .and_then(|text| runtime_free(&text));
        Self { free, seen }
    }

    /// What is free without Bhippi's own server, for a guess about a model
    /// that is not loaded. Kept for a while: every session asks this for
    /// every model.
    fn without_own() -> Self {
        if let Some((at, room)) = state().room
            && at.elapsed() < Duration::from_secs(60)
        {
            return room;
        }
        let mut room = Self::now(false);
        let mut state = state();
        if let Some(own) = &state.own {
            // While that one is loading it is not known yet what it takes.
            room.free = match state.facts.get(own.id).and_then(|f| f.gpu_mib) {
                Some(held) => room.free.map(|free| free + held),
                None => own.room.free,
            };
        }
        state.room = Some((Instant::now(), room));
        room
    }

    /// Without the runtime for the card there is only the processor.
    fn plan(self, model: &LocalModel) -> Plan {
        let free = self.free.filter(|_| self.seen.is_some());
        let first = plan(model, free, self.seen);
        let about = files(model).and_then(|files| super::about(&files.model));
        match (about, free) {
            (Some(file), Some(free)) => super::fitted(first, model, &file, free),
            _ => first,
        }
    }
}

/// The context a session is told about: what the running server has, else
/// what it would be started with now. That one is measured again when it
/// starts; the relay then goes by what the server really has.
pub fn context_for(model: &LocalModel) -> u32 {
    let Some(model) = by_id(model.id) else { return 16_384 };
    if let Some(context) = running_context(model) {
        note(model, |f| f.context = Some(context));
        return u32::try_from(context).unwrap_or(u32::MAX);
    }
    let loading = state().own.as_ref().filter(|own| own.id == model.id).map(|own| own.plan);
    if let Some(plan) = loading {
        return plan.context;
    }
    if files(model).is_none() {
        return 16_384.min(model.max_context);
    }
    let context = Room::without_own().plan(model).context;
    state().told.insert(model.id, context);
    context
}

/// What answers on a model's port.
#[derive(Clone, Copy)]
enum There {
    /// The server Bhippi started, ready.
    Ours,
    /// Someone else's server with this model, ready.
    Theirs,
    Loading,
    /// Nothing, or some other program: that must not get the chat.
    Nothing,
}

fn there(model: &'static LocalModel) -> There {
    let own = own_port(model);
    let port = own.unwrap_or_else(|| fixed_port(model));
    match get(port, "/health") {
        Some((200, _)) if own.is_some() => There::Ours,
        Some((200, _)) if props(port).is_some_and(|p| has_model(model, &p)) => There::Theirs,
        Some((503, body)) if own.is_some() || body.contains("Loading model") => There::Loading,
        _ => There::Nothing,
    }
}

/// Looks what is there without loading anything.
pub fn look(model: &'static LocalModel) {
    if state().downloads.contains_key(model.id) {
        return;
    }
    let phase = match there(model) {
        There::Ours | There::Theirs => LocalPhase::Ready,
        There::Loading if own_port(model).is_some() => LocalPhase::Loading,
        _ if files(model).is_none() => LocalPhase::Missing,
        // Also while someone else's server is loading: nobody would say
        // here when it is done, and a message waits for it.
        _ => LocalPhase::Off,
    };
    set_here(model, phase != LocalPhase::Missing);
    let context = (phase == LocalPhase::Ready).then(|| running_context(model)).flatten();
    note(model, |f| {
        f.phase = phase;
        f.context = context.or(f.context);
    });
}

/// Why a model is not there.
enum Trouble {
    /// Ejected while it was loading: not a failure.
    Ejected,
    /// The engine does not know this kind of model.
    TooNew,
    /// Another model is answering another chat.
    Busy,
    Slow,
    Broke,
    Other(String),
}

impl Trouble {
    fn say(self, model: &LocalModel) -> String {
        let name = model.name;
        match self {
            Self::Ejected => EJECTED.into(),
            Self::TooNew => format!("{name} needs a newer engine than there is."),
            Self::Busy => format!(
                "Another open model is still working for another chat, so {name} could not be \
                 loaded. Send the message again when that chat is done."
            ),
            Self::Slow => format!("{name} took too long to load."),
            Self::Broke => format!(
                "{name} stopped while it was loading. The reason is in logs\\local-model.log."
            ),
            Self::Other(why) => why,
        }
    }
}

/// The user wants this model again: a new message, a pick, a press on Load.
/// What an eject cut off may go on, and after a failure everything is tried
/// once more.
pub fn wanted(model: &'static LocalModel) {
    let mut state = state();
    state.cut.remove(model.id);
    if matches!(state.facts.get(model.id), Some(f) if matches!(f.phase, LocalPhase::Failed(_))) {
        state.no_guesses.remove(model.id);
        state.no_holding.remove(model.id);
    }
}

/// Loads the model because the user wants it, and waits until it takes
/// messages.
pub fn load(model: &'static LocalModel) -> Result<(), String> {
    wanted(model);
    load_for_request(model)
}

/// Loads the model for a request of an agent and waits until it takes it.
/// The model Bhippi had loaded before is ejected first, when it is not
/// answering any more.
pub(super) fn load_for_request(model: &'static LocalModel) -> Result<(), String> {
    // The agent sends a request again that an eject cut off: the user did
    // not eject the model to see it come back. Only once, so a message that
    // comes later is never stuck.
    let cut = state().cut.remove(model.id);
    if cut.is_some_and(|at| at.elapsed() < CUT) {
        return Err(EJECTED.into());
    }
    let up = match there(model) {
        There::Ours => promise(model),
        There::Theirs => true,
        _ => false,
    };
    if up {
        look(model);
        return Ok(());
    }
    let asked = {
        let mut state = state();
        if state.downloads.contains_key(model.id) {
            return Err(format!("{} is still being downloaded.", model.name));
        }
        state.facts.entry(model.id).or_default().phase = LocalPhase::Loading;
        state.ejects(model.id)
    };
    changed();
    finish(model, bring_up(model, asked))
}

/// Shows how a load ended.
fn finish(model: &'static LocalModel, done: Result<(), Trouble>) -> Result<(), String> {
    match done {
        Ok(()) => {
            look(model);
            Ok(())
        }
        // The eject has said so, and a newer load may be on its way.
        Err(Trouble::Ejected) => {
            state().cut.remove(model.id);
            Err(EJECTED.into())
        }
        Err(why) => {
            let why = why.say(model);
            let missing = files(model).is_none();
            set_here(model, !missing);
            note(model, |f| {
                f.phase =
                    if missing { LocalPhase::Missing } else { LocalPhase::Failed(why.clone()) };
            });
            Err(why)
        }
    }
}

/// Fetches the engine when there is none, or a newer one when the model
/// came out after it, and starts the model. TURN is free meanwhile.
fn bring_up(model: &'static LocalModel, asked: u64) -> Result<(), Trouble> {
    if files(model).is_some() && no_engine() {
        engine_for(model, asked, false)?;
    }
    let tried = runtime(true);
    match start_in_turn(model, asked) {
        Err(Trouble::TooNew) => {}
        done => return done,
    }
    // Another model's load may have fetched it already.
    if !engine_for(model, asked, true)? && runtime(true) == tried {
        return Err(Trouble::Other(format!("No engine can run {} yet.", model.name)));
    }
    start_in_turn(model, asked)
}

fn no_engine() -> bool {
    runtime(true).is_none() && runtime(false).is_none()
}

/// Gets the engine for a load; an eject stops it.
fn engine_for(model: &'static LocalModel, asked: u64, newest: bool) -> Result<bool, Trouble> {
    let stop = {
        let mut state = state();
        if state.ejects(model.id) != asked {
            return Err(Trouble::Ejected);
        }
        let stop: &Arc<AtomicBool> = state.fetching.entry(model.id).or_default();
        stop.clone()
    };
    fetch_engine(newest, &stop).map_err(|why| {
        if why == hub::STOPPED {
            Trouble::Ejected
        } else if newest {
            Trouble::Other(format!("{} needs a newer engine. {why}", model.name))
        } else {
            Trouble::Other(format!("The engine that runs open models is not here yet. {why}"))
        }
    })
}

/// One at a time: two would write the same file.
fn fetch_engine(newest: bool, stop: &AtomicBool) -> Result<bool, String> {
    static ENGINE: Mutex<()> = Mutex::new(());
    let _one = loop {
        match ENGINE.try_lock() {
            Ok(one) => break one,
            Err(TryLockError::Poisoned(one)) => break one.into_inner(),
            Err(TryLockError::WouldBlock) => {}
        }
        if stop.load(Ordering::Relaxed) {
            return Err(hub::STOPPED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !newest && !no_engine() {
        return Ok(false);
    }
    hub::get_engine(newest, stop)
}

/// Starts the model when the one that is loaded now has nothing to do for
/// another chat. Waits without TURN, and for a pause and not for the end of
/// the other chat's work: that chat may be waiting for this very answer
/// (a sub-chat with another model).
fn start_in_turn(model: &'static LocalModel, asked: u64) -> Result<(), Trouble> {
    let since = Instant::now();
    let mut quiet = Instant::now();
    loop {
        let (wanted, busy, shared) = {
            let state = state();
            let other = state.own.as_ref().is_some_and(|own| own.id != model.id);
            (
                state.ejects(model.id) == asked,
                other && at_work(&state),
                other && state.unused.is_none(),
            )
        };
        if !wanted {
            return Err(Trouble::Ejected);
        }
        if busy {
            quiet = Instant::now();
        } else if !shared || quiet.elapsed() > PAUSE {
            let _turn = turn();
            match start(model, asked) {
                Err(Trouble::Busy) => quiet = Instant::now(),
                Ok(()) => {
                    // The request this was for comes before the next change.
                    promise(model);
                    return Ok(());
                }
                done => return done,
            }
        }
        if since.elapsed() > PATIENCE {
            return Err(Trouble::Busy);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Bhippi's own server is about to get a request: it is not ended before
/// that. False when it is not there any more.
fn promise(model: &'static LocalModel) -> bool {
    let mut state = state();
    let there = state.own.as_ref().is_some_and(|own| own.id == model.id);
    if there {
        state.promised = Some(Instant::now());
    }
    there
}

/// Whether Bhippi's own server has a request, or gets one now.
fn at_work(state: &State) -> bool {
    relay::answering() || state.promised.is_some_and(|at| at.elapsed() < PROMISE)
}

/// Ends the server that is there, for this model. False when it is
/// answering for another one. In one go with the look, so no request comes
/// in between.
fn make_way(model: &'static LocalModel, asked: u64) -> bool {
    let mut state = state();
    if state.own.as_ref().is_some_and(|own| own.id != model.id) && at_work(&state) {
        return false;
    }
    kill_own(&mut state);
    // Shown while the card is measured, unless an eject came first.
    if state.ejects(model.id) == asked {
        state.facts.entry(model.id).or_default().phase = LocalPhase::Loading;
        changed();
    }
    true
}

/// Starts the model and waits for it. Only with TURN.
fn start(model: &'static LocalModel, asked: u64) -> Result<(), Trouble> {
    if state().ejects(model.id) != asked {
        return Err(Trouble::Ejected);
    }
    match there(model) {
        There::Ours | There::Theirs => return Ok(()),
        // Someone else's server that is still loading.
        There::Loading if own_port(model).is_none() => match wait(model, asked) {
            // It ended or has another model: Bhippi starts its own.
            Err(Trouble::Broke) => {}
            done => return done,
        },
        _ => {}
    }
    let Some(files) = files(model) else {
        return Err(Trouble::Other(format!(
            "{} is not on this PC yet. Download it in Settings › Providers › Open Models.",
            model.name
        )));
    };
    // Looked at before the other model goes.
    if no_engine() {
        return Err(Trouble::Other(
            "The engine that runs open models is not here. Try again to fetch it.".into(),
        ));
    }
    if !make_way(model, asked) {
        return Err(Trouble::Busy);
    }
    // Measured now and not earlier: other programs come and go.
    let room = Room::now(bury());
    let mut plan = room.plan(model);
    let built_in = super::guesses(&files.model);
    let guesses = plan.gpu
        && !state().no_guesses.contains(model.id)
        && (built_in || (files.guesser.is_some() && guesser_helps(&files.model)));
    let spare = spare_with(&files).filter(|_| !state().no_holding.contains(model.id));
    let holds = plan.gpu && spare.is_some();
    if let (true, Some(spare)) = (holds, spare) {
        plan.working = super::HELD;
        // What is left over is for other programs first.
        plan.keep = plan.keep.min(u32::try_from((spare >> 20) / 2).unwrap_or(u32::MAX));
    } else if guesses {
        plan.working += GUESSING;
    }
    let exe = runtime(plan.gpu).or_else(|| runtime(false)).or_else(|| runtime(true));
    let (Some(exe), Some(port)) = (exe, open_port(fixed_port(model))) else {
        return Err(Trouble::Other(format!("{} could not be started. Try again.", model.name)));
    };
    let mut command = Command::new(exe);
    command
        .arg("-m")
        .arg(&files.model)
        .args(plan.args(port))
        .args(model.wants)
        .stdin(Stdio::null());
    if model.wants.is_empty() {
        // Many think without end unless told to stop, and what they think
        // counts as answer: a turn could end without one. Qwen4 thought for
        // more than 6,300 tokens, over seven minutes, before a small game
        // (2026-12-29).
        command.args(["--reasoning-budget", "2048"]);
        command.args(["--reasoning-budget-message", " That is enough thinking; now I act."]);
    }
    if let Some(about) = super::about(&files.model)
        && (about.template.is_some() || !about.has_template)
        && let Some(text) = super::template::with_tools(about.template.as_deref())
        && let Some(path) = log_file().map(|log| log.with_file_name("local-model.jinja"))
        && std::fs::write(&path, text).is_ok()
    {
        command.arg("--chat-template-file").arg(path);
    }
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
    let child = command
        .spawn()
        .map_err(|e| Trouble::Other(format!("{} did not start: {e}", model.name)))?;
    let id = child.id();
    // The user waits for its words: it does not stand behind other programs
    // (4 tokens a second beside a compiler that way, 2026-12-28).
    let job = bhippi_governor::Job::hold_front(id, None, None);
    let own = Own { id: model.id, child, port, plan, room, _job: job };
    if !take_in(own, asked) {
        bury();
        return Err(Trouble::Ejected);
    }
    #[cfg(unix)]
    end_with_app(id);
    if !holds {
        warm_up(files.model.clone(), id);
    }
    let ready = wait(model, asked);
    if ready.is_ok() {
        let took = room.free.zip(driver_free()).map(|(before, now)| before.saturating_sub(now));
        let context = running_context(model);
        note(model, |f| {
            f.gpu_mib = took.filter(|_| plan.gpu);
            f.context = context.or(f.context);
        });
        if room.free.is_some() && room.seen.is_some() {
            watch(model);
        } else if plan.gpu {
            crate::diagnostics::log(
                "local model: what other programs take of the graphics card is not known here, \
                 so the model does not make room for them",
            );
        }
        return ready;
    }
    {
        let mut state = state();
        if state.own.as_ref().is_none_or(|own| own.id != model.id) {
            return ready;
        }
        kill_own(&mut state);
        // A slow disk is not the fault of how it was started.
        if !matches!(ready, Err(Trouble::Broke)) || !(holds || guesses) {
            drop(state);
            bury();
            return ready;
        }
        if holds {
            state.no_holding.insert(model.id);
        } else {
            state.no_guesses.insert(model.id);
        }
    }
    start(model, asked)
}

/// Keeps a server that was just started. False when it is not wanted any
/// more: then it is ended.
fn take_in(own: Own, asked: u64) -> bool {
    let mut state = state();
    let wanted = state.ejects(own.id) == asked && !state.quit;
    let facts = state.facts.entry(own.id).or_default();
    if wanted {
        facts.phase = LocalPhase::Loading;
    }
    facts.mode = Some(own.plan.mode());
    facts.context = Some(own.plan.context.into());
    facts.reading = None;
    facts.writing = None;
    facts.gpu_mib = None;
    state.own = Some(own);
    if !wanted {
        kill_own(&mut state);
    }
    changed();
    wanted
}

/// Where there are no job objects, a small shell script ends the server when
/// Bhippi is gone, also after a crash. It ends by itself with the server.
#[cfg(unix)]
fn end_with_app(server: u32) {
    const SCRIPT: &str =
        "while kill -0 $2; do kill -0 $1 || { kill -9 $2; exit; }; sleep 2; done 2>/dev/null";
    let mut command = Command::new("sh");
    command.args(["-c", SCRIPT, "sh", &std::process::id().to_string(), &server.to_string()]);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut script) = command.spawn() {
        std::thread::spawn(move || script.wait());
    }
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

/// Whether a load got on: the server wrote something, or a good deal more of
/// the PC's memory is taken.
fn moved(before: (u64, u64), now: (u64, u64)) -> bool {
    now.0 != before.0 || now.1 > before.1 + (256 << 20)
}

/// How long the server's log is, and how much of the PC's memory is taken.
fn progress() -> (u64, u64) {
    let log = log_file().and_then(|path| path.metadata().ok()).map_or(0, |m| m.len());
    (log, bhippi_governor::meter::memory().map_or(0, |(used, _)| used))
}

/// Waits for the server on the model's port.
fn wait(model: &'static LocalModel, asked: u64) -> Result<(), Trouble> {
    let since = Instant::now();
    // From a slow disk it takes long: that is fine while it gets on.
    let (mut at, mut last) = (Instant::now(), progress());
    loop {
        let there = there(model);
        if matches!(there, There::Ours | There::Theirs) {
            return Ok(());
        }
        if state().ejects(model.id) != asked {
            return Err(Trouble::Ejected);
        }
        let ended = {
            let mut state = state();
            let own = state.own.as_mut().filter(|own| own.id == model.id);
            own.map(|own| own.child.try_wait().ok().flatten().is_some())
        };
        // Someone else's server: gone, or with another model, when nothing
        // of use answers.
        if ended.unwrap_or(matches!(there, There::Nothing)) {
            let new = ended.is_some()
                && [
                    "unknown model architecture",
                    "unknown pre-tokenizer",
                    "missing tensor",
                    "wrong number of tensors",
                    "error: invalid argument",
                ]
                .iter()
                .any(|said| log_says(said));
            return Err(if new { Trouble::TooNew } else { Trouble::Broke });
        }
        let now = progress();
        if moved(last, now) {
            (at, last) = (Instant::now(), now);
        }
        if at.elapsed() > LOAD_LIMIT || since.elapsed() > LOAD_MOST {
            return Err(Trouble::Slow);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// Whether the model gets something out of being loaded again as `fresh`.
/// `whole`: all of it is on the card already.
fn bigger(now: &Plan, fresh: &Plan, whole: bool) -> bool {
    if !now.gpu || !fresh.gpu {
        return !now.gpu && fresh.gpu;
    }
    match (now.step, fresh.step) {
        (Some(now), Some(fresh)) => fresh.free > now.free,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        // The engine puts as many experts on the card as fit.
        (None, None) => fresh.context > now.context || !whole,
    }
}

/// Other programs take graphics memory after a model was loaded too. When
/// the card is nearly full, the model gives way: it is loaded again in the
/// room that is left. A request that was under way is sent again by the
/// agent and waits at the relay until the model is back.
///
/// And the other way round: when a program has left the card and nobody is
/// waiting for the model, it is loaded again with the room that is free now,
/// if that makes it bigger. A model that had to go to the processor comes
/// back to the card that way.
fn watch(model: &'static LocalModel) {
    let pid = |state: &State| state.own.as_ref().map(|own| own.child.id());
    let Some(server) = pid(&state()) else { return };
    std::thread::spawn(move || {
        let since = Instant::now();
        let size = files(model).map_or(u64::MAX, |files| super::warm::size(&files.model));
        let mut tight = 0;
        // What was free once it had settled, and since when nothing is asked.
        let mut left = None;
        let mut quiet = Instant::now();
        let grows = loop {
            std::thread::sleep(LOOK);
            let (now, seen, held) = {
                let state = state();
                let Some(own) = state.own.as_ref().filter(|own| own.child.id() == server) else {
                    return;
                };
                let held = state.facts.get(own.id).and_then(|f| f.gpu_mib).unwrap_or(0);
                (own.plan, own.room.seen, held)
            };
            // Twice in a row: a short peak is not worth a load.
            let answering = relay::answering();
            let least = if answering { FULL } else { TIGHT };
            let free = driver_free();
            let full = now.gpu && free.is_some_and(|free| free < least);
            tight = if full { tight + 1 } else { 0 };
            if tight >= 2 && since.elapsed() > SETTLE {
                break false;
            }
            let roomy = free.is_some_and(|free| {
                let fresh = plan(model, Some(free + held), seen);
                let whole = u64::from(held) << 20 >= size;
                let more = free >= *left.get_or_insert(free) + ROOMIER;
                (more || !now.gpu) && bigger(&now, &fresh, whole)
            });
            if answering || AT_WORK.load(Ordering::Relaxed) || !roomy {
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
        let done = {
            let _turn = turn();
            let asked = {
                let mut state = state();
                // Ejected or changed for another one meanwhile.
                if pid(&state) != Some(server) {
                    return;
                }
                // A message came in the meantime: that goes first.
                if grows && at_work(&state) {
                    drop(state);
                    return watch(model);
                }
                if grows {
                    state.grown = Some(Instant::now());
                }
                kill_own(&mut state);
                state.ejects(model.id)
            };
            note(model, |f| f.makes_room = !grows);
            start(model, asked)
        };
        // A failure is shown in the chat.
        let _ = finish(model, done);
        note(model, |f| f.makes_room = false);
    });
}

/// Ends Bhippi's own server; its memory is free after [`bury`].
fn kill_own(state: &mut State) {
    let Some(mut own) = state.own.take() else { return };
    let _ = own.child.kill();
    state.promised = None;
    state.facts.insert(own.id, LocalModelState::default());
    state.ending.push(own);
    changed();
}

/// Waits until the ended servers' memory is free; false when there were none.
/// Only with TURN: the next load must not begin before that.
fn bury() -> bool {
    let ending = std::mem::take(&mut state().ending);
    let any = !ending.is_empty();
    for mut own in ending {
        let _ = own.child.wait();
    }
    any
}

/// Waits until servers that were ejected are gone, and their files free.
pub(super) fn ended() {
    let _turn = turn();
    bury();
}

/// Ejects the model if Bhippi loaded it. Does not wait, so what the user
/// picks right after it is asked for in the right order: whoever was still
/// loading this model sees that it was ejected and gives up.
pub fn eject(model: &'static LocalModel) {
    let cut_off = relay::answering() || AT_WORK.load(Ordering::Relaxed);
    let mut state = state();
    *state.ejects.entry(model.id).or_default() += 1;
    if let Some(stop) = state.fetching.remove(model.id) {
        stop.store(true, Ordering::Relaxed);
    }
    // Loaded again, everything is tried again.
    state.no_guesses.remove(model.id);
    state.no_holding.remove(model.id);
    if state.own.as_ref().is_some_and(|own| own.id == model.id) {
        if cut_off {
            state.cut.insert(model.id, Instant::now());
        }
        kill_own(&mut state);
        drop(state);
        std::thread::spawn(ended);
    } else if let Some(facts) = state.facts.get_mut(model.id)
        && facts.phase == LocalPhase::Loading
    {
        facts.phase = LocalPhase::Off;
        changed();
    }
}

/// Bhippi ends: its server goes too, and none is started any more. Does not
/// wait, so the app closes at once.
pub fn quit() {
    let mut state = state();
    state.quit = true;
    kill_own(&mut state);
}

/// Marks a model's folder as being deleted, and as done.
pub(super) fn removing(id: &'static str, now: bool) {
    let mut state = state();
    if now {
        state.removing.push(id);
    } else if let Some(at) = state.removing.iter().position(|r| *r == id) {
        state.removing.swap_remove(at);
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
                look(model);
                super::others::list_changed();
                then();
            }
            Err(why) if why == hub::STOPPED => look(model),
            Err(why) => {
                set_here(model, files(model).is_some());
                note(model, |f| f.phase = LocalPhase::Failed(why));
            }
        }
    });
}

fn get_all(model: &'static LocalModel, stop: &AtomicBool) -> Result<(), String> {
    // Its folder may still be on the way out: a new file would go with it.
    while state().removing.contains(&model.hub_id()) {
        if stop.load(Ordering::Relaxed) {
            return Err(hub::STOPPED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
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
    if no_engine() {
        fetch_engine(false, stop)?;
    }
    if files(model).is_none() {
        return Err("The files are here but could not be found again. Try once more.".into());
    }
    Ok(())
}

/// Stops a download; what is here stays for the next try.
pub fn cancel_download(model: &'static LocalModel) {
    if stop_download(model) {
        look(model);
    }
}

/// The same at once, without looking what is there then.
pub(super) fn stop_download(model: &'static LocalModel) -> bool {
    let stop = state().downloads.remove(model.id);
    if let Some(stop) = &stop {
        stop.store(true, Ordering::Relaxed);
    }
    stop.is_some()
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
            loop {
                std::thread::sleep(LINGER);
                // Not in the middle of a load.
                let _turn = turn();
                let mut state = self::state();
                if state.unused != Some(since) {
                    return;
                }
                if !at_work(&state) {
                    kill_own(&mut state);
                    drop(state);
                    bury();
                    return;
                }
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

    #[test]
    fn a_port_another_program_has_is_left_to_it() {
        let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let other = open_port(port).unwrap();
        assert_ne!(other, port);
        assert_eq!(open_port(other), Some(other), "a free one is used as it is");
    }

    #[test]
    fn a_server_is_found_at_any_address_of_its_name() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let _ = client.read(&mut [0; 1_024]);
            let _ = client.write_all(b"HTTP/1.0 200 OK\r\n\r\nhere");
        });
        assert_eq!(get_at("localhost", port, "/"), Some((200, "here".to_string())));
    }

    #[test]
    fn a_model_is_loaded_again_only_when_it_gets_bigger() {
        let nano = by_id("mistral5nano").unwrap();
        let qwen = by_id("qwen4").unwrap();
        let at = |model, free| plan(model, Some(free), Some(9_500));
        assert!(!bigger(&at(nano, 8_400), &at(nano, 9_400), false), "its biggest step already");
        assert!(bigger(&at(nano, 7_400), &at(nano, 8_400), false));
        assert!(!bigger(&at(nano, 8_400), &at(nano, 7_400), false));
        // From the processor to the card, and never back.
        assert!(bigger(&at(qwen, 2_000), &at(qwen, 9_000), false));
        assert!(!bigger(&at(qwen, 2_000), &at(qwen, 3_000), false));
        assert!(!bigger(&at(qwen, 5_700), &at(qwen, 2_000), false));
        // The engine puts more experts on the card, unless all are there.
        assert!(bigger(&at(qwen, 7_100), &at(qwen, 9_000), false));
        assert!(!bigger(&at(qwen, 7_100), &at(qwen, 9_000), true));
    }

    #[test]
    fn a_slow_load_that_gets_on_is_not_a_failed_one() {
        assert!(moved((10, 0), (11, 0)), "the server wrote something");
        assert!(moved((10, 1 << 30), (10, 2 << 30)), "more is in memory");
        assert!(!moved((10, 1 << 30), (10, (1 << 30) + 1)), "that is some other program");
    }
}
