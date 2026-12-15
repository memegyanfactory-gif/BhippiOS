//! The layer stack (engine plan §10.3, task G3.10): fill and image layers,
//! folders, masks on anything, and a blend mode and opacity per channel.
//!
//! A [`TextureSet`] holds one image per [`Channel`]. The stack starts from
//! the channels' defaults and applies its layers bottom to top. For each
//! layer, enabled channel and texel:
//!
//! `out = dst + (blend(dst, src) − dst) · mask · opacity · channel opacity`
//!
//! A folder blends its layers onto what is below it, then mixes that result
//! in by its own mask and opacity (its channels have no blend mode).
//!
//! Base colour and emissive are display-encoded (sRGB), as the files hold
//! them; every other channel is plain data.
//!
//! with `blend` per component (`a` = below, `b` = layer, both in [0, 1]):
//!
//! | Mode | `blend(a, b)` |
//! |---|---|
//! | Normal | `b` |
//! | Multiply | `a·b` |
//! | Screen | `1 − (1 − a)(1 − b)` |
//! | Overlay | `a < 0.5 ? 2ab : 1 − 2(1 − a)(1 − b)` |
//! | SoftLight | `(1 − 2b)a² + 2ba` (Pegtop) |
//! | Add | `min(a + b, 1)` |
//! | Subtract | `max(a − b, 0)` |
//! | Darken | `min(a, b)` |
//! | Lighten | `max(a, b)` |
//! | Difference | `abs(a − b)` |
//! | LinearBurn | `max(a + b − 1, 0)` |
//! | Disabled | `a` (the channel is left alone) |
//!
//! The normal channel is decoded to a vector after blending and
//! renormalised, so mixed normals stay unit length; its extra mode
//! [`BlendMode::NormalDetail`] adds the layer's detail on top of the normal
//! below (whiteout: `(a.xy + b.xy, a.z·b.z)`).

use crate::bake::BakeSet;
use crate::image::Image;
use crate::math::{len, normalize};
use crate::smart::SmartMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Channel {
    BaseColor,
    Roughness,
    Metallic,
    Normal,
    Height,
    Ao,
    Emissive,
    Opacity,
}

impl Channel {
    pub const ALL: [Channel; 8] = [
        Channel::BaseColor,
        Channel::Roughness,
        Channel::Metallic,
        Channel::Normal,
        Channel::Height,
        Channel::Ao,
        Channel::Emissive,
        Channel::Opacity,
    ];
    pub fn components(self) -> u32 {
        match self {
            Channel::BaseColor | Channel::Normal | Channel::Emissive => 3,
            _ => 1,
        }
    }
    /// The value a blank material has.
    pub fn default_value(self) -> &'static [f32] {
        match self {
            Channel::BaseColor => &[0.5, 0.5, 0.5],
            Channel::Roughness => &[0.5],
            Channel::Metallic => &[0.0],
            Channel::Normal => &[0.5, 0.5, 1.0],
            Channel::Height => &[0.5],
            Channel::Ao => &[1.0],
            Channel::Emissive => &[0.0, 0.0, 0.0],
            Channel::Opacity => &[1.0],
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Channel::BaseColor => "base_color",
            Channel::Roughness => "roughness",
            Channel::Metallic => "metallic",
            Channel::Normal => "normal",
            Channel::Height => "height",
            Channel::Ao => "ao",
            Channel::Emissive => "emissive",
            Channel::Opacity => "opacity",
        }
    }
    pub fn from_name(name: &str) -> Option<Channel> {
        Channel::ALL.into_iter().find(|c| c.name() == name)
    }
    fn index(self) -> usize {
        Channel::ALL.iter().position(|&c| c == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    Add,
    Subtract,
    Darken,
    Lighten,
    Difference,
    LinearBurn,
    /// Normal channel only: add the layer's detail on the normal below.
    NormalDetail,
    Disabled,
}

impl BlendMode {
    pub const ALL: [BlendMode; 13] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::Difference,
        BlendMode::LinearBurn,
        BlendMode::NormalDetail,
        BlendMode::Disabled,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::SoftLight => "soft_light",
            BlendMode::Add => "add",
            BlendMode::Subtract => "subtract",
            BlendMode::Darken => "darken",
            BlendMode::Lighten => "lighten",
            BlendMode::Difference => "difference",
            BlendMode::LinearBurn => "linear_burn",
            BlendMode::NormalDetail => "normal_detail",
            BlendMode::Disabled => "disabled",
        }
    }
    pub fn from_name(name: &str) -> Option<BlendMode> {
        BlendMode::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The documented formula for one component.
    pub fn apply(self, a: f32, b: f32) -> f32 {
        match self {
            BlendMode::Normal | BlendMode::NormalDetail => b,
            BlendMode::Multiply => a * b,
            BlendMode::Screen => 1.0 - (1.0 - a) * (1.0 - b),
            BlendMode::Overlay => {
                if a < 0.5 {
                    2.0 * a * b
                } else {
                    1.0 - 2.0 * (1.0 - a) * (1.0 - b)
                }
            }
            BlendMode::SoftLight => (1.0 - 2.0 * b) * a * a + 2.0 * b * a,
            BlendMode::Add => (a + b).min(1.0),
            BlendMode::Subtract => (a - b).max(0.0),
            BlendMode::Darken => a.min(b),
            BlendMode::Lighten => a.max(b),
            BlendMode::Difference => (a - b).abs(),
            BlendMode::LinearBurn => (a + b - 1.0).max(0.0),
            BlendMode::Disabled => a,
        }
    }
}

/// One image per channel, all the same size.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureSet {
    pub resolution: u32,
    channels: Vec<Image>,
}

impl TextureSet {
    /// Every channel at its default.
    pub fn new(resolution: u32) -> Self {
        let channels = Channel::ALL
            .iter()
            .map(|c| Image::filled(resolution, resolution, c.default_value()))
            .collect();
        Self { resolution, channels }
    }
    pub fn get(&self, c: Channel) -> &Image {
        &self.channels[c.index()]
    }
    pub fn get_mut(&mut self, c: Channel) -> &mut Image {
        &mut self.channels[c.index()]
    }
}

/// Where a layer's values come from.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerSource {
    /// One value per channel over the whole texture.
    Fill(Vec<(Channel, Vec<f32>)>),
    /// An image per channel (painted, or brought in).
    Images(Vec<(Channel, Image)>),
    /// A folder: its layers, bottom first.
    Group(Vec<Layer>),
}

/// One part of a mask.
#[derive(Debug, Clone, PartialEq)]
pub enum MaskSource {
    /// The same value everywhere.
    Value(f32),
    /// A painted or generated one-channel image.
    Image(Image),
    /// Recomputed from the bakes whenever they change (G3.11).
    Smart(SmartMask),
}

/// How a mask part combines with the parts below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskOp {
    Replace,
    Multiply,
    Add,
    Subtract,
    Max,
    Min,
}

impl MaskOp {
    pub const ALL: [(MaskOp, &'static str); 6] = [
        (MaskOp::Replace, "replace"),
        (MaskOp::Multiply, "multiply"),
        (MaskOp::Add, "add"),
        (MaskOp::Subtract, "subtract"),
        (MaskOp::Max, "max"),
        (MaskOp::Min, "min"),
    ];
}

/// A layer's mask: parts combined in order, then optionally inverted.
/// An empty mask lets the whole layer through.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mask {
    pub parts: Vec<(MaskSource, MaskOp)>,
    pub invert: bool,
}

impl Mask {
    pub fn full() -> Self {
        Self::default()
    }
    pub fn smart(m: SmartMask) -> Self {
        Self { parts: vec![(MaskSource::Smart(m), MaskOp::Replace)], invert: false }
    }
    pub fn image(img: Image) -> Self {
        Self { parts: vec![(MaskSource::Image(img), MaskOp::Replace)], invert: false }
    }

    /// The mask's value per texel at `resolution`.
    pub fn evaluate(&self, resolution: u32, bakes: Option<&BakeSet>) -> Vec<f32> {
        let n = (resolution * resolution) as usize;
        let mut m = vec![1.0f32; n];
        for (src, op) in &self.parts {
            let vals: Vec<f32> = match src {
                MaskSource::Value(v) => vec![*v; n],
                MaskSource::Image(img) => sample_to(img, resolution),
                MaskSource::Smart(s) => match bakes {
                    Some(b) => sample_to(&s.evaluate(b), resolution),
                    None => vec![0.0; n],
                },
            };
            for (a, b) in m.iter_mut().zip(vals) {
                *a = match op {
                    MaskOp::Replace => b,
                    MaskOp::Multiply => *a * b,
                    MaskOp::Add => *a + b,
                    MaskOp::Subtract => *a - b,
                    MaskOp::Max => a.max(b),
                    MaskOp::Min => a.min(b),
                }
                .clamp(0.0, 1.0);
            }
        }
        if self.invert {
            for a in &mut m {
                *a = 1.0 - *a;
            }
        }
        m
    }
}

/// The first channel of `img` at `resolution` (resampled when sizes differ).
fn sample_to(img: &Image, resolution: u32) -> Vec<f32> {
    if img.width == resolution && img.height == resolution {
        return (0..img.texels()).map(|i| img.data[i * img.channels as usize]).collect();
    }
    let mut out = Vec::with_capacity((resolution * resolution) as usize);
    for y in 0..resolution {
        for x in 0..resolution {
            let uv = [(x as f32 + 0.5) / resolution as f32, (y as f32 + 0.5) / resolution as f32];
            out.push(img.sample(uv)[0]);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub source: LayerSource,
    pub mask: Mask,
    pub opacity: f32,
    /// Blend per channel; a channel not listed uses `Normal`. A channel the
    /// source does not provide is never touched.
    pub blends: Vec<(Channel, BlendMode)>,
    /// Opacity per channel, times `opacity`; a channel not listed has 1.
    pub channel_opacity: Vec<(Channel, f32)>,
    pub visible: bool,
}

impl Layer {
    /// A fill layer: the given value per channel, blended `Normal`.
    pub fn fill(name: &str, values: &[(Channel, &[f32])]) -> Self {
        Self {
            name: name.into(),
            source: LayerSource::Fill(values.iter().map(|(c, v)| (*c, v.to_vec())).collect()),
            mask: Mask::full(),
            opacity: 1.0,
            blends: Vec::new(),
            channel_opacity: Vec::new(),
            visible: true,
        }
    }
    /// A layer of images (painted, or brought in).
    pub fn images(name: &str, images: Vec<(Channel, Image)>) -> Self {
        Self { source: LayerSource::Images(images), ..Self::fill(name, &[]) }
    }
    /// A folder.
    pub fn group(name: &str, layers: Vec<Layer>) -> Self {
        Self { source: LayerSource::Group(layers), ..Self::fill(name, &[]) }
    }
    pub fn with_channel_opacity(mut self, c: Channel, o: f32) -> Self {
        self.channel_opacity.retain(|(k, _)| *k != c);
        self.channel_opacity.push((c, o.clamp(0.0, 1.0)));
        self
    }
    fn opacity_of(&self, c: Channel) -> f32 {
        let own = self.channel_opacity.iter().find(|(k, _)| *k == c).map_or(1.0, |(_, o)| *o);
        self.opacity * own
    }
    /// Does this layer, or one inside it, have a smart mask?
    pub fn needs_bakes(&self) -> bool {
        self.mask.parts.iter().any(|(m, _)| matches!(m, MaskSource::Smart(_)))
            || matches!(&self.source, LayerSource::Group(l) if l.iter().any(Layer::needs_bakes))
    }
    pub fn with_mask(mut self, mask: Mask) -> Self {
        self.mask = mask;
        self
    }
    pub fn with_blend(mut self, c: Channel, mode: BlendMode) -> Self {
        self.blends.retain(|(k, _)| *k != c);
        self.blends.push((c, mode));
        self
    }
    pub fn with_opacity(mut self, o: f32) -> Self {
        self.opacity = o.clamp(0.0, 1.0);
        self
    }
    pub fn blend(&self, c: Channel) -> BlendMode {
        self.blends.iter().find(|(k, _)| *k == c).map_or(BlendMode::Normal, |(_, m)| *m)
    }
}

/// The ordered layers of one material, bottom first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayerStack {
    pub layers: Vec<Layer>,
}

impl LayerStack {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn push(&mut self, layer: Layer) {
        self.layers.push(layer);
    }

    /// The material the stack makes at `resolution`. Smart masks read
    /// `bakes`; without bakes they let nothing through.
    pub fn evaluate(&self, resolution: u32, bakes: Option<&BakeSet>) -> TextureSet {
        let mut set = TextureSet::new(resolution);
        for layer in &self.layers {
            apply(&mut set, layer, bakes);
        }
        set
    }
}

/// Puts one layer on top of `set`.
fn apply(set: &mut TextureSet, layer: &Layer, bakes: Option<&BakeSet>) {
    if !layer.visible || layer.opacity <= 0.0 {
        return;
    }
    let res = set.resolution;
    let mask = layer.mask.evaluate(res, bakes);
    match &layer.source {
        LayerSource::Group(layers) => {
            let mut above = set.clone();
            for l in layers {
                apply(&mut above, l, bakes);
            }
            for c in Channel::ALL {
                if layer.blend(c) == BlendMode::Disabled || above.get(c) == set.get(c) {
                    continue;
                }
                let over = std::mem::replace(above.get_mut(c), Image::new(0, 0, 1));
                blend_channel(
                    set.get_mut(c),
                    c,
                    BlendMode::Normal,
                    &mask,
                    layer.opacity_of(c),
                    |x, y| three(over.get(x, y)),
                );
            }
        }
        LayerSource::Fill(values) => {
            for (c, v) in values {
                let v = three(v);
                let o = layer.opacity_of(*c);
                blend_channel(set.get_mut(*c), *c, layer.blend(*c), &mask, o, |_, _| v);
            }
        }
        LayerSource::Images(images) => {
            for (c, img) in images {
                let same = img.width == res && img.height == res;
                let o = layer.opacity_of(*c);
                blend_channel(set.get_mut(*c), *c, layer.blend(*c), &mask, o, |x, y| {
                    if same {
                        three(img.get(x, y))
                    } else {
                        let at = |p: u32| (p as f32 + 0.5) / res as f32;
                        three(&img.sample([at(x), at(y)]))
                    }
                });
            }
        }
    }
}

/// A value as three components, the last one repeated when there are fewer.
fn three(v: &[f32]) -> [f32; 3] {
    [0, 1, 2].map(|i| v.get(i).or(v.last()).copied().unwrap_or(0.0))
}

fn blend_channel(
    dst: &mut Image,
    c: Channel,
    mode: BlendMode,
    mask: &[f32],
    opacity: f32,
    src: impl Fn(u32, u32) -> [f32; 3],
) {
    if mode == BlendMode::Disabled {
        return;
    }
    for y in 0..dst.height {
        for x in 0..dst.width {
            let w = mask[(y * dst.width + x) as usize] * opacity;
            if w > 0.0 {
                let a = three(dst.get(x, y));
                dst.set(x, y, &blend_texel(c, mode, a, src(x, y), w));
            }
        }
    }
}

/// One texel of one channel through the blend formula and the weight `w`.
pub fn blend_texel(c: Channel, mode: BlendMode, a: [f32; 3], b: [f32; 3], w: f32) -> [f32; 3] {
    if mode == BlendMode::Disabled {
        return a;
    }
    if c == Channel::Normal {
        let (na, nb) = (a.map(|v| v * 2.0 - 1.0), b.map(|v| v * 2.0 - 1.0));
        let blended = if mode == BlendMode::NormalDetail {
            [na[0] + nb[0], na[1] + nb[1], na[2] * nb[2]]
        } else {
            [0, 1, 2].map(|i| mode.apply(a[i], b[i]).clamp(0.0, 1.0) * 2.0 - 1.0)
        };
        let n = normalize([0, 1, 2].map(|i| na[i] + (blended[i] - na[i]) * w));
        let n = if len(n) < 0.5 { [0.0, 0.0, 1.0] } else { n };
        return n.map(|v| 0.5 + 0.5 * v);
    }
    [0, 1, 2].map(|i| {
        let b = b[i].clamp(0.0, 1.0);
        (a[i] + (mode.apply(a[i], b) - a[i]) * w).clamp(0.0, 1.0)
    })
}
