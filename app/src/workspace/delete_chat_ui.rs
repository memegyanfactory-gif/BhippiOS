//! "Delete…" for a chat in the side panel (its ⋯ menu, the Multi-chat list's
//! bin and the Archived list): a question that says what goes with the chat
//! (its history, its own worktree folder, checkpoints, agent session, pasted
//! images, working notes) and what stays (its branch, a folder that is the
//! user's or shared, its sub-chats), then deletes it for good through
//! [`Workspace::delete_chat_forever`]. Work in its folder that was never
//! committed is only deleted after the user ticks so.

use bhippi_core::delete_chat::{ChatFolder, DeleteChatError};
use bhippi_protocol::ChatStatus;
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::{RADIUS, TEXT_META, TEXT_UI, Theme};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use super::Workspace;

/// The open "Delete chat?" question.
pub struct DeleteChatAsk {
    chat_id: String,
    name: String,
    /// A turn runs in it now: deleting stops it.
    working: bool,
    /// Chats it started; they stay.
    children: usize,
    /// What happens to its folder (`None` while git looks).
    folder: Option<ChatFolder>,
    /// Uncommitted work in its folder may go too.
    discard: bool,
    busy: bool,
    error: Option<String>,
}

/// What the dialog says about the chat's folder, and whether it is a warning.
fn folder_line(folder: &ChatFolder) -> Option<(Icon, String)> {
    match folder {
        ChatFolder::None => None,
        ChatFolder::Goes { path, .. } => Some((
            Icon::Folder,
            format!("Its folder is deleted too, with the build files in it: {}", path.display()),
        )),
        ChatFolder::Stays { path } => Some((
            Icon::Folder,
            format!(
                "Its folder stays, because you made it or another chat works in it: {}",
                path.display()
            ),
        )),
    }
}

/// Whether Delete must wait: git still looks, a delete runs, or unsaved work
/// was not given up.
fn blocked(folder: Option<&ChatFolder>, discard: bool, busy: bool) -> bool {
    match folder {
        _ if busy => true,
        None => true,
        Some(ChatFolder::Goes { unsaved: true, .. }) => !discard,
        Some(_) => false,
    }
}

impl Workspace {
    pub fn is_delete_chat_open(&self) -> bool {
        self.delete_chat.is_some()
    }

    pub fn close_delete_chat(&mut self, cx: &mut Context<Self>) {
        if self.delete_chat.as_ref().is_some_and(|d| !d.busy) {
            self.delete_chat = None;
            cx.notify();
        }
    }

    /// Opens the question for `chat_id` and looks at its folder meanwhile.
    pub fn open_delete_chat(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let Some(chat) = self.any_chat(chat_id).cloned() else { return };
        let children =
            self.chats.iter().filter(|c| c.parent_chat_id.as_deref() == Some(chat_id)).count();
        self.delete_chat = Some(DeleteChatAsk {
            chat_id: chat_id.to_string(),
            name: chat.display_name().to_string(),
            working: matches!(chat.status, ChatStatus::Running | ChatStatus::Waiting),
            children,
            folder: None,
            discard: false,
            busy: false,
            error: None,
        });
        let look = self.look_at_chat_folder(chat_id, cx);
        let id = chat_id.to_string();
        cx.spawn(async move |this, cx| {
            let folder = look.await;
            this.update(cx, |this, cx| {
                if let Some(open) =
                    this.delete_chat.as_mut().filter(|d| d.chat_id == id && d.folder.is_none())
                {
                    open.folder = Some(folder);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The smoke run's view of the question: `unsaved` with work in the
    /// folder that was never committed.
    pub fn demo_delete_chat(&mut self, chat_id: &str, unsaved: bool, cx: &mut Context<Self>) {
        self.open_delete_chat(chat_id, cx);
        if let Some(open) = self.delete_chat.as_mut() {
            let path = std::path::PathBuf::from(
                r"C:\Users\me\AppData\Roaming\BhippiOS\worktrees\demo\mercury",
            );
            open.folder = Some(ChatFolder::Goes { path, unsaved });
            open.children = 2;
        }
    }

    fn confirm_delete_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.delete_chat.as_mut() else { return };
        if blocked(open.folder.as_ref(), open.discard, open.busy) {
            return;
        }
        open.busy = true;
        open.error = None;
        let (id, discard) = (open.chat_id.clone(), open.discard);
        let work = self.delete_chat_forever(&id, discard, window, cx);
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.delete_chat.as_mut().filter(|d| d.chat_id == id) else {
                    return;
                };
                open.busy = false;
                match result {
                    Ok(_) => this.delete_chat = None,
                    Err(DeleteChatError::Unsaved(path)) => {
                        open.folder = Some(ChatFolder::Goes { path, unsaved: true });
                        open.discard = false;
                    }
                    Err(err) => {
                        open.error = Some(format!(
                            "The chat was kept: {err}. Close programs and terminals that use \
                             the folder, then try again."
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_delete_chat(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let open = self.delete_chat.as_ref()?;
        let line = |glyph: Icon, text: String| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(
                    icon(glyph).size(px(13.)).mt(px(2.)).flex_none().text_color(theme.text_muted),
                )
                .child(div().flex_1().min_w_0().child(text))
                .into_any_element()
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        match &open.folder {
            None => lines.push(line(Icon::Info, "Looking at its folder…".into())),
            Some(folder) => {
                lines.extend(folder_line(folder).map(|(glyph, text)| line(glyph, text)));
                if matches!(folder, ChatFolder::Goes { .. }) {
                    lines.push(line(
                        Icon::Branch,
                        "Its branch and commits stay in your repository.".into(),
                    ));
                }
            }
        }
        if open.working {
            lines.push(line(Icon::Info, "It is working now: its turn is stopped.".into()));
        }
        if open.children > 0 {
            let chats = if open.children == 1 { "sub-chat stays" } else { "sub-chats stay" };
            lines.push(line(Icon::Info, format!("Its {} {chats}.", open.children)));
        }
        let unsaved = matches!(open.folder, Some(ChatFolder::Goes { unsaved: true, .. }));
        let warning = unsaved.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(RADIUS))
                .bg(theme.danger_soft)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            icon(Icon::AlertCircle)
                                .size(px(14.))
                                .mt(px(2.))
                                .flex_none()
                                .text_color(theme.danger),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child("Its folder has changes that were never committed."),
                        ),
                )
                .child(
                    div()
                        .id("delete-chat-discard")
                        .flex()
                        .items_start()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(TEXT_UI))
                        .child(dialog::checkbox(open.discard, theme).mt(px(1.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child("Delete them too (they cannot be recovered)"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(open) = this.delete_chat.as_mut() {
                                open.discard = !open.discard;
                            }
                            cx.notify();
                        })),
                )
        });
        let wait = blocked(open.folder.as_ref(), open.discard, open.busy);
        let title: SharedString = format!("Delete {} for good?", open.name).into();
        Some(
            dialog::backdrop()
                .child(
                    dialog::card("delete-chat", 460., theme)
                        .child(dialog::icon_title(Icon::Trash, title, theme))
                        .child(dialog::body(
                            "The chat, its messages, checkpoints, agent session, pasted images \
                             and working notes are deleted from this PC. This cannot be undone. \
                             To keep it out of the way instead, archive it.",
                            theme,
                        ))
                        .children(lines)
                        .children(warning)
                        .children(open.error.clone().map(|e| {
                            div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)
                        }))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "delete-chat-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_delete_chat(cx)),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "delete-chat-confirm",
                                        if open.busy { "Deleting…" } else { "Delete chat" },
                                        ButtonKind::Danger,
                                        theme,
                                    )
                                    .when(wait, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.confirm_delete_chat(window, cx),
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn delete_waits_for_the_look_and_for_unsaved_work_to_be_given_up() {
        let goes = |unsaved| ChatFolder::Goes { path: PathBuf::from("wt"), unsaved };
        // Git still looks, or a delete runs.
        assert!(blocked(None, false, false));
        assert!(blocked(Some(&ChatFolder::None), false, true));
        // Nothing unsaved: at once.
        assert!(!blocked(Some(&ChatFolder::None), false, false));
        assert!(!blocked(Some(&goes(false)), false, false));
        assert!(!blocked(Some(&ChatFolder::Stays { path: PathBuf::from("mine") }), false, false));
        // Unsaved work: only after the tick.
        assert!(blocked(Some(&goes(true)), false, false));
        assert!(!blocked(Some(&goes(true)), true, false));
    }

    #[test]
    fn the_folder_line_says_what_goes_and_what_stays() {
        assert_eq!(folder_line(&ChatFolder::None), None);
        let goes = ChatFolder::Goes { path: PathBuf::from("wt"), unsaved: false };
        assert!(folder_line(&goes).unwrap().1.starts_with("Its folder is deleted too"));
        let stays = ChatFolder::Stays { path: PathBuf::from("mine") };
        assert!(folder_line(&stays).unwrap().1.starts_with("Its folder stays"));
    }
}
