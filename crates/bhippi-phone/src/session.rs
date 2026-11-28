//! One connected phone: its messages in, its events out. The same session
//! serves a WebSocket or the long-poll fallback; the server's hub thread
//! pushes live changes into [`Link::out`].

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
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
use crate::server::Shared;
use crate::voice::{self, Heard, VoiceOut};
use crate::{PhoneEvent, views};

/// How often lists (home, project) may be told to refresh, and chats.
const LIST_EVERY: Duration = Duration::from_millis(1200);
const CHAT_EVERY: Duration = Duration::from_millis(300);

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

#[derive(Debug)]
struct Watch {
    open_chat: Option<String>,
    dirty_chats: HashSet<String>,
    dirty_lists: bool,
    last_chat_flush: Instant,
    last_list_flush: Instant,
    speak: Option<SpeakWatch>,
}

/// What the server keeps about a live session.
pub struct Link {
    pub id: u64,
    pub device_id: String,
    pub device_name: String,
    pub address: IpAddr,
    pub out: Sender<Value>,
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
        out: Sender<Value>,
        sync_id: String,
    ) -> Self {
        let long_ago =
            Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now);
        Self {
            id,
            device_id: device.id.clone(),
            device_name: device.name.clone(),
            address,
            out,
            watch: Mutex::new(Watch {
                open_chat: None,
                dirty_chats: HashSet::new(),
                dirty_lists: false,
                last_chat_flush: long_ago,
                last_list_flush: long_ago,
                speak: None,
            }),
            closed: AtomicBool::new(false),
            sync_id,
            last_active: Mutex::new(Instant::now()),
        }
    }

    fn watch(&self) -> std::sync::MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn send(&self, value: Value) {
        let _ = self.out.send(value);
    }

    /// A core update: streamed text for the open chat goes out at once;
    /// anything else marks what the phone shows as stale.
    pub fn on_update(&self, update: &CoreUpdate, shared: &Arc<Shared>) {
        let mut watch = self.watch();
        let open = watch.open_chat.as_deref() == Some(update.chat_id.as_str());
        match &update.event {
            AgentEvent::MessageDelta { message_id, text } if open => {
                self.send(json!({"t":"delta","chat":update.chat_id,"id":message_id,"text":text}));
                return;
            }
            AgentEvent::MessageDelta { .. }
            | AgentEvent::ThinkingDelta { .. }
            | AgentEvent::ThinkingProgress { .. } => return,
            AgentEvent::Status { status } => {
                watch.dirty_lists = true;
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
            | AgentEvent::MessageDone { .. } => {
                watch.dirty_lists = true;
            }
            _ => {}
        }
        if open {
            watch.dirty_chats.insert(update.chat_id.clone());
        }
    }

    /// Something else changed (a chat or project made, renamed, removed).
    pub fn on_changed(&self) {
        self.watch().dirty_lists = true;
    }

    /// Tells the phone what went stale, at most every so often.
    pub fn flush(&self, now: Instant) {
        let mut watch = self.watch();
        let chats_due = !watch.dirty_chats.is_empty()
            && now.duration_since(watch.last_chat_flush) >= CHAT_EVERY;
        let lists_due =
            watch.dirty_lists && now.duration_since(watch.last_list_flush) >= LIST_EVERY;
        if !chats_due && !lists_due {
            return;
        }
        let chats: Vec<String> =
            if chats_due { watch.dirty_chats.drain().collect() } else { Vec::new() };
        if chats_due {
            watch.last_chat_flush = now;
        }
        if lists_due {
            watch.dirty_lists = false;
            watch.last_list_flush = now;
        }
        self.send(json!({"t":"dirty","chats":chats,"lists":lists_due}));
    }

    fn open_chat(&self, chat: Option<String>) {
        let mut watch = self.watch();
        watch.open_chat = chat;
        watch.dirty_chats.clear();
    }

    fn speak_after(&self, chat: &str, wav: bool) {
        self.watch().speak = Some(SpeakWatch { chat: chat.to_string(), seen_running: false, wav });
    }
}

/// Says the chat's last reply on the phone (its spoken line).
fn say_reply(shared: &Shared, chat: &str, wav: bool, out: &Sender<Value>) {
    let Some(text) = shared.host.last_reply(chat).as_deref().and_then(voice::spoken_reply) else {
        let _ = out.send(json!({"t":"voice","phase":"idle"}));
        return;
    };
    let mut msg = json!({"t":"speak","chat":chat,"text":text});
    if wav && let Ok(bytes) = shared.voice.synthesize(&text) {
        msg["wav"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    }
    let _ = out.send(msg);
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
}

fn str_field<'a>(msg: &'a Value, key: &str) -> &'a str {
    msg.get(key).and_then(Value::as_str).unwrap_or_default()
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
        }
    }

    fn reply(&self, value: Value) {
        self.link.send(value);
    }

    fn error(&self, message: impl Into<String>) {
        self.reply(json!({"t":"error","msg":message.into()}));
    }

    /// The first things a phone gets: who it is, its input state, home.
    pub fn greet(&self) {
        self.reply(json!({
            "t":"hello",
            "device": self.link.device_name,
            "pc": self.shared.pc_name,
            "version": env!("CARGO_PKG_VERSION"),
        }));
        self.reply(self.input_state());
        self.reply(json!({"t":"home","home":self.shared.host.home()}));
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
        // Audio chunks come often; they are bounded by the voice turn itself.
        if t != "voice_chunk" && !self.api.take(now) {
            self.error("Too many requests; slow down.");
            return;
        }
        let host = &self.shared.host;
        match t {
            "ping" => self.reply(json!({"t":"pong"})),
            "home" => self.reply(json!({"t":"home","home":host.home()})),
            "project" => match host.project(str_field(msg, "id")) {
                Some(project) => self.reply(json!({"t":"project","project":project})),
                None => self.error("That project is gone."),
            },
            "chat" => {
                let id = str_field(msg, "id");
                let limit = msg
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map_or(views::DEFAULT_ITEMS, |n| (n as usize).clamp(10, 2000));
                match host.chat(id, limit) {
                    Some(chat) => {
                        self.link.open_chat(Some(id.to_string()));
                        self.reply(json!({"t":"chat","chat":chat}));
                    }
                    None => self.error("That chat is gone."),
                }
            }
            "unsubscribe" => self.link.open_chat(None),
            "send" => {
                let chat = str_field(msg, "chat");
                match host.send(chat, str_field(msg, "text")) {
                    Ok(()) => self.reply(json!({"t":"sent","chat":chat})),
                    Err(why) => self.error(why),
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
            "orch_open" => match host.orchestrator() {
                Ok(id) => self.reply(json!({"t":"orch_chat","id":id})),
                Err(why) => self.error(why),
            },
            "orch" => match host.orchestrator() {
                Ok(id) => match host.send(&id, str_field(msg, "text")) {
                    Ok(()) => self.reply(json!({"t":"orch_chat","id":id})),
                    Err(why) => self.error(why),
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
                        let _ = out.send(json!({"t":"audio","wav":wav}));
                    }
                    Err(why) => {
                        let _ = out.send(json!({"t":"error","msg":why}));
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
