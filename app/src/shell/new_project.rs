//! The New project dialog (the sidebar's Add project › New project…, and the
//! palette): a name, then `<Projects folder>\<name>` is made, set up as a git
//! repository, added as a project and opened on a first chat.

use std::path::PathBuf;

use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::theme::Theme;
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, MouseButton, Window, div, prelude::*,
    px, rgba,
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
        let button = |id: &'static str, label: &'static str, primary: bool| {
            let hover = if primary { theme.accent } else { theme.bg_hover };
            div()
                .id(id)
                .px_3()
                .py_1p5()
                .rounded(px(7.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(primary, |b| b.bg(theme.accent).text_color(rgba(0xffffffff)))
                .when(!primary, |b| b.border_1().border_color(theme.border))
                .hover(move |s| s.bg(hover).opacity(0.9))
                .child(label)
        };
        Some(
            div()
                .id("new-project-backdrop")
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(140.))
                .bg(rgba(0x00000052))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_new_project(cx)),
                )
                .child(
                    div()
                        .id("new-project")
                        .w(px(460.))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_5()
                        .rounded(px(12.))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.window_border)
                        .shadow_2xl()
                        .text_color(theme.text)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(icon(Icon::FolderPlus).size(px(18.)).text_color(theme.text_muted))
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("New project"),
                                ),
                        )
                        .child(div().text_size(px(13.)).text_color(theme.text_muted).child(format!(
                            "A new folder in {}, set up as a git repository, with a first chat.",
                            self.projects_root.display()
                        )))
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded(px(8.))
                                .bg(theme.bg)
                                .border_1()
                                .border_color(theme.border)
                                .text_size(px(14.))
                                .child(input.clone()),
                        )
                        .children(dialog.error.clone().map(|error| {
                            div().text_size(px(12.)).text_color(theme.danger).child(error)
                        }))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("new-project-cancel", "Cancel", false).on_click(
                                        cx.listener(|this, _, _, cx| this.close_new_project(cx)),
                                    ),
                                )
                                .child(button("new-project-create", "Create", true).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        let name = input.read(cx).text().to_string();
                                        this.submit_new_project(&name, window, cx);
                                    }),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
