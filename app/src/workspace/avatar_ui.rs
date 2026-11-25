//! Project avatars in the sidebar: the project ⋯ menu ("Change avatar…"),
//! the picker (the 50 built-in tiles, "Upload image…", "Remove"), saving a
//! user's picture cropped to a square, and the project rail (one avatar per
//! project at the sidebar's far left; a click focuses that project).

use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_protocol::Project;
use bhippi_ui::avatars::{self, Avatar};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{RADIUS, TEXT_META, Theme};
use gpui::{
    AnyElement, Context, Corner, MouseButton, SharedString, Window, anchored, deferred, div, point,
    prelude::*, px,
};

use super::Workspace;

/// Settings keys (Settings › Chats › Sidebar).
pub const RAIL_KEY: &str = "sidebar.rail";
pub const RAIL_FOCUS_KEY: &str = "sidebar.rail_focus";
/// Width of the project rail.
pub const RAIL_W: f32 = 44.;
/// Side of a saved picture, in pixels.
const PICTURE_SIDE: u32 = 256;

/// The open avatar picker.
pub struct AvatarPicker {
    project_id: String,
    busy: bool,
    error: Option<String>,
}

/// Cuts the picture at `source` to a centred square, scales it to 256 px and
/// saves it as a PNG at `target`. Runs off the UI thread.
pub fn save_picture(source: &Path, target: &Path) -> Result<(), String> {
    if !avatars::is_picture(source) {
        return Err("Pick a PNG, JPEG or WebP picture.".into());
    }
    let picture =
        image::open(source).map_err(|e| format!("Could not read {}: {e}", source.display()))?;
    let (x, y, side) = avatars::square_crop(picture.width(), picture.height());
    if side == 0 {
        return Err("The picture is empty.".into());
    }
    let square = picture.crop_imm(x, y, side, side);
    let size = PICTURE_SIDE.min(side);
    let scaled = square.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not save it: {e}"))?;
    }
    scaled
        .save_with_format(target, image::ImageFormat::Png)
        .map_err(|e| format!("Could not save it: {e}"))
}

impl Workspace {
    /// Reads the sidebar settings (the rail and its focus mode).
    pub(super) fn load_sidebar_prefs(&mut self) {
        self.rail = crate::prefs::get(&self.store, RAIL_KEY).is_none_or(|v| v != "off");
        self.rail_focus = crate::prefs::get(&self.store, RAIL_FOCUS_KEY).is_none_or(|v| v != "off");
    }

    pub fn rail_on(&self) -> bool {
        self.rail
    }

    pub fn rail_focus_on(&self) -> bool {
        self.rail_focus
    }

    pub fn set_rail(&mut self, on: bool, cx: &mut Context<Self>) {
        self.rail = on;
        let _ = crate::prefs::set(&self.store, RAIL_KEY, if on { "on" } else { "off" });
        cx.notify();
    }

    pub fn set_rail_focus(&mut self, on: bool, cx: &mut Context<Self>) {
        self.rail_focus = on;
        let _ = crate::prefs::set(&self.store, RAIL_FOCUS_KEY, if on { "on" } else { "off" });
        cx.notify();
    }

    /// Each project's avatar: the saved one, else its default.
    pub(super) fn load_avatars(&mut self) {
        let saved: std::collections::HashMap<String, String> = self
            .with_store(|store| store.project_avatars())
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.avatars = self
            .projects
            .iter()
            .map(|p| (p.id.clone(), Avatar::resolve(saved.get(&p.id).map(String::as_str), &p.path)))
            .collect();
    }

    /// The project's avatar (its default when nothing is loaded yet).
    pub fn project_avatar(&self, project_id: &str) -> Avatar {
        self.avatars.get(project_id).cloned().unwrap_or_else(|| {
            let key =
                self.projects.iter().find(|p| p.id == project_id).map_or(project_id, |p| &p.path);
            Avatar::Builtin(avatars::default_for(key))
        })
    }

    /// The dot a chat shows.
    pub fn chat_dot(&self, chat: &bhippi_protocol::Chat) -> Dot {
        Dot::of(chat.status, self.unseen.contains(&chat.id))
    }

    /// The most pressing dot among a project's chats (for the rail).
    fn project_dot(&self, project_id: &str) -> Option<Dot> {
        let rank = |dot: Dot| match dot {
            Dot::Waiting => 4,
            Dot::Working => 3,
            Dot::Failed => 2,
            Dot::Done => 1,
            Dot::Idle => 0,
        };
        self.chats
            .iter()
            .filter(|c| c.project_id == project_id)
            .map(|c| self.chat_dot(c))
            .max_by_key(|d| rank(*d))
            .filter(|d| *d != Dot::Idle)
    }

    /// Saves the project's avatar (`None`: back to its default).
    pub fn set_project_avatar(
        &mut self,
        project_id: &str,
        avatar: Option<Avatar>,
        cx: &mut Context<Self>,
    ) {
        let value = avatar.as_ref().map(Avatar::to_value);
        self.with_store(|store| store.set_project_avatar(project_id, value.as_deref()));
        self.load_avatars();
        cx.notify();
    }

    pub fn is_avatar_picker_open(&self) -> bool {
        self.avatar_picker.is_some()
    }

    pub fn close_avatar_picker(&mut self, cx: &mut Context<Self>) {
        if self.avatar_picker.as_ref().is_some_and(|p| !p.busy) {
            self.avatar_picker = None;
            cx.notify();
        }
    }

    pub fn open_avatar_picker(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.project_menu = None;
        self.avatar_picker =
            Some(AvatarPicker { project_id: project_id.to_string(), busy: false, error: None });
        cx.notify();
    }

    /// "Upload image…": asks for a picture, crops and saves it, and uses it.
    fn upload_avatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.avatar_picker.as_ref() else { return };
        let project_id = picker.project_id.clone();
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use as avatar".into()),
        });
        let data_dir = self.data_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(source) = paths.into_iter().next() else { return };
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let target = avatars::picture_path(&data_dir, &project_id, stamp);
            let _ = this.update(cx, |this, cx| {
                if let Some(picker) = this.avatar_picker.as_mut() {
                    picker.busy = true;
                    picker.error = None;
                }
                cx.notify();
            });
            let job_target = target.clone();
            let result =
                cx.background_spawn(async move { save_picture(&source, &job_target) }).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        let old = this.project_avatar(&project_id);
                        this.set_project_avatar(&project_id, Some(Avatar::File(target)), cx);
                        this.avatar_picker = None;
                        remove_old_picture(&old, &this.data_dir);
                    }
                    Err(err) => {
                        if let Some(picker) = this.avatar_picker.as_mut() {
                            picker.busy = false;
                            picker.error = Some(err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A rail click: scroll to the project, unfold it and its sub-chats,
    /// and (in focus mode) fold the other projects away.
    pub fn focus_project(&mut self, project_id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.projects.iter().position(|p| p.id == project_id) else { return };
        self.collapsed.remove(project_id);
        if self.rail_focus {
            let others: Vec<String> =
                self.projects.iter().filter(|p| p.id != project_id).map(|p| p.id.clone()).collect();
            self.collapsed.extend(others);
        }
        let now = Instant::now();
        let chats: Vec<String> = self
            .chats
            .iter()
            .filter(|c| c.project_id == project_id)
            .map(|c| c.id.clone())
            .collect();
        for chat in chats {
            if let Some(fold) = self.folds.get_mut(&chat) {
                fold.set(true, now);
            }
        }
        self.nav_scroll.scroll_to_item(ix);
        cx.notify();
    }

    /// The thin strip of project avatars at the sidebar's far left.
    pub(super) fn render_rail(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focused = self.focused_project_id();
        let mut rail = div()
            .id("project-rail")
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .w(px(RAIL_W))
            .h_full()
            .pt(px(12.))
            .pb_3()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(theme.border);
        for project in &self.projects {
            let id = project.id.clone();
            let selected = focused.as_deref() == Some(project.id.as_str());
            let avatar = self.project_avatar(&project.id);
            let badge = self.project_dot(&project.id).map(|dot| {
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .p(px(2.))
                    .rounded_full()
                    .bg(theme.bg_sidebar)
                    .child(bhippi_ui::status::dot(dot, 8., false, theme, window, cx))
            });
            let hover = theme.bg_hover;
            rail = rail.child(
                div()
                    .id(SharedString::from(format!("rail-{}", project.id)))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(super::sidebar::bhippi_ui_tooltip(project.name.clone(), theme))
                    // The selected project: a short green bar at the edge, like a branch tip.
                    .when(selected, |tile| {
                        tile.child(
                            div()
                                .absolute()
                                .left(px(-5.))
                                .top(px(9.))
                                .w(px(3.))
                                .h(px(16.))
                                .rounded_full()
                                .bg(theme.accent_green),
                        )
                    })
                    .child(avatars::avatar(&avatar, 28.))
                    .children(badge)
                    .on_click(cx.listener(move |this, _, _, cx| this.focus_project(&id, cx))),
            );
        }
        rail
    }

    /// The ⋯ menu of a project header.
    pub(super) fn render_project_menu(
        &self,
        project: &Project,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let item = |id: String, glyph: Icon, label: &'static str| {
            super::sidebar::menu_item(id, glyph, label, "", theme)
        };
        let (new_id, avatar_id, remove_id) =
            (project.id.clone(), project.id.clone(), project.id.clone());
        deferred(
            anchored().anchor(Corner::TopRight).offset(point(px(24.), px(26.))).child(
                div()
                    .id("project-menu")
                    .occlude()
                    .w(px(190.))
                    .p_1()
                    .rounded(px(8.))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .text_size(px(13.))
                    .text_color(theme.text)
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.project_menu = None;
                        cx.notify();
                    }))
                    .child(item(format!("pm-new-{}", project.id), Icon::Plus, "New chat").on_click(
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.project_menu = None;
                            this.create_chat(&new_id, super::OpenMode::Replace, window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(
                        item(format!("pm-avatar-{}", project.id), Icon::Grid, "Change avatar…")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_avatar_picker(&avatar_id, cx);
                            })),
                    )
                    .child(div().h(px(1.)).mx_2().my_1().bg(theme.border))
                    .child(
                        item(format!("pm-remove-{}", project.id), Icon::Trash, "Remove project…")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.project_menu = None;
                                this.confirm_remove = Some(remove_id.clone());
                                cx.notify();
                            })),
                    ),
            ),
        )
        .with_priority(2)
    }

    /// Opens the project's ⋯ menu (also on a right-click of its header).
    pub(super) fn toggle_project_menu(&mut self, project_id: &str, cx: &mut Context<Self>) {
        self.project_menu = if self.project_menu.as_deref() == Some(project_id) {
            None
        } else {
            Some(project_id.to_string())
        };
        cx.notify();
    }

    pub(super) fn render_avatar_picker(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use bhippi_ui::dialog::{self, ButtonKind};
        let picker = self.avatar_picker.as_ref()?;
        let project = self.projects.iter().find(|p| p.id == picker.project_id)?;
        let current = self.project_avatar(&project.id);
        let default = Avatar::Builtin(avatars::default_for(&project.path));
        let mut grid = div().flex().flex_wrap().gap(px(8.));
        for n in 1..=avatars::COUNT {
            let choice = Avatar::Builtin(n);
            let chosen = current == choice;
            let project_id = project.id.clone();
            let hover = theme.bg_hover;
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("avatar-{n}")))
                    .p(px(3.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(if chosen {
                        theme.accent_green
                    } else {
                        gpui::Rgba { a: 0., ..theme.accent_green }
                    })
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(avatars::avatar(&choice, 40.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_project_avatar(&project_id, Some(Avatar::Builtin(n)), cx);
                        this.avatar_picker = None;
                    })),
            );
        }
        let remove_id = project.id.clone();
        let has_own = matches!(current, Avatar::File(_)) || current != default;
        Some(
            dialog::backdrop()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_avatar_picker(cx)))
                .child(
                    dialog::card("avatar-picker", 560., theme)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(avatars::avatar(&current, 36.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(dialog::title(format!("Avatar for {}", project.name)))
                                        .child(
                                            div()
                                                .text_size(px(TEXT_META))
                                                .text_color(theme.text_muted)
                                                .child("Shown in the sidebar, the rail, Mission Control and the palette."),
                                        ),
                                ),
                        )
                        .child(grid)
                        .children(picker.error.clone().map(|e| {
                            div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    dialog::button(
                                        "avatar-upload",
                                        if picker.busy { "Saving…" } else { "Upload image…" },
                                        ButtonKind::Secondary,
                                        theme,
                                    )
                                    .child(icon(Icon::FolderPlus).size(px(14.)).text_color(theme.text_muted))
                                    .on_click(cx.listener(|this, _, window, cx| this.upload_avatar(window, cx))),
                                )
                                .when(has_own, |row| {
                                    row.child(
                                        dialog::button("avatar-remove", "Remove", ButtonKind::Secondary, theme)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let old = this.project_avatar(&remove_id);
                                                this.set_project_avatar(&remove_id, None, cx);
                                                remove_old_picture(&old, &this.data_dir);
                                                this.avatar_picker = None;
                                            })),
                                    )
                                })
                                .child(div().flex_1())
                                .child(
                                    dialog::button("avatar-done", "Done", ButtonKind::Primary, theme)
                                        .on_click(cx.listener(|this, _, _, cx| this.close_avatar_picker(cx))),
                                ),
                        )
                        .rounded(px(RADIUS)),
                )
                .into_any_element(),
        )
    }

    /// The smoke run: the picker open for the first project.
    pub fn demo_avatar_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(project) = self.projects.first().map(|p| p.id.clone()) {
            self.open_avatar_picker(&project, cx);
        }
    }
}

/// Deletes a replaced picture Bhippi saved (never a file elsewhere).
fn remove_old_picture(old: &Avatar, data_dir: &Path) {
    if let Avatar::File(path) = old
        && path.starts_with(data_dir.join("avatars"))
    {
        let _ = std::fs::remove_file::<&PathBuf>(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_cropped_square_and_saved_as_png() {
        let dir = std::env::temp_dir().join(format!("bhippi-avatar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.png");
        let mut wide = image::RgbaImage::new(300, 100);
        for (x, _, px) in wide.enumerate_pixels_mut() {
            *px =
                if x < 100 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) };
        }
        wide.save(&source).unwrap();
        let target = avatars::picture_path(&dir, "p1", 7);
        save_picture(&source, &target).unwrap();
        let saved = image::open(&target).unwrap().to_rgba8();
        assert_eq!(saved.dimensions(), (100, 100), "small pictures are not upscaled");
        // The centre third (blue) was kept, the red left third cut away.
        assert_eq!(saved.get_pixel(5, 50)[2], 255);
        assert_eq!(saved.get_pixel(5, 50)[0], 0);

        assert!(save_picture(&dir.join("x.gif"), &target).unwrap_err().contains("PNG"));
        assert!(save_picture(&dir.join("missing.png"), &target).is_err());
        remove_old_picture(&Avatar::File(target.clone()), &dir);
        assert!(!target.exists(), "a replaced picture of ours is deleted");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
