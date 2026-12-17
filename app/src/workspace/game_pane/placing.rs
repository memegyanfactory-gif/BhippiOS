//! Drag to place (engine plan G4.7): models, pictures and prefabs from the
//! Library and the Files pane. The player says where the thing would stand
//! under the pointer (one question at a time, the newest waits), the marker
//! shows it, and the drop puts it exactly there.
use super::*;
use crate::workspace::game_library::{Imported, LibraryDrag};
use bhippi_game::library::ItemKind;
use gpui::{DragMoveEvent, Point};

/// A project file on its way from the Files pane.
#[derive(Clone)]
pub(in crate::workspace) struct FileDrag {
    /// The folder the Files pane shows.
    pub root: PathBuf,
    /// Relative to it, with `/`.
    pub path: String,
}

impl Render for FileDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let name = self.path.rsplit('/').next().unwrap_or_default().to_string();
        drag_card(icon(glyph_of(&self.path)).size(px(14.)).text_color(theme.accent), name, &theme)
    }
}

/// What follows the pointer while something is dragged.
pub(in crate::workspace) fn drag_card(
    picture: impl IntoElement,
    name: String,
    theme: &Theme,
) -> gpui::Div {
    card(theme)
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .px(px(SPACE_SM))
        .py(px(SPACE_XS))
        .text_size(px(TEXT_META))
        .text_color(theme.text)
        .child(picture)
        .child(name)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Model,
    Picture,
    Prefab,
}

fn kind_of(path: &str) -> Option<Kind> {
    let lower = path.to_lowercase();
    let ext = lower.rsplit_once('.')?.1;
    if path.starts_with("prefabs/") && lower.ends_with(".prefab.json") {
        Some(Kind::Prefab)
    } else if ["png", "jpg", "jpeg", "webp"].contains(&ext) {
        Some(Kind::Picture)
    } else if bhippi_engine::inspect::is_model(ext) {
        Some(Kind::Model)
    } else {
        None
    }
}

fn glyph_of(path: &str) -> Icon {
    match kind_of(path) {
        Some(Kind::Model) => Icon::Cube,
        Some(Kind::Picture) => Icon::FileImage,
        Some(Kind::Prefab) => Icon::Tiles,
        None => Icon::File,
    }
}

/// Whether a file of the Files pane can be dragged into a scene.
pub(in crate::workspace) fn can_place(path: &str) -> bool {
    kind_of(path).is_some()
}

#[derive(Clone)]
enum What {
    Library(String),
    File(String),
}

pub(super) struct Placing {
    what: What,
    /// Under the pointer, in picture pixels.
    pixel: [u32; 2],
    /// Where it would stand, and where that shows on the picture (0 to 1).
    position: Option<[f32; 3]>,
    at: [f32; 2],
    waiting: bool,
    /// The pointer moved on since the last question.
    moved: bool,
    dropped: bool,
    /// Why it cannot be put here.
    refused: Option<&'static str>,
}

impl Placing {
    pub(super) fn is_dropped(&self) -> bool {
        self.dropped
    }
}

/// Why the thing cannot stand in this scene, if so.
fn refusal(kind: Option<Kind>, flat: bool) -> Option<&'static str> {
    match (kind, flat) {
        (None, _) => Some("This kind of file cannot stand in a scene"),
        (Some(Kind::Model), true) => Some("A 2D scene takes pictures and prefabs"),
        (Some(Kind::Picture), false) => Some("A 3D scene takes models and prefabs"),
        _ => None,
    }
}

impl GamePane {
    fn place_refusal(&self, kind: Option<Kind>) -> Option<&'static str> {
        if self.run != Run::Stopped {
            return Some("Stop the game to place things");
        }
        if self.scene.state.scope.is_some() {
            return Some("Save or cancel the prefab first");
        }
        refusal(kind, self.scene.flat)
    }

    pub(super) fn library_dragged(
        &mut self,
        e: &DragMoveEvent<LibraryDrag>,
        cx: &mut Context<Self>,
    ) {
        let drag = e.drag(cx).clone();
        let kind = match drag.kind {
            ItemKind::Model => Some(Kind::Model),
            ItemKind::Texture | ItemKind::Sprite => Some(Kind::Picture),
            _ => None,
        };
        self.dragged(e.event.position, What::Library(drag.id), kind, None, cx);
    }

    pub(super) fn file_dragged(&mut self, e: &DragMoveEvent<FileDrag>, cx: &mut Context<Self>) {
        let drag = e.drag(cx).clone();
        let elsewhere = self.game_root() != Some(drag.root.as_path());
        let outside = !drag.path.starts_with("assets/") && !drag.path.starts_with("prefabs/");
        let why = if elsewhere {
            Some("This file is in another project")
        } else if outside {
            Some("Only files in assets and prefabs can stand in a scene")
        } else {
            None
        };
        let kind = kind_of(&drag.path);
        self.dragged(e.event.position, What::File(drag.path), kind, why, cx);
    }

    fn dragged(
        &mut self,
        at: Point<Pixels>,
        what: What,
        kind: Option<Kind>,
        why: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let covered = self.side.is_some()
            && !self.bench()
            && self.panel.get().is_some_and(|b| b.contains(&at));
        let Some(([x, y], (_, w, h))) = self.viewport().zip(self.displayed).and_then(|(v, d)| {
            let (x, y) = Self::to_frame(v, at, Some((d.1, d.2))).filter(|_| !covered)?;
            Some(([x as u32, y as u32], d))
        }) else {
            self.end_placing(cx);
            return;
        };
        let pixel = [x.min(w - 1), y.min(h - 1)];
        let refused = why.or_else(|| self.place_refusal(kind));
        let pointer = [x as f32 / w as f32, y as f32 / h as f32];
        match self.placing.as_mut() {
            Some(p) if p.dropped => return,
            Some(p) => {
                if p.pixel == pixel && p.refused == refused {
                    return;
                }
                (p.pixel, p.refused, p.moved) = (pixel, refused, true);
                if refused.is_some() {
                    p.at = pointer;
                }
            }
            None => {
                self.tools.error = None;
                self.placing = Some(Placing {
                    what,
                    pixel,
                    position: None,
                    at: pointer,
                    waiting: false,
                    moved: true,
                    dropped: false,
                    refused,
                });
            }
        }
        self.ask_place(cx);
        cx.notify();
    }

    fn ask_place(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.placing.as_mut() else { return };
        if p.refused.is_none() && p.moved && !p.waiting {
            (p.moved, p.waiting) = (false, true);
            let pixel = Some(p.pixel);
            self.send(Command::PlacePreview { pixel }, cx);
        }
    }

    pub(super) fn place_came(
        &mut self,
        position: Option<[f32; 3]>,
        at: [f32; 2],
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.placing.as_mut() else { return };
        if p.refused.is_some() {
            return;
        }
        (p.position, p.at, p.waiting) = (position, at, false);
        if p.moved {
            self.ask_place(cx);
        } else if p.dropped {
            self.put_down(cx);
        }
        cx.notify();
    }

    pub(super) fn end_placing(&mut self, cx: &mut Context<Self>) {
        if self.placing.take().is_some() {
            self.send(Command::PlacePreview { pixel: None }, cx);
        }
    }

    /// The drop: at once when the place under the pointer is known.
    pub(super) fn dropped(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.placing.as_mut() else { return };
        if let Some(why) = p.refused {
            self.tools.error = Some(format!("{why}."));
            self.end_placing(cx);
            return;
        }
        p.dropped = true;
        if !p.waiting && !p.moved {
            self.put_down(cx);
        }
    }

    fn put_down(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.placing else { return };
        let Some(position) = p.position else {
            self.tools.error = Some("Nothing to stand on here. Drop it on the ground.".into());
            self.end_placing(cx);
            return;
        };
        match p.what.clone() {
            What::File(file) => self.place_file(file, position, Vec::new(), cx),
            What::Library(id) => match &self.library {
                // The marker stays until the files are in the project.
                Some(panel) => panel.update(cx, |panel, cx| panel.import(id, cx)),
                None => self.end_placing(cx),
            },
        }
    }

    fn place_file(
        &mut self,
        file: String,
        position: [f32; 3],
        written: Vec<(String, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        self.placing = None;
        self.send(Command::ScenePlace { file, position, written }, cx);
    }

    /// A library item's files are in the project (or could not be).
    pub(super) fn imported(&mut self, e: &Imported, cx: &mut Context<Self>) {
        let position = self.placing.as_ref().filter(|p| p.dropped).and_then(|p| p.position);
        match (&e.files, position) {
            (Ok((file, written)), Some(position)) if self.game_root() == Some(&e.root) => {
                self.place_file(file.clone(), position, written.clone(), cx)
            }
            (Ok(_), _) => {}
            (Err(why), _) => {
                self.tools.error = Some(why.clone());
                self.end_placing(cx);
            }
        }
    }

    // ------------------------------------------------------------ looks

    /// Where the dragged thing would stand.
    pub(super) fn marker(&self, theme: &Theme) -> Option<gpui::Div> {
        let p = self.placing.as_ref()?;
        let ([ox, oy], scale) = self.picture_frame()?;
        let (_, w, h) = self.displayed?;
        let x = ox + p.at[0] * w as f32 / scale;
        let y = oy + p.at[1] * h as f32 / scale;
        let nowhere = p.position.is_none() && !p.waiting;
        let why = p.refused.or(nowhere.then_some("Nothing to stand on here"));
        let color = if why.is_some() { theme.danger } else { theme.accent };
        let mut note = card(theme)
            .absolute()
            .left(px(x + 18.))
            .top(px(y + 14.))
            .flex()
            .items_center()
            .gap(px(SPACE_MD))
            .px(px(SPACE_SM))
            .py(px(SPACE_XS))
            .text_size(px(TEXT_META));
        if let Some(why) = why {
            note = note
                .child(icon(Icon::AlertTriangle).size(px(13.)).text_color(theme.danger))
                .child(div().text_color(theme.text).child(why));
        } else if let Some(at) = p.position {
            for (name, n) in
                ["X", "Y", "Z"].into_iter().zip(at).take(if self.scene.flat { 2 } else { 3 })
            {
                note = note.child(
                    div()
                        .flex()
                        .gap(px(SPACE_XS))
                        .child(div().text_color(theme.text_muted).child(name))
                        .child(div().text_color(theme.text).child(format!("{n:.2}"))),
                );
            }
        }
        let ring = |size: f32| {
            div()
                .absolute()
                .left(px(x - size / 2.))
                .top(px(y - size / 2.))
                .size(px(size))
                .rounded_full()
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(ring(22.).border_2().border_color(color))
                .child(ring(6.).bg(color))
                .when(why.is_some() || p.position.is_some(), |d| d.child(note)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scenes_take_what_they_can_draw() {
        assert!(kind_of("assets/models/oak.GLB") == Some(Kind::Model));
        assert!(kind_of("assets/images/coin.png") == Some(Kind::Picture));
        assert!(kind_of("prefabs/lamp.prefab.json") == Some(Kind::Prefab));
        assert!(!can_place("docs/lamp.prefab.json") && !can_place("README") && !can_place("a.ts"));
        assert!(refusal(Some(Kind::Model), false).is_none());
        assert!(refusal(Some(Kind::Model), true).is_some());
        assert!(refusal(Some(Kind::Picture), true).is_none());
        assert!(refusal(Some(Kind::Picture), false).is_some());
        assert!(refusal(Some(Kind::Prefab), true).is_none() && refusal(None, true).is_some());
    }
}
