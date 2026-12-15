//! G3.6 / C11: text as a solid. The font is the engine's own (Inter Regular,
//! SIL OFL 1.1).

use bhippi_geom::Mesh;
use bhippi_geom::check::{Budget, check};
use bhippi_geom::text::{Font, TextStyle, text_mesh};

const INTER: &[u8] = include_bytes!("../../bhippi-engine/assets/fonts/Inter-Regular.ttf");

fn solid(text: &str, style: &TextStyle) -> Mesh {
    let m = text_mesh(&Font::parse(INTER).unwrap(), text, style).unwrap();
    assert!(m.validate().is_empty(), "{text}: {:?}", m.validate());
    assert!(m.is_closed(), "{text}");
    assert!(m.volume() > 0.0, "{text}");
    m
}

fn bounds(m: &Mesh) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in m.vertices() {
        let p = m.position(v).unwrap();
        for k in 0..3 {
            lo[k] = lo[k].min(f64::from(p[k]));
            hi[k] = hi[k].max(f64::from(p[k]));
        }
    }
    (lo, hi)
}

#[test]
fn a_capital_i_is_a_box() {
    let m = solid("I", &TextStyle { size: 2.0, depth: 0.5, curve_steps: 4 });
    assert_eq!((m.vertex_count(), m.face_count(), m.euler()), (8, 12, 2));
    let (lo, hi) = bounds(&m);
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    assert!((m.volume() - size[0] * size[1] * size[2]).abs() < 1e-6);
    // On the baseline, 0.5 thick, capitals about 0.7 of the em.
    assert!(lo[1].abs() < 1e-6 && lo[2] == 0.0 && (hi[2] - 0.5).abs() < 1e-6, "{lo:?} {hi:?}");
    assert!((1.3..1.6).contains(&size[1]), "{size:?}");
}

#[test]
fn letters_keep_their_holes_and_parts() {
    let style = TextStyle::default();
    // (text, parts, Euler characteristic: 2 per part, less 2 per hole).
    for (text, shells, euler) in [
        ("L", 1, 2),
        ("O", 1, 0),
        ("B", 1, -2),
        ("i", 2, 4),
        ("8", 1, -2),
        ("HO", 2, 2),
        ("é", 2, 2),
    ] {
        let m = solid(text, &style);
        assert_eq!((m.shell_count(), m.euler()), (shells, euler), "{text}");
    }
    // The hole is a hole: an O fills much less than its box.
    let o = solid("O", &style);
    let (lo, hi) = bounds(&o);
    let fill = o.volume() / ((hi[0] - lo[0]) * (hi[1] - lo[1]) * style.depth);
    assert!((0.2..0.5).contains(&fill), "{fill}");
}

#[test]
fn words_and_lines_are_set_apart_and_pass_the_checks() {
    let style = TextStyle { size: 1.0, depth: 0.2, curve_steps: 3 };
    let m = solid("Bhippi OS", &style);
    assert_eq!(m.shell_count(), 8 + 2, "8 letters, 2 of them with a dot");
    let found = check(&m, &Budget::default());
    assert!(found.is_empty(), "{:?}", &found[..found.len().min(3)]);
    // A second line sits below the first, starting at the same place.
    let two = solid("I\nI", &style);
    let (lo, hi) = bounds(&two);
    let (lo1, hi1) = bounds(&solid("I", &style));
    assert_eq!((lo[0], hi[0]), (lo1[0], hi1[0]));
    assert!(lo[1] < -1.0 && (hi[1] - hi1[1]).abs() < 1e-6);
    assert!((two.volume() - 2.0 * solid("I", &style).volume()).abs() < 1e-6);
    // The same text gives the same bytes.
    assert_eq!(m.to_text(), solid("Bhippi OS", &style).to_text());
}

#[test]
fn what_cannot_be_made_is_refused_by_name() {
    let font = Font::parse(INTER).unwrap();
    let code = |t: &str, s: &TextStyle| text_mesh(&font, t, s).unwrap_err().code;
    let style = TextStyle::default();
    assert_eq!(code("  \n ", &style), "nothing_to_draw");
    assert_eq!(code("a\u{F8FF0}", &style), "missing_letter");
    assert_eq!(code("a", &TextStyle { depth: 0.0, ..style }), "bad_value");
    assert_eq!(code("a", &TextStyle { curve_steps: 0, ..style }), "bad_value");
    assert_eq!(Font::parse(b"OTTO....").err().unwrap().code, "font_not_supported");
    assert_eq!(Font::parse(b"hello").err().unwrap().code, "bad_font");
}

/// A cut-off or damaged font is refused or gives some mesh; it never panics.
#[test]
fn damaged_fonts_never_panic() {
    let style = TextStyle { curve_steps: 2, ..TextStyle::default() };
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % n
    };
    let (mut refused, mut made) = (0, 0);
    for case in 0..400 {
        let mut data = INTER.to_vec();
        if case % 4 == 0 {
            data.truncate(next(INTER.len()));
        } else {
            // Half the time in the tables' headers, where it hurts most.
            let span = if case % 2 == 0 { 400 } else { data.len() };
            for _ in 0..1 + next(if span == 400 { 3 } else { 4000 }) {
                let at = next(span);
                data[at] ^= 1 << next(8);
            }
        }
        match Font::parse(&data).and_then(|f| text_mesh(&f, "Bé8", &style)) {
            Ok(m) => {
                assert!(m.validate().is_empty());
                made += 1;
            }
            Err(_) => refused += 1,
        }
    }
    println!("{refused} refused, {made} made");
    assert!(refused > 50 && made > 20, "{refused} refused, {made} made");
}
