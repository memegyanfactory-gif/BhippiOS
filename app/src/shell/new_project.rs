//! The New project dialog (the sidebar's Add project › New project…, and the
//! palette): a name, then `<Projects folder>\<name>` is made, set up as a git
//! repository, added as a project and opened on a first chat.

use std::path::PathBuf;

use bhippi_ui::dialog::{self, ButtonKind};
use bhippi_ui::icons::Icon;
use bhippi_ui::theme::{TEXT_META, Theme};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, MouseButton, Window, div, prelude::*, px,
};

use super::Shell;

pub struct NewProjectDialog {
    input: Entity<TextInput>,
    error: Option<String>,
}

impl Shell {
    /// Where new projects are created, for this run only (not saved).
    pub fn set_projects_root(&mut self, root: PathBuf) {
        self.projects_root = root;
    }

    /// Creates `<projects root>\<name>`, makes it a git repository, adds it as
    /// a project and opens a first chat in it.
    pub fn create_project(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<PathBuf, String> {
        // A repository from the start, so parallel chats can get their own worktrees.
        let created = bhippi_core::projects::create_project_folder(&self.projects_root, name)?;
        let path = created.path;
        if !created.git {
            self.error = Some("The project was created, but git init failed.".into());
        }

        let path_text = path.to_string_lossy().to_string();
        let project = self.workspace.update(cx, |w, cx| w.add_project(&path_text, window, cx));
        let Some(project) = project else {
            return Err("The folder was created but could not be added as a project.".into());
        };
        self.new_project = None;
        self.open_project(&project.id, window, cx);
        Ok(path)
    }

    /// Opens the dialog with an empty name.
    pub(crate) fn start_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Project name", cx);
            input.set_max_lines(1, cx);
            input
        });
        cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let TextInputEvent::Submit(name) = event {
                this.submit_new_project(name, window, cx);
            }
        })
        .detach();
        input.update(cx, |input, _| input.focus(window));
        self.close_settings(cx);
        self.new_project = Some(NewProjectDialog { input, error: None });
        cx.notify();
    }

    pub fn is_new_project_open(&self) -> bool {
        self.new_project.is_some()
    }

    pub(super) fn close_new_project(&mut self, cx: &mut Context<Self>) {
        self.new_project = None;
        cx.notify();
    }

    fn submit_new_project(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if name.trim().is_empty() {
            return;
        }
        if let Err(message) = self.create_project(name, window, cx)
            && let Some(dialog) = &mut self.new_project
        {
            dialog.error = Some(message);
        }
        cx.notify();
    }

    pub(super) fn render_new_project(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.new_project.as_ref()?;
        let input = dialog.input.clone();
        let intro = format!(
            "A new folder in {}, set up as a git repository, with a first chat.",
            self.projects_root.display()
        );
        Some(
            dialog::backdrop()
                .id("new-project-backdrop")
                .occlude()
                .items_start()
                .pt(px(140.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_new_project(cx)),
                )
                .child(
                    dialog::card("new-project", 460., theme)
                        .child(dialog::icon_title(Icon::FolderPlus, "New project", theme))
                        .child(dialog::body(intro, theme))
                        .child(dialog::field(theme).child(input.clone()))
                        .children(dialog.error.clone().map(|error| {
                            div().text_size(px(TEXT_META)).text_color(theme.danger).child(error)
                        }))
                        .child(
                            dialog::buttons()
                                .child(
                                    dialog::button(
                                        "new-project-cancel",
                                        "Cancel",
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_new_project(cx)),
                                    ),
                                )
                                .child(
                                    dialog::button(
                                        "new-project-create",
                                        "Create",
                                        ButtonKind::Primary,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            let name = input.read(cx).text().to_string();
                                            this.submit_new_project(&name, window, cx);
                                        },
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
