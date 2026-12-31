//! The asset library (engine plan §12, G3.20, acceptance C31): packs of
//! models, materials, pictures and sounds, each a folder with a `pack.json`
//! that says what every item is, how big it is and under which licence.
//! Three sources are shown together: built in, yours (for every project) and
//! this project's. Agents use `library_search`, `library_add` and
//! `library_save`.
//!
//! A pack is used only when it is whole: one without a licence, or with a
//! file missing, is refused with the reason. Items made with `model_run`
//! keep their command lists, so an item is also a recipe.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bhippi_engine::files::kinds::Pivot;
use bhippi_engine::world::{EngineError, did_you_mean};
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use image::{Rgba, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent::{inside, need_str, ok};
use crate::asset_gate::{Expect, check_asset};
use crate::asset_tools;
use crate::base_mesh::{self, BASE};
use crate::library_made::{self, Maker};
use crate::library_vehicles;

const FORMAT: &str = "bhippi-pack";
/// The file that makes a folder a pack.
const MANIFEST: &str = "pack.json";
/// The pack `library_save` writes to.
const OWN_PACK: &str = "my-assets";
/// Most items one search answers with, and shows in its picture.
const FOUND: usize = 12;
const SHOWN: usize = 6;
/// Side of a thumbnail.
pub const THUMBNAIL: u32 = 256;
/// Biggest manifest read.
const MOST_BYTES: u64 = 8 << 20;

/// What an item is: where it goes in a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Model,
    /// A list of texturing commands, for `paint_run`.
    Material,
    Texture,
    Sprite,
    Tiles,
    Sound,
    Font,
    Graph,
}

impl ItemKind {
    pub const ALL: [ItemKind; 8] = [
        ItemKind::Model,
        ItemKind::Material,
        ItemKind::Texture,
        ItemKind::Sprite,
        ItemKind::Tiles,
        ItemKind::Sound,
        ItemKind::Font,
        ItemKind::Graph,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Model => "model",
            ItemKind::Material => "material",
            ItemKind::Texture => "texture",
            ItemKind::Sprite => "sprite",
            ItemKind::Tiles => "tiles",
            ItemKind::Sound => "sound",
            ItemKind::Font => "font",
            ItemKind::Graph => "graph",
        }
    }
    /// The project folder its files go to.
    fn folder(self) -> &'static str {
        match self {
            ItemKind::Model | ItemKind::Material => "assets/models",
            ItemKind::Texture => "assets/textures",
            ItemKind::Sprite => "assets/sprites",
            ItemKind::Tiles => "assets/tiles",
            ItemKind::Sound => "assets/audio",
            ItemKind::Font => "assets/fonts",
            ItemKind::Graph => "graphs",
        }
    }
}

/// How an item looks, so that a scene can keep to one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// Scanned or painted like the real thing.
    Realistic,
    /// Clear shapes and painted surfaces, neither real nor flat.
    Stylized,
    /// Few flat faces, plain colours.
    LowPoly,
    /// Flat drawing: icons, cut-outs, cel-shaded models.
    Flat2d,
    Pixel,
}

impl Style {
    pub const ALL: [Style; 5] =
        [Style::Realistic, Style::Stylized, Style::LowPoly, Style::Flat2d, Style::Pixel];
    pub fn name(self) -> &'static str {
        match self {
            Style::Realistic => "realistic",
            Style::Stylized => "stylized",
            Style::LowPoly => "low_poly",
            Style::Flat2d => "flat2d",
            Style::Pixel => "pixel",
        }
    }
}

/// One change of a manifest at a time: two at once would lose one's item.
static MANIFESTS: Mutex<()> = Mutex::new(());

fn manifests() -> MutexGuard<'static, ()> {
    MANIFESTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A temporary folder of its own for each call; the caller removes it.
fn temp_in(library: &Path, what: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    library.join(format!(".{what}-{}-{n}", std::process::id()))
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// One asset of a pack.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Lowercase and hyphenated; the name its files get in a project.
    pub id: String,
    pub name: String,
    pub kind: ItemKind,
    /// Its shelf, from wide to narrow: "furniture/seating/chairs".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Its files in the pack, the main one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Built-in packs only: the Poly Haven asset it is, or in the pack
    /// `website` the model of our website; it has no files and is downloaded
    /// when it is added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    /// Across, up, deep, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_m: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pivot: Pivot,
    /// Open borders are meant: leaves, cloth.
    #[serde(default, skip_serializing_if = "is_default")]
    pub open: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub shared_uvs: bool,
    /// When it differs from the pack's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    /// Where it came from, or who made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What is made: what moves on it, by the names the component `moves` knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<String>,
    /// What is made: places on it to look from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<String>,
}

impl Item {
    /// Whether it stands on this shelf or one below it. A part of the path
    /// is enough: "chairs" is on "furniture/seating/chairs".
    pub fn on_shelf(&self, shelf: &str) -> bool {
        let want = shelf.trim_matches('/').to_lowercase();
        want.is_empty() || format!("/{}/", self.category).contains(&format!("/{want}/"))
    }
}

/// `pack.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// For every item that has none of its own.
    #[serde(default)]
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub items: Vec<Item>,
}

impl Pack {
    pub(crate) fn empty(name: &str) -> Self {
        Self {
            format: FORMAT.into(),
            version: 1,
            name: name.into(),
            licence: String::new(),
            source: None,
            items: Vec::new(),
        }
    }
}

/// Where packs come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    Yours,
    Project,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::BuiltIn => "built_in",
            Source::Yours => "yours",
            Source::Project => "project",
        }
    }
}

/// A pack that may be used.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub source: Source,
    /// The folder's name: the first half of an item's full id.
    pub id: String,
    pub pack: Pack,
    /// `None`: inside the program.
    dir: Option<PathBuf>,
}

/// Everything there is, and what was refused.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub packs: Vec<Loaded>,
    /// Pack folders that may not be used, and why.
    pub refused: Vec<EngineError>,
}

fn good_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.starts_with('-')
}

/// What people ask for, and what the lists call it: who looks for a mailbox
/// wants the letterbox.
const ALSO: [(&str, &str); 52] = [
    ("spaceship", "spacecraft"),
    ("starship", "spacecraft"),
    ("space ship", "spacecraft"),
    ("aeroplane", "airplane"),
    ("passenger plane", "airliner"),
    ("chopper", "helicopter"),
    ("motorbike", "motorcycle"),
    ("quad bike", "quad"),
    ("water bike", "jet ski"),
    ("warship", "battleship"),
    ("warship", "destroyer"),
    ("warship", "frigate"),
    ("cargo ship", "container ship"),
    ("cargo ship", "bulk carrier"),
    ("sailboat", "sailing"),
    ("motorboat", "speedboat"),
    ("tugboat", "tug"),
    ("lorry", "truck"),
    ("bin lorry", "garbage truck"),
    ("cement mixer", "concrete mixer"),
    ("digger", "excavator"),
    ("go kart", "kart"),
    ("gokart", "kart"),
    ("cabriolet", "convertible"),
    ("station wagon", "estate"),
    ("armored", "armoured"),
    ("artillery", "howitzer"),
    ("intersection", "crossroads"),
    ("highway", "motorway"),
    ("freeway", "motorway"),
    ("railroad", "railway"),
    ("sidewalk", "footpath"),
    ("street light", "street lamp"),
    ("streetlight", "street lamp"),
    ("lamppost", "street lamp"),
    ("trash can", "bin"),
    ("garbage can", "bin"),
    ("trash", "bin"),
    ("dustbin", "bin"),
    ("mailbox", "letterbox"),
    ("postbox", "letterbox"),
    ("phone booth", "phone box"),
    ("roadblock", "barrier"),
    ("couch", "sofa"),
    ("bookshelf", "bookcase"),
    ("closet", "wardrobe"),
    ("cupboard", "wardrobe"),
    ("nightstand", "bedside table"),
    ("tarmac", "asphalt"),
    ("tire", "tyre"),
    ("aluminum", "aluminium"),
    ("gray", "grey"),
];

/// "chairs" finds "chair".
fn one_of(word: &str) -> &str {
    word.strip_suffix('s').filter(|s| s.len() > 2).unwrap_or(word)
}

/// The words of a search, and the same with what the lists call it.
pub(crate) fn in_other_words(query: &str) -> Vec<Vec<String>> {
    let words = query.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let words: Vec<String> = words.map(str::to_lowercase).collect();
    let mut ways = vec![words.clone()];
    for (asked, called) in ALSO {
        let asked: Vec<&str> = asked.split(' ').collect();
        let there = |part: &[String]| part.iter().map(|w| one_of(w)).eq(asked.iter().copied());
        let Some(at) = words.windows(asked.len()).position(there) else { continue };
        let mut way = words.clone();
        way.splice(at..at + asked.len(), called.split(' ').map(str::to_string));
        ways.push(way);
    }
    ways
}

/// How well an item answers these words; every one must be in its name, a
/// tag, the category or the kind.
fn fits(p: &Loaded, i: &Item, words: &[String]) -> Option<u32> {
    let name = i.name.to_lowercase();
    let mut score = 0;
    for w in words {
        let one = one_of(w);
        let tag = |t: &String| t.to_lowercase();
        score += if name.split_whitespace().any(|n| n == w || n == one) {
            8
        } else if i.tags.iter().map(tag).any(|t| t == *w || t == one) {
            5
        } else if i.category.split(['/', '-']).any(|c| c == w || c == one) {
            4
        } else if p.id == "humans" && matches!(one, "male" | "man" | "men") {
            // Substrings also match female, woman, women and human.
            return None;
        } else if name.contains(one) || i.id.contains(one) {
            3
        } else if one.len() > 3 && i.tags.iter().map(tag).any(|t| t.contains(one)) {
            // Short words sit inside others: a rug is not rugged.
            2
        } else if i.kind.name() == one || p.pack.name.to_lowercase().contains(one) {
            1
        } else {
            return None;
        };
    }
    // "barrel" is the barrel before the barrel cactus.
    let whole = |n: &str| n.split(|c: char| !c.is_alphanumeric()).eq(words.iter());
    Some(score + u32::from(whole(&name) || whole(&i.id)))
}

/// "Oak Chair 2" → "oak-chair-2".
fn id_of(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(60).collect()
}

/// Reads and checks one pack folder.
fn read_pack(dir: &Path) -> Result<Pack, EngineError> {
    let shown = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let at = |what: &str| format!("{shown}/{MANIFEST}: {what}");
    let file = dir.join(MANIFEST);
    let bad = |m: String| EngineError::new("bad_pack", at(""), m).fix("See engine_docs `library`.");
    if std::fs::metadata(&file).map_err(|e| bad(e.to_string()))?.len() > MOST_BYTES {
        return Err(bad("The manifest is too big.".into()));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| bad(e.to_string()))?;
    let pack: Pack = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    if pack.format != FORMAT || pack.version != 1 {
        return Err(bad(format!("It is not a `{FORMAT}` of version 1.")));
    }
    let mut ids = std::collections::HashSet::new();
    for (i, item) in pack.items.iter().enumerate() {
        let here = |what: &str| at(&format!("items[{i}] \"{}\" {what}", item.id));
        if !good_id(&item.id) || !ids.insert(item.id.as_str()) {
            return Err(EngineError::new(
                "bad_pack",
                here("id"),
                "Ids are lowercase and hyphenated, and each is used once.",
            ));
        }
        if item.licence.as_deref().unwrap_or(&pack.licence).trim().is_empty() {
            return Err(EngineError::new(
                "no_licence",
                here("licence"),
                "The pack does not say under which licence this may be used.",
            )
            .fix("Write the licence of the pack, or of the item, such as \"CC0-1.0\"."));
        }
        if item.files.is_empty() {
            return Err(EngineError::new("missing_file", here("files"), "It names no file."));
        }
        for f in item.files.iter().chain(&item.thumbnail) {
            if !inside(dir, f)?.is_file() {
                return Err(EngineError::new(
                    "missing_file",
                    here(f),
                    "The pack names a file that is not there.",
                )
                .fix("Put the file in the pack, or take the item out of it."));
            }
        }
    }
    Ok(pack)
}

impl Library {
    /// The packs built in, in `yours` and in the project at `root`.
    pub fn open(yours: Option<&Path>, root: Option<&Path>) -> Self {
        let mut out = Self {
            packs: [
                crate::library_built_in::pack(),
                crate::library_built_in::sample_props(),
                crate::library_built_in::surfaces(),
                crate::library_built_in::people(),
                crate::library_built_in::humans(),
                library_vehicles::pack(),
            ]
            .into_iter()
            .chain(crate::library_pieces::packs())
            .chain([crate::materials::shelf(), crate::library_built_in::scans()])
            .collect(),
            refused: Vec::new(),
        };
        // What our website has besides, as far as it is known.
        out.packs.extend(crate::library_online::pack(&out.packs));
        let project = root.map(project_dir);
        for (source, dir) in [(Source::Yours, yours), (Source::Project, project.as_deref())] {
            let Some(dir) = dir else { continue };
            let mut folders: Vec<PathBuf> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join(MANIFEST).is_file())
                .collect();
            folders.sort();
            for f in folders {
                let id = f.file_name().map(|n| n.to_string_lossy().into_owned());
                match read_pack(&f) {
                    Ok(pack) => out.packs.push(Loaded {
                        source,
                        id: id.unwrap_or_default(),
                        pack,
                        dir: Some(f),
                    }),
                    Err(e) => out.refused.push(e),
                }
            }
        }
        out
    }

    /// Every item, with its pack.
    pub fn items(&self) -> impl Iterator<Item = (&Loaded, &Item)> {
        self.packs.iter().flat_map(|p| p.pack.items.iter().map(move |i| (p, i)))
    }

    /// The widest shelves with how many items stand on each, by name.
    pub fn shelves(&self) -> std::collections::BTreeMap<&str, usize> {
        let mut out = std::collections::BTreeMap::new();
        for (_, i) in self.items().filter(|(_, i)| !i.category.is_empty()) {
            *out.entry(i.category.split('/').next().unwrap_or_default()).or_default() += 1;
        }
        out
    }

    /// The shelves right below this one, in the order of the packs, and how
    /// many items stand on each: ("vehicles/jets", 12). An empty path is the
    /// whole library.
    pub fn shelves_below(&self, shelf: &str, fits: impl Fn(&Item) -> bool) -> Vec<(String, usize)> {
        let want = shelf.trim_matches('/').to_lowercase();
        let mut out: Vec<(&str, usize)> = Vec::new();
        for (_, i) in self.items().filter(|(_, i)| i.on_shelf(shelf) && fits(i)) {
            // Where the wanted part begins in the path, and what is after it.
            let end = if want.is_empty() {
                0
            } else {
                let at = format!("/{}/", i.category).find(&format!("/{want}/")).unwrap_or_default();
                at + want.len() + 1
            };
            let Some(rest) = i.category.get(end..).filter(|r| !r.is_empty()) else { continue };
            let below = &i.category[..end + rest.find('/').unwrap_or(rest.len())];
            match out.iter_mut().find(|(s, _)| *s == below) {
                Some((_, n)) => *n += 1,
                None => out.push((below, 1)),
            }
        }
        out.into_iter().map(|(s, n)| (s.to_string(), n)).collect()
    }

    /// The items that answer `query`, best first: every word, or what the
    /// lists call it, must be in the name, a tag, the category or the kind.
    /// An empty query lists all.
    pub fn search(
        &self,
        query: &str,
        kind: Option<ItemKind>,
        source: Option<Source>,
    ) -> Vec<(&Loaded, &Item)> {
        let ways = in_other_words(query);
        let mut found: Vec<(u32, &Loaded, &Item)> = self
            .items()
            .filter(|(p, i)| {
                kind.is_none_or(|k| k == i.kind) && source.is_none_or(|s| s == p.source)
            })
            .filter_map(|(p, i)| {
                let best = ways.iter().filter_map(|words| fits(p, i, words)).max()?;
                Some((best, p, i))
            })
            .collect();
        // As good a fit: what is here comes before what must be downloaded.
        found.sort_by(|a, b| {
            let order = |f: &(u32, &Loaded, &Item)| (std::cmp::Reverse(f.0), f.2.online.is_some());
            order(a).cmp(&order(b)).then_with(|| a.2.name.cmp(&b.2.name))
        });
        found.into_iter().map(|(_, p, i)| (p, i)).collect()
    }

    /// The item called `pack/id`, or `id` when only one pack has it.
    pub fn find(&self, full: &str) -> Result<(&Loaded, &Item), EngineError> {
        // Props of earlier versions: a better one has taken their place.
        let full = crate::library_pieces::now(full);
        let found: Vec<_> = self
            .items()
            .filter(|(p, i)| match full.split_once('/') {
                Some((pack, id)) => p.id == pack && i.id == id,
                None => i.id == full,
            })
            .collect();
        match found[..] {
            [one] => Ok(one),
            [] => {
                let known: Vec<String> =
                    self.items().flat_map(|(p, i)| [i.id.clone(), full_id(p, i)]).collect();
                Err(EngineError::new("unknown_item", full, "The library has no such item.")
                    .suggest(did_you_mean(full, known.iter().map(String::as_str)))
                    .fix("Look for it with library_search."))
            }
            _ => Err(EngineError::new(
                "which_item",
                full,
                "Several packs have an item by this name.",
            )
            .suggest(found.iter().map(|(p, i)| full_id(p, i)).collect())
            .fix("Name it with its pack: pack/item.")),
        }
    }
}

pub fn full_id(p: &Loaded, i: &Item) -> String {
    format!("{}/{}", p.id, i.id)
}

/// A project's own packs.
fn project_dir(root: &Path) -> PathBuf {
    root.join(".bhippi").join("library")
}

impl Loaded {
    pub(crate) fn built_in(id: &str, pack: Pack) -> Self {
        Self { source: Source::BuiltIn, id: id.into(), pack, dir: None }
    }

    /// Whether it lies in the program, not in a folder.
    pub(crate) fn in_program(&self) -> bool {
        self.dir.is_none()
    }

    /// Whether it is this pack of the program.
    pub(crate) fn is_built_in(&self, id: &str) -> bool {
        self.source == Source::BuiltIn && self.id == id
    }

    pub fn licence<'a>(&'a self, item: &'a Item) -> &'a str {
        item.licence.as_deref().unwrap_or(&self.pack.licence)
    }

    /// One file of the pack.
    fn read(&self, file: &str) -> Result<Vec<u8>, EngineError> {
        let failed = |e: String| EngineError::new("read_failed", format!("{}/{file}", self.id), e);
        match &self.dir {
            Some(dir) => std::fs::read(inside(dir, file)?).map_err(|e| failed(e.to_string())),
            None => crate::library_built_in::file(file)
                .map(<[u8]>::to_vec)
                .or_else(|| library_vehicles::file(file))
                .or_else(|| crate::library_pieces::file(file))
                .or_else(|| crate::materials::picture(file))
                .ok_or_else(|| failed("It is not in the program.".into())),
        }
    }

    /// The item's picture as it is kept, a PNG, a JPEG or a WebP. One of the
    /// website only when it is on this PC already.
    pub fn picture(&self, item: &Item) -> Option<Vec<u8>> {
        if let Some(picture) = crate::library_online::picture(self, item, false) {
            return Some(picture);
        }
        self.read(item.thumbnail.as_deref()?).ok()
    }

    /// Whether it is made from settings when it is added, which takes some
    /// seconds.
    pub fn is_made(&self, item: &Item) -> bool {
        made(self, item).is_some()
    }

    /// The item's picture as a PNG, when it has one.
    pub fn thumbnail(&self, item: &Item) -> Option<Vec<u8>> {
        let bytes = crate::library_online::picture(self, item, true)
            .or_else(|| self.read(item.thumbnail.as_deref()?).ok())?;
        if bytes.starts_with(b"\x89PNG") {
            return Some(bytes);
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::load_from_memory(&bytes).ok()?.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(png.into_inner())
    }
}

/// The settings a thing of the program is made from, and who makes it. They
/// stay there: a project gets the model.
fn made<'a>(pack: &Loaded, item: &'a Item) -> Option<(&'a str, Maker)> {
    let first = item.files.first()?;
    let maker = Maker::of(first)?;
    pack.dir.is_none().then_some((first.as_str(), maker))
}

/// How a thing is made that is made when it is added.
#[derive(Clone, Copy)]
struct Making<'a> {
    /// Its largest pictures, pixels a side.
    pictures: u32,
    /// Its own settings, when an agent changed it.
    own: Option<&'a str>,
    /// Plants: the light version, for where many stand.
    light: bool,
    /// Hears how much of a download is here.
    told: Option<&'a dyn Fn(u64, u64)>,
}

impl Making<'_> {
    /// Nothing asked for: the finished one from the website is the same.
    fn plain(&self) -> bool {
        self.own.is_none() && !self.light && self.pictures == *library_vehicles::PICTURES.end()
    }
}

impl Default for Making<'_> {
    fn default() -> Self {
        Self { pictures: *library_vehicles::PICTURES.end(), own: None, light: false, told: None }
    }
}

/// Puts an item's files into a project as `name`; returns the paths written,
/// the one to use first. Nothing is written over.
pub fn add(
    root: &Path,
    pack: &Loaded,
    item: &Item,
    name: &str,
) -> Result<Vec<String>, EngineError> {
    add_with(root, pack, item, name, Making::default())
}

/// The same; `told` hears how many bytes of how many of a download are here.
pub fn add_told(
    root: &Path,
    pack: &Loaded,
    item: &Item,
    name: &str,
    told: &dyn Fn(u64, u64),
) -> Result<Vec<String>, EngineError> {
    add_with(root, pack, item, name, Making { told: Some(told), ..Making::default() })
}

/// The finished model from this PC or from the website, when it has it. Without
/// it the model is made here.
fn finished(id: &str, making: &Making<'_>) -> Option<Vec<u8>> {
    use crate::pieces::online;
    online::size(id).filter(|_| making.plain())?;
    let quiet = |_, _| {};
    let file = online::here(id)
        .map_or_else(|| online::fetch(id, making.told.unwrap_or(&quiet)), Ok)
        .ok()?;
    std::fs::read(file).ok()
}

/// The same for a thing that is made, in the way asked for.
fn add_with(
    root: &Path,
    pack: &Loaded,
    item: &Item,
    name: &str,
    making: Making<'_>,
) -> Result<Vec<String>, EngineError> {
    match downloaded(root, pack, item)? {
        Some((pack, item)) => import_item(root, &pack, &item, name, making, false),
        None => import_item(root, pack, item, name, making, false),
    }
}

/// An item of Poly Haven as it lies in the project's library, downloaded
/// first when it is not there yet. `None`: it is not from there.
fn downloaded(
    root: &Path,
    pack: &Loaded,
    item: &Item,
) -> Result<Option<(Loaded, Item)>, EngineError> {
    let Some(asset) = &item.online else { return Ok(None) };
    if crate::library_online::is(pack, item) {
        return Ok(None);
    }
    let library = project_dir(root);
    let id = id_of(&scan_name(asset, item.kind.name()));
    if !has_item(&library, &id)? {
        fetch_cc0(root, asset, item.kind.name())?;
    }
    let dir = library.join(OWN_PACK);
    let pack = {
        let _one = manifests();
        read_pack(&dir)?
    };
    let kept = pack.items.iter().find(|i| i.id == id).cloned();
    let kept = kept.ok_or_else(|| {
        EngineError::new("poly_haven", asset.as_str(), "The download is not in the library.")
            .fix("Add it again.")
    })?;
    // The catalogue's name reads better in the credits.
    let kept = Item { name: item.name.clone(), ..kept };
    Ok(Some((Loaded { source: Source::Project, id: OWN_PACK.into(), pack, dir: Some(dir) }, kept)))
}

fn import_item(
    root: &Path,
    pack: &Loaded,
    item: &Item,
    name: &str,
    making: Making<'_>,
    preview: bool,
) -> Result<Vec<String>, EngineError> {
    if !good_id(name) {
        return Err(EngineError::new("bad_name", name, "Names are lowercase and hyphenated.")
            .fix(format!("Use {}.", id_of(name))));
    }
    let folder = item.kind.folder();
    let mut files = target_files(pack, item, name)?;
    // A model given as its command lists only: its .glb is made here.
    let glb = format!("{folder}/{name}.glb");
    let makes_glb = item.kind == ItemKind::Model
        && !files.iter().any(|(f, _)| *f == glb)
        && files.iter().any(|(f, _)| f.ends_with(asset_tools::MODEL));
    let made = made(pack, item);
    // A changed one keeps its settings beside it, to be changed again.
    if let (Some((_, maker)), Some(own)) = (made, making.own) {
        files.push((format!("{folder}/{name}{}", maker.ending()), own.as_bytes().to_vec()));
    }
    // The same thing changed once more takes the place of the one before.
    let again = making.own.is_some() && credited(root, pack, item, name);
    let comes = crate::library_online::is(pack, item);
    let new = (makes_glb || made.is_some() || comes).then_some(&glb);
    let taken = files.iter().map(|(f, _)| f).chain(new);
    for f in taken.filter(|_| !again) {
        if root.join(f).exists() {
            return Err(EngineError::new(
                "file_exists",
                f.as_str(),
                "The project already has this file.",
            )
            .fix("Give another `name`."));
        }
    }
    let failed = |f: &str, e: String| EngineError::new("write_failed", f, e);
    if makes_glb {
        let text = |end: &str| {
            let found = files.iter().find(|(f, _)| f.ends_with(end));
            found.map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
        };
        let bytes = asset_tools::glb_of(
            name,
            text(asset_tools::MODEL),
            text(asset_tools::PAINT),
            text(BASE),
        )?;
        files.insert(0, (glb.clone(), bytes));
    }
    if let Some((settings, _)) = made {
        let bytes = if preview {
            Vec::new()
        } else if let Some(bytes) = finished(&item.id, &making) {
            bytes
        } else {
            library_made::glb_of(settings, making.own, making.pictures, making.light)?
        };
        files.insert(0, (glb.clone(), bytes));
    }
    if comes {
        let bytes = if preview {
            Vec::new()
        } else {
            let quiet = |_, _| {};
            let told = making.told.unwrap_or(&quiet);
            let file = crate::pieces::online::fetch(&item.id, told).map_err(|e| {
                EngineError::new("website", item.id.as_str(), e)
                    .fix("Try again in a moment, or take an item without `download: true`.")
            })?;
            std::fs::read(file).map_err(|e| failed(&glb, e.to_string()))?
        };
        files.insert(0, (glb.clone(), bytes));
    }
    // A person given as settings only is made here.
    let settings = files.iter().find(|(f, _)| f.ends_with(crate::character_tools::FILE));
    if let Some((f, text)) = settings
        && !files.iter().any(|(f, _)| *f == glb)
    {
        if root.join(&glb).exists() {
            return Err(EngineError::new("file_exists", glb, "The project already has this file.")
                .fix("Give another `name`."));
        }
        let bytes = if preview {
            Vec::new()
        } else {
            crate::character_tools::glb_of(name, f, &String::from_utf8_lossy(text))?
        };
        files.insert(0, (glb, bytes));
    }
    if preview {
        return Ok(files.into_iter().map(|(f, _)| f).collect());
    }
    for (f, bytes) in &files {
        let path = root.join(f);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| failed(f, e.to_string()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| failed(f, e.to_string()))?;
    }
    if !again {
        credit(root, pack, item, name)?;
    }
    Ok(files.into_iter().map(|(f, _)| f).collect())
}

/// A material of the library is nothing to place: it is laid on a thing.
fn lies_on_a_thing(pack: &Loaded, item: &Item) -> Result<(), EngineError> {
    let Some(look) = crate::materials::of(pack, item) else { return Ok(()) };
    let message = format!("{} is a material: it goes on a thing, not in a file.", item.name);
    Err(EngineError::new("goes_on_a_thing", full_id(pack, item), message).fix(format!(
        "material_put {{ file, entity, part, material: \"{look}\" }}; engine_docs `materials`."
    )))
}

/// An item's file to place in a scene, and the files written for it, each
/// with its text before (none when it is new).
pub type ToPlace = (String, Vec<(String, Option<String>)>);

/// Brings an item in to be placed in a scene. One that is in the project
/// already, unchanged, is used again; a name taken by something else gets
/// a number.
pub fn add_to_place(root: &Path, library: &Library, id: &str) -> Result<ToPlace, EngineError> {
    let (pack, item) = library.find(id)?;
    lies_on_a_thing(pack, item)?;
    let mut name = item.id.clone();
    let here = downloaded(root, pack, item)?;
    let (pack, item) = here.as_ref().map_or((pack, item), |(p, i)| (p, i));
    for n in 2..100 {
        let files = match import_item(root, pack, item, &name, Making::default(), true) {
            Ok(_) => {
                let credits = std::fs::read_to_string(root.join("docs/credits.md")).ok();
                let files = add(root, pack, item, &name)?;
                let first = files.first().cloned().unwrap_or_default();
                let mut written: Vec<_> = files.into_iter().map(|f| (f, None)).collect();
                written.push(("docs/credits.md".into(), credits));
                return Ok((first, written));
            }
            Err(e) if e.code == "file_exists" => target_files(pack, item, &name)?,
            Err(e) => return Err(e),
        };
        let glb = format!("{}/{name}.glb", item.kind.folder());
        let first = if item.kind == ItemKind::Model && root.join(&glb).is_file() {
            Some(glb)
        } else {
            files.first().map(|(f, _)| f.clone())
        };
        let same = if files.is_empty() {
            // Making it again takes too long to compare it. One that was
            // changed has its settings beside it.
            let own = made(pack, item)
                .map(|(_, m)| format!("{}/{name}{}", item.kind.folder(), m.ending()));
            credited(root, pack, item, &name) && !own.is_some_and(|f| root.join(f).exists())
        } else {
            files.iter().all(|(f, b)| std::fs::read(root.join(f)).is_ok_and(|now| now == *b))
        };
        if let Some(first) = first.filter(|f| same && root.join(f).is_file()) {
            return Ok((first, Vec::new()));
        }
        name = format!("{}-{n}", library.find(id)?.1.id);
    }
    Err(EngineError::new("file_exists", id, "The project has too many copies of this."))
}

/// Where an item's own files go for `name`, with their bytes; one that is
/// made has none.
fn target_files(
    pack: &Loaded,
    item: &Item,
    name: &str,
) -> Result<Vec<(String, Vec<u8>)>, EngineError> {
    let folder = item.kind.folder();
    let mut files = Vec::new();
    if made(pack, item).is_some() {
        return Ok(files);
    }
    for f in &item.files {
        let file = f.rsplit('/').next().unwrap_or(f);
        // Each keeps what comes after its name: chair.model.txt, chair.glb.
        let rest = file
            .strip_prefix(item.id.as_str())
            .filter(|r| r.starts_with('.') || r.starts_with('-'))
            .or_else(|| file.find('.').map(|at| &file[at..]))
            .unwrap_or("");
        files.push((format!("{folder}/{name}{rest}"), pack.read(f)?));
    }
    Ok(files)
}

/// How the credits begin for an item that came as `name`.
fn credit_of(pack: &Loaded, item: &Item, name: &str) -> String {
    format!("- {name}: \"{}\" from {}", item.name, pack.pack.name)
}

/// Whether the project's credits say that `name` is this item.
fn credited(root: &Path, pack: &Loaded, item: &Item, name: &str) -> bool {
    let line = credit_of(pack, item, name);
    let credits = std::fs::read_to_string(root.join("docs/credits.md")).unwrap_or_default();
    credits.lines().any(|l| l.starts_with(&line))
}

/// Keeps who made what, and under which licence, in the project's docs.
fn credit(root: &Path, pack: &Loaded, item: &Item, name: &str) -> Result<(), EngineError> {
    let path = root.join("docs").join("credits.md");
    let failed =
        |e: std::io::Error| EngineError::new("write_failed", "docs/credits.md", e.to_string());
    let mut text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => {
            "# Credits\n\nWhere this project's assets come from, and their licences.\n\n".into()
        }
    };
    if !text.ends_with('\n') {
        text.push('\n');
    }
    let from = item.source.as_ref().or(pack.pack.source.as_ref());
    text.push_str(&format!(
        "{}{}, {}\n",
        credit_of(pack, item, name),
        from.map(|s| format!(" ({s})")).unwrap_or_default(),
        pack.licence(item),
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(failed)?;
    }
    std::fs::write(&path, text).map_err(failed)
}

/// What [`save`] is told about an asset.
pub struct Saving<'a> {
    pub name: &'a str,
    pub kind: ItemKind,
    pub tags: Vec<String>,
    pub licence: &'a str,
    pub source: Option<String>,
    /// For a model of another program (`base_mesh`): its height and the
    /// parts to take, all when empty.
    pub height_m: Option<f32>,
    pub parts: Vec<String>,
    /// A scan of a real thing: an open underside and parts of the texture
    /// used twice are noted on the item, not refused.
    pub scan: bool,
}

/// Writes a base mesh as an asset under `made` and keeps that one.
fn save_base(
    library: &Path,
    made: &Path,
    id: &str,
    mesh: &bhippi_geom::Mesh,
    about: &Saving<'_>,
) -> Result<String, EngineError> {
    let (base, list) = (mesh.to_text(), "bhippi-commands 1\n".to_string());
    let glb = asset_tools::glb_of(id, list.clone(), String::new(), base.clone())?;
    let dir = made.join("assets/models");
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join(format!("{id}{BASE}")), base))
        .and_then(|()| std::fs::write(dir.join(format!("{id}{}", asset_tools::MODEL)), list))
        .and_then(|()| std::fs::write(dir.join(format!("{id}.glb")), glb))
        .map_err(|e| EngineError::new("write_failed", id, e.to_string()))?;
    save(library, made, &format!("assets/models/{id}.glb"), about)
}

/// Keeps a project's asset in the pack `my-assets` under `library`. A model
/// must pass the asset gate. Saving an item again puts the new one in its
/// place.
pub fn save(
    library: &Path,
    root: &Path,
    file: &str,
    about: &Saving<'_>,
) -> Result<String, EngineError> {
    let id = id_of(about.name);
    if !good_id(&id) {
        return Err(EngineError::new("bad_name", about.name, "The name needs letters or digits."));
    }
    if about.licence.trim().is_empty() {
        return Err(EngineError::new(
            "no_licence",
            "licence",
            "Say under which licence it may be used.",
        )
        .fix("\"Own work\" for what you made; else the licence it came with, such as CC0-1.0."));
    }
    let missing = |f: &str| EngineError::new("missing_file", f, "There is no such file.");
    // From another program: its polygons become the start of a command list.
    if about.kind == ItemKind::Model && file.to_ascii_lowercase().ends_with(".fbx") {
        let path = inside(root, file)?;
        if !path.is_file() {
            return Err(missing(file));
        }
        let height = about.height_m;
        if height.is_some_and(|h| !(0.01..=100.0).contains(&h)) {
            return Err(EngineError::new("bad_argument", "height_m", "Heights are 0.01 to 100 m."));
        }
        let mesh = base_mesh::import(&path, file, &about.parts, height)?;
        let made = temp_in(library, "import");
        let kept = save_base(library, &made, &id, &mesh, about);
        let _ = std::fs::remove_dir_all(&made);
        return kept;
    }
    // The asset's files by what comes after its name.
    let stem = [asset_tools::MODEL, asset_tools::PAINT, ".glb"]
        .iter()
        .find_map(|e| file.strip_suffix(e))
        .filter(|_| matches!(about.kind, ItemKind::Model | ItemKind::Material));
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    match stem {
        Some(stem) => {
            let ends: &[&str] = if about.kind == ItemKind::Material {
                &[asset_tools::PAINT]
            } else {
                &[".glb", asset_tools::MODEL, asset_tools::PAINT, BASE]
            };
            for end in ends {
                let path = inside(root, &format!("{stem}{end}"))?;
                if path.is_file() {
                    files.push((format!("{id}{end}"), path));
                }
            }
        }
        None => {
            let path = inside(root, file)?;
            let ext =
                file.rsplit('/').next().and_then(|f| f.find('.').map(|i| f[i..].to_lowercase()));
            files.push((format!("{id}{}", ext.unwrap_or_default()), path));
        }
    }
    if files.is_empty() || !files[0].1.is_file() {
        return Err(missing(file));
    }
    let mut item = Item {
        id: id.clone(),
        name: about.name.trim().into(),
        kind: about.kind,
        category: String::new(),
        style: about.scan.then_some(Style::Realistic),
        online: None,
        tags: about.tags.clone(),
        files: files.iter().map(|(f, _)| format!("{id}/{f}")).collect(),
        thumbnail: None,
        triangles: None,
        size_m: None,
        pivot: Pivot::Base,
        open: false,
        shared_uvs: false,
        licence: Some(about.licence.trim().into()),
        source: about.source.clone(),
        moves: Vec::new(),
        views: Vec::new(),
    };
    let mut picture = None;
    if about.kind == ItemKind::Model {
        let shown = stem.map_or_else(|| file.to_string(), |s| format!("{s}.glb"));
        let mut expect = Expect::from_plan(root, &shown);
        // Clothes and eye sockets of a base mesh have open borders.
        expect.open |= files.iter().any(|(f, _)| f.ends_with(BASE));
        let mut check = check_asset(&files[0].1, &shown, &expect)?;
        if !check.passed && about.scan {
            (expect.open, expect.shared_uvs) = (true, true);
            check = check_asset(&files[0].1, &shown, &expect)?;
        }
        if !check.passed {
            let problems: Vec<_> = check.items.iter().flat_map(|i| i.problems.clone()).collect();
            return Err(EngineError::new(
                "gate_failed",
                shown,
                format!("It does not pass the asset gate: {}", problems.join("; ")),
            )
            .fix("Fix what asset_inspect lists, then save it."));
        }
        let size = &check.facts["size_m"];
        let part = |k: &str| size[k].as_f64().unwrap_or_default() as f32;
        item.size_m = Some([part("x"), part("y_up"), part("z")]);
        item.triangles = check.facts["triangles"].as_u64();
        (item.pivot, item.open, item.shared_uvs) = (expect.pivot, expect.open, expect.shared_uvs);
        // Without a graphics card it is kept without a picture.
        picture = asset_tools::thumbnail(&files[0].1, THUMBNAIL).ok();
    } else if matches!(about.kind, ItemKind::Texture | ItemKind::Sprite | ItemKind::Tiles) {
        let img = image::open(&files[0].1)
            .map_err(|e| EngineError::new("bad_picture", file, e.to_string()))?;
        picture = Some(img.thumbnail(THUMBNAIL, THUMBNAIL).to_rgba8());
    }
    keep(library, item, &files, picture)
}

/// Copies an item's files (name in the pack, where it is now) into the own
/// pack of `library` and writes it into the manifest.
fn keep(
    library: &Path,
    mut item: Item,
    files: &[(String, PathBuf)],
    picture: Option<RgbaImage>,
) -> Result<String, EngineError> {
    let id = item.id.clone();
    let dir = library.join(OWN_PACK);
    let _one = manifests();
    let mut pack =
        if dir.join(MANIFEST).is_file() { read_pack(&dir)? } else { Pack::empty("My assets") };
    let failed = |e: String| EngineError::new("write_failed", format!("{OWN_PACK}/{id}"), e);
    let into = dir.join(&id);
    std::fs::create_dir_all(&into).map_err(|e| failed(e.to_string()))?;
    for (name, from) in files {
        std::fs::copy(from, into.join(name)).map_err(|e| failed(e.to_string()))?;
    }
    if let Some(img) = picture {
        let name = format!("{id}/thumbnail.png");
        img.save(dir.join(&name)).map_err(|e| failed(e.to_string()))?;
        item.thumbnail = Some(name);
    }
    pack.items.retain(|i| i.id != id);
    pack.items.push(item);
    pack.items.sort_by(|a, b| a.id.cmp(&b.id));
    let text = serde_json::to_string_pretty(&pack).map_err(|e| failed(e.to_string()))?;
    // Whole or not at all: a half-written manifest would lose the pack.
    let half = dir.join(format!("{MANIFEST}.new"));
    std::fs::write(&half, text)
        .and_then(|()| std::fs::rename(&half, dir.join(MANIFEST)))
        .map_err(|e| failed(e.to_string()))?;
    Ok(format!("{OWN_PACK}/{id}"))
}

/// Keep external buffers and images inside the glTF so renaming an import
/// cannot strand sidecars or resolve arbitrary paths from a download.
fn embed_scan(
    doc: &mut Value,
    mut fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    use base64::Engine as _;
    for key in ["buffers", "images"] {
        if let Some(entries) = doc[key].as_array_mut() {
            for entry in entries {
                let uri = entry["uri"].as_str().ok_or("Missing scan resource")?;
                let mime = if key == "buffers" {
                    "application/octet-stream"
                } else if uri.ends_with(".jpg") {
                    "image/jpeg"
                } else if uri.ends_with(".png") {
                    "image/png"
                } else {
                    return Err("Unsupported scan texture".into());
                };
                let data = fetch(uri)?;
                entry["uri"] = json!(format!(
                    "data:{mime};base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(data)
                ));
            }
        }
    }
    Ok(())
}

/// Puts every scene of a glTF `by` metres higher, under one new node each.
fn lift(doc: &mut Value, by: f64) {
    let first = doc["nodes"].as_array().map_or(0, Vec::len);
    let mut added = Vec::new();
    for (i, scene) in doc["scenes"].as_array_mut().into_iter().flatten().enumerate() {
        let roots = std::mem::replace(&mut scene["nodes"], json!([first + i]));
        added.push(
            json!({ "name": "on the ground", "translation": [0.0, by, 0.0], "children": roots }),
        );
    }
    if let Some(nodes) = doc["nodes"].as_array_mut() {
        nodes.extend(added);
    }
}

/// The maps of a Poly Haven surface: its name for each, and the ending that
/// says what the file is (see `library_add`).
const SCAN_MAPS: [(&str, &str); 5] = [
    ("Diffuse", "diff"),
    ("nor_gl", "nor_gl"),
    ("Rough", "rough"),
    ("AO", "ao"),
    ("Displacement", "disp"),
];

/// Most bytes one scan may take.
const SCAN_BYTES: u64 = 64_000_000;

/// The name of a Poly Haven asset in the own pack; its id is made from it.
fn scan_name(id: &str, kind: &str) -> String {
    format!("polyhaven-{id}-{kind}")
}

/// Whether the own pack lists this item. A folder alone does not count: one
/// left by a stopped download is not found by a search either.
fn has_item(library: &Path, item_id: &str) -> Result<bool, EngineError> {
    let dir = library.join(OWN_PACK);
    let _one = manifests();
    Ok(dir.join(MANIFEST).is_file() && read_pack(&dir)?.items.iter().any(|i| i.id == item_id))
}

/// Fetches one CC0 asset from Poly Haven into the project's library, with
/// its source and licence. Only names go out; only their file host is read.
fn fetch_cc0(root: &Path, id: &str, kind: &str) -> Result<ToolOutput, EngineError> {
    let bad = |message: String| EngineError::new("poly_haven", id, message);
    if id.is_empty() || id.len() > 58 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(bad("Use a Poly Haven asset ID.".into()));
    }
    let kind_of = match kind {
        "model" => ItemKind::Model,
        "texture" | "hdri" => ItemKind::Texture,
        _ => return Err(bad("Choose model, texture or hdri.".into())),
    };
    let item_id = id_of(&scan_name(id, kind));
    let library = project_dir(root);
    if has_item(&library, &item_id)? {
        return Err(bad("Already downloaded.".into())
            .fix(format!("Use library_add with {OWN_PACK}/{item_id}.")));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .build()
        .into();
    let get = |url: &str, limit: u64| -> Result<Vec<u8>, String> {
        let mut response = agent
            .get(url)
            .header("User-Agent", "asset-library/0.1")
            .call()
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err("Unexpected download status".into());
        }
        response.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
    };
    let meta: Value = serde_json::from_slice(
        &get(&format!("https://api.polyhaven.com/files/{id}"), 2_000_000).map_err(bad)?,
    )
    .map_err(|e| bad(e.to_string()))?;
    let mut left = SCAN_BYTES;
    let mut download = |part: &Value| -> Result<Vec<u8>, String> {
        let url = part["url"]
            .as_str()
            .filter(|u| u.starts_with("https://dl.polyhaven.org/file/ph-assets/"))
            .ok_or("No matching Poly Haven file")?;
        let size = part["size"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= left)
            .ok_or("Scan exceeds download budget")?;
        left -= size;
        let data = get(url, size + 1)?;
        if data.len() as u64 != size {
            return Err("Incomplete scan".into());
        }
        Ok(data)
    };
    // Name in the pack, and what is in it.
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    match kind {
        "model" => {
            let resource = &meta["gltf"]["1k"]["gltf"];
            let data = download(resource).map_err(bad)?;
            let mut doc: Value = serde_json::from_slice(&data).map_err(|e| bad(e.to_string()))?;
            embed_scan(&mut doc, |uri| download(&resource["include"][uri])).map_err(bad)?;
            parts.push((format!("{item_id}.gltf"), doc.to_string().into_bytes()));
        }
        "texture" => {
            for (role, end) in SCAN_MAPS {
                let map = &meta[role]["1k"]["jpg"];
                // Every surface has its colour; some lack another map.
                if map.is_object() || role == "Diffuse" {
                    parts.push((format!("{item_id}-{end}.jpg"), download(map).map_err(bad)?));
                }
            }
        }
        _ => {
            let data = download(&meta["hdri"]["1k"]["hdr"]).map_err(bad)?;
            parts.push((format!("{item_id}.hdr"), data));
        }
    }
    let item = store_scan(&library, id, kind, kind_of, &parts)?;
    Ok(ok(json!({
        "item": item, "files": parts.iter().map(|(f, _)| f).collect::<Vec<_>>(),
        "source": scan_source(id), "credit": "Poly Haven", "licence": "CC0-1.0",
        "next": "library_add puts it in assets/ and writes the credit.",
    })))
}

fn scan_source(id: &str) -> String {
    format!("https://polyhaven.com/a/{id}")
}

/// Puts a downloaded scan (name in the pack, and what is in it) into the own
/// pack of `library`; returns its full id.
fn store_scan(
    library: &Path,
    id: &str,
    kind: &str,
    kind_of: ItemKind,
    parts: &[(String, Vec<u8>)],
) -> Result<String, EngineError> {
    let bad = |message: String| EngineError::new("poly_haven", id, message);
    let name = scan_name(id, kind);
    let item_id = id_of(&name);
    let temp = temp_in(library, "fetch");
    let source = scan_source(id);
    let saved = (|| {
        std::fs::create_dir_all(&temp).map_err(|e| bad(e.to_string()))?;
        let mut files = Vec::new();
        for (file, data) in parts {
            let at = temp.join(file);
            std::fs::write(&at, data).map_err(|e| bad(e.to_string()))?;
            files.push((file.clone(), at));
        }
        if kind == "model" {
            // Scans stand on their own middle; assets stand on the ground.
            let (file, at) = &files[0];
            let facts = check_asset(at, file, &Expect::default())?.facts;
            let low = facts["lowest_m"].as_f64().unwrap_or_default();
            let mut doc: Value =
                serde_json::from_slice(&parts[0].1).map_err(|e| bad(e.to_string()))?;
            lift(&mut doc, -low);
            std::fs::write(at, doc.to_string()).map_err(|e| bad(e.to_string()))?;
        }
        let tags = vec!["polyhaven".to_string(), "scan".into(), kind.into()];
        if files.len() > 1 {
            let img = image::open(&files[0].1).map_err(|e| bad(e.to_string()))?;
            let item = Item {
                id: item_id.clone(),
                name: name.clone(),
                kind: kind_of,
                category: String::new(),
                style: Some(Style::Realistic),
                online: None,
                tags,
                files: files.iter().map(|(f, _)| format!("{item_id}/{f}")).collect(),
                thumbnail: None,
                triangles: None,
                size_m: None,
                pivot: Pivot::Base,
                open: false,
                shared_uvs: false,
                licence: Some("CC0-1.0".into()),
                source: Some(source.clone()),
                moves: Vec::new(),
                views: Vec::new(),
            };
            let picture = img.thumbnail(THUMBNAIL, THUMBNAIL).to_rgba8();
            return keep(library, item, &files, Some(picture));
        }
        let about = Saving {
            name: &name,
            kind: kind_of,
            tags,
            licence: "CC0-1.0",
            source: Some(source.clone()),
            height_m: None,
            parts: Vec::new(),
            scan: true,
        };
        save(library, &temp, &files[0].0, &about)
    })();
    let _ = std::fs::remove_dir_all(&temp);
    saved
}

// ----- the agents' tools -----

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    vec![
        tool(
            "library_fetch",
            "Fetch a 1K CC0 asset from Poly Haven (https://polyhaven.com) into the project library: a model (must pass the asset gate), a surface with all its maps, or an HDRI. Records source and licence.",
            json!({"id":s("Poly Haven asset slug"),"kind":{"type":"string","enum":["model","texture","hdri"]}}),
            &["id", "kind"],
        ),
        tool(
            "library_search",
            "Finds ready assets (vehicles, houses, roads, furniture, trees, stones, props, materials, textures, sounds) by words, category and style, with size, triangles, licence and pictures. Look here before making a prop yourself. An empty search lists the categories.",
            json!({
                "query": s("Words, such as \"wood chair\"; empty lists everything"),
                "kind": s("model, material, texture, sprite, tiles, sound, font or graph"),
                "category": s("A shelf or part of one: nature, furniture/seating, chairs"),
                "style": s("realistic, stylized, low_poly, flat2d or pixel"),
                "source": s("built_in, yours or project"),
                "offset": {"type":"integer","minimum":0,"description":"Start at next_offset to continue a search."},
            }),
            &[],
        ),
        tool(
            "library_look",
            "Shows a vehicle, building, road, street thing, stone, piece of furniture or plant of the library before you take it: pictures from all sides and inside, size, moving parts, and what can be changed. With `changes` it shows the changed one. Takes some seconds.",
            json!({ "item": s("Its id from library_search"),
                "changes": {"type":"object","description":"Only what differs; the answer says what there is and how"},
                "pose": {"type":"object","description":"Moving parts elsewhere: { \"Turret\": 40 }"} }),
            &["item"],
        ),
        tool(
            "library_add",
            "Copies a library item into the project and notes its licence in docs/credits.md. Models made with model_run stay editable.",
            json!({ "item": s("Its id from library_search"), "name": s("Its name in the project; default its own"),"dry_run":{"type":"boolean","description":"Preview paths, licence and conflicts without writing."},
                "pictures":{"type":"integer","description":"Vehicles and buildings: pixels a side of the largest, 256 to 4096 (default); 1024 for many"},
                "light":{"type":"boolean","description":"Plants: under 8,000 triangles, for where many stand"},
                "changes":{"type":"object","description":"What differs, as in library_look. With the name of one added before, that one changes."} }),
            &["item"],
        ),
        tool(
            "library_save",
            "Keeps an asset of this project in the library, for every project of this user. Models must pass the asset gate. An .fbx becomes a base mesh that model_run goes on from.",
            json!({
                "file": s("assets/models/chair.glb"), "height_m": { "type": "number" },
                "parts": { "type": "array", "items": { "type": "string" } },
                "name": s("Oak chair"),
                "kind": s("Default model"),
                "tags": { "type": "array", "items": { "type": "string" } },
                "licence": s("\"Own work\" when it was made here, else the licence it came with"),
                "source": s("Where it came from, when it was not made here"),
            }),
            &["file", "name", "licence"],
        ),
    ]
}

fn kind_arg(args: &Value) -> Result<Option<ItemKind>, EngineError> {
    let Some(k) = args.get("kind").and_then(Value::as_str) else { return Ok(None) };
    let known = ItemKind::ALL.map(ItemKind::name);
    ItemKind::ALL.into_iter().find(|i| i.name() == k).map(Some).ok_or_else(|| {
        EngineError::new("unknown_kind", "kind", format!("No kind `{k}`."))
            .suggest(did_you_mean(k, known))
            .fix(format!("Use one of: {}.", known.join(", ")))
    })
}

fn style_arg(args: &Value) -> Result<Option<Style>, EngineError> {
    let Some(s) = args.get("style").and_then(Value::as_str) else { return Ok(None) };
    let known = Style::ALL.map(Style::name);
    Style::ALL.into_iter().find(|i| i.name() == s).map(Some).ok_or_else(|| {
        EngineError::new("unknown_style", "style", format!("No style `{s}`."))
            .suggest(did_you_mean(s, known))
            .fix(format!("Use one of: {}.", known.join(", ")))
    })
}

/// Describes Poly Haven map suffixes after project renaming. A single
/// greyscale image drives either bump or true displacement.
fn texture_maps(files: &[String]) -> Value {
    let mut maps = serde_json::Map::new();
    for file in files {
        let Some((base, _)) = file.rsplit_once('.') else { continue };
        let Some((_, suffix)) = base.rsplit_once('-') else { continue };
        let (channel, space) = match suffix {
            "diff" => ("base_color", "sRGB"),
            "nor_gl" => ("normal_opengl", "linear"),
            "rough" => ("roughness", "linear"),
            "ao" => ("occlusion", "linear"),
            "disp" => ("height_displacement", "linear"),
            _ => continue,
        };
        maps.insert(channel.into(), json!({"file":file,"color_space":space}));
    }
    Value::Object(maps)
}

/// How large the pictures of what is made may be.
fn pictures_arg(args: &Value) -> Result<u32, EngineError> {
    let sizes = library_vehicles::PICTURES;
    let Some(v) = args.get("pictures") else { return Ok(*sizes.end()) };
    v.as_u64().and_then(|v| u32::try_from(v).ok()).filter(|v| sizes.contains(v)).ok_or_else(|| {
        let message =
            format!("Expected a whole number of pixels, {} to {}.", sizes.start(), sizes.end());
        EngineError::new("bad_argument", "pictures", message)
    })
}

fn bool_arg(args: &Value, name: &str) -> Result<bool, EngineError> {
    match args.get(name) {
        None => Ok(false),
        Some(Value::Bool(v)) => Ok(*v),
        _ => Err(EngineError::new("bad_argument", name, "Expected true or false.")),
    }
}

/// The settings an agent's `changes` make, when it gave some.
fn changes_arg(pack: &Loaded, item: &Item, args: &Value) -> Result<Option<String>, EngineError> {
    let Some(changes) = args.get("changes").filter(|c| !c.is_null()) else { return Ok(None) };
    let Some((settings, _)) = made(pack, item) else {
        return Err(only_made("changes", pack, item));
    };
    library_made::changed(settings, changes).map(Some)
}

fn only_made(what: &str, pack: &Loaded, item: &Item) -> EngineError {
    let message = format!("{} is ready as it is, not made from settings.", full_id(pack, item));
    EngineError::new("not_made", what, message)
        .fix("Add it, then use asset_inspect and asset_render, or model_run when it has its lists.")
}

/// `library_look`.
fn look(library: &Library, args: &Value) -> Result<ToolOutput, EngineError> {
    let (pack, item) = library.find(need_str(args, "item")?)?;
    let Some((settings, maker)) = made(pack, item) else {
        return seen_online(pack, item);
    };
    let own = changes_arg(pack, item, args)?;
    let mut pose = Vec::new();
    match args.get("pose") {
        None | Some(Value::Null) => {}
        Some(Value::Object(all)) => {
            for (name, to) in all {
                let to = to.as_f64().ok_or_else(|| {
                    EngineError::new("bad_argument", "pose", format!("{name}: expected a number."))
                })?;
                pose.push((name.clone(), to));
            }
        }
        _ => {
            return Err(EngineError::new("bad_argument", "pose", "Expected an object.")
                .fix("Such as { \"Turret\": 40 }."));
        }
    }
    let seen = library_made::look(settings, own.as_deref(), &pose)?;
    let mut facts = seen.facts;
    facts["item"] = json!(full_id(pack, item));
    facts["next"] = json!(format!(
        "library_add with the same item and changes puts it in the project; engine_docs `{}` says how to use it.",
        maker.topic()
    ));
    let mut out = ok(facts);
    let caption = format!("From left to right, row by row: {}.", seen.views.join(", "));
    asset_tools::show(&mut out, &seen.sheet, caption)?;
    Ok(out)
}

/// A model of the website as its picture shows it, with its facts.
fn seen_online(pack: &Loaded, item: &Item) -> Result<ToolOutput, EngineError> {
    use crate::pieces::online;
    let picture = Some(item)
        .filter(|i| crate::library_online::is(pack, i))
        .and_then(|i| online::picture(&i.id, online::Picture::Large, true))
        .and_then(|b| image::load_from_memory(&b).ok());
    let Some(picture) = picture else { return Err(only_made("item", pack, item)) };
    let list = online::known();
    let of = list.as_ref().and_then(|l| l.get(&item.id));
    let mut out = ok(json!({
        "item": full_id(pack, item), "name": item.name, "about": of.map(|o| &o.about),
        "size_m": item.size_m, "triangles": item.triangles, "licence": pack.licence(item),
        "download_bytes": of.map(|o| o.full.bytes),
        "next": "library_add downloads it into the project; material_put gives its parts other materials.",
    }));
    asset_tools::show(&mut out, &picture.to_rgba8(), format!("{}.", item.name))?;
    Ok(out)
}

/// What the asset gate must be told of an item in the plan's content.
fn for_the_plan(item: &Item, files: &[String]) -> Option<Value> {
    let plain = Expect::default();
    // A budget, not a count: round, and with some room.
    let budget = |n: u64| (n + n / 10).next_multiple_of(10_000);
    let many = item.triangles.filter(|n| *n > plain.triangles).map(budget);
    let same = (item.open, item.shared_uvs, item.pivot, many)
        == (plain.open, plain.shared_uvs, plain.pivot, None);
    (!same).then(|| {
        json!({
            "file": files.first(), "open": item.open, "shared_uvs": item.shared_uvs,
            "pivot": item.pivot, "triangles": many, "size_m": many.and(item.size_m),
            "why": "Put these on its content item in the plan, or the asset gate refuses it.",
        })
    })
}

/// Runs a `library_*` tool. `yours` is the user's library folder.
pub(crate) fn call(
    yours: Option<&Path>,
    root: &Path,
    name: &str,
    args: &Value,
) -> Result<ToolOutput, EngineError> {
    match name {
        "library_fetch" => fetch_cc0(root, need_str(args, "id")?, need_str(args, "kind")?),
        "library_search" => {
            crate::pieces::online::first_known();
            let library = Library::open(yours, Some(root));
            search(&library, args)
        }
        "library_look" => {
            crate::pieces::online::first_known();
            let library = Library::open(yours, Some(root));
            let (pack, item) = library.find(need_str(args, "item")?)?;
            match crate::materials::of(pack, item) {
                Some(look) => crate::materials::shown(root, look, args.get("changes")),
                None => look(&library, args),
            }
        }
        "library_add" => {
            crate::pieces::online::first_known();
            let library = Library::open(yours, Some(root));
            let (pack, item) = library.find(need_str(args, "item")?)?;
            lies_on_a_thing(pack, item)?;
            let name = args.get("name").and_then(Value::as_str).unwrap_or(&item.id);
            let preview = bool_arg(args, "dry_run")?;
            let own = changes_arg(pack, item, args)?;
            let light = bool_arg(args, "light")?;
            if light && !made(pack, item).is_some_and(|(_, m)| m == Maker::Plant) {
                return Err(EngineError::new(
                    "bad_argument",
                    "light",
                    "Only plants have a light version.",
                )
                .fix(
                    "Leave it out. For vehicles and buildings, pictures: 1024 makes them lighter.",
                ));
            }
            let making =
                Making { pictures: pictures_arg(args)?, own: own.as_deref(), light, told: None };
            if preview && item.online.is_some() {
                return Ok(ok(
                    json!({"dry_run":true,"item":full_id(pack,item),"downloads_from":item.source,"credit_file":"docs/credits.md","licence":pack.licence(item)}),
                ));
            }
            let files = if preview {
                import_item(root, pack, item, name, making, true)?
            } else {
                add_with(root, pack, item, name, making)?
            };
            let maps = (item.kind == ItemKind::Texture).then(|| texture_maps(&files));
            if preview {
                return Ok(ok(
                    json!({"dry_run":true,"maps":maps,"item":full_id(pack,item),"files":files,"credit_file":"docs/credits.md","licence":pack.licence(item),"origin":item.source.as_ref().or(pack.pack.source.as_ref())}),
                ));
            }
            let next = match item.kind {
                ItemKind::Model if crate::library_online::is(pack, item) => {
                    "Use it in a scene: mesh { model: file }. Other materials for its parts: material_put."
                }
                ItemKind::Model if let Some((_, maker)) = made(pack, item) => maker.use_it(),
                ItemKind::Model => {
                    "Use it in a scene: mesh { model: file }. Change it with model_run and paint_run when it has those files."
                }
                ItemKind::Material => {
                    "Run its lines on a model: read the file and give them to paint_run."
                }
                ItemKind::Texture
                    if maps.as_ref().and_then(Value::as_object).is_some_and(|m| !m.is_empty()) =>
                {
                    "Use the named maps with their indicated color spaces. Set displacement scale for the scene."
                }
                _ => "Use the first file in a scene, material or HUD.",
            };
            Ok(ok(json!({
                "added": full_id(pack, item), "files": files, "maps":maps, "licence": pack.licence(item),
                "size_m": item.size_m, "next": next, "plan": for_the_plan(item, &files),
                "moves": (!item.moves.is_empty()).then_some(&item.moves),
                "views": (!item.views.is_empty()).then_some(&item.views),
            })))
        }
        _ => {
            let yours = yours.ok_or_else(|| {
                EngineError::new("no_library", "", "This run has no library folder to save in.")
            })?;
            let tags = args.get("tags").and_then(Value::as_array).into_iter().flatten();
            let about = Saving {
                name: need_str(args, "name")?,
                kind: kind_arg(args)?.unwrap_or(ItemKind::Model),
                tags: tags.filter_map(|t| t.as_str().map(str::to_lowercase)).take(20).collect(),
                licence: need_str(args, "licence")?,
                source: args.get("source").and_then(Value::as_str).map(str::to_string),
                height_m: args.get("height_m").and_then(Value::as_f64).map(|h| h as f32),
                parts: (args.get("parts").and_then(Value::as_array).into_iter().flatten())
                    .filter_map(|p| p.as_str().map(str::to_string))
                    .collect(),
                scan: false,
            };
            let id = save(yours, root, need_str(args, "file")?, &about)?;
            Ok(ok(json!({ "saved": id, "next": "library_search finds it in every project." })))
        }
    }
}

fn search(library: &Library, args: &Value) -> Result<ToolOutput, EngineError> {
    let query = args.get("query").and_then(Value::as_str).unwrap_or("");
    let source = match args.get("source").and_then(Value::as_str) {
        None => None,
        Some(s) => {
            let all = [Source::BuiltIn, Source::Yours, Source::Project];
            Some(all.into_iter().find(|x| x.name() == s).ok_or_else(|| {
                EngineError::new("unknown_source", "source", format!("No source `{s}`."))
                    .suggest(did_you_mean(s, all.map(Source::name)))
                    .fix("Use built_in, yours or project.")
            })?)
        }
    };
    let shelf = args.get("category").and_then(Value::as_str).unwrap_or("");
    let style = style_arg(args)?;
    let mut found = library.search(query, kind_arg(args)?, source);
    found.retain(|(_, i)| i.on_shelf(shelf) && (style.is_none() || i.style == style));
    let offset = match args.get("offset") {
        None => 0,
        Some(v) => v.as_u64().and_then(|i| usize::try_from(i).ok()).ok_or_else(|| {
            EngineError::new("bad_argument", "offset", "Expected a nonnegative integer.")
        })?,
    };
    let total = found.len();
    let found = &found[offset.min(total)..];
    let next_offset = (found.len() > FOUND).then(|| offset + FOUND);
    let items: Vec<Value> = found
        .iter()
        .take(FOUND)
        .map(|(p, i)| {
            let mut one = json!({
                "item": full_id(p, i), "name": i.name, "kind": i.kind, "category": i.category, "style": i.style,
                "tags": i.tags, "download": i.online.is_some(),
                "size_m": i.size_m, "triangles": i.triangles, "licence": p.licence(i),
                "source": p.source.name(), "origin":i.source.as_ref().or(p.pack.source.as_ref()),
                "editable": i.files.iter().any(|f| f.ends_with(asset_tools::MODEL) || f.ends_with(asset_tools::PAINT)),
            });
            if made(p, i).is_some() {
                one["changeable"] = json!(true);
            }
            for (key, names) in [("moves", &i.moves), ("views", &i.views)] {
                if !names.is_empty() {
                    one[key] = json!(names);
                }
            }
            one
        })
        .collect();
    let shelves = library.shelves();
    let all = query.trim().is_empty();
    let open = all && shelf.is_empty();
    // A shelf by itself says what is on it, narrower.
    let below: Vec<String> = if all && !open {
        let below = library.shelves_below(shelf, |_| true);
        below.into_iter().map(|(s, n)| format!("{s}: {n}")).collect()
    } else {
        Vec::new()
    };
    let mut out = ok(json!({
        "found": total, "categories": (open || total == 0).then_some(&shelves), "shelves": (!below.is_empty()).then_some(below),
        "items": items, "offset":offset,"next_offset":next_offset,
        "refused_packs": library.refused.iter().map(|e| e.to_json()["error"].clone()).collect::<Vec<_>>(),
        "next": if total>0 && found.is_empty() {
            "End of results."
        }else if found.is_empty() {
            "Nothing fits. Try fewer words or one of the categories, or make it with model_run."
        } else if found.iter().take(FOUND).any(|(p, i)| made(p, i).is_some()) {
            "library_look shows one that has changeable: true from all sides, and what can be changed; library_add puts one in the project."
        } else {
            "Put one in the project with library_add."
        },
    }));
    let pictured: Vec<(String, RgbaImage)> = found
        .iter()
        .take(FOUND)
        .filter_map(|(p, i)| {
            let img = image::load_from_memory(&p.thumbnail(i)?).ok()?.to_rgba8();
            Some((full_id(p, i), img))
        })
        .take(SHOWN)
        .collect();
    if !pictured.is_empty() {
        let names: Vec<&str> = pictured.iter().map(|(n, _)| n.as_str()).collect();
        let sheet = sheet(pictured.iter().map(|(_, i)| i));
        let caption = format!("Library items, from left to right: {}.", names.join(", "));
        asset_tools::show(&mut out, &sheet, caption)?;
    }
    Ok(out)
}

/// Thumbnails side by side.
fn sheet<'a>(pictures: impl Iterator<Item = &'a RgbaImage>) -> RgbaImage {
    let all: Vec<_> = pictures.collect();
    let side = THUMBNAIL;
    let mut out = RgbaImage::from_pixel(side * all.len() as u32, side, Rgba([41, 41, 41, 255]));
    for (i, p) in all.iter().enumerate() {
        let x = i as u32 * side + side.saturating_sub(p.width()) / 2;
        let y = side.saturating_sub(p.height()) / 2;
        imageops::overlay(&mut out, *p, i64::from(x), i64::from(y));
    }
    out
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
