//! Sprites: PNG strips cut into frames, kept as premultiplied ARGB pixels
//! (the layout Windows' layered windows take), and a loaded [`Pet`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::manifest::{EffectKind, EffectSpec, Manifest};

/// An image as premultiplied `0xAARRGGBB` pixels, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

impl Image {
    pub fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![0; (w * h) as usize] }
    }

    pub fn decode_png(bytes: &[u8]) -> Result<Self, String> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let (w, h) = img.dimensions();
        let px = img.pixels().map(|p| premultiply(p.0)).collect();
        Ok(Self { w, h, px })
    }

    /// Sets pixel (`x`, `y`) (premultiplied ARGB); outside does nothing.
    pub fn set(&mut self, x: u32, y: u32, c: u32) {
        if x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    pub fn get(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return 0;
        }
        self.px[(y as u32 * self.w + x as u32) as usize]
    }

    /// The `index`th `fw`×`fh` cell of a horizontal strip.
    pub fn cell(&self, index: u32, fw: u32, fh: u32) -> Self {
        let mut out = Self::new(fw, fh);
        let x0 = index * fw;
        for y in 0..fh.min(self.h) {
            for x in 0..fw {
                out.px[(y * fw + x) as usize] = self.get((x0 + x) as i32, y as i32);
            }
        }
        out
    }

    /// RGBA bytes (straight alpha), e.g. for other image APIs.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for &p in &self.px {
            let a = p >> 24;
            let un = |c: u32| (c * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
            out.extend_from_slice(&[un((p >> 16) & 255), un((p >> 8) & 255), un(p & 255), a as u8]);
        }
        out
    }

    /// Whether any pixel is not fully transparent.
    pub fn is_blank(&self) -> bool {
        self.px.iter().all(|p| p >> 24 == 0)
    }
}

/// Straight RGBA to premultiplied ARGB.
pub fn premultiply([r, g, b, a]: [u8; 4]) -> u32 {
    let a32 = a as u32;
    let m = |c: u8| (c as u32 * a32 + 127) / 255;
    (a32 << 24) | (m(r) << 16) | (m(g) << 8) | m(b)
}

/// Frames cut from one strip.
#[derive(Debug, Clone)]
pub struct Strip {
    pub fw: u32,
    pub fh: u32,
    pub frames: Vec<Image>,
}

impl Strip {
    /// Cuts `frames` cells of `size` (default: the strip's width / frames by
    /// its height) out of a strip; frames past the image are blank.
    pub fn cut(img: &Image, frames: u32, size: Option<[u32; 2]>) -> Result<Self, String> {
        let frames = frames.max(1);
        let [fw, fh] = size.unwrap_or([img.w / frames, img.h]);
        if fw == 0 || fh == 0 {
            return Err(format!("a {}×{} strip cannot hold {frames} frames", img.w, img.h));
        }
        Ok(Self { fw, fh, frames: (0..frames).map(|i| img.cell(i, fw, fh)).collect() })
    }

    pub fn frame(&self, index: u32) -> &Image {
        &self.frames[(index as usize).min(self.frames.len() - 1)]
    }
}

/// Where a pet's files come from.
pub trait PetSource {
    fn read(&self, file: &str) -> Option<Vec<u8>>;
}

impl PetSource for Path {
    fn read(&self, file: &str) -> Option<Vec<u8>> {
        // Only plain names inside the pet's folder.
        if file.contains(['/', '\\']) || file.contains("..") {
            return None;
        }
        std::fs::read(self.join(file)).ok()
    }
}

impl PetSource for PathBuf {
    fn read(&self, file: &str) -> Option<Vec<u8>> {
        self.as_path().read(file)
    }
}

/// A pet built into the app: its files by name.
pub struct Embedded(pub &'static [(&'static str, &'static [u8])]);

impl PetSource for Embedded {
    fn read(&self, file: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(name, _)| name.eq_ignore_ascii_case(file)).map(|(_, b)| b.to_vec())
    }
}

/// An effect, ready to draw.
#[derive(Debug, Clone)]
pub struct Effect {
    pub name: String,
    pub kind: EffectKind,
    pub spec: EffectSpec,
    /// Its frames (none for shakes and strip-less lines).
    pub strip: Option<Strip>,
    /// The point of a frame placed on the effect's position.
    pub anchor: [f32; 2],
}

/// A pet with its strips loaded.
#[derive(Debug, Clone)]
pub struct Pet {
    pub manifest: Manifest,
    pub anims: HashMap<String, Strip>,
    pub effects: HashMap<String, Effect>,
    /// Strips that did not load, as messages.
    pub problems: Vec<String>,
}

impl Pet {
    pub fn load(source: &dyn PetSource) -> Result<Self, String> {
        let json = source.read("pet.json").ok_or("pet.json is missing")?;
        let manifest = Manifest::parse(&String::from_utf8_lossy(&json))?;
        let mut problems = Vec::new();
        let mut anims = HashMap::new();
        for (name, spec) in &manifest.animations {
            let strip = source
                .read(&spec.file)
                .ok_or_else(|| format!("{} is missing", spec.file))
                .and_then(|b| Image::decode_png(&b))
                .and_then(|img| Strip::cut(&img, spec.frames, Some(manifest.size)));
            match strip {
                Ok(strip) => {
                    anims.insert(name.clone(), strip);
                }
                Err(err) => problems.push(format!("{name}: {err}")),
            }
        }
        if anims.is_empty() {
            return Err(problems.first().cloned().unwrap_or_else(|| "no animations".into()));
        }
        let mut effects = HashMap::new();
        for (name, spec) in &manifest.effects {
            let strip = match &spec.file {
                Some(file) => match source
                    .read(file)
                    .ok_or_else(|| format!("{file} is missing"))
                    .and_then(|b| Image::decode_png(&b))
                {
                    Ok(img) => {
                        let size = spec.size.unwrap_or([img.h.min(img.w), img.h]);
                        match Strip::cut(&img, spec.frames, Some(size)) {
                            Ok(strip) => Some(strip),
                            Err(err) => {
                                problems.push(format!("{name}: {err}"));
                                continue;
                            }
                        }
                    }
                    Err(err) => {
                        problems.push(format!("{name}: {err}"));
                        continue;
                    }
                },
                None => None,
            };
            let anchor = spec.anchor.unwrap_or_else(|| {
                strip.as_ref().map_or([0., 0.], |s| [s.fw as f32 / 2., s.fh as f32 / 2.])
            });
            effects.insert(
                name.clone(),
                Effect {
                    name: name.clone(),
                    kind: spec.kind(name),
                    spec: spec.clone(),
                    strip,
                    anchor,
                },
            );
        }
        let mut manifest = manifest;
        // Animations whose strip failed are dropped so fallbacks take over.
        manifest.animations.retain(|name, _| anims.contains_key(name));
        manifest.signature.retain(|name| anims.contains_key(name));
        Ok(Self { manifest, anims, effects, problems })
    }

    /// The strip played for `name` (after fallbacks) and its resolved name.
    pub fn strip(&self, name: &str) -> (&str, &Strip) {
        let resolved = self.manifest.resolve(name);
        match self.anims.get_key_value(resolved) {
            Some((name, strip)) => (name.as_str(), strip),
            None => {
                let (n, s) = self.anims.iter().next().expect("a pet has an animation");
                (n.as_str(), s)
            }
        }
    }

    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    /// Frame size in sprite pixels.
    pub fn size(&self) -> [u32; 2] {
        self.manifest.size
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG of `w`×`h` with `fill(x, y)` as RGBA.
    pub fn png(w: u32, h: u32, fill: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut img = image::RgbaImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba(fill(x, y));
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    pub struct Mem(pub Vec<(String, Vec<u8>)>);

    impl PetSource for Mem {
        fn read(&self, file: &str) -> Option<Vec<u8>> {
            self.0.iter().find(|(n, _)| n == file).map(|(_, b)| b.clone())
        }
    }

    /// A test pet from its `pet.json`; every strip is `idle.png` (2 frames)
    /// or `walk.png` (4 frames) of 8×8 cells, a 4×6 body in each.
    pub fn test_pet_json(json: &str) -> Pet {
        let body = |x: u32, y: u32| {
            if (2..6).contains(&(x % 8)) && (2..8).contains(&y) {
                [200, 100, 50, 255]
            } else {
                [0, 0, 0, 0]
            }
        };
        let source = Mem(vec![
            ("pet.json".into(), json.as_bytes().to_vec()),
            ("idle.png".into(), png(16, 8, body)),
            ("walk.png".into(), png(32, 8, body)),
            ("fx.png".into(), png(4, 2, |_, _| [255, 255, 0, 255])),
        ]);
        let pet = Pet::load(&source).unwrap();
        assert!(pet.problems.is_empty(), "{:?}", pet.problems);
        pet
    }

    /// A small test pet: 8×8 frames, a 4×6 opaque body in the middle of each.
    pub fn test_pet() -> Pet {
        let body = |x: u32, y: u32| {
            if (2..6).contains(&(x % 8)) && (2..8).contains(&y) {
                [200, 100, 50, 255]
            } else {
                [0, 0, 0, 0]
            }
        };
        let json = r#"{"id":"t","name":"Test","personality":"calm","size":[8,8],"anchor":[4,7],
          "animations":{
            "idle":{"file":"idle.png","frames":2,"fps":4},
            "walk":{"file":"walk.png","frames":4,"fps":8},
            "jump":{"file":"walk.png","frames":4,"fps":8,"loop":false},
            "land":{"file":"walk.png","frames":2,"fps":10,"loop":false},
            "spin":{"file":"walk.png","frames":4,"fps":8,"loop":false}},
          "signature":["spin"],
          "effects":{"spark":{"file":"fx.png","frames":2,"size":[2,2]}}}"#;
        let source = Mem(vec![
            ("pet.json".into(), json.as_bytes().to_vec()),
            ("idle.png".into(), png(16, 8, body)),
            ("walk.png".into(), png(32, 8, body)),
            ("fx.png".into(), png(4, 2, |_, _| [255, 255, 0, 255])),
        ]);
        Pet::load(&source).unwrap()
    }

    #[test]
    fn loads_strips_and_cuts_frames() {
        let pet = test_pet();
        assert!(pet.problems.is_empty(), "{:?}", pet.problems);
        let (name, walk) = pet.strip("walk");
        assert_eq!(name, "walk");
        assert_eq!((walk.fw, walk.fh, walk.frames.len()), (8, 8, 4));
        assert_eq!(walk.frame(1).get(3, 3) >> 24, 255);
        assert_eq!(walk.frame(1).get(0, 0), 0);
        // Falls back to walk for run, to idle for sleep.
        assert_eq!(pet.strip("run").0, "walk");
        assert_eq!(pet.strip("sleep").0, "idle");
        assert_eq!(pet.effects["spark"].strip.as_ref().unwrap().frames.len(), 2);
        assert_eq!(pet.effects["spark"].kind, EffectKind::Puff);
    }

    #[test]
    fn missing_strips_are_reported_not_fatal() {
        let json =
            r#"{"id":"m","animations":{"idle":{"file":"idle.png"},"walk":{"file":"gone.png"}}}"#;
        let pet = Pet::load(&Mem(vec![
            ("pet.json".into(), json.as_bytes().to_vec()),
            ("idle.png".into(), png(32, 32, |_, _| [1, 2, 3, 255])),
        ]))
        .unwrap();
        assert_eq!(pet.problems.len(), 1);
        assert_eq!(pet.strip("walk").0, "idle");
    }

    #[test]
    fn premultiplies() {
        assert_eq!(premultiply([255, 0, 0, 255]), 0xFFFF0000);
        assert_eq!(premultiply([255, 255, 255, 0]), 0);
        assert_eq!(premultiply([200, 100, 50, 128]) >> 24, 128);
        let img = Image { w: 1, h: 1, px: vec![premultiply([200, 100, 50, 255])] };
        assert_eq!(img.to_rgba(), [200, 100, 50, 255]);
    }
}
