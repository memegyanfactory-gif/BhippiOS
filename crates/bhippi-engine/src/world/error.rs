//! The engine's error shape (engine plan §6.2): every tool and file error
//! says what is wrong, where, what was probably meant and how to fix it.

use serde::{Deserialize, Serialize};

/// An error an agent (or a person) can act on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineError {
    /// A stable machine name, such as `unknown_component`.
    pub code: String,
    /// Where: a file and JSON pointer, or an entity.
    #[serde(rename = "where")]
    pub location: String,
    pub message: String,
    /// Close names the caller may have meant (empty when none is close).
    #[serde(default)]
    pub did_you_mean: Vec<String>,
    /// One sentence saying how to fix it.
    pub fix: String,
}

impl EngineError {
    pub fn new(code: &str, location: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            location: location.into(),
            message: message.into(),
            did_you_mean: Vec::new(),
            fix: String::new(),
        }
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    pub fn suggest(mut self, names: Vec<String>) -> Self {
        self.did_you_mean = names;
        self
    }

    /// The §6.2 JSON: `{ "ok": false, "error": { … } }`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "ok": false, "error": self })
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}): {}", self.code, self.location, self.message)?;
        if !self.did_you_mean.is_empty() {
            write!(f, " Did you mean {}?", self.did_you_mean.join(", "))?;
        }
        if !self.fix.is_empty() {
            write!(f, " {}", self.fix)?;
        }
        Ok(())
    }
}

impl std::error::Error for EngineError {}

/// Edit distance between two names (insert, delete, replace and swap of
/// neighbours each cost 1), compared without case.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m]
}

/// The known names close to `name`, closest first: within a third of its
/// length (at least 1, at most 3 edits).
pub fn did_you_mean<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let limit = (name.chars().count() / 3).clamp(1, 3);
    let mut close: Vec<(usize, &str)> =
        known.into_iter().map(|k| (distance(name, k), k)).filter(|(d, _)| *d <= limit).collect();
    close.sort();
    close.into_iter().take(3).map(|(_, k)| k.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_names_are_suggested() {
        assert_eq!(distance("rigidbdy", "rigidbody"), 1);
        assert_eq!(distance("tranfsorm", "transform"), 1);
        let known = ["rigidbody", "transform", "name", "collider"];
        assert_eq!(did_you_mean("rigidbdy", known), vec!["rigidbody"]);
        assert_eq!(did_you_mean("Transfrom", known), vec!["transform"]);
        assert!(did_you_mean("audio", known).is_empty());
    }

    #[test]
    fn errors_have_the_agreed_json_shape() {
        let e = EngineError::new(
            "unknown_component",
            "scenes/a.scene.json:/entities/0",
            "No component named 'x'.",
        )
        .suggest(vec!["y".into()])
        .fix("Rename the key to 'y'.");
        let j = e.to_json();
        assert_eq!(j["ok"], false);
        assert_eq!(j["error"]["code"], "unknown_component");
        assert_eq!(j["error"]["where"], "scenes/a.scene.json:/entities/0");
        assert_eq!(j["error"]["did_you_mean"][0], "y");
        assert_eq!(j["error"]["fix"], "Rename the key to 'y'.");
    }
}
