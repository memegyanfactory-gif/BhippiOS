//! The UI/HUD runtime (engine plan G2.12): a `ui/*.ui.json` file
//! ([`UiFile`]) laid out on the screen, drawn on top of the game and
//! clicked.
//!
//! G2 has anchored widgets (the tier table's first column): each widget
//! sits at one of nine anchors on its parent, or stretches over it, moved
//! by `offset` and sized by `size` (0 on an axis = fit the content). Flex
//! and grid layout come in G3. Text is measured through [`TextMeasure`]
//! so the layout needs no fonts; the player and the renderer measure with
//! the real font ([`crate::text::TextEngine`]), so fitted sizes match the
//! drawn text.
//!
//! Scripts change widgets by id (`engine.ui.setText` / `setVisible`, which
//! reach [`Hud::set_text`], [`Hud::set_visible`]); a click on a button
//! gives its `on_click` (`file#function`), which the player calls.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::files::kinds::{Anchor, UiFile, UiKind, UiNode};

/// A HUD widget's text set from a script: put it on any entity
/// (`engine.set(id, "ui-text", { widget: "score", text: "Score: 3" })`);
/// the player shows it on the HUD after the step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UiText {
    /// The widget's id in `ui/hud.ui.json`.
    pub widget: String,
    pub text: String,
    /// Hide the widget (and what is inside it) when false.
    pub visible: bool,
}

impl Default for UiText {
    fn default() -> Self {
        Self { widget: String::new(), text: String::new(), visible: true }
    }
}

impl crate::world::SceneComponent for UiText {}

pub fn register(registry: &mut crate::world::Registry) {
    registry.register::<UiText>("ui-text");
}

/// Measures text in points: (width, height) for `text` at `font_size`.
pub trait TextMeasure {
    fn measure(&self, text: &str, font_size: f32) -> [f32; 2];
    /// The same in a font of the project; without fonts, as if in the plain one.
    fn measure_in(&self, _face: Face, text: &str, font_size: f32) -> [f32; 2] {
        self.measure(text, font_size)
    }
}

/// Which font a text is in: one of the project's or, without, the plain one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face<'a> {
    pub font: Option<&'a str>,
    pub weight: u16,
}

pub const PLAIN_WEIGHT: u16 = 400;

impl Face<'_> {
    pub const PLAIN: Face<'static> = Face { font: None, weight: PLAIN_WEIGHT };
}

/// A stand-in measure without fonts: 0.55 em per character, 1.25 em lines.
pub struct RoughMeasure;

impl TextMeasure for RoughMeasure {
    fn measure(&self, text: &str, font_size: f32) -> [f32; 2] {
        let lines: Vec<&str> = text.split('\n').collect();
        let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        [widest as f32 * font_size * 0.55, lines.len() as f32 * font_size * 1.25]
    }
}

pub const DEFAULT_FONT_SIZE: f32 = 16.0;
/// Space inside a button around its text.
pub const BUTTON_PADDING: [f32; 2] = [16.0, 8.0];

/// One widget placed on the screen, in draw order (parents first).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub id: String,
    pub kind: UiKind,
    /// x, y, width, height in points from the screen's top-left.
    pub rect: [f32; 4],
    pub text: Option<String>,
    pub image: Option<String>,
    pub font_size: f32,
    #[serde(default)]
    pub font: Option<String>,
    pub font_weight: u16,
    pub color: [f32; 4],
    pub on_click: Option<String>,
    /// The pointer is over it (buttons show a hover state).
    pub hovered: bool,
    /// Held down (buttons show a pressed state).
    pub pressed: bool,
}

impl Placed {
    pub fn face(&self) -> Face<'_> {
        Face { font: self.font.as_deref(), weight: self.font_weight }
    }
}

/// A loaded HUD and what scripts changed on it.
pub struct Hud {
    file: UiFile,
    texts: HashMap<String, String>,
    hidden: HashMap<String, bool>,
    pointer: Option<[f32; 2]>,
    down: Option<String>,
}

fn content_size(node: &UiNode, text: Option<&str>, measure: &dyn TextMeasure) -> [f32; 2] {
    let fs = node.font_size.unwrap_or(DEFAULT_FONT_SIZE);
    let weight = node.font_weight.unwrap_or(PLAIN_WEIGHT);
    let face = Face { font: node.font.as_deref(), weight };
    match (node.kind, text) {
        (UiKind::Text, Some(t)) => measure.measure_in(face, t, fs),
        (UiKind::Button, Some(t)) => {
            let [w, h] = measure.measure_in(face, t, fs);
            [w + 2.0 * BUTTON_PADDING[0], h + 2.0 * BUTTON_PADDING[1]]
        }
        (UiKind::Button, None) => [2.0 * BUTTON_PADDING[0], 2.0 * BUTTON_PADDING[1]],
        _ => [0.0, 0.0],
    }
}

/// Where a box of `size` goes in `parent` for `anchor` and `offset`.
pub fn place(anchor: Anchor, offset: [f32; 2], size: [f32; 2], parent: [f32; 4]) -> [f32; 4] {
    let [px, py, pw, ph] = parent;
    if anchor == Anchor::Stretch {
        // Offset and size act as margins: left/top and right/bottom.
        let (l, t) = (offset[0], offset[1]);
        let (r, b) = (size[0], size[1]);
        return [px + l, py + t, (pw - l - r).max(0.0), (ph - t - b).max(0.0)];
    }
    let (fx, fy) = match anchor {
        Anchor::TopLeft => (0.0, 0.0),
        Anchor::Top => (0.5, 0.0),
        Anchor::TopRight => (1.0, 0.0),
        Anchor::Left => (0.0, 0.5),
        Anchor::Center | Anchor::Stretch => (0.5, 0.5),
        Anchor::Right => (1.0, 0.5),
        Anchor::BottomLeft => (0.0, 1.0),
        Anchor::Bottom => (0.5, 1.0),
        Anchor::BottomRight => (1.0, 1.0),
    };
    // The anchor point on the parent meets the same point on the widget;
    // offsets point inward from right and bottom edges.
    let x = px + pw * fx - size[0] * fx + if fx == 1.0 { -offset[0] } else { offset[0] };
    let y = py + ph * fy - size[1] * fy + if fy == 1.0 { -offset[1] } else { offset[1] };
    [x, y, size[0], size[1]]
}

/// The offset and size that keep a widget at `rect` when its anchor becomes
/// `anchor`. A size of 0 (fit the content) stays 0, except for Stretch.
pub fn reanchor(
    anchor: Anchor,
    rect: [f32; 4],
    size: [f32; 2],
    parent: [f32; 4],
) -> ([f32; 2], [f32; 2]) {
    if anchor == Anchor::Stretch {
        let right = parent[0] + parent[2] - rect[0] - rect[2];
        let bottom = parent[1] + parent[3] - rect[1] - rect[3];
        return ([rect[0] - parent[0], rect[1] - parent[1]], [right, bottom]);
    }
    let at = place(anchor, [0.0; 2], [rect[2], rect[3]], parent);
    let (dx, dy) = inward(anchor);
    ([(rect[0] - at[0]) * dx, (rect[1] - at[1]) * dy], size)
}

/// Which way a positive offset moves a widget: 1 to the right and down, -1
/// to the left and up (from right and bottom edges offsets point inward).
pub fn inward(anchor: Anchor) -> (f32, f32) {
    let right = matches!(anchor, Anchor::TopRight | Anchor::Right | Anchor::BottomRight);
    let bottom = matches!(anchor, Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight);
    (if right { -1.0 } else { 1.0 }, if bottom { -1.0 } else { 1.0 })
}

fn inside(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

impl Hud {
    pub fn new(file: UiFile) -> Self {
        Self { file, texts: HashMap::new(), hidden: HashMap::new(), pointer: None, down: None }
    }

    pub fn file(&self) -> &UiFile {
        &self.file
    }

    /// Another version of the file (the editor changed it). What scripts
    /// set stays, except the text of `edited`, which shows as written.
    pub fn set_file(&mut self, file: UiFile, edited: Option<&str>) -> UiFile {
        if let Some(id) = edited {
            self.texts.remove(id);
        }
        std::mem::replace(&mut self.file, file)
    }

    pub fn node(&self, id: &str) -> Option<&UiNode> {
        Self::find(&self.file.root, id)
    }

    /// The widget `id` sits in, or `None` for the root.
    pub fn parent_of(&self, id: &str) -> Option<&UiNode> {
        fn walk<'a>(n: &'a UiNode, id: &str) -> Option<&'a UiNode> {
            if n.children.iter().any(|c| c.id == id) {
                return Some(n);
            }
            n.children.iter().find_map(|c| walk(c, id))
        }
        walk(&self.file.root, id)
    }

    /// The topmost widget at `at` one can see: containers without a colour
    /// let the click through.
    pub fn pick(placed: &[Placed], at: [f32; 2]) -> Option<&Placed> {
        placed.iter().rev().find(|p| {
            inside(p.rect, at)
                && !(p.kind == UiKind::Panel && p.color[3] <= 0.0)
                && !(p.kind == UiKind::Text && p.text.as_deref().unwrap_or("").is_empty())
        })
    }

    fn find<'a>(node: &'a UiNode, id: &str) -> Option<&'a UiNode> {
        if node.id == id {
            return Some(node);
        }
        node.children.iter().find_map(|c| Self::find(c, id))
    }

    /// Every widget as (id, text now), for `engine.ui`.
    pub fn widgets(&self) -> Vec<(String, String)> {
        self.ids()
            .into_iter()
            .map(|id| {
                let text = self
                    .texts
                    .get(&id)
                    .cloned()
                    .or_else(|| Self::find(&self.file.root, &id).and_then(|n| n.text.clone()))
                    .unwrap_or_default();
                (id, text)
            })
            .collect()
    }

    /// Every widget id, for did-you-mean.
    pub fn ids(&self) -> Vec<String> {
        fn walk(n: &UiNode, out: &mut Vec<String>) {
            out.push(n.id.clone());
            n.children.iter().for_each(|c| walk(c, out));
        }
        let mut out = Vec::new();
        walk(&self.file.root, &mut out);
        out
    }

    fn known(&self, id: &str) -> Result<(), String> {
        if Self::find(&self.file.root, id).is_some() {
            return Ok(());
        }
        let ids = self.ids();
        let near = crate::world::did_you_mean(id, ids.iter().map(String::as_str));
        Err(match near.first() {
            Some(n) => format!("no widget \"{id}\" in the HUD; did you mean \"{n}\"?"),
            None => format!("no widget \"{id}\" in the HUD; widgets: {}", ids.join(", ")),
        })
    }

    /// Changes a widget's text (scores, timers, messages).
    pub fn set_text(&mut self, id: &str, text: &str) -> Result<(), String> {
        self.known(id)?;
        self.texts.insert(id.to_string(), text.to_string());
        Ok(())
    }

    /// Shows or hides a widget and everything inside it.
    pub fn set_visible(&mut self, id: &str, visible: bool) -> Result<(), String> {
        self.known(id)?;
        self.hidden.insert(id.to_string(), !visible);
        Ok(())
    }

    /// Lays out every visible widget on a screen of `size` points.
    pub fn layout(&self, size: [f32; 2], measure: &dyn TextMeasure) -> Vec<Placed> {
        let mut out = Vec::new();
        let scale = self.scale(size);
        self.walk(&self.file.root, [0.0, 0.0, size[0] / scale, size[1] / scale], measure, &mut out);
        if scale != 1.0 {
            for p in &mut out {
                p.rect = p.rect.map(|v| v * scale);
                p.font_size *= scale;
            }
        }
        out
    }

    /// Pixels to a point of the file on a screen of `size`.
    pub fn scale(&self, size: [f32; 2]) -> f32 {
        let Some([w, h]) = self.file.screen.filter(|s| s[0] >= 1.0 && s[1] >= 1.0) else {
            return 1.0;
        };
        (size[0] / w).min(size[1] / h).max(0.01)
    }

    fn walk(
        &self,
        node: &UiNode,
        parent: [f32; 4],
        measure: &dyn TextMeasure,
        out: &mut Vec<Placed>,
    ) {
        if self.hidden.get(&node.id).copied().unwrap_or(false) {
            return;
        }
        let text = self.texts.get(&node.id).cloned().or_else(|| node.text.clone());
        let fit = content_size(node, text.as_deref(), measure);
        let size = [
            if node.size[0] > 0.0 { node.size[0] } else { fit[0] },
            if node.size[1] > 0.0 { node.size[1] } else { fit[1] },
        ];
        let size = if node.anchor == Anchor::Stretch { node.size } else { size };
        let rect = place(node.anchor, node.offset, size, parent);
        let hovered = node.kind == UiKind::Button && self.pointer.is_some_and(|p| inside(rect, p));
        let default_color = match node.kind {
            UiKind::Panel => [0.0, 0.0, 0.0, 0.0],
            UiKind::Button => [0.2, 0.2, 0.22, 0.9],
            _ => [1.0, 1.0, 1.0, 1.0],
        };
        out.push(Placed {
            id: node.id.clone(),
            kind: node.kind,
            rect,
            text,
            image: node.image.clone(),
            font_size: node.font_size.unwrap_or(DEFAULT_FONT_SIZE),
            font: node.font.clone(),
            font_weight: node.font_weight.unwrap_or(PLAIN_WEIGHT),
            color: node.color.unwrap_or(default_color),
            on_click: node.on_click.clone(),
            hovered,
            pressed: hovered && self.down.as_deref() == Some(node.id.as_str()),
        });
        for c in &node.children {
            self.walk(c, rect, measure, out);
        }
    }

    /// The pointer moved (points from the top-left), or left (`None`).
    pub fn pointer_moved(&mut self, at: Option<[f32; 2]>) {
        self.pointer = at;
    }

    /// The topmost button under `at`.
    fn button_at(&self, at: [f32; 2], size: [f32; 2], measure: &dyn TextMeasure) -> Option<Placed> {
        self.layout(size, measure)
            .into_iter()
            .rev()
            .find(|p| p.kind == UiKind::Button && inside(p.rect, at))
    }

    /// Pointer pressed: true when it landed on a button (the game should
    /// not also see this click).
    pub fn pointer_down(
        &mut self,
        at: [f32; 2],
        size: [f32; 2],
        measure: &dyn TextMeasure,
    ) -> bool {
        self.pointer = Some(at);
        self.down = self.button_at(at, size, measure).map(|p| p.id);
        self.down.is_some()
    }

    /// Pointer released: a button's `on_click` when it was pressed and
    /// released on the same button.
    pub fn pointer_up(
        &mut self,
        at: [f32; 2],
        size: [f32; 2],
        measure: &dyn TextMeasure,
    ) -> Option<String> {
        let down = self.down.take()?;
        let hit = self.button_at(at, size, measure)?;
        (hit.id == down).then_some(hit.on_click).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hud() -> Hud {
        let file: UiFile = serde_json::from_str(
            r#"{ "version": 1, "root": { "id": "root", "kind": "panel", "anchor": "stretch", "children": [
                { "id": "score", "kind": "text", "anchor": "top-left", "offset": [16, 12], "text": "Score: 0", "font_size": 20 },
                { "id": "health", "kind": "panel", "anchor": "bottom-right", "offset": [10, 10], "size": [200, 20], "children": [
                    { "id": "health-fill", "kind": "panel", "anchor": "stretch", "offset": [2, 2], "size": [2, 2] } ] },
                { "id": "pause", "kind": "button", "anchor": "top-right", "offset": [12, 12], "size": [80, 32],
                  "text": "Pause", "on_click": "scripts/menu.ts#pause" },
                { "id": "title", "kind": "text", "anchor": "center", "text": "Ready?" } ] } }"#,
        )
        .unwrap();
        Hud::new(file)
    }

    fn rect(placed: &[Placed], id: &str) -> [f32; 4] {
        placed.iter().find(|p| p.id == id).unwrap().rect
    }

    #[test]
    fn a_new_anchor_keeps_the_place() {
        let h = hud();
        let placed = h.layout([800.0, 600.0], &RoughMeasure);
        let parent = [0.0, 0.0, 800.0, 600.0];
        for anchor in [
            Anchor::TopLeft,
            Anchor::Top,
            Anchor::TopRight,
            Anchor::Left,
            Anchor::Center,
            Anchor::Right,
            Anchor::BottomLeft,
            Anchor::Bottom,
            Anchor::BottomRight,
            Anchor::Stretch,
        ] {
            let was = rect(&placed, "pause");
            let (offset, size) = reanchor(anchor, was, [was[2], was[3]], parent);
            assert_eq!(place(anchor, offset, size, parent), was, "{anchor:?}");
        }
        // The topmost visible widget, not the clear panel over everything.
        assert_eq!(Hud::pick(&placed, [750.0, 20.0]).unwrap().id, "pause");
        assert!(Hud::pick(&placed, [400.0, 500.0]).is_none());
        assert_eq!(h.parent_of("health-fill").unwrap().id, "health");
    }

    #[test]
    fn widgets_sit_at_their_anchors() {
        let h = hud();
        let p = h.layout([800.0, 600.0], &RoughMeasure);
        assert_eq!(rect(&p, "root"), [0.0, 0.0, 800.0, 600.0]);
        assert_eq!(&rect(&p, "score")[..2], &[16.0, 12.0]);
        assert_eq!(rect(&p, "health"), [590.0, 570.0, 200.0, 20.0], "bottom-right, offsets inward");
        assert_eq!(rect(&p, "health-fill"), [592.0, 572.0, 196.0, 16.0], "stretch with margins");
        assert_eq!(rect(&p, "pause"), [708.0, 12.0, 80.0, 32.0]);
        let t = rect(&p, "title");
        assert!(
            (t[0] + t[2] / 2.0 - 400.0).abs() < 1e-3 && (t[1] + t[3] / 2.0 - 300.0).abs() < 1e-3,
            "centred"
        );
    }

    /// The player sends what it would draw to whoever draws it.
    #[test]
    fn a_laid_out_hud_travels_as_a_line() {
        use crate::control::{Command, Event, Query, to_line};
        let sent = Event::Picture {
            hud: hud().layout([800.0, 600.0], &RoughMeasure),
            particles: vec![crate::particles::Sprite {
                position: [0.1, 2.0, -3.5],
                size: 0.25,
                color: [1.0, 0.5, 0.0, 0.8],
                additive: true,
            }],
        };
        assert_eq!(serde_json::from_str::<Event>(&to_line(&sent)).unwrap(), sent);
        let asked = Command::Query { what: Query::Picture { width: 800, height: 600 } };
        assert_eq!(serde_json::from_str::<Command>(&to_line(&asked)).unwrap(), asked);
    }

    #[test]
    fn layout_follows_the_screen_size() {
        let h = hud();
        let p = h.layout([1920.0, 1080.0], &RoughMeasure);
        assert_eq!(rect(&p, "health"), [1710.0, 1050.0, 200.0, 20.0]);
    }

    /// A HUD made for a large screen keeps its look in a small window, and
    /// buttons answer where they are seen.
    #[test]
    fn a_hud_made_for_a_screen_fits_every_window() {
        let mut file = hud().file().clone();
        file.screen = Some([1600.0, 1200.0]);
        let mut h = Hud::new(file);
        let size = [800.0, 600.0];
        let p = h.layout(size, &RoughMeasure);
        assert_eq!(rect(&p, "health"), [695.0, 585.0, 100.0, 10.0]);
        assert_eq!(p.iter().find(|w| w.id == "score").unwrap().font_size, 10.0);
        assert!(h.pointer_down([770.0, 14.0], size, &RoughMeasure), "landed on Pause");
        assert_eq!(rect(&h.layout([3200.0, 1200.0], &RoughMeasure), "health")[0], 2990.0);
    }

    #[test]
    fn scripts_change_text_and_visibility_by_id() {
        let mut h = hud();
        h.set_text("score", "Score: 120").unwrap();
        let p = h.layout([800.0, 600.0], &RoughMeasure);
        assert_eq!(p.iter().find(|w| w.id == "score").unwrap().text.as_deref(), Some("Score: 120"));
        h.set_visible("health", false).unwrap();
        let p = h.layout([800.0, 600.0], &RoughMeasure);
        assert!(!p.iter().any(|w| w.id == "health" || w.id == "health-fill"), "children hide too");
        let err = h.set_text("scroe", "x").unwrap_err();
        assert!(err.contains("did you mean \"score\""), "{err}");
    }

    #[test]
    fn a_click_on_a_button_gives_its_handler() {
        let mut h = hud();
        let size = [800.0, 600.0];
        assert!(h.pointer_down([740.0, 20.0], size, &RoughMeasure), "landed on Pause");
        let p = h.layout(size, &RoughMeasure);
        let pause = p.iter().find(|w| w.id == "pause").unwrap();
        assert!(pause.hovered && pause.pressed);
        assert_eq!(
            h.pointer_up([745.0, 25.0], size, &RoughMeasure).as_deref(),
            Some("scripts/menu.ts#pause")
        );
        // Pressed on the button, released elsewhere: no click.
        h.pointer_down([740.0, 20.0], size, &RoughMeasure);
        assert_eq!(h.pointer_up([10.0, 500.0], size, &RoughMeasure), None);
        // Clicks off any button pass through to the game.
        assert!(!h.pointer_down([400.0, 500.0], size, &RoughMeasure));
    }

    #[test]
    fn text_and_buttons_fit_their_content() {
        let file: UiFile = serde_json::from_str(
            r#"{ "version": 1, "root": { "id": "root", "kind": "panel", "anchor": "stretch", "children": [
                { "id": "go", "kind": "button", "anchor": "top-left", "text": "Go" } ] } }"#,
        )
        .unwrap();
        let p = Hud::new(file).layout([800.0, 600.0], &RoughMeasure);
        let go = rect(&p, "go");
        let [w, h] = RoughMeasure.measure("Go", DEFAULT_FONT_SIZE);
        assert_eq!(&go[2..], &[w + 32.0, h + 16.0]);
    }
}
