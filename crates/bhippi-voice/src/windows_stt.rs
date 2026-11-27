//! Windows' built-in speech recognition (SAPI 5, the desktop recogniser
//! that ships with English Windows). Offline, no download, no key.
//!
//! The newer `Windows.Media.SpeechRecognition` API always records from the
//! mic itself and its free dictation needs the "Online speech recognition"
//! privacy switch (it sends audio to Microsoft), so it cannot take Bhippi's
//! VAD segments. SAPI's in-process recogniser reads any stream: each
//! segment is handed over as a 16 kHz WAV stream and recognised with free
//! dictation plus, when given, a small grammar of the phrases being
//! listened for (constrained recognition for the wake word).

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::WAVEFORMATEX;
use windows::Win32::Media::Speech::{
    ISpObjectToken, ISpObjectTokenCategory, ISpRecoContext, ISpRecoGrammar, ISpRecoResult,
    ISpRecognizer, ISpStream, SPCAT_RECOGNIZERS, SPEI_END_SR_STREAM, SPEI_FALSE_RECOGNITION,
    SPEI_RECOGNITION, SPEI_RESERVED1, SPEI_RESERVED2, SPET_LPARAM_IS_OBJECT,
    SPET_LPARAM_IS_POINTER, SPET_LPARAM_IS_STRING, SPET_LPARAM_IS_TOKEN, SPEVENT, SPEVENTENUM,
    SPLO_STATIC, SPRAF_Active, SPRAF_TopLevel, SPRS_ACTIVE, SPRS_INACTIVE, SPRST_ACTIVE,
    SPSTATEHANDLE, SPWT_LEXICAL, SpInprocRecognizer, SpObjectToken, SpObjectTokenCategory,
    SpStream,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, w};

use crate::stt::SpeechToText;
use crate::{SAMPLE_RATE, VoiceError, wav};

/// SPDFID_WaveFormatEx (sapi.h): the stream is described by a WAVEFORMATEX.
const SPDFID_WAVEFORMATEX: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
/// SP_GETWHOLEPHRASE (sapi.h).
const WHOLE_PHRASE: u32 = u32::MAX;

fn err(e: windows::core::Error) -> VoiceError {
    VoiceError::Recognition(e.message().to_string())
}

/// Makes sure COM is up on this thread (multithreaded; fine if it already is).
pub(crate) fn init_com() {
    // SAFETY: plain COM initialisation; an already initialised thread
    // returns S_FALSE or RPC_E_CHANGED_MODE, both harmless here.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub struct WindowsSpeech {
    recognizer: ISpRecognizer,
    context: ISpRecoContext,
    _dictation: ISpRecoGrammar,
    commands: Option<ISpRecoGrammar>,
    phrases: Vec<String>,
    next_grammar: u64,
}

fn spfei(event: SPEVENTENUM) -> u64 {
    (1u64 << event.0) | (1u64 << SPEI_RESERVED1.0) | (1u64 << SPEI_RESERVED2.0)
}

impl WindowsSpeech {
    pub fn new() -> Result<Self, VoiceError> {
        init_com();
        // SAFETY: COM calls on objects created here and used on this thread.
        unsafe {
            let recognizer: ISpRecognizer =
                CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL).map_err(err)?;
            let category: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL).map_err(err)?;
            category.SetId(SPCAT_RECOGNIZERS, false).map_err(err)?;
            let id = category.GetDefaultTokenId().map_err(|_| {
                VoiceError::Unavailable(
                    "Windows has no speech recogniser for this language (Settings › Time & \
                     language › Speech)."
                        .into(),
                )
            })?;
            let token: ISpObjectToken =
                CoCreateInstance(&SpObjectToken, None, CLSCTX_ALL).map_err(err)?;
            let set = token.SetId(PCWSTR::null(), PCWSTR(id.0), false);
            CoTaskMemFree(Some(id.0 as *const _));
            set.map_err(err)?;
            recognizer.SetRecognizer(&token).map_err(err)?;

            let context = recognizer.CreateRecoContext().map_err(err)?;
            context.SetNotifyWin32Event().map_err(err)?;
            let interest =
                spfei(SPEI_RECOGNITION) | spfei(SPEI_END_SR_STREAM) | spfei(SPEI_FALSE_RECOGNITION);
            context.SetInterest(interest, interest).map_err(err)?;
            let dictation = context.CreateGrammar(1).map_err(err)?;
            dictation.LoadDictation(PCWSTR::null(), SPLO_STATIC).map_err(err)?;
            dictation.SetDictationState(SPRS_ACTIVE).map_err(err)?;
            Ok(Self {
                recognizer,
                context,
                _dictation: dictation,
                commands: None,
                phrases: Vec::new(),
                next_grammar: 2,
            })
        }
    }

    /// Loads `phrases` as a small command grammar next to dictation.
    fn set_phrases(&mut self, phrases: &[String]) -> Result<(), VoiceError> {
        if self.phrases == phrases {
            return Ok(());
        }
        // SAFETY: COM calls on this thread's objects.
        unsafe {
            if let Some(old) = self.commands.take() {
                let _ = old.SetRuleState(PCWSTR::null(), std::ptr::null_mut(), SPRS_INACTIVE);
            }
            if !phrases.is_empty() {
                let grammar = self.context.CreateGrammar(self.next_grammar).map_err(err)?;
                self.next_grammar += 1;
                let mut state = SPSTATEHANDLE::default();
                let attributes = (SPRAF_TopLevel.0 | SPRAF_Active.0) as u32;
                grammar.GetRule(w!("phrases"), 0, attributes, true, &mut state).map_err(err)?;
                for phrase in phrases {
                    let text = HSTRING::from(phrase.as_str());
                    grammar
                        .AddWordTransition(
                            state,
                            SPSTATEHANDLE::default(),
                            &text,
                            w!(" "),
                            SPWT_LEXICAL,
                            1.,
                            std::ptr::null(),
                        )
                        .map_err(err)?;
                }
                grammar.Commit(0).map_err(err)?;
                grammar
                    .SetRuleState(PCWSTR::null(), std::ptr::null_mut(), SPRS_ACTIVE)
                    .map_err(err)?;
                self.commands = Some(grammar);
            }
        }
        self.phrases = phrases.to_vec();
        Ok(())
    }

    /// Releases what an event's lParam carries, returning a recognition
    /// result when it is one.
    ///
    /// # Safety
    /// `event` must come from `GetEvents` and be handled once.
    unsafe fn take_event(event: &SPEVENT) -> (i32, Option<ISpRecoResult>) {
        let id = event._bitfield & 0xffff;
        let kind = (event._bitfield >> 16) & 0xffff;
        let ptr = event.lParam.0 as *mut std::ffi::c_void;
        if ptr.is_null() {
            return (id, None);
        }
        // SAFETY: per sapi.h, object and token parameters hold a reference
        // the receiver releases; pointer and string ones are CoTaskMemAlloc'd.
        unsafe {
            if kind == SPET_LPARAM_IS_OBJECT.0 || kind == SPET_LPARAM_IS_TOKEN.0 {
                let unknown = IUnknown::from_raw(ptr);
                if id == SPEI_RECOGNITION.0 || id == SPEI_FALSE_RECOGNITION.0 {
                    return (id, unknown.cast::<ISpRecoResult>().ok());
                }
            } else if kind == SPET_LPARAM_IS_POINTER.0 || kind == SPET_LPARAM_IS_STRING.0 {
                CoTaskMemFree(Some(ptr as *const _));
            }
        }
        (id, None)
    }
}

impl SpeechToText for WindowsSpeech {
    fn name(&self) -> &'static str {
        "Windows"
    }

    /// Windows' dictation writes no full stops.
    fn punctuates(&self) -> bool {
        false
    }

    fn transcribe(&mut self, audio: &[f32], phrases: &[String]) -> Result<String, VoiceError> {
        if audio.is_empty() {
            return Ok(String::new());
        }
        self.set_phrases(phrases)?;
        let bytes: Vec<u8> = wav::to_pcm16(audio).iter().flat_map(|s| s.to_le_bytes()).collect();
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let deadline = Instant::now()
            + Duration::from_secs(10)
            + Duration::from_millis((audio.len() as u64 * 1000) / u64::from(SAMPLE_RATE));
        let mut texts = Vec::new();
        // Low-confidence ("false") recognitions: kept only when they are
        // exactly one of the phrases listened for. An unusual word like
        // "Chamunda" often lands here even when said clearly, while other
        // speech goes to dictation.
        let mut near_misses: Vec<String> = Vec::new();
        // SAFETY: COM calls on this thread's objects; events are released once.
        unsafe {
            let memory = SHCreateMemStream(Some(&bytes))
                .ok_or_else(|| VoiceError::Recognition("out of memory".into()))?;
            let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL).map_err(err)?;
            stream.SetBaseStream(&memory, &SPDFID_WAVEFORMATEX, &format).map_err(err)?;
            self.recognizer.SetInput(&stream, false).map_err(err)?;
            self.recognizer.SetRecoState(SPRST_ACTIVE).map_err(err)?;

            let mut ended = false;
            while !ended {
                let wait = deadline.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    break;
                }
                let _ = self.context.WaitForNotifyEvent(wait.as_millis().min(500) as u32);
                loop {
                    let mut event = SPEVENT::default();
                    let mut fetched = 0u32;
                    if self.context.GetEvents(1, &mut event, &mut fetched).is_err() || fetched == 0
                    {
                        break;
                    }
                    let (id, result) = Self::take_event(&event);
                    if let Some(result) = result {
                        let mut text = PWSTR::null();
                        if result.GetText(WHOLE_PHRASE, WHOLE_PHRASE, true, &mut text, None).is_ok()
                            && !text.is_null()
                        {
                            let said = text.to_string().unwrap_or_default();
                            if id == SPEI_RECOGNITION.0 {
                                texts.push(said);
                            } else {
                                near_misses.push(said);
                            }
                            CoTaskMemFree(Some(text.0 as *const _));
                        }
                    }
                    if id == SPEI_END_SR_STREAM.0 {
                        ended = true;
                    }
                }
            }
            // Let go of the stream so the memory can be freed.
            let _ = self.recognizer.SetInput(None::<&IUnknown>, false);
        }
        let text = texts.join(" ").trim().to_string();
        if !text.is_empty() {
            return Ok(text);
        }
        Ok(near_misses
            .into_iter()
            .find(|said| phrases.iter().any(|p| p.eq_ignore_ascii_case(said.trim())))
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_nothing() {
        // Needs Windows' English desktop recogniser; reports instead of failing without it.
        let mut speech = match WindowsSpeech::new() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("skipped: {e}");
                return;
            }
        };
        let text = speech.transcribe(&vec![0.; 16_000], &[]).unwrap();
        assert_eq!(text, "");
        let text = speech.transcribe(&vec![0.; 8_000], &["Chamunda".into()]).unwrap();
        assert_eq!(text, "");
    }

    /// Speech made by Windows' own voices, recognised by Windows' own
    /// recogniser: an end-to-end check with no microphone and no sound.
    #[test]
    #[ignore = "uses the installed Windows voices and recogniser"]
    fn recognises_synthesised_speech() {
        init_com();
        let say = |text: &str| {
            let wav = crate::tts::synthesize(text).unwrap();
            let d = wav::decode(&wav).unwrap();
            crate::resample::to_16k_mono(&d.samples, d.rate, d.channels)
        };
        let mut speech = WindowsSpeech::new().unwrap();
        let free = speech.transcribe(&say("Open the browser and check the weather."), &[]).unwrap();
        eprintln!("free: {free:?}");

        assert!(free.to_lowercase().contains("browser"), "{free}");

        let phrases = crate::wake::WakeMatcher::phrases();
        let matcher = crate::wake::WakeMatcher::default();
        let wake = speech.transcribe(&say("Chamunda"), &phrases).unwrap();
        eprintln!("wake: {wake:?}");
        assert_eq!(matcher.detect(&wake), Some(crate::wake::WakeEvent::Open), "{wake}");
        let end = speech.transcribe(&say("Chamunda end"), &phrases).unwrap();
        eprintln!("end: {end:?}");
        assert_eq!(matcher.detect(&end), Some(crate::wake::WakeEvent::End), "{end}");
        for other in ["What time is it?", "Come on down.", "Commander.", "How are you?", "Hello."] {
            let heard = speech.transcribe(&say(other), &phrases).unwrap();
            eprintln!("other: {other:?} -> {heard:?}");
            assert_eq!(matcher.detect(&heard), None, "{other} -> {heard}");
        }
        let typing = speech.transcribe(&say("Start typing"), &["start typing".into()]).unwrap();
        eprintln!("typing: {typing:?}");
        assert!(typing.to_lowercase().contains("start typing"), "{typing}");
    }

    /// The whole chain without a mic: synthesised speech with silence around
    /// it, cut by the VAD, recognised, and matched: "Chamunda" wakes the
    /// pipeline and "start typing" turns typing on.
    #[test]
    #[ignore = "uses the installed Windows voices and recogniser"]
    fn the_pipeline_wakes_on_synthesised_speech() {
        use crate::pipeline::{Output, Pipeline, PipelineConfig};
        init_com();
        let say = |text: &str| {
            let wav = crate::tts::synthesize(text).unwrap();
            let d = wav::decode(&wav).unwrap();
            let mut audio = vec![0.0005f32; 16_000];
            audio.extend(crate::resample::to_16k_mono(&d.samples, d.rate, d.channels));
            audio.extend(vec![0.0005f32; 24_000]);
            audio
        };
        let config =
            PipelineConfig { wake: true, dictation_voice: true, ..PipelineConfig::default() };
        let mut pipeline = Pipeline::new(config);
        let mut engine = WindowsSpeech::new().unwrap();
        let mut run = |audio: Vec<f32>, pipeline: &mut Pipeline| {
            let mut out = Vec::new();
            for frame in audio.chunks(crate::FRAME) {
                out.extend(pipeline.push(frame, &mut engine));
            }
            out.retain(|o| !matches!(o, Output::Bubble(crate::VoiceUpdate::Level(_))));
            out
        };
        let out = run(say("Chamunda"), &mut pipeline);
        eprintln!("{out:?}");
        assert!(out.contains(&Output::Wake(crate::wake::WakeEvent::Open)), "{out:?}");
        assert!(pipeline.is_listening());
        let out = run(say("Make a new project."), &mut pipeline);
        eprintln!("{out:?}");
        assert!(out.iter().any(|o| matches!(o, Output::Bubble(crate::VoiceUpdate::Final(_)))));
        let out = run(say("Start typing."), &mut pipeline);
        eprintln!("{out:?}");
        assert!(out.contains(&Output::Dictation(true)), "{out:?}");
    }
}
