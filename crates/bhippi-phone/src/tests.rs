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
use bhippi_core::{ChatHub, Core, CoreUpdate, NewChat, Placement, SharedStore};
use bhippi_protocol::{
    AdapterError, AgentAdapter, AgentEvent, Capabilities, ChatOrigin, ChatStatus, Install,
    PermissionMode, SessionCommand, SessionHandle, StartOptions,
};
use bhippi_store::Store;
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};

use crate::Tap;
use crate::host::{CoreHost, PhoneApp, PhoneHost};
use crate::input::Action;
use crate::input::tests::Recorder;
use crate::pairing::Devices;
use crate::picker::{Pick, PickerInput};
use crate::server::{Bind, PhoneOptions, PhoneServer};
use crate::viewport::{FrameTap, ViewInput};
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
    let avatar = s.host.avatar(&home.projects[0].avatar);
    assert!(avatar.is_some_and(|a| a.starts_with("data:image/")));

    let project = s.host.project(&s.project).unwrap();
    let order: Vec<(usize, &str)> =
        project.chats.iter().map(|c| (c.depth, c.id.as_str())).collect();
    assert_eq!(order, vec![(0, parent.as_str()), (1, child.as_str())]);

    s.host.send(&parent, "hello phone").unwrap();
    wait_until("the echo", || s.host.last_reply(&parent).as_deref() == Some("Echo: hello phone"));
    wait_until("idle", || s.host.status(&parent) == Some(ChatStatus::Idle));
    let log = s.host.log(&parent, 15).unwrap();
    let chat = crate::live::LiveChat::new(&parent, log, None, 0, 50, 15).whole();
    assert_eq!(chat["chat"]["project"], "Shop");
    assert_eq!(chat["chat"]["agent"], "Echo");
    let items = chat["chat"]["items"].as_array().unwrap();
    let texts: Vec<&str> =
        items.iter().filter_map(|i| i["text"].as_str().or(i["blocks"][0].as_str())).collect();
    assert_eq!(texts, vec!["hello phone", "<p>Echo: hello phone</p>"]);
    assert!(s.host.send(&parent, "   ").is_err());
    assert!(s.host.log("nope", 15).is_none());

    // The Orchestrator's run is made once, then reused.
    let orch = s.host.orchestrator().unwrap();
    assert_eq!(s.host.orchestrator().unwrap(), orch);
    assert!(s.host.log(&orch, 15).unwrap().orchestrator);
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

type Started =
    (PhoneServer, async_channel::Receiver<crate::PhoneEvent>, std::sync::mpsc::SyncSender<Tap>);

fn serve(s: &Setup, host: Arc<CoreHost>, recorder: Arc<Recorder>, input: bool) -> Started {
    let voice = Arc::new(FakeVoice { replies: Mutex::new(vec![]) });
    PhoneServer::start(
        PhoneOptions {
            dir: s.dir.join("phone"),
            pc_name: "TEST-PC".into(),
            port: 0,
            bind: Bind::Loopback,
            input_enabled: input,
        },
        host,
        voice,
        recorder,
        Devices::new(s.store.clone()),
    )
    .unwrap()
}

/// Pairs a phone, the PC saying yes; its token.
fn paired(server: &PhoneServer) -> String {
    let (ca, port) = (server.ca_der(), server.port());
    let ask = json!({"code":server.code(),"name":"Test phone"});
    let (_, body) = https(&ca, port, "POST", "/api/pair", Some(ask), None);
    let request = body["request"].as_str().unwrap().to_string();
    server.answer(&request, true);
    let (_, poll) = https(&ca, port, "GET", &format!("/api/pair/{request}"), None, None);
    poll["token"].as_str().unwrap().to_string()
}

/// A window that answers from a list and writes down what it is asked.
struct FakeApp {
    input: Mutex<PickerInput>,
    asked: Mutex<Vec<String>>,
    frames: Arc<FrameTap>,
}

impl FakeApp {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            input: Mutex::new(crate::picker::tests::input()),
            asked: Mutex::default(),
            frames: Arc::default(),
        })
    }

    fn note(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl PhoneApp for FakeApp {
    fn picker(&self, _: &str) -> Result<PickerInput, String> {
        Ok(self.input.lock().unwrap().clone())
    }
    fn choose(&self, _: &str, pick: &Pick) -> Result<(), String> {
        self.note(format!("choose {} {:?}", pick.agent, pick.model));
        let mut input = self.input.lock().unwrap();
        input.choice.agent_id = pick.agent.clone().into();
        input.choice.model = pick.model.clone();
        input.choice.effort = pick.effort.clone();
        Ok(())
    }
    fn favorite(&self, agent: &str, model: &str) -> Result<(), String> {
        self.note(format!("favorite {agent} {model}"));
        Ok(())
    }
    fn viewport(&self) -> Arc<FrameTap> {
        self.frames.clone()
    }
    fn watched(&self, on: bool) {
        self.note(format!("watched {on}"));
    }
    fn view(&self, input: ViewInput) {
        self.note(format!("{input:?}"));
    }
}

#[test]
fn models_are_shown_and_only_offered_ones_are_taken() {
    let s = setup();
    let chat = new_chat(&s, None);
    let app = FakeApp::new();
    let host = Arc::new(
        CoreHost::new(s.hub.clone(), s.dir.join("orchestrator"), "TEST-PC".into())
            .with_app(app.clone()),
    );
    let (server, _events, _taps) = serve(&s, host, Arc::new(Recorder::default()), true);
    let token = paired(&server);
    let mut ws = open_ws(&server.ca_der(), server.port());
    send(&mut ws, json!({"t":"hello","token":token,"view":"chat"}));
    send(&mut ws, json!({"t":"picker","chat":chat}));
    let first = expect(&mut ws, "the picker", |v| v["t"] == "picker");
    assert!(first["picker"]["logos"].is_object(), "logos come with the first");
    let tiles = first["picker"]["tiles"].as_array().unwrap();
    let ready = tiles.iter().find(|t| t["status"] == "ready").unwrap();
    let agent = ready["agent"].as_str().unwrap();
    let model = first["picker"]["models"][agent][0]["id"].as_str().unwrap().to_string();

    // Something the desktop does not offer never reaches the app.
    for bad in [
        json!({"t":"choose","chat":chat,"agent":"nobody","model":"x"}),
        json!({"t":"choose","chat":chat,"agent":agent,"account":ready["account"],"model":"made-up"}),
        json!({"t":"choose","chat":chat,"agent":agent,"account":"not-mine","model":model}),
    ] {
        send(&mut ws, bad);
        expect(&mut ws, "refused", |v| v["t"] == "error" && v["of"] == "picker");
    }
    assert!(app.asked().is_empty());

    send(
        &mut ws,
        json!({"t":"choose","chat":chat,"agent":agent,"account":ready["account"],"model":model}),
    );
    let next = expect(&mut ws, "the new picker", |v| v["t"] == "picker");
    assert_eq!(next["chosen"], true);
    assert_eq!(next["picker"]["model"], model.as_str());
    assert!(next["picker"]["logos"].is_null(), "logos are sent once");
    assert_eq!(app.asked(), vec![format!("choose {agent} {:?}", Some(&model))]);
    send(&mut ws, json!({"t":"favorite","agent":agent,"model":model}));
    wait_until("the star", || app.asked().last().unwrap().starts_with("favorite"));
    server.stop();
}

#[test]
fn the_viewport_is_watched_and_played_only_with_leave() {
    let s = setup();
    let app = FakeApp::new();
    let host = Arc::new(
        CoreHost::new(s.hub.clone(), s.dir.join("orchestrator"), "TEST-PC".into())
            .with_app(app.clone()),
    );
    let (server, _events, _taps) = serve(&s, host, Arc::new(Recorder::default()), false);
    let token = paired(&server);

    // A stranger gets nothing.
    let mut stranger = open_ws(&server.ca_der(), server.port());
    send(&mut stranger, json!({"t":"view_watch","w":400,"h":300}));
    expect(&mut stranger, "bye", |v| v["t"] == "bye");
    assert!(app.asked().is_empty());

    let mut ws = open_ws(&server.ca_der(), server.port());
    send(&mut ws, json!({"t":"hello","token":token,"view":"viewport"}));
    send(&mut ws, json!({"t":"view_watch","w":400,"h":300}));
    expect(&mut ws, "the state", |v| v["t"] == "view_state");
    assert_eq!(app.asked(), vec!["watched true"]);
    app.frames.put(640, 480, Arc::new(vec![90u8; 640 * 480 * 4]));
    let jpeg = loop {
        if let tungstenite::Message::Binary(bytes) = ws.read().unwrap() {
            break bytes;
        }
    };
    assert_eq!(jpeg[..5], [crate::wire::PICTURE, 1, 0, 0, 0]);
    let picture = image::load_from_memory(&jpeg[5..]).unwrap();
    assert_eq!((picture.width(), picture.height()), (400, 300), "the phone's size");

    // Looking needs no more than pairing; playing needs what the trackpad needs.
    send(&mut ws, json!({"t":"view","a":"orbit","dx":4,"dy":2}));
    send(&mut ws, json!({"t":"view","a":"touch","id":0,"p":"down","x":0.5,"y":0.5}));
    expect(&mut ws, "refused", |v| v["t"] == "input" && v["allowed"] == false);
    assert_eq!(app.asked(), vec!["watched true", "Orbit { dx: 4.0, dy: 2.0 }"]);
    server.set_input_enabled(true);
    send(&mut ws, json!({"t":"view","a":"touch","id":0,"p":"down","x":0.5,"y":0.5}));
    wait_until("the touch", || app.asked().last().unwrap().starts_with("Touch"));

    // Hidden, it is no longer watched.
    send(&mut ws, json!({"t":"hidden","on":true}));
    wait_until("not watched", || app.asked().last().unwrap() == "watched false");
    server.stop();
}

#[test]
fn a_phone_hears_only_what_its_screen_shows() {
    let s = setup();
    let (chat, other) = (new_chat(&s, None), new_chat(&s, None));
    let (server, _events, taps) = serve(&s, s.host.clone(), Arc::new(Recorder::default()), true);
    let token = paired(&server);
    let mut ws = open_ws(&server.ca_der(), server.port());
    send(&mut ws, json!({"t":"hello","token":token}));
    expect(&mut ws, "avatars", |v| v["t"] == "avatars");
    send(&mut ws, json!({"t":"chat","id":chat}));
    expect(&mut ws, "chat", |v| v["t"] == "chat");

    let tell = |id: &str, text: &str| {
        let event = AgentEvent::MessageDelta { message_id: "m1".into(), text: text.into() };
        taps.send(Tap::Update(CoreUpdate { chat_id: id.into(), event, seq: None })).unwrap();
    };
    tell(&other, "not for this screen");
    tell(&chat, "one ");
    let patch = expect(&mut ws, "the first piece", |v| {
        assert_ne!(v["t"], "home", "no list is on screen");
        v["t"] == "patch"
    });
    assert_eq!(patch["chat"], chat.as_str());
    assert!(!patch.to_string().contains("not for this screen"));
    tell(&chat, "two");
    let patch = expect(&mut ws, "the next piece", |v| v["t"] == "patch");
    assert_eq!(patch["ops"][0]["o"], "blocks");
    assert_eq!(patch["ops"][0]["blocks"][0], "<p>one two</p>");

    // Another phone opening it in the middle has the whole text so far.
    let mut second = open_ws(&server.ca_der(), server.port());
    let names = s.host.home().projects[0].avatar.clone();
    send(&mut second, json!({"t":"hello","token":token,"view":"chat","have":[names]}));
    send(&mut second, json!({"t":"chat","id":chat}));
    let whole = expect(&mut second, "chat", |v| v["t"] == "chat");
    assert_eq!(whole["chat"]["items"][0]["blocks"][0], "<p>one two</p>");
    send(&mut second, json!({"t":"home"}));
    expect(&mut second, "home", |v| {
        assert_ne!(v["t"], "avatars", "it has them");
        v["t"] == "home"
    });

    // A hidden page hears nothing until it is back.
    send(&mut ws, json!({"t":"hidden","on":true}));
    send(&mut ws, json!({"t":"ping"}));
    expect(&mut ws, "pong", |v| v["t"] == "pong");
    tell(&chat, " three");
    std::thread::sleep(Duration::from_millis(250));
    send(&mut ws, json!({"t":"ping"}));
    expect(&mut ws, "pong", |v| {
        assert_ne!(v["t"], "patch");
        v["t"] == "pong"
    });
    send(&mut ws, json!({"t":"hidden","on":false}));
    let patch = expect(&mut ws, "what it missed", |v| v["t"] == "patch");
    assert_eq!(patch["ops"][0]["blocks"][0], "<p>one two three</p>");
    server.stop();
}

#[test]
fn a_long_chat_opens_with_its_newest_turns_and_reads_back_on_scroll() {
    let s = setup();
    let chat = new_chat(&s, None);
    let events: Vec<AgentEvent> = (0..200)
        .flat_map(|n| {
            [
                AgentEvent::UserMessage {
                    message_id: format!("u{n}"),
                    text: format!("question {n}"),
                    files: vec![],
                },
                AgentEvent::MessageDone {
                    message_id: format!("a{n}"),
                    text: format!("answer {n}"),
                },
            ]
        })
        .collect();
    s.store.lock().unwrap().append_events(&chat, &events).unwrap();

    // Only the newest turns are read from the store.
    let log = s.host.log(&chat, crate::live::FIRST_TURNS).unwrap();
    assert!(log.earlier);
    let users = log.events.iter().filter(|e| matches!(e, AgentEvent::UserMessage { .. })).count();
    assert_eq!(users, crate::live::FIRST_TURNS);

    let (server, _events, _taps) = serve(&s, s.host.clone(), Arc::new(Recorder::default()), true);
    let token = paired(&server);
    let mut ws = open_ws(&server.ca_der(), server.port());
    send(&mut ws, json!({"t":"hello","token":token}));
    send(&mut ws, json!({"t":"chat","id":chat}));
    let whole = expect(&mut ws, "chat", |v| v["t"] == "chat");
    assert_eq!(whole["chat"]["more"], true);
    let text = whole.to_string();
    assert!(text.contains("question 199") && !text.contains("question 150"));

    // Scrolling up brings the rest, a page at a time, down to the first.
    let mut pages = 0;
    loop {
        send(&mut ws, json!({"t":"older","chat":chat}));
        let patch = expect(&mut ws, "earlier rows", |v| v["t"] == "patch");
        pages += 1;
        if patch.to_string().contains("\"question 0\"") {
            assert_eq!(patch["head"]["more"], false);
            break;
        }
        assert!(pages < 30, "never reached the first turn");
    }
    assert!(pages > 3, "it came in pages: {pages}");
    server.stop();
}

#[test]
fn a_message_does_not_wait_for_the_long_poll() {
    let s = setup();
    let chat = new_chat(&s, None);
    let (server, _events, _taps) = serve(&s, s.host.clone(), Arc::new(Recorder::default()), true);
    let (ca, port, token) = (server.ca_der(), server.port(), paired(&server));
    let (_, first) =
        https(&ca, port, "POST", "/api/sync", Some(json!({"msgs":[],"view":"home"})), Some(&token));
    let sid = first["sid"].as_str().unwrap().to_string();
    let poll = {
        let (ca, token, sid) = (ca.clone(), token.clone(), sid.clone());
        std::thread::spawn(move || {
            https(&ca, port, "POST", "/api/sync", Some(json!({"sid":sid,"msgs":[]})), Some(&token))
        })
    };
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let msgs = json!({"sid":sid,"msgs":[{"t":"chat","id":chat}]});
    let (status, _) = https(&ca, port, "POST", "/api/sync", Some(msgs), Some(&token));
    assert_eq!(status, 200);
    let (_, heard) = poll.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5), "took {:?}", started.elapsed());
    assert!(heard["events"].as_array().unwrap().iter().any(|e| e["t"] == "chat"));
    server.stop();
}

#[test]
fn a_phone_pairs_connects_chats_and_drives_the_pc() {
    let s = setup();
    let chat = new_chat(&s, None);
    let recorder = Arc::new(Recorder::default());
    let (server, events, taps) = serve(&s, s.host.clone(), recorder.clone(), true);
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
    expect(&mut ws, "the message in the chat", |v| {
        v["t"] == "patch" && v.to_string().contains("from the phone")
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
