//! Bhippi's quality passes (`[Quality pass 2 of 6 · Detail]`) and its fresh
//! reviews (`[Fresh review]`), answered the same way over every protocol
//! this demo agent speaks. Words of the user's request, which both quote,
//! pick what happens:
//!
//! | word        | behaviour                                                       |
//! |-------------|-----------------------------------------------------------------|
//! | `flawless`  | every check is met from the start and nothing is left to        |
//! |             | improve; a reviewer agrees                                      |
//! | `slowpass`  | a pass takes two seconds and honours a stop                     |
//! | `slowlook`  | a review takes two seconds                                      |
//! | `failpass`  | the second pass ends with an error the first time it is sent    |
//! | `limitpass` | the same, with the plan's limit reached (`claude.rs`)           |
//! | `asklook`   | a reviewer asks to change a file before it answers (`claude.rs`) |
//! | otherwise   | each pass meets more of five checks; a reviewer finds two points |

/// What such a message asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quality {
    Pass { pass: usize, total: usize },
    Review,
}

/// The benchmark: each check with the proof once it is met, and what is
/// missing before that.
const CHECKS: [(&str, &str, &str); 5] = [
    ("Does what was asked", "tried it", "one part is missing"),
    ("No part looks like a placeholder", "looked at each part", "two parts are still rough"),
    ("Holds up close", "looked at it in full size", "it is flat up close"),
    ("Everything fits together", "beside the reference", "two colours fight each other"),
    ("Works where it is used", "opened it there", "not tried yet"),
];

impl Quality {
    pub(crate) fn read(text: &str) -> Option<Self> {
        let text = text.trim_start();
        if text.starts_with("[Fresh review]") {
            return Some(Self::Review);
        }
        let mut words = text.strip_prefix("[Quality pass ")?.split_whitespace();
        let pass = words.next()?.parse().ok()?;
        let total = words.nth(1)?.trim_end_matches(']').parse().ok()?;
        Some(Self::Pass { pass, total })
    }

    /// It takes its time, so that a test can do something meanwhile.
    pub(crate) fn is_slow(self, text: &str) -> bool {
        text.contains(if self == Self::Review { "slowlook" } else { "slowpass" })
    }

    /// It ends with an error if the request says `word`; `earlier`: how
    /// often it was sent before.
    pub(crate) fn fails(self, word: &str, text: &str, earlier: usize) -> bool {
        matches!(self, Self::Pass { pass: 2, .. }) && text.contains(word) && earlier == 0
    }

    /// The whole reply.
    pub(crate) fn reply(self, text: &str) -> String {
        const NOTHING_LEFT: &str = "Nothing left to improve";
        let flawless = text.contains("flawless");
        let Self::Pass { pass, total } = self else {
            if flawless {
                return NOTHING_LEFT.into();
            }
            return "Weakest points:\n\
                    1. The top edge · razor sharp, so it reads as made by a computer · round it a \
                    little\n\
                    2. The large surface · one flat colour · give it wear where hands touch it"
                .into();
        };
        let met =
            if flawless { CHECKS.len() } else { (CHECKS.len() * pass).div_ceil(total.max(1)) };
        let mut reply = format!(
            "Before: {} of {} checks met. After: {met}. I looked at the real result, took its \
             weakest points and improved them.\n\n**Kind:** ui\n\n**Benchmark**\n",
            if pass > 1 { (CHECKS.len() * (pass - 1)).div_ceil(total.max(1)) } else { 0 },
            CHECKS.len(),
        );
        for (i, (check, proof, missing)) in CHECKS.iter().enumerate() {
            let (mark, why) = if i < met { ('x', proof) } else { (' ', missing) };
            reply.push_str(&format!("- [{mark}] {check} · {why}\n"));
        }
        if flawless {
            reply.push_str(NOTHING_LEFT);
        }
        reply
    }
}
