//! Deepgram's live transcription over a WebSocket: audio goes up frame by
//! frame while the user speaks, and interim words (replaced as recognition
//! improves) and final words come back. Used for dictating into Bhippi's
//! composer, so the words appear while they are spoken. The key travels in
//! the Authorization header only; errors never contain it.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};

use crate::stt::Heard;
use crate::{SAMPLE_RATE, VoiceError, wav};

type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

const HOST: &str = "api.deepgram.com";
/// How long the last words may take after the audio ends.
const FINISH_WAIT: Duration = Duration::from_secs(3);

/// The live endpoint: Nova-3, punctuation, interim results, and the
/// 16 kHz mono 16-bit audio the mic delivers.
pub fn live_url() -> String {
    format!(
        "wss://{HOST}/v1/listen?model=nova-3&language=en&smart_format=true\
         &interim_results=true&encoding=linear16&sample_rate={SAMPLE_RATE}&channels=1"
    )
}

/// The live endpoint for a conversation turn: as [`live_url`], plus
/// Deepgram's own end-of-speech detection set to the turn's pause
/// (`endpointing`, and `utterance_end_ms`, which Deepgram keeps at 1 s or
/// more), with the wake word as a key term so it is spelled the same way.
/// Words Deepgram should spell as given (the wake word and stop phrase).
static KEYTERMS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The wake word and stop phrase's words, as key terms for live turns.
pub fn set_keyterms(phrases: &[String]) {
    let mut terms: Vec<String> = Vec::new();
    for phrase in phrases {
        for word in crate::wake::tidy_phrase(phrase).split_whitespace() {
            let plain = word.chars().all(|c| c.is_ascii_alphanumeric());
            let common = ["end", "stop"].contains(&word.to_ascii_lowercase().as_str());
            if plain && word.len() > 2 && !common && !terms.iter().any(|t| t == word) {
                terms.push(word.to_string());
            }
        }
    }
    *KEYTERMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = terms;
}

fn keyterms() -> Vec<String> {
    let terms = KEYTERMS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if terms.is_empty() { vec!["Chamunda".into()] } else { terms }
}

pub fn conversation_url(options: &crate::stt::StreamOptions) -> String {
    let mut url = live_url();
    if let Some(ms) = options.endpointing_ms {
        url.push_str(&format!("&endpointing={ms}"));
    }
    if let Some(ms) = options.utterance_end_ms {
        url.push_str(&format!("&utterance_end_ms={}&vad_events=true", ms.max(1000)));
    }
    for term in keyterms() {
        url.push_str("&keyterm=");
        url.push_str(&term);
    }
    url
}

/// The words in one message from the live API (`None` for metadata and
/// other messages).
pub fn parse_message(text: &str) -> Option<Heard> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("type")?.as_str()? != "Results" {
        return None;
    }
    let transcript = value.pointer("/channel/alternatives/0/transcript")?.as_str()?;
    let is_final = value.get("is_final").and_then(serde_json::Value::as_bool).unwrap_or(false);
    Some(Heard { text: transcript.trim().to_string(), is_final })
}

fn unreachable() -> VoiceError {
    VoiceError::Deepgram("could not reach api.deepgram.com".into())
}

fn describe(err: tungstenite::Error) -> VoiceError {
    match err {
        tungstenite::Error::Http(response) => {
            VoiceError::Deepgram(match response.status().as_u16() {
                401 | 403 => "the API key was refused".into(),
                402 => "the account is out of credit".into(),
                429 => "too many requests; try again shortly".into(),
                code => format!("the live service answered {code}"),
            })
        }
        tungstenite::Error::Io(_) | tungstenite::Error::Tls(_) => unreachable(),
        _ => VoiceError::Deepgram("the live connection failed".into()),
    }
}

fn would_block(err: &tungstenite::Error) -> bool {
    matches!(err, tungstenite::Error::Io(e) if e.kind() == ErrorKind::WouldBlock)
}

/// One live recognition (one dictation).
pub struct Live {
    ws: WebSocket<Tls>,
}

impl Live {
    /// Connects (blocking, a few seconds at most).
    pub fn connect(key: &str) -> Result<Self, VoiceError> {
        Self::connect_to(key, &live_url())
    }

    /// Connects to `url` (a [`live_url`] or [`conversation_url`]).
    pub fn connect_to(key: &str, url: &str) -> Result<Self, VoiceError> {
        let addr = (HOST, 443)
            .to_socket_addrs()
            .map_err(|_| unreachable())?
            .next()
            .ok_or_else(unreachable)?;
        let tcp = TcpStream::connect_timeout(&addr, crate::deepgram::CONNECT_WAIT)
            .map_err(|_| unreachable())?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unreachable())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(HOST).map_err(|_| unreachable())?;
        let conn =
            rustls::ClientConnection::new(Arc::new(config), name).map_err(|_| unreachable())?;
        let tls = rustls::StreamOwned::new(conn, tcp);
        let mut request = url.into_client_request().map_err(describe)?;
        let auth = format!("Token {}", key.trim())
            .parse()
            .map_err(|_| VoiceError::Deepgram("the API key has characters it cannot use".into()))?;
        request.headers_mut().insert("Authorization", auth);
        let (ws, _) = tungstenite::client(request, tls).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => describe(e),
            tungstenite::HandshakeError::Interrupted(_) => unreachable(),
        })?;
        // From here on nothing waits: audio goes out, words come in when ready.
        ws.get_ref().sock.set_nonblocking(true).map_err(|_| unreachable())?;
        Ok(Self { ws })
    }

    /// Sends one frame; the words that arrived since the last call.
    pub fn push(&mut self, frame: &[f32]) -> Result<Vec<Heard>, VoiceError> {
        let bytes: Vec<u8> = wav::to_pcm16(frame).iter().flat_map(|s| s.to_le_bytes()).collect();
        match self.ws.send(Message::Binary(bytes.into())) {
            Ok(()) => {}
            // Queued; it goes out with the next frame.
            Err(e) if would_block(&e) => {}
            Err(e) => return Err(describe(e)),
        }
        let mut heard = Vec::new();
        loop {
            match self.ws.read() {
                Ok(Message::Text(text)) => heard.extend(parse_message(text.as_str())),
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(e) if would_block(&e) => break,
                Err(e) => return Err(describe(e)),
            }
        }
        Ok(heard)
    }

    /// Ends the audio and waits briefly for the last words.
    pub fn finish(mut self) -> Vec<Heard> {
        let mut heard = Vec::new();
        let _ = self.ws.send(Message::Text(r#"{"type":"CloseStream"}"#.into()));
        let sock = &self.ws.get_ref().sock;
        let _ = sock.set_nonblocking(false);
        let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
        let deadline = Instant::now() + FINISH_WAIT;
        while Instant::now() < deadline {
            let _ = self.ws.flush();
            match self.ws.read() {
                Ok(Message::Text(text)) => heard.extend(parse_message(text.as_str())),
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        }
        heard
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_url_asks_for_interim_words_from_16_khz_audio() {
        let url = live_url();
        assert!(url.starts_with("wss://api.deepgram.com/v1/listen?model=nova-3"));
        for part in ["interim_results=true", "encoding=linear16", "sample_rate=16000", "channels=1"]
        {
            assert!(url.contains(part), "{part} in {url}");
        }
        assert!(!url.contains("Token"));
    }

    #[test]
    fn conversation_turns_use_deepgrams_endpointing() {
        let options =
            crate::stt::StreamOptions { endpointing_ms: Some(1600), utterance_end_ms: Some(1600) };
        let url = conversation_url(&options);
        assert!(url.starts_with(&live_url()));
        for part in
            ["&endpointing=1600", "&utterance_end_ms=1600", "&vad_events=true", "keyterm=Chamunda"]
        {
            assert!(url.contains(part), "{part} in {url}");
        }
        // Deepgram needs at least a second for utterance ends.
        let short = crate::stt::StreamOptions { endpointing_ms: None, utterance_end_ms: Some(300) };
        assert!(conversation_url(&short).contains("utterance_end_ms=1000"));
        assert!(!conversation_url(&short).contains("&endpointing="));
    }

    #[test]
    fn live_messages_become_interim_and_final_words() {
        let interim = r#"{"type":"Results","channel_index":[0,1],"duration":1.2,"start":0.0,
            "is_final":false,"speech_final":false,
            "channel":{"alternatives":[{"transcript":" And once a person ","confidence":0.9,"words":[]}]}}"#;
        assert_eq!(parse_message(interim), Some(Heard::interim("And once a person")));
        let last = r#"{"type":"Results","is_final":true,"speech_final":true,
            "channel":{"alternatives":[{"transcript":"And once a person speaks,"}]}}"#;
        assert_eq!(parse_message(last), Some(Heard::last("And once a person speaks,")));
        let meta = r#"{"type":"Metadata","request_id":"x","duration":3.0}"#;
        assert_eq!(parse_message(meta), None);
        assert_eq!(parse_message("not json"), None);
    }
}
