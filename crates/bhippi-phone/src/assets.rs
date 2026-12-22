//! The phone app's files, built into the exe: packed once, named by their
//! content so a phone keeps them until Bhippi changes.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::http::{Request, Response};
use crate::wire::gzip;

pub struct Asset {
    pub content_type: &'static str,
    pub body: Vec<u8>,
    gzip: Option<Vec<u8>>,
    etag: String,
}

/// Asked again every time (a `304` when it is the same).
const CHECK: &str = "no-cache";
/// A name with its version in it never changes.
const KEEP: &str = "public, max-age=31536000, immutable";
const DAY: &str = "public, max-age=86400";

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";

/// The app's script, in the order its parts need.
const APP: &str = concat!(
    include_str!("../web/app.js"),
    include_str!("../web/chat.js"),
    include_str!("../web/widgets.js"),
    include_str!("../web/picker.js"),
    include_str!("../web/viewport.js"),
    include_str!("../web/talk.js"),
    include_str!("../web/control.js"),
    include_str!("../web/start.js"),
);

fn hash(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

struct Files {
    version: String,
    by_path: BTreeMap<&'static str, Asset>,
}

fn files() -> &'static Files {
    static FILES: OnceLock<Files> = OnceLock::new();
    FILES.get_or_init(|| {
        let app: &[(&'static str, &'static str, &[u8])] = &[
            ("/index.html", HTML, include_bytes!("../web/index.html")),
            ("/app.js", JS, APP.as_bytes()),
            ("/app.css", "text/css; charset=utf-8", include_bytes!("../web/app.css")),
            ("/widgets.css", "text/css; charset=utf-8", include_bytes!("../web/widgets.css")),
            ("/sw.js", JS, include_bytes!("../web/sw.js")),
            ("/pcm-worklet.js", JS, include_bytes!("../web/pcm-worklet.js")),
            (
                "/manifest.webmanifest",
                "application/manifest+json",
                include_bytes!("../web/manifest.webmanifest"),
            ),
            ("/icon.svg", "image/svg+xml", include_bytes!("../web/icon.svg")),
            ("/icon-192.png", "image/png", include_bytes!("../web/icon-192.png")),
            ("/icon-512.png", "image/png", include_bytes!("../web/icon-512.png")),
        ];
        // One version for all: the page, its script and its style belong together.
        let version = hash(&app.iter().flat_map(|(_, _, b)| b.iter().copied()).collect::<Vec<_>>());
        let by_path = app
            .iter()
            .map(|(path, content_type, bytes)| {
                let body = if matches!(*path, "/index.html" | "/sw.js" | "/app.js") {
                    String::from_utf8_lossy(bytes).replace("__VERSION__", &version).into_bytes()
                } else {
                    bytes.to_vec()
                };
                let gzip = gzip(&body, 9).filter(|z| z.len() * 10 < body.len() * 9);
                let etag = format!("\"{}\"", hash(&body));
                (*path, Asset { content_type, body, gzip, etag })
            })
            .collect();
        Files { version, by_path }
    })
}

/// The web app's version; a page with another one loads itself again.
pub fn version() -> &'static str {
    &files().version
}

/// The file served at `path`, if it is one of the app's.
pub fn get(path: &str) -> Option<&'static Asset> {
    files().by_path.get(if path == "/" { "/index.html" } else { path })
}

/// The answer to a request for one of the app's files.
pub fn respond(request: &Request) -> Option<Response> {
    let asset = get(&request.path)?;
    let cache = match request.path.as_str() {
        _ if request.query == format!("v={}", version()) => KEEP,
        p if p.starts_with("/icon") => DAY,
        _ => CHECK,
    };
    let known = request.header("if-none-match").is_some_and(|tags| tags.contains(&asset.etag));
    let packs = request.accepts_gzip();
    let response = match (&asset.gzip, known) {
        (_, true) => Response::new(304, asset.content_type, Vec::new()),
        (Some(gzip), _) if packs => {
            Response::new(200, asset.content_type, gzip.clone()).with("Content-Encoding", "gzip")
        }
        _ => Response::new(200, asset.content_type, asset.body.clone()),
    };
    Some(
        response
            .with("Cache-Control", cache)
            .with("ETag", asset.etag.clone())
            .with("Vary", "Accept-Encoding"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(path: &str, query: &str, headers: &[(&str, &str)]) -> Response {
        let lines: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        let q = if query.is_empty() { String::new() } else { format!("?{query}") };
        let text = format!("GET {path}{q} HTTP/1.1\r\nHost: localhost\r\n{lines}\r\n");
        let mut reader = std::io::BufReader::new(text.as_bytes());
        respond(&crate::http::read_request(&mut reader).unwrap().unwrap()).unwrap()
    }

    fn header<'a>(r: &'a Response, name: &str) -> Option<&'a str> {
        r.headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn every_file_the_page_links_is_served() {
        let html = String::from_utf8(get("/").unwrap().body.clone()).unwrap();
        let v = version();
        assert!(!html.contains("__VERSION__"));
        for path in ["/app.js", "/app.css", "/widgets.css"] {
            assert!(html.contains(&format!("{path}?v={v}")), "index.html links {path}");
        }
        for path in ["/manifest.webmanifest", "/icon-192.png"] {
            assert!(html.contains(path), "index.html links {path}");
            assert!(get(path).is_some(), "{path} is served");
        }
        let manifest: serde_json::Value =
            serde_json::from_slice(&get("/manifest.webmanifest").unwrap().body).unwrap();
        for icon in manifest["icons"].as_array().unwrap() {
            assert!(get(icon["src"].as_str().unwrap()).is_some());
        }
        assert!(get("/../Cargo.toml").is_none());
    }

    #[test]
    fn files_travel_packed_once_and_are_kept() {
        let v = format!("v={}", version());
        let first = ask("/app.js", &v, &[("Accept-Encoding", "gzip, deflate, br")]);
        assert_eq!(header(&first, "Content-Encoding"), Some("gzip"));
        assert_eq!(header(&first, "Cache-Control"), Some(KEEP));
        assert!(first.body.len() * 3 < get("/app.js").unwrap().body.len());
        let plain = ask("/app.js", "v=old", &[]);
        assert_eq!(header(&plain, "Content-Encoding"), None);
        assert_eq!(header(&plain, "Cache-Control"), Some(CHECK), "an old name is not kept");
        let tag = header(&plain, "ETag").unwrap();
        let again = ask("/app.js", "", &[("If-None-Match", tag)]);
        assert_eq!((again.status, again.body.len()), (304, 0));
    }
}
