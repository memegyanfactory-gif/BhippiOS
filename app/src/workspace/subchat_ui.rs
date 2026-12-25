//! "New sub-chat…" (a chat's ⋯ menu) and `/subchat <brief>` in a composer:
//! a dialog with the brief, where the sub-chat works (the parent's folder or
//! its own worktree), and Start. The sub-chat runs the parent's agent and
//! model, hangs under the parent in the sidebar, and the parent gets a
//! result card when it finishes (not a message: the user started it).

use bhippi_core::SubChatRequest;
use bhippi_core::subchats::SubChatWorkspace;
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{TEXT_META, Theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{AnyElement, Context, Entity, SharedString, Window, div, prelude::*, px};

use super::Workspace;

/// The open "New sub-chat" dialog.
pub struct SubChatDialog {
    parent_id: String,
    parent_name: String,
    brief: Entity<TextInput>,
    workspace: SubChatWorkspace,
    /// Why starting is not possible (limits), or why it failed.
    error: Option<String>,
    busy: bool,
}

impl Workspace {
    pub fn is_subchat_open(&self) -> bool {
        self.subchat.is_some()
    }

    pub fn close_subchat(&mut self, cx: &mut Context<Self>) {
        if self.subchat.as_ref().is_some_and(|d| !d.busy) {
            self.subchat = None;
            cx.notify();
        }
    }

    /// Opens the dialog for a sub-chat under `chat_id`, with `brief` filled in.
    pub fn open_subchat(
        &mut self,
        chat_id: &str,
        brief: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_menu = None;
        let Some(parent) = self.chats.iter().find(|c| c.id == chat_id).cloned() else { return };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder(
                "What should the sub-chat do? Goal, files, constraints, how to check it is done.",
                cx,
            );
            input.set_max_lines(8, cx);
            input.set_text(brief.to_string(), cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
            if matches!(event, TextInputEvent::Submit(_)) {
                this.start_subchat(window, cx);
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        let error = self.core.hub().spawn_refusal(chat_id).map(|r| r.message());
        self.subchat = Some(SubChatDialog {
            parent_id: parent.id.clone(),
            parent_name: parent.display_name().to_string(),
            brief: input,
            workspace: SubChatWorkspace::Shared,
            error,
            busy: false,
        });
        cx.notify();
    }

    fn start_subchat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.subchat.as_mut() else { return };
        let brief = dialog.brief.read(cx).text().trim().to_string();
        if dialog.busy {
            return;
        }
        if brief.is_empty() {
            dialog.error = Some("Say what the sub-chat should do first.".into());
            cx.notify();
            return;
        }
        dialog.busy = true;
        dialog.error = None;
        let request = SubChatRequest {
            parent_chat_id: dialog.parent_id.clone(),
            brief,
            workspace: dialog.workspace,
            by_agent: false,
            ..Default::default()
        };
        let parent_id = dialog.parent_id.clone();
        let hub = self.core.hub();
        // Making a worktree runs git: off the UI thread.
        let task = cx.background_spawn(async move { hub.spawn_subchat(request) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(_) => {
                        this.subchat = None;
                        // Show the new branch under its parent.
                        if let Some(fold) = this.folds.get_mut(&parent_id) {
                            fold.set(true, std::time::Instant::now());
                        }
                        this.reload(window, cx);
                    }
                    Err(err) => {
                        if let Some(dialog) = this.subchat.as_mut() {
                            dialog.busy = false;
                            dialog.error = Some(err.to_string());
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_subchat_dialog(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let open = self.subchat.as_ref()?;
        let empty = open.brief.read(cx).text().trim().is_empty();
        let blocked = open.busy || empty;
        let choice = |id: &'static str, value: SubChatWorkspace, label: &'static str| {
            let on = open.workspace == value;
            div()
                .id(id)
                .flex()
                .items_start()
                .gap_2()
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .mt(px(2.))
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(if on { theme.accent_green } else { theme.text_faint })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.child(div().size(px(6.)).rounded_full().bg(theme.accent_green))
                        }),
                )
                .child(div().flex_1().min_w_0().child(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(dialog) = this.subchat.as_mut() {
                        dialog.workspace = value;
                    }
                    cx.notify();
                }))
        };
        Some(
            dialog::backdrop()
                .child(
                    dialog::card("subchat-dialog", 500., theme)
                        .child(dialog::icon_title(
                            Icon::Branch,
                            format!("New sub-chat under {}", open.parent_name),
                            theme,
                        ))
                        .child(dialog::body(
                            "A sub-chat is another chat in this project that works on one part \
                             on its own and hangs under this chat in the sidebar. It cannot see \
                             this conversation, so give it everything it needs.",
                            theme,
                        ))
                        .child(dialog::field(theme).min_h(px(96.)).child(open.brief.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(choice(
                                    "subchat-shared",
                                    SubChatWorkspace::Shared,
                                    "Same folder as the parent (reading, research, separate files)",
                                ))
                                .child(choice(
                                    "subchat-worktree",
                                    SubChatWorkspace::Worktree,
                                    "Its own worktree and branch (edits in parallel; git projects)",
                                )),
                        )
                        .children(open.error.clone().map(|e| {
                            div()
                                .text_size(px(TEXT_META))
                                .text_color(theme.danger)
                                .child(SharedString::from(e))
                        }))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "subchat-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.close_subchat(cx))),
                                )
                                .child(
                                    dialog::button(
                                        "subchat-start",
                                        if open.busy { "Starting…" } else { "Start sub-chat" },
                                        ButtonKind::Primary,
                                        theme,
                                    )
                                    .when(blocked, |b| b.opacity(0.45).cursor_default())
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.start_subchat(window, cx),
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The smoke run: the dialog open over `chat`, with a brief typed in.
    pub fn demo_subchat_dialog(
        &mut self,
        planet: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.chats.iter().find(|c| c.planet_name == planet).map(|c| c.id.clone());
        if let Some(id) = id {
            self.open_subchat(
                &id,
                "Write integration tests for the checkout API. Files: src/api/checkout.rs. \
                 Done when `cargo test checkout` passes.",
                window,
                cx,
            );
        }
    }

    /// The smoke run: a made-up sub-chat tree under `planet` (nothing runs
    /// in them): two sub-chats, one with its own, in the states the dots
    /// show: working, waiting, done (unseen) and failed.
    pub fn demo_subchat_tree(&mut self, planet: &str, window: &mut Window, cx: &mut Context<Self>) {
        use bhippi_protocol::{ChatOrigin, ChatStatus};
        let Some(parent) = self.chats.iter().find(|c| c.planet_name == planet).cloned() else {
            return;
        };
        let agent = parent.agent_id.clone();
        let made = self.with_store(|store| {
            let mut add = |under: &str, origin: ChatOrigin, status: ChatStatus| {
                let chat = store.create_chat(&parent.project_id, &agent)?;
                store.set_chat_origin(&chat.id, origin, Some(under))?;
                store.set_chat_status(&chat.id, status)?;
                Ok::<_, bhippi_store::StoreError>(chat.id)
            };
            let a = add(&parent.id, ChatOrigin::SubChat, ChatStatus::Running)?;
            let b = add(&parent.id, ChatOrigin::SubChat, ChatStatus::Idle)?;
            let c = add(&a, ChatOrigin::SubChatUser, ChatStatus::Waiting)?;
            let d = add(&parent.id, ChatOrigin::SubChat, ChatStatus::Error)?;
            Ok(vec![a, b, c, d])
        });
        if let Some(ids) = made {
            self.unseen.insert(ids[1].clone());
            self.reload(window, cx);
            // The newest branch draws itself in.
            self.born.insert(ids[3].clone(), std::time::Instant::now());
        }
        cx.notify();
    }

    /// For screenshots (plan SW12): a made-up team of five sub-chats under
    /// `planet` with roles and states, two of them mid tool call (editing a
    /// file, opening a page), and the full task list with the roster open.
    pub fn demo_team_roster(&mut self, planet: &str, window: &mut Window, cx: &mut Context<Self>) {
        use bhippi_protocol::{AgentEvent, ChatOrigin, ChatStatus, ToolKind};
        let Some(parent) = self.chats.iter().find(|c| c.planet_name == planet).cloned() else {
            return;
        };
        let agent = parent.agent_id.clone();
        let plan = [
            ("Code", ChatStatus::Running),
            ("Code", ChatStatus::Idle),
            ("Browser", ChatStatus::Running),
            ("Review", ChatStatus::Waiting),
            ("Design", ChatStatus::Error),
        ];
        let made = self.with_store(|store| {
            let mut ids = Vec::new();
            for (_, status) in plan {
                let chat = store.create_chat(&parent.project_id, &agent)?;
                store.set_chat_origin(&chat.id, ChatOrigin::SubChat, Some(&parent.id))?;
                store.set_chat_status(&chat.id, status)?;
                ids.push(chat.id);
            }
            Ok::<_, bhippi_store::StoreError>(ids)
        });
        let Some(ids) = made else { return };
        for (id, (role, _)) in ids.iter().zip(plan) {
            self.hub().set_team_role(id, role);
        }
        self.reload(window, cx);
        let dir = self.chat_folder(&parent.id).unwrap_or_default();
        let calls = [
            (
                &ids[0],
                ToolKind::Edit,
                "Edit",
                serde_json::json!({ "file_path": dir.join("src").join("main.rs"), "old_string": "fn main" }),
            ),
            (
                &ids[2],
                ToolKind::Other,
                "mcp__bhippi__browser_navigate",
                serde_json::json!({ "url": "https://example.com" }),
            ),
        ];
        for (n, (chat, kind, title, input)) in calls.into_iter().enumerate() {
            let event = AgentEvent::ToolStart {
                tool_call_id: format!("team-demo-{n}"),
                kind,
                title: title.into(),
                input: Some(input.to_string()),
            };
            self.observe_surface_work(chat, &event, cx);
        }
        self.open_task_list(&parent.id, cx);
    }

    /// The smoke run: every dot state on the existing chats (in memory only).
    /// The smoke run: shows one chat as working in the sidebar (its dot,
    /// the row's moving dash and the connector's flowing dots), in memory.
    pub fn demo_chat_running(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.status = bhippi_protocol::ChatStatus::Running;
        }
        cx.notify();
    }

    pub fn demo_status_dots(&mut self, cx: &mut Context<Self>) {
        use bhippi_protocol::ChatStatus;
        let states = [
            ("Mercury", ChatStatus::Running),
            ("Venus", ChatStatus::Waiting),
            ("Earth", ChatStatus::Idle),
            ("Mars", ChatStatus::Error),
        ];
        for chat in &mut self.chats {
            if let Some((_, status)) = states.iter().find(|(name, _)| *name == chat.planet_name) {
                chat.status = *status;
            }
        }
        if let Some(earth) = self.chats.iter().find(|c| c.planet_name == "Earth") {
            self.unseen.insert(earth.id.clone());
        }
        cx.notify();
    }
}
