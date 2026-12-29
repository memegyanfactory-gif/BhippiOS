//! Text for the splash, drawn on the CPU. The splash runs on a thread of
//! its own before GPUI exists, so it cannot use GPUI's text: glyphs are
//! rasterised here with `swash` (already part of the build through GPUI's
//! text stack) from a font of the system's, and kept per size.
//!
//! No font file is shipped: on Windows this reads Segoe UI
//! from the Fonts folder. With no font at all the splash shows its picture
//! and its progress line without words.

use std::collections::HashMap;

use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// The app's name.
    Name,
    /// Everything else.
    Small,
    /// Codes and numbers.
    Mono,
}

impl Face {
    const ALL: [Self; 3] = [Self::Name, Self::Small, Self::Mono];

    /// File names to try, in order.
    fn files(self) -> &'static [&'static str] {
        #[cfg(windows)]
        match self {
            Self::Name => &["SegUIVar.ttf", "seguisb.ttf", "segoeui.ttf", "arial.ttf"],
            Self::Small => &["SegUIVar.ttf", "segoeui.ttf", "arial.ttf"],
            Self::Mono => &["CascadiaMono.ttf", "consola.ttf", "cour.ttf"],
        }
        #[cfg(target_os = "macos")]
        {
            &["SFNS.ttf", "Helvetica.ttc"]
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            &["DejaVuSans.ttf"]
        }
    }

    /// Its weight, in a font that has them all in one file.
    fn weight(self) -> f32 {
        match self {
            Self::Name => 600.,
            Self::Small | Self::Mono => 400.,
        }
    }
}

fn font_folders() -> Vec<std::path::PathBuf> {
    #[cfg(windows)]
    {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        vec![std::path::PathBuf::from(windows).join("Fonts")]
    }
    #[cfg(target_os = "macos")]
    {
        vec!["/System/Library/Fonts".into(), "/Library/Fonts".into()]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        vec!["/usr/share/fonts/truetype/dejavu".into(), "/usr/share/fonts/TTF".into()]
    }
}

struct Glyph {
    left: i32,
    top: i32,
    w: usize,
    h: usize,
    alpha: Vec<u8>,
    advance: f32,
}

/// A BGRA picture to draw on (text only where it is opaque).
pub struct Canvas<'a> {
    pub buf: &'a mut [u8],
    pub w: usize,
    pub h: usize,
}

pub struct Fonts {
    faces: HashMap<Face, Vec<u8>>,
    context: ScaleContext,
    /// Per face, size (in quarter pixels) and character.
    glyphs: HashMap<(Face, u32, char), Glyph>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::load()
    }
}

impl Fonts {
    /// Reads the faces from the system's font folder (a few milliseconds).
    pub fn load() -> Self {
        let folders = font_folders();
        let mut faces = HashMap::new();
        for face in Face::ALL {
            let data = face.files().iter().find_map(|name| {
                folders.iter().find_map(|folder| std::fs::read(folder.join(name)).ok())
            });
            if let Some(data) = data.filter(|data| FontRef::from_index(data, 0).is_some()) {
                faces.insert(face, data);
            }
        }
        Self { faces, context: ScaleContext::new(), glyphs: HashMap::new() }
    }

    /// Whether any text can be drawn.
    #[cfg(test)]
    pub fn any(&self) -> bool {
        self.faces.contains_key(&Face::Name)
    }

    fn glyph(&mut self, face: Face, size: f32, ch: char) -> Option<&Glyph> {
        let key = (face, (size * 4.).round() as u32, ch);
        if !self.glyphs.contains_key(&key) {
            let data = self.faces.get(&face)?;
            let font = FontRef::from_index(data, 0)?;
            let id = font.charmap().map(ch);
            let weight = [("wght", face.weight())];
            let coords: Vec<_> = font.variations().normalized_coords(weight).collect();
            let advance = font.glyph_metrics(&coords).scale(size).advance_width(id);
            // Not hinted: thin strokes keep their weight, and words can glide.
            let builder = self.context.builder(font).size(size).hint(false);
            let mut scaler = builder.normalized_coords(&coords).build();
            let image =
                Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut scaler, id);
            let glyph = match image {
                Some(image) => Glyph {
                    left: image.placement.left,
                    top: image.placement.top,
                    w: image.placement.width as usize,
                    h: image.placement.height as usize,
                    alpha: image.data,
                    advance,
                },
                // A space, or a character the font does not have.
                None => Glyph { left: 0, top: 0, w: 0, h: 0, alpha: Vec::new(), advance },
            };
            self.glyphs.insert(key, glyph);
        }
        self.glyphs.get(&key)
    }

    /// How wide `text` is at `size` pixels, with `spacing` pixels added
    /// after each character.
    pub fn width(&mut self, text: &str, face: Face, size: f32, spacing: f32) -> f32 {
        let mut width = 0.;
        for ch in text.chars() {
            width += self.glyph(face, size, ch).map_or(0., |g| g.advance) + spacing;
        }
        (width - spacing).max(0.)
    }

    /// `text` cut to fit `max` pixels, with an ellipsis when cut.
    pub fn fit(&mut self, text: &str, face: Face, size: f32, max: f32) -> String {
        if self.width(text, face, size, 0.) <= max {
            return text.to_string();
        }
        let mut out: Vec<char> = text.chars().collect();
        while !out.is_empty() {
            out.pop();
            let cut: String = out.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(&cut, face, size, 0.) <= max {
                return cut;
            }
        }
        String::new()
    }

    /// `text` broken into at most `lines` lines of `max` pixels, the last
    /// one cut when there is more.
    pub fn wrap(
        &mut self,
        text: &str,
        face: Face,
        size: f32,
        max: f32,
        lines: usize,
    ) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut words = text.split_whitespace().peekable();
        while out.len() < lines && words.peek().is_some() {
            if out.len() + 1 == lines {
                let rest = words.collect::<Vec<_>>().join(" ");
                out.push(self.fit(&rest, face, size, max));
                break;
            }
            let mut line = words.next().unwrap_or_default().to_string();
            while let Some(word) = words.peek() {
                let longer = format!("{line} {word}");
                if self.width(&longer, face, size, 0.) > max {
                    break;
                }
                line = longer;
                words.next();
            }
            out.push(self.fit(&line, face, size, max));
        }
        out
    }

    /// Draws `text` with its left end at `x` and its baseline at `y`
    /// (device pixels), in `rgb` at `opacity`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        x: f32,
        y: f32,
        text: &str,
        face: Face,
        size: f32,
        rgb: [u8; 3],
        opacity: f32,
        spacing: f32,
    ) -> f32 {
        let opacity = (opacity.clamp(0., 1.) * 256.) as u32;
        let mut pen = x;
        for ch in text.chars() {
            let Some(glyph) = self.glyph(face, size, ch) else { break };
            let (gx, gy) = (pen.round() as i32 + glyph.left, y.round() as i32 - glyph.top);
            for row in 0..glyph.h {
                let py = gy + row as i32;
                if py < 0 || py as usize >= canvas.h {
                    continue;
                }
                for col in 0..glyph.w {
                    let px = gx + col as i32;
                    if px < 0 || px as usize >= canvas.w {
                        continue;
                    }
                    let a = (glyph.alpha[row * glyph.w + col] as u32 * opacity) >> 8;
                    if a == 0 {
                        continue;
                    }
                    let at = (py as usize * canvas.w + px as usize) * 4;
                    let dst = &mut canvas.buf[at..at + 3];
                    // The canvas is BGRA.
                    for (c, &ink) in [rgb[2], rgb[1], rgb[0]].iter().enumerate() {
                        let d = dst[c] as u32;
                        dst[c] = ((d * (255 - a) + ink as u32 * a) / 255) as u8;
                    }
                }
            }
            pen += glyph.advance + spacing;
        }
        (pen - x - spacing).max(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_measured_cut_and_drawn_inside_the_canvas() {
        let mut fonts = Fonts::load();
        if !fonts.any() {
            // No system font here (a bare build machine): nothing to check.
            return;
        }
        let wide = fonts.width("Your data", Face::Name, 13., 0.);
        assert!(wide > 30. && wide < 90., "{wide}");
        // Letter spacing adds between characters, not after the last.
        let spaced =
            fonts.width("AB", Face::Name, 13., 2.) - fonts.width("AB", Face::Name, 13., 0.);
        assert!((spaced - 2.).abs() < 1e-3);
        let cut = fonts.fit("Claude Code, Codex, Gemini CLI, OpenCode", Face::Name, 13., 90.);
        assert!(cut.ends_with('…') && fonts.width(&cut, Face::Name, 13., 0.) <= 90.);
        assert_eq!(fonts.fit("Codex", Face::Name, 13., 200.), "Codex");

        let lines = fonts.wrap(
            "Opening the chat database. A large one takes longer.",
            Face::Name,
            12.,
            150.,
            2,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| fonts.width(l, Face::Name, 12., 0.) <= 150.));
        assert_eq!(fonts.wrap("Short", Face::Name, 12., 150., 2), ["Short"]);

        let (w, h) = (120, 30);
        let mut buf = vec![0u8; w * h * 4];
        let mut canvas = Canvas { buf: &mut buf, w, h };
        // Partly off every edge: clipped, no panic.
        fonts.draw(&mut canvas, -8., 4., "Bhippi", Face::Small, 22., [255, 255, 255], 1., 0.);
        fonts.draw(&mut canvas, 100., 34., "OS", Face::Small, 22., [255, 255, 255], 1., 0.);
        let drawn =
            fonts.draw(&mut canvas, 4., 20., "Bhippi", Face::Small, 16., [59, 228, 122], 1., 0.);
        assert!(drawn > 20.);
        // Green ink: more green than red somewhere.
        assert!(buf.as_chunks::<4>().0.iter().any(|px| px[1] > 110 && px[2] < 90));
    }
}
