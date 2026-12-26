//! Project icons in the sidebar: the project ⋯ menu ("Change icon…"), the
//! icon picker opened by clicking a project's icon, shown beside whichever
//! icon is on screen (the panel's header card, the labelled row or the rail
//! tile) ("Icon for <project>":
//! the 50 pixel icons in a scrolling 7-wide grid, "Upload image", and "More icons" for
//! the 50 vector tiles), saving a user's picture cropped to a square, and
//! focusing one project.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_protocol::Project;
use bhippi_ui::avatars::{self, Avatar};
use bhippi_ui::icons::Icon;
use bhippi_ui::kit;
use bhippi_ui::status::Dot;
use bhippi_ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM, TEXT_META, TEXT_UI, TILE, Theme};
use gpui::{
    AnyElement, Context, Corner, FontWeight, SharedString, Window, anchored, div, point,
    prelude::*, px,
};

use super::Workspace;
use super::sidebar_collapsed::MENU_REOPEN_GUARD;

/// Side of a saved picture, in pixels.
const PICTURE_SIDE: u32 = 256;
/// Tiles per row in the picker.
const PICKER_COLUMNS: usize = 7;
/// Side of the drawing inside a picker tile (the pixel icons' 16 px grid
/// twice over, so they stay crisp).
const PICKER_ART: f32 = 32.;
/// Gap between the picker's tiles.
const PICKER_GAP: f32 = SPACE_SM;
/// The picker's width: seven tiles, their gaps, its padding and hairline.
const PICKER_W: f32 =
    PICKER_COLUMNS as f32 * TILE + (PICKER_COLUMNS - 1) as f32 * PICKER_GAP + 2. * SPACE_LG + 2.;

/// Where a project's popovers (its ⋯ menu and the icon picker) show: next
/// to whichever of its icons is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopAt {
    /// Under the project panel's header card.
    Header,
    /// Under the project's row in the labelled sidebar.
    Row,
    /// Beside the project's tile in the icon rail.
    Rail,
    /// In the header of the project's tree beside the bar (`bar.rs`).
    Tree,
}

/// Where a popover shows when the sidebar is in this state: the panel's
/// header card when the panel is shown, else the labelled row, else the rail.
pub(super) const fn pop_at(full: bool, panel_shown: bool) -> PopAt {
    match (full, panel_shown) {
        (true, true) => PopAt::Header,
        (true, false) => PopAt::Row,
        (false, _) => PopAt::Rail,
    }
}

/// The open icon picker.
pub struct AvatarPicker {
    pub(super) project_id: String,
    /// The icon it was opened from.
    pub(super) at: PopAt,
    busy: bool,
    error: Option<String>,
    /// Showing the 50 vector tiles ("More icons") instead of the pixel icons.
    more: bool,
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
            Avatar::default_for(key)
        })
    }

    /// The dot a chat shows.
    pub fn chat_dot(&self, chat: &bhippi_protocol::Chat) -> Dot {
        let dot = Dot::of(chat.status, self.unseen.contains(&chat.id));
        // Its turn ended but its background tasks still run, or the next
        // quality pass follows: working.
        if matches!(dot, Dot::Idle | Dot::Done)
            && (self.background_working.contains(&chat.id)
                || self.passes_working.contains(&chat.id))
        {
            return Dot::Working;
        }
        dot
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
            self.avatar_picker_closed_at = Some(std::time::Instant::now());
            cx.notify();
        }
    }

    /// Where the project's ⋯ menu and the icon picker show right now.
    pub(super) fn popover_at(&self, cx: &gpui::App) -> PopAt {
        let full = self.sidebar_mode.panel_shown();
        pop_at(full, full && !self.multi_inline(cx))
    }

    /// Where `project_id`'s popovers show: in its tree when that is open
    /// beside the bar, else where [`Self::popover_at`] says.
    pub(super) fn popover_for(&self, project_id: &str, cx: &gpui::App) -> PopAt {
        if self.tree_project_id().as_deref() == Some(project_id) {
            PopAt::Tree
        } else {
            self.popover_at(cx)
        }
    }

    /// Opens the picker beside the project's icon that is on screen
    /// (showing the project in the panel first).
    pub fn open_avatar_picker(&mut self, project_id: &str, cx: &mut Context<Self>) {
        let at = self.popover_for(project_id, cx);
        self.open_avatar_picker_at(project_id, at, cx);
    }

    /// Opens the picker beside the icon at `at`.
    pub(super) fn open_avatar_picker_at(
        &mut self,
        project_id: &str,
        at: PopAt,
        cx: &mut Context<Self>,
    ) {
        self.project_menu = None;
        // Shown in the panel without changing the sidebar's state (the
        // picker opens beside the icon that was clicked).
        self.show_in_panel(project_id, cx);
        self.avatar_picker = Some(AvatarPicker {
            project_id: project_id.to_string(),
            at,
            busy: false,
            error: None,
            more: false,
        });
        cx.notify();
    }

    /// A project's icon tile (header card or labelled row): opens the
    /// picker beside it, or closes it (a click right after a click outside
    /// closed it leaves it closed).
    pub(super) fn toggle_avatar_picker(
        &mut self,
        project_id: &str,
        at: PopAt,
        cx: &mut Context<Self>,
    ) {
        let just_closed =
            self.avatar_picker_closed_at.is_some_and(|t| t.elapsed() < MENU_REOPEN_GUARD);
        if self.avatar_picker.is_some() {
            self.close_avatar_picker(cx);
        } else if !just_closed {
            self.open_avatar_picker_at(project_id, at, cx);
        }
    }

    /// The picker is open for `project_id` beside the icon at `at`.
    pub(super) fn avatar_picker_shown(&self, project_id: &str, at: PopAt) -> bool {
        self.avatar_picker.as_ref().is_some_and(|p| p.project_id == project_id && p.at == at)
    }

    /// The ⋯ menu is open for `project_id` and shows at `at` now.
    pub(super) fn project_menu_shown(&self, project_id: &str, at: PopAt, cx: &gpui::App) -> bool {
        self.project_menu.as_deref() == Some(project_id) && self.popover_for(project_id, cx) == at
    }

    /// "Upload image…": asks for a picture, crops and saves it, and uses it.
    fn upload_avatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.avatar_picker.as_ref() else { return };
        let project_id = picker.project_id.clone();
        let picked = bhippi_ui::outside::prompt_for_paths(
            cx,
            gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Use as icon".into()),
            },
        );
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

    /// Shows one project: in the project panel with its sub-chats unfolded,
    /// its row scrolled into view.
    pub fn focus_project(&mut self, project_id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.projects.iter().position(|p| p.id == project_id) else { return };
        self.select_project(project_id, cx);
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
        self.rail_scroll.scroll_to_item(ix);
        cx.notify();
    }

    /// The ⋯ menu of a project header.
    pub(super) fn render_project_menu(
        &self,
        project: &Project,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let item = |id: String, glyph: Icon, label: &'static str| {
            bhippi_ui::kit::menu_row(id, Some(glyph), label, None, false, theme)
        };
        let (new_id, avatar_id, remove_id) =
            (project.id.clone(), project.id.clone(), project.id.clone());
        // "Work in feature/x (D:\Projects\X-feature)": the user's own worktrees.
        let worktrees = self.user_worktree_menu_rows(&project.id, theme, cx);
        let width = if worktrees.is_empty() { 190. } else { 340. };
        bhippi_ui::layer(
            anchored().anchor(Corner::TopRight).offset(point(px(24.), px(26.))).child(
                kit::popover("project-menu", theme)
                    .w(px(width))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.project_menu = None;
                        cx.notify();
                    }))
                    .child(item(format!("pm-new-{}", project.id), Icon::Plus, "New chat").on_click(
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.project_menu = None;
                            this.create_chat(&new_id, this.click_mode(false), window, cx);
                            cx.notify();
                        }),
                    ))
                    .children(worktrees)
                    .child(
                        item(format!("pm-avatar-{}", project.id), Icon::Grid, "Change icon…")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_avatar_picker(&avatar_id, cx);
                            })),
                    )
                    .child(kit::menu_separator(theme))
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
        if self.project_menu.is_some() {
            self.refresh_user_worktrees(project_id, cx);
        }
        cx.notify();
    }

    /// The picker `top` pixels under the top of its parent (which must be
    /// `relative()`): the header card, a sidebar row's tile or a rail tile.
    pub(super) fn render_icon_picker(
        &self,
        project: &Project,
        top: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(picker) = self.avatar_picker.as_ref() else {
            return div().into_any_element();
        };
        let current = self.project_avatar(&project.id);
        let default = Avatar::default_for(&project.path);
        let choices: Vec<Avatar> = if picker.more {
            (1..=avatars::COUNT).map(Avatar::Builtin).collect()
        } else {
            (1..=7)
                .chain(avatars::PORTRAITS)
                .chain(8..=avatars::PIXEL_COUNT)
                .map(Avatar::Pixel)
                .collect()
        };
        let mut grid = div().flex().flex_wrap().gap(px(PICKER_GAP));
        for choice in choices {
            let chosen = current == choice;
            let project_id = project.id.clone();
            let art = match &choice {
                Avatar::Pixel(n) => {
                    gpui::img(avatars::pixel_source(*n)).size(px(PICKER_ART)).into_any_element()
                }
                other => avatars::avatar(other, PICKER_ART),
            };
            let hint = match &choice {
                Avatar::Pixel(n) if avatars::PORTRAITS.contains(n) => [
                    "Luna", "Ember", "Reef", "Sora", "Sol", "Echo", "Frost", "Clover", "Maple",
                    "Indigo", "Bloom", "Tide", "Hazel", "Dusk",
                ][usize::from(*n - 101)]
                .to_owned(),
                Avatar::Pixel(n) => format!("Pixel {n}"),
                _ => format!("Vector {}", choice.to_value().trim_start_matches("builtin:")),
            };
            let id = SharedString::from(format!("icon-{}", choice.to_value()));
            grid = grid.child(
                kit::option_tile(id, chosen, theme)
                    .tooltip(kit::tooltip(hint))
                    .p(px((TILE - PICKER_ART) / 2. - 2.))
                    .child(art)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let old = this.project_avatar(&project_id);
                        this.set_project_avatar(&project_id, Some(choice.clone()), cx);
                        remove_old_picture(&old, &this.data_dir);
                        this.avatar_picker = None;
                    })),
            );
        }
        // Each collection scrolls independently with five rows visible.
        let rows_shown = 5.;
        let grid = div()
            .id("icon-grid")
            .max_h(px(rows_shown * TILE + (rows_shown - 1.) * PICKER_GAP))
            .overflow_y_scroll()
            .child(grid);
        let busy = picker.busy;
        let more = picker.more;
        let remove_id = project.id.clone();
        let has_own = current != default;
        let body = kit::popover("icon-picker", theme)
            .w(px(PICKER_W))
            .p(px(SPACE_LG))
            .gap(px(SPACE_MD))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_avatar_picker(cx)))
            .child(
                div()
                    .text_size(px(TEXT_UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .truncate()
                    .child(format!("Icon for {}", project.name)),
            )
            .child(kit::segmented(
                "icon-collection",
                ["Pixel art (64)", "Vector (50)"].map(kit::Segment::label),
                usize::from(more),
                theme,
                cx.listener(|this, index: &usize, _, cx| {
                    if let Some(picker) = this.avatar_picker.as_mut() {
                        picker.more = *index == 1;
                    }
                    cx.notify();
                }),
            ))
            .child(grid)
            .children(
                picker
                    .error
                    .clone()
                    .map(|e| div().text_size(px(TEXT_META)).text_color(theme.danger).child(e)),
            )
            .child(
                kit::outline_button(
                    "icon-upload",
                    Some(Icon::Upload),
                    if busy { "Saving…" } else { "Upload image" },
                    theme,
                )
                .w_full()
                .on_click(cx.listener(|this, _, window, cx| this.upload_avatar(window, cx))),
            )
            .when(has_own, |body| {
                body.child(
                    kit::menu_row(
                        "icon-reset",
                        Some(Icon::Refresh),
                        "Use default",
                        None,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let old = this.project_avatar(&remove_id);
                        this.set_project_avatar(&remove_id, None, cx);
                        remove_old_picture(&old, &this.data_dir);
                        this.avatar_picker = None;
                    })),
                )
            });
        div()
            .absolute()
            .top(px(top))
            .left_0()
            .child(
                bhippi_ui::layer(anchored().snap_to_window_with_margin(px(SPACE_MD)).child(body))
                    .with_priority(3),
            )
            .into_any_element()
    }

    /// The smoke run: the picker open for the first project, on the pixel
    /// icons or (`more`) the vector tiles.
    pub fn demo_avatar_picker(&mut self, more: bool, cx: &mut Context<Self>) {
        if let Some(project) = self.projects.first().map(|p| p.id.clone()) {
            self.open_avatar_picker(&project, cx);
            if let Some(picker) = self.avatar_picker.as_mut() {
                picker.more = more;
            }
        }
    }
}

impl Workspace {
    /// The smoke run: the picker opened by clicking the first project's icon
    /// in the labelled sidebar.
    pub fn demo_avatar_picker_at_row(&mut self, cx: &mut Context<Self>) {
        if let Some(project) = self.projects.first().map(|p| p.id.clone()) {
            self.open_avatar_picker_at(&project, PopAt::Row, cx);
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
    fn popovers_show_beside_the_icon_on_screen() {
        // Full sidebar with the project panel: the panel's header card.
        assert_eq!(pop_at(true, true), PopAt::Header);
        // Full sidebar without the panel (Multi-chat inline): the row.
        assert_eq!(pop_at(true, false), PopAt::Row);
        // The icon rail: its tile, never the hidden panel.
        assert_eq!(pop_at(false, false), PopAt::Rail);
        assert_eq!(pop_at(false, true), PopAt::Rail);
    }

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
