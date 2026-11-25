//! The one place the updater touches the network, behind a trait so tests
//! use fixtures. `BHIPPI_OFFLINE` stops every request before it is made.

use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::UpdateError;

/// A response: status, redirect target, and the body as a stream.
pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

impl Response {
    /// Reads the body as text, up to `limit` bytes.
    pub fn text(self, limit: u64) -> Result<String, UpdateError> {
        let mut text = String::new();
        self.body
            .take(limit)
            .read_to_string(&mut text)
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        Ok(text)
    }
}

/// A GET that does not follow redirects (the caller decides, so the token
/// never reaches a host other than GitHub's API).
pub trait Http: Send + Sync {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, UpdateError>;
}

/// Whether `BHIPPI_OFFLINE` is set: CI and offline runs make no requests.
pub fn offline() -> bool {
    std::env::var_os("BHIPPI_OFFLINE").is_some_and(|v| !v.is_empty() && v != "0")
}

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

/// How many requests [`UreqHttp`] has sent in this process (the smoke run
/// checks it stays 0 offline).
pub fn requests_sent() -> usize {
    REQUESTS.load(Ordering::SeqCst)
}

/// The real client.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            // Downloads can be large; only stalls end them.
            .timeout_recv_body(Some(Duration::from_secs(60)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .user_agent(concat!("BhippiOS-updater/", env!("CARGO_PKG_VERSION")))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent }
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, UpdateError> {
        if offline() {
            return Err(UpdateError::Offline);
        }
        if !url.starts_with("https://") {
            return Err(UpdateError::Network("refusing a non-https URL".into()));
        }
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        REQUESTS.fetch_add(1, Ordering::SeqCst);
        // ureq's errors name the URL at most, never request headers.
        let response = request.call().map_err(|e| UpdateError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let location =
            response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
        let length = response.body().content_length();
        let body = Box::new(response.into_body().into_reader());
        Ok(Response { status, location, length, body })
    }
}
