//! Spell checking for text inputs: the system's own checker, so the words a
//! person added to their dictionary in Windows count here too.
//!
//! On Windows this is `ISpellChecker` (the checker Word, Edge and the
//! system's text boxes use) in the language of the user's Windows. Elsewhere
//! there is no checker yet [unverified on macOS: `NSSpellChecker` would go
//! here], and every function finds nothing, so inputs simply show no marks.
//!
//! The checker lives on the UI thread (COM objects stay on the thread that
//! made them) and is made once, on first use.

use std::ops::Range;

/// A misspelt word in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// Byte range of the word in the text that was checked.
    pub range: Range<usize>,
    /// What the system's autocorrect list says the word should be ("teh" →
    /// "the"), when it has one.
    pub replace: Option<String>,
}

/// The misspelt words in `text`, in order.
pub fn check(text: &str) -> Vec<Mistake> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    imp::check(text)
        .into_iter()
        .filter(|m| !skipped(&text[m.range.clone()]) && !in_a_name(text, &m.range))
        .collect()
}

/// Spellings to offer for `word`, best first (at most `max`).
pub fn suggest(word: &str, max: usize) -> Vec<String> {
    if word.trim().is_empty() {
        return Vec::new();
    }
    let mut out = imp::suggest(word);
    out.retain(|s| s != word);
    out.truncate(max);
    out
}

/// Add `word` to the user's dictionary, so it is never marked again.
pub fn add_to_dictionary(word: &str) {
    imp::add(word);
}

/// Words that are not prose: paths, links, code and names with digits or
/// inner capitals (`HashMap`, `v0.1`, `src/lib.rs`) are never marked.
fn skipped(word: &str) -> bool {
    word.len() < 2
        || word.chars().any(|c| c.is_ascii_digit() || "/\\_.@#:`<>{}[]=".contains(c))
        || word.chars().skip(1).any(char::is_uppercase)
}

/// Whether the word at `range` is a part of something longer that is no
/// prose: a command ("/qp"), a path, a mention, a file's name ("notes.md").
/// The checker sees only its parts.
pub fn in_a_name(text: &str, range: &Range<usize>) -> bool {
    let mut before = text[..range.start].chars().rev();
    let mut after = text[range.end..].chars();
    let joined = |c: Option<char>, next: Option<char>| match c {
        Some('/' | '\\' | '@' | '#' | '_' | '~' | '$') => true,
        Some('.') => next.is_some_and(char::is_alphanumeric),
        _ => false,
    };
    joined(before.next(), before.next()) || joined(after.next(), after.next())
}

/// The word right before the last character, which may be a space or stop of
/// any width (an ideographic space is three bytes long).
pub fn word_before_last(text: &str) -> Option<Range<usize>> {
    let (last, _) = text.char_indices().next_back()?;
    word_at(text, last).filter(|r| r.end == last)
}

/// The word that `offset` is in or touches, as a byte range.
pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let offset = text.floor_char_boundary(offset);
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’';
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    (start < end).then_some(start..end)
}

/// The mistake whose word holds `offset`, if any.
pub fn mistake_at(mistakes: &[Mistake], offset: usize) -> Option<&Mistake> {
    mistakes.iter().find(|m| m.range.start <= offset && offset <= m.range.end)
}

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::mem::ManuallyDrop;

    use windows::Win32::Globalization::{
        CORRECTIVE_ACTION_REPLACE, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree,
    };
    use windows::core::{HSTRING, PWSTR};

    use super::Mistake;

    thread_local! {
        /// `None` until first use; `Some(None)` when there is no checker.
        ///
        /// Never released: this thread's values are dropped while the process
        /// ends, when COM waits for good for a thread that is already gone
        /// (Bhippi then stayed behind, unseen, and kept its file in use).
        static CHECKER: RefCell<Option<Option<ManuallyDrop<ISpellChecker>>>> =
            const { RefCell::new(None) };
    }

    fn with<T>(f: impl FnOnce(&ISpellChecker) -> T) -> Option<T> {
        CHECKER.with(|cell| {
            let mut slot = cell.borrow_mut();
            let checker = slot.get_or_insert_with(|| make().map(ManuallyDrop::new));
            checker.as_ref().map(|c| f(c))
        })
    }

    /// The checker for the user's language, else English.
    fn make() -> Option<ISpellChecker> {
        unsafe {
            // Already set up on the UI thread (GPUI uses OLE); harmless again.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut tags = Vec::new();
            if let Some(tag) = user_language() {
                tags.push(tag);
            }
            tags.push("en-US".to_string());
            for tag in tags {
                let tag = HSTRING::from(tag);
                if factory.IsSupported(&tag).is_ok_and(|ok| ok.as_bool())
                    && let Ok(checker) = factory.CreateSpellChecker(&tag)
                {
                    return Some(checker);
                }
            }
            None
        }
    }

    fn user_language() -> Option<String> {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buf = [0u16; 85];
        let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
        (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    }

    /// Takes a COM-allocated string.
    unsafe fn take(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        let s = unsafe { p.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s
    }

    pub fn check(text: &str) -> Vec<Mistake> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        // UTF-16 index → byte offset.
        let mut bytes = Vec::with_capacity(wide.len() + 1);
        for (i, c) in text.char_indices() {
            for _ in 0..c.len_utf16() {
                bytes.push(i);
            }
        }
        bytes.push(text.len());
        let byte = |u: u32| bytes.get(u as usize).copied().unwrap_or(text.len());
        with(|checker| unsafe {
            let mut out = Vec::new();
            let Ok(errors) = checker.Check(&HSTRING::from_wide(&wide)) else { return out };
            loop {
                let mut error = None;
                if errors.Next(&mut error).is_err() {
                    break;
                }
                let Some(error) = error else { break };
                let (Ok(start), Ok(len)) = (error.StartIndex(), error.Length()) else { continue };
                let replace = match error.CorrectiveAction() {
                    Ok(action) if action == CORRECTIVE_ACTION_REPLACE => {
                        error.Replacement().ok().map(|p| take(p)).filter(|s| !s.is_empty())
                    }
                    _ => None,
                };
                out.push(Mistake { range: byte(start)..byte(start + len), replace });
            }
            out
        })
        .unwrap_or_default()
    }

    pub fn suggest(word: &str) -> Vec<String> {
        with(|checker| unsafe {
            let mut out = Vec::new();
            let Ok(list) = checker.Suggest(&HSTRING::from(word)) else { return out };
            loop {
                let mut item = [PWSTR::null()];
                let mut got = 0u32;
                if list.Next(&mut item, Some(&mut got)).is_err() || got == 0 {
                    break;
                }
                out.push(take(item[0]));
                if out.len() >= 12 {
                    break;
                }
            }
            out
        })
        .unwrap_or_default()
    }

    pub fn add(word: &str) {
        with(|checker| unsafe {
            let _ = checker.Add(&HSTRING::from(word));
        });
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Mistake;

    pub fn check(_: &str) -> Vec<Mistake> {
        Vec::new()
    }

    pub fn suggest(_: &str) -> Vec<String> {
        Vec::new()
    }

    pub fn add(_: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_paths_and_file_names_are_no_prose() {
        let named = |text: &str, word: &str| {
            let at = text.find(word).unwrap();
            in_a_name(text, &(at..at + word.len()))
        };
        assert!(named("/qp 6", "qp"));
        assert!(named("see src/chatt/mod.rs", "chatt"));
        assert!(named("C:\\Useers\\me", "Useers"));
        assert!(named("ask @redme about it", "redme"));
        assert!(named("open notess.md", "notess") && named("open a.mdd now", "mdd"));
        assert!(!named("say teh word", "teh"));
        assert!(!named("this is teh. And", "teh") && !named("(teh)", "teh"));
        assert!(!named("teh", "teh") && !named("a … teh", "teh"));
    }

    #[test]
    fn wide_spaces_end_a_word_like_any_other() {
        for space in [" ", "\u{a0}", "\u{202f}", "\u{3000}", ".", "!"] {
            assert_eq!(word_before_last(&format!("say teh{space}")), Some(4..7), "{space:?}");
        }
        assert_eq!(word_before_last("teh  "), None);
        assert_eq!(word_before_last("\u{3000}"), None);
        assert_eq!(word_before_last(""), None);
        // Inside a wide character: the place before it.
        assert_eq!(word_at("teh\u{3000}", 4), Some(0..3));
    }

    #[test]
    fn the_word_under_the_caret_is_found() {
        let text = "hello wrold, it's fine";
        assert_eq!(word_at(text, 8), Some(6..11));
        assert_eq!(word_at(text, 11), Some(6..11));
        assert_eq!(word_at(text, 15), Some(13..17));
        assert_eq!(word_at("  ", 1), None);
    }

    #[test]
    fn code_and_names_are_not_marked() {
        assert!(skipped("HashMap"));
        assert!(skipped("v0"));
        assert!(skipped("src/lib"));
        assert!(!skipped("wrold"));
        assert!(!skipped("Wrold"));
    }

    /// On Windows the system checker is asked: a plain typo is marked and
    /// has spellings to offer; correct words are not marked.
    #[cfg(windows)]
    #[test]
    fn the_system_checker_marks_a_typo() {
        let found = check("This sentense is fine.");
        if found.is_empty() {
            // No checker for any language on this machine.
            return;
        }
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(&"This sentense is fine."[found[0].range.clone()], "sentense");
        assert!(suggest("sentense", 5).iter().any(|s| s == "sentence"));
    }
}
