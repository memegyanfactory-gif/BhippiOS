//! Settings › Voice, kept in the store's settings table. Everything is off
//! until the user turns it on. The Deepgram key is not here: it lives in
//! Windows Credential Manager.

use bhippi_store::Store;

/// The Credential Manager entry holding the Deepgram key.
pub const DEEPGRAM_SECRET: &str = "voice-deepgram";

const INPUT: &str = "voice.input";
const LISTEN_ON_OPEN: &str = "voice.listen_on_open";
const SPEAK_REPLIES: &str = "voice.speak_replies";
const WAKE: &str = "voice.wake";
const WAKE_SENSITIVITY: &str = "voice.wake_sensitivity";
const DICTATION: &str = "voice.dictation";
const DICTATION_SHORTCUT: &str = "voice.dictation_shortcut";
const ENGINE: &str = "voice.engine";
const SILENCE_MS: &str = "voice.silence_ms";
const MIC: &str = "voice.mic";
const SPEAKER: &str = "voice.speaker";

pub const DEFAULT_SILENCE_MS: u32 = 800;
pub const MIN_SILENCE_MS: u32 = 300;
pub const MAX_SILENCE_MS: u32 = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Engine {
    /// Windows' built-in recogniser: offline, no download, no key.
    #[default]
    Windows,
    /// Deepgram's API with the user's key.
    Deepgram,
}

impl Engine {
    pub const ALL: [Self; 2] = [Self::Windows, Self::Deepgram];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Deepgram => "deepgram",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Windows => "Windows (built-in)",
            Self::Deepgram => "Deepgram",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSettings {
    /// The Orchestrator's mic button records and transcribes.
    pub input: bool,
    /// Opening the Orchestrator (double-tap Ctrl) starts listening.
    pub listen_on_open: bool,
    /// The Orchestrator's replies are read aloud.
    pub speak_replies: bool,
    /// The always-on "Chamunda" listener.
    pub wake: bool,
    /// 0–1: higher wakes on looser matches.
    pub wake_sensitivity: f32,
    /// "start typing" / "stop typing" by voice.
    pub dictation: bool,
    /// Ctrl+Shift+Space starts and stops dictation from any app.
    pub dictation_shortcut: bool,
    pub engine: Engine,
    /// Quiet time that ends an utterance (auto-send delay).
    pub silence_ms: u32,
    /// The microphone by name; `None` follows the Windows default.
    pub mic: Option<String>,
    /// Where spoken replies play, by name; `None` follows the Windows default.
    pub speaker: Option<String>,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            input: false,
            listen_on_open: false,
            speak_replies: false,
            wake: false,
            wake_sensitivity: 0.5,
            dictation: false,
            dictation_shortcut: false,
            engine: Engine::Windows,
            silence_ms: DEFAULT_SILENCE_MS,
            mic: None,
            speaker: None,
        }
    }
}

impl VoiceSettings {
    /// The saved settings; anything missing or unreadable is the default.
    pub fn load(store: &Store) -> Self {
        let get = |key| store.get_setting(key).ok().flatten();
        let on = |key| get(key).is_some_and(|v| v == "on");
        let defaults = Self::default();
        Self {
            input: on(INPUT),
            listen_on_open: on(LISTEN_ON_OPEN),
            speak_replies: on(SPEAK_REPLIES),
            wake: on(WAKE),
            wake_sensitivity: get(WAKE_SENSITIVITY)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .map_or(defaults.wake_sensitivity, |v| v.clamp(0., 1.)),
            dictation: on(DICTATION),
            dictation_shortcut: on(DICTATION_SHORTCUT),
            engine: get(ENGINE).and_then(|e| Engine::from_id(&e)).unwrap_or_default(),
            silence_ms: get(SILENCE_MS)
                .and_then(|v| v.parse().ok())
                .map_or(defaults.silence_ms, |v: u32| v.clamp(MIN_SILENCE_MS, MAX_SILENCE_MS)),
            mic: get(MIC).filter(|d| !d.trim().is_empty()),
            speaker: get(SPEAKER).filter(|d| !d.trim().is_empty()),
        }
    }

    pub fn save(&self, store: &Store) -> bhippi_store::Result<()> {
        let flag = |on: bool| if on { "on" } else { "off" };
        store.set_setting(INPUT, flag(self.input))?;
        store.set_setting(LISTEN_ON_OPEN, flag(self.listen_on_open))?;
        store.set_setting(SPEAK_REPLIES, flag(self.speak_replies))?;
        store.set_setting(WAKE, flag(self.wake))?;
        store.set_setting(WAKE_SENSITIVITY, &format!("{:.2}", self.wake_sensitivity))?;
        store.set_setting(DICTATION, flag(self.dictation))?;
        store.set_setting(DICTATION_SHORTCUT, flag(self.dictation_shortcut))?;
        store.set_setting(ENGINE, self.engine.id())?;
        store.set_setting(SILENCE_MS, &self.silence_ms.to_string())?;
        store.set_setting(MIC, self.mic.as_deref().unwrap_or(""))?;
        store.set_setting(SPEAKER, self.speaker.as_deref().unwrap_or(""))
    }

    /// Something needs the mic open all the time (wake word or voice dictation).
    pub fn always_listening(&self) -> bool {
        self.wake || self.dictation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_off_by_default() {
        let store = Store::open_in_memory().unwrap();
        let settings = VoiceSettings::load(&store);
        assert_eq!(settings, VoiceSettings::default());
        assert!(!settings.input && !settings.wake && !settings.dictation);
        assert!(!settings.speak_replies && !settings.listen_on_open);
        assert!(!settings.dictation_shortcut && !settings.always_listening());
        assert_eq!(settings.engine, Engine::Windows);
    }

    #[test]
    fn settings_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let chosen = VoiceSettings {
            input: true,
            listen_on_open: true,
            speak_replies: true,
            wake: true,
            wake_sensitivity: 0.75,
            dictation: true,
            dictation_shortcut: true,
            engine: Engine::Deepgram,
            silence_ms: 1200,
            mic: Some("Microphone (USB Audio Device)".into()),
            speaker: Some("Headphones (Realtek® Audio)".into()),
        };
        chosen.save(&store).unwrap();
        assert_eq!(VoiceSettings::load(&store), chosen);
        assert!(chosen.always_listening());
        // Back to the Windows defaults.
        let defaults = VoiceSettings { mic: None, speaker: None, ..chosen };
        defaults.save(&store).unwrap();
        let loaded = VoiceSettings::load(&store);
        assert_eq!((loaded.mic, loaded.speaker), (None, None));
    }

    #[test]
    fn bad_values_fall_back_or_clamp() {
        let store = Store::open_in_memory().unwrap();
        store.set_setting(WAKE_SENSITIVITY, "7").unwrap();
        store.set_setting(SILENCE_MS, "10").unwrap();
        store.set_setting(ENGINE, "whisper").unwrap();
        store.set_setting(WAKE, "yes").unwrap();
        let s = VoiceSettings::load(&store);
        assert_eq!(s.wake_sensitivity, 1.);
        assert_eq!(s.silence_ms, MIN_SILENCE_MS);
        assert_eq!(s.engine, Engine::Windows);
        assert!(!s.wake);
        store.set_setting(WAKE_SENSITIVITY, "NaN").unwrap();
        assert_eq!(VoiceSettings::load(&store).wake_sensitivity, 0.5);
    }
}
