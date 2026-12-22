//! What a turn's tokens would cost at standard API rates, for the Usage
//! panel's "Estimated API value" and for Orchestrator budgets when an agent
//! reports no cost (Codex never does).
//!
//! THIS IS AN ESTIMATE, NOT A BILL. Subscriptions (a Claude or ChatGPT plan)
//! are not charged per token at all, and providers change their prices; the
//! numbers below are published list prices per million tokens as of
//! 2026-11, matched to a model id by the most specific name fragment. A model
//! the table does not know is priced at its agent's usual model, then at a
//! middle-of-the-road default. Cache tokens are priced at the cache-read rate
//! (cache writes cost a little more; agents report both as one number).

/// US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache: f64,
}

const fn price(input: f64, output: f64, cache: f64) -> Price {
    Price { input, output, cache }
}

/// Model-name fragments (lower case, dots as dashes), most specific first.
const MODELS: &[(&str, Price)] = &[
    // Anthropic.
    ("fable-5-2", price(8., 40., 0.2)),
    ("mythos-5-2", price(8., 40., 0.2)),
    ("fable", price(10., 50., 1.)),
    ("mythos", price(10., 50., 1.)),
    // [unverified] 5.6 prices: the 5.5 ones until Anthropic's table is checked.
    ("opus-5-6", price(4., 20., 0.2)),
    ("opus-5-5", price(4., 20., 0.2)),
    ("opus-5", price(5., 25., 0.5)),
    ("opus-4-8", price(5., 25., 0.5)),
    ("opus-4-7", price(5., 25., 0.5)),
    ("opus-4-6", price(5., 25., 0.5)),
    ("opus-4-5", price(5., 25., 0.5)),
    ("opus-4", price(15., 75., 1.5)),
    // The bare alias is the current Opus.
    ("opus", price(4., 20., 0.2)),
    ("sonnet-5-6", price(2., 10., 0.1)), // [unverified], as opus-5-6
    ("sonnet-5-5", price(2., 10., 0.1)),
    ("sonnet-5", price(2., 10., 0.2)),
    ("sonnet", price(3., 15., 0.3)),
    ("haiku-5-5", price(0.1, 0.5, 0.01)),
    ("haiku", price(1., 5., 0.1)),
    // OpenAI (Codex).
    ("gpt-5-mini", price(0.25, 2., 0.025)),
    ("gpt-5", price(1.25, 10., 0.125)),
    ("gpt-4-1", price(2., 8., 0.5)),
    ("o3", price(2., 8., 0.5)),
    ("o4-mini", price(1.1, 4.4, 0.275)),
    // Google.
    ("gemini-2-5-flash", price(0.3, 2.5, 0.075)),
    ("gemini", price(1.25, 10., 0.31)),
    // Others reachable through ACP.
    ("grok", price(3., 15., 0.75)),
    ("kimi", price(0.6, 2.5, 0.15)),
];

/// An agent's usual model when the chat did not pick one.
const AGENTS: &[(&str, &str)] = &[
    ("claude", "opus"),
    ("codex", "gpt-5"),
    ("gemini", "gemini"),
    ("antigravity", "gemini"),
    ("grok", "grok"),
    ("kimi", "kimi"),
];

/// For anything else: a mid-priced model.
pub const DEFAULT: Price = price(3., 15., 0.3);

fn lookup(name: &str) -> Option<Price> {
    let name = name.to_ascii_lowercase().replace(['.', '_', ' '], "-");
    MODELS.iter().find(|(fragment, _)| name.contains(fragment)).map(|(_, p)| *p)
}

/// The price list a turn is valued at.
pub fn price_for(agent_id: &str, model: Option<&str>) -> Price {
    model
        .and_then(lookup)
        .or_else(|| {
            AGENTS.iter().find(|(agent, _)| *agent == agent_id).and_then(|(_, m)| lookup(m))
        })
        .unwrap_or(DEFAULT)
}

/// The estimated value in US dollars.
pub fn estimate(price: Price, input: u64, output: u64, cache: u64) -> f64 {
    (input as f64 * price.input + output as f64 * price.output + cache as f64 * price.cache) / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_priced_by_their_most_specific_name() {
        assert_eq!(price_for("claude", Some("claude-opus-5-5")), price(4., 20., 0.2));
        assert_eq!(price_for("claude", Some("claude-opus-5-6")), price(4., 20., 0.2));
        assert_eq!(price_for("claude", Some("claude-sonnet-5-6")), price(2., 10., 0.1));
        assert_eq!(price_for("claude", Some("claude-opus-4-1")), price(15., 75., 1.5));
        assert_eq!(price_for("claude", Some("Claude Sonnet 4.6")), price(3., 15., 0.3));
        assert_eq!(price_for("claude", Some("claude-haiku-5-5")), price(0.1, 0.5, 0.01));
        assert_eq!(price_for("codex", Some("gpt-5-mini")), price(0.25, 2., 0.025));
        // No model: the agent's usual one; an unknown agent: the default.
        assert_eq!(price_for("claude", None), price(4., 20., 0.2));
        assert_eq!(price_for("codex", Some("something-new")), price(1.25, 10., 0.125));
        assert_eq!(price_for("opencode", None), DEFAULT);
    }

    #[test]
    fn value_is_tokens_times_the_rates() {
        let p = price(4., 20., 0.2);
        assert!((estimate(p, 1_000_000, 0, 0) - 4.).abs() < 1e-9);
        assert!((estimate(p, 500_000, 100_000, 2_000_000) - (2. + 2. + 0.4)).abs() < 1e-9);
        assert_eq!(estimate(p, 0, 0, 0), 0.);
    }
}
