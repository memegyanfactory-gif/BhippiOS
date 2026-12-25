//! What the Orchestrator says aloud: a short gist, never the whole reply.
//!
//! The Orchestrator is asked to start a longer reply with its spoken line
//! in a `<say>…</say>` block (one or two short sentences). The bubble shows
//! that line as a caption over the full answer (see [`display_text`]); the
//! voice reads only it (see [`spoken_plan`]). A reply without one is read
//! as it is when it is short and plain, else a gist is made first (by the
//! Orchestrator's own agent, [`gist_prompt`]), with [`fallback_gist`] when
//! no agent answers. Code, tables, links and file paths are never read
//! out: "I've put the details in the chat" stands in for them.

/// The tags around the spoken line.
pub const SAY_OPEN: &str = "<say>";
pub const SAY_CLOSE: &str = "</say>";
/// The most words a spoken gist should have.
pub const MAX_SPOKEN_WORDS: usize = 35;
/// A reply without a spoken line is read as it is up to this many words.
pub const READ_AS_IS_WORDS: usize = 40;
/// Said instead of code, tables, links and paths.
pub const DETAILS_IN_CHAT: &str = "I've put the details in the chat.";

/// A reply cut into its spoken line and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaySplit {
    /// The spoken line (as far as it has been written), when there is one.
    pub say: Option<String>,
    /// The spoken line's closing tag has arrived.
    pub closed: bool,
    /// Everything else, the tags removed.
    pub body: String,
}

/// Where `needle` starts in `hay`, ignoring ASCII case.
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (hay_b, needle_b) = (hay.as_bytes(), needle.as_bytes());
    if needle_b.len() > hay_b.len() {
        return None;
    }
    (0..=hay_b.len() - needle_b.len())
        .find(|&i| hay_b[i..i + needle_b.len()].eq_ignore_ascii_case(needle_b))
        .filter(|&i| hay.is_char_boundary(i))
}

/// A tag still being written at the end of `text` (`<sa`, `</s`): its start.
fn partial_tag_at_end(text: &str) -> Option<usize> {
    let at = text.rfind('<')?;
    let tail = &text[at..];
    let is_prefix = |tag: &str| {
        tail.len() < tag.len() && tag.as_bytes()[..tail.len()].eq_ignore_ascii_case(tail.as_bytes())
    };
    (is_prefix(SAY_OPEN) || is_prefix(SAY_CLOSE)).then_some(at)
}

/// Cuts `text` into its spoken line and the rest. The tags may be in any
/// case and anywhere (normally first); a tag cut off at the end while the
/// reply streams is left out.
pub fn split_say(text: &str) -> SaySplit {
    let Some(open) = find_ci(text, SAY_OPEN) else {
        let mut body = text.to_string();
        if let Some(at) = partial_tag_at_end(&body) {
            body.truncate(at);
        }
        return SaySplit { say: None, closed: false, body: strip_stray_tags(&body) };
    };
    let after = &text[open + SAY_OPEN.len()..];
    let before = &text[..open];
    match find_ci(after, SAY_CLOSE) {
        Some(close) => {
            let say = after[..close].trim().to_string();
            let rest = &after[close + SAY_CLOSE.len()..];
            let body = join_parts(before, rest);
            SaySplit { say: Some(say), closed: true, body: strip_stray_tags(&body) }
        }
        None => {
            let mut say = after.to_string();
            if let Some(at) = partial_tag_at_end(&say) {
                say.truncate(at);
            }
            SaySplit {
                say: Some(say.trim().to_string()),
                closed: false,
                body: strip_stray_tags(before.trim()),
            }
        }
    }
}

fn join_parts(before: &str, after: &str) -> String {
    let (before, after) = (before.trim(), after.trim());
    match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_string(),
        (_, true) => before.to_string(),
        _ => format!("{before}\n\n{after}"),
    }
}

/// Removes any other `<say>` / `</say>` left in the text.
fn strip_stray_tags(text: &str) -> String {
    let mut out = text.to_string();
    for tag in [SAY_OPEN, SAY_CLOSE] {
        while let Some(at) = find_ci(&out, tag) {
            out.replace_range(at..at + tag.len(), "");
        }
    }
    out
}

/// The reply without its tags: the spoken line, then the rest.
pub fn without_tags(text: &str) -> String {
    let split = split_say(text);
    match split.say {
        Some(say) => join_parts(&say, &split.body),
        None => split.body,
    }
}

/// The reply as the chat shows it: the spoken line as a quote (the
/// caption) above the full answer; the tags are never shown. A reply that
/// is only its spoken line shows it as plain text.
pub fn display_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('<') {
        return std::borrow::Cow::Borrowed(text);
    }
    let split = split_say(text);
    std::borrow::Cow::Owned(match split.say {
        Some(say) if say.is_empty() => split.body,
        Some(say) if split.body.trim().is_empty() && split.closed => say,
        Some(say) => {
            let quote: String = say.lines().map(|l| format!("> {l}\n")).collect();
            if split.body.trim().is_empty() { quote } else { format!("{quote}\n{}", split.body) }
        }
        None => split.body,
    })
}

/// What to say for a reply streaming in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenPlan {
    /// Not known yet: more of the reply is needed.
    Wait,
    /// Say this (complete).
    Say(String),
    /// The reply is done but has no spoken line and is too long or not
    /// plain enough to read: make a gist of it first.
    Gist,
}

/// What to say for `text` (the reply so far; `done` once complete).
pub fn spoken_plan(text: &str, done: bool) -> SpokenPlan {
    let split = split_say(text);
    if let Some(say) = split.say {
        if !split.closed && !done {
            return SpokenPlan::Wait;
        }
        return SpokenPlan::Say(speech_line(&say));
    }
    if !done {
        return SpokenPlan::Wait;
    }
    let body = split.body.trim();
    if body.is_empty() {
        return SpokenPlan::Say(String::new());
    }
    if has_details(body) || word_count(body) > READ_AS_IS_WORDS {
        SpokenPlan::Gist
    } else {
        SpokenPlan::Say(speech_line(body))
    }
}

/// The most words of a spoken line that are read out as it streams.
const MAX_SAY_WORDS: usize = 60;

/// Cuts a reply into what to say while it is still being written, so the
/// first sentence is heard long before the last one exists. A `<say>` line
/// is said as it is written; a reply without one is read sentence by
/// sentence until it turns into details (code, a table, a list, a link) or
/// gets long, then [`DETAILS_IN_CHAT`] stands in for the rest. Feed it the
/// whole message so far each time; it returns only what is new.
#[derive(Debug, Clone, Default)]
pub struct SpokenStream {
    /// Bytes of the source (the spoken line, or the body) already handled.
    given: usize,
    in_say: bool,
    words: usize,
    closed: bool,
}

impl SpokenStream {
    pub fn push(&mut self, text: &str, done: bool) -> Vec<String> {
        let mut out = Vec::new();
        if self.closed {
            return out;
        }
        let split = split_say(text);
        let whole = done || split.closed;
        let source = match split.say {
            Some(say) => {
                if !self.in_say {
                    (self.in_say, self.given, self.words) = (true, 0, 0);
                }
                say
            }
            None => split.body,
        };
        // The text was replaced by something shorter: nothing is said twice.
        if !source.is_char_boundary(self.given) {
            self.given = source.len();
        }
        while let Some(end) = piece_end(&source[self.given..], whole) {
            let piece = source[self.given..self.given + end].trim();
            self.given += end;
            if piece.is_empty() {
                continue;
            }
            let limit = if self.in_say { MAX_SAY_WORDS } else { READ_AS_IS_WORDS };
            if !self.in_say && (self.words >= limit || is_detail(piece)) {
                out.push(DETAILS_IN_CHAT.to_string());
                self.closed = true;
                return out;
            }
            if self.words >= limit {
                break;
            }
            let line = speech_line(piece);
            self.words += word_count(&line);
            // A link or path was left out: the line itself says where it is.
            let ended = line.ends_with(DETAILS_IN_CHAT);
            if !line.is_empty() {
                out.push(line);
            }
            if ended {
                self.closed = true;
                return out;
            }
        }
        self.closed = whole;
        out
    }
}

/// Where the first finished sentence (or line) of `text` ends; with
/// `whole`, the rest counts as finished.
fn piece_end(text: &str, whole: bool) -> Option<usize> {
    let mut stopped = false;
    for (at, c) in text.char_indices() {
        if c == '\n' || (stopped && c.is_whitespace()) {
            return Some(at + c.len_utf8());
        }
        stopped = matches!(c, '.' | '!' | '?')
            || stopped && matches!(c, '"' | '\'' | ')' | '*' | '_' | '\u{201d}');
    }
    (whole && !text.is_empty()).then_some(text.len())
}

/// A line that is something to look at, not to listen to.
fn is_detail(piece: &str) -> bool {
    let number = piece.split_whitespace().next().is_some_and(|w| {
        w.strip_suffix(['.', ')'])
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    });
    number
        || piece.starts_with(['#', '|'])
        || ["- ", "* ", "+ ", "```", "~~~"].iter().any(|mark| piece.starts_with(mark))
}

/// Words in `text`.
pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// Code blocks, tables, lists of paths or links: things not to read out.
pub fn has_details(text: &str) -> bool {
    let mut paths = 0;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") || t.starts_with('|') {
            return true;
        }
        if t.split_whitespace().any(is_link) {
            return true;
        }
        paths += t.split_whitespace().filter(|w| is_path(w)).count();
    }
    paths >= 2
}

fn is_link(word: &str) -> bool {
    let w = word.trim_matches(|c: char| matches!(c, '(' | ')' | '<' | '>' | '`' | '"' | '\''));
    let lower = w.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
        || lower.contains("](http")
}

fn is_path(word: &str) -> bool {
    let w = word.trim_matches(|c: char| {
        matches!(c, '(' | ')' | '`' | '"' | '\'' | ',' | ';' | ':' | '.' | '*')
    });
    let drive = w.len() > 2 && w.as_bytes()[1] == b':' && w.as_bytes()[0].is_ascii_alphabetic();
    let slashes = w.matches(['/', '\\']).count();
    let dotted = slashes >= 1 && w.len() > 3 && !w.contains("//") && w.contains('.');
    drive || slashes >= 2 || dotted
}

/// A spoken line made safe to read: markdown marks dropped, links and
/// paths left out ("I've put the details in the chat" instead), at most
/// about [`MAX_SPOKEN_WORDS`] words, cut at a sentence end when it can be.
pub fn speech_line(text: &str) -> String {
    let mut removed = false;
    let mut words = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            removed = true;
            continue;
        }
        if in_code || t.starts_with('|') {
            removed = true;
            continue;
        }
        let t = t.trim_start_matches(['#', '>', '-', '*', '+', ' ']);
        for word in t.split_whitespace() {
            if is_link(word) || is_path(word) {
                removed = true;
                continue;
            }
            let clean: String =
                word.chars().filter(|c| !matches!(c, '*' | '`' | '_' | '[' | ']')).collect();
            if !clean.is_empty() {
                words.push(clean);
            }
        }
    }
    let mut line = limit_words(&words.join(" "), MAX_SPOKEN_WORDS);
    // A sentence that lost its link may end on a dangling word: fine to say.
    if removed && !line.to_ascii_lowercase().contains("in the chat") {
        if !line.is_empty() && !line.ends_with(['.', '!', '?']) {
            line.push('.');
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(DETAILS_IN_CHAT);
    }
    line
}

/// At most about `max` words: whole sentences when the first ones fit,
/// else the first `max` words and an ellipsis.
pub fn limit_words(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if word_count(&text) <= max {
        return text;
    }
    // Whole sentences while they fit.
    let mut out = String::new();
    for sentence in sentences(&text) {
        if word_count(&out) + word_count(&sentence) > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&sentence);
    }
    if !out.is_empty() {
        return out;
    }
    let cut: Vec<&str> = text.split_whitespace().take(max).collect();
    format!("{}\u{2026}", cut.join(" ").trim_end_matches([',', ';', ':']))
}

/// The sentences of `text` (ending in `.`, `!` or `?` followed by a space).
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        current.push(c);
        if matches!(c, '.' | '!' | '?') && chars.peek().is_none_or(|n| n.is_whitespace()) {
            out.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

/// A gist without an agent: the reply's first plain sentences (up to
/// [`MAX_SPOKEN_WORDS`] words), then "I've put the details in the chat".
pub fn fallback_gist(text: &str) -> String {
    let body = without_tags(text);
    let mut prose = Vec::new();
    let mut in_code = false;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || t.is_empty() || t.starts_with('|') {
            continue;
        }
        prose.push(t.to_string());
    }
    let first = sentences(&prose.join(" ")).into_iter().next().unwrap_or_default();
    let mut line = speech_line(&first);
    if line.is_empty() {
        return DETAILS_IN_CHAT.to_string();
    }
    if !line.contains(DETAILS_IN_CHAT) {
        if !line.ends_with(['.', '!', '?', '\u{2026}']) {
            line.push('.');
        }
        line.push(' ');
        line.push_str(DETAILS_IN_CHAT);
    }
    line
}

/// The question that turns a long reply into a spoken gist.
pub fn gist_prompt(reply: &str) -> String {
    let reply: String = without_tags(reply).chars().take(6_000).collect();
    format!(
        "Below is an answer you wrote. Say its gist the way you would out loud to a colleague: \
         one or two short sentences, at most {MAX_SPOKEN_WORDS} words, plain words only. No \
         code, file paths, links, lists or markdown; if the answer has those, end with \
         \"{DETAILS_IN_CHAT}\" Reply with only the spoken sentences, nothing else.\n\n\
         <answer>\n{reply}\n</answer>"
    )
}

/// The agent's gist, cleaned up; `None` when it is unusable.
pub fn clean_gist_answer(answer: &str) -> Option<String> {
    let quotes = ['"', '\u{201c}', '\u{201d}'];
    let text = without_tags(answer.trim().trim_matches(quotes));
    let text = text.trim().trim_matches(quotes).trim();
    if text.is_empty() || text.contains("```") {
        return None;
    }
    let line = speech_line(text);
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `text` a few bytes at a time, as an agent writes it.
    fn streamed(text: &str) -> Vec<String> {
        let mut stream = SpokenStream::default();
        let mut out = Vec::new();
        for (at, _) in text.char_indices().step_by(3) {
            out.extend(stream.push(&text[..at], false));
        }
        out.extend(stream.push(text, true));
        assert!(stream.push(text, true).is_empty(), "nothing is said twice");
        out
    }

    #[test]
    fn a_reply_is_spoken_sentence_by_sentence_as_it_is_written() {
        let mut stream = SpokenStream::default();
        assert!(stream.push("Two chats are ru", false).is_empty());
        // The stop may still be "3.5": the sentence ends with the space.
        assert!(stream.push("Two chats are running.", false).is_empty());
        assert_eq!(stream.push("Two chats are running. One", false), ["Two chats are running."]);
        assert_eq!(stream.push("Two chats are running. One waits.", true), ["One waits."]);
        // The spoken line is said as it comes; the answer below it is not.
        assert_eq!(
            streamed("<say>All done. Nothing is left for you.</say>\n\nThe **long** answer."),
            ["All done.", "Nothing is left for you."]
        );
        // A word before the spoken line does not hide it.
        assert_eq!(
            streamed("Checking now.\n<say>Both builds pass.</say> Details."),
            ["Checking now.", "Both builds pass."]
        );
    }

    #[test]
    fn details_and_long_replies_are_left_to_the_chat() {
        assert_eq!(
            streamed("Here is what changed:\n\n- one\n- two\n"),
            ["Here is what changed:", DETAILS_IN_CHAT]
        );
        assert_eq!(streamed("```\ncargo test\n```"), [DETAILS_IN_CHAT]);
        assert_eq!(streamed("1. First.\n2. Second."), [DETAILS_IN_CHAT]);
        let long = "The docs build fine on this machine today. ".repeat(12);
        let said = streamed(&long);
        assert_eq!(said.last().map(String::as_str), Some(DETAILS_IN_CHAT));
        assert!(said.len() < 8, "{said:?}");
        let link = streamed("It is at https://example.com/a now. And more. And more.");
        assert_eq!(link, ["It is at now. I've put the details in the chat."]);
    }

    #[test]
    fn the_spoken_line_is_cut_from_the_reply() {
        let reply = "<say>Done. Atlas builds now.</say>\n\nHere is what changed:\n- a\n- b";
        let split = split_say(reply);
        assert_eq!(split.say.as_deref(), Some("Done. Atlas builds now."));
        assert!(split.closed);
        assert_eq!(split.body, "Here is what changed:\n- a\n- b");
        // Any case, text before it, a stray closing tag.
        let odd = split_say("Sure.\n<SAY>On it.</Say> More </say>");
        assert_eq!(odd.say.as_deref(), Some("On it."));
        assert_eq!(odd.body, "Sure.\n\nMore ");
        // No tag at all.
        assert_eq!(split_say("Just this.").say, None);
    }

    #[test]
    fn a_tag_still_streaming_is_never_shown() {
        assert_eq!(display_text("<sa"), "");
        assert_eq!(display_text("<say>Working on"), "> Working on\n");
        assert_eq!(display_text("<say>Done.</sa"), "> Done.\n");
        assert_eq!(display_text("<say>Done.</say>"), "Done.");
        assert_eq!(display_text("<say>Done.</say>\n\nThe details."), "> Done.\n\nThe details.");
        assert_eq!(display_text("No tags < here"), "No tags < here");
        assert_eq!(display_text("Plain."), "Plain.");
        assert_eq!(without_tags("<say>Hi.</say> Rest"), "Hi.\n\nRest");
    }

    #[test]
    fn the_plan_waits_for_the_spoken_line_then_says_only_it() {
        assert_eq!(spoken_plan("<say>Fixed it", false), SpokenPlan::Wait);
        assert_eq!(
            spoken_plan("<say>Fixed it. Tests pass.</say>\n```rust\nfn x() {}\n```", false),
            SpokenPlan::Say("Fixed it. Tests pass.".into())
        );
        // Done without the closing tag: what was written.
        assert_eq!(spoken_plan("<say>Fixed it.", true), SpokenPlan::Say("Fixed it.".into()));
        // No spoken line: short plain replies are read as they are.
        assert_eq!(spoken_plan("Sure, opening it.", false), SpokenPlan::Wait);
        assert_eq!(
            spoken_plan("Sure, opening it.", true),
            SpokenPlan::Say("Sure, opening it.".into())
        );
        assert_eq!(spoken_plan("", true), SpokenPlan::Say(String::new()));
    }

    #[test]
    fn long_or_detailed_replies_without_a_spoken_line_get_a_gist() {
        let long = "word ".repeat(READ_AS_IS_WORDS + 1);
        assert_eq!(spoken_plan(&long, true), SpokenPlan::Gist);
        assert_eq!(spoken_plan("Run this:\n```\ncargo test\n```", true), SpokenPlan::Gist);
        assert_eq!(spoken_plan("See https://example.test/x", true), SpokenPlan::Gist);
        assert_eq!(spoken_plan("| a | b |\n|---|---|", true), SpokenPlan::Gist);
        assert_eq!(
            spoken_plan("Changed src/main.rs and src/lib.rs today.", true),
            SpokenPlan::Gist
        );
        // One path in a short sentence is fine to keep in the chat only.
        assert!(!has_details("I updated the readme."));
    }

    #[test]
    fn spoken_lines_never_read_links_paths_or_code() {
        assert_eq!(
            speech_line("The report is at https://example.test/r and done."),
            "The report is at and done. I've put the details in the chat."
        );
        assert_eq!(
            speech_line(r"I saved it to C:\Users\me\notes.md for you."),
            "I saved it to for you. I've put the details in the chat."
        );
        assert_eq!(speech_line("**Done**, `cargo test` passes."), "Done, cargo test passes.");
        assert_eq!(speech_line("```\ncode\n```"), DETAILS_IN_CHAT);
    }

    #[test]
    fn spoken_lines_are_short() {
        let long = "This sentence has exactly eight words in it. ".repeat(6);
        let said = speech_line(&long);
        assert!(word_count(&said) <= MAX_SPOKEN_WORDS, "{said}");
        assert!(said.ends_with('.'), "whole sentences: {said}");
        let run_on = "word ".repeat(80);
        let cut = limit_words(&run_on, 10);
        assert_eq!(word_count(&cut), 10);
        assert!(cut.ends_with('\u{2026}'));
    }

    #[test]
    fn the_fallback_gist_is_the_first_sentence_and_a_pointer() {
        let reply =
            "I refactored the parser into three modules. It is faster now.\n```rust\nmod a;\n```";
        assert_eq!(
            fallback_gist(reply),
            "I refactored the parser into three modules. I've put the details in the chat."
        );
        assert_eq!(fallback_gist("```\nonly code\n```"), DETAILS_IN_CHAT);
    }

    #[test]
    fn gist_answers_are_cleaned_and_checked() {
        assert_eq!(
            clean_gist_answer("\"<say>All three chats finished.</say>\""),
            Some("All three chats finished.".into())
        );
        assert_eq!(clean_gist_answer("  "), None);
        assert_eq!(clean_gist_answer("```\nx\n```"), None);
        let prompt = gist_prompt("<say>Hi.</say> Long answer here.");
        assert!(prompt.contains("Long answer here.") && !prompt.contains("<say>"));
        assert!(prompt.contains(&MAX_SPOKEN_WORDS.to_string()));
    }
}
