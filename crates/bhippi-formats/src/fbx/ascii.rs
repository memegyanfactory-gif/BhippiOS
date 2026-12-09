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
                let word = std::str::from_utf8(&b[start..i]).unwrap_or("").to_string();
                if i < b.len() && b[i] == b':' {
                    out.push(Tok::Key(word));
                    i += 1;
                } else if word.is_empty() {
                    i += 1; // a stray ':' or other byte
                } else if let Ok(v) = word.parse::<i64>() {
                    out.push(Tok::Num(v as f64, true));
                } else if let Some(v) = special_float(&word).or_else(|| word.parse::<f64>().ok()) {
                    out.push(Tok::Num(v, false));
                } else {
                    out.push(Tok::Word(word));
                }
            }
        }
    }
    out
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
        let a = n.children.remove(a);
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
