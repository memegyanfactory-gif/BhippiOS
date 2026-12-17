//! What a paired phone asks of the window: the composer's model picker and
//! the Game pane. The server's threads ask over a channel and wait; this
//! answers on the UI thread with the same functions the desktop's own
//! controls call, so a choice made on the phone is the same choice.

use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use bhippi_phone::{FrameTap, PhoneApp, Pick, PickerInput, ViewInput};
use bhippi_ui::ComposerChoice;
use gpui::Context;

use super::Shell;

/// How long a phone waits for the window.
const PATIENCE: Duration = Duration::from_secs(4);
/// How often the Game pane's state is read while a phone watches it.
const STATE_EVERY: Duration = Duration::from_millis(200);

pub(super) enum Ask {
    Picker(String, Sender<Result<PickerInput, String>>),
    Choose(String, Pick, Sender<Result<(), String>>),
    Favorite(String, String),
    Watched(bool),
    View(ViewInput),
}

/// The window as the phone server sees it.
pub(super) struct Window {
    asks: async_channel::Sender<Ask>,
    frames: Arc<FrameTap>,
}

impl Window {
    fn ask<T>(&self, ask: impl FnOnce(Sender<Result<T, String>>) -> Ask) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        let gone = || "Bhippi's window did not answer.".to_string();
        self.asks.try_send(ask(tx)).map_err(|_| gone())?;
        rx.recv_timeout(PATIENCE).map_err(|_| gone())?
    }
}

impl PhoneApp for Window {
    fn picker(&self, chat: &str) -> Result<PickerInput, String> {
        self.ask(|tx| Ask::Picker(chat.into(), tx))
    }

    fn choose(&self, chat: &str, pick: &Pick) -> Result<(), String> {
        self.ask(|tx| Ask::Choose(chat.into(), pick.clone(), tx))
    }

    fn favorite(&self, agent: &str, model: &str) -> Result<(), String> {
        let _ = self.asks.try_send(Ask::Favorite(agent.into(), model.into()));
        Ok(())
    }

    fn viewport(&self) -> Arc<FrameTap> {
        self.frames.clone()
    }

    fn watched(&self, on: bool) {
        let _ = self.asks.try_send(Ask::Watched(on));
    }

    fn view(&self, input: ViewInput) {
        let _ = self.asks.try_send(Ask::View(input));
    }
}

impl Shell {
    /// The window for a phone server, answering for as long as it runs.
    pub(super) fn phone_window(&mut self, cx: &mut Context<Self>) -> Arc<Window> {
        let (asks, heard) = async_channel::unbounded();
        let frames = Arc::new(FrameTap::default());
        let tap = frames.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(ask) = heard.recv().await {
                if this.update(cx, |this, cx| this.answer_phone_ask(ask, &tap, cx)).is_err() {
                    return;
                }
            }
            // The server is gone, and whoever watched with it.
            let _ = this.update(cx, |this, cx| this.phone_watches(None, cx));
        })
        .detach();
        Arc::new(Window { asks, frames })
    }

    fn answer_phone_ask(&mut self, ask: Ask, tap: &Arc<FrameTap>, cx: &mut Context<Self>) {
        match ask {
            Ask::Picker(chat, tx) => {
                let _ = tx.send(self.phone_picker(&chat, cx));
            }
            Ask::Choose(chat, pick, tx) => {
                let _ = tx.send(self.phone_choose(&chat, &pick, cx));
            }
            Ask::Favorite(agent, model) => {
                crate::prefs::toggle_favorite_model(&self.store, &agent, &model);
                self.push_orchestrator_choice(cx);
                self.workspace.update(cx, |w, cx| w.push_composer_state(cx));
            }
            Ask::Watched(on) => self.phone_watches(on.then(|| tap.clone()), cx),
            Ask::View(ViewInput::Open) => self.phone_opens_game(tap, cx),
            Ask::View(input) => {
                self.workspace.update(cx, |w, cx| w.phone_input(input, cx));
                tap.set_state(self.workspace.read(cx).phone_state(cx));
            }
        }
    }

    /// What the chat's composer shows in its picker (see
    /// `Workspace::push_composer_state`).
    fn phone_picker(&self, chat_id: &str, cx: &Context<Self>) -> Result<PickerInput, String> {
        let workspace = self.workspace.read(cx);
        let hub = workspace.hub();
        let chat = hub.chat(chat_id).map_err(|e| e.to_string())?;
        let off = crate::prefs::providers_off(&self.store);
        let mut providers = workspace.provider_options();
        providers.retain(|p| {
            p.id.as_ref() == chat.agent_id || !off.iter().any(|id| id == p.id.as_ref())
        });
        Ok(PickerInput {
            providers,
            choice: ComposerChoice {
                account: workspace.choice_account(chat_id, &chat.agent_id),
                agent_id: chat.agent_id.into(),
                model: chat.model,
                effort: chat.effort,
                mode: chat.mode,
            },
            favorites: crate::prefs::favorite_models(&self.store),
            started: hub.with_store(|s| s.last_event_seq(chat_id)).is_ok_and(|seq| seq > 0),
        })
    }

    fn phone_choose(
        &mut self,
        id: &str,
        pick: &Pick,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (dir, hub) = {
            let workspace = self.workspace.read(cx);
            (workspace.orchestrator_dir().to_path_buf(), workspace.hub())
        };
        let chat = hub.chat(id).map_err(|e| e.to_string())?;
        let orchestrator = hub.orchestrator_project(&dir).is_ok_and(|p| p.id == chat.project_id);
        let (model, effort) = (pick.model.clone(), pick.effort.clone());
        if orchestrator {
            return self.choose_orchestrator_model(
                id,
                &pick.agent,
                model,
                effort,
                pick.account.as_deref(),
                cx,
            );
        }
        self.workspace.update(cx, |w, cx| {
            let account = pick.account.as_deref();
            w.choose(id, Some(&pick.agent), Some(model), Some(effort), None, account, cx);
            w.push_composer_state(cx);
        });
        cx.notify();
        Ok(())
    }

    /// A phone looks at the Game pane, or none does any more. Its state is
    /// read on a timer, only while one looks.
    fn phone_watches(&mut self, tap: Option<Arc<FrameTap>>, cx: &mut Context<Self>) {
        let Some(tap) = tap else {
            self.phone.watching = None;
            self.workspace.update(cx, |w, cx| w.phone_watch(None, cx));
            return;
        };
        self.phone.watching = Some(cx.spawn(async move |this, cx| {
            loop {
                let state = this.update(cx, |this, cx| {
                    this.workspace.update(cx, |w, cx| {
                        // Also when the pane was only opened now.
                        w.phone_watch(Some(tap.clone()), cx);
                        w.phone_state(cx)
                    })
                });
                let Ok(state) = state else { return };
                tap.set_state(state);
                cx.background_executor().timer(STATE_EVERY).await;
            }
        }));
    }

    /// "Open on the PC": the Game pane comes up beside the chat.
    fn phone_opens_game(&mut self, tap: &Arc<FrameTap>, cx: &mut Context<Self>) {
        let (workspace, tap) = (self.workspace.clone(), tap.clone());
        // Bhippi may be behind other windows; the pane opens without raising it.
        let window = self.main_window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                workspace.update(cx, |w, cx| {
                    w.show_panel(crate::workspace::PaneTab::Game, window, cx);
                    w.phone_watch(Some(tap), cx);
                })
            });
        });
    }
}
