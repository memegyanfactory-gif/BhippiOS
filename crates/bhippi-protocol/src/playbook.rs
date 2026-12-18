//! Per-agent playbooks (harness plan H5.1): standing text for one agent
//! family, added after the guidance every agent gets. One interface for every
//! agent; the files in `playbooks/` start identical (empty) and change only
//! when HarnessBench proves a change helps that agent (H5.2).

/// The agent families with a playbook of their own; others use `other`.
pub const PLAYBOOK_AGENTS: [&str; 4] = ["claude", "codex", "gemini", "other"];

fn raw(agent_id: &str) -> &'static str {
    match agent_id {
        "claude" => include_str!("../playbooks/claude.md"),
        "codex" => include_str!("../playbooks/codex.md"),
        "gemini" => include_str!("../playbooks/gemini.md"),
        _ => include_str!("../playbooks/other.md"),
    }
}

/// The agent's playbook with `<!-- -->` comments removed and trimmed; empty
/// when it says nothing.
pub fn playbook(agent_id: &str) -> String {
    strip_comments(raw(agent_id))
}

/// Removes HTML comments and trims.
pub fn strip_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_a_playbook_and_they_start_identical() {
        let first = playbook(PLAYBOOK_AGENTS[0]);
        for agent in PLAYBOOK_AGENTS {
            assert_eq!(playbook(agent), first, "{agent} differs: H5.2 must prove a change first");
        }
        assert_eq!(playbook("kimi"), playbook("other"));
    }

    #[test]
    fn comments_are_stripped() {
        assert_eq!(strip_comments("<!-- a -->b<!-- c\nd -->e"), "be");
        assert_eq!(strip_comments("x<!-- open"), "x");
    }
}
