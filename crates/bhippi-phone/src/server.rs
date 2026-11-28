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

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use crate::host::PhoneHost;
use crate::http::{self, Request, Response};
use crate::input::InputSink;
use crate::pairing::{Devices, PairRequest, Pairing, RequestState};
use crate::session::{Link, Session};
use crate::tls::Identity;
use crate::voice::VoiceBackend;
use crate::{PhoneEvent, Tap, assets, lan};

type Tls = StreamOwned<ServerConnection, TcpStream>;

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
    rx: Mutex<Receiver<Value>>,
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
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    pub fn emit(&self, event: PhoneEvent) {
        let _ = self.events.try_send(event);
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
    ) -> (Arc<Link>, Receiver<Value>) {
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
        });
        for listener in listeners {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("bhippi-phone-accept".into())
                .spawn(move || accept_loop(listener, shared))?;
        }
        let (tap_tx, tap_rx) = mpsc::sync_channel(4096);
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

    pub fn connections(&self) -> Vec<Connection> {
        self.shared.connections()
    }

    /// Stops listening and closes every phone's connection.
    pub fn stop(&self) {
        if self.shared.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        for link in lock(&self.shared.links).iter() {
            link.send(json!({"t":"bye","reason":"Phone mode was turned off on the PC."}));
            link.closed.store(true, Ordering::SeqCst);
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
        link.send(json!({"t":"bye","reason":reason,"forget":true}));
        link.closed.store(true, Ordering::SeqCst);
    }
    lock(&shared.syncs).retain(|_, s| lock(&s.session).link.device_id != device_id);
}

/// Binds `port` (or the next free one up to +10) on every address; the
/// first address decides the port.
fn bind_all(ips: &[Ipv4Addr], port: u16) -> io::Result<Vec<TcpListener>> {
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
                for l in &out {
                    l.set_nonblocking(true)?;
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
                if !lan::peer_allowed(peer.ip(), shared.allow_loopback) {
                    continue;
                }
                let shared = shared.clone();
                let _ = std::thread::Builder::new()
                    .name("bhippi-phone-conn".into())
                    .spawn(move || serve(stream, peer, shared));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn serve(stream: TcpStream, peer: SocketAddr, shared: Arc<Shared>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let Ok(conn) = ServerConnection::new(shared.tls.clone()) else { return };
    let mut reader = BufReader::new(StreamOwned::new(conn, stream));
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
        && let Some(asset) = assets::get(path)
    {
        return Response::new(200, asset.content_type, asset.body)
            .with("Cache-Control", asset.cache);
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
            session.greet();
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
    let wait = if msgs.is_empty() { Duration::from_secs(20) } else { Duration::from_millis(0) };
    let mut events = Vec::new();
    let rx = lock(&sync.rx);
    if let Ok(first) = rx.recv_timeout(wait) {
        events.push(first);
    }
    while let Ok(more) = rx.try_recv() {
        events.push(more);
        if events.len() >= 500 {
            break;
        }
    }
    Response::json(200, &json!({"sid":sid,"events":events}))
}

fn ws_quiet(err: &tungstenite::Error) -> bool {
    matches!(err, tungstenite::Error::Io(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
}

/// A phone's WebSocket: `hello` with its token first, then messages both ways.
fn websocket(stream: Tls, peer: IpAddr, shared: &Arc<Shared>) {
    let config =
        WebSocketConfig::default().max_message_size(Some(1 << 20)).max_frame_size(Some(1 << 20));
    let mut ws = WebSocket::from_raw_socket(stream, Role::Server, Some(config));
    let _ = ws.get_ref().sock.set_read_timeout(Some(Duration::from_secs(10)));
    // The token comes in the first message, never in the URL.
    let device = match ws.read() {
        Ok(Message::Text(text)) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(|v| v.get("t").and_then(Value::as_str) == Some("hello"))
            .and_then(|v| v.get("token").and_then(Value::as_str).map(str::to_string))
            .and_then(|token| shared.devices.check(&token)),
        _ => None,
    };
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
    session.greet();
    let _ = ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(20)));
    let mut last_heard = Instant::now();
    'conn: loop {
        if link.closed.load(Ordering::SeqCst) || shared.stopping.load(Ordering::SeqCst) {
            while let Ok(value) = rx.try_recv() {
                let _ = ws.send(Message::text(value.to_string()));
            }
            let _ = ws.close(None);
            let _ = ws.flush();
            break;
        }
        // Read everything that is there.
        loop {
            match ws.read() {
                Ok(Message::Text(text)) => {
                    last_heard = Instant::now();
                    if let Ok(msg) = serde_json::from_str::<Value>(&text) {
                        session.handle(&msg);
                    }
                }
                Ok(Message::Close(_)) => break 'conn,
                Ok(_) => last_heard = Instant::now(),
                Err(err) if ws_quiet(&err) => break,
                Err(_) => break 'conn,
            }
        }
        while let Ok(value) = rx.try_recv() {
            if ws.write(Message::text(value.to_string())).is_err() {
                break 'conn;
            }
        }
        match ws.flush() {
            Ok(()) => {}
            Err(err) if ws_quiet(&err) => {}
            Err(_) => break,
        }
        // The phone pings every 15 s; a silent phone is gone.
        if last_heard.elapsed() > Duration::from_secs(60) {
            break;
        }
    }
    session.close();
    shared.drop_link(link.id);
}

/// Feeds the core's updates to the sessions and tells phones what is stale.
fn hub_loop(taps: Receiver<Tap>, shared: Arc<Shared>) {
    let mut pending_seen: Vec<String> = Vec::new();
    let mut last_housekeeping = Instant::now();
    loop {
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        match taps.recv_timeout(Duration::from_millis(120)) {
            Ok(tap) => {
                let links: Vec<Arc<Link>> = lock(&shared.links).clone();
                for link in &links {
                    match &tap {
                        Tap::Update(update) => link.on_update(update, &shared),
                        Tap::Changed => link.on_changed(),
                    }
                }
                // Drain a burst before flushing.
                while let Ok(tap) = taps.try_recv() {
                    for link in &links {
                        match &tap {
                            Tap::Update(update) => link.on_update(update, &shared),
                            Tap::Changed => link.on_changed(),
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                // The app is gone (or the tap was never wired): keep serving.
                std::thread::sleep(Duration::from_millis(120));
            }
        }
        let now = Instant::now();
        for link in lock(&shared.links).iter() {
            link.flush(now);
        }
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
