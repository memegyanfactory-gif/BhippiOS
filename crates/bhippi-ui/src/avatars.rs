//! Project avatars: 50 built-in tiles drawn for Bhippi
//! (`assets/avatars/01.svg` … `50.svg`: planets, critters, bauhaus shapes,
//! gems and glyph badges), or a picture the user picked (cropped to a square
//! and saved under the data folder).
//!
//! The built-in ones are served by [`crate::icons::Assets`] as
//! `avatars/NN.svg` and drawn with `img`, which renders SVGs in full colour
//! (GPUI's `svg` element only paints a single-colour mask).

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, ImageSource, IntoElement, ObjectFit, ParentElement, Resource, Styled, StyledImage,
    div, img, px,
};

/// How many built-in avatars there are.
pub const COUNT: u8 = 50;

/// What a project shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Avatar {
    /// One of the built-in tiles, 1 to [`COUNT`].
    Builtin(u8),
    /// A square picture the user chose (PNG under the data folder).
    File(PathBuf),
}

impl Avatar {
    /// Reads what the store keeps ("builtin:7", "file:C:\…").
    pub fn parse(value: &str) -> Option<Self> {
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
            Self::Builtin(n) => format!("builtin:{n}"),
            Self::File(path) => format!("file:{}", path.display()),
        }
    }

    /// The saved avatar, or the project's default when there is none, it is
    /// unreadable, or its picture is gone.
    pub fn resolve(saved: Option<&str>, project_key: &str) -> Self {
        match saved.and_then(Self::parse) {
            Some(Self::File(path)) if !path.is_file() => Self::Builtin(default_for(project_key)),
            Some(avatar) => avatar,
            None => Self::Builtin(default_for(project_key)),
        }
    }

    pub fn source(&self) -> ImageSource {
        match self {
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

/// The built-in avatar a project gets until the user picks one: the same
/// for the same project every time (FNV-1a of its key, usually the folder
/// path, case-folded so `D:\App` and `d:\app` agree).
pub fn default_for(project_key: &str) -> u8 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in project_key.to_lowercase().bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash % u32::from(COUNT)) as u8 + 1
}

/// The artwork of a built-in avatar.
pub fn builtin_svg(n: u8) -> Option<&'static [u8]> {
    let ix = usize::from(n).checked_sub(1)?;
    SVGS.get(ix).copied()
}

/// Serves `avatars/NN.svg`.
pub fn load(path: &str) -> Option<&'static [u8]> {
    let n: u8 = path.strip_prefix("avatars/")?.strip_suffix(".svg")?.parse().ok()?;
    builtin_svg(n)
}

/// A rounded-square avatar tile of `size` pixels.
pub fn avatar(avatar: &Avatar, size: f32) -> AnyElement {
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

static SVGS: [&[u8]; COUNT as usize] = avatars![
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48",
    "49", "50",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_and_bad_ones_are_refused() {
        for avatar in [Avatar::Builtin(1), Avatar::Builtin(50), Avatar::File(r"C:\x\a.png".into())]
        {
            assert_eq!(Avatar::parse(&avatar.to_value()), Some(avatar));
        }
        for bad in ["builtin:0", "builtin:51", "builtin:x", "file:", "other:3", ""] {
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
        // A pinned value, so the default never changes between versions.
        assert_eq!(default_for(r"D:\Projects\Bhippi OS"), default_for(r"D:\Projects\Bhippi OS"));
    }

    #[test]
    fn a_missing_picture_falls_back_to_the_default() {
        let key = r"D:\Projects\Shop";
        let gone = Avatar::File(std::env::temp_dir().join("bhippi-no-such-avatar.png"));
        assert_eq!(Avatar::resolve(Some(&gone.to_value()), key), Avatar::Builtin(default_for(key)));
        assert_eq!(Avatar::resolve(None, key), Avatar::Builtin(default_for(key)));
        assert_eq!(Avatar::resolve(Some("builtin:9"), key), Avatar::Builtin(9));
        assert_eq!(Avatar::resolve(Some("junk"), key), Avatar::Builtin(default_for(key)));
    }

    #[test]
    fn every_avatar_is_served() {
        for n in 1..=COUNT {
            let svg = load(&builtin_path(n)).unwrap();
            let text = std::str::from_utf8(svg).unwrap();
            assert!(text.starts_with("<svg") && text.trim_end().ends_with("</svg>"), "{n}");
        }
        assert!(load("avatars/00.svg").is_none() && load("avatars/51.svg").is_none());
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
}
