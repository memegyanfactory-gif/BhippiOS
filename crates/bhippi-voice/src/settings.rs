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
/// Set once the engine is saved by a version that offers Automatic. Before
/// that, every save wrote "windows" (the old default) whether or not it was
/// chosen, so a saved "windows" without this marker means Automatic.
const ENGINE_V2: &str = "voice.engine_v2";
const SILENCE_MS: &str = "voice.silence_ms";
const MIC: &str = "voice.mic";
const SPEAKER: &str = "voice.speaker";
const REPLY_VOICE: &str = "voice.reply_voice";
const AURA_VOICE: &str = "voice.aura_voice";
const TURN_PAUSE_MS: &str = "voice.turn_pause_ms";
const NO_SPEECH_S: &str = "voice.no_speech_s";
const CHIME_IN: &str = "voice.chime_in";
const SOUND_EFFECTS: &str = "voice.sound_effects";
const SOUND_VOLUME: &str = "voice.sound_volume";
pub const WAKE_WORD_KEY: &str = "voice.wake_word";
pub const STOP_PHRASE_KEY: &str = "voice.stop_phrase";

pub const DEFAULT_SILENCE_MS: u32 = 800;
pub const MIN_SILENCE_MS: u32 = 300;
pub const MAX_SILENCE_MS: u32 = 3000;

/// A conversation turn ends after this pause (longer when the words so far
/// sound unfinished; see `conversation::Endpointer`).
pub const DEFAULT_TURN_PAUSE_MS: u32 = crate::conversation::DEFAULT_GAP_MS;
pub const MIN_TURN_PAUSE_MS: u32 = 500;
/// The default before 2026-12-21: saved as is by older versions, so it
/// reads as the new default (nobody chose it on purpose more than the rest).
const OLD_DEFAULT_TURN_PAUSE_MS: u32 = 1_600;
pub const MAX_TURN_PAUSE_MS: u32 = 2500;
/// A conversation stops listening when nobody speaks for this long.
pub const DEFAULT_NO_SPEECH_S: u32 = crate::conversation::DEFAULT_IDLE_CAP_MS / 1000;
pub const MIN_NO_SPEECH_S: u32 = 5;
pub const MAX_NO_SPEECH_S: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Engine {
    /// Picks one when listening starts: Deepgram if a key is saved, else
    /// local Whisper if its model is installed, else Windows (see
    /// [`crate::stt::resolve`]).
    #[default]
    Automatic,
    /// Deepgram's API with the user's key.
    Deepgram,
    /// whisper.cpp on this PC with the downloaded base.en model.
    Whisper,
    /// Windows' built-in recogniser: offline, no download, no key.
    Windows,
}

impl Engine {
    pub const ALL: [Self; 4] = [Self::Automatic, Self::Deepgram, Self::Whisper, Self::Windows];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Automatic => "auto",
            Self::Deepgram => "deepgram",
            Self::Whisper => "whisper",
            Self::Windows => "windows",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Deepgram => "Deepgram",
            Self::Whisper => "Local Whisper",
            Self::Windows => "Windows (built-in)",
        }
    }

    /// A short name for the bubble ("Listening with …").
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Deepgram => "Deepgram",
            Self::Whisper => "Whisper",
            Self::Windows => "Windows",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }
}

/// Which voice reads replies aloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplyVoice {
    /// Deepgram's Aura voice when a key is saved, else Windows.
    #[default]
    Automatic,
    /// Deepgram's Aura (needs the key).
    Deepgram,
    /// The Windows voices on this PC.
    Windows,
}

impl ReplyVoice {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Deepgram, Self::Windows];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Automatic => "auto",
            Self::Deepgram => "deepgram",
            Self::Windows => "windows",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Deepgram => "Deepgram Aura",
            Self::Windows => "Windows (built-in)",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.id() == id)
    }

    /// Whether Deepgram reads replies, given whether a key is saved.
    pub fn uses_deepgram(self, key_saved: bool) -> bool {
        match self {
            Self::Automatic | Self::Deepgram => key_saved,
            Self::Windows => false,
        }
    }
}

/// Deepgram Aura-2 English voices offered in Settings › Voice: id and a
/// short description.
pub const AURA_VOICES: &[(&str, &str)] = &[
    ("thalia", "Thalia · clear, confident"),
    ("andromeda", "Andromeda · casual, expressive"),
    ("helena", "Helena · caring, friendly"),
    ("luna", "Luna · soft, calm"),
    ("asteria", "Asteria · bright, knowledgeable"),
    ("apollo", "Apollo · comfortable, casual"),
    ("arcas", "Arcas · natural, smooth"),
    ("orion", "Orion · calm, polite"),
    ("zeus", "Zeus · deep, trustworthy"),
];

pub const DEFAULT_AURA_VOICE: &str = "thalia";

/// The label of an Aura voice id.
pub fn aura_label(id: &str) -> &'static str {
    AURA_VOICES.iter().find(|(v, _)| *v == id).map_or("Thalia · clear, confident", |(_, l)| l)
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
    /// Who reads replies aloud.
    pub reply_voice: ReplyVoice,
    /// The Aura voice (an id from [`AURA_VOICES`]).
    pub aura_voice: String,
    /// The pause that ends a conversation turn.
    pub turn_pause_ms: u32,
    /// Seconds without speech before a conversation stops listening.
    pub no_speech_s: u32,
    /// Bhippi may gently chime in ("Take your time.").
    pub chime_in: bool,
    /// The wake word ("Chamunda" unless the user picked another).
    pub wake_word: String,
    /// The phrase that ends a conversation ("Chamunda stop").
    pub stop_phrase: String,
    /// Sound cues when the mic starts and stops listening and when a
    /// conversation ends (see [`crate::sounds`]).
    pub sound_effects: bool,
    /// Their volume, 0–1.
    pub sound_volume: f32,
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
            engine: Engine::Automatic,
            silence_ms: DEFAULT_SILENCE_MS,
            mic: None,
            speaker: None,
            reply_voice: ReplyVoice::Automatic,
            aura_voice: DEFAULT_AURA_VOICE.into(),
            turn_pause_ms: DEFAULT_TURN_PAUSE_MS,
            no_speech_s: DEFAULT_NO_SPEECH_S,
            chime_in: true,
            wake_word: crate::wake::WAKE_WORD.into(),
            stop_phrase: crate::wake::STOP_PHRASE.into(),
            sound_effects: true,
            sound_volume: crate::sounds::DEFAULT_VOLUME,
        }
    }
}

impl VoiceSettings {
    /// The saved settings; anything missing or unreadable is the default.
    pub fn load(store: &Store) -> Self {
        let get = |key| store.get_setting(key).ok().flatten();
        let on = |key| get(key).is_some_and(|v| v == "on");
        let defaults = Self::default();
        let mut loaded = Self {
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
            engine: match (get(ENGINE), get(ENGINE_V2)) {
                (Some(old), None) if old == Engine::Windows.id() => Engine::Automatic,
                (saved, _) => saved.and_then(|e| Engine::from_id(&e)).unwrap_or_default(),
            },
            silence_ms: get(SILENCE_MS)
                .and_then(|v| v.parse().ok())
                .map_or(defaults.silence_ms, |v: u32| v.clamp(MIN_SILENCE_MS, MAX_SILENCE_MS)),
            mic: get(MIC).filter(|d| !d.trim().is_empty()),
            speaker: get(SPEAKER).filter(|d| !d.trim().is_empty()),
            reply_voice: get(REPLY_VOICE).and_then(|v| ReplyVoice::from_id(&v)).unwrap_or_default(),
            aura_voice: get(AURA_VOICE)
                .filter(|v| AURA_VOICES.iter().any(|(id, _)| id == v))
                .unwrap_or(defaults.aura_voice),
            turn_pause_ms: get(TURN_PAUSE_MS).and_then(|v| v.parse().ok()).map_or(
                defaults.turn_pause_ms,
                |v: u32| {
                    if v == OLD_DEFAULT_TURN_PAUSE_MS {
                        defaults.turn_pause_ms
                    } else {
                        v.clamp(MIN_TURN_PAUSE_MS, MAX_TURN_PAUSE_MS)
                    }
                },
            ),
            no_speech_s: get(NO_SPEECH_S)
                .and_then(|v| v.parse().ok())
                .map_or(defaults.no_speech_s, |v: u32| v.clamp(MIN_NO_SPEECH_S, MAX_NO_SPEECH_S)),
            // On unless turned off.
            chime_in: get(CHIME_IN).is_none_or(|v| v != "off"),
            wake_word: defaults.wake_word.clone(),
            stop_phrase: defaults.stop_phrase.clone(),
            // On unless turned off.
            sound_effects: get(SOUND_EFFECTS).is_none_or(|v| v != "off"),
            sound_volume: get(SOUND_VOLUME)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .map_or(defaults.sound_volume, |v| v.clamp(0., 1.)),
        };
        // The user's own words, when they still pass the checks.
        let wake = get(WAKE_WORD_KEY).filter(|w| !w.trim().is_empty());
        let stop = get(STOP_PHRASE_KEY).filter(|w| !w.trim().is_empty());
        if wake.is_some() || stop.is_some() {
            let wake = wake.unwrap_or(defaults.wake_word);
            let stop = stop.unwrap_or_else(|| crate::wake::default_stop_for(&wake));
            if let Ok((wake, stop)) = crate::wake::validate_phrases(&wake, &stop) {
                loaded.wake_word = wake;
                loaded.stop_phrase = stop;
            }
        }
        loaded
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
        store.set_setting(ENGINE_V2, "on")?;
        store.set_setting(SILENCE_MS, &self.silence_ms.to_string())?;
        store.set_setting(MIC, self.mic.as_deref().unwrap_or(""))?;
        store.set_setting(SPEAKER, self.speaker.as_deref().unwrap_or(""))?;
        store.set_setting(REPLY_VOICE, self.reply_voice.id())?;
        store.set_setting(AURA_VOICE, &self.aura_voice)?;
        store.set_setting(TURN_PAUSE_MS, &self.turn_pause_ms.to_string())?;
        store.set_setting(NO_SPEECH_S, &self.no_speech_s.to_string())?;
        store.set_setting(CHIME_IN, flag(self.chime_in))?;
        store.set_setting(SOUND_EFFECTS, flag(self.sound_effects))?;
        store.set_setting(SOUND_VOLUME, &format!("{:.2}", self.sound_volume))?;
        store.set_setting(WAKE_WORD_KEY, &self.wake_word)?;
        store.set_setting(STOP_PHRASE_KEY, &self.stop_phrase)
    }

    /// How patient a conversation is, from these settings.
    pub fn endpoint(&self) -> crate::conversation::EndpointConfig {
        crate::conversation::EndpointConfig::new(
            self.turn_pause_ms.clamp(MIN_TURN_PAUSE_MS, MAX_TURN_PAUSE_MS),
            self.no_speech_s.clamp(MIN_NO_SPEECH_S, MAX_NO_SPEECH_S),
        )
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
        assert_eq!(settings.engine, Engine::Automatic);
        // A quick conversation: 0.8 s pauses (more after unfinished words),
        // 12 s without speech.
        let endpoint = settings.endpoint();
        assert_eq!((endpoint.gap_ms, endpoint.idle_cap_ms), (800, 12_000));
        assert_eq!(endpoint.unfinished_gap_ms, 1_700);
        // The old default saved by earlier versions reads as the new one;
        // any other choice stays.
        store.set_setting(TURN_PAUSE_MS, "1600").unwrap();
        assert_eq!(VoiceSettings::load(&store).turn_pause_ms, 800);
        store.set_setting(TURN_PAUSE_MS, "1900").unwrap();
        assert_eq!(VoiceSettings::load(&store).turn_pause_ms, 1_900);
        store.set_setting(TURN_PAUSE_MS, "").unwrap();
        assert!(settings.chime_in);
        // Sound cues are on, at 60%.
        assert!(settings.sound_effects);
        assert_eq!(settings.sound_volume, 0.6);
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
            reply_voice: ReplyVoice::Deepgram,
            aura_voice: "luna".into(),
            turn_pause_ms: 2000,
            no_speech_s: 30,
            chime_in: false,
            wake_word: "Hey Bhippi".into(),
            stop_phrase: "Goodbye Bhippi".into(),
            sound_effects: false,
            sound_volume: 0.3,
        };
        chosen.save(&store).unwrap();
        assert_eq!(VoiceSettings::load(&store), chosen);
        for engine in Engine::ALL {
            VoiceSettings { engine, ..chosen.clone() }.save(&store).unwrap();
            assert_eq!(VoiceSettings::load(&store).engine, engine);
        }
        chosen.save(&store).unwrap();
        assert!(chosen.always_listening());
        // Back to the Windows defaults.
        let defaults = VoiceSettings { mic: None, speaker: None, ..chosen };
        defaults.save(&store).unwrap();
        let loaded = VoiceSettings::load(&store);
        assert_eq!((loaded.mic, loaded.speaker), (None, None));
        // Saved words that no longer pass the checks fall back to the defaults.
        store.set_setting(STOP_PHRASE_KEY, "hey bhippi!").unwrap();
        let loaded = VoiceSettings::load(&store);
        assert_eq!(
            (loaded.wake_word.as_str(), loaded.stop_phrase.as_str()),
            ("Chamunda", "Chamunda stop")
        );
        // A wake word alone gets its own stop phrase.
        store.delete_setting(STOP_PHRASE_KEY).unwrap();
        store.set_setting(WAKE_WORD_KEY, "Jarvis").unwrap();
        assert_eq!(VoiceSettings::load(&store).stop_phrase, "Jarvis stop");
    }

    #[test]
    fn an_old_saved_windows_engine_becomes_automatic() {
        let store = Store::open_in_memory().unwrap();
        // Saved by an older version, which always wrote its default.
        store.set_setting(ENGINE, "windows").unwrap();
        assert_eq!(VoiceSettings::load(&store).engine, Engine::Automatic);
        store.set_setting(ENGINE, "deepgram").unwrap();
        assert_eq!(VoiceSettings::load(&store).engine, Engine::Deepgram);
        // Chosen in this version: kept.
        let windows = VoiceSettings { engine: Engine::Windows, ..VoiceSettings::default() };
        windows.save(&store).unwrap();
        assert_eq!(VoiceSettings::load(&store).engine, Engine::Windows);
    }

    #[test]
    fn bad_values_fall_back_or_clamp() {
        let store = Store::open_in_memory().unwrap();
        store.set_setting(WAKE_SENSITIVITY, "7").unwrap();
        store.set_setting(SILENCE_MS, "10").unwrap();
        store.set_setting(ENGINE, "whisper-large").unwrap();
        store.set_setting(WAKE, "yes").unwrap();
        store.set_setting(AURA_VOICE, "nobody").unwrap();
        store.set_setting(REPLY_VOICE, "robot").unwrap();
        store.set_setting(TURN_PAUSE_MS, "90000").unwrap();
        store.set_setting(NO_SPEECH_S, "1").unwrap();
        store.set_setting(SOUND_VOLUME, "4").unwrap();
        store.set_setting(SOUND_EFFECTS, "maybe").unwrap();
        let s = VoiceSettings::load(&store);
        assert_eq!(s.sound_volume, 1.);
        assert!(s.sound_effects, "on unless turned off");
        assert_eq!(s.wake_sensitivity, 1.);
        assert_eq!(s.silence_ms, MIN_SILENCE_MS);
        assert_eq!(s.engine, Engine::Automatic);
        assert!(!s.wake);
        assert_eq!(s.aura_voice, DEFAULT_AURA_VOICE);
        assert_eq!(s.reply_voice, ReplyVoice::Automatic);
        assert_eq!((s.turn_pause_ms, s.no_speech_s), (MAX_TURN_PAUSE_MS, MIN_NO_SPEECH_S));
        assert!(s.chime_in, "on unless turned off");
        assert!(ReplyVoice::Automatic.uses_deepgram(true));
        assert!(!ReplyVoice::Automatic.uses_deepgram(false));
        assert!(!ReplyVoice::Windows.uses_deepgram(true));
        store.set_setting(WAKE_SENSITIVITY, "NaN").unwrap();
        assert_eq!(VoiceSettings::load(&store).wake_sensitivity, 0.5);
    }
}
