//! The dock: a light glass shelf at the bottom of the screen with Home,
//! Mission Control, Chats, Projects, Terminal, Browser, Settings, a divider
//! and one icon per project. Icons magnify under the pointer like the Mac
//! dock, bounce when they open something and show a name bubble on hover.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bhippi_protocol::ChatStatus;
use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, MouseMoveEvent, ObjectFit, SharedString,
    StyledImage, Window, div, hsla, img, point, prelude::*, px, rgba,
};

use super::art;
use super::motion::{BOUNCE_SECS, approach, bounce_height};
use super::{Shell, WindowMotion};
use crate::workspace::PaneTab;

/// Icon side at rest.
pub const ICON: f32 = 52.;
/// Space between icons.
pub const GAP: f32 = 5.;
/// Shelf padding around the icons.
pub const PAD: f32 = 5.;
/// The divider's slot (a 1 px line with room either side).
pub const DIVIDER: f32 = 9.;
/// Largest magnification, right under the pointer.
pub const MAX_SCALE: f32 = 1.6;
/// Distance from the pointer at which magnification fades to nothing.
pub const RANGE: f32 = 3. * ICON;
/// Shelf distance from the bottom edge of the screen.
pub const BOTTOM: f32 = 12.;
/// Shelf height.
pub const SHELF: f32 = ICON + 2. * PAD;
/// How high the first bounce goes, as a share of the icon.
const BOUNCE_LIFT: f32 = 0.5;
/// Height of the area that tracks the pointer (shelf plus magnified icons and the label).
const BAND: f32 = BOTTOM + SHELF + ICON * (MAX_SCALE - 1.) + 48.;

/// Saturated mid-tone tile colours for project folders, picked from the name.
const TILES: [u32; 8] =
    [0x4f8ff0, 0x2fb39a, 0xf08a4b, 0xa274e0, 0xe5607a, 0x3fa7d6, 0x8fb24a, 0xe0a83a];

// ---------------------------------------------------------------------------
// Magnification maths (pure)
// ---------------------------------------------------------------------------

/// Scale for one icon at `distance` px (horizontally) from the pointer: a
/// cosine bell that is `MAX_SCALE` under the pointer and 1 at `RANGE`.
pub fn magnification(distance: f32) -> f32 {
    let d = distance.abs();
    if d >= RANGE {
        return 1.;
    }
    let bell = ((PI * d / RANGE).cos() + 1.) / 2.;
    1. + (MAX_SCALE - 1.) * bell
}

/// Left edge of each slot at rest, from the start of the first one.
pub fn rest_lefts(widths: &[f32]) -> Vec<f32> {
    let mut x = 0.;
    widths
        .iter()
        .map(|w| {
            let left = x;
            x += w + GAP;
            left
        })
        .collect()
}

/// Total width of the slots at rest (without the shelf padding).
pub fn rest_width(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32
}

/// The scale each slot wants for a pointer at `pointer` (same coordinates
/// as [`rest_lefts`]), or 1 everywhere when the pointer is away. Slots that
/// do not magnify (the divider) stay at 1.
pub fn target_scales(widths: &[f32], magnifies: &[bool], pointer: Option<f32>) -> Vec<f32> {
    let lefts = rest_lefts(widths);
    widths
        .iter()
        .zip(&lefts)
        .zip(magnifies)
        .map(|((w, left), grows)| match pointer {
            Some(p) if *grows => magnification(p - (left + w / 2.)),
            _ => 1.,
        })
        .collect()
}

/// Where the slots sit once magnified.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Left edge of each slot, in the same coordinates as [`rest_lefts`].
    pub lefts: Vec<f32>,
    /// Width (and height) of each slot.
    pub widths: Vec<f32>,
    /// Left and right edges of the row of slots.
    pub start: f32,
    pub end: f32,
}

/// Lays the slots out at their current scales so that the point under the
/// pointer (`anchor`) stays put: neighbours make room on both sides and the
/// shelf grows around the pointer, as on the Mac.
pub fn layout(widths: &[f32], scales: &[f32], anchor: f32) -> Layout {
    let grown: Vec<f32> = widths.iter().zip(scales).map(|(w, s)| w * s).collect();
    let rest = rest_lefts(widths);
    let moved = rest_lefts(&grown);
    // The slot the anchor falls in (each slot owns half the gap either side)
    // and how far across it; the same spot in the grown row goes under it.
    let mut shift = 0.;
    if let Some(i) = (0..widths.len()).find(|&i| anchor < rest[i] + widths[i] + GAP / 2.) {
        let span = widths[i] + GAP;
        let f = ((anchor - (rest[i] - GAP / 2.)) / span).clamp(0., 1.);
        let at = moved[i] - GAP / 2. + f * (grown[i] + GAP);
        shift = (rest[i] - GAP / 2. + f * span) - at;
    } else if let (Some(last), Some(&w)) = (rest.last(), widths.last()) {
        // Past the end: the row grows leftwards from its right edge.
        let end = last + w;
        shift = end - (moved.last().copied().unwrap_or(0.) + grown.last().copied().unwrap_or(0.));
    }
    let lefts: Vec<f32> = moved.iter().map(|x| x + shift).collect();
    let start = lefts.first().copied().unwrap_or(0.);
    let end = lefts.last().zip(grown.last()).map(|(x, w)| x + w).unwrap_or(0.);
    Layout { lefts, widths: grown, start, end }
}

/// Which slot is under `x`, counting half the gap either side as its own.
pub fn slot_at(layout: &Layout, x: f32) -> Option<usize> {
    layout
        .lefts
        .iter()
        .zip(&layout.widths)
        .position(|(left, w)| x >= left - GAP / 2. && x < left + w + GAP / 2.)
}

// ---------------------------------------------------------------------------
// Project icons
// ---------------------------------------------------------------------------

/// The project's own icon file, if it has one: `icon.png`, `logo.svg`/`.png`
/// or `favicon.ico`/`.png`, at the root or in `public/`, `assets/`, `static/`.
pub fn project_icon_file(root: &Path) -> Option<PathBuf> {
    const NAMES: [&str; 5] = ["icon.png", "logo.svg", "logo.png", "favicon.png", "favicon.ico"];
    const DIRS: [&str; 4] = ["", "public", "assets", "static"];
    DIRS.iter()
        .flat_map(|dir| NAMES.iter().map(move |name| root.join(dir).join(name)))
        .find(|path| path.is_file())
}

/// A stable tile colour for a project name.
pub fn tile_colour(name: &str) -> u32 {
    let hash = name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    TILES[hash as usize % TILES.len()]
}

/// The project's initial, upper-cased.
pub fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

fn mix(colour: u32, other: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((colour >> shift) & 0xff) as f32;
        let b = ((other >> shift) & 0xff) as f32;
        (a + (b - a) * t).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The shared tile (squircle, 1 px dark edge, light top rim, top sheen and
/// drop shadow) around `glyph`, on the same 128-unit grid as the dock art.
fn tile_svg(top: u32, bottom: u32, glyph: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs><linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#{top:06x}"/><stop offset="1" stop-color="#{bottom:06x}"/></linearGradient><linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.32"/><stop offset="0.48" stop-color="#fff" stop-opacity="0"/></linearGradient><linearGradient id="edge" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.55"/><stop offset="0.35" stop-color="#fff" stop-opacity="0"/></linearGradient><filter id="drop" x="-25%" y="-25%" width="150%" height="160%"><feDropShadow dx="0" dy="2.5" stdDeviation="2.6" flood-color="#000" flood-opacity="0.32"/></filter><filter id="g" x="-25%" y="-25%" width="150%" height="150%"><feDropShadow dx="0" dy="1.6" stdDeviation="1.6" flood-color="#000" flood-opacity="0.22"/></filter></defs><g filter="url(#drop)"><rect x="9" y="7" width="110" height="110" rx="25" fill="url(#t)"/></g><rect x="9" y="7" width="110" height="110" rx="25" fill="url(#sheen)"/><rect x="9.5" y="7.5" width="109" height="109" rx="24.5" fill="none" stroke="#000" stroke-opacity="0.16"/><rect x="10.5" y="8.5" width="107" height="107" rx="23.5" fill="none" stroke="url(#edge)" stroke-width="1.2"/><g filter="url(#g)">{glyph}</g></svg>"##
    )
}

/// A folder-style squircle in `colour`; the initial is set over it in white.
pub fn folder_tile_svg(colour: u32) -> String {
    let top = mix(colour, 0xffffff, 0.38);
    let back = mix(colour, 0x000000, 0.12);
    let front = mix(colour, 0xffffff, 0.22);
    let glyph = format!(
        r##"<path d="M27 44 Q27 38 33 38 H53 Q56 38 58 40 L62 44 H95 Q101 44 101 50 V88 Q101 94 95 94 H33 Q27 94 27 88 Z" fill="#{back:06x}" stroke="#fff" stroke-opacity="0.55" stroke-width="2"/><rect x="27" y="52" width="74" height="42" rx="6" fill="#{front:06x}"/><rect x="27" y="52" width="74" height="4" rx="2" fill="#ffffff" opacity="0.5"/>"##
    );
    tile_svg(top, colour, &glyph)
}

/// The launcher's tile: a blue squircle with a 3×3 grid of white squares.
pub fn launcher_tile_svg() -> String {
    let mut glyph = String::new();
    for row in 0..3 {
        for col in 0..3 {
            let (x, y) = (35 + col * 22, 33 + row * 22);
            glyph.push_str(&format!(
                r##"<rect x="{x}" y="{y}" width="14" height="14" rx="4" fill="#fff" fill-opacity="0.95"/>"##
            ));
        }
    }
    tile_svg(0x8fb8ff, 0x3a6fe0, &glyph)
}

/// The light tile a project's own icon sits on.
pub fn plain_tile_svg() -> String {
    tile_svg(0xffffff, 0xe6eaf1, "")
}

/// The built-in dock art's name in `assets/dock`.
fn builtin_art(key: &DockKey) -> Option<&'static str> {
    Some(match key {
        DockKey::Home => "home",
        DockKey::Mission => "mission",
        DockKey::Chats => "chats",
        DockKey::Projects => "projects",
        DockKey::Terminal => "terminal",
        DockKey::Browser => "browser",
        DockKey::Settings => "settings",
        DockKey::Launcher => "apps",
        DockKey::Divider(_) | DockKey::Project(_) | DockKey::App(_) => return None,
    })
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DockKey {
    Home,
    Mission,
    Chats,
    Projects,
    Terminal,
    Browser,
    /// The grid of Windows apps.
    Launcher,
    Settings,
    /// A divider; the number tells the dividers apart.
    Divider(u8),
    /// A Windows app, by its id (the path, lower case).
    App(String),
    Project(String),
}

/// What a project icon shows, worked out once per project.
#[derive(Clone)]
struct ProjectArt {
    colour: u32,
    file: Option<PathBuf>,
}

/// The dock's moving parts, kept by the shell between frames.
#[derive(Default)]
pub struct DockState {
    /// Pointer position (window coordinates) while it is over the dock.
    pointer: Option<(f32, f32)>,
    /// Where the row is anchored, in rest coordinates; kept after the
    /// pointer leaves so the icons relax back in place.
    anchor: f32,
    scales: Vec<f32>,
    keys: Vec<DockKey>,
    last_frame: Option<Instant>,
    bounces: HashMap<DockKey, Instant>,
    projects: HashMap<String, ProjectArt>,
    /// The last frame's row, in window coordinates, for hit tests.
    row: Option<(f32, Layout)>,
    viewport: (f32, f32),
}

impl DockState {
    /// The centre of an icon at rest, in window coordinates, for windows
    /// that minimise into it or open from it.
    pub fn icon_centre(&self, key: &DockKey) -> Option<(f32, f32)> {
        let (vw, vh) = self.viewport;
        let widths: Vec<f32> = self.keys.iter().map(slot_width).collect();
        let i = self.keys.iter().position(|k| k == key)?;
        let start = (vw - rest_width(&widths)) / 2.;
        let left = rest_lefts(&widths)[i];
        Some((start + left + ICON / 2., vh - BOTTOM - PAD - ICON / 2.))
    }

    pub(super) fn bounce(&mut self, key: DockKey) {
        self.bounces.insert(key, Instant::now());
    }

    /// Whether the pointer at (x, y) is over the dock: the shelf itself, or,
    /// once magnified, the taller area the grown icons cover.
    fn hit(&self, x: f32, y: f32) -> bool {
        let Some((origin, row)) = &self.row else { return false };
        let (_, vh) = self.viewport;
        let active = self.pointer.is_some();
        let top = if active {
            vh - BOTTOM - SHELF - ICON * (MAX_SCALE - 1.) - 6.
        } else {
            vh - BOTTOM - SHELF
        };
        let (left, right) = (origin + row.start - PAD, origin + row.end + PAD);
        y >= top && y <= vh && x >= left && x <= right
    }
}

fn slot_width(key: &DockKey) -> f32 {
    if matches!(key, DockKey::Divider(_)) { DIVIDER } else { ICON }
}

struct Item {
    key: DockKey,
    label: SharedString,
    open: bool,
    badge: usize,
}

impl Shell {
    fn dock_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let workspace = self.workspace.read(cx);
        let window = self.window_open;
        let overview = workspace.is_overview();
        let waiting_total =
            workspace.chats().iter().filter(|c| c.status == ChatStatus::Waiting).count();
        let builtin = |key: DockKey, label: &'static str, open: bool, badge: usize| Item {
            key,
            label: label.into(),
            open,
            badge,
        };
        let mut items = vec![
            builtin(DockKey::Home, "Desktop", !window && !self.settings_open, 0),
            builtin(DockKey::Mission, "Mission Control", window && overview, 0),
            builtin(DockKey::Chats, "Chats", window && !overview, waiting_total),
            builtin(DockKey::Projects, "Projects", window, 0),
            builtin(
                DockKey::Terminal,
                "Terminal",
                window && workspace.is_side_shown(PaneTab::Terminal),
                0,
            ),
            builtin(
                DockKey::Browser,
                "Browser",
                self.browser_open || (window && workspace.is_side_shown(PaneTab::Browser)),
                0,
            ),
            builtin(DockKey::Launcher, "Apps", self.apps.launcher_open, 0),
            builtin(DockKey::Settings, "Settings", self.settings_open, 0),
        ];
        // Windows apps after a divider, then the projects after another.
        if !self.apps.list.is_empty() {
            items.push(Item { key: DockKey::Divider(0), label: "".into(), open: false, badge: 0 });
        }
        for app in &self.apps.list {
            let id = app.id();
            items.push(Item {
                open: self.apps.running.contains_key(&id),
                key: DockKey::App(id),
                label: app.name.clone().into(),
                badge: 0,
            });
        }
        let projects = workspace.projects();
        if !projects.is_empty() {
            items.push(Item { key: DockKey::Divider(1), label: "".into(), open: false, badge: 0 });
        }
        for project in projects {
            let (mut busy, mut waiting) = (false, 0);
            for chat in workspace.chats().iter().filter(|c| c.project_id == project.id) {
                busy |= matches!(chat.status, ChatStatus::Running | ChatStatus::Queued);
                waiting += usize::from(chat.status == ChatStatus::Waiting);
            }
            items.push(Item {
                key: DockKey::Project(project.id.clone()),
                label: project.name.clone().into(),
                open: busy,
                badge: waiting,
            });
        }
        items
    }

    fn project_art(&mut self, id: &str, cx: &mut Context<Self>) -> Option<(ProjectArt, String)> {
        let workspace = self.workspace.read(cx);
        let project = workspace.projects().iter().find(|p| p.id == id)?;
        let name = project.name.clone();
        let path = PathBuf::from(&project.path);
        let art = self
            .dock
            .projects
            .entry(id.to_string())
            .or_insert_with(|| ProjectArt {
                colour: tile_colour(&name),
                file: project_icon_file(&path),
            })
            .clone();
        Some((art, initial(&name)))
    }

    /// What clicking a dock icon does. Opening something that was not open
    /// earns the icon a bounce.
    fn activate_dock(&mut self, key: &DockKey, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.dock.icon_centre(key).map(|(x, y)| WindowMotion::Dock(x, y));
        let was_open = self.window_open;
        let opens = match key {
            DockKey::Home => {
                self.close_window(cx);
                self.close_browser(cx);
                self.close_settings(cx);
                self.picker_open = false;
                false
            }
            DockKey::Mission => {
                self.pending_motion = from;
                self.open_mission_control(cx);
                !was_open
            }
            DockKey::Chats | DockKey::Projects => {
                self.pending_motion = from;
                if *key == DockKey::Chats {
                    self.workspace.update(cx, |w, cx| w.set_overview(false, cx));
                }
                self.open_window(cx);
                !was_open
            }
            DockKey::Terminal => {
                let showing = was_open && self.workspace.read(cx).is_side_shown(PaneTab::Terminal);
                self.pending_motion = from;
                self.workspace.update(cx, |w, cx| {
                    w.set_overview(false, cx);
                    w.show_side_tab(PaneTab::Terminal, window, cx);
                });
                self.open_window(cx);
                !showing
            }
            // The full browser window, on the same tabs as the Browser pane.
            DockKey::Browser => {
                let opens = !self.browser_open;
                self.pending_motion = from;
                self.open_browser(cx);
                opens
            }
            DockKey::Settings => {
                let opens = !self.settings_open;
                self.open_settings(super::settings::Section::General, cx);
                opens
            }
            DockKey::Project(id) => {
                self.pending_motion = from;
                let id = id.clone();
                self.open_project(&id, window, cx);
                !was_open
            }
            DockKey::Launcher => {
                self.apps.launcher_open = !self.apps.launcher_open;
                self.apps.launcher_open
            }
            DockKey::App(id) => {
                let id = id.clone();
                self.activate_app(&id, cx)
            }
            DockKey::Divider(_) => false,
        };
        if opens {
            self.dock.bounce(key.clone());
        }
        cx.notify();
    }

    pub(super) fn dock_bounce_app(&mut self, id: &str) {
        self.dock.bounce(DockKey::App(id.to_string()));
    }

    fn on_dock_pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        let inside = self.dock.hit(x, y);
        let before = self.dock.pointer;
        self.dock.pointer = inside.then_some((x, y));
        if before != self.dock.pointer {
            cx.notify();
        }
    }

    pub(super) fn render_dock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = Instant::now();
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        self.dock.viewport = (vw, vh);

        let items = self.dock_items(cx);
        let keys: Vec<DockKey> = items.iter().map(|i| i.key.clone()).collect();
        if keys != self.dock.keys {
            // Keep the scales of icons that stay; new ones start at rest.
            let old: HashMap<DockKey, f32> =
                self.dock.keys.iter().cloned().zip(self.dock.scales.iter().copied()).collect();
            self.dock.scales = keys.iter().map(|k| old.get(k).copied().unwrap_or(1.)).collect();
            self.dock.keys = keys;
        }
        let widths: Vec<f32> = self.dock.keys.iter().map(slot_width).collect();
        let magnifies: Vec<bool> =
            self.dock.keys.iter().map(|k| !matches!(k, DockKey::Divider(_))).collect();
        let origin = (vw - rest_width(&widths)).max(0.) / 2.;

        // Follow the pointer: targets from its distance, eased towards each frame.
        if let Some((x, _)) = self.dock.pointer {
            self.dock.anchor = x - origin;
        }
        let targets =
            target_scales(&widths, &magnifies, self.dock.pointer.map(|_| self.dock.anchor));
        let dt = self
            .dock
            .last_frame
            .map_or(1. / 60., |t| now.saturating_duration_since(t).as_secs_f32().min(0.05));
        let tau = if self.dock.pointer.is_some() { 0.05 } else { 0.11 };
        let mut settled = true;
        for (scale, target) in self.dock.scales.iter_mut().zip(&targets) {
            settled &= approach(scale, *target, dt, tau);
        }
        self.dock
            .bounces
            .retain(|_, t| now.saturating_duration_since(*t).as_secs_f32() < BOUNCE_SECS);
        if settled && self.dock.bounces.is_empty() {
            self.dock.last_frame = None;
        } else {
            self.dock.last_frame = Some(now);
            window.request_animation_frame();
        }

        let row = layout(&widths, &self.dock.scales, self.dock.anchor);
        self.dock.row = Some((origin, row.clone()));
        let hovered = self.dock.pointer.and_then(|(x, _)| slot_at(&row, x - origin));

        let shelf_left = origin + row.start - PAD;
        let shelf_width = row.end - row.start + 2. * PAD;
        let shelf = div()
            .absolute()
            .left(px(shelf_left))
            .w(px(shelf_width))
            .bottom(px(BOTTOM))
            .h(px(SHELF))
            .rounded(px(22.))
            .bg(rgba(0xffffff3d))
            .border_1()
            .border_color(rgba(0xffffff61))
            .shadow(vec![
                BoxShadow {
                    color: hsla(0., 0., 0., 0.22),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                },
                BoxShadow {
                    color: hsla(0., 0., 0., 0.12),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(3.),
                    spread_radius: px(0.),
                },
            ])
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(21.))
                    .border_1()
                    .border_color(rgba(0x0000001a)),
            );

        let mut band = div()
            .id("dock")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(BAND))
            .on_mouse_move(
                cx.listener(|this, event: &MouseMoveEvent, _, cx| this.on_dock_pointer(event, cx)),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && this.dock.pointer.take().is_some() {
                    cx.notify();
                }
            }))
            .child(shelf);

        let mut label = None;
        for (i, item) in items.into_iter().enumerate() {
            let (left, size) = (origin + row.lefts[i], row.widths[i]);
            if matches!(item.key, DockKey::Divider(_)) {
                band = band.child(
                    div()
                        .absolute()
                        .left(px(left + DIVIDER / 2. - 0.5))
                        .bottom(px(BOTTOM + 10.))
                        .w(px(1.))
                        .h(px(SHELF - 20.))
                        .bg(rgba(0x0000002e)),
                );
                continue;
            }
            let lift = self
                .dock
                .bounces
                .get(&item.key)
                .map_or(0., |t| bounce_height(now.saturating_duration_since(*t).as_secs_f32()))
                * ICON
                * BOUNCE_LIFT;
            let bottom = BOTTOM + PAD + lift;
            if hovered == Some(i) {
                label = Some((left + size / 2., bottom + size, item.label.clone()));
            }
            band = band.child(self.render_icon(&item, left, bottom, size, cx));
            if item.open {
                band = band.child(
                    div()
                        .absolute()
                        .left(px(left + size / 2. - 2.))
                        .bottom(px(BOTTOM + 1.5))
                        .size(px(4.))
                        .rounded_full()
                        .bg(rgba(0x1d1d1fd9)),
                );
            }
        }
        if let Some((centre, top, text)) = label {
            band = band.child(name_bubble(centre, top, text));
        }
        band.into_any_element()
    }

    fn render_icon(
        &mut self,
        item: &Item,
        left: f32,
        bottom: f32,
        size: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(match &item.key {
            DockKey::Project(id) => format!("dock-project-{id}"),
            DockKey::App(id) => format!("dock-app-{id}"),
            other => format!("dock-{other:?}").to_lowercase(),
        });
        let group = id.clone();
        let art: AnyElement = match &item.key {
            DockKey::Project(project) => match self.project_art(project, cx) {
                Some((ProjectArt { file: Some(file), colour }, _)) => {
                    let inner = size * 0.56;
                    div()
                        .size_full()
                        .relative()
                        .child(img(art::plain_tile()).absolute().inset_0().size_full())
                        .child(
                            img(file)
                                .absolute()
                                .left(px((size - inner) / 2.))
                                .top(px((size - inner) / 2. - size * 0.015))
                                .size(px(inner))
                                .object_fit(ObjectFit::Contain)
                                .with_fallback(move || {
                                    img(art::folder_tile(colour)).size_full().into_any_element()
                                }),
                        )
                        .into_any_element()
                }
                Some((ProjectArt { colour, .. }, letter)) => div()
                    .size_full()
                    .relative()
                    .child(img(art::folder_tile(colour)).absolute().inset_0().size_full())
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(size * 0.42))
                            .bottom(px(size * 0.1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(size * 0.3))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xffffffff))
                            .child(letter),
                    )
                    .into_any_element(),
                None => div().into_any_element(),
            },
            DockKey::App(id) => self.dock_app_art(id, size),
            key => match builtin_art(key) {
                Some(name) => img(art::dock_icon(name)).size_full().into_any_element(),
                None => div().into_any_element(),
            },
        };

        let key = item.key.clone();
        let app_id = match &item.key {
            DockKey::App(id) => Some(id.clone()),
            _ => None,
        };
        // The press darkening sits exactly on the tile (inset 9/128, corner 25/128).
        let tile_inset = size * 9. / 128.;
        div()
            .id(id)
            .group(group.clone())
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .size(px(size))
            .cursor_pointer()
            .child(art)
            .child(
                div()
                    .id("press")
                    .absolute()
                    .left(px(tile_inset))
                    .right(px(tile_inset))
                    .top(px(size * 7. / 128.))
                    .bottom(px(size * 11. / 128.))
                    .rounded(px(size * 25. / 128.))
                    .group_active(group, |s| s.bg(rgba(0x00000047))),
            )
            .when(item.badge > 0, |icon| icon.child(badge(item.badge, size)))
            .on_click(cx.listener(move |this, _, window, cx| this.activate_dock(&key, window, cx)))
            .when_some(app_id, |icon, id| {
                icon.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        this.apps.menu = Some((id.clone(), left + size / 2.));
                        cx.notify();
                    }),
                )
            })
            .into_any_element()
    }
}

/// The amber count badge for chats waiting on the user.
fn badge(count: usize, size: f32) -> impl IntoElement {
    let d = (size * 0.38).max(18.);
    div()
        .absolute()
        .top(px(size * 0.02 - 3.))
        .right(px(size * 0.04 - 4.))
        .h(px(d))
        .min_w(px(d))
        .px(px(d * 0.22))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgba(0xffa51fff))
        .border_1()
        .border_color(rgba(0xffffffb3))
        .shadow(vec![BoxShadow {
            color: hsla(0., 0., 0., 0.3),
            offset: point(px(0.), px(1.)),
            blur_radius: px(3.),
            spread_radius: px(0.),
        }])
        .text_size(px(d * 0.6))
        .font_weight(FontWeight::BOLD)
        .text_color(rgba(0xffffffff))
        .child(if count > 99 { "99+".to_string() } else { count.to_string() })
}

/// The name in a small dark bubble above the hovered icon.
fn name_bubble(centre: f32, icon_top: f32, text: SharedString) -> impl IntoElement {
    // A wide box centred on the icon; the bubble sits in its middle.
    const SPAN: f32 = 320.;
    div()
        .absolute()
        .left(px(centre - SPAN / 2.))
        .w(px(SPAN))
        .bottom(px(icon_top + 10.))
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(11.))
                .py(px(4.))
                .rounded(px(7.))
                .bg(rgba(0x1e1e22e0))
                .border_1()
                .border_color(rgba(0xffffff1f))
                .shadow(vec![BoxShadow {
                    color: hsla(0., 0., 0., 0.3),
                    offset: point(px(0.), px(2.)),
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                }])
                .text_size(px(13.))
                .text_color(rgba(0xf5f5f7ff))
                .child(text),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnification_is_a_bell_that_fades_out() {
        assert!((magnification(0.) - MAX_SCALE).abs() < 1e-5);
        assert_eq!(magnification(RANGE), 1.);
        assert_eq!(magnification(RANGE * 2.), 1.);
        assert_eq!(magnification(-30.), magnification(30.));
        let mut last = magnification(0.);
        for d in 1..=(RANGE as i32) {
            let s = magnification(d as f32);
            assert!(s <= last + 1e-6, "falls off monotonically");
            last = s;
        }
        // Next-door icons still grow noticeably; far ones barely.
        assert!(magnification(ICON + GAP) > 1.3);
        assert!(magnification(2.5 * ICON) < 1.06);
    }

    #[test]
    fn no_pointer_means_rest_layout() {
        let widths = [ICON, ICON, DIVIDER, ICON];
        let scales = target_scales(&widths, &[true, true, false, true], None);
        assert!(scales.iter().all(|s| *s == 1.));
        let l = layout(&widths, &scales, 40.);
        assert_eq!(l.lefts, rest_lefts(&widths));
        assert_eq!(l.end - l.start, rest_width(&widths));
    }

    #[test]
    fn magnified_row_keeps_the_pointed_icon_under_the_pointer_and_never_overlaps() {
        let widths = [ICON; 7];
        let lefts = rest_lefts(&widths);
        for pointer in [lefts[3] + ICON / 2., lefts[1] + 10., lefts[6] + ICON - 3., lefts[0] + 2.] {
            let scales = target_scales(&widths, &[true; 7], Some(pointer));
            let l = layout(&widths, &scales, pointer);
            let i = slot_at(&l, pointer).expect("the pointer is over an icon");
            assert_eq!(slot_at(&layout(&widths, &[1.; 7], pointer), pointer), Some(i));
            for i in 0..widths.len() - 1 {
                assert!(
                    l.lefts[i + 1] >= l.lefts[i] + l.widths[i] + GAP - 1e-3,
                    "slots keep their gap"
                );
            }
            // The row grew.
            assert!(l.end - l.start > rest_width(&widths) + 20.);
        }
        // Centred pointer: the row grows evenly on both sides.
        let centre = rest_width(&widths) / 2.;
        let scales = target_scales(&widths, &[true; 7], Some(centre));
        let l = layout(&widths, &scales, centre);
        let grew_left = -l.start;
        let grew_right = l.end - rest_width(&widths);
        assert!((grew_left - grew_right).abs() < 0.5, "{grew_left} vs {grew_right}");
        // The pointed icon is the largest and sits centred under the pointer.
        let mid = l.lefts[3] + l.widths[3] / 2.;
        assert!((mid - centre).abs() < 0.5);
        assert!((l.widths[3] - ICON * MAX_SCALE).abs() < 0.01);
    }

    #[test]
    fn divider_never_grows() {
        let widths = [ICON, DIVIDER, ICON];
        let lefts = rest_lefts(&widths);
        let scales = target_scales(&widths, &[true, false, true], Some(lefts[1] + 4.));
        assert_eq!(scales[1], 1.);
        assert!(scales[0] > 1.3 && scales[2] > 1.3);
    }

    #[test]
    fn project_icons_are_found_in_the_usual_places() {
        let root = std::env::temp_dir().join(format!("bhippi-dock-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("public")).unwrap();
        assert_eq!(project_icon_file(&root), None);
        std::fs::write(root.join("public").join("favicon.ico"), b"x").unwrap();
        assert_eq!(project_icon_file(&root), Some(root.join("public").join("favicon.ico")));
        // A root-level file wins over one in a sub-folder.
        std::fs::write(root.join("logo.svg"), b"<svg/>").unwrap();
        assert_eq!(project_icon_file(&root), Some(root.join("logo.svg")));
        std::fs::write(root.join("icon.png"), b"x").unwrap();
        assert_eq!(project_icon_file(&root), Some(root.join("icon.png")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn folder_tiles_are_stable_and_light_enough() {
        assert_eq!(tile_colour("Bhippi OS"), tile_colour("Bhippi OS"));
        assert_eq!(initial("  bhippi"), "B");
        assert_eq!(initial("_tools"), "T");
        assert_eq!(initial(""), "");
        let svg = folder_tile_svg(0x4f8ff0);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        // Every tile colour is mid-to-light (never dark on dark).
        for c in TILES {
            let luma = 0.299 * ((c >> 16) & 0xff) as f32
                + 0.587 * ((c >> 8) & 0xff) as f32
                + 0.114 * (c & 0xff) as f32;
            assert!(luma > 100., "{c:06x} is too dark");
        }
    }
}
