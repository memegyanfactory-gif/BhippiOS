//! ASCII FBX: lines of `Name: value, value, ... {` with children up to `}`.
//! `;` starts a comment. A value list continues across a line break after a
//! comma. FBX 7 writes arrays as `Name: *N { a: v,v,v }`; those become one
//! array value, like the binary form.

use super::node::{Node, Value};

const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Key(String),
    Str(String),
    Num(f64, bool), // value, written as an integer
    Word(String),
    Star(usize),
    /// An FBX 7 array's contents (*N { a: ... }), read in one go.
    Array(Value),
    Comma,
    Open,
    Close,
    Newline,
}

fn tokenize(text: &str) -> Vec<Tok> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                out.push(Tok::Newline);
                i += 1;
            }
            b' ' | b'\t' | b'\r' => i += 1,
            b';' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'{' => {
                out.push(Tok::Open);
                i += 1;
            }
            b'}' => {
                out.push(Tok::Close);
                i += 1;
            }
            b'"' => {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                out.push(Tok::Str(String::from_utf8_lossy(&b[start..i.min(b.len())]).into_owned()));
                i += 1;
            }
            b'*' => {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                out.push(Tok::Star(
                    std::str::from_utf8(&b[start..i])
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                ));
            }
            _ => {
                let start = i;
                while i < b.len()
                    && !matches!(
                        b[i],
                        b' ' | b'\t' | b'\r' | b'\n' | b',' | b'{' | b'}' | b':' | b'"' | b';'
                    )
                {
                    i += 1;
                }
                let word = std::str::from_utf8(&b[start..i]).unwrap_or("");
                if i < b.len() && b[i] == b':' {
                    i += 1;
                    // `a:` right after `*N {`: the array's numbers, fast.
                    // (Line breaks may sit between the `{` and the `a:`.)
                    let mut n = out.len();
                    while n > 0 && out[n - 1] == Tok::Newline {
                        n -= 1;
                    }
                    if word == "a"
                        && n >= 2
                        && matches!(out[n - 2], Tok::Star(_))
                        && out[n - 1] == Tok::Open
                    {
                        out.push(Tok::Key("a".into()));
                        let (value, end) = array(b, i);
                        out.push(Tok::Array(value));
                        i = end;
                        continue;
                    }
                    out.push(Tok::Key(word.to_string()));
                } else if word.is_empty() {
                    i += 1; // a stray ':' or other byte
                } else if let Ok(v) = word.parse::<i64>() {
                    out.push(Tok::Num(v as f64, true));
                } else if let Some(v) = special_float(word).or_else(|| word.parse::<f64>().ok()) {
                    out.push(Tok::Num(v, false));
                } else {
                    out.push(Tok::Word(word.to_string()));
                }
            }
        }
    }
    out
}

/// Arrays longer than this (bytes of text) are read on several threads.
const PARALLEL_ARRAY: usize = 4 << 20;

/// Reads an array's numbers from `at` up to its closing `}` (left for the
/// tokenizer): integers while every number is one, else floats. A big array
/// without comments is split at separators and its parts read in parallel;
/// the parts join in order, as floats when any part has one (the same
/// result as reading it in one go).
fn array(b: &[u8], at: usize) -> (Value, usize) {
    let end = b[at..].iter().position(|&c| c == b'}').map_or(b.len(), |p| at + p);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if end - at < PARALLEL_ARRAY || threads < 2 || b[at..end].contains(&b';') {
        return array_part(b, at);
    }
    // Split points just after a separator, so no number is cut.
    let mut cuts = vec![at];
    for k in 1..threads {
        let mut c = at + (end - at) * k / threads;
        while c < end && !matches!(b[c], b',' | b' ' | b'\t' | b'\r' | b'\n') {
            c += 1;
        }
        if c > *cuts.last().unwrap_or(&at) {
            cuts.push(c);
        }
    }
    cuts.push(end);
    let parts: Vec<Value> = std::thread::scope(|s| {
        let handles: Vec<_> = cuts
            .windows(2)
            .map(|w| {
                let part = &b[..w[1]];
                let start = w[0];
                s.spawn(move || array_part(part, start).0)
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(Value::Ints(Vec::new()))).collect()
    });
    let floats = parts.iter().any(|p| matches!(p, Value::Floats(_)));
    // The joined list's size up front (growing it costs more than the parse).
    let total: usize = parts
        .iter()
        .map(|p| match p {
            Value::Floats(f) => f.len(),
            Value::Ints(i) => i.len(),
            _ => 0,
        })
        .sum();
    let value = if floats {
        let mut out = Vec::with_capacity(total);
        for p in parts {
            match p {
                Value::Floats(f) => out.extend(f),
                Value::Ints(i) => out.extend(i.into_iter().map(|v| v as f64)),
                _ => {}
            }
        }
        Value::Floats(out)
    } else {
        let mut out = Vec::with_capacity(total);
        for p in parts {
            if let Value::Ints(i) = p {
                out.extend(i);
            }
        }
        Value::Ints(out)
    };
    (value, end)
}

/// [`array`] on one thread, from `at` to the closing `}` or the slice's end.
fn array_part(b: &[u8], mut at: usize) -> (Value, usize) {
    let mut ints: Vec<i64> = Vec::new();
    let mut floats: Option<Vec<f64>> = None;
    while at < b.len() {
        match b[at] {
            b'}' => break,
            b' ' | b'\t' | b'\r' | b'\n' | b',' => at += 1,
            b';' => {
                while at < b.len() && b[at] != b'\n' {
                    at += 1;
                }
            }
            _ => {
                let start = at;
                while at < b.len()
                    && !matches!(b[at], b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b';')
                {
                    at += 1;
                }
                let word = std::str::from_utf8(&b[start..at]).unwrap_or("");
                let int = fast_int(word).or_else(|| word.parse::<i64>().ok());
                match (&mut floats, int) {
                    (None, Some(v)) => ints.push(v),
                    (Some(f), Some(v)) => f.push(v as f64),
                    (slot, None) => {
                        let v = fast_float(word)
                            .or_else(|| word.parse::<f64>().ok())
                            .or_else(|| special_float(word))
                            .unwrap_or(f64::NAN);
                        let f =
                            slot.get_or_insert_with(|| ints.iter().map(|&i| i as f64).collect());
                        f.push(v);
                    }
                }
            }
        }
    }
    let value = match floats {
        Some(f) => Value::Floats(f),
        None => Value::Ints(ints),
    };
    (value, at)
}

/// A plain integer (optional sign, up to 18 digits) without the standard
/// parser's overhead; `None` for anything else.
fn fast_int(w: &str) -> Option<i64> {
    let b = w.as_bytes();
    let (neg, digits) = match b.first()? {
        b'-' => (true, &b[1..]),
        b'+' => (false, &b[1..]),
        _ => (false, b),
    };
    if digits.is_empty() || digits.len() > 18 {
        return None;
    }
    let mut v: i64 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        v = v * 10 + i64::from(d - b'0');
    }
    Some(if neg { -v } else { v })
}

/// A decimal like `-12.3456e-3` read exactly when its digits fit in 2^53
/// and its power of ten in 10^22: then one correctly rounded division or
/// multiplication of two exact numbers gives the same value as the
/// standard parser. `None`: use the standard parser.
fn fast_float(w: &str) -> Option<f64> {
    const POW10: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    let b = w.as_bytes();
    let (neg, mut i) = match b.first()? {
        b'-' => (true, 1),
        b'+' => (false, 1),
        _ => (false, 0),
    };
    let (mut mant, mut digits, mut exp, mut seen) = (0u64, 0u32, 0i32, false);
    while i < b.len() && b[i].is_ascii_digit() {
        mant = mant * 10 + u64::from(b[i] - b'0');
        digits += 1;
        seen = true;
        i += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            mant = mant * 10 + u64::from(b[i] - b'0');
            digits += 1;
            exp -= 1;
            seen = true;
            i += 1;
        }
    }
    if !seen || digits > 15 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let (eneg, start) = match b.get(i) {
            Some(b'-') => (true, i + 1),
            Some(b'+') => (false, i + 1),
            _ => (false, i),
        };
        let mut e: i32 = 0;
        i = start;
        while i < b.len() && b[i].is_ascii_digit() && e < 10_000 {
            e = e * 10 + i32::from(b[i] - b'0');
            i += 1;
        }
        if i == start {
            return None;
        }
        exp += if eneg { -e } else { e };
    }
    if i != b.len() || mant >= 1 << 53 {
        return None;
    }
    let m = mant as f64;
    let v = match exp {
        0 => m,
        e @ 1..=22 => m * POW10[e as usize],
        e @ -22..=-1 => m / POW10[(-e) as usize],
        _ => return None,
    };
    Some(if neg { -v } else { v })
}

/// Infinity and not-a-number as writers spell them: `inf`, `Infinity`,
/// `+INFINITY`, `1.#INF`, `-1.#IND`, `nan`, `1.#QNAN` (any case).
/// Anything else that starts like a number but does not parse (`nan(`,
/// `0.#INF`, `infty`) still takes its place in the list, as NaN, so arrays
/// keep their length.
fn special_float(word: &str) -> Option<f64> {
    let lower = word.to_ascii_lowercase();
    let (sign, rest) = match lower.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, lower.strip_prefix('+').unwrap_or(&lower)),
    };
    let rest = rest.split_once('#').map_or(rest, |(_, after)| after);
    if rest.starts_with("inf") {
        return Some(sign * f64::INFINITY);
    }
    if ["nan", "snan", "qnan", "ind"].iter().any(|p| rest.starts_with(p)) {
        return Some(f64::NAN);
    }
    let numeric_start =
        word.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'));
    (numeric_start && word.parse::<f64>().is_err()).then_some(f64::NAN)
}

pub fn parse(text: &str) -> Result<Node, String> {
    let toks = tokenize(text);
    let mut pos = 0;
    let mut root = Node::default();
    while pos < toks.len() {
        match &toks[pos] {
            Tok::Key(_) => root.children.push(node(&toks, &mut pos, 0)?),
            _ => pos += 1,
        }
    }
    if root.children.is_empty() {
        return Err("no FBX nodes found".into());
    }
    Ok(root)
}

fn node(toks: &[Tok], pos: &mut usize, depth: usize) -> Result<Node, String> {
    if depth > MAX_DEPTH {
        return Err("nodes nested too deeply".into());
    }
    let Tok::Key(name) = &toks[*pos] else { return Err("expected a node name".into()) };
    *pos += 1;
    let mut n = Node { name: name.clone(), ..Default::default() };
    let mut array = false;
    // Values up to a newline that does not follow a comma, or a brace.
    let mut after_comma = false;
    while *pos < toks.len() {
        match &toks[*pos] {
            Tok::Newline => {
                *pos += 1;
                // A list may also continue on a line that starts with a comma
                // (FBX 6 writers wrap long arrays that way).
                let mut ahead = *pos;
                while toks.get(ahead) == Some(&Tok::Newline) {
                    ahead += 1;
                }
                if toks.get(ahead) == Some(&Tok::Comma) {
                    *pos = ahead;
                    continue;
                }
                // After a comma the list goes on (comment lines in between
                // leave only line breaks).
                if after_comma {
                    continue;
                }
                if !n.values.is_empty() {
                    break;
                }
                // `Name:` alone on a line: its children may follow on the next
                // line's `{`, or (array contents `a:`) its values.
                match toks.get(ahead) {
                    Some(Tok::Open) => {
                        *pos = ahead;
                        continue;
                    }
                    Some(Tok::Num(..)) if !array => {
                        *pos = ahead;
                        continue;
                    }
                    _ => {}
                }
                if !array {
                    break;
                }
                continue;
            }
            Tok::Comma => {
                after_comma = true;
                *pos += 1;
                continue;
            }
            Tok::Str(s) => {
                n.values.push(Value::String(s.clone()));
                *pos += 1;
            }
            Tok::Num(v, int) => {
                n.values.push(if *int { Value::Int(*v as i64) } else { Value::Float(*v) });
                *pos += 1;
            }
            Tok::Array(v) => {
                n.values.push(v.clone());
                *pos += 1;
            }
            Tok::Word(w) => {
                n.values.push(match w.as_str() {
                    "T" | "Y" => Value::Bool(true),
                    "F" | "N" => Value::Bool(false),
                    _ => Value::String(w.clone()),
                });
                *pos += 1;
            }
            Tok::Star(_) => {
                array = true;
                *pos += 1;
            }
            Tok::Open => {
                *pos += 1;
                while *pos < toks.len() && toks[*pos] != Tok::Close {
                    match &toks[*pos] {
                        Tok::Key(_) => n.children.push(node(toks, pos, depth + 1)?),
                        _ => *pos += 1,
                    }
                }
                *pos += 1; // the '}'
                break;
            }
            Tok::Close | Tok::Key(_) => break,
        }
        after_comma = false;
    }
    if array && let Some(a) = n.children.iter().position(|c| c.name == "a") {
        let mut a = n.children.remove(a);
        // Read in one go by the tokenizer: already an array value.
        if a.values.len() == 1 && matches!(a.values[0], Value::Ints(_) | Value::Floats(_)) {
            n.values = vec![a.values.remove(0)];
            return Ok(n);
        }
        let all_int = a.values.iter().all(|v| matches!(v, Value::Int(_)));
        n.values = vec![if all_int {
            Value::Ints(a.values.iter().filter_map(Value::as_i64).collect())
        } else {
            Value::Floats(a.values.iter().filter_map(Value::as_f64).collect())
        }];
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A big array read in parallel equals the same array read on one
    /// thread: all integers, and integers with one float far in.
    #[test]
    fn parallel_arrays_equal_one_thread() {
        let ints: Vec<String> =
            (0..1_500_000i64).map(|i| (i * 7919 % 100_003 - 50_000).to_string()).collect();
        let mut text = ints.join(",");
        let len = text.len();
        assert!(len > PARALLEL_ARRAY);
        text.push_str("}\n");
        let b = text.as_bytes();
        let (whole, end) = array(b, 0);
        assert_eq!(end, len);
        assert_eq!(whole, array_part(b, 0).0);
        assert!(matches!(&whole, Value::Ints(v) if v.len() == 1_500_000));
        // One float near the end turns the whole array into floats.
        let mut mixed = ints.clone();
        mixed[1_400_000] = "0.25".into();
        let text = mixed.join(",") + "}";
        let (whole, _) = array(text.as_bytes(), 0);
        assert_eq!(whole, array_part(text.as_bytes(), 0).0);
        match whole {
            Value::Floats(f) => {
                assert_eq!(f.len(), 1_500_000);
                assert_eq!(f[1_400_000], 0.25);
                assert_eq!(f[3], ints[3].parse::<f64>().unwrap());
            }
            other => panic!("expected floats, got {other:?}"),
        }
    }

    #[test]
    fn fast_numbers_equal_the_standard_parser() {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let digits = (x % 1_000_000_000_000) as i64 - 500_000_000_000;
            let scale = (x >> 40) % 16;
            let s = format!("{}e-{scale}", digits);
            let d = format!("{:.*}", (x >> 50) as usize % 9, digits as f64 / 1e6);
            for w in [s.as_str(), d.as_str()] {
                if let Some(v) = fast_float(w) {
                    assert_eq!(v.to_bits(), w.parse::<f64>().unwrap().to_bits(), "{w}");
                }
            }
            let i = format!("{digits}");
            assert_eq!(fast_int(&i), Some(digits));
        }
        assert_eq!(fast_float("1.5"), Some(1.5));
        assert_eq!(fast_float("-0.25e1"), Some(-2.5));
        assert_eq!(fast_float("1e"), None);
        assert_eq!(fast_float("abc"), None);
    }

    #[test]
    fn parses_nodes_values_arrays_and_continuations() {
        let text = "; comment\nFBXHeaderExtension:  {\n\tFBXVersion: 7300\n}\n\
                    Objects:  {\n\tGeometry: 123, \"Geometry::Cube\", \"Mesh\" {\n\t\t\
                    Vertices: *6 {\n\t\t\ta: 0,0,0,\n1,1,1\n\t\t}\n\t\tFlag: T\n\t}\n}\n";
        let root = parse(text).unwrap();
        assert_eq!(root.children[0].child_ints("FBXVersion"), vec![7300]);
        let geo = root.children[1].child("Geometry").unwrap();
        assert_eq!(geo.values[0], Value::Int(123));
        assert_eq!(geo.values[1], Value::String("Geometry::Cube".into()));
        assert_eq!(geo.child_floats("Vertices"), vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(geo.child_value("Flag"), Some(&Value::Bool(true)));
    }

    #[test]
    fn old_style_lists_span_lines() {
        let root = parse("Model: \"Model::A\", \"Mesh\" {\n Vertices: 1,2,3,\n4,5,6\n PolygonVertexIndex: 0,1,-3\n}\n").unwrap();
        let m = &root.children[0];
        assert_eq!(m.child_floats("Vertices").len(), 6);
        assert_eq!(m.child_ints("PolygonVertexIndex"), vec![0, 1, -3]);
    }
}
