//! Spots local dev-server addresses ("http://localhost:5173") in a
//! terminal's output, so the pane can offer to open them in the browser.
//! Pure logic: bytes in, URLs out.

/// Hosts that mean "this machine".
const LOCAL_HOSTS: [&str; 5] = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "[::]"];
/// Longest output line scanned; longer lines are cut (minified output, progress bars).
const MAX_LINE: usize = 4096;

/// Local URLs in one line of plain text, in order, normalised
/// (`0.0.0.0` and `[::]` become `localhost`, trailing punctuation dropped).
pub fn local_urls(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Either "http(s)://host" or a bare "localhost:port".
        let at = |s: &str| bytes[i..].starts_with(s.as_bytes());
        let (scheme, host_start) = if at("http://") {
            ("http", i + 7)
        } else if at("https://") {
            ("https", i + 8)
        } else if at("localhost:") && (i == 0 || !is_url_char(bytes[i - 1])) {
            ("http", i)
        } else {
            i += 1;
            continue;
        };
        let Some(host) = LOCAL_HOSTS.iter().find(|h| bytes[host_start..].starts_with(h.as_bytes()))
        else {
            i = host_start.max(i + 1);
            continue;
        };
        let after_host = host_start + host.len();
        // "localhost.example.com" or "127.0.0.10" are not this machine.
        let next_is = |k: usize| bytes.get(after_host + k).copied();
        let longer_name = next_is(0).is_some_and(|b| b.is_ascii_alphanumeric())
            || (next_is(0) == Some(b'.') && next_is(1).is_some_and(|b| b.is_ascii_alphanumeric()));
        if longer_name {
            i = after_host;
            continue;
        }
        let mut end = after_host;
        let mut port = String::new();
        if bytes.get(end) == Some(&b':') {
            let digits: String = bytes[end + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .take(5)
                .map(|&b| b as char)
                .collect();
            if digits.is_empty() {
                i = after_host;
                continue;
            }
            port = digits;
            end += 1 + port.len();
        } else if scheme == "http" && host_start == i {
            // A bare "localhost" needs a port to count.
            i = after_host;
            continue;
        }
        // The path, up to whitespace or a character URLs do not end on.
        while end < bytes.len() && is_url_char(bytes[end]) {
            end += 1;
        }
        let mut path = &line[after_host + if port.is_empty() { 0 } else { 1 + port.len() }..end];
        path = path.trim_end_matches(['.', ',', ';', ':', ')', ']', '\'', '"', '!', '?']);
        if !path.is_empty() && !path.starts_with('/') {
            path = "";
        }
        let host = match *host {
            "0.0.0.0" | "[::]" => "localhost",
            other => other,
        };
        let port = if port.is_empty() { String::new() } else { format!(":{port}") };
        let url = format!("{scheme}://{host}{port}{path}");
        if !found.contains(&url) {
            found.push(url);
        }
        i = end.max(i + 1);
    }
    found
}

fn is_url_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&b)
}

/// "localhost:5173" for the chip: the URL without its scheme or a bare `/`.
pub fn short_url(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.strip_suffix('/').unwrap_or(rest).to_string()
}

/// Where agent CLIs send people to sign in: Claude Code 2.1.332's
/// `claude.com/cai/oauth/authorize` (subscription) and
/// `platform.claude.com/oauth/authorize` (Console), older Claude Code's
/// `claude.ai` and `console.anthropic.com`, and Codex's `auth.openai.com`.
const SIGN_IN_PREFIXES: [&str; 6] = [
    "https://claude.com/cai/oauth/authorize?",
    "https://claude.ai/oauth/authorize?",
    "https://platform.claude.com/oauth/authorize?",
    "https://console.anthropic.com/oauth/authorize?",
    "https://auth.openai.com/oauth/authorize?",
    "https://auth.openai.com/codex/device",
];

/// Whether `url` is an agent CLI's sign-in page.
pub fn is_sign_in_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    SIGN_IN_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Sign-in URLs in one line of plain text, in order, without trailing punctuation.
pub fn sign_in_urls(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("https://") {
        let tail = &rest[at..];
        let end = tail.bytes().position(|b| !is_url_char(b)).unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', ';', ')', ']', '\'', '"', '!']);
        if is_sign_in_url(url) && !found.iter().any(|f| f == url) {
            found.push(url.to_string());
        }
        rest = &tail[end.max(1)..];
    }
    found
}

/// A line too short to have been wrapped by the CLI never continues a URL.
const MIN_WRAPPED_LINE: usize = 40;

/// Feeds on raw terminal output: drops escape sequences (colours often sit
/// inside a URL, e.g. Vite's `localhost:\e[1m5173\e[22m/`), splits lines,
/// and remembers the latest local URL and the latest sign-in URL.
///
/// Sign-in URLs are long, and a CLI that lays out its own screen (Claude
/// Code) breaks them over several lines: a line made only of URL characters
/// right after one that ended in a sign-in URL continues it. A hyperlink's
/// target (`ESC ] 8 ; ; url`) is taken whole.
#[derive(Debug, Default)]
pub struct DevUrlScanner {
    line: Vec<u8>,
    escape: Escape,
    latest: Option<String>,
    changed: bool,
    /// The body of the OSC sequence being read.
    osc: Vec<u8>,
    sign_in: Option<String>,
    sign_in_changed: bool,
    /// A sign-in URL that ended a full line and may go on in the next.
    wrapping: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Escape {
    #[default]
    None,
    /// After ESC.
    Start,
    /// In `ESC [ … final`.
    Csi,
    /// In `ESC ] … BEL` or `… ESC \`.
    Osc,
    /// ESC inside an OSC (maybe its `ESC \` end).
    OscEsc,
}

impl DevUrlScanner {
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match self.escape {
                Escape::None => match b {
                    0x1b => self.escape = Escape::Start,
                    b'\n' | b'\r' => self.end_line(),
                    // Other control bytes (BS, BEL, …) are not text.
                    0..=0x1f | 0x7f => {}
                    _ if self.line.len() < MAX_LINE => self.line.push(b),
                    _ => {}
                },
                Escape::Start => {
                    self.escape = match b {
                        b'[' => Escape::Csi,
                        b']' => {
                            self.osc.clear();
                            Escape::Osc
                        }
                        _ => Escape::None,
                    }
                }
                Escape::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        self.escape = Escape::None;
                    }
                }
                Escape::Osc => match b {
                    0x07 => {
                        self.escape = Escape::None;
                        self.end_osc();
                    }
                    0x1b => self.escape = Escape::OscEsc,
                    _ if self.osc.len() < MAX_LINE => self.osc.push(b),
                    _ => {}
                },
                Escape::OscEsc => {
                    if b == b'\\' {
                        self.escape = Escape::None;
                        self.end_osc();
                    } else {
                        self.escape = Escape::Osc;
                    }
                }
            }
        }
    }

    /// A hyperlink (`8;params;url`) to a sign-in page is the exact URL.
    fn end_osc(&mut self) {
        let body = String::from_utf8_lossy(&self.osc).into_owned();
        self.osc.clear();
        let Some(rest) = body.strip_prefix("8;") else { return };
        let Some((_, url)) = rest.split_once(';') else { return };
        if is_sign_in_url(url) {
            self.set_sign_in(url.trim().to_string());
        }
    }

    fn set_sign_in(&mut self, url: String) {
        // A piece of the URL already known (a line of a wrapped one, after
        // its hyperlink gave it whole) is not news.
        if self.sign_in.as_deref().is_some_and(|known| known.starts_with(&url)) {
            return;
        }
        self.sign_in = Some(url);
        self.sign_in_changed = true;
    }

    fn end_line(&mut self) {
        if self.line.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&self.line).into_owned();
        self.line.clear();
        if let Some(url) = local_urls(&text).into_iter().next()
            && self.latest.as_deref() != Some(url.as_str())
        {
            self.latest = Some(url);
            self.changed = true;
        }
        self.scan_sign_in(&text);
    }

    fn scan_sign_in(&mut self, text: &str) {
        let trimmed = text.trim();
        if let Some(mut url) = self.wrapping.take() {
            let continues =
                !trimmed.is_empty() && !trimmed.contains("://") && trimmed.bytes().all(is_url_char);
            if continues {
                url.push_str(trimmed);
                if text.trim_end().chars().count() >= MIN_WRAPPED_LINE {
                    self.wrapping = Some(url.clone());
                }
                self.set_sign_in(url);
                return;
            }
        }
        let urls = sign_in_urls(trimmed);
        if let Some(last) = urls.last()
            && trimmed.ends_with(last.as_str())
            && text.trim_end().chars().count() >= MIN_WRAPPED_LINE
        {
            self.wrapping = Some(last.clone());
        }
        for url in urls {
            self.set_sign_in(url);
        }
    }

    /// The newest sign-in URL seen.
    pub fn sign_in_url(&self) -> Option<&str> {
        self.sign_in.as_deref()
    }

    /// True once after a new (or longer) sign-in URL was seen.
    pub fn take_sign_in_changed(&mut self) -> bool {
        std::mem::take(&mut self.sign_in_changed)
    }

    /// The newest local URL seen.
    pub fn latest(&self) -> Option<&str> {
        self.latest.as_deref()
    }

    /// True once after a new URL was seen.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_local_urls_in_lines() {
        assert_eq!(local_urls("  ➜  Local:   http://localhost:5173/"), ["http://localhost:5173/"]);
        assert_eq!(
            local_urls("ready - started server on 0.0.0.0:3000, url: http://localhost:3000"),
            ["http://localhost:3000"]
        );
        assert_eq!(
            local_urls("Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ..."),
            ["http://localhost:8000/"]
        );
        assert_eq!(
            local_urls("Listening on https://127.0.0.1:8443/app."),
            ["https://127.0.0.1:8443/app"]
        );
        assert_eq!(local_urls("Server running at localhost:4200"), ["http://localhost:4200"]);
        assert_eq!(local_urls("open http://[::1]:9000/x?y=1"), ["http://[::1]:9000/x?y=1"]);
        assert_eq!(
            local_urls("both http://localhost:1 and http://localhost:2"),
            ["http://localhost:1", "http://localhost:2"]
        );
    }

    #[test]
    fn ignores_what_is_not_this_machine() {
        assert!(local_urls("see https://example.com/localhost:3000").is_empty());
        assert!(local_urls("http://localhost.example.com:80").is_empty());
        assert!(local_urls("http://127.0.0.10:80").is_empty());
        assert!(local_urls("ping localhost").is_empty());
        assert!(local_urls("mylocalhost:3000").is_empty());
        assert!(local_urls("").is_empty());
        // A scheme with a host but no port is still a URL.
        assert_eq!(local_urls("at http://localhost/"), ["http://localhost/"]);
    }

    #[test]
    fn scanner_strips_colours_and_waits_for_the_line() {
        let mut scanner = DevUrlScanner::default();
        // Vite colours the port in the middle of the URL; output arrives in pieces.
        scanner.feed(
            b"  \x1b[32m\xe2\x9e\x9c\x1b[39m  \x1b[1mLocal\x1b[22m:   \x1b[36mhttp://localhost:",
        );
        assert_eq!(scanner.latest(), None);
        scanner.feed(b"\x1b[1m5173\x1b[22m/\x1b[39m\r\n");
        assert_eq!(scanner.latest(), Some("http://localhost:5173/"));
        assert!(scanner.take_changed());
        assert!(!scanner.take_changed());
        // The same URL again is not news; a title escape is skipped.
        scanner.feed(b"\x1b]0;npm run dev\x07http://localhost:5173/\n");
        assert!(!scanner.take_changed());
        scanner.feed(b"\x1b]2;t\x1b\\next: http://127.0.0.1:8080\n");
        assert_eq!(scanner.latest(), Some("http://127.0.0.1:8080"));
        assert!(scanner.take_changed());
        assert_eq!(short_url("http://localhost:5173/"), "localhost:5173");
        assert_eq!(short_url("http://localhost:5173/app"), "localhost:5173/app");
    }

    const CLAUDE_URL: &str = "https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c250a&response_type=code&redirect_uri=http%3A%2F%2Flocalhost%3A54545%2Fcallback&scope=org%3Acreate_api_key+user%3Aprofile&code_challenge=abc&state=xyz";

    #[test]
    fn finds_sign_in_urls_in_lines() {
        assert_eq!(sign_in_urls(&format!("  {CLAUDE_URL}  ")), [CLAUDE_URL]);
        let codex = "If your browser did not open, navigate to this URL to authenticate: \
                     https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_X&state=s.";
        assert_eq!(
            sign_in_urls(codex),
            ["https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_X&state=s"]
        );
        assert!(sign_in_urls("see https://claude.com/pricing and https://example.com").is_empty());
        assert!(is_sign_in_url("https://platform.claude.com/oauth/authorize?x=1"));
        assert!(is_sign_in_url("https://auth.openai.com/codex/device"));
        assert!(!is_sign_in_url("https://claude.com.evil.io/cai/oauth/authorize?x"));
        assert!(!is_sign_in_url("http://claude.com/cai/oauth/authorize?x"));
    }

    #[test]
    fn scanner_finds_a_sign_in_url_whole_broken_or_linked() {
        // Printed on one line (the terminal wraps it on screen only).
        let mut scanner = DevUrlScanner::default();
        scanner.feed(b"Browser didn't open? Use the URL below to sign in\r\n\r\n");
        scanner.feed(format!("\x1b[2m{CLAUDE_URL}\x1b[22m\r\n").as_bytes());
        assert_eq!(scanner.sign_in_url(), Some(CLAUDE_URL));
        assert!(scanner.take_sign_in_changed());
        assert!(!scanner.take_sign_in_changed());
        assert_eq!(scanner.latest(), None, "a sign-in page is not a dev server");

        // Laid out by the CLI at 60 columns: hard line breaks inside the URL.
        let mut scanner = DevUrlScanner::default();
        let mut out = String::from("Browser didn't open? Use the URL below to sign in\r\n");
        for chunk in CLAUDE_URL.as_bytes().chunks(60) {
            out.push_str("  ");
            out.push_str(std::str::from_utf8(chunk).unwrap());
            out.push_str("\x1b[K\r\n");
        }
        out.push_str("\r\n  Waiting for sign-in to complete in your browser\u{2026}\r\n");
        scanner.feed(out.as_bytes());
        assert_eq!(scanner.sign_in_url(), Some(CLAUDE_URL));

        // A hyperlink carries it whole; the broken text after it changes nothing.
        let mut scanner = DevUrlScanner::default();
        scanner.feed(
            format!("\x1b]8;;{CLAUDE_URL}\x1b\\{}\x1b]8;;\x1b\\\r\n", &CLAUDE_URL[..50]).as_bytes(),
        );
        assert_eq!(scanner.sign_in_url(), Some(CLAUDE_URL));
        assert!(scanner.take_sign_in_changed());
        scanner.feed(format!("{}\r\n", &CLAUDE_URL[..70]).as_bytes());
        assert!(!scanner.take_sign_in_changed());
        assert_eq!(scanner.sign_in_url(), Some(CLAUDE_URL));

        // A short word after a short line is never glued on.
        let mut scanner = DevUrlScanner::default();
        scanner.feed(b"https://auth.openai.com/codex/device\r\nABCD-1234\r\n");
        assert_eq!(scanner.sign_in_url(), Some("https://auth.openai.com/codex/device"));
    }
}
