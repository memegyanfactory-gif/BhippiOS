//! The phone app against made-up projects, for looking at it in a browser:
//! `cargo run -p bhippi-phone --example demo`. Serves on 127.0.0.1 only,
//! allows every pairing request by itself, and prints the pairing link.
//! Nothing runs: the agents here never start.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bhippi_core::SharedStore;
use bhippi_phone::{Bind, CoreHost, Devices, PhoneOptions, PhoneServer};
use bhippi_store::Store;
use common::{NoInput, NoVoice, fill, reply, user};

fn main() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("bhippi-phone-demo-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let store: SharedStore = Arc::new(Mutex::new(
        Store::open_in_memory().map_err(|e| std::io::Error::other(e.to_string()))?,
    ));
    let (core, updates) = common::core(&store)?;
    let hub = core.hub();
    // After the core starts: it marks chats from a previous run idle.
    fill(&store, &root)?;
    let (_, long) = common::fill_long(&store, &root)?;
    let rich = common::fill_rich(&store, &root)?;
    // An Orchestrator run with one exchange.
    let host = Arc::new(
        CoreHost::new(hub.clone(), root.join("orchestrator"), "DESKTOP-BHIPPI".into())
            .with_app(common::DemoApp::start()),
    );
    let orch =
        bhippi_phone::PhoneHost::orchestrator(host.as_ref()).map_err(std::io::Error::other)?;
    store.lock().unwrap().append_events(
        &orch,
        &[
            user("u1", "What's running right now?"),
            reply("a1", "<say>Two chats are busy in Atlas and one needs you.</say>**Atlas**: *Fix the login redirect* is running the auth tests; *Upgrade the HTTP client* is waiting for you to allow a release build. Everything else is idle."),
        ],
    ).map_err(|e| std::io::Error::other(e.to_string()))?;

    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    let (server, _events, tap) = PhoneServer::start(
        PhoneOptions {
            dir: root.join("phone"),
            pc_name: "DESKTOP-BHIPPI".into(),
            port,
            bind: Bind::Loopback,
            input_enabled: true,
        },
        host,
        Arc::new(NoVoice),
        Arc::new(NoInput),
        Devices::new(store.clone()),
    )?;
    common::forward(updates, tap);
    println!("PAIR {}", server.pairing_url().unwrap_or_default());
    println!("LONG {long}");
    println!("RICH {rich}");
    let server = Arc::new(server);
    let themes = server.clone();
    // "stream" on the input plays one working turn in the long chat;
    // "light" and "dark" change the desktop's colours.
    std::thread::spawn(move || {
        for (n, line) in std::io::stdin().lines().map_while(Result::ok).enumerate() {
            match line.trim() {
                "stream" => {
                    common::stream_turn(&hub, &long, n);
                    println!("STREAMED");
                }
                "light" => themes.set_theme(&bhippi_ui::theme::Theme::light()),
                "dark" => themes.set_theme(&bhippi_ui::theme::Theme::dark()),
                _ => {}
            }
        }
    });
    loop {
        for request in server.pending() {
            server.answer(&request.id, true);
            println!("allowed {}", request.name);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
