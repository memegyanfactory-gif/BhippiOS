//! Where a pet can stand: the top edges of Bhippi's panels, the bottom of
//! its window, the top of the taskbar, all in screen pixels.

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
    /// Where it may go (Bhippi's window, or the whole virtual screen).
    pub bounds: Rect,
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
        let fits = |x0: f32, x1: f32, y: f32| {
            x1 - x0 >= pet_w * 1.2 && y - pet_h * 0.6 >= b.y && y < b.bottom() - 4.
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
        }
    }

    #[test]
    fn panel_tops_and_a_floor() {
        let s = layout().surfaces(64., 64.);
        let keys: Vec<_> = s.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["chat:a", "chat:b", "floor"]);
        assert_eq!(s[2].y, 800.);
        assert_eq!(s[0].kind, SurfaceKind::Panel);
    }

    #[test]
    fn finds_the_surface_below() {
        let s = layout().surfaces(64., 64.);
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
        };
        let s = l.surfaces(64., 64.);
        let keys: Vec<_> = s.iter().map(|s| (s.key.as_str(), s.y)).collect();
        assert_eq!(keys, [("window", 100.), ("floor0", 1040.), ("floor1", 1032.)]);
        assert_eq!(below(&s, -5., 0.).unwrap().key, "floor0");
        assert_eq!(below(&s, 500., 0.).unwrap().key, "window");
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
