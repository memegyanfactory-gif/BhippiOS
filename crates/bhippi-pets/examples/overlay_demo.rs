//! Shows a pet roaming the whole screen for a few seconds (no Bhippi
//! window needed): `cargo run -p bhippi-pets --example overlay_demo -- fox 8`.
//! Add `talk` to show message ledges it hops along and speech bubbles.

#[cfg(windows)]
fn main() {
    use std::sync::Arc;
    use std::time::Duration;

    use bhippi_pets::overlay::{AppScene, Overlay};
    use bhippi_pets::{ChatState, PetSettings, Roam, library};

    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "shiba".into());
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(8);
    let talk = args.next().as_deref() == Some("talk");
    let pet = Arc::new(library::load(&id, None).expect("pet"));
    // SAFETY: the desktop window handle, used only for its size.
    let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
    let settings = PetSettings { pet: id, roam: Roam::Screen, ..PetSettings::default() };
    let overlay = Overlay::start(pet, settings, desktop.0 as isize).expect("overlay");
    // Three "messages" it can stand on, as a chat's rows would be.
    let panels: Vec<bhippi_pets::Panel> = if talk {
        (0..3)
            .map(|i| bhippi_pets::Panel {
                key: format!("{}demo:row{i}", bhippi_pets::LEDGE_PREFIX),
                rect: bhippi_pets::Rect::new(200., 420. + 160. * i as f32, 700., 90.),
                ..Default::default()
            })
            .collect()
    } else {
        vec![]
    };
    let chat = |s| AppScene { panels: panels.clone(), chats: vec![("demo".into(), s)] };
    overlay.set_scene(chat(ChatState::Idle));
    if talk {
        overlay.say("Hi BOSS! Mars and Venus are working.", 5.);
    }
    std::thread::sleep(Duration::from_secs(secs / 3));
    overlay.set_scene(chat(ChatState::Running));
    std::thread::sleep(Duration::from_secs(secs / 3));
    overlay.set_scene(chat(ChatState::Done));
    if talk {
        overlay.say("Mars is done: fixed the login redirect and added a test.", 6.);
    }
    std::thread::sleep(Duration::from_secs(secs - 2 * (secs / 3)));
    drop(overlay);
    std::thread::sleep(Duration::from_millis(200));
}

#[cfg(not(windows))]
fn main() {}
