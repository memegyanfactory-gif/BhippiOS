//! What the phone app costs on the wire and in time, measured by a client
//! that does what the web app does, against a server on 127.0.0.1 with a
//! 400-turn chat: `cargo run --release -p bhippi-phone --example measure`.
//!
//! With `BHIPPI_MEASURE_DB=<a copy of bhippi.db>` and
//! `BHIPPI_MEASURE_CHATS=<id,id,..>` it times opening those real chats
//! instead (open the copy, never the live file: the store migrates it).

mod common;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_phone::{Bind, CoreHost, Devices, PhoneOptions, PhoneServer};
use bhippi_store::Store;
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};
use tungstenite::Message;

static DOWN: AtomicU64 = AtomicU64::new(0);
static UP: AtomicU64 = AtomicU64::new(0);

/// Counts the bytes on the wire.
struct Counted(TcpStream);

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        DOWN.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Write for Counted {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.0.write(buf)?;
        UP.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

type Tls = rustls::StreamOwned<rustls::ClientConnection, Counted>;
type Ws = tungstenite::WebSocket<Tls>;

fn connect(config: &Arc<rustls::ClientConfig>, port: u16) -> Tls {
    let name = ServerName::try_from("127.0.0.1").unwrap();
    let conn = rustls::ClientConnection::new(config.clone(), name).unwrap();
    let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_nodelay(true).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    rustls::StreamOwned::new(conn, Counted(tcp))
}

/// GET on a kept connection; the status, its ETag and the body.
fn get(
    stream: &mut BufReader<Tls>,
    path: &str,
    etag: Option<&str>,
) -> (u16, Option<String>, Vec<u8>) {
    let tag = etag.map(|t| format!("If-None-Match: {t}\r\n")).unwrap_or_default();
    write!(
        stream.get_mut(),
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept-Encoding: gzip, deflate, br\r\n{tag}\r\n"
    )
    .unwrap();
    stream.get_mut().flush().unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    let status = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let (mut length, mut found) = (0, None);
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        let Some((k, v)) = line.trim().split_once(':') else { break };
        match k.to_ascii_lowercase().as_str() {
            "content-length" => length = v.trim().parse().unwrap(),
            "etag" => found = Some(v.trim().to_string()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).unwrap();
    (status, found, body)
}

fn send(ws: &mut Ws, value: Value) {
    ws.send(Message::text(value.to_string())).unwrap();
}

/// The next JSON message (inflated when it came packed).
fn next(ws: &mut Ws) -> Option<Value> {
    match ws.read().ok()? {
        Message::Text(text) => serde_json::from_str(&text).ok(),
        Message::Binary(bytes) if bytes.first() == Some(&1) => {
            let mut text = String::new();
            flate2::read::DeflateDecoder::new(&bytes[1..]).read_to_string(&mut text).ok()?;
            serde_json::from_str(&text).ok()
        }
        _ => Some(Value::Null),
    }
}

fn until(ws: &mut Ws, t: &str) -> Value {
    loop {
        let m = next(ws).expect("a message");
        if m["t"] == t {
            return m;
        }
    }
}

fn median(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() * 95 / 100])
}

fn down() -> u64 {
    DOWN.load(Ordering::Relaxed)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}

fn main() -> io::Result<()> {
    if let Ok(db) = std::env::var("BHIPPI_MEASURE_DB") {
        return real_chats(std::path::Path::new(&db));
    }
    let root = std::env::temp_dir().join(format!("bhippi-phone-measure-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let store: SharedStore =
        Arc::new(Mutex::new(Store::open_in_memory().map_err(io::Error::other)?));
    let (core, updates) = common::core(&store)?;
    let hub = core.hub();
    let (project, long) = common::fill_long(&store, &root)?;
    let host = Arc::new(CoreHost::new(hub.clone(), root.join("orchestrator"), "PC".into()));
    let devices = Devices::new(store.clone());
    let (_, token) = devices.add("Measure", "127.0.0.1");
    let (server, _events, tap) = PhoneServer::start(
        PhoneOptions {
            dir: root.join("phone"),
            pc_name: "PC".into(),
            port: 0,
            bind: Bind::Loopback,
            input_enabled: false,
        },
        host,
        Arc::new(common::NoVoice),
        Arc::new(common::NoInput),
        devices,
    )?;
    common::forward(updates, tap);
    let port = server.port();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(server.ca_der())).map_err(io::Error::other)?;
    let config = Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth(),
    );

    // The page's own files, first visit and again.
    let html = {
        let mut s = BufReader::new(connect(&config, port));
        let (_, _, body) = get(&mut s, "/", None);
        let mut text = String::new();
        if flate2::read::GzDecoder::new(&body[..]).read_to_string(&mut text).is_err() {
            text = String::from_utf8(body).unwrap();
        }
        text
    };
    let mut paths = vec!["/".to_string()];
    for attr in ["src=\"", "href=\""] {
        for part in html.split(attr).skip(1) {
            let path = part.split('"').next().unwrap_or_default().to_string();
            if path.starts_with('/') && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    let mut s = BufReader::new(connect(&config, port));
    let (from, t) = (down(), Instant::now());
    let mut tags = Vec::new();
    for path in &paths {
        let (status, tag, _) = get(&mut s, path, None);
        assert_eq!(status, 200, "{path}");
        tags.push(tag);
    }
    println!(
        "page, first visit      {:>9} bytes  {:>3} files {:>7.1} ms",
        down() - from,
        paths.len(),
        ms(t)
    );
    let (from, t) = (down(), Instant::now());
    for (path, tag) in paths.iter().zip(&tags) {
        // What a browser keeps for a year is not asked for again.
        if !path.contains("?v=") && !path.contains("icon") {
            get(&mut s, path, tag.as_deref());
        }
    }
    println!("page, again            {:>9} bytes             {:>7.1} ms", down() - from, ms(t));

    // From nothing to the projects on screen.
    let open = || {
        let t = Instant::now();
        let stream = connect(&config, port);
        use tungstenite::client::IntoClientRequest;
        let request = format!("wss://127.0.0.1:{port}/ws").into_client_request().unwrap();
        let (mut ws, _) = tungstenite::client(request, stream).unwrap();
        send(&mut ws, json!({"t":"hello","token":token,"v":2,"z":true}));
        until(&mut ws, "home");
        (ws, ms(t))
    };
    let times: Vec<f64> = (0..15)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(53));
            open().1
        })
        .collect();
    let (mid, p95) = median(times);
    println!("connect to projects    {mid:>9.1} ms median {p95:>9.1} ms p95");

    let (mut ws, _) = open();
    std::thread::sleep(Duration::from_millis(400));
    let times: Vec<f64> = (0..60)
        .map(|n| {
            std::thread::sleep(Duration::from_millis(17 + n % 13));
            let t = Instant::now();
            send(&mut ws, json!({"t":"ping"}));
            until(&mut ws, "pong");
            ms(t)
        })
        .collect();
    let (mid, p95) = median(times);
    println!("answer to a tap        {mid:>9.1} ms median {p95:>9.1} ms p95");

    for (what, ask, t) in [
        ("home", json!({"t":"home"}), "home"),
        ("project, 25 chats", json!({"t":"project","id":project}), "project"),
        ("project again", json!({"t":"project","id":project}), "project"),
        ("long chat", json!({"t":"chat","id":long,"limit":120}), "chat"),
    ] {
        let (from, at) = (down(), Instant::now());
        send(&mut ws, ask);
        let m = until(&mut ws, t);
        println!(
            "open: {what:<17}{:>9} bytes {:>22.1} ms  ({} bytes of JSON)",
            down() - from,
            ms(at),
            m.to_string().len()
        );
    }

    // One working turn in the open chat.
    let (from, up, t) = (down(), UP.load(Ordering::Relaxed), Instant::now());
    let worker = {
        let (hub, long) = (hub.clone(), long.clone());
        std::thread::spawn(move || common::stream_turn(&hub, &long, 1))
    };
    let (mut messages, mut whole) = (0, 0);
    let mut last = Instant::now();
    ws.get_ref().sock.0.set_read_timeout(Some(Duration::from_millis(700)))?;
    while !worker.is_finished() || last.elapsed() < Duration::from_millis(2500) {
        let Some(m) = next(&mut ws) else {
            last = last.min(Instant::now());
            if worker.is_finished() {
                break;
            }
            continue;
        };
        last = Instant::now();
        messages += 1;
        // As the first version of the app did: told it is stale, ask again.
        if m["t"] == "dirty" {
            if m["lists"] == true {
                send(&mut ws, json!({"t":"home"}));
            }
            for id in m["chats"].as_array().into_iter().flatten() {
                send(&mut ws, json!({"t":"chat","id":id,"limit":120}));
            }
        }
        whole += usize::from(m["t"] == "chat");
        if worker.is_finished() && t.elapsed() > Duration::from_secs(12) {
            break;
        }
    }
    println!(
        "one streamed turn      {:>9} bytes down {:>7} up, {messages} messages, whole chat sent {whole} times",
        down() - from,
        UP.load(Ordering::Relaxed) - up,
    );
    server.stop();
    let _ = std::fs::remove_dir_all(&root);
    std::process::exit(0);
}

/// Times opening real chats of a copy of the app's database, each five
/// times, the first as cold as the server is.
fn real_chats(db: &std::path::Path) -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("bhippi-phone-real-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let store: SharedStore = Arc::new(Mutex::new(Store::open(db).map_err(io::Error::other)?));
    let (core, updates) = common::core(&store)?;
    let hub = core.hub();
    let host = Arc::new(CoreHost::new(hub.clone(), root.join("orchestrator"), "PC".into()));
    let devices = Devices::new(store.clone());
    let (_, token) = devices.add("Measure", "127.0.0.1");
    let (server, _events, tap) = PhoneServer::start(
        PhoneOptions {
            dir: root.join("phone"),
            pc_name: "PC".into(),
            port: 0,
            bind: Bind::Loopback,
            input_enabled: false,
        },
        host,
        Arc::new(common::NoVoice),
        Arc::new(common::NoInput),
        devices,
    )?;
    common::forward(updates, tap);
    let port = server.port();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(server.ca_der())).map_err(io::Error::other)?;
    let config = Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth(),
    );
    let t = Instant::now();
    let stream = connect(&config, port);
    stream.sock.0.set_read_timeout(Some(Duration::from_secs(300)))?;
    use tungstenite::client::IntoClientRequest;
    let request = format!("wss://127.0.0.1:{port}/ws").into_client_request().unwrap();
    let (mut ws, _) = tungstenite::client(request, stream).unwrap();
    send(&mut ws, json!({"t":"hello","token":token,"v":2,"z":true}));
    let home = until(&mut ws, "home");
    println!("connect to projects    {:>9.1} ms ({} bytes of JSON)", ms(t), home.to_string().len());
    let chats = std::env::var("BHIPPI_MEASURE_CHATS").unwrap_or_default();
    for id in chats.split(',').filter(|s| !s.is_empty()) {
        let mut times = Vec::new();
        let mut size = 0;
        for _ in 0..5 {
            // Another screen in between, so the chat is asked for afresh.
            send(&mut ws, json!({"t":"home"}));
            until(&mut ws, "home");
            let (from, at) = (down(), Instant::now());
            send(&mut ws, json!({"t":"chat","id":id}));
            let m = until(&mut ws, "chat");
            times.push(ms(at));
            size = down() - from;
            let rows = m["chat"]["items"].as_array().map_or(0, Vec::len);
            if times.len() == 1 {
                println!("open {:.8}: first {:>9.1} ms, {size} bytes, {rows} rows", id, ms(at));
            }
        }
        let (mid, worst) = (median(times.clone()).0, times.iter().cloned().fold(0., f64::max));
        println!("open {:.8}: median {mid:>8.1} ms, worst {worst:>8.1} ms, {size} bytes", id);
    }
    server.stop();
    let _ = std::fs::remove_dir_all(&root);
    std::process::exit(0);
}
