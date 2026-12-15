//! Blender actions: curves over frames, from the old list of an action or
//! the layers, strips and slots of Blender 4.4 and later.

use super::file::Item;

#[derive(Debug, Clone, Copy)]
struct Key {
    before: [f32; 2],
    at: [f32; 2],
    after: [f32; 2],
    interpolation: i64,
}

/// One number of one property over time.
#[derive(Debug, Clone)]
pub struct Curve {
    /// `location`, `pose.bones["Arm"].scale`, `key_blocks["Smile"].value`.
    pub path: String,
    pub index: usize,
    keys: Vec<Key>,
    /// Goes on in the same direction beyond its ends.
    straight_on: bool,
    /// How handles that reach over each other are shortened.
    shrink_both: bool,
    /// It has modifiers or easing this reader does not follow.
    pub simplified: bool,
}

const CONSTANT: i64 = 0;
const LINEAR: i64 = 1;
const BEZIER: i64 = 2;

impl Curve {
    fn read(item: &Item) -> Option<Self> {
        const MUTED: i64 = 1 << 4;
        if item.int("flag") & MUTED != 0 {
            return None;
        }
        let n = usize::try_from(item.int("totvert")).ok()?;
        let mut simplified = !item.list("modifiers").is_empty();
        let mut keys: Vec<Key> = Vec::new();
        if let Some(list) = item.follow("bezt") {
            for k in list.iter().take(n) {
                let v: [f32; 9] = k.f32s("vec")?;
                let interpolation = k.int("ipo");
                simplified |= interpolation > BEZIER;
                let (before, at, after) = ([v[0], v[1]], [v[3], v[4]], [v[6], v[7]]);
                keys.push(Key { before, at, after, interpolation });
            }
        } else if let Some(list) = item.follow("fpt") {
            // Baked samples, a straight line between each two.
            for p in list.iter().take(n) {
                let at: [f32; 2] = p.f32s("vec")?;
                keys.push(Key { before: at, at, after: at, interpolation: LINEAR });
            }
        }
        keys.retain(|k| [k.before, k.at, k.after].as_flattened().iter().all(|v| v.is_finite()));
        keys.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
        (!keys.is_empty()).then(|| Self {
            path: item.text("rna_path"),
            index: usize::try_from(item.int("array_index")).unwrap_or(0),
            keys,
            straight_on: item.int("extend") == 1,
            shrink_both: item.version() < 291,
            simplified,
        })
    }

    /// The frames of its first and last key.
    pub fn range(&self) -> (f32, f32) {
        (self.keys[0].at[0], self.keys[self.keys.len() - 1].at[0])
    }

    pub fn at(&self, frame: f32) -> f32 {
        let k = &self.keys;
        let next = k.partition_point(|k| k.at[0] <= frame);
        if next == 0 || next == k.len() {
            let (end, handle, inner) = if next == 0 {
                (k[0], k[0].before, k.get(1))
            } else {
                (k[next - 1], k[next - 1].after, next.checked_sub(2).and_then(|i| k.get(i)))
            };
            if !self.straight_on || end.interpolation == CONSTANT {
                return end.at[1];
            }
            // On in the direction of the handle, or of the last straight piece.
            let to = match inner {
                Some(inner) if end.interpolation == LINEAR => inner.at,
                _ => handle,
            };
            let run = to[0] - end.at[0];
            let slope = if run == 0.0 { 0.0 } else { (to[1] - end.at[1]) / run };
            return end.at[1] + (frame - end.at[0]) * slope;
        }
        let (a, b) = (k[next - 1], k[next]);
        let span = b.at[0] - a.at[0];
        match a.interpolation {
            CONSTANT => a.at[1],
            BEZIER => bezier(&a, &b, frame, self.shrink_both),
            _ if span > 0.0 => a.at[1] + (b.at[1] - a.at[1]) * (frame - a.at[0]) / span,
            _ => b.at[1],
        }
    }
}

/// The value at `x` of the curve between two keys and their handles.
fn bezier(a: &Key, b: &Key, x: f32, shrink_both: bool) -> f32 {
    let [p0, mut p1, mut p2, p3] = [a.at, a.after, b.before, b.at].map(|p| p.map(f64::from));
    let x = f64::from(x);
    // Handles may not reach past the other key. Before 2.91 they were
    // shortened as soon as they reached past each other.
    let span = p3[0] - p0[0];
    let (first, second) = ((p1[0] - p0[0]).abs(), (p3[0] - p2[0]).abs());
    let limit = |reach: f64| if reach > span { span / reach } else { 1.0 };
    let (k1, k2) = if shrink_both {
        (limit(first + second), limit(first + second))
    } else {
        (limit(first), limit(second))
    };
    for c in 0..2 {
        p1[c] = p0[c] + (p1[c] - p0[c]) * k1;
        p2[c] = p3[c] + (p2[c] - p3[c]) * k2;
    }
    let curve = |c: usize, t: f64| {
        let s = 1.0 - t;
        s * s * s * p0[c] + 3.0 * s * s * t * p1[c] + 3.0 * s * t * t * p2[c] + t * t * t * p3[c]
    };
    // Frames only grow along the curve, so halving finds the place.
    let (mut low, mut high) = (0.0f64, 1.0f64);
    for _ in 0..40 {
        let middle = (low + high) / 2.0;
        if curve(0, middle) < x { low = middle } else { high = middle }
    }
    curve(1, (low + high) / 2.0) as f32
}

/// An action's curves for one slot (files before 4.4 have none).
pub fn curves(action: &Item, slot: i64) -> Vec<Curve> {
    let old = action.list("curves");
    if !old.is_empty() {
        return old.iter().filter_map(Curve::read).collect();
    }
    let data = action.follow_list("strip_keyframe_data_array");
    let mut out = Vec::new();
    // Blender itself allows one layer so far.
    for layer in action.follow_list("layer_array").into_iter().flatten().take(1) {
        for strip in layer.follow_list("strip_array").into_iter().flatten() {
            let index = usize::try_from(strip.int("data_index")).unwrap_or(usize::MAX);
            let Some(Some(keys)) = data.get(index) else { continue };
            for bag in keys.follow_list("channelbag_array").into_iter().flatten() {
                if bag.int("slot_handle") == slot {
                    let list = bag.follow_list("fcurve_array");
                    out.extend(list.iter().flatten().filter_map(Curve::read));
                }
            }
        }
    }
    out
}

/// The slots of an action (one, 0, for the old kind).
pub fn slots(action: &Item) -> Vec<i64> {
    let slots = action.follow_list("slot_array");
    if slots.is_empty() {
        return vec![0];
    }
    slots.iter().flatten().map(|s| s.int("handle")).collect()
}

/// `pose.bones["Arm"].location` in `pose.bones` → (`Arm`, `location`).
pub fn named<'p>(path: &'p str, list: &str) -> Option<(String, &'p str)> {
    let rest = path.strip_prefix(list)?.strip_prefix("[\"")?;
    let mut name = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => name.push(chars.next()?.1),
            '"' => return Some((name, rest[i + 1..].strip_prefix("].")?)),
            c => name.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(keys: [Key; 2], straight_on: bool) -> Curve {
        Curve {
            path: String::new(),
            index: 0,
            keys: keys.into(),
            straight_on,
            shrink_both: false,
            simplified: false,
        }
    }

    #[test]
    fn curves_are_followed_between_and_beyond_their_keys() {
        let key = |x: f32, y: f32| Key {
            before: [x - 3.0, y],
            at: [x, y],
            after: [x + 3.0, y],
            interpolation: BEZIER,
        };
        let ease = [key(0.0, 0.0), key(10.0, 10.0)];
        let c = curve(ease, false);
        assert!((c.at(5.0) - 5.0).abs() < 1e-4);
        assert!(c.at(2.0) < 2.0 && c.at(8.0) > 8.0, "eases in and out");
        assert_eq!((c.at(-5.0), c.at(50.0), c.range()), (0.0, 10.0, (0.0, 10.0)));
        let with = |i| ease.map(|k| Key { interpolation: i, ..k });
        assert_eq!(curve(with(CONSTANT), false).at(9.9), 0.0);
        let line = curve(with(LINEAR), true);
        assert!((line.at(20.0) - 20.0).abs() < 1e-4 && (line.at(-2.0) + 2.0).abs() < 1e-4);
        assert!((line.at(2.0) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn bone_names_in_paths_may_hold_quotes() {
        let path = r#"pose.bones["a\"b].c"].scale"#;
        assert_eq!(named(path, "pose.bones"), Some((r#"a"b].c"#.into(), "scale")));
        assert_eq!(named("location", "pose.bones"), None);
        assert_eq!(named(r#"pose.bones["open"#, "pose.bones"), None);
    }
}
