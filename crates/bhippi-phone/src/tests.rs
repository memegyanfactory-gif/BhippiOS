//! The phone server against the real core and an echo agent: the host's
//! views and actions, then a whole phone over loopback (TLS that verifies
//! against Bhippi's CA, pairing with the PC's Allow, the WebSocket, chat,
//! input, pause and removal).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bhippi_core::{ChatHub, Core, NewChat, Placement, SharedStore};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, ChatOrigin, ChatStatus, Install,
    PermissionMode, SessionCommand, SessionHandle, StartOptions,
};
use bhippi_store::Store;
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};

use crate::host::{CoreHost, PhoneHost};
use crate::input::Action;
use crate::input::tests::Recorder;
use crate::pairing::Devices;
use crate::server::{Bind, PhoneOptions, PhoneServer};
use crate::voice::tests::FakeVoice;

/// Replies "Echo: <text>" to every message.
struct EchoAgent;

#[async_trait]
impl AgentAdapter for EchoAgent {
    fn id(&self) -> &str {
        "echo"
    }
    fn display_name(&self) -> &str {
        "Echo"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    async fn detect(&self) -> Option<Install> {
        None
    }
    async fn start(&self, _: StartOptions) -> Result<SessionHandle, AdapterError> {
        let (commands, commands_rx) = async_channel::unbounded();
        let (events_tx, events) = async_channel::unbounded();
        tokio::spawn(async move {
            let _ = events_tx.send(AgentEvent::SessionReady { native_session_id: None }).await;
            while let Ok(SessionCommand::Send(input)) = commands_rx.recv().await {
                let status = |status| AgentEvent::Status { status };
                let _ = events_tx.send(status(ChatStatus::Running)).await;
                let text = format!("Echo: {}", input.text.lines().next().unwrap_or_default());
                let _ =
                    events_tx.send(AgentEvent::MessageDone { message_id: "m".into(), text }).await;
                let _ = events_tx.send(status(ChatStatus::Idle)).await;
            }
        });
        Ok(SessionHandle { commands, events })
    }
}

struct Setup {
    _core: Core,
    store: SharedStore,
    hub: ChatHub,
    host: Arc<CoreHost>,
    dir: PathBuf,
    project: String,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup() -> Setup {
    let dir = std::env::temp_dir().join(format!("bhippi-phone-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let project = store.lock().unwrap().add_project(&dir.join("Shop").to_string_lossy()).unwrap();
    store.lock().unwrap().set_setting("default_agent", "echo").unwrap();
    store.lock().unwrap().set_setting(bhippi_core::orchestrator::AGENT_KEY, "echo").unwrap();
    let (core, _updates) = Core::new(store.clone(), vec![Arc::new(EchoAgent)]).unwrap();
    let hub = core.hub();
    let host = Arc::new(CoreHost::new(hub.clone(), dir.join("orchestrator"), "TEST-PC".into()));
    Setup { _core: core, store, hub, host, dir, project: project.id }
}

fn new_chat(s: &Setup, parent: Option<&str>) -> String {
    s.hub
        .create_chat(NewChat {
            project_id: s.project.clone(),
            agent_id: "echo".into(),
            model: None,
            effort: None,
            mode: PermissionMode::Ask,
            origin: if parent.is_some() { ChatOrigin::SubChat } else { ChatOrigin::User },
            parent_chat_id: parent.map(str::to_string),
            placement: Placement::Shared,
        })
        .unwrap()
        .id
}

fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_host_shows_projects_chats_and_runs_messages() {
    let s = setup();
    let parent = new_chat(&s, None);
    let child = new_chat(&s, Some(&parent));

    let home = s.host.home();
    assert_eq!(home.pc, "TEST-PC");
    assert_eq!(home.projects.len(), 1, "the Orchestrator's hidden project is not listed");
    assert_eq!(home.projects[0].chats, 2);
    assert_eq!(home.running, 0);
    assert!(home.projects[0].avatar.as_deref().is_some_and(|a| a.starts_with("data:image/")));

    let project = s.host.project(&s.project).unwrap();
    let order: Vec<(usize, &str)> =
        project.chats.iter().map(|c| (c.depth, c.id.as_str())).collect();
    assert_eq!(order, vec![(0, parent.as_str()), (1, child.as_str())]);

    s.host.send(&parent, "hello phone").unwrap();
    wait_until("the echo", || s.host.last_reply(&parent).as_deref() == Some("Echo: hello phone"));
    wait_until("idle", || s.host.status(&parent) == Some(ChatStatus::Idle));
    let chat = s.host.chat(&parent, 50).unwrap();
    assert_eq!(chat.project, "Shop");
    assert_eq!(chat.agent, "Echo");
    let texts: Vec<String> =
        chat.items
            .iter()
            .filter_map(|i| match i {
                crate::views::Item::User { text, .. }
                | crate::views::Item::Assistant { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
    assert_eq!(texts, vec!["hello phone".to_string(), "Echo: hello phone".to_string()]);
    assert!(s.host.send(&parent, "   ").is_err());
    assert!(s.host.chat("nope", 10).is_none());

    // The Orchestrator's run is made once, then reused.
    let orch = s.host.orchestrator().unwrap();
    assert_eq!(s.host.orchestrator().unwrap(), orch);
    assert!(s.host.chat(&orch, 10).unwrap().orchestrator);
    s.host.send(&orch, "status?").unwrap();
    // The core puts the Orchestrator's context before the first message.
    wait_until("the Orchestrator's reply", || {
        s.host.last_reply(&orch).is_some_and(|r| r.starts_with("Echo:"))
    });
    assert!(s.host.home().orchestrator.is_some());
}

// ---------------------------------------------------------------- a phone over loopback

fn tls_client(ca: &[u8], port: u16) -> rustls::StreamOwned<rustls::ClientConnection, TcpStream> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(ca.to_vec())).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from("127.0.0.1").unwrap();
    let conn = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
    let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    rustls::StreamOwned::new(conn, tcp)
}

/// One HTTPS request; the status and the JSON body.
fn https(
    ca: &[u8],
    port: u16,
    method: &str,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (u16, Value) {
    let mut stream = tls_client(ca, port);
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    stream.flush().unwrap();
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    let status: u16 = status_line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            length = v.trim().parse().unwrap();
        }
    }
    let mut buf = vec![0; length];
    reader.read_exact(&mut buf).unwrap();
    (status, serde_json::from_slice(&buf).unwrap_or(Value::Null))
}

type Ws = tungstenite::WebSocket<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>;

fn open_ws(ca: &[u8], port: u16) -> Ws {
    use tungstenite::client::IntoClientRequest;
    let stream = tls_client(ca, port);
    let request = format!("wss://127.0.0.1:{port}/ws").into_client_request().unwrap();
    let (ws, _) = tungstenite::client(request, stream).expect("the WebSocket opens");
    ws
}

fn send(ws: &mut Ws, value: Value) {
    ws.send(tungstenite::Message::text(value.to_string())).unwrap();
}

/// Reads until a message matches.
fn expect(ws: &mut Ws, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        match ws.read() {
            Ok(tungstenite::Message::Text(text)) => {
                let value: Value = serde_json::from_str(&text).unwrap();
                if ok(&value) {
                    return value;
                }
            }
            Ok(_) => {}
            Err(err) => panic!("socket error waiting for {what}: {err}"),
        }
    }
}

#[test]
fn a_phone_pairs_connects_chats_and_drives_the_pc() {
    let s = setup();
    let chat = new_chat(&s, None);
    let recorder = Arc::new(Recorder::default());
    let voice = Arc::new(FakeVoice { replies: Mutex::new(vec![]) });
    let (server, events, taps) = PhoneServer::start(
        PhoneOptions {
            dir: s.dir.join("phone"),
            pc_name: "TEST-PC".into(),
            port: 0,
            bind: Bind::Loopback,
            input_enabled: true,
        },
        s.host.clone(),
        voice,
        recorder.clone(),
        Devices::new(s.store.clone()),
    )
    .unwrap();
    let port = server.port();
    let ca = server.ca_der();
    assert!(server.pairing_url().unwrap().starts_with(&format!("https://127.0.0.1:{port}/#pair=")));

    // The page itself is public; the API is not.
    let (status, _) = https(&ca, port, "GET", "/api/ping", None, None);
    assert_eq!(status, 200);
    let (status, _) = https(&ca, port, "POST", "/api/sync", Some(json!({})), Some("not-a-token"));
    assert_eq!(status, 401);

    // A wrong code is refused; the right one waits for the PC.
    let (status, _) =
        https(&ca, port, "POST", "/api/pair", Some(json!({"code":"WRONG12345","name":"x"})), None);
    assert_eq!(status, 403);
    let code = server.code();
    let (status, body) =
        https(&ca, port, "POST", "/api/pair", Some(json!({"code":code,"name":"Test phone"})), None);
    assert_eq!(status, 200, "{body}");
    let request = body["request"].as_str().unwrap().to_string();
    let (_, poll) = https(&ca, port, "GET", &format!("/api/pair/{request}"), None, None);
    assert_eq!(poll["state"], "pending");
    let pending = server.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].name, "Test phone");
    server.answer(&request, true);
    let (_, poll) = https(&ca, port, "GET", &format!("/api/pair/{request}"), None, None);
    assert_eq!(poll["state"], "approved");
    let token = poll["token"].as_str().unwrap().to_string();
    let (_, again) = https(&ca, port, "GET", &format!("/api/pair/{request}"), None, None);
    assert!(again["token"].is_null(), "the token is handed out once");
    assert!(events.try_recv().is_ok(), "the app heard about the pairing");

    // A socket without the token is turned away.
    let mut stranger = open_ws(&ca, port);
    send(&mut stranger, json!({"t":"hello","token":"guess"}));
    expect(&mut stranger, "bye", |v| v["t"] == "bye");

    // The paired phone gets home, a chat, and the reply live.
    let mut ws = open_ws(&ca, port);
    send(&mut ws, json!({"t":"hello","token":token}));
    expect(&mut ws, "hello", |v| v["t"] == "hello" && v["pc"] == "TEST-PC");
    let home = expect(&mut ws, "home", |v| v["t"] == "home");
    assert_eq!(home["home"]["projects"][0]["name"], "Shop");
    assert_eq!(server.connections().len(), 1);
    send(&mut ws, json!({"t":"chat","id":chat}));
    expect(&mut ws, "chat", |v| v["t"] == "chat" && v["chat"]["id"] == chat.as_str());

    // Feed the core's updates the way the app does.
    let hub = s.hub.clone();
    let tap = taps.clone();
    let chat_id = chat.clone();
    let feeder = std::thread::spawn(move || {
        // The store's events stand in for the workspace forwarding updates.
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut seen = 0;
        while Instant::now() < deadline {
            let events = hub.with_store(|st| st.list_events(&chat_id)).unwrap_or_default();
            for event in events.iter().skip(seen) {
                let _ = tap.try_send(crate::Tap::Update(bhippi_core::CoreUpdate {
                    chat_id: chat_id.clone(),
                    event: event.clone(),
                    seq: None,
                }));
            }
            seen = events.len();
            std::thread::sleep(Duration::from_millis(30));
        }
    });
    send(&mut ws, json!({"t":"send","chat":chat,"text":"from the phone"}));
    expect(&mut ws, "sent", |v| v["t"] == "sent");
    expect(&mut ws, "dirty chat", |v| {
        v["t"] == "dirty" && v["chats"].as_array().is_some_and(|c| !c.is_empty())
    });
    wait_until("the echo", || s.host.last_reply(&chat).as_deref() == Some("Echo: from the phone"));

    // The trackpad and keyboard reach the input sink.
    send(&mut ws, json!({"t":"move","dx":12,"dy":-4}));
    send(&mut ws, json!({"t":"click","b":"right"}));
    send(&mut ws, json!({"t":"key","k":"ctrl+c"}));
    wait_until("input", || recorder.actions.lock().unwrap().len() >= 3);
    {
        let actions = recorder.actions.lock().unwrap();
        assert_eq!(actions[0], Action::Move(12, -4));
        assert_eq!(actions[1], Action::Click(crate::input::Button::Right, 1));
    }
    let mut heard_input = false;
    while let Ok(event) = events.try_recv() {
        heard_input |= matches!(event, crate::PhoneEvent::Input { .. });
    }
    assert!(heard_input, "the PC's indicator heard about the input");

    // Stop on the PC: input is refused and the phone is told.
    server.set_input_paused(true);
    expect(&mut ws, "paused", |v| v["t"] == "input" && v["allowed"] == false);
    send(&mut ws, json!({"t":"click"}));
    expect(&mut ws, "refused", |v| v["t"] == "input" && v["allowed"] == false);
    assert_eq!(recorder.actions.lock().unwrap().len(), 3);
    server.set_input_paused(false);

    // The long-poll fallback serves the same session messages.
    let (status, sync) =
        https(&ca, port, "POST", "/api/sync", Some(json!({"msgs":[{"t":"home"}]})), Some(&token));
    assert_eq!(status, 200);
    assert!(sync["events"].as_array().unwrap().iter().any(|e| e["t"] == "home"));

    // Removing the phone closes it at once and its token stops working.
    let device = Devices::new(s.store.clone()).list()[0].id.clone();
    server.remove_device(&device);
    expect(&mut ws, "bye", |v| v["t"] == "bye" && v["forget"] == true);
    let (status, _) = https(&ca, port, "POST", "/api/sync", Some(json!({})), Some(&token));
    assert_eq!(status, 401);

    server.stop();
    let _ = feeder.join();
}
