//! Letters: which font of this PC has them, where they stand in their line,
//! and their outlines. Everything is measured in letter heights, so one line
//! serves every size.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use fontdb::{Database, Family, ID, Query, Weight};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer, Variation};
use zeno::Command;

/// How a line is written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hand {
    /// A font by name; none is the usual one.
    pub font: Option<Arc<str>>,
    pub weight: u16,
    /// Every letter as wide as the next.
    pub mono: bool,
    /// Every letter by itself: none that melt into one, as `fi`.
    pub apart: bool,
    /// Draw letters thicker when the font has no bold ones.
    pub thicken: bool,
}

#[derive(Debug)]
pub struct Line {
    /// From left to right.
    pub letters: Vec<Letter>,
    pub wide: f32,
    /// A script whose letters hold on to each other: no room between them.
    pub joined: bool,
}

#[derive(Debug)]
pub struct Letter {
    /// Its number in reading order.
    pub n: usize,
    /// Where it begins, and how far it is to the next one.
    pub x: f32,
    pub wide: f32,
    /// Around its beginning on the line, down is more.
    pub outline: Vec<Command>,
    /// Emojis have colours of their own.
    pub coloured: Vec<Coloured>,
}

#[derive(Debug, Clone)]
pub struct Coloured {
    pub font: Arc<Font>,
    pub glyph: u16,
    pub at: [f32; 2],
}

impl Letter {
    pub fn is_empty(&self) -> bool {
        self.outline.is_empty() && self.coloured.is_empty()
    }
}

/// One font file at one weight.
#[derive(Debug)]
pub struct Font {
    pub data: Vec<u8>,
    pub index: u32,
    set: Vec<Variation>,
    /// Letters drawn thicker, because there is no bold font: by so much.
    fat: f32,
}

impl Font {
    pub fn face(&self) -> Option<Face<'_>> {
        let mut face = Face::from_slice(&self.data, self.index)?;
        face.set_variations(&self.set);
        Some(face)
    }
}

/// Lines that are kept. A video shows the same few over and over.
const KEPT: usize = 400;

struct Fonts {
    all: Database,
    open: HashMap<(ID, u16), Option<Arc<Font>>>,
    /// Which font has a letter that the wanted one does not have.
    instead: HashMap<(char, bool), Option<ID>>,
    /// Families out of the font library, by the name they were asked for.
    library: HashMap<Arc<str>, Vec<ID>>,
    lines: HashMap<(Arc<str>, Hand), (Arc<Line>, u64)>,
    now: u64,
}

static FONTS: LazyLock<Mutex<Fonts>> = LazyLock::new(|| {
    let mut all = Database::new();
    all.load_system_fonts();
    Mutex::new(Fonts {
        all,
        open: HashMap::new(),
        instead: HashMap::new(),
        library: HashMap::new(),
        lines: HashMap::new(),
        now: 0,
    })
});

const USUAL: &[&str] = &[
    "Segoe UI Variable",
    "Segoe UI",
    "SF Pro Display",
    "SF Pro",
    "Helvetica Neue",
    "Inter",
    "Noto Sans",
    "DejaVu Sans",
    "Arial",
];
const MONO: &[&str] = &["Cascadia Code", "Consolas", "SF Mono", "Menlo", "DejaVu Sans Mono"];
const EMOJI: &[&str] = &["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"];
const JAPANESE: &[&str] = &["Yu Gothic UI", "Yu Gothic", "Meiryo", "Hiragino Sans"];
const CHINESE: &[&str] =
    &["Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC"];
const KOREAN: &[&str] = &["Malgun Gothic", "Apple SD Gothic Neo", "Noto Sans CJK KR"];
const OTHERS: &[&str] = &[
    "Segoe UI",
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Gadugi",
    "Segoe UI Symbol",
    "Segoe UI Historic",
    "Geeza Pro",
    "Kohinoor Devanagari",
    "Apple Symbols",
];

/// The names of the fonts of this PC.
pub fn names() -> Vec<String> {
    let fonts = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all: Vec<String> =
        fonts.all.faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Looks for the fonts now, so that the first title does not have to wait.
pub fn warm() {
    line("Aa", &Hand { font: None, weight: 600, mono: false, apart: false, thicken: true });
}

pub fn line(text: &str, hand: &Hand) -> Arc<Line> {
    let mut fonts = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    fonts.now += 1;
    let now = fonts.now;
    let key = (Arc::from(text), hand.clone());
    if let Some((line, used)) = fonts.lines.get_mut(&key) {
        *used = now;
        return line.clone();
    }
    let line = Arc::new(fonts.write(text, hand));
    if fonts.lines.len() >= KEPT {
        let half = now.saturating_sub(KEPT as u64 / 2);
        fonts.lines.retain(|_, (_, used)| *used > half);
    }
    fonts.lines.insert(key, (line.clone(), now));
    line
}

/// A piece of a line that one font writes in one direction.
struct Run {
    text: Range<usize>,
    font: Arc<Font>,
    back: bool,
}

/// What is asked of every letter of a line.
#[derive(Clone, Copy)]
struct Way {
    apart: bool,
    thicken: bool,
}

impl Fonts {
    fn write(&mut self, text: &str, hand: &Hand) -> Line {
        let runs = self.runs(text, hand);
        let mut line = Line { letters: Vec::new(), wide: 0.0, joined: text.chars().any(is_joined) };
        let mut starts = Vec::new();
        for r in runs {
            let way = Way { apart: hand.apart, thicken: hand.thicken };
            shape(text, &r, way, &mut line, &mut starts);
        }
        // Numbers in the order in which they are read.
        let mut order: Vec<usize> = (0..starts.len()).collect();
        order.sort_by_key(|i| starts[*i]);
        for (n, i) in order.into_iter().enumerate() {
            line.letters[i].n = n;
        }
        line
    }

    fn runs(&mut self, text: &str, hand: &Hand) -> Vec<Run> {
        let Some(usual) = self.usual(hand) else { return Vec::new() };
        let japanese = text.chars().any(|c| matches!(c, '\u{3040}'..='\u{30ff}'));
        let mut out: Vec<Run> = Vec::new();
        for (part, back) in directions(text) {
            let from = out.len();
            let mut chars = text[part.clone()].char_indices().peekable();
            let mut font = usual.clone();
            while let Some((i, c)) = chars.next() {
                let next = chars.peek().map(|n| n.1);
                if !keeps_font(c) {
                    let picture =
                        next == Some('\u{fe0f}') || matches!(c, '\u{1f000}'..='\u{1fbff}');
                    font = if !picture && has(&usual, c) {
                        usual.clone()
                    } else {
                        self.instead(c, picture, japanese, hand).unwrap_or_else(|| usual.clone())
                    };
                }
                let (a, b) = (part.start + i, part.start + i + c.len_utf8());
                match out[from..].last_mut() {
                    Some(r) if Arc::ptr_eq(&r.font, &font) => r.text.end = b,
                    _ => out.push(Run { text: a..b, font: font.clone(), back }),
                }
            }
            if back {
                out[from..].reverse();
            }
        }
        out
    }

    fn usual(&mut self, hand: &Hand) -> Option<Arc<Font>> {
        let wanted = hand.font.as_ref().and_then(|name| {
            self.named(&[&**name], hand.weight).or_else(|| self.library_font(name, hand.weight))
        });
        let names = if hand.mono { MONO } else { USUAL };
        let id = wanted
            .or_else(|| self.named(names, hand.weight))
            .or_else(|| self.all.faces().next().map(|f| f.id))?;
        self.font(id, hand.weight)
    }

    /// A family that this PC does not have, out of the font library.
    fn library_font(&mut self, name: &Arc<str>, weight: u16) -> Option<ID> {
        if !self.library.contains_key(name) {
            let taken = bhippi_fonts::Pack::own()
                .and_then(|pack| pack.take(pack.family(name)?).ok())
                .map_or(Vec::new(), |t| t.files);
            let mut ids = Vec::new();
            for (_, data) in taken {
                ids.extend(self.all.load_font_source(fontdb::Source::Binary(Arc::new(data))));
            }
            self.library.insert(name.clone(), ids);
        }
        let ids = self.library.get(name)?;
        let far = |id: &ID| {
            let face = self.all.face(*id);
            face.map(|f| (f.style != fontdb::Style::Normal, f.weight.0.abs_diff(weight)))
        };
        ids.iter().copied().min_by_key(far)
    }

    fn named(&self, names: &[&str], weight: u16) -> Option<ID> {
        let one = |name: &&str| {
            let families = [Family::Name(name)];
            let q = Query { families: &families, weight: Weight(weight), ..Query::default() };
            self.all.query(&q)
        };
        names.iter().find_map(one)
    }

    fn font(&mut self, id: ID, weight: u16) -> Option<Arc<Font>> {
        if let Some(f) = self.open.get(&(id, weight)) {
            return f.clone();
        }
        let font = self.read(id, weight).map(Arc::new);
        self.open.insert((id, weight), font.clone());
        font
    }

    fn read(&self, id: ID, weight: u16) -> Option<Font> {
        let own = self.all.face(id)?.weight.0;
        let (data, index) = self.all.with_face_data(id, |data, index| (data.to_vec(), index))?;
        let face = Face::from_slice(&data, index)?;
        let mut set = Vec::new();
        for axis in face.variation_axes() {
            let value = match &axis.tag.to_bytes() {
                b"wght" => f32::from(weight),
                // The drawing for large letters.
                b"opsz" => axis.max_value.min(36.0),
                _ => continue,
            };
            let value = value.clamp(axis.min_value, axis.max_value);
            set.push(Variation { tag: axis.tag, value });
        }
        let is_bold = set.iter().any(|v| v.tag == Tag::from_bytes(b"wght")) || own >= 600;
        let fat = if weight >= 600 && !is_bold { 1.0 / 28.0 } else { 0.0 };
        Some(Font { data, index, set, fat })
    }

    /// A font that has the letter when the wanted one has not.
    fn instead(
        &mut self,
        c: char,
        picture: bool,
        japanese: bool,
        hand: &Hand,
    ) -> Option<Arc<Font>> {
        if let Some(id) = self.instead.get(&(c, picture || japanese)) {
            let id = (*id)?;
            return self.font(id, hand.weight);
        }
        let near: &[&[&str]] = match c {
            _ if picture => &[EMOJI],
            '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' => {
                &[KOREAN]
            }
            '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}'
                if japanese || matches!(c, '\u{3040}'..='\u{30ff}') =>
            {
                &[JAPANESE, CHINESE]
            }
            '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' => {
                &[CHINESE, JAPANESE]
            }
            '\u{20000}'..='\u{3ffff}' => &[CHINESE, JAPANESE],
            _ => &[OTHERS, EMOJI],
        };
        let knows = |id: ID| {
            let look = |data: &[u8], i: u32| {
                let face = rustybuzz::ttf_parser::Face::parse(data, i).ok()?;
                face.glyph_index(c)
            };
            self.all.with_face_data(id, look).flatten().is_some()
        };
        let mut near =
            near.iter().flat_map(|l| l.iter()).filter_map(|n| self.named(&[n], hand.weight));
        let id = near
            .find(|id| knows(*id))
            .or_else(|| self.all.faces().map(|f| f.id).find(|id| knows(*id)));
        self.instead.insert((c, picture || japanese), id);
        self.font(id?, hand.weight)
    }
}

/// Pieces that run in one direction, in the order in which they are seen.
fn directions(text: &str) -> Vec<(Range<usize>, bool)> {
    let info = unicode_bidi::BidiInfo::new(text, None);
    let Some(all) = info.paragraphs.first() else { return Vec::new() };
    let (levels, runs) = info.visual_runs(all, all.range.clone());
    runs.into_iter().map(|r| (r.clone(), levels[r.start].is_rtl())).collect()
}

fn has(font: &Font, c: char) -> bool {
    font.face().is_some_and(|f| f.glyph_index(c).is_some())
}

/// Belongs to the letter before it, whichever font that is in.
fn keeps_font(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}')
        || matches!(c, '\u{1f3fb}'..='\u{1f3ff}' | '\u{20e3}' | '\u{e0020}'..='\u{e007f}')
}

/// Arabic and its relatives: letters that hold on to each other.
fn is_joined(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{08ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
        || matches!(c, '\u{0900}'..='\u{0dff}' | '\u{1800}'..='\u{18af}')
}

fn shape(text: &str, run: &Run, way: Way, line: &mut Line, starts: &mut Vec<usize>) {
    let Some(face) = run.font.face() else { return };
    let mut b = UnicodeBuffer::new();
    for (i, c) in text[run.text.clone()].char_indices() {
        b.add(c, (run.text.start + i) as u32);
    }
    b.set_direction(if run.back { Direction::RightToLeft } else { Direction::LeftToRight });
    b.guess_segment_properties();
    let off = |tag| Feature::new(Tag::from_bytes(tag), 0, ..);
    let calm = [off(b"liga"), off(b"clig"), off(b"calt")];
    let out = rustybuzz::shape(&face, if way.apart { &calm } else { &[] }, b);
    let k = 1.0 / face.units_per_em() as f32;
    let mut last = None;
    for (g, p) in out.glyph_infos().iter().zip(out.glyph_positions()) {
        if last != Some(g.cluster) {
            last = Some(g.cluster);
            starts.push(g.cluster as usize);
            line.letters.push(Letter {
                n: 0,
                x: line.wide,
                wide: 0.0,
                outline: Vec::new(),
                coloured: Vec::new(),
            });
        }
        let Some(l) = line.letters.last_mut() else { return };
        let at = [l.wide + p.x_offset as f32 * k, -(p.y_offset as f32) * k];
        let id = GlyphId(g.glyph_id as u16);
        if face.is_color_glyph(id) || face.glyph_raster_image(id, u16::MAX).is_some() {
            l.coloured.push(Coloured { font: run.font.clone(), glyph: id.0, at });
        } else {
            let mut pen = Pen { out: &mut l.outline, at, k };
            face.outline_glyph(id, &mut pen);
            if way.thicken && run.font.fat > 0.0 {
                fatten(&mut l.outline, run.font.fat);
            }
        }
        l.wide += p.x_advance as f32 * k;
        line.wide += p.x_advance as f32 * k;
    }
}

/// Draws the edge of a letter thicker, as long as there is no bold one.
fn fatten(outline: &mut Vec<Command>, by: f32) {
    let mut edge = Vec::new();
    let mut stroke = zeno::Stroke::new(by);
    stroke.join(zeno::Join::Round);
    zeno::apply(&outline[..], stroke, None, &mut edge);
    outline.append(&mut edge);
}

struct Pen<'a> {
    out: &'a mut Vec<Command>,
    at: [f32; 2],
    k: f32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> zeno::Vector {
        zeno::Vector::new(self.at[0] + x * self.k, self.at[1] - y * self.k)
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.out.push(Command::MoveTo(self.p(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.out.push(Command::LineTo(self.p(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.out.push(Command::QuadTo(self.p(a, b), self.p(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.out.push(Command::CurveTo(self.p(a, b), self.p(c, d), self.p(x, y)));
    }
    fn close(&mut self) {
        self.out.push(Command::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hand() -> Hand {
        Hand { font: None, weight: 600, mono: false, apart: false, thicken: true }
    }

    #[test]
    fn letters_stand_side_by_side() {
        let l = line("Wave To", &hand());
        assert_eq!(l.letters.len(), 7);
        assert!(l.letters.windows(2).all(|w| (w[0].x + w[0].wide - w[1].x).abs() < 1e-4));
        assert_eq!(l.letters.iter().map(|l| l.n).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6]);
        assert!(l.letters[4].is_empty() && !l.letters[0].is_empty());
        assert!(l.wide > 2.5 && l.wide < 5.0, "{}", l.wide);
        // The same line is not written twice.
        assert!(Arc::ptr_eq(&l, &line("Wave To", &hand())));
        // Heavier letters are wider.
        let bold = line("Wave To", &Hand { weight: 700, ..hand() });
        let thin = line("Wave To", &Hand { weight: 300, ..hand() });
        assert!(thin.wide < bold.wide, "{} {}", thin.wide, bold.wide);
        let mono = line("il.W", &Hand { mono: true, ..hand() });
        assert!(mono.letters.iter().all(|l| (l.wide - mono.letters[0].wide).abs() < 1e-4));
    }

    #[test]
    fn a_font_that_is_not_there_is_no_trouble() {
        let l = line("Hello", &Hand { font: Some("No Such Font 77".into()), ..hand() });
        assert_eq!(l.wide, line("Hello", &hand()).wide);
        assert!(names().len() > 3);
    }

    #[test]
    #[ignore = "needs the font library: BHIPPI_FONTS names it"]
    fn a_font_of_the_library_is_taken_by_name() {
        let own = |font: &str, weight| {
            line("LAP 2/3", &Hand { font: Some(font.into()), weight, ..hand() }).wide
        };
        let usual = line("LAP 2/3", &hand()).wide;
        assert_ne!(own("Press Start 2P", 400), usual);
        assert_eq!(own("press start 2p", 400), own("Press Start 2P", 400));
        assert_ne!(own("Orbitron", 400), own("Orbitron", 900), "its weights too");
    }

    /// Letters of the whole world: every one is found in some font.
    #[test]
    fn other_scripts() {
        for (text, letters) in
            [("東京の夜", 4), ("서울", 2), ("北京", 2), ("Ночь", 4), ("Αθήνα", 5)]
        {
            let l = line(text, &hand());
            assert_eq!(l.letters.len(), letters, "{text}");
            assert!(l.letters.iter().all(|l| !l.is_empty()), "{text}");
        }
        // From right to left: the first letter that is read stands right.
        let l = line("שלום", &hand());
        assert_eq!(l.letters.iter().map(|l| l.n).collect::<Vec<_>>(), [3, 2, 1, 0]);
        let l = line("ab שלום", &hand());
        assert_eq!(l.letters.iter().map(|l| l.n).collect::<Vec<_>>(), [0, 1, 2, 6, 5, 4, 3]);
        assert!(line("سلام", &hand()).joined);
    }

    #[test]
    fn emojis_have_their_own_colours() {
        for one in ["🔥", "👍🏽", "👨‍👩‍👧", "❤️", "1️⃣"] {
            let l = line(one, &hand());
            // Some are put together from several pictures.
            assert_eq!(l.letters.len(), 1, "{one}");
            assert!(!l.letters[0].coloured.is_empty() && l.letters[0].outline.is_empty(), "{one}");
        }
        let l = line("Hot 🔥!", &hand());
        assert_eq!(l.letters.len(), 6);
        assert!(l.letters[4].outline.is_empty() && !l.letters[5].outline.is_empty());
    }
}
