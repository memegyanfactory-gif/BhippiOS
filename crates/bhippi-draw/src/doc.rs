//! The document: layers, frames, colours and clips, changed only by
//! commands. The commands are the saved form; undo takes the last one back.

use std::collections::BTreeMap;
use std::sync::Arc;

use bhippi_geom::CommandError;
use bhippi_geom::command::did_you_mean;
use tiny_skia::{Path, Rect, Transform};

use crate::args::{Args, error, hex};
use crate::parts::{Map, Part, Placed, Pose, bend, near, slim, wide};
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
/// Pixels the kept states of a big picture may hold; at least four are kept.
const HELD: usize = 16 << 20;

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

impl Cel {
    pub fn is_empty(&self) -> bool {
        match self {
            Cel::Pixels(p) => p.is_empty(),
            Cel::Shapes(s) => s.is_empty(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
    /// One a frame; a part has the same one in all of them.
    pub cels: Vec<Cel>,
    /// It has a joint and turns about it.
    pub part: Option<Part>,
}

/// What a picture is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Medium {
    /// Hard pixels.
    #[default]
    Pixel,
    /// Pixels with soft edges.
    Paint,
    /// Shapes, sharp at any size.
    Vector,
}

pub const MEDIA: [&str; 3] = ["pixel", "paint", "vector"];

/// A picture shown under the drawing, to draw after. Never in the result.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub file: String,
    pub pic: Arc<Pic>,
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub opacity: f32,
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
    medium: Medium,
    palette: Vec<Colour>,
    named: BTreeMap<String, Colour>,
    layers: Vec<Layer>,
    frames: usize,
    clips: Vec<Clip>,
    tile: Option<usize>,
    /// For one frame, or for every other one.
    references: BTreeMap<Option<usize>, Reference>,
    /// Where the next command draws.
    layer: usize,
    frame: usize,
}

impl State {
    fn index(&self, layer: &str) -> Option<usize> {
        self.layers.iter().position(|l| l.name == layer)
    }

    /// The layer a part hangs on.
    fn hangs_on(&self, layer: usize) -> Option<usize> {
        self.index(self.layers.get(layer)?.part.as_ref()?.on.as_ref()?)
    }

    /// From a layer's resting place to where it stands in a frame, with all
    /// it hangs on. A layer without a joint stays.
    fn standing(&self, layer: usize, frame: usize) -> Map {
        let (mut map, mut at) = (Map::STAY, Some(layer));
        // Parts never hang on themselves, so this ends.
        while let Some(i) = at {
            let Some(p) = self.layers.get(i).and_then(|l| l.part.as_ref()) else { break };
            map = p.map(p.pose(frame, self.frames)).after(map);
            at = self.hangs_on(i);
        }
        map
    }
}

fn transform(m: Map) -> Transform {
    let [a, b, c, d, e, f] = m.0.map(|v| v as f32);
    Transform::from_row(a, b, c, d, e, f)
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
        let kept = match self.now.medium {
            Medium::Vector => KEPT,
            _ => (HELD / (self.now.size[0] * self.now.size[1]).max(1)).clamp(4, KEPT),
        };
        if let Some(old) = self.done.len().checked_sub(kept + 1) {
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
        let line = self.done.last()?.0.clone();
        self.keep(self.done.len() - 1);
        Some(line)
    }

    /// Goes back to the first `n` commands.
    pub fn keep(&mut self, n: usize) {
        let Some(step) = self.done.get_mut(n) else { return };
        if let Some(s) = step.1.take() {
            self.now = s;
            self.done.truncate(n);
            return;
        }
        let mut again = Self::new(self.loader.clone());
        for (l, _) in &self.done[..n] {
            // It ran before, on the same state.
            let _ = again.run(l);
        }
        *self = again;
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
    pub fn medium(&self) -> Medium {
        self.now.medium
    }
    pub fn is_vector(&self) -> bool {
        self.now.medium == Medium::Vector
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

    /// The picture shown under a frame.
    pub fn reference(&self, frame: usize) -> Option<&Reference> {
        let all = &self.now.references;
        all.get(&Some(frame)).or_else(|| all.get(&None)).filter(|r| r.opacity > 0.0)
    }

    /// Every part as it stands in a frame.
    pub fn placed(&self, frame: usize) -> Vec<Placed> {
        let one = |(i, l): (usize, &Layer)| {
            let p = l.part.as_ref()?;
            let map = self.now.standing(i, frame);
            let put = |v| slim(map.put(wide(v)));
            Some(Placed {
                name: l.name.clone(),
                on: p.on.clone(),
                joint: put(p.joint),
                tip: p.tip.map(put),
                turn: map.0[1].atan2(map.0[0]).to_degrees() as f32,
            })
        };
        self.now.layers.iter().enumerate().filter_map(one).collect()
    }

    fn shown(&self, layer: usize, frame: usize) -> bool {
        let part = self.now.layers.get(layer).and_then(|l| l.part.as_ref());
        part.is_none_or(|p| p.pose(frame, self.now.frames).shown)
    }

    /// The shapes of one layer as they stand in a frame; none for pixels.
    pub fn shapes(&self, layer: usize, frame: usize) -> Vec<Shape> {
        let cel = self.now.layers.get(layer).and_then(|l| l.cels.get(frame));
        let Some(Cel::Shapes(s)) = cel.filter(|_| self.shown(layer, frame)) else {
            return Vec::new();
        };
        match self.now.standing(layer, frame) {
            Map::STAY => s.to_vec(),
            map => s.iter().filter_map(|x| x.changed(transform(map))).collect(),
        }
    }

    /// One layer of one frame, as pixels, where it stands in that frame.
    pub fn cel(&self, layer: usize, frame: usize, scale: f32) -> Pic {
        let size = self.now.size.map(|s| ((s as f32 * scale).round() as usize).max(1));
        let cel = self.now.layers.get(layer).and_then(|l| l.cels.get(frame));
        match cel.filter(|_| self.shown(layer, frame)) {
            Some(Cel::Pixels(p)) => {
                let moved = match self.now.standing(layer, frame) {
                    Map::STAY => None,
                    map => Some(p.warped(map, p.w, p.h, self.now.medium == Medium::Pixel)),
                };
                match moved {
                    Some(m) if scale == 1.0 => m,
                    None if scale == 1.0 => (**p).clone(),
                    m => m.as_ref().unwrap_or(p).scaled(size[0], size[1]),
                }
            }
            Some(Cel::Shapes(_)) => {
                shape::draw_all(self.shapes(layer, frame).iter(), size, scale, true)
            }
            None => Pic::new(size[0], size[1]),
        }
    }

    /// A layer's drawing in its resting place, one pixel for one.
    pub fn at_rest(&self, layer: usize) -> Pic {
        let [w, h] = self.now.size;
        match self.now.layers.get(layer).and_then(|l| l.cels.first()) {
            Some(Cel::Pixels(p)) => (**p).clone(),
            Some(Cel::Shapes(s)) => shape::draw_all(s.iter(), [w, h], 1.0, true),
            None => Pic::new(w, h),
        }
    }

    /// The reference of a frame with the drawing over it, the drawing as
    /// solid as `drawn` says (0 to 1).
    pub fn over_reference(&self, frame: usize, scale: f32, drawn: f32) -> Option<Pic> {
        let r = self.reference(frame)?;
        let [w, h] = self.now.size.map(|s| ((s as f32 * scale).round() as usize).max(1));
        let size = [r.size[0] / r.pic.w as f32, r.size[1] / r.pic.h as f32];
        let put =
            Map::about([0.0; 2], wide(r.at.map(|v| v * scale)), 0.0, wide(size.map(|v| v * scale)));
        let mut out = Pic::new(w, h);
        out.lay(&r.pic.warped(put, w, h, false), [0, 0], r.opacity, Blend::Normal);
        out.lay(&self.frame(frame, scale), [0, 0], drawn, Blend::Normal);
        Some(out)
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
                self.now.layers.insert(at, new_layer(&name, cels));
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
                    // What hangs on it keeps hanging on it.
                    let old = std::mem::replace(&mut self.now.layers[i].name, n.into());
                    for p in self.now.layers.iter_mut().filter_map(|l| l.part.as_mut()) {
                        if p.on.as_ref() == Some(&old) {
                            p.on = Some(n.into());
                        }
                    }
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
                let gone = self.now.layers.remove(i);
                // What hung on it now hangs on what it hung on.
                let up = gone.part.and_then(|p| p.on);
                for p in self.now.layers.iter_mut().filter_map(|l| l.part.as_mut()) {
                    if p.on.as_ref() == Some(&gone.name) {
                        p.on.clone_from(&up);
                    }
                }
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
                    if let Some(p) = &mut l.part {
                        p.poses = without(std::mem::take(&mut p.poses), f);
                    }
                }
                let all = std::mem::take(&mut self.now.references);
                let (one, own): (BTreeMap<_, _>, BTreeMap<_, _>) =
                    all.into_iter().partition(|(at, _)| at.is_none());
                let own = own.into_iter().filter_map(|(at, r)| Some((at?, r))).collect();
                let own = without(own, f).into_iter().map(|(at, r)| (Some(at), r));
                self.now.references = one.into_iter().chain(own).collect();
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
            "part" => self.joint(a)?,
            "pose" => {
                let i = self.layer(a, "layer")?;
                let frame = self.frame_of(a, "frame")?;
                let now = self.part(a, i)?.pose(frame, self.now.frames);
                let pose = Pose {
                    turn: a.number("turn").unwrap_or(now.turn),
                    by: a.point("by").unwrap_or(now.by),
                    size: a.within("size", 0.01, 100.0, now.size)?,
                    shown: if a.text("show").is_some() { a.switch("show") } else { now.shown },
                };
                self.set_pose(i, frame, pose);
            }
            "poses" => self.poses(a)?,
            "reach" => self.reach(a)?,
            "reference" => {
                let frame = match a.text("frame") {
                    Some(_) => Some(self.frame_of(a, "frame")?),
                    None => None,
                };
                let file = a.text("file").unwrap_or_default().to_string();
                let opacity = a.within("opacity", 0.0, 1.0, 0.5)?;
                let pic = self.load(a, &Wanted::Image { file: file.clone() })?.swap_remove(0);
                let [w, h] = [pic.w as f32, pic.h as f32];
                let fit = (self.now.size[0] as f32 / w).min(self.now.size[1] as f32 / h);
                let size = a.point("size").unwrap_or([w * fit, h * fit]);
                if size.iter().any(|v| !(1.0..=4.0 * SIDE).contains(v)) {
                    return Err(self.bad_size(a));
                }
                let at = a.point("at").unwrap_or_default();
                let r = Reference { file, pic: Arc::new(pic), at, size, opacity };
                self.now.references.insert(frame, r);
            }
            other => unreachable!("{other} is in COMMANDS but not here"),
        }
        Ok(())
    }

    // ----- parts -----

    fn part(&self, a: &Args, layer: usize) -> Result<&Part, CommandError> {
        let l = &self.now.layers[layer];
        l.part.as_ref().ok_or_else(|| {
            error(
                "no_joint",
                a.place("layer"),
                format!("`{}` has no joint yet.", l.name),
                format!("Give it one: part layer={} joint=[x, y].", l.name),
            )
        })
    }

    fn set_pose(&mut self, layer: usize, frame: usize, pose: Pose) {
        if let Some(p) = &mut self.now.layers[layer].part {
            p.poses.insert(frame, pose);
        }
    }

    /// `part`: a layer gets its joint, and one drawing for all frames.
    fn joint(&mut self, a: &Args) -> Result<(), CommandError> {
        let i = self.layer(a, "layer")?;
        let on = match a.text("on") {
            Some(_) => Some(self.layer(a, "on")?),
            None => None,
        };
        let mut up = on;
        while let Some(k) = up {
            if k == i {
                return Err(error(
                    "hangs_on_itself",
                    a.place("on"),
                    format!("`{}` would hang on itself.", self.now.layers[i].name),
                    "Hang the hand on the arm and the arm on the body, not the other way round.",
                ));
            }
            up = self.now.hangs_on(k);
        }
        let on = on.map(|k| self.now.layers[k].name.clone());
        let l = &mut self.now.layers[i];
        let drawn = l.cels.iter().find(|c| !c.is_empty()).or(l.cels.first()).cloned();
        if let Some(one) = drawn {
            if l.cels.iter().any(|c| !c.is_empty() && *c != one) {
                return Err(error(
                    "many_drawings",
                    a.place("layer"),
                    format!(
                        "`{}` is drawn differently in some frames; a part has one drawing.",
                        l.name
                    ),
                    "Draw the part on a layer of its own, in its resting place.",
                ));
            }
            l.cels.fill(one);
        }
        let poses = l.part.take().map(|p| p.poses).unwrap_or_default();
        l.part = Some(Part {
            joint: a.point("joint").unwrap_or_default(),
            on,
            tip: a.point("tip"),
            cycle: a.switch("cycle"),
            poses,
        });
        Ok(())
    }

    /// `poses`: how a part stands in many frames.
    fn poses(&mut self, a: &Args) -> Result<(), CommandError> {
        let i = self.layer(a, "layer")?;
        let (cycle, frames) = (self.part(a, i)?.cycle, self.now.frames);
        let from = if a.text("from").is_some() { self.frame_of(a, "from")? } else { 0 };
        let (turns, by) = (a.numbers("turns"), a.points("by"));
        if !by.is_empty() && by.len() != turns.len() {
            return Err(error(
                "wrong_count",
                a.place("by"),
                format!("There are {} turns and {} moves.", turns.len(), by.len()),
                "Give one pair [x, y] for each turn.",
            ));
        }
        let n = turns.len();
        let apart = match a.count("step") {
            Some(s) => s as f32,
            None if cycle => frames as f32 / n as f32,
            None => (frames - 1 - from) as f32 / (n - 1).max(1) as f32,
        };
        let last = (apart * (n - 1) as f32).round() as usize + if cycle { 0 } else { from };
        if (n > 1 && apart < 1.0) || last >= frames {
            return Err(error(
                "too_many",
                a.place("turns"),
                format!("{n} poses do not fit into {frames} frames."),
                "Add frames first with frame_add, or give a smaller `step`.",
            ));
        }
        if let Some(p) = &mut self.now.layers[i].part {
            p.poses = (0..n)
                .map(|k| {
                    let f = (from + (apart * k as f32).round() as usize) % frames;
                    let by = by.get(k).copied().unwrap_or_default();
                    (f, Pose { turn: turns[k], by, ..Pose::default() })
                })
                .collect();
        }
        Ok(())
    }

    /// `reach`: two parts turned so that the tip of the lower lies on a point.
    fn reach(&mut self, a: &Args) -> Result<(), CommandError> {
        let i = self.layer(a, "layer")?;
        let (frame, frames) = (self.frame_of(a, "frame")?, self.now.frames);
        let side = a.pick("bend", &["left", "right", "up", "down"])?;
        let low = self.part(a, i)?;
        let name = &self.now.layers[i].name;
        let up = self.now.hangs_on(i).filter(|k| self.now.layers[*k].part.is_some());
        let (Some(tip), Some(k)) = (low.tip, up) else {
            return Err(error(
                "cannot_reach",
                a.place("layer"),
                format!("`{name}` needs a tip, and a part it hangs on."),
                format!("Such as: part layer={name} joint=[elbow] tip=[hand] on=upper_arm."),
            ));
        };
        let top = self.part(a, k)?;
        let (l, u) = (low.pose(frame, frames), top.pose(frame, frames));
        let under = self.now.hangs_on(k).map_or(Map::STAY, |b| self.now.standing(b, frame));
        let to = wide(a.point("to").unwrap_or_default());
        let part = |p: [f32; 2], q: [f32; 2], size: f32| {
            [f64::from((q[0] - p[0]) * size), f64::from((q[1] - p[1]) * size)]
        };
        let elbow = [low.joint[0] + l.by[0], low.joint[1] + l.by[1]];
        let from = [top.joint[0] + u.by[0], top.joint[1] + u.by[1]];
        let both = bend(
            part(top.joint, elbow, u.size),
            part(low.joint, tip, u.size * l.size),
            wide(from),
            under.back().unwrap_or(Map::STAY).put(to),
        )
        .map_err(|[d, near, most]| {
            error(
                "out_of_reach",
                a.place("to"),
                format!(
                    "The tip of `{name}` can be {near:.1} to {most:.1} from the joint of `{}`; this point is {d:.1} away.",
                    self.now.layers[k].name
                ),
                "Give a nearer point, or move the body with `pose by`.",
            )
        })?;
        let far = |b: &crate::parts::Bent| {
            let [x, y] = under.put(b.elbow);
            match side {
                Some("left") => x,
                Some("right") => -x,
                Some("up") => y,
                Some(_) => -y,
                None => {
                    (near(b.upper, f64::from(u.turn)) - f64::from(u.turn)).abs()
                        + (near(b.lower, f64::from(l.turn)) - f64::from(l.turn)).abs()
                }
            }
        };
        let best = if far(&both[0]) <= far(&both[1]) { both[0] } else { both[1] };
        let upper = near(best.upper, f64::from(u.turn)) as f32;
        let lower = near(best.lower, f64::from(l.turn)) as f32;
        self.set_pose(k, frame, Pose { turn: upper, ..u });
        self.set_pose(i, frame, Pose { turn: lower, ..l });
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
        self.now.medium = match a.pick("kind", &MEDIA)? {
            Some("vector") => Medium::Vector,
            Some("paint") => Medium::Paint,
            _ => Medium::Pixel,
        };
        self.now.size = [w as usize, h as usize];
        self.now.frames = 1;
        let cels = vec![self.empty()];
        self.now.layers.push(new_layer("main", cels));
        Ok(())
    }

    fn empty(&self) -> Cel {
        if self.is_vector() {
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
            // A part has its drawing in every frame.
            let new = l.part.as_ref().and(l.cels.first()).unwrap_or(&empty).clone();
            l.cels.resize(frames.max(l.cels.len()), new);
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
            color.map(|color| Fill { color, to: to.map(|c| (c, angle)), ends: None }),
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
        if pixel_only && self.is_vector() {
            return Err(error(
                "pixel_only",
                name,
                format!("`{name}` changes single pixels; this picture is made of shapes."),
                "Use rect, circle, curve, path and the like, or a canvas of kind=paint or pixel.",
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
        let one = self.now.layers[layer].part.is_some();
        let frames = if every && !one { 0..self.now.frames } else { frame..frame + 1 };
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
            if one {
                self.now.layers[layer].cels.fill(cel);
            } else {
                self.now.layers[layer].cels[f] = cel;
            }
        }
        Ok(())
    }

    fn bad_size(&self, a: &Args) -> CommandError {
        error(
            "out_of_range",
            a.place("size"),
            format!("A picture is 1 to {SIDE} pixels on each side."),
            "Give a size such as [32, 32].",
        )
    }

    /// Where `rotate` and `scale` put things.
    fn map_of(&self, a: &Args) -> Result<Map, CommandError> {
        let around = a.point("around").unwrap_or(self.now.size.map(|v| v as f32 / 2.0));
        let around = wide(around);
        if a.spec.name == "rotate" {
            let turn = f64::from(a.number("by").unwrap_or(0.0));
            return Ok(Map::about(around, around, turn, [1.0; 2]));
        }
        let by = a.point("by").unwrap_or([1.0; 2]);
        if by.iter().any(|v| !(0.01..=100.0).contains(v)) {
            return Err(error(
                "out_of_range",
                a.place("by"),
                "A picture is made 0.01 to 100 times its size.",
                "Give two numbers above 0, such as [1.5, 1.5]; `flip` mirrors.",
            ));
        }
        Ok(Map::about(around, around, 0.0, wide(by)))
    }

    /// The outline of a shape command. A line that ends somewhere has no
    /// inside, so a colour for it alone is a mistake.
    fn path(&self, a: &Args) -> Result<Path, CommandError> {
        let open = match a.spec.name {
            "arc" => !a.switch("pie"),
            "curve" => !a.switch("closed"),
            _ => false,
        };
        if open && a.text("stroke").is_none() {
            let close = if a.spec.name == "arc" { "pie" } else { "closed" };
            return Err(error(
                "open_line",
                a.place("color"),
                format!("This {} is a line, and `color` fills an inside.", a.spec.name),
                format!("Write stroke=… for the colour of the line, or {close}=true."),
            ));
        }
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
            name @ ("circle" | "arc" | "star") => {
                let c = a.point("center").unwrap_or_default();
                let r = a.number("radius").unwrap_or(0.0);
                if r <= 0.0 {
                    return Err(nothing("radius"));
                }
                match name {
                    "circle" => shape::ellipse(c, [r; 2]),
                    "arc" => {
                        let start = a.number("start").unwrap_or(0.0);
                        let mut end = a.number("end").unwrap_or(0.0);
                        if end < start {
                            // Clockwise over the top: from 270 to 90.
                            end += ((start - end) / 360.0).ceil() * 360.0;
                        }
                        if end - start < 1e-3 {
                            return Err(nothing("end"));
                        }
                        shape::arc(c, r, start, end, a.switch("pie"))
                    }
                    _ => {
                        let inner = a.number("inner");
                        let n = a.count("points").unwrap_or(0);
                        if !(3..=360).contains(&n) || inner.is_some_and(|i| i <= 0.0) {
                            return Err(error(
                                "out_of_range",
                                a.place("points"),
                                "A star has 3 to 360 points and an inner radius above 0.",
                                "Such as points=5 radius=10 inner=4.",
                            ));
                        }
                        shape::star(c, r, inner, n, a.number("turn").unwrap_or(-90.0))
                    }
                }
                .ok_or_else(|| nothing("radius"))
            }
            "path" => shape::parse(a.text("d").unwrap_or_default(), &a.place("d")),
            "text" => {
                let (words, size) = (a.text("text").unwrap_or_default(), a.number("size"));
                let size = size.filter(|s| *s > 0.0).ok_or_else(|| nothing("size"))?;
                let wide = shape::text_width(words, size);
                let left = match a.pick("align", &["left", "center", "right"])? {
                    Some("center") => at[0] - wide / 2.0,
                    Some("right") => at[0] - wide,
                    _ => at[0],
                };
                shape::text([left, at[1]], words, size).ok_or_else(|| nothing("text"))
            }
            name => {
                let points = a.points("points");
                let closed = name == "polygon" || a.switch("closed");
                let need = if closed { 3 } else { 2 };
                if points.len() < need {
                    return Err(error(
                        "too_few",
                        a.place("points"),
                        format!("`{name}` needs at least {need} points."),
                        "Give more: [x, y, x, y, …].",
                    ));
                }
                if name == "curve" {
                    return shape::curve(&points, closed).ok_or_else(|| nothing("points"));
                }
                shape::polygon(&points, closed).ok_or_else(|| nothing("points"))
            }
        }
    }

    /// The middle and radius of a round shape command.
    fn round(a: &Args) -> Option<[[f32; 2]; 2]> {
        let r = match a.spec.name {
            "circle" => [a.number("radius")?; 2],
            "ellipse" => a.point("radius")?,
            _ => return None,
        };
        Some([a.point("center")?, r])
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
            name if SHAPES.contains(&name) => {
                let (fill, stroke) = self.look(a)?;
                s.push(Shape { path: self.path(a)?, fill, stroke });
            }
            "rotate" | "scale" => change(s, transform(self.map_of(a)?)),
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
        let soft = self.now.medium == Medium::Paint;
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
            "line" if soft => {
                let c = self.colour(a, "color")?.unwrap_or_default();
                let width = a.within("width", 0.01, 1000.0, 1.0)?;
                shape::brush(
                    p,
                    &Shape { path: self.path(a)?, fill: None, stroke: Some((c, width)) },
                );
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
            name if SHAPES.contains(&name) => {
                let (fill, stroke) = self.look(a)?;
                let path = self.path(a)?;
                if soft {
                    shape::brush(p, &Shape { path, fill, stroke });
                } else {
                    stamp(p, &path, Self::round(a), fill, stroke);
                }
            }
            "rotate" | "scale" => *p = p.warped(self.map_of(a)?, p.w, p.h, !soft),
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
        let mut pics = self.load(a, &wanted)?;
        let failed = |m: String| bad_file(a, m);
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
        let one = self.now.layers[layer].part.is_some();
        if one && pics.len() > 1 {
            return Err(error(
                "many_drawings",
                a.spec.name,
                format!("These are {} pictures; a part has one drawing.", pics.len()),
                "Bring them in on a layer without a joint.",
            ));
        }
        let at = a.point("at").unwrap_or_default().map(|v| v.floor() as i32);
        if let Some(s) = a.point("size") {
            if s.iter().any(|v| !(1.0..=SIDE).contains(v)) {
                return Err(self.bad_size(a));
            }
            for p in &mut pics {
                *p = p.scaled(s[0] as usize, s[1] as usize);
            }
        }
        let first = if every { 0 } else { frame };
        let count = if every && pics.len() == 1 && !one { self.now.frames } else { pics.len() };
        self.grow_to(a, first + count)?;
        for i in 0..count {
            let pic = &pics[i % pics.len()];
            if let Cel::Pixels(p) = &mut self.now.layers[layer].cels[first + i] {
                Arc::make_mut(p).lay(pic, at, 1.0, Blend::Normal);
            }
        }
        if one {
            let drawn = self.now.layers[layer].cels[first].clone();
            self.now.layers[layer].cels.fill(drawn);
        }
        Ok(())
    }

    /// Gets a file of the project; at least one picture.
    fn load(&self, a: &Args, wanted: &Wanted) -> Result<Vec<Pic>, CommandError> {
        let Some(loader) = &self.loader else {
            return Err(error(
                "no_project",
                a.spec.name,
                "Files of a project cannot be read here.",
                "Run the list inside a project.",
            ));
        };
        let mut pics = loader(wanted).map_err(|m| bad_file(a, m))?;
        pics.retain(|p| p.w > 0 && p.h > 0);
        if pics.is_empty() {
            return Err(bad_file(a, "The file has no picture.".into()));
        }
        Ok(pics)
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

/// The commands that draw an outline from [`DrawDoc::path`].
const SHAPES: [&str; 9] =
    ["rect", "ellipse", "circle", "arc", "curve", "star", "polygon", "path", "text"];

fn new_layer(name: &str, cels: Vec<Cel>) -> Layer {
    let name = name.into();
    Layer { name, visible: true, opacity: 1.0, blend: Blend::Normal, cels, part: None }
}

fn bad_file(a: &Args, m: String) -> CommandError {
    error("bad_file", a.place("file"), m, "Give a file of the project.")
}

/// What was kept for frames, once frame `f` is gone.
fn without<T>(all: BTreeMap<usize, T>, f: usize) -> BTreeMap<usize, T> {
    all.into_iter().filter(|(k, _)| *k != f).map(|(k, v)| (k - usize::from(k > f), v)).collect()
}

/// The pixels of a picture that a shape covers: a box of them, one pixel
/// larger than the shape and the picture hold.
struct Mask {
    at: [i32; 2],
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Mask {
    fn room(b: Rect, p: &Pic) -> ([i32; 2], [usize; 2]) {
        let edge = |v: f32, far: usize| (v as i32).clamp(-1, far as i32 + 1);
        let at = [edge(b.left().floor() - 1.0, p.w), edge(b.top().floor() - 1.0, p.h)];
        let end = [edge(b.right().ceil() + 1.0, p.w), edge(b.bottom().ceil() + 1.0, p.h)];
        (at, [(end[0] - at[0]).max(0) as usize, (end[1] - at[1]).max(0) as usize])
    }

    fn of(path: &Path, p: &Pic) -> Self {
        let (at, [w, h]) = Self::room(path.bounds(), p);
        Self { at, w, h, on: shape::inside(path, at, [w, h]) }
    }

    /// A circle or ellipse by its own formula: the same on all sides.
    fn round(path: &Path, [c, r]: [[f32; 2]; 2], p: &Pic) -> Self {
        let (at, [w, h]) = Self::room(path.bounds(), p);
        let off = |i: usize, k: usize| {
            let v = (i as f64 + f64::from(at[k]) + 0.5 - f64::from(c[k])) / f64::from(r[k]);
            v * v
        };
        let within = |i: usize| off(i % w, 0) + off(i / w, 1) <= 1.0 + 1e-6;
        let on = (0..w * h).map(|i| r.iter().all(|r| *r > 0.0) && within(i)).collect();
        Self { at, w, h, on }
    }

    fn has(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x - self.at[0], y - self.at[1]);
        x >= 0
            && y >= 0
            && (x as usize) < self.w
            && (y as usize) < self.h
            && self.on[y as usize * self.w + x as usize]
    }

    fn cells(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        let place = |i: usize| [self.at[0] + (i % self.w) as i32, self.at[1] + (i / self.w) as i32];
        self.on.iter().enumerate().filter(|(_, on)| **on).map(move |(i, _)| place(i))
    }
}

/// A shape with hard edges: a pixel belongs to it when its middle lies
/// inside. The outline lies inside the shape, so a box of 8 pixels stays 8
/// pixels wide; fades are dithered between their two colours, so no new
/// colours appear.
fn stamp(
    p: &mut Pic,
    path: &Path,
    round: Option<[[f32; 2]; 2]>,
    fill: Option<Fill>,
    stroke: Option<(Colour, f32)>,
) {
    let area = round.map_or_else(|| Mask::of(path, p), |r| Mask::round(path, r, p));
    if let Some(f) = fill {
        let b = path.bounds();
        for [x, y] in area.cells() {
            let c = match f.to {
                Some((to, angle)) => {
                    let (s, c) = angle.to_radians().sin_cos();
                    let half = (b.width() * c.abs() + b.height() * s.abs()) / 2.0;
                    let (mx, my) = ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
                    let along = (x as f32 + 0.5 - mx) * c + (y as f32 + 0.5 - my) * s;
                    // A little past both ends, so each end is one solid colour.
                    let t = 0.5 + along / half.max(0.001) / 2.0 * 1.125;
                    let cell = BAYER[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize];
                    if t > (f32::from(cell) + 0.5) / 16.0 { to } else { f.color }
                }
                None => f.color,
            };
            p.set(x, y, c);
        }
    }
    let Some((c, width)) = stroke else { return };
    // Thinner than a pixel and a half is one pixel.
    let thin = width < 1.5;
    if path.segments().last() != Some(tiny_skia::PathSegment::Close) {
        // An open line has no inside to keep to.
        if thin {
            shape::thin(path, [p.w, p.h]).into_iter().for_each(|[x, y]| p.set(x, y, c));
        } else if let Some(band) = shape::band(path, width, 1.0) {
            Mask::of(&band, p).cells().for_each(|[x, y]| p.set(x, y, c));
        }
        return;
    }
    let ring: Vec<[i32; 2]> = if thin {
        let open = |[x, y]: [i32; 2]| {
            [[x - 1, y], [x + 1, y], [x, y - 1], [x, y + 1]].iter().any(|n| !area.has(n[0], n[1]))
        };
        area.cells().filter(|c| open(*c)).collect()
    } else if let Some([m, r]) = round {
        let inner = Mask::round(path, [m, r.map(|r| r - width)], p);
        area.cells().filter(|[x, y]| !inner.has(*x, *y)).collect()
    } else {
        // The half of a line of twice the width that lies inside.
        let Some(band) = shape::band(path, width * 2.0, 1.0) else { return };
        let band = Mask::of(&band, p);
        area.cells().filter(|[x, y]| band.has(*x, *y)).collect()
    };
    ring.into_iter().for_each(|[x, y]| p.set(x, y, c));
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
