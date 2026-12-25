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
use crate::mobile::Starter;

pub struct NewProjectDialog {
    input: Entity<TextInput>,
    error: Option<String>,
    /// A starter app to fill the folder with, or none for an empty project.
    starter: Option<Starter>,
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

    /// Try a sample (the start screen): `bhippi-sample` (or `-2`, `-3` …)
    /// in the Projects folder with a small web page and a README of things
    /// to ask an agent, set up with git, added and opened on a first chat.
    pub(crate) fn try_sample(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = sample_name(&self.projects_root)
            .ok_or_else(|| "Every sample name is taken in the Projects folder.".to_string())
            .and_then(|name| {
                let created =
                    bhippi_core::projects::create_project_folder(&self.projects_root, &name)?;
                write_sample(&created.path)?;
                Ok(created.path)
            });
        let path = match result {
            Ok(path) => path,
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
                return;
            }
        };
        let path_text = path.to_string_lossy().to_string();
        let project = self.workspace.update(cx, |w, cx| w.add_project(&path_text, window, cx));
        match project {
            Some(project) => self.open_project(&project.id, window, cx),
            None => self.error = Some("The sample was made but could not be added.".into()),
        }
        cx.notify();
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
        self.new_project = Some(NewProjectDialog { input, error: None, starter: None });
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
            if let Some(dialog) = &mut self.new_project {
                dialog.error = Some("Give the project a name first.".into());
            }
            cx.notify();
            return;
        }
        let starter = self.new_project.as_ref().and_then(|dialog| dialog.starter);
        match self.create_project(name, window, cx) {
            Err(message) => {
                if let Some(dialog) = &mut self.new_project {
                    dialog.error = Some(message);
                }
            }
            // A mobile app: fill the folder, and open the phone beside it.
            Ok(path) => {
                if let Some(starter) = starter {
                    if let Err(why) = crate::mobile::shared(&self.store).scaffold(starter, &path) {
                        self.error = Some(why.into());
                    }
                    self.workspace.update(cx, |w, cx| {
                        w.show_panel(crate::workspace::PaneTab::Mobile, window, cx);
                    });
                }
            }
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
                        .child({
                            let chosen = dialog.starter;
                            let choice =
                                |id: &'static str,
                                 label: &'static str,
                                 hint: &'static str,
                                 starter: Option<Starter>| {
                                    bhippi_ui::kit::option_tile(id, chosen == starter, theme)
                                        .flex_1()
                                        .min_w_0()
                                        .p(px(10.))
                                        .items_start()
                                        .justify_start()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(div().text_color(theme.text).child(label))
                                                .child(
                                                    div()
                                                        .text_size(px(TEXT_META))
                                                        .text_color(theme.text_muted)
                                                        .child(hint),
                                                ),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(dialog) = &mut this.new_project {
                                                dialog.starter = starter;
                                            }
                                            cx.notify();
                                        }))
                                };
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(choice(
                                    "new-project-empty",
                                    "Empty",
                                    "Just the folder",
                                    None,
                                ))
                                .child(choice(
                                    "new-project-expo",
                                    "Mobile app",
                                    "Expo: Android and iPhone",
                                    Some(Starter::Expo),
                                ))
                                .child(choice(
                                    "new-project-web",
                                    "Web app",
                                    "Opens on the phone, nothing to install",
                                    Some(Starter::Web),
                                ))
                        })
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

/// The sample's files: a page, its style and a README with ideas.
pub const SAMPLE_FILES: [(&str, &str); 3] = [
    (
        "README.md",
        "# Bhippi sample\n\nA tiny web page to try your agents on. Ask in the chat, for example:\n\n\
         - Make the page say hello in three languages.\n\
         - Add a dark mode switch.\n\
         - Turn the list into a small to-do app that remembers its items.\n\n\
         Open `index.html` in the Browser panel to see the changes.\n",
    ),
    (
        "index.html",
        "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  \
         <title>Hello from Bhippi</title>\n  <link rel=\"stylesheet\" href=\"style.css\">\n\
         </head>\n<body>\n  <main>\n    <h1>Hello from Bhippi</h1>\n    \
         <p>Ask an agent to change this page.</p>\n    <ul>\n      <li>One</li>\n      \
         <li>Two</li>\n      <li>Three</li>\n    </ul>\n  </main>\n</body>\n</html>\n",
    ),
    (
        "style.css",
        "body {\n  margin: 0;\n  font-family: system-ui, sans-serif;\n  background: #f6f7f8;\n  \
         color: #1d2125;\n}\n\nmain {\n  max-width: 40rem;\n  margin: 4rem auto;\n  \
         padding: 0 1.5rem;\n}\n",
    ),
];

/// The first free sample folder name in `root`.
pub fn sample_name(root: &std::path::Path) -> Option<String> {
    (1..100)
        .map(|n| if n == 1 { "bhippi-sample".to_string() } else { format!("bhippi-sample-{n}") })
        .find(|name| !root.join(name).exists())
}

/// Writes the sample's files into `dir`.
pub fn write_sample(dir: &std::path::Path) -> Result<(), String> {
    for (name, text) in SAMPLE_FILES {
        std::fs::write(dir.join(name), text).map_err(|e| format!("Could not write {name}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    #[test]
    fn the_sample_gets_a_free_name_and_its_files() {
        let root = std::env::temp_dir().join(format!("bhippi-sample-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(sample_name(&root).as_deref(), Some("bhippi-sample"));
        std::fs::create_dir(root.join("bhippi-sample")).unwrap();
        assert_eq!(sample_name(&root).as_deref(), Some("bhippi-sample-2"));
        let dir = root.join("bhippi-sample");
        write_sample(&dir).unwrap();
        for (name, _) in SAMPLE_FILES {
            assert!(dir.join(name).is_file(), "{name}");
        }
        let page = std::fs::read_to_string(dir.join("index.html")).unwrap();
        assert!(page.contains("href=\"style.css\""));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
