//! Our own letters, as strokes: for tyres, plates, badges and liveries.

/// Each letter on a field 4 wide and 6 high: strokes of points, `x y` pairs
/// of digits; a space starts a new stroke.
fn strokes(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        'A' => "000416364440 0343",
        'B' => "00063645443303 3342413000",
        'C' => "4536160504020110304142",
        'D' => "00062644422000",
        'E' => "46060040 0333",
        'F' => "460600 0333",
        'G' => "453616050402011030414323",
        'H' => "0006 4640 0343",
        'I' => "2620",
        'J' => "4641301001",
        'K' => "0006 460340",
        'L' => "060040",
        'M' => "0006234640",
        'N' => "00064046",
        'O' => "100105163645413010",
        'P' => "00063645443303",
        'Q' => "100105163645413010 2240",
        'R' => "00063645443303 2340",
        'S' => "4536160504133342413010 1001",
        'T' => "0646 2620",
        'U' => "060110304146",
        'V' => "062046",
        'W' => "0610233046",
        'X' => "0046 0640",
        'Y' => "062346 2320",
        'Z' => "06460040",
        '0' => "100105163645413010 1135",
        '1' => "052620 1030",
        '2' => "05163645440040",
        '3' => "05163645443342413010 1001 1333",
        '4' => "30360242",
        '5' => "460603334241301001",
        '6' => "3614020110304142331302",
        '7' => "064610",
        '8' => "13040516364544331302011030414233",
        '9' => "10324445361605041343",
        '-' => "1333",
        '/' => "0046",
        '.' => "2021",
        '+' => "1333 2422",
        '&' => "4014051626251102011030 3042",
        _ => "",
    }
}

/// How far on the next letter starts, in heights.
fn width(c: char) -> f64 {
    match c.to_ascii_uppercase() {
        ' ' => 0.45,
        'I' | '.' => 0.48,
        '1' => 0.70,
        'M' | 'W' => 1.04,
        _ => 0.93,
    }
}

/// A line of text as strokes, one high, starting at x = 0. `lean` slants it.
pub(crate) fn lines(text: &str, lean: f64) -> (Vec<Vec<[f64; 2]>>, f64) {
    let mut out = Vec::new();
    let mut x = 0.0;
    for c in text.chars() {
        let s = strokes(c);
        // Narrow letters stand in the middle of their place.
        let shift = if c.eq_ignore_ascii_case(&'i') || c == '.' { -0.21 } else { 0.0 };
        let wide = if matches!(c.to_ascii_uppercase(), 'M' | 'W') { 0.78 } else { 0.66 };
        for part in s.split(' ').filter(|p| !p.is_empty()) {
            let d: Vec<f64> = part.bytes().map(|b| f64::from(b - b'0')).collect();
            let line: Vec<[f64; 2]> = d
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| [x + shift + p[0] / 4.0 * wide + p[1] / 6.0 * lean, p[1] / 6.0])
                .collect();
            out.push(line);
        }
        x += width(c);
    }
    (out, (x - 0.27).max(0.0))
}

/// The strokes as ribbons of quads, `w` wide (in heights), with mitred bends.
pub(crate) fn ribbons(text: &str, w: f64, lean: f64) -> (Vec<Vec<[[f64; 2]; 2]>>, f64) {
    let (lines, long) = lines(text, lean);
    let ribbons = lines
        .iter()
        .map(|l| {
            let n = l.len();
            let closed = n > 2 && l[0] == l[n - 1];
            (0..n)
                .map(|i| {
                    let dir = |a: [f64; 2], b: [f64; 2]| {
                        let d = [b[0] - a[0], b[1] - a[1]];
                        let s = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
                        [d[0] / s, d[1] / s]
                    };
                    let before = if i > 0 {
                        Some(dir(l[i - 1], l[i]))
                    } else if closed {
                        Some(dir(l[n - 2], l[n - 1]))
                    } else {
                        None
                    };
                    let after = if i + 1 < n {
                        Some(dir(l[i], l[i + 1]))
                    } else if closed {
                        Some(dir(l[0], l[1]))
                    } else {
                        None
                    };
                    let a = before.or(after).unwrap_or([1.0, 0.0]);
                    let b = after.or(before).unwrap_or([1.0, 0.0]);
                    let m = [a[0] + b[0], a[1] + b[1]];
                    let s = (m[0] * m[0] + m[1] * m[1]).sqrt();
                    // A turn back on itself has no mitre.
                    let (t, k) =
                        if s < 0.5 { (b, 1.0) } else { ([m[0] / s, m[1] / s], (2.0 / s).min(1.6)) };
                    let o = [-t[1] * w / 2.0 * k, t[0] * w / 2.0 * k];
                    let p = l[i];
                    [[p[0] + o[0], p[1] + o[1]], [p[0] - o[0], p[1] - o[1]]]
                })
                .collect()
        })
        .collect();
    (ribbons, long)
}

/// How far a point is from the text's strokes, in heights.
pub(crate) fn away(lines: &[Vec<[f64; 2]>], q: [f64; 2]) -> f64 {
    let mut near = f64::MAX;
    for l in lines {
        for s in l.windows(2) {
            let (a, b) = (s[0], s[1]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l = ab[0] * ab[0] + ab[1] * ab[1];
            let t =
                (((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / l.max(1e-12)).clamp(0.0, 1.0);
            let d = (a[0] + ab[0] * t - q[0]).powi(2) + (a[1] + ab[1] * t - q[1]).powi(2);
            near = near.min(d);
        }
    }
    near.sqrt()
}
