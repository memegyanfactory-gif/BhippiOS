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

    /// Smoke: the node editor (engine plan G3.31) on the ground recipe in
    /// the Files pane: `nodes-graph` (the whole graph), `nodes-node` (a
    /// node chosen and looked at), `nodes-close` (actual size),
    /// `nodes-add` (the list of nodes), `nodes-terrain`, `nodes-damaged`
    /// (a file that is not a graph).
    pub fn demo_nodes(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        use bhippi_graph::recipes::{TerrainSource, ground, terrain};
        let what = show.trim_start_matches("nodes-");
        // `nodes-…-window`: the Files pane in its own window, for room.
        let (what, window_too) = match what.strip_suffix("-window") {
            Some(w) => (w, true),
            None => (what, false),
        };
        let path = self.data_dir.join("smoke-nodes").join(format!("{what}.graph.json"));
        let g = match what {
            "terrain" => terrain(TerrainSource::Noise { seed: 1 }),
            _ => ground(),
        };
        let _ = bhippi_graph::file::save(&path, &g);
        if what == "damaged" {
            let _ = std::fs::write(&path, g.to_json().replacen("displace", "displase", 1));
        }
        self.smoke_open_in_editor(&path.to_string_lossy(), window, cx);
        if let Some(ShownModel { view: ShownView::Graph(view), .. }) = &self.browser.model {
            view.update(cx, |v, cx| v.demo(what, window, cx));
        }
        if window_too {
            self.pop_out(super::PaneTab::Files, cx);
        }
    }

    /// Smoke: the Draw editor (engine plan G3.21) in the Files pane on the
    /// examples of the drawing docs: `draw-sprite` (layers, frames, a clip),
    /// `draw-tiles` (a ground beside its own copies), `draw-ground` (the 16
    /// tiles), `draw-shape` (a vector picture), `draw-damaged`.
    pub fn demo_draw(&mut self, show: &str, window: &mut Window, cx: &mut Context<Self>) {
        let what = show.trim_start_matches("draw-");
        let (what, window_too) = match what.strip_suffix("-window") {
            Some(w) => (w, true),
            None => (what, false),
        };
        let path = self.data_dir.join("smoke-draw").join(format!("{what}.draw.txt"));
        let docs = bhippi_game::docs::topic("drawing");
        let example = |name: &str| {
            let start = format!("```{name}\n");
            let text = docs.split(&start).nth(1).and_then(|t| t.split("```").next());
            text.unwrap_or_default().to_string()
        };
        let text = match what {
            "shape" => example("icon"),
            "ground" => example("ground"),
            "tiles" => {
                let ground = example("ground").replace("size=[64, 64]", "size=[16, 16]");
                ground.split("layer_add").next().unwrap_or_default().to_string()
            }
            "damaged" => example("sprite").replacen("rect", "rekt", 1),
            _ => example("sprite"),
        };
        let _ = std::fs::create_dir_all(self.data_dir.join("smoke-draw"));
        let _ = std::fs::write(&path, text);
        self.smoke_open_in_editor(&path.to_string_lossy(), window, cx);
        if let Some(ShownModel { view: ShownView::Drawing(view), .. }) = &self.browser.model {
            view.update(cx, |v, cx| v.demo(what, cx));
        }
        if window_too {
            self.pop_out(super::PaneTab::Files, cx);
        }
    }
}
