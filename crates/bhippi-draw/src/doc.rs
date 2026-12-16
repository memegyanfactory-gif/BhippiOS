//! The document: layers, frames, colours and clips, changed only by
//! commands. The commands are the saved form; undo takes the last one back.

use std::collections::BTreeMap;
use std::sync::Arc;

use bhippi_geom::CommandError;
use bhippi_geom::command::did_you_mean;
use tiny_skia::{Path, Transform};

use crate::args::{Args, error, hex};
use crate::pic::{BLENDS, Blend, Colour, Pic, cells_between, palette_of};
use crate::shape::{self, Fill, Shape};
use crate::tiles;

/// Longest side of a frame, most frames, and most pixels in all of them.
const SIDE: f32 = 4096.0;
const FRAMES: usize = 256;
const PIXELS: usize = 64 << 20;
/// Most layers.
const LAYERS: usize = 64;
/// Steps whose state is kept; undoing further runs the list again.
const KEPT: usize = 40;

/// Named palettes. The first two are plain greys.
const PRESETS: [(&str, &str); 4] = [
    ("grey4", "#101010 #585858 #a8a8a8 #f0f0f0"),
    ("grey8", "#0c0c0c #2e2e2e #505050 #727272 #949494 #b6b6b6 #d8d8d8 #fafafa"),
    (
        "pico8",
        "#000000 #1d2b53 #7e2553 #008751 #ab5236 #5f574f #c2c3c7 #fff1e8 #ff004d #ffa300 #ffec27 #00e436 #29adff #83769c #ff77a8 #ffccaa",
    ),
    (
        "dusk16",
        "#15121f #2d2540 #4d3a5e #7a4f6d #a8646c #d98a6a #f2bc7e #fbe6b4 #24404f #2f6b66 #55985f #a3c46a #3a5a9c #5c93d1 #98d0e8 #f7f5ee",
    ),
];

/// Something from the project that a command asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Wanted {
    Image {
        file: String,
    },
    /// Pictures of a 3D model, `size` pixels each, empty round the model.
    Model {
        file: String,
        size: [usize; 2],
        /// Degrees: one picture each.
        yaws: Vec<f32>,
        pitch: f32,
        /// The animation, and how many pictures over its length.
        clip: Option<(String, usize)>,
        normal: bool,
    },
}

/// Gets what a command asks for; the error is a sentence.
pub type Loader = Arc<dyn Fn(&Wanted) -> Result<Vec<Pic>, String> + Send + Sync>;

/// What one layer has in one frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Cel {
    Pixels(Arc<Pic>),
    Shapes(Arc<Vec<Shape>>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
    /// One a frame.
    pub cels: Vec<Cel>,
}

/// A named run of frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub fps: f32,
    pub looping: bool,
}

/// What undo puts back. Pictures are shared, not copied.
#[derive(Debug, Clone, Default, PartialEq)]
struct State {
    size: [usize; 2],
    vector: bool,
    palette: Vec<Colour>,
    named: BTreeMap<String, Colour>,
    layers: Vec<Layer>,
    frames: usize,
    clips: Vec<Clip>,
    tile: Option<usize>,
    /// Where the next command draws.
    layer: usize,
    frame: usize,
}

/// A picture being drawn.
#[derive(Clone, Default)]
pub struct DrawDoc {
    now: State,
    done: Vec<(String, Option<State>)>,
    loader: Option<Loader>,
}

impl std::fmt::Debug for DrawDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrawDoc").field("steps", &self.done.len()).finish_non_exhaustive()
    }
}

impl DrawDoc {
    pub fn new(loader: Option<Loader>) -> Self {
        Self { loader, ..Self::default() }
    }

    /// Runs one command. On an error nothing changes.
    pub fn run(&mut self, line: &str) -> Result<(), CommandError> {
        let args = Args::read(line)?;
        let before = self.now.clone();
        if let Err(e) = self.apply(&args) {
            self.now = before;
            return Err(e);
        }
        self.done.push((line.trim().to_string(), Some(before)));
        if let Some(old) = self.done.len().checked_sub(KEPT + 1) {
            self.done[old].1 = None;
        }
        Ok(())
    }

    /// Runs lines in order; blank lines and `#` comments are skipped. Stops
    /// at the first error, which names its step.
    pub fn run_text(&mut self, text: &str) -> Result<(), CommandError> {
        for line in steps(text) {
            let step = self.done.len() + 1;
            self.run(line).map_err(|e| e.at_step(step))?;
        }
        Ok(())
    }

    pub fn from_text(text: &str, loader: Option<Loader>) -> Result<Self, CommandError> {
        let mut doc = Self::new(loader);
        doc.run_text(text)?;
        Ok(doc)
    }

    /// Takes the last command back; returns it.
    pub fn undo(&mut self) -> Option<String> {
        let (line, before) = self.done.pop()?;
        match before {
            Some(s) => self.now = s,
            None => {
                let mut again = Self::new(self.loader.clone());
                for (l, _) in &self.done {
                    // It ran before, on the same state.
                    let _ = again.run(l);
                }
                *self = again;
            }
        }
        Some(line)
    }

    /// The commands that made this, one a line: the saved form.
    pub fn to_text(&self) -> String {
        self.done.iter().map(|(l, _)| format!("{l}\n")).collect()
    }
    pub fn steps(&self) -> usize {
        self.done.len()
    }

    pub fn size(&self) -> [usize; 2] {
        self.now.size
    }
    pub fn is_vector(&self) -> bool {
        self.now.vector
    }
    pub fn frames(&self) -> usize {
        self.now.frames
    }
    /// From the bottom up.
    pub fn layers(&self) -> &[Layer] {
        &self.now.layers
    }
    pub fn clips(&self) -> &[Clip] {
        &self.now.clips
    }
    pub fn palette(&self) -> &[Colour] {
        &self.now.palette
    }
    pub fn named(&self) -> &BTreeMap<String, Colour> {
        &self.now.named
    }
    /// The side of a tile, when the canvas is a tileset.
    pub fn tile(&self) -> Option<usize> {
        self.now.tile
    }
    /// The layer and the frame the next command draws on.
    pub fn place(&self) -> (usize, usize) {
        (self.now.layer, self.now.frame)
    }

    /// One layer of one frame, as pixels.
    pub fn cel(&self, layer: usize, frame: usize, scale: f32) -> Pic {
        let size = self.now.size.map(|s| ((s as f32 * scale).round() as usize).max(1));
        match self.now.layers.get(layer).and_then(|l| l.cels.get(frame)) {
            Some(Cel::Pixels(p)) if scale == 1.0 => (**p).clone(),
            Some(Cel::Pixels(p)) => p.scaled(size[0], size[1]),
            Some(Cel::Shapes(s)) => shape::draw_all(s.iter(), size, scale, true),
            None => Pic::new(size[0], size[1]),
        }
    }

    /// A finished frame: every shown layer over the others.
    pub fn frame(&self, frame: usize, scale: f32) -> Pic {
        let mut out: Option<Pic> = None;
        for (i, l) in self.now.layers.iter().enumerate().filter(|(_, l)| l.visible) {
            let top = self.cel(i, frame, scale);
            match &mut out {
                None if l.opacity >= 1.0 => out = Some(top),
                None => {
                    let mut p = Pic::new(top.w, top.h);
                    p.lay(&top, [0, 0], l.opacity, Blend::Normal);
                    out = Some(p);
                }
                Some(o) => o.lay(&top, [0, 0], l.opacity, l.blend),
            }
        }
        out.unwrap_or_else(|| self.cel(usize::MAX, frame, scale))
    }

    // ----- commands -----

    fn apply(&mut self, a: &Args) -> Result<(), CommandError> {
        let name = a.spec.name;
        if name == "canvas" {
            return self.canvas(a);
        }
        if self.now.frames == 0 {
            return Err(error(
                "no_canvas",
                name,
                "There is no canvas yet.",
                "Start with canvas size=[32, 32].",
            ));
        }
        if a.spec.draws {
            return self.draw(a);
        }
        match name {
            "palette" => {
                let given: Vec<&str> = match a.pick("preset", &PRESETS.map(|p| p.0))? {
                    Some(p) => PRESETS
                        .iter()
                        .find(|(n, _)| *n == p)
                        .map(|(_, c)| c.split(' ').collect())
                        .unwrap_or_default(),
                    None => a.list("colors"),
                };
                let colours = given
                    .iter()
                    .map(|c| self.colour_word(c, a, "colors"))
                    .collect::<Result<Vec<_>, _>>()?;
                if colours.is_empty() || colours.len() > 256 {
                    return Err(error(
                        "no_colours",
                        a.place("colors"),
                        "A palette has 1 to 256 colours.",
                        "Give colors=[#rrggbb, …] or a preset.",
                    ));
                }
                self.set_palette(colours);
            }
            "color_define" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                self.now.named.insert(a.text("name").unwrap_or_default().into(), c);
            }
            "layer_add" => {
                let name = a.text("name").unwrap_or_default().to_string();
                self.free_name(a, &name)?;
                if self.now.layers.len() >= LAYERS {
                    return Err(error(
                        "too_many",
                        "layer_add",
                        format!("A picture has at most {LAYERS} layers."),
                        "Draw on one there is.",
                    ));
                }
                let at = match a.text("under") {
                    Some(_) => self.layer(a, "under")?,
                    None => self.now.layers.len(),
                };
                let cels = vec![self.empty(); self.now.frames];
                self.now.layers.insert(
                    at,
                    Layer { name, visible: true, opacity: 1.0, blend: Blend::Normal, cels },
                );
                self.now.layer = at;
            }
            "layer_set" => {
                let i = self.layer(a, "layer")?;
                let opacity = a.within("opacity", 0.0, 1.0, self.now.layers[i].opacity)?;
                let blend = a.pick("blend", &BLENDS)?;
                if let Some(n) = a.text("name") {
                    if n != self.now.layers[i].name {
                        self.free_name(a, n)?;
                    }
                    self.now.layers[i].name = n.into();
                }
                let l = &mut self.now.layers[i];
                l.opacity = opacity;
                if let Some(b) = blend {
                    l.blend = Blend::named(b);
                }
                if a.text("visible").is_some() {
                    l.visible = a.switch("visible");
                }
            }
            "layer_move" => {
                let i = self.layer(a, "layer")?;
                let to = a.count("index").unwrap_or(0).min(self.now.layers.len() - 1);
                let on = self.now.layers[self.now.layer].name.clone();
                let l = self.now.layers.remove(i);
                self.now.layers.insert(to, l);
                self.now.layer = self.now.layers.iter().position(|l| l.name == on).unwrap_or(0);
            }
            "layer_remove" => {
                let i = self.layer(a, "layer")?;
                if self.now.layers.len() == 1 {
                    return Err(error(
                        "last_layer",
                        "layer_remove",
                        "A picture keeps at least one layer.",
                        "Empty it with `clear`.",
                    ));
                }
                self.now.layers.remove(i);
                if self.now.layer >= i {
                    self.now.layer = self.now.layer.saturating_sub(1);
                }
            }
            "frame_add" => {
                let n = a.count("count").unwrap_or(1);
                let copy = match a.count("copy") {
                    Some(_) => Some(self.frame_of(a, "copy")?),
                    None => None,
                };
                let first = self.now.frames;
                self.grow_to(a, first + n)?;
                if let Some(from) = copy {
                    for l in &mut self.now.layers {
                        for f in first..first + n {
                            l.cels[f] = l.cels[from].clone();
                        }
                    }
                }
                if n > 0 {
                    self.now.frame = first;
                }
            }
            "frame_remove" => {
                let f = self.frame_of(a, "frame")?;
                if self.now.frames == 1 {
                    return Err(error(
                        "last_frame",
                        "frame_remove",
                        "A picture keeps at least one frame.",
                        "Empty it with `clear`.",
                    ));
                }
                for l in &mut self.now.layers {
                    l.cels.remove(f);
                }
                self.now.frames -= 1;
                let last = self.now.frames - 1;
                self.now.frame = self.now.frame.min(last);
                // Clips follow the frames they name.
                self.now.clips.retain(|c| !(c.from == f && c.to == f));
                for c in &mut self.now.clips {
                    if c.from > f {
                        c.from -= 1;
                    }
                    if c.to >= f {
                        c.to -= 1;
                    }
                }
            }
            "clip" => {
                let (from, to) = (self.frame_of(a, "from")?, self.frame_of(a, "to")?);
                if from > to {
                    return Err(error(
                        "out_of_range",
                        a.place("to"),
                        format!("The clip ends at {to}, before its start {from}."),
                        "Give `from` the lower number.",
                    ));
                }
                let clip = Clip {
                    name: a.text("name").unwrap_or_default().into(),
                    from,
                    to,
                    fps: a.within("fps", 0.1, 120.0, 10.0)?,
                    looping: a.text("looping") != Some("false"),
                };
                self.now.clips.retain(|c| c.name != clip.name);
                self.now.clips.push(clip);
            }
            "on" => {
                if a.text("layer").is_some() {
                    self.now.layer = self.layer(a, "layer")?;
                }
                if a.text("frame").is_some() {
                    self.now.frame = self.frame_of(a, "frame")?;
                }
            }
            "tileset" => {
                let t = a.count("tile").unwrap_or(0);
                let [w, h] = self.now.size;
                if t == 0 || w % t != 0 || h % t != 0 {
                    return Err(error(
                        "bad_tile",
                        a.place("tile"),
                        format!("{w} by {h} pixels do not divide into tiles of {t}."),
                        "Give a tile size that fits the canvas a whole number of times.",
                    ));
                }
                self.now.tile = Some(t);
            }
            other => unreachable!("{other} is in COMMANDS but not here"),
        }
        Ok(())
    }

    fn canvas(&mut self, a: &Args) -> Result<(), CommandError> {
        if self.now.frames > 0 {
            return Err(error(
                "canvas_twice",
                "canvas",
                "The picture has a canvas already.",
                "Start another file, or the list again with keep_steps 0.",
            ));
        }
        let [w, h] = a.point("size").unwrap_or_default();
        if [w, h].iter().any(|s| s.fract() != 0.0 || !(1.0..=SIDE).contains(s)) {
            return Err(error(
                "out_of_range",
                a.place("size"),
                format!("A frame is 1 to {SIDE} whole pixels on each side."),
                "Give a size such as [32, 32].",
            ));
        }
        self.now.vector = a.pick("kind", &["pixel", "vector"])? == Some("vector");
        self.now.size = [w as usize, h as usize];
        self.now.frames = 1;
        let cels = vec![self.empty()];
        self.now.layers.push(Layer {
            name: "main".into(),
            visible: true,
            opacity: 1.0,
            blend: Blend::Normal,
            cels,
        });
        Ok(())
    }

    fn empty(&self) -> Cel {
        if self.now.vector {
            Cel::Shapes(Arc::default())
        } else {
            Cel::Pixels(Arc::new(Pic::new(self.now.size[0], self.now.size[1])))
        }
    }

    fn set_palette(&mut self, colours: Vec<Colour>) {
        let old = self.now.palette.len();
        for i in 0..old {
            self.now.named.remove(&format!("p{i}"));
        }
        for (i, c) in colours.iter().enumerate() {
            self.now.named.insert(format!("p{i}"), *c);
        }
        self.now.palette = colours;
    }

    fn free_name(&self, a: &Args, name: &str) -> Result<(), CommandError> {
        if self.now.layers.iter().any(|l| l.name == name) {
            return Err(error(
                "name_taken",
                a.place("name"),
                format!("There is already a layer `{name}`."),
                "Give a name no other layer has.",
            ));
        }
        Ok(())
    }

    fn layer(&self, a: &Args, key: &str) -> Result<usize, CommandError> {
        let Some(name) = a.text(key) else { return Ok(self.now.layer) };
        self.now.layers.iter().position(|l| l.name == name).ok_or_else(|| {
            let names: Vec<&str> = self.now.layers.iter().map(|l| l.name.as_str()).collect();
            let mut e = error(
                "unknown_layer",
                a.place(key),
                format!("There is no layer `{name}`."),
                format!("The layers are: {}.", names.join(", ")),
            );
            e.did_you_mean = did_you_mean(name, names);
            e
        })
    }

    fn frame_of(&self, a: &Args, key: &str) -> Result<usize, CommandError> {
        let Some(f) = a.count(key) else { return Ok(self.now.frame) };
        if f < self.now.frames {
            return Ok(f);
        }
        let last = self.now.frames - 1;
        Err(error(
            "unknown_frame",
            a.place(key),
            format!("There is no frame {f}; the last is {last}."),
            "Frames count from 0; add more with frame_add.",
        ))
    }

    fn grow_to(&mut self, a: &Args, frames: usize) -> Result<(), CommandError> {
        let [w, h] = self.now.size;
        if frames > FRAMES || frames * w * h > PIXELS {
            return Err(error(
                "too_many",
                a.spec.name,
                format!("{frames} frames of {w} by {h} pixels are too many."),
                format!("At most {FRAMES} frames and {} million pixels in all.", PIXELS >> 20),
            ));
        }
        let empty = self.empty();
        for l in &mut self.now.layers {
            l.cels.resize(frames.max(l.cels.len()), empty.clone());
        }
        self.now.frames = self.now.frames.max(frames);
        Ok(())
    }

    fn colour_word(&self, w: &str, a: &Args, key: &str) -> Result<Colour, CommandError> {
        hex(w).or_else(|| self.now.named.get(w).copied()).ok_or_else(|| {
            let mut e = error(
                "unknown_colour",
                a.place(key),
                format!("`{w}` is not a colour here."),
                "Write #rrggbb, or name it first with color_define.",
            );
            e.did_you_mean = did_you_mean(w, self.now.named.keys().map(String::as_str));
            e
        })
    }

    fn colour(&self, a: &Args, key: &str) -> Result<Option<Colour>, CommandError> {
        a.text(key).map(|w| self.colour_word(w, a, key)).transpose()
    }

    /// The inside and the outline a shape command asks for.
    #[allow(clippy::type_complexity)]
    fn look(&self, a: &Args) -> Result<(Option<Fill>, Option<(Colour, f32)>), CommandError> {
        let color = self.colour(a, "color")?;
        let stroke = self.colour(a, "stroke")?;
        if color.is_none() && stroke.is_none() {
            return Err(error(
                "missing_parameter",
                a.place("color"),
                format!("`{}` needs `color`, `stroke` or both.", a.spec.name),
                "Give one, such as color=#e04030.",
            ));
        }
        let to = self.colour(a, "to")?;
        let angle = a.number("angle").unwrap_or(90.0);
        let width = a.within("width", 0.01, 1000.0, 1.0)?;
        Ok((
            color.map(|color| Fill { color, to: to.map(|c| (c, angle)) }),
            stroke.map(|c| (c, width)),
        ))
    }

    fn draw(&mut self, a: &Args) -> Result<(), CommandError> {
        let layer = self.layer(a, "layer")?;
        let frame = self.frame_of(a, "frame")?;
        let every = a.switch("every");
        let name = a.spec.name;
        let pixel_only = matches!(
            name,
            "pixels"
                | "dots"
                | "fill"
                | "speckle"
                | "outline"
                | "symmetry"
                | "image"
                | "model"
                | "quantize"
                | "autotile"
        );
        if pixel_only && self.now.vector {
            return Err(error(
                "pixel_only",
                name,
                format!("`{name}` changes single pixels; this picture is made of shapes."),
                "Use rect, ellipse, polygon, path and line, or a canvas of kind=pixel.",
            ));
        }
        match name {
            "image" | "model" => return self.bring_in(a, layer, frame, every),
            "autotile" => return self.autotile(a, layer, frame),
            "quantize" if self.now.palette.is_empty() => {
                let n = a.count("colors").unwrap_or(16).clamp(2, 256);
                let pics = self.now.layers.iter().flat_map(|l| &l.cels).filter_map(|c| match c {
                    Cel::Pixels(p) => Some(&**p),
                    Cel::Shapes(_) => None,
                });
                let found = palette_of(pics, n);
                self.set_palette(found);
            }
            _ => {}
        }
        let frames = if every { 0..self.now.frames } else { frame..frame + 1 };
        for f in frames {
            let cel = match self.now.layers[layer].cels[f].clone() {
                Cel::Pixels(p) => {
                    let mut p = Arc::unwrap_or_clone(p);
                    self.draw_pixels(a, &mut p)?;
                    Cel::Pixels(Arc::new(p))
                }
                Cel::Shapes(s) => {
                    let mut s = Arc::unwrap_or_clone(s);
                    self.draw_shapes(a, &mut s)?;
                    Cel::Shapes(Arc::new(s))
                }
            };
            self.now.layers[layer].cels[f] = cel;
        }
        Ok(())
    }

    /// The outline of a shape command.
    fn path(&self, a: &Args) -> Result<Path, CommandError> {
        let nothing = |key: &str| {
            error(
                "nothing_drawn",
                a.place(key),
                "The shape has no size.",
                "Give it a size above 0.",
            )
        };
        let at = a.point("at").unwrap_or_default();
        match a.spec.name {
            "rect" => {
                let size = a.point("size").unwrap_or_default();
                if size.iter().any(|s| *s <= 0.0) {
                    return Err(nothing("size"));
                }
                shape::rounded_box(at, size, a.number("radius").unwrap_or(0.0))
                    .ok_or_else(|| nothing("size"))
            }
            "ellipse" => {
                let r = a.point("radius").unwrap_or_default();
                if r.iter().any(|s| *s <= 0.0) {
                    return Err(nothing("radius"));
                }
                shape::ellipse(a.point("center").unwrap_or_default(), r)
                    .ok_or_else(|| nothing("radius"))
            }
            "path" => shape::parse(a.text("d").unwrap_or_default(), &a.place("d")),
            name => {
                let points = a.points("points");
                let (need, closed) = if name == "line" { (2, false) } else { (3, true) };
                if points.len() < need {
                    return Err(error(
                        "too_few",
                        a.place("points"),
                        format!("`{name}` needs at least {need} points."),
                        "Give more: [x, y, x, y, …].",
                    ));
                }
                shape::polygon(&points, closed).ok_or_else(|| nothing("points"))
            }
        }
    }

    fn draw_shapes(&self, a: &Args, s: &mut Vec<Shape>) -> Result<(), CommandError> {
        let [w, h] = self.now.size.map(|v| v as f32);
        let change = |s: &mut Vec<Shape>, t: Transform| {
            *s = s.iter().filter_map(|x| x.changed(t)).collect();
        };
        match a.spec.name {
            "line" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                let width = a.within("width", 0.01, 1000.0, 1.0)?;
                s.push(Shape { path: self.path(a)?, fill: None, stroke: Some((c, width)) });
            }
            "rect" | "ellipse" | "polygon" | "path" => {
                let (fill, stroke) = self.look(a)?;
                s.push(Shape { path: self.path(a)?, fill, stroke });
            }
            "recolor" => {
                let (from, to) = self.two_colours(a)?;
                s.iter_mut().for_each(|x| x.recolour(from, to));
            }
            "clear" => s.clear(),
            "move" => {
                if a.switch("wrap") {
                    return Err(error(
                        "pixel_only",
                        a.place("wrap"),
                        "Shapes do not wrap round.",
                        "Leave `wrap` out.",
                    ));
                }
                let [x, y] = a.point("by").unwrap_or_default();
                change(s, Transform::from_translate(x, y));
            }
            "flip" => change(
                s,
                match a.pick("axis", &["x", "y"])? {
                    Some("x") => Transform::from_row(-1.0, 0.0, 0.0, 1.0, w, 0.0),
                    _ => Transform::from_row(1.0, 0.0, 0.0, -1.0, 0.0, h),
                },
            ),
            "turn" => {
                self.square(a)?;
                change(s, Transform::from_row(0.0, 1.0, -1.0, 0.0, w, 0.0));
            }
            other => unreachable!("{other} does not draw shapes"),
        }
        Ok(())
    }

    fn square(&self, a: &Args) -> Result<(), CommandError> {
        if self.now.size[0] == self.now.size[1] {
            return Ok(());
        }
        Err(error(
            "not_square",
            a.spec.name,
            "Only a square picture can be turned a quarter.",
            "Use a square canvas, or `flip`.",
        ))
    }

    fn two_colours(&self, a: &Args) -> Result<(Colour, Colour), CommandError> {
        Ok((self.colour(a, "from")?.unwrap_or_default(), self.colour(a, "to")?.unwrap_or_default()))
    }

    fn draw_pixels(&self, a: &Args, p: &mut Pic) -> Result<(), CommandError> {
        let whole = |[x, y]: [f32; 2]| [x.floor() as i32, y.floor() as i32];
        match a.spec.name {
            "pixels" => {
                let at = whole(a.point("at").unwrap_or_default());
                for (y, row) in a.text("rows").unwrap_or_default().split('/').enumerate() {
                    for (x, c) in row.trim().chars().enumerate() {
                        let c = match c {
                            '.' => continue,
                            '_' => [0; 4],
                            c => self.colour_word(&c.to_string(), a, "rows")?,
                        };
                        p.set(at[0] + x as i32, at[1] + y as i32, c);
                    }
                }
            }
            "dots" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                for at in a.points("points").into_iter().map(whole) {
                    p.set(at[0], at[1], c);
                }
            }
            "line" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                let width = a.within("width", 1.0, 256.0, 1.0)?.round() as i32;
                let points: Vec<[i32; 2]> = a.points("points").into_iter().map(whole).collect();
                // One point is a dot, so a press of the pencil is a line too.
                let ends = if points.len() == 1 { [points[0]; 2].to_vec() } else { points };
                for pair in ends.windows(2) {
                    for [x, y] in cells_between(pair[0], pair[1]) {
                        for dy in 0..width {
                            for dx in 0..width {
                                p.set(x + dx - width / 2, y + dy - width / 2, c);
                            }
                        }
                    }
                }
            }
            "rect" | "ellipse" | "polygon" | "path" => {
                let (fill, stroke) = self.look(a)?;
                stamp(p, self.path(a)?, fill, stroke);
            }
            "fill" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                let tolerance = a.count("tolerance").unwrap_or(0).min(255) as u8;
                p.pour(whole(a.point("at").unwrap_or_default()), c, tolerance);
            }
            "speckle" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                let amount = a.within("amount", 0.0, 1.0, 0.1)?;
                let seed = a.count("seed").unwrap_or(1) as u32;
                let w = p.w;
                for (i, px) in p.px.iter_mut().enumerate().filter(|(_, px)| px[3] > 0) {
                    if noise((i % w) as u32, (i / w) as u32, seed) < amount {
                        *px = c;
                    }
                }
            }
            "outline" => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                p.outline(c, a.switch("corners"));
            }
            "recolor" => {
                let (from, to) = self.two_colours(a)?;
                p.px.iter_mut().filter(|px| **px == from).for_each(|px| *px = to);
            }
            "clear" => *p = Pic::new(p.w, p.h),
            "move" => {
                let by = whole(a.point("by").unwrap_or_default());
                *p = p.moved(by, a.switch("wrap"));
            }
            "flip" => *p = p.flipped(a.pick("axis", &["x", "y"])? == Some("x")),
            "turn" => {
                self.square(a)?;
                *p = p.turned();
            }
            "symmetry" => {
                let m = p.flipped(true);
                for y in 0..p.h {
                    for x in p.w.div_ceil(2)..p.w {
                        p.px[y * p.w + x] = m.px[y * p.w + x];
                    }
                }
            }
            "quantize" => p.quantize(&self.now.palette),
            other => unreachable!("{other} draws but not here"),
        }
        Ok(())
    }

    /// `image` and `model`: pictures from the project, one a frame.
    fn bring_in(
        &mut self,
        a: &Args,
        layer: usize,
        frame: usize,
        every: bool,
    ) -> Result<(), CommandError> {
        let file = a.text("file").unwrap_or_default().to_string();
        let size = self.now.size;
        let wanted = if a.spec.name == "image" {
            Wanted::Image { file }
        } else {
            let turn = a.count("turn").unwrap_or(1).clamp(1, FRAMES);
            let yaw = a.number("yaw").unwrap_or(35.0);
            Wanted::Model {
                file,
                size,
                yaws: (0..turn).map(|i| yaw + 360.0 * i as f32 / turn as f32).collect(),
                pitch: a.within("pitch", -90.0, 90.0, 20.0)?,
                clip: a
                    .text("clip")
                    .map(|c| (c.to_string(), a.count("count").unwrap_or(8).clamp(1, FRAMES))),
                normal: a.pick("look", &["color", "normal"])? == Some("normal"),
            }
        };
        let Some(loader) = self.loader.clone() else {
            return Err(error(
                "no_project",
                a.spec.name,
                "Files of a project cannot be read here.",
                "Run the list inside a project.",
            ));
        };
        let failed =
            |m: String| error("bad_file", a.place("file"), m, "Give a file of the project.");
        let mut pics = loader(&wanted).map_err(failed)?;
        if let Some(cells) = a.point("cells") {
            let [c, r] = cells.map(|v| v as usize);
            let Some(sheet) = pics.first().filter(|s| c > 0 && r > 0 && s.w >= c && s.h >= r)
            else {
                return Err(failed("The sheet has fewer pixels than cells.".into()));
            };
            let (w, h) = (sheet.w / c, sheet.h / r);
            pics = (0..c * r)
                .map(|i| sheet.cut(((i % c) * w) as i32, ((i / c) * h) as i32, w, h))
                .collect();
        }
        if pics.is_empty() {
            return Err(failed("The file has no picture.".into()));
        }
        let at = a.point("at").unwrap_or_default().map(|v| v.floor() as i32);
        if let Some(s) = a.point("size") {
            if s.iter().any(|v| !(1.0..=SIDE).contains(v)) {
                return Err(error(
                    "out_of_range",
                    a.place("size"),
                    format!("A picture is 1 to {SIDE} pixels on each side."),
                    "Give a size such as [32, 32].",
                ));
            }
            for p in &mut pics {
                *p = p.scaled(s[0] as usize, s[1] as usize);
            }
        }
        let first = if every { 0 } else { frame };
        let count = if every && pics.len() == 1 { self.now.frames } else { pics.len() };
        self.grow_to(a, first + count)?;
        for i in 0..count {
            let pic = &pics[i % pics.len()];
            if let Cel::Pixels(p) = &mut self.now.layers[layer].cels[first + i] {
                Arc::make_mut(p).lay(pic, at, 1.0, Blend::Normal);
            }
        }
        Ok(())
    }

    fn autotile(&mut self, a: &Args, layer: usize, frame: usize) -> Result<(), CommandError> {
        let (base, edge) = (self.layer(a, "base")?, self.layer(a, "edge")?);
        let [w, h] = self.now.size;
        if w != h || w % 4 != 0 {
            return Err(error(
                "bad_tile",
                "autotile",
                "The canvas must be 4 by 4 tiles.",
                "For tiles of 16 pixels start with canvas size=[64, 64].",
            ));
        }
        if layer == base || layer == edge {
            return Err(error(
                "same_layer",
                "autotile",
                "The tiles would be drawn over their own drawings.",
                "Add a layer for the tiles: layer_add name=tiles.",
            ));
        }
        let t = w / 4;
        let corner = |l: usize| self.cel(l, frame, 1.0).cut(0, 0, t, t);
        let made = tiles::sixteen(&corner(base), &corner(edge));
        self.now.layers[layer].cels[frame] = Cel::Pixels(Arc::new(made));
        // The two drawings are the recipe, not part of the picture.
        self.now.layers[base].visible = false;
        self.now.layers[edge].visible = false;
        self.now.tile = Some(t);
        Ok(())
    }
}

/// The steps of a list: its lines that are commands.
pub fn steps(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// 4 × 4 ordered dither (Bayer), in sixteenths.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A shape with hard edges. The outline lies inside the shape, so a box of
/// 8 pixels stays 8 pixels wide; fades are dithered between their two
/// colours, so no new colours appear.
fn stamp(p: &mut Pic, path: Path, fill: Option<Fill>, stroke: Option<(Colour, f32)>) {
    let size = [p.w, p.h];
    let solid = |path: &Path, stroke: Option<(Colour, f32)>| {
        let fill = stroke.is_none().then_some(Fill { color: [255; 4], to: None });
        let s = Shape { path: path.clone(), fill, stroke };
        shape::draw_all([&s].into_iter(), size, 1.0, false)
    };
    let inside = solid(&path, None);
    if let Some(f) = fill {
        let b = path.bounds();
        for (i, px) in p.px.iter_mut().enumerate().filter(|(i, _)| inside.px[*i][3] > 0) {
            let (x, y) = (i % size[0], i / size[0]);
            *px = match f.to {
                Some((to, angle)) => {
                    let (s, c) = angle.to_radians().sin_cos();
                    let half = (b.width() * c.abs() + b.height() * s.abs()) / 2.0;
                    let (mx, my) = ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
                    let along = (x as f32 + 0.5 - mx) * c + (y as f32 + 0.5 - my) * s;
                    // A little past both ends, so each end is one solid colour.
                    let t = 0.5 + along / half.max(0.001) / 2.0 * 1.125;
                    let step = (f32::from(BAYER[y % 4][x % 4]) + 0.5) / 16.0;
                    if t > step { to } else { f.color }
                }
                None => f.color,
            };
        }
    }
    let Some((c, width)) = stroke else { return };
    let closed = path.segments().last() == Some(tiny_skia::PathSegment::Close);
    if !closed {
        // An open line has no inside to keep to.
        let line = solid(&path, Some(([255; 4], width.max(1.0))));
        for (px, l) in p.px.iter_mut().zip(&line.px) {
            if l[3] > 0 {
                *px = c;
            }
        }
        return;
    }
    let mut left = inside;
    for _ in 0..width.round().max(1.0) as usize {
        let before = left.clone();
        let full = |x: i32, y: i32| before.get(x, y).is_some_and(|q| q[3] > 0);
        // The canvas's own border is not an edge of the shape.
        let open = |x: i32, y: i32| before.get(x, y).is_some() && !full(x, y);
        for y in 0..size[1] as i32 {
            for x in 0..size[0] as i32 {
                if full(x, y)
                    && (open(x - 1, y)
                        || open(x + 1, y)
                        || open(x, y - 1)
                        || open(x, y + 1)
                        || on_border(&path, x, y))
                {
                    p.set(x, y, c);
                    left.set(x, y, [0; 4]);
                }
            }
        }
    }
}

/// A pixel at the canvas's border that is also the shape's outermost one.
fn on_border(path: &Path, x: i32, y: i32) -> bool {
    let b = path.bounds();
    let near = |edge: f32, at: i32| (edge - at as f32).abs() < 0.51;
    (x == 0 && near(b.left(), 0))
        || (y == 0 && near(b.top(), 0))
        || near(b.right(), x + 1) && b.right().fract() == 0.0
        || near(b.bottom(), y + 1) && b.bottom().fract() == 0.0
}

/// The same number from 0 to 1 for the same place and seed, everywhere.
fn noise(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1 << 24) as f32
}
