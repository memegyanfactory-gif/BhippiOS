//! A chat moving between two real, signed-in Claude accounts keeps the whole
//! conversation.
//!
//! Spends a little of both accounts' usage, so it is ignored by default. Name
//! the two accounts' config folders (`;` between them) and run it on purpose:
//!
//! ```text
//! BHIPPI_LIVE_CLAUDE_HOMES="<folder 1>;<folder 2>" \
//!   cargo test -p bhippi-core --test accounts_live -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use bhippi_adapters::ClaudeAdapter;
use bhippi_core::{
    AccountError, ChatSettings, ChatTarget, Core, CoreOptions, CoreUpdate, DEFAULT_COOLDOWN_SECS,
    SecretStore, SystemClock,
};
use bhippi_protocol::{AccountKind, AgentEvent, ChatStatus};
use bhippi_store::{NewAccount, Store};

const TURN_TIMEOUT: Duration = Duration::from_secs(180);

struct NoKeys;

impl SecretStore for NoKeys {
    fn set(&self, _: &str, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
    fn get(&self, _: &str) -> Result<Option<String>, AccountError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), AccountError> {
        Ok(())
    }
}

/// Sends `text` and returns the reply; any error event fails the test.
fn turn(core: &Core, updates: &Receiver<CoreUpdate>, chat: &ChatTarget, text: &str) -> String {
    let started = Instant::now();
    core.send_message(chat.clone(), text.into());
    let mut reply = Vec::new();
    loop {
        match updates.try_recv() {
            Ok(update) if update.chat_id == chat.chat_id => match update.event {
                AgentEvent::MessageDone { text, .. } => reply.push(text),
                AgentEvent::Error { .. } => panic!("the turn failed: {:?}", update.event),
                AgentEvent::Status { status: ChatStatus::Idle | ChatStatus::Error } => break,
                _ => {}
            },
            Ok(_) => {}
            Err(_) => {
                assert!(started.elapsed() < TURN_TIMEOUT, "timed out; reply so far {reply:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    let reply = reply.join("\n");
    println!("{:.1} s: {reply}", started.elapsed().as_secs_f32());
    reply
}

#[test]
#[ignore = "uses two real Claude accounts"]
fn a_chat_moved_between_real_accounts_keeps_its_context() {
    let homes = std::env::var("BHIPPI_LIVE_CLAUDE_HOMES").expect("BHIPPI_LIVE_CLAUDE_HOMES");
    let homes: Vec<PathBuf> = homes.split(';').map(PathBuf::from).collect();
    assert_eq!(homes.len(), 2, "two folders");

    let work = std::env::temp_dir().join(format!("bhippi-accounts-live-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let project = store.add_project(&work.to_string_lossy()).unwrap();
    let chat = store.create_chat(&project.id, "claude").unwrap();
    let accounts: Vec<_> = homes
        .into_iter()
        .zip(["First", "Second"])
        .map(|(dir, label)| {
            let new = NewAccount {
                id: None,
                agent_id: "claude".into(),
                label: label.into(),
                kind: AccountKind::Profile,
                profile_dir: Some(dir),
                needs_login: false,
            };
            store.add_account(new, "Default").unwrap()
        })
        .collect();
    let chat = ChatTarget {
        chat_id: chat.id,
        agent_id: "claude".into(),
        cwd: work.clone(),
        settings: ChatSettings { model: Some("haiku".into()), ..Default::default() },
    };
    let options = CoreOptions {
        clock: Arc::new(SystemClock),
        secrets: Arc::new(NoKeys),
        default_cooldown_secs: DEFAULT_COOLDOWN_SECS,
    };
    let (core, updates) = Core::with_options(
        Arc::new(Mutex::new(store)),
        vec![Arc::new(ClaudeAdapter::new())],
        options,
    )
    .unwrap();
    let ran_on = |index: usize| {
        assert_eq!(core.chat_account(&chat.chat_id).unwrap().account.id, accounts[index].id);
    };

    core.set_chat_account(&chat.chat_id, Some(&accounts[0].id)).unwrap();
    turn(&core, &updates, &chat, "The code word is MANGO-71. Reply with just OK.");
    ran_on(0);

    core.set_chat_account(&chat.chat_id, Some(&accounts[1].id)).unwrap();
    let ask = "What is the code word? Then make up a colour and name it. One line.";
    let second = turn(&core, &updates, &chat, ask);
    ran_on(1);
    assert!(second.contains("MANGO-71"), "{second}");

    // And back: the first account must also know what was said on the second.
    core.set_chat_account(&chat.chat_id, Some(&accounts[0].id)).unwrap();
    let ask = "Repeat your previous reply exactly, word for word.";
    let third = turn(&core, &updates, &chat, ask);
    ran_on(0);
    assert_eq!(third.trim(), second.trim(), "the first account lacks the second's turn");

    drop(core);
    let _ = std::fs::remove_dir_all(&work);
}
