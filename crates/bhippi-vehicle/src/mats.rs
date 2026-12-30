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
    Canopy = "canopy",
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
    Avionics = "avionics",
    Readout = "readout",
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
    Deck = "deck",
    LampDay = "lamp_day",
    LampDayTurn = "lamp_day_turn",
    LampBeam = "lamp_beam",
    LampHigh = "lamp_high",
    LampBulb = "lamp_bulb",
    LampFog = "lamp_fog",
    LampSpot = "lamp_spot",
    LampSpotBowl = "lamp_spot_bowl",
    LampFogBowl = "lamp_fog_bowl",
    LampBeamBowl = "lamp_beam_bowl",
    LampHighBowl = "lamp_high_bowl",
    LampBulbBowl = "lamp_bulb_bowl",
    LampTail = "lamp_tail",
    LampTailTurn = "lamp_tail_turn",
    LampTailBrake = "lamp_tail_brake",
    LampTailBrakeTurn = "lamp_tail_brake_turn",
    LampBrake = "lamp_brake",
    LampBrakeTurn = "lamp_brake_turn",
    LampThird = "lamp_third",
    LampReverse = "lamp_reverse",
    LampTurn = "lamp_turn",
    LampMarker = "lamp_marker",
    NavRed = "lamp_nav_red",
    NavGreen = "lamp_nav_green",
    NavWhite = "lamp_nav_white",
    Window = "lamp_window",
    FlashBlue = "lamp_flash_blue",
    FlashRed = "lamp_flash_red",
    FlashAmber = "lamp_flash_amber",
    FlashWhite = "lamp_flash_white",
    Engine = "lamp_engine",
    Engine2 = "lamp_engine2",
    Tone1 = "tone1",
    Tone2 = "tone2",
    Tone3 = "tone3",
    Tone4 = "tone4",
    Tone5 = "tone5",
    Tone6 = "tone6",
    Tone7 = "tone7",
    Tone8 = "tone8",
    Tone9 = "tone9",
    Tone10 = "tone10",
    Tone11 = "tone11",
    Tone12 = "tone12",
    Brass = "brass",
    Copper = "copper",
    Foil = "foil",
    Solar = "solar",
    Tone13 = "tone13",
    Tone14 = "tone14",
    Tone15 = "tone15",
    Tone16 = "tone16",
    Tone17 = "tone17",
    Tone18 = "tone18",
    // Colours by the dozen: a building names its materials by what they are
    // for, and its maker hands these out.
    Tone19 = "tone19",
    Tone20 = "tone20",
    Tone21 = "tone21",
    Tone22 = "tone22",
    Tone23 = "tone23",
    Tone24 = "tone24",
    Tone25 = "tone25",
    Tone26 = "tone26",
    Tone27 = "tone27",
    Tone28 = "tone28",
    Tone29 = "tone29",
    Tone30 = "tone30",
    Tone31 = "tone31",
    Tone32 = "tone32",
    Tone33 = "tone33",
    Tone34 = "tone34",
    Tone35 = "tone35",
    Tone36 = "tone36",
    Tone37 = "tone37",
    Tone38 = "tone38",
    Tone39 = "tone39",
    Tone40 = "tone40",
    Tone41 = "tone41",
    Tone42 = "tone42",
    Tone43 = "tone43",
    Tone44 = "tone44",
    Tone45 = "tone45",
    Tone46 = "tone46",
    Tone47 = "tone47",
    Tone48 = "tone48",
    Tone49 = "tone49",
    Tone50 = "tone50",
    Tone51 = "tone51",
    Tone52 = "tone52",
    Tone53 = "tone53",
    Tone54 = "tone54",
    Tone55 = "tone55",
    Tone56 = "tone56",
    Tone57 = "tone57",
    Tone58 = "tone58",
    Tone59 = "tone59",
    Tone60 = "tone60",
    Tone61 = "tone61",
    Tone62 = "tone62",
    Tone63 = "tone63",
    Tone64 = "tone64",
    Tone65 = "tone65",
    Tone66 = "tone66",
    Tone67 = "tone67",
    Tone68 = "tone68",
    Tone69 = "tone69",
    Tone70 = "tone70",
    Tone71 = "tone71",
    Tone72 = "tone72",
    Tone73 = "tone73",
    Tone74 = "tone74",
    Tone75 = "tone75",
    Tone76 = "tone76",
    Tone77 = "tone77",
    Tone78 = "tone78",
    Tone79 = "tone79",
    Tone80 = "tone80",
    Tone81 = "tone81",
    Tone82 = "tone82",
    Tone83 = "tone83",
    Tone84 = "tone84",
    Tone85 = "tone85",
    Tone86 = "tone86",
    Tone87 = "tone87",
    Tone88 = "tone88",
    Tone89 = "tone89",
    Tone90 = "tone90",
    Tone91 = "tone91",
    Tone92 = "tone92",
    Tone93 = "tone93",
    Tone94 = "tone94",
    Tone95 = "tone95",
    Tone96 = "tone96",
    Tone97 = "tone97",
    Tone98 = "tone98",
    Tone99 = "tone99",
    Tone100 = "tone100",
    Tone101 = "tone101",
    Tone102 = "tone102",
    Tone103 = "tone103",
    Tone104 = "tone104",
    Tone105 = "tone105",
    Tone106 = "tone106",
    Tone107 = "tone107",
    Tone108 = "tone108",
    Tone109 = "tone109",
    Tone110 = "tone110",
    Tone111 = "tone111",
    Tone112 = "tone112",
    Tone113 = "tone113",
    Tone114 = "tone114",
    Tone115 = "tone115",
    Tone116 = "tone116",
    Tone117 = "tone117",
    Tone118 = "tone118",
    Tone119 = "tone119",
    Tone120 = "tone120",
    Tone121 = "tone121",
    Tone122 = "tone122",
    Tone123 = "tone123",
    Tone124 = "tone124",
    Tone125 = "tone125",
    Tone126 = "tone126",
    Tone127 = "tone127",
    Tone128 = "tone128",
    Tone129 = "tone129",
    Tone130 = "tone130",
    Tone131 = "tone131",
    Tone132 = "tone132",
    Tone133 = "tone133",
    Tone134 = "tone134",
    Tone135 = "tone135",
    Tone136 = "tone136",
    Tone137 = "tone137",
    Tone138 = "tone138",
    Tone139 = "tone139",
    Tone140 = "tone140",
    Tone141 = "tone141",
    Tone142 = "tone142",
    Tone143 = "tone143",
    Tone144 = "tone144",
    Tone145 = "tone145",
    Tone146 = "tone146",
    Tone147 = "tone147",
    Tone148 = "tone148",
    Tone149 = "tone149",
    Tone150 = "tone150",
    Tone151 = "tone151",
    Tone152 = "tone152",
    Tone153 = "tone153",
    Tone154 = "tone154",
    Tone155 = "tone155",
    Tone156 = "tone156",
    Tone157 = "tone157",
    Tone158 = "tone158",
    Tone159 = "tone159",
    Tone160 = "tone160",
}

type Gives = &'static [(&'static str, [f32; 3])];

const DAY: (&str, [f32; 3]) = ("day", [6.0, 5.82, 5.52]);
const TURN: (&str, [f32; 3]) = ("turn", [9.0, 1.7, 0.05]);
const TAIL: (&str, [f32; 3]) = ("tail", [4.0, 0.08, 0.048]);
const BRAKE: (&str, [f32; 3]) = ("brake", [13.0, 0.26, 0.16]);

impl Mat {
    pub fn of(name: &str) -> Option<Mat> {
        Mat::ALL.iter().copied().find(|m| m.name() == name)
    }
    /// What a lamp of this kind can do, and the light it gives then.
    pub fn lamp(self) -> Gives {
        match self {
            Mat::LampDay => &[DAY],
            Mat::LampDayTurn => &[DAY, TURN],
            Mat::LampBeam => &[("beam", [14.0, 13.6, 12.9])],
            // The bowl behind a projector's lens.
            Mat::Beam => &[("beam", [4.3, 4.7, 5.0])],
            Mat::LampHigh => &[("high", [14.0, 13.6, 12.9])],
            // A halogen bulb with two threads.
            Mat::LampBulb => &[("beam", [9.0, 7.6, 5.6]), ("high", [16.0, 13.6, 10.2])],
            Mat::LampFog => &[("fog", [10.0, 9.7, 9.2])],
            // Lamps on a roof bar or in front of the grille: on with the high
            // beam, and with a switch of their own.
            Mat::LampSpot => &[("high", [15.0, 14.4, 13.2]), ("fog", [15.0, 14.4, 13.2])],
            Mat::LampSpotBowl => &[("high", [3.4, 3.2, 2.9]), ("fog", [3.4, 3.2, 2.9])],
            Mat::LampFogBowl => &[("fog", [2.7, 2.5, 2.2])],
            Mat::LampBeamBowl => &[("beam", [3.6, 3.4, 3.1])],
            Mat::LampHighBowl => &[("high", [3.8, 3.6, 3.3])],
            Mat::LampBulbBowl => &[("beam", [2.9, 2.5, 1.9]), ("high", [4.6, 4.0, 3.1])],
            Mat::LampTail => &[TAIL],
            Mat::LampTailTurn => &[TAIL, TURN],
            Mat::LampTailBrake => &[TAIL, BRAKE],
            Mat::LampTailBrakeTurn => &[TAIL, BRAKE, TURN],
            Mat::LampBrake => &[("tail", [0.9, 0.018, 0.011]), BRAKE],
            Mat::LampBrakeTurn => &[("tail", [0.9, 0.018, 0.011]), BRAKE, TURN],
            Mat::LampThird => &[BRAKE],
            Mat::LampReverse => &[("reverse", [9.0, 8.7, 8.3])],
            Mat::LampTurn => &[TURN],
            Mat::LampMarker => &[("day", [2.5, 0.8, 0.05])],
            // Red is to the left, green to the right.
            Mat::NavRed => &[("day", [4.0, 0.05, 0.03])],
            Mat::NavGreen => &[("day", [0.03, 2.8, 0.7])],
            Mat::NavWhite => &[("day", [4.0, 3.9, 3.7])],
            // A room with its lights on, seen through the pane.
            Mat::Window => &[("day", [1.5, 1.12, 0.68])],
            Mat::FlashBlue => &[("flash", [0.35, 1.6, 16.0])],
            Mat::FlashRed => &[("flash", [16.0, 0.25, 0.12])],
            Mat::FlashAmber => &[("flash", [14.0, 4.6, 0.25])],
            Mat::FlashWhite => &[("flash", [20.0, 19.6, 19.0])],
            Mat::Engine => &[("engine", [12.0, 4.4, 1.1])],
            Mat::Engine2 => &[("engine", [1.6, 6.0, 14.0])],
            _ => &[],
        }
    }
    pub fn blinks(self) -> bool {
        self.lamp().iter().any(|g| g.0 == "turn")
    }
    /// Whether it lies in the vehicle's one unwrap, where wear is painted.
    pub fn outside(self) -> bool {
        self.lamp().is_empty()
            && !matches!(
                self,
                Mat::Leather
                    | Mat::Leather2
                    | Mat::Fabric
                    | Mat::Trim
                    | Mat::Carpet
                    | Mat::Screen
                    | Mat::Readout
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

/// A colour of a settings file: "#rrggbb", or "#rrggbb/0.4/1" with how
/// rough and how much a metal it is.
pub(crate) fn finish(s: &str) -> Option<([f32; 3], Option<f32>, Option<f32>)> {
    let mut parts = s.split('/');
    let c = hex(parts.next()?.trim())?;
    let mut number = || match parts.next() {
        Some(t) => t.trim().parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v)).map(Some),
        None => Some(None),
    };
    Some((c, number()?, number()?))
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
    let lamp = || {
        // The body that lights up, as it looks when it is off; and what it
        // gives while the vehicle has its lights on.
        let on = m.lamp().iter().find(|g| matches!(g.0, "day" | "beam" | "tail"));
        let c = on.map_or([0.0; 3], |g| g.1);
        let most = c.iter().fold(0.0f32, |a, b| a.max(*b));
        let body = match m {
            Mat::LampTurn | Mat::LampMarker | Mat::FlashAmber => [0.72, 0.30, 0.05, 1.0],
            Mat::NavRed | Mat::FlashRed => [0.42, 0.010, 0.012, 1.0],
            Mat::NavGreen => [0.010, 0.30, 0.09, 1.0],
            Mat::FlashBlue => [0.012, 0.05, 0.42, 1.0],
            // Dark while nothing burns.
            Mat::Engine | Mat::Engine2 => [0.035, 0.034, 0.036, 1.0],
            Mat::Window => [0.020, 0.022, 0.024, 1.0],
            Mat::LampTail
            | Mat::LampTailTurn
            | Mat::LampTailBrake
            | Mat::LampTailBrakeTurn
            | Mat::LampBrake
            | Mat::LampBrakeTurn
            | Mat::LampThird => [0.36, 0.006, 0.008, 1.0],
            _ => [0.9, 0.9, 0.9, 1.0],
        };
        SceneMaterial {
            name: m.name().into(),
            base_color: body,
            // A window by day: a dark room behind panes that mirror the sky.
            roughness: if m == Mat::Window { 0.04 } else { 0.35 },
            ior: if m == Mat::Window { 1.8 } else { 1.5 },
            metallic: 0.0,
            emissive: if most > 0.0 { c.map(|v| v / most) } else { [0.0; 3] },
            emissive_strength: if most > 0.0 { most } else { 1.0 },
            surface: "none",
            ..SceneMaterial::default()
        }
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
        // Acrylic glass over a cockpit: clear.
        Mat::Canopy => glass([0.42, 0.47, 0.46], 0.07, 1.49),
        Mat::Privacy => glass([0.006, 0.007, 0.008], 0.82, 1.52),
        Mat::Frit => coat(flat(m, [0.004, 0.004, 0.005], 0.0, 0.25, "glass"), 1.0, 0.02),
        Mat::Mirror => flat(m, [0.93, 0.94, 0.95], 1.0, 0.02, "glass"),
        Mat::Lens => glass([0.9, 0.93, 0.95], 0.06, 1.586),
        Mat::LensRed => glass([0.55, 0.012, 0.016], 0.42, 1.586),
        Mat::LensAmber => glass([0.95, 0.60, 0.05], 0.45, 1.586),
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
        Mat::Screen | Mat::Avionics | Mat::Readout => {
            // What it shows is a picture; the glass over it is smooth.
            let mut s = flat(m, [0.004, 0.004, 0.005], 0.0, 0.10, "none");
            s.emissive = [1.0, 1.0, 1.0];
            s.emissive_strength = 0.9;
            s
        }
        // Plain enamel in any colour: `colors` says which.
        Mat::Tone1 => flat(m, [0.48, 0.50, 0.52], 0.0, 0.38, "paint"),
        Mat::Tone2 => flat(m, [0.045, 0.048, 0.052], 0.0, 0.45, "paint"),
        Mat::Tone3 => flat(m, [0.70, 0.36, 0.015], 0.0, 0.38, "paint"),
        Mat::Tone4 => flat(m, [0.36, 0.012, 0.012], 0.0, 0.38, "paint"),
        Mat::Tone5 => flat(m, [0.014, 0.050, 0.20], 0.0, 0.38, "paint"),
        Mat::Tone6 => flat(m, [0.075, 0.085, 0.035], 0.0, 0.70, "paint"),
        // For loads of many colours: containers, crates, sails, seats.
        Mat::Tone7 => flat(m, [0.020, 0.085, 0.22], 0.0, 0.52, "paint"),
        Mat::Tone8 => flat(m, [0.022, 0.13, 0.070], 0.0, 0.52, "paint"),
        Mat::Tone9 => flat(m, [0.21, 0.035, 0.020], 0.0, 0.52, "paint"),
        Mat::Tone10 => flat(m, [0.62, 0.16, 0.012], 0.0, 0.52, "paint"),
        Mat::Tone11 => flat(m, [0.56, 0.55, 0.51], 0.0, 0.52, "paint"),
        Mat::Tone12 => flat(m, [0.055, 0.19, 0.22], 0.0, 0.52, "paint"),
        Mat::Tone13 => flat(m, [0.70, 0.66, 0.56], 0.0, 0.52, "paint"),
        Mat::Tone14 => flat(m, [0.42, 0.10, 0.07], 0.0, 0.52, "paint"),
        Mat::Tone15 => flat(m, [0.05, 0.13, 0.30], 0.0, 0.52, "paint"),
        Mat::Tone16 => flat(m, [0.10, 0.22, 0.09], 0.0, 0.52, "paint"),
        Mat::Tone17 => flat(m, [0.62, 0.30, 0.04], 0.0, 0.52, "paint"),
        Mat::Tone18 => flat(m, [0.20, 0.13, 0.08], 0.0, 0.52, "paint"),
        Mat::Tone19
        | Mat::Tone20
        | Mat::Tone21
        | Mat::Tone22
        | Mat::Tone23
        | Mat::Tone24
        | Mat::Tone25
        | Mat::Tone26
        | Mat::Tone27
        | Mat::Tone28
        | Mat::Tone29
        | Mat::Tone30
        | Mat::Tone31
        | Mat::Tone32
        | Mat::Tone33
        | Mat::Tone34
        | Mat::Tone35
        | Mat::Tone36
        | Mat::Tone37
        | Mat::Tone38
        | Mat::Tone39
        | Mat::Tone40
        | Mat::Tone41
        | Mat::Tone42
        | Mat::Tone43
        | Mat::Tone44
        | Mat::Tone45
        | Mat::Tone46
        | Mat::Tone47
        | Mat::Tone48
        | Mat::Tone49
        | Mat::Tone50
        | Mat::Tone51
        | Mat::Tone52
        | Mat::Tone53
        | Mat::Tone54
        | Mat::Tone55
        | Mat::Tone56
        | Mat::Tone57
        | Mat::Tone58
        | Mat::Tone59
        | Mat::Tone60
        | Mat::Tone61
        | Mat::Tone62
        | Mat::Tone63
        | Mat::Tone64
        | Mat::Tone65
        | Mat::Tone66
        | Mat::Tone67
        | Mat::Tone68
        | Mat::Tone69
        | Mat::Tone70
        | Mat::Tone71
        | Mat::Tone72
        | Mat::Tone73
        | Mat::Tone74
        | Mat::Tone75
        | Mat::Tone76
        | Mat::Tone77
        | Mat::Tone78
        | Mat::Tone79
        | Mat::Tone80
        | Mat::Tone81
        | Mat::Tone82
        | Mat::Tone83
        | Mat::Tone84
        | Mat::Tone85
        | Mat::Tone86
        | Mat::Tone87
        | Mat::Tone88
        | Mat::Tone89
        | Mat::Tone90
        | Mat::Tone91
        | Mat::Tone92
        | Mat::Tone93
        | Mat::Tone94
        | Mat::Tone95
        | Mat::Tone96
        | Mat::Tone97
        | Mat::Tone98
        | Mat::Tone99
        | Mat::Tone100
        | Mat::Tone101
        | Mat::Tone102
        | Mat::Tone103
        | Mat::Tone104
        | Mat::Tone105
        | Mat::Tone106
        | Mat::Tone107
        | Mat::Tone108
        | Mat::Tone109
        | Mat::Tone110
        | Mat::Tone111
        | Mat::Tone112
        | Mat::Tone113
        | Mat::Tone114
        | Mat::Tone115
        | Mat::Tone116
        | Mat::Tone117
        | Mat::Tone118
        | Mat::Tone119
        | Mat::Tone120
        | Mat::Tone121
        | Mat::Tone122
        | Mat::Tone123
        | Mat::Tone124
        | Mat::Tone125
        | Mat::Tone126
        | Mat::Tone127
        | Mat::Tone128
        | Mat::Tone129
        | Mat::Tone130
        | Mat::Tone131
        | Mat::Tone132
        | Mat::Tone133
        | Mat::Tone134
        | Mat::Tone135
        | Mat::Tone136
        | Mat::Tone137
        | Mat::Tone138
        | Mat::Tone139
        | Mat::Tone140
        | Mat::Tone141
        | Mat::Tone142
        | Mat::Tone143
        | Mat::Tone144
        | Mat::Tone145
        | Mat::Tone146
        | Mat::Tone147
        | Mat::Tone148
        | Mat::Tone149
        | Mat::Tone150
        | Mat::Tone151
        | Mat::Tone152
        | Mat::Tone153
        | Mat::Tone154
        | Mat::Tone155
        | Mat::Tone156
        | Mat::Tone157
        | Mat::Tone158
        | Mat::Tone159
        | Mat::Tone160 => flat(m, [0.50, 0.49, 0.47], 0.0, 0.60, "paint"),
        Mat::Brass => flat(m, [0.890, 0.690, 0.340], 1.0, 0.26, "metal"),
        Mat::Copper => flat(m, [0.926, 0.721, 0.504], 1.0, 0.28, "metal"),
        // Insulation of a spacecraft: gold behind clear film, all creases.
        Mat::Foil => flat(m, [0.96, 0.62, 0.20], 1.0, 0.16, "metal"),
        Mat::Solar => coat(flat(m, [0.50, 0.52, 0.58], 0.2, 0.30, "plastic"), 1.0, 0.03),
        // Teak, scrubbed grey.
        Mat::Deck => flat(m, [0.36, 0.27, 0.18], 0.0, 0.72, "plastic"),
        Mat::Plate => flat(m, [0.75, 0.76, 0.74], 0.0, 0.45, "plastic"),
        Mat::PlateText => flat(m, [0.01, 0.012, 0.03], 0.0, 0.5, "plastic"),
        Mat::Wood => coat(flat(m, [0.16, 0.065, 0.022], 0.0, 0.5, "none"), 0.8, 0.08),
        // Titanium blued by heat, for exhaust tips.
        Mat::Hot => flat(m, [0.42, 0.36, 0.40], 1.0, 0.28, "metal"),
        // A mirror while it is off, full of light while it is on.
        Mat::LampSpotBowl
        | Mat::LampFogBowl
        | Mat::LampBeamBowl
        | Mat::LampHighBowl
        | Mat::LampBulbBowl => {
            SceneMaterial { emissive: [0.0; 3], ..flat(m, [0.91, 0.92, 0.92], 1.0, 0.09, "none") }
        }
        Mat::LampDay
        | Mat::LampDayTurn
        | Mat::LampBeam
        | Mat::LampHigh
        | Mat::LampBulb
        | Mat::LampFog
        | Mat::LampSpot
        | Mat::LampTail
        | Mat::LampTailTurn
        | Mat::LampTailBrake
        | Mat::LampTailBrakeTurn
        | Mat::LampBrake
        | Mat::LampBrakeTurn
        | Mat::LampThird
        | Mat::LampReverse
        | Mat::LampTurn
        | Mat::LampMarker
        | Mat::NavRed
        | Mat::NavGreen
        | Mat::NavWhite
        | Mat::Window
        | Mat::FlashBlue
        | Mat::FlashRed
        | Mat::FlashAmber
        | Mat::FlashWhite
        | Mat::Engine
        | Mat::Engine2 => lamp(),
    }
}
