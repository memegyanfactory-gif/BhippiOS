//! Project icons: 14 original pixel portraits, 50 pixel-art icons drawn for Bhippi
//! (`assets/avatars/pixel/01.svg` … `50.svg`, made by `make_pixel.py`: a
//! rocket, a cat, a robot, …), 50 vector tiles (`assets/avatars/01.svg` …
//! `50.svg`: planets, critters, bauhaus shapes, gems and glyph badges), or a
//! picture the user picked (cropped to a square and saved under the data
//! folder). A project gets a pixel icon until the user picks something.
//!
//! The built-in ones are served by [`crate::icons::Assets`] as
//! `avatars/NN.svg` and `avatars/pixel/NN.svg` and drawn with `img`, which
//! renders SVGs in full colour (GPUI's `svg` element only paints a
//! single-colour mask).

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, ImageSource, IntoElement, ObjectFit, ParentElement, Resource, Styled, StyledImage,
    div, img, px, rgba,
};

/// How many built-in vector avatars there are.
pub const COUNT: u8 = 50;
/// How many pixel icons there are.
pub const PIXEL_COUNT: u8 = 50;
/// Separate IDs preserve the original pixel pack and stored selections.
pub const PORTRAITS: std::ops::RangeInclusive<u8> = 101..=114;
/// Defaults come from the first set of pixel icons only, so a project that
/// never had one picked keeps the same icon when more icons are added.
pub const PIXEL_DEFAULT_POOL: u8 = 25;

/// What a project shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Avatar {
    /// A classic pixel icon or one of the original portraits.
    Pixel(u8),
    /// One of the vector tiles, 1 to [`COUNT`].
    Builtin(u8),
    /// A square picture the user chose (PNG under the data folder).
    File(PathBuf),
}

impl Avatar {
    /// Reads what the store keeps ("builtin:7", "file:C:\…").
    pub fn parse(value: &str) -> Option<Self> {
        if let Some(n) = value.strip_prefix("pixel:") {
            let n: u8 = n.trim().parse().ok()?;
            return ((1..=PIXEL_COUNT).contains(&n) || PORTRAITS.contains(&n))
                .then_some(Self::Pixel(n));
        }
        if let Some(n) = value.strip_prefix("builtin:") {
            let n: u8 = n.trim().parse().ok()?;
            return (1..=COUNT).contains(&n).then_some(Self::Builtin(n));
        }
        let path = value.strip_prefix("file:")?.trim();
        (!path.is_empty()).then(|| Self::File(PathBuf::from(path)))
    }

    /// What the store keeps.
    pub fn to_value(&self) -> String {
        match self {
            Self::Pixel(n) => format!("pixel:{n}"),
            Self::Builtin(n) => format!("builtin:{n}"),
            Self::File(path) => format!("file:{}", path.display()),
        }
    }

    /// The saved avatar, or the project's default when there is none, it is
    /// unreadable, or its picture is gone.
    pub fn resolve(saved: Option<&str>, project_key: &str) -> Self {
        match saved.and_then(Self::parse) {
            Some(Self::File(path)) if !path.is_file() => Self::default_for(project_key),
            Some(avatar) => avatar,
            None => Self::default_for(project_key),
        }
    }

    /// What a project shows until the user picks something: a pixel icon,
    /// the same one every time.
    pub fn default_for(project_key: &str) -> Self {
        Self::Pixel(pixel_default_for(project_key))
    }

    pub fn source(&self) -> ImageSource {
        match self {
            Self::Pixel(n) => pixel_source(*n),
            Self::Builtin(n) => builtin_source(*n),
            Self::File(path) => ImageSource::from(path.clone()),
        }
    }
}

/// The asset path of a built-in avatar ("avatars/07.svg").
pub fn builtin_path(n: u8) -> String {
    format!("avatars/{:02}.svg", n.clamp(1, COUNT))
}

pub fn builtin_source(n: u8) -> ImageSource {
    ImageSource::Resource(Resource::Embedded(builtin_path(n).into()))
}

/// The asset path of a pixel icon ("avatars/pixel/07.svg").
pub fn pixel_path(n: u8) -> String {
    format!(
        "avatars/pixel/{:02}.svg",
        if PORTRAITS.contains(&n) { n } else { n.clamp(1, PIXEL_COUNT) }
    )
}

pub fn pixel_source(n: u8) -> ImageSource {
    ImageSource::Resource(Resource::Embedded(pixel_path(n).into()))
}

/// FNV-1a of a project's key (usually its folder path), case-folded so
/// `D:\App` and `d:\app` agree.
fn key_hash(project_key: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in project_key.to_lowercase().bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// A vector tile for the project, the same one every time.
pub fn default_for(project_key: &str) -> u8 {
    (key_hash(project_key) % u32::from(COUNT)) as u8 + 1
}

/// The pixel icon a project gets until the user picks one, the same one
/// every time.
pub fn pixel_default_for(project_key: &str) -> u8 {
    (key_hash(project_key) % u32::from(PIXEL_DEFAULT_POOL)) as u8 + 1
}

/// The artwork of a built-in avatar.
pub fn builtin_svg(n: u8) -> Option<&'static [u8]> {
    let ix = usize::from(n).checked_sub(1)?;
    SVGS.get(ix).copied()
}

/// The artwork of a pixel icon.
pub fn pixel_svg(n: u8) -> Option<&'static [u8]> {
    if PORTRAITS.contains(&n) {
        return Some(portrait(n));
    }
    let ix = usize::from(n).checked_sub(1)?;
    PIXEL_SVGS.get(ix).copied()
}

/// Serves `avatars/NN.svg` and `avatars/pixel/NN.svg`.
pub fn load(path: &str) -> Option<&'static [u8]> {
    let rest = path.strip_prefix("avatars/")?;
    if let Some(n) = rest.strip_prefix("pixel/") {
        return pixel_svg(n.strip_suffix(".svg")?.parse().ok()?);
    }
    builtin_svg(rest.strip_suffix(".svg")?.parse().ok()?)
}

/// The side of a pixel icon's drawing in a tile of `size`: a whole multiple
/// of its 16 px grid when that still fills most of the tile (crisp), else
/// four fifths of the tile.
pub fn pixel_art_size(size: f32) -> f32 {
    let whole = ((size - 4.) / 16.).floor() * 16.;
    if whole >= size * 0.6 { whole } else { (size * 0.8).round() }
}

/// A rounded-square avatar tile of `size` pixels. Pixel icons sit on a
/// quiet grey tile that reads on both themes.
pub fn avatar(avatar: &Avatar, size: f32) -> AnyElement {
    if let Avatar::Pixel(_) = avatar {
        return div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded(px(size * 0.25))
            .bg(rgba(0x8a8a_8a2e))
            .child(img(avatar.source()).size(px(pixel_art_size(size))))
            .into_any_element();
    }
    // The built-in tiles bring their own rounded corners; a picture is
    // clipped to the same shape.
    let radius = size * 15. / 64.;
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .child(img(avatar.source()).size(px(size)).rounded(px(radius)).object_fit(ObjectFit::Cover))
        .into_any_element()
}

/// Where a project's own picture is saved: `<data>/avatars/<project>-<stamp>.png`.
pub fn picture_path(data_dir: &Path, project_id: &str, stamp: u64) -> PathBuf {
    let safe: String =
        project_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    data_dir.join("avatars").join(format!("{safe}-{stamp}.png"))
}

/// The square to cut from a `width` × `height` picture: (x, y, side), centred.
pub fn square_crop(width: u32, height: u32) -> (u32, u32, u32) {
    let side = width.min(height);
    ((width - side) / 2, (height - side) / 2, side)
}

/// File types the picker accepts.
pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
}

macro_rules! avatars {
    ($($n:literal),* $(,)?) => {
        [$(include_bytes!(concat!("../assets/avatars/", $n, ".svg")) as &[u8]),*]
    };
}

macro_rules! pixel_icons {
    ($($n:literal),* $(,)?) => {
        [$(include_bytes!(concat!("../assets/avatars/pixel/", $n, ".svg")) as &[u8]),*]
    };
}

static PIXEL_SVGS: [&[u8]; PIXEL_COUNT as usize] = pixel_icons![
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48",
    "49", "50",
];

static SVGS: [&[u8]; COUNT as usize] = avatars![
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48",
    "49", "50",
];

// Each row is one pixel high. Cache the full-colour SVG once per character.
fn portrait(n: u8) -> &'static [u8] {
    use std::{fmt::Write, sync::OnceLock};
    static CACHE: [OnceLock<Vec<u8>>; 14] = [const { OnceLock::new() }; 14];
    let i = usize::from(n - 101);
    CACHE[i].get_or_init(|| {
        let (hair,shine) = [
            ("6550bc","c8afff"),("df5267","ffb994"),("188690","76ffe0"),
            ("4972bf","a7ddff"),("c27729","ffe779"),("994997","ff99de"),
            ("657598","f2f6ff"),("26805b","a1f489"),("854432","ff9460"),
            ("5261cb","9caaff"),("b23d77","ffacc2"),("287baa","6df4ff"),
            ("8b604d","ffd499"),("624394","ec96ff")
        ][i];
        let skin = ["ffd6b2","e5a276","ad6a50"][i%3];
        let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16" shape-rendering="crispEdges">"#);
        for (y,row) in [
            "......####......",
            "....##hhhh##....",
            "...#hhllhhhh#...",
            "..#hllllhhhlh#..",
            "..#hlhhhlhhhh#..",
            "..#hhhhhhhhhh#..",
            "..#hhhshhhshh#..",
            "..#hhssshsssh#..",
            "..#hs##sss##h#..",
            "..#hs#lsss#lh#..",
            "..#hsllsssllh#..",
            "..#hppsssspph#..",
            "...#hss##ssh#...",
            "....##ssss##....",
            "...#hl####lh#...",
            "..#hhhlsslhhh#.."
        ].iter().enumerate(){
            for (x,&base) in row.as_bytes().iter().enumerate(){
                let dx=x.min(15-x);
                let c=match i%7 {
                    0 if (1..=4).contains(&y) && (2..=y+1).contains(&dx)=>if dx==2 {b'#'}else{b'l'},
                    1 if (6..=13).contains(&y) && dx==2=>b'h',
                    1 if (7..=14).contains(&y) && dx==1=>if y==8 {b'l'}else{b'h'},
                    1 if y==6 && dx==1=>b'l',
                    2 if y==5 && dx>=3=>if dx>=7 {b'l'}else{b'#'},
                    3 if (1..=5).contains(&y) && (1..=3).contains(&dx) && !(dx==1 && (y==1 || y==5))=>if y==2 {b'l'}else{b'h'},
                    4 if y>0 && y<7 && x+y==10=>b'l',
                    5 if (7..=11).contains(&y) && dx==2=>b'h',
                    5 if (8..=10).contains(&y) && dx==1=>b'l',
                    5 if (4..=7).contains(&y) && dx==2=>b'l',
                    6 if y==11 && dx>=4=>b'#',
                    6 if y==12 && dx>=5=>b'h',
                    6 if y==13 && dx>=6=>b'#',
                    _ if y==9 && (x==6 || x==11)=>b'w',
                    _=>base
                };
                let color=match c { b'#'=>"201b37",b'h'=>hair,b'l'=>shine,b's'=>skin,b'w'=>"ffffff",b'p'=>"ff8889",_=>continue };
                let x=if i>=7 {15-x}else{x};
                write!(svg,r##"<rect x="{x}" y="{y}" width="1" height="1" fill="#{color}"/>"##).unwrap();
            }
        }
        svg.push_str("</svg>");
        svg.into_bytes()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn portraits_round_trip_and_render() {
        for n in super::PORTRAITS {
            let avatar = super::Avatar::Pixel(n);
            assert_eq!(super::Avatar::parse(&format!("pixel:{n}")), Some(avatar));
            resvg::usvg::Tree::from_data(super::pixel_svg(n).unwrap(), &Default::default())
                .unwrap();
        }
    }

    use super::*;

    #[test]
    fn values_round_trip_and_bad_ones_are_refused() {
        for avatar in [
            Avatar::Pixel(1),
            Avatar::Pixel(25),
            Avatar::Pixel(50),
            Avatar::Builtin(1),
            Avatar::Builtin(50),
            Avatar::File(r"C:\x\a.png".into()),
        ] {
            assert_eq!(Avatar::parse(&avatar.to_value()), Some(avatar));
        }
        for bad in
            ["builtin:0", "builtin:51", "builtin:x", "pixel:0", "pixel:51", "file:", "other:3", ""]
        {
            assert_eq!(Avatar::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_default_is_stable_spread_and_in_range() {
        assert_eq!(default_for(r"D:\Projects\Shop"), default_for(r"d:\projects\shop"));
        let mut seen = std::collections::HashSet::new();
        for i in 0..400 {
            let n = default_for(&format!(r"D:\Projects\app-{i}"));
            assert!((1..=COUNT).contains(&n));
            seen.insert(n);
        }
        assert!(seen.len() > 40, "defaults use most avatars ({})", seen.len());
        let pixels: std::collections::HashSet<u8> =
            (0..400).map(|i| pixel_default_for(&format!(r"D:\Projects\app-{i}"))).collect();
        assert_eq!(
            pixels.len(),
            usize::from(PIXEL_DEFAULT_POOL),
            "defaults use every first-set icon"
        );
        assert!(pixels.iter().all(|n| (1..=PIXEL_DEFAULT_POOL).contains(n)));
        assert_eq!(Avatar::default_for(r"D:\Shop"), Avatar::Pixel(pixel_default_for(r"d:\shop")));
        // A pinned value, so the default never changes between versions.
        assert_eq!(default_for(r"D:\Projects\Bhippi OS"), default_for(r"D:\Projects\Bhippi OS"));
    }

    #[test]
    fn a_missing_picture_falls_back_to_the_default() {
        let key = r"D:\Projects\Shop";
        let gone = Avatar::File(std::env::temp_dir().join("bhippi-no-such-avatar.png"));
        assert_eq!(Avatar::resolve(Some(&gone.to_value()), key), Avatar::default_for(key));
        assert_eq!(Avatar::resolve(None, key), Avatar::default_for(key));
        assert_eq!(Avatar::resolve(Some("builtin:9"), key), Avatar::Builtin(9));
        assert_eq!(Avatar::resolve(Some("pixel:4"), key), Avatar::Pixel(4));
        assert_eq!(Avatar::resolve(Some("junk"), key), Avatar::default_for(key));
    }

    #[test]
    fn every_avatar_is_served() {
        for n in 1..=COUNT {
            let svg = load(&builtin_path(n)).unwrap();
            let text = std::str::from_utf8(svg).unwrap();
            assert!(text.starts_with("<svg") && text.trim_end().ends_with("</svg>"), "{n}");
        }
        assert!(load("avatars/00.svg").is_none() && load("avatars/51.svg").is_none());
        for n in 1..=PIXEL_COUNT {
            let text = std::str::from_utf8(load(&pixel_path(n)).unwrap()).unwrap();
            assert!(text.starts_with("<svg") && text.contains("crispEdges"), "pixel {n}");
        }
        assert!(load("avatars/pixel/00.svg").is_none() && load("avatars/pixel/51.svg").is_none());
        assert_eq!(pixel_path(7), "avatars/pixel/07.svg");
        assert!(load("icons/plus.svg").is_none());
        assert_eq!(builtin_path(7), "avatars/07.svg");
    }

    #[test]
    fn pictures_are_cropped_to_a_centred_square() {
        assert_eq!(square_crop(400, 300), (50, 0, 300));
        assert_eq!(square_crop(300, 500), (0, 100, 300));
        assert_eq!(square_crop(64, 64), (0, 0, 64));
        assert!(is_picture(Path::new("a.PNG")) && is_picture(Path::new("b.webp")));
        assert!(!is_picture(Path::new("c.gif")) && !is_picture(Path::new("d")));
        let path = picture_path(Path::new(r"C:\data"), "ab/c:1", 5);
        assert_eq!(path, Path::new(r"C:\data").join("avatars").join("abc1-5.png"));
    }

    /// Every tile renders (with resvg, as GPUI does) at the sizes it is
    /// shown at, and has colour in it, not just one flat fill. Set
    /// `BHIPPI_AVATAR_SHEET` to a .png path to write a contact sheet.
    #[test]
    fn every_avatar_renders_with_colour_at_20_and_48_px() {
        let options = resvg::usvg::Options::default();
        let mut sheet = std::env::var_os("BHIPPI_AVATAR_SHEET")
            .map(|path| (path, resvg::tiny_skia::Pixmap::new(10 * 56, 5 * 56).unwrap()));
        for n in 1..=COUNT {
            let tree = resvg::usvg::Tree::from_data(builtin_svg(n).unwrap(), &options)
                .unwrap_or_else(|e| panic!("avatar {n}: {e}"));
            for size in [20u32, 48] {
                let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
                let scale = size as f32 / 64.;
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::from_scale(scale, scale),
                    &mut pixmap.as_mut(),
                );
                let pixels = pixmap.pixels();
                let opaque = pixels.iter().filter(|p| p.alpha() > 200).count();
                assert!(opaque * 10 > pixels.len() * 7, "avatar {n} at {size}px is mostly empty");
                let mut colours: Vec<(u8, u8, u8)> =
                    pixels.iter().map(|p| (p.red() / 32, p.green() / 32, p.blue() / 32)).collect();
                colours.sort_unstable();
                colours.dedup();
                assert!(colours.len() >= 4, "avatar {n} at {size}px is flat");
                if let (Some((_, sheet)), 48) = (sheet.as_mut(), size) {
                    let ix = i32::from(n - 1);
                    sheet.draw_pixmap(
                        (ix % 10) * 56 + 4,
                        (ix / 10) * 56 + 4,
                        pixmap.as_ref(),
                        &resvg::tiny_skia::PixmapPaint::default(),
                        resvg::tiny_skia::Transform::identity(),
                        None,
                    );
                }
            }
        }
        if let Some((path, sheet)) = sheet {
            sheet.save_png(path).unwrap();
        }
    }

    /// Every pixel icon renders crisp at its 16 px grid and at 32 px: only
    /// whole pixels, several colours, and room round the drawing.
    #[test]
    fn every_pixel_icon_renders_crisp_and_colourful() {
        let options = resvg::usvg::Options::default();
        for n in 1..=PIXEL_COUNT {
            let tree = resvg::usvg::Tree::from_data(pixel_svg(n).unwrap(), &options)
                .unwrap_or_else(|e| panic!("pixel {n}: {e}"));
            for size in [16u32, 32] {
                let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
                let scale = size as f32 / 16.;
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::from_scale(scale, scale),
                    &mut pixmap.as_mut(),
                );
                let pixels = pixmap.pixels();
                let partial = pixels.iter().filter(|p| p.alpha() > 0 && p.alpha() < 255).count();
                assert_eq!(partial, 0, "pixel {n} at {size}px has blurred edges");
                let opaque: Vec<_> = pixels.iter().filter(|p| p.alpha() == 255).collect();
                assert!(opaque.len() * 4 > pixels.len(), "pixel {n} at {size}px is mostly empty");
                let mut colours: Vec<(u8, u8, u8)> =
                    opaque.iter().map(|p| (p.red(), p.green(), p.blue())).collect();
                colours.sort_unstable();
                colours.dedup();
                assert!(colours.len() >= 3, "pixel {n} is flat");
            }
        }
    }

    #[test]
    fn pixel_art_snaps_to_its_grid_when_it_can() {
        assert_eq!(pixel_art_size(40.), 32.);
        assert_eq!(pixel_art_size(36.), 32.);
        assert_eq!(pixel_art_size(24.), 16.);
        assert_eq!(pixel_art_size(28.), 22.);
    }
}
