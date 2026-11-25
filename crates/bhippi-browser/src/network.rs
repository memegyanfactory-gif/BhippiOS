//! A tab's recent network requests, built from DevTools `Network.*` events.
//! Pure logic: the browser thread feeds it each event's JSON.

use std::collections::VecDeque;

use serde_json::Value;

/// How many requests each tab keeps.
pub const NETWORK_KEEP: usize = 300;

/// The DevTools events the log listens to.
pub const NETWORK_EVENTS: [&str; 4] = [
    "Network.requestWillBeSent",
    "Network.responseReceived",
    "Network.loadingFinished",
    "Network.loadingFailed",
];

/// One request as `browser_network` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetRequest {
    /// DevTools' request id, for fetching the response body.
    pub id: String,
    pub method: String,
    pub url: String,
    /// HTTP status once the response arrived.
    pub status: Option<u16>,
    /// "Document", "Script", "XHR", "Fetch", "Image", …
    pub kind: String,
    pub mime: Option<String>,
    /// Bytes received over the network (compressed), once finished.
    pub size: Option<u64>,
    pub finished: bool,
    /// Why it failed ("net::ERR_…", "canceled").
    pub failed: Option<String>,
}

/// A tab's request log, oldest first.
#[derive(Debug, Clone, Default)]
pub struct NetworkLog {
    entries: VecDeque<NetRequest>,
}

impl NetworkLog {
    pub fn entries(&self) -> Vec<NetRequest> {
        self.entries.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn find(&mut self, id: &str) -> Option<&mut NetRequest> {
        self.entries.iter_mut().rev().find(|e| e.id == id)
    }

    /// Applies one DevTools event. Unknown events and bad JSON are ignored.
    pub fn apply(&mut self, event: &str, json: &str) {
        let Ok(value) = serde_json::from_str::<Value>(json) else { return };
        let Some(id) = value.get("requestId").and_then(Value::as_str) else { return };
        let str_at = |ptr: &str| value.pointer(ptr).and_then(Value::as_str).map(str::to_string);
        match event {
            "Network.requestWillBeSent" => {
                let url = str_at("/request/url").unwrap_or_default();
                // Data URLs are the page's own content, not network traffic.
                if url.starts_with("data:") {
                    return;
                }
                let method = str_at("/request/method").unwrap_or_else(|| "GET".into());
                let kind = str_at("/type").unwrap_or_else(|| "Other".into());
                // A redirect reuses the id: the earlier hop gets its status, a new entry follows.
                if let Some(status) =
                    value.pointer("/redirectResponse/status").and_then(Value::as_f64)
                    && let Some(prev) = self.find(id)
                {
                    prev.status = Some(status as u16);
                    prev.finished = true;
                    prev.id = format!("{id}-redirect");
                }
                if self.entries.len() >= NETWORK_KEEP {
                    self.entries.pop_front();
                }
                self.entries.push_back(NetRequest {
                    id: id.to_string(),
                    method,
                    url,
                    kind,
                    ..NetRequest::default()
                });
            }
            "Network.responseReceived" => {
                let kind = str_at("/type");
                let status = value.pointer("/response/status").and_then(Value::as_f64);
                let mime = str_at("/response/mimeType");
                if let Some(entry) = self.find(id) {
                    entry.status = status.map(|s| s as u16);
                    entry.mime = mime.filter(|m| !m.is_empty());
                    if let Some(kind) = kind {
                        entry.kind = kind;
                    }
                }
            }
            "Network.loadingFinished" => {
                let size = value.get("encodedDataLength").and_then(Value::as_f64);
                if let Some(entry) = self.find(id) {
                    entry.finished = true;
                    entry.size = size.map(|s| s.max(0.) as u64);
                }
            }
            "Network.loadingFailed" => {
                let canceled = value.get("canceled").and_then(Value::as_bool) == Some(true);
                let text = str_at("/errorText").unwrap_or_else(|| "failed".into());
                if let Some(entry) = self.find(id) {
                    entry.finished = true;
                    entry.failed = Some(if canceled { "canceled".into() } else { text });
                }
            }
            _ => {}
        }
    }
}

/// "1.2 MB", "340 B": a byte count for people.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    while value >= 1000. && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    if value >= 100. {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit]).replace(".0 ", " ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_build_requests() {
        let mut log = NetworkLog::default();
        log.apply(
            "Network.requestWillBeSent",
            r#"{"requestId":"1","type":"Document","request":{"url":"https://a.test/","method":"GET"}}"#,
        );
        log.apply(
            "Network.requestWillBeSent",
            r#"{"requestId":"2","type":"Fetch","request":{"url":"https://a.test/api","method":"POST"}}"#,
        );
        log.apply(
            "Network.requestWillBeSent",
            r#"{"requestId":"3","type":"Image","request":{"url":"data:image/png;base64,xx","method":"GET"}}"#,
        );
        log.apply(
            "Network.responseReceived",
            r#"{"requestId":"1","type":"Document","response":{"status":200,"mimeType":"text/html"}}"#,
        );
        log.apply("Network.loadingFinished", r#"{"requestId":"1","encodedDataLength":5120}"#);
        log.apply(
            "Network.loadingFailed",
            r#"{"requestId":"2","errorText":"net::ERR_CONNECTION_REFUSED","canceled":false}"#,
        );
        log.apply("Network.loadingFinished", "not json");
        log.apply("Network.somethingElse", r#"{"requestId":"1"}"#);
        let entries = log.entries();
        assert_eq!(entries.len(), 2, "data: URLs are skipped");
        assert_eq!(entries[0].status, Some(200));
        assert_eq!(entries[0].mime.as_deref(), Some("text/html"));
        assert_eq!(entries[0].size, Some(5120));
        assert!(entries[0].finished && entries[0].failed.is_none());
        assert_eq!(entries[1].method, "POST");
        assert_eq!(entries[1].kind, "Fetch");
        assert_eq!(entries[1].failed.as_deref(), Some("net::ERR_CONNECTION_REFUSED"));
    }

    #[test]
    fn redirects_and_the_cap() {
        let mut log = NetworkLog::default();
        log.apply(
            "Network.requestWillBeSent",
            r#"{"requestId":"7","type":"Document","request":{"url":"http://a.test/","method":"GET"}}"#,
        );
        log.apply(
            "Network.requestWillBeSent",
            r#"{"requestId":"7","type":"Document","request":{"url":"https://a.test/","method":"GET"},"redirectResponse":{"status":301}}"#,
        );
        let entries = log.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[0].status, entries[0].id.as_str()), (Some(301), "7-redirect"));
        assert_eq!((entries[1].url.as_str(), entries[1].id.as_str()), ("https://a.test/", "7"));

        for n in 0..NETWORK_KEEP + 5 {
            log.apply(
                "Network.requestWillBeSent",
                &format!(r#"{{"requestId":"r{n}","request":{{"url":"https://a.test/{n}"}}}}"#),
            );
        }
        assert_eq!(log.len(), NETWORK_KEEP);
        assert_eq!(log.entries().last().unwrap().id, format!("r{}", NETWORK_KEEP + 4));
    }

    #[test]
    fn sizes_read_well() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1000), "1 KB");
        assert_eq!(human_size(1500), "1.5 KB");
        assert_eq!(human_size(12_400_000), "12.4 MB");
        assert_eq!(human_size(340_000_000), "340 MB");
        assert_eq!(human_size(2_000_000_000), "2 GB");
    }
}
