//! Requests to GitHub, behind a trait so tests answer from fixtures.

use std::io::Read;
use std::time::Duration;

use crate::GitHubError;

/// An answer: status and body text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// One request: method, URL, headers and an optional body.
pub trait Http: Send + Sync {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Reply, GitHubError>;
}

/// Whether `BHIPPI_OFFLINE` is set: no requests at all.
pub fn offline() -> bool {
    std::env::var_os("BHIPPI_OFFLINE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Only these hosts, only over https.
pub fn allowed_url(url: &str) -> bool {
    ["https://github.com/", "https://api.github.com/"].iter().any(|p| url.starts_with(p))
}

/// The real client (ureq), no redirects followed.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_recv_body(Some(Duration::from_secs(20)))
            .user_agent(concat!("BhippiOS/", env!("CARGO_PKG_VERSION")))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent }
    }
}

impl Http for UreqHttp {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Reply, GitHubError> {
        if offline() {
            return Err(GitHubError::Offline);
        }
        if !allowed_url(url) {
            return Err(GitHubError::Network("refusing a URL that is not GitHub's".into()));
        }
        let network = |e: ureq::Error| GitHubError::Network(e.to_string());
        let response = match method {
            "GET" => {
                let mut request = self.agent.get(url);
                for (name, value) in headers {
                    request = request.header(*name, *value);
                }
                request.call().map_err(network)?
            }
            "POST" | "PATCH" => {
                let mut request =
                    if method == "POST" { self.agent.post(url) } else { self.agent.patch(url) };
                for (name, value) in headers {
                    request = request.header(*name, *value);
                }
                request.send(body.unwrap_or_default()).map_err(network)?
            }
            other => return Err(GitHubError::Network(format!("unsupported method {other}"))),
        };
        let status = response.status().as_u16();
        let mut text = String::new();
        response
            .into_body()
            .into_reader()
            .take(4 * 1024 * 1024)
            .read_to_string(&mut text)
            .map_err(|e| GitHubError::Network(e.to_string()))?;
        Ok(Reply { status, body: text })
    }
}

/// A fake for tests: answers in order, remembering what was asked.
#[derive(Default)]
pub struct Fixtures {
    pub replies: std::sync::Mutex<std::collections::VecDeque<Reply>>,
    pub asked: std::sync::Mutex<Vec<(String, String, Option<String>)>>,
}

impl Fixtures {
    pub fn new(replies: impl IntoIterator<Item = (u16, &'static str)>) -> Self {
        let replies = replies.into_iter().map(|(status, body)| Reply { status, body: body.into() });
        Self { replies: std::sync::Mutex::new(replies.collect()), asked: Default::default() }
    }
}

impl Http for Fixtures {
    fn send(
        &self,
        method: &str,
        url: &str,
        _headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Reply, GitHubError> {
        self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((
            method.into(),
            url.into(),
            body.map(str::to_string),
        ));
        self.replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
            .ok_or_else(|| GitHubError::Network("no more fixtures".into()))
    }
}
