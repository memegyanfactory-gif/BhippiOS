//! The device models the pane can show.
//!
//! Sizes are the makers' published screen sizes. Corner radii, cut-out
//! shapes and the Android safe-area numbers are close estimates for drawing
//! and for the layout preview: a running Android device reports its own.

/// Which kind of body to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Phone,
    Foldable,
    Tablet,
}

/// The system a model really runs (an iPhone can only be previewed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Android,
    Ios,
    Ipados,
}

/// What interrupts the top of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cutout {
    None,
    /// A round camera hole, centred.
    PunchHole,
    /// A pill-shaped island, centred.
    Island,
    /// A wide notch attached to the top edge.
    Notch,
    /// An upright pill in the top corner (a wide foldable's cover screen).
    CornerIsland,
}

/// The picker's sections, in the order it lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    AndroidPhones,
    Foldables,
    AndroidTablets,
    Iphones,
    Ipads,
    Custom,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::AndroidPhones,
        Self::Foldables,
        Self::AndroidTablets,
        Self::Iphones,
        Self::Ipads,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AndroidPhones => "Android phones",
            Self::Foldables => "Foldables",
            Self::AndroidTablets => "Android tablets",
            Self::Iphones => "iPhones",
            Self::Ipads => "iPads",
            Self::Custom => "Custom",
        }
    }
}

/// A foldable's other screen: the big inner one, or a flip phone's small
/// cover screen. Sizes are as held with the hinge upright.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AltScreen {
    /// What the toolbar calls switching to it ("Unfold", "Cover screen").
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub pixel_ratio: f32,
    pub inches: f32,
    pub corner_radius: u32,
    pub cutout: Cutout,
    /// The fold runs down the middle of this screen.
    pub hinge: bool,
}

/// One device model. Sizes are for portrait.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceSpec {
    /// Stable id, saved in settings and used by tools ("pixel-8").
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    pub family: Family,
    pub system: System,
    /// Screen size in real pixels.
    pub width: u32,
    pub height: u32,
    /// The screen in layout units (dp on Android, pt on Apple devices).
    pub points: (u32, u32),
    /// Real pixels per layout unit.
    pub pixel_ratio: f32,
    /// The screen's diagonal.
    pub inches: f32,
    /// The screen's corner radius, in real pixels.
    pub corner_radius: u32,
    pub cutout: Cutout,
    /// Layout units the system keeps at the top and bottom, in portrait.
    pub safe_top: u32,
    pub safe_bottom: u32,
    /// A swipe bar at the bottom in place of a home button.
    pub home_indicator: bool,
    pub alt: Option<AltScreen>,
}

/// The largest side a custom size may have, in pixels.
pub const CUSTOM_MAX: u32 = 4000;
/// The smallest.
pub const CUSTOM_MIN: u32 = 200;

impl DeviceSpec {
    /// The screen in layout units.
    pub fn points(&self) -> (u32, u32) {
        self.points
    }

    /// Whether Bhippi can run the real system (Android) or only lay a web
    /// page out at this size (Apple devices).
    pub fn preview_only(&self) -> bool {
        self.system != System::Android
    }

    pub fn group(&self) -> Group {
        match (self.id, self.system, self.family) {
            ("custom", ..) => Group::Custom,
            (_, System::Ios, _) => Group::Iphones,
            (_, System::Ipados, _) => Group::Ipads,
            (_, _, Family::Foldable) => Group::Foldables,
            (_, _, Family::Tablet) => Group::AndroidTablets,
            (_, _, Family::Phone) => Group::AndroidPhones,
        }
    }

    /// One line for the picker: `6.2″ · 1080 × 2400`.
    pub fn summary(&self) -> String {
        format!("{:.1}″ · {} × {}", self.inches, self.width, self.height)
    }

    /// A size the user typed: `None` when a number is out of range.
    pub fn custom(width: u32, height: u32, pixel_ratio: f32) -> Option<Self> {
        let side = |v: u32| (CUSTOM_MIN..=CUSTOM_MAX).contains(&v);
        if !side(width) || !side(height) || !(1. ..=4.).contains(&pixel_ratio) {
            return None;
        }
        let points = (units(width, pixel_ratio), units(height, pixel_ratio));
        let diagonal = ((width * width + height * height) as f32).sqrt();
        Some(Self {
            id: "custom",
            name: "Custom size",
            maker: "Custom",
            family: if points.0.min(points.1) >= 600 { Family::Tablet } else { Family::Phone },
            system: System::Android,
            width,
            height,
            points,
            pixel_ratio,
            inches: diagonal / (160. * pixel_ratio),
            corner_radius: 0,
            cutout: Cutout::None,
            safe_top: 24,
            safe_bottom: 24,
            home_indicator: false,
            alt: None,
        })
    }

    const fn with_alt(mut self, alt: AltScreen) -> Self {
        self.family = Family::Foldable;
        self.alt = Some(alt);
        self
    }
}

const fn units(pixels: u32, ratio: f32) -> u32 {
    (pixels as f32 / ratio + 0.5) as u32
}

/// An Android model. `radius` is in pixels.
#[allow(clippy::too_many_arguments)]
const fn android(
    id: &'static str,
    name: &'static str,
    maker: &'static str,
    family: Family,
    size: (u32, u32),
    ratio: f32,
    inches: f32,
    radius: u32,
    cutout: Cutout,
) -> DeviceSpec {
    DeviceSpec {
        id,
        name,
        maker,
        family,
        system: System::Android,
        width: size.0,
        height: size.1,
        points: (units(size.0, ratio), units(size.1, ratio)),
        pixel_ratio: ratio,
        inches,
        corner_radius: radius,
        cutout,
        safe_top: if matches!(cutout, Cutout::None) { 24 } else { 36 },
        safe_bottom: 24,
        home_indicator: false,
        alt: None,
    }
}

const fn phone(
    id: &'static str,
    name: &'static str,
    maker: &'static str,
    size: (u32, u32),
    ratio: f32,
    inches: f32,
    radius: u32,
) -> DeviceSpec {
    android(id, name, maker, Family::Phone, size, ratio, inches, radius, Cutout::PunchHole)
}

const fn tablet(
    id: &'static str,
    name: &'static str,
    maker: &'static str,
    size: (u32, u32),
    ratio: f32,
    inches: f32,
    radius: u32,
) -> DeviceSpec {
    android(id, name, maker, Family::Tablet, size, ratio, inches, radius, Cutout::None)
}

/// An iPhone. `radius` and `safe_top` are in points. The ratio is the real
/// pixels per point (2.88 on the 13 mini, which iOS draws at 3 and shrinks).
#[allow(clippy::too_many_arguments)]
const fn iphone(
    id: &'static str,
    name: &'static str,
    size: (u32, u32),
    points: (u32, u32),
    inches: f32,
    radius: u32,
    cutout: Cutout,
    safe_top: u32,
) -> DeviceSpec {
    let ratio = size.0 as f32 / points.0 as f32;
    let home_button = matches!(cutout, Cutout::None);
    DeviceSpec {
        id,
        name,
        maker: "Apple",
        family: Family::Phone,
        system: System::Ios,
        width: size.0,
        height: size.1,
        points,
        pixel_ratio: ratio,
        inches,
        corner_radius: (radius as f32 * ratio) as u32,
        cutout,
        safe_top,
        safe_bottom: if home_button { 0 } else { 34 },
        home_indicator: !home_button,
        alt: None,
    }
}

const fn ipad(id: &'static str, name: &'static str, size: (u32, u32), inches: f32) -> DeviceSpec {
    DeviceSpec {
        id,
        name,
        maker: "Apple",
        family: Family::Tablet,
        system: System::Ipados,
        width: size.0,
        height: size.1,
        points: (size.0 / 2, size.1 / 2),
        pixel_ratio: 2.,
        inches,
        corner_radius: 36,
        cutout: Cutout::None,
        safe_top: 24,
        safe_bottom: 20,
        home_indicator: true,
        alt: None,
    }
}

/// A flip phone's small outer screen.
const fn cover(size: (u32, u32), ratio: f32, inches: f32, radius: u32) -> AltScreen {
    AltScreen {
        label: "Cover screen",
        width: size.0,
        height: size.1,
        pixel_ratio: ratio,
        inches,
        corner_radius: radius,
        cutout: Cutout::None,
        hinge: false,
    }
}

const fn inner(size: (u32, u32), ratio: f32, inches: f32, radius: u32) -> AltScreen {
    AltScreen {
        label: "Unfold",
        width: size.0,
        height: size.1,
        pixel_ratio: ratio,
        inches,
        corner_radius: radius,
        cutout: Cutout::None,
        hinge: true,
    }
}

use Cutout::{Island, Notch};

const CATALOG: &[DeviceSpec] = &[
    // Android phones.
    phone("pixel-6a", "Pixel 6a", "Google", (1080, 2400), 2.625, 6.1, 90),
    phone("pixel-7", "Pixel 7", "Google", (1080, 2400), 2.625, 6.3, 90),
    phone("pixel-8", "Pixel 8", "Google", (1080, 2400), 2.625, 6.2, 104),
    phone("pixel-8-pro", "Pixel 8 Pro", "Google", (1344, 2992), 3., 6.7, 120),
    phone("pixel-9", "Pixel 9", "Google", (1080, 2424), 2.625, 6.3, 110),
    phone("pixel-9a", "Pixel 9a", "Google", (1080, 2424), 2.625, 6.3, 110),
    phone("pixel-9-pro-xl", "Pixel 9 Pro XL", "Google", (1344, 2992), 3., 6.8, 130),
    phone("galaxy-s23", "Galaxy S23", "Samsung", (1080, 2340), 3., 6.1, 90),
    phone("galaxy-s24", "Galaxy S24", "Samsung", (1080, 2340), 3., 6.2, 96),
    phone("galaxy-s24-ultra", "Galaxy S24 Ultra", "Samsung", (1440, 3120), 3.75, 6.8, 40),
    phone("galaxy-s25", "Galaxy S25", "Samsung", (1080, 2340), 3., 6.2, 96),
    phone("galaxy-a54", "Galaxy A54", "Samsung", (1080, 2340), 2.625, 6.4, 80),
    phone("oneplus-12", "OnePlus 12", "OnePlus", (1440, 3168), 3.5, 6.82, 130),
    phone("redmi-note-13", "Redmi Note 13", "Xiaomi", (1080, 2400), 2.75, 6.67, 90),
    phone("pixel-10", "Pixel 10", "Google", (1080, 2424), 2.625, 6.3, 110),
    phone("pixel-10a", "Pixel 10a", "Google", (1080, 2424), 2.625, 6.3, 110),
    phone("pixel-10-pro", "Pixel 10 Pro", "Google", (1280, 2856), 3.125, 6.3, 130),
    phone("pixel-10-pro-xl", "Pixel 10 Pro XL", "Google", (1344, 2992), 3.25, 6.8, 136),
    phone("pixel-11", "Pixel 11", "Google", (1080, 2424), 2.625, 6.3, 110),
    phone("pixel-11-pro", "Pixel 11 Pro", "Google", (1280, 2856), 3.125, 6.3, 130),
    phone("pixel-11-pro-xl", "Pixel 11 Pro XL", "Google", (1344, 2992), 3.25, 6.8, 136),
    phone("galaxy-s25-plus", "Galaxy S25+", "Samsung", (1440, 3120), 3.5, 6.7, 130),
    phone("galaxy-s25-ultra", "Galaxy S25 Ultra", "Samsung", (1440, 3120), 3.5, 6.9, 90),
    phone("galaxy-s26", "Galaxy S26", "Samsung", (1080, 2340), 3., 6.3, 100),
    phone("galaxy-s26-plus", "Galaxy S26+", "Samsung", (1440, 3120), 3.5, 6.7, 130),
    phone("galaxy-s26-ultra", "Galaxy S26 Ultra", "Samsung", (1440, 3120), 3.5, 6.9, 120),
    phone("galaxy-a56", "Galaxy A56", "Samsung", (1080, 2340), 2.625, 6.7, 80),
    phone("oneplus-13", "OnePlus 13", "OnePlus", (1440, 3168), 3.5, 6.82, 130),
    phone("oneplus-15", "OnePlus 15", "OnePlus", (1272, 2772), 3., 6.78, 120),
    phone("nothing-phone-3", "Nothing Phone (3)", "Nothing", (1260, 2800), 3., 6.67, 110),
    phone("xiaomi-15", "Xiaomi 15", "Xiaomi", (1200, 2670), 3., 6.36, 110),
    android(
        "small-phone",
        "Small phone",
        "Generic",
        Family::Phone,
        (720, 1280),
        2.,
        4.6,
        0,
        Cutout::None,
    ),
    phone("large-phone", "Large phone", "Generic", (1440, 3200), 3.5, 6.8, 120),
    // Foldables: the screen shown first, then the other one.
    phone("pixel-fold", "Pixel Fold", "Google", (1080, 2092), 2.625, 5.8, 80).with_alt(inner(
        (2208, 1840),
        2.625,
        7.6,
        60,
    )),
    phone("galaxy-z-fold-5", "Galaxy Z Fold 5", "Samsung", (904, 2316), 2.625, 6.2, 50)
        .with_alt(inner((1812, 2176), 2.625, 7.6, 50)),
    phone("galaxy-z-flip-5", "Galaxy Z Flip 5", "Samsung", (1080, 2640), 2.625, 6.7, 90).with_alt(
        AltScreen {
            label: "Cover screen",
            width: 720,
            height: 748,
            pixel_ratio: 2.,
            inches: 3.4,
            corner_radius: 60,
            cutout: Cutout::None,
            hinge: false,
        },
    ),
    phone("pixel-10-pro-fold", "Pixel 10 Pro Fold", "Google", (1080, 2364), 2.625, 6.4, 90)
        .with_alt(inner((2076, 2152), 3., 8., 70)),
    phone("pixel-11-pro-fold", "Pixel 11 Pro Fold", "Google", (1080, 2342), 2.625, 6.5, 90)
        .with_alt(inner((2076, 2152), 3., 8., 70)),
    phone("galaxy-z-fold-6", "Galaxy Z Fold 6", "Samsung", (968, 2376), 3., 6.3, 30)
        .with_alt(inner((1856, 2160), 3., 7.6, 30)),
    phone("galaxy-z-fold-7", "Galaxy Z Fold 7", "Samsung", (1080, 2520), 2.625, 6.5, 70)
        .with_alt(inner((1968, 2184), 2.625, 8., 60)),
    // The wide one: its inner screen is wider than tall when opened.
    phone("galaxy-z-fold-8", "Galaxy Z Fold 8", "Samsung", (1248, 1972), 3., 5.5, 80)
        .with_alt(inner((2448, 1848), 3., 7.6, 60)),
    phone(
        "galaxy-z-fold-8-ultra",
        "Galaxy Z Fold 8 Ultra",
        "Samsung",
        (1080, 2520),
        2.625,
        6.5,
        70,
    )
    .with_alt(inner((2256, 2504), 3., 8., 60)),
    phone("galaxy-z-flip-6", "Galaxy Z Flip 6", "Samsung", (1080, 2640), 2.75, 6.7, 90)
        .with_alt(cover((720, 748), 2., 3.4, 60)),
    phone("galaxy-z-flip-7", "Galaxy Z Flip 7", "Samsung", (1080, 2520), 2.625, 6.9, 90)
        .with_alt(cover((948, 1048), 2.25, 4.1, 90)),
    phone("galaxy-z-flip-8", "Galaxy Z Flip 8", "Samsung", (1080, 2520), 2.625, 6.9, 90)
        .with_alt(cover((948, 1048), 2.25, 4.1, 90)),
    // Android tablets.
    tablet("galaxy-tab-s11", "Galaxy Tab S11", "Samsung", (1600, 2560), 2., 11., 40),
    tablet("oneplus-pad-3", "OnePlus Pad 3", "OnePlus", (2400, 3392), 2., 13.2, 50),
    tablet("pixel-tablet", "Pixel Tablet", "Google", (1600, 2560), 2., 10.95, 48),
    tablet("galaxy-tab-s9", "Galaxy Tab S9", "Samsung", (1600, 2560), 2., 11., 40),
    tablet("tablet-10", "10-inch tablet", "Generic", (1200, 1920), 1.5, 10.1, 24),
    // iPhones: every model the current iOS runs on, newest first.
    // The Duo's cover screen is shown first; opened, its inner screen is
    // wider than tall, drawn at 3x and shrunk to 2.81 real pixels a point.
    iphone("iphone-duo", "iPhone Duo", (1398, 2034), (466, 678), 5.4, 50, Cutout::CornerIsland, 24)
        .with_alt(inner((2670, 1878), 2.807, 7.6, 130)),
    iphone("iphone-18-pro", "iPhone 18 Pro", (1206, 2622), (402, 874), 6.3, 62, Island, 62),
    iphone("iphone-18-pro-max", "iPhone 18 Pro Max", (1320, 2868), (440, 956), 6.9, 62, Island, 62),
    iphone("iphone-17", "iPhone 17", (1206, 2622), (402, 874), 6.3, 62, Island, 62),
    iphone("iphone-17e", "iPhone 17e", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-air", "iPhone Air", (1260, 2736), (420, 912), 6.5, 62, Island, 68),
    iphone("iphone-17-pro", "iPhone 17 Pro", (1206, 2622), (402, 874), 6.3, 62, Island, 62),
    iphone("iphone-17-pro-max", "iPhone 17 Pro Max", (1320, 2868), (440, 956), 6.9, 62, Island, 62),
    iphone("iphone-16", "iPhone 16", (1179, 2556), (393, 852), 6.1, 55, Island, 59),
    iphone("iphone-16e", "iPhone 16e", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-16-plus", "iPhone 16 Plus", (1290, 2796), (430, 932), 6.7, 55, Island, 59),
    iphone("iphone-16-pro", "iPhone 16 Pro", (1206, 2622), (402, 874), 6.3, 62, Island, 62),
    iphone("iphone-16-pro-max", "iPhone 16 Pro Max", (1320, 2868), (440, 956), 6.9, 62, Island, 62),
    iphone("iphone-15", "iPhone 15", (1179, 2556), (393, 852), 6.1, 55, Island, 59),
    iphone("iphone-15-plus", "iPhone 15 Plus", (1290, 2796), (430, 932), 6.7, 55, Island, 59),
    iphone("iphone-15-pro", "iPhone 15 Pro", (1179, 2556), (393, 852), 6.1, 55, Island, 59),
    iphone("iphone-15-pro-max", "iPhone 15 Pro Max", (1290, 2796), (430, 932), 6.7, 55, Island, 59),
    iphone("iphone-14", "iPhone 14", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-14-plus", "iPhone 14 Plus", (1284, 2778), (428, 926), 6.7, 53, Notch, 47),
    iphone("iphone-14-pro", "iPhone 14 Pro", (1179, 2556), (393, 852), 6.1, 55, Island, 59),
    iphone("iphone-14-pro-max", "iPhone 14 Pro Max", (1290, 2796), (430, 932), 6.7, 55, Island, 59),
    iphone("iphone-13-mini", "iPhone 13 mini", (1080, 2340), (375, 812), 5.4, 44, Notch, 50),
    iphone("iphone-13", "iPhone 13", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-13-pro", "iPhone 13 Pro", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-13-pro-max", "iPhone 13 Pro Max", (1284, 2778), (428, 926), 6.7, 53, Notch, 47),
    iphone("iphone-12-mini", "iPhone 12 mini", (1080, 2340), (375, 812), 5.4, 44, Notch, 50),
    iphone("iphone-12", "iPhone 12", (1170, 2532), (390, 844), 6.1, 47, Notch, 47),
    iphone("iphone-12-pro-max", "iPhone 12 Pro Max", (1284, 2778), (428, 926), 6.7, 53, Notch, 47),
    iphone("iphone-11", "iPhone 11", (828, 1792), (414, 896), 6.1, 41, Notch, 48),
    iphone("iphone-11-pro", "iPhone 11 Pro", (1125, 2436), (375, 812), 5.8, 39, Notch, 44),
    iphone("iphone-11-pro-max", "iPhone 11 Pro Max", (1242, 2688), (414, 896), 6.5, 39, Notch, 44),
    iphone("iphone-se-3", "iPhone SE (3rd gen)", (750, 1334), (375, 667), 4.7, 0, Cutout::None, 20),
    // iPads.
    ipad("ipad-mini-a20", "iPad mini (A20 Pro)", (1512, 2316), 8.5),
    ipad("ipad-mini", "iPad mini (A17 Pro)", (1488, 2266), 8.3),
    ipad("ipad-10", "iPad (10th gen)", (1640, 2360), 10.9),
    ipad("ipad-11", "iPad (A16)", (1640, 2360), 10.9),
    ipad("ipad-air-11", "iPad Air 11", (1640, 2360), 10.9),
    ipad("ipad-air-13", "iPad Air 13", (2048, 2732), 12.9),
    ipad("ipad-pro-11", "iPad Pro 11", (1668, 2420), 11.1),
    ipad("ipad-pro-13", "iPad Pro 13", (2064, 2752), 13.),
];

/// Every model, in the order the picker lists them.
pub fn catalog() -> &'static [DeviceSpec] {
    CATALOG
}

/// The model with this id.
pub fn find(id: &str) -> Option<&'static DeviceSpec> {
    CATALOG.iter().find(|d| d.id == id)
}

/// The models matching every word of `query` (in the name, the maker or
/// the system), in catalogue order; all of them for an empty query.
pub fn search(query: &str) -> Vec<&'static DeviceSpec> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    CATALOG
        .iter()
        .filter(|d| {
            let system = match d.system {
                System::Android => "android",
                System::Ios => "ios iphone apple",
                System::Ipados => "ipados ipad apple",
            };
            let family = match d.family {
                Family::Phone => "phone",
                Family::Foldable => "foldable fold",
                Family::Tablet => "tablet",
            };
            let hay = format!("{} {} {system} {family}", d.name, d.maker).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}
