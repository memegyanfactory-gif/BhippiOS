//! The page a tab shows when a site cannot be reached (offline, unknown
//! host, timeout): Bhippi's own, instead of a blank or WebView2's page.

/// Why a navigation failed, from WebView2's `COREWEBVIEW2_WEB_ERROR_STATUS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadFailure {
    /// The network is down.
    Offline,
    /// The host name did not resolve (often also offline).
    HostNotFound,
    TimedOut,
    /// The server refused or reset the connection.
    Refused,
    /// The site's certificate is not valid.
    Certificate,
    Other,
}

impl LoadFailure {
    /// Maps a WebView2 web error status; `None` for statuses that are not a
    /// failure worth a page (a cancelled navigation, e.g. the user typed again).
    pub fn from_status(status: i32) -> Option<Self> {
        Some(match status {
            // UNKNOWN (also reported for downloads) and OPERATION_CANCELED
            // (a newer navigation, or one Bhippi refused).
            0 | 14 => return None,
            // DISCONNECTED
            11 => Self::Offline,
            // HOST_NAME_NOT_RESOLVED
            13 => Self::HostNotFound,
            // TIMEOUT
            7 => Self::TimedOut,
            // SERVER_UNREACHABLE, CONNECTION_ABORTED, CONNECTION_RESET, CANNOT_CONNECT
            6 | 9 | 10 | 12 => Self::Refused,
            // The certificate statuses.
            1..=5 => Self::Certificate,
            _ => Self::Other,
        })
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Offline => "You're offline",
            Self::HostNotFound => "Can't find this site",
            Self::TimedOut => "The site took too long to answer",
            Self::Refused => "Can't connect to this site",
            Self::Certificate => "This site's certificate isn't valid",
            Self::Other => "This page didn't load",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Offline => {
                "Bhippi can't reach the internet. Check your Wi-Fi or network cable, then try again."
            }
            Self::HostNotFound => {
                "The address may be mistyped, or this PC may be offline. Check the address and your connection."
            }
            Self::TimedOut => {
                "The server may be busy or your connection slow. Try again in a moment."
            }
            Self::Refused => {
                "The server refused the connection or isn't running. For a local dev server, check that it has started."
            }
            Self::Certificate => "The connection isn't private, so the page was not loaded.",
            Self::Other => "Something went wrong while loading the page.",
        }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The HTML for a failed load of `url`, with a "Try again" link back to it.
pub fn error_page(url: &str, failure: LoadFailure) -> String {
    let shown = escape(&url.chars().take(200).collect::<String>());
    let retry = if url.starts_with("http://") || url.starts_with("https://") {
        format!("<a class=\"btn\" href=\"{}\">Try again</a>", escape(url))
    } else {
        String::new()
    };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>\
         :root{{color-scheme:light dark;--bg:#fafafa;--fg:#1d1d1d;--muted:#5f5f5f;--btn:#e9e9e9}}\
         @media (prefers-color-scheme:dark){{:root{{--bg:#1e1e1e;--fg:#e8e8e8;--muted:#a0a0a0;--btn:#2c2c2c}}}}\
         body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;\
         background:var(--bg);color:var(--fg);font:15px/1.55 'Segoe UI',sans-serif}}\
         main{{max-width:440px;padding:24px;text-align:center}}h1{{font-size:20px;font-weight:600;margin:12px 0 6px}}\
         p{{color:var(--muted);margin:0 0 6px}}code{{font:12px Cascadia Code,Consolas,monospace;color:var(--muted);word-break:break-all}}\
         .btn{{display:inline-block;margin-top:16px;padding:6px 14px;border-radius:6px;background:var(--btn);color:var(--fg);text-decoration:none}}\
         svg{{opacity:.55}}</style></head><body><main>\
         <svg width=\"40\" height=\"40\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\"><circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M2 12h20M12 2a15 15 0 0 1 0 20M12 2a15 15 0 0 0 0 20\"/></svg>\
         <h1>{title}</h1><p>{detail}</p><code>{shown}</code><br>{retry}</main></body></html>",
        title = failure.title(),
        detail = failure.detail(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map_to_failures() {
        assert_eq!(LoadFailure::from_status(11), Some(LoadFailure::Offline));
        assert_eq!(LoadFailure::from_status(13), Some(LoadFailure::HostNotFound));
        assert_eq!(LoadFailure::from_status(14), None);
        assert_eq!(LoadFailure::from_status(3), Some(LoadFailure::Certificate));
        assert_eq!(LoadFailure::from_status(99), Some(LoadFailure::Other));
    }

    #[test]
    fn page_escapes_the_address_and_links_back() {
        let page = error_page("https://example.com/?q=<b>\"x\"", LoadFailure::Offline);
        assert!(page.contains("You're offline"));
        assert!(page.contains("&lt;b&gt;"));
        assert!(!page.contains("<b>"));
        assert!(page.contains("href=\"https://example.com/?q=&lt;b&gt;&quot;x&quot;\""));
        // No retry link for a non-web address.
        assert!(!error_page("data:text/html,hi", LoadFailure::Other).contains("Try again"));
    }
}
