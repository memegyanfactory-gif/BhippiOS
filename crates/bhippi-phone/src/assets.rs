//! The phone app's files, built into the exe.

pub struct Asset {
    pub content_type: &'static str,
    pub body: &'static [u8],
    pub cache: &'static str,
}

const NO_CACHE: &str = "no-cache";
const DAY: &str = "public, max-age=86400";

/// The file served at `path`, if it is one of the app's.
pub fn get(path: &str) -> Option<Asset> {
    let (content_type, body, cache): (&str, &[u8], &str) = match path {
        "/" | "/index.html" => {
            ("text/html; charset=utf-8", include_bytes!("../web/index.html"), NO_CACHE)
        }
        "/app.js" => ("text/javascript; charset=utf-8", include_bytes!("../web/app.js"), NO_CACHE),
        "/app.css" => ("text/css; charset=utf-8", include_bytes!("../web/app.css"), NO_CACHE),
        "/sw.js" => ("text/javascript; charset=utf-8", include_bytes!("../web/sw.js"), NO_CACHE),
        "/pcm-worklet.js" => {
            ("text/javascript; charset=utf-8", include_bytes!("../web/pcm-worklet.js"), NO_CACHE)
        }
        "/manifest.webmanifest" => {
            ("application/manifest+json", include_bytes!("../web/manifest.webmanifest"), NO_CACHE)
        }
        "/icon.svg" => ("image/svg+xml", include_bytes!("../web/icon.svg"), DAY),
        "/icon-192.png" => ("image/png", include_bytes!("../web/icon-192.png"), DAY),
        "/icon-512.png" => ("image/png", include_bytes!("../web/icon-512.png"), DAY),
        _ => return None,
    };
    Some(Asset { content_type, body, cache })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_file_the_page_links_is_served() {
        let html = std::str::from_utf8(super::get("/").unwrap().body).unwrap();
        for path in ["/app.js", "/app.css", "/manifest.webmanifest", "/icon-192.png"] {
            assert!(html.contains(path), "index.html links {path}");
            assert!(super::get(path).is_some(), "{path} is served");
        }
        let manifest =
            std::str::from_utf8(super::get("/manifest.webmanifest").unwrap().body).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        for icon in manifest["icons"].as_array().unwrap() {
            assert!(super::get(icon["src"].as_str().unwrap()).is_some());
        }
        assert!(super::get("/../Cargo.toml").is_none());
    }
}
