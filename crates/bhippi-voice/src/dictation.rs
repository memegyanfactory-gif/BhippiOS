//! Dictation: "start typing" begins typing what you say into the focused
//! app; "stop typing" ends it. "new line" and "new paragraph" press Enter
//! while typing. Pure text handling; the service does the typing.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationAction {
    /// Typing began.
    Start,
    /// Typing ended.
    Stop,
    /// Type this into the focused app.
    Type(String),
}

/// One piece of a recognised segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Start,
    Stop,
    NewLine,
    NewParagraph,
    Text(String),
}

const COMMANDS: [(&str, &str, Piece); 6] = [
    ("start", "typing", Piece::Start),
    ("start", "dictation", Piece::Start),
    ("stop", "typing", Piece::Stop),
    ("stop", "dictation", Piece::Stop),
    ("new", "line", Piece::NewLine),
    ("new", "paragraph", Piece::NewParagraph),
];

/// Splits a segment into commands and the text between them.
pub fn parse(text: &str) -> Vec<Piece> {
    // Words with their byte ranges in `text`.
    let mut words: Vec<(usize, usize, String)> = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                let norm: String = text[s..i]
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect();
                words.push((s, i, norm));
                start = None;
            }
            _ => {}
        }
    }

    let mut pieces = Vec::new();
    let mut text_from = 0;
    let mut i = 0;
    while i + 1 < words.len() {
        let command = COMMANDS
            .iter()
            .find(|(a, b, _)| words[i].2 == *a && words[i + 1].2 == *b)
            .map(|(_, _, piece)| piece.clone());
        let Some(command) = command else {
            i += 1;
            continue;
        };
        push_text(&mut pieces, &text[text_from..words[i].0], true);
        pieces.push(command);
        // Punctuation glued to the command ("typing.") goes with it.
        text_from = words[i + 1].1;
        i += 2;
    }
    push_text(&mut pieces, &text[text_from..], false);
    pieces
}

/// Adds the text between commands. Punctuation that belonged to a command
/// ("typing." or "hello, stop typing") is dropped.
fn push_text(pieces: &mut Vec<Piece>, text: &str, before_command: bool) {
    let after_command = !pieces.is_empty();
    let mut text = text.trim();
    if after_command {
        text = text.trim_start_matches(|c: char| ",.;:!?".contains(c) || c.is_whitespace());
    }
    if before_command {
        text = text.trim_end_matches(|c: char| c == ',' || c.is_whitespace());
    }
    if text.chars().any(char::is_alphanumeric) {
        pieces.push(Piece::Text(text.to_string()));
    }
}

/// Whether typing is on, and spacing between segments.
#[derive(Debug, Clone, Default)]
pub struct Dictation {
    typing: bool,
    /// The last thing typed was a word, so the next segment needs a space.
    needs_space: bool,
}

impl Dictation {
    pub fn is_typing(&self) -> bool {
        self.typing
    }

    /// Starts typing (the shortcut); `None` when already typing.
    pub fn start(&mut self) -> Option<DictationAction> {
        (!self.typing).then(|| {
            self.typing = true;
            self.needs_space = false;
            DictationAction::Start
        })
    }

    pub fn stop(&mut self) -> Option<DictationAction> {
        self.typing.then(|| {
            self.typing = false;
            DictationAction::Stop
        })
    }

    pub fn toggle(&mut self) -> Option<DictationAction> {
        if self.typing { self.stop() } else { self.start() }
    }

    /// What to do with one recognised segment. Text outside typing is ignored.
    pub fn handle(&mut self, text: &str) -> Vec<DictationAction> {
        let mut actions = Vec::new();
        for piece in parse(text) {
            match piece {
                Piece::Start => actions.extend(self.start()),
                Piece::Stop => actions.extend(self.stop()),
                Piece::NewLine | Piece::NewParagraph if self.typing => {
                    let breaks = if piece == Piece::NewLine { "\n" } else { "\n\n" };
                    actions.push(DictationAction::Type(breaks.into()));
                    self.needs_space = false;
                }
                Piece::Text(text) if self.typing => {
                    let text = if self.needs_space { format!(" {text}") } else { text };
                    actions.push(DictationAction::Type(text));
                    self.needs_space = true;
                }
                _ => {}
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DictationAction::{Start, Stop, Type};

    fn t(s: &str) -> DictationAction {
        Type(s.into())
    }

    #[test]
    fn parse_finds_commands_and_text() {
        assert_eq!(
            parse("Start typing. Hello world, stop typing."),
            vec![Piece::Start, Piece::Text("Hello world".into()), Piece::Stop]
        );
        assert_eq!(parse("just talking"), vec![Piece::Text("just talking".into())]);
        assert_eq!(parse(""), vec![]);
        assert_eq!(parse("START  TYPING"), vec![Piece::Start]);
        assert_eq!(
            parse("one new line two"),
            vec![Piece::Text("one".into()), Piece::NewLine, Piece::Text("two".into())]
        );
    }

    #[test]
    fn text_before_start_typing_is_ignored() {
        let mut d = Dictation::default();
        assert_eq!(d.handle("what a day"), vec![]);
        assert_eq!(d.handle("ok start typing dear Sam"), vec![Start, t("dear Sam")]);
        assert!(d.is_typing());
    }

    #[test]
    fn segments_are_joined_with_spaces() {
        let mut d = Dictation::default();
        d.start();
        assert_eq!(d.handle("Hello there."), vec![t("Hello there.")]);
        assert_eq!(d.handle("How are you?"), vec![t(" How are you?")]);
        assert_eq!(d.handle("new paragraph"), vec![t("\n\n")]);
        assert_eq!(d.handle("Bye"), vec![t("Bye")]);
    }

    #[test]
    fn stop_typing_types_what_came_before() {
        let mut d = Dictation::default();
        d.start();
        assert_eq!(d.handle("last words stop typing"), vec![t("last words"), Stop]);
        assert!(!d.is_typing());
        assert_eq!(d.handle("not typed"), vec![]);
        assert_eq!(d.handle("stop typing"), vec![]);
    }

    #[test]
    fn one_segment_can_hold_a_whole_dictation() {
        let mut d = Dictation::default();
        assert_eq!(
            d.handle("start typing buy milk new line buy eggs stop typing thanks"),
            vec![Start, t("buy milk"), t("\n"), t("buy eggs"), Stop]
        );
    }

    #[test]
    fn the_shortcut_toggles() {
        let mut d = Dictation::default();
        assert_eq!(d.toggle(), Some(Start));
        assert_eq!(d.start(), None);
        assert_eq!(d.toggle(), Some(Stop));
        assert_eq!(d.stop(), None);
    }
}
