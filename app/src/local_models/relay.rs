//! A small door on this PC only, between OpenCode and the models:
//! `/m/<port>/v1/…` goes on to that model's server, `/o/<key>/…` to
//! another program's ([`super::others`]). A model that is not
//! loaded is loaded first, a model that cannot be is answered with the
//! reason in plain words, and the speed is read from the answers. When a chat
//! grows long, its oldest tool results are left out of what the model reads.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::{LocalModel, gguf, others, server};

/// Longest request head taken.
const HEAD_LIMIT: usize = 64 * 1024;
/// Longest request that is read before it goes on (pictures included).
const BODY_LIMIT: usize = 64 * 1024 * 1024;
/// What the model reads in place of an old tool result.
const LEFT_OUT: &str = "[This old result was left out to save room. Run the tool again if needed.]";
/// The end of an answer, where its numbers are.
const TAIL: usize = 16 * 1024;

/// The relay's port; it is opened on the first call. 0 when it cannot be.
pub fn port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| {
        let open = || -> std::io::Result<u16> {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            let port = listener.local_addr()?.port();
            std::thread::Builder::new().name("local-model-relay".into()).spawn(move || {
                for client in listener.incoming().flatten() {
                    std::thread::spawn(move || serve(client));
                }
            })?;
            Ok(port)
        };
        open().unwrap_or_else(|e| {
            crate::diagnostics::log(&format!("local model relay: {e}"));
            0
        })
    })
}

/// Answers of Bhippi's own server under way.
static UNDER_WAY: AtomicUsize = AtomicUsize::new(0);

struct Answering;

impl Answering {
    fn new() -> Self {
        UNDER_WAY.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        UNDER_WAY.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether the model is answering right now.
pub(super) fn answering() -> bool {
    UNDER_WAY.load(Ordering::Relaxed) > 0
}

fn serve(mut client: TcpStream) {
    let Some((head, mut rest)) = read_head(&mut client) else { return };
    let (to, mut head) = match route(&head) {
        Ok(found) => found,
        Err((status, why)) => return refuse(&mut client, status, why),
    };
    // Before the model is loaded: a client hears a refusal only when all it
    // sent was read.
    let complete = read_body(&mut client, &head, &mut rest);
    // 400 and not 503: OpenCode and Bhippi would try a 503 again and again.
    let upstream = match &to {
        // Right after an eject this gives the reason, so a request that was
        // cut off and sent again ends there.
        To::Own(model) => server::load_for_request(model).and_then(|()| {
            let gone = |_| format!("{} is not answering. Send the message again.", model.name);
            TcpStream::connect(("127.0.0.1", server::port(model))).map_err(gone)
        }),
        To::Other(other) => TcpStream::connect((other.host.as_str(), other.port)).map_err(|_| {
            others::look(other);
            others::not_there(other)
        }),
    };
    let upstream = match upstream {
        Ok(upstream) => upstream,
        Err(why) => return refuse(&mut client, "400 Bad Request", &why),
    };
    // From here on, so the model is not taken away while this gets ready.
    let _answering = matches!(to, To::Own(_)).then(Answering::new);
    let mut talk = None;
    if complete {
        let before = rest.len();
        if let Some(short) = lean(&rest, wants_short_ids(&to)) {
            rest = short;
        }
        if let To::Own(model) = &to
            && let Some(short) = shorten(&rest, server::context_for(model) as usize)
        {
            rest = short;
        }
        if matches!(to, To::Own(_))
            && let Some(short) = for_summary(&rest)
        {
            rest = short;
        }
        if rest.len() != before {
            head = with_length(&head, rest.len());
        }
        if let To::Own(model) = &to {
            talk = Talk::of(&rest);
            let context = u64::from(server::context_for(model));
            if let Some(talk) = &talk
                && let Some(tokens) = talks().too_long(model.id, talk, context)
            {
                crate::diagnostics::log(&format!(
                    "{}: a chat holds {tokens} of {context} tokens, asked for a summary",
                    model.name
                ));
                let why = format!(
                    "request ({tokens} tokens) exceeds the available context size ({context} \
                     tokens), with room kept for the answer"
                );
                return refuse(&mut client, "400 Bad Request", &why);
            }
        }
    }
    // For measuring what a request is made of: a folder to keep them in.
    if let Ok(folder) = std::env::var("BHIPPI_MODEL_REQUESTS") {
        let name = format!("{}.json", bhippi_protocol::now_ms());
        let _ = std::fs::write(std::path::Path::new(&folder).join(name), &rest);
    }
    if let Err(e) = pass(&mut client, upstream, &to, &head, &rest, talk) {
        crate::diagnostics::log(&format!("local model relay: {e}"));
    }
}

/// The request up to the empty line, and what came after it already.
fn read_head(client: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    client.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    let mut got = Vec::new();
    let mut buffer = [0; 8 * 1024];
    loop {
        let n = client.read(&mut buffer).ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&buffer[..n]);
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = got.split_off(at + 4);
            return Some((String::from_utf8(got).ok()?, rest));
        }
        if got.len() > HEAD_LIMIT {
            return None;
        }
    }
}

/// The length a request says its body has.
fn length(head: &str) -> Option<usize> {
    let mut headers = head.lines().filter_map(|h| h.split_once(':'));
    headers.find(|(name, _)| name.eq_ignore_ascii_case("content-length"))?.1.trim().parse().ok()
}

fn with_length(head: &str, length: usize) -> String {
    let mut out = String::with_capacity(head.len());
    for line in head.split_inclusive("\r\n") {
        if line.to_ascii_lowercase().starts_with("content-length:") {
            out.push_str(&format!("Content-Length: {length}\r\n"));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Reads the rest of the request's body into `body`. False when its length
/// is not known or it did not all come: then it is passed on as it is.
fn read_body(client: &mut TcpStream, head: &str, body: &mut Vec<u8>) -> bool {
    let Some(length) = length(head).filter(|l| *l <= BODY_LIMIT) else { return false };
    let mut buffer = [0; 64 * 1024];
    while body.len() < length {
        match client.read(&mut buffer) {
            Ok(n) if n > 0 => body.extend_from_slice(&buffer[..n]),
            _ => return false,
        }
    }
    body.len() == length
}

/// Bhippi tools a coding chat seldom needs. They are not described in every
/// request; `more_tools` still describes and runs them, as
/// [`super::SYSTEM`] says.
const LATER: [&str; 12] = [
    "bhippi_app_state",
    "bhippi_browser_console",
    "bhippi_browser_network",
    "bhippi_browser_tabs",
    "bhippi_chat_result",
    "bhippi_chat_status",
    "bhippi_game_status",
    "bhippi_handoff_create",
    "bhippi_subchat_list",
    "bhippi_subchat_result",
    "bhippi_subchat_status",
    "opencode_worktree_remove",
];

/// The request without what an open model has no use for: tools it can
/// reach another way, and standing advice that [`super::SYSTEM`] gives in
/// a few words. Strict chat templates get what they ask for: no two user
/// messages in a row and, with `short_ids`, ids of nine characters. The same
/// request always comes out the same, so what the model has read already
/// stays read.
fn lean(body: &[u8], short_ids: bool) -> Option<Vec<u8>> {
    let mut request: Value = serde_json::from_slice(body).ok()?;
    let mut changed = false;
    if let Some(tools) = request["tools"].as_array_mut() {
        let before = tools.len();
        tools.retain(|t| !t["function"]["name"].as_str().is_some_and(|n| LATER.contains(&n)));
        changed |= tools.len() != before;
    }
    let mut trim = |text: &mut Value| {
        if let Some(short) = text.as_str().and_then(without_advice) {
            *text = short.into();
            changed = true;
        }
    };
    let messages = request["messages"].as_array_mut()?;
    for message in messages.iter_mut().filter(|m| m["role"] == "user") {
        match message["content"].as_array_mut() {
            Some(parts) => {
                for text in parts.iter_mut().filter_map(|p| p.get_mut("text")) {
                    trim(text);
                }
            }
            None => trim(&mut message["content"]),
        }
    }
    // After the trimming, which goes by how each message begins.
    changed |= join_users(messages);
    changed |= short_ids && shorten_ids(messages);
    let (most, told) = tell_repeats(messages);
    changed |= told;
    if most >= ENOUGH {
        request["tool_choice"] = "none".into();
    }
    changed.then(|| request.to_string().into_bytes())
}

/// From the third time on a model hears that it did the same thing with the
/// same result; at the tenth it has to answer. Gemma 3 ran one script 33 times
/// (2026-12-29).
const SAID_AGAIN: usize = 3;
const ENOUGH: usize = 10;

/// Adds a word to every result that a call has given before since the user
/// last wrote. Gives back how often the newest one came, and whether a word
/// was added.
fn tell_repeats(messages: &mut [Value]) -> (usize, bool) {
    let mut calls: HashMap<String, String> = HashMap::new();
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let (mut newest, mut told) = (0, false);
    for message in messages {
        match message["role"].as_str() {
            Some("user") => {
                seen.clear();
                newest = 0;
            }
            Some("assistant") => {
                newest = 0;
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    if let Some(id) = call["id"].as_str() {
                        calls.insert(id.into(), call["function"].to_string());
                    }
                }
            }
            Some("tool") => {
                let call = message["tool_call_id"].as_str().and_then(|id| calls.get(id));
                let (Some(call), Some(result)) = (call, message["content"].as_str()) else {
                    continue;
                };
                let times = seen.entry((call.clone(), result.into())).or_default();
                *times += 1;
                newest = newest.max(*times);
                if *times >= SAID_AGAIN {
                    let note = format!(
                        "{result}\n\n[The same call gave the same result {times} times now. Do \
                         something else, or tell the user where you stand.]"
                    );
                    message["content"] = note.into();
                    told = true;
                }
            }
            _ => {}
        }
    }
    (newest, told)
}

/// Makes one message of user messages that follow each other, as after Stop:
/// many templates raise an error when the roles do not take turns.
fn join_users(messages: &mut Vec<Value>) -> bool {
    let before = messages.len();
    let mut joined: Vec<Value> = Vec::with_capacity(before);
    for message in messages.drain(..) {
        match joined.last_mut() {
            Some(last) if can_join(last, &message) => {
                let first = last["content"].take();
                last["content"] = join(first, message["content"].clone());
            }
            _ => joined.push(message),
        }
    }
    *messages = joined;
    messages.len() != before
}

fn can_join(first: &Value, next: &Value) -> bool {
    let user =
        |m: &Value| m["role"] == "user" && (m["content"].is_string() || m["content"].is_array());
    user(first) && user(next) && first["name"] == next["name"]
}

/// Two contents as one: text while both are, else a list of parts, with
/// every picture in its place.
fn join(first: Value, next: Value) -> Value {
    if let (Some(a), Some(b)) = (first.as_str(), next.as_str()) {
        let between = if a.is_empty() || b.is_empty() { "" } else { "\n\n" };
        return format!("{a}{between}{b}").into();
    }
    let parts = |content: Value| match content {
        Value::Array(parts) => parts,
        Value::String(text) if text.is_empty() => Vec::new(),
        text => vec![json!({ "type": "text", "text": text })],
    };
    let (mut all, next) = (parts(first), parts(next));
    // Templates put parts side by side with nothing between them.
    if let (Some(a), Some(b)) = (all.last_mut(), next.first())
        && b["type"] == "text"
        && a["type"] == "text"
        && let Some(text) = a["text"].as_str()
    {
        a["text"] = format!("{text}\n\n").into();
    }
    all.extend(next);
    all.into()
}

/// Gives every tool call and its result an id of nine letters and digits.
fn shorten_ids(messages: &mut [Value]) -> bool {
    let mut changed = false;
    let mut shorten = |id: Option<&mut Value>| {
        if let Some(id) = id
            && let Some(short) = id.as_str().and_then(short_id)
        {
            *id = short.into();
            changed = true;
        }
    };
    for message in messages {
        shorten(message.get_mut("tool_call_id"));
        let calls = message.get_mut("tool_calls").and_then(Value::as_array_mut);
        for call in calls.into_iter().flatten() {
            shorten(call.get_mut("id"));
        }
    }
    changed
}

/// Nine letters and digits that always stand for the same id. `None`: it is
/// like that already.
fn short_id(id: &str) -> Option<String> {
    const SIGNS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    if id.len() == 9 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let sum = Sha256::digest(id);
    Some(sum.iter().take(9).map(|b| char::from(SIGNS[usize::from(*b) % SIGNS.len()])).collect())
}

/// Whether the model's chat template refuses other ids. Its file is read
/// once; other programs prepare requests for their models themselves.
fn wants_short_ids(to: &To) -> bool {
    static KNOWN: LazyLock<Mutex<HashMap<&'static str, bool>>> = LazyLock::new(Mutex::default);
    let To::Own(model) = to else { return false };
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(wants) = known().get(model.id) {
        return *wants;
    }
    // No file: a server someone else started. It may come, so ask again.
    let Some(files) = super::files(model) else { return false };
    let wants = match gguf::read(&files.model) {
        Ok(file) => file.template.is_some_and(|t| asks_for_nine(&t)),
        Err(why) => {
            crate::diagnostics::log(&format!("{}: {why}", model.name));
            false
        }
    };
    known().insert(model.id, wants);
    wants
}

/// Mistral's older templates: `{%- if tool_call.id|length != 9 %}` and
/// "Tool call IDs should be alphanumeric strings with length 9!".
fn asks_for_nine(template: &str) -> bool {
    let text: String = template.to_lowercase().split_whitespace().collect();
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let after = ["length!=9", "length==9", "length9", "lengthof9", "exactly9"];
    let before = ["9characters", "9-character", "9alphanumeric"];
    after
        .iter()
        .any(|w| text.match_indices(w).any(|(at, _)| !digit(text[at + w.len()..].chars().next())))
        || before
            .iter()
            .any(|w| text.match_indices(w).any(|(at, _)| !digit(text[..at].chars().next_back())))
}

/// A message without the advice every agent gets. What was written for this
/// chat or project stays.
fn without_advice(text: &str) -> Option<String> {
    const OPEN: &str = "<bhippi-instructions>\n";
    const CLOSE: &str = "\n</bhippi-instructions>";
    let rest = text.strip_prefix(OPEN)?;
    let (advice, message) = rest.split_once(CLOSE)?;
    let mut own = advice.to_string();
    for known in [
        bhippi_adapters::PLAN_TEXT_GUIDE,
        bhippi_protocol::PLAN_GUIDANCE,
        bhippi_protocol::INTENT_GUIDANCE,
        bhippi_protocol::LONG_COMMAND_GUIDANCE,
        bhippi_core::peers::PEERS_GUIDANCE,
        bhippi_mcp::apps::GUIDANCE,
        bhippi_game::guidance::ONE_LINE,
        bhippi_video_tools::ONE_LINE,
    ] {
        own = own.replace(known, "");
    }
    if own == advice {
        return None;
    }
    let own: Vec<&str> = own.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect();
    Some(if own.is_empty() {
        message.trim_start().to_string()
    } else {
        format!("{OPEN}{}{CLOSE}{message}", own.join("\n\n"))
    })
}

/// The request with its oldest tool results left out, once the chat fills
/// more than 60% of the context. They go a quarter of the context at a time:
/// after each step the model reads the chat once more from there, and then
/// not again until the next step. `None`: nothing to leave out.
fn shorten(body: &[u8], context: usize) -> Option<Vec<u8>> {
    /// About how much text and JSON one token is.
    const TOKEN: usize = 3;
    /// Tool results this short stay: they cost nothing.
    const SHORT: usize = 400;
    let (full, step) = (context * TOKEN * 6 / 10, context * TOKEN / 4);
    // One result never takes more than a sixteenth of the context, nor more
    // than half a minute of reading.
    let one = (context * TOKEN / 16).clamp(6_000, 16_000);
    if body.len() <= one.min(full) || step == 0 {
        return None;
    }
    let mut request: Value = serde_json::from_slice(body).ok()?;
    let messages = request["messages"].as_array_mut()?;
    let mut left_out = false;
    for message in messages.iter_mut().filter(|m| m["role"] == "tool") {
        // Cut the same way every time, so the model need not read it again.
        if let Some(short) = message["content"].as_str().and_then(|text| cut(text, one)) {
            message["content"] = short.into();
            left_out = true;
        }
    }
    let size = |m: &Value| m["content"].as_str().map_or(0, str::len);
    // Pictures are long as text and short for the model.
    let texts: usize = messages.iter().map(|m| size(m) + m["tool_calls"].to_string().len()).sum();
    let mut over = texts.saturating_sub(full).div_ceil(step) * step;
    // The newest results are what the model works with right now.
    let newest = messages.iter().rposition(|m| m["role"] == "assistant").unwrap_or(0);
    for message in &mut messages[..newest] {
        let long = size(message);
        if over == 0 {
            break;
        }
        if message["role"] == "tool" && long > SHORT {
            message["content"] = LEFT_OUT.into();
            over = over.saturating_sub(long);
            left_out = true;
        }
    }
    left_out.then(|| request.to_string().into_bytes())
}

/// A chat's request, as far as its length goes. OpenCode makes room by the
/// context it was told when it started. A model that was loaded smaller since
/// then would be full long before that (2026-12-29: told 131,072, held 65,536),
/// so the door says when it is time, in the words OpenCode answers with a
/// summary, also in the middle of its work.
#[derive(Clone, Copy)]
struct Talk {
    /// Stands for how the chat begins; a chat with a summary begins anew.
    start: u64,
    /// Bytes of text, pictures left out.
    text: usize,
}

impl Talk {
    /// `None`: not a chat at work, as when a summary is written.
    fn of(body: &[u8]) -> Option<Self> {
        let request: Value = serde_json::from_slice(body).ok()?;
        request["tools"].as_array().filter(|t| !t.is_empty())?;
        let messages = request["messages"].as_array()?;
        if asks_for_summary(messages) {
            return None;
        }
        let first = messages.iter().find(|m| m["role"] == "user")?["content"].to_string();
        let sum = Sha256::digest(first);
        let start = sum.iter().take(8).fold(0, |all, b| all << 8 | u64::from(*b));
        Some(Self { start, text: messages.iter().map(text_of).sum() })
    }
}

/// In the words OpenCode asks for a chat's first and later summaries.
fn asks_for_summary(messages: &[Value]) -> bool {
    messages.last().is_some_and(|m| {
        m["content"].to_string().contains("Do not continue the task or call tools")
    })
}

/// A request for a summary with its long parts cut: results, thoughts and
/// what was written to files, which are on the disk. The model reads the
/// whole chat again for it, and needs room to answer: a full chat of 62,064
/// tokens took 19 minutes and was cut off (Mistral 5 Nano, 2026-12-29).
fn for_summary(body: &[u8]) -> Option<Vec<u8>> {
    /// What stays of one result or thought, and of one text in a call.
    const LONG: usize = 1_500;
    const IN_CALL: usize = 400;
    let mut request: Value = serde_json::from_slice(body).ok()?;
    let messages = request["messages"].as_array_mut()?;
    if !asks_for_summary(messages) {
        return None;
    }
    let mut changed = false;
    let mut trim = |text: &mut Value, most: usize| {
        if let Some(short) = text.as_str().and_then(|t| ends(t, most)) {
            *text = short.into();
            changed = true;
        }
    };
    for message in messages.iter_mut() {
        if message["role"] == "tool" {
            trim(&mut message["content"], LONG);
        }
        if let Some(thought) = message.get_mut("reasoning_content") {
            trim(thought, LONG);
        }
        for call in
            message.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten()
        {
            // Still JSON afterwards: chat templates read it.
            let given = call["function"]["arguments"].as_str();
            let Some(Value::Object(mut given)) = given.and_then(|a| serde_json::from_str(a).ok())
            else {
                continue;
            };
            given.values_mut().for_each(|v| trim(v, IN_CALL));
            call["function"]["arguments"] = Value::Object(given).to_string().into();
        }
    }
    changed.then(|| request.to_string().into_bytes())
}

/// The start and the end of a long text.
fn ends(text: &str, most: usize) -> Option<String> {
    if text.len() <= most + 100 {
        return None;
    }
    let start = text.floor_char_boundary(most / 3 * 2);
    let end = text.ceil_char_boundary(text.len() - most / 3);
    Some(format!("{} [… {} characters left out …] {}", &text[..start], end - start, &text[end..]))
}

/// Bytes of what a message says, thinks and calls.
fn text_of(message: &Value) -> usize {
    let plain = |v: &Value| v.as_str().map_or(0, str::len);
    let content = match &message["content"] {
        Value::Array(parts) => parts.iter().map(|p| plain(&p["text"])).sum(),
        content => plain(content),
    };
    let calls = message["tool_calls"].as_array().into_iter().flatten();
    content
        + plain(&message["reasoning_content"])
        + calls.map(|c| plain(&c["function"]["arguments"])).sum::<usize>()
}

/// Per model and chat: tokens and text of its last answered request, and
/// whether it was sent back since.
#[derive(Default)]
struct Talks(HashMap<(&'static str, u64), (u64, usize, bool)>);

fn talks() -> MutexGuard<'static, Talks> {
    static TALKS: LazyLock<Mutex<Talks>> = LazyLock::new(Mutex::default);
    TALKS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Talks {
    /// More chats than this are not remembered.
    const MOST: usize = 256;

    fn answered(&mut self, model: &'static str, talk: &Talk, tokens: u64) {
        if self.0.len() >= Self::MOST {
            self.0.clear();
        }
        self.0.insert((model, talk.start), (tokens, talk.text, false));
    }

    /// The tokens of a request that leaves too little room: four fifths of
    /// the context, which is what the chat's usage card promises. Once only:
    /// a chat that cannot be made shorter goes on.
    fn too_long(&mut self, model: &'static str, talk: &Talk, context: u64) -> Option<u64> {
        /// About how much text one token is.
        const TOKEN: usize = 3;
        let (tokens, text, sent_back) = self.0.get_mut(&(model, talk.start))?;
        let more = (talk.text.saturating_sub(*text) / TOKEN) as u64;
        let less = (text.saturating_sub(talk.text) / TOKEN) as u64;
        let now = (*tokens + more).saturating_sub(less);
        let long = now >= context / 5 * 4 && !*sent_back;
        *sent_back = long;
        long.then_some(now)
    }
}

/// The start and the end of a long result, in whole lines, with a word on
/// how to see the middle.
fn cut(text: &str, most: usize) -> Option<String> {
    if text.len() <= most {
        return None;
    }
    let mut start = text.floor_char_boundary(most / 3 * 2);
    start = text[..start].rfind('\n').map_or(start, |at| at + 1);
    let mut end = text.ceil_char_boundary(text.len() - most / 4);
    end = text[end..].find('\n').map_or(end, |at| end + at + 1);
    let middle = text[start..end].lines().count();
    Some(format!(
        "{}[{middle} lines in the middle were left out to save room. Ask for just the part you \
         need: read with offset and limit, or search.]\n{}",
        &text[..start],
        &text[end..]
    ))
}

/// Where a request goes on to.
enum To {
    Own(&'static LocalModel),
    Other(others::Server),
}

/// Where a request goes, and the request as that server gets it.
fn route(head: &str) -> Result<(To, String), (&'static str, &'static str)> {
    let not_found = ("404 Not Found", "no such model");
    let (line, headers) = head.split_once("\r\n").ok_or(not_found)?;
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    // A web page in some browser has no business here.
    if headers.lines().any(|h| h.to_ascii_lowercase().starts_with("origin:")) {
        return Err(("403 Forbidden", "not for web pages"));
    }
    let part = |start: &str| path.strip_prefix(start).and_then(|p| p.split_once('/'));
    let (to, path) = if let Some((port, path)) = part("/m/") {
        let model =
            super::models().into_iter().find(|m| m.port.to_string() == port).ok_or(not_found)?;
        (To::Own(model), format!("/{path}"))
    } else {
        let (key, path) = part("/o/").ok_or(not_found)?;
        let other = others::find(key).ok_or(not_found)?;
        let path = format!("{}/{path}", other.base);
        (To::Other(other), path)
    };
    let mut out = format!("{method} {path} HTTP/1.1\r\n");
    // Another server gets its own name, not this door's: some go by it.
    let host = match &to {
        To::Own(_) => None,
        To::Other(other) => Some(others::host_header(&other.host, other.port)),
    };
    if let Some(host) = &host {
        out.push_str(&format!("Host: {host}\r\n"));
    }
    for header in headers.lines().filter(|h| !h.is_empty()) {
        let name = header.to_ascii_lowercase();
        if !name.starts_with("connection:") && !(host.is_some() && name.starts_with("host:")) {
            out.push_str(header);
            out.push_str("\r\n");
        }
    }
    // One request on each connection, so the answer ends with it.
    out.push_str("Connection: close\r\n\r\n");
    Ok((to, out))
}

fn refuse(client: &mut TcpStream, status: &str, why: &str) {
    let body = json!({ "error": { "message": why, "type": "invalid_request_error" } }).to_string();
    let _ = write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    drain(client);
}

/// Reads what the client still sends, for a moment. Windows takes an answer
/// back when its connection is closed with something unread.
fn drain(client: &mut TcpStream) {
    let _ = client.shutdown(Shutdown::Write);
    let _ = client.set_read_timeout(Some(Duration::from_millis(500)));
    let since = Instant::now();
    let mut buffer = [0; 64 * 1024];
    let mut left = BODY_LIMIT;
    while left > 0 && since.elapsed() < Duration::from_secs(5) {
        match client.read(&mut buffer) {
            Ok(n) if n > 0 => left = left.saturating_sub(n),
            _ => break,
        }
    }
}

fn pass(
    client: &mut TcpStream,
    mut server: TcpStream,
    to: &To,
    head: &str,
    rest: &[u8],
    talk: Option<Talk>,
) -> std::io::Result<()> {
    server.write_all(head.as_bytes())?;
    server.write_all(rest)?;
    client.set_read_timeout(None)?;
    // The rest of the request; when the client goes away (Stop), the server
    // hears it and stops writing.
    let (mut from, mut on) = (client.try_clone()?, server.try_clone()?);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut on);
        let _ = on.shutdown(Shutdown::Both);
    });
    let mut tail = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let done = loop {
        let n = match server.read(&mut buffer) {
            Ok(0) | Err(_) => break Ok(()),
            Ok(n) => n,
        };
        tail.extend_from_slice(&buffer[..n]);
        if tail.len() > 2 * TAIL {
            tail.drain(..tail.len() - TAIL);
        }
        if let Err(e) = client.write_all(&buffer[..n]) {
            // The user stopped it: nothing went wrong.
            break if e.kind() == std::io::ErrorKind::WriteZero { Err(e) } else { Ok(()) };
        }
    };
    let _ = client.shutdown(Shutdown::Both);
    let _ = server.shutdown(Shutdown::Both);
    if let To::Own(model) = to {
        let tail = String::from_utf8_lossy(&tail);
        // Before the note: that is what makes others look.
        if let Some(tokens) = tokens(&tail) {
            used_now().insert(model.id, tokens);
            if let Some(talk) = talk {
                talks().answered(model.id, &talk, tokens);
            }
        }
        if let Some((reading, writing)) = speeds(&tail) {
            server::note(model, |f| {
                f.reading = reading.or(f.reading);
                f.writing = writing.or(f.writing);
            });
        }
    }
    done
}

fn used_now() -> MutexGuard<'static, HashMap<&'static str, u64>> {
    static USED: LazyLock<Mutex<HashMap<&'static str, u64>>> = LazyLock::new(Mutex::default);
    USED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many tokens a model held at the end of its last answer, the answer
/// included. `None`: it has not answered since the app started.
pub fn used(model: &str) -> Option<u64> {
    used_now().get(model).copied()
}

/// The `timings` at the end of an answer.
fn timings(tail: &str) -> Option<Value> {
    let at = tail.rfind("\"timings\":")? + "\"timings\":".len();
    serde_json::Deserializer::from_str(&tail[at..]).into_iter::<Value>().next()?.ok()
}

/// What was in memory already, what was read and what was written.
fn tokens(tail: &str) -> Option<u64> {
    let timings = timings(tail)?;
    let count = |name: &str| timings[name].as_u64();
    let known = count("cache_n").unwrap_or(0);
    Some(known.saturating_add(count("prompt_n")?).saturating_add(count("predicted_n")?))
}

/// Tokens a second from the `timings` at the end of an answer: reading (only
/// when enough was read to tell) and writing.
fn speeds(tail: &str) -> Option<(Option<f64>, Option<f64>)> {
    let timings = timings(tail)?;
    let speed = |count: &str, speed: &str, least: u64| {
        timings[speed]
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0. && timings[count].as_u64() >= Some(least))
    };
    Some((
        speed("prompt_n", "prompt_per_second", 64),
        speed("predicted_n", "predicted_per_second", 8),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_is_asked_for_without_whole_files_and_leaves_room() {
        let file = json!({ "path": "race.ts", "content": "é".repeat(20_000) }).to_string();
        let request = |last: &str| {
            json!({ "messages": [
                { "role": "user", "content": "a long wish ".repeat(400) },
                { "role": "assistant", "content": "I write it.", "reasoning_content": "hm ".repeat(9_000),
                  "tool_calls": [{ "id": "1", "function": { "name": "write", "arguments": file } }] },
                { "role": "tool", "tool_call_id": "1", "content": "line\n".repeat(3_000) },
                { "role": "user", "content": last },
            ]})
            .to_string()
            .into_bytes()
        };
        assert_eq!(for_summary(&request("go on")), None, "a chat at work keeps everything");
        let asked = request("Summarize. Do not continue the task or call tools.");
        let short = for_summary(&asked).unwrap();
        assert!(asked.len() > 80_000 && short.len() < 11_000, "{}", short.len());
        let short: Value = serde_json::from_slice(&short).unwrap();
        let said = &short["messages"];
        assert_eq!(said[0]["content"].as_str().unwrap().len(), 4_800, "what the user said stays");
        assert_eq!(said[1]["content"], "I write it.");
        let call = said[1]["tool_calls"][0]["function"]["arguments"].as_str().unwrap();
        let call: Value = serde_json::from_str(call).unwrap();
        assert_eq!(call["path"], "race.ts");
        assert!(call["content"].as_str().unwrap().contains("characters left out"));
    }

    #[test]
    fn a_chat_is_sent_back_for_a_summary_when_its_model_holds_less_than_it_was_told() {
        let request = |text: &str, tools: Value| {
            json!({ "tools": tools, "messages": [
                { "role": "system", "content": "s" },
                { "role": "user", "content": "make a game" },
                { "role": "assistant", "content": "", "tool_calls": [
                    { "id": "1", "function": { "name": "write", "arguments": text } }] },
                { "role": "user", "content": [
                    { "type": "text", "text": "look" },
                    { "type": "image_url", "image_url": { "url": "x".repeat(90_000) } }] },
            ]})
            .to_string()
            .into_bytes()
        };
        let tools = json!([{ "type": "function", "function": { "name": "write" } }]);
        let talk = Talk::of(&request("abc", tools.clone())).unwrap();
        assert_eq!(talk.text, "smake a gameabclook".len(), "a picture is not text");
        let mut talks = Talks::default();
        assert_eq!(talks.too_long("m", &talk, 65_536), None, "nothing known yet");
        talks.answered("m", &talk, 52_000);
        assert_eq!(talks.too_long("m", &talk, 65_536), None);
        assert_eq!(talks.too_long("m", &talk, 32_768), Some(52_000), "loaded smaller since");
        assert_eq!(talks.too_long("m", &talk, 32_768), None, "never twice in a row");
        // A long result came since the last answer.
        let longer = Talk::of(&request(&"a".repeat(3_003), tools.clone())).unwrap();
        talks.answered("m", &talk, 52_000);
        assert_eq!(talks.too_long("m", &longer, 65_536), Some(53_000));
        // Old results were left out: it is shorter than before.
        talks.answered("m", &longer, 53_000);
        assert_eq!(talks.too_long("m", &talk, 65_536), None);
        // The summary itself always goes through.
        assert!(Talk::of(&request("abc", json!([]))).is_none());
        let mut summary: Value = serde_json::from_slice(&request("abc", tools)).unwrap();
        summary["messages"][3]["content"] =
            "Do not continue the task or call tools. Update the existing checkpoint".into();
        assert!(Talk::of(summary.to_string().as_bytes()).is_none());
    }

    #[test]
    fn a_request_goes_to_its_model_and_web_pages_do_not_get_in() {
        let head = "POST /m/8080/v1/chat/completions HTTP/1.1\r\nHost: x\r\n\
                    Connection: keep-alive\r\nContent-Length: 2\r\n\r\n";
        let (to, out) = route(head).unwrap();
        assert!(matches!(to, To::Own(m) if m.id == "qwen4"));
        assert_eq!(
            out,
            "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\
             Connection: close\r\n\r\n"
        );
        let (to, out) = route("GET /o/ollama/models HTTP/1.1\r\n\r\n").unwrap();
        assert!(matches!(to, To::Other(o) if o.port == 11434));
        assert!(out.starts_with("GET /v1/models HTTP/1.1\r\n"));
        let door = "GET /o/ollama/models HTTP/1.1\r\nhost: 127.0.0.1:53211\r\n\r\n";
        let (_, out) = route(door).unwrap();
        assert!(out.contains("\r\nHost: 127.0.0.1:11434\r\n") && !out.contains("53211"), "{out}");
        let status = |head: &str| route(head).err().map(|e| e.0);
        assert_eq!(status("GET /m/22/v1 HTTP/1.1\r\n\r\n"), Some("404 Not Found"));
        assert_eq!(status("GET / HTTP/1.1\r\n\r\n"), Some("404 Not Found"));
        let page = "POST /m/8080/v1 HTTP/1.1\r\nOrigin: https://x.example\r\n\r\n";
        assert_eq!(status(page), Some("403 Forbidden"));
    }

    #[test]
    fn a_request_is_lean_and_keeps_what_is_the_projects_own() {
        let advice = [
            bhippi_adapters::PLAN_TEXT_GUIDE,
            bhippi_protocol::INTENT_GUIDANCE,
            bhippi_core::peers::PEERS_GUIDANCE,
            bhippi_game::guidance::ONE_LINE,
        ]
        .join("\n\n");
        let say = |advice: &str| {
            format!("<bhippi-instructions>\n{advice}\n</bhippi-instructions>\n\nfix it")
        };
        assert_eq!(without_advice(&say(&advice)).unwrap(), "fix it");
        assert_eq!(
            without_advice(&say(&format!("{advice}\n\nUse tabs."))).unwrap(),
            say("Use tabs.")
        );
        assert_eq!(without_advice(&say("Use tabs.")), None);
        assert_eq!(without_advice("fix it"), None);
        let tool = |name: &str| json!({ "type": "function", "function": { "name": name } });
        let request = json!({
            "messages": [{ "role": "user", "content": [{ "type": "text", "text": say(&advice) }] }],
            "tools": [tool("read"), tool("bhippi_chat_status"), tool("bhippi_more_tools")],
        });
        let short: Value =
            serde_json::from_slice(&lean(request.to_string().as_bytes(), false).unwrap()).unwrap();
        assert_eq!(short["messages"][0]["content"][0]["text"], "fix it");
        assert_eq!(short["tools"], json!([tool("read"), tool("bhippi_more_tools")]));
        assert_eq!(lean(short.to_string().as_bytes(), true), None, "nothing left to do");
    }

    #[test]
    fn user_messages_in_a_row_become_one_with_their_pictures() {
        let user = |content: Value| json!({ "role": "user", "content": content });
        let text = |text: &str| json!({ "type": "text", "text": text });
        let picture = json!({ "type": "image_url", "image_url": { "url": "data:x" } });
        let of = |messages: Value| -> Option<Value> {
            let short = lean(json!({ "messages": messages }).to_string().as_bytes(), false)?;
            Some(serde_json::from_slice::<Value>(&short).unwrap()["messages"].take())
        };
        let answer = json!({ "role": "assistant", "content": "ok" });
        assert_eq!(
            of(json!([user("a".into()), user("b".into()), user("c".into()), answer])),
            Some(json!([user("a\n\nb\n\nc".into()), answer]))
        );
        assert_eq!(
            of(json!([user(json!([text("a"), picture])), user("b".into())])),
            Some(json!([user(json!([text("a"), picture, text("b")]))]))
        );
        assert_eq!(
            of(json!([user("a".into()), user(json!([text("b"), picture]))])),
            Some(json!([user(json!([text("a\n\n"), text("b"), picture]))]))
        );
        assert_eq!(of(json!([user("a".into()), answer, user("b".into())])), None);
        // A picture's part does not get a text it never had.
        assert_eq!(of(json!([user(json!([picture])), answer])), None);
    }

    #[test]
    fn a_model_that_goes_in_circles_hears_it_and_then_has_to_answer() {
        let chat = |times: usize, more: Option<Value>| {
            let mut messages = vec![json!({ "role": "user", "content": "go" })];
            for n in 0..times {
                let call = json!({ "id": format!("call{n}"),
                    "function": { "name": "shell", "arguments": "{\"command\":\"a\"}" } });
                messages.push(json!({ "role": "assistant", "tool_calls": [call] }));
                messages.push(json!({ "role": "tool", "tool_call_id": format!("call{n}"),
                    "content": "ok" }));
            }
            messages.extend(more);
            json!({ "messages": messages }).to_string().into_bytes()
        };
        let read = |body: Vec<u8>| lean(&body, false).map(|b| serde_json::from_slice(&b).unwrap());
        assert_eq!(read(chat(2, None)), None::<Value>, "twice is fine");
        let third = read(chat(3, None)).unwrap();
        assert!(third["messages"][6]["content"].as_str().unwrap().contains("3 times"));
        assert_eq!(
            (&third["messages"][4]["content"], &third["tool_choice"]),
            (&json!("ok"), &Value::Null)
        );
        assert_eq!(read(chat(10, None)).unwrap()["tool_choice"], "none");
        // The user wrote: tools are there again, and what was read stays the same.
        let on = read(chat(10, Some(json!({ "role": "user", "content": "on" })))).unwrap();
        assert_eq!(on["tool_choice"], Value::Null);
        assert_eq!(on["messages"][6], third["messages"][6]);
    }

    #[test]
    fn ids_become_nine_characters_and_a_result_keeps_its_call() {
        let request = json!({ "messages": [
            { "role": "assistant", "tool_calls": [{ "id": "call_0123456789" }, { "id": "abcDEF123" }] },
            { "role": "tool", "tool_call_id": "call_0123456789", "content": "x" },
        ] })
        .to_string();
        assert_eq!(lean(request.as_bytes(), false), None);
        let short = lean(request.as_bytes(), true).unwrap();
        assert_eq!(lean(request.as_bytes(), true).unwrap(), short, "the same every time");
        let short: Value = serde_json::from_slice(&short).unwrap();
        let calls = &short["messages"][0]["tool_calls"];
        let id = calls[0]["id"].as_str().unwrap();
        assert!(id.len() == 9 && id.bytes().all(|b| b.is_ascii_alphanumeric()), "{id}");
        assert_eq!(short["messages"][1]["tool_call_id"], id);
        assert_eq!(calls[1]["id"], "abcDEF123", "it was right already");
        assert_ne!(short_id("call_1"), short_id("call_2"));
    }

    #[test]
    fn a_template_says_when_it_wants_nine_characters() {
        assert!(asks_for_nine("{%- if tool_call.id is not defined or tool_call.id|length != 9 %}"));
        assert!(asks_for_nine("raise('IDs should be alphanumeric strings with length 9!')"));
        assert!(asks_for_nine("must be a 9-character id"));
        assert!(!asks_for_nine("{% if messages|length != 90 %} 19 characters"));
        assert!(!asks_for_nine("{% for m in messages %}{{ m.content }}"));
    }

    #[test]
    fn a_refusal_arrives_though_its_request_was_not_read() {
        let door = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let (mut server, _) = door.accept().unwrap();
        let refusing = std::thread::spawn(move || refuse(&mut server, "400 Bad Request", "why"));
        client.write_all(&vec![b'x'; 256 * 1024]).unwrap();
        let mut answer = String::new();
        client.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 400") && answer.contains("why"), "{answer}");
        drop(client);
        refusing.join().unwrap();
    }

    #[test]
    fn old_tool_results_go_in_steps_and_the_newest_stay() {
        let chat = |turns: usize| {
            let mut messages = vec![json!({ "role": "system", "content": "s" })];
            for turn in 0..turns {
                messages.push(json!({ "role": "assistant", "tool_calls": [{ "id": turn }] }));
                let result = format!("{turn} {}", "x".repeat(3_000));
                messages.push(json!({ "role": "tool", "content": result }));
            }
            json!({ "messages": messages }).to_string().into_bytes()
        };
        // 10,000 tokens: full at about six of these results.
        let gone = |turns: usize| {
            let short = shorten(&chat(turns), 10_000)?;
            let short: Value = serde_json::from_slice(&short).unwrap();
            let messages = short["messages"].as_array().unwrap();
            assert_ne!(messages.last().unwrap()["content"], LEFT_OUT, "the newest stays");
            Some(messages.iter().filter(|m| m["content"] == LEFT_OUT).count())
        };
        assert_eq!((gone(1), gone(5)), (None, None));
        assert_eq!((gone(7), gone(8)), (Some(3), Some(3)), "the same start: no reading again");
        assert_eq!(gone(9), Some(5));
        assert_eq!(shorten(b"not json", 1), None);
        // Everything is in the newest results: nothing can go.
        assert_eq!(gone(1), None);
    }

    #[test]
    fn one_long_result_keeps_its_start_and_its_end() {
        let text: String = (0..3_000).map(|n| format!("{n}: a line\n")).collect();
        let short = cut(&text, 9_000).unwrap();
        assert!(short.len() < 9_200 && short.starts_with("0: a line\n1: "), "{}", short.len());
        assert!(short.ends_with("\n2999: a line\n") && short.contains("lines in the middle"));
        assert_eq!(cut("short", 9_000), None);
        assert!(cut(&"\u{e9}".repeat(9_000), 9_000).is_some(), "no line ends, wide letters");
        let body = json!({ "messages": [{ "role": "tool", "content": text }] }).to_string();
        assert!(shorten(body.as_bytes(), 32_768).unwrap().len() < 7_000);
    }

    #[test]
    fn a_changed_request_says_its_new_length() {
        let head = "POST / HTTP/1.1\r\ncontent-length: 5\r\nHost: x\r\n\r\n";
        assert_eq!(length(head), Some(5));
        let new = with_length(head, 12);
        assert_eq!(new, "POST / HTTP/1.1\r\nContent-Length: 12\r\nHost: x\r\n\r\n");
    }

    #[test]
    fn speeds_come_from_the_end_of_an_answer() {
        let tail = "data: {\"choices\":[],\"timings\":{\"prompt_n\":1537,\
                    \"prompt_per_second\":70.6,\"predicted_n\":100,\
                    \"predicted_per_second\":2.5}}\n\ndata: [DONE]\n\n";
        assert_eq!(speeds(tail), Some((Some(70.6), Some(2.5))));
        let short = "\"timings\":{\"prompt_n\":18,\"prompt_per_second\":7.4,\
                     \"predicted_n\":100,\"predicted_per_second\":2.7}";
        assert_eq!(speeds(short), Some((None, Some(2.7))), "18 tokens tell nothing");
        assert_eq!(speeds("data: [DONE]"), None);
        assert_eq!(tokens(tail), Some(1_637));
        let kept = "\"timings\":{\"cache_n\":9000,\"prompt_n\":18,\"predicted_n\":100}";
        assert_eq!(tokens(kept), Some(9_118));
        assert_eq!(tokens("data: [DONE]"), None);
    }
}
