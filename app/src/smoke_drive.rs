//! Scripted hands for the smoke run (`bhippi_hands`): `BHIPPI_SMOKE_DO` holds
//! the steps. `wait game` waits for the game's picture, `wait studio` for the
//! model; `state` tells the tool, the selection with its place, the content
//! browser and the model editor. With videos in the Files panel `wait wall`,
//! `picture`, `strip`, `copy` and `trouble` wait for those, and `state` tells
//! how the video is. `wait others` is when agents do something with a video:
//! the next step of the file `BHIPPI_SMOKE_OTHERS`. `wait job` is over when the
//! chat of the screen `video-chat` has done all that `BHIPPI_SMOKE_JOB` tells.

use bhippi_hands::Room;
use gpui::{App, AsyncApp, WindowHandle};

use crate::shell::Shell;

struct Shown(WindowHandle<Shell>);

impl Shown {
    fn ask<T>(
        &self,
        cx: &mut AsyncApp,
        ask: impl FnOnce(&crate::workspace::Workspace, &App) -> Option<T>,
    ) -> Option<T> {
        self.0.update(cx, |shell, _, cx| ask(shell.workspace().read(cx), cx)).ok()?
    }

    fn facts(&self, cx: &mut AsyncApp) -> serde_json::Value {
        self.0
            .update(cx, |shell, _, cx| shell.workspace().read(cx).smoke_game_facts(cx))
            .unwrap_or_default()
    }
}

impl Room for Shown {
    fn there(&self, what: &str, cx: &mut AsyncApp) -> Option<bool> {
        let name = match what {
            "game" => "picture",
            "studio" => "studio_ready",
            // Others work on a video: the next of their steps.
            "others" => {
                let next = |shell: &mut Shell, _: &mut _, cx: &mut gpui::Context<Shell>| {
                    shell.workspace().clone().update(cx, |w, cx| w.smoke_others(cx))
                };
                return self.0.update(cx, next).ok()?;
            }
            _ => return self.ask(cx, |w, cx| w.smoke_film_there(what, cx)),
        };
        Some(self.facts(cx)[name] == true)
    }

    fn state(&self, cx: &mut AsyncApp) -> String {
        let film = self.ask(cx, |w, cx| w.smoke_film_state(cx));
        film.unwrap_or_else(|| self.facts(cx).to_string())
    }
}

/// A picture of the window as it is now.
pub async fn shot(window: WindowHandle<Shell>, path: &str, cx: &mut AsyncApp) -> bool {
    bhippi_hands::run(&format!("shot {path}"), window.into(), &Shown(window), cx).await
}

/// Does what `BHIPPI_SMOKE_DO` says. False when a step could not be done.
pub async fn run(window: WindowHandle<Shell>, cx: &mut AsyncApp) -> bool {
    let Ok(text) = std::env::var("BHIPPI_SMOKE_DO") else { return true };
    bhippi_hands::run(&text, window.into(), &Shown(window), cx).await
}
