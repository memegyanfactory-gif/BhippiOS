//! The phone server: HTTPS on this PC's private LAN addresses (never
//! `0.0.0.0`), the phone app's files, pairing, and each phone's session
//! over a WebSocket (`/ws`) or the long-poll fallback (`/api/sync`).
//!
//! Plain threads: one accepts per address, one per connection, and a hub
//! thread that turns the core's updates into "what is stale" messages.

use std::collections::HashMap;
use std::io::{self, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_protocol::AgentEvent;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use crate::host::PhoneHost;
use crate::http::{self, Request, Response};
use crate::input::InputSink;
use crate::net::Socket;
use crate::pairing::{Devices, PairRequest, Pairing, RequestState};
use crate::session::{Link, Out, Session};
use crate::tls::Identity;
use crate::voice::VoiceBackend;
use crate::wire::{self, Wire};
use crate::{PhoneEvent, Tap, assets, lan};

type Tls = StreamOwned<ServerConnection, Socket>;

/// The port phones are told to use, unless taken.
pub const DEFAULT_PORT: u16 = 47820;

/// Where the server listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bind {
    /// This PC's private LAN addresses.
    Lan,
    /// 127.0.0.1 only (tests and the smoke run: no firewall prompt).
    Loopback,
}

pub struct PhoneOptions {
    /// Where the certificates are kept (`<data>/phone`).
    pub dir: PathBuf,
    pub pc_name: String,
    /// 0: any free port.
    pub port: u16,
    pub bind: Bind,
    pub input_enabled: bool,
}

/// A phone connected right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub device_id: String,
    pub name: String,
    pub address: IpAddr,
}

struct SyncSession {
    session: Mutex<Session>,
    rx: Mutex<Receiver<Out>>,
}

/// What every thread of the server shares.
pub struct Shared {
    pub host: Arc<dyn PhoneHost>,
    pub voice: Arc<dyn VoiceBackend>,
    pub input: Arc<dyn InputSink>,
    pub devices: Devices,
    pub pairing: Mutex<Pairing>,
    pub links: Mutex<Vec<Arc<Link>>>,
    pub input_enabled: AtomicBool,
    pub input_paused: AtomicBool,
    pub pc_name: String,
    events: async_channel::Sender<PhoneEvent>,
    tls: Arc<ServerConfig>,
    identity: Identity,
    stopping: AtomicBool,
    allow_loopback: bool,
    next_id: AtomicU64,
    syncs: Mutex<HashMap<String, Arc<SyncSession>>>,
    taps: Mutex<Taps>,
    /// Wakes the hub thread.
    nudge: SyncSender<Tap>,
    /// The desktop's colours.
    theme: Mutex<Value>,
    /// Phones watching the viewport.
    watching: Mutex<usize>,
}

/// The app's updates so far.
#[derive(Default)]
struct Taps {
    count: u64,
    /// The reply each chat is writing and its text so far, which its log
    /// has only once it is done.
    writing: HashMap<String, (String, String)>,
}

impl Taps {
    fn note(&mut self, update: &bhippi_core::CoreUpdate) -> u64 {
        self.count += 1;
        match &update.event {
            AgentEvent::MessageDelta { message_id, text } => {
                let entry = self.writing.entry(update.chat_id.clone()).or_default();
                if entry.0 != *message_id {
                    *entry = (message_id.clone(), String::new());
                }
                entry.1.push_str(text);
            }
            AgentEvent::MessageDone { .. } | AgentEvent::Status { .. } => {
                self.writing.remove(&update.chat_id);
            }
            _ => {}
        }
        self.count
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    pub fn emit(&self, event: PhoneEvent) {
        let _ = self.events.try_send(event);
    }

    /// How many updates came so far, and the reply `chat` is writing.
    pub(crate) fn taps_of(&self, chat: &str) -> (u64, Option<(String, String)>) {
        let taps = lock(&self.taps);
        (taps.count, taps.writing.get(chat).cloned())
    }

    /// Has the hub thread look at once.
    pub(crate) fn nudge(&self) {
        let _ = self.nudge.try_send(Tap::Nudge);
    }

    /// A phone changed the chat's model: every phone showing it hears.
    pub(crate) fn chat_changed(&self, _chat: &str) {
        let _ = self.nudge.try_send(Tap::Changed);
    }

    pub(crate) fn theme(&self) -> Value {
        lock(&self.theme).clone()
    }

    /// Counts the phones watching the viewport; the app hears of the first
    /// and the last.
    pub(crate) fn view_watched(&self, app: &dyn crate::PhoneApp, on: bool) {
        let mut watching = lock(&self.watching);
        *watching = if on { *watching + 1 } else { watching.saturating_sub(1) };
        match (on, *watching) {
            (true, 1) => app.watched(true),
            (false, 0) => {
                app.watched(false);
                app.viewport().clear();
            }
            _ => {}
        }
    }

    fn connections(&self) -> Vec<Connection> {
        let mut out: Vec<Connection> = lock(&self.links)
            .iter()
            .filter(|l| !l.closed.load(Ordering::SeqCst))
            .map(|l| Connection {
                device_id: l.device_id.clone(),
                name: l.device_name.clone(),
                address: l.address,
            })
            .collect();
        out.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        out.dedup_by(|a, b| a.device_id == b.device_id);
        out
    }

    fn add_link(&self, link: Arc<Link>) {
        lock(&self.links).push(link);
        self.emit(PhoneEvent::Connections);
    }

    fn drop_link(&self, id: u64) {
        lock(&self.links).retain(|l| l.id != id);
        self.emit(PhoneEvent::Connections);
    }

    fn new_link(
        &self,
        device: &crate::pairing::Device,
        address: IpAddr,
        sync_id: String,
    ) -> (Arc<Link>, Receiver<Out>) {
        let (tx, rx) = mpsc::channel();
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        (Arc::new(Link::new(id, device, address, tx, sync_id)), rx)
    }
}

/// The running server. Stops when dropped.
pub struct PhoneServer {
    shared: Arc<Shared>,
    addresses: Vec<SocketAddr>,
}

impl PhoneServer {
    /// Starts listening. Returns the server, its events for the app, and the
    /// sender the app feeds the core's updates into.
    pub fn start(
        options: PhoneOptions,
        host: Arc<dyn PhoneHost>,
        voice: Arc<dyn VoiceBackend>,
        input: Arc<dyn InputSink>,
        devices: Devices,
    ) -> io::Result<(Self, async_channel::Receiver<PhoneEvent>, SyncSender<Tap>)> {
        let (ips, allow_loopback): (Vec<Ipv4Addr>, bool) = match options.bind {
            Bind::Lan => (lan::current(), false),
            Bind::Loopback => (vec![Ipv4Addr::LOCALHOST], true),
        };
        if ips.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "This PC is not on a private network (Wi-Fi or Ethernet), so phones cannot reach it.",
            ));
        }
        let listeners = bind_all(&ips, options.port)?;
        let addresses: Vec<SocketAddr> =
            listeners.iter().filter_map(|l| l.local_addr().ok()).collect();
        let mut cert_ips: Vec<IpAddr> = ips.iter().map(|ip| IpAddr::V4(*ip)).collect();
        if !cert_ips.contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)) {
            cert_ips.push(IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
        let identity = Identity::load_or_create(
            &options.dir,
            &options.pc_name,
            &cert_ips,
            std::time::SystemTime::now(),
        )?;
        let tls = identity.server_config()?;
        let (events_tx, events_rx) = async_channel::bounded(256);
        let (tap_tx, tap_rx) = mpsc::sync_channel(4096);
        let shared = Arc::new(Shared {
            host,
            voice,
            input,
            devices,
            pairing: Mutex::new(Pairing::new()),
            links: Mutex::new(Vec::new()),
            input_enabled: AtomicBool::new(options.input_enabled),
            input_paused: AtomicBool::new(false),
            pc_name: options.pc_name,
            events: events_tx,
            tls,
            identity,
            stopping: AtomicBool::new(false),
            allow_loopback,
            next_id: AtomicU64::new(1),
            syncs: Mutex::new(HashMap::new()),
            taps: Mutex::default(),
            nudge: tap_tx.clone(),
            theme: Mutex::new(crate::views::theme_vars(&bhippi_ui::theme::Theme::dark())),
            watching: Mutex::new(0),
        });
        for listener in listeners {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("bhippi-phone-accept".into())
                .spawn(move || accept_loop(listener, shared))?;
        }
        let hub_shared = shared.clone();
        std::thread::Builder::new()
            .name("bhippi-phone-hub".into())
            .spawn(move || hub_loop(tap_rx, hub_shared))?;
        Ok((Self { shared, addresses }, events_rx, tap_tx))
    }

    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    pub fn port(&self) -> u16 {
        self.addresses.first().map_or(0, SocketAddr::port)
    }

    /// The page's address on the first (default-route) address.
    pub fn url(&self) -> Option<String> {
        self.addresses.first().map(|a| format!("https://{a}/"))
    }

    /// What the QR code holds: the page, the pairing code and the
    /// certificate's fingerprint.
    pub fn pairing_url(&self) -> Option<String> {
        let code = self.code();
        let fp = self.shared.identity.short_fingerprint().replace(':', "");
        self.url().map(|u| format!("{u}#pair={code}&fp={fp}"))
    }

    pub fn code(&self) -> String {
        lock(&self.shared.pairing).code(Instant::now())
    }

    pub fn new_code(&self) {
        lock(&self.shared.pairing).renew(Instant::now());
    }

    pub fn fingerprint(&self) -> String {
        self.shared.identity.short_fingerprint()
    }

    pub fn ca_der(&self) -> Vec<u8> {
        self.shared.identity.ca_der.clone()
    }

    /// Phones waiting for Allow / Deny.
    pub fn pending(&self) -> Vec<PairRequest> {
        lock(&self.shared.pairing).pending(Instant::now())
    }

    pub fn answer(&self, request_id: &str, allow: bool) {
        let answered = lock(&self.shared.pairing).answer(
            request_id,
            allow,
            &self.shared.devices,
            Instant::now(),
        );
        if answered {
            self.shared.emit(PhoneEvent::Pairing);
            if allow {
                self.shared.emit(PhoneEvent::Devices);
            }
        }
    }

    /// Unpairs a phone: its connections are closed at once.
    pub fn remove_device(&self, id: &str) {
        self.shared.devices.remove(id);
        close_device(&self.shared, id, "This phone was removed on the PC.");
        self.shared.emit(PhoneEvent::Devices);
    }

    pub fn set_input_enabled(&self, on: bool) {
        self.shared.input_enabled.store(on, Ordering::SeqCst);
        broadcast_input_state(&self.shared);
    }

    /// Stop on the PC: phone input pauses until allowed again.
    pub fn set_input_paused(&self, paused: bool) {
        self.shared.input_paused.store(paused, Ordering::SeqCst);
        broadcast_input_state(&self.shared);
    }

    pub fn input_paused(&self) -> bool {
        self.shared.input_paused.load(Ordering::SeqCst)
    }

    /// The desktop's colours; phones follow when they change.
    pub fn set_theme(&self, theme: &bhippi_ui::theme::Theme) {
        let vars = crate::views::theme_vars(theme);
        let mut kept = lock(&self.shared.theme);
        if *kept == vars {
            return;
        }
        kept.clone_from(&vars);
        drop(kept);
        for link in lock(&self.shared.links).iter() {
            link.send(json!({"t":"theme","theme":vars}));
        }
    }

    pub fn connections(&self) -> Vec<Connection> {
        self.shared.connections()
    }

    /// Stops listening and closes every phone's connection.
    pub fn stop(&self) {
        if self.shared.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        for link in lock(&self.shared.links).iter() {
            link.close(json!({"t":"bye","reason":"Phone mode was turned off on the PC."}));
        }
        self.shared.nudge();
        // The accepting threads wait for a phone: one last visit ends them.
        for address in &self.addresses {
            let _ = TcpStream::connect_timeout(address, Duration::from_millis(300));
        }
    }
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn broadcast_input_state(shared: &Shared) {
    let enabled = shared.input_enabled.load(Ordering::SeqCst);
    let paused = shared.input_paused.load(Ordering::SeqCst);
    let reason = if !enabled {
        Some(crate::input::Refused::Disabled.message())
    } else if paused {
        Some(crate::input::Refused::Paused.message())
    } else {
        None
    };
    for link in lock(&shared.links).iter() {
        link.send(json!({"t":"input","allowed":enabled && !paused,"reason":reason}));
    }
}

fn close_device(shared: &Shared, device_id: &str, reason: &str) {
    for link in lock(&shared.links).iter().filter(|l| l.device_id == device_id) {
        link.close(json!({"t":"bye","reason":reason,"forget":true}));
    }
    lock(&shared.syncs).retain(|_, s| lock(&s.session).link.device_id != device_id);
}

/// Binds `port` (or the next free one up to +10) on every address; the
/// first address decides the port.
fn bind_all(ips: &[Ipv4Addr], port: u16) -> io::Result<Vec<TcpListener>> {
    // While every button is pressed, only this PC can reach it.
    let ips = if bhippi_protocol::hands_tied() { &[Ipv4Addr::LOCALHOST] } else { ips };
    let first = ips[0];
    let mut last_err = None;
    let candidates: Vec<u16> =
        if port == 0 { vec![0] } else { (port..port.saturating_add(10)).collect() };
    for candidate in candidates {
        match TcpListener::bind((first, candidate)) {
            Ok(listener) => {
                let port = listener.local_addr()?.port();
                let mut out = vec![listener];
                for ip in &ips[1..] {
                    // Other networks are best effort (a VPN or a VM switch).
                    if let Ok(more) = TcpListener::bind((*ip, port)) {
                        out.push(more);
                    }
                }
                return Ok(out);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("no port")))
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    while !shared.stopping.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if shared.stopping.load(Ordering::SeqCst) {
                    return;
                }
                if !lan::peer_allowed(peer.ip(), shared.allow_loopback) {
                    continue;
                }
                let shared = shared.clone();
                let _ = std::thread::Builder::new()
                    .name("bhippi-phone-conn".into())
                    .spawn(move || serve(stream, peer, shared));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn serve(stream: TcpStream, peer: SocketAddr, shared: Arc<Shared>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let Ok(conn) = ServerConnection::new(shared.tls.clone()) else { return };
    let mut reader = BufReader::new(StreamOwned::new(conn, Socket::new(stream)));
    loop {
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let request = match http::read_request(&mut reader) {
            Ok(Some(request)) => request,
            Ok(None) | Err(_) => return,
        };
        if !http::host_allowed(request.header("host")) {
            let _ = http::write_response(
                reader.get_mut(),
                &Response::error(403, "Use the address shown on the PC."),
                true,
            );
            return;
        }
        if request.path == "/ws" && request.wants_websocket() {
            let Some(accept) = http::websocket_accept(&request) else {
                let _ = http::write_response(
                    reader.get_mut(),
                    &Response::error(400, "Bad WebSocket request."),
                    true,
                );
                return;
            };
            if !reader.buffer().is_empty() {
                return;
            }
            let mut stream = reader.into_inner();
            if stream.write_all(accept.as_bytes()).and_then(|()| stream.flush()).is_err() {
                return;
            }
            websocket(stream, peer.ip(), &shared);
            return;
        }
        let close = request.closes();
        let response = route(&request, peer.ip(), &shared);
        if http::write_response(reader.get_mut(), &response, close).is_err() || close {
            return;
        }
    }
}

fn mobileconfig(ca_der: &[u8], pc_name: &str) -> String {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(ca_der);
    let uuid1 = uuid::Uuid::new_v4();
    let uuid2 = uuid::Uuid::new_v4();
    let name = pc_name.replace(['<', '>', '&'], "");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>PayloadContent</key><array><dict>
<key>PayloadCertificateFileName</key><string>bhippi-ca.cer</string>
<key>PayloadContent</key><data>{b64}</data>
<key>PayloadDescription</key><string>Lets this iPhone trust Bhippi OS on {name} (private network addresses only).</string>
<key>PayloadDisplayName</key><string>Bhippi OS local CA ({name})</string>
<key>PayloadIdentifier</key><string>os.bhippi.phone.ca.{uuid1}</string>
<key>PayloadType</key><string>com.apple.security.root</string>
<key>PayloadUUID</key><string>{uuid1}</string>
<key>PayloadVersion</key><integer>1</integer>
</dict></array>
<key>PayloadDisplayName</key><string>Bhippi OS on {name}</string>
<key>PayloadIdentifier</key><string>os.bhippi.phone.{uuid2}</string>
<key>PayloadType</key><string>Configuration</string>
<key>PayloadUUID</key><string>{uuid2}</string>
<key>PayloadVersion</key><integer>1</integer>
</dict></plist>
"#
    )
}

fn json_body(request: &Request) -> Value {
    serde_json::from_slice(&request.body).unwrap_or(Value::Null)
}

/// Answers a plain HTTP request.
pub(crate) fn route(request: &Request, peer: IpAddr, shared: &Arc<Shared>) -> Response {
    let method = request.method.as_str();
    let path = request.path.as_str();
    if method == "GET"
        && let Some(response) = assets::respond(request)
    {
        return response;
    }
    match (method, path) {
        ("GET", "/api/ping") => Response::json(200, &json!({"ok":true,"pc":shared.pc_name})),
        ("GET", "/bhippi-ca.cer") => {
            Response::new(200, "application/x-x509-ca-cert", shared.identity.ca_der.clone())
                .with("Content-Disposition", "attachment; filename=\"bhippi-ca.cer\"")
        }
        ("GET", "/bhippi.mobileconfig") => Response::new(
            200,
            "application/x-apple-aspen-config",
            mobileconfig(&shared.identity.ca_der, &shared.pc_name),
        )
        .with("Content-Disposition", "attachment; filename=\"bhippi.mobileconfig\""),
        ("POST", "/api/pair") => {
            let body = json_body(request);
            let code = body.get("code").and_then(Value::as_str).unwrap_or_default();
            let name = body.get("name").and_then(Value::as_str).unwrap_or("Phone");
            let result = lock(&shared.pairing).request(code, name, peer, Instant::now());
            match result {
                Ok(pending) => {
                    shared.emit(PhoneEvent::Pairing);
                    Response::json(200, &json!({"request":pending.id,"pc":shared.pc_name}))
                }
                Err(err) => {
                    let status =
                        if err == crate::pairing::PairError::TooManyTries { 429 } else { 403 };
                    Response::error(status, err.message())
                }
            }
        }
        ("GET", p) if p.starts_with("/api/pair/") => {
            let id = &p["/api/pair/".len()..];
            let state = lock(&shared.pairing).poll(id, peer, Instant::now());
            match state {
                Some(RequestState::Pending) => Response::json(200, &json!({"state":"pending"})),
                Some(RequestState::Approved { device, token }) => {
                    if token.is_some() {
                        shared.emit(PhoneEvent::Pairing);
                    }
                    Response::json(
                        200,
                        &json!({"state":"approved","token":token,"device":device.name,"pc":shared.pc_name}),
                    )
                }
                Some(RequestState::Denied) => Response::json(200, &json!({"state":"denied"})),
                Some(RequestState::Expired) | None => {
                    Response::json(200, &json!({"state":"expired"}))
                }
            }
        }
        ("POST", "/api/sync") => sync(request, peer, shared),
        ("GET" | "POST", _) => Response::error(404, "Not found."),
        _ => Response::error(405, "Method not allowed."),
    }
}

/// The long-poll fallback: messages in, then events out (waiting up to
/// 20 s for some when none were sent).
fn sync(request: &Request, peer: IpAddr, shared: &Arc<Shared>) -> Response {
    let Some(device) = request.bearer().and_then(|t| shared.devices.check(t)) else {
        return Response::error(401, "This phone is not paired.");
    };
    let body = json_body(request);
    let sid = body.get("sid").and_then(Value::as_str).unwrap_or_default().to_string();
    let existing = lock(&shared.syncs)
        .get(&sid)
        .cloned()
        .filter(|s| lock(&s.session).link.device_id == device.id);
    let (sid, sync) = match existing {
        Some(sync) => (sid, sync),
        None => {
            if lock(&shared.syncs).len() >= 16 {
                return Response::error(429, "Too many phones are connected.");
            }
            let sid = crate::pairing::random_token(12);
            let (link, rx) = shared.new_link(&device, peer, sid.clone());
            shared.devices.touch(&device.id, &peer.to_string());
            let session = Session::new(link.clone(), shared.clone());
            session.greet(&body);
            shared.add_link(link);
            let sync = Arc::new(SyncSession { session: Mutex::new(session), rx: Mutex::new(rx) });
            lock(&shared.syncs).insert(sid.clone(), sync.clone());
            (sid, sync)
        }
    };
    let msgs = body.get("msgs").and_then(Value::as_array).cloned().unwrap_or_default();
    {
        let mut session = lock(&sync.session);
        for msg in msgs.iter().take(400) {
            session.handle(msg);
        }
    }
    let mut events = Vec::new();
    // Answers go to the poll that is waiting already; only without one do
    // they come back here. (Waiting for it here would hold up to 20 s.)
    let rx = if msgs.is_empty() { Some(lock(&sync.rx)) } else { sync.rx.try_lock().ok() };
    if let Some(rx) = rx {
        let wait = if msgs.is_empty() { Duration::from_secs(20) } else { Duration::ZERO };
        let mut next = rx.recv_timeout(wait).ok();
        while let Some(out) = next {
            events.extend(match out {
                Out::Json(value) => Some(value),
                Out::Picture(bytes) => {
                    use base64::Engine as _;
                    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                    Some(json!({"t":"picture","b64":b64}))
                }
                Out::Readable => None,
            });
            next = if events.len() < 500 { rx.try_recv().ok() } else { None };
        }
    }
    lock(&sync.session).link.went(events.len());
    let response = Response::json(200, &json!({"sid":sid,"events":events}));
    match wire::gzip(&response.body, 5).filter(|_| request.accepts_gzip()) {
        Some(packed) if response.body.len() > 900 => {
            Response::new(200, response.content_type, packed).with("Content-Encoding", "gzip")
        }
        _ => response,
    }
}

fn ws_quiet(err: &tungstenite::Error) -> bool {
    matches!(err, tungstenite::Error::Io(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
}

/// A phone's WebSocket: `hello` with its token first, then messages both ways.
fn websocket(stream: Tls, peer: IpAddr, shared: &Arc<Shared>) {
    let config =
        WebSocketConfig::default().max_message_size(Some(1 << 20)).max_frame_size(Some(1 << 20));
    let mut ws = WebSocket::from_raw_socket(stream, Role::Server, Some(config));
    let _ = ws.get_ref().sock.tcp.set_read_timeout(Some(Duration::from_secs(10)));
    // The token comes in the first message, never in the URL.
    let hello = match ws.read() {
        Ok(Message::Text(text)) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(|v| v.get("t").and_then(Value::as_str) == Some("hello")),
        _ => None,
    }
    .unwrap_or_default();
    let device =
        hello.get("token").and_then(Value::as_str).and_then(|token| shared.devices.check(token));
    let packs = hello.get("z").and_then(Value::as_bool).unwrap_or(false);
    let Some(device) = device else {
        let _ = ws.send(Message::text(
            json!({"t":"bye","reason":"This phone is not paired.","forget":true}).to_string(),
        ));
        let _ = ws.close(None);
        let _ = ws.flush();
        return;
    };
    shared.devices.touch(&device.id, &peer.to_string());
    let (link, rx) = shared.new_link(&device, peer, String::new());
    let mut session = Session::new(link.clone(), shared.clone());
    shared.add_link(link.clone());
    session.greet(&hello);
    // From here on this thread sleeps until the phone or Bhippi has
    // something to say. What came with the hello is read first.
    if ws.get_mut().sock.watch(link.out.clone()).is_ok() {
        let _ = link.out.send(Out::Readable);
        talk(&mut ws, &mut session, &link, &rx, shared, packs);
    }
    session.close();
    shared.drop_link(link.id);
}

/// A phone's conversation, until it goes or is sent away.
fn talk(
    ws: &mut WebSocket<Tls>,
    session: &mut Session,
    link: &Link,
    rx: &Receiver<Out>,
    shared: &Shared,
    packs: bool,
) {
    let mut last_heard = Instant::now();
    loop {
        let mut next = match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(out) => Some(out),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Some(out) = next {
            let sent = match out {
                Out::Readable => loop {
                    match ws.read() {
                        Ok(Message::Text(text)) => {
                            last_heard = Instant::now();
                            if let Ok(msg) = serde_json::from_str::<Value>(&text) {
                                session.handle(&msg);
                            }
                        }
                        Ok(Message::Close(_)) => return,
                        Ok(_) => last_heard = Instant::now(),
                        Err(err) if ws_quiet(&err) => break Ok(()),
                        Err(_) => return,
                    }
                },
                Out::Json(value) => {
                    link.went(1);
                    ws.write(match wire::encode(&value, packs) {
                        Wire::Text(text) => Message::text(text),
                        Wire::Binary(bytes) => Message::binary(bytes),
                    })
                }
                Out::Picture(bytes) => ws.write(Message::binary(bytes)),
            };
            if sent.is_err() {
                return;
            }
            next = rx.try_recv().ok();
        }
        if ws.flush().is_err_and(|err| !ws_quiet(&err)) {
            return;
        }
        if link.closed.load(Ordering::SeqCst) || shared.stopping.load(Ordering::SeqCst) {
            let _ = ws.close(None);
            let _ = ws.flush();
            return;
        }
        // The phone pings every 15 s; a silent phone is gone.
        if last_heard.elapsed() > Duration::from_secs(60) {
            return;
        }
    }
}

/// Feeds the core's updates to the sessions and tells phones what is stale.
fn hub_loop(taps: Receiver<Tap>, shared: Arc<Shared>) {
    let mut pending_seen: Vec<String> = Vec::new();
    let mut last_housekeeping = Instant::now();
    // When a phone has something waiting to be told.
    let mut due: Option<Instant> = None;
    loop {
        let wait = due.map_or(Duration::from_secs(1), |at| {
            at.saturating_duration_since(Instant::now()).min(Duration::from_secs(1))
        });
        let mut next = match taps.recv_timeout(wait) {
            Ok(tap) => Some(tap),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let links: Vec<Arc<Link>> = lock(&shared.links).clone();
        // A burst is taken in as a whole before anything is sent.
        while let Some(tap) = next {
            match &tap {
                Tap::Update(update) => {
                    let number = lock(&shared.taps).note(update);
                    shared.host.note(update);
                    for link in &links {
                        link.on_update(update, number, &shared);
                    }
                }
                Tap::Changed => links.iter().for_each(|link| link.on_changed()),
                Tap::Nudge => {}
            }
            next = taps.try_recv().ok();
        }
        let now = Instant::now();
        due = links.iter().filter_map(|link| link.flush(now, &shared)).min();
        if now.duration_since(last_housekeeping) >= Duration::from_secs(1) {
            last_housekeeping = now;
            // Long-poll sessions nobody polls any more.
            let stale: Vec<String> = lock(&shared.syncs)
                .iter()
                .filter(|(_, s)| {
                    let session = lock(&s.session);
                    let idle = lock(&session.link.last_active).elapsed() > Duration::from_secs(60);
                    idle || session.link.closed.load(Ordering::SeqCst)
                })
                .map(|(k, _)| k.clone())
                .collect();
            for sid in stale {
                if let Some(sync) = lock(&shared.syncs).remove(&sid) {
                    let mut session = lock(&sync.session);
                    let id = session.link.id;
                    session.close();
                    drop(session);
                    shared.drop_link(id);
                }
            }
            // Requests that expired on their own.
            let pending: Vec<String> =
                lock(&shared.pairing).pending(now).into_iter().map(|r| r.id).collect();
            if pending != pending_seen {
                pending_seen = pending;
                shared.emit(PhoneEvent::Pairing);
            }
        }
    }
}
