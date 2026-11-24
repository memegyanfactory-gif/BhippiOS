//! Deepgram's pre-recorded transcription API: each VAD segment is uploaded
//! as a WAV file with the user's key. Errors never contain the key.

use std::time::Duration;

use crate::stt::SpeechToText;
use crate::{SAMPLE_RATE, VoiceError, wav};

const URL: &str = "https://api.deepgram.com/v1/listen";

pub struct Deepgram {
    key: String,
    agent: ureq::Agent,
}

impl Deepgram {
    pub fn new(key: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .timeout_connect(Some(Duration::from_secs(5)))
            .user_agent("BhippiOS/0.1")
            .build()
            .into();
        Self { key, agent }
    }
}

/// Query parameters: the model, punctuation, and the phrases as key terms
/// (Nova-3 listens harder for them).
pub fn query(phrases: &[String]) -> Vec<(&'static str, String)> {
    let mut query = vec![
        ("model", "nova-3".to_string()),
        ("smart_format", "true".to_string()),
        ("language", "en".to_string()),
    ];
    let mut terms: Vec<&str> = phrases.iter().flat_map(|p| p.split_whitespace()).collect();
    terms.sort_unstable();
    terms.dedup();
    query.extend(terms.into_iter().map(|t| ("keyterm", t.to_string())));
    query
}

/// The transcript in a pre-recorded response.
pub fn parse_response(body: &serde_json::Value) -> Result<String, VoiceError> {
    body.pointer("/results/channels/0/alternatives/0/transcript")
        .and_then(|t| t.as_str())
        .map(|t| t.trim().to_string())
        .ok_or_else(|| VoiceError::Deepgram("unexpected response".into()))
}

fn describe(err: ureq::Error) -> VoiceError {
    VoiceError::Deepgram(match err {
        ureq::Error::StatusCode(401 | 403) => "the API key was refused".into(),
        ureq::Error::StatusCode(402) => "the account is out of credit".into(),
        ureq::Error::StatusCode(429) => "too many requests; try again shortly".into(),
        ureq::Error::StatusCode(code) => format!("the service answered {code}"),
        ureq::Error::Timeout(_) => "timed out".into(),
        _ => "could not reach api.deepgram.com".into(),
    })
}

impl SpeechToText for Deepgram {
    fn name(&self) -> &'static str {
        "Deepgram"
    }

    fn transcribe(&mut self, audio: &[f32], phrases: &[String]) -> Result<String, VoiceError> {
        if audio.is_empty() {
            return Ok(String::new());
        }
        let body = wav::encode(audio, SAMPLE_RATE);
        let mut request = self
            .agent
            .post(URL)
            .header("Authorization", &format!("Token {}", self.key))
            .header("Content-Type", "audio/wav");
        for (k, v) in query(phrases) {
            request = request.query(k, v);
        }
        let mut response = request.send(&body[..]).map_err(describe)?;
        let json: serde_json::Value = response
            .body_mut()
            .read_json()
            .map_err(|_| VoiceError::Deepgram("unreadable response".into()))?;
        parse_response(&json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_transcript() {
        let body = serde_json::json!({
            "metadata": {"request_id": "x"},
            "results": {"channels": [{"alternatives": [
                {"transcript": " Make a new project. ", "confidence": 0.98}
            ]}]}
        });
        assert_eq!(parse_response(&body).unwrap(), "Make a new project.");
        assert!(parse_response(&serde_json::json!({"err_code": "x"})).is_err());
    }

    #[test]
    fn phrases_become_key_terms_once() {
        let q = query(&["Chamunda".into(), "Chamunda end".into(), "start typing".into()]);
        let terms: Vec<&str> =
            q.iter().filter(|(k, _)| *k == "keyterm").map(|(_, v)| v.as_str()).collect();
        assert_eq!(terms, vec!["Chamunda", "end", "start", "typing"]);
        assert!(q.contains(&("model", "nova-3".into())));
    }

    #[test]
    fn errors_never_hold_the_key() {
        let err = describe(ureq::Error::StatusCode(401));
        assert_eq!(err.to_string(), "Deepgram: the API key was refused");
        let dg = Deepgram::new("secret-test-value".into());
        // An empty segment never reaches the network.
        let mut dg = dg;
        assert_eq!(dg.transcribe(&[], &[]).unwrap(), "");
    }
}
