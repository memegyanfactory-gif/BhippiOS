//! What a vehicle is made of. Each entry becomes one material of the file.

use bhippi_formats::glb_scene::SceneMaterial;

macro_rules! mats {
    ($($name:ident = $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub(crate) enum Mat { #[default] $($name),* }
        impl Mat {
            pub const ALL: &'static [Mat] = &[$(Mat::$name),*];
            pub fn name(self) -> &'static str { match self { $(Mat::$name => $text),* } }
        }
    };
}

mats! {
    Paint = "paint",
    Paint2 = "paint2",
    Carbon = "carbon",
    Gloss = "gloss",
    Plastic = "plastic",
    Dark = "dark",
    Rubber = "rubber",
    Tire = "tire",
    Letter = "letter",
    Chrome = "chrome",
    Satin = "satin",
    Steel = "steel",
    Glass = "glass",
    Privacy = "privacy",
    Frit = "frit",
    Mirror = "mirror",
    Lens = "lens",
    LensRed = "lens_red",
    LensAmber = "lens_amber",
    LedWhite = "led_white",
    LedRed = "led_red",
    LedAmber = "led_amber",
    Bulb = "bulb",
    Reflector = "reflector",
    Disc = "disc",
    Caliper = "caliper",
    Rim = "rim",
    RimDark = "rim_dark",
    Leather = "leather",
    Leather2 = "leather2",
    Fabric = "fabric",
    Trim = "trim",
    Carpet = "carpet",
    Screen = "screen",
    Plate = "plate",
    PlateText = "plate_text",
    Wood = "wood",
    Hot = "hot",
    Beam = "beam",
    Ruby = "ruby",
    Crystal = "crystal",
    Smoke = "smoke",
    Lining = "lining",
    Perf = "leather_perf",
    Quilt = "leather_quilt",
    Stitch = "stitch",
    Glow = "glow",
    Mesh = "mesh",
    Belt = "belt",
}

impl Mat {
    pub fn of(name: &str) -> Option<Mat> {
        Mat::ALL.iter().copied().find(|m| m.name() == name)
    }
    /// Whether it lies in the vehicle's one unwrap, where wear is painted.
    pub fn outside(self) -> bool {
        !matches!(
            self,
            Mat::Leather
                | Mat::Leather2
                | Mat::Fabric
                | Mat::Trim
                | Mat::Carpet
                | Mat::Screen
                | Mat::Wood
                | Mat::LedWhite
                | Mat::LedRed
                | Mat::LedAmber
                | Mat::Bulb
                | Mat::Reflector
                | Mat::Beam
                | Mat::Ruby
                | Mat::Crystal
                | Mat::Smoke
                | Mat::Lining
                | Mat::Perf
                | Mat::Quilt
                | Mat::Stitch
                | Mat::Glow
                | Mat::Mesh
                | Mat::Belt
        )
    }
}

/// "#rrggbb" as linear light.
pub(crate) fn hex(s: &str) -> Option<[f32; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    let line = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    Some([line(part(0)?), line(part(2)?), line(part(4)?)])
}

fn flat(
    m: Mat,
    color: [f32; 3],
    metallic: f32,
    roughness: f32,
    surface: &'static str,
) -> SceneMaterial {
    SceneMaterial {
        name: m.name().into(),
        base_color: [color[0], color[1], color[2], 1.0],
        metallic,
        roughness,
        surface,
        ..SceneMaterial::default()
    }
}

/// The material as measured things have it: metals by their reflectance at
/// normal incidence, everything else by its index of refraction.
pub(crate) fn base(m: Mat) -> SceneMaterial {
    let coat = |mut s: SceneMaterial, factor: f32, rough: f32| {
        s.clearcoat = factor;
        s.clearcoat_roughness = rough;
        s
    };
    let glass = |c: [f32; 3], alpha: f32, ior: f32| SceneMaterial {
        name: m.name().into(),
        base_color: [c[0], c[1], c[2], alpha],
        roughness: 0.02,
        metallic: 0.0,
        ior,
        blend: true,
        surface: "glass",
        ..SceneMaterial::default()
    };
    let light = |c: [f32; 3], strength: f32| SceneMaterial {
        name: m.name().into(),
        base_color: [0.9, 0.9, 0.9, 1.0],
        roughness: 0.35,
        metallic: 0.0,
        emissive: c,
        emissive_strength: strength,
        surface: "none",
        ..SceneMaterial::default()
    };
    match m {
        Mat::Paint | Mat::Paint2 => coat(flat(m, [0.5, 0.02, 0.03], 0.0, 0.45, "paint"), 1.0, 0.03),
        Mat::Carbon => coat(flat(m, [0.035, 0.036, 0.04], 0.3, 0.42, "plastic"), 1.0, 0.05),
        Mat::Gloss => coat(flat(m, [0.008, 0.008, 0.009], 0.0, 0.3, "plastic"), 1.0, 0.03),
        Mat::Plastic => flat(m, [0.022, 0.022, 0.023], 0.0, 0.62, "plastic"),
        Mat::Dark => flat(m, [0.010, 0.010, 0.011], 0.0, 0.85, "plastic"),
        Mat::Rubber => flat(m, [0.014, 0.014, 0.014], 0.0, 0.7, "rubber"),
        Mat::Tire => flat(m, [0.019, 0.019, 0.020], 0.0, 0.82, "rubber"),
        Mat::Letter => flat(m, [0.055, 0.055, 0.056], 0.0, 0.7, "rubber"),
        // Chromium, aluminium and steel at normal incidence.
        Mat::Chrome => flat(m, [0.55, 0.556, 0.554], 1.0, 0.07, "metal"),
        Mat::Satin => flat(m, [0.72, 0.725, 0.73], 1.0, 0.33, "metal"),
        Mat::Steel => flat(m, [0.50, 0.49, 0.48], 1.0, 0.42, "metal"),
        Mat::Glass => glass([0.02, 0.028, 0.026], 0.28, 1.52),
        Mat::Privacy => glass([0.006, 0.007, 0.008], 0.82, 1.52),
        Mat::Frit => coat(flat(m, [0.004, 0.004, 0.005], 0.0, 0.25, "glass"), 1.0, 0.02),
        Mat::Mirror => flat(m, [0.93, 0.94, 0.95], 1.0, 0.02, "glass"),
        Mat::Lens => glass([0.9, 0.93, 0.95], 0.06, 1.586),
        Mat::LensRed => glass([0.55, 0.012, 0.016], 0.42, 1.586),
        Mat::LensAmber => glass([0.85, 0.26, 0.02], 0.45, 1.586),
        Mat::LedWhite => light([1.0, 0.97, 0.92], 6.0),
        Mat::LedRed => {
            let mut s = light([1.0, 0.02, 0.012], 4.0);
            s.base_color = [0.36, 0.006, 0.008, 1.0];
            s
        }
        Mat::LedAmber => {
            let mut s = light([1.0, 0.32, 0.02], 2.5);
            s.base_color = [0.72, 0.30, 0.05, 1.0];
            s
        }
        // The bowl behind a projector's lens: silver, full of light when lit.
        Mat::Beam => SceneMaterial {
            name: m.name().into(),
            base_color: [0.34, 0.37, 0.42, 1.0],
            metallic: 1.0,
            roughness: 0.12,
            emissive: [0.86, 0.94, 1.0],
            emissive_strength: 5.0,
            surface: "none",
            ..SceneMaterial::default()
        },
        // The ribbed red body inside a tail lamp.
        Mat::Ruby => coat(flat(m, [0.20, 0.003, 0.005], 0.0, 0.28, "none"), 1.0, 0.06),
        // Cut mirror facets, bright and dark.
        Mat::Crystal => flat(m, [0.92, 0.93, 0.94], 1.0, 0.035, "none"),
        Mat::Smoke => flat(m, [0.17, 0.175, 0.185], 1.0, 0.07, "none"),
        Mat::Bulb => light([1.0, 0.93, 0.82], 3.0),
        Mat::Reflector => flat(m, [0.91, 0.92, 0.92], 1.0, 0.09, "none"),
        Mat::Disc => flat(m, [0.40, 0.39, 0.38], 1.0, 0.34, "metal"),
        Mat::Caliper => coat(flat(m, [0.55, 0.012, 0.012], 0.0, 0.4, "metal"), 1.0, 0.08),
        Mat::Rim => coat(flat(m, [0.60, 0.61, 0.62], 1.0, 0.3, "metal"), 0.7, 0.06),
        Mat::RimDark => coat(flat(m, [0.018, 0.018, 0.02], 0.2, 0.4, "metal"), 0.8, 0.08),
        Mat::Leather => flat(m, [0.020, 0.019, 0.019], 0.0, 0.50, "none"),
        Mat::Leather2 | Mat::Perf | Mat::Quilt => flat(m, [0.28, 0.02, 0.02], 0.0, 0.50, "none"),
        Mat::Stitch => flat(m, [0.42, 0.41, 0.39], 0.0, 0.75, "none"),
        Mat::Lining => flat(m, [0.40, 0.385, 0.36], 0.0, 0.95, "none"),
        Mat::Mesh => flat(m, [0.055, 0.055, 0.058], 0.6, 0.45, "none"),
        Mat::Belt => flat(m, [0.40, 0.010, 0.012], 0.0, 0.60, "none"),
        // A strip of light in the trims.
        Mat::Glow => {
            let mut s = light([0.50, 0.78, 1.0], 1.2);
            s.base_color = [0.30, 0.32, 0.34, 1.0];
            s
        }
        Mat::Fabric => flat(m, [0.03, 0.03, 0.033], 0.0, 0.95, "none"),
        Mat::Trim => flat(m, [0.016, 0.016, 0.017], 0.0, 0.6, "none"),
        Mat::Carpet => flat(m, [0.012, 0.012, 0.013], 0.0, 1.0, "none"),
        Mat::Screen => {
            // What it shows is a picture; the glass over it is smooth.
            let mut s = flat(m, [0.004, 0.004, 0.005], 0.0, 0.10, "none");
            s.emissive = [1.0, 1.0, 1.0];
            s.emissive_strength = 0.9;
            s
        }
        Mat::Plate => flat(m, [0.75, 0.76, 0.74], 0.0, 0.45, "plastic"),
        Mat::PlateText => flat(m, [0.01, 0.012, 0.03], 0.0, 0.5, "plastic"),
        Mat::Wood => coat(flat(m, [0.16, 0.065, 0.022], 0.0, 0.5, "none"), 0.8, 0.08),
        // Titanium blued by heat, for exhaust tips.
        Mat::Hot => flat(m, [0.42, 0.36, 0.40], 1.0, 0.28, "metal"),
    }
}
