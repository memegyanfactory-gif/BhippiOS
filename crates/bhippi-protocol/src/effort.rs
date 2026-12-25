//! How hard a model thinks, as one word: a level ("high"), Ultracode by
//! itself ("ultracode"), or both ("high+ultracode").
//!
//! Ultracode is Claude Code's mode for big work: many agents at once, with
//! any level. A model that has it lists "ultracode" after its levels.

pub const ULTRACODE: &str = "ultracode";

/// The level, if one is chosen, and whether Ultracode is on.
pub fn split_effort(effort: Option<&str>) -> (Option<&str>, bool) {
    match effort {
        None | Some("") => (None, false),
        Some(ULTRACODE) => (None, true),
        Some(e) => match e.strip_suffix("+ultracode") {
            Some(level) => (Some(level), true),
            None => (Some(e), false),
        },
    }
}

/// The word for a level with Ultracode on or off.
pub fn join_effort(level: Option<&str>, ultracode: bool) -> Option<String> {
    match (level, ultracode) {
        (Some(level), true) => Some(format!("{level}+{ULTRACODE}")),
        (None, true) => Some(ULTRACODE.to_owned()),
        (level, false) => level.map(str::to_owned),
    }
}

/// Whether a model with these `levels` can do `effort`.
pub fn effort_offered(levels: &[String], effort: &str) -> bool {
    let has = |word: &str| levels.iter().any(|l| l == word);
    let (level, ultracode) = split_effort(Some(effort));
    level.is_none_or(has) && (!ultracode || has(ULTRACODE)) && !effort.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_and_ultracode_are_one_word() {
        for (level, ultracode, word) in [
            (None, false, None),
            (Some("high"), false, Some("high")),
            (None, true, Some("ultracode")),
            (Some("max"), true, Some("max+ultracode")),
        ] {
            assert_eq!(join_effort(level, ultracode).as_deref(), word);
            assert_eq!(split_effort(word), (level, ultracode));
        }
        let levels = ["low", "high", "ultracode"].map(String::from);
        assert!(["low", "ultracode", "high+ultracode"].iter().all(|e| effort_offered(&levels, e)));
        assert!(!effort_offered(&levels, "max+ultracode"));
        assert!(!effort_offered(&levels[..2], "high+ultracode"));
    }
}
