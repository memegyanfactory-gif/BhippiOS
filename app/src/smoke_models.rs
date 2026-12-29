//! A real talk with a model on this PC in the smoke run's throwaway profile
//! (`BHIPPI_SMOKE_SAY`: a JSON list of messages). The model is picked the way
//! the picker does it, so loading, the locked composer, the relay, the tools
//! and ejecting are all the app's own. Each turn is printed as `TURN {json}`.
//! `BHIPPI_SMOKE_SAY_IN`: the folder the chat works in. A message that starts
//! with `PLAN: ` is sent in plan mode. `BHIPPI_SMOKE_SAY_SHOTS`: a folder for
//! pictures of the window, one every ten seconds of a turn and one at its end.

use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_protocol::{AgentEvent, ChatStatus, PermissionMode};
use bhippi_ui::limits::LocalPhase;
use gpui::{AsyncApp, WindowHandle};
use serde_json::json;

use crate::local_models::{AGENT, chosen, server};
use crate::shell::Shell;

/// `BHIPPI_SMOKE_SAY_LIMIT`: another limit for one message, in seconds.
fn turn_limit() -> Duration {
    let asked = std::env::var("BHIPPI_SMOKE_SAY_LIMIT").ok().and_then(|s| s.parse().ok());
    Duration::from_secs(asked.unwrap_or(420))
}

/// Gets the version the page offers first, the way it does; says the model's
/// id.
fn get(id: &str) -> Result<String, String> {
    use crate::local_models::{add, hub, tuned_version};
    let detail = hub::detail(id)?;
    let memory = hub::Memory::here();
    let at = hub::best(&detail.versions, memory, tuned_version(id)).ok_or("No version fits.")?;
    let parts: Vec<_> =
        detail.versions[at].parts.iter().chain(detail.eyes.as_ref()).cloned().collect();
    hub::fetch(id, &parts, &std::sync::atomic::AtomicBool::new(false), &mut |_| ())?;
    let (model, _) = add(&detail, at).ok_or("It could not be added.")?;
    Ok(model.id.to_string())
}

/// Whether everything went well; nothing asked is well too.
pub async fn run(window: WindowHandle<Shell>, store: &SharedStore, cx: &mut AsyncApp) -> bool {
    let Some(says) = std::env::var("BHIPPI_SMOKE_SAY")
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
    else {
        return true;
    };
    // `BHIPPI_SMOKE_GET`: a model of Hugging Face, downloaded and added first.
    // `BHIPPI_SMOKE_MODEL`: another one than the first, by its id.
    let wanted = match std::env::var("BHIPPI_SMOKE_GET") {
        Ok(id) => {
            let got = cx.background_executor().spawn(async move { get(&id) }).await;
            println!("TURN {}", json!({ "got": got }));
            let Ok(id) = got else { return false };
            Some(id)
        }
        Err(_) => std::env::var("BHIPPI_SMOKE_MODEL").ok(),
    };
    let Some(model) = chosen(wanted.as_deref().unwrap_or("qwen4")) else { return false };
    let pause = |cx: &AsyncApp| cx.background_executor().timer(Duration::from_millis(200));
    let dir = std::env::var("BHIPPI_SMOKE_SAY_IN").unwrap_or_default();
    let began = Instant::now();
    let chat = window.update(cx, |shell, window, cx| {
        shell.workspace().clone().update(cx, |w, cx| {
            let project = w.add_project(&dir, window, cx)?;
            let chat =
                w.create_chat(&project.id, crate::workspace::OpenMode::Replace, window, cx)?;
            w.choose(
                &chat.id,
                Some(AGENT),
                Some(Some(model.choice())),
                None,
                Some(PermissionMode::FullAuto),
                None,
                cx,
            );
            Some(chat.id)
        })
    });
    let Ok(Some(chat)) = chat else {
        println!("TURN {}", json!({ "error": "no chat" }));
        return false;
    };
    let mut locked = false;
    loop {
        pause(cx).await;
        match server::facts(model).phase {
            LocalPhase::Ready => break,
            LocalPhase::Loading => locked = true,
            LocalPhase::Off if began.elapsed() < Duration::from_secs(20) => {}
            other => {
                println!("TURN {}", json!({ "error": format!("{other:?}") }));
                return false;
            }
        }
    }
    println!(
        "TURN {}",
        json!({ "loaded_s": began.elapsed().as_secs(), "loading_shown": locked,
                "facts": format!("{:?}", server::facts(model)) })
    );
    let mut ok = true;
    let mut seen = 0;
    let shots = std::env::var("BHIPPI_SMOKE_SAY_SHOTS").ok();
    for (turn, say) in says.into_iter().enumerate() {
        let since = Instant::now();
        let (mode, say) = match say.strip_prefix("PLAN: ") {
            Some(say) => (PermissionMode::Plan, say.to_string()),
            None => (PermissionMode::FullAuto, say),
        };
        let sent = window.update(cx, |shell, _, cx| {
            shell.workspace().clone().update(cx, |w, cx| {
                w.choose(&chat, None, None, None, Some(mode), None, cx);
                w.send_message(&chat, say.clone())
            })
        });
        let mut pictures = 0;
        let mut events: Vec<AgentEvent> = Vec::new();
        loop {
            pause(cx).await;
            let all = store
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .list_events(&chat)
                .unwrap_or_default();
            let idle = window
                .update(cx, |shell, _, cx| {
                    let w = shell.workspace().read(cx);
                    w.chats().iter().any(|c| c.id == chat && c.status == ChatStatus::Idle)
                })
                .unwrap_or(true);
            let answered = all[seen.min(all.len())..]
                .iter()
                .any(|e| matches!(e, AgentEvent::MessageDone { .. } | AgentEvent::Error { .. }));
            let late = since.elapsed() > turn_limit();
            let over = (idle && answered) || late;
            if let Some(folder) = &shots
                && (over || since.elapsed().as_secs() / 10 > pictures)
            {
                pictures = since.elapsed().as_secs() / 10;
                let name = if over { "end".to_string() } else { pictures.to_string() };
                let path = format!("{folder}/turn{turn}-{name}.png");
                crate::smoke_drive::shot(window, &path, cx).await;
            }
            if over {
                events.extend(all[seen.min(all.len())..].iter().cloned());
                seen = all.len();
                ok &= !late;
                break;
            }
        }
        ok &= matches!(sent, Ok(true))
            && !events.iter().any(|e| matches!(e, AgentEvent::Error { .. }));
        println!(
            "TURN {}",
            json!({ "say": say, "took_s": since.elapsed().as_secs_f32(),
                    "facts": format!("{:?}", server::facts(model)), "events": events })
        );
    }
    // Leaving the model ejects it.
    let _ = window.update(cx, |shell, _, cx| {
        shell.workspace().clone().update(cx, |w, cx| {
            w.choose(&chat, Some(crate::workspace::DEMO_AGENT), Some(None), None, None, None, cx);
        });
    });
    let since = Instant::now();
    while server::facts(model).phase != LocalPhase::Off && since.elapsed().as_secs() < 20 {
        pause(cx).await;
    }
    let ejected = server::facts(model).phase == LocalPhase::Off;
    println!("TURN {}", json!({ "ejected": ejected, "took_s": since.elapsed().as_secs_f32() }));
    ok && ejected
}
