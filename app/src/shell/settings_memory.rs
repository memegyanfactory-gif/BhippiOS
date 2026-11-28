//! Settings › Memory (what Bhippi remembers about you: switch it off, edit,
//! delete, add, forget everything) and Settings › Voice › Personality (how
//! the Orchestrator comes across). The rules live in `bhippi_core::brain`;
//! everything stays in this PC's database.

use bhippi_core::brain::{self, Personality};
use bhippi_store::{Memory, MemoryKind, MemorySource};
use bhippi_ui::TextInput;
use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::theme::{
    CARD_PAD, CONTROL_H, RADIUS_SM, ROW_PAD_Y, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI,
};
use gpui::{AnyElement, Context, Entity, SharedString, Window, div, prelude::*, px};

use super::settings::{
    Section, button, choices, danger_button, note, note_row, page, section, setting_block,
    setting_row, toggle,
};
use super::{Shell, glass};

/// The kinds the user can add, with their labels.
const ADD_KINDS: [(MemoryKind, &str); 4] = [
    (MemoryKind::Person, "About you"),
    (MemoryKind::Preference, "Preference"),
    (MemoryKind::Project, "Project"),
    (MemoryKind::Fact, "Fact"),
];

/// Activity rows shown before "and N more".
const ACTIVITY_SHOWN: usize = 12;

/// What Settings › Memory and Voice › Personality are editing.
pub struct MemoryUi {
    /// A memory being edited in place: its id and the input.
    pub edit: Option<(String, Entity<TextInput>)>,
    /// "Add memory": its input (made when the page first draws).
    pub add: Option<Entity<TextInput>>,
    /// The kind a new memory gets.
    pub add_kind: MemoryKind,
    /// "Forget everything?" is being asked.
    pub confirm_forget: bool,
    /// Why the last change was refused.
    pub error: Option<String>,
    /// Voice › Your notes for its personality.
    pub notes: Option<Entity<TextInput>>,
    /// The notes were just saved (or refused, with why).
    pub notes_result: Option<Result<(), String>>,
}

impl Default for MemoryUi {
    fn default() -> Self {
        Self {
            edit: None,
            add: None,
            add_kind: MemoryKind::Fact,
            confirm_forget: false,
            error: None,
            notes: None,
            notes_result: None,
        }
    }
}

/// The heading of a kind's card.
fn group_title(kind: MemoryKind) -> &'static str {
    match kind {
        MemoryKind::Person => "About you",
        MemoryKind::Preference => "Preferences",
        MemoryKind::Project => "Projects",
        MemoryKind::Fact => "Facts",
        MemoryKind::Activity | MemoryKind::Digest => "Recent activity",
    }
}

/// Who wrote a memory, for its row.
fn source_label(source: MemorySource) -> &'static str {
    match source {
        MemorySource::Learned => "Learned",
        MemorySource::User => "Yours",
        MemorySource::Auto => "Bhippi",
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A one-line input as wide as its row.
fn wide_input(input: Entity<TextInput>) -> gpui::Div {
    let theme = glass::theme();
    div()
        .flex()
        .items_center()
        .w_full()
        .h(px(CONTROL_H))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_SM))
        .bg(theme.bg_sidebar)
        .border_1()
        .border_color(theme.border)
        .child(div().flex_1().min_w_0().child(input))
}

impl Shell {
    fn with_store<T>(&self, f: impl FnOnce(&mut bhippi_store::Store) -> T) -> T {
        f(&mut self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Esc on these pages: closes an edit or the question. False when
    /// nothing was open.
    pub(super) fn memory_escape(&mut self) -> bool {
        let m = &mut self.settings.memory;
        let open = m.edit.is_some() || m.confirm_forget || m.error.is_some();
        m.edit = None;
        m.confirm_forget = false;
        m.error = None;
        open
    }

    /// Forgets what the pages were editing (another page, Settings closed).
    pub(super) fn reset_memory_ui(&mut self) {
        let m = &mut self.settings.memory;
        m.edit = None;
        m.confirm_forget = false;
        m.error = None;
        m.notes = None;
        m.notes_result = None;
    }

    fn start_memory_edit(&mut self, memory: &Memory, window: &mut Window, cx: &mut Context<Self>) {
        let text = memory.text.clone();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_max_lines(1, cx);
            input.set_text(text, cx);
            input
        });
        let id = memory.id.clone();
        cx.subscribe(&input, move |this, _, event, cx| {
            if let bhippi_ui::TextInputEvent::Submit(text) = event {
                this.save_memory_edit(&id, text, cx);
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.settings.memory.edit = Some((memory.id.clone(), input));
        self.settings.memory.error = None;
        cx.notify();
    }

    fn save_memory_edit(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        let saved = self.with_store(|s| brain::edit_user_memory(s, id, text));
        match saved {
            Ok(()) => {
                self.settings.memory.edit = None;
                self.settings.memory.error = None;
            }
            Err(why) => self.settings.memory.error = Some(why),
        }
        cx.notify();
    }

    fn delete_memory(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(err) = self.with_store(|s| s.delete_memory(id)) {
            self.settings.memory.error = Some(err.to_string());
        }
        if self.settings.memory.edit.as_ref().is_some_and(|(e, _)| e == id) {
            self.settings.memory.edit = None;
        }
        cx.notify();
    }

    /// "Add memory"'s input, made once.
    fn ensure_memory_add(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(input) = &self.settings.memory.add {
            return input.clone();
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Something Bhippi should know, then Enter", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe(&input, |this, _, event, cx| {
            if let bhippi_ui::TextInputEvent::Submit(text) = event {
                let text = text.clone();
                this.save_memory_add(&text, cx);
            }
        })
        .detach();
        self.settings.memory.add = Some(input.clone());
        input
    }

    fn save_memory_add(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        let kind = self.settings.memory.add_kind;
        match self.with_store(|s| brain::add_user_memory(s, kind, text)) {
            Ok(_) => {
                self.settings.memory.error = None;
                if let Some(input) = &self.settings.memory.add {
                    input.update(cx, |input, cx| input.clear(cx));
                }
            }
            Err(why) => self.settings.memory.error = Some(why),
        }
        cx.notify();
    }

    fn forget_everything(&mut self, cx: &mut Context<Self>) {
        match self.with_store(|s| s.clear_memories()) {
            Ok(n) => {
                self.settings.notice = Some((
                    Section::Memory,
                    format!("Forgot {n} {}.", if n == 1 { "memory" } else { "memories" }),
                ));
            }
            Err(err) => self.settings.memory.error = Some(err.to_string()),
        }
        self.settings.memory.confirm_forget = false;
        self.settings.memory.edit = None;
        cx.notify();
    }

    /// One memory: its text (or the input while it is edited), who wrote
    /// it and when, then edit and delete.
    fn memory_row(&self, memory: &Memory, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let theme = glass::theme();
        let editing = self
            .settings
            .memory
            .edit
            .as_ref()
            .filter(|(id, _)| *id == memory.id)
            .map(|(_, input)| input.clone());
        let id = memory.id.clone();
        let body = match editing {
            Some(input) => wide_input(input).into_any_element(),
            None => div()
                .text_size(px(TEXT_UI))
                .text_color(theme.text)
                .child(memory.text.clone())
                .into_any_element(),
        };
        let when = if memory.kind.is_history() {
            brain::age(memory.updated_at, now)
        } else {
            source_label(memory.source).to_string()
        };
        let actions = if self.settings.memory.edit.as_ref().is_some_and(|(e, _)| *e == memory.id) {
            let save_id = id.clone();
            div()
                .flex()
                .gap(px(SPACE_XS))
                .child(button(SharedString::from(format!("mem-save-{id}")), "Save").on_click(
                    cx.listener(move |this, _, _, cx| {
                        let text = this
                            .settings
                            .memory
                            .edit
                            .as_ref()
                            .map(|(_, input)| input.read(cx).text().to_string())
                            .unwrap_or_default();
                        this.save_memory_edit(&save_id, &text, cx);
                    }),
                ))
                .child(button(SharedString::from(format!("mem-cancel-{id}")), "Cancel").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.memory.edit = None;
                        this.settings.memory.error = None;
                        cx.notify();
                    }),
                ))
        } else {
            let edit = memory.clone();
            let gone = id.clone();
            div()
                .flex()
                .gap(px(SPACE_XS))
                .when(!memory.kind.is_history(), |d| {
                    d.child(
                        kit::icon_button_sm(
                            SharedString::from(format!("mem-edit-{id}")),
                            Icon::Pencil,
                            &theme,
                        )
                        .tooltip(kit::tooltip("Edit"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.start_memory_edit(&edit, window, cx),
                        )),
                    )
                })
                .child(
                    kit::icon_button_sm(
                        SharedString::from(format!("mem-delete-{id}")),
                        Icon::Trash,
                        &theme,
                    )
                    .tooltip(kit::tooltip("Forget this"))
                    .on_click(cx.listener(move |this, _, _, cx| this.delete_memory(&gone, cx))),
                )
        };
        div()
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .px(px(CARD_PAD))
            .py(px(ROW_PAD_Y))
            .child(div().flex_1().min_w_0().child(body))
            .child(
                div().flex_none().text_size(px(TEXT_META)).text_color(theme.text_faint).child(when),
            )
            .child(actions)
            .into_any_element()
    }

    /// Settings › Memory.
    pub(super) fn render_memory_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let _ = window;
        let (on, memories) =
            self.with_store(|s| (brain::enabled(s), s.list_memories().unwrap_or_default()));
        let now = now_millis();
        let add_input = self.ensure_memory_add(cx);

        let mut page =
            page(Section::Memory, None).children(self.page_notice(Section::Memory)).child(section(
                "Memory",
                [
                    setting_row(
                        "Remember things about me",
                        "The Orchestrator learns your name, how you like things done, your \
                         projects and what you have worked on, and keeps it in mind in every \
                         conversation. After each exchange its own agent picks what is worth \
                         keeping; passwords, keys, card numbers and email addresses are never \
                         kept. Off: nothing new is learned and nothing is used.",
                        toggle("memory-enabled", on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Err(err) = this.with_store(|s| brain::set_enabled(s, !on)) {
                                    this.error = Some(format!("Could not save: {err}").into());
                                }
                                cx.notify();
                            },
                        )),
                    ),
                    note_row(
                        "Memories stay on this PC, in Bhippi's own database. Only what is \
                         relevant goes into the Orchestrator's conversation, to the agent it \
                         uses.",
                    ),
                ],
            ));

        if let Some(error) = self.settings.memory.error.clone() {
            page = page.child(super::settings::notice_strip(error));
        }

        // One card per kind, people first; activity last and shortened.
        let kinds = [
            MemoryKind::Person,
            MemoryKind::Preference,
            MemoryKind::Project,
            MemoryKind::Fact,
            MemoryKind::Activity,
        ];
        let mut any = false;
        for kind in kinds {
            let of_kind: Vec<&Memory> = memories
                .iter()
                .filter(|m| {
                    m.kind == kind || (kind == MemoryKind::Activity && m.kind == MemoryKind::Digest)
                })
                .collect();
            if of_kind.is_empty() {
                continue;
            }
            any = true;
            let total = of_kind.len();
            let shown = if kind == MemoryKind::Activity { ACTIVITY_SHOWN } else { total };
            let mut rows: Vec<AnyElement> =
                of_kind.iter().take(shown).map(|m| self.memory_row(m, now, cx)).collect();
            if total > shown {
                rows.push(note_row(format!(
                    "And {} more. Older activity is folded into a short digest.",
                    total - shown
                )));
            }
            page = page.child(section(format!("{} \u{b7} {total}", group_title(kind)), rows));
        }
        if !any {
            page = page.child(section(
                "Memories",
                [note_row(
                    "Nothing yet. Talk to the Orchestrator (double-tap Ctrl), or add \
                     something below: your name, how you like answers, what you are working on.",
                )],
            ));
        }

        let kind = self.settings.memory.add_kind;
        let kinds = choices(
            "memory-add-kind",
            ADD_KINDS.map(|(k, label)| (k, label.to_string())),
            kind,
            cx,
            |this, kind, _| this.settings.memory.add_kind = kind,
        );
        let add = div().flex().flex_col().gap(px(SPACE_SM)).child(kinds).child(
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(div().flex_1().min_w_0().child(wide_input(add_input.clone())))
                .child(button("memory-add", "Add").on_click(cx.listener(move |this, _, _, cx| {
                    let text = add_input.read(cx).text().to_string();
                    this.save_memory_add(&text, cx);
                }))),
        );
        let count = memories.len();
        let forget: AnyElement = if self.settings.memory.confirm_forget {
            div()
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(note(format!(
                    "Forget all {count} {}? This cannot be undone.",
                    if count == 1 { "memory" } else { "memories" }
                )))
                .child(
                    danger_button("memory-forget-yes", "Forget everything")
                        .on_click(cx.listener(|this, _, _, cx| this.forget_everything(cx))),
                )
                .child(button("memory-forget-no", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.memory.confirm_forget = false;
                        cx.notify();
                    },
                )))
                .into_any_element()
        } else {
            button("memory-forget", "Forget everything")
                .when(count == 0, |b| b.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if count > 0 {
                        this.settings.memory.confirm_forget = true;
                        cx.notify();
                    }
                }))
                .into_any_element()
        };
        page.child(section(
            "Change what it knows",
            [
                setting_block(
                    "Add memory",
                    "Written in your words; the Orchestrator treats it as yours and never \
                     changes or removes it.",
                    add,
                ),
                setting_row(
                    "Forget everything",
                    "Removes every memory, learned or yours, and the activity history.",
                    forget,
                ),
            ],
        ))
        .into_any_element()
    }

    /// The notes input, made once with the saved notes.
    fn ensure_personality_notes(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(input) = &self.settings.memory.notes {
            return input.clone();
        }
        let saved = self.with_store(|s| brain::personality(s).1);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("e.g. Call me Sam; a little dry humour is welcome", cx);
            input.set_max_lines(1, cx);
            input.set_text(saved, cx);
            input
        });
        cx.subscribe(&input, |this, _, event, cx| match event {
            bhippi_ui::TextInputEvent::Submit(text) => {
                let text = text.clone();
                let saved = this.with_store(|s| brain::set_personality_notes(s, &text));
                this.settings.memory.notes_result = Some(saved);
                cx.notify();
            }
            bhippi_ui::TextInputEvent::Changed => {
                this.settings.memory.notes_result = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        self.settings.memory.notes = Some(input.clone());
        input
    }

    /// Settings › Voice › Personality.
    pub(super) fn render_personality_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (style, _) = self.with_store(|s| brain::personality(s));
        let notes = self.ensure_personality_notes(cx);
        let picker = choices(
            "voice-personality",
            Personality::ALL.map(|p| (p, p.label().to_string())),
            style,
            cx,
            |this, style, _| {
                if let Err(err) = this.with_store(|s| brain::set_personality(s, style)) {
                    this.error = Some(format!("Could not save: {err}").into());
                }
            },
        );
        let status = match &self.settings.memory.notes_result {
            Some(Ok(())) => "Saved. The Orchestrator uses it from its next message.".to_string(),
            Some(Err(why)) => why.clone(),
            None => "Press Enter to save. Leave it empty for none.".to_string(),
        };
        section(
            "Personality",
            [
                setting_row(
                    "Personality",
                    "How the Orchestrator comes across when it talks and writes: warm and \
                     natural, lightly witty, never gushing or overpowering. Calm is quieter, \
                     Playful a little livelier; Friendly is the default. Spoken answers are a \
                     short gist (one or two sentences); the full answer stays in the chat.",
                    picker,
                ),
                setting_block(
                    "Your notes for its personality",
                    "Optional, in your own words. They are added to how it talks, after \
                     the personality above.",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(SPACE_XS))
                        .child(wide_input(notes))
                        .child(note(status)),
                ),
            ],
        )
    }

    /// The smoke run: a few made-up memories of each kind (in the run's
    /// throwaway data folder).
    pub fn demo_memories(&mut self, cx: &mut Context<Self>) {
        let now = now_millis();
        let hour = 60 * 60 * 1000;
        let samples: [(MemoryKind, &str, MemorySource, i64); 9] = [
            (MemoryKind::Person, "Goes by Sam; likes being called by name", MemorySource::User, 0),
            (MemoryKind::Person, "Works late evenings, India time", MemorySource::Learned, 1),
            (
                MemoryKind::Preference,
                "Prefers short answers and Rust over Go",
                MemorySource::Learned,
                2,
            ),
            (
                MemoryKind::Preference,
                "Wants releases tested before anything is pushed",
                MemorySource::User,
                3,
            ),
            (
                MemoryKind::Project,
                "Atlas: a CSV importer; next up is the date column",
                MemorySource::Learned,
                4,
            ),
            (
                MemoryKind::Fact,
                "Has a weak power supply: keep builds light",
                MemorySource::Learned,
                5,
            ),
            (
                MemoryKind::Activity,
                "Mercury in Atlas (Claude Code) finished: date parsing fixed, 14 tests pass",
                MemorySource::Auto,
                2 * hour,
            ),
            (
                MemoryKind::Activity,
                "Venus in Atlas (Codex, handed off from Mercury) finished: README updated",
                MemorySource::Auto,
                30 * hour,
            ),
            (
                MemoryKind::Digest,
                "38 things happened 2026-11-20 to 2026-11-25, among them: Release v0.1.6; \
                 accounts page reworked",
                MemorySource::Auto,
                80 * hour,
            ),
        ];
        self.with_store(|s| {
            for (kind, text, source, ago) in samples {
                let _ = s.add_memory_at(kind, text, source, None, now - ago);
            }
        });
        cx.notify();
    }
}
