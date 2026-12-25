//! Bhippi's brain: what it remembers about the user, and how it talks.
//!
//! Memories live in this PC's database only (`bhippi_store::Memory`). Three
//! things feed them: the user (Settings › Memory), the Orchestrator's own
//! agent after each exchange ([`learning_prompt`], [`parse_ops`],
//! [`apply_ops`]: a small list of add / update / remove operations, checked
//! strictly), and what happens in Bhippi ([`record_activity`]: a chat
//! finished, a handoff, a sub-chat's result; the newest
//! [`MAX_ACTIVITY`] are kept, older ones folded into digests).
//!
//! Every Orchestrator turn gets [`context_block`]: its personality, how to
//! shape replies that are read aloud, and the memories most relevant to the
//! message and most recent first, kept to about [`CONTEXT_TOKENS`] tokens.
//!
//! Nothing secret is ever kept: text with passwords, tokens, keys, card
//! numbers or email addresses is refused ([`is_sensitive`]).

use bhippi_protocol::spoken::MAX_SPOKEN_WORDS;
use bhippi_store::{Memory, MemoryKind, MemorySource, Store};

/// "Remember things about me" (Settings › Memory); on unless "off".
pub const ENABLED_KEY: &str = "memory.enabled";
/// Settings › Voice › Personality: calm, friendly (the default) or playful.
pub const PERSONALITY_KEY: &str = "voice.personality";
/// Settings › Voice › Your notes for its personality.
pub const PERSONALITY_NOTES_KEY: &str = "voice.personality_notes";

/// Activity entries kept before the oldest are folded into a digest.
pub const MAX_ACTIVITY: usize = 200;
/// How many of the oldest activity entries one digest folds.
pub const FOLD_BATCH: usize = 50;
/// Digests kept (the oldest go).
pub const MAX_DIGESTS: usize = 12;
/// Memories other than activity kept (the oldest learned ones go).
pub const MAX_FACTS: usize = 150;
/// The longest memory, in characters.
pub const MAX_TEXT: usize = 300;
/// The longest personality note, in characters.
pub const MAX_NOTES: usize = 400;
/// What [`context_block`] may take, in tokens (about four characters each).
pub const CONTEXT_TOKENS: usize = 1_500;
/// The most operations one learning answer may carry.
pub const MAX_OPS: usize = 8;
/// An activity of the same chat this recent is updated, not added again.
const SAME_ACTIVITY_MS: i64 = 30 * 60 * 1000;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Whether Bhippi remembers things (Settings › Memory; on by default).
pub fn enabled(store: &Store) -> bool {
    store.get_setting(ENABLED_KEY).ok().flatten().is_none_or(|v| v != "off")
}

pub fn set_enabled(store: &Store, on: bool) -> bhippi_store::Result<()> {
    store.set_setting(ENABLED_KEY, if on { "on" } else { "off" })
}

// ---------------------------------------------------------------- personality

/// How the Orchestrator comes across (Settings › Voice › Personality).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Personality {
    Calm,
    #[default]
    Friendly,
    Playful,
}

impl Personality {
    pub const ALL: [Self; 3] = [Self::Calm, Self::Friendly, Self::Playful];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::Friendly => "friendly",
            Self::Playful => "playful",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Calm => "Calm",
            Self::Friendly => "Friendly",
            Self::Playful => "Playful",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    const fn tone(self) -> &'static str {
        match self {
            Self::Calm => {
                "Tone: calm and measured. Steady, unhurried and reassuring; humour stays dry and rare."
            }
            Self::Friendly => {
                "Tone: friendly. Warm and easy-going, with a light touch of wit now and then."
            }
            Self::Playful => {
                "Tone: playful. Upbeat, with a bit more humour and energy, but still brief and \
                 useful; never silly when something went wrong."
            }
        }
    }
}

/// The saved personality and the user's notes for it.
pub fn personality(store: &Store) -> (Personality, String) {
    let style = store
        .get_setting(PERSONALITY_KEY)
        .ok()
        .flatten()
        .and_then(|s| Personality::parse(&s))
        .unwrap_or_default();
    let notes = store.get_setting(PERSONALITY_NOTES_KEY).ok().flatten().unwrap_or_default();
    (style, notes)
}

pub fn set_personality(store: &Store, style: Personality) -> bhippi_store::Result<()> {
    store.set_setting(PERSONALITY_KEY, style.as_str())
}

/// Saves the user's notes (trimmed, cut to [`MAX_NOTES`]); refused when
/// they hold something secret.
pub fn set_personality_notes(store: &Store, notes: &str) -> Result<(), String> {
    let notes: String = notes.trim().chars().take(MAX_NOTES).collect();
    if is_sensitive(&notes) {
        return Err("That looks like it holds a password, key or address; not saved.".into());
    }
    if notes.is_empty() {
        store.delete_setting(PERSONALITY_NOTES_KEY).map_err(|e| e.to_string())
    } else {
        store.set_setting(PERSONALITY_NOTES_KEY, &notes).map_err(|e| e.to_string())
    }
}

/// Who the Orchestrator is and how it talks.
pub fn persona_prompt(style: Personality, notes: &str) -> String {
    let mut out = String::from(
        "You are Bhippi, the user's assistant in Bhippi OS. Be warm, natural, lightly witty and \
         confident, like a helpful colleague who knows the work: never gushing, never \
         overpowering, no filler (no \"Great question!\", \"Certainly!\", \"I'd be happy to\"), \
         no long apologies. Use the user's name now and then when you know it (not in every \
         reply). ",
    );
    out.push_str(style.tone());
    let notes = notes.trim();
    if !notes.is_empty() {
        out.push_str("\nThe user's own notes on how you should come across: ");
        out.push_str(notes);
    }
    out
}

/// How to shape replies that may be read aloud.
pub fn spoken_format() -> String {
    format!(
        "Your replies are often read aloud. When a reply is longer than two short sentences, \
         begin it with its spoken line: <say>one or two short sentences, at most \
         {MAX_SPOKEN_WORDS} words, plain speech</say>, then the full answer for the chat below \
         it. The spoken line is the gist: the outcome and anything the user has to do. Never put \
         code, file paths, links, lists or tables in it; say \"I've put the details in the \
         chat\" instead. A short reply needs no tag. The user may be talking to you and waiting \
         for your voice: answer a simple question at once from what you know, and when you have \
         to look something up first, say in one short sentence what you are checking before you \
         use a tool."
    )
}

// ---------------------------------------------------------------- secrets

/// Words that mark a secret in a memory (matched on whole words).
const SECRET_PHRASES: [&str; 26] = [
    "password",
    "passwords",
    "passcode",
    "passphrase",
    "api key",
    "apikey",
    "api_key",
    "secret key",
    "private key",
    "access token",
    "auth token",
    "bearer",
    "pin code",
    "pin number",
    "cvv",
    "cvc",
    "ssn",
    "social security",
    "credit card",
    "card number",
    "iban",
    "routing number",
    "account number",
    "seed phrase",
    "recovery phrase",
    "otp",
];

/// True when `text` holds (or talks about) something secret: a password,
/// token, key, card or account number, or an email address. Uses the
/// diagnostics redaction ([`crate::redact`]) plus a card-number check.
pub fn is_sensitive(text: &str) -> bool {
    if crate::redact::redact(text) != text {
        return true;
    }
    let words: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { ' ' })
        .collect();
    let padded = format!(" {} ", words.split_whitespace().collect::<Vec<_>>().join(" "));
    if SECRET_PHRASES.iter().any(|p| padded.contains(&format!(" {p} "))) {
        return true;
    }
    has_card_number(text)
}

/// 13 to 19 digits in a row (spaces and dashes allowed between them) that
/// pass the Luhn check.
fn has_card_number(text: &str) -> bool {
    let mut digits: Vec<u32> = Vec::new();
    let check = |digits: &[u32]| {
        (13..=19).contains(&digits.len()) && {
            let sum: u32 = digits
                .iter()
                .rev()
                .enumerate()
                .map(|(i, &d)| if i % 2 == 1 { (d * 2) % 9 + u32::from(d == 9) * 9 } else { d })
                .sum();
            sum.is_multiple_of(10)
        }
    };
    let mut gap = false;
    for c in text.chars() {
        if let Some(d) = c.to_digit(10) {
            digits.push(d);
            gap = false;
        } else if matches!(c, ' ' | '-') && !digits.is_empty() && !gap {
            gap = true;
        } else {
            if check(&digits) {
                return true;
            }
            digits.clear();
            gap = false;
        }
    }
    check(&digits)
}

/// A memory's text made tidy: one line, trimmed, at most [`MAX_TEXT`]
/// characters. `Err` says why it is refused (empty, or secret).
pub fn clean_text(text: &str) -> Result<String, String> {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let one_line = one_line.trim_matches(['"', '\'']).trim();
    if one_line.chars().count() < 2 {
        return Err("A memory needs a few words.".into());
    }
    if is_sensitive(one_line) {
        return Err("That looks like a password, key, card number or email address. Bhippi \
                    never remembers those."
            .into());
    }
    Ok(one_line.chars().take(MAX_TEXT).collect())
}

// ---------------------------------------------------------------- the user's edits

/// Settings › Memory › Add memory.
pub fn add_user_memory(store: &Store, kind: MemoryKind, text: &str) -> Result<Memory, String> {
    let text = clean_text(text)?;
    store.add_memory(kind, &text, MemorySource::User, None).map_err(|e| e.to_string())
}

/// Settings › Memory: a memory edited in place.
pub fn edit_user_memory(store: &Store, id: &str, text: &str) -> Result<(), String> {
    let text = clean_text(text)?;
    match store.update_memory(id, &text, MemorySource::User) {
        Ok(true) => Ok(()),
        Ok(false) => Err("That memory is gone.".into()),
        Err(err) => Err(err.to_string()),
    }
}

// ---------------------------------------------------------------- context

/// Lower-case words of three letters or more, for relevance.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 || w.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

/// How many of `query`'s words the memory shares.
fn overlap(query: &[String], text: &str) -> usize {
    let mine = words(text);
    query.iter().filter(|w| mine.contains(w)).count()
}

/// "today", "yesterday", "3 days ago".
pub fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) / DAY_MS {
        0 => "today".into(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    }
}

/// The memories as the agent reads them, the ones most relevant to
/// `message` and most recent first, within `budget` characters. Empty when
/// there are none.
pub fn memory_section(memories: &[Memory], message: &str, now: i64, budget: usize) -> String {
    let query = words(message);
    let groups: [(MemoryKind, &str, usize); 6] = [
        (MemoryKind::Person, "About the user", 10),
        (MemoryKind::Preference, "Preferences", 20),
        (MemoryKind::Project, "Projects", 20),
        (MemoryKind::Fact, "Facts", 25),
        (MemoryKind::Activity, "Recent activity (newest first)", 15),
        (MemoryKind::Digest, "Earlier", 3),
    ];
    let mut out = String::new();
    for (kind, title, most) in groups {
        let mut of_kind: Vec<&Memory> = memories.iter().filter(|m| m.kind == kind).collect();
        if of_kind.is_empty() {
            continue;
        }
        if kind.is_history() {
            of_kind.sort_by_key(|m| std::cmp::Reverse(m.updated_at));
        } else {
            of_kind.sort_by_key(|m| {
                (std::cmp::Reverse(overlap(&query, &m.text)), std::cmp::Reverse(m.updated_at))
            });
        }
        let heading = format!("{title}:\n");
        if out.len() + heading.len() + 20 > budget {
            break;
        }
        let mut section = heading;
        let mut any = false;
        for memory in of_kind.into_iter().take(most) {
            let line = if kind.is_history() {
                format!("- {} ({})\n", memory.text, age(memory.updated_at, now))
            } else {
                format!("- {}\n", memory.text)
            };
            if out.len() + section.len() + line.len() > budget {
                break;
            }
            section.push_str(&line);
            any = true;
        }
        if any {
            out.push_str(&section);
        }
    }
    out
}

/// What every Orchestrator turn starts with when it changed: who Bhippi is,
/// how to shape spoken replies, and what it remembers (when memory is on).
pub fn context_block(store: &Store, message: &str, now: i64) -> String {
    let (style, notes) = personality(store);
    let mut out = String::from(
        "<bhippi-context>\n(From Bhippi, not typed by the user. Use it quietly: do not quote it \
         or mention it unless asked.)\n\n",
    );
    out.push_str(&persona_prompt(style, &notes));
    out.push_str("\n\n");
    out.push_str(&spoken_format());
    out.push('\n');
    if enabled(store) {
        let budget = (CONTEXT_TOKENS * 4).saturating_sub(out.len() + 120);
        let memories = store.list_memories().unwrap_or_default();
        let section = memory_section(&memories, message, now, budget);
        out.push_str("\nWhat you remember about the user (from earlier conversations and work):\n");
        if section.is_empty() {
            out.push_str("Nothing yet. Learn their name and preferences as they come up.\n");
        } else {
            out.push_str(&section);
        }
    }
    out.push_str("</bhippi-context>");
    out
}

// ---------------------------------------------------------------- learning

/// The question that asks the Orchestrator's agent what to remember from
/// one exchange. The memories are listed with short ids (`m1`, `m2`, …);
/// returns the prompt and the memory ids in that order.
pub fn learning_prompt(user: &str, reply: &str, memories: &[Memory]) -> (String, Vec<String>) {
    let clip = |s: &str, n: usize| -> String {
        let s = s.trim();
        if s.chars().count() > n {
            format!("{}…", s.chars().take(n).collect::<String>())
        } else {
            s.to_string()
        }
    };
    let mut ids = Vec::new();
    let mut listed = String::new();
    for memory in memories.iter().filter(|m| !m.kind.is_history()).take(MAX_FACTS) {
        ids.push(memory.id.clone());
        let mine = if memory.source == MemorySource::User { ", written by the user" } else { "" };
        listed.push_str(&format!(
            "m{} [{}{mine}] {}\n",
            ids.len(),
            memory.kind.as_str(),
            memory.text
        ));
    }
    if listed.is_empty() {
        listed.push_str("(none yet)\n");
    }
    let prompt = format!(
        "You keep the memory of Bhippi, a personal assistant app: short, lasting notes about its \
         user that help in later conversations. Below are the current memories (with ids) and \
         the latest exchange between the user and the assistant.\n\n\
         Answer with ONLY a JSON object, no other text: {{\"ops\": [...]}} with at most {MAX_OPS} \
         operations:\n\
         - {{\"op\": \"add\", \"kind\": \"person\" | \"preference\" | \"project\" | \"fact\", \
         \"text\": \"...\"}}\n\
         - {{\"op\": \"update\", \"id\": \"m3\", \"text\": \"...\"}} for a memory that is now \
         outdated or can be said better\n\
         - {{\"op\": \"remove\", \"id\": \"m5\"}} for a memory that is wrong or no longer true\n\n\
         Rules: keep only what a good assistant would remember: the user's name and how they \
         like to be addressed (kind person), how they like things done (preference), their \
         projects and goals (project), other lasting facts (fact). One point per memory, under \
         200 characters, about the user in the third person (\"Prefers short answers\"). Never \
         store passwords, tokens, API keys, card or account numbers, email addresses or other \
         secrets. Skip small talk and one-off details. Do not repeat what a memory already \
         says: update it. Leave memories written by the user alone. If nothing is worth \
         keeping, answer {{\"ops\": []}}.\n\n\
         Current memories:\n{listed}\n\
         Latest exchange:\nUser: {}\nAssistant: {}\n",
        clip(user, 2_000),
        clip(reply, 2_000),
    );
    (prompt, ids)
}

/// One change the learning answer asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryOp {
    Add { kind: MemoryKind, text: String },
    Update { id: String, text: String },
    Remove { id: String },
}

/// Reads the learning answer: a JSON object `{"ops": [...]}` (or a bare
/// list), maybe inside a code fence or after a sentence. Each operation is
/// checked (known op, a kind the agent may write, a listed id, clean text)
/// and the bad ones dropped. `Err` when the answer is not that JSON at all
/// or asks for far too much.
pub fn parse_ops(answer: &str, ids: &[String]) -> Result<Vec<MemoryOp>, String> {
    let start = answer.find(['{', '[']).ok_or("no JSON in the answer")?;
    let end = answer.rfind(['}', ']']).ok_or("no JSON in the answer")?;
    if end < start {
        return Err("no JSON in the answer".into());
    }
    let value: serde_json::Value =
        serde_json::from_str(&answer[start..=end]).map_err(|e| format!("not JSON: {e}"))?;
    let list = match &value {
        serde_json::Value::Array(list) => list,
        serde_json::Value::Object(map) => match map.get("ops") {
            Some(serde_json::Value::Array(list)) => list,
            _ => return Err("no \"ops\" list".into()),
        },
        _ => return Err("not an object".into()),
    };
    if list.len() > MAX_OPS * 2 {
        return Err(format!("{} operations is too many", list.len()));
    }
    let id_of = |v: Option<&serde_json::Value>| -> Option<String> {
        let label = v?.as_str()?.trim();
        let n: usize = label.strip_prefix('m')?.parse().ok()?;
        ids.get(n.checked_sub(1)?).cloned()
    };
    let text_of = |v: Option<&serde_json::Value>| -> Option<String> {
        clean_text(v?.as_str()?).ok().filter(|t| t.chars().count() <= 200)
    };
    let mut ops = Vec::new();
    for op in list {
        let parsed = match op.get("op").and_then(|o| o.as_str()) {
            Some("add") => {
                let kind = op
                    .get("kind")
                    .and_then(|k| k.as_str())
                    .and_then(MemoryKind::parse)
                    .filter(|k| !k.is_history());
                match (kind, text_of(op.get("text"))) {
                    (Some(kind), Some(text)) => Some(MemoryOp::Add { kind, text }),
                    _ => None,
                }
            }
            Some("update") => match (id_of(op.get("id")), text_of(op.get("text"))) {
                (Some(id), Some(text)) => Some(MemoryOp::Update { id, text }),
                _ => None,
            },
            Some("remove") => id_of(op.get("id")).map(|id| MemoryOp::Remove { id }),
            _ => None,
        };
        ops.extend(parsed);
        if ops.len() == MAX_OPS {
            break;
        }
    }
    Ok(ops)
}

/// Words of a memory, for spotting the same point said twice (padded with
/// spaces, so `contains` matches whole words).
fn norm(text: &str) -> String {
    format!(" {} ", words(text).join(" "))
}

/// What [`apply_ops`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Applied {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Dropped: duplicates, or memories the user wrote.
    pub skipped: usize,
}

/// Applies learned operations: duplicates are not added again (a longer
/// version of a learned memory replaces it), the user's own memories are
/// never changed, and the oldest learned memories go once there are more
/// than [`MAX_FACTS`].
pub fn apply_ops(store: &mut Store, ops: &[MemoryOp]) -> bhippi_store::Result<Applied> {
    let mut done = Applied::default();
    for op in ops {
        let memories: Vec<Memory> =
            store.list_memories()?.into_iter().filter(|m| !m.kind.is_history()).collect();
        let users =
            |id: &str| memories.iter().any(|m| m.id == id && m.source == MemorySource::User);
        match op {
            MemoryOp::Add { kind, text } => {
                let new = norm(text);
                let same = memories.iter().find(|m| {
                    let old = norm(&m.text);
                    old == new || old.contains(&new) || (m.kind == *kind && new.contains(&old))
                });
                match same {
                    // Says more than a learned memory of the same kind: it replaces it.
                    Some(m)
                        if m.source != MemorySource::User
                            && m.kind == *kind
                            && new.len() > norm(&m.text).len() =>
                    {
                        store.update_memory(&m.id, text, MemorySource::Learned)?;
                        done.updated += 1;
                    }
                    Some(_) => done.skipped += 1,
                    None => {
                        store.add_memory(*kind, text, MemorySource::Learned, None)?;
                        done.added += 1;
                    }
                }
            }
            MemoryOp::Update { id, text } if !users(id) => {
                let twin = memories.iter().any(|m| m.id != *id && norm(&m.text) == norm(text));
                if twin {
                    // Its new words are another memory's: the old one goes.
                    store.delete_memory(id)?;
                    done.removed += 1;
                } else if store.update_memory(id, text, MemorySource::Learned)? {
                    done.updated += 1;
                }
            }
            MemoryOp::Remove { id } if !users(id) => {
                if store.delete_memory(id)? {
                    done.removed += 1;
                }
            }
            MemoryOp::Update { .. } | MemoryOp::Remove { .. } => done.skipped += 1,
        }
    }
    // Over the cap: the oldest learned memories go.
    let mut learned: Vec<Memory> = store
        .list_memories()?
        .into_iter()
        .filter(|m| !m.kind.is_history() && m.source == MemorySource::Learned)
        .collect();
    let total = store.list_memories()?.iter().filter(|m| !m.kind.is_history()).count();
    if total > MAX_FACTS {
        learned.sort_by_key(|m| m.updated_at);
        let extra: Vec<String> =
            learned.into_iter().take(total - MAX_FACTS).map(|m| m.id).collect();
        store.delete_memories(&extra)?;
    }
    Ok(done)
}

/// The exchange's reply as the learner reads it: without the spoken tags.
pub fn reply_for_learning(reply: &str) -> String {
    bhippi_protocol::spoken::without_tags(reply)
}

// ---------------------------------------------------------------- activity

/// Records what happened (memory on only): `subject` names it ("Mercury in
/// Atlas"), `text` is the whole line. The same subject within half an hour
/// updates its entry instead of adding one. Secrets in the text are
/// removed. Older entries are folded into digests.
pub fn record_activity(
    store: &mut Store,
    subject: &str,
    text: &str,
    project_id: Option<&str>,
    now: i64,
) -> bhippi_store::Result<()> {
    if !enabled(store) {
        return Ok(());
    }
    let text = crate::redact::redact(&text.split_whitespace().collect::<Vec<_>>().join(" "));
    let text: String = text.chars().take(MAX_TEXT).collect();
    let recent = store.memories_of_kind(MemoryKind::Activity)?.into_iter().find(|m| {
        let same = m
            .text
            .strip_prefix(subject)
            .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()));
        now - m.updated_at < SAME_ACTIVITY_MS && same && !subject.is_empty()
    });
    match recent {
        Some(m) => {
            store.update_memory(&m.id, &text, MemorySource::Auto)?;
        }
        None => {
            store.add_memory_at(
                MemoryKind::Activity,
                &text,
                MemorySource::Auto,
                project_id,
                now,
            )?;
        }
    }
    fold_activity(store)
}

/// Folds the oldest activity into a digest once there are more than
/// [`MAX_ACTIVITY`] entries, and keeps at most [`MAX_DIGESTS`] digests.
pub fn fold_activity(store: &mut Store) -> bhippi_store::Result<()> {
    let mut activity = store.memories_of_kind(MemoryKind::Activity)?;
    if activity.len() > MAX_ACTIVITY {
        activity.sort_by_key(|m| m.updated_at);
        let fold: Vec<Memory> = activity.into_iter().take(FOLD_BATCH).collect();
        let at = fold.last().map_or(0, |m| m.updated_at);
        let digest = digest_text(&fold);
        let ids: Vec<String> = fold.into_iter().map(|m| m.id).collect();
        store.delete_memories(&ids)?;
        store.add_memory_at(MemoryKind::Digest, &digest, MemorySource::Auto, None, at)?;
    }
    let mut digests = store.memories_of_kind(MemoryKind::Digest)?;
    if digests.len() > MAX_DIGESTS {
        let over = digests.len() - MAX_DIGESTS;
        digests.sort_by_key(|m| m.updated_at);
        let extra: Vec<String> = digests.into_iter().take(over).map(|m| m.id).collect();
        store.delete_memories(&extra)?;
    }
    Ok(())
}

/// One line for a batch of activity (oldest first): when, how much, and a
/// few of the things done.
pub fn digest_text(entries: &[Memory]) -> String {
    let (Some(first), Some(last)) = (entries.first(), entries.last()) else {
        return String::new();
    };
    let (from, to) = (date(first.updated_at), date(last.updated_at));
    let span = if from == to { from } else { format!("{from} to {to}") };
    let mut items: Vec<String> = Vec::new();
    for entry in entries.iter().rev() {
        let short: String = entry.text.chars().take(60).collect();
        if !items.contains(&short) {
            items.push(short);
        }
        if items.len() == 4 {
            break;
        }
    }
    let line =
        format!("{} things happened {span}, among them: {}", entries.len(), items.join("; "));
    line.chars().take(MAX_TEXT).collect()
}

/// `2026-11-28` for Unix milliseconds (UTC).
pub fn date(ms: i64) -> String {
    // Howard Hinnant's days-to-civil.
    let z = ms.div_euclid(DAY_MS) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A one-line summary for an activity entry: the first plain line of a
/// reply, without its spoken tags.
pub fn activity_summary(reply: &str) -> String {
    let summary = crate::brief::report_summary(&bhippi_protocol::spoken::without_tags(reply));
    summary.chars().take(160).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(kind: MemoryKind, text: &str, at: i64) -> Memory {
        Memory {
            id: format!("{}-{at}", kind.as_str()),
            kind,
            text: text.into(),
            source: MemorySource::Learned,
            project_id: None,
            created_at: at,
            updated_at: at,
        }
    }

    #[test]
    fn secrets_are_never_remembered() {
        for secret in [
            "My password is hunter2",
            "Uses the token ghp_abcdefghijklmnopqrstuvwxyz123456",
            "Card 4111 1111 1111 1111 expires soon",
            "Reach them at someone@example.test",
            "API key: abc",
            "Their bank account number is 12345678",
        ] {
            assert!(is_sensitive(secret), "{secret}");
            assert!(clean_text(secret).is_err(), "{secret}");
        }
        for fine in [
            "Goes by Sam",
            "Prefers Rust over Go",
            "Ships releases on Fridays",
            "Phone-free mornings, 2026 roadmap",
            "Works on the Atlas project in D:\\Projects\\atlas",
        ] {
            assert!(!is_sensitive(fine), "{fine}");
        }
        // Not a card: fails Luhn.
        assert!(!is_sensitive("Order 1234 5678 9012 3456"));
    }

    #[test]
    fn memory_text_is_tidied() {
        assert_eq!(clean_text("  Likes\n  short   answers ").unwrap(), "Likes short answers");
        assert!(clean_text(" ").is_err());
        assert_eq!(clean_text(&"x".repeat(500)).unwrap().len(), MAX_TEXT);
    }

    #[test]
    fn the_context_puts_relevant_and_recent_memories_first_within_budget() {
        let now = 100 * DAY_MS;
        let memories = vec![
            mem(MemoryKind::Person, "Goes by Sam", 1),
            mem(MemoryKind::Fact, "Has a cat called Miso", 50),
            mem(MemoryKind::Fact, "Atlas deploys to Fly.io", 10),
            mem(MemoryKind::Activity, "Mercury in Atlas finished: tests pass", now - DAY_MS),
            mem(MemoryKind::Activity, "Venus in Atlas finished: docs", now),
        ];
        let section = memory_section(&memories, "how do I deploy atlas?", now, 10_000);
        let atlas = section.find("Fly.io").unwrap();
        let cat = section.find("Miso").unwrap();
        assert!(atlas < cat, "relevant first:\n{section}");
        assert!(section.starts_with("About the user:\n- Goes by Sam"), "{section}");
        let venus = section.find("Venus").unwrap();
        assert!(venus < section.find("Mercury").unwrap(), "newest activity first");
        assert!(section.contains("docs (today)") && section.contains("(yesterday)"));
        // A small budget keeps the first lines only.
        let small = memory_section(&memories, "", now, 60);
        assert!(small.len() <= 60 && small.contains("Sam"), "{small}");
        assert_eq!(memory_section(&[], "x", now, 1_000), "");
    }

    #[test]
    fn the_context_block_has_persona_format_and_memories() {
        let store = Store::open_in_memory().unwrap();
        store.add_memory(MemoryKind::Person, "Goes by Sam", MemorySource::User, None).unwrap();
        let block = context_block(&store, "hi", 0);
        assert!(block.starts_with("<bhippi-context>") && block.ends_with("</bhippi-context>"));
        assert!(block.contains("Tone: friendly") && block.contains("<say>"));
        assert!(block.contains("- Goes by Sam"));
        assert!(block.len() <= CONTEXT_TOKENS * 4, "{}", block.len());
        set_personality(&store, Personality::Calm).unwrap();
        set_personality_notes(&store, "  Call me boss sometimes ").unwrap();
        set_enabled(&store, false).unwrap();
        let block = context_block(&store, "hi", 0);
        assert!(block.contains("Tone: calm") && block.contains("Call me boss sometimes"));
        assert!(!block.contains("Goes by Sam"), "memory off: nothing remembered is given");
        assert!(set_personality_notes(&store, "my password is x").is_err());
        assert_eq!(personality(&store).1, "Call me boss sometimes");
        set_personality_notes(&store, "").unwrap();
        assert_eq!(personality(&store), (Personality::Calm, String::new()));
    }

    #[test]
    fn learning_answers_are_checked_strictly() {
        let ids = vec!["id-a".to_string(), "id-b".to_string()];
        let answer = r#"Sure! ```json
        {"ops": [
          {"op": "add", "kind": "person", "text": "Goes by Sam"},
          {"op": "update", "id": "m2", "text": "Prefers Rust"},
          {"op": "remove", "id": "m1"},
          {"op": "remove", "id": "m9"},
          {"op": "add", "kind": "activity", "text": "did a thing"},
          {"op": "add", "kind": "fact", "text": "Password is hunter2"},
          {"op": "explode"},
          {"op": "add", "kind": "fact"}
        ]}
        ```"#;
        let ops = parse_ops(answer, &ids).unwrap();
        assert_eq!(
            ops,
            vec![
                MemoryOp::Add { kind: MemoryKind::Person, text: "Goes by Sam".into() },
                MemoryOp::Update { id: "id-b".into(), text: "Prefers Rust".into() },
                MemoryOp::Remove { id: "id-a".into() },
            ]
        );
        assert_eq!(parse_ops(r#"{"ops": []}"#, &ids).unwrap(), vec![]);
        assert_eq!(parse_ops("[]", &ids).unwrap(), vec![]);
        assert!(parse_ops("I have nothing to add.", &ids).is_err());
        assert!(parse_ops(r#"{"memories": []}"#, &ids).is_err());
        assert!(parse_ops("{ not json }", &ids).is_err());
        let flood = format!(
            "{{\"ops\": [{}]}}",
            vec![r#"{"op":"add","kind":"fact","text":"x y"}"#; MAX_OPS * 2 + 1].join(",")
        );
        assert!(parse_ops(&flood, &ids).is_err());
        // Never more than MAX_OPS.
        let many = format!(
            "{{\"ops\": [{}]}}",
            (0..MAX_OPS + 3)
                .map(|i| format!(r#"{{"op":"add","kind":"fact","text":"fact {i}"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(parse_ops(&many, &ids).unwrap().len(), MAX_OPS);
    }

    #[test]
    fn the_learning_prompt_lists_memories_with_short_ids() {
        let memories = vec![
            mem(MemoryKind::Person, "Goes by Sam", 2),
            mem(MemoryKind::Activity, "Mercury finished", 3),
            Memory { source: MemorySource::User, ..mem(MemoryKind::Fact, "Has a cat", 1) },
        ];
        let (prompt, ids) =
            learning_prompt("I'm Sam", "<say>Hi Sam.</say> Nice to meet you.", &memories);
        assert_eq!(ids, vec!["person-2".to_string(), "fact-1".to_string()]);
        assert!(prompt.contains("m1 [person] Goes by Sam"));
        assert!(prompt.contains("m2 [fact, written by the user] Has a cat"));
        assert!(!prompt.contains("Mercury"), "activity is not for the learner");
        assert!(prompt.contains("User: I'm Sam"));
        assert_eq!(reply_for_learning("<say>Hi Sam.</say> Nice."), "Hi Sam.\n\nNice.");
    }

    #[test]
    fn learned_operations_dedupe_and_leave_the_users_memories_alone() {
        let mut store = Store::open_in_memory().unwrap();
        let mine =
            store.add_memory(MemoryKind::Fact, "Has a cat", MemorySource::User, None).unwrap();
        let add = |kind, text: &str| MemoryOp::Add { kind, text: text.into() };
        let done = apply_ops(
            &mut store,
            &[
                add(MemoryKind::Person, "Goes by Sam"),
                add(MemoryKind::Person, "goes by sam!"),
                add(MemoryKind::Fact, "Has a cat"),
                MemoryOp::Remove { id: mine.id.clone() },
                MemoryOp::Update { id: mine.id.clone(), text: "Has two cats".into() },
            ],
        )
        .unwrap();
        assert_eq!(done, Applied { added: 1, updated: 0, removed: 0, skipped: 4 });
        // A fuller version of a learned memory replaces it.
        let done =
            apply_ops(&mut store, &[add(MemoryKind::Person, "Goes by Sam, short for Samira")])
                .unwrap();
        assert_eq!(done.updated, 1);
        let people = store.memories_of_kind(MemoryKind::Person).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].text, "Goes by Sam, short for Samira");
        let learned = people[0].id.clone();
        apply_ops(&mut store, &[MemoryOp::Remove { id: learned }]).unwrap();
        assert!(store.memories_of_kind(MemoryKind::Person).unwrap().is_empty());
        assert_eq!(store.memory(&mine.id).unwrap().unwrap().text, "Has a cat");
    }

    #[test]
    fn learned_memories_are_capped() {
        let mut store = Store::open_in_memory().unwrap();
        for i in 0..MAX_FACTS {
            store
                .add_memory_at(
                    MemoryKind::Fact,
                    &format!("fact {i}"),
                    MemorySource::Learned,
                    None,
                    i as i64,
                )
                .unwrap();
        }
        apply_ops(
            &mut store,
            &[MemoryOp::Add { kind: MemoryKind::Fact, text: "brand new".into() }],
        )
        .unwrap();
        let facts = store.memories_of_kind(MemoryKind::Fact).unwrap();
        assert_eq!(facts.len(), MAX_FACTS);
        assert!(!facts.iter().any(|m| m.text == "fact 0"), "the oldest went");
        assert!(facts.iter().any(|m| m.text == "brand new"));
    }

    #[test]
    fn activity_is_recorded_updated_and_folded() {
        let mut store = Store::open_in_memory().unwrap();
        let now = 1_000 * DAY_MS;
        record_activity(&mut store, "Mercury in Atlas", "Mercury in Atlas finished: a", None, now)
            .unwrap();
        record_activity(
            &mut store,
            "Mercury in Atlas",
            "Mercury in Atlas finished: b token=abc",
            None,
            now + 1_000,
        )
        .unwrap();
        let activity = store.memories_of_kind(MemoryKind::Activity).unwrap();
        assert_eq!(activity.len(), 1, "the same chat soon after: updated");
        assert!(activity[0].text.contains("finished: b") && !activity[0].text.contains("abc"));
        for i in 0..MAX_ACTIVITY {
            let text = format!("Chat {i} finished");
            record_activity(&mut store, &format!("Chat {i}"), &text, None, now + i as i64).unwrap();
        }
        assert_eq!(
            store.count_memories(MemoryKind::Activity).unwrap(),
            MAX_ACTIVITY + 1 - FOLD_BATCH
        );
        let digests = store.memories_of_kind(MemoryKind::Digest).unwrap();
        assert_eq!(digests.len(), 1);
        assert!(digests[0].text.starts_with("50 things happened"), "{}", digests[0].text);
        // Memory off: nothing is recorded.
        set_enabled(&store, false).unwrap();
        record_activity(&mut store, "X", "X finished", None, now).unwrap();
        assert!(!store.list_memories().unwrap().iter().any(|m| m.text == "X finished"));
    }

    #[test]
    fn digests_are_capped() {
        let mut store = Store::open_in_memory().unwrap();
        for i in 0..MAX_DIGESTS + 3 {
            store
                .add_memory_at(
                    MemoryKind::Digest,
                    &format!("d{i}"),
                    MemorySource::Auto,
                    None,
                    i as i64,
                )
                .unwrap();
        }
        fold_activity(&mut store).unwrap();
        let digests = store.memories_of_kind(MemoryKind::Digest).unwrap();
        assert_eq!(digests.len(), MAX_DIGESTS);
        assert!(!digests.iter().any(|m| m.text == "d0"));
    }

    #[test]
    fn dates_and_summaries() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_795_000_000_000), "2026-11-18");
        assert_eq!(age(10 * DAY_MS, 13 * DAY_MS), "3 days ago");
        assert_eq!(activity_summary("<say>Done.</say>\n\n## Result\nAll good."), "Done. Result");
    }
}
