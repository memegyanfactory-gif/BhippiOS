//! What the address bar turns typed text into, and which URLs the browser
//! refuses to open. Pure logic, no WebView2.

use url::Url;

/// The page a new tab starts on.
pub const BLANK: &str = "about:blank";
/// Where typed text that is not a URL is searched.
pub const SEARCH_URL: &str = "https://www.google.com/search?q=";

/// Turns what the user (or an agent) typed into the URL to load: a URL as
/// is, a bare host gets `https://` (`http://` for localhost and IP
/// addresses), and anything else becomes a web search. `None` for blank input.
pub fn normalize_input(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    if text.eq_ignore_ascii_case(BLANK) {
        return Some(BLANK.to_string());
    }
    let has_space = text.chars().any(char::is_whitespace);
    // An explicit scheme ("https://…", "data:…", "file:…"): keep it, blocking decides later.
    if !has_space && let Some((scheme, rest)) = text.split_once(':') {
        let is_scheme = scheme.len() > 1
            && scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        // "localhost:3000" and "example.com:8080/x" have a port, not a scheme.
        let is_port = rest
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            && !rest.starts_with("//");
        if is_scheme && !is_port {
            return Some(text.to_string());
        }
    }
    if !has_space && looks_like_host(text) {
        let host = host_part(text);
        let local = host.eq_ignore_ascii_case("localhost")
            || host.parse::<std::net::Ipv4Addr>().is_ok()
            || host.starts_with('[');
        let scheme = if local { "http" } else { "https" };
        let candidate = format!("{scheme}://{text}");
        if Url::parse(&candidate).is_ok() {
            return Some(candidate);
        }
    }
    Some(format!("{SEARCH_URL}{}", encode_query(text)))
}

/// The host (with any port removed) at the start of `text`.
fn host_part(text: &str) -> &str {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let authority = &text[..end];
    if authority.starts_with('[') {
        return authority;
    }
    authority.rsplit_once(':').map_or(authority, |(host, _)| host)
}

/// "example.com", "sub.example.co.uk/path", "localhost:3000", "10.0.0.1".
fn looks_like_host(text: &str) -> bool {
    let host = host_part(text);
    if host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    if host.starts_with('[') && host.ends_with(']') {
        return host[1..host.len() - 1].parse::<std::net::Ipv6Addr>().is_ok();
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let label_ok = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let tld = labels[labels.len() - 1];
    labels.iter().all(|l| label_ok(l))
        && tld.chars().count() >= 2
        && tld.chars().all(char::is_alphabetic)
}

/// `application/x-www-form-urlencoded` for a search query.
fn encode_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Why a URL was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// `file://`: pages never get to read the disk.
    LocalFile,
    /// The browser's or the app's own pages (`edge://`, `devtools://`, the MCP server, …).
    Internal,
    /// `javascript:` typed as an address.
    Script,
    /// A scheme the browser does not open (`mailto:`, `ms-settings:`, …).
    Unsupported(String),
    /// Not a URL at all.
    Invalid,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LocalFile => f.write_str(
                "Local files cannot be opened in the browser. Serve the folder in the background \
                 (python -m http.server 8341 --bind 127.0.0.1) and open http://127.0.0.1:8341/.",
            ),
            Self::Internal => f.write_str("Internal pages of the browser and the app are blocked."),
            Self::Script => f.write_str("javascript: addresses are blocked."),
            Self::Unsupported(scheme) => write!(f, "{scheme}: links are not opened here."),
            Self::Invalid => f.write_str("That is not a valid address."),
        }
    }
}

/// Whether the browser may open `url`. `internal` lists `host:port` pairs
/// served by the app itself on this machine (its MCP server), which pages
/// must not reach.
pub fn check_url(url: &str, internal: &[String]) -> Result<(), Blocked> {
    let lower = url.trim().to_ascii_lowercase();
    if lower == BLANK || lower.starts_with("about:blank#") || lower.starts_with("about:blank?") {
        return Ok(());
    }
    let parsed = Url::parse(url.trim()).map_err(|_| Blocked::Invalid)?;
    match parsed.scheme() {
        "http" | "https" => {
            let host = parsed.host_str().unwrap_or_default().trim_matches(['[', ']']);
            let local = matches!(host, "127.0.0.1" | "localhost" | "::1" | "0.0.0.0");
            if local && let Some(port) = parsed.port_or_known_default() {
                let id = format!("127.0.0.1:{port}");
                if internal.contains(&id) {
                    return Err(Blocked::Internal);
                }
            }
            Ok(())
        }
        "data" => Ok(()),
        "file" => Err(Blocked::LocalFile),
        "javascript" => Err(Blocked::Script),
        "about" | "edge" | "chrome" | "devtools" | "view-source" | "chrome-extension"
        | "extension" | "edge-extension" | "chrome-untrusted" | "blob" | "filesystem" => {
            Err(Blocked::Internal)
        }
        other => Err(Blocked::Unsupported(other.to_string())),
    }
}

/// A short label for a tab with no title yet: the host, or the URL.
pub fn short_label(url: &str) -> String {
    if url.is_empty() || url.eq_ignore_ascii_case(BLANK) {
        return "New tab".to_string();
    }
    match Url::parse(url) {
        Ok(u) if u.scheme() == "data" => "Local page".to_string(),
        Ok(u) => {
            u.host_str().map(|h| h.trim_start_matches("www.").to_string()).unwrap_or(url.into())
        }
        Err(_) => url.to_string(),
    }
}

/// A `data:` URL showing `html`, for local pages that need no network.
pub fn data_url(html: &str) -> String {
    let mut out = String::from("data:text/html;charset=utf-8,");
    for byte in html.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_becomes_a_url_or_a_search() {
        let n = |s: &str| normalize_input(s);
        assert_eq!(n("  "), None);
        assert_eq!(n("example.com").as_deref(), Some("https://example.com"));
        assert_eq!(n("docs.rs/gpui").as_deref(), Some("https://docs.rs/gpui"));
        assert_eq!(n("https://a.b/c?d=1").as_deref(), Some("https://a.b/c?d=1"));
        assert_eq!(n("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(n("localhost:3000/app").as_deref(), Some("http://localhost:3000/app"));
        assert_eq!(n("127.0.0.1:8080").as_deref(), Some("http://127.0.0.1:8080"));
        assert_eq!(n("example.com:8443/x").as_deref(), Some("https://example.com:8443/x"));
        assert_eq!(n("about:blank").as_deref(), Some("about:blank"));
        assert_eq!(n("rust gpui").as_deref(), Some("https://www.google.com/search?q=rust+gpui"));
        assert_eq!(
            n("what is 2+2?").as_deref(),
            Some("https://www.google.com/search?q=what+is+2%2B2%3F")
        );
        assert_eq!(n("gpui").as_deref(), Some("https://www.google.com/search?q=gpui"));
        assert_eq!(n("v1.2").as_deref(), Some("https://www.google.com/search?q=v1.2"));
        // An explicit scheme is kept; blocking decides about it.
        assert_eq!(n("file:///C:/x").as_deref(), Some("file:///C:/x"));
        assert_eq!(n("data:text/html,hi").as_deref(), Some("data:text/html,hi"));
    }

    #[test]
    fn blocking_rules() {
        let internal = vec!["127.0.0.1:4321".to_string()];
        let check = |u: &str| check_url(u, &internal);
        assert_eq!(check("https://example.com"), Ok(()));
        assert_eq!(check("http://localhost:3000"), Ok(()));
        assert_eq!(check("about:blank"), Ok(()));
        assert_eq!(check("data:text/html,hi"), Ok(()));
        assert_eq!(check("file:///C:/Windows/win.ini"), Err(Blocked::LocalFile));
        assert_eq!(check("FILE:///c:/x"), Err(Blocked::LocalFile));
        assert_eq!(check("edge://settings"), Err(Blocked::Internal));
        assert_eq!(check("chrome://version"), Err(Blocked::Internal));
        assert_eq!(check("devtools://devtools/x"), Err(Blocked::Internal));
        assert_eq!(check("view-source:https://a.com"), Err(Blocked::Internal));
        assert_eq!(check("about:settings"), Err(Blocked::Internal));
        assert_eq!(check("javascript:alert(1)"), Err(Blocked::Script));
        assert_eq!(check("http://127.0.0.1:4321/mcp"), Err(Blocked::Internal));
        assert_eq!(check("http://localhost:4321/mcp/x"), Err(Blocked::Internal));
        assert_eq!(check("http://127.0.0.1:4322/"), Ok(()));
        assert_eq!(check("mailto:a@b.c"), Err(Blocked::Unsupported("mailto".into())));
        assert_eq!(check("not a url"), Err(Blocked::Invalid));
    }

    #[test]
    fn labels_and_data_urls() {
        assert_eq!(short_label(""), "New tab");
        assert_eq!(short_label("about:blank"), "New tab");
        assert_eq!(short_label("https://www.example.com/a"), "example.com");
        assert_eq!(short_label("data:text/html,x"), "Local page");
        let url = data_url("<p>Hi & bye</p>");
        assert_eq!(url, "data:text/html;charset=utf-8,%3Cp%3EHi%20%26%20bye%3C%2Fp%3E");
        assert_eq!(check_url(&url, &[]), Ok(()));
    }
}
