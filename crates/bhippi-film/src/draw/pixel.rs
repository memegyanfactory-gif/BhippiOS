//! Sums with the four numbers of a pixel, written so that a loop over them
//! does eight pixels at once: a pixel is one number, and its parts are taken
//! two at a time, with room between them.

/// Blue and red of a pixel; moved by eight, green and how much is there.
pub const TWO: u32 = 0x00ff_00ff;
/// A half for each of the two, so that they are rounded.
pub const HALF: u32 = 0x0080_0080;
/// How much is there.
pub const THERE: u32 = 0xff00_0000;

/// `x` of the first pixel and `y` of the second; together at most 256.
#[inline(always)]
pub fn mixed(a: u32, b: u32, x: u32, y: u32) -> u32 {
    let even = (a & TWO) * x + (b & TWO) * y + HALF;
    let odd = (a >> 8 & TWO) * x + (b >> 8 & TWO) * y + HALF;
    even >> 8 & TWO | odd & !TWO
}

/// So many 255ths of both, rounded exactly.
#[inline(always)]
pub fn part(two: u32, of: u32) -> u32 {
    let v = (two & TWO) * of + HALF;
    (v + (v >> 8 & TWO)) >> 8 & TWO
}

/// Two sums that may have become too large: 255 is the most.
#[inline(always)]
pub fn full(two: u32) -> u32 {
    let over = two & 0x0100_0100;
    (two | (over - (over >> 8))) & TWO
}

/// The lowest of the four.
#[inline(always)]
pub fn byte(v: u32) -> f32 {
    (v & 255) as i32 as f32
}

/// Rounded. Only for numbers from 0 to 255.
#[inline(always)]
pub fn whole(v: f32) -> u32 {
    // The last bits of a number this large count ones.
    (v + 8_388_608.0).to_bits() & 255
}

/// Three colours, and how much is there as it was.
#[inline(always)]
pub fn colours(b: f32, g: f32, r: f32, was: u32) -> [u8; 4] {
    (whole(b) | whole(g) << 8 | whole(r) << 16 | was & THERE).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_at_a_time_are_as_exact_as_one() {
        for v in 0..=255u32 {
            for of in 0..=255u32 {
                let want = (f64::from(v * of) / 255.0).round() as u32;
                assert_eq!(part(v | (255 - v) << 16, of) & 0xffff, want, "{v} {of}");
                assert_eq!(part((255 - v) | v << 16, of) >> 16, want, "{v} {of}");
                assert_eq!(full((v + of) | (v << 16)), (v + of).min(255) | (v << 16));
                assert_eq!(full(v | (v + of) << 16), v | (v + of).min(255) << 16);
            }
            assert_eq!(whole(byte(v | 0xabcd_ef00)), v);
            assert_eq!(whole(v as f32 * 0.999 + 0.2), v);
        }
        let (a, b) = (0xff00_80fe, 0x01ff_7f02);
        assert_eq!((mixed(a, b, 256, 0), mixed(a, b, 0, 256)), (a, b));
        for t in 0..=256u32 {
            for at in [0, 8, 16, 24] {
                let (p, q) = (a >> at & 255, b >> at & 255);
                let want = (p * (256 - t) + q * t + 128) >> 8;
                assert_eq!(mixed(a, b, 256 - t, t) >> at & 255, want, "{t} {at}");
            }
        }
    }
}
