//! A device's screen as it is held right now (turned, folded or not), and
//! the shapes drawn around and over it.

use crate::{Cutout, DeviceSpec, Family, Look, System};

/// How a device is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Layout {
    /// Turned on its side, top to the left.
    pub landscape: bool,
    /// Showing the model's other screen (see [`crate::AltScreen`]).
    pub alt: bool,
}

/// A shape over the screen, in the turned screen's own pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// It grows out of the screen's edge (a notch): only its inner corners
    /// are round.
    pub attached: bool,
}

/// The screen in one [`Layout`]. Sizes are in real pixels, as turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub pixel_ratio: f32,
    pub inches: f32,
    pub corner_radius: u32,
    pub cutout: Cutout,
    pub landscape: bool,
    /// The body around the screen: (left and right, top and bottom).
    pub bezel: (f32, f32),
    /// A round button under the screen (to its right when turned).
    pub home_button: bool,
    pub home_indicator: bool,
    /// The fold crosses the middle of the screen.
    pub hinge: bool,
    /// How the body around it is drawn.
    pub look: Look,
    /// The camera hole where the running system says it is (centre x,
    /// centre y, radius, upright), in place of the catalogue's estimate.
    pub hole: Option<(f32, f32, f32)>,
}

impl DeviceSpec {
    /// The screen as held in `layout`. A model with no other screen
    /// ignores `layout.alt`.
    pub fn screen(&self, layout: Layout) -> Screen {
        let alt = self.alt.filter(|_| layout.alt);
        let (w, h, ratio, inches, radius, cutout, hinge) = match alt {
            Some(a) => {
                (a.width, a.height, a.pixel_ratio, a.inches, a.corner_radius, a.cutout, a.hinge)
            }
            None => (
                self.width,
                self.height,
                self.pixel_ratio,
                self.inches,
                self.corner_radius,
                self.cutout,
                false,
            ),
        };
        let home_button = self.system == System::Ios && !self.home_indicator;
        let short = w.min(h) as f32;
        let bezel = if home_button {
            (short * 0.06, short * 0.28)
        } else if self.family == Family::Tablet {
            (short * 0.045, short * 0.045)
        } else {
            (short * 0.03, short * 0.03)
        };
        let turn = layout.landscape;
        Screen {
            width: if turn { h } else { w },
            height: if turn { w } else { h },
            pixel_ratio: ratio,
            inches,
            corner_radius: radius,
            cutout,
            landscape: turn,
            bezel: if turn { (bezel.1, bezel.0) } else { bezel },
            home_button,
            home_indicator: self.home_indicator && alt.is_none(),
            hinge,
            look: self.look(),
            hole: None,
        }
    }

    /// What the toolbar calls switching screens, for a model with two.
    pub fn alt_label(&self) -> Option<&'static str> {
        self.alt.map(|a| a.label)
    }
}

impl Screen {
    /// The screen in layout units, as turned.
    pub fn points(&self) -> (u32, u32) {
        let units = |px: u32| (px as f32 / self.pixel_ratio).round() as u32;
        (units(self.width), units(self.height))
    }

    /// The size before turning: (across the top, down the side).
    fn upright(&self) -> (f32, f32) {
        let (w, h) = (self.width as f32, self.height as f32);
        if self.landscape { (h, w) } else { (w, h) }
    }

    /// Turns a shape given for the upright screen the way the screen is.
    fn turned(&self, s: Shape) -> Shape {
        if !self.landscape {
            return s;
        }
        // Top goes to the left: (x, y) lands at (y, width - x).
        let across = self.upright().0;
        Shape { x: s.y, y: across - s.x - s.w, w: s.h, h: s.w, ..s }
    }

    /// The camera hole, island or notch.
    pub fn cut(&self) -> Option<Shape> {
        if let Some((x, y, radius)) = self.hole {
            return Some(self.turned(Shape {
                x: x - radius,
                y: y - radius,
                w: radius * 2.,
                h: radius * 2.,
                radius,
                attached: false,
            }));
        }
        let w = self.upright().0;
        let centred = |width: f32, height: f32, top: f32, radius: f32, attached: bool| Shape {
            x: (w - width) / 2.,
            y: top,
            w: width,
            h: height,
            radius,
            attached,
        };
        let shape = match self.cutout {
            Cutout::None => return None,
            // Measured on a Pixel 8: 72.5 px across, centred 65.75 px down, of 1080.
            Cutout::PunchHole => centred(w * 0.0671, w * 0.0671, w * 0.0273, w * 0.0336, false),
            Cutout::Island => centred(w * 0.32, w * 0.094, w * 0.028, w * 0.047, false),
            Cutout::Notch => centred(w * 0.42, w * 0.085, 0., w * 0.05, true),
            // Upright, a little in from the top right corner.
            Cutout::CornerIsland => Shape {
                x: w - w * 0.062 - w * 0.075,
                y: w * 0.045,
                w: w * 0.075,
                h: w * 0.21,
                radius: w * 0.0375,
                attached: false,
            },
        };
        Some(self.turned(shape))
    }

    /// The swipe bar along the bottom of the screen as it is turned.
    pub fn indicator(&self) -> Option<Shape> {
        if !self.home_indicator {
            return None;
        }
        let (w, h) = (self.width as f32, self.height as f32);
        let short = w.min(h);
        let (bar_w, bar_h) = (short * 0.34, short * 0.013);
        Some(Shape {
            x: (w - bar_w) / 2.,
            y: h - short * 0.021 - bar_h,
            w: bar_w,
            h: bar_h,
            radius: bar_h / 2.,
            attached: false,
        })
    }

    /// The fold line, as (x, y, w, h) with one side a pixel or two thick.
    pub fn fold_line(&self) -> Option<Shape> {
        if !self.hinge {
            return None;
        }
        let (w, h) = self.upright();
        let thick = (w * 0.003).max(2.);
        let line = Shape { x: (w - thick) / 2., y: 0., w: thick, h, radius: 0., attached: false };
        Some(self.turned(line))
    }
}
