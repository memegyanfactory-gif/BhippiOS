//! The phone app with live chat widgets (docs/chat-widgets-plan.md), for
//! `widget_look.mjs`: `cargo run -p bhippi-phone --example widgets`.
//! One chat holds a running swim timer, a lap table and a checklist, made
//! through the same core calls the AI's tools use. Taps on the phone go
//! through the real host. Serves on 127.0.0.1 only and allows every
//! pairing request by itself. Prints `PAIR <link>` and `CHAT <id>`; on
//! stdin, `read` prints `TIMER <json>`.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bhippi_core::SharedStore;
use bhippi_phone::{Bind, CoreHost, Devices, PhoneOptions, PhoneServer};
use bhippi_protocol::widgets::{Widget, WidgetCommand as C};
use bhippi_store::Store;
use common::{NoInput, NoVoice, fill, reply, user};

fn main() -> std::io::Result<()> {
    let err = |e: String| std::io::Error::other(e);
    let root = std::env::temp_dir().join(format!("bhippi-phone-widgets-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let store: SharedStore = Arc::new(Mutex::new(
        Store::open_in_memory().map_err(|e| std::io::Error::other(e.to_string()))?,
    ));
    let (core, updates) = common::core(&store)?;
    let hub = core.hub();
    fill(&store, &root)?;
    let chat = {
        let mut s = store.lock().unwrap();
        let project = s.list_projects().map_err(|e| err(e.to_string()))?.remove(0);
        let chat = s.create_chat(&project.id, "claude").map_err(|e| err(e.to_string()))?;
        s.rename_chat(&chat.id, "Swim session").map_err(|e| err(e.to_string()))?;
        s.append_events(&chat.id, &[user("u1", "I'm going swimming, start a timer.")])
            .map_err(|e| err(e.to_string()))?;
        chat.id
    };
    hub.widget_create(&chat, "timer", Widget::timer("Swim")).map_err(err)?;
    hub.widget_command(&chat, "timer", &C::Start, None).map_err(err)?;
    hub.record_event(&chat, reply("a1", "Your swim timer is running. Tap Lap at each wall."));
    hub.record_event(
        &chat,
        user("u2", "Put my laps in a table and give me a packing list for next time."),
    );
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    hub.widget_create(
        &chat,
        "laps",
        Widget::table(
            "Lap times",
            &s(&["Lap", "Seconds", "Note"]),
            &[s(&["1", "40", ""]), s(&["2", "45", ""]), s(&["3", "50", "Break"])],
        )
        .map_err(err)?,
    )
    .map_err(err)?;
    hub.widget_create(
        &chat,
        "checklist",
        Widget::checklist("Pool bag", &s(&["Towel", "Goggles", "Swim cap", "Water bottle"]))
            .map_err(err)?,
    )
    .map_err(err)?;
    hub.widget_command(&chat, "checklist", &C::SetDone { item: 1, done: true }, None)
        .map_err(err)?;
    hub.record_event(
        &chat,
        reply("a2", "Tap a column to sort, a cell to edit, an item to tick it."),
    );

    let host =
        Arc::new(CoreHost::new(hub.clone(), root.join("orchestrator"), "DESKTOP-BHIPPI".into()));
    let (server, _events, tap) = PhoneServer::start(
        PhoneOptions {
            dir: root.join("phone"),
            pc_name: "DESKTOP-BHIPPI".into(),
            port: 0,
            bind: Bind::Loopback,
            input_enabled: false,
        },
        host,
        Arc::new(NoVoice),
        Arc::new(NoInput),
        Devices::new(store.clone()),
    )?;
    common::forward(updates, tap);
    println!("PAIR {}", server.pairing_url().unwrap_or_default());
    println!("CHAT {chat}");
    let reader = hub.clone();
    let id = chat.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if line.trim() == "read" {
                let timer = reader.widget_read(&id, "timer").unwrap_or_default();
                println!("TIMER {timer}");
            }
        }
    });
    loop {
        for request in server.pending() {
            server.answer(&request.id, true);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
