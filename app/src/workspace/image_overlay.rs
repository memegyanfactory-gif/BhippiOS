//! The full-screen image viewer over the app window (Claude's image
//! viewer): opened by a thumbnail in any chat pane, or from the
//! Orchestrator bubble (which shows it here, in the main window).

use std::path::PathBuf;

use bhippi_ui::file_cards::{FileAction, FileCard};
use bhippi_ui::image_viewer::{ImageViewer, ImageViewerEvent};
use bhippi_ui::images::ChatImage;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _, IntoElement as _,
    Window,
};

use super::Workspace;

/// The open viewer and the focus to give back when it closes.
#[derive(Default)]
pub struct ImageOverlay {
    viewer: Option<Entity<ImageViewer>>,
    restore: Option<FocusHandle>,
}

impl Workspace {
    /// Opens the viewer on `images` at `index`, over everything.
    pub fn open_images(
        &mut self,
        images: Vec<ChatImage>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewer = cx.new(|cx| ImageViewer::new(images, index, cx));
        cx.subscribe_in(
            &viewer,
            window,
            |this, _, event: &ImageViewerEvent, window, cx| match event {
                ImageViewerEvent::Close => this.close_images(window, cx),
                ImageViewerEvent::OpenInSideView(path) => {
                    let path = path.clone();
                    this.close_images(window, cx);
                    this.open_image_in_side_view(path, cx);
                }
            },
        )
        .detach();
        if self.image_overlay.viewer.is_none() {
            self.image_overlay.restore = window.focused(cx);
        }
        window.focus(&viewer.focus_handle(cx));
        self.image_overlay.viewer = Some(viewer);
        cx.notify();
    }

    /// The full-screen image viewer is open (the browser's page, a window
    /// of its own over the app, steps aside while it is).
    pub fn is_image_viewer_open(&self) -> bool {
        self.image_overlay.viewer.is_some()
    }

    pub fn close_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.image_overlay.viewer.take().is_some() {
            if let Some(focus) = self.image_overlay.restore.take() {
                window.focus(&focus);
            }
            cx.notify();
        }
    }

    /// The viewer's image in the side view.
    fn open_image_in_side_view(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let card = FileCard {
            path: path.to_string_lossy().into_owned(),
            action: FileAction::Edited,
            counts: None,
            lines: Vec::new(),
            proposed: false,
        };
        self.open_file_view(card, path.parent().map(PathBuf::from), cx);
    }

    /// The viewer (it paints over the whole window from here).
    pub(super) fn render_image_viewer(&self) -> Option<AnyElement> {
        self.image_overlay.viewer.clone().map(|v| v.into_any_element())
    }

    /// Smoke: a demo folder of made-up pictures, a finished turn that read,
    /// made and screenshotted them, and (with `viewer`) the viewer open on
    /// the third image.
    pub fn demo_images(
        &mut self,
        chat_id: &str,
        viewer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dir = self.data_dir.join("smoke-images");
        if let Err(err) = bhippi_ui::ChatView::write_demo_images(&dir) {
            eprintln!("smoke: could not write the demo images: {err}");
        }
        self.cwds.insert(chat_id.to_string(), dir.clone());
        let Some(view) = self.chat_view(chat_id).cloned() else { return };
        view.update(cx, |v, cx| v.demo_images(&dir, window, cx));
        if viewer {
            let images = view.read(cx).chat_images();
            self.open_images(images, 2, window, cx);
        }
        cx.notify();
    }
}
