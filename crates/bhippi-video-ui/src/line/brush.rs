//! Paints on one part of a window: boxes, rings, words and signs, with
//! numbers instead of nested types. What is painted within one [`layer`]
//! lies in this order, whatever comes first: boxes, shapes, words and signs,
//! pictures. So pictures and the words on them need layers of their own.
//!
//! [`layer`]: Brush::layer

use std::collections::HashMap;
use std::sync::Arc;

use bhippi_ui::icons::Icon;
use gpui::{
    App, Background, BorderStyle, Bounds, ContentMask, Corners, DevicePixels, Font, FontWeight,
    Hsla, PathBuilder, PathStyle, Pixels, Point, RenderImage, ShapedLine, SharedString, Size,
    StrokeOptions, TextRun, TransformationMatrix, Window, fill, point, px, quad, size,
    transparent_black,
};
use lyon::tessellation::{LineCap, LineJoin};

/// How large words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pen {
    /// Names of clips.
    Name,
    /// The ruler, and names where there is little room.
    Small,
    /// What is said beside the mouse.
    Note,
    /// What somebody does, beside their name.
    Said,
}

impl Pen {
    fn size(self) -> Pixels {
        px(match self {
            Pen::Name => 11.0,
            Pen::Small => 10.5,
            Pen::Note | Pen::Said => 11.5,
        })
    }

    fn weight(self) -> FontWeight {
        match self {
            Pen::Name => FontWeight::MEDIUM,
            Pen::Small | Pen::Said => FontWeight::NORMAL,
            Pen::Note => FontWeight::SEMIBOLD,
        }
    }
}

/// Names that were made to fit, for as long as there are not too many.
#[derive(Default)]
pub struct Fits(HashMap<(SharedString, Pen, u32), (SharedString, f32)>);

/// A box: from the left, from the top, how wide, how high.
pub type Box4 = [f32; 4];

pub struct Brush<'a> {
    pub window: &'a mut Window,
    pub cx: &'a mut App,
    /// Where it begins in the window, and how much room there is.
    at: Point<Pixels>,
    room: Size<Pixels>,
    font: Font,
}

impl<'a> Brush<'a> {
    pub fn new(b: Bounds<Pixels>, window: &'a mut Window, cx: &'a mut App) -> Self {
        let font = window.text_style().font();
        Self { window, cx, at: b.origin, room: b.size, font }
    }

    pub fn wide(&self) -> f32 {
        self.room.width.into()
    }

    pub fn high(&self) -> f32 {
        self.room.height.into()
    }

    /// Pixels of the screen for one point.
    pub fn scale(&self) -> f32 {
        self.window.scale_factor()
    }

    pub fn place(&self, [x, y, w, h]: Box4) -> Bounds<Pixels> {
        Bounds { origin: self.at + point(px(x), px(y)), size: size(px(w.max(0.0)), px(h.max(0.0))) }
    }

    /// Everything in it lies over what was painted before.
    pub fn layer(&mut self, paint: impl FnOnce(&mut Brush)) {
        let b = Bounds { origin: self.at, size: self.room };
        let (cx, font) = (&mut *self.cx, &self.font);
        self.window.paint_layer(b, |window| {
            paint(&mut Brush { window, cx, at: b.origin, room: b.size, font: font.clone() });
        });
    }

    /// Nothing of it is seen outside this box.
    pub fn within(&mut self, part: Box4, paint: impl FnOnce(&mut Brush)) {
        let mask = ContentMask { bounds: self.place(part) };
        let (at, room) = (self.at, self.room);
        let (cx, font) = (&mut *self.cx, &self.font);
        self.window.with_content_mask(Some(mask), |window| {
            paint(&mut Brush { window, cx, at, room, font: font.clone() });
        });
    }

    /// Only so much of it is seen, from 0 to 1.
    pub fn faint(&mut self, much: f32, paint: impl FnOnce(&mut Brush)) {
        let (at, room) = (self.at, self.room);
        let (cx, font) = (&mut *self.cx, &self.font);
        self.window.with_element_opacity(Some(much), |window| {
            paint(&mut Brush { window, cx, at, room, font: font.clone() });
        });
    }

    pub fn fill(&mut self, b: Box4, colour: impl Into<Background>) {
        let b = self.place(b);
        self.window.paint_quad(fill(b, colour));
    }

    pub fn round(&mut self, b: Box4, r: f32, colour: impl Into<Background>) {
        let b = self.place(b);
        let none = transparent_black();
        self.window.paint_quad(quad(b, px(r), colour, px(0.), none, BorderStyle::Solid));
    }

    /// With corners of their own: left and right above, right and left below.
    pub fn corners(&mut self, b: Box4, [a, b2, c, d]: [f32; 4], colour: impl Into<Background>) {
        let b = self.place(b);
        let round =
            Corners { top_left: px(a), top_right: px(b2), bottom_right: px(c), bottom_left: px(d) };
        let none = transparent_black();
        self.window.paint_quad(quad(b, round, colour, px(0.), none, BorderStyle::Solid));
    }

    /// Only its edge, inside of the box.
    pub fn ring(&mut self, b: Box4, r: f32, thick: f32, colour: impl Into<Hsla>) {
        let b = self.place(b);
        let none = transparent_black();
        self.window.paint_quad(quad(b, px(r), none, px(thick), colour, BorderStyle::Solid));
    }

    /// A box with an edge.
    pub fn framed(
        &mut self,
        b: Box4,
        r: f32,
        colour: impl Into<Background>,
        thick: f32,
        edge: impl Into<Hsla>,
    ) {
        let b = self.place(b);
        self.window.paint_quad(quad(b, px(r), colour, px(thick), edge, BorderStyle::Solid));
    }

    pub fn dot(&mut self, x: f32, y: f32, r: f32, colour: impl Into<Background>) {
        self.round([x - r, y - r, r * 2.0, r * 2.0], r, colour);
    }

    /// Fills shapes; all of them together are one thing for the card.
    pub fn shapes(&mut self, colour: impl Into<Background>, draw: impl FnOnce(&mut Shape)) {
        let mut shape = Shape { to: PathBuilder::fill(), at: self.at, some: false };
        draw(&mut shape);
        if shape.some
            && let Ok(path) = shape.to.build()
        {
            self.window.paint_path(path, colour);
        }
    }

    /// The edge of a shape, with round corners.
    pub fn outline(
        &mut self,
        thick: f32,
        colour: impl Into<Background>,
        draw: impl FnOnce(&mut Shape),
    ) {
        let how = StrokeOptions::default()
            .with_line_width(thick)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);
        let to = PathBuilder::stroke(px(thick)).with_style(PathStyle::Stroke(how));
        let mut shape = Shape { to, at: self.at, some: false };
        draw(&mut shape);
        if shape.some
            && let Ok(path) = shape.to.build()
        {
            self.window.paint_path(path, colour);
        }
    }

    /// A line through points.
    pub fn line(&mut self, thick: f32, colour: impl Into<Background>, all: &[[f32; 2]]) {
        let mut shape = Shape { to: PathBuilder::stroke(px(thick)), at: self.at, some: false };
        for (i, p) in all.iter().enumerate() {
            if i == 0 { shape.go(*p) } else { shape.line(*p) }
        }
        if all.len() > 1
            && let Ok(path) = shape.to.build()
        {
            self.window.paint_path(path, colour);
        }
    }

    /// A part of a picture (in its own pixels) in this box, with corners as
    /// round as these: left ones, right ones.
    pub fn picture(
        &mut self,
        b: Box4,
        [left, right]: [f32; 2],
        image: Arc<RenderImage>,
        [x, y, w, h]: Box4,
    ) {
        let b = self.place(b);
        let whole = |n: f32| DevicePixels(n.round() as i32);
        let part = Bounds {
            origin: point(whole(x), whole(y)),
            size: size(whole(w.max(1.0)), whole(h.max(1.0))),
        };
        let corners = Corners {
            top_left: px(left),
            bottom_left: px(left),
            top_right: px(right),
            bottom_right: px(right),
        };
        let _ = self.window.paint_image_part(b, corners, image, part);
    }

    pub fn icon(&mut self, icon: Icon, [x, y]: [f32; 2], size: f32, colour: impl Into<Hsla>) {
        let b = self.place([x, y, size, size]);
        let turn = TransformationMatrix::unit();
        let _ = self.window.paint_svg(b, icon.path(), turn, colour.into(), self.cx);
    }

    pub fn shape(&self, text: &SharedString, pen: Pen, colour: impl Into<Hsla>) -> ShapedLine {
        let run = TextRun {
            len: text.len(),
            font: Font { weight: pen.weight(), ..self.font.clone() },
            color: colour.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        self.window.text_system().shape_line(text.clone(), pen.size(), &[run], None)
    }

    /// Words from `x` on, their middle at `y`. Gives how wide they are.
    pub fn words(
        &mut self,
        text: &SharedString,
        pen: Pen,
        [x, y]: [f32; 2],
        colour: impl Into<Hsla>,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let line = self.shape(text, pen, colour);
        let high = 16.0;
        let at = self.at + point(px(x), px(y - high / 2.0));
        let _ = line.paint(at, px(high), self.window, self.cx);
        line.width.into()
    }

    pub fn width(&self, text: &SharedString, pen: Pen) -> f32 {
        self.shape(text, pen, transparent_black()).width.into()
    }

    /// As much of a text as there is room for, and how wide that is. While
    /// something is zoomed it changes only now and then, or it would flicker.
    pub fn fit(
        &self,
        fits: &mut Fits,
        text: &SharedString,
        pen: Pen,
        room: f32,
    ) -> (SharedString, f32) {
        if room < 14.0 || text.is_empty() {
            return Default::default();
        }
        let step = (room / 3.0).floor();
        let key = (text.clone(), pen, step as u32);
        if let Some(known) = fits.0.get(&key) {
            return known.clone();
        }
        let room = step * 3.0;
        // Nobody reads more than that on a clip.
        let some = text
            .char_indices()
            .nth(140)
            .map_or(text.clone(), |(i, _)| SharedString::from(text[..i].to_string()));
        let line = self.shape(&some, pen, transparent_black());
        let mut out = (some.clone(), f32::from(line.width));
        if out.1 > room || some.len() < text.len() {
            let dots = self.width(&"…".into(), pen);
            let cut = line.index_for_x(px((room - dots).max(0.0))).unwrap_or(some.len());
            let start = some[..cut].trim_end();
            out = if start.chars().nth(1).is_none() {
                Default::default()
            } else {
                let short = SharedString::from(format!("{start}…"));
                let wide = self.width(&short, pen);
                (short, wide)
            };
        }
        if fits.0.len() > 3_000 {
            fits.0.clear();
        }
        fits.0.insert(key, out.clone());
        out
    }
}

/// Something that is drawn point by point.
pub struct Shape {
    to: PathBuilder,
    at: Point<Pixels>,
    some: bool,
}

impl Shape {
    fn point(&self, [x, y]: [f32; 2]) -> Point<Pixels> {
        self.at + point(px(x), px(y))
    }

    pub fn go(&mut self, to: [f32; 2]) {
        self.to.move_to(self.point(to));
    }

    pub fn line(&mut self, to: [f32; 2]) {
        self.some = true;
        self.to.line_to(self.point(to));
    }

    pub fn curve(&mut self, to: [f32; 2], by: [f32; 2]) {
        self.some = true;
        self.to.curve_to(self.point(to), self.point(by));
    }

    /// The same with two points that pull it to their side.
    pub fn bend(&mut self, to: [f32; 2], a: [f32; 2], b: [f32; 2]) {
        self.some = true;
        self.to.cubic_bezier_to(self.point(to), self.point(a), self.point(b));
    }

    pub fn close(&mut self) {
        self.to.close();
    }

    /// A small square that stands on one corner: a keyframe.
    pub fn diamond(&mut self, x: f32, y: f32, r: f32) {
        self.go([x, y - r]);
        for p in [[x + r, y], [x, y + r], [x - r, y]] {
            self.line(p);
        }
        self.close();
    }
}
