//! Fitting a device screen into the pane, and turning a pointer position
//! in the pane back into a position on the device.

/// A rectangle in the pane's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Where the device body and its screen go inside an area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// The whole device, bezel included.
    pub body: Rect,
    /// The lit screen inside it.
    pub screen: Rect,
    /// Pane units per device pixel.
    pub scale: f32,
}

impl Fit {
    /// The largest device that fits `area` with `margin` around it and a
    /// bezel of `bezel` device pixels (left and right, top and bottom),
    /// centred. `zoom` caps the scale (`None` fits the area); the result
    /// never exceeds the area.
    pub fn new(
        area: Rect,
        device: (u32, u32),
        bezel: (f32, f32),
        margin: f32,
        zoom: Option<f32>,
    ) -> Self {
        let (dw, dh) = (device.0.max(1) as f32, device.1.max(1) as f32);
        let (bw, bh) = (dw + 2. * bezel.0, dh + 2. * bezel.1);
        let (aw, ah) = ((area.w - 2. * margin).max(1.), (area.h - 2. * margin).max(1.));
        let fit = (aw / bw).min(ah / bh);
        let scale = zoom.map_or(fit, |z| z.min(fit)).max(0.01);
        let (w, h) = (bw * scale, bh * scale);
        let body = Rect { x: area.x + (area.w - w) / 2., y: area.y + (area.h - h) / 2., w, h };
        let screen = Rect {
            x: body.x + bezel.0 * scale,
            y: body.y + bezel.1 * scale,
            w: dw * scale,
            h: dh * scale,
        };
        Self { body, screen, scale }
    }

    /// The device pixel under a pane position, or `None` outside the screen.
    pub fn to_device(&self, x: f32, y: f32) -> Option<(i32, i32)> {
        self.screen.contains(x, y).then(|| self.to_device_clamped(x, y))
    }

    /// The nearest device pixel to a pane position (for a drag that leaves
    /// the screen: the finger stays at the edge).
    pub fn to_device_clamped(&self, x: f32, y: f32) -> (i32, i32) {
        let max_x = (self.screen.w / self.scale).round() as i32 - 1;
        let max_y = (self.screen.h / self.scale).round() as i32 - 1;
        let dx = ((x - self.screen.x) / self.scale).floor() as i32;
        let dy = ((y - self.screen.y) / self.scale).floor() as i32;
        (dx.clamp(0, max_x.max(0)), dy.clamp(0, max_y.max(0)))
    }

    /// Where a shape given in device pixels lands in the pane.
    pub fn place(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            x: self.screen.x + x * self.scale,
            y: self.screen.y + y * self.scale,
            w: w * self.scale,
            h: h * self.scale,
        }
    }

    /// The size, in whole pixels at `pixels_per_unit`, the screen is shown
    /// at: what to ask the device for.
    pub fn view_pixels(&self, pixels_per_unit: f32) -> (u32, u32) {
        let px = |v: f32| (v * pixels_per_unit).round().max(1.) as u32;
        (px(self.screen.w), px(self.screen.h))
    }
}
