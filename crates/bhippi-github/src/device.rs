//! GitHub's OAuth device flow
//! (<https://docs.github.com/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow>):
//!
//! 1. `POST github.com/login/device/code` with the client id and scopes
//!    gives a device code, a short user code and how often to poll.
//! 2. The user opens github.com/login/device and types the user code.
//! 3. Bhippi polls `POST github.com/login/oauth/access_token` until GitHub
//!    answers with a token, says the code expired, or the user declined.
//!    `slow_down` adds 5 seconds to the interval for good.
//!
//! [`DeviceFlow`] is the pure part: given each poll's answer and the time,
//! it says whether to wait (and how long), or that the flow is over.

use std::time::Duration;

use serde::Deserialize;

use crate::GitHubError;
use crate::http::Http;

pub const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
pub const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// GitHub's answer to step 1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    /// What the user types on GitHub, e.g. `WDJB-MJHT`.
    pub user_code: String,
    pub verification_uri: String,
    /// Seconds the codes stay valid.
    pub expires_in: u64,
    /// Seconds to wait between polls.
    #[serde(default = "default_interval")]
    pub interval: u64,
}

fn default_interval() -> u64 {
    5
}

/// One poll's meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PollOutcome {
    /// The user has not finished on GitHub yet.
    Pending,
    /// Too fast: wait longer from now on.
    SlowDown {
        interval: Option<u64>,
    },
    Token {
        token: String,
        scopes: String,
    },
    Expired,
    Denied,
    /// Anything else GitHub reports (a bad client id, device flow off, …).
    Failed(String),
}

/// What to do after a poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Poll again after this long.
    Wait(Duration),
    /// Signed in.
    Done { token: String, scopes: String },
    /// Over, with a message for the user.
    Failed(String),
}

/// A device flow in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFlow {
    pub code: DeviceCode,
    /// Seconds between polls now (grows with `slow_down`).
    pub interval: u64,
    /// When the code stops working, in the caller's clock (seconds).
    pub expires_at: u64,
}

impl DeviceFlow {
    pub fn new(code: DeviceCode, now_secs: u64) -> Self {
        let interval = code.interval.max(1);
        let expires_at = now_secs + code.expires_in;
        Self { code, interval, expires_at }
    }

    /// How long to wait before the first poll.
    pub fn first_wait(&self) -> Duration {
        Duration::from_secs(self.interval)
    }

    /// Decides what a poll's answer means at `now_secs`.
    pub fn on_poll(&mut self, outcome: PollOutcome, now_secs: u64) -> Step {
        let expired = || Step::Failed("The code expired before it was entered. Try again.".into());
        match outcome {
            PollOutcome::Token { token, scopes } => Step::Done { token, scopes },
            PollOutcome::Denied => Step::Failed("Sign-in was cancelled on GitHub.".into()),
            PollOutcome::Expired => expired(),
            PollOutcome::Failed(why) => Step::Failed(why),
            _ if now_secs >= self.expires_at => expired(),
            PollOutcome::Pending => Step::Wait(Duration::from_secs(self.interval)),
            PollOutcome::SlowDown { interval } => {
                // GitHub says the new interval; else add 5 s as the spec says.
                self.interval = interval.unwrap_or(self.interval + 5).max(self.interval + 1);
                Step::Wait(Duration::from_secs(self.interval))
            }
        }
    }
}

/// Reads step 1's answer.
pub fn parse_device_code(status: u16, body: &str) -> Result<DeviceCode, GitHubError> {
    if let Some(error) = oauth_error(body) {
        return Err(GitHubError::Refused(describe_error(&error.0, error.1.as_deref())));
    }
    if status != 200 {
        return Err(match status {
            404 => GitHubError::Refused(
                "GitHub does not know that client id (check Settings › Git).".into(),
            ),
            s => GitHubError::Status(s),
        });
    }
    serde_json::from_str(body).map_err(|e| GitHubError::Parse(e.to_string()))
}

/// Reads a poll's answer.
pub fn parse_poll(status: u16, body: &str) -> PollOutcome {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        #[serde(default)]
        scope: String,
    }
    if let Ok(token) = serde_json::from_str::<Token>(body)
        && !token.access_token.is_empty()
    {
        return PollOutcome::Token { token: token.access_token, scopes: token.scope };
    }
    match oauth_error(body) {
        Some((code, _, interval)) if code == "authorization_pending" => {
            let _ = interval;
            PollOutcome::Pending
        }
        Some((code, _, interval)) if code == "slow_down" => PollOutcome::SlowDown { interval },
        Some((code, _, _)) if code == "expired_token" => PollOutcome::Expired,
        Some((code, _, _)) if code == "access_denied" => PollOutcome::Denied,
        Some((code, description, _)) => {
            PollOutcome::Failed(describe_error(&code, description.as_deref()))
        }
        None => PollOutcome::Failed(format!("GitHub answered HTTP {status} without a token.")),
    }
}

/// `{"error": …, "error_description": …, "interval": …}`.
fn oauth_error(body: &str) -> Option<(String, Option<String>, Option<u64>)> {
    #[derive(Deserialize)]
    struct Error {
        error: String,
        #[serde(default)]
        error_description: Option<String>,
        #[serde(default)]
        interval: Option<u64>,
    }
    let error: Error = serde_json::from_str(body).ok()?;
    Some((error.error, error.error_description, error.interval))
}

fn describe_error(code: &str, description: Option<&str>) -> String {
    match code {
        "device_flow_disabled" => "Device flow is off for this OAuth App: tick \"Enable Device \
             Flow\" in its settings on GitHub."
            .into(),
        "incorrect_client_credentials" => {
            "GitHub does not know that client id (check Settings › Git).".into()
        }
        "unsupported_grant_type" | "incorrect_device_code" => {
            "GitHub did not accept the sign-in request. Try again.".into()
        }
        other => match description {
            Some(d) if !d.is_empty() => format!("GitHub: {d}"),
            _ => format!("GitHub: {other}"),
        },
    }
}

/// Step 1: asks GitHub for a device and user code.
pub fn start(http: &dyn Http, client_id: &str, scopes: &str) -> Result<DeviceCode, GitHubError> {
    let body = form(&[("client_id", client_id), ("scope", scopes)]);
    let reply = http.send(
        "POST",
        DEVICE_CODE_URL,
        &[("Accept", "application/json"), ("Content-Type", "application/x-www-form-urlencoded")],
        Some(&body),
    )?;
    parse_device_code(reply.status, &reply.body)
}

/// Step 3: one poll.
pub fn poll(http: &dyn Http, client_id: &str, device_code: &str) -> PollOutcome {
    let body =
        form(&[("client_id", client_id), ("device_code", device_code), ("grant_type", GRANT_TYPE)]);
    match http.send(
        "POST",
        TOKEN_URL,
        &[("Accept", "application/json"), ("Content-Type", "application/x-www-form-urlencoded")],
        Some(&body),
    ) {
        Ok(reply) => parse_poll(reply.status, &reply.body),
        // A dropped connection is worth another try.
        Err(GitHubError::Network(_)) => PollOutcome::Pending,
        Err(err) => PollOutcome::Failed(err.to_string()),
    }
}

/// `application/x-www-form-urlencoded`.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Fixtures;

    const CODE: &str = include_str!("../tests/fixtures/device_code.json");
    const PENDING: &str = include_str!("../tests/fixtures/poll_pending.json");
    const SLOW: &str = include_str!("../tests/fixtures/poll_slow_down.json");
    const TOKEN: &str = include_str!("../tests/fixtures/poll_token.json");
    const EXPIRED: &str = include_str!("../tests/fixtures/poll_expired.json");
    const DENIED: &str = include_str!("../tests/fixtures/poll_denied.json");
    const DISABLED: &str = include_str!("../tests/fixtures/device_flow_disabled.json");

    #[test]
    fn device_code_is_read() {
        let code = parse_device_code(200, CODE).unwrap();
        assert_eq!(code.user_code, "WDJB-MJHT");
        assert_eq!(code.verification_uri, "https://github.com/login/device");
        assert_eq!(code.interval, 5);
        assert_eq!(code.expires_in, 900);
        assert!(
            matches!(parse_device_code(200, DISABLED), Err(GitHubError::Refused(m)) if m.contains("Enable Device Flow"))
        );
        assert!(matches!(parse_device_code(404, "Not Found"), Err(GitHubError::Refused(_))));
    }

    #[test]
    fn poll_answers_are_read() {
        assert_eq!(parse_poll(200, PENDING), PollOutcome::Pending);
        assert_eq!(parse_poll(200, SLOW), PollOutcome::SlowDown { interval: Some(10) });
        assert_eq!(
            parse_poll(200, TOKEN),
            PollOutcome::Token {
                token: "gho_FAKEexampleTOKENforTESTSonly000000".into(),
                scopes: "repo".into()
            }
        );
        assert_eq!(parse_poll(200, EXPIRED), PollOutcome::Expired);
        assert_eq!(parse_poll(200, DENIED), PollOutcome::Denied);
        assert!(matches!(parse_poll(502, "<html>"), PollOutcome::Failed(_)));
    }

    #[test]
    fn the_state_machine_waits_slows_down_and_finishes() {
        let code = parse_device_code(200, CODE).unwrap();
        let mut flow = DeviceFlow::new(code, 1_000);
        assert_eq!(flow.first_wait(), Duration::from_secs(5));
        assert_eq!(flow.on_poll(PollOutcome::Pending, 1_005), Step::Wait(Duration::from_secs(5)));
        // slow_down with GitHub's interval, then without (adds 5).
        assert_eq!(
            flow.on_poll(PollOutcome::SlowDown { interval: Some(10) }, 1_010),
            Step::Wait(Duration::from_secs(10))
        );
        assert_eq!(
            flow.on_poll(PollOutcome::SlowDown { interval: None }, 1_020),
            Step::Wait(Duration::from_secs(15))
        );
        // Stays slower afterwards.
        assert_eq!(flow.on_poll(PollOutcome::Pending, 1_035), Step::Wait(Duration::from_secs(15)));
        assert_eq!(
            flow.on_poll(parse_poll(200, TOKEN), 1_050),
            Step::Done {
                token: "gho_FAKEexampleTOKENforTESTSonly000000".into(),
                scopes: "repo".into()
            }
        );
    }

    #[test]
    fn the_flow_ends_on_expiry_denial_and_errors() {
        let code = parse_device_code(200, CODE).unwrap();
        let mut flow = DeviceFlow::new(code.clone(), 0);
        // Past expires_in, a pending answer ends it.
        assert!(
            matches!(flow.on_poll(PollOutcome::Pending, 900), Step::Failed(m) if m.contains("expired"))
        );
        let mut flow = DeviceFlow::new(code.clone(), 0);
        assert!(matches!(flow.on_poll(parse_poll(200, EXPIRED), 10), Step::Failed(_)));
        let mut flow = DeviceFlow::new(code.clone(), 0);
        assert!(
            matches!(flow.on_poll(parse_poll(200, DENIED), 10), Step::Failed(m) if m.contains("cancelled"))
        );
        let mut flow = DeviceFlow::new(code, 0);
        assert!(
            matches!(flow.on_poll(parse_poll(200, DISABLED), 10), Step::Failed(m) if m.contains("Device Flow"))
        );
    }

    #[test]
    fn requests_go_to_github_with_a_form_body() {
        let http = Fixtures::new([(200, CODE), (200, PENDING), (200, TOKEN)]);
        let code = start(&http, "Ov23liABCDEF12345678", "repo").unwrap();
        assert_eq!(poll(&http, "Ov23liABCDEF12345678", &code.device_code), PollOutcome::Pending);
        assert!(matches!(
            poll(&http, "Ov23liABCDEF12345678", &code.device_code),
            PollOutcome::Token { .. }
        ));
        let asked = http.asked.lock().unwrap();
        assert_eq!(asked[0].1, DEVICE_CODE_URL);
        assert_eq!(asked[0].2.as_deref(), Some("client_id=Ov23liABCDEF12345678&scope=repo"));
        assert_eq!(asked[1].1, TOKEN_URL);
        assert!(
            asked[1]
                .2
                .as_deref()
                .unwrap()
                .contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code")
        );
        drop(asked);
        // A network hiccup while polling just means "try again".
        assert_eq!(poll(&http, "x", "y"), PollOutcome::Pending);
    }

    #[test]
    fn form_encoding() {
        assert_eq!(form(&[("a", "b c"), ("d", "e&f=g")]), "a=b+c&d=e%26f%3Dg");
    }
}
