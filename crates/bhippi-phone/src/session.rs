//! One connected phone: its messages in, its events out. The same session
//! serves a WebSocket or the long-poll fallback; the server's hub thread
//! pushes live changes into [`Link::out`].
//!
//! A phone is sent only what its screen shows: the open chat as changes to
//! its rows ([`LiveChat`]), or the list it looks at when that is another
//! than before. While its page is hidden it is sent nothing.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use bhippi_core::CoreUpdate;
use bhippi_protocol::{
    AgentEvent, ApprovalDecision, ChatStatus, PermissionMode, PlanDecision, QuestionAnswer,
};
use serde_json::{Value, json};

use crate::input::{self, InputState};
use crate::live::{FIRST_ROWS, FIRST_TURNS, LiveChat, MORE_TURNS};
use crate::picker::{self, Pick};
use crate::server::Shared;
use crate::viewport::{ViewInput, Watch as Viewing};
use crate::voice::{self, Heard, VoiceOut};
use crate::{PhoneEvent, assets};

/// How often a list and the open chat may change on the phone.
const LIST_EVERY: Duration = Duration::from_millis(1000);
const CHAT_EVERY: Duration = Duration::from_millis(80);
/// Messages a slow phone may have waiting before changes are held back and
/// joined.
const MAX_QUEUED: usize = 3;

/// What goes to the thread that owns the phone's connection.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Json(Value),
    /// A picture of the viewport, as it goes on the socket.
    Picture(Vec<u8>),
    /// The phone sent something (see [`crate::net`]).
    Readable,
}

/// A token bucket: `rate` a second, up to `burst` at once.
#[derive(Debug)]
pub struct Bucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    last: Instant,
}

impl Bucket {
    pub fn new(rate: f64, burst: f64) -> Self {
        Self { tokens: burst, rate, burst, last: Instant::now() }
    }

    pub fn take(&mut self, now: Instant) -> bool {
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate).min(self.burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Waiting for the Orchestrator's reply to a spoken turn, to say it.
#[derive(Debug, Clone)]
struct SpeakWatch {
    chat: String,
    seen_running: bool,
    wav: bool,
}

/// The list on the phone's screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum List {
    /// Another screen: only the counts on the Home tab.
    #[default]
    None,
    Home,
    Project(String),
}

#[derive(Default)]
struct Watch {
    /// The chat opened last, kept folded so coming back to it is instant.
    live: Option<LiveChat>,
    chat_shown: bool,
    /// The chat's name, agent or model may have changed.
    head_stale: bool,
    list: List,
    lists_stale: bool,
    /// The list as last sent.
    last_list: String,
    /// The page is in the background.
    hidden: bool,
    /// Avatars the phone has.
    avatars: HashSet<String>,
    logos_sent: bool,
    last_chat_flush: Option<Instant>,
    last_list_flush: Option<Instant>,
    speak: Option<SpeakWatch>,
}

/// What the server keeps about a live session.
pub struct Link {
    pub id: u64,
    pub device_id: String,
    pub device_name: String,
    pub address: IpAddr,
    pub out: Sender<Out>,
    /// Messages not yet on their way.
    queued: AtomicUsize,
    watch: Mutex<Watch>,
    pub closed: AtomicBool,
    /// The long-poll session id (empty for a WebSocket).
    pub sync_id: String,
    pub last_active: Mutex<Instant>,
}

impl Link {
    pub fn new(
        id: u64,
        device: &crate::pairing::Device,
        address: IpAddr,
        out: Sender<Out>,
        sync_id: String,
    ) -> Self {
        Self {
            id,
            device_id: device.id.clone(),
            device_name: device.name.clone(),
            address,
            out,
            queued: AtomicUsize::new(0),
            watch: Mutex::default(),
            closed: AtomicBool::new(false),
            sync_id,
            last_active: Mutex::new(Instant::now()),
        }
    }

    fn watch(&self) -> std::sync::MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn send(&self, value: Value) {
        self.queued.fetch_add(1, Ordering::SeqCst);
        let _ = self.out.send(Out::Json(value));
    }

    /// `n` messages went out.
    pub fn went(&self, n: usize) {
        let _ = self
            .queued
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |q| Some(q.saturating_sub(n)));
    }

    /// Ends the connection after telling the phone why.
    pub fn close(&self, bye: Value) {
        self.closed.store(true, Ordering::SeqCst);
        self.send(bye);
    }

    /// A core update (`tap`: its number): folded into the open chat, and
    /// what the lists say may be old now. [`Self::flush`] tells the phone.
    pub fn on_update(&self, update: &CoreUpdate, tap: u64, shared: &Arc<Shared>) {
        let mut watch = self.watch();
        let open = watch.live.as_ref().is_some_and(|l| l.id == update.chat_id);
        if open && let Some(live) = &mut watch.live {
            live.on_update(update, tap);
        }
        match &update.event {
            AgentEvent::Status { status } => {
                watch.lists_stale = true;
                watch.head_stale |= open;
                if let Some(speak) = watch.speak.as_mut().filter(|s| s.chat == update.chat_id) {
                    match status {
                        ChatStatus::Running | ChatStatus::Queued => speak.seen_running = true,
                        _ if speak.seen_running => {
                            let speak = watch.speak.take().expect("just matched");
                            let shared = shared.clone();
                            let out = self.out.clone();
                            std::thread::spawn(move || {
                                say_reply(&shared, &speak.chat, speak.wav, &out)
                            });
                        }
                        _ => {}
                    }
                }
            }
            AgentEvent::Activity { .. }
            | AgentEvent::ToolStart { .. }
            | AgentEvent::MessageDone { .. } => watch.lists_stale = true,
            // The rings moved: the phone asks for the picker again.
            AgentEvent::UsageLimits { .. } if !watch.hidden => {
                drop(watch);
                self.send(json!({"t":"limits"}));
            }
            _ => {}
        }
    }

    /// Something else changed (a chat or project made, renamed, removed).
    pub fn on_changed(&self) {
        let mut watch = self.watch();
        watch.lists_stale = true;
        watch.head_stale = true;
    }

    /// Sends what changed on the phone's screen, at most every so often.
    /// Returns when to look again, if something waits.
    pub fn flush(&self, now: Instant, shared: &Shared) -> Option<Instant> {
        let mut watch = self.watch();
        let w = &mut *watch;
        if w.hidden || self.closed.load(Ordering::SeqCst) {
            return None;
        }
        let mut next = None;
        let mut due = |last: Option<Instant>, every: Duration| {
            let at = last.map_or(now, |t| t + every);
            let busy = self.queued.load(Ordering::SeqCst) >= MAX_QUEUED;
            if at <= now && !busy {
                return true;
            }
            let at = at.max(now + Duration::from_millis(if busy { 50 } else { 1 }));
            next = Some(next.map_or(at, |n: Instant| n.min(at)));
            false
        };
        if w.chat_shown
            && let Some(live) = &mut w.live
            && (w.head_stale || live.is_changed())
            && due(w.last_chat_flush, CHAT_EVERY)
        {
            if live.is_stale() {
                let (tap, partial) = shared.taps_of(&live.id);
                if let Some(log) = shared.host.log(&live.id, live.turns()) {
                    live.reload(log, partial, tap);
                }
            } else if w.head_stale
                && let Some(head) = shared.host.head(&live.id)
            {
                live.touch(head);
            }
            w.head_stale = false;
            w.last_chat_flush = Some(now);
            if let Some(patch) = live.patch() {
                self.send(patch);
            }
        }
        if w.lists_stale && due(w.last_list_flush, LIST_EVERY) {
            w.lists_stale = false;
            w.last_list_flush = Some(now);
            self.send_list(w, shared, false);
        }
        next
    }

    /// Sends the list on screen, unless it is as it was (`again`: anyway).
    /// False when the project is gone.
    fn send_list(&self, w: &mut Watch, shared: &Shared, again: bool) -> bool {
        let host = &shared.host;
        let (msg, avatars) = match &w.list {
            List::Home => {
                let home = host.home();
                let names = home.projects.iter().map(|p| p.avatar.clone()).collect();
                (json!({"t":"home","home":home}), names)
            }
            List::Project(id) => match host.project(id) {
                Some(project) => {
                    let names = vec![project.avatar.clone()];
                    (json!({"t":"project","project":project}), names)
                }
                None => return false,
            },
            List::None => {
                let (running, waiting) = host.counts();
                (json!({"t":"counts","running":running,"waiting":waiting}), Vec::new())
            }
        };
        let text = msg.to_string();
        if text == w.last_list && !again {
            return true;
        }
        w.last_list = text;
        let new: serde_json::Map<String, Value> = avatars
            .into_iter()
            .filter(|name| !w.avatars.contains(name))
            .filter_map(|name| host.avatar(&name).map(|url| (name, url.into())))
            .collect();
        if !new.is_empty() {
            w.avatars.extend(new.keys().cloned());
            self.send(json!({"t":"avatars","avatars":new}));
        }
        self.send(msg);
        true
    }

    /// The phone looks at a list now. False when it is gone.
    fn show_list(&self, list: List, shared: &Shared) -> bool {
        let mut watch = self.watch();
        watch.chat_shown = false;
        watch.list = list;
        watch.lists_stale = false;
        watch.last_list_flush = Some(Instant::now());
        self.send_list(&mut watch, shared, true)
    }

    /// The phone looks at a chat now: the whole of what it shows first.
    /// False when the chat is gone.
    fn show_chat(&self, id: &str, shared: &Shared) -> bool {
        let mut watch = self.watch();
        let w = &mut *watch;
        if w.live.as_ref().is_none_or(|l| l.id != id || l.is_stale()) {
            let (tap, partial) = shared.taps_of(id);
            let Some(log) = shared.host.log(id, FIRST_TURNS) else { return false };
            w.live = Some(LiveChat::new(id, log, partial, tap, FIRST_ROWS, FIRST_TURNS));
        } else if let Some(live) = &mut w.live
            && let Some(head) = shared.host.head(id)
        {
            live.touch(head);
        }
        (w.chat_shown, w.head_stale, w.list) = (true, false, List::None);
        w.last_chat_flush = Some(Instant::now());
        if let Some(live) = &mut w.live {
            self.send(live.whole());
        }
        true
    }

    /// Changes the open chat's screen and sends what came of it.
    fn change_chat(&self, id: &str, change: impl FnOnce(&mut LiveChat)) {
        let mut watch = self.watch();
        if let Some(live) = watch.live.as_mut().filter(|l| l.id == id) {
            change(live);
            if let Some(patch) = live.patch() {
                self.send(patch);
            }
        }
    }

    /// Shows earlier rows, reading further back in the store when the
    /// rows read so far are all on screen.
    fn older(&self, id: &str, shared: &Shared) {
        let mut watch = self.watch();
        let Some(live) = watch.live.as_mut().filter(|l| l.id == id) else { return };
        if live.needs_earlier() {
            live.read_further(MORE_TURNS);
            let (tap, partial) = shared.taps_of(id);
            if let Some(log) = shared.host.log(id, live.turns()) {
                live.reload(log, partial, tap);
            }
        }
        live.older();
        let patch = live.patch().unwrap_or_else(|| live.head_patch());
        self.send(patch);
    }

    fn speak_after(&self, chat: &str, wav: bool) {
        self.watch().speak = Some(SpeakWatch { chat: chat.to_string(), seen_running: false, wav });
    }
}

/// Says the chat's last reply on the phone (its spoken line).
fn say_reply(shared: &Shared, chat: &str, wav: bool, out: &Sender<Out>) {
    let Some(text) = shared.host.last_reply(chat).as_deref().and_then(voice::spoken_reply) else {
        let _ = out.send(Out::Json(json!({"t":"voice","phase":"idle"})));
        return;
    };
    let mut msg = json!({"t":"speak","chat":chat,"text":text});
    if wav && let Ok(bytes) = shared.voice.synthesize(&text) {
        msg["wav"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    }
    let _ = out.send(Out::Json(msg));
}

/// The session as its connection thread owns it.
pub struct Session {
    pub link: Arc<Link>,
    shared: Arc<Shared>,
    input: InputState,
    api: Bucket,
    input_bucket: Bucket,
    voice: Option<Sender<Option<Vec<f32>>>>,
    last_activity_event: Option<Instant>,
    viewing: Option<Viewing>,
}

fn str_field<'a>(msg: &'a Value, key: &str) -> &'a str {
    msg.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The space a picture has on the phone, in its pixels.
fn screen_of(msg: &Value) -> (u32, u32) {
    let side = |key: &str| msg.get(key).and_then(Value::as_u64).unwrap_or(800).min(8192) as u32;
    (side("w"), side("h"))
}

impl Session {
    pub fn new(link: Arc<Link>, shared: Arc<Shared>) -> Self {
        Self {
            link,
            shared,
            input: InputState::default(),
            api: Bucket::new(40.0, 80.0),
            input_bucket: Bucket::new(300.0, 300.0),
            voice: None,
            last_activity_event: None,
            viewing: None,
        }
    }

    fn reply(&self, value: Value) {
        self.link.send(value);
    }

    fn error(&self, message: impl Into<String>) {
        self.reply(json!({"t":"error","msg":message.into()}));
    }

    /// The phone marks its message as not sent.
    fn not_sent(&self, chat: &str, why: &str) {
        self.reply(json!({"t":"error","msg":why,"of":"send","chat":chat}));
    }

    /// The first things a phone gets: who it is, how Bhippi looks, its input
    /// state and, unless it says what it looks at (`view`), home. `hello`
    /// also names the avatars it kept (`have`).
    pub fn greet(&self, hello: &Value) {
        if let Some(have) = hello.get("have").and_then(Value::as_array) {
            let names = have.iter().take(500).filter_map(Value::as_str).map(str::to_string);
            self.link.watch().avatars.extend(names);
        }
        self.reply(json!({
            "t":"hello",
            "device": self.link.device_name,
            "pc": self.shared.pc_name,
            "version": env!("CARGO_PKG_VERSION"),
            "web": assets::version(),
            "theme": self.shared.theme(),
            "app": self.shared.host.app().is_some(),
        }));
        self.reply(self.input_state());
        if hello.get("view").is_none() {
            self.link.show_list(List::Home, &self.shared);
        }
    }

    fn input_state(&self) -> Value {
        let enabled = self.shared.input_enabled.load(Ordering::SeqCst);
        let paused = self.shared.input_paused.load(Ordering::SeqCst);
        let reason = if !enabled {
            Some(input::Refused::Disabled.message())
        } else if paused {
            Some(input::Refused::Paused.message())
        } else {
            None
        };
        json!({"t":"input","allowed":enabled && !paused,"reason":reason})
    }

    /// Handles one message from the phone.
    pub fn handle(&mut self, msg: &Value) {
        *self.link.last_active.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            Instant::now();
        let now = Instant::now();
        let t = str_field(msg, "t");
        let is_input = matches!(t, "move" | "click" | "down" | "up" | "scroll" | "text" | "key");
        if is_input {
            if !self.input_bucket.take(now) {
                return;
            }
            self.run_input(msg, now);
            return;
        }
        if matches!(t, "view" | "view_ack" | "view_size") {
            if self.input_bucket.take(now) {
                self.view(t, msg);
            }
            return;
        }
        // Audio chunks come often; they are bounded by the voice turn itself.
        if t != "voice_chunk" && !self.api.take(now) {
            self.error("Too many requests; slow down.");
            return;
        }
        let host = &self.shared.host;
        match t {
            "ping" => self.reply(json!({"t":"pong"})),
            "home" => {
                self.link.show_list(List::Home, &self.shared);
            }
            "project" => {
                let list = List::Project(str_field(msg, "id").to_string());
                if !self.link.show_list(list, &self.shared) {
                    let id = str_field(msg, "id");
                    self.reply(
                        json!({"t":"error","msg":"That project is gone.","of":"project","id":id}),
                    );
                }
            }
            "chat" => {
                let id = str_field(msg, "id");
                if !self.link.show_chat(id, &self.shared) {
                    self.reply(json!({"t":"error","msg":"That chat is gone.","of":"chat","id":id}));
                }
            }
            // A screen without a list or chat (the trackpad, the viewport).
            "unsubscribe" => {
                self.link.show_list(List::None, &self.shared);
            }
            "hidden" => {
                let on = msg.get("on").and_then(Value::as_bool).unwrap_or(false);
                let mut watch = self.link.watch();
                watch.hidden = on;
                // Back: whatever changed meanwhile goes out with the next flush.
                watch.lists_stale |= !on;
                drop(watch);
                if on {
                    self.viewing = None;
                } else {
                    self.shared.nudge();
                }
            }
            "older" => self.link.older(str_field(msg, "chat"), &self.shared),
            "unfold" => {
                let on = msg.get("on").and_then(Value::as_bool).unwrap_or(true);
                let key = str_field(msg, "key");
                self.link.change_chat(str_field(msg, "chat"), |live| live.unfold(key, on));
            }
            "output" => {
                let (chat, step) = (str_field(msg, "chat"), str_field(msg, "step"));
                let watch = self.link.watch();
                let live = watch.live.as_ref().filter(|l| l.id == chat);
                let text = live.and_then(|l| l.output(step)).unwrap_or_default();
                drop(watch);
                self.reply(json!({"t":"output","chat":chat,"step":step,"text":text}));
            }
            "picker" => self.picker(str_field(msg, "chat"), None),
            "choose" => {
                let part = |key: &str| {
                    Some(str_field(msg, key)).filter(|s| !s.is_empty()).map(str::to_string)
                };
                let pick = Pick {
                    agent: str_field(msg, "agent").to_string(),
                    model: part("model"),
                    effort: part("effort"),
                    account: part("account"),
                };
                self.picker(str_field(msg, "chat"), Some(pick));
            }
            "favorite" => {
                let (agent, model) = (str_field(msg, "agent"), str_field(msg, "model"));
                if let Some(app) = host.app()
                    && let Err(why) = app.favorite(agent, model)
                {
                    self.error(why);
                }
            }
            "view_watch" => self.watch_view(msg),
            "view_stop" => self.viewing = None,
            "send" => {
                let chat = str_field(msg, "chat");
                let request = msg.get("request").and_then(Value::as_u64);
                match host.send(chat, str_field(msg, "text")) {
                    Ok(()) => self.reply(json!({"t":"sent","chat":chat,"request":request})),
                    Err(why) => self.reply(
                        json!({"t":"error","of":"send","msg":why,"chat":chat,"request":request}),
                    ),
                }
            }
            "stop" => host.stop(str_field(msg, "chat")),
            "approve" => {
                let decision = match str_field(msg, "decision") {
                    "allow" | "allow-once" => ApprovalDecision::AllowOnce,
                    "always" | "allow-always" => ApprovalDecision::AllowAlways,
                    _ => ApprovalDecision::Deny,
                };
                host.approve(str_field(msg, "chat"), str_field(msg, "id"), decision);
            }
            "answer" => {
                let answers: Option<Vec<QuestionAnswer>> = msg
                    .get("answers")
                    .filter(|a| !a.is_null())
                    .and_then(|a| serde_json::from_value(a.clone()).ok());
                host.answer(str_field(msg, "chat"), str_field(msg, "id"), answers);
            }
            "plan" => {
                let decision = if str_field(msg, "choice") == "approve" {
                    let mode = match str_field(msg, "mode") {
                        "ask" | "manual" => PermissionMode::Ask,
                        _ => PermissionMode::Auto,
                    };
                    PlanDecision::Approve { mode }
                } else {
                    PlanDecision::KeepPlanning { feedback: str_field(msg, "feedback").to_string() }
                };
                host.decide_plan(str_field(msg, "chat"), str_field(msg, "id"), decision);
            }
            "widget" => {
                let chat = str_field(msg, "chat");
                let command = msg.get("command").cloned().map(serde_json::from_value);
                let revision = msg.get("revision").and_then(Value::as_i64).unwrap_or(0);
                let result = match command {
                    Some(Ok(command)) => {
                        host.widget(chat, str_field(msg, "id"), revision, &command)
                    }
                    _ => Err("That widget action is not known.".into()),
                };
                if let Err(why) = result {
                    self.reply(json!({"t":"error","of":"widget","msg":why,"chat":chat,
                        "id":str_field(msg, "id")}));
                }
            }
            "orch_open" => match host.orchestrator() {
                Ok(id) => {
                    self.reply(json!({"t":"orch_chat","id":id}));
                    self.link.show_chat(&id, &self.shared);
                }
                Err(why) => self.error(why),
            },
            "orch" => match host.orchestrator() {
                Ok(id) => match host.send(&id, str_field(msg, "text")) {
                    Ok(()) => self.reply(json!({"t":"orch_chat","id":id})),
                    Err(why) => self.not_sent(&id, &why),
                },
                Err(why) => self.error(why),
            },
            "voice_start" => self.voice_start(msg),
            "voice_chunk" => {
                if let (Some(tx), Some(samples)) =
                    (&self.voice, voice::decode_pcm(str_field(msg, "pcm")))
                    && tx.send(Some(samples)).is_err()
                {
                    self.voice = None;
                }
            }
            "voice_end" => {
                if let Some(tx) = self.voice.take() {
                    let _ = tx.send(None);
                }
            }
            "voice_cancel" => {
                self.voice = None;
                self.link.watch().speak = None;
            }
            "tts" => {
                let text: String = str_field(msg, "text").chars().take(600).collect();
                let (shared, out) = (self.shared.clone(), self.link.out.clone());
                std::thread::spawn(move || match shared.voice.synthesize(&text) {
                    Ok(bytes) => {
                        let wav = base64::engine::general_purpose::STANDARD.encode(bytes);
                        let _ = out.send(Out::Json(json!({"t":"audio","wav":wav})));
                    }
                    Err(why) => {
                        let _ = out.send(Out::Json(json!({"t":"error","msg":why})));
                    }
                });
            }
            "input_state" => self.reply(self.input_state()),
            "input_stop" => {
                self.release_input();
                self.reply(json!({"t":"input_stopped"}));
            }
            _ => self.error(format!("Unknown request \"{t}\".")),
        }
    }

    /// Sends the chat's model picker, after taking `pick` if there is one.
    /// The app's window answers, so it is asked on a thread of its own.
    fn picker(&self, chat: &str, pick: Option<Pick>) {
        let Some(app) = self.shared.host.app() else {
            return self.error("Models can't be changed from here.");
        };
        let (shared, link, chat) = (self.shared.clone(), self.link.clone(), chat.to_string());
        std::thread::spawn(move || {
            let chosen = pick.is_some();
            let result = app.picker(&chat).and_then(|input| match pick {
                Some(pick) => {
                    picker::check(&input, &pick)?;
                    app.choose(&chat, &pick)?;
                    app.picker(&chat)
                }
                None => Ok(input),
            });
            match result {
                Ok(input) => {
                    let logos = !std::mem::replace(&mut link.watch().logos_sent, true);
                    let view = picker::view(&input, bhippi_protocol::now_ms() / 1000, logos);
                    link.send(json!({"t":"picker","chat":chat,"picker":view,"chosen":chosen}));
                }
                Err(why) => {
                    link.send(json!({"t":"error","msg":why,"of":"picker","chat":chat}));
                }
            }
            if chosen {
                shared.chat_changed(&chat);
            }
        });
    }

    /// Starts sending the viewport's pictures, as large as the phone asks.
    fn watch_view(&mut self, msg: &Value) {
        let Some(app) = self.shared.host.app() else {
            return self.error("The viewport can't be shown from here.");
        };
        self.viewing = None;
        self.shared.view_watched(app.as_ref(), true);
        let shared = self.shared.clone();
        let gone = move || {
            if let Some(app) = shared.host.app() {
                shared.view_watched(app.as_ref(), false);
            }
        };
        self.viewing =
            Some(Viewing::start(app.viewport(), self.link.clone(), screen_of(msg), gone));
    }

    /// What fingers do to the viewport, and what it says about pictures.
    fn view(&mut self, t: &str, msg: &Value) {
        if let Some(viewing) = &self.viewing {
            match t {
                "view_ack" => {
                    let n = msg.get("n").and_then(Value::as_u64).unwrap_or(0);
                    return viewing.ack(n.min(u64::from(u32::MAX)) as u32);
                }
                "view_size" => return viewing.resize(screen_of(msg)),
                _ => {}
            }
        }
        let Some(input) = ViewInput::parse(msg).filter(|_| t == "view") else { return };
        if input.is_control()
            && (!self.shared.input_enabled.load(Ordering::SeqCst)
                || self.shared.input_paused.load(Ordering::SeqCst))
        {
            return self.reply(self.input_state());
        }
        if let Some(app) = self.shared.host.app() {
            app.view(input);
        }
    }

    fn run_input(&mut self, msg: &Value, now: Instant) {
        let enabled = self.shared.input_enabled.load(Ordering::SeqCst);
        let paused = self.shared.input_paused.load(Ordering::SeqCst);
        match input::run(&mut self.input, msg, self.shared.input.as_ref(), enabled, paused) {
            Some(Ok(n)) if n > 0 => {
                // The PC's indicator: at most twice a second.
                if self
                    .last_activity_event
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(500))
                {
                    self.last_activity_event = Some(now);
                    self.shared.emit(PhoneEvent::Input { device: self.link.device_name.clone() });
                }
            }
            Some(Err(refused)) => {
                self.reply(json!({"t":"input","allowed":false,"reason":refused.message()}));
            }
            _ => {}
        }
    }

    /// Lets go of held buttons (Stop, pause, disconnect).
    pub fn release_input(&mut self) {
        for action in self.input.release_all() {
            let _ = self.shared.input.run(&action);
        }
    }

    fn voice_start(&mut self, msg: &Value) {
        let target = str_field(msg, "target");
        let chat = if target.is_empty() || target == "orch" {
            match self.shared.host.orchestrator() {
                Ok(id) => id,
                Err(why) => return self.error(why),
            }
        } else {
            target.to_string()
        };
        let speak = msg.get("speak").and_then(Value::as_bool).unwrap_or(true);
        let wav = msg.get("wav").and_then(Value::as_bool).unwrap_or(false);
        let (tx, rx) = mpsc::channel();
        self.voice = Some(tx);
        let (shared, link) = (self.shared.clone(), self.link.clone());
        self.reply(json!({"t":"voice","phase":"listening","chat":chat}));
        std::thread::Builder::new()
            .name("bhippi-phone-voice".into())
            .spawn(move || {
                let out = |o: VoiceOut| match o {
                    VoiceOut::Heard { text, interim } => {
                        link.send(json!({"t":"heard","text":text,"interim":interim}))
                    }
                    VoiceOut::Transcribing => {
                        link.send(json!({"t":"voice","phase":"transcribing"}))
                    }
                    VoiceOut::Failed(why) => {
                        link.send(json!({"t":"voice","phase":"idle"}));
                        link.send(json!({"t":"error","msg":why}));
                    }
                    VoiceOut::Done(Heard::Nothing) => {
                        link.send(json!({"t":"voice","phase":"nothing"}))
                    }
                    VoiceOut::Done(Heard::Stop) => {
                        link.send(json!({"t":"voice","phase":"stopped"}))
                    }
                    VoiceOut::Done(Heard::Say(text)) => {
                        link.send(json!({"t":"final","text":text,"chat":chat}));
                        match shared.host.send(&chat, &text) {
                            Ok(()) => {
                                if speak {
                                    link.speak_after(&chat, wav);
                                }
                                link.send(json!({"t":"voice","phase":"thinking","chat":chat}));
                            }
                            Err(why) => {
                                link.send(json!({"t":"voice","phase":"idle"}));
                                link.send(json!({"t":"error","msg":why}));
                            }
                        }
                    }
                };
                voice::run_turn(shared.voice.as_ref(), rx, &out);
            })
            .ok();
    }

    /// The connection ended.
    pub fn close(&mut self) {
        self.voice = None;
        self.viewing = None;
        self.release_input();
        self.link.closed.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_refill_over_time() {
        let mut b = Bucket::new(10.0, 2.0);
        let now = Instant::now();
        assert!(b.take(now));
        assert!(b.take(now));
        assert!(!b.take(now));
        assert!(b.take(now + Duration::from_millis(150)));
    }
}
