//! The programs of `shade.hlsl`, as graphics cards want them. They are made
//! beforehand and lie in `shade.bin`, so nobody waits for them. Whoever
//! changes the text makes them anew:
//!
//! `cargo test -p bhippi-film --lib -- --ignored makes_the_shades`

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D::{ID3DBlob, ID3DInclude};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HRESULT, PCSTR, s, w};

const TEXT: &str = include_str!("shade.hlsl");
const MADE: &[u8] = include_bytes!("shade.bin");

macro_rules! shades {
    ($($name:ident = $entry:literal),+ $(,)?) => {
        /// One of the programs that say which colour a pixel gets.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Shade { $($name),+ }

        impl Shade {
            pub const ALL: &[Shade] = &[$(Shade::$name),+];
            const NAMES: &[&str] = &[$($entry),+];
        }
    };
}

shades! {
    Film = "film",
    Grade = "grade",
    Put = "put",
    PutMultiply = "put_multiply",
    PutOverlay = "put_overlay",
    Lay = "lay",
    LayMultiply = "lay_multiply",
    LayOverlay = "lay_overlay",
    Turned = "lay_turned",
    TurnedMultiply = "turned_multiply",
    TurnedOverlay = "turned_overlay",
    Stretch = "stretch",
    Halve = "halve",
    Quarter = "quarter",
    Blur = "blur",
    Brightness = "brightness",
    Shine = "shine",
    Glow = "glow",
    Sharpen = "sharpen",
    Vignette = "vignette",
    Spot = "spot",
    Leak = "leak",
    Grain = "grain",
    Bars = "bars",
    Posterise = "posterise",
    Squares = "squares",
    Pixelate = "pixelate",
    Split = "split",
    Mirror = "mirror",
    Flip = "flip",
    Wave = "wave",
    GreenScreen = "green_screen",
    Dissolve = "dissolve",
    Dip = "dip",
    Push = "push",
    Slide = "slide",
    Wipe = "wipe",
    Zoom = "zoom",
    Iris = "iris",
    Glitch = "glitch",
    Burn = "burn",
    Thin = "thin",
    Whip = "whip",
    Shrink = "shrink",
    Light = "nv12_light",
    Colour = "nv12_colour",
}

/// The one that says where the four corners lie.
const CORNER: &str = "corner";

/// All of them: the corners first, then as in [`Shade::ALL`].
pub struct Shades(Vec<Vec<u8>>);

impl Shades {
    pub fn get() -> Result<&'static Self, &'static str> {
        static ALL: OnceLock<Result<Shades, String>> = OnceLock::new();
        let make = || match read(MADE) {
            Some(all) => Ok(Shades(all)),
            // Somebody works on the text.
            None => make().map(Shades),
        };
        ALL.get_or_init(make).as_ref().map_err(String::as_str)
    }

    pub fn corner(&self) -> &[u8] {
        &self.0[0]
    }

    pub fn of(&self, s: Shade) -> &[u8] {
        &self.0[s as usize + 1]
    }
}

/// A number for the text, however its lines end.
fn sum() -> u64 {
    let bytes = TEXT.bytes().filter(|b| *b != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// None: these were made of another text.
fn read(from: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (head, mut rest) = from.split_first_chunk::<8>()?;
    if u64::from_le_bytes(*head) != sum() {
        return None;
    }
    let mut all = Vec::with_capacity(Shade::ALL.len() + 1);
    for _ in 0..=Shade::ALL.len() {
        let (n, more) = rest.split_first_chunk::<4>()?;
        let (one, more) = more.split_at_checked(u32::from_le_bytes(*n) as usize)?;
        all.push(one.to_vec());
        rest = more;
    }
    Some(all)
}

type Compile = unsafe extern "system" fn(
    *const u8,
    usize,
    PCSTR,
    *const u8,
    *const ID3DInclude,
    PCSTR,
    PCSTR,
    u32,
    u32,
    *mut Option<ID3DBlob>,
    *mut Option<ID3DBlob>,
) -> HRESULT;

/// Makes all of them, several at a time.
fn make() -> Result<Vec<Vec<u8>>, String> {
    // SAFETY: this is how the function is declared in `d3dcompiler.h`.
    let compile = unsafe {
        let all = LoadLibraryW(w!("d3dcompiler_47.dll")).map_err(|e| e.to_string())?;
        let one = GetProcAddress(all, s!("D3DCompile")).ok_or("There is no D3DCompile")?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(one)
    };
    let names: Vec<(&str, &str)> = std::iter::once((CORNER, "vs_5_0"))
        .chain(Shade::NAMES.iter().map(|n| (*n, "ps_5_0")))
        .collect();
    let one = |(name, kind): &(&str, &str)| -> Result<Vec<u8>, String> {
        let [entry, kind] = [name, kind].map(|n| format!("{n}\0"));
        let (mut code, mut why) = (None, None);
        // The highest level of care: `D3DCOMPILE_OPTIMIZATION_LEVEL3`.
        const CARE: u32 = 1 << 15;
        // SAFETY: the texts end with a zero, and everything lives until the
        // call returns.
        let said = unsafe {
            compile(
                TEXT.as_ptr(),
                TEXT.len(),
                PCSTR(c"shade.hlsl".as_ptr().cast()),
                std::ptr::null(),
                std::ptr::null(),
                PCSTR(entry.as_ptr()),
                PCSTR(kind.as_ptr()),
                CARE,
                0,
                &mut code,
                &mut why,
            )
        };
        // SAFETY: a blob is as long as it says.
        let bytes = |b: &ID3DBlob| unsafe {
            std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                .to_vec()
        };
        match (said.is_ok(), code) {
            (true, Some(code)) => Ok(bytes(&code)),
            _ => {
                let why = why.as_ref().map(bytes).unwrap_or_default();
                Err(format!("{name}: {}", String::from_utf8_lossy(&why)))
            }
        }
    };
    std::thread::scope(|s| {
        let some = names.chunks(names.len().div_ceil(8));
        let all: Vec<_> =
            some.map(|some| s.spawn(move || some.iter().map(one).collect::<Vec<_>>())).collect();
        let all = all.into_iter().flat_map(|t| match t.join() {
            Ok(all) => all,
            Err(_) => vec![Err("It fell over".into())],
        });
        all.collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shades_are_those_of_the_text() {
        assert!(
            read(MADE).is_some(),
            "shade.hlsl was changed: cargo test -p bhippi-film --lib -- --ignored makes_the_shades"
        );
    }

    #[test]
    #[ignore = "writes shade.bin"]
    fn makes_the_shades() {
        let all = make().unwrap_or_else(|e| panic!("{e}"));
        let mut out = sum().to_le_bytes().to_vec();
        for one in all {
            out.extend((one.len() as u32).to_le_bytes());
            out.extend(one);
        }
        let to = concat!(env!("CARGO_MANIFEST_DIR"), "/src/draw/card/shade.bin");
        std::fs::write(to, &out).unwrap();
        println!("measured {} programs, {} bytes", Shade::ALL.len() + 1, out.len());
    }
}
