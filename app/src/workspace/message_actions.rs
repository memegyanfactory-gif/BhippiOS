//! The host side of a chat's message actions: the view asks (rewind, edit,
//! retry, fork, preview a code restore, undo one), the core and its
//! checkpoints do it, and the answer goes back to the view.

use bhippi_core::checkpoints::{FileDelta, FileEffect};
use bhippi_core::{RewindOutcome, RewindScope};
use bhippi_ui::{ChatViewEvent, CodeChange, CodeEffect, RewindChoice, RewindReport};
use gpui::{Context, Window};

use super::{OpenMode, Workspace};

impl Workspace {
    /// Bhippi's own slash commands that need the core or a dialog:
    /// `/clear`, `/compact`, `/export`, `/add-dir`, `/resume`.
    pub(super) fn run_chat_command(
        &mut self,
        chat_id: &str,
        command: bhippi_protocol::BhippiCommand,
        args: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use bhippi_protocol::{BhippiCommand, ChatAction};
        let args = args.trim().to_string();
        match command {
            BhippiCommand::Clear => {
                if let Some(target) = self.chat_target(chat_id) {
                    self.core.chat_action(target, ChatAction::Clear);
                }
            }
            BhippiCommand::Compact => {
                if let Some(target) = self.chat_target(chat_id) {
                    let instructions = Some(args).filter(|a| !a.is_empty());
                    self.core.chat_action(target, ChatAction::Compact { instructions });
                }
            }
            BhippiCommand::AddDir if !args.is_empty() => {
                let path = std::path::PathBuf::from(args.trim_matches('"'));
                let path = match self.chat_folder(chat_id) {
                    Some(folder) if path.is_relative() => folder.join(path),
                    _ => path,
                };
                self.add_chat_dir(chat_id, path);
            }
            BhippiCommand::AddDir => {
                let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Add folder".into()),
                });
                let chat_id = chat_id.to_string();
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = picked.await
                        && let Some(path) = paths.into_iter().next()
                    {
                        this.update(cx, |this, cx| {
                            this.add_chat_dir(&chat_id, path);
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .detach();
            }
            BhippiCommand::Export => {
                let path = if args.is_empty() {
                    None
                } else {
                    let path = std::path::PathBuf::from(args.trim_matches('"'));
                    let path =
                        if path.extension().is_none() { path.with_extension("md") } else { path };
                    Some(match self.chat_folder(chat_id) {
                        Some(folder) if path.is_relative() => folder.join(path),
                        _ => path,
                    })
                };
                match self.core.export_chat(chat_id, path) {
                    // Shown in the side view at once (the Markdown preview).
                    Ok(path) => {
                        let card = bhippi_ui::file_cards::FileCard {
                            path: path.to_string_lossy().into_owned(),
                            action: bhippi_ui::file_cards::FileAction::Created,
                            counts: None,
                            lines: Vec::new(),
                            proposed: false,
                        };
                        self.open_chat_file(chat_id, card, cx);
                    }
                    Err(err) => {
                        self.error = Some(format!("Could not export the chat: {err}").into())
                    }
                }
            }
            BhippiCommand::Resume => {
                cx.emit(super::WorkspaceEvent::ChatRequest(bhippi_ui::ChatRequest::FindChat));
            }
            _ => {}
        }
        cx.notify();
    }

    /// `/add-dir`: the chat's agent may work in `path` too.
    fn add_chat_dir(&mut self, chat_id: &str, path: std::path::PathBuf) {
        if !path.is_dir() {
            self.error = Some(format!("/add-dir: {} is not a folder.", path.display()).into());
            return;
        }
        if let Some(target) = self.chat_target(chat_id) {
            let path = path.to_string_lossy().into_owned();
            self.core.chat_action(target, bhippi_protocol::ChatAction::AddDir { path });
        }
    }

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
