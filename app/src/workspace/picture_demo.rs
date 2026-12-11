//! Smoke: the picture viewer's states (UI fixes U14.6), on sample pictures
//! made in code (`bhippi_formats::picture::samples`) in a folder of the
//! run's own: `picture-png`, `picture-zoom` (zoomed in, sharp pixels),
//! `picture-alpha` (the alpha channel), `picture-gif` (an animation paused
//! on a frame), `picture-exr` (HDR with exposure −2), `picture-exr-layers`
//! (the layer list open), `picture-dds` (a cube map on face −X, mip 1),
//! `picture-svg`, `picture-damaged`, `picture-unsupported` and
//! `picture-side` (a picture in the side view).

use gpui::{Context, Window};

use super::Workspace;
use super::files::{ShownModel, ShownView};
use super::image_view::SmokeSetup;
use bhippi_formats::picture::{Channel, Look, Selection, ToneMap};

impl Workspace {
    pub fn demo_pictures(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.data_dir.join("smoke-pictures");
        let _ = std::fs::create_dir_all(&dir);
        for (name, bytes) in bhippi_formats::picture::samples::all() {
            let _ = std::fs::write(dir.join(name), bytes);
        }
        let none = SmokeSetup::default();
        let (file, setup) = match show {
            "picture-zoom" => ("sunset.png", SmokeSetup { zoom: Some(6.0), ..none }),
            "picture-alpha" => (
                "sunset.png",
                SmokeSetup {
                    look: Some(Look {
                        channel: Channel::Alpha,
                        tone: ToneMap::Clamp,
                        ..Look::default()
                    }),
                    ..none
                },
            ),
            "picture-gif" => ("spinner.gif", SmokeSetup { frame: Some(3), ..none }),
            "picture-exr" => (
                "studio.exr",
                SmokeSetup { look: Some(Look { exposure: -2.0, ..Look::default() }), ..none },
            ),
            "picture-exr-layers" => ("studio.exr", SmokeSetup { parts_menu: true, ..none }),
            "picture-dds" => (
                "skybox.dds",
                SmokeSetup {
                    sel: Some(Selection { face: 1, mip: 1, ..Default::default() }),
                    ..none
                },
            ),
            "picture-svg" => ("badge.svg", none),
            "picture-damaged" => ("broken.png", none),
            "picture-unsupported" => ("odd.dds", none),
            _ => ("sunset.png", none),
        };
        let path = dir.join(file);
        if show == "picture-side" {
            let card = bhippi_ui::file_cards::FileCard {
                path: path.to_string_lossy().into_owned(),
                action: bhippi_ui::file_cards::FileAction::Created,
                counts: None,
                lines: Vec::new(),
                proposed: false,
            };
            self.open_file_view(card, Some(dir), cx);
            return;
        }
        self.smoke_open_in_editor(&path.to_string_lossy(), window, cx);
        if let Some(ShownModel { view: ShownView::Picture(view), .. }) = &self.browser.model {
            view.update(cx, |v, cx| v.smoke_setup(setup, cx));
        }
    }
}
