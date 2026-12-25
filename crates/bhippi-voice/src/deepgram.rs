//! Deepgram with the user's key: the pre-recorded transcription API (each
//! VAD segment uploaded as a WAV file) and Aura text-to-speech for spoken
//! replies. Live words while dictating come from [`crate::deepgram_live`].
//! Errors never contain the key.

use std::time::Duration;

use crate::stt::SpeechToText;
use crate::{SAMPLE_RATE, VoiceError, wav};

const URL: &str = "https://api.deepgram.com/v1/listen";
const SPEAK_URL: &str = "https://api.deepgram.com/v1/speak";
/// The rate Aura's WAV comes back at.
pub const SPEAK_RATE: u32 = 24_000;
/// How long Deepgram may take to answer the door: someone is waiting for a
/// voice, and Windows' voice and this PC's recogniser can stand in.
pub(crate) const CONNECT_WAIT: Duration = Duration::from_millis(2_500);
/// Aura reads at most this many characters per request.
const SPEAK_MAX_CHARS: usize = 2000;

pub struct Deepgram {
    key: String,
    agent: ureq::Agent,
    /// The live recognition while dictating into the composer.
    live: Option<crate::deepgram_live::Live>,
}

impl Deepgram {
    pub fn new(key: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            .timeout_connect(Some(CONNECT_WAIT))
            .user_agent("BhippiOS/0.1")
            .build()
            .into();
        Self { key, agent, live: None }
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

/// The text-to-speech request for an Aura voice id ("thalia"): the URL
/// (model, 16-bit PCM in a WAV container) and the JSON body. The key goes
/// in the Authorization header only, never here.
pub fn speak_request(voice: &str, text: &str) -> (String, serde_json::Value) {
    let voice: String = voice.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let voice = if voice.is_empty() { crate::settings::DEFAULT_AURA_VOICE.into() } else { voice };
    let url = format!(
        "{SPEAK_URL}?model=aura-2-{}-en&encoding=linear16&container=wav&sample_rate={SPEAK_RATE}",
        voice.to_ascii_lowercase()
    );
    let text: String = text.chars().take(SPEAK_MAX_CHARS).collect();
    (url, serde_json::json!({ "text": text }))
}

/// Reads `text` with the Aura voice `voice`: a WAV in memory.
pub fn speak(key: &str, voice: &str, text: &str) -> Result<Vec<u8>, VoiceError> {
    // Kept, so a reply's next sentence goes over the open connection.
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .timeout_connect(Some(CONNECT_WAIT))
            .user_agent("BhippiOS/0.1")
            .build()
            .into()
    });
    let (url, body) = speak_request(voice, text);
    let mut response = agent
        .post(&url)
        .header("Authorization", &format!("Token {key}"))
        .send_json(&body)
        .map_err(describe)?;
    let wav = response
        .body_mut()
        .read_to_vec()
        .map_err(|_| VoiceError::Deepgram("the voice could not be downloaded".into()))?;
    // Written again with exact sizes (a streamed WAV header may not have them).
    match crate::wav::decode(&wav) {
        Some(d) if d.channels == 1 && !d.samples.is_empty() => {
            Ok(crate::wav::encode(&d.samples, d.rate))
        }
        _ => Err(VoiceError::Deepgram("the voice gave an unreadable sound".into())),
    }
}

pub(crate) fn describe(err: ureq::Error) -> VoiceError {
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

    fn stream_start(&mut self) -> Result<bool, VoiceError> {
        self.live = Some(crate::deepgram_live::Live::connect(&self.key)?);
        Ok(true)
    }

    fn stream_start_with(
        &mut self,
        options: &crate::stt::StreamOptions,
    ) -> Result<bool, VoiceError> {
        let url = crate::deepgram_live::conversation_url(options);
        self.live = Some(crate::deepgram_live::Live::connect_to(&self.key, &url)?);
        Ok(true)
    }

    fn stream_push(&mut self, frame: &[f32]) -> Result<Vec<crate::stt::Heard>, VoiceError> {
        let Some(live) = &mut self.live else { return Ok(Vec::new()) };
        let heard = live.push(frame);
        if heard.is_err() {
            self.live = None;
        }
        heard
    }

    fn stream_finish(&mut self) -> Result<Vec<crate::stt::Heard>, VoiceError> {
        Ok(self.live.take().map(crate::deepgram_live::Live::finish).unwrap_or_default())
    }

    fn stream_cancel(&mut self) {
        self.live = None;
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
    fn the_speak_request_names_the_voice_and_format() {
        let (url, body) = speak_request("luna", "Hello there.");
        assert_eq!(
            url,
            "https://api.deepgram.com/v1/speak?model=aura-2-luna-en&encoding=linear16\
             &container=wav&sample_rate=24000"
        );
        assert_eq!(body, serde_json::json!({ "text": "Hello there." }));
        // Odd characters never reach the URL; an empty voice is the default.
        let (url, _) = speak_request("Lu na&x=1", "x");
        assert!(url.contains("model=aura-2-lunax1-en&"), "{url}");
        let (url, _) = speak_request("", "x");
        assert!(url.contains("aura-2-thalia-en"));
        let long = "a".repeat(5000);
        let (_, body) = speak_request("luna", &long);
        assert_eq!(body["text"].as_str().map(str::len), Some(2000));
        // The fixture: a 24 kHz WAV as Aura returns it decodes for playback.
        let fixture = crate::wav::encode(&[0.0, 0.5, -0.5, 0.0], SPEAK_RATE);
        let decoded = crate::wav::decode(&fixture).unwrap();
        assert_eq!((decoded.rate, decoded.channels, decoded.samples.len()), (24_000, 1, 4));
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
