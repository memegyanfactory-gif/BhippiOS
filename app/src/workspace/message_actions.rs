//! The host side of a chat's message actions: the view asks (rewind, edit,
//! retry, fork, preview a code restore, undo one), the core and its
//! checkpoints do it, and the answer goes back to the view.

use bhippi_core::checkpoints::{FileDelta, FileEffect};
use bhippi_core::{RewindOutcome, RewindScope};
use bhippi_ui::{ChatViewEvent, CodeChange, CodeEffect, RewindChoice, RewindReport};
use gpui::{Context, Window};

use super::{OpenMode, Workspace};

impl Workspace {
    pub(super) fn on_message_action(
        &mut self,
        chat_id: &str,
        event: &ChatViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChatViewEvent::Rewind { message_id, choice } => {
                let scope = match choice {
                    RewindChoice::Conversation => RewindScope::Conversation,
                    RewindChoice::Code => RewindScope::Code,
                    RewindChoice::Both => RewindScope::Both,
                };
                self.rewind(chat_id, message_id, scope, None, window, cx);
            }
            ChatViewEvent::Resend { message_id, text, files } => {
                let resend = Some((text.clone(), files.clone()));
                self.rewind(chat_id, message_id, RewindScope::Conversation, resend, window, cx);
            }
            ChatViewEvent::PreviewCode { message_id } => self.preview_code(chat_id, message_id, cx),
            ChatViewEvent::UndoRestore { undo_ref } => {
                self.undo_restore(chat_id, undo_ref, window, cx)
            }
            ChatViewEvent::Fork { message_id } => {
                let forked = self.core.fork_chat(chat_id, message_id);
                match forked {
                    Ok(chat) => {
                        self.reload(window, cx);
                        self.open_chat(&chat.id, OpenMode::Replace, window, cx);
                    }
                    Err(err) => self.error = Some(format!("Could not fork the chat: {err}").into()),
                }
            }
            _ => {}
        }
    }

    /// Asks the core to rewind and hands its answer to the chat's view.
    fn rewind(
        &mut self,
        chat_id: &str,
        message_id: &str,
        scope: RewindScope,
        resend: Option<(String, Vec<std::path::PathBuf>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.chat_target(chat_id) else { return };
        let is_resend = resend.is_some();
        let answer = self.core.rewind(target, message_id.to_string(), scope, resend);
        let chat_id = chat_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = answer.recv().await.unwrap_or_else(|_| Err("The chat stopped.".into()));
            this.update_in(cx, |this, window, cx| {
                // A resend's text is sent again at once: nothing to put back.
                let report = result.map(|outcome| report(outcome, is_resend));
                if let Some(view) = this.chat_view(&chat_id).cloned() {
                    view.update(cx, |view, cx| view.rewind_done(report, window, cx));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The files a code restore to `message_id` would change, for the confirm.
    fn preview_code(&mut self, chat_id: &str, message_id: &str, cx: &mut Context<Self>) {
        let Some(target) = self.chat_target(chat_id) else { return };
        let checkpoints = self.core.checkpoints();
        let (chat, message) = (chat_id.to_string(), message_id.to_string());
        let work = cx.background_executor().spawn(async move {
            let Some(checkpoints) = checkpoints else {
                return Err("code checkpoints are off".to_string());
            };
            checkpoints
                .preview(&target.cwd, &chat, &message)
                .map(|files| files.into_iter().map(change).collect())
                .map_err(|e| e.to_string())
        });
        let (chat_id, message_id) = (chat_id.to_string(), message_id.to_string());
        cx.spawn(async move |this, cx| {
            let preview = work.await;
            this.update(cx, |this, cx| {
                if let Some(view) = this.chat_view(&chat_id).cloned() {
                    view.update(cx, |view, cx| view.set_code_preview(&message_id, preview, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes a code restore back (the files saved just before it return).
    fn undo_restore(
        &mut self,
        chat_id: &str,
        undo_ref: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.chat_target(chat_id) else { return };
        let checkpoints = self.core.checkpoints();
        let (chat, undo) = (chat_id.to_string(), undo_ref.to_string());
        let work = cx.background_executor().spawn(async move {
            let checkpoints = checkpoints.ok_or("code checkpoints are off".to_string())?;
            checkpoints.undo(&target.cwd, &chat, &undo).map_err(|e| e.to_string())
        });
        let chat_id = chat_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                let report = match result {
                    Ok(_) => Ok(RewindReport::default()),
                    Err(err) => Err(format!("Could not undo the restore: {err}")),
                };
                if let Some(view) = this.chat_view(&chat_id).cloned() {
                    view.update(cx, |view, cx| view.rewind_done(report, window, cx));
                }
                this.refresh_changes(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Loads a chat's view again from the store (after a rewind hid part of it).
    pub(super) fn reload_chat_view(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let events = self.with_store(|store| store.list_events_timed(chat_id)).unwrap_or_default();
        let seq = self.with_store(|store| store.last_event_seq(chat_id)).unwrap_or(0);
        if let Some(pane) = self.panes.iter_mut().find(|p| p.chat_id == chat_id) {
            pane.loaded_seq = seq;
            let timed = events.into_iter().map(|(e, at)| (e, Some(at))).collect();
            pane.view.update(cx, |view, cx| view.load_timed(timed, cx));
        }
        if let Some(view) = self.attached.get(chat_id).cloned() {
            let timed = self
                .with_store(|store| store.list_events_timed(chat_id))
                .unwrap_or_default()
                .into_iter()
                .map(|(e, at)| (e, Some(at)))
                .collect();
            view.update(cx, |view, cx| view.load_timed(timed, cx));
        }
        self.refresh_changes(cx);
    }
}

fn report(outcome: RewindOutcome, resend: bool) -> RewindReport {
    RewindReport {
        prefill: if resend { None } else { outcome.prefill },
        undo: outcome.code.map(|code| (code.undo_ref, code.files.len())),
    }
}

fn change(file: FileDelta) -> CodeChange {
    CodeChange {
        path: file.path,
        effect: match file.effect {
            FileEffect::Revert => CodeEffect::Revert,
            FileEffect::Delete => CodeEffect::Delete,
            FileEffect::Recreate => CodeEffect::Recreate,
        },
        added: file.added,
        removed: file.removed,
    }
}
