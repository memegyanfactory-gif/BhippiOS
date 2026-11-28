//! Removing secrets from text: tokens, keys, passwords and email
//! addresses. The log file and the diagnostics zip use it, and so does the
//! brain (nothing secret is ever remembered).

/// What a removed secret is replaced by.
pub const REDACTED: &str = "[redacted]";

/// Words in a setting name or `name=value` pair that mark a secret.
const SECRET_NAMES: [&str; 9] = [
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "api_key",
    "authorization",
    "credential",
    "cookie",
];

/// True when a setting or field name holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase().replace('-', "_");
    SECRET_NAMES.iter().any(|word| lower.contains(word))
        || lower == "key"
        || lower.ends_with("_key")
        || lower.ends_with(".key")
}

/// Well-known token prefixes (GitHub, OpenAI/Anthropic-style, Slack, Google).
const TOKEN_PREFIXES: [&str; 9] =
    ["ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AIza"];

fn is_uuid(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n)
        && word.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// True for a word that looks like a credential: a known token prefix, or
/// a long run of mixed letters and digits (UUIDs and paths are kept).
pub fn looks_like_token(word: &str) -> bool {
    if TOKEN_PREFIXES.iter().any(|p| word.starts_with(p) && word.len() >= p.len() + 12) {
        return true;
    }
    if word.len() < 32 || is_uuid(word) {
        return false;
    }
    let letters = word.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
    let allowed =
        word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '='));
    allowed && letters >= 8 && digits >= 4
}

/// Removes secrets from free text: values after secret-looking names
/// (`token=…`, `"apiKey": "…"`, `Authorization: Bearer …`) and anything
/// that looks like a token by itself.
pub fn redact(text: &str) -> String {
    text.lines().map(|line| redact_line(&redact_emails(line))).collect::<Vec<_>>().join("\n")
}

const EMAIL: &str = "[email]";

/// Email addresses replaced by `[email]` (an account named by its address
/// shows up in sign-in commands and messages).
pub fn redact_emails(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let local = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
    let domain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-');
    let mut out = String::with_capacity(line.len());
    // Everything before `copied` is in `out` already.
    let mut copied = 0;
    for at in (0..chars.len()).filter(|&i| chars[i] == '@') {
        if at < copied {
            continue;
        }
        let mut start = at;
        while start > copied && local(chars[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && domain(chars[end]) {
            end += 1;
        }
        // A trailing dot ends the sentence, not the address.
        while end > at + 1 && chars[end - 1] == '.' {
            end -= 1;
        }
        let host = &chars[at + 1..end];
        if start < at && host.contains(&'.') && host.first().is_some_and(|c| c.is_alphanumeric()) {
            out.extend(&chars[copied..start]);
            out.push_str(EMAIL);
            copied = end;
        }
    }
    out.extend(&chars[copied..]);
    out
}

fn redact_line(line: &str) -> String {
    // `name=value`, `name: value`, `"name": "value"` with a secret name.
    for sep in ['=', ':'] {
        if let Some(at) = line.find(sep) {
            let name = line[..at].trim().trim_matches(['"', '\'']);
            let plain =
                name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if !name.is_empty()
                && plain
                && is_secret_name(name)
                && !line[at + 1..].trim().is_empty()
            {
                return format!("{}{sep} {REDACTED}", &line[..at]);
            }
        }
    }
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    let mut after_bearer = false;
    let flush = |word: &mut String, out: &mut String, after_bearer: &mut bool| {
        if word.is_empty() {
            return;
        }
        if *after_bearer || looks_like_token(word) {
            out.push_str(REDACTED);
        } else if let Some((name, _)) = word.split_once('=')
            && is_secret_name(name)
        {
            // `?token=…` inside a URL.
            out.push_str(name);
            out.push('=');
            out.push_str(REDACTED);
        } else {
            out.push_str(word);
        }
        *after_bearer = word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic");
        word.clear();
    };
    for ch in line.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/' | '=' | '.') {
            word.push(ch);
        } else {
            flush(&mut word, &mut out, &mut after_bearer);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out, &mut after_bearer);
    out
}
