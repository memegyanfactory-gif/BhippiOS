//! Where a pet can stand and climb, and where it may go: the top edges of
//! Bhippi's panels, the bottom of its window, the top of the taskbar, the
//! sides of panels and of the screen, all in screen pixels.

/// A rectangle in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0. || self.h <= 0.
    }
    /// The area two rectangles share (0 when apart).
    pub fn overlap(&self, o: &Rect) -> f32 {
        self.intersect(o).map_or(0., |r| r.w * r.h)
    }
    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// The shift that moves `self` fully inside `area` (centred on an axis
    /// where it is bigger than the area).
    pub fn shift_into(&self, area: &Rect) -> (f32, f32) {
        let axis = |lo: f32, len: f32, alo: f32, alen: f32| {
            if len >= alen {
                alo + (alen - len) / 2. - lo
            } else if lo < alo {
                alo - lo
            } else if lo + len > alo + alen {
                alo + alen - (lo + len)
            } else {
                0.
            }
        };
        (axis(self.x, self.w, area.x, area.w), axis(self.y, self.h, area.y, area.h))
    }
}

/// One of Bhippi's panels on screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Panel {
    /// Stable name, e.g. `chat:<id>`, `side`, `sidebar`.
    pub key: String,
    pub rect: Rect,
    /// The chat shown in it.
    pub chat: Option<String>,
    pub focused: bool,
}

/// Everything the pet walks on and stays inside.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// The box round everywhere it may go.
    pub bounds: Rect,
    /// Where it may go, exactly: Bhippi's client area, or each monitor's
    /// work area (without the taskbar). Empty means `bounds`.
    pub areas: Vec<Rect>,
    /// Bhippi's window, when it is on screen.
    pub window: Option<Rect>,
    pub panels: Vec<Panel>,
    /// Floors: the bottom of Bhippi's window, or each monitor's work area
    /// (above the taskbar).
    pub floors: Vec<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// The top edge of a panel.
    Panel,
    /// The top edge of Bhippi's window (when roaming the screen).
    WindowTop,
    /// A floor.
    Floor,
}

/// Which side of the pet a wall is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// On its left (the screen's left edge, a panel's right side).
    Left,
    /// On its right (the screen's right edge, a panel's left side).
    Right,
}

impl Side {
    /// +1 towards the wall.
    pub fn dir(self) -> f32 {
        match self {
            Side::Left => -1.,
            Side::Right => 1.,
        }
    }
}

/// A vertical edge to climb, at `x` from `y0` (top) to `y1` (bottom).
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    pub key: String,
    pub side: Side,
    pub x: f32,
    pub y0: f32,
    pub y1: f32,
    /// The surface at its top the pet can pull itself onto (a panel's top).
    pub ledge: Option<String>,
}

impl Wall {
    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
}

/// A horizontal edge to stand on, from `x0` to `x1` at height `y`.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub key: String,
    pub kind: SurfaceKind,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

impl Surface {
    pub fn spans(&self, x: f32) -> bool {
        x >= self.x0 && x <= self.x1
    }
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn clamp(&self, x: f32, margin: f32) -> f32 {
        let m = margin.min(self.width() / 2.);
        x.clamp(self.x0 + m, self.x1 - m)
    }
}

impl Layout {
    /// The edges a pet `pet_h` tall and `pet_w` wide can stand on: panel
    /// tops it fits on (room above, inside the bounds), the window top
    /// (when the window is not the bounds) and the floors.
    pub fn surfaces(&self, pet_w: f32, pet_h: f32) -> Vec<Surface> {
        let mut out = Vec::new();
        let b = self.bounds;
        // Room for the whole pet above it, inside the area it is in.
        let fits = |x0: f32, x1: f32, y: f32| {
            let a = self.area_at((x0 + x1) / 2., y - 1.);
            x1 - x0 >= pet_w * 1.2 && y - pet_h >= a.y && y < a.bottom() - 4.
        };
        for panel in &self.panels {
            let r = panel.rect;
            let (x0, x1) = (r.x.max(b.x), r.right().min(b.right()));
            if fits(x0, x1, r.y) {
                out.push(Surface {
                    key: panel.key.clone(),
                    kind: SurfaceKind::Panel,
                    x0,
                    x1,
                    y: r.y,
                });
            }
        }
        if let Some(w) = self.window
            && w != b
        {
            let (x0, x1) = (w.x.max(b.x), w.right().min(b.right()));
            if fits(x0, x1, w.y) {
                out.push(Surface {
                    key: "window".into(),
                    kind: SurfaceKind::WindowTop,
                    x0,
                    x1,
                    y: w.y,
                });
            }
        }
        for (i, f) in self.floors.iter().enumerate() {
            out.push(Surface {
                key: format!("floor{i}"),
                kind: SurfaceKind::Floor,
                x0: f.x,
                x1: f.right(),
                y: f.bottom(),
            });
        }
        if out.iter().all(|s| s.kind != SurfaceKind::Floor) {
            out.push(Surface {
                key: "floor".into(),
                kind: SurfaceKind::Floor,
                x0: b.x,
                x1: b.right(),
                y: b.bottom(),
            });
        }
        out
    }

    /// The areas the pet may be in (never empty).
    pub fn areas(&self) -> Vec<Rect> {
        let areas: Vec<Rect> = self.areas.iter().filter(|a| !a.is_empty()).copied().collect();
        if areas.is_empty() { vec![self.bounds] } else { areas }
    }

    /// The area a box belongs to: the one it overlaps most, else the
    /// nearest one.
    pub fn area_for(&self, r: &Rect) -> Rect {
        let areas = self.areas();
        let mut best: Option<(f32, Rect)> = None;
        for a in &areas {
            let o = a.overlap(r);
            if o > 0. && best.is_none_or(|(bo, _)| o > bo) {
                best = Some((o, *a));
            }
        }
        if let Some((_, a)) = best {
            return a;
        }
        let (cx, cy) = r.center();
        let dist = |a: &Rect| {
            let (dx, dy) = Rect::new(cx, cy, 0., 0.).shift_into(a);
            dx * dx + dy * dy
        };
        areas.into_iter().min_by(|a, b| dist(a).total_cmp(&dist(b))).unwrap_or(self.bounds)
    }

    /// The area holding a point (or the nearest one).
    pub fn area_at(&self, x: f32, y: f32) -> Rect {
        self.area_for(&Rect::new(x - 0.5, y - 0.5, 1., 1.))
    }

    /// How far a box has to move to be fully inside its area.
    pub fn confine(&self, r: &Rect) -> (f32, f32) {
        r.shift_into(&self.area_for(r))
    }

    /// The vertical edges a pet `pet_w` wide and `pet_h` tall can climb:
    /// each area's outer left and right edges, and panel sides with room
    /// beside them.
    pub fn walls(&self, pet_w: f32, pet_h: f32) -> Vec<Wall> {
        let mut out: Vec<Wall> = Vec::new();
        let areas = self.areas();
        // Where a wall ends at the bottom: the floor there.
        let floor_at = |x: f32, a: &Rect| {
            self.floors
                .iter()
                .filter(|f| x >= f.x - 1. && x <= f.right() + 1.)
                .map(|f| f.bottom())
                .fold(a.bottom(), f32::min)
        };
        for (i, a) in areas.iter().enumerate() {
            if a.h < pet_h * 3. {
                continue;
            }
            // An edge another monitor continues from is a way across, not a wall.
            let shared = |x: f32| {
                areas.iter().enumerate().any(|(j, b)| {
                    j != i
                        && ((b.x - x).abs() < 2. || (b.right() - x).abs() < 2.)
                        && b.y < a.bottom()
                        && b.bottom() > a.y
                })
            };
            for (side, x, inner) in
                [(Side::Left, a.x, a.x + 1.), (Side::Right, a.right(), a.right() - 1.)]
            {
                if !shared(x) {
                    out.push(Wall {
                        key: format!("edge{i}{}", if side == Side::Left { "l" } else { "r" }),
                        side,
                        x,
                        y0: a.y,
                        y1: floor_at(inner, a),
                        ledge: None,
                    });
                }
            }
        }
        let mut blocks: Vec<(String, Rect)> =
            self.panels.iter().map(|p| (p.key.clone(), p.rect)).collect();
        if let Some(w) = self.window
            && !areas.contains(&w)
        {
            blocks.push(("window".into(), w));
        }
        let surfaces = self.surfaces(pet_w, pet_h);
        for (key, r) in &blocks {
            for (side, x) in [(Side::Right, r.x), (Side::Left, r.right())] {
                // The strip beside it the pet would cling in.
                let strip = match side {
                    Side::Right => Rect::new(x - pet_w * 0.9, r.y, pet_w * 0.9, r.h),
                    Side::Left => Rect::new(x, r.y, pet_w * 0.9, r.h),
                };
                let a = self.area_for(&strip);
                if strip.x < a.x - 0.5 || strip.right() > a.right() + 0.5 || r.y - pet_h < a.y {
                    continue;
                }
                let blocked = blocks
                    .iter()
                    .any(|(k, o)| k != key && o.overlap(&strip) > strip.w * strip.h * 0.2);
                let y1 = r.bottom().min(floor_at(x, &a));
                if blocked || y1 - r.y < pet_h * 2. {
                    continue;
                }
                if out.iter().any(|w| (w.x - x).abs() < 3. && w.side == side) {
                    continue;
                }
                out.push(Wall {
                    key: format!("{key}:{}", if side == Side::Right { "l" } else { "r" }),
                    side,
                    x,
                    y0: r.y,
                    y1,
                    ledge: surfaces.iter().find(|s| s.key == *key).map(|s| s.key.clone()),
                });
            }
        }
        out
    }

    pub fn panel(&self, key: &str) -> Option<&Panel> {
        self.panels.iter().find(|p| p.key == key)
    }

    pub fn chat_panel(&self, chat: &str) -> Option<&Panel> {
        self.panels.iter().find(|p| p.chat.as_deref() == Some(chat))
    }
}

/// The surface met first falling from (`x`, `y`): the highest one spanning
/// `x` at or below `y`.
pub fn below(surfaces: &[Surface], x: f32, y: f32) -> Option<&Surface> {
    surfaces.iter().filter(|s| s.spans(x) && s.y >= y - 0.5).min_by(|a, b| a.y.total_cmp(&b.y))
}

/// The surface crossed when moving down from `y0` to `y1` at `x` (one-way
/// platforms: only crossing from above counts).
pub fn crossed(surfaces: &[Surface], x: f32, y0: f32, y1: f32) -> Option<&Surface> {
    if y1 < y0 {
        return None;
    }
    surfaces
        .iter()
        .filter(|s| s.spans(x) && s.y >= y0 - 0.01 && s.y <= y1)
        .min_by(|a, b| a.y.total_cmp(&b.y))
}

pub fn find<'a>(surfaces: &'a [Surface], key: &str) -> Option<&'a Surface> {
    surfaces.iter().find(|s| s.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout {
            bounds: Rect::new(0., 0., 1000., 800.),
            window: Some(Rect::new(0., 0., 1000., 800.)),
            panels: vec![
                Panel {
                    key: "chat:a".into(),
                    rect: Rect::new(100., 60., 400., 700.),
                    ..Default::default()
                },
                Panel {
                    key: "chat:b".into(),
                    rect: Rect::new(500., 400., 400., 360.),
                    ..Default::default()
                },
                // Too narrow for the pet.
                Panel {
                    key: "tiny".into(),
                    rect: Rect::new(950., 300., 30., 30.),
                    ..Default::default()
                },
                // No room above it.
                Panel {
                    key: "top".into(),
                    rect: Rect::new(0., 5., 1000., 40.),
                    ..Default::default()
                },
            ],
            floors: vec![],
            areas: vec![],
        }
    }

    #[test]
    fn panel_tops_and_a_floor() {
        let s = layout().surfaces(64., 50.);
        let keys: Vec<_> = s.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["chat:a", "chat:b", "floor"]);
        assert_eq!(s[2].y, 800.);
        assert_eq!(s[0].kind, SurfaceKind::Panel);
    }

    #[test]
    fn finds_the_surface_below() {
        let s = layout().surfaces(64., 50.);
        assert_eq!(below(&s, 200., 10.).unwrap().key, "chat:a");
        assert_eq!(below(&s, 200., 61.).unwrap().key, "floor");
        assert_eq!(below(&s, 600., 100.).unwrap().key, "chat:b");
        assert_eq!(below(&s, 50., 100.).unwrap().key, "floor");
        assert_eq!(crossed(&s, 200., 50., 70.).unwrap().key, "chat:a");
        assert!(crossed(&s, 200., 70., 90.).is_none());
        assert!(crossed(&s, 200., 70., 50.).is_none());
    }

    #[test]
    fn whole_screen_has_window_top_and_monitor_floors() {
        let l = Layout {
            bounds: Rect::new(-1920., 0., 3840., 1080.),
            window: Some(Rect::new(200., 100., 800., 600.)),
            panels: vec![],
            floors: vec![Rect::new(-1920., 0., 1920., 1040.), Rect::new(0., 0., 1920., 1032.)],
            areas: vec![],
        };
        let s = l.surfaces(64., 64.);
        let keys: Vec<_> = s.iter().map(|s| (s.key.as_str(), s.y)).collect();
        assert_eq!(keys, [("window", 100.), ("floor0", 1040.), ("floor1", 1032.)]);
        assert_eq!(below(&s, -5., 0.).unwrap().key, "floor0");
        assert_eq!(below(&s, 500., 0.).unwrap().key, "window");
    }

    /// Two monitors of different heights side by side, taskbars at the bottom.
    fn two_monitors() -> Layout {
        let left = Rect::new(-1280., 200., 1280., 984.);
        let right = Rect::new(0., 0., 1920., 1032.);
        Layout {
            bounds: left.union(&right),
            areas: vec![left, right],
            window: Some(Rect::new(300., 200., 900., 600.)),
            panels: vec![],
            floors: vec![left, right],
        }
    }

    #[test]
    fn confines_boxes_to_the_monitor_they_are_on() {
        let l = two_monitors();
        // Above the left monitor's top (inside the union's box, off screen).
        let r = Rect::new(-600., 100., 64., 64.);
        assert_eq!(l.confine(&r), (0., 100.));
        // Past the right monitor's top and right edges.
        assert_eq!(l.confine(&Rect::new(1900., -30., 64., 64.)), (-44., 30.));
        // Into the taskbar.
        assert_eq!(l.confine(&Rect::new(100., 1000., 64., 64.)), (0., -32.));
        // In the gap below the right monitor's left neighbour: the nearest area.
        let (dx, dy) = l.confine(&Rect::new(-300., 1250., 64., 64.));
        assert_eq!((dx, dy), (0., 1184. - 1314.));
        assert_eq!(l.area_at(10., 10.), Rect::new(0., 0., 1920., 1032.));
        // Inside: no move.
        assert_eq!(l.confine(&Rect::new(10., 10., 64., 64.)), (0., 0.));
        // Bigger than the area: centred.
        let tiny = Layout { bounds: Rect::new(0., 0., 40., 40.), ..Default::default() };
        assert_eq!(tiny.confine(&Rect::new(0., 0., 60., 20.)), (-10., 0.));
    }

    #[test]
    fn walls_are_outer_screen_edges_and_free_panel_sides() {
        let l = two_monitors();
        let w = l.walls(64., 64.);
        let keys: Vec<_> = w.iter().map(|w| (w.key.as_str(), w.side, w.x)).collect();
        // The edge where the monitors meet is a way across, not a wall.
        assert!(keys.contains(&("edge0l", Side::Left, -1280.)));
        assert!(keys.contains(&("edge1r", Side::Right, 1920.)));
        assert!(!keys.iter().any(|(_, _, x)| *x == 0.));
        // Bhippi's window sides, with the window top as their ledge.
        let side = w.iter().find(|w| w.key == "window:l").unwrap();
        assert_eq!((side.side, side.x, side.y0, side.y1), (Side::Right, 300., 200., 800.));
        assert_eq!(side.ledge.as_deref(), Some("window"));
        assert_eq!(w.iter().find(|w| w.key == "edge1r").unwrap().y1, 1032.);
        // Inside Bhippi: the client edges and panel sides with room beside them.
        let app = layout();
        let w = app.walls(50., 50.);
        let keys: Vec<_> = w.iter().map(|w| w.key.as_str()).collect();
        assert!(keys.contains(&"edge0l") && keys.contains(&"edge0r"));
        assert!(keys.contains(&"chat:a:l"), "{keys:?}");
        // chat:a's right side touches chat:b: no room.
        assert!(!keys.contains(&"chat:a:r"), "{keys:?}");
    }

    #[test]
    fn rect_maths() {
        let a = Rect::new(0., 0., 10., 10.);
        let b = Rect::new(5., 5., 10., 10.);
        assert_eq!(a.union(&b), Rect::new(0., 0., 15., 15.));
        assert_eq!(a.intersect(&b), Some(Rect::new(5., 5., 5., 5.)));
        assert!(a.intersect(&Rect::new(20., 20., 1., 1.)).is_none());
        assert!(a.contains(9.9, 0.) && !a.contains(10., 0.));
    }
}
