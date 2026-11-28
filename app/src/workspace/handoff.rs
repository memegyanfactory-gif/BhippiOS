//! The "Hand off…" dialog: pick where a chat's work continues (a new chat in
//! this project or another one, or an existing chat), the agent and model of
//! a new chat, add a note, edit the brief Bhippi drafted (or let the chat's
//! own agent write it), and send it.

use bhippi_core::{AGENT_BRIEF_TIMEOUT, BriefDraft, HandoffRequest, HubError};
use bhippi_protocol::ChatStatus;
use bhippi_ui::TextInput;
use bhippi_ui::TextInputEvent;
use bhippi_ui::composer::model_label;
use bhippi_ui::dialog::{self, ButtonKind};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::logos::provider_logo;
use bhippi_ui::theme::{BUTTON_H, RADIUS_SM, SPACE_SM, TEXT_META, TEXT_UI, Theme};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, SharedString, Window, div, img, prelude::*, px,
};

use super::{OpenMode, Workspace};

/// A list (models, projects, chats) longer than this gets a search box.
const SEARCH_FROM: usize = 6;
/// Rows of chips a list shows before it scrolls.
const LIST_ROWS: f32 = 3.;

/// Whether `text` matches what was typed: every word of `query` appears in
/// it, ignoring case. An empty query matches everything.
fn matches_query(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.split_whitespace().all(|word| text.contains(&word.to_lowercase()))
}

/// The open dialog.
pub(super) struct HandoffDialog {
    from_chat_id: String,
    from_name: String,
    from_project_id: String,
    /// The source chat's agent id (for "Let <agent> write the brief").
    from_agent: String,
    /// The project the work goes to.
    project_id: String,
    /// An existing chat that continues the work; `None` makes a new chat.
    to_chat: Option<String>,
    /// The source chat's agent is writing the brief.
    agent_writing: bool,
    /// What happened to the agent's brief (written, or why Bhippi's was kept).
    agent_result: Option<Result<String, String>>,
    /// The source chat's worktree branch, if it has one.
    branch: Option<String>,
    agent_id: String,
    model: Option<String>,
    same_workspace: bool,
    note: Entity<TextInput>,
    brief: Entity<TextInput>,
    /// Search boxes over the model, project and chat lists.
    model_search: Entity<TextInput>,
    project_search: Entity<TextInput>,
    chat_search: Entity<TextInput>,
    files: Vec<String>,
    /// The brief is still being written (git runs in the background).
    drafting: bool,
    sending: bool,
    error: Option<String>,
}

impl Workspace {
    /// Whether the handoff dialog is open (for the shell and the smoke run).
    pub fn is_handoff_open(&self) -> bool {
        self.handoff.is_some()
    }

    /// The open dialog's state: still drafting or sending, and the brief.
    pub fn handoff_draft(&self, cx: &gpui::App) -> Option<(bool, String)> {
        let dialog = self.handoff.as_ref()?;
        Some((dialog.drafting || dialog.sending, dialog.brief.read(cx).text().to_string()))
    }

    /// Opens "Hand off…" for a chat: the brief is drafted in the background.
    pub fn open_handoff(&mut self, chat_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.iter().find(|c| c.id == chat_id).cloned() else { return };
        self.chat_menu = None;
        let note = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Optional note for the next agent", cx);
            input.set_max_lines(1, cx);
            input
        });
        let brief = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Writing the brief…", cx);
            input.set_max_lines(7, cx);
            input
        });
        // Enter in the note sends; the brief takes Shift+Enter for new lines.
        cx.subscribe_in(&note, window, |this, _, event, window, cx| {
            if let bhippi_ui::TextInputEvent::Submit(_) = event {
                this.send_handoff(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&brief, window, |this, _, event, window, cx| {
            if let bhippi_ui::TextInputEvent::Submit(_) = event {
                this.send_handoff(window, cx);
            }
        })
        .detach();
        note.update(cx, |input, _| input.focus(window));
        let search = |placeholder: &'static str, cx: &mut Context<Self>| {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input.set_max_lines(1, cx);
                input
            });
            cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
                if *event == TextInputEvent::Changed {
                    cx.notify();
                }
            })
            .detach();
            input
        };
        let model_search = search("Search models", cx);
        let project_search = search("Search projects", cx);
        let chat_search = search("Search chats", cx);
        // A chat whose agent is switched off for chats (Settings › Providers)
        // hands off to the default agent instead.
        let agent_id = {
            let off = crate::prefs::providers_off(&self.store);
            let ids: Vec<String> = self.agents.iter().map(|a| a.id.clone()).collect();
            bhippi_core::providers::pick_agent(
                &chat.agent_id,
                &[self.default_agent.as_str()],
                &ids,
                &off,
            )
        };
        let model = if agent_id == chat.agent_id { chat.model.clone() } else { None };
        self.handoff = Some(HandoffDialog {
            from_chat_id: chat.id.clone(),
            from_name: chat.planet_name.clone(),
            from_project_id: chat.project_id.clone(),
            from_agent: chat.agent_id.clone(),
            project_id: chat.project_id.clone(),
            to_chat: None,
            agent_writing: false,
            agent_result: None,
            branch: chat.branch.clone(),
            agent_id,
            model,
            same_workspace: true,
            note,
            brief,
            model_search,
            project_search,
            chat_search,
            files: Vec::new(),
            drafting: true,
            sending: false,
            error: None,
        });
        let hub = self.core.hub();
        let id = chat.id.clone();
        let task = cx.background_spawn(async move { hub.draft_brief(&id, None) });
        cx.spawn(async move |this, cx| {
            let draft = task.await;
            this.update(cx, |this, cx| this.on_brief_drafted(&chat.id, draft, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn on_brief_drafted(
        &mut self,
        chat_id: &str,
        draft: Result<BriefDraft, HubError>,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.handoff.as_mut().filter(|d| d.from_chat_id == chat_id) else {
            return;
        };
        dialog.drafting = false;
        match draft {
            Ok(draft) => {
                dialog.files = draft.files;
                dialog.brief.update(cx, |input, cx| {
                    input.set_placeholder("The brief the new chat starts with", cx);
                    input.set_text(draft.brief, cx);
                    input.scroll_to_start(cx);
                });
            }
            Err(err) => dialog.error = Some(format!("Could not write the brief: {err}")),
        }
        cx.notify();
    }

    /// Where the work goes: a project (`None`: the source's) and an existing
    /// chat in it (`None`: a new chat).
    pub fn set_handoff_destination(
        &mut self,
        project_id: Option<String>,
        to_chat: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.handoff else { return };
        dialog.project_id = project_id.unwrap_or_else(|| dialog.from_project_id.clone());
        dialog.to_chat = to_chat.filter(|id| {
            self.chats.iter().any(|c| c.id == *id && c.project_id == dialog.project_id)
        });
        dialog.error = None;
        cx.notify();
    }

    /// The open dialog's destination: (project id, existing chat id).
    pub fn handoff_destination(&self) -> Option<(String, Option<String>)> {
        let dialog = self.handoff.as_ref()?;
        Some((dialog.project_id.clone(), dialog.to_chat.clone()))
    }

    /// Whether the agent's brief is being written, and how it went.
    pub fn handoff_agent_state(&self) -> Option<(bool, Option<Result<String, String>>)> {
        let dialog = self.handoff.as_ref()?;
        Some((dialog.agent_writing, dialog.agent_result.clone()))
    }

    /// "Let <agent> write the brief": a one-off turn in the source chat asks
    /// its agent for the brief, which replaces the text when it arrives.
    /// On failure or timeout Bhippi's brief stays.
    pub fn ask_agent_for_brief(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.handoff else { return };
        if dialog.drafting || dialog.sending || dialog.agent_writing {
            return;
        }
        let busy = self.chats.iter().find(|c| c.id == dialog.from_chat_id).is_some_and(|c| {
            matches!(c.status, ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting)
        });
        let agent = self
            .agents
            .iter()
            .find(|a| a.id == dialog.from_agent)
            .map_or_else(|| dialog.from_agent.clone(), |a| a.display_name.clone());
        if busy {
            dialog.agent_result =
                Some(Err(format!("{} is busy; Bhippi's brief is kept.", dialog.from_name)));
            cx.notify();
            return;
        }
        dialog.agent_writing = true;
        dialog.agent_result = None;
        dialog.error = None;
        let note = dialog.note.read(cx).text().trim().to_string();
        let note = (!note.is_empty()).then_some(note);
        let (hub, id) = (self.core.hub(), dialog.from_chat_id.clone());
        let task = cx.background_spawn(async move {
            hub.agent_brief(&id, note.as_deref(), AGENT_BRIEF_TIMEOUT)
        });
        let chat_id = dialog.from_chat_id.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let Some(dialog) = this.handoff.as_mut().filter(|d| d.from_chat_id == chat_id)
                else {
                    return;
                };
                dialog.agent_writing = false;
                match result {
                    Ok(draft) => {
                        if !draft.files.is_empty() {
                            dialog.files = draft.files;
                        }
                        dialog.brief.update(cx, |input, cx| {
                            input.set_text(draft.brief, cx);
                            input.scroll_to_start(cx);
                        });
                        dialog.agent_result = Some(Ok(format!("Written by {agent}.")));
                    }
                    Err(err) => {
                        dialog.agent_result = Some(Err(format!(
                            "{agent} could not write it ({err}); Bhippi's brief is kept."
                        )));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn close_handoff(&mut self, cx: &mut Context<Self>) {
        self.handoff = None;
        cx.notify();
    }

    /// The smoke run: types into the open dialog's chat search.
    pub fn demo_handoff_search(&mut self, query: &str, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.handoff {
            let text = query.to_string();
            dialog.chat_search.update(cx, |input, cx| input.set_text(text, cx));
            cx.notify();
        }
    }

    /// Picks the agent (and model) that continues the work.
    pub fn set_handoff_target(
        &mut self,
        agent_id: &str,
        model: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(dialog) = &mut self.handoff {
            dialog.agent_id = agent_id.to_string();
            dialog.model = model;
            cx.notify();
        }
    }

    /// Sends the brief to a new chat; on success shows that chat.
    pub fn send_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.handoff else { return };
        if dialog.drafting || dialog.sending || dialog.agent_writing {
            return;
        }
        let mut brief = dialog.brief.read(cx).text().trim().to_string();
        let note = dialog.note.read(cx).text().trim().to_string();
        if !note.is_empty() && !brief.contains(&note) {
            brief.push_str(&format!("\n\n## Note from the user\n{note}"));
        }
        if brief.is_empty() {
            dialog.error = Some("The brief is empty.".into());
            cx.notify();
            return;
        }
        dialog.sending = true;
        dialog.error = None;
        let other_project = dialog.project_id != dialog.from_project_id;
        let request = HandoffRequest {
            from_chat_id: dialog.from_chat_id.clone(),
            to_chat_id: dialog.to_chat.clone(),
            project_id: other_project.then(|| dialog.project_id.clone()),
            agent_id: dialog.agent_id.clone(),
            model: dialog.model.clone(),
            effort: None,
            mode: None,
            brief_md: brief,
            files: dialog.files.clone(),
            same_workspace: dialog.same_workspace,
        };
        let hub = self.core.hub();
        let task = cx.background_spawn(async move { hub.handoff(request) });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(outcome) => {
                    this.handoff = None;
                    this.reload(window, cx);
                    this.open_chat(&outcome.chat.id, OpenMode::Replace, window, cx);
                    cx.notify();
                }
                Err(err) => {
                    if let Some(dialog) = &mut this.handoff {
                        dialog.sending = false;
                        dialog.error = Some(format!("The handoff failed: {err}"));
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_handoff(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.handoff.as_ref()?;
        let label = |text: &'static str| {
            div()
                .w(px(64.))
                .flex_none()
                .pt(px(5.))
                .text_size(px(TEXT_META))
                .text_color(theme.text_faint)
                .child(text)
        };
        let chip = |id: SharedString, selected: bool| {
            let hover = theme.bg_hover;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(BUTTON_H))
                .px_2p5()
                .rounded(px(RADIUS_SM))
                .border_1()
                .text_size(px(TEXT_UI))
                .cursor_pointer()
                .when(selected, |c| c.bg(theme.bg_active).border_color(theme.focus_ring))
                .when(!selected, |c| {
                    c.border_color(theme.border)
                        .text_color(theme.text_muted)
                        .hover(move |s| s.bg(hover))
                })
        };

        let query = |input: &Entity<TextInput>| input.read(cx).text().to_string();
        let (model_query, project_query, chat_query) = (
            query(&dialog.model_search),
            query(&dialog.project_search),
            query(&dialog.chat_search),
        );
        // A list that scrolls after a few rows, with a search box over it
        // when it is long (or a search is typed).
        let list_h = LIST_ROWS * BUTTON_H + (LIST_ROWS - 1.) * SPACE_SM;
        let listed = |id: &'static str,
                      total: usize,
                      typed: &str,
                      input: &Entity<TextInput>,
                      chips: gpui::Div| {
            let searching = total > SEARCH_FROM || !typed.is_empty();
            div()
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .flex_1()
                .min_w_0()
                .when(searching, |d| {
                    d.child(dialog::field(theme).py(px(SPACE_SM)).w_full().child(input.clone()))
                })
                .child(div().id(id).max_h(px(list_h)).overflow_y_scroll().child(chips))
        };

        // Agents: every installed provider (any provider: switching is the point).
        let mut agents = div().flex().flex_wrap().gap_1p5().flex_1();
        // Agents switched off for chats (Settings › Providers) are not
        // offered, except the one already chosen.
        let off = crate::prefs::providers_off(&self.store);
        let installed: Vec<_> = self
            .agents
            .iter()
            .filter(|a| a.id == dialog.agent_id || (a.install.is_some() && !off.contains(&a.id)))
            .collect();
        let shown = if installed.is_empty() { self.agents.iter().collect() } else { installed };
        for agent in shown {
            let selected = agent.id == dialog.agent_id;
            let id = agent.id.clone();
            let mark = match provider_logo(&agent.id).or_else(|| provider_logo(&agent.display_name))
            {
                Some(logo) => div()
                    .size(px(16.))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(logo.tile, |d, c| d.bg(c))
                    .child(img(logo.image.clone()).size(px(if logo.tile.is_some() {
                        11.
                    } else {
                        16.
                    })))
                    .into_any_element(),
                None => {
                    icon(Icon::Circle).size(px(12.)).text_color(theme.text_faint).into_any_element()
                }
            };
            agents = agents.child(
                chip(SharedString::from(format!("handoff-agent-{}", agent.id)), selected)
                    .child(mark)
                    .child(agent.display_name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_handoff_target(&id, None, cx);
                    })),
            );
        }

        // Models of the chosen agent, the CLI's default first.
        let mut models = div().flex().flex_wrap().gap_1p5().flex_1();
        models = models.child(
            chip("handoff-model-default".into(), dialog.model.is_none()).child("Default").on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(agent) = this.handoff.as_ref().map(|d| d.agent_id.clone()) {
                        this.set_handoff_target(&agent, None, cx);
                    }
                }),
            ),
        );
        let mut model_total = 1;
        if let Some(Ok(list)) = self.extras.get(&dialog.agent_id).and_then(|e| e.models.as_ref()) {
            let all: Vec<_> = list.iter().filter(|m| !m.is_default).collect();
            model_total += all.len();
            for model in all.into_iter().filter(|m| {
                dialog.model.as_deref() == Some(m.id.as_str())
                    || matches_query(&model_query, &format!("{} {}", model_label(m), m.id))
            }) {
                let selected = dialog.model.as_deref() == Some(model.id.as_str());
                let (agent, model_id) = (dialog.agent_id.clone(), model.id.clone());
                models = models.child(
                    chip(SharedString::from(format!("handoff-model-{}", model.id)), selected)
                        .child(model_label(model))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_handoff_target(&agent, Some(model_id.clone()), cx);
                        })),
                );
            }
        }

        // Where: a project, then a new chat or one of its chats.
        let other_project = dialog.project_id != dialog.from_project_id;
        let mut projects = div().flex().flex_wrap().gap_1p5().flex_1();
        let mut ordered: Vec<_> = self.projects.iter().collect();
        ordered.sort_by_key(|p| p.id != dialog.from_project_id);
        let project_total = ordered.len();
        for project in ordered
            .into_iter()
            .filter(|p| p.id == dialog.project_id || matches_query(&project_query, &p.name))
        {
            let selected = project.id == dialog.project_id;
            let id = project.id.clone();
            projects = projects.child(
                chip(SharedString::from(format!("handoff-project-{}", project.id)), selected)
                    .child(icon(Icon::Folder).size(px(13.)).text_color(theme.text_faint))
                    .child(project.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_handoff_destination(Some(id.clone()), None, cx);
                    })),
            );
        }
        let mut targets = div().flex().flex_wrap().gap_1p5().flex_1().child(
            chip("handoff-to-new".into(), dialog.to_chat.is_none())
                .child(icon(Icon::Plus).size(px(13.)).text_color(theme.text_faint))
                .child("New chat")
                .on_click(cx.listener(|this, _, _, cx| {
                    let project = this.handoff.as_ref().map(|d| d.project_id.clone());
                    this.set_handoff_destination(project, None, cx);
                })),
        );
        let existing: Vec<_> = self
            .chats
            .iter()
            .filter(|c| c.project_id == dialog.project_id && c.id != dialog.from_chat_id)
            .collect();
        let chat_total = existing.len() + 1;
        for chat in existing.into_iter().filter(|c| {
            dialog.to_chat.as_deref() == Some(c.id.as_str())
                || matches_query(
                    &chat_query,
                    &format!("{} {}", c.display_name(), self.agent_name(&c.agent_id)),
                )
        }) {
            let selected = dialog.to_chat.as_deref() == Some(chat.id.as_str());
            let busy = matches!(
                chat.status,
                ChatStatus::Running | ChatStatus::Queued | ChatStatus::Waiting
            );
            let (id, project) = (chat.id.clone(), chat.project_id.clone());
            targets = targets.child(
                chip(SharedString::from(format!("handoff-to-{}", chat.id)), selected)
                    .child(div().size(px(7.)).rounded_full().bg(if busy {
                        theme.progress
                    } else {
                        theme.text_faint
                    }))
                    .child(chat.display_name().to_string())
                    .child(
                        div()
                            .text_size(px(TEXT_META))
                            .text_color(theme.text_faint)
                            .child(self.agent_name(&chat.agent_id)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_handoff_destination(Some(project.clone()), Some(id.clone()), cx);
                    })),
            );
        }
        let to_existing = dialog.to_chat.clone();
        let existing_name = to_existing
            .as_deref()
            .and_then(|id| self.chats.iter().find(|c| c.id == id))
            .map(|c| c.display_name().to_string());

        let same = dialog.same_workspace;
        let place = match (&dialog.branch, same) {
            (Some(branch), true) => format!("Same folder and branch ({branch})"),
            (None, true) => "Same project folder".to_string(),
            (_, false) => "Its own worktree when the project is a git repository".to_string(),
        };
        let toggle = div()
            .id("handoff-same")
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(TEXT_UI))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .child(dialog::checkbox(same, theme))
            .child(place)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(dialog) = &mut this.handoff {
                    dialog.same_workspace = !dialog.same_workspace;
                    cx.notify();
                }
            }));

        let field = |input: &Entity<TextInput>, min_h: f32| {
            dialog::field(theme).flex_1().min_w_0().min_h(px(min_h)).child(input.clone())
        };
        let files = match dialog.files.len() {
            0 => "No changed files found.".to_string(),
            1 => "1 changed file is listed in the brief.".to_string(),
            n => format!("{n} changed files are listed in the brief."),
        };
        let busy = dialog.drafting || dialog.sending || dialog.agent_writing;
        let send_label = if dialog.sending { "Handing off…" } else { "Hand off" };
        let target_name = self.agent_name(&dialog.agent_id);
        let project_name = self
            .projects
            .iter()
            .find(|p| p.id == dialog.project_id)
            .map_or_else(|| "this project".to_string(), |p| p.name.clone());
        let intro = match &existing_name {
            Some(name) => format!(
                "{name} continues the work: it gets the brief below as its next message, and \
                 both chats link to each other. A short report comes back here when it finishes."
            ),
            None if other_project => format!(
                "A new planet-named chat in {project_name} continues the work with {target_name}, \
                 in its own folder. It starts with the brief below; both chats link to each other."
            ),
            None => format!(
                "A new planet-named chat in this project continues the work with {target_name}. \
                 It starts with the brief below; both chats link to each other."
            ),
        };
        let source_agent = self.agent_name(&dialog.from_agent);
        let writer_label = if dialog.agent_writing {
            format!("{source_agent} is writing the brief…")
        } else {
            format!("Let {source_agent} write the brief")
        };
        let writer = div()
            .flex()
            .items_center()
            .gap_2()
            .pl(px(72.))
            .child(
                div()
                    .id("handoff-agent-brief")
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(BUTTON_H))
                    .px_2p5()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .when(dialog.agent_writing || dialog.drafting, |b| b.opacity(0.6))
                    .when(!dialog.agent_writing && !dialog.drafting, |b| {
                        let hover = theme.bg_hover;
                        b.cursor_pointer().hover(move |s| s.bg(hover))
                    })
                    .child(
                        icon(if dialog.agent_writing { Icon::Loader } else { Icon::Message })
                            .size(px(13.))
                            .text_color(theme.accent),
                    )
                    .child(writer_label)
                    .on_click(cx.listener(|this, _, _, cx| this.ask_agent_for_brief(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(TEXT_META))
                    .text_color(match &dialog.agent_result {
                        Some(Err(_)) => theme.danger,
                        Some(Ok(_)) => theme.success,
                        None => theme.text_faint,
                    })
                    .child(match &dialog.agent_result {
                        Some(Ok(text) | Err(text)) => text.clone(),
                        None if dialog.agent_writing => format!(
                            "A one-off turn in {} asks for the goal, what is done and left, key \
                             files, decisions and how to verify.",
                            dialog.from_name
                        ),
                        None => "Or edit Bhippi's draft below.".to_string(),
                    }),
            );

        // The title and the buttons stay put; what is between scrolls when
        // the window is short.
        let fields = div()
            .id("handoff-fields")
            .flex()
            .flex_col()
            .gap_3()
            .flex_shrink()
            .min_h_0()
            .overflow_y_scroll()
            .child(dialog::body(intro, theme))
            .child(div().flex().gap_2().child(label("Project")).child(listed(
                "handoff-projects",
                project_total,
                &project_query,
                &dialog.project_search,
                projects,
            )))
            .child(div().flex().gap_2().child(label("To")).child(listed(
                "handoff-chats",
                chat_total,
                &chat_query,
                &dialog.chat_search,
                targets,
            )))
            .when(to_existing.is_none(), |card| {
                card.child(div().flex().gap_2().child(label("Agent")).child(agents)).child(
                    div().flex().gap_2().child(label("Model")).child(listed(
                        "handoff-models",
                        model_total,
                        &model_query,
                        &dialog.model_search,
                        models,
                    )),
                )
            })
            .when(to_existing.is_none() && !other_project, |card| {
                card.child(div().flex().gap_2().child(label("Folder")).child(toggle))
            })
            .child(div().flex().gap_2().child(label("Note")).child(field(&dialog.note, 34.)))
            .child(div().flex().gap_2().child(label("Brief")).child(field(&dialog.brief, 120.)))
            .child(writer);
        let fields = bhippi_ui::scrollbar::vertical(
            "handoff-fields",
            div().flex().flex_col().flex_shrink().min_h_0(),
            fields,
            theme,
            window,
            cx,
        );
        let card = dialog::card("handoff-dialog", 620., theme)
            .max_h(relative_h())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::Switch).text_color(theme.accent))
                    .child(dialog::title(format!("Hand off {}", dialog.from_name)).flex_1())
                    .child(
                        div()
                            .id("handoff-close")
                            .p_1()
                            .rounded(px(RADIUS_SM))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.bg_hover))
                            .child(icon(Icon::Close).text_color(theme.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| this.close_handoff(cx))),
                    ),
            )
            .child(fields)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .pl(px(72.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TEXT_META))
                            .text_color(if dialog.error.is_some() {
                                theme.danger
                            } else {
                                theme.text_faint
                            })
                            .child(dialog.error.clone().unwrap_or_else(|| {
                                if dialog.drafting {
                                    "Reading the chat and its changes…".into()
                                } else {
                                    files
                                }
                            })),
                    )
                    .child(
                        dialog::button("handoff-cancel", "Cancel", ButtonKind::Secondary, theme)
                            .on_click(cx.listener(|this, _, _, cx| this.close_handoff(cx))),
                    )
                    .child(
                        dialog::button("handoff-send", send_label, ButtonKind::Primary, theme)
                            .when(busy, |b| b.opacity(0.5).cursor_default())
                            .child(icon(Icon::ArrowUp).size(px(14.)).text_color(gpui::white()))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.send_handoff(window, cx)),
                            ),
                    ),
            );

        Some(dialog::backdrop().child(card).into_any_element())
    }
}

fn relative_h() -> gpui::DefiniteLength {
    gpui::relative(0.92)
}

#[cfg(test)]
mod tests {
    use super::matches_query;

    #[test]
    fn search_matches_every_word_ignoring_case() {
        assert!(matches_query("", "Mercury"));
        assert!(matches_query("  ", "Mercury"));
        assert!(matches_query("mer", "Mercury · Claude"));
        assert!(matches_query("claude MER", "Mercury · Claude"));
        assert!(!matches_query("venus", "Mercury · Claude"));
        assert!(!matches_query("mer codex", "Mercury · Claude"));
    }
}
