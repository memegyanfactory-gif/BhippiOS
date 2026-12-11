//! How decoded pixels are shown: the channel picker, and for HDR pictures
//! exposure and tone mapping, into 8-bit sRGB with straight alpha.

use super::{Info, Pixels, Surface};

/// Which channels show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    /// Colour with its transparency.
    #[default]
    Rgba,
    /// Colour, transparency ignored.
    Rgb,
    Red,
    Green,
    Blue,
    Alpha,
}

impl Channel {
    pub const ALL: [Channel; 6] =
        [Self::Rgba, Self::Rgb, Self::Red, Self::Green, Self::Blue, Self::Alpha];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rgba => "RGBA",
            Self::Rgb => "RGB",
            Self::Red => "R",
            Self::Green => "G",
            Self::Blue => "B",
            Self::Alpha => "A",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Rgba => "Colour and transparency",
            Self::Rgb => "Colour only (ignore transparency)",
            Self::Red => "Red channel",
            Self::Green => "Green channel",
            Self::Blue => "Blue channel",
            Self::Alpha => "Alpha (transparency) channel",
        }
    }
}

/// How HDR values above 1 are brought into range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToneMap {
    /// Values above 1 clip.
    Clamp,
    /// x / (1 + x).
    Reinhard,
    /// The ACES filmic curve (Narkowicz's fit).
    #[default]
    Filmic,
}

impl ToneMap {
    pub const ALL: [ToneMap; 3] = [Self::Filmic, Self::Reinhard, Self::Clamp];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clamp => "Clip",
            Self::Reinhard => "Reinhard",
            Self::Filmic => "Filmic",
        }
    }

    fn apply(self, x: f32) -> f32 {
        let x = x.max(0.0);
        match self {
            Self::Clamp => x.min(1.0),
            Self::Reinhard => x / (1.0 + x),
            Self::Filmic => {
                let (a, b, c, d, e) = (2.51, 0.03, 2.43, 0.59, 0.14);
                ((x * (a * x + b)) / (x * (c * x + d) + e)).clamp(0.0, 1.0)
            }
        }
    }
}

/// The viewer's display settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub channel: Channel,
    /// Stops of exposure (HDR only): each stop doubles the light.
    pub exposure: f32,
    pub tone: ToneMap,
}

impl Default for Look {
    fn default() -> Self {
        Self { channel: Channel::Rgba, exposure: 0.0, tone: ToneMap::Filmic }
    }
}

impl Look {
    /// The default look for a picture: HDR files are tone-mapped (filmic),
    /// others shown as they are.
    pub fn for_info(info: &Info) -> Self {
        Self { tone: if info.hdr { ToneMap::Filmic } else { ToneMap::Clamp }, ..Self::default() }
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn to_u8(v: f32) -> u8 {
    (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// The surface as 8-bit sRGB RGBA, straight alpha, ready to draw.
pub fn render(surface: &Surface, look: &Look) -> Vec<u8> {
    let n = surface.width as usize * surface.height as usize;
    let mut out = vec![0u8; n * 4];
    // A lookup table for HDR values would not cover the range; 8-bit and
    // 16-bit values only need picking, so they go straight through.
    match &surface.pixels {
        Pixels::Rgba8(p) => {
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(p.as_chunks::<4>().0) {
                pick(o, [i[0], i[1], i[2], i[3]], look.channel);
            }
        }
        Pixels::Rgba16(p) => {
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(p.as_chunks::<4>().0) {
                let v = [i[0], i[1], i[2], i[3]].map(|c| ((u32::from(c) + 128) / 257) as u8);
                pick(o, v, look.channel);
            }
        }
        Pixels::RgbaF32(p) => {
            let gain = 2f32.powf(look.exposure);
            for (o, i) in out.as_chunks_mut::<4>().0.iter_mut().zip(p.as_chunks::<4>().0) {
                let map = |c: f32| {
                    let c = if c.is_finite() { c } else { 0.0 };
                    to_u8(linear_to_srgb(look.tone.apply(c * gain)))
                };
                let a = if i[3].is_finite() { i[3] } else { 1.0 };
                pick(o, [map(i[0]), map(i[1]), map(i[2]), to_u8(a)], look.channel);
            }
        }
    }
    out
}

fn pick(o: &mut [u8], v: [u8; 4], channel: Channel) {
    let grey = |g: u8| [g, g, g, 255];
    let px = match channel {
        Channel::Rgba => v,
        Channel::Rgb => [v[0], v[1], v[2], 255],
        Channel::Red => grey(v[0]),
        Channel::Green => grey(v[1]),
        Channel::Blue => grey(v[2]),
        Channel::Alpha => grey(v[3]),
    };
    o.copy_from_slice(&px);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_and_exposure() {
        let s = Surface::rgba8(1, 1, vec![10, 20, 30, 40]);
        let look = |channel| Look { channel, ..Look::default() };
        assert_eq!(render(&s, &look(Channel::Rgba)), [10, 20, 30, 40]);
        assert_eq!(render(&s, &look(Channel::Rgb)), [10, 20, 30, 255]);
        assert_eq!(render(&s, &look(Channel::Green)), [20, 20, 20, 255]);
        assert_eq!(render(&s, &look(Channel::Alpha)), [40, 40, 40, 255]);
        let hdr =
            Surface { width: 1, height: 1, pixels: Pixels::RgbaF32(vec![0.5, 4.0, 0.0, 1.0]) };
        let clip = Look { tone: ToneMap::Clamp, ..Look::default() };
        let px = render(&hdr, &clip);
        assert_eq!(px[1], 255, "4.0 clips to white");
        assert!((185..=189).contains(&px[0]), "0.5 linear is about 188 in sRGB: {}", px[0]);
        let darker = render(&hdr, &Look { exposure: -3.0, ..clip });
        assert!(darker[1] < 255 && darker[0] < px[0]);
        // Filmic never clips this hard and keeps order.
        let f = render(&hdr, &Look::default());
        assert!(f[1] > f[0] && f[1] < 255);
    }
}
