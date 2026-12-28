//! The colours of those who work on a video: the person at this PC, and each
//! agent. The same ones in the history, on the timeline and in the picture.

use bhippi_ui::theme::{Theme, mix};
use bhippi_video::Who;
use gpui::{Rgba, rgb};

/// The one who leads a chat is green, those it sends out have the others.
const LEADS: u32 = 0x3be47a;
const NAMED: [(&str, u32); 5] = [
    ("mercury", LEADS),
    ("venus", 0xb39bf5),
    ("mars", 0xf0a45d),
    ("luna", 0x6aa8ff),
    ("jupiter", 0xf58bb4),
];
const OTHERS: [u32; 7] = [0xb39bf5, 0xf0a45d, 0x6aa8ff, 0xf58bb4, 0x5cc8c8, 0xe3c65b, 0xe08a6d];

/// An agent works for a chat. The rest is the person, or the file itself.
pub(crate) fn is_agent(who: &Who) -> bool {
    !matches!(&*who.key, "you" | "text" | "start")
}

pub(crate) fn colour(who: &Who, theme: &Theme) -> Rgba {
    if !is_agent(who) {
        return if &*who.key == "you" { theme.text } else { theme.text_faint };
    }
    let ink = rgb(ink(who));
    // On a light ground they would be too pale.
    if theme.is_dark() { ink } else { mix(ink, rgb(0x000000), 0.28) }
}

/// The ground of their name, with dark words on it: as bright in any theme.
pub(crate) fn fill(who: &Who, theme: &Theme) -> Rgba {
    if is_agent(who) { rgb(ink(who)) } else { colour(who, theme) }
}

/// `chat-12` leads, `chat-12/15` was sent out by it.
fn ink(who: &Who) -> u32 {
    if !who.key.contains('/') {
        return LEADS;
    }
    let name = who.name.to_lowercase();
    if let Some((_, ink)) = NAMED.iter().find(|(n, _)| name == *n) {
        return *ink;
    }
    let sum = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
    OTHERS[sum as usize % OTHERS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_keeps_a_colour() {
        let ink = |key: &str, name: &str| ink(&Who::new(key, name));
        assert_eq!(ink("chat-12", "Venus"), LEADS);
        assert_eq!((ink("chat-12/3", "Venus"), ink("chat-7/venus", "venus")), (0xb39bf5, 0xb39bf5));
        assert_eq!(ink("chat-12/4", "Helper 3"), ink("chat-9/5", "Helper 3"));
        assert_ne!(ink("chat-12/4", "Helper 3"), LEADS);
        assert!(!is_agent(&Who::you()) && !is_agent(&Who::text()));
        assert!(is_agent(&Who::new("chat-12/venus", "Venus")));
    }
}
