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

/// Feeds on raw terminal output: drops escape sequences (colours often sit
/// inside a URL, e.g. Vite's `localhost:\e[1m5173\e[22m/`), splits lines,
/// and remembers the latest local URL.
#[derive(Debug, Default)]
pub struct DevUrlScanner {
    line: Vec<u8>,
    escape: Escape,
    latest: Option<String>,
    changed: bool,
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
                        b']' => Escape::Osc,
                        _ => Escape::None,
                    }
                }
                Escape::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        self.escape = Escape::None;
                    }
                }
                Escape::Osc => match b {
                    0x07 => self.escape = Escape::None,
                    0x1b => self.escape = Escape::OscEsc,
                    _ => {}
                },
                Escape::OscEsc => {
                    self.escape = if b == b'\\' { Escape::None } else { Escape::Osc };
                }
            }
        }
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
}
