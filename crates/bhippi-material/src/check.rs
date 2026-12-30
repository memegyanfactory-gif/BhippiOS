//! What a material has to keep to: that all it names is there, that every
//! number lies where it may, and that nothing in it could give back more
//! light than it gets.

use crate::library::{Library, near, or};
use crate::material::{LAYER, LAYERS, Layer, Material, Rough, Word, range};
use crate::measured::metals;

/// Rounding does not make a number wrong.
const NEAR: f64 = 1e-9;

fn outside(what: &str, x: f64, low: f64, high: f64) -> Option<String> {
    let good = x.is_finite() && x >= low - NEAR && x <= high + NEAR;
    (!good).then(|| format!("{what} is {x}, and it goes from {low} to {high}"))
}

/// Everything that is wrong with a layer.
pub fn layer(library: &Library, l: &Layer) -> Vec<String> {
    let s = match library.surface(&l.surface) {
        Ok(s) => s,
        Err(e) => return vec![e],
    };
    let mut out = Vec::new();
    for (key, x) in &l.set {
        match s.sets.iter().find(|q| q.key == *key) {
            Some(q) => {
                out.extend(outside(key, *x, q.low, q.high).map(|e| format!("{e} ({})", q.about)))
            }
            None => {
                let like = near(key, s.sets.iter().map(|q| q.key.as_str()));
                out.push(format!("it has no setting {key}{}", or(&like)));
            }
        }
    }
    for (key, c) in &l.colors {
        if !s.colors.iter().any(|q| q.key == *key) {
            let like = near(key, s.colors.iter().map(|q| q.key.as_str()));
            out.push(format!("it has no colour {key}{}", or(&like)));
        }
        out.extend(c.wrong().map(|e| format!("{key}: {e}")));
    }
    if let Some(m) = &l.metal {
        if !metals().contains_key(m) {
            let like = near(m, metals().keys().map(String::as_str));
            out.push(format!("{m} is no measured metal{}", or(&like)));
        } else if !s.colors.iter().any(|q| q.key == "main") {
            out.push("it has no colour main that a metal could give".into());
        }
    }
    let rough = l.rough.map(|r| match r {
        Rough::Add(x) => x,
        Rough::Both([x, times]) => {
            out.extend(outside("rough times", times, 0.0, 4.0));
            x
        }
    });
    let own: [(&str, Option<f64>); 7] = [
        ("size", l.size),
        ("deep", l.deep),
        ("turn", l.turn),
        ("rough", rough),
        ("bump", l.bump),
        ("vary", l.vary),
        ("shade", l.shade),
    ];
    let word = |key: &str| LAYER.iter().find(|w: &&Word| w.key == key).and_then(range);
    for (key, x) in own {
        if let (Some(x), Some(r)) = (x, word(key)) {
            out.extend(outside(key, x, *r.start(), *r.end()));
        }
    }
    out.extend(l.tint.as_ref().and_then(|t| t.wrong()).map(|e| format!("tint: {e}")));
    for (of, wrong) in
        [("mask", l.mask.wrong()), ("blend", l.blend.wrong()), ("look", l.look.wrong())]
    {
        out.extend(wrong.into_iter().map(|e| format!("{of}: {e}")));
    }
    out
}

/// Everything that is wrong with a material; nothing: it is good.
pub fn check(library: &Library, m: &Material) -> Vec<String> {
    let mut out = Vec::new();
    if m.name.trim().is_empty() || m.about.trim().is_empty() || m.kind.is_empty() {
        out.push("it needs a name, a kind and what it is about".into());
    }
    if format!("{} {}", m.name, m.about).to_lowercase().contains("bhippi") {
        out.push("no name of ours in a material".into());
    }
    let shown = m.layers.iter().filter(|l| !l.off).count();
    if shown == 0 {
        out.push("none of its layers is on".into());
    }
    if shown > LAYERS {
        out.push(format!("it has {shown} layers, and more than {LAYERS} are not shown"));
    }
    for (l, name) in m.layers.iter().zip(m.names()) {
        out.extend(layer(library, l).into_iter().map(|e| format!("{name}: {e}")));
    }
    out
}
